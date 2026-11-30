pub fn sprite(palette: u8) -> [u8; 32 * 32 * 4] {
    let mut image = [0; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let dx = x as i32 - 16;
            let dy = y as i32 - 19;
            let distance = dx * dx * 4 + dy * dy * 7;
            let mut color = match (x, y) {
                (11..=12 | 19..=20, 16..=19) => [53, 28, 35, 255],
                _ if distance < 400 && y < 14 => [255, 223, 151, 255],
                _ if distance < 635 => [239, 153, 50, 255],
                _ if distance < 785 => [129, 65, 44, 255],
                _ => continue,
            };
            match palette {
                0 => color.swap(1, 2),
                1 => color.swap(0, 1),
                2 => color.swap(0, 2),
                _ => {}
            }
            let offset = (y * 32 + x) * 4;
            image[offset..offset + 4].copy_from_slice(&color);
        }
    }
    image
}

#[allow(dead_code)] // The natural-spawn example shares this sprite module.
pub fn bolt(color: [u8; 3]) -> [u8; 12 * 12 * 4] {
    let mut image = [0; 12 * 12 * 4];
    for y in 0..12 {
        for x in 0..12 {
            let dx = x as i32 * 2 - 11;
            let dy = y as i32 * 2 - 11;
            let distance = dx * dx + dy * dy;
            if distance <= 100 {
                let rgba = if distance <= 30 {
                    [255, 248, 221, 255]
                } else {
                    [color[0], color[1], color[2], 255]
                };
                let offset = (y * 12 + x) * 4;
                image[offset..offset + 4].copy_from_slice(&rgba);
            }
        }
    }
    image
}
