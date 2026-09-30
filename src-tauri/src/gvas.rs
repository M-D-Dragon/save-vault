//! Analyseur et modificateur de sauvegardes Unreal Engine (format GVAS / .sav).
//! Détecte l'en-tête "GVAS", extrait les propriétés scalaires (Int, Float, Bool, Str)
//! et permet la modification sûre en place des octets sans altérer la structure.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use serde_json::{json, Value};

pub const GVAS_MAGIC: &[u8; 4] = b"GVAS";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GvasType {
    Int32,
    Int64,
    Float32,
    Float64,
    Bool,
    Str,
}

#[derive(Debug, Clone)]
pub struct GvasProperty {
    pub name: String,
    pub kind: String, // "number" | "string" | "boolean"
    pub value: Value,
    pub val_offset: usize,
    pub val_size: usize,
    pub prop_type: GvasType,
}

#[derive(Debug, Clone, Default)]
pub struct GvasMeta {
    pub save_game_version: u32,
    pub package_version: u32,
    pub engine_version: String,
    pub save_class: String,
}

fn read_i32(b: &[u8], off: &mut usize) -> Option<i32> {
    if *off + 4 > b.len() {
        return None;
    }
    let v = i32::from_le_bytes(b[*off..*off + 4].try_into().ok()?);
    *off += 4;
    Some(v)
}

fn read_u32(b: &[u8], off: &mut usize) -> Option<u32> {
    if *off + 4 > b.len() {
        return None;
    }
    let v = u32::from_le_bytes(b[*off..*off + 4].try_into().ok()?);
    *off += 4;
    Some(v)
}

fn read_u64(b: &[u8], off: &mut usize) -> Option<u64> {
    if *off + 8 > b.len() {
        return None;
    }
    let v = u64::from_le_bytes(b[*off..*off + 8].try_into().ok()?);
    *off += 8;
    Some(v)
}

fn read_fstring(b: &[u8], off: &mut usize) -> Option<String> {
    let len = read_i32(b, off)?;
    if len == 0 {
        return Some(String::new());
    }
    if len > 0 {
        let ulen = len as usize;
        if *off + ulen > b.len() || ulen > 500_000 {
            return None;
        }
        let slice = &b[*off..*off + ulen];
        *off += ulen;
        let str_bytes = if slice.ends_with(&[0]) {
            &slice[..ulen - 1]
        } else {
            slice
        };
        Some(String::from_utf8_lossy(str_bytes).to_string())
    } else {
        let ulen = ((-len) as usize) * 2;
        if *off + ulen > b.len() || ulen > 1_000_000 {
            return None;
        }
        let slice = &b[*off..*off + ulen];
        *off += ulen;
        let u16_chars: Vec<u16> = slice
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&c| c != 0)
            .collect();
        Some(String::from_utf16_lossy(&u16_chars))
    }
}

/// Tente de vérifier si les données commencent par le magic Unreal Engine "GVAS".
pub fn is_gvas(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && &bytes[0..4] == GVAS_MAGIC
}

/// Analyse une sauvegarde GVAS et en extrait les métadonnées et la liste des propriétés reconnues.
pub fn parse_gvas(bytes: &[u8]) -> Option<(Vec<GvasProperty>, GvasMeta)> {
    if !is_gvas(bytes) {
        return None;
    }

    let mut off = 4;
    let mut meta = GvasMeta::default();

    meta.save_game_version = read_u32(bytes, &mut off)?;
    meta.package_version = read_u32(bytes, &mut off)?;

    if off + 10 <= bytes.len() {
        let major = u16::from_le_bytes(bytes[off..off + 2].try_into().ok()?);
        off += 2;
        let minor = u16::from_le_bytes(bytes[off..off + 2].try_into().ok()?);
        off += 2;
        let patch = u16::from_le_bytes(bytes[off..off + 2].try_into().ok()?);
        off += 2;
        let build = read_u32(bytes, &mut off)?;
        let branch = read_fstring(bytes, &mut off).unwrap_or_default();
        meta.engine_version = format!("{major}.{minor}.{patch}-{build} {branch}").trim().to_string();
    }

    // Versions personnalisées (Custom Versions)
    if off + 8 <= bytes.len() {
        let _custom_ver_format = read_u32(bytes, &mut off)?;
        if let Some(count) = read_u32(bytes, &mut off) {
            let skip_len = (count as usize) * 20; // 16 octets GUID + 4 octets version
            if off + skip_len <= bytes.len() {
                off += skip_len;
            }
        }
    }

    // Nom de la classe de sauvegarde
    if let Some(cls) = read_fstring(bytes, &mut off) {
        meta.save_class = cls;
    }

    let mut properties = Vec::new();
    let max_search_off = bytes.len();

    // Parcours séquentiel des propriétés jusqu'à "None" ou fin de flux
    while off + 8 < max_search_off {
        let saved_off = off;
        let Some(name) = read_fstring(bytes, &mut off) else {
            break;
        };

        if name.is_empty() {
            break;
        }

        if name == "None" {
            // "None" marque la fin de la liste des propriétés
            break;
        }

        let Some(prop_type) = read_fstring(bytes, &mut off) else {
            break;
        };

        // Taille de la valeur
        let Some(size_u64) = read_u64(bytes, &mut off) else {
            break;
        };
        let size = size_u64 as usize;

        // Index de tableau
        if read_u32(bytes, &mut off).is_none() {
            break;
        }

        // Lecture des propriétés selon le type Unreal
        match prop_type.as_str() {
            "BoolProperty" => {
                // BoolProperty stocke sa valeur (1 octet) directement dans l'en-tête du tag
                if off + 2 <= bytes.len() {
                    let val_offset = off;
                    let val_byte = bytes[off];
                    let bool_val = val_byte != 0;
                    off += 1; // valeur booléenne
                    off += 1; // terminateur / séparateur 0x00
                    properties.push(GvasProperty {
                        name,
                        kind: "boolean".into(),
                        value: Value::Bool(bool_val),
                        val_offset,
                        val_size: 1,
                        prop_type: GvasType::Bool,
                    });
                } else {
                    break;
                }
            }
            "IntProperty" => {
                if off + 1 <= bytes.len() {
                    off += 1; // séparateur 0x00
                    if off + 4 <= bytes.len() {
                        let val_offset = off;
                        let val = i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
                        off += 4;
                        properties.push(GvasProperty {
                            name,
                            kind: "number".into(),
                            value: json!(val),
                            val_offset,
                            val_size: 4,
                            prop_type: GvasType::Int32,
                        });
                    }
                }
            }
            "Int64Property" => {
                if off + 1 <= bytes.len() {
                    off += 1; // séparateur 0x00
                    if off + 8 <= bytes.len() {
                        let val_offset = off;
                        let val = i64::from_le_bytes(bytes[off..off + 8].try_into().unwrap());
                        off += 8;
                        properties.push(GvasProperty {
                            name,
                            kind: "number".into(),
                            value: json!(val),
                            val_offset,
                            val_size: 8,
                            prop_type: GvasType::Int64,
                        });
                    }
                }
            }
            "FloatProperty" => {
                if off + 1 <= bytes.len() {
                    off += 1; // séparateur 0x00
                    if off + 4 <= bytes.len() {
                        let val_offset = off;
                        let val = f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
                        off += 4;
                        if let Some(n) = serde_json::Number::from_f64(val as f64) {
                            properties.push(GvasProperty {
                                name,
                                kind: "number".into(),
                                value: Value::Number(n),
                                val_offset,
                                val_size: 4,
                                prop_type: GvasType::Float32,
                            });
                        }
                    }
                }
            }
            "DoubleProperty" => {
                if off + 1 <= bytes.len() {
                    off += 1; // séparateur 0x00
                    if off + 8 <= bytes.len() {
                        let val_offset = off;
                        let val = f64::from_le_bytes(bytes[off..off + 8].try_into().unwrap());
                        off += 8;
                        if let Some(n) = serde_json::Number::from_f64(val) {
                            properties.push(GvasProperty {
                                name,
                                kind: "number".into(),
                                value: Value::Number(n),
                                val_offset,
                                val_size: 8,
                                prop_type: GvasType::Float64,
                            });
                        }
                    }
                }
            }
            "StrProperty" | "NameProperty" => {
                if off + 1 <= bytes.len() {
                    off += 1; // séparateur 0x00
                    let str_start = off;
                    if let Some(s) = read_fstring(bytes, &mut off) {
                        properties.push(GvasProperty {
                            name,
                            kind: "string".into(),
                            value: Value::String(s),
                            val_offset: str_start,
                            val_size: off - str_start,
                            prop_type: GvasType::Str,
                        });
                    }
                }
            }
            "ByteProperty" => {
                if let Some(enum_name) = read_fstring(bytes, &mut off) {
                    if off + 1 <= bytes.len() {
                        off += 1; // séparateur 0x00
                        if enum_name == "None" && off + 1 <= bytes.len() {
                            let val_offset = off;
                            let val = bytes[off];
                            off += 1;
                            properties.push(GvasProperty {
                                name,
                                kind: "number".into(),
                                value: json!(val),
                                val_offset,
                                val_size: 1,
                                prop_type: GvasType::Int32,
                            });
                        } else if off + size <= bytes.len() {
                            off += size;
                        }
                    }
                }
            }
            "StructProperty" => {
                // Métadonnées du StructProperty : nom du struct et GUID
                let _struct_type = read_fstring(bytes, &mut off);
                if off + 16 <= bytes.len() {
                    off += 16; // GUID
                }
                if off + 1 <= bytes.len() {
                    off += 1; // séparateur 0x00
                }
                // Si la taille est raisonnable, sautons le corps du struct pour continuer
                if off + size <= bytes.len() {
                    off += size;
                } else {
                    break;
                }
            }
            _ => {
                // Type complexe ou inconnu (Array, Map, Set, Object...)
                // On saute la taille indiquée pour reprendre la propriété suivante
                if off + 1 <= bytes.len() {
                    off += 1; // séparateur
                }
                if off + size <= bytes.len() {
                    off += size;
                } else {
                    break;
                }
            }
        }

        // Sécurité contre une boucle infinie
        if off <= saved_off {
            break;
        }
    }

    Some((properties, meta))
}

/// Convertit les propriétés GVAS en liste de `Field` pour l'interface SaveVault.
pub fn gvas_to_fields(props: &[GvasProperty]) -> Vec<Field> {
    props
        .iter()
        .map(|p| Field {
            path: vec![p.name.clone()],
            kind: p.kind.clone(),
            value: p.value.clone(),
        })
        .collect()
}

/// Applique les modifications de champs sur le tampon binaire d'origine.
/// Les propriétés scalaires (Int, Float, Bool) sont écrites exactement à leurs adresses d'origine.
pub fn apply_gvas_changes(raw: &mut [u8], props: &[GvasProperty], changes: &[FieldChange]) -> Result<()> {
    for ch in changes {
        let prop_name = ch.path.first().ok_or_else(|| AppError::Msg("Nom de variable GVAS manquant.".into()))?;
        let prop = props
            .iter()
            .find(|p| &p.name == prop_name)
            .ok_or_else(|| AppError::Msg(format!("Propriété Unreal « {prop_name} » introuvable.")))?;

        match prop.prop_type {
            GvasType::Bool => {
                let b = ch
                    .value
                    .as_bool()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un booléen.")))?;
                if prop.val_offset < raw.len() {
                    raw[prop.val_offset] = if b { 1 } else { 0 };
                }
            }
            GvasType::Int32 => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un nombre entier.")))? as i32;
                let end = prop.val_offset + 4;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            GvasType::Int64 => {
                let n = ch
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un entier 64-bit.")))?;
                let end = prop.val_offset + 8;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&n.to_le_bytes());
                }
            }
            GvasType::Float32 => {
                let f = ch
                    .value
                    .as_f64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un nombre décimal.")))? as f32;
                let end = prop.val_offset + 4;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&f.to_le_bytes());
                }
            }
            GvasType::Float64 => {
                let f = ch
                    .value
                    .as_f64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un nombre décimal.")))?;
                let end = prop.val_offset + 8;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&f.to_le_bytes());
                }
            }
            GvasType::Str => {
                return msg("La modification des chaînes de longueur variable dans GVAS n'est pas encore supportée.");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_test_gvas() -> Vec<u8> {
        let mut buf = Vec::new();
        // Magic
        buf.extend_from_slice(GVAS_MAGIC);
        // SaveGameVersion = 3, PackageVersion = 522
        buf.extend_from_slice(&3u32.to_le_bytes());
        buf.extend_from_slice(&522u32.to_le_bytes());
        // Engine version: 5.1.0-0 ++UE5+Release-5.1
        buf.extend_from_slice(&5u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        // Branch string: "Release\0"
        let branch = b"Release\0";
        buf.extend_from_slice(&(branch.len() as i32).to_le_bytes());
        buf.extend_from_slice(branch);
        // Custom versions count = 0
        buf.extend_from_slice(&0u32.to_le_bytes()); // format
        buf.extend_from_slice(&0u32.to_le_bytes()); // count
        // SaveClass: "/Script/Game.SaveState\0"
        let cls = b"/Script/Game.SaveState\0";
        buf.extend_from_slice(&(cls.len() as i32).to_le_bytes());
        buf.extend_from_slice(cls);

        // Prop 1: "Gold" (IntProperty)
        let p1_name = b"Gold\0";
        buf.extend_from_slice(&(p1_name.len() as i32).to_le_bytes());
        buf.extend_from_slice(p1_name);
        let p1_type = b"IntProperty\0";
        buf.extend_from_slice(&(p1_type.len() as i32).to_le_bytes());
        buf.extend_from_slice(p1_type);
        buf.extend_from_slice(&4u64.to_le_bytes()); // size = 4
        buf.extend_from_slice(&0u32.to_le_bytes()); // index = 0
        buf.push(0x00); // separator
        buf.extend_from_slice(&1500i32.to_le_bytes()); // val = 1500

        // Prop 2: "IsHardcore" (BoolProperty)
        let p2_name = b"IsHardcore\0";
        buf.extend_from_slice(&(p2_name.len() as i32).to_le_bytes());
        buf.extend_from_slice(p2_name);
        let p2_type = b"BoolProperty\0";
        buf.extend_from_slice(&(p2_type.len() as i32).to_le_bytes());
        buf.extend_from_slice(p2_type);
        buf.extend_from_slice(&0u64.to_le_bytes()); // size = 0
        buf.extend_from_slice(&0u32.to_le_bytes()); // index = 0
        buf.push(0x00); // bool value = false
        buf.push(0x00); // separator

        // Terminator: "None\0"
        let term = b"None\0";
        buf.extend_from_slice(&(term.len() as i32).to_le_bytes());
        buf.extend_from_slice(term);

        buf
    }

    #[test]
    fn parse_and_modify_gvas() {
        let mut data = build_test_gvas();
        assert!(is_gvas(&data));

        let (props, meta) = parse_gvas(&data).expect("parsing GVAS");
        assert_eq!(meta.save_game_version, 3);
        assert_eq!(props.len(), 2);

        assert_eq!(props[0].name, "Gold");
        assert_eq!(props[0].value, json!(1500));
        assert_eq!(props[1].name, "IsHardcore");
        assert_eq!(props[1].value, json!(false));

        // Modifier les valeurs
        let changes = vec![
            FieldChange {
                path: vec!["Gold".into()],
                value: json!(999999),
            },
            FieldChange {
                path: vec!["IsHardcore".into()],
                value: json!(true),
            },
        ];

        apply_gvas_changes(&mut data, &props, &changes).expect("application des changements");

        // Re-vérifier
        let (re_props, _) = parse_gvas(&data).expect("re-parsing");
        assert_eq!(re_props[0].value, json!(999999));
        assert_eq!(re_props[1].value, json!(true));
    }
}
