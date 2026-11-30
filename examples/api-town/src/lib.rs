#[path = "../../api-npc/src/sprite.rs"]
mod sprite;
use rustloader_sdk::{
    export_mod, Affection, Context, InitResult, Level, NpcAttack, NpcOptions, ShopOffer, SlimeNpc,
    TownArrival, TownBiome, TownPreference,
};

fn init(context: &Context<'_>) -> InitResult {
    context.register_npc(
        SlimeNpc {
            name: c"JadeKeeper",
            display: c"Jade Keeper",
            rgba: &sprite::sprite(1),
            life: 250,
            damage: 0,
            defense: 8,
        },
        &NpcOptions {
            town: true,
            ..NpcOptions::default()
        },
    )?;
    context.set_town_dialogue(&[
        c"Welcome, traveler. I am Jade Keeper.",
        c"A light by the door makes a house feel like home.",
        c"Come back anytime. There is always room for a good story.",
    ])?;
    context.set_town_arrival(TownArrival::EyeOfCthulhuDefeated)?;
    context.set_town_shop(&[
        ShopOffer {
            item: 8,
            copper: 100,
        },
        ShopOffer {
            item: 28,
            copper: 500,
        },
    ])?;
    context.set_town_preferences(&[
        TownPreference::Npc(22, Affection::Like),
        TownPreference::Biome(TownBiome::Forest, Affection::Like),
        TownPreference::Biome(TownBiome::Snow, Affection::Dislike),
    ])?;
    context.set_npc_attack(NpcAttack {
        rgba: &sprite::bolt([30, 220, 165]),
        damage: 18,
        speed: 8.0,
        range: 240.0,
        interval_ticks: 65,
        enraged_interval_ticks: None,
        shots: 1,
        spread_degrees: 0.0,
    })?;
    context.log(
        Level::Info,
        "Jade Keeper registered with 3 dialogue lines and conditional arrival",
    );
    Ok(())
}

fn cleanup(_: &Context<'_>) {}

export_mod!(init, cleanup);
