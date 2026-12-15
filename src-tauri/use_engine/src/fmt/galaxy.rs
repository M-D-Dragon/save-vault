//! Super Mario Galaxy and Super Mario Galaxy 2 (Wii) `GameData.bin` (decrypted): a 32-bit check,
//! a table of named blocks (16 bytes each from 0x10: a 12-byte name and the block's offset), and in
//! each block a count and a list of four-letter sections that carry their own length. Galaxy has
//! `mario1` and `luigi1` to `luigi6` blocks and Galaxy 2 `user1` to `user3`; a `config` block says
//! whether a slot is in use. The check is the sum of the 16-bit words in the high half and the sum
//! of their complements in the low half, over everything after it.
//!
//! Layout after RyudoSynbios/game-tools-collection (MIT; see THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum};
use super::n64data::{add, galaxy as g, F};
use crate::tree::TreeDoc;

pub const KIND: &str = "Super Mario Galaxy save";
pub const KIND2: &str = "Super Mario Galaxy 2 save";
const SIZE: usize = 0xbe00;
const SIZE2: usize = 0x30a0;

type Blocks = Vec<(String, Vec<([u8; 4], usize)>)>;

fn be32(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The block table: every block's name and where each of its sections starts.
fn table(d: &[u8], count: usize) -> Option<Blocks> {
    let mut out = vec![];
    for i in 0..count {
        let e = 0x10 + i * 0x10;
        let name = d.get(e..e + 12)?;
        let name = String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(12)]).into_owned();
        let off = be32(d, e + 12)?;
        let n = usize::from(*d.get(off + 1)?);
        let mut o = off + 4;
        let mut secs = vec![];
        for _ in 0..n {
            let tag: [u8; 4] = d.get(o..o + 4)?.try_into().ok()?;
            let size = be32(d, o + 8)?;
            if size < 12 || o + size > d.len() {
                return None;
            }
            secs.push((tag, o));
            o += size;
        }
        out.push((name, secs));
    }
    Some(out)
}

fn find(t: &Blocks, block: &str, tag: &[u8; 4]) -> Option<usize> {
    t.iter().find(|(n, _)| n == block)?.1.iter().find(|(s, _)| s == tag).map(|&(_, o)| o)
}

fn sum(d: &[u8]) -> u32 {
    let (mut hi, mut lo) = (0u32, 0u32);
    for c in d[4..].chunks_exact(2) {
        let v = u32::from(u16::from_be_bytes([c[0], c[1]]));
        hi = hi.wrapping_add(v);
        lo = lo.wrapping_add(!v);
    }
    (hi << 16) | (lo & 0xffff)
}

/// Which game the file is: (is Galaxy 2, number of blocks, number of slots).
fn which(d: &[u8]) -> Option<(bool, usize, usize)> {
    match d.len() {
        SIZE if d.get(0x10..0x15) == Some(b"mario") => Some((false, 0x13, 6)),
        SIZE2 if d.get(0x10..0x15) == Some(b"user1") => Some((true, 7, 3)),
        _ => None,
    }
}

fn used(d: &[u8], t: &Blocks, k: usize) -> bool {
    find(t, &format!("config{k}"), b"CONF").and_then(|o| d.get(o + 0xc)).is_some_and(|&b| b != 0)
}

pub fn looks(d: &[u8]) -> bool {
    let Some((_, count, _)) = which(d) else { return false };
    d[..4] == sum(d).to_be_bytes() && table(d, count).is_some()
}

fn put(b: &mut Builder, prefix: &[&str], base: Option<usize>, fields: &[F]) {
    if let Some(base) = base {
        add(b, prefix, base, fields);
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (two, count, slots) = which(d).ok_or("not a Galaxy save")?;
    if !looks(d) {
        return Err("not a Galaxy save".into());
    }
    let t = table(d, count).ok_or("not a Galaxy save")?;
    let mut b = Builder::new(d);
    b.info(&["Info", "Slots in use"], (1..=slots).filter(|&k| used(d, &t, k)).count());
    for k in (1..=slots).filter(|&k| used(d, &t, k)) {
        let slot = format!("Slot {k}");
        if two {
            let at = |tag: &[u8; 4]| find(&t, &format!("user{k}"), tag);
            let p = [slot.as_str()];
            put(&mut b, &p, at(b"PLAY"), g::G2_PLAY);
            put(&mut b, &p, at(b"FLG1"), g::G2_FLG1);
            put(&mut b, &p, at(b"VLE1"), g::G2_VLE1);
            put(&mut b, &p, at(b"STF1"), g::G2_STF1);
            put(&mut b, &p, at(b"SSWM"), g::G2_SSWM);
            put(&mut b, &p, at(b"GALA"), g::G2_GALA);
        } else {
            for (name, tag, stars) in [("Mario", "mario", g::G1_GALA_MARIO), ("Luigi", "luigi", g::G1_GALA_LUIGI)] {
                let at = |s: &[u8; 4]| find(&t, &format!("{tag}{k}"), s);
                let p = [slot.as_str(), name];
                put(&mut b, &p, at(b"PLAY"), g::G1_PLAY);
                put(&mut b, &p, at(b"FLG1"), g::G1_FLG1);
                put(&mut b, &p, at(b"VLE1"), g::G1_VLE1);
                put(&mut b, &p, at(b"PCE1"), g::G1_PCE1);
                if let Some(base) = at(b"GALA") {
                    add(&mut b, &p, base, stars);
                    // The game keeps a second copy of every star byte right after it.
                    for f in stars {
                        let mut path: Vec<&str> = p.to_vec();
                        path.extend_from_slice(f.path);
                        b.mirror(&path, base + f.at + 1);
                    }
                }
            }
        }
    }
    let note = if two {
        crate::i18n::tx("Close the emulator first. Only a decrypted GameData.bin works. Changing a Power Star also marks the world map as unlocked, and the file's check is made again.")
    } else {
        crate::i18n::tx("Close the emulator first. Only a decrypted GameData.bin works. Each Power Star is also kept in a second copy that is written too, and the file's check is made again.")
    };
    Ok(b.finish(if two { KIND2 } else { KIND }, Checksum::Touched(fix)).with_note(note))
}

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    let Some((two, count, slots)) = which(d) else { return };
    if two {
        if let Some(t) = table(d, count) {
            for k in 1..=slots {
                let (Some(gala), Some(flg)) = (find(&t, &format!("user{k}"), b"GALA"), find(&t, &format!("user{k}"), b"FLG1")) else { continue };
                if touched.iter().any(|&x| x >= gala && x < gala + 0x739) && flg + 0x2c < d.len() {
                    d[flg + 0x2c] |= 0x80;
                }
            }
        }
    }
    let s = sum(d);
    d[..4].copy_from_slice(&s.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save with every block of Galaxy 2 in place, as the real file lays them out.
    fn blank2() -> Vec<u8> {
        let mut d = vec![0u8; SIZE2];
        let blocks: [(&str, usize, &[(&[u8; 4], usize)]); 7] = [
            ("user1", 0x80, &[(b"PLAY", 0x2c), (b"FLG1", 0x82), (b"STF1", 0x8c), (b"VLE1", 0x9c), (b"GALA", 0x739), (b"SSWM", 0x15)]),
            ("config1", 0x1000, &[(b"CONF", 0xd)]),
            ("user2", 0x1060, &[(b"PLAY", 0x2c), (b"FLG1", 0x82), (b"STF1", 0x8c), (b"VLE1", 0x9c), (b"GALA", 0x739), (b"SSWM", 0x15)]),
            ("config2", 0x1fe0, &[(b"CONF", 0xd)]),
            ("user3", 0x2040, &[(b"PLAY", 0x2c), (b"FLG1", 0x82), (b"STF1", 0x8c), (b"VLE1", 0x9c), (b"GALA", 0x739), (b"SSWM", 0x15)]),
            ("config3", 0x2fc0, &[(b"CONF", 0xd)]),
            ("sysconf", 0x3020, &[(b"SYSC", 0x40)]),
        ];
        for (i, (name, off, secs)) in blocks.iter().enumerate() {
            let e = 0x10 + i * 0x10;
            d[e..e + name.len()].copy_from_slice(name.as_bytes());
            d[e + 12..e + 16].copy_from_slice(&(*off as u32).to_be_bytes());
            d[off + 1] = secs.len() as u8;
            let mut o = off + 4;
            for (tag, size) in *secs {
                d[o..o + 4].copy_from_slice(*tag);
                d[o + 8..o + 12].copy_from_slice(&(*size as u32).to_be_bytes());
                o += size;
            }
        }
        // Slot 2 is in use.
        d[0x1fe4 + 0xc] = 0xff;
        let s = sum(&d);
        d[..4].copy_from_slice(&s.to_be_bytes());
        d
    }

    #[test]
    fn edits_a_slot_and_the_check() {
        let d = blank2();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert!(doc.view.pointer("/Slot 1").is_none());
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Slot 2/General/Star Bits", 1234.into()).unwrap();
        doc.set("/Slot 2/World 1/Power Star: Sky Station Galaxy - Peewee Piranha's Temper Tantrum", "Yes".into()).unwrap();
        let out = doc.to_bytes().unwrap();
        let play = 0x1064;
        assert_eq!(u16::from_be_bytes([out[play + 0x25], out[play + 0x26]]), 1234);
        assert_eq!(out[0x123a + 0x267 + 0xc] & 1, 1);
        assert_eq!(out[0x1090 + 0x2c] & 0x80, 0x80);
        assert_eq!(out[..4], sum(&out).to_be_bytes());
        assert!(looks(&out));
    }

    #[test]
    fn rejects_a_bad_check() {
        let mut d = blank2();
        d[0x100] = 1;
        assert!(!looks(&d));
    }
}
