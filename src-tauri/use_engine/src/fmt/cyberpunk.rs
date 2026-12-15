//! Cyberpunk 2077 game data. The file's uncompressed tail holds a table of named sections
//! ("EDON", packed count, then per section: name, next, child, offset, size; offsets count
//! from the file start). The `inventory` section starts with a size, the number of
//! sub-inventories, then the first one's id (1 = the player) and item count; its items are
//! the `itemData` sections that follow it in the table. An item starts with a counter,
//! then its TweakDB id (CRC-32 of the name, and the name's length), seed, flags, creation
//! time, and — for stackable items like money — the quantity. V's own items are sub-inventory
//! 1, the stash's 1,000,000.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

/// TweakDB id of an item name.
fn tdbid(name: &str) -> u64 {
    let mut h = flate2::Crc::new();
    h.update(name.as_bytes());
    u64::from(h.sum()) | ((name.len() as u64) << 32)
}

struct Section {
    name: String,
    offset: usize,
    size: usize,
}

/// The section table from the file's tail (after the compressed data).
fn sections(tail: &[u8]) -> Option<Vec<Section>> {
    if tail.len() < 12 || &tail[tail.len() - 4..] != b"ENOD" {
        return None;
    }
    // The table's position is stored just before "DONE" — as a file offset; find "EDON".
    let at = tail.windows(4).position(|w| w == b"EDON")?;
    let mut q = at + 4;
    let packed = |q: &mut usize| -> Option<i64> {
        let b = *tail.get(*q)?;
        *q += 1;
        let mut v = i64::from(b & 0x3F);
        let mut shift = 6;
        if b & 0x40 != 0 {
            loop {
                let c = *tail.get(*q)?;
                *q += 1;
                v |= i64::from(c & 0x7F) << shift;
                shift += 7;
                if c & 0x80 == 0 {
                    break;
                }
            }
        }
        Some(if b & 0x80 != 0 { -v } else { v })
    };
    let n = packed(&mut q)?;
    if !(1..200_000).contains(&n) {
        return None;
    }
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let len = (*tail.get(q)? & 0x7F) as usize;
        let name = String::from_utf8_lossy(tail.get(q + 1..q + 1 + len)?).into_owned();
        q += 1 + len;
        let offset = u32_at(tail, q + 8)? as usize;
        let size = u32_at(tail, q + 12)? as usize;
        q += 16;
        out.push(Section { name, offset, size });
    }
    Some(out)
}

/// The sub-inventory of V's own inventory, and of the stash (the game's `PlayerStash` tag).
const PLAYER: u64 = 1;
const STASH: u64 = 1_000_000;

/// Group names of the item lists (the screen shows one tab each).
pub const COMPONENTS: &str = crate::i18n::tx("Crafting components");
pub const AMMO: &str = crate::i18n::tx("Ammo");
pub const CONSUMABLES: &str = crate::i18n::tx("Consumables");
pub const OTHER: &str = crate::i18n::tx("Other items");
pub const QUEST: &str = crate::i18n::tx("Quest items");

/// The most of each ammo type V can carry (Cyberpunk wiki, patch 2.x).
const AMMO_CAPS: &[(&str, i64)] = &[("Handgun Ammo", 1000), ("Heavy Ammo", 1000), ("Shotgun Ammo", 200), ("Sniper Ammo", 100)];

/// Name and category (see `cyberpunk_names`) of an item id.
fn name_of(id: u64) -> Option<(u8, &'static str)> {
    let n = super::cyberpunk_names::NAMES;
    n.binary_search_by_key(&id, |e| e.0).ok().map(|i| (n[i].1, n[i].2))
}

/// One stackable item: where its count is, and whether it's a quest item.
struct Stack {
    id: u64,
    count_at: usize,
    quest: bool,
}

/// The stackable items of each sub-inventory, by sub-inventory id. An item is stored as its
/// node id, TweakDB id, seed, structure (bit 2: has a quantity; 0 with seed 2: a plain
/// stack), unique counter, id flags, item flags (bit 1: quest item), creation time, then the
/// quantity (WolvenKit's InventoryHelper, GPL-3.0; CyberCAT, MIT).
fn stacks(data: &[u8], head: usize, secs: &[Section], inv: usize) -> Option<Vec<(u64, Vec<Stack>)>> {
    let mut p = secs[inv].offset.checked_sub(head)? + 4;
    let count = u32_at(data, p)?;
    p += 4;
    if count == 0 || count > 10_000 {
        return None;
    }
    // The items are the `itemData` sections inside the inventory's bytes, in file order; each
    // item is the first of them that starts at or after the reading position (the table can
    // list other `itemData` sections between them, so they are matched by place, not by count).
    let start = secs[inv].offset;
    let end = start.checked_add(secs[inv].size)?;
    let mut places: Vec<&Section> = secs[inv + 1..].iter().filter(|s| s.name == "itemData" && s.offset >= start && s.offset < end).collect();
    places.sort_by_key(|s| s.offset);
    let mut next = 0;
    let mut out = vec![];
    for _ in 0..count {
        let id = u64::from(u32_at(data, p)?) | (u64::from(u32_at(data, p + 4)?) << 32);
        let n = u32_at(data, p + 8)? as usize;
        p += 12;
        if n > 100_000 {
            return None;
        }
        let mut list = vec![];
        for _ in 0..n {
            while places.get(next)?.offset.checked_sub(head)? < p {
                next += 1;
            }
            let s = places[next];
            next += 1;
            let o = s.offset.checked_sub(head)?;
            p = o.checked_add(s.size)?;
            if s.size < 29 || p > data.len() {
                continue;
            }
            let structure = data[o + 16];
            let seed = u32_at(data, o + 12)?;
            if structure & 2 != 0 || (structure == 0 && seed == 2) {
                let tdb = u64::from(u32_at(data, o + 4)?) | (u64::from(u32_at(data, o + 8)?) << 32);
                list.push(Stack { id: tdb, count_at: o + 25, quest: data[o + 20] & 1 != 0 });
            }
        }
        out.push((id, list));
    }
    Some(out)
}

/// The oldest save version whose items have the layout read here (patch 1.6 writes 224, 2.x
/// 254). Saves of patch 1.0x (version 193) lay an item out without the item-flags byte, so the
/// quantity sits one byte earlier: their inventory is not read rather than misread.
const MIN_VERSION: u32 = 224;

/// The save version in the file's header (`VASC`, then the version), if it has one.
pub fn save_version(prefix: &[u8]) -> Option<u32> {
    (prefix.get(..4)? == b"VASC").then(|| u32_at(prefix, 4)).flatten()
}

/// Group name of V's level, street cred, attributes and unspent points.
pub const CHARACTER: &str = crate::i18n::tx("Character");

/// The attributes, by the game's stat name, with the name the game shows.
const ATTRIBUTES: [(&str, &str); 5] = [
    ("Strength", crate::i18n::tx("Body")),
    ("Reflexes", crate::i18n::tx("Reflexes")),
    ("TechnicalAbility", crate::i18n::tx("Technical Ability")),
    ("Intelligence", crate::i18n::tx("Intelligence")),
    ("Cool", crate::i18n::tx("Cool")),
];

/// Group name of V's skill levels (patch 2.0 and later).
pub const SKILLS: &str = crate::i18n::tx("Skills");

/// Group name of the perk levels bought in each attribute's tree.
pub const PERKS: &str = crate::i18n::tx("Perks");

/// The skills of patch 2.0 and later, by proficiency type, with the name the game shows. Older
/// saves keep the twelve skills of patch 1.x, which 2.0 no longer uses; those aren't read.
const SKILL_TYPES: [(&str, &str); 5] = [
    ("CoolSkill", crate::i18n::tx("Headhunter")),
    ("IntelligenceSkill", crate::i18n::tx("Netrunner")),
    ("ReflexesSkill", crate::i18n::tx("Shinobi")),
    ("StrengthSkill", crate::i18n::tx("Solo")),
    ("TechnicalAbilitySkill", crate::i18n::tx("Engineer")),
];

/// The perk trees, by attribute data type (`""`: the type's first value, which the save leaves
/// out), with the attribute the game shows.
const PERK_TREES: [(&str, &str); 6] = [
    ("", crate::i18n::tx("Body")),
    ("ReflexesAttributeData", crate::i18n::tx("Reflexes")),
    ("TechnicalAbilityAttributeData", crate::i18n::tx("Technical Ability")),
    ("IntelligenceAttributeData", crate::i18n::tx("Intelligence")),
    ("CoolAttributeData", crate::i18n::tx("Cool")),
    ("EspionageAttributeData", crate::i18n::tx("Relic")),
];

/// Unspent point pools, by development point type (`""`: the type's first value, which the
/// save leaves out).
const POINTS: [(&str, &str); 3] = [
    ("", crate::i18n::tx("Unspent attribute points")),
    ("Primary", crate::i18n::tx("Unspent perk points")),
    ("Espionage", crate::i18n::tx("Unspent relic points")),
];

/// FNV-1a 64 of a stat name (how `StatsSystem` names its stat modifiers).
fn fnv1a64(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// The data of the node named `name`: where it starts in `data`, and its bytes.
fn node<'a>(data: &'a [u8], head: usize, secs: &[Section], name: &str) -> Option<(usize, &'a [u8])> {
    let s = secs.iter().find(|s| s.name == name)?;
    let o = s.offset.checked_sub(head)?;
    Some((o, data.get(o..o.checked_add(s.size)?)?))
}

/// Where `StatsSystem` keeps constant modifiers of each stat (a float copy of V's level, street
/// cred and attributes): `"gameConstantStatModifier"`, the stat's FNV-1a 64 hash, the modifier
/// type (u32), then the value (f32). Saves from patch 2.1 on keep one per stat (two in a save
/// made right at the start); 2.0 and older keep none.
fn stat_copies(data: &[u8], head: usize, secs: &[Section]) -> std::collections::HashMap<u64, Vec<usize>> {
    const TAG: &[u8] = b"\x98gameConstantStatModifier";
    let mut hits: std::collections::HashMap<u64, Vec<usize>> = Default::default();
    if let Some((o, b)) = node(data, head, secs, "StatsSystem") {
        let mut pos = 0;
        while let Some(k) = b.get(pos..).and_then(|r| r.windows(TAG.len()).position(|w| w == TAG)) {
            let at = pos + k + TAG.len();
            pos = at;
            if let Some(h) = b.get(at..at + 8).filter(|_| at + 16 <= b.len()) {
                hits.entry(u64::from_le_bytes(h.try_into().unwrap_or_default())).or_default().push(o + at + 12);
            }
        }
    }
    hits
}

/// V's level, street cred, attributes and unspent points, from `PlayerDevelopmentData` in the
/// `ScriptableSystemsContainer` package (layout from cp2077-save-editor, MIT; WolvenKit, GPL-3.0).
/// The level, street cred and attributes are also kept as floats in `StatsSystem` (and the
/// level in `LevelAssignmentSystem_Ver1`); those copies are written too, and a value with no
/// copy found is shown but not editable. A value the save leaves out (0) is shown only.
fn character(b: &mut Builder, data: &[u8], head: usize, secs: &[Section]) {
    let Some((o, n)) = node(data, head, secs, "ScriptableSystemsContainer") else { return };
    let Some(pkg) = n.get(8..) else { return };
    let Some(chunks) = super::redpkg::chunks_of(pkg, "PlayerDevelopmentData") else { return };
    let base = o + 8;
    // V's copy: entity id 1 (older saves also keep some for other characters).
    let owner = |c: &&super::redpkg::Val| c.get("ownerID").and_then(|i| i.get("hash")).and_then(|h| h.u64_at()).and_then(|at| Some(u64::from_le_bytes(pkg.get(at..at + 8)?.try_into().ok()?)));
    // With a single chunk and no owner stored, that chunk is V's.
    let Some(pdd) = chunks.iter().find(|c| owner(c) == Some(1)).or(if chunks.len() == 1 && owner(&&chunks[0]).is_none() { chunks.first() } else { None }) else { return };
    let copies = stat_copies(data, head, secs);
    let level_copy = node(data, head, secs, "LevelAssignmentSystem_Ver1").filter(|(_, b)| b.len() == 9).map(|(o, _)| o + 4);
    let put = |b: &mut Builder, ch: &str, label: &str, at: Option<usize>, lo: i64, hi: i64, stat: Option<&str>, extra: Option<usize>| {
        let Some(at) = at.map(|a| base + a) else { return };
        let Some(now) = super::fields::read(data, at, Kind::I32, false).and_then(|v| v.as_i64()) else { return };
        let same = |c: &usize| super::fields::read(data, *c, Kind::F32, false).and_then(|v| v.as_f64()) == Some(now as f64);
        let copies: Vec<usize> = match stat {
            None => vec![],
            Some(s) => match copies.get(&fnv1a64(s)) {
                Some(c) if c.iter().all(same) => c.clone(),
                // No float copy (patch 2.0 and older), or one that doesn't match: shown only.
                _ => {
                    b.info(&[ch, label], now);
                    return;
                }
            },
        };
        // Saves from games with mods that lift the caps keep their higher values editable.
        b.ranged(&[ch, label], at, Kind::I32, lo, hi.max(now));
        // The level-scaling copy can sit a hair under the level (50.999996 for 51).
        let near = |c: &usize| super::fields::read(data, *c, Kind::F32, false).and_then(|v| v.as_f64()).is_some_and(|f| (f - now as f64).abs() < 0.5);
        for c in copies.into_iter().chain(extra.filter(near)) {
            b.mirror_as(&[ch, label], c, Kind::F32);
        }
    };
    let prof = |ty: &str| pdd.get("proficiencies")?.items().iter().find(|p| p.get("type").and_then(|t| t.enum_name()) == Some(ty))?.get("currentLevel")?.i32_at();
    let ch = CHARACTER;
    put(b, ch, crate::i18n::tx("Level"), prof("Level"), 1, 60, Some("Level"), level_copy);
    put(b, ch, crate::i18n::tx("Street Cred"), prof("StreetCred"), 1, 50, Some("StreetCred"), None);
    for (stat, label) in ATTRIBUTES {
        let at = pdd.get("attributes").and_then(|a| a.items().iter().find(|x| x.get("attributeName").and_then(|n| n.enum_name()) == Some(stat))).and_then(|x| x.get("value")?.i32_at());
        put(b, ch, label, at, 3, 20, Some(stat), None);
    }
    // Skill levels (1 to 60) are kept like the level: the proficiency and one float copy in
    // StatsSystem, which must match. A skill the save doesn't list (patch 1.x) is left out.
    for (ty, label) in SKILL_TYPES {
        put(b, SKILLS, label, prof(ty), 1, 60, Some(ty), None);
    }
    // Perk levels bought per tree: a perk the tree has opened but V hasn't bought is listed
    // with no level (0). Shown only: buying a perk in the game also applies its effects.
    if let Some(trees) = pdd.get("attributesData").map(|a| a.items()).filter(|t| !t.is_empty()) {
        for (ty, label) in PERK_TREES {
            let Some(tree) = trees.iter().find(|t| t.get("type").and_then(|t| t.enum_name()).unwrap_or("") == ty) else { continue };
            let mut bought = 0i64;
            for perk in tree.get("unlockedPerks").map(|u| u.items()).unwrap_or_default() {
                let level = perk.get("currLevel").and_then(|l| l.i32_at()).and_then(|at| super::fields::read(pkg, at, Kind::I32, false)).and_then(|v| v.as_i64());
                bought += level.unwrap_or(0).clamp(0, 99);
            }
            b.info(&[PERKS, label], bought);
        }
    }
    let pools = pdd.get("devPoints").map(|d| d.items()).unwrap_or_default();
    for (ty, label) in POINTS {
        let Some(pool) = pools.iter().find(|p| p.get("type").and_then(|t| t.enum_name()).unwrap_or("") == ty) else { continue };
        match pool.get("unspent").and_then(|u| u.i32_at()) {
            Some(at) => put(b, ch, label, Some(at), 0, i32::MAX as i64, None, None),
            None => b.info(&[ch, label], 0),
        }
    }
}

/// `head` is the file before the compressed data (section offsets count from its start);
/// `version` the save version from its header.
pub fn parse(data: &[u8], head: usize, tail: &[u8], version: Option<u32>) -> Option<TreeDoc> {
    if version.is_some_and(|v| v < MIN_VERSION) {
        return None;
    }
    let secs = sections(tail)?;
    let inv = secs.iter().position(|s| s.name == "inventory")?;
    let subs = stacks(data, head, &secs, inv)?;
    if subs.first()?.0 != PLAYER {
        return None;
    }
    let money = tdbid("Items.money");
    let mut b = Builder::new(data);
    character(&mut b, data, head, &secs);
    for (sub, owner) in [(PLAYER, "V"), (STASH, "Stash")] {
        let Some((_, list)) = subs.iter().find(|(id, _)| *id == sub) else { continue };
        let mut seen: std::collections::HashMap<(&str, String), usize> = Default::default();
        for s in list {
            if s.id == money && !s.quest {
                b.ranged(&[owner, "Eurodollars"], s.count_at, Kind::U32, 0, i32::MAX as i64);
                continue;
            }
            // Items without a known name are left out: in 2.x saves they're crafting specs
            // (kept as inventory items) and the game's own records such as V's head.
            let Some((cat, name)) = name_of(s.id) else { continue };
            let name = name.to_string();
            let group = match cat {
                0 => COMPONENTS,
                1 => AMMO,
                2 => CONSUMABLES,
                _ => OTHER,
            };
            // Two stacks of one item (or two items with one name) get a number.
            let k = seen.entry((group, name.clone())).or_insert(0);
            *k += 1;
            let key = if *k == 1 { name.clone() } else { format!("{name} ({k})") };
            if s.quest {
                // Quest items keep their count: the story checks for them.
                if let Some(v) = super::fields::read(data, s.count_at, Kind::U32, false) {
                    b.info(&[owner, QUEST, &key], v);
                }
                continue;
            }
            let hi = AMMO_CAPS.iter().find(|(n, _)| *n == name).map_or(i32::MAX as i64, |c| c.1);
            b.ranged(&[owner, group, &key], s.count_at, Kind::U32, 0, hi);
        }
    }
    if b.is_empty() {
        return None;
    }
    #[rustfmt::skip]
    let note = crate::i18n::tx("V's level, street cred, attributes, skill levels and unspent points, perk levels bought (shown only), eurodollars, and every item that stacks (crafting components, ammo, consumables and the rest) in V's inventory and the stash. Other values: use Value search with a number you know.");
    Some(b.finish("Cyberpunk 2077 game data", Checksum::None).with_note(note))
}

#[cfg(test)]
pub mod tests {
    /// The id of the first item named `name`.
    fn id_named(name: &str) -> u64 {
        super::super::cyberpunk_names::NAMES.iter().find(|e| e.2 == name).unwrap().0
    }

    /// A small made-up `sav.dat`: V carries eddies, components, ammo, a consumable and a quest
    /// item; the stash holds more components.
    pub fn synthetic() -> Vec<u8> {
        synthetic_with(b"CSAV")
    }

    /// The made-up save with `magic` (the file's header up to its chunk table) in front.
    fn synthetic_with(magic: &[u8]) -> Vec<u8> {
        let item = |id: u64, qty: u32, quest: bool| {
            let mut n = 7u32.to_le_bytes().to_vec();
            n.extend(id.to_le_bytes());
            n.extend(2u32.to_le_bytes()); // seed 2 with structure 0: a plain stack
            n.extend([0, 0, 0, 0, u8::from(quest)]);
            n.extend(1000u32.to_le_bytes());
            n.extend(qty.to_le_bytes());
            n
        };
        let subs: [(u64, Vec<(u64, u32, bool)>); 2] = [
            (1, vec![
                (super::tdbid("Items.money"), 12345, false),
                (id_named("Tier 1 Item Components"), 50, false),
                (id_named("Handgun Ammo"), 120, false),
                (id_named("MaxDoc Mk.1"), 3, false),
                (id_named("Key to Jackie's Room"), 1, true),
            ]),
            (1_000_000, vec![(id_named("Tier 3 Item Components"), 20, false)]),
        ];
        let head = magic.len() + 24;
        let mut plain = vec![0u8; 16];
        let inv_at = plain.len();
        plain.extend(0u32.to_le_bytes());
        plain.extend((subs.len() as u32).to_le_bytes());
        let mut nodes = vec![("inventory".to_string(), inv_at, 0usize)];
        for (id, items) in &subs {
            plain.extend(id.to_le_bytes());
            plain.extend((items.len() as u32).to_le_bytes());
            for &(tdb, q, quest) in items {
                plain.extend([0u8; 15]); // the next item's header
                nodes.push(("itemData".into(), plain.len(), 29));
                plain.extend(item(tdb, q, quest));
            }
        }
        nodes[0].2 = plain.len() - inv_at;
        let mut out = magic.to_vec();
        out.extend(b"FZLC");
        out.extend(1u32.to_le_bytes());
        out.extend((head as u32).to_le_bytes());
        let packed = lz4_flex::block::compress(&plain);
        let mut chunk = b"4ZLX".to_vec();
        chunk.extend((plain.len() as u32).to_le_bytes());
        chunk.extend(packed);
        out.extend((chunk.len() as u32).to_le_bytes());
        out.extend((plain.len() as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        assert_eq!(out.len(), head);
        out.extend(chunk);
        let mut tail = b"EDON".to_vec();
        tail.push(nodes.len() as u8);
        for (name, at, size) in &nodes {
            tail.push(name.len() as u8);
            tail.extend(name.as_bytes());
            tail.extend((-1i32).to_le_bytes());
            tail.extend((-1i32).to_le_bytes());
            tail.extend(((head + at) as u32).to_le_bytes());
            tail.extend((*size as u32).to_le_bytes());
        }
        let pos = out.len() as u32;
        tail.extend(pos.to_le_bytes());
        tail.extend(b"ENOD");
        out.extend(tail);
        out
    }

    /// A save cut short anywhere, or with its section table pointing past the data, is
    /// turned down without a panic.
    #[test]
    fn damaged_saves_never_panic() {
        let raw = synthetic();
        for n in 0..raw.len() {
            let _ = crate::formats::decode_with(&raw[..n], &crate::formats::Options::default());
        }
        let tail_at = raw.windows(4).position(|w| w == b"EDON").unwrap();
        for k in tail_at..raw.len() - 8 {
            let mut bad = raw.clone();
            bad[k] = 0xFF;
            let _ = crate::formats::decode_with(&bad, &crate::formats::Options::default());
        }
    }

    #[test]
    fn reads_the_made_up_save() {
        use crate::formats::{decode_with, encode, Content, Options};
        let raw = synthetic();
        let d = decode_with(&raw, &Options::default());
        let Content::Tree(t) = &d.content else { panic!("not read: {:?}", d.layers.len()) };
        assert_eq!(t.view["V"]["Eurodollars"], 12345);
        assert_eq!(t.view["V"][super::COMPONENTS]["Tier 1 Item Components"], 50);
        assert_eq!(t.view["V"][super::AMMO]["Handgun Ammo"], 120);
        assert_eq!(t.view["V"][super::CONSUMABLES]["MaxDoc Mk.1"], 3);
        assert_eq!(t.view["Stash"][super::COMPONENTS]["Tier 3 Item Components"], 20);
        // Quest items are shown, not editable.
        assert_eq!(t.view["V"][super::QUEST]["Key to Jackie's Room"], 1);
        let quest = format!("/V/{}/Key to Jackie's Room", super::QUEST);
        assert!(!t.editable.contains_key(&quest));
        // Ammo stops at the carry limit.
        let mut t = (**t).clone();
        assert!(t.set(&format!("/V/{}/Handgun Ammo", super::AMMO), 5000.into()).is_err());
        t.set(&format!("/V/{}/Tier 1 Item Components", super::COMPONENTS), 9999.into()).unwrap();
        let out = encode(&d.layers, &Content::Tree(Box::new(t))).unwrap();
        let again = decode_with(&out, &Options::default());
        let Content::Tree(t2) = &again.content else { panic!("not read back") };
        assert_eq!(t2.view["V"][super::COMPONENTS]["Tier 1 Item Components"], 9999);
        assert_eq!(t2.view["Stash"][super::COMPONENTS]["Tier 3 Item Components"], 20);
    }

    /// Patch 1.0x saves (version 193) lay items out differently: their inventory is not read.
    /// Patch 1.6 (224) and later are.
    #[test]
    fn old_save_versions_are_not_read() {
        use crate::formats::{decode_with, Content, Options};
        let header = |v: u32| [b"VASC".as_slice(), &v.to_le_bytes(), &7u32.to_le_bytes()].concat();
        assert_eq!(super::save_version(&header(193)), Some(193));
        let old = decode_with(&synthetic_with(&header(193)), &Options::default());
        assert!(!matches!(old.content, Content::Tree(_)), "a version 193 save must not show its items");
        let new = decode_with(&synthetic_with(&header(224)), &Options::default());
        let Content::Tree(t) = &new.content else { panic!("a version 224 save must open") };
        assert_eq!(t.view["V"]["Eurodollars"], 12345);
    }

    #[test]
    fn tweakdb_id() {
        // Items.money: CRC-32 0xF5E188EC, length 11.
        assert_eq!(super::tdbid("Items.money"), 0x0B_F5E1_88EC);
    }

    #[test]
    fn names_are_sorted_and_unique() {
        let n = super::super::cyberpunk_names::NAMES;
        assert!(n.windows(2).all(|w| w[0].0 < w[1].0));
        // Tier 1 Item Components (Items.CommonMaterial1) is a crafting component.
        assert_eq!(super::name_of(super::tdbid("Items.CommonMaterial1")), Some((0, "Tier 1 Item Components")));
    }

    /// SAVE_EDITOR_CP_DIR = a folder of save folders (each with sav.dat): every save opens on the
    /// Cyberpunk screen with its stackable items, takes an edit, and writes back otherwise unchanged.
    #[test]
    #[ignore]
    fn real_saves() {
        use crate::formats::{decode_with, encode, Content, Options};
        let dir = std::env::var("SAVE_EDITOR_CP_DIR").expect("SAVE_EDITOR_CP_DIR");
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path().join("sav.dat");
            let raw = std::fs::read(&p).unwrap();
            let d = decode_with(&raw, &Options::default());
            let Content::Tree(t) = &d.content else { panic!("{}: not a tree", p.display()) };
            assert_eq!(t.kind_name, "Cyberpunk 2077 game data");
            let mut t = (**t).clone();
            let owner = if t.view["V"].get(super::COMPONENTS).is_some() { "V" } else { "Stash" };
            let comps = t.view[owner][super::COMPONENTS].as_object().cloned().unwrap_or_default();
            let total: usize = ["V", "Stash"].iter().map(|o| t.view.get(*o).and_then(|v| v.as_object()).map_or(0, |m| m.values().map(|g| g.as_object().map_or(0, |g| g.len())).sum())).sum();
            println!("{}: {} components in {owner}, {total} entries, {}", p.display(), comps.len(), t.view["V"].get("Eurodollars").map_or("no eddies".into(), |v| v.to_string()));
            // Character values: an edit lands in V's development data and in every float copy.
            let ptr = format!("/{}/Level", super::CHARACTER);
            if !t.editable.contains_key(&ptr) {
                println!("{}: level shown only ({:?})", p.display(), t.view.pointer(&ptr));
            }
            if let Some(level) = t.view.pointer(&ptr).and_then(|v| v.as_i64()).filter(|_| t.editable.contains_key(&ptr)) {
                let mut t = t.clone();
                let new = if level >= 60 { level - 1 } else { level + 1 };
                t.set(&ptr, new.into()).unwrap();
                let body = format!("/{}/Body", super::CHARACTER);
                if t.editable.contains_key(&body) {
                    t.set(&body, 17.into()).unwrap();
                }
                let out = encode(&d.layers, &Content::Tree(Box::new(t.clone()))).unwrap();
                let again = decode_with(&out, &Options::default());
                let Content::Tree(t2) = &again.content else { panic!("re-read") };
                assert_eq!(t2.view, t.view, "{}: character edit", p.display());
                let (head, plain, tail) = crate::formats::cdpr_plain(&out).unwrap();
                let secs = super::sections(&tail).unwrap();
                let copies = super::stat_copies(&plain, head, &secs);
                let f = |at: usize| f32::from_le_bytes(plain[at..at + 4].try_into().unwrap());
                for &at in &copies[&super::fnv1a64("Level")] {
                    assert_eq!(f(at), new as f32, "{}: level copy", p.display());
                }
                if let Some((o, _)) = super::node(&plain, head, &secs, "LevelAssignmentSystem_Ver1").filter(|(_, b)| b.len() == 9) {
                    // Written when it held (about) the old level; a save whose mods lift the
                    // level past 60 keeps 60 there, and that stays.
                    let (_, before, _) = crate::formats::cdpr_plain(&raw).unwrap();
                    let was = f32::from_le_bytes(before[o + 4..o + 8].try_into().unwrap());
                    let want = if (was - level as f32).abs() < 0.5 { new as f32 } else { was };
                    assert_eq!(f(o + 4), want, "{}: level assignment", p.display());
                }
                if t.editable.contains_key(&body) {
                    assert!(copies[&super::fnv1a64("Strength")].iter().all(|&at| f(at) == 17.0), "{}: body copy", p.display());
                }
                println!("{}: level {level} -> {new} written with its copies", p.display());
            }
            // Skill levels: an edit lands in the proficiency and its float copy, nothing else.
            let solo = format!("/{}/Solo", super::SKILLS);
            if let Some(was) = t.view.pointer(&solo).and_then(|v| v.as_i64()).filter(|_| t.editable.contains_key(&solo)) {
                let mut t = t.clone();
                let new = if was >= 60 { 59 } else { was + 1 };
                t.set(&solo, new.into()).unwrap();
                assert!(t.set(&solo, 61.into()).is_err(), "{}: skill above 60", p.display());
                let out = encode(&d.layers, &Content::Tree(Box::new(t.clone()))).unwrap();
                let again = decode_with(&out, &Options::default());
                let Content::Tree(t2) = &again.content else { panic!("re-read") };
                assert_eq!(t2.view, t.view, "{}: skill edit", p.display());
                let (_, before, _) = crate::formats::cdpr_plain(&raw).unwrap();
                let (head, plain, tail) = crate::formats::cdpr_plain(&out).unwrap();
                let secs = super::sections(&tail).unwrap();
                let copies = super::stat_copies(&plain, head, &secs);
                let f = |at: usize| f32::from_le_bytes(plain[at..at + 4].try_into().unwrap());
                assert!(copies[&super::fnv1a64("StrengthSkill")].iter().all(|&at| f(at) == new as f32), "{}: skill copy", p.display());
                // Only the level (i32) and its copy (f32) differ: at most 8 bytes.
                assert_eq!(before.len(), plain.len());
                let diff = before.iter().zip(&plain).filter(|(a, b)| a != b).count();
                assert!(diff <= 8, "{}: {diff} bytes changed", p.display());
                println!("{}: Solo {was} -> {new}, {diff} bytes changed; perks {:?}", p.display(), t.view.get(super::PERKS));
            }
            let Some(first) = comps.keys().next().cloned() else { continue };
            let ptr = format!("/{owner}/{}/{}", super::COMPONENTS, crate::tree::esc(&first));
            t.set(&ptr, serde_json::Value::from(4321)).unwrap();
            let out = encode(&d.layers, &Content::Tree(Box::new(t.clone()))).unwrap();
            let again = decode_with(&out, &Options::default());
            let Content::Tree(t2) = &again.content else { panic!("re-read") };
            assert_eq!(t2.view.pointer(&ptr), Some(&serde_json::Value::from(4321)));
            let mut a = t.view.clone();
            let mut b = t2.view.clone();
            *a.pointer_mut(&ptr).unwrap() = 0.into();
            *b.pointer_mut(&ptr).unwrap() = 0.into();
            assert_eq!(a, b, "{}: other values changed", p.display());
        }
    }
}
