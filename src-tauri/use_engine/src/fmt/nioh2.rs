//! Nioh 2 (`SAVEDATA.BIN`, 2,715,432 bytes, decrypted by `katana`): named values in the data
//! after the 0x148-byte header. Offsets (amrita, gold, level, the eight attributes and the
//! proficiency table) follow alfizari's Nioh 2 save editor (Apache-2.0), which lists them
//! from the start of the decrypted file; here they are taken from the data after the header.

use super::fields::{Builder, Checksum, Kind};
use super::nioh2_items::{ITEMS, KINDS};
use crate::tree::TreeDoc;

pub const KIND: &str = "Nioh 2 save";

const HEADER: usize = 0x148;
const LEN: usize = 2_715_432 - HEADER;
const AMRITA: usize = 0x7B8D0 - HEADER;
const GOLD: usize = 0x7B8D8 - HEADER;
const LEVEL: usize = 0x1C4904 - HEADER;
const ATTRS: [(&str, usize); 8] = [
    ("Constitution", 0x1C490C),
    ("Heart", 0x1C4910),
    ("Stamina", 0x1C4914),
    ("Strength", 0x1C4918),
    ("Skill", 0x1C491C),
    ("Dexterity", 0x1C4920),
    ("Magic", 0x1C4924),
    ("Courage", 0x1C4928),
];
const PROFS: [(&str, usize); 9] = [
    ("Sword", 0x1C4A8C),
    ("Dual swords", 0x1C4A98),
    ("Axe", 0x1C4AB0),
    ("Kusarigama", 0x1C4ABC),
    ("Odachi", 0x1C4AC8),
    ("Tonfa", 0x1C4AD4),
    ("Hatchet", 0x1C4AE0),
    ("Ninjutsu", 0x1C4B58),
    ("Onmyo magic", 0x1C4B64),
];

/// Item slots: 900 of 0x88 bytes (the item id as a u16, then at +4 the count); gear (weapons,
/// armour, soul cores, accessories) in 700 slots of 0x90 bytes, laid out the same way. An empty
/// slot has id 0 or 0xFFFF. Slot layout from the same editor.
const ITEMS_AT: usize = 0x105EC8 - HEADER;
const ITEM_SIZE: usize = 0x88;
const ITEM_SLOTS: usize = 900;
const GEAR_AT: usize = 0xED508 - HEADER;
const GEAR_SIZE: usize = 0x90;
const GEAR_SLOTS: usize = 700;
/// The most of one item a stack is given here; the game states no limit in its data we can read.
const MAX_COUNT: i64 = 9_999;

/// The group an item kind is listed under, and whether its count may be changed.
fn group(kind: &str) -> (&'static str, bool) {
    match kind {
        "Usable Items" => ("Consumables", true),
        "Smithing Materials" => ("Smithing materials", true),
        "Projectiles" => ("Ammunition", true),
        "Tea Set" => ("Tea sets", false),
        "Key Items" => ("Key items", false),
        "Weapon" => ("Weapons", false),
        "Soul Core" => ("Soul cores", false),
        "Accessory" => ("Accessories", false),
        k if k.starts_with("Armor") => ("Armour", false),
        _ => ("Other items", false),
    }
}

fn item(id: u16) -> Option<(&'static str, &'static str)> {
    let i = ITEMS.binary_search_by_key(&id, |e| e.0).ok()?;
    Some((ITEMS[i].1, KINDS[ITEMS[i].2 as usize]))
}

/// Labels already used, per group, so repeated names get a number across both lists.
type Seen = std::collections::HashMap<(&'static str, String), usize>;

/// Every filled slot of a slot list, by group and name; counts of consumables, smithing
/// materials and ammunition can be changed (1 to 9,999), the rest is shown.
fn slots(b: &mut Builder, d: &[u8], seen: &mut Seen, at: usize, size: usize, count: usize) {
    for s in 0..count {
        let o = at + s * size;
        let Some(rec) = d.get(o..o + 6) else { break };
        let id = u16::from_le_bytes([rec[0], rec[1]]);
        if id == 0 || id == 0xFFFF {
            continue;
        }
        let n = u16::from_le_bytes([rec[4], rec[5]]);
        let (name, (grp, edit)) = match item(id) {
            Some((name, kind)) => (name.to_string(), group(kind)),
            None => (format!("Item {:02X}{:02X}", rec[0], rec[1]), ("Other items", false)),
        };
        let k = seen.entry((grp, name.clone())).or_default();
        *k += 1;
        let label = if *k > 1 { format!("{name} ({k})") } else { name };
        let path = ["Items", grp, &label];
        if edit && (1..=MAX_COUNT).contains(&i64::from(n)) {
            b.ranged(&path, o + 4, Kind::U16, 1, MAX_COUNT);
        } else {
            b.info(&path, u64::from(n));
        }
    }
}

fn u32at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == LEN && (1..=9999).contains(&u32at(d, LEVEL)) && ATTRS.iter().all(|(_, a)| (1..=9999).contains(&u32at(d, a - HEADER)))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Nioh 2 save".into());
    }
    let mut b = Builder::new(d);
    b.ranged(&["Character", "Amrita"], AMRITA, Kind::U64, 0, 9_999_999_999_999);
    b.ranged(&["Character", "Gold"], GOLD, Kind::U64, 0, 9_999_999_999);
    b.ranged(&["Character", "Level"], LEVEL, Kind::U32, 1, 9999);
    for (n, a) in ATTRS {
        b.ranged(&["Attributes", n], a - HEADER, Kind::U32, 1, 9999);
    }
    for (n, a) in PROFS {
        b.ranged(&["Proficiency experience", n], a - HEADER, Kind::U32, 0, 99_999_999);
    }
    let mut seen = Seen::new();
    slots(&mut b, d, &mut seen, ITEMS_AT, ITEM_SIZE, ITEM_SLOTS);
    slots(&mut b, d, &mut seen, GEAR_AT, GEAR_SIZE, GEAR_SLOTS);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. Edit offline only: Nioh 2 has online play, and edited values may be flagged. The save is decrypted and encrypted again for you.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made() -> Vec<u8> {
        let mut d = vec![0u8; LEN];
        d[LEVEL..LEVEL + 4].copy_from_slice(&12u32.to_le_bytes());
        for (_, a) in ATTRS {
            d[a - HEADER..a - HEADER + 4].copy_from_slice(&7u32.to_le_bytes());
        }
        d[GOLD..GOLD + 8].copy_from_slice(&5000u64.to_le_bytes());
        d
    }

    #[test]
    fn opens_and_edits_in_place() {
        let d = made();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Character/Gold").unwrap(), 5000);
        assert_eq!(doc.view.pointer("/Attributes/Magic").unwrap(), 7);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Character/Gold", serde_json::Value::from(9_999_999_999u64)).unwrap();
        doc.set("/Attributes/Heart", serde_json::Value::from(99)).unwrap();
        assert!(doc.set("/Character/Level", serde_json::Value::from(0)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        assert_eq!(u64::from_le_bytes(out[GOLD..GOLD + 8].try_into().unwrap()), 9_999_999_999);
        assert_eq!(u32at(&out, 0x1C4910 - HEADER), 99);
    }

    #[test]
    fn items_are_named_and_counts_edited() {
        let mut d = made();
        let put = |d: &mut Vec<u8>, slot: usize, id: u16, n: u16| {
            let o = ITEMS_AT + slot * ITEM_SIZE;
            d[o..o + 2].copy_from_slice(&id.to_le_bytes());
            d[o + 4..o + 6].copy_from_slice(&n.to_le_bytes());
        };
        let (wood, _) = ITEMS.iter().map(|e| (e.0, e.1)).find(|e| e.1 == "Highest Quality Wood").unwrap();
        let (key, _) = ITEMS.iter().map(|e| (e.0, e.1)).find(|e| e.1 == "Righteous Jasper").unwrap();
        put(&mut d, 0, wood, 12);
        put(&mut d, 3, key, 1);
        put(&mut d, 5, 0xFFFF, 7);
        let g = GEAR_AT + GEAR_SIZE;
        let sword = ITEMS.iter().find(|e| e.1 == "Wooden Sword").unwrap().0;
        d[g..g + 2].copy_from_slice(&sword.to_le_bytes());
        d[g + 4] = 1;
        let mut doc = parse(&d).unwrap();
        let p = "/Items/Smithing materials/Highest Quality Wood";
        assert_eq!(doc.view.pointer(p).unwrap(), 12);
        assert!(!doc.editable.contains_key("/Items/Key items/Righteous Jasper"));
        assert!(!doc.editable.contains_key("/Items/Weapons/Wooden Sword"));
        assert_eq!(doc.view.pointer("/Items/Weapons/Wooden Sword").unwrap(), 1);
        assert!(doc.set(p, serde_json::Value::from(0)).is_err());
        doc.set(p, serde_json::Value::from(MAX_COUNT)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(u16::from_le_bytes([out[ITEMS_AT + 4], out[ITEMS_AT + 5]]), 9_999);
        assert_eq!(out.iter().zip(&d).filter(|(a, b)| a != b).count(), 2);
    }

    #[test]
    fn item_list_is_sorted() {
        assert!(ITEMS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    /// SAVE_EDITOR_NIOH2 = decrypted game data (as the `decode` command writes it).
    #[test]
    #[ignore]
    fn real_save() {
        let d = std::fs::read(std::env::var("SAVE_EDITOR_NIOH2").unwrap()).unwrap();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        let items = doc.view.pointer("/Items").unwrap().as_object().unwrap().clone();
        for (g, v) in &items {
            println!("{g}: {}", v.as_object().unwrap().len());
        }
        let k = doc.editable.keys().find(|k| k.starts_with("/Items/Consumables/")).unwrap().clone();
        doc.set(&k, serde_json::Value::from(42)).unwrap();
        let back = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(back.view.pointer(&k).unwrap(), 42);
        assert_eq!(back.view, doc.view);
    }

    #[test]
    fn other_data_is_not_taken() {
        assert!(!looks(&vec![0u8; LEN]));
        assert!(!looks(&made()[..1000]));
    }
}
