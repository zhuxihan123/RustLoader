//! 配置面板测试 mod B：一个 enum + 一个 bool 设置。

use rustloader_sdk::{export_mod, Context, InitResult, Level};

fn init(context: &Context<'_>) -> InitResult {
    context.log(
        Level::Info,
        "config-choice: loaded, settings live in config.json",
    );
    Ok(())
}

fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);
