//! Lua table literals (`return { ["money"] = 50, ... }`), as saved by Balatro (`.jkr`
//! after its deflate layer), Don't Starve, many LÖVE games and other Lua-scripted games.
//! Values are edited in place; everything else (key order, spacing) is kept.

use crate::tree::{child, insert_unique, num, Backend, Patches, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Str,
    Num,
    Bool,
}

#[derive(Clone, Debug)]
struct Span {
    start: usize,
    end: usize,
    kind: Kind,
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
    spans: Vec<Span>,
    editable: HashMap<String, usize>,
    depth: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            // -- comments
            if self.s[self.i..].starts_with(b"--") {
                while self.i < self.s.len() && self.s[self.i] != b'\n' {
                    self.i += 1;
                }
                continue;
            }
            break;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let q = self.s[self.i];
        self.i += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            match c {
                _ if c == q => return String::from_utf8(out).map_err(|_| "bad text".into()),
                b'\\' => {
                    let e = *self.s.get(self.i).ok_or("bad escape")?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'\\' | b'"' | b'\'' | b'\n' => out.push(e),
                        b'0'..=b'9' => {
                            let mut n = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.s.get(self.i) {
                                    Some(d @ b'0'..=b'9') => {
                                        n = n * 10 + (d - b'0') as u32;
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(u8::try_from(n).map_err(|_| "bad escape")?);
                        }
                        _ => return Err("unsupported escape".into()),
                    }
                }
                b'\n' => return Err("line break in string".into()),
                _ => out.push(c),
            }
        }
        Err("unterminated string".into())
    }

    fn number(&mut self) -> Result<Value, String> {
        let start = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || b"+-.".contains(&self.s[self.i])) {
            // Stop at a sign that isn't part of an exponent.
            if (self.s[self.i] == b'-' || self.s[self.i] == b'+') && self.i > start && !matches!(self.s[self.i - 1], b'e' | b'E') {
                break;
            }
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.s[start..self.i]).unwrap();
        if let Ok(i) = t.parse::<i64>() {
            return Ok(Value::from(i));
        }
        match t.parse::<f64>() {
            Ok(f) if f.is_finite() && !t.contains(['x', 'X']) => Ok(num(f)),
            _ => Err(format!("unsupported number {t}")),
        }
    }

    fn ident(&mut self) -> Option<String> {
        let start = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'_') {
            self.i += 1;
        }
        (self.i > start && !self.s[start].is_ascii_digit()).then(|| String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }

    fn value(&mut self, ptr: &str) -> Result<Value, String> {
        self.ws();
        let start = self.i;
        let c = *self.s.get(self.i).ok_or("unexpected end")?;
        let (v, kind) = match c {
            b'{' => return self.table(ptr),
            b'"' | b'\'' => (Value::String(self.string()?), Some(Kind::Str)),
            b'-' | b'.' | b'0'..=b'9' => (self.number()?, Some(Kind::Num)),
            _ => match self.ident().as_deref() {
                Some("true") => (Value::Bool(true), Some(Kind::Bool)),
                Some("false") => (Value::Bool(false), Some(Kind::Bool)),
                Some("nil") => (Value::Null, None),
                _ => return Err("unsupported value".into()),
            },
        };
        if let Some(kind) = kind {
            self.editable.insert(ptr.to_string(), self.spans.len());
            self.spans.push(Span { start, end: self.i, kind });
        }
        Ok(v)
    }

    fn table(&mut self, ptr: &str) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > 200 {
            return Err("tables nested too deeply".into());
        }
        self.i += 1; // {
        let mut map = Map::new();
        let mut pos = 1;
        loop {
            self.ws();
            if self.eat(b'}') {
                break;
            }
            let save = self.i;
            let key = if self.eat(b'[') {
                self.ws();
                let k = match self.s.get(self.i) {
                    Some(b'"' | b'\'') => self.string()?,
                    _ => match self.number()? {
                        Value::Number(n) => n.to_string(),
                        _ => unreachable!(),
                    },
                };
                if !self.eat(b']') || !self.eat(b'=') {
                    return Err("expected ] =".into());
                }
                Some(k)
            } else {
                match self.ident() {
                    Some(id) if self.eat(b'=') => Some(id),
                    _ => {
                        self.i = save;
                        None
                    }
                }
            };
            let key = key.unwrap_or_else(|| {
                pos += 1;
                (pos - 1).to_string()
            });
            let k = crate::tree::unique_key(&map, &key);
            let v = self.value(&child(ptr, &k))?;
            insert_unique(&mut map, &key, v);
            self.ws();
            if !self.eat(b',') && !self.eat(b';') {
                self.ws();
                if !self.eat(b'}') {
                    return Err("expected , or }".into());
                }
                break;
            }
        }
        self.depth -= 1;
        Ok(Value::Object(map))
    }
}

fn lua_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Clone, Debug)]
struct LuaBackend {
    raw: String,
    spans: Vec<Span>,
}

impl Backend for LuaBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        for (leaf, v) in changes {
            let s = &self.spans[*leaf];
            let text = match (s.kind, v) {
                (Kind::Str, Value::String(t)) => lua_string(t),
                (Kind::Num, Value::Number(n)) => n.to_string(),
                (Kind::Bool, Value::Bool(b)) => b.to_string(),
                _ => return Err("this value has to keep its type".into()),
            };
            p.add(s.start, s.end, text.into_bytes());
        }
        p.apply(self.raw.as_bytes())
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        match (self.spans[leaf].kind, v) {
            (Kind::Str, Value::String(_)) | (Kind::Num, Value::Number(_)) | (Kind::Bool, Value::Bool(_)) => Ok(()),
            _ => Err("this value has to keep its type".into()),
        }
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// Where the table starts and the name a trailing `return <name>` must repeat, for the two
/// forms: `return { ... }` and `local <name> = { ... }` followed by `return <name>` (Kingdom Rush).
fn head(text: &str) -> Option<(usize, Option<&str>)> {
    let t = text.trim_start();
    let lead = text.len() - t.len();
    if let Some(r) = t.strip_prefix("return") {
        return r.trim_start().starts_with('{').then_some((lead + 6, None));
    }
    // A global assignment holding the whole file (`Profile = { ... }`, Into the Breach).
    if let Some(end) = t.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        let word = &t[..end];
        if !word.is_empty() && word != "local" && !word.starts_with(|c: char| c.is_ascii_digit()) {
            if let Some(after) = t[end..].trim_start().strip_prefix('=') {
                if after.trim_start().starts_with('{') {
                    return Some((text.len() - after.len(), None));
                }
            }
            return None;
        }
    }
    let r = t.strip_prefix("local")?;
    if !r.starts_with(char::is_whitespace) {
        return None;
    }
    let r = r.trim_start();
    let end = r.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
    let name = &r[..end];
    let after = r[end..].trim_start().strip_prefix('=')?;
    let skip = text.len() - after.len();
    after.trim_start().starts_with('{').then_some((skip, Some(name)))
}

pub fn looks(text: &str) -> bool {
    head(text).is_some()
}

pub fn parse(text: &str) -> Result<TreeDoc, String> {
    let Some((start, name)) = head(text) else {
        return Err("not a Lua table".into());
    };
    let s = text.as_bytes();
    let mut p = P { s, i: start, spans: vec![], editable: HashMap::new(), depth: 0 };
    p.ws();
    let root = p.table("")?;
    p.ws();
    if let Some(name) = name {
        // `return <name>` closes the `local` form.
        let rest = &text[p.i..];
        let tail = rest.strip_prefix("return").map(str::trim).ok_or("unexpected text after the table")?;
        if tail != name {
            return Err("unexpected text after the table".into());
        }
        p.i = s.len();
    }
    if p.i != s.len() {
        return Err("unexpected text after the table".into());
    }
    let backend = LuaBackend { raw: text.to_string(), spans: p.spans };
    Ok(TreeDoc::new(root, p.editable, "Lua table", Box::new(backend)))
}

/// A Don't Starve Together session file (the world of a shard): `local savedata = {}`, then
/// `tablefunctions["x_fn"] = function() return { ... } end` definitions and assignments
/// `savedata["a"]["b"] = tablefunctions["x_fn"]()` (or `= {}`), ending in `return savedata`.
pub fn looks_dst_session(text: &str) -> bool {
    // The game ends the file with a NUL byte.
    text.trim_start().starts_with("local savedata = {}") && text.trim_end_matches(|c: char| c.is_whitespace() || c == '\0').ends_with("return savedata")
}

impl P<'_> {
    fn keyword(&mut self, w: &str) -> bool {
        self.ws();
        let b = w.as_bytes();
        let after = self.s.get(self.i + b.len()).copied();
        if self.s[self.i..].starts_with(b) && !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            self.i += b.len();
            true
        } else {
            false
        }
    }

    /// `["key"]["key"]…` after a name.
    fn index_chain(&mut self) -> Result<Vec<String>, String> {
        let mut keys = vec![];
        loop {
            self.ws();
            if self.s.get(self.i) != Some(&b'[') {
                return Ok(keys);
            }
            self.i += 1;
            self.ws();
            if !matches!(self.s.get(self.i), Some(b'"' | b'\'')) {
                return Err("expected a quoted key".into());
            }
            keys.push(self.string()?);
            if !self.eat(b']') {
                return Err("expected ]".into());
            }
        }
    }
}

pub fn parse_dst_session(text: &str) -> Result<TreeDoc, String> {
    if !looks_dst_session(text) {
        return Err("not a Don't Starve Together session".into());
    }
    let s = text.as_bytes();
    let mut p = P { s, i: 0, spans: vec![], editable: HashMap::new(), depth: 0 };
    let mut root = Map::new();
    let mut pending: HashMap<String, (Value, HashMap<String, usize>)> = HashMap::new();
    loop {
        p.ws();
        if p.i >= s.len() {
            return Err("the file ends before `return savedata`".into());
        }
        if p.keyword("local") {
            p.ws();
            let name = p.ident().ok_or("expected a name")?;
            if !p.eat(b'=') || !p.eat(b'{') || !p.eat(b'}') {
                return Err(format!("unexpected value for {name}"));
            }
            continue;
        }
        if p.keyword("return") {
            p.ws();
            if p.ident().as_deref() != Some("savedata") {
                return Err("unexpected return".into());
            }
            while p.i < s.len() && (s[p.i].is_ascii_whitespace() || s[p.i] == 0) {
                p.i += 1;
            }
            if p.i != s.len() {
                return Err("unexpected text after `return savedata`".into());
            }
            break;
        }
        let name = p.ident().ok_or("expected a statement")?;
        let keys = p.index_chain()?;
        if !p.eat(b'=') {
            return Err("expected =".into());
        }
        match name.as_str() {
            "tablefunctions" => {
                let [key] = &keys[..] else { return Err("unexpected function name".into()) };
                if !p.keyword("function") || !p.eat(b'(') || !p.eat(b')') || !p.keyword("return") {
                    return Err("expected function() return".into());
                }
                p.ws();
                if s.get(p.i) != Some(&b'{') {
                    return Err("expected a table".into());
                }
                let outer = std::mem::take(&mut p.editable);
                let v = p.table("")?;
                let leaves = std::mem::replace(&mut p.editable, outer);
                if !p.keyword("end") {
                    return Err("expected end".into());
                }
                pending.insert(key.clone(), (v, leaves));
            }
            "savedata" => {
                if keys.is_empty() {
                    return Err("savedata replaced".into());
                }
                let ptr = keys.iter().fold(String::new(), |acc, k| child(&acc, k));
                p.ws();
                let v = if p.s.get(p.i) == Some(&b'{') {
                    p.table(&ptr)?
                } else {
                    if p.ident().as_deref() != Some("tablefunctions") {
                        return Err("expected a table function".into());
                    }
                    let fk = p.index_chain()?;
                    let [fk] = &fk[..] else { return Err("unexpected function name".into()) };
                    if !p.eat(b'(') || !p.eat(b')') {
                        return Err("expected ()".into());
                    }
                    let (v, leaves) = pending.remove(fk).ok_or("a table function is used before it is defined")?;
                    for (k, id) in leaves {
                        p.editable.insert(format!("{ptr}{k}"), id);
                    }
                    v
                };
                let mut at = &mut root;
                for k in &keys[..keys.len() - 1] {
                    let e = at.entry(k.clone()).or_insert_with(|| Value::Object(Map::new()));
                    at = e.as_object_mut().ok_or("a value is used as a table")?;
                }
                at.insert(keys[keys.len() - 1].clone(), v);
            }
            _ => return Err(format!("unexpected statement {name}")),
        }
    }
    let backend = LuaBackend { raw: text.to_string(), spans: p.spans };
    Ok(TreeDoc::new(Value::Object(root), p.editable, "Don't Starve Together session", Box::new(backend)))
}

/// The kind name of a Don't Starve Together player file.
pub const DST_PLAYER: &str = "Don't Starve Together player";

/// A Don't Starve Together player file (`session\<id>\<player id>\0000000NNN`): a 3-byte head
/// (a 3, then the length of the Lua text in 15 bits: bits 1-7 in the second byte, bit 0 in the
/// top bit of the third and bits 8-14 below it), the text `return { ... }`, then the game's own
/// binary tail (the shard it was saved in and a packed block), kept as it is.
fn dst_player_text(d: &[u8]) -> Option<(&str, &[u8])> {
    let [3, b1, b2] = *d.get(..3)? else { return None };
    if b1 & 0x80 != 0 {
        return None;
    }
    let len = (usize::from(b2 & 0x7f) << 8) | (usize::from(b1) << 1) | usize::from(b2 >> 7);
    let text = std::str::from_utf8(d.get(3..3 + len)?).ok()?;
    let tail = &d[3 + len..];
    (text.starts_with("return {") && tail.first() == Some(&1)).then_some((text, tail))
}

pub fn looks_dst_player(d: &[u8]) -> bool {
    dst_player_text(d).is_some()
}

#[derive(Clone, Debug)]
struct DstPlayerBackend {
    lua: LuaBackend,
    tail: Vec<u8>,
    /// Leaves of the stack counts.
    counts: Vec<usize>,
}

impl Backend for DstPlayerBackend {
    fn write(&self, view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let text = self.lua.write(view, changes)?;
        let n = text.len();
        if n >= 0x8000 {
            return Err("the player's text would be too long for the file's length field".into());
        }
        let mut out = vec![3, ((n >> 1) & 0x7f) as u8, (((n & 1) << 7) | (n >> 8)) as u8];
        out.extend(text);
        out.extend_from_slice(&self.tail);
        Ok(out)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        self.lua.check(leaf, v)?;
        // Counts are whole numbers of at least one.
        if v.is_number() && self.counts.contains(&leaf) && !v.as_i64().is_some_and(|n| (1..=65535).contains(&n)) {
            return Err("a stack holds a whole number from 1".into());
        }
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// Reads a player file. Besides the Lua table as it is, `/Inventory` lists every stack the
/// player carries (pockets, then containers worn such as a backpack): the item's prefab name
/// and its count, which is the same value as the stack in the table.
pub fn parse_dst_player(d: &[u8]) -> Result<TreeDoc, String> {
    let (text, tail) = dst_player_text(d).ok_or("not a Don't Starve Together player file")?;
    let mut doc_parts = {
        let s = text.as_bytes();
        let mut p = P { s, i: 6, spans: vec![], editable: HashMap::new(), depth: 0 };
        p.ws();
        let root = p.table("")?;
        p.ws();
        if p.i != s.len() {
            return Err("unexpected text after the table".into());
        }
        (root, p.editable, p.spans)
    };
    let (root, editable, spans) = (&mut doc_parts.0, &mut doc_parts.1, doc_parts.2);
    let mut stacks = vec![];
    let mut counts = vec![];
    let mut from = |base: &str, root: &Value| {
        if let Some(Value::Object(items)) = root.pointer(base) {
            for (k, it) in items {
                let ptr = format!("{base}/{}/data/stackable/stack", crate::json_view::pointer_escape(k));
                let (Some(Value::String(name)), Some(&leaf)) = (it.get("prefab"), editable.get(&ptr)) else { continue };
                stacks.push((name.clone(), ptr, leaf));
            }
        }
    };
    from("/data/inventory/items", root);
    if let Some(Value::Object(equip)) = root.pointer("/data/inventory/equip") {
        for slot in equip.keys() {
            from(&format!("/data/inventory/equip/{}/data/container/items", crate::json_view::pointer_escape(slot)), root);
        }
    }
    let mut list = vec![];
    for (i, (name, ptr, leaf)) in stacks.into_iter().enumerate() {
        let count = root.pointer(&ptr).cloned().unwrap_or(Value::Null);
        list.push(serde_json::json!({ "Item": name, "Count": count }));
        editable.insert(format!("/Inventory/{i}/Count"), leaf);
        counts.push(leaf);
    }
    if let Value::Object(m) = root {
        m.insert("Inventory".into(), Value::Array(list));
    }
    let backend = DstPlayerBackend { lua: LuaBackend { raw: text.to_string(), spans }, tail: tail.to_vec(), counts };
    Ok(TreeDoc::new(doc_parts.0, doc_parts.1, DST_PLAYER, Box::new(backend)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dst_session() {
        let t = "local savedata = {}\nlocal tablefunctions = {}\ntablefunctions[\"meta_fn\"] = function()\nreturn {level_id=\"SURVIVAL_TOGETHER\",seed=5}\nend\nsavedata[\"meta\"] = tablefunctions[\"meta_fn\"]()\nsavedata[\"ents\"] = {}\ntablefunctions[\"ents_tree_fn\"] = function()\nreturn {{x=1.5,z=-2},{x=3,z=4}}\nend\nsavedata[\"ents\"][\"tree\"] = tablefunctions[\"ents_tree_fn\"]()\ntablefunctions[\"world_network_fn\"] = function()\nreturn {persistdata={clock={cycles=23,phase=\"night\"}}}\nend\nsavedata[\"world_network\"] = tablefunctions[\"world_network_fn\"]()\nreturn savedata\n\0";
        let mut doc = parse_dst_session(t).unwrap();
        assert_eq!(doc.view.pointer("/world_network/persistdata/clock/cycles"), Some(&Value::from(23)));
        assert_eq!(doc.view.pointer("/ents/tree/2/x"), Some(&Value::from(3)));
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        doc.set("/world_network/persistdata/clock/cycles", Value::from(100)).unwrap();
        doc.set("/ents/tree/1/z", Value::from(7)).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains("clock={cycles=100,phase=\"night\"}") && out.contains("{{x=1.5,z=7},{x=3,z=4}}"));
        assert!(parse_dst_session(&t.replace("return savedata\n\0", "")).is_err());
    }

    fn dst_player(text: &str) -> Vec<u8> {
        let n = text.len();
        let mut d = vec![3, ((n >> 1) & 0x7f) as u8, (((n & 1) << 7) | (n >> 8)) as u8];
        d.extend_from_slice(text.as_bytes());
        d.extend_from_slice(b"\x01\x00\x10F7A487E014281AF5\x00\x00\x01\xb1\x78\x9c\x00");
        d
    }

    #[test]
    fn dst_player_file() {
        let text = r#"return {x=1.5,z=2,data={inventory={items={{data={stackable={stack=7}},prefab="charcoal"},{data={finiteuses={uses=21}},prefab="pickaxe"},[5]={data={stackable={stack=4}},prefab="log"}},equip={body={data={container={items={{data={stackable={stack=9}},prefab="twigs"}}}},prefab="backpack"}}},health={health=50},hunger={hunger=99.5}},age=0,prefab="wilson"}"#;
        let d = dst_player(text);
        // The real header of a 981-byte text.
        assert_eq!(dst_player(&"x".repeat(981))[..3], [3, 0x6a, 0x83]);
        assert!(looks_dst_player(&d));
        let mut doc = parse_dst_player(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert_eq!(doc.view.pointer("/Inventory/0/Item").unwrap(), "charcoal");
        assert_eq!(doc.view.pointer("/Inventory/1/Item").unwrap(), "log");
        assert_eq!(doc.view.pointer("/Inventory/2/Item").unwrap(), "twigs");
        assert_eq!(doc.view.pointer("/Inventory").unwrap().as_array().unwrap().len(), 3, "tools have no stack");
        doc.set("/Inventory/1/Count", Value::from(20)).unwrap();
        assert_eq!(doc.view.pointer("/data/inventory/items/5/data/stackable/stack").unwrap(), 20);
        assert!(doc.set("/Inventory/0/Count", Value::from(0)).is_err());
        assert!(doc.set("/Inventory/0/Count", Value::from(2.5)).is_err());
        doc.set("/data/health/health", Value::from(150)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out[3 + text.len() + 2..], d[3 + text.len()..], "the tail is kept");
        let back = parse_dst_player(&out).unwrap();
        assert_eq!(back.view.pointer("/Inventory/1/Count").unwrap(), 20);
        assert_eq!(back.view.pointer("/data/health/health").unwrap(), 150);
        // Not a player file: other heads, a text that isn't a table, a cut file.
        assert!(!looks_dst_player(&d[..d.len() / 2]));
        let mut x = d.clone();
        x[0] = 4;
        assert!(!looks_dst_player(&x));
        for n in 0..d.len() {
            let _ = parse_dst_player(&d[..n]);
        }
    }

    #[test]
    fn a_global_assignment_holds_the_whole_file() {
        let t = "Profile = {[\"version\"] = 1, [\"squads\"] = {true, false, },\n}\n";
        let mut doc = parse(t).unwrap();
        assert_eq!(doc.view.pointer("/version"), Some(&Value::from(1)));
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        doc.set("/squads/2", Value::Bool(true)).unwrap();
        assert!(String::from_utf8(doc.to_bytes().unwrap()).unwrap().contains("{true, true, }"));
        assert!(!looks("hello = 5"));
    }

    #[test]
    fn balatro_style() {
        let src = r#"return {["GAME"]={["dollars"]=4,["chips"]=0.5,["won"]=false,["name"]="Red \"Deck\"",[1]="a",},["x"]={1,2,3},y = -2e-05, -- note
}"#;
        let mut doc = parse(src).unwrap();
        assert_eq!(doc.view.pointer("/GAME/dollars").unwrap(), 4);
        assert_eq!(doc.view.pointer("/GAME/name").unwrap(), "Red \"Deck\"");
        assert_eq!(doc.view.pointer("/x/3").unwrap(), 3);
        assert_eq!(doc.to_bytes().unwrap(), src.as_bytes());
        doc.set("/GAME/dollars", Value::from(9999)).unwrap();
        doc.set("/GAME/won", Value::Bool(true)).unwrap();
        doc.set("/GAME/name", Value::from("Blue\nDeck")).unwrap();
        assert!(doc.set("/GAME/chips", Value::from("text")).is_err());
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains(r#"["dollars"]=9999"#) && out.contains(r#""Blue\nDeck""#));
        assert_eq!(parse(&out).unwrap().view, doc.view);
    }

    #[test]
    fn local_form() {
        let src = "local obj1 = {\n\t[\"gems\"] = 5;\n\t[\"h\"] = {\n\t\t[\"xp\"] = 0;\n\t};\n}\nreturn obj1\n";
        let mut doc = parse(src).unwrap();
        assert_eq!(doc.view.pointer("/gems").unwrap(), 5);
        assert_eq!(doc.to_bytes().unwrap(), src.as_bytes());
        doc.set("/gems", Value::from(99)).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains("= 99;") && out.ends_with("return obj1\n"));
        assert!(parse("local x = {}\nreturn y").is_err());
    }
}
