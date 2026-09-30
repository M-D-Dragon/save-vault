//! Analyseur et modificateur de sauvegardes .NET BinaryFormatter (NRBF - MS-NRBF).
//! Très utilisé par les jeux Unity (ex: Yes, Your Grace, et les sauvegardes .dat / PlayerPrefs).
//! Détecte la signature [0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF],
//! extrait les noms de classes, de champs et les valeurs scalaires typées,
//! et permet la modification sûre en place des octets.

use crate::editor::{Field, FieldChange};
use crate::error::{AppError, Result};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NrbfType {
    Bool,
    Byte,
    Int16,
    UInt16,
    Int32,
    UInt32,
    Int64,
    UInt64,
    Single,
    Double,
    Str,
}

#[derive(Debug, Clone)]
pub struct NrbfProperty {
    pub name: String,
    pub kind: String, // "number" | "string" | "boolean"
    pub value: Value,
    pub val_offset: usize,
    pub val_size: usize,
    pub prop_type: NrbfType,
}

/// Vérifie si les octets commencent par l'en-tête de flux .NET BinaryFormatter (SerializationHeaderRecord).
pub fn is_nrbf(b: &[u8]) -> bool {
    b.len() >= 17
        && b[0] == 0x00
        && b[1..5] == [0x01, 0x00, 0x00, 0x00] // rootId = 1
        && b[5..9] == [0xFF, 0xFF, 0xFF, 0xFF] // headerId = -1
        && b[9..13] == [0x01, 0x00, 0x00, 0x00] // majorVersion = 1
        && b[13..17] == [0x00, 0x00, 0x00, 0x00] // minorVersion = 0
}

fn read_7bit_int(b: &[u8], off: &mut usize) -> Option<usize> {
    let mut count = 0;
    let mut shift = 0;
    while *off < b.len() && shift < 35 {
        let byte = b[*off];
        *off += 1;
        count |= ((byte & 0x7f) as usize) << shift;
        shift += 7;
        if (byte & 0x80) == 0 {
            return Some(count);
        }
    }
    None
}

fn read_nrbf_string(b: &[u8], off: &mut usize) -> Option<String> {
    let len = read_7bit_int(b, off)?;
    if *off + len > b.len() || len > 500_000 {
        return None;
    }
    let s = std::str::from_utf8(&b[*off..*off + len]).ok()?.to_string();
    *off += len;
    Some(s)
}

fn read_i32(b: &[u8], off: &mut usize) -> Option<i32> {
    if *off + 4 > b.len() {
        return None;
    }
    let v = i32::from_le_bytes(b[*off..*off + 4].try_into().ok()?);
    *off += 4;
    Some(v)
}

/// Analyse un flux .NET NRBF et en extrait toutes les propriétés primitives nommées.
pub fn parse_nrbf(b: &[u8]) -> Option<Vec<NrbfProperty>> {
    if !is_nrbf(b) {
        return None;
    }

    let mut off = 17; // Saute SerializationHeaderRecord
    let mut properties = Vec::new();

    while off < b.len() {
        let saved_off = off;
        let record_type = b[off];
        off += 1;

        match record_type {
            // 0x0B: MessageEnd
            0x0B => break,

            // 0x0C: BinaryLibrary
            0x0C => {
                let _lib_id = read_i32(b, &mut off)?;
                let _lib_name = read_nrbf_string(b, &mut off)?;
            }

            // 0x04: SystemClassWithMembersAndTypes ou 0x05: ClassWithMembersAndTypes
            0x04 | 0x05 => {
                let _object_id = read_i32(b, &mut off)?;
                let _class_name = read_nrbf_string(b, &mut off)?;
                let member_count = read_i32(b, &mut off)? as usize;

                if member_count > 10_000 {
                    break;
                }

                // Noms des membres
                let mut member_names = Vec::with_capacity(member_count);
                for _ in 0..member_count {
                    member_names.push(read_nrbf_string(b, &mut off)?);
                }

                // Types binaires (BinaryTypeEnum)
                if off + member_count > b.len() {
                    break;
                }
                let mut binary_types = Vec::with_capacity(member_count);
                for _ in 0..member_count {
                    binary_types.push(b[off]);
                    off += 1;
                }

                // Types primitifs et infos complémentaires
                let mut primitive_types = Vec::with_capacity(member_count);
                for &btype in &binary_types {
                    if btype == 0 {
                        // 0 = Primitive
                        if off >= b.len() {
                            return Some(properties);
                        }
                        primitive_types.push(Some(b[off]));
                        off += 1;
                    } else if btype == 3 {
                        // 3 = SystemClass -> nom de classe
                        let _sys_class = read_nrbf_string(b, &mut off);
                        primitive_types.push(None);
                    } else if btype == 4 {
                        // 4 = Class -> nom de classe + libraryId
                        let _class = read_nrbf_string(b, &mut off);
                        let _lib_id = read_i32(b, &mut off);
                        primitive_types.push(None);
                    } else if btype == 7 {
                        // 7 = PrimitiveArray
                        if off < b.len() {
                            off += 1;
                        }
                        primitive_types.push(None);
                    } else {
                        primitive_types.push(None);
                    }
                }

                // LibraryId pour ClassWithMembersAndTypes (0x05)
                if record_type == 0x05 {
                    let _lib_id = read_i32(b, &mut off);
                }

                // Lecture séquentielle des valeurs des membres
                for (i, &btype) in binary_types.iter().enumerate() {
                    let name = member_names.get(i).cloned().unwrap_or_else(|| format!("field_{i}"));
                    if btype == 0 {
                        // Valeur primitive
                        let ptype = primitive_types.get(i).copied().flatten().unwrap_or(0);
                        match ptype {
                            // 1 = Boolean (1 octet)
                            1 => {
                                if off < b.len() {
                                    let val_offset = off;
                                    let v = b[off] != 0;
                                    off += 1;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "boolean".into(),
                                        value: Value::Bool(v),
                                        val_offset,
                                        val_size: 1,
                                        prop_type: NrbfType::Bool,
                                    });
                                }
                            }
                            // 2 = Byte (1 octet)
                            2 => {
                                if off < b.len() {
                                    let val_offset = off;
                                    let v = b[off];
                                    off += 1;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 1,
                                        prop_type: NrbfType::Byte,
                                    });
                                }
                            }
                            // 6 = Int16 (2 octets)
                            6 => {
                                if off + 2 <= b.len() {
                                    let val_offset = off;
                                    let v = i16::from_le_bytes(b[off..off + 2].try_into().unwrap());
                                    off += 2;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 2,
                                        prop_type: NrbfType::Int16,
                                    });
                                }
                            }
                            // 7 = UInt16 (2 octets)
                            7 => {
                                if off + 2 <= b.len() {
                                    let val_offset = off;
                                    let v = u16::from_le_bytes(b[off..off + 2].try_into().unwrap());
                                    off += 2;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 2,
                                        prop_type: NrbfType::UInt16,
                                    });
                                }
                            }
                            // 8 = Int32 (4 octets)
                            8 => {
                                if off + 4 <= b.len() {
                                    let val_offset = off;
                                    let v = i32::from_le_bytes(b[off..off + 4].try_into().unwrap());
                                    off += 4;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 4,
                                        prop_type: NrbfType::Int32,
                                    });
                                }
                            }
                            // 15 = UInt32 (4 octets)
                            15 => {
                                if off + 4 <= b.len() {
                                    let val_offset = off;
                                    let v = u32::from_le_bytes(b[off..off + 4].try_into().unwrap());
                                    off += 4;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 4,
                                        prop_type: NrbfType::UInt32,
                                    });
                                }
                            }
                            // 9 = Int64 (8 octets)
                            9 => {
                                if off + 8 <= b.len() {
                                    let val_offset = off;
                                    let v = i64::from_le_bytes(b[off..off + 8].try_into().unwrap());
                                    off += 8;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 8,
                                        prop_type: NrbfType::Int64,
                                    });
                                }
                            }
                            // 10 = UInt64 (8 octets)
                            10 => {
                                if off + 8 <= b.len() {
                                    let val_offset = off;
                                    let v = u64::from_le_bytes(b[off..off + 8].try_into().unwrap());
                                    off += 8;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 8,
                                        prop_type: NrbfType::UInt64,
                                    });
                                }
                            }
                            // 11 = Single / Float (4 octets)
                            11 => {
                                if off + 4 <= b.len() {
                                    let val_offset = off;
                                    let v = f32::from_le_bytes(b[off..off + 4].try_into().unwrap());
                                    off += 4;
                                    if let Some(n) = serde_json::Number::from_f64(v as f64) {
                                        properties.push(NrbfProperty {
                                            name,
                                            kind: "number".into(),
                                            value: Value::Number(n),
                                            val_offset,
                                            val_size: 4,
                                            prop_type: NrbfType::Single,
                                        });
                                    }
                                }
                            }
                            // 12 = Double (8 octets)
                            12 => {
                                if off + 8 <= b.len() {
                                    let val_offset = off;
                                    let v = f64::from_le_bytes(b[off..off + 8].try_into().unwrap());
                                    off += 8;
                                    if let Some(n) = serde_json::Number::from_f64(v) {
                                        properties.push(NrbfProperty {
                                            name,
                                            kind: "number".into(),
                                            value: Value::Number(n),
                                            val_offset,
                                            val_size: 8,
                                            prop_type: NrbfType::Double,
                                        });
                                    }
                                }
                            }
                            // 14 = DateTime (8 octets)
                            14 => {
                                if off + 8 <= b.len() {
                                    let val_offset = off;
                                    let v = u64::from_le_bytes(b[off..off + 8].try_into().unwrap());
                                    off += 8;
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "number".into(),
                                        value: json!(v),
                                        val_offset,
                                        val_size: 8,
                                        prop_type: NrbfType::UInt64,
                                    });
                                }
                            }
                            _ => {}
                        }
                    } else if btype == 1 {
                        // 1 = String : peut être BinaryObjectString (0x06), ObjectNull (0x0A) ou MemberReference (0x09)
                        if off < b.len() {
                            let str_record = b[off];
                            off += 1;
                            if str_record == 0x06 {
                                // BinaryObjectString
                                let _str_id = read_i32(b, &mut off);
                                let str_start = off;
                                if let Some(s) = read_nrbf_string(b, &mut off) {
                                    properties.push(NrbfProperty {
                                        name,
                                        kind: "string".into(),
                                        value: Value::String(s),
                                        val_offset: str_start,
                                        val_size: off - str_start,
                                        prop_type: NrbfType::Str,
                                    });
                                }
                            } else if str_record == 0x09 {
                                // MemberReference -> idRef
                                let _id_ref = read_i32(b, &mut off);
                            }
                            // 0x0A = ObjectNull (rien à lire)
                        }
                    } else {
                        // Types imbriqués ou références : on vérifie s'il y a un record tag
                        if off < b.len() {
                            let sub_tag = b[off];
                            if sub_tag == 0x09 {
                                off += 5; // tag (1) + idRef (4)
                            } else if sub_tag == 0x0A {
                                off += 1; // ObjectNull
                            }
                        }
                    }
                }
            }

            // 0x06: BinaryObjectString
            0x06 => {
                let _id = read_i32(b, &mut off);
                let _s = read_nrbf_string(b, &mut off);
            }

            // 0x09: MemberReference
            0x09 => {
                let _id = read_i32(b, &mut off);
            }

            // 0x0A: ObjectNull
            0x0A => {}

            _ => {
                // Si record non reconnu ou fin de bloc exploitable, on termine proprement
                break;
            }
        }

        // Sécurité contre une boucle infinie
        if off <= saved_off {
            break;
        }
    }

    if properties.is_empty() {
        None
    } else {
        Some(properties)
    }
}

/// Convertit les propriétés NRBF en liste de `Field` pour l'interface de SaveVault.
pub fn nrbf_to_fields(props: &[NrbfProperty]) -> Vec<Field> {
    props
        .iter()
        .map(|p| Field {
            path: vec![p.name.clone()],
            kind: p.kind.clone(),
            value: p.value.clone(),
        })
        .collect()
}

/// Applique les modifications de variables sur le tampon binaire NRBF original.
pub fn apply_nrbf_changes(raw: &mut [u8], props: &[NrbfProperty], changes: &[FieldChange]) -> Result<()> {
    for ch in changes {
        let prop_name = ch.path.first().ok_or_else(|| AppError::Msg("Nom de variable NRBF manquant.".into()))?;
        let prop = props
            .iter()
            .find(|p| &p.name == prop_name)
            .ok_or_else(|| AppError::Msg(format!("Propriété .NET NRBF « {prop_name} » introuvable.")))?;

        match prop.prop_type {
            NrbfType::Bool => {
                let b = ch
                    .value
                    .as_bool()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un booléen.")))?;
                if prop.val_offset < raw.len() {
                    raw[prop.val_offset] = if b { 1 } else { 0 };
                }
            }
            NrbfType::Byte => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un nombre entier (0-255).")))? as u8;
                if prop.val_offset < raw.len() {
                    raw[prop.val_offset] = n;
                }
            }
            NrbfType::Int16 => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un entier 16 bits.")))? as i16;
                let end = prop.val_offset + 2;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            NrbfType::UInt16 => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un entier 16 bits.")))? as u16;
                let end = prop.val_offset + 2;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            NrbfType::Int32 => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un entier 32 bits.")))? as i32;
                let end = prop.val_offset + 4;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            NrbfType::UInt32 => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un entier 32 bits.")))? as u32;
                let end = prop.val_offset + 4;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            NrbfType::Int64 => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un entier 64 bits.")))?;
                let end = prop.val_offset + 8;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            NrbfType::UInt64 => {
                let n = ch
                    .value
                    .as_u64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un entier 64 bits.")))?;
                let end = prop.val_offset + 8;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            NrbfType::Single => {
                let f = ch
                    .value
                    .as_f64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un nombre décimal.")))? as f32;
                let end = prop.val_offset + 4;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&f.to_le_bytes());
                }
            }
            NrbfType::Double => {
                let f = ch
                    .value
                    .as_f64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un nombre décimal.")))?;
                let end = prop.val_offset + 8;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&f.to_le_bytes());
                }
            }
            NrbfType::Str => {
                // Modification des chaînes si même longueur
                let s = ch
                    .value
                    .as_str()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend une chaîne de caractères.")))?;
                let s_bytes = s.as_bytes();
                let mut temp_off = prop.val_offset;
                if let Some(old_len) = read_7bit_int(raw, &mut temp_off) {
                    if old_len == s_bytes.len() && temp_off + old_len <= raw.len() {
                        raw[temp_off..temp_off + old_len].copy_from_slice(s_bytes);
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_7bit(buf: &mut Vec<u8>, mut val: usize) {
        loop {
            let mut byte = (val & 0x7F) as u8;
            val >>= 7;
            if val != 0 {
                byte |= 0x80;
            }
            buf.push(byte);
            if val == 0 {
                break;
            }
        }
    }

    fn write_str(buf: &mut Vec<u8>, s: &str) {
        write_7bit(buf, s.len());
        buf.extend_from_slice(s.as_bytes());
    }

    fn build_test_nrbf() -> Vec<u8> {
        let mut buf = Vec::new();
        // 1. SerializationHeaderRecord (17 octets)
        buf.push(0x00);
        buf.extend_from_slice(&1i32.to_le_bytes()); // rootId = 1
        buf.extend_from_slice(&(-1i32).to_le_bytes()); // headerId = -1
        buf.extend_from_slice(&1i32.to_le_bytes()); // majorVersion = 1
        buf.extend_from_slice(&0i32.to_le_bytes()); // minorVersion = 0

        // 2. BinaryLibrary (0x0C)
        buf.push(0x0C);
        buf.extend_from_slice(&2i32.to_le_bytes()); // libraryId = 2
        write_str(&mut buf, "Assembly-CSharp, Version=0.0.0.0");

        // 3. ClassWithMembersAndTypes (0x05)
        buf.push(0x05);
        buf.extend_from_slice(&1i32.to_le_bytes()); // objectId = 1
        write_str(&mut buf, "GameSaveData");
        buf.extend_from_slice(&3i32.to_le_bytes()); // memberCount = 3

        // Noms des membres
        write_str(&mut buf, "gold");
        write_str(&mut buf, "supplies");
        write_str(&mut buf, "isKingAlive");

        // BinaryTypes (0 = Primitive)
        buf.push(0); // gold
        buf.push(0); // supplies
        buf.push(0); // isKingAlive

        // PrimitiveTypes (8 = Int32, 1 = Boolean)
        buf.push(8); // Int32
        buf.push(8); // Int32
        buf.push(1); // Boolean

        // LibraryId
        buf.extend_from_slice(&2i32.to_le_bytes());

        // Valeurs
        buf.extend_from_slice(&150i32.to_le_bytes()); // gold = 150
        buf.extend_from_slice(&80i32.to_le_bytes()); // supplies = 80
        buf.push(1); // isKingAlive = true

        // 4. MessageEnd (0x0B)
        buf.push(0x0B);

        buf
    }

    #[test]
    fn parse_and_modify_nrbf() {
        let mut data = build_test_nrbf();
        assert!(is_nrbf(&data));

        let props = parse_nrbf(&data).expect("parsing NRBF");
        assert_eq!(props.len(), 3);
        assert_eq!(props[0].name, "gold");
        assert_eq!(props[0].value, json!(150));
        assert_eq!(props[1].name, "supplies");
        assert_eq!(props[1].value, json!(80));
        assert_eq!(props[2].name, "isKingAlive");
        assert_eq!(props[2].value, json!(true));

        // Modifier les valeurs
        let changes = vec![
            FieldChange {
                path: vec!["gold".into()],
                value: json!(999999),
            },
            FieldChange {
                path: vec!["supplies".into()],
                value: json!(5000),
            },
            FieldChange {
                path: vec!["isKingAlive".into()],
                value: json!(false),
            },
        ];

        apply_nrbf_changes(&mut data, &props, &changes).expect("application des changements");

        let re_props = parse_nrbf(&data).expect("re-parsing NRBF");
        assert_eq!(re_props[0].value, json!(999999));
        assert_eq!(re_props[1].value, json!(5000));
        assert_eq!(re_props[2].value, json!(false));
    }
}
