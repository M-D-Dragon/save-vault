//! Analyseur, déchiffreur et éditeur pour les sauvegardes **Capcom RE Engine (`DSSS`)** :
//! *Resident Evil Village (RE8)*, *Resident Evil 2 Remake*, *Resident Evil 3 Remake*, *Resident Evil 7*.
//!
//! Prend en charge :
//! - le déchiffrement **Blowfish Little-Endian** (en-tête `"DSSSDSSS"` + `AccountID` en ECB, corps en CBC IV=0) ;
//! - la décompression Deflate optionnelle (drapeau `0x8`) ;
//! - la lecture/écriture complète de l'arbre binaire `Class` / `Field` (scalaires, énums, chaînes UTF-16LE, tableaux, structures) ;
//! - le rechiffrement Blowfish-LE et le recalcul automatique du checksum **MurmurHash3_32** (`seed = 0xFFFFFFFF`).

use crate::crypto::{murmur3_32, Blowfish};
use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};

const FLAG_BLOWFISH: u32 = 0x1;
const FLAG_HAS_ID: u32 = 0x2;
const FLAG_CITRUS: u32 = 0x4;
const FLAG_DEFLATE: u32 = 0x8;
const FLAG_MANDARIN: u32 = 0x10;

const MAX_LEAVES: usize = 60_000;
const MAX_DEPTH: usize = 24;

const RE_KEYS: &[(&str, &[u8])] = &[
    ("Resident Evil Village", b"j1lL1AOR31sd4HKJS90fs"),
    ("Resident Evil 2", b"K<>$cl%isqA|~nV4W5~3z_Q)j]5DHdB9sb{cI9Hn&Gqc-zO8O6zf"),
    ("Resident Evil 3", b"mAz{]jeQ+uxyNH*d<Dt2kC5r=3M9RV6c$TaG[b|}^%&)En4F(Wvp"),
    ("Resident Evil 7", b"hHGb4nS653aRT29jy"),
];

pub fn is_reengine_dsss(bytes: &[u8]) -> bool {
    bytes.len() >= 20
        && bytes.starts_with(b"DSSS")
        && u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) == 2
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum FieldType {
    Array = -1,
    Enum = 0x1,
    Boolean = 0x2,
    S8 = 0x3,
    U8 = 0x4,
    S16 = 0x5,
    U16 = 0x6,
    S32 = 0x7,
    U32 = 0x8,
    S64 = 0x9,
    U64 = 0xa,
    F32 = 0xb,
    F64 = 0xc,
    C8 = 0xd,
    C16 = 0xe,
    String = 0xf,
    Struct = 0x10,
    Class = 0x11,
}

impl FieldType {
    fn from_i32(v: i32) -> Option<Self> {
        Some(match v {
            -1 => Self::Array,
            0x1 => Self::Enum,
            0x2 => Self::Boolean,
            0x3 => Self::S8,
            0x4 => Self::U8,
            0x5 => Self::S16,
            0x6 => Self::U16,
            0x7 => Self::S32,
            0x8 => Self::U32,
            0x9 => Self::S64,
            0xa => Self::U64,
            0xb => Self::F32,
            0xc => Self::F64,
            0xd => Self::C8,
            0xe => Self::C16,
            0xf => Self::String,
            0x10 => Self::Struct,
            0x11 => Self::Class,
            _ => return None,
        })
    }
}

#[derive(Clone)]
enum EnumVal {
    E1(i8),
    E2(i16),
    E4(i32),
    E8(i64),
}

#[derive(Clone)]
enum ReVal {
    Enum(EnumVal),
    Bool(bool),
    S8(i8),
    U8(u8),
    S16(i16),
    U16(u16),
    S32(i32),
    U32(u32),
    S64(i64),
    U64(u64),
    F32(f32),
    F64(f64),
    C8(u8),
    C16(u16),
    String(Vec<u16>),
    Struct(Vec<u8>),
    Array {
        member_type: FieldType,
        member_size: u32,
        is_class: bool,
        hashes: Option<Vec<u32>>,
        items: Vec<ReVal>,
    },
    Class(ReClass),
}

impl ReVal {
    fn sized_byte_len(&self) -> u32 {
        match self {
            ReVal::Enum(e) => match e {
                EnumVal::E1(_) => 1,
                EnumVal::E2(_) => 2,
                EnumVal::E4(_) => 4,
                EnumVal::E8(_) => 8,
            },
            ReVal::Bool(_) | ReVal::S8(_) | ReVal::U8(_) | ReVal::C8(_) => 1,
            ReVal::S16(_) | ReVal::U16(_) | ReVal::C16(_) => 2,
            ReVal::S32(_) | ReVal::U32(_) | ReVal::F32(_) => 4,
            ReVal::S64(_) | ReVal::U64(_) | ReVal::F64(_) => 8,
            ReVal::Struct(d) => d.len() as u32,
            _ => 0,
        }
    }
}

#[derive(Clone)]
struct ReField {
    hash: u32,
    field_type: FieldType,
    value: ReVal,
}

#[derive(Clone)]
struct ReClass {
    hash: u32,
    fields: Vec<ReField>,
}

#[derive(Clone)]
struct ReLeaf {
    path: Vec<String>,
    kind: &'static str,
    value: Value,
}

#[derive(Clone)]
pub struct ReEngineDoc {
    flags: u32,
    blowfish_opt: u32,
    key_index: Option<usize>,
    account_id: Option<u64>,
    root_classes: Vec<(u32, ReClass)>,
    trailing_raw: Vec<u8>,
    leaves: Vec<ReLeaf>,
    pub partial: bool,
}

// ---------- lecteur / écrivain aligné ----------

struct Rd<'a> {
    b: &'a [u8],
    pos: usize,
    align_base: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.b.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }
    fn align_up(&mut self, a: usize) -> Option<()> {
        if a <= 1 {
            return Some(());
        }
        let rem = (self.align_base + self.pos) % a;
        if rem != 0 {
            let next = self.pos.checked_add(a - rem)?;
            if next > self.b.len() {
                return None;
            }
            self.pos = next;
        }
        Some(())
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn i8(&mut self) -> Option<i8> {
        Some(self.take(1)?[0] as i8)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

struct Wr {
    buf: Vec<u8>,
    align_base: usize,
}

impl Wr {
    fn new(align_base: usize) -> Self {
        Self { buf: Vec::new(), align_base }
    }
    fn align_up(&mut self, a: usize) {
        if a <= 1 {
            return;
        }
        let rem = (self.align_base + self.buf.len()) % a;
        if rem != 0 {
            self.buf.resize(self.buf.len() + (a - rem), 0);
        }
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
}

fn read_sized_val(rd: &mut Rd, ft: FieldType, size: u32, depth: usize) -> Option<ReVal> {
    if depth > MAX_DEPTH {
        return None;
    }
    if size != 1 && size.is_power_of_two() && (size as usize) <= 64 {
        rd.align_up(size as usize)?;
    }
    Some(match ft {
        FieldType::Enum => match size {
            1 => ReVal::Enum(EnumVal::E1(rd.i8()?)),
            2 => ReVal::Enum(EnumVal::E2(rd.i16()?)),
            4 => ReVal::Enum(EnumVal::E4(rd.i32()?)),
            8 => ReVal::Enum(EnumVal::E8(rd.i64()?)),
            _ => return None,
        },
        FieldType::Boolean => ReVal::Bool(rd.u8()? != 0),
        FieldType::S8 => ReVal::S8(rd.i8()?),
        FieldType::U8 => ReVal::U8(rd.u8()?),
        FieldType::S16 => ReVal::S16(rd.i16()?),
        FieldType::U16 => ReVal::U16(rd.u16()?),
        FieldType::S32 => ReVal::S32(rd.i32()?),
        FieldType::U32 => ReVal::U32(rd.u32()?),
        FieldType::S64 => ReVal::S64(rd.i64()?),
        FieldType::U64 => ReVal::U64(rd.u64()?),
        FieldType::F32 => ReVal::F32(rd.f32()?),
        FieldType::F64 => ReVal::F64(rd.f64()?),
        FieldType::C8 => ReVal::C8(rd.u8()?),
        FieldType::C16 => ReVal::C16(rd.u16()?),
        FieldType::Array => read_array(rd, depth + 1)?,
        FieldType::Struct => {
            if size as usize > 4 * 1024 * 1024 {
                return None;
            }
            ReVal::Struct(rd.take(size as usize)?.to_vec())
        }
        _ => return None,
    })
}

fn read_u16_str(rd: &mut Rd) -> Option<Vec<u16>> {
    rd.align_up(4)?;
    let count = rd.u32()? as usize;
    if count > 262_144 {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(rd.u16()?);
    }
    Some(out)
}

fn read_array(rd: &mut Rd, depth: usize) -> Option<ReVal> {
    if depth > MAX_DEPTH {
        return None;
    }
    rd.align_up(4)?;
    let member_type = FieldType::from_i32(rd.i32()?)?;
    let member_size = rd.u32()?;
    let len = rd.u32()? as usize;
    let array_type = rd.i32()?;
    if len > 100_000 {
        return None;
    }
    let is_class = match array_type {
        0 => false,
        1 => true,
        _ => return None,
    };
    let mut hashes = None;
    if is_class {
        let marker = rd.u32()?;
        if marker == 0xffee_ffee {
            let mut h = Vec::with_capacity(len);
            for _ in 0..len {
                h.push(rd.u32()?);
            }
            hashes = Some(h);
        } else {
            rd.pos -= 4;
        }
    }
    let mut items = Vec::with_capacity(len);
    for _ in 0..len {
        let v = if is_class {
            ReVal::Class(read_class(rd, depth + 1)?)
        } else if member_type == FieldType::String {
            ReVal::String(read_u16_str(rd)?)
        } else {
            read_sized_val(rd, member_type, member_size, depth + 1)?
        };
        items.push(v);
    }
    rd.align_up(4)?;
    Some(ReVal::Array { member_type, member_size, is_class, hashes, items })
}

fn read_field(rd: &mut Rd, depth: usize) -> Option<ReField> {
    if depth > MAX_DEPTH {
        return None;
    }
    let hash = rd.u32()?;
    let field_type = FieldType::from_i32(rd.i32()?)?;
    let value = match field_type {
        FieldType::Array => read_array(rd, depth + 1)?,
        FieldType::Class => ReVal::Class(read_class(rd, depth + 1)?),
        FieldType::String => ReVal::String(read_u16_str(rd)?),
        other => {
            rd.align_up(4)?;
            let size = rd.u32()?;
            read_sized_val(rd, other, size, depth + 1)?
        }
    };
    rd.align_up(4)?;
    Some(ReField { hash, field_type, value })
}

fn read_class(rd: &mut Rd, depth: usize) -> Option<ReClass> {
    if depth > MAX_DEPTH {
        return None;
    }
    let num_fields = rd.u32()? as usize;
    let hash = rd.u32()?;
    if num_fields > 20_000 {
        return None;
    }
    let mut fields = Vec::with_capacity(num_fields);
    for _ in 0..num_fields {
        fields.push(read_field(rd, depth + 1)?);
    }
    Some(ReClass { hash, fields })
}

fn write_sized_val(w: &mut Wr, val: &ReVal) {
    let size = val.sized_byte_len();
    if size != 1 && size.is_power_of_two() && (size as usize) <= 64 {
        w.align_up(size as usize);
    }
    match val {
        ReVal::Enum(e) => match e {
            EnumVal::E1(v) => w.buf.push(*v as u8),
            EnumVal::E2(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
            EnumVal::E4(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
            EnumVal::E8(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        },
        ReVal::Bool(b) => w.buf.push(if *b { 1 } else { 0 }),
        ReVal::S8(v) => w.buf.push(*v as u8),
        ReVal::U8(v) | ReVal::C8(v) => w.buf.push(*v),
        ReVal::S16(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::U16(v) | ReVal::C16(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::S32(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::U32(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::F32(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::S64(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::U64(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::F64(v) => w.buf.extend_from_slice(&v.to_le_bytes()),
        ReVal::Struct(d) => w.buf.extend_from_slice(d),
        _ => {}
    }
}

fn write_u16_str(w: &mut Wr, units: &[u16]) {
    w.align_up(4);
    w.u32(units.len() as u32);
    for u in units {
        w.buf.extend_from_slice(&u.to_le_bytes());
    }
}

fn write_val(w: &mut Wr, val: &ReVal) {
    match val {
        ReVal::Array { member_type, member_size, is_class, hashes, items } => {
            w.align_up(4);
            w.i32(*member_type as i32);
            w.u32(*member_size);
            w.u32(items.len() as u32);
            w.i32(if *is_class { 1 } else { 0 });
            if *is_class {
                if let Some(hs) = hashes {
                    w.u32(0xffee_ffee);
                    for &h in hs {
                        w.u32(h);
                    }
                }
            }
            for it in items {
                if *is_class {
                    if let ReVal::Class(c) = it {
                        write_class(w, c);
                    }
                } else if *member_type == FieldType::String {
                    if let ReVal::String(u) = it {
                        write_u16_str(w, u);
                    }
                } else {
                    write_sized_val(w, it);
                }
            }
            w.align_up(4);
        }
        ReVal::Class(c) => write_class(w, c),
        ReVal::String(u) => write_u16_str(w, u),
        other => {
            w.align_up(4);
            w.u32(other.sized_byte_len());
            write_sized_val(w, other);
        }
    }
}

fn write_class(w: &mut Wr, c: &ReClass) {
    w.u32(c.fields.len() as u32);
    w.u32(c.hash);
    for f in &c.fields {
        w.u32(f.hash);
        w.i32(f.field_type as i32);
        write_val(w, &f.value);
        w.align_up(4);
    }
}

// ---------- chiffrement Blowfish-LE ----------

fn blowfish_le_cbc_decrypt(bf: &Blowfish, data: &mut [u8]) {
    let mut prev = [0u8; 8];
    for blk in data.chunks_exact_mut(8) {
        let ct: [u8; 8] = blk.try_into().unwrap();
        let mut pt = bf.decrypt_block_le(ct);
        for (p, pr) in pt.iter_mut().zip(prev.iter()) {
            *p ^= *pr;
        }
        blk.copy_from_slice(&pt);
        prev = ct;
    }
}

fn blowfish_le_cbc_encrypt(bf: &Blowfish, data: &mut [u8]) {
    let mut prev = [0u8; 8];
    for blk in data.chunks_exact_mut(8) {
        let mut x: [u8; 8] = blk.try_into().unwrap();
        for (xi, pr) in x.iter_mut().zip(prev.iter()) {
            *xi ^= *pr;
        }
        let ct = bf.encrypt_block_le(x);
        blk.copy_from_slice(&ct);
        prev = ct;
    }
}

fn f32_json(v: f32) -> Value {
    if !v.is_finite() {
        return json!(0.0);
    }
    let d: f64 = format!("{v}").parse().unwrap_or(v as f64);
    serde_json::Number::from_f64(d).map_or_else(|| json!(0.0), Value::Number)
}

fn u16_to_string(units: &[u16]) -> String {
    let trimmed = match units.iter().position(|&c| c == 0) {
        Some(n) => &units[..n],
        None => units,
    };
    String::from_utf16_lossy(trimmed)
}

fn string_to_u16(s: &str, orig: &[u16]) -> Vec<u16> {
    let mut u: Vec<u16> = s.encode_utf16().collect();
    if orig.last() == Some(&0) {
        u.push(0);
    }
    u
}

fn collect_val_leaves(val: &ReVal, path: &mut Vec<String>, out: &mut Vec<ReLeaf>) {
    if out.len() >= MAX_LEAVES {
        return;
    }
    match val {
        ReVal::Bool(b) => out.push(ReLeaf { path: path.clone(), kind: "boolean", value: json!(*b) }),
        ReVal::S8(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::U8(v) | ReVal::C8(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::S16(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::U16(v) | ReVal::C16(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::S32(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::U32(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::S64(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::U64(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(*v) }),
        ReVal::F32(v) => out.push(ReLeaf { path: path.clone(), kind: "number", value: f32_json(*v) }),
        ReVal::F64(v) => {
            let num = if v.is_finite() {
                serde_json::Number::from_f64(*v).map_or_else(|| json!(0.0), Value::Number)
            } else {
                json!(0.0)
            };
            out.push(ReLeaf { path: path.clone(), kind: "number", value: num });
        }
        ReVal::Enum(e) => {
            let n = match e {
                EnumVal::E1(v) => *v as i64,
                EnumVal::E2(v) => *v as i64,
                EnumVal::E4(v) => *v as i64,
                EnumVal::E8(v) => *v,
            };
            out.push(ReLeaf { path: path.clone(), kind: "number", value: json!(n) });
        }
        ReVal::String(u) => {
            out.push(ReLeaf { path: path.clone(), kind: "string", value: Value::String(u16_to_string(u)) });
        }
        ReVal::Struct(d) => {
            // Expose les vecteurs flottants (ex. Vec3 / Vec4 16 octets) lisibles sans toucher aux blobs opaques.
            if d.len() == 16 {
                let comps = ["X", "Y", "Z", "W"];
                for (i, c) in comps.iter().enumerate() {
                    let f = f32::from_le_bytes([d[i * 4], d[i * 4 + 1], d[i * 4 + 2], d[i * 4 + 3]]);
                    if f.is_finite() && f.abs() < 1e7 {
                        path.push((*c).to_string());
                        out.push(ReLeaf { path: path.clone(), kind: "number", value: f32_json(f) });
                        path.pop();
                    }
                }
            }
        }
        ReVal::Array { items, .. } => {
            for (i, it) in items.iter().enumerate().take(2000) {
                if out.len() >= MAX_LEAVES {
                    break;
                }
                path.push(format!("[{i}]"));
                collect_val_leaves(it, path, out);
                path.pop();
            }
        }
        ReVal::Class(c) => collect_class_leaves(c, path, out),
    }
}

fn collect_class_leaves(c: &ReClass, path: &mut Vec<String>, out: &mut Vec<ReLeaf>) {
    let mut dup: BTreeMap<u32, usize> = BTreeMap::new();
    for f in &c.fields {
        if out.len() >= MAX_LEAVES {
            break;
        }
        let n = dup.entry(f.hash).or_insert(0);
        let label = if *n == 0 {
            format!("0x{:08X}", f.hash)
        } else {
            format!("0x{:08X} #{}", f.hash, *n + 1)
        };
        *n += 1;
        path.push(label);
        collect_val_leaves(&f.value, path, out);
        path.pop();
    }
}

fn apply_val_edit(val: &mut ReVal, segs: &[String], new_val: &Value, label: &str) -> Result<bool> {
    if segs.is_empty() {
        match val {
            ReVal::Bool(b) => {
                *b = new_val.as_bool().ok_or_else(|| AppError::Msg(format!("« {label} » attend un booléen.")))?;
                return Ok(true);
            }
            ReVal::S8(v) => {
                let n = as_i128(new_val, i8::MIN as i128, i8::MAX as i128, label)?;
                *v = n as i8;
                return Ok(true);
            }
            ReVal::U8(v) | ReVal::C8(v) => {
                let n = as_i128(new_val, 0, u8::MAX as i128, label)?;
                *v = n as u8;
                return Ok(true);
            }
            ReVal::S16(v) => {
                let n = as_i128(new_val, i16::MIN as i128, i16::MAX as i128, label)?;
                *v = n as i16;
                return Ok(true);
            }
            ReVal::U16(v) | ReVal::C16(v) => {
                let n = as_i128(new_val, 0, u16::MAX as i128, label)?;
                *v = n as u16;
                return Ok(true);
            }
            ReVal::S32(v) => {
                let n = as_i128(new_val, i32::MIN as i128, i32::MAX as i128, label)?;
                *v = n as i32;
                return Ok(true);
            }
            ReVal::U32(v) => {
                let n = as_i128(new_val, 0, u32::MAX as i128, label)?;
                *v = n as u32;
                return Ok(true);
            }
            ReVal::S64(v) => {
                let n = as_i128(new_val, i64::MIN as i128, i64::MAX as i128, label)?;
                *v = n as i64;
                return Ok(true);
            }
            ReVal::U64(v) => {
                let n = as_i128(new_val, 0, u64::MAX as i128, label)?;
                *v = n as u64;
                return Ok(true);
            }
            ReVal::F32(v) => {
                let f = new_val.as_f64().ok_or_else(|| AppError::Msg(format!("« {label} » attend un nombre.")))?;
                *v = f as f32;
                return Ok(true);
            }
            ReVal::F64(v) => {
                let f = new_val.as_f64().ok_or_else(|| AppError::Msg(format!("« {label} » attend un nombre.")))?;
                *v = f;
                return Ok(true);
            }
            ReVal::Enum(e) => {
                match e {
                    EnumVal::E1(v) => *v = as_i128(new_val, i8::MIN as i128, i8::MAX as i128, label)? as i8,
                    EnumVal::E2(v) => *v = as_i128(new_val, i16::MIN as i128, i16::MAX as i128, label)? as i16,
                    EnumVal::E4(v) => *v = as_i128(new_val, i32::MIN as i128, i32::MAX as i128, label)? as i32,
                    EnumVal::E8(v) => *v = as_i128(new_val, i64::MIN as i128, i64::MAX as i128, label)? as i64,
                }
                return Ok(true);
            }
            ReVal::String(units) => {
                let s = new_val.as_str().ok_or_else(|| AppError::Msg(format!("« {label} » attend du texte.")))?;
                *units = string_to_u16(s, units);
                return Ok(true);
            }
            _ => return Ok(false),
        }
    }

    match val {
        ReVal::Struct(d) if d.len() == 16 && segs.len() == 1 => {
            let idx = match segs[0].as_str() {
                "X" => 0,
                "Y" => 1,
                "Z" => 2,
                "W" => 3,
                _ => return Ok(false),
            };
            let f = new_val.as_f64().ok_or_else(|| AppError::Msg(format!("« {label} » attend un nombre.")))?;
            d[idx * 4..idx * 4 + 4].copy_from_slice(&(f as f32).to_le_bytes());
            Ok(true)
        }
        ReVal::Array { items, .. } => {
            let idx_str = segs[0].trim_start_matches('[').trim_end_matches(']');
            let Ok(idx) = idx_str.parse::<usize>() else { return Ok(false) };
            let Some(it) = items.get_mut(idx) else { return Ok(false) };
            apply_val_edit(it, &segs[1..], new_val, label)
        }
        ReVal::Class(c) => apply_class_edit(c, segs, new_val, label),
        _ => Ok(false),
    }
}

fn apply_class_edit(c: &mut ReClass, segs: &[String], new_val: &Value, label: &str) -> Result<bool> {
    if segs.is_empty() {
        return Ok(false);
    }
    let mut dup: BTreeMap<u32, usize> = BTreeMap::new();
    for f in &mut c.fields {
        let n = dup.entry(f.hash).or_insert(0);
        let key = if *n == 0 {
            format!("0x{:08X}", f.hash)
        } else {
            format!("0x{:08X} #{}", f.hash, *n + 1)
        };
        *n += 1;
        if key == segs[0] {
            return apply_val_edit(&mut f.value, &segs[1..], new_val, label);
        }
    }
    Ok(false)
}

fn as_i128(v: &Value, lo: i128, hi: i128, label: &str) -> Result<i128> {
    let n = if let Some(i) = v.as_i64() {
        i as i128
    } else if let Some(u) = v.as_u64() {
        u as i128
    } else if let Some(f) = v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e19) {
        f as i128
    } else {
        return msg(format!("« {label} » attend un entier."));
    };
    if n < lo || n > hi {
        return msg(format!("« {label} » hors limites ({lo}..{hi})."));
    }
    Ok(n)
}

pub fn parse_reengine(bytes: &[u8]) -> Option<ReEngineDoc> {
    if !is_reengine_dsss(bytes) || bytes.len() < 24 {
        return None;
    }
    let flags = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let mut pos = 12usize;
    let mut blowfish_opt = 0u32;
    let mut key_index: Option<usize> = None;
    let mut encrypted_bf = false;

    if (flags & FLAG_BLOWFISH) != 0 {
        blowfish_opt = u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?);
        pos += 4;
        if blowfish_opt > 0 {
            let tag = bytes.get(pos..pos + 8)?;
            pos += 8;
            if tag == b"DSSSDSSS" {
                blowfish_opt &= 0xffff_fffc;
            } else if blowfish_opt == 3 {
                let blk: [u8; 8] = tag.try_into().ok()?;
                for (ki, &(_, key)) in RE_KEYS.iter().enumerate() {
                    if let Ok(bf) = Blowfish::new(key) {
                        if &bf.decrypt_block_le(blk) == b"DSSSDSSS" {
                            key_index = Some(ki);
                            encrypted_bf = true;
                            break;
                        }
                    }
                }
                if !encrypted_bf {
                    return None;
                }
            } else {
                return None;
            }
        }
    }

    let mut account_id = None;
    if (flags & FLAG_HAS_ID) != 0 {
        if pos % 8 != 0 {
            pos += 8 - (pos % 8);
        }
        let mut id_bytes: [u8; 8] = bytes.get(pos..pos + 8)?.try_into().ok()?;
        pos += 8;
        if encrypted_bf {
            if let Some(ki) = key_index {
                let bf = Blowfish::new(RE_KEYS[ki].1).ok()?;
                id_bytes = bf.decrypt_block_le(id_bytes);
            }
        }
        account_id = Some(u64::from_le_bytes(id_bytes));
    }

    let game_name = key_index
        .map(|ki| RE_KEYS[ki].0.to_string())
        .unwrap_or_else(|| "RE Engine (DSSS)".to_string());

    let mut leaves = Vec::new();
    leaves.push(ReLeaf { path: vec!["Metadata".into(), "Game".into()], kind: "string", value: Value::String(game_name) });
    leaves.push(ReLeaf { path: vec!["Metadata".into(), "Flags".into()], kind: "number", value: json!(flags) });
    if let Some(acc) = account_id {
        leaves.push(ReLeaf { path: vec!["Metadata".into(), "SteamID3".into()], kind: "number", value: json!(acc) });
    }

    // Citrus / Mandarin (RE4, MH Rise, DD2, MH Wilds) : en-tête décodé mais chiffrement asymétrique non supporté ici.
    if (flags & (FLAG_CITRUS | FLAG_MANDARIN)) != 0 {
        return Some(ReEngineDoc {
            flags,
            blowfish_opt,
            key_index,
            account_id,
            root_classes: Vec::new(),
            trailing_raw: Vec::new(),
            leaves,
            partial: true,
        });
    }

    let body_end = bytes.len().checked_sub(4)?;
    if pos > body_end {
        return None;
    }
    let mut body = bytes[pos..body_end].to_vec();
    if encrypted_bf {
        let ki = key_index?;
        let bf = Blowfish::new(RE_KEYS[ki].1).ok()?;
        let aligned = body.len() - (body.len() % 8);
        blowfish_le_cbc_decrypt(&bf, &mut body[..aligned]);
    }

    let payload = if (flags & FLAG_DEFLATE) != 0 {
        let mut cur = (8 - (pos % 8)) % 8;
        cur = cur.checked_add(8)?; // compressed_size_plus_0x10
        cur = cur.checked_add(4)?; // unk_one
        let comp_sz = u32::from_le_bytes(body.get(cur..cur + 4)?.try_into().ok()?) as usize;
        cur += 4 + 8; // comp_sz + decompressed_size
        let comp = body.get(cur..cur + comp_sz)?;
        let dec = DeflateDecoder::new(comp);
        let mut out = Vec::new();
        dec.take(64 * 1024 * 1024).read_to_end(&mut out).ok()?;
        out
    } else {
        body
    };

    let align_base = if (flags & FLAG_DEFLATE) != 0 { 0 } else { pos };
    let mut rd = Rd { b: &payload, pos: 0, align_base };
    let mut root_classes = Vec::new();
    let mut partial = false;
    while rd.pos + 8 <= payload.len() {
        let save_pos = rd.pos;
        let Some(h) = rd.u32() else { break };
        if let Some(cls) = read_class(&mut rd, 0) {
            root_classes.push((h, cls));
        } else {
            rd.pos = save_pos;
            partial = true;
            break;
        }
    }
    let trailing_raw = payload[rd.pos..].to_vec();

    for (ri, (rh, cls)) in root_classes.iter().enumerate() {
        let mut path = vec![format!("Root[{ri}] (0x{rh:08X})")];
        collect_class_leaves(cls, &mut path, &mut leaves);
    }

    Some(ReEngineDoc {
        flags,
        blowfish_opt,
        key_index,
        account_id,
        root_classes,
        trailing_raw,
        leaves,
        partial,
    })
}

pub fn reengine_to_fields(doc: &ReEngineDoc) -> Vec<Field> {
    doc.leaves
        .iter()
        .map(|l| Field { path: l.path.clone(), kind: l.kind.into(), value: l.value.clone() })
        .collect()
}

pub fn apply_changes(doc: &mut ReEngineDoc, changes: &[FieldChange]) -> Result<Vec<u8>> {
    if (doc.flags & (FLAG_CITRUS | FLAG_MANDARIN)) != 0 {
        return msg("Ce jeu RE Engine utilise Citrus/Mandarin (modification non prise en charge pour le moment).");
    }
    let mut edited = doc.root_classes.clone();
    for ch in changes {
        let label = ch.path.join(" › ");
        if ch.path.first().map(String::as_str) == Some("Metadata") {
            return msg(format!("Le champ « {label} » est en lecture seule."));
        }
        let mut matched = false;
        for (ri, (rh, cls)) in edited.iter_mut().enumerate() {
            let root_lbl = format!("Root[{ri}] (0x{rh:08X})");
            if ch.path.first().map(String::as_str) == Some(root_lbl.as_str()) {
                matched = apply_class_edit(cls, &ch.path[1..], &ch.value, &label)?;
                break;
            }
        }
        if !matched {
            return msg(format!("Champ RE Engine « {label} » introuvable ou non modifiable."));
        }
    }

    // En-tête DSSS en premier pour connaître align_base exact (offset de début du payload).
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(b"DSSS");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&doc.flags.to_le_bytes());

    let bf = match doc.key_index {
        Some(ki) => Some(Blowfish::new(RE_KEYS[ki].1)?),
        None => None,
    };

    if (doc.flags & FLAG_BLOWFISH) != 0 {
        out.extend_from_slice(&doc.blowfish_opt.to_le_bytes());
        if doc.blowfish_opt > 0 {
            let mut magic = *b"DSSSDSSS";
            if doc.blowfish_opt == 3 {
                if let Some(ref b) = bf {
                    magic = b.encrypt_block_le(magic);
                }
            }
            out.extend_from_slice(&magic);
        }
    }

    if (doc.flags & FLAG_HAS_ID) != 0 {
        while out.len() % 8 != 0 {
            out.push(0);
        }
        let mut id_bytes = doc.account_id.unwrap_or(0).to_le_bytes();
        if let Some(ref b) = bf {
            if doc.blowfish_opt > 0 {
                id_bytes = b.encrypt_block_le(id_bytes);
            }
        }
        out.extend_from_slice(&id_bytes);
    }

    let align_base = if (doc.flags & FLAG_DEFLATE) != 0 { 0 } else { out.len() };
    // Sérialise le corps des classes + éventuel reliquat brut.
    let mut w = Wr::new(align_base);
    for (rh, cls) in &edited {
        w.u32(*rh);
        write_class(&mut w, cls);
    }
    let mut raw_classes = w.buf;
    raw_classes.extend_from_slice(&doc.trailing_raw);

    let data_offset = out.len();
    let mut payload = if (doc.flags & FLAG_DEFLATE) != 0 {
        let uncomp_len = raw_classes.len() as u64;
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::new(5));
        enc.write_all(&raw_classes)?;
        let comp = enc.finish()?;
        let comp_len = comp.len() as u64;
        let pad_len = (8 - (data_offset % 8)) % 8;
        let mut packed = vec![0u8; pad_len];
        packed.extend_from_slice(&(comp_len + 0x10).to_le_bytes());
        packed.extend_from_slice(&1u32.to_le_bytes());
        packed.extend_from_slice(&(comp_len as u32).to_le_bytes());
        packed.extend_from_slice(&uncomp_len.to_le_bytes());
        packed.extend_from_slice(&comp);
        packed
    } else {
        raw_classes
    };

    if let Some(ref b) = bf {
        let aligned = payload.len() - (payload.len() % 8);
        blowfish_le_cbc_encrypt(b, &mut payload[..aligned]);
    }
    out.extend_from_slice(&payload);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    let hash = murmur3_32(&out, 0xffff_ffff);
    out.extend_from_slice(&hash.to_le_bytes());

    if parse_reengine(&out).is_none() {
        return msg("Vérification RE Engine impossible après réécriture.");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_re8(account_id: u32, gold: i32, slot: i32) -> Vec<u8> {
        let mut w = Wr::new(32);
        // Root class
        w.u32(0x7C41_6083);
        w.u32(2); // 2 fields
        w.u32(0x3CE7_C813);
        // Field 1: Gold (S32)
        w.u32(0xDEAD_BEEF);
        w.i32(FieldType::S32 as i32);
        w.u32(4);
        w.i32(gold);
        // Field 2: Label (StringU16)
        w.u32(0xCAFE_BABE);
        w.i32(FieldType::String as i32);
        let txt: Vec<u16> = "Ethan\0".encode_utf16().collect();
        w.u32(txt.len() as u32);
        for u in &txt {
            w.buf.extend_from_slice(&u.to_le_bytes());
        }
        w.align_up(4);
        // Field 3 (unaligned slot at tail inside second root)
        w.u32(0x0FBC_922B);
        w.u32(1);
        w.u32(0x0000_0000);
        w.u32(0x2794_5A5A);
        w.i32(FieldType::S32 as i32);
        w.u32(4);
        w.i32(slot);

        let mut payload = w.buf;
        let bf = Blowfish::new(RE_KEYS[0].1).unwrap();
        let aligned = payload.len() - (payload.len() % 8);
        blowfish_le_cbc_encrypt(&bf, &mut payload[..aligned]);

        let mut out = Vec::new();
        out.extend_from_slice(b"DSSS");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(FLAG_BLOWFISH | FLAG_HAS_ID).to_le_bytes());
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&bf.encrypt_block_le(*b"DSSSDSSS"));
        out.extend_from_slice(&bf.encrypt_block_le((account_id as u64).to_le_bytes()));
        out.extend_from_slice(&payload);
        let hash = murmur3_32(&out, 0xffff_ffff);
        out.extend_from_slice(&hash.to_le_bytes());
        out
    }

    #[test]
    fn re8_synthetique_dechiffre_edite_et_rechiffre() {
        let raw = build_synthetic_re8(535_757_912, 1600, 2);
        let mut doc = parse_reengine(&raw).expect("parse RE8");
        assert!(!doc.partial);
        assert_eq!(doc.account_id, Some(535_757_912));
        let fields = reengine_to_fields(&doc);
        let gold_f = fields.iter().find(|f| f.path.last().map(String::as_str) == Some("0xDEADBEEF")).unwrap();
        assert_eq!(gold_f.value, json!(1600));

        let ch = vec![
            FieldChange { path: gold_f.path.clone(), value: json!(99_999) },
            FieldChange {
                path: vec![gold_f.path[0].clone(), "0xCAFEBABE".into()],
                value: json!("Chris Redfield"),
            },
        ];
        let edited = apply_changes(&mut doc, &ch).unwrap();
        let stored_hash = u32::from_le_bytes(edited[edited.len() - 4..].try_into().unwrap());
        assert_eq!(stored_hash, murmur3_32(&edited[..edited.len() - 4], 0xffff_ffff));

        let doc2 = parse_reengine(&edited).unwrap();
        let f2 = reengine_to_fields(&doc2);
        assert_eq!(f2.iter().find(|f| f.path.last().map(String::as_str) == Some("0xDEADBEEF")).unwrap().value, json!(99_999));
        assert_eq!(f2.iter().find(|f| f.path.last().map(String::as_str) == Some("0xCAFEBABE")).unwrap().value, json!("Chris Redfield"));
    }

    #[test]
    fn parse_real_re8_saves_if_exists() {
        let dir = std::path::Path::new(r"C:\Users\33665\Downloads\a lot of save of diffrent games\1196590\remote\1196590\remote\win64_save");
        if !dir.is_dir() {
            return;
        }
        let mut tested_edit = false;
        for name in [
            "data00-1.bin",
            "data000.bin",
            "data001Slot.bin",
            "data002Slot.bin",
            "data003Slot.bin",
            "data004Slot.bin",
            "data005Slot.bin",
            "data006Slot.bin",
            "data030Slot.bin",
        ] {
            let fp = dir.join(name);
            if !fp.is_file() {
                continue;
            }
            let raw = std::fs::read(&fp).unwrap();
            let mut doc = parse_reengine(&raw).expect(name);
            assert_eq!(doc.account_id, Some(535_757_912), "{name}");
            assert!(!doc.partial, "{name} doit être analysé intégralement");
            assert!(!doc.root_classes.is_empty(), "{name}");

            if name == "data000.bin" && !tested_edit {
                let fields = reengine_to_fields(&doc);
                if let Some(f) = fields.iter().find(|f| f.path.first().map(String::as_str) != Some("Metadata") && f.kind == "boolean") {
                    let next = json!(!f.value.as_bool().unwrap_or(false));
                    let edited = apply_changes(&mut doc, &[FieldChange { path: f.path.clone(), value: next.clone() }]).unwrap();
                    let doc2 = parse_reengine(&edited).unwrap();
                    assert!(!doc2.partial);
                    let f2 = reengine_to_fields(&doc2);
                    assert_eq!(f2.iter().find(|x| x.path == f.path).unwrap().value, next);
                    tested_edit = true;
                }
            }
        }
    }
}
