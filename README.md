# dwin-rust

Rust toolkit for **DWIN DGUS II / T5L** displays: serial protocol, a declarative firmware
compiler, fonts, images, charts, UART updates and FAT32 flash images.
[Русская версия](README.ru.md).

[![CI](https://github.com/softovick/dwin-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/softovick/dwin-rust/actions/workflows/ci.yml)

## What it does

| Area | Details |
|---|---|
| Protocol | Frames `5A A5`, commands `0x80–0x87`, optional CRC-16/MODBUS, typed VP access, auto-upload events, touch polling, curves, pages, RTC, backlight, flash |
| Firmware | YAML → `DWIN_SET/`: `13.bin`, `14.bin`, `22.bin`, `T5LCFG.CFG`, image and font libraries |
| Widgets | All 28 display and 13 touch control types from the T5L manual, with every documented field; friendly aliases for the common ones |
| Fonts | TTF → CP1251 8-bit and GB2312 libraries via `ab_glyph`, baseline-aligned, cell-exact; prebuilt libraries supported |
| Images | PNG/JPEG → `DGUS_3` ICL, baseline JPEG, quality ladder, T5L1/T5L2 limits, icon shrinking |
| 256 KiB slot | Second background library (`background_icl2` / `background_split`), automatic split, runtime ICL switch |
| Charts | 8 real-time curve channels, bar charts through the basic-graphics widget |
| Boot splash | optional page 0 information screen; `ui.json` tells the host which page to show after UART connects |
| Updates | UART flash writer: frozen GUI, full `14.bin`, reboot, notice, keep_slots, notice redraw, rest with per-block progress; FAT32 `.img` for a manual SD-card update |
| Demo | Bilingual RU/EN project: values, bar, two live curves, text input, system info, two background libraries |

## Install

Add the crate from this checkout:

```toml
[dependencies]
dwin = { path = "../dwin-rust" }
```

No system libraries are needed for the compiler; the `serial` feature uses `serialport`.

## Quick start

```rust
use dwin::serial_transport::SerialTransport;
use dwin::Display;

# fn main() -> dwin::Result<()> {
let mut d = Display::new(SerialTransport::open("COM3", 115200).unwrap());
println!("{:?}", d.version()?);
d.write_vp(0x5001, &[1234])?;
d.set_page(1)?;
for ev in d.poll_events(0)? {
    println!("VP 0x{:04X} = {:?}", ev.vp, ev.words);
}
# Ok(()) }
```

Compile and flash a project:

```sh
cargo run --all-features --bin dwin -- build demo/project.yaml out   # DWIN_SET, ui.json, lang.json, previews
cargo run --all-features --bin dwin -- disk  out/DWIN_SET out/firmware.img --size 64
cargo run --all-features --bin dwin -- push  demo/project.yaml --port COM3
```

`dwin push` freezes the GUI, writes the full `14.bin`, reboots and waits for the panel,
then shows the notice page, writes `keep_slots`, redraws it and streams 13/22/fonts/images and updates the
on-screen percentage after every 32 KiB block.

## Demo

```sh
cargo run --all-features --bin dwin -- build demo/project.yaml out
cargo run --all-features --bin dwin-demo -- --port COM3 \
    --lang-file out/lang.json --ui-file out/ui.json
```

The demo is self-contained (YAML, TTF, backgrounds) and uses two background libraries to
exercise the 256 KiB slot workaround.

`dwin disk` skips `T5LCFG.CFG` by default: LCD timing and touch bytes are panel-specific. Use `--with-cfg` only when the project patched a vendor `libraries.cfg_base` from this panel.

## Releases

Every tag builds a GitHub Release with the package/executables, `firmware.img.gz` (gunzip before writing) and
`DWIN_SET.zip` for the 480×320 T5L1 demo panel, and a demo bundle. The image carries a CFG
for that panel; replace it with the vendor CFG before using another display.

## Documentation

* [Protocol](docs/en/protocol.md)
* [Binary formats](docs/en/data-formats.md)
* [YAML, fonts, images, updates, charts](docs/en/compiler.md)
* [All widgets and fields](docs/en/widgets.md)
* [UART update order and recovery](docs/en/update.md)
* [Hardware notes](docs/en/hardware.md)
* [Development](docs/en/development.md)
* Русская документация: [docs/ru](docs/ru)

## Tests

```sh
cargo fmt --check
cargo test --all-features
```

The suite covers CRC/frames, every widget record, generic-vs-typed equality, compiler
output, font/image generation, background splitting, FAT32 image structure and the UART
update order with a fake transport.

## License

MIT OR Apache-2.0.
