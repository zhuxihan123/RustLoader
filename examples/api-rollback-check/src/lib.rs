//! 回滚验证包：必须排在 `api-failure` 之后加载（dev-scan 清单里一行接一行）。
//!
//! 注意这个包**不能**证明前一个包的条目被注销了：`api-failure` 注册在它自己的
//! owner 名下，本包是另一个 owner，两个 owner 各自可以注册同名物品。本包成功
//! 只说明「前一个包失败后，后续包仍能正常初始化」，也就是失败没有把加载器
//! 带坏。
//!
//! 真正回答"前一个 owner 清干净了没有"的是加载器在回滚后写的那一行
//! （`src/lib.rs` 的 `rollback()`）：
//!
//! ```text
//! [INFO] rollback: zhuxihan123.rustloader.test.rollback left items=0 projectiles=0 recipes=0
//! ```
//!
//! 三个计数都是 0 才表示物品、弹幕、配方都撤掉了；任何一项非 0，日志会是
//! `[ERROR]`，并且带 `refused=...` 说明内核拒绝了哪一类注销。
//!
//! 真机判读：
//! - `ROLLBACK CHECK: fresh owner initialised` → 加载器仍可用（本包只能证明这条）；
//! - `ROLLBACK CHECK FAILED: ...` → 上一次失败把加载器带坏了。

use rustloader_sdk::{
    export_mod, Context, InitResult, ItemOptions, ItemSpec, Level, ProjectileOptions,
};

fn init(context: &Context<'_>) -> InitResult {
    let rgba = [90u8, 255, 120, 255].repeat(4);
    let item = context
        .register_item(ItemSpec {
            name: c"rollback_check_probe",
            display: c"Rollback Check Probe",
            tooltip: Some(c"回滚验证：只证明失败之后加载器还能加载新包。"),
            width: 2,
            height: 2,
            rgba: &rgba,
            options: ItemOptions::default(),
            on_use: None,
        })
        .map_err(|error| error.to_string());
    let projectile = context
        .register_projectile(
            c"rollback_check_shard",
            2,
            2,
            &rgba,
            ProjectileOptions::default(),
        )
        .map_err(|error| error.to_string());
    match (item, projectile) {
        (Ok(()), Ok(())) => {
            context.log(
                Level::Info,
                "ROLLBACK CHECK: fresh owner initialised; see the loader rollback line for the previous owner's counts",
            );
            Ok(())
        }
        (item, projectile) => {
            let error = format!(
                "ROLLBACK CHECK FAILED: item={} projectile={}",
                item.err().unwrap_or_else(|| "-".into()),
                projectile.err().unwrap_or_else(|| "-".into()),
            );
            context.log(Level::Error, &error);
            Err(error.into())
        }
    }
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "rollback-check cleanup");
}

export_mod!(init, cleanup);
