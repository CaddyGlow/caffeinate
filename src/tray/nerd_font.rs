use fontdb::{Database, Family, Query, Stretch, Style, Weight};
use fontdue::{Font, FontSettings};
use log::{debug, warn};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::{fs, process::Command};

const DEFAULT_FAMILIES: &[&str] = &[
    "Symbols Nerd Font Mono",
    "Symbols Nerd Font",
    "FiraCode Nerd Font Mono",
    "Fira Code Nerd Font",
    "JetBrainsMono Nerd Font Mono",
    "JetBrainsMono Nerd Font",
    "JetBrains Mono Nerd Font",
    "Hack Nerd Font Mono",
    // Fallback to regular fonts for letters/emojis
    "monospace",
    "sans-serif",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
];

static FONT_CACHE: Lazy<Mutex<HashMap<String, Option<Arc<Font>>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

pub fn render_glyph_pixmaps(
    glyph: char,
    is_dark: bool,
    family_override: Option<&str>,
) -> Option<Vec<ksni::Icon>> {
    let font = get_font_for_glyph(glyph, family_override)?;
    let sizes = [128usize, 64, 48, 32, 24, 16];

    let mut icons = Vec::new();
    for &size in &sizes {
        if let Some(icon) = render_for_size(&font, glyph, size, is_dark) {
            icons.push(icon);
        }
    }

    if icons.is_empty() { None } else { Some(icons) }
}

fn get_font_for_glyph(glyph: char, family_override: Option<&str>) -> Option<Arc<Font>> {
    // If a specific family is requested, try that first
    if let Some(family) = family_override {
        if let Some(font) = get_font(Some(family)) {
            // Check if this font can render the glyph
            if can_render_glyph(&font, glyph) {
                return Some(font);
            }
            debug!("Font '{}' cannot render glyph '{}', trying fallbacks", family, glyph);
        }
    }

    // Try default families in order until we find one that can render this glyph
    for family in DEFAULT_FAMILIES {
        if let Some(font) = get_font(Some(family)) {
            if can_render_glyph(&font, glyph) {
                debug!("Using font '{}' for glyph '{}'", family, glyph);
                return Some(font);
            }
        }
    }

    // Last resort: try the default font loading without filtering
    if let Some(font) = get_font(None) {
        if can_render_glyph(&font, glyph) {
            return Some(font);
        }
    }

    warn!("Could not find any font that can render glyph '{}'", glyph);
    None
}

fn can_render_glyph(font: &Font, glyph: char) -> bool {
    // Try to rasterize at a small size to check if the glyph exists
    let (metrics, _) = font.rasterize(glyph, 16.0);
    metrics.width > 0 && metrics.height > 0
}

fn get_font(family_override: Option<&str>) -> Option<Arc<Font>> {
    let key = family_override.unwrap_or("__default__").to_owned();

    if let Some(cached) = FONT_CACHE.lock().unwrap().get(&key).cloned() {
        return cached;
    }

    let font = load_font(family_override).map(Arc::new);
    FONT_CACHE.lock().unwrap().insert(key, font.clone());
    font
}

fn load_font(family_override: Option<&str>) -> Option<Font> {
    let mut db = Database::new();
    db.load_system_fonts();

    let families: Vec<&str> = match family_override {
        Some(name) => vec![name],
        None => DEFAULT_FAMILIES.to_vec(),
    };

    for family in families {
        if let Some(font) = load_font_for_family(&db, family) {
            return Some(font);
        }
    }

    None
}

fn load_font_for_family(db: &Database, family: &str) -> Option<Font> {
    let query = Query {
        families: &[Family::Name(family)],
        weight: Weight::NORMAL,
        stretch: Stretch::Normal,
        style: Style::Normal,
    };

    if let Some(id) = db.query(&query) {
        if let Some(font) = db
            .with_face_data(id, |data, _face| {
                Font::from_bytes(data, FontSettings::default()).ok()
            })
            .flatten()
        {
            debug!("Loaded Nerd Font '{}' via fontdb", family);
            return Some(font);
        }
    }

    load_font_via_fc_match(family)
}

fn load_font_via_fc_match(family: &str) -> Option<Font> {
    let output = Command::new("fc-match")
        .arg("--format=%{file}")
        .arg(family)
        .output()
        .ok()?;

    if !output.status.success() {
        debug!("fc-match for '{}' returned non-zero status", family);
        return None;
    }

    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        debug!("fc-match for '{}' returned empty path", family);
        return None;
    }

    match fs::read(&path) {
        Ok(data) => match Font::from_bytes(data, FontSettings::default()) {
            Ok(font) => {
                debug!("Loaded Nerd Font '{}' from {} (fc-match)", family, path);
                Some(font)
            }
            Err(err) => {
                warn!("Failed to parse font '{}' from {}: {}", family, path, err);
                None
            }
        },
        Err(err) => {
            warn!("Failed to read font '{}' from {}: {}", family, path, err);
            None
        }
    }
}

fn render_for_size(font: &Font, glyph: char, size: usize, is_dark: bool) -> Option<ksni::Icon> {
    if size == 0 {
        return None;
    }

    let scale = size as f32 * 0.85;
    let (metrics, bitmap) = font.rasterize(glyph, scale);

    if metrics.width == 0 || metrics.height == 0 {
        return None;
    }

    let width = size;
    let height = size;
    let mut data = vec![0u8; width * height * 4];

    let glyph_width = metrics.width;
    let glyph_height = metrics.height;

    let x_offset = ((width as isize - glyph_width as isize) / 2).max(0) as usize;
    let y_offset = ((height as isize - glyph_height as isize) / 2).max(0) as usize;

    let (r, g, b) = if is_dark {
        (240u8, 240u8, 240u8)
    } else {
        (45u8, 45u8, 45u8)
    };

    for y in 0..glyph_height {
        for x in 0..glyph_width {
            let alpha = bitmap[y * glyph_width + x];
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

    Some(ksni::Icon {
        width: width as i32,
        height: height as i32,
        data,
    })
}
