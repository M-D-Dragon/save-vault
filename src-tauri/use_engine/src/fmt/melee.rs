//! Super Smash Bros. Melee (GameCube) `.gci` save: after the 0x2040-byte header come blocks of
//! 0x2000 bytes. The first 0x10 bytes of a block hold two 64-bit checks; every following byte is
//! scrambled with the byte before it (a bit shuffle chosen by that byte, an exclusive-or with it
//! and with a fixed table). The block whose number (the 16-bit value at +0x10) is 1 is the save.
//! The scrambling is undone for viewing and redone on save.
//!
//! Layout, scrambling and checks after RyudoSynbios/game-tools-collection (MIT; see
//! THIRD_PARTY_NOTICES.md).

use super::fields::{Builder, Checksum};
use super::n64data::{add, melee};
use crate::tree::TreeDoc;

pub const KIND: &str = "Super Smash Bros. Melee save";
const FIRST: usize = 0x2040;
const BLOCK: usize = 0x2000;
const KEY: [u8; 13] = [0x26, 0xff, 0xe8, 0xef, 0x42, 0xd6, 0x01, 0x54, 0x14, 0xa3, 0x80, 0xfd, 0x6e];

fn unshuffle(e: u8, mode: u8) -> u8 {
    let e = u32::from(e);
    let d = match mode {
        0 => (e & 0x80) | ((e >> 1) & 0x20) | ((e >> 2) & 0x8) | ((e >> 3) & 0x2) | ((e & 0x8) << 3) | ((e & 0x4) << 2) | (e & 1) | ((e & 2) << 1),
        1 => ((e >> 1) & 0x40) | ((e >> 3) & 0x8) | ((e >> 1) & 0x10) | ((e & 0x10) << 1) | ((e >> 3) & 1) | (e & 4) | ((e & 1) << 1) | ((e & 2) << 6),
        2 => ((e >> 2) & 0x20) | ((e >> 6) & 1) | ((e >> 4) & 2) | ((e & 0x10) << 3) | ((e & 8) << 1) | ((e & 4) << 4) | ((e & 3) << 2),
        3 => ((e >> 5) & 4) | ((e & 0x40) << 1) | ((e & 0x20) << 1) | ((e >> 1) & 8) | ((e >> 2) & 2) | ((e & 4) << 3) | ((e & 1) << 4) | ((e >> 1) & 1),
        4 => ((e >> 7) & 1) | ((e >> 2) & 0x10) | ((e >> 3) & 4) | ((e & 0x10) << 2) | ((e & 8) << 4) | ((e >> 1) & 2) | ((e & 1) << 3) | ((e & 2) << 4),
        5 => ((e >> 3) & 0x10) | ((e >> 5) & 2) | ((e >> 5) & 1) | ((e >> 2) & 4) | (e & 8) | ((e & 7) << 5),
        _ => ((e >> 4) & 8) | ((e >> 4) & 4) | ((e & 0x20) << 2) | (e & 0x10) | ((e & 8) << 2) | ((e >> 2) & 1) | ((e & 1) << 6) | (e & 2),
    };
    (d & 0xff) as u8
}

fn shuffle(e: u8, mode: u8) -> u8 {
    let e = u32::from(e);
    let d = match mode {
        0 => (e & 0x80) | ((e >> 3) & 0x8) | ((e & 0x20) << 1) | ((e >> 2) & 4) | ((e & 8) << 2) | ((e >> 1) & 2) | (e & 1) | ((e & 2) << 3),
        1 => ((e >> 6) & 2) | ((e & 0x40) << 1) | ((e >> 1) & 0x10) | ((e & 0x10) << 1) | ((e & 8) << 3) | (e & 4) | ((e & 1) << 3) | ((e >> 1) & 1),
        2 => ((e >> 3) & 0x10) | ((e >> 4) & 4) | ((e & 0x20) << 2) | ((e >> 1) & 8) | ((e >> 2) & 2) | ((e >> 2) & 1) | ((e & 1) << 6) | ((e & 2) << 4),
        3 => ((e >> 1) & 0x40) | ((e >> 1) & 0x20) | ((e >> 3) & 4) | ((e >> 4) & 1) | ((e & 8) << 1) | ((e & 4) << 5) | ((e & 1) << 1) | ((e & 2) << 2),
        4 => ((e >> 4) & 8) | ((e >> 2) & 0x10) | ((e >> 4) & 2) | ((e & 0x10) << 2) | ((e >> 3) & 1) | ((e & 4) << 3) | ((e & 1) << 7) | ((e & 2) << 1),
        5 => ((e >> 5) & 4) | ((e >> 5) & 2) | ((e >> 5) & 1) | ((e & 0x10) << 3) | (e & 8) | ((e & 4) << 2) | ((e & 3) << 5),
        _ => ((e >> 2) & 0x20) | ((e >> 6) & 1) | ((e >> 2) & 8) | (e & 0x10) | ((e & 8) << 4) | ((e & 4) << 4) | ((e & 1) << 2) | (e & 2),
    };
    (d & 0xff) as u8
}

fn blocks(len: usize) -> impl Iterator<Item = usize> {
    (FIRST..).step_by(BLOCK).take_while(move |&i| i + BLOCK <= len)
}

fn decode(d: &[u8]) -> Vec<u8> {
    let mut o = d.to_vec();
    for i in blocks(d.len()) {
        let mut prev = d[i + 0xf];
        for j in i + 0x10..i + BLOCK {
            let e = d[j];
            o[j] = unshuffle(e, prev % 7) ^ prev ^ KEY[usize::from(prev) % 13];
            prev = e;
        }
    }
    o
}

/// Scrambles the blocks of the plain bytes `inner` again.
fn put(_outer: &[u8], inner: &[u8]) -> Vec<u8> {
    let mut o = inner.to_vec();
    for i in blocks(inner.len()) {
        let mut prev = inner[i + 0xf];
        for j in i + 0x10..i + BLOCK {
            let enc = shuffle(inner[j] ^ prev ^ KEY[usize::from(prev) % 13], prev % 7);
            o[j] = enc;
            prev = enc;
        }
    }
    o
}

fn sum(d: &[u8], i: usize) -> [u8; 16] {
    let mut b: [u8; 16] = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32, 0x10];
    for k in 0x10..BLOCK {
        b[k & 0xf] = b[k & 0xf].wrapping_add(d[i + k]);
    }
    b
}

fn good(d: &[u8], i: usize) -> bool {
    d[i..i + 16] == sum(d, i)
}

fn number(d: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([d[i + 0x10], d[i + 0x11]])
}

/// The blocks that hold the save (numbered 1 and with a right check).
fn saves(d: &[u8]) -> Vec<usize> {
    blocks(d.len()).filter(|&i| number(d, i) == 1 && good(d, i)).collect()
}

/// Every block numbered 1, whatever its check says.
fn numbered(d: &[u8]) -> Vec<usize> {
    blocks(d.len()).filter(|&i| number(d, i) == 1).collect()
}

pub fn looks(d: &[u8]) -> bool {
    d.len() >= FIRST + BLOCK && matches!(&d[..6], b"GALE01" | b"GALP01" | b"GALJ01") && !saves(&decode(d)).is_empty()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if d.len() < FIRST + BLOCK || !matches!(&d[..6], b"GALE01" | b"GALP01" | b"GALJ01") {
        return Err("not a Melee save".into());
    }
    let p = decode(d);
    let at = *saves(&p).last().ok_or("no Melee save block")?;
    let mut b = Builder::new(&p);
    add(&mut b, &[], at, melee::SAVE);
    // The same value goes to every other save block.
    for other in saves(&p).into_iter().filter(|&i| i != at) {
        for f in melee::SAVE {
            b.mirror(f.path, other + f.at);
        }
    }
    b.inside(d, put);
    Ok(b.finish(KIND, Checksum::Touched(fix)).with_note(crate::i18n::tx("Close the emulator first. The file keeps the save in every block numbered 1; an edit is written to all of them and each block's check is made again. Trophies, records and the rest of the file are not edited.")))
}

fn fix(d: &mut Vec<u8>, touched: &[usize]) {
    for i in numbered(d) {
        if touched.iter().any(|&t| t >= i + 0x10 && t < i + BLOCK) {
            let s = sum(d, i);
            d[i..i + 16].copy_from_slice(&s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Vec<u8> {
        let mut p = vec![0u8; FIRST + 3 * BLOCK];
        p[..6].copy_from_slice(b"GALE01");
        for (n, i) in blocks(p.len()).enumerate() {
            p[i + 0x11] = if n == 1 { 2 } else { 1 };
            p[i + 0x300] = n as u8;
            let s = sum(&p, i);
            p[i..i + 16].copy_from_slice(&s);
        }
        put(&[], &p)
    }

    #[test]
    fn scrambling_goes_both_ways() {
        let d = blank();
        assert_eq!(put(&[], &decode(&d)), d);
        let mut x = vec![0u8; FIRST + BLOCK];
        for (k, v) in x.iter_mut().enumerate().skip(FIRST + 0x10) {
            *v = (k * 7 + k / 3) as u8;
        }
        assert_eq!(decode(&put(&[], &x)), x);
    }

    #[test]
    fn edits_every_save_block() {
        let d = blank();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/General/Coins (stored as tenths: 10 per coin)", 5000.into()).unwrap();
        doc.set("/Unlocked challengers/Roy", "Unlocked".into()).unwrap();
        let out = doc.to_bytes().unwrap();
        let p = decode(&out);
        for i in [FIRST, FIRST + 2 * BLOCK] {
            assert!(good(&p, i));
            assert_eq!(u32::from_be_bytes([p[i + 0x200], p[i + 0x201], p[i + 0x202], p[i + 0x203]]), 5000);
            assert_eq!(p[i + 0x20] & 1, 1);
        }
        assert_eq!(p[FIRST + BLOCK + 0x20], 0);
    }
}
