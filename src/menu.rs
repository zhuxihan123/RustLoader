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
#[path = "workshop_font.rs"]
mod workshop_font;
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
    let set_sources = weapon::patchlib_type_get_method_by_param_count
        .map(|lookup| lookup(repo_type, c"SetSources".as_ptr(), 2))
        .unwrap_or(ptr::null_mut());
    emit("workshop_assets_set_sources", set_sources as usize);
    // IEnumerable is an interface. Its implementation must be established
    // before using an array API with the runtime value.
}

#[repr(C)]
struct WorkshopTypeVector {
    data: Handle,
    size: usize,
    capacity: usize,
    elem_size: usize,
}

#[no_mangle]
static mut tefstd_vector_init: Option<
    unsafe extern "C" fn(*mut WorkshopTypeVector, usize) -> bool,
> = None;
#[no_mangle]
static mut tefstd_vector_push_back: Option<
    unsafe extern "C" fn(*mut WorkshopTypeVector, *const c_void) -> bool,
> = None;
#[no_mangle]
static mut tefstd_vector_destroy: Option<unsafe extern "C" fn(*mut WorkshopTypeVector)> = None;
#[no_mangle]
static mut patchlib_type_get_mono_type: Option<unsafe extern "C" fn(Handle) -> Handle> = None;
#[no_mangle]
static mut patchlib_method_make_generic_instance: Option<
    unsafe extern "C" fn(Handle, *const WorkshopTypeVector) -> Handle,
> = None;

unsafe fn workshop_repository_asset(path: &str, texture_type: Handle) -> Option<Handle> {
    static REQUEST: OnceLock<usize> = OnceLock::new();
    let get_type = weapon::patchlib_type_get_type?;
    let get_field = weapon::patchlib_type_get_field?;
    let get_method = weapon::patchlib_type_get_method_by_param_count?;
    let invoke = weapon::patchlib_method_invoke_args?;
    let request = *REQUEST.get_or_init(|| {
        let resolve = || -> Option<Handle> {
            let repo = get_type(c"ReLogic.Content".as_ptr(), c"AssetRepository".as_ptr());
            if repo.is_null() {
                return None;
            }
            let request = get_method(repo, c"Request".as_ptr(), 2);
            let mono = patchlib_type_get_mono_type?(texture_type);
            if request.is_null() || mono.is_null() {
                return None;
            }
            let init = tefstd_vector_init?;
            let push = tefstd_vector_push_back?;
            let destroy = tefstd_vector_destroy?;
            let inflate = patchlib_method_make_generic_instance?;
            let mut args = WorkshopTypeVector {
                data: ptr::null_mut(),
                size: 0,
                capacity: 0,
                elem_size: 0,
            };
            if !init(&mut args, std::mem::size_of::<Handle>()) {
                return None;
            }
            let method = if push(&mut args, ptr::from_ref(&mono).cast()) {
                inflate(request, &args)
            } else {
                ptr::null_mut()
            };
            destroy(&mut args);
            Some(method)
        };
        resolve().unwrap_or(ptr::null_mut()) as usize
    }) as Handle;
    if request.is_null() {
        trace_line("workshop: repository texture request binding unavailable");
        return None;
    }
    let main = get_type(c"Terraria".as_ptr(), c"Main".as_ptr());
    if main.is_null() {
        return None;
    }
    let repo = read_value::<Handle>(get_field(main, c"Assets".as_ptr()), ptr::null_mut())
        .filter(|repo| !repo.is_null())?;
    let name = CString::new(path).ok()?;
    let mut name = patchlib_string_create?(name.as_ptr());
    if name.is_null() {
        return None;
    }
    let mut mode = 1_i32; // AssetRequestMode.ImmediateLoad
    let mut args = [
        ptr::from_mut(&mut name).cast(),
        ptr::from_mut(&mut mode).cast(),
    ];
    let mut asset: Handle = ptr::null_mut();
    (invoke(
        request,
        repo,
        ptr::from_mut(&mut asset).cast(),
        args.as_mut_ptr(),
    ) && !asset.is_null())
    .then_some(asset)
}

fn workshop_asset_path(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let (root, relative) = path.split_once('/')?;
    let (stem, extension) = relative.rsplit_once('.')?;
    (root.eq_ignore_ascii_case("content") && extension.eq_ignore_ascii_case("png"))
        .then(|| stem.to_owned())
}

static WORKSHOP_LAYOUT_TEXTURE_ID: AtomicUsize = AtomicUsize::new(0);
static WORKSHOP_LAYOUT_TEXTURES: Mutex<std::collections::BTreeMap<String, (usize, bool)>> =
    Mutex::new(std::collections::BTreeMap::new());

extern "C" fn workshop_layout_texture(
    layout: Handle,
    _: *mut Handle,
    result: Handle,
    _: *const c_void,
) {
    if layout.is_null() || result.is_null() {
        return;
    }
    let Ok(mut textures) = WORKSHOP_LAYOUT_TEXTURES.try_lock() else {
        return;
    };
    if textures.is_empty() {
        return;
    }
    unsafe {
        let field = WORKSHOP_LAYOUT_TEXTURE_ID.load(Ordering::Acquire) as Handle;
        let Some(id) = read_value::<Handle>(field, layout).filter(|id| !id.is_null()) else {
            return;
        };
        let Some(string) = super::town_mood::patchlib_string_cstr else {
            return;
        };
        let raw = string(id);
        if raw.is_null() {
            return;
        }
        let id = CStr::from_ptr(raw).to_bytes();
        let mut normalized = [0_u8; 512];
        if id.len() > normalized.len() {
            return;
        }
        for (out, input) in normalized.iter_mut().zip(id) {
            *out = if *input == b'\\' {
                b'/'
            } else {
                input.to_ascii_lowercase()
            };
        }
        let Ok(path) = std::str::from_utf8(&normalized[..id.len()]) else {
            return;
        };
        let path = path.strip_prefix("content/").unwrap_or(path);
        if let Some((texture, logged)) = textures.get_mut(path) {
            *result.cast::<Handle>() = *texture as Handle;
            if !*logged {
                *logged = true;
                trace_line(&format!("workshop: PE layout used replacement for {path}"));
            }
        }
    }
}

unsafe fn install_workshop_layout_textures() -> bool {
    if WORKSHOP_LAYOUT_TEXTURE_ID.load(Ordering::Acquire) != 0 {
        return true;
    }
    let (Some(get_type), Some(get_field), Some(get_method), Some(install)) = (
        weapon::patchlib_type_get_type,
        weapon::patchlib_type_get_field,
        weapon::patchlib_type_get_method_by_param_count,
        weapon::patchlib_install_prepost_hook,
    ) else {
        return false;
    };
    let ty = get_type(c"".as_ptr(), c"Texture_Layout".as_ptr());
    if ty.is_null() {
        return false;
    }
    let field = get_field(ty, c"TextureId".as_ptr());
    let method = get_method(ty, c"get_Texture".as_ptr(), 0);
    if field.is_null()
        || method.is_null()
        || install(method, None, Some(workshop_layout_texture)) < 0
    {
        return false;
    }
    WORKSHOP_LAYOUT_TEXTURE_ID.store(field as usize, Ordering::Release);
    true
}

fn publish_workshop_layout_textures(textures: &[WorkshopTexture]) {
    if let Ok(mut active) = WORKSHOP_LAYOUT_TEXTURES.lock() {
        *active = textures
            .iter()
            .filter_map(|texture| {
                let path = texture.layout_path.as_ref()?;
                Some((
                    path.to_ascii_lowercase(),
                    (texture.replacement as usize, false),
                ))
            })
            .collect();
    }
}

struct WorkshopTexture {
    array: Option<(Handle, usize)>,
    repository_asset: Handle,
    layout_path: Option<String>,
    field: Handle,
    original: Handle,
    replacement: Handle,
    value_field: Handle,
    title: bool,
    native_title: bool,
    _roots: [Handle; 3],
}

fn decode_workshop_png(entry: impl std::io::Read) -> Option<(i32, i32, Vec<u8>)> {
    let mut decoder = png::Decoder::new_with_limits(
        entry,
        png::Limits {
            bytes: 32 * 1024 * 1024,
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if !(1..=4096).contains(&info.width)
        || !(1..=4096).contains(&info.height)
        || u64::from(info.width) * u64::from(info.height) > 4_194_304
    {
        return None;
    }
    let mut decoded = vec![0; reader.output_buffer_size()];
    let output = reader.next_frame(&mut decoded).ok()?;
    let mut rgba = Vec::with_capacity(output.width as usize * output.height as usize * 4);
    for row in decoded[..output.buffer_size()]
        .chunks_exact(output.line_size)
        .rev()
    {
        match output.color_type {
            png::ColorType::Rgba => rgba.extend_from_slice(row),
            png::ColorType::Rgb => {
                for pixel in row.chunks_exact(3) {
                    rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for pixel in row.chunks_exact(2) {
                    rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
                }
            }
            png::ColorType::Grayscale => {
                for &channel in row {
                    rgba.extend_from_slice(&[channel, channel, channel, 255]);
                }
            }
            png::ColorType::Indexed => return None,
        }
    }
    Some((output.width as i32, output.height as i32, rgba))
}

unsafe fn workshop_texture_size(texture: Handle) -> Option<(i32, i32)> {
    if texture.is_null() {
        return None;
    }
    let width = weapon::terraria_texture2d_get_width?(texture);
    let height = weapon::terraria_texture2d_get_height?(texture);
    (width > 1 && height > 1).then_some((width, height))
}

unsafe fn workshop_native_title_ready(texture: Handle) -> Option<bool> {
    let ty = weapon::terraria_texture2d_get_class?();
    if ty.is_null() || texture.is_null() {
        return None;
    }
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let invoke = weapon::patchlib_method_invoke_args?;
    let get_texture = method(ty, c"get_UnityTexture".as_ptr(), 0);
    let get_width = method(ty, c"get_UnityTextureWidth".as_ptr(), 0);
    let get_height = method(ty, c"get_UnityTextureHeight".as_ptr(), 0);
    if [get_texture, get_width, get_height].contains(&ptr::null_mut()) {
        return None;
    }
    let mut unity: Handle = ptr::null_mut();
    if !invoke(
        get_texture,
        texture,
        ptr::from_mut(&mut unity).cast(),
        ptr::null_mut(),
    ) {
        return None;
    }
    if unity.is_null() {
        return Some(false);
    }
    let mut width = 0_i32;
    let mut height = 0_i32;
    if !invoke(
        get_width,
        texture,
        ptr::from_mut(&mut width).cast(),
        ptr::null_mut(),
    ) || !invoke(
        get_height,
        texture,
        ptr::from_mut(&mut height).cast(),
        ptr::null_mut(),
    ) {
        return None;
    }
    Some(width > 1 && height > 1)
}

unsafe fn workshop_atlas_asset(path: &str) -> Option<(Handle, Handle)> {
    let get_type = weapon::patchlib_type_get_type?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let named = patchlib_type_get_method_by_param_names?;
    let pointer = super::patchlib_method_get_pointer?;
    let construct = weapon::patchlib_constructor_invoke?;
    let create_asset = weapon::terraria_asset_create?;
    let root = super::patchlib_object_root?;
    let texture_type = weapon::terraria_texture2d_get_class?();
    let atlas_type = get_type(c"".as_ptr(), c"TextureAtlasDB".as_ptr());
    if texture_type.is_null() || atlas_type.is_null() {
        return None;
    }
    let lookup = method(atlas_type, c"LoadTexture".as_ptr(), 3);
    let params = [c"textureAtlas".as_ptr(), c"entry".as_ptr()];
    let constructor = named(texture_type, c".ctor".as_ptr(), 2, params.as_ptr());
    if lookup.is_null() || constructor.is_null() {
        return None;
    }
    let address = pointer(lookup);
    if address.is_null() {
        return None;
    }
    let qualified = CString::new(format!("Content/{path}")).ok()?;
    let key = patchlib_string_create?(qualified.as_ptr());
    if key.is_null() {
        return None;
    }
    // PE IL2CPP passes both managed out references directly as writable slots.
    // The generic TEF invoker dereferences them and passed null in build 203.
    let load: unsafe extern "C" fn(Handle, *mut Handle, *mut Handle, Handle) -> bool =
        std::mem::transmute(address);
    let mut atlas: Handle = ptr::null_mut();
    let mut entry: Handle = ptr::null_mut();
    if !load(key, &mut atlas, &mut entry, lookup) || atlas.is_null() || entry.is_null() {
        return None;
    }
    let mut args = [
        ptr::from_mut(&mut atlas).cast(),
        ptr::from_mut(&mut entry).cast(),
    ];
    let mut texture: Handle = ptr::null_mut();
    if !construct(constructor, &mut texture, args.as_mut_ptr()) || texture.is_null() {
        trace_line(&format!(
            "workshop: native atlas constructor failed for {path}"
        ));
        return None;
    }
    let asset = create_asset(texture_type, texture);
    if asset.is_null() {
        return None;
    }
    let asset_root = root(asset);
    if asset_root.is_null() {
        return None;
    }
    if path.to_ascii_lowercase().starts_with("images/logo") {
        trace_line(&format!(
            "workshop: native atlas title ready for validation: {path}"
        ));
    }
    Some((asset, asset_root))
}

/// Standalone PE resources do not have a TextureAtlasDB entry. Load them
/// through Unity and use PE's own wrapper constructor, outside the TEF hook
/// on ContentManager.LoadTexture2D.
unsafe fn workshop_builtin_texture(path: &str) -> Option<(Handle, Handle)> {
    let get_type = weapon::patchlib_type_get_type?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let invoke = weapon::patchlib_method_invoke_args?;
    let string = patchlib_string_create?;
    let root = super::patchlib_object_root?;
    let unroot = super::patchlib_object_unroot?;
    let system_type = get_type(c"System".as_ptr(), c"Type".as_ptr());
    let resources = get_type(c"UnityEngine".as_ptr(), c"Resources".as_ptr());
    let manager = get_type(
        c"Microsoft.Xna.Framework.Content".as_ptr(),
        c"ContentManager".as_ptr(),
    );
    if [system_type, resources, manager].contains(&ptr::null_mut()) {
        return None;
    }
    let get_type_object = method(system_type, c"GetType".as_ptr(), 1);
    let load = method(resources, c"Load".as_ptr(), 2);
    let wrap = method(manager, c"CreateTextureAsset".as_ptr(), 1);
    if [get_type_object, load, wrap].contains(&ptr::null_mut()) {
        return None;
    }
    let mut type_name = string(c"UnityEngine.Texture2D, UnityEngine.CoreModule".as_ptr());
    if type_name.is_null() {
        return None;
    }
    let mut texture_type: Handle = ptr::null_mut();
    let mut args = [ptr::from_mut(&mut type_name).cast()];
    if !invoke(
        get_type_object,
        ptr::null_mut(),
        ptr::from_mut(&mut texture_type).cast(),
        args.as_mut_ptr(),
    ) || texture_type.is_null()
    {
        return None;
    }
    let qualified = format!("Content/{path}");
    let mut unity: Handle = ptr::null_mut();
    for candidate in [qualified.as_str(), path] {
        let name = CString::new(candidate).ok()?;
        let mut name = string(name.as_ptr());
        if name.is_null() {
            return None;
        }
        let mut args = [
            ptr::from_mut(&mut name).cast(),
            ptr::from_mut(&mut texture_type).cast(),
        ];
        if invoke(
            load,
            ptr::null_mut(),
            ptr::from_mut(&mut unity).cast(),
            args.as_mut_ptr(),
        ) && !unity.is_null()
        {
            break;
        }
        unity = ptr::null_mut();
    }
    if unity.is_null() {
        trace_line(&format!("workshop: no built-in Unity texture for {path}"));
    }
    if unity.is_null() {
        return None;
    }
    let unity_root = root(unity);
    if unity_root.is_null() {
        return None;
    }
    let value = (|| {
        let mut texture: Handle = ptr::null_mut();
        let mut args = [ptr::from_mut(&mut unity).cast()];
        if !invoke(
            wrap,
            ptr::null_mut(),
            ptr::from_mut(&mut texture).cast(),
            args.as_mut_ptr(),
        ) || workshop_texture_size(texture).is_none()
        {
            return None;
        }
        let asset =
            weapon::terraria_asset_create?(weapon::terraria_texture2d_get_class?(), texture);
        let asset_root = if asset.is_null() {
            ptr::null_mut()
        } else {
            root(asset)
        };
        (!asset_root.is_null()).then_some((asset, asset_root))
    })();
    unroot(unity_root);
    if value.is_some() {
        trace_line(&format!(
            "workshop: restored standalone Unity resource {path}"
        ));
    }
    value
}

unsafe fn workshop_vanilla_texture(
    path: &str,
    asset_name: Handle,
    current: Handle,
) -> Option<(Handle, Handle)> {
    if let Some(asset) = workshop_atlas_asset(path).or_else(|| workshop_builtin_texture(path)) {
        return Some(asset);
    }
    let get_type = weapon::patchlib_type_get_type?;
    let get_field = weapon::patchlib_type_get_field?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let invoke = weapon::patchlib_method_invoke_args?;
    let construct = weapon::patchlib_constructor_invoke?;
    let root = super::patchlib_object_root?;
    let unroot = super::patchlib_object_unroot?;
    let set = super::patchlib_field_set_value?;
    let ty = get_type(
        c"Microsoft.Xna.Framework.Content".as_ptr(),
        c"ContentManager".as_ptr(),
    );
    if ty.is_null() {
        return None;
    }
    let instance = get_field(ty, c"Instance".as_ptr());
    let ctor = method(ty, c".ctor".as_ptr(), 2);
    let load = method(ty, c"LoadTexture2D".as_ptr(), 1);
    let empty = method(ty, c"get_Empty".as_ptr(), 0);
    if [instance, ctor, load, empty].contains(&ptr::null_mut()) {
        return None;
    }
    let mut live =
        read_value::<Handle>(instance, ptr::null_mut()).filter(|value| !value.is_null())?;
    let mut services = read_value::<Handle>(get_field(ty, c"serviceProvider".as_ptr()), live)?;
    let mut root_path = read_value::<Handle>(get_field(ty, c"p".as_ptr()), live)?;
    let live_root = root(live);
    if live_root.is_null() {
        return None;
    }
    // The PE constructor assigns Instance. Restore it immediately, even on failure.
    let mut args = [
        ptr::from_mut(&mut services).cast(),
        ptr::from_mut(&mut root_path).cast(),
    ];
    let mut manager = ptr::null_mut();
    let constructed = construct(ctor, &mut manager, args.as_mut_ptr());
    let manager_root = if manager.is_null() {
        ptr::null_mut()
    } else {
        root(manager)
    };
    set(instance, ptr::null_mut(), ptr::from_mut(&mut live).cast());
    unroot(live_root);
    if !constructed || manager_root.is_null() {
        if !manager_root.is_null() {
            unroot(manager_root);
        }
        trace_line(&format!(
            "workshop: ContentManager constructor failed for {path}"
        ));
        return None;
    }
    let value = (|| {
        // The private LoadTexture2D entry expects the qualified path normally
        // built by ContentManager.Load<T>. Asset.Name is repository-relative.
        let registered = if asset_name.is_null() {
            None
        } else {
            super::town_mood::patchlib_string_cstr.and_then(|get| {
                let value = get(asset_name);
                (!value.is_null()).then(|| CStr::from_ptr(value).to_string_lossy().into_owned())
            })
        };
        let mut qualified = registered
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or(path)
            .replace('\\', "/");
        if !qualified.starts_with("Content/") {
            qualified.insert_str(0, "Content/");
        }
        if path.to_ascii_lowercase().starts_with("images/logo") {
            trace_line(&format!("workshop: native title request {qualified}"));
        }
        let name = CString::new(qualified).ok()?;
        let mut name = patchlib_string_create?(name.as_ptr());
        if name.is_null() {
            return None;
        }
        let mut args = [ptr::from_mut(&mut name).cast()];
        let mut texture: Handle = ptr::null_mut();
        let mut placeholder: Handle = ptr::null_mut();
        if !invoke(
            load,
            manager,
            ptr::from_mut(&mut texture).cast(),
            args.as_mut_ptr(),
        ) {
            trace_line(&format!("workshop: LoadTexture2D threw for {path}"));
            return None;
        }
        if !invoke(
            empty,
            ptr::null_mut(),
            ptr::from_mut(&mut placeholder).cast(),
            ptr::null_mut(),
        ) || texture.is_null()
            || texture == placeholder
            || texture == current
        {
            trace_line(&format!("workshop: LoadTexture2D returned unusable texture for {path}: texture={texture:p}, placeholder={placeholder:p}"));
            return None;
        }
        let asset =
            weapon::terraria_asset_create?(weapon::terraria_texture2d_get_class?(), texture);
        let asset_root = if asset.is_null() {
            ptr::null_mut()
        } else {
            root(asset)
        };
        (!asset_root.is_null()).then_some((asset, asset_root))
    })();
    unroot(manager_root);
    value
}

unsafe fn prepare_workshop_texture(
    name: &CStr,
    index: Option<usize>,
    width: i32,
    height: i32,
    pixels: &[u8],
    overlay: &[WorkshopTexture],
    vanilla: Option<&str>,
    path: &str,
) -> Option<WorkshopTexture> {
    let get_type = weapon::patchlib_type_get_type?;
    let get_field = weapon::patchlib_type_get_field?;
    let root = super::patchlib_object_root?;
    let unroot = super::patchlib_object_unroot?;
    weapon::terraria_texture2d_create?;
    let texture_class = weapon::terraria_texture2d_get_class?();
    if texture_class.is_null() {
        return None;
    }
    let asset_class = crate::npc::terraria_asset_get_generic_class?(texture_class);
    if asset_class.is_null() {
        return None;
    }
    let value_field = get_field(asset_class, c"Value".as_ptr());
    if value_field.is_null() {
        return None;
    }
    if name.to_bytes().is_empty() {
        let resource = if let Some(path) = vanilla {
            path.to_owned()
        } else {
            workshop_asset_path(path)?
        };
        if !install_workshop_layout_textures() {
            trace_line("workshop: PE layout texture hook unavailable");
        }
        let asset = workshop_repository_asset(&resource, texture_class)?;
        let current = read_value::<Handle>(value_field, asset).filter(|value| !value.is_null())?;
        let original = overlay
            .iter()
            .find(|texture| texture.repository_asset == asset && texture.replacement == current)
            .map_or(current, |texture| texture.original);
        let asset_root = root(asset);
        if asset_root.is_null() {
            return None;
        }
        let original_root = root(original);
        if original_root.is_null() {
            unroot(asset_root);
            return None;
        }
        let replacement = (|| {
            let (wrapper, wrapper_root) = if vanilla.is_some() {
                workshop_vanilla_texture(&resource, ptr::null_mut(), original)?
            } else {
                let wrapper = weapon::texture_sheet(width, height, pixels);
                if wrapper.is_null() {
                    return None;
                }
                let wrapper_root = root(wrapper);
                if wrapper_root.is_null() {
                    return None;
                }
                (wrapper, wrapper_root)
            };
            let value = read_value::<Handle>(value_field, wrapper).filter(|value| !value.is_null());
            if let Some(value) = value {
                Some((value, wrapper_root))
            } else {
                unroot(wrapper_root);
                None
            }
        })();
        let Some((replacement, replacement_root)) = replacement else {
            unroot(original_root);
            unroot(asset_root);
            return None;
        };
        return Some(WorkshopTexture {
            array: None,
            repository_asset: asset,
            layout_path: Some(resource),
            field: value_field,
            original,
            replacement,
            value_field,
            title: false,
            native_title: false,
            _roots: [original_root, replacement_root, asset_root],
        });
    }
    weapon::terraria_asset_create?;
    let texture_assets = get_type(c"Terraria.GameContent".as_ptr(), c"TextureAssets".as_ptr());
    if texture_assets.is_null() {
        return None;
    }
    let field = get_field(texture_assets, name.as_ptr());
    if field.is_null() {
        return None;
    }
    let array = match index {
        Some(index) => {
            let value =
                read_value::<Handle>(field, ptr::null_mut()).filter(|value| !value.is_null())?;
            if index >= super::patchlib_array_length?(value) {
                return None;
            }
            Some((value, index))
        }
        None => None,
    };
    let Some(current) = workshop_texture_value(field, array).filter(|value| !value.is_null())
    else {
        trace_line(&format!(
            "workshop: TextureAssets slot missing: {name:?}[{index:?}]"
        ));
        return None;
    };
    let original = overlay
        .iter()
        .find(|texture| {
            texture.field == field && texture.array == array && texture.replacement == current
        })
        .map_or(current, |texture| texture.original);
    let title = array.is_none();
    if title {
        let original_texture = read_value::<Handle>(value_field, original)?;
        if workshop_texture_size(original_texture).is_none() {
            trace_line(&format!(
                "workshop: refusing title swap without a drawable baseline: {name:?}"
            ));
            return None;
        }
        if vanilla.is_none()
            && (width <= 1 || height <= 1 || pixels.chunks_exact(4).all(|pixel| pixel[3] == 0))
        {
            trace_line(&format!("workshop: refusing blank title image: {name:?}"));
            return None;
        }
    }
    let original_root = root(original);
    if original_root.is_null() {
        return None;
    }
    let replacement = if let Some(path) = vanilla {
        let asset_name = read_value::<Handle>(find_field(asset_class, "Name"), original)
            .unwrap_or(ptr::null_mut());
        let current_texture =
            read_value::<Handle>(value_field, original).unwrap_or(ptr::null_mut());
        workshop_vanilla_texture(path, asset_name, current_texture)
    } else {
        let asset = weapon::texture_sheet(width, height, pixels);
        let asset_root = if asset.is_null() {
            ptr::null_mut()
        } else {
            root(asset)
        };
        (!asset_root.is_null()).then_some((asset, asset_root))
    };
    let Some((replacement, replacement_root)) = replacement else {
        unroot(original_root);
        return None;
    };
    Some(WorkshopTexture {
        array,
        repository_asset: ptr::null_mut(),
        layout_path: None,
        field,
        original,
        replacement,
        value_field,
        title,
        native_title: title && vanilla.is_some(),
        _roots: [original_root, replacement_root, ptr::null_mut()],
    })
}

unsafe fn workshop_texture_value(field: Handle, array: Option<(Handle, usize)>) -> Option<Handle> {
    if let Some((array, index)) = array {
        if read_value::<Handle>(field, ptr::null_mut()) != Some(array) {
            return None;
        }
        let mut value: Handle = ptr::null_mut();
        super::patchlib_array_at?(array, index, ptr::from_mut(&mut value).cast()).then_some(value)
    } else {
        read_value::<Handle>(field, ptr::null_mut())
    }
}

fn workshop_texture_slot(key: &str) -> Option<(&'static CStr, Option<usize>)> {
    let direct = match key {
        "logo" => Some(c"Logo"),
        "logo2" => Some(c"Logo2"),
        "logo3" => Some(c"Logo3"),
        "logo4" => Some(c"Logo4"),
        _ => None,
    };
    if let Some(field) = direct {
        return Some((field, None));
    }
    for (prefix, field) in [
        ("npc_head_boss_", c"NpcHeadBoss"),
        ("npc_head_", c"NpcHead"),
        ("item_", c"Item"),
        ("npc_", c"Npc"),
        ("projectile_", c"Projectile"),
        ("tiles_", c"Tile"),
        ("background_", c"Background"),
        ("buff_", c"Buff"),
        ("extra_", c"Extra"),
        ("glow_", c"GlowMask"),
        ("wall_", c"Wall"),
        ("gore_", c"Gore"),
    ] {
        if let Some(index) = key
            .strip_prefix(prefix)
            .and_then(|index| index.parse().ok())
        {
            return Some((field, Some(index)));
        }
    }
    None
}

unsafe fn set_workshop_logo(logo: &WorkshopTexture, preview: bool) -> bool {
    let Some(set) = super::patchlib_field_set_value else {
        return false;
    };
    let (expected, mut target) = if preview {
        (logo.original, logo.replacement)
    } else {
        (logo.replacement, logo.original)
    };
    if !logo.repository_asset.is_null() {
        let current = read_value::<Handle>(logo.field, logo.repository_asset);
        if current == Some(expected) {
            set(
                logo.field,
                logo.repository_asset,
                ptr::from_mut(&mut target).cast(),
            );
        }
        return read_value::<Handle>(logo.field, logo.repository_asset) == Some(target);
    }
    let current = workshop_texture_value(logo.field, logo.array);
    if current == Some(target) {
        return true;
    }
    if current != Some(expected) {
        return false;
    }
    let value = ptr::from_mut(&mut target).cast();
    if let Some((array, index)) = logo.array {
        let Some(set_array) = super::patchlib_array_set else {
            return false;
        };
        if !set_array(array, index, value) {
            return false;
        }
    } else {
        set(logo.field, ptr::null_mut(), value);
    }
    workshop_texture_value(logo.field, logo.array) == Some(target)
}

/// Index texture entries by the path used by PE's content loader. Keep ZIP
/// indexes so entries can be opened without extracting anything to disk.
fn workshop_texture_index<R: std::io::Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
) -> Result<std::collections::BTreeMap<String, usize>, &'static str> {
    let mut textures = std::collections::BTreeMap::new();
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(|_| "无法读取 ZIP 条目")?;
        if !entry.is_file() || entry.enclosed_name().is_none() {
            continue;
        }
        let path = entry.name().replace('\\', "/").to_ascii_lowercase();
        let Some(name) = path
            .strip_prefix("content/images/")
            .and_then(|path| path.strip_suffix(".png"))
        else {
            continue;
        };
        if name.is_empty()
            || name
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err("材质包的贴图路径无效");
        }
        if textures.insert(name.to_owned(), index).is_some() {
            return Err("材质包中有重复的贴图路径");
        }
    }
    Ok(textures)
}

type DecodedWorkshopTexture = (&'static CStr, Option<usize>, (i32, i32, Vec<u8>), String);

struct WorkshopTextureEntry {
    field: &'static CStr,
    slot: Option<usize>,
    path: String,
    source: Option<(String, usize)>,
}

type WorkshopZip = zip::ZipArchive<std::fs::File>;

fn open_workshop_pack(name: &str) -> Result<WorkshopZip, &'static str> {
    let dir = workshop_extension_dir("texture").ok_or("无法读取材质包目录")?;
    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(std::path::Component::Normal(_))) || parts.next().is_some() {
        return Err("材质包文件名无效");
    }
    let file =
        std::fs::File::open(dir.join("texture_packs").join(name)).map_err(|_| "无法打开材质包")?;
    zip::ZipArchive::new(file).map_err(|_| "材质包 ZIP 无法读取")
}

fn index_workshop_pack(name: &str) -> Result<Vec<WorkshopTextureEntry>, &'static str> {
    let mut zip = open_workshop_pack(name)?;
    let textures = workshop_texture_index(&mut zip)?;
    trace_line(&format!(
        "workshop: indexed {} textures in {name}",
        textures.len()
    ));
    if textures.is_empty() {
        return Err("这个包的 Content/Images 目录没有 PNG 贴图");
    }
    textures
        .into_iter()
        .map(|(key, index)| {
            let (field, slot) = workshop_texture_slot(&key).unwrap_or((c"", None));
            let entry = zip.by_index_raw(index).map_err(|_| "无法打开贴图")?;
            Ok(WorkshopTextureEntry {
                field,
                slot,
                path: entry.name().to_owned(),
                source: Some((name.to_owned(), index)),
            })
        })
        .collect()
}

fn decode_workshop_entry(
    entry: WorkshopTextureEntry,
    archive: &mut Option<(String, WorkshopZip)>,
) -> Result<DecodedWorkshopTexture, &'static str> {
    let WorkshopTextureEntry {
        field,
        slot,
        path,
        source,
    } = entry;
    let image = if let Some((name, index)) = source {
        if archive.as_ref().is_none_or(|(open, _)| *open != name) {
            let zip = open_workshop_pack(&name)?;
            *archive = Some((name, zip));
        }
        let zip = &mut archive.as_mut().ok_or("无法打开材质包")?.1;
        let entry = zip.by_index(index).map_err(|_| "无法打开贴图")?;
        if entry.name() != path || entry.size() > 8 * 1024 * 1024 {
            trace_line(&format!("workshop: PNG entry changed or oversized: {path}"));
            return Err("贴图文件过大或材质包已变化");
        }
        decode_workshop_png(entry).ok_or_else(|| {
            trace_line(&format!(
                "workshop: PNG decode or dimensions rejected: {path}"
            ));
            "贴图解码失败或单张尺寸超限，详情见日志"
        })?
    } else {
        (0, 0, Vec::new())
    };
    Ok((field, slot, image, path))
}

unsafe fn restore_workshop_textures(menu: &mut Menu) -> Result<usize, &'static str> {
    let unroot = super::patchlib_object_unroot.ok_or("游戏资源接口不可用")?;
    let set = super::patchlib_field_set_value.ok_or("游戏资源接口不可用")?;
    let mut logos = std::mem::take(&mut menu.workshop_logos);
    let count = logos.len();
    // Keep the visible title and all current replacements on failure.
    if logos.iter().filter(|logo| logo.title).any(|logo| {
        read_value::<Handle>(logo.value_field, logo.original)
            .and_then(|value| workshop_texture_size(value))
            .is_none()
    }) {
        trace_line("workshop: title restore blocked because the baseline is empty");
        menu.workshop_logos = logos;
        return Err("原版标题尚不可用，已保留当前标题");
    }
    logos.retain(|logo| {
        if !logo.repository_asset.is_null() {
            if !set_workshop_logo(logo, false) {
                return true;
            }
            for root in logo._roots {
                unroot(root);
            }
            return false;
        }
        // PE can retain the replacement Asset wrapper outside TextureAssets.
        // Restore its payload before putting the original wrapper back in the slot.
        let Some(mut value) = read_value::<Handle>(logo.value_field, logo.original) else {
            return true;
        };
        set(
            logo.value_field,
            logo.replacement,
            ptr::from_mut(&mut value).cast(),
        );
        if read_value::<Handle>(logo.value_field, logo.replacement) != Some(value) {
            return true;
        }
        if workshop_texture_value(logo.field, logo.array) == Some(logo.replacement)
            && !set_workshop_logo(logo, false)
        {
            return true;
        }
        for root in logo._roots.into_iter().filter(|root| !root.is_null()) {
            unroot(root);
        }
        false
    });
    trace_line(&format!(
        "workshop: restored {}/{} workshop asset payloads and slots",
        count - logos.len(),
        count
    ));
    publish_workshop_layout_textures(&logos);
    if logos.is_empty() {
        return Ok(count);
    }
    menu.workshop_logos = logos;
    return Err("部分贴图恢复失败，可再次尝试");
}

extern "C" fn on_ingame_begin(_: Handle, object: *mut Handle, _: *const c_void, _: Handle) -> bool {
    // Runs every frame; only interesting while the options window is visible.
    // The first frame also kicks off the one-shot asset-repository scan.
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
/// The hook's instance parameter for the same call, kept for comparison.
/// `*(SettingsPauseMenu_Layout_TypeInfo + 184)` static-fields pointer, then the
/// singleton instance the pause menu reads its button layouts from. The pause
/// menu draws every button with a sub-object of this singleton (IDA:
/// GUISettingsPauseMenu$$Draw passes `*(root + 48)` etc. to
/// GUITransactionButton$$Draw_23892928), which is why borrowing a `_items`
/// element crashed: it was a different, hollow object.
static PAUSE_LAYOUT_INSTANCE_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BACKING_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BUTTON_SIZE_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BACKING_SIZE_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BACKING_LOCATION_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_BESTIARY_FIELD: AtomicUsize = AtomicUsize::new(0);
static PAUSE_NATIVE_ENTRY: AtomicBool = AtomicBool::new(false);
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
    workshop_search_categories: Vec<usize>,
    workshop_page: usize,
    workshop_category: usize,
    workshop_logos: Vec<WorkshopTexture>,
    workshop_press: Option<usize>,
    workshop_pressed: bool,
    workshop_notice: Option<&'static str>,
    workshop_restart_pending: bool,
    workshop_font_state: workshop_font::State,
    workshop_reload: Option<WorkshopReload>,
    workshop_reload_failed: bool,
    workshop_runtime_packs: std::collections::BTreeSet<String>,
    workshop_disabled_startup: std::collections::BTreeSet<String>,
    workshop_texture_unsaved: std::collections::BTreeMap<String, bool>,
    workshop_pack_drafts: [std::collections::BTreeMap<String, bool>; 6],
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
    let Some(Screen::Detail(entry)) = menu.ui.screen else {
        return;
    };
    let Some(row_ref) = menu.mods.get(entry).and_then(|m| m.rows.get(row)) else {
        return;
    };
    let initial = CString::new(row_ref.shown()).unwrap_or_default();
    open_keyboard(menu, Some(row), &initial);
}

unsafe fn open_keyboard(menu: &mut Menu, row: Option<usize>, initial: &CStr) {
    if menu.ui.ime.is_some() {
        return;
    }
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
    let text = create(initial.as_ptr());
    let empty = create(CString::new("").unwrap_or_default().as_ptr());
    if text.is_null() || empty.is_null() {
        return;
    }
    // TouchScreenKeyboardType.NumberPad == 4; six characters is the schema budget.
    let mut kind = if row.is_some() { 4_i32 } else { 0 };
    let mut autocorrect = false;
    let mut multiline = false;
    let mut secure = false;
    let mut alert = false;
    let mut limit = if row.is_some() { 6_i32 } else { 80 };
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
    if kept.is_null() {
        return;
    }
    if row.is_some() {
        let mut hidden = row.is_some();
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
    } else {
        let mut hidden = false;
        let mut args = [ptr::from_mut(&mut hidden).cast()];
        let _ = invoke_on(
            IME_HIDE_INPUT.load(Ordering::Relaxed) as Handle,
            ptr::null_mut(),
            &mut args,
        );
    }
    menu.ui.ime = Some(Ime {
        row,
        keyboard,
        _root: kept,
    });
    trace_line(&format!(
        "ime: opened keyboard={:#x} limit={}",
        keyboard as usize, limit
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
    if row.is_none() {
        trace_line(&format!(
            "workshop: search keyboard closed with status {status}"
        ));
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
                        let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
                        extern "C" {
                            fn free(value: Handle);
                        }
                        free(raw.cast());
                        if row.is_none() && matches!(status, 1 | 3) && !text.trim().is_empty() {
                            show_workshop_search(menu, text.trim());
                        }
                        if let (Some(row), Ok(number)) = (row, text.trim().parse::<i64>()) {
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
    if let Some(ime) = menu.ui.ime.take() {
        if let Some(unroot) = super::patchlib_object_unroot {
            unroot(ime._root);
        }
    }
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
    row: Option<usize>,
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
            PAUSE_BUTTON_SIZE_FIELD.store(
                find_field(layout_ty, "overloadedSize") as usize,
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
        workshop_search_categories: Vec::new(),
        workshop_page: 0,
        workshop_category: 0,
        workshop_logos: Vec::new(),
        workshop_press: None,
        workshop_pressed: false,
        workshop_notice: None,
        workshop_restart_pending: false,
        workshop_font_state: Default::default(),
        workshop_reload: None,
        workshop_reload_failed: false,
        workshop_runtime_packs: Default::default(),
        workshop_disabled_startup: Default::default(),
        workshop_texture_unsaved: Default::default(),
        workshop_pack_drafts: Default::default(),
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
    PAUSE_NATIVE_ENTRY.store(false, Ordering::Relaxed);
    PAUSE_ENTRY_Y.store(i32::MIN, Ordering::Relaxed);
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
    let size_field = PAUSE_BUTTON_SIZE_FIELD.load(Ordering::Relaxed) as Handle;
    let mut original_size = if size_field.is_null() {
        None
    } else {
        read_value::<[f32; 2]>(size_field, child48)
    };
    if let Some(size) = original_size.filter(|size| size[0].is_finite() && size[0] > 0.0) {
        let backing_field = PAUSE_BACKING_FIELD.load(Ordering::Relaxed) as Handle;
        let backing_size = PAUSE_BACKING_SIZE_FIELD.load(Ordering::Relaxed) as Handle;
        if !backing_field.is_null() && !backing_size.is_null() {
            if let Some(panel_size) = read_value::<Handle>(backing_field, root)
                .filter(|panel| !panel.is_null())
                .and_then(|panel| read_value::<[f32; 2]>(backing_size, panel))
            {
                let width = panel_size[0] - 20.0;
                if width.is_finite() && width > size[0] {
                    target[0] -= (width - size[0]) * 0.5;
                    let mut expanded = [width, size[1]];
                    setter(size_field, child48, ptr::from_mut(&mut expanded).cast());
                } else {
                    original_size = None;
                }
            } else {
                original_size = None;
            }
        } else {
            original_size = None;
        }
    } else {
        original_size = None;
    }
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
    if let Some(mut size) = original_size {
        setter(size_field, child48, ptr::from_mut(&mut size).cast());
    }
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
    let touch = settings_entry(width, height);
    let mut swallow = false;

    if !open
        && (PAUSE_NATIVE_ENTRY.load(Ordering::Relaxed)
            || (PAUSE_ENTRY_Y.load(Ordering::Relaxed) != i32::MIN
                && TXN_DRAW.load(Ordering::Relaxed) != 0))
    {
        ENTRY_ARMED.store(false, Ordering::Relaxed);
        menu.ui.press_prev = pressed;
        return;
    }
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
        let native = try_native_entry(menu);
        PAUSE_NATIVE_ENTRY.store(native, Ordering::Relaxed);
        if native {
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
        if rows.is_some() {
            static MAIN_MENU_READY: OnceLock<()> = OnceLock::new();
            MAIN_MENU_READY.get_or_init(|| {
                #[cfg(target_os = "android")]
                finish_restart_splash();
                let logs = LOGS_DIR.load(Ordering::Relaxed) as *const c_char;
                let message = format!("workshop: main menu ready pid={}", std::process::id());
                crate::write_log(logs, 1, message.as_ptr(), message.len());
                #[cfg(target_os = "android")]
                if workshop_mod_directory().is_some_and(|dir| dir.join("restart-probe").is_file()) {
                    let probe = android_workshop_restart(false);
                    let message = format!("workshop: Android restart activity={probe:?}");
                    crate::write_log(logs, 1, message.as_ptr(), message.len());
                    let frames = RESTART_SPLASH_FRAMES.load(Ordering::Relaxed);
                    let message = format!("workshop: startup splash frames before main menu={frames}");
                    crate::write_log(logs, 1, message.as_ptr(), message.len());
                }
            });
        }
    }
}

#[cfg(target_os = "android")]
static RESTART_SPLASH_FRAMES: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_os = "android")]
static SHOW_RESTART_SPLASH: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "android")]
const RESTART_SPLASH_MARKER: &str = "workshop-restart-loading";

#[cfg(target_os = "android")]
struct RestartSplash {
    batch: Handle,
    width: Slot,
    height: Slot,
    begin: Handle,
    end: Handle,
    draw: DrawRect,
    background: Handle,
    accent: Handle,
    roots: [Handle; 2],
}

#[cfg(target_os = "android")]
thread_local! {
    static RESTART_SPLASH: std::cell::OnceCell<Option<RestartSplash>> = const { std::cell::OnceCell::new() };
}

#[cfg(target_os = "android")]
unsafe fn bind_restart_splash() -> Option<RestartSplash> {
    let get_type = weapon::patchlib_type_get_type?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let named = patchlib_type_get_method_by_param_names?;
    let pointer = patchlib_method_get_pointer?;
    let get_field = weapon::patchlib_type_get_field?;
    let create = weapon::terraria_texture2d_create?;
    let root = patchlib_object_root?;
    let unroot = super::patchlib_object_unroot?;
    let main = get_type(c"Terraria".as_ptr(), c"Main".as_ptr());
    let batch_ty = get_type(
        c"Microsoft.Xna.Framework.Graphics".as_ptr(),
        c"SpriteBatch".as_ptr(),
    );
    if main.is_null() || batch_ty.is_null() {
        return None;
    }
    let batch = get_field(main, c"spriteBatch".as_ptr());
    let width = read_slot(main, "screenWidth", &|_| {})?;
    let height = read_slot(main, "screenHeight", &|_| {})?;
    let begin = method(batch_ty, c"Begin".as_ptr(), 2);
    let end = method(batch_ty, c"End".as_ptr(), 0);
    let args = [
        c"texture".as_ptr(),
        c"destinationRectangle".as_ptr(),
        c"color".as_ptr(),
    ];
    let draw = named(batch_ty, c"Draw".as_ptr(), 3, args.as_ptr());
    if [batch, begin, end, draw]
        .iter()
        .any(|handle| handle.is_null())
        || read_value::<Handle>(batch, ptr::null_mut())?.is_null()
    {
        return None;
    }
    let draw = pointer(draw);
    if draw.is_null() {
        return None;
    }
    let mut background = [13, 19, 36, 255];
    let mut accent = [112, 175, 221, 255];
    let background = create(1, 1, 4, background.as_mut_ptr(), background.len());
    let accent = create(1, 1, 4, accent.as_mut_ptr(), accent.len());
    let roots = [background, accent].map(|texture| {
        if texture.is_null() {
            ptr::null_mut()
        } else {
            root(texture)
        }
    });
    if roots.iter().any(|handle| handle.is_null()) {
        for keep in roots.into_iter().filter(|handle| !handle.is_null()) {
            unroot(keep);
        }
        return None;
    }
    Some(RestartSplash {
        batch,
        width,
        height,
        begin,
        end,
        draw: std::mem::transmute::<Handle, DrawRect>(draw),
        background,
        accent,
        roots,
    })
}

#[cfg(target_os = "android")]
unsafe fn finish_restart_splash() {
    if !SHOW_RESTART_SPLASH.swap(false, Ordering::Relaxed) {
        return;
    }
    RESTART_SPLASH.with(|state| {
        if let (Some(Some(splash)), Some(unroot)) = (state.get(), super::patchlib_object_unroot) {
            for keep in splash.roots {
                unroot(keep);
            }
        }
    });
    if let Some(dir) = workshop_mod_directory() {
        if let Err(error) = std::fs::remove_file(dir.join(RESTART_SPLASH_MARKER)) {
            trace_line(&format!(
                "workshop: restart loading marker removal failed: {error}"
            ));
        }
    }
}

#[cfg(target_os = "android")]
extern "C" fn on_restart_splash_draw(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    let frame = RESTART_SPLASH_FRAMES.fetch_add(1, Ordering::Relaxed);
    if !SHOW_RESTART_SPLASH.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        RESTART_SPLASH.with(|state| {
            let Some(splash) = state.get_or_init(|| {
                let bindings = bind_restart_splash();
                trace_line(if bindings.is_some() {
                    "workshop: restart loading screen ready"
                } else {
                    "workshop: restart loading screen unavailable"
                });
                bindings
            }) else {
                return;
            };
            let Some(batch) = read_value::<Handle>(splash.batch, ptr::null_mut())
                .filter(|batch| !batch.is_null())
            else {
                return;
            };
            let w = read_slot_i32(splash.width).unwrap_or(0);
            let h = read_slot_i32(splash.height).unwrap_or(0);
            if w <= 0 || h <= 0 {
                return;
            }
            let mut sort = 0_i32;
            let mut deferred = true;
            if !invoke_on(
                splash.begin,
                batch,
                &mut [
                    ptr::from_mut(&mut sort).cast(),
                    ptr::from_mut(&mut deferred).cast(),
                ],
            ) {
                return;
            }
            (splash.draw)(batch, splash.background, Rect { x: 0, y: 0, w, h }, WHITE);
            let travel = w / 5;
            let offset = (frame % 120) as i32;
            let offset = offset.min(120 - offset) * travel / 60;
            (splash.draw)(
                batch,
                splash.accent,
                Rect {
                    x: (w - travel - w / 16) / 2 + offset,
                    y: h / 2,
                    w: w / 16,
                    h: (h / 144).max(2),
                },
                WHITE,
            );
            invoke_on(splash.end, batch, &mut []);
        });
    }
}

#[cfg(target_os = "android")]
unsafe fn android_workshop_restart(launch: bool) -> Result<(), &'static str> {
    let find_type = weapon::patchlib_type_get_type.ok_or("type lookup")?;
    let find_method = weapon::patchlib_type_get_method_by_param_count.ok_or("method lookup")?;
    let invoke = weapon::patchlib_method_invoke_args.ok_or("managed invocation")?;
    let string = patchlib_string_create.ok_or("managed string")?;
    let ty = find_type(c"UnityEngine".as_ptr(), c"AndroidJNI".as_ptr());
    if ty.is_null() {
        return Err("Unity AndroidJNI");
    }
    let method = |name: &CStr, arity| find_method(ty, name.as_ptr(), arity);
    let find_class = method(c"FindClass", 1);
    let get_field = method(c"GetStaticFieldID", 3);
    let get_object = method(c"GetStaticObjectField", 2);
    let push_frame = method(c"PushLocalFrame", 1);
    let pop_frame = method(c"PopLocalFrame", 1);
    let clear_exception = method(c"ExceptionClear", 0);
    if [
        find_class,
        get_field,
        get_object,
        push_frame,
        pop_frame,
        clear_exception,
    ]
    .iter()
    .any(|handle| handle.is_null())
    {
        return Err("AndroidJNI method lookup");
    }
    let call = |method, result, args: &mut [Handle]| {
        invoke(method, ptr::null_mut(), result, args.as_mut_ptr())
    };
    let mut capacity = 32_i32;
    let mut status = -1_i32;
    if !call(
        push_frame,
        ptr::from_mut(&mut status).cast(),
        &mut [ptr::from_mut(&mut capacity).cast()],
    ) || status != 0
    {
        return Err("JNI local frame");
    }
    let result = (|| {
        let mut class_name = string(c"com/unity3d/player/UnityPlayer".as_ptr());
        let mut class: Handle = ptr::null_mut();
        if !call(
            find_class,
            ptr::from_mut(&mut class).cast(),
            &mut [ptr::from_mut(&mut class_name).cast()],
        ) || class.is_null()
        {
            return Err("UnityPlayer Java class");
        }
        let mut name = string(c"currentActivity".as_ptr());
        let mut signature = string(c"Landroid/app/Activity;".as_ptr());
        let mut field: Handle = ptr::null_mut();
        if !call(
            get_field,
            ptr::from_mut(&mut field).cast(),
            &mut [
                ptr::from_mut(&mut class).cast(),
                ptr::from_mut(&mut name).cast(),
                ptr::from_mut(&mut signature).cast(),
            ],
        ) || field.is_null()
        {
            return Err("UnityPlayer.currentActivity field");
        }
        let mut activity: Handle = ptr::null_mut();
        if !call(
            get_object,
            ptr::from_mut(&mut activity).cast(),
            &mut [
                ptr::from_mut(&mut class).cast(),
                ptr::from_mut(&mut field).cast(),
            ],
        ) || activity.is_null()
        {
            return Err("UnityPlayer.currentActivity value");
        }
        if launch {
            request_android_foreground_restart(ty, activity)?;
        }
        Ok(())
    })();
    if result.is_err() {
        invoke(
            clear_exception,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
    }
    let mut null: Handle = ptr::null_mut();
    let mut unused: Handle = ptr::null_mut();
    call(
        pop_frame,
        ptr::from_mut(&mut unused).cast(),
        &mut [ptr::from_mut(&mut null).cast()],
    );
    result
}

#[cfg(target_os = "android")]
struct RestartJni {
    ty: Handle,
    value_type: Handle,
}

#[cfg(target_os = "android")]
impl RestartJni {
    unsafe fn call<T: Default>(
        &self,
        name: &'static CStr,
        args: &mut [Handle],
    ) -> Result<T, &'static str> {
        let find = weapon::patchlib_type_get_method_by_param_count.ok_or("JNI method lookup")?;
        let invoke = weapon::patchlib_method_invoke_args.ok_or("JNI invocation")?;
        let method = find(self.ty, name.as_ptr(), args.len() as c_int);
        let error = name.to_str().unwrap_or("JNI invocation");
        let mut result = T::default();
        let argv = if args.is_empty() {
            ptr::null_mut()
        } else {
            args.as_mut_ptr()
        };
        if method.is_null()
            || !invoke(
                method,
                ptr::null_mut(),
                ptr::from_mut(&mut result).cast(),
                argv,
            )
        {
            return Err(error);
        }
        // Some Unity bindings defer Java exceptions until ExceptionOccurred.
        if name != c"ExceptionOccurred"
            && !self
                .call::<Handle>(c"ExceptionOccurred", &mut [])?
                .is_null()
        {
            return Err(error);
        }
        Ok(result)
    }

    unsafe fn string(value: &CStr) -> Result<Handle, &'static str> {
        let create = patchlib_string_create.ok_or("managed string allocation")?;
        Self::require(create(value.as_ptr()), "managed string allocation")
    }

    fn require(handle: Handle, error: &'static str) -> Result<Handle, &'static str> {
        if handle.is_null() {
            Err(error)
        } else {
            Ok(handle)
        }
    }

    unsafe fn class(&self, name: &CStr) -> Result<Handle, &'static str> {
        let mut name = Self::string(name)?;
        Self::require(
            self.call(c"FindClass", &mut [ptr::from_mut(&mut name).cast()])?,
            "Java class",
        )
    }

    unsafe fn method(
        &self,
        class: Handle,
        static_method: bool,
        name: &CStr,
        signature: &CStr,
    ) -> Result<Handle, &'static str> {
        let mut class = class;
        let mut name = Self::string(name)?;
        let mut signature = Self::string(signature)?;
        let lookup = if static_method {
            c"GetStaticMethodID"
        } else {
            c"GetMethodID"
        };
        Self::require(
            self.call(
                lookup,
                &mut [
                    ptr::from_mut(&mut class).cast(),
                    ptr::from_mut(&mut name).cast(),
                    ptr::from_mut(&mut signature).cast(),
                ],
            )?,
            "Java method",
        )
    }

    unsafe fn args(&self, values: &[u64]) -> Result<Handle, &'static str> {
        let create = super::patchlib_array_create.ok_or("JNI argument array allocation")?;
        let set = super::patchlib_array_set.ok_or("JNI argument array access")?;
        let array = Self::require(
            create(values.len().max(1), self.value_type),
            "JNI argument array allocation",
        )?;
        for (index, value) in values.iter().enumerate() {
            let mut value = *value;
            if !set(array, index, ptr::from_mut(&mut value).cast()) {
                return Err("JNI argument array write");
            }
        }
        Ok(array)
    }

    unsafe fn java<T: Default>(
        &self,
        binding: &'static CStr,
        mut receiver: Handle,
        mut method: Handle,
        values: &[u64],
    ) -> Result<T, &'static str> {
        let mut args = self.args(values).inspect_err(|error| {
            trace_line(&format!(
                "workshop: Android restart {binding:?} args={}: {error}",
                values.len()
            ));
        })?;
        self.call(
            binding,
            &mut [
                ptr::from_mut(&mut receiver).cast(),
                ptr::from_mut(&mut method).cast(),
                ptr::from_mut(&mut args).cast(),
            ],
        )
    }
}

#[cfg(target_os = "android")]
unsafe fn request_android_foreground_restart(
    jni_type: Handle,
    mut activity: Handle,
) -> Result<(), &'static str> {
    let get_type = weapon::patchlib_type_get_type.ok_or("type lookup")?;
    let value_type = RestartJni::require(
        get_type(c"UnityEngine".as_ptr(), c"jvalue".as_ptr()),
        "Unity jvalue",
    )?;
    let jni = RestartJni {
        ty: jni_type,
        value_type,
    };
    let activity_type = RestartJni::require(
        jni.call(
            c"GetObjectClass",
            &mut [ptr::from_mut(&mut activity).cast()],
        )?,
        "Activity class",
    )?;
    let focused = jni.method(activity_type, false, c"hasWindowFocus", c"()Z")?;
    if !jni.java::<bool>(c"CallBooleanMethod", activity, focused, &[])? {
        return Err("game window is not focused");
    }
    // The helper runs inside the existing game app. Loading it from memory
    // avoids adding an APK, an Android component, or a filesystem code cache.
    let dex = CString::new(include_str!(
        "../android/restart/WorkshopRestart.dex.base64"
    ))
    .map_err(|_| "restart helper encoding")?;
    let mut payload = RestartJni::string(&dex)?;
    let payload: Handle = jni.call(c"NewStringUTF", &mut [ptr::from_mut(&mut payload).cast()])?;
    let base64 = jni.class(c"android/util/Base64")?;
    let decode = jni.method(base64, true, c"decode", c"(Ljava/lang/String;I)[B")?;
    let bytes: Handle = jni.java(
        c"CallStaticObjectMethod",
        base64,
        decode,
        &[payload as u64, 0],
    )?;
    let buffer_type = jni.class(c"java/nio/ByteBuffer")?;
    let wrap = jni.method(buffer_type, true, c"wrap", c"([B)Ljava/nio/ByteBuffer;")?;
    let buffer: Handle = jni.java(
        c"CallStaticObjectMethod",
        buffer_type,
        wrap,
        &[bytes as u64],
    )?;

    let get_loader = jni.method(
        activity_type,
        false,
        c"getClassLoader",
        c"()Ljava/lang/ClassLoader;",
    )?;
    let parent: Handle = jni.java(c"CallObjectMethod", activity, get_loader, &[])?;
    let loader_type = jni.class(c"dalvik/system/InMemoryDexClassLoader")?;
    let ctor = jni.method(
        loader_type,
        false,
        c"<init>",
        c"(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
    )?;
    let loader = RestartJni::require(
        jni.java(
            c"NewObject",
            loader_type,
            ctor,
            &[buffer as u64, parent as u64],
        )?,
        "restart helper class loader",
    )?;
    let load = jni.method(
        loader_type,
        false,
        c"loadClass",
        c"(Ljava/lang/String;)Ljava/lang/Class;",
    )?;
    let mut name = RestartJni::string(c"org.rustloader.android.WorkshopRestart")?;
    let name: Handle = jni.call(c"NewStringUTF", &mut [ptr::from_mut(&mut name).cast()])?;
    let helper = RestartJni::require(
        jni.java(c"CallObjectMethod", loader, load, &[name as u64])?,
        "restart helper class",
    )?;
    let request = jni.method(helper, true, c"request", c"(Landroid/app/Activity;)V")?;
    trace_line("workshop: handing off foreground restart to Android");
    jni.java(c"CallStaticVoidMethod", helper, request, &[activity as u64])
}

fn workshop_mod_directory() -> Option<std::path::PathBuf> {
    let logs = LOGS_DIR.load(Ordering::Relaxed) as *const c_char;
    if logs.is_null() {
        return None;
    }
    let path = unsafe { CStr::from_ptr(logs) }.to_str().ok()?;
    let root = Path::new(path)
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "mods"))?;
    Some(root.join(crate::LOADER_ID))
}

fn workshop_mod_entries(restart_pending: bool) -> Vec<String> {
    let mut entries = std::collections::BTreeMap::new();
    let dir = workshop_mod_directory();
    let configured = dir
        .as_ref()
        .and_then(|dir| std::fs::read_to_string(dir.join("enables.txt")).ok());
    let mut catalog_read = false;
    if let Some(files) = dir
        .as_ref()
        .and_then(|dir| std::fs::read_dir(dir.join("mod")).ok())
    {
        catalog_read = true;
        for file in files.filter_map(Result::ok) {
            if !file.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            if let Ok(id) = file.file_name().into_string() {
                if crate::dev_id_allowed(&id) {
                    entries.insert(id, 0);
                }
            }
        }
    }
    if let Ok(mods) = crate::workshop_mod_snapshot() {
        for (id, state) in mods {
            entries.insert(id.to_string_lossy().into_owned(), state);
        }
    }
    let mut rows: Vec<_> = entries
        .into_iter()
        .map(|(id, flags)| {
            let loaded = flags & crate::WORKSHOP_LOADED != 0;
            let hot = dir
                .as_ref()
                .is_some_and(|dir| crate::workshop_mod_can_toggle(dir, &id));
            let startup = configured.as_ref().and_then(|list| {
                dir.as_ref()
                    .and_then(|dir| crate::workshop_mod_config(dir, &id))
                    .map(|_| list.lines().any(|line| line.trim() == id))
            });
            let state = if flags & crate::WORKSHOP_CLEANUP_PENDING != 0 {
                "清理未完成"
            } else if let Some(enabled) =
                startup.filter(|enabled| !hot || (restart_pending && loaded != *enabled))
            {
                match (enabled, loaded) {
                    (true, false) => "重启后启用",
                    (false, true) => "重启后停用",
                    (true, true) => "已启用 · 重启生效",
                    (false, false) => "未启用 · 重启生效",
                }
            } else {
                match (hot, loaded) {
                    (true, true) => "已加载",
                    (true, false) => "未加载",
                    (false, true) => "已加载 · 仅查看",
                    (false, false) => "未加载 · 仅查看",
                }
            };
            format!("{state}  {id}")
        })
        .collect();
    if !catalog_read {
        rows.insert(0, "无法读取已安装模组目录".to_owned());
    } else if rows.is_empty() {
        rows.push("未安装 Rust 模组".to_owned());
    }
    rows
}

fn workshop_extension_dir(extension: &str) -> Option<std::path::PathBuf> {
    let logs = LOGS_DIR.load(Ordering::Relaxed) as *const c_char;
    if logs.is_null() {
        return None;
    }
    let path = unsafe { CStr::from_ptr(logs) }.to_str().ok()?;
    let files = std::path::Path::new(path)
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "mods"))?
        .parent()?;
    Some(files.join(format!(
        "module/private/eternal.future.{extension}packextension"
    )))
}

static WORKSHOP_STARTUP_TEXTURES: OnceLock<Option<std::collections::BTreeSet<String>>> =
    OnceLock::new();

fn read_workshop_startup_textures() -> Option<std::collections::BTreeSet<String>> {
    let config = std::fs::read(workshop_extension_dir("texture")?.join("config.json")).ok()?;
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&config).ok()?;
    let mut enabled = std::collections::BTreeSet::new();
    for row in rows {
        let name = row["file"].as_str()?;
        if row["enable"].as_bool()? {
            enabled.insert(name.to_owned());
        }
    }
    Some(enabled)
}

fn persist_workshop_packs(
    extension: &str,
    changes: &std::collections::BTreeMap<String, bool>,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    if changes.is_empty() {
        return Ok(());
    }
    let invalid = || {
        Error::new(
            ErrorKind::InvalidData,
            "unregistered or duplicate TEF texture pack",
        )
    };
    let dir = workshop_extension_dir(extension).ok_or_else(invalid)?;
    let config = dir.join("config.json");
    let original = std::fs::read(&config)?;
    let mut rows: Vec<serde_json::Value> =
        serde_json::from_slice(&original).map_err(Error::other)?;
    for (name, enabled) in changes {
        let mut matching = rows
            .iter_mut()
            .filter(|row| row["file"].as_str() == Some(name));
        let row = matching.next().ok_or_else(invalid)?;
        if matching.next().is_some() || row["enable"].as_bool().is_none() {
            return Err(invalid());
        }
        row["enable"] = (*enabled).into();
    }
    let encoded = serde_json::to_vec_pretty(&rows).map_err(Error::other)?;
    replace_workshop_config(&config, &original, &encoded)
}

fn persist_workshop_mod(dir: &Path, id: &str, enabled: bool) -> std::io::Result<()> {
    persist_workshop_mods(dir, [(id, enabled)])
}

fn persist_workshop_mods<'a>(
    dir: &Path,
    changes: impl IntoIterator<Item = (&'a str, bool)>,
) -> std::io::Result<()> {
    let config = dir.join("enables.txt");
    let original = std::fs::read(&config)?;
    let source = std::str::from_utf8(&original).map_err(std::io::Error::other)?;
    let mut lines: Vec<_> = source.lines().collect();
    let mut changed = false;
    for (id, enabled) in changes {
        let had_id = lines.iter().any(|line| line.trim() == id);
        match (had_id, enabled) {
            (false, true) => lines.push(id),
            (true, false) => lines.retain(|line| line.trim() != id),
            _ => continue,
        }
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    let mut encoded = lines.join("\n");
    if !lines.is_empty() {
        encoded.push('\n');
    }
    replace_workshop_config(&config, &original, encoded.as_bytes())
}

fn replace_workshop_config(config: &Path, original: &[u8], encoded: &[u8]) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let tmp = config.with_extension(format!("rustloader-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        file.write_all(encoded)?;
        file.sync_all()?;
        drop(file);
        if std::fs::read(config)? != original {
            return Err(Error::new(
                ErrorKind::WouldBlock,
                "TEF configuration changed",
            ));
        }
        std::fs::rename(&tmp, config)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
#[test]
fn workshop_mod_persistence_preserves_order_and_other_ids() -> std::io::Result<()> {
    let dir = std::env::temp_dir().join(format!("rustloader-workshop-test-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let config = dir.join("enables.txt");
    let result = (|| {
        std::fs::write(&config, b"last.id\r\nfirst.id\r\n")?;
        persist_workshop_mod(&dir, "new.mod", true)?;
        persist_workshop_mod(&dir, "new.mod", true)?;
        assert_eq!(std::fs::read(&config)?, b"last.id\nfirst.id\nnew.mod\n");
        persist_workshop_mods(&dir, [("first.id", false), ("cold.mod", true)])?;
        assert_eq!(std::fs::read(&config)?, b"last.id\nnew.mod\ncold.mod\n");
        Ok(())
    })();
    std::fs::remove_file(config)?;
    std::fs::remove_dir(dir)?;
    result
}

fn workshop_pack_location(category: usize) -> Option<(&'static str, &'static str)> {
    Some(match category {
        2 => ("texture", "texture_packs"),
        3 => ("audio", "audio_packs"),
        4 => ("language", "language_packs"),
        5 => ("font", "font_packs"),
        _ => return None,
    })
}

fn workshop_pack_entries(category: usize) -> Vec<String> {
    let Some((extension, folder)) = workshop_pack_location(category) else {
        return Vec::new();
    };
    let Some(extension_dir) = workshop_extension_dir(extension) else {
        return vec!["无法定位 TEF 资源包目录".to_owned()];
    };
    let directory = extension_dir.join(folder);
    let files = match std::fs::read_dir(directory) {
        Ok(files) => files,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return vec!["未找到 TEF 资源包目录".to_owned()];
        }
        Err(_) => return vec!["无法读取 TEF 资源包目录".to_owned()],
    };
    let mut entries: Vec<_> = files
        .filter_map(Result::ok)
        .filter(|file| file.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|file| {
            file.path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .collect();
    let config = std::fs::read(extension_dir.join("config.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).ok());
    let selected = std::fs::read(extension_dir.join("selected.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Option<String>>(&bytes).ok());
    for name in &mut entries {
        let enabled = match category {
            2 | 4 => config
                .as_ref()
                .and_then(|rows| {
                    rows.iter()
                        .find(|row| row["file"].as_str() == Some(name.as_str()))
                })
                .and_then(|row| row["enable"].as_bool()),
            5 => selected
                .as_ref()
                .map(|file| file.as_deref() == Some(name.as_str())),
            _ => None,
        };
        let state = match enabled {
            Some(true) if category == 5 => "当前选用",
            Some(true) => "配置已启用",
            Some(false) if category == 5 => "未选用",
            Some(false) => "配置未启用",
            None => "状态未知",
        };
        *name = format!("{state}  {name}");
    }
    entries.sort_unstable();
    if entries.is_empty() {
        entries.push("目录里没有 ZIP 资源包".to_owned());
    }
    entries
}

fn workshop_entry_name(id: &str, category: usize) -> &str {
    if category == 1 {
        id.rsplit('.').next().unwrap_or(id)
    } else {
        let stem = id
            .strip_suffix(".zip")
            .or_else(|| id.strip_suffix(".ZIP"))
            .unwrap_or(id);
        let stem = ["tex_", "audio_", "lang_", "font_"]
            .into_iter()
            .find_map(|prefix| stem.strip_prefix(prefix))
            .unwrap_or(stem);
        stem.rsplit_once('-')
            .filter(|(name, author)| !name.is_empty() && !author.is_empty())
            .map_or(stem, |(name, _)| name)
    }
}

fn workshop_display_row(
    entry: &str,
    category: usize,
    draft: &std::collections::BTreeMap<String, bool>,
) -> String {
    let Some((status, id)) = entry.split_once("  ") else {
        return entry.to_owned();
    };
    let name = workshop_entry_name(id, category);
    let status = match draft.get(id) {
        Some(true) if category == 5 => "待选用",
        Some(false) if category == 5 => "待恢复默认",
        None if category == 5 && !draft.is_empty() && status == "当前选用" => "待取消选用",
        Some(true) => "待启用",
        Some(false) => "待关闭",
        None => status,
    };
    format!("{status}  {name}")
}

fn plan_workshop_packs(
    packs: std::collections::BTreeSet<String>,
    disabled: std::collections::BTreeSet<String>,
) -> Result<Vec<WorkshopTextureEntry>, &'static str> {
    let dir = workshop_extension_dir("texture").ok_or("无法读取材质包目录")?;
    let config = std::fs::read(dir.join("config.json")).map_err(|_| "无法读取材质包优先级")?;
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&config).map_err(|_| "无法读取材质包优先级")?;
    let mut vanilla = std::collections::BTreeMap::new();
    for name in &disabled {
        for mut texture in index_workshop_pack(name)? {
            texture.path = workshop_asset_path(&texture.path).ok_or("无法定位原版贴图路径")?;
            texture.source = None;
            vanilla.insert(texture.path.to_ascii_lowercase(), texture);
        }
    }
    let mut candidates = packs.clone();
    if !disabled.is_empty() {
        let startup = WORKSHOP_STARTUP_TEXTURES
            .get()
            .and_then(Option::as_ref)
            .ok_or("无法确认游戏启动时加载的材质包")?;
        candidates.extend(startup.difference(&disabled).cloned());
    }
    let mut ordered: Vec<_> = candidates
        .into_iter()
        .map(|name| {
            let priority = rows
                .iter()
                .find(|row| row["file"].as_str() == Some(name.as_str()))
                .and_then(|row| row["priority"].as_i64())
                .unwrap_or(i64::MAX);
            (priority, name)
        })
        .collect();
    ordered.sort_unstable();
    let mut merged = std::collections::BTreeMap::new();
    for (_, name) in ordered {
        let textures = match index_workshop_pack(&name) {
            Err("这个包的 Content/Images 目录没有 PNG 贴图") if !packs.contains(&name) => {
                continue
            }
            result => result?,
        };
        for texture in textures {
            let key = workshop_asset_path(&texture.path)
                .ok_or("无法识别贴图路径")?
                .to_ascii_lowercase();
            if !packs.contains(&name) && !vanilla.contains_key(&key) {
                continue;
            }
            merged.entry(key).or_insert(texture);
        }
    }
    for (key, texture) in vanilla {
        merged.entry(key).or_insert(texture);
    }
    let mut entries: Vec<_> = merged.into_values().collect();
    entries.sort_by(|a, b| a.source.cmp(&b.source));
    Ok(entries)
}

enum WorkshopDecode {
    Indexed(usize),
    Texture(DecodedWorkshopTexture),
}

fn stream_workshop_packs(
    packs: std::collections::BTreeSet<String>,
    disabled: std::collections::BTreeSet<String>,
    send: &std::sync::mpsc::SyncSender<Result<WorkshopDecode, &'static str>>,
) -> Result<(), &'static str> {
    let entries = plan_workshop_packs(packs, disabled)?;
    if send
        .send(Ok(WorkshopDecode::Indexed(entries.len())))
        .is_err()
    {
        return Ok(());
    }
    let mut archive = None;
    for entry in entries {
        let texture = decode_workshop_entry(entry, &mut archive)?;
        if send.send(Ok(WorkshopDecode::Texture(texture))).is_err() {
            break;
        }
    }
    Ok(())
}

#[derive(Clone)]
enum WorkshopLanguageSource {
    Json(CString),
    Binary(std::sync::Arc<WorkshopBinaryLanguage>),
}

struct WorkshopBinaryLanguage {
    data: Vec<u8>,
    decoder: Vec<u8>,
}

#[cfg(target_os = "android")]
thread_local! {
    static WORKSHOP_LANGUAGE_CAPTURE: std::cell::RefCell<Option<(Handle, Handle, Vec<CString>)>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "android")]
unsafe extern "C" fn workshop_capture_language(
    method: Handle,
    instance: Handle,
    result: Handle,
    args: *mut Handle,
) -> bool {
    WORKSHOP_LANGUAGE_CAPTURE.with(|capture| {
        let mut capture = capture.borrow_mut();
        if let Some((target, manager, texts)) = capture.as_mut() {
            if method == *target && instance == *manager && !args.is_null() && !(*args).is_null() {
                let text = *(*args).cast::<Handle>();
                if text.is_null() {
                    return false;
                }
                let Some(convert) = super::town_mood::patchlib_string_cstr else {
                    return false;
                };
                let raw = convert(text);
                if raw.is_null() {
                    return false;
                }
                extern "C" {
                    fn free(value: *mut c_void);
                }
                let copied = CStr::from_ptr(raw).to_owned();
                free(raw.cast());
                texts.push(copied);
                return true;
            }
        }
        drop(capture);
        weapon::patchlib_method_invoke_args
            .is_some_and(|invoke| invoke(method, instance, result, args))
    })
}

#[cfg(target_os = "android")]
unsafe fn workshop_decode_binary(
    source: &WorkshopBinaryLanguage,
    manager: Handle,
    load_text: Handle,
) -> Result<Vec<CString>, &'static str> {
    type Invoke = unsafe extern "C" fn(Handle, Handle, Handle, *mut Handle) -> bool;
    type Init = unsafe extern "C" fn(*const u8, usize);
    type Load = unsafe extern "C" fn(Handle);
    // Match TEF's local, lazy loading for a localizationbinary decoder.
    let library =
        crate::memdl::Library::from_image(source.decoder.clone(), 6).map_err(|error| {
            trace_line(&format!(
                "workshop: binary language decoder load failed: {error}"
            ));
            "无法加载汉化包自带的解码库"
        })?;
    let init = library
        .get::<Init>(b"init\0")
        .map_err(|_| "汉化解码库缺少 init 接口")?;
    let load = library
        .get::<Load>(b"load\0")
        .map_err(|_| "汉化解码库缺少 load 接口")?;
    macro_rules! bind_decoder_api {
        ($symbol:literal, $api:expr, $signature:ty) => {{
            let function: $signature = $api.ok_or("当前 TEF 内核缺少所需的汉化调用接口")?;
            let slot = library.get::<*mut Option<$signature>>($symbol).map_err(|error| {
                trace_line(&format!("workshop: binary decoder missing API slot: {error}"));
                "汉化解码库 ABI 不匹配"
            })?;
            slot.write(Some(function));
            slot
        }};
    }
    bind_decoder_api!(
        b"patchlib_type_get_type\0",
        weapon::patchlib_type_get_type,
        unsafe extern "C" fn(*const c_char, *const c_char) -> Handle
    );
    bind_decoder_api!(
        b"patchlib_type_get_method_by_param_count\0",
        weapon::patchlib_type_get_method_by_param_count,
        unsafe extern "C" fn(Handle, *const c_char, c_int) -> Handle
    );
    bind_decoder_api!(
        b"patchlib_string_create\0",
        patchlib_string_create,
        unsafe extern "C" fn(*const c_char) -> Handle
    );
    let invoke = bind_decoder_api!(
        b"patchlib_method_invoke_args\0",
        weapon::patchlib_method_invoke_args,
        Invoke
    );
    init(source.data.as_ptr(), source.data.len());
    // The package's load(manager) sends JSON to LoadLanguageFromFileText.
    // Capture that one call through this library's API slot before changing the game.
    invoke.write(Some(workshop_capture_language));
    WORKSHOP_LANGUAGE_CAPTURE
        .with(|state| *state.borrow_mut() = Some((load_text, manager, Vec::new())));
    load(manager);
    let texts = WORKSHOP_LANGUAGE_CAPTURE
        .with(|state| state.borrow_mut().take())
        .map(|(_, _, texts)| texts)
        .unwrap_or_default();
    if texts.is_empty()
        || texts.iter().any(|text| {
            !serde_json::from_slice::<serde_json::Value>(text.to_bytes())
                .is_ok_and(|value| value.is_object())
        })
    {
        return Err("二进制汉化解码没有返回有效译文");
    }
    Ok(texts)
}

#[cfg(not(target_os = "android"))]
unsafe fn workshop_decode_binary(
    _: &WorkshopBinaryLanguage,
    _: Handle,
    _: Handle,
) -> Result<Vec<CString>, &'static str> {
    Err("二进制汉化解码需要 Android ARM64")
}

fn read_workshop_binary_language(
    zip: &mut WorkshopZip,
) -> Result<WorkshopLanguageSource, &'static str> {
    use std::io::Read;
    let config: serde_json::Value = serde_json::from_reader(
        zip.by_name("config.json")
            .map_err(|_| "找不到二进制汉化包配置")?
            .take(64 * 1024),
    )
    .map_err(|_| "无法读取二进制汉化配置")?;
    if config["fileextension"].as_str() != Some("localizationbinary") {
        return Err("汉化包未声明支持的二进制格式");
    }
    let mut read = |name, limit| -> Result<Vec<u8>, &'static str> {
        let entry = zip
            .by_name(name)
            .map_err(|_| "二进制汉化包缺少数据或解码库")?;
        if entry.size() > limit {
            return Err("二进制汉化文件过大");
        }
        let mut bytes = Vec::new();
        entry
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "无法读取二进制汉化文件")?;
        if bytes.len() as u64 > limit {
            return Err("二进制汉化文件过大");
        }
        Ok(bytes)
    };
    let data = read("localization", 16 * 1024 * 1024)?;
    if data.len() < 136 || !data.starts_with(b"TERRARIA_SECURE_LOCAL_v2.0") {
        return Err("不支持的二进制汉化数据版本");
    }
    let decoder = read("lib/liblocalization.android.arm64.so", 8 * 1024 * 1024)?;
    if !decoder.starts_with(b"\x7fELF\x02\x01") || decoder.get(18..20) != Some(&[183, 0]) {
        return Err("汉化包缺少有效的 Android ARM64 解码库");
    }
    Ok(WorkshopLanguageSource::Binary(std::sync::Arc::new(
        WorkshopBinaryLanguage { data, decoder },
    )))
}

struct WorkshopLanguagePlan {
    changes: std::collections::BTreeMap<String, bool>,
    previous: Vec<WorkshopLanguageSource>,
    next: Vec<WorkshopLanguageSource>,
}

fn workshop_language_files(name: &str) -> Result<Vec<WorkshopLanguageSource>, &'static str> {
    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(std::path::Component::Normal(_))) || parts.next().is_some() {
        return Err("汉化包文件名无效");
    }
    let dir = workshop_extension_dir("language").ok_or("无法读取汉化包目录")?;
    let file =
        std::fs::File::open(dir.join("language_packs").join(name)).map_err(|_| "无法打开汉化包")?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "汉化包 ZIP 无法读取")?;
    let mut files = std::collections::BTreeMap::new();
    let mut bytes = 0;
    for index in 0..zip.len() {
        use std::io::Read;
        let mut entry = zip.by_index(index).map_err(|_| "无法读取汉化文件")?;
        let path = entry.name().replace('\\', "/").to_ascii_lowercase();
        if !entry.is_file()
            || entry.enclosed_name().is_none()
            || !path.starts_with("localization/")
            || !path.ends_with(".json")
        {
            continue;
        }
        let mut text = Vec::new();
        entry
            .by_ref()
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut text)
            .map_err(|_| "无法读取汉化文件")?;
        bytes += text.len();
        if text.len() > 8 * 1024 * 1024 || bytes > 32 * 1024 * 1024 {
            return Err("汉化 JSON 文件过大");
        }
        let text = text.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&text);
        let value: serde_json::Value =
            serde_json::from_slice(text).map_err(|_| "汉化 JSON 格式有误")?;
        if !value.is_object() {
            return Err("汉化 JSON 根节点必须是对象");
        }
        files.insert(
            path,
            CString::new(text).map_err(|_| "汉化 JSON 含无效字符")?,
        );
    }
    if files.is_empty() {
        return Ok(vec![read_workshop_binary_language(&mut zip)?]);
    }
    Ok(files
        .into_values()
        .map(WorkshopLanguageSource::Json)
        .collect())
}

fn plan_workshop_language(
    changes: std::collections::BTreeMap<String, bool>,
) -> Result<WorkshopLanguagePlan, &'static str> {
    let dir = workshop_extension_dir("language").ok_or("无法读取汉化配置")?;
    let config = std::fs::read(dir.join("config.json")).map_err(|_| "无法读取汉化配置")?;
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&config).map_err(|_| "无法解析汉化配置")?;
    let mut ordered = Vec::new();
    for row in rows {
        let name = row["file"].as_str().ok_or("汉化配置缺少文件名")?.to_owned();
        let enabled = row["enable"].as_bool().ok_or("汉化配置缺少启停状态")?;
        let priority = row["priority"].as_i64().unwrap_or(i64::MAX);
        let selected = changes.get(&name).copied().unwrap_or(enabled);
        if enabled || selected {
            ordered.push((priority, name, enabled, selected));
        }
    }
    if changes
        .keys()
        .any(|name| !ordered.iter().any(|(_, file, _, _)| file == name))
    {
        return Err("汉化包配置已变化，请重新打开工坊");
    }
    // Lower priority numbers win, so load them last.
    ordered.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut previous = Vec::new();
    let mut next = Vec::new();
    for (_, name, enabled, selected) in ordered {
        let files = workshop_language_files(&name)?;
        if enabled {
            previous.extend(files.iter().cloned());
        }
        if selected {
            next.extend(files);
        }
    }
    Ok(WorkshopLanguagePlan {
        changes,
        previous,
        next,
    })
}

unsafe fn apply_workshop_language(plan: &WorkshopLanguagePlan) -> Result<(), &'static str> {
    let (Some(ty), Some(method), Some(invoke), Some(string)) = (
        weapon::patchlib_type_get_type,
        weapon::patchlib_type_get_method_by_param_count,
        weapon::patchlib_method_invoke_args,
        patchlib_string_create,
    ) else {
        return Err("PE 汉化刷新接口不可用");
    };
    let manager = ty(
        c"Terraria.Localization".as_ptr(),
        c"LanguageManager".as_ptr(),
    );
    if manager.is_null() {
        return Err("找不到 PE 语言管理器");
    }
    let instance = read_value::<Handle>(find_field(manager, "Instance"), ptr::null_mut())
        .filter(|value| !value.is_null())
        .ok_or("PE 语言管理器尚未就绪")?;
    let active = read_value::<Handle>(find_field(manager, "ActiveCulture"), instance)
        .filter(|value| !value.is_null())
        .ok_or("无法读取当前语言")?;
    let fallback = read_value::<Handle>(find_field(manager, "_fallbackCulture"), instance)
        .filter(|value| !value.is_null())
        .ok_or("无法读取默认语言")?;
    let load_base = method(manager, c"LoadFilesForCulture".as_ptr(), 1);
    let load_text = method(manager, c"LoadLanguageFromFileText".as_ptr(), 1);
    let copy = method(manager, c"ProcessCopyCommandsInTexts".as_ptr(), 0);
    if [load_base, load_text, copy].contains(&ptr::null_mut()) {
        return Err("PE 汉化刷新接口不可用");
    }
    let callback = read_value::<Handle>(find_field(manager, "OnLanguageChanged"), instance)
        .unwrap_or(ptr::null_mut());
    let notify = if callback.is_null() {
        ptr::null_mut()
    } else {
        let callback_type = ty(
            c"Terraria.Localization".as_ptr(),
            c"LanguageChangeCallback".as_ptr(),
        );
        if callback_type.is_null() {
            return Err("PE 语言刷新回调不可用");
        }
        let notify = method(callback_type, c"Invoke".as_ptr(), 1);
        if notify.is_null() {
            return Err("PE 语言刷新回调不可用");
        }
        notify
    };
    let mut decoded = std::collections::BTreeMap::new();
    let mut materialize =
        |sources: &[WorkshopLanguageSource]| -> Result<Vec<CString>, &'static str> {
            let mut texts = Vec::new();
            for source in sources {
                match source {
                    WorkshopLanguageSource::Json(text) => texts.push(text.clone()),
                    WorkshopLanguageSource::Binary(binary) => {
                        let key = std::sync::Arc::as_ptr(binary) as usize;
                        if let std::collections::btree_map::Entry::Vacant(entry) =
                            decoded.entry(key)
                        {
                            entry.insert(workshop_decode_binary(binary, instance, load_text)?);
                        }
                        texts.extend(decoded[&key].iter().cloned());
                    }
                }
            }
            Ok(texts)
        };
    let previous = materialize(&plan.previous)?;
    let next = materialize(&plan.next)?;
    let apply = |files: &[CString]| -> bool {
        let call = |method, object, mut arg: Handle| {
            let mut args = [ptr::from_mut(&mut arg).cast()];
            invoke(method, object, ptr::null_mut(), args.as_mut_ptr())
        };
        if !call(load_base, instance, fallback)
            || (active != fallback && !call(load_base, instance, active))
        {
            return false;
        }
        for file in files {
            let text = string(file.as_ptr());
            if text.is_null() || !call(load_text, instance, text) {
                return false;
            }
        }
        invoke(copy, instance, ptr::null_mut(), ptr::null_mut())
            && (notify.is_null() || call(notify, callback, instance))
    };
    if !apply(&next) {
        let restored = apply(&previous);
        trace_line(&format!(
            "workshop: language application failed, rollback={restored}"
        ));
        return Err("即时刷新汉化失败，详情见日志");
    }
    if let Err(error) = persist_workshop_packs("language", &plan.changes) {
        let restored = apply(&previous);
        trace_line(&format!(
            "workshop: language configuration save failed: {error}, rollback={restored}"
        ));
        return Err("汉化配置保存失败，已尝试恢复原状态");
    }
    emit("workshop_language_reload_complete", plan.changes.len());
    Ok(())
}

struct WorkshopReload {
    mods: Option<(usize, std::collections::btree_map::IntoIter<String, bool>)>,
    startup_mods: Option<std::collections::BTreeMap<String, bool>>,
    font: Option<workshop_font::Job>,
    applied: std::collections::BTreeSet<String>,
    language: Option<std::sync::mpsc::Receiver<Result<WorkshopLanguagePlan, &'static str>>>,
    started: Instant,
    disabled: std::collections::BTreeSet<String>,
    packs: std::collections::BTreeSet<String>,
    decode: Option<std::sync::mpsc::Receiver<Result<WorkshopDecode, &'static str>>>,
    prepared: Vec<WorkshopTexture>,
    title_wait: Option<Instant>,
    unresolved_originals: usize,
    total: usize,
}

impl WorkshopReload {
    fn start(
        packs: std::collections::BTreeSet<String>,
        disabled: std::collections::BTreeSet<String>,
    ) -> Result<Self, &'static str> {
        let decode = if !packs.is_empty() || !disabled.is_empty() {
            let (send, receive) = std::sync::mpsc::sync_channel(2);
            let files = packs.clone();
            let off = disabled.clone();
            std::thread::Builder::new()
                .name("workshop-textures".into())
                .spawn(move || {
                    if let Err(error) = stream_workshop_packs(files, off, &send) {
                        let _ = send.send(Err(error));
                    }
                })
                .map_err(|_| "无法启动贴图读取任务")?;
            Some(receive)
        } else {
            None
        };
        Ok(Self {
            applied: Default::default(),
            language: None,
            font: None,
            mods: None,
            startup_mods: None,
            started: Instant::now(),
            packs,
            disabled,
            decode,
            prepared: Vec::new(),
            title_wait: None,
            unresolved_originals: 0,
            total: 0,
        })
    }

    fn start_language(
        changes: std::collections::BTreeMap<String, bool>,
    ) -> Result<Self, &'static str> {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("workshop-language".into())
            .spawn(move || {
                let _ = send.send(plan_workshop_language(changes));
            })
            .map_err(|_| "无法启动汉化读取任务")?;
        let mut reload = Self::start(Default::default(), Default::default())?;
        reload.language = Some(receive);
        Ok(reload)
    }

    fn start_font(draft: &std::collections::BTreeMap<String, bool>) -> Result<Self, &'static str> {
        let (name, enabled) = draft.iter().next().ok_or("没有待应用的字体更改")?;
        if draft.len() != 1 {
            return Err("一次只能选用一个字体包");
        }
        let mut reload = Self::start(Default::default(), Default::default())?;
        reload.font = Some(workshop_font::Job::start(enabled.then(|| name.clone()))?);
        Ok(reload)
    }

    fn start_mods(
        draft: std::collections::BTreeMap<String, bool>,
        restart_pending: bool,
    ) -> Result<Self, &'static str> {
        let mut reload = Self::start(Default::default(), Default::default())?;
        let dir = workshop_mod_directory().ok_or("无法定位 RustLoader 模组目录")?;
        if !restart_pending && draft.keys().all(|id| crate::workshop_mod_can_toggle(&dir, id)) {
            reload.mods = Some((draft.len(), draft.into_iter()));
        } else {
            if draft.keys().any(|id| crate::workshop_mod_config(&dir, id).is_none()) {
                return Err("模组安装不完整，无法保存启动名单");
            }
            reload.startup_mods = Some(draft);
        }
        Ok(reload)
    }

    unsafe fn advance(&mut self, menu: &mut Menu) -> Result<bool, &'static str> {
        if self.started.elapsed().as_millis() < 180 {
            return Ok(false);
        }
        if let Some(changes) = self.startup_mods.take() {
            if !in_main_menu() {
                return Err("请回到主菜单再应用模组更改");
            }
            let dir = workshop_mod_directory().ok_or("无法定位 RustLoader 模组目录")?;
            persist_workshop_mods(&dir, changes.iter().map(|(id, enabled)| (id.as_str(), *enabled)))
                .map_err(|error| {
                    trace_line(&format!("workshop: startup mod batch save failed: {error}"));
                    "启动名单保存失败，关闭工坊可重试"
                })?;
            menu.workshop_pack_drafts[1].clear();
            menu.workshop_restart_pending = true;
            #[cfg(target_os = "android")]
            if let Err(error) = std::fs::write(dir.join(RESTART_SPLASH_MARKER), b"") {
                trace_line(&format!("workshop: restart loading marker write failed: {error}"));
            }
            return Ok(true);
        }
        if let Some((_, entries)) = &mut self.mods {
            let Some((name, enabled)) = entries.next() else {
                return Ok(true);
            };
            if !in_main_menu() {
                return Err("请回到主菜单再应用模组更改");
            }
            let dir = workshop_mod_directory().ok_or("无法定位 RustLoader 模组目录")?;
            if let Err(code) = crate::workshop_set_mod(&dir, &name, enabled) {
                trace_line(&format!(
                    "workshop: mod {name}, enable={enabled}, result={code}"
                ));
                return Err("模组切换失败，详情见日志");
            }
            if let Err(error) = persist_workshop_mod(&dir, &name, enabled) {
                trace_line(&format!("workshop: mod {name}, save enable={enabled}: {error}"));
                return Err("模组已切换，启动名单保存失败，关闭工坊可重试");
            }
            menu.workshop_pack_drafts[1].remove(&name);
            trace_line(&format!("workshop: mod {name}, enabled={enabled}"));
            return Ok(false);
        }
        if let Some(font) = &mut self.font {
            let done = font.advance(&mut menu.workshop_font_state)?;
            if done {
                menu.workshop_pack_drafts[5].clear();
            }
            return Ok(done);
        }
        if let Some(language) = &self.language {
            return match language.try_recv() {
                Ok(plan) => {
                    apply_workshop_language(&plan?)?;
                    menu.workshop_pack_drafts[4].clear();
                    Ok(true)
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => Ok(false),
                Err(_) => Err("汉化读取任务已中断"),
            };
        }
        if self.decode.is_none() && self.total == 0 {
            if !menu.workshop_logos.is_empty() {
                restore_workshop_textures(menu)?;
            }
            menu.workshop_runtime_packs.clear();
            menu.workshop_disabled_startup.clear();
            return Ok(true);
        }
        let frame = Instant::now();
        while let Some(decode) = &self.decode {
            if self.total > 0 && self.prepared.len() + self.unresolved_originals == self.total {
                self.decode = None;
                break;
            }
            let (field, slot, (width, height, rgba), path) = match decode.try_recv() {
                Ok(Ok(WorkshopDecode::Indexed(total))) => {
                    if total == 0 {
                        return Err("没有需要加载的贴图");
                    }
                    self.total = total;
                    continue;
                }
                Ok(Ok(WorkshopDecode::Texture(texture))) => texture,
                Ok(Err(error)) => return Err(error),
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(false),
                Err(_) => return Err("贴图读取任务已中断"),
            };
            match prepare_workshop_texture(
                field,
                slot,
                width,
                height,
                &rgba,
                &menu.workshop_logos,
                (width == 0).then_some(path.as_str()),
                &path,
            ) {
                Some(texture) => self.prepared.push(texture),
                None if width == 0 && field.to_bytes().is_empty() => {
                    self.unresolved_originals += 1;
                    trace_line(&format!("workshop: standalone original unavailable, leaving runtime texture untouched: {path}"));
                }
                None => {
                    trace_line(&format!("workshop: reload slot unavailable: {path}"));
                    return Err(if width == 0 {
                        "原版贴图读取失败，已保留原有材质状态"
                    } else {
                        "有贴图未能在 PE 资源仓库加载，详情见日志"
                    });
                }
            }
            if frame.elapsed().as_millis() >= 3 {
                return Ok(false);
            }
        }
        for title in self.prepared.iter().filter(|texture| texture.native_title) {
            let ready = read_value::<Handle>(title.value_field, title.replacement)
                .and_then(|value| workshop_native_title_ready(value));
            match ready {
                Some(true) => {}
                Some(false)
                    if self
                        .title_wait
                        .get_or_insert_with(Instant::now)
                        .elapsed()
                        .as_secs()
                        < 3 =>
                {
                    return Ok(false);
                }
                _ => {
                    trace_line(&format!(
                        "workshop: native title backing texture unavailable: {ready:?}"
                    ));
                    return Err("原版标题纹理尚未就绪，已保留当前标题");
                }
            }
        }
        // Decode and prepare against the baseline before touching the current overlays.
        if !menu.workshop_logos.is_empty() {
            restore_workshop_textures(menu)?;
            menu.workshop_runtime_packs.clear();
        }
        // Sample each asset family once. These are cache/slot observations, not draw evidence.
        let mut sampled = std::collections::BTreeSet::new();
        for texture in &self.prepared {
            if texture.repository_asset.is_null() && sampled.insert(texture.field as usize) {
                let previous = read_value::<Handle>(texture.value_field, texture.original);
                let next = read_value::<Handle>(texture.value_field, texture.replacement);
                trace_line(&format!(
                    "workshop: slot sample field={:p} index={:?} old={previous:?} new={next:?}",
                    texture.field,
                    texture.array.map(|(_, index)| index)
                ));
            }
        }
        let mut textures = std::mem::take(&mut self.prepared);
        if let Some(index) = textures
            .iter()
            .position(|texture| !set_workshop_logo(texture, true))
        {
            self.prepared.extend(textures.drain(index + 1..));
            menu.workshop_logos = textures;
            let _ = restore_workshop_textures(menu);
            return Err("贴图写入失败，已尝试恢复");
        }
        publish_workshop_layout_textures(&textures);
        menu.workshop_logos = textures;
        menu.workshop_runtime_packs = std::mem::take(&mut self.packs);
        menu.workshop_disabled_startup = std::mem::take(&mut self.disabled);
        Ok(true)
    }

    unsafe fn release(&mut self) {
        if let Some(unroot) = super::patchlib_object_unroot {
            for texture in self.prepared.drain(..) {
                for root in texture._roots.into_iter().filter(|root| !root.is_null()) {
                    unroot(root);
                }
            }
        }
    }
}

fn workshop_result_label(menu: &Menu, entry: &str, category: usize, search: bool) -> String {
    let label = workshop_display_row(entry, category, &menu.workshop_pack_drafts[category]);
    if search && category != 0 {
        let kind = ["", "模组", "材质包", "", "汉化包", "字体包"][category];
        format!("{kind} · {label}")
    } else {
        label
    }
}

unsafe fn show_workshop_search(menu: &mut Menu, query: &str) {
    if query.is_empty() {
        return;
    }
    let query = query.to_lowercase();
    let mut results = Vec::new();
    let mut categories = Vec::new();
    for category in [1, 2, 4, 5] {
        for entry in workshop_entries(menu, category) {
            let Some((_, id)) = entry.split_once("  ") else {
                continue;
            };
            if workshop_entry_name(id, category)
                .to_lowercase()
                .contains(&query)
            {
                text_handle(menu, &workshop_result_label(menu, &entry, category, true));
                results.push(entry);
                categories.push(category);
            }
        }
    }
    if results.is_empty() {
        text_handle(menu, "没有找到匹配的内容");
        results.push("没有找到匹配的内容".to_owned());
        categories.push(0);
    }
    text_handle(menu, "搜索结果");
    text_handle(menu, "输入名称");
    text_handle(menu, "下一页");
    text_handle(menu, "上一页");
    menu.workshop_notice = None;
    menu.workshop_mods = Some(results);
    menu.workshop_search_categories = categories;
    menu.workshop_page = 0;
    menu.workshop_press = None;
    menu.workshop_pressed = true;
}

fn workshop_entries(menu: &Menu, category: usize) -> Vec<String> {
    if category == 1 {
        workshop_mod_entries(menu.workshop_restart_pending)
    } else {
        let mut entries = workshop_pack_entries(category);
        if category == 2 {
            for entry in &mut entries {
                if let Some((_, file)) = entry.split_once("  ") {
                    if menu.workshop_runtime_packs.contains(file) {
                        *entry = format!("本次已加载  {file}");
                    } else if menu.workshop_disabled_startup.contains(file) {
                        *entry = format!("本次已关闭  {file}");
                    } else if let Some(startup) =
                        WORKSHOP_STARTUP_TEXTURES.get().and_then(Option::as_ref)
                    {
                        let configured = entry.starts_with("配置已启用  ");
                        let runtime = startup.contains(file);
                        if runtime != configured && !entry.starts_with("状态未知  ") {
                            let state = if runtime {
                                "仍在使用"
                            } else {
                                "本次未加载"
                            };
                            *entry = format!("{state}  {file}");
                        }
                    }
                }
            }
        }
        entries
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
    if let Some(mut reload) = menu.workshop_reload.take() {
        if let Some(label) = cached_text(menu, "正在应用创意工坊更改") {
            text(label, panel.y + panel.h * 2 / 5, 0.95);
        }
        let w = panel.w * 2 / 5;
        let x = panel.x + (panel.w - w) / 2;
        let y = panel.y + panel.h * 3 / 5;
        let h = (panel.h / 45).max(4);
        (menu.draw_rect)(batch, menu.fill_tex, Rect { x, y, w, h }, ROW_BG);
        let (done, total) = reload.font.as_ref().map_or(
            (
                reload.prepared.len() + reload.unresolved_originals,
                reload.total,
            ),
            |font| (font.done, font.total),
        );
        let (done, total) = reload
            .mods
            .as_ref()
            .map_or((done, total), |(total, entries)| {
                (*total - entries.len(), *total)
            });
        let (offset, fill) = if total == 0 {
            let span = w / 4;
            let phase = (reload.started.elapsed().as_secs_f32() * 1.7).rem_euclid(2.0);
            (
                ((w - span) as f32 * (1.0 - (phase - 1.0).abs())) as i32,
                span,
            )
        } else {
            (0, w * done as i32 / total as i32)
        };
        (menu.draw_rect)(
            batch,
            menu.fill_tex,
            Rect {
                x: x + offset,
                y,
                w: fill,
                h,
            },
            ROW_TEXT,
        );
        match reload.advance(menu) {
            Ok(false) => menu.workshop_reload = Some(reload),
            Ok(true) => {
                for name in &reload.applied {
                    if let Some(enabled) = menu.workshop_pack_drafts[2].remove(name) {
                        menu.workshop_texture_unsaved.insert(name.clone(), enabled);
                    }
                }
                if let Err(error) =
                    persist_workshop_packs("texture", &menu.workshop_texture_unsaved)
                {
                    trace_line(&format!(
                        "workshop: texture configuration save failed: {error}"
                    ));
                    let message = "贴图已切换，启停状态保存失败，关闭工坊可重试";
                    text_handle(menu, message);
                    menu.workshop_notice = Some(message);
                    return;
                }
                menu.workshop_texture_unsaved.clear();
                if reload.unresolved_originals != 0 {
                    trace_line(&format!(
                        "workshop: saved texture selection with {} unresolved standalone originals",
                        reload.unresolved_originals
                    ));
                    let message = "停用已保存，部分贴图需重进游戏恢复";
                    text_handle(menu, message);
                    menu.workshop_notice = Some(message);
                    return;
                }
                if !menu.workshop_pack_drafts[1].is_empty() {
                    match WorkshopReload::start_mods(
                        menu.workshop_pack_drafts[1].clone(),
                        menu.workshop_restart_pending,
                    ) {
                        Ok(next) => menu.workshop_reload = Some(next),
                        Err(message) => {
                            text_handle(menu, message);
                            menu.workshop_notice = Some(message);
                        }
                    }
                    return;
                }
                if !menu.workshop_pack_drafts[4].is_empty() {
                    match WorkshopReload::start_language(menu.workshop_pack_drafts[4].clone()) {
                        Ok(next) => menu.workshop_reload = Some(next),
                        Err(message) => {
                            text_handle(menu, message);
                            text_handle(menu, "放弃更改");
                            menu.workshop_notice = Some(message);
                            menu.workshop_reload_failed = true;
                        }
                    }
                    return;
                }
                if !menu.workshop_pack_drafts[5].is_empty() {
                    match WorkshopReload::start_font(&menu.workshop_pack_drafts[5]) {
                        Ok(next) => menu.workshop_reload = Some(next),
                        Err(message) => {
                            text_handle(menu, message);
                            text_handle(menu, "放弃更改");
                            menu.workshop_notice = Some(message);
                            menu.workshop_reload_failed = true;
                        }
                    }
                    return;
                }
                if menu
                    .workshop_pack_drafts
                    .iter()
                    .any(|draft| !draft.is_empty())
                {
                    let message = "可热切换的材质已应用，其余改动仍待处理";
                    text_handle(menu, message);
                    text_handle(menu, "放弃更改");
                    menu.workshop_notice = Some(message);
                    menu.workshop_reload_failed = true;
                } else if menu.workshop_restart_pending {
                    #[cfg(target_os = "android")]
                    if in_main_menu()
                        && workshop_mod_directory()
                            .is_some_and(|dir| dir.join("workshop-auto-restart").is_file())
                    {
                        let result = android_workshop_restart(true);
                        trace_line(&format!("workshop: Android foreground restart={result:?}"));
                    }
                    let message = "模组改动已保存，请重新启动游戏";
                    text_handle(menu, message);
                    menu.workshop_notice = Some(message);
                } else {
                    menu.workshop_notice = None;
                    WORKSHOP_OPEN.store(false, Ordering::Relaxed);
                }
                emit("workshop_reload_complete", 0);
            }
            Err(message) => {
                reload.release();
                menu.workshop_reload_failed = true;
                text_handle(menu, "放弃更改");
                text_handle(menu, message);
                menu.workshop_notice = Some(message);
            }
        }
        return;
    }
    let footer = [position[0], position[1] - 38.0];
    let viewing_mods = menu.workshop_mods.is_some();
    let searching = !menu.workshop_search_categories.is_empty();
    let heading = if searching {
        cached_text(menu, "搜索结果").unwrap_or(layout.labels[0])
    } else {
        layout.labels[if viewing_mods {
            menu.workshop_category
        } else {
            0
        }]
    };
    text(
        heading,
        panel.y + panel.h / if viewing_mods { 10 } else { 16 },
        1.15,
    );
    if menu.ui.ime.is_some() {
        poll_ime(menu);
        return;
    }
    let input_height = (panel.h / 12).max(1);
    let input_y = panel.y + panel.h / 5;
    let input = Rect {
        x: panel.x + panel.w / 4,
        y: input_y - input_height / 2,
        w: panel.w / 2,
        h: input_height,
    };
    if searching {
        let pressed = menu.workshop_pressed && menu.workshop_press == Some(usize::MAX);
        (menu.draw_rect)(
            batch,
            menu.fill_tex,
            input,
            if pressed { EDGE_BG } else { ROW_BG },
        );
        if let Some(label) = cached_text(menu, "输入名称") {
            text(label, input_y, 0.9);
        }
    }
    let row_y = |index: usize| {
        panel.y
            + if searching {
                panel.h * (index as i32 + 3) / 10
            } else {
                panel.h * (index as i32 + 2) / 9
            }
    };
    if let Some(entries) = menu.workshop_mods.as_ref() {
        let first = menu.workshop_page * 5;
        let category = menu.workshop_category;
        let page_count = entries.len().div_ceil(5);
        let page_y = panel.y + panel.h * 4 / 5;
        let page_height = (panel.h / 13).max(1);
        let page_width = (panel.w / 4).max(1);
        let page_buttons = [
            (
                "上一页",
                usize::MAX - 1,
                panel.x + panel.w / 5,
                menu.workshop_page > 0,
            ),
            (
                "下一页",
                usize::MAX - 2,
                panel.x + panel.w * 4 / 5,
                menu.workshop_page + 1 < page_count,
            ),
        ];
        {
            let (x, y, pressed) = current_touch().unwrap_or((-1, -1, false));
            let line = panel.h / if searching { 10 } else { 9 };
            let hit = (0..5)
                .find(|&row| {
                    (Rect {
                        x: panel.x + 10,
                        y: row_y(row) - line / 2,
                        w: panel.w - 20,
                        h: line,
                    })
                    .contains(x, y)
                })
                .map(|row| first + row);
            let mut page_hit = None;
            for (label, key, center, enabled) in page_buttons.into_iter().filter(|_| page_count > 1)
            {
                let rect = Rect {
                    x: center - page_width / 2,
                    y: page_y - page_height / 2,
                    w: page_width,
                    h: page_height,
                };
                (menu.draw_rect)(
                    batch,
                    menu.fill_tex,
                    rect,
                    if enabled { ROW_BG } else { EDGE_BG },
                );
                if let Some(label) = cached_text(menu, label) {
                    draw_text(
                        batch,
                        label,
                        center as f32,
                        page_y as f32,
                        if enabled {
                            ROW_TEXT
                        } else {
                            Rgba { a: 120, ..ROW_TEXT }
                        },
                        0.78,
                        0.5,
                        0.5,
                        -1,
                    );
                }
                if enabled && rect.contains(x, y) {
                    page_hit = Some(key);
                }
            }
            let hit = if searching && input.contains(x, y) {
                Some(usize::MAX)
            } else {
                page_hit.or(hit)
            };
            let was_pressed = std::mem::replace(&mut menu.workshop_pressed, pressed);
            if pressed && !was_pressed {
                menu.workshop_press = hit;
            }
            if !pressed && was_pressed {
                let original = menu.workshop_press.take();
                if let Some(index) = original.filter(|index| x < 0 || hit == Some(*index)) {
                    if index == usize::MAX - 1 {
                        menu.workshop_page = menu.workshop_page.saturating_sub(1);
                        return;
                    }
                    if index == usize::MAX - 2 {
                        menu.workshop_page = (menu.workshop_page + 1).min(page_count - 1);
                        return;
                    }
                    if index == usize::MAX {
                        open_keyboard(menu, None, c"");
                        return;
                    }
                    let category = menu
                        .workshop_search_categories
                        .get(index)
                        .copied()
                        .unwrap_or(category);
                    if let Some((state, name)) =
                        entries.get(index).and_then(|entry| entry.split_once("  "))
                    {
                        let draft = &mut menu.workshop_pack_drafts[category];
                        if matches!(
                            state,
                            "已加载"
                                | "未加载"
                                | "重启后启用"
                                | "重启后停用"
                                | "已启用 · 重启生效"
                                | "未启用 · 重启生效"
                                | "配置已启用"
                                | "配置未启用"
                                | "当前选用"
                                | "未选用"
                                | "本次已加载"
                                | "本次已关闭"
                                | "仍在使用"
                                | "本次未加载"
                        ) {
                            let had_change = !draft.is_empty();
                            let removed = draft.remove(name).is_some();
                            if category == 5 {
                                draft.clear();
                            }
                            if !removed && !(category == 5 && state == "当前选用" && had_change)
                            {
                                draft.insert(
                                    name.to_owned(),
                                    matches!(
                                        state,
                                        "未加载"
                                            | "重启后停用"
                                            | "未启用 · 重启生效"
                                            | "配置未启用"
                                            | "未选用"
                                            | "本次已关闭"
                                            | "本次未加载"
                                    ),
                                );
                            }
                            let labels: Vec<_> = entries
                                .iter()
                                .enumerate()
                                .map(|(index, entry)| {
                                    let row_category = menu
                                        .workshop_search_categories
                                        .get(index)
                                        .copied()
                                        .unwrap_or(category);
                                    workshop_result_label(menu, entry, row_category, searching)
                                })
                                .collect();
                            for label in labels {
                                text_handle(menu, &label);
                            }
                            return;
                        }
                    }
                }
            }
            if let Some(label) = cached_text(
                menu,
                menu.workshop_notice
                    .unwrap_or("点击条目暂存更改，退出工坊时应用"),
            )
            .filter(|_| !searching && matches!(category, 2 | 4 | 5))
            {
                text(label, panel.y + panel.h / 5, 0.65);
            }
        }
        let labels: Vec<_> = entries
            .iter()
            .skip(first)
            .take(5)
            .enumerate()
            .map(|(row, entry)| {
                cached_text(
                    menu,
                    &workshop_result_label(
                        menu,
                        entry,
                        menu.workshop_search_categories
                            .get(first + row)
                            .copied()
                            .unwrap_or(category),
                        searching,
                    ),
                )
            })
            .collect();
        for (index, label) in labels.into_iter().enumerate() {
            if let Some(label) = label {
                text(label, row_y(index), 0.78);
            }
        }
    } else {
        if cached_text(menu, "搜索").is_none() {
            text_handle(menu, "搜索");
        }
        let search = cached_text(menu, "搜索");
        let search_y = footer[1] - 42.0 * 6.0;
        if search.is_some_and(|label| native_button(label, [footer[0], search_y])) {
            for label in ["搜索结果", "输入名称", "输入模组或资源包名称"] {
                text_handle(menu, label);
            }
            menu.workshop_mods = Some(vec!["输入模组或资源包名称".to_owned()]);
            menu.workshop_search_categories = vec![0];
            menu.workshop_notice = None;
            menu.workshop_page = 0;
            menu.workshop_press = None;
            menu.workshop_pressed = true;
            return;
        }
        for category in 1..=5 {
            let y = footer[1] - 42.0 * (6 - category) as f32;
            if native_button(layout.labels[category], [footer[0], y]) {
                if category == 2 {
                    scan_assets_once();
                    text_handle(menu, "点击条目暂存更改，退出工坊时应用");
                }
                menu.workshop_search_categories.clear();
                let entries = workshop_entries(menu, category);
                for entry in &entries {
                    let label =
                        workshop_display_row(entry, category, &menu.workshop_pack_drafts[category]);
                    text_handle(menu, &label);
                }
                text_handle(menu, "下一页");
                text_handle(menu, "上一页");
                menu.workshop_page = 0;
                menu.workshop_category = category;
                menu.workshop_press = None;
                menu.workshop_pressed = true;

                menu.workshop_mods = Some(entries);
                return;
            }
        }
    }
    if !viewing_mods || menu.workshop_category == 2 {
        if let Some(notice) = menu
            .workshop_notice
            .and_then(|notice| cached_text(menu, notice))
        {
            text(notice, panel.y + panel.h / 5, 0.65);
        }
    }
    if !viewing_mods && menu.workshop_reload_failed {
        if let Some(label) = cached_text(menu, "放弃更改") {
            if native_button(label, [footer[0] - 270.0, footer[1]]) {
                for draft in &mut menu.workshop_pack_drafts {
                    draft.clear();
                }
                menu.workshop_reload_failed = false;
                menu.workshop_notice = None;
                WORKSHOP_OPEN.store(false, Ordering::Relaxed);
                emit("workshop_closed", 0);
                return;
            }
        }
    }
    if viewing_mods {
        if native_button(layout.labels[6], footer) {
            menu.workshop_mods = None;
            menu.workshop_search_categories.clear();
            menu.workshop_press = None;
            menu.workshop_notice = None;
        }
        return;
    }
    if cached_text(menu, "关闭工坊").is_none() {
        text_handle(menu, "关闭工坊");
    }
    if cached_text(menu, "关闭工坊").is_some_and(|label| native_button(label, footer)) {
        if let Err(error) = persist_workshop_packs("texture", &menu.workshop_texture_unsaved) {
            trace_line(&format!(
                "workshop: texture configuration save retry failed: {error}"
            ));
            let message = "贴图已切换，启停状态保存失败，关闭工坊可重试";
            text_handle(menu, message);
            menu.workshop_notice = Some(message);
            return;
        }
        menu.workshop_texture_unsaved.clear();
        let draft = &menu.workshop_pack_drafts;
        if draft.iter().any(|changes| !changes.is_empty()) {
            let mut packs = menu.workshop_runtime_packs.clone();
            let mut disabled = menu.workshop_disabled_startup.clone();
            let mut applied = std::collections::BTreeSet::new();
            for (name, enabled) in &draft[2] {
                let startup = WORKSHOP_STARTUP_TEXTURES
                    .get()
                    .and_then(Option::as_ref)
                    .is_some_and(|startup| startup.contains(name));
                let changed = match (*enabled, startup) {
                    (true, true) => disabled.remove(name),
                    (true, false) => packs.insert(name.clone()),
                    (false, true) => disabled.insert(name.clone()),
                    (false, false) => packs.remove(name),
                };
                if changed {
                    applied.insert(name.clone());
                }
            }
            let reload = if applied.is_empty() {
                if !draft[2].is_empty() {
                    Err("材质包启停状态没有变化")
                } else {
                    if !draft[1].is_empty() {
                        WorkshopReload::start_mods(draft[1].clone(), menu.workshop_restart_pending)
                    } else if !draft[4].is_empty() {
                        WorkshopReload::start_language(draft[4].clone())
                    } else {
                        WorkshopReload::start_font(&draft[5])
                    }
                }
            } else {
                WorkshopReload::start(packs, disabled).map(|mut reload| {
                    reload.applied = applied;
                    reload
                })
            };
            match reload {
                Ok(reload) => {
                    text_handle(menu, "正在应用创意工坊更改");
                    menu.workshop_reload_failed = false;
                    menu.workshop_reload = Some(reload);
                }
                Err(message) => {
                    menu.workshop_reload_failed = true;
                    text_handle(menu, "放弃更改");
                    text_handle(menu, message);
                    menu.workshop_notice = Some(message);
                }
            }
            return;
        }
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
    match OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("probe.log"))
    {
        Ok(file) => {
            trace("probe: probe.log opened");
            *LOG.lock().unwrap() = Some(file);
        }
        Err(error) => {
            trace(&format!("probe: cannot open probe.log: {error}"));
        }
    }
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
    #[cfg(target_os = "android")]
    if let Some(dir) = workshop_mod_directory() {
        let pending = dir.join(RESTART_SPLASH_MARKER).is_file();
        SHOW_RESTART_SPLASH.store(pending, Ordering::Relaxed);
        if pending || dir.join("restart-probe").is_file() {
            try_hook(
                "restart_splash_probe",
                main,
                c"DrawSplash",
                1,
                on_noop,
                Some(on_restart_splash_draw),
            );
        }
    }
    WORKSHOP_STARTUP_TEXTURES.get_or_init(read_workshop_startup_textures);
    workshop_font::capture_startup_selection();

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
