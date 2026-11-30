//! Passive observation for the in-game settings menu work.
//!
//! The probe installs *pre/post* hooks that only read state and append a line to
//! `probe.log`; it never modifies touch state, never skips the original call, and
//! never calls `Open`/`Close` itself. Its job is to answer one question per
//! frame: which entry points fire, and in what order, while the player opens the
//! pause menu, goes into the in-game options and comes back out.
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
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Mutex, OnceLock,
    },
    time::Instant,
};

static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
static START: OnceLock<Instant> = OnceLock::new();
static INSTALLED: OnceLock<()> = OnceLock::new();
static FRAME: AtomicU64 = AtomicU64::new(0);
static SEQ: AtomicU64 = AtomicU64::new(0);
static WINDOW_FIELD: AtomicUsize = AtomicUsize::new(0);

/// Hard stop so a forgotten probe cannot fill the disk.
const MAX_LINES: u64 = 400_000;

fn emit(event: &str, object: usize) {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    if seq > MAX_LINES {
        return;
    }
    let Ok(mut guard) = LOG.lock() else { return };
    let Some(file) = guard.as_mut() else { return };
    let ms = START.get().map_or(0, |start| start.elapsed().as_millis());
    let frame = FRAME.load(Ordering::Relaxed);
    let window = unsafe { window_state() };
    let _ = writeln!(
        file,
        "probe seq={seq} t={ms}ms f={frame} win={window} ev={event} obj={object:#x}"
    );
}

unsafe fn window_state() -> i32 {
    let field = WINDOW_FIELD.load(Ordering::Relaxed) as Handle;
    if field.is_null() {
        return -1;
    }
    let Some(get) = patchlib_field_get_value else {
        return -1;
    };
    let mut value = false;
    get(field, ptr::null_mut(), ptr::from_mut(&mut value).cast());
    i32::from(value)
}

extern "C" fn on_cursor_update(
    _: Handle,
    object: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
    if frame % 60 == 0 {
        emit("cursor_update", object as usize);
    }
    false
}

extern "C" fn on_ingame_begin(_: Handle, object: *mut Handle, _: *const c_void, _: Handle) -> bool {
    emit("ingame11_begin", object as usize);
    false
}

extern "C" fn on_ingame_end(_: Handle, object: *mut Handle, _: Handle, _: *const c_void) {
    emit("ingame11_end", object as usize);
}

extern "C" fn on_settings_draw(
    _: Handle,
    object: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    emit("guisettings_draw", object as usize);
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
    if FRAME.load(Ordering::Relaxed) % 60 == 0 {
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
    if logs_dir.is_null() || INSTALLED.set(()).is_err() {
        return;
    }
    let Ok(dir) = CStr::from_ptr(logs_dir).to_str().map(Path::new) else {
        return;
    };
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("probe.log"));
    let Ok(file) = file else { return };
    *LOG.lock().unwrap() = Some(file);
    let _ = START.set(Instant::now());

    let (Some(ty), Some(field)) = (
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

    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let main = class(c"Main");
    let cursor = class(c"CursorManager");
    let settings = class(c"GUISettings");
    let pause_menu = class(c"GUISettingsPauseMenu");
    let player = class(c"Player");

    if !main.is_null() {
        WINDOW_FIELD.store(
            field(main, c"ingameOptionsWindow".as_ptr()) as usize,
            Ordering::Relaxed,
        );
    }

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
        "ingame11",
        main,
        c"DrawInterface_11_IngameOptionsMenu",
        0,
        on_ingame_begin,
        Some(on_ingame_end),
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
    if let Ok(mut guard) = LOG.lock() {
        if let Some(file) = guard.as_mut() {
            let _ = writeln!(file, "{line}");
        }
    }
}
