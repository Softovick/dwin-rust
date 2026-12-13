//! Font libraries: 8-bit 1-bit-per-pixel matrix fonts with CP1251 (Russian) coverage.
//!
//! DGUS font libraries are flat arrays of glyph bitmaps indexed by the character code.
//! A custom 8-bit library holds 256 fixed-size glyphs (code N -> glyph N); a GB2312
//! library is sparse and indexed by `(lead - 0xA1) * 94 + (trail - 0xA1)`.
//!
//! Glyph = `ceil(w / 8)` rows of bytes, row-major, MSB = leftmost pixel, 1 = ink. All
//! glyphs share one baseline, derived from the font's ascent/descent, so descenders line
//! up and `б`, `д`, `й` do not sit at different heights.

use crate::adv::project::cp1251_char;
use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};

pub use super::gb2312::gb2312_index;

/// Glyph cell bytes for a `w` x `h` cell.
pub fn glyph_bytes(w: u16, h: u16) -> usize {
    ((w as usize).div_ceil(8)) * h as usize
}

/// Characters of the demo/notice charset that live in GB2312 row 0xA7.
pub const CYRILLIC: &str = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ\
                            абвгдеёжзийклмнопрстуфхцчшщъыьэюя";
/// Punctuation covered by the default GB2312 build.
pub const EXTRA: &str = "№·«»—–…";

/// Rasterises CP1251 codes 0x20..0xFF into a flat 256-glyph library.
pub fn build_cp1251_font(ttf: &[u8], w: u16, h: u16) -> Result<Vec<u8>, String> {
    build_cp1251_font_with(ttf, w, h, 0x20, 0xFF, 1)
}

/// Rasterises CP1251 codes `first..=last`; codes below 0x20 stay blank.
pub fn build_cp1251_font_with(
    ttf: &[u8],
    w: u16,
    h: u16,
    first: u8,
    last: u8,
    threshold: u8,
) -> Result<Vec<u8>, String> {
    if w < 8 || h < 8 {
        return Err("font cell must be at least 8x8".into());
    }
    let font = FontRef::try_from_slice(ttf).map_err(|e| format!("font: {e:?}"))?;
    let scale = PxScale::from(h as f32);
    let scaled = font.as_scaled(scale);
    let ascent = scaled.ascent();
    let descent = scaled.descent();
    let baseline = ((h as f32 + ascent + descent) / 2.0).floor() as i32;
    let cell = glyph_bytes(w, h);
    let mut lib = vec![0u8; cell * 256];
    for code in first..=last {
        let Some(ch) = cp1251_char(code) else {
            continue;
        };
        if ch.is_whitespace() {
            continue;
        }
        let glyph = cell_bitmap(&font, scale, baseline, ch, w, h, threshold)?;
        lib[code as usize * cell..(code as usize + 1) * cell].copy_from_slice(&glyph);
    }
    Ok(lib)
}

/// Rasterises two-byte GB2312 glyphs (Cyrillic lives in row 0xA7) into a sparse library.
/// Single-byte characters are omitted: in GB2312 mode the display takes them from the
/// built-in 0# font, like the vendor tooling.
pub fn build_gb2312_font(ttf: &[u8], w: u16, h: u16) -> Result<Vec<u8>, String> {
    build_gb2312_font_with(ttf, w, h, CYRILLIC, EXTRA, 1)
}

/// Rasterises `chars + extra` into a sparse GB2312 library.
pub fn build_gb2312_font_with(
    ttf: &[u8],
    w: u16,
    h: u16,
    chars: &str,
    extra: &str,
    threshold: u8,
) -> Result<Vec<u8>, String> {
    if w < 8 || h < 8 {
        return Err("font cell must be at least 8x8".into());
    }
    let font = FontRef::try_from_slice(ttf).map_err(|e| format!("font: {e:?}"))?;
    let scale = PxScale::from(h as f32);
    let scaled = font.as_scaled(scale);
    let ascent = scaled.ascent();
    let descent = scaled.descent();
    let baseline = ((h as f32 + ascent + descent) / 2.0).floor() as i32;
    let cell = glyph_bytes(w, h);
    let mut entries: Vec<(usize, Vec<u8>)> = Vec::new();
    for ch in chars.chars().chain(extra.chars()) {
        let idx = gb2312_index(ch);
        if idx < 0 || ch.is_whitespace() {
            continue;
        }
        let glyph = cell_bitmap(&font, scale, baseline, ch, w, h, threshold)?;
        entries.push((idx as usize, glyph));
    }
    if entries.is_empty() {
        return Err("no glyphs rasterised".into());
    }
    let count = entries.iter().map(|(i, _)| *i).max().unwrap_or(0) + 1;
    let mut lib = vec![0u8; cell * count];
    for (idx, glyph) in entries {
        lib[idx * cell..(idx + 1) * cell].copy_from_slice(&glyph);
    }
    Ok(lib)
}

/// Rasterises one glyph into a packed `w x h` cell.
fn cell_bitmap(
    font: &FontRef<'_>,
    scale: PxScale,
    baseline: i32,
    ch: char,
    w: u16,
    h: u16,
    threshold: u8,
) -> Result<Vec<u8>, String> {
    let gid = font.glyph_id(ch);
    let advance = font.as_scaled(scale).h_advance(gid);
    // A glyph wider than the cell is squeezed horizontally, never clipped: the panel reads
    // a fixed cell, and cropping such a glyph loses whole strokes.
    if advance as i32 + 2 <= w as i32 {
        let dx = ((w as f32 - advance) / 2.0).round() as i32;
        let img = draw(font, gid, scale, dx, baseline, w, h);
        Ok(pack_bitmap(&img, w, h, threshold.max(1)))
    } else {
        let wide_w = (advance as i32 + 2).max(1) as u32;
        let wide = draw(font, gid, scale, 0, baseline, wide_w as u16, h);
        let gray = image::GrayImage::from_raw(wide_w, h as u32, wide)
            .ok_or_else(|| "font raster buffer".to_string())?;
        // Bilinear downsample spreads ink over grey pixels; quantise at the midpoint so a
        // squeezed glyph keeps its weight instead of turning into a blob.
        let small = image::imageops::resize(
            &gray,
            w as u32,
            h as u32,
            image::imageops::FilterType::Triangle,
        );
        Ok(pack_bitmap(small.as_raw(), w, h, 128))
    }
}

/// Draws one glyph into a coverage image; `threshold = 0` keeps the raw coverage.
fn draw(
    font: &FontRef<'_>,
    gid: ab_glyph::GlyphId,
    scale: PxScale,
    dx: i32,
    baseline: i32,
    w: u16,
    h: u16,
) -> Vec<u8> {
    let mut img = vec![0u8; w as usize * h as usize];
    let glyph = gid.with_scale_and_position(scale, point(dx as f32, baseline as f32));
    if let Some(outline) = font.outline_glyph(glyph) {
        let bounds = outline.px_bounds();
        outline.draw(|x, y, coverage| {
            let px = bounds.min.x as i32 + x as i32;
            let py = bounds.min.y as i32 + y as i32;
            if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                let value = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
                let at = py as usize * w as usize + px as usize;
                img[at] = img[at].max(value);
            }
        });
    }
    img
}

/// Packs a coverage image into 1-bit rows, MSB leftmost.
fn pack_bitmap(img: &[u8], w: u16, h: u16, threshold: u8) -> Vec<u8> {
    let row_bytes = (w as usize).div_ceil(8);
    let mut out = vec![0u8; row_bytes * h as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            if img[y * w as usize + x] >= threshold.max(1) {
                out[y * row_bytes + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    out
}
