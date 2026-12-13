//! Frame layout: `5A A5 | len | cmd | data… [| crc16]`, all fields big-endian.
//! `len` counts cmd + data + crc; the CRC covers cmd + data and is sent little-endian.

pub const HEADER: [u8; 2] = [0x5A, 0xA5];

pub const CMD_WRITE_REG: u8 = 0x80;
pub const CMD_READ_REG: u8 = 0x81;
pub const CMD_WRITE_VP: u8 = 0x82;
pub const CMD_READ_VP: u8 = 0x83;
pub const CMD_WRITE_CURVE: u8 = 0x84;
pub const CMD_WRITE_VD: u8 = 0x86;
pub const CMD_READ_VD: u8 = 0x87;

/// Largest read the panel answers in one frame (240-byte reply buffer, measured).
pub const MAX_READ_WORDS: usize = 120;
/// Largest write that fits in a frame (240 data bytes).
pub const MAX_WRITE_WORDS: usize = 120;

/// Largest curve block per frame: the channel mask takes one byte of the payload.
pub const MAX_CURVE_WORDS: usize = 119;

pub const VP_RESET: u16 = 0x0004;
pub const VP_OS_UPDATE: u16 = 0x0006;
pub const VP_NOR_FLASH: u16 = 0x0008;
pub const VP_UART_CONFIG: u16 = 0x000C;
pub const VP_CTP_VERSION: u16 = 0x000E;
pub const VP_VERSION: u16 = 0x000F;
pub const VP_RTC: u16 = 0x0010;
pub const VP_PAGE_NOW: u16 = 0x0014;
pub const VP_GUI_STATUS: u16 = 0x0015;
pub const VP_TP_STATUS: u16 = 0x0016;
pub const VP_LED_NOW: u16 = 0x0031;
pub const VP_AD_VALUES: u16 = 0x0032;
pub const VP_LCD_HOR: u16 = 0x007A;
pub const VP_LCD_VER: u16 = 0x007B;
pub const VP_SYSTEM_CFG: u16 = 0x0080;
pub const VP_LED_CFG: u16 = 0x0082;
pub const VP_PAGE_SET: u16 = 0x0084;
pub const VP_WAE_PLAY: u16 = 0x00A0;
pub const VP_EXTERNAL_FLASH: u16 = 0x00AA;
pub const VP_RTC_SET: u16 = 0x009C;
pub const VP_TP_ACCESS: u16 = 0x00B0;
pub const VP_BG_ICL_SWITCH: u16 = 0x00DE;
pub const VP_BG_ICL: u16 = 0x00DF;
pub const VP_STOP_REFRESH: u16 = 0x00FC;
pub const VP_VAR_CHANGE: u16 = 0x0F00;

pub const RESET_MAGIC: [u16; 2] = [0x55AA, 0x5AA5];
pub const PAGE_SET_MAGIC: u16 = 0x5A01;
pub const TOUCH_UPDATED: u8 = 0x5A;

pub const TOUCH_RELEASE: u8 = 0;
pub const TOUCH_FIRST_PRESS: u8 = 1;
pub const TOUCH_LIFT: u8 = 2;
pub const TOUCH_PRESSING: u8 = 3;

pub const ACK: [u8; 2] = *b"OK";

/// CRC-16/MODBUS: reflected polynomial 0x8005, init 0xFFFF.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for b in data {
        crc ^= *b as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// Builds a frame into `out` (must hold at least 5 + payload.len() + 2 bytes).
pub fn build_frame_into(out: &mut [u8], cmd: u8, payload: &[u8], crc: bool) -> usize {
    let n = 1 + payload.len() + if crc { 2 } else { 0 };
    out[0] = HEADER[0];
    out[1] = HEADER[1];
    out[2] = n as u8;
    out[3] = cmd;
    out[4..4 + payload.len()].copy_from_slice(payload);
    let mut end = 4 + payload.len();
    if crc {
        let sum = crc16(&out[3..end]);
        out[end] = sum as u8;
        out[end + 1] = (sum >> 8) as u8;
        end += 2;
    }
    end
}

/// Builds a frame as a fixed array plus its length (avoids allocation).
pub struct FrameBuf {
    pub buf: [u8; 256],
    pub len: usize,
}

impl FrameBuf {
    pub fn new(cmd: u8, payload: &[u8], crc: bool) -> FrameBuf {
        let mut fb = FrameBuf {
            buf: [0; 256],
            len: 0,
        };
        fb.len = build_frame_into(&mut fb.buf, cmd, payload, crc);
        fb
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

/// Result of scanning a receive buffer for one frame.
pub struct Decoded<'a> {
    pub cmd: u8,
    pub payload: &'a [u8],
    pub consumed: usize,
}

/// Finds the first complete frame in `buf`.
pub fn decode_frame(buf: &[u8]) -> Option<Decoded<'_>> {
    let mut start = None;
    let mut i = 0;
    while i + 1 < buf.len() {
        if buf[i] == HEADER[0] && buf[i + 1] == HEADER[1] {
            start = Some(i);
            break;
        }
        i += 1;
    }
    let start = start?;
    if buf.len() < start + 3 {
        return None;
    }
    let total = 3 + buf[start + 2] as usize;
    if buf.len() < start + total {
        return None;
    }
    Some(Decoded {
        cmd: buf[start + 3],
        payload: &buf[start + 4..start + total],
        consumed: start + total,
    })
}

/// Encodes words big-endian into `out`; returns the byte count.
pub fn words_to_bytes(words: &[u16], out: &mut [u8]) -> usize {
    for (i, w) in words.iter().enumerate() {
        out[2 * i] = (w >> 8) as u8;
        out[2 * i + 1] = *w as u8;
    }
    2 * words.len()
}

/// Decodes big-endian words from `data` into `out`; returns the word count.
pub fn bytes_to_words(data: &[u8], out: &mut [u16]) -> usize {
    let n = core::cmp::min(data.len() / 2, out.len());
    for i in 0..n {
        out[i] = ((data[2 * i] as u16) << 8) | data[2 * i + 1] as u16;
    }
    n
}
