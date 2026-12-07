//! Analyseur et éditeur sur place pour les sauvegardes **Remedy Northlight Engine (`.chunk`)** :
//! *Control*, *Alan Wake*, *Quantum Break*.
//!
//! Structure vérifiée :
//! - `[u32 version_1 = 6][u32 version_2 = 6][u32 crc32][u32 name_len][name ASCII][données…]`
//! - Le champ `crc32` à l'offset `0x08` est le CRC32 IEEE calculé sur `bytes[12..]`.
//! - `persistent.chunk` embarque une table triée de variables de 20 octets (`[id][unk][type][valeur][extra]`).

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use flate2::Crc;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const MAX_FIELDS: usize = 8_000;

fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc::new();
    c.update(data);
    c.sum()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NlKind {
    Bool32,
    I32,
    F32,
    ReadOnly,
}

#[derive(Clone)]
struct NlProp {
    path: Vec<String>,
    kind: &'static str,
    value: Value,
    offset: usize,
    val_kind: NlKind,
}

#[derive(Clone)]
pub struct NorthlightDoc {
    raw: Vec<u8>,
    props: Vec<NlProp>,
}

pub fn is_northlight(bytes: &[u8]) -> bool {
    if bytes.len() < 20 {
        return false;
    }
    let v1 = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let v2 = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if v1 != 6 || v2 != 6 {
        return false;
    }
    let stored_crc = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let nlen = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    if !(2..=64).contains(&nlen) || 16 + nlen > bytes.len() {
        return false;
    }
    let name_ok = bytes[16..16 + nlen].iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    name_ok && crc32(&bytes[12..]) == stored_crc
}

fn push_ro(props: &mut Vec<NlProp>, sec: &str, key: &str, kind: &'static str, value: Value) {
    props.push(NlProp {
        path: vec![sec.into(), key.into()],
        kind,
        value,
        offset: 0,
        val_kind: NlKind::ReadOnly,
    });
}

fn f32_json(v: f32) -> Value {
    if !v.is_finite() {
        return json!(0.0);
    }
    let d: f64 = format!("{v}").parse().unwrap_or(v as f64);
    serde_json::Number::from_f64(d).map_or_else(|| json!(0.0), Value::Number)
}

/// Recherche la table triée de variables de 20 octets dans `persistent.chunk`.
fn scan_persistent_table(bytes: &[u8], start_search: usize, props: &mut Vec<NlProp>) {
    let limit = bytes.len().min(start_search + 256);
    for off in start_search..limit {
        if off + 24 > bytes.len() {
            break;
        }
        let count = u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]) as usize;
        if !(8..=5000).contains(&count) {
            continue;
        }
        let tbl = off + 4;
        if tbl + count * 20 > bytes.len() {
            continue;
        }
        // Vérifie que les 6 premières entrées ont des IDs strictement croissants et kind in 0..=3.
        let mut prev_id = 0u32;
        let mut ok = true;
        for i in 0..count.min(6) {
            let e = tbl + i * 20;
            let id = u32::from_le_bytes([bytes[e], bytes[e + 1], bytes[e + 2], bytes[e + 3]]);
            let unk = u32::from_le_bytes([bytes[e + 4], bytes[e + 5], bytes[e + 6], bytes[e + 7]]);
            let kind = u32::from_le_bytes([bytes[e + 8], bytes[e + 9], bytes[e + 10], bytes[e + 11]]);
            if (i > 0 && id <= prev_id) || unk > 16 || kind > 4 {
                ok = false;
                break;
            }
            prev_id = id;
        }
        if !ok {
            continue;
        }

        for i in 0..count {
            if props.len() >= MAX_FIELDS {
                break;
            }
            let e = tbl + i * 20;
            let id = u32::from_le_bytes([bytes[e], bytes[e + 1], bytes[e + 2], bytes[e + 3]]);
            let kind = u32::from_le_bytes([bytes[e + 8], bytes[e + 9], bytes[e + 10], bytes[e + 11]]);
            let val_off = e + 12;
            let val_u32 = u32::from_le_bytes([bytes[val_off], bytes[val_off + 1], bytes[val_off + 2], bytes[val_off + 3]]);
            match kind {
                0 => props.push(NlProp {
                    path: vec!["Variables".into(), format!("[{i:03}] 0x{id:08X} (Bool)")],
                    kind: "boolean",
                    value: Value::Bool(val_u32 != 0),
                    offset: val_off,
                    val_kind: NlKind::Bool32,
                }),
                1 => props.push(NlProp {
                    path: vec!["Variables".into(), format!("[{i:03}] 0x{id:08X} (Int)")],
                    kind: "number",
                    value: json!(val_u32 as i32),
                    offset: val_off,
                    val_kind: NlKind::I32,
                }),
                2 => {
                    let f = f32::from_le_bytes(val_u32.to_le_bytes());
                    props.push(NlProp {
                        path: vec!["Variables".into(), format!("[{i:03}] 0x{id:08X} (Float)")],
                        kind: "number",
                        value: f32_json(f),
                        offset: val_off,
                        val_kind: NlKind::F32,
                    });
                }
                _ => {}
            }
        }
        return;
    }
}

/// Extrait les chaînes préfixées par leur longueur `u32` (labels d'état, zones, quêtes).
fn scan_length_strings(bytes: &[u8], start: usize, props: &mut Vec<NlProp>) {
    let mut pos = start;
    let mut seen = 0usize;
    while pos + 8 <= bytes.len() && props.len() < MAX_FIELDS && seen < 300 {
        let len = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        if (3..=96).contains(&len) && pos + 4 + len <= bytes.len() {
            let s = &bytes[pos + 4..pos + 4 + len];
            if s.iter().all(|&b| b.is_ascii_graphic() || b == b' ') {
                let text = String::from_utf8_lossy(s).into_owned();
                if text.bytes().any(|b| b.is_ascii_alphabetic()) {
                    push_ro(props, "Entries", &format!("[{seen}] 0x{pos:04X}"), "string", Value::String(text));
                    seen += 1;
                    pos += 4 + len;
                    continue;
                }
            }
        }
        pos += 1;
    }
}

pub fn parse_northlight(bytes: &[u8]) -> Option<NorthlightDoc> {
    if !is_northlight(bytes) {
        return None;
    }
    let stored_crc = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let nlen = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let chunk_name = String::from_utf8_lossy(&bytes[16..16 + nlen]).into_owned();

    let mut props = Vec::new();
    push_ro(&mut props, "Metadata", "Format", "string", Value::String("Remedy Northlight (.chunk)".into()));
    push_ro(&mut props, "Metadata", "ChunkName", "string", Value::String(chunk_name.clone()));
    push_ro(&mut props, "Metadata", "CRC32", "string", Value::String(format!("0x{stored_crc:08X}")));

    let payload_start = 16 + nlen;
    if chunk_name == "persistent" {
        scan_persistent_table(bytes, payload_start, &mut props);
    }
    scan_length_strings(bytes, payload_start, &mut props);

    let mut seen: BTreeMap<Vec<String>, usize> = BTreeMap::new();
    for p in &mut props {
        let cnt = seen.entry(p.path.clone()).or_insert(0);
        if *cnt > 0 {
            if let Some(last) = p.path.last_mut() {
                *last = format!("{last} #{}", *cnt + 1);
            }
        }
        *cnt += 1;
    }

    Some(NorthlightDoc { raw: bytes.to_vec(), props })
}

pub fn northlight_to_fields(doc: &NorthlightDoc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field { path: p.path.clone(), kind: p.kind.into(), value: p.value.clone() })
        .collect()
}

pub fn apply_changes(doc: &mut NorthlightDoc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let idx: HashMap<&Vec<String>, usize> = doc.props.iter().enumerate().map(|(i, p)| (&p.path, i)).collect();
    let mut out = doc.raw.clone();

    for ch in changes {
        let label = ch.path.join(" › ");
        let Some(&i) = idx.get(&ch.path) else {
            return msg(format!("Propriété Northlight « {label} » introuvable."));
        };
        let prop = &doc.props[i];
        match prop.val_kind {
            NlKind::ReadOnly => {
                return msg(format!("Le champ « {label} » est en lecture seule."));
            }
            NlKind::Bool32 => {
                let b = ch.value.as_bool().ok_or_else(|| AppError::Msg(format!("« {label} » attend un booléen.")))?;
                out[prop.offset..prop.offset + 4].copy_from_slice(&(if b { 1u32 } else { 0u32 }).to_le_bytes());
            }
            NlKind::I32 => {
                let n = ch
                    .value
                    .as_i64()
                    .or_else(|| ch.value.as_u64().and_then(|u| i64::try_from(u).ok()))
                    .ok_or_else(|| AppError::Msg(format!("« {label} » attend un entier.")))?;
                let v = i32::try_from(n).map_err(|_| AppError::Msg(format!("« {label} » hors limites i32.")))?;
                out[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            NlKind::F32 => {
                let f = ch.value.as_f64().ok_or_else(|| AppError::Msg(format!("« {label} » attend un nombre décimal.")))?;
                out[prop.offset..prop.offset + 4].copy_from_slice(&(f as f32).to_le_bytes());
            }
        }
    }

    // Recalcul automatique du CRC32 IEEE sur bytes[12..] à l'offset 0x08.
    let new_crc = crc32(&out[12..]);
    out[8..12].copy_from_slice(&new_crc.to_le_bytes());

    if let Some(updated) = parse_northlight(&out) {
        *doc = updated;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_persistent_chunk() -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&10u32.to_le_bytes());
        body.extend_from_slice(b"persistent");
        // En-tête minimal + table de 8 variables triées par id (20 octets chacune)
        body.extend_from_slice(&[0u8; 8]);
        body.extend_from_slice(&8u32.to_le_bytes()); // count = 8 (minimum pour scan_persistent_table)
        // Entrée 0 : id=0x0010, kind=2 (float 75.0)
        body.extend_from_slice(&0x0010u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&2u32.to_le_bytes());
        body.extend_from_slice(&75.0f32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        // Entrée 1 : id=0x0020, kind=0 (bool true)
        body.extend_from_slice(&0x0020u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        for i in 2..8u32 {
            body.extend_from_slice(&((i + 1) * 0x0010).to_le_bytes());
            body.extend_from_slice(&1u32.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
        }

        let crc = crc32(&body);
        let mut out = Vec::new();
        out.extend_from_slice(&6u32.to_le_bytes());
        out.extend_from_slice(&6u32.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn northlight_edite_et_recalcule_crc32() {
        let raw = synthetic_persistent_chunk();
        let mut doc = parse_northlight(&raw).expect("parse northlight");
        let fields = northlight_to_fields(&doc);
        let flt = fields.iter().find(|f| f.path[1].contains("0x00000010")).unwrap();
        assert_eq!(flt.value, json!(75.0));

        let edited = apply_changes(
            &mut doc,
            &[
                FieldChange { path: flt.path.clone(), value: json!(999.5) },
                FieldChange { path: vec!["Variables".into(), "[001] 0x00000020 (Bool)".into()], value: json!(false) },
            ],
        )
        .unwrap();
        assert!(is_northlight(&edited));
        let doc2 = parse_northlight(&edited).unwrap();
        let f2 = northlight_to_fields(&doc2);
        assert_eq!(f2.iter().find(|f| f.path[1].contains("0x00000010")).unwrap().value, json!(999.5));
        assert_eq!(f2.iter().find(|f| f.path[1].contains("0x00000020")).unwrap().value, json!(false));
    }

    #[test]
    fn parse_real_control_chunks_if_exists() {
        let dir = std::path::Path::new(r"C:\Users\33665\Downloads\a lot of save of diffrent games\Default-Epic-User\savegame-slot-00");
        if !dir.is_dir() {
            return;
        }
        for name in ["global.chunk", "hub.chunk", "persistent.chunk", "research.chunk", "maintenance.chunk", "containment.chunk"] {
            let fp = dir.join(name);
            if !fp.is_file() {
                continue;
            }
            let raw = std::fs::read(&fp).unwrap();
            let doc = parse_northlight(&raw).expect(name);
            assert!(!doc.props.is_empty(), "{name}");
        }
    }
}
