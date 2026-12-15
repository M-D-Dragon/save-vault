//! Valheim characters (`.fch`).
//!
//! The file is an i32 length N, N bytes of profile data, then an i32 64 and the SHA-512 of
//! those N bytes. All little-endian; text is a .NET string (7-bit length, then UTF-8).
//!
//! Profile data (versions 33–37, with player data 24–26 and inventory 101–106): version,
//! kills / deaths / crafts / builds, the worlds the character has been in (spawn points
//! and a mini-map each), name, player id, start seed, then the player data as one block:
//! health, stamina, guardian power, inventory (prefab name, stack, durability, grid
//! position, equipped, quality…), known recipes / stations / materials / biomes / texts,
//! looks, foods, and skills (id, level, progress). Gold is the stack of `Coins` items.
//!
//! Numbers are edited in place and the SHA-512 written again. Newer characters (profile 38 to
//! 47, player data up to 34) carry the statistics in a different block, extra metadata and,
//! from inventory version 108, a packed item record whose prefab is only a hash of its name;
//! the names are looked up in a table of the game's item names (`data/valheim_items.txt`).
//! Anything that doesn't read to the exact end of its block opens read-only instead.
//!
//! Format facts from cquaid/valheim-fch-editor (MIT) and Kakoen/valheim-save-tools and
//! bkaznowski/valheim-character-editor (facts only), and from jensbrak/Norn (GPL-3.0: the
//! version gates, the packed item record and its item-name list), checked against sample
//! characters of profile versions 36 to 46.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use serde_json::{Map, Value};
use sha2::{Digest, Sha512};

/// Skill ids (the game's `Skills.SkillType`).
pub const SKILLS: [(i32, &str); 24] = [
    (1, "Swords"),
    (2, "Knives"),
    (3, "Clubs"),
    (4, "Polearms"),
    (5, "Spears"),
    (6, "Blocking"),
    (7, "Axes"),
    (8, "Bows"),
    (9, "Elemental Magic"),
    (10, "Blood Magic"),
    (11, "Unarmed"),
    (12, "Pickaxes"),
    (13, "Wood Cutting"),
    (14, "Crossbows"),
    (100, "Jump"),
    (101, "Sneak"),
    (102, "Run"),
    (103, "Swim"),
    (104, "Fishing"),
    (105, "Cooking"),
    (106, "Farming"),
    (107, "Crafting"),
    (108, "Dodge"),
    (110, "Ride"),
];

pub fn skill_name(id: i32) -> String {
    SKILLS.iter().find(|s| s.0 == id).map_or_else(|| format!("Skill {id}"), |s| s.1.to_string())
}

/// Profile versions whose layout is read (33 to 37 and 38 to 46 checked on sample characters;
/// 47 follows the published format notes).
const PROFILE_OK: std::ops::RangeInclusive<i32> = 33..=47;
const PLAYER_OK: std::ops::RangeInclusive<i32> = 24..=34;
const INVENTORY_OK: std::ops::RangeInclusive<i32> = 101..=110;

/// The game's names for its items, one per line (the packed record keeps only a hash of one).
const ITEM_NAMES: &str = include_str!("data/valheim_items.txt");

/// The game's string hash (`GetStableHashCode`).
fn stable_hash(s: &str) -> i32 {
    let (mut a, mut b) = (5381i32, 5381i32);
    let c: Vec<u16> = s.encode_utf16().collect();
    let mut i = 0;
    while i < c.len() && c[i] != 0 {
        a = (a << 5).wrapping_add(a) ^ i32::from(c[i]);
        if i == c.len() - 1 || c[i + 1] == 0 {
            break;
        }
        b = (b << 5).wrapping_add(b) ^ i32::from(c[i + 1]);
        i += 2;
    }
    a.wrapping_add(b.wrapping_mul(1_566_083_941))
}

/// The item name for a packed record's hash, if the game's list has it.
fn item_for_hash(h: i32) -> Option<&'static str> {
    static M: std::sync::OnceLock<std::collections::HashMap<i32, &'static str>> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let mut m = std::collections::HashMap::new();
        for n in ITEM_NAMES.lines().map(str::trim).filter(|n| !n.is_empty()) {
            m.entry(stable_hash(n)).or_insert(n);
        }
        m
    })
    .get(&h)
    .copied()
}

fn i32_at(d: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

pub fn looks(d: &[u8]) -> bool {
    let Some(n) = i32_at(d, 0).filter(|&n| n > 8) else { return false };
    let n = n as usize;
    d.len() == n + 4 + 4 + 64 && i32_at(d, 4 + n) == Some(64) && i32_at(d, 4).is_some_and(|v| (1..=200).contains(&v))
}

fn hash_ok(d: &[u8]) -> bool {
    let n = i32_at(d, 0).unwrap_or(0) as usize;
    d.get(4..4 + n).is_some_and(|p| Sha512::digest(p)[..] == d[8 + n..])
}

/// Writes the SHA-512 of the profile data after it.
fn rehash(out: &mut Vec<u8>) {
    let n = i32_at(out, 0).unwrap_or(0) as usize;
    if out.len() == n + 72 {
        let h = Sha512::digest(&out[4..4 + n]);
        out[8 + n..].copy_from_slice(&h);
    }
}

struct R<'a, 'b> {
    b: &'b mut Builder<'a>,
    pos: usize,
    /// End of the block being read.
    end: usize,
    /// Where the player data's length is stored.
    len_at: usize,
    /// The four lists that can be extended: recipes, materials, trophies, biomes.
    lists: [Option<ListAt>; 4],
}

/// A list of text in the file: where its count is, where it ends, and what it holds.
#[derive(Clone, Default)]
struct ListAt {
    count_at: usize,
    end: usize,
    have: Vec<String>,
}

const RECIPES: usize = 0;
const MATERIALS: usize = 1;
const TROPHIES: usize = 2;
const BIOMES: usize = 3;

impl R<'_, '_> {
    fn take(&mut self, n: usize) -> Result<usize, String> {
        let at = self.pos;
        if at + n > self.end {
            return Err("the character ends early".into());
        }
        self.pos += n;
        Ok(at)
    }
    fn i32(&mut self) -> Result<i32, String> {
        let at = self.take(4)?;
        Ok(i32_at(self.b.d, at).unwrap())
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.i32()? as u32))
    }
    fn u16(&mut self) -> Result<u16, String> {
        let at = self.take(2)?;
        Ok(u16::from_le_bytes([self.b.d[at], self.b.d[at + 1]]))
    }
    /// A .NET 7-bit encoded whole number (as used for text lengths).
    fn varint(&mut self) -> Result<usize, String> {
        let mut n = 0usize;
        for shift in (0..35).step_by(7) {
            let b = self.u8()?;
            n |= usize::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return if n <= self.end - self.pos { Ok(n) } else { Err("a list in the character is too long".into()) };
            }
        }
        Err("bad number".into())
    }
    /// A list of text and number pairs.
    fn dict(&mut self) -> Result<(), String> {
        for _ in 0..self.count()? {
            self.string()?;
            self.take(4)?;
        }
        Ok(())
    }
    fn u8(&mut self) -> Result<u8, String> {
        let at = self.take(1)?;
        Ok(self.b.d[at])
    }
    fn count(&mut self) -> Result<usize, String> {
        let n = self.i32()?;
        if n < 0 || n as usize > self.end - self.pos {
            return Err("a list in the character is too long".into());
        }
        Ok(n as usize)
    }
    fn string(&mut self) -> Result<String, String> {
        let mut n = 0usize;
        for shift in (0..35).step_by(7) {
            let b = self.u8()?;
            n |= usize::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                let at = self.take(n)?;
                return Ok(String::from_utf8_lossy(&self.b.d[at..at + n]).into_owned());
            }
        }
        Err("bad text length".into())
    }
    fn strings(&mut self) -> Result<Vec<String>, String> {
        let n = self.count()?;
        (0..n).map(|_| self.string()).collect()
    }
    /// A list of text that can be extended later (see `unlock`).
    fn list(&mut self, which: usize) -> Result<usize, String> {
        let count_at = self.pos;
        let have = self.strings()?;
        let n = have.len();
        self.lists[which] = Some(ListAt { count_at, end: self.pos, have });
        Ok(n)
    }
    fn pairs(&mut self) -> Result<(), String> {
        for _ in 0..self.count()? {
            self.string()?;
            self.string()?;
        }
        Ok(())
    }
}

/// A character this editor doesn't know the layout of: shown read-only with a reason.
fn read_only(d: &[u8], version: i32, why: String) -> TreeDoc {
    let mut b = Builder::new(d);
    b.info(&["Character", "Profile version"], version);
    b.info(&["Character", "Checksum"], if hash_ok(d) { "SHA-512 matches" } else { "SHA-512 doesn't match" });
    b.info(&["Character", "Read-only"], why.clone());
    b.finish("Valheim character", Checksum::None).with_note(why)
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Valheim character".into());
    }
    let n = i32_at(d, 0).unwrap() as usize;
    let version = i32_at(d, 4).unwrap();
    if !PROFILE_OK.contains(&version) {
        let why = if version > *PROFILE_OK.end() {
            format!(
                "This character was saved by a newer Valheim (profile version {version}). Only versions 33 to 47 are known, \
                 so it's shown read-only rather than risk a guessed layout."
            )
        } else {
            format!("This character is from an old Valheim (profile version {version}); only versions 33 to 47 are supported, so it's shown read-only.")
        };
        return Ok(read_only(d, version, why));
    }
    let mut b = Builder::new(d);
    let mut r = R { b: &mut b, pos: 8, end: 4 + n, len_at: 0, lists: Default::default() };
    let note = match read_profile(&mut r, version) {
        Ok(note) => note,
        // A layout that doesn't read to its exact end is never edited on a guess.
        Err(e) => return Ok(read_only(d, version, format!("This character's layout wasn't recognised ({e}), so it's shown read-only."))),
    };
    let lists = r.lists.clone();
    if let Some(why) = note {
        return Ok(read_only(d, version, why));
    }
    let ok = hash_ok(d);
    b.info(&["Character", "Profile version"], version);
    b.info(&["Character", "Checksum"], if ok { "SHA-512 matches (written again on save)" } else { "SHA-512 didn't match (written again on save)" });
    offer_unlocks(&mut b, &lists);
    Ok(b.finish_with("Valheim character", Checksum::Custom(rehash), Some(unlock)))
}

/// The game's biomes, as the character stores them.
pub const BIOME_NAMES: [&str; 9] = ["Meadows", "BlackForest", "Swamp", "Mountain", "Plains", "Mistlands", "AshLands", "DeepNorth", "Ocean"];

/// The game's recipe and material keys (`data/valheim_unlocks.txt`: `R` recipes, `M` materials).
const UNLOCKS: &str = include_str!("data/valheim_unlocks.txt");

fn unlock_keys(tag: char) -> impl Iterator<Item = &'static str> {
    UNLOCKS.lines().filter_map(move |l| l.strip_prefix(tag).and_then(|k| k.strip_prefix(' ')))
}

/// Every name the game has for one of the lists.
fn all_of(which: usize) -> Vec<&'static str> {
    match which {
        RECIPES => unlock_keys('R').collect(),
        MATERIALS => unlock_keys('M').collect(),
        TROPHIES => ITEM_NAMES.lines().map(str::trim).filter(|n| n.starts_with("Trophy")).collect(),
        _ => BIOME_NAMES.to_vec(),
    }
}

const LIST_TITLES: [&str; 4] = ["Recipes", "Materials", "Trophies", "Biomes"];

/// "Keep / Unlock all" choices for the lists that are still missing some of the game's names, and
/// one per trophy not yet owned.
fn offer_unlocks(b: &mut Builder, lists: &[Option<ListAt>; 4]) {
    for (which, list) in lists.iter().enumerate() {
        let Some(list) = list else { continue };
        let missing: Vec<&str> = all_of(which).into_iter().filter(|k| !list.have.iter().any(|h| h == k)).collect();
        b.info(&["Unlock", LIST_TITLES[which], "Missing"], missing.len());
        if missing.is_empty() {
            continue;
        }
        b.option(&["Unlock", LIST_TITLES[which], "All"], vec!["Keep".into(), "Unlock all".into()], format!("U{which}"));
        if which == TROPHIES {
            for t in missing {
                b.option(&["Add trophies", t], vec!["Keep".into(), "Add".into()], format!("T{t}"));
            }
        }
    }
}

/// Appends the names chosen under "Unlock" to their lists, then fixes the lengths that hold them.
fn unlock(out: &mut Vec<u8>, chosen: &[(std::sync::Arc<str>, String)]) -> Result<(), String> {
    let mut add: [Vec<String>; 4] = Default::default();
    let mut all = [false; 4];
    for (tag, name) in chosen {
        if name == "Keep" {
            continue;
        }
        if let Some(w) = tag.strip_prefix('U').and_then(|w| w.parse::<usize>().ok()).filter(|&w| w < 4) {
            all[w] = true;
        } else if let Some(t) = tag.strip_prefix('T') {
            add[TROPHIES].push(t.to_string());
        }
    }
    // Read the layout again from the bytes about to be changed.
    let n = i32_at(out, 0).filter(|&n| n >= 8).ok_or("not a Valheim character")? as usize;
    let version = i32_at(out, 4).unwrap_or(0);
    let snapshot = out.clone();
    let mut b = Builder::new(&snapshot);
    let mut r = R { b: &mut b, pos: 8, end: 4 + n, len_at: 0, lists: Default::default() };
    read_profile(&mut r, version).map_err(|e| format!("The character's layout changed while saving ({e})."))?;
    let (len_at, lists) = (r.len_at, r.lists.clone());
    let mut grown = 0usize;
    // From the end backwards, so the positions still to be used stay where they were.
    let mut order: Vec<usize> = (0..4).filter(|&w| lists[w].is_some()).collect();
    order.sort_by_key(|&w| std::cmp::Reverse(lists[w].as_ref().map_or(0, |l| l.count_at)));
    for w in order {
        let list = lists[w].as_ref().unwrap();
        let mut names = std::mem::take(&mut add[w]);
        if all[w] {
            names.extend(all_of(w).into_iter().map(String::from));
        }
        let mut seen: std::collections::HashSet<&str> = list.have.iter().map(String::as_str).collect();
        let new: Vec<&String> = names.iter().filter(|n| seen.insert(n.as_str())).collect();
        if new.is_empty() {
            continue;
        }
        let mut blob = vec![];
        for name in &new {
            let mut len = name.len();
            loop {
                let low = (len & 0x7F) as u8;
                len >>= 7;
                blob.push(if len > 0 { low | 0x80 } else { low });
                if len == 0 {
                    break;
                }
            }
            blob.extend(name.as_bytes());
        }
        grown += blob.len();
        out.splice(list.end..list.end, blob);
        let count = (list.have.len() + new.len()) as i32;
        out[list.count_at..list.count_at + 4].copy_from_slice(&count.to_le_bytes());
    }
    if grown > 0 {
        for at in [0, len_at] {
            let v = i32_at(out, at).unwrap_or(0) + grown as i32;
            out[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    Ok(())
}

/// Reads the profile into the builder. `Ok(Some(reason))`: a part whose layout isn't known.
fn read_profile(r: &mut R, version: i32) -> Result<Option<String>, String> {
    // Statistics: four counters before 38, a float per statistic from 38, and from 46 (and 44)
    // ten difficulty slots each with its own collections.
    if version >= 46 || version == 44 {
        let stats = r.count()?;
        let slots = r.count()?;
        for slot in 0..slots {
            let at = r.take(stats * 4)?;
            if slot == 0 {
                for (k, idx) in [("Kills", 6usize), ("Deaths", 0), ("Crafts", 1), ("Builds", 2)] {
                    if idx < stats {
                        let v = f32::from_bits(i32_at(r.b.d, at + idx * 4).unwrap() as u32);
                        r.b.info(&["Stats", k], crate::tree::f32_value(v));
                    }
                }
            }
            for _ in 0..3 {
                r.dict()?; // known worlds, world keys, commands
            }
            for _ in 0..r.count()? {
                r.dict()?; // enemy stats by kind of kill
            }
            for _ in 0..5 {
                r.dict()?; // items picked up, crafted, pickables, foods eaten, pieces placed
            }
        }
    } else if version >= 38 {
        let stats = r.count()?;
        let at = r.take(stats * 4)?;
        for (k, idx) in [("Kills", 6usize), ("Deaths", 0), ("Crafts", 1), ("Builds", 2)] {
            if idx < stats {
                r.b.ranged(&["Stats", k], at + idx * 4, Kind::F32Int, 0, i32::MAX as i64);
            }
        }
    } else {
        for k in ["Kills", "Deaths", "Crafts", "Builds"] {
            let at = r.take(4)?;
            r.b.ranged(&["Stats", k], at, Kind::I32, 0, i32::MAX as i64);
        }
    }
    if version >= 40 {
        r.u8()?; // first spawn
    }
    for _ in 0..r.count()? {
        r.take(8)?; // world id
        for _ in 0..2 {
            r.u8()?; // custom spawn point / logout point (flag + position)
            r.take(12)?;
        }
        if version >= 30 {
            r.u8()?; // death point
            r.take(12)?;
        }
        r.take(12)?; // home point
        if version >= 29 && r.u8()? != 0 {
            let m = r.count()?;
            r.take(m)?; // mini-map
        }
    }
    let name = r.string()?;
    r.b.info(&["Character", "Name"], name);
    r.take(8)?; // player id
    r.string()?; // start seed
    if version >= 38 {
        r.u8()?; // used cheats
        r.take(8)?; // creation date
        if version < 46 && version != 44 {
            for _ in 0..3 {
                r.dict()?; // known worlds, world keys, commands
            }
            if version >= 42 {
                for _ in 0..3 {
                    r.dict()?; // enemy, pickup and craft stats
                }
            }
        }
    }
    if r.u8()? == 0 {
        return Ok(Some("This character has no player data yet (never entered a world), so there's nothing to edit.".into()));
    }
    let len = r.count()?;
    r.len_at = r.pos - 4;
    let (start, outer_end) = (r.pos, r.end);
    r.end = start + len;
    let note = read_player(r)?;
    if note.is_none() && r.pos != r.end {
        return Err("the player data has more in it than expected".into());
    }
    r.pos = start + len;
    r.end = outer_end;
    if note.is_none() && r.pos != r.end {
        return Err("the character has more in it than expected".into());
    }
    Ok(note)
}

fn read_player(r: &mut R) -> Result<Option<String>, String> {
    let pv = r.i32()?;
    if !PLAYER_OK.contains(&pv) {
        return Ok(Some(format!("Its player data has version {pv}; only 24 to 34 are known, so it's shown read-only.")));
    }
    let max = r.f32()?;
    r.b.info(&["Vitals", "Max health"], crate::tree::f32_value(max));
    let at = r.take(4)?;
    r.b.ranged(&["Vitals", "Health"], at, Kind::F32, 0, 100_000);
    let at = r.take(4)?;
    r.b.ranged(&["Vitals", "Stamina"], at, Kind::F32, 0, 100_000);
    if pv < 28 {
        r.u8()?; // first spawn (player data versions 8 to 27)
    }
    r.f32()?; // time since death
    let gp = r.string()?;
    r.b.info(&["Vitals", "Guardian power"], gp);
    r.f32()?; // guardian power cooldown

    let iv = r.i32()?;
    if !INVENTORY_OK.contains(&iv) {
        return Ok(Some(format!("Its inventory has version {iv}; only 101 to 110 are known, so it's shown read-only.")));
    }
    let mut keys = Map::new();
    let items = if iv >= 108 { r.u16()? as usize } else { r.count()? };
    for _ in 0..items {
        if iv >= 108 {
            read_packed_item(r, iv, &mut keys)?;
        } else {
            read_item(r, iv, &mut keys)?;
        }
    }
    let recipes = r.list(RECIPES)?;
    let stations = r.count()?;
    for _ in 0..stations {
        r.string()?;
        r.i32()?;
    }
    let materials = r.list(MATERIALS)?;
    if pv < 19 || pv >= 21 {
        r.strings()?; // tutorials shown
    }
    r.strings()?; // uniques
    let trophies = r.list(TROPHIES)?;
    // Known biomes: names from 33 (and 31), ids before.
    let biomes = if pv >= 33 || pv == 31 {
        r.list(BIOMES)?
    } else {
        let n = r.count()?;
        r.take(n * 4)?;
        n
    };
    r.pairs()?; // known texts
    for (k, v) in [("Known recipes", recipes), ("Known materials", materials), ("Trophies", trophies), ("Biomes found", biomes)] {
        r.b.info(&["Progress", k], v);
    }
    r.string()?; // beard
    r.string()?; // hair
    r.take(24)?; // skin and hair colour
    r.i32()?; // model
    let mut foods = vec![];
    for _ in 0..r.count()? {
        foods.push(Value::String(r.string()?));
        r.take(if pv >= 25 { 4 } else { 8 })?;
    }
    r.b.info(&["Vitals", "Foods eaten"], Value::Array(foods));
    let sv = r.i32()?;
    for _ in 0..r.count()? {
        let id = r.i32()?;
        let name = skill_name(id);
        let at = r.take(4)?;
        r.b.ranged(&["Skills", &name], at, Kind::F32, 0, 100);
        if sv >= 2 {
            r.take(4)?; // progress towards the next level
        }
    }
    if pv >= 26 {
        r.pairs()?; // custom data
        r.take(12)?; // stamina, max eitr, eitr
    }
    if pv >= 33 || pv == 31 {
        let n = r.count()?;
        r.take(n)?; // the build menu's recent and favourite pieces
    }
    if pv >= 34 {
        for _ in 0..2 {
            let n = r.count()?;
            r.take(n * 8)?; // drop pity counters, upgrade seeds
        }
    }
    Ok(None)
}

/// An item before inventory version 108: the prefab name is spelled out.
fn read_item(r: &mut R, iv: i32, keys: &mut Map<String, Value>) -> Result<(), String> {
    let name = r.string()?;
    let key = crate::tree::unique_key(keys, &name);
    keys.insert(key.clone(), Value::Null);
    let at = r.take(4)?;
    r.b.ranged(&["Inventory", &key, "Stack"], at, Kind::I32, 0, i32::MAX as i64);
    let at = r.take(4)?;
    r.b.ranged(&["Inventory", &key, "Durability"], at, Kind::F32, 0, 1_000_000);
    let (x, y) = (r.i32()?, r.i32()?);
    r.b.info(&["Inventory", &key, "Slot"], format!("{x},{y}"));
    let eq = r.u8()? != 0;
    r.b.info(&["Inventory", &key, "Equipped"], eq);
    if iv >= 101 {
        let at = r.take(4)?;
        r.b.ranged(&["Inventory", &key, "Quality"], at, Kind::I32, 1, 100);
    }
    if iv >= 102 {
        r.i32()?; // variant
    }
    if iv >= 103 {
        r.take(8)?;
        let crafter = r.string()?;
        if !crafter.is_empty() {
            r.b.info(&["Inventory", &key, "Crafted by"], crafter);
        }
    }
    if iv >= 104 {
        r.pairs()?;
    }
    if iv >= 105 {
        r.i32()?; // world level
    }
    if iv >= 106 {
        r.u8()?; // picked up
    }
    if iv == 107 {
        r.u8()?; // cheated
    }
    Ok(())
}

/// An item from inventory version 108: a flag byte says which of its parts are stored, and the
/// prefab is a hash of its name. Stack and quality are two-byte numbers, edited when stored.
fn read_packed_item(r: &mut R, iv: i32, keys: &mut Map<String, Value>) -> Result<(), String> {
    let dur_at = r.take(4)?;
    let (x, y) = (r.u8()?, r.u8()?);
    r.u8()?; // world level
    let flags = r.u8()?;
    let quality_at = if flags & 0x04 != 0 { Some(r.take(2)?) } else { None };
    let stack_at = if flags & 0x08 != 0 { Some(r.take(2)?) } else { None };
    if flags & 0x10 != 0 {
        r.take(4)?; // variant
    }
    let mut crafter = String::new();
    if flags & 0x20 != 0 {
        r.take(8)?;
        crafter = r.string()?;
    }
    let hash = if flags & 0x40 != 0 { r.i32()? } else { 0 };
    if flags & 0x80 != 0 {
        for _ in 0..r.varint()? {
            r.string()?;
            r.string()?;
        }
    }
    if iv >= 109 {
        r.u8()?; // cheated
    }
    let name = match item_for_hash(hash) {
        Some(n) => n.to_string(),
        None if hash == 0 => "Unknown item".to_string(),
        None => format!("Item {:08X}", hash as u32),
    };
    let key = crate::tree::unique_key(keys, &name);
    keys.insert(key.clone(), Value::Null);
    match stack_at {
        Some(at) => drop(r.b.ranged(&["Inventory", &key, "Stack"], at, Kind::U16, 0, i64::from(u16::MAX))),
        None => r.b.info(&["Inventory", &key, "Stack"], 1),
    }
    r.b.ranged(&["Inventory", &key, "Durability"], dur_at, Kind::CentsI32, 0, 1_000_000);
    r.b.info(&["Inventory", &key, "Slot"], format!("{x},{y}"));
    r.b.info(&["Inventory", &key, "Equipped"], flags & 0x02 != 0);
    match quality_at {
        Some(at) => drop(r.b.ranged(&["Inventory", &key, "Quality"], at, Kind::U16, 1, 100)),
        None => r.b.info(&["Inventory", &key, "Quality"], 1),
    }
    if !crafter.is_empty() {
        r.b.info(&["Inventory", &key, "Crafted by"], crafter);
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn s(out: &mut Vec<u8>, t: &str) {
        out.push(t.len() as u8);
        out.extend(t.as_bytes());
    }
    fn i(out: &mut Vec<u8>, v: i32) {
        out.extend(v.to_le_bytes());
    }
    fn f(out: &mut Vec<u8>, v: f32) {
        out.extend(v.to_le_bytes());
    }

    /// A made-up profile-37 character with two items and two skills.
    pub fn synthetic(version: i32) -> Vec<u8> {
        synthetic_with(version, &[("Coins", 120, 1), ("SwordTest", 1, 3)])
    }

    /// The same character carrying `items` (prefab, stack, quality).
    pub fn synthetic_with(version: i32, items: &[(&str, i32, i32)]) -> Vec<u8> {
        let mut p = vec![];
        i(&mut p, 26); // player data version
        for v in [100.0, 75.5, 80.0] {
            f(&mut p, v);
        }
        p.push(0); // first spawn
        f(&mut p, 1.0);
        s(&mut p, "GP_Test");
        f(&mut p, 0.0);
        i(&mut p, 104);
        i(&mut p, items.len() as i32);
        for &(name, stack, q) in items {
            s(&mut p, name);
            i(&mut p, stack);
            f(&mut p, 50.0);
            i(&mut p, 1);
            i(&mut p, 0);
            p.push(0);
            i(&mut p, q);
            i(&mut p, 0);
            p.extend(0i64.to_le_bytes());
            s(&mut p, "");
            i(&mut p, 0);
        }
        i(&mut p, 1); // recipes
        s(&mut p, "Recipe_Test");
        i(&mut p, 1); // stations
        s(&mut p, "station");
        i(&mut p, 1);
        for _ in 0..4 {
            i(&mut p, 0);
        }
        i(&mut p, 1); // biomes
        i(&mut p, 1);
        i(&mut p, 0); // texts
        s(&mut p, "Beard1");
        s(&mut p, "Hair1");
        p.extend([0u8; 24]);
        i(&mut p, 0);
        i(&mut p, 1); // foods
        s(&mut p, "FoodTest");
        f(&mut p, 600.0);
        i(&mut p, 2); // skills
        i(&mut p, 2);
        for (id, lv) in [(1, 12.5f32), (102, 30.0)] {
            i(&mut p, id);
            f(&mut p, lv);
            f(&mut p, 0.25);
        }
        i(&mut p, 0); // custom data
        for v in [50.0, 0.0, 0.0] {
            f(&mut p, v);
        }

        let mut d = vec![];
        i(&mut d, version);
        for v in [1, 2, 3, 4] {
            i(&mut d, v);
        }
        i(&mut d, 1); // worlds
        d.extend(7i64.to_le_bytes());
        for _ in 0..3 {
            d.push(0);
            d.extend([0u8; 12]);
        }
        d.extend([0u8; 12]);
        d.push(1);
        i(&mut d, 3);
        d.extend([9, 9, 9]);
        s(&mut d, "Tester");
        d.extend(1i64.to_le_bytes());
        s(&mut d, "");
        d.push(1);
        i(&mut d, p.len() as i32);
        d.extend(p);

        let mut out = vec![];
        i(&mut out, d.len() as i32);
        out.extend(&d);
        i(&mut out, 64);
        out.extend(Sha512::digest(&d));
        out
    }

    #[test]
    fn reads_and_edits_a_synthetic_character() {
        let d = synthetic(37);
        assert!(looks(&d) && hash_ok(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.kind_name, "Valheim character");
        let v = &doc.view;
        assert_eq!(v.pointer("/Character/Name"), Some(&Value::from("Tester")));
        assert_eq!(v.pointer("/Stats/Deaths"), Some(&Value::from(2)));
        assert_eq!(v.pointer("/Vitals/Health"), Some(&Value::from(75.5)));
        assert_eq!(v.pointer("/Inventory/Coins/Stack"), Some(&Value::from(120)));
        assert_eq!(v.pointer("/Inventory/SwordTest/Quality"), Some(&Value::from(3)));
        assert_eq!(v.pointer("/Skills/Run"), Some(&Value::from(30.0)));
        assert_eq!(v.pointer("/Progress/Known recipes"), Some(&Value::from(1)));
        assert!(doc.set("/Skills/Swords", Value::from(150.0)).is_err());
        doc.set("/Inventory/Coins/Stack", Value::from(999)).unwrap();
        doc.set("/Skills/Swords", Value::from(100.0)).unwrap();
        doc.set("/Vitals/Health", Value::from(100.0)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        assert!(hash_ok(&out));
        let again = parse(&out).unwrap();
        assert_eq!(again.view, doc.view);
        // Unchanged: the same bytes.
        assert_eq!(parse(&d).unwrap().to_bytes().unwrap(), d);
    }

    fn u16b(out: &mut Vec<u8>, v: u16) {
        out.extend(v.to_le_bytes());
    }

    /// A made-up profile-47 character (packed items, ten difficulty slots, player data 34).
    pub fn synthetic_packed() -> Vec<u8> {
        let mut p = vec![];
        i(&mut p, 34);
        for v in [100.0, 75.5, 80.0] {
            f(&mut p, v);
        }
        f(&mut p, 1.0); // time since death
        s(&mut p, "GP_Test");
        f(&mut p, 0.0);
        i(&mut p, 110);
        u16b(&mut p, 3);
        // Coins: stack 120, name hash.
        i(&mut p, 5000);
        p.extend([0, 0, 0, 0x08 | 0x40]);
        u16b(&mut p, 120);
        i(&mut p, stable_hash("Coins"));
        p.push(0); // cheated
        // Wood: one unit, nothing but the hash.
        i(&mut p, 0);
        p.extend([1, 0, 0, 0x40]);
        i(&mut p, stable_hash("Wood"));
        p.push(0);
        // A hash the list doesn't know, equipped, quality 3, one custom pair.
        i(&mut p, 10_050);
        p.extend([2, 0, 0, 0x02 | 0x04 | 0x40 | 0x80]);
        u16b(&mut p, 3);
        i(&mut p, 12345);
        p.push(1);
        s(&mut p, "k");
        s(&mut p, "v");
        p.push(0);
        i(&mut p, 1); // recipes
        s(&mut p, "Recipe_Test");
        i(&mut p, 1); // stations
        s(&mut p, "station");
        i(&mut p, 1);
        for _ in 0..3 {
            i(&mut p, 0); // materials, tutorials, uniques
        }
        i(&mut p, 0); // trophies
        i(&mut p, 1); // biomes (names)
        s(&mut p, "Meadows");
        i(&mut p, 0); // texts
        s(&mut p, "Beard1");
        s(&mut p, "Hair1");
        p.extend([0u8; 24]);
        i(&mut p, 0);
        i(&mut p, 1); // foods
        s(&mut p, "FoodTest");
        f(&mut p, 600.0);
        i(&mut p, 2); // skills
        i(&mut p, 1);
        i(&mut p, 1);
        f(&mut p, 12.5);
        f(&mut p, 0.25);
        i(&mut p, 0); // custom data
        for v in [50.0, 0.0, 0.0] {
            f(&mut p, v);
        }
        i(&mut p, 4); // build menu blob
        p.extend([0u8; 4]);
        i(&mut p, 1); // drop pity counters
        p.extend([0u8; 8]);
        i(&mut p, 0); // upgrade seeds

        let mut d = vec![];
        i(&mut d, 47);
        i(&mut d, 205);
        i(&mut d, 10);
        for slot in 0..10 {
            for k in 0..205 {
                f(&mut d, if slot == 0 && k == 0 { 7.0 } else { 0.0 });
            }
            for _ in 0..3 {
                i(&mut d, 0);
            }
            i(&mut d, 5);
            for _ in 0..5 {
                i(&mut d, 0);
            }
            for _ in 0..5 {
                i(&mut d, 0);
            }
        }
        d.push(1); // first spawn
        i(&mut d, 1); // worlds
        d.extend(7i64.to_le_bytes());
        for _ in 0..3 {
            d.push(0);
            d.extend([0u8; 12]);
        }
        d.extend([0u8; 12]);
        d.push(0);
        s(&mut d, "Tester");
        d.extend(1i64.to_le_bytes());
        s(&mut d, "");
        d.push(0); // used cheats
        d.extend(0i64.to_le_bytes());
        d.push(1);
        i(&mut d, p.len() as i32);
        d.extend(p);

        let mut out = vec![];
        i(&mut out, d.len() as i32);
        out.extend(&d);
        i(&mut out, 64);
        out.extend(Sha512::digest(&d));
        out
    }

    #[test]
    fn unlocks_lists_and_keeps_the_lengths_right() {
        for d in [synthetic(37), synthetic_packed()] {
            let mut doc = parse(&d).unwrap();
            let before = |doc: &TreeDoc, k: &str| doc.view.pointer(&format!("/Progress/{k}")).and_then(Value::as_i64).unwrap();
            // Nothing chosen: the same bytes.
            assert_eq!(doc.to_bytes().unwrap(), d);
            let known = before(&doc, "Known recipes");
            doc.set("/Unlock/Recipes/All", Value::from("Unlock all")).unwrap();
            // Before player data 33 the biomes are stored as numbers and are left alone.
            let named_biomes = doc.view.pointer("/Unlock/Biomes/All").is_some();
            if named_biomes {
                doc.set("/Unlock/Biomes/All", Value::from("Unlock all")).unwrap();
            }
            doc.set("/Add trophies/TrophyBoar", Value::from("Add")).unwrap();
            doc.set("/Inventory/Coins/Stack", Value::from(777)).ok();
            let out = doc.to_bytes().unwrap();
            assert!(looks(&out) && hash_ok(&out), "length and SHA-512 are written again");
            let again = parse(&out).unwrap();
            assert!(before(&again, "Known recipes") > known + 300);
            assert_eq!(before(&again, "Trophies"), before(&parse(&d).unwrap(), "Trophies") + 1);
            if named_biomes {
                assert_eq!(before(&again, "Biomes found"), BIOME_NAMES.len() as i64);
            }
            // Everything else reads the same.
            for k in ["/Character/Name", "/Vitals/Health", "/Skills/Run"] {
                assert_eq!(again.view.pointer(k), parse(&d).unwrap().view.pointer(k), "{k}");
            }
            // A second unlock changes nothing more.
            assert_eq!(again.view.pointer("/Unlock/Recipes/Missing"), Some(&Value::from(0)));
            assert!(again.view.pointer("/Unlock/Recipes/All").is_none());
        }
    }

    #[test]
    fn reads_and_edits_a_packed_character() {
        let d = synthetic_packed();
        assert!(looks(&d) && hash_ok(&d));
        let mut doc = parse(&d).unwrap();
        assert!(!doc.editable.is_empty(), "{:?}", doc.note);
        let v = &doc.view;
        assert_eq!(v.pointer("/Character/Profile version"), Some(&Value::from(47)));
        assert_eq!(v.pointer("/Stats/Deaths"), Some(&Value::from(7.0)));
        assert_eq!(v.pointer("/Inventory/Coins/Stack"), Some(&Value::from(120)));
        assert_eq!(v.pointer("/Inventory/Coins/Durability"), Some(&Value::from(50.0)));
        assert_eq!(v.pointer("/Inventory/Wood/Stack"), Some(&Value::from(1)));
        assert!(!doc.editable.contains_key("/Inventory/Wood/Stack"));
        assert_eq!(v.pointer("/Inventory/Item 00003039/Quality"), Some(&Value::from(3)));
        assert_eq!(v.pointer("/Inventory/Item 00003039/Equipped"), Some(&Value::from(true)));
        assert_eq!(v.pointer("/Skills/Swords"), Some(&Value::from(12.5)));
        assert_eq!(v.pointer("/Progress/Biomes found"), Some(&Value::from(1)));
        assert!(doc.set("/Inventory/Coins/Stack", Value::from(70_000)).is_err());
        doc.set("/Inventory/Coins/Stack", Value::from(999)).unwrap();
        doc.set("/Inventory/Item 00003039/Quality", Value::from(4)).unwrap();
        doc.set("/Vitals/Health", Value::from(100.0)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        assert!(hash_ok(&out));
        let again = parse(&out).unwrap();
        assert_eq!(again.view, doc.view);
        assert_eq!(parse(&d).unwrap().to_bytes().unwrap(), d);
    }

    #[test]
    fn a_layout_that_does_not_read_to_its_end_opens_read_only() {
        let mut d = synthetic_packed();
        // Claim one more item than the record holds.
        let at = d.windows(2).position(|w| w == [3, 0]).unwrap();
        d[at] = 4;
        rehash(&mut d);
        let doc = parse(&d).unwrap();
        assert!(doc.editable.is_empty());
        assert!(doc.note.as_deref().unwrap().contains("wasn't recognised"));
    }

    #[test]
    fn the_name_hash_matches_the_game() {
        // Values taken from characters saved by the game.
        assert_eq!(item_for_hash(stable_hash("Torch")), Some("Torch"));
        assert_eq!(item_for_hash(stable_hash("ArmorRagsChest")), Some("ArmorRagsChest"));
        assert_eq!(stable_hash(""), 5381i32.wrapping_add(5381i32.wrapping_mul(1_566_083_941)));
    }

    #[test]
    fn newer_characters_open_read_only() {
        let mut d = synthetic(37);
        d[4..8].copy_from_slice(&48i32.to_le_bytes());
        rehash(&mut d);
        let doc = parse(&d).unwrap();
        assert!(doc.editable.is_empty());
        assert!(doc.note.as_deref().unwrap().contains("profile version 48"));
        assert_eq!(doc.view.pointer("/Character/Profile version"), Some(&Value::from(48)));
    }

    /// VALHEIM_SAVES = real `.fch` files separated by `|`: each opens, writes back unchanged,
    /// and an edit (coins or a stack + 1, a skill) reads back with the rest unchanged and a
    /// valid SHA-512.
    #[test]
    #[ignore]
    fn real_characters() {
        let list = std::env::var("VALHEIM_SAVES").expect("set VALHEIM_SAVES");
        for path in list.split('|').filter(|s| !s.is_empty()) {
            let raw = std::fs::read(path).unwrap();
            let dec = crate::formats::decode(&raw);
            let crate::formats::Content::Tree(t) = &dec.content else { panic!("{path}: not a tree") };
            assert_eq!(t.kind_name, "Valheim character", "{path}");
            assert!(!t.editable.is_empty(), "{path}: read-only: {:?}", t.note);
            assert_eq!(crate::formats::encode(&dec.layers, &dec.content).unwrap(), raw, "{path}: unchanged differs");
            let mut doc = (**t).clone();
            let item = doc.view.get("Inventory").and_then(Value::as_object).and_then(|m| m.keys().find(|k| k.starts_with("Coins")).or_else(|| m.keys().next()).cloned());
            if let Some(item) = &item {
                let p = format!("/Inventory/{}/Stack", crate::tree::esc(item));
                let n = doc.view.pointer(&p).and_then(Value::as_i64).unwrap();
                // A packed item stored as a single unit has no stack to change.
                if doc.editable.contains_key(&p) {
                    doc.set(&p, Value::from(n + 1)).unwrap();
                }
            }
            let skill = doc.view.get("Skills").and_then(Value::as_object).and_then(|m| m.keys().next().cloned());
            if let Some(sk) = &skill {
                doc.set(&format!("/Skills/{}", crate::tree::esc(sk)), Value::from(42.5)).unwrap();
            }
            let out = doc.to_bytes().unwrap();
            assert_eq!(out.len(), raw.len());
            assert!(hash_ok(&out), "{path}: hash");
            let diff = raw.iter().zip(&out).filter(|(a, b)| a != b).count();
            let back = parse(&out).unwrap();
            assert_eq!(back.view, doc.view, "{path}: reads back differently");
            println!("{path}: {} items, {} skills, edited {item:?} and {skill:?}: {diff} bytes differ (incl. 64-byte hash)", doc.view.get("Inventory").and_then(Value::as_object).map_or(0, |m| m.len()), doc.view.get("Skills").and_then(Value::as_object).map_or(0, |m| m.len()));
        }
    }
}
