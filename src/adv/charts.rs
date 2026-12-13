//! Chart helpers on top of the panel's own widgets.
//!
//! Real-time curves (display type 0x20) are fed with [`push`] - the panel keeps a ring
//! buffer per channel, so a host only pushes samples. Bar charts are drawn with the
//! basic-graphics widget (0x21), whose command list lives at a VP and runs whenever that
//! VP changes.

use crate::{Display, Result, Transport};

/// Fills `box`: CMD 4 (rectangle), one rect, then the terminator.
pub fn clear<T: Transport>(
    dev: &mut Display<T>,
    vp: u16,
    area: [u16; 4],
    colour: u16,
) -> Result<()> {
    // Force a change: writing the same list twice can be a silent no-op.
    dev.write_vp(vp, &[0xFF00])?;
    dev.write_vp(
        vp,
        &[
            0x0004, 1, area[0], area[1], area[2], area[3], colour, 0xFF00,
        ],
    )
}

/// Draws a vertical bar chart inside `area` (`xs, ys, xe, ye`).
///
/// Each bar is one rectangle command; the list is rewritten in small groups so it never
/// exceeds one 0x82 frame. Values outside `0..vmax` are clamped.
pub fn bars<T: Transport>(
    dev: &mut Display<T>,
    vp: u16,
    values: &[i64],
    area: [u16; 4],
    vmax: i64,
    colour: u16,
    background: Option<u16>,
    gap: u16,
) -> Result<()> {
    let [xs, ys, xe, ye] = area;
    if let Some(bg) = background {
        clear(dev, vp, area, bg)?;
    }
    if values.is_empty() {
        return Ok(());
    }
    let width = xe.saturating_sub(xs);
    let slot = (width / values.len() as u16).max(1);
    let height = i64::from(ye.saturating_sub(ys));
    let mut chunk: Vec<u16> = Vec::new();
    for (i, value) in values.iter().enumerate() {
        let v = (*value).clamp(0, vmax.max(0));
        let h = if vmax != 0 { v * height / vmax } else { 0 };
        let x0 = xs + i as u16 * slot + gap / 2;
        let end = xe.min(xs + (i as u16 + 1) * slot);
        let x1 = end.saturating_sub(gap / 2).saturating_sub(1);
        let y0 = (i64::from(ye) - h) as u16;
        let rect = [0x0004, 1, x0, y0, x1, ye.saturating_sub(1), colour];
        // 7 words per bar; 100 words keeps the command list inside one frame.
        if chunk.len() + rect.len() + 1 > 100 {
            chunk.push(0xFF00);
            dev.write_vp(vp, &chunk)?;
            chunk.clear();
        }
        chunk.extend_from_slice(&rect);
    }
    if !chunk.is_empty() {
        chunk.push(0xFF00);
        dev.write_vp(vp, &chunk)?;
    }
    Ok(())
}

/// Pushes one sample (or a run) to a curve channel; channels are 0..7.
pub fn push<T: Transport>(dev: &mut Display<T>, channel: u8, values: &[u16]) -> Result<()> {
    dev.write_curve(1 << (channel & 7), values)
}
