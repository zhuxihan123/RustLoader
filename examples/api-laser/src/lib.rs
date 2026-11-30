#[path = "../../api-npc/src/sprite.rs"]
mod sprite;

use rustloader_sdk::{
    export_mod, BossLaser, Context, InitResult, Level, NpcActionFrame, NpcOptions, NpcVector,
    SlimeNpc, SoundCue, ToolKind,
};

fn init(context: &Context<'_>) -> InitResult {
    context.register_npc(
        SlimeNpc {
            name: c"SolarPrism",
            display: c"Solar Prism",
            rgba: &sprite::sprite(3),
            life: 1400,
            damage: 0,
            defense: 6,
        },
        &NpcOptions {
            boss: true,
            ..NpcOptions::default()
        },
    )?;
    context.set_npc_action(hover, None, None, None)?;
    context.set_boss_laser(&BossLaser {
        length: 600.0,
        width: 22.0,
        sweep_degrees: 78.0,
        damage: 35,
        windup_ticks: 55,
        active_ticks: 105,
        cooldown_ticks: 75,
        at_or_below_health_percent: 100,
    })?;
    context.register_tool(
        c"PrismPickaxe",
        c"Prism Pickaxe",
        &pickaxe_sprite(),
        ToolKind::Pickaxe,
        65,
    )?;
    for (cue, start, end, ms) in [
        (SoundCue::ItemUse, 920.0, 370.0, 85),
        (SoundCue::LaserWindup, 330.0, 890.0, 420),
        (SoundCue::LaserFire, 1080.0, 230.0, 310),
        (SoundCue::LaserEnd, 470.0, 140.0, 155),
        (SoundCue::LaserHit, 190.0, 120.0, 95),
    ] {
        context.set_sound(cue, &test_tone(start, end, ms), 1)?;
    }
    context.log(
        Level::Info,
        "Solar Prism and Prism Pickaxe audio cues registered",
    );
    Ok(())
}

extern "C" fn hover(frame: &mut NpcActionFrame) {
    frame.no_gravity = true;
    frame.no_tile_collide = true;
    frame.contact_damage = 0;
    frame.velocity = NpcVector { x: 0.0, y: -0.1 };
    frame.rotation += 0.035;
    frame.allow_pattern_fire = false;
    frame.despawn = !frame.has_target;
}

fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);

fn pickaxe_sprite() -> [u8; 32 * 32 * 4] {
    let mut rgba = [0; 32 * 32 * 4];
    for y in 3_usize..29 {
        for x in 3_usize..29 {
            let handle = (x + y).abs_diff(30) <= 2 && y >= 10;
            let head = (x + y).abs_diff(28) <= 8 && x.abs_diff(y + 10) <= 2;
            if handle || head {
                let color = if head {
                    [102, 240, 255, 255]
                } else {
                    [129, 83, 52, 255]
                };
                let i = (y * 32 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&color);
            }
        }
    }
    rgba
}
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
