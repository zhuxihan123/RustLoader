use super::*;
use rustloader_sdk::{
    NpcActionCallback, NpcActionFrame, NpcEnvironment, NpcSummonRule, NpcVector, RawNpcAction,
};

type CountNpc = unsafe extern "C" fn(c_int, Handle) -> c_int;
type ZoneCheck = unsafe extern "C" fn(Handle, Handle) -> bool;

struct Game {
    slot: usize,
    kind: usize,
    position: usize,
    velocity: usize,
    rotation: usize,
    direction: usize,
    sprite_direction: usize,
    frame: usize,
    no_gravity: usize,
    no_tile_collide: usize,
    damage: usize,
    collide_x: usize,
    collide_y: usize,
    active: usize,
    daytime: usize,
    player: usize,
    dead: usize,
    zones: [ZoneCheck; 8],
    count: CountNpc,
    say: usize,
}

static GAME: OnceLock<Game> = OnceLock::new();

pub(super) struct Action {
    callback: NpcActionCallback,
    summon_rule: Option<NpcSummonRule>,
    animation: Option<Animation>,
    companion: Option<(CString, c_int)>,
    instances: HashMap<c_int, Instance>,
    observed: bool,
}

struct Animation {
    pixels: Vec<u8>,
    width: c_int,
    height: c_int,
    frames: c_int,
}

#[derive(Default)]
struct Instance {
    state: [i32; 8],
    frame: c_int,
}

#[repr(C)]
struct FrameRect {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

pub(crate) unsafe extern "C" fn enable(owner: *const c_char, raw: *const RawNpcAction) -> c_int {
    if owner.is_null() || raw.is_null() {
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
    let raw = &*raw;
    let companion = if raw.companion.is_null() {
        None
    } else {
        let id = CStr::from_ptr(raw.companion);
        if id.is_empty() || id == owner || !(1..=16).contains(&raw.companion_cap) {
            return INVALID;
        }
        Some((id.to_owned(), raw.companion_cap))
    };
    let animation = if raw.pixels.is_null() {
        None
    } else {
        if !(8..=128).contains(&raw.width)
            || !(8..=128).contains(&raw.height)
            || !(1..=16).contains(&raw.frames)
            || raw.pixel_count != (raw.width * raw.height * raw.frames * 4) as usize
        {
            return INVALID;
        }
        Some(Animation {
            pixels: weapon::pixels(
                std::slice::from_raw_parts(raw.pixels, raw.pixel_count),
                raw.width as usize,
            ),
            width: raw.width,
            height: raw.height,
            frames: raw.frames,
        })
    };
    let mut registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get_mut(owner.to_bytes())
        .filter(|entry| entry.npc_registered)
    else {
        return INVALID;
    };
    if let Err(message) = install() {
        entry.data.log(2, message);
        return ERROR;
    }
    let mut current = entry.data.action.lock().unwrap();
    if current.is_some() {
        return INVALID;
    }
    if let Some(animation) = &animation {
        entry.npc.raw.frames = animation.frames;
    }
    *current = Some(Action {
        callback: raw.callback,
        summon_rule: raw.summon_rule,
        animation,
        companion,
        instances: HashMap::new(),
        observed: false,
    });
    OK
}

unsafe fn install() -> Result<(), &'static str> {
    let mut hooks = HOUSING_HOOKS.lock().unwrap();
    if hooks[22].is_some() {
        return Ok(());
    }
    let ty = weapon::patchlib_type_get_type.ok_or("missing NPC action type lookup")?;
    let field = weapon::patchlib_type_get_field.ok_or("missing NPC action field lookup")?;
    let method = weapon::patchlib_type_get_method_by_param_count
        .ok_or("missing NPC action method lookup")?;
    let install = weapon::patchlib_install_prepost_hook.ok_or("missing NPC animation hook API")?;
    let pointer = patchlib_method_get_pointer.ok_or("missing NPC action native pointer API")?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (main, npc, entity, player) = (
        class(c"Main"),
        class(c"NPC"),
        class(c"Entity"),
        class(c"Player"),
    );
    if [main, npc, entity, player].contains(&ptr::null_mut()) {
        return Err("missing NPC action game classes");
    }
    let count = method(npc, c"CountNPCS".as_ptr(), 1);
    let find_frame = method(npc, c"FindFrame".as_ptr(), 0);
    let zones = town_mood::BIOMES.map(|(name, _)| {
        let method = method(player, name.as_ptr(), 0);
        if method.is_null() {
            ptr::null_mut()
        } else {
            pointer(method)
        }
    });
    if count.is_null() || find_frame.is_null() || zones.contains(&ptr::null_mut()) {
        return Err("missing NPC action animation, companion, or biome methods");
    }
    let count = pointer(count);
    if count.is_null() {
        return Err("missing native NPC count entry point");
    }
    let get_field = |class, name: &CStr| field(class, name.as_ptr()) as usize;
    let game = Game {
        slot: get_field(entity, c"whoAmI"),
        kind: get_field(npc, c"type"),
        position: get_field(entity, c"position"),
        velocity: get_field(entity, c"velocity"),
        direction: get_field(entity, c"direction"),
        rotation: get_field(npc, c"rotation"),
        sprite_direction: get_field(npc, c"spriteDirection"),
        frame: get_field(npc, c"frame"),
        no_gravity: get_field(npc, c"noGravity"),
        no_tile_collide: get_field(npc, c"noTileCollide"),
        damage: get_field(npc, c"damage"),
        collide_x: get_field(npc, c"collideX"),
        collide_y: get_field(npc, c"collideY"),
        active: get_field(npc, c"active"),
        daytime: get_field(main, c"dayTime"),
        player: method(main, c"get_LocalPlayer".as_ptr(), 0) as usize,
        dead: get_field(player, c"dead"),
        zones: zones.map(|address| std::mem::transmute::<Handle, ZoneCheck>(address)),
        count: std::mem::transmute::<Handle, CountNpc>(count),
        say: method(main, c"NewText".as_ptr(), 5) as usize,
    };
    if [
        game.slot,
        game.kind,
        game.position,
        game.velocity,
        game.rotation,
        game.direction,
        game.sprite_direction,
        game.frame,
        game.no_gravity,
        game.no_tile_collide,
        game.damage,
        game.active,
        game.daytime,
        game.collide_x,
        game.collide_y,
        game.player,
        game.dead,
    ]
    .contains(&0)
    {
        return Err("missing NPC action state or movement fields");
    }
    let _ = GAME.set(game);
    let hook = install(find_frame, None, Some(after_find_frame));
    if hook < 0 {
        return Err("could not install NPC frame selection callback");
    }
    hooks[22] = Some(hook);
    Ok(())
}

pub(super) unsafe fn texture(data: &Data) -> Option<Handle> {
    let action = data.action.lock().unwrap();
    let atlas = action.as_ref()?.animation.as_ref()?;
    let texture = weapon::texture_sheet(atlas.width, atlas.height * atlas.frames, &atlas.pixels);
    (!texture.is_null()).then_some(texture)
}

pub(super) unsafe fn reset_instance(data: &Data, npc: Handle) {
    if let Some(slot) = GAME
        .get()
        .and_then(|game| read::<c_int>(game.slot as Handle, npc))
    {
        if let Some(action) = data.action.lock().unwrap().as_mut() {
            action.instances.remove(&slot);
        }
    }
}

pub(super) fn reset_world(data: &Data) {
    if let Some(action) = data.action.lock().unwrap().as_mut() {
        action.instances.clear();
        action.observed = false;
    }
}

/// 世界中当前存活（active && type == kind）的 NPC 数量，用于召唤去重。
pub(super) fn count_npcs(kind: c_int) -> Option<c_int> {
    GAME.get()
        .map(|game| unsafe { (game.count)(kind, ptr::null_mut()) })
}

unsafe fn environment(game: &Game, player: Handle) -> Option<NpcEnvironment> {
    let is_night = !read::<bool>(game.daytime as Handle, ptr::null_mut())?;
    let mut biomes = 0;
    if !player.is_null() {
        for (index, zone) in game.zones.iter().enumerate() {
            if zone(player, ptr::null_mut()) {
                biomes |= 1 << index;
            }
        }
    }
    Some(NpcEnvironment { is_night, biomes })
}

pub(super) unsafe fn can_summon(data: &Data, player: Handle) -> bool {
    let rule = data
        .action
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|action| action.summon_rule);
    let Some(rule) = rule else {
        return true;
    };
    let Some(game) = GAME.get() else {
        return false;
    };
    let Some(environment) = environment(game, player) else {
        return false;
    };
    if rule(environment) {
        return true;
    }
    data.log(0, "NPC action summon denied by the environment rule");
    if game.say != 0 {
        let message = CString::new(format!("现在无法召唤{}。", data.display)).unwrap();
        if let Some(make_string) = patchlib_string_create {
            let mut text = make_string(message.as_ptr());
            if !text.is_null() {
                let [mut r, mut g, mut b] = [255_u8, 190, 90];
                let mut local = true;
                let mut args = [
                    ptr::from_mut(&mut text).cast(),
                    ptr::from_mut(&mut r).cast(),
                    ptr::from_mut(&mut g).cast(),
                    ptr::from_mut(&mut b).cast(),
                    ptr::from_mut(&mut local).cast(),
                ];
                weapon::patchlib_method_invoke_args.unwrap()(
                    game.say as Handle,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    args.as_mut_ptr(),
                );
            }
        }
    }
    false
}

pub(super) unsafe fn update(data: &Data, npc: Handle) -> Option<bool> {
    let game = GAME.get()?;
    let mut configured = data.action.lock().unwrap();
    let action = configured.as_mut()?;
    if read::<c_int>(data.net_mode, ptr::null_mut()) != Some(0) {
        return None;
    }
    let slot = read::<c_int>(game.slot as Handle, npc)?;
    let player: Handle = call_static(game.player)?;
    let position = read::<NpcVector>(game.position as Handle, npc)?;
    let has_target = !player.is_null() && read::<bool>(game.dead as Handle, player) == Some(false);
    let target = if has_target {
        read(game.position as Handle, player)?
    } else {
        position
    };
    let instance = action.instances.entry(slot).or_default();
    let mut frame = NpcActionFrame {
        state: instance.state,
        position,
        target,
        has_target,
        environment: environment(game, player)?,
        life: read(data.health, npc)?,
        life_max: read(data.health_max, npc)?,
        collided_x: read(game.collide_x as Handle, npc)?,
        collided_y: read(game.collide_y as Handle, npc)?,
        velocity: read(game.velocity as Handle, npc)?,
        rotation: read(game.rotation as Handle, npc)?,
        facing: read(game.direction as Handle, npc)?,
        frame: instance.frame,
        no_gravity: read(game.no_gravity as Handle, npc)?,
        no_tile_collide: read(game.no_tile_collide as Handle, npc)?,
        contact_damage: read(game.damage as Handle, npc)?,
        allow_pattern_fire: true,
        spawn_companion: false,
        spawn_offset: NpcVector::default(),
        despawn: false,
    };
    (action.callback)(&mut frame);
    instance.state = frame.state;
    instance.frame = frame.frame;
    if let Some(animation) = &action.animation {
        apply_frame(game, npc, animation, frame.frame);
    }
    let companion = if frame.spawn_companion {
        action.companion.clone()
    } else {
        None
    };
    if !action.observed {
        action.observed = true;
        data.log(0, "Custom NPC action callback ran");
    }
    drop(configured);

    if frame.despawn {
        set(game.active as Handle, npc, false);
        data.log(0, "Custom NPC action ended the encounter without loot");
        return Some(false);
    }
    let clamp = |value: f32| value.clamp(-32.0, 32.0);
    if frame.velocity.x.is_finite() && frame.velocity.y.is_finite() {
        set(
            game.velocity as Handle,
            npc,
            NpcVector {
                x: clamp(frame.velocity.x),
                y: clamp(frame.velocity.y),
            },
        );
    }
    if frame.rotation.is_finite() {
        set(
            game.rotation as Handle,
            npc,
            frame.rotation.rem_euclid(std::f32::consts::TAU),
        );
    }
    if matches!(frame.facing, -1 | 1) {
        set(game.direction as Handle, npc, frame.facing);
        set(game.sprite_direction as Handle, npc, frame.facing);
    }
    set(game.no_gravity as Handle, npc, frame.no_gravity);
    set(game.no_tile_collide as Handle, npc, frame.no_tile_collide);
    set(
        game.damage as Handle,
        npc,
        frame.contact_damage.clamp(0, 1000),
    );
    if let Some((owner, cap)) = companion {
        spawn_companion(game, data, &owner, cap, position, frame.spawn_offset);
    }
    Some(frame.allow_pattern_fire)
}

unsafe fn spawn_companion(
    game: &Game,
    data: &Data,
    owner: &CStr,
    cap: c_int,
    position: NpcVector,
    offset: NpcVector,
) {
    if !offset.x.is_finite() || !offset.y.is_finite() {
        return;
    }
    let id = entries()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .filter(|entry| entry.npc_registered && !entry.data.options.town)
        .map(|entry| entry.npc.raw.id);
    let Some(id) = id.filter(|id| *id > 0) else {
        return;
    };
    if (game.count)(id, ptr::null_mut()) >= cap {
        return;
    }
    let slot = terraria_npc_manager_spawn.unwrap()(
        id,
        position.x + offset.x.clamp(-320.0, 320.0),
        position.y + offset.y.clamp(-320.0, 320.0),
    );
    if slot >= 0 {
        data.log(
            0,
            &format!("Custom NPC action spawned companion type {id}, slot {slot}"),
        );
    }
}

unsafe fn apply_frame(game: &Game, npc: Handle, atlas: &Animation, frame: c_int) {
    set(
        game.frame as Handle,
        npc,
        FrameRect {
            x: 0,
            y: atlas.height * frame.clamp(0, atlas.frames - 1),
            width: atlas.width,
            height: atlas.height,
        },
    );
}

extern "C" fn after_find_frame(npc: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    if npc.is_null() {
        return;
    }
    unsafe {
        let Some(game) = GAME.get() else {
            return;
        };
        let Some(kind) = read::<c_int>(game.kind as Handle, npc) else {
            return;
        };
        let registry = entries().lock().unwrap();
        let Some(entry) = registry
            .values()
            .find(|entry| entry.npc_registered && entry.npc.raw.id > 0 && kind == entry.npc.raw.id)
        else {
            return;
        };
        let action = entry.data.action.lock().unwrap();
        if let Some(action) = action.as_ref() {
            if let (Some(atlas), Some(slot)) =
                (&action.animation, read::<c_int>(game.slot as Handle, npc))
            {
                let frame = action
                    .instances
                    .get(&slot)
                    .map_or(0, |instance| instance.frame);
                apply_frame(game, npc, atlas, frame);
            }
        }
    }
}
