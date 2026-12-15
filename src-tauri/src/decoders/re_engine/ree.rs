//! Analyseur et éditeur sur place pour les flux d'objets RE Engine (`via.reflection.TypeKind`) :
//! Dragon's Dogma 2, Monster Hunter Wilds, Monster Hunter Rise, Resident Evil 4 (2023),
//! Onimusha, Dead Rising Deluxe Remaster, Pragmata, Resident Evil Requiem, DMC5, etc.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde_json::Value;

use super::ree_names::NAMES;
use super::ree_names_more::MORE_NAMES;
use crate::editor::{Field, FieldChange};
use crate::error::{msg, Result};

/// MurmurHash3_x86_32 (identique à la table de hachage RE Engine).
pub fn murmur3(data: &[u8], seed: u32) -> u32 {
    super::super::common::murmur3(data, seed)
}

pub fn name_hash(name: &str) -> u32 {
    murmur3(name.as_bytes(), 0xFFFF_FFFF)
}

pub fn name(hash: u32) -> String {
    static N: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    let names = N.get_or_init(|| NAMES.iter().chain(MORE_NAMES).map(|n| (name_hash(n), *n)).collect());
    names.get(&hash).map_or_else(|| format!("#{hash:08x}"), |n| (*n).to_string())
}

pub const FILE_HEADER: usize = 16;
const ARRAY: i32 = -1;
const ENUM: i32 = 1;
const BOOL: i32 = 2;
const S8: i32 = 3;
const U8: i32 = 4;
const F32: i32 = 11;
const F64: i32 = 12;
const STRING: i32 = 0xF;
const STRUCT: i32 = 0x10;
const CLASS: i32 = 0x11;
const HIDDEN: i32 = -0x48;
const BIG_BYTES: usize = 4096;
const MAX_FIELDS: usize = 60_000;

#[derive(Clone, Copy, Debug)]
struct Leaf {
    at: usize,
    ty: i32,
    size: usize,
    key: u32,
}

impl Leaf {
    fn signed(&self) -> bool {
        matches!(self.ty, ENUM | 3 | 5 | 7 | 9)
    }
}

fn hidden_number(b: &[u8]) -> Option<(u64, u32)> {
    if b.len() != 16 || b[12..16] != [0; 4] {
        return None;
    }
    let enc = u64::from_le_bytes(b[..8].try_into().ok()?);
    let key = u32::from_le_bytes(b[8..12].try_into().ok()?);
    (key > 0xFFFF && key & 0xFF == 0xFF && enc % u64::from(key) == 0).then(|| (enc / u64::from(key), key))
}

fn unique_segment(used: &mut HashSet<String>, base: &str) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut i = 2usize;
    loop {
        let candidate = format!("{base}#{i}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        i += 1;
    }
}

fn f32_to_json(v: f32) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    serde_json::Number::from_f64((v as f64 * 1e6).round() / 1e6)
        .or_else(|| serde_json::Number::from_f64(v as f64))
        .map_or(Value::Null, Value::Number)
}

struct Reader<'a> {
    d: &'a [u8],
    pos: usize,
    base: usize,
    hidden: bool,
    fields: Vec<Field>,
    leaves: HashMap<Vec<String>, Leaf>,
    truncated: bool,
}

impl Reader<'_> {
    fn align(&mut self, n: usize) {
        if n > 1 {
            self.pos = (self.pos + n - 1) & !(n - 1);
        }
    }

    fn align_value(&mut self, size: usize) {
        if size > 1 {
            let at = self.pos + self.base;
            self.pos = ((at + size - 1) & !(size - 1)) - self.base;
        }
    }

    fn take(&mut self, n: usize) -> std::result::Result<&[u8], String> {
        let end = self.pos.checked_add(n).ok_or_else(|| "Fin de flux RE Engine inattendue".to_string())?;
        let b = self.d.get(self.pos..end).ok_or_else(|| "Fin de flux RE Engine inattendue".to_string())?;
        self.pos = end;
        Ok(b)
    }

    fn u32(&mut self) -> std::result::Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| "Lecture u32 impossible".to_string())?))
    }

    fn i32(&mut self) -> std::result::Result<i32, String> {
        Ok(self.u32()? as i32)
    }

    fn push_field(&mut self, path: Vec<String>, kind: &str, value: Value, leaf: Option<Leaf>) {
        if let Some(l) = leaf {
            self.leaves.insert(path.clone(), l);
        }
        if self.fields.len() < MAX_FIELDS {
            self.fields.push(Field {
                path,
                kind: kind.to_string(),
                value,
            });
        } else {
            self.truncated = true;
        }
    }

    fn number(&mut self, ty: i32, size: usize, path: Vec<String>) -> std::result::Result<(), String> {
        if !matches!(size, 1 | 2 | 4 | 8) {
            return Err(format!("Taille de valeur RE Engine inattendue : {size}"));
        }
        self.align_value(size);
        let at = self.pos;
        let b = self.take(size)?;
        let mut raw = [0u8; 8];
        raw[..size].copy_from_slice(b);
        let u = u64::from_le_bytes(raw);
        let leaf = Leaf { at, ty, size, key: 0 };
        let (kind, val, editable) = match ty {
            BOOL => ("boolean", Value::Bool(u != 0), u <= 1),
            F32 if size == 4 => ("number", f32_to_json(f32::from_bits(u as u32)), true),
            F64 if size == 8 => (
                "number",
                serde_json::Number::from_f64(f64::from_bits(u)).map_or(Value::Null, Value::Number),
                true,
            ),
            F32 | F64 => return Err("Taille flottante invalide".into()),
            STRUCT => return Err("Structure utilisée comme scalaire".into()),
            _ if leaf.signed() => {
                let shift = 64 - 8 * size as u32;
                ("number", Value::from(((u << shift) as i64) >> shift), true)
            }
            _ => ("number", Value::from(u), true),
        };
        self.push_field(path, kind, val, editable.then_some(leaf));
        Ok(())
    }

    fn string(&mut self, path: Vec<String>) -> std::result::Result<(), String> {
        self.align(4);
        let n = self.u32()? as usize;
        let bytes = self.take(n.saturating_mul(2))?;
        let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let text = String::from_utf16_lossy(&units).trim_end_matches('\0').to_string();
        self.push_field(path, "string", Value::String(text), None);
        Ok(())
    }

    fn sized(&mut self, ty: i32, size: usize, path: Vec<String>, depth: usize) -> std::result::Result<(), String> {
        match ty {
            STRUCT => {
                self.align_value(size.max(1));
                let at = self.pos;
                let hidden = self.hidden;
                let b = self.take(size)?;
                if let Some((v, key)) = hidden_number(b).filter(|_| hidden) {
                    self.push_field(path, "number", Value::from(v), Some(Leaf { at, ty: HIDDEN, size, key }));
                } else {
                    let hex = b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ");
                    self.push_field(path, "string", Value::String(hex), None);
                }
                Ok(())
            }
            ARRAY => self.array(path, depth + 1),
            _ => self.number(ty, size, path),
        }
    }

    fn value(&mut self, ty: i32, path: Vec<String>, depth: usize) -> std::result::Result<(), String> {
        if depth > 48 {
            return Err("Profondeur RE Engine excessive".into());
        }
        match ty {
            ARRAY => self.array(path, depth + 1),
            CLASS => self.class(path, depth + 1),
            STRING => self.string(path),
            0 => Err(format!("Type de champ inconnu à {:#x}", self.pos)),
            1..=0x10 => {
                self.align(4);
                let size = self.u32()? as usize;
                self.sized(ty, size, path, depth + 1)
            }
            _ => Err(format!("Type de champ invalide {ty} à {:#x}", self.pos)),
        }
    }

    fn array(&mut self, path: Vec<String>, depth: usize) -> std::result::Result<(), String> {
        self.align(4);
        let member = self.i32()?;
        let size = self.u32()? as usize;
        let len = self.u32()? as usize;
        let classes = self.i32()? == 1;
        if len > self.d.len() {
            return Err("Tableau RE Engine trop long".into());
        }
        if classes && self.d.get(self.pos..self.pos + 4) == Some(&[0xEE, 0xFF, 0xEE, 0xFF][..]) {
            self.pos += 4 + 4 * len;
        }
        if !classes && size == 1 && matches!(member, S8 | U8) && len > BIG_BYTES {
            self.take(len)?;
            self.align(4);
            self.push_field(path, "string", Value::String(format!("<{len} octets de données>")), None);
            return Ok(());
        }
        for i in 0..len {
            let mut p = path.clone();
            p.push(format!("[{i}]"));
            if classes {
                self.class(p, depth + 1)?;
            } else if member == STRING {
                self.string(p)?;
            } else {
                self.sized(member, size, p, depth + 1)?;
            }
        }
        self.align(4);
        Ok(())
    }

    fn class(&mut self, path: Vec<String>, depth: usize) -> std::result::Result<(), String> {
        if depth > 48 {
            return Err("Profondeur de classe RE Engine excessive".into());
        }
        let n = self.u32()? as usize;
        let _type_hash = self.u32()?;
        if n > 100_000 {
            return Err("Trop de champs dans la classe RE Engine".into());
        }
        let mut used = HashSet::new();
        for _ in 0..n {
            let h = self.u32()?;
            let ty = self.i32()?;
            let key = unique_segment(&mut used, &name(h));
            let mut p = path.clone();
            p.push(key);
            self.value(ty, p, depth + 1)?;
            self.align(4);
        }
        Ok(())
    }
}

pub fn looks(d: &[u8]) -> bool {
    let u = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap_or([0; 4])));
    d.len() >= 24 && matches!(u(4), Some(1..=4096)) && matches!(u(16).map(|t| t as i32), Some(-1..=0x11))
}

const PLAIN_DSSS: &[u8; 12] = b"DSSS\x02\0\0\0\0\0\0\0";
pub const PLAIN_DSSS_HEADER: usize = 12;

pub fn is_plain_dsss(d: &[u8]) -> bool {
    d.len() >= PLAIN_DSSS_HEADER + 8 && d.starts_with(PLAIN_DSSS) && looks(&d[PLAIN_DSSS_HEADER..])
}

pub fn plain_dsss_sealed(d: &[u8]) -> bool {
    d.len() >= PLAIN_DSSS_HEADER + 12
        && d.starts_with(PLAIN_DSSS)
        && murmur3(&d[..d.len() - 4], 0xFFFF_FFFF).to_le_bytes() == d[d.len() - 4..]
}

pub fn seal_plain(d: &[u8]) -> std::result::Result<Vec<u8>, String> {
    if !is_plain_dsss(d) {
        return Err("Pas une sauvegarde Capcom DSSS en clair".into());
    }
    let mut out = d.to_vec();
    out.extend_from_slice(&murmur3(d, 0xFFFF_FFFF).to_le_bytes());
    Ok(out)
}

fn read_all(d: &[u8], start: usize, base: usize, hidden: bool) -> Result<(Vec<Field>, HashMap<Vec<String>, Leaf>, bool)> {
    let mut r = Reader {
        d,
        pos: start,
        base,
        hidden,
        fields: Vec::new(),
        leaves: HashMap::new(),
        truncated: false,
    };
    let mut used = HashSet::new();
    while r.pos + 8 <= d.len() {
        let h = r.u32().map_err(crate::error::AppError::Msg)?;
        let key = unique_segment(&mut used, &name(h));
        r.class(vec![key], 0).map_err(crate::error::AppError::Msg)?;
    }
    if r.pos != d.len() || r.fields.is_empty() {
        return msg("Flux d'objets RE Engine invalide");
    }
    Ok((r.fields, r.leaves, r.truncated))
}

pub fn parse_ree_fields(d: &[u8], start: usize, base: usize, hidden: bool) -> Result<(Vec<Field>, bool)> {
    let (fields, _, truncated) = read_all(d, start, base, hidden)?;
    Ok((fields, truncated))
}

fn encode_leaf(leaf: &Leaf, v: &Value) -> Result<Vec<u8>> {
    let err = |s: &str| crate::error::AppError::Msg(s.to_string());
    let bytes: Vec<u8> = match leaf.ty {
        BOOL => vec![u8::from(v.as_bool().ok_or_else(|| err("Valeur booléenne attendue"))?)],
        HIDDEN => {
            let max = u64::MAX / u64::from(leaf.key);
            let n = v
                .as_u64()
                .or_else(|| v.as_i64().filter(|&i| i >= 0).map(|i| i as u64))
                .ok_or_else(|| err("Entier positif attendu"))?;
            if n > max {
                return msg("Valeur hors limites");
            }
            let mut b = (n * u64::from(leaf.key)).to_le_bytes().to_vec();
            b.extend_from_slice(&leaf.key.to_le_bytes());
            b.extend_from_slice(&[0u8; 4]);
            b
        }
        F32 => (v.as_f64().filter(|f| f.is_finite()).ok_or_else(|| err("Nombre fini attendu"))? as f32)
            .to_le_bytes()
            .to_vec(),
        F64 => v
            .as_f64()
            .filter(|f| f.is_finite())
            .ok_or_else(|| err("Nombre fini attendu"))?
            .to_le_bytes()
            .to_vec(),
        _ => {
            let bits = 8 * leaf.size as u32;
            if leaf.signed() {
                let min = -(1i128 << (bits - 1));
                let max = (1i128 << (bits - 1)) - 1;
                let n = v
                    .as_i64()
                    .map(i128::from)
                    .or_else(|| v.as_u64().map(i128::from))
                    .ok_or_else(|| err("Entier attendu"))?;
                if n < min || n > max {
                    return msg("Entier signé hors limites");
                }
                (n as u64).to_le_bytes()[..leaf.size].to_vec()
            } else {
                let max = if bits == 64 { u64::MAX as i128 } else { (1i128 << bits) - 1 };
                let n = v
                    .as_u64()
                    .map(i128::from)
                    .or_else(|| v.as_i64().filter(|&i| i >= 0).map(i128::from))
                    .ok_or_else(|| err("Entier positif attendu"))?;
                if n < 0 || n > max {
                    return msg("Entier non signé hors limites");
                }
                (n as u64).to_le_bytes()[..leaf.size].to_vec()
            }
        }
    };
    if bytes.len() != leaf.size {
        return msg("Taille du champ RE Engine incompatible");
    }
    Ok(bytes)
}

pub fn apply_ree_changes(d: &[u8], start: usize, base: usize, hidden: bool, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let (_, leaves, _) = read_all(d, start, base, hidden)?;
    let mut out = d.to_vec();
    for ch in changes {
        let leaf = leaves
            .get(&ch.path)
            .ok_or_else(|| crate::error::AppError::Msg(format!("Champ RE Engine introuvable ou non modifiable : {}", ch.path.join(" › "))))?;
        let encoded = encode_leaf(leaf, &ch.value)?;
        let end = leaf.at + leaf.size;
        if end > out.len() {
            return msg("Décalage de champ RE Engine hors limites");
        }
        out[leaf.at..end].copy_from_slice(&encoded);
    }
    Ok(out)
}
