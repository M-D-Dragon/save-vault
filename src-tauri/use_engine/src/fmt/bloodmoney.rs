//! Hitman: Blood Money `Profile.pro` (one per profile folder): a plain little-endian file. It starts
//! with the 64-byte profile name, then four save-slot headers of 5,872 bytes; each header holds
//! the money the agent has in that save. There is no checksum.
//!
//! The layout (offsets of the slot headers and of the money in each) follows the public notes of
//! ReGlacier's BloodMoneySaveEditorWeb (no licence given, so only the facts are used) and was
//! checked against a public profile.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Hitman: Blood Money profile";
const NAME: usize = 64;
const SLOTS: usize = 4;
const HEADER: usize = 5872;
const MONEY: usize = 52;
const MIN_LEN: usize = 23948 + 128;

fn name(d: &[u8]) -> Option<String> {
    let n = d.get(..NAME)?;
    let end = n.iter().position(|b| *b == 0)?;
    (end > 0 && n[..end].iter().all(|b| (0x20..0x7f).contains(b)) && n[end..].iter().all(|b| *b == 0)).then(|| String::from_utf8_lossy(&n[..end]).into_owned())
}

fn money_at(d: &[u8], slot: usize) -> Option<i32> {
    let at = NAME + slot * HEADER + MONEY;
    Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

pub fn looks(d: &[u8]) -> bool {
    if d.len() < MIN_LEN || d.len() > 40_000 || name(d).is_none() {
        return false;
    }
    // The counters in every header are small (the second one can be -1 for none), and the
    // money is never negative.
    (0..SLOTS).all(|s| {
        let b = NAME + s * HEADER;
        let count = |o: usize| i32::from_le_bytes(d[b + o..b + o + 4].try_into().unwrap_or([0x7f; 4]));
        (0..=13).contains(&count(40)) && (-1..=64).contains(&count(44)) && (0..=64).contains(&count(48)) && money_at(d, s).is_some_and(|m| m >= 0)
    })
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Hitman: Blood Money profile".into());
    }
    let mut b = Builder::new(d);
    b.info(&["Profile", "Name"], name(d).unwrap_or_default());
    for s in 0..SLOTS {
        let at = NAME + s * HEADER + MONEY;
        b.ranged(&["Slots", &format!("Slot {}", s + 1), "Money"], at, Kind::I32, 0, 99_999_999).ok_or("not a Hitman: Blood Money profile")?;
    }
    Ok(b.finish(KIND, Checksum::None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made() -> Vec<u8> {
        let mut d = vec![0u8; 24208];
        d[..4].copy_from_slice(b"Test");
        for s in 0..SLOTS {
            let at = NAME + s * HEADER;
            d[at + 48..at + 52].copy_from_slice(&17u32.to_le_bytes());
            d[at + MONEY..at + MONEY + 4].copy_from_slice(&(277_000 + s as i32).to_le_bytes());
        }
        d
    }

    #[test]
    fn money_of_each_slot_is_edited_in_place() {
        let d = made();
        assert!(looks(&d));
        let mut t = parse(&d).unwrap();
        assert_eq!(t.view.pointer("/Slots/Slot 4/Money").unwrap(), 277_003);
        assert_eq!(t.to_bytes().unwrap(), d);
        t.set("/Slots/Slot 2/Money", serde_json::json!(5_000_000)).unwrap();
        assert!(t.set("/Slots/Slot 2/Money", serde_json::json!(-5)).is_err());
        let out = t.to_bytes().unwrap();
        assert_eq!(money_at(&out, 1), Some(5_000_000));
        assert_eq!(money_at(&out, 0), Some(277_000));
        assert_eq!(out.len(), d.len());
    }

    #[test]
    fn rejects_other_files() {
        assert!(!looks(&[0u8; 24208]));
        assert!(!looks(b"short"));
        let mut d = made();
        d[NAME + 5872 * 2 + MONEY + 3] = 0x80;
        assert!(!looks(&d));
        let mut d = made();
        d[NAME + 5872 + 40..NAME + 5872 + 44].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(!looks(&d), "only the second counter may be -1");
    }

    /// A public profile has -1 in the second counter of one slot.
    #[test]
    fn a_minus_one_counter_still_opens() {
        let mut d = made();
        d[NAME + 3 * HEADER + 44..NAME + 3 * HEADER + 48].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(looks(&d));
        assert_eq!(parse(&d).unwrap().to_bytes().unwrap(), d);
    }

    /// A real profile: `BM_PROFILE=path cargo test --release --lib bloodmoney_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bloodmoney_real() {
        let d = std::fs::read(std::env::var("BM_PROFILE").unwrap()).unwrap();
        let t = parse(&d).unwrap();
        println!("{}", serde_json::to_string_pretty(&t.view).unwrap());
        assert_eq!(t.to_bytes().unwrap(), d);
    }
}
