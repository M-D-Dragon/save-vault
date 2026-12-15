//! Bayonetta (the PC release, `data00` ... in Steam's remote folder, 70,992 bytes). The save is
//! plain little-endian data. The header word at 0x14 is the XOR of every 32-bit word from 0x18
//! to the end (found on the public saves; the `system_data` file follows the same rule). Halos
//! sit at 0xEF64 and the item counts in a table of 4-byte entries at 0xEF78, as the open-source
//! Bayonetta save editor by type0dev (GPL-3.0) documents.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Bayonetta save";

const LEN: usize = 70_992;
const HALOS: usize = 0xEF64;
const ITEMS: [(&str, usize); 16] = [
    ("Yellow compound", 0xEF78),
    ("Green compound", 0xEF7C),
    ("Red compound", 0xEF80),
    ("Green Herb", 0xEF84),
    ("Mega Green Herb", 0xEF88),
    ("Purple Magic", 0xEF8C),
    ("Mega Purple Magic", 0xEF90),
    ("Bloody Rose", 0xEF94),
    ("Mega Bloody Rose", 0xEF98),
    ("Yellow Moon", 0xEF9C),
    ("Mega Yellow Moon", 0xEFA0),
    ("Broken Heart", 0xEFA4),
    ("Broken Pearl", 0xEFA8),
    ("Arcade Bullet", 0xEFAC),
    ("Red Hot Shot", 0xEFB0),
    ("Magic Flute", 0xEFB4),
];

fn word(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

fn xor_sum(d: &[u8]) -> u32 {
    d[0x18..].chunks_exact(4).fold(0, |a, c| a ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == LEN && word(d, 0) == 0x2009_0217 && word(d, 0x14) == xor_sum(d) && word(d, HALOS) <= 99_999_999
}

fn fix(d: &mut Vec<u8>) {
    if d.len() == LEN {
        let x = xor_sum(d);
        d[0x14..0x18].copy_from_slice(&x.to_le_bytes());
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Bayonetta save".into());
    }
    let mut b = Builder::new(d);
    b.ranged(&["Bayonetta", "Halos"], HALOS, Kind::U32, 0, 99_999_999);
    for (n, a) in ITEMS {
        b.ranged(&["Items", n], a, Kind::U16, 0, 99);
    }
    Ok(b.finish(KIND, Checksum::Custom(fix)).with_note(crate::i18n::tx("Close the game first. The save's check word is written again for you. Turn Steam Cloud off for the game, or the cloud copy may replace an edited save.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made() -> Vec<u8> {
        let mut d = vec![0u8; LEN];
        d[..4].copy_from_slice(&0x2009_0217u32.to_le_bytes());
        d[HALOS..HALOS + 4].copy_from_slice(&1234u32.to_le_bytes());
        d[0xEF84..0xEF86].copy_from_slice(&3u16.to_le_bytes());
        fix(&mut d);
        d
    }

    #[test]
    fn opens_edits_and_fixes_the_check_word() {
        let d = made();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Bayonetta/Halos").unwrap(), 1234);
        assert_eq!(doc.view.pointer("/Items/Green Herb").unwrap(), 3);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Bayonetta/Halos", serde_json::Value::from(99_999_999)).unwrap();
        doc.set("/Items/Magic Flute", serde_json::Value::from(99)).unwrap();
        assert!(doc.set("/Items/Magic Flute", serde_json::Value::from(100)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(word(&out, HALOS), 99_999_999);
        assert_eq!(word(&out, 0x14), xor_sum(&out));
        assert_ne!(word(&out, 0x14), word(&d, 0x14));
        assert!(looks(&out));
    }

    #[test]
    fn the_check_word_is_the_xor_of_the_words_after_it() {
        let mut d = vec![0u8; LEN];
        d[0x18..0x1C].copy_from_slice(&5u32.to_le_bytes());
        d[0x1C..0x20].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(xor_sum(&d), 6);
    }

    #[test]
    fn other_files_are_not_taken() {
        let mut d = made();
        d[0x100] ^= 1;
        assert!(!looks(&d));
        assert!(!looks(&made()[..1000]));
    }
}
