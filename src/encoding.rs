//! Windows-1251 text encoding shared by the compiler and the runtime.

use alloc::vec::Vec;

/// Windows-1251 codes 0x80..0xBF. Index 24 (code 0x98) is unassigned: U+0000 sits there as
/// an unreachable placeholder, NUL being caught by the ASCII arm first.
const CP1251_SPECIALS: [char; 64] = [
    '\u{0402}', '\u{0403}', '\u{201A}', '\u{0453}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{20AC}', '\u{2030}', '\u{0409}', '\u{2039}', '\u{040A}', '\u{040C}', '\u{040B}', '\u{040F}',
    '\u{0452}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{0000}', '\u{2122}', '\u{0459}', '\u{203A}', '\u{045A}', '\u{045C}', '\u{045B}', '\u{045F}',
    '\u{00A0}', '\u{040E}', '\u{045E}', '\u{0408}', '\u{00A4}', '\u{0490}', '\u{00A6}', '\u{00A7}',
    '\u{0401}', '\u{00A9}', '\u{0404}', '\u{00AB}', '\u{00AC}', '\u{00AD}', '\u{00AE}', '\u{0407}',
    '\u{00B0}', '\u{00B1}', '\u{0406}', '\u{0456}', '\u{0491}', '\u{00B5}', '\u{00B6}', '\u{00B7}',
    '\u{0451}', '\u{2116}', '\u{0454}', '\u{00BB}', '\u{0458}', '\u{0405}', '\u{0455}', '\u{0457}',
];

/// Decodes one CP1251 byte; `None` for the unassigned 0x98 hole.
pub fn cp1251_char(code: u8) -> Option<char> {
    match code {
        0x00..=0x7F => Some(code as char),
        0xC0..=0xFF => Some(char::from_u32(0x0410 + u32::from(code - 0xC0)).unwrap_or('?')),
        _ => CP1251_SPECIALS
            .get(usize::from(code - 0x80))
            .copied()
            .filter(|c| *c != '\u{0000}'),
    }
}

/// Encodes `text` as CP1251 bytes for an 8-bit font library; unmappable chars become '?'.
///
/// Latin-1 low half is ASCII and 0xC0..0xFF is the contiguous Cyrillic block U+0410..U+044F,
/// so only 0x80..0xBF needs a table.
pub fn cp1251(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c as u32 {
            0x00..=0x7F => c as u8,
            0x0410..=0x044F => 0xC0 + (c as u32 - 0x0410) as u8,
            _ => CP1251_SPECIALS
                .iter()
                .position(|&s| s == c)
                .map_or(b'?', |i| 0x80 + i as u8),
        })
        .collect()
}
