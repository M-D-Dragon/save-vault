//! Fire Emblem: The Blazing Blade (GBA) battery saves (`.sav`, 32 KiB, starting with `AGB-FE7`):
//! three save slots whose records start at 0x3f2c (0xd8c bytes each). A slot is in use when its
//! header entry at 0x64 + 0x10 * slot holds 0x11217; the slot's check sits in that entry, at 0x70,
//! and is a 32-bit value made of the sum of the record's 16-bit words (low half) and the xor of
//! those words (high half). Units are 0x24 bytes at 0x3f74 with their numbers packed in bits.
//!
//! Offsets follow the MIT-licensed save editor in RyudoSynbios/game-tools-collection (see
//! THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Fire Emblem: The Blazing Blade save";
const BASE: usize = 0x3f2c;
const LEN: usize = 0xd8c;
const UNITS: usize = 52;
const NAMES: [&str; 70] = ["Eliwood", "Hector", "Lyn", "Raven", "Geitz", "Guy", "Karel", "Dorcas", "Bartre", "Citizen", "Oswin", "Fargus", "Wil", "Rebecca", "Louise", "Lucius", "Serra", "Renaud", "Erk", "Nino", "Pent", "Canas", "Kent", "Sain", "Lowen", "Marcus", "Priscilla", "Rath", "Florina", "Fiora", "Farina", "Heath", "Vaida", "Hawkeye", "Matthew", "Jaffar", "Ninian", "Nils", "Athos", "Merlinus", "Nils", "Uther", "Vaida", "Wallace", "Lyn", "Wil", "Kent", "Sain", "Florina", "Rath", "Dart", "Isadora", "Eleanora", "Legault", "Karla", "Harken", "Leila", "Bramimond", "Kishuna", "Groznyi", "Wire", "Bandit", "Zagan", "Boies", "Puzon", "Bandit", "Santals", "Nergal", "Erik", "Sealen"];

fn slot_sum(d: &[u8], n: usize) -> u32 {
    let (mut sum, mut xor) = (0u32, 0u16);
    for w in d[BASE + n * LEN..BASE + (n + 1) * LEN].chunks_exact(2) {
        let v = u16::from_le_bytes([w[0], w[1]]);
        sum = sum.wrapping_add(u32::from(v));
        xor ^= v;
    }
    (sum & 0xffff) | (u32::from(xor) << 16)
}

fn rd32(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

fn used(d: &[u8], n: usize) -> bool {
    rd32(d, 0x64 + n * 0x10) == 0x11217 && rd32(d, 0x70 + n * 0x10) == slot_sum(d, n)
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == 0x8000 && d.starts_with(b"AGB-FE7") && (0..3).any(|n| used(d, n))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Fire Emblem: The Blazing Blade save".into());
    }
    let mut b = Builder::new(d);
    let mut found = 0;
    for n in 0..3 {
        if !used(d, n) {
            continue;
        }
        found += 1;
        let s = n * LEN;
        let slot = ["Slot 1", "Slot 2", "Slot 3"][n];
        b.ranged(&[slot, "Funds"], s + 0x3f34, Kind::U32, 0, 999_999);
        let mut seen: Vec<&str> = vec![];
        for u in 0..UNITS {
            let o = s + 0x3f74 + u * 0x24;
            let Some(&who) = (d[o + 0x14] as usize).checked_sub(1).and_then(|i| NAMES.get(i)) else { continue };
            seen.push(who);
            let dup = seen.iter().filter(|&&x| x == who).count();
            let label = if dup > 1 { format!("{who} ({dup})") } else { who.to_string() };
            let p = [slot, "Party", label.as_str()];
            let f = |b: &mut Builder, key: &str, at: usize, kind: Kind, shift: u32, width: u32, lo: i64, hi: i64| {
                b.bits(&[p[0], p[1], p[2], key], o + at, kind, shift, width, 0, lo, hi);
            };
            f(&mut b, "Level", 0, Kind::U16, 7, 5, 1, 20);
            f(&mut b, "Experience", 1, Kind::U16, 4, 7, 0, 99);
            f(&mut b, "Max HP", 5, Kind::U16, 4, 6, 1, 60);
            f(&mut b, "Strength / Magic", 6, Kind::U8, 2, 5, 0, 30);
            f(&mut b, "Skill", 6, Kind::U16, 7, 5, 0, 30);
            f(&mut b, "Speed", 7, Kind::U16, 4, 5, 0, 30);
            f(&mut b, "Luck", 9, Kind::U8, 3, 5, 0, 30);
            f(&mut b, "Defense", 8, Kind::U8, 1, 5, 0, 30);
            f(&mut b, "Resistance", 8, Kind::U16, 6, 5, 0, 30);
        }
    }
    b.info(&["Info", "Slots in use"], found);
    Ok(b.finish(KIND, Checksum::Touched(fix)).with_note(crate::i18n::tx("Close the emulator first. Any sum or check the game keeps is made again when you save; whatever this screen does not show is left as it is.")))
}

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    let mut done = [false; 3];
    for &at in touched {
        let n = at.saturating_sub(BASE) / LEN;
        if n < 3 && !done[n] {
            done[n] = true;
            let c = slot_sum(d, n);
            d[0x70 + n * 0x10..0x74 + n * 0x10].copy_from_slice(&c.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 0x8000];
        d[..8].copy_from_slice(b"AGB-FE7\0");
        for n in [1, 2] {
            d[0x64 + n * 0x10..0x68 + n * 0x10].copy_from_slice(&0x11217u32.to_le_bytes());
        }
        // Lyn (character 2, stored as 3) at level 2 with 17 maximum HP in slot 3.
        let o = 2 * LEN + 0x3f74;
        d[o + 0x14] = 3;
        let w = (2u16 << 7) | 2;
        d[o..o + 2].copy_from_slice(&w.to_le_bytes());
        let hp = 17u16 << 4;
        d[o + 5..o + 7].copy_from_slice(&hp.to_le_bytes());
        for n in [1, 2] {
            let c = slot_sum(&d, n);
            d[0x70 + n * 0x10..0x74 + n * 0x10].copy_from_slice(&c.to_le_bytes());
        }
        d
    }

    #[test]
    fn edits_units_and_funds_and_remakes_the_check() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert!(doc.view.pointer("/Slot 1").is_none());
        assert_eq!(doc.view.pointer("/Slot 3/Party/Lyn/Level").unwrap(), 2);
        assert_eq!(doc.view.pointer("/Slot 3/Party/Lyn/Max HP").unwrap(), 17);
        assert!(doc.set("/Slot 3/Party/Lyn/Level", 21.into()).is_err());
        doc.set("/Slot 3/Party/Lyn/Level", 20.into()).unwrap();
        doc.set("/Slot 3/Party/Lyn/Max HP", 40.into()).unwrap();
        doc.set("/Slot 3/Funds", 5000.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        let o = 2 * LEN + 0x3f74;
        assert_eq!(u16::from_le_bytes([out[o], out[o + 1]]) >> 7 & 31, 20);
        assert_eq!(u16::from_le_bytes([out[o], out[o + 1]]) & 0x7f, 2, "the class bits stay");
        assert_eq!(rd32(&out, 2 * LEN + 0x3f34), 5000);
        assert!(used(&out, 2));
        assert_eq!(&out[..0x64 + 0x20], &d[..0x64 + 0x20]);
    }
}
