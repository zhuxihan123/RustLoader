//! 自测电池：在 `init` 里跑一组断言，向 `rustloader.log` 打印
//! `SELFTEST case=<名字> status=PASS|FAIL`，最后打印一行汇总。
//!
//! 加载器日志里出现任意 FAIL 时，`init` 返回 `Err`，加载器会回滚本次注册；
//! `tools/triage_log.py --strict` 和 `tools/device-test.ps1` 会把 FAIL 判红。
//!
//! 真机用法：
//! 1. 打包安装本示例（`build-android.ps1`），
//! 2. 进游戏让它加载，
//! 3. `python tools/device-test.ps1 -ModId zhuxihan123.rustloader.test.selftest`。

use rustloader_sdk::{
    export_mod, log_check, Context, Feature, InitResult, ItemAttack, ItemIngredient, ItemOptions,
    ItemSpec, Level, ProjectileOptions, ProjectileTrigger,
};

/// 每个断言都走这里：打印一行，同时累计通过/失败数。
macro_rules! check {
    ($ctx:expr, $passed:ident, $failed:ident, $name:literal, $cond:expr) => {{
        if log_check!($ctx, $name, $cond) {
            $passed += 1;
        } else {
            $failed += 1;
        }
    }};
}

fn init(context: &Context<'_>) -> InitResult {
    let mut passed = 0usize;
    let mut failed = 0usize;

    check!(
        context,
        passed,
        failed,
        "abi_at_least_24",
        context.capabilities().abi() >= 24
    );
    check!(
        context,
        passed,
        failed,
        "supports_item",
        context.supports(Feature::Item)
    );
    check!(
        context,
        passed,
        failed,
        "supports_projectile",
        context.supports(Feature::Projectile)
    );

    // 2x2 的纯色贴图足够验证注册链路；不依赖任何外部资源文件。
    let rgba = [180u8, 220, 255, 255].repeat(4);

    check!(
        context,
        passed,
        failed,
        "register_item",
        context
            .register_item(ItemSpec {
                name: c"selftest_probe",
                display: c"Self Test Probe",
                tooltip: Some(c"注册链路自测用，不是给玩家用的物品。"),
                width: 2,
                height: 2,
                rgba: &rgba,
                options: ItemOptions::default(),
                on_use: None,
            })
            .is_ok()
    );
    check!(
        context,
        passed,
        failed,
        "register_projectile",
        context
            .register_projectile(c"selftest_shard", 2, 2, &rgba, ProjectileOptions::default())
            .is_ok()
    );
    // 名字必须是不含 '/' 的裸名（字母/数字/下划线，<=64）：
    // 加载器按 (mod_id, name) 存，名字里带斜杠会被 register 直接拒掉。
    // bind 还要求该物品先 set_item_attack（loader 里 entry.attack 为 None 时返回 INVALID）。
    check!(
        context,
        passed,
        failed,
        "set_item_attack",
        context
            .set_item_attack(
                c"selftest_probe",
                ItemAttack {
                    damage: 1,
                    ..Default::default()
                }
            )
            .is_ok()
    );
    let bind = context.bind_item_projectile(
        c"selftest_probe",
        c"selftest_shard",
        ProjectileTrigger::NormalUse,
    );
    if let Err(error) = &bind {
        context.log(Level::Error, &format!("bind_item_projectile: {error}"));
    }
    check!(
        context,
        passed,
        failed,
        "bind_item_projectile",
        bind.is_ok()
    );
    let recipe = context.add_item_recipe(
        c"selftest_probe",
        1,
        &[ItemIngredient::Custom {
            name: c"selftest_probe",
            count: 1,
        }],
        None,
    );
    if let Err(error) = &recipe {
        context.log(Level::Error, &format!("add_item_recipe: {error}"));
    }
    check!(context, passed, failed, "add_item_recipe", recipe.is_ok());

    context.log(
        Level::Info,
        &format!("SELFTEST SUMMARY passed={} failed={}", passed, failed),
    );

    if failed > 0 {
        return Err(format!("{failed} selftest case(s) failed").into());
    }
    Ok(())
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "selftest cleanup");
}

export_mod!(init, cleanup);
