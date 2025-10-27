use crate::config::settings::IconConfig;
use log::warn;

pub fn create_icon_size(is_active: bool, is_dark_theme: bool, size: usize) -> ksni::Icon {
    let width = size;
    let height = size;
    let mut data = Vec::with_capacity(width * height * 4);

    for y in 0..height {
        let fy = y as f32 + 0.5;
        for x in 0..width {
            let fx = x as f32 + 0.5;
            let (r, g, b, a) = if is_active {
                let cup_color = if is_dark_theme {
                    (255, 205, 120, 255)
                } else {
                    (166, 94, 46, 255)
                };
                let steam_color = if is_dark_theme {
                    (248, 248, 248, 220)
                } else {
                    (180, 180, 180, 200)
                };

                if is_cup_body(fx, fy, width, height)
                    || is_cup_base(fx, fy, width, height)
                    || is_cup_handle(fx, fy, width, height)
                {
                    cup_color
                } else if is_cup_steam(fx, fy, width, height) {
                    steam_color
                } else {
                    (0, 0, 0, 0)
                }
            } else {
                let outline_color = if is_dark_theme {
                    (240, 240, 240, 235)
                } else {
                    (80, 80, 80, 230)
                };

                if is_cup_outline(fx, fy, width, height)
                    || is_cup_base_outline(fx, fy, width, height)
                    || is_cup_handle_outline(fx, fy, width, height)
                {
                    outline_color
                } else {
                    (0, 0, 0, 0)
                }
            };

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
        create_icon_size(is_active, is_dark, 256),
        create_icon_size(is_active, is_dark, 128),
        create_icon_size(is_active, is_dark, 96),
        create_icon_size(is_active, is_dark, 64),
        create_icon_size(is_active, is_dark, 48),
        create_icon_size(is_active, is_dark, 32),
        create_icon_size(is_active, is_dark, 24),
        create_icon_size(is_active, is_dark, 20),
        create_icon_size(is_active, is_dark, 16),
    ]
}

fn is_cup_body(fx: f32, fy: f32, width: usize, height: usize) -> bool {
    let w = width as f32;
    let h = height as f32;
    in_round_rect(fx, fy, 0.12 * w, 0.88 * w, 0.22 * h, 0.80 * h, 0.20 * w)
}

fn is_cup_base(fx: f32, fy: f32, width: usize, height: usize) -> bool {
    let w = width as f32;
    let h = height as f32;
    fy >= 0.80 * h && fy <= 0.88 * h && fx >= 0.18 * w && fx <= 0.82 * w
}

fn is_cup_handle(fx: f32, fy: f32, width: usize, height: usize) -> bool {
    let w = width as f32;
    let h = height as f32;
    in_ring(fx, fy, 0.90 * w, 0.52 * h, 0.30 * w, 0.15 * w)
}

fn is_cup_steam(fx: f32, fy: f32, width: usize, height: usize) -> bool {
    let w = width as f32;
    let h = height as f32;
    let line1 = fy >= 0.14 * h && fy <= 0.38 * h && fx >= 0.30 * w && fx <= 0.38 * w;
    let line2 = fy >= 0.10 * h && fy <= 0.34 * h && fx >= 0.44 * w && fx <= 0.52 * w;
    let line3 = fy >= 0.16 * h && fy <= 0.38 * h && fx >= 0.58 * w && fx <= 0.66 * w;
    line1 || line2 || line3
}

fn is_cup_outline(fx: f32, fy: f32, width: usize, height: usize) -> bool {
    let w = width as f32;
    let h = height as f32;
    on_round_rect(
        fx,
        fy,
        RoundRectBorder {
            left: 0.12 * w,
            right: 0.88 * w,
            top: 0.22 * h,
            bottom: 0.80 * h,
            radius: 0.20 * w,
            thickness: 0.070 * w,
        },
    )
}

fn is_cup_base_outline(fx: f32, fy: f32, width: usize, height: usize) -> bool {
    let w = width as f32;
    let h = height as f32;
    let top = 0.82 * h;
    let bottom = 0.88 * h;
    let left = 0.18 * w;
    let right = 0.82 * w;
    fy >= top && fy <= bottom && (fx <= left + 0.07 * w || fx >= right - 0.07 * w)
}

fn is_cup_handle_outline(fx: f32, fy: f32, width: usize, height: usize) -> bool {
    let w = width as f32;
    let h = height as f32;
    on_ring(fx, fy, 0.90 * w, 0.52 * h, 0.30 * w, 0.16 * w, 0.060 * w)
}

fn in_round_rect(
    fx: f32,
    fy: f32,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    radius: f32,
) -> bool {
    if fx < left || fx > right || fy < top || fy > bottom {
        return false;
    }

    let clamped_x = if fx < left + radius {
        left + radius
    } else if fx > right - radius {
        right - radius
    } else {
        fx
    };

    let clamped_y = if fy < top + radius {
        top + radius
    } else if fy > bottom - radius {
        bottom - radius
    } else {
        fy
    };

    let dx = fx - clamped_x;
    let dy = fy - clamped_y;
    dx * dx + dy * dy <= radius * radius
}

struct RoundRectBorder {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    radius: f32,
    thickness: f32,
}

fn on_round_rect(fx: f32, fy: f32, border: RoundRectBorder) -> bool {
    let RoundRectBorder {
        left,
        right,
        top,
        bottom,
        radius,
        thickness,
    } = border;

    if !in_round_rect(fx, fy, left, right, top, bottom, radius) {
        return false;
    }

    let inner_radius = (radius - thickness).max(0.0);
    !in_round_rect(
        fx,
        fy,
        left + thickness,
        right - thickness,
        top + thickness,
        bottom - thickness,
        inner_radius,
    )
}

fn in_ring(fx: f32, fy: f32, cx: f32, cy: f32, outer_r: f32, inner_r: f32) -> bool {
    let dx = fx - cx;
    let dy = fy - cy;
    let dist2 = dx * dx + dy * dy;
    dist2 <= outer_r * outer_r && dist2 >= inner_r * inner_r
}

fn on_ring(fx: f32, fy: f32, cx: f32, cy: f32, outer_r: f32, inner_r: f32, thickness: f32) -> bool {
    if !in_ring(fx, fy, cx, cy, outer_r, inner_r) {
        return false;
    }

    !in_ring(fx, fy, cx, cy, outer_r - thickness, inner_r + thickness)
}
