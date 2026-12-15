//! Advance Wars (GBA) flash saves (`.sav`, 64 or 128 KiB): 0x1000-byte sectors. A sector holding
//! a save has the type 0x0518 at 0x50, a save count at 8 and a 16-bit check at 6: the sum of the
//! sector's bytes (with the check itself counted as zero) plus 0xff, stored as its low byte
//! and, in the high byte, the complement of the sum's low byte. The game uses the sector with
//! the highest save count; that one is read and written.
//!
//! Offsets follow the MIT-licensed save editor in RyudoSynbios/game-tools-collection (see
//! THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum, Kind};
use super::retro::flag;
use crate::tree::TreeDoc;

pub const KIND: &str = "Advance Wars save";
const SECTOR: usize = 0x1000;

fn check(d: &[u8], at: usize) -> u16 {
    let s = d[at..at + SECTOR].iter().enumerate().fold(0xffu32, |a, (i, &b)| if i == 6 || i == 7 { a } else { a.wrapping_add(u32::from(b)) });
    (((!s) << 8) | (s & 0xff)) as u16
}

fn valid(d: &[u8], at: usize) -> bool {
    d[at + 0x50..at + 0x52] == [0x18, 0x05] && u16::from_le_bytes([d[at + 6], d[at + 7]]) == check(d, at)
}

/// The sector with the newest save, if any.
fn newest(d: &[u8]) -> Option<usize> {
    (0..0x10000usize.min(d.len())).step_by(SECTOR).filter(|&at| valid(d, at)).max_by_key(|&at| u32::from_le_bytes([d[at + 8], d[at + 9], d[at + 10], d[at + 11]]))
}

pub fn looks(d: &[u8]) -> bool {
    (d.len() == 0x10000 || d.len() == 0x20000) && newest(d).is_some()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let at = newest(d).filter(|_| looks(d)).ok_or("not an Advance Wars save")?;
    let mut b = Builder::new(d);
    // Japanese saves keep the name in Shift-JIS: it is shown only when it is plain ASCII.
    let raw: Vec<u8> = d[at + 0x372..at + 0x37a].iter().copied().take_while(|&c| c != 0).collect();
    if !raw.is_empty() && raw.iter().all(|c| (0x20..0x7f).contains(c)) {
        b.info(&["Save", "Name"], String::from_utf8_lossy(&raw).into_owned());
    }
    b.ranged(&["Save", "Coins"], at + 0x382, Kind::U16, 0, 999);
    b.ranged(&["Save", "Points"], at + 0x386, Kind::U32, 0, 9999);
    for (who, off, bit) in [
        ("Nell", 0x560, 0), ("Andy", 0x560, 1), ("Max", 0x560, 2), ("Olaf", 0x560, 3), ("Sami", 0x560, 4), ("Grit", 0x560, 5),
        ("Kanbei", 0x560, 6), ("Sonja", 0x560, 7), ("Eagle", 0x561, 0), ("Drake", 0x561, 1), ("Sturm", 0x561, 3),
    ] {
        flag(&mut b, &["COs", who], at + off, bit);
    }
    for (name, bit) in [("Special maps", 2), ("Vs. maps", 3), ("Pre-deployed maps", 4), ("3-player maps", 5), ("4-player maps", 6), ("War Room maps", 7)] {
        flag(&mut b, &["Battle maps", name], at + 0x546, bit);
    }
    Ok(b.finish(KIND, Checksum::Touched(fix)).with_note(crate::i18n::tx("Close the emulator first. Any sum or check the game keeps is made again when you save; whatever this screen does not show is left as it is.")))
}

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    let mut done = vec![];
    for &t in touched {
        let at = t & !(SECTOR - 1);
        if !done.contains(&at) && at + SECTOR <= d.len() {
            done.push(at);
            let c = check(d, at);
            d[at + 6..at + 8].copy_from_slice(&c.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sector(d: &mut [u8], at: usize, count: u32, coins: u16) {
        d[at..at + 4].copy_from_slice(b"wars");
        d[at + 8..at + 12].copy_from_slice(&count.to_le_bytes());
        d[at + 0x50..at + 0x52].copy_from_slice(&[0x18, 0x05]);
        d[at + 0x382..at + 0x384].copy_from_slice(&coins.to_le_bytes());
        let c = check(d, at);
        d[at + 6..at + 8].copy_from_slice(&c.to_le_bytes());
    }

    fn sample() -> Vec<u8> {
        let mut d = vec![0xffu8; 0x10000];
        sector(&mut d, 0xe000, 1, 5);
        sector(&mut d, 0xf000, 2, 7);
        d
    }

    #[test]
    fn edits_the_newest_sector_only() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert_eq!(doc.view.pointer("/Save/Coins").unwrap(), 7);
        assert!(doc.set("/Save/Coins", 1000.into()).is_err());
        doc.set("/Save/Coins", 999.into()).unwrap();
        doc.set("/COs/Nell", "Yes".into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(u16::from_le_bytes([out[0xf382], out[0xf383]]), 999);
        assert_eq!(out[0xf560] & 1, 1);
        assert!(valid(&out, 0xf000));
        assert_eq!(&out[..0xf000], &d[..0xf000]);
    }
}
