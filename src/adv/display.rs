//! 14.bin: display control records and the indexed "DGUS_2" container.

pub const INDEX_SLOTS: usize = 4092;
pub const DATA_BASE: usize = 16 + 4 * INDEX_SLOTS;
pub const NO_SP: u16 = 0xFFFF;

fn put16(buf: &mut [u8], at: usize, v: u16) {
    buf[at] = (v >> 8) as u8;
    buf[at + 1] = v as u8;
}

/// Converts 0xRRGGBB to a panel colour.
pub fn rgb565(rgb: u32) -> u16 {
    let r = (rgb >> 16) & 0xFF;
    let g = (rgb >> 8) & 0xFF;
    let b = rgb & 0xFF;
    (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16
}

/// A 32-byte display record; the description starts at offset 0x06.
fn record(type_code: u8, desc: &[u8], len_dsc: u16) -> Result<Vec<u8>, String> {
    if desc.len() > 26 {
        return Err(format!(
            "description of type 0x{:02X} is {} bytes, max 26",
            type_code,
            desc.len()
        ));
    }
    let mut rec = vec![0u8; 32];
    rec[0] = 0x5A;
    rec[1] = type_code;
    put16(&mut rec, 2, NO_SP);
    put16(&mut rec, 4, len_dsc);
    rec[6..6 + desc.len()].copy_from_slice(desc);
    Ok(rec)
}

fn push16(v: &mut Vec<u8>, x: u16) {
    v.push((x >> 8) as u8);
    v.push(x as u8);
}

/// Type 0x00: icon chosen by a value range (Len_Dsc 0x0A).
#[allow(clippy::too_many_arguments)]
pub fn icon(
    vp: u16,
    x: u16,
    y: u16,
    v_min: u16,
    v_max: u16,
    icon_min: u16,
    icon_max: u16,
    icon_lib: u8,
    mode: u8,
    layer: u8,
    icon_gamma: u8,
    pic_gamma: u8,
    filter: u8,
) -> Result<Vec<u8>, String> {
    let mut d = Vec::new();
    for v in [vp, x, y, v_min, v_max, icon_min, icon_max] {
        push16(&mut d, v);
    }
    d.extend_from_slice(&[icon_lib, mode, layer, icon_gamma, pic_gamma, filter]);
    record(0x00, &d, 0x0A)
}

/// Type 0x10: numeric value rendered as text (Len_Dsc 0x0D).
#[allow(clippy::too_many_arguments)]
pub fn data(
    vp: u16,
    x: u16,
    y: u16,
    color: u16,
    font_size: u8,
    digits: u8,
    decimals: u8,
    var_type: u8,
    align: u8, // 0 left, 1 right, 2 centre (same order as text())
    zeros: bool,
    unit: &str,
    lib: u8,
) -> Result<Vec<u8>, String> {
    let mut flags = align & 3;
    if zeros {
        flags |= 0x40;
    }
    let mut d = Vec::new();
    for v in [vp, x, y, color] {
        push16(&mut d, v);
    }
    d.extend_from_slice(&[lib, font_size, flags, digits, decimals, var_type]);
    let u = unit.as_bytes();
    let n = core::cmp::min(u.len(), 11);
    d.push(n as u8);
    d.extend_from_slice(&u[..n]);
    d.resize(d.len() + (11 - n), 0);
    record(0x10, &d, 0x0D)
}

/// Type 0x11: string of `length` bytes read from VP (Len_Dsc 0x0D).
///
/// Two library slots exist (MAN:7639-7652). In encode modes 0 (8-bit) and 5 (UNICODE) the
/// whole library is read through Font1_ID and Font0_ID must be 0; in modes 1-4 single-byte
/// ASCII comes from Font0_ID and the double-byte glyphs from Font1_ID.
#[allow(clippy::too_many_arguments)]
pub fn text(
    vp: u16,
    x: u16,
    y: u16,
    color: u16,
    area: [u16; 4],
    length: u16,
    font_x: u8,
    font_y: u8,
    font_id: u8,
    encode: u8,
    h_align: u8,
    v_align: u8,
    spacing: bool,
    text_dis: u8,
) -> Result<Vec<u8>, String> {
    let mut mode = encode | (h_align << 5) | (v_align << 4);
    if spacing {
        mode |= 0x80;
    }
    let (font0, font1) = if encode == 0 || encode == 5 {
        (0, font_id)
    } else {
        (font_id, font_id)
    };
    let mut d = Vec::new();
    for v in [vp, x, y, color, area[0], area[1], area[2], area[3], length] {
        push16(&mut d, v);
    }
    d.extend_from_slice(&[font0, font1, font_x, font_y, mode, text_dis, 0]);
    record(0x11, &d, 0x0D)
}

/// Type 0x12 with VP 0: text RTC display.
pub fn rtc(x: u16, y: u16, color: u16, font_x: u8, format: &str) -> Result<Vec<u8>, String> {
    let mut d = Vec::new();
    for v in [0u16, x, y, color] {
        push16(&mut d, v);
    }
    d.extend_from_slice(&[0, font_x]);
    let bytes = format.as_bytes();
    let n = core::cmp::min(bytes.len(), 16);
    d.extend_from_slice(&bytes[..n]);
    d.resize(d.len() + (16 - n), 0);
    record(0x12, &d, 0x0D)
}

/// Type 0x13: hexadecimal dump of `bytes_n` bytes.
pub fn hex_data(
    vp: u16,
    x: u16,
    y: u16,
    color: u16,
    bytes_n: u8,
    bcd: bool,
    font_x: u8,
    lib: u8,
) -> Result<Vec<u8>, String> {
    let mut flag = bytes_n & 0x0F;
    if bcd {
        flag |= 0x80;
    }
    let mut d = Vec::new();
    for v in [vp, x, y, color] {
        push16(&mut d, v);
    }
    d.extend_from_slice(&[flag, lib, font_x, 0]);
    d.resize(d.len() + 14, 0);
    record(0x13, &d, 0x0D)
}

/// Type 0x23: process bar.
#[allow(clippy::too_many_arguments)]
pub fn bar(
    vp: u16,
    area: [u16; 4],
    fg: u16,
    bg: u16,
    border: u16,
    v_min: u16,
    v_max: u16,
    direction: u8,
    report_percent: bool,
    vp_rt: u16,
) -> Result<Vec<u8>, String> {
    let mut d = Vec::new();
    for v in [
        vp, area[0], area[1], area[2], area[3], border, fg, bg, v_max, v_min,
    ] {
        push16(&mut d, v);
    }
    // data_type, reserved; VP_RT is at SP 0x1E per the chapter-7 table
    d.extend_from_slice(&[if report_percent { 0x80 } else { 0 }, direction, 0, 0]);
    push16(&mut d, vp_rt);
    record(0x23, &d, 0x0D)
}

/// Type 0x20: real-time curve fed through command 0x84.
#[allow(clippy::too_many_arguments)]
pub fn curve(
    area: [u16; 4],
    ch: u8,
    color: u16,
    y_central: u16,
    vd_central: u16,
    mul_y: u16,
    dis_hor: u8,
    pixel_scale: u8,
    mode: u8,
    points_only: bool,
) -> Result<Vec<u8>, String> {
    let mut d = vec![mode, if points_only { 0x80 } else { 0 }];
    for v in [
        area[0], area[1], area[2], area[3], y_central, vd_central, color, mul_y,
    ] {
        push16(&mut d, v);
    }
    d.extend_from_slice(&[ch, dis_hor, pixel_scale, 0]);
    record(0x20, &d, 0x0B)
}

/// Type 0x21: executes a drawing command list stored at `vp` (`cmd, count, payload...`,
/// terminated by `0xFF00`). Used to clear the screen on a page with no background image.
pub fn graphics(vp: u16, area: [u16; 4], dashed: bool) -> Result<Vec<u8>, String> {
    let mut d = Vec::new();
    for v in [vp, area[0], area[1], area[2], area[3]] {
        push16(&mut d, v);
    }
    d.extend_from_slice(&[if dashed { 0x5A } else { 0 }, 0, 0, 0, 0, 0]);
    record(0x21, &d, 0x08)
}

/// Type 0x26: area brightness.
pub fn brightness(vp: u16, mode: u8, max_level: u8) -> Result<Vec<u8>, String> {
    let mut d = Vec::new();
    push16(&mut d, vp);
    d.extend_from_slice(&[mode, max_level]);
    record(0x26, &d, 0x05)
}

/// Assembles the indexed 14.bin container.
pub fn build_14(
    pages: &std::collections::BTreeMap<usize, Vec<Vec<u8>>>,
) -> Result<Vec<u8>, String> {
    let max_page = pages.keys().copied().max().unwrap_or(0);
    if max_page >= INDEX_SLOTS {
        return Err(format!("page id must be < {}", INDEX_SLOTS));
    }
    let mut index = vec![0u8; 4 * INDEX_SLOTS];
    let mut body: Vec<u8> = Vec::new();
    for (page, recs) in pages {
        if recs.len() > 255 {
            return Err(format!("page {}: at most 255 display controls", page));
        }
        let offset = DATA_BASE + body.len();
        index[4 * page] = recs.len() as u8;
        index[4 * page + 1] = (offset >> 16) as u8;
        index[4 * page + 2] = (offset >> 8) as u8;
        index[4 * page + 3] = offset as u8;
        for r in recs {
            body.extend_from_slice(r);
        }
    }
    let mut out = Vec::with_capacity(DATA_BASE + body.len() + 32);
    out.extend_from_slice(b"\x14DGUS_2\x10");
    out.push((max_page >> 8) as u8);
    out.push(max_page as u8);
    out.extend_from_slice(&[0u8; 6]);
    out.extend_from_slice(&index);
    out.extend_from_slice(&body);
    out.extend_from_slice(&[0xFFu8; 32]);
    Ok(out)
}
