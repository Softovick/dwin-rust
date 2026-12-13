//! Core protocol tests: framing, CRC and variable access against a fake panel.

use dwin::protocol::decode_frame;
use dwin::{Display, Event, Transport};

struct Fake {
    mem: Vec<u16>,
    out: Vec<u8>,
}

impl Fake {
    fn new(words: usize) -> Fake {
        Fake {
            mem: vec![0; words],
            out: Vec::new(),
        }
    }
}

impl Transport for Fake {
    fn write(&mut self, data: &[u8]) -> dwin::Result<()> {
        let mut buf = data.to_vec();
        loop {
            let Some(decoded) = dwin::protocol::decode_frame(&buf) else {
                break;
            };
            let cmd = decoded.cmd;
            let payload = decoded.payload.to_vec();
            let consumed = decoded.consumed;
            buf.drain(..consumed);
            match cmd {
                dwin::protocol::CMD_WRITE_VP => {
                    let vp = ((payload[0] as usize) << 8) | payload[1] as usize;
                    let mut words = vec![0u16; (payload.len() - 2) / 2];
                    let n = dwin::protocol::bytes_to_words(&payload[2..], &mut words);
                    self.mem[vp..vp + n].copy_from_slice(&words[..n]);
                    self.out.extend_from_slice(
                        &dwin::protocol::FrameBuf::new(dwin::protocol::CMD_WRITE_VP, b"OK", false)
                            .as_slice(),
                    );
                }
                dwin::protocol::CMD_READ_VP => {
                    let vp = ((payload[0] as usize) << 8) | payload[1] as usize;
                    let n = payload[2] as usize;
                    let mut body = vec![payload[0], payload[1], payload[2]];
                    let mut bytes = vec![0u8; n * 2];
                    dwin::protocol::words_to_bytes(&self.mem[vp..vp + n], &mut bytes);
                    body.extend_from_slice(&bytes);
                    self.out.extend_from_slice(
                        &dwin::protocol::FrameBuf::new(dwin::protocol::CMD_READ_VP, &body, false)
                            .as_slice(),
                    );
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8]) -> dwin::Result<usize> {
        let n = buf.len().min(self.out.len());
        buf[..n].copy_from_slice(&self.out[..n]);
        self.out.drain(..n);
        Ok(n)
    }
}

#[test]
fn crc_matches_the_manual() {
    // Examples from the T5L DGUS II guide section 4.1.
    assert_eq!(dwin::protocol::crc16(&[0x83, 0x00, 0x0F, 0x01]), 0x90ED);
    assert_eq!(
        dwin::protocol::crc16(&[0x82, 0x10, 0x00, 0x31, 0x32]),
        0x9BCC
    );
}

#[test]
fn builds_a_read_frame() {
    let f = dwin::protocol::FrameBuf::new(0x83, &[0x00, 0x0F, 0x01], false);
    assert_eq!(f.as_slice(), &[0x5A, 0xA5, 0x04, 0x83, 0x00, 0x0F, 0x01]);
}

#[test]
fn builds_a_frame_with_crc() {
    let f = dwin::protocol::FrameBuf::new(0x83, &[0x00, 0x0F, 0x01], true);
    assert_eq!(
        f.as_slice(),
        &[0x5A, 0xA5, 0x06, 0x83, 0x00, 0x0F, 0x01, 0xED, 0x90]
    );
}

#[test]
fn decodes_after_garbage() {
    let mut buf = vec![0x00, 0x13];
    buf.extend_from_slice(&dwin::protocol::FrameBuf::new(0x82, b"OK", false).as_slice());
    let d = dwin::protocol::decode_frame(&buf).expect("frame");
    assert_eq!(d.cmd, 0x82);
    assert_eq!(d.payload, b"OK");
    assert_eq!(d.consumed, 2 + 6);
}

#[test]
fn reads_and_writes_variables() {
    let mut d = Display::new(Fake::new(0x3000));
    assert_eq!(d.read_vp(0x1000, 1).unwrap(), vec![0]);
    d.write_vp(0x1000, &[1, 2, 3]).unwrap();
    assert_eq!(d.read_vp(0x1000, 3).unwrap(), vec![1, 2, 3]);
    d.write_bytes(0x2000, b"\xde\xad\xbe\xef").unwrap();
    assert_eq!(d.read_bytes(0x2000, 4).unwrap(), b"\xde\xad\xbe\xef");
}

#[test]
fn write_text_encodes_cp1251_and_terminates() {
    let mut d = Display::new(Fake::new(0x1000));
    // "Привет" is 6 CP1251 bytes; width 3 keeps 5 and NUL-terminates the pair.
    d.write_text(0x100, "Привет", 3).unwrap();
    assert_eq!(d.read_vp(0x100, 3).unwrap(), vec![0xCFF0, 0xE8E2, 0xE500]);
    d.write_text(0x110, "ok", 3).unwrap();
    assert_eq!(d.read_vp(0x110, 3).unwrap(), vec![0x6F6B, 0, 0]);
}

#[test]
fn splits_long_reads() {
    let mut d = Display::new(Fake::new(0x1000));
    let data: Vec<u16> = (0..300).collect();
    d.write_vp(0x100, &data[..119]).unwrap();
    d.write_vp(0x100 + 119, &data[119..238]).unwrap();
    d.write_vp(0x100 + 238, &data[238..]).unwrap();
    assert_eq!(d.read_vp(0x100, 300).unwrap(), data);
}

#[test]
fn event_type_helpers() {
    let ev = Event {
        vp: dwin::protocol::VP_TP_STATUS,
        words: vec![0x5A02, 0x0100, 0x0064],
    };
    assert!(ev.is_touch());
    assert_eq!(ev.touch_state(), Some((2, 0x0100, 0x0064)));
}

#[test]
fn decode_waits_for_a_split_header() {
    // A UART read can end right after 0x5A; the tail must not swallow the next frame.
    let reply = [0x5A, 0xA5, 0x03, 0x84, 0x4F, 0x4B];
    assert!(decode_frame(&reply[..1]).is_none());
    assert!(decode_frame(&reply[1..]).is_none());
    let mut buf = vec![0x00, 0x5A];
    buf.extend_from_slice(&reply);
    let d = decode_frame(&buf).expect("resync");
    assert_eq!(d.cmd, 0x84);
    assert_eq!(d.payload, b"OK");
    assert_eq!(d.consumed, buf.len());
}
