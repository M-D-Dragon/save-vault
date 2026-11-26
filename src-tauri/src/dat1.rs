//! Analyseur et éditeur pour les sauvegardes Insomniac Games (`1TAD` / `DAT1`).
//! Utilisé par *Marvel's Spider-Man Remastered*, *Spider-Man: Miles Morales*,
//! *Spider-Man 2* et *Ratchet & Clank: Rift Apart*.
//!
//! Structure du conteneur :
//! - En-tête (16 octets) : magic `"1TAD"`, version/type (`u32 LE`), taille totale (`u32 LE`), nombre de sections (`u32 LE`).
//! - Table des sections (`count * 12` octets) : `(tag_hash: u32, offset: u32, size: u32)`.
//! - Table globale des chaînes (entre la table des sections et la première section) : chaînes UTF-8 terminées par `\0`.
//! - Sections Config (`0x03150044`) : arbres d'objets dont chaque nom de propriété pointe dans la table des chaînes.
//!
//! Les scalaires et chaînes de longueur fixe sont modifiés **sur place** afin de préserver intégralement
//! tous les offsets de sections et la table globale des chaînes.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, Result};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dat1ValKind {
    U8,
    U16,
    U32,
    U64,
    I8,
    I16,
    I32,
    I64,
    F32,
    Bool,
    FixedAscii(usize),
    VarString(usize),
}

#[derive(Clone)]
pub struct Dat1Property {
    pub path: Vec<String>,
    pub kind: &'static str,
    pub value: Value,
    offset: usize,
    val_kind: Dat1ValKind,
}

#[derive(Clone)]
pub struct Dat1Doc {
    pub raw: Vec<u8>,
    pub props: Vec<Dat1Property>,
}

pub fn is_dat1(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"1TAD") || bytes.len() < 16 {
        return false;
    }
    let total = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let count = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    count > 0 && count <= 256 && 16 + count * 12 <= bytes.len() && total <= bytes.len() + 64
}

#[inline]
fn align_up(v: usize, align: usize) -> usize {
    (v + align - 1) & !(align - 1)
}

#[inline]
fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes)
}

#[inline]
fn read_u16(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).and_then(|s| s.try_into().ok()).map(u16::from_le_bytes)
}

#[inline]
fn read_u64(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).and_then(|s| s.try_into().ok()).map(u64::from_le_bytes)
}

fn read_cstr(data: &[u8], off: usize, str_end: usize) -> Option<String> {
    if off < 16 || off >= str_end || off >= data.len() {
        return None;
    }
    let limit = str_end.min(data.len());
    let rel = data[off..limit].iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&data[off..off + rel]).into_owned())
}

fn friendly_section_name(idx: usize, tag: u32, tree_keys: &[String]) -> String {
    if let Some(first) = tree_keys.first() {
        match first.as_str() {
            "Benchmarks" => return "Benchmarks".into(),
            "Segments" => return "StorySegments".into(),
            "TowerData" => return "Towers".into(),
            "LandmarkData" => return "Landmarks".into(),
            "Challenges" => return "Challenges".into(),
            "Trophies" => return "Trophies".into(),
            "CurrentLightingMode" => return "WorldState".into(),
            "CircuitPuzzleSave" => return "PlayerSave".into(),
            _ => return format!("Section_{idx}_{first}"),
        }
    }
    format!("Section_{idx}_{tag:08X}")
}

fn parse_node(
    full: &[u8],
    sec_abs_off: usize,
    buf: &[u8],
    pos: usize,
    str_end: usize,
    path: &[String],
    out: &mut Vec<Dat1Property>,
    root_keys_out: Option<&mut Vec<String>>,
    depth: usize,
) -> Option<usize> {
    if depth > 12 || pos + 12 > buf.len() {
        return None;
    }
    let magic = read_u32(buf, pos)?;
    if magic != 0x0315_0044 {
        return None;
    }
    let nprops = read_u32(buf, pos + 4)? as usize;
    let bsize = read_u32(buf, pos + 8)? as usize;
    if nprops > 512 || pos + 12 + nprops * 12 > buf.len() {
        return None;
    }
    let node_end = (pos + 12 + bsize).min(buf.len());
    let mut entries = Vec::with_capacity(nprops);
    let mut root_keys = Vec::with_capacity(nprops);

    for i in 0..nprops {
        let h = read_u32(buf, pos + 12 + i * 8)?;
        let fv = read_u32(buf, pos + 12 + i * 8 + 4)?;
        let no = read_u32(buf, pos + 12 + nprops * 8 + i * 4)? as usize;
        let name = read_cstr(full, no, str_end).unwrap_or_else(|| format!("prop_{h:08x}"));
        if depth == 0 {
            root_keys.push(name.clone());
        }
        let typ = ((fv >> 24) & 0xFF) as u8;
        let cnt = ((fv & 0x00FF_FFFF) >> 4) as usize;
        entries.push((name, typ, cnt));
    }
    if let Some(rk) = root_keys_out {
        *rk = root_keys;
    }

    let mut cur = pos + 12 + nprops * 12;
    for (nm, typ, cnt) in entries {
        if typ == 0x13 || cnt == 0 {
            continue;
        }
        let mut p = path.to_vec();
        p.push(nm);

        // Tableau de caractères ASCII/UTF-8 fixe (ex. SaveFilename [u8; 256])
        if typ == 0x00 && cnt >= 16 && cur + cnt <= buf.len() {
            let slice = &buf[cur..cur + cnt];
            let nul = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
            if slice[..nul].iter().all(|&b| b >= 0x20 && b != 0x7F) {
                let text = String::from_utf8_lossy(&slice[..nul]).into_owned();
                out.push(Dat1Property {
                    path: p,
                    kind: "string",
                    value: Value::String(text),
                    offset: sec_abs_off + cur,
                    val_kind: Dat1ValKind::FixedAscii(cnt),
                });
                cur += cnt;
                continue;
            }
        }

        for idx in 0..cnt {
            if out.len() >= 12_000 {
                return Some(node_end);
            }
            let item_path = if cnt == 1 {
                p.clone()
            } else {
                let mut ip = p.clone();
                ip.push(format!("[{idx}]"));
                ip
            };
            match typ {
                0x00 => {
                    if cur >= buf.len() {
                        return None;
                    }
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(buf[cur]),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::U8,
                    });
                    cur += 1;
                }
                0x01 => {
                    cur = align_up(cur, 2);
                    let v = read_u16(buf, cur)?;
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(v),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::U16,
                    });
                    cur += 2;
                }
                0x02 => {
                    cur = align_up(cur, 4);
                    let v = read_u32(buf, cur)?;
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(v),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::U32,
                    });
                    cur += 4;
                }
                0x03 => {
                    cur = align_up(cur, 4);
                    let v = read_u64(buf, cur)?;
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(v),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::U64,
                    });
                    cur += 8;
                }
                0x04 => {
                    if cur >= buf.len() {
                        return None;
                    }
                    let v = buf[cur] as i8;
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(v),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::I8,
                    });
                    cur += 1;
                }
                0x05 => {
                    cur = align_up(cur, 2);
                    let v = read_u16(buf, cur)? as i16;
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(v),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::I16,
                    });
                    cur += 2;
                }
                0x06 => {
                    cur = align_up(cur, 4);
                    let v = read_u32(buf, cur)? as i32;
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(v),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::I32,
                    });
                    cur += 4;
                }
                0x07 => {
                    cur = align_up(cur, 4);
                    let v = read_u64(buf, cur)? as i64;
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: Value::from(v),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::I64,
                    });
                    cur += 8;
                }
                0x08 => {
                    cur = align_up(cur, 4);
                    let bits = read_u32(buf, cur)?;
                    let f = f32::from_le_bytes(bits.to_le_bytes());
                    let val = serde_json::Number::from_f64(f as f64)
                        .map(Value::Number)
                        .unwrap_or(Value::Null);
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "number",
                        value: val,
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::F32,
                    });
                    cur += 4;
                }
                0x0A => {
                    cur = align_up(cur, 4);
                    let slen = read_u32(buf, cur)? as usize;
                    cur += 4;
                    if slen == 0 {
                        out.push(Dat1Property {
                            path: item_path,
                            kind: "string",
                            value: Value::String(String::new()),
                            offset: sec_abs_off + cur,
                            val_kind: Dat1ValKind::VarString(0),
                        });
                    } else {
                        if cur + 12 + slen + 1 > buf.len() {
                            return None;
                        }
                        cur += 12; // CRC32 + CRC64 de la chaîne
                        let s = String::from_utf8_lossy(&buf[cur..cur + slen]).into_owned();
                        out.push(Dat1Property {
                            path: item_path,
                            kind: "string",
                            value: Value::String(s),
                            offset: sec_abs_off + cur,
                            val_kind: Dat1ValKind::VarString(slen),
                        });
                        cur += slen + 1;
                    }
                }
                0x0D => {
                    cur = align_up(cur, 4);
                    if cur + 4 > buf.len() {
                        return None;
                    }
                    let next = parse_node(
                        full,
                        sec_abs_off,
                        buf,
                        cur + 4,
                        str_end,
                        &item_path,
                        out,
                        None,
                        depth + 1,
                    )?;
                    cur = next;
                }
                0x0F => {
                    if cur >= buf.len() {
                        return None;
                    }
                    out.push(Dat1Property {
                        path: item_path,
                        kind: "boolean",
                        value: Value::Bool(buf[cur] != 0),
                        offset: sec_abs_off + cur,
                        val_kind: Dat1ValKind::Bool,
                    });
                    cur += 1;
                }
                _ => return Some(node_end),
            }
        }
    }
    Some(align_up(cur, 4).max(node_end))
}

pub fn parse_dat1(bytes: &[u8]) -> Option<Dat1Doc> {
    if !is_dat1(bytes) {
        return None;
    }
    let count = read_u32(bytes, 12)? as usize;
    let mut secs = Vec::with_capacity(count);
    let mut min_sec_off = bytes.len();
    for i in 0..count {
        let base = 16 + i * 12;
        let tag = read_u32(bytes, base)?;
        let off = read_u32(bytes, base + 4)? as usize;
        let size = read_u32(bytes, base + 8)? as usize;
        if off.saturating_add(size) > bytes.len() || off < 16 + count * 12 {
            return None;
        }
        if off < min_sec_off {
            min_sec_off = off;
        }
        secs.push((tag, off, size));
    }

    let str_end = min_sec_off;
    let mut props = Vec::new();
    let mut section_counts: HashMap<String, usize> = HashMap::new();

    for (sec_idx, (tag, off, size)) in secs.into_iter().enumerate() {
        let buf = &bytes[off..off + size];
        let mut cursor = 0usize;
        while cursor + 16 <= buf.len() {
            let Some(rel_hit) = buf[cursor..].windows(4).position(|w| w == [0x44, 0x00, 0x15, 0x03]) else {
                break;
            };
            let hit = cursor + rel_hit;
            let mut root_keys = Vec::new();
            let mut local_props = Vec::new();
            if let Some(endp) = parse_node(
                bytes,
                off,
                buf,
                hit,
                str_end,
                &[],
                &mut local_props,
                Some(&mut root_keys),
                0,
            ) {
                let sec_label = friendly_section_name(sec_idx, tag, &root_keys);
                let dup = section_counts.entry(sec_label.clone()).or_insert(0);
                *dup += 1;
                let final_sec = if *dup == 1 { sec_label } else { format!("{sec_label}_{dup}") };
                for mut pr in local_props {
                    let mut new_path = vec![final_sec.clone()];
                    new_path.extend(pr.path);
                    pr.path = new_path;
                    props.push(pr);
                }
                cursor = endp.max(hit + 4);
            } else {
                cursor = hit + 4;
            }
        }
    }

    if props.is_empty() {
        return None;
    }

    // Dédoublonne d'éventuels chemins identiques dans un même conteneur
    let mut seen: BTreeMap<Vec<String>, usize> = BTreeMap::new();
    for p in &mut props {
        let cnt = seen.entry(p.path.clone()).or_insert(0);
        *cnt += 1;
        if *cnt > 1 {
            if let Some(last) = p.path.last_mut() {
                *last = format!("{last}#{cnt}");
            }
        }
    }

    Some(Dat1Doc { raw: bytes.to_vec(), props })
}

pub fn dat1_to_fields(doc: &Dat1Doc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field {
            path: p.path.clone(),
            kind: p.kind.into(),
            value: p.value.clone(),
        })
        .collect()
}

pub fn apply_changes(doc: &mut Dat1Doc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    for ch in changes {
        let prop = doc
            .props
            .iter_mut()
            .find(|p| p.path == ch.path)
            .ok_or_else(|| crate::error::AppError::Msg(format!("Champ DAT1 introuvable : {}", ch.path.join("."))))?;

        match prop.val_kind {
            Dat1ValKind::U8 => {
                let n = ch.value.as_u64().or_else(|| ch.value.as_f64().map(|f| f as u64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                let v = u8::try_from(n).map_err(|_| crate::error::AppError::Msg("Valeur hors limites (0..255).".into()))?;
                doc.raw[prop.offset] = v;
            }
            Dat1ValKind::I8 => {
                let n = ch.value.as_i64().or_else(|| ch.value.as_f64().map(|f| f as i64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                let v = i8::try_from(n).map_err(|_| crate::error::AppError::Msg("Valeur hors limites (-128..127).".into()))?;
                doc.raw[prop.offset] = v as u8;
            }
            Dat1ValKind::U16 => {
                let n = ch.value.as_u64().or_else(|| ch.value.as_f64().map(|f| f as u64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                let v = u16::try_from(n).map_err(|_| crate::error::AppError::Msg("Valeur hors limites (u16).".into()))?;
                doc.raw[prop.offset..prop.offset + 2].copy_from_slice(&v.to_le_bytes());
            }
            Dat1ValKind::I16 => {
                let n = ch.value.as_i64().or_else(|| ch.value.as_f64().map(|f| f as i64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                let v = i16::try_from(n).map_err(|_| crate::error::AppError::Msg("Valeur hors limites (i16).".into()))?;
                doc.raw[prop.offset..prop.offset + 2].copy_from_slice(&v.to_le_bytes());
            }
            Dat1ValKind::U32 => {
                let n = ch.value.as_u64().or_else(|| ch.value.as_f64().map(|f| f as u64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                let v = u32::try_from(n).map_err(|_| crate::error::AppError::Msg("Valeur hors limites (u32).".into()))?;
                doc.raw[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            Dat1ValKind::I32 => {
                let n = ch.value.as_i64().or_else(|| ch.value.as_f64().map(|f| f as i64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                let v = i32::try_from(n).map_err(|_| crate::error::AppError::Msg("Valeur hors limites (i32).".into()))?;
                doc.raw[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            Dat1ValKind::U64 => {
                let n = ch.value.as_u64().or_else(|| ch.value.as_f64().map(|f| f as u64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                doc.raw[prop.offset..prop.offset + 8].copy_from_slice(&n.to_le_bytes());
            }
            Dat1ValKind::I64 => {
                let n = ch.value.as_i64().or_else(|| ch.value.as_f64().map(|f| f as i64)).ok_or_else(|| crate::error::AppError::Msg("Entier attendu.".into()))?;
                doc.raw[prop.offset..prop.offset + 8].copy_from_slice(&n.to_le_bytes());
            }
            Dat1ValKind::F32 => {
                let f = ch.value.as_f64().ok_or_else(|| crate::error::AppError::Msg("Nombre flottant attendu.".into()))? as f32;
                if !f.is_finite() {
                    return msg("Nombre flottant invalide.");
                }
                doc.raw[prop.offset..prop.offset + 4].copy_from_slice(&f.to_le_bytes());
            }
            Dat1ValKind::Bool => {
                let b = ch.value.as_bool().ok_or_else(|| crate::error::AppError::Msg("Booléen attendu.".into()))?;
                doc.raw[prop.offset] = if b { 1 } else { 0 };
            }
            Dat1ValKind::FixedAscii(cap) => {
                let s = ch.value.as_str().ok_or_else(|| crate::error::AppError::Msg("Chaîne attendue.".into()))?;
                if s.len() >= cap {
                    return msg(format!("Texte trop long (max {} octets).", cap - 1));
                }
                doc.raw[prop.offset..prop.offset + cap].fill(0);
                doc.raw[prop.offset..prop.offset + s.len()].copy_from_slice(s.as_bytes());
            }
            Dat1ValKind::VarString(max_len) => {
                let s = ch.value.as_str().ok_or_else(|| crate::error::AppError::Msg("Chaîne attendue.".into()))?;
                if max_len == 0 || s.len() > max_len {
                    return msg(format!(
                        "Cette chaîne Insomniac ne peut pas dépasser sa capacité d'origine ({max_len} octets)."
                    ));
                }
                doc.raw[prop.offset..prop.offset + max_len].fill(0);
                doc.raw[prop.offset..prop.offset + s.len()].copy_from_slice(s.as_bytes());
            }
        }
        prop.value = ch.value.clone();
    }
    Ok(doc.raw.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dat1_synthetique_lecture_et_modification() {
        // Construit un conteneur 1TAD minimal avec une table des chaînes et un noeud 0x03150044
        let mut buf = Vec::new();
        buf.extend_from_slice(b"1TAD");
        buf.extend_from_slice(&8u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // total_size patché à la fin
        buf.extend_from_slice(&1u32.to_le_bytes()); // 1 section
        let sec_table_pos = buf.len();
        buf.extend_from_slice(&0x12345678u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // sec_off patché
        buf.extend_from_slice(&0u32.to_le_bytes()); // sec_size patché

        let name1_off = buf.len() as u32;
        buf.extend_from_slice(b"PlayerLevel\0");
        let name2_off = buf.len() as u32;
        buf.extend_from_slice(b"NewGamePlus\0");
        while buf.len() % 4 != 0 {
            buf.push(0);
        }

        let sec_off = buf.len();
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0x0315_0044u32.to_le_bytes());
        buf.extend_from_slice(&2u32.to_le_bytes()); // 2 props
        buf.extend_from_slice(&28u32.to_le_bytes()); // bsize = 2*12 + 4
        buf.extend_from_slice(&0x11111111u32.to_le_bytes());
        buf.extend_from_slice(&0x0000_0010u32.to_le_bytes()); // u8 x1
        buf.extend_from_slice(&0x22222222u32.to_le_bytes());
        buf.extend_from_slice(&0x0F00_0010u32.to_le_bytes()); // bool x1
        buf.extend_from_slice(&name1_off.to_le_bytes());
        buf.extend_from_slice(&name2_off.to_le_bytes());
        buf.push(15); // PlayerLevel = 15
        buf.push(0);  // NewGamePlus = false
        buf.extend_from_slice(&[0, 0]);
        let sec_size = buf.len() - sec_off;

        let total = buf.len() as u32;
        buf[8..12].copy_from_slice(&total.to_le_bytes());
        buf[sec_table_pos + 4..sec_table_pos + 8].copy_from_slice(&(sec_off as u32).to_le_bytes());
        buf[sec_table_pos + 8..sec_table_pos + 12].copy_from_slice(&(sec_size as u32).to_le_bytes());

        assert!(is_dat1(&buf));
        let mut doc = parse_dat1(&buf).unwrap();
        assert_eq!(doc.props.len(), 2);
        assert_eq!(doc.props[0].path, vec!["Section_0_PlayerLevel", "PlayerLevel"]);
        assert_eq!(doc.props[0].value, json!(15));
        assert_eq!(doc.props[1].value, json!(false));

        let out = apply_changes(
            &mut doc,
            &[
                FieldChange { path: vec!["Section_0_PlayerLevel".into(), "PlayerLevel".into()], value: json!(50) },
                FieldChange { path: vec!["Section_0_PlayerLevel".into(), "NewGamePlus".into()], value: json!(true) },
            ],
        )
        .unwrap();

        let re = parse_dat1(&out).unwrap();
        assert_eq!(re.props[0].value, json!(50));
        assert_eq!(re.props[1].value, json!(true));
    }

    #[test]
    fn parse_real_spiderman_save_if_exists() {
        let Some(home) = dirs::document_dir() else { return };
        let sm = home.join("Marvel's Spider-Man Remastered");
        if !sm.is_dir() {
            return;
        }
        for e in walkdir::WalkDir::new(&sm).max_depth(3).into_iter().filter_map(|e| e.ok()) {
            if e.file_type().is_file() && e.path().extension().and_then(|x| x.to_str()) == Some("save") {
                let bytes = std::fs::read(e.path()).unwrap();
                assert!(is_dat1(&bytes));
                let doc = parse_dat1(&bytes).expect("Spider-Man .save doit être décodé");
                let fname = e.file_name().to_string_lossy();
                let min_fields = if fname.starts_with("slot") { 1000 } else { 30 };
                assert!(
                    doc.props.len() > min_fields,
                    "Trop peu de champs extraits pour {fname}: {}",
                    doc.props.len()
                );
            }
        }
    }
}
