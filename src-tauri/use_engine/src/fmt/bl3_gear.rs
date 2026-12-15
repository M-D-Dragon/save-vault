//! Borderlands 3 gear: what an item serial says (its balance, manufacturer and level),
//! changing the level, and "BL3(…)" gear codes.
//!
//! After the check, a serial's bits (least significant first) are: 128 (8 bits), the data
//! version (7), the balance, inventory data and manufacturer indexes (widths depend on
//! the data version) and the level (7); parts, anointments and the rest follow. Only the
//! level is changed, in place, so everything after it is kept as it was.
//!
//! The tables in `bl3_gear.txt` and the layout are from apocalyptech's bl3-cli-saveedit (zlib).

use super::bl_serial;
use std::sync::OnceLock;

pub const MAX_LEVEL: i64 = 72;
/// The most gear codes added in one go.
pub const MAX_ADDED: usize = 200;

struct Db {
    /// (from data version, bits) for balance, inventory data and manufacturer indexes.
    bits: [Vec<(u32, usize)>; 3],
    max_version: u32,
    makers: Vec<&'static str>,
    /// Short object name, English name.
    balances: Vec<(&'static str, Option<&'static str>)>,
}

fn db() -> &'static Db {
    static DB: OnceLock<Db> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = Db { bits: Default::default(), max_version: 0, makers: vec![], balances: vec![] };
        let mut section = "";
        for line in include_str!("bl3_gear.txt").lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("@bits ") {
                let mut it = rest.split(' ');
                let i = match it.next() {
                    Some("balance") => 0,
                    Some("data") => 1,
                    _ => 2,
                };
                db.bits[i] = it.filter_map(|p| p.split_once(':')).filter_map(|(v, b)| Some((v.parse().ok()?, b.parse().ok()?))).collect();
            } else if let Some(v) = line.strip_prefix("@max ") {
                db.max_version = v.parse().unwrap_or(0);
            } else if line.starts_with('@') {
                section = line;
            } else if section == "@manufacturers" {
                db.makers.push(line);
            } else {
                let (short, name) = match line.split_once('\t') {
                    Some((s, n)) => (s, Some(n)),
                    None => (line, None),
                };
                db.balances.push((short, name));
            }
        }
        db
    })
}

fn width(table: &[(u32, usize)], version: u32) -> Option<usize> {
    table.iter().rev().find(|(v, _)| *v <= version).map(|t| t.1)
}

/// A readable item serial.
pub struct Item {
    pub balance: usize,
    pub maker: usize,
    pub level: u32,
    /// Bit position of the level in the decrypted serial.
    level_at: usize,
}

/// Read a serial (header byte 3 or 4, check right, a data version the tables know).
pub fn item(s: &[u8]) -> Option<Item> {
    if !matches!(s.first(), Some(3 | 4)) {
        return None;
    }
    let plain = bl_serial::decrypt(s)?;
    if !bl_serial::check_ok(&plain, false) {
        return None;
    }
    let db = db();
    let mut at = 56;
    let mut take = |n: usize| {
        let v = bl_serial::bits(&plain, at, n);
        at += n;
        v
    };
    if take(8)? != 128 {
        return None;
    }
    let version = take(7)? as u32;
    if version > db.max_version {
        return None;
    }
    let [b, d, m] = [0, 1, 2].map(|i| width(&db.bits[i], version));
    let balance = take(b?)? as usize;
    take(d?)?;
    let maker = take(m?)? as usize;
    let level = take(7)? as u32;
    let level_at = 56 + 8 + 7 + b? + d? + m?;
    (balance < db.balances.len()).then_some(Item { balance, maker, level, level_at })
}

/// The serial with a new level, same seed.
pub fn with_level(s: &[u8], level: i64) -> Result<Vec<u8>, String> {
    let it = item(s).ok_or("this item can't be read")?;
    if !(1..=MAX_LEVEL).contains(&level) {
        return Err(format!("must be between 1 and {MAX_LEVEL}"));
    }
    let mut plain = bl_serial::decrypt(s).ok_or("this item can't be read")?;
    bl_serial::set_bits(&mut plain, it.level_at, 7, level as u64);
    bl_serial::seal(&mut plain, false);
    Ok(bl_serial::encrypt(&plain))
}

/// The item as a "BL3(…)" code (seed 0, as bl3-cli-saveedit writes them).
pub fn gear_code(s: &[u8]) -> Option<String> {
    let mut plain = bl_serial::decrypt(s)?;
    plain[1..5].fill(0);
    bl_serial::seal(&mut plain, false);
    Some(bl_serial::code("BL3", &plain))
}

/// Every BL3 code in `text`, each checked to be a readable Borderlands 3 item.
pub fn import_codes(text: &str) -> Result<Vec<Vec<u8>>, String> {
    let codes = bl_serial::parse_codes("BL3", text)?;
    if codes.len() > MAX_ADDED {
        return Err(format!("at most {MAX_ADDED} codes at once"));
    }
    for c in &codes {
        if item(c).is_none() {
            return Err("a gear code isn't a Borderlands 3 item this editor can read (check that it's complete)".into());
        }
    }
    Ok(codes)
}

/// The item's name: its own name when it has one, else maker and kind ("Dahl SMG").
pub fn name(it: &Item) -> String {
    let db = db();
    let (short, named) = db.balances[it.balance];
    if let Some(n) = named {
        return n.to_string();
    }
    let maker = maker(it);
    match kind(short) {
        Some(k) if !maker.is_empty() => format!("{maker} {}", crate::i18n::tr_any(k)),
        Some(k) => crate::i18n::tr_any(k).to_string(),
        None => short.trim_start_matches("Balance_").trim_start_matches("InvBalD_").trim_start_matches("InvBal_").replace('_', " "),
    }
}

pub fn maker(it: &Item) -> String {
    let m = db().makers.get(it.maker).copied().unwrap_or("");
    match m {
        "Currency" | "Mission" | "Health" | "SDU" | "NoManufacturer" | "ClassMod" | "Artifact" | "Ammo" => String::new(),
        "CoV" => "COV".into(),
        "Eridian_NoMinGamestage" => "Eridian".into(),
        m if m.contains('_') => String::new(),
        m => m.to_string(),
    }
}

/// What sort of gear a balance is, from its object name.
fn kind(short: &str) -> Option<&'static str> {
    let parts: Vec<&str> = short.split('_').collect();
    let has = |t: &str| parts.iter().any(|p| p.eq_ignore_ascii_case(t));
    let l = short.to_ascii_lowercase();
    Some(if has("AR") {
        crate::i18n::tx("Assault rifle")
    } else if has("PS") {
        crate::i18n::tx("Pistol")
    } else if has("SG") {
        crate::i18n::tx("Shotgun")
    } else if has("SM") {
        crate::i18n::tx("SMG")
    } else if has("SR") {
        crate::i18n::tx("Sniper rifle")
    } else if has("HW") {
        crate::i18n::tx("Heavy weapon")
    } else if l.contains("shield") {
        crate::i18n::tx("Shield")
    } else if l.contains("grenade") || has("GM") {
        crate::i18n::tx("Grenade mod")
    } else if l.contains("classmod") {
        crate::i18n::tx("Class mod")
    } else if l.contains("artifact") {
        crate::i18n::tx("Artifact")
    } else {
        return None;
    })
}

/// Rarity when the balance's name says it (most rolled gear); "" when it doesn't.
pub fn rarity(it: &Item) -> &'static str {
    let l = db().balances[it.balance].0.to_ascii_lowercase();
    if l.contains("_01_common") {
        crate::i18n::tx("Common")
    } else if l.contains("_02_uncommon") {
        crate::i18n::tx("Uncommon")
    } else if l.contains("_03_rare") {
        crate::i18n::tx("Rare")
    } else if l.contains("_04_veryrare") {
        crate::i18n::tx("Very rare")
    } else if l.contains("_05_legendary") || l.contains("_lgd_") {
        crate::i18n::tx("Legendary")
    } else {
        ""
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A synthetic level-`level` serial for balance `balance` (data version 50), seed `seed`.
    pub(crate) fn serial(balance: u64, level: u64, seed: i32) -> Vec<u8> {
        let mut data = vec![0u8; 12];
        let mut at = 0;
        let mut put = |n: usize, v: u64| {
            bl_serial::set_bits(&mut data, at, n, v);
            at += n;
        };
        put(8, 128);
        put(7, 50);
        put(11, balance);
        put(11, 5);
        put(6, 2);
        put(7, level);
        put(6, 0);
        let mut plain = vec![3u8];
        plain.extend(seed.to_be_bytes());
        plain.extend([0, 0]);
        plain.extend(data);
        bl_serial::seal(&mut plain, false);
        bl_serial::encrypt(&plain)
    }

    #[test]
    fn tables_load() {
        let db = db();
        assert_eq!(db.balances.len(), 2848);
        assert_eq!(db.makers[1], "Dahl");
        assert_eq!(db.max_version, 62);
        assert_eq!(width(&db.bits[0], 50), Some(11));
        assert_eq!(width(&db.bits[0], 53), Some(12));
    }

    #[test]
    fn level_and_codes() {
        let s = serial(2, 30, 0x1234_5678);
        let it = item(&s).unwrap();
        assert_eq!((it.balance, it.maker, it.level), (2, 2, 30));
        assert_eq!(name(&it), "White Dahl SMG");
        let plain = item(&serial(30, 30, 0)).unwrap();
        assert_eq!(name(&plain), format!("Torgue {}", crate::i18n::tr_any("SMG")));
        assert_eq!(rarity(&it), "Common");
        let up = with_level(&s, 72).unwrap();
        assert_eq!(up[..5], s[..5], "seed kept");
        assert_eq!(item(&up).unwrap().level, 72);
        assert!(with_level(&s, 73).is_err());
        let code = gear_code(&up).unwrap();
        let back = import_codes(&code).unwrap();
        assert_eq!(item(&back[0]).unwrap().level, 72);
        assert!(import_codes("BL3(AwAAAAA=)").is_err());
        let mut bad = s.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(item(&bad).is_none());
    }
}
