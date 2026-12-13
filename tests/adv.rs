//! Compiler tests: record sizes, container layout and ICL round-trip.
#![cfg(feature = "adv")]

use dwin::adv::image as adv_image;
use dwin::adv::project::Theme;
use dwin::adv::{build, charts, disk, display, fonts, icl, project, record, spec, touch, Project};
use dwin::{Display, Transport};
use serde_yaml::Mapping;
use std::collections::BTreeMap;

#[test]
fn touch_records_have_the_documented_sizes() {
    let area = [10, 10, 100, 60];
    assert_eq!(touch::key(0, &area, 0x31, None).len(), 16);
    assert_eq!(
        touch::return_key(0, &area, 0x1000, 0x31, 0, 0, true, None).len(),
        32
    );
    assert_eq!(
        touch::incremental(0, &area, 0x1000, 1, 0, 100, false, false, true, 0, 0, true, None).len(),
        32
    );
    assert_eq!(touch::bit(0, &area, 0x1000, 0, 2, true, None).len(), 32);
    assert_eq!(touch::page_slide(0, &area, 0, 1, false, 0, 0).len(), 32);
    assert_eq!(
        touch::Input {
            area,
            ..Default::default()
        }
        .record()
        .len(),
        64
    );
    assert_eq!(
        touch::TextInput {
            area,
            ..Default::default()
        }
        .record()
        .len(),
        64
    );
}

#[test]
fn text_input_keyboard_and_language_pool() {
    let path = std::env::temp_dir().join("dwin_lang_pool.yaml");
    std::fs::write(
        &path,
        "project:\n\
         \x20 version: 11102\n\
         \x20 version_vp: 0x65F0\n\
         \x20 notice_page: false\n\
         languages:\n\
         \x20 default: en\n\
         \x20 table:\n\
         \x20   en: {a: hello, b: back}\n\
         \x20   ru: {a: привет, b: назад}\n\
         pages:\n\
         \x20 - id: 0\n\
         \x20   touch:\n\
         \x20     - {type: text_input, vp: 0x6540, words: 24, lib: 30, size: 14,\n\
         \x20        size_y: 16, area: [24, 64, 456, 92], kb_page: 2}\n\
         \x20     - {type: keyboard, area: [8, 176, 472, 256]}\n\
         \x20   display:\n\
         \x20     - {type: text, lang: a, x: 10, y: 10}\n",
    )
    .unwrap();
    let p = Project::load(&path).unwrap();
    let vps = build::language_vps(&p);
    assert_eq!(vps["a"], 0x6000);
    assert_eq!(vps["b"], 0x6000 + 40);
    assert_eq!(p.version, 11102);

    // the version word and the default language ride in 22.bin
    let init = build::build_22(&p).unwrap();
    assert_eq!(&init[0x65F0 * 2..][..2], &11102u16.to_be_bytes());
    assert_eq!(&init[0x6000 * 2..][..5], b"hello");

    // one 64-byte text input, then one basic key per keyboard cell (10+10+9+7+3)
    let t13 = build::build_13(&p).unwrap();
    assert_eq!(t13.len(), 64 + 39 * 16 + 2);
    assert_eq!(&t13[0x0E..0x10], &[0xFE, 0x06]);
    assert_eq!(&t13[0x11..0x13], &[0x65, 0x40]);
    assert_eq!(t13[0x17], 16); // explicit size_y wins over the lib rule
                               // first key is "1": shifted pair 0x21 in the high byte
    assert_eq!(&t13[64 + 0x0E..64 + 0x10], &[0x21, 0x31]);

    // the lang widget got its VP and the default text
    let t14 = build::build_14(&p).unwrap();
    let recs = page_records(&t14, 0);
    assert_eq!(&recs[0][6..8], &[0x60, 0x00]);
    assert!(build::ui_manifest(&p).contains("\"splash\": null"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn touch_file_ends_with_terminator() {
    let area = [0, 0, 10, 10];
    let f = touch::build_13(&[touch::key(0, &area, 0x31, None)]);
    assert_eq!(f.len(), 18);
    assert_eq!(&f[16..], &[0xFF, 0xFF]);
}

#[test]
fn display_record_header_is_correct() {
    let rec = display::data(0x1000, 10, 20, 0xFFFF, 32, 5, 0, 0, 0, false, "", 0).unwrap();
    assert_eq!(rec.len(), 32);
    assert_eq!(rec[0], 0x5A);
    assert_eq!(rec[1], 0x10);
    assert_eq!(&rec[2..4], &[0xFF, 0xFF]); // no SP
    assert_eq!(&rec[4..6], &[0x00, 0x0D]); // Len_Dsc 13 words
    assert_eq!(&rec[6..8], &[0x10, 0x00]); // VP
}

#[test]
fn text_descriptor_picks_the_font_slots() {
    // Mode 2 (GBK) with font 0: the pre-fix bytes must not move - both slots carry font_id.
    let rec = display::text(
        0x5000,
        0,
        0,
        0xFFFF,
        [0, 0, 320, 100],
        30,
        24,
        24,
        0,
        2,
        0,
        0,
        false,
        0,
    )
    .unwrap();
    let expected: [u8; 32] = [
        0x5A, 0x11, 0xFF, 0xFF, 0x00, 0x0D, // lead, type, no SP, Len_Dsc 13
        0x50, 0x00, // VP 0x5000
        0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, // x, y, colour
        0x00, 0x00, 0x00, 0x00, 0x01, 0x40, 0x00, 0x64, // box 0,0 - 320,100
        0x00, 0x1E, // length 30 bytes
        0x00, 0x00, 0x18, 0x18, // Font0_ID, Font1_ID, Font_X, Font_Y
        0x02, 0x00, 0x00, 0x00, // mode 2 (left/top, auto spacing), pad
    ];
    assert_eq!(rec, expected);

    // Mode 0 (8-bit): the whole library is read through Font1_ID, Font0_ID is 0.
    let rec = display::text(
        0x5000,
        0,
        0,
        0xFFFF,
        [0, 0, 320, 100],
        30,
        24,
        24,
        30,
        0,
        2,
        0,
        true,
        0,
    )
    .unwrap();
    assert_eq!(&rec[0x18..0x1C], &[0, 30, 24, 24]);
    assert_eq!(rec[0x1C], 0xC0); // encode 0 | h_align centre 0x40 | fixed pitch 0x80

    // Mode 5 (UNICODE) is the same single-library case.
    let rec = display::text(
        0x5000,
        0,
        0,
        0xFFFF,
        [0, 0, 320, 100],
        30,
        16,
        16,
        30,
        5,
        0,
        0,
        false,
        0,
    )
    .unwrap();
    assert_eq!(&rec[0x18..0x1A], &[0, 30]);

    // Modes 1-4: single-byte ASCII from Font0_ID, double-byte glyphs from Font1_ID.
    let rec = display::text(
        0x5000,
        0,
        0,
        0xFFFF,
        [0, 0, 320, 100],
        30,
        24,
        24,
        30,
        2,
        0,
        0,
        false,
        0,
    )
    .unwrap();
    assert_eq!(&rec[0x18..0x1A], &[30, 30]);
}

#[test]
fn cp1251_encoder_matches_the_python_reference() {
    let expected: [u8; 25] = [
        0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2, 0x21, 0x20, 0xC4, 0xE8, 0xF1, 0xEF, 0xEB, 0xE5, 0xE9,
        0x20, 0xF0, 0xE0, 0xE1, 0xEE, 0xF2, 0xE0, 0xE5, 0xF2, 0x2E,
    ];
    assert_eq!(project::cp1251("Привет! Дисплей работает."), expected);
    // range edges: Ё ё А Я а я
    assert_eq!(
        project::cp1251("ЁёАЯая"),
        vec![0xA8, 0xB8, 0xC0, 0xDF, 0xE0, 0xFF]
    );
    // specials from the 0x80..0xBF table, and '?' for anything CP1251 cannot hold
    assert_eq!(project::cp1251("€—№"), vec![0x88, 0x97, 0xB9]);
    assert_eq!(project::cp1251("中文"), b"??");
    assert_eq!(project::cp1251("A~"), b"A~");
}

#[test]
fn missing_ttf_is_rejected() {
    let path = std::env::temp_dir().join("dwin_adv_ttf_missing.yaml");
    std::fs::write(
        &path,
        "project: {name: t}\n\
         pages:\n  - {id: 0}\n\
         fonts:\n  - {id: 30, ttf: NotoSans.ttf, width: 16, height: 16}\n",
    )
    .unwrap();
    let err = dwin::adv::Project::load(&path).unwrap_err();
    assert!(err.contains("not found"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn container_round_trip() {
    let mut pages = std::collections::BTreeMap::new();
    let a = display::data(0x1000, 0, 0, 0xFFFF, 32, 5, 0, 0, 0, false, "", 0).unwrap();
    let centre = display::data(0x1000, 0, 0, 0xFFFF, 32, 5, 0, 0, 2, false, "", 0).unwrap();
    assert_eq!(centre[16], 2, "centre align must set flag 2");
    let b = display::icon(0x1000, 0, 0, 0, 100, 0, 10, 48, 0, 0, 0, 0, 0).unwrap();
    pages.insert(0usize, vec![a.clone(), b.clone()]);
    pages.insert(1usize, vec![a.clone()]);
    let blob = display::build_14(&pages).unwrap();
    assert_eq!(blob.len(), display::DATA_BASE + 96 + 32);
    assert_eq!(&blob[..8], b"\x14DGUS_2\x10");
    assert_eq!(blob[16], 2); // page 0: two records
    let off = u32::from_be_bytes([0, blob[17], blob[18], blob[19]]) as usize;
    assert_eq!(off, display::DATA_BASE);
    assert_eq!(&blob[off..off + 32], &a[..]);
    assert_eq!(blob[20], 1); // page 1: one record
    let off1 = u32::from_be_bytes([0, blob[21], blob[22], blob[23]]) as usize;
    assert_eq!(off1, display::DATA_BASE + 64);
}

#[test]
fn icl_round_trip() {
    // A tiny solid-colour RGB image, encoded and re-parsed.
    let img = image::RgbImage::from_fn(16, 16, |x, y| {
        image::Rgb([(x * 8) as u8, (y * 8) as u8, 128])
    });
    let jpg = icl::encode_jpeg(&img, 90).unwrap();
    let mut images = std::collections::BTreeMap::new();
    images.insert(0u16, jpg);
    let blob = icl::build(&images, Some(icl::JPEG_LIMIT_T5L1)).unwrap();
    assert_eq!(&blob[..6], b"DGUS_3");
    assert_eq!(blob[12], 4); // index entry size
    let back = icl::parse(&blob).unwrap();
    assert_eq!(back.len(), 1);
    let restored = image::load_from_memory(&back[&0]).unwrap();
    assert_eq!((restored.width(), restored.height()), (16, 16));
}

/// The demo's prebuilt CP1251 library, at the cell the notice page uses.
fn notice_font() -> String {
    format!("{}/tests/data/cyr_14x16.bin", env!("CARGO_MANIFEST_DIR"))
}

fn write_project(name: &str, text: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(name);
    std::fs::write(
        &path,
        format!(
            "project:\n\
             \x20 screen: {{width: 480, height: 320}}\n\
             \x20 notice_page: 250\n\
             \x20 notice_font: 30\n\
             \x20 notice_size: [14, 16]\n\
             \x20 notice_dis: 2\n\
             \x20 keep_slots: [30]\n\
             \x20 notice_text: |\n{}\
             fonts:\n\
             \x20 - {{id: 30, file: '{}', width: 14, height: 16}}\n\
             pages:\n\
             \x20 - {{id: 0}}\n",
            text.lines()
                .map(|l| format!("    {}\n", l))
                .collect::<String>(),
            notice_font(),
        ),
    )
    .unwrap();
    path
}

fn page_records(blob: &[u8], page: usize) -> Vec<&[u8]> {
    let count = blob[16 + 4 * page] as usize;
    let off = u32::from_be_bytes([
        0,
        blob[17 + 4 * page],
        blob[18 + 4 * page],
        blob[19 + 4 * page],
    ]) as usize;
    (0..count)
        .map(|i| &blob[off + 32 * i..off + 32 * (i + 1)])
        .collect()
}

fn be16(rec: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([rec[at], rec[at + 1]])
}

#[test]
fn notice_page_lays_out_every_title_line() {
    let path = write_project(
        "dwin_notice_two_lines.yaml",
        "ИДЁТ ОБНОВЛЕНИЕ\nНЕ ВЫКЛЮЧАЙТЕ ПИТАНИЕ\n",
    );
    let p = Project::load(&path).unwrap();
    assert_eq!(p.notice_lines, ["ИДЁТ ОБНОВЛЕНИЕ", "НЕ ВЫКЛЮЧАЙТЕ ПИТАНИЕ"]);
    assert_eq!(p.notice_dis, 2);
    assert_eq!(p.notice_clear_vp, 0x5E00);
    // the ink widths the Python reference measures for this library at 14x16, text_dis 2
    let lib = std::fs::read(notice_font()).unwrap();
    assert_eq!(
        build::text_width(&lib, &project::cp1251("ИДЁТ ОБНОВЛЕНИЕ"), 14, 16, 2),
        169
    );
    assert_eq!(
        build::text_width(&lib, &project::cp1251("НЕ ВЫКЛЮЧАЙТЕ ПИТАНИЕ"), 14, 16, 2),
        234
    );

    let blob = build::build_14(&p).unwrap();
    let recs = page_records(&blob, 250);
    let types: Vec<u8> = recs.iter().map(|r| r[1]).collect();
    // clear, 2 titles, bar, percent value, percent unit
    assert_eq!(types, [0x21, 0x11, 0x11, 0x23, 0x10, 0x11]);
    // y = h/2 - 84 + i * (cell_h + 6); the box spans one line
    assert_eq!(be16(recs[1], 0x0A), 76);
    assert_eq!(be16(recs[2], 0x0A), 98);
    assert_eq!((be16(recs[2], 0x10), be16(recs[2], 0x14)), (98, 120));
    // length is the CP1251 byte count; x centres the measured ink width
    assert_eq!(be16(recs[1], 0x16), 15);
    assert_eq!(be16(recs[2], 0x16), 21);
    assert_eq!(be16(recs[1], 0x08), (480 - 169) / 2);
    assert_eq!(be16(recs[2], 0x08), (480 - 234) / 2);
    assert_eq!(recs[2][0x1C], 0x80); // encode 0, align left, fixed pitch
    assert_eq!(recs[2][0x1D], 2); // Text_Dis
                                  // percent sits above the bar, which fills its own box opaquely
    assert_eq!(be16(recs[3], 0x0A), 140 + 48);
    assert_eq!(
        (be16(recs[4], 0x08), be16(recs[4], 0x0A)),
        ((480 - 4 * 24) / 2, 140)
    );
    assert_eq!(recs[4][0x11], 3); // digits: a bar value never needs a 4th
    assert_eq!(&recs[4][6..8], &[0x5F, 0x00]); // the progress VP
    assert_eq!(recs[4][0x10], 1); // right-aligned, the unit is drawn separately
    assert_eq!(recs[4][0x14], 0); // empty unit
                                  // the "%" is one kernel-font glyph in a box wider than its cell
    let unit_x = (480 - 4 * 24) / 2 + 3 * 24 + 6;
    assert_eq!(&recs[5][6..8], &[0x5E, 0x80]);
    assert_eq!((be16(recs[5], 0x08), be16(recs[5], 0x0A)), (unit_x, 140));
    assert_eq!(
        (be16(recs[5], 0x12), be16(recs[5], 0x14)),
        (unit_x + 40, 140 + 30)
    );
    assert_eq!(be16(recs[5], 0x16), 1);
    assert_eq!((recs[5][0x1A], recs[5][0x1B], recs[5][0x1C]), (48, 24, 2));

    // both lines ride at their own VP, 0x20 apart
    let init = build::build_22(&p).unwrap();
    let at = p.notice_line_vp(0) as usize * 2;
    assert_eq!(&init[at..at + 15], &project::cp1251("ИДЁТ ОБНОВЛЕНИЕ")[..]);
    let at = p.notice_line_vp(1) as usize * 2;
    assert_eq!(
        &init[at..at + 21],
        &project::cp1251("НЕ ВЫКЛЮЧАЙТЕ ПИТАНИЕ")[..]
    );
    let at = p.notice_unit_vp as usize * 2;
    assert_eq!(&init[at..at + 2], b"%\0");
    let _ = std::fs::remove_file(&path);
}

/// A project with `splash:` plus one work page and its font.
fn splash_project(name: &str, first_page: u16) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(name);
    std::fs::write(
        &path,
        format!(
            "project:\n\
             \x20 name: splash\n\
             \x20 screen: {{width: 480, height: 320}}\n\
             \x20 splash:\n\
             \x20   work_page: 1\n\
             \x20   title: DWIN\n\
             \x20   text: Waiting for the application...\n\
             \x20   font: 30\n\
             \x20   size: [14, 16]\n\
             pages:\n\
             \x20 - id: {first_page}\n\
             \x20   display:\n\
             \x20     - {{type: text, vp: 0x5000, x: 1, y: 1, color: '#ffffff',\n\
             \x20        box: [1, 1, 90, 30], length: 4, size: 14, size_y: 16, lib: 30}}\n\
             fonts:\n\
             \x20 - {{id: 30, file: '{}', width: 14, height: 16}}\n",
            notice_font(),
        ),
    )
    .unwrap();
    path
}

#[test]
fn splash_is_page_zero_and_manifest_points_to_work_page() {
    let path = splash_project("dwin_splash.yaml", 1);
    let p = Project::load(&path).unwrap();
    assert_eq!(p.splash_page, Some(0));
    assert_eq!(p.splash_work_page, Some(1));
    assert_eq!(p.splash_size, (14, 16));
    assert_eq!(p.splash_line_gap, 24);
    assert_eq!(p.splash_text_vp, 0x5F60);
    assert_eq!(p.splash_clear_vp, 0x5EF0);

    // page 0 is the generated splash: clear rectangle, then title and text
    let blob = build::build_14(&p).unwrap();
    let recs = page_records(&blob, 0);
    assert_eq!(
        recs.iter().map(|r| r[1]).collect::<Vec<u8>>(),
        [0x21, 0x11, 0x11]
    );
    assert_eq!(be16(recs[1], 0x06), p.splash_text_vp);
    assert_eq!(be16(recs[1], 0x16), 4); // "DWIN"
    assert_eq!(recs[1][0x1C], 0x80); // encode 0, align left, fixed pitch
    assert_eq!((recs[1][0x1C] >> 5) & 3, 0);
    assert_eq!((be16(recs[1], 0x0A), be16(recs[1], 0x14)), (106, 130));

    // the title is preloaded and the clear list sits at clear_vp, so page 0 is not blank
    let init = build::build_22(&p).unwrap();
    let at = p.splash_line_vp(0) as usize * 2;
    assert_eq!(&init[at..at + 4], &project::cp1251("DWIN")[..]);
    let at = p.splash_clear_vp as usize * 2;
    assert_eq!(
        &init[at..at + 16],
        &build::splash_clear_words(&p)
            .iter()
            .flat_map(|w| w.to_be_bytes())
            .collect::<Vec<u8>>()[..]
    );

    let manifest = build::ui_manifest(&p);
    let screens = dwin::screens::Screens::from_json(&manifest).unwrap();
    let splash = screens.splash.as_ref().unwrap();
    assert_eq!((splash.page, splash.work_page), (0, 1));
    assert!(manifest.contains("\"splash\""));

    let shared = std::rc::Rc::new(std::cell::RefCell::new(FakePanel::new()));
    let mut d = Display::new(SharedPanel(shared.clone()));
    screens.show_work_page(&mut d).unwrap();
    assert!(shared.borrow().events.contains(&('P', 1)));
    assert!(shared.borrow().writes.iter().any(|(vp, words)| {
        *vp == dwin::protocol::VP_BG_ICL && words.as_slice() == [u16::from(p.background_icl)]
    }));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn splash_rejects_page_zero_collision() {
    let path = splash_project("dwin_splash_collision.yaml", 0);
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("page 0"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

/// A minimal splash project whose `splash:` body is provided verbatim (4-space indent).
fn splash_only_project(name: &str, splash: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(name);
    std::fs::write(
        &path,
        format!(
            "project:\n\
             \x20 screen: {{width: 480, height: 320}}\n\
             \x20 splash:\n\
             {splash}\
             pages:\n\
             \x20 - id: 1\n"
        ),
    )
    .unwrap();
    path
}

#[test]
fn splash_rejects_a_fifth_line() {
    let path = splash_only_project(
        "dwin_splash_five_lines.yaml",
        "    work_page: 1\n    title: A\n    text: \"B\\nC\\nD\\nE\"\n",
    );
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("at most 4 lines"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn splash_rejects_a_31_byte_line() {
    let path = splash_only_project(
        "dwin_splash_long_line.yaml",
        "    work_page: 1\n    title: A\n    text: abcdefghijklmnopqrstuvwxyz12345\n",
    );
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("30 bytes"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn splash_rejects_cyrillic_with_the_kernel_font() {
    let path = splash_only_project(
        "dwin_splash_ascii.yaml",
        "    work_page: 1\n    title: T\n    text: Привет\n",
    );
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("non-ASCII"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn splash_text_vps_stay_below_the_language_block() {
    let path = splash_only_project(
        "dwin_splash_vp_overflow.yaml",
        "    work_page: 1\n    text_vp: 0x5FA0\n    title: A\n    text: \"B\\nC\\nD\"\n",
    );
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("languages.vp_base"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn notice_text_rejects_a_fourth_line() {
    let path = write_project("dwin_notice_four_lines.yaml", "A\nB\nC\nD\n");
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("at most 3 lines"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn text_widget_size_must_match_the_font_cell() {
    let path = std::env::temp_dir().join("dwin_font_stride.yaml");
    std::fs::write(
        &path,
        format!(
            "project:\n\
             \x20 screen: {{width: 480, height: 320}}\n\
             \x20 notice_page: false\n\
             pages:\n\
             \x20 - id: 0\n\
             \x20   display:\n\
             \x20     - {{type: text, vp: 0x5000, x: 10, y: 10, color: '#ffffff',\n\
             \x20        box: [10, 10, 100, 40], length: 4, size: 14, size_y: 15, lib: 30}}\n\
             fonts:\n\
             \x20 - {{id: 30, file: '{}', width: 14, height: 16}}\n",
            notice_font(),
        ),
    )
    .unwrap();
    let p = Project::load(&path).unwrap();
    let err = build::build_all(&p).unwrap_err();
    assert!(err.contains("wrong stride"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn notice_text_rejects_a_31_byte_line() {
    let path = write_project(
        "dwin_notice_long_line.yaml",
        &format!("{}\n", "A".repeat(31)),
    );
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("30 bytes"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

/// A project theme repaints the screens the compiler draws; keys meant for the app's own
/// asset scripts are ignored, and the stock palette stays the default.
#[test]
fn project_theme_repaints_the_notice_page() {
    let plain = write_project("dwin_theme_plain.yaml", "updating\n");
    let p = Project::load(&plain).unwrap();
    assert_eq!(p.theme, Theme::default());
    assert_eq!(p.theme.bg, 0x0841);

    let path = std::env::temp_dir().join("dwin_theme_rbtk.yaml");
    std::fs::write(
        &path,
        "project:\n  screen: {width: 480, height: 320}\n  notice_page: 250\n\
         \x20 theme: {bg: '#000000', accent: '#FFCD00', track: '#161616', ink: '#FFFFFF',\n\
         \x20         logo: assets/logo.png}\n\
         pages:\n  - {id: 0}\n",
    )
    .unwrap();
    let p = Project::load(&path).unwrap();
    assert_eq!(
        p.theme,
        Theme {
            bg: 0x0000,
            accent: 0xFE60,
            track: 0x10A2,
            ink: 0xFFFF
        }
    );
    let init = build::build_22(&p).unwrap();
    let at = p.notice_clear_vp as usize * 2 + 12; // the fill colour follows the header
    assert_eq!(u16::from_be_bytes([init[at], init[at + 1]]), 0x0000);
}

/// One project builds for any panel: `load_scaled` moves x/y/area/box onto the new
/// canvas and leaves font cells and data domains alone.
#[test]
fn project_scales_for_another_panel() {
    let path = std::env::temp_dir().join("dwin_scale.yaml");
    std::fs::write(
        &path,
        "project:\n  screen: {width: 480, height: 320}\n\
         pages:\n  - id: 0\n\
         \x20   touch:\n      - {type: key, area: [388, 4, 430, 24], page: 1}\n\
         \x20   display:\n      - {type: data, vp: 0x1000, x: 290, y: 42, size: 32, digits: 4}\n",
    )
    .unwrap();
    let p = Project::load_scaled(&path, 800, 480).unwrap();
    assert_eq!((p.width, p.height), (800, 480));
    let area = p.pages[0].touch[0]
        .get("area")
        .unwrap()
        .as_sequence()
        .unwrap();
    let nums: Vec<u64> = area.iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(nums, [647, 6, 717, 36]);
    let x = p.pages[0].display[0].get("x").unwrap().as_i64().unwrap();
    assert_eq!(x, 483);
    // the font cell is a library property, not a screen coordinate
    let size = p.pages[0].display[0].get("size").unwrap().as_u64().unwrap();
    assert_eq!(size, 32);
}

fn widget(yaml: &str) -> Mapping {
    serde_yaml::from_str(yaml).unwrap()
}

#[test]
fn every_documented_widget_packs() {
    for name in spec::display_types().keys() {
        let yaml =
            format!("{{type: {name}, vp: 0x5000, x: 1, y: 2, box: [0, 0, 10, 10], text: x}}");
        let rec = record::pack_display(&widget(&yaml)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(rec.len(), 32, "{name}");
        assert_eq!(rec[0], 0x5A, "{name}");
    }
    for name in spec::touch_types().keys() {
        let yaml = format!("{{type: {name}, vp: 0x5000, area: [0, 0, 10, 10]}}");
        let rec = record::pack_touch(&widget(&yaml)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(rec.len(), spec::touch_types()[name].size, "{name}");
    }
    let key = record::pack_touch(&widget(
        "{type: key, area: [1, 2, 3, 4], key: 0x31, page: 5}",
    ))
    .unwrap();
    assert_eq!(key.len(), 16);
    assert_eq!(&key[0x0A..0x0C], &[0, 5]);
}

#[test]
fn generic_and_typed_records_match() {
    let generic = record::pack_display(&widget(
        "{type: data, vp: 0x5000, x: 10, y: 20, color: '#ffffff', size: 24, \
         digits: 5, decimals: 2, var_type: 1, align: right, zeros: true, unit: kg, lib: 30}",
    ))
    .unwrap();
    let typed = display::data(0x5000, 10, 20, 0xFFFF, 24, 5, 2, 1, 1, true, "kg", 30).unwrap();
    assert_eq!(generic, typed);

    let generic = record::pack_display(&widget(
        "{type: text, vp: 0x5000, x: 10, y: 20, color: '#ffffff', \
         box: [0, 0, 100, 30], length: 20, size: 14, size_y: 16, lib: 30, \
         encode: 0, spacing: true}",
    ))
    .unwrap();
    let typed = display::text(
        0x5000,
        10,
        20,
        0xFFFF,
        [0, 0, 100, 30],
        20,
        14,
        16,
        30,
        0,
        0,
        0,
        true,
        0,
    )
    .unwrap();
    assert_eq!(generic, typed);

    let generic = record::pack_touch(&widget(
        "{type: return_key, area: [1, 2, 3, 4], vp: 0x5000, key: 0x31, \
         vp_mode: 1, hold: 5, auto_upload: true, page: 7}",
    ))
    .unwrap();
    let typed = touch::return_key(0, &[1, 2, 3, 4], 0x5000, 0x31, 1, 5, true, Some(7));
    assert_eq!(generic, typed);
}

#[test]
fn unknown_property_is_rejected() {
    let err = record::pack_display(&widget("{type: data, vp: 0x5000, typo: 1}")).unwrap_err();
    assert!(err.contains("unknown properties"), "{}", err);
    let err = record::pack_touch(&widget("{type: return_key, area: [0, 0, 10, 10], typo: 1}"))
        .unwrap_err();
    assert!(err.contains("unknown properties"), "{}", err);
}

#[test]
fn generic_text_font_slots_follow_encode_mode() {
    let rec = record::pack_display(&widget(
        "{type: text, vp: 1, lib: 30, encode: 0, box: [0, 0, 10, 10]}",
    ))
    .unwrap();
    assert_eq!((rec[0x18], rec[0x19]), (0, 30));
    let rec = record::pack_display(&widget(
        "{type: text, vp: 1, lib: 30, encode: 2, box: [0, 0, 10, 10]}",
    ))
    .unwrap();
    assert_eq!((rec[0x18], rec[0x19]), (30, 30));
}

#[test]
fn ttf_builds_cp1251_and_gb2312_libraries() {
    let ttf = std::fs::read(format!(
        "{}/demo/assets/LiberationSans-Regular.ttf",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let lib = fonts::build_cp1251_font(&ttf, 14, 16).unwrap();
    assert_eq!(lib.len(), 256 * 2 * 16);
    let width = build::text_width(&lib, &project::cp1251("ПРИВЕТ"), 14, 16, 0);
    assert!(width > 30, "width {width}");
    assert!(build::text_width(&lib, &project::cp1251("A"), 14, 16, 0) > 0);
    let gb = fonts::build_gb2312_font(&ttf, 14, 16).unwrap();
    let cell = 2 * 16;
    assert_eq!(fonts::gb2312_index('А'), 0x234);
    assert!(gb[0x234 * cell..(0x234 + 1) * cell].iter().any(|b| *b != 0));
    assert_eq!(gb.len(), cell * (0x284 + 1));
    // The full table also covers Hanzi (中 = GB2312 D6D0).
    assert_eq!(fonts::gb2312_index('中'), 5029);
    let han = fonts::build_gb2312_font_with(&ttf, 14, 16, "中", "", 1).unwrap();
    assert_eq!(han.len(), cell * (5029 + 1));
    assert!(han[5029 * cell..].iter().any(|b| *b != 0));
}

#[test]
fn image_quality_ladder_and_icon_shrink() {
    let noisy = ::image::DynamicImage::ImageRgb8(::image::RgbImage::from_fn(64, 64, |x, y| {
        ::image::Rgb([(x * 7) as u8, (y * 11) as u8, (x * y) as u8])
    }));
    assert!(adv_image::encode_optimised(&noisy, 90, 100, 60, false).is_err());
    let data = adv_image::encode_optimised(&noisy, 90, 5000, 10, false).unwrap();
    assert!(data.len() <= 5000);
    let icon = ::image::DynamicImage::ImageRgb8(::image::RgbImage::from_pixel(
        256,
        256,
        ::image::Rgb([1, 2, 3]),
    ));
    let data = adv_image::encode_optimised(&icon, 95, 900, 90, true).unwrap();
    assert!(data.len() <= 900);
    assert!(adv_image::limit_for("t5l1").unwrap() < adv_image::limit_for("t5l2").unwrap());
}

fn fat_entry(data: &[u8], off: usize) -> (Vec<u8>, u8, u32, u32) {
    let name = data[off..off + 11].to_vec();
    let attr = data[off + 11];
    let hi = u16::from_le_bytes([data[off + 20], data[off + 21]]) as u32;
    let lo = u16::from_le_bytes([data[off + 26], data[off + 27]]) as u32;
    let cluster = (hi << 16) | lo;
    let size = u32::from_le_bytes([
        data[off + 28],
        data[off + 29],
        data[off + 30],
        data[off + 31],
    ]);
    (name, attr, cluster, size)
}

#[test]
fn fat32_image_has_mbr_boot_and_the_files() {
    let mut files = BTreeMap::new();
    files.insert("13_touch.bin".to_string(), b"hello".to_vec());
    files.insert("T5LCFG.CFG".to_string(), (0..48).collect());
    files.insert("32_background.icl".to_string(), vec![b'x'; 9000]);
    let path = std::env::temp_dir().join("dwin_fat32_test.img");
    disk::make_image(&path, &files, 16, "DWIN").unwrap();
    let data = std::fs::read(&path).unwrap();
    assert_eq!(&data[510..512], &[0x55, 0xAA]);
    assert_eq!(data[446 + 4], 0x0C);
    let base = disk::PART_START * disk::SECTOR;
    let boot = &data[base..base + disk::SECTOR];
    assert_eq!(&boot[0..3], &[0xEB, 0x58, 0x90]);
    assert_eq!(&boot[82..90], b"FAT32   ");
    let bps = u16::from_le_bytes([boot[11], boot[12]]) as usize;
    let spc = boot[13] as usize;
    let reserved = u16::from_le_bytes([boot[14], boot[15]]) as usize;
    let fats = boot[16] as usize;
    let fat_sectors = u32::from_le_bytes([boot[36], boot[37], boot[38], boot[39]]) as usize;
    let first_data = reserved + fats * fat_sectors;
    let cluster = spc * bps;
    let fat_off = base + reserved * bps;
    let root = base + first_data * bps;
    let (label, attr, _, _) = fat_entry(&data, root);
    assert_eq!(attr, 0x08);
    assert_eq!(&label[..4], b"DWIN");
    let (name, attr, dir_cluster, _) = fat_entry(&data, root + 32);
    assert_eq!(attr, 0x10);
    assert_eq!(&name, b"DWIN_SET   ");
    let dir = base + first_data * bps + (dir_cluster as usize - 2) * cluster;
    let mut found = BTreeMap::new();
    for i in 0..4 {
        let (name, attr, start, size) = fat_entry(&data, dir + i * 32);
        if attr & 0x20 == 0 {
            continue;
        }
        let mut out = Vec::new();
        let mut c = start;
        while c >= 2 && c < 0x0FFF_FFF8 {
            let off = base + first_data * bps + (c as usize - 2) * cluster;
            out.extend_from_slice(&data[off..off + cluster]);
            let next = u32::from_le_bytes([
                data[fat_off + c as usize * 4],
                data[fat_off + c as usize * 4 + 1],
                data[fat_off + c as usize * 4 + 2],
                data[fat_off + c as usize * 4 + 3],
            ]);
            c = next & 0x0FFF_FFFF;
        }
        out.truncate(size as usize);
        let base = String::from_utf8_lossy(&name[..8]).trim_end().to_string();
        let ext = String::from_utf8_lossy(&name[8..]).trim_end().to_string();
        let short = if ext.is_empty() {
            base
        } else {
            format!("{base}.{ext}")
        };
        found.insert(short, out);
    }
    assert_eq!(found["13_TOUCH.BIN"], b"hello");
    assert_eq!(found["32_BACKG.ICL"], vec![b'x'; 9000]);
    assert_eq!(found["T5LCFG.CFG"], (0..48).collect::<Vec<u8>>());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn explicit_background_split_writes_two_libraries_and_manifest() {
    let dir = std::env::temp_dir().join("dwin_split_test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut pages = String::new();
    for i in 0..4 {
        let path = dir.join(format!("bg{i}.png"));
        ::image::RgbImage::from_pixel(100, 50, ::image::Rgb([(i * 40) as u8, 20, 30]))
            .save(&path)
            .unwrap();
        pages.push_str(&format!(
            "  - {{id: {i}, image: '{}'}}\n",
            path.to_string_lossy().replace('\\', "/")
        ));
    }
    let yaml = format!(
        "project:\n  name: s\n  screen: {{width: 100, height: 50}}\n\
         \x20 background_icl2: 33\n  background_split: 2\npages:\n{pages}"
    );
    let project_path = dir.join("project.yaml");
    std::fs::write(&project_path, yaml).unwrap();
    let p = Project::load(&project_path).unwrap();
    let out = dir.join("out");
    build::write_dwin_set(&p, &out.join("DWIN_SET")).unwrap();
    let one = icl::parse(&std::fs::read(out.join("DWIN_SET/32_background.icl")).unwrap()).unwrap();
    let two = icl::parse(&std::fs::read(out.join("DWIN_SET/33_background.icl")).unwrap()).unwrap();
    assert_eq!(one.keys().copied().collect::<Vec<u16>>(), vec![0, 1]);
    assert_eq!(two.keys().copied().collect::<Vec<u16>>(), vec![0, 2, 3]);
    let ui: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("ui.json")).unwrap()).unwrap();
    assert_eq!(ui["pages"]["3"], 33u64);
    assert_eq!(ui["pages"]["1"], 32u64);
    let _ = std::fs::remove_dir_all(&dir);
}

#[derive(Default)]
struct FakePanel {
    mem: Vec<u16>,
    out: Vec<u8>,
    flash: BTreeMap<u16, Vec<u8>>,
    order: Vec<u16>,
    writes: Vec<(u16, Vec<u16>)>,
    /// 'F' flash block, 'R' reset, 'V' version read, 'S' stop refresh, 'P' page.
    events: Vec<(char, u16)>,
}

impl FakePanel {
    fn new() -> FakePanel {
        FakePanel {
            mem: vec![0; 0x10000],
            ..Default::default()
        }
    }
}

impl Transport for FakePanel {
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
                    words.truncate(n);
                    self.writes.push((vp as u16, words.clone()));
                    self.mem[vp..vp + words.len()].copy_from_slice(&words);
                    if vp as u16 == dwin::protocol::VP_RESET
                        && words.as_slice() == dwin::protocol::RESET_MAGIC
                    {
                        self.events.push(('R', 0));
                    }
                    if vp as u16 == dwin::protocol::VP_STOP_REFRESH {
                        self.events.push(('S', 0));
                    }
                    if vp as u16 == dwin::protocol::VP_PAGE_SET && words.len() > 1 {
                        // the panel reports the page it switched to
                        self.mem[dwin::protocol::VP_PAGE_NOW as usize] = words[1];
                        self.events.push(('P', words[1]));
                    }
                    if vp as u16 == dwin::protocol::VP_EXTERNAL_FLASH
                        && words.first().copied() == Some(0x5A02)
                    {
                        let block = words[1];
                        let mut bytes = vec![0u8; dwin::client::FLASH_BLOCK * 2];
                        dwin::protocol::words_to_bytes(
                            &self.mem[dwin::client::STAGING_VP as usize
                                ..dwin::client::STAGING_VP as usize
                                    + dwin::client::FLASH_BLOCK / 2],
                            &mut bytes,
                        );
                        bytes.truncate(dwin::client::FLASH_BLOCK);
                        self.flash.insert(block, bytes);
                        self.order.push(block);
                        self.events.push(('F', block));
                        self.mem[dwin::protocol::VP_EXTERNAL_FLASH as usize] = 0;
                    }
                    self.out.extend_from_slice(
                        &dwin::protocol::FrameBuf::new(dwin::protocol::CMD_WRITE_VP, b"OK", false)
                            .as_slice(),
                    );
                }
                dwin::protocol::CMD_WRITE_CURVE => {
                    self.out.extend_from_slice(
                        &dwin::protocol::FrameBuf::new(
                            dwin::protocol::CMD_WRITE_CURVE,
                            b"OK",
                            false,
                        )
                        .as_slice(),
                    );
                }
                dwin::protocol::CMD_READ_VP => {
                    let vp = ((payload[0] as usize) << 8) | payload[1] as usize;
                    let n = payload[2] as usize;
                    if vp as u16 == dwin::protocol::VP_VERSION {
                        self.events.push(('V', vp as u16));
                    }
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
fn upload_freezes_before_full_display_then_reboots_and_continues() {
    let project = Project::load(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/demo/project.yaml"
    )))
    .unwrap();
    let files = build::build_all(&project).unwrap();
    let shared = std::rc::Rc::new(std::cell::RefCell::new(FakePanel::new()));
    let mut d = Display::new(SharedPanel(shared.clone()));
    let kept = build::upload(
        &mut d,
        &project,
        Some(&files),
        dwin::client::DEFAULT_BLOCK_DELAY_MS,
        None,
    )
    .unwrap();
    let panel = shared.borrow();
    assert_eq!(kept, vec![(30u16, "30_font.bin".to_string())]);

    let display = &files["14_display.bin"];
    let display_blocks = display.len().div_ceil(dwin::client::FLASH_BLOCK) as u16;
    let first = |event: char, block: u16| {
        panel
            .events
            .iter()
            .position(|e| *e == (event, block))
            .unwrap_or_else(|| panic!("missing event {event}{block}"))
    };

    // Full 14 is the first flash write; the keep font follows the reset.
    assert_eq!(panel.order[0], 14 * 8);
    assert_eq!(panel.order[1], 30 * 8);
    let display_events: Vec<u16> = panel
        .events
        .iter()
        .filter(|(kind, block)| *kind == 'F' && (14 * 8..14 * 8 + display_blocks).contains(block))
        .map(|(_, block)| *block)
        .collect();
    assert_eq!(display_events.len(), display_blocks as usize);
    assert_eq!(
        display_events,
        (14 * 8..14 * 8 + display_blocks).collect::<Vec<u16>>()
    );

    // freeze -> full 14 -> reset -> version read -> keep -> notice -> rest.
    let stop = first('S', 0);
    let reset = first('R', 0);
    let version = first('V', dwin::protocol::VP_VERSION);
    let keep = first('F', 30 * 8);
    let notice_page = project.notice_page.unwrap();
    let page_events: Vec<usize> = panel
        .events
        .iter()
        .enumerate()
        .filter(|(_, event)| **event == ('P', notice_page))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(page_events.len(), 2);
    assert!(stop < first('F', 14 * 8));
    assert!(first('F', 14 * 8) < reset);
    assert!(first('F', 14 * 8 + display_blocks - 1) < reset);
    assert!(reset < version);
    assert!(version < page_events[0]);
    assert!(page_events[0] < keep);
    assert!(keep < page_events[1]);

    // only after the notice is redrawn does the rest go in: 13, 22, then ICLs.
    let notice_done = page_events[1];
    let rest_start = panel.events[notice_done + 1..]
        .iter()
        .position(|(kind, _)| *kind == 'F')
        .map(|i| notice_done + 1 + i)
        .unwrap();
    assert_eq!(panel.events[rest_start], ('F', 13 * 8));
    assert!(!panel.events[version + 1..]
        .iter()
        .any(|(kind, block)| *kind == 'F' && *block >= 14 * 8 && *block < 14 * 8 + display_blocks));

    let progress: Vec<u16> = panel
        .writes
        .iter()
        .filter(|(vp, _)| *vp == project.notice_progress_vp)
        .map(|(_, words)| words[0])
        .collect();
    assert!(progress.contains(&0));
    assert!(progress.contains(&100));
    assert!(panel.writes.iter().any(|(vp, words)| {
        *vp == dwin::protocol::VP_PAGE_SET && words.get(1) == Some(&project.notice_page.unwrap())
    }));

    let mut slot14 = Vec::new();
    for i in 0..display_blocks {
        slot14.extend_from_slice(&panel.flash[&(14 * 8 + i)]);
    }
    assert_eq!(&slot14[..display.len()], &display[..]);
}

#[test]
fn upload_refuses_when_flash_is_busy() {
    let project = Project::load(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/demo/project.yaml"
    )))
    .unwrap();
    let files = build::build_all(&project).unwrap();
    let mut panel = FakePanel::new();
    panel.mem[dwin::protocol::VP_EXTERNAL_FLASH as usize] = 0x5A02;
    let shared = std::rc::Rc::new(std::cell::RefCell::new(panel));
    let mut d = Display::new(SharedPanel(shared.clone()));
    let err = build::upload(&mut d, &project, Some(&files), 20, None).unwrap_err();
    assert!(err.contains("busy"), "{}", err);
    assert!(shared.borrow().order.is_empty());
}

struct SharedPanel(std::rc::Rc<std::cell::RefCell<FakePanel>>);

impl Transport for SharedPanel {
    fn write(&mut self, data: &[u8]) -> dwin::Result<()> {
        self.0.borrow_mut().write(data)
    }
    fn read(&mut self, buf: &mut [u8]) -> dwin::Result<usize> {
        self.0.borrow_mut().read(buf)
    }
}

#[test]
fn chart_helpers_write_basic_graphics_frames() {
    let shared = std::rc::Rc::new(std::cell::RefCell::new(FakePanel::new()));
    let mut d = Display::new(SharedPanel(shared.clone()));
    charts::clear(&mut d, 0x5000, [0, 0, 99, 49], 0).unwrap();
    charts::bars(
        &mut d,
        0x5010,
        &[10, 50],
        [0, 0, 99, 49],
        100,
        0x07E0,
        None,
        2,
    )
    .unwrap();
    charts::push(&mut d, 0, &[123]).unwrap();
    let panel = shared.borrow();
    let graphics: Vec<&Vec<u16>> = panel
        .writes
        .iter()
        .filter(|(vp, _)| *vp == 0x5000)
        .map(|(_, words)| words)
        .collect();
    assert!(graphics.iter().any(|w| w.first() == Some(&0x0004)));
    assert!(graphics.iter().any(|w| w.first() == Some(&0xFF00)));
}

#[test]
fn project_rejects_unknown_widget_type() {
    let path = std::env::temp_dir().join("dwin_unknown_widget.yaml");
    std::fs::write(
        &path,
        "project: {name: x}\npages:\n  - id: 0\n    display:\n      - {type: no_such_widget}\n",
    )
    .unwrap();
    let err = Project::load(&path).unwrap_err();
    assert!(err.contains("unknown display type"), "{}", err);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn project_accepts_widgets_without_typed_constructors() {
    let path = std::env::temp_dir().join("dwin_generic_widgets.yaml");
    std::fs::write(
        &path,
        "project: {name: g}\npages:\n  - id: 0\n\
         \x20   touch:\n      - {type: popup_menu, area: [1, 2, 30, 40], vp: 0x5000}\n\
         \x20   display:\n      - {type: qr_code, vp: 0x5001, x: 1, y: 2, unit_pixels: 4}\n",
    )
    .unwrap();
    let p = Project::load(&path).unwrap();
    let t13 = build::build_13(&p).unwrap();
    assert_eq!(&t13[0x0E..0x10], &[0xFE, 0x01]); // popup_menu code
    let t14 = build::build_14(&p).unwrap();
    let recs = page_records(&t14, 0);
    assert_eq!(recs[0][1], 0x25); // qr_code
    let _ = std::fs::remove_file(&path);
}

#[test]
fn bar_vp_rt_uses_spec_offset() {
    let rec = display::bar(
        0x5001,
        [2, 3, 90, 40],
        0x07E0,
        0x2104,
        0xFFFF,
        0,
        100,
        0,
        true,
        0x5002,
    )
    .unwrap();
    assert_eq!(rec[0x1D], 0, "reserved byte at 0x1D");
    assert_eq!(u16::from_be_bytes([rec[0x1E], rec[0x1F]]), 0x5002);
}
