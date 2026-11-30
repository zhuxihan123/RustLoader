use rustloader_sdk::{export_mod, Context, Ingredient, InitResult, Level, Recipe};

fn init(context: &Context<'_>) -> InitResult {
    context.add_recipe(Recipe {
        result: 8,
        count: 1,
        ingredients: &[Ingredient { item: 9, count: 3 }],
        station: None,
    })?;
    Err("EXPECTED TEST FAILURE: rollback the three-wood recipe".into())
}

fn cleanup(context: &Context<'_>) {
    context.log(
        Level::Info,
        "PASS failure: cleanup called after initialization failure",
    );
}

export_mod!(init, cleanup);
