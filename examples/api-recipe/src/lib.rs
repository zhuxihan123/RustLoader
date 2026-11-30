use rustloader_sdk::{export_mod, Context, Ingredient, InitResult, Level, ModError, Recipe};

fn init(context: &Context<'_>) -> InitResult {
    let ingredients = [Ingredient { item: 9, count: 2 }];
    let invalid = context.add_recipe(Recipe {
        result: 8,
        count: 0,
        ingredients: &ingredients,
        station: None,
    });
    if !matches!(&invalid, Err(ModError::Invalid { .. })) {
        return Err(format!("invalid recipe returned {invalid:?}").into());
    }

    context.add_recipe(Recipe {
        result: 8,
        count: 1,
        ingredients: &ingredients,
        station: None,
    })?;
    context.log(
        Level::Info,
        "PASS recipe API: valid recipe queued, invalid recipe rejected",
    );
    Ok(())
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "PASS recipe: cleanup called");
}

export_mod!(init, cleanup);
