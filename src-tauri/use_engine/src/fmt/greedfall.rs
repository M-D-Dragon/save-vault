//! GreedFall `.fsav` saves: a 168-byte header (the game version, the area, the player's tag,
//! and at offset 160 the packed size of the first block) kept as it is, a gzip stream holding
//! the world (a big-endian PSSG database written by the Spiders engine), and a second gzip
//! stream with the preview, also kept.
//!
//! The PSSG database lists its node and attribute names first, then nodes as `id, size,
//! attribute-block size, attributes (id, size, bytes)`, then the children (or, for a leaf,
//! its value). The party and every companion are `ACTOR` nodes: the player is `pla_hero_*`,
//! the shared state `GameState` (its `Inventory` holds the gold as the item `item_gold`),
//! and a character's `ExperienceController` holds the experience and attribute levels as
//! named leaf values. Every value edited here has a fixed size, so nothing moves.
//! Layout and names found by reading public saves; not yet tried in the game.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Arc;

pub const KIND: &str = "GreedFall save";

const GZ: usize = 168;
const LEN_AT: usize = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    head: Arc<Vec<u8>>,
    tail: Arc<Vec<u8>>,
    original: Arc<Vec<u8>>,
    file: Arc<Vec<u8>>,
}

fn be32(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

pub fn maybe(d: &[u8]) -> bool {
    d.len() > GZ + 20 && d.starts_with(&[0xab, 0xcd, 0x00, 0x0a]) && d[GZ..GZ + 3] == [0x1f, 0x8b, 8]
}

pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
    if !maybe(d) {
        return None;
    }
    let end = GZ.checked_add(be32(d, LEN_AT)?)?;
    if end > d.len() {
        return None;
    }
    let mut inner = Vec::new();
    GzDecoder::new(&d[GZ..end]).take(1 << 29).read_to_end(&mut inner).ok()?;
    if !looks(&inner) {
        return None;
    }
    Some((Packed { head: Arc::new(d[..GZ].to_vec()), tail: Arc::new(d[end..].to_vec()), original: Arc::new(inner.clone()), file: Arc::new(d.to_vec()) }, inner))
}

pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
    if data == p.original.as_slice() {
        return Ok((*p.file).clone());
    }
    let mut z = GzEncoder::new(Vec::new(), Compression::default());
    z.write_all(data).map_err(|e| e.to_string())?;
    let gz = z.finish().map_err(|e| e.to_string())?;
    let mut out = p.head.to_vec();
    out[LEN_AT..LEN_AT + 4].copy_from_slice(&(gz.len() as u32).to_be_bytes());
    out.extend(gz);
    out.extend(p.tail.iter());
    Ok(out)
}

/// The unpacked world: a PSSG database that lists a `GAMEACTOR` node type.
pub fn looks(d: &[u8]) -> bool {
    d.len() > 4096 && d.starts_with(b"PSSG") && super::find_bytes(&d[..d.len().min(512)], b"GAMEACTOR").is_some()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Node {
    id: u32,
    at: usize,
    attrs_end: usize,
    end: usize,
}

struct Pssg<'a> {
    d: &'a [u8],
    nodes: HashMap<u32, &'a str>,
    attrs: HashMap<u32, &'a str>,
    first: usize,
}

impl<'a> Pssg<'a> {
    fn open(d: &'a [u8]) -> Option<Self> {
        let n_nodes = be32(d, 12)?;
        if n_nodes > 4096 {
            return None;
        }
        let (mut nodes, mut attrs) = (HashMap::new(), HashMap::new());
        let mut p = 16;
        let name = |p: usize| -> Option<(&'a str, usize)> {
            let n = be32(d, p + 4)?;
            Some((std::str::from_utf8(d.get(p + 8..p + 8 + n)?).ok()?, p + 8 + n))
        };
        for _ in 0..n_nodes {
            let id = be32(d, p)? as u32;
            let (nm, q) = name(p)?;
            nodes.insert(id, nm);
            let ac = be32(d, q)?;
            p = q + 4;
            for _ in 0..ac.min(4096) {
                let aid = be32(d, p)? as u32;
                let (an, q) = name(p)?;
                attrs.insert(aid, an);
                p = q;
            }
        }
        Some(Self { d, nodes, attrs, first: p })
    }

    fn node(&self, at: usize, limit: usize) -> Option<Node> {
        let id = be32(self.d, at)? as u32;
        let size = be32(self.d, at + 4)?;
        let ah = be32(self.d, at + 8)?;
        let end = (at + 8).checked_add(size)?;
        let attrs_end = (at + 12).checked_add(ah)?;
        if !self.nodes.contains_key(&id) || end > limit || attrs_end > end {
            return None;
        }
        Some(Node { id, at, attrs_end, end })
    }

    fn kids(&self, n: Node) -> Vec<Node> {
        let mut out = vec![];
        let mut p = n.attrs_end;
        while p + 12 <= n.end {
            let Some(k) = self.node(p, n.end) else { break };
            out.push(k);
            p = k.end;
        }
        out
    }

    fn name(&self, n: Node) -> &str {
        self.nodes.get(&n.id).copied().unwrap_or("")
    }

    /// An attribute's bytes (e.g. `Name`, `id`, `Value`).
    fn attr(&self, n: Node, want: &str) -> Option<&'a [u8]> {
        let mut p = n.at + 12;
        while p + 8 <= n.attrs_end {
            let aid = be32(self.d, p)? as u32;
            let size = be32(self.d, p + 4)?;
            let v = self.d.get(p + 8..p + 8 + size)?;
            if self.attrs.get(&aid).copied() == Some(want) {
                return Some(v);
            }
            p += 8 + size;
        }
        None
    }

    /// A string attribute: a length, then the text.
    fn text(&self, n: Node, want: &str) -> Option<String> {
        let v = self.attr(n, want)?;
        let len = u32::from_be_bytes(v.get(..4)?.try_into().ok()?) as usize;
        let s = v.get(4..4 + len.min(v.len() - 4))?;
        Some(String::from_utf8_lossy(s).trim_end_matches('\0').to_string())
    }
}

/// A leaf's value position and type (`UnsignedInt`, `Int`, `Float`), by its `Name`.
type Leaves = Vec<(String, &'static str, usize)>;

fn leaves(p: &Pssg, parent: Node) -> (Leaves, Vec<(String, Node)>) {
    let mut out = vec![];
    let mut strings = vec![];
    for k in p.kids(parent) {
        let Some(name) = p.text(k, "Name") else { continue };
        let ty = match p.name(k) {
            "UnsignedInt" => "u",
            "Int" => "i",
            "Float" => "f",
            "String" => {
                strings.push((name, k));
                continue;
            }
            _ => continue,
        };
        if k.end >= k.attrs_end + 4 {
            out.push((name, ty, k.attrs_end));
        }
    }
    (out, strings)
}

fn kind_of(ty: &str) -> Kind {
    match ty {
        "u" => Kind::U32,
        "i" => Kind::I32,
        _ => Kind::F32,
    }
}

/// "hum_comp_constantin" → "Constantin"; "huf_comp_aphra" → "Aphra".
fn companion_name(id: &str) -> String {
    let s = id.split("_comp_").nth(1).unwrap_or(id);
    let s = s.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s,
    }
}

/// "ing_resin_red" → "Ing resin red".
fn pretty_item(id: &str) -> String {
    let base = id.split('#').next().unwrap_or(id).replace('_', " ");
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => base,
    }
}

const ATTRIBUTES: [(&str, &str); 6] = [("UsedStrength", "Strength"), ("UsedEndurance", "Endurance"), ("UsedAgility", "Agility"), ("UsedMind", "Mind"), ("UsedIntellect", "Intellect"), ("UsedWillpower", "Willpower")];

/// One character's experience, attribute levels and skill points.
fn character(p: &Pssg, b: &mut Builder, base: &[&str], actor: Node) -> bool {
    for comp in p.kids(actor) {
        if p.name(comp) != "GAMECOMPONENT" || !p.text(comp, "id").is_some_and(|i| i.starts_with("ExperienceController")) {
            continue;
        }
        let Some(dll) = p.kids(comp).into_iter().find(|k| p.name(*k) == "GAMECOMPONENTDLL") else { continue };
        let (lv, _) = leaves(p, dll);
        let find = |n: &str| lv.iter().find(|l| l.0 == n).map(|l| (l.2, kind_of(l.1)));
        let path = |k: &str| -> Vec<String> { base.iter().map(|s| s.to_string()).chain(std::iter::once(k.to_string())).collect() };
        let put = |b: &mut Builder, k: &str, at: usize, kind: Kind, lo: i64, hi: i64| {
            let pp = path(k);
            let pp: Vec<&str> = pp.iter().map(String::as_str).collect();
            b.ranged(&pp, at, kind, lo, hi);
        };
        if let Some((at, _)) = find("Experience") {
            let whole = super::fields::read(p.d, at, Kind::F32, true).and_then(|v| v.as_f64()).is_some_and(|v| v.fract() == 0.0 && v.abs() < 16_777_216.0);
            put(b, "Experience", at, if whole { Kind::F32Int } else { Kind::F32 }, 0, 100_000_000);
        }
        for (field, label) in ATTRIBUTES {
            if let Some((at, kind)) = find(field) {
                put(b, label, at, kind, 0, 5);
            }
        }
        if let Some((at, kind)) = find("ExtraSkillPoints") {
            put(b, "Skill points", at, kind, 0, 999);
        }
        if let Some((at, kind)) = find("UsedSkillPoints") {
            if let Some(v) = super::fields::read(p.d, at, kind, true) {
                let pp = path("Skill points spent");
                let pp: Vec<&str> = pp.iter().map(String::as_str).collect();
                b.info(&pp, v);
            }
        }
        return true;
    }
    false
}

/// The (item id, count position) pairs of an `Inventory` component.
fn inventory(p: &Pssg, actor: Node) -> Vec<(String, usize)> {
    let mut out = vec![];
    for comp in p.kids(actor) {
        if p.name(comp) != "GAMECOMPONENT" || !p.text(comp, "id").is_some_and(|i| i.starts_with("Inventory")) {
            continue;
        }
        let Some(dll) = p.kids(comp).into_iter().find(|k| p.name(*k) == "GAMECOMPONENTDLL") else { continue };
        let mut cur: Option<String> = None;
        for k in p.kids(dll) {
            match (p.name(k), p.text(k, "Name").as_deref()) {
                ("String", Some("ItemId")) => cur = p.text(k, "Value"),
                ("Int", Some("Count")) if k.end >= k.attrs_end + 4 => {
                    if let Some(id) = cur.take().filter(|s| !s.is_empty()) {
                        out.push((id, k.attrs_end));
                    }
                }
                _ => {}
            }
        }
        break;
    }
    out
}

fn items(b: &mut Builder, section: &str, list: &[(String, usize)], hi: i64) {
    let width = list.len().to_string().len().max(2);
    for (i, (id, at)) in list.iter().enumerate() {
        let key = format!("{:0width$} {}", i + 1, pretty_item(id));
        if id == "item_gold" {
            continue;
        }
        b.ranged(&[section, &key], *at, Kind::I32, 0, hi);
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a GreedFall save".into());
    }
    let p = Pssg::open(d).ok_or("unreadable PSSG header")?;
    let top = p.node(p.first, d.len()).ok_or("no database")?;
    let mut b = Builder::new(d);
    b.big_endian = true;
    let actors: Vec<Node> = p
        .kids(top)
        .into_iter()
        .filter(|n| p.name(*n) == "LIBRARY" && p.text(*n, "type").as_deref() == Some("ACTOR"))
        .flat_map(|l| p.kids(l))
        .collect();
    let id_of = |n: Node| p.text(n, "id").unwrap_or_default();
    let player = actors.iter().copied().find(|n| id_of(*n).starts_with("pla_hero")).ok_or("no player in this save")?;
    let state = actors.iter().copied().find(|n| id_of(*n) == "GameState");

    if let Some(g) = state.and_then(|s| p.kids(s).into_iter().find(|k| p.name(*k) == "GAMEACTOR")) {
        let (lv, strings) = leaves(&p, g);
        if let Some((_, k)) = strings.iter().find(|s| s.0 == "LevelName") {
            if let Some(a) = p.text(*k, "Value") {
                b.info(&["Party", "Area"], a.trim_end_matches(".sle").to_string());
            }
        }
        if let Some(l) = lv.iter().find(|l| l.0 == "PlayTimeInSeconds") {
            if let Some(v) = super::fields::read(d, l.2, Kind::F32, true).and_then(|v| v.as_f64()) {
                let s = v.max(0.0) as u64;
                b.info(&["Party", "Play time"], format!("{}h {:02}m", s / 3600, s / 60 % 60));
            }
        }
    }
    let party = state.map(|s| inventory(&p, s)).unwrap_or_default();
    if let Some((_, at)) = party.iter().find(|(id, _)| id == "item_gold") {
        b.ranged(&["Party", "Gold"], *at, Kind::I32, 0, i32::MAX as i64);
    }

    if !character(&p, &mut b, &["Player"], player) {
        return Err("no experience record for the player".into());
    }
    let mut used: Vec<String> = vec![];
    for a in &actors {
        let id = id_of(*a);
        if *a == player || !id.contains("_comp_") {
            continue;
        }
        let base = companion_name(&id);
        let mut key = base.clone();
        let mut k = 2;
        while used.contains(&key) {
            key = format!("{base} ({k})");
            k += 1;
        }
        if character(&p, &mut b, &["Companions", &key], *a) {
            used.push(key);
        }
    }
    items(&mut b, "Party inventory", &party, 99_999);
    items(&mut b, "Inventory", &inventory(&p, player), 99_999);
    Ok(b.finish(KIND, Checksum::None))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn w(d: &mut Vec<u8>, v: u32) {
        d.extend(v.to_be_bytes());
    }

    fn text(d: &mut Vec<u8>, s: &str) {
        w(d, s.len() as u32);
        d.extend(s.as_bytes());
    }

    /// A node: id, size, attribute-block size, attributes (id, text), value bytes, children.
    fn node(id: u32, attrs: &[(u32, Vec<u8>)], value: &[u8], kids: &[Vec<u8>]) -> Vec<u8> {
        let mut a = vec![];
        for (i, v) in attrs {
            w(&mut a, *i);
            w(&mut a, v.len() as u32);
            a.extend(v);
        }
        let mut body = a.clone();
        body.extend(value);
        for k in kids {
            body.extend(k);
        }
        let mut d = vec![];
        w(&mut d, id);
        w(&mut d, body.len() as u32 + 4);
        w(&mut d, a.len() as u32);
        d.extend(body);
        d
    }

    fn s(v: &str) -> Vec<u8> {
        let mut d = vec![];
        text(&mut d, v);
        d
    }

    // Node ids.
    const DB: u32 = 1;
    const LIB: u32 = 2;
    const ACTOR: u32 = 3;
    const GACTOR: u32 = 4;
    const COMP: u32 = 5;
    const DLL: u32 = 6;
    const UINT: u32 = 7;
    const INT: u32 = 8;
    const FLT: u32 = 9;
    const STR: u32 = 10;
    // Attribute ids.
    const TYPE: u32 = 1;
    const ID: u32 = 2;
    const NAME: u32 = 3;
    const VALUE: u32 = 4;

    fn leaf(kind: u32, name: &str, v: [u8; 4]) -> Vec<u8> {
        node(kind, &[(NAME, s(name))], &v, &[])
    }

    fn component(id: &str, kids: &[Vec<u8>]) -> Vec<u8> {
        node(COMP, &[(ID, s(id))], &[], &[node(DLL, &[], &[], kids)])
    }

    fn experience(xp: f32, attr: u32) -> Vec<Vec<u8>> {
        let mut v = vec![leaf(FLT, "Experience", xp.to_be_bytes())];
        for (f, _) in ATTRIBUTES {
            v.push(leaf(UINT, f, attr.to_be_bytes()));
        }
        v.push(leaf(UINT, "UsedSkillPoints", 9u32.to_be_bytes()));
        v.push(leaf(UINT, "ExtraSkillPoints", 2u32.to_be_bytes()));
        v
    }

    fn item(id: &str, n: i32) -> Vec<Vec<u8>> {
        vec![node(STR, &[(NAME, s("ItemId")), (VALUE, s(id))], &[], &[]), leaf(UINT, "IsNew", [0; 4]), leaf(INT, "OwnerId", (-1i32).to_be_bytes()), leaf(INT, "Count", n.to_be_bytes())]
    }

    /// A synthetic world: the player, one companion and the shared state with gold and a resin stack.
    pub fn sample() -> Vec<u8> {
        let mut d = b"PSSG".to_vec();
        w(&mut d, 0);
        w(&mut d, 4);
        w(&mut d, 10);
        for (id, name, attrs) in [
            (DB, "PSSGDATABASE", vec![]),
            (LIB, "LIBRARY", vec![(TYPE, "type")]),
            (ACTOR, "ACTOR", vec![(ID, "id")]),
            (GACTOR, "GAMEACTOR", vec![]),
            (COMP, "GAMECOMPONENT", vec![(ID, "id")]),
            (DLL, "GAMECOMPONENTDLL", vec![]),
            (UINT, "UnsignedInt", vec![(NAME, "Name")]),
            (INT, "Int", vec![(NAME, "Name")]),
            (FLT, "Float", vec![(NAME, "Name")]),
            (STR, "String", vec![(NAME, "Name"), (VALUE, "Value")]),
        ] {
            w(&mut d, id);
            text(&mut d, name);
            w(&mut d, attrs.len() as u32);
            for (i, n) in attrs {
                w(&mut d, i);
                text(&mut d, n);
            }
        }
        let mut player = vec![node(GACTOR, &[], &[], &[])];
        player.push(component("ExperienceController_(pla_hero_m(PlayerGameState))", &experience(1000.5, 3)));
        let mut pinv = item("wea_1hs_14c", 1);
        pinv.extend(item("jun_mob_scale", 4));
        player.push(component("Inventory_(pla_hero_m(PlayerGameState))", &pinv));
        let comp = vec![component("ExperienceController_(hum_comp_constantin(CompanionGameState))", &experience(1000.0, 2))];
        let mut sinv = item("item_gold", 500);
        sinv.extend(item("ing_resin_red", 12));
        let state = vec![node(GACTOR, &[], &[], &[leaf(FLT, "PlayTimeInSeconds", 7260f32.to_be_bytes()), node(STR, &[(NAME, s("LevelName")), (VALUE, s("lvl_02_south_city.sle"))], &[], &[])]), component("Inventory_(GameState(GameState))", &sinv)];
        let actors = vec![node(ACTOR, &[(ID, s("pla_hero_m"))], &[], &player), node(ACTOR, &[(ID, s("hum_comp_constantin"))], &[], &comp), node(ACTOR, &[(ID, s("GameState"))], &[], &state)];
        let lib = node(LIB, &[(TYPE, s("ACTOR"))], &[], &actors);
        d.extend(node(DB, &[], &[], &[lib]));
        // Padding so the file passes the size check of `looks`.
        d.extend(vec![0u8; 4096]);
        d
    }

    #[test]
    fn reads_and_edits_in_place() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        let v = &doc.view;
        assert_eq!(v.pointer("/Party/Gold"), Some(&500.into()));
        assert_eq!(v.pointer("/Party/Area"), Some(&"lvl_02_south_city".into()));
        assert_eq!(v.pointer("/Party/Play time"), Some(&"2h 01m".into()));
        assert_eq!(v.pointer("/Player/Experience").and_then(|x| x.as_f64()), Some(1000.5));
        assert_eq!(v.pointer("/Player/Strength"), Some(&3.into()));
        assert_eq!(v.pointer("/Companions/Constantin/Willpower"), Some(&2.into()));
        assert_eq!(v.pointer("/Player/Skill points"), Some(&2.into()));
        assert_eq!(v.pointer("/Player/Skill points spent"), Some(&9.into()));
        assert_eq!(v.pointer("/Party inventory/02 Ing resin red"), Some(&12.into()));
        assert_eq!(v.pointer("/Inventory/02 Jun mob scale"), Some(&4.into()));
        doc.set("/Party/Gold", 999_999.into()).unwrap();
        doc.set("/Player/Agility", 5.into()).unwrap();
        assert!(doc.set("/Player/Agility", 6.into()).is_err());
        doc.set("/Party inventory/02 Ing resin red", 99.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Party/Gold"), Some(&999_999.into()));
        assert_eq!(again.view.pointer("/Player/Agility"), Some(&5.into()));
        assert_eq!(again.view.pointer("/Party inventory/02 Ing resin red"), Some(&99.into()));
        assert_eq!(again.view.pointer("/Player/Experience").and_then(|x| x.as_f64()), Some(1000.5));
    }

    #[test]
    fn the_header_and_preview_are_kept() {
        let inner = sample();
        let mut f = vec![0u8; GZ];
        f[..4].copy_from_slice(&[0xab, 0xcd, 0x00, 0x0a]);
        let mut z = GzEncoder::new(Vec::new(), Compression::fast());
        z.write_all(&inner).unwrap();
        let gz = z.finish().unwrap();
        f[LEN_AT..LEN_AT + 4].copy_from_slice(&(gz.len() as u32).to_be_bytes());
        f.extend(&gz);
        f.extend([0x1f, 0x8b, 8, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
        let (p, got) = open(&f).unwrap();
        assert_eq!(got, inner);
        assert_eq!(close(&p, &got).unwrap(), f);
        let mut changed = got.clone();
        let at = changed.len() - 5000;
        changed[at] = 1;
        let out = close(&p, &changed).unwrap();
        assert_eq!(&out[..LEN_AT], &f[..LEN_AT]);
        assert!(out.ends_with(&[0x1f, 0x8b, 8, 0, 1, 2, 3, 4, 5, 6, 7, 8]));
        assert_eq!(open(&out).unwrap().1, changed);
        assert!(open(&[0u8; 400]).is_none());
    }

    /// Research aid: GREEDFALL_SAVES = `.fsav` files separated by `|`. Each must open through
    /// the full chain, write back byte for byte, and take edits that read back.
    #[test]
    #[ignore]
    fn real_saves() {
        for path in std::env::var("GREEDFALL_SAVES").unwrap().split('|').filter(|s| !s.is_empty()) {
            let raw = std::fs::read(path).unwrap();
            let dec = crate::formats::decode(&raw);
            assert!(matches!(dec.layers.first(), Some(crate::formats::Layer::GreedFall(_))), "{path}");
            assert_eq!(crate::formats::encode(&dec.layers, &dec.content).unwrap(), raw, "round trip {path}");
            let crate::formats::Content::Tree(mut t) = dec.content.clone() else { panic!("not a tree") };
            println!("{path}\n{}", serde_json::to_string_pretty(&t.view).unwrap().lines().take(60).collect::<Vec<_>>().join("\n"));
            let gold = t.view["Party"]["Gold"].as_i64().unwrap();
            t.set("/Party/Gold", (gold + 1).into()).unwrap();
            t.set("/Player/Strength", 4.into()).unwrap();
            let content = crate::formats::Content::Tree(t);
            let out = crate::formats::encode(&dec.layers, &content).unwrap();
            let again = crate::formats::decode(&out);
            let crate::formats::Content::Tree(t2) = again.content else { panic!("not a tree") };
            assert_eq!(t2.view["Party"]["Gold"].as_i64().unwrap(), gold + 1);
            assert_eq!(t2.view["Player"]["Strength"].as_i64().unwrap(), 4);
        }
    }
}
