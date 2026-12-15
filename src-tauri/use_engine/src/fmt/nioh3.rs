//! Nioh 3 (`SAVEDATA.BIN`, 9,437,616 bytes once decrypted by `katana`): named values in the
//! data after the 0x158-byte header. Offsets (amrita, gold, the seven attributes, the gear,
//! item and storehouse slot lists) and the data checksum follow alfizari's Nioh 3 save editor
//! (Apache-2.0). The game's updates moved them, so each known layout is tried and the first one
//! whose attributes and gear list read sensibly is used.

use super::fields::{Builder, Checksum, Kind};
use super::nioh3_items::{ITEMS, KINDS};
use crate::tree::TreeDoc;

pub const KIND: &str = "Nioh 3 save";

const HEADER: usize = 0x158;
const LEN: usize = 0x9001B0 - HEADER;

/// Where one game version keeps each block, as offsets in the decrypted file.
struct Layout {
    amrita: usize,
    gold: usize,
    attrs: usize,
    gear: usize,
    items: usize,
    storage: usize,
}

const fn shifted(l: Layout, by: usize) -> Layout {
    Layout { amrita: l.amrita + by, gold: l.gold + by, attrs: l.attrs + by, gear: l.gear + by, items: l.items + by, storage: l.storage + by }
}

const FIRST: Layout = Layout { amrita: 0x3ADE49, gold: 0x3ADE59, attrs: 0x3ADF63, gear: 0x240355, items: 0x2D2B21, storage: 0x327A8D };
const LAYOUTS: [Layout; 4] = [
    FIRST,
    shifted(FIRST, 0xF09),
    Layout { amrita: 0x3DDBB3, gold: 0x3DDBC3, attrs: 0x3DDCCD, gear: 0x270066, items: 0x302832, storage: 0x35779E },
    Layout { amrita: 0x3DDBBC, gold: 0x3DDBCC, attrs: 0x3DDCD6, gear: 0x270066, items: 0x302832, storage: 0x35779E },
];

const ATTRS: [&str; 7] = ["Constitution", "Heart", "Stamina", "Strength", "Skill", "Intellect", "Magic"];
const GEAR_SIZE: usize = 0xF0;
const GEAR_SLOTS: usize = 2500;
const ITEM_SIZE: usize = 0xE8;
const ITEM_SLOTS: usize = 1500;
const STORAGE_SLOTS: usize = 393;
/// The most of one item a stack is given here; the game states no limit in its data we can read.
const MAX_COUNT: i64 = 9_999;
/// Items whose count is only shown: keys, texts that teach or unlock something, summoning
/// seals and the like, which the game hands out once.
const ONCE: [&str; 9] = [" Key", "Text", "Craft Guide", "Summoning Seal", "Memorandum", "Guiding Mirror", "Sacred Brush", "Summoner's Candle", "Spirit Stone Arm"];

/// The data checksum: a sum over 0x400-byte blocks of the 9 MiB body, seeded from the u32
/// before it, stored right after the seed (file offsets 0x190.., 0x900190, 0x900194).
const SUM_FROM: usize = 0x190 - HEADER;
const SUM_LEN: usize = 0x900000;
const SEED_AT: usize = 0x900190 - HEADER;
const SUM_AT: usize = 0x900194 - HEADER;

fn data_sum(d: &[u8]) -> u32 {
    let seed = u64::from(u32at(d, SEED_AT));
    let mut total = 0u64;
    for block in d[SUM_FROM..SUM_FROM + SUM_LEN].chunks_exact(0x400) {
        let mut a = 0u64;
        for q in block.chunks_exact(8) {
            a = a.wrapping_add(u64::from_le_bytes(q.try_into().unwrap()));
        }
        total = total.wrapping_add(a) ^ seed;
    }
    ((total / 0xFFFF_FFFF + (total & 0xFFFF_FFFF)) & 0xFFFF_FFFF) as u32
}

fn fix_sum(d: &mut Vec<u8>) {
    if d.len() == LEN {
        let s = data_sum(d);
        d[SUM_AT..SUM_AT + 4].copy_from_slice(&s.to_le_bytes());
    }
}

fn u16at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

fn u32at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

fn u64at(d: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(d[at..at + 8].try_into().unwrap())
}

fn item(id: u16) -> Option<(&'static str, &'static str)> {
    ITEMS.binary_search_by_key(&id, |e| e.0).ok().map(|i| (ITEMS[i].1, KINDS[usize::from(ITEMS[i].2)]))
}

/// A layout fits when the seven attributes are game-sized numbers and the gear list holds
/// mostly ids the item list knows (and at least one).
fn fits(d: &[u8], l: &Layout) -> bool {
    let at = |o: usize| o - HEADER;
    if (0..7).any(|i| !(1..=999).contains(&u32at(d, at(l.attrs) + 4 * i))) {
        return false;
    }
    if u64at(d, at(l.amrita)) > 9_999_999_999_999 || u64at(d, at(l.gold)) > 9_999_999_999_999 {
        return false;
    }
    let (mut filled, mut known) = (0, 0);
    for s in 0..GEAR_SLOTS {
        let id = u16at(d, at(l.gear) + s * GEAR_SIZE);
        if id == 0 || id == 0xFFFF {
            continue;
        }
        filled += 1;
        known += usize::from(item(id).is_some());
    }
    filled > 0 && known * 10 >= filled * 9
}

fn layout(d: &[u8]) -> Option<&'static Layout> {
    if d.len() != LEN {
        return None;
    }
    LAYOUTS.iter().find(|l| fits(d, l))
}

pub fn looks(d: &[u8]) -> bool {
    layout(d).is_some()
}

fn gear_group(kind: &str) -> &'static str {
    match kind {
        "Weapon" => "Weapons",
        "Armor" => "Armour",
        "Accessory" => "Accessories",
        "Soul Core" => "Soul cores",
        _ => "Other gear",
    }
}

/// Labels already used, per group, so repeated names get a number across all three lists.
type Seen = std::collections::HashMap<(&'static str, String), usize>;

fn label(seen: &mut Seen, grp: &'static str, name: String) -> String {
    let k = seen.entry((grp, name.clone())).or_default();
    *k += 1;
    if *k > 1 {
        format!("{name} ({k})")
    } else {
        name
    }
}

/// Gear: every filled slot by name with its level (u16 at +6), shown only.
fn gear(b: &mut Builder, d: &[u8], seen: &mut Seen, at: usize) {
    for s in 0..GEAR_SLOTS {
        let o = at + s * GEAR_SIZE;
        let id = u16at(d, o);
        if id == 0 || id == 0xFFFF {
            continue;
        }
        let (name, grp) = match item(id) {
            Some((name, kind)) => (name.to_string(), gear_group(kind)),
            None => (format!("Item {:02X}{:02X}", d[o], d[o + 1]), "Other gear"),
        };
        let l = label(seen, grp, name);
        b.info(&["Gear", grp, &l], serde_json::Value::from(u16at(d, o + 6)));
    }
}

/// Items and the storehouse: every filled slot by name with its count (u16 at +4); the
/// counts of consumables and materials can be changed (1 to 9,999), the rest is shown.
fn stacks(b: &mut Builder, d: &[u8], seen: &mut Seen, at: usize, count: usize, grp: &'static str) {
    for s in 0..count {
        let o = at + s * ITEM_SIZE;
        let id = u16at(d, o);
        if id == 0 || id == 0xFFFF {
            continue;
        }
        let n = u16at(d, o + 4);
        let (name, edit) = match item(id) {
            Some((name, "item")) => (name.to_string(), !ONCE.iter().any(|w| name.contains(w))),
            Some((name, _)) => (name.to_string(), false),
            None => (format!("Item {:02X}{:02X}", d[o], d[o + 1]), false),
        };
        let l = label(seen, grp, name);
        let path = ["Items", grp, &l];
        if edit && (1..=MAX_COUNT).contains(&i64::from(n)) {
            b.ranged(&path, o + 4, Kind::U16, 1, MAX_COUNT);
        } else {
            b.info(&path, serde_json::Value::from(n));
        }
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let l = layout(d).ok_or("not a Nioh 3 save")?;
    let at = |o: usize| o - HEADER;
    let mut b = Builder::new(d);
    b.ranged(&["Character", "Amrita"], at(l.amrita), Kind::U64, 0, 9_999_999_999_999);
    b.ranged(&["Character", "Gold"], at(l.gold), Kind::U64, 0, 9_999_999_999_999);
    for (i, n) in ATTRS.iter().enumerate() {
        let o = at(l.attrs) + 4 * i;
        if u32at(d, o) <= 99 {
            b.ranged(&["Attributes", n], o, Kind::U32, 1, 99);
        } else {
            b.info(&["Attributes", n], serde_json::Value::from(u32at(d, o)));
        }
    }
    let mut seen = Seen::new();
    gear(&mut b, d, &mut seen, at(l.gear));
    stacks(&mut b, d, &mut seen, at(l.items), ITEM_SLOTS, "Carried");
    stacks(&mut b, d, &mut seen, at(l.storage), STORAGE_SLOTS, "Storehouse");
    Ok(b.finish(KIND, Checksum::Custom(fix_sum)).with_note(crate::i18n::tx("Close the game first. Edit offline only: Nioh 3 has online play, and edited values may be flagged. The save is decrypted, its checksum made again and encrypted again for you.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up data part in the first layout: attributes 10, one weapon, an Elixir stack,
    /// a key and an unknown item.
    fn made() -> Vec<u8> {
        let mut d = vec![0u8; LEN];
        let l = &LAYOUTS[0];
        let at = |o: usize| o - HEADER;
        for i in 0..7 {
            d[at(l.attrs) + 4 * i] = 10;
        }
        d[at(l.amrita)..at(l.amrita) + 8].copy_from_slice(&1234u64.to_le_bytes());
        d[at(l.gold)..at(l.gold) + 8].copy_from_slice(&56u64.to_le_bytes());
        let weapon = ITEMS.iter().find(|e| KINDS[usize::from(e.2)] == "Weapon").unwrap();
        d[at(l.gear)..at(l.gear) + 2].copy_from_slice(&weapon.0.to_le_bytes());
        d[at(l.gear) + 6] = 7;
        let id = |name: &str| ITEMS.iter().find(|e| e.1 == name).unwrap().0;
        let put = |d: &mut Vec<u8>, slot: usize, id: u16, n: u16| {
            let o = at(l.items) + slot * ITEM_SIZE;
            d[o..o + 2].copy_from_slice(&id.to_le_bytes());
            d[o + 4..o + 6].copy_from_slice(&n.to_le_bytes());
        };
        put(&mut d, 0, id("Elixir"), 5);
        put(&mut d, 1, id("Dirty Key"), 1);
        put(&mut d, 2, 0x0001, 3);
        put(&mut d, 3, id("Elixir"), 2);
        d[SEED_AT] = 0x84;
        fix_sum(&mut d);
        d
    }

    #[test]
    fn values_and_items_are_named_and_edited() {
        let d = made();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view["Character"]["Amrita"], 1234);
        assert_eq!(doc.view["Attributes"]["Intellect"], 10);
        assert_eq!(doc.view["Items"]["Carried"]["Elixir"], 5);
        assert_eq!(doc.view["Items"]["Carried"]["Elixir (2)"], 2);
        assert!(doc.editable.contains_key("/Items/Carried/Elixir"));
        assert!(!doc.editable.contains_key("/Items/Carried/Dirty Key"));
        assert!(!doc.editable.contains_key("/Items/Carried/Item 0100"));
        let gear = doc.view["Gear"]["Weapons"].as_object().unwrap();
        assert_eq!(gear.values().next().unwrap(), 7);
        assert!(doc.set("/Items/Carried/Elixir", serde_json::Value::from(0)).is_err());
        doc.set("/Items/Carried/Elixir", serde_json::Value::from(99)).unwrap();
        doc.set("/Attributes/Magic", serde_json::Value::from(40)).unwrap();
        let out = doc.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view["Items"]["Carried"]["Elixir"], 99);
        assert_eq!(back.view["Attributes"]["Magic"], 40);
        assert_eq!(u32at(&out, SUM_AT), data_sum(&out));
        assert_ne!(u32at(&out, SUM_AT), u32at(&d, SUM_AT));
    }

    #[test]
    fn other_data_is_not_taken() {
        assert!(!looks(&vec![0u8; LEN]));
        assert!(!looks(&[0u8; 100]));
    }

    #[test]
    fn item_list_is_sorted() {
        assert!(ITEMS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(ITEMS.iter().all(|e| usize::from(e.2) < KINDS.len()));
    }

    /// SAVE_EDITOR_NIOH3 = a decrypted save (the whole file, header included).
    #[test]
    #[ignore]
    fn real_save() {
        let file = std::fs::read(std::env::var("SAVE_EDITOR_NIOH3").unwrap()).unwrap();
        let d = &file[HEADER..];
        assert_eq!(u32at(d, SUM_AT), data_sum(d), "checksum as the game made it");
        let mut doc = parse(d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert_eq!(crate::fmt::parse_binary(d).unwrap().kind_name, KIND, "the data opens on this screen");
        // Encrypted the game's way, the file opens again to the same data.
        let enc = crate::fmt::katana::close(crate::fmt::katana::Kind::Nioh3, &file, d).unwrap();
        let (k, plain) = crate::fmt::katana::open(&enc).unwrap();
        assert_eq!(crate::fmt::katana::content(k, &plain), d);
        println!("{}", doc.view["Character"]);
        println!("{}", doc.view["Attributes"]);
        for (k, v) in doc.view["Gear"].as_object().unwrap().iter().chain(doc.view["Items"].as_object().unwrap()) {
            println!("{k}: {}", v.as_object().unwrap().len());
        }
        println!("editable: {}", doc.editable.len());
        let first = doc.editable.keys().find(|k| k.starts_with("/Items/")).unwrap().clone();
        doc.set(&first, serde_json::Value::from(3)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(u32at(&out, SUM_AT), data_sum(&out));
        assert_eq!(parse(&out).unwrap().view.pointer(&first).unwrap(), 3);
    }
}
