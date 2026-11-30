mod sprite;
use rustloader_sdk::{export_mod, Context, InitResult, Level, NpcAttack, SlimeNpc, SoundCue};

fn init(context: &Context<'_>) -> InitResult {
    context.register_slime(SlimeNpc {
        name: c"AmberSlime",
        display: c"Amber Slime",
        rgba: &sprite::sprite(3),
        life: 60,
        damage: 8,
        defense: 2,
    })?;
    context.set_npc_attack(NpcAttack {
        rgba: &sprite::bolt([255, 142, 44]),
        damage: 8,
        speed: 5.0,
        range: 200.0,
        interval_ticks: 95,
        enraged_interval_ticks: None,
        shots: 1,
        spread_degrees: 0.0,
    })?;
    context.log(
        Level::Info,
        "PASS NPC API: Amber Slime and summon registered",
    );
    context.set_sound(SoundCue::NpcHit, &test_tone(860.0, 600.0, 110), 1)?;
    context.set_sound(SoundCue::NpcDeath, &test_tone(570.0, 170.0, 350), 1)?;
    Ok(())
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "NPC test cleaned up");
}

export_mod!(init, cleanup);

fn test_tone(start: f32, end: f32, duration_ms: usize) -> Vec<i16> {
    let frames = 48 * duration_ms;
    let mut phase = 0.0_f32;
    (0..frames)
        .map(|frame| {
            let t = frame as f32 / frames as f32;
            phase += (start + (end - start) * t) * std::f32::consts::TAU / 48_000.0;
            let envelope = (t * 25.0).min(1.0) * (1.0 - t);
            (phase.sin() * envelope * 12_000.0) as i16
        })
        .collect()
}
