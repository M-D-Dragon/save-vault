//! Fallout 3 and Fallout: New Vegas saves (`.fos`, magic `FO3SAVEGAME`).
//!
//! A header (save number, character name, level, place, play time) and a screenshot, the
//! plugin list, a table of section offsets, then the "changed forms": one record per game
//! object that differs from the master files. Nearly every field is followed by a `|` byte.
//! Three records are read here: the player's reference (form 0x14), which holds the actor
//! value arrays (experience, karma, the skills' permanent bonuses) and the inventory (bottle caps), and the player's base
//! form (0x7), which holds S.P.E.C.I.A.L.
//!
//! Everything is a fixed-size value changed in place; there is no checksum. Layout facts
//! from the NVForever project's clean-room save notes (facts only) and xEdit's save
//! definitions (facts only), checked on real Fallout 3 and New Vegas saves.

use super::bethesda::HeaderText;
use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use std::collections::HashMap;

pub const KIND: &str = "Fallout 3 / New Vegas save";
const MAGIC: &[u8] = b"FO3SAVEGAME";
const PLAYER_REF: u32 = 0x14;
const PLAYER_BASE: u32 = 0x07;
const CAPS: u32 = 0x0F;
const ACHR: u8 = 1;
const NPC: u8 = 10;
const REPU: u8 = 43;
/// New Vegas reputations (REPU forms in FalloutNV.esm) by form id. Each changed reputation
/// record holds two f32 + `|`: fame, then infamy.
const REPUTATIONS: [(u32, &str); 13] = [
    (0x000F_FAE8, "Boomers"), (0x0011_E662, "Brotherhood of Steel"), (0x000F_43DD, "Caesar's Legion"), (0x0012_4AD1, "Followers of the Apocalypse"),
    (0x0012_9A7A, "Freeside"), (0x0010_4C22, "Goodsprings"), (0x0011_989B, "Great Khans"), (0x000F_43DE, "NCR"), (0x0012_9A79, "Novac"),
    (0x0015_58E6, "Powder Gangers"), (0x000F_2406, "Primm"), (0x0011_8F61, "The Strip"), (0x0011_6F16, "White Glove Society"),
];
/// Actor value codes in the second array.
const AV_KARMA: usize = 23;
const AV_XP: usize = 24;

/// Skill actor value codes (32 to 45) and their names. New Vegas leaves Big Guns unused
/// and turns Small Guns into Guns and the unused Throwing into Survival.
pub const SKILLS_FNV: &[(usize, &str)] = &[
    (32, "Barter"), (34, "Energy Weapons"), (35, "Explosives"), (41, "Guns"), (36, "Lockpick"), (37, "Medicine"), (38, "Melee Weapons"),
    (39, "Repair"), (40, "Science"), (42, "Sneak"), (43, "Speech"), (44, "Survival"), (45, "Unarmed"),
];
pub const SKILLS_FO3: &[(usize, &str)] = &[
    (32, "Barter"), (33, "Big Guns"), (34, "Energy Weapons"), (35, "Explosives"), (36, "Lockpick"), (37, "Medicine"), (38, "Melee Weapons"),
    (39, "Repair"), (40, "Science"), (41, "Small Guns"), (42, "Sneak"), (43, "Speech"), (45, "Unarmed"),
];

pub fn looks(d: &[u8]) -> bool {
    d.starts_with(MAGIC)
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// A cursor over the `|`-separated header fields.
struct Cur<'a> {
    d: &'a [u8],
    o: usize,
}

impl Cur<'_> {
    fn pipe(&mut self) -> Option<()> {
        (*self.d.get(self.o)? == 0x7C).then(|| self.o += 1)
    }
    fn u32(&mut self) -> Option<u32> {
        let v = u32_at(self.d, self.o)?;
        self.o += 4;
        self.pipe()?;
        Some(v)
    }
    /// `n` bytes and the `|` after them.
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.d.get(self.o..self.o.checked_add(n)?)?;
        self.o += n;
        self.pipe()?;
        Some(s)
    }
    /// A count whose low two bits give its width (1, 2 or 4 bytes).
    fn count(&mut self) -> Option<usize> {
        let n = [1, 2, 4, 4][(*self.d.get(self.o)? & 3) as usize];
        let mut v = [0u8; 4];
        v[..n].copy_from_slice(self.take(n)?);
        Some(u32::from_le_bytes(v) as usize >> 2)
    }
    fn text(&mut self) -> Option<String> {
        // Saves from localised games hold single-byte text; show it byte for byte.
        Some(self.text_bytes()?.iter().map(|&b| b as char).collect())
    }
    /// A text field as stored (in the code page of the player's Windows).
    fn text_bytes(&mut self) -> Option<Vec<u8>> {
        let n = u16::from_le_bytes(self.d.get(self.o..self.o + 2)?.try_into().ok()?) as usize;
        self.o += 2;
        self.pipe()?;
        let s = self.d.get(self.o..self.o.checked_add(n)?)?.to_vec();
        self.o += n;
        self.pipe()?;
        Some(s)
    }
}

/// The form ID a 3-byte reference points at.
fn resolve(r: [u8; 3], fids: &[u32]) -> u32 {
    let v = (((r[0] & 0x3F) as u32) << 16) | ((r[1] as u32) << 8) | r[2] as u32;
    match r[0] >> 6 {
        0 => v.checked_sub(1).and_then(|i| fids.get(i as usize)).copied().unwrap_or(0),
        1 => v,
        _ => 0xFF00_0000 | v,
    }
}

/// One piece of extra data on a reference or an inventory stack: a type byte, then that
/// type's fields, each followed by `|`. Only the kinds with a plain layout are known here;
/// any other kind returns `None`, and the item list is then not offered.
fn extra(c: &mut Cur) -> Option<()> {
    let ty = c.take(1)?[0];
    // Field widths per type; a leading 0 marks a counted list of the fields after it.
    let fields: &[usize] = match ty {
        0x0D => {
            // A script's variables: an id and a number or a reference each, then two flags.
            c.take(3)?;
            for _ in 0..c.count()? {
                let id = u32::from_le_bytes(c.take(4)?.try_into().ok()?);
                c.take(if id & 0x8000_0000 != 0 { 3 } else { 8 })?;
            }
            if c.take(1)?[0] != 0 {
                c.take(8)?;
            }
            &[1]
        }
        0x16 | 0x1F | 0x3E | 0x90 | 0x91 => &[],
        0x1D | 0x7C => &[0, 3],
        0x1B | 0x5E => &[0, 3, 1],
        0x45 => &[0, 4],
        0x35 => &[0, 4, 4],
        0x26 | 0x2C | 0x4A | 0x4E | 0x8D => &[1],
        0x50 => &[1, 1],
        0x2A => &[1, 3, 1, 4, 4],
        0x24 => &[2],
        0x1A | 0x1C | 0x21 | 0x22 | 0x39 | 0x3C | 0x3F | 0x46 | 0x49 | 0x55 | 0x6C | 0x74 | 0x89 => &[3],
        0x75 => &[3, 3, 1],
        0x32 => &[3, 3, 3],
        0x19 => &[3, 3, 4, 1, 1, 1],
        0x5B | 0x6E => &[3, 4],
        0x18 => &[3, 12, 4],
        0x1E | 0x23 | 0x25 | 0x27 | 0x28 | 0x30 | 0x54 | 0x56 | 0x5C | 0x5D | 0x60 => &[4],
        0x2F => &[4, 1],
        0x92 => &[4, 4],
        _ => return None,
    };
    if let [0, each @ ..] = fields {
        for _ in 0..c.count()? {
            for &n in each {
                c.take(n)?;
            }
        }
    } else {
        for &n in fields {
            c.take(n)?;
        }
    }
    Some(())
}

/// One carried item: its form, where its count is, and whether the stack is plain (no
/// condition, script or other extra data on any of it).
struct Stack {
    form: u32,
    count_at: usize,
    count: i32,
    plain: bool,
}

/// The player's carried items. They follow the three actor value arrays: two floats and a
/// byte, the reference's own extra data, then a counted list of stacks, each a reference,
/// a count and a counted run of extra-data lists. `None` unless every stack reads cleanly.
fn inventory(d: &[u8], from: usize, end: usize, fids: &[u32]) -> Option<Vec<Stack>> {
    let mut c = Cur { d: d.get(..end)?, o: from };
    c.take(4)?;
    c.take(1)?;
    c.take(4)?;
    for _ in 0..c.count()? {
        extra(&mut c)?;
    }
    let n = c.count()?;
    if n > 20_000 {
        return None;
    }
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        let form = resolve(c.take(3)?.try_into().ok()?, fids);
        let count_at = c.o;
        let count = i32::from_le_bytes(c.take(4)?.try_into().ok()?);
        let lists = c.count()?;
        let top = if form == CAPS { i32::MAX } else { 10_000_000 };
        if !(-1_000_000..=top).contains(&count) || lists > 20_000 {
            return None;
        }
        for _ in 0..lists {
            for _ in 0..c.count()? {
                extra(&mut c)?;
            }
        }
        out.push(Stack { form, count_at, count, plain: lists == 0 });
    }
    Some(out)
}

/// Item names by plugin file and the low six digits of the form id: name, then the tab it
/// is listed under. Facts from the games' own data as listed on the Fallout wiki.
fn item_names(fnv: bool) -> &'static HashMap<(String, u32), (&'static str, &'static str)> {
    static T: [std::sync::OnceLock<HashMap<(String, u32), (&'static str, &'static str)>>; 2] = [std::sync::OnceLock::new(), std::sync::OnceLock::new()];
    T[fnv as usize].get_or_init(|| {
        (if fnv { include_str!("data/falloutnv_items.tsv") } else { include_str!("data/fallout3_items.tsv") })
            .lines()
            .filter_map(|l| {
                let mut c = l.split('\t');
                let id = u32::from_str_radix(c.next()?, 16).ok()?;
                let (name, kind) = (c.next()?, c.next()?);
                Some(((c.next()?.to_ascii_lowercase(), id), (name, kind)))
            })
            .collect()
    })
}

/// Perks by plugin file and the low six digits of the form id: name, number of ranks and
/// kind. Facts from the games' own data as listed on the Fallout wiki.
type Perks = HashMap<(String, u32), (&'static str, u8, &'static str)>;
fn perk_table(fnv: bool) -> &'static Perks {
    static T: [std::sync::OnceLock<Perks>; 2] = [std::sync::OnceLock::new(), std::sync::OnceLock::new()];
    T[fnv as usize].get_or_init(|| {
        (if fnv { include_str!("data/falloutnv_perks.tsv") } else { include_str!("data/fallout3_perks.tsv") })
            .lines()
            .filter_map(|l| {
                let mut c = l.split('\t');
                let id = u32::from_str_radix(c.next()?, 16).ok()?;
                let (name, ranks, kind) = (c.next()?, c.next()?.parse().ok()?, c.next()?);
                Some(((c.next()?.to_ascii_lowercase(), id), (name, ranks, kind)))
            })
            .collect()
    })
}

/// The perk a form id stands for, by the plugin its first two digits point at.
fn perk_of(form: u32, plugins: &[String], fnv: bool) -> Option<(&'static str, u8, &'static str)> {
    let plugin = plugins.get((form >> 24) as usize)?.to_ascii_lowercase();
    perk_table(fnv).get(&(plugin, form & 0xFF_FFFF)).copied()
}

/// The player's perk list: a count of one or two bytes, then a reference and a rank per perk, each
/// followed by `|`. It sits among other data near the end of the player's record, so it is
/// looked for by shape: a counted run of such pairs of which at least half are perks the
/// tables know. The longest such run is the list; `None` when two are as long.
/// Returns where the count is, how many bytes it takes and how many perks it holds.
fn perk_list(d: &[u8], f: &Frame) -> Option<(usize, usize, usize)> {
    let n_av = if f.fnv { 77 } else { 73 };
    let end = f.player.at + f.player.len;
    let mut best: Option<(usize, usize, usize)> = None;
    let mut tie = false;
    let mut i = f.player.at + 28 + 3 * n_av * 5;
    while i + 3 < end {
        let w = (d[i] & 3) as usize + 1;
        let n = if w == 1 { (d[i] >> 2) as usize } else { u16::from_le_bytes([d[i], d[i + 1]]) as usize >> 2 };
        let list = i + w + 1;
        // A two-byte count is only written when one byte can't hold it.
        if w <= 2 && n > 0 && (w == 1 || n > 63) && d[i + w] == 0x7C && list + 6 * n <= end {
            let entry = |k: usize| &d[list + 6 * k..list + 6 * k + 6];
            let shaped = (0..n).all(|k| entry(k)[3] == 0x7C && entry(k)[5] == 0x7C && (1..=10).contains(&entry(k)[4]));
            if shaped {
                let known = (0..n).filter(|&k| perk_of(resolve([entry(k)[0], entry(k)[1], entry(k)[2]], &f.fids), &f.plugins, f.fnv).is_some()).count();
                if known * 2 >= n {
                    match best {
                        Some((_, _, m)) if m > n => {}
                        Some((_, _, m)) if m == n => tie = true,
                        _ => {
                            best = Some((i, w, n));
                            tie = false;
                        }
                    }
                    i = list + 6 * n;
                    continue;
                }
            }
        }
        i += 1;
    }
    best.filter(|_| !tie)
}

/// The most perks a list can hold while its count keeps its width (one or two bytes).
fn max_perks(width: usize) -> usize {
    if width == 1 { 63 } else { 16_383 }
}

/// Adds the perks chosen under "Add perks" to the end of the player's perk list: six bytes
/// each, with the list's count, the record's length and the section offsets after it moved
/// along.
fn add_perks(out: &mut Vec<u8>, chosen: &[(std::sync::Arc<str>, String)]) -> Result<(), String> {
    let adds: Vec<u32> = chosen.iter().filter(|(_, c)| c == "Add").filter_map(|(t, _)| u32::from_str_radix(t.strip_prefix('P')?, 16).ok()).collect();
    if adds.is_empty() {
        return Ok(());
    }
    let f = frame(out).ok_or("the save no longer reads")?;
    let (count_at, width, n) = perk_list(out, &f).ok_or("the perk list wasn't found")?;
    if n + adds.len() > max_perks(width) {
        return Err("the perk list is full".into());
    }
    // A perk is written as its place in the save's form id array; one the save hasn't
    // met yet goes on the end of that array.
    let mut fids = f.fids.clone();
    let mut new = vec![];
    for id in &adds {
        let i = fids.iter().position(|x| x == id).unwrap_or_else(|| {
            fids.push(*id);
            fids.len() - 1
        });
        let r = i as u32 + 1;
        if r >> 22 != 0 {
            return Err("the save's form list is full".into());
        }
        new.extend([(r >> 16) as u8, (r >> 8) as u8, r as u8, 0x7C, 1, 0x7C]);
    }
    let (head, grow) = (f.player.head, new.len());
    let len = f.player.len + grow;
    let fits = match out[head + 7] >> 6 {
        0 => len <= u8::MAX as usize,
        1 => len <= u16::MAX as usize,
        _ => len <= u32::MAX as usize,
    };
    if !fits {
        return Err("the player's record has no room".into());
    }
    let at = count_at + width + 1 + 6 * n;
    out.splice(at..at, new);
    let count = (n + adds.len()) << 2;
    if width == 1 {
        out[count_at] = count as u8;
    } else {
        out[count_at..count_at + 2].copy_from_slice(&(count as u16 | 1).to_le_bytes());
    }
    match out[head + 7] >> 6 {
        0 => out[head + 9] = len as u8,
        1 => out[head + 9..head + 11].copy_from_slice(&(len as u16).to_le_bytes()),
        _ => out[head + 9..head + 13].copy_from_slice(&(len as u32).to_le_bytes()),
    }
    // The offsets of the sections after the changed forms: the form id array, the table
    // after it and the second block of global data.
    for i in [0, 1, 4] {
        let o = f.table + 4 * i;
        let v = u32_at(out, o).ok_or("the save no longer reads")? as usize;
        if v > head {
            out[o..o + 4].copy_from_slice(&((v + grow) as u32).to_le_bytes());
        }
    }
    // New form ids: after the array's last entry, with its count and the offset of the
    // table behind it moved along.
    let extra: Vec<u8> = fids[f.fids.len()..].iter().flat_map(|x| x.to_le_bytes()).collect();
    if !extra.is_empty() {
        let array = u32_at(out, f.table).ok_or("the save no longer reads")? as usize;
        let end = array + 4 + 4 * f.fids.len();
        if u32_at(out, array) != Some(f.fids.len() as u32) || end > out.len() {
            return Err("the save's form list wasn't found".into());
        }
        out[array..array + 4].copy_from_slice(&(fids.len() as u32).to_le_bytes());
        let o = f.table + 4;
        let v = u32_at(out, o).ok_or("the save no longer reads")? as usize;
        if v >= end {
            out[o..o + 4].copy_from_slice(&((v + extra.len()) as u32).to_le_bytes());
        }
        out.splice(end..end, extra);
    }
    let again = frame(out).ok_or("the save doesn't read after adding the perks")?;
    match perk_list(out, &again) {
        Some((c, w, m)) if c == count_at && w == width && m == n + adds.len() => Ok(()),
        _ => Err("the perk list doesn't read after adding the perks".into()),
    }
}

struct Record {
    flags: u32,
    /// Where the record's own header starts (reference, flags, type, version, length).
    head: usize,
    at: usize,
    len: usize,
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    parse_inner(d).ok_or_else(|| "not a readable Fallout 3 / New Vegas save".to_string())
}

/// What both reading and the perk step need from a save: the header's facts, the plugin
/// list, where the table of section offsets is, the form id array and the records used.
struct Frame {
    fnv: bool,
    save_no: u32,
    /// Name, karma title and place as stored; shown through `bethesda::HeaderText`, which reads
    /// Cyrillic and other code pages.
    texts: HeaderText,
    level: u32,
    played: String,
    plugins: Vec<String>,
    table: usize,
    fids: Vec<u32>,
    player: Record,
    base: Option<Record>,
    reps: Vec<(&'static str, usize)>,
}

fn frame(d: &[u8]) -> Option<Frame> {
    if !looks(d) {
        return None;
    }
    let hs = u32_at(d, 0x0B)? as usize;
    let mut c = Cur { d, o: 0x0F };
    c.u32()?;
    // New Vegas adds a 64-byte language field here; Fallout 3 goes straight to the width.
    let fnv = *d.get(c.o + 4)? != 0x7C;
    if fnv {
        c.o += 64;
        c.pipe()?;
    }
    let (w, h) = (c.u32()? as usize, c.u32()? as usize);
    let save_no = c.u32()?;
    let name = c.text_bytes()?;
    let karma_title = c.text_bytes()?;
    let level = c.u32()?;
    let place = c.text_bytes()?;
    let texts = HeaderText { fields: vec![("Name", name), ("Karma title", karma_title), ("Place", place)] };
    let played = c.text()?;
    if c.o != 0x0F + hs || w > 4096 || h > 4096 {
        return None;
    }
    // Screenshot, form version, plugin block, then the table of section offsets.
    let mut o = 0x0F + hs + w * h * 3 + 1;
    let plugins: Vec<String> = (|| {
        let mut c = Cur { d, o: o + 4 };
        let n = c.take(1)?[0];
        (0..n).map(|_| c.text()).collect::<Option<Vec<String>>>()
    })()
    .unwrap_or_default();
    o += 4 + u32_at(d, o)? as usize;
    let tab = |i: usize| u32_at(d, o + 4 * i).map(|v| v as usize);
    let (fid_off, forms_off, forms_end, forms_n) = (tab(0)?, tab(3)?, tab(4)?, tab(7)?);
    let n_fids = u32_at(d, fid_off)? as usize;
    let fids: Vec<u32> = (0..n_fids).map(|i| u32_at(d, fid_off + 4 + 4 * i)).collect::<Option<_>>()?;
    // Walk the changed forms for the two records needed.
    let (mut player, mut base) = (None, None);
    let mut reps = vec![];
    let mut p = forms_off;
    for _ in 0..forms_n {
        let r: [u8; 3] = d.get(p..p + 3)?.try_into().ok()?;
        let flags = u32_at(d, p + 3)?;
        let ty = *d.get(p + 7)?;
        let (width, mut at) = (ty >> 6, p + 9);
        let len = match width {
            0 => *d.get(at)? as usize,
            1 => u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?) as usize,
            _ => u32_at(d, at)? as usize,
        };
        at += [1, 2, 4][width.min(2) as usize];
        if at.checked_add(len)? > d.len() {
            return None;
        }
        match (resolve(r, &fids), ty & 63) {
            (PLAYER_REF, ACHR) => player = Some(Record { flags, head: p, at, len }),
            (PLAYER_BASE, NPC) => base = Some(Record { flags, head: p, at, len }),
            (fid, REPU) if fnv && len == 10 && d[at + 4] == 0x7C && d[at + 9] == 0x7C => {
                if let Some((_, name)) = REPUTATIONS.iter().find(|r| r.0 == fid) {
                    reps.push((*name, at));
                }
            }
            _ => {}
        }
        p = at + len;
    }
    if p != forms_end {
        return None;
    }
    let player = player?;
    Some(Frame { fnv, save_no, texts, level, played, plugins, table: o, fids, player, base, reps })
}

fn parse_inner(d: &[u8]) -> Option<TreeDoc> {
    let f = frame(d)?;
    let perks = perk_list(d, &f);
    let Frame { fnv, save_no, texts, level, played, plugins, fids, player, base, mut reps, .. } = f;

    let mut b = Builder::new(d);
    b.info(&["Character", "Game"], if fnv { "Fallout: New Vegas" } else { "Fallout 3" });
    let auto = |k: &str| texts.get(k, 0).unwrap_or_default();
    b.info(&["Character", "Name"], auto("Name"));
    b.info(&["Character", "Level"], level);
    b.info(&["Character", "Karma title"], auto("Karma title"));
    b.info(&["Character", "Place"], auto("Place"));
    b.info(&["Character", "Play time"], played);
    b.info(&["Character", "Save number"], save_no);

    // The player's record: a place (reference + six floats), then three arrays of actor
    // values (77 in New Vegas, 73 in Fallout 3) of f32 + `|`. The second holds the
    // permanent changes: experience and karma.
    let n_av = if fnv { 77 } else { 73 };
    let av = player.at + 28;
    let slot = |array: usize, code: usize| av + (array * n_av + code) * 5;
    if player.len >= 28 + 3 * n_av * 5 && d[slot(0, 0) + 4] == 0x7C && d[slot(2, n_av - 1) + 4] == 0x7C {
        b.ranged(&["Character", "Experience"], slot(1, AV_XP), Kind::F32Int, 0, 10_000_000);
        b.ranged(&["Character", "Karma"], slot(1, AV_KARMA), Kind::F32Int, -1000, 1000);
        // The same array holds each skill's permanent bonus: the points spent at level-up
        // plus skill books, bobbleheads and perks. The game adds it to the skill's base.
        for &(code, name) in if fnv { SKILLS_FNV } else { SKILLS_FO3 } {
            b.ranged(&["Skills", name], slot(1, code), Kind::F32Int, -100, 100);
        }
    }
    // Bottle caps are the inventory entry for form 0x0F: reference, `|`, i32, `|`. The
    // reference can be written two ways; accept the one match inside the player's record.
    let body = &d[player.at..player.at + player.len];
    let from = 28 + 3 * n_av * 5;
    let mut refs = vec![[0x40u8, 0, 0x0F]];
    refs.extend(fids.iter().enumerate().filter(|(_, &f)| f == CAPS).map(|(i, _)| {
        let v = i as u32 + 1;
        [(v >> 16) as u8 & 0x3F, (v >> 8) as u8, v as u8]
    }));
    let hits: Vec<usize> = (from..body.len().saturating_sub(8))
        .filter(|&i| refs.iter().any(|r| body[i..i + 3] == r[..]) && body[i + 3] == 0x7C && body[i + 8] == 0x7C)
        .collect();
    if let [i] = hits[..] {
        b.ranged(&["Character", "Bottle caps"], player.at + i + 4, Kind::I32, 0, i32::MAX as i64);
    }

    // Every carried item, by name where the item is known. Plain stacks can be changed;
    // a stack with condition or other data on it is shown only. The Pip-Boy and its glove
    // (count 0: the save holds the difference from what the character starts with) and
    // the caps above are left out.
    // The list is only trusted when it agrees with the caps found above: the same place,
    // or no caps in either.
    let caps_at = match hits[..] {
        [i] => Some(player.at + i + 4),
        _ => None,
    };
    let agrees = |stacks: &Vec<Stack>| {
        let mut caps = stacks.iter().filter(|s| s.form == CAPS);
        match (caps.next(), caps.next()) {
            (Some(c), None) => caps_at == Some(c.count_at),
            (None, _) => hits.is_empty(),
            _ => false,
        }
    };
    if let Some(stacks) = inventory(d, player.at + from, player.at + player.len, &fids).filter(agrees) {
        let names = item_names(fnv);
        let mut used = std::collections::HashSet::new();
        for s in stacks.iter().filter(|s| s.count > 0 && s.form != CAPS) {
            let plugin = plugins.get((s.form >> 24) as usize).map(|p| p.to_ascii_lowercase()).unwrap_or_default();
            let known = names.get(&(plugin, s.form & 0xFF_FFFF)).copied();
            let (mut name, tab) = match known {
                Some((n, t)) => (n.to_string(), t),
                None => (format!("Item {:08X}", s.form), "Other"),
            };
            // Each row needs its own name: a second stack of an item adds the item number,
            // any further one a running number.
            let plain_name = name.clone();
            let mut n = 1;
            while !used.insert((tab, name.clone())) {
                n += 1;
                name = if n == 2 { format!("{plain_name} ({:08X})", s.form) } else { format!("{plain_name} ({:08X}, {n})", s.form) };
            }
            let path = ["Items", tab, &name];
            if s.plain && tab != "Keys" {
                b.ranged(&path, s.count_at, Kind::I32, 1, 999_999);
            } else {
                b.info(&path, s.count);
            }
        }
    }

    // Perks: each one's rank (changeable where the perk has several), and the regular
    // perks the character doesn't have yet, which can be added.
    if let Some((count_at, width, n)) = perks {
        let mut owned = std::collections::HashSet::new();
        let mut used = std::collections::HashSet::new();
        for k in 0..n {
            let e = count_at + width + 1 + 6 * k;
            let form = resolve([d[e], d[e + 1], d[e + 2]], &fids);
            owned.insert(form);
            let known = perk_of(form, &plugins, fnv);
            let plain_name = known.map_or_else(|| format!("Perk {form:08X}"), |p| p.0.to_string());
            let (mut name, mut i) = (plain_name.clone(), 1);
            while !used.insert(name.clone()) {
                i += 1;
                name = format!("{plain_name} ({form:08X}, {i})");
            }
            match known {
                Some((_, ranks, _)) if ranks > 1 => {
                    b.ranged(&["Perks", &name], e + 4, Kind::U8, 1, ranks.max(d[e + 4]) as i64);
                }
                _ => b.info(&["Perks", &name], d[e + 4]),
            }
        }
        if n < max_perks(width) {
            let mut addable: Vec<(&str, u32)> = perk_table(fnv)
                .iter()
                .filter(|(_, p)| p.2 == "Perk")
                .filter_map(|((plugin, id), p)| {
                    let index = plugins.iter().position(|x| x.eq_ignore_ascii_case(plugin))? as u32;
                    Some((p.0, index << 24 | id))
                })
                .filter(|(name, form)| !owned.contains(form) && !used.contains(*name))
                .collect();
            addable.sort();
            addable.dedup_by_key(|a| a.0);
            for (name, form) in addable {
                b.option(&["Add perks", name], vec!["Don't add".into(), "Add".into()], format!("P{form:08X}"));
            }
        }
    }

    // S.P.E.C.I.A.L. in the player's base form: base data (24 bytes), the factions
    // (count, then a reference each), a byte, then the seven values.
    if let Some(base) = base.filter(|r| r.flags & 0b110 == 0b110) {
        let special = (|| {
            let mut c = Cur { d, o: base.at + 24 };
            c.pipe()?;
            let first = *d.get(c.o)?;
            let (n, w) = match first & 3 {
                0 => (first as usize >> 2, 1),
                1 => (u16::from_le_bytes(d.get(c.o..c.o + 2)?.try_into().ok()?) as usize >> 2, 2),
                _ => return None,
            };
            c.o += w;
            c.pipe()?;
            for _ in 0..n {
                c.o += 3;
                c.pipe()?;
            }
            c.o += 1;
            c.pipe()?;
            let at = c.o;
            let vals = d.get(at..at + 7)?;
            (vals.iter().all(|v| (1..=10).contains(v)) && *d.get(at + 7)? == 0x7C && at + 8 <= base.at + base.len).then_some(at)
        })();
        if let Some(at) = special {
            for (i, n) in ["Strength", "Perception", "Endurance", "Charisma", "Intelligence", "Agility", "Luck"].iter().enumerate() {
                b.ranged(&["S.P.E.C.I.A.L.", n], at + i, Kind::U8, 1, 10);
            }
        }
    }
    // Reputation with each faction the player has dealt with: fame and infamy.
    reps.sort();
    for (name, at) in reps {
        b.ranged(&["Story numbers", "Reputation", &format!("{name} fame")], at, Kind::F32Int, 0, 10_000);
        b.ranged(&["Story numbers", "Reputation", &format!("{name} infamy")], at + 5, Kind::F32Int, 0, 10_000);
    }
    let mut doc = b.finish_with(KIND, Checksum::None, Some(add_perks));
    doc.attach(std::sync::Arc::new(texts));
    Some(doc)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value;

    fn pipe(v: &mut Vec<u8>) {
        v.push(0x7C);
    }
    fn u32p(v: &mut Vec<u8>, x: u32) {
        v.extend(x.to_le_bytes());
        pipe(v);
    }
    fn text(v: &mut Vec<u8>, s: &str) {
        text_bytes(v, s.as_bytes());
    }
    fn text_bytes(v: &mut Vec<u8>, s: &[u8]) {
        v.extend((s.len() as u16).to_le_bytes());
        pipe(v);
        v.extend(s);
        pipe(v);
    }

    /// A small New Vegas-shaped save: a 1×1 screenshot, one plugin, the player's reference
    /// (experience, karma, caps) and the player's base form (S.P.E.C.I.A.L.).
    pub(crate) fn synthetic() -> Vec<u8> {
        synthetic_named(b"Courier", b"Goodsprings")
    }

    /// The same save with the name and place stored as these bytes (a localised Windows
    /// writes them in its own code page).
    fn synthetic_named(name: &[u8], place: &[u8]) -> Vec<u8> {
        let mut h = vec![];
        u32p(&mut h, 48);
        h.extend([b'E', b'N', b'G', b'L', b'I', b'S', b'H']);
        h.resize(h.len() + 57, 0);
        pipe(&mut h);
        for x in [1, 1, 7] {
            u32p(&mut h, x);
        }
        text_bytes(&mut h, name);
        text(&mut h, "Drifter");
        u32p(&mut h, 12);
        text_bytes(&mut h, place);
        text(&mut h, "001.02.03");
        let mut d = b"FO3SAVEGAME".to_vec();
        d.extend((h.len() as u32).to_le_bytes());
        d.extend(&h);
        d.extend([1, 2, 3]); // screenshot
        d.push(27);
        let mut plug = vec![1];
        pipe(&mut plug);
        plug.extend(13u16.to_le_bytes());
        pipe(&mut plug);
        plug.extend(b"FalloutNV.esm");
        pipe(&mut plug);
        d.extend((plug.len() as u32).to_le_bytes());
        d.extend(&plug);
        let table_at = d.len();
        d.extend([0u8; 32 + 78]);
        // Changed forms: the player's reference ...
        let forms_off = d.len();
        let mut ach = vec![0x40, 0, 0x14];
        ach.extend([0u8; 20]);
        ach.extend(0f32.to_le_bytes());
        pipe(&mut ach);
        for array in 0..3 {
            for code in 0..77 {
                let v: f32 = match (array, code) {
                    (1, AV_XP) => 5000.0,
                    (1, AV_KARMA) => 250.0,
                    (1, 43) => 12.0,
                    _ => 0.0,
                };
                ach.extend(v.to_le_bytes());
                pipe(&mut ach);
            }
        }
        ach.extend([0, 0, 0, 0, 0x7C, 0x00, 0x7C, 0, 0, 0x80, 0x3F, 0x7C]);
        ach.extend([1 << 2, 0x7C, 0x74, 0x7C, 0x40, 0, 2, 0x7C]); // the reference's own extra data
        // Carried: caps, Stimpaks, a pistol with a condition, the Pip-Boy (starting kit).
        ach.extend([4 << 2, 0x7C]);
        for (item, count, extras) in [([0x40, 0, 0x0F], 1234i32, &[][..]), ([0x41, 0x51, 0x69], 7, &[]), ([0x4E, 0x37, 0x78], 1, &[1 << 2, 0x7C, 0x25, 0x7C, 0, 0, 0x96, 0x42, 0x7C]), ([0x41, 0x50, 0x38], 0, &[])] {
            ach.extend(item);
            ach.push(0x7C);
            ach.extend(count.to_le_bytes());
            ach.push(0x7C);
            ach.extend([(extras.len().min(1) as u8) << 2, 0x7C]);
            ach.extend(extras);
        }
        ach.extend([3, 0x7C, 1, 0x7C]); // what follows the items
        // Perks: Educated, and Toughness at rank 1 of 2.
        ach.extend([2 << 2, 0x7C, 0x43, 0x1D, 0xD8, 0x7C, 1, 0x7C, 0x43, 0x1D, 0xE0, 0x7C, 1, 0x7C]);
        ach.extend([0, 0x7C, 0, 0x7C]);
        d.extend([0x40, 0, 0x14]);
        d.extend(0u32.to_le_bytes());
        d.extend([1 | (1 << 6), 27]);
        d.extend((ach.len() as u16).to_le_bytes());
        d.extend(&ach);
        // ... and the player's base form.
        let mut npc = vec![0u8; 24];
        pipe(&mut npc);
        npc.push(4); // one faction
        pipe(&mut npc);
        npc.extend([0x40, 0x12, 0x34]);
        pipe(&mut npc);
        npc.push(0);
        pipe(&mut npc);
        npc.extend([5, 6, 5, 7, 7, 5, 5]);
        pipe(&mut npc);
        d.extend([0x40, 0, 0x07]);
        d.extend(0b110u32.to_le_bytes());
        d.extend([10, 27, npc.len() as u8]);
        d.extend(&npc);
        let forms_end = d.len();
        let fid_off = d.len();
        d.extend(0u32.to_le_bytes());
        let tail = d.len();
        d.extend([5, 0, 0, 0, 0, 0, 0, 0, 0x7C]);
        for (i, v) in [fid_off, tail, 0, forms_off, forms_end, 0, 0, 2].iter().enumerate() {
            d[table_at + 4 * i..table_at + 4 * i + 4].copy_from_slice(&(*v as u32).to_le_bytes());
        }
        d
    }

    /// A save from a Russian Windows stores its name and place in Windows-1251: they read as
    /// Cyrillic, the screen gets the bytes to show in another code page, and an edit leaves them
    /// as they were.
    #[test]
    fn cyrillic_header_text_reads_and_is_kept() {
        // "Иван" and "Гудспрингс" in Windows-1251.
        let name = [0xC8, 0xE2, 0xE0, 0xED];
        let place = [0xC3, 0xF3, 0xE4, 0xF1, 0xEF, 0xF0, 0xE8, 0xED, 0xE3, 0xF1];
        let d = synthetic_named(&name, &place);
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Character/Name"), Some(&Value::from("Иван")));
        assert_eq!(doc.view.pointer("/Character/Place"), Some(&Value::from("Гудспрингс")));
        let texts = doc.attachment().and_then(|a| a.downcast::<HeaderText>().ok()).expect("header text for the screen");
        assert!(texts.needs_choice());
        // Western (Windows-1252) reads the same bytes as accented Latin letters.
        assert_eq!(texts.get("Name", 1).as_deref(), Some("Èâàí"));
        assert_eq!(texts.get("Name", 2).as_deref(), Some("Иван"));
        doc.set("/Character/Karma", Value::from(-40)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        assert!(out.windows(name.len()).any(|w| w == name) && out.windows(place.len()).any(|w| w == place));
    }

    #[test]
    fn the_most_bottle_caps_still_reads_back() {
        let d = synthetic();
        let mut doc = parse(&d).unwrap();
        doc.set("/Character/Bottle caps", Value::from(i32::MAX)).unwrap();
        let again = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(again.view, doc.view, "the item list is still read after the caps are maxed");
    }

    #[test]
    fn reads_and_edits_in_place() {
        let d = synthetic();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Character/Name"), Some(&Value::from("Courier")));
        assert_eq!(doc.view.pointer("/Character/Level"), Some(&Value::from(12)));
        assert_eq!(doc.view.pointer("/Character/Game"), Some(&Value::from("Fallout: New Vegas")));
        assert_eq!(doc.view.pointer("/Character/Experience"), Some(&Value::from(5000)));
        assert_eq!(doc.view.pointer("/Character/Karma"), Some(&Value::from(250)));
        assert_eq!(doc.view.pointer("/Character/Bottle caps"), Some(&Value::from(1234)));
        assert_eq!(doc.view.pointer("/S.P.E.C.I.A.L./Intelligence"), Some(&Value::from(7)));
        assert_eq!(doc.view.pointer("/Skills/Speech"), Some(&Value::from(12)));
        assert_eq!(doc.view.pointer("/Skills/Guns"), Some(&Value::from(0)));
        assert!(doc.view.pointer("/Skills/Big Guns").is_none());
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Skills/Speech", Value::from(40)).unwrap();
        assert!(doc.set("/Skills/Speech", Value::from(101)).is_err());
        doc.set("/Character/Bottle caps", Value::from(99999)).unwrap();
        doc.set("/S.P.E.C.I.A.L./Luck", Value::from(10)).unwrap();
        doc.set("/Character/Experience", Value::from(60000)).unwrap();
        assert!(doc.set("/S.P.E.C.I.A.L./Luck", Value::from(11)).is_err());
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Character/Bottle caps"), Some(&Value::from(99999)));
        assert_eq!(again.view.pointer("/S.P.E.C.I.A.L./Luck"), Some(&Value::from(10)));
        assert_eq!(again.view.pointer("/Character/Experience"), Some(&Value::from(60000)));
        assert_eq!(again.view.pointer("/Skills/Speech"), Some(&Value::from(40)));
        assert_eq!(again.view.pointer("/Character/Name"), Some(&Value::from("Courier")));
        assert!(parse(&d[..d.len() - 20]).is_err());
    }

    #[test]
    fn carried_items_are_listed_and_plain_stacks_can_be_changed() {
        let d = synthetic();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Items/Aid/Stimpak"), Some(&Value::from(7)));
        assert_eq!(doc.view.pointer("/Items/Weapons/9mm pistol"), Some(&Value::from(1)));
        // Caps have their own field, and the starting kit (stored as 0) is not listed.
        assert_eq!(doc.view.pointer("/Items").and_then(Value::as_object).map(|m| m.values().filter_map(Value::as_object).map(|t| t.len()).sum::<usize>()), Some(2));
        doc.set("/Items/Aid/Stimpak", Value::from(50)).unwrap();
        assert!(doc.set("/Items/Aid/Stimpak", Value::from(0)).is_err());
        // A stack with a condition on it is shown only.
        assert!(doc.editable.contains_key("/Items/Aid/Stimpak") && !doc.editable.contains_key("/Items/Weapons/9mm pistol"));
        let out = doc.to_bytes().unwrap();
        assert_eq!((0..d.len()).filter(|&i| out[i] != d[i]).count(), 1);
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Items/Aid/Stimpak"), Some(&Value::from(50)));
        assert_eq!(again.view.pointer("/Character/Bottle caps"), Some(&Value::from(1234)));
        // Extra data of a kind that isn't known: the list is left out, the rest still opens.
        let at = d.windows(3).position(|w| w == [0x25, 0x7C, 0]).unwrap();
        let mut odd = d.clone();
        odd[at] = 0x77;
        let doc = parse(&odd).unwrap();
        assert!(doc.view.pointer("/Items").is_none());
        assert_eq!(doc.view.pointer("/Character/Bottle caps"), Some(&Value::from(1234)));
    }

    #[test]
    fn perks_are_listed_ranked_and_added() {
        let d = synthetic();
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Perks/Educated"), Some(&Value::from(1)));
        assert_eq!(doc.view.pointer("/Perks/Toughness"), Some(&Value::from(1)));
        assert!(!doc.editable.contains_key("/Perks/Educated") && doc.editable.contains_key("/Perks/Toughness"));
        assert!(doc.view.pointer("/Add perks/Educated").is_none());
        assert_eq!(doc.view.pointer("/Add perks/Strong Back"), Some(&Value::from("Don't add")));
        // Traits and reward perks aren't offered.
        assert!(doc.view.pointer("/Add perks/Wild Wasteland").is_none());
        doc.set("/Perks/Toughness", Value::from(2)).unwrap();
        assert!(doc.set("/Perks/Toughness", Value::from(3)).is_err());
        doc.set("/Add perks/Strong Back", Value::from("Add")).unwrap();
        doc.set("/Add perks/Rad Resistance", Value::from("Add")).unwrap();
        doc.set("/Character/Bottle caps", Value::from(77)).unwrap();
        let out = doc.to_bytes().unwrap();
        // Six bytes per perk, and four per form id the save hadn't met.
        assert_eq!(out.len(), d.len() + 2 * 6 + 2 * 4);
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Perks/Strong Back"), Some(&Value::from(1)));
        assert_eq!(again.view.pointer("/Perks/Rad Resistance"), Some(&Value::from(1)));
        assert_eq!(again.view.pointer("/Perks/Toughness"), Some(&Value::from(2)));
        assert_eq!(again.view.pointer("/Perks/Educated"), Some(&Value::from(1)));
        assert!(again.view.pointer("/Add perks/Strong Back").is_none());
        assert_eq!(again.view.pointer("/Character/Bottle caps"), Some(&Value::from(77)));
        assert_eq!(again.view.pointer("/S.P.E.C.I.A.L./Intelligence"), Some(&Value::from(7)));
        assert_eq!(again.view.pointer("/Items/Aid/Stimpak"), Some(&Value::from(7)));
        // Everything outside the player's record and the form id array is as it was.
        let f = frame(&out).unwrap();
        assert_eq!(f.fids.len(), 2);
        assert_eq!(out[out.len() - 9..], d[d.len() - 9..]);
        // Nothing chosen: the file is written back byte for byte.
        assert_eq!(parse(&d).unwrap().to_bytes().unwrap(), d);
    }

    /// Research aid: SAVE_EDITOR_FOS = `.fos` files separated by `|`. Each must read, write
    /// back byte for byte and take an edit that reads back.
    #[test]
    #[ignore]
    fn real_files() {
        for path in std::env::var("SAVE_EDITOR_FOS").unwrap().split('|').filter(|s| !s.is_empty()) {
            let d = std::fs::read(path).unwrap();
            let mut doc = match parse(&d) {
                Ok(t) => t,
                Err(e) => {
                    println!("{path}: {e}");
                    continue;
                }
            };
            println!("{}", serde_json::to_string(&doc.view).unwrap().chars().take(400).collect::<String>());
            assert_eq!(doc.to_bytes().unwrap(), d, "round trip");
            let caps = doc.view.pointer("/Character/Bottle caps").and_then(Value::as_i64);
            if let Some(c) = caps {
                doc.set("/Character/Bottle caps", Value::from(c + 1)).unwrap();
                let out = doc.to_bytes().unwrap();
                assert_eq!(parse(&out).unwrap().view.pointer("/Character/Bottle caps"), Some(&Value::from(c + 1)));
            }
            let items = doc.view.pointer("/Items").and_then(Value::as_object).cloned().unwrap_or_default();
            println!("  items: {}", items.iter().map(|(k, v)| format!("{k} {}", v.as_object().map_or(0, |m| m.len()))).collect::<Vec<_>>().join(", "));
            if std::env::var("DUMP").is_ok() {
                println!("  {}", serde_json::to_string(&items).unwrap());
            }
            assert!(!items.is_empty(), "no item list");
            let mut tried = 0;
            for (tab, list) in &items {
                for (name, v) in list.as_object().unwrap() {
                    let p = format!("/Items/{tab}/{}", name.replace('~', "~0").replace('/', "~1"));
                    let mut doc = parse(&d).unwrap();
                    if doc.editable.contains_key(&p) {
                        doc.set(&p, Value::from(v.as_i64().unwrap() + 5)).unwrap();
                        let out = doc.to_bytes().unwrap();
                        assert!((0..out.len()).filter(|&i| out[i] != d[i]).count() <= 4);
                        assert_eq!(parse(&out).unwrap().view.pointer(&p), Some(&Value::from(v.as_i64().unwrap() + 5)), "{p}");
                        tried += 1;
                    }
                }
            }
            println!("  item edits read back: {tried}");
            let perks = doc.view.pointer("/Perks").and_then(Value::as_object).cloned().unwrap_or_default();
            let addable = doc.view.pointer("/Add perks").and_then(Value::as_object).cloned().unwrap_or_default();
            println!("  perks {}: {}", perks.len(), perks.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "));
            println!("  can add {}", addable.len());
            assert!(!perks.is_empty() && !addable.is_empty(), "no perk list");
            {
                // Add three perks (first, middle, last of the list) and check that only the
                // perks moved in the view.
                let mut doc = parse(&d).unwrap();
                let picks: Vec<&String> = [0, addable.len() / 2, addable.len() - 1].iter().map(|&i| addable.keys().nth(i).unwrap()).collect();
                for k in &picks {
                    doc.set(&format!("/Add perks/{}", k.replace('~', "~0").replace('/', "~1")), Value::from("Add")).unwrap();
                }
                let out = doc.to_bytes().unwrap();
                let again = parse(&out).unwrap();
                let now = again.view.pointer("/Perks").and_then(Value::as_object).unwrap();
                assert_eq!(now.len(), perks.len() + 3);
                assert!(picks.iter().all(|k| now.get(*k) == Some(&Value::from(1))) && perks.iter().all(|(k, v)| now.get(k) == Some(v)));
                let (mut a, mut b) = (doc.view.clone(), again.view.clone());
                for v in [&mut a, &mut b] {
                    v.as_object_mut().unwrap().remove("Perks");
                    v.as_object_mut().unwrap().remove("Add perks");
                }
                assert_eq!(a, b, "something besides the perks changed");
                println!("  added {picks:?}: file grew by {} bytes", out.len() - d.len());
            }
            let reps = doc.view.pointer("/Story numbers/Reputation").cloned();
            println!("  reputation: {}", reps.as_ref().map(|r| r.to_string()).unwrap_or_default());
            if let Some(k) = reps.as_ref().and_then(Value::as_object).and_then(|m| m.keys().find(|k| k.ends_with("fame")).cloned()) {
                let p = format!("/Story numbers/Reputation/{k}");
                doc.set(&p, Value::from(77)).unwrap();
                let out = doc.to_bytes().unwrap();
                let changed = (0..out.len()).filter(|&i| out[i] != d[i]).count();
                assert!(changed <= 4, "{changed} bytes changed");
                assert_eq!(parse(&out).unwrap().view.pointer(&p), Some(&Value::from(77)));
            }
        }
    }
}
