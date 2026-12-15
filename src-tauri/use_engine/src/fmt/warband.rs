//! Mount & Blade: Warband saves (`sg00.sav` … `sg08.sav`): one plain little-endian record
//! stream, starting `WRDR`. The layout (header, game state, quests, sites, factions, parties,
//! the player party's extra stack data, map events, troops, item kinds) follows the record
//! list of int19h/warbend (MIT), itself taken from the M&B modding wiki's Savegame page.
//! Every list carries its own count, so the whole file is walked and must end exactly where
//! the last record does, or the save isn't opened.
//!
//! One part needs the troops before they are read: the player party's extra data has an
//! entry only for stacks of regular (non-hero) troops. The reader tries each number of hero
//! stacks at the top of the party (heroes are listed first) and keeps the one where the
//! file then ends exactly and the troops' own hero flags agree.
//!
//! The screen edits fixed-size numbers in place: the player's and the party heroes' gold,
//! experience, unspent points, attributes, weapon proficiencies and skills (4 bits each).

use crate::tree::{int_in, round_f32, Backend, Patches, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const KIND: &str = "Mount & Blade: Warband save";

const TF_HERO: u64 = 0x10;

const ATTRS: [&str; 4] = ["Strength", "Agility", "Intelligence", "Charisma"];
const PROFS: [&str; 7] = ["One-handed weapons", "Two-handed weapons", "Polearms", "Archery", "Crossbows", "Throwing", "Firearms"];
/// The Native module's 24 skills by their slot (the other slots are reserved and stay as they are).
const SKILLS: [(usize, &str); 24] = [
    (0, "Trade"),
    (1, "Leadership"),
    (2, "Prisoner Management"),
    (7, "Persuasion"),
    (8, "Engineer"),
    (9, "First Aid"),
    (10, "Surgery"),
    (11, "Wound Treatment"),
    (12, "Inventory Management"),
    (13, "Spotting"),
    (14, "Path-finding"),
    (15, "Tactics"),
    (16, "Tracking"),
    (17, "Trainer"),
    (22, "Looting"),
    (23, "Horse Archery"),
    (24, "Riding"),
    (25, "Athletics"),
    (26, "Shield"),
    (27, "Weapon Master"),
    (33, "Power Draw"),
    (34, "Power Throw"),
    (35, "Power Strike"),
    (36, "Ironflesh"),
];
/// Native's sixteen companions, troops 194 to 209 (named only when those troops look like them).
const COMPANIONS: [&str; 16] = [
    "Borcha", "Marnid", "Ymira", "Rolf", "Baheshtur", "Firentis", "Deshavi", "Matheld", "Alayen", "Bunduk", "Katrina", "Lezalit", "Artimenner", "Jeremus", "Nizar", "Klethi",
];
const FIRST_COMPANION: usize = 194;

struct Cur<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Cur<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.d.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(s)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    /// A count that must fit what is left of the file at `each` bytes per entry at least.
    fn count(&mut self, each: usize) -> Option<usize> {
        let n = usize::try_from(self.i32()?).ok()?;
        (n.saturating_mul(each.max(1)) <= self.d.len() - self.p).then_some(n)
    }
    fn text(&mut self) -> Option<String> {
        let n = self.count(1)?;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn skip_text(&mut self) -> Option<()> {
        let n = self.count(1)?;
        self.skip(n)
    }
    fn notes(&mut self) -> Option<()> {
        for _ in 0..16 {
            self.skip_text()?;
            self.skip(4 + 4 + 1)?;
        }
        Some(())
    }
    fn slots(&mut self) -> Option<()> {
        let n = self.count(8)?;
        self.skip(8 * n)
    }
}

struct Troop {
    flags: u64,
    /// Offset of the four attributes; the proficiencies and skills follow.
    attrs: usize,
    /// Offset of skill points, attribute points, proficiency points, level.
    points: usize,
    /// Offset of gold, experience, health (heroes only).
    gold: Option<usize>,
    name: Option<String>,
}

struct Save {
    version: i32,
    name: String,
    player: String,
    /// Troop ids of the player party's stacks.
    party: Vec<i32>,
    troops: Vec<Troop>,
}

fn header(c: &mut Cur) -> Option<(i32, String, String)> {
    if c.take(4)? != b"WRDR" {
        return None;
    }
    let version = c.i32()?;
    if !(1000..2000).contains(&version) {
        return None;
    }
    c.skip(4)?;
    let name = c.text()?;
    let player = c.text()?;
    c.skip(4 + 4)?;
    Some((version, name, player))
}

pub fn looks(d: &[u8]) -> bool {
    d.len() > 4096 && header(&mut Cur { d, p: 0 }).is_some()
}

/// Walks the whole save, taking the first `heroes` stacks of the player party as heroes.
fn walk(d: &[u8], heroes: usize) -> Option<Save> {
    let mut c = Cur { d, p: 0 };
    let (version, name, player) = header(&mut c)?;
    c.skip(8 + 4 + 4)?;
    if version > 1136 {
        c.skip(20)?;
    }
    c.skip(8 + 6 * 4 + 4 * 4)?;
    c.skip_text()?;
    c.skip(1 + 10 * 4)?;
    c.skip_text()?;
    c.skip(6 * 4 + 8 + 4 + 3 * 4)?;
    for _ in 0..9 {
        c.skip_text()?;
    }
    let n = c.count(8)?; // global variables
    c.skip(8 * n)?;
    let n = c.count(28)?; // triggers
    c.skip(28 * n)?;
    let n = c.count(8)?; // simple triggers
    c.skip(8 * n)?;
    for _ in 0..c.count(16)? {
        // quests
        c.skip(16)?;
        for _ in 0..3 {
            c.skip_text()?;
        }
        c.notes()?;
        c.slots()?;
    }
    for _ in 0..c.count(16)? {
        c.notes()?; // info pages
    }
    for _ in 0..c.count(4)? {
        c.slots()?; // sites
    }
    let factions = c.count(4)?;
    for _ in 0..factions {
        c.slots()?;
        c.skip(4 * factions)?;
        c.skip_text()?;
        c.skip(1 + 4 + 4)?;
        c.notes()?;
    }
    let n = c.count(24)?; // map tracks
    c.skip(24 * n)?;
    for _ in 0..c.count(16)? {
        c.skip(12)?; // party templates
        c.slots()?;
    }
    let parties = c.count(4)?;
    c.skip(4)?;
    let mut party = None;
    for i in 0..parties {
        if c.i32()? == 0 {
            if i == 0 {
                return None;
            }
            continue;
        }
        c.skip(8)?;
        c.skip_text()?;
        c.skip_text()?;
        c.skip(8 + 8 * 4 + 7 * 4)?;
        let stacks = c.count(16)?;
        let mut ids = Vec::with_capacity(stacks);
        for _ in 0..stacks {
            ids.push(c.i32()?);
            c.skip(12)?;
        }
        c.skip(4 + 1)?;
        c.skip_text()?;
        c.skip(8 * 4)?;
        if (900..1000).contains(&version) || version >= 1020 {
            c.skip(4)?;
        }
        c.skip(8 + 4)?;
        if version > 1136 {
            c.skip(20)?;
        }
        c.skip(4)?;
        if version > 1161 {
            c.skip(4)?;
        }
        c.skip(1)?;
        let n = c.count(4)?;
        c.skip(4 * n)?;
        let n = c.count(4)?;
        c.skip(4 * n)?;
        c.notes()?;
        c.slots()?;
        if i == 0 {
            party = Some(ids);
        }
    }
    let party = party?;
    if heroes > party.len() {
        return None;
    }
    for i in heroes..party.len() {
        c.skip(8 + if i < 32 { 128 } else { 0 })?;
    }
    let events = c.count(4)?;
    c.skip(4)?;
    for _ in 0..events {
        if c.i32()? == 0 {
            continue;
        }
        c.skip(4)?;
        c.skip_text()?;
        c.skip(4 + 6 * 4 + 4 + 4 + 8 + 4)?;
    }
    let n = c.count(64)?;
    let mut troops = Vec::with_capacity(n);
    for _ in 0..n {
        c.slots()?;
        let attrs = c.p;
        c.skip(16 + 28 + 24)?;
        c.notes()?;
        let flags = c.u64()?;
        c.skip(4)?;
        let points = c.p;
        c.skip(16)?;
        let mut t = Troop { flags, attrs, points, gold: None, name: None };
        if flags & TF_HERO != 0 {
            t.gold = Some(c.p);
            c.skip(16 + 96 * 8 + 10 * 8 + 4 * 8)?;
            if c.u8()? != 0 {
                t.name = Some(c.text()?);
                c.skip_text()?;
            }
        }
        c.skip(4)?;
        troops.push(t);
    }
    c.skip(42 * 4)?;
    for _ in 0..c.count(4)? {
        c.slots()?; // item kinds
    }
    c.skip(16 + 16)?;
    (c.p == d.len()).then_some(Save { version, name, player, party, troops })
}

fn read(d: &[u8]) -> Option<Save> {
    // The party has at most a few hundred stacks; a wrong guess fails to end at the file's end.
    (0..=512).find_map(|heroes| {
        let s = walk(d, heroes)?;
        let hero = |id: i32| usize::try_from(id).ok().and_then(|i| s.troops.get(i)).is_some_and(|t| t.flags & TF_HERO != 0);
        let agrees = s.party.iter().enumerate().all(|(i, &id)| hero(id) == (i < heroes));
        agrees.then_some(s)
    })
}

#[derive(Clone, Copy, Debug)]
enum Field {
    Int { at: usize, min: i64, max: i64 },
    Float { at: usize, max: f64 },
    /// A 4-bit skill: byte offset, upper half?
    Nibble { at: usize, high: bool },
}

#[derive(Clone, Debug)]
struct WbBackend {
    raw: Vec<u8>,
    fields: Vec<Field>,
}

impl WbBackend {
    fn checked(&self, leaf: usize, v: &Value) -> Result<Field, String> {
        let f = *self.fields.get(leaf).ok_or("missing value")?;
        match f {
            Field::Int { min, max, .. } => {
                int_in(v, min.into(), max.into(), "this value")?;
            }
            Field::Float { max, .. } => {
                let x = v.as_f64().ok_or("must be a number")?;
                if !(0.0..=max).contains(&x) {
                    return Err(format!("this value must be between 0 and {max}"));
                }
            }
            Field::Nibble { .. } => {
                int_in(v, 0, 10, "a skill")?;
            }
        }
        Ok(f)
    }
}

impl Backend for WbBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        let mut nibbles: HashMap<usize, u8> = HashMap::new();
        for (id, v) in changes {
            match self.checked(*id, v)? {
                Field::Int { at, .. } => p.add(at, at + 4, (int_in(v, 0, u32::MAX.into(), "this value")? as u32).to_le_bytes().to_vec()),
                Field::Float { at, .. } => p.add(at, at + 4, (v.as_f64().unwrap_or(0.0) as f32).to_le_bytes().to_vec()),
                Field::Nibble { at, high } => {
                    let n = int_in(v, 0, 10, "a skill")? as u8;
                    let b = nibbles.entry(at).or_insert(self.raw[at]);
                    *b = if high { (*b & 0x0f) | (n << 4) } else { (*b & 0xf0) | n };
                }
            }
        }
        for (at, b) in nibbles {
            p.add(at, at + 1, vec![b]);
        }
        p.apply(&self.raw)
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        match self.fields.get(leaf) {
            Some(Field::Float { .. }) => round_f32(v),
            _ => v,
        }
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        self.checked(leaf, v).map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

fn i32_at(d: &[u8], p: usize) -> i32 {
    d.get(p..p + 4).and_then(|b| b.try_into().ok()).map_or(0, i32::from_le_bytes)
}

fn f32_at(d: &[u8], p: usize) -> f32 {
    d.get(p..p + 4).and_then(|b| b.try_into().ok()).map_or(0.0, f32::from_le_bytes)
}

/// Do troops 194 to 209 look like Native's companions (heroes, women where Native has them)?
fn native_companions(troops: &[Troop]) -> bool {
    const WOMEN: [usize; 5] = [2, 6, 7, 10, 15];
    troops.len() >= FIRST_COMPANION + 16
        && (0..16).all(|k| {
            let f = troops[FIRST_COMPANION + k].flags;
            f & TF_HERO != 0 && (f & 1 != 0) == WOMEN.contains(&k)
        })
}

struct Builder<'a> {
    d: &'a [u8],
    editable: HashMap<String, usize>,
    fields: Vec<Field>,
}

impl Builder<'_> {
    fn add(&mut self, ptr: String, f: Field) {
        self.editable.insert(ptr, self.fields.len());
        self.fields.push(f);
    }

    fn troop(&mut self, t: &Troop, base: &str, name: &str) -> Value {
        let d = self.d;
        let mut o = Map::new();
        o.insert("Name".into(), json!(name));
        if let Some(g) = t.gold {
            o.insert("Gold".into(), json!(u32::from_le_bytes(d[g..g + 4].try_into().unwrap_or_default())));
            self.add(format!("{base}/Gold"), Field::Int { at: g, min: 0, max: i32::MAX.into() });
            o.insert("Experience".into(), json!(i32_at(d, g + 4)));
            self.add(format!("{base}/Experience"), Field::Int { at: g + 4, min: 0, max: i32::MAX.into() });
        }
        o.insert("Level".into(), json!(i32_at(d, t.points + 12)));
        for (k, what) in ["Skill points", "Attribute points", "Weapon points"].iter().enumerate() {
            o.insert((*what).into(), json!(i32_at(d, t.points + 4 * k)));
            self.add(format!("{base}/{what}"), Field::Int { at: t.points + 4 * k, min: 0, max: 100_000 });
        }
        for (k, a) in ATTRS.iter().enumerate() {
            o.insert((*a).into(), json!(i32_at(d, t.attrs + 4 * k)));
            self.add(format!("{base}/{a}"), Field::Int { at: t.attrs + 4 * k, min: 0, max: 63 });
        }
        let mut prof = Map::new();
        for (k, w) in PROFS.iter().enumerate() {
            let at = t.attrs + 16 + 4 * k;
            prof.insert((*w).into(), crate::tree::f32_value(f32_at(d, at)));
            self.add(format!("{base}/Weapon proficiencies/{w}"), Field::Float { at, max: 1000.0 });
        }
        o.insert("Weapon proficiencies".into(), Value::Object(prof));
        let mut skills = Map::new();
        for (slot, s) in SKILLS {
            let at = t.attrs + 44 + slot / 2;
            let high = slot % 2 == 1;
            let b = d[at];
            skills.insert(s.into(), json!(if high { b >> 4 } else { b & 0x0f }));
            self.add(format!("{base}/Skills/{s}"), Field::Nibble { at, high });
        }
        o.insert("Skills".into(), Value::Object(skills));
        Value::Object(o)
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Mount & Blade: Warband save".into());
    }
    let s = read(d).ok_or("this Warband save's layout isn't one the editor knows (a newer game version or a module that changes the save)")?;
    let player_troop = s.troops.first().filter(|t| t.gold.is_some()).ok_or("the player's character is missing")?;
    let mut b = Builder { d, editable: HashMap::new(), fields: vec![] };
    let mut view = Map::new();
    view.insert("Save name".into(), json!(s.name));
    view.insert("Game version".into(), json!(s.version));
    let player = b.troop(player_troop, "/Player", &s.player);
    view.insert("Player".into(), player);
    let named = native_companions(&s.troops);
    let mut heroes = vec![];
    for &id in s.party.iter().skip(1) {
        let Some(t) = usize::try_from(id).ok().and_then(|i| s.troops.get(i)) else { continue };
        if t.gold.is_none() {
            continue;
        }
        let i = id as usize;
        let name = t.name.clone().unwrap_or_else(|| match i.checked_sub(FIRST_COMPANION) {
            Some(k) if named && k < 16 => COMPANIONS[k].to_string(),
            _ => format!("Troop {i}"),
        });
        let row = b.troop(t, &format!("/Companions/{}", heroes.len()), &name);
        heroes.push(row);
    }
    view.insert("Companions".into(), Value::Array(heroes));
    let backend = WbBackend { raw: d.to_vec(), fields: b.fields };
    Ok(TreeDoc::new(Value::Object(view), b.editable, KIND, Box::new(backend)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    struct W(Vec<u8>);
    impl W {
        fn i(&mut self, v: i32) -> &mut Self {
            self.0.extend_from_slice(&v.to_le_bytes());
            self
        }
        fn z(&mut self, n: usize) -> &mut Self {
            self.0.extend(std::iter::repeat_n(0u8, n));
            self
        }
        fn s(&mut self, t: &str) -> &mut Self {
            self.i(t.len() as i32);
            self.0.extend_from_slice(t.as_bytes());
            self
        }
        fn notes(&mut self) -> &mut Self {
            for _ in 0..16 {
                self.s("").z(9);
            }
            self
        }
        fn slots(&mut self, n: usize) -> &mut Self {
            self.i(n as i32).z(8 * n)
        }
    }

    /// A made-up save (game version 1172) with every list present but short: one quest,
    /// two factions, a player party of the player, one companion and one regular stack, and
    /// 210 troops of which 0 and 194..=209 are heroes.
    pub fn sample() -> Vec<u8> {
        let mut w = W(b"WRDR".to_vec());
        w.i(1172).i(1).s("Player save").s("Player").i(44).z(4);
        w.z(8 + 4 + 4 + 20 + 8 + 24 + 16).s("").z(1 + 40).s("log").z(24 + 8 + 4 + 12);
        for _ in 0..9 {
            w.s("class");
        }
        w.i(2).z(16).i(1).z(28).i(1).z(8);
        w.i(1).z(16).s("t").s("x").s("g").notes().slots(3);
        w.i(1).notes();
        w.i(2).slots(0).slots(1);
        w.i(2);
        for f in ["Commoners", "Player Faction"] {
            w.slots(2).z(8).s(f).z(9).notes();
        }
        w.i(1).z(24);
        w.i(1).z(12).slots(0);
        // Parties: the player's, then an empty entry.
        w.i(2).i(2).i(1).z(8).s("p_main_party").s("Player").z(8 + 32 + 28);
        w.i(3);
        for id in [0, 194, 7] {
            w.i(id).i(1).i(0).i(0);
        }
        w.z(5).s("").z(32).z(4).z(12).z(20).z(4).z(4).z(1).i(0).i(0).notes().slots(1);
        w.i(0);
        // Extra data for the one regular stack (index 2 < 32: with 32 face codes).
        w.z(8 + 128);
        w.i(1).i(1).i(1).i(0).s("battle").z(48);
        w.i(210);
        for t in 0..210usize {
            let hero = t == 0 || (194..210).contains(&t);
            w.slots(1);
            let (a, sk) = if t == 0 { ([12, 9, 6, 7], 0x31u8) } else if t == 195 { ([15, 14, 13, 12], 0x02) } else { ([5, 5, 4, 4], 0) };
            for v in a {
                w.i(v);
            }
            for k in 0..7 {
                w.0.extend_from_slice(&(10.0f32 * (k + 1) as f32).to_le_bytes());
            }
            w.0.push(sk);
            w.z(23).notes();
            let mut flags = if hero { TF_HERO } else { 0 };
            if [196, 200, 201, 204, 209].contains(&t) {
                flags |= 1;
            }
            w.0.extend_from_slice(&flags.to_le_bytes());
            w.z(4).i(2).i(3).i(4).i(if t == 0 { 12 } else { 5 });
            if hero {
                w.i(if t == 0 { 2500 } else { 0 }).i(9000).z(8).z(96 * 8 + 80 + 32).z(1);
            }
            w.z(4);
        }
        w.z(42 * 4).i(2).slots(0).slots(0).z(32);
        w.0
    }

    #[test]
    fn walks_the_whole_save_and_edits_in_place() {
        let raw = sample();
        assert!(looks(&raw));
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        let v = &doc.view;
        assert_eq!(v.pointer("/Player/Name"), Some(&json!("Player")));
        assert_eq!(v.pointer("/Player/Gold"), Some(&json!(2500)));
        assert_eq!(v.pointer("/Player/Level"), Some(&json!(12)));
        assert_eq!(v.pointer("/Player/Strength"), Some(&json!(12)));
        assert_eq!(v.pointer("/Player/Skills/Trade"), Some(&json!(1)));
        assert_eq!(v.pointer("/Player/Skills/Leadership"), Some(&json!(3)));
        assert_eq!(v.pointer("/Player/Weapon proficiencies/Polearms"), Some(&json!(30.0)));
        assert_eq!(v.pointer("/Companions/0/Name"), Some(&json!("Borcha")));
        assert_eq!(v.pointer("/Companions").and_then(Value::as_array).map(Vec::len), Some(1));
        doc.set("/Player/Gold", json!(100000)).unwrap();
        doc.set("/Player/Skills/Leadership", json!(10)).unwrap();
        doc.set("/Player/Weapon proficiencies/Archery", json!(250)).unwrap();
        doc.set("/Companions/0/Attribute points", json!(5)).unwrap();
        assert!(doc.set("/Player/Skills/Trade", json!(11)).is_err());
        assert!(doc.set("/Player/Gold", json!(-1)).is_err());
        assert!(!doc.editable.contains_key("/Player/Level"));
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), raw.len());
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Player/Gold"), Some(&json!(100000)));
        assert_eq!(again.view.pointer("/Player/Skills/Leadership"), Some(&json!(10)));
        assert_eq!(again.view.pointer("/Player/Skills/Trade"), Some(&json!(1)), "the other half of the byte is kept");
        assert_eq!(again.view.pointer("/Player/Weapon proficiencies/Archery"), Some(&json!(250.0)));
        assert_eq!(again.view.pointer("/Companions/0/Attribute points"), Some(&json!(5)));
    }

    #[test]
    fn a_save_that_does_not_end_where_its_records_do_is_refused() {
        let mut raw = sample();
        raw.push(0);
        assert!(looks(&raw));
        assert!(parse(&raw).is_err());
        raw.truncate(raw.len() - 9);
        assert!(parse(&raw).is_err());
        assert!(!looks(b"WRDX not a save"));
    }

    #[test]
    fn opens_on_its_screen() {
        use crate::formats::{decode_with, encode, Content, Options};
        let raw = sample();
        let opts = Options::for_path(std::path::Path::new("sg00.sav"));
        let mut d = decode_with(&raw, &opts);
        assert_eq!(encode(&d.layers, &d.content).unwrap(), raw);
        let Content::Tree(t) = &mut d.content else { panic!("not a tree") };
        let screen = crate::game_ui::simple::detect(&t.kind_name, &t.view).map(crate::game_ui::simple::game_name);
        assert_eq!(screen, Some("Mount & Blade: Warband"));
        t.set("/Player/Charisma", json!(20)).unwrap();
        let out = encode(&d.layers, &d.content).unwrap();
        assert_eq!(parse(&out).unwrap().view.pointer("/Player/Charisma"), Some(&json!(20)));
    }

    /// Research: a real save (`WARBAND_SAMPLE`) reads back with the edits and nothing else changed.
    #[test]
    #[ignore]
    fn real_save_edit_round_trip() {
        let Ok(f) = std::env::var("WARBAND_SAMPLE") else { return };
        let raw = std::fs::read(f).unwrap();
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        let before = doc.view.clone();
        let edits = [("/Player/Gold", json!(500000)), ("/Player/Skills/Riding", json!(7)), ("/Player/Weapon proficiencies/Archery", json!(300))];
        for (p, v) in &edits {
            doc.set(p, v.clone()).unwrap();
        }
        let out = doc.to_bytes().unwrap();
        let again = parse(&out).unwrap();
        for (p, v) in &edits {
            assert_eq!(again.view.pointer(p).and_then(Value::as_f64), v.as_f64(), "{p}");
        }
        let changed = raw.iter().zip(&out).filter(|(a, b)| a != b).count();
        println!("{} -> {}; {changed} bytes changed", before.pointer("/Player/Gold").unwrap(), again.view.pointer("/Player/Gold").unwrap());
        assert!(changed <= 16 && out.len() == raw.len());
    }
}
