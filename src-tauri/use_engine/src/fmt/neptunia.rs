//! Hyperdimension Neptunia Re;Birth1 (`dataNNNN.sav`, 794,136 bytes, beside a `dataNNNN.savslot`
//! of 884 bytes that keeps the save's MD5). The save is plain data: the credits at 0xF92C and a
//! table of 0x508-byte character records from 0xF38 (name, experience, level, HP and SP, each
//! of the last two written twice). The offsets are facts taken from a public save-tools
//! repository; the code here is written for this editor.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use std::path::{Path, PathBuf};

pub const KIND: &str = "Hyperdimension Neptunia Re;Birth1 save";

const LEN: usize = 794_136;
const CHARS: usize = 0xF38;
const STRIDE: usize = 0x508;
const COUNT: usize = 12;
const CREDITS: usize = 0xF92C;

fn name_at(d: &[u8], i: usize) -> Option<String> {
    let raw = d.get(CHARS + i * STRIDE..CHARS + i * STRIDE + 16)?;
    let end = raw.iter().position(|c| *c == 0)?;
    if end == 0 || !raw[..end].iter().all(|c| c.is_ascii_alphabetic()) || raw[end..].iter().any(|c| *c != 0) {
        return None;
    }
    Some(String::from_utf8_lossy(&raw[..end]).into_owned())
}

pub fn looks(d: &[u8]) -> bool {
    if d.len() != LEN || d[..2] != [0, 0] || name_at(d, 0).is_none() {
        return false;
    }
    let credits = u32::from_le_bytes(d[CREDITS..CREDITS + 4].try_into().unwrap());
    let level = u16::from_le_bytes(d[CHARS + 0x26..CHARS + 0x28].try_into().unwrap());
    credits <= 99_999_999 && (1..=999).contains(&level)
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Hyperdimension Neptunia Re;Birth1 save".into());
    }
    let mut b = Builder::new(d);
    b.ranged(&["Party", "Credits"], CREDITS, Kind::U32, 0, 99_999_999);
    for i in 0..COUNT {
        let Some(name) = name_at(d, i) else { continue };
        let at = CHARS + i * STRIDE;
        let slot = format!("Slot {} - {}", i + 1, name);
        b.ranged(&["Characters", &slot, "Level"], at + 0x26, Kind::U16, 1, 999);
        b.ranged(&["Characters", &slot, "Experience"], at + 0x20, Kind::U32, 0, 2_000_000_000);
        b.ranged(&["Characters", &slot, "HP"], at + 0x38, Kind::U32, 1, 999_999);
        b.mirror(&["Characters", &slot, "HP"], at + 0x48);
        b.ranged(&["Characters", &slot, "SP"], at + 0x40, Kind::U32, 0, 99_999);
        b.mirror(&["Characters", &slot, "SP"], at + 0x50);
    }
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. The MD5 kept in the .savslot file beside the save is written again for you.")))
}

/// After `dataNNNN.sav` is written: its MD5 in the `dataNNNN.savslot` beside it (0x18-0x27).
pub fn companions(path: &Path, bytes: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sav")) || !looks(bytes) {
        return vec![];
    }
    let slot = path.with_extension("savslot");
    let Ok(mut s) = std::fs::read(&slot) else { return vec![] };
    if s.len() != 884 || !s.starts_with(b"SAVE0001") {
        return vec![];
    }
    use md5::Digest;
    let sum = md5::Md5::digest(bytes);
    if s[0x18..0x28] == sum[..] {
        return vec![];
    }
    s[0x18..0x28].copy_from_slice(&sum);
    vec![(slot, s)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made() -> Vec<u8> {
        let mut d = vec![0u8; LEN];
        d[CREDITS..CREDITS + 4].copy_from_slice(&1234u32.to_le_bytes());
        for (i, n) in ["Player", "Compa"].iter().enumerate() {
            let at = CHARS + i * STRIDE;
            d[at..at + n.len()].copy_from_slice(n.as_bytes());
            d[at + 0x20..at + 0x24].copy_from_slice(&500u32.to_le_bytes());
            d[at + 0x26..at + 0x28].copy_from_slice(&7u16.to_le_bytes());
            for o in [0x38, 0x48] {
                d[at + o..at + o + 4].copy_from_slice(&900u32.to_le_bytes());
            }
            for o in [0x40, 0x50] {
                d[at + o..at + o + 4].copy_from_slice(&80u32.to_le_bytes());
            }
        }
        d
    }

    #[test]
    fn opens_and_edits_both_copies() {
        let d = made();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Characters/Slot 1 - Player/HP").unwrap(), 900);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Characters/Slot 1 - Player/HP", serde_json::Value::from(1500)).unwrap();
        doc.set("/Party/Credits", serde_json::Value::from(99_999_999)).unwrap();
        assert!(doc.set("/Characters/Slot 1 - Player/Level", serde_json::Value::from(1000)).is_err());
        let out = doc.to_bytes().unwrap();
        for o in [0x38, 0x48] {
            assert_eq!(u32::from_le_bytes(out[CHARS + o..CHARS + o + 4].try_into().unwrap()), 1500);
        }
        assert_eq!(u32::from_le_bytes(out[CREDITS..CREDITS + 4].try_into().unwrap()), 99_999_999);
        assert_eq!(out.len(), d.len());
    }

    #[test]
    fn the_slot_file_follows_the_save() {
        use md5::Digest;
        let dir = std::env::temp_dir().join(format!("nep-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut slot = vec![0u8; 884];
        slot[..8].copy_from_slice(b"SAVE0001");
        std::fs::write(dir.join("data0001.savslot"), &slot).unwrap();
        let d = made();
        let out = companions(&dir.join("data0001.sav"), &d);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1[0x18..0x28], md5::Md5::digest(&d)[..]);
        assert!(companions(&dir.join("data0002.sav"), &d).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_files_are_not_taken() {
        assert!(!looks(&vec![0u8; LEN]));
        assert!(!looks(&made()[..1000]));
    }
}
