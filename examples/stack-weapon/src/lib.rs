use rustloader_sdk::{export_mod, Context, InitResult, Level, SoundCue};

fn init(context: &Context<'_>) -> InitResult {
    context.register_stack_weapon(
        c"StarStack",
        c"Star Stack",
        &weapon_sprite(),
        &bolt_sprite(),
        18,
        3,
    )?;
    context.log(Level::Info, "Star Stack registered");
    context.set_sound(SoundCue::ItemUse, &test_tone(520.0, 1050.0, 150), 1)?;
    Ok(())
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "Star Stack unloaded");
}

fn rect<const N: usize>(
    pixels: &mut [u8; N],
    bounds: (usize, usize, usize, usize),
    width: usize,
    color: [u8; 4],
) {
    let (x, y, w, h) = bounds;
    for row in y..y + h {
        for col in x..x + w {
            let pixel = 4 * (row * width + col);
            pixels[pixel..pixel + 4].copy_from_slice(&color);
        }
    }
}

fn weapon_sprite() -> [u8; 32 * 32 * 4] {
    let mut pixels = [0; 32 * 32 * 4];
    rect(&mut pixels, (3, 11, 25, 9), 32, [16, 26, 49, 255]);
    rect(&mut pixels, (6, 12, 19, 6), 32, [78, 96, 164, 255]);
    rect(&mut pixels, (23, 10, 6, 9), 32, [34, 211, 238, 255]);
    rect(&mut pixels, (8, 17, 7, 9), 32, [23, 37, 63, 255]);
    rect(&mut pixels, (10, 18, 4, 6), 32, [92, 77, 144, 255]);
    rect(&mut pixels, (15, 13, 6, 3), 32, [177, 254, 243, 255]);
    rect(&mut pixels, (25, 12, 5, 4), 32, [232, 255, 247, 255]);
    pixels
}

fn bolt_sprite() -> [u8; 12 * 12 * 4] {
    let mut pixels = [0; 12 * 12 * 4];
    rect(&mut pixels, (2, 4, 8, 4), 12, [38, 145, 228, 230]);
    rect(&mut pixels, (4, 2, 4, 8), 12, [38, 145, 228, 230]);
    rect(&mut pixels, (4, 4, 4, 4), 12, [185, 255, 249, 255]);
    pixels
}

export_mod!(init, cleanup);

fn test_tone(start: f32, end: f32, duration_ms: usize) -> Vec<i16> {
    let frames = 48 * duration_ms;
    let mut phase = 0.0_f32;
    (0..frames)
        .map(|frame| {
            let t = frame as f32 / frames as f32;
            phase += (start + (end - start) * t) * std::f32::consts::TAU / 48_000.0;
            let envelope = (t * 25.0).min(1.0) * (1.0 - t);
            (phase.sin() * envelope * 12_000.0) as i16
        })
        .collect()
}
