//! Analyseur et modificateur de fichiers Windows Registry (.reg / Unity PlayerPrefs).
//!
//! Gère :
//! - En-tête Windows Registry Editor Version 5.00 / REGEDIT4
//! - Sections [HKEY_CURRENT_USER\Software\...]
//! - Valeurs dword: (entiers hexadécimaux 32 bits, ex: dword:00000780 -> 1920)
//! - Valeurs hex(4): (flottants IEEE 754 32/64 bits utilisés par Unity)
//! - Valeurs hex: (chaînes UTF-8 avec octet nul final 0x00 utilisées par Unity)
//! - Valeurs chaînes "..." classiques
//! - Lignes multi-lignes avec antislash « \ »

use crate::editor::{Field, FieldChange};
use crate::error::Result;
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct RegDoc {
    pub lines: Vec<RegLine>,
}

#[derive(Clone, Debug)]
pub enum RegLine {
    CommentOrBlank(String),
    Header(String),
    Section(String),
    Entry {
        section: String,
        key: String,
        raw_key: String,
        kind: RegKind,
        value: Value,
        raw_line: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegKind {
    Dword,
    HexFloat4,
    HexFloat8,
    HexUtf8String,
    Qword,
    String,
    RawHex(String),
}

/// Vérifie si le texte correspond à un fichier de registre Windows (.reg).
pub fn is_reg(text: &str) -> bool {
    let t = text.trim_start();
    if t.starts_with("Windows Registry Editor Version") || t.starts_with("REGEDIT4") {
        return true;
    }
    // Présence de section de registre type [HKEY_...]
    for line in t.lines().take(10) {
        let l = line.trim();
        if l.starts_with("[HKEY_") || l.starts_with("[-HKEY_") {
            return true;
        }
    }
    false
}

/// Déplie les lignes terminées par un antislash « \ » (continuation de ligne en .reg).
fn unfold_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();

    for line in text.lines() {
        let trimmed_end = line.trim_end();
        if let Some(without_slash) = trimmed_end.strip_suffix('\\') {
            if cur.is_empty() {
                cur.push_str(without_slash);
            } else {
                cur.push_str(without_slash.trim_start());
            }
        } else {
            if cur.is_empty() {
                out.push(line.to_string());
            } else {
                cur.push_str(line.trim_start());
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn parse_hex_bytes(s: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for part in s.split(',') {
        let clean = part.trim();
        if clean.is_empty() {
            continue;
        }
        let b = u8::from_str_radix(clean, 16).ok()?;
        bytes.push(b);
    }
    Some(bytes)
}

fn format_hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect::<Vec<_>>().join(",")
}

fn format_str_as_hex_with_null(s: &str) -> String {
    let mut bytes = s.as_bytes().to_vec();
    bytes.push(0x00);
    format_hex_bytes(&bytes)
}

/// Analyse un fichier .reg complet.
pub fn parse_reg(text: &str) -> Option<RegDoc> {
    let unfolded = unfold_lines(text);
    let mut lines = Vec::new();
    let mut current_section = String::new();

    for line in unfolded {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            lines.push(RegLine::CommentOrBlank(line));
            continue;
        }

        if trimmed.starts_with("Windows Registry Editor Version") || trimmed.starts_with("REGEDIT4") {
            lines.push(RegLine::Header(line));
            continue;
        }

        // Section [HKEY_...]
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let sec_name = trimmed[1..trimmed.len() - 1].to_string();
            current_section = sec_name.clone();
            lines.push(RegLine::Section(sec_name));
            continue;
        }

        // Entrée "Clé"=Valeur ou Clé=Valeur
        if let Some(eq_pos) = trimmed.find('=') {
            let raw_key = trimmed[..eq_pos].trim();
            let key = if raw_key.starts_with('"') && raw_key.ends_with('"') && raw_key.len() >= 2 {
                raw_key[1..raw_key.len() - 1].to_string()
            } else {
                raw_key.to_string()
            };

            let val_part = trimmed[eq_pos + 1..].trim();

            let (kind, value) = if let Some(hex_part) = val_part.strip_prefix("dword:") {
                let num = u32::from_str_radix(hex_part.trim(), 16).unwrap_or(0);
                (RegKind::Dword, json!(num))
            } else if let Some(hex_part) = val_part.strip_prefix("hex(4):") {
                let bytes = parse_hex_bytes(hex_part).unwrap_or_default();
                if bytes.len() == 8 {
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&bytes[..8]);
                    let f = f64::from_le_bytes(arr);
                    (RegKind::HexFloat8, json!(f))
                } else if bytes.len() == 4 {
                    let mut arr = [0u8; 4];
                    arr.copy_from_slice(&bytes[..4]);
                    let f = f32::from_le_bytes(arr);
                    (RegKind::HexFloat4, json!(f as f64))
                } else {
                    (RegKind::RawHex("hex(4)".into()), json!(val_part))
                }
            } else if let Some(hex_part) = val_part.strip_prefix("hex(b):") {
                let bytes = parse_hex_bytes(hex_part).unwrap_or_default();
                if bytes.len() == 8 {
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&bytes[..8]);
                    let n = i64::from_le_bytes(arr);
                    (RegKind::Qword, json!(n))
                } else {
                    (RegKind::RawHex("hex(b)".into()), json!(val_part))
                }
            } else if let Some(hex_part) = val_part.strip_prefix("hex:") {
                let bytes = parse_hex_bytes(hex_part).unwrap_or_default();
                if bytes.ends_with(&[0x00]) {
                    let text_bytes = &bytes[..bytes.len() - 1];
                    if let Ok(s) = std::str::from_utf8(text_bytes) {
                        (RegKind::HexUtf8String, json!(s))
                    } else {
                        (RegKind::RawHex("hex".into()), json!(val_part))
                    }
                } else {
                    (RegKind::RawHex("hex".into()), json!(val_part))
                }
            } else if val_part.starts_with('"') && val_part.ends_with('"') && val_part.len() >= 2 {
                let raw_str = &val_part[1..val_part.len() - 1];
                let unescaped = raw_str.replace("\\\"", "\"").replace("\\\\", "\\");
                (RegKind::String, json!(unescaped))
            } else {
                (RegKind::RawHex("raw".into()), json!(val_part))
            };

            lines.push(RegLine::Entry {
                section: current_section.clone(),
                key,
                raw_key: raw_key.to_string(),
                kind,
                value,
                raw_line: line,
            });
        } else {
            lines.push(RegLine::CommentOrBlank(line));
        }
    }

    Some(RegDoc { lines })
}

pub fn format_entry_value(kind: &RegKind, new_val: &Value) -> Option<String> {
    match kind {
        RegKind::Dword => {
            let n = match new_val {
                Value::Number(num) => num.as_u64()? as u32,
                Value::String(s) => s.parse::<u32>().ok()?,
                Value::Bool(b) => if *b { 1 } else { 0 },
                _ => return None,
            };
            Some(format!("dword:{:08x}", n))
        }
        RegKind::HexFloat8 => {
            let f = match new_val {
                Value::Number(num) => num.as_f64()?,
                Value::String(s) => s.parse::<f64>().ok()?,
                _ => return None,
            };
            let bytes = f.to_le_bytes();
            Some(format!("hex(4):{}", format_hex_bytes(&bytes)))
        }
        RegKind::HexFloat4 => {
            let f = match new_val {
                Value::Number(num) => num.as_f64()? as f32,
                Value::String(s) => s.parse::<f32>().ok()?,
                _ => return None,
            };
            let bytes = f.to_le_bytes();
            Some(format!("hex(4):{}", format_hex_bytes(&bytes)))
        }
        RegKind::HexUtf8String => {
            let s = match new_val {
                Value::String(s) => s.as_str(),
                Value::Number(n) => return Some(format!("hex:{}", format_str_as_hex_with_null(&n.to_string()))),
                Value::Bool(b) => return Some(format!("hex:{}", format_str_as_hex_with_null(&b.to_string()))),
                _ => return None,
            };
            Some(format!("hex:{}", format_str_as_hex_with_null(s)))
        }
        RegKind::Qword => {
            let n = match new_val {
                Value::Number(num) => num.as_i64()?,
                Value::String(s) => s.parse::<i64>().ok()?,
                _ => return None,
            };
            let bytes = n.to_le_bytes();
            Some(format!("hex(b):{}", format_hex_bytes(&bytes)))
        }
        RegKind::String => {
            let s = match new_val {
                Value::String(s) => s.as_str(),
                Value::Number(n) => return Some(format!("\"{}\"", n)),
                Value::Bool(b) => return Some(format!("\"{}\"", b)),
                _ => return None,
            };
            let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
            Some(format!("\"{}\"", escaped))
        }
        RegKind::RawHex(_) => {
            if let Some(s) = new_val.as_str() {
                Some(s.to_string())
            } else {
                None
            }
        }
    }
}

pub fn reg_to_fields(doc: &RegDoc) -> Vec<Field> {
    let mut fields = Vec::new();
    for line in &doc.lines {
        if let RegLine::Entry { section, key, kind, value, .. } = line {
            let field_kind = match kind {
                RegKind::Dword | RegKind::HexFloat4 | RegKind::HexFloat8 | RegKind::Qword => "number",
                RegKind::HexUtf8String | RegKind::String | RegKind::RawHex(_) => "string",
            };
            fields.push(Field {
                path: vec![section.clone(), key.clone()],
                kind: field_kind.into(),
                value: value.clone(),
            });
        }
    }
    fields
}

pub fn apply_changes(doc: &mut RegDoc, changes: &[FieldChange]) -> Result<String> {
    for ch in changes {
        if ch.path.len() < 2 {
            continue;
        }
        let target_sec = &ch.path[0];
        let target_key = &ch.path[1];
        let mut found = false;

        for line in &mut doc.lines {
            if let RegLine::Entry { section, key, raw_key, kind, value, raw_line } = line {
                if section == target_sec && key == target_key {
                    *value = ch.value.clone();
                    if let Some(new_formatted) = format_entry_value(kind, &ch.value) {
                        *raw_line = format!("{raw_key}={new_formatted}");
                    }
                    found = true;
                    break;
                }
            }
        }

        // Si le champ n'existait pas encore dans le document, l'ajouter
        if !found {
            let raw_key = format!("\"{target_key}\"");
            let kind = match &ch.value {
                Value::Number(_) => RegKind::Dword,
                _ => RegKind::String,
            };
            let formatted_val = format_entry_value(&kind, &ch.value).unwrap_or_else(|| "\"\"".into());
            let raw_line = format!("{raw_key}={formatted_val}");

            // Chercher la section pour insérer à la suite
            let mut sec_idx = None;
            for (idx, line) in doc.lines.iter().enumerate() {
                if let RegLine::Section(s) = line {
                    if s == target_sec {
                        sec_idx = Some(idx);
                    }
                }
            }

            let entry = RegLine::Entry {
                section: target_sec.clone(),
                key: target_key.clone(),
                raw_key,
                kind,
                value: ch.value.clone(),
                raw_line,
            };

            if let Some(idx) = sec_idx {
                doc.lines.insert(idx + 1, entry);
            } else {
                doc.lines.push(RegLine::Section(target_sec.clone()));
                doc.lines.push(entry);
            }
        }
    }

    // Reconstitution du texte .reg
    let mut out = String::new();
    for line in &doc.lines {
        match line {
            RegLine::CommentOrBlank(s) => {
                out.push_str(s);
                out.push('\n');
            }
            RegLine::Header(s) => {
                out.push_str(s);
                out.push('\n');
            }
            RegLine::Section(s) => {
                out.push('[');
                out.push_str(s);
                out.push_str("]\n");
            }
            RegLine::Entry { raw_line, .. } => {
                out.push_str(raw_line);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_modify_reg() {
        let sample = r#"Windows Registry Editor Version 5.00

[HKEY_CURRENT_USER\Software\JIAYUAN\The Wind Road]
"Difficulty_h3179608694"=dword:00000001
"DeadNumbers_h1293119697"=dword:00000002
"CameraTurnSpeed_h1406078022"=hex(4):00,00,00,a0,99,99,c9,3f
"MainMenu_Key_h3002183093"=hex:45,73,63,61,70,65,00
"#;

        assert!(is_reg(sample));
        let mut doc = parse_reg(sample).expect("parse_reg doit réussir");
        let fields = reg_to_fields(&doc);
        assert_eq!(fields.len(), 4);

        assert_eq!(fields[0].path, vec!["HKEY_CURRENT_USER\\Software\\JIAYUAN\\The Wind Road", "Difficulty_h3179608694"]);
        assert_eq!(fields[0].value, json!(1));

        assert_eq!(fields[1].path, vec!["HKEY_CURRENT_USER\\Software\\JIAYUAN\\The Wind Road", "DeadNumbers_h1293119697"]);
        assert_eq!(fields[1].value, json!(2));

        assert_eq!(fields[2].path, vec!["HKEY_CURRENT_USER\\Software\\JIAYUAN\\The Wind Road", "CameraTurnSpeed_h1406078022"]);
        assert!((fields[2].value.as_f64().unwrap() - 0.2).abs() < 1e-6);

        assert_eq!(fields[3].path, vec!["HKEY_CURRENT_USER\\Software\\JIAYUAN\\The Wind Road", "MainMenu_Key_h3002183093"]);
        assert_eq!(fields[3].value, json!("Escape"));

        // Modification
        let changes = vec![
            FieldChange {
                path: vec!["HKEY_CURRENT_USER\\Software\\JIAYUAN\\The Wind Road".into(), "DeadNumbers_h1293119697".into()],
                value: json!(999),
            },
            FieldChange {
                path: vec!["HKEY_CURRENT_USER\\Software\\JIAYUAN\\The Wind Road".into(), "MainMenu_Key_h3002183093".into()],
                value: json!("Space"),
            },
        ];

        let modified_text = apply_changes(&mut doc, &changes).expect("apply_changes ok");
        assert!(modified_text.contains("\"DeadNumbers_h1293119697\"=dword:000003e7"));
        assert!(modified_text.contains("\"MainMenu_Key_h3002183093\"=hex:53,70,61,63,65,00"));
    }

    #[test]
    fn parse_multiline_reg() {
        let sample = r#"Windows Registry Editor Version 5.00

[HKEY_CURRENT_USER\Software\Test]
"SaveDateTime"=hex:e3,80,90,e8,b5,b0,\
  e7,81,ab,00
"#;
        let doc = parse_reg(sample).expect("parse ok");
        let fields = reg_to_fields(&doc);
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].value, json!("【走火"));
    }

    #[test]
    fn parse_the_wind_road_real_save_if_exists() {
        let path = "C:\\Users\\33665\\AppData\\LocalLow\\JIAYUAN\\The Wind Road\\The Wind Road.sav";
        if !std::path::Path::new(path).exists() {
            return;
        }
        let raw = std::fs::read(path).unwrap();
        let (layers, inner) = crate::codec::unwrap(&raw).unwrap();
        assert!(layers.iter().any(|l| matches!(l, crate::codec::Layer::Utf16Le { .. })));
        let text = crate::codec::text_of(&inner).expect("inner doit être du texte");
        assert!(is_reg(text));
        let doc = parse_reg(text).expect("parse_reg ok sur The Wind Road");
        let fields = reg_to_fields(&doc);
        assert!(fields.len() >= 30, "The Wind Road doit avoir au moins 30 variables");
        // Vérifie la présence de variables clés
        assert!(fields.iter().any(|f| f.path[1].starts_with("Difficulty")));
        assert!(fields.iter().any(|f| f.path[1].starts_with("DeadNumbers")));
        assert!(fields.iter().any(|f| f.path[1].starts_with("SaveScene")));
    }
}
