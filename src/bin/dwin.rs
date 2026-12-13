//! Command line utility.
//!
//! ```text
//! dwin info                          firmware, panel size, page, backlight
//! dwin read 0x1000 4                 read words
//! dwin write 0x1000 1 0x2a           write words
//! dwin text 0x1020 "hello"           write an ASCII string
//! dwin page [N]                      show or switch page
//! dwin events 10                     print pushed frames for 10 s
//! dwin brightness [0-100]            read or set the backlight
//! dwin reset
//! dwin backup OUTDIR                 dump external flash slots 16..63
//! dwin upload SLOT FILE              write a file into its flash slot
//! dwin build PROJECT.yaml OUTDIR     compile a declarative project
//! dwin disk DWIN_SET OUT.img [--with-cfg]  pack a DWIN_SET folder into a FAT32 image
//! dwin push PROJECT.yaml             compile and upload over UART
//! ```

use dwin::adv;
use dwin::serial_transport::SerialTransport;
use dwin::Display;
use std::path::Path;

fn num(s: &str) -> i64 {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x") {
        i64::from_str_radix(h, 16).expect("number")
    } else {
        t.parse().expect("number")
    }
}

/// `--screen WxH` builds the project's design layout for another panel size.
fn load_project(path: &str, screen: Option<&str>) -> adv::Project {
    match screen {
        None => adv::Project::load(Path::new(path)).unwrap_or_else(|e| die(&e)),
        Some(spec) => {
            let (w, h) = spec
                .split_once(['x', 'X'])
                .and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)))
                .unwrap_or_else(|| die(&format!("screen {spec:?}: want WxH, e.g. 800x480")));
            adv::Project::load_scaled(Path::new(path), w, h).unwrap_or_else(|e| die(&e))
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut port = "/dev/ttyUSB0".to_string();
    let mut baud = 115200u32;
    let mut notice: u16 = 250; // page shown while flashing, 0 = off
    let mut screen: Option<String> = None; // build for a panel of this canvas, e.g. 800x480
    let mut rest: Vec<String> = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-p" | "--port" => {
                port = args[i + 1].clone();
                i += 2;
            }
            "-b" | "--baud" => {
                baud = args[i + 1].parse().expect("baud");
                i += 2;
            }
            "-n" | "--notice" => {
                notice = args[i + 1].parse().expect("notice page");
                i += 2;
            }
            "-s" | "--screen" => {
                screen = Some(args[i + 1].clone());
                i += 2;
            }
            other => {
                rest.push(other.to_string());
                i += 1;
            }
        }
    }
    if rest.is_empty() {
        eprintln!("usage: dwin [-p PORT] [-b BAUD] <command> [args]");
        std::process::exit(2);
    }
    let cmd = rest[0].clone();
    let a = &rest[1..];

    match cmd.as_str() {
        "build" => {
            let project = load_project(&a[0], screen.as_deref());
            let out = a.get(1).map(|s| s.as_str()).unwrap_or("out");
            // same layout as the Go and Python compilers: <out>/DWIN_SET + <out>/lang.json
            let files = adv::write_dwin_set(&project, &Path::new(out).join("DWIN_SET"))
                .unwrap_or_else(|e| die(&e));
            for f in files {
                println!("{}", f);
            }
            return;
        }
        "push" => {
            let project = load_project(&a[0], screen.as_deref());
            let files = adv::build_all(&project).unwrap_or_else(|e| die(&e));
            let mut d = open(&port, baud);
            let mut progress = |done: usize, total: usize| {
                eprint!("\r{done}/{total} bytes");
            };
            let kept = adv::build::upload(
                &mut d,
                &project,
                Some(&files),
                dwin::client::DEFAULT_BLOCK_DELAY_MS,
                Some(&mut progress),
            )
            .unwrap_or_else(|e| die(&e));
            eprintln!();
            for (slot, name) in &kept {
                println!("slot {:>3} kept (keep_slots) {}", slot, name);
            }
            d.end_update().unwrap_or_else(|e| die(&e.to_string()));
            println!("uploaded and reset");
            return;
        }
        "disk" => {
            let mut size = 64;
            let mut include_cfg = false;
            let mut positional = Vec::new();
            let mut i = 0;
            while i < a.len() {
                if a[i] == "--size" {
                    size = a.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(64);
                    i += 2;
                } else if a[i] == "--with-cfg" {
                    include_cfg = true;
                    i += 1;
                } else {
                    positional.push(a[i].as_str());
                    i += 1;
                }
            }
            if positional.len() < 2 {
                die("usage: dwin disk DWIN_SET OUT.img [--size 64]");
            }
            let path = adv::disk::image_from_dwin_set_opts(
                Path::new(positional[0]),
                Path::new(positional[1]),
                size,
                include_cfg,
            )
            .unwrap_or_else(|e| die(&e));
            println!("{}", path.display());
            return;
        }
        _ => {}
    }

    let mut d = open(&port, baud);
    match cmd.as_str() {
        "info" => {
            let (ctp, gui, os) = d.version().unwrap_or_else(|e| die(&e.to_string()));
            let (w, h) = d.resolution().unwrap_or_else(|e| die(&e.to_string()));
            let page = d.page().unwrap_or_else(|e| die(&e.to_string()));
            let b = d.brightness().unwrap_or_else(|e| die(&e.to_string()));
            println!("GUI V{:02X}  OS V{:02X}  CTP V{:02X}", gui, os, ctp);
            println!("panel {}x{}, page {}, backlight {}%", w, h, page, b);
        }
        "read" => {
            let vp = num(&a[0]) as u16;
            let n = a.get(1).map(|s| num(s) as usize).unwrap_or(1);
            let words = d.read_vp(vp, n).unwrap_or_else(|e| die(&e.to_string()));
            for w in words {
                print!("0x{:04X} ", w);
            }
            println!();
        }
        "write" => {
            let vp = num(&a[0]) as u16;
            let words: Vec<u16> = a[1..].iter().map(|s| num(s) as u16).collect();
            d.write_vp(vp, &words)
                .unwrap_or_else(|e| die(&e.to_string()));
            println!("ok");
        }
        "text" => {
            let vp = num(&a[0]) as u16;
            d.write_bytes(vp, a[1].as_bytes())
                .unwrap_or_else(|e| die(&e.to_string()));
            println!("ok");
        }
        "page" => {
            if a.is_empty() {
                println!("{}", d.page().unwrap_or_else(|e| die(&e.to_string())));
            } else {
                d.set_page(num(&a[0]) as u16)
                    .unwrap_or_else(|e| die(&e.to_string()));
                println!(
                    "page -> {}",
                    d.page().unwrap_or_else(|e| die(&e.to_string()))
                );
            }
        }
        "events" => {
            let secs = a.first().map(|s| num(s)).unwrap_or(5);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs as u64);
            while std::time::Instant::now() < deadline {
                for ev in d.poll_events(20).unwrap_or_else(|e| die(&e.to_string())) {
                    println!("VP 0x{:04X} = {:?}", ev.vp, ev.words);
                }
            }
        }
        "brightness" => {
            if a.is_empty() {
                println!("{}", d.brightness().unwrap_or_else(|e| die(&e.to_string())));
            } else {
                d.set_brightness(num(&a[0]) as u8)
                    .unwrap_or_else(|e| die(&e.to_string()));
                println!(
                    "backlight -> {}%",
                    d.brightness().unwrap_or_else(|e| die(&e.to_string()))
                );
            }
        }
        "reset" => {
            d.reset().unwrap_or_else(|e| die(&e.to_string()));
            println!("reset sent");
        }
        "upload" => {
            let slot = num(&a[0]) as u16;
            let data = std::fs::read(&a[1]).unwrap_or_else(|e| die(&e.to_string()));
            let page = if notice > 0 { Some(notice) } else { None };
            let progress = if notice > 0 { Some(0x5F00u16) } else { None };
            d.upload_files(
                &[(slot, data)],
                dwin::client::DEFAULT_BLOCK_DELAY_MS,
                page,
                progress,
            )
            .unwrap_or_else(|e| die(&e.to_string()));
            d.end_update().unwrap_or_else(|e| die(&e.to_string()));
            println!("uploaded and reset");
        }
        "flash-read" => {
            let slot = num(&a[0]) as u16;
            let off = num(&a[1]) as usize;
            let n = num(&a[2]) as usize;
            let data = d
                .flash_read(slot, off, n)
                .unwrap_or_else(|e| die(&e.to_string()));
            std::fs::write(&a[3], &data).unwrap_or_else(|e| die(&e.to_string()));
            println!("{} bytes -> {}", data.len(), a[3]);
        }
        "backup" => {
            let dir = &a[0];
            for slot in 16..64u16 {
                let data = d
                    .flash_read(slot, 0, dwin::client::FLASH_SLOT)
                    .unwrap_or_else(|e| die(&e.to_string()));
                if data.iter().all(|b| *b == 0 || *b == 0xFF) {
                    continue;
                }
                let path = format!("{}/slot_{:02x}.bin", dir, slot);
                std::fs::create_dir_all(dir).unwrap_or_else(|e| die(&e.to_string()));
                std::fs::write(&path, &data).unwrap_or_else(|e| die(&e.to_string()));
                println!("{}", path);
            }
        }
        other => {
            eprintln!("unknown command {:?}", other);
            std::process::exit(2);
        }
    }
}

fn open(port: &str, baud: u32) -> Display<SerialTransport> {
    let t = SerialTransport::open(port, baud).unwrap_or_else(|e| die(&e));
    let mut d = Display::new(t);
    d.max_polls = 100;
    d
}

fn die(msg: &str) -> ! {
    eprintln!("error: {}", msg);
    std::process::exit(1)
}
