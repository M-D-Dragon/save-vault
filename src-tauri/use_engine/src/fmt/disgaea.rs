//! Disgaea: Hour of Darkness / Disgaea PC (Steam), `SAVE000.DAT`: a 48-byte header, then bytes
//! XORed with a four-byte key kept at offset 0x20, a short header of sizes and the magic
//! `YKCMP_V1`, and the game's own byte compression (literal runs and back references). The
//! unpacked data is 297,080 bytes; the characters are 0x6B8 bytes each from 0xBB8.
//!
//! Layouts follow the Disgaea PC save tools by Xkeeper0 (MIT) and the stats were checked against
//! the screenshots stored with its sample saves. An edited save is packed again with the same
//! codes (its bytes differ from the game's own packing but unpack to the same data).

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Disgaea PC save";

const DATA: usize = 0x44;
const UNPACKED: usize = 0x48878;
const CHARS: usize = 0xBB8;
const CHAR_SIZE: usize = 0x6B8;
const COUNT_AT: usize = 0x44830;
const MAX_CHARS: usize = 0x80;

fn decrypt(raw: &[u8]) -> Option<Vec<u8>> {
    let key: [u8; 4] = raw.get(0x20..0x24)?.try_into().ok()?;
    let mut d = raw.to_vec();
    for (i, b) in d.iter_mut().enumerate() {
        if (0x20..0x24).contains(&i) || i >= 0x30 {
            *b ^= key[i % 4];
        }
    }
    Some(d)
}

fn le32(d: &[u8], at: usize) -> Option<usize> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// The game's decompressor: `1..=0x7F` copies that many bytes; `0x80..` copies bytes from earlier
/// in the output (one, two or three byte codes).
fn unpack(c: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let mut p = 0usize;
    while p < c.len() && out.len() < size {
        let b = c[p] as usize;
        let (len, back) = match b {
            0 => {
                p += 1;
                continue;
            }
            1..=0x7F => {
                out.extend(c.get(p + 1..p + 1 + b)?);
                p += 1 + b;
                continue;
            }
            0x80..=0xBF => {
                p += 1;
                (((b - 0x80) >> 4) + 1, ((b - 0x80) & 15) + 1)
            }
            0xC0..=0xDF => {
                let v = (b - 0xC0 + 2, *c.get(p + 1)? as usize + 1);
                p += 2;
                v
            }
            _ => {
                let (t, t2) = (*c.get(p + 1)? as usize, *c.get(p + 2)? as usize);
                p += 3;
                (((b - 0xE0) << 4) + (t >> 4) + 3, ((t & 15) << 8) + t2 + 1)
            }
        };
        if back > out.len() || out.len() + len > size {
            return None;
        }
        for _ in 0..len {
            out.push(out[out.len() - back]);
        }
    }
    (out.len() == size).then_some(out)
}

/// A greedy packer for the same codes: literal runs of up to 127 bytes and back references of
/// the one (up to 4 long), two and three byte forms (up to 4096 bytes back, 514 long).
fn pack(d: &[u8]) -> Vec<u8> {
    const WINDOW: usize = 4096;
    const MAX_LEN: usize = 514;
    fn flush(out: &mut Vec<u8>, lit: &mut Vec<u8>) {
        for c in lit.chunks(0x7F) {
            out.push(c.len() as u8);
            out.extend(c);
        }
        lit.clear();
    }
    let hash = |i: usize| (usize::from(d[i]) << 8 ^ usize::from(d[i + 1]) << 4 ^ usize::from(d[i + 2])) & 0xFFFF;
    let mut head = vec![usize::MAX; 0x10000];
    let mut prev = vec![usize::MAX; d.len()];
    let mut out = Vec::with_capacity(d.len() / 8 + 64);
    let mut lit: Vec<u8> = vec![];
    let mut i = 0usize;
    let insert = |head: &mut Vec<usize>, prev: &mut Vec<usize>, i: usize| {
        if i + 3 <= d.len() {
            let h = hash(i);
            prev[i] = head[h];
            head[h] = i;
        }
    };
    while i < d.len() {
        let (mut best, mut best_back) = (0usize, 0usize);
        if i + 3 <= d.len() {
            let max = MAX_LEN.min(d.len() - i);
            let mut cand = head[hash(i)];
            let mut tries = 0;
            while cand != usize::MAX && i - cand <= WINDOW && tries < 48 {
                let mut l = 0;
                while l < max && d[cand + l] == d[i + l] {
                    l += 1;
                }
                if l > best {
                    best = l;
                    best_back = i - cand;
                    if l == max {
                        break;
                    }
                }
                cand = prev[cand];
                tries += 1;
            }
        }
        let code = if best >= 2 && best_back <= 16 {
            let l = best.min(4);
            Some((l, vec![0x80 + (((l - 1) << 4) | (best_back - 1)) as u8]))
        } else if best >= 2 && best_back <= 256 {
            let l = best.min(33);
            Some((l, vec![0xC0 + (l - 2) as u8, (best_back - 1) as u8]))
        } else if best >= 3 {
            let l = best;
            Some((l, vec![0xE0 + ((l - 3) >> 4) as u8, ((((l - 3) & 15) << 4) | ((best_back - 1) >> 8)) as u8, ((best_back - 1) & 0xFF) as u8]))
        } else {
            None
        };
        match code {
            Some((l, bytes)) => {
                flush(&mut out, &mut lit);
                out.extend(bytes);
                for k in 0..l {
                    insert(&mut head, &mut prev, i + k);
                }
                i += l;
            }
            None => {
                lit.push(d[i]);
                insert(&mut head, &mut prev, i);
                i += 1;
            }
        }
    }
    flush(&mut out, &mut lit);
    out
}

struct Opened {
    unpacked: Vec<u8>,
}

fn open(raw: &[u8]) -> Option<Opened> {
    if raw.len() < DATA + 8 || raw.len() > 4 << 20 {
        return None;
    }
    let d = decrypt(raw)?;
    if &d[0x30..0x38] != b"YKCMP_V1" || le32(&d, 0x40)? != UNPACKED {
        return None;
    }
    let length = le32(&d, 0x2C)?;
    let end = 0x30 + length;
    if length < 0x14 || end > d.len() || (end + 3) & !3 != d.len() || le32(&d, 0x3C)? != length {
        return None;
    }
    let unpacked = unpack(&d[DATA..end], UNPACKED)?;
    let count = u16::from_le_bytes([unpacked[COUNT_AT], unpacked[COUNT_AT + 1]]) as usize;
    (1..=MAX_CHARS).contains(&count).then_some(Opened { unpacked })
}

pub fn looks(d: &[u8]) -> bool {
    open(d).is_some()
}

/// Packs the edited data (literal runs), sets the sizes in the header and puts the XOR back.
fn put(outer: &[u8], inner: &[u8]) -> Vec<u8> {
    let Some(o) = open(outer) else { return vec![] };
    if inner == o.unpacked {
        return outer.to_vec();
    }
    if inner.len() != UNPACKED {
        return vec![];
    }
    let Some(mut d) = decrypt(outer) else { return vec![] };
    let comp = pack(inner);
    let length = 0x14 + comp.len();
    d.truncate(DATA);
    d.extend(&comp);
    d[0x2C..0x30].copy_from_slice(&(length as u32).to_le_bytes());
    d[0x28..0x2C].copy_from_slice(&(length.div_ceil(4) as u32).to_le_bytes());
    d[0x3C..0x40].copy_from_slice(&(length as u32).to_le_bytes());
    d.resize((0x30 + length + 3) & !3, 0);
    let key: [u8; 4] = [outer[0x20], outer[0x21], outer[0x22], outer[0x23]];
    for (i, b) in d.iter_mut().enumerate() {
        if (0x20..0x24).contains(&i) || i >= 0x30 {
            *b ^= key[i % 4];
        }
    }
    match open(&d) {
        Some(back) if back.unpacked == inner => d,
        _ => vec![],
    }
}

/// A name stored in Shift-JIS, mostly full-width Latin letters, as plain text.
fn sjis(b: &[u8]) -> String {
    let mut s = String::new();
    let mut i = 0;
    while i < b.len() && b[i] != 0 {
        let c = b[i];
        if c < 0x80 {
            s.push(c as char);
            i += 1;
        } else if c == 0x82 && i + 1 < b.len() {
            let t = b[i + 1];
            s.push(match t {
                0x4F..=0x58 => (b'0' + t - 0x4F) as char,
                0x60..=0x79 => (b'A' + t - 0x60) as char,
                0x81..=0x9A => (b'a' + t - 0x81) as char,
                _ => '?',
            });
            i += 2;
        } else if c == 0x81 && b.get(i + 1) == Some(&0x40) {
            s.push(' ');
            i += 2;
        } else {
            s.push('?');
            i += if (0x81..=0x9F).contains(&c) || (0xE0..=0xFC).contains(&c) { 2 } else { 1 };
        }
    }
    s.trim().to_string()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let o = open(d).ok_or("not a Disgaea PC save")?;
    let u = &o.unpacked;
    let count = u16::from_le_bytes([u[COUNT_AT], u[COUNT_AT + 1]]) as usize;
    let mut b = Builder::new(u);
    for i in 0..count {
        let at = CHARS + i * CHAR_SIZE;
        let name = sjis(&u[at + 0x248..at + 0x268]);
        let label = format!("{:03} - {}", i + 1, if name.is_empty() { "?" } else { &name });
        b.ranged(&["Characters", &label, "Level"], at + 0x660, Kind::U16, 1, 9_999);
        b.ranged(&["Characters", &label, "Experience"], at, Kind::U64, 0, 2_147_483_647);
        b.ranged(&["Characters", &label, "HP now"], at + 0x5C4, Kind::U32, 0, 9_999_999);
        b.ranged(&["Characters", &label, "SP now"], at + 0x5C8, Kind::U32, 0, 9_999_999);
        for (k, s) in ["HP", "SP", "ATK", "DEF", "INT", "SPD", "HIT", "RES"].iter().enumerate() {
            b.ranged(&["Characters", &label, s], at + 0x5CC + 4 * k, Kind::U32, 0, 9_999_999);
        }
        b.ranged(&["Characters", &label, "Mana"], at + 0x62C, Kind::U32, 0, 999_999_999);
    }
    b.inside(d, put);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. The packed save is opened and packed again for you.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(level: u16) -> Vec<u8> {
        let mut u = vec![0u8; UNPACKED];
        u[COUNT_AT] = 2;
        for (i, name) in [[0x82u8, 0x6B, 0x82, 0x81], [0x82, 0x64, 0x82, 0x94]].iter().enumerate() {
            let at = CHARS + i * CHAR_SIZE;
            u[at + 0x248..at + 0x24C].copy_from_slice(name);
            u[at + 0x660..at + 0x662].copy_from_slice(&level.to_le_bytes());
            u[at..at + 8].copy_from_slice(&320u64.to_le_bytes());
            for k in 0..8u32 {
                u[at + 0x5CC + 4 * k as usize..][..4].copy_from_slice(&(10 + k).to_le_bytes());
            }
        }
        let mut body = pack(&u);
        body.push(0);
        let length = 0x14 + body.len();
        let mut d = vec![0u8; 0x30];
        d[0x28..0x2C].copy_from_slice(&(length.div_ceil(4) as u32).to_le_bytes());
        d[0x2C..0x30].copy_from_slice(&(length as u32).to_le_bytes());
        d.extend(b"YKCMP_V1");
        d.extend(4u32.to_le_bytes());
        d.extend((length as u32).to_le_bytes());
        d.extend((UNPACKED as u32).to_le_bytes());
        d.extend(&body);
        d.resize((0x30 + length + 3) & !3, 0);
        let key = [0x5Au8, 0xA5, 0x3C, 0xC3];
        for (i, b) in d.iter_mut().enumerate() {
            if (0x20..0x24).contains(&i) || i >= 0x30 {
                *b ^= key[i % 4];
            }
        }
        d[0x20..0x24].copy_from_slice(&key);
        d
    }

    #[test]
    fn back_references_decode() {
        // "abc", then 4 bytes from 3 back (one-byte code), then 4 bytes from 1 back (three-byte code).
        let c = [3u8, b'a', b'b', b'c', 0x80 + 0x30 + 2, 0xE0, 0x10, 0x00];
        assert_eq!(unpack(&c, 11).unwrap(), b"abcabcaaaaa");
        assert!(unpack(&c, 10).is_none());
    }

    #[test]
    fn packer_round_trips() {
        let mut d: Vec<u8> = (0..20_000u32).map(|i| ((i * 7919) >> 3) as u8).collect();
        d.extend(vec![0u8; 5_000]);
        d.extend((0..3_000u32).map(|i| (i % 37) as u8));
        d.extend(vec![0xFFu8; 700]);
        let c = pack(&d);
        assert!(c.len() < d.len());
        assert_eq!(unpack(&c, d.len()).unwrap(), d);
        for n in [0usize, 1, 2, 3, 5, 130] {
            let small: Vec<u8> = (0..n).map(|i| (i % 3) as u8).collect();
            assert_eq!(unpack(&pack(&small), n).unwrap(), small);
        }
    }

    #[test]
    fn opens_edits_and_reads_back() {
        let f = made(5);
        assert!(looks(&f));
        let mut doc = parse(&f).unwrap();
        let first = doc.view.pointer("/Characters").unwrap().as_object().unwrap().keys().next().unwrap().clone();
        assert_eq!(first, "001 - La");
        assert_eq!(doc.view.pointer("/Characters/001 - La/Experience").unwrap(), 320);
        assert_eq!(doc.view.pointer("/Characters/001 - La/ATK").unwrap(), 12);
        assert_eq!(doc.to_bytes().unwrap(), f);
        doc.set("/Characters/001 - La/Level", serde_json::Value::from(9_999)).unwrap();
        assert!(doc.set("/Characters/001 - La/Level", serde_json::Value::from(10_000)).is_err());
        doc.set("/Characters/002 - Et/ATK", serde_json::Value::from(5_000_000)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out));
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Characters/001 - La/Level").unwrap(), 9_999);
        assert_eq!(back.view.pointer("/Characters/002 - Et/ATK").unwrap(), 5_000_000);
        assert_eq!(back.view.pointer("/Characters/002 - Et/Level").unwrap(), 5);
        assert_eq!(&out[..0x20], &f[..0x20]);
    }

    #[test]
    fn other_files_are_not_taken() {
        let mut f = made(5);
        f[0x31] ^= 1;
        assert!(!looks(&f));
        assert!(!looks(&[0u8; 200]));
    }
}
