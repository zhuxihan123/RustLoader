use crate::{audio, c_char, c_int, c_void, weapon, CStr, CString, ERROR, INVALID, OK};
use rustloader_sdk::{ItemOptions, ItemUse, RawItemSpec};
use std::{
    collections::HashMap,
    ptr,
    sync::{Mutex, OnceLock},
};
use weapon::Item;

#[path = "ammo_group.rs"]
pub(super) mod ammo_group;
#[path = "armor_visual.rs"]
pub(super) mod armor_visual;
#[path = "item_combat.rs"]
pub(super) mod combat;
#[path = "player_projectile.rs"]
pub(super) mod player_projectile;

type Handle = *mut c_void;

struct Fields {
    numbers: [usize; 11],
    flags: [usize; 5],
    use_style: usize,
    hold_style: usize,
    stack: usize,
    item_type: usize,
    prefix: usize,
    knockback: usize,
    position: usize,
    net_mode: usize,
}
static FIELDS: OnceLock<Fields> = OnceLock::new();

#[repr(C)]
struct Entry {
    raw: Item,
    owner: CString,
    logs: Option<CString>,
    name: CString,
    display: String,
    tooltip: Option<String>,
    rgba: Vec<u8>,
    width: c_int,
    height: c_int,
    options: ItemOptions,
    on_use: Option<extern "C" fn(ItemUse)>,
    attack: Option<rustloader_sdk::ItemAttack>,
    projectile: Option<(CString, c_int)>,
    ammo_group: Option<(CString, bool)>,
    equipment: Option<rustloader_sdk::ItemEquipment>,
    equip_effect: Option<rustloader_sdk::EquipEffect>,
    armor_textures: Vec<std::sync::Arc<armor_visual::Sheet>>,
    accessory_texture: Option<std::sync::Arc<armor_visual::Accessory>>,
}

// The game only invokes callbacks for registered, pinned entries.
unsafe impl Send for Entry {}

type Items = HashMap<Vec<u8>, Vec<Box<Entry>>>;
fn items() -> &'static Mutex<Items> {
    static ITEMS: OnceLock<Mutex<Items>> = OnceLock::new();
    ITEMS.get_or_init(Default::default)
}

unsafe fn install() -> Option<()> {
    if FIELDS.get().is_some() {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let field = weapon::patchlib_type_get_field?;
    weapon::patchlib_field_get_pointer?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (item, entity, main) = (class(c"Item"), class(c"Entity"), class(c"Main"));
    if [item, entity, main].contains(&ptr::null_mut()) {
        return None;
    }
    let get = |class, name: &CStr| field(class, name.as_ptr()) as usize;
    let fields = Fields {
        numbers: [
            c"maxStack",
            c"value",
            c"rare",
            c"useTime",
            c"useAnimation",
            c"healLife",
            c"healMana",
            c"buffType",
            c"buffTime",
            c"damage",
            c"mana",
        ]
        .map(|name| get(item, name)),
        flags: [
            c"material",
            c"consumable",
            c"potion",
            c"autoReuse",
            c"melee",
        ]
        .map(|name| get(item, name)),
        use_style: get(item, c"useStyle"),
        hold_style: get(item, c"holdStyle"),
        stack: get(item, c"stack"),
        item_type: get(item, c"type"),
        prefix: get(item, c"prefix"),
        knockback: get(item, c"knockBack"),
        position: get(entity, c"position"),
        net_mode: get(main, c"netMode"),
    };
    if fields.numbers.contains(&0)
        || fields.flags.contains(&0)
        || [
            fields.use_style,
            fields.hold_style,
            fields.stack,
            fields.item_type,
            fields.prefix,
            fields.knockback,
            fields.position,
            fields.net_mode,
        ]
        .contains(&0)
    {
        return None;
    }
    let _ = FIELDS.set(fields);
    Some(())
}

fn valid_use(options: ItemOptions, callback: bool) -> bool {
    // Ammunition can be consumable without being directly usable.
    options.use_style != 0
        || !(options.heal_life > 0
            || options.heal_mana > 0
            || options.buff_id > 0
            || options.melee_damage > 0
            || callback)
}

fn log_item_error(logs: *const c_char, name: *const c_char, reason: &str) {
    if logs.is_null() || name.is_null() {
        return;
    }
    unsafe {
        let name = CStr::from_ptr(name).to_string_lossy();
        let message = format!("Item {name}: {reason}");
        crate::write_log(logs, 2, message.as_ptr(), message.len());
    }
}

pub(super) unsafe extern "C" fn register(
    owner: *const c_char,
    logs: *const c_char,
    spec: *const RawItemSpec,
) -> c_int {
    let Some(spec) = spec.as_ref() else {
        return INVALID;
    };
    let o = spec.options;
    if owner.is_null()
        || spec.name.is_null()
        || spec.display.is_null()
        || spec.rgba.is_null()
        || !(1..=128).contains(&spec.width)
        || !(1..=128).contains(&spec.height)
        || spec.len != spec.width as usize * spec.height as usize * 4
        || !(1..=9999).contains(&o.max_stack)
        || o.value < 0
        || !(-13..=11).contains(&o.rarity)
        || !(1..=9999).contains(&o.research_count)
        || !(1..=3600).contains(&o.use_ticks)
        || [
            o.heal_life,
            o.heal_mana,
            o.buff_id,
            o.buff_ticks,
            o.melee_damage,
        ]
        .iter()
        .any(|n| *n < 0)
        || (o.buff_id == 0) != (o.buff_ticks == 0)
        || !o.knockback.is_finite()
        || o.knockback < 0.0
        || !valid_use(o, spec.on_use.is_some())
    {
        log_item_error(logs, spec.name, "invalid item options");
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
    let name = CStr::from_ptr(spec.name);
    let display = CStr::from_ptr(spec.display).to_string_lossy();
    if name.to_bytes().is_empty()
        || name.to_bytes().len() > 64
        || !name
            .to_bytes()
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        || display.trim().is_empty()
        || exists(owner, name)
    {
        log_item_error(logs, spec.name, "invalid or duplicate item name");
        return INVALID;
    }
    // 近战判定框宽度取自贴图帧宽（Player.ItemCheck_GetMeleeHitbox），原版短剑是
    // 32x32；小贴图不会报错，只会"够不着"，所以注册时提醒一次，避免作者以为是
    // 伤害或动画坏了。
    if o.use_style == 3 && (spec.width < 32 || spec.height < 32) && !logs.is_null() {
        let message = format!(
            "Item {}: shortsword art is {}x{}; vanilla shortswords are 32x32 and the melee \
             hitbox is sized from the texture, so reach will be short",
            name.to_string_lossy(),
            spec.width,
            spec.height
        );
        crate::write_log(logs, 1, message.as_ptr(), message.len());
    }
    let (Some(register), Some(_), Some(_), Some(_), Some(_)) = (
        weapon::terraria_item_manager_register_item,
        weapon::terraria_item_manager_unregister_item,
        weapon::terraria_texture2d_create,
        weapon::terraria_texture2d_get_class,
        weapon::terraria_asset_create,
    ) else {
        return ERROR;
    };
    if install().is_none() || weapon::enable_language().is_err() {
        if !logs.is_null() {
            let message =
                b"Generic item setup failed: native item fields or localization unavailable";
            crate::write_log(logs, 2, message.as_ptr(), message.len());
        }
        return ERROR;
    }
    let owner = owner.to_owned();
    let name = name.to_owned();
    let tooltip = (!spec.tooltip.is_null())
        .then(|| CStr::from_ptr(spec.tooltip).to_string_lossy().into_owned());
    let raw = Item::summon_item(&owner, &name, defaults, used, texture)
        .with_metadata(tooltip.is_some(), o.research_count);
    let rgba = weapon::pixels(
        std::slice::from_raw_parts(spec.rgba, spec.len),
        spec.width as usize,
    );
    let mut entry = Box::new(Entry {
        raw,
        owner,
        logs: (!logs.is_null()).then(|| CStr::from_ptr(logs).to_owned()),
        name,
        display: display.into_owned(),
        tooltip,
        rgba,
        width: spec.width,
        height: spec.height,
        options: o,
        on_use: spec.on_use,
        attack: None,
        projectile: None,
        ammo_group: None,
        equipment: None,
        equip_effect: None,
        armor_textures: Vec::new(),
        accessory_texture: None,
    });
    if !register(&mut entry.raw) {
        log_item_error(logs, spec.name, "kernel rejected item registration");
        return ERROR;
    }
    items()
        .lock()
        .unwrap()
        .entry(entry.owner.to_bytes().to_vec())
        .or_default()
        .push(entry);
    OK
}

unsafe fn set<T: Copy>(field: usize, object: Handle, value: T) {
    let pointer = weapon::patchlib_field_get_pointer.unwrap()(field as Handle, object).cast::<T>();
    if !pointer.is_null() {
        pointer.write_unaligned(value);
    }
}

unsafe fn read<T: Copy>(field: usize, object: Handle) -> Option<T> {
    let pointer = weapon::patchlib_field_get_pointer.unwrap()(field as Handle, object).cast::<T>();
    (!pointer.is_null()).then(|| pointer.read_unaligned())
}

/// Mirrors what vanilla does for its own consumables. Custom items never reach the
/// engine's decrement branch, so the loader has to take a stack off itself.
unsafe fn consume(entry: &Entry, object: Handle) {
    let fields = FIELDS.get().unwrap();
    let stack = read::<c_int>(fields.stack, object).unwrap_or(0);
    if stack > 1 {
        set(fields.stack, object, stack - 1);
    } else {
        set(fields.stack, object, 0_i32);
        set(fields.prefix, object, 0_u8);
        set(fields.item_type, object, 0_i32);
    }
    if let Some(logs) = &entry.logs {
        let name = entry.name.to_string_lossy();
        let message = format!(
            "Item {name}: consumed, stack {stack} -> {}",
            (stack - 1).max(0)
        );
        crate::write_log(logs.as_ptr(), 0, message.as_ptr(), message.len());
    }
}

// Ammunition is decremented by the native ammo-selection path, while directly
// used items are decremented by the callback below.
fn native_consumable(options: ItemOptions) -> bool {
    options.consumable && options.use_style == 0
}

unsafe extern "C" fn defaults(raw: *mut Item, object: Handle) {
    let entry = &*raw.cast::<Entry>();
    let fields = FIELDS.get().unwrap();
    let o = entry.options;
    for (field, value) in fields.numbers.into_iter().zip([
        o.max_stack,
        o.value,
        o.rarity,
        o.use_ticks,
        o.use_ticks,
        o.heal_life,
        o.heal_mana,
        o.buff_id,
        o.buff_ticks,
        o.melee_damage,
        0,
    ]) {
        set(field, object, value);
    }
    for (field, value) in fields.flags.into_iter().zip([
        o.material,
        native_consumable(o),
        o.potion,
        o.auto_reuse,
        o.melee_damage > 0,
    ]) {
        set(field, object, value);
    }
    set(fields.use_style, object, o.use_style);
    // Vanilla shortswords (Item 946/4707) pair useStyle 3 with holdStyle 2. Without
    // the hold pose the arm animation plays as a normal swing, which reads as the
    // wrong motion for a shortsword.
    if o.use_style == 3 {
        set(fields.hold_style, object, 2_u8);
    }
    set(fields.knockback, object, o.knockback);
    combat::defaults(entry, object);
    player_projectile::set_shot(entry, object);
    ammo_group::defaults(entry, object);
    armor_visual::apply_accessory(entry.accessory_texture.as_deref(), object);
}

unsafe extern "C" fn texture(raw: *mut Item) -> Handle {
    let entry = &*raw.cast::<Entry>();
    armor_visual::prepare_accessory(entry.accessory_texture.as_deref());
    weapon::texture_sheet(entry.width, entry.height, &entry.rgba)
}

unsafe extern "C" fn used(raw: *mut Item, player: Handle, item: Handle) {
    let entry = &*raw.cast::<Entry>();
    let fields = FIELDS.get().unwrap();
    let get = weapon::patchlib_field_get_pointer.unwrap();
    let mode = get(fields.net_mode as Handle, ptr::null_mut()).cast::<c_int>();
    if player.is_null() || mode.is_null() || mode.read_unaligned() != 0 {
        return;
    }
    audio::play(entry.owner.as_ptr(), 2, -1.0, -1.0);
    if entry.options.consumable && !native_consumable(entry.options) && !item.is_null() {
        consume(entry, item);
    }
    if let Some(callback) = entry.on_use {
        let pos = get(fields.position as Handle, player).cast::<[f32; 2]>();
        if !pos.is_null() {
            let [player_x, player_y] = pos.read_unaligned();
            callback(ItemUse {
                item_id: entry.raw.id,
                player_x,
                player_y,
            });
        }
    }
}

pub(super) fn exists(owner: &CStr, name: &CStr) -> bool {
    items()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .is_some_and(|entries| entries.iter().any(|entry| entry.name.as_c_str() == name))
}

pub(super) fn runtime_id(owner: &[u8], name: &CStr) -> Option<c_int> {
    items()
        .lock()
        .unwrap()
        .get(owner)?
        .iter()
        .find(|entry| entry.name.as_c_str() == name && entry.raw.id > 0)
        .map(|entry| entry.raw.id)
}

pub(super) fn localize(values: &mut serde_json::Map<String, serde_json::Value>) {
    for (owner, entries) in items().lock().unwrap().iter() {
        let suffix = format!(
            "{}_{}",
            weapon::LOADER.to_string_lossy(),
            String::from_utf8_lossy(owner)
        );
        for (prefix, tooltip) in [("item_name", false), ("item_tooltip", true)] {
            let object = values
                .entry(format!("{prefix}_{suffix}"))
                .or_insert_with(|| serde_json::json!({}));
            if let Some(object) = object.as_object_mut() {
                for entry in entries {
                    let text = if tooltip {
                        entry.tooltip.as_deref()
                    } else {
                        Some(entry.display.as_str())
                    };
                    if let Some(text) = text {
                        object.insert(
                            entry.name.to_string_lossy().into_owned(),
                            serde_json::Value::String(text.to_owned()),
                        );
                    }
                }
            }
        }
    }
}

/// 该 owner 名下还剩多少物品条目（回滚后应为 0）。
pub(super) fn count(owner: &CStr) -> usize {
    items()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .map_or(0, |entries| entries.len())
}

pub(super) fn remove(owner: &CStr) -> bool {
    combat::remove(owner);
    let Some(mut entries) = items().lock().unwrap().remove(owner.to_bytes()) else {
        return player_projectile::remove(owner);
    };
    entries.retain_mut(|entry| !unsafe {
        weapon::terraria_item_manager_unregister_item.unwrap()(&mut entry.raw)
    });
    if entries.is_empty() {
        player_projectile::remove(owner)
    } else {
        items()
            .lock()
            .unwrap()
            .insert(owner.to_bytes().to_vec(), entries);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ammo_does_not_need_a_direct_use_style() {
        let ammo = ItemOptions {
            consumable: true,
            max_stack: 999,
            ..ItemOptions::default()
        };
        assert!(valid_use(ammo, false));
        assert!(native_consumable(ammo));
        assert!(!native_consumable(ItemOptions {
            use_style: 9,
            ..ammo
        }));
        assert!(!valid_use(ammo, true));
        assert!(!valid_use(
            ItemOptions {
                heal_life: 10,
                ..ammo
            },
            false
        ));
        assert!(valid_use(
            ItemOptions {
                heal_life: 10,
                use_style: 9,
                ..ammo
            },
            false
        ));
    }
}
