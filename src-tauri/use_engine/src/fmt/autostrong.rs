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

    /// A value in a synthetic save.
    pub(crate) enum Node {
        U32(u32),
        /// A 16-byte value (a GUID), aligned to 16 from the file start.
        Guid([u8; 16]),
        /// An array of this many zero bytes (type 4, unsigned 8-bit).
        Bytes(usize),
        Object(Vec<(&'static str, Node)>),
        Objects(Vec<Vec<(&'static str, Node)>>),
    }

    fn class(d: &mut Vec<u8>, fields: &[(&'static str, Node)]) {
        let p = |d: &mut Vec<u8>, v: u32| d.extend(v.to_le_bytes());
        p(d, fields.len() as u32);
        p(d, 0x1234_5678);
        for (name, v) in fields {
            p(d, super::super::ree::name_hash(name));
            match v {
                Node::U32(n) => {
                    p(d, 8);
                    p(d, 4);
                    p(d, *n);
                }
                Node::Guid(g) => {
                    p(d, 0x10);
                    p(d, 16);
                    while d.len() % 16 != 0 {
                        d.push(0);
                    }
                    d.extend(g);
                }
                Node::Bytes(n) => {
                    p(d, u32::MAX);
                    p(d, 4);
                    p(d, 1);
                    p(d, *n as u32);
                    p(d, 0);
                    d.resize(d.len() + n, 0);
                    while d.len() % 4 != 0 {
                        d.push(0);
                    }
                }
                Node::Object(o) => {
                    p(d, 0x11);
                    class(d, o);
                }
                Node::Objects(list) => {
                    p(d, u32::MAX);
                    p(d, 0x11);
                    p(d, 8);
                    p(d, list.len() as u32);
                    p(d, 1);
                    for o in list {
                        class(d, o);
                    }
                }
            }
        }
    }

    /// The encrypted file of `game` holding one object (name hash `root`) with `fields`.
    pub(crate) fn synthetic(game: usize, root: u32, fields: &[(&'static str, Node)]) -> Vec<u8> {
        let mut d = MAGIC.to_vec();
        d.extend(PLAIN_MARK);
        d.extend(4242u64.to_le_bytes());
        d.extend(root.to_le_bytes());
        class(&mut d, fields);
        encrypt(&d, game).unwrap()
    }

    /// Opens a synthetic save the way the app does, checks its screen, edits `ptr` and saves.
    pub(crate) fn check_screen(file: &[u8], screen: &str, ptr: &str, before: u32, after: u32) {
        use crate::formats::{decode_with, encode, Content, Options};
        let dec = decode_with(file, &Options::default());
        let Content::Tree(mut doc) = dec.content.clone() else { panic!("not a tree: {:?}", dec.hint) };
        assert_eq!(crate::game_ui::detect(&doc.kind_name, &doc.view).and_then(|g| g.name()), Some(screen));
        assert_eq!(encode(&dec.layers, &dec.content).unwrap(), file);
        let r = crate::game_ui::simple::resolve(&doc.view, ptr);
        assert_eq!(doc.view.pointer(&r), Some(&serde_json::Value::from(before)), "{r}");
        doc.set(&r, serde_json::Value::from(after)).unwrap();
        let out = encode(&dec.layers, &Content::Tree(doc)).unwrap();
        assert_eq!(out.len(), file.len());
        assert!(checksum_ok(&out));
        let Content::Tree(back) = decode_with(&out, &Options::default()).content else { panic!() };
        assert_eq!(back.view.pointer(&r), Some(&serde_json::Value::from(after)));
    }

    #[test]
    fn re2_screen() {
        use Node::*;
        let file = synthetic(
            0,
            0x7c41_6083,
            &[(
                "GameSaveDataList",
                Objects(vec![
                    vec![("SaveTimes", U32(40)), ("Hash", U32(3_746_915_109))],
                    vec![("StartTimeOfRecord054", U32(0)), ("OpenItemBox", U32(68)), ("Hash", U32(3_066_583_330))],
                ]),
            )],
        );
        check_screen(&file, "Resident Evil 2 (2019)", "/#7c416083/GameSaveDataList/@3746915109/SaveTimes", 40, 12);
    }

    #[test]
    fn re3_screen() {
        use Node::*;
        let file = synthetic(
            1,
            0x7c41_6083,
            &[(
                "GameSaveDataList",
                Objects(vec![
                    vec![("SaveTimes", U32(7)), ("DeadCount", U32(2)), ("Hash", U32(3_746_915_109))],
                    vec![("NemesisDownCount", U32(5)), ("Hash", U32(3_066_583_330))],
                ]),
            )],
        );
        check_screen(&file, "Resident Evil 3 (2020)", "/#7c416083/GameSaveDataList/@3066583330/NemesisDownCount", 5, 9);
    }

    /// RE2 and RE3 share a root and a layout; each opens on its own screen whatever key it came with.
    #[test]
    fn re2_and_re3_screens_do_not_overlap() {
        use crate::formats::{decode_with, Content, Options};
        use Node::*;
        let re2 = || {
            vec![(
                "GameSaveDataList",
                Objects(vec![
                    vec![("SaveTimes", U32(3)), ("Hash", U32(3_746_915_109))],
                    vec![("StartTimeOfRecord054", U32(0)), ("Hash", U32(3_066_583_330))],
                ]),
            )]
        };
        let re3 = || {
            vec![(
                "GameSaveDataList",
                Objects(vec![
                    vec![("SaveTimes", U32(3)), ("Hash", U32(3_746_915_109))],
                    vec![("NemesisDownCount", U32(0)), ("Hash", U32(3_066_583_330))],
                ]),
            )]
        };
        for game in [0, 1] {
            for (fields, want) in [(re2(), "Resident Evil 2 (2019)"), (re3(), "Resident Evil 3 (2020)")] {
                let file = synthetic(game, 0x7c41_6083, &fields);
                let Content::Tree(doc) = decode_with(&file, &Options::default()).content else { panic!() };
                assert_eq!(crate::game_ui::detect(&doc.kind_name, &doc.view).and_then(|g| g.name()), Some(want));
            }
        }
    }

    #[test]
    fn re7_screen() {
        use Node::*;
        let file = synthetic(
            2,
            0x0511_4cb5,
            &[
                ("RestartCount", U32(45)),
                ("InventorySaveDataDicList", Object(vec![("Table", Objects(vec![vec![("Key", U32(0))]]))])),
            ],
        );
        check_screen(&file, "Resident Evil 7: Biohazard", "/#05114cb5/RestartCount", 45, 0);
    }

    #[test]
    fn village_screen() {
        use Node::*;
        let inventory = [0x74, 0xFD, 0xC7, 0x2D, 0xBD, 0xF7, 0x02, 0x03, 0x15, 0x74, 0x94, 0x9C, 0xE9, 0xE5, 0x2C, 0x4A];
        let rank = [0xBD, 0xFC, 0xE7, 0x3A, 0x2E, 0xAE, 0x50, 0x0F, 0x25, 0x52, 0x14, 0xAC, 0x80, 0xCE, 0x1F, 0x02];
        let file = synthetic(
            3,
            0x7c41_6083,
            &[(
                "SaveList",
                Objects(vec![
                    vec![("SaveGuid", Guid(rank)), ("rankPoint", U32(3000))],
                    vec![
                        ("SaveGuid", Guid(inventory)),
                        ("money", U32(1500)),
                        ("datas", Objects(vec![vec![("work", Object(vec![("ItemID", U32(7)), ("StackSize", U32(3))]))]])),
                    ],
                ]),
            )],
        );
        let money = "/#7c416083/SaveList/=74 FD C7 2D BD F7 02 03 15 74 94 9C E9 E5 2C 4A/money";
        check_screen(&file, "Resident Evil Village", money, 1500, 99_999);
        let stack = "/#7c416083/SaveList/=74 FD C7 2D BD F7 02 03 15 74 94 9C E9 E5 2C 4A/datas/0/work/StackSize";
        check_screen(&file, "Resident Evil Village", stack, 3, 10);
    }

    #[test]
    fn village_system_screen() {
        use Node::*;
        let empty = || vec![("Version", U32(1))];
        let file = synthetic(
            3,
            0xe1d9_97cd,
            &[(
                "SystemSaveList",
                Objects(vec![
                    empty(),
                    empty(),
                    vec![("CountOfGameClears", U32(2))],
                    empty(),
                    vec![("CP", U32(45_000))],
                ]),
            )],
        );
        check_screen(&file, "Resident Evil Village (system data)", "/#e1d997cd/SystemSaveList/4/CP", 45_000, 120_000);
    }

    #[test]
    fn dmc5_screen() {
        use Node::*;
        let file = synthetic(
            4,
            0x0511_4cb5,
            &[("Data", Bytes(10)), ("RedOrbCount", U32(52_000)), ("Data", Bytes(5000)), ("GoldOrbCount", U32(3))],
        );
        check_screen(&file, "Devil May Cry 5", "/#05114cb5/GoldOrbCount", 3, 10);
        check_screen(&file, "Devil May Cry 5", "/#05114cb5/RedOrbCount", 52_000, 999_999);
        // A picture-sized byte array is kept whole instead of one value per byte.
        let crate::formats::Content::Tree(doc) = crate::formats::decode_with(&file, &Default::default()).content else {
            panic!()
        };
        let root = &doc.view["#05114cb5"];
        assert_eq!(root["Data"].as_array().map(Vec::len), Some(10));
        assert_eq!(root.as_object().unwrap().values().filter(|v| *v == "<5000 bytes of data>").count(), 1);
    }

    /// Research aid: AUTOSTRONG_SAVE (a real save) decrypts, parses and encrypts back byte for byte.
    #[test]
    #[ignore]
    fn real_save() {
        let d = std::fs::read(std::env::var("AUTOSTRONG_SAVE").unwrap()).unwrap();
        let g = find_game(&d).expect("game");
        assert!(checksum_ok(&d));
        let p = decrypt(&d, g).unwrap();
        assert_eq!(encrypt(&p, g).unwrap(), d);
        let doc = super::super::ree::parse_at(&p, DATA).unwrap();
        println!("{} {} values", GAMES[g].title, doc.editable.len());
    }

    /// Research aid: opens AUTOSTRONG_SAVE the way the app does, names its screen, prints the
    /// values at the pointers in AUTOSTRONG_PTRS (comma separated), writes it back unchanged
    /// and with AUTOSTRONG_EDIT (pointer=value) applied.
    #[test]
    #[ignore]
    fn real_save_screen() {
        use crate::formats::{decode_with, encode, same_data, Content, Options};
        let path = std::path::PathBuf::from(std::env::var("AUTOSTRONG_SAVE").unwrap());
        let raw = std::fs::read(&path).unwrap();
        let t = std::time::Instant::now();
        let dec = decode_with(&raw, &Options::for_path(&path));
        println!("{} in {:?}", crate::formats::describe(&dec.layers, &dec.content), t.elapsed());
        let Content::Tree(mut doc) = dec.content.clone() else { panic!("not a tree: {:?}", dec.hint) };
        let t = std::time::Instant::now();
        let game = crate::game_ui::detect(&doc.kind_name, &doc.view);
        println!("detect {:?}", t.elapsed());
        println!("screen: {:?}", game.and_then(|g| g.name()));
        for p in std::env::var("AUTOSTRONG_PTRS").unwrap_or_default().split(',').filter(|p| !p.is_empty()) {
            let r = crate::game_ui::simple::resolve(&doc.view, p);
            let v = doc.view.pointer(&r).map(|v| { let t = v.to_string(); t[..t.len().min(200)].to_string() });
            println!("{p} -> {v:?} editable={}", doc.editable.contains_key(&r));
        }
        let t = std::time::Instant::now();
        assert_eq!(encode(&dec.layers, &dec.content).unwrap(), raw, "unchanged round trip");
        println!("encode {:?}", t.elapsed());
        if let Ok(e) = std::env::var("AUTOSTRONG_EDIT") {
            let (p, v) = e.rsplit_once('=').unwrap();
            let r = crate::game_ui::simple::resolve(&doc.view, p);
            doc.set(&r, serde_json::from_str(v).unwrap()).unwrap();
            let content = Content::Tree(doc);
            let out = encode(&dec.layers, &content).unwrap();
            assert!(checksum_ok(&out));
            let back = decode_with(&out, &Options::for_path(&path));
            assert!(same_data(&back.content, &content));
            let Content::Tree(b) = back.content else { panic!() };
            println!("edited {p} -> {}", b.view.pointer(&r).unwrap());
        }
    }
}
