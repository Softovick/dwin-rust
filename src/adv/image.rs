//! Image preparation for DWIN icon/background libraries.
//!
//! The panel stores baseline JPEGs in a `DGUS_3` container. This module turns a PNG or
//! JPEG into a JPEG that fits the T5L decoder: quality is stepped down first, then (for
//! icons only) the raster is shrunk. The caller also checks the 256 KiB flash slot.

use image::DynamicImage;

use super::icl::{self, JPEG_LIMIT_T5L1, JPEG_LIMIT_T5L2};

/// T5L1/T5L2 per-image limits.
pub fn limit_for(name: &str) -> Result<usize, String> {
    match name.to_lowercase().as_str() {
        "t5l1" => Ok(JPEG_LIMIT_T5L1),
        "t5l2" => Ok(JPEG_LIMIT_T5L2),
        other => Err(format!("unknown image limit {:?}; use t5l1 or t5l2", other)),
    }
}

/// Encodes `img` as baseline JPEG and, if needed, steps quality down to fit.
///
/// `allow_shrink` is off for backgrounds (they must stay at the canvas size) and on for
/// icons. The caller gets a clear error instead of an image the panel will reject.
pub fn encode_optimised(
    img: &DynamicImage,
    quality: u8,
    max_bytes: usize,
    min_quality: u8,
    allow_shrink: bool,
) -> Result<Vec<u8>, String> {
    let mut rgb = img.to_rgb8();
    let mut q = quality.clamp(1, 100);
    let floor = min_quality.clamp(1, q);
    loop {
        let data = icl::encode_jpeg(&rgb, q)?;
        if data.len() <= max_bytes {
            return Ok(data);
        }
        if q > floor {
            q = floor.max(q.saturating_sub(5));
            continue;
        }
        if !allow_shrink {
            return Err(format!(
                "JPEG is {} bytes at quality {}, limit {}; lower jpeg_quality, shrink the \
                 art or use image_limit: t5l2",
                data.len(),
                q,
                max_bytes
            ));
        }
        let (w, h) = rgb.dimensions();
        if w <= 16 || h <= 16 {
            return Err(format!(
                "JPEG still {} bytes at {}x{}, limit {}",
                data.len(),
                w,
                h,
                max_bytes
            ));
        }
        let nw = ((w as f64 * 0.9) as u32).max(1);
        let nh = ((h as f64 * 0.9) as u32).max(1);
        rgb = image::imageops::resize(&rgb, nw, nh, image::imageops::FilterType::Triangle);
        q = quality.clamp(1, 100);
    }
}

/// Opens an image, optionally resizing it to `size` (width, height).
pub fn load(path: &std::path::Path, size: Option<(u32, u32)>) -> Result<DynamicImage, String> {
    let img = image::open(path).map_err(|e| format!("{}: {}", path.display(), e))?;
    match size {
        Some((w, h)) if img.width() != w || img.height() != h => {
            Ok(img.resize_exact(w, h, image::imageops::FilterType::Triangle))
        }
        _ => Ok(img),
    }
}
