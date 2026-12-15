//! Legend of Mana (the 2021 remaster, `data_000_NNNN.bin`, 24,576 bytes, starting with `SC`).
//! The save is plain data with a 32-bit sum at 0x58D0: twice the sum of the bytes before it,
//! plus 0x0414E410. Lucre sits at 0x1CC. Both facts are those of the open-source save editor by
//! turtle-insect (GPL-3.0); the code here is written for this editor.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Legend of Mana save";

const LEN: usize = 24_576;
const SUM_AT: usize = 0x58D0;
const LUCRE: usize = 0x1CC;
const HERO: usize = 0x790;

fn sum(d: &[u8]) -> u32 {
    d[..SUM_AT].iter().fold(0u32, |a, b| a.wrapping_add(*b as u32)).wrapping_mul(2).wrapping_add(0x0414_E410)
}

fn stored(d: &[u8]) -> u32 {
    u32::from_le_bytes([d[SUM_AT], d[SUM_AT + 1], d[SUM_AT + 2], d[SUM_AT + 3]])
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == LEN && d.starts_with(b"SC") && stored(d) == sum(d) && d[HERO] != 0
}

fn fix(d: &mut Vec<u8>) {
    if d.len() == LEN {
        let s = sum(d);
        d[SUM_AT..SUM_AT + 4].copy_from_slice(&s.to_le_bytes());
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Legend of Mana save".into());
    }
    let mut b = Builder::new(d);
    b.ranged(&["Party", "Lucre"], LUCRE, Kind::U32, 0, 99_999_999);
    let name = &d[HERO..HERO + 30];
    let end = name.iter().position(|c| *c == 0).unwrap_or(30);
    b.info(&["Party", "Hero"], String::from_utf8_lossy(&name[..end]).into_owned());
    Ok(b.finish(KIND, Checksum::Custom(fix)).with_note(crate::i18n::tx("Close the game first. The save's sum is written again for you. Turn Steam Cloud off for the game, or the cloud copy may replace an edited save.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made() -> Vec<u8> {
        let mut d = vec![0u8; LEN];
        d[..4].copy_from_slice(&[b'S', b'C', 0x12, 0x02]);
        d[LUCRE..LUCRE + 4].copy_from_slice(&107_359u32.to_le_bytes());
        d[HERO..HERO + 6].copy_from_slice(b"Player");
        fix(&mut d);
        d
    }

    #[test]
    fn opens_edits_and_fixes_the_sum() {
        let d = made();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Party/Lucre").unwrap(), 107_359);
        assert_eq!(doc.view.pointer("/Party/Hero").unwrap(), "Player");
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Party/Lucre", serde_json::Value::from(99_999_999)).unwrap();
        assert!(doc.set("/Party/Lucre", serde_json::Value::from(100_000_000)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(u32::from_le_bytes(out[LUCRE..LUCRE + 4].try_into().unwrap()), 99_999_999);
        assert_eq!(stored(&out), sum(&out));
        assert!(looks(&out));
        assert_ne!(stored(&out), stored(&d));
    }

    #[test]
    fn the_sum_matches_a_hand_computed_value() {
        // Twice the byte sum plus the constant, over a file of known bytes.
        let mut d = vec![0u8; LEN];
        d[0] = 1;
        d[SUM_AT - 1] = 2;
        assert_eq!(sum(&d), 3 * 2 + 0x0414_E410);
    }

    #[test]
    fn other_files_are_not_taken() {
        let mut d = made();
        d[0x100] ^= 1;
        assert!(!looks(&d));
        assert!(!looks(&vec![0u8; LEN]));
        assert!(!looks(&made()[..1000]));
    }
}
