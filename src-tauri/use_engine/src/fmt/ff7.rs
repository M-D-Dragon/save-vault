//! Final Fantasy VII (1998 PC / 2013 Steam re-release) `save00.ff7` … `save09.ff7`: a
//! 9-byte header and 15 save slots of 0x10F4 bytes, each starting with a CRC-16 of the
//! rest. Layout as documented on the Qhimm wiki ("FF7/Savemap").

use super::ff7_tables::{ITEMS, MATERIA};
use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub(crate) const HEADER: usize = 9;
pub(crate) const SLOT: usize = 0x10F4;
pub(crate) const SLOTS: usize = 15;
const RECORD: usize = 0x84;
/// 320 inventory entries of 16 bits: the item id in the low 9, the count in the high 7.
const INVENTORY: usize = 0x4FC;
/// 200 materia of four bytes: the id, then 24 bits of AP (all ones: mastered).
const MATERIA_AT: usize = 0x77C;
const ROSTER: [&str; 11] = ["Cloud", "Barret", "Tifa", "Aerith", "Red XIII", "Yuffie", "Cait Sith", "Vincent", "Cid", "Young Cloud", "Sephiroth"];

/// Empty places of the stored-materia list that are offered for adding materia.
const FREE_PLACES: usize = 8;

/// Who may hold which weapon (ids into the weapon list): the characters' own weapons in order.
fn weapon_range(character: u8) -> (u8, u8) {
    match character {
        0 | 9 => (0, 15),
        2 => (16, 31),
        1 => (32, 47),
        4 => (48, 61),
        3 => (62, 72),
        8 => (73, 86),
        5 => (87, 100),
        6 => (101, 113),
        7 => (114, 126),
        10 => (127, 127),
        _ => (0, 127),
    }
}

/// Weapon, armor or accessory choices (name, raw id) from the item list, where `first` is the
/// item id of number 0; `none` adds "None" for 0xFF.
fn equipment(ids: std::ops::RangeInclusive<u8>, first: u16, none: bool) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = ids
        .filter_map(|n| {
            let i = ITEMS.binary_search_by_key(&(first + u16::from(n)), |e| e.0).ok()?;
            Some((ITEMS[i].1.to_string(), u64::from(n)))
        })
        .collect();
    if none {
        v.insert(0, (crate::i18n::tx("None").to_string(), 0xFF));
    }
    v
}

/// Materia kinds (name, id) plus "Empty" (0xFF).
fn materia_options() -> Vec<(String, u64)> {
    let mut v = vec![(crate::i18n::tx("Empty").to_string(), 0xFF)];
    v.extend(MATERIA.iter().map(|(id, n)| (n.to_string(), u64::from(*id))));
    v
}

fn crc(b: &[u8]) -> u16 {
    let mut r: u32 = 0xFFFF;
    for &t in b {
        r ^= u32::from(t) << 8;
        for _ in 0..8 {
            r = if r & 0x8000 != 0 { (r << 1) ^ 0x1021 } else { r << 1 };
            r &= 0xFFFF;
        }
    }
    (r ^ 0xFFFF) as u16
}

fn fix_checksums(d: &mut Vec<u8>) {
    for i in 0..SLOTS {
        let s = HEADER + i * SLOT;
        if d.len() < s + SLOT {
            break;
        }
        // An empty slot stays all zero, checksum included.
        if d[s + 4..s + SLOT].iter().all(|&b| b == 0) {
            continue;
        }
        let c = crc(&d[s + 4..s + 4 + 0x10F0]);
        d[s..s + 2].copy_from_slice(&c.to_le_bytes());
    }
}

/// FF7's text: byte + 0x20 for the common range, 0xFF ends it.
pub(crate) fn text(b: &[u8]) -> String {
    b.iter().take_while(|&&c| c != 0xFF).filter(|&&c| c < 0x60).map(|&c| (c + 0x20) as char).collect()
}

pub fn looks(d: &[u8]) -> bool {
    if d.len() != HEADER + SLOTS * SLOT {
        return false;
    }
    // At least one slot in use, and every used slot's checksum right.
    let mut used = 0;
    for i in 0..SLOTS {
        let s = HEADER + i * SLOT;
        let sl = &d[s..s + SLOT];
        if sl[4..].iter().all(|&b| b == 0) {
            continue;
        }
        if u16::from_le_bytes([sl[0], sl[1]]) != crc(&sl[4..4 + 0x10F0]) {
            return false;
        }
        used += 1;
    }
    used > 0
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Final Fantasy VII save".into());
    }
    let mut b = Builder::new(d);
    for i in 0..SLOTS {
        let s = HEADER + i * SLOT;
        if d[s + 4..s + SLOT].iter().all(|&x| x == 0) {
            continue;
        }
        let slot = format!("Slot {}", i + 1);
        let sl = slot.as_str();
        b.info(&[sl, "Location"], text(&d[s + 0x28..s + 0x48]));
        b.ranged(&[sl, "Gil"], s + 0xB7C, Kind::U32, 0, 99_999_999);
        b.mirror(&[sl, "Gil"], s + 0x20);
        b.ranged(&[sl, "Play time (seconds)"], s + 0xB80, Kind::U32, 0, 359_999);
        b.mirror(&[sl, "Play time (seconds)"], s + 0x24);
        let mut seen = std::collections::HashMap::new();
        // A name met again in the same list gets its number: "Fire (2)".
        let mut label = |list: u8, name: &str| {
            let n: &mut u32 = seen.entry((list, name.to_string())).or_default();
            *n += 1;
            if *n > 1 { format!("{name} ({n})") } else { name.to_string() }
        };
        for k in 0..320 {
            let at = s + INVENTORY + 2 * k;
            let raw = u16::from_le_bytes([d[at], d[at + 1]]);
            let (id, count) = (raw & 0x1FF, raw >> 9);
            let Ok(i) = ITEMS.binary_search_by_key(&id, |e| e.0) else { continue };
            if count == 0 || count > 99 {
                continue;
            }
            b.bits(&[sl, "Items", &label(0, ITEMS[i].1)], at, Kind::U16, 9, 7, 0, 1, 99);
        }
        let types = materia_options();
        let mut empty = 0;
        for k in 0..200 {
            let at = s + MATERIA_AT + 4 * k;
            let is_empty = d[at] == 0xFF;
            if is_empty {
                empty += 1;
                // Room to add a few: the first free places of the list.
                if empty > FREE_PLACES {
                    continue;
                }
            }
            let row = format!("{:03}", k + 1);
            if b.pick(&[sl, "Materia", &row, "Type"], at, Kind::U8, &types).is_none() {
                continue;
            }
            b.bits(&[sl, "Materia", &row, "AP"], at, Kind::U32, 8, 24, 0, 0, 0xFF_FFFF);
        }
        for c in 0..9 {
            let r = s + 0x54 + c * RECORD;
            let id = d[r] as usize;
            let mut name = text(&d[r + 0x10..r + 0x1C]);
            if name.is_empty() {
                name = ROSTER.get(id).copied().unwrap_or("Character").to_string();
            }
            let role = ROSTER.get(id).copied().unwrap_or("?");
            // Two records are shared: young Cloud and Sephiroth (the Kalm flashback) hold the
            // places Cait Sith and Vincent take when they join.
            let role = match id {
                9 => "Young Cloud \u{2014} Cait Sith's place until he joins",
                10 => "Sephiroth \u{2014} Vincent's place until he joins",
                _ => role,
            };
            let who = if name == role || (id < 9 && name == ROSTER[id]) { name.clone() } else { format!("{name} ({role})") };
            let p = |k: &str| [sl, "Party", who.as_str(), k].map(|x| x.to_string());
            macro_rules! f {
                ($k:expr, $off:expr, $kind:expr, $lo:expr, $hi:expr) => {{
                    let path = p($k);
                    let refs: Vec<&str> = path.iter().map(String::as_str).collect();
                    b.ranged(&refs, r + $off, $kind, $lo, $hi);
                }};
            }
            f!("Level", 0x01, Kind::U8, 1, 99);
            f!("Strength", 0x02, Kind::U8, 0, 255);
            f!("Vitality", 0x03, Kind::U8, 0, 255);
            f!("Magic", 0x04, Kind::U8, 0, 255);
            f!("Spirit", 0x05, Kind::U8, 0, 255);
            f!("Dexterity", 0x06, Kind::U8, 0, 255);
            f!("Luck", 0x07, Kind::U8, 0, 255);
            f!("Limit level", 0x0E, Kind::U8, 1, 4);
            f!("Limit gauge", 0x0F, Kind::U8, 0, 255);
            f!("Kills", 0x24, Kind::U16, 0, 65535);
            f!("HP", 0x2C, Kind::U16, 0, 9999);
            f!("Base max HP", 0x2E, Kind::U16, 1, 9999);
            f!("MP", 0x30, Kind::U16, 0, 999);
            f!("Base max MP", 0x32, Kind::U16, 0, 999);
            f!("Max HP", 0x38, Kind::U16, 1, 9999);
            f!("Max MP", 0x3A, Kind::U16, 0, 999);
            f!("Experience", 0x3C, Kind::U32, 0, 99_999_999);
            let q = |k: &str| [sl, "Party", who.as_str(), k].map(|x| x.to_string());
            let (lo, hi) = weapon_range(id as u8);
            let mut weapons = equipment(lo..=hi, 128, false);
            if !weapons.iter().any(|(_, v)| *v == u64::from(d[r + 0x1C])) {
                weapons = equipment(0..=127, 128, false);
            }
            let path = q("Weapon");
            b.pick(&path.each_ref().map(String::as_str), r + 0x1C, Kind::U8, &weapons);
            let path = q("Armor");
            b.pick(&path.each_ref().map(String::as_str), r + 0x1D, Kind::U8, &equipment(0..=31, 256, true));
            let path = q("Accessory");
            b.pick(&path.each_ref().map(String::as_str), r + 0x1E, Kind::U8, &equipment(0..=31, 288, true));
            // Materia already set in the weapon's and armor's slots (how many slots the equipment
            // has is the game's table, so empty slots are left alone).
            for (list, base) in [("Weapon materia", 0x40), ("Armor materia", 0x60)] {
                for n in 0..8 {
                    let at = r + base + 4 * n;
                    let row = format!("Slot {}", n + 1);
                    let path = [sl, "Party", who.as_str(), list, row.as_str(), "Type"];
                    if d[at] != 0xFF && b.pick(&path, at, Kind::U8, &types).is_some() {
                        b.bits(&[sl, "Party", who.as_str(), list, row.as_str(), "AP"], at, Kind::U32, 8, 24, 0, 0, 0xFF_FFFF);
                    }
                }
            }
        }
    }
    Ok(b.finish("Final Fantasy VII save", Checksum::Custom(fix_checksums))
        .with_note(crate::i18n::tx("Each slot's checksum is updated when you save. Max HP/MP are recalculated by the game from level and equipment when needed.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_matches_reference() {
        // CRC-16 (0x1021, init and final xor 0xFFFF) of "123456789".
        assert_eq!(crc(b"123456789"), 0xD64E);
    }

    #[test]
    fn items_and_materia_change_only_their_own_bits() {
        let mut d = vec![0u8; HEADER + SLOTS * SLOT];
        let s = HEADER;
        d[s + INVENTORY..s + INVENTORY + 640].fill(0xFF);
        d[s + MATERIA_AT..s + MATERIA_AT + 800].fill(0xFF);
        // Potion x5, an empty entry, Hi-Potion x2; Fire materia with 100 AP.
        d[s + INVENTORY..s + INVENTORY + 2].copy_from_slice(&(5u16 << 9).to_le_bytes());
        d[s + INVENTORY + 4..s + INVENTORY + 6].copy_from_slice(&(1u16 | 2 << 9).to_le_bytes());
        d[s + MATERIA_AT..s + MATERIA_AT + 4].copy_from_slice(&[0x31, 100, 0, 0]);
        fix_checksums(&mut d);
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Slot 1/Items").unwrap().as_object().unwrap().len(), 2);
        assert_eq!(doc.view.pointer("/Slot 1/Materia/001/Type").unwrap(), "Fire");
        assert_eq!(doc.view.pointer("/Slot 1/Materia/001/AP").unwrap(), 100);
        assert!(doc.set("/Slot 1/Items/Hi-Potion", serde_json::Value::from(100)).is_err());
        doc.set("/Slot 1/Items/Hi-Potion", serde_json::Value::from(99)).unwrap();
        doc.set("/Slot 1/Materia/001/AP", serde_json::Value::from(35000)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out));
        assert_eq!(u16::from_le_bytes([out[s + INVENTORY + 4], out[s + INVENTORY + 5]]), 1 | 99 << 9);
        assert_eq!(out[s + MATERIA_AT..s + MATERIA_AT + 4], [0x31, 0xB8, 0x88, 0]);
        assert_eq!(out[s + INVENTORY..s + INVENTORY + 4], d[s + INVENTORY..s + INVENTORY + 4]);
        assert!(out[HEADER + SLOT..].iter().all(|&b| b == 0), "empty slots stay untouched");
    }

    #[test]
    fn equipment_and_equipped_materia_are_edited_in_place() {
        let mut d = vec![0u8; HEADER + SLOTS * SLOT];
        let s = HEADER;
        let r = s + 0x54;
        d[s + MATERIA_AT..s + MATERIA_AT + 800].fill(0xFF);
        d[r + 0x40..r + 0x80].fill(0xFF);
        d[r + 0x10] = 0xFF; // no name: Cloud
        d[r + 0x1C] = 3; // Butterfly Edge
        d[r + 0x1D] = 0xFF;
        d[r + 0x1E] = 0xFF;
        d[r + 0x40..r + 0x44].copy_from_slice(&[0x31, 5, 0, 0]);
        fix_checksums(&mut d);
        let mut doc = parse(&d).unwrap();
        let who = "/Slot 1/Party/Cloud";
        assert_eq!(doc.view.pointer(&format!("{who}/Weapon")).unwrap(), "Butterfly Edge");
        assert_eq!(doc.view.pointer(&format!("{who}/Accessory")).unwrap(), "None");
        assert_eq!(doc.view.pointer(&format!("{who}/Weapon materia/Slot 1/Type")).unwrap(), "Fire");
        assert!(doc.view.pointer(&format!("{who}/Weapon materia/Slot 2")).is_none());
        doc.set(&format!("{who}/Armor"), serde_json::Value::from("Mystile")).unwrap();
        doc.set(&format!("{who}/Weapon materia/Slot 1/Type"), serde_json::Value::from("Ice")).unwrap();
        assert!(doc.set(&format!("{who}/Weapon"), serde_json::Value::from("Gatling Gun")).is_err());
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out));
        assert_eq!((out[r + 0x1C], out[r + 0x1D], out[r + 0x1E]), (3, 28, 0xFF));
        assert_eq!(out[r + 0x40..r + 0x44], [0x32, 5, 0, 0]);
    }

    /// Research aid: SAVE_EDITOR_FF7 = a save00.ff7 to read.
    #[test]
    #[ignore]
    fn real_save() {
        let d = std::fs::read(std::env::var("SAVE_EDITOR_FF7").unwrap()).unwrap();
        let mut doc = parse(&d).unwrap();
        println!("{}", serde_json::to_string_pretty(&doc.view.pointer("/Slot 1/Party/Cloud").unwrap()).unwrap());
        println!("{}", serde_json::to_string_pretty(&doc.view.pointer("/Slot 1/Materia/001").unwrap()).unwrap());
        assert_eq!(doc.to_bytes().unwrap(), d);
        let w = doc.view.pointer("/Slot 1/Party/Cloud/Weapon").unwrap().clone();
        doc.set("/Slot 1/Party/Cloud/Weapon", serde_json::Value::from("Ultima Weapon")).unwrap();
        assert!(doc.set("/Slot 1/Party/Cloud/Weapon", serde_json::Value::from("Leather Glove")).is_err());
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out));
        assert_eq!(out[HEADER + 0x54 + 0x1C], 15, "{w}");
        let mut doc = parse(&d).unwrap();
        doc.set("/Slot 1/Gil", serde_json::Value::from(5000)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out));
        assert_eq!(u32::from_le_bytes(out[HEADER + 0x20..HEADER + 0x24].try_into().unwrap()), 5000);
    }
}
