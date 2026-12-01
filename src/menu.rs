//! In-game mod settings menu: the 「模组设置」 entry in the pause menu and the
//! settings panel it opens (mod list + per-mod detail page), plus the touch /
//! scroll / slider / switch / enum controls, layout rendering, and the IME
//! input path.
//!
//! The entry borrows the vanilla `GUITransactionButton` draw (native style) via
//! `try_native_entry`, and falls back to self-drawn textures when the native
//! path is unavailable. All managed objects are GC-rooted and created lazily on
//! the first real draw, because the `GraphicsDevice` does not exist during mod
//! load and is replaced when a world unloads.
//!
//! Wiring is installed once per process by [`install_once`], which also resolves
//! the touch and IME native method pointers. Every lookup is checked; if
//! anything is missing the entry is skipped and the reason is written to
//! `rustloader.log`.

use super::*;
use std::{
    fs::OpenOptions,
    io::Write,
    path::Path,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU64, AtomicUsize, Ordering},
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

// ---------------------------------------------------------------------------
// Pause-menu prototype (experiment build only).
//
// Round four adds the entry itself: a seventh row drawn under the vanilla pause
// menu ("模组设置"). Drawing goes through `SpriteBatch.Draw(Texture2D, Rectangle,
// Color)` plus `Utils.DrawBorderString`, both called through the kernel's native
// method pointers. Every lookup is checked; if anything is missing the row is
// skipped and the reason is written to `rustloader.log`.
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct V2 {
    x: f32,
    y: f32,
}

type DrawRect = unsafe extern "C" fn(Handle, Handle, Rect, Rgba);
type DrawText = unsafe extern "C" fn(Handle, Handle, f32, f32, Rgba, f32, f32, f32, i32) -> V2;

static MENU: Mutex<Option<Menu>> = Mutex::new(None);
static MENU_READ_LOGGED: AtomicBool = AtomicBool::new(false);
// MENU_TRIED was replaced by the lazy, re-creatable MENU mutex.
static LOGS_DIR: AtomicUsize = AtomicUsize::new(0);
static ROW_TEX: AtomicUsize = AtomicUsize::new(0);
static ROW_TEX_SIZE: AtomicU64 = AtomicU64::new(0);
static WORKSHOP_MENU: Mutex<Option<Menu>> = Mutex::new(None);
static WORKSHOP_OPEN: AtomicBool = AtomicBool::new(false);
static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
/// `Terraria.Main.get_gameMenu()`: set while no world is loaded. Textures and
/// the sprite batch belong to the world's graphics state, so everything we
/// cached for the pause menu has to be rebuilt after the world goes away.
static GAME_MENU_GETTER: AtomicUsize = AtomicUsize::new(0);
/// `Terraria.Main.set_mouseLeft(bool)`: swallowing the press here is what stops
/// the vanilla pause-menu buttons from firing while our panel is open.
static MOUSE_LEFT_SETTER: AtomicUsize = AtomicUsize::new(0);
static FRAME_PRESSED: AtomicBool = AtomicBool::new(false);
/// The engine's own per-finger touch state (`CursorManager`), which has real
/// down/up edges. `Main.mouseLeft` latches on this build, so edge detection on it
/// drops most taps; LuaLoader reads these same cursors and it works there.
static CM_INSTANCE_FIELD: AtomicUsize = AtomicUsize::new(0);
static CM_NUM_METHOD: AtomicUsize = AtomicUsize::new(0);
static CM_GET_METHOD: AtomicUsize = AtomicUsize::new(0);
static CURSOR_POS_FIELD: AtomicUsize = AtomicUsize::new(0);
static CURSOR_DOWN_FIELD: AtomicUsize = AtomicUsize::new(0);
static CURSOR_IGNORE_WORLD: AtomicUsize = AtomicUsize::new(0);
static CURSOR_IGNORE: AtomicUsize = AtomicUsize::new(0);
static ADJUST_SCREEN_METHOD: AtomicUsize = AtomicUsize::new(0);

static FRAME_X: AtomicI32 = AtomicI32::new(-1);
/// Row whose editor the next frame should open; -1 means nothing pending.
static PENDING_IME: AtomicI32 = AtomicI32::new(-1);
static FRAME_Y: AtomicI32 = AtomicI32::new(-1);
/// Vanilla pause-menu row grid, read from `GUIContollerTransactionButtonList._items`.
/// `x`/`y0` are offsets from the screen centre; `step` is the row pitch.
static HELD_FRAMES: AtomicUsize = AtomicUsize::new(0);
static VANILLA_X: AtomicI32 = AtomicI32::new(i32::MIN);
static VANILLA_Y0: AtomicI32 = AtomicI32::new(i32::MIN);
static VANILLA_STEP: AtomicI32 = AtomicI32::new(0);
static VANILLA_ROW_H: AtomicI32 = AtomicI32::new(0);
static LIST_FIELD: AtomicUsize = AtomicUsize::new(0);
static ITEMS_FIELD: AtomicUsize = AtomicUsize::new(0);
static LOCATION_FIELD: AtomicUsize = AtomicUsize::new(0);
static SCALE_FIELD: AtomicUsize = AtomicUsize::new(0);
/// `GUITransactionButton$$Draw(layout, itemTexture, label, disabled, scale*,
/// overloadedItemColour, forcedPressed, hasControllerFocus, forceOver,
/// disablePressedState)` — resolved once by parameter names; used to draw our
/// entry with the vanilla button chrome instead of a hand-painted row.
static TXN_DRAW: AtomicUsize = AtomicUsize::new(0);
/// Last vanilla layout object seen in the dump; borrowed for one frame per
/// native-draw attempt (Location is restored immediately after the call).
static VANILLA_LAST: AtomicUsize = AtomicUsize::new(0);
/// The layout pointer the game itself passes into `GUITransactionButton$$Draw`
/// (captured by the pre hook, first argument slot).
static VANILLA_REAL_LAYOUT: AtomicUsize = AtomicUsize::new(0);
/// The hook's instance parameter for the same call, kept for comparison.
static VANILLA_REAL_INSTANCE: AtomicUsize = AtomicUsize::new(0);
/// `*(SettingsPauseMenu_Layout_TypeInfo + 184)` static-fields pointer, then the
/// singleton instance the pause menu reads its button layouts from. The pause
/// menu draws every button with a sub-object of this singleton (IDA:
/// GUISettingsPauseMenu$$Draw passes `*(root + 48)` etc. to
/// GUITransactionButton$$Draw_23892928), which is why borrowing a `_items`
/// element crashed: it was a different, hollow object.
static PAUSE_LAYOUT_INSTANCE_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BACKING_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BACKING_SIZE_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BACKING_LOCATION_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BESTIARY_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_ENTRY_Y: AtomicI32 = AtomicI32::new(i32::MIN);
static PAUSE_HOME_FIELD: AtomicUsize = AtomicUsize::new(0);
static NATIVE_ENTRY_TRIED: AtomicBool = AtomicBool::new(false);
static PAUSE_INSTANCE: AtomicUsize = AtomicUsize::new(0);
static VANILLA_DUMPED: AtomicBool = AtomicBool::new(false);
static LAST_PRESS_X: AtomicI32 = AtomicI32::new(0);
static LAST_PRESS_Y: AtomicI32 = AtomicI32::new(0);
static LAST_PRESS_HIT: AtomicI32 = AtomicI32::new(0);
static LAST_PRESS_NEW: AtomicBool = AtomicBool::new(false);
static BACK_PRESSED: AtomicBool = AtomicBool::new(false);
static CLICK_DOWN: AtomicBool = AtomicBool::new(false);

unsafe impl Send for Menu {}
unsafe impl Sync for Menu {}

#[derive(Clone, Copy)]
struct WorkshopLayout {
    instance: Handle,
    settings: Handle,
    rows: [Handle; 6],
    labels: [Handle; 7],
    _roots: [Handle; 7],
}

struct Menu {
    workshop_layout: Option<WorkshopLayout>,
    workshop_mods: Option<Vec<String>>,
    workshop_page: usize,
    batch: Handle,
    draw_rect: DrawRect,
    draw_text: DrawText,
    create_tex: unsafe extern "C" fn(c_int, c_int, c_int, *mut u8, usize) -> Handle,
    panel_tex: Handle,
    icon: Handle,
    screen_w: Slot,
    screen_h: Slot,
    mouse_x: Slot,
    mouse_y: Slot,
    mouse_left: Slot,
    track_tex: Handle,
    fill_tex: Handle,
    slide_tex: Handle,
    thumb_tex: Handle,
    mods: Vec<ModEntry>,
    ui: Ui,
    texts: std::collections::HashMap<String, (Handle, Handle)>,
    entry_label: Handle,
    _roots: [Handle; 4],
}

/// Resolves `CursorManager` / `Cursor` / `AdjustRealScreenForUI` once. Only touches
/// metadata, so it is safe during mod loading (no asset or graphics work).
pub(crate) unsafe fn resolve_touch_api() {
    let Some(get_type) = weapon::patchlib_type_get_type else {
        return;
    };
    let Some(get_field) = weapon::patchlib_type_get_field else {
        return;
    };
    let Some(get_method) = weapon::patchlib_type_get_method_by_param_count else {
        return;
    };
    let class = |name: &str| -> Handle {
        let ns = CString::new("").unwrap_or_default();
        let n = CString::new(name).unwrap_or_default();
        get_type(ns.as_ptr(), n.as_ptr())
    };
    // A method *handle* is a descriptor, not code: calling it directly jumps into
    // the heap (scudo) and kills the process. Always go through
    // `patchlib_method_get_pointer` before transmuting to a function pointer.
    let pointer = super::patchlib_method_get_pointer;
    let method = |ty: Handle, name: &str, count: i32| -> usize {
        let n = CString::new(name).unwrap_or_default();
        let handle = get_method(ty, n.as_ptr(), count);
        if handle.is_null() {
            return 0;
        }
        match pointer {
            Some(get_pointer) => get_pointer(handle) as usize,
            None => 0,
        }
    };
    let field = |ty: Handle, name: &str| -> usize {
        let n = CString::new(name).unwrap_or_default();
        get_field(ty, n.as_ptr()) as usize
    };

    let manager = class("CursorManager");
    if !manager.is_null() {
        CM_INSTANCE_FIELD.store(field(manager, "Instance"), Ordering::Relaxed);
        CM_NUM_METHOD.store(method(manager, "GetNumCursors", 0), Ordering::Relaxed);
        CM_GET_METHOD.store(method(manager, "GetCursor", 1), Ordering::Relaxed);
    }
    let cursor = class("Cursor");
    if !cursor.is_null() {
        CURSOR_POS_FIELD.store(field(cursor, "Position"), Ordering::Relaxed);
        CURSOR_DOWN_FIELD.store(field(cursor, "Down"), Ordering::Relaxed);
        CURSOR_IGNORE_WORLD.store(field(cursor, "IgnoreForWorld"), Ordering::Relaxed);
        CURSOR_IGNORE.store(field(cursor, "Ignore"), Ordering::Relaxed);
    }
    let runner = class("XNAUnityRunner");
    if !runner.is_null() {
        ADJUST_SCREEN_METHOD.store(
            method(runner, "AdjustRealScreenForUI", 1),
            Ordering::Relaxed,
        );
    }
}

/// Returns `(ui_x, ui_y, down)` for the finger that is currently down, else the
/// first finger's position with `down = false`.
unsafe fn current_touch() -> Option<(i32, i32, bool)> {
    let instance_field = CM_INSTANCE_FIELD.load(Ordering::Relaxed) as Handle;
    let num = CM_NUM_METHOD.load(Ordering::Relaxed) as *const c_void;
    let get = CM_GET_METHOD.load(Ordering::Relaxed) as *const c_void;
    let pos_field = CURSOR_POS_FIELD.load(Ordering::Relaxed) as Handle;
    let down_field = CURSOR_DOWN_FIELD.load(Ordering::Relaxed) as Handle;
    if instance_field.is_null()
        || num.is_null()
        || get.is_null()
        || pos_field.is_null()
        || down_field.is_null()
    {
        return None;
    }
    let manager = read_value::<Handle>(instance_field, ptr::null_mut())?;
    if manager.is_null() {
        return None;
    }
    let count: unsafe extern "C" fn(Handle) -> i32 =
        std::mem::transmute::<*const c_void, unsafe extern "C" fn(Handle) -> i32>(num);
    let at: unsafe extern "C" fn(Handle, i32) -> Handle =
        std::mem::transmute::<*const c_void, unsafe extern "C" fn(Handle, i32) -> Handle>(get);
    let adjust: Option<unsafe extern "C" fn(V2) -> V2> = {
        let raw = ADJUST_SCREEN_METHOD.load(Ordering::Relaxed) as *const c_void;
        if raw.is_null() {
            None
        } else {
            Some(std::mem::transmute::<
                *const c_void,
                unsafe extern "C" fn(V2) -> V2,
            >(raw))
        }
    };
    let total = count(manager);
    let mut fallback: Option<(V2, bool)> = None;
    for index in 0..total.clamp(0, 16) {
        let cursor = at(manager, index);
        if cursor.is_null() {
            continue;
        }
        let Some(position) = read_value::<V2>(pos_field, cursor) else {
            continue;
        };
        let down = read_value::<bool>(down_field, cursor).unwrap_or(false);
        let position = match adjust {
            Some(adjust) => adjust(position),
            None => position,
        };
        if down {
            return Some((position.x as i32, position.y as i32, true));
        }
        if fallback.is_none() {
            fallback = Some((position, false));
        }
    }
    fallback.map(|(position, down)| (position.x as i32, position.y as i32, down))
}

static IME_OPEN: AtomicUsize = AtomicUsize::new(0);
static IME_TEXT: AtomicUsize = AtomicUsize::new(0);
static IME_STATUS: AtomicUsize = AtomicUsize::new(0);
static IME_ACTIVE: AtomicUsize = AtomicUsize::new(0);
static IME_DESTROY: AtomicUsize = AtomicUsize::new(0);
static IME_HIDE_INPUT: AtomicUsize = AtomicUsize::new(0);

/// Resolves `UnityEngine.TouchScreenKeyboard`; the same route LuaLoader takes to
/// raise the Android soft keyboard instead of painting a keypad.
pub(crate) unsafe fn resolve_ime() {
    let Some(get_type) = weapon::patchlib_type_get_type else {
        return;
    };
    let Some(get_method) = weapon::patchlib_type_get_method_by_param_count else {
        return;
    };
    let ns = CString::new("UnityEngine").unwrap_or_default();
    let name = CString::new("TouchScreenKeyboard").unwrap_or_default();
    let ty = get_type(ns.as_ptr(), name.as_ptr());
    if ty.is_null() {
        return;
    }
    let method = |name: &str, count: i32| -> usize {
        let n = CString::new(name).unwrap_or_default();
        get_method(ty, n.as_ptr(), count) as usize
    };
    IME_OPEN.store(method("Open", 8), Ordering::Relaxed);
    IME_TEXT.store(method("get_text", 0), Ordering::Relaxed);
    IME_STATUS.store(method("get_status", 0), Ordering::Relaxed);
    IME_ACTIVE.store(method("set_active", 1), Ordering::Relaxed);
    IME_DESTROY.store(method("Destroy", 0), Ordering::Relaxed);
    IME_HIDE_INPUT.store(method("set_hideInput", 1), Ordering::Relaxed);
    let _ = ty;
    trace_line(&format!(
        "ime: type resolved open={:#x} text={:#x} status={:#x}",
        IME_OPEN.load(Ordering::Relaxed),
        IME_TEXT.load(Ordering::Relaxed),
        IME_STATUS.load(Ordering::Relaxed)
    ));
}

unsafe fn invoke_on(method: Handle, object: Handle, args: &mut [*mut c_void]) -> bool {
    let Some(invoke) = weapon::patchlib_method_invoke_args else {
        return false;
    };
    if method.is_null() {
        return false;
    }
    let pointer = if args.is_empty() {
        ptr::null_mut()
    } else {
        args.as_mut_ptr()
    };
    invoke(method, object, ptr::null_mut(), pointer)
}

/// Opens the Android keyboard for the given row.
#[inline(never)]
unsafe fn open_ime(menu: &mut Menu, row: usize) {
    trace_line(&format!("ime: opening row={row}"));
    let open = IME_OPEN.load(Ordering::Relaxed) as Handle;
    let Some(invoke) = weapon::patchlib_method_invoke_args else {
        return;
    };
    let Some(create) = patchlib_string_create else {
        return;
    };
    let Some(root) = super::patchlib_object_root else {
        return;
    };
    if open.is_null() {
        return;
    }
    let Some(Screen::Detail(entry)) = menu.ui.screen else {
        return;
    };
    let Some(row_ref) = menu.mods.get(entry).and_then(|m| m.rows.get(row)) else {
        return;
    };
    let initial = CString::new(row_ref.shown()).unwrap_or_default();
    let text = create(initial.as_ptr());
    let empty = create(CString::new("").unwrap_or_default().as_ptr());
    if text.is_null() || empty.is_null() {
        return;
    }
    // TouchScreenKeyboardType.NumberPad == 4; six characters is the schema budget.
    let mut kind = 4_i32;
    let mut autocorrect = false;
    let mut multiline = false;
    let mut secure = false;
    let mut alert = false;
    let mut limit = 6_i32;
    let mut text_slot = text;
    let mut empty_slot = empty;
    let mut args = [
        ptr::from_mut(&mut text_slot).cast::<c_void>(),
        ptr::from_mut(&mut kind).cast::<c_void>(),
        ptr::from_mut(&mut autocorrect).cast::<c_void>(),
        ptr::from_mut(&mut multiline).cast::<c_void>(),
        ptr::from_mut(&mut secure).cast::<c_void>(),
        ptr::from_mut(&mut alert).cast::<c_void>(),
        ptr::from_mut(&mut empty_slot).cast::<c_void>(),
        ptr::from_mut(&mut limit).cast::<c_void>(),
    ];
    let mut keyboard: Handle = ptr::null_mut();
    if !invoke(
        open,
        ptr::null_mut(),
        ptr::from_mut(&mut keyboard).cast(),
        args.as_mut_ptr(),
    ) {
        trace_line("ime: TouchScreenKeyboard.Open failed");
        return;
    }
    if keyboard.is_null() {
        trace_line("ime: TouchScreenKeyboard.Open returned null");
        return;
    }
    let kept = root(keyboard);
    let mut hidden = true;
    let mut hide_args = [ptr::from_mut(&mut hidden).cast::<c_void>()];
    let _ = invoke_on(
        IME_HIDE_INPUT.load(Ordering::Relaxed) as Handle,
        ptr::null_mut(),
        &mut hide_args,
    );
    let mut on = true;
    let mut active_args = [ptr::from_mut(&mut on).cast::<c_void>()];
    let _ = invoke_on(
        IME_ACTIVE.load(Ordering::Relaxed) as Handle,
        keyboard,
        &mut active_args,
    );
    menu.ui.ime = Some(Ime {
        row,
        keyboard,
        _root: kept,
    });
    trace_line(&format!(
        "ime: opened keyboard={:#x} limit={}",
        keyboard as usize, 6
    ));
    emit("ime_open", 0);
}

/// Polls the open keyboard and applies the number once it is confirmed.
#[inline(never)]
unsafe fn poll_ime(menu: &mut Menu) {
    let Some(ime) = menu.ui.ime.as_ref() else {
        return;
    };
    let keyboard = ime.keyboard;
    let row = ime.row;
    let status_method = IME_STATUS.load(Ordering::Relaxed) as Handle;
    if status_method.is_null() {
        return;
    }
    let Some(invoke) = weapon::patchlib_method_invoke_args else {
        return;
    };
    let mut status = 0_i32;
    if !invoke(
        status_method,
        keyboard,
        ptr::from_mut(&mut status).cast(),
        ptr::null_mut(),
    ) {
        return;
    }
    // 0 Visible, 1 Done, 2 Canceled, 3 LostFocus.
    if status == 0 {
        return;
    }
    if status != 2 {
        let text_method = IME_TEXT.load(Ordering::Relaxed) as Handle;
        if !text_method.is_null() {
            let mut value: Handle = ptr::null_mut();
            if invoke(
                text_method,
                keyboard,
                ptr::from_mut(&mut value).cast(),
                ptr::null_mut(),
            ) && !value.is_null()
            {
                if let Some(c_str) = super::town_mood::patchlib_string_cstr {
                    let raw = c_str(value);
                    if !raw.is_null() {
                        let parsed = std::ffi::CStr::from_ptr(raw)
                            .to_string_lossy()
                            .trim()
                            .parse::<i64>();
                        if let Ok(number) = parsed {
                            if let Some(Screen::Detail(entry)) = menu.ui.screen {
                                if let Some(module) = menu.mods.get_mut(entry) {
                                    if let Some(target) = module.rows.get_mut(row) {
                                        target.set_int(number);
                                        save_row_async(module.dir.clone(), target.clone());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let mut destroy_args: [*mut c_void; 0] = [];
    let _ = invoke_on(
        IME_DESTROY.load(Ordering::Relaxed) as Handle,
        keyboard,
        &mut destroy_args,
    );
    menu.ui.ime = None;
    emit("ime_closed", 0);
}

unsafe fn read_value<T: Copy>(field: Handle, object: Handle) -> Option<T> {
    if field.is_null() {
        return None;
    }
    let get = super::patchlib_field_get_value?;
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    get(field, object, (value.as_mut_ptr() as *mut c_void) as Handle);
    Some(value.assume_init())
}

/// Look a field up by its plain name, then by the IL2CPP backing-field name.
unsafe fn find_field(ty: Handle, name: &str) -> Handle {
    let plain = CString::new(name).unwrap_or_default();
    let Some(found) = weapon::patchlib_type_get_field else {
        return ptr::null_mut();
    };
    let field = found(ty, plain.as_ptr());
    if !field.is_null() {
        return field;
    }
    let backing = CString::new(format!("<{name}>k__BackingField")).unwrap_or_default();
    found(ty, backing.as_ptr())
}

unsafe fn rooted_string(text: &str) -> Option<(Handle, Handle)> {
    let create = patchlib_string_create?;
    let root = patchlib_object_root?;
    let c = CString::new(text).ok()?;
    let value = create(c.as_ptr());
    if value.is_null() {
        return None;
    }
    let kept = root(value);
    Some((value, kept))
}

const SLIDE_BG: Rgba = Rgba {
    r: 45,
    g: 51,
    b: 63,
    a: 255,
};
const SLIDE_EDGE: Rgba = Rgba {
    r: 9,
    g: 13,
    b: 22,
    a: 255,
};
const THUMB_BG: Rgba = Rgba {
    r: 190,
    g: 217,
    b: 225,
    a: 255,
};
const THUMB_EDGE: Rgba = Rgba {
    r: 22,
    g: 35,
    b: 55,
    a: 255,
};
const THUMB_LINE: Rgba = Rgba {
    r: 132,
    g: 166,
    b: 186,
    a: 255,
};

/// A light grip with two dark vertical lines, matching the vanilla slider.
fn thumb_pixels() -> Vec<u8> {
    let (w, h) = (18_usize, 26_usize);
    let mut pixels = rounded_pixels_r(w, h, THUMB_BG, THUMB_EDGE, 4.0);
    for x in [6_usize, 10] {
        for y in 8..h - 8 {
            for dx in 0..2 {
                let px = x + dx;
                if px >= w {
                    continue;
                }
                let i = (y * w + px) * 4;
                pixels[i] = THUMB_LINE.r;
                pixels[i + 1] = THUMB_LINE.g;
                pixels[i + 2] = THUMB_LINE.b;
                pixels[i + 3] = THUMB_LINE.a;
            }
        }
    }
    pixels
}

fn rounded_pixels(w: usize, h: usize, fill: Rgba, edge: Rgba) -> Vec<u8> {
    let r = ((h as f32) * 0.28).max(1.0);
    rounded_pixels_r(w, h, fill, edge, r)
}

fn rounded_pixels_r(w: usize, h: usize, fill: Rgba, edge: Rgba, r: f32) -> Vec<u8> {
    let mut px = vec![0u8; w * h * 4];
    if w < 4 || h < 4 {
        return px;
    }
    let r = r.max(1.0).min((w as f32) * 0.5).min((h as f32) * 0.5);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = fx.clamp(r, w as f32 - r);
            let cy = fy.clamp(r, h as f32 - r);
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            if d > r {
                continue;
            }
            let depth = r - d;
            // Rim of 3px, then the face. Light comes from the top-left.
            let light = (1.0 - fy / h as f32).clamp(0.0, 1.0);
            let mut colour = if depth < 3.0 {
                [
                    (edge.r as f32 + 35.0 * light) as u8,
                    (edge.g as f32 + 40.0 * light) as u8,
                    (edge.b as f32 + 45.0 * light) as u8,
                    edge.a,
                ]
            } else {
                [
                    (fill.r as f32 + 18.0 * light) as u8,
                    (fill.g as f32 + 22.0 * light) as u8,
                    (fill.b as f32 + 28.0 * light) as u8,
                    fill.a,
                ]
            };
            if (3.0..4.0).contains(&depth) {
                colour = [
                    colour[0].saturating_sub(12),
                    colour[1].saturating_sub(12),
                    colour[2].saturating_sub(12),
                    colour[3],
                ];
            }
            let at = (y * w + x) * 4;
            px[at..at + 4].copy_from_slice(&colour);
        }
    }
    px
}

unsafe fn ensure_row_tex(
    create_tex: unsafe extern "C" fn(c_int, c_int, c_int, *mut u8, usize) -> Handle,
    w: i32,
    h: i32,
) -> Handle {
    let key = ((w as u64) << 32) | h as u32 as u64;
    if ROW_TEX_SIZE.load(Ordering::Relaxed) == key {
        let handle = ROW_TEX.load(Ordering::Relaxed) as Handle;
        if !handle.is_null() {
            return handle;
        }
    }
    let mut pixels = rounded_pixels(w as usize, h as usize, ROW_BG, EDGE_BG);
    let handle = create_tex(w, h, 4, pixels.as_mut_ptr(), pixels.len());
    if !handle.is_null() {
        if let Some(root) = super::patchlib_object_root {
            let _ = root(handle);
        }
        ROW_TEX.store(handle as usize, Ordering::Relaxed);
        ROW_TEX_SIZE.store(key, Ordering::Relaxed);
    }
    handle
}

#[derive(Clone, Copy)]
enum Slot {
    Missing,
    Field(Handle),
    Getter(Handle),
}

/// Resolve a Main scalar: plain field, IL2CPP backing field, then static getter.
unsafe fn read_slot(main: Handle, name: &str, trace: &dyn Fn(&str)) -> Option<Slot> {
    let field = find_field(main, name);
    if !field.is_null() {
        return Some(Slot::Field(field));
    }
    let named = patchlib_type_get_method_by_param_names?;
    let getter_name = CString::new(format!("get_{name}")).ok()?;
    let getter = named(main, getter_name.as_ptr(), 0, ptr::null());
    if getter.is_null() {
        trace(&format!("menu: no field and no getter for {name}"));
        return None;
    }
    Some(Slot::Getter(getter))
}

unsafe fn read_slot_i32(slot: Slot) -> Option<i32> {
    match slot {
        Slot::Missing => None,
        Slot::Field(field) => read_value::<i32>(field, ptr::null_mut()),
        Slot::Getter(method) => super::weapon::invoke_static(method, &mut 0i32),
    }
}

unsafe fn read_slot_bool(slot: Slot) -> Option<bool> {
    match slot {
        Slot::Missing => None,
        Slot::Field(field) => read_value::<bool>(field, ptr::null_mut()),
        Slot::Getter(method) => super::weapon::invoke_static(method, &mut false),
    }
}

/// One editable setting, kept in memory while the panel is open.
#[derive(Clone)]
struct Row {
    key: String,
    label: String,
    kind: RowKind,
    value: crate::config::Value,
    controls: Vec<crate::config::Control>,
    width: i32,
    rect: Option<crate::config::PercentRect>,
}

#[derive(Clone)]
enum RowKind {
    Bool,
    Int { min: i64, max: i64, step: i64 },
    Enum(Vec<String>),
}

impl Row {
    fn has(&self, control: crate::config::Control) -> bool {
        self.controls.contains(&control)
    }

    fn shown(&self) -> String {
        match &self.value {
            crate::config::Value::Bool(value) => if *value { "开" } else { "关" }.to_owned(),
            crate::config::Value::Int(value) => value.to_string(),
            crate::config::Value::Enum(value) => value.clone(),
        }
    }

    fn range(&self) -> Option<(i64, i64, i64)> {
        match self.kind {
            RowKind::Int { min, max, step } => Some((min, max, step.max(1))),
            _ => None,
        }
    }

    fn fraction(&self) -> f32 {
        match (&self.value, self.range()) {
            (crate::config::Value::Int(value), Some((min, max, _))) if max > min => {
                ((*value - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    fn set_int(&mut self, value: i64) {
        let Some((min, max, step)) = self.range() else {
            return;
        };
        if let crate::config::Value::Int(slot) = &mut self.value {
            let clamped = value.clamp(min, max);
            *slot = min + ((clamped - min) / step) * step;
        }
    }

    fn step_by(&mut self, direction: i64) {
        let Some((min, max, step)) = self.range() else {
            return;
        };
        if let crate::config::Value::Int(value) = &mut self.value {
            *value = (*value + step * direction).clamp(min, max);
        }
    }

    fn toggle(&mut self) {
        if let crate::config::Value::Bool(value) = &mut self.value {
            *value = !*value;
        }
    }

    fn cycle(&mut self, direction: i32) {
        if let (crate::config::Value::Enum(value), RowKind::Enum(options)) =
            (&mut self.value, &self.kind)
        {
            if options.is_empty() {
                return;
            }
            let index = options.iter().position(|o| o == value).unwrap_or(0) as i32;
            let count = options.len() as i32;
            let next = ((index + direction) % count + count) % count;
            *value = options[next as usize].clone();
        }
    }
}

/// A mod that declares a `config.json`; the list screen shows one row per mod.
struct ModEntry {
    pkg: String,
    dir: std::path::PathBuf,
    rows: Vec<Row>,
    /// Author layout from `layout.json`; when present the detail page draws it
    /// verbatim instead of the built-in row stack.
    layout: Option<crate::layout::Layout>,
}

impl ModEntry {
    fn name(&self) -> String {
        self.pkg.rsplit('.').next().unwrap_or(&self.pkg).to_owned()
    }
}

/// Persists one row off the render thread. Doing serde plus file IO inline in the
/// draw hook has crashed the game (corrupted frame pointer), so the write runs on
/// a short-lived worker thread where the stack is plenty and no managed code runs.
#[inline(never)]
fn save_row_async(dir: std::path::PathBuf, row: Row) {
    std::thread::spawn(move || save_row(&dir, &row));
}

fn save_row(dir: &std::path::Path, row: &Row) {
    let path = dir.join("config.values.json");
    let mut values: serde_json::Map<String, serde_json::Value> = std::fs::read(&path)
        .ok()
        .and_then(|bytes| crate::config::parse_values(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .collect();
    let encoded = match &row.value {
        crate::config::Value::Bool(value) => serde_json::Value::Bool(*value),
        crate::config::Value::Int(value) => serde_json::Value::from(*value),
        crate::config::Value::Enum(value) => serde_json::Value::String(value.clone()),
    };
    values.insert(row.key.clone(), encoded);
    let document = serde_json::json!({
        "schema_version": crate::config::SCHEMA_VERSION,
        "values": values,
    });
    let _ = std::fs::write(path, document.to_string());
}

/// Reads every mod's `config.json` / `config.values.json` from the loader's
/// private directory.
fn config_mods(logs_dir: *const c_char) -> Vec<ModEntry> {
    let mut mods = Vec::new();
    if logs_dir.is_null() {
        return mods;
    }
    let Ok(logs) = (unsafe { CStr::from_ptr(logs_dir) }).to_str() else {
        return mods;
    };
    let Some(base) = std::path::Path::new(logs).parent().and_then(|p| p.parent()) else {
        return mods;
    };
    let private = base.join("private");
    let root = if private.is_dir() {
        private.as_path()
    } else {
        base
    };
    let Ok(entries) = std::fs::read_dir(root) else {
        return mods;
    };
    let mut dirs: Vec<_> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    for dir in dirs {
        let Ok(bytes) = std::fs::read(dir.join("config.json")) else {
            continue;
        };
        let Ok(schema) = crate::config::parse_schema(&bytes) else {
            continue;
        };
        let pkg = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let values = std::fs::read(dir.join("config.values.json"))
            .ok()
            .and_then(|bytes| crate::config::parse_values(&bytes).ok())
            .unwrap_or_default();
        let resolved = crate::config::resolve(&schema, &values);
        let mut rows = Vec::new();
        for decl in schema.decls() {
            let Some(value) = resolved.values.get(&decl.key).cloned() else {
                continue;
            };
            let kind = match &decl.kind {
                crate::config::Kind::Bool { .. } => RowKind::Bool,
                crate::config::Kind::Int { min, max, step, .. } => RowKind::Int {
                    min: *min,
                    max: *max,
                    step: *step,
                },
                crate::config::Kind::Enum { options, .. } => RowKind::Enum(options.clone()),
            };
            rows.push(Row {
                key: decl.key.clone(),
                label: decl.label.clone(),
                kind,
                value,
                controls: decl.controls.clone(),
                width: decl.width.clamp(20, 100) as i32,
                rect: decl.rect,
            });
        }
        mods.push(ModEntry {
            pkg,
            dir: dir.clone(),
            rows,
            layout: crate::layout::load(&dir),
        });
    }
    mods
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Mods,
    Detail(usize),
}

/// What the finger landed on when it went down.
#[derive(Clone, Copy)]
enum Hit {
    Back,
    ModRow(usize),
    Toggle(usize),
    Cycle(usize, i32),
    Step(usize, i64),
    Slider(usize),
    Value(usize),
}

/// One open system keyboard. `root` keeps the managed `TouchScreenKeyboard`
/// alive across frames; dropping it lets the GC collect the object under us.
struct Ime {
    row: usize,
    keyboard: Handle,
    _root: Handle,
}

#[derive(Default)]
struct Ui {
    screen: Option<Screen>,
    scroll: f32,
    press_prev: bool,
    press_pos: Option<(i32, i32)>,
    press_hit: Option<Hit>,
    dragging: bool,
    slider: Option<usize>,
    ime: Option<Ime>,
}

fn panel_rect(width: i32, height: i32) -> Rect {
    let w = width * 73 / 100;
    let h = height * 78 / 100;
    Rect {
        x: (width - w) / 2,
        y: (height - h) / 2,
        w,
        h,
    }
}

fn back_rect(panel: Rect) -> Rect {
    // The back button sits in the panel's own top-left corner, like the
    // vanilla menus do; it is the game's chrome, not part of a layout.
    Rect {
        x: panel.x + 12,
        y: panel.y + 10,
        w: 120,
        h: 34,
    }
}

fn content_rect(panel: Rect) -> Rect {
    // The top ~90px of the screen sits under the Android gesture strip, so the
    // close button lives below it and the content starts under the button.
    let header = (panel.h / 10).max(96);
    Rect {
        x: panel.x + 14,
        y: panel.y + header,
        w: panel.w - 28,
        h: panel.h - header - 52,
    }
}

fn row_height(panel: Rect) -> i32 {
    (panel.h / 9).clamp(38, 56)
}

fn slider_track(row: Rect, row_h: i32, stepper: bool) -> Rect {
    let right = row.x + row.w - if stepper { 150 } else { 20 };
    let width = (row.w * 36 / 100).min((right - row.x - row.w / 2).max(1));
    Rect {
        x: right - width,
        y: row.y + (row_h - 6) / 2 - 1,
        w: width,
        h: 2,
    }
}

fn slider_grip(row_h: i32, track: Rect) -> i32 {
    (row_h * 2 / 5).clamp(10, 24).min(track.w)
}

/// Flows the settings of a mod into the content area. A row that declares a
/// width below 100% can share its line with the next one, which is how authors
/// get their own layout instead of one column of full-width rows.
fn row_rects(rows: &[Row], content: Rect, row_h: i32, scroll: f32) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(rows.len());
    let mut x = content.x;
    let mut y = content.y - scroll as i32;
    for row in rows {
        if let Some(pct) = row.rect {
            // Free placement: percentages of the settings area, so an author's
            // layout survives every screen size instead of hard-coding pixels.
            rects.push(Rect {
                x: content.x + content.w * pct.x as i32 / 100,
                y: content.y + content.h * pct.y as i32 / 100 - scroll as i32,
                w: (content.w * pct.w as i32 / 100).max(80),
                h: (content.h * pct.h as i32 / 100).max(24),
            });
            continue;
        }
        let mut w = content.w * row.width.clamp(20, 100) / 100;
        if w > content.w {
            w = content.w;
        }
        let min = content.w.min(160);
        if w < min {
            w = min;
        }
        if x + w > content.x + content.w && x > content.x {
            x = content.x;
            y += row_h;
        }
        rects.push(Rect { x, y, w, h: row_h });
        x += w;
    }
    rects
}

/// Maps an author layout element (percent of the panel) to screen pixels.
fn layout_rect(panel: Rect, el: &crate::layout::El) -> Rect {
    let sx = |pct: f32| (panel.w as f32 * pct / 100.0).round() as i32;
    let sy = |pct: f32| (panel.h as f32 * pct / 100.0).round() as i32;
    Rect {
        x: panel.x + sx(el.x),
        y: panel.y + sy(el.y),
        w: sx(el.w).max(1),
        h: sy(el.h).max(1),
    }
}

/// The layout element bound to `key`, if the author used one.
fn layout_element<'a>(
    layout: &'a crate::layout::Layout,
    key: &str,
    kind: &str,
) -> Option<&'a crate::layout::El> {
    layout
        .elements
        .iter()
        .find(|el| !el.key.is_empty() && el.key == key && el.kind == kind)
}

/// Draws the author layout of one mod. Colours are baked into the shared
/// textures already used by the built-in rows, so this stays allocation free.
unsafe fn draw_layout_page<F, G>(
    menu: &mut Menu,
    entry_index: usize,
    panel: Rect,
    paint: &F,
    text: &G,
) where
    F: Fn(Handle, i32, i32, i32, i32),
    G: Fn(Handle, i32, i32, f32, f32, Rgba),
{
    let Some(layout) = menu
        .mods
        .get(entry_index)
        .and_then(|entry| entry.layout.clone())
    else {
        return;
    };
    let rows: Vec<(String, String, RowKind, f32)> = menu
        .mods
        .get(entry_index)
        .map(|entry| {
            entry
                .rows
                .iter()
                .map(|row| {
                    (
                        row.key.clone(),
                        row.shown(),
                        row.kind.clone(),
                        row.fraction(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    for el in &layout.elements {
        let rect = layout_rect(panel, el);
        match el.kind.as_str() {
            "panel" | "rowbg" => {
                let tex = ensure_row_tex(menu.create_tex, rect.w.max(4), rect.h.max(4));
                if !tex.is_null() {
                    paint(tex, rect.x, rect.y, rect.w, rect.h);
                }
            }
            // The back button is part of the game's own chrome: it is always
            // drawn at the top-left of the panel, so a layout never repeats it.
            "back" => {}
            "text" | "label" | "value" => {
                if el.text.is_empty() {
                    continue;
                }
                // `size` in a layout is the same unit the editor shows (a text scale).
                let scale = (el.size / 2.4).clamp(0.5, 2.5);
                let (x, anchor) = match el.align.as_str() {
                    "center" => (rect.x + rect.w / 2, 0.5),
                    "right" => (rect.x + rect.w, 1.0),
                    _ => (rect.x, 0.0),
                };
                if let Some(handle) = cached_text(menu, &el.text) {
                    text(handle, x, rect.y + rect.h / 2 - 10, scale, anchor, ROW_TEXT);
                }
            }
            "stepper" => {
                if let Some(handle) = cached_text(menu, &el.text) {
                    let scale = (el.size / 2.4).clamp(0.5, 2.5);
                    text(
                        handle,
                        rect.x + rect.w / 4,
                        rect.y + rect.h / 2 - 10,
                        scale,
                        0.5,
                        ROW_TEXT,
                    );
                }
                if let Some(handle) = cached_text(menu, "−") {
                    text(
                        handle,
                        rect.x + rect.w / 4,
                        rect.y + rect.h / 2 - 10,
                        1.0,
                        0.5,
                        ROW_TEXT,
                    );
                }
                if let Some(handle) = cached_text(menu, "+") {
                    text(
                        handle,
                        rect.x + rect.w * 3 / 4,
                        rect.y + rect.h / 2 - 10,
                        1.0,
                        0.5,
                        ROW_TEXT,
                    );
                }
            }
            "toggle" => {
                let size = rect.h.min(rect.w);
                let box_x = rect.x + (rect.w - size) / 2;
                paint(menu.track_tex, box_x, rect.y, size, size);
                if let Some((_, shown, _, _)) = rows.iter().find(|row| row.0 == el.key) {
                    if shown == "开" {
                        paint(
                            menu.fill_tex,
                            box_x + 4,
                            rect.y + 4,
                            (size - 8).max(1),
                            (size - 8).max(1),
                        );
                    }
                }
            }
            "enum" => {
                let label = rows
                    .iter()
                    .find(|row| row.0 == el.key)
                    .map(|row| row.1.clone())
                    .unwrap_or_else(|| el.text.clone());
                if let Some(handle) = text_handle(menu, &label) {
                    text(
                        handle,
                        rect.x + rect.w / 2,
                        rect.y + rect.h / 2 - 10,
                        1.0,
                        0.5,
                        ROW_TEXT,
                    );
                }
                if let Some(handle) = cached_text(menu, "<") {
                    text(
                        handle,
                        rect.x + 10,
                        rect.y + rect.h / 2 - 10,
                        1.1,
                        0.5,
                        ROW_TEXT,
                    );
                }
                if let Some(handle) = cached_text(menu, ">") {
                    text(
                        handle,
                        rect.x + rect.w - 10,
                        rect.y + rect.h / 2 - 10,
                        1.1,
                        0.5,
                        ROW_TEXT,
                    );
                }
            }
            "slider" => {
                let Some((_, _, _, fraction)) = rows.iter().find(|row| row.0 == el.key) else {
                    continue;
                };
                let groove = (rect.h / 3).clamp(8, 18);
                let grip_w = ((rect.h as f32) * 0.4).clamp(10.0, 24.0) as i32;
                let grip_h = (grip_w * 4 / 3).min(rect.h.max(12));
                let cy = rect.y + rect.h / 2;
                paint(menu.slide_tex, rect.x, cy - groove / 2, rect.w, groove);
                let travel = (rect.w - grip_w).max(1);
                let thumb_x = rect.x + (travel as f32 * fraction.clamp(0.0, 1.0)) as i32;
                paint(menu.thumb_tex, thumb_x, cy - grip_h / 2, grip_w, grip_h);
            }
            _ => {}
        }
    }
}

/// Hit test for author layouts: returns the row index of the element under the
/// finger and the kind of interaction it drives.
unsafe fn layout_hit(menu: &Menu, entry_index: usize, x: i32, y: i32) -> Option<(usize, char)> {
    let width = read_slot_i32(menu.screen_w)?;
    let height = read_slot_i32(menu.screen_h)?;
    let panel = panel_rect(width, height);
    let entry = menu.mods.get(entry_index)?;
    let layout = entry.layout.as_ref()?;
    for el in &layout.elements {
        if el.key.is_empty() {
            continue;
        }
        let rect = layout_rect(panel, el);
        if !rect.contains(x, y) {
            continue;
        }
        let Some(index) = entry.rows.iter().position(|row| row.key == el.key) else {
            continue;
        };
        let half = rect.x + rect.w / 2;
        let code = match el.kind.as_str() {
            "slider" => 's',
            "stepper" => {
                if x < half {
                    'm'
                } else {
                    'p'
                }
            }
            "toggle" => 't',
            "enum" => {
                if x < half {
                    '['
                } else {
                    ']'
                }
            }
            _ => continue,
        };
        return Some((index, code));
    }
    None
}

fn scroll_thumb(panel: Rect, content_h: i32, view_h: i32, scroll: f32) -> (Rect, Rect) {
    let track = Rect {
        x: panel.x + panel.w - 12,
        y: panel.y + panel.h / 10 + 6,
        w: 6,
        h: panel.h - panel.h / 10 - 68,
    };
    let ratio = (view_h as f32 / content_h.max(1) as f32).clamp(0.08, 1.0);
    let thumb_h = ((track.h as f32) * ratio).max(16.0) as i32;
    let max_scroll = (content_h - view_h).max(0) as f32;
    let advance = if max_scroll > 0.0 {
        (scroll / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let y = track.y + ((track.h - thumb_h) as f32 * advance) as i32;
    (
        track,
        Rect {
            x: track.x,
            y,
            w: track.w,
            h: thumb_h,
        },
    )
}

unsafe fn install_menu(logs_dir: *const c_char) -> Option<Menu> {
    let trace = |message: &str| {
        let _ = crate::write_log(logs_dir, 2, message.as_ptr(), message.len());
    };
    let (get_type, get_field) = (
        weapon::patchlib_type_get_type?,
        weapon::patchlib_type_get_field?,
    );
    let named = patchlib_type_get_method_by_param_names?;
    let pointer = super::patchlib_method_get_pointer?;
    let create_tex = weapon::terraria_texture2d_create?;

    let main = get_type(c"Terraria".as_ptr(), c"Main".as_ptr());
    {
        let class = |name: &CStr| {
            let found = get_type(c"Terraria".as_ptr(), name.as_ptr());
            if found.is_null() {
                get_type(c"".as_ptr(), name.as_ptr())
            } else {
                found
            }
        };
        let pause_ty = class(c"GUISettingsPauseMenu");
        let list_ty = class(c"GUIContollerTransactionButtonList");
        let layout_ty = class(c"TransactionButton_Layout");
        if !pause_ty.is_null() && !list_ty.is_null() && !layout_ty.is_null() {
            LIST_FIELD.store(
                find_field(pause_ty, "_controllerList") as usize,
                Ordering::Relaxed,
            );
            ITEMS_FIELD.store(find_field(list_ty, "_items") as usize, Ordering::Relaxed);
            LOCATION_FIELD.store(
                find_field(layout_ty, "Location") as usize,
                Ordering::Relaxed,
            );
            SCALE_FIELD.store(find_field(layout_ty, "Scale") as usize, Ordering::Relaxed);
            let txn_ty = class(c"GUITransactionButton");
            if !txn_ty.is_null() {
                // The nine-argument overload the pause menu itself calls
                // (IDA: GUITransactionButton$$Draw_23892928, called as
                // (layout, item=null, label, disabled, scale*, forcedPressed,
                // hasControllerFocus, forceOver, disablePressedState)).
                let names = [
                    c"layout".as_ptr(),
                    c"item".as_ptr(),
                    c"label".as_ptr(),
                    c"disabled".as_ptr(),
                    c"scale".as_ptr(),
                    c"forcedPressed".as_ptr(),
                    c"hasControllerFocus".as_ptr(),
                    c"forceOver".as_ptr(),
                    c"disablePressedState".as_ptr(),
                ];
                let method = named(txn_ty, c"Draw".as_ptr(), 9, names.as_ptr());
                if !method.is_null() {
                    TXN_DRAW.store(pointer(method) as usize, Ordering::Relaxed);
                    // Evidence hook: watch the vanilla calls so the next build
                    // borrows the layout object the game actually uses.
                    let install = weapon::patchlib_install_prepost_hook;
                    let hooked = match install {
                        Some(install) => install(method, Some(on_txn_draw_pre), None) >= 0,
                        None => false,
                    };
                    trace(&format!("menu: capture hook installed={hooked}"));
                }
            }
            let root_type = class(c"SettingsPauseMenu_Layout");
            if !root_type.is_null() {
                PAUSE_LAYOUT_INSTANCE_FIELD.store(
                    find_field(root_type, "Instance") as usize,
                    Ordering::Relaxed,
                );
                let backing_type = class(c"Panel_Layout");
                if !backing_type.is_null() {
                    PAUSE_BACKING_FIELD
                        .store(find_field(root_type, "Backing") as usize, Ordering::Relaxed);
                    PAUSE_BACKING_SIZE_FIELD
                        .store(find_field(backing_type, "Size") as usize, Ordering::Relaxed);
                    PAUSE_BACKING_LOCATION_FIELD.store(
                        find_field(backing_type, "Location") as usize,
                        Ordering::Relaxed,
                    );
                }
                PAUSE_BESTIARY_FIELD.store(
                    find_field(root_type, "Bestiary") as usize,
                    Ordering::Relaxed,
                );
                PAUSE_HOME_FIELD.store(find_field(root_type, "Home") as usize, Ordering::Relaxed);
            }
        }
        trace(&format!(
            "menu: vanilla fields list={} items={} loc={} scale={} nativeDraw={:#x}",
            LIST_FIELD.load(Ordering::Relaxed) != 0,
            ITEMS_FIELD.load(Ordering::Relaxed) != 0,
            LOCATION_FIELD.load(Ordering::Relaxed) != 0,
            SCALE_FIELD.load(Ordering::Relaxed) != 0,
            TXN_DRAW.load(Ordering::Relaxed),
        ));
    }
    let batch_ty = get_type(
        c"Microsoft.Xna.Framework.Graphics".as_ptr(),
        c"SpriteBatch".as_ptr(),
    );
    let utils = get_type(c"Terraria".as_ptr(), c"Utils".as_ptr());
    trace("menu: types resolved");
    if main.is_null() || batch_ty.is_null() || utils.is_null() {
        trace("menu: missing Main / SpriteBatch / Utils");
        return None;
    }

    let batch_field = get_field(main, c"spriteBatch".as_ptr());
    let screen_w = read_slot(main, "screenWidth", &trace);
    let screen_h = read_slot(main, "screenHeight", &trace);
    let mouse_x = read_slot(main, "mouseX", &trace);
    let mouse_y = read_slot(main, "mouseY", &trace);
    let mouse_left = read_slot(main, "mouseLeft", &trace);
    trace(&format!(
        "menu slots: batch={} screen={:?}/{:?} mouse={:?}/{:?}/{:?}",
        !batch_field.is_null(),
        screen_w.is_some(),
        screen_h.is_some(),
        mouse_x.is_some(),
        mouse_y.is_some(),
        mouse_left.is_some()
    ));
    if batch_field.is_null() || screen_w.is_none() || screen_h.is_none() {
        trace("menu: missing spriteBatch or screen size");
        return None;
    }

    let rect_args = [
        c"texture".as_ptr(),
        c"destinationRectangle".as_ptr(),
        c"color".as_ptr(),
    ];
    trace("menu: resolving Draw overload");
    let draw_method = named(batch_ty, c"Draw".as_ptr(), 3, rect_args.as_ptr());
    let text_method =
        weapon::patchlib_type_get_method_by_param_count?(utils, c"DrawBorderString".as_ptr(), 8);
    if draw_method.is_null() || text_method.is_null() {
        trace("menu: missing SpriteBatch.Draw or Utils.DrawBorderString");
        return None;
    }
    let draw_rect: DrawRect = std::mem::transmute::<Handle, DrawRect>(pointer(draw_method));
    let draw_text: DrawText = std::mem::transmute::<Handle, DrawText>(pointer(text_method));

    // Bake colours into the textures: the tint argument of the
    // SpriteBatch.Draw we call does not reach the callee reliably.
    let mut panel_pixel = [PANEL_BG.r, PANEL_BG.g, PANEL_BG.b, PANEL_BG.a];
    let panel_tex = create_tex(1, 1, 4, panel_pixel.as_mut_ptr(), panel_pixel.len());
    let mut track_pixel = [TRACK_BG.r, TRACK_BG.g, TRACK_BG.b, TRACK_BG.a];
    let track_tex = create_tex(1, 1, 4, track_pixel.as_mut_ptr(), track_pixel.len());
    let mut fill_pixel = [ACCENT.r, ACCENT.g, ACCENT.b, ACCENT.a];
    let fill_tex = create_tex(1, 1, 4, fill_pixel.as_mut_ptr(), fill_pixel.len());
    let mut dim_pixel = [DIM_BG.r, DIM_BG.g, DIM_BG.b, DIM_BG.a];
    create_tex(1, 1, 4, dim_pixel.as_mut_ptr(), dim_pixel.len());
    let mut icon = icon_pixels();
    let icon_tex = create_tex(64, 64, 4, icon.as_mut_ptr(), icon.len());
    // The slider is drawn the way vanilla draws it: a dark rounded groove with a
    // light grip that has two dark lines on it.
    // Vanilla's groove is a long flat bar with only slightly rounded ends, so
    // keep the corner radius small instead of turning it into a pill.
    let mut slide = rounded_pixels_r(96, 18, SLIDE_BG, SLIDE_EDGE, 3.0);
    let slide_tex = create_tex(96, 18, 4, slide.as_mut_ptr(), slide.len());
    let mut thumb = thumb_pixels();
    let thumb_tex = create_tex(18, 26, 4, thumb.as_mut_ptr(), thumb.len());

    let mut rooted = 0;
    for texture in [
        panel_tex, track_tex, fill_tex, icon_tex, slide_tex, thumb_tex,
    ] {
        if texture.is_null() {
            continue;
        }
        if let Some(root) = super::patchlib_object_root {
            let handle = root(texture);
            if !handle.is_null() {
                rooted += 1;
            }
        }
    }
    trace(&format!("menu: rooted {rooted} textures"));
    if panel_tex.is_null()
        || track_tex.is_null()
        || fill_tex.is_null()
        || slide_tex.is_null()
        || thumb_tex.is_null()
    {
        trace("menu: could not create the panel textures");
        return None;
    }

    trace("menu: textures ready, creating strings");
    let (entry_label, label_root) = rooted_string("模组设置")?;
    let (_title, title_root) = rooted_string("模组设置")?;
    let (_body, body_root) = rooted_string("还没有模组声明设置项")?;
    let (_back, back_root) = rooted_string("返回")?;
    let mods = config_mods(logs_dir);
    trace(&format!("menu: config mods={}", mods.len()));

    let workshop_layout = (|| {
        let ty = get_type(c"".as_ptr(), c"MainMenu_Layout".as_ptr());
        if ty.is_null() {
            return None;
        }
        let instance = find_field(ty, "Instance");
        let settings = find_field(ty, "Settings");
        if instance.is_null() || settings.is_null() {
            return None;
        }
        let mut labels = [ptr::null_mut(); 7];
        let mut roots = [ptr::null_mut(); 7];
        for (index, text) in [
            "创意工坊",
            "模组",
            "材质包",
            "音乐包",
            "汉化包",
            "字体包",
            "返回",
        ]
        .into_iter()
        .enumerate()
        {
            (labels[index], roots[index]) = rooted_string(text)?;
        }
        Some(WorkshopLayout {
            instance,
            settings,
            rows: [
                "Singleplayer",
                "Multiplayer",
                "Tutorial",
                "Achievements",
                "Credits",
                "Settings",
            ]
            .map(|name| find_field(ty, name)),
            labels,
            _roots: roots,
        })
    })();
    let mut menu = Menu {
        workshop_layout,
        workshop_mods: None,
        workshop_page: 0,
        batch: batch_field,
        draw_rect,
        draw_text,
        create_tex,
        panel_tex,
        icon: icon_tex,
        track_tex,
        fill_tex,
        slide_tex,
        thumb_tex,
        screen_w: screen_w.unwrap_or(Slot::Missing),
        screen_h: screen_h.unwrap_or(Slot::Missing),
        mouse_x: mouse_x.unwrap_or(Slot::Missing),
        mouse_y: mouse_y.unwrap_or(Slot::Missing),
        mouse_left: mouse_left.unwrap_or(Slot::Missing),
        mods,
        ui: Ui::default(),
        texts: std::collections::HashMap::new(),
        entry_label,
        _roots: [label_root, title_root, body_root, back_root],
    };
    warm_texts(&mut menu);
    trace("menu: strings warmed");
    Some(menu)
}

const ROW_BG: Rgba = Rgba {
    r: 36,
    g: 46,
    b: 82,
    a: 235,
};
const ROW_TEXT: Rgba = Rgba {
    r: 242,
    g: 246,
    b: 255,
    a: 255,
};
const VALUE_TEXT: Rgba = Rgba {
    r: 255,
    g: 226,
    b: 150,
    a: 255,
};
const WHITE: Rgba = Rgba {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};
const EDGE_BG: Rgba = Rgba {
    r: 27,
    g: 36,
    b: 67,
    a: 240,
};
const PANEL_BG: Rgba = Rgba {
    r: 10,
    g: 18,
    b: 40,
    a: 255,
};
const TRACK_BG: Rgba = Rgba {
    r: 22,
    g: 30,
    b: 54,
    a: 255,
};
const ACCENT: Rgba = Rgba {
    r: 120,
    g: 170,
    b: 240,
    a: 255,
};
const DIM_BG: Rgba = Rgba {
    r: 0,
    g: 0,
    b: 0,
    a: 170,
};

const ICON: [&str; 16] = [
    "................",
    ".....######.....",
    "....##....##....",
    "...##..##..##...",
    "..###.####.###..",
    "..##..####..##..",
    ".###.##..##.###.",
    ".###.#....#.###.",
    ".###.#....#.###.",
    ".###.##..##.###.",
    "..##..####..##..",
    "..###.####.###..",
    "...##..##..##...",
    "....##....##....",
    ".....######.....",
    "................",
];

fn icon_pixels() -> Vec<u8> {
    let mut pixels = vec![0u8; 64 * 64 * 4];
    for (y, line) in ICON.iter().enumerate() {
        for (x, cell) in line.bytes().enumerate() {
            if cell != b'#' {
                continue;
            }
            for dy in 0..4 {
                for dx in 0..4 {
                    let px = x * 4 + dx;
                    let py = y * 4 + dy;
                    let at = (py * 64 + px) * 4;
                    pixels[at..at + 4].copy_from_slice(&[215, 220, 230, 255]);
                }
            }
        }
    }
    pixels
}

/// Drops everything tied to the world's graphics state.
fn reset_menu(reason: &str) {
    let had_menu = match MENU.lock() {
        Ok(mut guard) => guard.take().is_some(),
        Err(_) => false,
    };
    ROW_TEX.store(0, Ordering::Relaxed);
    ROW_TEX_SIZE.store(0, Ordering::Relaxed);
    PANEL_OPEN.store(false, Ordering::Relaxed);
    CLICK_DOWN.store(false, Ordering::Relaxed);
    BACK_PRESSED.store(false, Ordering::Relaxed);
    MENU_READ_LOGGED.store(false, Ordering::Relaxed);
    if had_menu {
        emit("menu_reset", 0);
        let _ = reason;
    }
}

fn in_main_menu() -> bool {
    let getter = GAME_MENU_GETTER.load(Ordering::Relaxed);
    if getter == 0 {
        return false;
    }
    let mut value = false;
    unsafe { weapon::invoke_static(getter as Handle, &mut value) }.unwrap_or(false)
}

impl Rect {
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

fn settings_entry(width: i32, height: i32) -> Rect {
    // Sit directly under the last vanilla row: same x offset from the screen
    // centre, one extra row step below the sixth button.
    let step = VANILLA_STEP.load(Ordering::Relaxed);
    let row_h = if VANILLA_ROW_H.load(Ordering::Relaxed) > 0 {
        VANILLA_ROW_H.load(Ordering::Relaxed)
    } else {
        (step * 44 / 48).max(36)
    };
    let entry_y = PAUSE_ENTRY_Y.load(Ordering::Relaxed);
    if step > 0 && entry_y != i32::MIN && VANILLA_X.load(Ordering::Relaxed) != i32::MIN {
        let w = width * 27 / 100;
        return Rect {
            x: width / 2 + VANILLA_X.load(Ordering::Relaxed),
            y: height / 2 + entry_y,
            w,
            h: row_h,
        };
    }
    let w = width * 27 / 100;
    Rect {
        x: (width - w) / 2,
        y: height * 83 / 100,
        w,
        h: height * 10 / 100,
    }
}

fn entry_touch(width: i32, height: i32) -> Rect {
    let rect = settings_entry(width, height);
    let pad = (rect.h / 4).max(8);
    Rect {
        x: rect.x - pad,
        y: rect.y - pad,
        w: rect.w + pad * 2,
        h: rect.h + pad * 2,
    }
}

/// One frame: borrow a button layout sub-object from the
/// `SettingsPauseMenu_Layout` static singleton (the objects the pause menu
/// itself passes to `GUITransactionButton$$Draw_23892928`), aim it at our entry
/// slot, let the vanilla renderer draw it, then restore the Location.
/// Returns true when the native draw was invoked (the caller skips its row).
#[inline(never)]
unsafe fn try_native_entry(menu: &mut Menu) -> bool {
    let draw_ptr = TXN_DRAW.load(Ordering::Relaxed);
    let field = LOCATION_FIELD.load(Ordering::Relaxed) as Handle;
    if draw_ptr == 0 || field.is_null() {
        return false;
    }
    let instance_field = PAUSE_LAYOUT_INSTANCE_FIELD.load(Ordering::Relaxed) as Handle;
    let home_field = PAUSE_HOME_FIELD.load(Ordering::Relaxed) as Handle;
    if instance_field.is_null() || home_field.is_null() || menu.entry_label.is_null() {
        return false;
    }
    let Some(root) =
        read_value::<Handle>(instance_field, ptr::null_mut()).filter(|value| !value.is_null())
    else {
        return false;
    };
    let Some(child48) = read_value::<Handle>(home_field, root).filter(|value| !value.is_null())
    else {
        return false;
    };
    let draw: unsafe extern "C" fn(
        Handle,
        Handle,
        Handle,
        u8,
        *mut f32,
        u8,
        u8,
        u8,
        u8,
        Handle,
    ) -> i32 = std::mem::transmute(draw_ptr);
    let Some(mut location) = read_value::<[f32; 2]>(field, child48) else {
        return false;
    };
    let entry_y = PAUSE_ENTRY_Y.load(Ordering::Relaxed);
    if entry_y == i32::MIN {
        return false;
    }
    let mut target = [location[0], entry_y as f32];
    let Some(setter) = super::patchlib_field_set_value else {
        return false;
    };
    setter(field, child48, ptr::from_mut(&mut target).cast());
    let mut scale = 1.0f32;
    let rc = draw(
        child48,
        ptr::null_mut(),
        menu.entry_label,
        0,
        &mut scale,
        0,
        0,
        0,
        0,
        ptr::null_mut(),
    );
    setter(field, child48, ptr::from_mut(&mut location).cast());
    // GUITransactionButton.InputState.Clicked is zero; idle is three.
    const CLICKED: i32 = 0;
    if rc == CLICKED {
        PANEL_OPEN.store(true, Ordering::Relaxed);
        menu.ui.screen = Some(Screen::Mods);
        menu.ui.scroll = 0.0;
        emit("menu_opened_native", 0);
    }
    if !NATIVE_ENTRY_TRIED.swap(true, Ordering::Relaxed) {
        trace_line(&format!(
            "native entry draw rc={rc} at {:.0},{:.0}",
            target[0], target[1]
        ));
    }
    true
}

unsafe fn set_mouse_left(value: bool) {
    let setter = MOUSE_LEFT_SETTER.load(Ordering::Relaxed);
    if setter == 0 {
        return;
    }
    let Some(invoke) = weapon::patchlib_method_invoke_args else {
        return;
    };
    let mut argument = value;
    let mut args = [ptr::from_mut(&mut argument).cast()];
    let _ = invoke(
        setter as Handle,
        ptr::null_mut(),
        ptr::null_mut(),
        args.as_mut_ptr(),
    );
}

const MASK_STEPPER: u8 = 1;
const MASK_SLIDER: u8 = 2;
const MASK_KEYPAD: u8 = 4;
const MASK_SWITCH: u8 = 8;
const MASK_CYCLE: u8 = 16;

fn control_mask(row: &Row) -> u8 {
    use crate::config::Control;
    let mut mask = 0;
    if row.has(Control::Stepper) {
        mask |= MASK_STEPPER;
    }
    if row.has(Control::Slider) {
        mask |= MASK_SLIDER;
    }
    if row.has(Control::Keypad) {
        mask |= MASK_KEYPAD;
    }
    if row.has(Control::Switch) {
        mask |= MASK_SWITCH;
    }
    if row.has(Control::Cycle) || row.has(Control::Dropdown) || row.has(Control::Segmented) {
        mask |= MASK_CYCLE;
    }
    mask
}

/// Height of everything the current screen wants to show.
fn screen_height(menu: &Menu, row_h: i32) -> i32 {
    match menu.ui.screen.unwrap_or(Screen::Mods) {
        Screen::Mods => menu.mods.len() as i32 * row_h,
        Screen::Detail(index) => menu
            .mods
            .get(index)
            .map(|entry| entry.rows.len() as i32 * row_h)
            .unwrap_or(0),
    }
}

unsafe fn dump_vanilla_layout() {
    if VANILLA_DUMPED.swap(true, Ordering::Relaxed) {
        return;
    }
    {
        let instance = PAUSE_INSTANCE.load(Ordering::Relaxed) as Handle;
        let list_field = LIST_FIELD.load(Ordering::Relaxed) as Handle;
        let items_field = ITEMS_FIELD.load(Ordering::Relaxed) as Handle;
        let location_field = LOCATION_FIELD.load(Ordering::Relaxed) as Handle;
        let scale_field = SCALE_FIELD.load(Ordering::Relaxed) as Handle;
        if !instance.is_null() && !list_field.is_null() {
            if let Some(list) = read_value::<Handle>(list_field, instance) {
                if let Some(items) = read_value::<Handle>(items_field, list) {
                    if let (Some(length), Some(at)) =
                        (super::patchlib_array_length, super::patchlib_array_at)
                    {
                        let count = length(items);
                        trace_line(&format!("vanilla: {count} items"));
                        for index in 0..count.min(12) {
                            let mut item: Handle = ptr::null_mut();
                            if !at(items, index, ptr::from_mut(&mut item).cast()) || item.is_null()
                            {
                                trace_line(&format!("vanilla: item {index} missing"));
                                continue;
                            }
                            if item.is_null() {
                                continue;
                            }
                            VANILLA_LAST.store(item as usize, Ordering::Relaxed);
                            let location = read_value::<[f32; 2]>(location_field, item)
                                .unwrap_or([-1.0, -1.0]);
                            let scale = read_value::<f32>(scale_field, item).unwrap_or(-1.0);
                            trace_line(&format!(
                                "vanilla: item {index} at {:.1},{:.1} scale {:.2}",
                                location[0], location[1], scale
                            ));
                            if index == 0 {
                                VANILLA_X.store(location[0].round() as i32, Ordering::Relaxed);
                                VANILLA_Y0.store(location[1].round() as i32, Ordering::Relaxed);
                            } else if index == 1 {
                                let step = (location[1] - VANILLA_Y0.load(Ordering::Relaxed) as f32)
                                    .round() as i32;
                                VANILLA_STEP.store(step, Ordering::Relaxed);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Which widget sits under the finger.
unsafe fn hit_test(menu: &Menu, x: i32, y: i32) -> Option<Hit> {
    let width = read_slot_i32(menu.screen_w)?;
    let height = read_slot_i32(menu.screen_h)?;
    let panel = panel_rect(width, height);
    let content = content_rect(panel);
    let row_h = row_height(panel);
    if back_rect(panel).contains(x, y) {
        return Some(Hit::Back);
    }
    if !content.contains(x, y) {
        return None;
    }
    let scroll = menu.ui.scroll;
    let index = (((y - content.y) as f32 + scroll) / row_h as f32).floor();
    if index < 0.0 {
        return None;
    }
    let index = index as usize;
    match menu.ui.screen.unwrap_or(Screen::Mods) {
        Screen::Mods => (index < menu.mods.len()).then_some(Hit::ModRow(index)),
        Screen::Detail(entry_index) => {
            if let Some((index, code)) = layout_hit(menu, entry_index, x, y) {
                return match code {
                    's' => Some(Hit::Slider(index)),
                    'm' => Some(Hit::Step(index, -1)),
                    'p' => Some(Hit::Step(index, 1)),
                    't' => Some(Hit::Toggle(index)),
                    '[' => Some(Hit::Cycle(index, -1)),
                    ']' => Some(Hit::Cycle(index, 1)),
                    _ => None,
                };
            }
            let entry = menu.mods.get(entry_index)?;
            let row = entry.rows.get(index)?;
            let rect = *row_rects(&entry.rows, content, row_h, scroll).get(index)?;
            let row_y = rect.y;
            let value = Rect {
                x: rect.x + rect.w * 45 / 100,
                y: row_y,
                w: rect.w * 55 / 100 - 20,
                h: row_h,
            };
            let track = slider_track(rect, row_h, row.has(crate::config::Control::Stepper));
            match row.kind {
                RowKind::Bool => Some(Hit::Toggle(index)),
                RowKind::Enum(_) => {
                    if value.contains(x, y) {
                        let mid = value.x + value.w / 2;
                        Some(Hit::Cycle(index, if x < mid { -1 } else { 1 }))
                    } else {
                        None
                    }
                }
                RowKind::Int { .. } => {
                    let minus = Rect {
                        x: value.x + value.w - 118,
                        y: row_y + (row_h - 6 - 20) / 2,
                        w: 20,
                        h: 20,
                    };
                    let plus = Rect {
                        x: value.x + value.w - 20,
                        y: minus.y,
                        w: 20,
                        h: 20,
                    };
                    // A 6px-high track is far too thin to hit with a finger, so
                    // grow the slider's touch band while keeping the thin visual.
                    let slider_zone = Rect {
                        x: track.x,
                        y: row_y,
                        w: track.w,
                        h: row_h - 6,
                    };
                    use crate::config::Control;
                    if row.has(Control::Stepper) && minus.contains(x, y) {
                        Some(Hit::Step(index, -1))
                    } else if row.has(Control::Stepper) && plus.contains(x, y) {
                        Some(Hit::Step(index, 1))
                    } else if row.has(Control::Slider) && slider_zone.contains(x, y) {
                        Some(Hit::Slider(index))
                    } else if row.has(Control::Keypad) && value.contains(x, y) {
                        Some(Hit::Value(index))
                    } else {
                        None
                    }
                }
            }
        }
    }
}

#[inline(never)]
unsafe fn apply_slider(menu: &mut Menu, index: usize, x: i32) {
    let Some(width) = read_slot_i32(menu.screen_w) else {
        return;
    };
    let Some(height) = read_slot_i32(menu.screen_h) else {
        return;
    };
    let panel = panel_rect(width, height);
    let content = content_rect(panel);
    let row_h = row_height(panel);
    let Some(Screen::Detail(entry_index)) = menu.ui.screen else {
        return;
    };
    let key = menu
        .mods
        .get(entry_index)
        .and_then(|entry| entry.rows.get(index))
        .map(|row| row.key.clone());
    let stepper = menu
        .mods
        .get(entry_index)
        .and_then(|entry| entry.rows.get(index))
        .map(|row| row.has(crate::config::Control::Stepper))
        .unwrap_or(false);
    let author_rect = {
        let layout = menu
            .mods
            .get(entry_index)
            .and_then(|entry| entry.layout.as_ref());
        match (key.as_deref(), layout) {
            (Some(key), Some(layout)) => {
                layout_element(layout, key, "slider").map(|el| layout_rect(panel, el))
            }
            _ => None,
        }
    };
    let Some(entry) = menu.mods.get_mut(entry_index) else {
        return;
    };
    let rect = match author_rect {
        Some(rect) => rect,
        None => {
            let Some(rect) = row_rects(&entry.rows, content, row_h, menu.ui.scroll)
                .get(index)
                .copied()
            else {
                return;
            };
            rect
        }
    };
    let Some(row) = entry.rows.get_mut(index) else {
        return;
    };
    let (track, grip) = match author_rect {
        Some(rect) => (rect, ((rect.h as f32 * 0.4) as i32).clamp(10, 24)),
        None => {
            let track = slider_track(rect, row_h, stepper);
            let grip = slider_grip(row_h, track);
            (track, grip)
        }
    };
    let fraction =
        ((x - track.x - grip / 2) as f32 / (track.w - grip).max(1) as f32).clamp(0.0, 1.0);
    if let Some((min, max, _)) = row.range() {
        row.set_int(min + ((max - min) as f32 * fraction) as i64);
    }
}

/// Runs before the vanilla pause menu draws and handles its own buttons.
fn hit_code(hit: Option<Hit>) -> i32 {
    match hit {
        Some(Hit::Back) => 1,
        Some(Hit::ModRow(_)) => 2,
        Some(Hit::Toggle(_)) => 3,
        Some(Hit::Cycle(_, _)) => 4,
        Some(Hit::Step(_, _)) => 5,
        Some(Hit::Slider(_)) => 6,
        Some(Hit::Value(_)) => 7,
        None => 0,
    }
}

#[inline(never)]
unsafe fn capture_touch(menu: &mut Menu, width: i32, height: i32) {
    if width <= 0 || height <= 0 {
        return;
    }
    let (x, y, pressed) = current_touch().unwrap_or((
        FRAME_X.load(Ordering::Relaxed),
        FRAME_Y.load(Ordering::Relaxed),
        FRAME_PRESSED.load(Ordering::Relaxed),
    ));

    let open = PANEL_OPEN.load(Ordering::Relaxed);
    let edge = pressed && !menu.ui.press_prev;
    let release = !pressed && menu.ui.press_prev;
    let touch = entry_touch(width, height);
    let mut swallow = false;

    if !open {
        if edge {
            // No allocation here: formatting or allocating inside the draw prefix
            // has crashed the game before (the managed heap is not in a safe state).
            LAST_PRESS_X.store(x, Ordering::Relaxed);
            LAST_PRESS_Y.store(y, Ordering::Relaxed);
            LAST_PRESS_HIT.store(touch.contains(x, y) as i32, Ordering::Relaxed);
            LAST_PRESS_NEW.store(true, Ordering::Relaxed);
        }
        if edge && touch.contains(x, y) {
            ENTRY_ARMED.store(true, Ordering::Relaxed);
        }
        if release && ENTRY_ARMED.swap(false, Ordering::Relaxed) && touch.contains(x, y) {
            PANEL_OPEN.store(true, Ordering::Relaxed);
            menu.ui.screen = Some(Screen::Mods);
            menu.ui.scroll = 0.0;
            emit("menu_opened", 0);
        }
        if touch.contains(x, y) {
            swallow = true;
        }
        if release && !touch.contains(x, y) {
            LAST_PRESS_HIT.store(-1, Ordering::Relaxed);
            LAST_PRESS_NEW.store(true, Ordering::Relaxed);
        }
        if swallow {
            set_mouse_left(false);
        }
        let held = HELD_FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
        if pressed && held == 3 {
            HELD_FRAMES.store(u32::MAX as usize, Ordering::Relaxed);
            trace_line("input: mouseLeft stayed true for 3 frames");
        }
        if !pressed && held != u32::MAX as usize {
            HELD_FRAMES.store(0, Ordering::Relaxed);
        }
        menu.ui.press_prev = pressed;
        return;
    }

    let panel = panel_rect(width, height);
    if panel.contains(x, y) {
        swallow = true;
    }

    // While the system keyboard is up it owns every touch; the value lands when
    // the keyboard reports done/cancel.
    if menu.ui.ime.is_some() {
        poll_ime(menu);
        if menu.ui.ime.is_some() {
            if swallow {
                set_mouse_left(false);
            }
            menu.ui.press_prev = pressed;
            return;
        }
    }

    let content = content_rect(panel);
    let row_h = row_height(panel);
    let total = screen_height(menu, row_h);
    let max_scroll = (total - content.h).max(0) as f32;

    if menu.ui.slider.is_none() && menu.ui.press_hit.is_none() {
        menu.ui.scroll = menu.ui.scroll.clamp(0.0, max_scroll);
    }

    if edge {
        let hit = hit_test(menu, x, y);
        LAST_PRESS_X.store(x, Ordering::Relaxed);
        LAST_PRESS_Y.store(y, Ordering::Relaxed);
        LAST_PRESS_HIT.store(hit_code(hit), Ordering::Relaxed);
        LAST_PRESS_NEW.store(true, Ordering::Relaxed);
        menu.ui.press_pos = Some((x, y));
        menu.ui.press_hit = if panel.contains(x, y) { hit } else { None };
        menu.ui.dragging = false;
        if let Some(Hit::Slider(index)) = hit {
            menu.ui.slider = Some(index);
            apply_slider(menu, index, x);
        }
    } else if pressed {
        if let (Some(index), Some((_, last_y))) = (menu.ui.slider, menu.ui.press_pos) {
            apply_slider(menu, index, x);
            menu.ui.press_pos = Some((x, last_y));
        } else if let Some((last_x, last_y)) = menu.ui.press_pos {
            let dy = y - last_y;
            if menu.ui.dragging || (x - last_x).abs() > 6 || dy.abs() > 6 {
                menu.ui.dragging = true;
                menu.ui.scroll = (menu.ui.scroll - dy as f32).clamp(0.0, max_scroll);
                menu.ui.press_pos = Some((x, y));
            }
        }
    }

    // Lifting the finger is what commits a tap: a control only fires when the
    // gesture stayed put, so a swipe that scrolls the list never presses a row.
    if release {
        if !menu.ui.dragging {
            if let Some(hit) = menu.ui.press_hit {
                match hit {
                    Hit::Back => {
                        match menu.ui.screen.unwrap_or(Screen::Mods) {
                            Screen::Detail(_) => menu.ui.screen = Some(Screen::Mods),
                            Screen::Mods => PANEL_OPEN.store(false, Ordering::Relaxed),
                        }
                        menu.ui.scroll = 0.0;
                        emit("menu_back", 0);
                    }
                    Hit::ModRow(index) => {
                        menu.ui.screen = Some(Screen::Detail(index));
                        menu.ui.scroll = 0.0;
                        emit("menu_mod_open", 0);
                    }
                    Hit::Toggle(index) => change_row(menu, index, |row| row.toggle()),
                    Hit::Cycle(index, direction) => {
                        change_row(menu, index, |row| row.cycle(direction))
                    }
                    Hit::Step(index, direction) => {
                        change_row(menu, index, |row| row.step_by(direction))
                    }
                    Hit::Value(index) => {
                        trace_line(&format!("ime: value tapped row={index}"));
                        PENDING_IME.store(index as i32, Ordering::Relaxed);
                    }
                    Hit::Slider(_) => {}
                }
            }
        }
        if let (Some(index), Some(Screen::Detail(entry_index))) = (menu.ui.slider, menu.ui.screen) {
            if let Some(entry) = menu.mods.get_mut(entry_index) {
                if let Some(row) = entry.rows.get(index) {
                    save_row_async(entry.dir.clone(), row.clone());
                }
            }
        }
        menu.ui.slider = None;
        menu.ui.press_hit = None;
        menu.ui.press_pos = None;
        menu.ui.dragging = false;
    }

    menu.ui.press_prev = pressed;
    let signature = warm_signature(menu);
    if WARM_SIG.swap(signature, Ordering::Relaxed) != signature {
        warm_texts(menu);
    }
}

/// Applies an edit to one row of the open mod and writes it back.
#[inline(never)]
fn change_row(menu: &mut Menu, index: usize, edit: impl FnOnce(&mut Row)) {
    let Some(Screen::Detail(entry_index)) = menu.ui.screen else {
        return;
    };
    let Some(entry) = menu.mods.get_mut(entry_index) else {
        return;
    };
    let Some(row) = entry.rows.get_mut(index) else {
        return;
    };
    edit(row);
    save_row_async(entry.dir.clone(), row.clone());
}

fn screen_name(screen: Option<Screen>) -> &'static str {
    match screen {
        Some(Screen::Mods) => "mods",
        Some(Screen::Detail(_)) => "detail",
        None => "none",
    }
}

/// Writes a stage marker into `rustloader.log` (the file survives crashes).
fn trace_line(message: &str) {
    let ptr = LOGS_DIR.load(Ordering::Relaxed) as *const c_char;
    if ptr.is_null() {
        return;
    }
    unsafe {
        let _ = crate::write_log(ptr, 2, message.as_ptr(), message.len());
    }
}

static DRAW_TRACES: AtomicU64 = AtomicU64::new(0);

/// Draws only strings that already exist: creating managed strings while a
/// SpriteBatch is open crashes the game.
fn cached_text(menu: &Menu, text: &str) -> Option<Handle> {
    menu.texts.get(text).map(|(handle, _)| *handle)
}

unsafe fn text_handle(menu: &mut Menu, text: &str) -> Option<Handle> {
    if let Some((handle, _)) = menu.texts.get(text) {
        return Some(*handle);
    }
    let (handle, root) = rooted_string(text)?;
    menu.texts.insert(text.to_owned(), (handle, root));
    Some(handle)
}

/// Cheap fingerprint of everything the panel can show.
fn warm_signature(menu: &Menu) -> u64 {
    fn mix(hash: &mut u64, value: u64) {
        *hash ^= value;
        *hash = hash.wrapping_mul(1099511628211);
    }
    let mut hash: u64 = 1469598103934665603;
    let screen = match menu.ui.screen {
        Some(Screen::Mods) => 1,
        Some(Screen::Detail(index)) => 2 + index as u64,
        None => 3,
    };
    mix(&mut hash, screen);
    mix(&mut hash, menu.mods.len() as u64);
    for entry in &menu.mods {
        mix(&mut hash, entry.rows.len() as u64);
        for row in &entry.rows {
            match &row.value {
                crate::config::Value::Bool(value) => mix(&mut hash, (*value as u64) << 1),
                crate::config::Value::Int(value) => mix(&mut hash, (*value as u64) ^ 0x1000_0000),
                crate::config::Value::Enum(value) => {
                    mix(&mut hash, 0x2000_0000);
                    mix(&mut hash, value.len() as u64);
                }
            }
        }
    }
    hash
}

static WARM_SIG: AtomicU64 = AtomicU64::new(0);
static ENTRY_ARMED: AtomicBool = AtomicBool::new(false);

/// Creates every string the panel will want, outside of the draw callback.
#[inline(never)]
unsafe fn warm_texts(menu: &mut Menu) {
    let mut wanted: Vec<String> = vec![
        "模组设置".to_owned(),
        "关闭".to_owned(),
        "返回".to_owned(),
        "还没有模组声明设置项".to_owned(),
        "上下拖动可滚动列表".to_owned(),
        "输入数值".to_owned(),
        "—".to_owned(),
        "−".to_owned(),
        "+".to_owned(),
        "‹".to_owned(),
        "›".to_owned(),
        "确定".to_owned(),
        "取消".to_owned(),
        "清除".to_owned(),
    ];
    for digit in 0..=9 {
        wanted.push(digit.to_string());
    }
    for entry in &menu.mods {
        wanted.push(entry.name());
        wanted.push(format!("{} 项 >", entry.rows.len()));
        for row in &entry.rows {
            wanted.push(row.label.clone());
            wanted.push(row.shown());
        }
    }
    for text in wanted {
        let _ = text_handle(menu, &text);
    }
}

unsafe fn draw_menu() {
    let Ok(mut guard) = MENU.lock() else {
        return;
    };
    let Some(menu) = guard.as_mut() else {
        return;
    };
    let width = read_slot_i32(menu.screen_w).unwrap_or(0);
    let height = read_slot_i32(menu.screen_h).unwrap_or(0);
    if width <= 0 || height <= 0 {
        return;
    }
    let mouse_x = FRAME_X.load(Ordering::Relaxed);
    let mouse_y = FRAME_Y.load(Ordering::Relaxed);
    // `menu.batch` is the *field* handle; the SpriteBatch instance is its value.
    let Some(batch) = read_value::<Handle>(menu.batch, ptr::null_mut()) else {
        return;
    };
    if batch.is_null() {
        return;
    }
    let draw_rect_fn = menu.draw_rect;
    let draw_text_fn = menu.draw_text;
    let paint = |texture: Handle, x: i32, y: i32, w: i32, h: i32| {
        (draw_rect_fn)(batch, texture, Rect { x, y, w, h }, WHITE);
    };
    let text = |handle: Handle, x: i32, y: i32, scale: f32, anchor: f32, colour: Rgba| {
        (draw_text_fn)(
            batch, handle, x as f32, y as f32, colour, scale, anchor, 0.5, -1,
        );
    };
    {
        static LAST: AtomicI64 = AtomicI64::new(i64::MIN);
        let key = ((FRAME_X.load(Ordering::Relaxed) as i64) << 32)
            | (FRAME_Y.load(Ordering::Relaxed) as i64 & 0xffff_ffff);
        if LAST.swap(key, Ordering::Relaxed) != key {
            trace_line(&format!(
                "touch x={} y={} pressed={}",
                FRAME_X.load(Ordering::Relaxed),
                FRAME_Y.load(Ordering::Relaxed),
                FRAME_PRESSED.load(Ordering::Relaxed) as i32
            ));
        }
    }
    capture_touch(menu, width, height);
    let open = PANEL_OPEN.load(Ordering::Relaxed);
    let entry = settings_entry(width, height);
    if DRAW_TRACES.fetch_add(1, Ordering::Relaxed) < 6 {
        trace_line(&format!(
            "draw: frame {width}x{height} open={open} mods={} screen={}",
            menu.mods.len(),
            screen_name(menu.ui.screen)
        ));
    }

    if !open {
        if try_native_entry(menu) {
            return;
        }
        let row_tex = ensure_row_tex(menu.create_tex, entry.w, entry.h);
        if row_tex.is_null() {
            return;
        }
        if DRAW_TRACES.load(Ordering::Relaxed) <= 6 {
            trace_line(&format!(
                "draw: entry paint {} {} {} {}",
                entry.x, entry.y, entry.w, entry.h
            ));
        }
        paint(row_tex, entry.x, entry.y, entry.w, entry.h);
        let side = entry.h * 3 / 4;
        paint(
            menu.icon,
            entry.x + entry.h / 3,
            entry.y + (entry.h - side) / 2,
            side,
            side,
        );
        if DRAW_TRACES.load(Ordering::Relaxed) <= 6 {
            trace_line(&format!(
                "draw: entry painted tex={:#x} batch={:#x}",
                row_tex as usize, batch as usize
            ));
        }
        if DRAW_TRACES.load(Ordering::Relaxed) <= 6 {
            trace_line("draw: entry text");
        }
        if let Some(handle) = cached_text(menu, "模组设置") {
            if DRAW_TRACES.load(Ordering::Relaxed) <= 6 {
                trace_line(&format!("draw: text handle={:#x}", handle as usize));
            }
            text(
                handle,
                entry.x + entry.w / 2 + entry.h / 3,
                entry.y + entry.h / 2,
                1.15,
                0.5,
                ROW_TEXT,
            );
        }
        return;
    }

    let panel = panel_rect(width, height);
    {
        let content = content_rect(panel);
        let row_h = row_height(panel);
        let row_tex = ensure_row_tex(menu.create_tex, content.w, row_h - 6);
        let textures = [
            menu.panel_tex,
            menu.track_tex,
            menu.fill_tex,
            menu.icon,
            row_tex,
        ];
        for texture in textures {
            if !texture.is_null() {
                (menu.draw_rect)(
                    batch,
                    texture,
                    Rect {
                        x: -1000,
                        y: -1000,
                        w: 1,
                        h: 1,
                    },
                    WHITE,
                );
            }
        }
        // The sprite batch orders draws by a texture's first use, so a row
        // texture created after the font would be composited over the text.
        // Prime every size the current screen can need before any text.
        let mut sizes = vec![(content.w, row_h - 6)];
        if let Screen::Detail(index) = menu.ui.screen.unwrap_or(Screen::Mods) {
            if let Some(entry) = menu.mods.get(index) {
                for rect in row_rects(&entry.rows, content, row_h, menu.ui.scroll) {
                    sizes.push((rect.w, row_h - 6));
                }
            }
        }
        for (w, h) in sizes {
            let texture = ensure_row_tex(menu.create_tex, w.max(4), h.max(4));
            if !texture.is_null() {
                (menu.draw_rect)(
                    batch,
                    texture,
                    Rect {
                        x: -1000,
                        y: -1000,
                        w: 1,
                        h: 1,
                    },
                    WHITE,
                );
            }
        }
    }
    if LAST_PRESS_NEW.swap(false, Ordering::Relaxed) {
        trace_line(&format!(
            "press x={} y={} panel={} {} {} {} back={} {} {} {} hit={}",
            LAST_PRESS_X.load(Ordering::Relaxed),
            LAST_PRESS_Y.load(Ordering::Relaxed),
            panel.x,
            panel.y,
            panel.w,
            panel.h,
            back_rect(panel).x,
            back_rect(panel).y,
            back_rect(panel).w,
            back_rect(panel).h,
            LAST_PRESS_HIT.load(Ordering::Relaxed),
        ));
    }
    if DRAW_TRACES.load(Ordering::Relaxed) <= 6 {
        trace_line(&format!(
            "draw: panel {} {} {} {}",
            panel.x, panel.y, panel.w, panel.h
        ));
    }
    if let Some(handle) = cached_text(menu, "模组设置") {
        // Touch the font texture off screen before any of our own textures, so
        // the batch always composites text above panel and row backgrounds.
        text(handle, -1000, -1000, 0.1, 0.0, WHITE);
    }
    paint(menu.panel_tex, panel.x, panel.y, panel.w, panel.h);
    let screen = menu.ui.screen.unwrap_or(Screen::Mods);
    let heading = match screen {
        Screen::Mods => "模组设置".to_owned(),
        Screen::Detail(index) => menu
            .mods
            .get(index)
            .map(|entry| entry.name())
            .unwrap_or_default(),
    };
    let author_layout = match screen {
        Screen::Detail(index) => menu
            .mods
            .get(index)
            .map(|entry| entry.layout.is_some())
            .unwrap_or(false),
        Screen::Mods => false,
    };
    // A layout carries its own headings; drawing ours too would double the text.
    let heading = if author_layout {
        None
    } else {
        cached_text(menu, &heading)
    };
    let back_area = back_rect(panel);
    let back_text = text_handle(
        menu,
        if screen == Screen::Mods {
            "关闭"
        } else {
            "返回"
        },
    );
    paint(
        menu.track_tex,
        back_area.x,
        back_area.y,
        back_area.w,
        back_area.h,
    );
    if let Some(handle) = back_text {
        text(
            handle,
            back_area.x + back_area.w / 2,
            back_area.y + back_area.h / 2,
            0.95,
            0.5,
            ROW_TEXT,
        );
    }
    if let Some(handle) = heading {
        text(
            handle,
            panel.x + panel.w / 2,
            panel.y + panel.h / 20,
            1.3,
            0.5,
            ROW_TEXT,
        );
    }
    if !author_layout {
        paint(
            menu.track_tex,
            panel.x + 12,
            panel.y + panel.h / 10 - 6,
            panel.w - 24,
            2,
        );
    }

    let content = content_rect(panel);
    let row_h = row_height(panel);
    let total = screen_height(menu, row_h);
    let max_scroll = (total - content.h).max(0) as f32;
    let scroll = menu.ui.scroll.clamp(0.0, max_scroll);

    match screen {
        Screen::Mods => {
            if menu.mods.is_empty() {
                if let Some(handle) = cached_text(menu, "还没有模组声明设置项") {
                    text(
                        handle,
                        content.x + content.w / 2,
                        content.y + content.h / 3,
                        1.0,
                        0.5,
                        ROW_TEXT,
                    );
                }
            }
            let entries: Vec<(String, String)> = menu
                .mods
                .iter()
                .map(|entry| (entry.name(), format!("{} 项 >", entry.rows.len())))
                .collect();
            let mut visible: Vec<(i32, String, String)> = Vec::new();
            let mut y = content.y - scroll as i32;
            for (name, count) in entries.iter() {
                if (y + row_h) < content.y {
                    y += row_h;
                    continue;
                }
                if y > content.y + content.h {
                    break;
                }
                visible.push((y, name.clone(), count.clone()));
                y += row_h;
            }
            // Two passes on purpose: every tile goes down first, then every label.
            // Drawing a label between two tiles is what made the text look washed
            // out - the next tile lands on top of it in the same batch.
            for (row_y, _, _) in &visible {
                let row_tex = ensure_row_tex(menu.create_tex, content.w, row_h - 6);
                if !row_tex.is_null() {
                    paint(row_tex, content.x, *row_y, content.w, row_h - 6);
                }
            }
            for (row_y, name, count) in &visible {
                if let Some(handle) = text_handle(menu, name) {
                    text(
                        handle,
                        content.x + 16,
                        *row_y + (row_h - 6) / 2,
                        1.0,
                        0.0,
                        WHITE,
                    );
                }
                if let Some(handle) = text_handle(menu, count) {
                    text(
                        handle,
                        content.x + content.w - 16,
                        *row_y + (row_h - 6) / 2,
                        0.95,
                        1.0,
                        VALUE_TEXT,
                    );
                }
            }
        }
        Screen::Detail(index) => {
            trace_line(&format!("detail: draw start index={}", index));
            let rows: Vec<(String, String, RowKind, f32, u8)> = menu
                .mods
                .get(index)
                .map(|entry| {
                    entry
                        .rows
                        .iter()
                        .map(|row| {
                            (
                                row.label.clone(),
                                row.shown(),
                                row.kind.clone(),
                                row.fraction(),
                                control_mask(row),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            trace_line(&format!("detail: rows built n={}", rows.len()));
            let rects = row_rects(
                menu.mods
                    .get(index)
                    .map(|entry| entry.rows.as_slice())
                    .unwrap_or(&[]),
                content,
                row_h,
                scroll,
            );
            let layout_mode = menu
                .mods
                .get(index)
                .map(|entry| entry.layout.is_some())
                .unwrap_or(false);
            if layout_mode {
                draw_layout_page(menu, index, panel, &paint, &text);
            }
            for (row_index, (label, shown, kind, fraction, mask)) in rows.iter().enumerate() {
                if layout_mode {
                    break;
                }
                let Some(rect) = rects.get(row_index).copied() else {
                    continue;
                };
                let y = rect.y;
                if (y + row_h) < content.y || y > content.y + content.h {
                    continue;
                }
                let row_tex = ensure_row_tex(menu.create_tex, rect.w, row_h - 6);
                if !row_tex.is_null() {
                    paint(row_tex, rect.x, y, rect.w, row_h - 6);
                }
                if let Some(handle) = text_handle(menu, label) {
                    text(handle, rect.x + 16, y + (row_h - 6) / 2, 1.0, 0.0, WHITE);
                }
                let right = rect.x + rect.w - 20;
                match kind {
                    RowKind::Bool => {
                        let size = 22;
                        let box_x = right - size;
                        let box_y = y + (row_h - 6 - size) / 2;
                        paint(menu.track_tex, box_x, box_y, size, size);
                        if shown == "开" {
                            paint(menu.fill_tex, box_x + 4, box_y + 4, size - 8, size - 8);
                        }
                    }
                    RowKind::Int { .. } => {
                        if let Some(handle) = cached_text(menu, shown) {
                            text(
                                handle,
                                if mask & MASK_SLIDER != 0 && mask & MASK_STEPPER == 0 {
                                    slider_track(rect, row_h, false).x - 12
                                } else {
                                    right - 52
                                },
                                y + (row_h - 6) / 2,
                                1.0,
                                1.0,
                                VALUE_TEXT,
                            );
                        }
                        if mask & MASK_STEPPER != 0 {
                            let btn = 20;
                            let minus = (right - 118, y + (row_h - 6 - btn) / 2, btn, btn);
                            let plus = (right - btn, minus.1, btn, btn);
                            paint(menu.track_tex, minus.0, minus.1, btn, btn);
                            paint(menu.track_tex, plus.0, plus.1, btn, btn);
                            if let Some(handle) = cached_text(menu, "−") {
                                text(
                                    handle,
                                    minus.0 + btn / 2,
                                    minus.1 + btn / 2,
                                    0.95,
                                    0.5,
                                    ROW_TEXT,
                                );
                            }
                            if let Some(handle) = cached_text(menu, "+") {
                                text(
                                    handle,
                                    plus.0 + btn / 2,
                                    plus.1 + btn / 2,
                                    0.95,
                                    0.5,
                                    ROW_TEXT,
                                );
                            }
                        }
                        if mask & MASK_SLIDER != 0 {
                            let track = slider_track(rect, row_h, mask & MASK_STEPPER != 0);
                            let groove = (row_h / 3).clamp(8, 18);
                            let grip_w = slider_grip(row_h, track);
                            let grip_h = (grip_w * 4 / 3).min(row_h - 8);
                            let cy = track.y + track.h / 2;
                            paint(menu.slide_tex, track.x, cy - groove / 2, track.w, groove);
                            let travel = (track.w - grip_w).max(1);
                            let thumb_x = track.x + (travel as f32 * fraction) as i32;
                            paint(menu.thumb_tex, thumb_x, cy - grip_h / 2, grip_w, grip_h);
                        }
                    }
                    RowKind::Enum(_) => {
                        if let Some(handle) = cached_text(menu, shown) {
                            text(
                                handle,
                                right - 24,
                                y + (row_h - 6) / 2,
                                1.0,
                                1.0,
                                VALUE_TEXT,
                            );
                        }
                        if let Some(handle) = cached_text(menu, "<") {
                            text(handle, right - 120, y + (row_h - 6) / 2, 1.2, 0.5, ROW_TEXT);
                        }
                        if let Some(handle) = cached_text(menu, ">") {
                            text(handle, right - 6, y + (row_h - 6) / 2, 1.2, 0.5, ROW_TEXT);
                        }
                    }
                }
            }
        }
    }

    if DRAW_TRACES.load(Ordering::Relaxed) <= 6 {
        trace_line("draw: content done");
    }
    {
        let (track, thumb) = scroll_thumb(panel, total.max(content.h), content.h, scroll);
        paint(menu.track_tex, track.x, track.y, track.w, track.h);
        if total > content.h {
            paint(menu.fill_tex, thumb.x, thumb.y, thumb.w, thumb.h);
        }
    }

    if let Some(handle) = text_handle(menu, "上下拖动可滚动列表") {
        text(
            handle,
            panel.x + panel.w / 2,
            panel.y + panel.h - 20,
            0.8,
            0.5,
            ROW_TEXT,
        );
    }

    let _ = (mouse_x, mouse_y);
}

extern "C" fn on_pause_offsets_post(_: Handle, args: *mut Handle, _: Handle, _: *const c_void) {
    unsafe {
        if args.is_null() || (*args).is_null() || (*args).cast::<u8>().read() == 0 {
            return;
        }
        let field = |slot: &AtomicUsize| slot.load(Ordering::Relaxed) as Handle;
        let Some(set) = super::patchlib_field_set_value else {
            return;
        };
        let instance_field = field(&PAUSE_LAYOUT_INSTANCE_FIELD);
        let backing_field = field(&PAUSE_BACKING_FIELD);
        let size_field = field(&PAUSE_BACKING_SIZE_FIELD);
        let location_field = field(&PAUSE_BACKING_LOCATION_FIELD);
        if [instance_field, backing_field, size_field, location_field].contains(&ptr::null_mut()) {
            return;
        }
        let Some(root) =
            read_value::<Handle>(instance_field, ptr::null_mut()).filter(|value| !value.is_null())
        else {
            return;
        };
        let Some(backing) =
            read_value::<Handle>(backing_field, root).filter(|value| !value.is_null())
        else {
            return;
        };
        let (Some(mut size), Some(mut location)) = (
            read_value::<[f32; 2]>(size_field, backing),
            read_value::<[f32; 2]>(location_field, backing),
        ) else {
            return;
        };
        let button_location = field(&LOCATION_FIELD);
        let home_field = field(&PAUSE_HOME_FIELD);
        let bestiary_field = field(&PAUSE_BESTIARY_FIELD);
        if [button_location, home_field, bestiary_field].contains(&ptr::null_mut()) {
            return;
        }
        let read_button_y = |button_field| {
            let button = read_value::<Handle>(button_field, root)?;
            if button.is_null() {
                return None;
            }
            read_value::<[f32; 2]>(button_location, button).map(|position| position[1])
        };
        let (Some(home_y), Some(bestiary_y)) =
            (read_button_y(home_field), read_button_y(bestiary_field))
        else {
            return;
        };
        let extra = home_y - bestiary_y;
        if !extra.is_finite() || extra <= 0.0 {
            return;
        }
        PAUSE_ENTRY_Y.store((home_y + extra).round() as i32, Ordering::Relaxed);
        // The native panel draws from its center. Move the center down by
        // half the additional height so the top and existing rows stay aligned.
        size[1] += extra;
        location[1] += extra * 0.5;
        set(size_field, backing, ptr::from_mut(&mut size).cast());
        set(location_field, backing, ptr::from_mut(&mut location).cast());
    }
}

extern "C" fn on_pause_menu_pre(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    // Read-only, allocation-free: everything else happens in the post hook, where
    // the managed heap is safe to touch.
    unsafe {
        if let Ok(mut guard) = MENU.lock() {
            if let Some(menu) = guard.as_mut() {
                let pending = PENDING_IME.swap(-1, Ordering::Relaxed);
                if pending >= 0 && menu.ui.ime.is_none() {
                    open_ime(menu, pending as usize);
                }
                if let (Some(w), Some(h), Some(x), Some(y), Some(pressed)) = (
                    read_slot_i32(menu.screen_w),
                    read_slot_i32(menu.screen_h),
                    read_slot_i32(menu.mouse_x),
                    read_slot_i32(menu.mouse_y),
                    read_slot_bool(menu.mouse_left),
                ) {
                    let _ = (w, h);
                    FRAME_X.store(x, Ordering::Relaxed);
                    FRAME_Y.store(y, Ordering::Relaxed);
                    FRAME_PRESSED.store(pressed, Ordering::Relaxed);
                }
                // Swallow the pointer *before* the pause menu body reads it. Clearing
                // from the post hook only is too late: the vanilla rows have already
                // seen the press by then, which is what "clicks go through" looked like.
                if PANEL_OPEN.load(Ordering::Relaxed) {
                    set_mouse_left(false);
                }
            }
        }
    }
    false
}

type WorkshopRows = [(Handle, [f32; 2]); 6];

thread_local! {
    static WORKSHOP_ROWS: std::cell::Cell<Option<WorkshopRows>> = const { std::cell::Cell::new(None) };
}

extern "C" fn on_main_menu_pre(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    if WORKSHOP_OPEN.load(Ordering::Relaxed) {
        return true;
    }
    unsafe { compact_workshop_rows() };
    false
}

unsafe fn compact_workshop_rows() {
    let Ok(guard) = WORKSHOP_MENU.lock() else {
        return;
    };
    let Some(layout) = guard.as_ref().and_then(|menu| menu.workshop_layout) else {
        return;
    };
    let Some(set) = super::patchlib_field_set_value else {
        return;
    };
    let field = LOCATION_FIELD.load(Ordering::Relaxed) as Handle;
    if field.is_null() || layout.rows.contains(&ptr::null_mut()) {
        return;
    }
    let Some(root) =
        read_value::<Handle>(layout.instance, ptr::null_mut()).filter(|root| !root.is_null())
    else {
        return;
    };
    let mut rows = [(ptr::null_mut(), [0.0; 2]); 6];
    for (slot, row_field) in rows.iter_mut().zip(layout.rows) {
        let Some(button) = read_value::<Handle>(row_field, root).filter(|button| !button.is_null())
        else {
            return;
        };
        let Some(position) = read_value::<[f32; 2]>(field, button) else {
            return;
        };
        *slot = (button, position);
    }
    let top = rows[0].1[1];
    if !rows.windows(2).all(|pair| pair[0].1[1] < pair[1].1[1]) {
        return;
    }
    for (button, mut position) in rows {
        position[1] = top + (position[1] - top) * (5.0 / 6.0);
        set(field, button, ptr::from_mut(&mut position).cast());
    }
    WORKSHOP_ROWS.set(Some(rows));
}

extern "C" fn on_main_menu_post(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    unsafe {
        if !in_main_menu() {
            WORKSHOP_OPEN.store(false, Ordering::Relaxed);
            return;
        }
        let Ok(mut guard) = WORKSHOP_MENU.lock() else {
            return;
        };
        if guard.is_none() {
            let logs = LOGS_DIR.load(Ordering::Relaxed) as *const c_char;
            if logs.is_null() {
                return;
            }
            *guard = install_menu(logs);
        }
        let Some(menu) = guard.as_mut() else { return };
        let rows = WORKSHOP_ROWS.take();
        if let Some(rows) = rows {
            if let Some(set) = super::patchlib_field_set_value {
                let field = LOCATION_FIELD.load(Ordering::Relaxed) as Handle;
                for (button, mut position) in rows {
                    set(field, button, ptr::from_mut(&mut position).cast());
                }
            }
        }
        draw_workshop(menu, rows.is_some());
    }
}

unsafe fn draw_workshop(menu: &mut Menu, compacted: bool) {
    let Some(layout) = menu.workshop_layout else {
        WORKSHOP_OPEN.store(false, Ordering::Relaxed);
        return;
    };
    let Some(root) =
        read_value::<Handle>(layout.instance, ptr::null_mut()).filter(|value| !value.is_null())
    else {
        return;
    };
    let Some(button) = read_value::<Handle>(layout.settings, root).filter(|value| !value.is_null())
    else {
        return;
    };
    let location_field = LOCATION_FIELD.load(Ordering::Relaxed) as Handle;
    let address = TXN_DRAW.load(Ordering::Relaxed);
    let Some(set) = super::patchlib_field_set_value else {
        return;
    };
    if location_field.is_null() || address == 0 {
        return;
    }
    let Some(position) = read_value::<[f32; 2]>(location_field, button) else {
        return;
    };
    let open = WORKSHOP_OPEN.load(Ordering::Relaxed);
    if !open && !compacted {
        return;
    }
    let draw: unsafe extern "C" fn(
        Handle,
        Handle,
        Handle,
        u8,
        *mut f32,
        u8,
        u8,
        u8,
        u8,
        Handle,
    ) -> i32 = std::mem::transmute(address);
    let native_button = |label, mut target: [f32; 2]| {
        let mut scale = 1.0;
        set(location_field, button, ptr::from_mut(&mut target).cast());
        let state = draw(
            button,
            ptr::null_mut(),
            label,
            0,
            &mut scale,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
        );
        let mut original = position;
        set(location_field, button, ptr::from_mut(&mut original).cast());
        state == 0
    };
    if !open {
        if native_button(layout.labels[0], position) {
            WORKSHOP_OPEN.store(true, Ordering::Relaxed);
            emit("workshop_opened", 0);
        }
        return;
    }

    let Some(batch) =
        read_value::<Handle>(menu.batch, ptr::null_mut()).filter(|value| !value.is_null())
    else {
        return;
    };
    let width = read_slot_i32(menu.screen_w).unwrap_or(0);
    let height = read_slot_i32(menu.screen_h).unwrap_or(0);
    if width <= 0 || height <= 0 {
        return;
    }
    let mut panel = panel_rect(width, height);
    let inset = panel.w / 7;
    panel.x += inset;
    panel.w -= inset * 2;
    (menu.draw_rect)(batch, menu.fill_tex, panel, WHITE);
    (menu.draw_rect)(
        batch,
        menu.panel_tex,
        Rect {
            x: panel.x + 2,
            y: panel.y + 2,
            w: panel.w - 4,
            h: panel.h - 4,
        },
        WHITE,
    );
    let draw_text = menu.draw_text;
    let text = |label, y, scale| {
        draw_text(
            batch,
            label,
            (panel.x + panel.w / 2) as f32,
            y as f32,
            ROW_TEXT,
            scale,
            0.5,
            0.5,
            -1,
        );
    };
    let footer = [position[0], position[1] - 38.0];
    let viewing_mods = menu.workshop_mods.is_some();
    text(
        layout.labels[usize::from(viewing_mods)],
        panel.y + panel.h / 10,
        1.15,
    );
    if let Some(entries) = menu.workshop_mods.as_ref() {
        let first = menu.workshop_page * 5;
        let labels: Vec<_> = entries
            .iter()
            .skip(first)
            .take(5)
            .map(|entry| cached_text(menu, entry))
            .collect();
        for (index, label) in labels.into_iter().enumerate() {
            if let Some(label) = label {
                text(label, panel.y + panel.h * (index as i32 + 2) / 9, 0.78);
            }
        }
        if entries.len() > 5 {
            if let Some(label) = cached_text(menu, "下一页") {
                if native_button(label, [footer[0], footer[1] - 40.0]) {
                    menu.workshop_page = (menu.workshop_page + 1) % entries.len().div_ceil(5);
                }
            }
        }
    } else {
        for (index, label) in layout.labels[2..6].iter().enumerate() {
            text(*label, panel.y + panel.h * (index as i32 + 3) / 9, 0.85);
        }
        if native_button(layout.labels[1], [footer[0], footer[1] - 42.0]) {
            let mut entries: Vec<_> = crate::mods()
                .lock()
                .map(|mods| {
                    mods.iter()
                        .filter(|(_, entry)| entry.initialized && !entry.cleanup_pending)
                        .map(|(id, _)| String::from_utf8_lossy(id).into_owned())
                        .collect()
                })
                .unwrap_or_default();
            entries.sort();
            if entries.is_empty() {
                entries.push("当前没有运行中的 Rust 模组".to_owned());
            }
            for entry in &entries {
                text_handle(menu, entry);
            }
            text_handle(menu, "下一页");
            menu.workshop_page = 0;
            menu.workshop_mods = Some(entries);
            return;
        }
    }
    if native_button(layout.labels[6], footer) && menu.workshop_mods.take().is_none() {
        WORKSHOP_OPEN.store(false, Ordering::Relaxed);
        emit("workshop_closed", 0);
    }
}

extern "C" fn on_pause_menu_post(instance: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    PAUSE_INSTANCE.store(instance as usize, Ordering::Relaxed);
    unsafe {
        if in_main_menu() {
            reset_menu("world unloaded");
            return;
        }
        let needs_menu = match MENU.lock() {
            Ok(guard) => guard.is_none(),
            Err(_) => false,
        };
        if needs_menu {
            let dir = LOGS_DIR.load(Ordering::Relaxed) as *const c_char;
            if !dir.is_null() {
                let menu = install_menu(dir);
                if let Ok(mut guard) = MENU.lock() {
                    *guard = menu;
                }
            }
        }
        dump_vanilla_layout();
        draw_menu()
    }
}

/// Pre hook on the vanilla `GUITransactionButton$$Draw` the pause menu calls.
/// Read-only and allocation-free: captures the layout pointer the game itself
/// passes so `try_native_entry` can borrow the exact same object instead of an
/// element from `_items`, which turned out to be a different (hollow) object.
extern "C" fn on_txn_draw_pre(
    instance: Handle,
    args: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    unsafe {
        if !args.is_null() {
            VANILLA_REAL_LAYOUT.store(*args as usize, Ordering::Relaxed);
        }
        VANILLA_REAL_INSTANCE.store(instance as usize, Ordering::Relaxed);
    }
    false
}

extern "C" fn on_shutdown_ui(_: Handle, object: *mut Handle, _: Handle, _: *const c_void) {
    emit("shutdown_ui", object as usize);
    reset_menu("settings ui shut down");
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
    resolve_touch_api();
    resolve_ime();
    trace(&format!(
        "probe: touch api instance={} num={} get={} pos={} down={} adjust={}",
        CM_INSTANCE_FIELD.load(Ordering::Relaxed) != 0,
        CM_NUM_METHOD.load(Ordering::Relaxed) != 0,
        CM_GET_METHOD.load(Ordering::Relaxed) != 0,
        CURSOR_POS_FIELD.load(Ordering::Relaxed) != 0,
        CURSOR_DOWN_FIELD.load(Ordering::Relaxed) != 0,
        ADJUST_SCREEN_METHOD.load(Ordering::Relaxed) != 0,
    ));
    // A Rust panic unwinds through the FFI frames and takes the game down with
    // it, so leave the panic message in logcat before anything else runs.
    let log_dir = logs_dir as usize;
    std::panic::set_hook(Box::new(move |info| {
        let message = format!("PROBE PANIC: {info}");
        let _ = crate::write_log(log_dir as *const c_char, 2, message.as_ptr(), message.len());
    }));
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
    let main_menu = class(c"GUIMainMenu");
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
        "pause_menu_offsets",
        pause_menu,
        c"SetupOffsets",
        1,
        on_noop,
        Some(on_pause_offsets_post),
    );
    try_hook(
        "main_menu_workshop",
        main_menu,
        c"Draw",
        0,
        on_main_menu_pre,
        Some(on_main_menu_post),
    );
    try_hook(
        "pause_menu_draw",
        pause_menu,
        c"Draw",
        0,
        on_pause_menu_pre,
        Some(on_pause_menu_post),
    );
    try_hook(
        "try_open",
        player,
        c"TryOpeningInGameOptionsBasedOnInput",
        0,
        on_try_open,
        None,
    );

    // Textures and native method pointers are resolved lazily on the first
    // pause-menu draw: creating a Texture2D before the GraphicsDevice exists
    // takes the process down.
    LOGS_DIR.store(logs_dir as usize, Ordering::Relaxed);

    if let Some(getter) = patchlib_type_get_method_by_param_names {
        let method = getter(main, c"get_gameMenu".as_ptr(), 0, ptr::null());
        if !method.is_null() {
            GAME_MENU_GETTER.store(method as usize, Ordering::Relaxed);
        }
    }
    if let Some(by_count) = weapon::patchlib_type_get_method_by_param_count {
        let method = by_count(main, c"set_mouseLeft".as_ptr(), 1);
        if !method.is_null() {
            MOUSE_LEFT_SETTER.store(method as usize, Ordering::Relaxed);
        }
    }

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
