use crate::{c_char, c_int, c_void, weapon, CStr, CString, ERROR, INVALID, OK};
use rustloader_sdk::{NpcMotion, NpcOptions, RawNpc};
#[path = "menu.rs"]
pub(super) mod menu;
#[path = "npc_action.rs"]
pub(super) mod npc_action;
#[path = "npc_attack.rs"]
pub(super) mod npc_attack;
#[path = "npc_chain.rs"]
pub(super) mod npc_chain;
#[path = "npc_laser.rs"]
pub(super) mod npc_laser;
#[path = "town_arrival.rs"]
pub(super) mod town_arrival;
#[path = "town_mood.rs"]
pub(super) mod town_mood;
#[path = "town_shop.rs"]
pub(super) mod town_shop;
#[path = "world_event.rs"]
pub(super) mod world_event;
use std::{
    cell::Cell,
    collections::HashMap,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        Mutex, OnceLock,
    },
};

type Handle = *mut c_void;
type NpcCallback = unsafe extern "C" fn(*mut Npc, Handle);

#[no_mangle]
static mut terraria_npc_manager_register_npc: Option<unsafe extern "C" fn(*mut Npc) -> bool> = None;
#[no_mangle]
static mut terraria_npc_manager_unregister_npc: Option<unsafe extern "C" fn(*mut Npc) -> bool> =
    None;
#[no_mangle]
static mut terraria_npc_manager_spawn: Option<unsafe extern "C" fn(c_int, f32, f32) -> c_int> =
    None;
#[no_mangle]
static mut terraria_npc_manager_drop_item: Option<
    unsafe extern "C" fn(c_int, f32, f32, c_int) -> c_int,
> = None;
#[no_mangle]
static mut patchlib_string_create: Option<unsafe extern "C" fn(*const c_char) -> Handle> = None;
#[no_mangle]
static mut patchlib_dictionary_set_value: Option<
    unsafe extern "C" fn(Handle, *mut c_void, *mut c_void) -> bool,
> = None;
#[no_mangle]
pub(super) static mut patchlib_array_length: Option<unsafe extern "C" fn(Handle) -> usize> = None;
#[no_mangle]
pub(super) static mut patchlib_array_create: Option<unsafe extern "C" fn(usize, Handle) -> Handle> = None;
#[no_mangle]
pub(super) static mut terraria_asset_get_generic_class: Option<unsafe extern "C" fn(Handle) -> Handle> = None;
#[no_mangle]
pub(super) static mut patchlib_array_set: Option<
    unsafe extern "C" fn(Handle, usize, Handle) -> bool,
> = None;
#[no_mangle]
pub(super) static mut patchlib_array_at: Option<
    unsafe extern "C" fn(Handle, usize, Handle) -> bool,
> = None;
#[no_mangle]
pub(super) static mut patchlib_type_get_inner_type: Option<
    unsafe extern "C" fn(Handle, *const c_char) -> Handle,
> = None;
#[no_mangle]
static mut patchlib_field_set_value: Option<unsafe extern "C" fn(Handle, Handle, Handle)> = None;
#[no_mangle]
static mut patchlib_field_get_value: Option<unsafe extern "C" fn(Handle, Handle, Handle)> = None;
#[no_mangle]
pub(super) static mut patchlib_object_root: Option<unsafe extern "C" fn(Handle) -> Handle> = None;
#[no_mangle]
pub(super) static mut patchlib_object_unroot: Option<unsafe extern "C" fn(Handle)> = None;

#[repr(C)]
struct Npc {
    loader: *const c_char,
    owner: *const c_char,
    name: *const c_char,
    id: c_int,
    frames: c_int,
    ai_after_vanilla: bool,
    early: Option<extern "C" fn(*mut Npc)>,
    init_static: Option<extern "C" fn(*mut Npc)>,
    defaults: Option<unsafe extern "C" fn(*mut Npc, Handle)>,
    ai: Option<NpcCallback>,
    texture: Option<unsafe extern "C" fn(*mut Npc) -> Handle>,
    boss_head: Option<unsafe extern "C" fn(*mut Npc) -> Handle>,
    death: Option<unsafe extern "C" fn(*mut Npc, Handle)>,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::offset_of!(Npc, ai_after_vanilla) == 0x20);
    assert!(std::mem::offset_of!(Npc, defaults) == 0x38);
    assert!(std::mem::offset_of!(Npc, texture) == 0x48);
    assert!(std::mem::offset_of!(Npc, death) == 0x58);
    assert!(std::mem::size_of::<Npc>() == 0x60);
};

#[repr(C)]
struct NpcEntry {
    raw: Npc,
    data: *const Data,
}

#[repr(C)]
struct ItemEntry {
    raw: weapon::Item,
    data: *const Data,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Vec2 {
    x: f32,
    y: f32,
}

struct Data {
    owner: CString,
    name: CString,
    summon_name: CString,
    display: String,
    logs: CString,
    pixels: Vec<u8>,
    npc_fields: [(Handle, c_int); 7],
    item_fields: [(Handle, c_int); 3],
    consumable: Handle,
    use_style: Handle,
    stack: Handle,
    item_type: Handle,
    prefix: Handle,
    rare: Handle,
    scale: Handle,
    pos: Handle,
    net_mode: Handle,
    player_time: Handle,
    player_time_max: Handle,
    player_anim: Handle,
    options: NpcOptions,
    flags: Vec<(Handle, bool)>,
    health: Handle,
    health_max: Handle,
    velocity: Handle,
    npc_type: Handle,
    housing_category: Handle,
    bestiary_credit: CString,
    bestiary_dictionary: Handle,
    town_search: Handle,
    town_names: Handle,
    head_assets: Handle,
    head_order: Handle,
    head_asset_type: Handle,
    head_order_type: Handle,
    head_asset: Mutex<(c_int, usize)>,
    head_index: AtomicI32,
    portrait_pending: AtomicBool,
    highlight_observed: AtomicBool,
    arrival: AtomicI32,
    shop: Mutex<Vec<rustloader_sdk::ShopOffer>>,
    preferences: Mutex<Vec<town_mood::Preference>>,
    attack: Mutex<Option<Box<npc_attack::Attack>>>,
    dash: Mutex<Option<npc_attack::Dash>>,
    action: Mutex<Option<npc_action::Action>>,
    chain: OnceLock<npc_chain::Config>,
    parts: OnceLock<Vec<npc_chain::Part>>,
    health_bar: OnceLock<bool>,
    laser: Mutex<Option<npc_laser::Laser>>,
    dialogue: Mutex<(Vec<CString>, usize)>,
    natural_spawned: AtomicBool,
    ai_observed: AtomicBool,
    defaults_observed: AtomicBool,
}

struct Registered {
    npc: Box<NpcEntry>,
    item: Box<ItemEntry>,
    data: Box<Data>,
    npc_registered: bool,
    item_registered: bool,
}

// The kernel owns registration and callbacks on its game lifecycle threads.
// The referenced data stays allocated for the complete registration lifetime.
unsafe impl Send for Registered {}

type Entries = HashMap<Vec<u8>, Registered>;

fn entries() -> &'static Mutex<Entries> {
    static ENTRIES: OnceLock<Mutex<Entries>> = OnceLock::new();
    ENTRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

struct NaturalHook {
    id: i16,
    // Android patchlib method handles are engine-owned pointers.
    get_local_player: usize,
}

static NATURAL_HOOK: Mutex<Option<NaturalHook>> = Mutex::new(None);
static TOWN_CHAT_HOOK: Mutex<Option<i16>> = Mutex::new(None);
static HOUSING_HOOKS: Mutex<[Option<i16>; 36]> = Mutex::new([None; 36]);
static PORTRAIT_ARRAYS: Mutex<()> = Mutex::new(());

thread_local! {
    static HOUSING_DEPTH: Cell<usize> = const { Cell::new(0) };
    static DRAWING_HOUSE_BANNERS: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn begin_housing_draw(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    HOUSING_DEPTH.with(|depth| depth.set(depth.get() + 1));
    false
}

extern "C" fn end_housing_draw(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    HOUSING_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
}

extern "C" fn begin_house_banners(
    object: Handle,
    args: *mut Handle,
    signature: *const c_void,
    result: Handle,
) -> bool {
    DRAWING_HOUSE_BANNERS.set(true);
    begin_housing_draw(object, args, signature, result)
}

extern "C" fn end_house_banners(
    object: Handle,
    args: *mut Handle,
    result: Handle,
    signature: *const c_void,
) {
    DRAWING_HOUSE_BANNERS.set(false);
    finish_housing_refresh(object, args, result, signature);
}

extern "C" fn finish_housing_refresh(
    object: Handle,
    args: *mut Handle,
    result: Handle,
    signature: *const c_void,
) {
    end_housing_draw(object, args, result, signature);
    for entry in entries().lock().unwrap().values() {
        let data = &entry.data;
        if entry.npc_registered && data.portrait_pending.swap(false, Ordering::AcqRel) {
            if let Err(message) = unsafe { prepare_town_portrait(data) } {
                data.log(2, message);
            }
        }
    }
}
fn town_entry(entry: &Registered, object: Handle) -> bool {
    entry.npc_registered
        && entry.npc.raw.id > 0
        && entry.data.options.town
        && unsafe { read::<c_int>(entry.data.npc_type, object) } == Some(entry.npc.raw.id)
}

extern "C" fn town_chat(object: Handle, _: *mut Handle, _: *const c_void, result: Handle) -> bool {
    if object.is_null() || result.is_null() {
        return false;
    }
    let (logs, line) = {
        let registry = entries().lock().unwrap();
        let Some(entry) = registry.values().find(|entry| town_entry(entry, object)) else {
            return false;
        };
        let mut dialogue = entry.data.dialogue.lock().unwrap();
        let line = dialogue.0.get(dialogue.1).cloned();
        if !dialogue.0.is_empty() {
            dialogue.1 = (dialogue.1 + 1) % dialogue.0.len();
        }
        (entry.data.logs.clone(), line)
    };
    let text = line
        .as_deref()
        .unwrap_or(c"Hello, traveler! I am the RustLoader town NPC.");
    let reply = unsafe { patchlib_string_create.unwrap()(text.as_ptr()) };
    if reply.is_null() {
        return false;
    }
    unsafe { result.cast::<Handle>().write_unaligned(reply) };
    let message = b"Town NPC dialogue opened";
    unsafe { crate::write_log(logs.as_ptr(), 0, message.as_ptr(), message.len()) };
    true
}

pub(super) unsafe extern "C" fn set_town_dialogue(
    owner: *const c_char,
    lines: *const *const c_char,
    count: usize,
) -> c_int {
    if owner.is_null() || lines.is_null() || !(1..=64).contains(&count) {
        return INVALID;
    }
    let mut dialogue = Vec::with_capacity(count);
    for &line in std::slice::from_raw_parts(lines, count) {
        if line.is_null() {
            return INVALID;
        }
        let line = CStr::from_ptr(line);
        if line.to_bytes().is_empty() || line.to_str().is_err() {
            return INVALID;
        }
        dialogue.push(line.to_owned());
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(CStr::from_ptr(owner).to_bytes())
        .filter(|entry| entry.npc_registered && entry.data.options.town)
    else {
        return INVALID;
    };
    *entry.data.dialogue.lock().unwrap() = (dialogue, 0);
    OK
}
fn housing_arg(args: *mut Handle, result: Handle) -> Option<Handle> {
    if args.is_null() || result.is_null() || !HOUSING_DEPTH.with(|depth| depth.get() > 0) {
        return None;
    }
    let slot = unsafe { args.read() };
    (!slot.is_null()).then_some(slot)
}

extern "C" fn town_head(_: Handle, args: *mut Handle, _: *const c_void, result: Handle) -> bool {
    let Some(slot) = housing_arg(args, result) else {
        return false;
    };
    let id = unsafe { slot.cast::<c_int>().read_unaligned() };
    let registry = entries().lock().unwrap();
    let Some(entry) = registry.values().find(|entry| {
        entry.npc_registered
            && entry.npc.raw.id > 0
            && entry.npc.raw.id == id
            && entry.data.options.town
    }) else {
        return false;
    };
    let Some(index) = housing_portrait_index(&entry.data) else {
        return false;
    };
    unsafe { result.cast::<c_int>().write_unaligned(index) };
    true
}

extern "C" fn town_head_for_npc(
    _: Handle,
    args: *mut Handle,
    _: *const c_void,
    result: Handle,
) -> bool {
    let Some(slot) = housing_arg(args, result) else {
        return false;
    };
    let npc = unsafe { slot.cast::<Handle>().read_unaligned() };
    if npc.is_null() {
        return false;
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry.values().find(|entry| town_entry(entry, npc)) else {
        return false;
    };
    let Some(index) = housing_portrait_index(&entry.data) else {
        return false;
    };
    unsafe { result.cast::<c_int>().write_unaligned(index) };
    true
}

fn housing_portrait_index(data: &Data) -> Option<c_int> {
    let index = data.head_index.load(Ordering::Acquire);
    if unsafe { town_portrait_exists(data, index) } {
        return Some(index);
    }
    data.portrait_pending.store(true, Ordering::Release);
    // The banner renderer dereferences its portrait unconditionally.
    DRAWING_HOUSE_BANNERS.get().then_some(1) // Vanilla Guide portrait.
}

unsafe fn install_town_hooks(
    npc: Handle,
    housing_menu: Handle,
    main: Handle,
    profiles: Handle,
    quick_action: Handle,
    virtual_input: Handle,
    map: Handle,
) -> Result<(), &'static str> {
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing method lookup API")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing hook API")?;
    weapon::patchlib_uninstall_hook.ok_or("missing hook cleanup API")?;
    patchlib_string_create.ok_or("missing managed string API")?;

    type Hook = (
        Handle,
        &'static CStr,
        c_int,
        weapon::Prefix,
        Option<weapon::Postfix>,
    );
    let hooks: [Hook; 10] = [
        (
            housing_menu,
            c"Draw",
            0,
            begin_housing_draw,
            Some(end_housing_draw),
        ),
        (
            housing_menu,
            c"RefreshNPCEntries",
            0,
            begin_housing_draw,
            Some(finish_housing_refresh),
        ),
        (
            main,
            c"DrawInterface_38_MouseCarriedObject",
            0,
            begin_housing_draw,
            Some(end_housing_draw),
        ),
        (
            quick_action,
            c"CanInteract",
            6,
            begin_housing_draw,
            Some(end_housing_draw),
        ),
        (
            quick_action,
            c"Draw",
            6,
            begin_housing_draw,
            Some(end_housing_draw),
        ),
        (
            virtual_input,
            c"DrawAxisControl",
            2,
            begin_housing_draw,
            Some(end_housing_draw),
        ),
        (
            map,
            c"DrawMap",
            0,
            begin_housing_draw,
            Some(end_housing_draw),
        ),
        (
            main,
            c"DrawNPCHousesInWorld",
            0,
            begin_house_banners,
            Some(end_house_banners),
        ),
        (npc, c"TypeToDefaultHeadIndex", 1, town_head, None),
        (profiles, c"GetHeadIndexSafe", 1, town_head_for_npc, None),
    ];
    for (index, (class, name, count, prefix, postfix)) in hooks.into_iter().enumerate() {
        if HOUSING_HOOKS.lock().unwrap()[index].is_some() {
            continue;
        }
        let target = method(class, name.as_ptr(), count);
        if target.is_null() {
            return Err("missing housing or carried portrait method");
        }
        let id = install(target, Some(prefix), postfix);
        if id < 0 {
            return Err("could not install housing portrait callback");
        }
        HOUSING_HOOKS.lock().unwrap()[index] = Some(id);
    }
    Ok(())
}

#[no_mangle]
static mut patchlib_type_get_method_by_param_names: Option<
    unsafe extern "C" fn(Handle, *const c_char, c_int, *const *const c_char) -> Handle,
> = None;

extern "C" fn town_room_compatibility(
    _: Handle,
    args: *mut Handle,
    _: *const c_void,
    result: Handle,
) -> bool {
    if args.is_null() || result.is_null() {
        return false;
    }
    let (incoming, existing) = unsafe { (args.read(), args.add(1).read()) };
    if incoming.is_null() || existing.is_null() {
        return false;
    }
    let incoming = unsafe { incoming.cast::<c_int>().read_unaligned() };
    let existing = unsafe { existing.cast::<Handle>().read_unaligned() };
    if existing.is_null() {
        return false;
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry.values().find(|entry| {
        entry.npc_registered && entry.data.options.town && entry.npc.raw.id == incoming
    }) else {
        return false;
    };
    let Some(category) = (unsafe { read::<c_int>(entry.data.housing_category, existing) }) else {
        return false;
    };
    unsafe { result.cast::<bool>().write_unaligned(category != 0) };
    true
}

unsafe fn install_town_room_rules(manager: Handle) -> Result<(), &'static str> {
    if HOUSING_HOOKS.lock().unwrap()[10].is_some() {
        return Ok(());
    }
    let lookup =
        patchlib_type_get_method_by_param_names.ok_or("missing named method lookup API")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing hook API")?;
    let names = [c"npc1ByType".as_ptr(), c"npc2".as_ptr()];
    let target = lookup(
        manager,
        c"CanNPCsLiveWithEachOther".as_ptr(),
        2,
        names.as_ptr(),
    );
    if target.is_null() {
        return Err("missing town-room resident compatibility method");
    }
    let hook = install(target, Some(town_room_compatibility), None);
    if hook < 0 {
        return Err("could not install town-room resident compatibility callback");
    }
    HOUSING_HOOKS.lock().unwrap()[10] = Some(hook);
    Ok(())
}
struct TownTargeting {
    npcs: usize,
    mouse_world: usize,
    local_player: usize,
    player_inventory: usize,
    position: usize,
    active: usize,
    width: usize,
    height: usize,
}

static TOWN_TARGETING: OnceLock<TownTargeting> = OnceLock::new();

unsafe fn call_static<T: Default>(method: usize) -> Option<T> {
    let mut result = T::default();
    weapon::patchlib_method_invoke_args?(
        method as Handle,
        ptr::null_mut(),
        ptr::from_mut(&mut result).cast(),
        ptr::null_mut(),
    )
    .then_some(result)
}

extern "C" fn select_custom_town_npc(_: Handle, _: *mut Handle, result: Handle, _: *const c_void) {
    if result.is_null() || !unsafe { result.cast::<Handle>().read_unaligned() }.is_null() {
        return;
    }
    if let Some((npc, _)) = unsafe { custom_town_npc_under_pointer() } {
        unsafe { result.cast::<Handle>().write_unaligned(npc) };
    }
}

unsafe fn custom_town_npc_under_pointer() -> Option<(Handle, c_int)> {
    let fields = TOWN_TARGETING.get()?;
    if call_static::<bool>(fields.player_inventory)? {
        return None;
    }
    let array = read::<Handle>(fields.npcs as Handle, ptr::null_mut())?;
    if array.is_null() {
        return None;
    }
    let player: Handle = call_static(fields.local_player)?;
    if player.is_null() {
        return None;
    }
    let player = read::<Vec2>(fields.position as Handle, player)?;
    let aim: Vec2 = call_static(fields.mouse_world)?;
    if (aim.x - player.x).abs() > 96.0 || (aim.y - player.y).abs() > 80.0 {
        return None;
    }

    let length = patchlib_array_length?(array).min(200);
    let at = patchlib_array_at?;
    let registry = entries().lock().unwrap();
    (0..length).find_map(|index| {
        let mut npc: Handle = ptr::null_mut();
        if !at(array, index, ptr::from_mut(&mut npc).cast())
            || npc.is_null()
            || read::<bool>(fields.active as Handle, npc) != Some(true)
            || !registry.values().any(|entry| town_entry(entry, npc))
        {
            return None;
        }
        let pos = read::<Vec2>(fields.position as Handle, npc)?;
        let width = read::<c_int>(fields.width as Handle, npc)? as f32;
        let height = read::<c_int>(fields.height as Handle, npc)? as f32;
        let x = aim.x - pos.x;
        let y = aim.y - pos.y;
        (x >= 0.0 && x < width && y >= 0.0 && y < height).then_some((npc, index as c_int))
    })
}

#[no_mangle]
pub(super) static mut patchlib_method_get_pointer: Option<unsafe extern "C" fn(Handle) -> Handle> =
    None;

#[repr(C)]
struct LightRegion {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

type GetLightMap = unsafe extern "C" fn(*mut LightRegion, Handle) -> Handle;
type DrawLitNpc =
    unsafe extern "C" fn(Handle, Handle, Handle, bool, Vec2, Handle, *mut LightRegion, Handle);

struct TownHighlight {
    light_map: GetLightMap,
    draw: DrawLitNpc,
    pixel_shader: usize,
    technique: usize,
    passes: usize,
    pass_at: usize,
    effect_field: usize,
}

static TOWN_HIGHLIGHT: OnceLock<TownHighlight> = OnceLock::new();

unsafe fn call_object(method: usize, object: Handle, args: *mut Handle) -> Option<Handle> {
    let mut value: Handle = ptr::null_mut();
    (weapon::patchlib_method_invoke_args?(
        method as Handle,
        object,
        ptr::from_mut(&mut value).cast(),
        args,
    ) && !value.is_null())
    .then_some(value)
}

extern "C" fn begin_town_highlight(
    main: Handle,
    args: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    unsafe { draw_highlighted_town_npc(main, args) }.is_some()
}

unsafe fn draw_highlighted_town_npc(main: Handle, args: *mut Handle) -> Option<()> {
    let highlight = TOWN_HIGHLIGHT.get()?;
    if main.is_null() || args.is_null() {
        return None;
    }
    let [batch, npc, layer, screen] = args.cast::<[Handle; 4]>().read_unaligned();
    if [batch, npc, layer, screen].contains(&ptr::null_mut()) {
        return None;
    }
    let batch = batch.cast::<Handle>().read_unaligned();
    let npc = npc.cast::<Handle>().read_unaligned();
    if batch.is_null() || npc.is_null() {
        return None;
    }
    if !entries()
        .lock()
        .unwrap()
        .values()
        .any(|entry| town_entry(entry, npc))
    {
        return None;
    }
    if custom_town_npc_under_pointer()?.0 != npc {
        return None;
    }
    let previous = read::<Handle>(highlight.effect_field as Handle, batch)?;
    if !previous.is_null() {
        return None;
    }

    let mut region = LightRegion {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };
    let light_map = (highlight.light_map)(&mut region, ptr::null_mut());
    if light_map.is_null() {
        return None;
    }
    let shader = call_object(highlight.pixel_shader, ptr::null_mut(), ptr::null_mut())?;
    let technique = call_object(highlight.technique, shader, ptr::null_mut())?;
    let passes = call_object(highlight.passes, technique, ptr::null_mut())?;
    // Terraria PE 1.4.6 DrawNPCs uses pass 65 for its smart-interaction highlight.
    let mut index = 65_i32;
    let mut pass_args = [ptr::from_mut(&mut index).cast()];
    let pass = call_object(highlight.pass_at, passes, pass_args.as_mut_ptr())?;
    let effect = address::<Handle>(highlight.effect_field as Handle, batch);
    if effect.is_null() {
        return None;
    }
    effect.write_unaligned(pass);
    (highlight.draw)(
        main,
        batch,
        npc,
        layer.cast::<bool>().read_unaligned(),
        screen.cast::<Vec2>().read_unaligned(),
        light_map,
        &mut region,
        ptr::null_mut(),
    );
    effect.write_unaligned(previous);

    let registry = entries().lock().unwrap();
    if let Some(entry) = registry.values().find(|entry| town_entry(entry, npc)) {
        if !entry.data.highlight_observed.swap(true, Ordering::Relaxed) {
            entry.data.log(
                0,
                "Town NPC highlight: drew with vanilla light map and shader",
            );
        }
    }
    Some(())
}
unsafe fn install_town_targeting(
    main: Handle,
    entity: Handle,
    npc: Handle,
    quick_action: Handle,
) -> Result<(), &'static str> {
    if HOUSING_HOOKS.lock().unwrap()[11..13]
        .iter()
        .all(Option::is_some)
    {
        return Ok(());
    }
    let field = weapon::patchlib_type_get_field.ok_or("missing field lookup API")?;
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing method lookup API")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing hook API")?;
    let fields = TownTargeting {
        npcs: field(main, c"npc".as_ptr()) as usize,
        mouse_world: method(main, c"get_MouseWorld".as_ptr(), 0) as usize,
        local_player: method(main, c"get_LocalPlayer".as_ptr(), 0) as usize,
        player_inventory: method(main, c"get_playerInventory".as_ptr(), 0) as usize,
        position: field(entity, c"position".as_ptr()) as usize,
        active: field(npc, c"active".as_ptr()) as usize,
        width: field(entity, c"width".as_ptr()) as usize,
        height: field(entity, c"height".as_ptr()) as usize,
    };
    let target = method(quick_action, c"GetMouseNPC".as_ptr(), 1);
    if target.is_null()
        || [
            fields.npcs,
            fields.mouse_world,
            fields.local_player,
            fields.player_inventory,
            fields.position,
            fields.active,
            fields.width,
            fields.height,
        ]
        .contains(&0)
    {
        return Err("missing mobile town NPC targeting fields or methods");
    }
    let _ = TOWN_TARGETING.set(fields);
    if HOUSING_HOOKS.lock().unwrap()[11].is_none() {
        let hook = install(target, None, Some(select_custom_town_npc));
        if hook < 0 {
            return Err("could not install mobile NPC targeting");
        }
        HOUSING_HOOKS.lock().unwrap()[11] = Some(hook);
    }
    let class = weapon::patchlib_type_get_type.ok_or("missing type lookup API")?;
    let named = patchlib_type_get_method_by_param_names.ok_or("missing named method lookup API")?;
    let graphics = |name: &CStr| class(c"Microsoft.Xna.Framework.Graphics".as_ptr(), name.as_ptr());
    let batch = graphics(c"SpriteBatch");
    let effect = graphics(c"Effect");
    let technique = graphics(c"EffectTechnique");
    let passes = graphics(c"EffectPassCollection");
    let lighting = class(c"Terraria".as_ptr(), c"Lighting".as_ptr());
    if [batch, effect, technique, passes, lighting].contains(&ptr::null_mut()) {
        return Err("missing vanilla NPC highlight graphics classes");
    }
    let draw = method(main, c"DrawNPCDirect".as_ptr(), 4);
    let lit = method(main, c"DrawNPCDirect".as_ptr(), 6);
    let light_map = method(lighting, c"GetLightMap".as_ptr(), 1);
    let pointer = patchlib_method_get_pointer.ok_or("missing native method pointer API")?;
    if [draw, lit, light_map].contains(&ptr::null_mut()) {
        return Err("missing original lit NPC drawing methods");
    }
    let lit = pointer(lit);
    let light_map = pointer(light_map);
    if lit.is_null() || light_map.is_null() {
        return Err("missing native lit NPC drawing entry points");
    }
    let index = [c"index".as_ptr()];
    let highlight = TownHighlight {
        light_map: std::mem::transmute::<Handle, GetLightMap>(light_map),
        draw: std::mem::transmute::<Handle, DrawLitNpc>(lit),
        pixel_shader: method(main, c"get_pixelShader".as_ptr(), 0) as usize,
        technique: method(effect, c"get_CurrentTechnique".as_ptr(), 0) as usize,
        passes: method(technique, c"get_Passes".as_ptr(), 0) as usize,
        pass_at: named(passes, c"get_Item".as_ptr(), 1, index.as_ptr()) as usize,
        effect_field: field(batch, c"OverloadedEffectPass".as_ptr()) as usize,
    };
    if [
        highlight.pixel_shader,
        highlight.technique,
        highlight.passes,
        highlight.pass_at,
        highlight.effect_field,
    ]
    .contains(&0)
    {
        return Err("missing vanilla NPC highlight shader methods");
    }
    let _ = TOWN_HIGHLIGHT.set(highlight);
    let hook = install(draw, Some(begin_town_highlight), None);
    if hook < 0 {
        return Err("could not install the direct NPC highlight callback");
    }
    HOUSING_HOOKS.lock().unwrap()[12] = Some(hook);
    Ok(())
}
unsafe fn install_town_chat(npc: Handle) -> Result<(), &'static str> {
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing method lookup API")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing hook API")?;
    weapon::patchlib_uninstall_hook.ok_or("missing hook cleanup API")?;
    patchlib_string_create.ok_or("missing managed string API")?;
    if TOWN_CHAT_HOOK.lock().unwrap().is_none() {
        let target = method(npc, c"GetChat".as_ptr(), 0);
        if target.is_null() {
            return Err("missing NPC.GetChat");
        }
        let id = install(target, Some(town_chat), None);
        if id < 0 {
            return Err("could not install town chat callback");
        }
        *TOWN_CHAT_HOOK.lock().unwrap() = Some(id);
    }
    Ok(())
}
pub(super) fn reset_world() {
    npc_chain::reset_world();
    crate::items::combat::reset();
    world_event::reset();
    town_shop::reset_receipts();
    for entry in entries().lock().unwrap().values() {
        entry.data.natural_spawned.store(false, Ordering::Relaxed);
        entry.data.ai_observed.store(false, Ordering::Relaxed);
        npc_attack::reset_world(&entry.data);
        npc_action::reset_world(&entry.data);
        npc_laser::reset_world(&entry.data);
    }
}

extern "C" fn natural_spawn(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    let Some(get_player) = NATURAL_HOOK
        .lock()
        .unwrap()
        .as_ref()
        .map(|hook| hook.get_local_player)
    else {
        return;
    };
    let candidates: Vec<_> = entries()
        .lock()
        .unwrap()
        .values()
        .filter(|entry| {
            entry.npc_registered
                && entry.npc.raw.id > 0
                && entry.data.options.spawn_once_per_world
                && !entry.data.natural_spawned.load(Ordering::Relaxed)
        })
        .map(|entry| {
            (
                entry.data.owner.clone(),
                entry.npc.raw.id,
                entry.data.net_mode,
                entry.data.pos,
                entry.data.logs.clone(),
            )
        })
        .collect();
    for (owner, id, mode, field, logs) in candidates {
        unsafe {
            if read::<c_int>(mode, ptr::null_mut()) != Some(0) {
                continue;
            }
            let mut player: Handle = ptr::null_mut();
            if !weapon::patchlib_method_invoke_args.unwrap()(
                get_player as Handle,
                ptr::null_mut(),
                ptr::from_mut(&mut player).cast(),
                ptr::null_mut(),
            ) || player.is_null()
            {
                continue;
            }
            let Some(pos) = read::<Vec2>(field, player) else {
                continue;
            };
            let claimed = entries()
                .lock()
                .unwrap()
                .get(owner.to_bytes())
                .is_some_and(|entry| !entry.data.natural_spawned.swap(true, Ordering::Relaxed));
            if !claimed {
                continue;
            }
            let slot = terraria_npc_manager_spawn.unwrap()(id, pos.x + 144.0, pos.y - 24.0);
            let (level, message) = if slot >= 0 {
                (0, format!("Natural NPC spawned: type {id}, slot {slot}"))
            } else {
                (2, format!("Natural NPC spawn failed: type {id}"))
            };
            crate::write_log(logs.as_ptr(), level, message.as_ptr(), message.len());
        }
    }
}

unsafe fn install_natural_spawn(npc: Handle, main: Handle) -> Result<(), &'static str> {
    if NATURAL_HOOK.lock().unwrap().is_some() {
        return Ok(());
    }
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing method lookup API")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing hook API")?;
    weapon::patchlib_method_invoke_args.ok_or("missing method invocation API")?;
    weapon::patchlib_uninstall_hook.ok_or("missing hook cleanup API")?;
    weapon::ensure_world_load_hook()?;
    let spawn = method(npc, c"SpawnNPC".as_ptr(), 0);
    let get_player = method(main, c"get_LocalPlayer".as_ptr(), 0);
    if spawn.is_null() || get_player.is_null() {
        return Err("missing NPC.SpawnNPC or Main.LocalPlayer");
    }
    let id = install(spawn, None, Some(natural_spawn));
    if id < 0 {
        return Err("could not install natural spawn callback");
    }
    *NATURAL_HOOK.lock().unwrap() = Some(NaturalHook {
        id,
        get_local_player: get_player as usize,
    });
    Ok(())
}

pub(super) fn shutdown() -> bool {
    if !town_shop::uninstall_sellback() {
        return false;
    }
    let housing_hooks = *HOUSING_HOOKS.lock().unwrap();
    for (index, hook) in housing_hooks.into_iter().enumerate() {
        if let Some(id) = hook {
            if !unsafe { weapon::patchlib_uninstall_hook.unwrap()(id) } {
                return false;
            }
            HOUSING_HOOKS.lock().unwrap()[index] = None;
        }
    }
    let town_hook = *TOWN_CHAT_HOOK.lock().unwrap();
    if let Some(id) = town_hook {
        if !unsafe { weapon::patchlib_uninstall_hook.unwrap()(id) } {
            return false;
        }
        *TOWN_CHAT_HOOK.lock().unwrap() = None;
    }
    let hook_id = NATURAL_HOOK.lock().unwrap().as_ref().map(|hook| hook.id);
    if let Some(id) = hook_id {
        if !unsafe { weapon::patchlib_uninstall_hook.unwrap()(id) } {
            return false;
        }
        *NATURAL_HOOK.lock().unwrap() = None;
    }
    true
}

impl Data {
    fn log(&self, level: c_int, message: &str) {
        unsafe { crate::write_log(self.logs.as_ptr(), level, message.as_ptr(), message.len()) };
    }
}

unsafe fn address<T>(field: Handle, object: Handle) -> *mut T {
    weapon::patchlib_field_get_pointer.unwrap()(field, object).cast()
}

unsafe fn set<T>(field: Handle, object: Handle, value: T) {
    let dest = address::<T>(field, object);
    if !dest.is_null() {
        dest.write_unaligned(value);
    }
}

unsafe extern "C" fn npc_defaults(raw: *mut Npc, object: Handle) {
    let data = &*(*raw.cast::<NpcEntry>()).data;
    npc_chain::new_instance(object);
    npc_laser::reset_instance(data, object);
    npc_action::reset_instance(data, object);
    npc_attack::reset_instance(data, object);
    for (field, value) in data.npc_fields {
        set(field, object, value);
    }
    if data.options.town {
        set(data.housing_category, object, 0_i32);
        let id = (*raw).id;
        if id > 0 && !register_town_ids(data, id) {
            data.log(
                2,
                "Town NPC defaults: could not register bestiary or NPC name ID",
            );
        }
    }
    for &(field, value) in &data.flags {
        set(field, object, value);
    }
}

unsafe fn read<T: Copy>(field: Handle, object: Handle) -> Option<T> {
    let ptr = address::<T>(field, object);
    (!ptr.is_null()).then(|| ptr.read_unaligned())
}

unsafe extern "C" fn npc_ai(raw: *mut Npc, object: Handle) {
    let data = &*(*raw.cast::<NpcEntry>()).data;
    if npc_chain::update(data, object) {
        return;
    }
    npc_laser::update(data, object);
    if let Some(allow_fire) = npc_action::update(data, object) {
        if allow_fire {
            npc_attack::update(data, object);
        }
        return;
    }
    if npc_attack::update_dash(data, object) {
        return;
    }
    npc_attack::update(data, object);
    let (Some(ai), Some(life), Some(life_max), Some(mut motion)) = (
        data.options.ai,
        read(data.health, object),
        read(data.health_max, object),
        read::<Vec2>(data.velocity, object),
    ) else {
        return;
    };
    let velocity_x = ai(NpcMotion {
        life,
        life_max,
        velocity_x: motion.x,
        velocity_y: motion.y,
    });
    if velocity_x.is_finite() {
        motion.x = velocity_x.clamp(-16.0, 16.0);
        set(data.velocity, object, motion);
        if !data.ai_observed.swap(true, Ordering::Relaxed) {
            data.log(0, "Custom NPC AI ran");
        }
    }
}

unsafe extern "C" fn item_defaults(raw: *mut weapon::Item, object: Handle) {
    let data = &*(*raw.cast::<ItemEntry>()).data;
    for (field, value) in data.item_fields {
        set(field, object, value);
    }
    // The kernel builds custom items from a template, so fields we never touch can
    // keep the template's values. A leftover prefix or rarity is what shows up as an
    // unexplained affix/tooltip line on the summon item, so clear them explicitly.
    let (prefix, rarity, scale) = (
        read::<u8>(data.prefix, object).unwrap_or(0),
        read::<c_int>(data.rare, object).unwrap_or(-1),
        read::<f32>(data.scale, object).unwrap_or(-1.0),
    );
    set(data.prefix, object, 0_u8);
    set(data.rare, object, 1_i32);
    set(data.scale, object, 1.0_f32);
    // Vanilla refuses to consume custom items here; the summon callback decrements
    // the stack itself, so the engine must not do it a second time.
    set(data.consumable, object, false);
    set(data.use_style, object, 4_u8);
    if !data.defaults_observed.swap(true, Ordering::Relaxed) {
        data.log(
            0,
            &format!(
                "Summon item defaults: prefix {prefix} -> 0, rare {rarity} -> 1, scale {scale} -> 1"
            ),
        );
    }
}

unsafe extern "C" fn npc_texture(raw: *mut Npc) -> Handle {
    let data = &*(*raw.cast::<NpcEntry>()).data;
    npc_action::texture(data).unwrap_or_else(|| weapon::texture(32, &data.pixels))
}

unsafe extern "C" fn boss_portrait(raw: *mut Npc) -> Handle {
    weapon::texture(32, &(*(*raw.cast::<NpcEntry>()).data).pixels)
}

unsafe extern "C" fn item_texture(raw: *mut weapon::Item) -> Handle {
    weapon::texture(32, &(*(*raw.cast::<ItemEntry>()).data).pixels)
}

pub(super) fn sound_owner(kind: c_int) -> Option<CString> {
    entries()
        .lock()
        .unwrap()
        .values()
        .find(|entry| entry.npc_registered && entry.npc.raw.id == kind)
        .map(|entry| entry.data.owner.clone())
}

unsafe extern "C" fn death(raw: *mut Npc, object: Handle) {
    let data = &*(*raw.cast::<NpcEntry>()).data;
    world_event::defeated(object);
    data.log(0, "NPC defeated");
    if let Some(position) = read::<Vec2>(data.pos, object) {
        crate::audio::play(data.owner.as_ptr(), 1, position.x, position.y);
    }
    if data.options.loot_count <= 0 || read::<c_int>(data.net_mode, ptr::null_mut()) != Some(0) {
        return;
    }
    if let (Some(drop), Some(pos)) = (
        terraria_npc_manager_drop_item,
        read::<Vec2>(data.pos, object),
    ) {
        let slot = drop(
            data.options.loot_item,
            pos.x + 15.0,
            pos.y + 12.0,
            data.options.loot_count,
        );
        data.log(
            if slot >= 0 { 0 } else { 2 },
            &format!(
                "NPC loot: item {}, count {}, slot {slot}",
                data.options.loot_item, data.options.loot_count
            ),
        );
    }
}

unsafe extern "C" fn summon(raw: *mut weapon::Item, player: Handle, item: Handle) {
    let data = &*(*raw.cast::<ItemEntry>()).data;
    let mode = address::<c_int>(data.net_mode, ptr::null_mut());
    let position = address::<Vec2>(data.pos, player);
    if mode.is_null() || mode.read_unaligned() != 0 || position.is_null() {
        return;
    }
    if !npc_action::can_summon(data, player) {
        return;
    }
    let id = entries()
        .lock()
        .unwrap()
        .get(data.owner.to_bytes())
        .filter(|entry| entry.npc_registered)
        .map(|entry| entry.npc.raw.id);
    let Some(id) = id.filter(|id| *id > 0) else {
        return;
    };
    if npc_action::count_npcs(id).is_some_and(|count| count >= 1) {
        data.log(0, &format!("NPC summon skipped: type {id} already alive"));
        return;
    }
    if data.options.town {
        if !register_town_ids(data, id) {
            data.log(
                2,
                "Town NPC spawn skipped: could not register bestiary or NPC name ID",
            );
            return;
        }
        if !data.head_assets.is_null() {
            if let Err(message) = prepare_town_portrait(data) {
                data.portrait_pending.store(true, Ordering::Release);
                data.log(2, message);
            }
        }
    }
    let pos = position.read_unaligned();
    if world_event::summon(&data.owner, id, pos, player) {
        consume_summon_item(data, item, player);
        return;
    }
    let Vec2 { x, y } = pos;
    let slot = terraria_npc_manager_spawn.unwrap()(id, x + 72.0, y - 24.0);
    if slot >= 0 {
        data.log(0, &format!("NPC spawned: type {id}, slot {slot}"));
        consume_summon_item(data, item, player);
    } else {
        data.log(2, &format!("NPC spawn failed: type {id}"));
    }
}

/// Vanilla only consumes an item when its own `ItemCheck` reaches the consumption
/// branch, which never happens for a custom item whose use is handled by the kernel.
/// Decrement here instead, and mirror `Item.TurnToAir` once the last one is gone.
unsafe fn consume_summon_item(data: &Data, item: Handle, player: Handle) {
    let stack = read::<c_int>(data.stack, item).unwrap_or(0);
    let time = read::<c_int>(data.player_time, player).unwrap_or(-1);
    let time_max = read::<c_int>(data.player_time_max, player).unwrap_or(-1);
    let animation = read::<c_int>(data.player_anim, player).unwrap_or(-1);
    if stack > 1 {
        set(data.stack, item, stack - 1);
    } else {
        set(data.stack, item, 0_i32);
        set(data.prefix, item, 0_u8);
        set(data.item_type, item, 0_i32);
    }
    data.log(
        0,
        &format!(
            "Summon item used: stack {stack} -> {}, itemTime {time}/{time_max}, itemAnimation {animation}",
            stack.saturating_sub(1).max(0)
        ),
    );
}

unsafe fn static_array(field: Handle) -> Handle {
    let mut array: Handle = ptr::null_mut();
    patchlib_field_get_value.unwrap()(field, ptr::null_mut(), ptr::from_mut(&mut array).cast());
    array
}

unsafe fn append_static_array<T: Copy>(
    field: Handle,
    array: Handle,
    element_type: Handle,
    value: &mut T,
) -> bool {
    let len = patchlib_array_length.unwrap()(array);
    let mut resized = patchlib_array_create.unwrap()(len + 1, element_type);
    if resized.is_null() {
        return false;
    }
    let root = patchlib_object_root.unwrap()(resized);
    if root.is_null() {
        return false;
    }
    let copied = (0..len).all(|index| {
        let mut slot = *value;
        let slot = ptr::from_mut(&mut slot).cast();
        patchlib_array_at.unwrap()(array, index, slot)
            && patchlib_array_set.unwrap()(resized, index, slot)
    });
    let saved =
        copied && patchlib_array_set.unwrap()(resized, len, ptr::from_mut(value).cast()) && {
            patchlib_field_set_value.unwrap()(
                field,
                ptr::null_mut(),
                ptr::from_mut(&mut resized).cast(),
            );
            static_array(field) == resized
        };
    patchlib_object_unroot.unwrap()(root);
    saved
}

unsafe fn town_portrait_exists(data: &Data, index: c_int) -> bool {
    if index < 0 || data.head_assets.is_null() {
        return false;
    }
    let assets = static_array(data.head_assets);
    let mut asset: Handle = ptr::null_mut();
    !assets.is_null()
        && (index as usize) < patchlib_array_length.unwrap()(assets)
        && patchlib_array_at.unwrap()(assets, index as usize, ptr::from_mut(&mut asset).cast())
        && !asset.is_null()
        && *data.head_asset.lock().unwrap() == (index, asset as usize)
}

unsafe fn prepare_town_portrait(data: &Data) -> Result<(), &'static str> {
    let _arrays = PORTRAIT_ARRAYS.lock().unwrap();
    let assets = static_array(data.head_assets);
    let order = static_array(data.head_order);
    if assets.is_null() {
        return Err("Town NPC portrait unavailable: TextureAssets.NpcHead is null");
    }
    let mut saved_asset = data.head_asset.lock().unwrap();
    let len = patchlib_array_length.unwrap()(assets);
    let (mut index, asset_address) = *saved_asset;
    let mut current: Handle = ptr::null_mut();
    let read_slot = patchlib_array_at.unwrap();
    let cached = index >= 0
        && (index as usize) < len
        && read_slot(assets, index as usize, ptr::from_mut(&mut current).cast())
        && !current.is_null()
        && current as usize == asset_address;
    if !cached {
        data.head_index.store(-1, Ordering::Release);
        let mut asset = weapon::texture(32, &data.pixels);
        if asset.is_null() {
            return Err("Town NPC portrait unavailable: texture creation failed");
        }
        let root = patchlib_object_root.unwrap()(asset);
        if root.is_null() {
            return Err("Town NPC portrait unavailable: texture root failed");
        }
        let appended =
            append_static_array(data.head_assets, assets, data.head_asset_type, &mut asset);
        patchlib_object_unroot.unwrap()(root);
        if !appended {
            return Err("Town NPC portrait unavailable: could not append portrait texture");
        }
        index = len as c_int;
        *saved_asset = (index, asset as usize);
    }

    data.head_index.store(index, Ordering::Release);
    if order.is_null() {
        return Err("Town NPC housing list pending: NPCHeadID.Sets.HeadListOrder is null");
    }

    // Housing traverses this order to find NPCs by portrait index.
    let listed = (0..patchlib_array_length.unwrap()(order)).any(|slot| {
        let mut head: c_int = -1;
        read_slot(order, slot, ptr::from_mut(&mut head).cast()) && head == index
    });
    if !listed && !append_static_array(data.head_order, order, data.head_order_type, &mut index) {
        return Err("Town NPC portrait unavailable: could not append housing portrait order");
    }
    if !cached || !listed {
        data.log(0, &format!("Town NPC portrait prepared: index {index}"));
    }
    Ok(())
}

unsafe fn register_town_ids(data: &Data, id: c_int) -> bool {
    let Some(dictionary) = read::<Handle>(data.bestiary_dictionary, ptr::null_mut()) else {
        return false;
    };
    if dictionary.is_null() {
        return false;
    }
    let Some(search) = read::<Handle>(data.town_search, ptr::null_mut()) else {
        return false;
    };
    if search.is_null() {
        return false;
    }
    let Some(names) = read::<Handle>(data.town_names, search) else {
        return false;
    };
    if names.is_null() {
        return false;
    }
    let mut credit = patchlib_string_create.unwrap()(data.bestiary_credit.as_ptr());
    if credit.is_null() {
        return false;
    }
    let mut key = i64::from(id);
    let set_value = patchlib_dictionary_set_value.unwrap();
    [dictionary, names].into_iter().all(|target| {
        set_value(
            target,
            ptr::from_mut(&mut key).cast(),
            ptr::from_mut(&mut credit).cast(),
        )
    })
}

pub(super) unsafe extern "C" fn register(
    id: *const c_char,
    logs: *const c_char,
    spec: *const RawNpc,
) -> c_int {
    register_extended(id, logs, spec, &NpcOptions::default())
}

pub(super) unsafe extern "C" fn register_extended(
    id: *const c_char,
    logs: *const c_char,
    spec: *const RawNpc,
    options: *const NpcOptions,
) -> c_int {
    let Some(spec) = spec.as_ref() else {
        return INVALID;
    };
    let Some(&options) = options.as_ref() else {
        return INVALID;
    };
    if !cfg!(target_os = "android")
        || id.is_null()
        || logs.is_null()
        || spec.name.is_null()
        || spec.display.is_null()
        || spec.pixels.is_null()
        || spec.life <= 0
        || spec.damage < 0
        || spec.defense < 0
        || (options.boss && options.town)
        || (options.town && options.spawn_once_per_world)
        || !(0..=99).contains(&options.loot_count)
        || (options.loot_count > 0 && !(1..6196).contains(&options.loot_item))
    {
        return INVALID;
    }
    let logs = CStr::from_ptr(logs);
    let fail = |message: &str| {
        crate::write_log(logs.as_ptr(), 2, message.as_ptr(), message.len());
        ERROR
    };
    let owner = CStr::from_ptr(id);
    if entries().lock().unwrap().contains_key(owner.to_bytes()) {
        return INVALID;
    }
    let name = CStr::from_ptr(spec.name);
    if name.to_bytes().is_empty()
        || !name
            .to_bytes()
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
    {
        return INVALID;
    }
    let (
        Some(add_npc),
        Some(_),
        Some(_),
        Some(add_item),
        Some(_),
        Some(ty),
        Some(field),
        Some(_),
        Some(_),
        Some(_),
        Some(_),
    ) = (
        terraria_npc_manager_register_npc,
        terraria_npc_manager_unregister_npc,
        terraria_npc_manager_spawn,
        weapon::terraria_item_manager_register_item,
        weapon::terraria_item_manager_unregister_item,
        weapon::patchlib_type_get_type,
        weapon::patchlib_type_get_field,
        weapon::patchlib_field_get_pointer,
        weapon::terraria_texture2d_create,
        weapon::terraria_texture2d_get_class,
        weapon::terraria_asset_create,
    )
    else {
        return fail("missing NPC, item, texture or patchlib API");
    };
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let npc = class(c"NPC");
    let item = class(c"Item");
    let entity = class(c"Entity");
    let main = class(c"Main");
    if [npc, item, entity, main]
        .iter()
        .any(|class| class.is_null())
    {
        return fail("missing Terraria NPC, Item, Entity or Main class");
    }
    let health = field(npc, c"life".as_ptr());
    let health_max = field(npc, c"lifeMax".as_ptr());
    let velocity = field(entity, c"velocity".as_ptr());
    let npc_type = field(npc, c"type".as_ptr());
    let housing_category = field(npc, c"housingCategory".as_ptr());
    let (bestiary_dictionary, town_search, town_names) = if options.town {
        if !patchlib_dictionary_set_value.is_some() {
            return fail("missing NPC bestiary dictionary API");
        }
        let samples = ty(c"Terraria.ID".as_ptr(), c"ContentSamples".as_ptr());
        let npc_id = ty(c"Terraria.ID".as_ptr(), c"NPCID".as_ptr());
        let id_dictionary = ty(c"ReLogic.Reflection".as_ptr(), c"IdDictionary".as_ptr());
        if [samples, npc_id, id_dictionary]
            .iter()
            .any(|ty| ty.is_null())
        {
            return fail("missing ContentSamples, NPCID or IdDictionary");
        }
        let dictionary = field(samples, c"NpcBestiaryCreditIdsByNpcNetIds".as_ptr());
        let search = field(npc_id, c"Search".as_ptr());
        let names = field(id_dictionary, c"_idToName".as_ptr());
        if [dictionary, search, names]
            .iter()
            .any(|field| field.is_null())
        {
            return fail("missing NPC bestiary or name lookup fields");
        }
        (dictionary, search, names)
    } else {
        (ptr::null_mut(), ptr::null_mut(), ptr::null_mut())
    };
    let npc_fields = [
        (field(entity, c"width".as_ptr()), 30),
        (field(entity, c"height".as_ptr()), 24),
        (health_max, spec.life),
        (health, spec.life),
        (field(npc, c"damage".as_ptr()), spec.damage),
        (field(npc, c"defense".as_ptr()), spec.defense),
        (
            field(npc, c"aiStyle".as_ptr()),
            if options.town { 7 } else { 1 },
        ),
    ];
    let flags: Vec<_> = if options.boss {
        vec![(field(npc, c"boss".as_ptr()), true)]
    } else if options.town {
        [c"townNPC", c"friendly", c"homeless"]
            .iter()
            .map(|name| (field(npc, name.as_ptr()), true))
            .collect()
    } else {
        Vec::new()
    };
    let item_fields = [
        (field(item, c"useTime".as_ptr()), 40),
        (field(item, c"useAnimation".as_ptr()), 40),
        (field(item, c"maxStack".as_ptr()), 1),
    ];
    let use_style = field(item, c"useStyle".as_ptr());
    let consumable = field(item, c"consumable".as_ptr());
    let stack = field(item, c"stack".as_ptr());
    let item_type = field(item, c"type".as_ptr());
    let prefix = field(item, c"prefix".as_ptr());
    let rare = field(item, c"rare".as_ptr());
    let scale = field(item, c"scale".as_ptr());
    let pos = field(entity, c"position".as_ptr());
    let net_mode = field(main, c"netMode".as_ptr());
    let player = ty(c"Terraria".as_ptr(), c"Player".as_ptr());
    let player_time = field(player, c"itemTime".as_ptr());
    let player_time_max = field(player, c"itemTimeMax".as_ptr());
    let player_anim = field(player, c"itemAnimation".as_ptr());
    if npc_fields
        .iter()
        .chain(&item_fields)
        .any(|(h, _)| h.is_null())
        || [consumable, use_style, pos, net_mode]
            .iter()
            .any(|h| h.is_null())
        || [stack, item_type, prefix, rare, scale]
            .iter()
            .any(|h| h.is_null())
        || [player, player_time, player_time_max, player_anim]
            .iter()
            .any(|h| h.is_null())
        || flags.iter().any(|(h, _)| h.is_null())
        || (options.ai.is_some() && velocity.is_null())
        || (options.town && (npc_type.is_null() || housing_category.is_null()))
    {
        return fail("missing fields for NPC and summoning item");
    }
    if !crate::recipes::enable() {
        return fail("missing recipe callback APIs");
    }
    if let Err(message) = weapon::enable_language() {
        return fail(message);
    }
    let drop_item = terraria_npc_manager_drop_item;
    if options.loot_count > 0 && drop_item.is_none() {
        return fail("missing NPC loot API");
    }
    if options.spawn_once_per_world {
        if let Err(message) = install_natural_spawn(npc, main) {
            return fail(message);
        }
    }
    let portrait = || -> Result<(Handle, Handle, Handle, Handle), &'static str> {
        let mut missing = false;
        for (name, unavailable) in [
            (
                stringify!(patchlib_type_get_inner_type),
                patchlib_type_get_inner_type.is_none(),
            ),
            (stringify!(patchlib_array_at), patchlib_array_at.is_none()),
            (stringify!(patchlib_array_set), patchlib_array_set.is_none()),
            (
                stringify!(patchlib_array_length),
                patchlib_array_length.is_none(),
            ),
            (
                stringify!(patchlib_array_create),
                patchlib_array_create.is_none(),
            ),
            (
                stringify!(terraria_asset_get_generic_class),
                terraria_asset_get_generic_class.is_none(),
            ),
            (
                stringify!(patchlib_field_get_value),
                patchlib_field_get_value.is_none(),
            ),
            (
                stringify!(patchlib_field_set_value),
                patchlib_field_set_value.is_none(),
            ),
            (
                stringify!(patchlib_object_root),
                patchlib_object_root.is_none(),
            ),
            (
                stringify!(patchlib_object_unroot),
                patchlib_object_unroot.is_none(),
            ),
        ] {
            if unavailable {
                missing = true;
                let message = format!("Town NPC portrait: missing API {name}");
                crate::write_log(logs.as_ptr(), 2, message.as_ptr(), message.len());
            }
        }
        if missing {
            return Err("Town NPC portrait disabled: required APIs are unavailable");
        }
        let inner_type = patchlib_type_get_inner_type.unwrap();
        let housing_menu = ty(c"".as_ptr(), c"GUIHousingMenu".as_ptr());
        let quick_action = ty(c"".as_ptr(), c"GUIQuickActionButton".as_ptr());
        let virtual_input = ty(c"".as_ptr(), c"GUIVirtualInputController".as_ptr());
        let map = ty(c"".as_ptr(), c"GUIMap".as_ptr());
        let profiles = ty(
            c"Terraria.GameContent".as_ptr(),
            c"TownNPCProfiles".as_ptr(),
        );
        let textures = ty(c"Terraria.GameContent".as_ptr(), c"TextureAssets".as_ptr());
        let head_id = ty(c"Terraria.ID".as_ptr(), c"NPCHeadID".as_ptr());
        if [
            housing_menu,
            quick_action,
            profiles,
            textures,
            head_id,
            virtual_input,
            map,
        ]
        .contains(&ptr::null_mut())
        {
            return Err("missing town NPC portrait or UI types");
        }
        let head_sets = inner_type(head_id, c"Sets".as_ptr());
        if head_sets.is_null() {
            return Err("missing NPCHeadID.Sets");
        }
        let assets = field(textures, c"NpcHead".as_ptr());
        let order = field(head_sets, c"HeadListOrder".as_ptr());
        if assets.is_null() || order.is_null() {
            return Err("missing town NPC portrait array fields");
        }
        install_town_hooks(
            npc,
            housing_menu,
            main,
            profiles,
            quick_action,
            virtual_input,
            map,
        )?;
        let texture_type = weapon::terraria_texture2d_get_class.unwrap()();
        let order_type = ty(c"System".as_ptr(), c"Int32".as_ptr());
        if texture_type.is_null() || order_type.is_null() {
            return Err("missing town NPC array element types");
        }
        let asset_type = terraria_asset_get_generic_class.unwrap()(texture_type);
        if asset_type.is_null() {
            return Err("missing town NPC portrait asset class");
        }
        Ok((assets, order, asset_type, order_type))
    };
    let (head_assets, head_order, head_asset_type, head_order_type) = if options.town {
        if let Err(message) = install_town_chat(npc) {
            return fail(message);
        }
        let manager = ty(
            c"Terraria.GameContent".as_ptr(),
            c"TownRoomManager".as_ptr(),
        );
        if let Err(message) = install_town_room_rules(manager) {
            crate::write_log(logs.as_ptr(), 2, message.as_ptr(), message.len());
        }
        let quick_action = ty(c"".as_ptr(), c"GUIQuickActionButton".as_ptr());
        if let Err(message) = install_town_targeting(main, entity, npc, quick_action) {
            crate::write_log(logs.as_ptr(), 2, message.as_ptr(), message.len());
        }
        portrait().unwrap_or_else(|message| {
            crate::write_log(logs.as_ptr(), 2, message.as_ptr(), message.len());
            (
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        })
    } else {
        (
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };

    let data = Box::new(Data {
        owner: owner.to_owned(),
        name: name.to_owned(),
        summon_name: CString::new(format!("{}Summon", name.to_string_lossy())).unwrap(),
        display: CStr::from_ptr(spec.display).to_string_lossy().into_owned(),
        logs: logs.to_owned(),
        pixels: weapon::pixels(std::slice::from_raw_parts(spec.pixels, 32 * 32 * 4), 32),
        npc_fields,
        item_fields,
        consumable,
        use_style,
        stack,
        item_type,
        prefix,
        rare,
        scale,
        pos,
        net_mode,
        player_time,
        player_time_max,
        player_anim,
        options,
        flags,
        health,
        health_max,
        velocity,
        npc_type,
        housing_category,
        bestiary_credit: CString::new(format!(
            "{}.{}",
            owner.to_string_lossy(),
            name.to_string_lossy()
        ))
        .unwrap(),
        bestiary_dictionary,
        town_search,
        town_names,
        head_assets,
        head_order,
        head_asset_type,
        head_order_type,
        head_asset: Mutex::new((-1, 0)),
        head_index: AtomicI32::new(-1),
        portrait_pending: AtomicBool::new(false),
        highlight_observed: AtomicBool::new(false),
        arrival: AtomicI32::new(0),
        shop: Mutex::new(Vec::new()),
        preferences: Mutex::new(Vec::new()),
        attack: Mutex::new(None),
        dash: Mutex::new(None),
        action: Mutex::new(None),
        chain: OnceLock::new(),
        parts: OnceLock::new(),
        health_bar: OnceLock::new(),
        laser: Mutex::new(None),
        dialogue: Mutex::new((Vec::new(), 0)),
        natural_spawned: AtomicBool::new(false),
        ai_observed: AtomicBool::new(false),
        defaults_observed: AtomicBool::new(false),
    });
    let mut entry = Registered {
        npc: Box::new(NpcEntry {
            raw: Npc {
                loader: weapon::LOADER.as_ptr(),
                owner: data.owner.as_ptr(),
                name: data.name.as_ptr(),
                id: -1,
                frames: 1,
                ai_after_vanilla: true,
                early: None,
                init_static: None,
                defaults: Some(npc_defaults),
                ai: Some(npc_ai),
                texture: Some(npc_texture),
                boss_head: options
                    .boss
                    .then_some(boss_portrait as unsafe extern "C" fn(*mut Npc) -> Handle),
                death: Some(death),
            },
            data: &*data,
        }),
        item: Box::new(ItemEntry {
            raw: weapon::Item::summon_item(
                &data.owner,
                &data.summon_name,
                item_defaults,
                summon,
                item_texture,
            ),
            data: &*data,
        }),
        data,
        npc_registered: false,
        item_registered: false,
    };
    entry.npc_registered = add_npc(&mut entry.npc.raw);
    if !entry.npc_registered {
        return fail("TEFKernel rejected NPC registration");
    }
    entry.item_registered = add_item(&mut entry.item.raw);
    let ready = entry.item_registered;
    entries()
        .lock()
        .unwrap()
        .insert(owner.to_bytes().to_vec(), entry);
    if !ready {
        return fail("TEFKernel rejected summon item registration");
    }
    OK
}

pub(super) fn remove(id: &CStr) -> bool {
    let Some(mut entry) = entries().lock().unwrap().remove(id.to_bytes()) else {
        return true;
    };
    if entry.item_registered {
        entry.item_registered =
            !unsafe { weapon::terraria_item_manager_unregister_item.unwrap()(&mut entry.item.raw) };
    }
    if !entry.item_registered && entry.npc_registered {
        entry.npc_registered =
            !unsafe { terraria_npc_manager_unregister_npc.unwrap()(&mut entry.npc.raw) };
    }
    let attack_removed = !entry.npc_registered && npc_attack::remove(&entry.data);
    if entry.item_registered || entry.npc_registered || !attack_removed {
        entries()
            .lock()
            .unwrap()
            .insert(id.to_bytes().to_vec(), entry);
        return false;
    }
    true
}

pub(super) fn recipe_results() -> Vec<c_int> {
    entries()
        .lock()
        .unwrap()
        .values()
        .filter(|entry| entry.item_registered && entry.item.raw.id > 0)
        .map(|entry| entry.item.raw.id)
        .collect()
}

pub(super) fn localize(values: &mut serde_json::Map<String, serde_json::Value>) {
    for entry in entries()
        .lock()
        .unwrap()
        .values()
        .filter(|entry| entry.item_registered)
    {
        let data = &entry.data;
        let suffix = format!(
            "{}_{}",
            weapon::LOADER.to_string_lossy(),
            data.owner.to_string_lossy()
        );
        let mut add = |prefix: &str, key: &CStr, value: String| {
            let category = values
                .entry(format!("{prefix}_{suffix}"))
                .or_insert_with(|| serde_json::json!({}));
            category
                .as_object_mut()
                .unwrap()
                .insert(key.to_string_lossy().into_owned(), value.into());
        };
        add("npc_name", &data.name, data.display.clone());
        add(
            "item_name",
            &data.summon_name,
            format!("{} Summon", data.display),
        );
    }
}
