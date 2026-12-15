//! Castlevania: Aria of Sorrow (GBA) battery saves (`.sav`, 32 KiB): three slots of 0x8f8 bytes,
//! the first starting with the text `CASTLEVANIA2-010`. A slot that was never used has a level of 0.
//! The level and the gold are also kept in the slot's save preview, which is written too.
//!
//! Offsets follow the MIT-licensed save editor in RyudoSynbios/game-tools-collection (see
//! THIRD_PARTY_NOTICES.md). The save has no checksum in that editor's layout.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Castlevania: Aria of Sorrow save";
const SLOT: usize = 0x8f8;
const MAGIC: &[u8] = b"CASTLEVANIA2-010";

fn used(d: &[u8], n: usize) -> bool {
    d[n * SLOT + 0x2d] != 0
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == 0x8000 && d.starts_with(MAGIC) && (0..3).any(|n| used(d, n))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Castlevania: Aria of Sorrow save".into());
    }
    let mut b = Builder::new(d);
    let mut found = 0;
    for n in 0..3 {
        if !used(d, n) {
            continue;
        }
        found += 1;
        let s = n * SLOT;
        let slot = ["Slot 1", "Slot 2", "Slot 3"][n];
        b.ranged(&[slot, "Level"], s + 0x2d, Kind::U8, 1, 99);
        b.mirror(&[slot, "Level"], s + 0x1ac);
        b.ranged(&[slot, "Experience"], s + 0x40, Kind::U32, 0, 99_999_999);
        b.ranged(&[slot, "Gold"], s + 0x44, Kind::U32, 0, 999_999);
        b.mirror(&[slot, "Gold"], s + 0x1b4);
        for (name, at, hi) in [("HP", 0x2e, 9999), ("Max HP", 0x32, 9999), ("MP", 0x30, 9999), ("Max MP", 0x34, 9999)] {
            b.ranged(&[slot, name], s + at, Kind::U16, 1.min(hi), hi);
        }
        for (name, at) in [("Strength", 0x36), ("Constitution", 0x38), ("Intelligence", 0x3a), ("Luck", 0x3c)] {
            b.ranged(&[slot, name], s + at, Kind::U16, 1, 999);
        }
    }
    b.info(&["Info", "Slots in use"], found);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the emulator first. Any sum or check the game keeps is made again when you save; whatever this screen does not show is left as it is.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 0x8000];
        d[..16].copy_from_slice(MAGIC);
        let s = SLOT;
        d[s + 0x2d] = 3;
        d[s + 0x1ac] = 3;
        d[s + 0x32..s + 0x34].copy_from_slice(&320u16.to_le_bytes());
        d
    }

    #[test]
    fn edits_level_and_gold_with_their_preview_copies() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert!(doc.view.pointer("/Slot 1").is_none());
        assert_eq!(doc.view.pointer("/Slot 2/Max HP").unwrap(), 320);
        assert!(doc.set("/Slot 2/Level", 100.into()).is_err());
        doc.set("/Slot 2/Level", 50.into()).unwrap();
        doc.set("/Slot 2/Gold", 12345.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!((out[SLOT + 0x2d], out[SLOT + 0x1ac]), (50, 50));
        assert_eq!(u32::from_le_bytes(out[SLOT + 0x44..SLOT + 0x48].try_into().unwrap()), 12345);
        assert_eq!(u32::from_le_bytes(out[SLOT + 0x1b4..SLOT + 0x1b8].try_into().unwrap()), 12345);
    }
}
