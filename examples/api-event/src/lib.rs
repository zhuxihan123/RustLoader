#[path = "../../api-npc/src/sprite.rs"]
mod sprite;

use rustloader_sdk::{
    export_mod, Context, EventEnvironment, EventOptions, EventRules, InitResult, SlimeNpc, SoundCue,
};

fn init(context: &Context<'_>) -> InitResult {
    context.register_slime(SlimeNpc {
        name: c"StarlightSlime",
        display: c"Starlight Slime",
        rgba: &sprite::sprite(2),
        life: 35,
        damage: 7,
        defense: 0,
    })?;
    context.register_event(
        c"星光突袭",
        EventOptions {
            waves: 2,
            enemies_per_wave: 2,
            wave_timeout_ticks: 5400,
            random_interval_ticks: 1800,
            random_chance_per_10k: 10_000,
            random_night_only: 1,
        },
    )?;
    context.set_event_rules(EventRules {
        show_waves: true,
        can_start: Some(can_start),
        random_chance: Some(chance),
    })?;
    context.set_sound(SoundCue::EventMusic, &theme(), 1)?;
    Ok(())
}

fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);

extern "C" fn can_start(env: EventEnvironment) -> bool {
    env.manual || (env.is_night && env.max_health >= 100)
}

extern "C" fn chance(env: EventEnvironment) -> i32 {
    if env.eye_defeated {
        10_000
    } else {
        5000
    }
}

fn theme() -> Vec<i16> {
    let notes = [
        220.0_f32, 329.63, 261.63, 392.0, 246.94, 329.63, 293.66, 196.0,
    ];
    let frames = 18_000;
    let mut pcm = Vec::with_capacity(notes.len() * frames);
    for note in notes {
        for frame in 0..frames {
            let progress = frame as f32 / frames as f32;
            let phase = note * std::f32::consts::TAU * frame as f32 / 48_000.0;
            let envelope = (progress * 30.0).min(1.0) * (1.0 - progress).powi(2);
            let sample = (phase.sin() + 0.30 * (phase * 2.0).sin()) * envelope;
            pcm.push((sample * 8500.0) as i16);
        }
    }
    pcm
}
