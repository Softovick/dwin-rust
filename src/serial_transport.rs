//! Host serial transport using the `serialport` crate.

use crate::client::Error;
use crate::Transport;
use std::time::Duration;

/// A serial port that speaks the DWIN protocol.
pub struct SerialTransport {
    port: Box<dyn serialport::SerialPort>,
}

impl SerialTransport {
    /// Opens a port, e.g. `"/dev/ttyUSB0"` at 115200.
    pub fn open(name: &str, baud: u32) -> Result<SerialTransport, String> {
        let port = serialport::new(name, baud)
            .timeout(Duration::from_millis(10))
            .open()
            .map_err(|e| format!("open {}: {}", name, e))?;
        Ok(SerialTransport { port })
    }
}

impl Transport for SerialTransport {
    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        self.port
            .write_all(data)
            .map_err(|e| Error::Transport(e.raw_os_error().unwrap_or(-1)))?;
        self.port
            .flush()
            .map_err(|e| Error::Transport(e.raw_os_error().unwrap_or(-1)))
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        match self.port.read(buf) {
            Ok(n) => Ok(n),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(0),
            Err(e) => Err(Error::Transport(e.raw_os_error().unwrap_or(-1))),
        }
    }

    fn reset_input(&mut self) {
        let _ = self.port.clear(serialport::ClearBuffer::Input);
    }

    fn delay_ms(&mut self, ms: u32) {
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
}

/// Ports worth probing, most likely first: `/dev/serial/by-id` names are stable, the
/// rest cover generic USB-serial adapters, macOS and Windows.
pub fn candidates() -> Vec<String> {
    if cfg!(windows) {
        return (1..=20).map(|n| format!("COM{n}")).collect();
    }
    let skip = console_ports(&std::fs::read_to_string("/proc/cmdline").unwrap_or_default());
    let mut out: Vec<String> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.port_name)
        .filter(|name| !skip.contains(name))
        .collect();
    out.sort_by_key(|name| {
        let rank = if name.contains("/dev/serial/by-id/") {
            0
        } else if name.contains("USB") || name.contains("ACM") || name.contains("usb") {
            1
        } else {
            2
        };
        (rank, name.clone())
    });
    out
}

/// Devices a kernel `console=` argument prints to: probing them would mix binary frames
/// into the kernel log, so they are left alone.
fn console_ports(cmdline: &str) -> Vec<String> {
    cmdline
        .split_whitespace()
        .filter_map(|token| token.strip_prefix("console="))
        .map(|name| name.split(',').next().unwrap_or(name))
        .filter(|name| name.starts_with("tty"))
        .map(|name| format!("/dev/{name}"))
        .collect()
}

/// Probes the candidate ports with the one-word version read; the first one that answers
/// is the panel.
pub fn find_display(baud: u32) -> Option<String> {
    // $DWIN_PORT pins the port for a machine without touching command lines
    if let Ok(port) = std::env::var("DWIN_PORT") {
        let port = port.trim().to_string();
        if !port.is_empty() {
            return Some(port);
        }
    }
    const VERSION_READ: [u8; 7] = [0x5A, 0xA5, 0x04, 0x83, 0x00, 0x0F, 0x01];
    for name in candidates() {
        let Ok(mut port) = SerialTransport::open(&name, baud) else {
            continue;
        };
        let _ = port.port.set_timeout(Duration::from_millis(250));
        let _ = port.port.clear(serialport::ClearBuffer::Input);
        if port.port.write_all(&VERSION_READ).is_err() {
            continue;
        }
        let mut buf = [0u8; 8];
        let n = port.port.read(&mut buf).unwrap_or(0);
        // a getty on the port echoes our own frame back (length 0x04); the panel answers
        // a read with 5A A5 06 83 <vp> <words> <data>, so match the whole header
        if n >= 6 && buf[..6] == [0x5A, 0xA5, 0x06, 0x83, 0x00, 0x0F] {
            return Some(name);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::console_ports;

    #[test]
    fn console_ports_are_parsed_and_skipped() {
        assert_eq!(
            console_ports("root=/dev/mmcblk0p1 console=ttyS2,1500000 console=tty1 quiet"),
            ["/dev/ttyS2", "/dev/tty1"]
        );
        assert!(console_ports("root=/dev/mmcblk0p1 quiet").is_empty());
    }
}
