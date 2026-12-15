//! Capcom RE Engine "Autostrong" saves (`DSSS` files with encryption type 3): Resident Evil 2
//! and 3 (2019, 2020), Resident Evil 7, Resident Evil Village and Devil May Cry 5 on Steam.
//!
//! Layout and keys as documented by kvasszn's ree-save-editor (GPL-3.0,
//! github.com/kvasszn/ree-save-editor) and mi5hmash's AutostrongSharp (MIT,
//! github.com/mi5hmash/AutostrongSharp, whose Devil May Cry 5 profile supplies that game's
//! expanded key, `autostrong_dmc5.bin`).
//!
//! A file is a 16-byte header ("DSSS", 2, 3, 3), "DSSSDSSS" and the owner's Steam account
//! number (each 8 bytes, Blowfish in little-endian word order, one block on its own), the
//! data (Blowfish-CBC with a zero IV over whole 8-byte blocks; a last part shorter than a
//! block stays plain) and a MurmurHash3 of everything before it. The key is the game's, not
//! the player's: every copy of a game opens every save. The data is the RE Engine field
//! tree that `ree` reads.
//!
//! The decrypted form this module hands on is the whole file without its last four bytes,
//! with the header blocks and data in plain text, so `ree` can count value alignment from
//! the start of the file the way the game does.

use blowfish::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};

/// A game: its title and how its key is given.
pub struct Game {
    pub title: &'static str,
    key: Key,
}

enum Key {
    /// A Blowfish key (from ree-save-editor).
    Text(&'static [u8]),
    /// An expanded key: 18 P words then 4 × 256 S-box words, little-endian.
    Expanded(&'static [u8]),
}

pub static GAMES: &[Game] = &[
    Game { title: "Resident Evil 2", key: Key::Text(b"K<>$cl%isqA|~nV4W5~3z_Q)j]5DHdB9sb{cI9Hn&Gqc-zO8O6zf") },
    Game { title: "Resident Evil 3", key: Key::Text(b"mAz{]jeQ+uxyNH*d<Dt2kC5r=3M9RV6c$TaG[b|}^%&)En4F(Wvp") },
    Game { title: "Resident Evil 7", key: Key::Text(b"hHGb4nS653aRT29jy") },
    Game { title: "Resident Evil Village", key: Key::Text(b"j1lL1AOR31sd4HKJS90fs") },
    Game { title: "Devil May Cry 5", key: Key::Expanded(include_bytes!("autostrong_dmc5.bin")) },
];

const HEADER: usize = 0x10;
const DATA: usize = 0x20;
const MAGIC: &[u8; 16] = b"DSSS\x02\0\0\0\x03\0\0\0\x03\0\0\0";
const PLAIN_MARK: &[u8; 8] = b"DSSSDSSS";

enum Cipher {
    Crate(Box<blowfish::BlowfishLE>),
    Table(Box<([u32; 18], [u32; 1024])>),
}

impl Cipher {
    fn new(game: &Game) -> Option<Self> {
        match game.key {
            Key::Text(k) => blowfish::BlowfishLE::new_from_slice(k).ok().map(|c| Cipher::Crate(Box::new(c))),
            Key::Expanded(b) => {
                if b.len() != 4 * (18 + 1024) {
                    return None;
                }
                let w = |i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
                let mut p = [0u32; 18];
                let mut s = [0u32; 1024];
                p.iter_mut().enumerate().for_each(|(i, x)| *x = w(i));
                s.iter_mut().enumerate().for_each(|(i, x)| *x = w(18 + i));
                Some(Cipher::Table(Box::new((p, s))))
            }
        }
    }

    fn block(&self, b: &mut [u8], decrypt: bool) {
        match self {
            Cipher::Crate(c) => {
                let blk = blowfish::cipher::generic_array::GenericArray::from_mut_slice(b);
                if decrypt {
                    c.decrypt_block(blk);
                } else {
                    c.encrypt_block(blk);
                }
            }
            Cipher::Table(t) => {
                let (p, s) = (&t.0, &t.1);
                let f = |x: u32| {
                    (s[(x >> 24) as usize].wrapping_add(s[256 + ((x >> 16) & 0xFF) as usize]) ^ s[512 + ((x >> 8) & 0xFF) as usize])
                        .wrapping_add(s[768 + (x & 0xFF) as usize])
                };
                let mut l = u32::from_le_bytes(b[..4].try_into().unwrap());
                let mut r = u32::from_le_bytes(b[4..8].try_into().unwrap());
                // Standard Blowfish; decryption walks the P words backwards.
                let at = |i: usize| if decrypt { p[17 - i] } else { p[i] };
                for i in 0..16 {
                    l ^= at(i);
                    r ^= f(l);
                    std::mem::swap(&mut l, &mut r);
                }
                std::mem::swap(&mut l, &mut r);
                r ^= at(16);
                l ^= at(17);
                b[..4].copy_from_slice(&l.to_le_bytes());
                b[4..8].copy_from_slice(&r.to_le_bytes());
            }
        }
    }
}

/// An encrypted Autostrong file (the decrypted form starts "DSSSDSSS" at 0x10 instead).
pub fn looks(d: &[u8]) -> bool {
    d.len() >= DATA + 4 && d.starts_with(MAGIC) && &d[HEADER..HEADER + 8] != PLAIN_MARK
}

/// The decrypted form `decrypt` hands on.
pub fn is_plain(d: &[u8]) -> bool {
    d.len() >= DATA && d.starts_with(MAGIC) && &d[HEADER..HEADER + 8] == PLAIN_MARK
}

/// Which game's key opens this file (index into `GAMES`).
pub fn find_game(d: &[u8]) -> Option<usize> {
    if !looks(d) {
        return None;
    }
    GAMES.iter().position(|g| {
        let Some(c) = Cipher::new(g) else { return false };
        let mut b = d[HEADER..HEADER + 8].to_vec();
        c.block(&mut b, true);
        &b[..] == PLAIN_MARK
    })
}

fn body_end(len: usize) -> usize {
    DATA + (len - 4 - DATA) / 8 * 8
}

/// The file without its checksum, with the header blocks and the data decrypted.
pub fn decrypt(d: &[u8], game: usize) -> Option<Vec<u8>> {
    let c = Cipher::new(GAMES.get(game)?)?;
    if !looks(d) {
        return None;
    }
    let mut out = d[..d.len() - 4].to_vec();
    for at in [HEADER, HEADER + 8] {
        c.block(&mut out[at..at + 8], true);
    }
    if &out[HEADER..HEADER + 8] != PLAIN_MARK {
        return None;
    }
    let mut prev = [0u8; 8];
    for at in (DATA..body_end(d.len())).step_by(8) {
        let enc: [u8; 8] = d[at..at + 8].try_into().unwrap();
        c.block(&mut out[at..at + 8], true);
        out[at..at + 8].iter_mut().zip(prev).for_each(|(b, p)| *b ^= p);
        prev = enc;
    }
    Some(out)
}

/// The file for decrypted data `plain` (as `decrypt` gives it), with its checksum.
pub fn encrypt(plain: &[u8], game: usize) -> Result<Vec<u8>, String> {
    let c = Cipher::new(GAMES.get(game).ok_or("unknown game")?).ok_or("bad key")?;
    if !is_plain(plain) {
        return Err("not a decrypted Capcom save".into());
    }
    let mut out = plain.to_vec();
    for at in [HEADER, HEADER + 8] {
        c.block(&mut out[at..at + 8], false);
    }
    let mut prev = [0u8; 8];
    for at in (DATA..body_end(plain.len() + 4)).step_by(8) {
        out[at..at + 8].iter_mut().zip(prev).for_each(|(b, p)| *b ^= p);
        c.block(&mut out[at..at + 8], false);
        prev.copy_from_slice(&out[at..at + 8]);
    }
    let sum = super::ree::murmur3(&out, 0xFFFF_FFFF);
    out.extend(sum.to_le_bytes());
    Ok(out)
}

/// Does the checksum at the end match? (Saves whose checksum is wrong are refused by the game.)
pub fn checksum_ok(d: &[u8]) -> bool {
    d.len() >= DATA + 4 && super::ree::murmur3(&d[..d.len() - 4], 0xFFFF_FFFF).to_le_bytes() == d[d.len() - 4..]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "DSSSDSSS" as each game stores it at 0x10 (the same in every save of that game).
    const MARKS: [[u8; 8]; 5] = [
        [0x3e, 0x13, 0x6c, 0x28, 0xd9, 0x00, 0x87, 0x8b],
        [0x46, 0x03, 0x3f, 0xfd, 0xa7, 0x62, 0x97, 0xb4],
        [0x68, 0x59, 0xbc, 0xd6, 0x73, 0xdd, 0x94, 0x74],
        [0xbc, 0xce, 0x04, 0x9e, 0xfd, 0x2a, 0xd4, 0x9f],
        [0xfd, 0x78, 0x53, 0x2d, 0x75, 0x56, 0xff, 0xa0],
    ];

    #[test]
    fn keys_open_each_game() {
        for (i, m) in MARKS.iter().enumerate() {
            let mut d = MAGIC.to_vec();
            d.extend(m);
            d.extend([0u8; 24]);
            assert_eq!(find_game(&d), Some(i), "{}", GAMES[i].title);
        }
    }

    #[test]
    fn expanded_key_matches_blowfish() {
        // The table cipher's encrypt and decrypt invert each other.
        let c = Cipher::new(&GAMES[4]).unwrap();
        let mut b = *b"Player!!";
        c.block(&mut b, false);
        assert_ne!(&b, b"Player!!");
        c.block(&mut b, true);
        assert_eq!(&b, b"Player!!");
    }

    /// A synthetic save for each game round-trips, including a short plain tail.
    #[test]
    fn round_trips() {
        for game in 0..GAMES.len() {
            for tail in [0usize, 4] {
                let mut plain = MAGIC.to_vec();
                plain.extend(PLAIN_MARK);
                plain.extend(1234u64.to_le_bytes());
                plain.extend((0..64 + tail).map(|i| i as u8));
                let file = encrypt(&plain, game).unwrap();
                assert!(looks(&file));
                assert!(checksum_ok(&file));
                assert_eq!(find_game(&file), Some(game));
                assert_eq!(decrypt(&file, game).unwrap(), plain);
                // The last partial block stays as it is.
                assert_eq!(file[file.len() - 4 - tail..file.len() - 4], plain[plain.len() - tail..]);
            }
        }
    }
}

