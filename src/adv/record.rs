//! Generic 13.bin / 14.bin record packers driven by [`super::spec`].
//!
//! Every documented widget is available from YAML: the typed constructors are shortcuts
//! over the same tables. A project can therefore use a control that has no constructor:
//!
//! ```text
//! display:
//!   - {type: popup_menu, vp: 0x5000, box: [10, 10, 200, 40]}
//! ```

use super::spec;
use crate::adv::project::{color, cp1251, num};
use serde_yaml::{Mapping, Value};
use std::collections::{BTreeMap, HashSet};

type Props = BTreeMap<String, Value>;

/// Packs a display record from a widget mapping.
pub fn pack_display(widget: &Mapping) -> Result<Vec<u8>, String> {
    let (key, entry) = resolve_display(widget)?;
    let mut p = props(widget)?;
    normalise_display(&key, &mut p)?;
    let allowed: HashSet<&str> = entry
        .fields
        .iter()
        .filter(|f| !f.name.is_empty())
        .map(|f| f.name.as_str())
        .chain(DISPLAY_META.iter().copied())
        .collect();
    reject_unknown("display", &key, &p, &allowed)?;
    let len_dsc = entry
        .len_dsc
        .ok_or_else(|| format!("display {key}: missing Len_Dsc"))?;
    let mut buf = vec![0u8; entry.size];
    buf[0] = 0x5A;
    buf[1] = entry.code as u8;
    buf[2..4].copy_from_slice(&[0xFF, 0xFF]);
    buf[4..6].copy_from_slice(&len_dsc.to_be_bytes());
    write_fields(&mut buf, &entry.fields, &p)?;
    Ok(buf)
}

/// Packs a touch record from a widget mapping. `key`/`basic` are the 16-byte basic touch;
/// `keyboard` is expanded into keys by the compiler and is rejected here.
pub fn pack_touch(widget: &Mapping) -> Result<Vec<u8>, String> {
    let name = type_string(widget)?;
    if name == "key" || name == "basic" {
        return basic_touch(widget);
    }
    if name == "keyboard" {
        return Err("keyboard is expanded into key records by the compiler".into());
    }
    let (key, entry) = resolve_touch(widget)?;
    let mut p = props(widget)?;
    normalise_touch(&key, entry, &mut p)?;
    let allowed: HashSet<&str> = entry
        .fields
        .iter()
        .filter(|f| !f.name.is_empty())
        .map(|f| f.name.as_str())
        .chain(TOUCH_META.iter().copied())
        .collect();
    reject_unknown("touch", &key, &p, &allowed)?;
    let mut buf = vec![0u8; entry.size];
    for field in &entry.fields {
        let mut value = match p.get(&field.name) {
            Some(v) => Some(v.clone()),
            None => None,
        };
        match field.name.as_str() {
            "marker_fe" => value = Some(Value::Number(0xFE.into())),
            "zero" | "null" | "reserved" | "undefined" => {
                if value.as_ref().is_none_or(Value::is_null) {
                    value = Some(Value::Number(0.into()));
                }
            }
            _ => {}
        }
        if value.as_ref().is_none_or(Value::is_null) && field.kind == "area" {
            value = area_of(&p, &field.name);
        }
        if value.as_ref().is_none_or(Value::is_null) {
            continue;
        }
        let Some(mut value) = value else { continue };
        if is_colour_field(&field.name, field.len) {
            if let Value::String(_) = value {
                value = Value::Number(color(&value)?.into());
            }
        }
        put(
            &mut buf,
            &field.name,
            field.offset,
            field.len,
            &field.kind,
            &value,
        )?;
    }
    Ok(buf)
}

fn resolve_display(widget: &Mapping) -> Result<(String, &'static spec::Entry), String> {
    match widget.get("type") {
        Some(Value::String(name)) => spec::display_type(name),
        Some(Value::Number(n)) => spec::display_code(n.as_u64().unwrap_or(0) as u16),
        _ => Err("display widget needs a type".into()),
    }
}

fn resolve_touch(widget: &Mapping) -> Result<(String, &'static spec::Entry), String> {
    match widget.get("type") {
        Some(Value::String(name)) => spec::touch_type(name),
        Some(Value::Number(n)) => spec::touch_code(n.as_u64().unwrap_or(0) as u16),
        _ => Err("touch widget needs a type".into()),
    }
}

fn type_string(widget: &Mapping) -> Result<String, String> {
    match widget.get("type") {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Number(n)) => Ok(n.to_string()),
        _ => Err("widget needs a type".into()),
    }
}

fn props(widget: &Mapping) -> Result<Props, String> {
    let mut out = BTreeMap::new();
    for (k, v) in widget {
        let key = k
            .as_str()
            .ok_or_else(|| "widget property names must be strings".to_string())?;
        out.insert(key.to_string(), v.clone());
    }
    Ok(out)
}

fn reject_unknown(kind: &str, key: &str, p: &Props, allowed: &HashSet<&str>) -> Result<(), String> {
    let unknown: Vec<&str> = p
        .keys()
        .map(String::as_str)
        .filter(|k| !allowed.contains(k))
        .collect();
    if !unknown.is_empty() {
        return Err(format!("{kind} {key}: unknown properties {:?}", unknown));
    }
    Ok(())
}

fn write_fields(buf: &mut [u8], fields: &[spec::Field], p: &Props) -> Result<(), String> {
    for field in fields {
        if field.name.is_empty() {
            continue;
        }
        let mut value = p.get(&field.name).cloned();
        if value.as_ref().is_none_or(Value::is_null) && field.kind == "area" {
            value = area_of(p, &field.name);
        }
        if value.as_ref().is_none_or(Value::is_null) {
            continue;
        }
        let Some(mut value) = value else { continue };
        if is_colour_field(&field.name, field.len) {
            if let Value::String(_) = value {
                value = colour_value(&value)?;
            }
        }
        put(
            buf,
            &field.name,
            field.offset,
            field.len,
            &field.kind,
            &value,
        )?;
    }
    Ok(())
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(s) => !s.is_empty(),
        Value::Sequence(s) => !s.is_empty(),
        Value::Mapping(m) => !m.is_empty(),
        Value::Tagged(_) => true,
    }
}

/// Python's `int(value)` for the scalar types a project can carry.
fn as_int(v: &Value) -> Result<i64, String> {
    num(v)
}

fn value_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Null => String::new(),
        other => format!("{other:?}"),
    }
}

fn move_alias(p: &mut Props, from: &str, targets: &[&str], names: &HashSet<&str>) {
    for target in targets {
        if names.contains(target) {
            if let Some(v) = p.remove(from) {
                p.insert((*target).to_string(), v);
            }
            return;
        }
    }
}

fn area_of(p: &Props, name: &str) -> Option<Value> {
    if let Some(v) = p.get(name) {
        return Some(v.clone());
    }
    if name == "area" || name == "tp_area" {
        if let Some(v) = p.get("area").filter(|v| truthy(v)) {
            return Some(v.clone());
        }
        if let Some(v) = p.get("box").filter(|v| truthy(v)) {
            return Some(v.clone());
        }
    }
    if name == "area" {
        if let (Some(x), Some(y), Some(xe), Some(ye)) =
            (p.get("x"), p.get("y"), p.get("xe"), p.get("ye"))
        {
            return Some(Value::Sequence(vec![
                x.clone(),
                y.clone(),
                xe.clone(),
                ye.clone(),
            ]));
        }
    }
    None
}

fn is_colour_field(name: &str, size: usize) -> bool {
    size == 2
        && (name == "color" || name.ends_with("_color") || name == "color0" || name == "color1")
}

fn put(
    buf: &mut [u8],
    name: &str,
    off: usize,
    size: usize,
    kind: &str,
    value: &Value,
) -> Result<(), String> {
    let data: Vec<u8> = match kind {
        "area" => {
            let seq = value
                .as_sequence()
                .ok_or_else(|| format!("{name}: expected [xs, ys, xe, ye]"))?;
            if seq.len() != 4 {
                return Err(format!("{name}: expected four values"));
            }
            let mut out = Vec::with_capacity(8);
            for v in seq {
                out.extend_from_slice(&((as_int(v)? as u64 & 0xFFFF) as u16).to_be_bytes());
            }
            out
        }
        "text" => {
            let bytes = match value {
                Value::String(s) => cp1251(s),
                other => cp1251(&value_string(other)),
            };
            padded(&bytes, size)
        }
        "raw" => {
            let mut out = Vec::new();
            match value {
                Value::Number(n) => out.push(n.as_u64().unwrap_or(0) as u8),
                Value::String(s) => {
                    let hex: String = s.chars().filter(|c| !c.is_whitespace()).collect();
                    if hex.len() % 2 != 0 {
                        return Err(format!("{name}: hex string has an odd length"));
                    }
                    for i in (0..hex.len()).step_by(2) {
                        out.push(
                            u8::from_str_radix(&hex[i..i + 2], 16)
                                .map_err(|_| format!("{name}: bad hex string"))?,
                        );
                    }
                }
                Value::Sequence(seq) => {
                    for v in seq {
                        out.push(as_int(v)? as u8);
                    }
                }
                _ => return Err(format!("{name}: unsupported raw value")),
            }
            padded(&out, size)
        }
        _ => {
            let n = as_int(value)? as u64;
            let mask = if size >= 8 {
                u64::MAX
            } else {
                (1u64 << (8 * size)) - 1
            };
            let bytes = (n & mask).to_be_bytes();
            bytes[8 - size..].to_vec()
        }
    };
    let n = data.len().min(size);
    if off + n > buf.len() {
        return Err(format!("{name}: field runs past the record"));
    }
    buf[off..off + n].copy_from_slice(&data[..n]);
    Ok(())
}

fn padded(data: &[u8], size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size];
    let n = data.len().min(size);
    out[..n].copy_from_slice(&data[..n]);
    out
}

/// Colour fields may hold `#RRGGBB`; anything else is left as a word.
fn colour_value(v: &Value) -> Result<Value, String> {
    Ok(Value::Number(color(v)?.into()))
}

fn need_int(p: &Props, key: &str, default: i64) -> Result<i64, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => as_int(v),
    }
}

fn insert_num(p: &mut Props, key: &str, value: i64) {
    p.insert(key.to_string(), Value::Number(value.into()));
}

// -- display normalisation ---------------------------------------------------

fn normalise_display(key: &str, p: &mut Props) -> Result<(), String> {
    let fields = &spec::display_types()[key].fields;
    let names: HashSet<&str> = fields
        .iter()
        .filter(|f| !f.name.is_empty())
        .map(|f| f.name.as_str())
        .collect();
    let boxv = p
        .get("box")
        .filter(|v| truthy(v))
        .or_else(|| p.get("area").filter(|v| truthy(v)))
        .cloned();

    if p.contains_key("vp") && !names.contains("vp") {
        if key == "image_animation" {
            if let Some(v) = p.remove("vp") {
                p.insert("fixed".into(), v);
            }
        } else {
            p.remove("vp");
        }
    }
    if let Some(boxv) = boxv {
        if names.contains("area") {
            p.entry("area".into()).or_insert(boxv.clone());
        }
        if ["x", "y", "xe", "ye"].iter().all(|k| names.contains(k)) {
            if let Some(seq) = boxv.as_sequence() {
                if seq.len() == 4 {
                    for (i, k) in ["x", "y", "xe", "ye"].iter().enumerate() {
                        p.entry((*k).to_string()).or_insert(seq[i].clone());
                    }
                }
            }
        }
    }

    move_alias(
        p,
        "lib",
        &[
            "lib_id",
            "icon_lib",
            "font0_id",
            "font_id",
            "file_id_icl",
            "icl_lib_id",
            "font_lib",
        ],
        &names,
    );
    move_alias(
        p,
        "size",
        &[
            "font_size",
            "font_x_dots",
            "font_width",
            "font_hor",
            "font0_x_dots",
            "wide_x",
        ],
        &names,
    );
    move_alias(
        p,
        "size_y",
        &["font_y_dots", "font_ver", "font0_y_dots", "wide_y"],
        &names,
    );

    match key {
        "data_variables" => {
            for (from, target) in [
                ("var_type", "variable_data_type"),
                ("digits", "integer_digits"),
                ("decimals", "decimal_places"),
            ] {
                if let Some(v) = p.remove(from) {
                    p.insert(target.into(), v);
                }
            }
            if let Some(v) = p.remove("align") {
                let align = match v.as_str() {
                    Some(s) => match s {
                        "left" => 0,
                        "right" => 1,
                        "center" | "centre" => 2,
                        _ => 0,
                    },
                    None => as_int(&v).unwrap_or(0),
                };
                insert_num(p, "alignment", align);
            }
            let mut flags = p
                .get("alignment")
                .map(|v| as_int(v).unwrap_or(0))
                .unwrap_or(0);
            if p.remove("zeros").is_some_and(|v| truthy(&v)) {
                flags |= 0x40;
            }
            if p.remove("spacing").is_some_and(|v| truthy(&v)) {
                flags |= 0x80;
            }
            insert_num(p, "alignment", flags);
            if let Some(v) = p.remove("unit") {
                let ascii: Vec<u8> = value_string(&v)
                    .chars()
                    .take(11)
                    .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
                    .collect();
                insert_num(p, "len_unit", ascii.len() as i64);
                p.insert(
                    "string_unit".into(),
                    Value::String(String::from_utf8_lossy(&ascii).into_owned()),
                );
            }
        }
        "text_display" => {
            let encode = p
                .remove("encode")
                .map(|v| as_int(&v).unwrap_or(2))
                .unwrap_or(2);
            let spacing = p.remove("spacing").is_some_and(|v| truthy(&v));
            let h = p.remove("align");
            let h = p
                .remove("h_align")
                .or(h)
                .map(|v| value_string(&v))
                .unwrap_or_else(|| "left".into());
            let v = p
                .remove("v_align")
                .map(|v| value_string(&v))
                .unwrap_or_else(|| "top".into());
            let hmap = |s: &str| match s {
                "right" => 1,
                "center" | "centre" => 2,
                _ => 0,
            };
            let vmap = |s: &str| match s {
                "bottom" => 1,
                "middle" | "center" => 2,
                _ => 0,
            };
            let mode = (encode & 0x7F)
                | (hmap(&h) << 5)
                | (vmap(&v) << 4)
                | if spacing { 0x80 } else { 0 };
            let lib = need_int(p, "font0_id", 0).unwrap_or(0);
            let font0 = if encode == 0 || encode == 5 { 0 } else { lib };
            insert_num(p, "font0_id", font0);
            insert_num(p, "font1_id", lib);
            if let Some(v) = p.remove("length") {
                p.insert("text_length".into(), v);
            }
            p.entry("text_length".into())
                .or_insert(Value::Number(64.into()));
            insert_num(p, "encode_mode", mode);
        }
        "process_bar" => {
            for k in ["x", "y", "xe", "ye"] {
                if let Some(v) = p.get(k).cloned() {
                    let n = as_int(&v).unwrap_or(0);
                    insert_num(p, k, n);
                }
            }
            for (from, target) in [
                ("fg", "fg_color"),
                ("bg", "bg_color"),
                ("border", "border_color"),
                ("min", "v_min"),
                ("max", "v_max"),
            ] {
                if let Some(v) = p.remove(from) {
                    p.insert(target.into(), v);
                }
            }
            if let Some(v) = p.remove("report_percent") {
                let mode = need_int(p, "mode", 0).unwrap_or(0) | if truthy(&v) { 0x80 } else { 0 };
                insert_num(p, "mode", mode);
            }
            if let Some(v) = p.remove("direction") {
                if let Some(s) = v.as_str() {
                    let n = match s {
                        "right" => 0,
                        "left" => 1,
                        "up" => 2,
                        "down" => 3,
                        _ => 0,
                    };
                    insert_num(p, "direction", n);
                }
            }
        }
        "real_time_curves" => {
            for (from, target) in [
                ("channel", "chanel"),
                ("step", "dis_hor"),
                ("width", "pixel_scale"),
            ] {
                if let Some(v) = p.remove(from) {
                    p.insert(target.into(), v);
                }
            }
            if let Some(v) = p.remove("points_only") {
                let flags = need_int(p, "display_flags", 0).unwrap_or(0)
                    | if truthy(&v) { 0x80 } else { 0 };
                insert_num(p, "display_flags", flags);
            }
        }
        "basic_graphics" => {
            if p.remove("dashed").is_some_and(|v| truthy(&v)) {
                insert_num(p, "dashed_line_en", 0x5A);
            }
        }
        "artistic_variables" => {
            for (from, target) in [
                ("var_type", "vp_mode"),
                ("digits", "integer_digits"),
                ("decimals", "decimal_digits"),
            ] {
                if let Some(v) = p.remove(from) {
                    p.insert(target.into(), v);
                }
            }
        }
        "hex_data" => {
            let mut flags = 0;
            if let Some(v) = p.remove("bytes") {
                flags = as_int(&v).unwrap_or(0) & 0x0F;
            }
            if p.remove("bcd").is_some_and(|v| truthy(&v)) {
                flags |= 0x80;
            }
            if flags != 0 || p.get("mode").is_none_or(Value::is_null) {
                insert_num(p, "mode", flags);
            }
        }
        "rtc_display_text" | "rtc_display_watch" => {
            if let Some(v) = p.remove("format") {
                p.insert("string_code".into(), v);
            }
            let default = if key.ends_with("text") { 0 } else { 1 };
            p.entry("sub_type".into())
                .or_insert(Value::Number(default.into()));
        }
        "variable_icon" => {
            if let Some(v) = p.remove("icon") {
                let seq = v.as_sequence().cloned().unwrap_or_default();
                if seq.len() != 3 {
                    return Err(format!("{key}: icon needs [min, max, lib]"));
                }
                for (k, value) in ["icon_min", "icon_max", "icon_lib"].iter().zip(seq) {
                    p.entry((*k).to_string()).or_insert(value);
                }
            }
        }
        "video" => {
            if let Some(v) = p.remove("rate") {
                p.insert("fps_video".into(), v);
            }
        }
        "qr_code" => {
            if let Some(v) = p.remove("content") {
                p.insert("vp".into(), v);
            }
        }
        _ => {}
    }
    Ok(())
}

// -- touch normalisation -----------------------------------------------------

fn normalise_touch(key: &str, entry: &spec::Entry, p: &mut Props) -> Result<(), String> {
    let names: HashSet<&str> = entry
        .fields
        .iter()
        .filter(|f| !f.name.is_empty())
        .map(|f| f.name.as_str())
        .collect();
    let area = p
        .get("area")
        .filter(|v| truthy(v))
        .or_else(|| p.get("box").filter(|v| truthy(v)))
        .cloned();
    if let Some(area) = area {
        p.insert("tp_area".into(), area);
    }
    let pic = p
        .get("pic_id")
        .or_else(|| p.get("page_id"))
        .map(|v| as_int(v).unwrap_or(0))
        .unwrap_or(0);
    insert_num(p, "pic_id", pic);
    let mut code = entry.code;
    if entry.code >> 8 == 0xFE || entry.code >> 8 == 0xFD {
        let upload = p.remove("auto_upload").is_none_or(|v| truthy(&v));
        code = ((if upload { 0xFE } else { 0xFD }) << 8) | (entry.code & 0xFF);
    }
    insert_num(p, "tp_code", code as i64);
    if let Some(v) = p.remove("page") {
        p.insert("pic_next".into(), v);
    }
    p.entry("pic_next".into())
        .or_insert(Value::Number(0xFF00.into()));
    p.entry("pic_on".into())
        .or_insert(Value::Number(0xFF00.into()));
    if let Some(v) = p.remove("key") {
        p.insert("key_code".into(), v);
    }
    if let Some(v) = p.remove("words") {
        p.insert("vp_len_max".into(), v);
    }
    move_alias(p, "lib", &["lib_id", "lib_gbk1", "font_lib"], &names);
    move_alias(
        p,
        "size",
        &["font_hor", "font_width", "font_scale1", "font0_x_dots"],
        &names,
    );
    move_alias(p, "size_y", &["font_ver", "font_scale2"], &names);
    if let Some(v) = p.remove("kb_page") {
        p.insert("pic_kb".into(), v);
    }
    if let Some(v) = p.remove("kb_area") {
        p.insert("area_kb".into(), v);
    }
    if p.contains_key("kb_x") || p.contains_key("kb_y") {
        let x = p.remove("kb_x").unwrap_or(Value::Number(0.into()));
        let y = p.remove("kb_y").unwrap_or(Value::Number(0.into()));
        p.insert("area_kb_position_x".into(), x);
        p.insert("area_kb_position_y".into(), y);
    }
    if let Some(v) = p.remove("digits") {
        p.insert("n_int".into(), v);
    }
    if let Some(v) = p.remove("decimals") {
        p.insert("n_dot".into(), v);
    }
    if let Some(v) = p.remove("min") {
        p.insert("v_min".into(), v);
    }
    if let Some(v) = p.remove("max") {
        p.insert("v_max".into(), v);
    }

    match key {
        "data_input" => {
            if let Some(v) = p.remove("font") {
                p.insert("font_hor".into(), v);
            }
            if p.remove("limit").is_some_and(|v| truthy(&v)) {
                insert_num(p, "limite_en", 0xFF);
            }
            if let Some(v) = p.remove("hidden") {
                insert_num(p, "hide_en", if truthy(&v) { 0 } else { 1 });
            }
        }
        "ascii_text_input" => {
            let font = need_int(p, "font_hor", 16).unwrap_or(16);
            let lib = need_int(p, "lib_id", 0).unwrap_or(0);
            if p.get("font_ver").is_none_or(Value::is_null) {
                insert_num(p, "font_ver", if lib == 0 { font * 2 } else { font });
            }
            if p.remove("report_length").is_none_or(|v| truthy(&v)) {
                insert_num(p, "scan_return_mode", 0x55);
            }
            if p.remove("hidden").is_some_and(|v| truthy(&v)) {
                insert_num(p, "display_en", 1);
            }
        }
        "return_key_code" => {
            if let Some(v) = p.remove("vp_mode") {
                p.insert("tp_mode".into(), v);
            }
            if let Some(v) = p.remove("hold") {
                p.insert("hold_time".into(), v);
            }
        }
        "incremental_adjustment" => {
            if let Some(v) = p.remove("step") {
                p.insert("adj_step".into(), v);
            }
            let decrease = p.remove("decrease").is_some_and(|v| truthy(&v));
            insert_num(p, "adj_mode", if decrease { 0 } else { 1 });
            let wrap = p.remove("wrap").is_some_and(|v| truthy(&v));
            insert_num(p, "return_mode", if wrap { 1 } else { 0 });
            let once = p.remove("once").map(|v| truthy(&v)).unwrap_or(true);
            insert_num(p, "key_mode", if once { 1 } else { 0 });
        }
        "bit_button" => {
            let mode = p
                .remove("mode")
                .unwrap_or_else(|| Value::String("toggle".into()));
            let mode = match mode.as_str() {
                Some("clear") => 0,
                Some("set") => 1,
                Some("toggle") => 2,
                Some("momentary") => 3,
                Some(_) => 2,
                None => as_int(&mode).unwrap_or(2),
            };
            insert_num(p, "adj_mode", mode);
            if let Some(v) = p.remove("bit") {
                p.insert("bit_pos".into(), v);
            }
        }
        "page_sliding" => {
            if let Some(v) = p.remove("prev") {
                p.insert("pic_front".into(), v);
            }
            if let Some(v) = p.remove("next") {
                p.insert("gest_pic_next".into(), v);
            }
            if let Some(v) = p.remove("speed") {
                p.insert("push_speed_set".into(), v);
            }
            if let Some(v) = p.remove("distance") {
                p.insert("push_dis_set".into(), v);
            }
            if p.remove("vertical").is_some_and(|v| truthy(&v)) {
                let fb = need_int(p, "fb_en", 0).unwrap_or(0) | 0x80;
                insert_num(p, "fb_en", fb);
            }
        }
        "sliding_adjustment" => {
            if let Some(v) = p.remove("step") {
                p.insert("step_dis".into(), v);
            }
        }
        "rotation_adjustment" => {
            if let Some(v) = p.remove("min") {
                p.insert("v_begin".into(), v);
            }
            if let Some(v) = p.remove("max") {
                p.insert("v_end".into(), v);
            }
        }
        "popup_menu" => {
            if let Some(v) = p.remove("menu_page") {
                p.insert("pic_menu".into(), v);
            }
        }
        _ => {}
    }
    Ok(())
}

fn basic_touch(widget: &Mapping) -> Result<Vec<u8>, String> {
    let p = props(widget)?;
    let area = p
        .get("area")
        .and_then(Value::as_sequence)
        .ok_or_else(|| "touch key needs area [xs, ys, xe, ye]".to_string())?;
    if area.len() != 4 {
        return Err("touch key needs area [xs, ys, xe, ye]".into());
    }
    let pic = need_int(
        &p,
        "page_id",
        need_int(&p, "pic_id", need_int(&p, "page", 0).unwrap_or(0)).unwrap_or(0),
    )
    .unwrap_or(0) as u16
        & 0x03FF;
    let ivr = need_int(&p, "ivr", 0).unwrap_or(0) as u16 & 0x3F;
    let code = need_int(&p, "key", 0x30).unwrap_or(0x30) as u16;
    let nxt = p
        .get("page")
        .or_else(|| p.get("pic_next"))
        .map(|v| as_int(v).unwrap_or(0xFF00) as u16)
        .unwrap_or(0xFF00);
    let on = need_int(&p, "pic_on", 0xFF00).unwrap_or(0xFF00) as u16;
    let hi = ((pic >> 8) & 0x03) | ((ivr & 0x3F) << 2);
    let mut rec = vec![0u8; 16];
    rec[0] = hi as u8;
    rec[1] = pic as u8;
    for (i, v) in area.iter().enumerate() {
        rec[2 + 2 * i..4 + 2 * i].copy_from_slice(&(as_int(v)? as u16).to_be_bytes());
    }
    rec[10..12].copy_from_slice(&nxt.to_be_bytes());
    rec[12..14].copy_from_slice(&on.to_be_bytes());
    rec[14..16].copy_from_slice(&code.to_be_bytes());
    Ok(rec)
}

const DISPLAY_META: &[&str] = &[
    "type",
    "comment",
    "note",
    "lang",
    "raw",
    "box",
    "area",
    "text",
    "value",
    "size",
    "size_y",
    "lib",
    "min",
    "max",
    "digits",
    "decimals",
    "align",
    "zeros",
    "unit",
    "spacing",
    "encode",
    "channel",
    "step",
    "width",
    "points_only",
    "dashed",
    "format",
    "bytes",
    "bcd",
    "direction",
    "report_percent",
    "icon",
    "layer",
    "filter",
    "x",
    "y",
    "xe",
    "ye",
    "h_align",
    "v_align",
    "fg",
    "bg",
    "border",
    "sub_type",
    "scale",
    "animation",
    "start",
    "end",
    "file",
    "vid",
    "rate",
    "content",
    "var_type",
    "vp_rt",
    "line_height",
    "speed",
    "font",
    "text_dis",
    "reserved",
];

const TOUCH_META: &[&str] = &[
    "type",
    "comment",
    "note",
    "area",
    "box",
    "page",
    "page_id",
    "pic_id",
    "key",
    "vp",
    "auto_upload",
    "words",
    "lib",
    "size",
    "size_y",
    "color",
    "cursor_x",
    "cursor_y",
    "cursor_color",
    "kb_page",
    "kb_area",
    "kb_x",
    "kb_y",
    "x",
    "y",
    "limit",
    "v_min",
    "v_max",
    "min",
    "max",
    "decrease",
    "wrap",
    "once",
    "bit",
    "mode",
    "prev",
    "next",
    "vertical",
    "step",
    "hold",
    "digits",
    "decimals",
    "var_type",
    "report_length",
    "hidden",
    "layer",
    "font",
    "font_ver",
    "speed",
    "distance",
    "ivr",
    "scan_mode",
    "extra",
];
