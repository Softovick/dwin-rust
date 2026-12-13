//! Assembles the download files from a project.

use crate::adv::cfg::Cfg;
use crate::adv::display as dsp;
use crate::adv::project::{self, Project};
use crate::adv::touch;
use crate::adv::{fonts, icl, image, record};
use crate::Display;
use crate::Transport;
use serde_yaml::{Mapping, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Slot numbers of the special files.
pub const FILE_TOUCH: u16 = 13;
pub const FILE_DISPLAY: u16 = 14;
pub const FILE_INIT: u16 = 22;
/// 128 KiB of VP RAM as words plus the 4 trailing bytes vendor files carry.
pub const INIT_SIZE: usize = 0x20000 + 4;

/// The generated download files.
pub type ProjectFiles = BTreeMap<String, Vec<u8>>;

/// Renders 13.bin.
pub fn build_13(p: &Project) -> Result<Vec<u8>, String> {
    let mut pages: Vec<&project::Page> = p.pages.iter().collect();
    pages.sort_by_key(|pg| pg.id);
    let mut recs: Vec<Vec<u8>> = Vec::new();
    for page in pages {
        for w in &page.touch {
            recs.push(touch_record(page, w)?);
        }
    }
    Ok(touch::build_13(&recs))
}

fn touch_record(page: &project::Page, w: &Mapping) -> Result<Vec<u8>, String> {
    let kind = project::field_str(w, "type", "");
    let area = project::field_area(w, "area")?;
    let vp = project::field_num(w, "vp", 0) as u16;
    let next = match w.get(Value::String("page".into())) {
        Some(Value::Null) | None => None,
        Some(v) => Some(project::num(v)? as u16),
    };
    let up = project::field_bool(w, "auto_upload", true);
    let pic = page.id;
    let out = match kind.as_str() {
        "key" => touch::key(pic, &area, project::field_num(w, "key", 0x30) as u16, next),
        "return_key" => touch::return_key(
            pic,
            &area,
            vp,
            project::field_num(w, "key", 0x30) as u16,
            project::field_num(w, "vp_mode", 0) as u8,
            project::field_num(w, "hold", 0) as u8,
            up,
            next,
        ),
        "text_input" => touch::TextInput {
            pic_id: pic,
            area,
            vp,
            max_words: project::field_num(w, "words", 16) as u8,
            scan_mode: project::field_num(w, "scan_mode", 0) as u8,
            lib: project::field_num(w, "lib", 0) as u8,
            font: project::field_num(w, "size", 16) as u8,
            font_ver: project::field_num(w, "size_y", 0) as u8,
            color: project::field_color(w, "color", 0xFFFF),
            cursor_color: project::field_num(w, "cursor_color", 1) as u8,
            return_len: project::field_bool(w, "report_length", true),
            kb_page: project::field_num(w, "kb_page", pic as i64) as u16,
            kb_area: project::field_area_or(w, "kb_area", [0, 0, 0xFFFF, 0xFFFF]),
            hidden: project::field_bool(w, "hidden", false),
            layer: project::field_num(w, "layer", 0) as u8,
            auto_upload: up,
            pic_next: next,
        }
        .record(),
        "keyboard" => touch::keyboard_records(pic, &area).concat(),
        "input" => {
            let limit = project::field_limit(w);
            let mut i = touch::Input {
                pic_id: pic,
                area,
                vp,
                var_type: project::field_num(w, "var_type", 0) as u8,
                n_int: project::field_num(w, "digits", 5) as u8,
                n_dot: project::field_num(w, "decimals", 0) as u8,
                cursor: (
                    project::field_num(w, "cursor_x", project::field_num(w, "x", 0)) as u16,
                    project::field_num(w, "cursor_y", project::field_num(w, "y", 0)) as u16,
                ),
                color: project::field_color(w, "color", 0xFFFF),
                lib: project::field_num(w, "lib", 0) as u8,
                font: project::field_num(w, "size", 32) as u8,
                cursor_color: project::field_num(w, "cursor_color", 0xFFFF) as u8,
                hide: project::field_bool(w, "hidden", false),
                kb_page: project::field_num(w, "kb_page", pic as i64) as u16,
                kb_area: project::field_area_or(w, "kb_area", [0, 0, 0xFFFF, 0xFFFF]),
                kb_xy: (
                    project::field_num(w, "kb_x", 0) as u16,
                    project::field_num(w, "kb_y", 0) as u16,
                ),
                limit: limit.is_some(),
                auto_upload: up,
                pic_next: next,
                ..Default::default()
            };
            if let Some((lo, hi)) = limit {
                i.v_min = lo;
                i.v_max = hi;
            }
            i.record()
        }
        "inc" => touch::incremental(
            pic,
            &area,
            vp,
            project::field_num(w, "step", 1) as u16,
            project::field_num(w, "min", 0) as u16,
            project::field_num(w, "max", 0xFFFF) as u16,
            project::field_bool(w, "decrease", false),
            project::field_bool(w, "wrap", false),
            project::field_bool(w, "once", true),
            project::field_num(w, "vp_mode", 0) as u8,
            project::field_num(w, "key_delay", 0) as u8,
            up,
            next,
        ),
        "bit" => {
            let mode = match project::field_str(w, "mode", "toggle").as_str() {
                "clear" => 0,
                "set" => 1,
                "momentary" => 3,
                _ => 2,
            };
            touch::bit(
                pic,
                &area,
                vp,
                project::field_num(w, "bit", 0) as u8,
                mode,
                up,
                next,
            )
        }
        "slide" => touch::page_slide(
            pic,
            &area,
            project::field_num(w, "prev", pic as i64) as u16,
            project::field_num(w, "next", pic as i64) as u16,
            project::field_bool(w, "vertical", false),
            project::field_num(w, "speed", 0) as u8,
            project::field_num(w, "distance", 0) as u16,
        ),
        _ => return record::pack_touch(w),
    };
    Ok(out)
}

/// Assigns one VP block per translation key, in sorted key order.
pub fn language_vps(p: &Project) -> BTreeMap<String, u16> {
    let keys: BTreeSet<&String> = p.languages.values().flat_map(|t| t.keys()).collect();
    keys.into_iter()
        .enumerate()
        .map(|(i, k)| (k.clone(), p.lang_vp_base + i as u16 * p.lang_vp_words))
        .collect()
}

/// Renders 14.bin.
pub fn build_14(p: &Project) -> Result<Vec<u8>, String> {
    let mut pages: BTreeMap<usize, Vec<Vec<u8>>> = BTreeMap::new();
    let lang_vps = language_vps(p);
    for page in &p.pages {
        let mut recs = Vec::new();
        for w in &page.display {
            match w.get(Value::String("lang".into())) {
                Some(_) => {
                    let name = project::field_str(w, "lang", "");
                    let Some(addr) = lang_vps.get(&name) else {
                        return Err(format!(
                            "page {}: lang {:?} is not in languages.table",
                            page.id, name
                        ));
                    };
                    let mut resolved = w.clone();
                    let vp_key = Value::String("vp".into());
                    resolved.insert(vp_key.clone(), Value::Number((*addr as u64).into()));
                    let type_key = Value::String("type".into());
                    if !resolved.contains_key(type_key.clone()) {
                        resolved.insert(type_key, Value::String("text".into()));
                    }
                    recs.push(display_record(&resolved)?);
                }
                None => recs.push(display_record(w)?),
            }
        }
        if !recs.is_empty() {
            pages.insert(page.id as usize, recs);
        }
    }
    if p.splash_page.is_some() {
        pages.insert(0, splash_records(p)?);
    }
    if let Some(n) = p.notice_page {
        pages.insert(n as usize, notice_records(p)?);
    }
    if pages.is_empty() {
        pages.insert(0, Vec::new());
    }
    dsp::build_14(&pages)
}

/// A 14.bin containing only the update notice page.
///
/// Kept as a diagnostic helper; the normal upload no longer writes it first, because a
/// notice-only image followed by the full slot 14 hangs the T5L1 flash controller.
pub fn build_notice_14(p: &Project) -> Result<Option<Vec<u8>>, String> {
    let Some(page) = p.notice_page else {
        return Ok(None);
    };
    let mut pages = BTreeMap::new();
    pages.insert(page as usize, notice_records(p)?);
    dsp::build_14(&pages).map(Some)
}

/// Basic-graphics command list that fills the whole screen.
///
/// A graphics widget repaints when its VP changes, not when the page is shown again, so
/// the uploader rewrites this list after switching to the notice page.
pub fn notice_clear_words(p: &Project) -> [u16; 8] {
    [
        0x0004,
        1,
        0,
        0,
        (p.width - 1) as u16,
        (p.height - 1) as u16,
        p.theme.bg,
        0xFF00,
    ]
}

/// Default title of the generated notice page (`project.notice_text` overrides it).
pub const NOTICE_TEXT: &str = "UPDATING - DO NOT POWER OFF";

/// Basic-graphics command list that fills page 0 with the splash background colour.
pub fn splash_clear_words(p: &Project) -> [u16; 8] {
    [
        0x0004,
        1,
        0,
        0,
        (p.width - 1) as u16,
        (p.height - 1) as u16,
        p.splash_bg,
        0xFF00,
    ]
}

/// The optional boot page: solid background plus up to six lines, no image needed.
fn splash_records(p: &Project) -> Result<Vec<Vec<u8>>, String> {
    let (w, h) = (p.width, p.height);
    let mut recs = vec![dsp::graphics(
        p.splash_clear_vp,
        [0, 0, (w - 1) as u16, (h - 1) as u16],
        false,
    )?];
    for (i, line) in p.splash_lines.iter().enumerate() {
        let y = p.splash_y + i as u16 * p.splash_line_gap;
        let data = project::cp1251(line);
        let x = p.splash_x;
        recs.push(dsp::text(
            p.splash_line_vp(i),
            x,
            y,
            p.splash_color,
            [x, y, w as u16, y + p.splash_line_gap],
            data.len() as u16,
            p.splash_size.0 as u8,
            p.splash_size.1 as u8,
            p.splash_font,
            if p.splash_font == 0 { 2 } else { 0 },
            0,
            0,
            true,
            0,
        )?);
    }
    Ok(recs)
}

/// The "updating, do not touch" screen: text and a bar only (font 0# lives in the kernel),
/// so it keeps rendering while the image library is rewritten.
fn notice_records(p: &Project) -> Result<Vec<Vec<u8>>, String> {
    let (w, h) = (p.width, p.height);
    let mid = h as i64 / 2;
    // A page without a background image does not clear the framebuffer, so a filled
    // rectangle from the graphics widget clears it - and unlike an image it survives
    // while 32.icl is being rewritten.
    let clear = dsp::graphics(
        p.notice_clear_vp,
        [0, 0, (w - 1) as u16, (h - 1) as u16],
        false,
    )?;
    let cyr = p.notice_font != 0;
    let (fw, fh) = p.notice_size;
    // A stand-in project in tests has no readable library; its titles then start at x = 0.
    let lib = p
        .font_specs
        .iter()
        .find(|f| f.id == u16::from(p.notice_font))
        .and_then(|f| f.file.as_ref())
        .and_then(|path| std::fs::read(path).ok())
        .or_else(|| {
            // A TTF-only font has no prebuilt file; rasterise it for the ink widths.
            build_fonts(p).ok().and_then(|fonts| {
                fonts
                    .get(&format!("{:02}_font.bin", p.notice_font))
                    .cloned()
            })
        });
    let step = fh as i64 + 6;
    let top = (mid - 84).max(2);
    let mut titles = Vec::new();
    for (i, line) in p.notice_lines.iter().enumerate() {
        let y = (top + i as i64 * step) as u16;
        let data = project::cp1251(line);
        // h_align centre does not centre reliably on this firmware and the kernel trims blank
        // columns, so the offset comes from the real ink widths of our library.
        let x = match &lib {
            Some(lib) => {
                let width = text_width(lib, &data, fw, fh, p.notice_dis) as i64;
                ((w as i64 - width).max(0) / 2) as u16
            }
            None => 0,
        };
        // spacing sets the fixed-pitch bit: with automatic spacing the kernel trims each glyph's
        // blank columns, which renders "UPDATING" as "UPDATI NG" (seen on hardware). A generated
        // CP1251 library rides in Font1_ID with encode mode 0; mode 2 reads the kernel font.
        titles.push(dsp::text(
            p.notice_line_vp(i),
            x,
            y,
            p.theme.ink,
            [x, y, w as u16, (top + (i as i64 + 1) * step) as u16],
            data.len() as u16,
            fw as u8,
            fh as u8,
            p.notice_font,
            if cyr { 0 } else { 2 },
            0,
            0,
            true,
            p.notice_dis,
        )?);
    }
    // the percentage and the bar sit below the last title line, whatever its count is
    let pct_y = (top + titles.len() as i64 * step + 4).max(mid - 20) as u16;
    // The bar fills its box opaquely, so anything inside it disappears (seen on hardware as
    // "indicator shown, number missing"), hence the 48 px gap. The kernel font at size 24
    // advances a full glyph per character. The unit is a separate text widget: the data
    // widget clips the last column of its own unit (a half "%").
    let pct_x = ((w as i64 - 4 * 24) / 2).max(0) as u16;
    let unit_x = pct_x + 3 * 24 + 6;
    let bar = dsp::bar(
        p.notice_progress_vp,
        [
            (w / 2).saturating_sub(60) as u16,
            (u32::from(pct_y) + 48).min(h - 1) as u16,
            (w / 2 + 60).min(w) as u16,
            (u32::from(pct_y) + 72).min(h - 1) as u16,
        ],
        p.theme.accent,
        p.theme.track,
        p.theme.ink,
        0,
        100,
        0,
        false,
        0,
    )?;
    let pct = dsp::data(
        p.notice_progress_vp,
        pct_x,
        pct_y,
        p.theme.ink,
        24,
        3,
        0,
        0,
        1,
        false,
        "",
        0,
    )?;
    // wide box so the glyph is not clipped at its cell edge
    let unit = dsp::text(
        p.notice_unit_vp,
        unit_x,
        pct_y,
        p.theme.ink,
        [
            unit_x,
            pct_y,
            (u32::from(unit_x) + 40).min(w) as u16,
            pct_y + 30,
        ],
        1,
        48,
        24,
        0,
        2,
        0,
        0,
        false,
        0,
    )?;
    let mut recs = vec![clear];
    recs.extend(titles);
    recs.push(bar);
    recs.push(pct);
    recs.push(unit);
    Ok(recs)
}

/// Pixel width of `data` as the kernel draws it.
///
/// The kernel trims each glyph's blank columns even with the fixed-pitch bit set (measured on
/// hardware), so a cell of `w` pixels does not mean an advance of `w`; the width has to come
/// from the glyph ink itself. A space advances about 5 px at a 16 px cell.
pub fn text_width(lib: &[u8], data: &[u8], w: u16, h: u16, text_dis: u8) -> u32 {
    let row_bytes = (w as usize).div_ceil(8);
    let cell = row_bytes * h as usize;
    let mut total = 0u32;
    for (i, code) in data.iter().enumerate() {
        if *code == 0x20 {
            total += 5;
        } else {
            let glyph = lib.get(*code as usize * cell..).unwrap_or(&[]);
            let (mut lo, mut hi) = (w, 0u16);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let on = glyph
                        .get(y * row_bytes + x / 8)
                        .is_some_and(|b| b >> (7 - x % 8) & 1 == 1);
                    if on {
                        lo = lo.min(x as u16);
                        hi = hi.max(x as u16);
                    }
                }
            }
            // no ink at all still advances 1 px, as the kernel does
            total += if lo <= hi { (hi - lo + 1) as u32 } else { 0 } + 1;
        }
        if i > 0 {
            total += text_dis as u32;
        }
    }
    total
}

fn display_record(w: &Mapping) -> Result<Vec<u8>, String> {
    let kind = project::field_str(w, "type", "");
    let vp = project::field_num(w, "vp", 0) as u16;
    let x = project::field_num(w, "x", 0) as u16;
    let y = project::field_num(w, "y", 0) as u16;
    match kind.as_str() {
        "icon" => {
            let (lo, hi, lib) = project::field_icon(w);
            dsp::icon(
                vp,
                x,
                y,
                project::field_num(w, "min", 0) as u16,
                project::field_num(w, "max", 100) as u16,
                lo,
                hi,
                lib,
                project::field_num(w, "mode", 0) as u8,
                project::field_num(w, "layer", 0) as u8,
                project::field_num(w, "icon_gamma", 0) as u8,
                project::field_num(w, "pic_gamma", 0) as u8,
                project::field_num(w, "filter", 0) as u8,
            )
        }
        "data" => {
            let align = project::field_str(w, "align", "left");
            dsp::data(
                vp,
                x,
                y,
                project::field_color(w, "color", 0xFFFF),
                project::field_num(w, "size", 32) as u8,
                project::field_num(w, "digits", 5) as u8,
                project::field_num(w, "decimals", 0) as u8,
                project::field_num(w, "var_type", 0) as u8,
                match align.as_str() {
                    "right" => 1,
                    "center" => 2,
                    _ => 0,
                },
                project::field_bool(w, "zeros", false),
                &project::field_str(w, "unit", ""),
                project::field_num(w, "lib", 0) as u8,
            )
        }
        "text" => {
            let area = project::field_area_or(w, "box", [x, y, 100, 40]);
            let size = project::field_num(w, "size", 32);
            // 0 = left/top, 1 = right/bottom, 2 = center/middle (measured)
            let align = match project::field_str(w, "align", "left").as_str() {
                "right" => 1,
                "center" => 2,
                _ => 0,
            };
            let valign = match project::field_str(w, "valign", "top").as_str() {
                "bottom" => 1,
                "middle" => 2,
                _ => 0,
            };
            dsp::text(
                vp,
                x,
                y,
                project::field_color(w, "color", 0xFFFF),
                area,
                project::field_num(w, "length", 64) as u16,
                size as u8,
                project::field_num(w, "size_y", size) as u8,
                project::field_num(w, "lib", 0) as u8,
                project::field_num(w, "encode", 2) as u8,
                align,
                valign,
                project::field_bool(w, "spacing", false),
                0,
            )
        }
        "rtc" => dsp::rtc(
            x,
            y,
            project::field_color(w, "color", 0xFFFF),
            project::field_num(w, "size", 32) as u8,
            &project::field_str(w, "format", "Y-M-D H:Q:S"),
        ),
        "hex" => dsp::hex_data(
            vp,
            x,
            y,
            project::field_color(w, "color", 0xFFFF),
            project::field_num(w, "bytes", 4) as u8,
            project::field_bool(w, "bcd", false),
            project::field_num(w, "size", 16) as u8,
            0,
        ),
        "bar" => {
            let area = project::field_area_or(w, "box", [x, y, 100, 20]);
            let dir = match project::field_str(w, "direction", "right").as_str() {
                "left" => 1,
                "up" => 2,
                "down" => 3,
                _ => 0,
            };
            dsp::bar(
                vp,
                area,
                project::field_color(w, "fg", 0x07E0),
                project::field_color(w, "bg", 0x2104),
                project::field_color(w, "border", 0xFFFF),
                project::field_num(w, "min", 0) as u16,
                project::field_num(w, "max", 100) as u16,
                dir,
                project::field_bool(w, "report_percent", false),
                project::field_num(w, "vp_rt", 0) as u16,
            )
        }
        "curve" => {
            let area = project::field_area_or(w, "box", [x, y, 100, 100]);
            dsp::curve(
                area,
                project::field_num(w, "channel", 0) as u8,
                project::field_color(w, "color", 0xFFE0),
                project::field_num(w, "y_central", 0) as u16,
                project::field_num(w, "vd_central", 0) as u16,
                project::field_num(w, "mul_y", 256) as u16,
                project::field_num(w, "step", 1) as u8,
                project::field_num(w, "width", 0) as u8,
                project::field_num(w, "mode", 0) as u8,
                project::field_bool(w, "points_only", false),
            )
        }
        "brightness" => dsp::brightness(
            vp,
            project::field_num(w, "mode", 1) as u8,
            project::field_num(w, "max_level", 64) as u8,
        ),
        _ => record::pack_display(w),
    }
}

/// Renders 22.bin: the word for VP n lives at byte offset n*2.
///
/// Strings are written as CP1251 bytes: the panel renders them through an 8-bit font
/// library, so UTF-8 would show mojibake.
pub fn build_22(p: &Project) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; INIT_SIZE];
    let mut values = p.variables.clone();
    // The host compares this word before flashing.
    values
        .entry(p.version_vp)
        .or_insert_with(|| Value::Number(p.version.into()));
    // The default language is preloaded so the panel shows its labels right after a
    // flash, without waiting for the host: init values apply at every power-up.
    if let Some(default) = p.languages.get(&p.lang_default) {
        for (key, vp) in language_vps(p) {
            if let Some(text) = default.get(&key).filter(|t| !t.is_empty()) {
                values
                    .entry(vp)
                    .or_insert_with(|| Value::String(text.clone()));
            }
        }
    }
    if p.notice_page.is_some() {
        for (i, line) in p.notice_lines.iter().enumerate() {
            values
                .entry(p.notice_line_vp(i))
                .or_insert(Value::String(line.clone()));
        }
        values
            .entry(p.notice_unit_vp)
            .or_insert(Value::String("%".into()));
        // drawing command list: fill rectangle, 1 rect, whole screen, colour, end
        let at = p.notice_clear_vp as usize * 2;
        for (i, w) in notice_clear_words(p).iter().enumerate() {
            buf[at + 2 * i] = (w >> 8) as u8;
            buf[at + 2 * i + 1] = *w as u8;
        }
    }
    if p.splash_page.is_some() {
        for (i, line) in p.splash_lines.iter().enumerate() {
            values
                .entry(p.splash_line_vp(i))
                .or_insert(Value::String(line.clone()));
        }
        let at = p.splash_clear_vp as usize * 2;
        for (i, w) in splash_clear_words(p).iter().enumerate() {
            buf[at + 2 * i] = (w >> 8) as u8;
            buf[at + 2 * i + 1] = *w as u8;
        }
    }
    for (vp, value) in &values {
        let at = *vp as usize * 2;
        match value {
            Value::String(s) => put_str(&mut buf, at, &project::cp1251(s)),
            // {text: "...", encoding: cp1251}; other codecs would need a converter table.
            Value::Mapping(m) => {
                let enc = project::field_str(m, "encoding", "cp1251");
                if enc != "cp1251" {
                    return Err(format!(
                        "VP {:#06X}: unsupported text encoding {:?} (cp1251 only)",
                        vp, enc
                    ));
                }
                let text = project::field_str(m, "text", "");
                put_str(&mut buf, at, &project::cp1251(&text));
            }
            other => {
                let n = project::num(other)? as u16;
                buf[at] = (n >> 8) as u8;
                buf[at + 1] = n as u8;
            }
        }
    }
    Ok(buf)
}

fn put_str(buf: &mut [u8], at: usize, bytes: &[u8]) {
    let n = bytes.len().min(buf.len() - at);
    buf[at..at + n].copy_from_slice(&bytes[..n]);
}

/// Text widgets must use the exact cell of the library they name.
///
/// The kernel reads glyphs at a fixed stride from the library; a widget whose Font_X/Font_Y
/// differs from the rasterised cell shows shifted fragments. Prebuilt `file:` libraries are
/// checked only when the project declares both `width` and `height`.
pub fn check_text_font_cells(p: &Project) -> Result<(), String> {
    let cells: BTreeMap<u16, (u16, u16)> = p
        .font_specs
        .iter()
        // A prebuilt library has no cell metadata: validate it only when both dimensions
        // are declared, otherwise a default would check the wrong stride.
        .filter(|f| f.file.is_none() || (f.width != 0 && f.height != 0))
        .map(|f| (f.id, (f.width, f.height)))
        .collect();
    if cells.is_empty() {
        return Ok(());
    }
    for page in &p.pages {
        for w in &page.display {
            if !matches!(
                project::field_str(w, "type", "").as_str(),
                "text" | "text_display"
            ) {
                continue;
            }
            let Ok(lib) = u16::try_from(project::field_num(w, "lib", 0)) else {
                continue;
            };
            let Some(cell) = cells.get(&lib) else {
                continue;
            };
            let size = project::field_num(w, "size", 32);
            let got = (size, project::field_num(w, "size_y", size));
            if got != (i64::from(cell.0), i64::from(cell.1)) {
                return Err(format!(
                    "page {}: text uses font {} cell {:?} but size {:?}; the kernel would read \
                     glyphs at the wrong stride",
                    page.id, lib, cell, got
                ));
            }
        }
    }
    Ok(())
}

/// Refuses a version VP that the panel would overwrite; a collision shows up as "the
/// version reads as a label" only after a flash, so it is cheaper to refuse the build.
pub fn check_reserved_vps(p: &Project) -> Result<(), String> {
    let vp = p.version_vp;
    if vp < 0x1000 {
        return Err(format!("version_vp 0x{:04X} is inside the system area", vp));
    }
    if vp <= 0x4FFF {
        return Err(format!(
            "version_vp 0x{:04X} is inside the curve buffers",
            vp
        ));
    }
    if let Some((key, addr)) = language_vps(p)
        .into_iter()
        .find(|(_, a)| *a <= vp && vp < *a + p.lang_vp_words)
    {
        return Err(format!(
            "version_vp 0x{:04X} overlaps language block {:?} (0x{:04X})",
            vp, key, addr
        ));
    }
    if p.variables.contains_key(&vp) {
        return Err(format!("version_vp 0x{:04X} is also a variable", vp));
    }
    let mut shown = 0;
    for page in &p.pages {
        for w in &page.display {
            if project::field_num(w, "vp", -1) != vp as i64 {
                continue;
            }
            shown += 1;
            let kind = project::field_str(w, "type", "");
            if kind != "data" && kind != "hex" {
                return Err(format!(
                    "version_vp 0x{:04X} is displayed by a {:?} widget",
                    vp, kind
                ));
            }
        }
        for w in &page.touch {
            if project::field_num(w, "vp", -1) == vp as i64 {
                return Err(format!(
                    "version_vp 0x{:04X} is written by a touch control",
                    vp
                ));
            }
        }
    }
    if shown > 1 {
        return Err(format!(
            "version_vp 0x{:04X} is shown by {} widgets",
            vp, shown
        ));
    }
    Ok(())
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn json_obj(out: &mut String, indent: usize, fields: &[(String, String)]) {
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    out.push('{');
    for (i, (k, v)) in fields.iter().enumerate() {
        out.push_str(if i > 0 { ",\n" } else { "\n" });
        out.push_str(&inner);
        out.push('"');
        out.push_str(&json_escape(k));
        out.push_str("\": ");
        out.push_str(v);
    }
    if !fields.is_empty() {
        out.push('\n');
        out.push_str(&pad);
    }
    out.push('}');
}

/// The map the runtime needs: key -> VP plus every language's text.
pub fn lang_json(p: &Project) -> Option<String> {
    if p.languages.is_empty() {
        return None;
    }
    let vps: Vec<(String, String)> = language_vps(p)
        .into_iter()
        .map(|(k, vp)| (k, vp.to_string()))
        .collect();
    let languages: Vec<(String, String)> = p
        .languages
        .iter()
        .map(|(name, texts)| {
            let entries: Vec<(String, String)> = texts
                .iter()
                .map(|(k, v)| (k.clone(), format!("\"{}\"", json_escape(v))))
                .collect();
            let mut s = String::new();
            json_obj(&mut s, 4, &entries);
            (name.clone(), s)
        })
        .collect();
    let mut vps_s = String::new();
    json_obj(&mut vps_s, 2, &vps);
    let mut languages_s = String::new();
    json_obj(&mut languages_s, 2, &languages);
    // sorted like the Go/Python writers, so the manifest compares equal across ports
    let mut fields: Vec<(String, String)> = vec![
        (
            "default".into(),
            format!("\"{}\"", json_escape(&p.lang_default)),
        ),
        ("languages".into(), languages_s),
        ("version".into(), p.version.to_string()),
        ("version_vp".into(), p.version_vp.to_string()),
        // the canvas the firmware draws: a runtime refuses a panel of another size
        ("screen".into(), format!("[{}, {}]", p.width, p.height)),
        ("vps".into(), vps_s),
    ];
    if let Some(notice) = p.notice_page {
        let mut kept: Vec<String> = p.keep_slots.iter().map(|s| s.to_string()).collect();
        kept.sort();
        fields.push(("keep_slots".into(), format!("[{}]", kept.join(", "))));
        fields.push(("notice_page".into(), notice.to_string()));
        fields.push((
            "notice_progress_vp".into(),
            p.notice_progress_vp.to_string(),
        ));
    }
    fields.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = String::new();
    json_obj(&mut out, 0, &fields);
    out.push('\n');
    Some(out)
}

/// Background libraries plus the split the manifest must advertise (0: one library).
#[derive(Debug, Clone)]
pub struct Backgrounds {
    pub libs: BTreeMap<u8, Vec<u8>>,
    pub split: u8,
}

fn background_files(p: &Project) -> BTreeMap<u16, std::path::PathBuf> {
    let mut images = p.backgrounds.clone();
    for page in &p.pages {
        if let Some(image) = &page.image {
            images.insert(page.id, image.clone());
        }
    }
    images
}

fn build_background_group(
    p: &Project,
    files: &BTreeMap<u16, std::path::PathBuf>,
) -> Result<Vec<u8>, String> {
    if files.is_empty() {
        return Err("background split leaves an empty image library".into());
    }
    let limit = image::limit_for(&p.image_limit)?;
    let mut encoded: BTreeMap<u16, Vec<u8>> = BTreeMap::new();
    for (id, path) in files {
        let img = image::load(path, Some((p.width, p.height)))?;
        encoded.insert(
            *id,
            image::encode_optimised(&img, p.jpeg_quality, limit, p.jpeg_min_quality, false)?,
        );
    }
    let blob = icl::build(&encoded, Some(limit))?;
    if blob.len() > SLOT_BYTES {
        return Err(format!(
            "background library is {} bytes, one flash slot is {}; lower jpeg_quality or \
             split the pages with background_icl2",
            blob.len(),
            SLOT_BYTES
        ));
    }
    Ok(blob)
}

/// Picks the first page id of the second library so both fit a 256 KiB slot.
fn first_split(
    files: &BTreeMap<u16, std::path::PathBuf>,
    fits: &dyn Fn(&BTreeMap<u16, std::path::PathBuf>) -> bool,
) -> Option<u16> {
    let ids: Vec<u16> = files.keys().copied().collect();
    for cut in ids.iter().skip(1) {
        let first: BTreeMap<u16, std::path::PathBuf> = files
            .iter()
            .filter(|(id, _)| *id < cut)
            .map(|(id, path)| (*id, path.clone()))
            .collect();
        let mut second: BTreeMap<u16, std::path::PathBuf> = files
            .iter()
            .filter(|(id, _)| *id >= cut)
            .map(|(id, path)| (*id, path.clone()))
            .collect();
        // page 0 is the transition page: 0x00DF redraws it from the new library, so it
        // has to exist in both while the library is switched.
        if let Some(page0) = files.get(&0) {
            second.insert(0, page0.clone());
        }
        if fits(&first) && fits(&second) {
            return Some(*cut);
        }
    }
    None
}

fn split_by_capacity(p: &Project, files: &BTreeMap<u16, std::path::PathBuf>) -> Result<u8, String> {
    if files.len() < 2 {
        return Err("auto_split needs at least two page images".into());
    }
    first_split(files, &|group| build_background_group(p, group).is_ok())
        .map(|cut| cut as u8)
        .ok_or_else(|| {
            "background art does not fit two flash slots; reduce quality or pages".to_string()
        })
}

/// Returns the background libraries; one normally, two when the art overflows.
pub fn build_backgrounds(p: &Project) -> Result<Backgrounds, String> {
    let files = background_files(p);
    if files.is_empty() {
        return Ok(Backgrounds {
            libs: BTreeMap::new(),
            split: 0,
        });
    }
    let mut split = p.background_split;
    if p.auto_split {
        match build_background_group(p, &files) {
            Ok(one) => {
                let mut libs = BTreeMap::new();
                libs.insert(p.background_icl, one);
                return Ok(Backgrounds { libs, split: 0 });
            }
            Err(_) => split = split_by_capacity(p, &files)?,
        }
    }
    if p.background_icl2 == 0 || split == 0 {
        let mut libs = BTreeMap::new();
        libs.insert(p.background_icl, build_background_group(p, &files)?);
        return Ok(Backgrounds { libs, split: 0 });
    }
    let first: BTreeMap<u16, std::path::PathBuf> = files
        .iter()
        .filter(|(id, _)| **id < split as u16)
        .map(|(id, path)| (*id, path.clone()))
        .collect();
    let mut second: BTreeMap<u16, std::path::PathBuf> = files
        .iter()
        .filter(|(id, _)| **id >= split as u16)
        .map(|(id, path)| (*id, path.clone()))
        .collect();
    if let Some(page0) = files.get(&0) {
        second.insert(0, page0.clone());
    }
    let mut libs = BTreeMap::new();
    libs.insert(p.background_icl, build_background_group(p, &first)?);
    libs.insert(p.background_icl2, build_background_group(p, &second)?);
    Ok(Backgrounds { libs, split })
}

fn page_icls_with(p: &Project, split: u8) -> BTreeMap<u16, u8> {
    let mut out = BTreeMap::new();
    for page in &p.pages {
        let icl = if p.background_icl2 != 0 && split != 0 && page.id >= split as u16 {
            p.background_icl2
        } else {
            p.background_icl
        };
        out.insert(page.id, icl);
    }
    out
}

/// Page id -> background ICL id, for the host runtime.
pub fn page_icls(p: &Project) -> BTreeMap<u16, u8> {
    page_icls_with(p, p.background_split)
}

/// The `ui.json` contract written next to DWIN_SET.
pub fn ui_manifest(p: &Project) -> String {
    ui_manifest_with(p, p.background_split)
}

fn ui_manifest_with(p: &Project, split: u8) -> String {
    let pages: BTreeMap<String, u8> = page_icls_with(p, split)
        .into_iter()
        .map(|(id, icl)| (id.to_string(), icl))
        .collect();
    let splash = match p.splash_page {
        Some(page) => serde_json::json!({
            "page": page,
            "work_page": p.splash_work_page.unwrap_or(0),
        }),
        None => serde_json::Value::Null,
    };
    let value = serde_json::json!({
        "screen": [p.width, p.height],
        "direction": p.direction,
        "primary_icl": p.background_icl,
        // A single library (including a successful auto_split probe) has no second one.
        "background_icl2": if split == 0 { 0 } else { p.background_icl2 },
        "background_split": split,
        "pages": pages,
        "splash": splash,
    });
    let mut out = serde_json::to_string_pretty(&value).unwrap_or_default();
    out.push('\n');
    out
}

fn build_icons(p: &Project) -> Result<Option<Vec<u8>>, String> {
    if p.icons.is_empty() {
        return Ok(None);
    }
    let limit = image::limit_for(&p.image_limit)?;
    let mut encoded: BTreeMap<u16, Vec<u8>> = BTreeMap::new();
    for (id, path) in &p.icons {
        let img = image::load(path, None)?;
        encoded.insert(
            *id,
            image::encode_optimised(&img, p.jpeg_quality_icons, limit, p.jpeg_min_quality, true)?,
        );
    }
    Ok(Some(icl::build(&encoded, Some(limit))?))
}

/// Renders T5LCFG.CFG.
pub fn build_cfg(p: &Project) -> Result<Vec<u8>, String> {
    let mut c = Cfg::new(p.cfg_base.as_deref(), 0x30)?;
    let s = &p.settings;
    let get = |k: &str, d: i64| -> i64 {
        match s.get(Value::String(k.to_string())) {
            Some(v) => project::num(v).unwrap_or(d),
            None => d,
        }
    };
    let flag = |k: &str, d: bool| -> bool {
        match s.get(Value::String(k.to_string())) {
            Some(Value::Bool(b)) => *b,
            _ => d,
        }
    };
    c.flags(
        flag("crc", false),
        flag("music", false),
        flag("load_22", true),
        flag("auto_upload", true),
        flag("touch_sound", false),
        flag("standby", false),
        p.direction,
    );
    c.background_icl(p.background_icl);
    c.backlight(
        get("brightness", 100) as u8,
        get("standby_brightness", 10) as u8,
        get("wake_10ms", 3000) as u16,
    );
    c.init_file(FILE_INIT as u8);
    c.baud(get("baud", 115200) as u32)?;
    Ok(c.bytes(0x30))
}

/// Font slot files: `ttf:` specs rasterised here, prebuilt `file:` libraries read as is,
/// plus `libraries.fonts`, named `NN_font.bin`.
pub fn build_fonts(p: &Project) -> Result<ProjectFiles, String> {
    let mut out = ProjectFiles::new();
    for spec in &p.font_specs {
        let data = if let Some(ttf) = &spec.ttf {
            let bytes = std::fs::read(ttf).map_err(|e| format!("{}: {}", ttf.display(), e))?;
            if spec.table == "gb2312" {
                fonts::build_gb2312_font(&bytes, spec.width, spec.height)?
            } else {
                fonts::build_cp1251_font(&bytes, spec.width, spec.height)?
            }
        } else if let Some(file) = &spec.file {
            std::fs::read(file).map_err(|e| format!("{}: {}", file.display(), e))?
        } else {
            return Err(format!("font {}: needs `ttf:` or `file:`", spec.id));
        };
        out.insert(format!("{:02}_font.bin", spec.id), data);
    }
    for (id, path) in &p.fonts {
        let data = std::fs::read(path).map_err(|e| format!("{}: {}", path.display(), e))?;
        out.insert(format!("{:02}_font.bin", id), data);
    }
    Ok(out)
}

/// Splits the generated files into (upload order, slots left alone) pairs, skipping
/// `keep_slots` - a font that renders the notice page must not be rewritten under it.
pub fn upload_plan(p: &Project, files: &ProjectFiles) -> (Vec<(String, u16)>, Vec<(String, u16)>) {
    let mut put = Vec::new();
    let mut kept = Vec::new();
    for name in files.keys() {
        let Some(slot) = file_slot(name) else {
            continue;
        };
        let pair = (name.clone(), slot);
        if p.keep_slots.contains(&slot) {
            kept.push(pair);
        } else {
            put.push(pair);
        }
    }
    (put, kept)
}

/// Flash slot a generated file belongs to, mirroring the Python uploader.
fn file_slot(name: &str) -> Option<u16> {
    match name {
        "13_touch.bin" => Some(FILE_TOUCH),
        "14_display.bin" => Some(FILE_DISPLAY),
        "22_init.bin" => Some(FILE_INIT),
        _ if name.ends_with(".icl") || name.ends_with("_font.bin") => {
            name.split('_').next()?.parse().ok()
        }
        _ => None,
    }
}

/// Returns every generated file keyed by name.
pub fn build_all(p: &Project) -> Result<ProjectFiles, String> {
    build_all_with_split(p).map(|(files, _)| files)
}

/// Builds every file and also reports the background split the manifest must advertise.
pub fn build_all_with_split(p: &Project) -> Result<(ProjectFiles, u8), String> {
    check_text_font_cells(p)?;
    let mut out = ProjectFiles::new();
    out.insert("13_touch.bin".into(), build_13(p)?);
    out.insert("14_display.bin".into(), build_14(p)?);
    out.insert("22_init.bin".into(), build_22(p)?);

    let backgrounds = build_backgrounds(p)?;
    for (id, blob) in &backgrounds.libs {
        out.insert(format!("{:02}_background.icl", id), blob.clone());
    }
    if let Some(icons) = build_icons(p)? {
        out.insert(format!("{:02}_icons.icl", p.icon_icl), icons);
    }
    out.insert("T5LCFG.CFG".into(), build_cfg(p)?);
    out.extend(build_fonts(p)?);
    // one file id is one fixed 256 KB flash subspace: a bigger file would run into the
    // next slot instead of failing, so refuse it at build time
    for (name, data) in &out {
        if data.len() > SLOT_BYTES {
            return Err(format!(
                "{name}: {} bytes does not fit one {} KB flash slot; shrink the art, drop \
                 pages or split them into another project",
                data.len(),
                SLOT_BYTES / 1024
            ));
        }
    }
    Ok((out, backgrounds.split))
}

/// One file id is one fixed flash subspace.
pub const SLOT_BYTES: usize = 256 * 1024;

/// Writes every generated file into `dir`; returns the written paths.
pub fn write_dwin_set(p: &Project, dir: &Path) -> Result<Vec<String>, String> {
    check_reserved_vps(p)?;
    let (files, split) = build_all_with_split(p)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut written = Vec::new();
    let parent = dir.parent().unwrap_or(Path::new("."));
    // `lang.json` and `ui.json` sit next to DWIN_SET, where the runtime looks for them.
    if let Some(json) = lang_json(p) {
        let path = parent.join("lang.json");
        std::fs::write(&path, json).map_err(|e| e.to_string())?;
        written.push(path.display().to_string());
    }
    let ui = parent.join("ui.json");
    std::fs::write(&ui, ui_manifest_with(p, split)).map_err(|e| e.to_string())?;
    written.push(ui.display().to_string());
    for (name, data) in &files {
        let path = dir.join(name);
        std::fs::write(&path, data).map_err(|e| e.to_string())?;
        written.push(path.display().to_string());
    }
    // previews live next to DWIN_SET (like lang.json) so a build can be eyeballed
    let previews = super::preview::render(p, &parent.join("preview"))?;
    written.extend(previews.iter().map(|p| p.display().to_string()));
    Ok(written)
}

/// Pushes the built files to the display over UART.
///
/// Hardware-safe sequence (measured on a T5L1):
/// 1. freeze the GUI;
/// 2. write the full `14_display.bin` only;
/// 3. reset and wait for VP 0x000F to answer;
/// 4. `keep_slots` (the notice title font);
/// 5. show the notice page;
/// 6. write 13/22/fonts/images with progress per block.
///
/// A notice-only 14.bin followed by slot 14 while the GUI runs leaves VP 0x00AA at
/// 0x5A02 and hangs the panel, so that path is not used. `progress` gets `(done, total)`
/// after every 32 KiB block of the final group.
pub fn upload<T: Transport>(
    dev: &mut Display<T>,
    p: &Project,
    files: Option<&ProjectFiles>,
    delay_ms: u16,
    mut progress: Option<&mut dyn FnMut(usize, usize)>,
) -> Result<Vec<(u16, String)>, String> {
    let owned;
    let files = match files {
        Some(files) => files,
        None => {
            owned = build_all(p)?;
            &owned
        }
    };
    dev.wait_idle().map_err(|e| e.to_string())?;

    let mut items: Vec<(u16, String)> = files
        .keys()
        .filter_map(|name| file_slot(name).map(|slot| (slot, name.clone())))
        .collect();
    items.sort_by_key(|(slot, _)| *slot);
    let keep: Vec<(u16, String)> = items
        .iter()
        .filter(|(slot, _)| p.keep_slots.contains(slot))
        .cloned()
        .collect();

    // Full 14 first: measured on a fresh power-cycle, it completes in ~6 s and the panel
    // resets cleanly. Writing keep slots or a notice-only 14 before it hangs flash.
    dev.stop_refresh().map_err(|e| e.to_string())?;
    // Let the freeze land before the display table is touched.
    dev.transport_mut().delay_ms(2_000);
    if let Some(data) = files.get("14_display.bin") {
        dev.upload_slot(FILE_DISPLAY, data, delay_ms)
            .map_err(|e| e.to_string())?;
    }
    items.retain(|(slot, _)| *slot != FILE_DISPLAY);

    dev.reset().map_err(|e| e.to_string())?;
    if !dev.wait_ready(15_000).map_err(|e| e.to_string())? {
        return Err("panel did not answer version reads after reset".into());
    }

    let lines: Vec<(u16, Vec<u8>)> = p
        .notice_lines
        .iter()
        .enumerate()
        .map(|(i, line)| (p.notice_line_vp(i), project::cp1251(line)))
        .collect();
    if let Some(page) = p.notice_page {
        // The page is in the freshly written 14.bin: show it before the font so the blank
        // interval is just the 14.bin write, then redraw with the new font.
        dev.show_notice(
            page,
            Some(p.notice_progress_vp),
            Some(p.notice_clear_vp),
            Some(&notice_clear_words(p)),
            &lines,
        )
        .map_err(|e| e.to_string())?;
    }
    // A font that renders the notice title goes in before the page is redrawn: a panel
    // that never ran this project holds another project's font, which shows boxes.
    for (slot, name) in &keep {
        let data = &files[name];
        dev.upload_slot(*slot, data, delay_ms)
            .map_err(|e| e.to_string())?;
    }
    items.retain(|(slot, _)| !p.keep_slots.contains(slot));
    if let Some(page) = p.notice_page {
        dev.show_notice(
            page,
            Some(p.notice_progress_vp),
            Some(p.notice_clear_vp),
            Some(&notice_clear_words(p)),
            &lines,
        )
        .map_err(|e| e.to_string())?;
    }

    // 13/22/fonts first, image libraries (slot >= 32) last.
    items.sort_by_key(|(slot, _)| (*slot >= 32, *slot));
    let total = items
        .iter()
        .map(|(_, name)| files[name].len())
        .sum::<usize>()
        .max(1);
    let mut done = 0usize;
    for (slot, name) in &items {
        let data = &files[name];
        let blocks = data.len().div_ceil(crate::client::FLASH_BLOCK);
        for i in 0..blocks {
            let start = i * crate::client::FLASH_BLOCK;
            let end = (start + crate::client::FLASH_BLOCK).min(data.len());
            dev.flash_write_block(*slot * 8 + i as u16, &data[start..end], delay_ms)
                .map_err(|e| e.to_string())?;
            done += end - start;
            let pct = ((100 * done / total).min(100)) as u16;
            dev.write_vp(p.notice_progress_vp, &[pct])
                .map_err(|e| e.to_string())?;
            if let Some(cb) = progress.as_deref_mut() {
                cb(done, total);
            }
        }
    }
    Ok(keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(ids: &[u16]) -> BTreeMap<u16, std::path::PathBuf> {
        ids.iter()
            .map(|id| (*id, std::path::PathBuf::from(format!("{id}.png"))))
            .collect()
    }

    #[test]
    fn auto_split_picks_the_first_cut_that_fits() {
        let files = files(&[0, 1, 2, 3]);
        // cut 2: first {0,1} and second {0,2,3} - page 0 is duplicated into the second.
        let cut = first_split(&files, &|group| group.len() <= 3);
        assert_eq!(cut, Some(2));
    }

    #[test]
    fn auto_split_reports_when_nothing_fits() {
        let files = files(&[0, 1, 2, 3]);
        assert_eq!(first_split(&files, &|group| group.len() <= 1), None);
    }
}
