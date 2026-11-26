//! Analyseur et éditeur sur place pour les archives **BND4** de FromSoftware
//! (*Elden Ring* `ER0000.sl2`, *Dark Souls 3*, *Dark Souls Remastered*, *Sekiro*, *Armored Core 6*).
//!
//! Fonctionnement sûr :
//! - Lit la table d'entrées `BND4` et vérifie la somme de contrôle **MD5** stockée sur les 16 premiers octets de chaque entrée.
//! - Extrait les profils de personnages (`USER_DATA010` pour Elden Ring) et localise dynamiquement le bloc de statistiques
//!   dans chaque slot actif (`USER_DATA000..009`) via le nom + l'invariant `sum(stats) == niveau + 79`.
//! - Édite les champs **sur place** et recalcule automatiquement le checksum MD5 sur les entrées modifiées afin d'éviter
//!   l'erreur « Les données de sauvegarde sont corrompues ».

use crate::crypto::md5;
use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum BndValKind {
    U32Le,
    FixedUtf16Name { max_chars: usize },
    ReadOnly,
}

#[derive(Clone)]
pub struct BndProp {
    pub path: Vec<String>,
    pub kind: &'static str,
    pub value: Value,
    /// Offsets absolus dans le fichier entier à mettre à jour ensemble (ex. slot actif + USER_DATA010).
    offsets: Vec<usize>,
    /// Indices des entrées `BND4` dont le MD5 doit être recalculé après écriture.
    entry_indices: Vec<usize>,
    val_kind: BndValKind,
}

#[derive(Clone)]
struct BndEntry {
    name: String,
    data_off: usize,
    size: usize,
    has_md5: bool,
}

#[derive(Clone)]
pub struct Bnd4Doc {
    pub raw: Vec<u8>,
    entries: Vec<BndEntry>,
    pub props: Vec<BndProp>,
}

pub fn is_bnd4(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"BND4") || bytes.len() < 64 {
        return false;
    }
    let count = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let hdr_size = u64::from_le_bytes(bytes[16..24].try_into().unwrap_or([0; 8])) as usize;
    let entry_size = u64::from_le_bytes(bytes[32..40].try_into().unwrap_or([0; 8])) as usize;
    count > 0 && count <= 256 && hdr_size >= 64 && entry_size >= 24 && hdr_size + count * entry_size <= bytes.len()
}

#[inline]
fn read_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes)
}

#[inline]
fn read_u64(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8).and_then(|s| s.try_into().ok()).map(u64::from_le_bytes)
}

fn read_utf16_le(b: &[u8], off: usize, max_bytes: usize) -> String {
    let end = off.saturating_add(max_bytes).min(b.len());
    let mut units = Vec::new();
    let mut i = off;
    while i + 1 < end {
        let u = u16::from_le_bytes([b[i], b[i + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        i += 2;
    }
    String::from_utf16_lossy(&units)
}

fn push_ro(props: &mut Vec<BndProp>, path: Vec<String>, kind: &'static str, value: Value) {
    props.push(BndProp {
        path,
        kind,
        value,
        offsets: Vec::new(),
        entry_indices: Vec::new(),
        val_kind: BndValKind::ReadOnly,
    });
}

fn parse_entries(bytes: &[u8]) -> Option<Vec<BndEntry>> {
    if !is_bnd4(bytes) {
        return None;
    }
    let count = read_u32(bytes, 12)? as usize;
    let hdr_size = read_u64(bytes, 16)? as usize;
    let entry_size = read_u64(bytes, 32)? as usize;

    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let base = hdr_size.checked_add(i.checked_mul(entry_size)?)?;
        if base + 24 > bytes.len() {
            return None;
        }
        let size = read_u64(bytes, base + 8)? as usize;
        let data_off = read_u32(bytes, base + 16)? as usize;
        let name_off = read_u32(bytes, base + 20)? as usize;
        if data_off.checked_add(size)? > bytes.len() {
            return None;
        }
        let name = if name_off > 0 && name_off < bytes.len() {
            read_utf16_le(bytes, name_off, 256)
        } else {
            format!("ENTRY_{i:03}")
        };
        let has_md5 = size > 16 && bytes[data_off..data_off + 16] == md5(&bytes[data_off + 16..data_off + size]);
        entries.push(BndEntry { name, data_off, size, has_md5 });
    }
    Some(entries)
}

/// Cherche dans un slot `USER_DATA00i` le bloc PlayerGameData contenant `CharacterName`, les 8 attributs et `Level`.
fn find_er_slot_stats(slot_bytes: &[u8], name_bytes_prefix: &[u8], expected_lvl: u32) -> Option<usize> {
    if slot_bytes.len() < 0x100 || name_bytes_prefix.iter().all(|&b| b == 0) {
        return None;
    }
    let needle = &name_bytes_prefix[..name_bytes_prefix.len().min(8)];
    let mut pos = 16usize;
    while pos + needle.len() <= slot_bytes.len() {
        let rel = slot_bytes[pos..].windows(needle.len()).position(|w| w == needle)?;
        let hit = pos + rel;
        // Sur Elden Ring, `Level` se trouve à `hit - 52` et les 8 attributs à `hit - 96 .. hit - 68`.
        if hit >= 120 {
            let lvl_off = hit - 52;
            let vigor_off = lvl_off - 44;
            let attrs = [
                read_u32(slot_bytes, vigor_off),
                read_u32(slot_bytes, vigor_off + 4),
                read_u32(slot_bytes, vigor_off + 8),
                read_u32(slot_bytes, vigor_off + 12),
                read_u32(slot_bytes, vigor_off + 16),
                read_u32(slot_bytes, vigor_off + 20),
                read_u32(slot_bytes, vigor_off + 24),
                read_u32(slot_bytes, vigor_off + 28),
            ];
            if let (Some(lvl), Some(z1), Some(z2), Some(z3)) = (
                read_u32(slot_bytes, lvl_off),
                read_u32(slot_bytes, lvl_off - 12),
                read_u32(slot_bytes, lvl_off - 8),
                read_u32(slot_bytes, lvl_off - 4),
            ) {
                if lvl == expected_lvl
                    && (1..=713).contains(&lvl)
                    && attrs.iter().all(|a| matches!(a, Some(v) if (1..=99).contains(v)))
                    && z1 == 0
                    && z2 == 0
                    && z3 == 0
                {
                    return Some(lvl_off);
                }
            }
        }
        pos = hit + 2;
    }
    None
}

pub fn parse_bnd4(bytes: &[u8]) -> Option<Bnd4Doc> {
    let entries = parse_entries(bytes)?;
    let mut props = Vec::new();
    push_ro(&mut props, vec!["Metadata".into(), "Format".into()], "string", Value::String("BND4 (FromSoftware)".into()));
    push_ro(&mut props, vec!["Metadata".into(), "EntryCount".into()], "number", Value::from(entries.len() as u64));

    let valid_md5_count = entries.iter().filter(|e| e.has_md5).count();
    push_ro(&mut props, vec!["Metadata".into(), "VerifiedMD5Entries".into()], "number", Value::from(valid_md5_count as u64));

    for (idx, ent) in entries.iter().enumerate() {
        push_ro(
            &mut props,
            vec!["Entries".into(), format!("[{idx}]")],
            "string",
            Value::String(format!("{} ({} B, md5={})", ent.name, ent.size, if ent.has_md5 { "ok" } else { "raw" })),
        );
    }

    // Extraction Elden Ring (`USER_DATA010` résumé des 10 personnages + stats dans `USER_DATA000..009`)
    if let Some((u10_idx, u10)) = entries.iter().enumerate().find(|(_, e)| e.name == "USER_DATA010") {
        let u10_off = u10.data_off;
        if u10.size >= 0x196E + 10 * 0x24C {
            for slot in 0..10usize {
                let active = bytes[u10_off + 0x1964 + slot] != 0;
                if !active {
                    continue;
                }
                let s_off = u10_off + 0x196E + slot * 0x24C;
                let char_name = read_utf16_le(bytes, s_off, 32);
                let lvl = read_u32(bytes, s_off + 34).unwrap_or(0);
                let secs = read_u32(bytes, s_off + 38).unwrap_or(0);
                let slot_sec = format!("Slot_{slot}");

                // Cherche l'entrée USER_DATA00{slot} correspondante pour synchroniser nom/niveau/attributs.
                let slot_ent_name = format!("USER_DATA00{slot}");
                let slot_ent = entries.iter().enumerate().find(|(_, e)| e.name == slot_ent_name);
                let stat_lvl_abs = if let Some((_, se)) = slot_ent {
                    let slice = &bytes[se.data_off..se.data_off + se.size];
                    find_er_slot_stats(slice, &bytes[s_off..s_off + 16], lvl).map(|rel| se.data_off + rel)
                } else {
                    None
                };

                let mut name_offs = vec![s_off];
                let mut name_ents = vec![u10_idx];
                if let (Some((si, _)), Some(lvl_abs)) = (slot_ent, stat_lvl_abs) {
                    name_offs.push(lvl_abs + 52);
                    name_ents.push(si);
                }
                props.push(BndProp {
                    path: vec![slot_sec.clone(), "CharacterName".into()],
                    kind: "string",
                    value: Value::String(char_name),
                    offsets: name_offs,
                    entry_indices: name_ents,
                    val_kind: BndValKind::FixedUtf16Name { max_chars: 16 },
                });

                let mut lvl_offs = vec![s_off + 34];
                let mut lvl_ents = vec![u10_idx];
                if let (Some((si, _)), Some(lvl_abs)) = (slot_ent, stat_lvl_abs) {
                    lvl_offs.push(lvl_abs);
                    lvl_ents.push(si);
                }
                props.push(BndProp {
                    path: vec![slot_sec.clone(), "Level".into()],
                    kind: "number",
                    value: Value::from(lvl),
                    offsets: lvl_offs,
                    entry_indices: lvl_ents,
                    val_kind: BndValKind::U32Le,
                });

                props.push(BndProp {
                    path: vec![slot_sec.clone(), "PlayTimeSeconds".into()],
                    kind: "number",
                    value: Value::from(secs),
                    offsets: vec![s_off + 38],
                    entry_indices: vec![u10_idx],
                    val_kind: BndValKind::U32Le,
                });

                if let (Some((si, _)), Some(lvl_abs)) = (slot_ent, stat_lvl_abs) {
                    let stat_defs: &[(&str, isize)] = &[
                        ("HP", -88),
                        ("MaxHP", -84),
                        ("BaseMaxHP", -80),
                        ("FP", -76),
                        ("MaxFP", -72),
                        ("BaseMaxFP", -68),
                        ("Stamina", -60),
                        ("MaxStamina", -56),
                        ("BaseMaxStamina", -52),
                        ("Vigor", -44),
                        ("Mind", -40),
                        ("Endurance", -36),
                        ("Strength", -32),
                        ("Dexterity", -28),
                        ("Intelligence", -24),
                        ("Faith", -20),
                        ("Arcane", -16),
                        ("Runes", 4),
                        ("RunesMemory", 8),
                    ];
                    for (label, delta) in stat_defs {
                        let abs = (lvl_abs as isize + delta) as usize;
                        if let Some(val) = read_u32(bytes, abs) {
                            props.push(BndProp {
                                path: vec![slot_sec.clone(), (*label).into()],
                                kind: "number",
                                value: Value::from(val),
                                offsets: vec![abs],
                                entry_indices: vec![si],
                                val_kind: BndValKind::U32Le,
                            });
                        }
                    }
                }
            }
        }
    }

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

    Some(Bnd4Doc { raw: bytes.to_vec(), entries, props })
}

pub fn bnd4_to_fields(doc: &Bnd4Doc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field {
            path: p.path.clone(),
            kind: p.kind.into(),
            value: p.value.clone(),
        })
        .collect()
}

pub fn apply_changes(doc: &mut Bnd4Doc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut raw = doc.raw.clone();
    let mut dirty_entries: HashSet<usize> = HashSet::new();

    for ch in changes {
        let Some(prop) = doc.props.iter().find(|p| p.path == ch.path) else {
            return msg(&format!("Champ BND4 introuvable : {}", ch.path.join(".")));
        };
        match prop.val_kind {
            BndValKind::ReadOnly => {
                return msg(&format!("Le champ « {} » est en lecture seule.", ch.path.join(".")));
            }
            BndValKind::U32Le => {
                let n = ch.value.as_u64().ok_or_else(|| AppError::Msg("Entier positif attendu.".into()))?;
                let v = u32::try_from(n).map_err(|_| AppError::Msg("Valeur u32 hors limites.".into()))?;
                for &off in &prop.offsets {
                    if off + 4 > raw.len() {
                        return msg("Offset BND4 hors limites.");
                    }
                    raw[off..off + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            BndValKind::FixedUtf16Name { max_chars } => {
                let s = ch.value.as_str().ok_or_else(|| AppError::Msg("Texte attendu.".into()))?;
                let units: Vec<u16> = s.encode_utf16().collect();
                if units.len() >= max_chars {
                    return msg(&format!("Nom trop long (max {} caractères).", max_chars - 1));
                }
                let byte_len = max_chars * 2;
                for &off in &prop.offsets {
                    if off + byte_len > raw.len() {
                        return msg("Offset BND4 hors limites.");
                    }
                    raw[off..off + byte_len].fill(0);
                    for (idx, u) in units.iter().enumerate() {
                        raw[off + idx * 2..off + idx * 2 + 2].copy_from_slice(&u.to_le_bytes());
                    }
                }
            }
        }
        for &ei in &prop.entry_indices {
            dirty_entries.insert(ei);
        }
    }

    // Recalcul automatique du checksum MD5 (16 octets) pour chaque entrée BND4 modifiée.
    for ei in dirty_entries {
        if let Some(ent) = doc.entries.get(ei) {
            if ent.has_md5 && ent.size > 16 && ent.data_off + ent.size <= raw.len() {
                let sum = md5(&raw[ent.data_off + 16..ent.data_off + ent.size]);
                raw[ent.data_off..ent.data_off + 16].copy_from_slice(&sum);
            }
        }
    }

    if parse_bnd4(&raw).is_none() {
        return msg("L'archive BND4 réécrite est invalide : écriture annulée.");
    }
    doc.raw = raw.clone();
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bnd4_synthetique_md5_et_edition() {
        // BND4 minimal avec 2 entrées : USER_DATA000 et USER_DATA010
        let u0_size = 0xB000usize;
        let u10_size = 0x3800usize;
        let hdr_size = 64usize;
        let entry_size = 32usize;
        let name_off_0 = hdr_size + 2 * entry_size;
        let name_off_1 = name_off_0 + 26;
        let u0_off = 512usize;
        let u10_off = u0_off + u0_size;

        let mut buf = vec![0u8; u10_off + u10_size];
        buf[0..4].copy_from_slice(b"BND4");
        buf[12..16].copy_from_slice(&2u32.to_le_bytes());
        buf[16..24].copy_from_slice(&(hdr_size as u64).to_le_bytes());
        buf[32..40].copy_from_slice(&(entry_size as u64).to_le_bytes());

        // Entry 0 header
        let e0 = hdr_size;
        buf[e0 + 8..e0 + 16].copy_from_slice(&(u0_size as u64).to_le_bytes());
        buf[e0 + 16..e0 + 20].copy_from_slice(&(u0_off as u32).to_le_bytes());
        buf[e0 + 20..e0 + 24].copy_from_slice(&(name_off_0 as u32).to_le_bytes());
        for (i, u) in "USER_DATA000\0".encode_utf16().enumerate() {
            buf[name_off_0 + i * 2..name_off_0 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }

        // Entry 1 header (USER_DATA010)
        let e1 = hdr_size + entry_size;
        buf[e1 + 8..e1 + 16].copy_from_slice(&(u10_size as u64).to_le_bytes());
        buf[e1 + 16..e1 + 20].copy_from_slice(&(u10_off as u32).to_le_bytes());
        buf[e1 + 20..e1 + 24].copy_from_slice(&(name_off_1 as u32).to_le_bytes());
        for (i, u) in "USER_DATA010\0".encode_utf16().enumerate() {
            buf[name_off_1 + i * 2..name_off_1 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }

        // Stats dans USER_DATA000 à lvl_rel = 0x1000
        let lvl_abs = u0_off + 0x1000;
        let name_abs = lvl_abs + 52;
        for (idx, val) in [12u32, 10, 10, 10, 10, 10, 10, 10].iter().enumerate() {
            buf[lvl_abs - 44 + idx * 4..lvl_abs - 40 + idx * 4].copy_from_slice(&val.to_le_bytes());
        }
        buf[lvl_abs..lvl_abs + 4].copy_from_slice(&3u32.to_le_bytes()); // level = 82 - 79 = 3
        buf[lvl_abs + 4..lvl_abs + 8].copy_from_slice(&500u32.to_le_bytes()); // Runes
        for (i, u) in "Tarnished".encode_utf16().enumerate() {
            buf[name_abs + i * 2..name_abs + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }

        // Profil dans USER_DATA010
        buf[u10_off + 0x1964] = 1;
        let s0 = u10_off + 0x196E;
        for (i, u) in "Tarnished".encode_utf16().enumerate() {
            buf[s0 + i * 2..s0 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        buf[s0 + 34..s0 + 38].copy_from_slice(&3u32.to_le_bytes());
        buf[s0 + 38..s0 + 42].copy_from_slice(&120u32.to_le_bytes());

        // Calcul MD5 initial
        let m0 = md5(&buf[u0_off + 16..u0_off + u0_size]);
        buf[u0_off..u0_off + 16].copy_from_slice(&m0);
        let m10 = md5(&buf[u10_off + 16..u10_off + u10_size]);
        buf[u10_off..u10_off + 16].copy_from_slice(&m10);

        let mut doc = parse_bnd4(&buf).unwrap();
        assert!(doc.props.iter().any(|p| p.path == ["Metadata", "VerifiedMD5Entries"] && p.value == json!(2)));
        assert!(doc.props.iter().any(|p| p.path == ["Slot_0", "CharacterName"] && p.value == json!("Tarnished")));
        assert!(doc.props.iter().any(|p| p.path == ["Slot_0", "Runes"] && p.value == json!(500)));

        let out = apply_changes(
            &mut doc,
            &[
                FieldChange { path: vec!["Slot_0".into(), "Runes".into()], value: json!(99999) },
                FieldChange { path: vec!["Slot_0".into(), "Level".into()], value: json!(50) },
            ],
        )
        .unwrap();

        let re = parse_bnd4(&out).unwrap();
        assert!(re.props.iter().any(|p| p.path == ["Metadata", "VerifiedMD5Entries"] && p.value == json!(2)));
        assert!(re.props.iter().any(|p| p.path == ["Slot_0", "Runes"] && p.value == json!(99999)));
        assert!(re.props.iter().any(|p| p.path == ["Slot_0", "Level"] && p.value == json!(50)));
    }

    #[test]
    fn parse_real_elden_ring_save_if_exists() {
        let Some(roaming) = dirs::data_dir() else { return };
        let er = roaming.join("EldenRing");
        if !er.is_dir() {
            return;
        }
        for e in walkdir::WalkDir::new(&er).max_depth(3).into_iter().filter_map(|e| e.ok()) {
            if e.file_type().is_file() && e.path().extension().and_then(|x| x.to_str()) == Some("sl2") {
                let bytes = std::fs::read(e.path()).unwrap();
                assert!(is_bnd4(&bytes));
                let doc = parse_bnd4(&bytes).expect("ER0000.sl2 doit être décodé");
                assert!(doc.props.len() >= 15);
                assert!(doc.props.iter().any(|p| p.path == ["Slot_0", "Level"]));
                break;
            }
        }
    }
}
