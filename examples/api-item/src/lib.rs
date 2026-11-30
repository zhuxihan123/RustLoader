use rustloader_sdk::{export_mod, Context, InitResult, ItemIngredient, ItemOptions, ItemSpec};

fn init(context: &Context<'_>) -> InitResult {
    context.register_item(ItemSpec {
        name: c"PrismShard",
        display: c"棱光碎片",
        tooltip: Some(c"可以用来制作棱光药剂和棱光短剑"),
        width: 16,
        height: 16,
        rgba: &sprite(c"shard"),
        options: ItemOptions {
            max_stack: 99,
            material: true,
            value: 100,
            research_count: 10,
            ..Default::default()
        },
        on_use: None,
    })?;
    context.register_item(ItemSpec {
        name: c"PrismTonic",
        display: c"棱光药剂",
        tooltip: Some(c"恢复 30 点生命并获得 30 秒迅捷"),
        width: 16,
        height: 16,
        rgba: &sprite(c"tonic"),
        options: ItemOptions {
            max_stack: 30,
            value: 300,
            rarity: 1,
            consumable: true,
            potion: true,
            use_style: 9,
            heal_life: 30,
            buff_id: 3,
            buff_ticks: 1800,
            ..Default::default()
        },
        on_use: None,
    })?;
    context.register_item(ItemSpec {
        name: c"PrismBlade",
        display: c"棱光短剑",
        tooltip: Some(c"用棱光碎片制成的近战武器"),
        width: 16,
        height: 16,
        rgba: &sprite(c"blade"),
        options: ItemOptions {
            rarity: 1,
            value: 600,
            use_style: 1,
            melee_damage: 12,
            knockback: 3.0,
            ..Default::default()
        },
        on_use: None,
    })?;

    context.add_item_recipe(
        c"PrismShard",
        5,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],
        None,
    )?;
    context.add_item_recipe(
        c"PrismTonic",
        1,
        &[ItemIngredient::Custom {
            name: c"PrismShard",
            count: 2,
        }],
        None,
    )?;
    context.add_item_recipe(
        c"PrismBlade",
        1,
        &[ItemIngredient::Custom {
            name: c"PrismShard",
            count: 3,
        }],
        None,
    )?;
    Ok(())
}

fn sprite(kind: &std::ffi::CStr) -> [u8; 16 * 16 * 4] {
    let mut rgba = [0; 16 * 16 * 4];
    for y in 0_i32..16 {
        for x in 0_i32..16 {
            let color = match kind {
                value if value == c"shard" && (x - 7).abs() * 2 + (y - 7).abs() <= 7 => {
                    [86, 216, 247, 255]
                }
                value
                    if value == c"tonic"
                        && ((5..=10).contains(&x) && (6..=13).contains(&y)
                            || (7..=8).contains(&x) && (2..=5).contains(&y)) =>
                {
                    [185, 105, 246, 255]
                }
                value if value == c"blade" && (x + y - 14).abs() <= 1 && (4..=13).contains(&x) => {
                    [100, 246, 211, 255]
                }
                value if value == c"blade" && (2..=5).contains(&x) && (11..=13).contains(&y) => {
                    [157, 100, 56, 255]
                }
                _ => continue,
            };
            let i = ((y * 16 + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    rgba
}

fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);
