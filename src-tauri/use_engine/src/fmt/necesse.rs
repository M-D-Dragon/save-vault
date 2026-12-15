//! Necesse player files (`players/<id>.dat` of a world): plain text, one entry per line, with
//! `NAME = {` opening a block and `}` closing it, `key = value,` for the values and `ITEM = {`
//! repeated for every stack. The layout was read from a public world.
//!
//! Only a few values are editable (health, mana and the stack sizes); each edit
//! replaces the text of that one value, so everything else is written back as it was.

use crate::tree::{child, int_in, Backend, Patches, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;

pub const KIND: &str = "Necesse player";

enum Node {
    Scalar(usize, usize),
    Block(Vec<(String, Node)>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Int(i64, i64),
    Float(f64, f64),
}

#[derive(Clone, Debug)]
struct Leaf {
    start: usize,
    end: usize,
    kind: Kind,
}

#[derive(Clone, Debug)]
struct NecesseBackend {
    raw: Vec<u8>,
    leaves: Vec<Leaf>,
}

impl Backend for NecesseBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        for (i, v) in changes {
            let l = &self.leaves[*i];
            let text = match l.kind {
                Kind::Int(lo, hi) => int_in(v, lo.into(), hi.into(), "This value")?.to_string(),
                Kind::Float(lo, hi) => {
                    let f = v.as_f64().filter(|f| f.is_finite()).ok_or("expected a number")?;
                    if f < lo || f > hi {
                        return Err(format!("must be between {lo} and {hi}"));
                    }
                    format!("{f:?}")
                }
            };
            p.add(l.start, l.end, text.into_bytes());
        }
        p.apply(&self.raw)
    }
    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        match self.leaves[leaf].kind {
            Kind::Int(lo, hi) => int_in(v, lo.into(), hi.into(), "This value").map(|_| ()),
            Kind::Float(lo, hi) => match v.as_f64() {
                Some(f) if f.is_finite() && f >= lo && f <= hi => Ok(()),
                Some(_) => Err(format!("must be between {lo} and {hi}")),
                None => Err("expected a number".into()),
            },
        }
    }
    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

fn block(lines: &[(usize, &str)], i: &mut usize, depth: usize) -> Option<Vec<(String, Node)>> {
    if depth > 40 {
        return None;
    }
    let mut out = Vec::new();
    let mut unnamed = 0;
    while let Some(&(at, line)) = lines.get(*i) {
        *i += 1;
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t == "}" || t == "}," {
            if depth == 0 {
                return None;
            }
            return Some(out);
        }
        if let Some(head) = t.strip_suffix('{') {
            let key = head.trim().trim_end_matches('=').trim();
            let key = if key.is_empty() {
                unnamed += 1;
                format!("block {unnamed}")
            } else {
                key.to_string()
            };
            out.push((key, Node::Block(block(lines, i, depth + 1)?)));
            continue;
        }
        let (key, rest) = t.split_once(" = ")?;
        let lead = line.len() - line.trim_start().len();
        let vstart = at + lead + key.len() + 3;
        let value = rest.trim_end().trim_end_matches(',');
        out.push((key.to_string(), Node::Scalar(vstart, vstart + value.len())));
    }
    // Only the whole file may end without a closing brace.
    (depth == 0).then_some(out)
}

/// What may be edited, by the names on the way down to the value, and its limits.
fn editable(chain: &[&str], key: &str) -> Option<Kind> {
    let parent = chain.last().copied().unwrap_or("");
    match (parent, key) {
        ("MOB", "health") => Some(Kind::Int(1, 1_000_000)),
        ("MOB", "mana") => Some(Kind::Float(0.0, 1_000_000.0)),
        ("ITEM", "amount") => Some(Kind::Int(1, 9999)),
        _ => None,
    }
}

struct Ctx<'a> {
    text: &'a str,
    leaves: Vec<Leaf>,
    editable: HashMap<String, usize>,
}

fn scalar(text: &str) -> Value {
    crate::tree::text_to_value(text)
}

fn emit(cx: &mut Ctx, nodes: &[(String, Node)], ptr: &str, chain: &mut Vec<String>) -> Value {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (k, _) in nodes {
        *counts.entry(k.as_str()).or_default() += 1;
    }
    let mut map = Map::new();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut lists: HashMap<&str, Vec<Value>> = HashMap::new();
    for (k, n) in nodes {
        let many = counts[k.as_str()] > 1 || k == "ITEM";
        let idx = *seen.entry(k.as_str()).and_modify(|x| *x += 1).or_insert(0);
        let here = if many { format!("{}/{idx}", child(ptr, k)) } else { child(ptr, k) };
        chain.push(k.clone());
        let v = match n {
            Node::Block(inner) => emit(cx, inner, &here, chain),
            Node::Scalar(s, e) => {
                let v = scalar(&cx.text[*s..*e]);
                let parent: Vec<&str> = chain[..chain.len() - 1].iter().map(String::as_str).collect();
                if let (Some(kind), true) = (editable(&parent, k), v.is_number()) {
                    let whole = v.as_i64().is_some();
                    if matches!(kind, Kind::Int(..)) == whole {
                        cx.editable.insert(here.clone(), cx.leaves.len());
                        cx.leaves.push(Leaf { start: *s, end: *e, kind });
                    }
                }
                v
            }
        };
        chain.pop();
        if many {
            lists.entry(k.as_str()).or_default().push(v);
        } else {
            map.insert(k.clone(), v);
        }
    }
    for (k, v) in lists {
        map.insert(k.to_string(), Value::Array(v));
    }
    Value::Object(map)
}

pub fn looks(d: &[u8]) -> bool {
    d.starts_with(b"PLAYER = {") && d[..d.len().min(2000)].windows(5).any(|w| w == b"MOB =")
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let text = std::str::from_utf8(d).map_err(|_| "not a Necesse player file".to_string())?;
    let mut lines = Vec::new();
    let mut at = 0;
    for l in text.split('\n') {
        lines.push((at, l.trim_end_matches('\r')));
        at += l.len() + 1;
    }
    let mut i = 0;
    let nodes = block(&lines, &mut i, 0).ok_or("not a Necesse player file")?;
    // The whole file is the one PLAYER block; nothing but blank lines may follow.
    if lines[i..].iter().any(|(_, l)| !l.trim().is_empty()) || !matches!(nodes.as_slice(), [(k, Node::Block(_))] if k == "PLAYER") {
        return Err("not a Necesse player file".into());
    }
    let mut cx = Ctx { text, leaves: Vec::new(), editable: HashMap::new() };
    let view = emit(&mut cx, &nodes, "", &mut Vec::new());
    Ok(TreeDoc::new(view, cx.editable, KIND, Box::new(NecesseBackend { raw: d.to_vec(), leaves: cx.leaves })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        "PLAYER = {\n\tname = Player,\n\tcharacterUniqueID = 12,\n\tMOB = {\n\t\tmaxhealth = 100,\n\t\thealth = 302,\n\t\tmana = 300.0,\n\t\tBUFFS = {\n\t\t},\n\t\tINVENTORY = {\n\t\t\tMAIN = {\n\t\t\t\tsize = 50,\n\t\t\t\tITEM = {\n\t\t\t\t\tslot = 0,\n\t\t\t\t\tstringID = torch,\n\t\t\t\t\tamount = 100\n\t\t\t\t},\n\t\t\t\tITEM = {\n\t\t\t\t\tslot = 3,\n\t\t\t\t\tstringID = carp,\n\t\t\t\t\tamount = 3,\n\t\t\t\t\tGNDData = {\n\t\t\t\t\t\tspoilModifier = {\n\t\t\t\t\t\t\tgndType = float,\n\t\t\t\t\t\t\tvalue = 1.0\n\t\t\t\t\t\t}\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t},\n\ttags = [a, b]\n}\n".as_bytes().to_vec()
    }

    #[test]
    fn reads_and_round_trips() {
        let d = sample();
        assert!(looks(&d));
        let t = parse(&d).unwrap();
        assert_eq!(t.view.pointer("/PLAYER/MOB/health").unwrap(), 302);
        assert_eq!(t.view.pointer("/PLAYER/MOB/mana").unwrap(), 300.0);
        assert_eq!(t.view.pointer("/PLAYER/MOB/INVENTORY/MAIN/ITEM/1/stringID").unwrap(), "carp");
        assert_eq!(t.to_bytes().unwrap(), d);
    }

    #[test]
    fn edits_replace_only_that_value() {
        let d = sample();
        let mut t = parse(&d).unwrap();
        t.set("/PLAYER/MOB/health", serde_json::json!(5000)).unwrap();
        t.set("/PLAYER/MOB/mana", serde_json::json!(450.5)).unwrap();
        t.set("/PLAYER/MOB/INVENTORY/MAIN/ITEM/0/amount", serde_json::json!(7)).unwrap();
        assert!(t.set("/PLAYER/MOB/INVENTORY/MAIN/ITEM/0/amount", serde_json::json!(0)).is_err());
        let out = String::from_utf8(t.to_bytes().unwrap()).unwrap();
        let want = String::from_utf8(d).unwrap().replace("health = 302", "health = 5000").replace("mana = 300.0", "mana = 450.5").replace("amount = 100", "amount = 7");
        assert_eq!(out, want);
    }

    #[test]
    fn rejects_other_files() {
        assert!(!looks(b"WORLD = {\n}\n"));
        assert!(parse(b"PLAYER = {\n\tMOB = {\n").is_err());
    }
}
