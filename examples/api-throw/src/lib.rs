//! 短剑 + 投掷飞刀的最小测试 mod。
//!
//! 证明 RustLoader 无需改 loader 就能做：
//! - 短剑（`use_style = 3` 刺击 + 近战接触伤害）
//! - 投掷飞刀（`use_style = 1` 甩出 + 自定义弹幕 + `hide_item` / `no_contact_damage`）
//!
//! 验证方式见 docs/use-styles.md。

use rustloader_sdk::{
    export_mod, AttackClass, Context, InitResult, ItemAttack, ItemIngredient, ItemOptions,
    ItemSpec, ProjectileBehavior, ProjectileOptions,
};

const SHIV: &std::ffi::CStr = c"TestShiv";
const KNIFE: &std::ffi::CStr = c"TestKnife";
const KNIFE_BOLT: &std::ffi::CStr = c"TestKnifeBolt";

fn init(context: &Context<'_>) -> InitResult {
    // 1. 短剑：useStyle=3 刺击，纯接触伤害，不射弹幕。
    // 贴图用 32x32 是为了对上原版短剑的判定长度：近战判定框宽度取自贴图帧宽
    // （Player.ItemCheck_GetMeleeHitbox 用 heldItemFrame.Width），16x16 会比原版短一半。
    context.register_item(ItemSpec {
        name: SHIV,
        display: c"测试短剑",
        tooltip: Some(c"useStyle=3 刺击，验证短剑动作"),
        width: 32,
        height: 32,
        rgba: &sprite32(c"shiv"),
        options: ItemOptions {
            use_style: 3,
            use_ticks: 22,
            melee_damage: 10,
            knockback: 5.0,
            auto_reuse: true,
            ..Default::default()
        },
        on_use: None,
    })?;
    context.add_item_recipe(
        SHIV,
        1,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],
        None,
    )?;

    // 2. 投掷飞刀：自定义弹幕 + useStyle=1 甩出 + hide_item/no_contact_damage。
    context.register_projectile(
        KNIFE_BOLT,
        12,
        12,
        &projectile_pixels(),
        ProjectileOptions {
            behavior: ProjectileBehavior::Custom,
            lifetime: 180,
            penetrate: 1,
            tile_collide: true,
            range: 320.0,
            ..Default::default()
        },
    )?;
    context.register_item(ItemSpec {
        name: KNIFE,
        display: c"测试飞刀",
        tooltip: Some(c"useStyle=1 甩出 + 自定义弹幕，验证投掷物"),
        width: 16,
        height: 16,
        rgba: &sprite(c"knife"),
        options: ItemOptions {
            use_style: 1,
            use_ticks: 15,
            max_stack: 999,
            consumable: true,
            ..Default::default()
        },
        on_use: None,
    })?;
    // 注意顺序：set_item_attack 必须先于 bind_item_projectile——
    // bind 会读取 entry.attack（src/player_projectile.rs:683），还没 set 时返回 -2。
    context.set_item_attack(
        KNIFE,
        ItemAttack {
            class: AttackClass::Ranged,
            damage: 10,
            knockback: 2.0,
            shoot_speed: 9.0,
            hide_item: true,
            no_contact_damage: true,
            ..Default::default()
        },
    )?;
    context.bind_item_projectile(
        KNIFE,
        KNIFE_BOLT,
        rustloader_sdk::ProjectileTrigger::NormalUse,
    )?;
    context.add_item_recipe(
        KNIFE,
        10,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],
        None,
    )?;

    Ok(())
}

/// 16x16 的短剑贴图按最近邻放大到 32x32：近战判定框宽度取自贴图帧宽，放大
/// 后才能对上原版短剑的刺击长度。
fn sprite32(kind: &std::ffi::CStr) -> [u8; 32 * 32 * 4] {
    let source = sprite(kind);
    let mut rgba = [0; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let src = (((y / 2) * 16 + (x / 2)) * 4) as usize;
            let dst = ((y * 32 + x) * 4) as usize;
            rgba[dst..dst + 4].copy_from_slice(&source[src..src + 4]);
        }
    }
    rgba
}

fn sprite(kind: &std::ffi::CStr) -> [u8; 16 * 16 * 4] {
    let mut rgba = [0; 16 * 16 * 4];
    for y in 0_i32..16 {
        for x in 0_i32..16 {
            let color = match kind {
                // 短剑：竖直青色刃 + 棕色柄。
                value if value == c"shiv" && (6..=9).contains(&x) && (2..=13).contains(&y) => {
                    [120, 210, 250, 255]
                }
                value if value == c"shiv" && (6..=9).contains(&x) && (13..=14).contains(&y) => {
                    [157, 100, 56, 255]
                }
                // 飞刀：对角亮黄色。
                value if value == c"knife" && (x + y - 14).abs() <= 2 && (3..=13).contains(&x) => {
                    [250, 210, 90, 255]
                }
                _ => continue,
            };
            let i = ((y * 16 + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    rgba
}

fn projectile_pixels() -> [u8; 12 * 12 * 4] {
    let mut rgba = [0; 12 * 12 * 4];
    for y in 0_i32..12 {
        for x in 0_i32..12 {
            if (x + y - 11).abs() <= 2 && (2..=10).contains(&x) {
                let i = ((y * 12 + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[250, 210, 90, 255]);
            }
        }
    }
    rgba
}

fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);
