//! Conversions between panel words and application values.

/// Fixed-point decode: raw count / 10^decimals.
pub fn fixed(words: &[u16], decimals: u8, signed: bool) -> f32 {
    let raw = decode(words, signed);
    raw as f32 / pow10(decimals) as f32
}

/// Fixed-point encode.
pub fn to_fixed(value: f32, decimals: u8, out: &mut [u16], signed: bool) {
    // no_std: f32::round lives in std, so round halves away from zero by hand
    let v = value * pow10(decimals) as f32;
    let scaled = if v >= 0.0 {
        (v + 0.5) as i64
    } else {
        (v - 0.5) as i64
    };
    encode(scaled, out, signed);
}

fn pow10(n: u8) -> i64 {
    let mut v = 1i64;
    for _ in 0..n {
        v *= 10;
    }
    v
}

/// Decodes 1 or 2 words (16- or 32-bit).
pub fn decode(words: &[u16], signed: bool) -> i64 {
    match words.len() {
        0 => 0,
        1 => {
            let raw = words[0];
            if signed {
                raw as i16 as i64
            } else {
                raw as i64
            }
        }
        _ => {
            let raw = ((words[0] as u32) << 16) | words[1] as u32;
            if signed {
                raw as i32 as i64
            } else {
                raw as i64
            }
        }
    }
}

/// Encodes into 1 or 2 words.
pub fn encode(value: i64, out: &mut [u16], _signed: bool) {
    if out.len() >= 2 {
        out[0] = ((value >> 16) & 0xFFFF) as u16;
        out[1] = (value & 0xFFFF) as u16;
    } else if !out.is_empty() {
        out[0] = (value & 0xFFFF) as u16;
    }
}

/// IEEE-754 single precision, stored high word first.
pub fn f32_from_words(words: &[u16]) -> f32 {
    let bits = ((words[0] as u32) << 16) | words[1] as u32;
    f32::from_bits(bits)
}

/// Encodes an f32 into two words.
pub fn f32_to_words(value: f32) -> [u16; 2] {
    let bits = value.to_bits();
    [(bits >> 16) as u16, bits as u16]
}

/// Packs an ASCII string into words (two characters per word, NUL padded).
pub fn text_to_words(s: &str, out: &mut [u16]) -> usize {
    let bytes = s.as_bytes();
    let n = core::cmp::min((bytes.len() + 1) / 2, out.len());
    for i in 0..n {
        let hi = bytes.get(2 * i).copied().unwrap_or(0) as u16;
        let lo = bytes.get(2 * i + 1).copied().unwrap_or(0) as u16;
        out[i] = (hi << 8) | lo;
    }
    n
}

/// Unpacks words into an ASCII string (allocating, std only).
#[cfg(feature = "std")]
pub fn words_to_text(words: &[u16]) -> String {
    let mut bytes = alloc::vec::Vec::with_capacity(words.len() * 2);
    for w in words {
        bytes.push((w >> 8) as u8);
        bytes.push(*w as u8);
    }
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
