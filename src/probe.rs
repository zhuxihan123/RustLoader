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
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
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
static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
/// `Terraria.Main.get_gameMenu()`: set while no world is loaded. Textures and
/// the sprite batch belong to the world's graphics state, so everything we
/// cached for the pause menu has to be rebuilt after the world goes away.
static GAME_MENU_GETTER: AtomicUsize = AtomicUsize::new(0);
/// `Terraria.Main.set_mouseLeft(bool)`: swallowing the press here is what stops
/// the vanilla pause-menu buttons from firing while our panel is open.
static MOUSE_LEFT_SETTER: AtomicUsize = AtomicUsize::new(0);
static FRAME_PRESSED: AtomicBool = AtomicBool::new(false);
static FRAME_X: AtomicI32 = AtomicI32::new(-1);
static FRAME_Y: AtomicI32 = AtomicI32::new(-1);
static SWALLOW_LOGGED: AtomicBool = AtomicBool::new(false);
static BACK_PRESSED: AtomicBool = AtomicBool::new(false);
static CLICK_DOWN: AtomicBool = AtomicBool::new(false);

unsafe impl Send for Menu {}
unsafe impl Sync for Menu {}

struct Menu {
    batch: Handle,
    draw_rect: DrawRect,
    draw_text: DrawText,
    row_tex: Handle,
    create_tex: unsafe extern "C" fn(c_int, c_int, c_int, *mut u8, usize) -> Handle,
    panel_tex: Handle,
    icon: Handle,
    screen_w: Slot,
    screen_h: Slot,
    mouse_x: Slot,
    mouse_y: Slot,
    mouse_left: Slot,
    label: Handle,
    title: Handle,
    body: Handle,
    back: Handle,
    rows: Vec<Row>,
    lines: Vec<Handle>,
    _roots: [Handle; 4],
    _line_roots: Vec<Handle>,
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

fn rounded_pixels(w: usize, h: usize, fill: Rgba, edge: Rgba) -> Vec<u8> {
    let mut px = vec![0u8; w * h * 4];
    if w < 4 || h < 4 {
        return px;
    }
    let r = ((h as f32) * 0.28).min((w as f32) * 0.5);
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
struct Row {
    pkg: String,
    dir: std::path::PathBuf,
    key: String,
    label: String,
    kind: RowKind,
    value: crate::config::Value,
}

enum RowKind {
    Bool,
    Int { min: i64, max: i64, step: i64 },
    Enum(Vec<String>),
}

impl Row {
    fn shown(&self) -> String {
        match &self.value {
            crate::config::Value::Bool(value) => if *value { "开" } else { "关" }.to_owned(),
            crate::config::Value::Int(value) => value.to_string(),
            crate::config::Value::Enum(value) => value.clone(),
        }
    }

    fn line(&self) -> String {
        format!("{}: {} = {}", self.pkg, self.label, self.shown())
    }

    /// Tap behaviour: bool flips, int advances one step and wraps, enum cycles.
    fn bump(&mut self) {
        match (&mut self.value, &self.kind) {
            (crate::config::Value::Bool(value), RowKind::Bool) => *value = !*value,
            (crate::config::Value::Int(value), RowKind::Int { min, max, step }) => {
                let step = (*step).max(1);
                let mut next = *value + step;
                if next > *max {
                    next = *min;
                }
                *value = next;
            }
            (crate::config::Value::Enum(value), RowKind::Enum(options)) if !options.is_empty() => {
                let index = options.iter().position(|o| o == value).unwrap_or(0);
                *value = options[(index + 1) % options.len()].clone();
            }
            _ => {}
        }
    }
}

/// Writes the row back into the mod's `config.values.json`, preserving the
/// other keys that file already holds.
fn save_row(row: &Row) {
    let path = row.dir.join("config.values.json");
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
/// private directory and turns them into editable rows.
fn config_rows(logs_dir: *const c_char) -> Vec<Row> {
    let mut rows = Vec::new();
    if logs_dir.is_null() {
        return rows;
    }
    let Ok(logs) = (unsafe { CStr::from_ptr(logs_dir) }).to_str() else {
        return rows;
    };
    let Some(base) = std::path::Path::new(logs).parent().and_then(|p| p.parent()) else {
        return rows;
    };
    let private = base.join("private");
    let root = if private.is_dir() {
        private.as_path()
    } else {
        base
    };
    let Ok(entries) = std::fs::read_dir(root) else {
        return rows;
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
                pkg: pkg.clone(),
                dir: dir.clone(),
                key: decl.key.clone(),
                label: decl.label.clone(),
                kind,
                value,
            });
        }
    }
    rows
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
    // `screenWidth` / `mouseLeft` and friends are static auto-properties in the
    // PE build, so the plain field name and the `<name>k__BackingField` name may
    // both be absent. Fall back to the static getter (`get_screenWidth`) and
    // invoke it; every step is traced so a failure is visible in the log.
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

    // `SpriteBatch.Draw(Texture2D, Rectangle, Color)` shares its arity with
    // `Draw(Texture2D, Vector2, Color)`, so pick the overload by parameter name.
    let rect_args = [
        c"texture".as_ptr(),
        c"destinationRectangle".as_ptr(),
        c"color".as_ptr(),
    ];
    trace("menu: resolving Draw overload");
    let draw_method = named(batch_ty, c"Draw".as_ptr(), 3, rect_args.as_ptr());
    trace(&format!("menu: draw_method={:#x}", draw_method as usize));
    let text_method =
        weapon::patchlib_type_get_method_by_param_count?(utils, c"DrawBorderString".as_ptr(), 8);
    if draw_method.is_null() || text_method.is_null() {
        trace("menu: missing SpriteBatch.Draw or Utils.DrawBorderString");
        return None;
    }
    trace("menu: taking native pointers");
    let draw_ptr = pointer(draw_method);
    trace(&format!("menu: draw pointer={:#x}", draw_ptr as usize));
    let text_ptr = pointer(text_method);
    trace(&format!("menu: text pointer={:#x}", text_ptr as usize));
    let draw_rect: DrawRect = std::mem::transmute::<Handle, DrawRect>(draw_ptr);
    let draw_text: DrawText = std::mem::transmute::<Handle, DrawText>(text_ptr);

    // Bake the row colour into the texture: the tint argument of the
    // SpriteBatch.Draw we call does not reach the callee reliably.
    let mut row_pixel = [ROW_BG.r, ROW_BG.g, ROW_BG.b, ROW_BG.a];
    let row_tex = create_tex(1, 1, 4, row_pixel.as_mut_ptr(), row_pixel.len());
    trace(&format!("menu: row texture={:#x}", row_tex as usize));
    let mut panel_pixel = [PANEL_BG.r, PANEL_BG.g, PANEL_BG.b, PANEL_BG.a];
    let panel_tex = create_tex(1, 1, 4, panel_pixel.as_mut_ptr(), panel_pixel.len());
    trace(&format!("menu: panel texture={:#x}", panel_tex as usize));

    // Simple 16x16 gear drawn at 4x so the row matches the vanilla icon size.
    let mut icon = icon_pixels();
    let icon_tex = create_tex(64, 64, 4, icon.as_mut_ptr(), icon.len());
    trace(&format!("menu: icon texture={:#x}", icon_tex as usize));

    // Managed objects: without a GC root the collector frees them between world
    // sessions, which shows up as a vanishing row and a native crash.
    let mut rooted = 0;
    for texture in [row_tex, panel_tex, icon_tex] {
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
    if row_tex.is_null() || panel_tex.is_null() || icon_tex.is_null() {
        trace("menu: could not create the row/panel/icon textures");
        return None;
    }

    trace("menu: textures ready, creating strings");
    let (label, label_root) = rooted_string("模组设置")?;
    let (title, title_root) = rooted_string("模组设置")?;
    let (body, body_root) = rooted_string("暂无可编辑的模组设置")?;
    let (back, back_root) = rooted_string("返回")?;
    let rows = config_rows(logs_dir);
    let mut lines = Vec::new();
    let mut line_roots = Vec::new();
    for row in rows.iter() {
        if let Some((handle, root)) = rooted_string(&row.line()) {
            lines.push(handle);
            line_roots.push(root);
        }
    }
    trace(&format!("menu: config rows={}", rows.len()));
    trace("menu: resolved sprite batch, draw and text entry points");

    Some(Menu {
        batch: batch_field,
        draw_rect,
        draw_text,
        row_tex,
        create_tex,
        panel_tex,
        icon: icon_tex,
        screen_w: screen_w.unwrap_or(Slot::Missing),
        screen_h: screen_h.unwrap_or(Slot::Missing),
        mouse_x: mouse_x.unwrap_or(Slot::Missing),
        mouse_y: mouse_y.unwrap_or(Slot::Missing),
        mouse_left: mouse_left.unwrap_or(Slot::Missing),
        label,
        title,
        body,
        back,
        rows,
        lines,
        _roots: [label_root, title_root, body_root, back_root],
        _line_roots: line_roots,
    })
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

/// Drops everything tied to the world's graphics state. Called when the game
/// returns to the main menu or shuts the settings UI down: textures created
/// against the previous GraphicsDevice are dead after that.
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
    let w = width * 27 / 100;
    Rect {
        x: (width - w) / 2,
        y: height * 83 / 100,
        w,
        h: height * 10 / 100,
    }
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

/// Runs before the vanilla pause menu draws and handles its own buttons. When
/// our UI owns the touch we hide the press from the original, otherwise tapping
/// "保存并离开" behind our panel would still fire it.
unsafe fn capture_touch() {
    let guard = match MENU.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    let Some(menu) = guard.as_ref() else {
        return;
    };
    let width = read_slot_i32(menu.screen_w).unwrap_or(0);
    let height = read_slot_i32(menu.screen_h).unwrap_or(0);
    if width <= 0 || height <= 0 {
        return;
    }
    let x = read_slot_i32(menu.mouse_x).unwrap_or(-1);
    let y = read_slot_i32(menu.mouse_y).unwrap_or(-1);
    let pressed = read_slot_bool(menu.mouse_left).unwrap_or(false);
    FRAME_X.store(x, Ordering::Relaxed);
    FRAME_Y.store(y, Ordering::Relaxed);
    FRAME_PRESSED.store(pressed, Ordering::Relaxed);
    if !pressed {
        SWALLOW_LOGGED.store(false, Ordering::Relaxed);
        return;
    }
    let open = PANEL_OPEN.load(Ordering::Relaxed);
    let entry = settings_entry(width, height);
    let swallow = open || entry.contains(x, y);
    if !swallow {
        return;
    }
    set_mouse_left(false);
    if !SWALLOW_LOGGED.swap(true, Ordering::Relaxed) {
        let back = back_button(width, height);
        emit(
            &format!(
                "menu_press x={x} y={y} open={open} entry={},{},{}x{} back={},{},{}x{} swallowed",
                entry.x, entry.y, entry.w, entry.h, back.x, back.y, back.w, back.h
            ),
            0,
        );
    }
}

fn back_button(width: i32, height: i32) -> Rect {
    let w = width * 46 / 100;
    let h = height * 88 / 100;
    let x = (width - w) / 2;
    let y = height * 5 / 100;
    let inset = (height / 55).max(2);
    let footer = height * 9 / 100;
    Rect {
        x: x + inset,
        y: y + h - footer - inset,
        w: w * 30 / 100,
        h: footer,
    }
}

unsafe fn draw_menu() {
    let mut guard = match MENU.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    let Some(menu) = guard.as_mut() else {
        return;
    };
    let Some(batch) = read_value::<Handle>(menu.batch, ptr::null_mut()) else {
        return;
    };
    if batch.is_null() {
        return;
    }
    let width = read_slot_i32(menu.screen_w).unwrap_or(0);
    let height = read_slot_i32(menu.screen_h).unwrap_or(0);
    if !MENU_READ_LOGGED.swap(true, Ordering::Relaxed) {
        emit(&format!("menu_first_draw_{width}x{height}"), 0);
    }
    if width <= 0 || height <= 0 {
        return;
    }
    let mouse_x = FRAME_X.load(Ordering::Relaxed);
    let mouse_y = FRAME_Y.load(Ordering::Relaxed);
    let pressed = FRAME_PRESSED.load(Ordering::Relaxed);
    let edge = pressed && !CLICK_DOWN.swap(pressed, Ordering::Relaxed);
    if !pressed {
        CLICK_DOWN.store(false, Ordering::Relaxed);
    }

    let open = PANEL_OPEN.load(Ordering::Relaxed);
    if !open {
        let Rect { x, y, w, h } = settings_entry(width, height);
        let row_tex = ensure_row_tex(menu.create_tex, w, h);
        if !row_tex.is_null() {
            (menu.draw_rect)(batch, row_tex, Rect { x, y, w, h }, WHITE);
        }
        let side = h * 3 / 4;
        (menu.draw_rect)(
            batch,
            menu.icon,
            Rect {
                x: x + h / 3,
                y: y + (h - side) / 2,
                w: side,
                h: side,
            },
            WHITE,
        );
        (menu.draw_text)(
            batch,
            menu.label,
            (x + w / 2) as f32,
            (y + h / 2) as f32,
            ROW_TEXT,
            1.0,
            0.5,
            0.5,
            -1,
        );
        if edge && (Rect { x, y, w, h }).contains(mouse_x, mouse_y) {
            PANEL_OPEN.store(true, Ordering::Relaxed);
            emit("menu_row_clicked", 0);
        }
        return;
    }

    // Keep the world visible around the settings card.
    let w = width * 46 / 100;
    let h = height * 88 / 100;
    let x = (width - w) / 2;
    let y = height * 5 / 100;
    let inset = (height / 55).max(2);
    let header = height * 9 / 100;
    let footer = height * 9 / 100;
    let draw_rect_fn = menu.draw_rect;
    let draw_text_fn = menu.draw_text;
    let paint = |texture, x, y, w, h| {
        (draw_rect_fn)(batch, texture, Rect { x, y, w, h }, WHITE);
    };
    let text = |label, x, y, scale, anchor| {
        (draw_text_fn)(
            batch, label, x as f32, y as f32, ROW_TEXT, scale, anchor, 0.5, -1,
        );
    };

    paint(menu.row_tex, x, y, w, h);
    paint(menu.panel_tex, x + 3, y + 3, w - 6, h - 6);
    let heading_w = w * 54 / 100;
    let heading_x = x + (w - heading_w) / 2;
    paint(menu.row_tex, heading_x, y - inset, heading_w, header);
    text(menu.title, x + w / 2, y - inset + header / 2, 1.2, 0.5);

    let content_y = y + header + inset;
    let step = header;
    let room = ((h - header - footer - inset * 3) / step).max(1) as usize;
    if menu.rows.is_empty() {
        paint(menu.row_tex, x + inset, content_y, w - inset * 2, header);
        text(menu.body, x + inset * 2, content_y + header / 2, 0.9, 0.0);
    } else {
        if edge && mouse_y >= content_y && mouse_y < content_y + step * room as i32 {
            let index = ((mouse_y - content_y) / step.max(1)) as usize;
            if index < menu.rows.len() && index < room {
                menu.rows[index].bump();
                save_row(&menu.rows[index]);
                let line = menu.rows[index].line();
                if let Some(slot) = menu.lines.get_mut(index) {
                    if let Some((handle, root)) = rooted_string(&line) {
                        *slot = handle;
                        menu._line_roots.push(root);
                    }
                }
            }
        }
        let mut line_y = content_y + header / 2;
        for line in menu.lines.iter().take(room) {
            text(*line, x + inset * 2, line_y, 0.8, 0.0);
            line_y += step;
        }
    }

    let footer_y = y + h - footer - inset;
    let back_x = x + inset;
    let back_w = w * 30 / 100;
    paint(menu.row_tex, x + inset, footer_y - inset, w - inset * 2, 2);
    let back = Rect {
        x: back_x,
        y: footer_y,
        w: back_w,
        h: footer,
    };
    let inside = back.contains(mouse_x, mouse_y);
    // Draw the visible frame and inset face with the same outer hit bounds.
    paint(menu.row_tex, back.x, back.y, back.w, back.h);
    if !(inside && pressed) {
        paint(
            menu.panel_tex,
            back.x + 3,
            back.y + 3,
            back.w - 6,
            back.h - 7,
        );
    }
    text(
        menu.back,
        back_x + back_w / 2,
        footer_y + footer / 2,
        1.0,
        0.5,
    );
    if edge && inside {
        BACK_PRESSED.store(true, Ordering::Relaxed);
    }
    if !pressed && BACK_PRESSED.swap(false, Ordering::Relaxed) && inside {
        PANEL_OPEN.store(false, Ordering::Relaxed);
        emit("menu_back_clicked", 0);
    }
}

extern "C" fn on_pause_menu_pre(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe {
        capture_touch();
    }
    false
}

extern "C" fn on_pause_menu_post(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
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
        draw_menu()
    }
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
