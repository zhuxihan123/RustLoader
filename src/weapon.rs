use crate::{c_char, c_int, c_void, CStr, CString, ERROR, INVALID, OK};
use rustloader_sdk::{RawTool, StackWeapon};
use std::{
    collections::HashMap,
    ptr,
    sync::{Mutex, OnceLock},
};

type Handle = *mut c_void;
pub(super) type Prefix = extern "C" fn(Handle, *mut Handle, *const c_void, Handle) -> bool;
pub(super) type Postfix = extern "C" fn(Handle, *mut Handle, Handle, *const c_void);

macro_rules! slot {
    ($vis:vis $name:ident, $ty:ty) => {
        #[no_mangle]
        $vis static mut $name: Option<$ty> = None;
    };
}

slot!(
    pub(super) terraria_item_manager_register_item,
    unsafe extern "C" fn(*mut Item) -> bool
);
slot!(
    pub(super) terraria_item_manager_unregister_item,
    unsafe extern "C" fn(*mut Item) -> bool
);
slot!(
    pub(super) terraria_projectile_manager_register_projectile,
    unsafe extern "C" fn(*mut Projectile) -> bool
);
slot!(
    pub(super) terraria_projectile_manager_unregister_projectile,
    unsafe extern "C" fn(*mut Projectile) -> bool
);
slot!(
    terraria_language_manager_register_callback,
    unsafe extern "C" fn(extern "C" fn(c_int) -> *const c_char)
);
slot!(
    terraria_language_manager_unregister_callback,
    unsafe extern "C" fn(extern "C" fn(c_int) -> *const c_char) -> bool
);
slot!(pub(super) terraria_texture2d_get_width, unsafe extern "C" fn(Handle) -> c_int);
slot!(pub(super) terraria_texture2d_get_height, unsafe extern "C" fn(Handle) -> c_int);
slot!(
    pub(super) terraria_texture2d_create,
    unsafe extern "C" fn(c_int, c_int, c_int, *mut u8, usize) -> Handle
);
slot!(
    pub(super) terraria_texture2d_get_class,
    unsafe extern "C" fn() -> Handle
);
slot!(
    pub(super) terraria_asset_create,
    unsafe extern "C" fn(Handle, Handle) -> Handle
);
slot!(
    pub(super) patchlib_type_get_type,
    unsafe extern "C" fn(*const c_char, *const c_char) -> Handle
);
slot!(
    pub(super) patchlib_type_get_field,
    unsafe extern "C" fn(Handle, *const c_char) -> Handle
);
slot!(
    pub(super) patchlib_field_get_pointer,
    unsafe extern "C" fn(Handle, Handle) -> Handle
);
slot!(
    pub(super) patchlib_type_get_method_by_param_count,
    unsafe extern "C" fn(Handle, *const c_char, c_int) -> Handle
);
slot!(pub(super) patchlib_constructor_invoke, unsafe extern "C" fn(Handle, *mut Handle, *mut Handle) -> bool);
slot!(
    pub(super) patchlib_method_invoke_args,
    unsafe extern "C" fn(Handle, Handle, Handle, *mut Handle) -> bool
);
slot!(
    pub(super) patchlib_install_prepost_hook,
    unsafe extern "C" fn(Handle, Option<Prefix>, Option<Postfix>) -> i16
);
slot!(pub(super) patchlib_uninstall_hook, unsafe extern "C" fn(i16) -> bool);

#[repr(C)]
pub(super) struct Item {
    loader: *const c_char,
    owner: *const c_char,
    name: *const c_char,
    has_tooltip: bool,
    sacrifice: c_int,
    pub(super) id: c_int,
    anim_ticks: c_int,
    anim_frames: c_int,
    anim_registered: bool,
    early: Option<extern "C" fn(*mut Item)>,
    init_static: Option<extern "C" fn(*mut Item)>,
    defaults: Option<unsafe extern "C" fn(*mut Item, Handle)>,
    can_use: Option<extern "C" fn(*mut Item, Handle, Handle, bool) -> bool>,
    use_item: Option<unsafe extern "C" fn(*mut Item, Handle, Handle)>,
    texture: Option<unsafe extern "C" fn(*mut Item) -> Handle>,
}

impl Item {
    pub(super) fn with_metadata(mut self, tooltip: bool, research_count: c_int) -> Self {
        self.has_tooltip = tooltip;
        self.sacrifice = research_count;
        self
    }
    pub(super) fn summon_item(
        owner: &CStr,
        name: &CStr,
        defaults: unsafe extern "C" fn(*mut Item, Handle),
        use_item: unsafe extern "C" fn(*mut Item, Handle, Handle),
        texture: unsafe extern "C" fn(*mut Item) -> Handle,
    ) -> Self {
        Self {
            loader: LOADER.as_ptr(),
            owner: owner.as_ptr(),
            name: name.as_ptr(),
            has_tooltip: false,
            sacrifice: 1,
            id: -1,
            anim_ticks: 0,
            anim_frames: 0,
            anim_registered: false,
            early: None,
            init_static: None,
            defaults: Some(defaults),
            can_use: None,
            use_item: Some(use_item),
            texture: Some(texture),
        }
    }
}

#[repr(C)]
pub(super) struct Projectile {
    loader: *const c_char,
    owner: *const c_char,
    name: *const c_char,
    pub(super) id: c_int,
    reserved_1c: [u8; 4],
    no_ai: bool,
    vanilla_first: bool,
    frames: c_int,
    early: Option<extern "C" fn(*mut Projectile)>,
    init_static: Option<extern "C" fn(*mut Projectile)>,
    defaults: Option<unsafe extern "C" fn(*mut Projectile, Handle)>,
    ai: Option<extern "C" fn(*mut Projectile, Handle)>,
    texture: Option<unsafe extern "C" fn(*mut Projectile) -> Handle>,
    on_kill: Option<extern "C" fn(*mut Projectile, Handle)>,
    hit_npc: Option<unsafe extern "C" fn(*mut Projectile, Handle, Handle, c_int, c_int, bool)>,
    hit_player: Option<extern "C" fn(*mut Projectile, Handle, Handle, c_int, c_int, bool, bool)>,
    tile_collide: Option<extern "C" fn(*mut Projectile, Handle, f32, f32)>,
}

impl Projectile {
    pub(super) fn with_custom_ai(mut self, callback: extern "C" fn(*mut Self, Handle)) -> Self {
        self.no_ai = false;
        self.ai = Some(callback);
        self
    }
    pub(super) fn with_kill_callback(mut self, callback: extern "C" fn(*mut Self, Handle)) -> Self {
        self.on_kill = Some(callback);
        self
    }
    pub(super) fn with_tile_callback(
        mut self,
        callback: extern "C" fn(*mut Self, Handle, f32, f32),
    ) -> Self {
        self.tile_collide = Some(callback);
        self
    }
    pub(super) fn npc_attack(
        owner: &CStr,
        name: &CStr,
        defaults: unsafe extern "C" fn(*mut Self, Handle),
        texture: unsafe extern "C" fn(*mut Self) -> Handle,
        hit_npc: unsafe extern "C" fn(*mut Self, Handle, Handle, c_int, c_int, bool),
        hit_player: extern "C" fn(*mut Self, Handle, Handle, c_int, c_int, bool, bool),
    ) -> Self {
        Self {
            loader: LOADER.as_ptr(),
            owner: owner.as_ptr(),
            name: name.as_ptr(),
            id: -1,
            reserved_1c: [0; 4],
            no_ai: true,
            vanilla_first: false,
            frames: 1,
            early: None,
            init_static: None,
            defaults: Some(defaults),
            ai: None,
            texture: Some(texture),
            on_kill: None,
            hit_npc: Some(hit_npc),
            hit_player: Some(hit_player),
            tile_collide: None,
        }
    }
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::offset_of!(Projectile, no_ai) == 0x20);
    assert!(std::mem::offset_of!(Projectile, frames) == 0x24);
    assert!(std::mem::offset_of!(Projectile, defaults) == 0x38);
    assert!(std::mem::offset_of!(Projectile, texture) == 0x48);
    assert!(std::mem::offset_of!(Projectile, hit_npc) == 0x58);
    assert!(std::mem::offset_of!(Projectile, tile_collide) == 0x68);
    assert!(std::mem::size_of::<Projectile>() == 0x70);
};

#[repr(C)]
struct ItemEntry {
    raw: Item,
    shared: *const Weapon,
}
#[repr(C)]
struct ProjectileEntry {
    raw: Projectile,
    shared: *const Weapon,
}

struct Weapon {
    _names: [CString; 3],
    display: String,
    pixels: Vec<u8>,
    bolt: Vec<u8>,
    damage: c_int,
    threshold: c_int,
    tool: Option<(c_int, c_int)>,
    stacks: Mutex<HashMap<c_int, c_int>>,
    logs: CString,
    fields: Fields,
}

struct Fields {
    item: Vec<(&'static CStr, Handle)>,
    projectile: Vec<(&'static CStr, Handle)>,
    net_mode: Handle,
    spawn: Handle,
    source: Handle,
}

struct Registered {
    item: Box<ItemEntry>,
    projectile: Box<ProjectileEntry>,
    weapon: Box<Weapon>,
    item_registered: bool,
    projectile_registered: bool,
}

// Raw pointers refer to pinned allocations or TEFKernel handles. The game owns
// callback timing and registration/unregistration run on its lifecycle thread.
unsafe impl Send for Registered {}

struct State {
    entries: HashMap<Vec<u8>, Registered>,
    language: bool,
    cache: Vec<CString>,
    world_load_hook: Option<i16>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            entries: HashMap::new(),
            language: false,
            cache: Vec::new(),
            world_load_hook: None,
        })
    })
}

pub(super) const LOADER: &CStr = c"zhuxihan123.rustloader";

extern "C" fn reset_world_stacks(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    crate::npc::reset_world();
    let state = state().lock().unwrap();
    for entry in state.entries.values() {
        let mut stacks = entry.weapon.stacks.lock().unwrap();
        stacks.clear();
    }
    false
}

pub(super) unsafe fn ensure_world_load_hook() -> Result<(), &'static str> {
    if state().lock().unwrap().world_load_hook.is_some() {
        return Ok(());
    }
    let ty = patchlib_type_get_type.ok_or("missing patchlib_type_get_type")?;
    let method = patchlib_type_get_method_by_param_count
        .ok_or("missing patchlib_type_get_method_by_param_count")?;
    let install = patchlib_install_prepost_hook.ok_or("missing hook install API")?;
    patchlib_uninstall_hook.ok_or("missing hook uninstall API")?;
    let world_file = ty(c"Terraria.IO".as_ptr(), c"WorldFile".as_ptr());
    if world_file.is_null() {
        return Err("missing Terraria.IO.WorldFile");
    }
    let load_world = method(world_file, c"LoadWorld".as_ptr(), 1);
    if load_world.is_null() {
        return Err("missing Terraria.IO.WorldFile.LoadWorld(bool)");
    }
    let id = install(load_world, Some(reset_world_stacks), None);
    if id < 0 {
        return Err("could not install world-load hook");
    }
    state().lock().unwrap().world_load_hook = Some(id);
    Ok(())
}

unsafe fn resolve() -> Result<Fields, String> {
    let ty = patchlib_type_get_type.ok_or("missing patchlib_type_get_type")?;
    let field = patchlib_type_get_field.ok_or("missing patchlib_type_get_field")?;
    let method = patchlib_type_get_method_by_param_count
        .ok_or("missing patchlib_type_get_method_by_param_count")?;
    let class = |name: &CStr| {
        let handle = ty(c"Terraria".as_ptr(), name.as_ptr());
        if handle.is_null() {
            Err(format!("missing Terraria.{}", name.to_string_lossy()))
        } else {
            Ok(handle)
        }
    };
    let item = class(c"Item")?;
    let projectile = class(c"Projectile")?;
    let entity = class(c"Entity")?;
    let main = class(c"Main")?;
    let required_field = |class: Handle, owner: &str, name: &CStr| {
        let handle = field(class, name.as_ptr());
        if handle.is_null() {
            Err(format!(
                "missing field Terraria.{owner}.{}",
                name.to_string_lossy()
            ))
        } else {
            Ok(handle)
        }
    };
    let mut fields = Fields {
        item: Vec::new(),
        projectile: Vec::new(),
        net_mode: ptr::null_mut(),
        spawn: ptr::null_mut(),
        source: ptr::null_mut(),
    };
    for name in [
        c"damage",
        c"knockBack",
        c"useTime",
        c"useAnimation",
        c"useStyle",
        c"shoot",
        c"shootSpeed",
        c"noMelee",
        c"autoReuse",
        c"maxStack",
        c"pick",
        c"axe",
        c"hammer",
    ] {
        fields
            .item
            .push((name, required_field(item, "Item", name)?));
    }
    for name in [
        c"friendly",
        c"hostile",
        c"penetrate",
        c"timeLeft",
        c"tileCollide",
        c"aiStyle",
        c"owner",
    ] {
        fields
            .projectile
            .push((name, required_field(projectile, "Projectile", name)?));
    }
    for name in [c"width", c"height", c"position", c"velocity"] {
        fields
            .projectile
            .push((name, required_field(entity, "Entity", name)?));
    }
    fields.net_mode = required_field(main, "Main", c"netMode")?;
    fields.spawn = method(projectile, c"NewProjectile".as_ptr(), 13);
    if fields.spawn.is_null() {
        return Err("missing method Terraria.Projectile.NewProjectile (13 parameters)".into());
    }
    fields.source = method(projectile, c"GetProjectileSource_OnHit".as_ptr(), 2);
    if fields.source.is_null() {
        return Err(
            "missing method Terraria.Projectile.GetProjectileSource_OnHit (2 parameters)".into(),
        );
    }
    Ok(fields)
}

/// Invoke a static method with no arguments and copy its return value out.
/// Used for static auto-properties such as `Main.screenWidth`, which exist as
/// getters but have no field the loader can read directly.
#[allow(dead_code)]
pub(super) unsafe fn invoke_static<T: Default>(method: Handle, result: &mut T) -> Option<T> {
    patchlib_method_invoke_args?(
        method,
        ptr::null_mut(),
        ptr::from_mut(result).cast(),
        ptr::null_mut(),
    )
    .then(|| std::mem::take(result))
}

unsafe fn address(fields: &[(&CStr, Handle)], name: &CStr, object: Handle) -> Handle {
    let Some((_, field)) = fields.iter().find(|(key, _)| *key == name) else {
        return ptr::null_mut();
    };
    patchlib_field_get_pointer.unwrap()(*field, object)
}

unsafe fn set<T: Copy>(fields: &[(&CStr, Handle)], name: &CStr, object: Handle, value: T) {
    let pointer = address(fields, name, object).cast::<T>();
    if !pointer.is_null() {
        pointer.write_unaligned(value);
    }
}

unsafe fn get<T: Copy>(fields: &[(&CStr, Handle)], name: &CStr, object: Handle) -> Option<T> {
    let pointer = address(fields, name, object).cast::<T>();
    (!pointer.is_null()).then(|| pointer.read_unaligned())
}

unsafe extern "C" fn item_defaults(raw: *mut Item, instance: Handle) {
    let entry = &*raw.cast::<ItemEntry>();
    let weapon = &*entry.shared;
    let fields = &weapon.fields.item;
    for (name, value) in [
        (c"damage", weapon.damage),
        (c"useTime", 18),
        (c"useAnimation", 18),
        (c"maxStack", 1),
    ] {
        set(fields, name, instance, value);
    }
    if let Some((kind, power)) = weapon.tool {
        let (field, value) = match kind {
            0 => (c"pick", power),
            1 => (c"axe", power / 5),
            _ => (c"hammer", power),
        };
        set(fields, field, instance, value);
        set(fields, c"useStyle", instance, 1_u8);
        set(fields, c"autoReuse", instance, true);
        return;
    }
    set(fields, c"useStyle", instance, 5_u8);
    let projectile_id = weapon.projectile_id();
    if projectile_id > 0 {
        set(fields, c"shoot", instance, projectile_id);
    }
    set(fields, c"knockBack", instance, 1.5_f32);
    set(fields, c"shootSpeed", instance, 11.0_f32);
    set(fields, c"noMelee", instance, true);
    set(fields, c"autoReuse", instance, true);
}

unsafe extern "C" fn use_sound(raw: *mut Item, _: Handle, _: Handle) {
    crate::audio::play((*raw).owner, 2, -1.0, -1.0);
}

unsafe extern "C" fn projectile_defaults(raw: *mut Projectile, instance: Handle) {
    let fields = &(*(*raw.cast::<ProjectileEntry>()).shared).fields.projectile;
    for (name, value) in [
        (c"width", 12),
        (c"height", 12),
        (c"penetrate", 1),
        (c"timeLeft", 75),
        (c"aiStyle", 0),
    ] {
        set(fields, name, instance, value);
    }
    set(fields, c"friendly", instance, true);
    set(fields, c"hostile", instance, false);
    set(fields, c"tileCollide", instance, true);
}

impl Weapon {
    fn projectile_id(&self) -> c_int {
        state()
            .lock()
            .unwrap()
            .entries
            .get(self._names[0].to_bytes())
            .map_or(-1, |entry| entry.projectile.raw.id)
    }

    fn report(&self, message: &str) {
        unsafe { crate::write_log(self.logs.as_ptr(), 0, message.as_ptr(), message.len()) };
    }
}

pub(super) unsafe fn texture(size: c_int, pixels: &[u8]) -> Handle {
    texture_sheet(size, size, pixels)
}

pub(super) unsafe fn texture_sheet(width: c_int, height: c_int, pixels: &[u8]) -> Handle {
    let mut data = pixels.to_vec();
    let tex = terraria_texture2d_create.unwrap()(width, height, 4, data.as_mut_ptr(), data.len());
    if tex.is_null() {
        return tex;
    }
    let ty = terraria_texture2d_get_class.unwrap()();

    if ty.is_null() {
        ptr::null_mut()
    } else {
        terraria_asset_create.unwrap()(ty, tex)
    }
}

unsafe extern "C" fn item_texture(raw: *mut Item) -> Handle {
    let weapon = &*(*raw.cast::<ItemEntry>()).shared;
    texture(32, &weapon.pixels)
}

unsafe extern "C" fn projectile_texture(raw: *mut Projectile) -> Handle {
    let weapon = &*(*raw.cast::<ProjectileEntry>()).shared;
    texture(12, &weapon.bolt)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Vec2 {
    x: f32,
    y: f32,
}

unsafe extern "C" fn hit(
    raw: *mut Projectile,
    instance: Handle,
    npc: Handle,
    damage: c_int,
    _: c_int,
    _: bool,
) {
    let weapon = &*(*raw.cast::<ProjectileEntry>()).shared;
    let fields = &weapon.fields;
    let mode =
        patchlib_field_get_pointer.unwrap()(fields.net_mode, ptr::null_mut()).cast::<c_int>();
    if mode.is_null() || mode.read_unaligned() != 0 {
        return;
    }
    let Some(owner) = get::<c_int>(&fields.projectile, c"owner", instance) else {
        return;
    };
    if owner < 0 || damage <= 0 {
        return;
    }
    let count = {
        let mut stacks = weapon.stacks.lock().unwrap();
        let count = stacks.entry(owner).or_default();
        *count += 1;
        let value = *count;
        if value == weapon.threshold {
            *count = 0;
        }
        value
    };
    weapon.report(&format!("stack {count}/{}", weapon.threshold));
    if count != weapon.threshold {
        return;
    }
    let Some(position) = get::<Vec2>(&fields.projectile, c"position", instance) else {
        return;
    };
    let Some(velocity) = get::<Vec2>(&fields.projectile, c"velocity", instance) else {
        return;
    };
    let mut source: Handle = ptr::null_mut();
    let mut reason = 16_i64;
    let mut victim = npc;
    let mut source_args = [
        ptr::from_mut(&mut victim).cast(),
        ptr::from_mut(&mut reason).cast(),
    ];
    let invoke = patchlib_method_invoke_args.unwrap();
    if !invoke(
        fields.source,
        instance,
        ptr::from_mut(&mut source).cast(),
        source_args.as_mut_ptr(),
    ) || source.is_null()
    {
        weapon.report("tracking projectile source unavailable");
        return;
    }
    // Terraria's Chlorophyte Bullet provides the built-in homing behavior.
    let mut x = position.x - velocity.x * 2.0;
    let mut y = position.y - velocity.y * 2.0;
    let mut vx = velocity.x;
    let mut vy = velocity.y;
    let mut kind = 207_i32;
    let mut damage = damage.saturating_mul(2);
    let mut knockback = 1.5_f32;
    let mut owner = owner;
    let (mut ai0, mut ai1, mut ai2) = (0.0_f32, 0.0_f32, 0.0_f32);
    let mut modifier: Handle = ptr::null_mut();
    let mut args = [
        ptr::from_mut(&mut source).cast(),
        ptr::from_mut(&mut x).cast(),
        ptr::from_mut(&mut y).cast(),
        ptr::from_mut(&mut vx).cast(),
        ptr::from_mut(&mut vy).cast(),
        ptr::from_mut(&mut kind).cast(),
        ptr::from_mut(&mut damage).cast(),
        ptr::from_mut(&mut knockback).cast(),
        ptr::from_mut(&mut owner).cast(),
        ptr::from_mut(&mut ai0).cast(),
        ptr::from_mut(&mut ai1).cast(),
        ptr::from_mut(&mut ai2).cast(),
        ptr::from_mut(&mut modifier).cast(),
    ];
    let mut index = -1_i64;
    let result = invoke(
        fields.spawn,
        ptr::null_mut(),
        ptr::from_mut(&mut index).cast(),
        args.as_mut_ptr(),
    );
    if result && (0..1000).contains(&(index as i32)) {
        weapon.report("tracking projectile spawned");
    } else {
        weapon.report("tracking projectile spawn failed");
    }
}

extern "C" fn language(_: c_int) -> *const c_char {
    let mut state = state().lock().unwrap();
    let mut values = serde_json::Map::new();
    for entry in state.entries.values().filter(|entry| entry.item_registered) {
        let weapon = &entry.weapon;
        let key = format!(
            "item_name_{}_{}",
            LOADER.to_string_lossy(),
            weapon._names[0].to_string_lossy()
        );
        values.insert(
            key,
            serde_json::json!({ weapon._names[1].to_string_lossy().as_ref(): weapon.display }),
        );
    }
    crate::npc::localize(&mut values);
    crate::items::localize(&mut values);
    let result = CString::new(serde_json::Value::Object(values).to_string()).unwrap();
    if let Some(existing) = state.cache.iter().find(|s| s == &&result) {
        return existing.as_ptr();
    }
    state.cache.push(result);
    state.cache.last().unwrap().as_ptr()
}

pub(super) fn pixels(input: &[u8], size: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    for row in input.chunks_exact(size * 4).rev() {
        for p in row.as_chunks::<4>().0 {
            let alpha = u16::from(p[3]);
            output.extend([
                ((u16::from(p[0]) * alpha + 127) / 255) as u8,
                ((u16::from(p[1]) * alpha + 127) / 255) as u8,
                ((u16::from(p[2]) * alpha + 127) / 255) as u8,
                p[3],
            ]);
        }
    }
    output
}

pub(super) unsafe fn enable_language() -> Result<(), &'static str> {
    let register = terraria_language_manager_register_callback
        .ok_or("missing language callback registration")?;
    terraria_language_manager_unregister_callback.ok_or("missing language callback cleanup")?;
    let mut state = state().lock().unwrap();
    if !state.language {
        state.language = true;
        drop(state);
        register(language);
    }
    Ok(())
}

pub(super) unsafe extern "C" fn register(
    id: *const c_char,
    logs: *const c_char,
    spec: *const StackWeapon,
) -> c_int {
    let Some(spec) = spec.as_ref() else {
        return INVALID;
    };
    register_item(id, logs, spec, None)
}

pub(super) unsafe extern "C" fn register_tool(
    id: *const c_char,
    logs: *const c_char,
    tool: *const RawTool,
) -> c_int {
    let Some(tool) = tool.as_ref() else {
        return INVALID;
    };
    if !(0..=2).contains(&tool.kind)
        || !(1..=500).contains(&tool.power)
        || (tool.kind == 1 && tool.power % 5 != 0)
    {
        return INVALID;
    }
    let spec = StackWeapon {
        name: tool.name,
        display: tool.display,
        item_pixels: tool.pixels,
        bolt_pixels: ptr::null(),
        damage: 4,
        threshold: 1,
    };
    register_item(id, logs, &spec, Some((tool.kind, tool.power)))
}

unsafe fn register_item(
    id: *const c_char,
    logs: *const c_char,
    spec: &StackWeapon,
    tool: Option<(c_int, c_int)>,
) -> c_int {
    if !cfg!(target_os = "android")
        || id.is_null()
        || logs.is_null()
        || spec.name.is_null()
        || spec.display.is_null()
        || spec.item_pixels.is_null()
        || (tool.is_none() && spec.bolt_pixels.is_null())
        || spec.damage <= 0
        || !(1..=100).contains(&spec.threshold)
    {
        return INVALID;
    }

    let logs = CStr::from_ptr(logs);
    let error = |message: &str| {
        crate::write_log(logs.as_ptr(), 2, message.as_ptr(), message.len());
        ERROR
    };

    let (
        Some(add_item),
        Some(_),
        Some(add_projectile),
        Some(_),
        Some(add_language),
        Some(_),
        Some(_),
        Some(_),
        Some(_),
        Some(_),
        Some(_),
    ) = (
        terraria_item_manager_register_item,
        terraria_item_manager_unregister_item,
        terraria_projectile_manager_register_projectile,
        terraria_projectile_manager_unregister_projectile,
        terraria_language_manager_register_callback,
        terraria_language_manager_unregister_callback,
        terraria_texture2d_create,
        terraria_texture2d_get_class,
        terraria_asset_create,
        patchlib_field_get_pointer,
        patchlib_method_invoke_args,
    )
    else {
        return error("kernel lacks required item, projectile, texture or cleanup APIs");
    };
    let id = CStr::from_ptr(id);
    if state().lock().unwrap().entries.contains_key(id.to_bytes()) {
        return INVALID;
    }
    let fields = match resolve() {
        Ok(fields) => fields,
        Err(reason) => return error(&reason),
    };
    if !crate::recipes::enable() {
        return error("kernel lacks recipe registration or callback cleanup APIs");
    }
    if let Err(reason) = ensure_world_load_hook() {
        return error(reason);
    }
    let name = CStr::from_ptr(spec.name);
    let Ok(bolt_name) = CString::new(format!("{}Bolt", name.to_string_lossy())) else {
        return INVALID;
    };
    let weapon = Box::new(Weapon {
        _names: [id.to_owned(), name.to_owned(), bolt_name],
        display: CStr::from_ptr(spec.display).to_string_lossy().into_owned(),
        pixels: pixels(
            std::slice::from_raw_parts(spec.item_pixels, 32 * 32 * 4),
            32,
        ),
        bolt: if tool.is_none() {
            pixels(
                std::slice::from_raw_parts(spec.bolt_pixels, 12 * 12 * 4),
                12,
            )
        } else {
            Vec::new()
        },
        damage: spec.damage,
        threshold: spec.threshold,
        tool,
        stacks: Mutex::new(HashMap::new()),
        logs: logs.to_owned(),
        fields,
    });
    let owner = id.to_owned();
    let mut entry = Registered {
        item: Box::new(ItemEntry {
            raw: Item {
                loader: LOADER.as_ptr(),
                owner: weapon._names[0].as_ptr(),
                name: weapon._names[1].as_ptr(),
                has_tooltip: false,
                sacrifice: 1,
                id: -1,
                anim_ticks: 0,
                anim_frames: 0,
                anim_registered: false,
                early: None,
                init_static: None,
                defaults: Some(item_defaults),
                can_use: None,
                use_item: Some(use_sound),
                texture: Some(item_texture),
            },
            shared: &*weapon,
        }),
        projectile: Box::new(ProjectileEntry {
            raw: Projectile {
                loader: LOADER.as_ptr(),
                owner: weapon._names[0].as_ptr(),
                name: weapon._names[2].as_ptr(),
                id: -1,
                reserved_1c: [0; 4],
                no_ai: true,
                vanilla_first: false,
                frames: 1,
                early: None,
                init_static: None,
                defaults: Some(projectile_defaults),
                ai: None,
                texture: Some(projectile_texture),
                on_kill: None,
                hit_npc: Some(hit),
                hit_player: None,
                tile_collide: None,
            },
            shared: &*weapon,
        }),
        weapon,
        item_registered: false,
        projectile_registered: false,
    };
    entry.projectile_registered = tool.is_none() && add_projectile(&mut entry.projectile.raw);
    if tool.is_some() || entry.projectile_registered {
        entry.item_registered = add_item(&mut entry.item.raw);
    }
    let success = entry.item_registered;
    if entry.item_registered || entry.projectile_registered {
        state()
            .lock()
            .unwrap()
            .entries
            .insert(owner.to_bytes().to_vec(), entry);
    }
    if !success {
        return error("weapon or projectile registration failed");
    }
    let mut state = state().lock().unwrap();
    if !state.language {
        state.language = true;
        drop(state);
        add_language(language);
    }
    OK
}

pub(super) fn remove(id: &CStr) -> bool {
    let Some(mut entry) = state().lock().unwrap().entries.remove(id.to_bytes()) else {
        return true;
    };
    if entry.item_registered {
        entry.item_registered =
            !unsafe { terraria_item_manager_unregister_item.unwrap()(&mut entry.item.raw) };
    }
    if !entry.item_registered && entry.projectile_registered {
        entry.projectile_registered = !unsafe {
            terraria_projectile_manager_unregister_projectile.unwrap()(&mut entry.projectile.raw)
        };
    }
    if entry.item_registered || entry.projectile_registered {
        state()
            .lock()
            .unwrap()
            .entries
            .insert(id.to_bytes().to_vec(), entry);
        return false;
    }
    true
}

pub(super) fn recipe_results() -> Vec<c_int> {
    state()
        .lock()
        .unwrap()
        .entries
        .values()
        .filter(|entry| entry.item_registered && entry.item.raw.id > 0)
        .map(|entry| entry.item.raw.id)
        .collect()
}

pub(super) fn shutdown() -> c_int {
    let clean = state().lock().unwrap().entries.is_empty();
    if !clean {
        return ERROR;
    }
    let world_hook = state().lock().unwrap().world_load_hook;
    if let Some(id) = world_hook {
        if !unsafe { patchlib_uninstall_hook.unwrap()(id) } {
            return ERROR;
        }
        state().lock().unwrap().world_load_hook = None;
    }
    if state().lock().unwrap().language {
        if !unsafe { terraria_language_manager_unregister_callback.unwrap()(language) } {
            return ERROR;
        }
        let mut state = state().lock().unwrap();
        state.language = false;
        state.cache.clear();
    }
    OK
}
