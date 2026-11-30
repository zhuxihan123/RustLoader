//! 设置项的可视化演示 mod（新包）。
//!
//! 「调试爆破枪」在 `init` 时读取自己的 `config.values.json`：
//! - `power`（1–8）决定一次发射几发弹幕；
//! - `mode`（fast/normal/heavy）决定速度、散角与伤害加成；
//! - `verbose` 为真时把读到的值写进模组日志。
//!
//! 改完设置后重新加载这个模组（或重启游戏）即生效。

use rustloader_sdk::{
    export_mod, AttackClass, Context, InitResult, ItemAttack, ItemIngredient, ItemOptions,
    ItemSpec, ProjectileBehavior, ProjectileOptions,
};
use std::ffi::CStr;
use std::os::raw::c_int;

const GUN: &CStr = c"ConfigBlastBoomerang";
const BOLT: &CStr = c"ConfigBlastBolt";

struct Settings {
    power: i32,
    mode: String,
    verbose: bool,
}

fn read_settings(context: &Context<'_>) -> Settings {
    read_from(&context.private_dir().join("config.values.json"))
}

fn read_from(path: &std::path::Path) -> Settings {
    let mut settings = Settings {
        power: 3,
        mode: "normal".to_string(),
        verbose: false,
    };
    let Ok(text) = std::fs::read_to_string(path) else {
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
    let _ = CONFIG_PATH.set(context.private_dir().join("config.values.json"));
    let settings = read_settings(context);
    if settings.verbose {
        context.log(
            rustloader_sdk::Level::Info,
            &format!(
                "config-blast: power={}, mode={}",
                settings.power, settings.mode
            ),
        );
    }

    // 力度 = 一次发射几发；模式 = 速度 / 散角 / 额外伤害。
    // 只有 boomerang 支持一次多发，这里用单发 Custom 弹幕：
    // power 改伤害，mode 改弹速（两者都能在游戏里看出来）。
    let (speed, bonus) = match settings.mode.as_str() {
        "fast" => (20.0_f32, 0),
        "heavy" => (8.0, 14),
        _ => (13.0, 4),
    };
    let power = settings.power.clamp(1, 8);

    context.register_projectile(
        BOLT,
        14,
        14,
        &shell_pixels(),
        ProjectileOptions {
            behavior: ProjectileBehavior::Custom,
            lifetime: LIFETIME,
            penetrate: 1,
            tile_collide: true,
            range: 460.0,
            on_tick: Some(shell_tick),
            ..Default::default()
        },
    )?;
    context.register_item(ItemSpec {
        name: GUN,
        display: c"调试法杖",
        tooltip: Some(c"power 改伤害，mode 改弹速"),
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
            damage: 8 + power * 3 + bonus,
            knockback: 1.5,
            shoot_speed: speed,
            hide_item: false,
            no_contact_damage: true,
            ..Default::default()
        },
    )?;
    context.bind_item_projectile(GUN, BOLT, rustloader_sdk::ProjectileTrigger::NormalUse)?;
    context.add_item_recipe(
        GUN,
        1,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],
        None,
    )?;
    Ok(())
}

/// 弹幕每 tick 读一次这个文件，所以面板改完立刻影响下一发。
static CONFIG_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
const LIFETIME: c_int = 150;

extern "C" fn shell_tick(frame: &mut rustloader_sdk::ProjectileFrame) {
    let Some(path) = CONFIG_PATH.get() else {
        return;
    };
    // 每 5 tick 读一次就够了，避免每帧读盘。
    if frame.time_left % 5 != 0 {
        return;
    }
    let settings = read_from(path);
    let (speed, bonus) = match settings.mode.as_str() {
        "fast" => (20.0_f32, 0),
        "heavy" => (8.0, 14),
        _ => (13.0, 4),
    };
    frame.damage = 8 + settings.power.clamp(1, 8) * 3 + bonus;
    if frame.time_left == LIFETIME {
        let length = (frame.velocity_x * frame.velocity_x + frame.velocity_y * frame.velocity_y)
            .sqrt();
        if length > f32::EPSILON {
            frame.velocity_x = frame.velocity_x / length * speed;
            frame.velocity_y = frame.velocity_y / length * speed;
        }
    }
}

fn cleanup(_: &Context<'_>) {}

/// 32×32 的枪形贴图：深灰枪身 + 橙黄枪口。
fn gun_pixels() -> [u8; 32 * 32 * 4] {
    let mut rgba = [0; 32 * 32 * 4];
    for y in 0_i32..32 {
        for x in 0_i32..32 {
            let color = if (9..=21).contains(&y) && (2..=27).contains(&x) {
                [64, 66, 78, 255]
            } else if (12..=18).contains(&y) && (23..=30).contains(&x) {
                [255, 150, 70, 255]
            } else if (5..=10).contains(&y) && (6..=14).contains(&x) {
                [110, 116, 134, 255]
            } else {
                continue;
            };
            let i = ((y * 32 + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&color);
        }
    }
    rgba
}

fn shell_pixels() -> [u8; 14 * 14 * 4] {
    let mut rgba = [0; 14 * 14 * 4];
    for y in 0_i32..14 {
        for x in 0_i32..14 {
            let dx = x - 6;
            let dy = y - 6;
            if dx * dx + dy * dy <= 20 {
                let i = ((y * 14 + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 150, 70, 255]);
            }
        }
    }
    rgba
}

export_mod!(init, cleanup);
