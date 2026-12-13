//! 13.bin: touch control records (16/32/48/64 bytes, big-endian, `FFFF` terminator).

pub const NO_PAGE: u16 = 0xFF00;
pub const NO_EFFECT: u16 = 0xFF00;

fn put16(buf: &mut [u8], at: usize, v: u16) {
    buf[at] = (v >> 8) as u8;
    buf[at + 1] = v as u8;
}

fn put_area(buf: &mut [u8], at: usize, a: &[u16; 4]) {
    for (i, v) in a.iter().enumerate() {
        put16(buf, at + 2 * i, *v);
    }
}

/// The 16-byte header shared by every touch record.
pub fn base(pic_id: u16, area: &[u16; 4], tp_code: u16, pic_next: Option<u16>) -> Vec<u8> {
    let mut rec = vec![0u8; 16];
    put16(&mut rec, 0, pic_id & 0x03FF);
    put_area(&mut rec, 2, area);
    put16(&mut rec, 10, pic_next.unwrap_or(NO_PAGE));
    put16(&mut rec, 12, NO_EFFECT);
    put16(&mut rec, 14, tp_code);
    rec
}

/// Basic touch: the TP_Code field carries the key code itself.
pub fn key(pic_id: u16, area: &[u16; 4], key: u16, pic_next: Option<u16>) -> Vec<u8> {
    base(pic_id, area, key, pic_next)
}

/// 0xFE05/FD05 (32 B): return key code into VP.
#[allow(clippy::too_many_arguments)]
pub fn return_key(
    pic_id: u16,
    area: &[u16; 4],
    vp: u16,
    key: u16,
    vp_mode: u8,
    hold_10ms: u8,
    auto_upload: bool,
    pic_next: Option<u16>,
) -> Vec<u8> {
    let code = if auto_upload { 0xFE05 } else { 0xFD05 };
    let mut rec = base(pic_id, area, code, pic_next);
    rec.resize(32, 0);
    rec[0x10] = 0xFE;
    put16(&mut rec, 0x11, vp);
    rec[0x13] = vp_mode;
    put16(&mut rec, 0x14, key);
    rec[0x16] = hold_10ms;
    rec
}

/// Parameters of the 0xFE00/FD00 (64 B) numeric input control.
#[derive(Debug, Clone)]
pub struct Input {
    pub pic_id: u16,
    pub area: [u16; 4],
    pub vp: u16,
    pub var_type: u8,
    pub n_int: u8,
    pub n_dot: u8,
    pub cursor: (u16, u16),
    pub color: u16,
    pub lib: u8,
    pub font: u8,
    pub cursor_color: u8,
    pub hide: bool,
    pub kb_page: u16,
    pub kb_area: [u16; 4],
    pub kb_xy: (u16, u16),
    pub v_min: i32,
    pub v_max: i32,
    pub limit: bool,
    pub auto_upload: bool,
    pub pic_next: Option<u16>,
}

impl Default for Input {
    fn default() -> Self {
        Input {
            pic_id: 0,
            area: [0; 4],
            vp: 0,
            var_type: 0,
            n_int: 5,
            n_dot: 0,
            cursor: (0, 0),
            color: 0xFFFF,
            lib: 0,
            font: 32,
            cursor_color: 0xFF,
            hide: false,
            kb_page: 0,
            kb_area: [0, 0, 0xFFFF, 0xFFFF],
            kb_xy: (0, 0),
            v_min: 0,
            v_max: 0,
            limit: false,
            auto_upload: true,
            pic_next: None,
        }
    }
}

impl Input {
    pub fn record(&self) -> Vec<u8> {
        let code = if self.auto_upload { 0xFE00 } else { 0xFD00 };
        let mut rec = base(self.pic_id, &self.area, code, self.pic_next);
        rec.resize(64, 0);
        rec[0x10] = 0xFE;
        put16(&mut rec, 0x11, self.vp);
        rec[0x13] = self.var_type;
        rec[0x14] = self.n_int;
        rec[0x15] = self.n_dot;
        put16(&mut rec, 0x16, self.cursor.0);
        put16(&mut rec, 0x18, self.cursor.1);
        put16(&mut rec, 0x1A, self.color);
        rec[0x1C] = self.lib;
        rec[0x1D] = self.font;
        rec[0x1E] = self.cursor_color;
        rec[0x1F] = if self.hide { 0 } else { 1 };
        rec[0x20] = 0xFE;
        rec[0x21] = if self.kb_page == self.pic_id { 0 } else { 1 };
        put16(&mut rec, 0x22, self.kb_page);
        put_area(&mut rec, 0x24, &self.kb_area);
        put16(&mut rec, 0x2C, self.kb_xy.0);
        put16(&mut rec, 0x2E, self.kb_xy.1);
        rec[0x30] = 0xFE;
        rec[0x31] = if self.limit { 0xFF } else { 0 };
        rec[0x32..0x36].copy_from_slice(&self.v_min.to_be_bytes());
        rec[0x36..0x3A].copy_from_slice(&self.v_max.to_be_bytes());
        rec[0x3F] = 0xFF;
        rec
    }
}

/// 0xFE02/FD02 (32 B): incremental +/- adjustment.
#[allow(clippy::too_many_arguments)]
pub fn incremental(
    pic_id: u16,
    area: &[u16; 4],
    vp: u16,
    step: u16,
    v_min: u16,
    v_max: u16,
    decrease: bool,
    wrap: bool,
    once: bool,
    vp_mode: u8,
    key_delay: u8,
    auto_upload: bool,
    pic_next: Option<u16>,
) -> Vec<u8> {
    let code = if auto_upload { 0xFE02 } else { 0xFD02 };
    let mut rec = base(pic_id, area, code, pic_next);
    rec.resize(32, 0);
    rec[0x10] = 0xFE;
    put16(&mut rec, 0x11, vp);
    rec[0x13] = vp_mode;
    rec[0x14] = if decrease { 0 } else { 1 };
    rec[0x15] = if wrap { 1 } else { 0 };
    put16(&mut rec, 0x16, step);
    put16(&mut rec, 0x18, v_min);
    put16(&mut rec, 0x1A, v_max);
    rec[0x1C] = if once { 1 } else { 0 };
    rec[0x1D] = key_delay;
    rec
}

/// 0xFE0D/FD0D (32 B): set/clear/toggle one bit of VP.
pub fn bit(
    pic_id: u16,
    area: &[u16; 4],
    vp: u16,
    bit_pos: u8,
    mode: u8,
    auto_upload: bool,
    pic_next: Option<u16>,
) -> Vec<u8> {
    let code = if auto_upload { 0xFE0D } else { 0xFD0D };
    let mut rec = base(pic_id, area, code, pic_next);
    rec.resize(32, 0);
    rec[0x10] = 0xFE;
    put16(&mut rec, 0x11, vp);
    rec[0x13] = bit_pos;
    rec[0x14] = mode;
    rec
}

/// Parameters of the 0xFE06/FD06 (64 B) ASCII text input control with a pop-up keypad.
/// The layout follows T5L DGUS II 6.7.1 and differs from the numeric input record.
#[derive(Debug, Clone)]
pub struct TextInput {
    pub pic_id: u16,
    pub area: [u16; 4],
    /// `VP_Len_Max` in words; the panel appends a 0xFFFF terminator.
    pub vp: u16,
    pub max_words: u8,
    pub scan_mode: u8,
    pub lib: u8,
    pub font: u8,
    /// 0 = the kernel rule, height = 2 x width.
    pub font_ver: u8,
    pub color: u16,
    pub cursor_color: u8,
    /// Scan_Return_Mode 0x55: the length lands in the word below VP.
    pub return_len: bool,
    pub kb_page: u16,
    pub kb_area: [u16; 4],
    pub hidden: bool,
    pub layer: u8,
    pub auto_upload: bool,
    pub pic_next: Option<u16>,
}

impl Default for TextInput {
    fn default() -> Self {
        TextInput {
            pic_id: 0,
            area: [0; 4],
            vp: 0,
            max_words: 16,
            scan_mode: 0,
            lib: 0,
            font: 16,
            font_ver: 0,
            color: 0xFFFF,
            cursor_color: 0x01,
            return_len: true,
            kb_page: 0,
            kb_area: [0, 0, 0xFFFF, 0xFFFF],
            hidden: false,
            layer: 0,
            auto_upload: true,
            pic_next: None,
        }
    }
}

impl TextInput {
    pub fn record(&self) -> Vec<u8> {
        let code = if self.auto_upload { 0xFE06 } else { 0xFD06 };
        let mut rec = base(self.pic_id, &self.area, code, self.pic_next);
        rec.resize(64, 0);
        rec[0x10] = 0xFE;
        put16(&mut rec, 0x11, self.vp);
        rec[0x13] = self.max_words;
        rec[0x14] = self.scan_mode;
        rec[0x15] = self.lib;
        rec[0x16] = self.font;
        // Lib 0 is the kernel font and forces height = 2 x width; a real library carries
        // its own cell, so its height is used as given.
        rec[0x17] = if self.font_ver != 0 {
            self.font_ver
        } else if self.lib != 0 {
            self.font
        } else {
            self.font.wrapping_mul(2)
        };
        rec[0x18] = self.cursor_color;
        put16(&mut rec, 0x19, self.color);
        put16(&mut rec, 0x1B, self.area[0]);
        put16(&mut rec, 0x1D, self.area[1]);
        if self.return_len {
            rec[0x1F] = 0x55;
        }
        rec[0x20] = 0xFE;
        put16(&mut rec, 0x21, self.area[2]);
        put16(&mut rec, 0x23, self.area[3]);
        if self.kb_page != self.pic_id {
            rec[0x25] = 1;
        }
        put16(&mut rec, 0x26, self.kb_page);
        put_area(&mut rec, 0x28, &self.kb_area);
        rec[0x30] = 0xFE;
        if self.hidden {
            rec[0x35] = 1;
        }
        rec[0x36] = self.layer;
        rec[0x3F] = 0x02; // ASCII, as opposed to GBK, input mode
        rec
    }
}

/// One `keyboard` widget expands into a basic touch key per character.
const KEYBOARD_ROWS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"];
/// Key codes of the last row: space, backspace, enter.
const KEYBOARD_EXTRA: [u16; 3] = [0x2020, 0x00F2, 0x00F1];

/// Two-byte key code: low byte the character, high byte its shifted pair. The panel
/// treats a zero high byte as a disabled key.
fn key_code(ch: char) -> u16 {
    let shifted = match ch {
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        '0' => ')',
        c => c.to_ascii_uppercase(),
    };
    (shifted as u16) << 8 | ch as u16
}

/// Expands a `keyboard` widget into one basic touch key per character over `a`. The text
/// input control reads the panel's exchange area, so the keys only carry the pair.
pub fn keyboard_records(pic_id: u16, a: &[u16; 4]) -> Vec<Vec<u8>> {
    let rows = KEYBOARD_ROWS.len() + 1;
    let kh = (a[3].saturating_sub(a[1])) / rows as u16;
    let mut out = Vec::new();
    for r in 0..rows {
        let y0 = a[1] + r as u16 * kh;
        let y1 = (a[1] + (r as u16 + 1) * kh).saturating_sub(2);
        let cells: Vec<char> = match KEYBOARD_ROWS.get(r) {
            Some(row) => row.chars().collect(),
            None => vec![' '; KEYBOARD_EXTRA.len()],
        };
        let kw = a[2].saturating_sub(a[0]) / cells.len() as u16;
        for (i, ch) in cells.iter().enumerate() {
            let x0 = a[0] + i as u16 * kw;
            let x1 = (a[0] + (i as u16 + 1) * kw).saturating_sub(2);
            let code = match KEYBOARD_ROWS.get(r) {
                Some(_) => key_code(*ch),
                None => KEYBOARD_EXTRA[i],
            };
            out.push(key(pic_id, &[x0, y0, x1, y1], code, None));
        }
    }
    out
}

/// 0xFE0B (32 B): swipe to switch pages.
pub fn page_slide(
    pic_id: u16,
    area: &[u16; 4],
    prev: u16,
    next: u16,
    vertical: bool,
    speed: u8,
    distance: u16,
) -> Vec<u8> {
    let mut rec = base(pic_id, area, 0xFE0B, None);
    rec.resize(32, 0);
    rec[0x10] = 0xFE;
    rec[0x11] = prev as u8;
    rec[0x13] = next as u8;
    rec[0x19] = speed;
    put16(&mut rec, 0x1A, distance);
    if vertical {
        rec[0x1C] = 0x80;
    }
    rec
}

/// Concatenates records and appends the 0xFFFF terminator.
pub fn build_13(records: &[Vec<u8>]) -> Vec<u8> {
    let mut out: Vec<u8> = records.iter().flatten().copied().collect();
    out.extend_from_slice(&[0xFF, 0xFF]);
    out
}
