//! 初始化失败回滚测试：先注册一组带回调的内容，再故意返回错误。
//!
//! 加载器必须把物品、弹幕、配方全部撤回；游戏继续运行不能崩，
//! 下一次加载也不能撞上旧 ID。走 dev-scan 与 TEF 正常安装都应看到同样的结果。
//!
//! 真机判读：
//! - `FAILURE PROBE registered ...` 说明注册成功、马上要失败；
//! - `init failed for ...` 后面**没有** `cleanup incomplete` 表示注销干净；
//! - `cleanup called` 说明加载器在失败后调用了 mod 的 cleanup；
//! - 之后进世界、走路、打怪不崩，说明注册表里没有残留回调。

use rustloader_sdk::{
    export_mod, Context, InitResult, ItemAttack, ItemIngredient, ItemOptions, ItemSpec, Level,
    ProjectileOptions, ProjectileTrigger,
};

fn init(context: &Context<'_>) -> InitResult {
    // 2x2 纯色贴图，和自测包一样不依赖外部资源。
    let rgba = [255u8, 90, 90, 255].repeat(4);
    context.register_item(ItemSpec {
        name: c"failure_probe",
        display: c"Failure Probe",
        tooltip: Some(c"回滚测试用：初始化失败后不应留在游戏里。"),
        width: 2,
        height: 2,
        rgba: &rgba,
        options: ItemOptions::default(),
        on_use: None,
    })?;
    context.register_projectile(c"failure_shard", 2, 2, &rgba, ProjectileOptions::default())?;
    context.set_item_attack(
        c"failure_probe",
        ItemAttack {
            damage: 1,
            ..Default::default()
        },
    )?;
    context.bind_item_projectile(
        c"failure_probe",
        c"failure_shard",
        ProjectileTrigger::NormalUse,
    )?;
    context.add_item_recipe(
        c"failure_probe",
        1,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],
        None,
    )?;
    context.log(
        Level::Info,
        "FAILURE PROBE registered item+projectile+recipe; failing on purpose",
    );
    Err("EXPECTED TEST FAILURE: rollback probe item, projectile and recipe".into())
}

fn cleanup(context: &Context<'_>) {
    context.log(
        Level::Info,
        "PASS failure: cleanup called after initialization failure",
    );
}

export_mod!(init, cleanup);
