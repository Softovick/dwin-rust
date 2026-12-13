//! Dump the panel's image libraries to files (slots 16..63).
//!
//!     cargo run --example flash_backup -- /dev/ttyUSB0 out/

use dwin::client::FLASH_SLOT;
use dwin::serial_transport::SerialTransport;
use dwin::Display;
use std::path::Path;

fn main() {
    let port = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/dev/ttyUSB0".into());
    let out = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "flash_backup".into());
    let t = SerialTransport::open(&port, 115200).expect("open port");
    let mut d = Display::new(t);
    d.max_polls = 100;
    let dir = Path::new(&out);
    std::fs::create_dir_all(dir).expect("mkdir");

    for slot in 16..64u16 {
        let data = match d.flash_read(slot, 0, FLASH_SLOT) {
            Ok(data) => data,
            Err(e) => {
                eprintln!("slot {:#04x}: {}", slot, e);
                continue;
            }
        };
        if data.iter().all(|b| *b == 0 || *b == 0xFF) {
            continue;
        }
        let path = dir.join(format!("slot_{:02x}.bin", slot));
        std::fs::write(&path, &data).expect("write");
        println!("{} ({} bytes)", path.display(), data.len());
    }
}
