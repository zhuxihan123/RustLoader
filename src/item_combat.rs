use super::*;
use rustloader_sdk::{
    AttackInput, AttackPhase, EquipBonus, EquipEffect, EquipFrame, EquipmentSlot, ItemAttack,
    ItemEquipment,
};

struct Game {
    attack: [usize; 7],
    attack_flags: [usize; 6],
    slots: [usize; 3],
    accessory: usize,
    defense: usize,
    item_type: usize,
    armor: usize,
    stats: [usize; 5],
    local: usize,
    mouse: usize,
    held: usize,
    pressed: usize,
    no_contact: usize,
    resources: [usize; 4],
    day: usize,
}
static GAME: OnceLock<Game> = OnceLock::new();
static HOOKS: Mutex<[Option<i16>; 3]> = Mutex::new([None; 3]);

type SetSpec = ([CString; 3], EquipBonus, Option<EquipEffect>);
type Sets = HashMap<Vec<u8>, Vec<SetSpec>>;
static SETS: OnceLock<Mutex<Sets>> = OnceLock::new();
fn armor_sets() -> &'static Mutex<Sets> {
    SETS.get_or_init(Default::default)
}

#[derive(Default)]
struct Input {
    item: c_int,
    ticks: c_int,
}
static INPUT: Mutex<Input> = Mutex::new(Input { item: 0, ticks: 0 });

unsafe fn init() -> Option<()> {
    if GAME.get().is_some() {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let field = weapon::patchlib_type_get_field?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (item, player, main) = (class(c"Item"), class(c"Player"), class(c"Main"));
    if [item, player, main].contains(&ptr::null_mut()) {
        return None;
    }
    let f = |class, name: &CStr| field(class, name.as_ptr()) as usize;
    let m = |class, name: &CStr| method(class, name.as_ptr(), 0) as usize;
    let game = Game {
        attack: [
            c"damage",
            c"shoot",
            c"useAmmo",
            c"ammo",
            c"mana",
            c"knockBack",
            c"shootSpeed",
        ]
        .map(|name| f(item, name)),
        attack_flags: [
            c"melee",
            c"ranged",
            c"magic",
            c"summon",
            c"channel",
            c"noUseGraphic",
        ]
        .map(|name| f(item, name)),
        slots: [c"headSlot", c"bodySlot", c"legSlot"].map(|name| f(item, name)),
        accessory: f(item, c"accessory"),
        defense: f(item, c"defense"),
        item_type: f(item, c"type"),
        armor: f(player, c"armor"),
        stats: [
            c"statDefense",
            c"lifeRegen",
            c"statManaMax2",
            c"maxMinions",
            c"moveSpeed",
        ]
        .map(|name| f(player, name)),
        local: m(main, c"get_LocalPlayer"),
        mouse: m(main, c"get_MouseWorld"),
        held: m(player, c"get_HeldItem"),
        pressed: f(player, c"controlUseItem"),
        no_contact: f(item, c"noMelee"),
        resources: [c"statLife", c"statLifeMax2", c"statMana", c"statManaMax2"]
            .map(|name| f(player, name)),
        day: f(main, c"dayTime"),
    };
    if game.attack.contains(&0)
        || game.attack_flags.contains(&0)
        || game.slots.contains(&0)
        || game.stats.contains(&0)
        || game.resources.contains(&0)
        || game.day == 0
        || [
            game.accessory,
            game.defense,
            game.item_type,
            game.armor,
            game.local,
            game.mouse,
            game.held,
            game.pressed,
            game.no_contact,
        ]
        .contains(&0)
    {
        return None;
    }
    let _ = GAME.set(game);
    Some(())
}

unsafe fn install_hook(
    index: usize,
    name: &CStr,
    argc: c_int,
    callback: weapon::Postfix,
) -> Option<()> {
    let mut hooks = HOOKS.lock().unwrap();
    if hooks[index].is_some() {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?(c"Terraria".as_ptr(), c"Player".as_ptr());
    if ty.is_null() {
        return None;
    }
    let method = weapon::patchlib_type_get_method_by_param_count?(ty, name.as_ptr(), argc);
    if method.is_null() {
        return None;
    }
    let id = weapon::patchlib_install_prepost_hook?(method, None, Some(callback));
    if id < 0 {
        return None;
    }
    hooks[index] = Some(id);
    Some(())
}

pub(super) fn update_entry(owner: &CStr, name: &CStr, update: impl FnOnce(&mut Entry)) -> c_int {
    let mut registry = items().lock().unwrap();
    let Some(entry) = registry.get_mut(owner.to_bytes()).and_then(|entries| {
        entries
            .iter_mut()
            .find(|entry| entry.name.as_c_str() == name)
    }) else {
        return INVALID;
    };
    update(entry);
    OK
}

pub(crate) unsafe extern "C" fn set_attack(
    owner: *const c_char,
    name: *const c_char,
    spec: *const ItemAttack,
) -> c_int {
    let (Some(spec), false, false) = (spec.as_ref(), owner.is_null(), name.is_null()) else {
        return INVALID;
    };
    if [
        spec.damage,
        spec.projectile,
        spec.ammo,
        spec.use_ammo,
        spec.mana,
    ]
    .iter()
    .any(|n| *n < 0)
        || !spec.knockback.is_finite()
        || !spec.shoot_speed.is_finite()
        || spec.knockback < 0.0
        || spec.shoot_speed < 0.0
    {
        return INVALID;
    }
    if init().is_none()
        || (spec.on_input.is_some()
            && (matches!(weapon::patchlib_method_invoke_args, None)
                || install_hook(2, c"ItemCheck", 0, after_item_check).is_none()))
    {
        return ERROR;
    }
    update_entry(CStr::from_ptr(owner), CStr::from_ptr(name), |entry| {
        entry.attack = Some(*spec)
    })
}

fn valid_bonus(bonus: EquipBonus) -> bool {
    [
        bonus.defense,
        bonus.life_regen,
        bonus.max_mana,
        bonus.max_minions,
    ]
    .into_iter()
    .all(|n| (0..=9999).contains(&n))
        && (0.0..=10.0).contains(&bonus.move_speed)
}

pub(crate) unsafe extern "C" fn set_equipment(
    owner: *const c_char,
    name: *const c_char,
    spec: *const ItemEquipment,
) -> c_int {
    let (Some(spec), false, false) = (spec.as_ref(), owner.is_null(), name.is_null()) else {
        return INVALID;
    };
    if !(0..=9999).contains(&spec.defense)
        || !valid_bonus(spec.bonus)
        || (spec.slot != EquipmentSlot::Accessory && !(0..=255).contains(&spec.appearance))
    {
        return INVALID;
    }
    if init().is_none() || install_hook(0, c"ApplyEquipFunctional", 2, after_equipment).is_none() {
        return ERROR;
    }
    update_entry(CStr::from_ptr(owner), CStr::from_ptr(name), |entry| {
        entry.equipment = Some(*spec)
    })
}

pub(crate) unsafe extern "C" fn set_armor_set(
    owner: *const c_char,
    head: *const c_char,
    body: *const c_char,
    legs: *const c_char,
    bonus: EquipBonus,
) -> c_int {
    if [owner, head, body, legs].iter().any(|p| p.is_null()) || !valid_bonus(bonus) {
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
    let names = [head, body, legs].map(|name| CStr::from_ptr(name));
    {
        let registry = items().lock().unwrap();
        if !names
            .into_iter()
            .zip([
                EquipmentSlot::Head,
                EquipmentSlot::Body,
                EquipmentSlot::Legs,
            ])
            .all(|(name, slot)| {
                registry.get(owner.to_bytes()).is_some_and(|entries| {
                    entries.iter().any(|entry| {
                        entry.name.as_c_str() == name
                            && entry.equipment.is_some_and(|gear| gear.slot == slot)
                    })
                })
            })
        {
            return INVALID;
        }
    }
    if init().is_none()
        || matches!(crate::npc::patchlib_array_at, None)
        || install_hook(1, c"UpdateArmorSets", 1, after_armor_sets).is_none()
    {
        return ERROR;
    }
    let names = names.map(CStr::to_owned);
    let mut sets = armor_sets().lock().unwrap();
    let sets = sets.entry(owner.to_bytes().to_vec()).or_default();
    if sets.iter().any(|(registered, _, _)| *registered == names) {
        return INVALID;
    }
    sets.push((names, bonus, None));
    OK
}

pub(super) unsafe fn defaults(entry: &Entry, object: Handle) {
    let Some(game) = GAME.get() else {
        return;
    };
    if let Some(spec) = entry.attack {
        for (field, value) in game.attack.into_iter().zip([
            spec.damage,
            spec.projectile,
            spec.use_ammo,
            spec.ammo,
            spec.mana,
        ]) {
            set(field, object, value);
        }
        for (i, field) in game.attack_flags[..4].iter().enumerate() {
            set(*field, object, i == spec.class as usize);
        }
        set(game.attack[5], object, spec.knockback);
        set(game.attack[6], object, spec.shoot_speed);
        set(game.attack_flags[4], object, spec.channel);
        set(game.attack_flags[5], object, spec.hide_item);
        set(game.no_contact, object, spec.no_contact_damage);
    }
    if let Some(gear) = entry.equipment {
        set(game.defense, object, gear.defense);
        if gear.slot == EquipmentSlot::Accessory {
            set(game.accessory, object, true);
        } else {
            set(game.slots[gear.slot as usize], object, gear.appearance);
        }
    }
}

unsafe fn get<T: Copy>(field: usize, object: Handle) -> Option<T> {
    if field == 0 {
        return None;
    }
    let pointer = weapon::patchlib_field_get_pointer?(field as Handle, object).cast::<T>();
    (!pointer.is_null()).then(|| pointer.read_unaligned())
}

unsafe fn apply_bonus(game: &Game, player: Handle, bonus: EquipBonus) {
    for (field, value) in game.stats.into_iter().zip([
        bonus.defense,
        bonus.life_regen,
        bonus.max_mana,
        bonus.max_minions,
    ]) {
        if value != 0 {
            if let Some(current) = get::<c_int>(field, player) {
                set(field, player, current.saturating_add(value));
            }
        }
    }
    if let Some(speed) = get::<f32>(game.stats[4], player) {
        set(game.stats[4], player, speed + bonus.move_speed);
    }
}

pub(crate) unsafe extern "C" fn set_effect(
    owner: *const c_char,
    item: *const c_char,
    effect: EquipEffect,
) -> c_int {
    if owner.is_null() || item.is_null() {
        return INVALID;
    }
    let (owner, item) = (CStr::from_ptr(owner), CStr::from_ptr(item));
    let mut registry = items().lock().unwrap();
    let Some(entry) = registry.get_mut(owner.to_bytes()).and_then(|entries| {
        entries
            .iter_mut()
            .find(|entry| entry.name.as_c_str() == item && entry.equipment.is_some())
    }) else {
        return INVALID;
    };
    entry.equip_effect = Some(effect);
    OK
}

pub(crate) unsafe extern "C" fn set_set_effect(
    owner: *const c_char,
    head: *const c_char,
    body: *const c_char,
    legs: *const c_char,
    effect: EquipEffect,
) -> c_int {
    if [owner, head, body, legs].iter().any(|p| p.is_null()) {
        return INVALID;
    }
    let names = [head, body, legs].map(|p| CStr::from_ptr(p));
    let mut sets = armor_sets().lock().unwrap();
    let Some(set) = sets
        .get_mut(CStr::from_ptr(owner).to_bytes())
        .and_then(|sets| {
            sets.iter_mut()
                .find(|(set, _, _)| set.iter().zip(names).all(|(a, b)| a.as_c_str() == b))
        })
    else {
        return INVALID;
    };
    set.2 = Some(effect);
    OK
}

unsafe fn apply_effect(game: &Game, player: Handle, effect: Option<EquipEffect>) {
    let Some(effect) = effect else {
        return;
    };
    let [life, max_life, mana, max_mana] = game
        .resources
        .map(|field| get::<c_int>(field, player).unwrap_or(0));
    let mut frame = EquipFrame {
        life,
        max_life,
        mana,
        max_mana,
        is_night: get::<bool>(game.day, ptr::null_mut()) == Some(false),
        bonus: EquipBonus::default(),
    };
    effect(&mut frame);
    if valid_bonus(frame.bonus) {
        apply_bonus(game, player, frame.bonus);
    }
}

extern "C" fn after_equipment(player: Handle, args: *mut Handle, _: Handle, _: *const c_void) {
    if player.is_null() || args.is_null() {
        return;
    }
    unsafe {
        let game = GAME.get().unwrap();
        let item = args.add(1).read().cast::<Handle>();
        if item.is_null() || item.read_unaligned().is_null() {
            return;
        }
        let Some(id) = get::<c_int>(game.item_type, item.read_unaligned()) else {
            return;
        };
        let equip = items()
            .lock()
            .unwrap()
            .values()
            .flatten()
            .find(|entry| entry.raw.id == id && id > 0)
            .and_then(|entry| {
                Some((
                    entry.equipment?,
                    entry.equip_effect,
                    entry.accessory_texture.clone(),
                ))
            });
        if let Some((gear, effect, appearance)) = equip {
            super::armor_visual::apply_accessory(appearance.as_deref(), item.read_unaligned());
            apply_bonus(game, player, gear.bonus);
            apply_effect(game, player, effect);
        }
    }
}

extern "C" fn after_armor_sets(player: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    if player.is_null() {
        return;
    }
    unsafe {
        let game = GAME.get().unwrap();
        let Some(array) = get::<Handle>(game.armor, player).filter(|a| !a.is_null()) else {
            return;
        };
        let mut worn = [0; 3];
        for (slot, id) in worn.iter_mut().enumerate() {
            let mut item: Handle = ptr::null_mut();
            if !crate::npc::patchlib_array_at.unwrap()(array, slot, ptr::from_mut(&mut item).cast())
                || item.is_null()
            {
                return;
            }
            let Some(kind) = get::<c_int>(game.item_type, item).filter(|kind| *kind > 0) else {
                return;
            };
            *id = kind;
        }
        let active: Vec<_> = armor_sets()
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(owner, sets)| {
                sets.iter().filter_map(move |(names, bonus, effect)| {
                    names
                        .iter()
                        .zip(worn)
                        .all(|(name, id)| runtime_id(owner, name) == Some(id))
                        .then_some((*bonus, *effect))
                })
            })
            .collect();
        for (bonus, effect) in active {
            apply_bonus(game, player, bonus);
            apply_effect(game, player, effect);
        }
    }
}

unsafe fn invoke<T: Default>(method: usize, object: Handle) -> Option<T> {
    let mut result = T::default();
    weapon::patchlib_method_invoke_args?(
        method as Handle,
        object,
        ptr::from_mut(&mut result).cast(),
        ptr::null_mut(),
    )
    .then_some(result)
}

fn input_callback(item: c_int) -> Option<extern "C" fn(AttackInput)> {
    items()
        .lock()
        .unwrap()
        .values()
        .flatten()
        .find(|entry| item > 0 && entry.raw.id == item)?
        .attack?
        .on_input
}

extern "C" fn after_item_check(player: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    unsafe {
        let game = GAME.get().unwrap();
        let fields = FIELDS.get().unwrap();
        if player.is_null()
            || get::<c_int>(fields.net_mode, ptr::null_mut()) != Some(0)
            || invoke::<Handle>(game.local, ptr::null_mut()) != Some(player)
        {
            return;
        }
        let pressed = get::<bool>(game.pressed, player).unwrap_or(false);
        let item = if pressed {
            invoke::<Handle>(game.held, player)
                .filter(|item| !item.is_null())
                .and_then(|item| get::<c_int>(game.item_type, item))
                .unwrap_or(0)
        } else {
            0
        };
        let callback = input_callback(item);
        let (release, input) = {
            let mut state = INPUT.lock().unwrap();
            let effective = if callback.is_some() { item } else { 0 };
            let release =
                (state.item != 0 && state.item != effective).then_some((state.item, state.ticks));
            let phase = if state.item == effective {
                AttackPhase::Held
            } else {
                AttackPhase::Pressed
            };
            state.ticks = if effective == 0 {
                0
            } else if state.item == effective {
                state.ticks.saturating_add(1)
            } else {
                1
            };
            state.item = effective;
            (release, (phase, state.ticks))
        };
        if release.is_none() && callback.is_none() {
            return;
        }
        let Some([aim_x, aim_y]) = invoke::<[f32; 2]>(game.mouse, ptr::null_mut()) else {
            return;
        };
        if let Some((old, ticks)) = release {
            if let Some(released) = input_callback(old) {
                released(AttackInput {
                    phase: AttackPhase::Released,
                    held_ticks: ticks,
                    aim_x,
                    aim_y,
                });
            }
        }
        if let Some(callback) = callback {
            callback(AttackInput {
                phase: input.0,
                held_ticks: input.1,
                aim_x,
                aim_y,
            });
        }
    }
}

pub(super) fn remove(owner: &CStr) {
    armor_sets().lock().unwrap().remove(owner.to_bytes());
}

pub(crate) fn reset() {
    *INPUT.lock().unwrap() = Input::default();
}

pub(crate) fn shutdown() -> bool {
    for hook in HOOKS.lock().unwrap().iter_mut() {
        if let Some(id) = *hook {
            if !unsafe { weapon::patchlib_uninstall_hook.is_some_and(|uninstall| uninstall(id)) } {
                return false;
            }
            *hook = None;
        }
    }
    reset();
    true
}
