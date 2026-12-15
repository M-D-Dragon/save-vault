//! The Legend of Zelda: Twilight Princess (GameCube) `.gci` saves: three slots of 0xa94 bytes from
//! 0x4048, each ending in a 64-bit sum (the sum of the bytes and the sum of their complements).
//! A slot is in use when the first byte of its name is not zero.
//!
//! Layout after RyudoSynbios/game-tools-collection (MIT; see THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum};
use super::n64data::{add, tp};
use crate::tree::TreeDoc;

pub const KIND: &str = "Twilight Princess save";
const SLOT: usize = 0xa94;
const SIZE: usize = 32_832;
const FROM: usize = 0x4048;
const TO: usize = 0x4ad4;

fn sum(d: &[u8], k: usize) -> [u8; 8] {
    let seg = &d[FROM + k * SLOT..TO + k * SLOT];
    let high = seg.iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
    let low = seg.iter().fold(0u32, |a, &b| a.wrapping_add(!u32::from(b)));
    let mut o = [0u8; 8];
    o[..4].copy_from_slice(&high.to_be_bytes());
    o[4..].copy_from_slice(&low.to_be_bytes());
    o
}

fn good(d: &[u8], k: usize) -> bool {
    d[TO + k * SLOT..TO + 8 + k * SLOT] == sum(d, k)
}

fn used(d: &[u8], k: usize) -> bool {
    d[0x41fc + k * SLOT] != 0
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == SIZE && matches!(&d[..6], b"GZ2E01" | b"GZ2P01" | b"GZ2J01") && (0..3).any(|k| used(d, k) && good(d, k))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Twilight Princess save".into());
    }
    let mut b = Builder::new(d);
    let live: Vec<usize> = (0..3).filter(|&k| used(d, k) && good(d, k)).collect();
    b.info(&["Info", "Slots in use"], live.len());
    for k in live {
        add(&mut b, &[&format!("Slot {}", k + 1)], k * SLOT, tp::SLOT);
    }
    Ok(b.finish(KIND, Checksum::Touched(fix)).with_note(crate::i18n::tx("Close the emulator first. Health is in quarter hearts, so 12 is three hearts; max health counts 5 per heart. A newly picked sword, shield or tunic is also marked as owned. Each edited slot's sum is made again.")))
}

/// The "owned" bit that goes with each equipped item: (equipped byte, its id, byte, bit).
const OWNED: &[(usize, u8, usize, u8)] = &[
    (0x405c, 0x3f, 0x4118, 7),
    (0x405c, 0x28, 0x411a, 0),
    (0x405c, 0x29, 0x411a, 1),
    (0x405c, 0x49, 0x411e, 1),
    (0x405d, 0x2a, 0x411a, 2),
    (0x405d, 0x2b, 0x411a, 3),
    (0x405d, 0x2c, 0x411a, 4),
    (0x405b, 0x2f, 0x411a, 7),
    (0x405b, 0x31, 0x4119, 1),
    (0x405b, 0x30, 0x4119, 0),
];

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    if d.len() != SIZE {
        return;
    }
    for k in 0..3 {
        let (lo, hi) = (FROM + k * SLOT, TO + k * SLOT);
        if !touched.iter().any(|&t| t >= lo && t < hi) {
            continue;
        }
        for &(eq, id, at, bit) in OWNED {
            if touched.contains(&(eq + k * SLOT)) && d[eq + k * SLOT] == id {
                d[at + k * SLOT] |= 1 << bit;
            }
        }
        let v = sum(d, k);
        d[hi..hi + 8].copy_from_slice(&v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Vec<u8> {
        let mut d = vec![0u8; SIZE];
        d[..6].copy_from_slice(b"GZ2E01");
        d[0x41fc + SLOT] = b'P';
        d[0x405c + SLOT] = 0xff;
        let v = sum(&d, 1);
        d[TO + SLOT..TO + SLOT + 8].copy_from_slice(&v);
        d
    }

    #[test]
    fn edits_a_slot_and_its_sum() {
        let d = blank();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert!(doc.view.pointer("/Slot 1").is_none());
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Slot 2/General/Rupees", 300.into()).unwrap();
        doc.set("/Slot 2/Equipment/Sword", "Master Sword".into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(u16::from_be_bytes([out[0x404c + SLOT], out[0x404d + SLOT]]), 300);
        assert_eq!(out[0x405c + SLOT], 0x29);
        assert_eq!(out[0x411a + SLOT] & 2, 2);
        assert!(good(&out, 1));
    }

    #[test]
    fn rejects_a_bad_sum() {
        let mut d = blank();
        d[0x404c + SLOT] = 1;
        assert!(!looks(&d));
    }
}
