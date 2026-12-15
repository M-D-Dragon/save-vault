//! Diablo II items: what the d2s crate (ResurrectedTrader, MIT) reads from a character or a
//! shared stash, turned into names and property lines for the screen.
//!
//! The bit-packed item lists are read and written by d2s, which reproduces every public
//! sample byte for byte (versions 96 to 105). Names come from `data/d2_items.tsv`: base item,
//! unique, set, runeword, magic and rare name tables and the stat texts, indexed the way the
//! save refers to them (rows of each table, "Expansion" separator rows skipped).

use ::d2s::{BodyLocation, ExternalData, Item, ItemCode, ItemFlags, ItemMode, ItemQuality, ItemTypeInfo, QualityData, Stat, StatId, StatInfo, StorePage, TxtData};
use std::collections::HashMap;
use std::sync::OnceLock;

/// The game tables d2s needs. Version 98 (patch 2.4) uses the 2.3 tables (version 97): the
/// item and stat layout didn't change between them, and every public v98 sample reads with them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Data;

fn tables_for(v: u32) -> u32 {
    if v == 98 {
        97
    } else {
        v
    }
}

impl ExternalData for Data {
    fn stat_info(&self, stat: StatId, v: u32) -> d2s::Result<StatInfo> {
        TxtData::embedded().stat_info(stat, tables_for(v))
    }
    fn item_info(&self, code: ItemCode, v: u32) -> d2s::Result<ItemTypeInfo> {
        TxtData::embedded().item_info(code, tables_for(v))
    }
}

struct StatText {
    func: u8,
    pos: String,
    neg: String,
    extra: String,
    priority: i32,
    /// Values are kept this many bits up (life and mana in 256ths).
    shift: u8,
}

#[derive(Default)]
struct Tables {
    /// code → (name, max stack (0 = not stackable), max sockets)
    base: HashMap<String, (String, u16, u8)>,
    unique: HashMap<u16, String>,
    set: HashMap<u16, String>,
    runeword: HashMap<u16, String>,
    prefix: HashMap<u16, String>,
    suffix: HashMap<u16, String>,
    rare: HashMap<u16, String>,
    stat: HashMap<u16, StatText>,
    skill: HashMap<u16, String>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Tables::default();
        for line in include_str!("data/d2_items.tsv").lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            let id = || f.get(1).and_then(|s| s.parse::<u16>().ok());
            let name = || f.get(2).map(|s| s.to_string()).unwrap_or_default();
            match f[0] {
                "b" if f.len() >= 6 => {
                    t.base.insert(f[1].to_string(), (f[2].to_string(), f[3].parse().unwrap_or(0), f[4].parse().unwrap_or(0)));
                }
                "u" | "s" | "r" | "p" | "x" | "n" | "k" => {
                    let Some(i) = id() else { continue };
                    let map = match f[0] {
                        "u" => &mut t.unique,
                        "s" => &mut t.set,
                        "r" => &mut t.runeword,
                        "p" => &mut t.prefix,
                        "x" => &mut t.suffix,
                        "n" => &mut t.rare,
                        _ => &mut t.skill,
                    };
                    map.entry(i).or_insert_with(name);
                }
                "t" if f.len() >= 9 => {
                    let Some(i) = id() else { continue };
                    t.stat.insert(i, StatText { func: f[3].parse().unwrap_or(0), pos: f[5].to_string(), neg: f[6].to_string(), extra: f[7].to_string(), priority: f[8].parse().unwrap_or(0), shift: f.get(9).and_then(|x| x.parse().ok()).unwrap_or(0) });
                }
                _ => {}
            }
        }
        t
    })
}

/// The base item's name ("Shako" is a unique; its base is "War Hat").
pub fn base_name(code: ItemCode) -> String {
    let c = code.as_string();
    tables().base.get(&c).map(|b| b.0.clone()).unwrap_or_else(|| format!("[{c}]"))
}

/// The most a stack of this item can hold (0 when it doesn't stack).
pub fn max_stack(code: ItemCode) -> u16 {
    tables().base.get(&code.as_string()).map_or(0, |b| b.1)
}

/// The most sockets this base can have.
pub fn max_sockets(code: ItemCode) -> u8 {
    tables().base.get(&code.as_string()).map_or(0, |b| b.2)
}

pub fn skill_name(id: u16) -> String {
    tables().skill.get(&id).cloned().unwrap_or_else(|| format!("skill {id}"))
}

/// The item's name as the game shows it: "Harlequin Crest", "Enigma", "Sturdy Cap of the Fox",
/// "Grim Shroud", "Player's Ear".
pub fn display_name(it: &Item) -> String {
    let t = tables();
    let base = base_name(it.code);
    if it.code == ItemCode::EAR {
        return format!("{}'s Ear", it.ear_name);
    }
    let mut name = match &it.quality_data {
        Some(QualityData::SetUnique { file_index }) if it.quality == ItemQuality::Unique => t.unique.get(file_index).cloned().unwrap_or_else(|| base.clone()),
        Some(QualityData::SetUnique { file_index }) => t.set.get(file_index).cloned().unwrap_or_else(|| base.clone()),
        Some(QualityData::Magic { prefix, suffix }) => affixed(&base, *prefix, *suffix),
        Some(QualityData::NormalCharm { has_prefix, prefix, suffix }) => {
            if *has_prefix {
                affixed(&base, *prefix, 0)
            } else {
                affixed(&base, 0, *suffix)
            }
        }
        Some(QualityData::RareCraft(r)) => rare(r.name_prefix, r.name_suffix).unwrap_or_else(|| base.clone()),
        Some(QualityData::Tempered { name_prefix, name_suffix }) => rare(*name_prefix, *name_suffix).unwrap_or_else(|| base.clone()),
        _ => base.clone(),
    };
    if it.flags.contains(ItemFlags::RUNEWORD) {
        if let Some(rw) = it.runeword_id.and_then(runeword_name) {
            name = rw;
        }
    }
    if !it.personalized_name.is_empty() {
        name = format!("{}'s {name}", it.personalized_name);
    }
    name
}

fn affixed(base: &str, prefix: u16, suffix: u16) -> String {
    let t = tables();
    let mut s = String::new();
    if let Some(p) = t.prefix.get(&prefix).filter(|_| prefix != 0) {
        s.push_str(p);
        s.push(' ');
    }
    s.push_str(base);
    if let Some(x) = t.suffix.get(&suffix).filter(|_| suffix != 0) {
        s.push(' ');
        s.push_str(x);
    }
    s
}

fn rare(a: u8, b: u8) -> Option<String> {
    let t = tables();
    Some(format!("{} {}", t.rare.get(&u16::from(a))?, t.rare.get(&u16::from(b))?))
}

fn runeword_name(id: u16) -> Option<String> {
    // The low 12 bits are the id; Delirium is saved as 2718 (it was redone in 1.10).
    let id = match id & 0xFFF {
        2718 => 48,
        n => n,
    };
    tables().runeword.get(&id).cloned()
}

/// "Unique", "Set", "Runeword"… (English; the screen translates it).
pub fn quality_label(it: &Item) -> &'static str {
    if it.flags.contains(ItemFlags::RUNEWORD) {
        return "Runeword";
    }
    match it.quality {
        ItemQuality::Inferior => "Low quality",
        ItemQuality::Superior => "Superior",
        ItemQuality::Magic => "Magic",
        ItemQuality::Set => "Set",
        ItemQuality::Rare => "Rare",
        ItemQuality::Unique => "Unique",
        ItemQuality::Craft => "Crafted",
        ItemQuality::Tempered => "Tempered",
        _ => "Normal",
    }
}

/// Where a character's own item is: "Equipped", "Belt", "Inventory", "Stash", "Horadric Cube".
pub fn place(it: &Item) -> &'static str {
    match it.position.mode {
        ItemMode::Equipped => "Equipped",
        ItemMode::InBelt => "Belt",
        ItemMode::Stored => match it.position.store_page {
            StorePage::Inventory => "Inventory",
            StorePage::Cube => "Horadric Cube",
            StorePage::Stash => "Stash",
            _ => "Other",
        },
        _ => "Other",
    }
}

/// The equipment slot of an equipped item.
pub fn slot(it: &Item) -> Option<&'static str> {
    if it.position.mode != ItemMode::Equipped {
        return None;
    }
    Some(match it.position.body_location {
        BodyLocation::Head => "Head",
        BodyLocation::Neck => "Amulet",
        BodyLocation::Torso => "Body armor",
        BodyLocation::RightArm => "Right hand",
        BodyLocation::LeftArm => "Left hand",
        BodyLocation::RightRing => "Right ring",
        BodyLocation::LeftRing => "Left ring",
        BodyLocation::Belt => "Belt",
        BodyLocation::Feet => "Boots",
        BodyLocation::Gloves => "Gloves",
        BodyLocation::RightHand => "Right hand (switch)",
        BodyLocation::LeftHand => "Left hand (switch)",
        _ => return None,
    })
}

const CLASSES: [&str; 8] = ["Amazon", "Sorceress", "Necromancer", "Paladin", "Barbarian", "Druid", "Assassin", "Warlock"];

/// Skill tab names by class, in the order the game numbers them (class × 8 + tab).
const TABS: [[&str; 3]; 7] = [
    ["Bow and Crossbow Skills", "Passive and Magic Skills", "Javelin and Spear Skills"],
    ["Fire Skills", "Lightning Skills", "Cold Skills"],
    ["Curses", "Poison and Bone Skills", "Summoning Skills"],
    ["Combat Skills", "Offensive Auras", "Defensive Auras"],
    ["Combat Skills", "Masteries", "Warcries"],
    ["Summoning Skills", "Shape Shifting Skills", "Elemental Skills"],
    ["Traps", "Shadow Disciplines", "Martial Arts"],
];

/// Fills a game text ("%+d to Strength", "Level %d %s Aura When Equipped") in order.
fn fill(tpl: &str, args: &[String]) -> String {
    let mut out = String::new();
    let mut rest = tpl;
    let mut i = 0;
    while let Some(p) = rest.find('%') {
        out.push_str(&rest[..p]);
        let r = &rest[p + 1..];
        let (len, val) = if r.starts_with("%") {
            (1, Some("%".to_string()))
        } else if r.starts_with("+d") {
            let v = args.get(i).cloned().unwrap_or_default();
            i += 1;
            (2, Some(if v.starts_with('-') { v } else { format!("+{v}") }))
        } else if r.starts_with('d') || r.starts_with('s') || r.starts_with('i') {
            let v = args.get(i).cloned().unwrap_or_default();
            i += 1;
            (1, Some(v))
        } else {
            (0, None)
        };
        match val {
            Some(v) => out.push_str(&v),
            None => out.push('%'),
        }
        rest = &r[len..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn per_level(v: i64) -> String {
    // Per-level stats are stored in eighths.
    let x = v as f64 / 8.0;
    if x.fract() == 0.0 {
        format!("{x}")
    } else {
        format!("{x:.3}").trim_end_matches('0').to_string()
    }
}

/// One stat as the game words it, or None for stats the game doesn't describe.
pub fn describe(s: &Stat) -> Option<(i32, String)> {
    let t = tables().stat.get(&s.id.0)?;
    let v = s.value >> t.shift.min(31);
    let tpl = if v < 0 && !t.neg.is_empty() { &t.neg } else { &t.pos };
    let layer = s.layer.max(0) as u16;
    let text = match t.func {
        13 => {
            let class = CLASSES.get(layer as usize).copied().unwrap_or("Class");
            format!("{} to {class} Skill Levels", signed(v))
        }
        14 => match TABS.get(layer as usize / 8).and_then(|c| c.get(layer as usize % 8)) {
            Some(tab) => format!("{} to {tab}", signed(v)),
            None => format!("{} to {} Skills", signed(v), CLASSES.get(layer as usize / 8).copied().unwrap_or("Class")),
        },
        15 => fill(tpl, &[v.to_string(), (layer & 63).to_string(), skill_name(layer >> 6)]),
        16 => fill(tpl, &[v.to_string(), skill_name(layer)]),
        24 => fill(tpl, &[(layer & 63).to_string(), skill_name(layer >> 6), (v & 0xFF).to_string(), ((v >> 8) & 0xFF).to_string()]),
        27 | 28 => format!("{} to {}", signed(v), skill_name(layer)),
        _ if tpl.is_empty() => return None,
        _ if !t.extra.is_empty() && t.extra.contains("Character Level") => format!("{} {}", fill(tpl, &[per_level(v)]), t.extra),
        _ => {
            let mut s = fill(tpl, &[v.to_string(), v.to_string()]);
            if !t.extra.is_empty() {
                s = format!("{s} {}", t.extra);
            }
            s
        }
    };
    Some((t.priority, text))
}

fn signed(v: i64) -> String {
    if v < 0 {
        v.to_string()
    } else {
        format!("+{v}")
    }
}

/// The item's magic properties, as the game lists them (highest priority first), runeword
/// properties included. Set bonuses (which need other pieces worn) are left out.
pub fn properties(it: &Item) -> Vec<String> {
    let all: Vec<&Stat> = it.stats.iter().chain(it.runeword_stats.iter().flatten()).collect();
    let find = |id: u16| all.iter().find(|s| s.id.0 == id).map(|s| s.value);
    let mut lines: Vec<(i32, String)> = all.iter().filter(|s| !(57..=59).contains(&s.id.0)).filter_map(|s| describe(s)).collect();
    // Poison is kept as damage per frame (in 256ths) and a length in frames (25 a second).
    if let (Some(lo), Some(hi), Some(len)) = (find(57), find(58), find(59)) {
        let total = |x: i64| (x * len + 128) / 256;
        lines.push((92, format!("Adds {}-{} Poison Damage over {} Seconds", total(lo), total(hi), (len + 12) / 25)));
    }
    lines.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<String> = vec![];
    for (_, l) in lines {
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_game_texts() {
        assert_eq!(fill("%+d to Strength", &["12".into()]), "+12 to Strength");
        assert_eq!(fill("%+d%% Enhanced Defense", &["-5".into()]), "-5% Enhanced Defense");
        assert_eq!(fill("Level %d %s Aura When Equipped", &["12".into(), "Fanaticism".into()]), "Level 12 Fanaticism Aura When Equipped");
        assert_eq!(per_level(4), "0.5");
        assert_eq!(per_level(16), "2");
    }

    #[test]
    fn names_from_the_tables() {
        assert_eq!(base_name(ItemCode::new("uap")), "Shako");
        assert_eq!(runeword_name(2718).as_deref(), Some("Delirium"));
        assert_eq!(runeword_name(27).as_deref(), Some("Ancients' Pledge"));
        assert_eq!(runeword_name(59).as_deref(), Some("Enigma"));
        assert_eq!(tables().unique.get(&400).map(String::as_str), Some("Hellfire Torch"));
        assert_eq!(max_stack(ItemCode::new("key")), 12);
        assert_eq!(max_sockets(ItemCode::new("uap")), 2);
        let ctc = Stat::with_layer(StatId(195), (54 << 6) | 7, 10);
        assert_eq!(describe(&ctc).unwrap().1, format!("10% Chance to cast level 7 {} on attack", skill_name(54)));
    }
}
