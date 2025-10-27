pub fn create_icon(is_active: bool, is_dark_theme: bool) -> ksni::Icon {
    create_icon_size(is_active, is_dark_theme, 128)
}

pub fn create_icon_size(is_active: bool, is_dark_theme: bool, size: usize) -> ksni::Icon {
    let width = size;
    let height = size;
    let mut data = Vec::with_capacity(width * height * 4);

    for y in 0..height {
        for x in 0..width {
            let (r, g, b, a) = if is_active {
                // Active state - coffee cup with steam
                if is_cup_pixel(x, y, width, height) {
                    if is_dark_theme {
                        (255, 200, 100, 255) // Bright orange/gold for dark theme
                    } else {
                        (139, 69, 19, 255) // Dark brown for light theme
                    }
                } else if is_steam_pixel(x, y, width, height) {
                    if is_dark_theme {
                        (255, 255, 255, 255) // Bright white steam for dark theme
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
                        (240, 240, 240, 255) // Very light gray for dark theme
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
    let cy = height as f32 / 2.0 + 8.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Cup body and handle (128x128 scale)
    (dx < 32.0 && dy > -16.0 && dy < 24.0) || // Main cup body
    (dy > 24.0 && dy < 32.0 && dx < 40.0) ||  // Base
    (dx > 32.0 && dx < 48.0 && dy > -8.0 && dy < 8.0) // Handle
}

fn is_cup_outline(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 + 8.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Cup outline only (128x128 scale, 6-8 pixels thick)
    ((dx >= 26.0 && dx <= 32.0) && dy > -16.0 && dy < 24.0) || // Sides
    (dy >= 20.0 && dy <= 24.0 && dx < 32.0) ||                 // Top rim
    (dy >= 30.0 && dy <= 32.0 && dx < 40.0) ||                 // Base
    ((dx >= 42.0 && dx <= 48.0) && dy > -8.0 && dy < 8.0)      // Handle
}

fn is_steam_pixel(x: usize, y: usize, width: usize, height: usize) -> bool {
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 - 24.0;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    // Steam lines (128x128 scale, 6 pixels wide)
    (dx < 6.0 && dy > -32.0 && dy < 0.0 && (y % 3 == 0))
        || (dx > 8.0 && dx < 14.0 && dy > -24.0 && dy < 8.0 && (y % 4 == 1))
        || (dx > 16.0 && dx < 22.0 && dy > -28.0 && dy < 6.0 && (y % 3 == 2))
}
