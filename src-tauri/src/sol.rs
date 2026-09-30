//! Analyseur et modificateur de sauvegardes Flash Local SharedObject (.sol / AMF0).
//! Très utilisé pour les jeux Flash et jeux web autonomes.
//! Détecte la signature [0x00, 0xBF] ... "TCSO", extrait les variables AMF0
//! (nombres f64, booléens, textes) et permet leur modification sûre.

use crate::editor::{Field, FieldChange};
use crate::error::{AppError, Result};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolType {
    Number,
    Bool,
    Str,
}

#[derive(Debug, Clone)]
pub struct SolProperty {
    pub name: String,
    pub kind: String, // "number" | "string" | "boolean"
    pub value: Value,
    pub val_offset: usize,
    pub val_size: usize,
    pub prop_type: SolType,
}

/// Vérifie si les octets commencent par la signature d'un fichier Flash .sol (TCSO).
pub fn is_sol(b: &[u8]) -> bool {
    b.len() >= 16 && b[0] == 0x00 && b[1] == 0xBF && &b[6..10] == b"TCSO"
}

fn read_u16_be(b: &[u8], off: &mut usize) -> Option<u16> {
    if *off + 2 > b.len() {
        return None;
    }
    let v = u16::from_be_bytes(b[*off..*off + 2].try_into().ok()?);
    *off += 2;
    Some(v)
}

fn read_sol_string(b: &[u8], off: &mut usize) -> Option<String> {
    let len = read_u16_be(b, off)? as usize;
    if *off + len > b.len() {
        return None;
    }
    let s = std::str::from_utf8(&b[*off..*off + len]).ok()?.to_string();
    *off += len;
    Some(s)
}

/// Analyse un fichier .sol et en extrait toutes les propriétés AMF0.
pub fn parse_sol(b: &[u8]) -> Option<Vec<SolProperty>> {
    if !is_sol(b) {
        return None;
    }

    let mut off = 16;
    // Nom du SharedObject
    let _lso_name = read_sol_string(b, &mut off)?;
    // Rembourrage (4 octets AMF version / padding)
    if off + 4 > b.len() {
        return None;
    }
    off += 4;

    let mut properties = Vec::new();

    while off < b.len() {
        let saved_off = off;
        let Some(name) = read_sol_string(b, &mut off) else {
            break;
        };

        if name.is_empty() {
            // Fin d'objet AMF0 (0x00 0x00 0x09)
            if off < b.len() && b[off] == 0x09 {
                break;
            }
        }

        if off >= b.len() {
            break;
        }

        let type_marker = b[off];
        off += 1;

        match type_marker {
            // 0x00 : Number (8 octets f64 Big-Endian)
            0x00 => {
                if off + 8 <= b.len() {
                    let val_offset = off;
                    let val = f64::from_be_bytes(b[off..off + 8].try_into().unwrap());
                    off += 8;
                    if let Some(n) = serde_json::Number::from_f64(val) {
                        properties.push(SolProperty {
                            name,
                            kind: "number".into(),
                            value: Value::Number(n),
                            val_offset,
                            val_size: 8,
                            prop_type: SolType::Number,
                        });
                    }
                }
            }
            // 0x01 : Boolean (1 octet)
            0x01 => {
                if off < b.len() {
                    let val_offset = off;
                    let val = b[off] != 0;
                    off += 1;
                    properties.push(SolProperty {
                        name,
                        kind: "boolean".into(),
                        value: Value::Bool(val),
                        val_offset,
                        val_size: 1,
                        prop_type: SolType::Bool,
                    });
                }
            }
            // 0x02 : String (2 octets u16 BE longueur + utf8)
            0x02 => {
                let str_start = off;
                if let Some(s) = read_sol_string(b, &mut off) {
                    properties.push(SolProperty {
                        name,
                        kind: "string".into(),
                        value: Value::String(s),
                        val_offset: str_start,
                        val_size: off - str_start,
                        prop_type: SolType::Str,
                    });
                }
            }
            // 0x06 : Undefined, 0x05 : Null
            0x05 | 0x06 => {
                properties.push(SolProperty {
                    name,
                    kind: "null".into(),
                    value: Value::Null,
                    val_offset: off,
                    val_size: 0,
                    prop_type: SolType::Str,
                });
            }
            _ => {
                // Type complexe ou inconnu : on s'arrête proprement
                break;
            }
        }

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

/// Convertit les propriétés .sol en champs pour l'interface de SaveVault.
pub fn sol_to_fields(props: &[SolProperty]) -> Vec<Field> {
    props
        .iter()
        .map(|p| Field {
            path: vec![p.name.clone()],
            kind: p.kind.clone(),
            value: p.value.clone(),
        })
        .collect()
}

/// Applique les modifications sur les données Flash .sol.
pub fn apply_sol_changes(raw: &mut [u8], props: &[SolProperty], changes: &[FieldChange]) -> Result<()> {
    for ch in changes {
        let prop_name = ch.path.first().ok_or_else(|| AppError::Msg("Nom de variable .sol manquant.".into()))?;
        let prop = props
            .iter()
            .find(|p| &p.name == prop_name)
            .ok_or_else(|| AppError::Msg(format!("Propriété Flash « {prop_name} » introuvable.")))?;

        match prop.prop_type {
            SolType::Number => {
                let f = ch
                    .value
                    .as_f64()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un nombre décimal.")))?;
                let end = prop.val_offset + 8;
                if end <= raw.len() {
                    raw[prop.val_offset..end].copy_from_slice(&f.to_be_bytes());
                }
            }
            SolType::Bool => {
                let b = ch
                    .value
                    .as_bool()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend un booléen.")))?;
                if prop.val_offset < raw.len() {
                    raw[prop.val_offset] = if b { 1 } else { 0 };
                }
            }
            SolType::Str => {
                // Modification des chaînes si même longueur
                let s = ch
                    .value
                    .as_str()
                    .ok_or_else(|| AppError::Msg(format!("« {prop_name} » attend une chaîne de caractères.")))?;
                let s_bytes = s.as_bytes();
                if prop.val_size == s_bytes.len() + 2 {
                    let str_data_off = prop.val_offset + 2;
                    if str_data_off + s_bytes.len() <= raw.len() {
                        raw[str_data_off..str_data_off + s_bytes.len()].copy_from_slice(s_bytes);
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
    use serde_json::json;

    fn build_test_sol() -> Vec<u8> {
        let mut buf = Vec::new();
        // Magic
        buf.extend_from_slice(&[0x00, 0xBF]);
        // File length (placeholder 64 bytes)
        buf.extend_from_slice(&64u32.to_be_bytes());
        // Tag TCSO
        buf.extend_from_slice(b"TCSO");
        // Padding
        buf.extend_from_slice(&[0x00, 0x04, 0x00, 0x00, 0x00, 0x00]);

        // LSO Name: "GameSave"
        let name = "GameSave";
        buf.extend_from_slice(&(name.len() as u16).to_be_bytes());
        buf.extend_from_slice(name.as_bytes());

        // 4 bytes padding
        buf.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);

        // Prop 1: "score" -> Number 5000.0
        let p1 = "score";
        buf.extend_from_slice(&(p1.len() as u16).to_be_bytes());
        buf.extend_from_slice(p1.as_bytes());
        buf.push(0x00); // Number type
        buf.extend_from_slice(&5000.0f64.to_be_bytes());

        // Prop 2: "unlocked" -> Boolean true
        let p2 = "unlocked";
        buf.extend_from_slice(&(p2.len() as u16).to_be_bytes());
        buf.extend_from_slice(p2.as_bytes());
        buf.push(0x01); // Boolean type
        buf.push(0x01); // true

        // End of object marker
        buf.extend_from_slice(&[0x00, 0x00, 0x09]);

        buf
    }

    #[test]
    fn parse_and_modify_sol() {
        let mut data = build_test_sol();
        assert!(is_sol(&data));

        let props = parse_sol(&data).expect("parsing SOL");
        assert_eq!(props.len(), 2);
        assert_eq!(props[0].name, "score");
        assert_eq!(props[0].value, json!(5000.0));
        assert_eq!(props[1].name, "unlocked");
        assert_eq!(props[1].value, json!(true));

        let changes = vec![
            FieldChange {
                path: vec!["score".into()],
                value: json!(99999.0),
            },
            FieldChange {
                path: vec!["unlocked".into()],
                value: json!(false),
            },
        ];

        apply_sol_changes(&mut data, &props, &changes).expect("application des changements");

        let re_props = parse_sol(&data).expect("re-parsing SOL");
        assert_eq!(re_props[0].value, json!(99999.0));
        assert_eq!(re_props[1].value, json!(false));
    }
}
