#[path = "../../api-npc/src/sprite.rs"]
mod sprite;
use rustloader_sdk::{export_mod, Context, InitResult, NpcOptions, SlimeNpc};
fn init(context: &Context<'_>) -> InitResult {
    context.register_npc(
        SlimeNpc {
            name: c"DawnTwin",
            display: c"Dawn Twin",
            rgba: &sprite::sprite(1),
            life: 1800,
            damage: 18,
            defense: 2,
        },
        &NpcOptions {
            boss: true,
            ..NpcOptions::default()
        },
    )?;

    Ok(())
}

fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);
