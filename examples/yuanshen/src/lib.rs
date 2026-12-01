//! 「元神」设置演示 mod：布局来自 `layout.json`，设置项来自 `config.json`。
//!
//! 力度（power）改伤害，模式（mode）改弹速，详细日志（verbose）决定是否打日志。

use rustloader_sdk::{
    export_mod, AttackClass, Context, InitResult, ItemAttack, ItemOptions, ItemSpec,
    ProjectileBehavior, ProjectileOptions,
};
use std::ffi::CStr;

const SWORD: &CStr = c"YuanshenBlade";
const BOLT: &CStr = c"YuanshenBolt";

fn read_values(context: &Context<'_>) -> (i32, String, bool) {
    let mut power = 3;
    let mut mode = "normal".to_string();
    let mut verbose = false;
    if let Ok(text) = std::fs::read_to_string(context.private_dir().join("config.values.json")) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(values) = json.get("values").and_then(|v| v.as_object()) {
                if let Some(v) = values.get("power").and_then(|v| v.as_i64()) {
                    power = v.clamp(1, 10) as i32;
                }
                if let Some(v) = values.get("mode").and_then(|v| v.as_str()) {
                    mode = v.to_string();
                }
                if let Some(v) = values.get("verbose").and_then(|v| v.as_bool()) {
                    verbose = v;
                }
            }
        }
    }
    (power, mode, verbose)
}

fn init(context: &Context<'_>) -> InitResult {
    let (power, mode, verbose) = read_values(context);
    if verbose {
        context.log(
            rustloader_sdk::Level::Info,
            &format!("yuanshen: power={power}, mode={mode}"),
        );
    }
    let speed = match mode.as_str() {
        "fast" => 18.0,
        "heavy" => 8.0,
        _ => 13.0,
    };

    context.register_projectile(
        BOLT,
        10,
        10,
        &bolt_pixels(),
        ProjectileOptions {
            behavior: ProjectileBehavior::Custom,
            lifetime: 120,
            penetrate: 1,
            tile_collide: true,
            range: 400.0,
            ..Default::default()
        },
    )?;
    context.register_item(ItemSpec {
        name: SWORD,
        display: c"元神·试作剑",
        tooltip: Some(c"力度越高伤害越高；模式改弹速"),
        width: 32,
        height: 32,
        rgba: &sword_pixels(),
        options: ItemOptions {
            use_style: 1,
            use_ticks: 20,
            ..Default::default()
        },
        on_use: None,
    })?;
    context.set_item_attack(
        SWORD,
        ItemAttack {
            class: AttackClass::Melee,
            damage: 6 + power * 3,
            knockback: 3.0,
            shoot_speed: speed,
            hide_item: false,
            no_contact_damage: true,
            ..Default::default()
        },
    )?;
    context.bind_item_projectile(SWORD, BOLT, rustloader_sdk::ProjectileTrigger::NormalUse)?;
    Ok(())
}

fn cleanup(_: &Context<'_>) {}

fn sword_pixels() -> [u8; 32 * 32 * 4] {
    let mut rgba = [0; 32 * 32 * 4];
    for y in 0_i32..32 {
        for x in 0_i32..32 {
            let color = if (x - y).abs() <= 2 && (6..=28).contains(&x) {
                [225, 235, 255, 255]
            } else if x <= 6 && (12..=20).contains(&y) {
                [120, 90, 60, 255]
            } else {
                continue;
            };
            let i = ((y * 32 + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    rgba
}

fn bolt_pixels() -> [u8; 10 * 10 * 4] {
    let mut rgba = [0; 10 * 10 * 4];
    for y in 0_i32..10 {
        for x in 0_i32..10 {
            if (x + y - 9).abs() <= 2 {
                let i = ((y * 10 + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[190, 220, 255, 255]);
            }
        }
    }
    rgba
}

export_mod!(init, cleanup);
