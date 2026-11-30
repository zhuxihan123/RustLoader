use rustloader_sdk::{export_mod, Context, InitResult, Level};

fn init(context: &Context<'_>) -> InitResult {
    if !context.log(Level::Info, &format!("Hello from {}", context.mod_id())) {
        return Err("could not write the initialization log".into());
    }
    #[cfg(feature = "recipe-demo")]
    context.add_recipe(rustloader_sdk::Recipe {
        result: 8, // Torch
        count: 1,
        ingredients: &[rustloader_sdk::Ingredient { item: 9, count: 1 }], // Wood
        station: None,
    })?;
    Ok(())
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "Hello unloaded");
}

export_mod!(init, cleanup);
