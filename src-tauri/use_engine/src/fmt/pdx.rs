//! Paradox (Clausewitz / Jomini) text saves: Stellaris (`gamestate` inside the .sav zip),
//! Hearts of Iron IV, Europa Universalis IV, Crusader Kings II/III and Victoria text saves.
//!
//! The text is `key=value` pairs and `{ … }` blocks, which can also hold plain lists; keys
//! repeat freely. Values are edited by replacing their text in place, so everything else
//! in the file stays byte for byte. These files are huge (tens of MB), so each top-level
//! section shows at most `SECTION_BUDGET` values; the player's own country is always shown
//! in full. Binary (ironman) saves are read by `pdxbin`.

use crate::tree::{esc, unique_key, Backend, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub mod bodies;

const SECTION_BUDGET: usize = 6_000;
const FOCUS_BUDGET: usize = 400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Open,
    Close,
    Op,
    Quoted,
    Word,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Tok,
    start: usize,
    end: usize,
}

fn tokenize(d: &[u8]) -> Vec<Token> {
    let mut out = Vec::with_capacity(d.len() / 6);
    let mut i = 0;
    while i < d.len() {
        let c = d[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' | b';' => i += 1,
            b'#' => {
                while i < d.len() && d[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                out.push(Token { kind: Tok::Open, start: i, end: i + 1 });
                i += 1;
            }
            b'}' => {
                out.push(Token { kind: Tok::Close, start: i, end: i + 1 });
                i += 1;
            }
            b'=' | b'<' | b'>' | b'!' | b'?' => {
                let s = i;
                i += 1;
                if i < d.len() && d[i] == b'=' {
                    i += 1;
                }
                out.push(Token { kind: Tok::Op, start: s, end: i });
            }
            b'"' => {
                let s = i;
                i += 1;
                while i < d.len() && d[i] != b'"' {
                    if d[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(d.len());
                out.push(Token { kind: Tok::Quoted, start: s, end: i });
            }
            _ => {
                let s = i;
                while i < d.len() && !matches!(d[i], b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'=' | b'"' | b'<' | b'>' | b'#' | b';') {
                    i += 1;
                }
                out.push(Token { kind: Tok::Word, start: s, end: i });
            }
        }
    }
    out
}

/// One editable scalar: where its text is and how to write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Int,
    Float { decimals: usize },
    Bool,
    Quoted,
    Word,
    /// A Stellaris system's hyperlanes, as the ids of the systems they lead to (index into
    /// `PdxBackend::lanes`). Written by rewriting the system's `hyperlane` block.
    Lanes(usize),
    /// A Stellaris system's bodies (index into `PdxBackend::bodies`), as `bodies::Item`s.
    Bodies(usize),
    /// A new name typed for a Stellaris system, body or empire, written over its `name` block.
    Name,
    /// Deposits to add to a Stellaris body (its id), as kinds separated by spaces.
    Deposits(u32),
    /// New Stellaris star systems, as `bodies::NewSystem`s.
    Systems,
}

#[derive(Clone, Copy, Debug)]
struct Leaf {
    start: usize,
    end: usize,
    kind: Kind,
}

struct Builder<'a> {
    d: &'a [u8],
    toks: Vec<Token>,
    pos: usize,
    utf8: bool,
    leaves: Vec<Leaf>,
    editable: HashMap<String, usize>,
    /// Paths always shown in full (the player's country).
    focus: Vec<String>,
    budget: usize,
    /// Pointer of each leaf (same order as `leaves`).
    leaf_ptrs: Vec<String>,
    /// Fields always shown, as path patterns (`*` stands for any one key): the parts of big
    /// sections a game screen reads, such as every Stellaris planet's class and size.
    fields: &'static [&'static str],
    /// Stellaris systems' `hyperlane` blocks and `star_class` values, by system id: token
    /// index of the block's `hyperlane` key and of its closing `}`, or of `star_class`'s value.
    lane_blocks: HashMap<String, (usize, usize)>,
    star_classes: HashMap<String, usize>,
    /// Statements Stellaris body edits rewrite, by path: token index of the key and of the
    /// value's last token (see `bodies::marked`).
    marks: HashMap<String, (usize, usize)>,
    /// Keys of each Stellaris body (by id) beyond those every plain body holds.
    odd: HashMap<String, Vec<String>>,
}

/// Where a path stands against the `fields` patterns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    No,
    /// On the way to a field: its block is read, the rest of it only within the budget.
    Above,
    /// A field or inside one: shown in full.
    Inside,
}

fn decode(b: &[u8], utf8: bool) -> String {
    if utf8 {
        String::from_utf8_lossy(b).into_owned()
    } else {
        b.iter().map(|&c| super::bethesda_cp1252(c)).collect()
    }
}

impl Builder<'_> {
    fn text(&self, t: Token) -> String {
        decode(&self.d[t.start..t.end], self.utf8)
    }

    fn scalar(&mut self, t: Token, ptr: &str) -> Value {
        let raw = self.text(t);
        let (v, kind) = match t.kind {
            Tok::Quoted => {
                let inner = raw.get(1..raw.len().saturating_sub(1)).unwrap_or("").replace("\\\"", "\"");
                (Value::from(inner), Kind::Quoted)
            }
            _ if raw == "yes" || raw == "no" => (Value::Bool(raw == "yes"), Kind::Bool),
            _ => {
                let numeric = !raw.is_empty() && raw.bytes().enumerate().all(|(i, c)| c.is_ascii_digit() || (c == b'-' && i == 0) || c == b'.') && raw.bytes().filter(|&c| c == b'.').count() <= 1 && raw != "-" && raw != ".";
                if numeric && !raw.contains('.') {
                    match raw.parse::<i64>() {
                        Ok(n) => (Value::from(n), Kind::Int),
                        Err(_) => (Value::from(raw.clone()), Kind::Word),
                    }
                } else if numeric {
                    let decimals = raw.len() - raw.find('.').unwrap() - 1;
                    match raw.parse::<f64>().ok().and_then(serde_json::Number::from_f64) {
                        Some(n) => (Value::Number(n), Kind::Float { decimals }),
                        None => (Value::from(raw.clone()), Kind::Word),
                    }
                } else {
                    (Value::from(raw.clone()), Kind::Word)
                }
            }
        };
        self.editable.insert(ptr.to_string(), self.leaves.len());
        self.leaf_ptrs.push(ptr.to_string());
        self.leaves.push(Leaf { start: t.start, end: t.end, kind });
        v
    }

    fn peek(&self, k: usize) -> Option<Token> {
        self.toks.get(self.pos + k).copied()
    }

    /// Skips a block whose `{` was just taken; returns how many values it held.
    fn skip_block(&mut self) -> usize {
        let mut depth = 1;
        let mut n = 0;
        while let Some(t) = self.peek(0) {
            self.pos += 1;
            match t.kind {
                Tok::Open => depth += 1,
                Tok::Close => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Tok::Word | Tok::Quoted => n += 1,
                Tok::Op => {}
            }
        }
        n
    }

    /// A value after `key=` (or a list item): a scalar, or a block (possibly tagged, as in
    /// `rgb { 1 2 3 }`).
    fn value(&mut self, ptr: &str) -> Value {
        let Some(t) = self.peek(0) else { return Value::Null };
        match t.kind {
            Tok::Open => {
                self.pos += 1;
                self.block(ptr, false)
            }
            Tok::Word if self.peek(1).is_some_and(|n| n.kind == Tok::Open) && !self.peek(2).is_some_and(|n| n.kind == Tok::Op) => {
                // A tagged block: rgb { … }, hsv { … }, LIST { … }.
                self.pos += 2;
                self.block(ptr, false)
            }
            Tok::Close | Tok::Op => {
                self.pos += 1;
                Value::Null
            }
            _ => {
                self.pos += 1;
                self.scalar(t, ptr)
            }
        }
    }

    fn field(&self, ptr: &str) -> Field {
        if self.fields.is_empty() || ptr.len() < 2 {
            return Field::No;
        }
        let mut best = Field::No;
        for pat in self.fields {
            // Cheap test first: the pattern's first key is literal.
            let root = pat[1..].split('/').next().unwrap_or("");
            if !ptr[1..].starts_with(root) {
                continue;
            }
            let mut have = ptr[1..].split('/');
            let mut want = pat[1..].split('/');
            loop {
                match (have.next(), want.next()) {
                    (_, None) => return Field::Inside,
                    (None, Some(_)) => {
                        best = Field::Above;
                        break;
                    }
                    (Some(h), Some(w)) => {
                        // A repeated key reads "planet (2)", "planet (3)", …
                        let base = h.split(" (").next().unwrap_or(h);
                        if w != "*" && w != base {
                            break;
                        }
                    }
                }
            }
        }
        best
    }

    fn focused(&self, ptr: &str) -> bool {
        self.focus.iter().any(|f| ptr == f || ptr.starts_with(&format!("{f}/")) || f.starts_with(&format!("{ptr}/")))
    }

    /// The items of a block (its `{` already taken), up to the closing `}` (or the end of
    /// the file for the top level).
    fn block(&mut self, ptr: &str, top: bool) -> Value {
        let mut kv = Map::new();
        let mut list: Vec<Value> = vec![];
        let mut mixed = false;
        let mut hidden = 0usize;
        // First leaf of each plain list item (to re-point them if the block turns out mixed).
        let mut item_leaves: Vec<usize> = vec![];
        loop {
            let Some(t) = self.peek(0) else { break };
            if t.kind == Tok::Close {
                self.pos += 1;
                if top {
                    continue;
                }
                break;
            }
            let keyed = matches!(t.kind, Tok::Word | Tok::Quoted) && self.peek(1).is_some_and(|n| n.kind == Tok::Op);
            if top {
                self.budget = SECTION_BUDGET;
            }
            if keyed {
                let raw = self.text(t);
                let name = raw.trim_matches('"').to_string();
                let key = unique_key(&kv, &name);
                let p = format!("{ptr}/{}", esc(&key));
                self.pos += 2;
                if !self.fields.is_empty() && ptr.len() > 16 && ptr.starts_with("/planets/planet/") && !ptr[16..].contains('/') && !bodies::PLAIN_KEYS.contains(&name.as_str()) {
                    self.odd.entry(ptr[16..].to_string()).or_default().push(name.clone());
                }
                let field = self.field(&p);
                let focus = self.focused(&p) || field == Field::Inside;
                if !focus && field == Field::No && self.budget == 0 {
                    hidden += 1;
                    if self.peek(0).is_some_and(|n| n.kind == Tok::Open) {
                        self.pos += 1;
                        hidden += self.skip_block();
                    } else {
                        self.pos += 1;
                    }
                    continue;
                }
                let saved = self.budget;
                if focus {
                    self.budget = FOCUS_BUDGET;
                }
                self.budget = self.budget.saturating_sub(1);
                let at = self.pos - 2;
                let v = self.value(&p);
                if focus {
                    self.budget = saved;
                }
                if !self.fields.is_empty() && ptr.starts_with("/galactic_object/") && !ptr[17..].contains('/') {
                    let sys = ptr[17..].to_string();
                    if key == "hyperlane" && v.is_array() {
                        self.lane_blocks.insert(sys, (at, self.pos - 1));
                    } else if key == "star_class" {
                        self.star_classes.insert(sys, self.pos - 1);
                    }
                }
                if !self.fields.is_empty() && bodies::marked(&p) {
                    self.marks.insert(p.clone(), (at, self.pos - 1));
                }
                kv.insert(key, v);
            } else {
                mixed |= !kv.is_empty();
                let p = format!("{ptr}/{}", list.len());
                if self.budget == 0 && !self.focused(&p) && self.field(&p) == Field::No {
                    hidden += 1;
                    if t.kind == Tok::Open {
                        self.pos += 1;
                        hidden += self.skip_block();
                    } else {
                        self.pos += 1;
                    }
                    item_leaves.push(self.leaves.len());
                    list.push(Value::Null);
                    continue;
                }
                self.budget = self.budget.saturating_sub(1);
                item_leaves.push(self.leaves.len());
                let v = self.value(&p);
                list.push(v);
            }
        }
        if hidden > 0 {
            let key = unique_key(&kv, "(not shown)");
            kv.insert(key, Value::from(format!("{hidden} more values \u{2014} see the file itself")));
        }
        if kv.is_empty() {
            return Value::Array(list);
        }
        if !list.is_empty() {
            // Keys and plain values together: keep the plain ones under numbered keys.
            let _ = mixed;
            let end = self.leaves.len();
            for (i, v) in list.into_iter().enumerate() {
                let key = unique_key(&kv, &format!("#{}", i + 1));
                // The item's values were recorded under "{ptr}/{i}"; move them to the key shown.
                let (from, to) = (format!("{ptr}/{i}"), format!("{ptr}/{}", esc(&key)));
                let last = item_leaves.get(i + 1).copied().unwrap_or(end);
                for leaf in item_leaves[i]..last {
                    let old = &self.leaf_ptrs[leaf];
                    if old == &from || old.starts_with(&format!("{from}/")) {
                        let new = format!("{to}{}", &old[from.len()..]);
                        self.editable.remove(old);
                        self.editable.insert(new.clone(), leaf);
                        self.leaf_ptrs[leaf] = new;
                    }
                }
                kv.insert(key, v);
            }
        }
        Value::Object(kv)
    }
}

/// Text saves this module reads, by their first bytes (and what the file is).
fn magic(d: &[u8]) -> Option<(&'static str, usize)> {
    for (m, name) in [(&b"HOI4txt"[..], "Hearts of Iron IV save"), (b"EU4txt", "Europa Universalis IV save"), (b"CK2txt", "Crusader Kings II save"), (b"CK3txt", "Crusader Kings III save")] {
        if d.starts_with(m) {
            return Some((name, m.len()));
        }
    }
    // The newer games' plain text saves (debug mode): a `SAV…` header line, then the text.
    if let Some(h) = super::pdxbin::SavHeader::read(d).filter(|h| h.kind == 0) {
        return Some(("Paradox save", h.len));
    }
    None
}

/// Binary (ironman) saves by their first bytes, to name the game when one can't be read.
pub fn binary_kind(d: &[u8]) -> Option<&'static str> {
    if d.starts_with(b"HOI4bin") {
        return Some("Hearts of Iron IV");
    }
    if d.starts_with(b"EU4bin") {
        return Some("Europa Universalis IV");
    }
    if d.len() > 24 && d.starts_with(b"SAV") && d[3..23].iter().all(u8::is_ascii_hexdigit) && matches!(&d[5..7], b"01" | b"03" | b"05") {
        return Some("Paradox (Crusader Kings III / Europa Universalis V / Victoria 3)");
    }
    None
}

/// Stellaris' gamestate and meta, and other headerless Paradox text: `version="…"` first,
/// with a date near the top.
/// Europa Universalis III text saves: no header, `date="…"` then `player="TAG"` first.
pub fn is_eu3(d: &[u8]) -> bool {
    let head = &d[..d.len().min(2048)];
    head.starts_with(b"date=\"") && head.windows(8).any(|w| w == b"\nplayer=") && head.windows(9).any(|w| w == b"\nmonarch=" || w == b"\ncardinal") || (head.starts_with(b"date=\"") && head.windows(8).any(|w| w == b"\nplayer=") && head.windows(9).any(|w| w == b"\npapacy={"))
}

pub fn looks(d: &[u8]) -> bool {
    if magic(d).is_some() || is_eu3(d) {
        return true;
    }
    let head = &d[..d.len().min(4096)];
    head.starts_with(b"version=\"") && (head.windows(6).any(|w| w == b"\ndate=") || head.windows(6).any(|w| w == b"\nname="))
}

#[derive(Clone, Debug)]
struct PdxBackend {
    data: Arc<Vec<u8>>,
    utf8: bool,
    leaves: Vec<Leaf>,
    /// A `SAV…` text file: where its header keeps the metadata length (8 hex digits) and
    /// where the metadata ends, so the length follows an edit inside it.
    meta: Option<(usize, usize)>,
    lanes: Arc<Lanes>,
    bodies: Arc<bodies::Bodies>,
}

/// Every Stellaris system's hyperlanes, for rewriting them.
#[derive(Debug, Default)]
struct Lanes {
    systems: Vec<LaneBlock>,
    by_id: HashMap<u32, usize>,
}

#[derive(Debug)]
struct LaneBlock {
    id: u32,
    x: f64,
    y: f64,
    /// The indentation of the system's keys.
    indent: Vec<u8>,
    /// The `hyperlane=…}` statement, or (no lanes) the end of the `star_class` value,
    /// where a new block goes.
    span: (usize, usize),
    /// Its whole lines, to take out when the last lane goes (the game writes no empty block).
    lines: (usize, usize),
    present: bool,
    /// Each lane: where it leads, and its entry's text `{ … }` as written.
    entries: Vec<(u32, (usize, usize))>,
}

/// The synthetic `hyperlane_targets` value of every system (its lanes' system ids, separated
/// by spaces), editable in place of the lanes' own `to`/`length` values.
fn lane_leaves(b: &mut Builder, view: &mut Value) -> Lanes {
    let mut out = Lanes::default();
    if b.lane_blocks.is_empty() && b.star_classes.is_empty() {
        return out;
    }
    let Some(systems) = view.get_mut("galactic_object").and_then(Value::as_object_mut) else { return out };
    let d = b.d;
    let line_start = |at: usize| d[..at].iter().rposition(|&c| c == b'\n').map_or(0, |i| i + 1);
    for (sid, sys) in systems.iter_mut() {
        let (Ok(id), Some(obj)) = (sid.parse::<u32>(), sys.as_object_mut()) else { continue };
        let coord = |k: &str| obj.get("coordinate").and_then(|c| c.get(k)).and_then(Value::as_f64);
        let (Some(x), Some(y)) = (coord("x"), coord("y")) else { continue };
        let block = if let Some(&(key, close)) = b.lane_blocks.get(sid) {
            let (start, end) = (b.toks[key].start, b.toks[close].end);
            let ls = line_start(start);
            if !d[ls..start].iter().all(|c| matches!(c, b' ' | b'\t')) {
                continue;
            }
            let le = d[end..].iter().position(|&c| c == b'\n').map_or(d.len(), |i| end + i + 1);
            if !d[end..le].iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            // The entries: `{ to=N length=N … }` at depth one inside the block.
            let mut entries = vec![];
            let (mut depth, mut open, mut to) = (0, 0, None);
            for i in key + 3..close {
                let t = b.toks[i];
                match t.kind {
                    Tok::Open => {
                        depth += 1;
                        if depth == 1 {
                            (open, to) = (t.start, None);
                        }
                    }
                    Tok::Close => {
                        if depth == 1 {
                            match to {
                                Some(n) => entries.push((n, (open, t.end))),
                                None => break,
                            }
                        }
                        depth -= 1;
                    }
                    Tok::Word if depth == 1 && &d[t.start..t.end] == b"to" && b.toks.get(i + 2).is_some_and(|v| v.kind == Tok::Word) => {
                        let v = b.toks[i + 2];
                        to = std::str::from_utf8(&d[v.start..v.end]).ok().and_then(|s| s.parse().ok());
                    }
                    _ => {}
                }
            }
            let n = obj.get("hyperlane").and_then(Value::as_array).map_or(0, Vec::len);
            if entries.len() != n {
                continue;
            }
            LaneBlock { id, x, y, indent: d[ls..start].to_vec(), span: (start, end), lines: (ls, le), present: true, entries }
        } else if let Some(&v) = b.star_classes.get(sid) {
            let end = b.toks[v].end;
            let ls = line_start(b.toks[v - 2].start);
            let indent = d[ls..b.toks[v - 2].start].to_vec();
            if !indent.iter().all(|c| matches!(c, b' ' | b'\t')) {
                continue;
            }
            LaneBlock { id, x, y, indent, span: (end, end), lines: (end, end), present: false, entries: vec![] }
        } else {
            continue;
        };
        let text = block.entries.iter().map(|e| e.0.to_string()).collect::<Vec<_>>().join(" ");
        let ptr = format!("/galactic_object/{sid}/hyperlane_targets");
        b.editable.insert(ptr.clone(), b.leaves.len());
        b.leaf_ptrs.push(ptr);
        b.leaves.push(Leaf { start: block.span.0, end: block.span.1, kind: Kind::Lanes(out.systems.len()) });
        obj.insert("hyperlane_targets".into(), Value::from(text));
        out.by_id.insert(id, out.systems.len());
        out.systems.push(block);
    }
    // The lanes' own values are written through `hyperlane_targets`: one pass over the leaves.
    for p in &b.leaf_ptrs {
        let Some(rest) = p.strip_prefix("/galactic_object/") else { continue };
        let Some((sid, tail)) = rest.split_once('/') else { continue };
        if tail.starts_with("hyperlane/") && sid.parse::<u32>().is_ok_and(|id| out.by_id.contains_key(&id)) {
            b.editable.remove(p);
        }
    }
    out
}

impl Lanes {
    /// The system ids of a `hyperlane_targets` value, checked: known systems, not the system
    /// itself, none twice.
    fn targets(&self, sys: usize, v: &Value) -> Result<Vec<u32>, String> {
        let s = v.as_str().ok_or("expected system ids separated by spaces")?;
        let mut out: Vec<u32> = vec![];
        for w in s.split_whitespace() {
            let id: u32 = w.parse().map_err(|_| format!("{w} is not a system id"))?;
            if !self.by_id.contains_key(&id) {
                return Err(format!("there is no system {id}"));
            }
            if id == self.systems[sys].id {
                return Err("a system can't have a hyperlane to itself".into());
            }
            if out.contains(&id) {
                return Err(format!("system {id} is listed twice"));
            }
            out.push(id);
        }
        Ok(out)
    }

    /// The edits that give systems these lanes: the systems changed, and the systems at the
    /// other end of a lane added or cut, so every lane runs both ways as the game keeps them.
    #[allow(clippy::type_complexity)]
    fn patches(&self, d: &[u8], changed: &[(usize, Vec<u32>)], made: &[(u32, f64, f64, Vec<u32>)]) -> Result<Vec<(usize, usize, Vec<u8>)>, String> {
        let orig = |i: usize| self.systems[i].entries.iter().map(|e| e.0).collect::<Vec<u32>>();
        let mut now: HashMap<usize, Vec<u32>> = HashMap::new();
        for (i, t) in changed {
            now.insert(*i, t.clone());
        }
        // New systems' lanes, at the systems they lead to.
        for (id, _, _, to) in made {
            for t in to {
                let j = *self.by_id.get(t).ok_or_else(|| format!("system {t}'s hyperlanes can't be changed"))?;
                let list = now.entry(j).or_insert_with(|| orig(j));
                if !list.contains(id) {
                    list.push(*id);
                }
            }
        }
        for (i, t) in changed {
            let before = orig(*i);
            let me = self.systems[*i].id;
            for other in t.iter().filter(|o| !before.contains(o)) {
                let j = self.by_id[other];
                let list = now.entry(j).or_insert_with(|| orig(j));
                if !list.contains(&me) {
                    list.push(me);
                }
            }
            for other in before.iter().filter(|o| !t.contains(o)) {
                let j = self.by_id[other];
                now.entry(j).or_insert_with(|| orig(j)).retain(|&x| x != me);
            }
        }
        let mut out = vec![];
        for (i, t) in now {
            if t == orig(i) {
                continue;
            }
            let s = &self.systems[i];
            if t.is_empty() {
                if s.present {
                    out.push((s.lines.0, s.lines.1, vec![]));
                }
                continue;
            }
            let ind = String::from_utf8_lossy(&s.indent).into_owned();
            let mut text = format!("hyperlane=\n{ind}{{\n{ind}\t\n");
            for to in t {
                let entry = match s.entries.iter().find(|e| e.0 == to) {
                    Some((_, (a, b))) => String::from_utf8_lossy(&d[*a..*b]).into_owned(),
                    None => {
                        let (ox, oy) = match self.by_id.get(&to) {
                            Some(&j) => (self.systems[j].x, self.systems[j].y),
                            None => made.iter().find(|m| m.0 == to).map(|m| (m.1, m.2)).ok_or_else(|| format!("there is no system {to}"))?,
                        };
                        let length = (s.x - ox).hypot(s.y - oy).floor() as i64;
                        format!("{{\n{ind}\t\tto={to}\n{ind}\t\tlength={length}\n{ind}\t}}")
                    }
                };
                text += &format!("{ind}\t{entry}\n \n");
            }
            text += &format!("{ind}}}");
            if !s.present {
                text = format!("\n{ind}{text}");
            }
            out.push((s.span.0, s.span.1, text.into_bytes()));
        }
        Ok(out)
    }
}

impl PdxBackend {
    fn encode(&self, leaf: &Leaf, v: &Value) -> Result<Vec<u8>, String> {
        let text = match leaf.kind {
            Kind::Int => crate::tree::int_in(v, i64::MIN as i128, i64::MAX as i128, "This value")?.to_string(),
            Kind::Float { decimals } => {
                let f = v.as_f64().filter(|f| f.is_finite()).ok_or("expected a number")?;
                format!("{f:.prec$}", prec = decimals.max(1))
            }
            Kind::Bool => (if v.as_bool().ok_or("tick or untick it")? { "yes" } else { "no" }).to_string(),
            Kind::Quoted => format!("\"{}\"", v.as_str().ok_or("expected text")?.replace('"', "\\\"")),
            Kind::Lanes(i) => {
                self.lanes.targets(i, v)?;
                return Ok(vec![]);
            }
            Kind::Bodies(i) => {
                self.bodies.items(i, v)?;
                return Ok(vec![]);
            }
            Kind::Deposits(_) => {
                self.bodies.deposit_kinds(v)?;
                return Ok(vec![]);
            }
            Kind::Systems => {
                self.bodies.new_systems(v, self.utf8)?;
                return Ok(vec![]);
            }
            Kind::Name => bodies::literal_name(&self.data, self.utf8, leaf.start, v.as_str().ok_or("expected a name")?)?,
            Kind::Word => {
                let s = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => return Err("expected a word".into()),
                };
                if s.is_empty() || s.bytes().any(|c| c.is_ascii_whitespace() || b"{}=\"#".contains(&c)) {
                    return Err("this value can't contain spaces, quotes or braces".into());
                }
                s
            }
        };
        Ok(if self.utf8 {
            text.into_bytes()
        } else {
            text.chars().map(|c| super::bethesda_cp1252_encode(c).unwrap_or(b'?')).collect()
        })
    }
}

impl Backend for PdxBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.data.as_ref().clone());
        }
        let (mut lanes, mut systems, mut deposits, mut new_sys) = (vec![], vec![], vec![], vec![]);
        let mut edits: Vec<(Leaf, Vec<u8>)> = vec![];
        for (l, v) in changes {
            let leaf = self.leaves[*l];
            match leaf.kind {
                Kind::Lanes(i) => lanes.push((i, self.lanes.targets(i, v)?)),
                Kind::Bodies(i) => systems.push((i, self.bodies.items(i, v)?)),
                Kind::Deposits(p) => deposits.push((p, self.bodies.deposit_kinds(v)?)),
                Kind::Systems => new_sys = self.bodies.new_systems(v, self.utf8)?,
                _ => {
                    edits.push((leaf, self.encode(&leaf, v)?));
                    // A new class takes its own model, as the game's `change_pc` gives it.
                    if let Some(&(a, b)) = self.bodies.models.get(l) {
                        edits.push((Leaf { start: a, end: b, kind: Kind::Word }, vec![]));
                    }
                }
            }
        }
        // New names, by where the old one starts: a new body named after its system or planet
        // takes the new one.
        let renamed: HashMap<usize, Vec<u8>> = edits.iter().filter(|(l, _)| l.kind == Kind::Name).map(|(l, b)| (l.start, b.clone())).collect();
        let (more, gone, made) = self.bodies.patches(&self.data, &systems, &renamed, &new_sys)?;
        // A new system's lanes are written at their far ends with the other lane changes.
        let mut patches = self.lanes.patches(&self.data, &lanes, &made)?;
        patches.extend(more);
        patches.extend(self.bodies.deposit_patches(&deposits, &gone)?);
        // Edits inside a body taken out go with it.
        edits.retain(|(l, _)| !gone.iter().any(|&(a, b)| a <= l.start && l.end <= b));
        for (start, end, bytes) in patches {
            edits.push((Leaf { start, end, kind: Kind::Word }, bytes));
        }
        edits.sort_by_key(|e| (e.0.start, e.0.end));
        if edits.windows(2).any(|w| w[1].0.start < w[0].0.end) {
            return Err("two edits overlap in the file".into());
        }
        let mut out = Vec::with_capacity(self.data.len() + 64);
        let (mut at, mut meta_delta) = (0, 0i64);
        for (leaf, bytes) in edits {
            if self.meta.is_some_and(|(_, end)| leaf.start < end) {
                meta_delta += bytes.len() as i64 - (leaf.end - leaf.start) as i64;
            }
            out.extend_from_slice(&self.data[at..leaf.start]);
            out.extend(bytes);
            at = leaf.end;
        }
        out.extend_from_slice(&self.data[at..]);
        if let (Some((field, _)), true) = (self.meta, meta_delta != 0) {
            let old = std::str::from_utf8(&out[field..field + 8]).ok().and_then(|h| i64::from_str_radix(h, 16).ok()).ok_or("the save's header can't be read")?;
            out[field..field + 8].copy_from_slice(format!("{:08x}", old + meta_delta).as_bytes());
        }
        Ok(out)
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        // Show what will be written (floats keep the file's number of decimals).
        match (self.leaves[leaf].kind, v.as_f64()) {
            (Kind::Float { decimals }, Some(f)) => format!("{f:.prec$}", prec = decimals.max(1)).parse::<f64>().ok().and_then(serde_json::Number::from_f64).map_or(v, Value::Number),
            _ => v,
        }
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        self.encode(&self.leaves[leaf], v).map(|_| ())
    }

    /// Hyperlanes rewrite whole blocks (at both ends of a lane), so the file reads back with
    /// more changed than the one value edited.
    fn reshapes(&self, leaf: usize) -> bool {
        matches!(self.leaves[leaf].kind, Kind::Lanes(_) | Kind::Bodies(_) | Kind::Name | Kind::Deposits(_) | Kind::Systems) || self.bodies.models.contains_key(&leaf)
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// The player's country, as paths to show in full: Stellaris `player={ { country=N } }`
/// → /country/N; Hearts of Iron IV / EU4 `player="TAG"` → /countries/TAG.
fn focus_paths(d: &[u8], utf8: bool) -> Vec<String> {
    let head = decode(&d[..d.len().min(64 * 1024)], utf8);
    let mut out = vec![];
    if let Some(i) = head.find("\nplayer=") {
        let rest = &head[i + 8..];
        let rest = rest.trim_start();
        if let Some(tag) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) {
            out.push(if is_eu3(d) { format!("/{tag}") } else { format!("/countries/{tag}") });
        } else if let Some(c) = rest.find("country=") {
            let id: String = rest[c + 8..].chars().take_while(|c| c.is_ascii_digit()).collect();
            if !id.is_empty() {
                out.push(format!("/country/{id}"));
            }
        }
    }
    out
}

/// What the Stellaris screen's Systems and Leaders pages read, in every system, planet,
/// deposit, leader and empire (a big galaxy has thousands of planets).
const STELLARIS_FIELDS: &[&str] = &[
    "/galactic_object/*/name",
    "/galactic_object/*/coordinate",
    "/galactic_object/*/planet",
    "/galactic_object/*/star_class",
    "/galactic_object/*/hyperlane",
    "/galactic_object/*/starbases",
    "/galactic_object/*/sector",
    "/sectors/*/owner",
    "/starbase_mgr/starbases/*/station",
    "/ships/*/fleet",
    "/country/*/fleets_manager/owned_fleets",
    "/planets/planet/*/name",
    "/planets/planet/*/planet_class",
    "/planets/planet/*/planet_size",
    "/planets/planet/*/owner",
    "/planets/planet/*/controller",
    "/planets/planet/*/colony",
    "/planets/planet/*/deposits",
    "/planets/planet/*/entity",
    "/planets/planet/*/entity_name",
    "/planets/planet/*/moon_of",
    "/planets/planet/*/orbit",
    "/planets/planet/*/megastructures",
    "/planets/planet/*/moons",
    "/planets/planet/*/last_bombardment",
    "/planets/planet/*/coordinate",
    "/galactic_object/*/inner_radius",
    "/galactic_object/*/outer_radius",
    "/archaeological_sites/sites/*/location",
    "/deposit/*",
    "/leaders/*",
    "/country/*/name",
    "/country/*/surveyed_deposit_holders",
    "/planets/planet/*/surveyed_by",
    "/galactic_object/*/index",
    "/last_created_system",
];

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (name, skip) = magic(d).unwrap_or((if is_eu3(d) { "Europa Universalis III save" } else { "Paradox save" }, 0));
    let utf8 = std::str::from_utf8(d).is_ok();
    let toks = tokenize(&d[skip..]).into_iter().map(|t| Token { start: t.start + skip, end: t.end + skip, ..t }).collect();
    let fields = if magic(d).is_none() && !is_eu3(d) { STELLARIS_FIELDS } else { &[] };
    let mut b = Builder { d, toks, pos: 0, utf8, leaves: vec![], editable: HashMap::new(), focus: focus_paths(d, utf8), budget: SECTION_BUDGET, leaf_ptrs: vec![], fields, lane_blocks: HashMap::new(), star_classes: HashMap::new(), marks: HashMap::new(), odd: HashMap::new() };
    let mut view = b.block("", true);
    let lanes = lane_leaves(&mut b, &mut view);
    let bodies = bodies::body_leaves(&mut b, &mut view);
    bodies::name_leaves(&mut b, &mut view);
    if view.as_object().is_none_or(|m| m.len() < 2) {
        return Err("not a Paradox save".into());
    }
    let kind = if view.pointer("/player_countries").is_some() || name.starts_with("Hearts") {
        "Hearts of Iron IV save"
    } else if view.pointer("/species_db").is_some() || view.pointer("/galaxy").is_some() || view.pointer("/required_dlcs").is_some() && view.pointer("/version").and_then(Value::as_str).is_some_and(|v| !v.contains('.')) {
        "Stellaris save"
    } else {
        name
    };
    let meta = super::pdxbin::SavHeader::read(d).filter(|h| h.kind == 0 && h.meta_len > 0).map(|h| (15, h.len + h.meta_len));
    let backend = PdxBackend { data: Arc::new(d.to_vec()), utf8, leaves: b.leaves, meta, lanes: Arc::new(lanes), bodies: Arc::new(bodies) };
    let mut doc = TreeDoc::new(view, b.editable, kind, Box::new(backend)).with_note(
        crate::i18n::tx("Big sections show their first few thousand values; your own country is shown in full. \
         The game may stop awarding achievements for an edited ironman campaign."),
    );
    if kind == "Stellaris save" {
        // Leaders go from level 1 to 10.
        let levels: Vec<String> = doc.editable.keys().filter(|p| p.starts_with("/leaders/") && p.ends_with("/level") && p.matches('/').count() == 3).cloned().collect();
        doc.limit(&levels, 1, 10);
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "version=\"Test v1\"\ndate=\"2206.04.01\"\nplayer=\n{\n\t{\n\t\tname=\"Ash\"\n\t\tcountry=0\n\t}\n}\n\
        country=\n{\n\t0=\n\t{\n\t\tresources=\n\t\t{\n\t\t\tenergy=145000\n\t\t\tminerals=111590.1424\n\t\t}\n\t\tis_ai=no\n\t\tcolor=rgb { 10 20 30 }\n\t\tflags={ a b c }\n\t}\n}\n";

    #[test]
    fn reads_and_edits_in_place() {
        let d = SAMPLE.as_bytes();
        assert!(looks(d));
        let mut doc = parse(d).unwrap();
        assert_eq!(doc.kind_name, "Paradox save");
        assert_eq!(doc.view["date"], "2206.04.01");
        assert_eq!(doc.view["country"]["0"]["resources"]["energy"], 145000);
        assert_eq!(doc.view["country"]["0"]["resources"]["minerals"], 111590.1424);
        assert_eq!(doc.view["country"]["0"]["is_ai"], false);
        assert_eq!(doc.view["country"]["0"]["flags"][1], "b");
        assert_eq!(doc.view["player"][0]["name"], "Ash");
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/country/0/resources/energy", Value::from(999999)).unwrap();
        doc.set("/country/0/resources/minerals", Value::from(5.5)).unwrap();
        doc.set("/player/0/name", Value::from("Ada \"A\"")).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains("energy=999999\n"));
        assert!(out.contains("minerals=5.5000\n"));
        assert!(out.contains("name=\"Ada \\\"A\\\"\""));
        let back = parse(out.as_bytes()).unwrap();
        assert_eq!(back.view, doc.view);
    }

    #[test]
    fn sav_text_header_follows_the_metadata() {
        let meta = "meta_data={\n\tname=\"Ada\"\n}\n";
        let d = format!("SAV0100aabbccdd{:08x}\n{meta}gold=5\n", meta.len());
        assert!(looks(d.as_bytes()));
        let mut doc = parse(d.as_bytes()).unwrap();
        assert_eq!(doc.view["gold"], 5);
        doc.set("/meta_data/name", Value::from("Adelaide")).unwrap();
        doc.set("/gold", Value::from(123456)).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.starts_with(&format!("SAV0100aabbccdd{:08x}\n", meta.len() + 5)), "{out}");
        assert!(out.ends_with("gold=123456\n"));
    }

    #[test]
    fn stellaris_fields_show_past_the_budget() {
        // More planets than a section shows: each one's class and size still are, the rest
        // of them only within the budget.
        let mut t = String::from("version=\"Corona Borealis v4.6.0\"\ndate=\"2200.01.01\"\nspecies_db={ }\nplanets=\n{\n\tplanet=\n\t{\n");
        for i in 0..4000 {
            t += &format!("\t\t{i}=\n\t\t{{\n\t\t\tplanet_class=\"pc_barren\"\n\t\t\tplanet_size={}\n\t\t\tbombardment_damage=0\n\t\t\torbit=45\n\t\t}}\n", 10 + i % 7);
        }
        t += "\t}\n}\ndeposit=\n{\n\t5=\n\t{\n\t\ttype=\"d_energy_2\"\n\t}\n}\n";
        let mut doc = parse(t.as_bytes()).unwrap();
        assert_eq!(doc.kind_name, "Stellaris save");
        assert_eq!(doc.view["planets"]["planet"]["3999"]["planet_class"], "pc_barren");
        assert_eq!(doc.view["planets"]["planet"]["3999"]["planet_size"], 10 + 3999 % 7);
        assert!(doc.view["planets"]["planet"]["3999"].get("bombardment_damage").is_none());
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        doc.set("/planets/planet/3999/planet_class", Value::from("pc_gaia")).unwrap();
        doc.set("/planets/planet/3999/planet_size", Value::from(25)).unwrap();
        doc.set("/deposit/5/type", Value::from("d_minerals_3")).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert_eq!(out.len(), t.len());
        assert!(out.contains("planet_class=\"pc_gaia\"\n\t\t\tplanet_size=25\n"));
        assert!(out.contains("type=\"d_minerals_3\""));
        // Other games' sections keep the budget.
        let eu4 = format!("EU4txt\n{}", &t[t.find("planets=").unwrap()..]);
        assert!(parse(eu4.as_bytes()).unwrap().view["planets"]["planet"].get("3999").is_none());
    }

    fn system(id: u32, x: f64, lanes: &[(u32, u32)]) -> String {
        let mut t = format!("\t{id}=\n\t{{\n\t\tcoordinate=\n\t\t{{\n\t\t\tx={x}\n\t\t\ty=0\n\t\t}}\n\t\tstar_class=\"sc_g\"\n");
        if !lanes.is_empty() {
            t += "\t\thyperlane=\n\t\t{\n\t\t\t\n";
            for (to, len) in lanes {
                t += &format!("\t\t\t{{\n\t\t\t\tto={to}\n\t\t\t\tlength={len}\n\t\t\t}}\n \n");
            }
            t += "\t\t}\n";
        }
        t + "\t\tindex=1\n\t}\n"
    }

    #[test]
    fn hyperlanes_change_at_both_ends() {
        let galaxy = |s: [String; 3]| format!("version=\"Corona Borealis v4.6.0\"\ndate=\"2200.01.01\"\nspecies_db={{ }}\ngalactic_object=\n{{\n{}{}{}}}\n", s[0], s[1], s[2]);
        let t = galaxy([system(0, 0.0, &[(1, 10)]), system(1, 10.0, &[(0, 10)]), system(2, 25.5, &[])]);
        let mut doc = parse(t.as_bytes()).unwrap();
        assert_eq!(doc.view["galactic_object"]["0"]["hyperlane_targets"], "1");
        assert_eq!(doc.view["galactic_object"]["2"]["hyperlane_targets"], "");
        assert!(!doc.editable.contains_key("/galactic_object/0/hyperlane/0/length"));
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        // Bad lists are refused.
        for bad in ["0", "1 1", "7", "x"] {
            assert!(doc.set("/galactic_object/0/hyperlane_targets", Value::from(bad)).is_err(), "{bad}");
        }
        // Cut 0-1 and link 1-2, each from one end only: the other end follows.
        doc.set("/galactic_object/0/hyperlane_targets", Value::from("")).unwrap();
        doc.set("/galactic_object/2/hyperlane_targets", Value::from("1")).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        let want = galaxy([system(0, 0.0, &[]), system(1, 10.0, &[(2, 15)]), system(2, 25.5, &[(1, 15)])]);
        assert_eq!(out, want);
        // The check before writing accepts it: the far ends changed too.
        let read = parse(out.as_bytes()).unwrap();
        assert!(read.view != doc.view && doc.reshaped() && doc.agrees_with(&read));
        // And back: a block the game wrote stays as written.
        let mut doc = parse(out.as_bytes()).unwrap();
        doc.set("/galactic_object/1/hyperlane_targets", Value::from("2 0")).unwrap();
        let back = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(back.view["galactic_object"]["0"]["hyperlane_targets"], "1");
        assert_eq!(back.view["galactic_object"]["1"]["hyperlane"][1]["length"], 10);
    }

    /// A planet entry as the game writes one (`extra` lines go after `last_bombardment`).
    fn body(id: u32, class: &str, name: &str, x: f64, extra: &str) -> String {
        format!("\t\t{id}=\n\t\t{{\n\t\t\tplanet_class=\"{class}\"\n\t\t\tplanet_size=10\n\t\t\tcarrier_binary_flags=1\n\t\t\tname=\n\t\t\t{{\n\t\t\t\t{name}\n\t\t\t}}\n\t\t\tcoordinate=\n\t\t\t{{\n\t\t\t\tx={x}\n\t\t\t\ty=0\n\t\t\t\torigin=0\n\t\t\t\trandomized=no\n\t\t\t}}\n\t\t\torbit={x}\n\t\t\tlast_bombardment=\t\t\t\"0.01.01\"\n{extra}\t\t\tplanet_orbitals=\n\t\t\t{{\n\t\t\t}}\n\t\t\tbombardment_damage=0\n\t\t\tentity=0\n\t\t}}\n")
    }

    fn star_system(bodies: &str, planets: &str) -> String {
        format!(
            "version=\"Corona Borealis v4.6.0\"\ndate=\"2200.01.01\"\nspecies_db={{ }}\ngalactic_object=\n{{\n\t0=\n\t{{\n\t\tcoordinate=\n\t\t{{\n\t\t\tx=0\n\t\t\ty=0\n\t\t}}\n\t\tname=\n\t\t{{\n\t\t\tkey=\"Sol\"\n\t\t}}\n{bodies}\t\tstar_class=\"sc_g\"\n\t\tinner_radius=150.00\n\t\touter_radius=250.00\n\t}}\n}}\nplanets=\n{{\n\tplanet=\n\t{{\n{planets}\t}}\n}}\n"
        )
    }

    #[test]
    fn bodies_come_and_go() {
        let numbered = |n: &str| format!("key=\"PLANET_NAME_FORMAT\"\n\t\t\t\tvariables=\n\t\t\t\t{{\n\t\t\t\t\t{{\n\t\t\t\t\t\tkey=\"NUMERAL\"\n\t\t\t\t\t\tvalue=\n\t\t\t\t\t\t{{\n\t\t\t\t\t\t\tkey=\"{n}\"\n\t\t\t\t\t\t}}\n\t\t\t\t\t}}\n\t\t\t\t}}");
        let planets = String::from("\t\t0=none\n")
            + &body(1, "pc_g_star", "key=\"Sol\"", 0.0, "")
            + &body(2, "pc_barren", &numbered("I"), 40.0, "\t\t\tmoons=\n\t\t\t{\n\t\t\t\t3 \n\t\t\t}\n")
            + &body(3, "pc_frozen", "key=\"Moon\"", 50.0, "\t\t\tmoon_of=2\n")
            + &body(4, "pc_toxic", &numbered("II"), 60.0, "")
            + &body(5, "pc_molten", &numbered("III"), 70.0, "\t\t\tflags=\n\t\t\t{\n\t\t\t\tstory=1\n\t\t\t}\n")
            + &body(6, "pc_arid", &numbered("IV"), 80.0, "\t\t\tentity_name=\"arid_special\"\n");
        let t = star_system("\t\tplanet=1\n\t\tplanet=2\n\t\tplanet=3\n\t\tplanet=4\n\t\tplanet=5\n\t\tplanet=6\n", &planets);
        let mut doc = parse(t.as_bytes()).unwrap();
        assert_eq!(doc.view["galactic_object"]["0"]["bodies"], "1 2 3 4 5 6");
        let kept = &doc.view["galactic_object"]["0"]["kept_bodies"];
        assert_eq!((kept["1"].as_str(), kept["2"].as_str(), kept["5"].as_str(), kept["6"].as_str()), (Some("special"), Some("moons"), Some("story"), Some("story")));
        assert!(kept.get("3").is_none() && kept.get("4").is_none());
        assert!(!doc.editable.contains_key("/galactic_object/0/planet (2)") && !doc.editable.contains_key("/planets/planet/2/moons/0"));
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        // Refused: a star, a planet without its moon, a story body, an odd class or parent.
        for bad in ["2 3 4 5 6", "1 3 4 5 6", "1 2 3 4 6", "1 2 3 4 5 6 +pc_g_star:10:90:0", "1 2 3 4 5 6 +pc_toxic:10:90:0:1", "1 2 3 4 5 6 +pc_toxic:10:90:0:3", "1 2 3 4 5 6 +pc_gas_giant:10:9:0:2", "1 2 2 3 4 5 6", "1 2 3 4 5 6 9"] {
            assert!(doc.set("/galactic_object/0/bodies", Value::from(bad)).is_err(), "{bad}");
        }
        // Take out the moon and planet II, add a planet past the edge and a moon of planet I,
        // and give the arid world a new class (its own model goes).
        doc.set("/planets/planet/4/planet_size", Value::from(12)).unwrap();
        doc.set("/galactic_object/0/bodies", Value::from("1 2 5 6 +pc_ocean:16:200:0 +pc_barren_cold:4:15:90:2")).unwrap();
        doc.set("/planets/planet/6/planet_class", Value::from("pc_desert")).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        if std::env::var("SHOW_BODIES").is_ok() {
            println!("{out}");
        }
        let back = parse(out.as_bytes()).unwrap();
        assert!(doc.reshaped() && doc.agrees_with(&back));
        let v = &back.view;
        // The dead slot 0 is taken one generation on, then the slot past the last.
        let (ocean, moon) = ("16777216", "7");
        assert_eq!(v["galactic_object"]["0"]["bodies"], format!("1 2 5 6 {ocean} {moon}"));
        assert_eq!(v["planets"]["planet"]["3"], "none");
        assert_eq!(v["planets"]["planet"]["4"], "none");
        let o = &v["planets"]["planet"][ocean];
        assert_eq!((o["planet_class"].as_str(), o["planet_size"].as_i64(), o["coordinate"]["x"].as_f64(), o["coordinate"]["origin"].as_i64()), (Some("pc_ocean"), Some(16), Some(200.0), Some(0)));
        assert_eq!(o["name"]["variables"][1]["value"]["key"], "V");
        assert_eq!(o["name"]["variables"][0]["value"]["key"], "Sol");
        let m = &v["planets"]["planet"][moon];
        assert_eq!((m["moon_of"].as_i64(), m["binary_flags"].as_i64(), m["name"]["key"].as_str()), (Some(2), Some(576), Some("SUBPLANET_NAME_FORMAT")));
        assert!((m["coordinate"]["x"].as_f64().unwrap() - 40.0).abs() < 1e-4 && (m["coordinate"]["y"].as_f64().unwrap() - 15.0).abs() < 1e-4);
        assert_eq!(v["planets"]["planet"]["2"]["moons"], serde_json::json!([7]));
        assert_eq!((v["galactic_object"]["0"]["inner_radius"].as_f64(), v["galactic_object"]["0"]["outer_radius"].as_f64()), (Some(230.0), Some(330.0)));
        assert_eq!(v["planets"]["planet"]["6"]["planet_class"], "pc_desert");
        assert!(v["planets"]["planet"]["6"].get("entity_name").is_none());
        // The last body listed can go while another comes.
        let mut tail = parse(t.as_bytes()).unwrap();
        tail.set("/planets/planet/6/planet_class", Value::from("pc_desert")).unwrap();
        tail.set("/galactic_object/0/bodies", Value::from("1 2 3 4 +pc_toxic:9:90:10 5")).unwrap_err();
        tail.set("/galactic_object/0/bodies", Value::from("1 2 3 4 5 +pc_toxic:9:90:10")).unwrap_err();
        let body6 = t.replace("\t\t\tflags=\n\t\t\t{\n\t\t\t\tstory=1\n\t\t\t}\n", "").replace("\t\t\tentity_name=\"arid_special\"\n", "");
        let mut tail = parse(body6.as_bytes()).unwrap();
        tail.set("/planets/planet/6/planet_size", Value::from(11)).unwrap();
        tail.set("/galactic_object/0/bodies", Value::from("1 2 3 4 5 +pc_toxic:9:90:10")).unwrap();
        let read = parse(&tail.to_bytes().unwrap()).unwrap();
        assert_eq!(read.view["galactic_object"]["0"]["bodies"], "1 2 3 4 5 16777216");
        assert_eq!(read.view["galactic_object"]["0"]["outer_radius"], 250.0);
        // Taking the new moon out again leaves no empty list.
        let mut again = parse(out.as_bytes()).unwrap();
        again.set("/galactic_object/0/bodies", Value::from(format!("1 2 5 6 {ocean}"))).unwrap();
        let last = parse(&again.to_bytes().unwrap()).unwrap();
        assert!(last.view["planets"]["planet"]["2"].get("moons").is_none());
        assert_eq!(last.view["planets"]["planet"][moon], "none");
    }

    #[test]
    fn systems_can_be_added() {
        let planets = body(1, "pc_g_star", "key=\"Sol\"", 0.0, "");
        let t = star_system("\t\tplanet=1\n", &planets).replace("\t\tstar_class=\"sc_g\"\n", "\t\tstar_class=\"sc_g\"\n\t\tindex=7\n") + "last_created_system=0\n";
        let mut doc = parse(t.as_bytes()).unwrap();
        assert_eq!(doc.view["new_systems"], "");
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        for bad in ["100:0:sc_q::Nova", "1:1:sc_k::Nova", "100:0:sc_k:5:Nova", "100:0:sc_k:0 0:Nova", "100:0:sc_k::", "100:0:sc_k::a\"b", "100:0", "100:0:sc_k::A;100:2:sc_k::B"] {
            assert!(doc.set("/new_systems", Value::from(bad)).is_err(), "{bad}");
        }
        doc.set("/new_systems", Value::from("-100:0:sc_k:0:Nova;0:-200:sc_black_hole::Void")).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        if std::env::var("SHOW_BODIES").is_ok() {
            println!("{out}");
        }
        let back = parse(out.as_bytes()).unwrap();
        assert!(doc.reshaped() && doc.agrees_with(&back));
        let v = &back.view;
        let nova = &v["galactic_object"]["1"];
        assert_eq!((nova["name"]["key"].as_str(), nova["star_class"].as_str(), nova["coordinate"]["x"].as_f64(), nova["index"].as_i64()), (Some("Nova"), Some("sc_k"), Some(-100.0), Some(7)));
        assert_eq!((nova["hyperlane_targets"].as_str(), v["galactic_object"]["0"]["hyperlane_targets"].as_str()), (Some("0"), Some("1")));
        assert_eq!(v["galactic_object"]["0"]["hyperlane"][0]["length"], 100);
        assert_eq!(v["galactic_object"]["2"]["star_class"], "sc_black_hole");
        assert!(v["galactic_object"]["2"].get("hyperlane").is_none());
        // Each with its star, the next free bodies, and the counter moved on.
        let star = nova["bodies"].as_str().unwrap().to_string();
        assert_eq!(v["planets"]["planet"][&star]["planet_class"], "pc_k_star");
        assert_eq!(v["planets"]["planet"][&star]["coordinate"]["origin"], 1);
        assert_eq!(v["planets"]["planet"][v["galactic_object"]["2"]["bodies"].as_str().unwrap()]["planet_class"], "pc_black_hole");
        assert_eq!(v["last_created_system"], 2);
        // A new system's planets can then be added like any other's.
        let mut again = parse(out.as_bytes()).unwrap();
        again.set("/galactic_object/1/bodies", Value::from(format!("{star} +pc_barren:10:60:0"))).unwrap();
        parse(&again.to_bytes().unwrap()).unwrap();
    }

    #[test]
    fn new_bodies_are_surveyed_by_who_surveyed_the_system() {
        let planets = body(1, "pc_g_star", "key=\"Sol\"", 0.0, "\t\t\tsurveyed_by=5\n") + &body(2, "pc_barren", "key=\"Old\"", 40.0, "\t\t\tsurveyed_by=5\n");
        let holders = |ids: &[u32]| ids.iter().map(|i| format!("\t\t\t{{\n\t\t\t\ttype=0\n\t\t\t\tid={i}\n\t\t\t}}\n")).collect::<String>();
        let countries = format!("country=\n{{\n\t5=\n\t{{\n\t\tsurveyed_deposit_holders=\n\t\t{{\n{}\t\t}}\n\t}}\n\t6=\n\t{{\n\t\tsurveyed_deposit_holders=\n\t\t{{\n{}\t\t}}\n\t}}\n\t7=\n\t{{\n\t\tsurveyed_deposit_holders=\n\t\t{{\n{}\t\t}}\n\t}}\n}}\n", holders(&[1, 2]), holders(&[2]), holders(&[9]));
        let t = star_system("\t\tplanet=1\n\t\tplanet=2\n", &planets) + &countries;
        let mut doc = parse(t.as_bytes()).unwrap();
        assert!(!doc.editable.contains_key("/country/5/surveyed_deposit_holders/0/id"));
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        doc.set("/galactic_object/0/bodies", Value::from("1 2 +pc_toxic:9:90:10")).unwrap();
        let back = parse(&doc.to_bytes().unwrap()).unwrap();
        assert!(doc.reshaped() && doc.agrees_with(&back));
        let v = &back.view;
        assert_eq!(v["planets"]["planet"]["3"]["surveyed_by"], 5);
        let seen = |c: &str| v["country"][c]["surveyed_deposit_holders"].as_array().unwrap().iter().map(|h| h["id"].as_i64().unwrap()).collect::<Vec<_>>();
        // The two empires that surveyed the system know the new planet; the other doesn't.
        assert_eq!((seen("5"), seen("6"), seen("7")), (vec![1, 2, 3], vec![2, 3], vec![9]));
    }

    #[test]
    fn names_can_be_typed() {
        let planets = body(1, "pc_g_star", "key=\"Sol\"", 0.0, "") + &body(2, "pc_barren", "key=\"Old\"", 40.0, "");
        let t = star_system("\t\tplanet=1\n\t\tplanet=2\n", &planets);
        let mut doc = parse(t.as_bytes()).unwrap();
        assert_eq!(doc.view["planets"]["planet"]["2"]["new_name"], "");
        assert!(!doc.editable.contains_key("/planets/planet/2/name/key"));
        for bad in ["", "  ", "a\"b"] {
            assert!(doc.set("/planets/planet/2/new_name", Value::from(bad)).is_err(), "{bad}");
        }
        doc.set("/planets/planet/2/new_name", Value::from("New Eden")).unwrap();
        doc.set("/galactic_object/0/new_name", Value::from("Haven")).unwrap();
        doc.set("/galactic_object/0/bodies", Value::from("1 2 +pc_toxic:9:90:10")).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains("\t\tname=\n\t\t{\n\t\t\tkey=\"Haven\"\n\t\t\tliteral=yes\n\t\t}\n"), "{out}");
        let back = parse(out.as_bytes()).unwrap();
        assert!(doc.reshaped() && doc.agrees_with(&back));
        assert_eq!(back.view["planets"]["planet"]["2"]["name"], serde_json::json!({"key": "New Eden", "literal": true}));
        // A planet added in the same save is named after the new name.
        assert_eq!(back.view["planets"]["planet"]["3"]["name"]["variables"][0]["value"]["key"], "Haven");
    }

    #[test]
    fn deposits_can_be_added() {
        let planets = body(1, "pc_g_star", "key=\"Sol\"", 0.0, "") + &body(2, "pc_barren", "key=\"Rock\"", 40.0, "");
        let t = star_system("\t\tplanet=1\n\t\tplanet=2\n", &planets).replace("\t\t\tentity=0\n\t\t}\n\t\t2=", "\t\t\tentity=0\n\t\t\tdeposits=\n\t\t\t{\n\t\t\t\t0 \n\t\t\t}\n\t\t}\n\t\t2=")
            + "deposit=\n{\n\t0=\n\t{\n\t\ttype=\"d_energy_4\"\n\t\tdeposit_holder=\n\t\t{\n\t\t\ttype=0\n\t\t\tid=1\n\t\t}\n\t}\n}\n";
        let mut doc = parse(t.as_bytes()).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), t.as_bytes());
        for bad in ["energy", "d_x y", "d_\"q"] {
            assert!(doc.set("/planets/planet/2/new_deposits", Value::from(bad)).is_err(), "{bad}");
        }
        doc.set("/planets/planet/1/new_deposits", Value::from("d_minerals_5")).unwrap();
        doc.set("/planets/planet/2/new_deposits", Value::from("d_energy_4 d_physics_3")).unwrap();
        let back = parse(&doc.to_bytes().unwrap()).unwrap();
        assert!(doc.reshaped() && doc.agrees_with(&back));
        let v = &back.view;
        assert_eq!(v["planets"]["planet"]["1"]["deposits"], serde_json::json!([0, 1]));
        assert_eq!(v["planets"]["planet"]["2"]["deposits"], serde_json::json!([2, 3]));
        assert_eq!((v["deposit"]["3"]["type"].as_str(), v["deposit"]["3"]["deposit_holder"]["id"].as_i64()), (Some("d_physics_3"), Some(2)));
        assert_eq!(v["deposit"]["1"]["type"], "d_minerals_5");
    }

    #[test]
    fn focus_finds_the_player() {
        assert_eq!(focus_paths(SAMPLE.as_bytes(), true), vec!["/country/0"]);
        assert_eq!(focus_paths(b"HOI4txt\nplayer=\"FRA\"\n", true), vec!["/countries/FRA"]);
    }

    /// Research aid: parses PDX_SAVE (a text save, or a Stellaris gamestate) and prints
    /// the top-level keys and timings.
    #[test]
    #[ignore]
    fn real_save() {
        let d = std::fs::read(std::env::var("PDX_SAVE").expect("PDX_SAVE")).unwrap();
        let t = std::time::Instant::now();
        let doc = parse(&d).unwrap();
        println!("{} in {:?}: {} editable, top {:?}", doc.kind_name, t.elapsed(), doc.editable.len(), doc.view.as_object().unwrap().keys().take(40).collect::<Vec<_>>());
        assert_eq!(doc.to_bytes().unwrap(), d);
        for p in std::env::var("PDX_SHOW").unwrap_or_default().split(',').filter(|p| !p.is_empty()) {
            let v = doc.view.pointer(p).cloned().unwrap_or_default();
            let s = v.to_string();
            println!("{p}: {}", &s[..s.len().min(1500)]);
        }
    }
}
