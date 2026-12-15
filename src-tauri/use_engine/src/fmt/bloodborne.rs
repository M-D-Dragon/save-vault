//! Bloodborne (a decrypted PS4 save or a shadPS4 save, about 1.25 MB). The file is plain binary and has no
//! checksum once it is decrypted. Everything is found relative to the character name, whose place follows from the
//! appearance block (`FACE`): the inventory starts 34028 + 4 bytes before the block's data and the name 469 bytes
//! before the inventory. Stats sit at fixed distances from the name, the item slots are 16 bytes (a slot number,
//! the item's two id words, the count at +12), the play time (milliseconds) is the word at 0x08.
//!
//! The offsets and the item list follow Bloodborne-save-editor by Noxde (GPL-3.0), ported here with its credit.
//! Health and stamina are shown but not edited: the game keeps current, maximum and base values that include
//! rune bonuses, and the base would have to be written together with the other two.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Bloodborne save";

const NAME_TO_INV: usize = 469;
const INV_TO_STORAGE: usize = 34268;
const SLOTS: usize = 1983;
const STORAGE_SLOTS: usize = 1984;
const NAME_TO_AOB: usize = 68545;
const NG: usize = 68831;
const ITEMS: &str = include_str!("data/bloodborne_items.tsv");

/// Where the character name starts (one byte before its first letter), found from the `FACE` appearance block.
fn name_at(d: &[u8]) -> Option<usize> {
    if d.len() < 0x20000 || d.len() > 0x400000 {
        return None;
    }
    let face = d.get(0xF000..d.len() - 4)?.windows(4).position(|w| w == b"FACE")? + 0xF000;
    let inv = (face + 4).checked_sub(4 + 34028)?;
    let name = inv.checked_sub(NAME_TO_INV)?;
    // The storage, the flags and the last stat must lie inside the file.
    (name + NAME_TO_AOB + 364 <= d.len() && inv + INV_TO_STORAGE + STORAGE_SLOTS * 16 <= d.len() && name >= 160).then_some(name)
}

fn word(d: &[u8], at: usize) -> u32 {
    d.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn text(d: &[u8], name: usize) -> Option<String> {
    let mut s = String::new();
    for i in 0..16 {
        let c = *d.get(name + 1 + 2 * i)?;
        if c == 0 {
            break;
        }
        if !(0x20..0x7f).contains(&c) {
            return None;
        }
        s.push(c as char);
    }
    (!s.is_empty()).then_some(s)
}

/// The six attributes (vitality to arcane) must each be 1 to 99 and the level at least as large as the
/// lowest possible one; the name must read as text.
fn stats_ok(d: &[u8], name: usize) -> bool {
    let at = |rel: isize| word(d, (name as isize + rel) as usize);
    [-103, -95, -79, -71, -63, -55].iter().all(|&r| (1..=99).contains(&at(r))) && (1..=9999).contains(&at(-23)) && text(d, name).is_some()
}

pub fn looks(d: &[u8]) -> bool {
    name_at(d).is_some_and(|n| stats_ok(d, n))
}

/// The consumable and material slots of one box: (slot start, item id, count).
fn slots(d: &[u8], start: usize, count: usize) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    for i in 0..count {
        let at = start + i * 16;
        if d.get(at + 7) == Some(&0xB0) && d.get(at + 11) == Some(&0x40) {
            let id = u32::from_le_bytes([d[at + 8], d[at + 9], d[at + 10], 0]);
            out.push((at, id));
        }
    }
    out
}

fn item_name(id: u32) -> Option<&'static str> {
    ITEMS.lines().find_map(|l| {
        let (i, n) = l.split_once('\t')?;
        (i.parse::<u32>().ok()? == id).then_some(n)
    })
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let name = name_at(d).filter(|&n| stats_ok(d, n)).ok_or("not a Bloodborne save")?;
    let at = |rel: isize| (name as isize + rel) as usize;
    let mut b = Builder::new(d);
    b.info(&["Hunter", "Name"], text(d, name).unwrap_or_default());
    b.ranged(&["Hunter", "Level"], at(-23), Kind::U32, 1, 9999);
    b.ranged(&["Hunter", "Blood Echoes"], at(-19), Kind::U32, 0, 4_000_000_000);
    b.ranged(&["Hunter", "Insight"], at(-35), Kind::U32, 0, 9999);
    // Current, maximum and base values: the base one is the character's own.
    b.info(&["Hunter", "Health"], word(d, at(-139)));
    b.info(&["Hunter", "Stamina"], word(d, at(-111)));
    for (n, rel) in [("Vitality", -103), ("Endurance", -95), ("Strength", -79), ("Skill", -71), ("Bloodtinge", -63), ("Arcane", -55)] {
        b.ranged(&["Attributes", n], at(rel), Kind::U32, 1, 99);
    }
    b.info(&["Hunter", "Play time (hours)"], (word(d, 8) as f64 / 3_600_000.0 * 100.0).round() / 100.0);
    b.info(&["Hunter", "Deaths"], word(d, name + NAME_TO_AOB + 360));
    if d.get(name + NG).is_some_and(|&v| v <= 7) {
        b.ranged(&["Hunter", "New Game cycle"], name + NG, Kind::U8, 0, 7);
    }
    let inv = name + NAME_TO_INV;
    for (title, start, count) in [("Items", inv, SLOTS), ("Storage", inv + INV_TO_STORAGE, STORAGE_SLOTS)] {
        let mut seen = std::collections::HashSet::new();
        for (slot, id) in slots(d, start, count) {
            let Some(label) = item_name(id) else { continue };
            // One entry per item id: a second slot of the same item is left alone.
            if seen.insert(id) {
                b.ranged(&[title, label], slot + 12, Kind::U32, 0, 999);
            }
        }
    }
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. This is a decrypted save: the PS4 file must be decrypted first, or it is a shadPS4 save. Changing a real PlayStation Network profile and going online can get the account banned.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(level: u32, vit: u32, echoes: u32, vials: u32) -> Vec<u8> {
        let name = 0x8777;
        let inv = name + NAME_TO_INV;
        let face = inv + 34028 + 4 - 4;
        let mut d = vec![0u8; 0x130000];
        d[8..12].copy_from_slice(&3_600_000u32.to_le_bytes());
        for (i, c) in b"Player".iter().enumerate() {
            d[name + 1 + 2 * i] = *c;
        }
        let put = |d: &mut Vec<u8>, rel: isize, v: u32| {
            let at = (name as isize + rel) as usize;
            d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        };
        put(&mut d, -23, level);
        put(&mut d, -19, echoes);
        put(&mut d, -35, 40);
        put(&mut d, -139, 500);
        for r in [-103, -95, -79, -71, -63, -55] {
            put(&mut d, r, vit);
        }
        d[face..face + 4].copy_from_slice(b"FACE");
        // Slot 72: item 1000 (Blood Vial), as a consumable.
        let s = inv + 0x80;
        d[s] = 72;
        d[s + 4..s + 8].copy_from_slice(&[0, 0, 0, 0xB0]);
        d[s + 8..s + 12].copy_from_slice(&[0xE8, 0x03, 0, 0x40]);
        d[s + 12..s + 16].copy_from_slice(&vials.to_le_bytes());
        d
    }

    #[test]
    fn opens_edits_and_leaves_the_rest() {
        let d = made(100, 20, 5000, 7);
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Hunter/Name").unwrap(), "Player");
        assert_eq!(doc.view.pointer("/Hunter/Blood Echoes").unwrap(), 5000);
        assert_eq!(doc.view.pointer("/Hunter/Health").unwrap(), 500);
        assert_eq!(doc.view.pointer("/Items/Blood Vial").unwrap(), 7);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Items/Blood Vial", serde_json::Value::from(20)).unwrap();
        doc.set("/Hunter/Blood Echoes", serde_json::Value::from(999_999)).unwrap();
        doc.set("/Attributes/Arcane", serde_json::Value::from(50)).unwrap();
        assert!(doc.set("/Attributes/Arcane", serde_json::Value::from(100)).is_err());
        let out = doc.to_bytes().unwrap();
        let mut want = made(100, 20, 999_999, 20);
        let name = 0x8777;
        want[name - 55..name - 51].copy_from_slice(&50u32.to_le_bytes());
        assert_eq!(out, want);
    }

    #[test]
    fn other_files_are_not_opened() {
        assert!(!looks(&vec![0u8; 0x130000]));
        let mut d = made(100, 20, 1, 1);
        d[0x8777 - 103] = 0;
        d[0x8777 - 102] = 0;
        assert!(!looks(&d));
        assert!(parse(&d).is_err());
    }

    #[test]
    fn sample_saves_round_trip_and_edit() {
        let Ok(dir) = std::env::var("BLOODBORNE_SAMPLES") else { return };
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let d = std::fs::read(f.path()).unwrap();
            if !looks(&d) {
                continue;
            }
            let mut doc = parse(&d).unwrap();
            eprintln!("{:?} {:?}", f.path(), doc.view);
            assert_eq!(doc.to_bytes().unwrap(), d);
            doc.set("/Hunter/Blood Echoes", serde_json::Value::from(123_456)).unwrap();
            let out = doc.to_bytes().unwrap();
            assert_eq!(out.len(), d.len());
            assert_eq!(parse(&out).unwrap().view.pointer("/Hunter/Blood Echoes").unwrap(), 123_456);
        }
    }
}
