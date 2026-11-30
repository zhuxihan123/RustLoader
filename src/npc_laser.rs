use super::*;
use rustloader_sdk::{BeamLine, BossLaser};

type DrawLine = unsafe extern "C" fn(Handle, Vec2, Vec2, u32, u32, f32, Handle);
type Intersects = unsafe extern "C" fn(Vec2, Vec2, Vec2, Vec2, f32, *mut f32, Handle) -> bool;
type DeathReason = unsafe extern "C" fn(c_int, Handle) -> Handle;
type Hurt = unsafe extern "C" fn(
    Handle,
    Handle,
    c_int,
    c_int,
    bool,
    bool,
    bool,
    c_int,
    bool,
    Handle,
) -> f64;

struct Game {
    slot: usize,
    position: usize,
    width: usize,
    height: usize,
    active: usize,
    dead: usize,
    player: usize,
    line: DrawLine,
    intersects: Intersects,
    reason: DeathReason,
    hurt: Hurt,
}

static GAME: OnceLock<Game> = OnceLock::new();

#[derive(Clone, Copy)]
struct Beam {
    start: Vec2,
    end: Vec2,
    width: f32,
    warning: bool,
    damage: c_int,
}

struct Instance {
    object: usize,
    wait: c_int,
    beam: Option<Beam>,
    grid: Vec<Beam>,
    anchor: Vec2,
    tick: c_int,
    angle: f32,
    hit_wait: c_int,
}

pub(super) struct Laser {
    spec: BossLaser,
    pattern: Vec<BeamLine>,
    instances: HashMap<c_int, Instance>,
    reported_hit: bool,
    reported_draw: bool,
}

pub(crate) unsafe extern "C" fn enable(owner: *const c_char, spec: *const BossLaser) -> c_int {
    if owner.is_null() || spec.is_null() {
        return INVALID;
    }
    let spec = *spec;
    if !(64.0..=1200.0).contains(&spec.length)
        || !(2.0..=48.0).contains(&spec.width)
        || !(0.0..=180.0).contains(&spec.sweep_degrees)
        || !(1..=1000).contains(&spec.damage)
        || !(10..=240).contains(&spec.windup_ticks)
        || !(2..=240).contains(&spec.active_ticks)
        || !(20..=3600).contains(&spec.cooldown_ticks)
        || !(1..=100).contains(&spec.at_or_below_health_percent)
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
    if let Err(message) = install() {
        entry.data.log(2, message);
        return ERROR;
    }
    let mut laser = entry.data.laser.lock().unwrap();
    if laser.is_some() {
        return INVALID;
    }
    *laser = Some(Laser {
        spec,
        pattern: Vec::new(),
        instances: HashMap::new(),
        reported_hit: false,
        reported_draw: false,
    });
    OK
}

unsafe fn install() -> Result<(), &'static str> {
    let mut hooks = HOUSING_HOOKS.lock().unwrap();
    if hooks[23].is_some() {
        return Ok(());
    }
    let ty = weapon::patchlib_type_get_type.ok_or("missing beam type lookup")?;
    let field = weapon::patchlib_type_get_field.ok_or("missing beam field lookup")?;
    let method =
        weapon::patchlib_type_get_method_by_param_count.ok_or("missing beam method lookup")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing beam draw hook API")?;
    let pointer = patchlib_method_get_pointer.ok_or("missing beam native pointer API")?;
    patchlib_array_at.ok_or("missing beam NPC array access")?;
    patchlib_array_length.ok_or("missing beam NPC array length")?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (main, player, npc, entity, collision, utils) = (
        class(c"Main"),
        class(c"Player"),
        class(c"NPC"),
        class(c"Entity"),
        class(c"Collision"),
        class(c"Utils"),
    );
    let reason = ty(
        c"Terraria.DataStructures".as_ptr(),
        c"PlayerDeathReason".as_ptr(),
    );
    if [main, player, npc, entity, collision, utils, reason].contains(&ptr::null_mut()) {
        return Err("missing native beam rendering or damage classes");
    }
    let native = |class, name: &CStr, count| {
        let method = method(class, name.as_ptr(), count);
        if method.is_null() {
            ptr::null_mut()
        } else {
            pointer(method)
        }
    };
    let line = native(utils, c"DrawLine", 6);
    let intersects = native(collision, c"CheckAABBvLineCollision", 6);
    let reason = native(reason, c"ByNPC", 1);
    let hurt = native(player, c"Hurt", 8);
    let draw = method(main, c"DrawNPCDirect".as_ptr(), 4);
    if [line, intersects, reason, hurt, draw].contains(&ptr::null_mut()) {
        return Err("missing native beam line rendering or damage methods");
    }
    let get = |class, name: &CStr| field(class, name.as_ptr()) as usize;
    let game = Game {
        slot: get(entity, c"whoAmI"),
        position: get(entity, c"position"),
        width: get(entity, c"width"),
        height: get(entity, c"height"),
        active: get(npc, c"active"),
        dead: get(player, c"dead"),
        player: method(main, c"get_LocalPlayer".as_ptr(), 0) as usize,
        line: std::mem::transmute::<Handle, DrawLine>(line),
        intersects: std::mem::transmute::<Handle, Intersects>(intersects),
        reason: std::mem::transmute::<Handle, DeathReason>(reason),
        hurt: std::mem::transmute::<Handle, Hurt>(hurt),
    };
    if [
        game.slot,
        game.position,
        game.width,
        game.height,
        game.active,
        game.dead,
        game.player,
    ]
    .contains(&0)
    {
        return Err("missing native beam rendering or collision fields");
    }
    let _ = GAME.set(game);
    let hook = install(draw, Some(draw_laser), None);
    if hook < 0 {
        return Err("could not install beam drawing callback");
    }
    hooks[23] = Some(hook);
    Ok(())
}

pub(super) unsafe fn reset_instance(data: &Data, npc: Handle) {
    if let Some(slot) = GAME
        .get()
        .and_then(|game| read::<c_int>(game.slot as Handle, npc))
    {
        if let Some(laser) = data.laser.lock().unwrap().as_mut() {
            laser.instances.remove(&slot);
        }
    }
}

pub(super) fn reset_world(data: &Data) {
    if let Some(laser) = data.laser.lock().unwrap().as_mut() {
        laser.instances.clear();
        laser.reported_hit = false;
        laser.reported_draw = false;
    }
}

pub(super) unsafe fn update(data: &Data, npc: Handle) {
    let Some(game) = GAME.get() else {
        return;
    };
    let mut configured = data.laser.lock().unwrap();
    let Some(laser) = configured.as_mut() else {
        return;
    };
    if read::<c_int>(data.net_mode, ptr::null_mut()) != Some(0) {
        return;
    }
    let Some(slot) = read::<c_int>(game.slot as Handle, npc) else {
        return;
    };
    let spec = laser.spec;
    let instance = laser.instances.entry(slot).or_insert_with(|| Instance {
        object: npc as usize,
        wait: 30,
        beam: None,
        grid: Vec::new(),
        anchor: Vec2 { x: 0.0, y: 0.0 },
        tick: 0,
        angle: 0.0,
        hit_wait: 0,
    });
    if instance.object != npc as usize {
        return;
    }
    let previous = instance.beam.as_slice().iter().chain(&instance.grid);
    let had_beam = previous.clone().next().is_some();
    let was_firing = previous.clone().any(|beam| !beam.warning);
    let had_warning = previous.clone().any(|beam| beam.warning);
    let beams = if laser.pattern.is_empty() {
        next_beam(game, data, npc, spec, instance);
        instance.beam.as_slice()
    } else {
        tick_pattern(game, spec, &laser.pattern, instance);
        instance.grid.as_slice()
    };
    if let Some((position, _)) = bounds(game, npc) {
        let firing = beams.iter().any(|beam| !beam.warning);
        let warning = beams.iter().any(|beam| beam.warning);
        for (triggered, cue) in [
            (
                warning && !had_warning,
                rustloader_sdk::SoundCue::LaserWindup,
            ),
            (firing && !was_firing, rustloader_sdk::SoundCue::LaserFire),
            (
                had_beam && beams.is_empty(),
                rustloader_sdk::SoundCue::LaserEnd,
            ),
        ] {
            if triggered {
                crate::audio::play(data.owner.as_ptr(), cue as c_int, position.x, position.y);
            }
        }
    }
    if instance.hit_wait > 0 || beams.is_empty() {
        return;
    }
    let Some(player): Option<Handle> = call_static(game.player) else {
        return;
    };
    if player.is_null() || read::<bool>(game.dead as Handle, player) != Some(false) {
        return;
    }
    let Some((position, size)) = bounds(game, player) else {
        return;
    };
    let Some(beam) = beams
        .iter()
        .filter(|beam| {
            !beam.warning
                && (game.intersects)(
                    position,
                    size,
                    beam.start,
                    beam.end,
                    beam.width,
                    &mut 0.0,
                    ptr::null_mut(),
                )
        })
        .max_by_key(|beam| beam.damage)
        .copied()
    else {
        return;
    };
    instance.hit_wait = 15;
    drop(configured);
    let reason = (game.reason)(slot, ptr::null_mut());
    if reason.is_null() {
        return;
    }
    let direction = if position.x >= beam.start.x { 1 } else { -1 };
    let damage = (game.hurt)(
        player,
        reason,
        beam.damage,
        direction,
        false,
        false,
        false,
        -1,
        true,
        ptr::null_mut(),
    );
    if damage > 0.0 {
        crate::audio::play(
            data.owner.as_ptr(),
            rustloader_sdk::SoundCue::LaserHit as c_int,
            position.x,
            position.y,
        );
        if let Some(laser) = data.laser.lock().unwrap().as_mut() {
            if !laser.reported_hit {
                laser.reported_hit = true;
                data.log(0, &format!("Boss laser hit the player: damage {damage:.0}"));
            }
        }
    }
}

unsafe fn next_beam(
    game: &Game,
    data: &Data,
    npc: Handle,
    spec: BossLaser,
    instance: &mut Instance,
) -> Option<Beam> {
    let (origin, size) = bounds(game, npc)?;
    let start = Vec2 {
        x: origin.x + size.x * 0.5,
        y: origin.y + size.y * 0.5,
    };
    if instance.tick == 0 {
        instance.beam = None;
        let (life, maximum) = (
            read::<c_int>(data.health, npc)?,
            read::<c_int>(data.health_max, npc)?,
        );
        if i64::from(life) * 100 > i64::from(maximum) * i64::from(spec.at_or_below_health_percent) {
            return None;
        }
        if instance.wait > 0 {
            instance.wait -= 1;
            return None;
        }
        let player: Handle = call_static(game.player)?;
        if player.is_null() || read::<bool>(game.dead as Handle, player)? {
            return None;
        }
        let (position, size) = bounds(game, player)?;
        let dx = position.x + size.x * 0.5 - start.x;
        let dy = position.y + size.y * 0.5 - start.y;
        if dx.hypot(dy) > spec.length {
            instance.wait = 15;
            return None;
        }
        instance.angle = dy.atan2(dx);
        instance.tick = 1;
    }
    let elapsed = instance.tick - spec.windup_ticks;
    let warning = elapsed <= 0;
    let sweep = spec.sweep_degrees.to_radians();
    let progress = (elapsed.max(0) as f32 / spec.active_ticks as f32).clamp(0.0, 1.0);
    let angle = instance.angle + (progress - 0.5) * sweep;
    let (sin, cos) = angle.sin_cos();
    let beam = Beam {
        start,
        end: Vec2 {
            x: start.x + cos * spec.length,
            y: start.y + sin * spec.length,
        },
        width: spec.width,
        warning,
        damage: spec.damage,
    };
    instance.beam = Some(beam);
    instance.hit_wait = (instance.hit_wait - 1).max(0);
    instance.tick += 1;
    if elapsed >= spec.active_ticks {
        instance.tick = 0;
        instance.wait = spec.cooldown_ticks;
    }
    Some(beam)
}

unsafe fn bounds(game: &Game, object: Handle) -> Option<(Vec2, Vec2)> {
    Some((
        read(game.position as Handle, object)?,
        Vec2 {
            x: read::<c_int>(game.width as Handle, object)? as f32,
            y: read::<c_int>(game.height as Handle, object)? as f32,
        },
    ))
}

extern "C" fn draw_laser(_: Handle, args: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe { render_laser(args) };
    false
}

unsafe fn render_laser(args: *mut Handle) -> Option<()> {
    let game = GAME.get()?;
    if args.is_null() {
        return None;
    }
    let [batch, npc, _, _] = args.cast::<[Handle; 4]>().read_unaligned();
    if [batch, npc].contains(&ptr::null_mut()) {
        return None;
    }
    let batch = batch.cast::<Handle>().read_unaligned();
    let npc = npc.cast::<Handle>().read_unaligned();
    if batch.is_null() || npc.is_null() || read::<bool>(game.active as Handle, npc) != Some(true) {
        return None;
    }
    let slot = read::<c_int>(game.slot as Handle, npc)?;
    let (beams, log) = {
        let registry = entries().lock().unwrap();
        let entry = registry.values().find(|entry| {
            entry.npc_registered
                && entry.data.options.boss
                && read::<c_int>(entry.data.npc_type, npc) == Some(entry.npc.raw.id)
        })?;
        let mut laser = entry.data.laser.lock().unwrap();
        let laser = laser.as_mut()?;
        let instance = laser
            .instances
            .get(&slot)
            .filter(|instance| instance.object == npc as usize)?;
        let beams = if laser.pattern.is_empty() {
            instance.beam.as_slice()
        } else {
            &instance.grid
        };
        if beams.is_empty() {
            return None;
        }
        let log = if beams.iter().any(|beam| !beam.warning) && !laser.reported_draw {
            laser.reported_draw = true;
            Some(entry.data.logs.clone())
        } else {
            None
        };
        (beams.to_vec(), log)
    };

    for beam in beams {
        // Terraria.Utils.DrawLine converts world coordinates to screen coordinates.
        let (start, end) = (beam.start, beam.end);
        let color = |rgba| u32::from_le_bytes(rgba);
        if beam.warning {
            let warning = color([200, 100, 40, 210]);
            (game.line)(batch, start, end, warning, warning, 3.0, ptr::null_mut());
        } else {
            let outer = color([255, 50, 70, 255]);
            let core = color([255, 236, 220, 255]);
            (game.line)(batch, start, end, outer, outer, beam.width, ptr::null_mut());
            (game.line)(
                batch,
                start,
                end,
                core,
                core,
                beam.width * 0.5,
                ptr::null_mut(),
            );
        }
    }
    if let Some(log) = log {
        let message = b"Boss laser submitted a continuous beam through the NPC renderer";
        crate::write_log(log.as_ptr(), 0, message.as_ptr(), message.len());
    }
    Some(())
}

pub(crate) unsafe extern "C" fn enable_pattern(
    owner: *const c_char,
    lines: *const BeamLine,
    count: usize,
    cooldown: c_int,
) -> c_int {
    if owner.is_null()
        || lines.is_null()
        || !(1..=16).contains(&count)
        || !(20..=3600).contains(&cooldown)
    {
        return INVALID;
    }
    let lines = std::slice::from_raw_parts(lines, count);
    if lines.iter().any(|line| {
        ![line.start.x, line.start.y, line.end.x, line.end.y]
            .into_iter()
            .all(|coord| (-1200.0..=1200.0).contains(&coord))
            || (line.end.x - line.start.x).hypot(line.end.y - line.start.y) < 8.0
            || !(2.0..=48.0).contains(&line.width)
            || !(1..=1000).contains(&line.damage)
            || !(0..=300).contains(&line.delay_ticks)
            || !(1..=240).contains(&line.warning_ticks)
            || !(2..=240).contains(&line.active_ticks)
    }) {
        return INVALID;
    }
    let spec = BossLaser {
        length: 600.0,
        width: 2.0,
        sweep_degrees: 0.0,
        damage: 1,
        windup_ticks: 10,
        active_ticks: 2,
        cooldown_ticks: cooldown,
        at_or_below_health_percent: 100,
    };
    let result = enable(owner, &spec);
    if result != OK {
        return result;
    }
    if let Some(entry) = entries()
        .lock()
        .unwrap()
        .get(CStr::from_ptr(owner).to_bytes())
    {
        if let Some(laser) = entry.data.laser.lock().unwrap().as_mut() {
            laser.pattern.extend_from_slice(lines);
            return OK;
        }
    }
    ERROR
}

unsafe fn tick_pattern(game: &Game, spec: BossLaser, lines: &[BeamLine], instance: &mut Instance) {
    instance.grid.clear();
    instance.hit_wait = (instance.hit_wait - 1).max(0);
    if instance.tick == 0 {
        if instance.wait > 0 {
            instance.wait -= 1;
            return;
        }
        let Some(player): Option<Handle> = call_static(game.player) else {
            return;
        };
        if player.is_null() || read::<bool>(game.dead as Handle, player) != Some(false) {
            return;
        }
        let Some((position, size)) = bounds(game, player) else {
            return;
        };
        instance.anchor = Vec2 {
            x: position.x + size.x * 0.5,
            y: position.y + size.y * 0.5,
        };
        instance.tick = 1;
    }
    let elapsed = instance.tick - 1;
    let mut pending = false;
    for line in lines {
        let age = elapsed - line.delay_ticks;
        if age >= line.warning_ticks + line.active_ticks {
            continue;
        }
        pending = true;
        if age < 0 {
            continue;
        }
        let world = |point: rustloader_sdk::NpcVector| Vec2 {
            x: instance.anchor.x + point.x,
            y: instance.anchor.y + point.y,
        };
        instance.grid.push(Beam {
            start: world(line.start),
            end: world(line.end),
            width: line.width,
            warning: age < line.warning_ticks,
            damage: line.damage,
        });
    }
    if pending {
        instance.tick += 1;
    } else {
        instance.tick = 0;
        instance.wait = spec.cooldown_ticks;
    }
}
