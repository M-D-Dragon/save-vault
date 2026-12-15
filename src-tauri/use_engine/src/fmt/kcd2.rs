//! Kingdom Come: Deliverance II: the save data inside a `.whs` (the `kcd` layer unpacks it).
//!
//! The data is a u32 version, then records `[u16 id][u32 length][payload]`; most payloads are
//! records again. The part read here:
//!
//! - `01F4` (the game) → `01F7` (world state) → `20A7` text values such as `level\0<place>\0`.
//! - `01F4` → `01F8` (RPG state) → `7308` → `3529` → `1161` → `115E` souls. A soul is two
//!   16-byte GUIDs, then records: `12F9` holds the soul's name and the u64 id of the entity that
//!   plays it (the player's soul is `Dude`, with an entity; a second `Dude` without one is a copy
//!   the game keeps), `1301` → `0000` holds the inventory: a 16-byte GUID, a name, then records.
//!   Records `0001` are items: the item's own 16-byte GUID, a u32, the item kind's 16-byte GUID
//!   (Windows byte order), then records; `0000` in them is the u32 count.
//!
//! Groschen are items of kind `5ef63059-322e-4e1b-abe8-926e100c770e` (the id the first game's
//! console commands use for money). Every other stack is listed by its kind's name (`kcd2_items`)
//! under its group; counts of ammunition, herbs, food and potions and crafting materials can be
//! changed. Counts are changed in place, so nothing moves. Worked out on public saves; skills and
//! stats are stored as experience whose scale isn't known, so they aren't shown.

use super::fields::{Builder, Checksum, Kind};
use super::kcd2_items::{GROUPS, ITEMS};
use crate::tree::TreeDoc;

pub const KIND: &str = "Kingdom Come: Deliverance II save";

/// Groschen, as the GUID's bytes are stored.
const MONEY: [u8; 16] = [0x59, 0x30, 0xf6, 0x5e, 0x2e, 0x32, 0x1b, 0x4e, 0xab, 0xe8, 0x92, 0x6e, 0x10, 0x0c, 0x77, 0x0e];
const MAX_GROSCHEN: i64 = 9_999_999;
/// The most one stack may be given here; the game itself states no stack size.
const MAX_STACK: i64 = 9_999;
/// Groups whose stacks can be changed: things used up a piece at a time. Gear, documents,
/// keys and other single items keep their count.
const COUNTED: [&str; 4] = ["Ammunition", "Herbs", "Food and potions", "Crafting materials"];

pub(super) fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

pub(super) fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The records in `d[a..b]` as (id, payload start, payload end); None unless they fill it exactly.
pub(super) fn records(d: &[u8], a: usize, b: usize) -> Option<Vec<(u16, usize, usize)>> {
    let mut out = Vec::new();
    let mut p = a;
    while p < b {
        let id = u16_at(d, p)?;
        let len = u32_at(d, p + 2)? as usize;
        let end = (p + 6).checked_add(len).filter(|e| *e <= b)?;
        out.push((id, p + 6, end));
        p = end;
    }
    (p == b).then_some(out)
}

/// The records after the version, up to the end record (`01FA`); the file may end with padding.
pub(super) fn top(d: &[u8]) -> Option<Vec<(u16, usize, usize)>> {
    let mut out = Vec::new();
    let mut p = 4;
    loop {
        let id = u16_at(d, p)?;
        let len = u32_at(d, p + 2)? as usize;
        let end = (p + 6).checked_add(len).filter(|e| *e <= d.len())?;
        out.push((id, p + 6, end));
        if id == 0x01FA {
            return Some(out);
        }
        p = end;
    }
}

/// The one record `id` in `d[a..b]`.
pub(super) fn only(d: &[u8], a: usize, b: usize, id: u16) -> Option<(usize, usize)> {
    let mut found = records(d, a, b)?.into_iter().filter(|r| r.0 == id);
    let (_, s, e) = found.next()?;
    found.next().is_none().then_some((s, e))
}

pub fn looks(d: &[u8]) -> bool {
    u32_at(d, 0).is_some_and(|v| (1..0x1000).contains(&v))
        && u16_at(d, 4) == Some(0x01F5)
        && u32_at(d, 6).and_then(|n| (n as usize).checked_add(10)).is_some_and(|at| u16_at(d, at) == Some(0x01F4))
}

fn text(d: &[u8], a: usize, b: usize) -> Option<(String, usize)> {
    let end = a + d.get(a..b)?.iter().position(|c| *c == 0)?;
    Some((String::from_utf8_lossy(&d[a..end]).into_owned(), end + 1))
}

/// The place the save was made in (`level` in the world state).
fn place(d: &[u8], game: (usize, usize)) -> Option<String> {
    let (s, e) = only(d, game.0, game.1, 0x01F7)?;
    for (id, a, b) in records(d, s, e)? {
        if id == 0x20A7 {
            let (key, at) = text(d, a, b)?;
            if key == "level" {
                return Some(text(d, at, b)?.0);
            }
        }
    }
    None
}

/// The player's soul: the `Dude` soul that an entity plays.
fn player(d: &[u8], game: (usize, usize)) -> Option<(usize, usize)> {
    let (s, e) = only(d, game.0, game.1, 0x01F8)?;
    let (s, e) = only(d, s, e, 0x7308)?;
    let (s, e) = only(d, s, e, 0x3529)?;
    let (s, e) = only(d, s, e, 0x1161)?;
    let mut found = None;
    for (id, a, b) in records(d, s, e)? {
        if id != 0x115E || b < a + 32 {
            continue;
        }
        let Some(fields) = records(d, a + 32, b) else { continue };
        let plays = fields.iter().any(|&(f, x, y)| f == 0x12F9 && y >= x + 13 && d[x..x + 5] == *b"Dude\0" && d[x + 5..x + 13] != [0; 8]);
        if plays {
            if found.is_some() {
                return None;
            }
            found = Some((a + 32, b));
        }
    }
    found
}

/// An item kind's id as a number, from the GUID as it is stored (first three parts little-endian).
fn kind_id(g: &[u8]) -> u128 {
    let a = u32::from_le_bytes([g[0], g[1], g[2], g[3]]) as u128;
    let b = u16::from_le_bytes([g[4], g[5]]) as u128;
    let c = u16::from_le_bytes([g[6], g[7]]) as u128;
    let rest = g[8..16].iter().fold(0u128, |v, x| v << 8 | *x as u128);
    a << 96 | b << 80 | c << 64 | rest
}

/// The name and group of an item kind, if the list has it.
pub fn item_name(id: u128) -> Option<(&'static str, &'static str)> {
    let i = ITEMS.binary_search_by_key(&id, |e| e.0).ok()?;
    Some((ITEMS[i].1, GROUPS[ITEMS[i].2 as usize]))
}

fn guid_text(id: u128) -> String {
    let h = format!("{id:032x}");
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// One item stack other than groschen: its kind and where its count is (None: no count stored).
struct Stack {
    kind: u128,
    count: Option<usize>,
}

struct Inventory {
    items: usize,
    /// Where each groschen count is.
    groschen: Vec<usize>,
    others: Vec<Stack>,
}

fn inventory(d: &[u8], soul: (usize, usize)) -> Option<Inventory> {
    let (s, e) = only(d, soul.0, soul.1, 0x1301)?;
    let (_, a, b) = records(d, s, e)?.into_iter().find(|r| r.0 == 0)?;
    let (_, at) = text(d, a + 16, b)?;
    let mut inv = Inventory { items: 0, groschen: vec![], others: vec![] };
    for (id, x, y) in records(d, at, b)? {
        if id != 1 {
            continue;
        }
        inv.items += 1;
        if y < x + 36 {
            continue;
        }
        let count = records(d, x + 36, y).and_then(|r| r.into_iter().find(|r| r.0 == 0)).filter(|r| r.2 == r.1 + 4).map(|r| r.1);
        if d[x + 20..x + 36] == MONEY {
            inv.groschen.push(count?);
        } else {
            inv.others.push(Stack { kind: kind_id(&d[x + 20..x + 36]), count });
        }
    }
    Some(inv)
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let fail = || "not a Kingdom Come: Deliverance II save".to_string();
    if !looks(d) {
        return Err(fail());
    }
    let parts = top(d).ok_or_else(fail)?;
    let (_, s, e) = parts.into_iter().find(|r| r.0 == 0x01F4).ok_or_else(fail)?;
    let soul = player(d, (s, e)).ok_or_else(fail)?;
    let inv = inventory(d, soul).ok_or_else(fail)?;
    let mut b = Builder::new(d);
    if let Some(p) = place(d, (s, e)) {
        b.info(&["Save", "Place"], p);
    }
    b.info(&["Henry", "Items carried"], inv.items as u64);
    // Stacks keep the order they have in the file, so an edit never moves a stack to another
    // row on readback (ordering by size did, when the purse was lowered below another stack).
    let stacks = &inv.groschen;
    for (i, at) in stacks.iter().enumerate() {
        let n = format!("Stack {}", i + 1);
        let path: Vec<&str> = if i == 0 { vec!["Henry", "Groschen"] } else { vec!["Henry", "Other groschen stacks", &n] };
        b.ranged(&path, *at, Kind::U32, 0, MAX_GROSCHEN).ok_or_else(fail)?;
    }
    if stacks.is_empty() {
        b.info(&["Henry", "Groschen"], 0u64);
    }
    // Every other stack by name; the same name twice (two stacks, or two kinds the game names
    // alike) gets a number. Sorted so the list reads the same each time.
    let mut rows: Vec<(&str, String, &Stack)> = inv
        .others
        .iter()
        .map(|st| match item_name(st.kind) {
            Some((name, group)) => (group, name.to_string(), st),
            None => ("Unknown items", format!("Item {}", guid_text(st.kind)), st),
        })
        .collect();
    rows.sort_by(|a, b| (a.0, &a.1, a.2.kind).cmp(&(b.0, &b.1, b.2.kind)));
    let mut seen: std::collections::HashMap<(&str, String), usize> = std::collections::HashMap::new();
    for (group, name, st) in &rows {
        let n = seen.entry((group, name.clone())).or_insert(0);
        *n += 1;
        let label = if *n == 1 { name.clone() } else { format!("{name} ({n})") };
        let path = ["Inventory", group, label.as_str()];
        match st.count {
            Some(at) if COUNTED.contains(group) && (1..=MAX_STACK).contains(&(u32_at(d, at).unwrap_or(0) as i64)) => {
                b.ranged(&path, at, Kind::U32, 1, MAX_STACK).ok_or_else(fail)?;
            }
            Some(at) => b.info(&path, u32_at(d, at).unwrap_or(0) as u64),
            None => b.info(&path, 1u64),
        }
    }
    Ok(b.finish(KIND, Checksum::None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: u16, body: &[u8]) -> Vec<u8> {
        let mut v = id.to_le_bytes().to_vec();
        v.extend((body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        v
    }

    fn item(kind: &[u8; 16], count: u32) -> Vec<u8> {
        let mut v = vec![0x11; 16];
        v.extend(12u32.to_le_bytes());
        v.extend_from_slice(kind);
        v.extend(rec(0, &count.to_le_bytes()));
        v.extend(rec(2, &0x200u32.to_le_bytes()));
        rec(1, &v)
    }

    fn soul(name: &str, entity: u64, items: &[Vec<u8>]) -> Vec<u8> {
        let mut who = format!("{name}\0").into_bytes();
        who.extend(entity.to_le_bytes());
        who.extend([0; 4]);
        let mut inv = vec![0x22; 16];
        inv.extend(format!("{name}\0").as_bytes());
        inv.extend(rec(0, &[0x33; 26]));
        for i in items {
            inv.extend_from_slice(i);
        }
        let mut v = vec![0x44; 32];
        v.extend(rec(0x12F9, &who));
        v.extend(rec(0x12FB, &[0; 12]));
        v.extend(rec(0x1301, &rec(0, &inv)));
        rec(0x115E, &v)
    }

    fn save(souls: &[Vec<u8>]) -> Vec<u8> {
        let mut level = b"level\0kutnohorsko\0".to_vec();
        level = rec(0x20A7, &level);
        let world = rec(0x01F7, &[rec(0x20A8, b"version\0\x23\0\0\0"), level].concat());
        let list = rec(0x1161, &souls.concat());
        let rpg = rec(0x01F8, &rec(0x7308, &[rec(0x3529, &list), rec(0x3530, &[1, 2])].concat()));
        let mut d = 23u32.to_le_bytes().to_vec();
        d.extend(rec(0x01F5, b"header"));
        d.extend(rec(0x01F4, &[rec(0x01F6, &[0; 8]), world, rpg].concat()));
        d.extend(rec(0x01FA, &[]));
        d.push(0);
        d
    }

    #[test]
    fn groschen_of_the_player_are_edited_in_place() {
        let sword = [7u8; 16];
        let d = save(&[soul("Dude", 0, &[item(&MONEY, 5)]), soul("horse", 9, &[]), soul("Dude", 30583, &[item(&sword, 1), item(&MONEY, 214_493), item(&MONEY, 499)])]);
        assert!(looks(&d));
        let mut t = parse(&d).unwrap();
        assert_eq!(t.view.pointer("/Henry/Groschen").unwrap(), 214_493);
        assert_eq!(t.view.pointer("/Henry/Other groschen stacks/Stack 2").unwrap(), 499);
        assert_eq!(t.view.pointer("/Henry/Items carried").unwrap(), 3);
        assert_eq!(t.view.pointer("/Save/Place").unwrap(), "kutnohorsko");
        assert_eq!(t.to_bytes().unwrap(), d);
        t.set("/Henry/Groschen", serde_json::json!(1_000_000)).unwrap();
        assert!(t.set("/Henry/Groschen", serde_json::json!(-1)).is_err());
        assert!(t.set("/Henry/Groschen", serde_json::json!(MAX_GROSCHEN + 1)).is_err());
        let out = t.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Henry/Groschen").unwrap(), 1_000_000);
        let at = d.windows(4).position(|w| w == 214_493u32.to_le_bytes()).unwrap();
        assert_eq!(out[at..at + 4], 1_000_000u32.to_le_bytes());
        assert_eq!(out[..at], d[..at], "only the count changes");
        assert_eq!(out[at + 4..], d[at + 4..], "only the count changes");
    }

    #[test]
    fn lowering_the_purse_below_another_stack_keeps_every_row() {
        let d = save(&[soul("Dude", 30583, &[item(&MONEY, 214_493), item(&MONEY, 499)])]);
        let mut t = parse(&d).unwrap();
        t.set("/Henry/Groschen", serde_json::json!(7)).unwrap();
        let again = parse(&t.to_bytes().unwrap()).unwrap();
        assert_eq!(again.view, t.view, "the readback matches what was set");
        assert_eq!(again.view.pointer("/Henry/Groschen").unwrap(), 7);
        assert_eq!(again.view.pointer("/Henry/Other groschen stacks/Stack 2").unwrap(), 499);
    }

    /// A kind id as the save stores it.
    fn stored(id: u128) -> [u8; 16] {
        let b = id.to_be_bytes();
        let mut g = [0u8; 16];
        g[..4].copy_from_slice(&[b[3], b[2], b[1], b[0]]);
        g[4..6].copy_from_slice(&[b[5], b[4]]);
        g[6..8].copy_from_slice(&[b[7], b[6]]);
        g[8..].copy_from_slice(&b[8..]);
        g
    }

    #[test]
    fn the_money_id_reads_back() {
        assert_eq!(guid_text(kind_id(&MONEY)), "5ef63059-322e-4e1b-abe8-926e100c770e");
        assert_eq!(stored(kind_id(&MONEY)), MONEY);
    }

    #[test]
    fn the_item_list_is_sorted_and_named() {
        assert!(ITEMS.windows(2).all(|w| w[0].0 < w[1].0), "sorted, no id twice");
        assert!(ITEMS.iter().all(|e| !e.1.trim().is_empty() && (e.2 as usize) < GROUPS.len()));
        assert!(COUNTED.iter().all(|g| GROUPS.contains(g)));
    }

    #[test]
    fn stacks_are_listed_by_name_and_counted_ones_edited() {
        let herb = ITEMS.iter().find(|e| GROUPS[e.2 as usize] == "Herbs").unwrap();
        let sword = ITEMS.iter().find(|e| GROUPS[e.2 as usize] == "Melee weapons").unwrap();
        let unknown = 0x0123_4567_89ab_cdef_0123_4567_89ab_cdefu128;
        let d = save(&[soul("Dude", 1, &[item(&stored(herb.0), 12), item(&stored(herb.0), 3), item(&stored(sword.0), 1), item(&stored(unknown), 2), item(&MONEY, 50)])]);
        let mut t = parse(&d).unwrap();
        let herbs = format!("/Inventory/Herbs/{}", herb.1.replace('~', "~0").replace('/', "~1"));
        let second = format!("/Inventory/Herbs/{} (2)", herb.1.replace('~', "~0").replace('/', "~1"));
        let blade = format!("/Inventory/Melee weapons/{}", sword.1.replace('~', "~0").replace('/', "~1"));
        let mut got = [t.view.pointer(&herbs).unwrap().as_u64().unwrap(), t.view.pointer(&second).unwrap().as_u64().unwrap()];
        got.sort();
        assert_eq!(got, [3, 12]);
        assert_eq!(t.view.pointer(&blade).unwrap(), 1);
        assert!(!t.editable.contains_key(&blade), "gear keeps its count");
        assert_eq!(t.view.pointer("/Inventory/Unknown items/Item 01234567-89ab-cdef-0123-456789abcdef").unwrap(), 2);
        assert_eq!(t.view.pointer("/Henry/Items carried").unwrap(), 5);
        assert!(t.set(&herbs, serde_json::json!(0)).is_err());
        assert!(t.set(&herbs, serde_json::json!(MAX_STACK + 1)).is_err());
        t.set(&herbs, serde_json::json!(99)).unwrap();
        let out = t.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let again = parse(&out).unwrap();
        let mut got = [again.view.pointer(&herbs).unwrap().as_u64().unwrap(), again.view.pointer(&second).unwrap().as_u64().unwrap()];
        got.sort();
        assert!(got.contains(&99));
        assert_eq!(again.view.pointer("/Henry/Groschen").unwrap(), 50);
    }

    #[test]
    fn a_player_without_groschen_reads_zero() {
        let d = save(&[soul("Dude", 1, &[])]);
        let t = parse(&d).unwrap();
        assert_eq!(t.view.pointer("/Henry/Groschen").unwrap(), 0);
        assert!(!t.editable.contains_key("/Henry/Groschen"));
    }

    #[test]
    fn other_data_is_refused() {
        assert!(!looks(&[0u8; 64]));
        assert!(parse(&save(&[soul("Dude", 0, &[])])).is_err(), "no soul an entity plays");
        assert!(parse(&save(&[soul("Dude", 1, &[]), soul("Dude", 2, &[])])).is_err(), "two players");
        let mut d = save(&[soul("Dude", 1, &[])]);
        d.truncate(d.len() - 3);
        assert!(parse(&d).is_err(), "no end record");
    }

    #[test]
    fn damaged_data_never_panics() {
        let d = save(&[soul("Dude", 1, &[item(&MONEY, 7)])]);
        for n in 0..d.len() {
            let _ = parse(&d[..n]);
        }
        for i in 0..d.len() {
            for v in [0x00, 0x7F, 0xFF] {
                let mut x = d.clone();
                x[i] = v;
                let _ = parse(&x);
            }
        }
    }

    /// Public saves: `KCD2_SAMPLES=dir cargo test --release --lib kcd2_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn kcd2_real() {
        let dir = std::env::var("KCD2_SAMPLES").unwrap();
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            let file = std::fs::read(&path).unwrap();
            let (p, inner) = super::super::kcd::open(&file).unwrap();
            let mut t = parse(&inner).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let inv = t.view.pointer("/Inventory").cloned().unwrap_or_default();
            let groups: Vec<String> = inv.as_object().map(|m| m.iter().map(|(k, v)| format!("{k} {}", v.as_object().map_or(0, |o| o.len()))).collect()).unwrap_or_default();
            println!("{}: {} | {} | editable {}", path.display(), serde_json::to_string(&t.view["Henry"]).unwrap(), groups.join(", "), t.editable.len());
            if std::env::var("KCD2_DUMP").is_ok() {
                println!("{}", serde_json::to_string_pretty(&inv).unwrap());
            }
            assert_eq!(t.to_bytes().unwrap(), inner);
            // One item count edited, packed and read back.
            if let Some(ptr) = t.editable.keys().find(|k| k.starts_with("/Inventory/")).cloned() {
                let mut c = parse(&inner).unwrap();
                c.set(&ptr, serde_json::json!(77)).unwrap();
                let out = super::super::kcd::close(&p, &c.to_bytes().unwrap()).unwrap();
                let (_, back) = super::super::kcd::open(&out).unwrap();
                assert_eq!(parse(&back).unwrap().view.pointer(&ptr).unwrap(), 77, "{ptr}");
            }
            if t.editable.contains_key("/Henry/Groschen") {
                // A low value, so the purse drops below any other stack.
                t.set("/Henry/Groschen", serde_json::json!(7)).unwrap();
                let edited = t.to_bytes().unwrap();
                let out = super::super::kcd::close(&p, &edited).unwrap();
                let (_, back) = super::super::kcd::open(&out).unwrap();
                assert_eq!(parse(&back).unwrap().view, t.view, "{}", path.display());
            }
            n += 1;
        }
        assert!(n > 0);
    }
}
