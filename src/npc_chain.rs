use super::*;
use rustloader_sdk::{BossPart, NpcVector, RawNpcChain};

struct Game {
    npcs: usize,
    slot: usize,
    kind: usize,
    active: usize,
    position: usize,
    velocity: usize,
    width: usize,
    height: usize,
    direction: usize,
    rotation: usize,
    gravity: usize,
    tile_collide: usize,
    real_life: usize,
    life: usize,
    life_max: usize,
    invulnerable: usize,
    damage: usize,
    player: usize,
    dead: usize,
    time_left: usize,
}

static GAME: OnceLock<Game> = OnceLock::new();
static STATE: OnceLock<Mutex<State>> = OnceLock::new();

pub(super) struct Config {
    owner: CString,
    count: c_int,
    spacing: f32,
    shared: bool,
}

pub(super) struct Part {
    package: CString,
    offset: NpcVector,
    attached: bool,
}

#[derive(Clone, Copy)]
struct Member {
    entity: Entity,
    head: Entity,
    offset: NpcVector,
    attached: bool,
    enraged: bool,
    maximum: c_int,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Entity {
    slot: c_int,
    object: usize,
    generation: u64,
    kind: c_int,
}

#[derive(Clone, Copy)]
struct Segment {
    entity: Entity,
    head: Entity,
    previous: Entity,
    spacing: f32,
    shared: bool,
}

#[derive(Default)]
struct State {
    generations: HashMap<usize, u64>,
    heads: HashMap<c_int, Entity>,
    segments: HashMap<c_int, Segment>,
    members: HashMap<c_int, Member>,
    groups: HashMap<Entity, (Vec<Member>, bool, bool)>,
    independent_segments: HashMap<Entity, Vec<(Entity, c_int)>>,
    head_maximums: HashMap<Entity, c_int>,
    segment_health: HashMap<Entity, c_int>,
    linked_bar_health: Option<(Entity, c_int, c_int, c_int)>,
}

pub(crate) unsafe extern "C" fn enable_parts(
    owner: *const c_char,
    parts: *const BossPart,
    count: usize,
) -> c_int {
    if owner.is_null() || parts.is_null() || !(1..=8).contains(&count) {
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
    let mut config = Vec::with_capacity(count);
    for part in std::slice::from_raw_parts(parts, count) {
        if part.package_ptr().is_null()
            || !(-640.0..=640.0).contains(&part.offset.x)
            || !(-640.0..=640.0).contains(&part.offset.y)
        {
            return INVALID;
        }
        let package = CStr::from_ptr(part.package_ptr());
        if package.is_empty() || package == owner {
            return INVALID;
        }
        config.push(Part {
            package: package.to_owned(),
            offset: part.offset,
            attached: part.attached,
        });
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(owner.to_bytes())
        .filter(|entry| entry.npc_registered && entry.data.options.boss)
    else {
        return INVALID;
    };
    if unsafe { init() }.is_err() {
        return ERROR;
    }
    if entry.data.parts.set(config).is_ok() {
        OK
    } else {
        INVALID
    }
}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

pub(crate) unsafe extern "C" fn enable(owner: *const c_char, raw: *const RawNpcChain) -> c_int {
    if owner.is_null() || raw.is_null() {
        return INVALID;
    }
    let raw = &*raw;
    if raw.segment_mod.is_null()
        || !(1..=12).contains(&raw.segments)
        || !(12.0..=96.0).contains(&raw.spacing)
        || !(0..=1).contains(&raw.health)
    {
        return INVALID;
    }
    let (owner, segment) = (CStr::from_ptr(owner), CStr::from_ptr(raw.segment_mod));
    if segment.is_empty() || segment == owner {
        return INVALID;
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(owner.to_bytes())
        .filter(|entry| entry.npc_registered && entry.data.options.boss)
    else {
        return INVALID;
    };
    if let Err(message) = init() {
        entry.data.log(2, message);
        return ERROR;
    }
    if entry
        .data
        .chain
        .set(Config {
            owner: segment.to_owned(),
            count: raw.segments,
            spacing: raw.spacing,
            shared: raw.health == 1,
        })
        .is_ok()
    {
        OK
    } else {
        INVALID
    }
}

unsafe fn init() -> Result<(), &'static str> {
    if GAME.get().is_some() {
        return Ok(());
    }
    let ty = weapon::patchlib_type_get_type.ok_or("missing body chain type lookup")?;
    let field = weapon::patchlib_type_get_field.ok_or("missing body chain field lookup")?;
    patchlib_array_length.ok_or("missing body chain NPC array length API")?;
    patchlib_array_at.ok_or("missing body chain NPC array read API")?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let player = class(c"Player");
    let find =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing Boss target lookup API")?;
    let (main, npc, entity) = (class(c"Main"), class(c"NPC"), class(c"Entity"));
    if [main, npc, entity, player].contains(&ptr::null_mut()) {
        return Err("missing body chain game types");
    }
    let get = |class, name: &CStr| field(class, name.as_ptr()) as usize;
    let game = Game {
        npcs: get(main, c"npc"),
        slot: get(entity, c"whoAmI"),
        kind: get(npc, c"type"),
        active: get(npc, c"active"),
        position: get(entity, c"position"),
        velocity: get(entity, c"velocity"),
        width: get(entity, c"width"),
        height: get(entity, c"height"),
        direction: get(entity, c"direction"),
        rotation: get(npc, c"rotation"),
        gravity: get(npc, c"noGravity"),
        tile_collide: get(npc, c"noTileCollide"),
        real_life: get(npc, c"realLife"),
        life: get(npc, c"life"),
        life_max: get(npc, c"lifeMax"),
        invulnerable: get(npc, c"dontTakeDamage"),
        damage: get(npc, c"damage"),
        player: find(main, c"get_LocalPlayer".as_ptr(), 0) as usize,
        dead: get(player, c"dead"),
        time_left: get(npc, c"timeLeft"),
    };
    if [
        game.npcs,
        game.slot,
        game.kind,
        game.active,
        game.position,
        game.velocity,
        game.width,
        game.height,
        game.direction,
        game.rotation,
        game.gravity,
        game.tile_collide,
        game.real_life,
        game.life,
        game.life_max,
        game.invulnerable,
        game.damage,
        game.player,
        game.dead,
        game.time_left,
    ]
    .contains(&0)
    {
        return Err("missing body chain movement or health fields");
    }
    let _ = GAME.set(game);
    Ok(())
}

pub(super) fn reset_world() {
    *state().lock().unwrap() = State::default();
}

pub(super) fn new_instance(object: Handle) {
    if GAME.get().is_some() && !object.is_null() {
        let mut state = state().lock().unwrap();
        state
            .members
            .retain(|_, member| member.entity.object != object as usize);
        let linked_heads: Vec<_> = state
            .members
            .values()
            .filter(|m| !m.attached)
            .map(|m| m.head)
            .collect();
        state
            .groups
            .retain(|entity, _| entity.object != object as usize || linked_heads.contains(entity));
        state
            .independent_segments
            .retain(|entity, _| entity.object != object as usize);
        state
            .head_maximums
            .retain(|entity, _| entity.object != object as usize || linked_heads.contains(entity));
        state
            .segment_health
            .retain(|entity, _| entity.object != object as usize);
        let generation = state.generations.entry(object as usize).or_default();
        *generation = generation.wrapping_add(1);
    }
}

unsafe fn identify(game: &Game, object: Handle) -> Option<Entity> {
    let slot = read::<c_int>(game.slot as Handle, object)?;
    let kind = read::<c_int>(game.kind as Handle, object)?;
    let object = object as usize;
    let generation = state()
        .lock()
        .unwrap()
        .generations
        .get(&object)
        .copied()
        .unwrap_or(0);
    Some(Entity {
        slot,
        object,
        generation,
        kind,
    })
}

unsafe fn from_slot(game: &Game, slot: c_int) -> Option<Handle> {
    let array = read::<Handle>(game.npcs as Handle, ptr::null_mut())?;
    let slot = usize::try_from(slot).ok()?;
    if array.is_null() || slot >= patchlib_array_length?(array) {
        return None;
    }
    let mut npc: Handle = ptr::null_mut();
    (patchlib_array_at?(array, slot, ptr::from_mut(&mut npc).cast()) && !npc.is_null())
        .then_some(npc)
}

unsafe fn live(game: &Game, id: Entity) -> Option<Handle> {
    let object = from_slot(game, id.slot)?;
    (identify(game, object)? == id
        && read::<bool>(game.active as Handle, object) == Some(true)
        && read::<c_int>(game.life as Handle, object).unwrap_or(0) > 0)
        .then_some(object)
}

pub(super) unsafe fn update(data: &Data, object: Handle) -> bool {
    let Some(game) = GAME.get() else {
        return false;
    };
    if object.is_null() || read::<c_int>(data.net_mode, ptr::null_mut()) != Some(0) {
        return false;
    }
    let Some(entity) = identify(game, object) else {
        return false;
    };
    if update_member(game, data, object, entity) {
        return true;
    }
    if let Some(parts) = data.parts.get() {
        update_group(game, data, object, entity, parts);
    }
    let attached = state().lock().unwrap().segments.get(&entity.slot).copied();
    if let Some(segment) = attached {
        if segment.entity == entity {
            report_segment_health(game, data, object, segment);
            update_segment(game, object, segment);
            return true;
        }
        state().lock().unwrap().segments.remove(&entity.slot);
    }
    if let Some(config) = data.chain.get() {
        let already_spawned = state().lock().unwrap().heads.get(&entity.slot) == Some(&entity);
        if !already_spawned {
            spawn_segments(game, data, object, entity, config);
        }
    }
    false
}

unsafe fn update_member(game: &Game, data: &Data, object: Handle, entity: Entity) -> bool {
    let member = state().lock().unwrap().members.get(&entity.slot).copied();
    let Some(member) = member else {
        return false;
    };
    if member.entity != entity {
        state().lock().unwrap().members.remove(&entity.slot);
        return false;
    }
    let head = live(game, member.head);
    if member.attached {
        let Some(head) = head else {
            set(game.active as Handle, object, false);
            state().lock().unwrap().members.remove(&entity.slot);
            return true;
        };
        if let (Some(h), Some(p), Some(current)) = (
            center(game, head),
            center(game, object),
            read::<Vec2>(game.position as Handle, object),
        ) {
            set(
                game.position as Handle,
                object,
                Vec2 {
                    x: current.x + (h.x + member.offset.x - p.x) * 0.65,
                    y: current.y + (h.y + member.offset.y - p.y) * 0.65,
                },
            );
            set(game.gravity as Handle, object, true);
            set(game.tile_collide as Handle, object, true);
            set(game.velocity as Handle, object, Vec2 { x: 0.0, y: 0.0 });
        }
        set(game.real_life as Handle, object, -1_i32);
        return true;
    }
    if head.is_none() && !member.enraged {
        if let Some(current) = state().lock().unwrap().members.get_mut(&entity.slot) {
            current.enraged = true;
        }
        data.log(0, "Linked Boss member entered survivor phase");
    }
    if head.is_none() {
        boost_survivor(game, data, object);
    }
    false
}

unsafe fn report_segment_health(game: &Game, data: &Data, object: Handle, segment: Segment) {
    if segment.shared {
        return;
    }
    let Some(hp) = read::<c_int>(game.life as Handle, object) else {
        return;
    };
    let max = read::<c_int>(game.life_max as Handle, object).unwrap_or(0);
    let old = state()
        .lock()
        .unwrap()
        .segment_health
        .insert(segment.entity, hp);
    if hp < old.unwrap_or(max) {
        data.log(
            0,
            &format!(
                "Independent body segment {} HP {hp}/{max}",
                segment.entity.slot
            ),
        );
    }
}

unsafe fn boost_survivor(game: &Game, data: &Data, object: Handle) {
    if let Some(player) = call_static::<Handle>(game.player).filter(|p| !p.is_null()) {
        if read::<bool>(game.dead as Handle, player) == Some(false) {
            if let Some((target, start)) = center(game, player).zip(center(game, object)) {
                let dx = (start.x - target.x) / 220.0;
                let dy = (start.y - target.y) / 120.0;
                let angle = if dx.hypot(dy) < 0.01 {
                    -std::f32::consts::FRAC_PI_2
                } else {
                    dy.atan2(dx)
                } + 0.12;
                let delta = Vec2 {
                    x: target.x + angle.cos() * 220.0 - start.x,
                    y: target.y + angle.sin() * 120.0 - start.y,
                };
                set(game.gravity as Handle, object, true);
                if delta.x.hypot(delta.y) < 1600.0 {
                    let remaining = read::<c_int>(game.time_left as Handle, object).unwrap_or(0);
                    set(game.time_left as Handle, object, remaining.max(120));
                }
                set(
                    game.velocity as Handle,
                    object,
                    Vec2 {
                        x: (delta.x * 0.09).clamp(-10.0, 10.0),
                        y: (delta.y * 0.07).clamp(-7.0, 7.0),
                    },
                );
            }
        }
    }
    if let Some((_, damage)) = data
        .npc_fields
        .iter()
        .find(|(field, _)| *field as usize == game.damage)
    {
        set(game.damage as Handle, object, damage.saturating_mul(3) / 2);
    }
}

unsafe fn update_group(game: &Game, data: &Data, object: Handle, head: Entity, parts: &[Part]) {
    let group = state().lock().unwrap().groups.get(&head).cloned();
    if let Some((members, shield, enraged)) = group {
        let active_parts = members
            .iter()
            .filter(|part| part.attached && live(game, part.entity).is_some())
            .count();
        if shield {
            set(game.invulnerable as Handle, object, active_parts > 0);
        }
        if members.iter().any(|part| !part.attached)
            && !members
                .iter()
                .any(|part| !part.attached && live(game, part.entity).is_some())
        {
            boost_survivor(game, data, object);
            if !enraged {
                if let Some(group) = state().lock().unwrap().groups.get_mut(&head) {
                    group.2 = true;
                }
                data.log(0, "Linked Boss leader entered survivor phase");
            }
        }
        return;
    }
    let targets = {
        let registry = entries().lock().unwrap();
        parts
            .iter()
            .map(|part| {
                registry
                    .get(part.package.to_bytes())
                    .filter(|entry| entry.npc_registered && !entry.data.options.town)
                    .map(|entry| entry.npc.raw.id)
                    .filter(|id| *id > 0)
            })
            .collect::<Option<Vec<_>>>()
    };
    let Some(targets) = targets else {
        return;
    };
    let Some(origin) = center(game, object) else {
        return;
    };
    state()
        .lock()
        .unwrap()
        .groups
        .insert(head, (Vec::new(), false, false));
    state().lock().unwrap().head_maximums.insert(
        head,
        read::<c_int>(game.life_max as Handle, object).unwrap_or(0),
    );
    let mut members = Vec::new();
    for (part, id) in parts.iter().zip(targets) {
        let slot = terraria_npc_manager_spawn.unwrap()(
            id,
            (origin.x + part.offset.x).max(16.0),
            (origin.y + part.offset.y).max(16.0),
        );
        let Some(body) = from_slot(game, slot) else {
            continue;
        };
        let Some(entity) = identify(game, body).filter(|entity| entity.kind == id) else {
            continue;
        };
        let member = Member {
            entity,
            head,
            offset: part.offset,
            attached: part.attached,
            enraged: false,
            maximum: read::<c_int>(game.life_max as Handle, body).unwrap_or(0),
        };
        state().lock().unwrap().members.insert(slot, member);
        members.push(member);
    }
    let shield = members.iter().any(|member| member.attached);
    if shield {
        set(game.invulnerable as Handle, object, true);
    }
    data.log(
        0,
        &format!(
            "Boss encounter spawned {}/{} independent parts",
            members.len(),
            parts.len()
        ),
    );
    state()
        .lock()
        .unwrap()
        .groups
        .insert(head, (members, shield, false));
}

unsafe fn spawn_segments(game: &Game, data: &Data, object: Handle, head: Entity, config: &Config) {
    let id = entries()
        .lock()
        .unwrap()
        .get(config.owner.to_bytes())
        .filter(|entry| {
            entry.npc_registered && !entry.data.options.town && !entry.data.options.boss
        })
        .map(|entry| entry.npc.raw.id);
    let Some(id) = id.filter(|id| *id > 0) else {
        return;
    };
    let Some(start) = center(game, object) else {
        return;
    };
    let direction = if read::<c_int>(game.direction as Handle, object) == Some(-1) {
        -1.0
    } else {
        1.0
    };
    state().lock().unwrap().heads.insert(head.slot, head);
    let mut previous = head;
    let mut spawned = 0;
    for index in 1..=config.count {
        let slot = terraria_npc_manager_spawn.unwrap()(
            id,
            (start.x - direction * config.spacing * index as f32).max(16.0),
            start.y,
        );
        let Some(body) = from_slot(game, slot) else {
            break;
        };
        let Some(entity) =
            identify(game, body).filter(|entity| entity.kind == id && entity.slot == slot)
        else {
            break;
        };
        let segment = Segment {
            entity,
            head,
            previous,
            spacing: config.spacing,
            shared: config.shared,
        };
        state()
            .lock()
            .unwrap()
            .segments
            .insert(entity.slot, segment);
        update_segment(game, body, segment);
        if !config.shared {
            state()
                .lock()
                .unwrap()
                .independent_segments
                .entry(head)
                .or_default()
                .push((
                    entity,
                    read::<c_int>(game.life_max as Handle, body).unwrap_or(0),
                ));
        }
        previous = entity;
        spawned += 1;
    }
    data.log(
        if spawned == config.count { 0 } else { 2 },
        &format!(
            "Boss body chain spawned {spawned}/{} segments, shared health {}",
            config.count, config.shared
        ),
    );
}

unsafe fn update_segment(game: &Game, object: Handle, segment: Segment) {
    let Some(head) = live(game, segment.head) else {
        set(game.real_life as Handle, object, -1_i32);
        set(game.active as Handle, object, false);
        state()
            .lock()
            .unwrap()
            .segments
            .remove(&segment.entity.slot);
        return;
    };
    let anchor = live(game, segment.previous).unwrap_or(head);
    let (Some(anchor), Some(current)) = (center(game, anchor), center(game, object)) else {
        return;
    };
    let (dx, dy) = (anchor.x - current.x, anchor.y - current.y);
    let distance = dx.hypot(dy);
    if distance.is_finite() && distance > 0.01 {
        let correction =
            ((distance - segment.spacing) / distance) * if distance > 192.0 { 1.0 } else { 0.62 };
        if let Some(position) = read::<Vec2>(game.position as Handle, object) {
            set(
                game.position as Handle,
                object,
                Vec2 {
                    x: position.x + dx * correction,
                    y: position.y + dy * correction,
                },
            );
        }
        set(game.rotation as Handle, object, dy.atan2(dx));
    }
    set(game.velocity as Handle, object, Vec2 { x: 0.0, y: 0.0 });
    set(game.gravity as Handle, object, true);
    set(game.tile_collide as Handle, object, true);
    set(
        game.real_life as Handle,
        object,
        if segment.shared {
            segment.head.slot
        } else {
            -1
        },
    );
    if segment.shared {
        if let Some(life) = read::<c_int>(game.life as Handle, head) {
            set(game.life as Handle, object, life);
        }
        if let Some(maximum) = read::<c_int>(game.life_max as Handle, head) {
            set(game.life_max as Handle, object, maximum);
        }
    }
}

unsafe fn center(game: &Game, object: Handle) -> Option<Vec2> {
    let position = read::<Vec2>(game.position as Handle, object)?;
    Some(Vec2 {
        x: position.x + read::<c_int>(game.width as Handle, object)? as f32 * 0.5,
        y: position.y + read::<c_int>(game.height as Handle, object)? as f32 * 0.5,
    })
}

struct Bar {
    current: usize,
    common: usize,
    info: usize,
    cache: usize,
}
static BAR: OnceLock<Bar> = OnceLock::new();

pub(crate) unsafe extern "C" fn enable_bar(owner: *const c_char, mode: c_int) -> c_int {
    if owner.is_null() || !(0..=1).contains(&mode) {
        return INVALID;
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(CStr::from_ptr(owner).to_bytes())
        .filter(|entry| entry.npc_registered && entry.data.options.boss)
    else {
        return INVALID;
    };
    if let Err(message) = init().and_then(|_| install_bar()) {
        entry.data.log(2, message);
        return ERROR;
    }
    if entry.data.health_bar.set(mode == 1).is_ok() {
        OK
    } else {
        INVALID
    }
}

unsafe fn install_bar() -> Result<(), &'static str> {
    let mut hooks = HOUSING_HOOKS.lock().unwrap();
    if hooks[24].is_some() {
        return Ok(());
    }
    let ty = weapon::patchlib_type_get_type.ok_or("missing Boss bar type lookup")?;
    let field = weapon::patchlib_type_get_field.ok_or("missing Boss bar field lookup")?;
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing Boss bar method lookup")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing Boss bar hook API")?;
    let type_of = |name: &CStr| {
        ty(
            c"Terraria.GameContent.UI.BigProgressBar".as_ptr(),
            name.as_ptr(),
        )
    };
    let (system, common) = (
        type_of(c"BigProgressBarSystem"),
        type_of(c"CommonBossBigProgressBar"),
    );
    if [system, common].contains(&ptr::null_mut()) {
        return Err("missing PE Boss progress bar classes");
    }
    let bar = Bar {
        current: field(system, c"_currentBar".as_ptr()) as usize,
        common: field(system, c"_bossBar".as_ptr()) as usize,
        info: field(system, c"_info".as_ptr()) as usize,
        cache: field(common, c"_cache".as_ptr()) as usize,
    };
    let draw = method(system, c"Draw".as_ptr(), 1);
    if [bar.current, bar.common, bar.info, bar.cache].contains(&0) || draw.is_null() {
        return Err("missing PE Boss progress bar draw fields");
    }
    let _ = BAR.set(bar);
    let hook = install(draw, Some(update_bar), None);
    if hook < 0 {
        return Err("could not attach to the Boss progress bar");
    }
    hooks[24] = Some(hook);
    Ok(())
}

extern "C" fn update_bar(system: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe { set_bar_health(system) };
    false
}

unsafe fn set_bar_health(system: Handle) -> Option<()> {
    if system.is_null() {
        return None;
    }
    let (game, bar) = (GAME.get()?, BAR.get()?);
    let current = read::<Handle>(bar.current as Handle, system)?;
    if current.is_null() || read::<Handle>(bar.common as Handle, system)? != current {
        return None;
    }
    let info = address::<c_int>(bar.info as Handle, system);
    if info.is_null() {
        return None;
    }
    let slot = info.read_unaligned();
    let tracked = identify(game, from_slot(game, slot)?)?;
    let (head, members, segments, head_max) = {
        let state = state().lock().unwrap();
        let head = state
            .members
            .get(&slot)
            .filter(|member| member.entity == tracked)
            .map_or(tracked, |member| member.head);
        (
            head,
            state
                .groups
                .get(&head)
                .map(|group| group.0.clone())
                .unwrap_or_default(),
            state
                .independent_segments
                .get(&head)
                .cloned()
                .unwrap_or_default(),
            state.head_maximums.get(&head).copied(),
        )
    };
    let aggregate = {
        let registry = entries().lock().unwrap();
        let entry = registry
            .values()
            .find(|entry| entry.npc_registered && entry.npc.raw.id == head.kind)?;
        *entry.data.health_bar.get()?
    };
    let (mut life, mut max) = hp(
        game,
        if aggregate { head } else { tracked },
        head_max.unwrap_or(0),
    );
    if aggregate {
        if slot != head.slot
            && members.iter().any(|part| !part.attached)
            && live(game, head).is_some()
        {
            info.write_unaligned(head.slot);
        }
        for (part, maximum) in members
            .iter()
            .map(|part| (part.entity, part.maximum))
            .chain(segments)
        {
            let (current, part_max) = hp(game, part, maximum);
            life = life.saturating_add(current);
            max = max.saturating_add(part_max);
        }
    }
    if max <= 0 {
        return None;
    }
    let cache = address::<f32>(bar.cache as Handle, current);
    if cache.is_null() {
        return None;
    }
    cache.write_unaligned(life.clamp(0, max) as f32);
    cache.add(1).write_unaligned(max as f32);
    if aggregate && members.iter().any(|part| !part.attached) {
        let current = (head, info.read_unaligned(), life, max);
        let previous = state().lock().unwrap().linked_bar_health.replace(current);
        if previous != Some(current) {
            let registry = entries().lock().unwrap();
            if let Some(entry) = registry
                .values()
                .find(|entry| entry.npc_registered && entry.npc.raw.id == head.kind)
            {
                entry.data.log(
                    0,
                    &format!("Linked Boss HUD: slot {}, HP {life}/{max}", current.1),
                );
            }
        }
    }
    Some(())
}

unsafe fn hp(game: &Game, entity: Entity, fallback_max: c_int) -> (c_int, c_int) {
    if let Some(object) = live(game, entity) {
        (
            read::<c_int>(game.life as Handle, object).unwrap_or(0),
            read::<c_int>(game.life_max as Handle, object).unwrap_or(fallback_max),
        )
    } else {
        (0, fallback_max)
    }
}
