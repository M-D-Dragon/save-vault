//! Persona 4 Golden (PC) `dataNNNN.bin`. Field positions from the MIT-licensed P4G Save
//! Tool (Fennec-kun): yen at 88, the protagonist's level at 3290, total experience at
//! 3348 and the five social stats from 3336. The game also keeps an MD5 of each save in
//! the matching `.binslot` (bytes 0x18–0x27), which is updated when the save is written
//! (see `formats::companion_files`). The same tool gives the item counts (one byte per item id
//! from 136) and the twelve Persona slots of 48 bytes from 2700 (Persona id, level, total
//! experience, eight 16-bit skill ids, five stats); names come from `p4g_tables`.

use super::fields::{Builder, Checksum, Kind};
use super::p4g_tables::{ITEMS, PERSONAS, SKILLS};
use crate::tree::TreeDoc;
use std::collections::HashSet;

const INVENTORY: usize = 136;
const SLOTS: usize = 2700;
const PERSONA_SIZE: usize = 48;

pub fn looks(d: &[u8]) -> bool {
    if d.len() <= 10_000 {
        return false;
    }
    // The protagonist's surname from 16: the game's own text, each letter two bytes (0x80, then
    // the letter), ending with two zero bytes within 24 bytes.
    let mut n = 0;
    while n < 12 && d.get(16 + 2 * n) == Some(&0x80) && d.get(17 + 2 * n).is_some_and(|c| *c >= 0x80) {
        n += 1;
    }
    let ends = d.get(16 + 2 * n..18 + 2 * n) == Some(&[0, 0]);
    // The protagonist's level, and the first Persona slot in use with a known Persona.
    let level = d[3290];
    let persona = u16::from_le_bytes([d[SLOTS + 2], d[SLOTS + 3]]);
    n > 0 && ends && (1..=99).contains(&level) && d[SLOTS] == 1 && (1..=PERSONAS.len() as u16).contains(&persona)
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Persona 4 Golden save".into());
    }
    let mut b = Builder::new(d);
    b.ranged(&["Protagonist", "Yen"], 88, Kind::U32, 0, 9_999_999);
    b.ranged(&["Protagonist", "Level"], 3290, Kind::U8, 1, 99);
    b.ranged(&["Protagonist", "Total experience"], 3348, Kind::U32, 0, 99_999_999);
    for (i, s) in ["Knowledge", "Courage", "Diligence", "Understanding", "Expression"].iter().enumerate() {
        b.ranged(&["Social stats", s], 3336 + 2 * i, Kind::U16, 0, 999);
    }
    let mut skills: Vec<(String, u64)> = vec![(crate::i18n::tx("None").to_string(), 0)];
    skills.extend(SKILLS.iter().map(|(id, n)| (n.to_string(), *id as u64)));
    for i in 0..12 {
        let at = SLOTS + i * PERSONA_SIZE;
        let Some(h) = d.get(at..at + PERSONA_SIZE) else { break };
        let id = u16::from_le_bytes([h[2], h[3]]) as usize;
        if h[0] == 0 || id == 0 {
            continue;
        }
        let name = PERSONAS.get(id).copied().filter(|n| !n.is_empty()).unwrap_or("Unknown Persona");
        let slot = format!("Slot {} {}", i + 1, name);
        b.ranged(&["Personas", &slot, "Level"], at + 4, Kind::U8, 1, 99);
        b.ranged(&["Personas", &slot, "Total experience"], at + 8, Kind::U32, 0, 99_999_999);
        for (k, s) in ["Strength", "Magic", "Endurance", "Agility", "Luck"].iter().enumerate() {
            b.ranged(&["Personas", &slot, s], at + 28 + k, Kind::U8, 1, 99);
        }
        for k in 0..8 {
            let label = format!("Skill {}", k + 1);
            let off = at + 12 + 2 * k;
            if b.pick(&["Personas", &slot, &label], off, Kind::U16, &skills).is_none() {
                // A skill id this table doesn't know: shown, not editable.
                let raw = u16::from_le_bytes([d[off], d[off + 1]]);
                b.info(&["Personas", &slot, &label], format!("#{raw}"));
            }
        }
    }
    let mut seen = HashSet::new();
    for (id, cat, name) in ITEMS {
        let at = INVENTORY + *id as usize;
        if at >= SLOTS {
            continue;
        }
        let label = if seen.insert((*cat, *name)) { name.to_string() } else { format!("{name} (#{id})") };
        b.ranged(&["Items", cat, &label], at, Kind::U8, 0, 99);
    }
    Ok(b.finish("Persona 4 Golden save", Checksum::None).with_note(
        crate::i18n::tx("Yen, level, experience, social stats, the Persona slots in use (level, experience, stats, skills) and the item counts. The matching .binslot file's checksum is updated when you save. Key items are left out."),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 12_000];
        d[16..20].copy_from_slice(&[0x80, 0xb2, 0, 0]);
        d[3290] = 12;
        d[SLOTS] = 1;
        d[SLOTS + 2] = 1; // Izanagi
        d[SLOTS + 4] = 7;
        d[SLOTS + 12..SLOTS + 14].copy_from_slice(&1u16.to_le_bytes()); // Agi
        d[SLOTS + 28..SLOTS + 33].copy_from_slice(&[5, 6, 7, 8, 9]);
        d[INVENTORY + 769] = 4;
        d
    }

    #[test]
    fn reads_and_edits_personas_and_items() {
        let d = sample();
        let mut t = parse(&d).unwrap();
        let s = serde_json::to_string(t.view_and_editable().0).unwrap();
        assert!(s.contains("Slot 1 Izanagi") && s.contains("\"Agi\""));
        let item = ITEMS.iter().find(|(id, _, _)| *id == 769).unwrap();
        t.set(&format!("/Items/{}/{}", item.1, item.2), serde_json::json!(40)).unwrap();
        t.set("/Personas/Slot 1 Izanagi/Level", serde_json::json!(30)).unwrap();
        t.set("/Personas/Slot 1 Izanagi/Skill 2", serde_json::json!("Agilao")).unwrap();
        let out = t.to_bytes().unwrap();
        assert_eq!(out[INVENTORY + 769], 40);
        assert_eq!(out[SLOTS + 4], 30);
        assert_eq!(&out[SLOTS + 14..SLOTS + 16], &2u16.to_le_bytes());
        assert_eq!(out.len(), d.len());
    }

    #[test]
    fn real_save_layout_is_found_without_a_marker_at_8() {
        let mut d = sample();
        d[8..10].copy_from_slice(&[0xc6, 0xc9]);
        assert!(looks(&d));
        // Not a save: no name, no level, no Persona.
        assert!(!looks(&vec![0u8; 12_000]));
        let mut e = d.clone();
        e[3290] = 0;
        assert!(!looks(&e));
        let mut e = d.clone();
        e[SLOTS] = 0;
        assert!(!looks(&e));
    }

    #[test]
    fn unchanged_save_round_trips() {
        let d = sample();
        assert_eq!(parse(&d).unwrap().to_bytes().unwrap(), d);
    }

    #[test]
    fn binslot_checksum_follows_the_save() {
        use md5::Digest;
        let dir = std::env::temp_dir().join(format!("p4g_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = dir.join("data0001.bin");
        let mut slot = b"SAVE0001".to_vec();
        slot.resize(884, 0);
        std::fs::write(dir.join("data0001.binslot"), &slot).unwrap();
        let data = vec![7u8; 1000];
        let out = crate::formats::companion_files(&save, &data);
        assert_eq!(out.len(), 1);
        assert_eq!(&out[0].1[0x18..0x28], &md5::Md5::digest(&data)[..]);
        assert_eq!(out[0].1.len(), 884);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore]
    fn real_saves() {
        for f in std::env::var("P4G_SAVES").unwrap().split(',') {
            let d = std::fs::read(f).unwrap();
            assert!(looks(&d), "{f}");
            let mut t = parse(&d).unwrap();
            println!("{}", serde_json::to_string(t.view_and_editable().0).unwrap().chars().take(900).collect::<String>());
            assert_eq!(t.to_bytes().unwrap(), d);
        }
    }
}
