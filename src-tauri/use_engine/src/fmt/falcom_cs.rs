//! The Legend of Heroes: Trails of Cold Steel III (`saveNNN.dat`, 1,311,424 bytes) and IV
//! (`saveNNN.dat` / `autosaveNN.dat`, 1,463,976 bytes), the PC releases. Both start with a
//! version word pair, the file length at 8 and, in Cold Steel IV, a CRC-32 at 12 (the CRC-32 register
//! starts at the body length and is not complemented at the end, over everything after the first 16 bytes). The bag
//! is a table of 32-byte records: item id, count, then zeros, ended by a record with id 9999.
//! Offsets and the checksum recipe follow the public Cold Steel III and IV inventory editors
//! (MIT) and the SenPatcher checksum tool; the code here is written for this editor.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use std::collections::HashSet;

pub const KIND_CS3: &str = "Trails of Cold Steel III save";
pub const KIND_CS4: &str = "Trails of Cold Steel IV save";

const CS3_SIZE: usize = 0x1402C0;
const CS3_TABLE: usize = 0x365A0;
const CS3_SLOTS: usize = 6144;
const CS4_SIZE: usize = 0x1656A8;
const CS4_TABLE: usize = 0x36F1C;
const CS4_SLOTS: usize = 2048;
const RECORD: usize = 32;
const EMPTY: u16 = 9999;

fn u16at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

fn u32at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

/// Falcom's checksum: CRC-32 over `d[16..]` with the body length as the starting value
/// and no final complement.
pub fn checksum(d: &[u8]) -> u32 {
    let mut crc = d.len() as u32 - 16;
    let table = crc32_table();
    for b in &d[16..] {
        crc = table[((crc ^ *b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

fn crc32_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, e) in t.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *e = c;
    }
    t
}

fn header_ok(d: &[u8], size: usize, version: [u32; 2]) -> bool {
    d.len() == size && u32at(d, 0) == version[0] && u32at(d, 4) == version[1] && u32at(d, 8) as usize == size
}

pub fn looks_cs3(d: &[u8]) -> bool {
    header_ok(d, CS3_SIZE, [2, 1]) && first_is_item(d, CS3_TABLE)
}

pub fn looks_cs4(d: &[u8]) -> bool {
    header_ok(d, CS4_SIZE, [3, 2]) && first_is_item(d, CS4_TABLE) && u32at(d, 12) == checksum(d)
}

fn first_is_item(d: &[u8], table: usize) -> bool {
    // The bag starts at id 0 or, in a fresh save, is empty; the record after the bag's end is
    // all zero apart from the id word, and a record never has data past its count.
    let id = u16at(d, table);
    (id < 5000 || id == EMPTY) && d[table + 4..table + RECORD].iter().all(|b| *b == 0)
}

fn max_count(cs4: bool, id: u16) -> i64 {
    // U-Material stacks to 999 in Cold Steel IV.
    if cs4 && id == 60 {
        999
    } else {
        99
    }
}

fn walk(d: &[u8], table: usize, slots: usize, cs4: bool, kind: &str) -> Result<TreeDoc, String> {
    let mut b = Builder::new(d);
    let mut seen = HashSet::new();
    for s in 0..slots {
        let at = table + s * RECORD;
        let id = u16at(d, at);
        if id == EMPTY {
            break;
        }
        if !seen.insert(id) {
            continue;
        }
        let name = format!("Item {id}");
        b.ranged(&["Items", &name], at + 2, Kind::U16, 0, max_count(cs4, id));
    }
    if b.is_empty() {
        return Err("the bag is empty".into());
    }
    let doc = if cs4 { b.finish(kind, Checksum::Custom(fix_cs4)) } else { b.finish(kind, Checksum::None) };
    Ok(doc.with_note(crate::i18n::tx("Close the game first. Counts of items already in the bag are edited by item number; the game's item names are not in the save. Setting a count to 0 leaves the slot in the bag.")))
}

fn fix_cs4(d: &mut Vec<u8>) {
    if d.len() == CS4_SIZE {
        let c = checksum(d);
        d[12..16].copy_from_slice(&c.to_le_bytes());
    }
}

pub fn parse_cs3(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks_cs3(d) {
        return Err("not a Trails of Cold Steel III save".into());
    }
    walk(d, CS3_TABLE, CS3_SLOTS, false, KIND_CS3)
}

pub fn parse_cs4(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks_cs4(d) {
        return Err("not a Trails of Cold Steel IV save".into());
    }
    walk(d, CS4_TABLE, CS4_SLOTS, true, KIND_CS4)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(cs4: bool) -> Vec<u8> {
        let (size, table, ver) = if cs4 { (CS4_SIZE, CS4_TABLE, [3u32, 2]) } else { (CS3_SIZE, CS3_TABLE, [2u32, 1]) };
        let mut d = vec![0u8; size];
        d[..4].copy_from_slice(&ver[0].to_le_bytes());
        d[4..8].copy_from_slice(&ver[1].to_le_bytes());
        d[8..12].copy_from_slice(&(size as u32).to_le_bytes());
        for (i, (id, n)) in [(0u16, 5u16), (60, 40), (152, 1)].iter().enumerate() {
            d[table + i * RECORD..table + i * RECORD + 2].copy_from_slice(&id.to_le_bytes());
            d[table + i * RECORD + 2..table + i * RECORD + 4].copy_from_slice(&n.to_le_bytes());
        }
        d[table + 3 * RECORD..table + 3 * RECORD + 2].copy_from_slice(&EMPTY.to_le_bytes());
        if cs4 {
            let c = checksum(&d);
            d[12..16].copy_from_slice(&c.to_le_bytes());
        }
        d
    }

    #[test]
    fn checksum_matches_the_value_a_known_implementation_gives() {
        // 0x3B618012: the same bytes through zlib's crc32 with the seed (length - 16) ^ 0xFFFFFFFF, complemented.
        assert_eq!(checksum(&made(true)), 0x3B61_8012);
    }

    #[test]
    fn cs3_bag_edits_in_place() {
        let d = made(false);
        assert!(looks_cs3(&d) && !looks_cs4(&d));
        let mut doc = parse_cs3(&d).unwrap();
        assert_eq!(doc.view.pointer("/Items/Item 0").unwrap(), 5);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Items/Item 152", serde_json::Value::from(99)).unwrap();
        assert!(doc.set("/Items/Item 152", serde_json::Value::from(100)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        assert_eq!(out.iter().zip(&d).filter(|(a, b)| a != b).count(), 1);
    }

    #[test]
    fn cs4_writes_its_checksum_and_allows_999_u_material() {
        let d = made(true);
        assert!(looks_cs4(&d));
        let mut doc = parse_cs4(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Items/Item 60", serde_json::Value::from(999)).unwrap();
        assert!(doc.set("/Items/Item 0", serde_json::Value::from(999)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(u32at(&out, 12), checksum(&out));
        assert_ne!(out, d);
        assert!(looks_cs4(&out));
    }

    #[test]
    fn a_bad_checksum_is_not_taken() {
        let mut d = made(true);
        d[12] ^= 1;
        assert!(!looks_cs4(&d));
        assert!(!looks_cs3(&vec![0u8; CS3_SIZE]));
    }
}
