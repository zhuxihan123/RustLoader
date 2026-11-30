//! 配置面板测试 mod A：一个 bool + 一个 int 设置。
//!
//! 加载后在暂停菜单第 7 行进入「模组设置」，点这一行会翻转/递增它的值，
//! 结果写回本 mod 私有目录的 `config.values.json`。

use rustloader_sdk::{export_mod, Context, InitResult, Level};

fn init(context: &Context<'_>) -> InitResult {
    context.log(
        Level::Info,
        "config-basics: loaded, settings live in config.json",
    );
    Ok(())
}

fn cleanup(_: &Context<'_>) {}
export_mod!(init, cleanup);
