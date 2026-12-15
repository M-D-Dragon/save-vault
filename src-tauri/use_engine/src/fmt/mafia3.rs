//! Mafia III and Mafia III: Definitive Edition (`save0.sav` to `save2.sav`, starting with `GENR`). The save is a
//! stream of class descriptions (member names in plain text) and the objects that use them, and ends with a CRC-32
//! (little-endian) of every byte before it. The class holding `m_WalletValue` and `m_StashValue` is described once
//! and one object of it follows; its two members are 32-bit numbers, each written as `04 00 00 00`, the member's
//! hash, `04 00 00 00` and the value.
//!
//! The CRC range and the member names are facts from vantage-editor-mafia-iii by XB36Hazard (GPL-3.0); the code
//! here is written for this editor and finds the values by the class description instead of fixed offsets.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Mafia III save";

const MAGIC: &[u8; 4] = b"GENR";
/// The 32-bit number type both members use.
const NUM: [u8; 4] = [0x62, 0x50, 0x12, 0x0d];

fn crc32(d: &[u8]) -> u32 {
    !super::crc32_raw(!0, d)
}

fn crc_ok(d: &[u8]) -> bool {
    d.len() > 64 && d.starts_with(MAGIC) && crc32(&d[..d.len() - 4]).to_le_bytes() == d[d.len() - 4..]
}

fn member(name: &[u8]) -> Vec<u8> {
    let mut m = vec![5, 0, 0, 0, name.len() as u8];
    m.extend(name);
    for _ in 0..2 {
        m.extend([4, 0, 0, 0]);
        m.extend(NUM);
    }
    m
}

fn framed(d: &[u8], at: usize) -> bool {
    d.get(at..at + 4) == Some(&[4, 0, 0, 0][..]) && d.get(at + 4..at + 8) == Some(&NUM[..]) && d.get(at + 8..at + 12) == Some(&[4, 0, 0, 0][..])
}

/// Where the wallet and the stash values sit.
fn money_at(d: &[u8]) -> Option<(usize, usize)> {
    let mut desc = member(b"m_WalletValue");
    desc.extend(member(b"m_StashValue"));
    desc.extend([1, 0, 0, 0, 2, 0, 0, 0]);
    desc.extend([0; 8]);
    let at = d.windows(desc.len()).position(|w| w == desc.as_slice())?;
    // The description starts with the class hash, a zero, the format version and the object's size (8).
    let start = at.checked_sub(13)?;
    if d.get(at - 4..at) != Some(&[8, 0, 0, 0][..]) {
        return None;
    }
    let class = d.get(start..start + 4)?;
    let obj = at + desc.len();
    if d.get(obj..obj + 4) != Some(class) || !framed(d, obj + 4) || !framed(d, obj + 20) || d.get(obj + 36..obj + 40) != Some(&[3, 0, 0, 0][..]) {
        return None;
    }
    Some((obj + 16, obj + 32))
}

pub fn looks(d: &[u8]) -> bool {
    crc_ok(d) && money_at(d).is_some()
}

fn fix(d: &mut Vec<u8>) {
    if d.len() > 4 {
        let n = d.len() - 4;
        let c = crc32(&d[..n]);
        d[n..].copy_from_slice(&c.to_le_bytes());
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !crc_ok(d) {
        return Err("not a Mafia III save".into());
    }
    let (wallet, stash) = money_at(d).ok_or("not a Mafia III save")?;
    let mut b = Builder::new(d);
    b.ranged(&["Money", "Wallet"], wallet, Kind::U32, 0, 99_999_999);
    b.ranged(&["Money", "Stash"], stash, Kind::U32, 0, 99_999_999);
    Ok(b.finish(KIND, Checksum::Custom(fix)).with_note(crate::i18n::tx("Close the game first. The save's CRC is written again for you. Turn Steam Cloud off for the game, or the cloud copy may replace an edited save.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small save with the same shape as the game's: header, one unrelated class, the money class and its
    /// object, some more bytes and the CRC.
    fn made(wallet: u32, stash: u32) -> Vec<u8> {
        let mut d = b"GENR".to_vec();
        d.extend([9, 0, 14, 0, 0, 0, 0, 0, 0xc9, 0x48, 0x07, 0xd4]);
        d.extend([0x11; 40]);
        let class = [0x39, 0x23, 0x26, 0x52];
        d.extend(class);
        d.extend([0, 0xca, 2, 0, 0, 8, 0, 0, 0]);
        d.extend(member(b"m_WalletValue"));
        d.extend(member(b"m_StashValue"));
        d.extend([1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        d.extend(class);
        for v in [wallet, stash] {
            d.extend([4, 0, 0, 0]);
            d.extend(NUM);
            d.extend([4, 0, 0, 0]);
            d.extend(v.to_le_bytes());
        }
        d.extend([3, 0, 0, 0, 2, 0, 0, 0]);
        d.extend([0x22; 30]);
        d.extend([0; 4]);
        fix(&mut d);
        d
    }

    #[test]
    fn opens_edits_and_writes_the_crc() {
        let d = made(573_276, 357);
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Money/Wallet").unwrap(), 573_276);
        assert_eq!(doc.view.pointer("/Money/Stash").unwrap(), 357);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Money/Wallet", serde_json::Value::from(1_000_000)).unwrap();
        assert!(doc.set("/Money/Stash", serde_json::Value::from(100_000_000)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(out, made(1_000_000, 357));
        assert!(looks(&out));
    }

    #[test]
    fn a_bad_crc_or_a_missing_class_is_not_opened() {
        let mut d = made(5, 6);
        d[20] ^= 1;
        assert!(!looks(&d));
        let mut e = made(5, 6);
        let at = e.windows(12).position(|w| w == b"m_StashValue").unwrap();
        e[at + 2] = b'X';
        fix(&mut e);
        assert!(!looks(&e));
        assert!(parse(&e).is_err());
    }

    #[test]
    fn sample_saves_round_trip_and_edit() {
        let Ok(dir) = std::env::var("MAFIA3_SAMPLES") else { return };
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let d = std::fs::read(f.path()).unwrap();
            assert!(looks(&d), "{:?}", f.path());
            let mut doc = parse(&d).unwrap();
            eprintln!("{:?} {:?}", f.path(), doc.view);
            assert_eq!(doc.to_bytes().unwrap(), d);
            doc.set("/Money/Wallet", serde_json::Value::from(1_234_567)).unwrap();
            let out = doc.to_bytes().unwrap();
            assert_eq!(out.len(), d.len());
            let again = parse(&out).unwrap();
            assert_eq!(again.view.pointer("/Money/Wallet").unwrap(), 1_234_567);
            assert_eq!(again.view.pointer("/Money/Stash"), doc.view.pointer("/Money/Stash"));
        }
    }
}
