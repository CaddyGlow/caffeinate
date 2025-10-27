use crate::config::settings::IconConfig;
use log::warn;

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
            // ksni expects ARGB32 in network byte order
            data.extend_from_slice(&[a, r, g, b]);
        }
    }

    ksni::Icon {
        width: width as i32,
        height: height as i32,
        data,
    }
}

pub fn generate_tray_icons(config: &IconConfig, is_active: bool, is_dark: bool) -> Vec<ksni::Icon> {
    if config.use_nerd_font {
        let glyph_str = if is_active {
            config.active.as_str()
        } else {
            config.inactive.as_str()
        };

        let mut chars = glyph_str.chars();
        if let Some(ch) = chars.next() {
            if chars.next().is_some() {
                warn!(
                    "Nerd Font icon string '{}' contains multiple characters; using the first one",
                    glyph_str
                );
            }

            if let Some(icons) = super::nerd_font::render_glyph_pixmaps(
                ch,
                is_dark,
                config.nerd_font_family.as_deref(),
            ) {
                return icons;
            } else {
                warn!(
                    "Failed to render Nerd Font glyph '{}' (family: {:?}); falling back to built-in icon",
                    glyph_str, config.nerd_font_family
                );
            }
        } else {
            warn!("Nerd Font icon string is empty; falling back to built-in icon");
        }
    }

    vec![
        create_icon(is_active, is_dark),
        create_icon_size(is_active, is_dark, 64),
        create_icon_size(is_active, is_dark, 48),
        create_icon_size(is_active, is_dark, 32),
        create_icon_size(is_active, is_dark, 24),
        create_icon_size(is_active, is_dark, 16),
    ]
}

fn is_cup_pixel(x: usize, y: usize, width: usize, height: usize) -> bool {
    let scale_x = width as f32 / 128.0;
    let scale_y = height as f32 / 128.0;

    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 + 8.0 * scale_y;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    (dx < 32.0 * scale_x && dy > -16.0 * scale_y && dy < 24.0 * scale_y)
        || (dy > 24.0 * scale_y && dy < 32.0 * scale_y && dx < 40.0 * scale_x)
        || (dx > 32.0 * scale_x && dx < 48.0 * scale_x && dy > -8.0 * scale_y && dy < 8.0 * scale_y)
}

fn is_cup_outline(x: usize, y: usize, width: usize, height: usize) -> bool {
    let scale_x = width as f32 / 128.0;
    let scale_y = height as f32 / 128.0;

    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 + 8.0 * scale_y;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    ((dx >= 26.0 * scale_x && dx <= 32.0 * scale_x) && dy > -16.0 * scale_y && dy < 24.0 * scale_y)
        || (dy >= 20.0 * scale_y && dy <= 24.0 * scale_y && dx < 32.0 * scale_x)
        || (dy >= 30.0 * scale_y && dy <= 32.0 * scale_y && dx < 40.0 * scale_x)
        || ((dx >= 42.0 * scale_x && dx <= 48.0 * scale_x)
            && dy > -8.0 * scale_y
            && dy < 8.0 * scale_y)
}

fn is_steam_pixel(x: usize, y: usize, width: usize, height: usize) -> bool {
    let scale_x = width as f32 / 128.0;
    let scale_y = height as f32 / 128.0;

    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0 - 24.0 * scale_y;
    let dx = (x as f32 - cx).abs();
    let dy = y as f32 - cy;

    (dx < 6.0 * scale_x && dy > -32.0 * scale_y && dy < 0.0 && (y % 3 == 0))
        || (dx > 8.0 * scale_x
            && dx < 14.0 * scale_x
            && dy > -24.0 * scale_y
            && dy < 8.0 * scale_y
            && (y % 4 == 1))
        || (dx > 16.0 * scale_x
            && dx < 22.0 * scale_x
            && dy > -28.0 * scale_y
            && dy < 6.0 * scale_y
            && (y % 3 == 2))
}
