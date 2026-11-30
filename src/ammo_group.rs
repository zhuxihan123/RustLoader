use super::*;
use crate::npc::{patchlib_array_at, patchlib_array_length};
use std::cell::RefCell;

const NATIVE_ARROW: c_int = 40;
struct Game {
    item_type: usize,
    stack: usize,
    ammo: usize,
    use_ammo: usize,
    inventory: usize,
}
static GAME: OnceLock<Game> = OnceLock::new();
static HOOKS: Mutex<[Option<i16>; 2]> = Mutex::new([None; 2]);
thread_local! {
    static MASKS: RefCell<Vec<Vec<Handle>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) unsafe extern "C" fn configure(
    owner: *const c_char,
    item: *const c_char,
    group: *const c_char,
    role: c_int,
) -> c_int {
    if owner.is_null() || item.is_null() || group.is_null() || !(0..=1).contains(&role) {
        return INVALID;
    }
    let group = CStr::from_ptr(group);
    if group.to_bytes().is_empty() || group.to_bytes().len() > 64 {
        return INVALID;
    }
    let already_charged = items()
        .lock()
        .unwrap()
        .get(CStr::from_ptr(owner).to_bytes())
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry.name.as_c_str() == CStr::from_ptr(item))
        })
        .is_some_and(|entry| {
            entry
                .projectile
                .as_ref()
                .is_some_and(|(_, trigger)| *trigger == 1)
        });
    if already_charged {
        return INVALID;
    }
    if install().is_none() {
        return ERROR;
    }
    combat::update_entry(CStr::from_ptr(owner), CStr::from_ptr(item), |entry| {
        entry.ammo_group = Some((group.to_owned(), role == 1))
    })
}

unsafe fn install() -> Option<()> {
    let mut hooks = HOOKS.lock().unwrap();
    if hooks.iter().all(Option::is_some) {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let f = weapon::patchlib_type_get_field?;
    let m = weapon::patchlib_type_get_method_by_param_count?;
    let install = weapon::patchlib_install_prepost_hook?;
    patchlib_array_at?;
    patchlib_array_length?;
    let player = ty(c"Terraria".as_ptr(), c"Player".as_ptr());
    let item = ty(c"Terraria".as_ptr(), c"Item".as_ptr());
    if player.is_null() || item.is_null() {
        return None;
    }
    let game = Game {
        item_type: f(item, c"type".as_ptr()) as usize,
        stack: f(item, c"stack".as_ptr()) as usize,
        ammo: f(item, c"ammo".as_ptr()) as usize,
        use_ammo: f(item, c"useAmmo".as_ptr()) as usize,
        inventory: f(player, c"inventory".as_ptr()) as usize,
    };
    if [
        game.item_type,
        game.stack,
        game.ammo,
        game.use_ammo,
        game.inventory,
    ]
    .contains(&0)
    {
        return None;
    }
    let _ = GAME.set(game);
    for (slot, (name, argc, prefix)) in hooks.iter_mut().zip([
        (c"HasAmmo", 2, has_ammo as weapon::Prefix),
        (c"PickAmmo_PickAmmoItem", 1, pick as weapon::Prefix),
    ]) {
        if slot.is_none() {
            let method = m(player, name.as_ptr(), argc);
            if method.is_null() {
                return None;
            }
            let id = install(method, Some(prefix), Some(restore));
            if id < 0 {
                return None;
            }
            *slot = Some(id);
        }
    }
    Some(())
}

pub(super) unsafe fn defaults(entry: &Entry, item: Handle) {
    if let Some((_, ammo)) = &entry.ammo_group {
        let game = GAME.get().unwrap();
        set(
            if *ammo { game.ammo } else { game.use_ammo },
            item,
            NATIVE_ARROW,
        );
    }
}

unsafe fn read<T: Copy>(field: usize, obj: Handle) -> Option<T> {
    let value = weapon::patchlib_field_get_pointer?(field as Handle, obj).cast::<T>();
    (!value.is_null()).then(|| value.read_unaligned())
}

unsafe fn choose(player: Handle, args: *mut Handle) -> (Option<Handle>, Vec<Handle>) {
    if player.is_null() || args.is_null() {
        return (None, Vec::new());
    }
    let game = GAME.get().unwrap();
    let arg = args.read().cast::<Handle>();
    if arg.is_null() || arg.read_unaligned().is_null() {
        return (None, Vec::new());
    }
    let weapon_item = arg.read_unaligned();
    let weapon_id = read::<c_int>(game.item_type, weapon_item).unwrap_or(0);
    let registry = items().lock().unwrap();
    let group = registry
        .values()
        .flatten()
        .find(|entry| entry.raw.id == weapon_id && weapon_id > 0)
        .and_then(|entry| {
            entry
                .ammo_group
                .as_ref()
                .filter(|(_, ammo)| !*ammo)
                .map(|(group, _)| (&entry.owner, group))
        });
    let custom_ammo: Vec<_> = registry
        .values()
        .flatten()
        .filter_map(|entry| {
            let (name, ammo) = entry.ammo_group.as_ref()?;
            (*ammo && entry.raw.id > 0).then_some((
                entry,
                group.is_some_and(|(owner, group)| *owner == entry.owner && group == name),
            ))
        })
        .collect();
    if group.is_none()
        && (custom_ammo.is_empty()
            || read::<c_int>(game.use_ammo, weapon_item) != Some(NATIVE_ARROW))
    {
        return (None, Vec::new());
    }
    let mut chosen = ptr::null_mut();
    let mut masked = Vec::new();
    if let Some(inventory) = read::<Handle>(game.inventory, player).filter(|array| !array.is_null())
    {
        let len = patchlib_array_length.unwrap()(inventory).min(58);
        for slot in (54..len).chain(0..len.min(54)) {
            let mut item: Handle = ptr::null_mut();
            if !patchlib_array_at.unwrap()(inventory, slot, ptr::from_mut(&mut item).cast())
                || item.is_null()
                || read::<c_int>(game.stack, item).unwrap_or(0) <= 0
            {
                continue;
            }
            let kind = read::<c_int>(game.item_type, item).unwrap_or(0);
            let Some((entry, matches)) = custom_ammo.iter().find(|(entry, _)| entry.raw.id == kind)
            else {
                continue;
            };
            if group.is_some() && *matches {
                player_projectile::set_shot(entry, item);
                chosen = item;
                break;
            } else if group.is_none() && read::<c_int>(game.ammo, item) == Some(NATIVE_ARROW) {
                set(game.ammo, item, 0_i32);
                masked.push(item);
            }
        }
    }
    (group.map(|_| chosen), masked)
}

extern "C" fn has_ammo(
    player: Handle,
    args: *mut Handle,
    _: *const c_void,
    result: Handle,
) -> bool {
    let (selection, masked) = unsafe { choose(player, args) };
    MASKS.with(|masks| masks.borrow_mut().push(masked));
    if let Some(item) = selection.filter(|_| !result.is_null()) {
        unsafe { result.cast::<bool>().write_unaligned(!item.is_null()) };
        return true;
    }
    false
}
extern "C" fn pick(player: Handle, args: *mut Handle, _: *const c_void, result: Handle) -> bool {
    let (selection, masked) = unsafe { choose(player, args) };
    MASKS.with(|masks| masks.borrow_mut().push(masked));
    if let Some(item) = selection.filter(|_| !result.is_null()) {
        unsafe { result.cast::<Handle>().write_unaligned(item) };
        return true;
    }
    false
}
extern "C" fn restore(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    if let Some(masked) = MASKS.with(|masks| masks.borrow_mut().pop()) {
        for item in masked {
            unsafe { set(GAME.get().unwrap().ammo, item, NATIVE_ARROW) };
        }
    }
}

pub(crate) fn shutdown() -> bool {
    for slot in HOOKS.lock().unwrap().iter_mut() {
        if let Some(id) = *slot {
            if !unsafe { weapon::patchlib_uninstall_hook.is_some_and(|remove| remove(id)) } {
                return false;
            }
            *slot = None;
        }
    }
    true
}
