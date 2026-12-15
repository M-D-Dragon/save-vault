//! Nine Sols saves (`flags.sav`): after the raw deflate layer the data is a MessagePack
//! array of three: the format version, a text holding the slot's summary as JSON (gold,
//! level, experience, play time, ...), and a map of the game's flags.
//!
//! The summary is opened as values of its own; saving writes it as compact JSON text again
//! (numbers keep the digits they had). Every other edited value is patched in place, keeping the
//! width the game wrote it with, so the rest of the file stays byte for byte as it was.

use crate::tree::{child, int_in, num, unique_key, Backend, Patches, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The inflated data starts with a 3-element array: an integer, then a text that is a JSON object.
pub fn looks(d: &[u8]) -> bool {
    if d.len() < 8 || d[0] != 0x93 || d[1] > 0x7f {
        return false;
    }
    let start = match d[2] {
        0xd9 => 4,
        0xda => 5,
        0xdb => 7,
        0xa0..=0xbf => 3,
        _ => return false,
    };
    d.get(start) == Some(&b'{')
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Bool,
    /// The format byte the number was written with.
    Int(u8),
    F32,
    F64,
    Str,
}

#[derive(Clone, Debug)]
enum Target {
    /// A scalar at this byte range of the data.
    Pack { start: usize, end: usize, kind: Kind },
    /// Key path into the summary JSON.
    Head(Vec<String>),
}

#[derive(Clone, Debug)]
struct NineSolsBackend {
    raw: Vec<u8>,
    /// Byte range of the summary text element.
    head_span: (usize, usize),
    head: Value,
    targets: Vec<Target>,
    /// Slot leaf -> (slot pointer, pointer of the flag that holds the same number).
    mirrors: HashMap<usize, (String, String)>,
}

fn head_mut<'a>(v: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    let mut cur = v;
    for k in path {
        cur = match cur {
            Value::Object(m) => m.get_mut(k)?,
            Value::Array(a) => a.get_mut(k.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn str_bytes(t: &str, at_least: u8) -> Vec<u8> {
    let b = t.as_bytes();
    let mut out = Vec::with_capacity(b.len() + 5);
    if b.len() < 32 && at_least == 0 {
        out.push(0xa0 | b.len() as u8);
    } else if b.len() < 256 && at_least <= 0xd9 {
        out.extend([0xd9, b.len() as u8]);
    } else if b.len() < 65536 && at_least <= 0xda {
        out.push(0xda);
        out.extend((b.len() as u16).to_be_bytes());
    } else {
        out.push(0xdb);
        out.extend((b.len() as u32).to_be_bytes());
    }
    out.extend(b);
    out
}

fn int_bytes(fmt: u8, n: i128) -> Result<Vec<u8>, String> {
    let range = |lo: i128, hi: i128| if n < lo || n > hi { Err(format!("this number must be between {lo} and {hi}")) } else { Ok(()) };
    Ok(match fmt {
        0x00..=0x7f | 0xe0..=0xff => {
            // A fixint holds only -32..=127; widen the way the game does for larger values.
            if (-32..=127).contains(&n) {
                vec![n as i8 as u8]
            } else if (-32768..=32767).contains(&n) {
                [&[0xd1][..], &(n as i16).to_be_bytes()].concat()
            } else {
                range(i32::MIN as i128, i32::MAX as i128)?;
                [&[0xd2][..], &(n as i32).to_be_bytes()].concat()
            }
        }
        0xcc => {
            range(0, u8::MAX as i128)?;
            vec![0xcc, n as u8]
        }
        0xcd => {
            range(0, u16::MAX as i128)?;
            [&[0xcd][..], &(n as u16).to_be_bytes()].concat()
        }
        0xce => {
            range(0, u32::MAX as i128)?;
            [&[0xce][..], &(n as u32).to_be_bytes()].concat()
        }
        0xcf => {
            range(0, u64::MAX as i128)?;
            [&[0xcf][..], &(n as u64).to_be_bytes()].concat()
        }
        0xd0 => {
            range(i8::MIN as i128, i8::MAX as i128)?;
            vec![0xd0, n as i8 as u8]
        }
        0xd1 => {
            range(i16::MIN as i128, i16::MAX as i128)?;
            [&[0xd1][..], &(n as i16).to_be_bytes()].concat()
        }
        0xd2 => {
            range(i32::MIN as i128, i32::MAX as i128)?;
            [&[0xd2][..], &(n as i32).to_be_bytes()].concat()
        }
        _ => {
            range(i64::MIN as i128, i64::MAX as i128)?;
            [&[0xd3][..], &(n as i64).to_be_bytes()].concat()
        }
    })
}

fn pack_bytes(kind: Kind, v: &Value) -> Result<Vec<u8>, String> {
    Ok(match kind {
        Kind::Bool => vec![if v.as_bool().ok_or("must be on/off")? { 0xc3 } else { 0xc2 }],
        Kind::Int(f) => int_bytes(f, int_in(v, i64::MIN as i128, u64::MAX as i128, "this number")?)?,
        Kind::F32 => [&[0xca][..], &(v.as_f64().filter(|f| f.is_finite()).ok_or("must be a number")? as f32).to_be_bytes()].concat(),
        Kind::F64 => [&[0xcb][..], &v.as_f64().filter(|f| f.is_finite()).ok_or("must be a number")?.to_be_bytes()].concat(),
        Kind::Str => str_bytes(v.as_str().ok_or("must be text")?, 0xd9),
    })
}

fn convert_head(orig: &Value, v: &Value) -> Result<Value, String> {
    Ok(match orig {
        Value::Bool(_) => Value::Bool(v.as_bool().ok_or("must be on/off")?),
        Value::String(_) => Value::String(v.as_str().ok_or("must be text")?.to_string()),
        Value::Number(n) => {
            if n.is_f64() || n.to_string().contains(['.', 'e', 'E']) {
                let f = v.as_f64().filter(|f| f.is_finite()).ok_or("must be a number")?;
                num(f)
            } else {
                let i = int_in(v, i32::MIN as i128, i32::MAX as i128, "this number")?;
                Value::from(i as i64)
            }
        }
        _ => return Err("this value can't be edited".into()),
    })
}

impl Backend for NineSolsBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let mut head = self.head.clone();
        let mut head_changed = false;
        let mut p = Patches::default();
        for (id, v) in changes {
            match self.targets.get(*id).ok_or("couldn't locate an edited value")? {
                Target::Pack { start, end, kind } => p.add(*start, *end, pack_bytes(*kind, v)?),
                Target::Head(path) => {
                    let slot = head_mut(&mut head, path).ok_or("couldn't locate an edited value")?;
                    *slot = convert_head(slot, v)?;
                    head_changed = true;
                }
            }
        }
        if head_changed {
            let text = serde_json::to_string(&head).map_err(|e| e.to_string())?;
            let fmt = self.raw[self.head_span.0];
            p.add(self.head_span.0, self.head_span.1, str_bytes(&text, if fmt >= 0xd9 { fmt } else { 0 }));
        }
        p.apply(&self.raw)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        match self.targets.get(leaf).ok_or("missing value")? {
            Target::Pack { kind, .. } => pack_bytes(*kind, v).map(|_| ()),
            Target::Head(p) => {
                let mut h = self.head.clone();
                convert_head(head_mut(&mut h, p).ok_or("missing value")?, v).map(|_| ())
            }
        }
    }

    fn derived(&self, leaf: usize, view: &Value) -> Vec<(String, Value)> {
        let Some((slot, flag)) = self.mirrors.get(&leaf) else { return vec![] };
        match view.pointer(slot).and_then(Value::as_f64) {
            Some(f) => vec![(flag.clone(), num(f))],
            None => vec![],
        }
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        match self.targets.get(leaf) {
            Some(Target::Pack { kind: Kind::F32, .. }) => crate::tree::round_f32(v),
            _ => v,
        }
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// A MessagePack reader that remembers where each scalar sits.
struct Walk<'a> {
    d: &'a [u8],
    pos: usize,
    targets: Vec<Target>,
    editable: HashMap<String, usize>,
    depth: usize,
}

impl Walk<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.d.len()).ok_or("the save ends early")?;
        let s = &self.d[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn be(&mut self, n: usize) -> Result<u64, String> {
        Ok(self.take(n)?.iter().fold(0u64, |a, b| (a << 8) | *b as u64))
    }

    fn leaf(&mut self, ptr: &str, start: usize, kind: Kind) {
        self.editable.insert(ptr.to_string(), self.targets.len());
        self.targets.push(Target::Pack { start, end: self.pos, kind });
    }

    fn text(&mut self, len: usize) -> Result<String, String> {
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| "text isn't UTF-8".to_string())
    }

    fn value(&mut self, ptr: &str) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > 64 {
            return Err("nested too deeply".into());
        }
        let start = self.pos;
        let f = self.take(1)?[0];
        let v = match f {
            0x00..=0x7f => {
                self.leaf(ptr, start, Kind::Int(f));
                Value::from(f as i64)
            }
            0xe0..=0xff => {
                self.leaf(ptr, start, Kind::Int(f));
                Value::from(f as i8 as i64)
            }
            0xc0 => Value::Null,
            0xc2 | 0xc3 => {
                self.leaf(ptr, start, Kind::Bool);
                Value::Bool(f == 0xc3)
            }
            0xcc..=0xcf => {
                let n = self.be(1 << (f - 0xcc))?;
                self.leaf(ptr, start, Kind::Int(f));
                Value::from(n)
            }
            0xd0..=0xd3 => {
                let w = 1usize << (f - 0xd0);
                let raw = self.be(w)?;
                let n = ((raw << (64 - 8 * w)) as i64) >> (64 - 8 * w);
                self.leaf(ptr, start, Kind::Int(f));
                Value::from(n)
            }
            0xca => {
                let b = self.be(4)? as u32;
                self.leaf(ptr, start, Kind::F32);
                crate::tree::f32_value(f32::from_bits(b))
            }
            0xcb => {
                let b = self.be(8)?;
                self.leaf(ptr, start, Kind::F64);
                num(f64::from_bits(b))
            }
            0xa0..=0xbf | 0xd9..=0xdb => {
                let len = match f {
                    0xd9 => self.be(1)?,
                    0xda => self.be(2)?,
                    0xdb => self.be(4)?,
                    _ => (f & 0x1f) as u64,
                } as usize;
                let t = self.text(len)?;
                self.leaf(ptr, start, Kind::Str);
                Value::String(t)
            }
            0xc4..=0xc6 => {
                let len = self.be(1 << (f - 0xc4))? as usize;
                self.take(len)?;
                Value::String(format!("<{len} bytes of data>"))
            }
            0x90..=0x9f | 0xdc | 0xdd => {
                let n = match f {
                    0xdc => self.be(2)?,
                    0xdd => self.be(4)?,
                    _ => (f & 0x0f) as u64,
                } as usize;
                let mut out = vec![];
                for i in 0..n {
                    out.push(self.value(&format!("{ptr}/{i}"))?);
                }
                Value::Array(out)
            }
            0x80..=0x8f | 0xde | 0xdf => {
                let n = match f {
                    0xde => self.be(2)?,
                    0xdf => self.be(4)?,
                    _ => (f & 0x0f) as u64,
                } as usize;
                let mut out = Map::new();
                for _ in 0..n {
                    let kf = *self.d.get(self.pos).ok_or("the save ends early")?;
                    if !matches!(kf, 0xa0..=0xbf | 0xd9..=0xdb) {
                        return Err("a key isn't text".into());
                    }
                    let ks = self.pos;
                    self.pos += 1;
                    let len = match kf {
                        0xd9 => self.be(1)?,
                        0xda => self.be(2)?,
                        0xdb => self.be(4)?,
                        _ => (kf & 0x1f) as u64,
                    } as usize;
                    let key = self.text(len)?;
                    let _ = ks;
                    let key = unique_key(&out, &key);
                    let child_ptr = child(ptr, &key);
                    let v = self.value(&child_ptr)?;
                    out.insert(key, v);
                }
                Value::Object(out)
            }
            _ => return Err("a MessagePack type this save doesn't use".into()),
        };
        self.depth -= 1;
        Ok(v)
    }
}

struct HeadWalk {
    targets: Vec<Target>,
    editable: HashMap<String, usize>,
}

impl HeadWalk {
    fn go(&mut self, v: &Value, ptr: &str, path: &mut Vec<String>) -> Value {
        match v {
            Value::Object(m) => {
                let mut out = Map::new();
                for (k, c) in m {
                    path.push(k.clone());
                    let r = self.go(c, &child(ptr, k), path);
                    path.pop();
                    out.insert(k.clone(), r);
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(
                a.iter()
                    .enumerate()
                    .map(|(i, c)| {
                        path.push(i.to_string());
                        let r = self.go(c, &format!("{ptr}/{i}"), path);
                        path.pop();
                        r
                    })
                    .collect(),
            ),
            Value::Null => Value::Null,
            other => {
                self.editable.insert(ptr.to_string(), self.targets.len());
                self.targets.push(Target::Head(path.clone()));
                other.clone()
            }
        }
    }
}

/// Slot numbers the game also keeps as float flags (by the flag's id).
const MIRRORED: [(&str, &str); 5] = [
    ("gold", "0b9cad677208a48d8a2b14cd0dd2b6e8"),
    ("level", "9eca9107643954c6182535b9dc0157cf"),
    ("exp", "9a165851471e9497289dcbaa55f7a3ae"),
    ("skillPointLeft", "537cdb0ffcf1646438bd266428fc7cbb"),
    ("totalSkillLevel", "ed9386f2fc8944507b516042d2ebaee4"),
];

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Nine Sols save".into());
    }
    let mut w = Walk { d, pos: 1, targets: vec![], editable: HashMap::new(), depth: 0 };
    let ver = w.value("/version")?;
    // The summary text: read without making it a leaf of its own (it is opened as values).
    let head_start = w.pos;
    let hf = d[head_start];
    w.pos += 1;
    let len = match hf {
        0xd9 => w.be(1)?,
        0xda => w.be(2)?,
        0xdb => w.be(4)?,
        _ => (hf & 0x1f) as u64,
    } as usize;
    let text = w.text(len)?;
    let head_end = w.pos;
    let head: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if !head.is_object() || serde_json::to_string(&head).map_err(|e| e.to_string())? != text {
        return Err("the slot summary doesn't read back as the same text".into());
    }
    let flags = w.value("/flags")?;
    if w.pos != d.len() || !flags.is_object() {
        return Err("not a Nine Sols save".into());
    }
    // Leaves found so far belong to the version and the flags; the summary's come after them.
    let mut hw = HeadWalk { targets: std::mem::take(&mut w.targets), editable: std::mem::take(&mut w.editable) };
    let slot = hw.go(&head, "/slot", &mut vec![]);
    let mut view = Map::new();
    view.insert("version".into(), ver);
    view.insert("slot".into(), slot);
    view.insert("flags".into(), flags);
    let view = Value::Object(view);
    // The slot summary's numbers are also kept as flags; they are changed together.
    let mut mirrors = HashMap::new();
    for (key, id) in MIRRORED {
        let slot = format!("/slot/{key}");
        let flag = format!("/flags/{id}ScriptableDataFloat/field");
        let same = matches!((view.pointer(&slot).and_then(Value::as_f64), view.pointer(&flag).and_then(Value::as_f64)), (Some(a), Some(b)) if a == b);
        if let (true, Some(&leaf)) = (same, hw.editable.get(&slot)) {
            mirrors.insert(leaf, (slot, flag));
        }
    }
    let backend = NineSolsBackend { raw: d.to_vec(), head_span: (head_start, head_end), head, targets: hw.targets, mirrors };
    Ok(TreeDoc::new(view, hw.editable, "Nine Sols save", Box::new(backend)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmpv::Value as M;

    fn sample() -> Vec<u8> {
        let head = r#"{"exist":true,"lastPos":{"x":-6168.0,"y":-1712.5,"z":0.0},"gold":1213,"level":11,"exp":1890,"playTime":86630.25}"#;
        let flags = M::Map(vec![
            (M::from("aa11GameFlagTutorial"), M::Map(vec![(M::from("unlocked"), M::Boolean(true)), (M::from("acquired"), M::Boolean(false))])),
            (M::from("bb22GameFlagBoss"), M::Map(vec![(M::from("unlocked"), M::Boolean(false))])),
        ]);
        let tree = M::Array(vec![M::from(1), M::from(head), flags]);
        let mut out = vec![];
        rmpv::encode::write_value(&mut out, &tree).unwrap();
        out
    }

    #[test]
    fn round_trip_and_edit() {
        let raw = sample();
        assert!(looks(&raw));
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        assert_eq!(doc.view.pointer("/slot/gold").unwrap(), 1213);
        doc.set("/slot/gold", Value::from(99999)).unwrap();
        doc.set("/slot/level", Value::from(40)).unwrap();
        doc.set("/flags/bb22GameFlagBoss/unlocked", Value::Bool(true)).unwrap();
        let out = doc.to_bytes().unwrap();
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/slot/gold").unwrap(), 99999);
        assert_eq!(again.view.pointer("/slot/level").unwrap(), 40);
        assert_eq!(again.view.pointer("/flags/bb22GameFlagBoss/unlocked").unwrap(), true);
        // Untouched numbers keep their digits.
        let text = String::from_utf8_lossy(&out).to_string();
        assert!(text.contains(r#""x":-6168.0"#) && text.contains(r#""playTime":86630.25"#));
        assert!(doc.set("/slot/gold", Value::from("many")).is_err());
    }

    #[test]
    fn keeps_the_width_the_game_wrote() {
        // [1, "{\"gold\":5}", {"field": {"n": int32 0, "f": float32 1.5}}]
        let mut raw = vec![0x93, 0x01, 0xa0 | 10];
        raw.extend(br#"{"gold":5}"#);
        raw.extend([0x81, 0xa5]);
        raw.extend(b"field");
        raw.extend([0x82, 0xa1, b'n', 0xd2, 0, 0, 0, 0, 0xa1, b'f', 0xca, 0x3f, 0xc0, 0, 0]);
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        assert_eq!(doc.view.pointer("/flags/field/f").unwrap().as_f64(), Some(1.5));
        doc.set("/flags/field/n", Value::from(70000)).unwrap();
        doc.set("/slot/gold", Value::from(123456)).unwrap();
        let out = doc.to_bytes().unwrap();
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/flags/field/n").unwrap(), 70000);
        assert_eq!(again.view.pointer("/slot/gold").unwrap(), 123456);
        assert!(out.windows(5).any(|w| w == [0xd2, 0, 1, 0x11, 0x70]), "stays a 32-bit number");
        assert!(doc.set("/flags/field/n", Value::from(i64::MAX)).is_err());
    }

    #[test]
    fn gold_is_changed_where_the_game_keeps_it_twice() {
        let flag_key = "0b9cad677208a48d8a2b14cd0dd2b6e8ScriptableDataFloat";
        let flags = M::Map(vec![(M::from(flag_key), M::Map(vec![(M::from("field"), M::F32(5.0))]))]);
        let tree = M::Array(vec![M::from(1), M::from(r#"{"gold":5,"level":2}"#), flags]);
        let mut raw = vec![];
        rmpv::encode::write_value(&mut raw, &tree).unwrap();
        let mut doc = parse(&raw).unwrap();
        doc.set("/slot/gold", Value::from(777)).unwrap();
        let again = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(again.view.pointer("/slot/gold").unwrap(), 777);
        assert_eq!(again.view.pointer(&format!("/flags/{flag_key}/field")).unwrap().as_f64(), Some(777.0));
    }

    #[test]
    fn rejects_other_data() {
        assert!(!looks(b"\x93\x01\x02\x03\x04\x05\x06\x07\x08"));
        assert!(parse(b"{\"gold\":1}").is_err());
    }
}
