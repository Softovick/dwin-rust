//! Page previews: what the panel shows once the runtime wrote the default language.
//!
//! The background comes back out of the image library that goes into the firmware; the
//! text widgets are drawn on top from the project's own font library, advancing like the
//! kernel (each glyph is trimmed to its ink columns). Values, bars and curves are runtime
//! data and keep their frames only, and widgets on the kernel font (`lib: 0`,
//! `encode: 2`) are skipped - that font lives in the panel.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_yaml::Value;

use super::build::build_all;
use super::icl;
use super::project::{cp1251, num_or, Project};

/// Writes `<dir>/page<id>.png` for every page that has a background.
pub fn render(p: &Project, dir: &Path) -> Result<Vec<PathBuf>, String> {
    let files = build_all(p)?;
    let blob = match files.get(&format!("{:02}_background.icl", p.background_icl)) {
        Some(blob) => blob,
        None => return Ok(Vec::new()),
    };
    let images = icl::parse(blob)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let texts = p.languages.get(&p.lang_default);
    let mut written = Vec::new();
    let mut pages: Vec<_> = p.pages.iter().collect();
    pages.sort_by_key(|page| page.id);
    for page in pages {
        let Some(jpeg) = images.get(&page.id) else {
            continue;
        };
        let mut canvas = image::load_from_memory(jpeg)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        if canvas.width() != p.width || canvas.height() != p.height {
            canvas = image::imageops::resize(
                &canvas,
                p.width,
                p.height,
                image::imageops::FilterType::Nearest,
            );
        }
        for widget in &page.display {
            draw_text(&mut canvas, p, widget, texts)?;
        }
        let path = dir.join(format!("page{}.png", page.id));
        canvas.save(&path).map_err(|e| e.to_string())?;
        written.push(path);
    }
    Ok(written)
}

/// One text widget: its string, font library, cell and colour.
fn draw_text(
    canvas: &mut image::RgbaImage,
    p: &Project,
    widget: &serde_yaml::Mapping,
    texts: Option<&BTreeMap<String, String>>,
) -> Result<(), String> {
    if widget.get("type").and_then(Value::as_str) != Some("text") {
        return Ok(());
    }
    let text = widget_text(p, widget, texts);
    if text.is_empty() {
        return Ok(());
    }
    let node = Value::Mapping(widget.clone());
    let lib_id = num_or(&node, "lib", 0) as u16;
    if lib_id == 0 || num_or(&node, "encode", 0) == 2 {
        return Ok(()); // kernel font
    }
    if !p.font_specs.iter().any(|spec| spec.id == lib_id) {
        return Ok(());
    }
    let fonts = super::build::build_fonts(p)?;
    let Some(lib) = fonts.get(&format!("{:02}_font.bin", lib_id)).cloned() else {
        return Ok(());
    };
    let width = num_or(&node, "size", 16) as u16;
    let height = num_or(&node, "size_y", i64::from(width)) as u16;
    let x = num_or(&node, "x", 0);
    let y = num_or(&node, "y", 0);
    let colour = widget_colour(widget);
    blit(canvas, &lib, &cp1251(&text), x, y, width, height, colour);
    Ok(())
}

fn widget_text(
    p: &Project,
    widget: &serde_yaml::Mapping,
    texts: Option<&BTreeMap<String, String>>,
) -> String {
    if let Some(key) = widget.get("lang").and_then(Value::as_str) {
        return texts.and_then(|t| t.get(key)).cloned().unwrap_or_default();
    }
    if let Some(vp) = widget.get("vp").and_then(Value::as_u64) {
        if let Some(Value::String(s)) = p.variables.get(&(vp as u16)) {
            return s.clone();
        }
    }
    String::new()
}

/// `color: "#rrggbb"` or an RGB565 word, as the compiler accepts it.
fn widget_colour(widget: &serde_yaml::Mapping) -> image::Rgba<u8> {
    let word = match widget.get("color") {
        Some(Value::String(s)) => {
            let s = s.trim_start_matches('#');
            if s.len() == 6 {
                let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
                let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
                let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
                return image::Rgba([r, g, b, 255]);
            }
            0xFFFF
        }
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0xFFFF) as u16,
        _ => 0xFFFF,
    };
    let r = ((word >> 11) & 0x1F) as u8;
    let g = ((word >> 5) & 0x3F) as u8;
    let b = (word & 0x1F) as u8;
    image::Rgba([r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2, 255])
}

/// Paints `data` at x,y from an 8-bit library, mimicking the kernel's advance.
fn blit(
    canvas: &mut image::RgbaImage,
    lib: &[u8],
    data: &[u8],
    x: i64,
    y: i64,
    w: u16,
    h: u16,
    colour: image::Rgba<u8>,
) {
    let row_bytes = (w as usize).div_ceil(8);
    let cell = row_bytes * h as usize;
    let mut at = x;
    for code in data {
        if *code == 0x20 {
            at += 5;
            continue;
        }
        let glyph = match lib.get(*code as usize * cell..(*code as usize + 1) * cell) {
            Some(glyph) => glyph,
            None => {
                at += 1;
                continue;
            }
        };
        let (mut lo, mut hi) = (w, 0u16);
        for yy in 0..h as usize {
            for xx in 0..w as usize {
                let on = glyph
                    .get(yy * row_bytes + xx / 8)
                    .is_some_and(|b| b >> (7 - xx % 8) & 1 == 1);
                if on {
                    lo = lo.min(xx as u16);
                    hi = hi.max(xx as u16);
                }
            }
        }
        if lo > hi {
            at += 1;
            continue;
        }
        for yy in 0..h as usize {
            for xx in lo..=hi {
                let on = glyph
                    .get(yy * row_bytes + xx as usize / 8)
                    .is_some_and(|b| b >> (7 - xx as usize % 8) & 1 == 1);
                if on {
                    let px = at + i64::from(xx - lo);
                    let py = y + yy as i64;
                    if px >= 0
                        && py >= 0
                        && (px as u32) < canvas.width()
                        && (py as u32) < canvas.height()
                    {
                        canvas.put_pixel(px as u32, py as u32, colour);
                    }
                }
            }
        }
        at += i64::from(hi - lo + 2);
    }
}
