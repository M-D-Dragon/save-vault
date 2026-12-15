//! The Legend of Zelda: Tears of the Kingdom `progress.sav` (Switch or emulator, decrypted;
//! about 2.3 MB, little-endian): the magic 0x01020304, then from 0x28 pairs of a 32-bit value
//! hash and its 32-bit value up to the hash 0xa3db7114. Arrays (the pouches) are kept after
//! that table and the table's value is the array's position: a count, then the elements
//! (names are 64-byte strings, amounts are 32-bit numbers).
//!
//! Hashes (MurmurHash3 of the variable's name), item ids, English names and limits after
//! marcrobledo/savegame-editors (MIT; see THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use std::collections::HashMap;

pub const KIND: &str = "Tears of the Kingdom save";
const MAGIC: u32 = 0x0102_0304;
const TABLE: usize = 0x28;
const TABLE_END_HASH: u32 = 0xa3db_7114;

const MAX_LIFE: u32 = 0xfbe0_1da1;
const RUPEES: u32 = 0xa779_21d7;
const MAX_STAMINA: u32 = 0xf921_2c74;
const MAX_ENERGY: u32 = 0xafd0_1d68;
const PONY_POINTS: u32 = 0x15ec_5858;
const MATERIAL_NAMES: u32 = 0xd96e_bf12;
const MATERIAL_STOCK: u32 = 0xde2d_8500;
const ARROW_NAMES: u32 = 0x24dd_3262;
const ARROW_STOCK: u32 = 0x53b2_7d94;

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

/// Where each hash's value sits, for every pair of the table; None if the file is not a
/// Tears of the Kingdom save.
fn table(d: &[u8]) -> Option<HashMap<u32, usize>> {
    if !(2_000_000..4_194_304).contains(&d.len()) || u32_at(d, 0)? != MAGIC {
        return None;
    }
    let mut map = HashMap::new();
    let mut i = TABLE;
    loop {
        let h = u32_at(d, i)?;
        map.insert(h, i + 4);
        if h == TABLE_END_HASH {
            break;
        }
        i += 8;
    }
    [MAX_LIFE, RUPEES, MAX_STAMINA, MAX_ENERGY, MATERIAL_NAMES, MATERIAL_STOCK].iter().all(|h| map.contains_key(h)).then_some(map)
}

pub fn looks(d: &[u8]) -> bool {
    table(d).is_some()
}

/// Position of an array's first element and its count.
fn array(d: &[u8], map: &HashMap<u32, usize>, hash: u32) -> Option<(usize, usize)> {
    let at = u32_at(d, *map.get(&hash)?)? as usize;
    let n = u32_at(d, at)? as usize;
    (at + 4 + n.min(100_000) * 4 <= d.len() && n <= 4096).then_some((at + 4, n))
}

fn item_name(d: &[u8], at: usize) -> Option<String> {
    let raw = d.get(at..at + 0x40)?;
    let end = raw.iter().position(|&b| b == 0).unwrap_or(0x40);
    let s = std::str::from_utf8(&raw[..end]).ok()?;
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then(|| s.to_string())
}

/// Highest amount the game keeps of a pouch item.
fn cap(id: &str) -> i64 {
    match id {
        "Item_Ore_L" | "Item_Ore_M" | "Energy_Material_01" => 999_999,
        _ => 999,
    }
}

fn pouch(b: &mut Builder, d: &[u8], map: &HashMap<u32, usize>, group: &str, names: u32, stock: u32) {
    let (Some((n_at, n)), Some((s_at, s))) = (array(d, map, names), array(d, map, stock)) else { return };
    let mut seen = std::collections::HashSet::new();
    for i in 0..n.min(s) {
        let Some(id) = item_name(d, n_at + i * 0x40) else { continue };
        if seen.insert(id.clone()) {
            b.ranged(&[group, &id, "Quantity"], s_at + i * 4, Kind::U32, 0, cap(&id));
        }
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let map = table(d).ok_or("not a Tears of the Kingdom save")?;
    let mut b = Builder::new(d);
    let at = |h: u32| map.get(&h).copied();
    if let Some(p) = at(RUPEES) {
        b.ranged(&["Player", "Rupees"], p, Kind::U32, 0, 999_999);
    }
    if let Some(p) = at(MAX_LIFE) {
        b.ranged(&["Player", "Max hearts (4 per heart)"], p, Kind::U32, 4, 160);
    }
    if let Some(p) = at(MAX_STAMINA) {
        b.ranged(&["Player", "Max stamina (1000 per wheel)"], p, Kind::F32Int, 1000, 3000);
    }
    if let Some(p) = at(MAX_ENERGY) {
        b.ranged(&["Player", "Battery size"], p, Kind::F32Int, 3000, 48_000);
    }
    if let Some(p) = at(PONY_POINTS) {
        b.ranged(&["Player", "Pony points"], p, Kind::U32, 0, 999_999);
    }
    pouch(&mut b, d, &map, "Materials", MATERIAL_NAMES, MATERIAL_STOCK);
    pouch(&mut b, d, &map, "Arrows", ARROW_NAMES, ARROW_STOCK);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game or emulator first. Weapons, armour, food, key items and the map are not edited. Item names show in English.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 2_307_656];
        d[..4].copy_from_slice(&MAGIC.to_le_bytes());
        let pairs = [(MAX_LIFE, 40u32), (RUPEES, 500), (MAX_STAMINA, 1000f32.to_bits()), (MAX_ENERGY, 3000f32.to_bits()), (PONY_POINTS, 7), (MATERIAL_NAMES, 0x40000), (MATERIAL_STOCK, 0x50000), (TABLE_END_HASH, 0)];
        for (k, (h, v)) in pairs.iter().enumerate() {
            d[TABLE + k * 8..TABLE + k * 8 + 4].copy_from_slice(&h.to_le_bytes());
            d[TABLE + k * 8 + 4..TABLE + k * 8 + 8].copy_from_slice(&v.to_le_bytes());
        }
        d[0x40000..0x40004].copy_from_slice(&2u32.to_le_bytes());
        d[0x40004..0x4000e].copy_from_slice(b"Item_Ore_L");
        d[0x40044..0x4004e].copy_from_slice(b"BombFruit\0");
        d[0x50000..0x50004].copy_from_slice(&2u32.to_le_bytes());
        d[0x50004..0x50008].copy_from_slice(&3427u32.to_le_bytes());
        d[0x50008..0x5000c].copy_from_slice(&105u32.to_le_bytes());
        d
    }

    #[test]
    fn edits_by_hash_and_pouch() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Player/Rupees", 999.into()).unwrap();
        doc.set("/Materials/BombFruit/Quantity", 999.into()).unwrap();
        doc.set("/Player/Max stamina (1000 per wheel)", 3000.into()).unwrap();
        assert!(doc.set("/Materials/BombFruit/Quantity", 1000.into()).is_err());
        doc.set("/Materials/Item_Ore_L/Quantity", 5000.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(u32_at(&out, TABLE + 12), Some(999));
        assert_eq!(u32_at(&out, 0x50008), Some(999));
        assert_eq!(u32_at(&out, 0x50004), Some(5000));
        assert_eq!(f32::from_bits(u32_at(&out, TABLE + 20).unwrap()), 3000.0);
        assert_eq!(out.len(), d.len());
    }

    #[test]
    fn rejects_other_files() {
        assert!(!looks(&[0u8; 2_307_656]));
        assert!(!looks(b"short"));
    }
}
