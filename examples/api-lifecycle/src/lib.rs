use rustloader_sdk::{export_mod, Context, InitResult, Level};
use std::fs;

fn init(context: &Context<'_>) -> InitResult {
    let expected = "zhuxihan123.rustloader.test.api-lifecycle";
    if context.mod_id() != expected {
        return Err(format!("unexpected mod ID: {}", context.mod_id()).into());
    }
    let root = context.private_dir();
    if !root.is_absolute() || !root.is_dir() {
        return Err(format!("invalid private directory: {}", root.display()).into());
    }
    let marker = root.join("api-lifecycle-marker.txt");
    fs::write(&marker, expected)?;
    if fs::read_to_string(marker)? != expected {
        return Err("private directory read-back mismatch".into());
    }
    if !context.log(Level::Info, "PASS lifecycle: mod ID, private_dir and log") {
        return Err("could not write lifecycle test log".into());
    }
    Ok(())
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "PASS lifecycle: cleanup called");
}

export_mod!(init, cleanup);
