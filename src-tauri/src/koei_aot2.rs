//! Analyseur et éditeur sur place pour les sauvegardes déchiffrées **Koei Tecmo — Attack on Titan 2**
//! (`Attack on Titan2_AOT2_PK_WIN0000.dat` après retrait de la couche LCG + `sum16`).
//!
//! La sauvegarde suit une structure binaire à offsets fixes :
//! - `0x0000` : étiquette ASCII de format (`004 ...`) ;
//! - `0x0200` : miroir UTF-16LE de l'étiquette ;
//! - `0x0600` : en-tête de slot et pointeur vers le bloc de données (`0x1149B0` / `0x114D60`) ;
//! - `0x1149B0..0x115168` : drapeaux de configuration et compteurs de progression ;
//! - `0x115168+` : emplacements d'enregistrements de taille fixe (`0x60` octets).
//!
//! Toutes les valeurs modifiables sont écrites **sur place** (4 octets LE) afin de ne jamais décaler les pointeurs.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Aot2ValKind {
    U32Le,
    ReadOnly,
}

#[derive(Clone)]
pub struct Aot2Prop {
    pub path: Vec<String>,
    pub kind: &'static str,
    pub value: Value,
    offset: usize,
    val_kind: Aot2ValKind,
}

#[derive(Clone)]
pub struct Aot2Doc {
    pub raw: Vec<u8>,
    pub props: Vec<Aot2Prop>,
}

const MAX_AOT2_SLOTS: usize = 80;
const MAX_AOT2_PROPS: usize = 1500;

pub fn is_aot2(bytes: &[u8]) -> bool {
    bytes.len() >= 0x700
        && bytes.starts_with(b"004 ")
        && bytes.get(0x200..0x208) == Some(b"0\x000\x004\x00 \x00")
}

#[inline]
fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_le_bytes)
}

#[inline]
fn is_sentinel_u32(v: u32) -> bool {
    v == 0 || v == u32::MAX || v == 0x7F7F_FFFF
}

fn push_ro(props: &mut Vec<Aot2Prop>, section: &str, name: &str, kind: &'static str, value: Value) {
    props.push(Aot2Prop {
        path: vec![section.into(), name.into()],
        kind,
        value,
        offset: 0,
        val_kind: Aot2ValKind::ReadOnly,
    });
}

fn scan_u32_region(
    bytes: &[u8],
    section: &str,
    start: usize,
    end: usize,
    props: &mut Vec<Aot2Prop>,
) {
    let limit = bytes.len().min(end);
    if start >= limit {
        return;
    }
    let mut off = start;
    while off + 4 <= limit && props.len() < MAX_AOT2_PROPS {
        if let Some(v) = read_u32_le(bytes, off) {
            if !is_sentinel_u32(v) {
                props.push(Aot2Prop {
                    path: vec![section.into(), format!("Field_0x{off:06X}")],
                    kind: "number",
                    value: Value::from(v),
                    offset: off,
                    val_kind: Aot2ValKind::U32Le,
                });
            }
        }
        off += 4;
    }
}

pub fn parse_aot2(bytes: &[u8]) -> Option<Aot2Doc> {
    if !is_aot2(bytes) {
        return None;
    }

    let mut props = Vec::new();
    let tag_end = bytes[..0x40.min(bytes.len())]
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(0x40.min(bytes.len()));
    let format_tag = String::from_utf8_lossy(&bytes[..tag_end]).into_owned();
    push_ro(&mut props, "Header", "FormatTag", "string", Value::String(format_tag));

    if let (Some(slot_flag), Some(major), Some(data_off)) = (
        read_u32_le(bytes, 0x600),
        read_u32_le(bytes, 0x604),
        read_u32_le(bytes, 0x620),
    ) {
        push_ro(&mut props, "Header", "SlotFlag", "number", Value::from(slot_flag));
        push_ro(&mut props, "Header", "MajorVersion", "number", Value::from(major));
        push_ro(&mut props, "Header", "DataOffset", "number", Value::from(data_off));
    }

    // Blocs principaux de paramètres et compteurs observés dans WIN0000.dat
    scan_u32_region(bytes, "ConfigBlock (0x1149B0)", 0x11_49B0, 0x11_4D60, &mut props);
    scan_u32_region(bytes, "StatsBlock (0x114D60)", 0x11_4D60, 0x11_5168, &mut props);

    // Table d'enregistrements à pas fixe de 0x60 octets à partir de 0x115168
    let mut active_slots = 0usize;
    let mut slot_idx = 0usize;
    let mut slot_off = 0x11_5168usize;
    while slot_off + 0x60 <= bytes.len()
        && active_slots < MAX_AOT2_SLOTS
        && props.len() < MAX_AOT2_PROPS
    {
        let mut slot_fields = Vec::new();
        for rel in (0..0x60).step_by(4) {
            if let Some(v) = read_u32_le(bytes, slot_off + rel) {
                if !is_sentinel_u32(v) {
                    slot_fields.push((rel, v));
                }
            }
        }
        if !slot_fields.is_empty() {
            active_slots += 1;
            for (rel, v) in slot_fields {
                if props.len() >= MAX_AOT2_PROPS {
                    break;
                }
                props.push(Aot2Prop {
                    path: vec![
                        "RecordSlots (0x115168)".into(),
                        format!("Slot_{slot_idx:03}_0x{rel:02X}"),
                    ],
                    kind: "number",
                    value: Value::from(v),
                    offset: slot_off + rel,
                    val_kind: Aot2ValKind::U32Le,
                });
            }
        }
        slot_off += 0x60;
        slot_idx += 1;
    }

    let editable_count = props
        .iter()
        .filter(|p| p.val_kind == Aot2ValKind::U32Le)
        .count();
    push_ro(&mut props, "Stats", "EditableFields", "number", Value::from(editable_count as u64));
    push_ro(&mut props, "Stats", "ActiveRecordSlots", "number", Value::from(active_slots as u64));
    push_ro(&mut props, "Stats", "PayloadBytes", "number", Value::from(bytes.len() as u64));

    Some(Aot2Doc {
        raw: bytes.to_vec(),
        props,
    })
}

pub fn aot2_to_fields(doc: &Aot2Doc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field {
            path: p.path.clone(),
            kind: p.kind.into(),
            value: p.value.clone(),
        })
        .collect()
}

pub fn apply_changes(doc: &mut Aot2Doc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut raw = doc.raw.clone();
    for ch in changes {
        let Some(prop) = doc.props.iter().find(|p| p.path == ch.path) else {
            return msg(format!("Champ AOT2 introuvable : {}", ch.path.join(".")));
        };
        match prop.val_kind {
            Aot2ValKind::ReadOnly => {
                return msg(format!(
                    "Le champ « {} » est en lecture seule pour préserver la structure AOT2.",
                    ch.path.join(".")
                ));
            }
            Aot2ValKind::U32Le => {
                let n = if let Some(u) = ch.value.as_u64() {
                    u
                } else if let Some(f) = ch.value.as_f64() {
                    if f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f <= u32::MAX as f64 {
                        f as u64
                    } else {
                        return msg("Entier u32 positif attendu.");
                    }
                } else {
                    return msg("Entier u32 positif attendu.");
                };
                let v = u32::try_from(n).map_err(|_| AppError::Msg("Valeur u32 hors limites.".into()))?;
                raw[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    let updated = parse_aot2(&raw)
        .ok_or_else(|| AppError::Msg("Sauvegarde AOT2 réécrite invalide : écriture annulée.".into()))?;
    *doc = updated;
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn aot2_lecture_et_edition_en_place() {
        let mut buf = vec![0u8; 0x11_5200];
        let tag = b"004 17 035 011 000 000 000";
        buf[..tag.len()].copy_from_slice(tag);
        for (i, &b) in tag.iter().enumerate() {
            buf[0x200 + i * 2] = b;
        }
        buf[0x600..0x604].copy_from_slice(&1u32.to_le_bytes());
        buf[0x604..0x608].copy_from_slice(&4u32.to_le_bytes());
        buf[0x620..0x624].copy_from_slice(&1132336u32.to_le_bytes());
        buf[0x11_4D60..0x11_4D64].copy_from_slice(&1443328u32.to_le_bytes());
        buf[0x11_5168..0x11_516C].copy_from_slice(&32u32.to_le_bytes());

        assert!(is_aot2(&buf));
        let mut doc = parse_aot2(&buf).unwrap();
        let fields = aot2_to_fields(&doc);
        assert!(fields.iter().any(|f| f.path == ["StatsBlock (0x114D60)", "Field_0x114D60"] && f.value == json!(1443328)));
        assert!(fields.iter().any(|f| f.path == ["RecordSlots (0x115168)", "Slot_000_0x00"] && f.value == json!(32)));

        let out = apply_changes(
            &mut doc,
            &[FieldChange {
                path: vec!["StatsBlock (0x114D60)".into(), "Field_0x114D60".into()],
                value: json!(9_999_999u64),
            }],
        )
        .unwrap();
        assert_eq!(out.len(), buf.len());
        let re = parse_aot2(&out).unwrap();
        assert!(re.props.iter().any(|p| p.path == ["StatsBlock (0x114D60)", "Field_0x114D60"] && p.value == json!(9_999_999)));
    }
}
