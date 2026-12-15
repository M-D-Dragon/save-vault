//! Phantom Blade Zero (`PBZSaveGame.sav`, PBZS version 3). The layout follows the MIT-licensed
//! format notes of phantom-blade-zero-save-format and the public-domain (Unlicense)
//! Phantom-Blade-0-SaveToolkit:
//!
//! * a 12-byte header: `PBZS`, version 3, flags, the number of slots (u16) and the size of the
//!   sealed directory that follows;
//! * sealed blocks: `PBZS 01 01 00 00`, a 12-byte nonce, the 16-byte GCM tag, then the
//!   AES-256-GCM ciphertext (the key is two fixed 32-byte tables of the game XORed together);
//! * the directory: the header again, then per slot a u16 name length, the name, the codec
//!   (0 plain with a `CC 0A` prefix, 1 zlib, 2 Oodle Kraken), a flag byte, the unpacked size,
//!   the offset after the directory and the sealed size;
//! * each slot is JSON text (AutoSave0, ManualSave1..., `__Advanced__`, `__Achievements__`).
//!
//! The editor opens every slot as one JSON document: the game slots (those with a `Player`)
//! under `Slots`, each with its name as `Slot`, and the others under `Other`. On save a slot
//! that still reads the same keeps its sealed bytes; an edited one is packed again with its own
//! codec (Oodle only with the library the game installs, loaded from this computer) and
//! sealed with a fresh nonce, and the directory is written again.

use aes::cipher::{BlockEncrypt, KeyInit};
use aes::Aes256;
use serde_json::{Map, Value};
use std::io::{Read, Write};

const TABLE_A: [u8; 32] = [
    0xf9, 0x29, 0x5b, 0x79, 0x5f, 0x2d, 0x10, 0x12, 0xbe, 0xa5, 0x64, 0xd9, 0xf9, 0x84, 0x94, 0x43, 0xac, 0xf0, 0x7e, 0x18, 0xda, 0x4c, 0x34, 0xf0, 0xe6, 0x99, 0x9f, 0x26, 0xe0, 0xd1, 0x42, 0x56,
];
const TABLE_B: [u8; 32] = [
    0xec, 0x88, 0xa5, 0x76, 0x0a, 0xcd, 0xfb, 0x3b, 0x30, 0xd9, 0xf0, 0xb8, 0xad, 0x07, 0xc5, 0x2a, 0xc6, 0xda, 0x79, 0x18, 0x37, 0x61, 0x23, 0x4a, 0xf9, 0x1e, 0x8b, 0x71, 0x08, 0x28, 0x7c, 0x7b,
];
const SEAL: [u8; 8] = *b"PBZS\x01\x01\x00\x00";

fn cipher() -> Aes256 {
    let mut k = [0u8; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = TABLE_A[i] ^ TABLE_B[i];
    }
    Aes256::new(&k.into())
}

fn block(c: &Aes256, v: u128) -> u128 {
    let mut b = v.to_be_bytes().into();
    c.encrypt_block(&mut b);
    u128::from_be_bytes(b.into())
}

fn ctr(c: &Aes256, j0: u128, data: &mut [u8]) {
    let mut counter = j0;
    for chunk in data.chunks_mut(16) {
        counter = (counter & !0xFFFF_FFFFu128) | u128::from((counter as u32).wrapping_add(1));
        let ks = block(c, counter).to_be_bytes();
        for (b, k) in chunk.iter_mut().zip(ks) {
            *b ^= k;
        }
    }
}

fn j0(nonce: &[u8]) -> u128 {
    let mut b = [0u8; 16];
    b[..12].copy_from_slice(nonce);
    b[15] = 1;
    u128::from_be_bytes(b)
}

fn unseal(b: &[u8]) -> Option<Vec<u8>> {
    if b.len() < 36 || b[..6] != SEAL[..6] {
        return None;
    }
    let c = cipher();
    let (nonce, tag, ct) = (&b[8..20], &b[20..36], &b[36..]);
    let j = j0(nonce);
    let want = block(&c, j) ^ super::doometernal::ghash(block(&c, 0), &[], ct);
    if want.to_be_bytes() != tag {
        return None;
    }
    let mut out = ct.to_vec();
    ctr(&c, j, &mut out);
    Some(out)
}

fn seal(plain: &[u8]) -> Vec<u8> {
    use sha2::Digest;
    // The nonce only has to be new: taken from the clock and the data.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let h = sha2::Sha256::new().chain_update(now.to_le_bytes()).chain_update(plain).finalize();
    seal_with(plain, h[..12].try_into().unwrap_or([0; 12]))
}

fn seal_with(plain: &[u8], nonce: [u8; 12]) -> Vec<u8> {
    let c = cipher();
    let j = j0(&nonce);
    let mut ct = plain.to_vec();
    ctr(&c, j, &mut ct);
    let tag = block(&c, j) ^ super::doometernal::ghash(block(&c, 0), &[], &ct);
    let mut out = SEAL.to_vec();
    out.extend(nonce);
    out.extend(tag.to_be_bytes());
    out.extend(ct);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Slot {
    name: String,
    codec: u8,
    flag: u8,
    /// The unpacked size the directory gives.
    raw: usize,
    /// The sealed block as it is in the file.
    sealed: Vec<u8>,
    /// The slot's JSON as read, to tell whether it was edited.
    value: Value,
    /// Codec 0: the data started with `CC 0A`.
    prefixed: bool,
    /// Shown under `Slots` (a game slot) or under `Other`.
    game: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    original: Vec<u8>,
    flags: u8,
    slots: Vec<Slot>,
}

/// The largest slot size believed before allocating for it (real slots are far smaller).
const MAX_SLOT: usize = 256 << 20;

pub fn looks(d: &[u8]) -> bool {
    d.len() > 12 + 36 && d.starts_with(b"PBZS") && d[4] == 3 && d[12..18] == SEAL[..6]
}

fn le16(d: &[u8], o: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?) as usize)
}

fn le32(d: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
}

/// Opens the save: the slots as one JSON document (see the module notes).
pub fn unpack(d: &[u8]) -> Result<(Layout, Vec<u8>), String> {
    let bad = || "the save's directory is damaged".to_string();
    let count = le16(d, 6).ok_or_else(bad)?;
    let dir_len = le32(d, 8).ok_or_else(bad)?;
    let dir = unseal(d.get(12..12 + dir_len).ok_or_else(bad)?).ok_or("the save's directory doesn't decrypt (damaged, or not a Phantom Blade Zero save)")?;
    if dir.get(..12) != Some(&d[..12]) {
        return Err(bad());
    }
    let base = 12 + dir_len;
    let mut pos = 12;
    let mut slots = vec![];
    let mut game = vec![];
    let mut other = Map::new();
    for _ in 0..count {
        let n = le16(&dir, pos).ok_or_else(bad)?;
        let name = String::from_utf8(dir.get(pos + 2..pos + 2 + n).ok_or_else(bad)?.to_vec()).map_err(|_| bad())?;
        pos += 2 + n;
        let rec = dir.get(pos..pos + 14).ok_or_else(bad)?;
        let (codec, flag) = (rec[0], rec[1]);
        let raw = le32(rec, 2).ok_or_else(bad)?;
        if raw > MAX_SLOT {
            return Err(format!("the slot {name} says it is larger than any save ({raw} bytes)"));
        }
        let (off, size) = (le32(rec, 6).ok_or_else(bad)?, le32(rec, 10).ok_or_else(bad)?);
        pos += 14;
        let sealed = d.get(base + off..base + off + size).ok_or_else(bad)?.to_vec();
        let plain = unseal(&sealed).ok_or_else(|| format!("the slot {name} doesn't decrypt"))?;
        let mut prefixed = false;
        let text = match codec {
            0 => {
                prefixed = plain.starts_with(&[0xCC, 0x0A]);
                if prefixed { plain[2..].to_vec() } else { plain }
            }
            1 => {
                let mut out = Vec::with_capacity(raw);
                flate2::read::ZlibDecoder::new(&plain[..]).take(raw as u64 + 1).read_to_end(&mut out).map_err(|_| format!("the slot {name} doesn't unpack"))?;
                if out.len() != raw {
                    return Err(format!("the slot {name} unpacks to the wrong size"));
                }
                out
            }
            // Only a missing Oodle library gets the wording that brings up the install hint; a
            // slot that Oodle can't unpack is damaged.
            2 if crate::oodle::location().is_none() => return Err("this save is packed with a compression library".into()),
            2 => crate::oodle::decompress(&plain, raw).ok_or_else(|| format!("the slot {name} doesn't unpack (damaged)"))?,
            c => return Err(format!("the slot {name} uses a packing this editor doesn't know ({c})")),
        };
        let value: Value = serde_json::from_slice(&text).map_err(|_| format!("the slot {name} isn't JSON"))?;
        let is_game = value.get("Player").is_some_and(Value::is_object) && value.get("Slot").is_none();
        if is_game {
            let Value::Object(m) = &value else { unreachable!() };
            let mut shown = Map::new();
            shown.insert("Slot".into(), Value::String(name.clone()));
            shown.extend(m.clone());
            game.push(Value::Object(shown));
        } else {
            other.insert(name.clone(), value.clone());
        }
        slots.push(Slot { name, codec, flag, raw, sealed, value, prefixed, game: is_game });
    }
    if pos != dir.len() {
        return Err(bad());
    }
    let mut doc = Map::new();
    doc.insert("Slots".into(), Value::Array(game));
    doc.insert("Other".into(), Value::Object(other));
    let text = serde_json::to_vec(&Value::Object(doc)).map_err(|e| e.to_string())?;
    Ok((Layout { original: d.to_vec(), flags: d[5], slots }, text))
}

/// Writes the save back from the JSON document `unpack` gave.
pub fn pack(l: &Layout, json: &[u8]) -> Result<Vec<u8>, String> {
    let doc: Value = serde_json::from_slice(json).map_err(|_| "the edited save isn't JSON any more")?;
    let shown = doc.get("Slots").and_then(Value::as_array).ok_or("the slot list is missing")?;
    let other = doc.get("Other").and_then(Value::as_object).ok_or("the slot list is missing")?;
    let mut blocks = vec![];
    let mut raws = vec![];
    let mut changed = false;
    for s in &l.slots {
        let value = if s.game {
            let mut m = shown
                .iter()
                .filter_map(Value::as_object)
                .find(|m| m.get("Slot").and_then(Value::as_str) == Some(s.name.as_str()))
                .ok_or_else(|| format!("the slot {} is missing", s.name))?
                .clone();
            m.shift_remove("Slot");
            Value::Object(m)
        } else {
            other.get(&s.name).cloned().ok_or_else(|| format!("the slot {} is missing", s.name))?
        };
        if value == s.value {
            // Unchanged: its sealed bytes stay as they were.
            raws.push(s.raw);
            blocks.push(s.sealed.clone());
            continue;
        }
        let text = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        raws.push(text.len());
        changed = true;
        let packed = match s.codec {
            0 => {
                if s.prefixed {
                    [&[0xCC, 0x0A][..], &text].concat()
                } else {
                    text
                }
            }
            1 => {
                let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(&text).map_err(|e| e.to_string())?;
                e.finish().map_err(|e| e.to_string())?
            }
            _ => crate::oodle::compress(&text).ok_or("Couldn't pack the slot again (no compression library found)")?,
        };
        blocks.push(seal(&packed));
    }
    if !changed {
        return Ok(l.original.clone());
    }
    let mut body = vec![];
    let mut off = 0usize;
    for ((s, b), raw) in l.slots.iter().zip(&blocks).zip(&raws) {
        body.extend((s.name.len() as u16).to_le_bytes());
        body.extend(s.name.as_bytes());
        body.extend([s.codec, s.flag]);
        body.extend((*raw as u32).to_le_bytes());
        body.extend((off as u32).to_le_bytes());
        body.extend((b.len() as u32).to_le_bytes());
        off += b.len();
    }
    let mut head = [0u8; 12];
    head[..4].copy_from_slice(b"PBZS");
    head[4] = 3;
    head[5] = l.flags;
    head[6..8].copy_from_slice(&(l.slots.len() as u16).to_le_bytes());
    head[8..12].copy_from_slice(&((12 + body.len() + 36) as u32).to_le_bytes());
    let dir = seal(&[&head[..], &body].concat());
    let mut out = head.to_vec();
    out.extend(dir);
    for b in blocks {
        out.extend(b);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up save: one zlib game slot, one plain slot, as the game lays them out.
    pub(crate) fn sample() -> Vec<u8> {
        let game = br#"{"PBZGameSystem":{"HasGameTime":2495,"CycleCount":0},"Inventory":{"InventoryInfos":{"Mat_Iron":{"CurrentAmount":12,"MaxAmount":999}}},"Player":{"RemainingDays":65,"Dust":1500,"UltimateCharge":68.77584838867188,"SpiritShadow":4}}"#;
        let adv = br#"{"Options":{"Lang":"en"}}"#;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(game).unwrap();
        let slots: Vec<(&str, u8, usize, Vec<u8>)> = vec![
            ("__Advanced__", 0, adv.len(), seal_with(&[&[0xCC, 0x0A][..], adv].concat(), [1; 12])),
            ("ManualSave1", 1, game.len(), seal_with(&z.finish().unwrap(), [2; 12])),
        ];
        let mut body = vec![];
        let mut off = 0;
        for (n, c, raw, b) in &slots {
            body.extend((n.len() as u16).to_le_bytes());
            body.extend(n.as_bytes());
            body.extend([*c, 1]);
            body.extend((*raw as u32).to_le_bytes());
            body.extend((off as u32).to_le_bytes());
            body.extend((b.len() as u32).to_le_bytes());
            off += b.len();
        }
        let mut head = b"PBZS\x03\x01\x02\x00".to_vec();
        head.extend(((12 + body.len() + 36) as u32).to_le_bytes());
        let mut out = head.clone();
        out.extend(seal_with(&[&head[..], &body].concat(), [3; 12]));
        for (_, _, _, b) in slots {
            out.extend(b);
        }
        out
    }

    #[test]
    fn gcm_matches_a_standard_vector() {
        // NIST GCM test case 13: AES-256, zero key, empty plaintext.
        let c = Aes256::new(&[0u8; 32].into());
        let tag = block(&c, j0(&[0; 12])) ^ super::super::doometernal::ghash(block(&c, 0), &[], &[]);
        assert_eq!(format!("{tag:032x}"), "530f8afbc74536b9a963b4f1c4cb738b");
    }

    #[test]
    fn opens_edits_and_seals_again() {
        let d = sample();
        assert!(looks(&d));
        let (l, json) = unpack(&d).unwrap();
        assert_eq!(pack(&l, &json).unwrap(), d, "unedited saves write back unchanged");
        let mut v: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(v.pointer("/Slots/0/Slot").unwrap(), "ManualSave1");
        assert_eq!(v.pointer("/Slots/0/Player/Dust").unwrap(), 1500);
        assert_eq!(v.pointer("/Other/__Advanced__/Options/Lang").unwrap(), "en");
        *v.pointer_mut("/Slots/0/Player/Dust").unwrap() = Value::from(99_999);
        let out = pack(&l, &serde_json::to_vec(&v).unwrap()).unwrap();
        assert_ne!(out, d);
        let (l2, json2) = unpack(&out).unwrap();
        let v2: Value = serde_json::from_slice(&json2).unwrap();
        assert_eq!(v2.pointer("/Slots/0/Player/Dust").unwrap(), 99_999);
        assert_eq!(v2.pointer("/Slots/0/Player/UltimateCharge").unwrap().to_string(), "68.77584838867188", "numbers keep their digits");
        assert_eq!(l2.slots[0].sealed, l.slots[0].sealed, "the unedited slot keeps its bytes");
        assert_eq!(l2.slots[1].codec, 1);
    }

    #[test]
    fn damaged_saves_are_refused() {
        let mut d = sample();
        let n = d.len();
        d[n - 3] ^= 1;
        assert!(unpack(&d).is_err());
        assert!(!looks(b"PBZS\x01\x01\x00\x00"));
    }
}
