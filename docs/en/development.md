# Development

## Layout

```
src/                      protocol, transport, client, values, serial discovery
src/adv/                  YAML compiler: spec, record, display, touch, ICL, fonts, cfg,
                          build, image, charts, disk, preview
src/bin/dwin.rs           CLI (build, push, disk, info, read, write, page, events, ...)
src/bin/dwin-demo.rs      bilingual demo runtime
spec/widgets.json         field tables for all 28+13 controls (embedded at compile time)
demo/                     standalone project, assets, runtime
examples/                 small programs for each feature
tests/                    cargo test suite (no hardware needed)
docs/                     technical documentation, English and Russian
```

## Commands

```sh
cargo fmt
cargo test --all-features
cargo build --all-features

cargo run --all-features --bin dwin -- build demo/project.yaml out
cargo run --all-features --bin dwin -- disk out/DWIN_SET out/firmware.img --size 64
cargo run --all-features --bin dwin -- push demo/project.yaml --port COM3
cargo run --all-features --bin dwin-demo -- --port COM3 --lang-file out/lang.json --ui-file out/ui.json
```

`dwin build` writes `out/DWIN_SET/`, `out/lang.json`, `out/ui.json` and `out/preview/`.

## Adding or changing a widget

1. Update `spec/widgets.json` (offsets, length, kind).
2. Add a friendly alias or a computed field in `adv/record.rs` if needed.
3. Add a test that checks the record length and the interesting bytes.
4. Rebuild the demo and verify on hardware.

All implementations share the same `widgets.json` schema, so a new control is added once
and ported mechanically.

## Byte exactness

`display.rs` / `touch.rs` contain the hand-written constructors used by the demo. The
generic packer in `record.rs` reads the same tables; `tests/adv.rs` keeps the two paths
byte-identical for the common widgets. The Python, Go and Rust ports are expected to
produce the same `13.bin`, `14.bin`, `22.bin`, `T5LCFG.CFG` and font libraries; only the
JPEG encoder and TTF rasteriser may differ (any valid baseline JPEG and any readable glyph
library are accepted).

## Hardware

The reference panel is a 320×480 T5L1 with `GUI V65 / OS V22`, running a 480×320 canvas
with `direction: 90`, on `COM3`/`/dev/ttyUSB0` at 115200. Measured quirks are listed in
`hardware.md` and in the protocol document. Keep the update notice page test on real
hardware: a panel without a visible progress screen is a bug.
