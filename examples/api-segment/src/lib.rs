#[path = "../../api-npc/src/sprite.rs"]
mod sprite;

use rustloader_sdk::{export_mod, Context, InitResult, SlimeNpc};

fn init(context: &Context<'_>) -> InitResult {
    context.register_slime(SlimeNpc {
        name: c"CrimsonSegment",
        display: c"Crimson Segment",
        rgba: &sprite::sprite(2),
        life: 450,
        damage: 12,
        defense: 3,
    })?;
    Ok(())
}

fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);
