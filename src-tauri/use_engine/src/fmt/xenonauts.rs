//! Xenonauts (2014) saves (`*.sav`): the game's own binary stream, starting `onex` and a
//! version word (0x100), then the save name, the game date and the real date as strings
//! (a little-endian length, then the bytes) and the organisation's funds as a 32-bit number.
//!
//! Only two things are read from the rest, both found by their own markers:
//! - the organisation record, the string `Xenonauts` followed by the same funds number as the
//!   header (the header copy is what the load screen shows, the record is what the game uses);
//! - every soldier on the roster: nationality, name and portrait strings, a number, the
//!   string `SoldierFlags`, a byte, the flag's name, then twelve 32-bit numbers: the six
//!   current stats (health, strength, accuracy, reflexes, bravery, time units, in the order
//!   pkunk/xed (MIT) reads them for the Community Edition) and the six stats the soldier was
//!   hired with.
//!
//! Numbers are patched in place, so every other byte of the file stays as it was.

use crate::tree::{int_in, Backend, Patches, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const KIND: &str = "Xenonauts save";

const MAGIC: &[u8] = b"onex\x00\x01\x00\x00";
const FLAGS_TAG: &[u8] = b"\x0c\x00\x00\x00SoldierFlags";
const ORG_TAG: &[u8] = b"\x09\x00\x00\x00Xenonauts";

/// Stat names in the order the save keeps them.
const STATS: [&str; 6] = ["Health", "Strength", "Accuracy", "Reflexes", "Bravery", "Time units"];
const STAT_MAX: i128 = 100;
const FUNDS_MAX: i128 = 2_000_000_000;

fn u32_at(d: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
}

fn i32_at(d: &[u8], p: usize) -> Option<i32> {
    Some(i32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
}

/// A length-prefixed string at `p` (at most `max` bytes, no control characters): its text
/// and where it ends.
fn string_at(d: &[u8], p: usize, max: usize) -> Option<(String, usize)> {
    let n = u32_at(d, p)? as usize;
    if n > max {
        return None;
    }
    let b = d.get(p + 4..p + 4 + n)?;
    if b.iter().any(|&c| c < 0x20 || c == 0x7f) {
        return None;
    }
    Some((String::from_utf8_lossy(b).into_owned(), p + 4 + n))
}

/// The string that ends exactly at `end` (its length word just before its text).
fn string_before(d: &[u8], end: usize) -> Option<(String, usize)> {
    (1..=48).find_map(|n| {
        let s = end.checked_sub(n)?;
        let start = s.checked_sub(4)?;
        (u32_at(d, start)? as usize == n && d[s..end].iter().all(|&c| c >= 0x20 && c != 0x7f)).then(|| (String::from_utf8_lossy(&d[s..end]).into_owned(), start))
    })
}

/// Header: save name, game date, real date, then the funds word.
fn header(d: &[u8]) -> Option<([String; 3], usize)> {
    if !d.starts_with(MAGIC) {
        return None;
    }
    let (name, p) = string_at(d, 8, 260)?;
    let (date, p) = string_at(d, p, 64)?;
    let (saved, p) = string_at(d, p, 64)?;
    // Both dates read like "06:17 18 Sep 1979".
    let ok = |s: &str| s.len() >= 10 && s.as_bytes().get(2) == Some(&b':') && s.bytes().filter(u8::is_ascii_digit).count() >= 8;
    (ok(&date) && ok(&saved)).then_some(([name, date, saved], p))
}

pub fn looks(d: &[u8]) -> bool {
    header(d).is_some()
}

#[derive(Clone, Debug)]
struct Leaf {
    /// Every place the value is kept.
    at: Vec<usize>,
    max: i128,
    what: &'static str,
}

#[derive(Clone, Debug)]
struct XenoBackend {
    raw: Vec<u8>,
    leaves: Vec<Leaf>,
}

impl Backend for XenoBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        for (id, v) in changes {
            let leaf = self.leaves.get(*id).ok_or("couldn't locate an edited value")?;
            let n = int_in(v, 0, leaf.max, leaf.what)? as i32;
            for &at in &leaf.at {
                p.add(at, at + 4, n.to_le_bytes().to_vec());
            }
        }
        p.apply(&self.raw)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let leaf = self.leaves.get(leaf).ok_or("missing value")?;
        int_in(v, 0, leaf.max, leaf.what).map(|_| ())
    }

    fn linked(&self, leaf: usize) -> usize {
        self.leaves.get(leaf).map_or(0, |l| l.at.len().saturating_sub(1))
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

struct Soldier {
    name: String,
    nationality: String,
    flag: String,
    /// Offset of the first of the twelve stat words.
    stats_at: usize,
    stats: [i32; 12],
}

fn soldiers(d: &[u8]) -> Vec<Soldier> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = d[from..].windows(FLAGS_TAG.len()).position(|w| w == FLAGS_TAG) {
        let tag = from + i;
        from = tag + FLAGS_TAG.len();
        let Some(s) = (|| {
            let p = tag + FLAGS_TAG.len();
            if *d.get(p)? > 1 {
                return None;
            }
            let (flag, p) = string_at(d, p + 1, 48)?;
            if flag.is_empty() || !flag.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                return None;
            }
            let mut stats = [0i32; 12];
            for (k, s) in stats.iter_mut().enumerate() {
                *s = i32_at(d, p + 4 * k)?;
                if !(0..=STAT_MAX as i32).contains(s) {
                    return None;
                }
            }
            // Backwards from the tag: a number, the portrait, the name, the nationality.
            let (portrait, at) = string_before(d, tag.checked_sub(4)?)?;
            let (name, at) = string_before(d, at)?;
            let (nationality, _) = string_before(d, at)?;
            (!portrait.is_empty() && !name.is_empty()).then_some(Soldier { name, nationality, flag, stats_at: p, stats })
        })() else {
            continue;
        };
        out.push(s);
    }
    out
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let ([name, date, saved], funds_at) = header(d).ok_or("not a Xenonauts save")?;
    let funds = i32_at(d, funds_at).ok_or("the save ends early")?;
    let mut view = Map::new();
    let mut editable = HashMap::new();
    let mut leaves = vec![];
    view.insert("Save name".into(), json!(name));
    view.insert("Game date".into(), json!(date));
    view.insert("Saved on".into(), json!(saved));
    view.insert("Funds".into(), json!(funds));
    // The organisation's own record must hold the same funds, or the number isn't edited.
    let org = d.windows(ORG_TAG.len() + 4).position(|w| w.starts_with(ORG_TAG) && i32_at(w, ORG_TAG.len()) == Some(funds));
    if let Some(o) = org {
        editable.insert("/Funds".to_string(), leaves.len());
        leaves.push(Leaf { at: vec![funds_at, o + ORG_TAG.len()], max: FUNDS_MAX, what: "funds" });
    }
    let mut list = vec![];
    for (i, s) in soldiers(d).into_iter().enumerate() {
        let mut row = Map::new();
        row.insert("Name".into(), json!(s.name));
        row.insert("Nationality".into(), json!(s.nationality));
        row.insert("Flag".into(), json!(s.flag));
        for (k, stat) in STATS.iter().enumerate() {
            row.insert((*stat).into(), json!(s.stats[k]));
            editable.insert(format!("/Soldiers/{i}/{}", crate::tree::esc(stat)), leaves.len());
            leaves.push(Leaf { at: vec![s.stats_at + 4 * k], max: STAT_MAX, what: "a stat" });
        }
        let hired: Map<String, Value> = STATS.iter().enumerate().map(|(k, stat)| ((*stat).to_string(), json!(s.stats[6 + k]))).collect();
        row.insert("Stats when hired".into(), Value::Object(hired));
        list.push(Value::Object(row));
    }
    view.insert("Soldiers".into(), Value::Array(list));
    let backend = XenoBackend { raw: d.to_vec(), leaves };
    Ok(TreeDoc::new(Value::Object(view), editable, KIND, Box::new(backend)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn s(out: &mut Vec<u8>, t: &str) {
        out.extend_from_slice(&(t.len() as u32).to_le_bytes());
        out.extend_from_slice(t.as_bytes());
    }

    fn n(out: &mut Vec<u8>, v: i32) {
        out.extend_from_slice(&v.to_le_bytes());
    }

    /// A made-up save with the header, a few unrelated records, the organisation and two soldiers.
    pub fn sample() -> Vec<u8> {
        let mut d = MAGIC.to_vec();
        s(&mut d, "Autosave");
        s(&mut d, "06:17 18 Sep 1979");
        s(&mut d, "12:52 16 Feb 2025");
        n(&mut d, 1_100_000);
        n(&mut d, 1);
        s(&mut d, "2025-02-16_12.15.06");
        s(&mut d, "airplane.human.f17");
        n(&mut d, 2);
        for (nat, name, flag, st) in [("West German", "Player One", "westgermany", [43, 41, 45, 50, 45, 51]), ("French", "Player Two", "france", [42, 35, 59, 48, 47, 50])] {
            s(&mut d, nat);
            s(&mut d, name);
            s(&mut d, "nor");
            n(&mut d, 8);
            s(&mut d, "SoldierFlags");
            d.push(0);
            s(&mut d, flag);
            for v in st.iter().chain(st.iter()) {
                n(&mut d, *v);
            }
            n(&mut d, 1);
            s(&mut d, "regiment.french2");
        }
        s(&mut d, "Xenonauts");
        n(&mut d, 1_100_000);
        d.extend_from_slice(&[0x93, 0x3f, 0xe8, 0x3e]);
        s(&mut d, "Corporation.DeadSoldiersImplemented");
        d
    }

    #[test]
    fn reads_and_edits_in_place() {
        let raw = sample();
        assert!(looks(&raw));
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        assert_eq!(doc.view.pointer("/Funds"), Some(&json!(1_100_000)));
        assert_eq!(doc.view.pointer("/Soldiers/1/Name"), Some(&json!("Player Two")));
        assert_eq!(doc.view.pointer("/Soldiers/0/Health"), Some(&json!(43)));
        assert_eq!(doc.view.pointer("/Soldiers/0/Time units"), Some(&json!(51)));
        assert_eq!(doc.view.pointer("/Soldiers/1/Stats when hired/Accuracy"), Some(&json!(59)));
        assert_eq!(doc.linked_count("/Funds"), 1);
        doc.set("/Funds", json!(5_000_000)).unwrap();
        doc.set("/Soldiers/1/Accuracy", json!(80)).unwrap();
        assert!(doc.set("/Soldiers/1/Accuracy", json!(101)).is_err());
        assert!(doc.set("/Funds", json!(-1)).is_err());
        assert!(doc.set("/Soldiers/1/Name", json!("x")).is_err() || !doc.editable.contains_key("/Soldiers/1/Name"));
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), raw.len());
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Funds"), Some(&json!(5_000_000)));
        assert_eq!(again.view.pointer("/Soldiers/1/Accuracy"), Some(&json!(80)));
        assert_eq!(again.view.pointer("/Soldiers/1/Stats when hired/Accuracy"), Some(&json!(59)));
        assert_eq!(again.view.pointer("/Soldiers/0/Accuracy"), Some(&json!(45)));
        let diff = raw.iter().zip(&out).filter(|(a, b)| a != b).count();
        assert!(diff <= 3 + 3 + 1, "only the funds (twice) and one stat change");
    }

    #[test]
    fn funds_stay_read_only_without_the_organisation_record() {
        let mut raw = sample();
        let at = raw.windows(ORG_TAG.len()).position(|w| w == ORG_TAG).unwrap();
        raw[at + ORG_TAG.len()] ^= 1;
        let doc = parse(&raw).unwrap();
        assert!(!doc.editable.contains_key("/Funds"));
        assert!(doc.editable.contains_key("/Soldiers/0/Bravery"));
    }

    #[test]
    fn other_files_are_not_taken() {
        assert!(!looks(b"onex\x00\x01\x00\x00garbage"));
        assert!(!looks(b"something else entirely, not a save"));
        let mut raw = sample();
        raw[4] = 2;
        assert!(!looks(&raw));
    }

    #[test]
    fn opens_on_its_screen_and_writes_back() {
        use crate::formats::{decode_with, encode, Content, Options};
        let raw = sample();
        let opts = Options::for_path(std::path::Path::new("Autosave1.sav"));
        let mut d = decode_with(&raw, &opts);
        assert_eq!(encode(&d.layers, &d.content).unwrap(), raw);
        let Content::Tree(t) = &mut d.content else { panic!("not a tree") };
        let screen = crate::game_ui::simple::detect(&t.kind_name, &t.view).map(crate::game_ui::simple::game_name);
        assert_eq!(screen, Some("Xenonauts"));
        t.set("/Soldiers/0/Bravery", json!(70)).unwrap();
        let out = encode(&d.layers, &d.content).unwrap();
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Soldiers/0/Bravery"), Some(&json!(70)));
    }

    /// Research: a real save (`XENONAUTS_SAMPLE`) reads back with the edits and nothing else changed.
    #[test]
    #[ignore]
    fn real_save_edit_round_trip() {
        let Ok(f) = std::env::var("XENONAUTS_SAMPLE") else { return };
        let raw = std::fs::read(f).unwrap();
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        let before = doc.view.clone();
        let edits = [("/Funds", json!(3000000)), ("/Soldiers/0/Accuracy", json!(90))];
        for (p, v) in &edits {
            doc.set(p, v.clone()).unwrap();
        }
        let out = doc.to_bytes().unwrap();
        let again = parse(&out).unwrap();
        for (p, v) in &edits {
            assert_eq!(again.view.pointer(p).and_then(Value::as_f64), v.as_f64(), "{p}");
        }
        let changed = raw.iter().zip(&out).filter(|(a, b)| a != b).count();
        println!("{} -> {}; {changed} bytes changed", before.pointer("/Funds").unwrap(), again.view.pointer("/Funds").unwrap());
        assert!(changed <= 16 && out.len() == raw.len());
    }
}
