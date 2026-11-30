#[path = "../../api-npc/src/sprite.rs"]
mod sprite;
use rustloader_sdk::{
    export_mod, BossHealthBar, BossPart, Context, InitResult, NpcOptions, NpcVector, SlimeNpc,
};
fn init(context: &Context<'_>) -> InitResult {
    context.register_npc(
        SlimeNpc {
            name: c"DuskTwin",
            display: c"Dusk Twin",
            rgba: &sprite::sprite(0),
            life: 1800,
            damage: 18,
            defense: 2,
        },
        &NpcOptions {
            boss: true,
            ..NpcOptions::default()
        },
    )?;
    context.set_boss_parts(&[BossPart::new(
        c"zhuxihan123.rustloader.test.api-twin-member",
        NpcVector { x: -112.0, y: 0.0 },
        false,
    )])?;
    context.set_boss_health_bar(BossHealthBar::EncounterTotal)?;
    Ok(())
}

fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);
