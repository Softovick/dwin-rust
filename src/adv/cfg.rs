//! T5LCFG*.CFG byte map (docs/data-formats.md §6).

pub const MAGIC: &[u8; 5] = b"T5LC1";

/// Mutable byte map of a T5LCFG file.
pub struct Cfg {
    pub buf: Vec<u8>,
}

impl Cfg {
    /// Starts from a vendor CFG or from factory defaults.
    pub fn new(base: Option<&[u8]>, size: usize) -> Result<Cfg, String> {
        match base {
            Some(b) => {
                if b.len() < 5 || &b[..5] != MAGIC {
                    return Err("not a T5L CFG".into());
                }
                let mut buf = b.to_vec();
                if buf.len() < size {
                    buf.resize(size, 0);
                }
                Ok(Cfg { buf })
            }
            None => {
                let mut buf = vec![0u8; size];
                buf[..5].copy_from_slice(MAGIC);
                buf[0x27] = 0x5A; // buzzer enable
                buf[0x28] = 0x6E;
                buf[0x29..0x2B].copy_from_slice(&0x0BB8u16.to_be_bytes());
                buf[0x2B..0x2D].copy_from_slice(&0x00F0u16.to_be_bytes());
                buf[0x2D] = 0x0A;
                Ok(Cfg { buf })
            }
        }
    }

    /// Byte 0x05: application flags and display direction.
    #[allow(clippy::too_many_arguments)]
    pub fn flags(
        &mut self,
        crc: bool,
        music: bool,
        load_22: bool,
        auto_upload: bool,
        touch_sound: bool,
        standby: bool,
        direction: u16,
    ) -> &mut Cfg {
        let mut v = 0u8;
        if crc {
            v |= 0x80;
        }
        if music {
            v |= 0x40;
        }
        if load_22 {
            v |= 0x20;
        }
        if auto_upload {
            v |= 0x10;
        }
        if touch_sound {
            v |= 0x08;
        }
        if standby {
            v |= 0x04;
        }
        v |= (direction_code(direction) & 3) as u8;
        self.buf[0x05] = v;
        self
    }

    /// Byte 0x08: background image library id.
    pub fn background_icl(&mut self, id: u8) -> &mut Cfg {
        self.buf[0x08] = id;
        self
    }

    /// Bytes 0x0A..0x0C: baud divisor.
    pub fn baud(&mut self, rate: u32) -> Result<&mut Cfg, String> {
        let v: u16 = match rate {
            9600 => 0x0150,
            19200 => 0x00A8,
            38400 => 0x0054,
            57600 => 0x0038,
            115200 => 0x001C,
            _ => return Err(format!("unsupported baud rate {}", rate)),
        };
        self.buf[0x0A..0x0C].copy_from_slice(&v.to_be_bytes());
        Ok(self)
    }

    /// Bytes 0x0C..0x10: normal/standby brightness and wake-up time.
    pub fn backlight(&mut self, on: u8, off: u8, wake_10ms: u16) -> &mut Cfg {
        self.buf[0x0C] = on.min(100);
        self.buf[0x0D] = off.min(100);
        self.buf[0x0E..0x10].copy_from_slice(&wake_10ms.to_be_bytes());
        self
    }

    /// Bytes 0x2E/0x2F: power-on init file id.
    pub fn init_file(&mut self, id: u8) -> &mut Cfg {
        self.buf[0x2E] = 0x5A;
        self.buf[0x2F] = id;
        self
    }

    /// File contents truncated to `size`.
    pub fn bytes(&self, size: usize) -> Vec<u8> {
        self.buf[..size.min(self.buf.len())].to_vec()
    }
}

fn direction_code(deg: u16) -> u16 {
    match deg {
        90 => 1,
        180 => 2,
        270 => 3,
        _ => 0,
    }
}
