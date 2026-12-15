//! Unreal Engine 4/5 SaveGame files (`GVAS`).
//!
//! Every property tag carries the byte size of its value, so a property we don't
//! understand is simply skipped (shown read-only) instead of failing the whole file.
//! Numbers and booleans are patched in place; text edits also update the size field
//! of every enclosing property so the file stays consistent.
//!
//! Unreal Engine 5.4 and later write each property's complete type (`MapProperty` of
//! `NameProperty` to `IntProperty`, …) in the tag, so arrays, sets and maps are read
//! element by element there; older saves still show maps and sets as skipped bytes.

use super::gvas_pal as pal;
use crate::tree::{child, int_in, num, unique_key, Backend, Patches, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
enum Kind {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Bool,
    /// A UE 5.4 boolean kept in its tag's flags byte (bit 0x10); holds the other bits.
    TagBool(u8),
    Str,
    /// A Palworld character field the save leaves out (`gvas_pal::FIELDS[n]`): written as a
    /// whole new property when changed. The flag is the early (`IntProperty`) layout.
    NewField(u8, bool),
    /// A Palworld passive skill: a name in its list, or (`false`) an empty slot after the
    /// list's last name. An empty value means no skill there.
    Passive(bool),
}

/// A property's complete type as UE 5.4+ writes it: a name and its parameters.
#[derive(Clone, Debug)]
struct TypeName {
    name: String,
    inner: Vec<TypeName>,
}

/// UE 5.4 property tag flags.
/// The most numbers of one array that are listed one by one (the rest of a longer array is kept as it is).
const MAX_LISTED: usize = 100_000;

const TAG_ARRAY_INDEX: u8 = 0x01;
const TAG_GUID: u8 = 0x02;
const TAG_EXTENSIONS: u8 = 0x04;
const TAG_NATIVE: u8 = 0x08;
const TAG_BOOL_TRUE: u8 = 0x10;

#[derive(Clone, Debug)]
struct Leaf {
    start: usize,
    end: usize,
    kind: Kind,
    /// Offsets of the i32 size fields of every enclosing property (for text edits).
    /// Shared by the values of one struct (one list per value cost a world a gigabyte).
    sizes: Arc<[usize]>,
    /// The element count of the list this value is an element of, for one that can be added
    /// or taken out (Palworld passives).
    count: Option<usize>,
}

struct P<'a> {
    d: &'a [u8],
    pos: usize,
    leaves: Vec<Leaf>,
    /// Editable values as (pointer, leaf), in leaf order: a try that didn't fit takes its own
    /// off the end, with no walk over the whole list (a big world has over a million).
    editable: Vec<(String, usize)>,
    /// UE 5.4+ tags with complete type names.
    full_types: bool,
    /// UE5 large world coordinates (vectors of doubles).
    lwc: bool,
    /// The values read so far would cost more memory than the tree may use, or the player
    /// cancelled: every read from here on fails, so the whole parse unwinds at once.
    stopped: &'a std::cell::Cell<Option<Stop>>,
    /// Palworld characters are read as properties (off when they would not fit in memory).
    pal: bool,
    /// Which layout this Palworld save's character fields use, once one has been seen.
    pal_early: Option<bool>,
    /// Passive slots, with the list they belong to (kept in step when one is emptied).
    passive_lists: HashMap<usize, String>,
    /// A Palworld world (`Level.sav`), of which only the characters are read.
    pal_world: bool,
    /// The next property's value is kept as bytes, unread.
    skip_next: bool,
    /// The next property is left out of the tree (a Palworld character's part never shown).
    drop_next: bool,
    /// The last list of size fields handed to a value, given again to the next value inside
    /// the same properties.
    last_chain: Arc<[usize]>,
    /// The end of the value being read: nothing past it is taken, so a value that isn't what
    /// it looks like fails at once instead of reading (or decoding as text) the rest of the file.
    limit: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    TooBig,
    Cancelled,
}

/// Native structs serialized as raw values: (name, component kind, count).
const NATIVE: &[(&str, &str, usize)] = &[
    ("Vector", "f", 3),
    ("Rotator", "f", 3),
    ("Vector2D", "f", 2),
    ("Vector4", "f", 4),
    ("Quat", "f", 4),
    ("LinearColor", "f32", 4),
    ("Color", "u8", 4),
    ("IntPoint", "i32", 2),
    ("IntVector", "i32", 3),
];

impl P<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        if self.stopped.get().is_some() {
            return Err("stopped".into());
        }
        let end = self.pos.checked_add(n).filter(|&e| e <= self.limit).ok_or("unexpected end of data")?;
        let s = &self.d[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn fstring(&mut self) -> Result<String, String> {
        let n = self.i32()?;
        if n == 0 {
            return Ok(String::new());
        }
        if n > 0 {
            let b = self.take(n as usize)?;
            Ok(String::from_utf8_lossy(&b[..b.len() - 1]).into_owned())
        } else {
            let units = n.unsigned_abs() as usize;
            let b = self.take(units * 2)?;
            let u: Vec<u16> = b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            Ok(String::from_utf16_lossy(&u[..u.len() - 1]))
        }
    }
    /// Every few thousand values: report how far the parse is, and stop when the tree would
    /// outgrow the memory or the player pressed Cancel.
    fn check_budget(&mut self) {
        crate::progress::report(self.pos as u64, self.d.len() as u64);
        if crate::progress::cancelled() {
            self.stopped.set(Some(Stop::Cancelled));
        } else if self.leaves.len() as u64 > leaf_limit() {
            self.stopped.set(Some(Stop::TooBig));
        }
    }
    fn chain(&mut self, sizes: &[usize]) -> Arc<[usize]> {
        if *self.last_chain != *sizes {
            self.last_chain = sizes.into();
        }
        self.last_chain.clone()
    }
    fn guid(&mut self) -> Result<(), String> {
        if self.u8()? != 0 {
            self.take(16)?;
        }
        Ok(())
    }
    fn leaf(&mut self, ptr: &str, start: usize, kind: Kind, sizes: &[usize], v: Value) -> Value {
        // A map key's value (its pointer starts with NUL) is read but never edited, so it isn't
        // listed: the leaf is dropped right after, with no walk over the whole list.
        if !ptr.starts_with('\u{0}') {
            self.editable.push((ptr.to_string(), self.leaves.len()));
        }
        let sizes = self.chain(sizes);
        self.leaves.push(Leaf { start, end: self.pos, kind, sizes, count: None });
        if self.leaves.len() % CHECK_EVERY == 0 {
            self.check_budget();
        }
        v
    }
    fn scalar(&mut self, kind: Kind, ptr: &str, sizes: &[usize]) -> Result<Value, String> {
        let start = self.pos;
        macro_rules! rd {
            ($t:ty) => {
                <$t>::from_le_bytes(self.take(std::mem::size_of::<$t>())?.try_into().unwrap())
            };
        }
        let v = match kind {
            Kind::I8 => Value::from(rd!(i8)),
            Kind::I16 => Value::from(rd!(i16)),
            Kind::I32 => Value::from(rd!(i32)),
            Kind::I64 => Value::from(rd!(i64)),
            Kind::U8 => Value::from(rd!(u8)),
            Kind::U16 => Value::from(rd!(u16)),
            Kind::U32 => Value::from(rd!(u32)),
            Kind::U64 => Value::from(rd!(u64)),
            Kind::F32 => crate::tree::f32_value(rd!(f32)),
            Kind::F64 => num(rd!(f64)),
            Kind::Bool => Value::Bool(rd!(u8) != 0),
            Kind::TagBool(_) => Value::Bool(rd!(u8) & TAG_BOOL_TRUE != 0),
            Kind::Str => Value::String(self.fstring()?),
            Kind::NewField(..) | Kind::Passive(_) => return Err("not a value kind".into()),
        };
        Ok(self.leaf(ptr, start, kind, sizes, v))
    }
    fn kind_of(ty: &str) -> Option<Kind> {
        Some(match ty {
            "Int8Property" => Kind::I8,
            "Int16Property" => Kind::I16,
            "IntProperty" => Kind::I32,
            "Int64Property" => Kind::I64,
            "UInt16Property" => Kind::U16,
            "UInt32Property" => Kind::U32,
            "UInt64Property" => Kind::U64,
            "FloatProperty" => Kind::F32,
            "DoubleProperty" => Kind::F64,
            "StrProperty" => Kind::Str,
            _ => return None,
        })
    }
    /// One key of a UE 4 map or element of a UE 4 set, as text (never editable). Struct keys
    /// are taken to be GUIDs, which is what saves use.
    fn legacy_key(&mut self, ty: &str, props_key: bool) -> Result<String, String> {
        match ty {
            // Palworld's character map: each key is a little property list of two GUIDs.
            "StructProperty" if props_key => {
                let leaves = self.leaves.len();
                let m = self.props("\u{0}key", &[], None)?;
                self.leaves.truncate(leaves);
                Ok(key_text(&Value::Object(m)))
            }
            "StructProperty" => Ok(self.take(16)?.iter().map(|b| format!("{b:02x}")).collect()),
            "NameProperty" | "StrProperty" | "ObjectProperty" | "EnumProperty" | "SoftObjectProperty" => self.fstring(),
            other => {
                let k = Self::kind_of(other).ok_or("unsupported map key")?;
                let leaves = self.leaves.len();
                let v = self.scalar(k, "\u{0}key", &[])?;
                self.leaves.truncate(leaves);
                Ok(key_text(&v))
            }
        }
    }
    /// A UE 4 set or map (key type `kt`, value type `vt`, empty for a set): its scalar values
    /// are editable in place; anything it can't read is left to the caller to skip.
    fn legacy_container(&mut self, kt: &str, vt: &str, ptr: &str, chain: &[usize]) -> Result<Value, String> {
        if self.i32()? != 0 {
            return Err("container with removed entries".into());
        }
        let n = self.count()?;
        if vt.is_empty() {
            return (0..n).map(|_| self.legacy_key(kt, false).map(Value::String)).collect::<Result<Vec<_>, _>>().map(Value::Array);
        }
        let props_key = self.pal && pal::struct_keyed_map(ptr);
        let mut m = Map::new();
        for _ in 0..n {
            let key = self.legacy_key(kt, props_key)?;
            let k = unique_key(&m, &key);
            let at = child(ptr, &k);
            let v = match Self::kind_of(vt) {
                Some(kind) => self.scalar(kind, &at, chain)?,
                None if vt == "StructProperty" => self.props(&at, chain, None).map(Value::Object)?,
                None if vt == "BoolProperty" => self.scalar(Kind::Bool, &at, chain)?,
                None => return Err("unsupported map value".into()),
            };
            m.insert(k, v);
        }
        Ok(Value::Object(m))
    }
    /// The counted list of save objects that follows the properties in some UE 5 saves.
    fn save_objects(&mut self) -> Result<Map<String, Value>, String> {
        if self.i32()? != 0 {
            return Err("no save objects".into());
        }
        let n = self.count()?;
        let mut out = Map::new();
        for _ in 0..n {
            let class = self.fstring()?;
            if !class.starts_with('/') {
                return Err("bad save object".into());
            }
            self.take(16)?; // GUID
            self.i32()?;
            self.u8()?;
            let short = class.rsplit('.').next().unwrap_or(&class).to_string();
            let key = unique_key(&out, &short);
            let props = self.props(&child("/SaveObjects", &key), &[], None)?;
            self.i32()?;
            out.insert(key, Value::Object(props));
        }
        if self.d.len() - self.pos >= 10 {
            // A last, unnamed property list.
            self.i32()?;
            self.u8()?;
            let props = self.props(&child("/SaveObjects", "Trailer"), &[], None)?;
            self.i32()?;
            out.insert("Trailer".to_string(), Value::Object(props));
        }
        Ok(out)
    }
    /// A property list terminated by "None".
    fn props(&mut self, ptr: &str, sizes: &[usize], end: Option<usize>) -> Result<Map<String, Value>, String> {
        let mut m = Map::new();
        loop {
            if end.is_some_and(|e| self.pos >= e) {
                return Err("property list overran its struct".into());
            }
            let name = self.fstring()?;
            if name == "None" {
                return Ok(m);
            }
            let key = unique_key(&m, &name);
            // A Palworld world is mostly buildings, items and foliage, hundreds of megabytes of
            // values with no meaning on their own: only its characters are read; the rest is
            // kept as it is.
            self.drop_next = false;
            self.skip_next = self.pal_world && ptr == "/worldSaveData" && name != "CharacterSaveParameterMap";
            // Stat point lists mean something only for a player (the record says it is one
            // before them); a big world's Pals carry hundreds of thousands of such values.
            if self.pal_world && pal::player_list(&name) && pal::character_params(ptr) && m.get("IsPlayer") != Some(&Value::Bool(true)) {
                self.skip_next = true;
                self.drop_next = true;
            }
            let v = if self.full_types { self.prop5(&child(ptr, &key), sizes)? } else { self.prop(&child(ptr, &key), sizes)? };
            self.skip_next = false;
            // A part of a world's character left unread isn't listed at all (it stays in the file).
            if !std::mem::take(&mut self.drop_next) {
                m.insert(key, v);
            }
        }
    }
    /// One property after its name: type, size, tag data, value.
    fn prop(&mut self, ptr: &str, sizes: &[usize]) -> Result<Value, String> {
        let ty = self.fstring()?;
        if self.pal && self.pal_early.is_none() && ptr.contains("/SaveParameter/") {
            self.pal_early = pal::early_layout(ptr.rsplit('/').next().unwrap_or_default(), &ty);
        }
        if self.pal_world && pal::left_unread(ptr, &ty) {
            self.skip_next = true;
            self.drop_next = true;
        }
        let size_off = self.pos;
        let size = self.i32()?;
        let _index = self.i32()?;
        if size < 0 || size as usize > self.d.len() {
            return Err("bad property size".into());
        }
        let size = size as usize;
        let mut chain = sizes.to_vec();
        chain.push(size_off);
        match ty.as_str() {
            "BoolProperty" => {
                let v = self.scalar(Kind::Bool, ptr, &chain)?;
                self.guid()?;
                Ok(v)
            }
            "StructProperty" => {
                let st = self.fstring()?;
                self.take(16)?;
                self.guid()?;
                let start = self.pos;
                Ok(self.value_or_skip(start, size, |p| p.struct_value(&st, size, ptr, &chain)))
            }
            "ByteProperty" | "EnumProperty" => {
                let en = self.fstring()?;
                self.guid()?;
                let start = self.pos;
                Ok(self.value_or_skip(start, size, |p| {
                    if ty == "ByteProperty" && en == "None" && size == 1 {
                        p.scalar(Kind::U8, ptr, &chain)
                    } else {
                        p.fstring().map(Value::String)
                    }
                }))
            }
            "ArrayProperty" => {
                let inner = self.fstring()?;
                self.guid()?;
                let start = self.pos;
                Ok(self.value_or_skip(start, size, |p| p.array(&inner, start + size, ptr, &chain)))
            }
            "NameProperty" | "ObjectProperty" | "SoftObjectProperty" | "InterfaceProperty" | "ClassProperty" => {
                self.guid()?;
                let start = self.pos;
                Ok(self.value_or_skip(start, size, |p| p.fstring().map(Value::String)))
            }
            "SetProperty" | "MapProperty" => {
                let kt = self.fstring()?;
                let vt = if ty == "MapProperty" { self.fstring()? } else { String::new() };
                self.guid()?;
                let start = self.pos;
                if self.pos + size > self.d.len() {
                    return Err("property runs past the file".into());
                }
                let value = self.value_or_skip(start, size, |p| p.legacy_container(&kt, &vt, ptr, &chain));
                Ok(match value {
                    Value::String(_) => Value::String(format!("<{ty}: {size} bytes>")),
                    v => v,
                })
            }
            other => {
                self.guid()?;
                let start = self.pos;
                match Self::kind_of(other) {
                    Some(k) => Ok(self.value_or_skip(start, size, |p| p.scalar(k, ptr, &chain))),
                    None => {
                        self.take(size)?;
                        Ok(Value::String(format!("<{other}: {size} bytes>")))
                    }
                }
            }
        }
    }
    fn type_name(&mut self, depth: usize) -> Result<TypeName, String> {
        let name = self.fstring()?;
        let n = self.i32()?;
        if !(0..=8).contains(&n) || depth > 16 {
            return Err("bad property type".into());
        }
        let inner = (0..n).map(|_| self.type_name(depth + 1)).collect::<Result<_, _>>()?;
        Ok(TypeName { name, inner })
    }
    /// One UE 5.4+ property after its name: complete type, size, flags, value.
    fn prop5(&mut self, ptr: &str, sizes: &[usize]) -> Result<Value, String> {
        let ty = self.type_name(0)?;
        if self.pal_world && pal::left_unread(ptr, &ty.name) {
            self.skip_next = true;
            self.drop_next = true;
        }
        let size_off = self.pos;
        let size = self.i32()?;
        if size < 0 || size as usize > self.d.len() {
            return Err("bad property size".into());
        }
        let size = size as usize;
        let flags_at = self.pos;
        let flags = self.u8()?;
        if flags & !0x1F != 0 || flags & TAG_EXTENSIONS != 0 {
            return Err("unsupported property tag flags".into());
        }
        if flags & TAG_ARRAY_INDEX != 0 {
            self.i32()?;
        }
        if flags & TAG_GUID != 0 {
            self.take(16)?;
        }
        if ty.name == "BoolProperty" {
            // The value is the flag; nothing follows.
            let end = self.pos;
            self.pos = flags_at;
            let v = self.scalar(Kind::TagBool(flags & !TAG_BOOL_TRUE), ptr, sizes)?;
            self.leaves.last_mut().unwrap().end = flags_at + 1;
            self.pos = end;
            return Ok(v);
        }
        let mut chain = sizes.to_vec();
        chain.push(size_off);
        let start = self.pos;
        Ok(self.value_or_skip(start, size, |p| {
            // A byte with an enum type is the enumerator's name, unless it's one raw byte.
            if ty.name == "ByteProperty" && size == 1 {
                return p.scalar(Kind::U8, ptr, &chain);
            }
            p.typed(&ty, ptr, &chain, flags & TAG_NATIVE != 0)
        }))
    }
    /// A value of a known UE 5.4+ type (also the elements of arrays, sets and maps).
    fn typed(&mut self, ty: &TypeName, ptr: &str, sizes: &[usize], native: bool) -> Result<Value, String> {
        let param = |i: usize| ty.inner.get(i).ok_or_else(|| format!("{} without its type", ty.name));
        match ty.name.as_str() {
            "StructProperty" => {
                let st = param(0)?.name.as_str();
                if let Some(r) = self.native5(st, ptr, sizes) {
                    return r;
                }
                if native {
                    return Err("struct in its own binary form".into());
                }
                self.props(ptr, sizes, None).map(Value::Object)
            }
            "ArrayProperty" | "SetProperty" => {
                let inner = param(0)?;
                if ty.name == "SetProperty" && self.i32()? != 0 {
                    return Err("set with removed entries".into());
                }
                let count_at = self.pos;
                let n = self.count()?;
                if inner.name == "ByteProperty" && inner.inner.is_empty() && self.pal && pal::character_raw(ptr) {
                    if let Some(v) = self.character(self.pos + n, ptr, sizes, count_at) {
                        return Ok(v);
                    }
                }
                if inner.name == "ByteProperty" && inner.inner.is_empty() && (n > 4096 || (self.pal && n > 256)) {
                    self.take(n)?;
                    return Ok(Value::String(format!("<{n} bytes>")));
                }
                (0..n).map(|i| self.typed(inner, &format!("{ptr}/{i}"), sizes, false)).collect::<Result<Vec<_>, _>>().map(Value::Array)
            }
            "MapProperty" => {
                let (kt, vt) = (param(0)?, param(1)?);
                if self.i32()? != 0 {
                    return Err("map with removed entries".into());
                }
                let n = self.count()?;
                let mut m = Map::new();
                for _ in 0..n {
                    // Keys are shown as the entry's name, not edited.
                    let leaves = self.leaves.len();
                    let key = key_text(&self.typed(kt, "\u{0}key", sizes, false)?);
                    self.leaves.truncate(leaves);
                    let k = unique_key(&m, &key);
                    let v = self.typed(vt, &child(ptr, &k), sizes, false)?;
                    m.insert(k, v);
                }
                Ok(Value::Object(m))
            }
            "BoolProperty" => self.scalar(Kind::Bool, ptr, sizes),
            "ByteProperty" if ty.inner.is_empty() => self.scalar(Kind::U8, ptr, sizes),
            "ByteProperty" | "EnumProperty" | "NameProperty" | "ObjectProperty" | "ClassProperty" | "InterfaceProperty" => {
                self.fstring().map(Value::String)
            }
            "SoftObjectProperty" | "SoftClassProperty" => {
                let parts = [self.fstring()?, self.fstring()?, self.fstring()?];
                Ok(Value::String(parts.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(":")))
            }
            other => match Self::kind_of(other) {
                Some(k) => self.scalar(k, ptr, sizes),
                None => Err(format!("unsupported type {other}")),
            },
        }
    }
    /// An element count that can't be more than the bytes left.
    fn count(&mut self) -> Result<usize, String> {
        let n = self.i32()?;
        if n < 0 || n as usize > self.limit.saturating_sub(self.pos) {
            return Err("bad element count".into());
        }
        Ok(n as usize)
    }
    /// Structs UE 5 writes as raw values.
    fn native5(&mut self, st: &str, ptr: &str, sizes: &[usize]) -> Option<Result<Value, String>> {
        let (kind, n) = match st {
            "Vector" | "Rotator" => (if self.lwc { Kind::F64 } else { Kind::F32 }, 3),
            "Vector2D" => (if self.lwc { Kind::F64 } else { Kind::F32 }, 2),
            "Vector4" | "Quat" => (if self.lwc { Kind::F64 } else { Kind::F32 }, 4),
            "LinearColor" => (Kind::F32, 4),
            "Color" => (Kind::U8, 4),
            "IntPoint" => (Kind::I32, 2),
            "IntVector" => (Kind::I32, 3),
            "DateTime" | "Timespan" => return Some(self.scalar(Kind::I64, ptr, sizes)),
            "Guid" => return Some(self.take(16).map(|b| Value::String(b.iter().map(|x| format!("{x:02x}")).collect()))),
            _ => return None,
        };
        Some((0..n).map(|i| self.scalar(kind, &format!("{ptr}/{i}"), sizes)).collect::<Result<Vec<_>, _>>().map(Value::Array))
    }
    /// Parse a value that must occupy exactly `size` bytes; on any mismatch, skip it
    /// (read-only) and drop leaves registered while trying.
    fn value_or_skip(&mut self, start: usize, size: usize, f: impl FnOnce(&mut Self) -> Result<Value, String>) -> Value {
        // Leaves are numbered in order, so the ones added by a failed try are those past `leaves`
        // (no copy of the whole map per value: big saves have tens of thousands of them).
        let leaves = self.leaves.len();
        if std::mem::take(&mut self.skip_next) {
            self.pos = start + size;
            return Value::String(format!("<{size} bytes>"));
        }
        let outer = self.limit;
        self.limit = start.saturating_add(size).min(outer);
        let r = f(self);
        self.limit = outer;
        // A value that failed part-way may have left a mark meant for one of its own properties.
        self.skip_next = false;
        self.drop_next = false;
        match r {
            Ok(v) if self.pos == start + size => v,
            r => {
                if std::env::var_os("GVAS_DEBUG").is_some() {
                    eprintln!("SKIP {size} bytes: {:?}", r.as_ref().err());
                }
                self.forget_from(leaves);
                self.pos = start + size;
                Value::String(format!("<{size} bytes>"))
            }
        }
    }
    fn native(&mut self, st: &str, size: usize, ptr: &str, sizes: &[usize]) -> Option<Result<Value, String>> {
        let &(_, comp, n) = NATIVE.iter().find(|(name, _, _)| *name == st)?;
        let kind = match comp {
            "f" if size == n * 8 => Kind::F64, // UE5 large world coordinates
            "f" | "f32" => Kind::F32,
            "u8" => Kind::U8,
            _ => Kind::I32,
        };
        Some((0..n).map(|i| self.scalar(kind, &format!("{ptr}/{i}"), sizes)).collect::<Result<Vec<_>, _>>().map(Value::Array))
    }
    fn struct_value(&mut self, st: &str, size: usize, ptr: &str, sizes: &[usize]) -> Result<Value, String> {
        if st == "Guid" && size == 16 {
            return Ok(Value::String(self.take(16)?.iter().map(|b| format!("{b:02x}")).collect()));
        }
        if let Some(r) = self.native(st, size, ptr, sizes) {
            return r;
        }
        let end = self.pos + size;
        if st == "GrimItemInstanceHandle" {
            // Titan Quest II: the item's package and asset paths, then the instance data
            // (kept as it is). The asset's last part names the item.
            let package = self.fstring()?;
            let asset = self.fstring()?;
            if self.pos > end || !package.starts_with('/') {
                return Err("not an item handle".into());
            }
            self.pos = end;
            let item = asset.rsplit(['.', '/']).next().unwrap_or(&asset).to_string();
            let mut m = Map::new();
            m.insert("Item".into(), Value::String(item));
            m.insert("Asset".into(), Value::String(asset));
            return Ok(Value::Object(m));
        }
        let first = self.leaves.len();
        let mut m = self.props(ptr, sizes, Some(end))?;
        if self.pal && st == pal::CHARACTER_STRUCT {
            // Shown but not editable: turning a player into a Pal (or back) changes which fields
            // the record has, and the game does not expect it.
            let p = child(ptr, "IsPlayer");
            // Only this struct's own values are looked at (they are the last ones listed).
            let own = self.editable.iter().rev().take_while(|e| e.1 >= first).position(|e| e.0 == p);
            if let Some(i) = own.map(|back| self.editable.len() - 1 - back) {
                self.editable.remove(i);
            }
            self.left_out_fields(&mut m, ptr, sizes);
        }
        Ok(Value::Object(m))
    }
    /// Forgets the values registered from leaf `from` on (a try that didn't fit).
    fn drop_leaves_from(&mut self, from: usize) {
        if self.leaves.len() > from {
            self.forget_from(from);
            self.passive_lists.retain(|id, _| *id < from);
        }
    }
    /// Takes the leaves from `from` on, and their pointers, off the end.
    fn forget_from(&mut self, from: usize) {
        self.leaves.truncate(from);
        while self.editable.last().is_some_and(|e| e.1 >= from) {
            self.editable.pop();
        }
    }
    /// One passive skill slot: a name read at `start` (`present`), or an empty slot there.
    #[allow(clippy::too_many_arguments)]
    fn passive(&mut self, ptr: &str, start: usize, present: bool, sizes: &[usize], count_at: usize, list: &str, v: Value) -> Value {
        let id = self.leaves.len();
        self.editable.push((ptr.to_string(), id));
        let sizes = self.chain(sizes);
        self.leaves.push(Leaf { start, end: self.pos, kind: Kind::Passive(present), sizes, count: Some(count_at) });
        self.passive_lists.insert(id, list.to_string());
        v
    }
    /// A Palworld character's `RawData`: its property list, 4 bytes and a group GUID, ending at
    /// `end`. `None` (nothing read) when the bytes aren't that.
    fn character(&mut self, end: usize, ptr: &str, sizes: &[usize], count_at: usize) -> Option<Value> {
        let (pos, leaves) = (self.pos, self.leaves.len());
        let mut chain = sizes.to_vec();
        chain.push(count_at);
        match self.props(ptr, &chain, Some(end)) {
            Ok(m) if self.pos + 20 == end => {
                self.pos = end;
                Some(Value::Object(m))
            }
            _ => {
                self.pos = pos;
                self.drop_leaves_from(leaves);
                None
            }
        }
    }
    /// Shows the character fields this save leaves out (at their default value), each ready to
    /// be written as a new property just before the list's `None`.
    fn left_out_fields(&mut self, m: &mut Map<String, Value>, ptr: &str, sizes: &[usize]) {
        // Only the older tags can be written here; UE 5.4 ones are left as they are.
        let none_at = self.pos.wrapping_sub(9);
        if self.full_types || self.d.get(none_at..self.pos) != Some(b"\x05\0\0\0None\0".as_slice()) {
            return;
        }
        let player = m.get("IsPlayer") == Some(&Value::Bool(true));
        for (i, &(name, _, default, who)) in pal::FIELDS.iter().enumerate() {
            let fits = who == pal::Who::Both || (who == pal::Who::Player) == player;
            if !fits || m.contains_key(name) {
                continue;
            }
            let p = child(ptr, name);
            self.editable.push((p, self.leaves.len()));
            let sizes = self.chain(sizes);
            self.leaves.push(Leaf { start: none_at, end: none_at, kind: Kind::NewField(i as u8, false), sizes, count: None });
            m.insert(name.to_string(), Value::from(default));
        }
    }
    /// Whether the next bytes start a Titan Quest II block: a name, a class path and a byte size
    /// that fits before `end`. The position is left where it was.
    fn looks_like_blocks(&mut self, n: usize, end: usize) -> bool {
        let at = self.pos;
        let ok = n > 0
            && (|| -> Result<bool, String> {
                let name = self.fstring()?;
                let class = self.fstring()?;
                let size = self.i32()?;
                Ok(!name.is_empty() && class.starts_with('/') && size >= 0 && self.pos + size as usize <= end)
            })()
            .unwrap_or(false);
        self.pos = at;
        ok
    }
    fn array(&mut self, inner: &str, end: usize, ptr: &str, sizes: &[usize]) -> Result<Value, String> {
        let count_at = self.pos;
        let n = self.i32()?;
        if n < 0 {
            return Err("bad array length".into());
        }
        let n = n as usize;
        if inner == "ByteProperty" && self.pal && end.checked_sub(self.pos) == Some(n) && pal::character_raw(ptr) {
            if let Some(v) = self.character(end, ptr, sizes, count_at) {
                return Ok(v);
            }
        }
        // Palworld keeps most of a world (items, buildings, bases) as long byte arrays of its own
        // format: listed byte by byte they made a big world too large to open, and a byte there
        // means nothing on its own.
        if inner == "ByteProperty" && self.pal && n > 256 && end.checked_sub(self.pos) == Some(n) {
            self.pos = end;
            return Ok(Value::String(format!("<{n} bytes>")));
        }
        let item = |i: usize| format!("{ptr}/{i}");
        let mut out = Vec::new();
        match inner {
            "StructProperty" => {
                self.fstring()?;
                self.fstring()?;
                let size_off = self.pos;
                let total = self.i32()? as usize;
                self.i32()?;
                let st = self.fstring()?;
                self.take(16)?;
                self.guid()?;
                let mut chain = sizes.to_vec();
                chain.push(size_off);
                let each = if n > 0 { total / n } else { 0 };
                // Only Titan Quest II's `m_SerializedSaveGameData/DataArray` holds named blocks; any
                // other game's `SaveGameData` struct array is read as ordinary property lists.
                if st == "SaveGameData" && ptr.ends_with("/m_SerializedSaveGameData/DataArray") && self.looks_like_blocks(n, end) {
                    // Titan Quest II: each element is a named block (name, class, byte size, one
                    // flag byte, then a property list). The name becomes the element's `key`.
                    for i in 0..n {
                        let name = self.fstring()?;
                        let class = self.fstring()?;
                        let block_off = self.pos;
                        let size = usize::try_from(self.i32()?).map_err(|_| "bad block size")?;
                        let start = self.pos;
                        let block_end = start.checked_add(size).filter(|&e| e <= end).ok_or("block runs past its array")?;
                        // Later versions put a flag byte before the properties.
                        let name_len = self.d.get(start..start + 4).map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                        let plain = (2..=256).contains(&name_len) && self.d.get(start + 3 + name_len as usize) == Some(&0);
                        if !plain {
                            self.u8()?;
                        }
                        let mut inner = chain.clone();
                        inner.push(block_off);
                        let mut m = Map::new();
                        m.insert("key".into(), Value::String(name));
                        m.insert("class".into(), Value::String(class));
                        m.extend(self.props(&item(i), &inner, Some(block_end))?);
                        if self.pos > block_end {
                            return Err("block overran its size".into());
                        }
                        self.pos = block_end;
                        out.push(Value::Object(m));
                    }
                    return Ok(Value::Array(out));
                }
                for i in 0..n {
                    // Elements of a property-list struct differ in size; each ends at its own "None".
                    let raw = st == "Guid" || NATIVE.iter().any(|(name, _, _)| *name == st);
                    out.push(if raw { self.struct_value(&st, each, &item(i), &chain)? } else { Value::Object(self.props(&item(i), &chain, None)?) });
                }
            }
            "BoolProperty" => (0..n).try_for_each(|i| self.scalar(Kind::Bool, &item(i), sizes).map(|v| out.push(v)))?,
            // An embedded file compressed by Unreal (Hogwarts Legacy's database uses Oodle,
            // which has no open decoder): far too many bytes to list, and nothing to edit.
            "ByteProperty" if end - self.pos == n && n > 4096 && self.d[self.pos..].starts_with(&[0xC1, 0x83, 0x2A, 0x9E]) => {
                self.pos = end;
                return Ok(Value::String(format!("<{n} bytes of compressed Unreal data>")));
            }
            // A long byte array is an embedded blob (a packed record list, a picture): listed byte
            // by byte it takes hundreds of times its size and a byte there means nothing on its
            // own. It is kept as it is, like the long arrays inside maps.
            "ByteProperty" if end - self.pos == n && n > 4096 => {
                self.pos = end;
                return Ok(Value::String(format!("<{n} bytes>")));
            }
            "ByteProperty" if end - self.pos == n => (0..n).try_for_each(|i| self.scalar(Kind::U8, &item(i), sizes).map(|v| out.push(v)))?,
            "NameProperty" if self.pal && pal::passive_list(ptr) => {
                for i in 0..n {
                    let start = self.pos;
                    let v = Value::String(self.fstring()?);
                    out.push(self.passive(&item(i), start, true, sizes, count_at, ptr, v));
                }
                for i in n..n.max(pal::PASSIVE_SLOTS) {
                    let at = self.pos;
                    out.push(self.passive(&item(i), at, false, sizes, count_at, ptr, Value::String(String::new())));
                }
            }
            "NameProperty" | "EnumProperty" | "ObjectProperty" | "SoftObjectProperty" => {
                for _ in 0..n {
                    out.push(Value::String(self.fstring()?));
                }
            }
            other => {
                let k = Self::kind_of(other).ok_or("unsupported array type")?;
                // Every listed number is an editable value of its own, about a hundred bytes of
                // tree: a count that is damaged (or a list of millions) would take gigabytes.
                // A long list that fills the property is kept as it is.
                let room = end.saturating_sub(self.pos);
                if n > MAX_LISTED && room % n == 0 && (1..=8).contains(&(room / n)) {
                    self.pos = end;
                    return Ok(Value::String(format!("<{n} values>")));
                }
                (0..n).try_for_each(|i| self.scalar(k, &item(i), sizes).map(|v| out.push(v)))?;
            }
        }
        Ok(Value::Array(out))
    }
}

#[derive(Clone, Debug)]
struct GvasBackend {
    /// The save's bytes, shared (not copied) with the reader that unpacked them.
    raw: Arc<Vec<u8>>,
    leaves: Vec<Leaf>,
    /// Palworld passive slots and the list each belongs to.
    passive_lists: HashMap<usize, String>,
}

/// A map key as the entry's name: text as is, numbers written out, struct fields joined.
fn key_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(m) => m.values().map(key_text).collect::<Vec<_>>().join("|"),
        Value::Array(a) => a.iter().map(key_text).collect::<Vec<_>>().join("|"),
        other => other.to_string(),
    }
}

fn fstring_bytes(s: &str) -> Vec<u8> {
    if s.is_empty() {
        return 0i32.to_le_bytes().to_vec();
    }
    if s.is_ascii() {
        let mut out = ((s.len() + 1) as i32).to_le_bytes().to_vec();
        out.extend_from_slice(s.as_bytes());
        out.push(0);
        out
    } else {
        let units: Vec<u16> = s.encode_utf16().collect();
        let mut out = (-((units.len() + 1) as i32)).to_le_bytes().to_vec();
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
        out
    }
}

fn encode(kind: Kind, v: &Value) -> Result<Vec<u8>, String> {
    macro_rules! int {
        ($t:ty) => {
            (int_in(v, <$t>::MIN as i128, <$t>::MAX as i128, "This number")? as $t).to_le_bytes().to_vec()
        };
    }
    Ok(match kind {
        Kind::I8 => int!(i8),
        Kind::I16 => int!(i16),
        Kind::I32 => int!(i32),
        Kind::I64 => int!(i64),
        Kind::U8 => int!(u8),
        Kind::U16 => int!(u16),
        Kind::U32 => int!(u32),
        Kind::U64 => int!(u64),
        Kind::F32 => (v.as_f64().ok_or("must be a number")? as f32).to_le_bytes().to_vec(),
        Kind::F64 => v.as_f64().ok_or("must be a number")?.to_le_bytes().to_vec(),
        Kind::Bool => vec![v.as_bool().ok_or("must be on/off")? as u8],
        Kind::TagBool(rest) => vec![rest | if v.as_bool().ok_or("must be on/off")? { TAG_BOOL_TRUE } else { 0 }],
        Kind::Str => fstring_bytes(v.as_str().ok_or("must be text")?),
        Kind::NewField(f, early) => new_field(f as usize, early, v)?,
        Kind::Passive(_) => match v.as_str().ok_or("must be text")? {
            "" => vec![],
            id if pal::passive_name(id).is_some() => fstring_bytes(id),
            _ => return Err("not a passive skill this editor knows".into()),
        },
    })
}

/// A whole new property for Palworld character field `f`, holding `v`.
fn new_field(f: usize, early: bool, v: &Value) -> Result<Vec<u8>, String> {
    let (ty, len) = pal::property_type(f, early);
    let value = match ty {
        "ByteProperty" => encode(Kind::U8, v)?,
        "IntProperty" if pal::FIELDS[f].1 == pal::Width::Small => (int_in(v, 0, 255, "This number")? as i32).to_le_bytes().to_vec(),
        "IntProperty" => encode(Kind::I32, v)?,
        "Int64Property" => encode(Kind::I64, v)?,
        _ => encode(Kind::U16, v)?,
    };
    debug_assert_eq!(value.len(), len);
    let mut out = fstring_bytes(pal::FIELDS[f].0);
    out.extend(fstring_bytes(ty));
    out.extend((len as i32).to_le_bytes());
    out.extend(0i32.to_le_bytes());
    if ty == "ByteProperty" {
        out.extend(fstring_bytes("None"));
    }
    out.push(0); // no property GUID
    out.extend(value);
    Ok(out)
}

impl Backend for GvasBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        let mut size_delta: HashMap<usize, i64> = HashMap::new();
        for (id, v) in changes {
            let l = &self.leaves[*id];
            let bytes = encode(l.kind, v)?;
            let delta = bytes.len() as i64 - (l.end - l.start) as i64;
            if delta != 0 {
                for &s in l.sizes.iter() {
                    *size_delta.entry(s).or_default() += delta;
                }
            }
            // A passive slot filled or emptied: its list has one name more or less.
            if let (Some(count), Kind::Passive(was)) = (l.count, l.kind) {
                let now = v.as_str().is_some_and(|s| !s.is_empty());
                if now != was {
                    *size_delta.entry(count).or_default() += if now { 1 } else { -1 };
                }
            }
            p.add(l.start, l.end, bytes);
        }
        for (off, delta) in size_delta {
            let old = i32::from_le_bytes(self.raw[off..off + 4].try_into().unwrap()) as i64;
            let new = i32::try_from(old + delta).map_err(|_| "property too large")?;
            p.add(off, off + 4, new.to_le_bytes().to_vec());
        }
        p.apply(&self.raw)
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        if matches!(self.leaves[leaf].kind, Kind::F32) {
            crate::tree::round_f32(v)
        } else {
            v
        }
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        encode(self.leaves[leaf].kind, v).map(|_| ())
    }

    /// Passive skills stay packed at the front of their list: emptying one moves the ones after
    /// it up, and a name put in a later empty slot moves to the first empty one.
    fn derived(&self, leaf: usize, view: &Value) -> Vec<(String, Value)> {
        let Some(list) = self.passive_lists.get(&leaf) else { return vec![] };
        let Some(Value::Array(a)) = view.pointer(list) else { return vec![] };
        let mut packed: Vec<Value> = a.iter().filter(|v| v.as_str().is_some_and(|s| !s.is_empty())).cloned().collect();
        packed.resize(a.len(), Value::String(String::new()));
        packed.into_iter().enumerate().map(|(i, v)| (format!("{list}/{i}"), v)).collect()
    }

    fn choices(&self, leaf: usize, _view: &Value) -> Option<std::sync::Arc<Vec<String>>> {
        static IDS: std::sync::OnceLock<std::sync::Arc<Vec<String>>> = std::sync::OnceLock::new();
        matches!(self.leaves[leaf].kind, Kind::Passive(_))
            .then(|| IDS.get_or_init(|| std::sync::Arc::new(std::iter::once(String::new()).chain(pal::passives().iter().map(|p| p.0.to_string())).collect())).clone())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// Values between checks of the budget and the Cancel button.
const CHECK_EVERY: usize = 4096;

/// What one value (with its path, its place in the file, the copies the editor keeps to show
/// what changed, and its row in the Values list) costs in memory, measured on real saves.
const BYTES_PER_LEAF: u64 = 1300;

/// How many values the tree may hold: what the free memory lets it (the whole of a big
/// Palworld world used to be refused, whatever the machine had). The tests set it lower.
fn leaf_limit() -> u64 {
    #[cfg(test)]
    if let Some(n) = TEST_LIMIT.with(|c| c.get()) {
        return n;
    }
    crate::memory::tree_budget() / BYTES_PER_LEAF
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_LIMIT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// A save whose tree wouldn't fit in the free memory is left to the hex view and Value search.
const TOO_BIG: &str = "too big for the tree view";

thread_local! {
    /// Palworld characters are read as properties; turned off for a world too big for that.
    static PAL_CHARACTERS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    parse_shared(d, None)
}

/// Reads a save that is handed over rather than borrowed, so that the editor keeps it without
/// a copy (a Palworld world unpacks to hundreds of megabytes). The bytes come back when they
/// aren't an Unreal save this reader can open.
pub fn parse_owned(d: Vec<u8>) -> Result<TreeDoc, Vec<u8>> {
    let own = Arc::new(d);
    let r = parse_shared(&own, Some(&own));
    match r {
        Ok(t) => Ok(t),
        Err(_) => Err(Arc::try_unwrap(own).unwrap_or_else(|a| a.as_ref().clone())),
    }
}

fn parse_shared(d: &[u8], own: Option<&Arc<Vec<u8>>>) -> Result<TreeDoc, String> {
    // A Palworld world with more characters than the memory holds as values still opens,
    // with the characters left as bytes (as before they were read).
    let first = match parse_checked(d, own) {
        Err(e) if e == TOO_BIG && d.windows(25).any(|w| w == b"CharacterSaveParameterMap") => {
            PAL_CHARACTERS.with(|c| c.set(false));
            let r = parse_checked(d, own);
            PAL_CHARACTERS.with(|c| c.set(true));
            r
        }
        r => r,
    };
    match first {
        Err(e) if e == TOO_BIG => {
            crate::progress::note_too_big(d.len());
            Err(e)
        }
        r => r,
    }
}

/// The result of a second way of reading: the first reading's error is the one reported
/// when both fail, except that running out of memory or Cancel is always reported as such.
fn retry(first: Result<TreeDoc, String>, second: impl FnOnce() -> Result<TreeDoc, String>, e: String) -> Result<TreeDoc, String> {
    let stop = |r: &Result<TreeDoc, String>| matches!(r, Err(x) if x == TOO_BIG || x == "cancelled");
    let r = if first.is_ok() || stop(&first) { first } else { second() };
    if stop(&r) || r.is_ok() {
        r
    } else {
        Err(e)
    }
}

fn parse_checked(d: &[u8], own: Option<&Arc<Vec<u8>>>) -> Result<TreeDoc, String> {
    match parse_as(d, false, 0, own) {
        Err(e) if e == TOO_BIG || e == "cancelled" => Err(e),
        Err(e) if e.starts_with("unexpected data after properties") => retry(parse_as(d, true, 0, own), || parse_as_magic(d, false, 0, b"GVAS", true, own), e),
        // Mortal Shell (UE 4.25) puts an 8-byte timestamp between the class name and the
        // properties; Wandering Sword (UE 4.26) a 4-byte zero.
        Err(e) => retry(parse_as(d, false, 8, own), || parse_as(d, false, 4, own), e),
        r => r,
    }
}

/// `sections`: the properties are several lists one after another (Ace Combat 8 packs its
/// save that way), each shown as "Section n".
fn parse_as(d: &[u8], sections: bool, stamp: usize, own: Option<&Arc<Vec<u8>>>) -> Result<TreeDoc, String> {
    parse_as_magic(d, sections, stamp, b"GVAS", false, own)
}

/// SaveExtension slot files (Atomic Heart) start with the number 1 where `GVAS` would be.
#[cfg(test)]
pub fn parse_slot(d: &[u8]) -> Result<TreeDoc, String> {
    parse_as_magic(d, false, 0, &[1, 0, 0, 0], false, None)
}

/// `tail_ok`: bytes after the properties (Maneater's world actors) are kept as they are.
fn parse_as_magic(d: &[u8], sections: bool, stamp: usize, magic: &[u8], tail_ok: bool, own: Option<&Arc<Vec<u8>>>) -> Result<TreeDoc, String> {
    let stopped = std::cell::Cell::new(None);
    let r = parse_body(d, sections, stamp, magic, tail_ok, &stopped, own);
    match stopped.get() {
        Some(Stop::TooBig) => Err(TOO_BIG.into()),
        Some(Stop::Cancelled) => Err("cancelled".into()),
        None => r,
    }
}

fn parse_body(d: &[u8], sections: bool, stamp: usize, magic: &[u8], tail_ok: bool, stopped: &std::cell::Cell<Option<Stop>>, own: Option<&Arc<Vec<u8>>>) -> Result<TreeDoc, String> {
    let mut p = P { d, pos: 0, leaves: vec![], editable: Vec::new(), full_types: false, lwc: false, stopped, pal: false, pal_early: None, passive_lists: HashMap::new(), pal_world: false, skip_next: false, drop_next: false, limit: d.len(), last_chain: Arc::new([]) };
    if p.take(4)? != magic {
        return Err("not GVAS".into());
    }
    let save_version = p.i32()?;
    p.i32()?; // UE4 package version
    // UE5 package version (some UE4.25 games write save version 3 without it: the engine
    // major version, 4, follows directly instead).
    if save_version >= 3 && !matches!(p.d.get(p.pos..p.pos + 2), Some(&[4, 0])) {
        p.i32()?;
    }
    let engine = p.take(10)?; // engine major/minor/patch + changelist
    let (major, minor) = (u16::from_le_bytes([engine[0], engine[1]]), u16::from_le_bytes([engine[2], engine[3]]));
    p.full_types = (major, minor) >= (5, 4);
    p.lwc = major >= 5;
    p.fstring()?; // branch
    p.i32()?; // custom version format
    let n = p.i32()?;
    if !(0..10_000).contains(&n) {
        return Err("bad custom version count".into());
    }
    p.take(n as usize * 20)?;
    let class = p.fstring()?;
    p.pal = class.starts_with("/Script/Pal.") && PAL_CHARACTERS.with(|c| c.get());
    p.pal_world = class == "/Script/Pal.PalWorldSaveGame";
    if p.full_types {
        p.u8()?; // flags byte after the class name (0)
    }
    if stamp > 0 {
        p.take(stamp)?;
    }
    let props = if sections {
        let mut out = Map::new();
        while p.pos < d.len() {
            let key = format!("Section {}", out.len() + 1);
            let m = p.props(&child("", &key), &[], None)?;
            out.insert(key, Value::Object(m));
        }
        out
    } else {
        p.props("", &[], None)?
    };
    let mut props = props;
    if p.full_types && d.len() - p.pos > 16 && d[p.pos..].iter().any(|&b| b != 0) {
        // Some UE 5 games (Mortal Shell II) follow the properties with a counted list of
        // save objects, each a class, a GUID and its own property list.
        let (pos, leaves) = (p.pos, p.leaves.len());
        match p.save_objects() {
            Ok(objs) => {
                props.insert("SaveObjects".to_string(), Value::Object(objs));
            }
            Err(_) => {
                p.pos = pos;
                p.forget_from(leaves);
            }
        }
    }
    let trailing = d.len() - p.pos;
    // Wandering Sword (the 4-byte header variant) follows its properties with its own
    // binary records; they are kept byte for byte.
    if trailing > 16 && stamp != 4 && !tail_ok && d[p.pos..].iter().any(|&b| b != 0) {
        return Err(format!("unexpected data after properties ({trailing} bytes)"));
    }
    let short = class.rsplit('.').next().unwrap_or(&class).to_string();
    // Fields a Palworld save left out are written the way its other characters' are.
    let early = p.pal_early.unwrap_or(false);
    for l in &mut p.leaves {
        if let Kind::NewField(f, _) = l.kind {
            l.kind = Kind::NewField(f, early);
        }
    }
    let raw = own.cloned().unwrap_or_else(|| Arc::new(d.to_vec()));
    let backend = GvasBackend { raw, leaves: p.leaves, passive_lists: p.passive_lists };
    let name = if short.is_empty() { "Unreal Engine save".to_string() } else { format!("Unreal Engine save ({short})") };
    let editable: HashMap<String, usize> = p.editable.into_iter().collect();
    Ok(TreeDoc::new(Value::Object(props), editable, name, Box::new(backend)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn fs(s: &str) -> Vec<u8> {
        fstring_bytes(s)
    }

    /// Property header + tag data + value. `tag` goes between size/index and the guid byte.
    fn prop(name: &str, ty: &str, tag: &[u8], value: &[u8], value_in_tag: bool) -> Vec<u8> {
        let mut v = fs(name);
        v.extend(fs(ty));
        v.extend((if value_in_tag { 0 } else { value.len() as i32 }).to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(tag);
        if value_in_tag {
            v.extend(value);
        }
        v.push(0); // no property guid
        if !value_in_tag {
            v.extend(value);
        }
        v
    }

    /// A Palworld world with one Pal: level 5, one passive, and no rank, talents or souls
    /// (left out, as the game does for defaults). `early`: the pre-0.2 `IntProperty` layout.
    fn pal_world(early: bool) -> Vec<u8> {
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend(1009i32.to_le_bytes());
        v.extend([5, 0, 1, 0, 1, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE5+Release-5.1"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/Pal.PalWorldSaveGame"));
        let guid = |name: &str, b: u8| {
            let mut tag = fs("Guid");
            tag.extend([0u8; 16]);
            prop(name, "StructProperty", &tag, &[b; 16], false)
        };
        let mut sp = prop("CharacterID", "NameProperty", &[], &fs("SheepBall"), false);
        sp.extend(prop("IsPlayer", "BoolProperty", &[], &[0], true));
        if early {
            sp.extend(prop("Level", "IntProperty", &[], &5i32.to_le_bytes(), false));
        } else {
            sp.extend(prop("Level", "ByteProperty", &fs("None"), &[5], false));
        }
        let mut list = 1i32.to_le_bytes().to_vec();
        list.extend(fs("Legend"));
        sp.extend(prop("PassiveSkillList", "ArrayProperty", &fs("NameProperty"), &list, false));
        sp.extend(fs("None"));
        let mut tag = fs("PalIndividualCharacterSaveParameter");
        tag.extend([0u8; 16]);
        let mut raw = prop("SaveParameter", "StructProperty", &tag, &sp, false);
        raw.extend(fs("None"));
        raw.extend([0u8; 4]);
        raw.extend([7u8; 16]);
        let mut bytes = (raw.len() as i32).to_le_bytes().to_vec();
        bytes.extend(&raw);
        let mut entry = guid("PlayerUId", 0);
        entry.extend(guid("InstanceId", 9));
        entry.extend(fs("None"));
        entry.extend(prop("RawData", "ArrayProperty", &fs("ByteProperty"), &bytes, false));
        entry.extend(fs("None"));
        let mut map = 0i32.to_le_bytes().to_vec();
        map.extend(1i32.to_le_bytes());
        map.extend(entry);
        let mut mtag = fs("StructProperty");
        mtag.extend(fs("StructProperty"));
        let mut world = prop("CharacterSaveParameterMap", "MapProperty", &mtag, &map, false);
        world.extend(fs("None"));
        let mut wtag = fs("PalWorldSaveData");
        wtag.extend([0u8; 16]);
        v.extend(prop("worldSaveData", "StructProperty", &wtag, &world, false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        v
    }

    /// A struct array property (UE 4 layout) of `n` property-list elements of type `st`.
    fn struct_array(name: &str, st: &str, elems: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = elems.concat();
        let mut v = (elems.len() as i32).to_le_bytes().to_vec();
        v.extend(fs(name));
        v.extend(fs("StructProperty"));
        v.extend((body.len() as i32).to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs(st));
        v.extend([0u8; 16]);
        v.push(0);
        v.extend(body);
        prop(name, "ArrayProperty", &fs("StructProperty"), &v, false)
    }

    /// One world character's map entry: `player` or a Pal, with the parts a real one carries that
    /// the world screen never shows (moves, health, a block of other data `blob` bytes long).
    fn world_character(i: usize, player: bool, blob: usize) -> Vec<u8> {
        let guid = |name: &str, b: [u8; 16]| {
            let mut tag = fs("Guid");
            tag.extend([0u8; 16]);
            prop(name, "StructProperty", &tag, &b, false)
        };
        let mut id = [0u8; 16];
        id[..8].copy_from_slice(&(i as u64).to_le_bytes());
        let mut sp = Vec::new();
        if player {
            sp.extend(prop("IsPlayer", "BoolProperty", &[], &[1], true));
            sp.extend(prop("NickName", "StrProperty", &[], &fs("Player"), false));
        } else {
            sp.extend(prop("CharacterID", "NameProperty", &[], &fs("SheepBall"), false));
        }
        sp.extend(prop("Level", "ByteProperty", &fs("None"), &[(i % 50 + 1) as u8], false));
        sp.extend(prop("Exp", "Int64Property", &[], &(i as i64 * 10).to_le_bytes(), false));
        sp.extend(prop("Gender", "EnumProperty", &fs("EPalGenderType"), &fs("EPalGenderType::Female"), false));
        let mut hp = fs("FixedPoint64");
        hp.extend([0u8; 16]);
        sp.extend(prop("Hp", "StructProperty", &hp, &(-3i64).to_le_bytes(), false));
        let mut moves = 5i32.to_le_bytes().to_vec();
        (0..5).for_each(|m| moves.extend(fs(&format!("EPalWazaID::Move{m}"))));
        sp.extend(prop("MasteredWaza", "ArrayProperty", &fs("EnumProperty"), &moves, false));
        let mut other = (blob as i32).to_le_bytes().to_vec();
        other.extend(vec![3u8; blob]);
        sp.extend(prop("OtherData", "ArrayProperty", &fs("ByteProperty"), &other, false));
        let stat = |n: &str| {
            let mut e = prop("StatusName", "NameProperty", &[], &fs(n), false);
            e.extend(prop("StatusPoint", "IntProperty", &[], &2i32.to_le_bytes(), false));
            e.extend(fs("None"));
            e
        };
        sp.extend(struct_array("GotStatusPointList", "PalGotStatusPoint", &[stat("最大HP"), stat("最大SP"), stat("攻撃力")]));
        let mut list = 1i32.to_le_bytes().to_vec();
        list.extend(fs("Legend"));
        sp.extend(prop("PassiveSkillList", "ArrayProperty", &fs("NameProperty"), &list, false));
        sp.extend(fs("None"));
        let mut tag = fs("PalIndividualCharacterSaveParameter");
        tag.extend([0u8; 16]);
        let mut raw = prop("SaveParameter", "StructProperty", &tag, &sp, false);
        raw.extend(fs("None"));
        raw.extend([0u8; 4]);
        raw.extend([7u8; 16]);
        let mut bytes = (raw.len() as i32).to_le_bytes().to_vec();
        bytes.extend(&raw);
        let mut entry = guid("PlayerUId", [0; 16]);
        entry.extend(guid("InstanceId", id));
        entry.extend(fs("None"));
        entry.extend(prop("RawData", "ArrayProperty", &fs("ByteProperty"), &bytes, false));
        entry.extend(fs("None"));
        entry
    }

    /// A world of `players` players and `pals` Pals, whose other world data (buildings, items)
    /// is `rest` bytes.
    pub(crate) fn big_world(players: usize, pals: usize, blob: usize, rest: usize) -> Vec<u8> {
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend(1009i32.to_le_bytes());
        v.extend([5, 0, 1, 0, 1, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE5+Release-5.1"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/Pal.PalWorldSaveGame"));
        let mut map = 0i32.to_le_bytes().to_vec();
        map.extend(((players + pals) as i32).to_le_bytes());
        (0..players + pals).for_each(|i| map.extend(world_character(i, i < players, blob)));
        let mut mtag = fs("StructProperty");
        mtag.extend(fs("StructProperty"));
        let mut world = prop("CharacterSaveParameterMap", "MapProperty", &mtag, &map, false);
        let mut items = (rest as i32).to_le_bytes().to_vec();
        items.extend((0..rest).map(|i| (i * 7 % 251) as u8));
        world.extend(prop("MapObjectSaveData", "ArrayProperty", &fs("ByteProperty"), &items, false));
        world.extend(fs("None"));
        let mut wtag = fs("PalWorldSaveData");
        wtag.extend([0u8; 16]);
        v.extend(prop("worldSaveData", "StructProperty", &wtag, &world, false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        v
    }

    /// A long byte array (here 2 MB, as a damaged packed save would leave) is kept as bytes, not
    /// listed one value per byte: the file opens holding a few times its size.
    #[test]
    fn a_long_byte_array_is_not_listed_byte_by_byte() {
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend(1009i32.to_le_bytes());
        v.extend([5, 0, 1, 0, 1, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE5+Release-5.1"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/Game.SaveGame"));
        let blob: Vec<u8> = (0..2 << 20).map(|i: u32| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let mut value = (blob.len() as i32).to_le_bytes().to_vec();
        value.extend(&blob);
        v.extend(prop("Blob", "ArrayProperty", &fs("ByteProperty"), &value, false));
        v.extend(prop("Small", "ArrayProperty", &fs("ByteProperty"), &[3, 0, 0, 0, 1, 2, 3], false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        let copy = v.clone();
        let (t, peak) = crate::alloc_count::peak(|| parse_owned(copy).ok().expect("opens"));
        assert!(peak < 8 * v.len(), "held {} MB for a {} MB file", peak >> 20, v.len() >> 20);
        assert_eq!(t.view.pointer("/Blob").and_then(Value::as_str), Some("<2097152 bytes>"));
        assert_eq!(t.view.pointer("/Small").and_then(Value::as_array).map(Vec::len), Some(3));
        assert_eq!(t.to_bytes().unwrap(), v, "unchanged writes back the same");
    }

    /// A list of two million numbers (or a damaged count that claims one) is kept as it is, not
    /// listed as editable values that take a hundred times the file's size.
    #[test]
    fn a_very_long_number_list_is_not_listed_one_by_one() {
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend(1009i32.to_le_bytes());
        v.extend([5, 0, 1, 0, 1, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE5+Release-5.1"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/Game.SaveGame"));
        let n = 2_000_000usize;
        let mut value = (n as i32).to_le_bytes().to_vec();
        value.extend((0..n as u32).flat_map(|i| i.to_le_bytes()));
        v.extend(prop("Big", "ArrayProperty", &fs("IntProperty"), &value, false));
        v.extend(prop("Few", "ArrayProperty", &fs("IntProperty"), &[2, 0, 0, 0, 7, 0, 0, 0, 8, 0, 0, 0], false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        let copy = v.clone();
        let (t, peak) = crate::alloc_count::peak(|| parse_owned(copy).ok().expect("opens"));
        assert!(peak < 4 * v.len(), "held {} MB for a {} MB file", peak >> 20, v.len() >> 20);
        assert_eq!(t.view.pointer("/Big").and_then(Value::as_str), Some("<2000000 values>"));
        assert_eq!(t.view.pointer("/Few/1"), Some(&Value::from(8)));
        assert_eq!(t.to_bytes().unwrap(), v, "unchanged writes back the same");
    }

    /// A world of thousands of Pals opens holding no more than twice its size besides the save
    /// itself (which the reader keeps without a copy): under three times in all. Its make-up is a
    /// public 270 MB world's, scaled down: about 2.9 KB per character and nearly three times as
    /// much other world data as characters.
    #[test]
    fn a_big_palworld_world_opens_within_its_memory_bound() {
        let raw = big_world(3, 5_000, 2_000, 40 << 20);
        let len = raw.len();
        let copy = raw.clone();
        let (t, peak) = crate::alloc_count::peak(|| parse_owned(copy).ok().expect("opens"));
        assert!(peak < 2 * len, "held {} MB for a {} MB world", peak >> 20, len >> 20);
        let map = t.view.pointer("/worldSaveData/CharacterSaveParameterMap").and_then(Value::as_object).unwrap();
        assert_eq!(map.len(), 5_003);
        let players: Vec<&Value> = map.values().filter(|c| c.pointer("/RawData/SaveParameter/IsPlayer") == Some(&Value::Bool(true))).collect();
        assert_eq!(players.len(), 3);
        assert!(players[0].pointer("/RawData/SaveParameter/GotStatusPointList/2/StatusPoint").is_some(), "a player's stat points are read");
        let pal = map.values().next_back().unwrap().pointer("/RawData/SaveParameter").unwrap();
        for (k, read) in [("Level", true), ("Gender", true), ("PassiveSkillList", true), ("Rank", true), ("GotStatusPointList", false), ("MasteredWaza", false), ("OtherData", false), ("Hp", false)] {
            assert_eq!(pal.get(k).is_some(), read, "{k}");
        }
        // An edit changes only its own bytes and the sizes around it.
        let key = map.keys().next_back().unwrap().clone();
        let p = format!("/worldSaveData/CharacterSaveParameterMap/{}/RawData/SaveParameter", crate::tree::esc(&key));
        let mut t = t;
        assert_eq!(t.to_bytes().unwrap(), raw, "unchanged writes back the same");
        t.set(&format!("{p}/Level"), Value::from(44)).unwrap();
        t.set(&format!("{p}/Rank"), Value::from(3)).unwrap();
        let out = t.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer(&format!("{p}/Level")), Some(&Value::from(44)));
        assert_eq!(back.view.pointer(&format!("{p}/Rank")), Some(&Value::from(3)));
        assert_eq!(out[out.len() - (40 << 20)..], raw[raw.len() - (40 << 20)..], "the rest of the world is untouched");
    }

    /// A world too big for the memory budget keeps its characters as bytes, the world screen
    /// still opens (to say so), and the file writes back unchanged.
    #[test]
    fn a_world_too_big_for_memory_keeps_its_characters_as_bytes() {
        let raw = big_world(1, 3_000, 16, 1 << 20);
        TEST_LIMIT.with(|c| c.set(Some(2_000)));
        let t = parse(&raw);
        TEST_LIMIT.with(|c| c.set(None));
        let t = t.expect("opens with the characters as bytes");
        assert!(t.view.pointer("/worldSaveData/CharacterSaveParameterMap").is_some_and(Value::is_string));
        assert!(matches!(crate::game_ui::detect(&t.kind_name, &t.view), Some(crate::game_ui::Game::PalworldWorld)), "the world screen says why");
        assert_eq!(t.to_bytes().unwrap(), raw);
    }

    /// A value that isn't what its type says (an 8-byte struct read as properties) fails at
    /// its own end: its first bytes taken as a text length must not read the rest of the file.
    #[test]
    fn a_misread_value_stops_at_its_own_end() {
        let tail: Vec<u8> = (0..4_000_000u32).map(|i| (i % 251) as u8).collect();
        let mut body = Vec::new();
        let mut tag = fs("FixedPoint64");
        tag.extend([0u8; 16]);
        // Read as a name, these bytes are a UTF-16 length reaching far into the text after.
        body.extend(prop("Hp", "StructProperty", &tag, &[0x00, 0x00, 0xF0, 0xFF, 0, 0, 0, 0], false));
        // A type this reader doesn't know: kept as bytes, so the tree itself costs next to nothing.
        body.extend(prop("Blob", "MysteryProperty", &[], &tail, false));
        let mut v = b"GVAS".to_vec();
        v.extend(2i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend([4, 0, 27, 0, 2, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE4+Release-4.27"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/MyGame.MySaveGame"));
        v.extend(body);
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        let (t, peak) = crate::alloc_count::peak(|| parse(&v).expect("opens"));
        assert_eq!(t.view.pointer("/Hp"), Some(&Value::String("<8 bytes>".into())));
        // The save's own copy, and little more (decoding the rest as text took twice as much).
        assert!(peak < v.len() * 3 / 2, "held {peak} bytes for a {} byte save", v.len());
    }

    fn pal_ptr(t: &TreeDoc) -> String {
        let m = t.view.pointer("/worldSaveData/CharacterSaveParameterMap").and_then(|m| m.as_object()).expect("map read");
        let key = m.keys().next().unwrap().clone();
        format!("/worldSaveData/CharacterSaveParameterMap/{}/RawData/SaveParameter", crate::tree::esc(&key))
    }

    #[test]
    fn palworld_characters_read_and_left_out_fields_are_added() {
        for early in [false, true] {
            let raw = pal_world(early);
            let mut t = parse(&raw).unwrap();
            assert_eq!(t.to_bytes().unwrap(), raw, "unchanged writes back the same");
            let p = pal_ptr(&t);
            assert_eq!(t.view.pointer(&format!("{p}/Level")), Some(&Value::from(5)));
            assert_eq!(t.view.pointer(&format!("{p}/Rank")), Some(&Value::from(1)), "left out: shown at its default");
            assert_eq!(t.view.pointer(&format!("{p}/Talent_HP")), Some(&Value::from(0)));
            assert!(t.view.pointer(&format!("{p}/UnusedStatusPoint")).is_none(), "players only");
            assert_eq!(t.view.pointer(&format!("{p}/IsPlayer")), Some(&Value::Bool(false)));
            assert!(!t.editable.contains_key(&format!("{p}/IsPlayer")), "who the record is stays read-only");
            t.set(&format!("{p}/Rank"), Value::from(4)).unwrap();
            t.set(&format!("{p}/Talent_Shot"), Value::from(87)).unwrap();
            t.set(&format!("{p}/Exp"), Value::from(1234)).unwrap();
            t.set(&format!("{p}/Level"), Value::from(30)).unwrap();
            let out = t.to_bytes().unwrap();
            let back = parse(&out).unwrap();
            assert_eq!(back.view, t.view, "reads back as edited (early: {early})");
            let p2 = pal_ptr(&back);
            // The added fields are real properties now, of the save's own width.
            let shown = String::from_utf8_lossy(&out).into_owned();
            assert!(shown.contains("Rank") && shown.contains("Talent_Shot"));
            assert_eq!(shown.contains("Int64Property"), !early);
            assert_eq!(back.view.pointer(&format!("{p2}/Rank")), Some(&Value::from(4)));
            // And edit again from the saved file.
            let mut again = back;
            again.set(&format!("{p2}/Rank"), Value::from(5)).unwrap();
            let back2 = parse(&again.to_bytes().unwrap()).unwrap();
            assert_eq!(back2.view.pointer(&format!("{p2}/Rank")), Some(&Value::from(5)));
        }
    }

    #[test]
    fn palworld_passives_are_added_changed_and_removed() {
        let raw = pal_world(false);
        let mut t = parse(&raw).unwrap();
        let list = format!("{}/PassiveSkillList", pal_ptr(&t));
        assert_eq!(t.view.pointer(&list), Some(&serde_json::json!(["Legend", "", "", ""])));
        assert!(t.set(&format!("{list}/1"), Value::from("NotAPassive")).is_err());
        // A name put in the last slot moves up to the first empty one.
        t.set(&format!("{list}/3"), Value::from("Noukin")).unwrap();
        assert_eq!(t.view.pointer(&list), Some(&serde_json::json!(["Legend", "Noukin", "", ""])));
        t.set(&format!("{list}/2"), Value::from("CraftSpeed_up2")).unwrap();
        let back = parse(&t.to_bytes().unwrap()).unwrap();
        assert_eq!(back.view.pointer(&list), Some(&serde_json::json!(["Legend", "Noukin", "CraftSpeed_up2", ""])));
        // Taking out the first moves the others up; the list is one shorter.
        let mut t = back;
        t.set(&format!("{list}/0"), Value::from("")).unwrap();
        assert_eq!(t.view.pointer(&list), Some(&serde_json::json!(["Noukin", "CraftSpeed_up2", "", ""])));
        let back = parse(&t.to_bytes().unwrap()).unwrap();
        assert_eq!(back.view, t.view);
        // Emptied altogether: an empty list, still there to fill again.
        let mut t = back;
        t.set(&format!("{list}/0"), Value::from("")).unwrap();
        t.set(&format!("{list}/0"), Value::from("")).unwrap();
        let back = parse(&t.to_bytes().unwrap()).unwrap();
        assert_eq!(back.view.pointer(&list), Some(&serde_json::json!(["", "", "", ""])));
    }

    fn sample() -> Vec<u8> {
        let mut v = b"GVAS".to_vec();
        v.extend(2i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend([4, 0, 27, 0, 2, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE4+Release-4.27"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/MyGame.MySaveGame"));
        v.extend(prop("Gold", "IntProperty", &[], &1500i32.to_le_bytes(), false));
        v.extend(prop("PlayerName", "StrProperty", &[], &fs("Ash"), false));
        v.extend(prop("Hardcore", "BoolProperty", &[], &[1], true));
        v.extend(prop("Health", "FloatProperty", &[], &97.5f32.to_le_bytes(), false));
        // Struct with nested properties.
        let mut stats = prop("Level", "IntProperty", &[], &7i32.to_le_bytes(), false);
        stats.extend(prop("Title", "StrProperty", &[], &fs("Novice"), false));
        stats.extend(fs("None"));
        let mut tag = fs("PlayerStats");
        tag.extend([0u8; 16]);
        v.extend(prop("Stats", "StructProperty", &tag, &stats, false));
        // Array of ints.
        let mut arr = 3i32.to_le_bytes().to_vec();
        for x in [10, 20, 30] {
            arr.extend((x as i32).to_le_bytes());
        }
        v.extend(prop("Scores", "ArrayProperty", &fs("IntProperty"), &arr, false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        v
    }

    /// A save with `n` ints in one array (and a struct array, like a world's records).
    fn big(n: usize) -> Vec<u8> {
        let mut v = sample();
        v.truncate(v.len() - 13); // the closing "None" and the zero after it
        let mut arr = (n as i32).to_le_bytes().to_vec();
        for x in 0..n {
            arr.extend((x as i32).to_le_bytes());
        }
        v.extend(prop("Many", "ArrayProperty", &fs("IntProperty"), &arr, false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        v
    }

    /// A struct array of `SaveGameData` in another game (not Titan Quest II's data array) is read
    /// as ordinary property lists, as before the Titan Quest II blocks were added.
    #[test]
    fn other_save_game_data_arrays_stay_property_lists() {
        let mut v = sample();
        v.truncate(v.len() - 13);
        let mut elems = vec![];
        for x in [5i32, 9] {
            elems.extend(prop("Level", "IntProperty", &[], &x.to_le_bytes(), false));
            elems.extend(fs("None"));
        }
        let mut inner = 2i32.to_le_bytes().to_vec();
        inner.extend(fs("Slots"));
        inner.extend(fs("StructProperty"));
        inner.extend((elems.len() as i32).to_le_bytes());
        inner.extend(0i32.to_le_bytes());
        inner.extend(fs("SaveGameData"));
        inner.extend([0u8; 16]);
        inner.push(0);
        inner.extend(elems);
        v.extend(prop("Slots", "ArrayProperty", &fs("StructProperty"), &inner, false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        let t = parse(&v).unwrap();
        assert_eq!(t.view.pointer("/Slots/0/Level"), Some(&serde_json::json!(5)));
        assert_eq!(t.view.pointer("/Slots/1/Level"), Some(&serde_json::json!(9)));
        assert!(t.view.pointer("/Slots/0/key").is_none());
    }

    #[test]
    fn a_tree_over_the_memory_budget_is_refused_with_its_reason() {
        let raw = big(20_000);
        assert!(parse(&raw).is_ok());
        crate::progress::take_too_big();
        TEST_LIMIT.with(|c| c.set(Some(5_000)));
        let r = parse(&raw);
        TEST_LIMIT.with(|c| c.set(None));
        assert_eq!(r.err().as_deref(), Some(TOO_BIG));
        assert_eq!(crate::progress::take_too_big(), Some(raw.len()));
        // Under the limit it opens, and the result is unchanged by the check.
        TEST_LIMIT.with(|c| c.set(Some(50_000)));
        let ok = parse(&raw);
        TEST_LIMIT.with(|c| c.set(None));
        assert!(ok.is_ok());
    }

    #[test]
    fn too_big_goes_to_the_hex_view_with_a_note() {
        let raw = big(20_000);
        TEST_LIMIT.with(|c| c.set(Some(5_000)));
        let d = crate::formats::decode(&raw);
        TEST_LIMIT.with(|c| c.set(None));
        assert!(matches!(d.content, crate::formats::Content::Binary(_)));
        assert!(d.hint.unwrap().contains("too big"));
        assert_eq!(crate::formats::encode(&d.layers, &d.content).unwrap(), raw);
    }

    #[test]
    fn cancelling_stops_the_parse() {
        let raw = big(20_000);
        let job = crate::progress::Job::new();
        job.cancel();
        let _g = crate::progress::install(job);
        assert_eq!(parse(&raw).err().as_deref(), Some("cancelled"));
    }

    #[test]
    fn progress_is_reported_while_parsing() {
        let raw = big(20_000);
        let job = crate::progress::Job::new();
        let _g = crate::progress::install(job.clone());
        assert!(parse(&raw).is_ok());
        assert!(job.fraction().is_some_and(|f| f > 0.5));
    }

    /// Calibrates `BYTES_PER_LEAF`: `cargo test --release --lib gvas_memory_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn gvas_memory_cost() {
        fn rss() -> u64 {
            let s = std::fs::read_to_string("/proc/self/statm").unwrap();
            s.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() * 4096
        }
        let raw = big(2_000_000);
        let before = rss();
        let t = parse(&raw).unwrap();
        let after_tree = rss();
        let baseline = t.clone();
        let model = crate::values_view::build(&t.view, &Default::default(), Some(&t.editable));
        let after = rss();
        println!("leaves {} tree {} B/leaf; with copy and list {} B/leaf", 2_000_000, (after_tree - before) / 2_000_000, (after - before) / 2_000_000);
        drop((baseline, model));
    }

    #[test]
    fn edit_numbers_and_strings_with_size_fixups() {
        let raw = sample();
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        assert_eq!(doc.view.pointer("/Gold").unwrap(), 1500);
        assert_eq!(doc.view.pointer("/Stats/Title").unwrap(), "Novice");
        doc.set("/Gold", Value::from(999999)).unwrap();
        doc.set("/Hardcore", Value::Bool(false)).unwrap();
        doc.set("/Scores/1", Value::from(-5)).unwrap();
        doc.set("/PlayerName", Value::from("Misty Waterflower")).unwrap();
        doc.set("/Stats/Title", Value::from("Grand Champion Ünïcode")).unwrap();
        doc.set("/Stats/Level", Value::from(99)).unwrap();
        let again = parse(&doc.to_bytes().unwrap()).unwrap();
        for (p, v) in [
            ("/Gold", Value::from(999999)),
            ("/Hardcore", Value::Bool(false)),
            ("/Scores/1", Value::from(-5)),
            ("/PlayerName", Value::from("Misty Waterflower")),
            ("/Stats/Title", Value::from("Grand Champion Ünïcode")),
            ("/Stats/Level", Value::from(99)),
        ] {
            assert_eq!(again.view.pointer(p).unwrap(), &v, "{p}");
        }
        assert!(doc.set("/Gold", Value::from(1_i64 << 40)).is_err());
    }

    /// UE 4 maps with GUID keys, sets, and arrays of structs whose elements differ in size
    /// (Deep Rock Galactic's layout), with zero padding after the properties.
    #[test]
    fn legacy_maps_and_struct_arrays() {
        let mut v = b"GVAS".to_vec();
        v.extend(2i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend([4, 0, 27, 0, 2, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE4+Release-4.27"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/FSD.FSDSaveGame"));
        // Map<Guid, float>
        let mut map = 0i32.to_le_bytes().to_vec();
        map.extend(2i32.to_le_bytes());
        for (g, f) in [(1u8, 37.0f32), (2, 10.5)] {
            map.extend([g; 16]);
            map.extend(f.to_le_bytes());
        }
        let mut tag = fs("StructProperty");
        tag.extend(fs("FloatProperty"));
        v.extend(prop("Owned", "MapProperty", &tag, &map, false));
        // Set<Name>
        let mut set = 0i32.to_le_bytes().to_vec();
        set.extend(1i32.to_le_bytes());
        set.extend(fs("Seen"));
        v.extend(prop("Events", "SetProperty", &fs("NameProperty"), &set, false));
        // Array<Struct{XP: int, Tag: str}> with elements of different sizes.
        let mut elems = vec![];
        for (xp, t) in [(5i32, "a"), (6, "a longer tag")] {
            elems.extend(prop("XP", "IntProperty", &[], &xp.to_le_bytes(), false));
            elems.extend(prop("Tag", "StrProperty", &[], &fs(t), false));
            elems.extend(fs("None"));
        }
        let mut arr = 2i32.to_le_bytes().to_vec();
        arr.extend(fs("Chars"));
        arr.extend(fs("StructProperty"));
        arr.extend((elems.len() as i32).to_le_bytes());
        arr.extend(0i32.to_le_bytes());
        arr.extend(fs("CharSave"));
        arr.extend([0u8; 16]);
        arr.push(0);
        arr.extend(&elems);
        v.extend(prop("Chars", "ArrayProperty", &fs("StructProperty"), &arr, false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        v.extend([0u8; 40]);
        let raw = v;
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.view.pointer("/Owned/01010101010101010101010101010101").unwrap(), 37.0);
        assert_eq!(doc.view.pointer("/Events/0").unwrap(), "Seen");
        assert_eq!(doc.view.pointer("/Chars/1/Tag").unwrap(), "a longer tag");
        assert_eq!(doc.to_bytes().unwrap(), raw);
        doc.set("/Owned/02020202020202020202020202020202", Value::from(9999)).unwrap();
        doc.set("/Chars/0/XP", Value::from(318093)).unwrap();
        let again = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(again.view.pointer("/Owned/02020202020202020202020202020202").unwrap(), 9999.0);
        assert_eq!(again.view.pointer("/Chars/0/XP").unwrap(), 318093);
    }

    /// A UE 5.4 type name: name, parameter count, parameters.
    fn tn(name: &str, inner: &[Vec<u8>]) -> Vec<u8> {
        let mut v = fs(name);
        v.extend((inner.len() as i32).to_le_bytes());
        for i in inner {
            v.extend(i);
        }
        v
    }

    fn prop5(name: &str, ty: Vec<u8>, flags: u8, value: &[u8]) -> Vec<u8> {
        let mut v = fs(name);
        v.extend(ty);
        v.extend((value.len() as i32).to_le_bytes());
        v.push(flags);
        v.extend(value);
        v
    }

    use serde_json::json;

    fn sample5() -> Vec<u8> {
        let int = || tn("IntProperty", &[]);
        let name = || tn("NameProperty", &[]);
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend(1012i32.to_le_bytes());
        v.extend([5, 0, 4, 0, 4, 0, 1, 2, 3, 4]);
        v.extend(fs("++UE5+Release-5.4"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Game/Save/BP_Save.BP_Save_C"));
        v.push(0);
        v.extend(prop5("Gold", int(), 0, &1500i32.to_le_bytes()));
        v.extend(prop5("Hardcore", tn("BoolProperty", &[]), TAG_BOOL_TRUE, &[]));
        // Map<Name, Int>
        let mut inv = 0i32.to_le_bytes().to_vec();
        inv.extend(2i32.to_le_bytes());
        for (k, n) in [("Potion", 3i32), ("Elixir", 1)] {
            inv.extend(fs(k));
            inv.extend(n.to_le_bytes());
        }
        v.extend(prop5("Inventory", tn("MapProperty", &[name(), int()]), 0, &inv));
        // Map<Name, Struct{Level: Int, Title: Str, Spot: Vector}>
        let mut hero = prop5("Level", int(), 0, &7i32.to_le_bytes());
        hero.extend(prop5("Title", tn("StrProperty", &[]), 0, &fs("Novice")));
        let st = |s: &str, pkg: &str| tn("StructProperty", &[tn(s, &[tn(pkg, &[])])]);
        let spot: Vec<u8> = [1.0f64, 2.0, 3.0].iter().flat_map(|f| f.to_le_bytes()).collect();
        hero.extend(prop5("Spot", st("Vector", "/Script/CoreUObject"), TAG_NATIVE, &spot));
        hero.extend(fs("None"));
        let mut chars = 0i32.to_le_bytes().to_vec();
        chars.extend(1i32.to_le_bytes());
        chars.extend(fs("Hero"));
        chars.extend(hero);
        v.extend(prop5("Chars", tn("MapProperty", &[name(), st("S_Char", "/Game/S_Char")]), 0, &chars));
        let mut arr = 3i32.to_le_bytes().to_vec();
        for x in [10i32, 20, 30] {
            arr.extend(x.to_le_bytes());
        }
        v.extend(prop5("Scores", tn("ArrayProperty", &[int()]), 0, &arr));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        v
    }

    /// Several property lists one after another (how Ace Combat 8 packs its save).
    pub(crate) fn sections5() -> Vec<u8> {
        let mut v = sample5();
        let header = v.len() - v.windows(8).rev().position(|w| w == b"\x05\x00\x00\x00Gold").map(|i| i + 8).unwrap();
        v.truncate(header);
        v.extend(prop5("Gold", tn("IntProperty", &[]), 0, &1500i32.to_le_bytes()));
        v.extend(fs("None"));
        v.extend(prop5("Rank", tn("IntProperty", &[]), 0, &3i32.to_le_bytes()));
        v.extend(fs("None"));
        v
    }

    /// UE 5.6: a counted list of save objects (class, GUID, own properties) follows the
    /// properties, then one more empty list.
    #[test]
    fn save_objects_follow_the_properties() {
        let int = || tn("IntProperty", &[]);
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(522i32.to_le_bytes());
        v.extend(1012i32.to_le_bytes());
        v.extend([5, 0, 6, 0, 1, 0, 0, 0, 0, 0x80]);
        v.extend(fs("++Game+Release"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Script/Game.SaveGame"));
        v.push(0);
        v.extend(prop5("Slot", int(), 0, &2i32.to_le_bytes()));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        v.extend(2i32.to_le_bytes());
        for (class, gold) in [("/Game/Save/BP_Player.BP_Player_C", 580i32), ("/Game/Save/BP_Player.BP_Player_C", 9)] {
            v.extend(fs(class));
            v.extend([7u8; 16]);
            v.extend(0i32.to_le_bytes());
            v.push(0);
            v.extend(prop5("Gold", int(), 0, &gold.to_le_bytes()));
            v.extend(fs("None"));
            v.extend(0i32.to_le_bytes());
        }
        v.extend(0i32.to_le_bytes());
        v.push(0);
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        let mut doc = parse(&v).unwrap();
        assert_eq!(doc.view_and_editable().0.pointer("/SaveObjects/BP_Player_C/Gold"), Some(&json!(580)));
        assert_eq!(doc.view_and_editable().0.pointer("/SaveObjects/BP_Player_C (2)/Gold"), Some(&json!(9)));
        doc.set("/SaveObjects/BP_Player_C/Gold", json!(99999)).unwrap();
        let mut again = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(again.view_and_editable().0.pointer("/SaveObjects/BP_Player_C/Gold"), Some(&json!(99999)));
        assert_eq!(again.view_and_editable().0.pointer("/SaveObjects/BP_Player_C (2)/Gold"), Some(&json!(9)));
    }

    /// UE 4.25 with save version 3 (no UE 5 package version) and an 8-byte timestamp after
    /// the class name (Mortal Shell).
    #[test]
    fn ue4_save_version_3_with_a_timestamp() {
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(518i32.to_le_bytes());
        v.extend([4, 0, 25, 0, 0, 0, 0, 0, 0, 0]);
        v.extend(fs("++UE4+Release-4.25Plus"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fs("/Game/Blueprints/Save.Save_C"));
        v.extend([1, 2, 3, 4, 5, 6, 7, 8]);
        v.extend(prop("Tar", "IntProperty", &[], &680i32.to_le_bytes(), false));
        v.extend(fs("None"));
        v.extend(0i32.to_le_bytes());
        let mut doc = parse(&v).unwrap();
        assert_eq!(doc.view_and_editable().0.pointer("/Tar"), Some(&json!(680)));
        doc.set("/Tar", json!(5000)).unwrap();
        assert_eq!(doc.to_bytes().unwrap().len(), v.len());
    }

    #[test]
    fn several_property_lists() {
        let raw = sections5();
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.view.pointer("/Section 1/Gold").unwrap(), &json!(1500));
        assert_eq!(doc.view.pointer("/Section 2/Rank").unwrap(), &json!(3));
        doc.set("/Section 2/Rank", json!(9)).unwrap();
        let again = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(again.view.pointer("/Section 2/Rank").unwrap(), &json!(9));
    }

    #[test]
    fn ue54_full_type_tags_with_maps() {
        let raw = sample5();
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        for (p, v) in [
            ("/Gold", json!(1500)),
            ("/Hardcore", json!(true)),
            ("/Inventory/Potion", json!(3)),
            ("/Inventory/Elixir", json!(1)),
            ("/Chars/Hero/Level", json!(7)),
            ("/Chars/Hero/Title", json!("Novice")),
            ("/Chars/Hero/Spot/2", json!(3.0)),
            ("/Scores/2", json!(30)),
        ] {
            assert_eq!(doc.view.pointer(p).unwrap(), &v, "{p}");
        }
        doc.set("/Inventory/Potion", json!(99)).unwrap();
        doc.set("/Hardcore", json!(false)).unwrap();
        doc.set("/Chars/Hero/Title", json!("Grand Champion")).unwrap();
        doc.set("/Chars/Hero/Level", json!(80)).unwrap();
        let again = parse(&doc.to_bytes().unwrap()).unwrap();
        for (p, v) in [
            ("/Gold", json!(1500)),
            ("/Hardcore", json!(false)),
            ("/Inventory/Potion", json!(99)),
            ("/Inventory/Elixir", json!(1)),
            ("/Chars/Hero/Level", json!(80)),
            ("/Chars/Hero/Title", json!("Grand Champion")),
            ("/Scores/1", json!(20)),
        ] {
            assert_eq!(again.view.pointer(p).unwrap(), &v, "{p}");
        }
    }
}

#[cfg(test)]
mod research {
    /// Research: why a GVAS file doesn't parse (SAVE_EDITOR_GVAS = file).
    #[test]
    #[ignore]
    fn gvas_error() {
        let Ok(f) = std::env::var("SAVE_EDITOR_GVAS") else { return };
        match super::parse(&std::fs::read(f).unwrap()) {
            Ok(t) => println!("OK {}", t.kind_name),
            Err(e) => println!("ERR {e}"),
        }
    }
}


#[cfg(test)]
mod research_slot {
    #[test]
    #[ignore]
    fn slot_error() {
        let Ok(f) = std::env::var("SAVE_EDITOR_SLOT") else { return };
        match super::parse_slot(&std::fs::read(f).unwrap()) {
            Ok(t) => println!("OK {}", t.kind_name),
            Err(e) => println!("ERR {e}"),
        }
    }
}
