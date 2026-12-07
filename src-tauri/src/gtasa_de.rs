//! Analyseur et éditeur sur place pour **Grand Theft Auto: San Andreas – The Definitive Edition** (`GTASAsf*.sav`).
//!
//! Format vérifié :
//! - En-tête `00 FF 00 FF` + version (`0x21`) + horodatage .NET ticks + nom de sauvegarde (`RIOT_4`, etc.)
//! - Blocs nommés préfixés par leur longueur `u32` : `SIMPLE_VARIABLES`, `METADATA` (flux zlib multi-blocs),
//!   `PLAYERINFO` (argent, argent affiché, santé max, sprint infini), `STATS` (flottants & entiers `CStats`), etc.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use flate2::read::ZlibDecoder;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;

#[derive(Clone, Copy, PartialEq, Eq)]
enum GtaKind {
    I32,
    U8,
    Bool8,
    F32,
    ReadOnly,
}

#[derive(Clone)]
struct GtaProp {
    path: Vec<String>,
    kind: &'static str,
    value: Value,
    offset: usize,
    val_kind: GtaKind,
}

#[derive(Clone)]
pub struct GtaSaDeDoc {
    raw: Vec<u8>,
    props: Vec<GtaProp>,
}

pub fn is_gtasa_de(bytes: &[u8]) -> bool {
    bytes.len() >= 128
        && bytes[0..4] == [0x00, 0xFF, 0x00, 0xFF]
        && bytes.windows(17).take(128).any(|w| w == b"SIMPLE_VARIABLES\0")
}

fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes)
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

fn find_tag(bytes: &[u8], tag_with_nul: &[u8]) -> Option<usize> {
    let len_bytes = (tag_with_nul.len() as u32).to_le_bytes();
    let mut pat = Vec::with_capacity(4 + tag_with_nul.len());
    pat.extend_from_slice(&len_bytes);
    pat.extend_from_slice(tag_with_nul);
    bytes.windows(pat.len()).position(|w| w == pat.as_slice()).map(|p| p + pat.len())
}

fn push_ro(props: &mut Vec<GtaProp>, sec: &str, name: &str, kind: &'static str, value: Value) {
    props.push(GtaProp {
        path: vec![sec.into(), name.into()],
        kind,
        value,
        offset: 0,
        val_kind: GtaKind::ReadOnly,
    });
}

/// Décompresse le bloc `METADATA` (flux `78 DA` chaînés) pour lire l'en-tête `Globalvariables V2`.
fn read_metadata_summary(bytes: &[u8], props: &mut Vec<GtaProp>) {
    let Some(meta_off) = find_tag(bytes, b"METADATA\0") else { return };
    let search_end = bytes.len().min(meta_off + 4096);
    if let Some(rel) = bytes[meta_off..search_end].windows(2).position(|w| w == [0x78, 0xDA] || w == [0x78, 0x9C]) {
        let zoff = meta_off + rel;
        let mut dec = ZlibDecoder::new(&bytes[zoff..]);
        let mut out = Vec::new();
        if dec.by_ref().take(131_072).read_to_end(&mut out).is_ok() && out.len() > 8 {
            if let Some(total_vars) = read_u32(&out, 0) {
                push_ro(props, "Metadata", "GlobalVariablesPayloadBytes", "number", json!(total_vars));
            }
            let text = String::from_utf8_lossy(&out[4..out.len().min(512)]);
            if let Some(first_line) = text.lines().next() {
                push_ro(props, "Metadata", "GlobalVariablesHeader", "string", Value::String(first_line.trim().into()));
            }
        }
    }
}

pub fn parse_gtasa_de(bytes: &[u8]) -> Option<GtaSaDeDoc> {
    if !is_gtasa_de(bytes) {
        return None;
    }
    let mut props = Vec::new();
    push_ro(&mut props, "Metadata", "Format", "string", Value::String("GTA: San Andreas Definitive Edition".into()));
    if let Some(ver) = read_u32(bytes, 4) {
        push_ro(&mut props, "Metadata", "SaveVersion", "number", json!(ver));
    }
    if let Some(nlen) = read_u32(bytes, 0x24).map(|x| x as usize) {
        if (2..=64).contains(&nlen) && 0x28 + nlen <= bytes.len() {
            let name = String::from_utf8_lossy(&bytes[0x28..0x28 + nlen - 1]).into_owned();
            push_ro(&mut props, "Metadata", "SaveTitle", "string", Value::String(name));
        }
    }

    read_metadata_summary(bytes, &mut props);

    // Bloc PLAYERINFO : [u32 size=40][Money i32][...][DisplayedMoney i32]...
    if let Some(pi_hdr) = find_tag(bytes, b"PLAYERINFO\0") {
        if let Some(sz) = read_u32(bytes, pi_hdr).map(|x| x as usize) {
            let pi = pi_hdr + 4;
            if sz >= 36 && pi + sz <= bytes.len() {
                if let Some(cash) = read_i32(bytes, pi) {
                    props.push(GtaProp {
                        path: vec!["PlayerInfo".into(), "Money".into()],
                        kind: "number",
                        value: json!(cash),
                        offset: pi,
                        val_kind: GtaKind::I32,
                    });
                }
                if let Some(disp) = read_i32(bytes, pi + 12) {
                    props.push(GtaProp {
                        path: vec!["PlayerInfo".into(), "DisplayedMoney".into()],
                        kind: "number",
                        value: json!(disp),
                        offset: pi + 12,
                        val_kind: GtaKind::I32,
                    });
                }
                if let Some(hlth) = bytes.get(pi + 30).copied() {
                    props.push(GtaProp {
                        path: vec!["PlayerInfo".into(), "MaxHealthByte".into()],
                        kind: "number",
                        value: json!(hlth),
                        offset: pi + 30,
                        val_kind: GtaKind::U8,
                    });
                }
                if let Some(arm) = bytes.get(pi + 31).copied() {
                    props.push(GtaProp {
                        path: vec!["PlayerInfo".into(), "MaxArmourByte".into()],
                        kind: "number",
                        value: json!(arm),
                        offset: pi + 31,
                        val_kind: GtaKind::U8,
                    });
                }
                if let Some(sprint) = bytes.get(pi + 32).copied() {
                    props.push(GtaProp {
                        path: vec!["PlayerInfo".into(), "InfiniteSprint".into()],
                        kind: "boolean",
                        value: Value::Bool(sprint != 0),
                        offset: pi + 32,
                        val_kind: GtaKind::Bool8,
                    });
                }
                if let Some(fast) = bytes.get(pi + 33).copied() {
                    props.push(GtaProp {
                        path: vec!["PlayerInfo".into(), "FastReload".into()],
                        kind: "boolean",
                        value: Value::Bool(fast != 0),
                        offset: pi + 33,
                        val_kind: GtaKind::Bool8,
                    });
                }
                if let Some(fire) = bytes.get(pi + 34).copied() {
                    props.push(GtaProp {
                        path: vec!["PlayerInfo".into(), "FireProof".into()],
                        kind: "boolean",
                        value: Value::Bool(fire != 0),
                        offset: pi + 34,
                        val_kind: GtaKind::Bool8,
                    });
                }
            }
        }
    }

    // Bloc STATS (CStats float[0..82] : santé, endurance, graisse, muscle, sex-appeal, respect, armes...)
    if let Some(st_off) = find_tag(bytes, b"STATS\0") {
        let known_float_stats: &[(usize, &str)] = &[
            (0, "ProgressMade"),
            (1, "TotalProgress"),
            (21, "Fat"),
            (22, "Stamina"),
            (23, "Muscle"),
            (24, "MaxHealth"),
            (25, "SexAppeal"),
            (64, "Respect"),
            (68, "Luck"),
            (69, "WeaponSkill_Pistol"),
            (70, "WeaponSkill_SilencedPistol"),
            (71, "WeaponSkill_DesertEagle"),
            (72, "WeaponSkill_Shotgun"),
            (73, "WeaponSkill_Sawnoff"),
            (74, "WeaponSkill_Spas12"),
            (75, "WeaponSkill_MicroUzi"),
            (76, "WeaponSkill_MP5"),
            (77, "WeaponSkill_AK47"),
            (78, "WeaponSkill_M4"),
            (79, "WeaponSkill_Sniper"),
        ];
        for &(idx, name) in known_float_stats {
            let off = st_off + idx * 4;
            if let Some(raw) = bytes.get(off..off + 4) {
                let f = f32::from_le_bytes(raw.try_into().ok()?);
                if f.is_finite() && f.abs() < 1e9 {
                    props.push(GtaProp {
                        path: vec!["Stats".into(), name.into()],
                        kind: "number",
                        value: f32_json(f),
                        offset: off,
                        val_kind: GtaKind::F32,
                    });
                }
            }
        }
    }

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

    Some(GtaSaDeDoc { raw: bytes.to_vec(), props })
}

pub fn gtasa_de_to_fields(doc: &GtaSaDeDoc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field { path: p.path.clone(), kind: p.kind.into(), value: p.value.clone() })
        .collect()
}

pub fn apply_changes(doc: &mut GtaSaDeDoc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let idx: HashMap<&Vec<String>, usize> = doc.props.iter().enumerate().map(|(i, p)| (&p.path, i)).collect();
    let mut out = doc.raw.clone();

    for ch in changes {
        let label = ch.path.join(" › ");
        let Some(&i) = idx.get(&ch.path) else {
            return msg(format!("Propriété GTA SA « {label} » introuvable."));
        };
        let prop = &doc.props[i];
        match prop.val_kind {
            GtaKind::ReadOnly => return msg(format!("Le champ « {label} » est en lecture seule.")),
            GtaKind::I32 => {
                let n = ch
                    .value
                    .as_i64()
                    .or_else(|| ch.value.as_u64().and_then(|u| i64::try_from(u).ok()))
                    .ok_or_else(|| AppError::Msg(format!("« {label} » attend un entier.")))?;
                let v = i32::try_from(n).map_err(|_| AppError::Msg(format!("« {label} » hors limites i32.")))?;
                out[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            GtaKind::U8 => {
                let n = ch
                    .value
                    .as_u64()
                    .ok_or_else(|| AppError::Msg(format!("« {label} » attend un entier (0..255).")))?;
                let v = u8::try_from(n).map_err(|_| AppError::Msg(format!("« {label} » hors limites (0..255).")))?;
                out[prop.offset] = v;
            }
            GtaKind::Bool8 => {
                let b = ch.value.as_bool().ok_or_else(|| AppError::Msg(format!("« {label} » attend un booléen.")))?;
                out[prop.offset] = if b { 1 } else { 0 };
            }
            GtaKind::F32 => {
                let f = ch.value.as_f64().ok_or_else(|| AppError::Msg(format!("« {label} » attend un nombre.")))?;
                out[prop.offset..prop.offset + 4].copy_from_slice(&(f as f32).to_le_bytes());
            }
        }
    }

    if let Some(updated) = parse_gtasa_de(&out) {
        *doc = updated;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtasa_de_synthetique_lecture_et_edition() {
        let mut buf = vec![0u8; 4096];
        buf[0..4].copy_from_slice(&[0x00, 0xFF, 0x00, 0xFF]);
        buf[4..8].copy_from_slice(&33u32.to_le_bytes());
        buf[0x24..0x28].copy_from_slice(&7u32.to_le_bytes());
        buf[0x28..0x2F].copy_from_slice(b"RIOT_4\0");
        buf[0x37..0x3B].copy_from_slice(&17u32.to_le_bytes());
        buf[0x3B..0x4C].copy_from_slice(b"SIMPLE_VARIABLES\0");

        let pi = 0x100usize;
        buf[pi..pi + 4].copy_from_slice(&11u32.to_le_bytes());
        buf[pi + 4..pi + 15].copy_from_slice(b"PLAYERINFO\0");
        buf[pi + 15..pi + 19].copy_from_slice(&40u32.to_le_bytes());
        buf[pi + 19..pi + 23].copy_from_slice(&500_000i32.to_le_bytes());
        buf[pi + 31..pi + 35].copy_from_slice(&500_000i32.to_le_bytes());
        buf[pi + 49] = 150;

        let st = 0x200usize;
        buf[st..st + 4].copy_from_slice(&6u32.to_le_bytes());
        buf[st + 4..st + 10].copy_from_slice(b"STATS\0");
        buf[st + 10 + 23 * 4..st + 10 + 24 * 4].copy_from_slice(&1000.0f32.to_le_bytes());

        let mut doc = parse_gtasa_de(&buf).expect("parse gtasa_de");
        let fields = gtasa_de_to_fields(&doc);
        assert_eq!(fields.iter().find(|f| f.path == vec!["PlayerInfo", "Money"]).unwrap().value, json!(500_000));
        assert_eq!(fields.iter().find(|f| f.path == vec!["Stats", "Muscle"]).unwrap().value, json!(1000.0));

        let out = apply_changes(
            &mut doc,
            &[
                FieldChange { path: vec!["PlayerInfo".into(), "Money".into()], value: json!(9_999_999) },
                FieldChange { path: vec!["PlayerInfo".into(), "InfiniteSprint".into()], value: json!(true) },
            ],
        )
        .unwrap();
        let doc2 = parse_gtasa_de(&out).unwrap();
        let f2 = gtasa_de_to_fields(&doc2);
        assert_eq!(f2.iter().find(|f| f.path == vec!["PlayerInfo", "Money"]).unwrap().value, json!(9_999_999));
        assert_eq!(f2.iter().find(|f| f.path == vec!["PlayerInfo", "InfiniteSprint"]).unwrap().value, json!(true));
    }

    #[test]
    fn parse_real_gtasa_de_if_exists() {
        let fp = std::path::Path::new(r"C:\Users\33665\Downloads\a lot of save of diffrent games\GTASAsf1.sav");
        if !fp.is_file() {
            return;
        }
        let raw = std::fs::read(fp).unwrap();
        let doc = parse_gtasa_de(&raw).expect("parse real GTASAsf1.sav");
        let fields = gtasa_de_to_fields(&doc);
        assert_eq!(fields.iter().find(|f| f.path == vec!["PlayerInfo", "Money"]).unwrap().value, json!(999_999_999));
    }
}
