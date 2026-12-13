//! Drives the bilingual demo firmware (`demo/project.yaml`) over a serial port.
//!
//! ```text
//! dwin-demo --port /dev/ttyUSB0 --lang ru --lang-file out/lang.json --ui-file out/ui.json
//! dwin-demo --port COM3
//! ```

use dwin::adv::project::cp1251;
use dwin::screens::Screens;
use dwin::serial_transport::{self, SerialTransport};
use dwin::{Display, Transport};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

const VP_KEY: u16 = 0x6500; // key code from the language buttons
const VP_VALUE: u16 = 0x6510;
const VP_BAR: u16 = 0x6520;
const VP_PCT: u16 = 0x6530;
// system rows on page 3, filled at runtime.
// 0x65F0 is the version word the page prints, so nothing else may write there.
const VP_GUI: u16 = 0x6550;
const VP_SCREEN: u16 = 0x6570;
const VP_HOST: u16 = 0x6590;
/// One row per network interface on the system page (0x65F0 is the version word).
const VP_NET_ROWS: [u16; 3] = [0x6610, 0x6630, 0x6650];
const VP_UPTIME: u16 = 0x65D0;
const WORDS: usize = 40; // language blocks are this wide in the project file
const ROW_WORDS: usize = 16; // system rows sit 0x20 bytes apart

#[derive(Deserialize)]
struct LangFile {
    #[serde(default)]
    default: String,
    vps: BTreeMap<String, u16>,
    languages: BTreeMap<String, BTreeMap<String, String>>,
}

/// Writes `text` into a `w`-word block, CP1251-encoded and zero padded.
fn put_text<T: Transport>(d: &mut Display<T>, vp: u16, text: &str, w: usize) -> dwin::Result<()> {
    let mut buf = vec![0u8; w * 2];
    let bytes = cp1251(text);
    let n = bytes.len().min(buf.len() - 1); // keep the last byte NUL-terminating
    buf[..n].copy_from_slice(&bytes[..n]);
    let words: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    d.write_vp(vp, &words)
}

fn set_language<T: Transport>(d: &mut Display<T>, lf: &LangFile, name: &str) -> dwin::Result<()> {
    for (key, text) in &lf.languages[name] {
        let vp = *lf.vps.get(key).ok_or(dwin::Error::Invalid)?;
        put_text(d, vp, text, WORDS)?;
    }
    Ok(())
}

/// One line per network interface: name, IPv4 addresses and prefixes. Unix reads them from
/// `getifaddrs`, everything else falls back to the default-route address.
#[cfg(unix)]
fn net_rows(limit: usize) -> Vec<String> {
    use std::collections::BTreeMap;
    use std::ffi::CStr;

    let mut addrs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut ifap) } == 0 {
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = unsafe { &*cur };
            let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
                .to_string_lossy()
                .to_string();
            if !ifa.ifa_addr.is_null() && !ifa.ifa_netmask.is_null() {
                let sa = unsafe { &*ifa.ifa_addr };
                if sa.sa_family as i32 == libc::AF_INET {
                    let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
                    let mask = unsafe { &*(ifa.ifa_netmask as *const libc::sockaddr_in) };
                    let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    let ones = u32::from_be(mask.sin_addr.s_addr).count_ones();
                    addrs.entry(name).or_default().push(format!("{ip}/{ones}"));
                }
            }
            cur = ifa.ifa_next;
        }
        unsafe { libc::freeifaddrs(ifap) };
    }
    let mut names: Vec<String> = addrs.keys().cloned().collect();
    // interfaces without an IPv4 address would vanish; read them off sysfs instead
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            if let Ok(name) = entry.file_name().into_string() {
                addrs.entry(name.clone()).or_default();
                names.push(name);
            }
        }
    }
    names.sort();
    names.dedup();
    let mut lines: Vec<String> = Vec::new();
    for name in names {
        if name.starts_with("docker")
            || name.starts_with("br-")
            || name.starts_with("veth")
            || name.starts_with("virbr")
        {
            continue;
        }
        let ips = addrs.get(&name).cloned().unwrap_or_default();
        let state = fs::read_to_string(format!("/sys/class/net/{name}/operstate"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let suffix = if ips.is_empty() {
            match state.as_str() {
                "up" => "(no ipv4)".to_string(),
                "" => String::new(),
                other => other.to_string(),
            }
        } else {
            ips.join(" ")
        };
        lines.push(format!("{name}  {suffix}").trim_end().to_string());
    }
    finish_rows(lines, limit)
}

#[cfg(not(unix))]
fn net_rows(limit: usize) -> Vec<String> {
    let mut lines = Vec::new();
    if let Ok(local) = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| {
        s.connect("192.0.2.1:9")?; // TEST-NET-1, never routed
        s.local_addr()
    }) {
        lines.push(format!("default  {}", local.ip()));
    }
    finish_rows(lines, limit)
}

fn finish_rows(mut lines: Vec<String>, limit: usize) -> Vec<String> {
    if lines.is_empty() {
        lines.push("no network".to_string());
    }
    if lines.len() > limit {
        let extra = lines.len() - limit + 1;
        lines.truncate(limit - 1);
        lines.push(format!("+{extra} more"));
    }
    lines
        .into_iter()
        .map(|l| l.chars().take(31).collect())
        .collect()
}

fn host_name() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| std::env::consts::OS.to_string())
}

fn uptime() -> String {
    let secs = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok());
    match secs {
        Some(s) => {
            let mins = s as u64 / 60;
            format!("{} h {:02} min", mins / 60, mins % 60)
        }
        None => "see host".to_string(),
    }
}

fn system_rows<T: Transport>(d: &mut Display<T>) -> Vec<(u16, String)> {
    let (_, gui, os) = d.version().unwrap_or((0, 0, 0));
    let (w, h) = d.resolution().unwrap_or((0, 0));
    vec![
        (VP_GUI, format!("GUI {} / OS {}", gui, os)),
        (VP_SCREEN, format!("{}x{} px", w.max(h), w.min(h))), // canvas: landscape
        (VP_HOST, host_name()),
        (VP_UPTIME, uptime()),
    ]
}

static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Timestamped status line; `--quiet` silences it.
fn log(text: &str) {
    // the flag is read once at start; the demo is single-threaded
    if QUIET.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    // local time without a date crate; Windows has no localtime_r, so it stays UTC there
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut stamp =
        (secs / 3600 % 24) as i32 * 3600 + (secs / 60 % 60) as i32 * 60 + (secs % 60) as i32;
    #[cfg(unix)]
    {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&mut secs, &mut tm) }.is_null() {
            stamp = tm.tm_hour * 3600 + tm.tm_min * 60 + tm.tm_sec;
        }
    }
    let (h, m, s) = (stamp / 3600, stamp / 60 % 60, stamp % 60);
    println!("{h:02}:{m:02}:{s:02}  {text}");
}

fn next_arg(args: &[String], i: &mut usize) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("{} needs a value", args[*i - 1]))
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let mut port = String::from("auto");
    let mut lang = String::new();
    let mut lang_file = String::new(); // empty: search the usual places
    let mut ui_file = String::new();
    let mut curve_period = 0.12f64;
    let mut quiet = false;
    let mut baud: u32 = 115200;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-p" | "--port" => port = next_arg(&args, &mut i)?,
            "--baud" => baud = next_arg(&args, &mut i)?.parse()?,
            "-l" | "--lang" => lang = next_arg(&args, &mut i)?,
            "--lang-file" => lang_file = next_arg(&args, &mut i)?,
            "--ui-file" => ui_file = next_arg(&args, &mut i)?,
            "--curve-period" => curve_period = next_arg(&args, &mut i)?.parse()?,
            "-q" | "--quiet" => quiet = true,
            other => return Err(format!("unknown argument {:?}", other).into()),
        }
        i += 1;
    }

    let candidates: Vec<String> = if lang_file.is_empty() {
        // Only the packaged places: the binary's own folder and the installed share dir.
        // Anything else is opt-in through --lang-file - a working-directory lookup once
        // picked up another project's manifest and silently skipped the update.
        let mut v = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                v.push(dir.join("lang.json").display().to_string());
                v.push(
                    dir.join("../share/dwin-demo/lang.json")
                        .display()
                        .to_string(),
                );
            }
        }
        v.extend([
            "/usr/share/dwin-demo/lang.json".to_string(),
            "/usr/share/dwin/lang.json".to_string(),
        ]);
        v
    } else {
        vec![lang_file.clone()]
    };
    let found = candidates.iter().find(|c| fs::metadata(c).is_ok());
    let path = match found {
        Some(p) => p.clone(),
        None => {
            return Err(format!(
                "cannot find lang.json; tried: {}; pass --lang-file <path>",
                candidates.join(", ")
            )
            .into());
        }
    };
    let lf: LangFile =
        serde_json::from_str(&fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?)?;
    let mut current = if lang.is_empty() {
        lf.default.clone()
    } else {
        lang
    };
    if !lf.languages.contains_key(&current) {
        return Err(format!("language {:?} is not in {}", current, path).into());
    }
    let ui_candidates: Vec<String> = if ui_file.is_empty() {
        let mut v = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                v.push(dir.join("ui.json").display().to_string());
                v.push(dir.join("../share/dwin-demo/ui.json").display().to_string());
            }
        }
        v.extend([
            "/usr/share/dwin-demo/ui.json".to_string(),
            "/usr/share/dwin/ui.json".to_string(),
        ]);
        v
    } else {
        vec![ui_file.clone()]
    };
    let ui_path = ui_candidates
        .iter()
        .find(|c| fs::metadata(c).is_ok())
        .cloned()
        .ok_or_else(|| {
            format!(
                "cannot find ui.json; tried: {}; pass --ui-file <path>",
                ui_candidates.join(", ")
            )
        })?;
    let ui =
        Screens::from_json(&fs::read_to_string(&ui_path).map_err(|e| format!("{ui_path}: {e}"))?)?;

    QUIET.store(quiet, std::sync::atomic::Ordering::Relaxed);
    if port.is_empty() || port == "auto" {
        port = serial_transport::find_display(baud).ok_or_else(|| {
            format!(
                "no DWIN display answered; tried: {} (pass --port <name>)",
                serial_transport::candidates().join(", ")
            )
        })?;
    }
    let mut d = Display::new(SerialTransport::open(&port, baud)?);
    if ui.screen != [0, 0] {
        let (w, h) = d.resolution()?;
        let canvas = if ui.direction % 180 == 90 {
            [u32::from(h), u32::from(w)]
        } else {
            [u32::from(w), u32::from(h)]
        };
        if canvas != ui.screen {
            return Err(format!(
                "the firmware canvas is {}x{}, the panel reports {}x{} in that direction",
                ui.screen[0], ui.screen[1], canvas[0], canvas[1]
            )
            .into());
        }
    }
    let mut current_icl = ui.page_icl(0);
    d.show_page(0, Some(current_icl))?;
    set_language(&mut d, &lf, &current)?;
    for (vp, text) in system_rows(&mut d) {
        put_text(&mut d, vp, &text, ROW_WORDS)?;
    }
    // the interface list is written once: the page is a static report
    for (vp, text) in VP_NET_ROWS.iter().zip(net_rows(VP_NET_ROWS.len())) {
        put_text(&mut d, *vp, &text, ROW_WORDS)?;
    }
    println!("connected on {}, language {}", port, current);

    // Ctrl-C terminates the process; the transport closes when `d` is dropped.
    let period = Duration::from_secs_f64(curve_period);
    let mut value: u16 = 0;
    let mut phase = 0.0f64;
    let mut frame: u64 = 0;
    let mut last_page: u16 = 0;
    let mut last_log = std::time::Instant::now();
    loop {
        frame += 1;
        for ev in d.poll_events(1)? {
            if ev.vp != VP_KEY {
                continue;
            }
            match ev.words.first().map(|w| w & 0xFF) {
                Some(1) => current = "en".to_string(),
                Some(2) => current = "ru".to_string(),
                _ => continue,
            }
            set_language(&mut d, &lf, &current)?;
            d.write_vp(VP_KEY, &[0])?;
            log(&format!(
                "key 0x{:02X}: language -> {}",
                ev.words[0] & 0xFF,
                current
            ));
        }
        // A touch key switches the page; if the new page lives in the other background
        // library, select it and repaint the page from the new ICL.
        let page = d.page().unwrap_or(last_page);
        if page != last_page {
            let icl = ui.page_icl(page);
            if icl != current_icl {
                d.set_background_icl(icl)?;
                d.set_page(page)?;
                current_icl = icl;
            }
            last_page = page;
            log(&format!("page {} (background {})", page, icl));
        }
        value = (value + 7) % 1000;
        let pct = value * 100 / 1000;
        // Live values: a dropped frame must not kill the demo.
        let _ = d.write_vp(VP_VALUE, &[value]);
        let _ = d.write_vp(VP_BAR, &[pct]);
        let _ = d.write_vp(VP_PCT, &[pct]);
        phase += curve_period;
        let a = (500.0 + 400.0 * phase.sin()) as u16;
        let b = (500.0 + 400.0 * (phase * 1.7 + 1.0).sin()) as u16;
        let _ = d.write_curve(0x01, &[a]);
        let _ = d.write_curve(0x02, &[b]);
        if last_log.elapsed() >= Duration::from_secs(1) {
            log(&format!(
                "page {} | value {} ({}%) | curves 0x{:04X} 0x{:04X} | lang {} | frame {}",
                page, value, pct, a, b, current, frame
            ));
            last_log = std::time::Instant::now();
        }
        std::thread::sleep(period);
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("dwin-demo: {}", e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A panel that swallows writes and never answers: enough to see what hits the wire.
    struct Wire(Rc<RefCell<Vec<u8>>>);

    impl Transport for Wire {
        fn write(&mut self, data: &[u8]) -> dwin::Result<()> {
            self.0.borrow_mut().extend_from_slice(data);
            Ok(())
        }
        fn read(&mut self, _buf: &mut [u8]) -> dwin::Result<usize> {
            Ok(0)
        }
    }

    #[test]
    fn rows_are_sixteen_words_of_cp1251() {
        let wire = Rc::new(RefCell::new(Vec::new()));
        let mut d = Display::new(Wire(wire.clone()));
        let _ = put_text(&mut d, VP_GUI, "Ёж 1", ROW_WORDS);
        let buf = wire.borrow();
        let f = dwin::decode_frame(&buf).expect("one frame");
        assert_eq!(f.cmd, dwin::CMD_WRITE_VP);
        assert_eq!(
            (f.payload[0] as u16) << 8 | f.payload[1] as u16,
            VP_GUI,
            "row lands on its own VP"
        );
        let body = &f.payload[2..];
        assert_eq!(body.len(), ROW_WORDS * 2);
        assert_eq!(&body[..5], &[0xA8, 0xE6, b' ', b'1', 0]); // Ё ж
    }
}
