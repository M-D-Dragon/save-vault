//! Ni no Kuni: Wrath of the White Witch Remastered (`savedata00`..., 461,046 bytes, magic
//! `PLANET`). The save is plain data. After a text header (title, location, goal, play time)
//! comes a table of 866-byte character records from 0x17E2F (name, level, HP, MP and six
//! stats as little-endian 16-bit numbers). The record fields are those of the open-source
//! Switch save editor by turtle-insect (GPL-3.0); the PC stride and start were found on a
//! public PC save.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Ni no Kuni save";

const LEN: usize = 461_046;
const FIRST: usize = 97_839;
const STRIDE: usize = 866;
const COUNT: usize = 10;

fn name_at(d: &[u8], i: usize) -> Option<String> {
    let at = FIRST + i * STRIDE;
    let raw = d.get(at..at + 18)?;
    let end = raw.iter().position(|c| *c == 0)?;
    if end == 0 || !raw[..end].iter().all(|c| c.is_ascii_alphabetic() || *c == b' ' || *c == b'\'' || *c == b'-') || raw[end..].iter().any(|c| *c != 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&raw[..end]).into_owned())
}

pub fn looks(d: &[u8]) -> bool {
    d.len() == LEN && d.starts_with(b"PLANET\0\0") && name_at(d, 0).is_some()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Ni no Kuni save".into());
    }
    let mut b = Builder::new(d);
    if let Some(head) = d.get(0x20..0x20 + 0x666) {
        let text: Vec<&[u8]> = head.split(|c| *c == 0).collect();
        // Title, summary, then the multi-line description with the play time.
        if let Some(t) = text.get(2).and_then(|t| std::str::from_utf8(t).ok()) {
            if let Some(line) = t.lines().find(|l| l.starts_with("Play Time:")) {
                b.info(&["Save", "Play time"], line.trim_start_matches("Play Time:").trim());
            }
            if let Some(line) = t.lines().find(|l| l.starts_with("Location:")) {
                b.info(&["Save", "Location"], line.trim_start_matches("Location:").trim());
            }
        }
    }
    for i in 0..COUNT {
        let Some(name) = name_at(d, i) else { continue };
        let at = FIRST + i * STRIDE;
        let slot = format!("Slot {} - {}", i + 1, name);
        let p = |f: &str| -> Vec<String> { vec!["Characters".to_string(), slot.clone(), f.to_string()] };
        let put = |b: &mut Builder, f: &str, off: usize, kind: Kind, lo: i64, hi: i64| {
            let path = p(f);
            let path: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
            b.ranged(&path, at + off, kind, lo, hi);
        };
        put(&mut b, "Level", 36, Kind::U8, 1, 99);
        put(&mut b, "HP", 38, Kind::U16, 0, 9999);
        put(&mut b, "Max HP", 40, Kind::U16, 1, 9999);
        put(&mut b, "MP", 42, Kind::U16, 0, 9999);
        put(&mut b, "Max MP", 44, Kind::U16, 1, 9999);
        put(&mut b, "Physical attack", 46, Kind::U16, 1, 9999);
        put(&mut b, "Physical defense", 48, Kind::U16, 1, 9999);
        put(&mut b, "Trick", 50, Kind::U16, 1, 9999);
        put(&mut b, "Toughness", 52, Kind::U16, 1, 9999);
        put(&mut b, "Speed", 54, Kind::U16, 1, 9999);
        put(&mut b, "Skill", 56, Kind::U16, 1, 9999);
    }
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. Turn Steam Cloud sync off for the game, or the cloud copy may replace an edited save.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made() -> Vec<u8> {
        let mut d = vec![0u8; LEN];
        d[..8].copy_from_slice(b"PLANET\0\0");
        d[0x20..0x20 + 30].copy_from_slice(b"Title\0Short\0Play Time: 1:02\n\0\0");
        for (i, n) in ["Player", "Pet"].iter().enumerate() {
            let at = FIRST + i * STRIDE;
            d[at..at + n.len()].copy_from_slice(n.as_bytes());
            d[at + 36] = 5;
            for (k, v) in [100u16, 100, 20, 20, 7, 8, 9, 10, 11, 12].iter().enumerate() {
                d[at + 38 + k * 2..at + 40 + k * 2].copy_from_slice(&v.to_le_bytes());
            }
        }
        d
    }

    #[test]
    fn opens_and_edits_in_place() {
        let d = made();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Characters/Slot 1 - Player/Max HP").unwrap(), 100);
        assert_eq!(doc.view.pointer("/Characters/Slot 2 - Pet/Speed").unwrap(), 11);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Characters/Slot 1 - Player/Level", serde_json::Value::from(99)).unwrap();
        assert!(doc.set("/Characters/Slot 1 - Player/Level", serde_json::Value::from(100)).is_err());
        doc.set("/Characters/Slot 2 - Pet/Max HP", serde_json::Value::from(9999)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        assert_eq!(out[FIRST + 36], 99);
        let at = FIRST + STRIDE + 40;
        assert_eq!(u16::from_le_bytes([out[at], out[at + 1]]), 9999);
        assert_eq!(out.iter().zip(&d).filter(|(a, b)| a != b).count(), 3);
    }

    #[test]
    fn other_files_are_not_taken() {
        assert!(!looks(&vec![0u8; LEN]));
        assert!(!looks(&made()[..1000]));
    }
}
