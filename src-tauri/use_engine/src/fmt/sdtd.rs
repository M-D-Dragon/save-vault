//! 7 Days to Die player files (`Player/<id>.ttp`): `ttp\0`, a format version byte, then the
//! player's entity, inventory, quests and more. The layout changes with almost every game
//! version, so only the progression block is read: an int32 length, then a version byte, the
//! level (u16), the experience still needed for the next level (i32), the unspent skill points
//! (u16), and a count of records (a version byte, a 7-bit length-prefixed name, the level as
//! one byte, an int32 cost), then an int32 experience deficit (block version 3). The block is
//! found by trying every length word and keeping the one place where it decodes exactly; the
//! values are patched in place, so every other byte of the file stays as it was.
//!
//! Layout facts from 7daystodie-SaveDoctor by gamerpaddy (Unlicense) and 7D2DProfileEditor by
//! RussDev7 (GPL-3.0); the code here is written fresh.

use crate::tree::{int_in, Backend, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// The five attributes, whose level the screen edits (1 to 10 in the game).
const ATTRIBUTES: [&str; 5] = ["attperception", "attstrength", "attfortitude", "attagility", "attintellect"];
/// Highest player level the game allows.
const MAX_LEVEL: i128 = 300;

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn i32_at(d: &[u8], o: usize) -> Option<i32> {
    d.get(o..o + 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read7(d: &[u8], mut p: usize) -> Option<(usize, usize)> {
    let mut v = 0usize;
    for shift in (0..35).step_by(7) {
        let b = *d.get(p)?;
        p += 1;
        v |= ((b & 0x7F) as usize) << shift;
        if b < 0x80 {
            return Some((v, p));
        }
    }
    None
}

struct Skill {
    name: String,
    level_at: usize,
    level: u8,
}

struct Progression {
    version: u8,
    /// Offset of the version byte.
    start: usize,
    level: u16,
    exp_next: i32,
    points: u16,
    skills: Vec<Skill>,
    deficit: Option<i32>,
}

/// Decodes the block at `start` with `len` bytes; it must use them all.
fn progression_at(d: &[u8], start: usize, len: usize) -> Option<Progression> {
    let end = start.checked_add(len)?;
    if len < 15 || end > d.len() {
        return None;
    }
    let version = d[start];
    if !(1..=3).contains(&version) {
        return None;
    }
    let level = u16_at(d, start + 1)?;
    let exp_next = i32_at(d, start + 3)?;
    let points = u16_at(d, start + 7)?;
    let count = i32_at(d, start + 9)?;
    if !(1..=5000).contains(&count) {
        return None;
    }
    let mut p = start + 13;
    let mut skills = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if *d.get(p)? != 1 {
            return None;
        }
        let (n, q) = read7(d, p + 1)?;
        if n == 0 || n > 128 || q + n + 5 > end {
            return None;
        }
        let name = &d[q..q + n];
        if !name.iter().all(|c| c.is_ascii_graphic()) {
            return None;
        }
        skills.push(Skill { name: String::from_utf8_lossy(name).into_owned(), level_at: q + n, level: d[q + n] });
        p = q + n + 5;
    }
    let deficit = if version > 2 {
        let v = i32_at(d, p)?;
        p += 4;
        Some(v)
    } else {
        None
    };
    (p == end).then_some(Progression { version, start, level, exp_next, points, skills, deficit })
}

/// Every place where a length word is followed by a progression block that fills it exactly.
fn find(d: &[u8]) -> Vec<Progression> {
    let mut out = vec![];
    let mut i = 5;
    while i + 4 <= d.len() {
        if let Some(n) = i32_at(d, i) {
            // The block starts with version 1..3 and a level, so cheap checks come first.
            if n >= 15 && (n as usize) <= d.len() - i - 4 && (1..=3).contains(&d[i + 4]) {
                if let Some(p) = progression_at(d, i + 4, n as usize) {
                    i = p.start + n as usize;
                    out.push(p);
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// `ttp\0`, a plausible format version, and exactly one progression block.
pub fn looks(d: &[u8]) -> bool {
    d.len() > 64 && d.starts_with(b"ttp\0") && (30..=120).contains(&d[4]) && find(d).len() == 1
}

#[derive(Clone, Copy, Debug)]
enum Field {
    Level,
    Points,
    Attribute,
}

#[derive(Clone, Debug)]
struct SdtdBackend {
    raw: Vec<u8>,
    leaves: Vec<(usize, Field)>,
}

fn range(f: Field) -> (i128, i128) {
    match f {
        Field::Level => (1, MAX_LEVEL),
        Field::Points => (0, u16::MAX as i128),
        Field::Attribute => (1, 10),
    }
}

impl Backend for SdtdBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut d = self.raw.clone();
        for (id, v) in changes {
            let (off, f) = *self.leaves.get(*id).ok_or("couldn't locate an edited value")?;
            let (lo, hi) = range(f);
            let n = int_in(v, lo, hi, "this number")?;
            match f {
                Field::Level | Field::Points => d[off..off + 2].copy_from_slice(&(n as u16).to_le_bytes()),
                Field::Attribute => d[off] = n as u8,
            }
        }
        Ok(d)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let (_, f) = *self.leaves.get(leaf).ok_or("missing value")?;
        let (lo, hi) = range(f);
        int_in(v, lo, hi, "this number").map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !d.starts_with(b"ttp\0") {
        return Err("not a 7 Days to Die player file".into());
    }
    let mut found = find(d);
    if found.len() != 1 {
        return Err("the player file's progression block wasn't found".into());
    }
    let p = found.remove(0);
    let mut editable = HashMap::new();
    let mut leaves = vec![];
    let mut edit = |ptr: &str, off: usize, f: Field| {
        editable.insert(ptr.to_string(), leaves.len());
        leaves.push((off, f));
    };
    let mut prog = Map::new();
    prog.insert("Level".into(), json!(p.level));
    edit("/Progression/Level", p.start + 1, Field::Level);
    prog.insert("Experience to next level".into(), json!(p.exp_next));
    prog.insert("Skill points".into(), json!(p.points));
    edit("/Progression/Skill points", p.start + 7, Field::Points);
    if let Some(x) = p.deficit {
        prog.insert("Experience deficit".into(), json!(x));
    }
    prog.insert("Block version".into(), json!(p.version));
    let mut skills = vec![];
    for (i, s) in p.skills.iter().enumerate() {
        // Attributes are edited only while their level is inside the game's 1..10.
        if ATTRIBUTES.contains(&s.name.as_str()) && (1..=10).contains(&s.level) {
            edit(&format!("/Skills/{i}/Level"), s.level_at, Field::Attribute);
        }
        skills.push(json!({"Name": s.name, "Level": s.level}));
    }
    let mut root = Map::new();
    root.insert("File version".into(), json!(d[4]));
    root.insert("Progression".into(), Value::Object(prog));
    root.insert("Skills".into(), Value::Array(skills));
    let backend = SdtdBackend { raw: d.to_vec(), leaves };
    Ok(TreeDoc::new(Value::Object(root), editable, "7 Days to Die player", Box::new(backend)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn str7(out: &mut Vec<u8>, s: &str) {
        out.push(s.len() as u8);
        out.extend_from_slice(s.as_bytes());
    }

    /// A made-up player file: header, filler that looks like other records, the progression
    /// block, then more filler.
    fn sample() -> Vec<u8> {
        let mut block = vec![3u8];
        block.extend_from_slice(&12u16.to_le_bytes());
        block.extend_from_slice(&4567i32.to_le_bytes());
        block.extend_from_slice(&3u16.to_le_bytes());
        let skills = [("attperception", 4u8), ("attstrength", 1), ("perkdeadeye", 2), ("craftingrifles", 15)];
        block.extend_from_slice(&(skills.len() as i32).to_le_bytes());
        for (n, l) in skills {
            block.push(1);
            str7(&mut block, n);
            block.push(l);
            block.extend_from_slice(&0i32.to_le_bytes());
        }
        block.extend_from_slice(&0i32.to_le_bytes());
        let mut d = b"ttp\0\x39".to_vec();
        d.extend((0..200u32).map(|i| (i * 7 % 251) as u8));
        d.extend_from_slice(&(block.len() as i32).to_le_bytes());
        d.extend_from_slice(&block);
        d.extend_from_slice(&[0, 0, 0, 0, 1, 2, 3, 4, 0x80, 0x3f]);
        d
    }

    #[test]
    fn reads_edits_and_keeps_the_rest() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        let v = &doc.view;
        assert_eq!(v.pointer("/Progression/Level").unwrap(), 12);
        assert_eq!(v.pointer("/Progression/Skill points").unwrap(), 3);
        assert_eq!(v.pointer("/Skills/0/Name").unwrap(), "attperception");
        assert_eq!(v.pointer("/Skills/3/Level").unwrap(), 15);
        assert!(doc.editable.contains_key("/Skills/1/Level") && !doc.editable.contains_key("/Skills/2/Level"));
        assert!(doc.set("/Progression/Level", json!(301)).is_err());
        assert!(doc.set("/Skills/0/Level", json!(11)).is_err());
        doc.set("/Progression/Level", json!(150)).unwrap();
        doc.set("/Progression/Skill points", json!(40)).unwrap();
        doc.set("/Skills/0/Level", json!(10)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        assert_eq!(out.iter().zip(&d).filter(|(a, b)| a != b).count(), 3);
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Progression/Level").unwrap(), 150);
        assert_eq!(back.view.pointer("/Progression/Skill points").unwrap(), 40);
        assert_eq!(back.view.pointer("/Skills/0/Level").unwrap(), 10);
    }

    #[test]
    fn other_files_are_not_taken() {
        assert!(!looks(b"ttp\0\x39 and nothing that decodes as a progression block at all..........."));
        let mut d = sample();
        d[0] = b'x';
        assert!(!looks(&d));
        // A cut-off block is not found.
        let d = sample();
        assert!(!looks(&d[..d.len() - 20]));
    }

    /// Checks real files: `SDTD_TTP=<a.ttp>|<b.ttp> cargo test --lib sdtd::tests::real -- --ignored`.
    #[test]
    #[ignore]
    fn real() {
        let Ok(list) = std::env::var("SDTD_TTP") else { return };
        for f in list.split('|') {
            let d = std::fs::read(f).unwrap();
            let mut doc = parse(&d).unwrap();
            assert_eq!(doc.to_bytes().unwrap(), d);
            println!("{f}: v{} {}", d[4], doc.view["Progression"]);
            doc.set("/Progression/Skill points", json!(77)).unwrap();
            let back = parse(&doc.to_bytes().unwrap()).unwrap();
            assert_eq!(back.view.pointer("/Progression/Skill points").unwrap(), 77);
        }
    }
}
