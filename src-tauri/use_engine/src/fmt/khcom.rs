//! Kingdom Hearts: Chain of Memories (GBA) battery saves (`.sav`, 32 KiB, `KHCOM_BACKUP_VER` at 0x10):
//! a 0x50-byte header with the save previews and four game slots (Riku 1 and 2, then Sora 1 and 2;
//! the last one sits 0x15f8 bytes further on). A slot's check, at 0x1ed8 of the slot, is the
//! complement of the sum (modulo 0xffff) of the 16-bit words of its data with the check itself
//! counted as zero: 0x418 bytes for Riku, 0xf14 for Sora. The header has the same kind of check
//! at 0x28 over 0..0x50. A slot's level is repeated in its preview in the header (the previews
//! are in reverse order of the slots).
//!
//! Offsets follow the MIT-licensed save editor in RyudoSynbios/game-tools-collection (see
//! THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Kingdom Hearts: Chain of Memories save";
const NAMES: [&str; 4] = ["Riku 1", "Riku 2", "Sora 1", "Sora 2"];

fn shift(n: usize) -> usize {
    n * 0x830 + if n == 3 { 0x15f8 } else { 0 }
}

fn len(n: usize) -> usize {
    if n >= 2 { 0xf14 } else { 0x418 }
}

fn words(d: &[u8], from: usize, to: usize, zero: usize) -> u16 {
    let mut s = 0u32;
    for at in (from..to).step_by(2) {
        let v = if at == zero { 0 } else { u32::from(u16::from_le_bytes([d[at], d[at + 1]])) };
        s = (s + v) % 0xffff;
    }
    (s as u16) ^ 0xffff
}

fn slot_sum(d: &[u8], n: usize) -> u16 {
    let s = shift(n) + 0x1ec0;
    words(d, s, s + len(n), shift(n) + 0x1ed8)
}

fn used(d: &[u8], n: usize) -> bool {
    let s = shift(n);
    (1..=99).contains(&d[s + 0x1ef0]) && u16::from_le_bytes([d[s + 0x1ed8], d[s + 0x1ed9]]) == slot_sum(d, n)
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == 0x8000 && &d[0x10..0x20] == b"KHCOM_BACKUP_VER" && (0..4).any(|n| used(d, n))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Kingdom Hearts: Chain of Memories save".into());
    }
    let mut b = Builder::new(d);
    let mut found = 0;
    for n in 0..4 {
        if !used(d, n) {
            continue;
        }
        found += 1;
        let s = shift(n);
        let slot = NAMES[n];
        b.ranged(&[slot, "Level"], s + 0x1ef0, Kind::U8, 1, 99);
        b.mirror(&[slot, "Level"], 0x32 + 8 * ((n + 2) % 4));
        b.ranged(&[slot, "Experience"], s + 0x1ee8, Kind::U32, 0, 999_999);
        b.ranged(&[slot, "HP"], s + 0x1f6a, Kind::U16, 1, 999);
        b.ranged(&[slot, "Max HP"], s + 0x1ee0, Kind::U16, 1, 999);
        if n >= 2 {
            b.ranged(&[slot, "Max CP"], s + 0x1ee2, Kind::U16, 0, 9999);
            b.ranged(&[slot, "Moogle Points"], s + 0x1f5c, Kind::U32, 0, 99_999);
        } else {
            b.ranged(&[slot, "Attack Points"], s + 0x1ee6, Kind::U16, 0, 99);
            b.ranged(&[slot, "Dark Points"], s + 0x1ee4, Kind::U16, 0, 999);
        }
    }
    b.info(&["Info", "Slots in use"], found);
    Ok(b.finish(KIND, Checksum::Touched(fix)).with_note(crate::i18n::tx("Close the emulator first. Any sum or check the game keeps is made again when you save; whatever this screen does not show is left as it is.")))
}

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    for n in 0..4 {
        let (from, to) = (shift(n) + 0x1ec0, shift(n) + 0x22d8);
        if touched.iter().any(|&t| (from..to).contains(&t)) {
            let c = slot_sum(d, n);
            d[shift(n) + 0x1ed8..shift(n) + 0x1eda].copy_from_slice(&c.to_le_bytes());
        }
    }
    let c = words(d, 0, 0x50, 0x28);
    d[0x28..0x2a].copy_from_slice(&c.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut d = vec![0xffu8; 0x8000];
        d[0x10..0x20].copy_from_slice(b"KHCOM_BACKUP_VER");
        let s = shift(3);
        d[s + 0x1ec0..s + 0x1ec0 + 0xf14].fill(0);
        d[s + 0x1ef0] = 7;
        d[s + 0x1ee0..s + 0x1ee2].copy_from_slice(&275u16.to_le_bytes());
        let all = [shift(3) + 0x1ec0];
        fix(&mut d, &all);
        d
    }

    #[test]
    fn edits_a_slot_and_remakes_both_checks() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert!(doc.view.pointer("/Riku 1").is_none());
        assert_eq!(doc.view.pointer("/Sora 2/Level").unwrap(), 7);
        assert!(doc.set("/Sora 2/Level", 100.into()).is_err());
        doc.set("/Sora 2/Level", 50.into()).unwrap();
        doc.set("/Sora 2/Moogle Points", 99_999.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out[shift(3) + 0x1ef0], 50);
        assert_eq!(out[0x32 + 8 * ((3 + 2) % 4)], 50, "the level in the header preview");
        assert!(used(&out, 3));
        assert_eq!(u16::from_le_bytes([out[0x28], out[0x29]]), words(&out, 0, 0x50, 0x28));
    }
}
