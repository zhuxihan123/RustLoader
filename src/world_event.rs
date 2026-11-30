use super::*;
use rustloader_sdk::{
    EventEndCondition, EventEndMode, EventEnvironment, EventOptions, EventProgress, EventRules,
};

#[derive(Clone, Copy)]
struct Game {
    player: usize,
    day: usize,
    menu: usize,
    net: usize,
    dead: usize,
    pos: usize,
    array: usize,
    active: usize,
    kind: usize,
    slot: usize,
    announce: usize,
    hardmode: usize,
    eye_defeated: usize,
    max_health: usize,
}

static GAME: OnceLock<Game> = OnceLock::new();

#[derive(Clone)]
struct Config {
    options: EventOptions,
    name: String,
    logs: CString,
    next_roll: u64,
    rules: EventRules,
    ending: Option<(EventEndMode, EventEndCondition)>,
    visuals: c_int,
    icon: Option<std::sync::Arc<EventIcon>>,
}
struct Encounter {
    owner: Vec<u8>,
    npc: c_int,
    wave: c_int,
    wave_size: c_int,
    kills: c_int,
    wave_start_kills: c_int,
    started: u64,
    deadline: u64,
    targets: HashMap<c_int, usize>,
}
#[derive(Default)]
struct State {
    config: HashMap<Vec<u8>, Config>,
    active: Option<Encounter>,
    ticks: u64,
    random: u64,
}
static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(Default::default)
}

pub(crate) unsafe extern "C" fn register(
    owner: *const c_char,
    name: *const c_char,
    options: *const EventOptions,
) -> c_int {
    let (Some(options), false, false) = (options.as_ref(), owner.is_null(), name.is_null()) else {
        return INVALID;
    };
    if !(1..=8).contains(&options.waves)
        || !(1..=8).contains(&options.enemies_per_wave)
        || !(600..=36_000).contains(&options.wave_timeout_ticks)
        || !(600..=216_000).contains(&options.random_interval_ticks)
        || !(0..=10_000).contains(&options.random_chance_per_10k)
        || !(0..=1).contains(&options.random_night_only)
    {
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
    let name = CStr::from_ptr(name).to_string_lossy();
    if name.trim().is_empty() || name.len() > 120 {
        return INVALID;
    }
    let registry = entries().lock().unwrap();
    let Some(entry) = registry
        .get(owner.to_bytes())
        .filter(|e| e.npc_registered && !e.data.options.town && !e.data.options.boss)
    else {
        return INVALID;
    };
    if install().is_none() {
        entry.data.log(2, "World event hooks unavailable");
        return ERROR;
    }
    let logs = entry.data.logs.clone();
    drop(registry);
    let mut state = state().lock().unwrap();
    let next_roll = state.ticks + options.random_interval_ticks as u64;
    match state.config.entry(owner.to_bytes().to_vec()) {
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert(Config {
                options: *options,
                name: name.into_owned(),
                logs,
                next_roll,
                ending: None,
                visuals: 0,
                icon: None,
                rules: EventRules {
                    show_waves: true,
                    can_start: None,
                    random_chance: None,
                },
            });
            OK
        }
        _ => INVALID,
    }
}

pub(crate) unsafe extern "C" fn set_rules(owner: *const c_char, rules: *const EventRules) -> c_int {
    let (Some(rules), false) = (rules.as_ref(), owner.is_null()) else {
        return INVALID;
    };
    let mut state = state().lock().unwrap();
    let Some(config) = state.config.get_mut(CStr::from_ptr(owner).to_bytes()) else {
        return INVALID;
    };
    config.rules = *rules;
    OK
}

pub(crate) unsafe extern "C" fn set_end(
    owner: *const c_char,
    mode: c_int,
    condition: EventEndCondition,
) -> c_int {
    if owner.is_null() {
        return INVALID;
    }
    let mode = match mode {
        0 => EventEndMode::ClearWaves,
        1 => EventEndMode::Survive,
        2 => EventEndMode::ScoreFinalWave,
        _ => return INVALID,
    };
    let mut state = state().lock().unwrap();
    let Some(config) = state.config.get_mut(CStr::from_ptr(owner).to_bytes()) else {
        return INVALID;
    };
    config.ending = Some((mode, condition));
    OK
}

impl Config {
    fn open_phase(&self, wave: c_int) -> bool {
        match self.ending.map(|(mode, _)| mode) {
            Some(EventEndMode::Survive) => true,
            Some(EventEndMode::ScoreFinalWave) => wave == self.options.waves,
            _ => false,
        }
    }

    fn shows_score(&self, wave: c_int) -> bool {
        matches!(self.ending, Some((EventEndMode::ScoreFinalWave, _))) && self.open_phase(wave)
    }
}

unsafe fn install() -> Option<()> {
    let mut hooks = HOUSING_HOOKS.lock().unwrap();
    if hooks[25].is_some() {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let field = weapon::patchlib_type_get_field?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let hook = weapon::patchlib_install_prepost_hook?;
    weapon::patchlib_method_invoke_args?;
    patchlib_field_get_value?;
    patchlib_array_length?;
    patchlib_array_at?;
    patchlib_string_create?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (main, npc, entity, player) = (
        class(c"Main"),
        class(c"NPC"),
        class(c"Entity"),
        class(c"Player"),
    );
    if [main, npc, entity, player].contains(&ptr::null_mut()) {
        return None;
    }
    let get = |class, name: &CStr| field(class, name.as_ptr()) as usize;
    let find = |class, name: &CStr, count| method(class, name.as_ptr(), count) as usize;
    let game = Game {
        player: find(main, c"get_LocalPlayer", 0),
        day: get(main, c"dayTime"),
        menu: find(main, c"get_gameMenu", 0),
        net: get(main, c"netMode"),
        dead: get(player, c"dead"),
        pos: get(entity, c"position"),
        array: get(main, c"npc"),
        active: get(npc, c"active"),
        kind: get(npc, c"type"),
        slot: get(entity, c"whoAmI"),
        announce: find(main, c"NewText", 5),
        hardmode: get(main, c"hardMode"),
        eye_defeated: get(npc, c"downedBoss1"),
        max_health: get(player, c"statLifeMax2"),
    };
    let update = find(main, c"DoUpdateInWorld", 0);
    if [
        game.player,
        game.day,
        game.menu,
        game.net,
        game.dead,
        game.pos,
        game.array,
        game.active,
        game.kind,
        game.slot,
        game.announce,
        game.hardmode,
        game.eye_defeated,
        game.max_health,
        update,
    ]
    .contains(&0)
    {
        return None;
    }
    install_hud(main, &mut hooks)?;
    let _ = GAME.set(game);
    let id = hook(update as Handle, None, Some(after_update));
    if id < 0 {
        return None;
    }
    hooks[25] = Some(id);
    Some(())
}

pub(super) fn reset() {
    EVENT_ALPHA.set(0.0);
    crate::audio::stop_event_music();
    let mut state = state().lock().unwrap();
    state.active = None;
    state.ticks = 0;
    for config in state.config.values_mut() {
        config.next_roll = config.options.random_interval_ticks as u64;
    }
}

pub(crate) fn remove(owner: &CStr) {
    let mut state = state().lock().unwrap();
    if state
        .active
        .as_ref()
        .is_some_and(|event| event.owner == owner.to_bytes())
    {
        state.active = None;
        crate::audio::stop_event_music();
    }
    state.config.remove(owner.to_bytes());
}

pub(super) unsafe fn summon(owner: &CStr, npc: c_int, pos: Vec2, player: Handle) -> bool {
    let mut state = state().lock().unwrap();
    let Some(config) = state.config.get(owner.to_bytes()).cloned() else {
        return false;
    };
    if vanilla_event_active() {
        announce("原版入侵或月亮事件正在进行");
    } else if state.active.is_some() {
        announce("已经有一个自定义事件在进行");
    } else if config
        .rules
        .can_start
        .is_some_and(|rule| !rule(environment(GAME.get().unwrap(), player, true)))
    {
        announce(&format!("{}的开启条件尚未满足", config.name));
    } else {
        start(
            &mut state,
            owner.to_bytes().to_vec(),
            &config,
            npc,
            pos,
            "manual",
        );
    }
    true
}

pub(super) unsafe fn defeated(npc: Handle) {
    let Some(game) = GAME.get() else {
        return;
    };
    let mut state = state().lock().unwrap();
    if let Some(event) = &mut state.active {
        if let Some(slot) = read::<c_int>(game.slot as Handle, npc) {
            if event.targets.get(&slot) == Some(&(npc as usize)) {
                event.targets.remove(&slot);
                event.kills = event.kills.saturating_add(1);
                let owner = event.owner.clone();
                let wave = event.wave;
                let points = event.kills - event.wave_start_kills;
                if let Some(config) = state
                    .config
                    .get(&owner)
                    .filter(|config| config.shows_score(wave))
                {
                    log(config, &format!("Event final score: {points}"));
                }
            }
        }
    }
}

extern "C" fn after_update(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    unsafe { tick() }
}

unsafe fn tick() {
    let game = GAME.get().unwrap();
    if read::<c_int>(game.net as Handle, ptr::null_mut()) != Some(0)
        || call_static::<bool>(game.menu) != Some(false)
    {
        return;
    }
    let Some(player) = call_static::<Handle>(game.player).filter(|p| !p.is_null()) else {
        return;
    };
    let Some(pos) = read::<Vec2>(game.pos as Handle, player) else {
        return;
    };
    let mut state = state().lock().unwrap();
    if state.config.is_empty() {
        return;
    }
    state.ticks += 1;
    let now = state.ticks;
    let alive = read::<bool>(game.dead as Handle, player) == Some(false);
    if let Some(mut event) = state.active.take() {
        let config = state.config[&event.owner].clone();
        let open_phase = config.open_phase(event.wave);
        let custom_end = config.ending.is_some_and(|(_, condition)| {
            condition(EventProgress {
                environment: environment(game, player, false),
                elapsed_ticks: now - event.started,
                wave: event.wave,
                total_kills: event.kills,
                score: if config.shows_score(event.wave) {
                    event.kills - event.wave_start_kills
                } else {
                    0
                },
            })
        });
        if vanilla_event_active() {
            conclude(&mut state, &event, &config, "原版事件开始");
        } else if !alive {
            conclude(&mut state, &event, &config, "玩家阵亡");
        } else if custom_end {
            finish(&mut state, &event, &config, "custom condition");
        } else if open_phase {
            event
                .targets
                .retain(|&slot, identity| target(game, event.npc, slot, *identity).is_some());
            if event.targets.is_empty() && now >= event.deadline {
                // Back off briefly when the native NPC pool is full, then retry.
                spawn_batch(&mut event, &config, pos);
                event.deadline = now + 60;
            }
            state.active = Some(event);
        } else if event.targets.is_empty() {
            if event.wave == config.options.waves {
                finish(&mut state, &event, &config, "all waves cleared");
            } else if spawn_wave(&mut event, &config, now, pos) {
                report_wave(&event, &config);
                state.active = Some(event);
            } else {
                conclude(&mut state, &event, &config, "刷怪失败");
            }
        } else if now >= event.deadline || !targets_present(game, &event) {
            conclude(&mut state, &event, &config, "超时或敌人离场");
        } else {
            state.active = Some(event);
        }
        return;
    }
    if !alive || vanilla_event_active() {
        return;
    }
    let env = environment(game, player, false);
    let due: Vec<_> = state
        .config
        .iter_mut()
        .filter_map(|(owner, config)| {
            let options = config.options;
            if (options.random_chance_per_10k == 0 && config.rules.random_chance.is_none())
                || (options.random_night_only != 0 && !env.is_night)
                || now < config.next_roll
            {
                return None;
            }
            config.next_roll = now + options.random_interval_ticks as u64;
            Some((owner.clone(), config.clone()))
        })
        .collect();
    for (owner, config) in due {
        if config.rules.can_start.is_some_and(|rule| !rule(env)) {
            log(&config, "Event skipped: custom conditions not met");
            continue;
        }
        let chance = config
            .rules
            .random_chance
            .map_or(config.options.random_chance_per_10k, |chance| chance(env))
            .clamp(0, 10_000);
        let roll = next_roll(&mut state.random);
        log(
            &config,
            &format!("Event random roll {roll}/10000; threshold {}", chance),
        );
        if roll >= chance as u32 {
            continue;
        }
        let npc = entries()
            .lock()
            .unwrap()
            .get(&owner)
            .filter(|e| e.npc_registered)
            .map(|e| e.npc.raw.id);
        if let Some(npc) = npc.filter(|id| *id > 0) {
            start(&mut state, owner, &config, npc, pos, "random");
            break;
        }
    }
}

unsafe fn environment(game: &Game, player: Handle, manual: bool) -> EventEnvironment {
    let statics = ptr::null_mut();
    EventEnvironment {
        manual,
        is_night: read::<bool>(game.day as Handle, statics) == Some(false),
        hardmode: read::<bool>(game.hardmode as Handle, statics) == Some(true),
        eye_defeated: read::<bool>(game.eye_defeated as Handle, statics) == Some(true),
        max_health: read::<c_int>(game.max_health as Handle, player).unwrap_or(0),
    }
}

fn next_roll(random: &mut u64) -> u32 {
    if *random == 0 {
        *random = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |time| (time.as_nanos() as u64) | 1);
    }
    *random ^= *random << 13;
    *random ^= *random >> 7;
    *random ^= *random << 17;
    (*random % 10_000) as u32
}

fn postpone(state: &mut State, owner: &[u8]) {
    if let Some(config) = state.config.get_mut(owner) {
        config.next_roll = state.ticks + config.options.random_interval_ticks as u64;
    }
}

unsafe fn start(
    state: &mut State,
    owner: Vec<u8>,
    config: &Config,
    npc: c_int,
    pos: Vec2,
    trigger: &str,
) {
    EVENT_ALPHA.set(0.0);
    let mut event = Encounter {
        owner,
        npc,
        wave: 0,
        wave_size: 0,
        kills: 0,
        wave_start_kills: 0,
        started: state.ticks,
        deadline: 0,
        targets: HashMap::new(),
    };
    if spawn_wave(&mut event, config, state.ticks, pos) {
        announce(&format!("{}已经到达！", config.name));
        log(config, &format!("Event started: {trigger}"));
        report_wave(&event, config);
        state.active = Some(event);
    } else {
        conclude(state, &event, config, "刷怪失败");
    }
}

unsafe fn npc_at(game: &Game, slot: c_int) -> Option<Handle> {
    let index = usize::try_from(slot).ok()?;
    let array = static_array(game.array as Handle);
    if array.is_null() || index >= patchlib_array_length?(array) {
        return None;
    }
    let mut npc: Handle = ptr::null_mut();
    (patchlib_array_at?(array, index, ptr::from_mut(&mut npc).cast()) && !npc.is_null())
        .then_some(npc)
}

unsafe fn spawn_batch(event: &mut Encounter, config: &Config, pos: Vec2) {
    let game = GAME.get().unwrap();
    let spawn = terraria_npc_manager_spawn.unwrap();
    for index in 0..config.options.enemies_per_wave {
        let side = if index % 2 == 0 { 1.0 } else { -1.0 };
        let x = (pos.x + side * (120.0 + (index / 2) as f32 * 44.0)).max(16.0);
        let slot = spawn(event.npc, x, (pos.y - 24.0).max(16.0));
        if let Some(npc) = npc_at(game, slot) {
            event.targets.insert(slot, npc as usize);
        }
    }
}

unsafe fn spawn_wave(event: &mut Encounter, config: &Config, now: u64, pos: Vec2) -> bool {
    spawn_batch(event, config, pos);
    if event.targets.len() != config.options.enemies_per_wave as usize {
        return false;
    }
    event.wave += 1;
    event.wave_start_kills = event.kills;
    event.wave_size = event.targets.len() as c_int;
    event.deadline = now
        + if config.open_phase(event.wave) {
            60
        } else {
            config.options.wave_timeout_ticks as u64
        };
    true
}

unsafe fn report_wave(event: &Encounter, config: &Config) {
    if config.shows_score(event.wave) {
        announce(&format!("{}进入最终计分阶段！", config.name));
    } else if config.rules.show_waves {
        announce(&format!(
            "{} 第 {}/{} 波",
            config.name, event.wave, config.options.waves
        ));
    }
    log(
        config,
        &format!(
            "Event wave {}/{}: {} enemies",
            event.wave,
            config.options.waves,
            event.targets.len()
        ),
    );
}

unsafe fn target(game: &Game, kind: c_int, slot: c_int, identity: usize) -> Option<Handle> {
    let npc = npc_at(game, slot)?;
    (npc as usize == identity
        && read::<bool>(game.active as Handle, npc) == Some(true)
        && read::<c_int>(game.kind as Handle, npc) == Some(kind))
    .then_some(npc)
}

unsafe fn targets_present(game: &Game, event: &Encounter) -> bool {
    event
        .targets
        .iter()
        .all(|(&slot, &identity)| target(game, event.npc, slot, identity).is_some())
}

unsafe fn clear_targets(event: &Encounter) {
    let game = GAME.get().unwrap();
    for (&slot, &identity) in &event.targets {
        if let Some(npc) = target(game, event.npc, slot, identity) {
            set(game.active as Handle, npc, false);
        }
    }
    crate::audio::stop_event_music();
}

unsafe fn finish(state: &mut State, event: &Encounter, config: &Config, reason: &str) {
    clear_targets(event);
    if config.shows_score(event.wave) {
        let score = event.kills - event.wave_start_kills;
        announce(&format!("{}结束！最终点数：{score}", config.name));
        log(
            config,
            &format!("Event completed: {reason}; final score {score}"),
        );
    } else {
        announce(&format!("{}已结束！", config.name));
        log(config, &format!("Event completed: {reason}"));
    }
    postpone(state, &event.owner);
}

unsafe fn conclude(state: &mut State, event: &Encounter, config: &Config, reason: &str) {
    clear_targets(event);
    announce(&format!("{}已结束（{reason}）", config.name));
    log(config, &format!("Event ended: {reason}"));
    postpone(state, &event.owner);
}

fn log(config: &Config, message: &str) {
    unsafe {
        crate::write_log(config.logs.as_ptr(), 0, message.as_ptr(), message.len());
    }
}

unsafe fn announce(message: &str) {
    let game = GAME.get().unwrap();
    let Ok(message) = CString::new(message) else {
        return;
    };
    let mut text = patchlib_string_create.unwrap()(message.as_ptr());
    if text.is_null() {
        return;
    }
    let [mut red, mut green, mut blue] = [175_u8, 75, 255];
    let mut local = true;
    let mut args = [
        ptr::from_mut(&mut text).cast(),
        ptr::from_mut(&mut red).cast(),
        ptr::from_mut(&mut green).cast(),
        ptr::from_mut(&mut blue).cast(),
        ptr::from_mut(&mut local).cast(),
    ];
    weapon::patchlib_method_invoke_args.unwrap()(
        game.announce as Handle,
        ptr::null_mut(),
        ptr::null_mut(),
        args.as_mut_ptr(),
    );
}

struct Hud {
    progress: [usize; 5],
    alpha: usize,
    titles: usize,
    title_value: usize,
    invasion: usize,
    moons: [usize; 2],
    new_music: usize,
    music_volume: usize,
    get_text: usize,
    native_score: [usize; 2],
    textures: usize,
}
static HUD: OnceLock<Hud> = OnceLock::new();

struct DrawSnapshot {
    values: [c_int; 5],
    alpha: f32,
    title: Handle,
    old_value: Handle,
    root: Handle,
    replacement: Handle,
    replacement_root: Handle,
    templates: [(Handle, Handle, Handle); 3],
    moon_state: Option<(bool, c_int, f32)>,
    icon: Option<IconSwap>,
}

thread_local! {
    static DRAW: Cell<Option<DrawSnapshot>> = const { Cell::new(None) };
    static EVENT_ALPHA: Cell<f32> = const { Cell::new(0.0) };
}

unsafe fn install_hud(main: Handle, hooks: &mut [Option<i16>; 36]) -> Option<()> {
    let ty = weapon::patchlib_type_get_type?;
    let field = weapon::patchlib_type_get_field?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let install = weapon::patchlib_install_prepost_hook?;
    patchlib_field_set_value?;
    patchlib_object_root?;
    patchlib_object_unroot?;
    town_mood::patchlib_string_cstr?;
    let lang = ty(c"Terraria".as_ptr(), c"Lang".as_ptr());
    let text = ty(c"Terraria.Localization".as_ptr(), c"LocalizedText".as_ptr());
    let utils = ty(c"Terraria".as_ptr(), c"Utils".as_ptr());
    let language = ty(c"Terraria.Localization".as_ptr(), c"Language".as_ptr());
    let npc = ty(c"Terraria".as_ptr(), c"NPC".as_ptr());
    let textures = ty(c"Terraria.GameContent".as_ptr(), c"TextureAssets".as_ptr());
    if lang.is_null() || text.is_null() || utils.is_null() || language.is_null() || npc.is_null() {
        return None;
    }
    let get = |name: &CStr| field(main, name.as_ptr()) as usize;
    let draw = method(main, c"DrawInvasionProgress".as_ptr(), 0);
    let hud = Hud {
        progress: [
            c"invasionProgress",
            c"invasionProgressMax",
            c"invasionProgressIcon",
            c"invasionProgressWave",
            c"invasionProgressDisplayLeft",
        ]
        .map(get),
        alpha: get(c"invasionProgressAlpha"),
        titles: field(lang, c"inter".as_ptr()) as usize,
        title_value: field(text, c"<Value>k__BackingField".as_ptr()) as usize,
        invasion: get(c"invasionType"),
        moons: [c"pumpkinMoon", c"snowMoon"].map(get),
        new_music: get(c"newMusic"),
        music_volume: method(main, c"get_musicVolume".as_ptr(), 0) as usize,
        get_text: method(language, c"GetText".as_ptr(), 1) as usize,
        textures: if textures.is_null() {
            0
        } else {
            field(textures, c"Extra".as_ptr()) as usize
        },
        native_score: [
            field(npc, c"waveNumber".as_ptr()) as usize,
            field(npc, c"waveKills".as_ptr()) as usize,
        ],
    };
    if draw.is_null()
        || hud.progress.contains(&0)
        || hud.moons.contains(&0)
        || hud.native_score.contains(&0)
        || [
            hud.alpha,
            hud.titles,
            hud.title_value,
            hud.invasion,
            hud.new_music,
            hud.music_volume,
            hud.get_text,
        ]
        .contains(&0)
    {
        return None;
    }
    let _ = HUD.set(hud);
    let methods: [(Handle, Option<weapon::Prefix>, Option<weapon::Postfix>); 7] = [
        (draw, Some(before_draw), Some(after_draw)),
        (
            method(utils, c"DrawBorderString".as_ptr(), 8),
            Some(progress_text),
            None,
        ),
        (
            method(utils, c"DrawBorderStringMeasured".as_ptr(), 8),
            Some(progress_text),
            None,
        ),
        (
            method(main, c"UpdateAudio_DecideOnNewMusic".as_ptr(), 0),
            None,
            Some(event_music),
        ),
        (
            method(main, c"UpdateAudio_DecideOnTOWMusic".as_ptr(), 0),
            None,
            Some(event_music),
        ),
        (
            method(language, c"GetTextValue".as_ptr(), 2),
            None,
            Some(localized_progress),
        ),
        (
            method(language, c"GetTextValue".as_ptr(), 3),
            None,
            Some(localized_progress),
        ),
    ];
    if methods.iter().any(|(method, _, _)| method.is_null()) {
        return None;
    }
    for (slot, (method, prefix, postfix)) in hooks[26..33].iter_mut().zip(methods) {
        if slot.is_none() {
            let id = install(method, prefix, postfix);
            if id < 0 {
                return None;
            }
            *slot = Some(id);
        }
    }
    Some(())
}

unsafe fn vanilla_event_active() -> bool {
    let Some(hud) = HUD.get() else {
        return false;
    };
    let statics = ptr::null_mut();
    read::<c_int>(hud.invasion as Handle, statics).unwrap_or(0) != 0
        || hud
            .moons
            .iter()
            .any(|field| read::<bool>(*field as Handle, statics) == Some(true))
}

extern "C" fn before_draw(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    unsafe {
        if vanilla_event_active() {
            return false;
        }
        let hidden = {
            let state = state().lock().unwrap();
            state.active.as_ref().is_some_and(|event| {
                state.config.get(&event.owner).is_some_and(|config| {
                    config.open_phase(event.wave) && !config.shows_score(event.wave)
                })
            })
        };
        if hidden {
            return true;
        }
        prepare_draw();
    }
    false
}

unsafe fn prepare_draw() -> Option<()> {
    let hud = HUD.get()?;
    if vanilla_event_active() {
        return None;
    }
    let (name, kills, max, wave, scoring, icon) = {
        let state = state().lock().unwrap();
        let Some(event) = state.active.as_ref() else {
            EVENT_ALPHA.set(0.0);
            return None;
        };
        let config = state.config.get(&event.owner)?;
        let scoring = config.shows_score(event.wave);
        let (kills, max, wave) = if scoring {
            (event.kills - event.wave_start_kills, 0, event.wave)
        } else if config.rules.show_waves {
            (
                event.wave_size - event.targets.len() as c_int,
                event.wave_size,
                event.wave,
            )
        } else {
            (
                event.kills,
                config.options.waves * config.options.enemies_per_wave,
                0,
            )
        };
        (
            config.name.clone(),
            kills,
            max,
            wave,
            scoring,
            config.icon.clone(),
        )
    };
    let percent = kills.clamp(0, max) * 100 / max.max(1);
    let caption = if scoring {
        format!("第 {wave} 波　点数：{kills}")
    } else {
        caption(wave, percent)
    };
    let title_text = if scoring {
        name
    } else {
        format!("{name} · {caption}")
    };
    let statics = ptr::null_mut();
    let array = static_array(hud.titles as Handle);
    // Pumpkin Moon uses icon 2 / inter[84]. Normal invasion uses icon 4 / inter[88].
    let title_slot = if scoring { 84 } else { 88 };
    if array.is_null() || patchlib_array_length?(array) <= title_slot {
        return None;
    }
    let mut title: Handle = ptr::null_mut();
    if !patchlib_array_at?(array, title_slot, ptr::from_mut(&mut title).cast()) || title.is_null() {
        return None;
    }
    let mut old_value: Handle = ptr::null_mut();
    patchlib_field_get_value?(
        hud.title_value as Handle,
        title,
        ptr::from_mut(&mut old_value).cast(),
    );
    if old_value.is_null() {
        return None;
    }
    let title_text = CString::new(title_text).ok()?;
    let mut new_value = patchlib_string_create?(title_text.as_ptr());
    if new_value.is_null() {
        return None;
    }
    let replacement_text = CString::new(caption.as_str()).ok()?;
    let replacement = patchlib_string_create?(replacement_text.as_ptr());
    if replacement.is_null() {
        return None;
    }
    let replacement_root = patchlib_object_root?(replacement);
    if replacement_root.is_null() {
        return None;
    }
    let root = patchlib_object_root?(old_value);
    if root.is_null() {
        patchlib_object_unroot?(replacement_root);
        return None;
    }
    let mut values = [0; 5];
    for (value, field) in values.iter_mut().zip(hud.progress) {
        *value = read::<c_int>(field as Handle, statics).unwrap_or(0);
    }
    let alpha = read::<f32>(hud.alpha as Handle, statics).unwrap_or(0.0);
    DRAW.set(Some(DrawSnapshot {
        values,
        alpha,
        title,
        old_value,
        root,
        replacement,
        replacement_root,
        icon: icon.and_then(|icon| swap_icon(hud, icon, if scoring { 12 } else { 9 })),
        moon_state: if scoring {
            Some((
                read::<bool>(hud.moons[0] as Handle, statics).unwrap_or(false),
                read::<c_int>(hud.native_score[0] as Handle, statics).unwrap_or(0),
                read::<f32>(hud.native_score[1] as Handle, statics).unwrap_or(0.0),
            ))
        } else {
            None
        },
        templates: [
            c"Game.InvasionPoints",
            c"Game.WaveCleared",
            c"Game.WaveMessage",
        ]
        .map(|key| {
            patch_caption(hud, key, &caption).unwrap_or((
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            ))
        }),
    }));
    patchlib_field_set_value?(
        hud.title_value as Handle,
        title,
        ptr::from_mut(&mut new_value).cast(),
    );
    set(hud.alpha as Handle, statics, EVENT_ALPHA.get());
    let progress = if scoring {
        // The original Pumpkin Moon's final wave, 20, has a zero point target.
        set(hud.moons[0] as Handle, statics, true);
        set(hud.native_score[0] as Handle, statics, 20_i32);
        set(hud.native_score[1] as Handle, statics, kills as f32);
        [kills, 0, 2, 20, 160]
    } else {
        [percent, 100, 4, 0, 160]
    };
    for (value, field) in progress.into_iter().zip(hud.progress) {
        set(field as Handle, statics, value);
    }
    Some(())
}

extern "C" fn after_draw(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    let Some(mut snapshot) = DRAW.take() else {
        return;
    };
    let hud = HUD.get().unwrap();
    unsafe {
        let statics = ptr::null_mut();
        if let Some(mut icon) = snapshot.icon {
            patchlib_array_set.unwrap()(
                icon.array,
                icon.index,
                ptr::from_mut(&mut icon.original.asset).cast(),
            );
        }
        EVENT_ALPHA.set(read::<f32>(hud.alpha as Handle, statics).unwrap_or(0.0));
        if let Some((moon, wave, points)) = snapshot.moon_state {
            set(hud.moons[0] as Handle, statics, moon);
            set(hud.native_score[0] as Handle, statics, wave);
            set(hud.native_score[1] as Handle, statics, points);
        }
        for (value, field) in snapshot.values.into_iter().zip(hud.progress) {
            set(field as Handle, statics, value);
        }
        set(hud.alpha as Handle, statics, snapshot.alpha);
        patchlib_field_set_value.unwrap()(
            hud.title_value as Handle,
            snapshot.title,
            ptr::from_mut(&mut snapshot.old_value).cast(),
        );
        patchlib_object_unroot.unwrap()(snapshot.root);
        patchlib_object_unroot.unwrap()(snapshot.replacement_root);
        for (text, mut original, root) in snapshot.templates.into_iter().rev() {
            if !root.is_null() {
                patchlib_field_set_value.unwrap()(
                    hud.title_value as Handle,
                    text,
                    ptr::from_mut(&mut original).cast(),
                );
                patchlib_object_unroot.unwrap()(root);
            }
        }
    }
}

unsafe fn matches_text(handle: Handle, matches: impl FnOnce(&str) -> bool) -> bool {
    town_mood::read_string(handle)
        .as_deref()
        .is_some_and(matches)
}
extern "C" fn localized_progress(_: Handle, args: *mut Handle, result: Handle, _: *const c_void) {
    if args.is_null() || result.is_null() {
        return;
    }
    DRAW.with(|draw| {
        let snapshot = draw.take();
        if let Some(values) = &snapshot {
            unsafe {
                let key = args.read().cast::<Handle>();
                if !key.is_null()
                    && matches_text(key.read_unaligned(), |key| {
                        matches!(
                            key,
                            "Game.InvasionPoints" | "Game.WaveCleared" | "Game.WaveMessage"
                        )
                    })
                {
                    result.cast::<Handle>().write_unaligned(values.replacement);
                }
            }
        }
        draw.set(snapshot);
    });
}

extern "C" fn progress_text(_: Handle, args: *mut Handle, _: *const c_void, _: Handle) -> bool {
    if args.is_null() {
        return false;
    }
    DRAW.with(|draw| {
        let snapshot = draw.take();
        if let Some(values) = &snapshot {
            unsafe {
                let anchor = args.add(5).read().cast::<f32>();
                let text = args.add(1).read().cast::<Handle>();
                if !text.is_null() && !anchor.is_null() {
                    let x = anchor.read_unaligned();
                    if x == 0.5
                        || (x != 1.0
                            && matches_text(text.read_unaligned(), |text| {
                                text.contains('%')
                                    || text.contains("点数")
                                    || text.contains("points")
                            }))
                    {
                        text.write_unaligned(values.replacement);
                    }
                }
            }
        }
        draw.set(snapshot);
    });
    false
}

fn caption(wave: c_int, percent: c_int) -> String {
    if wave > 0 {
        format!("第 {wave} 波  {percent}%")
    } else {
        format!("{percent}%")
    }
}

unsafe fn patch_caption(hud: &Hud, key: &CStr, caption: &str) -> Option<(Handle, Handle, Handle)> {
    let mut key = patchlib_string_create?(key.as_ptr());
    if key.is_null() {
        return None;
    }
    let mut text: Handle = ptr::null_mut();
    let mut args = [ptr::from_mut(&mut key).cast()];
    if !weapon::patchlib_method_invoke_args?(
        hud.get_text as Handle,
        ptr::null_mut(),
        ptr::from_mut(&mut text).cast(),
        args.as_mut_ptr(),
    ) || text.is_null()
    {
        return None;
    }
    let mut original: Handle = ptr::null_mut();
    patchlib_field_get_value?(
        hud.title_value as Handle,
        text,
        ptr::from_mut(&mut original).cast(),
    );
    if original.is_null() {
        return None;
    }
    let caption = CString::new(caption).ok()?;
    let mut replacement = patchlib_string_create?(caption.as_ptr());
    if replacement.is_null() {
        return None;
    }
    let root = patchlib_object_root?(original);
    if root.is_null() {
        return None;
    }
    patchlib_field_set_value?(
        hud.title_value as Handle,
        text,
        ptr::from_mut(&mut replacement).cast(),
    );
    Some((text, original, root))
}

extern "C" fn event_music(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    unsafe {
        let (Some(hud), Some(game)) = (HUD.get(), GAME.get()) else {
            return;
        };
        let owner = state()
            .lock()
            .unwrap()
            .active
            .as_ref()
            .map(|event| event.owner.clone());
        let eligible = !vanilla_event_active()
            && call_static::<bool>(game.menu) == Some(false)
            && read::<c_int>(game.net as Handle, ptr::null_mut()) == Some(0);
        if let Some(owner) = owner.filter(|_| eligible) {
            let volume = call_static::<f32>(hud.music_volume)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);
            let custom = crate::audio::event_music(&owner, volume);
            // Native track 0 fades out in-game music while the custom loop owns playback.
            set(
                hud.new_music as Handle,
                ptr::null_mut(),
                if custom { 0_i32 } else { 39_i32 },
            );
        } else {
            crate::audio::stop_event_music();
        }
    }
}

struct VisualGame {
    flags: [usize; 3],
    sky: usize,
}

static VISUALS: OnceLock<VisualGame> = OnceLock::new();

thread_local! {
    static VISUAL_STACK: std::cell::RefCell<Vec<VisualFrame>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct VisualFrame {
    flag: Option<(usize, bool)>,
    saved_sky: Option<u32>,
    tint_after: Option<usize>,
}

pub(crate) unsafe extern "C" fn set_visuals(owner: *const c_char, mode: c_int) -> c_int {
    if owner.is_null() || !(0..=3).contains(&mode) {
        return INVALID;
    }
    let mut state = state().lock().unwrap();
    let Some(config) = state.config.get_mut(CStr::from_ptr(owner).to_bytes()) else {
        return INVALID;
    };
    if mode != 0 && install_visuals().is_none() {
        log(config, "Native event sky drawing hooks unavailable");
        return ERROR;
    }
    config.visuals = mode;
    OK
}

unsafe fn install_visuals() -> Option<()> {
    let mut hooks = HOUSING_HOOKS.lock().unwrap();
    if hooks[33..36].iter().all(Option::is_some) {
        return Some(());
    }
    let ty = weapon::patchlib_type_get_type?;
    let field = weapon::patchlib_type_get_field?;
    let method = weapon::patchlib_type_get_method_by_param_count?;
    let install = weapon::patchlib_install_prepost_hook?;
    let main = ty(c"Terraria".as_ptr(), c"Main".as_ptr());
    if main.is_null() {
        return None;
    }
    let flags =
        [c"bloodMoon", c"pumpkinMoon", c"eclipse"].map(|name| field(main, name.as_ptr()) as usize);
    let sky = field(main, c"ColorOfTheSkies".as_ptr()) as usize;
    if flags.contains(&0) || sky == 0 {
        return None;
    }
    let methods: [(Handle, weapon::Prefix); 3] = [
        (method(main, c"SetBackColor".as_ptr(), 3), before_sky_color),
        (
            method(main, c"DrawSunAndMoon".as_ptr(), 4),
            before_sun_and_moon,
        ),
        (method(main, c"DrawBG".as_ptr(), 0), before_background),
    ];
    if methods.iter().any(|(method, _)| method.is_null()) {
        return None;
    }
    let _ = VISUALS.set(VisualGame { flags, sky });
    for (slot, (method, prefix)) in hooks[33..36].iter_mut().zip(methods) {
        if slot.is_none() {
            let id = install(method, Some(prefix), Some(restore_visual));
            if id < 0 {
                return None;
            }
            *slot = Some(id);
        }
    }
    Some(())
}

unsafe fn visual_mode() -> Option<(usize, usize)> {
    let game = GAME.get()?;
    let visuals = VISUALS.get()?;
    if call_static::<bool>(game.menu) != Some(false)
        || vanilla_event_active()
        || visuals
            .flags
            .iter()
            .any(|field| read::<bool>(*field as Handle, ptr::null_mut()) == Some(true))
    {
        return None;
    }
    let state = state().lock().unwrap();
    let event = state.active.as_ref()?;
    let mode = state.config.get(&event.owner)?.visuals;
    let field = mode
        .checked_sub(1)
        .and_then(|index| visuals.flags.get(index as usize))?;
    Some((mode as usize, *field))
}

unsafe fn apply_visual(field: usize) -> Option<(usize, bool)> {
    let statics = ptr::null_mut();
    let old = read::<bool>(field as Handle, statics)?;
    set(field as Handle, statics, true);
    Some((field, old))
}

extern "C" fn before_sky_color(_: Handle, args: *mut Handle, _: *const c_void, _: Handle) -> bool {
    let mut frame = VisualFrame::default();
    unsafe {
        if let Some((mode, field)) = visual_mode() {
            if mode == 1 && !args.is_null() && !args.read().is_null() {
                // Android 1.4.6: Main.InfoToSetBackColor.BloodMoonActive at 0x18.
                args.read().cast::<u8>().add(0x18).write(1);
            }
            frame.flag = apply_visual(field);
            frame.tint_after = Some(mode);
        }
    }
    VISUAL_STACK.with(|stack| stack.borrow_mut().push(frame));
    false
}

extern "C" fn before_sun_and_moon(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    let flag = unsafe { visual_mode().and_then(|(_, field)| apply_visual(field)) };
    VISUAL_STACK.with(|stack| {
        stack.borrow_mut().push(VisualFrame {
            flag,
            ..VisualFrame::default()
        })
    });
    false
}

extern "C" fn before_background(_: Handle, _: *mut Handle, _: *const c_void, _: Handle) -> bool {
    let mut frame = VisualFrame::default();
    unsafe {
        if let Some((mode, field)) = visual_mode() {
            frame.saved_sky = tint_sky(mode);
            frame.flag = apply_visual(field);
        }
    }
    VISUAL_STACK.with(|stack| stack.borrow_mut().push(frame));
    false
}

unsafe fn tint_sky(mode: usize) -> Option<u32> {
    let sky = VISUALS.get()?.sky as Handle;
    let original = read::<u32>(sky, ptr::null_mut())?;
    let [r, g, b, a] = original.to_le_bytes();
    let tint = match mode {
        1 => [r.max(100), g.min(32), b.min(45), a],
        2 => [r.max(75), g.clamp(30, 90), b.min(50), a],
        3 => [r.min(55), g.min(49), b.min(61), a],
        _ => return None,
    };
    set(sky, ptr::null_mut(), u32::from_le_bytes(tint));
    Some(original)
}

extern "C" fn restore_visual(_: Handle, _: *mut Handle, _: Handle, _: *const c_void) {
    if let Some(frame) = VISUAL_STACK.with(|stack| stack.borrow_mut().pop()) {
        unsafe {
            if let Some((field, old)) = frame.flag {
                set(field as Handle, ptr::null_mut(), old);
            }
            if let Some(sky) = frame.saved_sky {
                set(VISUALS.get().unwrap().sky as Handle, ptr::null_mut(), sky);
            }
            if let Some(mode) = frame.tint_after {
                tint_sky(mode);
            }
        }
    }
}

struct EventIcon {
    width: c_int,
    height: c_int,
    rgba: Vec<u8>,
    cached: OnceLock<(usize, usize)>,
}

impl Drop for EventIcon {
    fn drop(&mut self) {
        if let Some((_, root)) = self.cached.get() {
            unsafe { patchlib_object_unroot.unwrap()(*root as Handle) };
        }
    }
}

struct RootedIcon {
    asset: Handle,
    root: Handle,
}

impl Drop for RootedIcon {
    fn drop(&mut self) {
        unsafe { patchlib_object_unroot.unwrap()(self.root) };
    }
}

struct IconSwap {
    array: Handle,
    index: usize,
    original: RootedIcon,
    _custom: std::sync::Arc<EventIcon>,
}

pub(crate) unsafe extern "C" fn set_icon(
    owner: *const c_char,
    width: c_int,
    height: c_int,
    pixels: *const u8,
    len: usize,
) -> c_int {
    if owner.is_null()
        || pixels.is_null()
        || !(1..=64).contains(&width)
        || !(1..=64).contains(&height)
        || len != width as usize * height as usize * 4
    {
        return INVALID;
    }
    if HUD.get().is_none_or(|hud| hud.textures == 0)
        || matches!(patchlib_array_set, None)
        || matches!(weapon::terraria_texture2d_create, None)
        || matches!(weapon::terraria_texture2d_get_class, None)
        || matches!(weapon::terraria_asset_create, None)
    {
        return ERROR;
    }
    let mut state = state().lock().unwrap();
    let Some(config) = state.config.get_mut(CStr::from_ptr(owner).to_bytes()) else {
        return INVALID;
    };
    config.icon = Some(std::sync::Arc::new(EventIcon {
        width,
        height,
        rgba: std::slice::from_raw_parts(pixels, len).to_vec(),
        cached: OnceLock::new(),
    }));
    OK
}

unsafe fn swap_icon(hud: &Hud, icon: std::sync::Arc<EventIcon>, index: usize) -> Option<IconSwap> {
    let array = static_array(hud.textures as Handle);
    if array.is_null() || index >= patchlib_array_length?(array) {
        return None;
    }
    let mut original: Handle = ptr::null_mut();
    if !patchlib_array_at?(array, index, ptr::from_mut(&mut original).cast()) || original.is_null()
    {
        return None;
    }
    let mut custom = if let Some((asset, _)) = icon.cached.get() {
        *asset as Handle
    } else {
        // Delay creation until the native HUD is rendering on the graphics thread.
        let asset = weapon::texture_sheet(icon.width, icon.height, &icon.rgba);
        if asset.is_null() {
            return None;
        }
        let root = patchlib_object_root?(asset);
        if root.is_null() {
            return None;
        }
        if icon.cached.set((asset as usize, root as usize)).is_err() {
            patchlib_object_unroot?(root);
        }
        icon.cached.get()?.0 as Handle
    };
    let root = patchlib_object_root?(original);
    if root.is_null() {
        return None;
    }
    let original = RootedIcon {
        asset: original,
        root,
    };
    patchlib_array_set?(array, index, ptr::from_mut(&mut custom).cast()).then_some(IconSwap {
        array,
        index,
        original,
        _custom: icon,
    })
}
