//! The Legend of Zelda: The Minish Cap (Game Boy Advance) battery save (`.sav`, 8 KiB): the text
//! "AGBZELDA:THE MINISH CAP:ZELDA", a table of three slot headers (a 32-bit check at 0x30 + 0x10 * n
//! and the tag "3ZCM" at 0x34 + 0x10 * n; an unused slot has "INIT"), then three slots of 0x500
//! bytes from 0x80. The whole 4 KiB is kept twice, at 0 and at 0x1000. Some dumps (Wii U virtual
//! console) have every group of eight bytes reversed; that is undone and redone on save.
//!
//! Layout and checksum after RyudoSynbios/game-tools-collection (MIT; see THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum};
use super::n64data::{add, tmc};
use crate::tree::TreeDoc;

pub const KIND: &str = "The Minish Cap save";
const SIZE: usize = 0x2000;
const SLOT: usize = 0x500;
const MAGIC: &[u8] = b"AGBZELDA:THE MINISH CAP:ZELDA";

fn swap8(d: &[u8]) -> Vec<u8> {
    d.chunks(8).flat_map(|c| c.iter().rev().copied().collect::<Vec<u8>>()).collect()
}

/// The save in the console's own order, and whether the file had it reversed.
fn plain(d: &[u8]) -> Option<(Vec<u8>, bool)> {
    if d.len() != SIZE {
        return None;
    }
    let ok = |s: &[u8]| s.starts_with(MAGIC) && s[..0x1000] == s[0x1000..] && (0..3).any(|k| used(s, k));
    if ok(d) {
        return Some((d.to_vec(), false));
    }
    let s = swap8(d);
    ok(&s).then_some((s, true))
}

fn used(d: &[u8], k: usize) -> bool {
    &d[0x34 + k * 0x10..0x38 + k * 0x10] == b"3ZCM"
}

fn sum(d: &[u8], k: usize) -> u32 {
    let (from, to) = (0x80 + k * SLOT, 0x80 + k * SLOT + SLOT);
    let mut c: u32 = 0xa778;
    let mut j = to - from;
    for i in (from..to).step_by(2) {
        c = c.wrapping_add(u32::from(u16::from_le_bytes([d[i], d[i + 1]])) ^ j as u32);
        j = j.wrapping_sub(2);
    }
    (c.wrapping_neg() << 16) | (c & 0xffff)
}

pub fn looks(d: &[u8]) -> bool {
    plain(d).is_some()
}

fn put(outer: &[u8], inner: &[u8]) -> Vec<u8> {
    // The inner bytes were reversed in groups of eight when they were taken out.
    let _ = outer;
    swap8(inner)
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (p, swapped) = plain(d).ok_or("not a Minish Cap save")?;
    let mut b = Builder::new(&p);
    b.info(&["Info", "Slots in use"], (0..3).filter(|&k| used(&p, k)).count());
    for k in (0..3).filter(|&k| used(&p, k)) {
        add(&mut b, &[&format!("Slot {}", k + 1)], k * SLOT, tmc::SLOT);
    }
    if swapped {
        b.inside(d, put);
    }
    Ok(b.finish(KIND, Checksum::Touched(fix)).with_note(crate::i18n::tx("Close the emulator first. Health is in eighths of a heart, so 24 is three hearts. The save is kept twice in the file; both copies and each edited slot's check are written. Event flags are not edited.")))
}

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    if d.len() != SIZE {
        return;
    }
    for k in 0..3 {
        let (lo, hi) = (0x80 + k * SLOT, 0x80 + (k + 1) * SLOT);
        if touched.iter().any(|&t| t >= lo && t < hi) {
            let s = sum(d, k);
            d[0x30 + k * 0x10..0x34 + k * 0x10].copy_from_slice(&s.to_le_bytes());
        }
    }
    let (a, b) = d.split_at_mut(0x1000);
    b.copy_from_slice(a);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Vec<u8> {
        let mut d = vec![0xffu8; SIZE];
        d[..MAGIC.len()].copy_from_slice(MAGIC);
        for k in 0..3 {
            d[0x34 + k * 0x10..0x38 + k * 0x10].copy_from_slice(if k == 1 { b"INIT" } else { b"3ZCM" });
        }
        for k in [0, 2] {
            for x in &mut d[0x80 + k * SLOT..0x80 + (k + 1) * SLOT] {
                *x = 0;
            }
            let s = sum(&d, k);
            d[0x30 + k * 0x10..0x34 + k * 0x10].copy_from_slice(&s.to_le_bytes());
        }
        let (a, b) = d.split_at_mut(0x1000);
        b.copy_from_slice(a);
        d
    }

    #[test]
    fn edits_a_slot_in_both_copies() {
        let d = blank();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert!(doc.view.pointer("/Slot 2").is_none());
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Slot 3/General/Rupees", 500.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(u16::from_le_bytes([out[2 * SLOT + 0x140], out[2 * SLOT + 0x141]]), 500);
        assert_eq!(out[..0x1000], out[0x1000..]);
        assert_eq!(u32::from_le_bytes(out[0x50..0x54].try_into().unwrap()), sum(&out, 2));
    }

    #[test]
    fn reads_the_reversed_dump_and_writes_it_back_reversed() {
        let d = swap8(&blank());
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Slot 1/General/Heart pieces", 2.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        let p = swap8(&out);
        assert_eq!(p[0x129], 2);
        assert!(p.starts_with(MAGIC));
    }
}
