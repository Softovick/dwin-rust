//! Panel client: variable access, system registers, events and flash downloads.

use alloc::vec::Vec;
use core::fmt;

use crate::protocol::*;
use crate::Transport;

/// Result alias.
pub type Result<T> = core::result::Result<T, Error>;

/// Errors returned by the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// No reply within the deadline.
    Timeout,
    /// The panel answered with something malformed or negative.
    Protocol,
    /// The transport failed (opaque code from the caller's implementation).
    Transport(i32),
    /// Argument out of range.
    Invalid,
    /// The panel is still writing flash (VP 0x00AA reports 0x5Axx).
    Busy,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Timeout => write!(f, "dwin: timeout waiting for reply"),
            Error::Protocol => write!(f, "dwin: protocol error"),
            Error::Transport(c) => write!(f, "dwin: transport error ({})", c),
            Error::Invalid => write!(f, "dwin: invalid argument"),
            Error::Busy => write!(f, "dwin: flash is busy; power-cycle the panel and retry"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// An unsolicited frame pushed by the panel (variable auto-upload).
#[derive(Debug, Clone)]
pub struct Event {
    pub vp: u16,
    pub words: Vec<u16>,
}

impl Event {
    /// True when the frame carries raw touch data (VP 0x0016).
    pub fn is_touch(&self) -> bool {
        self.vp == VP_TP_STATUS
    }

    /// Touch state, if this is a touch event.
    pub fn touch_state(&self) -> Option<(u8, u16, u16)> {
        if !self.is_touch() || self.words.len() < 3 {
            return None;
        }
        Some(((self.words[0] & 0xFF) as u8, self.words[1], self.words[2]))
    }
}

/// A connected panel.
pub struct Display<T: Transport> {
    transport: T,
    buf: Vec<u8>,
    inbox: Vec<Event>,
    /// Reply deadline in transport polls (caller's `read` defines the granularity).
    pub max_polls: usize,
    pub crc: bool,
    pub retries: usize,
}

impl<T: Transport> Display<T> {
    /// Wraps a transport.
    pub fn new(transport: T) -> Self {
        Display {
            transport,
            buf: Vec::with_capacity(512),
            inbox: Vec::new(),
            max_polls: 50,
            crc: false,
            retries: 2,
        }
    }

    /// Mutable access to the transport (e.g. to change the baud rate).
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    fn send(&mut self, cmd: u8, payload: &[u8]) -> Result<()> {
        let frame = FrameBuf::new(cmd, payload, self.crc);
        self.transport.write(frame.as_slice())
    }

    fn dispatch(&mut self, cmd: u8, payload: &[u8]) {
        if cmd != CMD_READ_VP || payload.len() < 3 {
            return;
        }
        let vp = ((payload[0] as u16) << 8) | payload[1] as u16;
        let mut words = alloc::vec![0u16; (payload.len() - 3) / 2];
        let n = bytes_to_words(&payload[3..], &mut words);
        words.truncate(n);
        self.inbox.push(Event { vp, words });
    }

    /// Sends a command and returns the reply payload of the matching VP (if any).
    pub fn transact(&mut self, cmd: u8, payload: &[u8], want_vp: Option<u16>) -> Result<Vec<u8>> {
        let mut last = Error::Timeout;
        for attempt in 0..=self.retries {
            match self.transact_once(cmd, payload, want_vp) {
                Ok(v) => return Ok(v),
                Err(e) => {
                    last = e;
                    if !matches!(e, Error::Timeout) || attempt == self.retries {
                        break;
                    }
                    self.buf.clear();
                }
            }
        }
        Err(last)
    }

    fn transact_once(&mut self, cmd: u8, payload: &[u8], want_vp: Option<u16>) -> Result<Vec<u8>> {
        self.send(cmd, payload)?;
        let mut polls = 0;
        let mut scratch = [0u8; 256];
        loop {
            if let Some(d) = decode_frame(&self.buf) {
                let cmd_got = d.cmd;
                let body = d.payload.to_vec();
                let consumed = d.consumed;
                self.buf.drain(..consumed);
                if cmd_got == cmd {
                    let matches = match (want_vp, body.len() >= 2) {
                        (None, _) => true,
                        (Some(vp), true) => ((body[0] as u16) << 8 | body[1] as u16) == vp,
                        (Some(_), false) => false,
                    };
                    if matches {
                        return Ok(body);
                    }
                }
                self.dispatch(cmd_got, &body);
                continue;
            }
            if polls >= self.max_polls {
                return Err(Error::Timeout);
            }
            let n = self.transport.read(&mut scratch)?;
            if n > 0 {
                self.buf.extend_from_slice(&scratch[..n]);
            } else {
                polls += 1;
            }
        }
    }

    /// Reads `words` 16-bit values starting at `vp`.
    pub fn read_vp(&mut self, vp: u16, words: usize) -> Result<Vec<u16>> {
        if words == 0 {
            return Err(Error::Invalid);
        }
        let mut out = Vec::with_capacity(words);
        let mut vp = vp;
        let mut left = words;
        while left > 0 {
            let n = core::cmp::min(left, MAX_READ_WORDS);
            let req = [(vp >> 8) as u8, vp as u8, n as u8];
            let reply = self.transact(CMD_READ_VP, &req, Some(vp))?;
            let mut words_buf = alloc::vec![0u16; (reply.len() - 3) / 2];
            let got = bytes_to_words(&reply[3..], &mut words_buf);
            words_buf.truncate(got);
            out.extend_from_slice(&words_buf);
            vp = vp.wrapping_add(n as u16);
            left -= n;
        }
        Ok(out)
    }

    /// Writes `words` starting at `vp`, splitting long blocks across frames.
    pub fn write_vp(&mut self, vp: u16, words: &[u16]) -> Result<()> {
        for (i, chunk) in words.chunks(MAX_WRITE_WORDS).enumerate() {
            let addr = vp.wrapping_add((i * MAX_WRITE_WORDS) as u16);
            let mut payload = Vec::with_capacity(2 + 2 * chunk.len());
            payload.push((addr >> 8) as u8);
            payload.push(addr as u8);
            for w in chunk {
                payload.push((w >> 8) as u8);
                payload.push(*w as u8);
            }
            let reply = self.transact(CMD_WRITE_VP, &payload, None)?;
            if reply.len() < 2 || reply[0] != ACK[0] || reply[1] != ACK[1] {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }

    /// Reads raw bytes from variable memory.
    pub fn read_bytes(&mut self, vp: u16, n: usize) -> Result<Vec<u8>> {
        let words = self.read_vp(vp, (n + 1) / 2)?;
        let mut out = Vec::with_capacity(words.len() * 2);
        for w in words {
            out.push((w >> 8) as u8);
            out.push(w as u8);
        }
        out.truncate(n);
        Ok(out)
    }

    /// Writes `text` as a CP1251 string field of `width` words.
    ///
    /// Encoding happens here rather than in the caller: writing UTF-8 into a CP1251 VP is
    /// the usual cause of Cyrillic garbage. The last byte stays NUL to terminate the string.
    pub fn write_text(&mut self, vp: u16, text: &str, width: usize) -> Result<()> {
        if width == 0 {
            return Ok(());
        }
        let bytes = crate::encoding::cp1251(text);
        let mut buf = alloc::vec![0u8; width * 2];
        let n = bytes.len().min(width * 2 - 1);
        buf[..n].copy_from_slice(&bytes[..n]);
        let mut words = alloc::vec![0u16; width];
        let n = bytes_to_words(&buf, &mut words);
        words.truncate(n);
        self.write_vp(vp, &words)
    }

    /// Writes raw bytes (odd length is padded).
    pub fn write_bytes(&mut self, vp: u16, data: &[u8]) -> Result<()> {
        let mut padded = data.to_vec();
        if padded.len() % 2 == 1 {
            padded.push(0);
        }
        let mut words = alloc::vec![0u16; padded.len() / 2];
        let n = bytes_to_words(&padded, &mut words);
        words.truncate(n);
        self.write_vp(vp, &words)
    }

    /// Pushes samples into the curve buffers (VP 0x1000-0x4FFF), splitting long runs.
    pub fn write_curve(&mut self, ch_mask: u8, values: &[u16]) -> Result<()> {
        // ch_mask is a bitmask of channels (0x01 = channel 0), not an index.
        for chunk in values.chunks(MAX_CURVE_WORDS) {
            let mut payload = Vec::with_capacity(1 + 2 * chunk.len());
            payload.push(ch_mask);
            for v in chunk {
                payload.push((v >> 8) as u8);
                payload.push(*v as u8);
            }
            let reply = self.transact(CMD_WRITE_CURVE, &payload, None)?;
            if reply.len() < 2 || reply[0] != ACK[0] || reply[1] != ACK[1] {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }

    /// Firmware versions from VP 0x000E: (ctp, gui, os).
    pub fn version(&mut self) -> Result<(u8, u8, u8)> {
        let w = self.read_vp(VP_CTP_VERSION, 2)?;
        Ok((w[0] as u8, (w[1] >> 8) as u8, w[1] as u8))
    }

    /// Panel size from VP 0x007A/0x007B.
    pub fn resolution(&mut self) -> Result<(u16, u16)> {
        let w = self.read_vp(VP_LCD_HOR, 2)?;
        Ok((w[0], w[1]))
    }

    /// Page currently displayed.
    pub fn page(&mut self) -> Result<u16> {
        Ok(self.read_vp(VP_PAGE_NOW, 1)?[0])
    }

    /// Switches to `page`. The runtime command carries the id in one byte.
    pub fn set_page(&mut self, page: u16) -> Result<()> {
        if page > 255 {
            return Err(Error::Invalid);
        }
        self.write_vp(VP_PAGE_SET, &[PAGE_SET_MAGIC, page])
    }

    /// Selects the background image library before showing a page that lives in it.
    ///
    /// VP 0x00DE is armed with 0x5A00, VP 0x00DF carries the file id (32, 33, ...).
    pub fn set_background_icl(&mut self, icl: u8) -> Result<()> {
        self.write_vp(VP_BG_ICL_SWITCH, &[0x5A00])?;
        self.write_vp(VP_BG_ICL, &[u16::from(icl)])
    }

    /// Switches the background library when needed, then the page.
    pub fn show_page(&mut self, page: u16, icl: Option<u8>) -> Result<()> {
        if let Some(icl) = icl {
            self.set_background_icl(icl)?;
        }
        self.set_page(page)
    }

    /// Shows the compiler's update page and fills its title/progress VPs.
    ///
    /// The page is generated from text widgets only, so it keeps rendering while the
    /// image libraries are rewritten. Call it after the full 14.bin is live (after reset).
    pub fn show_notice(
        &mut self,
        page: u16,
        progress_vp: Option<u16>,
        clear_vp: Option<u16>,
        clear_words: Option<&[u16; 8]>,
        lines: &[(u16, Vec<u8>)],
    ) -> Result<()> {
        self.set_page(page)?;
        self.transport.delay_ms(350);
        // A command sent while the panel is still booting can be lost; one retry makes the
        // early notice reliable after reset.
        if self.page()? != page {
            self.set_page(page)?;
            self.transport.delay_ms(350);
        }
        if let (Some(vp), Some(words)) = (clear_vp, clear_words) {
            // A graphics widget repaints on a VP change; an identical list can be a no-op.
            self.write_vp(vp, &[0xFF00])?;
            self.write_vp(vp, words)?;
        }
        for (vp, data) in lines {
            let mut bytes = data.clone();
            if bytes.len() % 2 == 1 {
                bytes.push(0);
            }
            let mut words = alloc::vec![0u16; bytes.len() / 2];
            let n = bytes_to_words(&bytes, &mut words);
            self.write_vp(*vp, &words[..n])?;
        }
        if let Some(vp) = progress_vp {
            self.write_vp(vp, &[0])?;
        }
        Ok(())
    }

    /// Shows the "updating" page before touching flash.
    ///
    /// With a `progress_vp` the GUI keeps running so the page can display a percentage
    /// (each block pauses it through the delay field); without one the GUI is frozen on
    /// the notice, the safest state while the image library is replaced.
    pub fn begin_update(&mut self, page: Option<u16>, progress_vp: Option<u16>) -> Result<()> {
        if let Some(page) = page {
            self.set_page(page)?;
            self.transport.delay_ms(350);
            if let Some(vp) = progress_vp {
                self.write_vp(vp, &[0])?;
            }
        }
        if progress_vp.is_none() {
            self.stop_refresh()?;
            self.transport.delay_ms(2000);
        }
        Ok(())
    }

    /// Reboots into the freshly written project.
    pub fn end_update(&mut self) -> Result<()> {
        self.reset()
    }

    /// Writes several files to flash, showing the notice and reporting progress.
    /// Image libraries (slot >= 32) go last.
    pub fn upload_files(
        &mut self,
        files: &[(u16, Vec<u8>)],
        delay_ms: u16,
        notice_page: Option<u16>,
        progress_vp: Option<u16>,
    ) -> Result<Vec<u16>> {
        let mut items: Vec<&(u16, Vec<u8>)> = files.iter().collect();
        items.sort_by_key(|(slot, _)| (*slot >= 32, *slot));
        self.begin_update(notice_page, progress_vp)?;
        let total = items.iter().map(|(_, d)| d.len()).sum::<usize>().max(1);
        let mut done = 0usize;
        let mut written = Vec::with_capacity(items.len());
        for (slot, data) in items {
            self.upload_slot(*slot, data, delay_ms)?;
            done += data.len();
            if let Some(vp) = progress_vp {
                let pct = core::cmp::min(100, (100 * done / total) as u16);
                self.write_vp(vp, &[pct])?;
            }
            written.push(*slot);
        }
        Ok(written)
    }

    /// Asks the panel to reboot (soft reset; ignored while a flash write is wedged).
    pub fn reset(&mut self) -> Result<()> {
        self.write_vp(VP_RESET, &RESET_MAGIC)
    }

    /// Current backlight percentage.
    pub fn brightness(&mut self) -> Result<u8> {
        Ok((self.read_vp(VP_LED_NOW, 1)?[0] & 0xFF) as u8)
    }

    /// Sets the backlight 0-100 %.
    pub fn set_brightness(&mut self, pct: u8) -> Result<()> {
        let p = core::cmp::min(pct, 100) as u16;
        self.write_vp(VP_LED_CFG, &[(p << 8) | p])
    }

    /// Clock from VP 0x0010.
    pub fn rtc(&mut self) -> Result<[u8; 7]> {
        let w = self.read_vp(VP_RTC, 4)?;
        Ok([
            (w[0] >> 8) as u8,
            w[0] as u8,
            (w[1] >> 8) as u8,
            w[1] as u8,
            (w[2] >> 8) as u8,
            w[2] as u8,
            (w[3] >> 8) as u8,
        ])
    }

    /// Writes the clock: year (0-99), month, day, weekday, hour, minute, second.
    pub fn set_rtc(&mut self, t: [u8; 7]) -> Result<()> {
        let data = [t[0], t[1], t[2], t[3], t[4], t[5], t[6], 0];
        let mut words = [0u16; 4];
        let n = bytes_to_words(&data, &mut words);
        self.write_vp(VP_RTC, &words[..n])
    }

    /// Toggles the display's variable-change push (VP 0x0080 bit .4).
    pub fn set_auto_upload(&mut self, on: bool) -> Result<()> {
        let w = self.read_vp(VP_SYSTEM_CFG, 2)?;
        let mut d0 = (w[1] & 0xFF) as u8;
        if on {
            d0 |= 0x10;
        } else {
            d0 &= !0x10;
        }
        self.write_vp(
            VP_SYSTEM_CFG,
            &[0x5A00 | (w[0] & 0xFF), (w[1] & 0xFF00) | d0 as u16],
        )
    }

    /// Polls the raw touch state: (updated, state, x, y).
    pub fn touch_status(&mut self) -> Result<(bool, u8, u16, u16)> {
        let w = self.read_vp(VP_TP_STATUS, 3)?;
        Ok((
            (w[0] >> 8) as u8 == TOUCH_UPDATED,
            (w[0] & 0xFF) as u8,
            w[1],
            w[2],
        ))
    }

    /// Collects frames that already arrived (up to `polls` empty reads).
    pub fn poll_events(&mut self, polls: usize) -> Result<Vec<Event>> {
        let mut scratch = [0u8; 256];
        for _ in 0..polls {
            if let Some(d) = decode_frame(&self.buf) {
                let (cmd, consumed) = (d.cmd, d.consumed);
                let body = d.payload.to_vec();
                self.buf.drain(..consumed);
                self.dispatch(cmd, &body);
                continue;
            }
            let n = self.transport.read(&mut scratch)?;
            if n == 0 {
                break;
            }
            self.buf.extend_from_slice(&scratch[..n]);
        }
        Ok(core::mem::take(&mut self.inbox))
    }
}

/// External flash geometry: 32 KiB blocks, 256 KiB slots.
pub const FLASH_BLOCK: usize = 32 * 1024;
pub const FLASH_SLOT: usize = 256 * 1024;
pub const STAGING_VP: u16 = 0x8000;
/// Delay the panel keeps the GUI paused per block. Hardware runs hang with the vendor
/// 6000 ms value; 20 ms passes reliably and matches the 20 s block wait below.
pub const DEFAULT_BLOCK_DELAY_MS: u16 = 20;
/// Per-block flash write deadline.
pub const FLASH_WAIT_MS: u32 = 20_000;

impl<T: Transport> Display<T> {
    /// Freezes the GUI (VP 0x00FC) before touching flash.
    pub fn stop_refresh(&mut self) -> Result<()> {
        self.write_vp(VP_STOP_REFRESH, &[0x55AA, 0x5AA5])
    }

    fn flash_busy(&mut self) -> Result<bool> {
        Ok((self.read_vp(VP_EXTERNAL_FLASH, 1)?[0] >> 8) as u8 == 0x5A)
    }

    /// Refuses to start if the panel still reports a flash operation in progress.
    pub fn wait_idle(&mut self) -> Result<()> {
        if self.flash_busy()? {
            return Err(Error::Busy);
        }
        Ok(())
    }

    fn wait_flash(&mut self, what: &str) -> Result<()> {
        self.transport.delay_ms(20);
        for _ in 0..(FLASH_WAIT_MS / 20) {
            if !self.flash_busy()? {
                return Ok(());
            }
            self.transport.delay_ms(20);
        }
        let _ = what;
        Err(Error::Timeout)
    }

    /// Polls VP 0x000F until the panel answers after a reset.
    ///
    /// Commands sent while the kernel is booting are lost, so an update waits for a real
    /// reply instead of assuming the reboot happened.
    pub fn wait_ready(&mut self, timeout_ms: u32) -> Result<bool> {
        let attempts = (timeout_ms / 20).max(1);
        for i in 0..attempts {
            if self.read_vp(VP_VERSION, 1).is_ok() {
                return Ok(true);
            }
            if i + 1 < attempts {
                self.transport.delay_ms(20);
            }
        }
        Ok(false)
    }

    /// Copies data into variable memory in frame-sized chunks.
    pub fn stage(&mut self, vp: u16, data: &[u8]) -> Result<()> {
        const STEP: usize = 240;
        let mut off = 0;
        while off < data.len() {
            let end = core::cmp::min(off + STEP, data.len());
            let mut chunk = Vec::with_capacity(STEP + 1);
            chunk.extend_from_slice(&data[off..end]);
            if chunk.len() % 2 == 1 {
                chunk.push(0);
            }
            let mut words = alloc::vec![0u16; chunk.len() / 2];
            let n = bytes_to_words(&chunk, &mut words);
            self.write_vp(vp.wrapping_add((off / 2) as u16), &words[..n])?;
            off = end;
        }
        Ok(())
    }

    /// Writes up to 32 KiB into external flash block `block`.
    pub fn flash_write_block(&mut self, block: u16, data: &[u8], delay_ms: u16) -> Result<()> {
        if data.len() > FLASH_BLOCK {
            return Err(Error::Invalid);
        }
        let mut padded = alloc::vec![0xFFu8; FLASH_BLOCK];
        padded[..data.len()].copy_from_slice(data);
        self.stage(STAGING_VP, &padded)?;
        self.write_vp(
            VP_EXTERNAL_FLASH,
            &[0x5A02, block, STAGING_VP, delay_ms, 0, 0],
        )?;
        self.wait_flash("flash block write")
    }

    /// Writes a file into its 256 KiB slot (13 touch, 14 display, 22 init, ICL ids).
    pub fn upload_slot(&mut self, slot: u16, data: &[u8], delay_ms: u16) -> Result<()> {
        let blocks = (data.len() + FLASH_BLOCK - 1) / FLASH_BLOCK;
        for i in 0..blocks {
            let start = i * FLASH_BLOCK;
            let end = core::cmp::min(start + FLASH_BLOCK, data.len());
            self.flash_write_block(slot * 8 + i as u16, &data[start..end], delay_ms)?;
        }
        Ok(())
    }

    /// Reads external flash back (slots >= 16 only).
    pub fn flash_read(&mut self, slot: u16, offset: usize, nbytes: usize) -> Result<Vec<u8>> {
        if slot < 16 || offset % 2 != 0 || nbytes % 2 != 0 {
            return Err(Error::Invalid);
        }
        let mut out = Vec::with_capacity(nbytes);
        let step = 0x4000;
        let mut off = offset;
        while off < offset + nbytes {
            let n = core::cmp::min(step, offset + nbytes - off) / 2;
            let w = off / 2;
            self.write_vp(
                VP_EXTERNAL_FLASH,
                &[
                    0x5A01,
                    (slot << 8) | ((w >> 16) as u16 & 0xFF),
                    (w & 0xFFFF) as u16,
                    STAGING_VP,
                    n as u16,
                    0,
                ],
            )?;
            // Readback reports no busy flag; the kernel needs ~4 KB/ms to copy the block.
            self.transport.delay_ms(20 + (n as u32 * 2 / 1024) * 4);
            let words = self.read_vp(STAGING_VP, n)?;
            for wv in words {
                out.push((wv >> 8) as u8);
                out.push(wv as u8);
            }
            off += n * 2;
        }
        Ok(out)
    }
}
