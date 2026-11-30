use super::*;

struct Game {
    room_methods: [usize; 2],
    room_fields: [usize; 3],
    npc_fields: [usize; 4],
    npc_array: usize,
    eye_defeated: usize,
    any_npcs: usize,
    announce: usize,
}

static GAME: OnceLock<Game> = OnceLock::new();

pub(crate) unsafe extern "C" fn enable(owner: *const c_char, condition: c_int) -> c_int {
    if owner.is_null() || !(1..=2).contains(&condition) {
        return INVALID;
    }
    let owner = CStr::from_ptr(owner);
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
    entry.data.arrival.store(condition, Ordering::Release);
    OK
}

unsafe fn install() -> Result<(), &'static str> {
    let mut hooks = HOUSING_HOOKS.lock().unwrap();
    if hooks[13].is_some() {
        return Ok(());
    }
    let ty = weapon::patchlib_type_get_type.ok_or("arrival type lookup unavailable")?;
    let field = weapon::patchlib_type_get_field.ok_or("arrival field lookup unavailable")?;
    let method = weapon::patchlib_type_get_method_by_param_count
        .ok_or("arrival method lookup unavailable")?;
    let hook = weapon::patchlib_install_prepost_hook.ok_or("arrival hook API unavailable")?;
    weapon::patchlib_method_invoke_args.ok_or("arrival invoke API unavailable")?;
    patchlib_array_length.ok_or("arrival array length API unavailable")?;
    patchlib_array_at.ok_or("arrival array read API unavailable")?;
    let class = |name: &CStr| ty(c"Terraria".as_ptr(), name.as_ptr());
    let (world, npc, main) = (class(c"WorldGen"), class(c"NPC"), class(c"Main"));
    if [world, npc, main].contains(&ptr::null_mut()) {
        return Err("arrival game classes unavailable");
    }
    let target = method(world, c"SpawnTownNPC".as_ptr(), 3);
    let game = Game {
        room_methods: [c"ScoreRoom", c"IsRoomConsideredAlreadyOccupied"]
            .map(|name| method(world, name.as_ptr(), 3) as usize),
        room_fields: [c"hiScore", c"bestX", c"bestY"]
            .map(|name| field(world, name.as_ptr()) as usize),
        npc_fields: [c"homeTileX", c"homeTileY", c"homeless", c"homelessDespawn"]
            .map(|name| field(npc, name.as_ptr()) as usize),
        npc_array: field(main, c"npc".as_ptr()) as usize,
        eye_defeated: field(npc, c"downedBoss1".as_ptr()) as usize,
        any_npcs: method(npc, c"AnyNPCs".as_ptr(), 1) as usize,
        announce: method(main, c"NewText".as_ptr(), 5) as usize,
    };
    if target.is_null()
        || game.room_methods.contains(&0)
        || game.room_fields.contains(&0)
        || game.npc_fields.contains(&0)
        || [game.npc_array, game.eye_defeated, game.any_npcs].contains(&0)
    {
        return Err("arrival housing methods or fields unavailable");
    }
    let _ = GAME.set(game);
    let id = hook(target, None, Some(after_room_scan));
    if id < 0 {
        return Err("could not install town arrival callback");
    }
    hooks[13] = Some(id);
    Ok(())
}

extern "C" fn after_room_scan(_: Handle, args: *mut Handle, result: Handle, _: *const c_void) {
    const FOUND_HOUSE_NO_SPAWN: c_int = 5;
    const SUCCESSFUL: c_int = 1;
    unsafe {
        if args.is_null()
            || result.is_null()
            || result.cast::<c_int>().read_unaligned() != FOUND_HOUSE_NO_SPAWN
        {
            return;
        }
        let spawn_flag = args.add(2).read();
        if !spawn_flag.is_null()
            && spawn_flag.cast::<bool>().read_unaligned()
            && try_arrival().is_some()
        {
            result.cast::<c_int>().write_unaligned(SUCCESSFUL);
        }
    }
}

unsafe fn try_arrival() -> Option<()> {
    let game = GAME.get()?;
    let invoke = weapon::patchlib_method_invoke_args?;
    let statics = ptr::null_mut();
    let array = read::<Handle>(game.npc_array as Handle, statics)?;
    if array.is_null() {
        return None;
    }
    let eye = read::<bool>(game.eye_defeated as Handle, statics).unwrap_or(false);
    let mut candidates: Vec<_> = entries()
        .lock()
        .unwrap()
        .values()
        .filter(|entry| {
            let condition = entry.data.arrival.load(Ordering::Acquire);
            entry.npc_registered
                && entry.npc.raw.id > 0
                && (condition == 1 || (condition == 2 && eye))
                && read::<c_int>(entry.data.net_mode, statics) == Some(0)
        })
        .map(|entry| (entry.npc.raw.id, entry.data.owner.clone()))
        .collect();
    candidates.sort_unstable_by_key(|(id, _)| *id);
    let [score, best_x, best_y] = game.room_fields.map(|field| field as Handle);
    let saved = [
        read::<c_int>(score, statics)?,
        read::<c_int>(best_x, statics)?,
        read::<c_int>(best_y, statics)?,
    ];
    for (mut id, owner) in candidates {
        let mut active = true;
        let mut args = [ptr::from_mut(&mut id).cast()];
        if !invoke(
            game.any_npcs as Handle,
            statics,
            ptr::from_mut(&mut active).cast(),
            args.as_mut_ptr(),
        ) || active
        {
            continue;
        }
        let mut ignore = -1_i32;
        let mut feedback: Handle = ptr::null_mut();
        let mut args = [
            ptr::from_mut(&mut ignore).cast(),
            ptr::from_mut(&mut id).cast(),
            ptr::from_mut(&mut feedback).cast(),
        ];
        let scored = invoke(
            game.room_methods[0] as Handle,
            statics,
            ptr::null_mut(),
            args.as_mut_ptr(),
        );
        let room = (
            read::<c_int>(score, statics),
            read::<c_int>(best_x, statics),
            read::<c_int>(best_y, statics),
        );
        if let (true, (Some(1..), Some(mut x @ 1..), Some(mut y @ 1..))) = (scored, room) {
            let mut occupied = true;
            let mut args = [
                ptr::from_mut(&mut x).cast(),
                ptr::from_mut(&mut y).cast(),
                ptr::from_mut(&mut id).cast(),
            ];
            if invoke(
                game.room_methods[1] as Handle,
                statics,
                ptr::from_mut(&mut occupied).cast(),
                args.as_mut_ptr(),
            ) && !occupied
                && spawn_resident(game, array, owner.as_c_str(), id, x, y).is_some()
            {
                return Some(());
            }
        }
        for (field, value) in [score, best_x, best_y].into_iter().zip(saved) {
            set(field, statics, value);
        }
    }
    None
}

unsafe fn spawn_resident(
    game: &Game,
    array: Handle,
    owner: &CStr,
    id: c_int,
    x: c_int,
    y: c_int,
) -> Option<()> {
    {
        let registry = entries().lock().unwrap();
        let data = &registry.get(owner.to_bytes())?.data;
        if !register_town_ids(data, id) {
            return None;
        }
        if !data.head_assets.is_null() {
            if let Err(message) = prepare_town_portrait(data) {
                data.portrait_pending.store(true, Ordering::Release);
                data.log(2, message);
            }
        }
    }
    let slot = terraria_npc_manager_spawn?(id, x as f32 * 16.0 + 8.0, y as f32 * 16.0 - 24.0);
    if slot < 0 || slot as usize >= patchlib_array_length?(array) {
        return None;
    }
    let mut npc: Handle = ptr::null_mut();
    if !patchlib_array_at?(array, slot as usize, ptr::from_mut(&mut npc).cast()) || npc.is_null() {
        return None;
    }
    let [home_x, home_y, homeless, despawn] = game.npc_fields.map(|field| field as Handle);
    set(home_x, npc, x);
    set(home_y, npc, y);
    set(homeless, npc, false);
    set(despawn, npc, false);
    let display = entries()
        .lock()
        .unwrap()
        .get(owner.to_bytes())
        .map(|entry| {
            entry
                .data
                .log(0, &format!("Town NPC arrived: type {id}, home ({x}, {y})"));
            entry.data.display.clone()
        });
    if let Some(display) = display {
        announce_arrival(game, &display);
    }
    Some(())
}

unsafe fn announce_arrival(game: &Game, display: &str) {
    let Some(create_string) = patchlib_string_create else {
        return;
    };
    if game.announce == 0 {
        return;
    }
    let Ok(message) = CString::new(format!("{display} 已到达")) else {
        return;
    };
    let mut text = create_string(message.as_ptr());
    if text.is_null() {
        return;
    }
    let [mut red, mut green, mut blue] = [50_u8, 125, 255];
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
