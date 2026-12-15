//! Analyseur et modificateur de sauvegardes Ren'Py (.save / archives zip pickle).
//! Supporte les sauvegardes standard Ren'Py (fichiers zip contenant 'log') et les pickles bruts.
//! Extrait toutes les variables de jeu 'store.*' (scalaires : entiers, flottants, booléens, chaînes)
//! et applique les modifications directement et sûrement dans le flux de sérialisation pickle.

use crate::editor::{Field, FieldChange};
use crate::error::{AppError, Result};
use serde_json::{json, Value};
use std::io::{Cursor, Read, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenpyValType {
    BinInt1,         // 0x4B (u8)
    BinInt2,         // 0x4D (u16)
    BinInt,          // 0x4A (i32)
    BinFloat,        // 0x47 (f64 big-endian)
    BoolTrue,        // 0x88
    BoolFalse,       // 0x89
    ShortBinUnicode, // 0x8C (1 byte len + utf8)
    BinUnicode,      // 0x58 (4 bytes len + utf8)
}

#[derive(Debug, Clone)]
pub struct RenpyProperty {
    pub name: String,
    pub section: String,
    pub kind: String, // "number" | "boolean" | "string"
    pub value: Value,
    pub val_offset: usize,
    pub val_size: usize,
    pub val_type: RenpyValType,
}

#[derive(Clone)]
pub struct RenpySave {
    pub is_zip: bool,
    pub zip_entries: Vec<(String, Vec<u8>)>,
    pub log_data: Vec<u8>,
    pub props: Vec<RenpyProperty>,
}

/// Détecte si les données correspondent à une sauvegarde Ren'Py :
/// - Archive ZIP contenant un fichier "log", OU
/// - Flux binaire Python pickle contenant des clés "store.".
pub fn is_renpy(data: &[u8]) -> bool {
    if data.len() < 4 {
        return false;
    }
    // Cas 1: Archive ZIP Ren'Py (PK\x03\x04) contenant un fichier "log"
    if &data[0..4] == b"PK\x03\x04" {
        if let Ok(mut archive) = ZipArchive::new(Cursor::new(data)) {
            return archive.by_name("log").is_ok();
        }
    }
    // Cas 2: Flux pickle Python direct (commence par PROTO 0x80) avec signature Ren'Py
    if data[0] == 0x80 && data.len() > 10 {
        let limit = data.len().min(8192);
        return data[..limit].windows(6).any(|w| w == b"store.");
    }
    false
}

/// Analyse une sauvegarde Ren'Py et extrait ses propriétés.
pub fn parse_renpy(raw: &[u8]) -> Option<RenpySave> {
    if !is_renpy(raw) {
        return None;
    }

    if raw.len() >= 4 && &raw[0..4] == b"PK\x03\x04" {
        let mut archive = ZipArchive::new(Cursor::new(raw)).ok()?;
        let mut zip_entries = Vec::new();
        let mut log_data = Vec::new();

        for i in 0..archive.len() {
            let mut file = archive.by_index(i).ok()?;
            let name = file.name().to_string();
            let mut content = Vec::new();
            file.read_to_end(&mut content).ok()?;
            if name == "log" {
                log_data = content;
            } else {
                zip_entries.push((name, content));
            }
        }

        if log_data.is_empty() {
            return None;
        }

        let props = parse_pickle_properties(&log_data);
        Some(RenpySave {
            is_zip: true,
            zip_entries,
            log_data,
            props,
        })
    } else {
        // Pickle brut
        let props = parse_pickle_properties(raw);
        if props.is_empty() {
            return None;
        }
        Some(RenpySave {
            is_zip: false,
            zip_entries: Vec::new(),
            log_data: raw.to_vec(),
            props,
        })
    }
}

/// Parcourt les bytecodes de la machine virtuelle Python Pickle (PVM)
/// et extrait toutes les variables typées issues de l'espace de noms `store.*`.
pub fn parse_pickle_properties(log: &[u8]) -> Vec<RenpyProperty> {
    let mut props = Vec::new();
    let mut pos = 0;

    while pos < log.len() {
        let op = log[pos];
        let start = pos;
        pos += 1;

        if op == 0x2E {
            // STOP
            break;
        } else if matches!(
            op,
            0x4E | 0x88 | 0x89 | 0x5D | 0x61 | 0x65 | 0x6C | 0x29 | 0x74
                | 0x85 | 0x86 | 0x87 | 0x7D | 0x64 | 0x73 | 0x75 | 0x8F
                | 0x90 | 0x91 | 0x30 | 0x32 | 0x28 | 0x31 | 0x94 | 0x93
                | 0x52 | 0x62 | 0x6F | 0x81 | 0x92 | 0x51 | 0x97 | 0x98
        ) {
            // Pas d'arguments
        } else if matches!(op, 0x4B | 0x68 | 0x71 | 0x80 | 0x82) {
            // 1 octet
            pos += 1;
        } else if matches!(op, 0x4D | 0x83) {
            // 2 octets
            pos += 2;
        } else if matches!(op, 0x4A | 0x6A | 0x72 | 0x84) {
            // 4 octets
            pos += 4;
        } else if matches!(op, 0x47 | 0x95) {
            // 8 octets
            pos += 8;
        } else if matches!(op, 0x55 | 0x43 | 0x8C | 0x8A) {
            // 1 octet longueur + données
            if pos < log.len() {
                let slen = log[pos] as usize;
                pos += 1 + slen;
                if (op == 0x55 || op == 0x8C) && start + 2 + slen <= log.len() {
                    if let Ok(s) = std::str::from_utf8(&log[start + 2..start + 2 + slen]) {
                        if let Some(prop) = try_read_var(log, pos, s) {
                            props.push(prop);
                        }
                    }
                }
            }
        } else if matches!(op, 0x54 | 0x42 | 0x58 | 0x8B) {
            // 4 octets longueur (LE) + données
            if pos + 4 <= log.len() {
                let slen = u32::from_le_bytes(log[pos..pos + 4].try_into().unwrap_or([0; 4])) as usize;
                pos += 4 + slen;
                if op == 0x58 && start + 5 + slen <= log.len() {
                    if let Ok(s) = std::str::from_utf8(&log[start + 5..start + 5 + slen]) {
                        if let Some(prop) = try_read_var(log, pos, s) {
                            props.push(prop);
                        }
                    }
                }
            }
        } else if matches!(op, 0x8E | 0x96 | 0x8D) {
            // 8 octets longueur (LE) + données
            if pos + 8 <= log.len() {
                let slen = u64::from_le_bytes(log[pos..pos + 8].try_into().unwrap_or([0; 8])) as usize;
                pos += 8 + slen;
            }
        } else if matches!(op, 0x49 | 0x4C | 0x46 | 0x53 | 0x56 | 0x67 | 0x70 | 0x50) {
            // Chaîne terminée par \n
            if let Some(idx) = log[pos..].iter().position(|&b| b == b'\n') {
                pos += idx + 1;
            } else {
                pos = log.len();
            }
        } else if matches!(op, 0x63 | 0x69) {
            // Deux chaînes terminées par \n
            if let Some(idx1) = log[pos..].iter().position(|&b| b == b'\n') {
                pos += idx1 + 1;
                if let Some(idx2) = log[pos..].iter().position(|&b| b == b'\n') {
                    pos += idx2 + 1;
                } else {
                    pos = log.len();
                }
            } else {
                pos = log.len();
            }
        } else {
            // Opcode inconnu, arrêt de précaution
            break;
        }
    }

    props
}

fn try_read_var(log: &[u8], mut vpos: usize, key_str: &str) -> Option<RenpyProperty> {
    let raw_name = key_str.strip_prefix("store.")?;
    if raw_name.is_empty() {
        return None;
    }

    let (section, name) = if let Some((sec, sub)) = raw_name.split_once('.') {
        (sec.to_string(), sub.to_string())
    } else if raw_name.starts_with('_') {
        ("Système".to_string(), raw_name.to_string())
    } else {
        ("Variables".to_string(), raw_name.to_string())
    };

    // Saute les opcodes de mémoization qui s'insèrent immédiatement après la clé
    if vpos >= log.len() {
        return None;
    }
    let vop = log[vpos];
    if vop == 0x71 {
        // BINPUT (1 octet arg)
        vpos += 2;
    } else if vop == 0x72 {
        // LONG_BINPUT (4 octets arg)
        vpos += 5;
    } else if vop == 0x94 {
        // MEMOIZE (0 octet arg)
        vpos += 1;
    }

    if vpos >= log.len() {
        return None;
    }
    let val_op = log[vpos];
    let val_offset = vpos;

    match val_op {
        0x4B => {
            // BININT1 (1 octet)
            if vpos + 1 < log.len() {
                let n = log[vpos + 1];
                Some(RenpyProperty {
                    name,
                    section,
                    kind: "number".into(),
                    value: json!(n),
                    val_offset,
                    val_size: 2,
                    val_type: RenpyValType::BinInt1,
                })
            } else {
                None
            }
        }
        0x4D => {
            // BININT2 (2 octets LE)
            if vpos + 3 <= log.len() {
                let n = u16::from_le_bytes(log[vpos + 1..vpos + 3].try_into().ok()?);
                Some(RenpyProperty {
                    name,
                    section,
                    kind: "number".into(),
                    value: json!(n),
                    val_offset,
                    val_size: 3,
                    val_type: RenpyValType::BinInt2,
                })
            } else {
                None
            }
        }
        0x4A => {
            // BININT (4 octets LE i32)
            if vpos + 5 <= log.len() {
                let n = i32::from_le_bytes(log[vpos + 1..vpos + 5].try_into().ok()?);
                Some(RenpyProperty {
                    name,
                    section,
                    kind: "number".into(),
                    value: json!(n),
                    val_offset,
                    val_size: 5,
                    val_type: RenpyValType::BinInt,
                })
            } else {
                None
            }
        }
        0x47 => {
            // BINFLOAT (8 octets BE f64)
            if vpos + 9 <= log.len() {
                let f = f64::from_be_bytes(log[vpos + 1..vpos + 9].try_into().ok()?);
                let num = serde_json::Number::from_f64(f)?;
                Some(RenpyProperty {
                    name,
                    section,
                    kind: "number".into(),
                    value: Value::Number(num),
                    val_offset,
                    val_size: 9,
                    val_type: RenpyValType::BinFloat,
                })
            } else {
                None
            }
        }
        0x88 => {
            // NEWTRUE
            Some(RenpyProperty {
                name,
                section,
                kind: "boolean".into(),
                value: Value::Bool(true),
                val_offset,
                val_size: 1,
                val_type: RenpyValType::BoolTrue,
            })
        }
        0x89 => {
            // NEWFALSE
            Some(RenpyProperty {
                name,
                section,
                kind: "boolean".into(),
                value: Value::Bool(false),
                val_offset,
                val_size: 1,
                val_type: RenpyValType::BoolFalse,
            })
        }
        0x8C => {
            // SHORT_BINUNICODE (1 octet len + utf8)
            if vpos + 1 < log.len() {
                let slen = log[vpos + 1] as usize;
                if vpos + 2 + slen <= log.len() {
                    let s = std::str::from_utf8(&log[vpos + 2..vpos + 2 + slen]).ok()?.to_string();
                    Some(RenpyProperty {
                        name,
                        section,
                        kind: "string".into(),
                        value: Value::String(s),
                        val_offset,
                        val_size: 2 + slen,
                        val_type: RenpyValType::ShortBinUnicode,
                    })
                } else {
                    None
                }
            } else {
                None
            }
        }
        0x58 => {
            // BINUNICODE (4 octets LE len + utf8)
            if vpos + 5 <= log.len() {
                let slen = u32::from_le_bytes(log[vpos + 1..vpos + 5].try_into().ok()?) as usize;
                if vpos + 5 + slen <= log.len() {
                    let s = std::str::from_utf8(&log[vpos + 5..vpos + 5 + slen]).ok()?.to_string();
                    Some(RenpyProperty {
                        name,
                        section,
                        kind: "string".into(),
                        value: Value::String(s),
                        val_offset,
                        val_size: 5 + slen,
                        val_type: RenpyValType::BinUnicode,
                    })
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Convertit les propriétés Ren'Py en liste de `Field` pour l'interface de SaveVault.
pub fn renpy_to_fields(props: &[RenpyProperty]) -> Vec<Field> {
    props
        .iter()
        .map(|p| Field {
            path: vec![p.section.clone(), p.name.clone()],
            kind: p.kind.clone(),
            value: p.value.clone(),
        })
        .collect()
}

/// Applique les modifications de variables sur le tampon binaire Ren'Py.
/// Trie les remplacements par offset décroissant pour garantir la stabilité des indices.
pub fn apply_renpy_changes(save: &RenpySave, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut log = save.log_data.clone();

    // Associe chaque changement à une propriété
    let mut mapped: Vec<(&RenpyProperty, &FieldChange)> = Vec::new();
    for ch in changes {
        let prop = save.props.iter().find(|p| {
            if ch.path.len() >= 2 {
                p.section == ch.path[0] && p.name == ch.path[1]
            } else if let Some(last) = ch.path.last() {
                &p.name == last
            } else {
                false
            }
        });
        if let Some(p) = prop {
            mapped.push((p, ch));
        }
    }

    // IMPORTANT : Trier par val_offset DÉCROISSANT (du plus grand offset au plus petit)
    mapped.sort_by(|a, b| b.0.val_offset.cmp(&a.0.val_offset));

    for (prop, ch) in mapped {
        let off = prop.val_offset;
        let old_size = prop.val_size;
        if off + old_size > log.len() {
            continue;
        }

        let new_bytes: Vec<u8> = match prop.val_type {
            RenpyValType::BinInt1 | RenpyValType::BinInt2 | RenpyValType::BinInt => {
                let n = ch.value.as_i64().ok_or_else(|| {
                    AppError::Msg(format!("« {} » attend un nombre entier.", prop.name))
                })?;
                if (0..=255).contains(&n) && prop.val_type == RenpyValType::BinInt1 {
                    vec![0x4B, n as u8]
                } else if (0..=65535).contains(&n) && prop.val_type == RenpyValType::BinInt2 {
                    let mut b = vec![0x4D];
                    b.extend_from_slice(&(n as u16).to_le_bytes());
                    b
                } else {
                    let i = n as i32;
                    let mut b = vec![0x4A];
                    b.extend_from_slice(&i.to_le_bytes());
                    b
                }
            }
            RenpyValType::BinFloat => {
                let f = ch.value.as_f64().ok_or_else(|| {
                    AppError::Msg(format!("« {} » attend un nombre décimal.", prop.name))
                })?;
                let mut b = vec![0x47];
                b.extend_from_slice(&f.to_be_bytes());
                b
            }
            RenpyValType::BoolTrue | RenpyValType::BoolFalse => {
                let b = ch.value.as_bool().ok_or_else(|| {
                    AppError::Msg(format!("« {} » attend un booléen.", prop.name))
                })?;
                vec![if b { 0x88 } else { 0x89 }]
            }
            RenpyValType::ShortBinUnicode | RenpyValType::BinUnicode => {
                let s = ch.value.as_str().ok_or_else(|| {
                    AppError::Msg(format!("« {} » attend une chaîne de texte.", prop.name))
                })?;
                let s_bytes = s.as_bytes();
                if s_bytes.len() <= 255 {
                    let mut b = vec![0x8C, s_bytes.len() as u8];
                    b.extend_from_slice(s_bytes);
                    b
                } else {
                    let mut b = vec![0x58];
                    b.extend_from_slice(&(s_bytes.len() as u32).to_le_bytes());
                    b.extend_from_slice(s_bytes);
                    b
                }
            }
        };

        log.splice(off..off + old_size, new_bytes);
    }

    if save.is_zip {
        let mut out_buf = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut out_buf);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

            for (name, content) in &save.zip_entries {
                if name == "log" {
                    continue;
                }
                if name == "signatures" {
                    if let Some(sig) = crate::renpy_sign::sign(&log) {
                        writer.start_file("signatures", opts)?;
                        writer.write_all(sig.as_bytes())?;
                    }
                    continue;
                }
                writer.start_file(name, opts)?;
                writer.write_all(content)?;
            }
            writer.start_file("log", opts)?;
            writer.write_all(&log)?;
            writer.finish()?;
        }
        Ok(out_buf.into_inner())
    } else {
        Ok(log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_test_renpy_log() -> Vec<u8> {
        let mut b = Vec::new();
        // PROTO 2
        b.push(0x80);
        b.push(0x02);
        // EMPTY_DICT
        b.push(0x7D);
        // BINPUT 1
        b.push(0x71);
        b.push(0x01);
        // MARK
        b.push(0x28);

        // Key 1: "store.gold" (SHORT_BINUNICODE)
        b.push(0x8C);
        b.push(b"store.gold".len() as u8);
        b.extend_from_slice(b"store.gold");
        // Val 1: BININT1 150
        b.push(0x4B);
        b.push(150);

        // Key 2: "store.player_name" (SHORT_BINUNICODE)
        b.push(0x8C);
        b.push(b"store.player_name".len() as u8);
        b.extend_from_slice(b"store.player_name");
        // Val 2: SHORT_BINUNICODE "Hero"
        b.push(0x8C);
        b.push(b"Hero".len() as u8);
        b.extend_from_slice(b"Hero");

        // Key 3: "store.hardcore" (SHORT_BINUNICODE)
        b.push(0x8C);
        b.push(b"store.hardcore".len() as u8);
        b.extend_from_slice(b"store.hardcore");
        // Val 3: NEWTRUE
        b.push(0x88);

        // SETITEMS
        b.push(0x75);
        // STOP
        b.push(0x2E);

        b
    }

    fn build_test_renpy_zip() -> Vec<u8> {
        let log = build_test_renpy_log();
        let mut buf = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file("renpy_version", opts).unwrap();
            writer.write_all(b"Ren'Py 7.4.11").unwrap();
            writer.start_file("log", opts).unwrap();
            writer.write_all(&log).unwrap();
            writer.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn parse_and_modify_renpy_save() {
        let zip_bytes = build_test_renpy_zip();
        assert!(is_renpy(&zip_bytes));

        let save = parse_renpy(&zip_bytes).expect("parse renpy zip");
        assert!(save.is_zip);
        assert_eq!(save.props.len(), 3);
        assert_eq!(save.props[0].name, "gold");
        assert_eq!(save.props[0].value, json!(150));
        assert_eq!(save.props[1].name, "player_name");
        assert_eq!(save.props[1].value, json!("Hero"));
        assert_eq!(save.props[2].name, "hardcore");
        assert_eq!(save.props[2].value, json!(true));

        let changes = vec![
            FieldChange {
                path: vec!["Variables".into(), "gold".into()],
                value: json!(99999),
            },
            FieldChange {
                path: vec!["Variables".into(), "player_name".into()],
                value: json!("Legend"),
            },
            FieldChange {
                path: vec!["Variables".into(), "hardcore".into()],
                value: json!(false),
            },
        ];

        let modified_zip = apply_renpy_changes(&save, &changes).expect("apply renpy changes");
        assert!(is_renpy(&modified_zip));

        let re_save = parse_renpy(&modified_zip).expect("re-parse renpy zip");
        assert_eq!(re_save.props[0].value, json!(99999));
        assert_eq!(re_save.props[1].value, json!("Legend"));
        assert_eq!(re_save.props[2].value, json!(false));
    }

    #[test]
    fn parse_real_renpy_save_if_exists() {
        let p = std::path::Path::new(r"C:\Users\33665\AppData\Roaming\RenPy\Agency-1643047951\1-1-LT1.save");
        if !p.exists() {
            return;
        }
        let bytes = std::fs::read(p).expect("read save");
        assert!(is_renpy(&bytes));
        let save = parse_renpy(&bytes).expect("parse save");
        assert!(save.props.len() > 100);
        let dianalove = save.props.iter().find(|p| p.name == "dianalove");
        assert!(dianalove.is_some());
        assert_eq!(dianalove.unwrap().value, json!(6));
    }
}
