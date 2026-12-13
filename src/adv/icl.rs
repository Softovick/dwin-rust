//! "DGUS_3" image libraries, verified byte-exact against vendor files.

use image::{ImageEncoder, RgbImage};
use std::io::Cursor;

pub const MAGIC: &[u8; 6] = b"DGUS_3";
pub const JPEG_LIMIT_T5L1: usize = 253_942;
pub const JPEG_LIMIT_T5L2: usize = 778_230;

fn find_marker(buf: &[u8], marker: u8, start: usize) -> Option<usize> {
    let mut i = start;
    while i + 4 <= buf.len() {
        if buf[i] != 0xFF {
            return None;
        }
        let m = buf[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == marker {
            return Some(i);
        }
        if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) {
            i += 2;
            continue;
        }
        let seg = ((buf[i + 2] as usize) << 8) | buf[i + 3] as usize;
        i += 2 + seg;
    }
    None
}

/// Applies the panel-specific JPEG transformations; returns (w, h, header_len, padded).
pub fn prepare(
    mut data: Vec<u8>,
    limit: Option<usize>,
) -> Result<(u32, u32, usize, Vec<u8>), String> {
    if data.len() < 2 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err("not a JPEG".into());
    }
    let sof = find_marker(&data, 0xC0, 2).ok_or("baseline SOF0 required")?;
    let h = ((data[sof + 5] as u32) << 8) | data[sof + 6] as u32;
    let w = ((data[sof + 7] as u32) << 8) | data[sof + 8] as u32;
    if let Some(com) = find_marker(&data, 0xFE, 2) {
        let n = ((data[com + 2] as usize) << 8) | data[com + 3] as usize;
        data.drain(com..com + 2 + n);
    }
    if let Some(limit) = limit {
        if data.len() > limit {
            return Err(format!("JPEG is {} bytes, limit {}", data.len(), limit));
        }
    }
    let sos = find_marker(&data, 0xDA, 2).ok_or("no SOS marker")?;
    let mut seg_len = ((data[sos + 2] as usize) << 8) | data[sos + 3] as usize;
    let r = (sos + 2 + seg_len + 10) % 4;
    if r != 0 {
        // Filler is 0xFF: the panel's decoder expects JPEG fill bytes here.
        let pad = 4 - r;
        let end = sos + 2 + seg_len;
        data.splice(end..end, std::iter::repeat(0xFFu8).take(pad));
        seg_len += pad;
        data[sos + 2] = (seg_len >> 8) as u8;
        data[sos + 3] = seg_len as u8;
    }
    let header_len = sos + 2 + seg_len;
    let r = (data.len() + 10) % 4;
    if r != 0 {
        data.extend(std::iter::repeat(0u8).take(4 - r));
    }
    data.extend(std::iter::repeat(0u8).take(8));
    Ok((w, h, header_len, data))
}

/// Encodes an image as baseline JPEG at the given quality.
pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = jpeg_encoder::Encoder::new(Cursor::new(&mut out), quality);
    enc.encode(
        img.as_raw(),
        img.width() as u16,
        img.height() as u16,
        jpeg_encoder::ColorType::Rgb,
    )
    .map_err(|e| format!("jpeg encode: {:?}", e))?;
    Ok(out)
}

/// Packs images (id -> JPEG) into a .icl.
pub fn build(
    images: &std::collections::BTreeMap<u16, Vec<u8>>,
    limit: Option<usize>,
) -> Result<Vec<u8>, String> {
    if images.is_empty() {
        return Err("empty image library".into());
    }
    let max_id = *images.keys().max().unwrap();
    let start = 16 + 4 * (max_id as usize + 1);
    let mut index = vec![0u8; 4 * (max_id as usize + 1)];
    let mut body: Vec<u8> = Vec::new();
    for id in 0..=max_id {
        let jpg = match images.get(&id) {
            Some(j) => j,
            None => continue,
        };
        let (w, h, hl, padded) = prepare(jpg.clone(), limit)?;
        let at = start + body.len();
        index[4 * id as usize..4 * id as usize + 4].copy_from_slice(&(at as u32).to_be_bytes());
        body.extend_from_slice(&(w as u16).to_be_bytes());
        body.extend_from_slice(&(h as u16).to_be_bytes());
        body.extend_from_slice(&(hl as u16).to_be_bytes());
        body.extend_from_slice(&((padded.len() - hl) as u32).to_be_bytes());
        body.extend_from_slice(&padded);
    }
    let total = start + body.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&((total - 8) as u32).to_be_bytes());
    out.push(4);
    out.extend_from_slice(&max_id.to_be_bytes());
    out.push(0);
    out.extend_from_slice(&index);
    out.extend_from_slice(&body);
    let sum = crate::protocol::crc16(&out[8..]);
    out[6] = sum as u8;
    out[7] = (sum >> 8) as u8;
    Ok(out)
}

/// Restores {id: jpeg} from an .icl (vendor files disagree on the count field, so the
/// index is walked until an entry stops looking like a valid image).
pub fn parse(data: &[u8]) -> Result<std::collections::BTreeMap<u16, Vec<u8>>, String> {
    if data.len() < 16 || &data[..6] != MAGIC {
        return Err("not a DGUS_3 ICL".into());
    }
    let declared = u16::from_be_bytes([data[13], data[14]]);
    let mut out = std::collections::BTreeMap::new();
    for id in 0..declared as usize + 2 {
        let at = 16 + 4 * id;
        if at + 4 > data.len() {
            break;
        }
        let off = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
        if off == 0 || off < 16 || off + 10 > data.len() {
            continue;
        }
        let hl = u16::from_be_bytes([data[off + 4], data[off + 5]]) as usize;
        let dl = u32::from_be_bytes([data[off + 6], data[off + 7], data[off + 8], data[off + 9]])
            as usize;
        if off + 10 + hl + dl > data.len() {
            continue;
        }
        out.insert(
            id as u16,
            restore(
                &data[off + 10..off + 10 + hl],
                &data[off + 10 + hl..off + 10 + hl + dl],
            ),
        );
    }
    Ok(out)
}

fn restore(header: &[u8], body: &[u8]) -> Vec<u8> {
    let mut h = header.to_vec();
    if let Some(sos) = h.windows(2).rposition(|w| w == [0xFF, 0xDA]) {
        let stored = ((h[sos + 2] as usize) << 8) | h[sos + 3] as usize;
        let real = 6 + 2 * h[sos + 4] as usize;
        if stored > real {
            h.drain(sos + 2 + real..sos + 2 + stored);
            h[sos + 2] = (real >> 8) as u8;
            h[sos + 3] = real as u8;
        }
    }
    let mut out = h;
    out.extend_from_slice(body);
    if let Some(end) = out.windows(2).rposition(|w| w == [0xFF, 0xD9]) {
        out.truncate(end + 2);
    }
    out
}

/// Encodes an `image::DynamicImage` (resized if needed) into ICL-ready JPEG bytes.
pub fn jpeg_from_image(
    img: &image::DynamicImage,
    size: Option<(u32, u32)>,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let rgb = match size {
        Some((w, h)) => img
            .resize_exact(w, h, image::imageops::FilterType::Triangle)
            .to_rgb8(),
        None => img.to_rgb8(),
    };
    encode_jpeg(&rgb, quality)
}

/// Silences the unused-import warning when the encoder trait is not needed.
#[allow(dead_code)]
fn _assert_trait(_: &dyn ImageEncoder) {}
