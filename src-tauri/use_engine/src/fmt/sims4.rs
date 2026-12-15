//! The Sims 4 saves (`Slot_0000000N.save`): a DBPF 2.1 package whose one resource of type `0x0D`
//! holds the whole save as a protobuf message, packed with RefPack.
//!
//! The package has a 96-byte header (index entry count at 36, index size at 44, index offset at
//! 64) and an index at its end: a flags word (bit 0 type, bit 1 group, bit 2 instance high,
//! bit 3 instance low shared by every entry and written once after it), then per entry the
//! key words that aren't shared, offset, size (bit 31 set), unpacked size, compression (0 none,
//! 0xFFFF RefPack) and a committed word.
//!
//! The save message (field numbers as in the game's own `.proto` files, which community tools
//! such as ts4-save-data-reader ship; read here as facts):
//! - field 5 (repeated) is a household: id (2, fixed 64-bit), name (3), funds (5).
//! - field 6 (repeated) is a Sim: household id (4), first name (5), last name (6), gender (7:
//!   4096 male, 8192 female), age (8: bit flags) and the attributes (30). In the attributes,
//!   the commodity tracker (2) holds the needs, the trait tracker (10) the trait ids (field 1,
//!   packed), the careers (12) one entry per job (career id 1, the level the game shows 4) and
//!   the skill tracker (13) one entry per skill. A need or skill entry is a tuning id (1) and its
//!   value as a 32-bit float (2).
//!
//! Tuning ids are the game's own fixed ids (the ones the Sims 4 Community Library lists).
//! Skill values are skill points; levels 2 to 10 start at 1,540, 3,700, 7,300, 12,580, 19,780,
//! 29,920, 43,360, 60,460 and 81,580 points (every premade Sim's skill sits on one of them).
//!
//! The editor shows a flat form (`S4F2`) of households, their Sims and each Sim's needs, skills,
//! traits and jobs. On save, needs and skills are written over their 4-byte floats in place (the
//! message keeps its length and every other byte), and changed funds are put back into the
//! protobuf (every length around them is written again). The save is then stored uncompressed
//! in the package; every other resource is copied unchanged.

use super::dbpf::qfs;
use super::fields::{Builder, Checksum, Kind};
use crate::i18n::tx;
use crate::tree::TreeDoc;
use std::collections::{HashMap, HashSet};

pub const KIND: &str = "The Sims 4 save";
const HEAD: usize = 96;
const SAVE: u32 = 0x0D;
const FLAT: &[u8; 4] = b"S4F2";

/// Skill points at which levels 1 to 10 start.
const LEVELS: [f32; 10] = [0.0, 1540.0, 3700.0, 7300.0, 12580.0, 19780.0, 29920.0, 43360.0, 60460.0, 81580.0];

/// Needs the editor offers: tuning id and name. They go from -100 to 100.
pub const NEEDS: &[(u64, &str)] = &[
    (16656, tx("Hunger")),
    (16654, tx("Energy")),
    (16652, tx("Bladder")),
    (16657, tx("Hygiene")),
    (16658, tx("Social")),
    (16655, tx("Fun")),
];

/// Skills the editor offers: tuning id, the name the game shows and the highest level.
/// Only the adult skills whose tuning marks them major (10 levels) or minor (5 levels).
pub const SKILLS: &[(u64, &str, u8)] = &[
    (194727, tx("Acting"), 10),
    (174237, tx("Archaeology"), 10),
    (104198, tx("Baking"), 10),
    (16699, tx("Charisma"), 10),
    (16698, tx("Comedy"), 10),
    (16705, tx("Cooking"), 10),
    (121612, tx("DJ Mixing"), 10),
    (231908, tx("Fabrication"), 10),
    (39397, tx("Fishing"), 10),
    (16659, tx("Fitness"), 10),
    (186703, tx("Flower Arranging"), 10),
    (16700, tx("Gardening"), 10),
    (16701, tx("Gourmet Cooking"), 10),
    (16702, tx("Guitar"), 10),
    (16704, tx("Handiness"), 10),
    (101920, tx("Herbalism"), 10),
    (16706, tx("Logic"), 10),
    (16707, tx("Mischief"), 10),
    (16695, tx("Mixology"), 10),
    (16708, tx("Painting"), 10),
    (160504, tx("Parenting"), 10),
    (105774, tx("Photography"), 10),
    (16709, tx("Piano"), 10),
    (149665, tx("Pipe Organ"), 10),
    (16703, tx("Programming"), 10),
    (16710, tx("Rocket Science"), 10),
    (137811, tx("Singing"), 10),
    (161190, tx("Veterinarian"), 10),
    (16712, tx("Video Gaming"), 10),
    (16713, tx("Violin"), 10),
    (117858, tx("Wellness"), 10),
    (16714, tx("Writing"), 10),
    (128145, tx("Dancing"), 5),
    (234806, tx("Juice Fizzing"), 5),
    (174687, tx("Selvadoradian Culture"), 5),
    (192655, tx("Media Production"), 5),
];

/// Skills that are shown (level only) but not offered for editing: their highest level
/// isn't marked in their tuning id lists.
pub const OTHER_SKILLS: &[(u64, &str)] = &[
    (322708, tx("Horse Riding")),
    (239521, tx("Knitting")),
    (259758, tx("Cross-Stitch")),
    (245639, tx("Rock Climbing")),
    (245613, tx("Skiing")),
    (246054, tx("Snowboarding")),
    (217413, tx("Robotics")),
    (221014, tx("Research & Debate")),
    (274197, tx("Entrepreneur")),
    (161220, tx("Pet Training")),
    (158659, tx("Bowling")),
    (315761, tx("Nectar Making")),
];

/// Personality traits shown by name. Hidden traits (gender options, life stage, reward and
/// story traits) aren't listed.
pub const TRAITS: &[(u64, &str)] = &[
    (27419, tx("Active")),
    (252085, tx("Adventurous")),
    (16823, tx("Ambitious")),
    (257365, tx("Animal Enthusiast")),
    (27918, tx("Art Lover")),
    (27916, tx("Bookworm")),
    (16826, tx("Bro")),
    (157978, tx("Cat Lover")),
    (9322, tx("Cheerful")),
    (204492, tx("Child of the Islands")),
    (16830, tx("Childish")),
    (16832, tx("Clumsy")),
    (16850, tx("Creative")),
    (126088, tx("Dance Machine")),
    (157979, tx("Dog Lover")),
    (16848, tx("Erratic")),
    (16836, tx("Evil")),
    (16838, tx("Family-Oriented")),
    (234414, tx("Freegan")),
    (27176, tx("Foodie")),
    (16841, tx("Geek")),
    (27917, tx("Genius")),
    (9332, tx("Gloomy")),
    (16843, tx("Glutton")),
    (27915, tx("Good")),
    (9337, tx("Goofball")),
    (231699, tx("Green Fiend")),
    (16844, tx("Hates Children")),
    (272336, tx("High-Maintenance")),
    (320965, tx("Horse Lover")),
    (16845, tx("Hot-Headed")),
    (124879, tx("Jealous")),
    (131783, tx("Kleptomaniac")),
    (257367, tx("Lactose Intolerant")),
    (9599, tx("Lazy")),
    (9602, tx("Loner")),
    (27914, tx("Loves the Outdoors")),
    (311267, tx("Loyal")),
    (230745, tx("Maker")),
    (27913, tx("Materialistic")),
    (16857, tx("Mean")),
    (9604, tx("Music Lover")),
    (16858, tx("Neat")),
    (16833, tx("Noncommittal")),
    (29571, tx("Outgoing")),
    (284113, tx("Overachiever")),
    (203542, tx("Paranoid")),
    (284112, tx("Party Animal")),
    (9617, tx("Perfectionist")),
    (251970, tx("Proper")),
    (320988, tx("Rancher")),
    (232692, tx("Recycle Disciple")),
    (27454, tx("Romantic")),
    (16824, tx("Self-Assured")),
    (16860, tx("Slob")),
    (9620, tx("Snob")),
    (272629, tx("Socially Awkward")),
    (102336, tx("Squeamish")),
    (132589, tx("Unflirty")),
    (132627, tx("Vegetarian")),
];

/// Careers shown by name (the active jobs; school, part-time and town jobs aren't listed).
pub const CAREERS: &[(u64, &str)] = &[
    (189135, tx("Actor")),
    (12893, tx("Astronaut")),
    (106458, tx("Athlete")),
    (106460, tx("Business")),
    (232767, tx("Civil Designer")),
    (204960, tx("Conservationist")),
    (136115, tx("Critic")),
    (27927, tx("Criminal")),
    (9231, tx("Culinary")),
    (106132, tx("Detective")),
    (107230, tx("Doctor")),
    (219591, tx("Education")),
    (217872, tx("Engineer")),
    (27929, tx("Entertainer")),
    (186159, tx("Gardener")),
    (257934, tx("Interior Decorator")),
    (223298, tx("Law")),
    (202483, tx("Military")),
    (27930, tx("Painter")),
    (135201, tx("Politician")),
    (248315, tx("Salaryperson")),
    (107255, tx("Scientist")),
    (27931, tx("Secret Agent")),
    (135363, tx("Social Media")),
    (193202, tx("Style Influencer")),
    (27932, tx("Tech Guru")),
    (27933, tx("Writer")),
];

fn name_of<T: Copy>(list: &[(u64, &'static str, T)], id: u64) -> Option<(&'static str, T)> {
    list.iter().find(|x| x.0 == id).map(|x| (x.1, x.2))
}

fn name2(list: &[(u64, &'static str)], id: u64) -> Option<&'static str> {
    list.iter().find(|x| x.0 == id).map(|x| x.1)
}

/// Pairs of traits the game never gives one Sim together.
const TRAIT_CONFLICTS: &[(u64, u64)] = &[
    (27915, 16836),  // Good, Evil
    (16858, 16860),  // Neat, Slob
    (9322, 9332),    // Cheerful, Gloomy
    (27419, 9599),   // Active, Lazy
    (29571, 9602),   // Outgoing, Loner
    (16838, 16844),  // Family-Oriented, Hates Children
    (27454, 132589), // Romantic, Unflirty
];

/// Teens, young adults, adults and elders: the ages whose personality traits can be swapped
/// (children and younger have traits of their own).
fn trait_age(age: u32) -> bool {
    matches!(age, 8 | 16 | 32 | 64)
}

/// Why a Sim's new trait list can't be saved, if it can't: every changed trait must be a
/// personality trait swapped for another, with no trait twice and no pair the game forbids.
fn trait_problem(age: u32, was: &[u64], now: &[u64]) -> Option<&'static str> {
    if was.len() != now.len() {
        return Some("traits can't be added or removed");
    }
    if !trait_age(age) {
        return Some("only a teen's or grown-up's traits can be changed");
    }
    let personal = |t: &u64| TRAITS.iter().any(|x| x.0 == *t);
    if was.iter().zip(now).any(|(a, b)| a != b && !(personal(a) && personal(b))) {
        return Some("only personality traits can be swapped");
    }
    if now.iter().enumerate().any(|(i, t)| now[..i].contains(t)) {
        return Some("a Sim can't have the same trait twice");
    }
    let new = |t: &u64| now.contains(t) && !was.contains(t);
    if TRAIT_CONFLICTS.iter().any(|(a, b)| now.contains(a) && now.contains(b) && (new(a) || new(b))) {
        return Some("two of the traits rule each other out");
    }
    None
}

/// The save message with the trait list of each Sim in `changed` (its index among the Sims,
/// its new trait ids) written again, and every length around it.
fn put_traits(body: &[u8], changed: &HashMap<usize, Vec<u64>>) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(body.len() + 64);
    let mut k = 0;
    for f in &fields(body)? {
        let sim = if f.num == 6 && f.wire == 2 { fields(f.bytes) } else { None };
        let Some(sf) = sim else {
            encode(f.num, f.wire, f.varint, f.bytes, &mut out);
            continue;
        };
        let new = changed.get(&k);
        k += 1;
        let Some(new) = new else {
            encode(f.num, f.wire, f.varint, f.bytes, &mut out);
            continue;
        };
        let mut packed = vec![];
        for &t in new {
            put_varint(&mut packed, t);
        }
        let mut sim_out = vec![];
        let mut done = false;
        for x in &sf {
            if !(x.num == 30 && x.wire == 2) {
                encode(x.num, x.wire, x.varint, x.bytes, &mut sim_out);
                continue;
            }
            let mut attrs = vec![];
            for a in &fields(x.bytes)? {
                if !(a.num == 10 && a.wire == 2) || done {
                    encode(a.num, a.wire, a.varint, a.bytes, &mut attrs);
                    continue;
                }
                let mut tracker = vec![];
                let mut put = false;
                for t in &fields(a.bytes)? {
                    if t.num != 1 {
                        encode(t.num, t.wire, t.varint, t.bytes, &mut tracker);
                    } else if !put {
                        encode(1, 2, 0, &packed, &mut tracker);
                        put = true;
                    }
                }
                if !put {
                    return None;
                }
                encode(10, 2, 0, &tracker, &mut attrs);
                done = true;
            }
            encode(30, 2, 0, &attrs, &mut sim_out);
        }
        if !done {
            return None;
        }
        encode(6, 2, 0, &sim_out, &mut out);
    }
    Some(out)
}

/// The level a skill is at with `points` (1 to 10).
pub fn level(points: f32) -> u8 {
    LEVELS.iter().filter(|&&t| points >= t).count().max(1) as u8
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o.checked_add(4)?)?.try_into().ok()?))
}

struct Entry {
    at: usize,
    ty: u32,
    offset: usize,
    size: usize,
    mem: usize,
    comp: u16,
}

/// The index: its entries, its offset and the length of one entry.
fn index(d: &[u8]) -> Option<(Vec<Entry>, usize, usize)> {
    if d.len() < HEAD || &d[..4] != b"DBPF" || u32_at(d, 4)? != 2 || u32_at(d, 8)? != 1 {
        return None;
    }
    let (n, size, off) = (u32_at(d, 36)? as usize, u32_at(d, 44)? as usize, u32_at(d, 64)? as usize);
    let flags = u32_at(d, off)?;
    if flags > 0xF || off.checked_add(size)? > d.len() {
        return None;
    }
    let shared = flags.count_ones() as usize;
    let own = 4 - shared;
    let per = own * 4 + 16;
    if size != 4 + shared * 4 + per.checked_mul(n)? {
        return None;
    }
    let shared_ty = if flags & 1 != 0 { Some(u32_at(d, off + 4)?) } else { None };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let b = off + 4 + shared * 4 + per * i;
        let w = b + own * 4;
        let e = Entry {
            at: b,
            ty: match shared_ty {
                Some(t) => t,
                None => u32_at(d, b)?,
            },
            offset: u32_at(d, w)? as usize,
            size: (u32_at(d, w + 4)? & 0x7FFF_FFFF) as usize,
            mem: u32_at(d, w + 8)? as usize,
            comp: u16::from_le_bytes(d.get(w + 12..w + 14)?.try_into().ok()?),
        };
        if e.offset.checked_add(e.size)? > d.len() {
            return None;
        }
        out.push(e);
    }
    Some((out, off, per))
}

fn save_bytes(d: &[u8], e: &Entry) -> Option<Vec<u8>> {
    let raw = d.get(e.offset..e.offset.checked_add(e.size)?)?;
    match e.comp {
        0 => Some(raw.to_vec()),
        0xFFFF => qfs(raw),
        _ => None,
    }
}

// ---- protobuf helpers

fn varint(b: &[u8], p: &mut usize) -> Option<u64> {
    let (mut r, mut s) = (0u64, 0);
    loop {
        let c = *b.get(*p)?;
        *p += 1;
        r |= ((c & 0x7F) as u64).checked_shl(s)?;
        if c < 0x80 {
            return Some(r);
        }
        s += 7;
        if s > 63 {
            return None;
        }
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// One protobuf field: number, wire type, the value (varint, or the fixed bytes or payload,
/// which start at `at` in the parsed buffer).
struct Field<'a> {
    num: u32,
    wire: u8,
    varint: u64,
    bytes: &'a [u8],
    at: usize,
}

fn fields(b: &[u8]) -> Option<Vec<Field<'_>>> {
    let mut p = 0;
    let mut out = vec![];
    while p < b.len() {
        let k = varint(b, &mut p)?;
        let (num, wire) = ((k >> 3) as u32, (k & 7) as u8);
        let mut f = Field { num, wire, varint: 0, bytes: &[], at: p };
        match wire {
            0 => f.varint = varint(b, &mut p)?,
            1 | 5 => {
                let n = if wire == 1 { 8 } else { 4 };
                f.bytes = b.get(p..p + n)?;
                p += n;
            }
            2 => {
                let l = varint(b, &mut p)? as usize;
                f.at = p;
                f.bytes = b.get(p..p.checked_add(l)?)?;
                p += l;
            }
            _ => return None,
        }
        out.push(f);
    }
    Some(out)
}

fn encode(num: u32, wire: u8, varint: u64, bytes: &[u8], out: &mut Vec<u8>) {
    put_varint(out, (num as u64) << 3 | wire as u64);
    match wire {
        0 => put_varint(out, varint),
        2 => {
            put_varint(out, bytes.len() as u64);
            out.extend(bytes);
        }
        _ => out.extend(bytes),
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn get<'a, 'b>(fs: &'b [Field<'a>], n: u32) -> Option<&'b Field<'a>> {
    fs.iter().find(|f| f.num == n)
}

// ---- where things are in the save message

/// A float in the save message: its tuning id and where its four bytes are.
struct Spot {
    id: u64,
    at: usize,
    value: f32,
}

#[derive(Default)]
struct SimAt {
    household: [u8; 8],
    age: u32,
    gender: u32,
    first: Vec<u8>,
    last: Vec<u8>,
    needs: Vec<Spot>,
    skills: Vec<Spot>,
    traits: Vec<u64>,
    careers: Vec<(u64, u32)>,
}

/// The `(id, value)` entries of a tracker message (field 1 repeated), with the value's offset.
fn spots(b: &[u8], base: usize, keep: impl Fn(u64) -> bool) -> Vec<Spot> {
    let mut out = vec![];
    let Some(list) = fields(b) else { return out };
    for e in list.iter().filter(|f| f.num == 1 && f.wire == 2) {
        let Some(fs) = fields(e.bytes) else { continue };
        let (Some(id), Some(v)) = (get(&fs, 1), get(&fs, 2)) else { continue };
        if id.wire != 0 || v.wire != 5 || !keep(id.varint) {
            continue;
        }
        let value = f32::from_le_bytes(v.bytes.try_into().unwrap_or([0; 4]));
        if value.is_finite() {
            out.push(Spot { id: id.varint, at: base + e.at + v.at, value });
        }
    }
    out
}

fn sim_at(b: &[u8], base: usize) -> Option<SimAt> {
    let fs = fields(b)?;
    let mut s = SimAt {
        household: get(&fs, 4).and_then(|f| f.bytes.try_into().ok()).unwrap_or([0; 8]),
        age: get(&fs, 8).map_or(0, |f| f.varint as u32),
        gender: get(&fs, 7).map_or(0, |f| f.varint as u32),
        first: get(&fs, 5).map_or(vec![], |f| f.bytes.to_vec()),
        last: get(&fs, 6).map_or(vec![], |f| f.bytes.to_vec()),
        ..Default::default()
    };
    let Some(a) = fs.iter().find(|f| f.num == 30 && f.wire == 2) else { return Some(s) };
    let abase = base + a.at;
    for t in fields(a.bytes).unwrap_or_default() {
        if t.wire != 2 {
            continue;
        }
        match t.num {
            2 => s.needs = spots(t.bytes, abase + t.at, |id| NEEDS.iter().any(|n| n.0 == id)),
            13 => s.skills = spots(t.bytes, abase + t.at, |_| true),
            10 => {
                for f in fields(t.bytes).unwrap_or_default().iter().filter(|f| f.num == 1) {
                    match f.wire {
                        2 => {
                            let mut p = 0;
                            while p < f.bytes.len() {
                                let Some(x) = varint(f.bytes, &mut p) else { break };
                                s.traits.push(x);
                            }
                        }
                        0 => s.traits.push(f.varint),
                        _ => {}
                    }
                }
            }
            12 => {
                for c in fields(t.bytes).unwrap_or_default().iter().filter(|f| f.num == 1 && f.wire == 2) {
                    let cf = fields(c.bytes).unwrap_or_default();
                    if let Some(id) = get(&cf, 1) {
                        s.careers.push((id.varint, get(&cf, 4).map_or(0, |f| f.varint as u32)));
                    }
                }
            }
            _ => {}
        }
    }
    Some(s)
}

fn sims_at(body: &[u8]) -> Option<Vec<SimAt>> {
    let top = fields(body)?;
    Some(top.iter().filter(|f| f.num == 6 && f.wire == 2).filter_map(|f| sim_at(f.bytes, f.at)).collect())
}

// ---- the flat form

pub fn looks_package(d: &[u8]) -> bool {
    index(d).is_some_and(|(es, _, _)| es.iter().any(|e| e.ty == SAVE && e.mem > 1000))
}

fn put_str(out: &mut Vec<u8>, t: &[u8]) {
    let t = &t[..t.len().min(u16::MAX as usize)];
    out.extend((t.len() as u16).to_le_bytes());
    out.extend(t);
}

fn body_of(d: &[u8]) -> Option<Vec<u8>> {
    let (es, _, _) = index(d)?;
    save_bytes(d, es.iter().find(|e| e.ty == SAVE)?)
}

pub fn flatten(d: &[u8]) -> Option<Vec<u8>> {
    flat_of(&body_of(d)?)
}

fn flat_of(body: &[u8]) -> Option<Vec<u8>> {
    let top = fields(body)?;
    let mut out = FLAT.to_vec();
    let hh: Vec<Vec<Field>> = top.iter().filter(|f| f.num == 5 && f.wire == 2).filter_map(|f| fields(f.bytes)).collect();
    out.extend((hh.len() as u32).to_le_bytes());
    for h in &hh {
        out.extend((get(h, 5).map_or(0, |f| f.varint).min(u32::MAX as u64) as u32).to_le_bytes());
        out.extend(get(h, 2).filter(|f| f.bytes.len() == 8).map_or(&[0u8; 8][..], |f| f.bytes));
        put_str(&mut out, get(h, 3).map_or(&[][..], |f| f.bytes));
    }
    let sims = sims_at(body)?;
    out.extend((sims.len() as u32).to_le_bytes());
    for s in &sims {
        out.extend(s.household);
        out.extend(s.age.to_le_bytes());
        out.extend(s.gender.to_le_bytes());
        put_str(&mut out, &s.first);
        put_str(&mut out, &s.last);
        out.extend((s.needs.len() as u16).to_le_bytes());
        for n in &s.needs {
            out.extend(n.id.to_le_bytes());
            out.extend(n.value.to_le_bytes());
        }
        out.extend((s.skills.len() as u16).to_le_bytes());
        for k in &s.skills {
            out.extend(k.id.to_le_bytes());
            out.extend(k.value.to_le_bytes());
            out.push(level(k.value));
        }
        out.extend((s.traits.len() as u16).to_le_bytes());
        for t in &s.traits {
            out.extend(t.to_le_bytes());
        }
        out.extend((s.careers.len() as u16).to_le_bytes());
        for (c, l) in &s.careers {
            out.extend(c.to_le_bytes());
            out.extend(l.to_le_bytes());
        }
    }
    Some(out)
}

pub fn looks(d: &[u8]) -> bool {
    d.starts_with(FLAT) && d.len() >= 12
}

/// The flat form read back: offsets of each editable value.
struct FlatHouse {
    money_at: usize,
    id: u64,
    name: String,
}

struct FlatSim {
    household: u64,
    age: u32,
    gender: u32,
    first: String,
    last: String,
    /// (id, offset of the f32 value)
    needs: Vec<(u64, usize)>,
    /// (id, offset of the f32 points, offset of the u8 level)
    skills: Vec<(u64, usize, usize)>,
    /// (id, offset of the u64 id)
    traits: Vec<(u64, usize)>,
    careers: Vec<(u64, u32)>,
}

struct Reader<'a> {
    d: &'a [u8],
    p: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.d.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(s)
    }
    fn u16(&mut self) -> Option<usize> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u16()?;
        Some(text(self.take(n)?))
    }
}

fn read_flat(d: &[u8]) -> Option<(Vec<FlatHouse>, Vec<FlatSim>)> {
    if !looks(d) {
        return None;
    }
    let mut r = Reader { d, p: 4 };
    let nh = r.u32()? as usize;
    let mut hs = Vec::with_capacity(nh.min(1 << 16));
    for _ in 0..nh {
        let money_at = r.p;
        r.u32()?;
        let id = r.u64()?;
        hs.push(FlatHouse { money_at, id, name: r.str()? });
    }
    let ns = r.u32()? as usize;
    let mut ss = Vec::with_capacity(ns.min(1 << 16));
    for _ in 0..ns {
        let household = r.u64()?;
        let (age, gender) = (r.u32()?, r.u32()?);
        let (first, last) = (r.str()?, r.str()?);
        let mut s = FlatSim { household, age, gender, first, last, needs: vec![], skills: vec![], traits: vec![], careers: vec![] };
        for _ in 0..r.u16()? {
            let id = r.u64()?;
            s.needs.push((id, r.p));
            r.u32()?;
        }
        for _ in 0..r.u16()? {
            let id = r.u64()?;
            let at = r.p;
            r.u32()?;
            s.skills.push((id, at, r.p));
            r.take(1)?;
        }
        for _ in 0..r.u16()? {
            let at = r.p;
            s.traits.push((r.u64()?, at));
        }
        for _ in 0..r.u16()? {
            let c = r.u64()?;
            s.careers.push((c, r.u32()?));
        }
        ss.push(s);
    }
    Some((hs, ss))
}

fn age(v: u32) -> &'static str {
    match v {
        1 => tx("Baby"),
        2 => tx("Toddler"),
        4 => tx("Child"),
        8 => tx("Teen"),
        16 => tx("Young adult"),
        32 => tx("Adult"),
        64 => tx("Elder"),
        128 => tx("Infant"),
        _ => tx("Unknown age"),
    }
}

/// Labels made unique by adding a number to repeats.
fn unique(used: &mut HashSet<String>, label: String, n: usize) -> String {
    if used.insert(label.clone()) {
        return label;
    }
    let mut n = n;
    loop {
        let l = format!("{label} ({n})");
        if used.insert(l.clone()) {
            return l;
        }
        n += 1;
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (hs, ss) = read_flat(d).ok_or("damaged Sims 4 data")?;
    let f32_at = |o: usize| f32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let mut by_house: HashMap<u64, Vec<&FlatSim>> = HashMap::new();
    for s in &ss {
        by_house.entry(s.household).or_default().push(s);
    }
    let mut b = Builder::new(d);
    let mut used = HashSet::new();
    let mut trait_options: Vec<(String, u64)> = TRAITS.iter().map(|&(id, n)| (n.to_string(), id)).collect();
    trait_options.sort();
    for (i, h) in hs.iter().enumerate() {
        let label = unique(&mut used, if h.name.is_empty() { format!("Household {}", i + 1) } else { h.name.clone() }, i + 1);
        b.ranged(&["Households", &label, "Funds"], h.money_at, Kind::U32, 0, 99_999_999);
        let mut names = HashSet::new();
        for (n, s) in by_house.get(&h.id).map_or(&[][..], |v| v.as_slice()).iter().enumerate() {
            let who = format!("{} {}", s.first, s.last).trim().to_string();
            let who = unique(&mut names, if who.is_empty() { format!("Sim {}", n + 1) } else { who }, n + 1);
            let base = ["Households", &label, "Sims", &who];
            fn at<'a>(base: &[&'a str], k: &'a str) -> Vec<&'a str> {
                base.iter().copied().chain([k]).collect()
            }
            b.info(&at(&base, "Age"), age(s.age));
            match s.gender {
                4096 => b.info(&at(&base, "Gender"), tx("Male")),
                8192 => b.info(&at(&base, "Gender"), tx("Female")),
                _ => {}
            }
            if trait_age(s.age) {
                let mut n = 0;
                for &(t, o) in &s.traits {
                    if name2(TRAITS, t).is_some() {
                        n += 1;
                        let k = format!("Trait {n}");
                        b.pick(&[&base[..], &["Traits", &k]].concat(), o, Kind::U64, &trait_options);
                    }
                }
            } else {
                let traits: Vec<&str> = s.traits.iter().filter_map(|&(t, _)| name2(TRAITS, t)).collect();
                if !traits.is_empty() {
                    b.info(&at(&base, "Traits"), traits.join(", "));
                }
            }
            let jobs: Vec<String> = s.careers.iter().filter_map(|&(c, l)| name2(CAREERS, c).map(|n| format!("{n}|{l}"))).collect();
            if !jobs.is_empty() {
                b.info(&at(&base, "Careers"), jobs.join(", "));
            }
            for &(id, o) in &s.needs {
                if let Some(name) = name2(NEEDS, id) {
                    b.ranged(&[&base[..], &["Needs", name]].concat(), o, Kind::F32Int, -100, 100);
                }
            }
            let mut other = vec![];
            for &(id, p, l) in &s.skills {
                if let Some((name, max)) = name_of(SKILLS, id) {
                    b.ranged(&[&base[..], &["Skills", name]].concat(), l, Kind::U8, 1, max as i64);
                } else if let Some(name) = name2(OTHER_SKILLS, id) {
                    other.push(format!("{name}|{}", level(f32_at(p))));
                }
            }
            if !other.is_empty() {
                b.info(&at(&base, "Other skills"), other.join(", "));
            }
        }
    }
    Ok(b.finish(KIND, Checksum::None).with_note(tx("Household funds, needs and skill levels are saved back into the game data, which is stored uncompressed in the package (it gets bigger). Close the game first. A teen's or grown-up's personality traits can be swapped for others (pick only traits from packs you have); jobs are shown but not changed.")))
}

/// Skill level of `max` for the skill `name` (an English name from `SKILLS`).
pub fn skill_max(name: &str) -> u8 {
    SKILLS.iter().find(|s| s.1 == name).map_or(10, |s| s.2)
}

pub fn rebuild(original: &[u8], flat: &[u8]) -> Result<Vec<u8>, String> {
    let (es, ioff, per) = index(original).ok_or("the package changed")?;
    let e = es.iter().find(|e| e.ty == SAVE).ok_or("the save data is missing")?;
    let mut body = save_bytes(original, e).ok_or("the save data can't be read")?;
    let old = flat_of(&body).ok_or("the save data can't be read")?;
    if old == flat {
        return Ok(original.to_vec());
    }
    let damaged = || "the save data is damaged".to_string();
    let (oh, os) = read_flat(&old).ok_or_else(damaged)?;
    let (nh, ns) = read_flat(flat).ok_or_else(damaged)?;
    if oh.len() != nh.len() || os.len() != ns.len() {
        return Err("households and Sims can't be added or removed".into());
    }
    let sims = sims_at(&body).ok_or_else(damaged)?;
    let u32_of = |d: &[u8], o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    // Needs and skills: the four bytes of each changed value, in place.
    for ((a, b), at) in os.iter().zip(&ns).zip(&sims) {
        if a.needs.len() != b.needs.len() || a.skills.len() != b.skills.len() || a.needs.len() != at.needs.len() || a.skills.len() != at.skills.len() {
            return Err(damaged());
        }
        for ((x, y), spot) in a.needs.iter().zip(&b.needs).zip(&at.needs) {
            let v = u32_of(flat, y.1);
            if v != u32_of(&old, x.1) {
                let f = f32::from_bits(v);
                if !f.is_finite() {
                    return Err(damaged());
                }
                body[spot.at..spot.at + 4].copy_from_slice(&f.clamp(-100.0, 100.0).to_le_bytes());
            }
        }
        for ((x, y), spot) in a.skills.iter().zip(&b.skills).zip(&at.skills) {
            let (was, now) = (old[x.2], flat[y.2]);
            if was != now && (1..=10).contains(&now) {
                body[spot.at..spot.at + 4].copy_from_slice(&LEVELS[now as usize - 1].to_le_bytes());
            }
        }
    }
    // Traits: the trait list of each Sim whose traits changed is written again.
    let ids = |v: &[(u64, usize)]| -> Vec<u64> { v.iter().map(|t| t.0).collect() };
    let mut changed = HashMap::new();
    for (i, (a, b)) in os.iter().zip(&ns).enumerate() {
        let (was, now) = (ids(&a.traits), ids(&b.traits));
        if was != now {
            if let Some(why) = trait_problem(a.age, &was, &now) {
                return Err(format!("{} {}: {why}", b.first, b.last).trim_start().to_string());
            }
            changed.insert(i, now);
        }
    }
    if !changed.is_empty() {
        body = put_traits(&body, &changed).ok_or_else(damaged)?;
    }
    // Funds: the household messages whose funds changed are written again.
    let money: Vec<(u32, u32)> = oh.iter().zip(&nh).map(|(a, b)| (u32_of(&old, a.money_at), u32_of(flat, b.money_at))).collect();
    if money.iter().any(|(a, b)| a != b) {
        let top = fields(&body).ok_or_else(damaged)?;
        let mut out = Vec::with_capacity(body.len() + 64);
        let mut k = 0;
        for f in &top {
            let hf = if f.num == 5 && f.wire == 2 { fields(f.bytes) } else { None };
            match hf {
                Some(hf) => {
                    let (was, now) = *money.get(k).ok_or_else(damaged)?;
                    k += 1;
                    if was == now {
                        encode(f.num, f.wire, f.varint, f.bytes, &mut out);
                        continue;
                    }
                    let mut inner = vec![];
                    for x in &hf {
                        let v = if x.num == 5 && x.wire == 0 { now as u64 } else { x.varint };
                        encode(x.num, x.wire, v, x.bytes, &mut inner);
                    }
                    encode(5, 2, 0, &inner, &mut out);
                }
                None => encode(f.num, f.wire, f.varint, f.bytes, &mut out),
            }
        }
        body = out;
    }
    // Read back: what the new save shows must be what was asked for.
    let back = flat_of(&body).ok_or("the edited save can't be read back")?;
    let (bh, bs) = read_flat(&back).ok_or("the edited save can't be read back")?;
    let same_money = bh.iter().zip(&nh).all(|(a, b)| u32_of(&back, a.money_at) == u32_of(flat, b.money_at));
    let same_sims = bs.iter().zip(&ns).zip(&os).all(|((a, b), o)| {
        a.needs.iter().zip(&b.needs).zip(&o.needs).all(|((x, y), z)| {
            let (now, was) = (u32_of(flat, y.1), u32_of(&old, z.1));
            let want = if now == was { was } else { f32::from_bits(now).clamp(-100.0, 100.0).to_bits() };
            u32_of(&back, x.1) == want
        }) && a.skills.iter().zip(&b.skills).all(|(x, y)| back[x.2] == flat[y.2])
            && ids(&a.traits) == ids(&b.traits)
    });
    if bh.len() != nh.len() || bs.len() != ns.len() || !same_money || !same_sims {
        return Err("the edited save didn't read back as expected; nothing was written".into());
    }
    // The package: the header, every resource in order (the save stored uncompressed), the index.
    let first = es.first().map_or(ioff, |e| e.at);
    let mut out = original[..HEAD].to_vec();
    let mut idx = original[ioff..first].to_vec();
    for x in &es {
        let (slice, mem, comp): (&[u8], usize, u16) =
            if x.at == e.at { (&body, body.len(), 0) } else { (&original[x.offset..x.offset + x.size], x.mem, x.comp) };
        let off = out.len();
        out.extend_from_slice(slice);
        let mut ent = original[x.at..x.at + per].to_vec();
        let w = per - 16;
        ent[w..w + 4].copy_from_slice(&(off as u32).to_le_bytes());
        ent[w + 4..w + 8].copy_from_slice(&(slice.len() as u32 | 0x8000_0000).to_le_bytes());
        ent[w + 8..w + 12].copy_from_slice(&(mem as u32).to_le_bytes());
        ent[w + 12..w + 14].copy_from_slice(&comp.to_le_bytes());
        idx.extend(ent);
    }
    let at = out.len();
    out.extend(idx);
    if out.len() > u32::MAX as usize {
        return Err("the save is too big".into());
    }
    out[64..68].copy_from_slice(&(at as u32).to_le_bytes());
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value;

    fn fld(num: u32, wire: u8, v: u64, bytes: &[u8]) -> Vec<u8> {
        let mut o = vec![];
        encode(num, wire, v, bytes, &mut o);
        o
    }

    fn stat(id: u64, v: f32) -> Vec<u8> {
        let mut e = fld(1, 0, id, &[]);
        e.extend(fld(2, 5, 0, &v.to_le_bytes()));
        fld(1, 2, 0, &e)
    }

    /// A package with one household (Goth, 20,000) and Bella, who has two needs, two skills
    /// (Painting 7,300 points: level 4; Knitting), two traits and a job. `flags` picks the
    /// index layout (2: the group is written once for every entry).
    pub(crate) fn package_with(flags: u32) -> Vec<u8> {
        let mut hh = fld(2, 1, 0, &7u64.to_le_bytes());
        hh.extend(fld(3, 2, 0, b"Goth"));
        hh.extend(fld(5, 0, 20_000, &[]));
        let mut needs = stat(16656, 54.5);
        needs.extend(stat(16654, -20.0));
        needs.extend(stat(99, 1.0));
        let mut skills = stat(16708, 7300.0);
        skills.extend(stat(239521, 12_580.0));
        let mut traits = vec![];
        for t in [9322u64, 27917, 1] {
            put_varint(&mut traits, t);
        }
        let mut job = fld(1, 0, 9231, &[]);
        job.extend(fld(4, 0, 3, &[]));
        let mut attrs = fld(2, 2, 0, &needs);
        attrs.extend(fld(10, 2, 0, &fld(1, 2, 0, &traits)));
        attrs.extend(fld(12, 2, 0, &fld(1, 2, 0, &job)));
        attrs.extend(fld(13, 2, 0, &skills));
        let mut sim = fld(1, 1, 0, &9u64.to_le_bytes());
        sim.extend(fld(4, 1, 0, &7u64.to_le_bytes()));
        sim.extend(fld(5, 2, 0, b"Bella"));
        sim.extend(fld(6, 2, 0, b"Goth"));
        sim.extend(fld(7, 0, 8192, &[]));
        sim.extend(fld(8, 0, 16, &[]));
        sim.extend(fld(30, 2, 0, &attrs));
        let mut valid = fld(5, 2, 0, &hh);
        valid.extend(fld(6, 2, 0, &sim));
        for _ in 0..400 {
            valid.extend(fld(99, 0, 1, &[]));
        }
        let mut d = b"DBPF".to_vec();
        d.extend([2, 0, 0, 0, 1, 0, 0, 0]);
        d.resize(HEAD, 0);
        let other = b"another resource".to_vec();
        let resources = [(0x0Du32, valid.clone()), (0x1234u32, other)];
        let mut at = vec![];
        for (_, r) in &resources {
            at.push(d.len());
            d.extend(r);
        }
        let ioff = d.len();
        d.extend(flags.to_le_bytes());
        if flags & 2 != 0 {
            d.extend(0u32.to_le_bytes());
        }
        for (i, (ty, r)) in resources.iter().enumerate() {
            d.extend(ty.to_le_bytes());
            if flags & 2 == 0 {
                d.extend(0u32.to_le_bytes());
            }
            d.extend(0u32.to_le_bytes());
            d.extend((i as u32).to_le_bytes());
            d.extend((at[i] as u32).to_le_bytes());
            d.extend((r.len() as u32 | 0x8000_0000).to_le_bytes());
            d.extend((r.len() as u32).to_le_bytes());
            d.extend(0u16.to_le_bytes());
            d.extend(1u16.to_le_bytes());
        }
        let size = d.len() - ioff;
        d[36..40].copy_from_slice(&(resources.len() as u32).to_le_bytes());
        d[44..48].copy_from_slice(&(size as u32).to_le_bytes());
        d[64..68].copy_from_slice(&(ioff as u32).to_le_bytes());
        d
    }

    pub(crate) fn package() -> Vec<u8> {
        package_with(0)
    }

    const BELLA: &str = "/Households/Goth/Sims/Bella Goth";

    #[test]
    fn reads_edits_and_rebuilds() {
        for flags in [0, 2] {
            let d = package_with(flags);
            assert!(looks_package(&d));
            let f = flatten(&d).unwrap();
            let mut doc = parse(&f).unwrap();
            let v = |doc: &TreeDoc, p: &str| doc.view.pointer(p).cloned();
            assert_eq!(v(&doc, "/Households/Goth/Funds"), Some(Value::from(20_000)));
            assert_eq!(v(&doc, &format!("{BELLA}/Age")), Some(Value::from("Young adult")));
            assert_eq!(v(&doc, &format!("{BELLA}/Needs/Hunger")), Some(Value::from(54)));
            assert_eq!(v(&doc, &format!("{BELLA}/Needs/Energy")), Some(Value::from(-20)));
            assert_eq!(v(&doc, &format!("{BELLA}/Skills/Painting")), Some(Value::from(4)));
            assert_eq!(v(&doc, &format!("{BELLA}/Other skills")), Some(Value::from("Knitting|5")));
            assert_eq!(v(&doc, &format!("{BELLA}/Traits/Trait 1")), Some(Value::from("Cheerful")));
            assert_eq!(v(&doc, &format!("{BELLA}/Traits/Trait 2")), Some(Value::from("Genius")));
            assert_eq!(v(&doc, &format!("{BELLA}/Careers")), Some(Value::from("Culinary|3")));
            assert_eq!(rebuild(&d, &doc.to_bytes().unwrap()).unwrap(), d);

            doc.set(&format!("{BELLA}/Needs/Energy"), Value::from(100)).unwrap();
            doc.set(&format!("{BELLA}/Skills/Painting"), Value::from(10)).unwrap();
            let out = rebuild(&d, &doc.to_bytes().unwrap()).unwrap();
            // In-place edits: same length, only the two floats differ inside the save.
            let (a, b) = (body_of(&d).unwrap(), body_of(&out).unwrap());
            assert_eq!(a.len(), b.len());
            assert_eq!(a.iter().zip(&b).filter(|(x, y)| x != y).count() <= 8, true);
            let again = parse(&flatten(&out).unwrap()).unwrap();
            assert_eq!(v(&again, &format!("{BELLA}/Needs/Energy")), Some(Value::from(100)));
            assert_eq!(v(&again, &format!("{BELLA}/Needs/Hunger")), Some(Value::from(54)));
            // The unchanged need keeps its exact value.
            assert_eq!(&b[a.windows(4).position(|w| w == 54.5f32.to_le_bytes()).unwrap()..][..4], &54.5f32.to_le_bytes());
            assert_eq!(v(&again, &format!("{BELLA}/Skills/Painting")), Some(Value::from(10)));

            doc.set("/Households/Goth/Funds", Value::from(99_999_999)).unwrap();
            let out = rebuild(&d, &doc.to_bytes().unwrap()).unwrap();
            let again = parse(&flatten(&out).unwrap()).unwrap();
            assert_eq!(v(&again, "/Households/Goth/Funds"), Some(Value::from(99_999_999)));
            assert_eq!(v(&again, &format!("{BELLA}/Skills/Painting")), Some(Value::from(10)));
            assert_eq!(v(&again, &format!("{BELLA}/Traits/Trait 2")), Some(Value::from("Genius")));
            // The other resource is copied unchanged.
            let (x, _, _) = index(&out).unwrap();
            assert_eq!(&out[x[1].offset..x[1].offset + x[1].size], b"another resource");
        }
    }

    #[test]
    fn a_trait_is_swapped_for_another() {
        let d = package();
        let mut doc = parse(&flatten(&d).unwrap()).unwrap();
        let v = |doc: &TreeDoc, p: &str| doc.view.pointer(p).cloned();
        // Cheerful (two bytes) becomes Bookworm (three bytes): every length around it grows.
        doc.set(&format!("{BELLA}/Traits/Trait 1"), Value::from("Bookworm")).unwrap();
        doc.set("/Households/Goth/Funds", Value::from(30_000)).unwrap();
        doc.set(&format!("{BELLA}/Skills/Painting"), Value::from(6)).unwrap();
        let out = rebuild(&d, &doc.to_bytes().unwrap()).unwrap();
        let again = parse(&flatten(&out).unwrap()).unwrap();
        assert_eq!(v(&again, &format!("{BELLA}/Traits/Trait 1")), Some(Value::from("Bookworm")));
        assert_eq!(v(&again, &format!("{BELLA}/Traits/Trait 2")), Some(Value::from("Genius")));
        assert_eq!(v(&again, "/Households/Goth/Funds"), Some(Value::from(30_000)));
        assert_eq!(v(&again, &format!("{BELLA}/Skills/Painting")), Some(Value::from(6)));
        assert_eq!(v(&again, &format!("{BELLA}/Careers")), Some(Value::from("Culinary|3")));
        assert_eq!(v(&again, &format!("{BELLA}/Needs/Hunger")), Some(Value::from(54)));
        // The hidden trait (id 1) stays where it was.
        let sims = sims_at(&body_of(&out).unwrap()).unwrap();
        assert_eq!(sims[0].traits, [27916, 27917, 1]);
        assert_eq!(body_of(&out).unwrap().len(), body_of(&d).unwrap().len() + 1);

        // Gloomy next to Cheerful, or the same trait twice, is refused.
        for (k, t) in [("Trait 2", "Gloomy"), ("Trait 2", "Cheerful")] {
            let mut doc = parse(&flatten(&d).unwrap()).unwrap();
            doc.set(&format!("{BELLA}/Traits/{k}"), Value::from(t)).unwrap();
            assert!(rebuild(&d, &doc.to_bytes().unwrap()).is_err(), "{t}");
        }
        assert_eq!(trait_problem(4, &[9322], &[27916]), Some("only a teen's or grown-up's traits can be changed"));
        assert_eq!(trait_problem(16, &[1], &[27916]), Some("only personality traits can be swapped"));
        assert_eq!(trait_problem(16, &[9322, 1], &[27916, 1]), None);
    }

    #[test]
    fn levels_follow_the_points() {
        assert_eq!(level(0.0), 1);
        assert_eq!(level(1539.9), 1);
        assert_eq!(level(1540.0), 2);
        assert_eq!(level(7300.0), 4);
        assert_eq!(level(81_580.0), 10);
        assert_eq!(level(1e9), 10);
        for (i, t) in LEVELS.iter().enumerate() {
            assert_eq!(level(*t) as usize, i + 1);
        }
    }

    #[test]
    fn a_damaged_flat_form_is_refused() {
        let d = package();
        let mut f = flatten(&d).unwrap();
        f.truncate(f.len() - 3);
        assert!(parse(&f).is_err());
        assert!(rebuild(&d, &f).is_err());
    }

    /// Research aid: SAVE_EDITOR_SIMS4 = `.save` files separated by `|`.
    #[test]
    #[ignore]
    fn real_files() {
        for path in std::env::var("SAVE_EDITOR_SIMS4").unwrap().split('|').filter(|s| !s.is_empty()) {
            let d = std::fs::read(path).unwrap();
            assert!(looks_package(&d), "{path}");
            let f = flatten(&d).unwrap();
            let mut doc = parse(&f).unwrap();
            let houses = doc.view["Households"].as_object().unwrap().clone();
            let (mut sims, mut skills, mut needs) = (0, 0, 0);
            for h in houses.values() {
                for s in h.get("Sims").and_then(|s| s.as_object()).into_iter().flat_map(|m| m.values()) {
                    sims += 1;
                    skills += s.get("Skills").and_then(|k| k.as_object()).map_or(0, |m| m.len());
                    needs += s.get("Needs").and_then(|k| k.as_object()).map_or(0, |m| m.len());
                }
            }
            println!("{path}: {} households, {sims} Sims, {skills} editable skills, {needs} needs", houses.len());
            assert_eq!(rebuild(&d, &doc.to_bytes().unwrap()).unwrap(), d);
            // A household with a Sim who has a skill and needs.
            let (house, sim) = houses
                .iter()
                .find_map(|(h, v)| {
                    v.get("Sims")?.as_object()?.iter().find(|(_, s)| s.get("Skills").is_some() && s.get("Needs").is_some()).map(|(n, _)| (h.clone(), n.clone()))
                })
                .expect("a Sim with skills and needs");
            let esc = crate::json_view::pointer_escape;
            let base = format!("/Households/{}/Sims/{}", esc(&house), esc(&sim));
            let skill = doc.view.pointer(&format!("{base}/Skills")).unwrap().as_object().unwrap().keys().next().unwrap().clone();
            let need = doc.view.pointer(&format!("{base}/Needs")).unwrap().as_object().unwrap().keys().next().unwrap().clone();
            doc.set(&format!("{base}/Skills/{}", esc(&skill)), Value::from(skill_max(&skill))).unwrap();
            doc.set(&format!("{base}/Needs/{}", esc(&need)), Value::from(100)).unwrap();
            let b0 = body_of(&d).unwrap();
            let out = rebuild(&d, &doc.to_bytes().unwrap()).unwrap();
            let b1 = body_of(&out).unwrap();
            assert_eq!(b0.len(), b1.len());
            let diff = b0.iter().zip(&b1).filter(|(x, y)| x != y).count();
            assert!(diff <= 8, "{diff} bytes changed");
            let again = parse(&flatten(&out).unwrap()).unwrap();
            assert_eq!(again.view.pointer(&format!("{base}/Skills/{}", esc(&skill))), Some(&Value::from(skill_max(&skill))));
            assert_eq!(again.view.pointer(&format!("{base}/Needs/{}", esc(&need))), Some(&Value::from(100)));
            doc.set(&format!("/Households/{}/Funds", esc(&house)), Value::from(1_234_567)).unwrap();
            let out = rebuild(&d, &doc.to_bytes().unwrap()).unwrap();
            let again = parse(&flatten(&out).unwrap()).unwrap();
            assert_eq!(again.view["Households"][&house]["Funds"], Value::from(1_234_567));
            assert_eq!(again.view.pointer(&format!("{base}/Skills/{}", esc(&skill))), Some(&Value::from(skill_max(&skill))));
            // Every other resource is unchanged.
            let (a, _, _) = index(&d).unwrap();
            let (b, _, _) = index(&out).unwrap();
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(&b) {
                if x.ty != SAVE {
                    assert_eq!(&d[x.offset..x.offset + x.size], &out[y.offset..y.offset + y.size]);
                }
            }
            println!("rewritten: {} -> {} bytes ({skill}, {need} in {sim})", d.len(), out.len());
            // A teen's or grown-up's first trait swapped for one they don't have.
            let mut doc = parse(&f).unwrap();
            let mut swapped = 0;
            for (h, hv) in &houses {
                for (n, sv) in hv.get("Sims").and_then(|s| s.as_object()).into_iter().flat_map(|m| m.iter()) {
                    let Some(ts) = sv.get("Traits").and_then(|t| t.as_object()) else { continue };
                    let have: Vec<&str> = ts.values().filter_map(|t| t.as_str()).collect();
                    let new = ["Bookworm", "Foodie", "Geek", "Music Lover"].into_iter().find(|t| !have.contains(t)).unwrap();
                    let p = format!("/Households/{}/Sims/{}/Traits/Trait 1", esc(h), esc(n));
                    if doc.set(&p, Value::from(new)).is_ok() && swapped < 50 {
                        swapped += 1;
                    } else {
                        doc.set(&p, Value::from(have[0])).unwrap();
                    }
                }
            }
            let out = rebuild(&d, &doc.to_bytes().unwrap()).unwrap();
            let again = parse(&flatten(&out).unwrap()).unwrap();
            assert_eq!(again.view, doc.view);
            assert_eq!(rebuild(&out, &flatten(&out).unwrap()).unwrap(), out);
            println!("{swapped} Sims got a new first trait: {} -> {} bytes", d.len(), out.len());
        }
    }
}
