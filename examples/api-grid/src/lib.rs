#[path = "../../api-npc/src/sprite.rs"]
mod sprite;
use rustloader_sdk::{
    export_mod, BeamLine, BossHealthBar, BossPart, Context, InitResult, NpcActionFrame, NpcOptions,
    NpcVector, SlimeNpc,
};
fn init(context: &Context<'_>) -> InitResult {
    context.register_npc(
        SlimeNpc {
            name: c"GridWarden",
            display: c"Grid Warden",
            rgba: &sprite::sprite(3),
            life: 2400,
            damage: 14,
            defense: 2,
        },
        &NpcOptions {
            boss: true,
            ..NpcOptions::default()
        },
    )?;
    context.set_npc_action(hover, None, None, None)?;
    context.set_boss_parts(&[
        BossPart::new(
            c"zhuxihan123.rustloader.test.api-segment",
            NpcVector { x: -88.0, y: 0.0 },
            true,
        ),
        BossPart::new(
            c"zhuxihan123.rustloader.test.api-segment",
            NpcVector { x: 88.0, y: 0.0 },
            true,
        ),
    ])?;
    let line = |start, end| BeamLine {
        start,
        end,
        width: 16.0,
        damage: 35,
        delay_ticks: 0,
        warning_ticks: 80,
        active_ticks: 65,
    };
    let mut grid = Vec::new();
    for offset in [-180.0, -60.0, 60.0, 180.0] {
        grid.push(line(
            NpcVector {
                x: -360.0,
                y: offset,
            },
            NpcVector {
                x: 360.0,
                y: offset,
            },
        ));
        grid.push(line(
            NpcVector {
                x: offset,
                y: -260.0,
            },
            NpcVector {
                x: offset,
                y: 260.0,
            },
        ));
    }
    context.set_beam_pattern(&grid, 90)?;
    context.set_boss_health_bar(BossHealthBar::EncounterTotal)?;
    Ok(())
}
extern "C" fn hover(frame: &mut NpcActionFrame) {
    frame.no_gravity = true;
    frame.velocity = NpcVector { x: 0.0, y: -0.03 };
    frame.despawn = !frame.has_target;
}
fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);
