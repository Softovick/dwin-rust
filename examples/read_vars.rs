//! Read and write variable memory on a live panel.
//!
//!     cargo run --example read_vars -- /dev/ttyUSB0

use dwin::serial_transport::SerialTransport;
use dwin::Display;

fn main() {
    let port = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/dev/ttyUSB0".into());
    let t = SerialTransport::open(&port, 115200).expect("open port");
    let mut d = Display::new(t);

    let (ctp, gui, os) = d.version().expect("version");
    let (w, h) = d.resolution().expect("resolution");
    println!(
        "GUI V{:02X} OS V{:02X} CTP V{:02X}, panel {}x{}",
        gui, os, ctp, w, h
    );

    const SCRATCH: u16 = 0x7000;
    d.write_vp(SCRATCH, &[0x1234]).expect("write");
    println!(
        "0x{:04X} = 0x{:04X}",
        SCRATCH,
        d.read_vp(SCRATCH, 1).expect("read")[0]
    );

    d.write_bytes(SCRATCH, b"HELLO").expect("write text");
    let text = dwin::codec::words_to_text(&d.read_vp(SCRATCH, 3).expect("read"));
    println!("text: {:?}", text);
}
