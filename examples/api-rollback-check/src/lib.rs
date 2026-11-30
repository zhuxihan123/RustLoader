//! 回滚验证包：必须排在 `api-failure` 之后加载（dev-scan 清单里一行接一行）。
//!
//! `api-failure` 会注册 `failure_probe` 物品、`failure_shard` 弹幕和一条配方后
//! 故意失败。如果加载器的回滚真的把它们注销了，本包就能用同样的名字重新注册；
//! 如果回滚漏了物品或弹幕，注册会报 `invalid or duplicate item name`，
//! 本包也会失败并在日志里写 `ROLLBACK CHECK FAILED`。
//!
//! 真机判读：
//! - `ROLLBACK CHECK: failure_probe + failure_shard were free` → 回滚干净；
//! - `ROLLBACK CHECK FAILED: ...` → 上一次失败留下了残留（看括号里的错误）。

use rustloader_sdk::{
    export_mod, Context, InitResult, ItemOptions, ItemSpec, Level, ProjectileOptions,
};

fn init(context: &Context<'_>) -> InitResult {
    let rgba = [90u8, 255, 120, 255].repeat(4);
    let item = context
        .register_item(ItemSpec {
            name: c"failure_probe",
            display: c"Rollback Check Probe",
            tooltip: Some(c"回滚验证：前一个包失败后这个名字应该已经空出来。"),
            width: 2,
            height: 2,
            rgba: &rgba,
            options: ItemOptions::default(),
            on_use: None,
        })
        .map_err(|error| error.to_string());
    let projectile = context
        .register_projectile(c"failure_shard", 2, 2, &rgba, ProjectileOptions::default())
        .map_err(|error| error.to_string());
    match (item, projectile) {
        (Ok(()), Ok(())) => {
            context.log(
                Level::Info,
                "ROLLBACK CHECK: failure_probe + failure_shard were free; previous init was unregistered",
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
