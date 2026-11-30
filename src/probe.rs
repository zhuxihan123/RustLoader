//! Passive observation for the in-game settings menu work.
//!
//! The probe installs *pre/post* hooks that only read state and append a line to
//! `probe.log`; it never modifies touch state, never skips the original call, and
//! never calls `Open`/`Close` itself.
//!
//! Round two answers what round one could not:
//! * `Main.ingameOptionsWindow` is a static *property*, not a field, so the
//!   previous field read returned -1. The probe now invokes
//!   `get_ingameOptionsWindow()`.
//! * `CursorManager` / `GUISettings*` live in the global namespace, not under
//!   `Terraria.`, so the type lookup falls back to an empty namespace.
//! * `DrawInterface_11_IngameOptionsMenu` runs every frame; it is only logged
//!   while the menu is actually open.
//!
//! Contract: `handoff/declarative/27-gpt-contract.md` (passive probe first round).
//! Remove or feature-gate this module once the wiring is settled.

use super::*;
use std::{
    fs::OpenOptions,
    io::Write,
    path::Path,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::Instant,
};

static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
static START: OnceLock<Instant> = OnceLock::new();
static INSTALLED: OnceLock<()> = OnceLock::new();
static FRAME: AtomicU64 = AtomicU64::new(0);
static INGAME_LINES: AtomicU64 = AtomicU64::new(0);
static SEQ: AtomicU64 = AtomicU64::new(0);

/// Hard stop so a forgotten probe cannot fill the disk.
const MAX_LINES: u64 = 400_000;
const MAX_INGAME_LINES: u64 = 6_000;

fn emit(event: &str, object: usize) {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    if seq > MAX_LINES {
        return;
    }
    let Ok(mut guard) = LOG.lock() else { return };
    let Some(file) = guard.as_mut() else { return };
    let ms = START.get().map_or(0, |start| start.elapsed().as_millis());
    let frame = FRAME.load(Ordering::Relaxed);
    let _ = writeln!(
        file,
        "probe seq={seq} t={ms}ms f={frame} ev={event} obj={object:#x}"
    );
}

extern "C" fn on_cursor_update(
    _: Handle,
    object: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
    if frame.is_multiple_of(30) {
        emit("cursor_update", object as usize);
    }
    false
}

static ASSETS_DONE: AtomicBool = AtomicBool::new(false);

/// One-shot, read-only look at the live asset repository (round three).
///
/// Contract: `handoff/declarative/38-deepseek-experiment-design.md` §2 step 1.
/// Nothing is written back; if any lookup fails we log and stop instead of
/// guessing offsets (39 号评审第 2 条).
unsafe fn scan_assets_once() {
    if ASSETS_DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let (Some(get_type), Some(get_field), Some(get_value)) = (
        weapon::patchlib_type_get_type,
        weapon::patchlib_type_get_field,
        patchlib_field_get_value,
    ) else {
        emit("assets_unavailable", 0);
        return;
    };
    let main = get_type(c"Terraria".as_ptr(), c"Main".as_ptr());
    if main.is_null() {
        emit("assets_no_main", 0);
        return;
    }
    let assets_field = get_field(main, c"Assets".as_ptr());
    if assets_field.is_null() {
        emit("assets_no_assets_field", 0);
        return;
    }
    let mut repo: Handle = ptr::null_mut();
    get_value(
        assets_field,
        ptr::null_mut(),
        ptr::from_mut(&mut repo).cast(),
    );
    emit("assets_repo", repo as usize);
    if repo.is_null() {
        return;
    }
    let repo_type = get_type(c"ReLogic.Content".as_ptr(), c"AssetRepository".as_ptr());
    emit("assets_repo_type", repo_type as usize);
    if repo_type.is_null() {
        return;
    }
    let sources_field = get_field(repo_type, c"_sources".as_ptr());
    emit("assets_sources_field", sources_field as usize);
    if sources_field.is_null() {
        return;
    }
    let mut sources: Handle = ptr::null_mut();
    get_value(sources_field, repo, ptr::from_mut(&mut sources).cast());
    emit("assets_sources", sources as usize);
    if sources.is_null() {
        return;
    }
    // `_sources` is declared IEnumerable<IContentSource>. `list_get_array`
    // returning null only proves the value is not laid out as List<T>; it does
    // not prove the value is not itself an array (41 号评审: record the actual
    // runtime type, do not infer from a single failed call). Read the value
    // directly as an array next, and stop if the length is implausible.
    let mut candidate = sources;
    if let Some(list_array) = super::town_mood::patchlib_list_get_array {
        let array = list_array(sources);
        emit("assets_list_array", array as usize);
        if !array.is_null() {
            candidate = array;
        }
    }
    emit("assets_direct_array", sources as usize);
    let (Some(len), Some(at)) = (patchlib_array_length, patchlib_array_at) else {
        emit("assets_no_array_api", 0);
        return;
    };
    let count = len(candidate);
    emit(&format!("assets_array_len_{count}"), 0);
    if !(0..=64).contains(&count) {
        emit("assets_array_len_out_of_range", 0);
        return;
    }
    for index in 0..count {
        let mut source: Handle = ptr::null_mut();
        let ok = at(candidate, index, ptr::from_mut(&mut source).cast());
        emit(
            &format!("assets_source_{index}"),
            if ok { source as usize } else { 0 },
        );
    }
}

extern "C" fn on_ingame_begin(_: Handle, object: *mut Handle, _: *const c_void, _: Handle) -> bool {
    // Runs every frame; only interesting while the options window is visible.
    // The first frame also kicks off the one-shot asset-repository scan.
    unsafe { scan_assets_once() };
    let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
    // Round three correlates open -> close -> reopen, so keep every call until
    // the cap instead of sampling every 60th frame.
    if INGAME_LINES.fetch_add(1, Ordering::Relaxed) < MAX_INGAME_LINES {
        emit("ingame11", object as usize);
    }
    let _ = frame;
    false
}

extern "C" fn on_shutdown_ui(_: Handle, object: *mut Handle, _: Handle, _: *const c_void) {
    emit("shutdown_ui", object as usize);
}

extern "C" fn on_window_changed(_: Handle, object: *mut Handle, _: Handle, _: *const c_void) {
    emit("window_changed", object as usize);
}

extern "C" fn on_settings_draw(
    _: Handle,
    object: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    emit("settings_draw", object as usize);
    false
}

extern "C" fn on_noop(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    false
}

extern "C" fn on_try_open(_: Handle, object: *mut Handle, _: *const c_void, _: Handle) -> bool {
    emit("try_open", object as usize);
    false
}

extern "C" fn on_should_ignore(
    _: Handle,
    object: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    if FRAME.load(Ordering::Relaxed).is_multiple_of(30) {
        emit("should_ignore_for_world", object as usize);
    }
    false
}

unsafe fn hook_one(
    install: unsafe extern "C" fn(Handle, Option<weapon::Prefix>, Option<weapon::Postfix>) -> i16,
    method: unsafe extern "C" fn(Handle, *const c_char, c_int) -> Handle,
    class: Handle,
    name: &CStr,
    count: c_int,
    prefix: weapon::Prefix,
    postfix: Option<weapon::Postfix>,
) -> bool {
    if class.is_null() {
        return false;
    }
    let target = method(class, name.as_ptr(), count);
    if target.is_null() {
        return false;
    }
    install(target, Some(prefix), postfix) >= 0
}

/// Install the probe once per process. Never fails the mod load.
///
/// # Safety
/// `logs_dir` must be a valid NUL-terminated path.
pub(crate) unsafe fn install_once(logs_dir: *const c_char) {
    if logs_dir.is_null() {
        return;
    }
    // Stage tracing goes through the loader's own log path: if `probe.log`
    // cannot be created we still learn where the install stopped.
    let trace = |message: &str| {
        let _ = crate::write_log(logs_dir, 2, message.as_ptr(), message.len());
    };
    trace("probe: install_once reached");
    if INSTALLED.set(()).is_err() {
        trace("probe: install_once skipped (already installed in this process)");
        return;
    }
    let Ok(dir) = CStr::from_ptr(logs_dir).to_str().map(Path::new) else {
        trace("probe: logs_dir is not valid UTF-8");
        return;
    };
    trace(&format!("probe: logs_dir={}", dir.display()));
    let file = match OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("probe.log"))
    {
        Ok(file) => file,
        Err(error) => {
            trace(&format!("probe: cannot open probe.log: {error}"));
            return;
        }
    };
    trace("probe: probe.log opened");
    *LOG.lock().unwrap() = Some(file);
    let _ = START.set(Instant::now());

    let (Some(ty), Some(_field)) = (
        weapon::patchlib_type_get_type,
        weapon::patchlib_type_get_field,
    ) else {
        emit("probe_unavailable", 0);
        return;
    };
    let Some(method) = weapon::patchlib_type_get_method_by_param_count else {
        emit("probe_unavailable", 0);
        return;
    };
    let Some(install) = weapon::patchlib_install_prepost_hook else {
        emit("probe_unavailable", 0);
        return;
    };

    // Global-namespace types (CursorManager, GUISettings*) need an empty
    // namespace; Terraria types resolve first.
    let class = |name: &CStr| {
        let found = ty(c"Terraria".as_ptr(), name.as_ptr());
        if found.is_null() {
            ty(c"".as_ptr(), name.as_ptr())
        } else {
            found
        }
    };
    let main = class(c"Main");
    let cursor = class(c"CursorManager");
    let settings = class(c"GUISettings");
    let pause_menu = class(c"GUISettingsPauseMenu");
    let player = class(c"Player");

    let mut installed: Vec<&'static str> = Vec::new();
    let mut missing: Vec<&'static str> = Vec::new();
    let mut try_hook = |slot: &'static str,
                        class: Handle,
                        name: &CStr,
                        count: c_int,
                        prefix: weapon::Prefix,
                        postfix: Option<weapon::Postfix>| {
        if hook_one(install, method, class, name, count, prefix, postfix) {
            installed.push(slot);
        } else {
            missing.push(slot);
        }
    };

    try_hook(
        "window_changed",
        main,
        c"set_ingameOptionsWindow",
        1,
        on_try_open,
        Some(on_window_changed),
    );
    try_hook(
        "ingame11",
        main,
        c"DrawInterface_11_IngameOptionsMenu",
        0,
        on_ingame_begin,
        None,
    );
    try_hook(
        "shutdown_ui",
        settings,
        c"ShutdownUI",
        0,
        on_noop,
        Some(on_shutdown_ui),
    );
    try_hook(
        "cursor_update",
        cursor,
        c"UpdateCursors",
        0,
        on_cursor_update,
        None,
    );
    try_hook(
        "should_ignore",
        cursor,
        c"ShouldIgnoreForWorld",
        1,
        on_should_ignore,
        None,
    );
    try_hook(
        "guisettings_draw",
        settings,
        c"Draw",
        0,
        on_settings_draw,
        None,
    );
    try_hook(
        "pause_menu_draw",
        pause_menu,
        c"Draw",
        0,
        on_settings_draw,
        None,
    );
    try_hook(
        "try_open",
        player,
        c"TryOpeningInGameOptionsBasedOnInput",
        0,
        on_try_open,
        None,
    );

    let line = format!(
        "probe installed hooks=[{}] missing=[{}]",
        installed.join(","),
        missing.join(",")
    );
    trace(&format!(
        "probe: install finished hooks=[{}] missing=[{}]",
        installed.join(","),
        missing.join(",")
    ));
    if let Ok(mut guard) = LOG.lock() {
        if let Some(file) = guard.as_mut() {
            let _ = writeln!(file, "{line}");
        }
    }
}
