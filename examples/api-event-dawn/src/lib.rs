#[path = "../../api-npc/src/sprite.rs"]
mod sprite;

use rustloader_sdk::{
    export_mod, Context, EventEndMode, EventEnvironment, EventOptions, EventProgress, EventRules,
    EventVisuals, InitResult, SlimeNpc,
};

fn init(context: &Context<'_>) -> InitResult {
    context.register_slime(SlimeNpc {
        name: c"DawnSlime",
        display: c"Dawn Slime",
        rgba: &sprite::sprite(3),
        life: 25,
        damage: 5,
        defense: 0,
    })?;
    context.register_event(
        c"长夜突袭",
        EventOptions {
            waves: 3,
            enemies_per_wave: 2,
            wave_timeout_ticks: 5400,
            random_interval_ticks: 1800,
            random_chance_per_10k: 0,
            random_night_only: 1,
        },
    )?;
    context.set_event_rules(EventRules {
        show_waves: true,
        can_start: Some(night_only),
        random_chance: None,
    })?;
    context.set_event_end(EventEndMode::ScoreFinalWave, dawn)?;
    context.set_event_visuals(EventVisuals::PumpkinMoon)?;
    context.set_event_icon(24, 24, &moon_icon())?;
    Ok(())
}

extern "C" fn night_only(env: EventEnvironment) -> bool {
    env.is_night
}

extern "C" fn dawn(progress: EventProgress) -> bool {
    !progress.environment.is_night
}

fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);

fn moon_icon() -> [u8; 24 * 24 * 4] {
    let mut pixels = [0; 24 * 24 * 4];
    for y in 0_i32..24 {
        for x in 0_i32..24 {
            let outer = (x - 10).pow(2) + (y - 12).pow(2);
            let inner = (x - 14).pow(2) + (y - 9).pow(2);
            let star = (x - 18).abs() + (y - 7).abs() <= 2;
            let color = if star {
                [216, 240, 255, 255]
            } else if outer <= 81 && inner >= 55 {
                [119, 132, 255, 255]
            } else {
                continue;
            };
            let index = ((y * 24 + x) * 4) as usize;
            pixels[index..index + 4].copy_from_slice(&color);
        }
    }
    pixels
}
