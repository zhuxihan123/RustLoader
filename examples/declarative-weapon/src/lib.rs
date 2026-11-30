//! 声明式 mod 示例：全部内容来自 mod.toml，由 tools/modc.py 生成。
//!
//! 改 mod.toml 后重新运行：
//!     python tools/modc.py build examples/declarative-weapon

mod generated;

use rustloader_sdk::{export_mod, Context, InitResult};

fn init(context: &Context<'_>) -> InitResult {
    generated::register(context)?;
    context.log_capabilities();
    Ok(())
}

fn cleanup(_context: &Context<'_>) {}

export_mod!(init, cleanup);
