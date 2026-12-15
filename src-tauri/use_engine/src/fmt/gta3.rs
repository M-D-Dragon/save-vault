//! Grand Theft Auto III and Vice City (PC): `GTA3sf1.b` … and `GTAVCsf1.b` …, 22 and 24 blocks, each `[u32 size][data]`,
//! with the sum of every byte but the last four stored there as a u32 (little-endian).
//!
//! From public notes on the save format (facts): block 16 is the player info (money at 8
//! bytes into the block, on-screen money at 23, packages collected and total at 27 and 31) and
//! block 17 the statistics. The player's ped sits in block 1: health and armor as floats at 122 and
//! 126 bytes in (counted from the block's inner size field), then one 24-byte record per weapon slot (type, state, rounds in the clip, total rounds,
//! timer, padding). The offsets were checked against public saves of both games.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "GTA III save";
pub const KIND_VC: &str = "GTA Vice City save";

/// What differs between the two games: the block count, where the player info and the
/// statistics sit, their sizes, and the statistics' offsets (from the block's data).
struct Layout {
    kind: &'static str,
    blocks: usize,
    player: usize,
    player_size: usize,
    stats: usize,
    stats_size: usize,
    /// Size of the ped block (block 1) and where its weapon records start, counted from the block's inner size field (unlike the other offsets, which start after it).
    ped_size: usize,
    weapons_at: usize,
    /// Weapon slots that can be edited, each with the weapons that fit it (type, name).
    slots: &'static [(usize, &'static str, &'static [(u64, &'static str)])],
    /// (label, offset, float, maximum)
    fields: &'static [(&'static str, usize, bool, i64)],
}

const GTA3: Layout = Layout {
    kind: KIND,
    blocks: 22,
    player: 16,
    player_size: 0x140,
    stats: 17,
    stats_size: 0x1A8,
    ped_size: 1572,
    weapons_at: 878,
    slots: &[
        (1, "Baseball bat", &[(1, "Baseball bat")]), (2, "Pistol", &[(2, "Pistol")]), (3, "Uzi", &[(3, "Uzi")]), (4, "Shotgun", &[(4, "Shotgun")]), (5, "AK-47", &[(5, "AK-47")]), (6, "M16", &[(6, "M16")]),
        (7, "Sniper rifle", &[(7, "Sniper rifle")]), (8, "Rocket launcher", &[(8, "Rocket launcher")]), (9, "Flamethrower", &[(9, "Flamethrower")]), (10, "Molotov cocktail", &[(10, "Molotov cocktail")]), (11, "Grenade", &[(11, "Grenade")]),
    ],
    fields: &[
        ("Progress made", 112, false, 154),
        ("Total progress in the game", 116, false, 154),
        ("Days passed", 148, false, 99_999),
        ("Unique stunt jumps found", 176, false, 20),
        ("Total unique stunt jumps", 180, false, 20),
        ("Missions given", 184, false, 999),
        ("Missions passed", 188, false, 999),
        ("Times arrested", 140, false, 99_999),
        ("Times died", 144, false, 99_999),
        ("People killed by the player", 0, false, 9_999_999),
        ("Cars exploded", 8, false, 9_999_999),
        ("Rounds fired", 12, false, 99_999_999),
        ("Helicopters destroyed", 108, false, 99_999),
    ],
};

const VC: Layout = Layout {
    kind: KIND_VC,
    blocks: 24,
    player: 18,
    player_size: 372,
    stats: 19,
    stats_size: 600,
    ped_size: 1800,
    weapons_at: 1050,
    slots: &[
        (1, "Melee", &[(1, "Brass knuckles"), (2, "Screwdriver"), (3, "Golf club"), (4, "Nightstick"), (5, "Knife"), (6, "Baseball bat"), (7, "Hammer"), (8, "Meat cleaver"), (9, "Machete"), (10, "Katana"), (11, "Chainsaw")]),
        (2, "Thrown", &[(12, "Grenade"), (13, "Remote grenade"), (14, "Tear gas"), (15, "Molotov cocktail")]),
        (3, "Handgun", &[(17, "Colt .45"), (18, "Python")]),
        (4, "Shotgun", &[(19, "Shotgun"), (20, "SPAS-12"), (21, "Stubby shotgun")]),
        (5, "Submachine gun", &[(22, "Tec-9"), (23, "Uzi"), (24, "Ingram"), (25, "MP5")]),
        (6, "Assault rifle", &[(26, "M4"), (27, "Ruger")]),
        (7, "Heavy weapon", &[(30, "Rocket launcher"), (31, "Flamethrower"), (32, "M60"), (33, "Minigun")]),
        (8, "Sniper rifle", &[(28, "Sniper rifle"), (29, "Laser sniper")]),
    ],
    fields: &[
        ("Progress made", 120, true, 154),
        ("Total progress in the game", 124, true, 154),
        ("Days passed", 156, false, 99_999),
        ("Unique stunt jumps found", 188, false, 36),
        ("Total unique stunt jumps", 192, false, 36),
        ("Missions given", 196, false, 999),
        ("Times arrested", 148, false, 99_999),
        ("Times died", 152, false, 99_999),
        ("People killed by the player", 0, false, 9_999_999),
        ("Cars exploded", 8, false, 9_999_999),
        ("Boats exploded", 12, false, 9_999_999),
        ("Rounds fired", 20, false, 99_999_999),
        ("Helicopters destroyed", 116, false, 99_999),
    ],
};

fn u32_at(d: &[u8], at: usize) -> usize {
    d.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
}

/// Start offsets of the outer blocks when they tile the file exactly up to the checksum
/// (a few padding blocks may follow the game's own).
fn blocks(d: &[u8], count: usize) -> Option<Vec<usize>> {
    let end = d.len().checked_sub(4)?;
    let mut at = 0;
    let mut v = Vec::new();
    while at + 4 <= end {
        let n = u32_at(d, at);
        if n == 0 || at + 4 + n > end {
            return None;
        }
        v.push(at);
        at += 4 + n;
    }
    (at == end && v.len() >= count && v.len() <= count + 4).then_some(v)
}

fn layout(d: &[u8]) -> Option<(&'static Layout, Vec<usize>)> {
    [&GTA3, &VC].into_iter().find_map(|l| {
        let b = blocks(d, l.blocks)?;
        (u32_at(d, b[l.player]) == l.player_size && u32_at(d, b[l.stats]) == l.stats_size && u32_at(d, b[l.player] + 4) == l.player_size - 4).then_some((l, b))
    })
}

pub fn looks(d: &[u8]) -> bool {
    layout(d).is_some()
}

fn fix_sum(d: &mut Vec<u8>) {
    let n = d.len() - 4;
    let sum = d[..n].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
    d[n..].copy_from_slice(&sum.to_le_bytes());
}

/// Whether the weapon records of the ped block in `d` (starting `ped` bytes in) all hold a weapon that
/// belongs to their slot, or nothing.
fn weapons_fit(d: &[u8], ped: usize, l: &Layout) -> bool {
    l.slots.iter().all(|&(slot, _, weapons)| {
        let at = ped + l.weapons_at + 24 * slot;
        d.get(at..at + 16).is_some() && (u32_at(d, at) == 0 || weapons.iter().any(|&(id, _)| id as usize == u32_at(d, at)))
    }) && (122..130).all(|o| d.get(ped + o).is_some())
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (l, bl) = layout(d).ok_or("not a GTA III or Vice City save")?;
    let p = bl[l.player] + 8;
    let s = bl[l.stats] + 8;
    let mut b = Builder::new(d);
    let g = "Player";
    b.ranged(&[g, "Money"], p, Kind::I32, -99_999_999, 99_999_999);
    b.ranged(&[g, "Money shown on screen"], p + 15, Kind::I32, -99_999_999, 99_999_999);
    b.ranged(&[g, "Hidden packages collected"], p + 19, Kind::I32, 0, 100);
    b.ranged(&[g, "Hidden packages in the game"], p + 23, Kind::I32, 0, 100);
    for &(label, off, float, max) in l.fields {
        let kind = if float { Kind::F32Int } else { Kind::I32 };
        b.ranged(&["Statistics", label], s + off, kind, 0, max);
    }
    // The ped block: only when it is the size every public save has and every weapon record holds a weapon of its slot.
    let ped = bl[1] + 4;
    if u32_at(d, bl[1]) == l.ped_size && weapons_fit(d, ped, l) {
        b.ranged(&[g, "Health"], ped + 122, Kind::F32Int, 1, 100);
        b.ranged(&[g, "Armor"], ped + 126, Kind::F32Int, 0, 100);
        for &(slot, label, weapons) in l.slots {
            let at = ped + l.weapons_at + 24 * slot;
            let mut options = vec![("None".to_string(), 0u64)];
            options.extend(weapons.iter().map(|&(id, n)| (n.to_string(), id)));
            b.pick(&["Weapons", label, "Weapon"], at, Kind::U32, &options);
            b.ranged(&["Weapons", label, "Ammo"], at + 12, Kind::U32, 0, 99_999);
        }
    }
    Ok(b.finish(l.kind, Checksum::Custom(fix_sum)).with_note(crate::i18n::tx("Close the game first. The save's checksum is rewritten. Money is kept in two places and both should match; the on-screen figure is what counts up and down.")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn sample() -> Vec<u8> {
        let mut d = Vec::new();
        for i in 0..GTA3.blocks {
            let n = match i {
                16 => 0x13C,
                17 => 0x1A4,
                _ => 8,
            };
            d.extend_from_slice(&(n as u32 + 4).to_le_bytes());
            d.extend_from_slice(&(n as u32).to_le_bytes());
            d.extend(std::iter::repeat(0).take(n));
        }
        d.extend_from_slice(&[0; 4]);
        fix_sum(&mut d);
        d
    }

    #[test]
    fn money_is_written_and_the_sum_fixed() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        doc.set("/Player/Money", Value::from(5_000_000)).unwrap();
        let out = doc.to_bytes().unwrap();
        let at = blocks(&out, 22).unwrap()[16] + 8;
        assert_eq!(u32_at(&out, at), 5_000_000);
        let n = out.len() - 4;
        assert_eq!(out[..n].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b))), u32_at(&out, n) as u32);
    }

    /// A save whose block 1 is a ped block of the real size, holding a pistol, a molotov and a katana-less melee slot.
    fn with_ped(l: &Layout) -> Vec<u8> {
        let mut d = Vec::new();
        for i in 0..l.blocks {
            let n = if i == l.player { l.player_size - 4 } else if i == l.stats { l.stats_size - 4 } else if i == 1 { l.ped_size - 4 } else { 8 };
            d.extend_from_slice(&(n as u32 + 4).to_le_bytes());
            d.extend_from_slice(&(n as u32).to_le_bytes());
            d.extend(std::iter::repeat(0).take(n));
        }
        d.extend_from_slice(&[0; 4]);
        let ped = blocks(&d, l.blocks).unwrap()[1] + 4;
        d[ped + 122..ped + 126].copy_from_slice(&100f32.to_le_bytes());
        let (slot, _, weapons) = l.slots[1];
        let at = ped + l.weapons_at + 24 * slot;
        d[at..at + 4].copy_from_slice(&(weapons[0].0 as u32).to_le_bytes());
        d[at + 12..at + 16].copy_from_slice(&40u32.to_le_bytes());
        fix_sum(&mut d);
        d
    }

    #[test]
    fn weapons_health_and_armor_are_edited_in_both_games() {
        for l in [&GTA3, &VC] {
            let d = with_ped(l);
            assert!(looks(&d));
            let mut doc = parse(&d).unwrap();
            let (_, label, weapons) = l.slots[1];
            let path = format!("/Weapons/{label}");
            assert_eq!(doc.view.pointer(&format!("{path}/Weapon")).unwrap().clone(), Value::from(weapons[0].1));
            assert_eq!(doc.view.pointer(&format!("{path}/Ammo")).unwrap().clone(), Value::from(40));
            assert_eq!(doc.view.pointer("/Player/Health").unwrap().clone(), Value::from(100));
            assert_eq!(doc.view.pointer("/Player/Armor").unwrap().clone(), Value::from(0));
            doc.set(&format!("{path}/Ammo"), Value::from(99_999)).unwrap();
            doc.set("/Player/Armor", Value::from(100)).unwrap();
            doc.set("/Player/Health", Value::from(50)).unwrap();
            let out = doc.to_bytes().unwrap();
            let ped = blocks(&out, l.blocks).unwrap()[1] + 4;
            let at = ped + l.weapons_at + 24 * l.slots[1].0;
            assert_eq!(u32_at(&out, at + 12), 99_999);
            assert_eq!(f32::from_le_bytes(out[ped + 126..ped + 130].try_into().unwrap()), 100.0);
            assert_eq!(f32::from_le_bytes(out[ped + 122..ped + 126].try_into().unwrap()), 50.0);
            let n = out.len() - 4;
            assert_eq!(out[..n].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b))), u32_at(&out, n) as u32);
            // Unedited, the file is written back byte for byte.
            assert_eq!(parse(&d).unwrap().to_bytes().unwrap(), d);
        }
    }

    #[test]
    fn a_ped_block_with_a_foreign_weapon_is_left_alone() {
        let mut d = with_ped(&GTA3);
        let ped = blocks(&d, 22).unwrap()[1] + 4;
        d[ped + 878 + 24 * 2..ped + 878 + 24 * 2 + 4].copy_from_slice(&9u32.to_le_bytes());
        fix_sum(&mut d);
        let doc = parse(&d).unwrap();
        assert!(doc.view.pointer("/Weapons").is_none() && doc.view.pointer("/Player/Health").is_none());
    }
}
