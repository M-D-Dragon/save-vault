//! Analyseur et éditeur sur place pour les sauvegardes de la série **Fallout** (et moteurs Bethesda) :
//! - **Fallout 4 / Fallout 4 VR** (`.fos`, signature `FO4_SAVEGAME`) & **Skyrim** (`.ess`, `TESV_SAVEGAME`)
//! - **Fallout 3 / Fallout: New Vegas** (`.fos`, signature `FO3SAVEGAME`)
//! - **Fallout 1 / Fallout 2** (`SAVE.DAT`, signature big-endian `FALLOUT SAVE FILE`)
//!
//! Seuls les champs scalaires à taille fixe et les tampons ASCII de longueur fixe sont modifiés **sur place**
//! afin de ne jamais décaler la `fileLocationTable` ni les blocs compressés zlib/LZ4 qui suivent.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, Result};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BethValKind {
    U32Le,
    F32Le,
    BoolU16Le,
    FixedAscii { max_len: usize },
    ReadOnly,
}

#[derive(Clone)]
pub struct BethProp {
    pub path: Vec<String>,
    pub kind: &'static str,
    pub value: Value,
    offset: usize,
    val_kind: BethValKind,
}

#[derive(Clone)]
pub struct BethesdaDoc {
    pub raw: Vec<u8>,
    pub props: Vec<BethProp>,
}

pub fn is_bethesda(bytes: &[u8]) -> bool {
    (bytes.starts_with(b"FO4_SAVEGAME") && bytes.len() >= 32)
        || (bytes.starts_with(b"TESV_SAVEGAME") && bytes.len() >= 32)
        || (bytes.starts_with(b"FO3SAVEGAME") && bytes.len() >= 32)
        || (bytes.starts_with(b"FALLOUT SAVE FILE") && bytes.len() >= 0x60)
}

#[inline]
fn read_u16_le(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).and_then(|s| s.try_into().ok()).map(u16::from_le_bytes)
}

#[inline]
fn read_u32_le(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes)
}

#[inline]
fn read_f32_le(b: &[u8], o: usize) -> Option<f32> {
    b.get(o..o + 4).and_then(|s| s.try_into().ok()).map(f32::from_le_bytes)
}

#[inline]
fn read_u16_be(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).and_then(|s| s.try_into().ok()).map(u16::from_be_bytes)
}

/// Chaîne `wstring` Creation Engine (`u16 LE` longueur + octets UTF-8/CP1252).
fn read_wstring(b: &[u8], cur: &mut usize) -> Option<String> {
    let len = read_u16_le(b, *cur)? as usize;
    *cur += 2;
    if *cur + len > b.len() {
        return None;
    }
    let raw = &b[*cur..*cur + len];
    let trimmed = raw.split(|&c| c == 0).next().unwrap_or(raw);
    let s = String::from_utf8_lossy(trimmed).into_owned();
    *cur += len;
    Some(s)
}

fn push_ro(props: &mut Vec<BethProp>, sec: &str, name: &str, kind: &'static str, value: Value) {
    props.push(BethProp {
        path: vec![sec.into(), name.into()],
        kind,
        value,
        offset: 0,
        val_kind: BethValKind::ReadOnly,
    });
}

fn push_ro_path(props: &mut Vec<BethProp>, path: Vec<String>, kind: &'static str, value: Value) {
    props.push(BethProp { path, kind, value, offset: 0, val_kind: BethValKind::ReadOnly });
}

fn f32_value(f: f32) -> Value {
    serde_json::Number::from_f64(f as f64)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// Parse **Fallout 4** (`FO4_SAVEGAME`) et **Skyrim** (`TESV_SAVEGAME`).
fn parse_creation(bytes: &[u8], is_fo4: bool) -> Option<BethesdaDoc> {
    let magic_len = if is_fo4 { 12 } else { 13 };
    let header_size = read_u32_le(bytes, magic_len)? as usize;
    let mut cur = magic_len + 4;
    let header_end = cur.checked_add(header_size)?.min(bytes.len());

    let mut props = Vec::new();
    push_ro(
        &mut props,
        "Metadata",
        "Format",
        "string",
        Value::String(if is_fo4 { "FO4_SAVEGAME" } else { "TESV_SAVEGAME" }.into()),
    );

    let version = read_u32_le(bytes, cur)?;
    cur += 4;
    push_ro(&mut props, "Metadata", "EngineVersion", "number", Value::from(version));

    let save_num_off = cur;
    let save_num = read_u32_le(bytes, cur)?;
    cur += 4;
    props.push(BethProp {
        path: vec!["Player".into(), "SaveNumber".into()],
        kind: "number",
        value: Value::from(save_num),
        offset: save_num_off,
        val_kind: BethValKind::U32Le,
    });

    let player_name = read_wstring(bytes, &mut cur)?;
    push_ro(&mut props, "Player", "PlayerName", "string", Value::String(player_name));

    let level_off = cur;
    let player_level = read_u32_le(bytes, cur)?;
    cur += 4;
    props.push(BethProp {
        path: vec!["Player".into(), "PlayerLevel".into()],
        kind: "number",
        value: Value::from(player_level),
        offset: level_off,
        val_kind: BethValKind::U32Le,
    });

    let location = read_wstring(bytes, &mut cur)?;
    push_ro(&mut props, "Player", "Location", "string", Value::String(location));

    let game_date = read_wstring(bytes, &mut cur)?;
    push_ro(&mut props, "Metadata", "GameDate", "string", Value::String(game_date));

    let race = read_wstring(bytes, &mut cur)?;
    push_ro(&mut props, "Player", "Race", "string", Value::String(race));

    let sex_off = cur;
    let sex = read_u16_le(bytes, cur)?;
    cur += 2;
    props.push(BethProp {
        path: vec!["Player".into(), "IsFemale".into()],
        kind: "boolean",
        value: Value::Bool(sex != 0),
        offset: sex_off,
        val_kind: BethValKind::BoolU16Le,
    });

    let cur_xp_off = cur;
    let cur_xp = read_f32_le(bytes, cur)?;
    cur += 4;
    props.push(BethProp {
        path: vec!["Player".into(), "CurrentXP".into()],
        kind: "number",
        value: f32_value(cur_xp),
        offset: cur_xp_off,
        val_kind: BethValKind::F32Le,
    });

    let lvl_xp_off = cur;
    let lvl_xp = read_f32_le(bytes, cur)?;
    cur += 4;
    props.push(BethProp {
        path: vec!["Player".into(), "LevelUpXP".into()],
        kind: "number",
        value: f32_value(lvl_xp),
        offset: lvl_xp_off,
        val_kind: BethValKind::F32Le,
    });

    // FILETIME (8 octets)
    cur = cur.checked_add(8)?;
    if cur + 8 <= header_end {
        let sw = read_u32_le(bytes, cur)?;
        let sh = read_u32_le(bytes, cur + 4)?;
        push_ro(&mut props, "Metadata", "SnapshotWidth", "number", Value::from(sw));
        push_ro(&mut props, "Metadata", "SnapshotHeight", "number", Value::from(sh));

        let bpp = if is_fo4 || version >= 12 { 4usize } else { 3usize };
        let shot_bytes = (sw as usize).checked_mul(sh as usize)?.checked_mul(bpp)?;
        let after_shot = cur.checked_add(8)?.checked_add(shot_bytes)?;
        if after_shot < bytes.len() {
            let mut pcur = after_shot;
            if let Some(&form_ver) = bytes.get(pcur) {
                pcur += 1;
                push_ro(&mut props, "Metadata", "FormVersion", "number", Value::from(form_ver));
                if is_fo4 {
                    if let Some(gv) = read_wstring(bytes, &mut pcur) {
                        push_ro(&mut props, "Metadata", "GameVersion", "string", Value::String(gv));
                    }
                }
                if let Some(plugin_info_size) = read_u32_le(bytes, pcur) {
                    pcur += 4;
                    let plugin_end = pcur.saturating_add(plugin_info_size as usize).min(bytes.len());
                    if let Some(&pcount) = bytes.get(pcur) {
                        let mut c2 = pcur + 1;
                        for idx in 0..pcount as usize {
                            if c2 >= plugin_end {
                                break;
                            }
                            if let Some(pname) = read_wstring(bytes, &mut c2) {
                                push_ro_path(
                                    &mut props,
                                    vec!["Plugins".into(), format!("[{idx}]")],
                                    "string",
                                    Value::String(pname),
                                );
                            } else {
                                break;
                            }
                        }
                    }
                    if is_fo4 && version >= 15 && plugin_end + 2 <= bytes.len() {
                        // Skyrim SE / FO4 compressionType éventuel après pluginInfo
                        if let Some(comp) = read_u16_le(bytes, plugin_end) {
                            let label = match comp {
                                0 => "None",
                                1 => "Zlib",
                                2 => "LZ4",
                                _ => "Unknown",
                            };
                            push_ro(&mut props, "Metadata", "Compression", "string", Value::String(label.into()));
                        }
                    }
                }
            }
        }
    }

    Some(BethesdaDoc { raw: bytes.to_vec(), props })
}

/// Lit un champ texte `FO3SAVEGAME` (`u16 len` + `|` + octets ASCII).
fn read_fo3_str(bytes: &[u8], cur: &mut usize) -> Option<String> {
    let len = read_u16_le(bytes, *cur)? as usize;
    *cur += 2;
    if bytes.get(*cur).copied() != Some(b'|') || *cur + 1 + len > bytes.len() {
        return None;
    }
    *cur += 1;
    let slice = &bytes[*cur..*cur + len];
    let trimmed = slice.split(|&b| b == 0).next().unwrap_or(slice);
    *cur += len;
    Some(String::from_utf8_lossy(trimmed).into_owned())
}

fn read_fo3_u32_piped(bytes: &[u8], cur: &mut usize) -> Option<(usize, u32)> {
    if bytes.get(*cur).copied() != Some(b'|') {
        return None;
    }
    *cur += 1;
    let off = *cur;
    let val = read_u32_le(bytes, off)?;
    *cur += 4;
    Some((off, val))
}

/// Parse **Fallout 3 / Fallout: New Vegas** (`FO3SAVEGAME`).
fn parse_fo3(bytes: &[u8]) -> Option<BethesdaDoc> {
    if !bytes.starts_with(b"FO3SAVEGAME") || bytes.len() < 24 {
        return None;
    }
    // 11 octets magic + u32 headerSize ; certains outils/versions ont '|' en 15, d'autres u32 version en 15..19 puis '|' en 19.
    let header_size = read_u32_le(bytes, 11)? as usize;
    let (version, mut cur) = if bytes.get(15) == Some(&b'|') {
        let mut c = 15usize;
        if let Some((_, v)) = read_fo3_u32_piped(bytes, &mut c) {
            (v, c)
        } else {
            (0, 15)
        }
    } else if bytes.get(19) == Some(&b'|') {
        (read_u32_le(bytes, 15).unwrap_or(0), 19)
    } else if let Some(first_pipe) = bytes[15..bytes.len().min(36)].iter().position(|&b| b == b'|') {
        (read_u32_le(bytes, 15).unwrap_or(0), 15 + first_pipe)
    } else {
        (read_u32_le(bytes, 15).unwrap_or(0), 15)
    };

    let (sw, sh) = if let (Some((_, w)), Some((_, h))) = (
        read_fo3_u32_piped(bytes, &mut cur),
        read_fo3_u32_piped(bytes, &mut cur),
    ) {
        (w, h)
    } else {
        (0, 0)
    };

    let mut props = Vec::new();
    push_ro(&mut props, "Metadata", "Format", "string", Value::String("FO3SAVEGAME".into()));
    push_ro(&mut props, "Metadata", "EngineVersion", "number", Value::from(version));
    push_ro(&mut props, "Metadata", "HeaderSize", "number", Value::from(header_size as u64));
    push_ro(&mut props, "Metadata", "SnapshotWidth", "number", Value::from(sw));
    push_ro(&mut props, "Metadata", "SnapshotHeight", "number", Value::from(sh));

    // Selon la révision du format FO3/FNV, les pixels (sw*sh*3 ou *4) précèdent `saveNumber` ou suivent l'en-tête texte.
    let shot3 = (sw as usize).checked_mul(sh as usize).and_then(|n| n.checked_mul(3));
    let shot4 = (sw as usize).checked_mul(sh as usize).and_then(|n| n.checked_mul(4));
    let fields_start = if bytes.get(cur) == Some(&b'|') && bytes.get(cur + 5) == Some(&b'|') {
        cur
    } else if let Some(sl) = shot3.filter(|&sl| {
        cur + 1 + sl + 5 < bytes.len() && bytes.get(cur) == Some(&b'|') && bytes.get(cur + 1 + sl) == Some(&b'|')
    }) {
        cur + 1 + sl
    } else if let Some(sl) = shot4.filter(|&sl| {
        cur + 1 + sl + 5 < bytes.len() && bytes.get(cur) == Some(&b'|') && bytes.get(cur + 1 + sl) == Some(&b'|')
    }) {
        cur + 1 + sl
    } else {
        // Repli : chercher les champs `|saveNum|u16_len|playerName|` juste après le début d'en-tête
        let limit = bytes.len().min(15 + header_size.min(65536).max(256));
        let mut found = None;
        for pos in cur..limit.saturating_sub(12) {
            if bytes[pos] == b'|' && bytes.get(pos + 5) == Some(&b'|') && bytes.get(pos + 8) == Some(&b'|') {
                let name_len = read_u16_le(bytes, pos + 6).unwrap_or(0) as usize;
                if (1..=64).contains(&name_len) && pos + 9 + name_len < bytes.len() && bytes.get(pos + 9 + name_len) == Some(&b'|') {
                    found = Some(pos);
                    break;
                }
            }
        }
        match found {
            Some(pos) => pos,
            None => return Some(BethesdaDoc { raw: bytes.to_vec(), props }),
        }
    };

    let mut fcur = fields_start;
    if let Some((save_off, save_num)) = read_fo3_u32_piped(bytes, &mut fcur) {
        props.push(BethProp {
            path: vec!["Player".into(), "SaveNumber".into()],
            kind: "number",
            value: Value::from(save_num),
            offset: save_off,
            val_kind: BethValKind::U32Le,
        });
        if bytes.get(fcur).copied() == Some(b'|') {
            fcur += 1;
            if let Some(pc_name) = read_fo3_str(bytes, &mut fcur) {
                push_ro(&mut props, "Player", "PlayerName", "string", Value::String(pc_name));
                if bytes.get(fcur).copied() == Some(b'|') {
                    fcur += 1;
                    if let Some(karma) = read_fo3_str(bytes, &mut fcur) {
                        push_ro(&mut props, "Player", "KarmaTitle", "string", Value::String(karma));
                        if let Some((lvl_off, lvl)) = read_fo3_u32_piped(bytes, &mut fcur) {
                            props.push(BethProp {
                                path: vec!["Player".into(), "PlayerLevel".into()],
                                kind: "number",
                                value: Value::from(lvl),
                                offset: lvl_off,
                                val_kind: BethValKind::U32Le,
                            });
                            if bytes.get(fcur).copied() == Some(b'|') {
                                fcur += 1;
                                if let Some(loc) = read_fo3_str(bytes, &mut fcur) {
                                    push_ro(&mut props, "Player", "Location", "string", Value::String(loc));
                                    if bytes.get(fcur).copied() == Some(b'|') {
                                        fcur += 1;
                                        if let Some(gt) = read_fo3_str(bytes, &mut fcur) {
                                            push_ro(&mut props, "Metadata", "GameDate", "string", Value::String(gt));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Some(BethesdaDoc { raw: bytes.to_vec(), props })
}

/// Parse **Fallout 1 / Fallout 2** (`SAVE.DAT`, `"FALLOUT SAVE FILE"`).
fn parse_classic_fallout(bytes: &[u8]) -> Option<BethesdaDoc> {
    if !bytes.starts_with(b"FALLOUT SAVE FILE") || bytes.len() < 0x5B {
        return None;
    }
    let maj = read_u16_be(bytes, 0x18)?;
    let min = read_u16_be(bytes, 0x1A)?;

    let read_fixed = |off: usize, len: usize| -> String {
        let slice = &bytes[off..off + len];
        let trimmed = slice.split(|&b| b == 0).next().unwrap_or(slice);
        String::from_utf8_lossy(trimmed).into_owned()
    };

    let mut props = Vec::new();
    push_ro(&mut props, "Metadata", "Format", "string", Value::String("FALLOUT_SAVE_DAT".into()));
    push_ro(&mut props, "Metadata", "EngineVersion", "string", Value::String(format!("{maj}.{min:02}")));

    props.push(BethProp {
        path: vec!["Player".into(), "CharacterName".into()],
        kind: "string",
        value: Value::String(read_fixed(0x1D, 32)),
        offset: 0x1D,
        val_kind: BethValKind::FixedAscii { max_len: 32 },
    });
    props.push(BethProp {
        path: vec!["Metadata".into(), "SaveDescription".into()],
        kind: "string",
        value: Value::String(read_fixed(0x3D, 30)),
        offset: 0x3D,
        val_kind: BethValKind::FixedAscii { max_len: 30 },
    });

    Some(BethesdaDoc { raw: bytes.to_vec(), props })
}

pub fn parse_bethesda(bytes: &[u8]) -> Option<BethesdaDoc> {
    let mut doc = if bytes.starts_with(b"FO4_SAVEGAME") {
        parse_creation(bytes, true)?
    } else if bytes.starts_with(b"TESV_SAVEGAME") {
        parse_creation(bytes, false)?
    } else if bytes.starts_with(b"FO3SAVEGAME") {
        parse_fo3(bytes)?
    } else if bytes.starts_with(b"FALLOUT SAVE FILE") {
        parse_classic_fallout(bytes)?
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

pub fn bethesda_to_fields(doc: &BethesdaDoc) -> Vec<Field> {
    doc.props
        .iter()
        .map(|p| Field {
            path: p.path.clone(),
            kind: p.kind.into(),
            value: p.value.clone(),
        })
        .collect()
}

pub fn apply_changes(doc: &mut BethesdaDoc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut raw = doc.raw.clone();
    for ch in changes {
        let Some(prop) = doc.props.iter().find(|p| p.path == ch.path) else {
            return msg(&format!("Champ Bethesda/Fallout introuvable : {}", ch.path.join(".")));
        };
        match prop.val_kind {
            BethValKind::ReadOnly => {
                return msg(&format!(
                    "Le champ « {} » est en lecture seule pour préserver l'intégrité des offsets de la sauvegarde.",
                    ch.path.join(".")
                ));
            }
            BethValKind::U32Le => {
                let n = ch.value.as_u64().ok_or_else(|| crate::error::AppError::Msg("Entier positif attendu.".into()))?;
                let v = u32::try_from(n).map_err(|_| crate::error::AppError::Msg("Valeur u32 hors limites.".into()))?;
                raw[prop.offset..prop.offset + 4].copy_from_slice(&v.to_le_bytes());
            }
            BethValKind::BoolU16Le => {
                let b = ch.value.as_bool().ok_or_else(|| crate::error::AppError::Msg("Booléen attendu.".into()))?;
                let v: u16 = if b { 1 } else { 0 };
                raw[prop.offset..prop.offset + 2].copy_from_slice(&v.to_le_bytes());
            }
            BethValKind::F32Le => {
                let f = ch.value.as_f64().ok_or_else(|| crate::error::AppError::Msg("Nombre flottant attendu.".into()))?;
                if !f.is_finite() {
                    return msg("Flottant non fini refusé.");
                }
                raw[prop.offset..prop.offset + 4].copy_from_slice(&(f as f32).to_le_bytes());
            }
            BethValKind::FixedAscii { max_len } => {
                let s = ch.value.as_str().ok_or_else(|| crate::error::AppError::Msg("Texte attendu.".into()))?;
                let bytes_s = s.as_bytes();
                if bytes_s.len() >= max_len {
                    return msg(&format!("Texte trop long (max {} octets).", max_len - 1));
                }
                raw[prop.offset..prop.offset + max_len].fill(0);
                raw[prop.offset..prop.offset + bytes_s.len()].copy_from_slice(bytes_s);
            }
        }
    }
    if parse_bethesda(&raw).is_none() {
        return msg("La sauvegarde Fallout réécrite est invalide : écriture annulée.");
    }
    doc.raw = raw.clone();
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn push_wstr(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u16).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn fo4_lecture_et_edition_en_place() {
        let mut hdr = Vec::new();
        hdr.extend_from_slice(&15u32.to_le_bytes()); // version
        hdr.extend_from_slice(&12u32.to_le_bytes()); // saveNumber
        push_wstr(&mut hdr, "Nate");
        hdr.extend_from_slice(&28u32.to_le_bytes()); // playerLevel
        push_wstr(&mut hdr, "Sanctuary Hills");
        push_wstr(&mut hdr, "12.04.2287");
        push_wstr(&mut hdr, "HumanRace");
        hdr.extend_from_slice(&0u16.to_le_bytes()); // male
        hdr.extend_from_slice(&450.5f32.to_le_bytes());
        hdr.extend_from_slice(&1200.0f32.to_le_bytes());
        hdr.extend_from_slice(&0u64.to_le_bytes()); // filetime
        hdr.extend_from_slice(&2u32.to_le_bytes()); // shot w
        hdr.extend_from_slice(&2u32.to_le_bytes()); // shot h
        hdr.extend(vec![0xAAu8; 2 * 2 * 4]);

        let mut buf = Vec::new();
        buf.extend_from_slice(b"FO4_SAVEGAME");
        buf.extend_from_slice(&(hdr.len() as u32).to_le_bytes());
        buf.extend_from_slice(&hdr);
        buf.push(139); // formVersion
        push_wstr(&mut buf, "1.10.163.0");
        let mut plug = vec![2u8];
        push_wstr(&mut plug, "Fallout4.esm");
        push_wstr(&mut plug, "DLCRobot.esm");
        buf.extend_from_slice(&(plug.len() as u32).to_le_bytes());
        buf.extend_from_slice(&plug);
        buf.extend_from_slice(&1u16.to_le_bytes()); // zlib

        assert!(is_bethesda(&buf));
        let mut doc = parse_bethesda(&buf).unwrap();
        let fields = bethesda_to_fields(&doc);
        assert!(fields.iter().any(|f| f.path == ["Player", "PlayerName"] && f.value == json!("Nate")));
        assert!(fields.iter().any(|f| f.path == ["Plugins", "[0]"] && f.value == json!("Fallout4.esm")));
        assert!(fields.iter().any(|f| f.path == ["Metadata", "Compression"] && f.value == json!("Zlib")));

        let out = apply_changes(
            &mut doc,
            &[
                FieldChange { path: vec!["Player".into(), "PlayerLevel".into()], value: json!(99) },
                FieldChange { path: vec!["Player".into(), "IsFemale".into()], value: json!(true) },
                FieldChange { path: vec!["Player".into(), "CurrentXP".into()], value: json!(1150.0) },
            ],
        )
        .unwrap();

        let re = parse_bethesda(&out).unwrap();
        let refields = bethesda_to_fields(&re);
        assert!(refields.iter().any(|f| f.path == ["Player", "PlayerLevel"] && f.value == json!(99)));
        assert!(refields.iter().any(|f| f.path == ["Player", "IsFemale"] && f.value == json!(true)));
    }

    #[test]
    fn fo3_fnv_lecture_et_edition_en_place() {
        let push_fo3_str = |out: &mut Vec<u8>, s: &str| {
            out.extend_from_slice(&(s.len() as u16).to_le_bytes());
            out.push(b'|');
            out.extend_from_slice(s.as_bytes());
        };
        let mut meta = Vec::new();
        meta.extend_from_slice(&0x30u32.to_le_bytes());
        meta.push(b'|');
        meta.extend_from_slice(&4u32.to_le_bytes()); // sw
        meta.push(b'|');
        meta.extend_from_slice(&2u32.to_le_bytes()); // sh
        meta.push(b'|');
        meta.extend_from_slice(&7u32.to_le_bytes()); // saveNumber
        meta.push(b'|');
        push_fo3_str(&mut meta, "Courier Six");
        meta.push(b'|');
        push_fo3_str(&mut meta, "Very Good");
        meta.push(b'|');
        meta.extend_from_slice(&24u32.to_le_bytes()); // pcLevel
        meta.push(b'|');
        push_fo3_str(&mut meta, "Goodsprings");
        meta.push(b'|');
        push_fo3_str(&mut meta, "05.00");

        let mut buf = Vec::new();
        buf.extend_from_slice(b"FO3SAVEGAME");
        buf.extend_from_slice(&(meta.len() as u32).to_le_bytes());
        buf.extend_from_slice(&meta);
        buf.extend(vec![0u8; 4 * 2 * 3]);

        let mut doc = parse_bethesda(&buf).unwrap();
        assert!(doc.props.iter().any(|p| p.path == ["Player", "PlayerName"] && p.value == json!("Courier Six")));
        assert!(doc.props.iter().any(|p| p.path == ["Player", "Location"] && p.value == json!("Goodsprings")));

        let out = apply_changes(
            &mut doc,
            &[FieldChange { path: vec!["Player".into(), "PlayerLevel".into()], value: json!(50) }],
        )
        .unwrap();
        let re = parse_bethesda(&out).unwrap();
        assert!(re.props.iter().any(|p| p.path == ["Player", "PlayerLevel"] && p.value == json!(50)));

        // Variante Fallout: New Vegas avec '|' directement en offset 15 avant la version
        let mut meta2 = Vec::new();
        meta2.push(b'|');
        meta2.extend_from_slice(&0x30u32.to_le_bytes());
        meta2.push(b'|');
        meta2.extend_from_slice(&2u32.to_le_bytes());
        meta2.push(b'|');
        meta2.extend_from_slice(&2u32.to_le_bytes());
        meta2.push(b'|');
        meta2.extend_from_slice(&102u32.to_le_bytes());
        meta2.push(b'|');
        push_fo3_str(&mut meta2, "john wick");
        meta2.push(b'|');
        push_fo3_str(&mut meta2, "Neutral");
        meta2.push(b'|');
        meta2.extend_from_slice(&18u32.to_le_bytes());
        meta2.push(b'|');
        push_fo3_str(&mut meta2, "New Vegas");
        meta2.push(b'|');
        push_fo3_str(&mut meta2, "12.30");
        let mut buf2 = b"FO3SAVEGAME".to_vec();
        buf2.extend_from_slice(&(meta2.len() as u32).to_le_bytes());
        buf2.extend_from_slice(&meta2);
        let doc2 = parse_bethesda(&buf2).unwrap();
        assert!(doc2.props.iter().any(|p| p.path == ["Player", "PlayerName"] && p.value == json!("john wick")));
        assert!(doc2.props.iter().any(|p| p.path == ["Player", "PlayerLevel"] && p.value == json!(18)));
    }

    #[test]
    fn fallout_classic_save_dat_lecture_et_edition() {
        let mut buf = vec![0u8; 0x80];
        buf[0..17].copy_from_slice(b"FALLOUT SAVE FILE");
        buf[0x18..0x1A].copy_from_slice(&1u16.to_be_bytes());
        buf[0x1A..0x1C].copy_from_slice(&2u16.to_be_bytes());
        buf[0x1C] = b'R';
        buf[0x1D..0x1D + 10].copy_from_slice(b"Chosen One");
        buf[0x3D..0x3D + 11].copy_from_slice(b"Arroyo Save");

        let mut doc = parse_bethesda(&buf).unwrap();
        assert!(doc.props.iter().any(|p| p.path == ["Player", "CharacterName"] && p.value == json!("Chosen One")));
        let out = apply_changes(
            &mut doc,
            &[
                FieldChange { path: vec!["Player".into(), "CharacterName".into()], value: json!("Vault Dweller") },
                FieldChange { path: vec!["Metadata".into(), "SaveDescription".into()], value: json!("New Reno") },
            ],
        )
        .unwrap();
        let re = parse_bethesda(&out).unwrap();
        assert!(re.props.iter().any(|p| p.path == ["Player", "CharacterName"] && p.value == json!("Vault Dweller")));
        assert!(re.props.iter().any(|p| p.path == ["Metadata", "SaveDescription"] && p.value == json!("New Reno")));
    }
}
