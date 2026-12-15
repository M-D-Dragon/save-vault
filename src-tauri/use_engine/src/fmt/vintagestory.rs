//! Vintage Story worlds (`<name>.vcdbs`): an SQLite file whose `playerdata` table holds one
//! record per player. A record is a protobuf message (user id, the inventories, the entity's
//! attribute tree) in which the inventories and the entity are the game's own tagged attribute
//! trees. The item and block names come from the `ItemIDs` and `BlockIDs` lists in `gamedata`.
//!
//! The layout follows the public notes of Rethunk-Tech/go-vintagestory (MIT) and was checked on
//! a public world. Only fixed-size values are edited, in place: the health and food floats and
//! the stack sizes. A container with a value of an unknown type is left out, never guessed at.

use super::fields::{Builder, Checksum, Kind};
use super::sqlite::Temp;
use crate::tree::TreeDoc;
use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;

pub const KIND: &str = "Vintage Story world";

/// One protobuf field: its number and, for a length-delimited one, the payload's range.
struct Pb {
    field: u32,
    start: usize,
    end: usize,
    value: u64,
}

fn varint(d: &[u8], at: &mut usize) -> Option<u64> {
    let (mut r, mut shift) = (0u64, 0u32);
    loop {
        let b = *d.get(*at)?;
        *at += 1;
        if shift > 63 {
            return None;
        }
        r |= u64::from(b & 0x7f) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            return Some(r);
        }
    }
}

/// The fields of one protobuf message (offsets are into `d`).
fn pb(d: &[u8], from: usize, to: usize) -> Option<Vec<Pb>> {
    let mut out = Vec::new();
    let mut at = from;
    while at < to {
        let tag = varint(d, &mut at)?;
        let field = (tag >> 3) as u32;
        match tag & 7 {
            0 => {
                let value = varint(d, &mut at)?;
                out.push(Pb { field, start: at, end: at, value });
            }
            1 | 5 => {
                let n = if tag & 7 == 1 { 8 } else { 4 };
                out.push(Pb { field, start: at, end: at + n, value: 0 });
                at += n;
            }
            2 => {
                let n = varint(d, &mut at)? as usize;
                let end = at.checked_add(n).filter(|e| *e <= to)?;
                out.push(Pb { field, start: at, end, value: 0 });
                at = end;
            }
            _ => return None,
        }
    }
    (at == to).then_some(out)
}

/// An item stack found in an inventory: where its count is kept and what it is.
struct Stack {
    path: Vec<String>,
    class: i32,
    id: i32,
    count_at: usize,
}

fn i32_at(d: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn text(d: &[u8], at: &mut usize) -> Option<String> {
    let n = varint(d, at)? as usize;
    let s = d.get(*at..at.checked_add(n)?)?;
    *at += n;
    String::from_utf8(s.to_vec()).ok()
}

/// Walks one attribute tree (to its closing zero byte), recording every stack.
fn tree(d: &[u8], at: &mut usize, path: &mut Vec<String>, out: &mut Vec<Stack>, depth: usize) -> Option<()> {
    if depth > 12 {
        return None;
    }
    loop {
        let t = *d.get(*at)?;
        *at += 1;
        if t == 0 {
            return Some(());
        }
        let key = text(d, at)?;
        match t {
            1 | 4 => *at += 4,
            2 | 3 => *at += 8,
            9 => *at += 1,
            5 => {
                text(d, at)?;
            }
            6 => {
                path.push(key);
                tree(d, at, path, out, depth + 1)?;
                path.pop();
            }
            7 => match *d.get(*at)? {
                1 => *at += 1,
                0 => {
                    let class = i32_at(d, *at + 1)?;
                    let id = i32_at(d, *at + 5)?;
                    let count_at = *at + 9;
                    i32_at(d, count_at)?;
                    *at += 13;
                    path.push(key);
                    out.push(Stack { path: path.clone(), class, id, count_at });
                    tree(d, at, path, out, depth + 1)?;
                    path.pop();
                }
                _ => return None,
            },
            8 | 12 => {
                let n = i32_at(d, *at)?;
                let size = if t == 8 { 1 } else { 4 };
                *at = at.checked_add(4)?.checked_add(usize::try_from(n).ok()?.checked_mul(size)?)?;
            }
            _ => return None,
        }
        if *at > d.len() {
            return None;
        }
    }
}

/// The stacks of one inventory blob, or nothing when its layout is not understood.
fn stacks(d: &[u8], from: usize, to: usize) -> Option<Vec<Stack>> {
    let mut at = from;
    let mut out = Vec::new();
    tree(&d[..to], &mut at, &mut Vec::new(), &mut out, 0)?;
    (at == to).then_some(out)
}

/// The floats of the group `name` of the entity's attributes: (key, offset of the value).
fn group(d: &[u8], from: usize, to: usize, name: &str) -> Option<Vec<(String, usize)>> {
    let mut pat = vec![6u8, name.len() as u8];
    pat.extend(name.as_bytes());
    let found = d.get(from..to)?.windows(pat.len()).position(|w| w == pat.as_slice())?;
    let mut at = from + found + pat.len();
    let mut out = Vec::new();
    while *d.get(at)? == 4 {
        at += 1;
        let key = text(d, &mut at)?;
        out.push((key, at));
        at += 4;
        if at > to {
            return None;
        }
    }
    (*d.get(at)? == 0).then_some(out)
}

struct Row {
    id: i64,
    uid: String,
    data: Vec<u8>,
}

struct World {
    rows: Vec<Row>,
    game: Vec<u8>,
}

fn load(d: &[u8]) -> Option<World> {
    let tmp = Temp::new(d).ok()?;
    let conn = Connection::open_with_flags(&tmp.0, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let rows = {
        let mut st = conn.prepare("SELECT playerid, playeruid, data FROM playerdata ORDER BY playerid").ok()?;
        let r = st.query_map([], |r| Ok(Row { id: r.get(0)?, uid: r.get::<_, String>(1).unwrap_or_default(), data: r.get(2)? })).ok()?.collect::<Result<Vec<_>, _>>().ok()?;
        r
    };
    let game: Vec<u8> = conn.query_row("SELECT data FROM gamedata LIMIT 1", [], |r| r.get(0)).ok()?;
    drop(conn);
    Some(World { rows, game })
}

pub fn looks(d: &[u8]) -> bool {
    let head = &d[..d.len().min(1 << 16)];
    d.starts_with(b"SQLite format 3\0") && [&b"playerdata"[..], b"gamedata", b"mapchunk"].iter().all(|n| head.windows(n.len()).any(|w| w == *n))
}

/// Block and item names by id, from the `BlockIDs` and `ItemIDs` lists of the game data.
fn names(game: &[u8]) -> (HashMap<i32, String>, HashMap<i32, String>) {
    let (mut blocks, mut items) = (HashMap::new(), HashMap::new());
    let Some(top) = pb(game, 0, game.len()) else { return (blocks, items) };
    for e in top.iter().filter(|f| f.field == 11) {
        let Some(inner) = pb(game, e.start, e.end) else { continue };
        let key = inner.iter().find(|f| f.field == 1).and_then(|f| std::str::from_utf8(&game[f.start..f.end]).ok());
        let target = match key {
            Some("BlockIDs") => &mut blocks,
            Some("ItemIDs") => &mut items,
            _ => continue,
        };
        let Some(list) = inner.iter().find(|f| f.field == 2).and_then(|f| pb(game, f.start, f.end)) else { continue };
        for entry in list.iter().filter(|f| f.field == 1) {
            let Some(kv) = pb(game, entry.start, entry.end) else { continue };
            let id = kv.iter().find(|f| f.field == 1).map(|f| f.value as i32);
            let code = kv.iter().find(|f| f.field == 2).and_then(|f| std::str::from_utf8(&game[f.start..f.end]).ok());
            if let (Some(id), Some(code)) = (id, code) {
                target.insert(id, code.to_string());
            }
        }
    }
    (blocks, items)
}

/// Puts the edited records back: the shown bytes are every record, one after another.
fn put(outer: &[u8], inner: &[u8]) -> Vec<u8> {
    let go = || -> Option<Vec<u8>> {
        let world = load(outer)?;
        let tmp = Temp::new(outer).ok()?;
        {
            let conn = Connection::open(&tmp.0).ok()?;
            conn.execute_batch("BEGIN").ok()?;
            let mut at = 0;
            for r in &world.rows {
                let new = inner.get(at..at + r.data.len())?;
                at += r.data.len();
                if new != r.data.as_slice() {
                    let n = conn.execute("UPDATE playerdata SET data = ?1 WHERE playerid = ?2", rusqlite::params![new, r.id]).ok()?;
                    if n != 1 {
                        return None;
                    }
                }
            }
            conn.execute_batch("COMMIT").ok()?;
        }
        std::fs::read(&tmp.0).ok()
    };
    // An empty answer tells the caller the edits could not be written (never the unchanged file).
    go().unwrap_or_default()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    build(d).ok_or_else(|| "not a Vintage Story world this editor can read".to_string())
}

/// A string field of the game data (world name, game version, play style, creator).
fn game_text(game: &[u8], field: u32) -> Option<String> {
    let f = pb(game, 0, game.len())?.into_iter().find(|f| f.field == field)?;
    String::from_utf8(game[f.start..f.end].to_vec()).ok().filter(|s| !s.is_empty())
}

fn build(d: &[u8]) -> Option<TreeDoc> {
    let world = load(d).filter(|w| !w.rows.is_empty())?;
    let (blocks, items) = names(&world.game);
    let mut buf = Vec::new();
    let mut bases = Vec::new();
    for r in &world.rows {
        bases.push(buf.len());
        buf.extend(&r.data);
    }
    let mut b = Builder::new(&buf);
    b.inside(d, put);
    for (field, label) in [(13u32, "World"), (21, "Game version"), (29, "Play style"), (22, "Created by")] {
        if let Some(t) = game_text(&world.game, field) {
            b.info(&["World", label], t);
        }
    }
    b.info(&["World", "Players"], world.rows.len());
    let mut any = false;
    for (n, r) in world.rows.iter().enumerate() {
        let o = bases[n];
        let top = pb(&buf, o, o + r.data.len())?;
        // The entity's attribute tree is the largest length-delimited field after the inventories.
        let entity = top.iter().filter(|f| f.field == 3).max_by_key(|f| f.end - f.start);
        let who = if n == 0 { "Player".to_string() } else { format!("Player {}", n + 1) };
        if !r.uid.is_empty() {
            b.info(&[&who, "Account id"], r.uid.clone());
        }
        if let Some(e) = entity {
            for (grp, title, rows) in [
                ("health", "Health", &[("currenthealth", "Health", 0, 100_000), ("maxhealth", "Max health", 1, 100_000), ("basemaxhealth", "Base max health", 1, 100_000)][..]),
                (
                    "hunger",
                    "Hunger",
                    &[
                        ("currentsaturation", "Saturation", 0, 100_000),
                        ("maxsaturation", "Max saturation", 1, 100_000),
                        ("fruitLevel", "Fruit", 0, 100_000),
                        ("vegetableLevel", "Vegetables", 0, 100_000),
                        ("grainLevel", "Grain", 0, 100_000),
                        ("proteinLevel", "Protein", 0, 100_000),
                        ("dairyLevel", "Dairy", 0, 100_000),
                    ][..],
                ),
            ] {
                let Some(found) = group(&buf, e.start, e.end, grp) else { continue };
                let title = if n == 0 { title.to_string() } else { format!("{title} {}", n + 1) };
                for (key, label, lo, hi) in rows {
                    if let Some((_, at)) = found.iter().find(|(k, _)| k == key) {
                        b.ranged(&[&title, label], *at, Kind::F32, *lo, *hi)?;
                        any = true;
                    }
                }
            }
        }
        // Hotbar and backpack: the stack sizes, with the item or block names.
        for f in top.iter().filter(|f| f.field == 2) {
            let Some(inner) = pb(&buf, f.start, f.end) else { continue };
            let (Some(name), Some(blob)) = (inner.iter().find(|x| x.field == 1), inner.iter().find(|x| x.field == 2)) else { continue };
            let name = std::str::from_utf8(&buf[name.start..name.end]).unwrap_or_default();
            let title = match name.split('-').next() {
                Some("hotbar") => "Hotbar",
                Some("backpack") => "Backpack",
                _ => continue,
            };
            let Some(found) = stacks(&buf, blob.start, blob.end) else { continue };
            let title = if n == 0 { title.to_string() } else { format!("{title} {}", n + 1) };
            for s in found {
                let code = match s.class {
                    0 => blocks.get(&s.id),
                    _ => items.get(&s.id),
                };
                let item = code.cloned().unwrap_or_else(|| format!("item {}", s.id));
                // The path is slots, <slot>; a bag's contents add backpack, slots, <slot>.
                let idx = |k: &str| k.trim_start_matches("slot-").parse::<i64>().ok().map(|v| v + 1);
                let place = match s.path.as_slice() {
                    [_, a] => idx(a).map(|a| format!("slot {a}")),
                    [_, a, _, _, c] => idx(a).zip(idx(c)).map(|(a, c)| format!("bag {a} slot {c}")),
                    _ => None,
                };
                let Some(place) = place else { continue };
                let label = format!("{place}: {item}");
                if i32_at(&buf, s.count_at)? >= 1 {
                    b.ranged(&[&title, &label], s.count_at, Kind::I32, 1, 9999)?;
                    any = true;
                }
            }
        }
    }
    any.then(|| b.finish(KIND, Checksum::None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vi(mut n: u64, out: &mut Vec<u8>) {
        loop {
            let b = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }

    fn field(num: u32, payload: &[u8]) -> Vec<u8> {
        let mut o = Vec::new();
        vi(u64::from(num) << 3 | 2, &mut o);
        vi(payload.len() as u64, &mut o);
        o.extend(payload);
        o
    }

    fn key(t: u8, k: &str) -> Vec<u8> {
        let mut o = vec![t];
        vi(k.len() as u64, &mut o);
        o.extend(k.as_bytes());
        o
    }

    fn float(k: &str, v: f32) -> Vec<u8> {
        let mut o = key(4, k);
        o.extend(v.to_le_bytes());
        o
    }

    fn stack(slot: &str, class: i32, id: i32, n: i32) -> Vec<u8> {
        let mut o = key(7, slot);
        o.push(0);
        for v in [class, id, n] {
            o.extend(v.to_le_bytes());
        }
        let mut dur = key(1, "durability");
        dur.extend(50i32.to_le_bytes());
        o.extend(dur);
        o.push(0);
        o
    }

    fn id_list(name: &str, list: &[(u64, &str)]) -> Vec<u8> {
        let mut inner = Vec::new();
        for (id, code) in list {
            let mut e = vec![0x08];
            vi(*id, &mut e);
            e.push(0x12);
            vi(code.len() as u64, &mut e);
            e.extend(code.as_bytes());
            inner.extend(field(1, &e));
        }
        let mut kv = field(1, name.as_bytes());
        kv.extend(field(2, &inner));
        field(11, &kv)
    }

    fn player() -> Vec<u8> {
        let mut hot = key(1, "qslots");
        hot.extend(12i32.to_le_bytes());
        hot.extend(key(6, "slots"));
        hot.extend(stack("0", 1, 2108, 1));
        hot.extend(stack("3", 1, 1068, 57));
        hot.push(0);
        hot.push(0);
        let mut pack = key(1, "qslots");
        pack.extend(4i32.to_le_bytes());
        pack.extend(key(6, "slots"));
        let mut bag = stack("1", 1, 2314, 1);
        bag.pop();
        bag.extend(key(6, "backpack"));
        bag.extend(key(6, "slots"));
        bag.extend(key(7, "slot-0"));
        bag.push(1);
        bag.extend(stack("slot-1", 0, 12499, 6));
        bag.push(0);
        bag.push(0);
        bag.push(0);
        pack.extend(bag);
        pack.push(0);
        pack.push(0);
        let mut ent = b"\x0cEntityPlayer\x061.20.1F\xb0".to_vec();
        ent.extend(key(6, "health"));
        for (k, v) in [("basemaxhealth", 15.0f32), ("currenthealth", 19.0), ("maxhealth", 19.0)] {
            ent.extend(float(k, v));
        }
        ent.push(0);
        ent.extend(key(6, "hunger"));
        for (k, v) in [("currentsaturation", 789.0f32), ("maxsaturation", 1500.0), ("fruitLevel", 1000.0)] {
            ent.extend(float(k, v));
        }
        ent.push(0);
        let mut rec = field(1, b"uid0");
        let mut a = field(1, b"hotbar-uid0");
        a.extend(field(2, &hot));
        rec.extend(field(2, &a));
        let mut a = field(1, b"backpack-uid0");
        a.extend(field(2, &pack));
        rec.extend(field(2, &a));
        rec.extend(field(3, &ent));
        rec
    }

    /// A small world built like the game's: the three tables the reader needs, no map data.
    pub fn world() -> Vec<u8> {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!("vs_test_{}_{}.sqlite", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = std::fs::remove_file(&p);
        let mut game = field(13, b"Test World");
        game.extend(field(21, b"1.20.1"));
        game.extend(field(29, b"surviveandbuild"));
        game.extend(id_list("BlockIDs", &[(0, "air"), (12499, "ladder-rope-north")]));
        game.extend(id_list("ItemIDs", &[(1068, "stick"), (2108, "pickaxe-copper"), (2314, "gearbag")]));
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(
                "CREATE TABLE mapchunk (position integer PRIMARY KEY, data BLOB);
                 CREATE TABLE gamedata (savegameid integer PRIMARY KEY, data BLOB);
                 CREATE TABLE playerdata (playerid integer PRIMARY KEY AUTOINCREMENT, playeruid TEXT, data BLOB);",
            )
            .unwrap();
            c.execute("INSERT INTO gamedata VALUES (1, ?1)", [game]).unwrap();
            c.execute("INSERT INTO playerdata (playeruid, data) VALUES ('uid0', ?1)", [player()]).unwrap();
        }
        let d = std::fs::read(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        d
    }

    #[test]
    fn reads_health_food_and_stacks() {
        let d = world();
        assert!(looks(&d));
        let t = parse(&d).unwrap();
        assert_eq!(t.view.pointer("/World/World").unwrap(), "Test World");
        assert_eq!(t.view.pointer("/Health/Health").unwrap(), 19.0);
        assert_eq!(t.view.pointer("/Hunger/Saturation").unwrap(), 789.0);
        assert_eq!(t.view.pointer("/Hotbar/slot 1: pickaxe-copper").unwrap(), 1);
        assert_eq!(t.view.pointer("/Hotbar/slot 4: stick").unwrap(), 57);
        assert_eq!(t.view.pointer("/Backpack/bag 2 slot 2: ladder-rope-north").unwrap(), 6);
        assert_eq!(t.to_bytes().unwrap(), d);
    }

    #[test]
    fn edits_land_in_the_record_and_nothing_else_moves() {
        let d = world();
        let mut t = parse(&d).unwrap();
        t.set("/Health/Health", serde_json::json!(25.5)).unwrap();
        t.set("/Hotbar/slot 4: stick", serde_json::json!(99)).unwrap();
        assert!(t.set("/Hotbar/slot 4: stick", serde_json::json!(0)).is_err());
        let out = t.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Health/Health").unwrap(), 25.5);
        assert_eq!(back.view.pointer("/Hotbar/slot 4: stick").unwrap(), 99);
        assert_eq!(back.view.pointer("/Backpack/bag 2 slot 2: ladder-rope-north").unwrap(), 6);
        assert_eq!(back.view.pointer("/Hunger/Saturation").unwrap(), 789.0);
    }

    #[test]
    fn rejects_other_files() {
        assert!(!looks(&[0u8; 400]));
        assert!(parse(&[]).is_err());
    }

    /// A real world: `VS_WORLD=path cargo test --release --lib vintagestory_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn vintagestory_real() {
        let d = std::fs::read(std::env::var("VS_WORLD").unwrap()).unwrap();
        assert!(looks(&d));
        let t = parse(&d).unwrap();
        println!("{}", serde_json::to_string_pretty(&t.view).unwrap());
        assert_eq!(t.to_bytes().unwrap(), d);
        let mut t = t;
        t.set("/Health/Health", serde_json::json!(12.5)).unwrap();
        let out = t.to_bytes().unwrap();
        assert_eq!(parse(&out).unwrap().view.pointer("/Health/Health").unwrap(), 12.5);
    }
}
