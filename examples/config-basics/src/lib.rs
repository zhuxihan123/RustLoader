//! 设置项的可视化演示 mod。
//!
//! 「调试连发枪」在 `init` 时读取自己的 `config.values.json`：
//! - `power`（1–10）决定一次发射几发弹幕；
//! - `mode`（快速/普通/重击）决定速度、散角与伤害加成；
//! - `verbose` 为真时把读到的值写进模组日志。
//!
//! 改完设置后重新加载这个模组（或重启游戏）即生效。

use rustloader_sdk::{
    export_mod, AttackClass, Context, InitResult, ItemAttack, ItemIngredient, ItemOptions,
    ItemSpec, ProjectileBehavior, ProjectileOptions,
};
use std::ffi::CStr;

const GUN: &CStr = c"ConfigBlaster";
const BOLT: &CStr = c"ConfigBlasterBolt";

struct Settings {
    power: i32,
    mode: String,
    verbose: bool,
}

fn read_settings(context: &Context<'_>) -> Settings {
    let mut settings = Settings {
        power: 3,
        mode: "normal".to_string(),
        verbose: false,
    };
    let path = context.private_dir().join("config.values.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return settings;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return settings;
    };
    let Some(values) = json.get("values").and_then(|value| value.as_object()) else {
        return settings;
    };
    if let Some(power) = values.get("power").and_then(|value| value.as_i64()) {
        settings.power = power.clamp(1, 8) as i32;
    }
    if let Some(mode) = values.get("mode").and_then(|value| value.as_str()) {
        settings.mode = mode.to_string();
    }
    if let Some(verbose) = values.get("verbose").and_then(|value| value.as_bool()) {
        settings.verbose = verbose;
    }
    settings
}

fn init(context: &Context<'_>) -> InitResult {
    let settings = read_settings(context);
    if settings.verbose {
        context.log(
            rustloader_sdk::Level::Info,
            &format!(
                "config-basics: power={}, mode={}",
                settings.power, settings.mode
            ),
        );
    }

    // 力度 = 一次发射几发；模式 = 速度 / 散角 / 额外伤害。
    let (speed, spread, bonus) = match settings.mode.as_str() {
        "fast" => (18.0, 4.0, 0),
        "heavy" => (7.0, 26.0, 12),
        _ => (12.0, 12.0, 4),
    };
    let count = settings.power.clamp(1, 8) as u8;

    context.register_projectile(
        BOLT,
        12,
        12,
        &bolt_pixels(),
        ProjectileOptions {
            behavior: ProjectileBehavior::Custom,
            lifetime: 150,
            penetrate: 1,
            tile_collide: true,
            range: 420.0,
            ..Default::default()
        },
    )?;
    context.register_item(ItemSpec {
        name: GUN,
        display: c"调试连发枪",
        tooltip: Some(c"一次发射 power 发弹幕；mode 改速度与散角"),
        width: 32,
        height: 32,
        rgba: &gun_pixels(),
        options: ItemOptions {
            use_style: 5,
            use_ticks: 22,
            ..Default::default()
        },
        on_use: None,
    })?;
    context.set_item_attack(
        GUN,
        ItemAttack {
            class: AttackClass::Ranged,
            damage: 12 + bonus,
            knockback: 1.5,
            shoot_speed: speed,
            hide_item: false,
            no_contact_damage: true,
            ..Default::default()
        },
    )?;
    context.bind_item_projectile(GUN, BOLT, rustloader_sdk::ProjectileTrigger::NormalUse)?;
    context.set_projectile_burst(BOLT, count, speed, spread)?;
    context.add_item_recipe(
        GUN,
        1,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],
        None,
    )?;
    Ok(())
}

fn cleanup(_: &Context<'_>) {}

/// 32×32 的枪形贴图：深灰枪身 + 亮色枪口。
fn gun_pixels() -> [u8; 32 * 32 * 4] {
    let mut rgba = [0; 32 * 32 * 4];
    for y in 0_i32..32 {
        for x in 0_i32..32 {
            let color = if (8..=22).contains(&y) && (2..=28).contains(&x) {
                [70, 76, 92, 255]
            } else if (12..=18).contains(&y) && (22..=30).contains(&x) {
                [240, 200, 90, 255]
            } else if (4..=10).contains(&y) && (6..=14).contains(&x) {
                [120, 128, 148, 255]
            } else {
                continue;
            };
            let i = ((y * 32 + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    rgba
}

fn bolt_pixels() -> [u8; 12 * 12 * 4] {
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

export_mod!(init, cleanup);
