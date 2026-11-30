#[path = "../../api-npc/src/sprite.rs"]
mod sprite;
use rustloader_sdk::{export_mod, Context, InitResult, Level, NpcOptions, SlimeNpc};

fn init(context: &Context<'_>) -> InitResult {
    context.register_npc(
        SlimeNpc {
            name: c"AzureSlime",
            display: c"Azure Slime",
            rgba: &sprite::sprite(2),
            life: 45,
            damage: 6,
            defense: 0,
        },
        &NpcOptions {
            spawn_once_per_world: true,
            loot_item: 23,
            loot_count: 5,
            ..NpcOptions::default()
        },
    )?;
    context.log(Level::Info, "Azure Slime registered");
    Ok(())
}

fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);
