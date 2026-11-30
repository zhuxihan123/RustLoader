use super::*;
use rustloader_sdk::RawTownPreference;

#[no_mangle]
pub(super) static mut patchlib_list_get_array: Option<unsafe extern "C" fn(Handle) -> Handle> =
    None;
#[no_mangle]
pub(super) static mut patchlib_string_cstr: Option<unsafe extern "C" fn(Handle) -> *mut c_char> =
    None;

extern "C" {
    fn free(value: Handle);
}

type Nearby = unsafe extern "C" fn(Handle, Handle, *mut c_int, *mut c_int, Handle) -> Handle;
type Name = unsafe extern "C" fn(c_int, Handle) -> Handle;

pub(super) const BIOMES: [(&CStr, &str); 8] = [
    (c"get_ShoppingZone_Forest", "森林"),
    (c"get_ZoneSnow", "雪地"),
    (c"get_ZoneDesert", "沙漠"),
    (c"get_ZoneJungle", "丛林"),
    (c"get_ZoneBeach", "海洋"),
    (c"get_ShoppingZone_BelowSurface", "地下"),
    (c"get_ZoneHallow", "神圣之地"),
    (c"get_ZoneGlowshroom", "发光蘑菇地"),
];

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Npc(c_int),
    Mod(CString),
    Biome(usize),
}

#[derive(Clone)]
pub(super) struct Preference {
    target: Target,
    affection: c_int,
}

struct Game {
    price: usize,
    report: usize,
    kind: usize,
    zones: [usize; 8],
    nearby: Nearby,
    name: Name,
}

static GAME: OnceLock<Game> = OnceLock::new();

pub(crate) unsafe extern "C" fn enable(
    owner: *const c_char,
    rules: *const RawTownPreference,
    count: usize,
) -> c_int {
    if owner.is_null() || rules.is_null() || !(1..=32).contains(&count) {
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
    let mut preferences: Vec<Preference> = Vec::with_capacity(count);
    for rule in std::slice::from_raw_parts(rules, count) {
        if !matches!(rule.affection, -100 | -50 | 50 | 100) {
            return INVALID;
        }
        let target = match rule.kind {
            0 if rule.target > 0 => Target::Npc(rule.target),
            1 if !rule.owner.is_null() => {
                let target = CStr::from_ptr(rule.owner);
                if target.is_empty() || target == owner {
                    return INVALID;
                }
                Target::Mod(target.to_owned())
            }
            2 if (0..BIOMES.len() as c_int).contains(&rule.target) => {
                Target::Biome(rule.target as usize)
            }
            _ => return INVALID,
        };
        if preferences.iter().any(|existing| existing.target == target) {
            return INVALID;
        }
        preferences.push(Preference {
            target,
            affection: rule.affection,
        });
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(owner.to_bytes())
        .filter(|entry| entry.npc_registered && entry.data.options.town)
    else {
        return INVALID;
    };
    if let Err(message) = install() {
        entry.data.log(2, message);
        return ERROR;
    }
    *entry.data.preferences.lock().unwrap() = preferences;
    OK
}

unsafe fn install() -> Result<(), &'static str> {
    let mut hooks = HOUSING_HOOKS.lock().unwrap();
    if hooks[21].is_some() {
        return Ok(());
    }
    let ty = weapon::patchlib_type_get_type.ok_or("missing mood type lookup")?;
    let field = weapon::patchlib_type_get_field.ok_or("missing mood field lookup")?;
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing mood method lookup")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing mood hook API")?;
    let pointer = patchlib_method_get_pointer.ok_or("missing mood native pointer API")?;
    patchlib_field_set_value.ok_or("missing mood report setter")?;
    patchlib_list_get_array.ok_or("missing native neighbor list access")?;
    patchlib_array_at.ok_or("missing native neighbor array access")?;
    patchlib_array_length.ok_or("missing native neighbor array length")?;
    patchlib_string_cstr.ok_or("missing native mood string reader")?;
    patchlib_string_create.ok_or("missing native mood string creation")?;
    let helper = ty(c"Terraria.GameContent".as_ptr(), c"ShopHelper".as_ptr());
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (player, npc, lang) = (class(c"Player"), class(c"NPC"), class(c"Lang"));
    if [helper, player, npc, lang].contains(&ptr::null_mut()) {
        return Err("missing Terraria PE mood classes");
    }
    let target = method(helper, c"ProcessMood".as_ptr(), 2);
    let nearby = method(helper, c"GetNearbyResidentNPCs".as_ptr(), 3);
    let name = method(lang, c"GetNPCNameValue".as_ptr(), 1);
    if [target, nearby, name].contains(&ptr::null_mut()) {
        return Err("missing Terraria PE mood methods");
    }
    let (nearby, name) = (pointer(nearby), pointer(name));
    if nearby.is_null() || name.is_null() {
        return Err("missing native mood entry points");
    }
    let game = Game {
        price: field(helper, c"_currentPriceAdjustment".as_ptr()) as usize,
        report: field(helper, c"_currentHappiness".as_ptr()) as usize,
        kind: field(npc, c"type".as_ptr()) as usize,
        zones: BIOMES.map(|(name, _)| method(player, name.as_ptr(), 0) as usize),
        nearby: std::mem::transmute::<Handle, Nearby>(nearby),
        name: std::mem::transmute::<Handle, Name>(name),
    };
    if [game.price, game.report, game.kind].contains(&0) || game.zones.contains(&0) {
        return Err("missing original mood fields or biome checks");
    }
    let _ = GAME.set(game);
    let hook = install(target, None, Some(apply_preferences));
    if hook < 0 {
        return Err("could not attach to the original happiness calculation");
    }
    hooks[21] = Some(hook);
    Ok(())
}

extern "C" fn apply_preferences(helper: Handle, args: *mut Handle, _: Handle, _: *const c_void) {
    unsafe { apply(helper, args) };
}

unsafe fn apply(helper: Handle, args: *mut Handle) -> Option<()> {
    if helper.is_null() || args.is_null() {
        return None;
    }
    let game = GAME.get()?;
    let [player, npc] = args.cast::<[Handle; 2]>().read_unaligned();
    if player.is_null() || npc.is_null() {
        return None;
    }
    let player = player.cast::<Handle>().read_unaligned();
    let npc = npc.cast::<Handle>().read_unaligned();
    if player.is_null() || npc.is_null() {
        return None;
    }
    let (preferences, mod_targets) = {
        let registry = entries().lock().unwrap();
        let entry = registry.values().find(|entry| town_entry(entry, npc))?;
        let preferences = entry.data.preferences.lock().unwrap().clone();
        if preferences.is_empty() {
            return None;
        }
        let mod_targets = preferences
            .iter()
            .filter_map(|rule| {
                let Target::Mod(owner) = &rule.target else {
                    return None;
                };
                let target = registry.get(owner.to_bytes())?;
                (target.npc_registered && target.npc.raw.id > 0).then(|| {
                    (
                        owner.clone(),
                        (target.npc.raw.id, target.data.display.clone()),
                    )
                })
            })
            .collect::<HashMap<_, _>>();
        (preferences, mod_targets)
    };
    let original = read::<f32>(game.price as Handle, helper)?;
    if !original.is_finite() || original <= 0.0 {
        return None;
    }
    let mut matches = Vec::new();
    let mut active_biome = None;
    let nearby = nearby_types(game, helper, npc);
    for preference in preferences {
        let affection = preference.affection;
        match preference.target {
            Target::Npc(id) if nearby.contains(&id) => {
                let name = read_string((game.name)(id, ptr::null_mut()))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| format!("NPC {id}"));
                matches.push((affection, name));
            }
            Target::Mod(owner) => {
                if let Some((id, name)) = mod_targets
                    .get(&owner)
                    .filter(|(id, _)| nearby.contains(id))
                {
                    if *id > 0 {
                        matches.push((affection, name.clone()));
                    }
                }
            }
            Target::Biome(index) => {
                let mut inside = false;
                let checked = weapon::patchlib_method_invoke_args?(
                    game.zones[index] as Handle,
                    player,
                    ptr::from_mut(&mut inside).cast(),
                    ptr::null_mut(),
                );
                if checked && inside && active_biome.is_none_or(|(best, _)| affection > best) {
                    active_biome = Some((affection, BIOMES[index].1));
                }
            }
            _ => {}
        }
    }
    matches.extend(active_biome.map(|(level, name)| (level, name.to_owned())));
    if matches.is_empty() {
        return None;
    }
    let mut price = original;
    let mut text = read::<Handle>(game.report as Handle, helper)
        .and_then(|report| read_string(report))
        .filter(|report| !report.contains("TownNPCMood_"))
        .unwrap_or_default();
    for (affection, name) in matches {
        let (multiplier, verb) = match affection {
            100 => (0.88, "很喜欢"),
            50 => (0.94, "喜欢"),
            -50 => (1.06, "不喜欢"),
            -100 => (1.12, "讨厌"),
            _ => continue,
        };
        price *= multiplier;
        text.push_str(&format!("我{verb}{name}。"));
    }
    // The original maximum commonly represents a mandatory housing or biome penalty.
    if original < 1.5 {
        set(
            game.price as Handle,
            helper,
            (price.clamp(0.75, 1.5) * 100.0).round_ties_even() / 100.0,
        );
    }
    let message = CString::new(text).ok()?;
    let mut report = patchlib_string_create?(message.as_ptr());
    if !report.is_null() {
        patchlib_field_set_value?(
            game.report as Handle,
            helper,
            ptr::from_mut(&mut report).cast(),
        );
    }
    Some(())
}

unsafe fn nearby_types(game: &Game, helper: Handle, npc: Handle) -> Vec<c_int> {
    let (mut house, mut village) = (0, 0);
    let list = (game.nearby)(helper, npc, &mut house, &mut village, ptr::null_mut());
    if list.is_null() || house <= 0 {
        return Vec::new();
    }
    let array = patchlib_list_get_array.unwrap()(list);
    if array.is_null() {
        return Vec::new();
    }
    let at = patchlib_array_at.unwrap();
    (0..patchlib_array_length.unwrap()(array).min(house as usize))
        .filter_map(|index| {
            let mut neighbor: Handle = ptr::null_mut();
            if !at(array, index, ptr::from_mut(&mut neighbor).cast()) || neighbor.is_null() {
                return None;
            }
            read::<c_int>(game.kind as Handle, neighbor)
        })
        .collect()
}

pub(super) unsafe fn read_string(value: Handle) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let value = patchlib_string_cstr?(value);
    if value.is_null() {
        return None;
    }
    let text = CStr::from_ptr(value).to_string_lossy().into_owned();
    free(value.cast());
    Some(text)
}
