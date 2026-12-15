//! Unity games that store their save with the Odin Serializer's binary format (Spiritfarer,
//! Big Ambitions, BALL x PIT): a stream of tagged entries, `02 2F 00 00 00 00 01 <len> <UTF-16
//! type name>` first. Nodes hold named fields (strings, numbers, nested nodes), arrays, and
//! back-references to nodes that were written earlier.
//!
//! Numbers, flags and text are shown as values and edited in place: the stream has no sizes or
//! offsets, so a changed number keeps its width and a changed text only changes its own length
//! prefix. Everything else is copied back byte for byte. Back-references and the few types with
//! no useful editor (decimals, GUIDs, characters) are shown as text and stay read-only.

use crate::tree::{child, f32_value, int_in, num, round_f32, unique_key, Backend, Patches, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The data starts with a reference node whose type name is the first entry.
pub fn looks(d: &[u8]) -> bool {
    d.len() > 16 && d[0] == 2 && d[1] == 0x2F && d[2..6] == [0, 0, 0, 0] && d[6] <= 1 && {
        let n = i32::from_le_bytes([d[7], d[8], d[9], d[10]]);
        (1..=512).contains(&n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Bool,
    /// Text; true when it is stored as UTF-16.
    Str(bool),
}

#[derive(Clone, Copy, Debug)]
struct Target {
    start: usize,
    end: usize,
    kind: Kind,
}

#[derive(Clone, Debug)]
struct OdinBackend {
    raw: Vec<u8>,
    targets: Vec<Target>,
}

fn encode(kind: Kind, v: &Value) -> Result<Vec<u8>, String> {
    let ranged = |lo: i128, hi: i128| int_in(v, lo, hi, "this number");
    Ok(match kind {
        Kind::I8 => vec![ranged(i8::MIN as i128, i8::MAX as i128)? as i8 as u8],
        Kind::U8 => vec![ranged(0, u8::MAX as i128)? as u8],
        Kind::I16 => (ranged(i16::MIN as i128, i16::MAX as i128)? as i16).to_le_bytes().to_vec(),
        Kind::U16 => (ranged(0, u16::MAX as i128)? as u16).to_le_bytes().to_vec(),
        Kind::I32 => (ranged(i32::MIN as i128, i32::MAX as i128)? as i32).to_le_bytes().to_vec(),
        Kind::U32 => (ranged(0, u32::MAX as i128)? as u32).to_le_bytes().to_vec(),
        Kind::I64 => (ranged(i64::MIN as i128, i64::MAX as i128)? as i64).to_le_bytes().to_vec(),
        Kind::U64 => (ranged(0, u64::MAX as i128)? as u64).to_le_bytes().to_vec(),
        Kind::F32 => {
            let f = v.as_f64().filter(|f| f.is_finite()).ok_or("must be a number")?;
            if f.abs() > f32::MAX as f64 {
                return Err("this number is too large".into());
            }
            (f as f32).to_le_bytes().to_vec()
        }
        Kind::F64 => v.as_f64().filter(|f| f.is_finite()).ok_or("must be a number")?.to_le_bytes().to_vec(),
        Kind::Bool => vec![v.as_bool().ok_or("must be on/off")? as u8],
        Kind::Str(wide) => {
            let t = v.as_str().ok_or("must be text")?;
            if t.chars().count() > 1_000_000 {
                return Err("this text is too long".into());
            }
            if !wide && t.chars().all(|c| (c as u32) < 256) {
                let mut out = vec![0u8];
                out.extend((t.chars().count() as i32).to_le_bytes());
                out.extend(t.chars().map(|c| c as u32 as u8));
                out
            } else {
                let units: Vec<u16> = t.encode_utf16().collect();
                let mut out = vec![1u8];
                out.extend((units.len() as i32).to_le_bytes());
                out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
                out
            }
        }
    })
}

impl Backend for OdinBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let mut p = Patches::default();
        for (id, v) in changes {
            let t = self.targets.get(*id).ok_or("couldn't locate an edited value")?;
            p.add(t.start, t.end, encode(t.kind, v)?);
        }
        p.apply(&self.raw)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let t = self.targets.get(leaf).ok_or("missing value")?;
        encode(t.kind, v).map(|_| ())
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        match self.targets.get(leaf) {
            Some(Target { kind: Kind::F32, .. }) => round_f32(v),
            _ => v,
        }
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// What the walk found, before the shape of the tree is decided.
enum N {
    Leaf(Value, usize),
    Plain(Value),
    Node(Vec<(Option<String>, N)>),
    Array(Vec<N>),
}

struct Walk<'a> {
    d: &'a [u8],
    pos: usize,
    types: HashMap<i32, String>,
    targets: Vec<Target>,
    depth: usize,
    entries: usize,
}

const MAX_ENTRIES: usize = 20_000_000;
/// Arrays of plain numbers up to this many elements are opened value by value.
const SMALL_ARRAY: usize = 256;

impl Walk<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.d.len()).ok_or("the save ends early")?;
        let s = &self.d[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn i32(&mut self) -> Result<i32, String> {
        let b = self.take(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i64(&mut self) -> Result<i64, String> {
        let b = self.take(8)?;
        Ok(i64::from_le_bytes(b.try_into().map_err(|_| "the save ends early")?))
    }

    /// Returns the text and whether it was stored as UTF-16.
    fn string(&mut self) -> Result<(String, bool), String> {
        let wide = match self.u8()? {
            0 => false,
            1 => true,
            _ => return Err("a text has an unknown encoding".into()),
        };
        let n = self.i32()?;
        if n < 0 {
            return Err("a text has a negative length".into());
        }
        let n = n as usize;
        if wide {
            let b = self.take(n.checked_mul(2).ok_or("a text is too long")?)?;
            let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            Ok((String::from_utf16_lossy(&units), true))
        } else {
            Ok((self.take(n)?.iter().map(|b| *b as char).collect(), false))
        }
    }

    fn type_entry(&mut self) -> Result<Option<String>, String> {
        match self.u8()? {
            0x2F => {
                let id = self.i32()?;
                let (name, _) = self.string()?;
                self.types.insert(id, name.clone());
                Ok(Some(name))
            }
            0x30 => {
                let id = self.i32()?;
                Ok(Some(self.types.get(&id).cloned().ok_or("a type refers to one not yet named")?))
            }
            0x2E => Ok(None),
            _ => Err("expected a type name".into()),
        }
    }

    fn leaf(&mut self, start: usize, kind: Kind, v: Value) -> N {
        self.targets.push(Target { start, end: self.pos, kind });
        N::Leaf(v, self.targets.len() - 1)
    }

    /// A primitive entry whose tag is `code` (15..=46); the name has been read already.
    fn primitive(&mut self, code: u8) -> Result<N, String> {
        let start = self.pos;
        let t = (code - 15) / 2;
        macro_rules! le {
            ($ty:ty, $n:expr) => {{
                let b = self.take($n)?;
                <$ty>::from_le_bytes(b.try_into().map_err(|_| "the save ends early")?)
            }};
        }
        Ok(match t {
            0 => {
                let v = le!(i8, 1);
                self.leaf(start, Kind::I8, Value::from(v))
            }
            1 => {
                let v = le!(u8, 1);
                self.leaf(start, Kind::U8, Value::from(v))
            }
            2 => {
                let v = le!(i16, 2);
                self.leaf(start, Kind::I16, Value::from(v))
            }
            3 => {
                let v = le!(u16, 2);
                self.leaf(start, Kind::U16, Value::from(v))
            }
            4 => {
                let v = le!(i32, 4);
                self.leaf(start, Kind::I32, Value::from(v))
            }
            5 => {
                let v = le!(u32, 4);
                self.leaf(start, Kind::U32, Value::from(v))
            }
            6 => {
                let v = le!(i64, 8);
                self.leaf(start, Kind::I64, Value::from(v))
            }
            7 => {
                let v = le!(u64, 8);
                self.leaf(start, Kind::U64, Value::from(v))
            }
            8 => {
                let v = le!(f32, 4);
                self.leaf(start, Kind::F32, if v.is_finite() { f32_value(v) } else { Value::String(v.to_string()) })
            }
            9 => {
                let v = le!(f64, 8);
                self.leaf(start, Kind::F64, num(v))
            }
            10 => {
                self.take(16)?;
                N::Plain(Value::String("<decimal number>".into()))
            }
            11 => {
                let b = self.take(2)?;
                let u = u16::from_le_bytes([b[0], b[1]]);
                N::Plain(Value::String(char::from_u32(u as u32).map(String::from).unwrap_or_default()))
            }
            12 => {
                let (s, wide) = self.string()?;
                self.leaf(start, Kind::Str(wide), Value::String(s))
            }
            13 => {
                let b = self.take(16)?;
                N::Plain(Value::String(b.iter().map(|x| format!("{x:02x}")).collect()))
            }
            14 => {
                let v = self.u8()?;
                self.leaf(start, Kind::Bool, Value::Bool(v != 0))
            }
            _ => N::Plain(Value::Null),
        })
    }

    fn entry(&mut self, code: u8) -> Result<(Option<String>, N), String> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err("the save is too large".into());
        }
        self.depth += 1;
        if self.depth > 200 {
            return Err("nested too deeply".into());
        }
        let named = code % 2 == 1;
        let r = match code {
            1..=4 => {
                let name = if code == 1 || code == 3 { Some(self.string()?.0) } else { None };
                let ty = self.type_entry()?;
                if code <= 2 {
                    self.i32()?;
                }
                let kids = self.node_body_typed(ty.as_deref())?;
                (name, N::Node(kids))
            }
            6 => {
                let n = self.i64()?;
                if n < 0 || n as u64 > self.d.len() as u64 {
                    return Err("an array has a bad length".into());
                }
                let mut items = Vec::with_capacity((n as usize).min(1 << 16));
                for _ in 0..n {
                    let c = self.u8()?;
                    items.push(self.entry(c)?.1);
                }
                if self.u8()? != 7 {
                    return Err("an array doesn't end where it should".into());
                }
                (None, N::Array(items))
            }
            8 => self.entry_prim_array(None)?,
            9 | 11 | 50 => {
                let name = self.string()?.0;
                let what = match code {
                    9 => format!("<same object as #{}>", self.i32()?),
                    11 => format!("<external object #{}>", self.i32()?),
                    _ => format!("<external object {}>", self.string()?.0),
                };
                (Some(name), N::Plain(Value::String(what)))
            }
            10 | 12 | 51 => {
                let what = match code {
                    10 => format!("<same object as #{}>", self.i32()?),
                    12 => format!("<external object #{}>", self.i32()?),
                    _ => format!("<external object {}>", self.string()?.0),
                };
                (None, N::Plain(Value::String(what)))
            }
            13 => {
                let name = self.string()?.0;
                self.take(16)?;
                (Some(name), N::Plain(Value::String("<external object>".into())))
            }
            14 => {
                self.take(16)?;
                (None, N::Plain(Value::String("<external object>".into())))
            }
            15..=46 => {
                let name = if named { Some(self.string()?.0) } else { None };
                (name, self.primitive(code)?)
            }
            _ => return Err("an entry type this reader doesn't know".into()),
        };
        self.depth -= 1;
        Ok(r)
    }

    fn node_body_typed(&mut self, ty: Option<&str>) -> Result<Vec<(Option<String>, N)>, String> {
        // Primitive arrays (`System.Int32[]` and the like) carry their element type in the node's.
        let mut out = vec![];
        loop {
            let code = self.u8()?;
            if code == 5 {
                return Ok(out);
            }
            let r = if code == 8 { self.entry_prim_array(ty)? } else { self.entry(code)? };
            out.push(r);
        }
    }

    fn entry_prim_array(&mut self, ty: Option<&str>) -> Result<(Option<String>, N), String> {
        let n = self.i32()?;
        let w = self.i32()?;
        if n < 0 || !(1..=16).contains(&w) {
            return Err("a number array has a bad size".into());
        }
        let (n, w) = (n as usize, w as usize);
        let start = self.pos;
        self.take(n.checked_mul(w).ok_or("a number array is too long")?)?;
        Ok((None, self.prim_array(ty, start, n, w)))
    }

    fn prim_array(&mut self, ty: Option<&str>, start: usize, n: usize, w: usize) -> N {
        let name = ty.and_then(|t| t.split(',').next()).unwrap_or("");
        let kind = match (name, w) {
            ("System.SByte[]", 1) => Some(Kind::I8),
            ("System.Byte[]", 1) => Some(Kind::U8),
            ("System.Boolean[]", 1) => Some(Kind::Bool),
            ("System.Int16[]", 2) => Some(Kind::I16),
            ("System.UInt16[]", 2) => Some(Kind::U16),
            ("System.Int32[]", 4) => Some(Kind::I32),
            ("System.UInt32[]", 4) => Some(Kind::U32),
            ("System.Single[]", 4) => Some(Kind::F32),
            ("System.Int64[]", 8) => Some(Kind::I64),
            ("System.UInt64[]", 8) => Some(Kind::U64),
            ("System.Double[]", 8) => Some(Kind::F64),
            _ => None,
        };
        let Some(kind) = kind.filter(|_| n <= SMALL_ARRAY) else {
            return N::Plain(Value::String(format!("<{n} values of {w} byte{}>", if w == 1 { "" } else { "s" })));
        };
        let mut items = Vec::with_capacity(n);
        for i in 0..n {
            let at = start + i * w;
            let b = &self.d[at..at + w];
            let v = match kind {
                Kind::I8 => Value::from(b[0] as i8),
                Kind::U8 => Value::from(b[0]),
                Kind::Bool => Value::Bool(b[0] != 0),
                Kind::I16 => Value::from(i16::from_le_bytes([b[0], b[1]])),
                Kind::U16 => Value::from(u16::from_le_bytes([b[0], b[1]])),
                Kind::I32 => Value::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                Kind::U32 => Value::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                Kind::F32 => {
                    let f = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    if f.is_finite() {
                        f32_value(f)
                    } else {
                        Value::String(f.to_string())
                    }
                }
                Kind::I64 => Value::from(i64::from_le_bytes(b.try_into().unwrap_or([0; 8]))),
                Kind::U64 => Value::from(u64::from_le_bytes(b.try_into().unwrap_or([0; 8]))),
                Kind::F64 => num(f64::from_le_bytes(b.try_into().unwrap_or([0; 8]))),
                Kind::Str(_) => Value::Null,
            };
            self.targets.push(Target { start: at, end: at + w, kind });
            items.push(N::Leaf(v, self.targets.len() - 1));
        }
        N::Array(items)
    }
}

/// Decide the shape: named fields make an object; a node with only unnamed entries (a list, a
/// vector) is its array or its values; unnamed entries beside named ones go under `items`.
fn build(n: N, ptr: &str, editable: &mut HashMap<String, usize>) -> Value {
    match n {
        N::Leaf(v, id) => {
            editable.insert(ptr.to_string(), id);
            v
        }
        N::Plain(v) => v,
        N::Array(items) => Value::Array(items.into_iter().enumerate().map(|(i, c)| build(c, &format!("{ptr}/{i}"), editable)).collect()),
        N::Node(kids) => {
            let (mut named, mut unnamed) = (vec![], vec![]);
            for (k, c) in kids {
                match k {
                    Some(k) => named.push((k, c)),
                    None => unnamed.push(c),
                }
            }
            if named.is_empty() {
                if unnamed.len() == 1 && matches!(unnamed[0], N::Array(_)) {
                    return build(unnamed.pop().unwrap_or(N::Plain(Value::Null)), ptr, editable);
                }
                return build(N::Array(unnamed), ptr, editable);
            }
            let mut out = Map::new();
            for (k, c) in named {
                let key = unique_key(&out, &k);
                let v = build(c, &child(ptr, &key), editable);
                out.insert(key, v);
            }
            if !unnamed.is_empty() {
                let key = unique_key(&out, "items");
                let c = if unnamed.len() == 1 { unnamed.pop().unwrap_or(N::Plain(Value::Null)) } else { N::Array(unnamed) };
                let v = build(c, &child(ptr, &key), editable);
                out.insert(key, v);
            }
            Value::Object(out)
        }
    }
}

/// The root type decides which game's name the kind carries.
fn kind_name(root_type: &str, view: &Value) -> &'static str {
    let head = root_type.split(',').map(str::trim).collect::<Vec<_>>();
    match (head.first().copied(), head.get(1).copied()) {
        (Some("GameInstance"), Some("BigAmbitions")) => "Big Ambitions save",
        (Some("SaveGame"), Some("Assembly-CSharp")) if view.get("_currency").is_some() => "Spiritfarer save",
        (Some("MetaSaveData"), Some("Assembly-CSharp")) if view.get("NumResources").is_some() => "BALL x PIT save",
        _ => "Odin Serializer data",
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not an Odin Serializer save".into());
    }
    let mut w = Walk { d, pos: 0, types: HashMap::new(), targets: vec![], depth: 0, entries: 0 };
    let code = w.u8()?;
    // Peek the root's type name for the kind: it is the first entry after the tag.
    let root_type = {
        let save = w.pos;
        let t = w.type_entry()?.unwrap_or_default();
        w.pos = save;
        w.types.clear();
        t
    };
    let (_, root) = w.entry(code)?;
    if w.pos != d.len() && !(w.pos + 1 == d.len() && d[w.pos] == 0x31) {
        return Err("data after the end of the save".into());
    }
    let mut editable = HashMap::new();
    let view = build(root, "", &mut editable);
    if !view.is_object() {
        return Err("not an Odin Serializer save".into());
    }
    let kind = kind_name(&root_type, &view);
    let backend = OdinBackend { raw: d.to_vec(), targets: w.targets };
    Ok(TreeDoc::new(view, editable, kind, Box::new(backend)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn s16(out: &mut Vec<u8>, t: &str) {
        out.push(1);
        out.extend((t.encode_utf16().count() as i32).to_le_bytes());
        out.extend(t.encode_utf16().flat_map(|u| u.to_le_bytes()));
    }

    pub fn named_int(out: &mut Vec<u8>, name: &str, v: i32) {
        out.push(23);
        s16(out, name);
        out.extend(v.to_le_bytes());
    }

    pub fn named_float(out: &mut Vec<u8>, name: &str, v: f32) {
        out.push(31);
        s16(out, name);
        out.extend(v.to_le_bytes());
    }

    pub fn named_str(out: &mut Vec<u8>, name: &str, v: &str) {
        out.push(39);
        s16(out, name);
        s16(out, v);
    }

    pub fn named_bool(out: &mut Vec<u8>, name: &str, v: bool) {
        out.push(43);
        s16(out, name);
        out.push(v as u8);
    }

    /// Start of the root node: `02`, the type name entry, the node id.
    pub fn root(out: &mut Vec<u8>, ty: &str, id: i32) {
        out.push(2);
        out.push(0x2F);
        out.extend(0i32.to_le_bytes());
        s16(out, ty);
        out.extend(id.to_le_bytes());
    }

    /// A named reference node holding a primitive array.
    pub fn named_prim_array(out: &mut Vec<u8>, name: &str, ty: &str, type_id: i32, node_id: i32, w: i32, data: &[u8]) {
        out.push(1);
        s16(out, name);
        out.push(0x2F);
        out.extend(type_id.to_le_bytes());
        s16(out, ty);
        out.extend(node_id.to_le_bytes());
        out.push(8);
        out.extend((data.len() as i32 / w).to_le_bytes());
        out.extend(w.to_le_bytes());
        out.extend(data);
        out.push(5);
    }

    fn sample() -> Vec<u8> {
        let mut o = vec![];
        root(&mut o, "SaveGame, Assembly-CSharp", 0);
        named_str(&mut o, "_playerName", "Player");
        named_int(&mut o, "_currency", 83685);
        named_float(&mut o, "_realPlayedTime", 21124.359);
        named_bool(&mut o, "flag", true);
        // a list of two ints: node with one unnamed array
        o.push(1);
        s16(&mut o, "_list");
        o.push(0x2F);
        o.extend(1i32.to_le_bytes());
        s16(&mut o, "System.Collections.Generic.List`1[[System.Int32, mscorlib]], mscorlib");
        o.extend(1i32.to_le_bytes());
        o.push(6);
        o.extend(2i64.to_le_bytes());
        for v in [7i32, 9] {
            o.push(24);
            o.extend(v.to_le_bytes());
        }
        o.push(7);
        o.push(5);
        named_prim_array(&mut o, "_res", "System.Int32[], mscorlib", 2, 2, 4, &[5, 0, 0, 0, 6, 0, 0, 0]);
        // a back reference
        o.push(9);
        s16(&mut o, "_again");
        o.extend(1i32.to_le_bytes());
        o.push(5);
        o
    }

    #[test]
    fn reads_values_and_round_trips() {
        let raw = sample();
        assert!(looks(&raw));
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.kind_name, "Spiritfarer save");
        assert_eq!(doc.to_bytes().unwrap(), raw);
        assert_eq!(doc.view.pointer("/_currency").unwrap(), 83685);
        assert_eq!(doc.view.pointer("/_playerName").unwrap(), "Player");
        assert_eq!(doc.view.pointer("/_list/1").unwrap(), 9);
        assert_eq!(doc.view.pointer("/_res/1").unwrap(), 6);
        assert!(doc.view.pointer("/_again").unwrap().as_str().unwrap().contains("#1"));
        assert!(!doc.editable.contains_key("/_again"));
    }

    #[test]
    fn edits_are_patched_in_place() {
        let raw = sample();
        let mut doc = parse(&raw).unwrap();
        doc.set("/_currency", Value::from(999999)).unwrap();
        doc.set("/_playerName", Value::from("A longer name")).unwrap();
        doc.set("/_res/0", Value::from(77)).unwrap();
        doc.set("/_list/0", Value::from(-3)).unwrap();
        doc.set("/flag", Value::Bool(false)).unwrap();
        doc.set("/_realPlayedTime", Value::from(1.5)).unwrap();
        let out = doc.to_bytes().unwrap();
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/_currency").unwrap(), 999999);
        assert_eq!(again.view.pointer("/_playerName").unwrap(), "A longer name");
        assert_eq!(again.view.pointer("/_res/0").unwrap(), 77);
        assert_eq!(again.view.pointer("/_res/1").unwrap(), 6);
        assert_eq!(again.view.pointer("/_list/0").unwrap(), -3);
        assert_eq!(again.view.pointer("/flag").unwrap(), false);
        assert_eq!(again.view.pointer("/_realPlayedTime").unwrap().as_f64(), Some(1.5));
        assert!(doc.set("/_currency", Value::from(i64::MAX)).is_err());
        assert!(doc.set("/_currency", Value::from("many")).is_err());
        assert!(doc.set("/_res/1", Value::from(0.5)).is_err());
    }

    #[test]
    fn other_data_is_not_taken() {
        assert!(!looks(b"{\"a\": 1}"));
        let mut raw = sample();
        raw.truncate(raw.len() - 3);
        assert!(parse(&raw).is_err());
    }
}
