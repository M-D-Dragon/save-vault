//! Diablo II (classic 1.10+) and Diablo II: Resurrected characters (`.d2s`).
//!
//! A fixed header (magic AA55AA55, version, file size, checksum), the character block,
//! quests, waypoints and NPC flags, then the attributes ("gf"): a bit stream of
//! (9-bit id, value) pairs ending at id 0x1FF, where stats that are 0 are left out.
//! Then skills ("if" + 30 bytes), then items.
//!
//! Because a stat at 0 isn't written, setting one means writing the stats again (the
//! file grows a little); this backend rebuilds that section from the edited values,
//! then fixes the size and the checksum (rotate left 1, add each byte, with the
//! checksum field zeroed). Layout facts from halbu (feor, MIT) and d2s by dschu012.
//!
//! Items (and the mercenary's, the corpse's and the Iron Golem's) are read and written by the
//! d2s crate (ResurrectedTrader, MIT): an item edit is made only when that crate writes the
//! unchanged file back byte for byte, otherwise the items are shown read-only. Quest states
//! and the difficulty unlock are plain header bytes; the "quest done" values are D2CE's
//! (Walter Couto, GPL-3.0).

use crate::fmt::d2_items::{self as names, Data};
use crate::tree::{Backend, TreeDoc};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

const MAGIC: u32 = 0xAA55_AA55;
pub const CLASSES: [&str; 8] = ["Amazon", "Sorceress", "Necromancer", "Paladin", "Barbarian", "Druid", "Assassin", "Warlock"];

/// The stats a character file holds: id, label, bit width, 13.8 fixed point, highest value.
const STATS: [(u16, &str, u32, bool, i64); 16] = [
    (0, "Strength", 10, false, 1023),
    (1, "Energy", 10, false, 1023),
    (2, "Dexterity", 10, false, 1023),
    (3, "Vitality", 10, false, 1023),
    (4, "Stat points", 10, false, 1023),
    (5, "Skill points", 8, false, 255),
    (6, "Life", 21, true, 8191),
    (7, "Max life", 21, true, 8191),
    (8, "Mana", 21, true, 8191),
    (9, "Max mana", 21, true, 8191),
    (10, "Stamina", 21, true, 8191),
    (11, "Max stamina", 21, true, 8191),
    (12, "Level", 7, false, 99),
    (13, "Experience", 32, false, u32::MAX as i64),
    (14, "Gold", 25, false, 33_554_431),
    (15, "Stash gold", 25, false, 33_554_431),
];

fn stat(id: u16) -> Option<&'static (u16, &'static str, u32, bool, i64)> {
    STATS.iter().find(|s| s.0 == id)
}

fn skill_names() -> &'static Vec<Vec<String>> {
    static T: OnceLock<Vec<Vec<String>>> = OnceLock::new();
    T.get_or_init(|| {
        include_str!("data/d2_skills.tsv").lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split('\t').map(str::to_string).collect()).collect()
    })
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

/// Offsets that moved in "Reign of the Warlock" (version 105).
struct Layout {
    status: usize,
    class: usize,
    level: usize,
    stats: usize,
    name: Option<(usize, usize)>,
}

fn layout(d: &[u8]) -> Option<Layout> {
    let v = u32_at(d, 4)?;
    Some(match v {
        96 | 97 => Layout { status: 0x24, class: 0x28, level: 0x2B, stats: 765, name: Some((0x14, 16)) },
        98 | 99 => Layout { status: 0x24, class: 0x28, level: 0x2B, stats: 765, name: Some((0x10B, 48)) },
        105 => Layout { status: 0x14, class: 0x18, level: 0x1B, stats: 833, name: Some((299, 48)) },
        _ => return None,
    })
}

pub fn looks(d: &[u8]) -> bool {
    d.len() > 790 && u32_at(d, 0) == Some(MAGIC) && u32_at(d, 8) == Some(d.len() as u32) && layout(d).is_some()
}

/// The character's name, class and level, read from the header.
pub fn summary(d: &[u8]) -> Option<(String, &'static str, u8)> {
    if !looks(d) {
        return None;
    }
    let l = layout(d)?;
    let (at, len) = l.name?;
    let raw = d.get(at..at + len)?;
    let name = String::from_utf8_lossy(&raw[..raw.iter().position(|&b| b == 0).unwrap_or(len)]).trim().to_string();
    let class = CLASSES.get(*d.get(l.class)? as usize).copied()?;
    let level = *d.get(l.level)?;
    (!name.is_empty() && (1..=99).contains(&level)).then_some((name, class, level))
}

pub fn checksum(d: &[u8]) -> u32 {
    let mut c: u32 = 0;
    for (i, &b) in d.iter().enumerate() {
        let b = if (12..16).contains(&i) { 0 } else { b };
        c = c.rotate_left(1).wrapping_add(u32::from(b));
    }
    c
}

/// Reads the stat stream at `at` (just after "gf"): the stats and where the section ends.
fn read_stats(d: &[u8], at: usize) -> Option<(BTreeMap<u16, u32>, usize)> {
    let mut bit = 0usize;
    let mut take = |n: u32| -> Option<u32> {
        let mut v = 0u32;
        for k in 0..n as usize {
            let byte = *d.get(at + (bit + k) / 8)?;
            v |= u32::from((byte >> ((bit + k) % 8)) & 1) << k;
        }
        bit += n as usize;
        Some(v)
    };
    let mut out = BTreeMap::new();
    loop {
        let id = take(9)? as u16;
        if id == 0x1FF {
            break;
        }
        let (_, _, w, ..) = stat(id)?;
        out.insert(id, take(*w)?);
        if out.len() > 64 {
            return None;
        }
    }
    Some((out, at + bit.div_ceil(8)))
}

fn write_stats(stats: &BTreeMap<u16, u32>) -> Vec<u8> {
    let mut bits: Vec<bool> = vec![];
    let mut put = |v: u32, n: u32| {
        for k in 0..n {
            bits.push((v >> k) & 1 == 1);
        }
    };
    for (&id, &v) in stats {
        if v == 0 {
            continue;
        }
        put(u32::from(id), 9);
        put(v, stat(id).map_or(32, |s| s.2));
    }
    put(0x1FF, 9);
    let mut out = vec![0u8; bits.len().div_ceil(8)];
    for (i, b) in bits.iter().enumerate() {
        if *b {
            out[i / 8] |= 1 << (i % 8);
        }
    }
    out
}

#[derive(Clone, Debug)]
enum Target {
    Stat(u16),
    Skill(usize),
    /// One bit of a header byte (waypoints).
    Bit(usize, u8),
    /// A quest slot (u16 at this offset) and the value the game leaves once it's done.
    Quest(usize, u16),
    /// The progression byte: the highest difficulty open, from `lowest` (what the save has) up.
    Difficulty { at: usize, acts: u8, lowest: u8 },
    /// A field of one item, written through the d2s crate.
    Item { at: ItemAt, field: ItemField, lo: i64, hi: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holder {
    Player,
    Mercenary,
    Corpse(usize),
    Golem,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ItemAt {
    pub holder: Holder,
    pub index: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum ItemField {
    Level,
    Quantity,
    Sockets,
}

/// The quests of each act: (slot within the difficulty's 48, name, D2CE's "done" value).
const QUESTS: [(&str, &[(usize, &str, u16)]); 5] = [
    ("Act I", &[(1, "Den of Evil", 0x1001), (2, "Sisters' Burial Grounds", 0x101d), (3, "Tools of the Trade", 0x900d), (4, "The Search for Cain", 0x101d), (5, "The Forgotten Tower", 0x1055), (6, "Sisters to the Slaughter", 0x101d)]),
    ("Act II", &[(9, "Radament's Lair", 0x101d), (10, "The Horadric Staff", 0x1c39), (11, "Tainted Sun", 0x100d), (12, "Arcane Sanctuary", 0x1181), (13, "The Summoner", 0x1005), (14, "The Seven Tombs", 0x1e25)]),
    ("Act III", &[(17, "Lam Esen's Tome", 0x1001), (18, "Khalim's Will", 0x10fd), (19, "Blade of the Old Religion", 0x11d9), (20, "The Golden Bird", 0x1001), (21, "The Blackened Temple", 0x100d), (22, "The Guardian", 0x1871)]),
    ("Act IV", &[(25, "The Fallen Angel", 0x1001), (26, "Terror's End", 0x1301), (27, "Hell's Forge", 0x1001)]),
    ("Act V", &[(35, "Siege on Harrogath", 0x9021), (36, "Rescue on Mount Arreat", 0x1001), (37, "Prison of Ice", 0x178d), (38, "Betrayal of Harrogath", 0x901d), (39, "Rite of Passage", 0x132d), (40, "Eve of Destruction", 0x169d)]),
];

/// Bits the game sets once a quest is done (reward taken, or completed before).
const QUEST_DONE: u16 = 0x9001;

/// Where the item lists of `s` hold the item `at`.
fn item_mut(s: &mut ::d2s::D2Save, at: ItemAt) -> Option<&mut ::d2s::Item> {
    match at.holder {
        Holder::Player => s.items.0.get_mut(at.index),
        Holder::Mercenary => s.merc_items.as_mut()?.items.0.get_mut(at.index),
        Holder::Corpse(c) => s.corpses.0.get_mut(c)?.items.0.get_mut(at.index),
        Holder::Golem => s.iron_golem.as_mut()?.golem_item.as_mut().filter(|_| at.index == 0),
    }
}

/// Every top-level item with where it is.
fn all_items(s: &::d2s::D2Save) -> Vec<(ItemAt, &::d2s::Item)> {
    let mut out = vec![];
    for (i, it) in s.items.0.iter().enumerate() {
        out.push((ItemAt { holder: Holder::Player, index: i }, it));
    }
    if let Some(m) = &s.merc_items {
        for (i, it) in m.items.0.iter().enumerate() {
            out.push((ItemAt { holder: Holder::Mercenary, index: i }, it));
        }
    }
    for (c, corpse) in s.corpses.0.iter().enumerate() {
        for (i, it) in corpse.items.0.iter().enumerate() {
            out.push((ItemAt { holder: Holder::Corpse(c), index: i }, it));
        }
    }
    if let Some(it) = s.iron_golem.as_ref().and_then(|g| g.golem_item.as_ref()) {
        out.push((ItemAt { holder: Holder::Golem, index: 0 }, it));
    }
    out
}

/// The view of one item, and the fields that can be changed with their ranges.
pub(crate) fn item_view(it: &::d2s::Item, place: &str, editable: bool) -> (Map<String, Value>, Vec<(&'static str, ItemField, i64, i64)>) {
    use ::d2s::ItemFlags;
    let mut o = Map::new();
    let mut edits = vec![];
    o.insert("Name".into(), names::display_name(it).into());
    o.insert("Quality".into(), names::quality_label(it).into());
    o.insert("Where".into(), place.into());
    if let Some(slot) = names::slot(it) {
        o.insert("Slot".into(), slot.into());
    }
    o.insert("Base".into(), names::base_name(it.code).into());
    o.insert("Code".into(), it.code.as_string().into());
    let compact = it.flags.contains(ItemFlags::COMPACT_SAVE);
    if !compact {
        o.insert("Item level".into(), i64::from(it.level).into());
        if editable {
            edits.push(("Item level", ItemField::Level, 1, 99));
        }
    }
    if let Some(q) = it.quantity {
        o.insert("Quantity".into(), i64::from(q).into());
        let max = i64::from(names::max_stack(it.code)).min(511);
        if editable && max > 0 && q > 0 {
            edits.push(("Quantity", ItemField::Quantity, 1, max.max(i64::from(q))));
        }
    }
    if let Some(n) = it.advanced_stash_stack_size {
        o.insert("Stack".into(), i64::from(n).into());
    }
    if it.flags.contains(ItemFlags::SOCKETED) {
        let n = it.sockets.len() as i64;
        let filled = it.socketed_items().count() as i64;
        o.insert("Sockets".into(), n.into());
        let max = i64::from(names::max_sockets(it.code)).min(6);
        if editable && !it.flags.contains(ItemFlags::RUNEWORD) && max > 0 {
            edits.push(("Sockets", ItemField::Sockets, filled.max(1), max.max(n)));
        }
        let inside: Vec<Value> = it.socketed_items().map(|s| Value::from(names::display_name(s))).collect();
        if !inside.is_empty() {
            o.insert("Socketed".into(), Value::Array(inside));
        }
    }
    if let Some(d) = it.defense {
        o.insert("Defense".into(), i64::from(d).into());
    }
    if let (Some(cur), Some(max)) = (it.durability, it.max_durability) {
        if max > 0 {
            o.insert("Durability".into(), format!("{cur} / {max}").into());
        }
    }
    o.insert("Ethereal".into(), it.flags.contains(ItemFlags::ETHEREAL).into());
    o.insert("Properties".into(), Value::Array(names::properties(it).into_iter().map(Value::from).collect()));
    (o, edits)
}


#[derive(Clone, Debug)]
struct D2Backend {
    data: Arc<Vec<u8>>,
    targets: Vec<Target>,
}

fn as_int(v: &Value) -> Result<i64, String> {
    v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)).ok_or_else(|| "expected a whole number".to_string())
}

impl D2Backend {
    fn range(&self, t: &Target) -> (i64, i64) {
        match t {
            Target::Stat(12) => (1, 99),
            Target::Stat(id) => (0, stat(*id).map_or(0, |s| s.4)),
            Target::Skill(_) => (0, 99),
            Target::Bit(..) | Target::Quest(..) => (0, 1),
            Target::Difficulty { lowest, .. } => (i64::from(*lowest), 2),
            Target::Item { lo, hi, .. } => (*lo, *hi),
        }
    }
}

impl Backend for D2Backend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let d = self.data.as_ref();
        if changes.is_empty() {
            return Ok(d.clone());
        }
        let lay = layout(d).ok_or("unknown file version")?;
        let start = lay.stats + 2;
        let (mut stats, end) = read_stats(d, start).ok_or("the attributes couldn't be read")?;
        let mut skills: Vec<(usize, u8)> = vec![];
        let mut bits: Vec<(usize, u8, bool)> = vec![];
        let mut header: Vec<(usize, u8)> = vec![];
        let mut items: Vec<(ItemAt, ItemField, i64)> = vec![];
        for (leaf, v) in changes {
            let t = &self.targets[*leaf];
            let n = as_int(v)?;
            let (lo, hi) = self.range(t);
            if n < lo || n > hi {
                return Err(format!("must be between {lo} and {hi}"));
            }
            match t {
                Target::Stat(id) => {
                    let fixed = stat(*id).is_some_and(|s| s.3);
                    let old = stats.get(id).copied().unwrap_or(0);
                    // Life and mana keep their fraction (the low 8 bits).
                    let raw = if fixed { ((n as u32) << 8) | (old & 0xFF) } else { n as u32 };
                    stats.insert(*id, if n == 0 { 0 } else { raw });
                }
                Target::Skill(i) => skills.push((*i, n as u8)),
                Target::Bit(at, bit) => bits.push((*at, *bit, n == 1)),
                Target::Quest(at, done) => {
                    let old = u16::from_le_bytes([d[*at], d[at + 1]]);
                    let new = match (n == 1, old & QUEST_DONE != 0) {
                        (true, false) => *done,
                        (false, true) => 0,
                        _ => old,
                    };
                    header.push((*at, new as u8));
                    header.push((at + 1, (new >> 8) as u8));
                }
                Target::Difficulty { at, acts, lowest } => {
                    if n as u8 > *lowest {
                        // The low 5 bits count the acts done; the bits above are other flags.
                        header.push((*at, (d[*at] & 0xE0) | (n as u8 * acts)));
                    }
                }
                Target::Item { at, field, .. } => items.push((*at, *field, n)),
            }
        }
        let mut out = d[..start].to_vec();
        out.extend(write_stats(&stats));
        let shift = out.len() as isize - end as isize;
        out.extend_from_slice(&d[end..]);
        // Skills: "if" right after the attributes, then one byte per skill.
        let skills_at = (end as isize + shift) as usize;
        if out.get(skills_at..skills_at + 2) != Some(&b"if"[..]) {
            return Err("the skills section wasn't where it should be".into());
        }
        for (i, n) in skills {
            out[skills_at + 2 + i] = n;
        }
        // The header comes before the attributes, so its offsets don't move.
        for (at, bit, on) in bits {
            out[at] = if on { out[at] | (1 << bit) } else { out[at] & !(1 << bit) };
        }
        for (at, b) in header {
            out[at] = b;
        }
        if let Some(&lv) = stats.get(&12) {
            out[lay.level] = lv as u8;
        }
        let len = out.len() as u32;
        out[8..12].copy_from_slice(&len.to_le_bytes());
        let c = checksum(&out);
        out[12..16].copy_from_slice(&c.to_le_bytes());
        if !items.is_empty() {
            out = write_items(&out, &items)?;
        }
        Ok(out)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let n = as_int(v)?;
        let (lo, hi) = self.range(&self.targets[leaf]);
        if n < lo || n > hi {
            return Err(format!("must be between {lo} and {hi}"));
        }
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// Applies item edits through the d2s crate (which fixes the size and checksum again).
fn write_items(d: &[u8], edits: &[(ItemAt, ItemField, i64)]) -> Result<Vec<u8>, String> {
    let mut s = ::d2s::D2Save::from_bytes_with(d, &Data).map_err(|e| format!("the items couldn't be read: {e}"))?;
    for &(at, field, n) in edits {
        let it = item_mut(&mut s, at).ok_or("an edited item wasn't found")?;
        set_item_field(it, field, n);
    }
    s.to_bytes_with(&Data).map_err(|e| format!("the items couldn't be written: {e}"))
}

pub(crate) fn set_item_field(it: &mut ::d2s::Item, field: ItemField, n: i64) {
    match field {
        ItemField::Level => it.level = n as u8,
        ItemField::Quantity => it.quantity = Some(n as i32),
        // Filled sockets come first, so dropping empty ones keeps what's socketed.
        ItemField::Sockets => it.sockets.resize(n as usize, None),
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Diablo II character".into());
    }
    if u32_at(d, 12) != Some(checksum(d)) {
        return Err("the character's checksum doesn't match".into());
    }
    let lay = layout(d).unwrap();
    if d.get(lay.stats..lay.stats + 2) != Some(&b"gf"[..]) {
        return Err("no attributes section".into());
    }
    let (stats, end) = read_stats(d, lay.stats + 2).ok_or("the attributes couldn't be read")?;
    if d.get(end..end + 2) != Some(&b"if"[..]) || d.len() < end + 32 {
        return Err("no skills section".into());
    }
    let mut view = Map::new();
    let mut editable = HashMap::new();
    let mut targets = vec![];
    let mut add = |view: &mut Map<String, Value>, group: &str, key: &str, v: Value, t: Target| {
        editable.insert(format!("/{}/{}", crate::json_view::pointer_escape(group), crate::json_view::pointer_escape(key)), targets.len());
        targets.push(t);
        view.entry(group.to_string()).or_insert_with(|| Value::Object(Map::new())).as_object_mut().unwrap().insert(key.to_string(), v);
    };
    let mut info = Map::new();
    let class = d[lay.class] as usize;
    if let Some((at, n)) = lay.name {
        let raw = &d[at..at + n];
        let name = String::from_utf8_lossy(&raw[..raw.iter().position(|&c| c == 0).unwrap_or(n)]).into_owned();
        info.insert("Name".into(), name.into());
    }
    info.insert("Class".into(), CLASSES.get(class).copied().unwrap_or("?").into());
    let status = d[lay.status];
    // Items, quests and the rest are read by the d2s crate when it can (it also knows how
    // version 104+ marks expansion characters: in the preview block, not the status flags).
    let full = ::d2s::D2Save::from_bytes_with(d, &Data);
    let expansion = full.as_ref().map_or(status & 0x20 != 0, |s| s.is_expansion());
    info.insert("Hardcore".into(), (status & 0x04 != 0).into());
    info.insert("Expansion".into(), expansion.into());
    info.insert("Version".into(), u32_at(d, 4).unwrap().into());
    view.insert("Character".into(), Value::Object(info));
    for &(id, label, _, fixed, _) in &STATS {
        let raw = stats.get(&id).copied().unwrap_or(0);
        let shown = if fixed { raw >> 8 } else { raw };
        let group = match id {
            0..=5 => "Attributes",
            6..=11 => "Life and mana",
            _ => "Progress",
        };
        add(&mut view, group, label, shown.into(), Target::Stat(id));
    }
    let names = skill_names();
    for i in 0..30 {
        let label = names.get(class).and_then(|c| c.get(i)).cloned().unwrap_or_else(|| format!("Skill {}", i + 1));
        add(&mut view, "Skills", &label, d[end + 2 + i].into(), Target::Skill(i));
    }
    // Waypoints: 3 difficulties of 24 bytes (2 bytes, then one bit per waypoint, act by act).
    if let Some(ws) = d.windows(8).take(0x400).position(|w| w == [b'W', b'S', 1, 0, 0, 0, 0x50, 0]).filter(|&p| p >= 0x100 && p + 8 + 72 <= lay.stats) {
        const WAYPOINTS: [(&str, &[&str]); 5] = [
            ("Act I", &["Rogue Encampment", "Cold Plains", "Stony Field", "Dark Wood", "Black Marsh", "Outer Cloister", "Jail Level 1", "Inner Cloister", "Catacombs Level 2"]),
            ("Act II", &["Lut Gholein", "Sewers Level 2", "Dry Hills", "Halls of the Dead Level 2", "Far Oasis", "Lost City", "Palace Cellar Level 1", "Arcane Sanctuary", "Canyon of the Magi"]),
            ("Act III", &["Kurast Docks", "Spider Forest", "Great Marsh", "Flayer Jungle", "Lower Kurast", "Kurast Bazaar", "Upper Kurast", "Travincal", "Durance of Hate Level 2"]),
            ("Act IV", &["The Pandemonium Fortress", "City of the Damned", "River of Flame"]),
            ("Act V", &["Harrogath", "Frigid Highlands", "Arreat Plateau", "Crystalline Passage", "Halls of Pain", "Glacial Trail", "Frozen Tundra", "The Ancients' Way", "Worldstone Keep Level 2"]),
        ];
        let mut n = 0;
        for (di, diff) in ["Normal", "Nightmare", "Hell"].into_iter().enumerate() {
            n = 0;
            for (act, list) in WAYPOINTS {
                for name in list {
                    let at = ws + 8 + di * 24 + 2 + n / 8;
                    let bit = (n % 8) as u8;
                    add(&mut view, &format!("Waypoints: {diff}"), &format!("{act}: {name}"), i64::from((d[at] >> bit) & 1).into(), Target::Bit(at, bit));
                    n += 1;
                }
            }
        }
        let _ = n;
    }
    // Difficulty unlock: the progression byte right after the status byte counts the acts done.
    let acts: u8 = if expansion { 5 } else { 4 };
    let prog_at = lay.status + 1;
    let open = ((d[prog_at] & 0x1F) / acts).min(2);
    add(&mut view, "Progress", "Difficulty unlocked", i64::from(open).into(), Target::Difficulty { at: prog_at, acts, lowest: open });
    // Quests: "Woo!", version, size, then 96 bytes per difficulty (48 slots of 16 bits).
    if let Some(qs) = d.windows(4).take(0x400).position(|w| w == b"Woo!").filter(|&p| p >= 0x100 && p + 10 + 288 <= lay.stats) {
        for (di, diff) in ["Normal", "Nightmare", "Hell"].into_iter().enumerate() {
            for (act, list) in QUESTS {
                if act == "Act V" && !expansion {
                    continue;
                }
                for &(slot, name, done) in list {
                    let at = qs + 10 + di * 96 + slot * 2;
                    let v = u16::from_le_bytes([d[at], d[at + 1]]);
                    add(&mut view, &format!("Quests: {diff}"), &format!("{act}: {name}"), i64::from(v & QUEST_DONE != 0).into(), Target::Quest(at, done));
                }
            }
        }
    }
    // Items, read by the d2s crate. Edits only when it writes the file back exactly.
    let mut note_items = None;
    match full {
        Ok(save) => {
            let exact = save.to_bytes_with(&Data).ok().as_deref() == Some(d);
            if !exact {
                note_items = Some(crate::i18n::tx("Items are shown but can't be changed in this file: it isn't written back exactly as it was read."));
            }
            let mut list = vec![];
            for (at, it) in all_items(&save) {
                let place = match at.holder {
                    Holder::Player => names::place(it),
                    Holder::Mercenary => "Mercenary",
                    Holder::Corpse(_) => "Corpse",
                    Holder::Golem => "Iron Golem",
                };
                let i = list.len();
                let (o, edits) = item_view(it, place, exact);
                for (key, field, lo, hi) in edits {
                    editable.insert(format!("/Items/{i}/{}", crate::json_view::pointer_escape(key)), targets.len());
                    targets.push(Target::Item { at, field, lo, hi });
                }
                list.push(Value::Object(o));
            }
            view.insert("Items".into(), Value::Array(list));
            if let Some(m) = save.character.merc.has_merc().then_some(&save.character.merc) {
                let mut merc = Map::new();
                merc.insert("Experience".into(), m.experience.into());
                merc.insert("Dead".into(), m.is_dead().into());
                view.insert("Mercenary".into(), Value::Object(merc));
            }
        }
        Err(_) => note_items = Some(crate::i18n::tx("The items in this file couldn't be read, so they aren't shown.")),
    }
    if let Some(n) = note_items {
        view.insert("Items note".into(), n.into());
    }
    let backend = D2Backend { data: Arc::new(d.to_vec()), targets };
    Ok(TreeDoc::new(Value::Object(view), editable, "Diablo II character", Box::new(backend))
        .with_note(crate::i18n::tx("Level, experience, gold, attributes, unspent points and skill points; the file's size and checksum are fixed when you save. Gold can be at most 10,000 × level on the character.")))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A synthetic v99 character: header, empty blocks, stats, skills, an empty item list.
    pub fn sample() -> Vec<u8> {
        let mut d = vec![0u8; 765];
        d[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        d[4..8].copy_from_slice(&99u32.to_le_bytes());
        d[0x28] = 1; // Sorceress
        d[0x2B] = 10;
        d[0x10B..0x10B + 4].copy_from_slice(b"Test");
        d.extend(b"gf");
        let mut s = BTreeMap::new();
        s.insert(0, 25);
        s.insert(1, 35);
        s.insert(6, 80 << 8);
        s.insert(12, 10);
        s.insert(13, 5000);
        d.extend(write_stats(&s));
        d.extend(b"if");
        let mut sk = [0u8; 30];
        sk[0] = 3;
        d.extend(sk);
        d.extend(b"JM\0\0");
        let n = d.len() as u32;
        d[8..12].copy_from_slice(&n.to_le_bytes());
        let c = checksum(&d);
        d[12..16].copy_from_slice(&c.to_le_bytes());
        d
    }

    #[test]
    fn reads_and_adds_gold() {
        let d = sample();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Character/Class"), Some(&"Sorceress".into()));
        assert_eq!(doc.view.pointer("/Attributes/Energy"), Some(&35.into()));
        assert_eq!(doc.view.pointer("/Life and mana/Life"), Some(&80.into()));
        assert_eq!(doc.view.pointer("/Progress/Gold"), Some(&0.into()));
        assert_eq!(doc.view.pointer("/Skills/Fire Bolt"), Some(&3.into()));
        assert_eq!(doc.to_bytes().unwrap(), d);
        // Gold wasn't written (it was 0): adding it makes the file longer.
        doc.set("/Progress/Gold", 4321.into()).unwrap();
        doc.set("/Progress/Level", 12.into()).unwrap();
        doc.set("/Skills/Warmth", 5.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        assert!(out.len() > d.len());
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Progress/Gold"), Some(&4321.into()));
        assert_eq!(again.view.pointer("/Progress/Level"), Some(&12.into()));
        assert_eq!(again.view.pointer("/Skills/Warmth"), Some(&5.into()));
        assert_eq!(out[0x2B], 12);
    }

    #[test]
    fn unlocks_difficulties_only_upwards() {
        let d = sample();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Progress/Difficulty unlocked"), Some(&0.into()));
        doc.set("/Progress/Difficulty unlocked", 2.into()).unwrap();
        let out = doc.to_bytes().unwrap();
        // Classic character (4 acts a difficulty): Hell opens at progression 8.
        assert_eq!(out[0x25], 8);
        let mut again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Progress/Difficulty unlocked"), Some(&2.into()));
        assert!(again.set("/Progress/Difficulty unlocked", 1.into()).is_err());
    }

    /// Research aid: SAVE_EDITOR_D2 = a folder of .d2s files.
    #[test]
    #[ignore]
    fn real_saves() {
        fn walk(p: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(p).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "d2s") {
                    out.push(p);
                }
            }
        }
        let mut files = vec![];
        walk(std::path::Path::new(&std::env::var("SAVE_EDITOR_D2").unwrap()), &mut files);
        for f in files {
            let d = std::fs::read(&f).unwrap();
            match parse(&d) {
                Ok(mut doc) => {
                    let v = &doc.view;
                    println!("{}: {} {} lvl {} gold {} xp {}", f.display(), v["Character"]["Name"], v["Character"]["Class"], v["Progress"]["Level"], v["Progress"]["Gold"], v["Progress"]["Experience"]);
                    assert_eq!(doc.to_bytes().unwrap(), d);
                    // An edit (gold + 1, which is new on fresh characters) reads back.
                    let g = doc.view.pointer("/Progress/Gold").and_then(Value::as_i64).unwrap();
                    doc.set("/Progress/Gold", (g + 1).into()).unwrap();
                    let out = doc.to_bytes().unwrap();
                    let again = parse(&out).unwrap();
                    assert_eq!(again.view.pointer("/Progress/Gold").and_then(Value::as_i64), Some(g + 1), "{}", f.display());
                    assert_eq!(again.view.pointer("/Progress/Experience"), doc.view.pointer("/Progress/Experience"));
                    let after = |x: &[u8]| {
                        let l = layout(x).unwrap();
                        let (_, e) = read_stats(x, l.stats + 2).unwrap();
                        x[e..].to_vec()
                    };
                    assert_eq!(after(&out), after(&d), "skills and items unchanged");
                    // Every editable item field: one step inside its range, then read back.
                    let ptrs: Vec<String> = doc.editable.keys().filter(|p| p.starts_with("/Items/")).cloned().collect();
                    println!("  {} items, {} item fields editable", doc.view["Items"].as_array().map_or(0, Vec::len), ptrs.len());
                    let mut doc = parse(&d).unwrap();
                    let mut want = vec![];
                    for p in ptrs.iter().take(40) {
                        let (lo, hi) = doc.range(p).map(|(a, b)| (a.as_i64().unwrap(), b.as_i64().unwrap())).unwrap();
                        let cur = doc.view.pointer(p).and_then(Value::as_i64).unwrap();
                        let n = if cur < hi { cur + 1 } else if cur > lo { cur - 1 } else { continue };
                        doc.set(p, n.into()).unwrap();
                        want.push((p.clone(), n));
                    }
                    if let Some(q) = doc.editable.keys().find(|p| p.starts_with("/Quests: Hell/")).cloned() {
                        let cur = doc.view.pointer(&q).and_then(Value::as_i64).unwrap();
                        doc.set(&q, (1 - cur).into()).unwrap();
                        want.push((q, 1 - cur));
                    }
                    let out = doc.to_bytes().unwrap();
                    let again = parse(&out).unwrap();
                    for (p, n) in want {
                        assert_eq!(again.view.pointer(&p).and_then(Value::as_i64), Some(n), "{} {p}", f.display());
                    }
                    assert_eq!(again.view["Items"].as_array().map(Vec::len), doc.view["Items"].as_array().map(Vec::len));
                    assert_eq!(again.view["Attributes"], doc.view["Attributes"]);
                }
                Err(e) => println!("{}: ERR {e}", f.display()),
            }
        }
    }
}
