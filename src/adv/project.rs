//! Declarative project description (YAML) -> in-memory model.

use crate::adv::spec;
use serde_yaml::{Mapping, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Error type for project loading.
pub type ProjectError = String;

/// One screen.
#[derive(Debug, Clone)]
pub struct Page {
    pub id: u16,
    pub image: Option<PathBuf>,
    pub touch: Vec<Mapping>,
    pub display: Vec<Mapping>,
}

/// A `fonts:` entry: either a `ttf:` rasterised at build time or a prebuilt `file:` library,
/// plus the glyph cell the notice page checks against.
#[derive(Debug, Clone)]
pub struct FontSpec {
    pub id: u16,
    pub file: Option<PathBuf>,
    pub ttf: Option<PathBuf>,
    pub width: u16,
    pub height: u16,
    /// "cp1251" for an 8-bit library or "gb2312" for a sparse double-byte one.
    pub table: String,
}

/// Colours the compiler itself paints with (the generated "updating" page). A project
/// overrides them under `project.theme`; the stock look lives in [`Theme::default`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Notice page background.
    pub bg: u16,
    /// Progress bar fill.
    pub accent: u16,
    /// Progress bar trough.
    pub track: u16,
    /// Text and the percentage.
    pub ink: u16,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            bg: 0x0841,
            accent: 0x07E0,
            track: 0x2104,
            ink: 0xFFFF,
        }
    }
}

impl Theme {
    /// Applies one colour by its YAML key.
    fn set(&mut self, key: &str, v: u16) -> Result<(), ProjectError> {
        match key {
            "bg" => self.bg = v,
            "accent" => self.accent = v,
            "track" => self.track = v,
            "ink" => self.ink = v,
            other => {
                return Err(
                    format!("unknown theme key {other:?}; known: bg, accent, track, ink").into(),
                )
            }
        }
        Ok(())
    }
}

/// A loaded project.
#[derive(Debug, Clone)]
pub struct Project {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub direction: u16,
    pub background_icl: u8,
    pub icon_icl: u8,
    /// Second background library for pages from `background_split` on; 0 disables it.
    pub background_icl2: u8,
    /// First page id that lives in `background_icl2`.
    pub background_split: u8,
    /// Pick the split automatically when one library overflows its 256 KiB slot.
    pub auto_split: bool,
    pub jpeg_quality: u8,
    pub jpeg_quality_icons: u8,
    pub jpeg_min_quality: u8,
    /// "t5l1" or "t5l2".
    pub image_limit: String,
    /// Generated "updating" page, `None` when disabled.
    pub notice_page: Option<u16>,
    pub notice_progress_vp: u16,
    pub notice_text_vp: u16,
    pub notice_clear_vp: u16,
    /// Separate one-character VP for the `%` unit (the data widget clips its own).
    pub notice_unit_vp: u16,
    /// Title of the notice page, CP1251-encoded when written into 22.bin. Newlines split it
    /// into up to 3 lines, each at its own VP.
    pub notice_text: String,
    /// `notice_text` split into its non-empty lines, at most 3.
    pub notice_lines: Vec<String>,
    /// Extra pixels between glyphs of the notice title.
    pub notice_dis: u8,
    /// Font library of the notice title; 0 keeps the kernel ASCII font.
    pub notice_font: u8,
    /// Glyph cell of the notice title, must equal the cell of `notice_font`.
    pub notice_size: (u16, u16),
    /// Generated boot page id (always 0) when `splash:` is enabled.
    pub splash_page: Option<u16>,
    /// Page the host shows once its UART session is up.
    pub splash_work_page: Option<u16>,
    pub splash_title: String,
    pub splash_text: String,
    pub splash_color: u16,
    pub splash_bg: u16,
    /// Font library of the splash text; 0 keeps the kernel ASCII font.
    pub splash_font: u8,
    pub splash_text_vp: u16,
    pub splash_clear_vp: u16,
    pub splash_x: u16,
    pub splash_y: u16,
    pub splash_size: (u16, u16),
    /// `splash_title` plus the non-empty `splash_text` lines, at most 6.
    pub splash_lines: Vec<String>,
    pub splash_line_gap: u16,
    /// Look of the screens the compiler generates itself.
    pub theme: Theme,
    /// Flash slots the uploader must leave alone.
    pub keep_slots: BTreeSet<u16>,
    pub settings: Mapping,
    pub variables: BTreeMap<u16, Value>,
    pub pages: Vec<Page>,
    pub backgrounds: BTreeMap<u16, PathBuf>,
    pub icons: BTreeMap<u16, PathBuf>,
    /// Prebuilt font libraries: `libraries.fonts`.
    pub fonts: BTreeMap<u16, PathBuf>,
    /// `fonts:` entries carrying a library file per slot.
    pub font_specs: Vec<FontSpec>,
    pub cfg_base: Option<Vec<u8>>,
    pub base_dir: PathBuf,
    /// `languages.table`: language -> key -> text. Widgets say `lang: <key>` and get
    /// their VP from [`crate::adv::build::language_vps`].
    pub languages: BTreeMap<String, BTreeMap<String, String>>,
    pub lang_default: String,
    pub lang_vp_base: u16,
    pub lang_vp_words: u16,
    /// One 16-bit word (11109 = v1, month 11, build 9) kept in `version_vp`.
    pub version: u16,
    pub version_vp: u16,
}

impl Project {
    /// Reads and validates a project file.
    pub fn load(path: &Path) -> Result<Project, ProjectError> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let root: Value = serde_yaml::from_str(&text).map_err(|e| e.to_string())?;
        let base_dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let top = root.get("project").cloned().unwrap_or(Value::Null);
        // `notice_font` selects a generated 8-bit (CP1251) library, which is what makes a
        // Russian title possible; 0 keeps the kernel ASCII font.
        let notice_font = num_or(&top, "notice_font", 0) as u8;
        // Scalar, [w, h] and a 1-element list are all accepted.
        let notice_size = match top.get("notice_size") {
            None | Some(Value::Null) if notice_font == 0 => (24, 24),
            None | Some(Value::Null) => (16, 16),
            Some(v) => {
                let seq = v.as_sequence();
                let first = num(seq.and_then(|s| s.first()).unwrap_or(v))? as u16;
                let second = match seq.and_then(|s| s.get(1)) {
                    Some(x) => num(x)? as u16,
                    None => first,
                };
                (first, second)
            }
        };
        let notice_text = str_or(&top, "notice_text", crate::adv::build::NOTICE_TEXT);
        let notice_lines: Vec<String> = notice_text
            .split('\n')
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect();
        if notice_lines.len() > 3 {
            return Err("notice_text supports at most 3 lines".into());
        }
        if notice_lines.iter().any(|l| cp1251(l).len() > 30) {
            return Err("each notice_text line must fit 30 bytes".into());
        }

        let mut p = Project {
            name: str_or(&top, "name", "project"),
            width: 320,
            height: 480,
            direction: num_or(&top, "direction", 0) as u16,
            background_icl: num_or(&top, "background_icl", 32) as u8,
            icon_icl: num_or(&top, "icon_icl", 48) as u8,
            background_icl2: num_or(&top, "background_icl2", 0) as u8,
            background_split: num_or(&top, "background_split", 0) as u8,
            auto_split: top
                .get("auto_split")
                .is_some_and(|v| v == &Value::Bool(true)),
            jpeg_quality: num_or(&top, "jpeg_quality", 90) as u8,
            jpeg_quality_icons: num_or(&top, "jpeg_quality_icons", num_or(&top, "jpeg_quality", 90))
                as u8,
            jpeg_min_quality: num_or(&top, "jpeg_min_quality", 60) as u8,
            image_limit: str_or(&top, "image_limit", "t5l1").to_lowercase(),
            notice_page: match top.get("notice_page") {
                None => Some(250),
                Some(Value::Bool(true)) => Some(250),
                Some(Value::Bool(false)) => None,
                Some(Value::String(s)) if s == "false" || s == "off" => None,
                Some(v) => Some(num(v)? as u16),
            },
            notice_progress_vp: num_or(&top, "notice_progress_vp", 0x5F00) as u16,
            notice_text_vp: num_or(&top, "notice_text_vp", 0x5F10) as u16,
            notice_clear_vp: num_or(&top, "notice_clear_vp", 0x5E00) as u16,
            notice_unit_vp: num_or(&top, "notice_unit_vp", 0x5E80) as u16,
            notice_text,
            notice_lines,
            notice_dis: num_or(&top, "notice_dis", 0) as u8,
            notice_font,
            notice_size,
            splash_page: None,
            splash_work_page: None,
            splash_title: String::new(),
            splash_text: String::new(),
            splash_color: 0xFFFF,
            splash_bg: 0x0000,
            splash_font: 0,
            splash_text_vp: 0x5F60,
            splash_clear_vp: 0x5EF0,
            splash_x: 20,
            splash_y: 0,
            splash_size: (24, 24),
            splash_lines: Vec::new(),
            splash_line_gap: 0,
            theme: {
                let mut theme = Theme::default();
                if let Some(map) = top.get("theme") {
                    let map = map.as_mapping().ok_or("project.theme must be a mapping")?;
                    for (k, v) in map {
                        let k = k.as_str().unwrap_or_default();
                        // the application's own keys (logo, font, ...) are not ours to paint
                        if matches!(k, "bg" | "accent" | "track" | "ink") {
                            theme.set(k, color(v)?)?;
                        }
                    }
                }
                theme
            },
            keep_slots: top
                .get("keep_slots")
                .and_then(|v| v.as_sequence())
                .map(|seq| {
                    seq.iter()
                        .filter_map(|v| num(v).ok().map(|n| n as u16))
                        .collect()
                })
                .unwrap_or_default(),
            settings: top
                .get("settings")
                .and_then(|s| s.as_mapping())
                .cloned()
                .unwrap_or_default(),
            variables: BTreeMap::new(),
            pages: Vec::new(),
            backgrounds: BTreeMap::new(),
            icons: BTreeMap::new(),
            fonts: BTreeMap::new(),
            font_specs: Vec::new(),
            cfg_base: None,
            base_dir: base_dir.clone(),
            languages: BTreeMap::new(),
            lang_default: String::new(),
            lang_vp_base: 0x6000,
            lang_vp_words: 40,
            version: 0,
            version_vp: 0x63A0,
        };
        if let Some(screen) = top.get("screen") {
            p.width = num_or(screen, "width", 320) as u32;
            p.height = num_or(screen, "height", 480) as u32;
        }

        if let Some(vars) = root.get("variables").and_then(|v| v.as_mapping()) {
            for (k, v) in vars {
                let vp = match k {
                    Value::Number(n) => n.as_u64().unwrap_or(0) as u16,
                    Value::String(s) => parse_num(s)? as u16,
                    _ => 0,
                };
                p.variables.insert(vp, v.clone());
            }
        }

        // `languages.table` is language -> key -> text; widgets carry `lang: <key>`.
        if let Some(lang) = root.get("languages") {
            let base = num_or(lang, "vp_base", 0) as u16;
            if base != 0 {
                p.lang_vp_base = base;
            }
            let words = num_or(lang, "vp_words", 0) as u16;
            if words != 0 {
                p.lang_vp_words = words;
            }
            let has_table = lang.get("table").is_some_and(|t| !t.is_null());
            if let Some(table) = lang.get("table").and_then(|t| t.as_mapping()) {
                for (name, texts) in table {
                    let name = name
                        .as_str()
                        .ok_or("languages.table: a language name must be a string")?;
                    let texts = texts
                        .as_mapping()
                        .ok_or_else(|| format!("language {:?}: expected a key map", name))?;
                    let mut entries = BTreeMap::new();
                    for (key, text) in texts {
                        let key = key.as_str().ok_or_else(|| {
                            format!("language {:?}: a key must be a string", name)
                        })?;
                        let text = text.as_str().ok_or_else(|| {
                            format!("language {:?}: text of {:?} must be a string", name, key)
                        })?;
                        entries.insert(key.to_string(), text.to_string());
                    }
                    p.languages.insert(name.to_string(), entries);
                }
            }
            if has_table {
                p.lang_default = str_or(lang, "default", "");
                if p.lang_default.is_empty() {
                    return Err("languages.default is required".into());
                }
                let default = p.languages.get(&p.lang_default).ok_or_else(|| {
                    format!("languages.default {:?} is not in the table", p.lang_default)
                })?;
                let want: Vec<&String> = default.keys().collect();
                for (name, texts) in &p.languages {
                    if let Some(missing) = want.iter().find(|k| !texts.contains_key(**k)) {
                        return Err(format!("language {:?} misses {:?}", name, missing));
                    }
                }
            }
        }
        p.version = parse_version(top.get("version"))?;
        // an explicit 0 keeps the default, as in the Go and Python compilers
        let version_vp = num_or(&top, "version_vp", 0);
        if version_vp != 0 {
            p.version_vp = version_vp as u16;
        }

        if let Some(libs) = root.get("libraries") {
            if let Some(bg) = libs.get("background").and_then(|v| v.as_mapping()) {
                for (k, v) in bg {
                    let id = key_num(k)? as u16;
                    if let Some(path) = v.as_str() {
                        p.backgrounds.insert(id, base_dir.join(path));
                    }
                }
            }
            if let Some(ic) = libs.get("icons").and_then(|v| v.as_mapping()) {
                for (k, v) in ic {
                    let id = key_num(k)? as u16;
                    if let Some(path) = v.as_str() {
                        p.icons.insert(id, base_dir.join(path));
                    }
                }
            }
            if let Some(fs) = libs.get("fonts").and_then(|v| v.as_mapping()) {
                for (k, v) in fs {
                    let id = key_num(k)? as u16;
                    if let Some(path) = v.as_str() {
                        p.fonts.insert(id, base_dir.join(path));
                    }
                }
            }
            if let Some(cfg) = libs.get("cfg_base").and_then(|v| v.as_str()) {
                p.cfg_base = Some(std::fs::read(base_dir.join(cfg)).map_err(|e| e.to_string())?);
            }
        }

        if let Some(pages) = root.get("pages").and_then(|v| v.as_sequence()) {
            for page in pages {
                let id = num_or(page, "id", 0) as u16;
                if id > 255 {
                    return Err(format!("page id {} out of range 0..255", id));
                }
                let image = page
                    .get("image")
                    .and_then(|v| v.as_str())
                    .map(|s| base_dir.join(s));
                if let Some(img) = &image {
                    if !img.exists() {
                        return Err(format!("page {}: image not found: {}", id, img.display()));
                    }
                }
                // two blocks with the same id silently keep the last one; that already
                // cost us a page that looked updated but built as the old layout
                if p.pages.iter().any(|pg: &Page| pg.id == id) {
                    return Err(format!("page id {id} is defined twice").into());
                }
                let touch = widgets(page, "touch");
                let display = widgets(page, "display");
                for widget in &display {
                    validate_widget_type(widget, id, true)?;
                }
                for widget in &touch {
                    validate_widget_type(widget, id, false)?;
                }
                p.pages.push(Page {
                    id,
                    image,
                    touch,
                    display,
                });
            }
        }
        if p.pages.is_empty() {
            return Err("project has no pages".into());
        }
        // Optional boot splash: the kernel always powers up on page 0, so the compiler
        // generates an information page there and the host leaves it with `show_work_page`.
        let mut splash_size: Option<(u16, u16)> = None;
        if let Some(splash) = top.get("splash").filter(|v| match v {
            // An empty or false value disables the splash, as in the Python compiler.
            Value::Null | Value::Bool(false) => false,
            Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
            Value::String(s) => !s.is_empty(),
            Value::Sequence(s) => !s.is_empty(),
            Value::Mapping(m) => !m.is_empty(),
            _ => true,
        }) {
            let splash = splash.as_mapping().ok_or("splash must be a mapping")?;
            if field_num(splash, "page", 0) != 0 {
                return Err("splash.page must be 0: the kernel always boots page 0".into());
            }
            if p.pages.iter().any(|pg| pg.id == 0) {
                return Err("splash uses page 0; move the first project page to id 1".into());
            }
            let work = field_num(splash, "work_page", 1);
            if work == 0 || !p.pages.iter().any(|pg| i64::from(pg.id) == work) {
                return Err(format!("splash.work_page {work} is not a defined page"));
            }
            if p.notice_page == Some(0) {
                return Err("splash and notice_page cannot both use page 0".into());
            }
            let theme = top.get("theme");
            let theme_color = |key: &str, def: u16| -> Result<u16, ProjectError> {
                match theme.and_then(|t| t.get(key)).filter(|v| !v.is_null()) {
                    Some(v) => color(v),
                    None => Ok(def),
                }
            };
            p.splash_page = Some(0);
            p.splash_work_page = Some(work as u16);
            p.splash_title = field_str(splash, "title", &p.name);
            p.splash_text = field_str(splash, "text", "Waiting for the application...");
            p.splash_color = match splash.get("color") {
                Some(v) => color(v)?,
                None => theme_color("ink", 0xFFFF)?,
            };
            p.splash_bg = match splash.get("bg") {
                Some(v) => color(v)?,
                None => theme_color("bg", 0x0000)?,
            };
            p.splash_font = field_num(splash, "font", 0) as u8;
            p.splash_text_vp = field_num(splash, "text_vp", 0x5F60) as u16;
            p.splash_clear_vp = field_num(splash, "clear_vp", 0x5EF0) as u16;
            p.splash_x = field_num(splash, "x", 20) as u16;
            p.splash_y = field_num(splash, "y", p.height as i64 / 3) as u16;
            splash_size = match splash.get("size") {
                None | Some(Value::Null) => None,
                Some(Value::Sequence(seq)) => {
                    let first = num(seq.first().unwrap_or(&Value::Null))? as u16;
                    let second = match seq.get(1) {
                        Some(v) => num(v)? as u16,
                        None => first,
                    };
                    Some((first, second))
                }
                Some(v) => {
                    let n = num(v)? as u16;
                    Some((n, n))
                }
            };
            p.splash_lines = std::iter::once(p.splash_title.clone())
                .chain(
                    p.splash_text
                        .split('\n')
                        .filter(|l| !l.trim().is_empty())
                        .map(str::to_string),
                )
                .collect();
            if p.splash_lines.len() > 4 {
                return Err("splash title+text supports at most 4 lines".into());
            }
            for line in &p.splash_lines {
                if cp1251(line).len() > 30 {
                    return Err("each splash line must fit 30 bytes".into());
                }
                // The kernel font is ASCII-only; Cyrillic needs a generated library.
                if p.splash_font == 0 && line.chars().any(|c| c as u32 > 0x7F) {
                    return Err(
                        "splash text is non-ASCII; set splash.font to a generated font".into(),
                    );
                }
            }
            p.splash_line_gap = field_num(splash, "line_gap", 0) as u16;
        }
        // `fonts:` entries are rasterised from `ttf:` or name a prebuilt `file:` library.
        if let Some(list) = root.get("fonts").and_then(|v| v.as_sequence()) {
            for spec in list {
                let id = num_or(spec, "id", 0) as u16;
                // Cell size: width falls back to height and vice versa, both default to 16.
                let width = num_or(spec, "width", num_or(spec, "height", 16)) as u16;
                let height = num_or(spec, "height", num_or(spec, "width", 16)) as u16;
                let path_of = |key: &str| -> Option<PathBuf> {
                    spec.get(key)
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| base_dir.join(s))
                };
                let ttf = path_of("ttf");
                let file = path_of("file");
                if ttf.is_none() && file.is_none() {
                    return Err(format!("font {}: needs `ttf:` or `file:`", id));
                }
                for (kind, path) in [("ttf", &ttf), ("file", &file)] {
                    if let Some(path) = path {
                        if !path.exists() {
                            return Err(format!(
                                "font {}: {} not found: {}",
                                id,
                                kind,
                                path.display()
                            ));
                        }
                    }
                }
                p.font_specs.push(FontSpec {
                    id,
                    file,
                    ttf,
                    width,
                    height,
                    table: str_or(spec, "table", "cp1251").to_lowercase(),
                });
            }
        }
        if p.splash_page.is_some() {
            if p.splash_font != 0 {
                let f = p
                    .font_specs
                    .iter()
                    .find(|f| f.id == u16::from(p.splash_font))
                    .ok_or_else(|| {
                        format!(
                            "splash.font {} has no matching `fonts:` entry",
                            p.splash_font
                        )
                    })?;
                let cell = (f.width, f.height);
                if let Some(size) = splash_size.filter(|s| *s != cell) {
                    return Err(format!(
                        "splash.size {:?} != font {} cell {:?}",
                        size, p.splash_font, cell
                    ));
                }
                p.splash_size = cell;
            } else if let Some(size) = splash_size {
                p.splash_size = size;
            }
            if p.splash_line_gap == 0 {
                p.splash_line_gap = p.splash_size.1 + 8;
            }
            let last_vp = u32::from(p.splash_text_vp) + (p.splash_lines.len() as u32 - 1) * 0x20;
            if last_vp >= u32::from(p.lang_vp_base) {
                return Err(format!(
                    "splash text VPs reach {last_vp:#06x}, at/after languages.vp_base {:#06x}; \
                     lower splash.text_vp",
                    p.lang_vp_base
                ));
            }
        }
        if p.notice_font != 0 {
            let f = p
                .font_specs
                .iter()
                .find(|f| f.id == u16::from(p.notice_font))
                .ok_or_else(|| {
                    format!(
                        "notice_font {} has no matching `fonts:` entry",
                        p.notice_font
                    )
                })?;
            // The kernel reads glyph bytes at this stride, so a mismatch renders solid blocks.
            if (f.width, f.height) != p.notice_size {
                return Err(format!(
                    "notice_size {:?} != font {} cell {:?}",
                    p.notice_size,
                    p.notice_font,
                    (f.width, f.height)
                ));
            }
        }
        if let Some(n) = p.notice_page {
            if !(1..=255).contains(&n) {
                return Err("notice_page must be 1..255".into());
            }
            if p.pages.iter().any(|pg| pg.id == n) {
                return Err(format!("notice_page {} collides with a project page", n));
            }
        }
        if !(1..=100).contains(&p.jpeg_quality) || !(1..=100).contains(&p.jpeg_quality_icons) {
            return Err("jpeg quality must be 1..100".into());
        }
        if !(1..=100).contains(&p.jpeg_min_quality) {
            return Err("jpeg_min_quality must be 1..100".into());
        }
        if p.image_limit != "t5l1" && p.image_limit != "t5l2" {
            return Err("image_limit must be t5l1 or t5l2".into());
        }
        for (name, icl) in [
            ("background_icl", p.background_icl),
            ("background_icl2", p.background_icl2),
            ("icon_icl", p.icon_icl),
        ] {
            if icl != 0 && !(16..=63).contains(&icl) {
                return Err(format!(
                    "{name} {icl} out of range 16..63 (font/data slots)"
                ));
            }
        }
        if p.background_icl2 != 0 {
            if p.background_icl2 == p.background_icl {
                return Err("background_icl2 equals background_icl".into());
            }
            if p.background_split == 0 && !p.auto_split {
                return Err("background_split is required when background_icl2 is set".into());
            }
        } else if p.background_split != 0 {
            return Err("background_split is set but background_icl2 is zero".into());
        }
        if p.auto_split && p.background_icl2 == 0 {
            p.background_icl2 = if p.background_icl != 33 { 33 } else { 34 };
        }
        Ok(p)
    }

    /// Loads a project and rewrites its widget coordinates onto a w x h canvas.
    /// `project.screen` in the YAML is the space the layout was written in; this is how
    /// one project builds for any panel.
    pub fn load_scaled(path: &Path, w: u32, h: u32) -> Result<Project, ProjectError> {
        let mut p = Project::load(path)?;
        p.scale_pages(w, h)?;
        Ok(p)
    }

    /// Scales x/y/area/box from the design canvas onto w x h. Font cells, sizes, digit
    /// counts and curve scaling stay untouched: only where a widget sits changes.
    /// Rounding is integer round-half-up, the same expression in all three compilers.
    pub fn scale_pages(&mut self, w: u32, h: u32) -> Result<(), ProjectError> {
        let (dw, dh) = (self.width, self.height);
        if w == 0 || h == 0 || dw == 0 || dh == 0 {
            return Err("screen must be WxH with positive numbers".into());
        }
        if (w, h) == (dw, dh) {
            return Ok(());
        }
        let at = |v: &Value, num: u32, den: u32| -> Result<i64, ProjectError> {
            let n = key_num(v)?;
            Ok((2 * n * i64::from(num) + i64::from(den)) / (2 * i64::from(den)))
        };
        for page in self.pages.iter_mut() {
            for widgets in [&mut page.touch, &mut page.display] {
                for widget in widgets.iter_mut() {
                    for (key, num, den) in [("x", w, dw), ("y", h, dh)] {
                        if let Some(value) = widget.get(key).cloned() {
                            let n = at(&value, num, den)?;
                            widget.insert(Value::from(key), Value::from(n));
                        }
                    }
                    for (key, axes) in [("area", [w, h, w, h]), ("box", [w, h, w, h])] {
                        let Some(value) = widget.get(key).cloned() else {
                            continue;
                        };
                        let Some(items) = value.as_sequence() else {
                            continue;
                        };
                        if items.len() != 4 {
                            continue;
                        }
                        let dens = [dw, dh, dw, dh];
                        let mut out = Vec::with_capacity(4);
                        for (i, item) in items.iter().enumerate() {
                            out.push(Value::from(at(item, axes[i], dens[i])?));
                        }
                        widget.insert(Value::from(key), Value::Sequence(out));
                    }
                }
            }
        }
        self.width = w;
        self.height = h;
        Ok(())
    }

    /// VP holding notice line `index`; 0x20 apart, which skips the graphics list at +0x10.
    pub fn notice_line_vp(&self, index: usize) -> u16 {
        self.notice_text_vp + index as u16 * 0x20
    }

    /// VP holding splash line `index`; same spacing as the notice lines.
    pub fn splash_line_vp(&self, index: usize) -> u16 {
        self.splash_text_vp + index as u16 * 0x20
    }
}

/// Rejects an unknown widget type at load time, like the Python compiler. `key`,
/// `basic` and `keyboard` are special touch types expanded by the compiler.
fn validate_widget_type(widget: &Mapping, page: u16, display: bool) -> Result<(), ProjectError> {
    match widget.get(Value::String("type".into())) {
        Some(Value::String(name)) => {
            if !display && matches!(name.as_str(), "key" | "basic" | "keyboard") {
                return Ok(());
            }
            let checked = if display {
                spec::display_type(name).map(|_| ())
            } else {
                spec::touch_type(name).map(|_| ())
            };
            checked.map_err(|e| format!("page {page}: {e}"))
        }
        Some(Value::Number(n)) => {
            let code = n.as_u64().unwrap_or(0) as u16;
            let checked = if display {
                spec::display_code(code).map(|_| ())
            } else {
                spec::touch_code(code).map(|_| ())
            };
            checked.map_err(|e| format!("page {page}: {e}"))
        }
        _ => Err(format!("page {page}: widget needs a type")),
    }
}

fn widgets(page: &Value, key: &str) -> Vec<Mapping> {
    page.get(key)
        .and_then(|v| v.as_sequence())
        .map(|seq| seq.iter().filter_map(|w| w.as_mapping().cloned()).collect())
        .unwrap_or_default()
}

fn key_num(v: &Value) -> Result<i64, ProjectError> {
    match v {
        Value::Number(n) => Ok(n.as_i64().unwrap_or(0)),
        Value::String(s) => parse_num(s),
        _ => Err("expected a numeric key".into()),
    }
}

fn parse_num(s: &str) -> Result<i64, ProjectError> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i64::from_str_radix(hex, 16).map_err(|_| format!("not a number: {}", s));
    }
    t.parse::<i64>().map_err(|_| format!("not a number: {}", s))
}

/// `11109` or `"1.11.09"` / `"1.11.9"` -> major.mm.bb packed into one word, so 11109
/// (Nov, 9th) sorts above 11101 (Nov, 1st).
fn parse_version(v: Option<&Value>) -> Result<u16, ProjectError> {
    let Some(v) = v else { return Ok(0) };
    match v {
        Value::Null => Ok(0),
        Value::Number(n) => match n.as_i64() {
            Some(i) => check_version(i),
            None => match n.as_f64() {
                Some(f) if f.fract() == 0.0 => check_version(f as i64),
                _ => Err(format!(
                    "version {} is not whole",
                    v.as_f64().unwrap_or(0.0)
                )),
            },
        },
        Value::String(s) => {
            let mut nums = Vec::new();
            for part in s.replace('-', ".").split('.') {
                if part.is_empty() {
                    continue;
                }
                let n = part
                    .parse::<i64>()
                    .map_err(|_| format!("version {:?}: not a number", s))?;
                nums.push(n);
            }
            if nums.is_empty() || nums.len() > 3 {
                return Err(format!("version {:?} must be major[.month[.build]]", s));
            }
            let (major, month, build) = (
                nums[0],
                nums.get(1).copied().unwrap_or(0),
                nums.get(2).copied().unwrap_or(0),
            );
            if major > 9 || month > 99 || build > 99 {
                return Err(format!("version {:?} does not fit major.mm.bb", s));
            }
            check_version(major * 10000 + month * 100 + build)
        }
        other => Err(format!("version {:?}: unsupported type", other)),
    }
}

fn check_version(v: i64) -> Result<u16, ProjectError> {
    u16::try_from(v).map_err(|_| format!("version {} must fit one 16-bit word", v))
}

/// Reads a string field from a mapping value.
pub fn str_or(map: &Value, key: &str, def: &str) -> String {
    match map.get(key) {
        Some(Value::String(s)) => s.clone(),
        _ => def.to_string(),
    }
}

/// Reads a numeric value from a YAML value.
pub fn num(v: &Value) -> Result<i64, ProjectError> {
    match v {
        Value::Number(n) => Ok(n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0)),
        Value::String(s) => parse_num(s),
        _ => Err(format!("expected a number, got {:?}", v)),
    }
}

/// Reads a numeric field with a default.
pub fn num_or(map: &Value, key: &str, def: i64) -> i64 {
    match map.get(key) {
        Some(Value::Null) | None => def,
        Some(v) => num(v).unwrap_or(def),
    }
}

/// Reads a field from a widget mapping.
pub fn field_num(m: &Mapping, key: &str, def: i64) -> i64 {
    match m.get(Value::String(key.to_string())) {
        Some(Value::Null) | None => def,
        Some(v) => num(v).unwrap_or(def),
    }
}

/// Reads a boolean field.
pub fn field_bool(m: &Mapping, key: &str, def: bool) -> bool {
    match m.get(Value::String(key.to_string())) {
        Some(Value::Bool(b)) => *b,
        _ => def,
    }
}

/// Reads a string field.
pub fn field_str(m: &Mapping, key: &str, def: &str) -> String {
    match m.get(Value::String(key.to_string())) {
        Some(Value::String(s)) => s.clone(),
        _ => def.to_string(),
    }
}

/// Parses "#RRGGBB", "RRGGBB", RGB565 or RGB888 into a panel colour.
pub fn color(v: &Value) -> Result<u16, ProjectError> {
    match v {
        Value::Number(n) => {
            let raw = n.as_i64().unwrap_or(0);
            if raw <= 0xFFFF {
                Ok(raw as u16)
            } else {
                Ok(crate::adv::display::rgb565(raw as u32))
            }
        }
        Value::String(s) => {
            let t = s.trim_start_matches('#');
            if t.len() != 6 {
                return Err(format!("colour must be #RRGGBB, got {}", s));
            }
            let rgb = u32::from_str_radix(t, 16).map_err(|_| format!("bad colour {}", s))?;
            Ok(crate::adv::display::rgb565(rgb))
        }
        _ => Err("bad colour value".into()),
    }
}

pub use crate::encoding::{cp1251, cp1251_char};

/// Reads a colour field with a default.
pub fn field_color(m: &Mapping, key: &str, def: u16) -> u16 {
    match m.get(Value::String(key.to_string())) {
        Some(v) => color(v).unwrap_or(def),
        None => def,
    }
}

/// Reads a widget's 4-element geometry array.
pub fn field_area(m: &Mapping, key: &str) -> Result<[u16; 4], ProjectError> {
    let seq = m
        .get(Value::String(key.to_string()))
        .and_then(|v| v.as_sequence())
        .ok_or_else(|| format!("missing {} [xs, ys, xe, ye]", key))?;
    if seq.len() != 4 {
        return Err(format!("{} needs four values", key));
    }
    let mut out = [0u16; 4];
    for (i, v) in seq.iter().enumerate() {
        out[i] = num(v)? as u16;
    }
    Ok(out)
}

/// Reads a 4-element array with a default.
pub fn field_area_or(m: &Mapping, key: &str, def: [u16; 4]) -> [u16; 4] {
    field_area(m, key).unwrap_or(def)
}

/// Reads an `icon: [min, max, lib]` triple.
pub fn field_icon(m: &Mapping) -> (u16, u16, u8) {
    match m
        .get(Value::String("icon".to_string()))
        .and_then(|v| v.as_sequence())
    {
        Some(seq) if seq.len() == 3 => (
            num(&seq[0]).unwrap_or(0) as u16,
            num(&seq[1]).unwrap_or(0) as u16,
            num(&seq[2]).unwrap_or(48) as u8,
        ),
        _ => (0, 0, 48),
    }
}

/// Reads a `limit: [min, max]` pair.
pub fn field_limit(m: &Mapping) -> Option<(i32, i32)> {
    match m
        .get(Value::String("limit".to_string()))
        .and_then(|v| v.as_sequence())
    {
        Some(seq) if seq.len() == 2 => {
            let a = num(&seq[0]).ok()? as i32;
            let b = num(&seq[1]).ok()? as i32;
            Some((a, b))
        }
        _ => None,
    }
}
