//! Dragon Ball Xenoverse 2 (`DBXV2.sav` in the Steam `remote` folder, or `dbxv2.sav` from
//! Documents): a 32-byte header with an MD5 of the encrypted section, then an AES-256-CTR
//! block with a second key hidden in its first 128 bytes, then the `#SAV` data (722,968 bytes in
//! version 1.0). The cipher, the key, the header sums and the field offsets follow the XV2 Tools
//! by LazyBone152 (MIT); the code here is written for this editor.
//!
//! Zeni and TP medals sit in the first bytes of the data; the eight custom characters are 50,888
//! bytes apart from offset 124,976.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use md5::{Digest, Md5};

pub const KIND: &str = "Dragon Ball Xenoverse 2 save";

const KEY: &[u8; 32] = b"PR]-<Q9*WxHsV8rcW!JuH7k_ug:T5ApX";
const IV: &[u8; 16] = b"_Y7]mD1ziyH#Ar=0";
const SIG: u32 = 0x4C01_8948;
/// (encrypted file size, decrypted size): versions 1.00, 1.10, 1.21 and 1.30 of the save.
const SIZES: [(usize, usize); 4] = [(504_896, 504_720), (723_136, 722_968), (914_080, 913_912), (0x12A2A0, 0x12A1F8)];
const CAC: usize = 124_976;
const CAC_SIZE: usize = 50_888;
const NAME: usize = 68;
const LEVEL: usize = 172;

fn ctr(buf: &mut [u8], key: &[u8; 32], iv: &[u8; 16]) {
    let aes = aes::Aes256::new(GenericArray::from_slice(key));
    let mut counter = *iv;
    for chunk in buf.chunks_mut(16) {
        let mut block = GenericArray::clone_from_slice(&counter);
        aes.encrypt_block(&mut block);
        for (b, k) in chunk.iter_mut().zip(block.iter()) {
            *b ^= k;
        }
        for i in (0..16).rev() {
            counter[i] = counter[i].wrapping_add(1);
            if counter[i] != 0 {
                break;
            }
        }
    }
}

struct Opened {
    /// The 128 bytes in front of the data, decrypted.
    head: Vec<u8>,
    key2: [u8; 32],
    iv2: [u8; 16],
    data: Vec<u8>,
}

fn open(d: &[u8]) -> Option<Opened> {
    let (_, dsize) = *SIZES.iter().find(|s| s.0 == d.len())?;
    if u32::from_le_bytes(d[..4].try_into().ok()?) != SIG {
        return None;
    }
    let es = u32::from_le_bytes(d[8..12].try_into().ok()?) as usize;
    if es != dsize + 0x80 || 0x20 + es > d.len() {
        return None;
    }
    let mut copy = d[0x20..0x20 + es].to_vec();
    if Md5::digest(&copy)[..] != d[0x10..0x20] {
        return None;
    }
    ctr(&mut copy[..0x80], KEY, IV);
    if &copy[..4] != b"#SAV" {
        return None;
    }
    let at = if copy[5] & 4 != 0 { 0x4C } else { 0x1C };
    let key2: [u8; 32] = copy[at..at + 32].try_into().ok()?;
    let iv2: [u8; 16] = copy[at + 32..at + 48].try_into().ok()?;
    let head = copy[..0x80].to_vec();
    let mut data = copy[0x80..].to_vec();
    ctr(&mut data, &key2, &iv2);
    (data.starts_with(b"#SAV") && data.len() == dsize).then_some(Opened { head, key2, iv2, data })
}

pub fn looks(d: &[u8]) -> bool {
    open(d).is_some()
}

fn sum_every_32(b: &[u8]) -> u8 {
    b.iter().step_by(0x20).fold(0u8, |a, &x| a.wrapping_add(x))
}

/// Encrypts edited data with the file's own keys and header; the three sums that depend on the
/// data (header bytes 0x1A, 0x1B and 0x14) and the MD5 are written again. Empty when the result
/// does not read back as the edited data.
fn put(outer: &[u8], inner: &[u8]) -> Vec<u8> {
    let Some(o) = open(outer) else { return vec![] };
    if inner == o.data {
        return outer.to_vec();
    }
    if inner.len() != o.data.len() || !inner.starts_with(b"#SAV") {
        return vec![];
    }
    let mut head = o.head.clone();
    head[0x1A] = sum_every_32(inner);
    let mut data = inner.to_vec();
    ctr(&mut data, &o.key2, &o.iv2);
    head[0x1B] = sum_every_32(&data);
    head[0x14] = head[5].wrapping_add(head[0x15..0x1C].iter().fold(0u8, |a, &x| a.wrapping_add(x)));
    let es = o.head.len() + data.len();
    let mut section = head;
    ctr(&mut section, KEY, IV);
    section.extend(&data);
    let mut out = outer.to_vec();
    out[0x20..0x20 + es].copy_from_slice(&section);
    let md5 = Md5::digest(&out[0x20..0x20 + es]);
    out[0x10..0x20].copy_from_slice(&md5);
    match open(&out) {
        Some(back) if back.data == inner => out,
        _ => vec![],
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let o = open(d).ok_or("not a Dragon Ball Xenoverse 2 save")?;
    let mut b = Builder::new(&o.data);
    b.ranged(&["Account", "Zeni"], 44, Kind::U32, 0, 999_999_999);
    b.ranged(&["Account", "TP medals"], 48, Kind::U32, 0, 999_999_999);
    for i in 0..8 {
        let at = CAC + i * CAC_SIZE;
        let Some(raw) = o.data.get(at + NAME..at + NAME + 64) else { break };
        let end = raw.iter().position(|c| *c == 0).unwrap_or(raw.len());
        if end == 0 || !raw[..end].iter().all(|c| (32..127).contains(c)) {
            continue;
        }
        let slot = format!("Slot {} - {}", i + 1, String::from_utf8_lossy(&raw[..end]));
        b.ranged(&["Characters", &slot, "Level"], at + LEVEL, Kind::I32, 1, 99);
        b.ranged(&["Characters", &slot, "Experience"], at + LEVEL + 4, Kind::I32, 0, 171_324_100);
        b.ranged(&["Characters", &slot, "Attribute points"], at + LEVEL + 8, Kind::I32, 0, 9_999);
        for (k, s) in ["Health", "Ki", "Basic attack", "Strike supers", "Ki blast supers", "Stamina"].iter().enumerate() {
            b.ranged(&["Characters", &slot, s], at + LEVEL + 12 + 4 * k, Kind::I32, 0, 125);
        }
    }
    b.inside(d, put);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first and edit offline only: the online modes check your account. The encryption and the header sums are redone for you.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up save of the 1.00 size: the real encryption around zeroed data with two characters.
    fn made(zeni: u32) -> Vec<u8> {
        let (esize, dsize) = SIZES[1];
        let mut data = vec![0u8; dsize];
        data[..4].copy_from_slice(b"#SAV");
        data[5] = 10;
        data[44..48].copy_from_slice(&zeni.to_le_bytes());
        data[48..52].copy_from_slice(&5u32.to_le_bytes());
        for (i, name) in ["Player", "Second"].iter().enumerate() {
            let at = CAC + i * CAC_SIZE;
            data[at + NAME..at + NAME + name.len()].copy_from_slice(name.as_bytes());
            data[at + LEVEL..at + LEVEL + 4].copy_from_slice(&40i32.to_le_bytes());
            data[at + LEVEL + 12..at + LEVEL + 16].copy_from_slice(&80i32.to_le_bytes());
        }
        let mut head: Vec<u8> = (0..0x80u32).map(|i| (i * 37 + 11) as u8).collect();
        head[..4].copy_from_slice(b"#SAV");
        head[5] = 0xE2;
        let key2: [u8; 32] = head[0x1C..0x3C].try_into().unwrap();
        let iv2: [u8; 16] = head[0x3C..0x4C].try_into().unwrap();
        head[0x1A] = sum_every_32(&data);
        ctr(&mut data, &key2, &iv2);
        head[0x1B] = sum_every_32(&data);
        head[0x14] = head[5].wrapping_add(head[0x15..0x1C].iter().fold(0u8, |a, &x| a.wrapping_add(x)));
        ctr(&mut head, KEY, IV);
        let mut out = vec![0u8; esize];
        out[..4].copy_from_slice(&SIG.to_le_bytes());
        out[4..8].copy_from_slice(&(esize as u32).to_le_bytes());
        out[8..12].copy_from_slice(&((dsize + 0x80) as u32).to_le_bytes());
        out[0x20..0xA0].copy_from_slice(&head);
        out[0xA0..0xA0 + dsize].copy_from_slice(&data);
        let md5 = Md5::digest(&out[0x20..0x20 + dsize + 0x80]);
        out[0x10..0x20].copy_from_slice(&md5);
        out
    }

    #[test]
    fn opens_and_edits() {
        let f = made(1234);
        assert!(looks(&f));
        let mut doc = parse(&f).unwrap();
        assert_eq!(doc.view.pointer("/Account/Zeni").unwrap(), 1234);
        assert_eq!(doc.view.pointer("/Characters/Slot 2 - Second/Level").unwrap(), 40);
        assert_eq!(doc.to_bytes().unwrap(), f);
        doc.set("/Account/Zeni", serde_json::Value::from(999_999_999)).unwrap();
        doc.set("/Characters/Slot 1 - Player/Level", serde_json::Value::from(99)).unwrap();
        assert!(doc.set("/Characters/Slot 1 - Player/Ki", serde_json::Value::from(126)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), f.len());
        assert!(looks(&out));
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Account/Zeni").unwrap(), 999_999_999);
        assert_eq!(back.view.pointer("/Characters/Slot 1 - Player/Level").unwrap(), 99);
        assert_eq!(back.view.pointer("/Characters/Slot 2 - Second/Level").unwrap(), 40);
        // The header sums match what the game writes for those bytes.
        let o = open(&out).unwrap();
        assert_eq!(o.head[0x1A], sum_every_32(&o.data));
    }

    #[test]
    fn damaged_files_are_not_taken() {
        let mut f = made(5);
        f[0x40] ^= 1;
        assert!(!looks(&f));
        assert!(!looks(&[0u8; 723_136]));
    }
}
