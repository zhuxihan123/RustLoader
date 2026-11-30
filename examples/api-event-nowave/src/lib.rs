#[path = "../../api-npc/src/sprite.rs"]
mod sprite;
use rustloader_sdk::{
    export_mod, Context, EventEndMode, EventEnvironment, EventOptions, EventProgress, EventRules,
    EventVisuals, InitResult, SlimeNpc,
};

fn init(context: &Context<'_>) -> InitResult {
    context.register_slime(SlimeNpc {
        name: c"TwilightSlime",
        display: c"Twilight Slime",
        rgba: &sprite::sprite(1),
        life: 35,
        damage: 7,
        defense: 0,
    })?;
    context.register_event(
        c"暮色突袭",
        EventOptions {
            waves: 1,
            enemies_per_wave: 4,
            wave_timeout_ticks: 5400,
            random_interval_ticks: 1800,
            random_chance_per_10k: 0,
            random_night_only: 1,
        },
    )?;
    context.set_event_rules(EventRules {
        show_waves: false,
        can_start: Some(night_ready),
        random_chance: Some(test_chance),
    })?;
    context.set_event_end(EventEndMode::Survive, dawn)?;
    context.set_event_visuals(EventVisuals::BloodMoon)?;
    Ok(())
}

extern "C" fn night_ready(env: EventEnvironment) -> bool {
    env.is_night && env.max_health >= 100
}

extern "C" fn test_chance(_: EventEnvironment) -> i32 {
    // Guaranteed on an eligible roll so this example is quick to verify.
    10_000
}

extern "C" fn dawn(progress: EventProgress) -> bool {
    !progress.environment.is_night
}

fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);
