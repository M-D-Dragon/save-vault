//! Super Mario RPG: Legend of the Seven Stars (SNES) battery saves (`.srm` / `.sav`, 32 KiB):
//! four slots of 0x800 bytes. The last two bytes of the used part of a slot (0x7fc) hold the
//! complement of the sum of the bytes before them. A slot that was never used starts with 0xff.
//!
//! Offsets follow the MIT-licensed save editor in RyudoSynbios/game-tools-collection (see
//! THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Super Mario RPG save";
const SLOT: usize = 0x800;
const SUM_AT: usize = 0x7fc;
const CHARS: [&str; 5] = ["Mario", "Toadstool", "Bowser", "Geno", "Mallow"];

fn slot_sum(d: &[u8], n: usize) -> u16 {
    !d[n * SLOT..n * SLOT + SUM_AT].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b))) as u16
}

/// A slot that holds a game: a Mario level of 1 to 30 and a matching sum.
fn used(d: &[u8], n: usize) -> bool {
    let s = n * SLOT;
    (1..=30).contains(&d[s]) && u16::from_le_bytes([d[s + SUM_AT], d[s + SUM_AT + 1]]) == slot_sum(d, n)
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == 0x8000 && (0..4).any(|n| used(d, n))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Super Mario RPG save".into());
    }
    let mut b = Builder::new(d);
    let mut found = 0;
    for n in 0..4 {
        if !used(d, n) {
            continue;
        }
        found += 1;
        let s = n * SLOT;
        let slot = ["Slot 1", "Slot 2", "Slot 3", "Slot 4"][n];
        b.ranged(&[slot, "Coins"], s + 0xaf, Kind::U16, 0, 999);
        b.ranged(&[slot, "Frog Coins"], s + 0xb3, Kind::U16, 0, 999);
        b.ranged(&[slot, "Flower points"], s + 0xb1, Kind::U8, 0, 99);
        b.ranged(&[slot, "Flower points (max)"], s + 0xb2, Kind::U8, 0, 99);
        b.ranged(&[slot, "Star Pieces"], s + 0x4c5, Kind::U8, 0, 6);
        let name: String = d[s + 0xb5..s + 0xbd].iter().map(|&c| if (0x20..0x7f).contains(&c) { c as char } else { ' ' }).collect();
        b.info(&[slot, "Name"], name.trim().to_string());
        for (i, who) in CHARS.iter().enumerate() {
            let o = s + i * 0x14;
            let p = [slot, "Party", who];
            let f = |b: &mut Builder, key: &str, at: usize, kind: Kind, hi: i64| {
                b.ranged(&[p[0], p[1], p[2], key], o + at, kind, 0, hi);
            };
            b.ranged(&[p[0], p[1], p[2], "Level"], o, Kind::U8, 1, 30);
            f(&mut b, "Experience", 0xa, Kind::U16, 9999);
            f(&mut b, "HP", 0x1, Kind::U16, 999);
            f(&mut b, "Max HP", 0x3, Kind::U16, 999);
            f(&mut b, "Speed", 0x5, Kind::U8, 255);
            f(&mut b, "Attack", 0x6, Kind::U8, 255);
            f(&mut b, "Defense", 0x7, Kind::U8, 255);
            f(&mut b, "Magic Attack", 0x8, Kind::U8, 255);
            f(&mut b, "Magic Defense", 0x9, Kind::U8, 255);
        }
    }
    b.info(&["Info", "Slots in use"], found);
    Ok(b.finish(KIND, Checksum::Touched(fix)).with_note(crate::i18n::tx("Close the emulator first. Any sum or check the game keeps is made again when you save; whatever this screen does not show is left as it is.")))
}

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    let mut done = [false; 4];
    for &at in touched {
        let n = at / SLOT;
        if n < 4 && !done[n] {
            done[n] = true;
            let sum = slot_sum(d, n);
            d[n * SLOT + SUM_AT..n * SLOT + SUM_AT + 2].copy_from_slice(&sum.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 0x8000];
        for n in [0, 3] {
            d[n * SLOT] = 0xff;
        }
        for n in [1, 2] {
            let s = n * SLOT;
            d[s] = 5;
            d[s + 1..s + 3].copy_from_slice(&40u16.to_le_bytes());
            d[s + 0xaf..s + 0xb1].copy_from_slice(&123u16.to_le_bytes());
            let sum = slot_sum(&d, n);
            d[s + SUM_AT..s + SUM_AT + 2].copy_from_slice(&sum.to_le_bytes());
        }
        d
    }

    #[test]
    fn edits_one_slot_and_fixes_its_sum() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert!(doc.view.pointer("/Slot 1").is_none());
        assert_eq!(doc.view.pointer("/Slot 2/Coins").unwrap(), 123);
        assert!(doc.set("/Slot 2/Coins", 1000.into()).is_err());
        doc.set("/Slot 2/Coins", 999.into()).unwrap();
        doc.set("/Slot 2/Party/Mario/Max HP", 500.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(u16::from_le_bytes([out[SLOT + 0xaf], out[SLOT + 0xb0]]), 999);
        assert!(used(&out, 1));
        assert_eq!(&out[2 * SLOT..], &d[2 * SLOT..]);
    }
}
