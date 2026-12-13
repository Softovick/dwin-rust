//! Widget tables for 13.bin and 14.bin, embedded from `spec/widgets.json`.
//!
//! Every documented display and touch control is described by a record size and the byte
//! offset of each field, so the YAML compiler needs no hand written constructor per type.

use std::collections::BTreeMap;
use std::sync::LazyLock;

/// One field of a control record.
#[derive(Debug, Clone)]
pub struct Field {
    /// Empty for padding; such fields are never written.
    pub name: String,
    pub offset: usize,
    pub len: usize,
    pub kind: String,
}

/// One control type.
#[derive(Debug, Clone)]
pub struct Entry {
    pub code: u16,
    pub size: usize,
    /// Word count stored in `Len_Dsc`; display records only.
    pub len_dsc: Option<u16>,
    pub fields: Vec<Field>,
}

/// Both widget tables.
pub struct Tables {
    pub display: BTreeMap<String, Entry>,
    pub touch: BTreeMap<String, Entry>,
}

const WIDGETS: &str = include_str!("../../spec/widgets.json");

fn tables() -> &'static Tables {
    static TABLES: LazyLock<Tables> = LazyLock::new(|| {
        let root: serde_json::Value =
            serde_json::from_str(WIDGETS).expect("embedded spec/widgets.json is valid JSON");
        let parse = |key: &str| -> BTreeMap<String, Entry> {
            let map = root[key].as_object().expect("widget table is an object");
            map.iter()
                .map(|(name, raw)| {
                    let fields = raw["fields"]
                        .as_array()
                        .expect("fields array")
                        .iter()
                        .map(|f| Field {
                            name: f["name"].as_str().unwrap_or_default().to_string(),
                            offset: f["offset"].as_u64().unwrap_or(0) as usize,
                            len: f["len"].as_u64().unwrap_or(0) as usize,
                            kind: f["kind"].as_str().unwrap_or("u8").to_string(),
                        })
                        .collect();
                    (
                        name.clone(),
                        Entry {
                            code: raw["code"].as_u64().unwrap_or(0) as u16,
                            size: raw["size"].as_u64().unwrap_or(0) as usize,
                            len_dsc: raw["len_dsc"].as_u64().map(|v| v as u16),
                            fields,
                        },
                    )
                })
                .collect()
        };
        Tables {
            display: parse("display"),
            touch: parse("touch"),
        }
    });
    &TABLES
}

/// All display types, keyed by their canonical YAML name.
pub fn display_types() -> &'static BTreeMap<String, Entry> {
    &tables().display
}

/// All touch types, keyed by their canonical YAML name.
pub fn touch_types() -> &'static BTreeMap<String, Entry> {
    &tables().touch
}

/// Friendly display aliases from the Python compiler.
pub fn display_alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "icon" => "variable_icon",
        "animation" => "animation_icon",
        "slider" => "slider_display",
        "artistic" => "artistic_variables",
        "rotation" => "icon_rotation",
        "page_transition" => "icon_page_tran",
        "overlay" => "icon_overlay",
        "batch_icon" => "batch_variable_icon",
        "data" => "data_variables",
        "text" => "text_display",
        "rtc" => "rtc_display_text",
        "watch" => "rtc_display_watch",
        "hex" => "hex_data",
        "scroll" => "text_scroll",
        "window" => "data_window",
        "dgus_text" => "dgusii_text",
        "roll" => "roll_character",
        "gtf" => "gtf_icon_font",
        "curve" => "real_time_curves",
        "graphics" => "basic_graphics",
        "bar" => "process_bar",
        "zone" => "zone_scrolling",
        "qr" => "qr_code",
        "transmit" => "data_transmit",
        "video" => "video",
        _ => return None,
    })
}

/// Friendly touch aliases from the Python compiler.
pub fn touch_alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "key" => "key",
        "return_key" => "return_key_code",
        "input" => "data_input",
        "text_input" => "ascii_text_input",
        "gbk" => "gbk_input",
        "inc" => "incremental_adjustment",
        "incremental" => "incremental_adjustment",
        "drag" => "drag_adjustment",
        "popup" => "popup_menu",
        "sync" => "synchrodata_return",
        "rotation" => "rotation_adjustment",
        "slide_adjust" => "sliding_adjustment",
        "slide" => "page_sliding",
        "icon_select" => "slide_icon_sel",
        "bit" => "bit_button",
        _ => return None,
    })
}

/// Resolves a display type by YAML name, alias or numeric code.
pub fn display_type(name: &str) -> Result<(String, &'static Entry), String> {
    let key = display_alias(name).unwrap_or(name);
    tables()
        .display
        .get_key_value(key)
        .map(|(k, e)| (k.clone(), e))
        .ok_or_else(|| format!("unknown display type {:?}; known: {}", name, known(true)))
}

/// Resolves a display type by its numeric code.
pub fn display_code(code: u16) -> Result<(String, &'static Entry), String> {
    tables()
        .display
        .iter()
        .find(|(_, e)| e.code == code)
        .map(|(k, e)| (k.clone(), e))
        .ok_or_else(|| format!("unknown display type code 0x{:02X}", code))
}

/// Resolves a touch type by YAML name, alias or numeric code.
pub fn touch_type(name: &str) -> Result<(String, &'static Entry), String> {
    let key = touch_alias(name).unwrap_or(name);
    tables()
        .touch
        .get_key_value(key)
        .map(|(k, e)| (k.clone(), e))
        .ok_or_else(|| format!("unknown touch type {:?}; known: {}", name, known(false)))
}

/// Resolves a touch type by its numeric code.
pub fn touch_code(code: u16) -> Result<(String, &'static Entry), String> {
    tables()
        .touch
        .iter()
        .find(|(_, e)| e.code == code)
        .map(|(k, e)| (k.clone(), e))
        .ok_or_else(|| format!("unknown touch type code 0x{:04X}", code))
}

fn known(display: bool) -> String {
    let table = if display {
        &tables().display
    } else {
        &tables().touch
    };
    let mut names: Vec<&str> = table.keys().map(String::as_str).collect();
    names.sort_unstable();
    names.join(", ")
}
