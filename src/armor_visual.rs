use super::*;
use crate::npc::{
    patchlib_array_at, patchlib_array_length, patchlib_array_set, patchlib_object_root,
    patchlib_object_unroot,
};
use std::{cell::RefCell, sync::Arc};

struct Game {
    arrays: [usize; 6],
    slots: [usize; 3],
    armor: usize,
    item_type: usize,
}
static GAME: OnceLock<Game> = OnceLock::new();
static HOOK: Mutex<Option<i16>> = Mutex::new(None);

pub(super) struct Sheet {
    layer: usize,
    width: c_int,
    height: c_int,
    rgba: Vec<u8>,
    asset: OnceLock<(usize, usize)>,
}
impl Drop for Sheet {
    fn drop(&mut self) {
        if let Some((_, root)) = self.asset.get() {
            unsafe { patchlib_object_unroot.unwrap()(*root as Handle) };
        }
    }
}

struct Replacement {
    array: Handle,
    index: usize,
    original: Handle,
    root: Handle,
    _sheet: Arc<Sheet>,
}
impl Drop for Replacement {
    fn drop(&mut self) {
        unsafe {
            patchlib_array_set.unwrap()(
                self.array,
                self.index,
                ptr::from_mut(&mut self.original).cast(),
            );
            patchlib_object_unroot.unwrap()(self.root);
        }
    }
}

thread_local! {
    static DRAW: RefCell<Vec<Vec<Replacement>>> = const { RefCell::new(Vec::new()) };
}

unsafe fn install() -> Option<()> {
    let mut handle = HOOK.lock().unwrap();
    if handle.is_some() {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let field = weapon::patchlib_type_get_field?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let install = weapon::patchlib_install_prepost_hook?;
    patchlib_array_at?;
    patchlib_array_length?;
    patchlib_array_set?;
    patchlib_object_root?;
    patchlib_object_unroot?;
    weapon::terraria_texture2d_create?;
    weapon::terraria_texture2d_get_class?;
    weapon::terraria_asset_create?;
    let player = ty(c"Terraria".as_ptr(), c"Player".as_ptr());
    let item = ty(c"Terraria".as_ptr(), c"Item".as_ptr());
    let textures = ty(c"Terraria.GameContent".as_ptr(), c"TextureAssets".as_ptr());
    let renderer = ty(
        c"Terraria.Graphics.Renderers".as_ptr(),
        c"LegacyPlayerRenderer".as_ptr(),
    );
    if [player, item, textures, renderer].contains(&ptr::null_mut()) {
        return None;
    }
    let f = |class, name: &CStr| field(class, name.as_ptr()) as usize;
    let game = Game {
        arrays: [
            c"ArmorHead",
            c"ArmorBody",
            c"ArmorBodyComposite",
            c"FemaleBody",
            c"ArmorArm",
            c"ArmorLeg",
        ]
        .map(|name| f(textures, name)),
        slots: [c"head", c"body", c"legs"].map(|name| f(player, name)),
        armor: f(player, c"armor"),
        item_type: f(item, c"type"),
    };
    let draw = method(renderer, c"DrawPlayer".as_ptr(), 8);
    if draw.is_null()
        || game.arrays.contains(&0)
        || game.slots.contains(&0)
        || [game.armor, game.item_type].contains(&0)
    {
        return None;
    }
    let _ = GAME.set(game);
    let id = install(draw, Some(before_draw), Some(after_draw));
    if id < 0 {
        return None;
    }
    *handle = Some(id);
    Some(())
}

pub(crate) unsafe extern "C" fn set_texture(
    owner: *const c_char,
    name: *const c_char,
    layer: c_int,
    width: c_int,
    height: c_int,
    rgba: *const u8,
    len: usize,
) -> c_int {
    if owner.is_null()
        || name.is_null()
        || rgba.is_null()
        || !(0..=5).contains(&layer)
        || !(1..=1024).contains(&width)
        || !(1..=2048).contains(&height)
        || width as usize * height as usize * 4 != len
    {
        return INVALID;
    }
    let (owner, name) = (CStr::from_ptr(owner), CStr::from_ptr(name));
    {
        let registry = items().lock().unwrap();
        if !registry.get(owner.to_bytes()).is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry.name.as_c_str() == name
                    && entry
                        .equipment
                        .is_some_and(|gear| gear.slot as usize == layer_slot(layer as usize))
            })
        }) {
            return INVALID;
        }
    }
    if install().is_none() {
        return ERROR;
    }
    combat::update_entry(owner, name, |entry| {
        entry
            .armor_textures
            .retain(|sheet| sheet.layer != layer as usize);
        entry.armor_textures.push(Arc::new(Sheet {
            layer: layer as usize,
            width,
            height,
            rgba: weapon::pixels(std::slice::from_raw_parts(rgba, len), width as usize),
            asset: OnceLock::new(),
        }));
    })
}

fn layer_slot(layer: usize) -> usize {
    match layer {
        0 => 0,
        5 => 2,
        _ => 1,
    }
}

unsafe fn field<T: Copy>(field: usize, object: Handle) -> Option<T> {
    let ptr = weapon::patchlib_field_get_pointer?(field as Handle, object).cast::<T>();
    (!ptr.is_null()).then(|| ptr.read_unaligned())
}

unsafe fn element(array: Handle, index: usize) -> Option<Handle> {
    if array.is_null() || patchlib_array_length?(array) <= index {
        return None;
    }
    let mut item: Handle = ptr::null_mut();
    (patchlib_array_at?(array, index, ptr::from_mut(&mut item).cast()) && !item.is_null())
        .then_some(item)
}

extern "C" fn before_draw(_: Handle, args: *mut Handle, _: *const c_void, _: Handle) -> bool {
    let swaps = unsafe { prepare(args) }.unwrap_or_default();
    DRAW.with(|stack| stack.borrow_mut().push(swaps));
    false
}

unsafe fn prepare(args: *mut Handle) -> Option<Vec<Replacement>> {
    if args.is_null() {
        return None;
    }
    let game = GAME.get()?;
    let player = args.add(1).read().cast::<Handle>();
    if player.is_null() {
        return None;
    }
    let player = player.read_unaligned();
    if player.is_null() {
        return None;
    }
    let armor = field::<Handle>(game.armor, player)?;
    let mut use_sheets = Vec::new();
    let items = items().lock().unwrap();
    for (slot, field_id) in game.slots.into_iter().enumerate() {
        let Some(index) = field::<c_int>(field_id, player).filter(|index| *index > 0) else {
            continue;
        };
        let vanity = element(armor, slot + 10)
            .and_then(|item| field::<c_int>(game.item_type, item))
            .unwrap_or(0);
        let functional = element(armor, slot)
            .and_then(|item| field::<c_int>(game.item_type, item))
            .unwrap_or(0);
        let item = if vanity > 0 { vanity } else { functional };
        if let Some(entry) = items.values().flatten().find(|entry| {
            item > 0
                && entry.raw.id == item
                && entry
                    .equipment
                    .is_some_and(|gear| gear.appearance == index && gear.slot as usize == slot)
        }) {
            use_sheets.extend(
                entry
                    .armor_textures
                    .iter()
                    .cloned()
                    .map(|sheet| (sheet, index as usize)),
            );
        }
    }
    drop(items);
    let mut swaps = Vec::with_capacity(use_sheets.len());
    for (sheet, index) in use_sheets {
        if let Some(swap) = swap(game, sheet, index) {
            swaps.push(swap);
        }
    }
    Some(swaps)
}

unsafe fn swap(game: &Game, sheet: Arc<Sheet>, index: usize) -> Option<Replacement> {
    let array = field::<Handle>(game.arrays[sheet.layer], ptr::null_mut())?;
    let original = element(array, index)?;
    let mut custom = if let Some((asset, _)) = sheet.asset.get() {
        *asset as Handle
    } else {
        let asset = weapon::texture_sheet(sheet.width, sheet.height, &sheet.rgba);
        if asset.is_null() {
            return None;
        }
        let root = patchlib_object_root?(asset);
        if root.is_null() {
            return None;
        }
        if sheet.asset.set((asset as usize, root as usize)).is_err() {
            patchlib_object_unroot?(root);
        }
        sheet.asset.get()?.0 as Handle
    };
    let root = patchlib_object_root?(original);
    if root.is_null() {
        return None;
    }
    let swap = Replacement {
        array,
        index,
        original,
        root,
        _sheet: sheet,
    };
    patchlib_array_set?(array, index, ptr::from_mut(&mut custom).cast()).then_some(swap)
}

extern "C" fn after_draw(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    DRAW.with(|stack| {
        if let Some(mut replacements) = stack.borrow_mut().pop() {
            while replacements.pop().is_some() {}
        }
    });
}

pub(crate) fn shutdown() -> bool {
    let mut hook = HOOK.lock().unwrap();
    if let Some(id) = *hook {
        if !unsafe { weapon::patchlib_uninstall_hook.is_some_and(|remove| remove(id)) } {
            return false;
        }
        *hook = None;
    }
    true
}

#[no_mangle]
static mut terraria_item_manager_reserve_accessory_slot: Option<
    unsafe extern "C" fn(*const c_char) -> c_int,
> = None;
#[no_mangle]
static mut terraria_item_manager_set_accessory_texture: Option<
    unsafe extern "C" fn(*const c_char, c_int, Handle) -> bool,
> = None;
#[no_mangle]
static mut terraria_item_manager_accessory_texture_ready: Option<
    unsafe extern "C" fn(*const c_char, c_int) -> bool,
> = None;

pub(super) struct Accessory {
    layer: &'static CStr,
    index: i8,
    field: usize,
    sheet: Sheet,
    registered: OnceLock<()>,
}

pub(crate) unsafe extern "C" fn set_accessory(
    owner: *const c_char,
    name: *const c_char,
    layer: c_int,
    width: c_int,
    height: c_int,
    rgba: *const u8,
    len: usize,
) -> c_int {
    if owner.is_null()
        || name.is_null()
        || rgba.is_null()
        || !(0..=7).contains(&layer)
        || !(1..=1024).contains(&width)
        || !(1..=2048).contains(&height)
        || width as usize * height as usize * 4 != len
    {
        return INVALID;
    }
    let (owner, name) = (CStr::from_ptr(owner), CStr::from_ptr(name));
    if !items()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry.name.as_c_str() == name
                    && entry.accessory_texture.is_none()
                    && entry
                        .equipment
                        .is_some_and(|gear| gear.slot == rustloader_sdk::EquipmentSlot::Accessory)
            })
        })
    {
        return INVALID;
    }
    let (Some(reserve), Some(_), Some(_), Some(ty), Some(field_api), Some(_), Some(_)) = (
        terraria_item_manager_reserve_accessory_slot,
        terraria_item_manager_set_accessory_texture,
        terraria_item_manager_accessory_texture_ready,
        weapon::patchlib_type_get_type,
        weapon::patchlib_type_get_field,
        patchlib_object_root,
        patchlib_object_unroot,
    ) else {
        return ERROR;
    };
    let (layer, field) = [
        (c"back", c"backSlot"),
        (c"front", c"frontSlot"),
        (c"neck", c"neckSlot"),
        (c"face", c"faceSlot"),
        (c"handOn", c"handOnSlot"),
        (c"handOff", c"handOffSlot"),
        (c"waist", c"waistSlot"),
        (c"shield", c"shieldSlot"),
    ][layer as usize];
    let class = ty(c"Terraria".as_ptr(), c"Item".as_ptr());
    if class.is_null() {
        return ERROR;
    }
    let field = field_api(class, field.as_ptr());
    if field.is_null() {
        return ERROR;
    }
    let index = reserve(layer.as_ptr());
    if !(1..=i8::MAX as c_int).contains(&index) {
        return ERROR;
    }
    combat::update_entry(owner, name, |entry| {
        entry.accessory_texture = Some(Arc::new(Accessory {
            layer,
            index: index as i8,
            field: field as usize,
            registered: OnceLock::new(),
            sheet: Sheet {
                layer: 0,
                width,
                height,
                rgba: weapon::pixels(std::slice::from_raw_parts(rgba, len), width as usize),
                asset: OnceLock::new(),
            },
        }));
    })
}

pub(super) unsafe fn prepare_accessory(accessory: Option<&Accessory>) {
    let Some(accessory) = accessory else {
        return;
    };
    if accessory.registered.get().is_some() {
        return;
    }
    let sheet = &accessory.sheet;
    let asset = if let Some((asset, _)) = sheet.asset.get() {
        *asset as Handle
    } else {
        let asset = weapon::texture_sheet(sheet.width, sheet.height, &sheet.rgba);
        if asset.is_null() {
            return;
        }
        let root = patchlib_object_root.unwrap()(asset);
        if root.is_null() {
            return;
        }
        if sheet.asset.set((asset as usize, root as usize)).is_err() {
            patchlib_object_unroot.unwrap()(root);
        }
        sheet.asset.get().unwrap().0 as Handle
    };
    if terraria_item_manager_set_accessory_texture.unwrap()(
        accessory.layer.as_ptr(),
        accessory.index as c_int,
        asset,
    ) {
        let _ = accessory.registered.set(());
    }
}

pub(super) unsafe fn apply_accessory(accessory: Option<&Accessory>, object: Handle) {
    prepare_accessory(accessory);
    if let Some(accessory) = accessory {
        if terraria_item_manager_accessory_texture_ready.unwrap()(
            accessory.layer.as_ptr(),
            accessory.index as c_int,
        ) {
            set(accessory.field, object, accessory.index);
        }
    }
}
