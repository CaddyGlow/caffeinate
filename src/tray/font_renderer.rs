use freetype as ft;
use log::{debug, info, warn};
use std::path::PathBuf;
use std::process::Command;

pub fn render_glyph_pixmaps(
    glyph: char,
    is_dark: bool,
    family_override: Option<&str>,
) -> Option<Vec<ksni::Icon>> {
    info!(
        "Rendering glyph '{}' (U+{:04X}), dark={}, family_override={:?}",
        glyph, glyph as u32, is_dark, family_override
    );

    // Initialize FreeType library
    let library = match ft::Library::init() {
        Ok(lib) => lib,
        Err(e) => {
            warn!("Failed to initialize FreeType library: {:?}", e);
            return None;
        }
    };

    let font_path = get_font_path_for_glyph(glyph, family_override)?;
    let sizes = [128usize, 64, 48, 32, 24, 16];

    let mut icons = Vec::new();
    for &size in &sizes {
        if let Some(icon) = render_for_size(&library, &font_path, glyph, size, is_dark) {
            icons.push(icon);
        }
    }

    if icons.is_empty() {
        warn!("No icons generated for glyph '{}'", glyph);
        None
    } else {
        info!(
            "Successfully generated {} icon sizes for glyph '{}'",
            icons.len(),
            glyph
        );
        Some(icons)
    }
}

fn get_font_path_for_glyph(glyph: char, family_override: Option<&str>) -> Option<PathBuf> {
    debug!(
        "Searching for font to render glyph '{}' (U+{:04X})",
        glyph, glyph as u32
    );

    // Try user-specified font first, but verify it has the glyph
    if let Some(family) = family_override {
        debug!("Trying user-specified font family: '{}'", family);
        if let Some(path) = get_font_path_via_fc_match(family) {
            // Check if this font actually has the glyph
            if font_has_glyph(&path, glyph) {
                info!(
                    "Successfully found configured font '{}' at {:?}",
                    family, path
                );
                return Some(path);
            } else {
                debug!(
                    "Configured font '{}' doesn't have glyph '{}', trying charset fallback",
                    family, glyph
                );
            }
        } else {
            warn!("Configured font '{}' not found, trying charset fallback", family);
        }
    }

    // Fallback 1: Try to find any font that can render this glyph using fc-match
    // with charset matching (works for both emoji and icon fonts)
    debug!("Trying fallback: fc-match with charset for glyph '{}'", glyph);
    if let Some(path) = get_font_path_via_fc_match_charset(glyph) {
        info!("Found font via fc-match charset at {:?}", path);
        return Some(path);
    }

    // Fallback 2: Try system monospace font
    debug!("Trying fallback: system monospace");
    if let Some(path) = get_font_path_via_fc_match("monospace") {
        info!("Using system monospace font at {:?}", path);
        return Some(path);
    }

    warn!(
        "Could not find any font for glyph '{}' (U+{:04X})",
        glyph, glyph as u32
    );
    None
}

/// Check if a font has a specific glyph
fn font_has_glyph(font_path: &PathBuf, glyph: char) -> bool {
    let library = match ft::Library::init() {
        Ok(lib) => lib,
        Err(_) => return false,
    };

    let face = match library.new_face(font_path, 0) {
        Ok(face) => face,
        Err(_) => return false,
    };

    face.get_char_index(glyph as usize).map_or(false, |idx| idx != 0)
}

fn get_font_path_via_fc_match(pattern: &str) -> Option<PathBuf> {
    let output = Command::new("fc-match")
        .arg("--format=%{file}")
        .arg(pattern)
        .output()
        .ok()?;

    if !output.status.success() {
        debug!("fc-match for '{}' returned non-zero status", pattern);
        return None;
    }

    let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path_str.is_empty() {
        debug!("fc-match for '{}' returned empty path", pattern);
        return None;
    }

    Some(PathBuf::from(path_str))
}

/// Use fc-match with charset query to find any font that can render the glyph
/// This is more reliable for emoji than querying by font family name
fn get_font_path_via_fc_match_charset(glyph: char) -> Option<PathBuf> {
    // Build charset query for fontconfig (e.g., ":charset=1f4a4" for 💤)
    let charset_pattern = format!(":charset={:x}", glyph as u32);

    debug!("Using fc-match with pattern: '{}'", charset_pattern);

    let output = Command::new("fc-match")
        .arg("--format=%{file}")
        .arg(&charset_pattern)
        .output()
        .ok()?;

    if !output.status.success() {
        debug!("fc-match for charset {:x} returned non-zero status", glyph as u32);
        return None;
    }

    let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path_str.is_empty() {
        debug!("fc-match for charset {:x} returned empty path", glyph as u32);
        return None;
    }

    debug!("fc-match found font at: {}", path_str);
    Some(PathBuf::from(path_str))
}

fn render_for_size(
    library: &ft::Library,
    font_path: &PathBuf,
    glyph: char,
    size: usize,
    is_dark: bool,
) -> Option<ksni::Icon> {
    if size == 0 {
        return None;
    }

    // Load the font face
    let face = match library.new_face(font_path, 0) {
        Ok(face) => face,
        Err(e) => {
            debug!("Failed to load font face from {:?}: {:?}", font_path, e);
            return None;
        }
    };

    // Try to set character size
    // For bitmap fonts (like color emoji), select a fixed size; for scalable fonts, set arbitrary size
    let pixel_size = (size as f32 * 0.85) as u32;

    // Try setting pixel sizes first (works for both scalable and some bitmap fonts)
    // If that fails, try selecting a fixed size (for strict bitmap-only fonts)
    if let Err(_) = face.set_pixel_sizes(pixel_size, pixel_size) {
        debug!("set_pixel_sizes failed, trying select_size for bitmap font");

        // For bitmap fonts, try to select the first available size
        // (Ideally we'd find the closest match, but the API is limited)
        if face.has_fixed_sizes() {
            if let Err(e) = face.select_size(0) {
                debug!("Failed to select fixed size 0: {:?}", e);
                return None;
            }
            debug!("Selected fixed size 0 for bitmap font");
        } else {
            debug!("Font has no fixed sizes and set_pixel_sizes failed");
            return None;
        }
    }

    // Load and render the character (with color support)
    if let Err(e) = face.load_char(glyph as usize, ft::face::LoadFlag::RENDER | ft::face::LoadFlag::COLOR) {
        debug!("Failed to load char '{}': {:?}", glyph, e);
        return None;
    }

    let glyph_slot = face.glyph();
    let bitmap = glyph_slot.bitmap();

    // Check if we have a valid bitmap
    if bitmap.width() == 0 || bitmap.rows() == 0 {
        debug!("Glyph '{}' has zero dimensions", glyph);
        return None;
    }

    let glyph_width = bitmap.width() as usize;
    let glyph_height = bitmap.rows() as usize;
    let buffer = bitmap.buffer();

    // Create output canvas
    let width = size;
    let height = size;
    let mut data = vec![0u8; width * height * 4];

    // Center the glyph
    let x_offset = ((width as isize - glyph_width as isize) / 2).max(0) as usize;
    let y_offset = ((height as isize - glyph_height as isize) / 2).max(0) as usize;

    let (r, g, b) = if is_dark {
        (240u8, 240u8, 240u8)
    } else {
        (45u8, 45u8, 45u8)
    };

    // Determine pixel format based on pitch
    // For grayscale: pitch == width
    // For BGRA: pitch == width * 4
    let bytes_per_pixel = bitmap.pitch().abs() as usize / glyph_width;

    if bytes_per_pixel == 1 {
        // Grayscale bitmap (standard fonts)
        for y in 0..glyph_height {
            for x in 0..glyph_width {
                let alpha = buffer[y * glyph_width + x];
                if alpha == 0 {
                    continue;
                }

                let dx = x_offset + x;
                let dy = y_offset + y;
                if dx >= width || dy >= height {
                    continue;
                }

                let idx = (dy * width + dx) * 4;
                data[idx] = alpha;
                data[idx + 1] = ((r as u16 * alpha as u16) / 255) as u8;
                data[idx + 2] = ((g as u16 * alpha as u16) / 255) as u8;
                data[idx + 3] = ((b as u16 * alpha as u16) / 255) as u8;
            }
        }
    } else if bytes_per_pixel == 4 {
        // Color emoji (BGRA format)
        for y in 0..glyph_height {
            for x in 0..glyph_width {
                let src_idx = (y * glyph_width + x) * 4;
                let b = buffer[src_idx];
                let g = buffer[src_idx + 1];
                let r = buffer[src_idx + 2];
                let alpha = buffer[src_idx + 3];

                if alpha == 0 {
                    continue;
                }

                let dx = x_offset + x;
                let dy = y_offset + y;
                if dx >= width || dy >= height {
                    continue;
                }

                let idx = (dy * width + dx) * 4;
                data[idx] = alpha;
                data[idx + 1] = r;
                data[idx + 2] = g;
                data[idx + 3] = b;
            }
        }
    } else {
        debug!("Unsupported bytes per pixel: {}", bytes_per_pixel);
        return None;
    }

    debug!("Successfully rendered glyph '{}' at size {}", glyph, size);

    Some(ksni::Icon {
        width: width as i32,
        height: height as i32,
        data,
    })
}
