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
        atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering},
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
static LIST_FIELD: AtomicUsize = AtomicUsize::new(0);
static ITEMS_FIELD: AtomicUsize = AtomicUsize::new(0);
static LOCATION_FIELD: AtomicUsize = AtomicUsize::new(0);
static SCALE_FIELD: AtomicUsize = AtomicUsize::new(0);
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

struct Menu {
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
    dim_tex: Handle,
    mods: Vec<ModEntry>,
    ui: Ui,
    texts: std::collections::HashMap<String, (Handle, Handle)>,
    _roots: [Handle; 4],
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
    key: String,
    label: String,
    kind: RowKind,
    value: crate::config::Value,
}

#[derive(Clone)]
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
}

impl ModEntry {
    fn name(&self) -> String {
        self.pkg.rsplit('.').next().unwrap_or(&self.pkg).to_owned()
    }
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
            });
        }
        mods.push(ModEntry { pkg, dir, rows });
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

#[derive(Default)]
struct Ui {
    screen: Option<Screen>,
    scroll: f32,
    press_prev: bool,
    press_pos: Option<(i32, i32)>,
    press_hit: Option<Hit>,
    dragging: bool,
    slider: Option<usize>,
    keypad: Option<(usize, String)>,
}

fn panel_rect(width: i32, height: i32) -> Rect {
    let w = width * 82 / 100;
    let h = height * 86 / 100;
    Rect {
        x: (width - w) / 2,
        y: (height - h) / 2,
        w,
        h,
    }
}

fn back_rect(panel: Rect) -> Rect {
    Rect {
        x: panel.x + 12,
        y: panel.y + 8,
        w: 132,
        h: 38,
    }
}

fn content_rect(panel: Rect) -> Rect {
    Rect {
        x: panel.x + 14,
        y: panel.y + panel.h / 10 + 10,
        w: panel.w - 28,
        h: panel.h - panel.h / 10 - 62,
    }
}

fn row_height(panel: Rect) -> i32 {
    (panel.h / 9).clamp(38, 56)
}

fn slider_track(content: Rect, row_h: i32) -> Rect {
    Rect {
        x: content.x + 12,
        y: content.y + row_h - 12,
        w: content.w - 120,
        h: 6,
    }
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

fn keypad_rect(width: i32, height: i32) -> Rect {
    Rect {
        x: width / 5,
        y: height / 5,
        w: width * 3 / 5,
        h: height * 3 / 5,
    }
}

fn keypad_keys(pad: Rect) -> Vec<(Rect, &'static str)> {
    let mut keys = Vec::new();
    let labels: [[&str; 3]; 3] = [["7", "8", "9"], ["4", "5", "6"], ["1", "2", "3"]];
    let gap = 6;
    let cell_w = (pad.w - gap * 4) / 3;
    let cell_h = (pad.h - gap * 6) / 4;
    for (row, row_labels) in labels.iter().enumerate() {
        for (col, label) in row_labels.iter().enumerate() {
            keys.push((
                Rect {
                    x: pad.x + gap + col as i32 * (cell_w + gap),
                    y: pad.y + gap + row as i32 * (cell_h + gap),
                    w: cell_w,
                    h: cell_h,
                },
                *label,
            ));
        }
    }
    let bottom = pad.y + gap * 4 + cell_h * 3;
    keys.push((
        Rect {
            x: pad.x + gap,
            y: bottom,
            w: cell_w,
            h: cell_h,
        },
        "0",
    ));
    keys.push((
        Rect {
            x: pad.x + gap * 2 + cell_w,
            y: bottom,
            w: cell_w,
            h: cell_h,
        },
        "清除",
    ));
    keys.push((
        Rect {
            x: pad.x + gap * 3 + cell_w * 2,
            y: bottom,
            w: cell_w,
            h: cell_h,
        },
        "取消",
    ));
    let action = pad.y + gap * 5 + cell_h * 4;
    keys.push((
        Rect {
            x: pad.x + gap,
            y: action,
            w: pad.w - gap * 2,
            h: (pad.y + pad.h - gap - action).max(20),
        },
        "确定",
    ));
    keys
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
        }
        trace(&format!(
            "menu: vanilla fields list={} items={} loc={} scale={}",
            LIST_FIELD.load(Ordering::Relaxed) != 0,
            ITEMS_FIELD.load(Ordering::Relaxed) != 0,
            LOCATION_FIELD.load(Ordering::Relaxed) != 0,
            SCALE_FIELD.load(Ordering::Relaxed) != 0,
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
    let dim_tex = create_tex(1, 1, 4, dim_pixel.as_mut_ptr(), dim_pixel.len());
    let mut icon = icon_pixels();
    let icon_tex = create_tex(64, 64, 4, icon.as_mut_ptr(), icon.len());

    let mut rooted = 0;
    for texture in [panel_tex, track_tex, fill_tex, dim_tex, icon_tex] {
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
    if panel_tex.is_null() || track_tex.is_null() || fill_tex.is_null() || dim_tex.is_null() {
        trace("menu: could not create the panel textures");
        return None;
    }

    trace("menu: textures ready, creating strings");
    let (_label, label_root) = rooted_string("模组设置")?;
    let (_title, title_root) = rooted_string("模组设置")?;
    let (_body, body_root) = rooted_string("还没有模组声明设置项")?;
    let (_back, back_root) = rooted_string("返回")?;
    let mods = config_mods(logs_dir);
    trace(&format!("menu: config mods={}", mods.len()));

    let mut menu = Menu {
        batch: batch_field,
        draw_rect,
        draw_text,
        create_tex,
        panel_tex,
        icon: icon_tex,
        track_tex,
        fill_tex,
        dim_tex,
        screen_w: screen_w.unwrap_or(Slot::Missing),
        screen_h: screen_h.unwrap_or(Slot::Missing),
        mouse_x: mouse_x.unwrap_or(Slot::Missing),
        mouse_y: mouse_y.unwrap_or(Slot::Missing),
        mouse_left: mouse_left.unwrap_or(Slot::Missing),
        mods,
        ui: Ui::default(),
        texts: std::collections::HashMap::new(),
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
            let entry = menu.mods.get(entry_index)?;
            let row = entry.rows.get(index)?;
            let row_y = content.y + index as i32 * row_h - scroll as i32;
            let value = Rect {
                x: content.x + content.w * 45 / 100,
                y: row_y,
                w: content.w * 55 / 100 - 20,
                h: row_h,
            };
            let track = Rect {
                y: row_y + row_h - 12,
                ..slider_track(content, row_h)
            };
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
                    if track.contains(x, y) {
                        Some(Hit::Slider(index))
                    } else if minus.contains(x, y) {
                        Some(Hit::Step(index, -1))
                    } else if plus.contains(x, y) {
                        Some(Hit::Step(index, 1))
                    } else if value.contains(x, y) {
                        Some(Hit::Value(index))
                    } else {
                        None
                    }
                }
            }
        }
    }
}

unsafe fn apply_slider(menu: &mut Menu, index: usize, x: i32) {
    let Some(width) = read_slot_i32(menu.screen_w) else {
        return;
    };
    let Some(height) = read_slot_i32(menu.screen_h) else {
        return;
    };
    let panel = panel_rect(width, height);
    let content = content_rect(panel);
    let track = slider_track(content, row_height(panel));
    let fraction = ((x - track.x) as f32 / track.w.max(1) as f32).clamp(0.0, 1.0);
    let Some(Screen::Detail(entry_index)) = menu.ui.screen else {
        return;
    };
    let Some(entry) = menu.mods.get_mut(entry_index) else {
        return;
    };
    let Some(row) = entry.rows.get_mut(index) else {
        return;
    };
    if let Some((min, max, _)) = row.range() {
        row.set_int(min + ((max - min) as f32 * fraction) as i64);
    }
}

/// Runs before the vanilla pause menu draws and handles its own buttons.
unsafe fn capture_touch() {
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
    let x = read_slot_i32(menu.mouse_x).unwrap_or(-1);
    let y = read_slot_i32(menu.mouse_y).unwrap_or(-1);
    let pressed = read_slot_bool(menu.mouse_left).unwrap_or(false);
    FRAME_PRESSED.store(pressed, Ordering::Relaxed);
    FRAME_X.store(x, Ordering::Relaxed);
    FRAME_Y.store(y, Ordering::Relaxed);

    let open = PANEL_OPEN.load(Ordering::Relaxed);
    let edge = pressed && !menu.ui.press_prev;
    let release = !pressed && menu.ui.press_prev;
    let touch = entry_touch(width, height);
    let mut swallow = false;

    if !open {
        if edge && touch.contains(x, y) {
            PANEL_OPEN.store(true, Ordering::Relaxed);
            menu.ui.screen = Some(Screen::Mods);
            menu.ui.scroll = 0.0;
            emit("menu_opened", 0);
        }
        if touch.contains(x, y) {
            swallow = true;
        }
        if swallow {
            set_mouse_left(false);
        }
        menu.ui.press_prev = pressed;
        return;
    }

    let panel = panel_rect(width, height);
    if panel.contains(x, y) {
        swallow = true;
    }

    // Numeric keypad owns every touch while it is open.
    if let Some((row_index, buffer)) = menu.ui.keypad.clone() {
        swallow = true;
        if edge {
            for (rect, label) in keypad_keys(keypad_rect(width, height)) {
                if !rect.contains(x, y) {
                    continue;
                }
                match label {
                    "取消" => menu.ui.keypad = None,
                    "清除" => menu.ui.keypad = Some((row_index, String::new())),
                    "确定" => {
                        if let Ok(parsed) = buffer.parse::<i64>() {
                            if let Some(Screen::Detail(entry_index)) = menu.ui.screen {
                                if let Some(entry) = menu.mods.get_mut(entry_index) {
                                    if let Some(row) = entry.rows.get_mut(row_index) {
                                        row.set_int(parsed);
                                        save_row(&entry.dir, row);
                                    }
                                }
                            }
                        }
                        menu.ui.keypad = None;
                    }
                    digit => {
                        if buffer.len() < 6 {
                            menu.ui.keypad = Some((row_index, format!("{buffer}{digit}")));
                        }
                    }
                }
                break;
            }
        }
        if swallow {
            set_mouse_left(false);
        }
        menu.ui.press_prev = pressed;
        return;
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
        LAST_PRESS_HIT.store(
            match hit {
                Some(Hit::Back) => 1,
                Some(Hit::ModRow(_)) => 2,
                Some(Hit::Toggle(_)) => 3,
                Some(Hit::Cycle(_, _)) => 4,
                Some(Hit::Step(_, _)) => 5,
                Some(Hit::Slider(_)) => 6,
                Some(Hit::Value(_)) => 7,
                None => 0,
            },
            Ordering::Relaxed,
        );
        LAST_PRESS_NEW.store(true, Ordering::Relaxed);
        menu.ui.press_pos = Some((x, y));
        menu.ui.press_hit = hit;
        menu.ui.dragging = false;
        if let Some(Hit::Slider(index)) = hit {
            menu.ui.slider = Some(index);
            apply_slider(menu, index, x);
        }
        if !panel.contains(x, y) {
            menu.ui.press_hit = None;
        }
    } else if pressed {
        if let (Some(index), Some((_, last_y))) = (menu.ui.slider, menu.ui.press_pos) {
            apply_slider(menu, index, x);
            menu.ui.press_pos = Some((x, last_y));
        } else if let Some((last_x, last_y)) = menu.ui.press_pos {
            let dy = y - last_y;
            let dx = x - last_x;
            if menu.ui.dragging || dy.abs() > 6 || dx.abs() > 6 {
                menu.ui.dragging = true;
                menu.ui.scroll = (menu.ui.scroll - dy as f32).clamp(0.0, max_scroll);
                menu.ui.press_pos = Some((x, y));
            }
        }
    }

    if release {
        let tapped = menu
            .ui
            .press_pos
            .map(|(px, py)| (px - x).abs() + (py - y).abs() < 10)
            .unwrap_or(false);
        if !menu.ui.dragging && tapped {
            match menu.ui.press_hit {
                Some(Hit::Back) => {
                    match menu.ui.screen.unwrap_or(Screen::Mods) {
                        Screen::Detail(_) => menu.ui.screen = Some(Screen::Mods),
                        Screen::Mods => PANEL_OPEN.store(false, Ordering::Relaxed),
                    }
                    menu.ui.scroll = 0.0;
                    emit("menu_back", 0);
                }
                Some(Hit::ModRow(index)) => {
                    menu.ui.screen = Some(Screen::Detail(index));
                    menu.ui.scroll = 0.0;
                    emit("menu_mod_open", 0);
                }
                Some(Hit::Toggle(index)) => {
                    change_row(menu, index, |row| row.toggle());
                }
                Some(Hit::Cycle(index, direction)) => {
                    change_row(menu, index, |row| row.cycle(direction));
                }
                Some(Hit::Step(index, direction)) => {
                    change_row(menu, index, |row| row.step_by(direction));
                }
                Some(Hit::Value(index)) => {
                    menu.ui.keypad = Some((index, String::new()));
                }
                Some(Hit::Slider(_)) | None => {}
            }
        }
        if let (Some(index), Some(Screen::Detail(entry_index))) = (menu.ui.slider, menu.ui.screen) {
            if let Some(entry) = menu.mods.get_mut(entry_index) {
                if let Some(row) = entry.rows.get(index) {
                    save_row(&entry.dir, row);
                }
            }
        }
        menu.ui.slider = None;
        menu.ui.press_hit = None;
        menu.ui.press_pos = None;
        menu.ui.dragging = false;
    }

    if swallow {
        set_mouse_left(false);
    }
    menu.ui.press_prev = pressed;
    warm_texts(menu);
}

/// Applies an edit to one row of the open mod and writes it back.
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
    save_row(&entry.dir, row);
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

/// Creates every string the panel will want, outside of the draw callback.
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
    if !VANILLA_DUMPED.swap(true, Ordering::Relaxed) {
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
                            if !at(items, index, item) {
                                continue;
                            }
                            let element = (&raw mut item).cast::<u8>() as Handle;
                            let location = read_value::<[f32; 2]>(location_field, element)
                                .unwrap_or([-1.0, -1.0]);
                            let scale = read_value::<f32>(scale_field, element).unwrap_or(-1.0);
                            trace_line(&format!(
                                "vanilla: item {index} at {:.1},{:.1} scale {:.2}",
                                location[0], location[1], scale
                            ));
                        }
                    }
                }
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
    let heading = cached_text(menu, &heading);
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
    paint(
        menu.track_tex,
        panel.x + 12,
        panel.y + panel.h / 10 - 6,
        panel.w - 24,
        2,
    );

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
            let mut y = content.y - scroll as i32;
            for (name, count) in entries.iter() {
                if (y + row_h) < content.y {
                    y += row_h;
                    continue;
                }
                if y > content.y + content.h {
                    break;
                }
                let row_tex = ensure_row_tex(menu.create_tex, content.w, row_h - 6);
                if !row_tex.is_null() {
                    paint(row_tex, content.x, y, content.w, row_h - 6);
                }
                if let Some(handle) = cached_text(menu, name) {
                    text(
                        handle,
                        content.x + 14,
                        y + (row_h - 6) / 2,
                        1.05,
                        0.0,
                        ROW_TEXT,
                    );
                }
                if let Some(handle) = cached_text(menu, count) {
                    text(
                        handle,
                        content.x + content.w - 14,
                        y + (row_h - 6) / 2,
                        0.9,
                        1.0,
                        VALUE_TEXT,
                    );
                }
                y += row_h;
            }
        }
        Screen::Detail(index) => {
            let rows: Vec<(String, String, RowKind, f32)> = menu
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
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mut y = content.y - scroll as i32;
            for (label, shown, kind, fraction) in rows.iter() {
                if (y + row_h) < content.y {
                    y += row_h;
                    continue;
                }
                if y > content.y + content.h {
                    break;
                }
                let row_tex = ensure_row_tex(menu.create_tex, content.w, row_h - 6);
                if !row_tex.is_null() {
                    paint(row_tex, content.x, y, content.w, row_h - 6);
                }
                if let Some(handle) = cached_text(menu, label) {
                    text(
                        handle,
                        content.x + 14,
                        y + (row_h - 6) / 2,
                        1.0,
                        0.0,
                        ROW_TEXT,
                    );
                }
                let right = content.x + content.w - 20;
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
                                right - 52,
                                y + (row_h - 6) / 2,
                                1.0,
                                1.0,
                                VALUE_TEXT,
                            );
                        }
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
                        let track_y = y + row_h - 12;
                        paint(menu.track_tex, content.x + 12, track_y, content.w - 120, 6);
                        let filled = ((content.w - 120) as f32 * fraction) as i32;
                        paint(menu.fill_tex, content.x + 12, track_y, filled.max(2), 6);
                        paint(
                            menu.fill_tex,
                            content.x + 12 + filled.max(2) - 4,
                            track_y - 3,
                            8,
                            12,
                        );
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
                        if let Some(handle) = cached_text(menu, "‹") {
                            text(handle, right - 120, y + (row_h - 6) / 2, 1.2, 0.5, ROW_TEXT);
                        }
                        if let Some(handle) = cached_text(menu, "›") {
                            text(handle, right - 6, y + (row_h - 6) / 2, 1.2, 0.5, ROW_TEXT);
                        }
                    }
                }
                y += row_h;
            }
        }
    }

    if DRAW_TRACES.load(Ordering::Relaxed) <= 6 {
        trace_line("draw: content done");
    }
    // Debug overlay: mark the finger position and outline the hit areas so a
    // screenshot shows whether drawing and touch share one coordinate space.
    {
        let mx = FRAME_X.load(Ordering::Relaxed);
        let my = FRAME_Y.load(Ordering::Relaxed);
        if mx >= 0 && my >= 0 {
            paint(menu.fill_tex, mx - 12, my - 1, 24, 3);
            paint(menu.fill_tex, mx - 1, my - 12, 3, 24);
        }
        let b = back_rect(panel);
        paint(menu.fill_tex, b.x, b.y, b.w, 2);
        paint(menu.fill_tex, b.x, b.y + b.h - 2, b.w, 2);
        paint(menu.fill_tex, b.x, b.y, 2, b.h);
        paint(menu.fill_tex, b.x + b.w - 2, b.y, 2, b.h);
    }
    {
        let (track, thumb) = scroll_thumb(panel, total.max(content.h), content.h, scroll);
        paint(menu.track_tex, track.x, track.y, track.w, track.h);
        if total > content.h {
            paint(menu.fill_tex, thumb.x, thumb.y, thumb.w, thumb.h);
        }
    }

    if let Some(handle) = cached_text(menu, "上下拖动可滚动列表") {
        text(
            handle,
            panel.x + panel.w / 2,
            panel.y + panel.h - 20,
            0.8,
            0.5,
            ROW_TEXT,
        );
    }

    if let Some((_, buffer)) = menu.ui.keypad.clone() {
        paint(menu.dim_tex, panel.x, panel.y, panel.w, panel.h);
        let pad = keypad_rect(width, height);
        paint(menu.panel_tex, pad.x, pad.y, pad.w, pad.h);
        if let Some(handle) = cached_text(menu, "输入数值") {
            text(handle, pad.x + pad.w / 2, pad.y - 18, 1.2, 0.5, ROW_TEXT);
        }
        let shown = if buffer.is_empty() {
            "—".to_owned()
        } else {
            buffer.clone()
        };
        if let Some(handle) = cached_text(menu, &shown) {
            text(
                handle,
                pad.x + pad.w / 2,
                pad.y + pad.h - 70,
                1.2,
                0.5,
                VALUE_TEXT,
            );
        }
        for (rect, label) in keypad_keys(pad) {
            let action = matches!(label, "确定" | "取消");
            paint(
                if action {
                    menu.fill_tex
                } else {
                    menu.track_tex
                },
                rect.x,
                rect.y,
                rect.w,
                rect.h,
            );
            if let Some(handle) = cached_text(menu, label) {
                text(
                    handle,
                    rect.x + rect.w / 2,
                    rect.y + rect.h / 2,
                    if label.len() > 1 { 0.85 } else { 1.2 },
                    0.5,
                    ROW_TEXT,
                );
            }
        }
    }
    let _ = (mouse_x, mouse_y);
}

extern "C" fn on_pause_menu_pre(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe {
        capture_touch();
    }
    false
}

extern "C" fn on_pause_menu_post(_: Handle, object: *mut Handle, _: Handle, _: *const c_void) {
    PAUSE_INSTANCE.store(object as usize, Ordering::Relaxed);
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
