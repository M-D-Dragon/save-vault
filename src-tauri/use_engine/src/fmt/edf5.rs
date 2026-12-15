//! Earth Defense Force 5 `MAIN.GST` (Steam, `Documents\My Games\EDF5\SAVE_DATA\<Steam id64>\saveslot00`). The file
//! is AES-256 in counter mode; the key is the MD5 of the UTF-16 text `edf5<file name>.sav` followed by the 16
//! bytes `Edf5.*_Steam_Ver`, and the counter starts at the MD5 of `edf5<file name>.stm`. Decrypted, it starts with
//! `MDB0`; the word at 0x0C is the bitwise complement of the CRC-32C of everything from 0x20 on. This reader takes
//! the file named `MAIN.GST` only (the name is part of the key, and a renamed copy cannot be told from other files).
//! The four armor totals at 0x140 to 0x14C are the one part of the file checked against public saves.
//!
//! The key recipe, the checksum range and the armor offsets follow the EDFSaveEditor by FevGrave (CC0-1.0).

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use aes::Aes256;
use md5::{Digest, Md5};

pub const KIND: &str = "Earth Defense Force 5 save";

const NAME: &str = "MAIN.GST";
const ARMOR: [(&str, usize); 4] = [("Ranger", 0x140), ("Wing Diver", 0x144), ("Air Raider", 0x148), ("Fencer", 0x14C)];

fn md5_utf16(s: &str) -> [u8; 16] {
    let bytes: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
    Md5::digest(&bytes).into()
}

/// Counter mode (the same operation encrypts and decrypts).
fn ctr(d: &[u8]) -> Vec<u8> {
    let mut key = md5_utf16(&format!("edf5{NAME}.sav")).to_vec();
    key.extend_from_slice(b"Edf5.*_Steam_Ver");
    let cipher = Aes256::new(GenericArray::from_slice(&key));
    let mut counter = u128::from_be_bytes(md5_utf16(&format!("edf5{NAME}.stm")));
    let mut out = d.to_vec();
    for chunk in out.chunks_mut(16) {
        let mut block = GenericArray::clone_from_slice(&counter.to_be_bytes());
        cipher.encrypt_block(&mut block);
        for (b, k) in chunk.iter_mut().zip(block.iter()) {
            *b ^= k;
        }
        counter = counter.wrapping_add(1);
    }
    out
}

fn crc32c(d: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in d {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0x82F6_3B78 } else { crc >> 1 };
        }
    }
    !crc
}

fn sum_ok(p: &[u8]) -> bool {
    p.len() > 0x150 && p.starts_with(b"MDB0") && u32::from_le_bytes([p[12], p[13], p[14], p[15]]) == !crc32c(&p[0x20..])
}

fn fix(p: &mut Vec<u8>) {
    if p.len() > 0x20 {
        let c = !crc32c(&p[0x20..]);
        p[12..16].copy_from_slice(&c.to_le_bytes());
    }
}

fn put(_outer: &[u8], inner: &[u8]) -> Vec<u8> {
    ctr(inner)
}

pub fn looks(d: &[u8]) -> bool {
    // The first block tells most files apart before the whole file is worked on.
    d.len() > 0x150 && d.len() < 0x100000 && ctr(&d[..16]).starts_with(b"MDB0") && sum_ok(&ctr(d))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let plain = ctr(d);
    if !looks(d) {
        return Err("not an Earth Defense Force 5 save".into());
    }
    let mut b = Builder::new(&plain);
    b.inside(d, put);
    for (n, at) in ARMOR {
        b.ranged(&["Armor", n], at, Kind::U32, 0, 99_999);
    }
    Ok(b.finish(KIND, Checksum::Custom(fix)).with_note(crate::i18n::tx("Close the game first. The save is decrypted and encrypted again and its checksum is written for you. Only the four armor totals are known; the rest of the file is kept as it is.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(armor: [u32; 4]) -> Vec<u8> {
        let mut p = vec![0u8; 0x400];
        p[..4].copy_from_slice(b"MDB0");
        p[0x20..0x30].copy_from_slice(&[7u8; 16]);
        for (i, (_, at)) in ARMOR.iter().enumerate() {
            p[*at..*at + 4].copy_from_slice(&armor[i].to_le_bytes());
        }
        fix(&mut p);
        ctr(&p)
    }

    #[test]
    fn counter_mode_round_trips() {
        let d = made([1, 2, 3, 4]);
        assert_eq!(ctr(&ctr(&d)), d);
        assert!(looks(&d));
    }

    #[test]
    fn opens_edits_and_writes_the_checksum() {
        let d = made([12969, 19627, 12970, 10938]);
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Armor/Wing Diver").unwrap(), 19627);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Armor/Fencer", serde_json::Value::from(20000)).unwrap();
        assert!(doc.set("/Armor/Fencer", serde_json::Value::from(100_000)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(out, made([12969, 19627, 12970, 20000]));
        assert!(looks(&out));
    }

    #[test]
    fn other_files_are_not_opened() {
        assert!(!looks(&[0u8; 0x400]));
        let mut d = made([1, 2, 3, 4]);
        d[0x200] ^= 1;
        assert!(!looks(&d));
        assert!(parse(&d).is_err());
    }

    #[test]
    fn sample_saves_round_trip_and_edit() {
        let Ok(dir) = std::env::var("EDF5_SAMPLES") else { return };
        let mut seen = 0;
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let d = std::fs::read(f.path()).unwrap();
            if !looks(&d) {
                continue;
            }
            seen += 1;
            let mut doc = parse(&d).unwrap();
            eprintln!("{:?} {:?}", f.path(), doc.view);
            assert_eq!(doc.to_bytes().unwrap(), d);
            doc.set("/Armor/Ranger", serde_json::Value::from(5000)).unwrap();
            let out = doc.to_bytes().unwrap();
            assert_eq!(out.len(), d.len());
            assert!(looks(&out));
            assert_eq!(parse(&out).unwrap().view.pointer("/Armor/Ranger").unwrap(), 5000);
            assert_eq!(parse(&out).unwrap().view.pointer("/Armor/Fencer"), doc.view.pointer("/Armor/Fencer"));
        }
        assert!(seen > 0);
    }
}
