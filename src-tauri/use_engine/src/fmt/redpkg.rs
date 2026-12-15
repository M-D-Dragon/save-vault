//! Read-only walker for the RTTI object packages inside Cyberpunk 2077 save nodes
//! (`ScriptableSystemsContainer`, `StatsSystem`, ...). Ported from cp2077-save-editor's package
//! reader (MIT, Copyright (c) 2026 niposch), keeping only what's needed to find where values are.
//!
//! Package: `u16 version (4), u16 sections (6), u32 components`, then four offsets from `base`
//! (name table, name data, chunk table, chunk data), an optional CRUID list (`u32 n, u64 × n`),
//! then `base`. Names are `u32 offset:24 | length:8` entries pointing at NUL-ended strings.
//! A chunk or struct is `u16 n`, `n × (u16 name, u16 type, u32 offset from the struct's start)`,
//! then the values. Properties at their default value are left out entirely.

use std::collections::HashSet;

/// Where one value is and what it holds.
#[derive(Debug, Clone)]
pub enum Val {
    /// A fixed-size number at `at` (Int32, Float, ...).
    Num { at: usize, ty: String },
    /// An enum value's name.
    Enum(String),
    Array(Vec<Val>),
    Struct(Vec<Prop>),
    /// Anything else (strings, handles, buffers).
    Other,
}

#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub val: Val,
}

impl Val {
    /// The property `name` of a struct.
    pub fn get(&self, name: &str) -> Option<&Val> {
        match self {
            Val::Struct(p) => p.iter().find(|p| p.name == name).map(|p| &p.val),
            _ => None,
        }
    }

    pub fn items(&self) -> &[Val] {
        match self {
            Val::Array(v) => v,
            _ => &[],
        }
    }

    pub fn enum_name(&self) -> Option<&str> {
        match self {
            Val::Enum(s) => Some(s),
            _ => None,
        }
    }

    /// Where an Int32 value is.
    pub fn i32_at(&self) -> Option<usize> {
        match self {
            Val::Num { at, ty } if ty == "Int32" => Some(*at),
            _ => None,
        }
    }

    pub fn u64_at(&self) -> Option<usize> {
        match self {
            Val::Num { at, ty } if matches!(ty.as_str(), "Uint64" | "Int64" | "CRUID") => Some(*at),
            _ => None,
        }
    }
}

fn prim_size(t: &str) -> Option<usize> {
    Some(match t {
        "Bool" | "Int8" | "Uint8" => 1,
        "Int16" | "Uint16" | "CName" => 2,
        "Int32" | "Uint32" | "Float" => 4,
        "Int64" | "Uint64" | "Double" | "TweakDBID" | "CRUID" | "EngineTime" => 8,
        _ => return None,
    })
}

fn array_elem(t: &str) -> Option<&str> {
    if let Some(e) = t.strip_prefix("array:") {
        return Some(e);
    }
    t.strip_prefix('[').and_then(|r| r.find(']').map(|i| &r[i + 1..]))
}

struct Reader<'a> {
    p: &'a [u8],
    names: &'a [String],
    enums: HashSet<String>,
}

impl Reader<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(self.p.get(at..at + 2)?.try_into().ok()?))
    }
    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.p.get(at..at + 4)?.try_into().ok()?))
    }
    fn name(&self, i: u16) -> Option<&str> {
        self.names.get(i as usize).map(String::as_str)
    }

    /// Does `pos` start a struct header?
    fn looks_like_struct(&self, pos: usize) -> bool {
        let Some(n) = self.u16(pos) else { return false };
        let n = n as usize;
        if n == 0 {
            return true;
        }
        if n > 512 || pos + 2 + 8 * n > self.p.len() {
            return false;
        }
        let mut prev = 0;
        for k in 0..n {
            let e = pos + 2 + 8 * k;
            let (Some(ni), Some(ti), Some(o)) = (self.u16(e), self.u16(e + 2), self.u32(e + 4)) else { return false };
            let o = o as usize;
            if ni as usize >= self.names.len() || ti as usize >= self.names.len() || o < prev || (k == 0 && o != 2 + 8 * n) {
                return false;
            }
            prev = o;
        }
        true
    }

    /// One value of type `t` at `pos`; `end` is where it must end, when known.
    fn value(&mut self, t: &str, pos: usize, end: Option<usize>, depth: u32) -> Option<(Val, usize)> {
        if depth > 32 {
            return None;
        }
        if let Some(sz) = prim_size(t) {
            self.p.get(pos..pos + sz)?;
            return Some((Val::Num { at: pos, ty: t.to_string() }, pos + sz));
        }
        if t.starts_with("handle:") || t.starts_with("whandle:") {
            self.u32(pos)?;
            return Some((Val::Other, pos + 4));
        }
        if matches!(t, "NodeRef" | "String") {
            let n = self.u16(pos)? as usize;
            self.p.get(pos + 2..pos + 2 + n)?;
            return Some((Val::Other, pos + 2 + n));
        }
        if matches!(t, "DataBuffer" | "serializationDeferredDataBuffer" | "SharedDataBuffer") {
            let n = self.u32(pos)? as usize;
            self.p.get(pos + 4..pos.checked_add(4 + n)?)?;
            return Some((Val::Other, pos + 4 + n));
        }
        if let Some(et) = array_elem(t) {
            let n = self.u32(pos)? as usize;
            let mut q = pos + 4;
            if n > self.p.len() / 2 {
                return None;
            }
            let opaque = prim_size(et).is_none() && array_elem(et).is_none() && !et.starts_with("handle:") && !et.starts_with("whandle:");
            if let (true, true, Some(e)) = (opaque && n > 0, !self.enums.contains(et), end) {
                if e.checked_sub(q) == Some(2 * n) && (0..n).all(|k| self.u16(q + 2 * k).is_some_and(|v| v != 0)) {
                    self.enums.insert(et.to_string());
                }
            }
            let mut out = Vec::with_capacity(n.min(4096));
            for _ in 0..n {
                let (v, nq) = self.value(et, q, None, depth + 1)?;
                out.push(v);
                q = nq;
            }
            return Some((Val::Array(out), q));
        }
        let is_enum = self.enums.contains(t) || (end == Some(pos + 2) && self.u16(pos)? != 0) || !self.looks_like_struct(pos);
        if is_enum {
            self.enums.insert(t.to_string());
            let v = self.name(self.u16(pos)?)?.to_string();
            return Some((Val::Enum(v), pos + 2));
        }
        let (s, e) = self.strukt(pos, end, depth + 1)?;
        Some((Val::Struct(s), e))
    }

    fn strukt(&mut self, start: usize, end: Option<usize>, depth: u32) -> Option<(Vec<Prop>, usize)> {
        let n = self.u16(start)? as usize;
        let mut descs = Vec::with_capacity(n);
        for k in 0..n {
            let e = start + 2 + 8 * k;
            descs.push((self.u16(e)?, self.u16(e + 2)?, start + self.u32(e + 4)? as usize));
        }
        let mut props = Vec::with_capacity(n);
        let mut pos = start + 2 + 8 * n;
        for k in 0..n {
            let (ni, ti, off) = descs[k];
            if off != pos {
                return None;
            }
            let vend = if k + 1 < n { Some(descs[k + 1].2) } else { end };
            let ty = self.name(ti)?.to_string();
            let (val, np) = self.value(&ty, off, vend, depth)?;
            if vend.is_some_and(|e| e != np) {
                return None;
            }
            props.push(Prop { name: self.name(ni)?.to_string(), val });
            pos = np;
        }
        Some((props, pos))
    }
}

/// The chunks of type `ty` in the package `p`, read as structs (offsets count from `p`'s start).
pub fn chunks_of(p: &[u8], ty: &str) -> Option<Vec<Val>> {
    let rd16 = |a: usize| Some(u16::from_le_bytes(p.get(a..a + 2)?.try_into().ok()?));
    let rd32 = |a: usize| Some(u32::from_le_bytes(p.get(a..a + 4)?.try_into().ok()?) as usize);
    if rd16(0)? != 4 || rd16(2)? != 6 {
        return None;
    }
    let (name_desc, name_data, chunk_desc, chunk_data) = (rd32(8)?, rd32(12)?, rd32(16)?, rd32(20)?);
    if name_desc != 0 || name_data > chunk_desc || chunk_desc > chunk_data || chunk_data > p.len() {
        return None;
    }
    let mut off = 24;
    // A CRUID list may come first; the first name entry always points at the name data.
    let first_name_ok = |b: usize| rd32(b).is_some_and(|v| v & 0xFF_FFFF == name_data);
    if name_data > 0 && !first_name_ok(off) {
        let n = rd32(off)?;
        off = off.checked_add(n.checked_mul(8)?.checked_add(4)?)?;
        if !first_name_ok(off) {
            return None;
        }
    }
    let base = off;
    let mut names = Vec::with_capacity(name_data / 4);
    for i in 0..name_data / 4 {
        let v = rd32(base + 4 * i)?;
        let (o, l) = (base + (v & 0xFF_FFFF), v >> 24);
        let s = p.get(o..o + l.checked_sub(1)?)?;
        names.push(String::from_utf8_lossy(s).into_owned());
    }
    let n = (chunk_data - chunk_desc) / 8;
    let mut descs = Vec::with_capacity(n);
    for i in 0..n {
        let e = base + chunk_desc + 8 * i;
        descs.push((rd32(e)?, base + rd32(e + 4)?));
    }
    let want: Vec<(usize, usize)> = descs
        .iter()
        .enumerate()
        .filter(|(_, d)| names.get(d.0).is_some_and(|s| s == ty))
        .map(|(i, d)| (d.1, descs.get(i + 1).map_or(p.len(), |x| x.1)))
        .collect();
    let mut r = Reader { p, names: &names, enums: HashSet::new() };
    // Enum types are learned as they're seen; read again until nothing new is learned.
    for _ in 0..4 {
        let before = r.enums.len();
        let got: Option<Vec<Val>> = want
            .iter()
            .map(|&(o, end)| match r.strukt(o, Some(end), 0) {
                Some((s, e)) if e == end => Some(Val::Struct(s)),
                _ => None,
            })
            .collect();
        if got.is_some() && r.enums.len() == before {
            return got;
        }
        if r.enums.len() == before {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    /// A package with one chunk `T { a: Int32 = 7, e: Kind = Two, l: array:Int32 = [1, 2] }`.
    pub fn sample() -> Vec<u8> {
        let names = ["T", "a", "Int32", "e", "Kind", "Two", "l", "array:Int32"];
        let mut data = vec![];
        let mut desc = vec![];
        let start = 4 * names.len();
        for n in names {
            desc.extend((((start + data.len()) as u32) | (((n.len() + 1) as u32) << 24)).to_le_bytes());
            data.extend(n.as_bytes());
            data.push(0);
        }
        let mut chunk = 3u16.to_le_bytes().to_vec();
        let head = 2 + 8 * 3;
        for (n, t, o) in [(1u16, 2u16, head), (3, 4, head + 4), (6, 7, head + 6)] {
            chunk.extend(n.to_le_bytes());
            chunk.extend(t.to_le_bytes());
            chunk.extend((o as u32).to_le_bytes());
        }
        chunk.extend(7i32.to_le_bytes());
        chunk.extend(5u16.to_le_bytes());
        chunk.extend(2u32.to_le_bytes());
        chunk.extend(1i32.to_le_bytes());
        chunk.extend(2i32.to_le_bytes());
        let name_data = desc.len();
        let chunk_desc = name_data + data.len();
        let chunk_data = chunk_desc + 8;
        let mut p = vec![4, 0, 6, 0, 1, 0, 0, 0];
        for v in [0, name_data, chunk_desc, chunk_data] {
            p.extend((v as u32).to_le_bytes());
        }
        p.extend(desc);
        p.extend(data);
        p.extend(0u32.to_le_bytes());
        p.extend((chunk_data as u32).to_le_bytes());
        p.extend(chunk);
        p
    }

    #[test]
    fn reads_a_chunk() {
        let p = sample();
        let c = super::chunks_of(&p, "T").unwrap();
        assert_eq!(c.len(), 1);
        let at = c[0].get("a").unwrap().i32_at().unwrap();
        assert_eq!(i32::from_le_bytes(p[at..at + 4].try_into().unwrap()), 7);
        assert_eq!(c[0].get("e").unwrap().enum_name(), Some("Two"));
        assert_eq!(c[0].get("l").unwrap().items().len(), 2);
        assert!(super::chunks_of(&p, "Missing").unwrap().is_empty());
    }

    #[test]
    fn cut_short_never_panics() {
        let p = sample();
        for n in 0..p.len() {
            let _ = super::chunks_of(&p[..n], "T");
        }
    }
}
