pub fn create_icon(is_active: bool, is_dark_theme: bool) -> ksni::Icon {
    let width = 32;
    let height = 32;
    let mut data = Vec::with_capacity(width * height * 4);

    for y in 0..height {
        for x in 0..width {
            let (r, g, b, a) = if is_active {
                // Active state - coffee cup with steam
                if is_cup_pixel(x, y, width, height) {
                    if is_dark_theme {
                        (222, 184, 135, 255) // Light brown for dark theme
                    } else {
                        (139, 69, 19, 255) // Dark brown for light theme
                    }
                } else if is_steam_pixel(x, y, width, height) {
                    if is_dark_theme {
                        (255, 255, 255, 200) // White steam for dark theme
                    } else {
                        (128, 128, 128, 180) // Gray steam for light theme
                    }
                } else {
                    (0, 0, 0, 0) // Transparent
                }
            } else {
                // Inactive state - empty cup outline
                if is_cup_outline(x, y, width, height) {
                    if is_dark_theme {
                        (200, 200, 200, 255) // Light gray for dark theme
                    } else {
                        (64, 64, 64, 255) // Dark gray for light theme
                    }
                } else {
                    (0, 0, 0, 0) // Transparent
                }
            };
            data.extend_from_slice(&[b, g, r, a]); // BGRA format
        }
    }

    ksni::Icon {
        width: width as i32,
        height: height as i32,
        data,
    }
}

fn is_cup_pixel(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 + 2.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Cup body and handle
    (dx < 8.0 && dy > -4.0 && dy < 6.0) || // Main cup body
    (dy > 6.0 && dy < 8.0 && dx < 10.0) || // Base
    (dx > 8.0 && dx < 12.0 && dy > -2.0 && dy < 2.0) // Handle
}

fn is_cup_outline(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 + 2.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Cup outline only
    ((dx >= 7.0 && dx <= 8.0) && dy > -4.0 && dy < 6.0) || // Sides
    (dy >= 5.0 && dy <= 6.0 && dx < 8.0) ||               // Top rim
    (dy >= 7.0 && dy <= 8.0 && dx < 10.0) ||              // Base
    ((dx >= 11.0 && dx <= 12.0) && dy > -2.0 && dy < 2.0) // Handle
}

fn is_steam_pixel(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 - 6.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Simple steam lines
    (dx < 1.0 && dy > -8.0 && dy < 0.0 && (y % 3 == 0))
        || (dx > 2.0 && dx < 3.0 && dy > -6.0 && dy < 2.0 && (y % 4 == 1))
        || (dx > 4.0 && dx < 5.0 && dy > -7.0 && dy < 1.0 && (y % 3 == 2))
}
