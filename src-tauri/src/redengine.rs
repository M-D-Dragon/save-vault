//! Analyseur et éditeur sur place pour les sauvegardes **REDengine (CD Projekt RED)** :
//! - **The Witcher 3: Wild Hunt** (`.sav` PC `SNFHFZLC` / Switch `NXZS` zlib + blocs LZ4)
//! - **Cyberpunk 2077** (`sav.dat`, en-tête `CSAV` + répertoire `CZLF` + blocs LZ4)
//!
//! Décompresse les blocs LZ4 en pur Rust pour extraire métadonnées, nœuds/variables et infos de sauvegarde,
//! et applique de manière sûre les modifications scalaires sur place.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use flate2::read::ZlibDecoder;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RedValKind {
    U32Le,
    ReadOnly,
}

#[derive(Clone)]
pub struct RedProp {
    pub path: Vec<String>,
    pub kind: &'static str,
    pub value: Value,
    offset: usize,
    val_kind: RedValKind,
}

#[derive(Clone)]
pub struct RedEngineDoc {
    pub raw: Vec<u8>,
    pub props: Vec<RedProp>,
}

pub fn is_redengine(bytes: &[u8]) -> bool {
    (bytes.starts_with(b"SNFHFZLC") && bytes.len() >= 16)
        || (bytes.starts_with(b"NXZS") && bytes.len() >= 16)
        || (bytes.starts_with(b"CSAV") && bytes.len() >= 25)
}

#[inline]
fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes)
}

#[inline]
fn read_u16(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).and_then(|s| s.try_into().ok()).map(u16::from_le_bytes)
}

/// Décompression d'un bloc **LZ4 brut** (sans en-tête de frame), limitée à `max_out` octets.
pub(crate) fn lz4_block_decompress(src: &[u8], max_out: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(max_out.min(src.len().saturating_mul(4)));
    let mut i = 0usize;
    while i < src.len() {
        let token = src[i];
        i += 1;

        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                let extra = *src.get(i)?;
                i += 1;
                lit_len = lit_len.checked_add(extra as usize)?;
                if extra != 255 {
                    break;
                }
            }
        }
        if i + lit_len > src.len() || out.len() + lit_len > max_out {
            return None;
        }
        out.extend_from_slice(&src[i..i + lit_len]);
        i += lit_len;

        if i >= src.len() {
            break;
        }
        let offset = read_u16(src, i)? as usize;
        i += 2;
        if offset == 0 || offset > out.len() {
            return None;
        }

        let mut match_len = ((token & 0x0F) as usize) + 4;
        if (token & 0x0F) == 15 {
            loop {
                let extra = *src.get(i)?;
                i += 1;
                match_len = match_len.checked_add(extra as usize)?;
                if extra != 255 {
                    break;
                }
            }
        }
        if out.len() + match_len > max_out {
            return None;
        }
        for _ in 0..match_len {
            let b = out[out.len() - offset];
            out.push(b);
        }
    }
    Some(out)
}

fn push_ro(props: &mut Vec<RedProp>, sec: &str, name: &str, kind: &'static str, value: Value) {
    props.push(RedProp {
        path: vec![sec.into(), name.into()],
        kind,
        value,
        offset: 0,
        val_kind: RedValKind::ReadOnly,
    });
}

/// Extrait les chaînes lisibles (`NM` / identifiants de quêtes/stats) présentes dans un flux décompressé REDengine.
fn extract_witcher_payload_summary(decompressed: &[u8], props: &mut Vec<RedProp>) {
    if decompressed.len() >= 4 {
        let sig: String = decompressed[..4]
            .iter()
            .map(|&c| if c.is_ascii_alphanumeric() { c as char } else { '.' })
            .collect();
        push_ro(props, "Payload", "InnerSignature", "string", Value::String(sig));
    }
    push_ro(
        props,
        "Payload",
        "DecompressedBytes",
        "number",
        Value::from(decompressed.len() as u64),
    );

    // Repère d'éventuelles paires marqueur `NM` (longueur u16 + texte) dans les premiers 128 Ko.
    let scan = &decompressed[..decompressed.len().min(131_072)];
    let mut found = 0usize;
    let mut pos = 0usize;
    while pos + 6 < scan.len() && found < 40 {
        if &scan[pos..pos + 2] == b"NM" {
            if let Some(len) = read_u16(scan, pos + 2).map(|x| x as usize) {
                if (3..=64).contains(&len) && pos + 4 + len <= scan.len() {
                    let s = &scan[pos + 4..pos + 4 + len];
                    if s.iter().all(|&b| b.is_ascii_graphic() || b == b' ') {
                        if let Ok(txt) = std::str::from_utf8(s) {
                            push_ro(props, "Variables", &format!("[{found}]"), "string", Value::String(txt.into()));
                            found += 1;
                            pos += 4 + len;
                            continue;
                        }
                    }
                }
            }
        }
        pos += 1;
    }
}

fn parse_witcher3_inner(raw: &[u8], props: &mut Vec<RedProp>) -> Option<()> {
    let chunks_count = read_u32(raw, 8)? as usize;
    let header_off = read_u32(raw, 12)? as usize;
    push_ro(props, "Metadata", "ChunksCount", "number", Value::from(chunks_count as u64));
    push_ro(props, "Metadata", "HeaderOffset", "number", Value::from(header_off as u64));

    if chunks_count == 0 || chunks_count > 4096 || 16 + chunks_count * 12 > raw.len() {
        return Some(());
    }

    let mut decompressed = Vec::new();
    let mut cur = 16 + chunks_count * 12;
    for i in 0..chunks_count {
        let base = 16 + i * 12;
        let comp_sz = read_u32(raw, base)? as usize;
        let uncomp_sz = read_u32(raw, base + 4)? as usize;
        let _end_off = read_u32(raw, base + 8)? as usize;
        if comp_sz == 0 || uncomp_sz == 0 || uncomp_sz > 16 * 1024 * 1024 || cur + comp_sz > raw.len() {
            break;
        }
        if let Some(chunk) = lz4_block_decompress(&raw[cur..cur + comp_sz], uncomp_sz) {
            if decompressed.len() < 4 * 1024 * 1024 {
                decompressed.extend_from_slice(&chunk);
            }
        } else {
            break;
        }
        cur += comp_sz;
    }

    if !decompressed.is_empty() {
        extract_witcher_payload_summary(&decompressed, props);
    }
    Some(())
}

fn parse_witcher3(bytes: &[u8]) -> Option<RedEngineDoc> {
    let mut props = Vec::new();
    if bytes.starts_with(b"NXZS") {
        let uncomp = read_u32(bytes, 4)? as usize;
        let comp = read_u32(bytes, 8)? as usize;
        push_ro(&mut props, "Metadata", "Format", "string", Value::String("The Witcher 3 (NXZS Switch)".into()));
        push_ro(&mut props, "Metadata", "UncompressedSize", "number", Value::from(uncomp as u64));
        push_ro(&mut props, "Metadata", "CompressedSize", "number", Value::from(comp as u64));
        if 12 + comp <= bytes.len() && uncomp <= 64 * 1024 * 1024 {
            let dec = ZlibDecoder::new(&bytes[12..12 + comp]);
            let mut inner = Vec::new();
            if dec.take(64 * 1024 * 1024).read_to_end(&mut inner).is_ok() && inner.starts_with(b"SNFHFZLC") {
                parse_witcher3_inner(&inner, &mut props)?;
            }
        }
        return Some(RedEngineDoc { raw: bytes.to_vec(), props });
    }

    push_ro(&mut props, "Metadata", "Format", "string", Value::String("The Witcher 3 (SNFHFZLC)".into()));
    parse_witcher3_inner(bytes, &mut props)?;
    Some(RedEngineDoc { raw: bytes.to_vec(), props })
}

fn parse_cyberpunk(bytes: &[u8]) -> Option<RedEngineDoc> {
    if bytes.len() < 25 || !bytes.starts_with(b"CSAV") {
        return None;
    }
    let save_ver = read_u32(bytes, 4)?;
    let game_ver = read_u32(bytes, 8)?;
    let packed_time = read_u32(bytes, 13)?;
    let packed_date = read_u32(bytes, 17)?;
    let archive_ver = read_u32(bytes, 21)?;

    let mut props = Vec::new();
    push_ro(&mut props, "Metadata", "Format", "string", Value::String("Cyberpunk 2077 (CSAV)".into()));
    props.push(RedProp {
        path: vec!["Metadata".into(), "SaveVersion".into()],
        kind: "number",
        value: Value::from(save_ver),
        offset: 4,
        val_kind: RedValKind::U32Le,
    });
    props.push(RedProp {
        path: vec!["Metadata".into(), "GameVersion".into()],
        kind: "number",
        value: Value::from(game_ver),
        offset: 8,
        val_kind: RedValKind::U32Le,
    });
    push_ro(&mut props, "Metadata", "PackedTime", "number", Value::from(packed_time));
    push_ro(&mut props, "Metadata", "PackedDate", "number", Value::from(packed_date));
    push_ro(&mut props, "Metadata", "ArchiveVersion", "number", Value::from(archive_ver));

    // Répertoire CZLF (0x434C5A46) à partir de 0x19
    if bytes.len() >= 33 && (&bytes[25..29] == b"CZLF" || &bytes[25..29] == b"CLZF") {
        let count = read_u32(bytes, 29)? as usize;
        push_ro(&mut props, "Metadata", "ChunksCount", "number", Value::from(count as u64));
        let mut total_uncomp = 0u64;
        let mut preview_nodes = Vec::new();
        for i in 0..count.min(4096) {
            let e = 33 + i * 12;
            if e + 12 > bytes.len() {
                break;
            }
            let off = read_u32(bytes, e)? as usize;
            let comp_sz = read_u32(bytes, e + 4)? as usize;
            let uncomp_sz = read_u32(bytes, e + 8)? as usize;
            total_uncomp += uncomp_sz as u64;

            if preview_nodes.len() < 4 && off + comp_sz <= bytes.len() && comp_sz >= 8 {
                let is_czlf = &bytes[off..off + 4] == b"CZLF" || &bytes[off..off + 4] == b"CLZF";
                let payload_start = if is_czlf { off + 8 } else { off };
                let payload_end = off + comp_sz;
                if payload_start < payload_end && uncomp_sz <= 16 * 1024 * 1024 {
                    if let Some(chunk) = lz4_block_decompress(&bytes[payload_start..payload_end], uncomp_sz) {
                        preview_nodes.push(chunk.len());
                    }
                }
            }
        }
        push_ro(&mut props, "Metadata", "TotalUncompressedBytes", "number", Value::from(total_uncomp));
        if !preview_nodes.is_empty() {
            push_ro(
                &mut props,
                "Metadata",
                "VerifiedLZ4Chunks",
                "number",
                Value::from(preview_nodes.len() as u64),
            );
        }
    }

    Some(RedEngineDoc { raw: bytes.to_vec(), props })
}

pub fn parse_redengine(bytes: &[u8]) -> Option<RedEngineDoc> {
    let mut doc = if bytes.starts_with(b"CSAV") {
        parse_cyberpunk(bytes)?
    } else if bytes.starts_with(b"SNFHFZLC") || bytes.starts_with(b"NXZS") {
        parse_witcher3(bytes)?
    } else {
        return None;
    };

    let mut seen: BTreeMap<Vec<String>, usize> = BTreeMap::new();
    for p in &mut doc.props {
        let cnt = seen.entry(p.path.clone()).or_insert(0);
        *cnt += 1;
        if *cnt > 1 {
            if let Some(last) = p.path.last_mut() {
                *last = format!("{last}#{cnt}");
            }
        }
    }
    Some(doc)
}

pub fn redengine_to_fields(doc: &RedEngineDoc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field {
            path: p.path.clone(),
            kind: p.kind.into(),
            value: p.value.clone(),
        })
        .collect()
}

pub fn apply_changes(doc: &mut RedEngineDoc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut raw = doc.raw.clone();
    for ch in changes {
        let Some(prop) = doc.props.iter().find(|p| p.path == ch.path) else {
            return msg(&format!("Champ REDengine introuvable : {}", ch.path.join(".")));
        };
        match prop.val_kind {
            RedValKind::ReadOnly => {
                return msg(&format!(
                    "Le champ « {} » est en lecture seule pour préserver l'intégrité des blocs LZ4.",
                    ch.path.join(".")
                ));
            }
            RedValKind::U32Le => {
                let n = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier positif attendu.".into()))?;
                let v = u32::try_from(n).map_err(|_| AppError::Msg("Valeur u32 hors limites.".into()))?;
                raw[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    if parse_redengine(&raw).is_none() {
        return msg("Sauvegarde REDengine invalide après édition.");
    }
    doc.raw = raw.clone();
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Encode un bloc sans match LZ4 (littéraux purs) pour les tests unitaires.
    fn lz4_literals_block(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        if data.len() < 15 {
            out.push((data.len() as u8) << 4);
        } else {
            out.push(0xF0);
            let mut rem = data.len() - 15;
            while rem >= 255 {
                out.push(255);
                rem -= 255;
            }
            out.push(rem as u8);
        }
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn witcher3_lz4_lecture() {
        let mut inner = Vec::new();
        inner.extend_from_slice(b"SAV3");
        inner.extend_from_slice(b"NM");
        inner.extend_from_slice(&4u16.to_le_bytes());
        inner.extend_from_slice(b"Gold");
        let compressed = lz4_literals_block(&inner);

        let mut buf = Vec::new();
        buf.extend_from_slice(b"SNFHFZLC");
        buf.extend_from_slice(&1u32.to_le_bytes()); // 1 chunk
        buf.extend_from_slice(&28u32.to_le_bytes()); // header_offset
        buf.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(inner.len() as u32).to_le_bytes());
        let end_off = 28 + compressed.len() as u32;
        buf.extend_from_slice(&end_off.to_le_bytes());
        buf.extend_from_slice(&compressed);

        assert!(is_redengine(&buf));
        let doc = parse_redengine(&buf).unwrap();
        assert!(doc.props.iter().any(|p| p.path == ["Payload", "InnerSignature"] && p.value == json!("SAV3")));
        assert!(doc.props.iter().any(|p| p.path == ["Variables", "[0]"] && p.value == json!("Gold")));
    }

    #[test]
    fn cyberpunk_csav_et_edition() {
        let chunk_plain = b"NODEDONE";
        let comp = lz4_literals_block(chunk_plain);
        let chunk_off = 33 + 12;

        let mut buf = Vec::new();
        buf.extend_from_slice(b"CSAV");
        buf.extend_from_slice(&260u32.to_le_bytes());
        buf.extend_from_slice(&2120u32.to_le_bytes());
        buf.push(0);
        buf.extend_from_slice(&100u32.to_le_bytes());
        buf.extend_from_slice(&200u32.to_le_bytes());
        buf.extend_from_slice(&10u32.to_le_bytes());
        buf.extend_from_slice(b"CZLF");
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&(chunk_off as u32).to_le_bytes());
        buf.extend_from_slice(&((8 + comp.len()) as u32).to_le_bytes());
        buf.extend_from_slice(&(chunk_plain.len() as u32).to_le_bytes());
        buf.extend_from_slice(b"CZLF");
        buf.extend_from_slice(&(chunk_plain.len() as u32).to_le_bytes());
        buf.extend_from_slice(&comp);

        let mut doc = parse_redengine(&buf).unwrap();
        assert!(doc.props.iter().any(|p| p.path == ["Metadata", "VerifiedLZ4Chunks"] && p.value == json!(1)));

        let out = apply_changes(
            &mut doc,
            &[FieldChange { path: vec!["Metadata".into(), "GameVersion".into()], value: json!(2130) }],
        )
        .unwrap();
        let re = parse_redengine(&out).unwrap();
        assert!(re.props.iter().any(|p| p.path == ["Metadata", "GameVersion"] && p.value == json!(2130)));
    }
}
