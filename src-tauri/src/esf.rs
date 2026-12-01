//! Analyseur et éditeur sur place pour les sauvegardes **Total War ESF**
//! (*Napoleon: Total War*, *Empire: Total War*, *Shogun 2*, *Rome 2*).
//!
//! Format binaire arborescent identifié par la signature `0x0000ABCE` / `0x0000ABCF` / `0x0000ABCA`,
//! avec dictionnaire de noms d'enregistrements en fin de fichier (`record_names_offset`).
//! Seuls les scalaires de taille fixe (`bool`, entiers 8/16/32/64 bits, `f32`, `f64`) sont modifiés
//! **sur place** afin de ne jamais décaler les pointeurs `end_offset` de l'arbre ESF.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use serde_json::{json, Value};
use std::collections::HashMap;

const MAX_ESF_PROPS: usize = 8_000;
const MAX_DEPTH: usize = 16;
const MAX_ARRAY_ITEMS: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
enum EsfValKind {
    BoolU8,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    ReadOnly,
}

#[derive(Clone)]
pub struct EsfProp {
    pub path: Vec<String>,
    pub kind: &'static str,
    pub value: Value,
    offset: usize,
    val_kind: EsfValKind,
}

#[derive(Clone)]
pub struct EsfDoc {
    pub raw: Vec<u8>,
    pub props: Vec<EsfProp>,
}

pub fn is_esf(bytes: &[u8]) -> bool {
    if bytes.len() < 24 {
        return false;
    }
    let m = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    matches!(m, 0x0000_ABCE | 0x0000_ABCF | 0x0000_ABCA)
}

#[inline]
fn u16_le(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2).and_then(|s| s.try_into().ok()).map(u16::from_le_bytes)
}

#[inline]
fn u32_le(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes)
}

#[inline]
fn i16_le(b: &[u8], off: usize) -> Option<i16> {
    b.get(off..off + 2).and_then(|s| s.try_into().ok()).map(i16::from_le_bytes)
}

#[inline]
fn i32_le(b: &[u8], off: usize) -> Option<i32> {
    b.get(off..off + 4).and_then(|s| s.try_into().ok()).map(i32::from_le_bytes)
}

#[inline]
fn i64_le(b: &[u8], off: usize) -> Option<i64> {
    b.get(off..off + 8).and_then(|s| s.try_into().ok()).map(i64::from_le_bytes)
}

#[inline]
fn u64_le(b: &[u8], off: usize) -> Option<u64> {
    b.get(off..off + 8).and_then(|s| s.try_into().ok()).map(u64::from_le_bytes)
}

#[inline]
fn f32_le(b: &[u8], off: usize) -> Option<f32> {
    b.get(off..off + 4).and_then(|s| s.try_into().ok()).map(f32::from_le_bytes)
}

#[inline]
fn f64_le(b: &[u8], off: usize) -> Option<f64> {
    b.get(off..off + 8).and_then(|s| s.try_into().ok()).map(f64::from_le_bytes)
}

fn read_record_names(bytes: &[u8], rec_off: usize) -> Option<Vec<String>> {
    if rec_off < 16 || rec_off + 2 > bytes.len() {
        return None;
    }
    let count = u16_le(bytes, rec_off)? as usize;
    if count == 0 || count > 20_000 {
        return None;
    }
    let mut cur = rec_off + 2;
    let mut names = Vec::with_capacity(count);
    for _ in 0..count {
        let len = u16_le(bytes, cur)? as usize;
        cur += 2;
        if cur + len > bytes.len() {
            return None;
        }
        names.push(String::from_utf8_lossy(&bytes[cur..cur + len]).into_owned());
        cur += len;
    }
    Some(names)
}

struct Walker<'a> {
    b: &'a [u8],
    names: &'a [String],
    props: Vec<EsfProp>,
}

impl<'a> Walker<'a> {
    fn push_scalar(
        &mut self,
        path: &[String],
        idx: usize,
        label: &str,
        kind: &'static str,
        value: Value,
        offset: usize,
        val_kind: EsfValKind,
    ) {
        if self.props.len() >= MAX_ESF_PROPS {
            return;
        }
        let mut p = path.to_vec();
        p.push(format!("{label}_{idx}"));
        self.props.push(EsfProp {
            path: p,
            kind,
            value,
            offset,
            val_kind,
        });
    }

    fn walk(&mut self, start: usize, end: usize, path: &mut Vec<String>, depth: usize) {
        if depth > MAX_DEPTH || start >= end || end > self.b.len() || self.props.len() >= MAX_ESF_PROPS {
            return;
        }
        let mut pos = start;
        let mut field_idx = 0usize;
        let mut child_counts: HashMap<String, usize> = HashMap::new();

        while pos < end && self.props.len() < MAX_ESF_PROPS {
            let tag = self.b[pos];
            pos += 1;

            match tag {
                0x80 => {
                    // Record node: [u16 ridx][u8 ver][u32 end_offset]
                    let (Some(ridx), Some(rend)) = (u16_le(self.b, pos), u32_le(self.b, pos + 3)) else {
                        break;
                    };
                    let rend = rend as usize;
                    pos += 7;
                    if rend < pos || rend > end {
                        break;
                    }
                    let base_name = self
                        .names
                        .get(ridx as usize)
                        .cloned()
                        .unwrap_or_else(|| format!("Record_{ridx}"));
                    let cnt = child_counts.entry(base_name.clone()).or_insert(0);
                    *cnt += 1;
                    let seg = if *cnt > 1 {
                        format!("{base_name}#{}", *cnt)
                    } else {
                        base_name
                    };
                    path.push(seg);
                    self.walk(pos, rend, path, depth + 1);
                    path.pop();
                    pos = rend;
                }
                0x81 => {
                    // Record array: [u16 ridx][u8 ver][u32 end_offset][u32 count]
                    let (Some(ridx), Some(rend), Some(nitems)) = (
                        u16_le(self.b, pos),
                        u32_le(self.b, pos + 3),
                        u32_le(self.b, pos + 7),
                    ) else {
                        break;
                    };
                    let rend = rend as usize;
                    pos += 11;
                    if rend < pos || rend > end {
                        break;
                    }
                    let base_name = self
                        .names
                        .get(ridx as usize)
                        .cloned()
                        .unwrap_or_else(|| format!("Array_{ridx}"));
                    let cnt = child_counts.entry(base_name.clone()).or_insert(0);
                    *cnt += 1;
                    let seg = if *cnt > 1 {
                        format!("{base_name}#{}", *cnt)
                    } else {
                        base_name
                    };
                    path.push(seg);
                    let mut cur = pos;
                    let cap = (nitems as usize).min(MAX_ARRAY_ITEMS);
                    for idx in 0..cap {
                        let Some(iend) = u32_le(self.b, cur) else { break };
                        let iend = iend as usize;
                        cur += 4;
                        if iend < cur || iend > rend {
                            break;
                        }
                        path.push(format!("[{idx}]"));
                        self.walk(cur, iend, path, depth + 1);
                        path.pop();
                        cur = iend;
                    }
                    path.pop();
                    pos = rend;
                }
                0x01 => {
                    let Some(&v) = self.b.get(pos) else { break };
                    self.push_scalar(path, field_idx, "bool", "boolean", Value::Bool(v != 0), pos, EsfValKind::BoolU8);
                    pos += 1;
                    field_idx += 1;
                }
                0x02 => {
                    let Some(&v) = self.b.get(pos) else { break };
                    self.push_scalar(path, field_idx, "i8", "number", json!(v as i8), pos, EsfValKind::I8);
                    pos += 1;
                    field_idx += 1;
                }
                0x03 => {
                    let Some(v) = i16_le(self.b, pos) else { break };
                    self.push_scalar(path, field_idx, "i16", "number", json!(v), pos, EsfValKind::I16);
                    pos += 2;
                    field_idx += 1;
                }
                0x04 => {
                    let Some(v) = i32_le(self.b, pos) else { break };
                    self.push_scalar(path, field_idx, "i32", "number", json!(v), pos, EsfValKind::I32);
                    pos += 4;
                    field_idx += 1;
                }
                0x05 => {
                    let Some(v) = i64_le(self.b, pos) else { break };
                    self.push_scalar(path, field_idx, "i64", "number", json!(v), pos, EsfValKind::I64);
                    pos += 8;
                    field_idx += 1;
                }
                0x06 => {
                    let Some(&v) = self.b.get(pos) else { break };
                    self.push_scalar(path, field_idx, "u8", "number", json!(v), pos, EsfValKind::U8);
                    pos += 1;
                    field_idx += 1;
                }
                0x07 => {
                    let Some(v) = u16_le(self.b, pos) else { break };
                    self.push_scalar(path, field_idx, "u16", "number", json!(v), pos, EsfValKind::U16);
                    pos += 2;
                    field_idx += 1;
                }
                0x08 => {
                    let Some(v) = u32_le(self.b, pos) else { break };
                    self.push_scalar(path, field_idx, "u32", "number", json!(v), pos, EsfValKind::U32);
                    pos += 4;
                    field_idx += 1;
                }
                0x09 => {
                    let Some(v) = u64_le(self.b, pos) else { break };
                    self.push_scalar(path, field_idx, "u64", "number", json!(v), pos, EsfValKind::U64);
                    pos += 8;
                    field_idx += 1;
                }
                0x0a => {
                    let Some(v) = f32_le(self.b, pos) else { break };
                    if let Some(n) = serde_json::Number::from_f64(v as f64) {
                        self.push_scalar(path, field_idx, "f32", "number", Value::Number(n), pos, EsfValKind::F32);
                    }
                    pos += 4;
                    field_idx += 1;
                }
                0x0b => {
                    let Some(v) = f64_le(self.b, pos) else { break };
                    if let Some(n) = serde_json::Number::from_f64(v) {
                        self.push_scalar(path, field_idx, "f64", "number", Value::Number(n), pos, EsfValKind::F64);
                    }
                    pos += 8;
                    field_idx += 1;
                }
                0x0c => {
                    // Vec2 (2 x f32)
                    if pos + 8 > end {
                        break;
                    }
                    if let Some(x) = f32_le(self.b, pos).and_then(|v| serde_json::Number::from_f64(v as f64)) {
                        self.push_scalar(path, field_idx, "vec2_x", "number", Value::Number(x), pos, EsfValKind::F32);
                    }
                    if let Some(y) = f32_le(self.b, pos + 4).and_then(|v| serde_json::Number::from_f64(v as f64)) {
                        self.push_scalar(path, field_idx, "vec2_y", "number", Value::Number(y), pos + 4, EsfValKind::F32);
                    }
                    pos += 8;
                    field_idx += 1;
                }
                0x0d => {
                    // Vec3 (3 x f32)
                    if pos + 12 > end {
                        break;
                    }
                    for (axis, rel) in [("vec3_x", 0), ("vec3_y", 4), ("vec3_z", 8)] {
                        if let Some(n) = f32_le(self.b, pos + rel).and_then(|v| serde_json::Number::from_f64(v as f64)) {
                            self.push_scalar(path, field_idx, axis, "number", Value::Number(n), pos + rel, EsfValKind::F32);
                        }
                    }
                    pos += 12;
                    field_idx += 1;
                }
                0x0e => {
                    // UTF-16LE string ([u16 chars])
                    let Some(chars) = u16_le(self.b, pos).map(|n| n as usize) else { break };
                    pos += 2;
                    let byte_len = chars.saturating_mul(2);
                    if pos + byte_len > end {
                        break;
                    }
                    let units: Vec<u16> = self.b[pos..pos + byte_len]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    let s = String::from_utf16_lossy(&units);
                    self.push_scalar(path, field_idx, "str", "string", Value::String(s), pos, EsfValKind::ReadOnly);
                    pos += byte_len;
                    field_idx += 1;
                }
                0x0f => {
                    // ASCII/UTF-8 string ([u16 len])
                    let Some(len) = u16_le(self.b, pos).map(|n| n as usize) else { break };
                    pos += 2;
                    if pos + len > end {
                        break;
                    }
                    let s = String::from_utf8_lossy(&self.b[pos..pos + len]).into_owned();
                    self.push_scalar(path, field_idx, "str", "string", Value::String(s), pos, EsfValKind::ReadOnly);
                    pos += len;
                    field_idx += 1;
                }
                0x40..=0x5f => {
                    // Tableaux typés binaires : u32 end_offset juste après le tag
                    let Some(aend) = u32_le(self.b, pos) else { break };
                    let aend = aend as usize;
                    if aend < pos + 4 || aend > end {
                        break;
                    }
                    pos = aend;
                    field_idx += 1;
                }
                _ => break,
            }
        }
    }
}

pub fn parse_esf(bytes: &[u8]) -> Option<EsfDoc> {
    if !is_esf(bytes) {
        return None;
    }
    let rec_off = u32_le(bytes, 12)? as usize;
    let names = read_record_names(bytes, rec_off)?;
    let mut w = Walker {
        b: bytes,
        names: &names,
        props: Vec::new(),
    };
    let mut path = Vec::new();
    w.walk(16, rec_off, &mut path, 0);
    if w.props.is_empty() {
        return None;
    }
    Some(EsfDoc {
        raw: bytes.to_vec(),
        props: w.props,
    })
}

pub fn esf_to_fields(doc: &EsfDoc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field {
            path: p.path.clone(),
            kind: p.kind.into(),
            value: p.value.clone(),
        })
        .collect()
}

pub fn apply_changes(doc: &mut EsfDoc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut raw = doc.raw.clone();
    for ch in changes {
        let Some(prop) = doc.props.iter().find(|p| p.path == ch.path) else {
            return msg(format!("Champ Total War ESF introuvable : {}", ch.path.join(" › ")));
        };
        let off = prop.offset;
        match prop.val_kind {
            EsfValKind::ReadOnly => {
                return msg(format!(
                    "Le champ texte « {} » est en lecture seule pour préserver les pointeurs ESF.",
                    ch.path.join(" › ")
                ));
            }
            EsfValKind::BoolU8 => {
                let b = ch.value.as_bool().ok_or_else(|| AppError::Msg("Booléen attendu.".into()))?;
                raw[off] = if b { 1 } else { 0 };
            }
            EsfValKind::I8 => {
                let n = ch.value.as_i64().ok_or_else(|| AppError::Msg("Entier i8 attendu.".into()))?;
                let v = i8::try_from(n).map_err(|_| AppError::Msg("Valeur i8 hors limites.".into()))?;
                raw[off] = v as u8;
            }
            EsfValKind::U8 => {
                let n = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier u8 attendu.".into()))?;
                let v = u8::try_from(n).map_err(|_| AppError::Msg("Valeur u8 hors limites.".into()))?;
                raw[off] = v;
            }
            EsfValKind::I16 => {
                let n = ch.value.as_i64().ok_or_else(|| AppError::Msg("Entier i16 attendu.".into()))?;
                let v = i16::try_from(n).map_err(|_| AppError::Msg("Valeur i16 hors limites.".into()))?;
                raw[off..off + 2].copy_from_slice(&v.to_le_bytes());
            }
            EsfValKind::U16 => {
                let n = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier u16 attendu.".into()))?;
                let v = u16::try_from(n).map_err(|_| AppError::Msg("Valeur u16 hors limites.".into()))?;
                raw[off..off + 2].copy_from_slice(&v.to_le_bytes());
            }
            EsfValKind::I32 => {
                let n = ch.value.as_i64().ok_or_else(|| AppError::Msg("Entier i32 attendu.".into()))?;
                let v = i32::try_from(n).map_err(|_| AppError::Msg("Valeur i32 hors limites.".into()))?;
                raw[off..off + 4].copy_from_slice(&v.to_le_bytes());
            }
            EsfValKind::U32 => {
                let n = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier u32 attendu.".into()))?;
                let v = u32::try_from(n).map_err(|_| AppError::Msg("Valeur u32 hors limites.".into()))?;
                raw[off..off + 4].copy_from_slice(&v.to_le_bytes());
            }
            EsfValKind::I64 => {
                let n = ch.value.as_i64().ok_or_else(|| AppError::Msg("Entier i64 attendu.".into()))?;
                raw[off..off + 8].copy_from_slice(&n.to_le_bytes());
            }
            EsfValKind::U64 => {
                let n = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier u64 attendu.".into()))?;
                raw[off..off + 8].copy_from_slice(&n.to_le_bytes());
            }
            EsfValKind::F32 => {
                let f = ch.value.as_f64().ok_or_else(|| AppError::Msg("Nombre flottant attendu.".into()))?;
                if !f.is_finite() {
                    return msg("Flottant non fini refusé.");
                }
                raw[off..off + 4].copy_from_slice(&(f as f32).to_le_bytes());
            }
            EsfValKind::F64 => {
                let f = ch.value.as_f64().ok_or_else(|| AppError::Msg("Nombre flottant attendu.".into()))?;
                if !f.is_finite() {
                    return msg("Flottant non fini refusé.");
                }
                raw[off..off + 8].copy_from_slice(&f.to_le_bytes());
            }
        }
    }
    let updated = parse_esf(&raw)
        .ok_or_else(|| AppError::Msg("Sauvegarde ESF réécrite invalide : écriture annulée.".into()))?;
    *doc = updated;
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esf_synthetique_lecture_et_edition() {
        // Construit un petit fichier ESF ABCE valide avec 1 record CAMPAIGN_HEADER contenant u32 + utf16
        let mut body = Vec::new();
        body.push(0x80);
        body.extend_from_slice(&0u16.to_le_bytes()); // record #0
        body.push(1); // ver
        let end_off_pos = body.len();
        body.extend_from_slice(&0u32.to_le_bytes()); // placeholder end_offset
        body.push(0x04); // i32
        body.extend_from_slice(&5000i32.to_le_bytes());
        body.push(0x0e); // utf16
        let s = "Napoleon";
        body.extend_from_slice(&(s.len() as u16).to_le_bytes());
        for u in s.encode_utf16() {
            body.extend_from_slice(&u.to_le_bytes());
        }
        let rec_end = (16 + body.len()) as u32;
        body[end_off_pos..end_off_pos + 4].copy_from_slice(&rec_end.to_le_bytes());

        let mut buf = Vec::new();
        buf.extend_from_slice(&0x0000_ABCEu32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&12345u32.to_le_bytes());
        let rec_off = 16 + body.len();
        buf.extend_from_slice(&(rec_off as u32).to_le_bytes());
        buf.extend_from_slice(&body);
        buf.extend_from_slice(&1u16.to_le_bytes());
        let rname = b"CAMPAIGN_HEADER";
        buf.extend_from_slice(&(rname.len() as u16).to_le_bytes());
        buf.extend_from_slice(rname);

        let mut doc = parse_esf(&buf).unwrap();
        assert!(doc.props.iter().any(|p| p.path == ["CAMPAIGN_HEADER", "i32_0"] && p.value == json!(5000)));
        assert!(doc.props.iter().any(|p| p.path == ["CAMPAIGN_HEADER", "str_1"] && p.value == json!("Napoleon")));

        let out = apply_changes(
            &mut doc,
            &[FieldChange {
                path: vec!["CAMPAIGN_HEADER".into(), "i32_0".into()],
                value: json!(99999),
            }],
        )
        .unwrap();
        let re = parse_esf(&out).unwrap();
        assert!(re.props.iter().any(|p| p.path == ["CAMPAIGN_HEADER", "i32_0"] && p.value == json!(99999)));
    }

    #[test]
    fn parse_real_empire_total_war_if_exists() {
        let Some(appdata) = dirs::config_dir() else { return };
        let fp = appdata
            .join("The Creative Assembly")
            .join("Empire")
            .join("save_games")
            .join("auto_save.empire_save");
        if !fp.is_file() {
            return;
        }
        let raw = std::fs::read(&fp).unwrap();
        let doc = parse_esf(&raw).unwrap();
        assert!(doc.props.len() > 20);
        assert!(doc.props.iter().any(|p| p.path.first().map(String::as_str) == Some("CAMPAIGN_SAVE_GAME")));
    }
}
