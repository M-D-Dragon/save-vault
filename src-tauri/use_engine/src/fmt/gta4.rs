//! Grand Theft Auto IV (PC): `SGTA400` … `SGTA414`, uncompressed. A 0x110-byte header (version, size,
//! `SAVE` at 0x0C, the last mission's name in UTF-16), then 32 sections that each start with `BLOCK` and the
//! section's size (counted from the `B`), then a u32 sum of every byte before it, then a short end block.
//!
//! Where the values sit follows the public documentation of the layout (facts); the offsets were checked
//! against a public save. Offsets below are counted from a section's size word (5 bytes into the section),
//! as the documentation counts them.
//!
//! The sum is kept right by adding the change in the bytes before it to the stored value, so whatever the
//! game puts in the size word while it adds up the bytes stays accounted for.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "GTA IV save";
const HEADER: usize = 0x110;
const MARK: &[u8] = b"BLOCK";
const BLOCKS: usize = 32;

/// Weapon ids from the public weapon list, named as the game's statistics name them.
const WEAPONS: [(u32, &str); 19] = [
    (0, "Unarmed"), (1, "Baseball bat"), (2, "Pool cue"), (3, "Knife"), (4, "Grenade"), (5, "Molotov cocktail"), (6, "Rocket"),
    (7, "Pistol"), (9, "Combat pistol"), (10, "Pump shotgun"), (11, "Combat shotgun"), (12, "Micro-SMG"), (13, "SMG"),
    (14, "Assault rifle"), (15, "Carbine rifle"), (16, "Combat sniper"), (17, "Sniper rifle"), (18, "RPG"), (20, "Minigun"),
];

/// Statistics shown on the screen: (label, id). Ids up to 252 are floats, the rest integers.
const STATS: [(&str, usize); 6] = [
    ("Progress", 0), ("Missions passed", 253), ("Days passed", 260), ("People killed", 257), ("Times busted", 419), ("Unique stunt jumps found", 269),
];

fn u32_at(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Start of each section, and where the sum is kept (right after the last section).
fn blocks(d: &[u8]) -> Option<(Vec<usize>, usize)> {
    if d.len() < HEADER + BLOCKS * 9 + 4 || d.get(12..16) != Some(b"SAVE") {
        return None;
    }
    let mut v = Vec::with_capacity(BLOCKS);
    let mut at = HEADER;
    for _ in 0..BLOCKS {
        if d.get(at..at + 5) != Some(MARK) {
            return None;
        }
        let n = u32_at(d, at + 5)?;
        if n < 9 {
            return None;
        }
        v.push(at);
        at = at.checked_add(n)?;
    }
    (at + 4 <= d.len()).then_some((v, at))
}

/// The player section: 0xD9 bytes long, with the player info's own size (192) at 0x10.
fn player(d: &[u8], bl: &[usize]) -> Option<usize> {
    let p = bl[1];
    (u32_at(d, p + 5)? == 0xD9 && u32_at(d, p + 5 + 0x10)? == 192).then_some(p + 5)
}

pub fn looks(d: &[u8]) -> bool {
    blocks(d).is_some_and(|(bl, _)| player(d, &bl).is_some())
}

fn sum(d: &[u8]) -> u32 {
    d.iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)))
}

/// Puts the edited bytes back: the stored sum moves by however much the bytes before it changed.
fn put(orig: &[u8], edited: &[u8]) -> Vec<u8> {
    let Some((_, at)) = blocks(orig) else { return vec![] };
    if edited.len() != orig.len() || blocks(edited).map(|(_, a)| a) != Some(at) {
        return vec![];
    }
    let Some(old) = u32_at(orig, at) else { return vec![] };
    let new = (old as u32).wrapping_sub(sum(&orig[..at])).wrapping_add(sum(&edited[..at]));
    let mut out = edited.to_vec();
    out[at..at + 4].copy_from_slice(&new.to_le_bytes());
    out
}

fn weapon_name(id: u32) -> String {
    WEAPONS.iter().find(|w| w.0 == id).map_or_else(|| format!("Weapon {id}"), |w| w.1.to_string())
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (bl, _) = blocks(d).ok_or("not a GTA IV save")?;
    let pl = player(d, &bl).ok_or("the player section of this GTA IV save is not the known layout")?;
    let info = pl + 0x14;
    let mut b = Builder::new(d);
    let g = "Player";
    let name: Vec<u16> = d[0x10..HEADER].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    let name = String::from_utf16_lossy(&name);
    b.info(&[g, "Save name"], name.clone());
    b.ranged(&[g, "Money"], info + 8, Kind::I32, 0, 999_999_999);
    b.mirror(&[g, "Money"], info + 0x10);
    let max_health = u32::from(u16::from_le_bytes([d[info + 0x24], d[info + 0x25]]));
    let max_armour = u32::from(u16::from_le_bytes([d[info + 0x26], d[info + 0x27]]));
    b.ranged(&[g, "Health"], info + 0x50, Kind::F32Int, 0, i64::from(max_health.max(200)));
    b.ranged(&[g, "Armor"], info + 0x54, Kind::F32Int, 0, i64::from(max_armour.max(100)));
    b.info(&[g, "Maximum health"], max_health);
    for slot in 0..10 {
        let Some(id) = u32_at(d, info + 0x5c + 4 * slot) else { continue };
        if id == 0 {
            continue;
        }
        let row = format!("Slot {slot}");
        b.info(&["Weapons", &row, "Weapon"], weapon_name(id as u32));
        b.ranged(&["Weapons", &row, "Ammo"], info + 0x84 + 2 * slot, Kind::U16, 0, 65_535);
    }
    // Statistics: the episodes reuse the ids for other things, so they are shown for Niko's saves only.
    let episode = name.starts_with("TLAD - ") || name.starts_with("TBoGT - ");
    let st = bl[13] + 5;
    let start = match u32_at(d, st) {
        // The section sizes of the two documented layouts (before and from 1.2.0.43), `BLOCK` and the size word included.
        Some(0x1729) => Some(st + 0x54),
        Some(0x1741) => Some(st + 0x6C),
        _ => None,
    };
    if let (Some(start), false) = (start, episode) {
        for (label, id) in STATS {
            let at = start + 4 * id;
            let Some(raw) = d.get(at..at + 4) else { continue };
            let raw: [u8; 4] = raw.try_into().map_err(|_| "short statistics section")?;
            let v = if id <= 252 { serde_json::Value::from(f32::from_le_bytes(raw).round() as i64) } else { serde_json::Value::from(i32::from_le_bytes(raw)) };
            b.info(&["Statistics", label], v);
        }
        if let Some(raw) = d.get(start + 4 * 44..start + 4 * 45) {
            let ms = f32::from_le_bytes(raw.try_into().map_err(|_| "short statistics section")?);
            b.info(&["Statistics", "Hours played"], (f64::from(ms) / 3_600_000.0 * 10.0).round() / 10.0);
        }
    }
    b.inside(d, put);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. The save's checksum is rewritten. Money is kept twice (the amount and the figure on screen); both are set.")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// A save laid out like the game's: header, 32 sections (the player one with its real size and
    /// the statistics one in the older layout), the sum and a short end block.
    fn sample() -> Vec<u8> {
        let mut d = vec![0u8; HEADER];
        d[0] = 0x39;
        d[12..16].copy_from_slice(b"SAVE");
        for (i, c) in "Player".encode_utf16().enumerate() {
            d[0x10 + 2 * i..0x12 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
        for i in 0..BLOCKS {
            let n: usize = match i {
                1 => 0xD9,
                13 => 0x1729,
                _ => 9 + 16,
            };
            let at = d.len();
            d.extend_from_slice(MARK);
            d.extend_from_slice(&(n as u32).to_le_bytes());
            d.resize(at + n, 0);
            if i == 1 {
                let s = at + 5;
                d[s + 0x10..s + 0x14].copy_from_slice(&192u32.to_le_bytes());
                let info = s + 0x14;
                d[info + 8..info + 12].copy_from_slice(&1234u32.to_le_bytes());
                d[info + 0x10..info + 0x14].copy_from_slice(&1234u32.to_le_bytes());
                d[info + 0x24..info + 0x26].copy_from_slice(&200u16.to_le_bytes());
                d[info + 0x26..info + 0x28].copy_from_slice(&100u16.to_le_bytes());
                d[info + 0x50..info + 0x54].copy_from_slice(&150f32.to_le_bytes());
                d[info + 0x5c + 8..info + 0x5c + 12].copy_from_slice(&9u32.to_le_bytes());
                d[info + 0x84 + 4..info + 0x84 + 6].copy_from_slice(&30u16.to_le_bytes());
            }
            if i == 13 {
                let st = at + 5 + 0x54;
                d[st..st + 4].copy_from_slice(&55.0f32.to_le_bytes());
                d[st + 4 * 260..st + 4 * 261].copy_from_slice(&42u32.to_le_bytes());
            }
        }
        let at = d.len();
        d.extend_from_slice(&[0; 4]);
        d.extend_from_slice(b"END\0");
        d.extend_from_slice(&[0xCD; 8]);
        let len = d.len() as u32;
        d[4..8].copy_from_slice(&len.to_le_bytes());
        // The game adds the bytes up with another figure in the size word; any start value works for the test.
        let s = sum(&d[..at]).wrapping_add(17);
        d[at..at + 4].copy_from_slice(&s.to_le_bytes());
        d
    }

    #[test]
    fn values_are_read_and_the_sum_moves_with_an_edit() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        let v = doc.view_and_editable().0.clone();
        assert_eq!(v.pointer("/Player/Money"), Some(&Value::from(1234)));
        assert_eq!(v.pointer("/Player/Health"), Some(&Value::from(150)));
        assert_eq!(v.pointer("/Weapons/Slot 2/Weapon"), Some(&Value::from("Combat pistol")));
        assert_eq!(v.pointer("/Weapons/Slot 2/Ammo"), Some(&Value::from(30)));
        assert_eq!(v.pointer("/Statistics/Progress"), Some(&Value::from(55)));
        assert_eq!(v.pointer("/Statistics/Days passed"), Some(&Value::from(42)));
        assert_eq!(doc.to_bytes().unwrap(), d, "an unedited save is written back as it was");
        doc.set("/Player/Money", Value::from(5_000_000)).unwrap();
        doc.set("/Weapons/Slot 2/Ammo", Value::from(999)).unwrap();
        let out = doc.to_bytes().unwrap();
        let (bl, at) = blocks(&out).unwrap();
        let info = bl[1] + 5 + 0x14;
        assert_eq!(u32_at(&out, info + 8), Some(5_000_000));
        assert_eq!(u32_at(&out, info + 0x10), Some(5_000_000), "the on-screen money follows");
        assert_eq!(u16::from_le_bytes([out[info + 0x88], out[info + 0x89]]), 999);
        assert_eq!(u32_at(&out, at).unwrap() as u32, sum(&out[..at]).wrapping_add(17), "the sum keeps the game's own offset");
        assert_eq!(out[at + 4..], d[at + 4..]);
    }

    #[test]
    fn other_files_are_refused() {
        let mut d = sample();
        let at = bl1(&d) + 5 + 0x10;
        d[at] = 7;
        assert!(!looks(&d));
        assert!(!looks(&[0u8; 400]));
        assert!(parse(b"SAVE").is_err());
    }

    fn bl1(d: &[u8]) -> usize {
        blocks(d).unwrap().0[1]
    }

    #[test]
    fn public_sample_if_given() {
        let Ok(path) = std::env::var("GTA4_SAMPLE") else { return };
        let d = std::fs::read(path).unwrap();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        println!("{}", serde_json::to_string_pretty(doc.view_and_editable().0).unwrap());
        doc.set("/Player/Money", Value::from(123_456)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let (_, at) = blocks(&out).unwrap();
        let mut check = out[..at].to_vec();
        check[4..8].copy_from_slice(&((at + 8) as u32).to_le_bytes());
        assert_eq!(sum(&check), u32_at(&out, at).unwrap() as u32, "the documented sum holds after the edit");
        if let Ok(to) = std::env::var("GTA4_OUT") {
            std::fs::write(to, &out).unwrap();
        }
    }
}
