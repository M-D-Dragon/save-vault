//! Analyseur et éditeur complet du format **NBT (Named Binary Tag)** (Big-Endian)
//! utilisé par *Minecraft* (`level.dat`, `playerdata/*.dat`, `servers.dat`) et de nombreux mods/jeux.
//!
//! L'enveloppe GZip/Zlib éventuelle est retirée et remise automatiquement par `codec.rs`.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use serde_json::Value;

#[derive(Clone, Debug)]
pub enum NbtTag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List { elem_type: u8, items: Vec<NbtTag> },
    Compound(Vec<(String, NbtTag)>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

#[derive(Clone, Debug)]
pub struct NbtDoc {
    pub root_name: String,
    pub root: NbtTag,
}

impl NbtTag {
    fn tag_id(&self) -> u8 {
        match self {
            NbtTag::Byte(_) => 1,
            NbtTag::Short(_) => 2,
            NbtTag::Int(_) => 3,
            NbtTag::Long(_) => 4,
            NbtTag::Float(_) => 5,
            NbtTag::Double(_) => 6,
            NbtTag::ByteArray(_) => 7,
            NbtTag::String(_) => 8,
            NbtTag::List { .. } => 9,
            NbtTag::Compound(_) => 10,
            NbtTag::IntArray(_) => 11,
            NbtTag::LongArray(_) => 12,
        }
    }
}

pub fn is_nbt(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || bytes[0] != 0x0A {
        return false;
    }
    let name_len = u16::from_be_bytes([bytes[1], bytes[2]]) as usize;
    if 3 + name_len >= bytes.len() || name_len > 256 {
        return false;
    }
    if std::str::from_utf8(&bytes[3..3 + name_len]).is_err() {
        return false;
    }
    let next_tag = bytes[3 + name_len];
    next_tag <= 12
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn read_u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }

    fn read_i16(&mut self) -> Option<i16> {
        let s: [u8; 2] = self.b.get(self.pos..self.pos + 2)?.try_into().ok()?;
        self.pos += 2;
        Some(i16::from_be_bytes(s))
    }

    fn read_i32(&mut self) -> Option<i32> {
        let s: [u8; 4] = self.b.get(self.pos..self.pos + 4)?.try_into().ok()?;
        self.pos += 4;
        Some(i32::from_be_bytes(s))
    }

    fn read_i64(&mut self) -> Option<i64> {
        let s: [u8; 8] = self.b.get(self.pos..self.pos + 8)?.try_into().ok()?;
        self.pos += 8;
        Some(i64::from_be_bytes(s))
    }

    fn read_str(&mut self) -> Option<String> {
        let len = self.read_i16()?;
        if len < 0 {
            return None;
        }
        let n = len as usize;
        let slice = self.b.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(String::from_utf8_lossy(slice).into_owned())
    }

    fn read_payload(&mut self, tag_id: u8, depth: usize) -> Option<NbtTag> {
        if depth > 64 {
            return None;
        }
        match tag_id {
            1 => Some(NbtTag::Byte(self.read_u8()? as i8)),
            2 => Some(NbtTag::Short(self.read_i16()?)),
            3 => Some(NbtTag::Int(self.read_i32()?)),
            4 => Some(NbtTag::Long(self.read_i64()?)),
            5 => Some(NbtTag::Float(f32::from_bits(self.read_i32()? as u32))),
            6 => Some(NbtTag::Double(f64::from_bits(self.read_i64()? as u64))),
            7 => {
                let len = self.read_i32()?;
                if len < 0 || len as usize > 4_000_000 {
                    return None;
                }
                let slice = self.b.get(self.pos..self.pos + len as usize)?;
                self.pos += len as usize;
                Some(NbtTag::ByteArray(slice.iter().map(|&x| x as i8).collect()))
            }
            8 => Some(NbtTag::String(self.read_str()?)),
            9 => {
                let elem_type = self.read_u8()?;
                let len = self.read_i32()?;
                if len < 0 || len as usize > 200_000 || elem_type > 12 {
                    return None;
                }
                let mut items = Vec::with_capacity((len as usize).min(4096));
                for _ in 0..len {
                    if elem_type == 0 {
                        return None;
                    }
                    items.push(self.read_payload(elem_type, depth + 1)?);
                }
                Some(NbtTag::List { elem_type, items })
            }
            10 => {
                let mut entries = Vec::new();
                for _ in 0..200_000 {
                    let tid = self.read_u8()?;
                    if tid == 0 {
                        return Some(NbtTag::Compound(entries));
                    }
                    if tid > 12 {
                        return None;
                    }
                    let name = self.read_str()?;
                    let val = self.read_payload(tid, depth + 1)?;
                    entries.push((name, val));
                }
                None
            }
            11 => {
                let len = self.read_i32()?;
                if len < 0 || len as usize > 1_000_000 {
                    return None;
                }
                let mut arr = Vec::with_capacity((len as usize).min(4096));
                for _ in 0..len {
                    arr.push(self.read_i32()?);
                }
                Some(NbtTag::IntArray(arr))
            }
            12 => {
                let len = self.read_i32()?;
                if len < 0 || len as usize > 1_000_000 {
                    return None;
                }
                let mut arr = Vec::with_capacity((len as usize).min(4096));
                for _ in 0..len {
                    arr.push(self.read_i64()?);
                }
                Some(NbtTag::LongArray(arr))
            }
            _ => None,
        }
    }
}

pub fn parse_nbt(bytes: &[u8]) -> Option<NbtDoc> {
    if !is_nbt(bytes) {
        return None;
    }
    let mut r = Reader { b: bytes, pos: 1 };
    let root_name = r.read_str()?;
    let root = r.read_payload(10, 0)?;
    if r.pos != bytes.len() {
        return None;
    }
    Some(NbtDoc { root_name, root })
}

fn write_str(out: &mut Vec<u8>, s: &str) -> Result<()> {
    let b = s.as_bytes();
    let len = u16::try_from(b.len()).map_err(|_| AppError::Msg("Chaîne NBT trop longue.".into()))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(b);
    Ok(())
}

fn write_payload(out: &mut Vec<u8>, tag: &NbtTag) -> Result<()> {
    match tag {
        NbtTag::Byte(v) => out.push(*v as u8),
        NbtTag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Float(v) => out.extend_from_slice(&v.to_bits().to_be_bytes()),
        NbtTag::Double(v) => out.extend_from_slice(&v.to_bits().to_be_bytes()),
        NbtTag::ByteArray(arr) => {
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for &x in arr {
                out.push(x as u8);
            }
        }
        NbtTag::String(s) => write_str(out, s)?,
        NbtTag::List { elem_type, items } => {
            let tid = items.first().map_or(*elem_type, NbtTag::tag_id);
            out.push(tid);
            out.extend_from_slice(&(items.len() as i32).to_be_bytes());
            for item in items {
                write_payload(out, item)?;
            }
        }
        NbtTag::Compound(entries) => {
            for (name, val) in entries {
                out.push(val.tag_id());
                write_str(out, name)?;
                write_payload(out, val)?;
            }
            out.push(0); // TAG_End
        }
        NbtTag::IntArray(arr) => {
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for v in arr {
                out.extend_from_slice(&v.to_be_bytes());
            }
        }
        NbtTag::LongArray(arr) => {
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for v in arr {
                out.extend_from_slice(&v.to_be_bytes());
            }
        }
    }
    Ok(())
}

pub fn encode_nbt(doc: &NbtDoc) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.push(10);
    write_str(&mut out, &doc.root_name)?;
    write_payload(&mut out, &doc.root)?;
    Ok(out)
}

fn collect_fields(tag: &NbtTag, path: &mut Vec<String>, out: &mut Vec<Field>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    match tag {
        NbtTag::Byte(v) => out.push(Field { path: path.clone(), kind: "number".into(), value: Value::from(*v) }),
        NbtTag::Short(v) => out.push(Field { path: path.clone(), kind: "number".into(), value: Value::from(*v) }),
        NbtTag::Int(v) => out.push(Field { path: path.clone(), kind: "number".into(), value: Value::from(*v) }),
        NbtTag::Long(v) => out.push(Field { path: path.clone(), kind: "number".into(), value: Value::from(*v) }),
        NbtTag::Float(v) => out.push(Field {
            path: path.clone(),
            kind: "number".into(),
            value: serde_json::Number::from_f64(*v as f64).map(Value::Number).unwrap_or(Value::Null),
        }),
        NbtTag::Double(v) => out.push(Field {
            path: path.clone(),
            kind: "number".into(),
            value: serde_json::Number::from_f64(*v).map(Value::Number).unwrap_or(Value::Null),
        }),
        NbtTag::String(s) => out.push(Field { path: path.clone(), kind: "string".into(), value: Value::String(s.clone()) }),
        NbtTag::Compound(entries) => {
            for (k, v) in entries {
                path.push(k.clone());
                collect_fields(v, path, out, limit);
                path.pop();
            }
        }
        NbtTag::List { items, .. } => {
            for (i, item) in items.iter().enumerate() {
                path.push(format!("[{i}]"));
                collect_fields(item, path, out, limit);
                path.pop();
            }
        }
        NbtTag::ByteArray(_) | NbtTag::IntArray(_) | NbtTag::LongArray(_) => {}
    }
}

pub fn nbt_to_fields(doc: &NbtDoc, limit: usize) -> Vec<Field> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    if !doc.root_name.is_empty() {
        path.push(doc.root_name.clone());
    }
    collect_fields(&doc.root, &mut path, &mut out, limit);
    out
}

fn patch_tag<'a>(tag: &'a mut NbtTag, path: &[String], val: &Value) -> Result<()> {
    if path.is_empty() {
        match tag {
            NbtTag::Byte(cur) => {
                let n = val.as_i64().ok_or_else(|| AppError::Msg("Entier i8 attendu.".into()))?;
                *cur = i8::try_from(n).map_err(|_| AppError::Msg("Valeur i8 hors limites.".into()))?;
            }
            NbtTag::Short(cur) => {
                let n = val.as_i64().ok_or_else(|| AppError::Msg("Entier i16 attendu.".into()))?;
                *cur = i16::try_from(n).map_err(|_| AppError::Msg("Valeur i16 hors limites.".into()))?;
            }
            NbtTag::Int(cur) => {
                let n = val.as_i64().ok_or_else(|| AppError::Msg("Entier i32 attendu.".into()))?;
                *cur = i32::try_from(n).map_err(|_| AppError::Msg("Valeur i32 hors limites.".into()))?;
            }
            NbtTag::Long(cur) => {
                let n = val.as_i64().ok_or_else(|| AppError::Msg("Entier i64 attendu.".into()))?;
                *cur = n;
            }
            NbtTag::Float(cur) => {
                let f = val.as_f64().ok_or_else(|| AppError::Msg("Flottant attendu.".into()))?;
                if !f.is_finite() {
                    return msg("Flottant non fini refusé.");
                }
                *cur = f as f32;
            }
            NbtTag::Double(cur) => {
                let f = val.as_f64().ok_or_else(|| AppError::Msg("Flottant attendu.".into()))?;
                if !f.is_finite() {
                    return msg("Flottant non fini refusé.");
                }
                *cur = f;
            }
            NbtTag::String(cur) => {
                let s = val.as_str().ok_or_else(|| AppError::Msg("Chaîne attendue.".into()))?;
                *cur = s.to_string();
            }
            _ => return msg("Impossible de modifier ce conteneur NBT directement."),
        }
        return Ok(());
    }

    match tag {
        NbtTag::Compound(entries) => {
            let key = &path[0];
            let Some((_, child)) = entries.iter_mut().find(|(k, _)| k == key) else {
                return msg(&format!("Tag NBT introuvable : {key}"));
            };
            patch_tag(child, &path[1..], val)
        }
        NbtTag::List { items, .. } => {
            let idx_str = path[0].strip_prefix('[').and_then(|s| s.strip_suffix(']'));
            let idx: usize = idx_str
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| AppError::Msg("Indice de liste NBT invalide.".into()))?;
            let child = items.get_mut(idx).ok_or_else(|| AppError::Msg("Indice NBT hors limites.".into()))?;
            patch_tag(child, &path[1..], val)
        }
        _ => msg("Chemin NBT invalide."),
    }
}

pub fn apply_changes(doc: &mut NbtDoc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let prefix: &[String] = if doc.root_name.is_empty() { &[] } else { std::slice::from_ref(&doc.root_name) };
    for ch in changes {
        let rel = if !prefix.is_empty() && ch.path.first() == Some(&doc.root_name) {
            &ch.path[1..]
        } else {
            &ch.path[..]
        };
        patch_tag(&mut doc.root, rel, &ch.value)?;
    }
    encode_nbt(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nbt_minecraft_aller_retour() {
        let doc = NbtDoc {
            root_name: String::new(),
            root: NbtTag::Compound(vec![(
                "Data".into(),
                NbtTag::Compound(vec![
                    ("LevelName".into(), NbtTag::String("Mon Monde".into())),
                    ("GameType".into(), NbtTag::Int(0)),
                    ("allowCommands".into(), NbtTag::Byte(0)),
                    ("Health".into(), NbtTag::Float(20.0)),
                ]),
            )]),
        };
        let encoded = encode_nbt(&doc).unwrap();
        assert!(is_nbt(&encoded));
        let mut parsed = parse_nbt(&encoded).unwrap();
        let fields = nbt_to_fields(&parsed, 100);
        assert!(fields.iter().any(|f| f.path == ["Data", "LevelName"] && f.value == json!("Mon Monde")));

        let modified = apply_changes(
            &mut parsed,
            &[
                FieldChange { path: vec!["Data".into(), "GameType".into()], value: json!(1) },
                FieldChange { path: vec!["Data".into(), "allowCommands".into()], value: json!(1) },
                FieldChange { path: vec!["Data".into(), "LevelName".into()], value: json!("Survie+") },
            ],
        )
        .unwrap();

        let reparsed = parse_nbt(&modified).unwrap();
        let refields = nbt_to_fields(&reparsed, 100);
        assert!(refields.iter().any(|f| f.path == ["Data", "GameType"] && f.value == json!(1)));
        assert!(refields.iter().any(|f| f.path == ["Data", "allowCommands"] && f.value == json!(1)));
        assert!(refields.iter().any(|f| f.path == ["Data", "LevelName"] && f.value == json!("Survie+")));
    }
}
