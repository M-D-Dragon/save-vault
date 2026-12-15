//! Persona 5 Royal (PC) `DATA.DAT` / `SYSTEM.DAT`. Container facts from fiber-saveutil
//! (ciferkey): "DATA", a CRC-32 (polynomial 0x04C11DB7, start 0xFFFFFFFF, not reflected,
//! no final XOR) of everything after it, a timestamp, flags (the top bit = encrypted) and
//! a 16-byte IV. From 0x20 the rest is AES-256-CBC: the sizes (header, packed header,
//! data, packed data), the save's flags (1 = header zlib, 2 = data zlib) and a CRC of the
//! unpacked data, then the load-screen header and the game data, each padded to 16 bytes.

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};

const KEY: [u8; 32] = [
    0xde, 0x53, 0x99, 0x4b, 0x49, 0x18, 0x4a, 0x83, 0x8e, 0xb6, 0x40, 0xb8, 0x73, 0xb2, 0x03, 0x7e, 0xf3, 0x57, 0x9f, 0x12, 0x29,
    0xad, 0x43, 0xd3, 0x95, 0x41, 0x95, 0x0b, 0x7c, 0x81, 0x24, 0x5d,
];

pub fn crc(d: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = (i as u32) << 24;
            for _ in 0..8 {
                c = if c & 0x8000_0000 != 0 { (c << 1) ^ 0x04C1_1DB7 } else { c << 1 };
            }
            *e = c;
        }
        t
    });
    d.iter().fold(0xFFFF_FFFF, |c, &b| (c << 8) ^ t[((c >> 24) as u8 ^ b) as usize])
}

fn u32_at(d: &[u8], o: usize) -> usize {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) as usize
}
fn u16_at(d: &[u8], o: usize) -> usize {
    u16::from_le_bytes(d[o..o + 2].try_into().unwrap()) as usize
}
fn align(v: usize) -> usize {
    (v + 15) & !15
}

fn iv(d: &[u8]) -> [u8; 16] {
    d[0x10..0x20].try_into().unwrap()
}

/// The file with its encrypted part decrypted (the flags are left as they are).
fn plain(d: &[u8]) -> Option<Vec<u8>> {
    if d.len() < 0x40 || &d[..4] != b"DATA" || (d.len() - 0x20) % 16 != 0 {
        return None;
    }
    if crc(&d[8..]) != u32_at(d, 4) as u32 {
        return None;
    }
    let mut out = d.to_vec();
    if u32_at(d, 12) >> 31 == 1 {
        let mut c = cbc::Decryptor::<aes::Aes256>::new(&KEY.into(), &iv(d).into());
        for b in out[0x20..].chunks_exact_mut(16) {
            c.decrypt_block_mut(b.into());
        }
    }
    Some(out)
}

/// What stays the same when the game data changes (the file up to the data), and the
/// unpacked game data.
pub fn unpack(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let p = plain(d)?;
    let (hs, hsc, ds, dsc, flags) = (u16_at(&p, 0x20), u16_at(&p, 0x22), u32_at(&p, 0x24), u32_at(&p, 0x28), u32_at(&p, 0x2C));
    let at = align(if flags & 1 != 0 { hsc } else { hs });
    if at < 0x40 || at > p.len() {
        return None;
    }
    let data = if flags & 2 != 0 {
        let raw = p.get(at..at + dsc)?;
        let mut out = Vec::with_capacity(ds);
        std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(raw), &mut out).ok()?;
        out
    } else {
        p.get(at..at + ds)?.to_vec()
    };
    if data.len() != ds || crc(&data) != u32_at(&p, 0x30) as u32 {
        return None;
    }
    Some((p[..at].to_vec(), data))
}

pub fn pack(head: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = head.to_vec();
    let flags = u32_at(head, 0x2C);
    out[0x24..0x28].copy_from_slice(&(data.len() as u32).to_le_bytes());
    out[0x30..0x34].copy_from_slice(&crc(data).to_le_bytes());
    let body = if flags & 2 != 0 {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut z, data).unwrap();
        let z = z.finish().unwrap();
        out[0x28..0x2C].copy_from_slice(&(z.len() as u32).to_le_bytes());
        z
    } else {
        data.to_vec()
    };
    out.extend(&body);
    out.resize(align(out.len()), 0);
    if u32_at(head, 12) >> 31 == 1 {
        let mut c = cbc::Encryptor::<aes::Aes256>::new(&KEY.into(), &iv(head).into());
        for b in out[0x20..].chunks_exact_mut(16) {
            c.encrypt_block_mut(b.into());
        }
    }
    let sum = crc(&out[8..]);
    out[4..8].copy_from_slice(&sum.to_le_bytes());
    out
}

// ------------------------------------------------------------------ the game data
//
// Worked out from sample PC saves (data version 0x31): ten party records of 0x2B0 bytes
// from 0x18 — the character's number at +0x10, HP +0x14, SP +0x18, the protagonist's own
// level +0x20 and experience +0x24, then 12 Persona slots of 0x30 bytes from +0x4C (the
// Persona layout as documented for the PS4 saves: id +2, level +4, experience +8, eight
// skills, then strength, magic, endurance, agility and luck from +0x1C). The party's
// levels are their Persona's. A second copy of the table sits at 0x18528. Money is the
// u32 at 0x35C0.

use super::fields::{Builder, Checksum, Kind};
use super::p5r_items::ITEMS;
use super::p5r_tables::{PERSONAS, SKILLS, TRAITS};
use crate::tree::TreeDoc;

pub const DATA_LEN: usize = 0x30720;
const TABLE: usize = 0x18;
const COPY: usize = 0x18528;
const REC: usize = 0x2B0;
const MONEY: usize = 0x35C0;
/// Item counts: one byte per item, by category (title, first byte, how many, the item
/// number of the first, what can be changed). A second copy of each list sits 0x18510 bytes
/// further on and is written too while it matches.
const ITEM_LISTS: [(&str, usize, usize, u16, Items); 9] = [
    ("Melee weapons", 0x1B30, 296, 0x1000, Items::Count),
    ("Guns", 0x3430, 256, 0x7000, Items::Count),
    ("Armour", 0x1F30, 301, 0x5000, Items::Count),
    ("Accessories", 0x2330, 512, 0x3000, Items::Count),
    ("Consumables", 0x2530, 696, 0x2000, Items::Count),
    ("Skill cards", 0x2E30, 401, 0x4000, Items::Count),
    ("Materials and treasures", 0x2A30, 256, 0x8000, Items::Count),
    ("Outfits", 0x3230, 286, 0xA000, Items::Owned),
    ("Key items", 0x2930, 256, 0x9000, Items::Shown),
];
const ITEM_COPY: usize = 0x18510;
/// The most of one item the game lets you carry.
const MAX_ITEM: i64 = 99;

#[derive(Clone, Copy, PartialEq)]
enum Items {
    Count,
    /// Owned or not (0 or 1).
    Owned,
    /// Story items: listed when held, not changed.
    Shown,
}

/// The five social stats: points, u16 each.
const SOCIAL: usize = 0x139E0;
const SOCIAL_NAMES: [&str; 5] = ["Knowledge", "Charm", "Proficiency", "Guts", "Kindness"];
/// Confidants: 23 slots of 16 bytes, the Confidant's number at +6, rank +8, points +10.
const CONFIDANTS: usize = 0x136A0;
/// Confidant numbers, their arcana and who they are; `false` = the story raises the rank
/// (shown, not changed).
const CONFIDANT_NAMES: [(u16, &str, bool); 24] = [
    (1, "Fool (Igor)", false),
    (2, "Magician (Morgana)", false),
    (3, "Priestess (Makoto)", true),
    (4, "Empress (Haru)", true),
    (5, "Emperor (Yusuke)", true),
    (6, "Hierophant (Sojiro)", true),
    (7, "Lovers (Ann)", true),
    (8, "Chariot (Ryuji)", true),
    (9, "Justice (Akechi)", true),
    (10, "Hermit (Futaba)", true),
    (11, "Fortune (Chihaya)", true),
    (12, "Strength (Caroline and Justine)", false),
    (13, "Hanged Man (Iwai)", true),
    (14, "Death (Takemi)", true),
    (15, "Temperance (Kawakami)", true),
    (16, "Devil (Ohya)", true),
    (17, "Tower (Shinya)", true),
    (18, "Star (Hifumi)", true),
    (19, "Moon (Mishima)", false),
    (20, "Sun (Yoshida)", false),
    (21, "Judgement (Sae)", false),
    (33, "Faith (Kasumi)", true),
    (35, "Councillor (Maruki)", true),
    (36, "Faith (Sumire)", true),
];

fn item_name(id: u16) -> Option<&'static str> {
    ITEMS.binary_search_by_key(&id, |e| e.0).ok().map(|i| ITEMS[i].1)
}

const NAMES: [&str; 10] = ["Joker", "Ryuji", "Morgana", "Ann", "Yusuke", "Makoto", "Haru", "Futaba", "Akechi", "Kasumi"];

/// The choices for a Persona, trait or skill field, sorted by name; the current value is
/// always one of them (an id missing from the table shows as "#id"), and "None" is id 0.
fn options(table: &[(u16, &str)], none: bool, cur: u16) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = table.iter().map(|&(i, n)| (n.to_string(), u64::from(i))).collect();
    v.sort_by_key(|a| a.0.to_lowercase());
    if none {
        v.insert(0, ("None".to_string(), 0));
    }
    if !v.iter().any(|(_, i)| *i == u64::from(cur)) {
        v.insert(0, (format!("#{cur}"), u64::from(cur)));
    }
    v
}

fn id(d: &[u8], c: usize) -> usize {
    u32_at(d, TABLE + REC * c + 0x10)
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == DATA_LEN && (0..10).all(|c| id(d, c) == c + 1)
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not Persona 5 Royal game data".into());
    }
    let mut b = Builder::new(d);
    for (c, who) in NAMES.into_iter().enumerate() {
        let r = TABLE + REC * c;
        let twin = COPY + REC * c;
        let same = |o: usize, n: usize| d.get(twin + o..twin + o + n) == d.get(r + o..r + o + n);
        let mut f = |k: &str, o: usize, kind: Kind, lo: i64, hi: i64, n: usize| {
            b.ranged(&[who, k], r + o, kind, lo, hi);
            if same(o, n) {
                b.mirror(&[who, k], twin + o);
            }
        };
        f("HP", 0x14, Kind::I32, 0, 999, 4);
        f("SP", 0x18, Kind::I32, 0, 999, 4);
        if c == 0 {
            f("Level", 0x20, Kind::I32, 1, 99, 4);
            f("Experience", 0x24, Kind::I32, 0, 99_999_999, 4);
        }
        for slot in 0..if c == 0 { 12 } else { 1 } {
            let p = 0x4C + 0x30 * slot;
            let pid = u16::from_le_bytes([d[r + p + 2], d[r + p + 3]]);
            if pid == 0 {
                continue;
            }
            let label = if c == 0 { format!("Persona {:02}", slot + 1) } else { "Persona".to_string() };
            let mut g = |k: &str, o: usize, kind: Kind, lo: i64, hi: i64, n: usize| {
                b.ranged(&[who, &label, k], r + p + o, kind, lo, hi);
                if same(p + o, n) {
                    b.mirror(&[who, &label, k], twin + p + o);
                }
            };
            g("Level", 4, Kind::U8, 1, 99, 1);
            g("Experience", 8, Kind::I32, 0, 99_999_999, 4);
            for (i, s) in ["Strength", "Magic", "Endurance", "Agility", "Luck"].into_iter().enumerate() {
                g(s, 0x1C + i, Kind::U8, 1, 99, 1);
            }
            // Names: the Persona (id +2), its trait (+6) and eight skills (+0x0C).
            let mut pk = |k: &str, o: usize, table: &[(u16, &str)], none: bool| {
                let cur = u16::from_le_bytes([d[r + p + o], d[r + p + o + 1]]);
                let list = options(table, none, cur);
                if b.pick(&[who, &label, k], r + p + o, Kind::U16, &list).is_some() && same(p + o, 2) {
                    b.mirror(&[who, &label, k], twin + p + o);
                }
            };
            pk("Persona", 2, PERSONAS, false);
            pk("Trait", 6, TRAITS, true);
            for i in 0..8 {
                pk(&format!("Skill {}", i + 1), 0x0C + 2 * i, SKILLS, true);
            }
        }
    }
    // Money: after the item counts (found by comparing saves from different days).
    if u32_at(d, MONEY) <= 9_999_999 {
        b.ranged(&["Joker", "Money"], MONEY, Kind::U32, 0, 9_999_999);
    }
    for (i, name) in SOCIAL_NAMES.into_iter().enumerate() {
        let at = SOCIAL + 2 * i;
        if u16_at(d, at) <= 999 {
            b.ranged(&["Social stats", name], at, Kind::U16, 0, 999);
        } else {
            b.info(&["Social stats", name], u16_at(d, at) as u64);
        }
    }
    let mut met = Vec::new();
    for slot in 0..23 {
        let at = CONFIDANTS + 16 * slot;
        let who = u16_at(d, at + 6) as u16;
        // A number seen twice (damaged data) keeps its first slot only.
        if who == 0 || met.contains(&who) {
            continue;
        }
        met.push(who);
        let (name, editable) = match CONFIDANT_NAMES.iter().find(|c| c.0 == who) {
            Some(&(_, n, e)) => (n.to_string(), e),
            None => (format!("Confidant {who}"), false),
        };
        let rank = u16_at(d, at + 8);
        if editable && rank <= 10 {
            b.ranged(&["Confidants", &name, "Rank"], at + 8, Kind::U16, 0, 10);
        } else {
            b.info(&["Confidants", &name, "Rank"], rank as u64);
        }
        b.info(&["Confidants", &name, "Points"], u16_at(d, at + 10) as u64);
    }
    for (title, start, count, first, how) in ITEM_LISTS {
        let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for k in 0..count {
            let at = start + k;
            let held = d[at];
            let id = first + k as u16;
            let Some(base) = item_name(id).map(str::to_string).or_else(|| (held != 0).then(|| format!("Item {id:04X}"))) else { continue };
            if how == Items::Shown && held == 0 {
                continue;
            }
            let label = match item_name(id) {
                Some(name) => {
                    let n = seen.entry(name).or_default();
                    *n += 1;
                    if *n > 1 { format!("{base} ({n})") } else { base }
                }
                None => base,
            };
            let path = ["Items", title, &label];
            let cap = if how == Items::Owned { 1 } else { MAX_ITEM };
            if how == Items::Shown || i64::from(held) > cap {
                b.info(&path, held as u64);
                continue;
            }
            b.ranged(&path, at, Kind::U8, 0, cap);
            if d.get(at + ITEM_COPY) == Some(&held) {
                b.mirror(&path, at + ITEM_COPY);
            }
        }
    }
    Ok(b.finish("Persona 5 Royal save", Checksum::None).with_note(
        crate::i18n::tx("Money, social stats, Confidant ranks, item counts, and HP, SP, levels, experience and Persona stats for the Phantom Thieves (a party member's level is their Persona's)."),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_check_value() {
        // CRC-32/MPEG-2 check value.
        assert_eq!(crc(b"123456789"), 0x0376_E6E7);
    }

    #[test]
    fn round_trip() {
        let mut head = vec![0u8; 0x40];
        head[..4].copy_from_slice(b"DATA");
        head[12..16].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        head[0x10..0x20].copy_from_slice(&[9; 16]);
        head[0x20..0x22].copy_from_slice(&0x40u16.to_le_bytes());
        head[0x2C..0x30].copy_from_slice(&2u32.to_le_bytes());
        let data: Vec<u8> = (0..5000u32).map(|i| (i % 7) as u8).collect();
        let file = pack(&head, &data);
        let (h, d) = unpack(&file).unwrap();
        assert_eq!(d, data);
        assert_eq!(pack(&h, &d), file);
    }

    /// Persona, trait and skill ids show as names, can be changed to another name, and
    /// both copies of the table are written.
    #[test]
    fn names_for_personas_traits_and_skills() {
        let mut d = vec![0u8; DATA_LEN];
        for c in 0..10 {
            d[TABLE + REC * c + 0x10] = c as u8 + 1;
        }
        let slot = TABLE + 0x4C;
        let put = |d: &mut Vec<u8>, o: usize, v: u16| d[o..o + 2].copy_from_slice(&v.to_le_bytes());
        put(&mut d, slot + 2, 81);
        d[slot + 4] = 14;
        put(&mut d, slot + 6, 78);
        put(&mut d, slot + 0x0C, 82);
        put(&mut d, slot + 0x0E, 9999);
        let (a, b) = (COPY..COPY + REC * 10, TABLE..TABLE + REC * 10);
        let table = d[b.clone()].to_vec();
        d[a].copy_from_slice(&table);
        let mut doc = parse(&d).unwrap();
        let get = |doc: &TreeDoc, k: &str| doc.view.pointer(&format!("/Joker/Persona 01/{k}")).cloned();
        assert_eq!(get(&doc, "Persona"), Some("Inugami".into()));
        assert_eq!(get(&doc, "Trait"), Some("Foul Odor".into()));
        assert_eq!(get(&doc, "Skill 1"), Some("Pulinpa".into()));
        assert_eq!(get(&doc, "Skill 2"), Some("#9999".into()));
        assert_eq!(get(&doc, "Skill 3"), Some("None".into()));
        doc.set("/Joker/Persona 01/Persona", "Lucifer (#230)".into()).unwrap();
        doc.set("/Joker/Persona 01/Skill 3", "Agi".into()).unwrap();
        let out = doc.to_bytes().unwrap();
        for base in [slot, slot - TABLE + COPY] {
            assert_eq!(u16::from_le_bytes([out[base + 2], out[base + 3]]), 230);
            assert_eq!(u16::from_le_bytes([out[base + 0x10], out[base + 0x11]]), 10);
            assert_eq!(u16::from_le_bytes([out[base + 0x0E], out[base + 0x0F]]), 9999);
        }
        // Names are unique, so every one maps back to a single id.
        for t in [PERSONAS, SKILLS, TRAITS] {
            let mut n: Vec<&str> = t.iter().map(|e| e.1).collect();
            n.sort();
            n.dedup();
            assert_eq!(n.len(), t.len());
        }
    }

    #[test]
    fn items_confidants_and_social_stats() {
        let mut d = vec![0u8; DATA_LEN];
        for c in 0..10 {
            d[TABLE + REC * c + 0x10] = c as u8 + 1;
        }
        let put = |d: &mut Vec<u8>, o: usize, v: u16| d[o..o + 2].copy_from_slice(&v.to_le_bytes());
        put(&mut d, SOCIAL + 2, 52);
        put(&mut d, SOCIAL + 8, 1200);
        // Ryuji (rank 4) and Igor (story rank 5).
        put(&mut d, CONFIDANTS + 6, 8);
        put(&mut d, CONFIDANTS + 8, 4);
        put(&mut d, CONFIDANTS + 10, 55);
        put(&mut d, CONFIDANTS + 16 + 6, 1);
        put(&mut d, CONFIDANTS + 16 + 8, 5);
        // Consumable 0x2001 (named), 3 held, both copies; an unnamed key item held.
        let medicine = 0x2530 + 1;
        d[medicine] = 3;
        d[medicine + ITEM_COPY] = 3;
        d[0x2930 + 49] = 1;
        let mut doc = parse(&d).unwrap();
        let name = item_name(0x2001).unwrap();
        let ptr = format!("/Items/Consumables/{name}");
        assert_eq!(doc.view.pointer(&ptr).unwrap(), 3);
        assert_eq!(doc.view.pointer("/Social stats/Charm").unwrap(), 52);
        assert!(!doc.editable.contains_key("/Social stats/Kindness"), "out of range: shown only");
        assert_eq!(doc.view.pointer("/Confidants/Chariot (Ryuji)/Rank").unwrap(), 4);
        assert!(doc.editable.contains_key("/Confidants/Chariot (Ryuji)/Rank"));
        assert!(!doc.editable.contains_key("/Confidants/Fool (Igor)/Rank"), "the story sets this one");
        assert_eq!(doc.view.pointer("/Items/Key items/Item 9031").unwrap(), 1);
        assert!(!doc.editable.contains_key("/Items/Key items/Item 9031"));
        assert!(doc.view.pointer("/Items/Key items").unwrap().as_object().unwrap().len() == 1, "only held key items");
        assert!(doc.set(&ptr, MAX_ITEM.into()).is_ok());
        assert!(doc.set(&ptr, (MAX_ITEM + 1).into()).is_err());
        doc.set("/Confidants/Chariot (Ryuji)/Rank", 10.into()).unwrap();
        doc.set("/Social stats/Charm", 999.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out[medicine], 99);
        assert_eq!(out[medicine + ITEM_COPY], 99);
        assert_eq!(u16_at(&out, CONFIDANTS + 8), 10);
        assert_eq!(u16_at(&out, SOCIAL + 2), 999);
        let changed = out.iter().zip(&d).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 5);
        assert_eq!(parse(&out).unwrap().view.pointer(&ptr).unwrap(), 99);
    }

    #[test]
    fn item_names_are_sorted() {
        assert!(ITEMS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    /// SAVE_EDITOR_P5R_DIR = a folder of DATAnn/DATA.DAT: every save opens, edits one item,
    /// a Confidant and a social stat, packs and reads back.
    #[test]
    #[ignore]
    fn real_folder() {
        let dir = std::env::var("SAVE_EDITOR_P5R_DIR").unwrap();
        let mut n = 0;
        let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path().join("DATA.DAT")).filter(|p| p.exists()).collect();
        paths.sort();
        for path in paths {
            let file = std::fs::read(&path).unwrap();
            let (h, data) = unpack(&file).unwrap();
            let mut doc = parse(&data).unwrap();
            assert_eq!(doc.to_bytes().unwrap(), data);
            let held = |doc: &TreeDoc, g: &str| doc.view.pointer(&format!("/Items/{g}")).and_then(|v| v.as_object().map(|m| m.values().filter(|x| x.as_u64() != Some(0)).count())).unwrap_or(0);
            let conf: Vec<String> = doc.view.pointer("/Confidants").and_then(|v| v.as_object()).map(|m| m.iter().map(|(k, v)| format!("{k} {}", v["Rank"])).collect()).unwrap_or_default();
            println!("{}: social {} | {} | consumables held {} materials {} key {}", path.display(), doc.view["Social stats"], conf.join(", "), held(&doc, "Consumables"), held(&doc, "Materials and treasures"), held(&doc, "Key items"));
            let mut edits = vec![("/Social stats/Guts".to_string(), 77)];
            if let Some(k) = doc.editable.keys().find(|k| k.starts_with("/Items/Consumables/")) {
                edits.push((k.clone(), 42));
            }
            if let Some(k) = doc.editable.keys().find(|k| k.starts_with("/Confidants/")) {
                edits.push((k.clone(), 9));
            }
            for (k, v) in &edits {
                doc.set(k, (*v).into()).unwrap();
            }
            let again = unpack(&pack(&h, &doc.to_bytes().unwrap())).unwrap().1;
            let back = parse(&again).unwrap();
            for (k, v) in &edits {
                assert_eq!(back.view.pointer(k).unwrap(), *v, "{k}");
            }
            assert_eq!(back.view, doc.view);
            n += 1;
        }
        assert!(n > 0);
    }

    /// Research aid: SAVE_EDITOR_P5R = a DATA.DAT; writes the data next to it as .plain.
    #[test]
    #[ignore]
    fn real_file() {
        let path = std::env::var("SAVE_EDITOR_P5R").unwrap();
        let d = std::fs::read(&path).unwrap();
        let (h, data) = unpack(&d).expect("unpack");
        println!("head {} data {} flags {:x}", h.len(), data.len(), u32_at(&h, 0x2C));
        let again = pack(&h, &data);
        assert_eq!(unpack(&again).unwrap().1, data);
        let doc = parse(&data).unwrap();
        for k in ["Persona", "Trait", "Skill 1", "Skill 8"] {
            println!("{k}: {:?}", doc.view.pointer(&format!("/Joker/Persona 01/{k}")));
        }
        println!("{:?}", doc.view.pointer("/Ryuji/Persona"));
        std::fs::write(format!("{path}.plain"), &data).unwrap();
        std::fs::write(format!("{path}.head"), &h).unwrap();
    }
}
