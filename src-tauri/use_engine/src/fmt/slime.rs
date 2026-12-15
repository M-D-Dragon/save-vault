//! Slime Rancher (the first game, 1.4) saves: Monomi Park's tagged records.
//!
//! ```text
//! record = tag (7-bit length + ASCII), i32 version, 00 30, body, 00 40
//! ```
//!
//! Bodies have no lengths, so only a few records are read, found by their exact header bytes:
//! the player (`SRPL` version 14: i32 health, energy, radiation, newbucks, slime keys, an i32,
//! the game version text, two i32, two `SRV3` positions, then the upgrade list (i32 count and
//! ids), two i32, the vacpack slot count and that many `SRAD` slots) and the load-screen summary
//! (`SRGSUMM` version 4: game version text, i32, i32, newbucks), whose newbucks are kept equal to
//! the player's. A slot is `SRAD` version 2: i32 item id, i32 count, then an `SRSED` record (i32
//! n and n pairs of i32 and float: how the slime feels), the same record the ranch's storage
//! (silos) keeps. Worked out from public speedrun saves; the record framing matches SavePrism's
//! notes on Slime Rancher 2 (MIT), and upgrade ids follow the game's upgrade list.

use crate::tree::{Backend, Patches, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const KIND: &str = "Slime Rancher save";
const ROOT: &[u8] = b"\x06SRGAME";
const PLAYER: &[u8] = b"\x04SRPL\x0e\x00\x00\x00\x00\x30";
const SUMMARY: &[u8] = b"\x07SRGSUMM\x04\x00\x00\x00\x00\x30";
const POSITION: &[u8] = b"\x04SRV3\x02\x00\x00\x00\x00\x30";
const SLOT: &[u8] = b"\x04SRAD\x02\x00\x00\x00\x00\x30";
const EMOTIONS: &[u8] = b"\x05SRSED\x02\x00\x00\x00\x00\x30";
const RANCH: &[u8] = b"\x07SRRANCH";
/// The record after the ranch's plots (the world's actors); the ranch ends where it starts.
const ACTOR: &[u8] = b"\x04SRAD\x09\x00\x00\x00\x00\x30";

const FIELDS: [(&str, usize, i64); 5] = [
    ("Newbucks", 12, 999_999_999),
    ("Health", 0, 1000),
    ("Energy", 4, 1000),
    ("Radiation", 8, 1000),
    ("Slime keys", 16, 999),
];

/// `(upgrade id, name shown)`: the vacpack upgrades, in the game's own numbering. Ids not listed
/// (and the unused fourth treasure cracker) stay in the file untouched.
pub const UPGRADES: &[(i32, &str)] = &[
    (0, "Health 1"),
    (1, "Health 2"),
    (2, "Health 3"),
    (15, "Health 4"),
    (3, "Energy 1"),
    (4, "Energy 2"),
    (5, "Energy 3"),
    (6, "Tank 1"),
    (7, "Tank 2"),
    (8, "Tank 3"),
    (14, "Tank 4"),
    (9, "Jetpack"),
    (10, "Jetpack efficiency"),
    (11, "Air burst"),
    (12, "Run 1"),
    (16, "Run 2"),
    (13, "Water tank slot"),
    (100, "Cracker 1"),
    (101, "Cracker 2"),
    (102, "Cracker 3"),
];

/// The most a slot can hold with every tank upgrade.
pub const MAX_COUNT: i64 = 100;

fn i32at(d: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn find_once(d: &[u8], pat: &[u8]) -> Option<usize> {
    let mut it = d.windows(pat.len()).enumerate().filter(|(_, w)| *w == pat).map(|(i, _)| i);
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

/// One `SRAD` slot: where its id and count are and where its emotion data sits.
#[derive(Clone, Debug)]
struct Slot {
    id: usize,
    count: usize,
    /// The emotion record's body (its i32 n and the pairs); cleared when the item changes.
    emotions: (usize, usize),
}

/// Reads the slot starting at `at` (its tag); returns it and where it ends.
fn slot_at(d: &[u8], at: usize) -> Option<(Slot, usize)> {
    if !d.get(at..)?.starts_with(SLOT) {
        return None;
    }
    let id = at + SLOT.len();
    let count = id + 4;
    let sed = count + 4;
    if !d.get(sed..)?.starts_with(EMOTIONS) {
        return None;
    }
    let body = sed + EMOTIONS.len();
    let n = usize::try_from(i32at(d, body)?).ok().filter(|n| *n <= 64)?;
    let end = body + 4 + 8 * n;
    // The emotion record, then the slot, each closed by 00 40.
    (d.get(end..end + 4)? == [0, 0x40, 0, 0x40]).then_some(())?;
    Some((Slot { id, count, emotions: (body, end) }, end + 4))
}

#[derive(Clone, Debug)]
struct Save {
    raw: Vec<u8>,
    player: usize,
    /// Where the summary's newbucks are.
    summary_money: Option<usize>,
    /// The upgrade list: where its count is, where it ends, and the ids in it.
    upgrades: Option<(usize, usize, Vec<i32>)>,
    pack: Vec<Slot>,
    storage: Vec<Slot>,
}

/// The upgrade list and the vacpack slots behind the player's fixed fields.
fn player_lists(d: &[u8], player: usize) -> Option<((usize, usize, Vec<i32>), Vec<Slot>)> {
    // Fixed fields (24 bytes), the game version text, two i32, two positions.
    let text = player + 24;
    let mut at = text + 1 + usize::from(*d.get(text)?) + 8;
    for _ in 0..2 {
        d.get(at..)?.starts_with(POSITION).then_some(())?;
        at += POSITION.len() + 12;
        (d.get(at..at + 2)? == [0, 0x40]).then_some(())?;
        at += 2;
    }
    let n = usize::try_from(i32at(d, at)?).ok().filter(|n| *n <= 64)?;
    let ids: Vec<i32> = (0..n).map(|i| i32at(d, at + 4 + 4 * i)).collect::<Option<_>>()?;
    let end = at + 4 + 4 * n;
    let slots = usize::try_from(i32at(d, end + 8)?).ok().filter(|n| (1..=16).contains(n))?;
    let mut at = end + 12;
    let mut pack = vec![];
    for _ in 0..slots {
        let (slot, next) = slot_at(d, at)?;
        pack.push(slot);
        at = next;
    }
    Some(((at_count(end, n), end, ids), pack))
}

fn at_count(end: usize, n: usize) -> usize {
    end - 4 - 4 * n
}

/// The ranch's own slots (silos and the like): every slot between the ranch header and the actors.
fn ranch_slots(d: &[u8]) -> Vec<Slot> {
    let Some(from) = find_once(d, RANCH) else { return vec![] };
    let to = d[from..].windows(ACTOR.len()).position(|w| w == ACTOR).map_or(d.len(), |p| from + p);
    let mut out = vec![];
    let mut at = from;
    while at < to {
        match slot_at(d, at) {
            Some((slot, next)) => {
                out.push(slot);
                at = next;
            }
            None => at += 1,
        }
    }
    out
}

fn open(d: &[u8]) -> Option<Save> {
    if !d.starts_with(ROOT) {
        return None;
    }
    let player = find_once(d, PLAYER)? + PLAYER.len();
    i32at(d, player + 20)?;
    let summary_money = find_once(d, SUMMARY).and_then(|s| {
        let at = s + SUMMARY.len();
        let n = *d.get(at)? as usize;
        (n < 0x80).then_some(at + 1 + n + 8)
    });
    // The summary's copy only counts when it agrees with the player's.
    let summary_money = summary_money.filter(|&at| i32at(d, at) == i32at(d, player + 12));
    let (upgrades, pack) = match player_lists(d, player) {
        Some((u, p)) => (Some(u), p),
        None => (None, vec![]),
    };
    let storage = ranch_slots(d).into_iter().filter(|s| pack.iter().all(|p| p.id != s.id)).collect();
    Some(Save { raw: d.to_vec(), player, summary_money, upgrades, pack, storage })
}

pub fn looks(d: &[u8]) -> bool {
    d.starts_with(ROOT)
}

/// What a leaf of the tree is.
#[derive(Clone, Copy, Debug)]
enum Leaf {
    Field(usize),
    Upgrade(i32),
    Item(bool, usize),
    Count(bool, usize),
}

#[derive(Clone, Debug)]
struct B(Save, Vec<Leaf>);

fn int(v: &Value) -> Option<i32> {
    v.as_i64().and_then(|n| i32::try_from(n).ok())
}

impl B {
    fn slot(&self, storage: bool, i: usize) -> &Slot {
        if storage { &self.0.storage[i] } else { &self.0.pack[i] }
    }
}

impl Backend for B {
    fn write(&self, view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        let mut upgrades = self.0.upgrades.as_ref().map(|u| u.2.clone());
        let mut upgrades_changed = false;
        let mut slots: Vec<(bool, usize)> = vec![];
        for (id, v) in changes {
            match self.1[*id] {
                Leaf::Field(f) => {
                    let n = int(v).ok_or("Must be a whole number")?;
                    let at = self.0.player + FIELDS[f].1;
                    p.add(at, at + 4, n.to_le_bytes().to_vec());
                    if f == 0 {
                        if let Some(s) = self.0.summary_money {
                            p.add(s, s + 4, n.to_le_bytes().to_vec());
                        }
                    }
                }
                Leaf::Upgrade(u) => {
                    let list = upgrades.as_mut().ok_or("No upgrade list")?;
                    let on = v.as_bool().ok_or("Must be on or off")?;
                    list.retain(|x| *x != u);
                    if on {
                        list.push(u);
                    }
                    upgrades_changed = true;
                }
                Leaf::Item(st, i) | Leaf::Count(st, i) => {
                    if !slots.contains(&(st, i)) {
                        slots.push((st, i));
                    }
                }
            }
        }
        if let (true, Some((from, end, _)), Some(list)) = (upgrades_changed, &self.0.upgrades, &upgrades) {
            let mut b = (list.len() as i32).to_le_bytes().to_vec();
            list.iter().for_each(|u| b.extend(u.to_le_bytes()));
            p.add(*from, *end, b);
        }
        for (st, i) in slots {
            let s = self.slot(st, i);
            let key = if st { "Storage" } else { "Pack" };
            let at = |k: &str| view.pointer(&format!("/{key}/{i}/{k}")).and_then(int);
            let (mut id, mut count) = (at("Item").ok_or("Missing item")?, at("Count").ok_or("Missing count")?);
            // An empty slot has neither an item nor a count.
            if id == 0 || count == 0 {
                (id, count) = (0, 0);
            }
            let old_id = i32at(&self.0.raw, s.id).unwrap_or(0);
            p.add(s.id, s.id + 4, id.to_le_bytes().to_vec());
            p.add(s.count, s.count + 4, count.to_le_bytes().to_vec());
            if id != old_id {
                // A different item has none of the old one's feelings.
                p.add(s.emotions.0, s.emotions.1, vec![0; 4]);
            }
        }
        p.apply(&self.0.raw)
    }
    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        match self.1[leaf] {
            Leaf::Field(f) => {
                let max = FIELDS[f].2;
                match v.as_i64() {
                    Some(n) if (0..=max).contains(&n) => Ok(()),
                    _ => Err(format!("Must be a whole number from 0 to {max}")),
                }
            }
            Leaf::Upgrade(_) => v.as_bool().map(|_| ()).ok_or_else(|| "Must be on or off".to_string()),
            Leaf::Item(..) => match v.as_i64() {
                Some(0) => Ok(()),
                Some(n) if super::slime_items::ITEMS.iter().any(|(i, _)| i.parse() == Ok(n)) => Ok(()),
                _ => Err("Not an item the vacpack can hold (0 is an empty slot)".to_string()),
            },
            Leaf::Count(..) => match v.as_i64() {
                Some(n) if (0..=MAX_COUNT).contains(&n) => Ok(()),
                _ => Err(format!("Must be a whole number from 0 to {MAX_COUNT}")),
            },
        }
    }
    fn reshapes(&self, leaf: usize) -> bool {
        matches!(self.1[leaf], Leaf::Upgrade(_) | Leaf::Item(..) | Leaf::Count(..))
    }
    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

pub fn parse(d: &[u8]) -> Option<TreeDoc> {
    let s = open(d)?;
    let mut leaves = vec![];
    let mut edit = HashMap::new();
    let mut player = Map::new();
    for (i, (label, off, _)) in FIELDS.iter().enumerate() {
        player.insert(label.to_string(), Value::from(i32at(d, s.player + off)?));
        edit.insert(format!("/Player/{label}"), leaves.len());
        leaves.push(Leaf::Field(i));
    }
    let mut root = Map::new();
    root.insert("Player".into(), Value::Object(player));
    if let Some((_, _, have)) = &s.upgrades {
        let mut up = Map::new();
        for (u, name) in UPGRADES {
            up.insert(name.to_string(), Value::Bool(have.contains(u)));
            edit.insert(format!("/Upgrades/{name}"), leaves.len());
            leaves.push(Leaf::Upgrade(*u));
        }
        root.insert("Upgrades".into(), Value::Object(up));
    }
    for (key, storage, slots) in [("Pack", false, &s.pack), ("Storage", true, &s.storage)] {
        if slots.is_empty() {
            continue;
        }
        let mut rows = vec![];
        for (i, slot) in slots.iter().enumerate() {
            rows.push(json!({ "Item": i32at(d, slot.id)?, "Count": i32at(d, slot.count)? }));
            edit.insert(format!("/{key}/{i}/Item"), leaves.len());
            leaves.push(Leaf::Item(storage, i));
            edit.insert(format!("/{key}/{i}/Count"), leaves.len());
            leaves.push(Leaf::Count(storage, i));
        }
        root.insert(key.into(), Value::Array(rows));
    }
    Some(TreeDoc::new(Value::Object(root), edit, KIND, Box::new(B(s, leaves))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(id: i32, count: i32, emotions: &[(i32, f32)]) -> Vec<u8> {
        let mut d = SLOT.to_vec();
        d.extend(id.to_le_bytes());
        d.extend(count.to_le_bytes());
        d.extend(EMOTIONS);
        d.extend((emotions.len() as i32).to_le_bytes());
        for (k, v) in emotions {
            d.extend(k.to_le_bytes());
            d.extend(v.to_le_bytes());
        }
        d.extend(b"\x00\x40\x00\x40");
        d
    }

    fn sample() -> Vec<u8> {
        let mut d = ROOT.to_vec();
        d.extend(b"\x0b\x00\x00\x00\x00\x30\x05slot1");
        d.extend(SUMMARY);
        d.extend(b"\x061.4.0d");
        d.extend([0, 0, 0, 0, 3, 0, 0, 0]);
        d.extend(2760i32.to_le_bytes());
        d.extend(b"\x00\x40 world ");
        d.extend(PLAYER);
        for n in [100i32, 150, 0, 2760, 1, 3760] {
            d.extend(n.to_le_bytes());
        }
        d.extend(b"\x061.4.0d");
        d.extend([0, 0, 0, 0, 3, 0, 0, 0]);
        for _ in 0..2 {
            d.extend(POSITION);
            d.extend([0u8; 12]);
            d.extend(b"\x00\x40");
        }
        d.extend(2i32.to_le_bytes());
        d.extend(9i32.to_le_bytes());
        d.extend(6i32.to_le_bytes());
        d.extend([2, 0, 0, 0, 0, 0, 0, 0]);
        d.extend(2i32.to_le_bytes());
        d.extend(slot(9, 34, &[]));
        d.extend(slot(21, 1, &[(1, 0.0), (2, 0.5)]));
        d.extend(b"\x00\x40\x00\x40");
        d.extend(RANCH);
        d.extend(slot(0, 0, &[]));
        d.extend(ACTOR);
        d
    }

    #[test]
    fn reads_and_edits_newbucks() {
        let d = sample();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert_eq!(doc.view.pointer("/Player/Newbucks").unwrap(), 2760);
        assert_eq!(doc.view.pointer("/Player/Energy").unwrap(), 150);
        doc.set("/Player/Newbucks", Value::from(500_000)).unwrap();
        let out = doc.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Player/Newbucks").unwrap(), 500_000);
        let s = out.windows(SUMMARY.len()).position(|w| w == SUMMARY).unwrap() + SUMMARY.len() + 15;
        assert_eq!(i32at(&out, s), Some(500_000));
    }

    #[test]
    fn reads_upgrades_and_slots() {
        let doc = parse(&sample()).unwrap();
        assert_eq!(doc.view.pointer("/Upgrades/Jetpack"), Some(&json!(true)));
        assert_eq!(doc.view.pointer("/Upgrades/Tank 1"), Some(&json!(true)));
        assert_eq!(doc.view.pointer("/Upgrades/Air burst"), Some(&json!(false)));
        assert_eq!(doc.view.pointer("/Pack/0"), Some(&json!({"Item": 9, "Count": 34})));
        assert_eq!(doc.view.pointer("/Pack/1"), Some(&json!({"Item": 21, "Count": 1})));
        assert_eq!(doc.view.pointer("/Storage/0"), Some(&json!({"Item": 0, "Count": 0})));
    }

    #[test]
    fn upgrades_can_be_added_and_taken_away() {
        let mut doc = parse(&sample()).unwrap();
        doc.set("/Upgrades/Air burst", json!(true)).unwrap();
        doc.set("/Upgrades/Jetpack", json!(false)).unwrap();
        let back = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(back.view.pointer("/Upgrades/Air burst"), Some(&json!(true)));
        assert_eq!(back.view.pointer("/Upgrades/Jetpack"), Some(&json!(false)));
        assert_eq!(back.view.pointer("/Upgrades/Tank 1"), Some(&json!(true)));
        assert_eq!(back.view.pointer("/Pack/1"), Some(&json!({"Item": 21, "Count": 1})));
    }

    #[test]
    fn slots_change_item_and_count() {
        let mut doc = parse(&sample()).unwrap();
        doc.set("/Pack/0/Count", json!(40)).unwrap();
        doc.set("/Pack/1/Item", json!(6)).unwrap();
        doc.set("/Storage/0/Item", json!(7)).unwrap();
        doc.set("/Storage/0/Count", json!(25)).unwrap();
        let out = doc.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Pack/0"), Some(&json!({"Item": 9, "Count": 40})));
        assert_eq!(back.view.pointer("/Pack/1"), Some(&json!({"Item": 6, "Count": 1})));
        assert_eq!(back.view.pointer("/Storage/0"), Some(&json!({"Item": 7, "Count": 25})));
        // The slime's feelings went with the slime.
        assert!(out.len() < sample().len() + 8 * 3);
    }

    #[test]
    fn an_empty_count_empties_the_slot_and_odd_items_are_refused() {
        let mut doc = parse(&sample()).unwrap();
        doc.set("/Pack/0/Count", json!(0)).unwrap();
        let back = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(back.view.pointer("/Pack/0"), Some(&json!({"Item": 0, "Count": 0})));
        assert!(doc.set("/Pack/1/Item", json!(5000)).is_err());
        assert!(doc.set("/Pack/1/Count", json!(101)).is_err());
    }

    #[test]
    fn filling_an_empty_slot_step_by_step_keeps_the_item() {
        let mut doc = parse(&sample()).unwrap();
        doc.set("/Storage/0/Item", json!(7)).unwrap();
        doc.set("/Storage/0/Count", json!(25)).unwrap();
        assert_eq!(doc.view.pointer("/Storage/0"), Some(&json!({"Item": 7, "Count": 25})));
    }
}
