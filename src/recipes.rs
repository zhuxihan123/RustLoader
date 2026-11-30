use crate::{c_char, c_int, CStr, CString, ERROR, INVALID, OK};
use rustloader_sdk::{Ingredient, RawItemIngredient};
use std::sync::Mutex;

type Callback = extern "C" fn();

// TEFKernel fills these exported function pointer slots at load time.
#[no_mangle]
static mut terraria_recipe_manager_register_callback: Option<unsafe extern "C" fn(Callback)> = None;
#[no_mangle]
static mut terraria_recipe_manager_unregister_callback: Option<
    unsafe extern "C" fn(Callback) -> bool,
> = None;
#[no_mangle]
static mut terraria_recipe_set_result: Option<unsafe extern "C" fn(c_int, c_int)> = None;
#[no_mangle]
static mut terraria_recipe_set_material: Option<unsafe extern "C" fn(*const c_int, c_int)> = None;
#[no_mangle]
static mut terraria_recipe_set_station: Option<unsafe extern "C" fn(c_int)> = None;
#[no_mangle]
static mut terraria_recipe_add: Option<unsafe extern "C" fn()> = None;

#[derive(Clone)]
enum ItemKey {
    Id(c_int),
    Name(CString),
}

#[derive(Clone)]
struct Recipe {
    result: ItemKey,
    count: c_int,
    materials: Vec<(ItemKey, c_int)>,
    station: c_int,
}

struct State {
    hook_registered: bool,
    pending: Option<(Vec<u8>, Vec<Recipe>)>,
    recipes: Vec<(Vec<u8>, Vec<Recipe>)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    hook_registered: false,
    pending: None,
    recipes: Vec::new(),
});

pub(super) struct Pending;

pub(super) fn begin(id: &CStr) -> Pending {
    STATE.lock().unwrap().pending = Some((id.to_bytes().to_vec(), Vec::new()));
    Pending
}

impl Pending {
    pub(super) fn commit(self) {
        let mut state = STATE.lock().unwrap();
        if let Some(entry) = state.pending.take() {
            state.recipes.push(entry);
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        STATE.lock().unwrap().pending = None;
    }
}

/// 该 owner 已提交的配方条数（回滚后应为 0）。
pub(super) fn count(id: &CStr) -> usize {
    STATE
        .lock()
        .unwrap()
        .recipes
        .iter()
        .filter(|(owner, _)| owner == id.to_bytes())
        .count()
}

/// 该 owner 尚在事务里、未提交的配方条数。
pub(super) fn pending_count(id: &CStr) -> usize {
    STATE
        .lock()
        .unwrap()
        .pending
        .as_ref()
        .filter(|(owner, _)| owner == id.to_bytes())
        .map_or(0, |(_, recipes)| recipes.len())
}

pub(super) fn remove(id: &CStr) {
    STATE
        .lock()
        .unwrap()
        .recipes
        .retain(|(owner, _)| owner != id.to_bytes());
}

pub(super) unsafe extern "C" fn queue(
    id: *const c_char,
    result: c_int,
    count: c_int,
    ingredients: *const Ingredient,
    len: usize,
    station: c_int,
) -> c_int {
    if id.is_null() || result <= 0 || ingredients.is_null() || !(1..=15).contains(&len) {
        return INVALID;
    }
    let ingredients = std::slice::from_raw_parts(ingredients, len);
    if ingredients.iter().any(|i| i.item <= 0 || i.count <= 0) {
        return INVALID;
    }
    let materials = ingredients
        .iter()
        .map(|i| (ItemKey::Id(i.item), i.count))
        .collect();
    queue_result(
        CStr::from_ptr(id),
        ItemKey::Id(result),
        count,
        materials,
        station,
    )
}

pub(super) unsafe extern "C" fn queue_item(
    id: *const c_char,
    name: *const c_char,
    count: c_int,
    ingredients: *const RawItemIngredient,
    len: usize,
    station: c_int,
) -> c_int {
    if id.is_null() || name.is_null() || ingredients.is_null() || !(1..=15).contains(&len) {
        return INVALID;
    }
    let (id, name) = (CStr::from_ptr(id), CStr::from_ptr(name));
    if !crate::items::exists(id, name) {
        return INVALID;
    }
    let mut materials = Vec::with_capacity(len);
    for ingredient in std::slice::from_raw_parts(ingredients, len) {
        if ingredient.count <= 0 {
            return INVALID;
        }
        let key = if ingredient.name.is_null() {
            if ingredient.item <= 0 {
                return INVALID;
            }
            ItemKey::Id(ingredient.item)
        } else {
            let name = CStr::from_ptr(ingredient.name);
            if !crate::items::exists(id, name) {
                return INVALID;
            }
            ItemKey::Name(name.to_owned())
        };
        materials.push((key, ingredient.count));
    }
    queue_result(
        id,
        ItemKey::Name(name.to_owned()),
        count,
        materials,
        station,
    )
}

fn queue_result(
    id: &CStr,
    result: ItemKey,
    count: c_int,
    materials: Vec<(ItemKey, c_int)>,
    station: c_int,
) -> c_int {
    if count <= 0 || station < -1 {
        return INVALID;
    }
    if !enable() {
        return ERROR;
    }
    let mut state = STATE.lock().unwrap();
    let Some((owner, pending)) = state.pending.as_mut() else {
        return ERROR;
    };
    if owner != id.to_bytes() {
        return ERROR;
    }
    pending.push(Recipe {
        result,
        count,
        materials,
        station,
    });
    OK
}

pub(super) fn enable() -> bool {
    let (Some(register), Some(_), Some(_), Some(_), Some(_), Some(_)) = (unsafe {
        (
            terraria_recipe_manager_register_callback,
            terraria_recipe_manager_unregister_callback,
            terraria_recipe_set_result,
            terraria_recipe_set_material,
            terraria_recipe_set_station,
            terraria_recipe_add,
        )
    }) else {
        return false;
    };
    let mut state = STATE.lock().unwrap();
    if !state.hook_registered {
        state.hook_registered = true;
        drop(state);
        unsafe { register(apply) };
    }
    true
}

fn resolve(owner: &[u8], item: &ItemKey) -> Option<c_int> {
    match item {
        ItemKey::Id(id) => Some(*id),
        ItemKey::Name(name) => crate::items::runtime_id(owner, name),
    }
}

extern "C" fn apply() {
    let recipes = STATE.lock().unwrap().recipes.clone();
    unsafe {
        let (Some(result), Some(material), Some(station), Some(add)) = (
            terraria_recipe_set_result,
            terraria_recipe_set_material,
            terraria_recipe_set_station,
            terraria_recipe_add,
        ) else {
            return;
        };
        for (owner, recipe) in recipes
            .iter()
            .flat_map(|(owner, recipes)| recipes.iter().map(move |recipe| (owner, recipe)))
        {
            let Some(output) = resolve(owner, &recipe.result) else {
                continue;
            };
            let mut materials = Vec::with_capacity(recipe.materials.len() * 2);
            for (key, count) in &recipe.materials {
                let Some(id) = resolve(owner, key) else {
                    break;
                };
                materials.extend([id, *count]);
            }
            if materials.len() != recipe.materials.len() * 2 {
                continue;
            }
            result(output, recipe.count);
            material(materials.as_ptr(), recipe.materials.len() as c_int);
            station(recipe.station);
            add();
        }
        let weapons = crate::weapon::recipe_results()
            .into_iter()
            .map(|id| (id, 10));
        let summons = crate::npc::recipe_results().into_iter().map(|id| (id, 5));
        for (id, wood) in weapons.chain(summons) {
            result(id, 1);
            material([9, wood].as_ptr(), 1);
            station(-1);
            add();
        }
    }
}

pub(super) fn shutdown() -> c_int {
    let registered = STATE.lock().unwrap().hook_registered;
    if registered {
        let Some(unregister) = (unsafe { terraria_recipe_manager_unregister_callback }) else {
            return ERROR;
        };
        if !unsafe { unregister(apply) } {
            return ERROR;
        }
        STATE.lock().unwrap().hook_registered = false;
    }
    OK
}
