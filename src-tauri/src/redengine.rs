//! Analyseur et éditeur sur place pour les sauvegardes **REDengine (CD Projekt RED)** :
//! - **The Witcher 3: Wild Hunt** (`.sav` PC `SNFHFZLC` / Switch `NXZS` zlib + blocs LZ4)
//! - **Cyberpunk 2077** (`sav.dat`, en-tête `CSAV` + répertoire `CZLF` + blocs LZ4)
//!
//! Décompresse les blocs LZ4 en pur Rust pour extraire métadonnées, nœuds/variables et infos de sauvegarde,
//! et applique de manière sûre les modifications scalaires sur place.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RedValKind {
    U32Le,
    InnerBool,
    InnerU8,
    InnerI8,
    InnerU16,
    InnerI16,
    InnerU32,
    InnerI32,
    InnerU64,
    InnerI64,
    InnerF32,
    InnerF64,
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
struct W3ChunkSpan {
    uncomp_sz: usize,
    dec_start: usize,
    dec_end: usize,
}

#[derive(Clone)]
struct W3Inner {
    is_nxzs: bool,
    snfh_raw: Vec<u8>,
    header_off: usize,
    chunks: Vec<W3ChunkSpan>,
    decompressed: Vec<u8>,
}

#[derive(Clone)]
pub struct RedEngineDoc {
    pub raw: Vec<u8>,
    pub props: Vec<RedProp>,
    w3: Option<W3Inner>,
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

fn lz4_block_compress_literals(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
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

fn read_i16(b: &[u8], o: usize) -> Option<i16> {
    b.get(o..o + 2).and_then(|s| s.try_into().ok()).map(i16::from_le_bytes)
}

fn read_i32(b: &[u8], o: usize) -> Option<i32> {
    b.get(o..o + 4).and_then(|s| s.try_into().ok()).map(i32::from_le_bytes)
}

fn f32_json(v: f32) -> Value {
    if !v.is_finite() {
        return json!(0.0);
    }
    let d: f64 = format!("{v}").parse().unwrap_or(v as f64);
    serde_json::Number::from_f64(d).map_or_else(|| json!(0.0), Value::Number)
}

/// Lit la table de noms (`MANU` ... `ENOD`) et les variables scalaires (`VL` / `PORP`) d'un flux Witcher 3.
/// Les offsets dans le pied de page incluent `header_off` au début du tampon décompressé.
fn parse_witcher3_variables(dec: &[u8], props: &mut Vec<RedProp>) -> bool {
    let len = dec.len();
    if len < 16 || dec.get(len - 2..len) != Some(b"SE") {
        return false;
    }
    let Some(var_tbl_off) = read_u32(dec, len - 6).map(|x| x as usize) else { return false };
    if var_tbl_off < 16 || var_tbl_off + 4 > len - 6 {
        return false;
    }
    let str_footer_off = var_tbl_off - 10;
    let (Some(nm_off), Some(_rb_off)) = (read_u32(dec, str_footer_off).map(|x| x as usize), read_u32(dec, str_footer_off + 4).map(|x| x as usize)) else {
        return false;
    };
    if nm_off + 6 > str_footer_off || dec.get(nm_off..nm_off + 2) != Some(b"NM") {
        return false;
    }

    let search_start = str_footer_off.saturating_sub(512 * 1024);
    let Some(manu_rel) = dec[search_start..str_footer_off].windows(4).rposition(|w| w == b"MANU") else {
        return false;
    };
    let manu_off = search_start + manu_rel;
    let Some(str_count) = read_u32(dec, manu_off + 4).map(|x| x as usize) else { return false };
    if str_count > 100_000 {
        return false;
    }
    let mut cur = manu_off + 12;
    let mut names = Vec::with_capacity(str_count);
    for _ in 0..str_count {
        let Some(&slen) = dec.get(cur) else { return false };
        cur += 1;
        let slen = slen as usize;
        let Some(s) = dec.get(cur..cur + slen) else { return false };
        names.push(String::from_utf8_lossy(s).trim_end_matches('\0').to_string());
        cur += slen;
    }

    let Some(entry_count) = read_u32(dec, var_tbl_off).map(|x| x as usize) else { return false };
    if entry_count > 200_000 || var_tbl_off + 4 + entry_count * 8 > len - 6 {
        return false;
    }

    let mut entries: Vec<(usize, usize)> = Vec::with_capacity(entry_count);
    for i in 0..entry_count {
        let base = var_tbl_off + 4 + i * 8;
        let off = read_u32(dec, base).unwrap_or(0) as usize;
        let sz = read_u32(dec, base + 4).unwrap_or(0) as usize;
        if off > 0 && off < str_footer_off {
            entries.push((off, sz));
        }
    }
    entries.sort_by_key(|e| e.0);

    let name_at = |idx: i16| -> Option<&str> {
        if idx <= 0 { None } else { names.get((idx - 1) as usize).map(String::as_str) }
    };

    let mut exposed = 0usize;
    for (idx, &(off, _sz)) in entries.iter().enumerate() {
        if exposed >= 25_000 || off + 8 > dec.len() {
            break;
        }
        let next_off = entries.get(idx + 1).map_or(str_footer_off, |n| n.0);
        if dec.get(off..off + 2) == Some(b"VL") {
            let (Some(ni), Some(ti)) = (read_i16(dec, off + 2), read_i16(dec, off + 4)) else { continue };
            let (Some(vname), Some(vtype)) = (name_at(ni), name_at(ti)) else { continue };
            let voff = off + 6;
            push_w3_scalar(dec, props, vname, vtype, voff, next_off.saturating_sub(voff), &mut exposed);
        } else if dec.get(off..off + 4) == Some(b"PORP") && off + 12 <= dec.len() {
            let (Some(ni), Some(ti)) = (read_i16(dec, off + 4), read_i16(dec, off + 6)) else { continue };
            let (Some(vname), Some(vtype)) = (name_at(ni), name_at(ti)) else { continue };
            let val_sz = read_u32(dec, off + 8).unwrap_or(0) as usize;
            let voff = off + 12;
            push_w3_scalar(dec, props, vname, vtype, voff, val_sz, &mut exposed);
        }
    }
    true
}

fn push_w3_scalar(dec: &[u8], props: &mut Vec<RedProp>, name: &str, ty: &str, off: usize, avail: usize, exposed: &mut usize) {
    let mut add = |kind: &'static str, value: Value, vk: RedValKind| {
        props.push(RedProp {
            path: vec!["Variables".into(), name.to_string()],
            kind,
            value,
            offset: off,
            val_kind: vk,
        });
        *exposed += 1;
    };
    match ty {
        "Bool" if avail >= 1 && off < dec.len() => add("boolean", Value::Bool(dec[off] != 0), RedValKind::InnerBool),
        "Uint8" if avail >= 1 && off < dec.len() => add("number", json!(dec[off]), RedValKind::InnerU8),
        "Int8" if avail >= 1 && off < dec.len() => add("number", json!(dec[off] as i8), RedValKind::InnerI8),
        "Uint16" if avail >= 2 && off + 2 <= dec.len() => {
            if let Some(v) = read_u16(dec, off) { add("number", json!(v), RedValKind::InnerU16); }
        }
        "Int16" if avail >= 2 && off + 2 <= dec.len() => {
            if let Some(v) = read_i16(dec, off) { add("number", json!(v), RedValKind::InnerI16); }
        }
        "Uint32" if avail >= 4 && off + 4 <= dec.len() => {
            if let Some(v) = read_u32(dec, off) { add("number", json!(v), RedValKind::InnerU32); }
        }
        "Int32" if avail >= 4 && off + 4 <= dec.len() => {
            if let Some(v) = read_i32(dec, off) { add("number", json!(v), RedValKind::InnerI32); }
        }
        "Uint64" if avail >= 8 && off + 8 <= dec.len() => {
            if let Some(s) = dec.get(off..off + 8) {
                add("number", json!(u64::from_le_bytes(s.try_into().unwrap())), RedValKind::InnerU64);
            }
        }
        "Int64" if avail >= 8 && off + 8 <= dec.len() => {
            if let Some(s) = dec.get(off..off + 8) {
                add("number", json!(i64::from_le_bytes(s.try_into().unwrap())), RedValKind::InnerI64);
            }
        }
        "Float" if avail >= 4 && off + 4 <= dec.len() => {
            if let Some(s) = dec.get(off..off + 4) {
                add("number", f32_json(f32::from_le_bytes(s.try_into().unwrap())), RedValKind::InnerF32);
            }
        }
        "Double" if avail >= 8 && off + 8 <= dec.len() => {
            if let Some(s) = dec.get(off..off + 8) {
                let f = f64::from_le_bytes(s.try_into().unwrap());
                if let Some(num) = f.is_finite().then(|| serde_json::Number::from_f64(f)).flatten() {
                    add("number", Value::Number(num), RedValKind::InnerF64);
                }
            }
        }
        "StringAnsi" if avail >= 1 && off < dec.len() => {
            let slen = dec[off] as usize;
            if slen > 0 && off + 1 + slen <= dec.len() {
                let txt = String::from_utf8_lossy(&dec[off + 1..off + 1 + slen]).trim_end_matches('\0').to_string();
                add("string", Value::String(txt), RedValKind::ReadOnly);
            }
        }
        _ => {}
    }
}

fn parse_witcher3_inner(raw: &[u8], is_nxzs: bool, props: &mut Vec<RedProp>) -> Option<W3Inner> {
    let chunks_count = read_u32(raw, 8)? as usize;
    let header_off = read_u32(raw, 12)? as usize;
    push_ro(props, "Metadata", "ChunksCount", "number", Value::from(chunks_count as u64));
    push_ro(props, "Metadata", "HeaderOffset", "number", Value::from(header_off as u64));

    if chunks_count == 0 || chunks_count > 4096 || 16 + chunks_count * 12 > raw.len() {
        return None;
    }

    // Dans Witcher 3, les blocs compressés commencent à `header_off` (ex. 0x0C0C = 3084 pour 255 emplacements).
    let effective_hdr = if header_off >= 16 + chunks_count * 12 && header_off < raw.len() {
        header_off
    } else {
        16 + chunks_count * 12
    };

    let mut cur = effective_hdr;
    let mut decompressed = vec![0u8; effective_hdr];
    let mut spans = Vec::with_capacity(chunks_count);
    for i in 0..chunks_count {
        let base = 16 + i * 12;
        let comp_sz = read_u32(raw, base)? as usize;
        let uncomp_sz = read_u32(raw, base + 4)? as usize;
        let _end_off = read_u32(raw, base + 8)? as usize;
        if comp_sz == 0 || uncomp_sz == 0 || uncomp_sz > 16 * 1024 * 1024 || cur + comp_sz > raw.len() {
            break;
        }
        let Some(chunk) = lz4_block_decompress(&raw[cur..cur + comp_sz], uncomp_sz) else {
            break;
        };
        let dec_start = decompressed.len();
        if decompressed.len() + chunk.len() <= 64 * 1024 * 1024 {
            decompressed.extend_from_slice(&chunk);
        }
        let dec_end = decompressed.len();
        spans.push(W3ChunkSpan { uncomp_sz, dec_start, dec_end });
        cur += comp_sz;
    }

    if decompressed.len() > effective_hdr {
        let payload = &decompressed[effective_hdr..];
        push_ro(props, "Payload", "DecompressedBytes", "number", Value::from(payload.len() as u64));
        if payload.len() >= 4 {
            let sig: String = payload[..4]
                .iter()
                .map(|&c| if c.is_ascii_alphanumeric() { c as char } else { '.' })
                .collect();
            push_ro(props, "Payload", "InnerSignature", "string", Value::String(sig));
        }
        if !parse_witcher3_variables(&decompressed, props) {
            extract_witcher_payload_summary(payload, props);
        }
    }

    Some(W3Inner {
        is_nxzs,
        snfh_raw: raw.to_vec(),
        header_off: effective_hdr,
        chunks: spans,
        decompressed,
    })
}

fn parse_witcher3(bytes: &[u8]) -> Option<RedEngineDoc> {
    let mut props = Vec::new();
    if bytes.starts_with(b"NXZS") {
        let uncomp = read_u32(bytes, 4)? as usize;
        let comp = read_u32(bytes, 8)? as usize;
        push_ro(&mut props, "Metadata", "Format", "string", Value::String("The Witcher 3 (NXZS Switch)".into()));
        push_ro(&mut props, "Metadata", "UncompressedSize", "number", Value::from(uncomp as u64));
        push_ro(&mut props, "Metadata", "CompressedSize", "number", Value::from(comp as u64));
        let mut w3 = None;
        if 12 + comp <= bytes.len() && uncomp <= 64 * 1024 * 1024 {
            let dec = ZlibDecoder::new(&bytes[12..12 + comp]);
            let mut inner = Vec::new();
            if dec.take(64 * 1024 * 1024).read_to_end(&mut inner).is_ok() && inner.starts_with(b"SNFHFZLC") {
                w3 = parse_witcher3_inner(&inner, true, &mut props);
            }
        }
        return Some(RedEngineDoc { raw: bytes.to_vec(), props, w3 });
    }

    push_ro(&mut props, "Metadata", "Format", "string", Value::String("The Witcher 3 (SNFHFZLC)".into()));
    let w3 = parse_witcher3_inner(bytes, false, &mut props);
    Some(RedEngineDoc { raw: bytes.to_vec(), props, w3 })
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

    Some(RedEngineDoc { raw: bytes.to_vec(), props, w3: None })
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
    let mut w3_edited = doc.w3.clone();
    let mut modified_w3 = false;

    for ch in changes {
        let Some(prop) = doc.props.iter().find(|p| p.path == ch.path) else {
            return msg(&format!("Champ REDengine introuvable : {}", ch.path.join(".")));
        };
        let label = ch.path.join(".");
        match prop.val_kind {
            RedValKind::ReadOnly => {
                return msg(&format!(
                    "Le champ « {label} » est en lecture seule pour préserver l'intégrité des blocs LZ4.",
                ));
            }
            RedValKind::U32Le => {
                let n = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier positif attendu.".into()))?;
                let v = u32::try_from(n).map_err(|_| AppError::Msg("Valeur u32 hors limites.".into()))?;
                raw[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            kind => {
                let Some(ref mut w3) = w3_edited else {
                    return msg("Flux Witcher 3 absent.");
                };
                let off = prop.offset;
                let buf = &mut w3.decompressed;
                match kind {
                    RedValKind::InnerBool => {
                        let b = ch.value.as_bool().ok_or_else(|| AppError::Msg(format!("« {label} » attend un booléen.")))?;
                        buf[off] = if b { 1 } else { 0 };
                    }
                    RedValKind::InnerU8 => {
                        let v = ch.value.as_u64().and_then(|u| u8::try_from(u).ok()).ok_or_else(|| AppError::Msg("Entier 0..255 attendu.".into()))?;
                        buf[off] = v;
                    }
                    RedValKind::InnerI8 => {
                        let v = ch.value.as_i64().and_then(|i| i8::try_from(i).ok()).ok_or_else(|| AppError::Msg("Entier i8 attendu.".into()))?;
                        buf[off] = v as u8;
                    }
                    RedValKind::InnerU16 => {
                        let v = ch.value.as_u64().and_then(|u| u16::try_from(u).ok()).ok_or_else(|| AppError::Msg("Entier u16 attendu.".into()))?;
                        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
                    }
                    RedValKind::InnerI16 => {
                        let v = ch.value.as_i64().and_then(|i| i16::try_from(i).ok()).ok_or_else(|| AppError::Msg("Entier i16 attendu.".into()))?;
                        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
                    }
                    RedValKind::InnerU32 => {
                        let v = ch.value.as_u64().and_then(|u| u32::try_from(u).ok()).ok_or_else(|| AppError::Msg("Entier u32 attendu.".into()))?;
                        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
                    }
                    RedValKind::InnerI32 => {
                        let v = ch.value.as_i64().and_then(|i| i32::try_from(i).ok()).ok_or_else(|| AppError::Msg("Entier i32 attendu.".into()))?;
                        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
                    }
                    RedValKind::InnerU64 => {
                        let v = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier u64 attendu.".into()))?;
                        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
                    }
                    RedValKind::InnerI64 => {
                        let v = ch.value.as_i64().ok_or_else(|| AppError::Msg("Entier i64 attendu.".into()))?;
                        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
                    }
                    RedValKind::InnerF32 => {
                        let f = ch.value.as_f64().ok_or_else(|| AppError::Msg("Nombre décimal attendu.".into()))?;
                        buf[off..off + 4].copy_from_slice(&(f as f32).to_le_bytes());
                    }
                    RedValKind::InnerF64 => {
                        let f = ch.value.as_f64().ok_or_else(|| AppError::Msg("Nombre décimal attendu.".into()))?;
                        buf[off..off + 8].copy_from_slice(&f.to_le_bytes());
                    }
                    RedValKind::U32Le | RedValKind::ReadOnly => unreachable!(),
                }
                modified_w3 = true;
            }
        }
    }

    if modified_w3 {
        if let Some(w3) = w3_edited {
            let mut snfh = Vec::with_capacity(w3.snfh_raw.len() + 4096);
            snfh.extend_from_slice(&w3.snfh_raw[..w3.header_off]);
            for (i, sp) in w3.chunks.iter().enumerate() {
                let comp = lz4_block_compress_literals(&w3.decompressed[sp.dec_start..sp.dec_end]);
                let comp_sz = comp.len() as u32;
                let uncomp_sz = sp.uncomp_sz as u32;
                snfh.extend_from_slice(&comp);
                let end_off = snfh.len() as u32;
                let tbl_base = 16 + i * 12;
                snfh[tbl_base..tbl_base + 4].copy_from_slice(&comp_sz.to_le_bytes());
                snfh[tbl_base + 4..tbl_base + 8].copy_from_slice(&uncomp_sz.to_le_bytes());
                snfh[tbl_base + 8..tbl_base + 12].copy_from_slice(&end_off.to_le_bytes());
            }
            raw = if w3.is_nxzs {
                let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
                enc.write_all(&snfh)?;
                let comp = enc.finish()?;
                let mut nx = Vec::with_capacity(12 + comp.len());
                nx.extend_from_slice(b"NXZS");
                nx.extend_from_slice(&(snfh.len() as u32).to_le_bytes());
                nx.extend_from_slice(&(comp.len() as u32).to_le_bytes());
                nx.extend_from_slice(&comp);
                nx
            } else {
                snfh
            };
        }
    }

    let Some(reparsed) = parse_redengine(&raw) else {
        return msg("Sauvegarde REDengine invalide après édition.");
    };
    *doc = reparsed;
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

    #[test]
    fn witcher3_header_offset_et_edition_variables() {
        let hdr_off = 64usize; // > 16 + 1*12 = 28 (comme le vrai 0x0C0C)
        let mut full = vec![0u8; hdr_off];
        full.extend_from_slice(b"SAV3");
        let vl_off = full.len() as u32;
        full.extend_from_slice(b"VL");
        full.extend_from_slice(&1i16.to_le_bytes()); // name idx 1 = "money"
        full.extend_from_slice(&2i16.to_le_bytes()); // type idx 2 = "Int32"
        full.extend_from_slice(&2500i32.to_le_bytes());

        let nm_off = full.len() as u32;
        full.extend_from_slice(b"NM");
        full.extend_from_slice(&0u32.to_le_bytes());
        full.extend_from_slice(b"MANU");
        full.extend_from_slice(&2u32.to_le_bytes()); // 2 strings
        full.extend_from_slice(&0u32.to_le_bytes());
        full.push(5);
        full.extend_from_slice(b"money");
        full.push(5);
        full.extend_from_slice(b"Int32");
        full.extend_from_slice(&0u32.to_le_bytes());
        full.extend_from_slice(b"ENOD");

        let _str_footer = full.len() as u32;
        full.extend_from_slice(&nm_off.to_le_bytes());
        full.extend_from_slice(&nm_off.to_le_bytes());
        full.extend_from_slice(&0u16.to_le_bytes());

        let var_tbl_off = full.len() as u32;
        full.extend_from_slice(&1u32.to_le_bytes());
        full.extend_from_slice(&vl_off.to_le_bytes());
        full.extend_from_slice(&10u32.to_le_bytes());
        full.extend_from_slice(&var_tbl_off.to_le_bytes());
        full.extend_from_slice(b"SE");

        let payload = &full[hdr_off..];
        let comp = lz4_literals_block(payload);
        let mut file = vec![0u8; hdr_off];
        file[0..8].copy_from_slice(b"SNFHFZLC");
        file[8..12].copy_from_slice(&1u32.to_le_bytes());
        file[12..16].copy_from_slice(&(hdr_off as u32).to_le_bytes());
        file[16..20].copy_from_slice(&(comp.len() as u32).to_le_bytes());
        file[20..24].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        file[24..28].copy_from_slice(&((hdr_off + comp.len()) as u32).to_le_bytes());
        file.extend_from_slice(&comp);

        let mut doc = parse_redengine(&file).expect("parse W3");
        assert!(doc.props.iter().any(|p| p.path == ["Variables", "money"] && p.value == json!(2500)));

        let edited = apply_changes(
            &mut doc,
            &[FieldChange { path: vec!["Variables".into(), "money".into()], value: json!(99_999) }],
        )
        .unwrap();
        let doc2 = parse_redengine(&edited).expect("reparse edited W3");
        assert!(doc2.props.iter().any(|p| p.path == ["Variables", "money"] && p.value == json!(99_999)));
    }
}
