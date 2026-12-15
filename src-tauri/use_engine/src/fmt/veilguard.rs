//! Dragon Age: The Veilguard saves (`*.csav`). The format follows bw_save_game by Tim
//! Niederhausen (GPL-3.0): the text `<!--DAS` and a save type letter, a header (format version
//! 2, CRC-32 of each packed part seeded with 0xA018471F, unpacked and packed sizes), then two
//! gzip streams, the summary ("meta") and the game state ("data"). Each is a Frostbite DbObject
//! document: a type byte (0x80 = no name), a zero-ended name, then the value (LEB128-sized
//! objects and arrays ending in a zero byte, u32 integers, u64 longs, floats, text...).
//!
//! The screen shows the documents with three things arranged for reading: the client and
//! server "contributors" are named by what they are, the registered persistence instances are
//! keyed by their definition id, and each instance's properties (`,<id>:<type>` objects) are
//! one object of `<id>:<type>` values. Numbers and switches are edited in place (they keep
//! their width), the part is packed again and its checksum and sizes are written again. Text,
//! ids and the rest are read-only. An unedited save writes back byte for byte.

use crate::tree::{child, int_in, num, unique_key, Backend, Patches, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};

const MAGIC: &[u8] = b"<!--DAS";
const HEADER: usize = 56;
const SEED: u32 = 0xA018_471F;

fn crc(d: &[u8]) -> u32 {
    !super::crc32_raw(!SEED, d)
}

fn le32(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap_or([0; 4]))
}

fn le64(d: &[u8], o: usize) -> usize {
    u64::from_le_bytes(d[o..o + 8].try_into().unwrap_or([0; 8])) as usize
}

/// `<!--DAS`, a save type letter, format version 2, and both packed parts inside the file.
pub fn looks(d: &[u8]) -> bool {
    d.len() > HEADER + 20 && d.starts_with(MAGIC) && d[7].is_ascii_uppercase() && le32(d, 8) == 2 && {
        let (dc, mc) = (le64(d, 24), le64(d, 40));
        HEADER.checked_add(dc).and_then(|n| n.checked_add(mc)) == Some(d.len()) && d[HEADER..].starts_with(&[0x1f, 0x8b])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Bool,
    U32,
    U64,
    F32,
    F64,
}

impl Kind {
    fn width(self) -> usize {
        match self {
            Kind::Bool => 1,
            Kind::U32 | Kind::F32 => 4,
            Kind::U64 | Kind::F64 => 8,
        }
    }

    fn bytes(self, v: &Value) -> Result<Vec<u8>, String> {
        Ok(match self {
            Kind::Bool => vec![u8::from(v.as_bool().ok_or("must be on/off")?)],
            Kind::U32 => (int_in(v, 0, u32::MAX as i128, "this number")? as u32).to_le_bytes().to_vec(),
            Kind::U64 => (int_in(v, 0, u64::MAX as i128, "this number")? as u64).to_le_bytes().to_vec(),
            Kind::F32 => (v.as_f64().filter(|f| f.is_finite()).ok_or("must be a number")? as f32).to_le_bytes().to_vec(),
            Kind::F64 => v.as_f64().filter(|f| f.is_finite()).ok_or("must be a number")?.to_le_bytes().to_vec(),
        })
    }
}

/// One editable value: which part (0 summary, 1 game state), where, and how it is stored.
#[derive(Clone, Copy, Debug)]
struct Leaf {
    part: usize,
    at: usize,
    kind: Kind,
}

#[derive(Clone, Debug)]
struct VgBackend {
    raw: Vec<u8>,
    parts: [Vec<u8>; 2],
    leaves: Vec<Leaf>,
}

fn gzip(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut e = flate2::GzBuilder::new().operating_system(10).write(Vec::new(), flate2::Compression::default());
    e.write_all(d).map_err(|e| e.to_string())?;
    e.finish().map_err(|e| e.to_string())
}

impl Backend for VgBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let mut patches = [Patches::default(), Patches::default()];
        let mut touched = [false; 2];
        for (id, v) in changes {
            let l = self.leaves.get(*id).ok_or("couldn't locate an edited value")?;
            patches[l.part].add(l.at, l.at + l.kind.width(), l.kind.bytes(v)?);
            touched[l.part] = true;
        }
        let (mc, dc) = (le64(&self.raw, 40), le64(&self.raw, 24));
        let old = [&self.raw[HEADER..HEADER + mc], &self.raw[HEADER + mc..HEADER + mc + dc]];
        let [pm, pd] = patches;
        let mut packed = vec![];
        for (i, p) in [pm, pd].into_iter().enumerate() {
            packed.push(if touched[i] { gzip(&p.apply(&self.parts[i])?)? } else { old[i].to_vec() });
        }
        let mut out = self.raw[..HEADER].to_vec();
        out[12..16].copy_from_slice(&crc(&packed[1]).to_le_bytes());
        out[24..32].copy_from_slice(&(packed[1].len() as u64).to_le_bytes());
        out[40..48].copy_from_slice(&(packed[0].len() as u64).to_le_bytes());
        out[48..52].copy_from_slice(&crc(&packed[0]).to_le_bytes());
        out.extend_from_slice(&packed[0]);
        out.extend_from_slice(&packed[1]);
        Ok(out)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        self.leaves.get(leaf).ok_or("missing value")?.kind.bytes(v).map(|_| ())
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        match self.leaves.get(leaf) {
            Some(Leaf { kind: Kind::F32, .. }) => crate::tree::round_f32(v),
            _ => v,
        }
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// A decoded DbObject value, remembering where its editable scalars are.
enum Db {
    Obj(Vec<(String, Db)>),
    Arr(Vec<Db>),
    Leaf(Value, Option<(usize, Kind)>),
    Other(Value),
}

struct Reader<'a> {
    d: &'a [u8],
    pos: usize,
    depth: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.d.len()).ok_or("the save ends early")?;
        let s = &self.d[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut r = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.take(1)?[0];
            r |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Ok(r);
            }
        }
        Err("a size is too long".into())
    }

    /// One element: (name, value).
    fn element(&mut self) -> Result<(Option<String>, Db), String> {
        let h = self.take(1)?[0];
        let name = if h & 0x80 == 0 {
            let rest = &self.d[self.pos..];
            let n = rest.iter().position(|&b| b == 0).ok_or("a name isn't ended")?;
            let s = String::from_utf8(rest[..n].to_vec()).map_err(|_| "a name isn't UTF-8")?;
            self.pos += n + 1;
            Some(s)
        } else {
            None
        };
        let start = self.pos;
        let leaf = |v: Value, k: Kind| Db::Leaf(v, Some((start, k)));
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let v = match h & 0x1f {
            1 | 2 => {
                self.depth += 1;
                if self.depth > 64 {
                    return Err("nested too deeply".into());
                }
                let len = self.varint()? as usize;
                let end = self.pos.checked_add(len).filter(|e| *e <= self.d.len() && len > 0).ok_or("the save ends early")?;
                if self.d[end - 1] != 0 {
                    return Err("a document isn't ended".into());
                }
                let mut items = vec![];
                while self.pos < end - 1 {
                    items.push(self.element()?);
                }
                if self.pos != end - 1 {
                    return Err("a document's size is wrong".into());
                }
                self.pos = end;
                self.depth -= 1;
                if h & 0x1f == 1 {
                    Db::Arr(items.into_iter().map(|(_, v)| v).collect())
                } else {
                    Db::Obj(items.into_iter().map(|(k, v)| (k.unwrap_or_default(), v)).collect())
                }
            }
            4 => Db::Other(Value::Null),
            5 => Db::Other(Value::String(format!("ObjectId {}", hex(self.take(12)?)))),
            6 => leaf(Value::Bool(self.take(1)?[0] != 0), Kind::Bool),
            7 => {
                let len = self.varint()? as usize;
                let b = self.take(len)?;
                let t = b.strip_suffix(&[0]).unwrap_or(b);
                Db::Other(Value::String(String::from_utf8_lossy(t).into_owned()))
            }
            8 => leaf(Value::from(u32::from_le_bytes(self.take(4)?.try_into().unwrap_or([0; 4]))), Kind::U32),
            9 => leaf(Value::from(u64::from_le_bytes(self.take(8)?.try_into().unwrap_or([0; 8]))), Kind::U64),
            10 => {
                let z = self.varint()?;
                Db::Other(Value::from(if z & 1 == 1 { -((z >> 1) as i64) - 1 } else { (z >> 1) as i64 }))
            }
            11 => leaf(crate::tree::f32_value(f32::from_le_bytes(self.take(4)?.try_into().unwrap_or([0; 4]))), Kind::F32),
            12 => leaf(num(f64::from_le_bytes(self.take(8)?.try_into().unwrap_or([0; 8]))), Kind::F64),
            13 => Db::Other(Value::from(u64::from_le_bytes(self.take(8)?.try_into().unwrap_or([0; 8])))),
            14 => Db::Other(Value::String(format!("RecordId {}", hex(self.take(6)?)))),
            15 => {
                let b = self.take(16)?;
                // Stored the way Windows keeps a GUID (first three groups little-endian).
                let g = format!(
                    "{:08x}-{:04x}-{:04x}-{}-{}",
                    u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    u16::from_le_bytes([b[4], b[5]]),
                    u16::from_le_bytes([b[6], b[7]]),
                    hex(&b[8..10]),
                    hex(&b[10..16])
                );
                Db::Other(Value::String(g))
            }
            16 => Db::Other(Value::String(format!("SHA-1 {}", hex(self.take(20)?)))),
            17 => {
                let b = self.take(64)?;
                Db::Other(Value::Array(b.chunks(4).map(|c| crate::tree::f32_value(f32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect()))
            }
            18 => {
                let b = self.take(16)?;
                Db::Other(Value::Array(b.chunks(4).map(|c| crate::tree::f32_value(f32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect()))
            }
            19 => {
                let len = self.varint()? as usize;
                self.take(len)?;
                Db::Other(Value::String(format!("<{len} bytes of data>")))
            }
            20 => Db::Other(Value::String(format!("Attachment {}", hex(self.take(20)?)))),
            21 => {
                let z = self.varint()?;
                Db::Other(Value::from(if z & 1 == 1 { -((z >> 1) as i64) - 1 } else { (z >> 1) as i64 }))
            }
            t => return Err(format!("a value type this save doesn't use ({t})")),
        };
        Ok((name, v))
    }
}

fn decode(d: &[u8]) -> Result<Db, String> {
    let mut r = Reader { d, pos: 0, depth: 0 };
    let (_, v) = r.element()?;
    if r.pos != d.len() {
        return Err("data after the document".into());
    }
    Ok(v)
}

fn get<'a>(fields: &'a [(String, Db)], k: &str) -> Option<&'a Db> {
    fields.iter().find(|(n, _)| n == k).map(|(_, v)| v)
}

fn scalar_text(d: &Db) -> Option<String> {
    match d {
        Db::Leaf(v, _) | Db::Other(v) => Some(match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }),
        _ => None,
    }
}

struct Builder {
    part: usize,
    leaves: Vec<Leaf>,
    editable: HashMap<String, usize>,
}

impl Builder {
    fn plain(&mut self, d: &Db, ptr: &str) -> Value {
        match d {
            Db::Obj(fields) => {
                let mut m = Map::new();
                for (k, v) in fields {
                    let key = unique_key(&m, k);
                    let val = self.view(v, &child(ptr, &key), &key);
                    m.insert(key, val);
                }
                Value::Object(m)
            }
            Db::Arr(items) => Value::Array(items.iter().enumerate().map(|(i, v)| self.view(v, &format!("{ptr}/{i}"), "")).collect()),
            Db::Leaf(v, at) => {
                if let Some((at, kind)) = at {
                    self.editable.insert(ptr.to_string(), self.leaves.len());
                    self.leaves.push(Leaf { part: self.part, at: *at, kind: *kind });
                }
                v.clone()
            }
            Db::Other(v) => v.clone(),
        }
    }

    /// The value of `d`, rearranged where the save's shape is known (see the module notes).
    fn view(&mut self, d: &Db, ptr: &str, key: &str) -> Value {
        match (key, d) {
            ("contributors", Db::Arr(items)) if items.iter().all(|i| matches!(i, Db::Obj(f) if get(f, "name").is_some() && get(f, "data").is_some())) => {
                let mut m = Map::new();
                for i in items {
                    let Db::Obj(f) = i else { continue };
                    let name = get(f, "name").and_then(scalar_text).unwrap_or_default();
                    let pass = get(f, "loadpass").and_then(scalar_text).unwrap_or_default();
                    let k = if pass == "0" || pass.is_empty() { name } else { format!("{name} (load pass {pass})") };
                    let k = unique_key(&m, &k);
                    let v = self.view(get(f, "data").unwrap_or(&Db::Other(Value::Null)), &child(ptr, &k), &k);
                    m.insert(k, v);
                }
                Value::Object(m)
            }
            ("Persistence", Db::Arr(items)) if items.iter().all(|i| matches!(i, Db::Obj(f) if get(f, "DefinitionId").is_some())) => {
                let mut m = Map::new();
                for i in items {
                    let Db::Obj(f) = i else { continue };
                    // "Definition <id>", not the bare number: a key of digits reads as an array index in a pointer.
                    let k = unique_key(&m, &format!("Definition {}", get(f, "DefinitionId").and_then(scalar_text).unwrap_or_default()));
                    let p = child(ptr, &k);
                    let mut inst = Map::new();
                    for (fk, fv) in f {
                        let props = match fv {
                            Db::Obj(pf) if fk == "PropertyValueData" => match get(pf, "DefinitionProperties") {
                                Some(Db::Arr(list)) if pf.len() == 1 && list.iter().all(|e| matches!(e, Db::Obj(x) if x.len() == 1)) => Some(list),
                                _ => None,
                            },
                            _ => None,
                        };
                        match props {
                            Some(list) => {
                                let pp = child(&p, "Properties");
                                let mut pm = Map::new();
                                for e in list {
                                    let Db::Obj(x) = e else { continue };
                                    let (name, v) = &x[0];
                                    let pk = unique_key(&pm, name.trim_start_matches(','));
                                    let val = self.plain(v, &child(&pp, &pk));
                                    pm.insert(pk, val);
                                }
                                inst.insert("Properties".into(), Value::Object(pm));
                            }
                            // The id names the entry (its key above): shown, not edited, so an edit
                            // can't move the entry to another key.
                            None if fk == "DefinitionId" => {
                                let v = match fv {
                                    Db::Leaf(v, _) | Db::Other(v) => v.clone(),
                                    other => self.plain(other, &child(&p, fk)),
                                };
                                inst.insert(fk.to_string(), v);
                            }
                            None => {
                                let ik = unique_key(&inst, fk);
                                let val = self.view(fv, &child(&p, &ik), &ik);
                                inst.insert(ik, val);
                            }
                        }
                    }
                    m.insert(k, Value::Object(inst));
                }
                Value::Object(m)
            }
            _ => self.plain(d, ptr),
        }
    }
}

fn gunzip(d: &[u8], len: usize) -> Result<Vec<u8>, String> {
    // A declared size past 256 MiB is damage, not a save: refuse it before allocating.
    if len > 256 << 20 {
        return Err("the save says its data is larger than any save".into());
    }
    // Room is made only as far as saves pack in practice; more grows as it goes.
    let mut out = Vec::with_capacity(len.min(d.len().saturating_mul(32).saturating_add(1 << 20)));
    flate2::read::GzDecoder::new(d).take(len as u64 + 1).read_to_end(&mut out).map_err(|e| format!("the save's data doesn't unpack ({e})"))?;
    if out.len() != len {
        return Err("the save's data has the wrong size".into());
    }
    Ok(out)
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Dragon Age: The Veilguard save".into());
    }
    let (dlen, dc, mlen, mc) = (le64(d, 16), le64(d, 24), le64(d, 32), le64(d, 40));
    let packed_meta = &d[HEADER..HEADER + mc];
    let packed_data = &d[HEADER + mc..HEADER + mc + dc];
    if crc(packed_meta) != le32(d, 48) || crc(packed_data) != le32(d, 12) {
        return Err("the save doesn't match its checksum".into());
    }
    let meta = gunzip(packed_meta, mlen)?;
    let data = gunzip(packed_data, dlen)?;
    let mut b = Builder { part: 0, leaves: vec![], editable: HashMap::new() };
    let summary = b.view(&decode(&meta)?, "/Summary", "");
    b.part = 1;
    let state = b.view(&decode(&data)?, "/State", "");
    let mut root = Map::new();
    root.insert("Summary".into(), summary);
    // The game state's own top level (client, server) comes up one step.
    match state {
        Value::Object(m) => {
            let mut fixed = HashMap::new();
            for (p, id) in b.editable.drain() {
                fixed.insert(p.strip_prefix("/State").map(str::to_string).filter(|_| p.starts_with("/State/")).unwrap_or(p), id);
            }
            b.editable = fixed;
            for (k, v) in m {
                if k == "Summary" {
                    return Err("unexpected game state".into());
                }
                root.insert(k, v);
            }
        }
        _ => return Err("unexpected game state".into()),
    }
    let backend = VgBackend { raw: d.to_vec(), parts: [meta, data], leaves: b.leaves };
    Ok(TreeDoc::new(Value::Object(root), b.editable, "Dragon Age: The Veilguard save", Box::new(backend)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn cstr(n: &str) -> Vec<u8> {
        [n.as_bytes(), &[0]].concat()
    }

    fn leb(mut v: usize) -> Vec<u8> {
        let mut out = vec![];
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            out.push(if v > 0 { b | 0x80 } else { b });
            if v == 0 {
                return out;
            }
        }
    }

    pub(crate) enum T {
        O(Vec<(&'static str, T)>),
        A(Vec<T>),
        I(u32),
        L(u64),
        S(&'static str),
        B(bool),
        F(f32),
    }

    fn enc(name: Option<&str>, v: &T) -> Vec<u8> {
        let doc = |ty: u8, inner: Vec<u8>| (ty, [leb(inner.len() + 1), inner, vec![0]].concat());
        let (ty, body) = match v {
            T::O(f) => doc(2, f.iter().flat_map(|(k, x)| enc(Some(k), x)).collect()),
            T::A(a) => doc(1, a.iter().flat_map(|x| enc(None, x)).collect()),
            T::I(n) => (8, n.to_le_bytes().to_vec()),
            T::L(n) => (9, n.to_le_bytes().to_vec()),
            T::S(s) => (7, [leb(s.len() + 1), cstr(s)].concat()),
            T::B(b) => (6, vec![u8::from(*b)]),
            T::F(f) => (11, f.to_le_bytes().to_vec()),
        };
        match name {
            Some(n) => [vec![ty], cstr(n), body].concat(),
            None => [vec![ty | 0x80], body].concat(),
        }
    }

    /// A made-up save in the game's layout (summary and game state).
    pub(crate) fn sample() -> Vec<u8> {
        use T::*;
        let meta = enc(None, &O(vec![("version", I(30)), ("projdata", O(vec![("charname", S("Player")), ("level", I(12))])), ("playtime", I(98))]));
        let level = O(vec![(",2062776528:Int32", I(12))]);
        let xp = O(vec![(",264381177:Int32", I(54_000))]);
        let skills = O(vec![(",2271481620:Uint32", L(3))]);
        let inst = |id: u64, prop: T| O(vec![("DefinitionId", L(id)), ("Key", S("7:Registered:3237998318|0|0")), ("PropertyValueData", O(vec![("DefinitionProperties", A(vec![prop]))]))]);
        let persistence = A(vec![inst(1576630552, level), inst(2027853126, xp), inst(1414565872, skills)]);
        let server = O(vec![(
            "contributors",
            A(vec![
                O(vec![("name", S("RPGPlayerExtent")), ("loadpass", I(0)), ("data", O(vec![("characterName", S("Player")), ("currencies", A(vec![O(vec![("currency", L(0)), ("value", L(1500))]), O(vec![("currency", L(1)), ("value", L(20))])]))]))]),
                O(vec![("name", S("RegisteredPersistence")), ("loadpass", I(0)), ("data", O(vec![("RegisteredData", O(vec![("Persistence", persistence)]))]))]),
            ]),
        )]);
        let client = O(vec![("contributors", A(vec![O(vec![("name", S("DifficultyOptions")), ("loadpass", I(0)), ("data", O(vec![("difficultyIndex", I(2)), ("scale", F(1.5)), ("hard", B(false))]))])]))]);
        let data = enc(None, &O(vec![("client", client), ("server", server)]));
        let (pm, pd) = (gzip(&meta).unwrap(), gzip(&data).unwrap());
        let mut out = b"<!--DASC".to_vec();
        out.extend(2u32.to_le_bytes());
        out.extend(crc(&pd).to_le_bytes());
        out.extend((data.len() as u64).to_le_bytes());
        out.extend((pd.len() as u64).to_le_bytes());
        out.extend((meta.len() as u64).to_le_bytes());
        out.extend((pm.len() as u64).to_le_bytes());
        out.extend(crc(&pm).to_le_bytes());
        out.extend([0u8; 4]);
        out.extend(pm);
        out.extend(pd);
        out
    }

    /// A declared size of 200 MB over a few bytes of data is refused without making room for it.
    #[test]
    fn a_huge_declared_size_does_not_reserve_memory() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
        gz.write_all(&[7u8; 1000]).unwrap();
        let gz = gz.finish().unwrap();
        let (r, peak) = crate::alloc_count::peak(|| gunzip(&gz, 200 << 20));
        assert!(r.is_err());
        assert!(peak < 8 << 20, "held {} MB", peak >> 20);
        assert_eq!(gunzip(&gz, 1000).unwrap().len(), 1000);
    }

    #[test]
    fn reads_and_edits_in_place() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d, "unedited saves write back unchanged");
        let lv = "/server/contributors/RegisteredPersistence/RegisteredData/Persistence/Definition 1576630552/Properties/2062776528:Int32";
        assert_eq!(doc.view.pointer(lv).unwrap(), 12);
        assert_eq!(doc.view.pointer("/Summary/projdata/charname").unwrap(), "Player");
        assert_eq!(doc.view.pointer("/server/contributors/RPGPlayerExtent/currencies/0/value").unwrap(), 1500);
        assert_eq!(doc.view.pointer("/client/contributors/DifficultyOptions/scale").unwrap(), 1.5);
        assert!(!doc.editable.contains_key("/Summary/projdata/charname"), "text stays read-only");
        let id = "/server/contributors/RegisteredPersistence/RegisteredData/Persistence/Definition 1576630552/DefinitionId";
        assert_eq!(doc.view.pointer(id).unwrap(), 1576630552u64);
        assert!(!doc.editable.contains_key(id), "the id that names an entry stays read-only");
        doc.set(lv, Value::from(20)).unwrap();
        doc.set("/Summary/projdata/level", Value::from(20)).unwrap();
        doc.set("/server/contributors/RPGPlayerExtent/currencies/0/value", Value::from(99_999u64)).unwrap();
        doc.set("/client/contributors/DifficultyOptions/hard", Value::Bool(true)).unwrap();
        assert!(doc.set(lv, Value::from(-1)).is_err());
        let out = doc.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer(lv).unwrap(), 20);
        assert_eq!(back.view.pointer("/Summary/projdata/level").unwrap(), 20);
        assert_eq!(back.view.pointer("/server/contributors/RPGPlayerExtent/currencies/0/value").unwrap(), 99_999);
        assert_eq!(back.view.pointer("/client/contributors/DifficultyOptions/hard").unwrap(), true);
        assert_eq!(back.view.pointer("/server/contributors/RPGPlayerExtent/currencies/1/value").unwrap(), 20);
    }

    #[test]
    fn damaged_or_other_files_are_refused() {
        let mut d = sample();
        let n = d.len();
        d[n - 12] ^= 1;
        assert!(parse(&d).is_err(), "a wrong checksum is refused");
        assert!(!looks(b"<!--DASC not a save at all, just some text that is long enough to pass the length check"));
    }
}
