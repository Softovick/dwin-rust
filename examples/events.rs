//! Print events the panel pushes: variable auto-upload and touch coordinates.
//!
//!     cargo run --example events -- /dev/ttyUSB0 30

use dwin::serial_transport::SerialTransport;
use dwin::Display;
use std::time::{Duration, Instant};

fn main() {
    let port = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/dev/ttyUSB0".into());
    let secs: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let t = SerialTransport::open(&port, 115200).expect("open port");
    let mut d = Display::new(t);
    d.max_polls = 100;

    d.set_auto_upload(true).expect("auto upload");
    println!("listening {} s; touch the panel", secs);
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        for ev in d.poll_events(20).expect("poll") {
            match ev.touch_state() {
                Some((state, x, y)) => println!("touch state={} x={} y={}", state, x, y),
                None => println!("VP 0x{:04X} = {:?}", ev.vp, ev.words),
            }
        }
    }
}
