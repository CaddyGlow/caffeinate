use fontdb::{Database, Family, Query, Stretch, Style, Weight};
use fontdue::{Font, FontSettings};
use log::{debug, error, info, warn};
use std::sync::Arc;
use std::{env, fs, io::Write, path::PathBuf, process::Command};

pub fn render_glyph_pixmaps(
    glyph: char,
    is_dark: bool,
    family_override: Option<&str>,
) -> Option<Vec<ksni::Icon>> {
    info!(
        "Rendering glyph '{}' (U+{:04X}), dark={}, family_override={:?}",
        glyph, glyph as u32, is_dark, family_override
    );

    let font = get_font_for_glyph(glyph, family_override)?;
    let sizes = [128usize, 64, 48, 32, 24, 16];

    let mut icons = Vec::new();
    for &size in &sizes {
        if let Some(icon) = render_for_size(&font, glyph, size, is_dark) {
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

fn get_font_for_glyph(glyph: char, family_override: Option<&str>) -> Option<Arc<Font>> {
    debug!(
        "Searching for font to render glyph '{}' (U+{:04X})",
        glyph, glyph as u32
    );

    let mut db = Database::new();
    db.load_system_fonts();

    if let Some(family) = family_override {
        debug!("Trying user-specified font family: '{}'", family);
        match load_font_by_name(&db, family, glyph) {
            Some(font) => {
                info!(
                    "Successfully using configured font '{}' for glyph '{}'",
                    family, glyph
                );
                return Some(Arc::new(font));
            }
            None => {
                error!(
                    "Configured font '{}' cannot render glyph '{}' (U+{:04X})",
                    family, glyph, glyph as u32
                );
                return None;
            }
        }
    }

    match load_default_monospace_font(&db, glyph) {
        Some(font) => {
            info!("Using system monospace font for glyph '{}'", glyph);
            Some(Arc::new(font))
        }
        None => {
            warn!(
                "Could not find any font that can render glyph '{}' (U+{:04X})",
                glyph, glyph as u32
            );
            None
        }
    }
}

fn load_font_by_name(db: &Database, family: &str, glyph: char) -> Option<Font> {
    let families = [Family::Name(family)];
    load_font_for_query(db, &families, glyph, family)
}

fn load_default_monospace_font(db: &Database, glyph: char) -> Option<Font> {
    let families = [Family::Monospace];
    if let Some(font) = load_font_for_query(db, &families, glyph, "system monospace") {
        return Some(font);
    }

    load_font_via_fc_match_for_glyph(Some("monospace"), glyph)
}

fn load_font_for_query(
    db: &Database,
    families: &[Family<'_>],
    glyph: char,
    label: &str,
) -> Option<Font> {
    let query = Query {
        families,
        weight: Weight::NORMAL,
        stretch: Stretch::Normal,
        style: Style::Normal,
    };

    let id = db.query(&query)?;
    let font = db
        .with_face_data(id, |data, _face| {
            Font::from_bytes(data, FontSettings::default()).ok()
        })
        .flatten()?;

    if !font.has_glyph(glyph) {
        debug!("Font '{}' does not provide glyph '{}'", label, glyph);
        return None;
    }

    if is_tofu_glyph(&font, glyph) {
        debug!(
            "Font '{}' renders glyph '{}' as tofu (missing glyph)",
            label, glyph
        );
        return None;
    }

    debug!("Successfully loaded font '{}' for glyph '{}'", label, glyph);
    Some(font)
}

fn load_font_via_fc_match_for_glyph(pattern: Option<&str>, glyph: char) -> Option<Font> {
    let mut command = Command::new("fc-match");
    command.arg("--format=%{file}");
    if let Some(pattern) = pattern {
        command.arg(pattern);
    }

    let output = command.output().ok()?;

    if !output.status.success() {
        let desc = pattern.unwrap_or("<default>");
        debug!("fc-match for '{}' returned non-zero status", desc);
        return None;
    }

    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        let desc = pattern.unwrap_or("<default>");
        debug!("fc-match for '{}' returned empty path", desc);
        return None;
    }

    // Load the font with fontdue and check if it renders properly
    match fs::read(&path) {
        Ok(data) => match Font::from_bytes(data, FontSettings::default()) {
            Ok(font) => {
                if !font.has_glyph(glyph) {
                    debug!(
                        "Font '{}' from {} does not provide glyph '{}'",
                        pattern.unwrap_or("<default>"),
                        path,
                        glyph
                    );
                    None
                } else if !is_tofu_glyph(&font, glyph) {
                    debug!(
                        "Successfully loaded font '{}' from {} (fc-match)",
                        pattern.unwrap_or("<default>"),
                        path
                    );
                    Some(font)
                } else {
                    debug!(
                        "Font '{}' from {} renders glyph '{}' as tofu",
                        pattern.unwrap_or("<default>"),
                        path,
                        glyph
                    );
                    None
                }
            }
            Err(err) => {
                warn!(
                    "Failed to parse font '{}' from {}: {}",
                    pattern.unwrap_or("<default>"),
                    path,
                    err
                );
                None
            }
        },
        Err(err) => {
            warn!(
                "Failed to read font '{}' from {}: {}",
                pattern.unwrap_or("<default>"),
                path,
                err
            );
            None
        }
    }
}

/// Detect if a glyph is rendered as tofu (missing glyph placeholder)
/// Tofu is typically a rectangular box outline
fn is_tofu_glyph(font: &Font, glyph: char) -> bool {
    let (metrics, bitmap) = font.rasterize(glyph, 32.0);

    // If dimensions are zero, definitely not available
    if metrics.width == 0 || metrics.height == 0 {
        debug!("Glyph '{}' has zero dimensions", glyph);
        return true;
    }

    // If no pixels are set, it's missing
    let total_pixels: u32 = bitmap.iter().map(|&p| p as u32).sum();
    if total_pixels == 0 {
        debug!("Glyph '{}' has no pixels", glyph);
        return true;
    }

    // Detect rectangular box pattern (tofu)
    // A tofu glyph typically has pixels only on the edges
    let w = metrics.width;
    let h = metrics.height;

    // Count pixels on edges vs interior
    let mut edge_pixels = 0u32;
    let mut interior_pixels = 0u32;

    for y in 0..h {
        for x in 0..w {
            let pixel = bitmap[y * w + x];
            if pixel > 0 {
                // Check if this pixel is on the edge
                if x == 0 || x == w - 1 || y == 0 || y == h - 1 {
                    edge_pixels += pixel as u32;
                } else {
                    interior_pixels += pixel as u32;
                }
            }
        }
    }

    // If almost all pixels are on edges, it's likely tofu
    // Typical glyphs have significant interior detail
    let is_tofu = interior_pixels < edge_pixels / 10;

    debug!(
        "Glyph '{}' analysis: {}x{}, edge_pixels={}, interior_pixels={}, is_tofu={}",
        glyph, w, h, edge_pixels, interior_pixels, is_tofu
    );

    is_tofu
}

fn render_for_size(font: &Font, glyph: char, size: usize, is_dark: bool) -> Option<ksni::Icon> {
    if size == 0 {
        return None;
    }

    let scale = size as f32 * 0.85;
    let (metrics, bitmap) = font.rasterize(glyph, scale);

    if metrics.width == 0 || metrics.height == 0 {
        debug!(
            "Skipping size {} for glyph '{}': zero dimensions",
            size, glyph
        );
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

    // Export to SVG if requested via environment variable
    if env::var("CAFFEINE_NERD_SVG").is_ok() {
        if let Err(e) = export_svg(
            glyph,
            &bitmap,
            glyph_width,
            glyph_height,
            size,
            is_dark,
            r,
            g,
            b,
        ) {
            warn!("Failed to export SVG for glyph '{}': {}", glyph, e);
        }
    }

    debug!("Successfully rendered glyph '{}' at size {}", glyph, size);

    Some(ksni::Icon {
        width: width as i32,
        height: height as i32,
        data,
    })
}

fn export_svg(
    glyph: char,
    bitmap: &[u8],
    glyph_width: usize,
    glyph_height: usize,
    canvas_size: usize,
    is_dark: bool,
    r: u8,
    g: u8,
    b: u8,
) -> std::io::Result<()> {
    let output_dir = env::var("CAFFEINE_NERD_SVG")
        .ok()
        .and_then(|s| {
            if s.is_empty() {
                None
            } else {
                Some(PathBuf::from(s))
            }
        })
        .unwrap_or_else(|| PathBuf::from("/tmp"));

    fs::create_dir_all(&output_dir)?;

    let filename = output_dir.join(format!(
        "caffeinate_glyph_{}_{}_{}x{}.svg",
        glyph.escape_unicode(),
        if is_dark { "dark" } else { "light" },
        canvas_size,
        canvas_size
    ));

    let mut svg = fs::File::create(&filename)?;

    writeln!(
        svg,
        r#"<svg width="{}" height="{}" xmlns="http://www.w3.org/2000/svg">"#,
        canvas_size, canvas_size
    )?;

    writeln!(
        svg,
        r#"  <rect width="100%" height="100%" fill="{}"/>"#,
        if is_dark { "#1e1e1e" } else { "#ffffff" }
    )?;

    let x_offset = ((canvas_size as isize - glyph_width as isize) / 2).max(0) as usize;
    let y_offset = ((canvas_size as isize - glyph_height as isize) / 2).max(0) as usize;

    for y in 0..glyph_height {
        for x in 0..glyph_width {
            let alpha = bitmap[y * glyph_width + x];
            if alpha == 0 {
                continue;
            }

            let dx = x_offset + x;
            let dy = y_offset + y;

            let opacity = alpha as f32 / 255.0;
            writeln!(
                svg,
                r#"  <rect x="{}" y="{}" width="1" height="1" fill="rgb({},{},{})" opacity="{}"/>"#,
                dx, dy, r, g, b, opacity
            )?;
        }
    }

    writeln!(svg, "</svg>")?;

    info!(
        "Exported SVG for glyph '{}' ({}x{}) to: {}",
        glyph,
        canvas_size,
        canvas_size,
        filename.display()
    );

    Ok(())
}
