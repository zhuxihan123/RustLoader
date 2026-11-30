use super::*;
use crate::npc::{patchlib_array_at, patchlib_array_length, patchlib_method_get_pointer};
use rustloader_sdk::{
    ProjectileBehavior as Behavior, ProjectileFrame, ProjectileHit, ProjectileOptions,
    RawPlayerProjectile,
};
use weapon::Projectile;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Vec2 {
    x: f32,
    y: f32,
}
impl Vec2 {
    fn minus(self, other: Self) -> Self {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
        }
    }
    fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
    fn toward(self, distance: f32) -> Self {
        let length = self.length();
        if length < 0.01 {
            Self::default()
        } else {
            Self {
                x: self.x * distance / length,
                y: self.y * distance / length,
            }
        }
    }
    fn plus(self, other: Self) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }
}

type Line = unsafe extern "C" fn(Handle, Vec2, Vec2, u32, u32, f32, Handle);
type Intersects = unsafe extern "C" fn(Vec2, Vec2, Vec2, Vec2, f32, *mut f32, Handle) -> bool;

struct Game {
    position: usize,
    velocity: usize,
    width: usize,
    height: usize,
    slot: usize,
    active: usize,
    owner: usize,
    kind: usize,
    identity: usize,
    damage: usize,
    time: usize,
    tile: usize,
    friendly: usize,
    penetrate: usize,
    immunity: usize,
    cooldown: usize,
    minion: usize,
    minion_slots: usize,
    melee: usize,
    magic: usize,
    ranged: usize,
    local_ai: usize,
    npc_type: usize,
    npc_active: usize,
    npc_friendly: usize,
    npc_immune: usize,
    npc_life: usize,
    net: usize,
    players: usize,
    npcs: usize,
    projectiles: usize,
    batch: usize,
    max_minions: usize,
    minion_target: usize,
    pressed: usize,
    dead: usize,
    held: usize,
    local: usize,
    mouse: usize,
    item_type: usize,
    item_shoot: usize,
    item_mana: usize,
    item_channel: usize,
    item_animation: usize,
    item_time: usize,
    channel: usize,
    strike: usize,
    check_mana: usize,
    kill: usize,
    buff: usize,
    knockback: usize,
    source_item: usize,
    spawn: usize,
}

static FLAIL_COLLISION: OnceLock<usize> = OnceLock::new();

unsafe fn install_flail() -> Option<()> {
    let class = weapon::patchlib_type_get_type?(c"Terraria".as_ptr(), c"Collision".as_ptr());
    if class.is_null() {
        return None;
    }
    let method =
        weapon::patchlib_type_get_method_by_param_count?(class, c"TileCollision".as_ptr(), 10);
    if method.is_null() {
        return None;
    }
    let _ = FLAIL_COLLISION.set(method as usize);
    hook(
        4,
        c"Player",
        c"ItemCheck_Shoot",
        4,
        Some(block_duplicate_flail),
        Some(burst_on_shot),
    )
}

/// 一次发射多发的配置：数量 1..=8、速度 0（沿用武器）..=80、扇形总角度 0..=180。
pub(crate) unsafe extern "C" fn set_burst(
    owner: *const c_char,
    name: *const c_char,
    count: c_int,
    speed: f32,
    spread: f32,
) -> c_int {
    if owner.is_null() || name.is_null() {
        return INVALID;
    }
    if !(1..=8).contains(&count)
        || !(0.0..=80.0).contains(&speed)
        || !(0.0..=180.0).contains(&spread)
    {
        return INVALID;
    }
    if !speed.is_finite() || !spread.is_finite() {
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
    let name = CStr::from_ptr(name);
    let mut registry = registry().lock().unwrap();
    let Some(entry) = registry.get_mut(owner.to_bytes()).and_then(|entries| {
        entries
            .iter_mut()
            .find(|entry| entry.name.as_c_str() == name)
    }) else {
        return INVALID;
    };
    if entry.options.behavior != Behavior::Boomerang && count > 1 {
        // 只有回旋镖支持多发：其它行为一次发射多颗会改掉手感/数值。
        return INVALID;
    }
    entry.burst = Burst {
        count,
        speed,
        spread,
    };
    drop(registry);
    if count > 1 && install_flail().is_none() {
        return ERROR;
    }
    OK
}

/// ItemCheck_Shoot 的后置回调：引擎射出第一发之后再补 count-1 发。
extern "C" fn burst_on_shot(player: Handle, args: *mut Handle, _: Handle, _: *const c_void) {
    unsafe {
        if args.is_null() {
            return;
        }
        let Some(game) = GAME.get() else {
            return;
        };
        if !is_local(game, player) {
            return;
        }
        let item = args.add(1).read().cast::<Handle>();
        if item.is_null() || item.read_unaligned().is_null() {
            return;
        }
        let item = item.read_unaligned();
        let Some(kind) = read::<c_int>(game.item_shoot, item) else {
            return;
        };
        if kind <= 0 {
            return;
        }
        let found = registry()
            .lock()
            .unwrap()
            .values()
            .flatten()
            .find(|entry| entry.raw.id == kind && entry.burst.count > 1)
            .map(|entry| (entry.burst, entry.owner.clone()));
        let Some((burst, owner_name)) = found else {
            return;
        };
        burst_spawn(game, player, item, kind, burst, &owner_name);
    }
}

unsafe fn burst_spawn(
    game: &Game,
    player: Handle,
    item: Handle,
    kind: c_int,
    burst: Burst,
    owner_name: &CString,
) {
    let (Some(array), Some(owner)) = (
        read::<Handle>(game.projectiles, ptr::null_mut()).filter(|array| !array.is_null()),
        read::<c_int>(game.slot, player),
    ) else {
        return;
    };
    // 原型 = 引擎刚射出的那一发。identity 单调递增，取同 owner+kind 里最大的那个。
    let mut best: Option<(c_int, Vec2, Vec2, c_int, f32)> = None;
    for slot in 0..patchlib_array_length.unwrap()(array).min(1000) as i32 {
        let Some(projectile) = element(array, slot) else {
            continue;
        };
        if read::<bool>(game.active, projectile) != Some(true)
            || read::<c_int>(game.owner, projectile) != Some(owner)
            || read::<c_int>(game.kind, projectile) != Some(kind)
        {
            continue;
        }
        let identity = read::<c_int>(game.identity, projectile).unwrap_or(-1);
        let (Some(position), Some(velocity), Some(damage)) = (
            read::<Vec2>(game.position, projectile),
            read::<Vec2>(game.velocity, projectile),
            read::<c_int>(game.damage, projectile),
        ) else {
            continue;
        };
        let knockback = read::<f32>(game.knockback, projectile).unwrap_or(0.0);
        if best.is_none_or(|current| identity > current.0) {
            best = Some((identity, position, velocity, damage, knockback));
        }
    }
    let Some((_, position, velocity, damage, knockback)) = best else {
        return;
    };
    let mut source: Handle = ptr::null_mut();
    if game.source_item == 0 || game.spawn == 0 {
        // 少一个都不补发：source 为空时 NewProjectile 可能直接炸在游戏里。
        report(
            owner_name,
            b"burst: NewProjectile/GetProjectileSource_Item missing",
        );
        return;
    }
    {
        let mut argument: Handle = item;
        let mut source_args = [ptr::from_mut(&mut argument).cast()];
        let ok = weapon::patchlib_method_invoke_args.unwrap()(
            game.source_item as Handle,
            player,
            ptr::from_mut(&mut source).cast(),
            source_args.as_mut_ptr(),
        );
        if !ok || source.is_null() {
            report(owner_name, b"burst: projectile source unavailable");
            return;
        }
    }
    let speed = if burst.speed > 0.0 {
        burst.speed
    } else {
        velocity.length()
    };
    let base = velocity.toward(speed);
    let step = if burst.count > 1 {
        burst.spread.to_radians() / (burst.count - 1) as f32
    } else {
        0.0
    };
    let half = (burst.count - 1) as f32 * 0.5;
    for index in 1..burst.count {
        let angle = (index as f32 - half) * step;
        let (sin, cos) = angle.sin_cos();
        let (mut x, mut y) = (position.x, position.y);
        let (mut vx, mut vy) = (base.x * cos - base.y * sin, base.x * sin + base.y * cos);
        let (mut kind_arg, mut damage_arg, mut knockback_arg, mut owner_arg) =
            (kind, damage, knockback, owner);
        let (mut ai0, mut ai1, mut ai2) = (0.0_f32, 0.0_f32, 0.0_f32);
        let mut modifier: Handle = ptr::null_mut();
        let mut spawn_args = [
            ptr::from_mut(&mut source).cast(),
            ptr::from_mut(&mut x).cast(),
            ptr::from_mut(&mut y).cast(),
            ptr::from_mut(&mut vx).cast(),
            ptr::from_mut(&mut vy).cast(),
            ptr::from_mut(&mut kind_arg).cast(),
            ptr::from_mut(&mut damage_arg).cast(),
            ptr::from_mut(&mut knockback_arg).cast(),
            ptr::from_mut(&mut owner_arg).cast(),
            ptr::from_mut(&mut ai0).cast(),
            ptr::from_mut(&mut ai1).cast(),
            ptr::from_mut(&mut ai2).cast(),
            ptr::from_mut(&mut modifier).cast(),
        ];
        let mut index_out = -1_i64;
        let ok = weapon::patchlib_method_invoke_args.unwrap()(
            game.spawn as Handle,
            ptr::null_mut(),
            ptr::from_mut(&mut index_out).cast(),
            spawn_args.as_mut_ptr(),
        );
        if !ok {
            report(owner_name, b"burst: NewProjectile failed");
            return;
        }
    }
}

static GAME: OnceLock<Game> = OnceLock::new();

/// 一次发射几发、扇形角度、飞行速度。count=1 表示关闭。
#[derive(Clone, Copy)]
struct Burst {
    count: c_int,
    speed: f32,
    spread: f32,
}

impl Default for Burst {
    fn default() -> Self {
        Burst {
            count: 1,
            speed: 0.0,
            spread: 0.0,
        }
    }
}
struct BeamNative {
    line: Line,
    intersects: Intersects,
}
static BEAM: OnceLock<BeamNative> = OnceLock::new();
static HOOKS: Mutex<[Option<i16>; 5]> = Mutex::new([None; 5]);

#[repr(C)]
struct Registered {
    raw: Projectile,
    owner: CString,
    name: CString,
    width: c_int,
    height: c_int,
    pixels: Vec<u8>,
    options: ProjectileOptions,
    burst: Burst,
}
unsafe impl Send for Registered {}
type Registry = HashMap<Vec<u8>, Vec<Box<Registered>>>;
static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(Default::default)
}

unsafe fn init() -> Option<()> {
    if GAME.get().is_some() {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let f = weapon::patchlib_type_get_field?;
    let m = weapon::patchlib_type_get_method_by_param_count?;
    weapon::patchlib_field_get_pointer?;
    weapon::patchlib_method_invoke_args?;
    patchlib_array_at?;
    patchlib_array_length?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (main, entity, proj, player, npc, item) = (
        class(c"Main"),
        class(c"Entity"),
        class(c"Projectile"),
        class(c"Player"),
        class(c"NPC"),
        class(c"Item"),
    );
    if [main, entity, proj, player, npc, item]
        .iter()
        .any(|class| class.is_null())
    {
        return None;
    }
    let field = |class, name: &CStr| f(class, name.as_ptr()) as usize;
    let method = |class, name: &CStr, count| m(class, name.as_ptr(), count) as usize;
    let game = Game {
        position: field(entity, c"position"),
        velocity: field(entity, c"velocity"),
        width: field(entity, c"width"),
        height: field(entity, c"height"),
        slot: field(entity, c"whoAmI"),
        active: field(proj, c"active"),
        owner: field(proj, c"owner"),
        kind: field(proj, c"type"),
        identity: field(proj, c"identity"),
        damage: field(proj, c"damage"),
        time: field(proj, c"timeLeft"),
        tile: field(proj, c"tileCollide"),
        friendly: field(proj, c"friendly"),
        penetrate: field(proj, c"penetrate"),
        immunity: field(proj, c"usesLocalNPCImmunity"),
        cooldown: field(proj, c"localNPCHitCooldown"),
        minion: field(proj, c"minion"),
        minion_slots: field(proj, c"minionSlots"),
        melee: field(proj, c"melee"),
        magic: field(proj, c"magic"),
        ranged: field(proj, c"ranged"),
        local_ai: field(proj, c"localAI"),
        npc_type: field(npc, c"type"),
        npc_active: field(npc, c"active"),
        npc_friendly: field(npc, c"friendly"),
        npc_immune: field(npc, c"dontTakeDamage"),
        npc_life: field(npc, c"life"),
        net: field(main, c"netMode"),
        players: field(main, c"player"),
        npcs: field(main, c"npc"),
        projectiles: field(main, c"projectile"),
        batch: field(main, c"spriteBatch"),
        max_minions: field(player, c"maxMinions"),
        minion_target: field(player, c"MinionAttackTargetNPC"),
        pressed: field(player, c"controlUseItem"),
        dead: field(player, c"dead"),
        held: method(player, c"get_HeldItem", 0),
        local: method(main, c"get_LocalPlayer", 0),
        mouse: method(main, c"get_MouseWorld", 0),
        item_type: field(item, c"type"),
        item_shoot: field(item, c"shoot"),
        item_mana: field(item, c"mana"),
        item_channel: field(item, c"channel"),
        item_animation: field(player, c"itemAnimation"),
        item_time: field(player, c"itemTime"),
        channel: field(player, c"channel"),
        strike: method(npc, c"StrikeNPC", 6),
        check_mana: method(player, c"CheckMana", 3),
        kill: method(proj, c"Kill", 0),
        buff: method(npc, c"AddBuff", 3),
        knockback: field(proj, c"knockBack"),
        source_item: method(player, c"GetProjectileSource_Item", 1),
        spawn: method(proj, c"NewProjectile", 13),
    };
    if [
        game.position,
        game.velocity,
        game.width,
        game.height,
        game.slot,
        game.active,
        game.owner,
        game.kind,
        game.damage,
        game.time,
        game.tile,
        game.friendly,
        game.penetrate,
        game.immunity,
        game.cooldown,
        game.minion,
        game.minion_slots,
        game.melee,
        game.magic,
        game.ranged,
        game.local_ai,
        game.npc_type,
        game.npc_active,
        game.npc_friendly,
        game.npc_immune,
        game.npc_life,
        game.net,
        game.players,
        game.npcs,
        game.projectiles,
        game.batch,
        game.max_minions,
        game.minion_target,
        game.pressed,
        game.dead,
        game.held,
        game.local,
        game.mouse,
        game.item_type,
        game.item_shoot,
        game.item_mana,
        game.item_channel,
        game.item_animation,
        game.item_time,
        game.channel,
        game.strike,
        game.check_mana,
        game.kill,
        game.buff,
    ]
    .contains(&0)
    {
        return None;
    }
    let _ = GAME.set(game);
    Some(())
}

unsafe fn install_beam() -> Option<()> {
    let ty = weapon::patchlib_type_get_type?;
    let m = weapon::patchlib_type_get_method_by_param_count?;
    let pointer = patchlib_method_get_pointer?;
    let utils = ty(c"Terraria".as_ptr(), c"Utils".as_ptr());
    let collision = ty(c"Terraria".as_ptr(), c"Collision".as_ptr());
    if utils.is_null() || collision.is_null() {
        return None;
    }
    let line = m(utils, c"DrawLine".as_ptr(), 6);
    let hit = m(collision, c"CheckAABBvLineCollision".as_ptr(), 6);
    if line.is_null() || hit.is_null() {
        return None;
    }
    let (line, hit) = (pointer(line), pointer(hit));
    if line.is_null() || hit.is_null() {
        return None;
    }
    let _ = BEAM.set(BeamNative {
        line: std::mem::transmute::<Handle, Line>(line),
        intersects: std::mem::transmute::<Handle, Intersects>(hit),
    });
    hook(2, c"Main", c"DrawProjDirect", 2, Some(beam_draw), None)
}

unsafe fn hook(
    slot: usize,
    class: &CStr,
    name: &CStr,
    count: c_int,
    prefix: Option<weapon::Prefix>,
    postfix: Option<weapon::Postfix>,
) -> Option<()> {
    let mut hooks = HOOKS.lock().unwrap();
    if hooks[slot].is_some() {
        return Some(());
    }
    let class = weapon::patchlib_type_get_type?(c"Terraria".as_ptr(), class.as_ptr());
    if class.is_null() {
        return None;
    }
    let method = weapon::patchlib_type_get_method_by_param_count?(class, name.as_ptr(), count);
    if method.is_null() {
        return None;
    }
    let id = weapon::patchlib_install_prepost_hook?(method, prefix, postfix);
    if id < 0 {
        return None;
    }
    hooks[slot] = Some(id);
    Some(())
}

pub(crate) unsafe extern "C" fn register(
    owner: *const c_char,
    spec: *const RawPlayerProjectile,
) -> c_int {
    let (Some(spec), false) = (spec.as_ref(), owner.is_null()) else {
        return INVALID;
    };
    let o = spec.options;
    if spec.name.is_null()
        || spec.rgba.is_null()
        || !(1..=128).contains(&spec.width)
        || !(1..=128).contains(&spec.height)
        || spec.len != spec.width as usize * spec.height as usize * 4
        || !(2..=36_000).contains(&o.lifetime)
        || !(-1..=999).contains(&o.penetrate)
        || o.penetrate == 0
        || !(1..=600).contains(&o.hit_cooldown)
        || !(32.0..=2400.0).contains(&o.range)
        || !(1.0..=128.0).contains(&o.beam_width)
    {
        return INVALID;
    }
    let (owner, name) = (CStr::from_ptr(owner), CStr::from_ptr(spec.name));
    if name.to_bytes().is_empty()
        || name.to_bytes().len() > 64
        || registry()
            .lock()
            .unwrap()
            .get(owner.to_bytes())
            .is_some_and(|entries| entries.iter().any(|entry| entry.name.as_c_str() == name))
    {
        return INVALID;
    }
    let (Some(add), Some(_), Some(_), Some(_), Some(_)) = (
        weapon::terraria_projectile_manager_register_projectile,
        weapon::terraria_projectile_manager_unregister_projectile,
        weapon::terraria_texture2d_create,
        weapon::terraria_texture2d_get_class,
        weapon::terraria_asset_create,
    ) else {
        return ERROR;
    };
    if init().is_none()
        || (matches!(o.behavior, Behavior::Beam | Behavior::Flail) && install_beam().is_none())
    {
        return ERROR;
    }
    if o.behavior == Behavior::Flail && install_flail().is_none() {
        return ERROR;
    }
    let owner = owner.to_owned();
    let name = name.to_owned();
    let raw = Projectile::npc_attack(&owner, &name, defaults, texture, hit_npc, ignore_player)
        .with_custom_ai(tick)
        .with_tile_callback(tile_contact)
        .with_kill_callback(projectile_killed);
    let pixels = weapon::pixels(
        std::slice::from_raw_parts(spec.rgba, spec.len),
        spec.width as usize,
    );
    let mut entry = Box::new(Registered {
        raw,
        owner,
        name,
        width: spec.width,
        height: spec.height,
        pixels,
        options: o,
        burst: Burst::default(),
    });
    if !add(&mut entry.raw) {
        return ERROR;
    }
    registry()
        .lock()
        .unwrap()
        .entry(entry.owner.to_bytes().to_vec())
        .or_default()
        .push(entry);
    OK
}

pub(crate) unsafe extern "C" fn bind(
    owner: *const c_char,
    item: *const c_char,
    projectile: *const c_char,
    trigger: c_int,
) -> c_int {
    if [owner, item, projectile].iter().any(|p| p.is_null()) || !(0..=1).contains(&trigger) {
        return INVALID;
    }
    let (owner, item, projectile) = (
        CStr::from_ptr(owner),
        CStr::from_ptr(item),
        CStr::from_ptr(projectile),
    );
    if !registry()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .is_some_and(|entries| {
            entries
                .iter()
                .any(|entry| entry.name.as_c_str() == projectile)
        })
    {
        return INVALID;
    }
    let weapon = items()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .and_then(|entries| entries.iter().find(|entry| entry.name.as_c_str() == item))
        .map(|entry| {
            (
                entry.attack,
                entry.ammo_group.is_some(),
                entry.options.use_style,
            )
        });
    let Some((Some(attack), group, use_style)) = weapon else {
        return INVALID;
    };
    if trigger == 1 && (group || attack.use_ammo != 0 || attack.ammo != 0 || use_style == 0) {
        return INVALID;
    }
    if hook(0, c"Player", c"ItemCheck", 0, Some(before_input), None).is_none() {
        return ERROR;
    }
    if hook(
        3,
        c"Player",
        c"PickAmmo_PickAmmoItem",
        1,
        None,
        Some(refresh_ammo),
    )
    .is_none()
    {
        return ERROR;
    }
    combat::update_entry(owner, item, |entry| {
        entry.projectile = Some((projectile.to_owned(), trigger))
    })
}

fn projectile_id(owner: &CStr, name: &CStr) -> Option<c_int> {
    registry()
        .lock()
        .unwrap()
        .get(owner.to_bytes())?
        .iter()
        .find(|entry| entry.name.as_c_str() == name && entry.raw.id > 0)
        .map(|entry| entry.raw.id)
}

pub(super) unsafe fn set_shot(entry: &Entry, item: Handle) {
    let Some((name, trigger)) = &entry.projectile else {
        return;
    };
    let game = GAME.get().unwrap();
    if let Some(id) = projectile_id(&entry.owner, name) {
        set(game.item_shoot, item, id);
    }
    if *trigger == 1 {
        set(game.item_channel, item, true);
        set(game.item_mana, item, 0_i32);
    }
}

unsafe fn read<T: Copy>(field: usize, obj: Handle) -> Option<T> {
    let pointer = weapon::patchlib_field_get_pointer?(field as Handle, obj).cast::<T>();
    (!pointer.is_null()).then(|| pointer.read_unaligned())
}

unsafe fn call<T>(method: usize, obj: Handle, out: &mut T, args: &mut [Handle]) -> bool {
    weapon::patchlib_method_invoke_args.unwrap()(
        method as Handle,
        obj,
        ptr::from_mut(out).cast(),
        if args.is_empty() {
            ptr::null_mut()
        } else {
            args.as_mut_ptr()
        },
    )
}

unsafe fn invoke<T: Default>(method: usize, obj: Handle) -> Option<T> {
    let mut value = T::default();
    call(method, obj, &mut value, &mut []).then_some(value)
}

unsafe fn element(array: Handle, index: c_int) -> Option<Handle> {
    let index = usize::try_from(index).ok()?;
    if array.is_null() || index >= patchlib_array_length?(array) {
        return None;
    }
    let mut instance: Handle = ptr::null_mut();
    (patchlib_array_at?(array, index, ptr::from_mut(&mut instance).cast()) && !instance.is_null())
        .then_some(instance)
}

unsafe fn center(game: &Game, instance: Handle) -> Option<Vec2> {
    let position = read::<Vec2>(game.position, instance)?;
    Some(position.plus(Vec2 {
        x: read::<c_int>(game.width, instance)? as f32 * 0.5,
        y: read::<c_int>(game.height, instance)? as f32 * 0.5,
    }))
}

unsafe extern "C" fn defaults(raw: *mut Projectile, instance: Handle) {
    let game = GAME.get().unwrap();
    let entry = &*raw.cast::<Registered>();
    let o = entry.options;
    let beam = o.behavior == Behavior::Beam;
    let minion = o.behavior == Behavior::Minion;
    for (field, value) in [
        (game.width, entry.width),
        (game.height, entry.height),
        (game.time, o.lifetime),
        (
            game.penetrate,
            if beam || minion { -1 } else { o.penetrate },
        ),
        (game.cooldown, o.hit_cooldown),
        (game.minion_slots, minion as c_int),
    ] {
        set(field, instance, value);
    }
    for (field, value) in [
        (game.friendly, !beam),
        (game.immunity, true),
        (
            game.tile,
            o.tile_collide
                && !beam
                && !minion
                && !matches!(o.behavior, Behavior::Flail | Behavior::Boomerang),
        ),
        (game.minion, minion),
        (
            game.melee,
            matches!(o.behavior, Behavior::Flail | Behavior::Boomerang),
        ),
        (game.magic, beam),
        (game.ranged, o.behavior == Behavior::Custom),
    ] {
        set(field, instance, value);
    }
}

unsafe extern "C" fn texture(raw: *mut Projectile) -> Handle {
    let entry = &*raw.cast::<Registered>();
    weapon::texture_sheet(entry.width, entry.height, &entry.pixels)
}
extern "C" fn ignore_player(
    _: *mut Projectile,
    _: Handle,
    _: Handle,
    _: c_int,
    _: c_int,
    _: bool,
    _: bool,
) {
}

unsafe extern "C" fn hit_npc(
    raw: *mut Projectile,
    _: Handle,
    npc: Handle,
    damage: c_int,
    _: c_int,
    critical: bool,
) {
    let entry = &*raw.cast::<Registered>();
    let Some(callback) = entry.options.on_hit else {
        return;
    };
    if npc.is_null() || damage <= 0 {
        return;
    }
    let game = GAME.get().unwrap();
    let mut effect = ProjectileHit {
        npc_id: read(game.npc_type, npc).unwrap_or(0),
        damage,
        critical,
        buff_id: 0,
        buff_ticks: 0,
    };
    callback(&mut effect);
    if (1..=400).contains(&effect.buff_id) && (1..=36_000).contains(&effect.buff_ticks) {
        let mut quiet = false;
        let mut args = [
            ptr::from_mut(&mut effect.buff_id).cast(),
            ptr::from_mut(&mut effect.buff_ticks).cast(),
            ptr::from_mut(&mut quiet).cast(),
        ];
        weapon::patchlib_method_invoke_args.unwrap()(
            game.buff as Handle,
            npc,
            ptr::null_mut(),
            args.as_mut_ptr(),
        );
    }
}

unsafe fn kill(game: &Game, instance: Handle) {
    weapon::patchlib_method_invoke_args.unwrap()(
        game.kill as Handle,
        instance,
        ptr::null_mut(),
        ptr::null_mut(),
    );
}

fn label(behavior: Behavior) -> &'static str {
    match behavior {
        Behavior::Flail => "Flail",
        Behavior::Boomerang => "Boomerang",
        Behavior::Beam => "Beam",
        Behavior::Minion => "Minion",
        Behavior::Custom => "Charge",
    }
}

/// `id=<identity> slot=<slot>`：生成、碰撞、销毁三条日志靠它认出同一个弹幕。
fn ident(game: &Game, instance: Handle) -> String {
    let (id, slot) = unsafe {
        (
            read::<c_int>(game.identity, instance).unwrap_or(-1),
            read::<c_int>(game.slot, instance).unwrap_or(-1),
        )
    };
    format!("id={id} slot={slot}")
}

/// 主动销毁前先写理由：on_kill 回调分不清这一次是引擎杀的还是加载器杀的。
unsafe fn despawn(game: &Game, entry: &Registered, instance: Handle, reason: &str) {
    let time = read::<c_int>(game.time, instance).unwrap_or(-1);
    report(
        &entry.owner,
        format!(
            "{} kill: {} timeLeft={time} reason={reason}",
            label(entry.options.behavior),
            ident(game, instance)
        )
        .as_bytes(),
    );
    kill(game, instance);
}

extern "C" fn tile_contact(raw: *mut Projectile, instance: Handle, _: f32, _: f32) {
    unsafe {
        let game = GAME.get().unwrap();
        let behavior = (*raw.cast::<Registered>()).options.behavior;
        // 原版链球碰到方块时不会切换状态：只是被引擎挡住，继续待在当前状态
        // （悬挂时落在地上就不动，飞行时停一下再由 10 帧计时器收回）。
        // 这里以前把它切到回收态，落地瞬间就会因为离玩家太近而被回收逻辑杀掉。
        if matches!(behavior, Behavior::Boomerang) {
            set(game.tile, instance, false);
            set(game.local_ai, instance, [0.0_f32, 2.0, 0.0]);
        }
    }
}

extern "C" fn tick(raw: *mut Projectile, instance: Handle) {
    unsafe {
        update(&*raw.cast::<Registered>(), instance);
    }
}

unsafe fn update(entry: &Registered, instance: Handle) -> Option<()> {
    let game = GAME.get()?;
    if read::<c_int>(game.net, ptr::null_mut()) != Some(0) {
        return None;
    }
    let owner_id = read::<c_int>(game.owner, instance)?;
    let owner = element(read::<Handle>(game.players, ptr::null_mut())?, owner_id)?;
    if read::<bool>(game.dead, owner) != Some(false) {
        despawn(game, entry, instance, "owner dead");
        return None;
    }
    let pos = center(game, instance)?;
    let owner_pos = center(game, owner)?;
    let held = read::<bool>(game.pressed, owner) == Some(true)
        || read::<bool>(game.channel, owner) == Some(true);
    let aim = invoke::<Vec2>(game.mouse, ptr::null_mut()).unwrap_or(owner_pos);
    let mut velocity = read::<Vec2>(game.velocity, instance)?;
    let o = entry.options;
    let dist = pos.minus(owner_pos).length();
    let mut local_ai = read::<[f32; 3]>(game.local_ai, instance)?;
    let charge = held_item(game, owner).and_then(|item| release_attack(game, item, entry.raw.id));
    if o.behavior == Behavior::Custom
        && (local_ai[0] < 0.0 || (local_ai[0] == 0.0 && charge.is_some()))
    {
        let Some(attack) = charge else {
            despawn(game, entry, instance, "charge missing attack");
            return None;
        };
        let ticks = (-local_ai[0]) as i32;
        let direction = aim.minus(owner_pos).toward(1.0);
        if held {
            if ticks == 0 {
                report(&entry.owner, b"Charge projectile started");
            }
            local_ai[0] = -(ticks.saturating_add(1) as f32);
            set(game.local_ai, instance, local_ai);
            set(game.friendly, instance, false);
            set(game.tile, instance, false);
            keep_held(game, owner);
            attach(
                game,
                entry,
                instance,
                owner_pos.plus(direction.toward(25.0)),
            );
            set(game.velocity, instance, Vec2::default());
            set(game.time, instance, o.lifetime);
            return Some(());
        }
        if !mana(game, owner, attack.mana, true) {
            despawn(game, entry, instance, "charge out of mana");
            return None;
        }
        let factor = (ticks as f32 / 60.0).clamp(0.0, 1.0);
        let damage = (read::<i32>(game.damage, instance)?.max(0) as f32 * (1.0 + factor))
            .min(100_000.0) as i32;
        set(game.damage, instance, damage);
        set(game.friendly, instance, true);
        set(game.tile, instance, o.tile_collide);
        local_ai[0] = 1.0;
        set(game.local_ai, instance, local_ai);
        velocity = direction.toward(attack.shoot_speed * (0.5 + factor));
        let message = format!("Charge projectile released: {ticks} ticks, damage {damage}");
        report(&entry.owner, message.as_bytes());
    } else if o.behavior == Behavior::Beam {
        if !held || !matching_held_projectile(game, owner, entry.raw.id) {
            despawn(game, entry, instance, "beam not held");
            return None;
        }
        set(
            game.position,
            instance,
            owner_pos.minus(Vec2 {
                x: entry.width as f32 * 0.5,
                y: entry.height as f32 * 0.5,
            }),
        );
        let direction = aim.minus(owner_pos).toward(1.0);
        let age = local_ai[0] as c_int;
        if age > 0 && age % 20 == 0 {
            let cost = held_item(game, owner)
                .and_then(|item| read::<c_int>(game.item_mana, item))
                .unwrap_or(0);
            if !mana(game, owner, cost, true) {
                despawn(game, entry, instance, "beam out of mana");
                return None;
            }
        }
        local_ai = [(age.saturating_add(1)) as f32, direction.x, direction.y];
        set(game.local_ai, instance, local_ai);
        keep_held(game, owner);
        if age % o.hit_cooldown == 0 {
            beam_hits(
                game,
                entry,
                instance,
                owner_id,
                owner_pos,
                direction,
                age == 0,
            );
        }
        velocity = Vec2::default();
        set(game.time, instance, 2_i32);
    } else if o.behavior == Behavior::Minion {
        let age = local_ai[0] as c_int;
        if age % 12 == 0 && !within_minion_budget(game, instance, owner, owner_id) {
            despawn(game, entry, instance, "minion budget");
            return None;
        }
        set(game.time, instance, 2_i32);
        local_ai[0] = (age.saturating_add(1)) as f32;
        set(game.local_ai, instance, local_ai);
        let target = if dist > o.range * 1.8 {
            None
        } else {
            find_target(game, owner, pos, o.range)
        };
        let home = owner_pos.plus(Vec2 { x: 0.0, y: -45.0 });
        let destination = target.unwrap_or(home);
        let desired = destination
            .minus(pos)
            .toward(if target.is_some() { 8.5 } else { 5.0 });
        velocity = Vec2 {
            x: 0.75 * velocity.x + 0.25 * desired.x,
            y: 0.75 * velocity.y + 0.25 * desired.y,
        };
    } else if matches!(o.behavior, Behavior::Flail | Behavior::Boomerang) {
        let spin = o.behavior == Behavior::Flail && local_ai[1] == 0.0;
        if spin && held {
            if !matching_held_projectile(game, owner, entry.raw.id) {
                despawn(game, entry, instance, "flail item released");
                return None;
            }
            if local_ai[0] == 0.0 {
                local_ai[2] = velocity.length().max(12.0);
                report(
                    &entry.owner,
                    format!("Flail started spinning {}", ident(game, instance)).as_bytes(),
                );
            }
            let theta = local_ai[0] * std::f32::consts::PI / 6.0;
            let radius = (o.range * 0.15).clamp(32.0, 82.0);
            let offset = Vec2 {
                x: theta.cos() * radius,
                y: theta.sin() * radius * 0.72,
            };
            attach(game, entry, instance, owner_pos.plus(offset));
            keep_held(game, owner);
            set(game.tile, instance, false);
            set(game.velocity, instance, Vec2::default());
            set(game.time, instance, o.lifetime);
            local_ai[0] += 1.0;
            set(game.local_ai, instance, local_ai);
            return Some(());
        }
        // Flail 状态机，对齐 vanilla Projectile.AI_015_Flails：
        //   0 旋转（按住）→ 松手转 1；1 飞行满 10 帧或到射程转 2（自动收回），
        //   飞行中再按住转 6；6 悬挂（受重力、水平衰减），松手转 4；4 快速收回；
        //   2 朝玩家收回，被按住转 6，贴近到 16 就消失。
        // 回旋镖不参与这套状态机，沿用「飞到射程就回收」。
        if o.behavior == Behavior::Boomerang {
            // 自定义飞行速度：0 表示沿用武器 shoot_speed。
            let speed = if entry.burst.speed > 0.0 {
                entry.burst.speed
            } else {
                velocity.length()
            };
            if local_ai[1] == 0.0 && local_ai[2] == 0.0 {
                // 只打一次：标记抛出，之后 [2] 不再表示"未记录"。
                set(game.local_ai, instance, [0.0_f32, 0.0, 1.0]);
                if entry.burst.speed > 0.0 {
                    velocity = velocity.toward(entry.burst.speed);
                }
                report(
                    &entry.owner,
                    format!("Boomerang thrown {}", ident(game, instance)).as_bytes(),
                );
            } else if local_ai[1] < 2.0 && dist >= o.range {
                if dist < 20.0 {
                    despawn(game, entry, instance, "boomerang out of range");
                    return None;
                }
                set(game.tile, instance, false);
                set(game.local_ai, instance, [0.0_f32, 2.0, 0.0]);
                report(
                    &entry.owner,
                    format!("Boomerang returning {}", ident(game, instance)).as_bytes(),
                );
            } else if local_ai[1] >= 2.0 {
                if dist < 20.0 {
                    despawn(game, entry, instance, "boomerang returned");
                    return None;
                }
                set(game.tile, instance, false);
                velocity = owner_pos
                    .minus(pos)
                    .toward(if speed > 0.0 { speed } else { 15.0 });
            }
        } else if spin {
            attach(game, entry, instance, owner_pos);
            let direction = aim.minus(owner_pos).toward(local_ai[2].max(12.0));
            velocity = if direction.length() > 0.01 {
                direction
            } else {
                Vec2 { x: 12.0, y: 0.0 }
            };
            // local_ai[0] 从「旋转角度」改成「飞行帧计数」，local_ai[1]=1 表示飞行中，
            // local_ai[2] 保留抛出速度。
            set(
                game.local_ai,
                instance,
                [0.0_f32, 1.0, local_ai[2].max(12.0)],
            );
            report(
                &entry.owner,
                format!("Flail released {}", ident(game, instance)).as_bytes(),
            );
        } else if local_ai[1] == 1.0 {
            if held {
                // case 1：飞行中再按住 → 悬挂（速度打两折，之后受重力）
                set(game.local_ai, instance, [0.0_f32, 6.0, 0.0]);
                velocity = Vec2 {
                    x: velocity.x * 0.2,
                    y: velocity.y * 0.2,
                };
                report(
                    &entry.owner,
                    format!("Flail held {}", ident(game, instance)).as_bytes(),
                );
            } else {
                let frames = local_ai[0] + 1.0;
                if frames >= 10.0 || dist >= o.range {
                    // case 1 → case 2：松手后不管也会自己收回
                    set(game.local_ai, instance, [0.0_f32, 2.0, 0.0]);
                    velocity = Vec2 {
                        x: velocity.x * 0.3,
                        y: velocity.y * 0.3,
                    };
                } else {
                    set(game.local_ai, instance, [frames, 1.0, local_ai[2]]);
                }
            }
        } else if local_ai[1] == 6.0 {
            if !held || dist > o.range + 160.0 {
                // case 6：松手（或者被拉得太远）→ 转 4 快速收回
                set(game.local_ai, instance, [0.0_f32, 4.0, 0.0]);
                report(
                    &entry.owner,
                    format!("Flail retracting {}", ident(game, instance)).as_bytes(),
                );
            } else {
                // 按住期间像原版的 channel 一样把物品使用时间顶上，
                // 否则 itemTime 归零会让游戏再生成一个链球。
                keep_held(game, owner);
                // 原版链球没有存活时间限制：按住时既挂在空中也躺在原地，
                // 所以每帧把剩余时间续上，不然 240 帧后会在玩家脚边凭空消失。
                set(game.time, instance, o.lifetime);
                velocity = Vec2 {
                    x: velocity.x * 0.95,
                    y: velocity.y + 0.8,
                };
            }
        } else if local_ai[1] == 4.0 {
            // case 4：抽回，原版这里关掉方块碰撞，直接穿回玩家身上
            if dist <= 48.0 {
                despawn(game, entry, instance, "flail retracted");
                return None;
            }
            set(game.tile, instance, false);
            velocity = owner_pos.minus(pos).toward(48.0);
        } else if local_ai[1] >= 2.0 {
            // case 2：朝玩家收回（原版这里不改 tileCollide，保持默认的方块碰撞）
            if !held && dist < 16.0 {
                despawn(game, entry, instance, "flail returned");
                return None;
            }
            if held {
                set(game.local_ai, instance, [0.0_f32, 6.0, 0.0]);
                velocity = Vec2 {
                    x: velocity.x * 0.2,
                    y: velocity.y * 0.2,
                };
            } else {
                velocity = owner_pos.minus(pos).toward(16.0);
            }
        }
    }
    let mut frame = ProjectileFrame {
        x: pos.x,
        y: pos.y,
        velocity_x: velocity.x,
        velocity_y: velocity.y,
        owner_x: owner_pos.x,
        owner_y: owner_pos.y,
        aim_x: aim.x,
        aim_y: aim.y,
        damage: read(game.damage, instance)?,
        time_left: read(game.time, instance)?,
        holding_use: held,
        despawn: false,
    };
    if let Some(callback) = o.on_tick {
        callback(&mut frame);
    }
    if frame.despawn {
        despawn(game, entry, instance, "mod requested despawn");
        return None;
    }
    if frame.velocity_x.is_finite() && frame.velocity_y.is_finite() {
        let mut movement = Vec2 {
            x: frame.velocity_x.clamp(-100.0, 100.0),
            y: frame.velocity_y.clamp(-100.0, 100.0),
        };
        if matches!(o.behavior, Behavior::Flail | Behavior::Boomerang) && o.tile_collide {
            let state = read::<[f32; 3]>(game.local_ai, instance).unwrap_or_default();
            if o.behavior == Behavior::Boomerang || (state[1] != 0.0 && state[1] != 4.0) {
                movement = own_ground_motion(game, entry, instance, state, movement);
            }
        }
        set(game.velocity, instance, movement);
    }
    set(game.damage, instance, frame.damage.clamp(0, 100_000));
    set(game.time, instance, frame.time_left.clamp(1, 36_000));
    Some(())
}

unsafe fn matching_held_projectile(game: &Game, owner: Handle, projectile: c_int) -> bool {
    invoke::<Handle>(game.held, owner)
        .filter(|item| !item.is_null())
        .and_then(|item| read::<c_int>(game.item_shoot, item))
        == Some(projectile)
}

unsafe fn within_minion_budget(
    game: &Game,
    instance: Handle,
    owner: Handle,
    owner_id: c_int,
) -> bool {
    let capacity = read::<c_int>(game.max_minions, owner).unwrap_or(0);
    if capacity <= 0 {
        return false;
    }
    let Some(array) = read::<Handle>(game.projectiles, ptr::null_mut()).filter(|a| !a.is_null())
    else {
        return false;
    };
    let my_slot = read::<c_int>(game.slot, instance).unwrap_or(0).max(0);
    let mut occupied = 0i32;
    for slot in 0..patchlib_array_length.unwrap()(array).min(1000) as c_int {
        let Some(projectile) = element(array, slot) else {
            continue;
        };
        if projectile != instance
            && read::<bool>(game.active, projectile) == Some(true)
            && read::<bool>(game.minion, projectile) == Some(true)
            && read::<c_int>(game.owner, projectile) == Some(owner_id)
        {
            if slot > my_slot
                && read::<c_int>(game.kind, projectile) == read::<c_int>(game.kind, instance)
            {
                continue;
            }
            occupied = occupied.saturating_add(
                read::<c_int>(game.minion_slots, projectile)
                    .unwrap_or(1)
                    .max(1),
            );
            if occupied >= capacity {
                return false;
            }
        }
    }
    true
}

unsafe fn find_target(game: &Game, owner: Handle, position: Vec2, range: f32) -> Option<Vec2> {
    let array = read::<Handle>(game.npcs, ptr::null_mut())?;
    if array.is_null() {
        return None;
    }
    let priority = read::<c_int>(game.minion_target, owner).unwrap_or(-1);
    let mut best = None;
    let mut distance = range;
    for i in 0..patchlib_array_length?(array).min(200) as c_int {
        let Some(npc) = element(array, i) else {
            continue;
        };
        if read::<bool>(game.npc_active, npc) != Some(true)
            || read::<bool>(game.npc_friendly, npc) != Some(false)
            || read::<bool>(game.npc_immune, npc) != Some(false)
            || read::<c_int>(game.npc_life, npc).unwrap_or(0) <= 0
        {
            continue;
        }
        let Some(target) = center(game, npc) else {
            continue;
        };
        let candidate = target.minus(position).length();
        if i == priority && candidate < range {
            return Some(target);
        }
        if candidate < distance {
            distance = candidate;
            best = Some(target);
        }
    }
    best
}

unsafe fn beam_data(instance: Handle) -> Option<(Vec2, Vec2, f32)> {
    let game = GAME.get()?;
    if instance.is_null() || read::<bool>(game.active, instance) != Some(true) {
        return None;
    }
    let id = read::<c_int>(game.kind, instance)?;
    let spec = registry()
        .lock()
        .unwrap()
        .values()
        .flatten()
        .find(|entry| id > 0 && entry.raw.id == id)?
        .options;
    if spec.behavior != Behavior::Beam {
        return None;
    }
    let start = center(game, instance)?;
    let [_, x, y] = read::<[f32; 3]>(game.local_ai, instance)?;
    let direction = Vec2 { x, y };
    if direction.length() < 0.01 {
        return None;
    }
    Some((
        start,
        start.plus(direction.toward(spec.range)),
        spec.beam_width,
    ))
}

extern "C" fn beam_draw(_: Handle, args: *mut Handle, _: *const c_void, _: Handle) -> bool {
    if args.is_null() {
        return false;
    }
    unsafe {
        let projectile = args.read().cast::<Handle>();
        if projectile.is_null() {
            return false;
        }
        let instance = projectile.read_unaligned();
        if instance.is_null() {
            return false;
        }
        let game = GAME.get().unwrap();
        let id = read::<c_int>(game.kind, instance).unwrap_or(0);
        let flail =
            registry().lock().unwrap().values().flatten().any(|entry| {
                id > 0 && entry.raw.id == id && entry.options.behavior == Behavior::Flail
            });
        let Some(batch) =
            read::<Handle>(game.batch, ptr::null_mut()).filter(|batch| !batch.is_null())
        else {
            return false;
        };
        let beam = BEAM.get().unwrap();
        if flail {
            if let Some((start, end)) = chain_ends(game, instance) {
                let color = u32::from_le_bytes([154, 164, 182, 225]);
                (beam.line)(batch, start, end, color, color, 2.0, ptr::null_mut());
            }
            return false;
        }
        let Some((start, end, width)) = beam_data(instance) else {
            return false;
        };
        for (color, thickness) in [
            (u32::from_le_bytes([102, 150, 255, 235]), width),
            (u32::from_le_bytes([223, 248, 255, 255]), width * 0.35),
        ] {
            (beam.line)(batch, start, end, color, color, thickness, ptr::null_mut());
        }
        true
    }
}

unsafe fn chain_ends(game: &Game, instance: Handle) -> Option<(Vec2, Vec2)> {
    if read::<bool>(game.active, instance) != Some(true) {
        return None;
    }
    let owner = read::<c_int>(game.owner, instance)?;
    let player = element(read::<Handle>(game.players, ptr::null_mut())?, owner)?;
    Some((center(game, player)?, center(game, instance)?))
}

fn item_for(id: c_int, action: impl FnOnce(&Entry)) {
    let entries = items().lock().unwrap();
    if let Some(entry) = entries
        .values()
        .flatten()
        .find(|entry| id > 0 && entry.raw.id == id && entry.projectile.is_some())
    {
        action(entry);
    }
}

extern "C" fn before_input(player: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe {
        let game = GAME.get().unwrap();
        if !is_local(game, player) {
            return false;
        }
        if let Some(item) = held_item(game, player) {
            let id = read::<c_int>(game.item_type, item).unwrap_or(0);
            item_for(id, |entry| set_shot(entry, item));
        }
    }
    false
}

extern "C" fn refresh_ammo(_: Handle, _: *mut Handle, result: Handle, _: *const c_void) {
    if result.is_null() {
        return;
    }
    unsafe {
        let item = result.cast::<Handle>().read_unaligned();
        if item.is_null() {
            return;
        }
        let id = read::<c_int>(GAME.get().unwrap().item_type, item).unwrap_or(0);
        item_for(id, |entry| set_shot(entry, item));
    }
}

unsafe fn is_local(game: &Game, player: Handle) -> bool {
    !player.is_null()
        && read::<c_int>(game.net, ptr::null_mut()) == Some(0)
        && invoke::<Handle>(game.local, ptr::null_mut()) == Some(player)
}

unsafe fn held_item(game: &Game, player: Handle) -> Option<Handle> {
    invoke::<Handle>(game.held, player).filter(|item| !item.is_null())
}

unsafe fn mana(game: &Game, player: Handle, mut cost: c_int, mut pay: bool) -> bool {
    if cost == 0 {
        return true;
    }
    let mut blocked = false;
    let mut available = false;
    let mut args = [
        ptr::from_mut(&mut cost).cast(),
        ptr::from_mut(&mut pay).cast(),
        ptr::from_mut(&mut blocked).cast(),
    ];
    call(game.check_mana, player, &mut available, &mut args) && available
}

fn report(owner: &CStr, message: &[u8]) {
    let logs = items()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .and_then(|entries| entries.first())
        .and_then(|entry| entry.logs.clone());
    if let Some(logs) = logs {
        unsafe { crate::write_log(logs.as_ptr(), 0, message.as_ptr(), message.len()) };
    }
}

unsafe fn attach(game: &Game, entry: &Registered, instance: Handle, position: Vec2) {
    set(
        game.position,
        instance,
        position.minus(Vec2 {
            x: entry.width as f32 * 0.5,
            y: entry.height as f32 * 0.5,
        }),
    );
}

unsafe fn keep_held(game: &Game, owner: Handle) {
    set(
        game.item_time,
        owner,
        read::<i32>(game.item_time, owner).unwrap_or(0).max(2),
    );
    set(
        game.item_animation,
        owner,
        read::<i32>(game.item_animation, owner).unwrap_or(0).max(2),
    );
}

unsafe fn release_attack(
    game: &Game,
    item: Handle,
    projectile: i32,
) -> Option<rustloader_sdk::ItemAttack> {
    let id = read::<i32>(game.item_type, item)?;
    let items = items().lock().unwrap();
    let entry = items
        .values()
        .flatten()
        .find(|entry| id > 0 && entry.raw.id == id)?;
    let (name, trigger) = entry.projectile.as_ref()?;
    if *trigger == 1 && projectile_id(&entry.owner, name) == Some(projectile) {
        entry.attack
    } else {
        None
    }
}

unsafe fn beam_hits(
    game: &Game,
    entry: &Registered,
    projectile: Handle,
    owner: i32,
    start: Vec2,
    direction: Vec2,
    new: bool,
) {
    let Some(beam) = BEAM.get() else {
        return;
    };
    let Some(array) = read::<Handle>(game.npcs, ptr::null_mut()).filter(|array| !array.is_null())
    else {
        return;
    };
    let end = start.plus(direction.toward(entry.options.range));
    let damage = read::<i32>(game.damage, projectile).unwrap_or(0);
    if damage <= 0 || direction.length() < 0.01 {
        return;
    }
    if new {
        report(&entry.owner, b"Player beam started");
    }
    for slot in 0..patchlib_array_length.unwrap()(array).min(200) as i32 {
        let Some(target) = element(array, slot) else {
            continue;
        };
        if read::<bool>(game.npc_active, target) != Some(true)
            || read::<bool>(game.npc_friendly, target) != Some(false)
            || read::<bool>(game.npc_immune, target) != Some(false)
            || read::<i32>(game.npc_life, target).unwrap_or(0) <= 0
        {
            continue;
        }
        let (Some(position), Some(width), Some(height)) = (
            read::<Vec2>(game.position, target),
            read::<i32>(game.width, target),
            read::<i32>(game.height, target),
        ) else {
            continue;
        };
        if !(beam.intersects)(
            position,
            Vec2 {
                x: width as f32,
                y: height as f32,
            },
            start,
            end,
            entry.options.beam_width,
            &mut 0.0,
            ptr::null_mut(),
        ) {
            continue;
        }
        let mut damage = damage;
        let mut knockback = 0.0_f32;
        let mut hit_direction = if position.x >= start.x { 1_i32 } else { -1 };
        let (mut critical, mut from_net, mut owner) = (false, false, owner);
        let mut dealt = 0_i32;
        let mut args = [
            ptr::from_mut(&mut damage).cast(),
            ptr::from_mut(&mut knockback).cast(),
            ptr::from_mut(&mut hit_direction).cast(),
            ptr::from_mut(&mut critical).cast(),
            ptr::from_mut(&mut from_net).cast(),
            ptr::from_mut(&mut owner).cast(),
        ];
        if call(game.strike, target, &mut dealt, &mut args) && dealt > 0 {
            let message = format!("Player beam hit NPC: slot {slot}, damage {dealt}");
            report(&entry.owner, message.as_bytes());
            hit_npc(
                ptr::from_ref(&entry.raw).cast_mut(),
                projectile,
                target,
                dealt,
                hit_direction,
                false,
            );
        }
    }
}

/// 该 owner 名下还剩多少弹幕条目（回滚后应为 0）。
pub(crate) fn count(owner: &CStr) -> usize {
    registry()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .map_or(0, |entries| entries.len())
}

pub(super) fn remove(owner: &CStr) -> bool {
    let Some(mut entries) = registry().lock().unwrap().remove(owner.to_bytes()) else {
        return true;
    };
    entries.retain_mut(|entry| !unsafe {
        weapon::terraria_projectile_manager_unregister_projectile.unwrap()(&mut entry.raw)
    });
    if entries.is_empty() {
        true
    } else {
        registry()
            .lock()
            .unwrap()
            .insert(owner.to_bytes().to_vec(), entries);
        false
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

unsafe fn own_ground_motion(
    game: &Game,
    entry: &Registered,
    projectile: Handle,
    mut state: [f32; 3],
    mut movement: Vec2,
) -> Vec2 {
    let Some(mut position) = read::<Vec2>(game.position, projectile) else {
        return movement;
    };
    let (mut width, mut height) = (entry.width, entry.height);
    let (mut fall_through, mut fall2, mut grav, mut ignore_doors, mut ignore_platforms, mut hoik) =
        (false, false, 1_i32, false, false, true);
    let mut args = [
        ptr::from_mut(&mut position).cast(),
        ptr::from_mut(&mut movement).cast(),
        ptr::from_mut(&mut width).cast(),
        ptr::from_mut(&mut height).cast(),
        ptr::from_mut(&mut fall_through).cast(),
        ptr::from_mut(&mut fall2).cast(),
        ptr::from_mut(&mut grav).cast(),
        ptr::from_mut(&mut ignore_doors).cast(),
        ptr::from_mut(&mut ignore_platforms).cast(),
        ptr::from_mut(&mut hoik).cast(),
    ];
    let mut clipped = movement;
    if !call(
        *FLAIL_COLLISION.get().unwrap(),
        ptr::null_mut(),
        &mut clipped,
        &mut args,
    ) || !clipped.x.is_finite()
        || !clipped.y.is_finite()
    {
        return Vec2::default();
    }
    let impacted = (movement.x - clipped.x).abs() > 0.01 || (movement.y - clipped.y).abs() > 0.01;
    if entry.options.behavior == Behavior::Boomerang {
        // 回旋镖撞墙就回头（原版行为），不切到链球的 4/6 状态。
        if impacted && state[1] == 0.0 {
            set(game.local_ai, projectile, [0.0_f32, 2.0, 0.0]);
            report(&entry.owner, b"Boomerang bounced");
        }
        return clipped;
    }
    if state[1] == 6.0 && impacted && movement.y > 0.0 && state[2] == 0.0 {
        state[2] = 1.0;
        set(game.local_ai, projectile, state);
        report(&entry.owner, b"Flail landed: suspended projectile retained");
    } else if impacted && state[1] == 1.0 {
        set(game.local_ai, projectile, [0.0_f32, 2.0, 0.0]);
    } else if impacted && state[1] == 2.0 && clipped.length() < 0.2 {
        set(game.local_ai, projectile, [0.0_f32, 4.0, 0.0]);
    }
    clipped
}

extern "C" fn block_duplicate_flail(
    player: Handle,
    args: *mut Handle,
    _: *const c_void,
    _: Handle,
) -> bool {
    unsafe {
        if args.is_null() {
            return false;
        }
        let game = GAME.get().unwrap();
        if !is_local(game, player) {
            return false;
        }
        let item = args.add(1).read().cast::<Handle>();
        if item.is_null() || item.read_unaligned().is_null() {
            return false;
        }
        let id = read::<i32>(game.item_shoot, item.read_unaligned()).unwrap_or(0);
        let is_flail =
            registry().lock().unwrap().values().flatten().any(|entry| {
                id > 0 && entry.raw.id == id && entry.options.behavior == Behavior::Flail
            });
        if !is_flail {
            return false;
        }
        let Some(owner) = read::<i32>(game.slot, player) else {
            return false;
        };
        let Some(array) =
            read::<Handle>(game.projectiles, ptr::null_mut()).filter(|arr| !arr.is_null())
        else {
            return false;
        };
        (0..patchlib_array_length.unwrap()(array).min(1000) as i32)
            .filter_map(|slot| element(array, slot))
            .any(|p| {
                read::<bool>(game.active, p) == Some(true)
                    && read::<i32>(game.owner, p) == Some(owner)
                    && read::<i32>(game.kind, p) == Some(id)
            })
    }
}

extern "C" fn projectile_killed(raw: *mut Projectile, instance: Handle) {
    unsafe {
        let entry = &*raw.cast::<Registered>();
        if instance.is_null() {
            return;
        }
        let label = label(entry.options.behavior);
        let game = GAME.get().unwrap();
        let state = read::<[f32; 3]>(game.local_ai, instance).unwrap_or_default()[1];
        let time = read::<i32>(game.time, instance).unwrap_or(-1);
        report(
            &entry.owner,
            format!(
                "{label} on_kill: {} state {state}, timeLeft {time}",
                ident(game, instance)
            )
            .as_bytes(),
        );
    }
}
