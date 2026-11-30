use super::*;
use rustloader_sdk::{BossDash, RawNpcAttack};

type Spawn = unsafe extern "C" fn(
    Handle,
    Vec2,
    Vec2,
    c_int,
    c_int,
    f32,
    c_int,
    f32,
    f32,
    f32,
    Handle,
    Handle,
) -> c_int;

struct Game {
    npcs: usize,
    local_player: usize,
    spawn_source: usize,
    spawn: Spawn,
    position: usize,
    slot: usize,
    active: usize,
    friendly: usize,
    invulnerable: usize,
    life: usize,
    dead: usize,
    width: usize,
    height: usize,
    projectile_ints: [(usize, c_int); 5],
    projectile_flags: [usize; 4],
}

static GAME: OnceLock<Game> = OnceLock::new();

pub(super) struct Dash {
    spec: BossDash,
    damage: usize,
    color: usize,
    velocity: usize,
    collide_x: usize,
    collide_y: usize,
    states: HashMap<c_int, DashState>,
    observed: bool,
}

#[derive(Clone, Copy)]
enum DashState {
    Waiting(c_int),
    Windup {
        ticks: c_int,
        velocity: Vec2,
        color: u32,
    },
    Charging {
        ticks: c_int,
        velocity: Vec2,
        damage: c_int,
    },
}

pub(crate) unsafe extern "C" fn enable_dash(owner: *const c_char, spec: *const BossDash) -> c_int {
    if owner.is_null() || spec.is_null() {
        return INVALID;
    }
    let spec = *spec;
    if !(32.0..=640.0).contains(&spec.range)
        || !(2.0..=24.0).contains(&spec.speed)
        || !(1..=1000).contains(&spec.contact_damage)
        || !(10..=180).contains(&spec.windup_ticks)
        || !(2..=90).contains(&spec.charge_ticks)
        || !(20..=3600).contains(&spec.cooldown_ticks)
    {
        return INVALID;
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(CStr::from_ptr(owner).to_bytes())
        .filter(|entry| entry.npc_registered && entry.data.options.boss)
    else {
        return INVALID;
    };
    if let Err(message) = init_game() {
        entry.data.log(2, message);
        return ERROR;
    }
    let mut dash = entry.data.dash.lock().unwrap();
    if dash.is_some() {
        return INVALID;
    }
    let ty = weapon::patchlib_type_get_type.unwrap();
    let field = weapon::patchlib_type_get_field.unwrap();
    let npc = ty(c"Terraria".as_ptr(), c"NPC".as_ptr());
    let entity = ty(c"Terraria".as_ptr(), c"Entity".as_ptr());
    let [damage, color, collide_x, collide_y] = [c"damage", c"color", c"collideX", c"collideY"]
        .map(|name| field(npc, name.as_ptr()) as usize);
    let velocity = field(entity, c"velocity".as_ptr()) as usize;
    if [damage, color, collide_x, collide_y, velocity].contains(&0) {
        entry
            .data
            .log(2, "missing Boss dash movement or contact damage fields");
        return ERROR;
    }
    *dash = Some(Dash {
        spec,
        damage,
        color,
        velocity,
        collide_x,
        collide_y,
        states: HashMap::new(),
        observed: false,
    });
    OK
}

pub(super) unsafe fn update_dash(data: &Data, npc: Handle) -> bool {
    let mut configured = data.dash.lock().unwrap();
    let Some(dash) = configured.as_mut() else {
        return false;
    };
    let Some(game) = GAME.get() else {
        return false;
    };
    if read::<c_int>(data.net_mode, ptr::null_mut()) != Some(0) {
        return false;
    }
    let Some(slot) = read::<c_int>(game.slot as Handle, npc) else {
        return false;
    };
    let state = dash
        .states
        .get(&slot)
        .copied()
        .unwrap_or(DashState::Waiting(dash.spec.cooldown_ticks));
    let moving = match state {
        DashState::Waiting(ticks) if ticks > 0 => {
            dash.states.insert(slot, DashState::Waiting(ticks - 1));
            false
        }
        DashState::Waiting(_) => {
            let Some(velocity) = dash_direction(game, npc, dash.spec) else {
                dash.states.insert(slot, DashState::Waiting(10));
                return false;
            };
            let Some(color) = read::<u32>(dash.color as Handle, npc) else {
                return false;
            };
            dash.states.insert(
                slot,
                DashState::Windup {
                    ticks: dash.spec.windup_ticks,
                    velocity,
                    color,
                },
            );
            set(
                dash.color as Handle,
                npc,
                u32::from_le_bytes([255, 90, 75, 255]),
            );
            set(dash.velocity as Handle, npc, Vec2 { x: 0.0, y: 0.0 });
            true
        }
        DashState::Windup {
            ticks,
            velocity,
            color,
        } if ticks > 1 => {
            dash.states.insert(
                slot,
                DashState::Windup {
                    ticks: ticks - 1,
                    velocity,
                    color,
                },
            );
            set(
                dash.color as Handle,
                npc,
                u32::from_le_bytes([255, 90, 75, 255]),
            );
            set(dash.velocity as Handle, npc, Vec2 { x: 0.0, y: 0.0 });
            true
        }
        DashState::Windup {
            velocity, color, ..
        } => {
            set(dash.color as Handle, npc, color);
            let Some(damage) = read::<c_int>(dash.damage as Handle, npc) else {
                dash.states
                    .insert(slot, DashState::Waiting(dash.spec.cooldown_ticks));
                return false;
            };
            dash.states.insert(
                slot,
                DashState::Charging {
                    ticks: dash.spec.charge_ticks,
                    velocity,
                    damage,
                },
            );
            if !dash.observed {
                dash.observed = true;
                data.log(
                    0,
                    &format!(
                        "Boss dash started: contact damage {}",
                        dash.spec.contact_damage
                    ),
                );
            }
            set(dash.damage as Handle, npc, dash.spec.contact_damage);
            set(dash.velocity as Handle, npc, velocity);
            true
        }
        DashState::Charging {
            ticks,
            velocity,
            damage,
        } => {
            let blocked = (velocity.x.abs() > 1.0
                && read::<bool>(dash.collide_x as Handle, npc) == Some(true))
                || (velocity.y.abs() > 1.0
                    && read::<bool>(dash.collide_y as Handle, npc) == Some(true));
            if ticks > 1 && !blocked {
                dash.states.insert(
                    slot,
                    DashState::Charging {
                        ticks: ticks - 1,
                        velocity,
                        damage,
                    },
                );
                set(dash.damage as Handle, npc, dash.spec.contact_damage);
                set(dash.velocity as Handle, npc, velocity);
            } else {
                dash.states
                    .insert(slot, DashState::Waiting(dash.spec.cooldown_ticks));
                set(dash.damage as Handle, npc, damage);
                set(
                    dash.velocity as Handle,
                    npc,
                    Vec2 {
                        x: velocity.x * 0.2,
                        y: velocity.y * 0.2,
                    },
                );
            }
            true
        }
    };
    moving
}

unsafe fn dash_direction(game: &Game, npc: Handle, spec: BossDash) -> Option<Vec2> {
    let player: Handle = call_static(game.local_player)?;
    if player.is_null() || read::<bool>(game.dead as Handle, player)? {
        return None;
    }
    let origin = center(game, npc)?;
    let target = center(game, player)?;
    let (x, y) = (target.x - origin.x, target.y - origin.y);
    let distance = x.hypot(y);
    if !(32.0..=spec.range).contains(&distance) {
        return None;
    }
    let scale = spec.speed / distance;
    Some(Vec2 {
        x: x * scale,
        y: y * scale,
    })
}

#[repr(C)]
pub(super) struct Attack {
    projectile: weapon::Projectile,
    _name: CString,
    pixels: Vec<u8>,
    logs: CString,
    friendly: bool,
    damage: c_int,
    speed: f32,
    range: f32,
    interval: c_int,
    enraged_interval: c_int,
    shots: c_int,
    spread: f32,
    cooldown: HashMap<c_int, c_int>,
    fired: bool,
    hit: AtomicBool,
}

pub(crate) unsafe extern "C" fn enable(owner: *const c_char, spec: *const RawNpcAttack) -> c_int {
    if owner.is_null() || spec.is_null() {
        return INVALID;
    }
    let spec = &*spec;
    if spec.pixels.is_null()
        || !(1..=1000).contains(&spec.damage)
        || !(1.0..=24.0).contains(&spec.speed)
        || !(32.0..=640.0).contains(&spec.range)
        || !(10..=3600).contains(&spec.interval_ticks)
        || !(10..=3600).contains(&spec.enraged_interval_ticks)
        || !(1..=7).contains(&spec.shots)
        || !(0.0..=45.0).contains(&spec.spread_degrees)
    {
        return INVALID;
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(CStr::from_ptr(owner).to_bytes())
        .filter(|entry| entry.npc_registered)
    else {
        return INVALID;
    };
    let data = &entry.data;
    let mut attack = data.attack.lock().unwrap();
    if attack.is_some() {
        return INVALID;
    }
    if let Err(message) = init_game() {
        data.log(2, message);
        return ERROR;
    }
    let name = CString::new(format!("{}Attack", data.name.to_string_lossy())).unwrap();
    let mut new = Box::new(Attack {
        projectile: weapon::Projectile::npc_attack(
            &data.owner,
            &name,
            defaults,
            texture,
            hit_npc,
            hit_player,
        ),
        _name: name,
        pixels: weapon::pixels(std::slice::from_raw_parts(spec.pixels, 12 * 12 * 4), 12),
        logs: data.logs.clone(),
        friendly: data.options.town,
        damage: spec.damage,
        speed: spec.speed,
        range: spec.range,
        interval: spec.interval_ticks,
        enraged_interval: spec.enraged_interval_ticks,
        shots: spec.shots,
        spread: spec.spread_degrees.to_radians(),
        cooldown: HashMap::new(),
        fired: false,
        hit: AtomicBool::new(false),
    });
    if !weapon::terraria_projectile_manager_register_projectile.unwrap()(&mut new.projectile) {
        data.log(2, "TEFKernel rejected the NPC attack projectile");
        return ERROR;
    }
    *attack = Some(new);
    OK
}

unsafe fn init_game() -> Result<(), &'static str> {
    if GAME.get().is_some() {
        return Ok(());
    }
    let ty = weapon::patchlib_type_get_type.ok_or("missing NPC attack type lookup")?;
    let field = weapon::patchlib_type_get_field.ok_or("missing NPC attack field lookup")?;
    let method = weapon::patchlib_type_get_method_by_param_count
        .ok_or("missing NPC attack method lookup")?;
    let pointer = patchlib_method_get_pointer.ok_or("missing NPC attack native pointer API")?;
    weapon::patchlib_method_invoke_args.ok_or("missing NPC attack invoke API")?;
    weapon::terraria_projectile_manager_register_projectile
        .ok_or("missing projectile registration API")?;
    weapon::terraria_projectile_manager_unregister_projectile
        .ok_or("missing projectile cleanup API")?;
    patchlib_array_length.ok_or("missing NPC target array length API")?;
    patchlib_array_at.ok_or("missing NPC target array access API")?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (main, npc, player, entity, projectile) = (
        class(c"Main"),
        class(c"NPC"),
        class(c"Player"),
        class(c"Entity"),
        class(c"Projectile"),
    );
    if [main, npc, player, entity, projectile].contains(&ptr::null_mut()) {
        return Err("missing NPC attack game classes");
    }
    let spawn = method(projectile, c"NewProjectile".as_ptr(), 11);
    if spawn.is_null() {
        return Err("missing PE NewProjectile overload");
    }
    let spawn = pointer(spawn);
    if spawn.is_null() {
        return Err("missing native projectile spawn entry point");
    }
    let game = Game {
        npcs: field(main, c"npc".as_ptr()) as usize,
        local_player: method(main, c"get_LocalPlayer".as_ptr(), 0) as usize,
        spawn_source: method(npc, c"GetSpawnSourceForProjectileNPC".as_ptr(), 0) as usize,
        spawn: std::mem::transmute::<Handle, Spawn>(spawn),
        position: field(entity, c"position".as_ptr()) as usize,
        slot: field(entity, c"whoAmI".as_ptr()) as usize,
        active: field(npc, c"active".as_ptr()) as usize,
        friendly: field(npc, c"friendly".as_ptr()) as usize,
        invulnerable: field(npc, c"dontTakeDamage".as_ptr()) as usize,
        life: field(npc, c"life".as_ptr()) as usize,
        dead: field(player, c"dead".as_ptr()) as usize,
        width: field(entity, c"width".as_ptr()) as usize,
        height: field(entity, c"height".as_ptr()) as usize,
        projectile_ints: [
            (field(entity, c"width".as_ptr()) as usize, 12),
            (field(entity, c"height".as_ptr()) as usize, 12),
            (field(projectile, c"penetrate".as_ptr()) as usize, 1),
            (field(projectile, c"timeLeft".as_ptr()) as usize, 100),
            (field(projectile, c"aiStyle".as_ptr()) as usize, 0),
        ],
        projectile_flags: [c"friendly", c"hostile", c"tileCollide", c"npcProj"]
            .map(|name| field(projectile, name.as_ptr()) as usize),
    };
    if [
        game.npcs,
        game.local_player,
        game.spawn_source,
        game.position,
        game.slot,
        game.active,
        game.friendly,
        game.invulnerable,
        game.life,
        game.dead,
        game.width,
        game.height,
    ]
    .contains(&0)
        || game.projectile_ints.iter().any(|(field, _)| *field == 0)
        || game.projectile_flags.contains(&0)
    {
        return Err("missing NPC targeting or projectile fields");
    }
    let _ = GAME.set(game);
    Ok(())
}

unsafe extern "C" fn defaults(raw: *mut weapon::Projectile, object: Handle) {
    let Some(game) = GAME.get() else {
        return;
    };
    let friendly = (*raw.cast::<Attack>()).friendly;
    for (field, value) in game.projectile_ints {
        set(field as Handle, object, value);
    }
    for (field, value) in game
        .projectile_flags
        .into_iter()
        .zip([friendly, !friendly, true, friendly])
    {
        set(field as Handle, object, value);
    }
}

unsafe extern "C" fn texture(raw: *mut weapon::Projectile) -> Handle {
    weapon::texture(12, &(&*raw.cast::<Attack>()).pixels)
}

unsafe extern "C" fn hit_npc(
    raw: *mut weapon::Projectile,
    _: Handle,
    _: Handle,
    damage: c_int,
    _: c_int,
    _: bool,
) {
    report_hit(raw, "hostile NPC", damage);
}

extern "C" fn hit_player(
    raw: *mut weapon::Projectile,
    _: Handle,
    _: Handle,
    damage: c_int,
    _: c_int,
    _: bool,
    _: bool,
) {
    unsafe { report_hit(raw, "player", damage) };
}

unsafe fn report_hit(raw: *mut weapon::Projectile, target: &str, damage: c_int) {
    let attack = &*raw.cast::<Attack>();
    if damage > 0 && !attack.hit.swap(true, Ordering::Relaxed) {
        let message = format!("Custom NPC attack hit {target}: damage {damage}");
        crate::write_log(attack.logs.as_ptr(), 0, message.as_ptr(), message.len());
    }
}

pub(super) unsafe fn reset_instance(data: &Data, npc: Handle) {
    if let Some(game) = GAME.get() {
        if let Some(slot) = read::<c_int>(game.slot as Handle, npc) {
            if let Some(attack) = data.attack.lock().unwrap().as_mut() {
                attack.cooldown.remove(&slot);
            }
            if let Some(dash) = data.dash.lock().unwrap().as_mut() {
                dash.states.remove(&slot);
            }
        }
    }
}

pub(super) fn reset_world(data: &Data) {
    if let Some(attack) = data.attack.lock().unwrap().as_mut() {
        attack.cooldown.clear();
        attack.fired = false;
        attack.hit.store(false, Ordering::Relaxed);
    }
    if let Some(dash) = data.dash.lock().unwrap().as_mut() {
        dash.states.clear();
        dash.observed = false;
    }
}

pub(super) fn remove(data: &Data) -> bool {
    let mut attack = data.attack.lock().unwrap();
    if let Some(registered) = attack.as_mut() {
        if !unsafe {
            weapon::terraria_projectile_manager_unregister_projectile.unwrap()(
                &mut registered.projectile,
            )
        } {
            return false;
        }
        *attack = None;
    }
    true
}

struct ShotPlan {
    projectile: c_int,
    friendly: bool,
    damage: c_int,
    speed: f32,
    range: f32,
    shots: c_int,
    spread: f32,
}

pub(super) unsafe fn update(data: &Data, npc: Handle) {
    let Some(game) = GAME.get() else {
        return;
    };
    let Some(slot) = read::<c_int>(game.slot as Handle, npc) else {
        return;
    };
    let plan = {
        let mut attack = data.attack.lock().unwrap();
        let Some(attack) = attack.as_mut() else {
            return;
        };
        if attack.projectile.id <= 0 || read::<c_int>(data.net_mode, ptr::null_mut()) != Some(0) {
            return;
        }
        let timer = attack.cooldown.entry(slot).or_insert(30);
        *timer -= 1;
        if *timer > 0 {
            return;
        }
        *timer = 10;
        ShotPlan {
            projectile: attack.projectile.id,
            friendly: attack.friendly,
            damage: attack.damage,
            speed: attack.speed,
            range: attack.range,
            shots: attack.shots,
            spread: attack.spread,
        }
    };
    let Some(fired) = fire(game, &plan, npc) else {
        return;
    };
    let enraged = data.options.boss
        && read::<c_int>(data.health, npc)
            .zip(read::<c_int>(data.health_max, npc))
            .is_some_and(|(life, maximum)| life <= maximum / 2);
    if let Some(attack) = data.attack.lock().unwrap().as_mut() {
        attack.cooldown.insert(
            slot,
            if enraged {
                attack.enraged_interval
            } else {
                attack.interval
            },
        );
        if !attack.fired {
            attack.fired = true;
            data.log(
                0,
                &format!(
                    "Custom NPC attack fired {fired} projectile(s): type {}",
                    plan.projectile
                ),
            );
        }
    }
}

unsafe fn fire(game: &Game, attack: &ShotPlan, npc: Handle) -> Option<c_int> {
    let start = center(game, npc)?;
    let player: Handle = call_static(game.local_player)?;
    if player.is_null() || read::<bool>(game.dead as Handle, player)? {
        return None;
    }
    let target = if attack.friendly {
        nearest_enemy(game, npc, start, attack.range)?
    } else {
        center(game, player)?
    };
    let dx = target.x - start.x;
    let dy = target.y - start.y;
    let distance_sq = dx * dx + dy * dy;
    if !(1.0..=attack.range * attack.range).contains(&distance_sq) {
        return None;
    }
    let source = call_object(game.spawn_source, npc, ptr::null_mut())?;
    let owner = read::<c_int>(game.slot as Handle, player)?;
    let angle = dy.atan2(dx);
    let mut fired = 0;
    for index in 0..attack.shots {
        let angle = angle + (index as f32 - (attack.shots - 1) as f32 * 0.5) * attack.spread;
        let (sin, cos) = angle.sin_cos();
        let velocity = Vec2 {
            x: cos * attack.speed,
            y: sin * attack.speed,
        };
        let slot = (game.spawn)(
            source,
            start,
            velocity,
            attack.projectile,
            attack.damage,
            1.0,
            owner,
            0.0,
            0.0,
            0.0,
            ptr::null_mut(),
            ptr::null_mut(),
        );
        if (0..1000).contains(&slot) {
            fired += 1;
        }
    }
    (fired > 0).then_some(fired)
}

unsafe fn center(game: &Game, object: Handle) -> Option<Vec2> {
    let mut position = read::<Vec2>(game.position as Handle, object)?;
    position.x += read::<c_int>(game.width as Handle, object)? as f32 * 0.5;
    position.y += read::<c_int>(game.height as Handle, object)? as f32 * 0.5;
    Some(position)
}

unsafe fn nearest_enemy(game: &Game, npc: Handle, start: Vec2, range: f32) -> Option<Vec2> {
    let array = read::<Handle>(game.npcs as Handle, ptr::null_mut())?;
    if array.is_null() {
        return None;
    }
    let mut nearest = None;
    let mut best = range * range;
    for index in 0..patchlib_array_length?(array).min(200) {
        let mut candidate: Handle = ptr::null_mut();
        if !patchlib_array_at?(array, index, ptr::from_mut(&mut candidate).cast())
            || candidate.is_null()
            || candidate == npc
            || read::<bool>(game.active as Handle, candidate) != Some(true)
            || read::<bool>(game.friendly as Handle, candidate) != Some(false)
            || read::<bool>(game.invulnerable as Handle, candidate) != Some(false)
            || read::<c_int>(game.life as Handle, candidate).unwrap_or(0) <= 0
        {
            continue;
        }
        let Some(target) = center(game, candidate) else {
            continue;
        };
        let dx = target.x - start.x;
        let dy = target.y - start.y;
        let squared = dx * dx + dy * dy;
        if squared < best {
            best = squared;
            nearest = Some(target);
        }
    }
    nearest
}
