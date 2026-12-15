//! Elden Ring Nightreign saves (`NR0000.sl2`): a BND4 archive like Elden Ring's, but every
//! `USER_DATA###` entry is `IV || AES-128-CBC(data)` with the game's own key, and the MD5 of
//! the data sits near the end of the data itself (bytes `len-28 .. len-12`, over `4 .. len-28`).
//!
//! The layout of a character entry (USER_DATA000 to 009) follows the MIT-licensed Nightreign
//! Relic Editor by alfizari: 5120 item states from 0x14 (8 bytes when empty, 88 for a weapon,
//! 16 for armour, 80 for a relic), then 0x94 bytes, then the character's name (UTF-16, up to
//! 16 letters). Murks are the u32 52 bytes after the name, Sigs the u32 64 bytes before it,
//! and the inventory's entry count is 0x5B8 bytes after it, followed by 3065 entries of 14
//! bytes.
//!
//! Only Murks and Sigs are edited, in place: the edited entry gets its MD5 made again and is
//! encrypted again with the IV it had, so the other entries keep every byte.

use crate::tree::{int_in, Backend, TreeDoc};
use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use md5::{Digest, Md5};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const KEY: [u8; 16] = [0x18, 0xF6, 0x32, 0x66, 0x05, 0xBD, 0x17, 0x8A, 0x55, 0x24, 0x52, 0x3A, 0xC0, 0xA0, 0xC6, 0x09];
const STATES: usize = 5120;
const ENTRIES: usize = 3065;
/// The most Murks or Sigs the screen writes (the game's own cap isn't published).
const MAX_AMOUNT: i128 = 999_999_999;

struct Entry {
    name: String,
    offset: usize,
    size: usize,
}

fn le32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

fn entries(d: &[u8]) -> Option<Vec<Entry>> {
    if !d.starts_with(b"BND4") || d.len() < 0x40 {
        return None;
    }
    let count = le32(d, 0x0C)? as usize;
    if le32(d, 0x20)? != 0x20 || !(10..=64).contains(&count) {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let h = 0x40 + i * 0x20;
        if d.get(h..h + 8)? != b"\x40\x00\x00\x00\xff\xff\xff\xff" {
            return None;
        }
        let size = le32(d, h + 8)? as usize;
        let offset = le32(d, h + 0x10)? as usize;
        let name_off = le32(d, h + 0x14)? as usize;
        if offset.checked_add(size)? > d.len() || size < 64 || (size - 16) % 16 != 0 {
            return None;
        }
        let units: Vec<u16> = d.get(name_off..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).take(32).collect();
        out.push(Entry { name: String::from_utf16(&units).ok()?, offset, size });
    }
    Some(out)
}

fn decrypt(d: &[u8], e: &Entry) -> Option<Vec<u8>> {
    let raw = d.get(e.offset..e.offset + e.size)?;
    let (iv, body) = raw.split_at(16);
    let mut buf = body.to_vec();
    cbc::Decryptor::<aes::Aes128>::new(&KEY.into(), iv.into()).decrypt_padded_mut::<NoPadding>(&mut buf).ok()?;
    Some(buf)
}

fn sum_ok(p: &[u8]) -> bool {
    p.len() > 64 && Md5::digest(&p[4..p.len() - 28]).as_slice() == &p[p.len() - 28..p.len() - 12]
}

fn fix_sum(p: &mut [u8]) {
    let n = p.len();
    let h = Md5::digest(&p[4..n - 28]);
    p[n - 28..n - 12].copy_from_slice(&h);
}

/// A BND4 archive whose first entry opens with Nightreign's key and checksum.
pub fn looks(d: &[u8]) -> bool {
    let Some(es) = entries(d) else { return false };
    es.first().is_some_and(|e| e.name == "USER_DATA000" && decrypt(d, e).is_some_and(|p| sum_ok(&p)))
}

/// Where the character's values sit in a decrypted entry, if it holds a character.
struct Slot {
    name: String,
    name_at: usize,
    relics: usize,
    items: u32,
}

fn slot(p: &[u8]) -> Option<Slot> {
    let mut o = 0x14usize;
    let mut relics = 0;
    for _ in 0..STATES {
        let ga = le32(p, o)?;
        o += match ga & 0xF000_0000 {
            _ if ga == 0 => 8,
            0x8000_0000 => 88,
            0x9000_0000 => 16,
            0xC000_0000 => {
                relics += 1;
                80
            }
            _ => 8,
        };
    }
    let name_at = o + 0x94;
    let units: Vec<u16> = p.get(name_at..name_at + 32)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    if units.is_empty() || units.contains(&0xFFFF) {
        return None;
    }
    let name = String::from_utf16(&units).ok()?;
    let items = le32(p, name_at + 0x5B8)?;
    if items as usize > ENTRIES || p.len() < name_at + 0x5BC + ENTRIES * 14 + 28 {
        return None;
    }
    Some(Slot { name, name_at, relics, items })
}

#[derive(Clone, Debug)]
struct NrBackend {
    raw: Vec<u8>,
    /// Per leaf: the entry's offset and size in the file, and the value's offset in its data.
    leaves: Vec<(usize, usize, usize)>,
}

impl Backend for NrBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let mut out = self.raw.clone();
        let mut plains: HashMap<usize, Vec<u8>> = HashMap::new();
        for (id, v) in changes {
            let (off, size, at) = *self.leaves.get(*id).ok_or("couldn't locate an edited value")?;
            let n = int_in(v, 0, MAX_AMOUNT, "this amount")? as u32;
            let p = match plains.entry(off) {
                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let e = Entry { name: String::new(), offset: off, size };
                    slot.insert(decrypt(&self.raw, &e).ok_or("the save's character data no longer decrypts")?)
                }
            };
            p.get_mut(at..at + 4).ok_or("couldn't locate an edited value")?.copy_from_slice(&n.to_le_bytes());
        }
        for (off, mut p) in plains {
            fix_sum(&mut p);
            let iv: [u8; 16] = out[off..off + 16].try_into().map_err(|_| "bad IV")?;
            let n = p.len();
            cbc::Encryptor::<aes::Aes128>::new(&KEY.into(), &iv.into()).encrypt_padded_mut::<NoPadding>(&mut p, n).map_err(|_| "the character data must stay a multiple of 16 bytes")?;
            out[off + 16..off + 16 + n].copy_from_slice(&p);
        }
        Ok(out)
    }

    fn check(&self, _leaf: usize, v: &Value) -> Result<(), String> {
        int_in(v, 0, MAX_AMOUNT, "this amount").map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let es = entries(d).ok_or("not a Nightreign save")?;
    let mut chars = vec![];
    let mut editable = HashMap::new();
    let mut leaves = vec![];
    for e in es.iter().filter(|e| e.name.starts_with("USER_DATA") && e.name[9..].parse::<u32>().is_ok_and(|n| n < 10)) {
        let Some(p) = decrypt(d, e) else { continue };
        if !sum_ok(&p) {
            return Err(format!("{} doesn't match its checksum", e.name));
        }
        let Some(s) = slot(&p) else { continue };
        let i = chars.len();
        let murks = le32(&p, s.name_at + 52).ok_or("the save ends early")?;
        let sigs = le32(&p, s.name_at - 64).ok_or("the save ends early")?;
        editable.insert(format!("/Characters/{i}/Murks"), leaves.len());
        leaves.push((e.offset, e.size, s.name_at + 52));
        editable.insert(format!("/Characters/{i}/Sigs"), leaves.len());
        leaves.push((e.offset, e.size, s.name_at - 64));
        let mut m = Map::new();
        m.insert("Name".into(), Value::from(s.name));
        m.insert("Slot".into(), Value::from(e.name.clone()));
        m.insert("Murks".into(), Value::from(murks));
        m.insert("Sigs".into(), Value::from(sigs));
        m.insert("Relics".into(), Value::from(s.relics));
        m.insert("Inventory entries".into(), Value::from(s.items));
        chars.push(Value::Object(m));
    }
    if chars.is_empty() {
        return Err("this Nightreign save holds no character".into());
    }
    let view = json!({ "Characters": chars });
    Ok(TreeDoc::new(view, editable, "Elden Ring Nightreign save", Box::new(NrBackend { raw: d.to_vec(), leaves })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up archive: one character entry (and nine empty ones), laid out the way the game does.
    pub(crate) fn sample(murks: u32, sigs: u32) -> Vec<u8> {
        let n = 10usize;
        let size_plain = 0x18000usize;
        let mut plains = vec![];
        for i in 0..n {
            let mut p = vec![0u8; size_plain];
            p[0..4].copy_from_slice(&[0x10, 0x00, 0x10, 0x00]);
            let mut o = 0x14;
            // Two relics and one weapon among the states.
            for s in 0..STATES {
                let ga: u32 = match s {
                    100 | 101 if i == 0 => 0xC080_0000 + s as u32,
                    102 if i == 0 => 0x8080_0000 + s as u32,
                    _ => 0,
                };
                p[o..o + 4].copy_from_slice(&ga.to_le_bytes());
                o += match ga & 0xF000_0000 {
                    _ if ga == 0 => 8,
                    0x8000_0000 => 88,
                    _ => 80,
                };
            }
            let name_at = o + 0x94;
            if i == 0 {
                for (k, u) in "Player".encode_utf16().enumerate() {
                    p[name_at + k * 2..name_at + k * 2 + 2].copy_from_slice(&u.to_le_bytes());
                }
                p[name_at + 52..name_at + 56].copy_from_slice(&murks.to_le_bytes());
                p[name_at - 64..name_at - 60].copy_from_slice(&sigs.to_le_bytes());
                p[name_at + 0x5B8..name_at + 0x5BC].copy_from_slice(&3u32.to_le_bytes());
            } else {
                p[name_at..name_at + 4].fill(0xFF);
            }
            fix_sum(&mut p);
            plains.push(p);
        }
        let mut head = vec![0u8; 0x40 + n * 0x20 + n * 26];
        head[0..4].copy_from_slice(b"BND4");
        head[0x0C..0x10].copy_from_slice(&(n as u32).to_le_bytes());
        head[0x20..0x24].copy_from_slice(&0x20u32.to_le_bytes());
        let mut data_at = head.len();
        let mut body = vec![];
        for (i, p) in plains.iter().enumerate() {
            let h = 0x40 + i * 0x20;
            let name_off = 0x40 + n * 0x20 + i * 26;
            head[h..h + 8].copy_from_slice(b"\x40\x00\x00\x00\xff\xff\xff\xff");
            head[h + 8..h + 12].copy_from_slice(&((p.len() + 16) as u32).to_le_bytes());
            head[h + 0x10..h + 0x14].copy_from_slice(&(data_at as u32).to_le_bytes());
            head[h + 0x14..h + 0x18].copy_from_slice(&(name_off as u32).to_le_bytes());
            for (k, u) in format!("USER_DATA{i:03}").encode_utf16().enumerate() {
                head[name_off + k * 2..name_off + k * 2 + 2].copy_from_slice(&u.to_le_bytes());
            }
            let iv = [i as u8 + 1; 16];
            let mut ct = p.clone();
            let len = ct.len();
            cbc::Encryptor::<aes::Aes128>::new(&KEY.into(), &iv.into()).encrypt_padded_mut::<NoPadding>(&mut ct, len).unwrap();
            body.extend_from_slice(&iv);
            body.extend_from_slice(&ct);
            data_at += p.len() + 16;
        }
        [head, body].concat()
    }

    #[test]
    fn reads_and_edits_murks_and_sigs() {
        let d = sample(23_768, 11);
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d, "unedited saves write back unchanged");
        assert_eq!(doc.view.pointer("/Characters/0/Name").unwrap(), "Player");
        assert_eq!(doc.view.pointer("/Characters/0/Murks").unwrap(), 23_768);
        assert_eq!(doc.view.pointer("/Characters/0/Sigs").unwrap(), 11);
        assert_eq!(doc.view.pointer("/Characters/0/Relics").unwrap(), 2);
        assert!(doc.view.pointer("/Characters/1").is_none(), "empty slots are left out");
        doc.set("/Characters/0/Murks", Value::from(500_000)).unwrap();
        doc.set("/Characters/0/Sigs", Value::from(99)).unwrap();
        assert!(doc.set("/Characters/0/Sigs", Value::from(-1)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Characters/0/Murks").unwrap(), 500_000);
        assert_eq!(back.view.pointer("/Characters/0/Sigs").unwrap(), 99);
        // Only the edited entry changed.
        let es = entries(&d).unwrap();
        assert_eq!(out[es[1].offset..], d[es[1].offset..]);
    }

    #[test]
    fn other_archives_are_not_taken() {
        let mut d = sample(1, 1);
        // A different key (another FromSoftware game) doesn't open.
        let es = entries(&d).unwrap();
        d[es[0].offset + 20] ^= 0xFF;
        assert!(!looks(&d));
        assert!(!looks(b"BND4 not really"));
    }
}
