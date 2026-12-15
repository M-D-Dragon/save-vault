//! Fixed-size values at known places in a binary file: a little builder for the view and
//! a backend that writes them back in place, then fixes the file's checksum.
//!
//! Used by formats that are read with a hand-written walker (Mass Effect, Final Fantasy
//! VII, XCOM…): the walker finds where each value lives; this module edits it.

use crate::tree::{esc, int_in, Backend, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    U8,
    I16,
    U16,
    /// Unsigned 24-bit (N64 saves pack times and flags into three bytes).
    U24,
    I32,
    U32,
    /// Unsigned 64-bit (money in some games).
    U64,
    F32,
    /// A 32-bit float that holds a whole number (shown and edited as one).
    F32Int,
    /// A 64-bit float that holds a whole number (Chronicon keeps every number this way).
    F64Int,
    /// A 32-bit true/false.
    B32,
    /// A one-byte true/false.
    B8,
    /// Money kept as whole cents in a 32-bit float, shown and edited in dollars.
    CentsF32,
    /// Money kept as whole cents in a signed 32-bit integer, shown and edited in dollars.
    CentsI32,
    /// Money kept as tenths of the currency in a signed 32-bit integer (RollerCoaster Tycoon), shown and edited in whole units with one decimal.
    TenthsI32,
    /// A one-byte binary-coded decimal (two digits), shown and edited as a plain number (Game Boy games).
    Bcd8,
    /// A two-byte little-endian binary-coded decimal (four digits).
    Bcd16,
    /// An unsigned 32-bit number kept in 1/256ths (Civilization VI gold), shown and edited
    /// whole; the fraction is dropped only when the value is changed.
    Fixed8U32,
}

fn from_bcd(mut n: u64) -> u64 {
    let (mut out, mut mul) = (0, 1);
    while n > 0 {
        out += (n & 0xf) * mul;
        mul *= 10;
        n >>= 4;
    }
    out
}

fn to_bcd(mut n: u64) -> u64 {
    let (mut out, mut shift) = (0, 0);
    while n > 0 {
        out |= (n % 10) << shift;
        shift += 4;
        n /= 10;
    }
    out
}

impl Kind {
    pub fn size(self) -> usize {
        match self {
            Kind::U8 | Kind::B8 | Kind::Bcd8 => 1,
            Kind::I16 | Kind::U16 | Kind::Bcd16 => 2,
            Kind::U24 => 3,
            Kind::U64 | Kind::F64Int => 8,
            _ => 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Leaf {
    pub at: usize,
    pub kind: Kind,
    pub big_endian: bool,
    /// Lowest and highest value the game accepts (on top of the type's own range).
    pub range: Option<(i64, i64)>,
    /// Names for the values 0, 1, 2… (shown as a drop-down).
    pub names: Option<Arc<Vec<String>>>,
    /// Other places that hold a copy of the same value (written too).
    pub also: Vec<usize>,
    /// Copies kept as another type (e.g. a float copy of a whole number), written too.
    pub also_as: Vec<(usize, Kind)>,
    /// Copies kept as the value minus an amount (a base value under a bonus), written too.
    pub also_less: Vec<(usize, i64)>,
    /// For a pick list: the raw value each name stands for (instead of 0, 1, 2…).
    pub values: Option<Arc<Vec<u64>>>,
    /// A choice with no bytes of its own (see `Builder::option`): its tag and chosen name are
    /// handed to the format's `Post` step when saving.
    pub tag: Option<Arc<str>>,
    /// Only some bits of the value: (shift, width, bias). Shown as `bits + bias`; the other
    /// bits are kept as they are in the file when it's written.
    pub bits: Option<(u32, u32, i64)>,
}

/// Runs after the values are written, with the virtual choices that were changed
/// (tag, chosen name); it may change the file's layout (e.g. add records).
pub type Post = fn(&mut Vec<u8>, &[(Arc<str>, String)]) -> Result<(), String>;

/// Puts the edited inner bytes back into the file they were taken from (the original file, the
/// edited inner bytes): a save kept inside a container such as a GameCube `.gci`.
pub type Wrap = fn(&[u8], &[u8]) -> Vec<u8>;

/// How the file's checksum is kept right after an edit.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum Checksum {
    None,
    /// CRC-32/BZIP2 of everything before the last four bytes, stored there (little-endian).
    TrailingBzip2,
    /// Custom: called with the whole file after the values are written.
    Custom(fn(&mut Vec<u8>)),
    /// Like `Custom`, also given the offset of every value that was written (so only the
    /// blocks that changed get a new checksum).
    Touched(fn(&mut Vec<u8>, &[usize])),
    /// For saves read from an unpacked copy: puts the file's packing back, always (even when
    /// nothing was changed), so the bytes written are the game's own format.
    Repack(fn(&mut Vec<u8>)),
}

pub fn read(d: &[u8], at: usize, kind: Kind, be: bool) -> Option<Value> {
    let b = d.get(at..at + kind.size())?;
    let u = |n: usize| -> u64 {
        let mut x = 0u64;
        for i in 0..n {
            let byte = if be { b[i] } else { b[n - 1 - i] };
            x = (x << 8) | u64::from(byte);
        }
        x
    };
    Some(match kind {
        Kind::U8 => Value::from(b[0]),
        Kind::I16 => Value::from(u(2) as u16 as i16),
        Kind::U16 => Value::from(u(2) as u16),
        Kind::U24 => Value::from(u(3) as u32),
        Kind::Bcd8 | Kind::Bcd16 => Value::from(from_bcd(u(kind.size()))),
        Kind::I32 => Value::from(u(4) as u32 as i32),
        Kind::U32 => Value::from(u(4) as u32),
        Kind::U64 => Value::from(u(8)),
        Kind::F32 => crate::tree::round_f32(Value::from(f64::from(f32::from_bits(u(4) as u32)))),
        Kind::F32Int => Value::from(f32::from_bits(u(4) as u32) as i64),
        Kind::F64Int => Value::from(f64::from_bits(u(8)) as i64),
        Kind::B32 => Value::Bool(u(4) != 0),
        Kind::B8 => Value::Bool(b[0] != 0),
        Kind::CentsF32 => crate::tree::num(f64::from(f32::from_bits(u(4) as u32)).round() / 100.0),
        Kind::CentsI32 => crate::tree::num(f64::from(u(4) as u32 as i32) / 100.0),
        Kind::TenthsI32 => crate::tree::num(f64::from(u(4) as u32 as i32) / 10.0),
        Kind::Fixed8U32 => Value::from(u(4) >> 8),
    })
}

fn encode(l: &Leaf, v: &Value) -> Result<Vec<u8>, String> {
    if l.tag.is_some() {
        let s = v.as_str().ok_or("pick one from the list")?;
        return match &l.names {
            Some(n) if n.iter().any(|x| x == s) => Ok(vec![]),
            _ => Err("pick one from the list".into()),
        };
    }
    let n: u64 = match l.kind {
        Kind::F32 => {
            let f = v.as_f64().filter(|f| f.is_finite()).ok_or("expected a number")?;
            if let Some((lo, hi)) = l.range {
                if f < lo as f64 || f > hi as f64 {
                    return Err(format!("must be between {lo} and {hi}"));
                }
            }
            u64::from((f as f32).to_bits())
        }
        Kind::B32 | Kind::B8 => u64::from(v.as_bool().ok_or("tick or untick it")?),
        Kind::TenthsI32 => {
            let f = v.as_f64().filter(|f| f.is_finite()).ok_or("expected an amount")?;
            let (lo, hi) = l.range.unwrap_or((0, 9_999_999));
            if f < lo as f64 || f > hi as f64 {
                return Err(format!("must be between {lo} and {hi}"));
            }
            let tenths = (f * 10.0).round();
            if (tenths / 10.0 - f).abs() > 1e-6 {
                return Err("at most one decimal place".into());
            }
            u64::from(tenths as i64 as i32 as u32)
        }
        Kind::CentsF32 | Kind::CentsI32 => {
            let f = v.as_f64().filter(|f| f.is_finite()).ok_or("expected an amount")?;
            let (lo, hi) = l.range.unwrap_or((0, 9_999_999));
            if f < lo as f64 || f > hi as f64 {
                return Err(format!("must be between {lo} and {hi}"));
            }
            let cents = (f * 100.0).round();
            if (cents / 100.0 - f).abs() > 1e-6 {
                return Err("at most two decimal places".into());
            }
            if l.kind == Kind::CentsF32 {
                u64::from((cents as f32).to_bits())
            } else {
                u64::from(cents as i64 as i32 as u32)
            }
        }
        Kind::Bcd8 | Kind::Bcd16 => {
            let top = if l.kind == Kind::Bcd8 { 99 } else { 9999 };
            let (lo, hi) = l.range.map_or((0, top), |(a, b)| (a.max(0), b.min(top)));
            to_bcd(int_in(v, lo.into(), hi.into(), "This value")? as u64)
        }
        Kind::F32Int => {
            let (lo, hi) = l.range.unwrap_or((-(1 << 24), 1 << 24));
            u64::from((int_in(v, lo.into(), hi.into(), "This value")? as f32).to_bits())
        }
        Kind::Fixed8U32 => {
            let (lo, hi) = l.range.map_or((0, 0xFF_FFFF), |(a, b)| (a.max(0), b.min(0xFF_FFFF)));
            (int_in(v, lo.into(), hi.into(), "This value")? as u64) << 8
        }
        Kind::F64Int => {
            let (lo, hi) = l.range.unwrap_or((-(1 << 40), 1 << 40));
            (int_in(v, lo.into(), hi.into(), "This value")? as f64).to_bits()
        }
        _ if l.values.is_some() => {
            let (names, values) = (l.names.as_ref().ok_or("pick one from the list")?, l.values.as_ref().unwrap());
            let s = v.as_str().ok_or("pick one from the list")?;
            values[names.iter().position(|n| n == s).ok_or("pick one from the list")?]
        }
        k => {
            let v = match (&l.names, v) {
                (Some(names), Value::String(s)) => Value::from(names.iter().position(|n| n == s).ok_or("pick one from the list")?),
                _ => v.clone(),
            };
            let (tmin, tmax): (i128, i128) = match k {
                Kind::U8 => (0, 255),
                Kind::I16 => (i16::MIN.into(), i16::MAX.into()),
                Kind::U16 => (0, u16::MAX.into()),
                Kind::U24 => (0, 0xff_ffff),
                Kind::I32 => (i32::MIN.into(), i32::MAX.into()),
                Kind::U64 => (0, u64::MAX.into()),
                _ => (0, u32::MAX.into()),
            };
            let (min, max) = l.range.map_or((tmin, tmax), |(a, b)| (i128::from(a).max(tmin), i128::from(b).min(tmax)));
            int_in(&v, min, max, "This value")? as u64
        }
    };
    // A bit field: the shown value minus its bias, moved to its bits.
    let n = match l.bits {
        Some((shift, width, bias)) => ((n as i64 - bias) as u64 & ((1u64 << width) - 1)) << shift,
        None => n,
    };
    let size = l.kind.size();
    let mut out: Vec<u8> = (0..size).map(|i| (n >> (8 * i)) as u8).collect();
    if l.big_endian {
        out.reverse();
    }
    Ok(out)
}

#[derive(Clone, Debug)]
struct FieldsBackend {
    wrap: Option<(Arc<Vec<u8>>, Wrap)>,
    data: Arc<Vec<u8>>,
    leaves: Vec<Leaf>,
    checksum: Checksum,
    post: Option<Post>,
}

impl Backend for FieldsBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if let (Some((outer, _)), true) = (&self.wrap, changes.is_empty()) {
            return Ok(outer.as_ref().clone());
        }
        let mut out = self.data.as_ref().clone();
        let mut chosen: Vec<(Arc<str>, String)> = vec![];
        let mut touched: Vec<usize> = vec![];
        for (leaf, v) in changes {
            let l = &self.leaves[*leaf];
            let bytes = encode(l, v)?;
            if let Some(tag) = &l.tag {
                chosen.push((tag.clone(), v.as_str().unwrap_or_default().to_string()));
                continue;
            }
            for at in std::iter::once(l.at).chain(l.also.iter().copied()) {
                let size = l.kind.size();
                match l.bits {
                    // Merge the new bits into what the file holds there now.
                    Some((shift, width, _)) => {
                        let le = |b: &[u8]| -> u64 {
                            let mut x = 0u64;
                            for i in 0..size {
                                x |= u64::from(if l.big_endian { b[size - 1 - i] } else { b[i] }) << (8 * i);
                            }
                            x
                        };
                        let mask = ((1u64 << width) - 1) << shift;
                        let merged = (le(&out[at..at + size]) & !mask) | (le(&bytes) & mask);
                        let mut nb: Vec<u8> = (0..size).map(|i| (merged >> (8 * i)) as u8).collect();
                        if l.big_endian {
                            nb.reverse();
                        }
                        out[at..at + size].copy_from_slice(&nb);
                    }
                    None => out[at..at + size].copy_from_slice(&bytes),
                }
                touched.push(at);
            }
            for &(at, kind) in &l.also_as {
                let copy = Leaf { at, kind, also: vec![], also_as: vec![], also_less: vec![], bits: None, ..l.clone() };
                let bytes = encode(&copy, v)?;
                out[at..at + kind.size()].copy_from_slice(&bytes);
                touched.push(at);
            }
            for &(at, less) in &l.also_less {
                let n = v.as_i64().ok_or("This value must be a whole number")?.checked_sub(less).ok_or("This value is out of range")?;
                let copy = Leaf { at, range: None, also: vec![], also_as: vec![], also_less: vec![], bits: None, ..l.clone() };
                let bytes = encode(&copy, &Value::from(n))?;
                out[at..at + l.kind.size()].copy_from_slice(&bytes);
                touched.push(at);
            }
        }
        if let (Some(post), false) = (self.post, chosen.is_empty()) {
            post(&mut out, &chosen)?;
        }
        if let Checksum::Repack(f) = self.checksum {
            f(&mut out);
        } else if !changes.is_empty() {
            match self.checksum {
                Checksum::None => {}
                Checksum::TrailingBzip2 => {
                    let n = out.len() - 4;
                    let crc = super::crc32_bzip2(&out[..n]);
                    out[n..].copy_from_slice(&crc.to_le_bytes());
                }
                Checksum::Custom(f) => f(&mut out),
                Checksum::Touched(f) => f(&mut out, &touched),
                Checksum::Repack(_) => {}
            }
        }
        if let Some((outer, put)) = &self.wrap {
            out = put(outer, &out);
            if out.is_empty() {
                return Err("The edited save could not be put back into its file".into());
            }
        }
        Ok(out)
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        match self.leaves[leaf].kind {
            Kind::F32 => crate::tree::round_f32(v),
            // Money is shown as a decimal number, so `500` and `500.0` are the same amount.
            Kind::CentsF32 | Kind::CentsI32 | Kind::TenthsI32 => v.as_f64().map_or(v, crate::tree::num),
            _ => v,
        }
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        encode(&self.leaves[leaf], v).map(|_| ())
    }

    fn choices(&self, leaf: usize, _view: &Value) -> Option<Arc<Vec<String>>> {
        self.leaves[leaf].names.clone()
    }

    fn reshapes(&self, leaf: usize) -> bool {
        self.leaves[leaf].tag.is_some()
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// Builds the view as nested objects while recording where each editable value lives.
pub struct Builder<'a> {
    pub d: &'a [u8],
    pub big_endian: bool,
    view: Map<String, Value>,
    leaves: Vec<Leaf>,
    editable: HashMap<String, usize>,
    wrap: Option<(Arc<Vec<u8>>, Wrap)>,
}

impl<'a> Builder<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        Self { d, big_endian: false, view: Map::new(), leaves: vec![], editable: HashMap::new(), wrap: None }
    }

    fn slot(&mut self, path: &[&str]) -> Option<&mut Map<String, Value>> {
        let mut m = &mut self.view;
        for k in &path[..path.len() - 1] {
            m = m.entry(k.to_string()).or_insert_with(|| Value::Object(Map::new())).as_object_mut()?;
        }
        Some(m)
    }

    /// A read-only value.
    pub fn info(&mut self, path: &[&str], v: impl Into<Value>) {
        let last = path[path.len() - 1].to_string();
        if let Some(m) = self.slot(path) {
            m.insert(last, v.into());
        }
    }

    /// An editable value at `at`; returns it (None if it's outside the file).
    pub fn field(&mut self, path: &[&str], at: usize, kind: Kind) -> Option<Value> {
        self.field_with(path, at, kind, None, None)
    }

    pub fn ranged(&mut self, path: &[&str], at: usize, kind: Kind, lo: i64, hi: i64) -> Option<Value> {
        self.field_with(path, at, kind, Some((lo, hi)), None)
    }

    pub fn named(&mut self, path: &[&str], at: usize, kind: Kind, names: &[&str]) -> Option<Value> {
        let names: Arc<Vec<String>> = Arc::new(names.iter().map(|s| s.to_string()).collect());
        self.field_with(path, at, kind, Some((0, names.len() as i64 - 1)), Some(names))
    }

    /// A value that can only be one of `options` (name, raw value), shown as a drop-down.
    /// The current value must be one of them; otherwise nothing is added.
    pub fn pick(&mut self, path: &[&str], at: usize, kind: Kind, options: &[(String, u64)]) -> Option<Value> {
        let raw = read(self.d, at, kind, self.big_endian)?.as_u64()?;
        let i = options.iter().position(|(_, v)| *v == raw)?;
        let names: Arc<Vec<String>> = Arc::new(options.iter().map(|(n, _)| n.clone()).collect());
        let values: Arc<Vec<u64>> = Arc::new(options.iter().map(|(_, v)| *v).collect());
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        let id = self.leaves.len();
        self.leaves.push(Leaf { at, kind, big_endian: self.big_endian, range: None, names: Some(names), also: vec![], also_as: vec![], also_less: vec![], values: Some(values), tag: None, bits: None });
        self.editable.insert(ptr, id);
        let last = path[path.len() - 1].to_string();
        let shown = Value::String(options[i].0.clone());
        self.slot(path)?.insert(last, shown.clone());
        Some(shown)
    }

    /// A choice that isn't stored anywhere yet (e.g. "add this item"): shown as a drop-down
    /// starting at `names[0]`; when it's changed, `tag` and the chosen name go to the `Post`
    /// step given to `finish_with`.
    pub fn option(&mut self, path: &[&str], names: Vec<String>, tag: String) {
        let Some(first) = names.first().cloned() else { return };
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        let id = self.leaves.len();
        self.leaves.push(Leaf { at: 0, kind: Kind::U8, big_endian: false, range: None, names: Some(Arc::new(names)), also: vec![], also_as: vec![], also_less: vec![], values: None, tag: Some(tag.into()), bits: None });
        self.editable.insert(ptr, id);
        let last = path[path.len() - 1].to_string();
        if let Some(m) = self.slot(path) {
            m.insert(last, Value::String(first));
        }
    }

    fn field_with(&mut self, path: &[&str], at: usize, kind: Kind, range: Option<(i64, i64)>, names: Option<Arc<Vec<String>>>) -> Option<Value> {
        let raw = read(self.d, at, kind, self.big_endian)?;
        let shown = match (&names, raw.as_u64()) {
            (Some(n), Some(i)) if (i as usize) < n.len() => Value::String(n[i as usize].clone()),
            (Some(_), Some(_)) => {
                // An out-of-list value stays a plain number (and read-only).
                self.info(path, raw.clone());
                return Some(raw);
            }
            _ => raw.clone(),
        };
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        let id = self.leaves.len();
        self.leaves.push(Leaf { at, kind, big_endian: self.big_endian, range, names, also: vec![], also_as: vec![], also_less: vec![], values: None, tag: None, bits: None });
        self.editable.insert(ptr, id);
        let last = path[path.len() - 1].to_string();
        self.slot(path)?.insert(last, shown);
        Some(raw)
    }

    /// An editable bit field of the value at `at`: `width` bits from `shift`, shown as
    /// `bits + bias` and limited to `lo..=hi` (shown values). The other bits stay as they are.
    #[allow(clippy::too_many_arguments)]
    pub fn bits(&mut self, path: &[&str], at: usize, kind: Kind, shift: u32, width: u32, bias: i64, lo: i64, hi: i64) -> Option<Value> {
        let raw = read(self.d, at, kind, self.big_endian)?.as_u64()?;
        let shown = Value::from(((raw >> shift) & ((1u64 << width) - 1)) as i64 + bias);
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        let id = self.leaves.len();
        self.leaves.push(Leaf { at, kind, big_endian: self.big_endian, range: Some((lo, hi)), names: None, also: vec![], also_as: vec![], also_less: vec![], values: None, tag: None, bits: Some((shift, width, bias)) });
        self.editable.insert(ptr, id);
        let last = path[path.len() - 1].to_string();
        self.slot(path)?.insert(last, shown.clone());
        Some(shown)
    }

    /// Like `pick`, for a bit field (`width` bits from `shift`) of the value at `at`.
    pub fn pick_bits(&mut self, path: &[&str], at: usize, kind: Kind, shift: u32, width: u32, options: &[(String, u64)]) -> Option<Value> {
        let raw = (read(self.d, at, kind, self.big_endian)?.as_u64()? >> shift) & ((1u64 << width) - 1);
        let i = options.iter().position(|(_, v)| *v == raw)?;
        let names: Arc<Vec<String>> = Arc::new(options.iter().map(|(n, _)| n.clone()).collect());
        let values: Arc<Vec<u64>> = Arc::new(options.iter().map(|(_, v)| *v).collect());
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        let id = self.leaves.len();
        self.leaves.push(Leaf { at, kind, big_endian: self.big_endian, range: None, names: Some(names), also: vec![], also_as: vec![], also_less: vec![], values: Some(values), tag: None, bits: Some((shift, width, 0)) });
        self.editable.insert(ptr, id);
        let last = path[path.len() - 1].to_string();
        let shown = Value::String(options[i].0.clone());
        self.slot(path)?.insert(last, shown.clone());
        Some(shown)
    }

    /// Writes the value last added at `path` to `at` as well (a copy the game keeps).
    pub fn mirror(&mut self, path: &[&str], at: usize) {
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        if let Some(&id) = self.editable.get(&ptr) {
            if at + self.leaves[id].kind.size() <= self.d.len() {
                self.leaves[id].also.push(at);
            }
        }
    }

    /// Like `mirror`, for a copy the game keeps as another type (`kind`).
    pub fn mirror_as(&mut self, path: &[&str], at: usize, kind: Kind) {
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        if let Some(&id) = self.editable.get(&ptr) {
            if at + kind.size() <= self.d.len() {
                self.leaves[id].also_as.push((at, kind));
            }
        }
    }

    /// Writes the value last added at `path` to `at` as well, less `less` (a base value the
    /// game keeps under a bonus), in the same type.
    pub fn mirror_less(&mut self, path: &[&str], at: usize, less: i64) {
        let ptr: String = path.iter().map(|k| format!("/{}", esc(k))).collect();
        if let Some(&id) = self.editable.get(&ptr) {
            if at + self.leaves[id].kind.size() <= self.d.len() && self.leaves[id].bits.is_none() && self.leaves[id].names.is_none() {
                self.leaves[id].also_less.push((at, less));
            }
        }
    }

    /// True when no editable value was added.
    pub fn is_empty(&self) -> bool {
        self.leaves.is_empty()
    }

    /// The bytes given to `Builder::new` were taken out of `outer`; edits are put back with `put`.
    pub fn inside(&mut self, outer: &[u8], put: Wrap) {
        self.wrap = Some((Arc::new(outer.to_vec()), put));
    }

    pub fn finish(self, kind_name: &str, checksum: Checksum) -> TreeDoc {
        self.finish_with(kind_name, checksum, None)
    }

    pub fn finish_with(self, kind_name: &str, checksum: Checksum, post: Option<Post>) -> TreeDoc {
        let backend = FieldsBackend { wrap: self.wrap, data: Arc::new(self.d.to_vec()), leaves: self.leaves, checksum, post };
        TreeDoc::new(Value::Object(self.view), self.editable, kind_name, Box::new(backend))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_in_place_and_fixes_crc() {
        let mut d = vec![1u8, 0, 0, 0, 0, 0, 0x80, 0x3F, 2, 0, 0, 0, 0];
        let n = d.len() - 4;
        let crc = crate::fmt::crc32_bzip2(&d[..n]);
        d[n..].copy_from_slice(&crc.to_le_bytes());
        let mut b = Builder::new(&d);
        assert_eq!(b.field(&["A", "n"], 0, Kind::I32), Some(Value::from(1)));
        b.field(&["A", "f"], 4, Kind::F32);
        b.named(&["mode"], 8, Kind::U8, &["Easy", "Normal", "Hard"]);
        let mut doc = b.finish("test", Checksum::TrailingBzip2);
        assert_eq!(doc.view.pointer("/mode"), Some(&Value::from("Hard")));
        assert!(doc.set("/mode", Value::from("Sideways")).is_err());
        doc.set("/A/n", Value::from(500)).unwrap();
        doc.set("/mode", Value::from("Easy")).unwrap();
        // A pick list writes the raw value of the chosen name.
        let mut b = Builder::new(&[7, 0, 0, 0]);
        b.pick(&["level"], 0, Kind::U32, &[("Level 1".into(), 5), ("Level 2".into(), 7), ("Level 3".into(), 9)]);
        let mut p = b.finish("pick", Checksum::None);
        assert_eq!(p.view.pointer("/level"), Some(&Value::from("Level 2")));
        p.set("/level", Value::from("Level 3")).unwrap();
        assert_eq!(p.to_bytes().unwrap(), vec![9, 0, 0, 0]);
        // A virtual choice reaches the post step and can change the layout.
        fn grow(out: &mut Vec<u8>, chosen: &[(Arc<str>, String)]) -> Result<(), String> {
            for (tag, name) in chosen {
                if name == "Add" {
                    out.extend(tag.as_bytes());
                }
            }
            Ok(())
        }
        let mut b = Builder::new(&[1]);
        b.option(&["add", "x"], vec!["Don't add".into(), "Add".into()], "X".into());
        let mut v = b.finish_with("virtual", Checksum::None, Some(grow));
        assert!(v.set("/add/x", Value::from("Maybe")).is_err());
        v.set("/add/x", Value::from("Add")).unwrap();
        assert_eq!(v.to_bytes().unwrap(), vec![1, b'X']);
        // Bit fields keep the bits around them; `Touched` hears where values were written.
        fn mark(out: &mut Vec<u8>, at: &[usize]) {
            out[3] = at.len() as u8;
        }
        let mut b = Builder::new(&[0xB4, 0x12, 0, 0]);
        assert_eq!(b.bits(&["qty"], 0, Kind::U16, 11, 5, 1, 1, 30), Some(Value::from(3)));
        b.pick_bits(&["id"], 0, Kind::U16, 0, 9, &[("Herb".into(), 0xB4), ("Nut".into(), 0xB5)]);
        let mut bf = b.finish("bits", Checksum::Touched(mark));
        assert!(bf.set("/qty", Value::from(31)).is_err());
        bf.set("/qty", Value::from(30)).unwrap();
        bf.set("/id", Value::from("Nut")).unwrap();
        assert_eq!(bf.to_bytes().unwrap(), vec![0xB5, 0xEA, 0, 2]);
        let out = doc.to_bytes().unwrap();
        assert_eq!(&out[..4], &500i32.to_le_bytes());
        assert_eq!(out[8], 0);
        let crc = crate::fmt::crc32_bzip2(&out[..n]);
        assert_eq!(&out[n..], &crc.to_le_bytes());
    }
}
