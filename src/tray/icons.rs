use crate::config::settings::{IconDefinition, IconSource, IconsConfig};
use crate::error::Result;
use crate::tray::icon_cache::IconCache;
use log::warn;
use std::path::Path;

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

/// Generate tray icons for the given state using the new config structure
pub async fn generate_tray_icons_cached(
    config: &IconsConfig,
    cache: &IconCache,
    is_active: bool,
    is_dark: bool,
) -> Result<Vec<ksni::Icon>> {
    let icon_def = if is_active {
        &config.active
    } else {
        &config.inactive
    };

    // Validate the icon definition
    icon_def.validate()?;

    // Get the theme name for caching
    let theme = if is_dark { "dark" } else { "light" };
    let state = if is_active { "active" } else { "inactive" };

    match icon_def.get_source()? {
        IconSource::Font => {
            generate_font_icons(icon_def, &config.font.font_name, cache, state, theme).await
        }
        IconSource::File => {
            generate_file_icons(icon_def, cache, state, theme).await
        }
        IconSource::Embedded => {
            generate_embedded_icons(cache, is_active, is_dark, state, theme).await
        }
    }
}

/// Generate font-based icons
async fn generate_font_icons(
    icon_def: &IconDefinition,
    default_font: &str,
    cache: &IconCache,
    state: &str,
    theme: &str,
) -> Result<Vec<ksni::Icon>> {
    let value = icon_def.value.as_ref().ok_or_else(|| {
        crate::error::CaffeinateError::Config {
            message: "Font source requires 'value' field".into(),
        }
    })?;

    let font_name = icon_def.get_font_name(default_font);

    // Build cache key
    let cache_key = IconCache::build_key("font", state, 0, theme, Some(&font_name));

    // Try to get from cache or generate
    let icons = cache
        .get_or_generate(cache_key.clone(), || {
            // Extract the first character
            let mut chars = value.chars();
            if let Some(ch) = chars.next() {
                if chars.next().is_some() {
                    warn!(
                        "Font icon string '{}' contains multiple characters; using the first one",
                        value
                    );
                }

                // Try to render the glyph
                if let Some(icons) = super::font_renderer::render_glyph_pixmaps(
                    ch,
                    theme == "dark",
                    Some(&font_name),
                ) {
                    // Convert Vec<ksni::Icon> to Vec<u8> for caching
                    Ok(serialize_icons(&icons))
                } else {
                    warn!(
                        "Failed to render font glyph '{}' (font: {}); falling back to embedded icon",
                        value, font_name
                    );
                    // Fall back to embedded
                    let icons = generate_embedded_icons_sync(state == "active", theme == "dark");
                    Ok(serialize_icons(&icons))
                }
            } else {
                warn!("Font icon value is empty; falling back to embedded icon");
                let icons = generate_embedded_icons_sync(state == "active", theme == "dark");
                Ok(serialize_icons(&icons))
            }
        })
        .await?;

    Ok(deserialize_icons(&icons))
}

/// Generate file-based icons
async fn generate_file_icons(
    icon_def: &IconDefinition,
    cache: &IconCache,
    state: &str,
    theme: &str,
) -> Result<Vec<ksni::Icon>> {
    let path = icon_def.get_file_path().ok_or_else(|| {
        crate::error::CaffeinateError::Config {
            message: "File source requires 'path' field".into(),
        }
    })?;

    // Check if file needs reloading
    let should_reload = cache.should_reload_file(&path).await.unwrap_or(true);

    // Build cache key with file path
    let cache_key = IconCache::build_key("file", state, 0, theme, Some(&path.to_string_lossy()));

    if should_reload {
        cache.invalidate(&cache_key).await;
        cache.update_file_mtime(path.clone()).await?;
    }

    // Try to get from cache or generate
    let icons = cache
        .get_or_generate(cache_key.clone(), || {
            // Load the image file
            load_image_file(&path).or_else(|e| {
                warn!("Failed to load image file {}: {}; falling back to embedded icon", path.display(), e);
                // Fall back to embedded
                let icons = generate_embedded_icons_sync(state == "active", theme == "dark");
                Ok(serialize_icons(&icons))
            })
        })
        .await?;

    Ok(deserialize_icons(&icons))
}

/// Generate embedded icons (built-in coffee cup)
async fn generate_embedded_icons(
    cache: &IconCache,
    is_active: bool,
    is_dark: bool,
    state: &str,
    theme: &str,
) -> Result<Vec<ksni::Icon>> {
    // Build cache key
    let cache_key = IconCache::build_key("embedded", state, 0, theme, None);

    // Try to get from cache or generate
    let icons = cache
        .get_or_generate(cache_key.clone(), || {
            let icons = generate_embedded_icons_sync(is_active, is_dark);
            Ok(serialize_icons(&icons))
        })
        .await?;

    Ok(deserialize_icons(&icons))
}

/// Generate embedded icons synchronously (for fallback)
fn generate_embedded_icons_sync(is_active: bool, is_dark: bool) -> Vec<ksni::Icon> {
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

/// Load an image file and convert to ksni icons
fn load_image_file(path: &Path) -> Result<Vec<u8>> {
    use image::GenericImageView;

    // Load the image
    let img = image::open(path).map_err(|e| crate::error::CaffeinateError::Config {
        message: format!("Failed to load image file: {}", e),
    })?;

    // Generate icons at multiple sizes
    let sizes = vec![256, 128, 96, 64, 48, 32, 24, 20, 16];
    let mut icons = Vec::new();

    for size in sizes {
        // Resize the image
        let resized = img.resize_exact(size, size, image::imageops::FilterType::Lanczos3);

        // Convert to ARGB format for ksni
        let mut data = Vec::with_capacity((size * size * 4) as usize);

        for (_x, _y, pixel) in resized.pixels() {
            let rgba = pixel.0;
            // ksni expects ARGB format
            data.push(rgba[3]); // Alpha
            data.push(rgba[0]); // Red
            data.push(rgba[1]); // Green
            data.push(rgba[2]); // Blue
        }

        icons.push(ksni::Icon {
            width: size as i32,
            height: size as i32,
            data,
        });
    }

    Ok(serialize_icons(&icons))
}

/// Serializable representation of ksni::Icon
#[derive(serde::Serialize, serde::Deserialize)]
struct SerializableIcon {
    width: i32,
    height: i32,
    data: Vec<u8>,
}

impl From<&ksni::Icon> for SerializableIcon {
    fn from(icon: &ksni::Icon) -> Self {
        Self {
            width: icon.width,
            height: icon.height,
            data: icon.data.clone(),
        }
    }
}

impl From<SerializableIcon> for ksni::Icon {
    fn from(icon: SerializableIcon) -> Self {
        Self {
            width: icon.width,
            height: icon.height,
            data: icon.data,
        }
    }
}

/// Serialize a vector of icons to bytes for caching
fn serialize_icons(icons: &[ksni::Icon]) -> Vec<u8> {
    let serializable: Vec<SerializableIcon> = icons.iter().map(SerializableIcon::from).collect();
    bincode::serialize(&serializable).unwrap_or_else(|_| Vec::new())
}

/// Deserialize bytes back to icons
fn deserialize_icons(data: &[u8]) -> Vec<ksni::Icon> {
    bincode::deserialize::<Vec<SerializableIcon>>(data)
        .map(|icons| icons.into_iter().map(ksni::Icon::from).collect())
        .unwrap_or_else(|_| Vec::new())
}

/// Legacy function for backward compatibility (will be removed later)
pub fn generate_tray_icons(_config: &IconsConfig, is_active: bool, is_dark: bool) -> Vec<ksni::Icon> {
    // For now, just use embedded icons without cache
    generate_embedded_icons_sync(is_active, is_dark)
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
