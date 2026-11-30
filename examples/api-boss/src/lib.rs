#[path = "../../api-npc/src/sprite.rs"]
mod sprite;
use rustloader_sdk::{
    export_mod, BossHealthBar, BossLaser, Context, InitResult, Level, NpcActionFrame, NpcAnimation,
    NpcAttack, NpcChain, NpcEnvironment, NpcOptions, NpcVector, SegmentHealth, SlimeNpc,
};

fn init(context: &Context<'_>) -> InitResult {
    context.register_npc(
        SlimeNpc {
            name: c"CrimsonSlime",
            display: c"Crimson Slime",
            rgba: &sprite::sprite(0),
            life: 3600,
            damage: 14,
            defense: 4,
        },
        &NpcOptions {
            boss: true,
            loot_item: 999,
            loot_count: 3,
            ..NpcOptions::default()
        },
    )?;
    context.set_npc_attack(NpcAttack {
        rgba: &sprite::bolt([238, 70, 110]),
        damage: 14,
        speed: 6.5,
        range: 400.0,
        interval_ticks: 110,
        enraged_interval_ticks: Some(60),
        shots: 3,
        spread_degrees: 15.0,
    })?;
    let atlas = [sprite::sprite(0), sprite::sprite(2), sprite::sprite(1)].concat();
    context.set_npc_action(
        action,
        Some(NpcAnimation {
            rgba: &atlas,
            frame_width: 32,
            frame_height: 32,
            frames: 3,
        }),
        Some((c"zhuxihan123.rustloader.test.api-npc", 3)),
        Some(night_only),
    )?;
    context.set_npc_chain(NpcChain {
        segment_mod: c"zhuxihan123.rustloader.test.api-segment",
        segments: 5,
        spacing: 28.0,
        health: SegmentHealth::Independent,
    })?;
    context.set_boss_laser(&BossLaser {
        length: 510.0,
        width: 15.0,
        sweep_degrees: 44.0,
        damage: 24,
        windup_ticks: 55,
        active_ticks: 60,
        cooldown_ticks: 160,
        at_or_below_health_percent: 65,
    })?;
    context.log(Level::Info, "Crimson Slime registered");
    context.set_boss_health_bar(BossHealthBar::EncounterTotal)?;
    Ok(())
}

extern "C" fn night_only(environment: NpcEnvironment) -> bool {
    environment.is_night
}

extern "C" fn action(frame: &mut NpcActionFrame) {
    if !frame.has_target {
        frame.velocity = NpcVector::default();
        frame.despawn = true;
        return;
    }
    let phase = if !frame.environment.is_night || frame.life * 3 <= frame.life_max {
        3
    } else if frame.life * 3 <= frame.life_max * 2 {
        2
    } else {
        1
    };
    if frame.state[0] != phase {
        frame.state = [phase, 0, 0, 0, 0, 0, 0, 0];
    }
    let tick = frame.state[1];
    frame.state[1] = tick.wrapping_add(1);
    let x = frame.target.x - frame.position.x;
    let y = frame.target.y - frame.position.y;
    frame.facing = if x >= 0.0 { 1 } else { -1 };
    frame.frame = phase - 1;
    frame.contact_damage = 14;

    if phase == 1 {
        let cycle = tick.rem_euclid(135);
        frame.no_gravity = false;
        frame.no_tile_collide = false;
        frame.rotation = 0.0;
        if cycle < 30 {
            frame.velocity.x *= 0.65;
            frame.allow_pattern_fire = false;
        } else if cycle == 30 {
            frame.state[2] = frame.facing;
            frame.state[3] = 24;
        }
        if frame.state[3] > 0 {
            if cycle != 30 && frame.collided_x {
                frame.state[3] = 0;
            } else {
                frame.state[3] -= 1;
                frame.velocity.x = frame.state[2] as f32 * 11.0;
                frame.contact_damage = 34;
                frame.allow_pattern_fire = false;
            }
        }
        return;
    }

    frame.no_gravity = true;
    frame.no_tile_collide = false;
    let offset = if phase == 2 { 120.0 } else { 70.0 };
    let desired_x = (x * 0.055).clamp(-8.0, 8.0);
    let desired_y = ((y - offset) * 0.065).clamp(-7.0, 7.0);
    frame.velocity.x += (desired_x - frame.velocity.x) * 0.12;
    frame.velocity.y += (desired_y - frame.velocity.y) * 0.12;
    frame.rotation += if phase == 2 { 0.16 } else { 0.24 };
    if phase == 3 {
        frame.contact_damage = 28;
        if tick < 150 && tick % 35 == 0 {
            frame.spawn_companion = true;
            frame.spawn_offset = NpcVector {
                x: if (tick / 35) % 2 == 0 { -62.0 } else { 62.0 },
                y: 18.0,
            };
        }
    }
}
fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);
