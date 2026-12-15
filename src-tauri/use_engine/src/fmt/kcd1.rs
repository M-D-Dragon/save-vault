//! Kingdom Come: Deliverance (the first game): the save data inside a `.whs` (the `kcd` layer
//! unpacks it). The record tree is the second game's (see `kcd2`), with the souls one level
//! shallower: `01F4` → `01F6` → `7317` → `3529` holds a u32 count, then `115E` souls. A soul
//! is a 16-byte GUID, then records; `1302` holds a GUID and the soul's name (the player is
//! `Dude`), `12FC` → `092A` → `1385` the stats and `138D` the skills, each a run of
//! (u32 id, u32 experience) pairs ended by id 0xFFFFFFFF.
//!
//! Experience is kept in 1/128ths. The game's own table (rpg_param: XPLevelBase 20,
//! XPLevelDiff 30; a level n costs base + diff × n) puts level 20, the top, at 6,700, and every
//! maxed skill in a public 100% playthrough sits at exactly 6,700 × 128. Skill ids and names
//! follow the game's skill table. Stats top out at 6,650 instead, which that table doesn't
//! explain, so stats are only shown.

use super::fields::{Builder, Checksum, Kind};
use super::kcd2::{only, records, u16_at, u32_at};
use crate::tree::TreeDoc;

pub const KIND: &str = "Kingdom Come: Deliverance save";

/// Experience to reach each level is base × n + diff × n(n+1)/2.
const BASE: u32 = 20;
const DIFF: u32 = 30;
const TOP_LEVEL: u32 = 20;
const SCALE_SHIFT: u32 = 7;

/// Skill ids of the game's skill table and the names the game shows for them.
const SKILLS: [(u32, &str); 17] = [
    (0, "Stealth"),
    (1, "Horsemanship"),
    (2, "Warfare"),
    (4, "Lockpicking"),
    (5, "Pickpocketing"),
    (6, "Alchemy"),
    (8, "Maintenance"),
    (13, "Drinking"),
    (14, "Hunter"),
    (15, "Defence"),
    (16, "Sword"),
    (17, "Axe"),
    (18, "Bow"),
    (21, "Mace"),
    (24, "Unarmed"),
    (25, "Herbalism"),
    (26, "Reading"),
];
const STATS: [(u32, &str); 4] = [(0, "Strength"), (1, "Agility"), (2, "Vitality"), (3, "Speech")];

fn needed(level: u32) -> u32 {
    BASE * level + DIFF * level * (level + 1) / 2
}

fn level_of(xp: u32) -> u32 {
    (1..=TOP_LEVEL).take_while(|&l| needed(l) <= xp).last().unwrap_or(0)
}

/// The player's soul's records: the one soul named `Dude`.
fn player(d: &[u8], game: (usize, usize)) -> Option<(usize, usize)> {
    let (s, e) = only(d, game.0, game.1, 0x01F6)?;
    let (s, e) = only(d, s, e, 0x7317)?;
    let (s, e) = only(d, s, e, 0x3529)?;
    let mut found = None;
    for (id, a, b) in records(d, s + 4, e)? {
        if id != 0x115E || b < a + 16 {
            continue;
        }
        let Some(fields) = records(d, a + 16, b) else { continue };
        if fields.iter().any(|&(f, x, y)| f == 0x1302 && y >= x + 21 && d[x + 16..x + 21] == *b"Dude\0") {
            if found.is_some() {
                return None;
            }
            found = Some((a + 16, b));
        }
    }
    found
}

/// The (id, offset of the value) pairs of a stat or skill list.
fn pairs(d: &[u8], soul: (usize, usize), list: u16) -> Option<Vec<(u32, usize)>> {
    let (s, e) = only(d, soul.0, soul.1, 0x12FC)?;
    let (s, e) = only(d, s, e, 0x092A)?;
    let (s, e) = only(d, s, e, list)?;
    let mut out = vec![];
    let mut p = s;
    while p + 4 <= e {
        let id = u32_at(d, p)?;
        if id == u32::MAX {
            return (p + 4 == e).then_some(out);
        }
        u32_at(d, p + 4)?;
        out.push((id, p + 4));
        p += 8;
    }
    None
}

fn game(d: &[u8]) -> Option<(usize, usize)> {
    if !super::kcd2::looks(d) {
        return None;
    }
    // The first game ends with `01FD` and a padding byte rather than the second's `01FA`.
    let mut p = 4;
    loop {
        let id = u16_at(d, p)?;
        let len = u32_at(d, p + 2)? as usize;
        let end = (p + 6).checked_add(len).filter(|e| *e <= d.len())?;
        if id == 0x01F4 {
            return Some((p + 6, end));
        }
        p = end;
    }
}

pub fn looks(d: &[u8]) -> bool {
    game(d).and_then(|g| player(d, g)).is_some_and(|p| pairs(d, p, 0x138D).is_some())
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let fail = || "not a Kingdom Come: Deliverance save".to_string();
    let soul = game(d).and_then(|g| player(d, g)).ok_or_else(fail)?;
    let skills = pairs(d, soul, 0x138D).ok_or_else(fail)?;
    let stats = pairs(d, soul, 0x1385).unwrap_or_default();
    let mut b = Builder::new(d);
    let top_xp = needed(TOP_LEVEL);
    let mut edited = vec![];
    for (id, at) in skills {
        let raw = u32_at(d, at).ok_or_else(fail)?;
        let xp = raw >> SCALE_SHIFT;
        match SKILLS.iter().find(|s| s.0 == id) {
            Some((_, name)) if xp <= top_xp => {
                b.bits(&["Skills", name], at, Kind::U32, SCALE_SHIFT, 32 - SCALE_SHIFT, 0, 0, i64::from(top_xp)).ok_or_else(fail)?;
                b.info(&["Skill levels", name], level_of(xp));
                edited.push(*name);
            }
            Some((_, name)) => b.info(&["Skills", name], xp),
            None => b.info(&["Skills", &format!("Skill {id}")], xp),
        }
    }
    for (id, at) in stats {
        let xp = u32_at(d, at).ok_or_else(fail)? >> SCALE_SHIFT;
        let name = STATS.iter().find(|s| s.0 == id).map_or_else(|| format!("Stat {id}"), |s| s.1.to_string());
        b.info(&["Stats", &name], xp);
    }
    let mut doc = b.finish(KIND, Checksum::None);
    for name in edited {
        doc.follow(&format!("/Skills/{name}"), &format!("/Skill levels/{name}"), |xp| level_of(xp as u32) as i64);
    }
    Ok(doc.with_note(crate::i18n::tx("Skills are kept as experience: level 20, the top, is 6,700, and a level n costs 20 + 30 × n more. Changing the experience changes the level the game works out from it. Stats are shown as experience only.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: u16, body: &[u8]) -> Vec<u8> {
        let mut v = id.to_le_bytes().to_vec();
        v.extend((body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        v
    }

    fn list(p: &[(u32, u32)]) -> Vec<u8> {
        let mut v = vec![];
        for (id, x) in p {
            v.extend(id.to_le_bytes());
            v.extend(x.to_le_bytes());
        }
        v.extend(u32::MAX.to_le_bytes());
        v
    }

    fn soul(name: &str, skills: &[(u32, u32)]) -> Vec<u8> {
        let mut who = vec![0x33; 16];
        who.extend(format!("{name}\0").as_bytes());
        let rpg = rec(0x092A, &[rec(0x1385, &list(&[(0, 1000 * 128), (9, 5)])), rec(0x138D, &list(skills))].concat());
        let mut v = vec![0x44; 16];
        v.extend(rec(0x1302, &who));
        v.extend(rec(0x12FC, &rpg));
        rec(0x115E, &v)
    }

    fn save(souls: &[Vec<u8>]) -> Vec<u8> {
        let mut body = 2u32.to_le_bytes().to_vec();
        body.extend(souls.concat());
        let rpg = rec(0x01F6, &rec(0x7317, &rec(0x3529, &body)));
        let mut d = 20u32.to_le_bytes().to_vec();
        d.extend(rec(0x01F5, &[0; 8]));
        d.extend(rec(0x01F4, &rpg));
        d.extend(rec(0x01FD, &[]));
        d.push(0);
        d
    }

    #[test]
    fn levels_follow_the_games_table() {
        assert_eq!(needed(1), 50);
        assert_eq!(needed(20), 6_700);
        assert_eq!(level_of(0), 0);
        assert_eq!(level_of(49), 0);
        assert_eq!(level_of(50), 1);
        assert_eq!(level_of(6_699), 19);
        assert_eq!(level_of(6_700), 20);
    }

    #[test]
    fn skills_are_named_levelled_and_edited() {
        let d = save(&[soul("Teresa", &[(0, 0)]), soul("Dude", &[(2, 240 * 128 + 5), (16, 6_700 * 128), (40, 77 * 128)])]);
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view["Skills"]["Warfare"], 240);
        assert_eq!(doc.view["Skill levels"]["Warfare"], 3);
        assert_eq!(doc.view["Skill levels"]["Sword"], 20);
        assert_eq!(doc.view["Skills"]["Skill 40"], 77);
        assert!(!doc.editable.contains_key("/Skills/Skill 40"));
        assert_eq!(doc.view["Stats"]["Strength"], 1000);
        assert!(doc.set("/Skills/Warfare", serde_json::Value::from(6_701)).is_err());
        doc.set("/Skills/Warfare", serde_json::Value::from(1_850)).unwrap();
        assert_eq!(doc.view["Skill levels"]["Warfare"], 10, "the level shown follows the experience");
        let out = doc.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view["Skills"]["Warfare"], 1_850);
        assert_eq!(back.view["Skill levels"]["Warfare"], 10);
        assert_eq!(out.iter().zip(&d).filter(|(a, b)| a != b).count(), 2);
        doc.set("/Skills/Sword", serde_json::Value::from(0)).unwrap();
        assert_eq!(parse(&doc.to_bytes().unwrap()).unwrap().view, doc.view, "a skill at 0 reads back as shown");
    }

    #[test]
    fn other_saves_are_not_taken() {
        assert!(!looks(&save(&[soul("Teresa", &[(0, 0)])])));
        assert!(!looks(&save(&[soul("Dude", &[(0, 0)]), soul("Dude", &[(0, 0)])])));
        assert!(!looks(&[0; 64]));
    }

    /// SAVE_EDITOR_KCD1_DIR = a folder of the first game's .whs saves.
    #[test]
    #[ignore]
    fn real_saves() {
        let dir = std::env::var("SAVE_EDITOR_KCD1_DIR").unwrap();
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.extension().and_then(|x| x.to_str()) != Some("whs") {
                continue;
            }
            let file = std::fs::read(&path).unwrap();
            let (_, d) = super::super::kcd::open(&file).unwrap();
            let doc = parse(&d).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(doc.to_bytes().unwrap(), d);
            println!("{}: {}", path.display(), doc.view["Skill levels"]);
            n += 1;
        }
        assert!(n > 0);
    }
}
