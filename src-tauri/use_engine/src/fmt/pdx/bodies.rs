//! Stellaris bodies: planets and moons added to a system or taken out of it, and a planet's own
//! model dropped when its class changes, as the game's `change_pc` effect does.
//!
//! How the game keeps them: a body's id is `slot | generation << 24`, and `planets.planet` is
//! in slot order, a dead slot keeping its last id as `<id>=none`. A new body takes the lowest
//! dead slot one generation on, else the slot past the highest. A system lists each of its
//! bodies on a `planet=` line, a planet its moons in `moons`, and a moon its planet in
//! `moon_of`. A body's coordinate is relative to its system's centre (`origin` is the
//! system), its `orbit` the radius it circles its star or planet at.

use super::{Builder, Kind, Leaf};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// The keys an ordinary body holds. A body with any other (a colony, a station, an anomaly,
/// story flags, a model of its own…) is kept: taking it out could break what refers to it.
pub(super) const PLAIN_KEYS: &[&str] = &[
    "planet_class",
    "planet_size",
    "carrier_binary_flags",
    "name",
    "binary_flags",
    "coordinate",
    "orbit",
    "last_bombardment",
    "moon_of",
    "moons",
    "planet_orbitals",
    "bombardment_damage",
    "entity",
    "deposits",
    "build_queue",
    "surveyed_by",
    "timed_modifier",
    "planet_modifier",
];

/// Classes a new body may take, and an ordinary body must have to be taken out: the
/// habitable classes and the plain uninhabitable ones.
pub const CLASSES: &[&str] = &[
    "pc_alpine",
    "pc_arctic",
    "pc_arid",
    "pc_continental",
    "pc_desert",
    "pc_gaia",
    "pc_nuked",
    "pc_ocean",
    "pc_savannah",
    "pc_tropical",
    "pc_tundra",
    "pc_asteroid",
    "pc_barren",
    "pc_barren_cold",
    "pc_frozen",
    "pc_gas_giant",
    "pc_ice_asteroid",
    "pc_molten",
    "pc_toxic",
];

const GENERATION_SHIFT: u32 = 24;
const SLOT_MASK: u32 = (1 << GENERATION_SHIFT) - 1;
const NONE: u64 = 4_294_967_295;

/// The statements the edits here rewrite.
pub(super) fn marked(p: &str) -> bool {
    if let Some(rest) = p.strip_prefix("/planets/planet") {
        let Some(rest) = rest.strip_prefix('/') else { return rest.is_empty() };
        return match rest.split_once('/') {
            None => true,
            Some((_, k)) => matches!(k, "name" | "moons" | "last_bombardment" | "entity_name" | "entity" | "deposits"),
        };
    }
    if p == "/deposit" || p == "/galactic_object" || p == "/last_created_system" || p.starts_with("/country/") && (p.ends_with("/name") || p.ends_with("/surveyed_deposit_holders")) && p.matches('/').count() == 3 {
        return true;
    }
    if let Some(rest) = p.strip_prefix("/galactic_object/") {
        if let Some((_, k)) = rest.split_once('/') {
            return k == "planet" || k.starts_with("planet (") || matches!(k, "inner_radius" | "outer_radius" | "name");
        }
    }
    false
}

/// One body of a system's `bodies` value: a body it holds, or a new one. Written as the
/// body's id, or `+class:size:orbit:angle` with `:planet` after it for a moon (orbit is the
/// radius about the star or the planet, angle in degrees).
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Keep(u32),
    New { class: String, size: u32, orbit: f64, angle: f64, parent: Option<u32> },
}

impl Item {
    pub fn parse(w: &str) -> Result<Item, String> {
        let Some(spec) = w.strip_prefix('+') else {
            return w.parse().map(Item::Keep).map_err(|_| format!("{w} is not a body id"));
        };
        let parts: Vec<&str> = spec.split(':').collect();
        if !(4..=5).contains(&parts.len()) {
            return Err(format!("{w}: a new body reads +class:size:orbit:angle, with :planet for a moon"));
        }
        let num = |s: &str| s.parse::<f64>().ok().filter(|f| f.is_finite()).ok_or(format!("{s} is not a number"));
        Ok(Item::New {
            class: parts[0].to_string(),
            size: parts[1].parse().map_err(|_| format!("{} is not a size", parts[1]))?,
            orbit: num(parts[2])?,
            angle: num(parts[3])?,
            parent: match parts.get(4) {
                Some(p) => Some(p.parse().map_err(|_| format!("{p} is not a body id"))?),
                None => None,
            },
        })
    }

    pub fn text(&self) -> String {
        match self {
            Item::Keep(id) => id.to_string(),
            Item::New { class, size, orbit, angle, parent } => {
                let mut s = format!("+{class}:{size}:{}:{}", num(*orbit), num(*angle));
                if let Some(p) = parent {
                    s += &format!(":{p}");
                }
                s
            }
        }
    }
}

/// A number as the game writes coordinates: up to five decimals, no trailing zeros.
/// The stars a new system can have: the single stars, black holes, pulsars and neutron stars.
pub const STARS: &[&str] = &["sc_g", "sc_k", "sc_m", "sc_f", "sc_a", "sc_b", "sc_m_giant", "sc_t", "sc_black_hole", "sc_pulsar", "sc_neutron_star"];

/// The class of the body that is a system's star.
fn star_body(star: &str) -> String {
    let s = star.strip_prefix("sc_").unwrap_or(star);
    if matches!(s, "black_hole" | "pulsar" | "neutron_star") {
        format!("pc_{s}")
    } else {
        format!("pc_{s}_star")
    }
}

/// A new star system, one of the `new_systems` value's entries `x:y:star:lanes:name` (lanes
/// are system ids separated by spaces; entries are separated by `;`).
#[derive(Clone, Debug, PartialEq)]
pub struct NewSystem {
    pub x: f64,
    pub y: f64,
    pub star: String,
    pub lanes: Vec<u32>,
    pub name: String,
}

impl NewSystem {
    pub fn parse_all(s: &str) -> Result<Vec<NewSystem>, String> {
        let mut out = vec![];
        for e in s.split(';').map(str::trim).filter(|e| !e.is_empty()) {
            let f: Vec<&str> = e.splitn(5, ':').collect();
            let [x, y, star, lanes, name] = f.as_slice() else { return Err(format!("{e} is not a new system")) };
            let x: f64 = x.parse().map_err(|_| format!("{e} has no place"))?;
            let y: f64 = y.parse().map_err(|_| format!("{e} has no place"))?;
            let lanes = lanes.split_whitespace().map(|w| w.parse::<u32>().map_err(|_| format!("{w} is not a system id"))).collect::<Result<Vec<_>, _>>()?;
            out.push(NewSystem { x, y, star: star.to_string(), lanes, name: name.trim().to_string() });
        }
        Ok(out)
    }

    pub fn text_all(list: &[NewSystem]) -> String {
        list.iter().map(|n| format!("{}:{}:{}:{}:{}", num(n.x), num(n.y), n.star, n.lanes.iter().map(u32::to_string).collect::<Vec<_>>().join(" "), n.name)).collect::<Vec<_>>().join(";")
    }
}

/// Where new systems go: the start of the `galactic_object` table's closing line, its entries'
/// indentation, the first free id, the `last_created_system` value, and every system's place
/// and `index` (a new system takes its nearest neighbour's).
#[derive(Debug, Default)]
pub(super) struct Galaxy {
    end: usize,
    indent: Vec<u8>,
    next: u32,
    last_created: Option<(usize, usize)>,
    points: Vec<(u32, f64, f64, Option<i64>)>,
}

fn num(f: f64) -> String {
    let s = format!("{f:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

pub fn is_star(class: &str) -> bool {
    class.ends_with("_star") || matches!(class, "pc_black_hole" | "pc_neutron_star" | "pc_pulsar")
}

#[derive(Debug, Default)]
pub(super) struct Bodies {
    systems: Vec<System>,
    planets: HashMap<u32, Body>,
    /// Dead slots the file holds: the id each keeps and its `<id>=none` statement, lowest
    /// slot first.
    dead: Vec<(u32, (usize, usize))>,
    /// Where entries past the last slot go (the start of the table's closing line), the
    /// first slot there, and the entries' indentation.
    end: Option<(usize, u32, Vec<u8>)>,
    /// The `entity_name` lines of planets, by their `planet_class` leaf: a new class drops it.
    pub(super) models: HashMap<usize, (usize, usize)>,
    /// Where new deposits go in the `deposit` table (the start of its closing line), the
    /// first free slot past the highest, and the entries' indentation.
    deposit_end: Option<(usize, u32, Vec<u8>)>,
    /// Each empire's list of the bodies it has surveyed: the empire, those bodies, where a new
    /// one goes (the start of the list's closing line) and the entries' indentation.
    surveys: Vec<(u32, HashSet<u32>, usize, Vec<u8>)>,
    /// Where new systems go, when the galaxy can take them.
    pub(super) galaxy: Option<Galaxy>,
}

#[derive(Debug)]
struct System {
    id: u32,
    bodies: Vec<u32>,
    /// Each body's `planet=` line.
    lines: Vec<(usize, usize)>,
    /// The end of the last `planet=` value, where new ones go.
    after: usize,
    indent: Vec<u8>,
    /// The system's `name` block, which a new planet's name is made from.
    name: (usize, usize),
    /// `inner_radius` (its value and where it is written) and where `outer_radius` is.
    radius: Option<(f64, (usize, usize), Option<(f64, (usize, usize))>)>,
    /// Bodies that can't be taken out, and why ("moons": only with all its moons).
    kept: HashMap<u32, &'static str>,
}

#[derive(Debug)]
struct Body {
    x: f64,
    y: f64,
    class: String,
    moon_of: Option<u32>,
    moons: Vec<u32>,
    moons_lines: Option<(usize, usize)>,
    /// The start of the line after `last_bombardment`, where a `moons` list goes.
    after_bombardment: usize,
    /// The indentation of the body's keys.
    indent: Vec<u8>,
    /// The whole `<id>={ … }` statement.
    entry: (usize, usize),
    /// Its `name` block, which a new moon's name is made from.
    name: (usize, usize),
    /// The `NUMERAL` its name holds (a roman number for a planet, a letter for a moon).
    numeral: Option<String>,
    /// Its `deposits` list: the ids and the list's whole lines, or (none yet) the start of the
    /// line after `entity`, where one goes.
    deposits: Vec<u32>,
    deposits_at: Result<(usize, usize), usize>,
    /// The empire that surveyed it first.
    surveyed_by: Option<u32>,
}

fn line_start(d: &[u8], at: usize) -> usize {
    d[..at].iter().rposition(|&c| c == b'\n').map_or(0, |i| i + 1)
}

fn line_end(d: &[u8], at: usize) -> usize {
    d[at..].iter().position(|&c| c == b'\n').map_or(d.len(), |i| at + i + 1)
}

/// The `NUMERAL` a `PLANET_NAME_FORMAT` or `SUBPLANET_NAME_FORMAT` name holds.
fn numeral(name: Option<&Value>) -> Option<String> {
    let name = name?;
    if !matches!(name.get("key").and_then(Value::as_str), Some("PLANET_NAME_FORMAT" | "SUBPLANET_NAME_FORMAT")) {
        return None;
    }
    let vars = name.get("variables")?.as_array()?;
    let v = vars.iter().find(|v| v.get("key").and_then(Value::as_str) == Some("NUMERAL"))?;
    v.get("value")?.get("key")?.as_str().map(str::to_string)
}

fn from_roman(s: &str) -> Option<u32> {
    let val = |c| match c {
        'I' => Some(1),
        'V' => Some(5),
        'X' => Some(10),
        'L' => Some(50),
        'C' => Some(100),
        _ => None,
    };
    let v: Vec<u32> = s.chars().map(val).collect::<Option<_>>()?;
    let mut n = 0i64;
    for (i, &x) in v.iter().enumerate() {
        if v.get(i + 1).is_some_and(|&y| y > x) {
            n -= x as i64;
        } else {
            n += x as i64;
        }
    }
    (n > 0).then_some(n as u32)
}

pub fn roman(mut n: u32) -> String {
    let mut s = String::new();
    for (v, r) in [(100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= v {
            s += r;
            n -= v;
        }
    }
    s
}

/// The synthetic `bodies` value of every system (its bodies' ids separated by spaces), with
/// `kept_bodies` saying which can't be taken out and why.
pub(super) fn body_leaves(b: &mut Builder, view: &mut Value) -> Bodies {
    let mut out = Bodies::default();
    if b.marks.is_empty() {
        return out;
    }
    let d = b.d;
    let toks = &b.toks;
    let stmt = |(k, e): (usize, usize)| (toks[k].start, toks[e].end);
    let value = |(k, e): (usize, usize)| (toks[k + 2].start, toks[e].end);
    // The table: dead slots, where new entries go.
    if let Some(&(_, close)) = b.marks.get("/planets/planet") {
        let ls = line_start(d, toks[close].start);
        if d[ls..toks[close].start].iter().all(|c| matches!(c, b' ' | b'\t')) {
            let mut high = None;
            let mut dead = vec![];
            let mut indent = None;
            if let Some(Value::Object(m)) = view.pointer("/planets/planet") {
                for (k, v) in m {
                    let Ok(id) = k.parse::<u32>() else { continue };
                    let slot = id & SLOT_MASK;
                    high = high.max(Some(slot));
                    let Some(&mk) = b.marks.get(&format!("/planets/planet/{k}")) else { continue };
                    if indent.is_none() {
                        let s = stmt(mk).0;
                        indent = Some(d[line_start(d, s)..s].to_vec());
                    }
                    if v.as_str() == Some("none") && id >> GENERATION_SHIFT < SLOT_MASK >> 16 {
                        dead.push((slot, id, stmt(mk)));
                    }
                }
            }
            dead.sort_by_key(|x| x.0);
            out.dead = dead.into_iter().map(|(_, id, s)| (id, s)).collect();
            if let Some(indent) = indent {
                out.end = Some((ls, high.map_or(0, |h| h + 1), indent));
            }
        }
    }
    // Dig sites, which a body keeps.
    let mut dug = HashSet::new();
    if let Some(Value::Object(sites)) = view.pointer("/archaeological_sites/sites") {
        for s in sites.values() {
            if s.pointer("/location/type").and_then(Value::as_i64) == Some(2) {
                if let Some(id) = s.pointer("/location/id").and_then(Value::as_u64) {
                    dug.insert(id as u32);
                }
            }
        }
    }
    // Each system's `planet=` lines, in the file's order.
    let mut lines: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    for (p, &mk) in &b.marks {
        if let Some(rest) = p.strip_prefix("/galactic_object/") {
            if let Some((sid, k)) = rest.split_once('/') {
                if k == "planet" || k.starts_with("planet (") {
                    lines.entry(sid).or_default().push(mk);
                }
            }
        }
    }
    // The deposit table: new deposits go past its highest slot.
    if let (Some(&(_, close)), Some(Value::Object(m))) = (b.marks.get("/deposit"), view.get("deposit")) {
        let ls = line_start(d, toks[close].start);
        let ind = &d[ls..toks[close].start];
        if ind.iter().all(|c| matches!(c, b' ' | b'\t')) {
            let high = m.keys().filter_map(|k| k.parse::<u32>().ok()).map(|id| id & SLOT_MASK).max();
            let mut indent = ind.to_vec();
            indent.push(b'\t');
            out.deposit_end = Some((ls, high.map_or(0, |h| h + 1), indent));
        }
    }
    // New systems go at the end of the `galactic_object` table, with the next free id.
    if let (Some(&(_, close)), Some(Value::Object(m))) = (b.marks.get("/galactic_object"), view.get("galactic_object")) {
        let ls = line_start(d, toks[close].start);
        let first = m.keys().next().and_then(|k| b.marks.get(&format!("/galactic_object/{k}/name"))).map(|_| ());
        let entry_indent = {
            let mut i = d[ls..toks[close].start].to_vec();
            i.push(b'\t');
            i
        };
        if d[ls..toks[close].start].iter().all(|c| matches!(c, b' ' | b'\t')) && first.is_some() {
            let high = m.keys().filter_map(|k| k.parse::<u32>().ok()).max();
            let last_created = b.marks.get("/last_created_system").map(|&mk| value(mk));
            let last_n = last_created.and_then(|(a, z)| std::str::from_utf8(&d[a..z]).ok()?.parse::<u32>().ok());
            let next = high.map_or(0, |h| h + 1).max(last_n.map_or(0, |n| n + 1));
            let points = m
                .iter()
                .filter_map(|(k, v)| {
                    let c = v.get("coordinate")?;
                    Some((k.parse().ok()?, c.get("x")?.as_f64()?, c.get("y")?.as_f64()?, v.get("index").and_then(Value::as_i64)))
                })
                .collect();
            out.galaxy = Some(Galaxy { end: ls, indent: entry_indent, next, last_created, points });
        }
    }
    if out.galaxy.is_some() {
        let at = out.galaxy.as_ref().unwrap().end;
        b.editable.insert("/new_systems".into(), b.leaves.len());
        b.leaf_ptrs.push("/new_systems".into());
        b.leaves.push(Leaf { start: at, end: at, kind: Kind::Systems });
        // Moved on with each new system.
        b.editable.remove("/last_created_system");
        if let Some(o) = view.as_object_mut() {
            o.insert("new_systems".into(), Value::from(""));
        }
    }
    // What each empire has surveyed: a body added to a system it has surveyed is surveyed too,
    // since a system that is owned can't be surveyed again.
    for (p, &mk) in &b.marks {
        let Some(c) = p.strip_prefix("/country/").and_then(|r| r.strip_suffix("/surveyed_deposit_holders")).and_then(|c| c.parse::<u32>().ok()) else { continue };
        let close = toks[mk.1];
        if close.end == 0 || d[close.start..close.end] != *b"}" {
            continue;
        }
        let ls = line_start(d, close.start);
        let ind = &d[ls..close.start];
        if !ind.iter().all(|c| matches!(c, b' ' | b'\t')) {
            continue;
        }
        let seen: HashSet<u32> = view
            .pointer(&format!("/country/{c}/surveyed_deposit_holders"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|h| h.get("type").and_then(Value::as_i64) == Some(0))
            .filter_map(|h| h.get("id").and_then(Value::as_u64))
            .map(|x| x as u32)
            .collect();
        let mut indent = ind.to_vec();
        indent.push(b'\t');
        out.surveys.push((c, seen, ls, indent));
    }
    out.surveys.sort_by_key(|s| s.0);
    // Its entries are written by the game; the editor only adds to it.
    let surveyed: Vec<String> = b.leaf_ptrs.iter().filter(|p| p.starts_with("/country/") && p.contains("/surveyed_deposit_holders/")).cloned().collect();
    for p in surveyed {
        b.editable.remove(&p);
    }
    let mut new_deposits: Vec<String> = vec![];
    let planets = view.pointer("/planets/planet").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut drop_leaves: Vec<String> = vec![];
    let Some(systems) = view.get_mut("galactic_object").and_then(Value::as_object_mut) else { return out };
    for (sid, sys) in systems.iter_mut() {
        let (Ok(id), Some(obj)) = (sid.parse::<u32>(), sys.as_object_mut()) else { continue };
        let Some(mut ls) = lines.remove(sid.as_str()) else { continue };
        let Some(&name_mk) = b.marks.get(&format!("/galactic_object/{sid}/name")) else { continue };
        ls.sort_by_key(|m| m.0);
        let mut sys_out = System { id, bodies: vec![], lines: vec![], after: toks[ls.last().unwrap().1].end, indent: vec![], name: value(name_mk), radius: None, kept: HashMap::new() };
        let first = stmt(ls[0]).0;
        sys_out.indent = d[line_start(d, first)..first].to_vec();
        if !sys_out.indent.iter().all(|c| matches!(c, b' ' | b'\t')) {
            continue;
        }
        let mut ok = true;
        for &mk in &ls {
            let v = toks[mk.1];
            let Some(pid) = std::str::from_utf8(&d[v.start..v.end]).ok().and_then(|s| s.parse::<u32>().ok()) else {
                ok = false;
                break;
            };
            let (s, e) = stmt(mk);
            let (a, z) = (line_start(d, s), line_end(d, e));
            if !d[a..s].iter().all(|c| matches!(c, b' ' | b'\t')) || !d[e..z].iter().all(u8::is_ascii_whitespace) {
                ok = false;
                break;
            }
            sys_out.bodies.push(pid);
            sys_out.lines.push((a, z));
        }
        if !ok {
            continue;
        }
        if let Some(&r) = b.marks.get(&format!("/galactic_object/{sid}/inner_radius")) {
            let (s, e) = value(r);
            if let Some(f) = std::str::from_utf8(&d[s..e]).ok().and_then(|t| t.parse::<f64>().ok()) {
                let outer = b.marks.get(&format!("/galactic_object/{sid}/outer_radius")).map(|&o| value(o)).and_then(|(a, z)| Some((std::str::from_utf8(&d[a..z]).ok()?.parse::<f64>().ok()?, (a, z))));
                sys_out.radius = Some((f, (s, e), outer));
            }
        }
        // The bodies.
        for &pid in &sys_out.bodies {
            let pk = pid.to_string();
            let Some(pv) = planets.get(&pk) else {
                sys_out.kept.insert(pid, "special");
                continue;
            };
            let class = pv.get("planet_class").and_then(Value::as_str).unwrap_or("").to_string();
            let odd = b.odd.get(&pk).map(Vec::as_slice).unwrap_or(&[]);
            let has = |k: &[&str]| odd.iter().any(|o| k.contains(&o.as_str()));
            let moons: Vec<u32> = pv.get("moons").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).map(|m| m as u32).collect()).unwrap_or_default();
            let why = if is_star(&class) || !CLASSES.contains(&class.as_str()) {
                Some("special")
            } else if has(&["colony", "owner", "controller", "original_owner", "colonize_date"]) {
                Some("colony")
            } else if has(&["megastructure", "megastructures"]) {
                Some("megastructure")
            } else if has(&["shipclass_orbital_station", "orbital_defence"]) {
                Some("station")
            } else if has(&["anomaly"]) {
                Some("anomaly")
            } else if dug.contains(&pid) {
                Some("dig_site")
            } else if !odd.is_empty() {
                Some("story")
            } else if !moons.is_empty() {
                Some("moons")
            } else {
                None
            };
            if let Some(w) = why {
                sys_out.kept.insert(pid, w);
            }
            let base = format!("/planets/planet/{pk}");
            let (Some(&entry), Some(&nm), Some(&lb)) = (b.marks.get(&base), b.marks.get(&format!("{base}/name")), b.marks.get(&format!("{base}/last_bombardment"))) else {
                sys_out.kept.insert(pid, "special");
                continue;
            };
            let kstart = toks[lb.0].start;
            let indent = d[line_start(d, kstart)..kstart].to_vec();
            let moons_lines = b.marks.get(&format!("{base}/moons")).map(|&m| {
                let (s, e) = stmt(m);
                (line_start(d, s), line_end(d, e))
            });
            let coord = |k: &str| pv.get("coordinate").and_then(|c| c.get(k)).and_then(Value::as_f64).unwrap_or(0.0);
            let deposits_at = match (b.marks.get(&format!("{base}/deposits")), b.marks.get(&format!("{base}/entity"))) {
                // Only where the statement has its lines to itself.
                (Some(&m), _) => {
                    let (s, e) = stmt(m);
                    let (a, z) = (line_start(d, s), line_end(d, e));
                    if d[a..s].iter().all(|c| matches!(c, b' ' | b'\t')) && d[e..z].iter().all(u8::is_ascii_whitespace) {
                        Ok((a, z))
                    } else {
                        Err(usize::MAX)
                    }
                }
                (None, Some(&m)) => {
                    let (s, e) = stmt(m);
                    let z = line_end(d, e);
                    if d[line_start(d, s)..s].iter().all(|c| matches!(c, b' ' | b'\t')) && d[e..z].iter().all(u8::is_ascii_whitespace) {
                        Err(z)
                    } else {
                        Err(usize::MAX)
                    }
                }
                (None, None) => Err(usize::MAX),
            };
            if deposits_at != Err(usize::MAX) && out.deposit_end.is_some() {
                new_deposits.push(pk.clone());
                let ptr = format!("{base}/new_deposits");
                let at = stmt(entry).0;
                b.editable.insert(ptr.clone(), b.leaves.len());
                b.leaf_ptrs.push(ptr);
                b.leaves.push(Leaf { start: at, end: at, kind: Kind::Deposits(pid) });
                drop_leaves.push(format!("{base}/deposits/"));
            }
            out.planets.insert(
                pid,
                Body {
                    x: coord("x"),
                    y: coord("y"),
                    class,
                    moon_of: pv.get("moon_of").and_then(Value::as_u64).filter(|&m| m != NONE).map(|m| m as u32),
                    moons,
                    moons_lines,
                    after_bombardment: line_end(d, toks[lb.1].end),
                    indent,
                    entry: stmt(entry),
                    name: value(nm),
                    numeral: numeral(pv.get("name")),
                    deposits: pv.get("deposits").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).map(|x| x as u32).collect(),
                    deposits_at,
                    surveyed_by: pv.get("surveyed_by").and_then(Value::as_u64).filter(|&c| c != NONE).map(|c| c as u32),
                },
            );
            if b.marks.contains_key(&format!("{base}/moons")) {
                drop_leaves.push(format!("{base}/moons/"));
            }
        }
        let text = sys_out.bodies.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
        let kept: Map<String, Value> = sys_out.bodies.iter().filter_map(|id| sys_out.kept.get(id).map(|w| (id.to_string(), Value::from(*w)))).collect();
        let ptr = format!("/galactic_object/{sid}/bodies");
        b.editable.insert(ptr.clone(), b.leaves.len());
        b.leaf_ptrs.push(ptr);
        b.leaves.push(Leaf { start: sys_out.after, end: sys_out.after, kind: Kind::Bodies(out.systems.len()) });
        obj.insert("bodies".into(), Value::from(text));
        obj.insert("kept_bodies".into(), Value::Object(kept));
        // The radius grows with a body put past it.
        for k in ["planet", "inner_radius", "outer_radius"] {
            drop_leaves.push(format!("/galactic_object/{sid}/{k}"));
        }
        out.systems.push(sys_out);
    }
    if let Some(Value::Object(m)) = view.pointer_mut("/planets/planet") {
        for pk in new_deposits {
            if let Some(Value::Object(po)) = m.get_mut(&pk) {
                po.insert("new_deposits".into(), Value::from(""));
            }
        }
    }
    // A planet's own model, dropped with a new class.
    for (p, &mk) in &b.marks {
        if let Some(base) = p.strip_suffix("/entity_name").filter(|b| b.starts_with("/planets/planet/")) {
            if let Some(&leaf) = b.editable.get(&format!("{base}/planet_class")) {
                let (s, e) = stmt(mk);
                let (a, z) = (line_start(d, s), line_end(d, e));
                if d[a..s].iter().all(|c| matches!(c, b' ' | b'\t')) && d[e..z].iter().all(u8::is_ascii_whitespace) {
                    out.models.insert(leaf, (a, z));
                }
            }
        }
    }
    // The `planet=` lines and `moons` lists are written through `bodies`.
    if !drop_leaves.is_empty() {
        let drop: HashSet<&str> = drop_leaves.iter().map(String::as_str).collect();
        for p in &b.leaf_ptrs {
            let hit = match p.rsplit_once('/') {
                Some((head, last)) => {
                    // "/galactic_object/N/planet (2)" → "/galactic_object/N/planet"
                    let base = last.split(" (").next().unwrap_or(last);
                    drop.contains(format!("{head}/{base}").as_str()) || drop.contains(format!("{head}/").as_str())
                }
                None => false,
            };
            if hit {
                b.editable.remove(p);
            }
        }
    }
    out
}

impl Bodies {
    /// The deposit kinds of a `new_deposits` value, checked: `d_…` ids, at most 20.
    pub(super) fn deposit_kinds(&self, v: &Value) -> Result<Vec<String>, String> {
        let s = v.as_str().ok_or("expected deposit kinds separated by spaces")?;
        let kinds: Vec<String> = s.split_whitespace().map(str::to_string).collect();
        if kinds.len() > 20 {
            return Err("at most 20 new deposits at a time".into());
        }
        for k in &kinds {
            if !k.starts_with("d_") || !k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                return Err(format!("{k} is not a deposit kind"));
            }
        }
        Ok(kinds)
    }

    /// The edits that give planets new deposits: entries past the end of the `deposit`
    /// table, held by the planet, and the planet's `deposits` list. Planets in `gone` (taken
    /// out in the same save) get none.
    pub(super) fn deposit_patches(&self, changed: &[(u32, Vec<String>)], gone: &[(usize, usize)]) -> Result<Vec<(usize, usize, Vec<u8>)>, String> {
        let mut out = vec![];
        let Some((end, mut next, indent)) = self.deposit_end.clone() else {
            return if changed.iter().all(|c| c.1.is_empty()) { Ok(out) } else { Err("this save's deposits can't be added to".into()) };
        };
        let ind = String::from_utf8_lossy(&indent).into_owned();
        let mut table = String::new();
        let mut order: Vec<&(u32, Vec<String>)> = changed.iter().filter(|c| !c.1.is_empty()).collect();
        order.sort_by_key(|c| c.0);
        for (pid, kinds) in order {
            let b = self.planets.get(pid).ok_or("a planet that can't be read")?;
            if gone.iter().any(|&(a, z)| a <= b.entry.0 && b.entry.1 <= z) {
                continue;
            }
            let mut list = b.deposits.clone();
            for k in kinds {
                let id = next;
                next += 1;
                table += &format!("{ind}{id}=\n{ind}{{\n{ind}\ttype=\"{k}\"\n{ind}\tdeposit_holder=\n{ind}\t{{\n{ind}\t\ttype=0\n{ind}\t\tid={pid}\n{ind}\t}}\n{ind}}}\n");
                list.push(id);
            }
            let pi = String::from_utf8_lossy(&b.indent).into_owned();
            let ids: Vec<String> = list.iter().map(u32::to_string).collect();
            let text = format!("{pi}deposits=\n{pi}{{\n{pi}\t{} \n{pi}}}\n", ids.join(" "));
            match b.deposits_at {
                Ok((a, z)) => out.push((a, z, text.into_bytes())),
                Err(at) => out.push((at, at, text.into_bytes())),
            }
        }
        if !table.is_empty() {
            out.push((end, end, table.into_bytes()));
        }
        Ok(out)
    }

    /// The items of a `bodies` value, checked: the system's own bodies, each once; a body
    /// taken out only if it is an ordinary one (with all its moons, if it has any); a new
    /// body of a plain class, about the star or one of the system's planets.
    pub(super) fn items(&self, sys: usize, v: &Value) -> Result<Vec<Item>, String> {
        let s = &self.systems[sys];
        let text = v.as_str().ok_or("expected body ids separated by spaces")?;
        let items: Vec<Item> = text.split_whitespace().map(Item::parse).collect::<Result<_, _>>()?;
        let mut kept = HashSet::new();
        for it in &items {
            if let Item::Keep(id) = it {
                if !s.bodies.contains(id) {
                    return Err(format!("body {id} isn't in this system"));
                }
                if !kept.insert(*id) {
                    return Err(format!("body {id} is listed twice"));
                }
            }
        }
        for id in s.bodies.iter().filter(|id| !kept.contains(id)) {
            match s.kept.get(id) {
                None => {}
                Some(&"moons") if self.planets[id].moons.iter().all(|m| !kept.contains(m)) => {}
                Some(why) => return Err(format!("body {id} can't be taken out ({})", why.replace('_', " "))),
            }
        }
        for it in &items {
            let Item::New { class, size, orbit, angle: _, parent } = it else { continue };
            if !CLASSES.contains(&class.as_str()) || parent.is_some() && class == "pc_gas_giant" {
                return Err(format!("a new body can't be of class {class}"));
            }
            if !(1..=50).contains(size) {
                return Err("a body's size is 1 to 50".into());
            }
            if !(*orbit > 0.0 && *orbit <= 1000.0) {
                return Err("an orbit is more than 0 and at most 1000".into());
            }
            if let Some(p) = parent {
                let ok = kept.contains(p) && self.planets.get(p).is_some_and(|b| b.moon_of.is_none() && CLASSES.contains(&b.class.as_str()) && !b.class.contains("asteroid"));
                if !ok {
                    return Err(format!("body {p} can't take a moon"));
                }
            }
        }
        Ok(items)
    }

    /// The edits that give systems these bodies, and the entries of the bodies taken out
    /// (edits inside them are dropped).
    #[allow(clippy::type_complexity)]
    /// New systems, checked: a star they can have, a place clear of other systems, lanes to
    /// systems that exist (none twice) and a name the save can hold.
    pub(super) fn new_systems(&self, v: &Value, utf8: bool) -> Result<Vec<NewSystem>, String> {
        let g = self.galaxy.as_ref().ok_or("this save's galaxy can't take new systems")?;
        let list = NewSystem::parse_all(v.as_str().ok_or("expected new systems")?)?;
        if list.len() > 50 {
            return Err("at most 50 new systems at a time".into());
        }
        let mut placed: Vec<(f64, f64)> = vec![];
        for n in &list {
            if !STARS.contains(&n.star.as_str()) {
                return Err(format!("{} is not a star a new system can have", n.star));
            }
            if !n.x.is_finite() || !n.y.is_finite() || n.x.abs() > 3000.0 || n.y.abs() > 3000.0 {
                return Err("a new system has to be in the galaxy".into());
            }
            if g.points.iter().map(|p| (p.1, p.2)).chain(placed.iter().copied()).any(|(x, y)| (x - n.x).hypot(y - n.y) < 5.0) {
                return Err("a new system can't sit on top of another".into());
            }
            placed.push((n.x, n.y));
            for (i, l) in n.lanes.iter().enumerate() {
                if !g.points.iter().any(|p| p.0 == *l) {
                    return Err(format!("there is no system {l}"));
                }
                if n.lanes[..i].contains(l) {
                    return Err(format!("system {l} is listed twice"));
                }
            }
            if n.name.contains(';') {
                return Err("a name can't have a semicolon".into());
            }
            literal_name(b"", utf8, 0, &n.name)?;
        }
        Ok(list)
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn patches(&self, d: &[u8], changed: &[(usize, Vec<Item>)], renamed: &HashMap<usize, Vec<u8>>, new_sys: &[NewSystem]) -> Result<(Vec<(usize, usize, Vec<u8>)>, Vec<(usize, usize)>, Vec<(u32, f64, f64, Vec<u32>)>), String> {
        let mut out: Vec<(usize, usize, Vec<u8>)> = vec![];
        let mut gone = vec![];
        let mut made: Vec<(u32, f64, f64, Vec<u32>)> = vec![];
        if changed.is_empty() && new_sys.is_empty() {
            return Ok((out, gone, made));
        }
        let mut dead = self.dead.iter();
        let mut appended: Vec<String> = vec![];
        let (end_at, mut next, entry_indent) = match &self.end {
            Some((a, n, i)) => (*a, *n, String::from_utf8_lossy(i).into_owned()),
            None => (0, 0, String::new()),
        };
        let mut moons_now: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut removed = HashSet::new();
        // New entries for each empire's survey list, by its place in `surveys`.
        let mut survey_adds: HashMap<usize, String> = HashMap::new();
        let mut order: Vec<&(usize, Vec<Item>)> = changed.iter().collect();
        order.sort_by_key(|c| c.0);
        for (si, items) in order {
            let s = &self.systems[*si];
            let kept: HashSet<u32> = items.iter().filter_map(|i| if let Item::Keep(id) = i { Some(*id) } else { None }).collect();
            let sind = String::from_utf8_lossy(&s.indent).into_owned();
            for (i, id) in s.bodies.iter().enumerate() {
                if kept.contains(id) {
                    continue;
                }
                let b = self.planets.get(id).ok_or("a body of this system can't be read")?;
                out.push((b.entry.0, b.entry.1, format!("{id}=none").into_bytes()));
                gone.push(b.entry);
                // Its deposits, survey lists and fleets in orbit are left as the game's own
                // `remove_planet` leaves them: it tidies them when it loads.
                out.push((s.lines[i].0, s.lines[i].1, vec![]));
                removed.insert(*id);
                if let Some(p) = b.moon_of {
                    moons_now.entry(p).or_insert_with(|| self.planets.get(&p).map(|x| x.moons.clone()).unwrap_or_default()).retain(|m| m != id);
                }
            }
            // Numbers for new planets and letters for new moons, past those the system has.
            let mut numeral = s
                .bodies
                .iter()
                .filter_map(|id| self.planets.get(id))
                .filter(|b| b.moon_of.is_none() && !is_star(&b.class))
                .map(|b| b.numeral.as_deref().and_then(from_roman).unwrap_or(0))
                .max()
                .unwrap_or(0)
                .max(s.bodies.iter().filter_map(|id| self.planets.get(id)).filter(|b| b.moon_of.is_none() && !is_star(&b.class)).count() as u32);
            // The empires that have surveyed this system, and the one named as surveying first.
            let surveyors: Vec<usize> = self.surveys.iter().enumerate().filter(|(_, (_, seen, ..))| s.bodies.iter().any(|b| seen.contains(b))).map(|(i, _)| i).collect();
            let first = {
                let mut count: HashMap<u32, usize> = HashMap::new();
                for b in s.bodies.iter().filter_map(|b| self.planets.get(b)) {
                    if let Some(c) = b.surveyed_by.filter(|c| surveyors.iter().any(|&i| self.surveys[i].0 == *c)) {
                        *count.entry(c).or_default() += 1;
                    }
                }
                count.into_iter().max_by_key(|&(c, n)| (n, std::cmp::Reverse(c))).map(|(c, _)| c).or_else(|| surveyors.first().map(|&i| self.surveys[i].0))
            };
            let mut letters: HashMap<u32, u8> = HashMap::new();
            let mut reach: f64 = 0.0;
            let mut lines = String::new();
            for it in items {
                let Item::New { class, size, orbit, angle, parent } = it else { continue };
                if self.end.is_none() {
                    return Err("this save's list of planets can't be added to".into());
                }
                let (id, tomb) = match dead.next() {
                    Some(&(old, span)) => ((old & SLOT_MASK) | (((old >> GENERATION_SHIFT) + 1) << GENERATION_SHIFT), Some(span)),
                    None => {
                        next += 1;
                        (next - 1, None)
                    }
                };
                let (cx, cy, parent_body) = match parent {
                    Some(p) => {
                        let pb = &self.planets[p];
                        (pb.x, pb.y, Some(pb))
                    }
                    None => (0.0, 0.0, None),
                };
                let a = angle.to_radians();
                let (x, y) = (cx + orbit * a.cos(), cy + orbit * a.sin());
                reach = reach.max(x.hypot(y));
                let k = format!("{entry_indent}\t");
                let name = match (parent, parent_body) {
                    (Some(p), Some(pb)) => {
                        let l = letters.entry(*p).or_insert_with(|| {
                            let mut hi = b'a' - 1;
                            for m in &pb.moons {
                                if let Some(c) = self.planets.get(m).and_then(|b| b.numeral.as_deref()).filter(|n| n.len() == 1).and_then(|n| n.bytes().next()).filter(u8::is_ascii_lowercase) {
                                    hi = hi.max(c);
                                }
                            }
                            hi.max(b'a' - 1 + pb.moons.len().min(25) as u8)
                        });
                        *l = (*l + 1).min(b'z');
                        name_block(d, renamed, &k, "SUBPLANET_NAME_FORMAT", pb.name, &String::from_utf8_lossy(&pb.indent), &(*l as char).to_string())
                    }
                    _ => {
                        numeral += 1;
                        name_block(d, renamed, &k, "PLANET_NAME_FORMAT", s.name, &sind, &roman(numeral))
                    }
                };
                let mut e = format!("{id}=\n{entry_indent}{{\n{k}planet_class=\"{class}\"\n{k}planet_size={size}\n{k}carrier_binary_flags=1\n{name}");
                if parent.is_some() {
                    e += &format!("{k}binary_flags=576\n");
                }
                e += &format!("{k}coordinate=\n{k}{{\n{k}\tx={}\n{k}\ty={}\n{k}\torigin={}\n{k}\trandomized=no\n{k}}}\n", num(x), num(y), s.id);
                e += &format!("{k}orbit={}\n{k}last_bombardment=\t\t\t\"0.01.01\"\n", num(*orbit));
                if let Some(p) = parent {
                    e += &format!("{k}moon_of={p}\n");
                    moons_now.entry(*p).or_insert_with(|| self.planets[p].moons.clone()).push(id);
                }
                e += &format!("{k}planet_orbitals=\n{k}{{\n{k}}}\n{k}bombardment_damage=0\n{k}entity=0\n");
                if let Some(c) = first {
                    e += &format!("{k}surveyed_by={c}\n");
                }
                e += &format!("{entry_indent}}}");
                for &i in &surveyors {
                    let ind = String::from_utf8_lossy(&self.surveys[i].3).into_owned();
                    survey_adds.entry(i).or_default().push_str(&format!("{ind}{{\n{ind}\ttype=0\n{ind}\tid={id}\n{ind}}}\n"));
                }
                match tomb {
                    Some((a, z)) => out.push((a, z, e.into_bytes())),
                    None => appended.push(format!("{entry_indent}{e}\n")),
                }
                lines += &format!("{sind}planet={id}\n");
            }
            if !lines.is_empty() {
                // At the start of the line after the last `planet=` line, which may be going.
                let at = s.lines.last().map_or(s.after, |l| l.1);
                out.push((at, at, lines.into_bytes()));
            }
            // The system grows to hold a body put past its edge.
            if let Some((inner, at, outer)) = s.radius {
                if reach > inner {
                    let r = (reach + 30.0).max(150.0);
                    out.push((at.0, at.1, format!("{r:.2}").into_bytes()));
                    // The outer radius only ever grows.
                    if let Some((_, o)) = outer.filter(|(was, _)| *was < r + 100.0) {
                        out.push((o.0, o.1, format!("{:.2}", r + 100.0).into_bytes()));
                    }
                }
            }
        }
        for (p, list) in moons_now {
            let Some(b) = self.planets.get(&p) else { continue };
            if removed.contains(&p) || list == b.moons {
                continue;
            }
            let ind = String::from_utf8_lossy(&b.indent).into_owned();
            let ids: Vec<String> = list.iter().map(u32::to_string).collect();
            let text = if list.is_empty() { String::new() } else { format!("{ind}moons=\n{ind}{{\n{ind}\t{} \n{ind}}}\n", ids.join(" ")) };
            match b.moons_lines {
                Some((a, z)) => out.push((a, z, text.into_bytes())),
                None => out.push((b.after_bombardment, b.after_bombardment, text.into_bytes())),
            }
        }
        // New systems, each with its star as its one body.
        if !new_sys.is_empty() {
            let g = self.galaxy.as_ref().ok_or("this save's galaxy can't take new systems")?;
            if self.end.is_none() {
                return Err("this save's list of planets can't be added to".into());
            }
            let gi = String::from_utf8_lossy(&g.indent).into_owned();
            let gk = format!("{gi}\t");
            let k = format!("{entry_indent}\t");
            let mut text = String::new();
            for (n_i, n) in new_sys.iter().enumerate() {
                let sid = g.next + n_i as u32;
                let (star, tomb) = match dead.next() {
                    Some(&(old, span)) => ((old & SLOT_MASK) | (((old >> GENERATION_SHIFT) + 1) << GENERATION_SHIFT), Some(span)),
                    None => {
                        next += 1;
                        (next - 1, None)
                    }
                };
                let name = &n.name;
                let e = format!(
                    "{star}=\n{entry_indent}{{\n{k}planet_class=\"{}\"\n{k}planet_size=25\n{k}carrier_binary_flags=3\n{k}name=\n{k}{{\n{k}\tkey=\"{name}\"\n{k}\tliteral=yes\n{k}}}\n{k}coordinate=\n{k}{{\n{k}\tx=0\n{k}\ty=0\n{k}\torigin={sid}\n{k}\trandomized=no\n{k}}}\n{k}orbit=0\n{k}last_bombardment=\t\t\t\"0.01.01\"\n{k}planet_orbitals=\n{k}{{\n{k}}}\n{k}bombardment_damage=0\n{k}entity=0\n{entry_indent}}}",
                    star_body(&n.star)
                );
                match tomb {
                    Some((a, z)) => out.push((a, z, e.into_bytes())),
                    None => appended.push(format!("{entry_indent}{e}\n")),
                }
                // Its `index` is its nearest neighbour's.
                let index = g.points.iter().filter_map(|p| p.3.map(|i| ((p.1 - n.x).hypot(p.2 - n.y), i))).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0, |p| p.1);
                let mut lanes = String::new();
                if !n.lanes.is_empty() {
                    lanes += &format!("{gk}hyperlane=\n{gk}{{\n{gk}\t\n");
                    for t in &n.lanes {
                        let o = g.points.iter().find(|p| p.0 == *t).ok_or_else(|| format!("there is no system {t}"))?;
                        let length = (n.x - o.1).hypot(n.y - o.2).floor() as i64;
                        lanes += &format!("{gk}\t{{\n{gk}\t\tto={t}\n{gk}\t\tlength={length}\n{gk}\t}}\n \n");
                    }
                    lanes += &format!("{gk}}}\n");
                }
                text += &format!(
                    "{gi}{sid}=\n{gi}{{\n{gk}coordinate=\n{gk}{{\n{gk}\tx={}\n{gk}\ty={}\n{gk}\torigin=4294967295\n{gk}\trandomized=no\n{gk}}}\n{gk}name=\n{gk}{{\n{gk}\tkey=\"{name}\"\n{gk}\tliteral=yes\n{gk}}}\n{gk}planet={star}\n{gk}star_class=\"{}\"\n{lanes}{gk}flags=\n{gk}{{\n{gk}}}\n{gk}initializer=\"basic_init_01\"\n{gk}inner_radius=150\n{gk}outer_radius=250\n{gk}starbases=\n{gk}{{\n{gk}\t4294967295 \n{gk}}}\n{gk}sector=4294967295\n{gk}index={index}\n{gk}storm=4294967295\n{gi}}}\n",
                    num(n.x),
                    num(n.y),
                    n.star
                );
                made.push((sid, n.x, n.y, n.lanes.clone()));
            }
            out.push((g.end, g.end, text.into_bytes()));
            if let Some((a, z)) = g.last_created {
                out.push((a, z, (g.next + new_sys.len() as u32 - 1).to_string().into_bytes()));
            }
        }
        if !appended.is_empty() {
            out.push((end_at, end_at, appended.concat().into_bytes()));
        }
        for (i, text) in survey_adds {
            let at = self.surveys[i].2;
            out.push((at, at, text.into_bytes()));
        }
        Ok((out, gone, made))
    }
}

/// A body's `name` block (with its `name=` line, at indentation `k`): `format` with the
/// `PARENT` block copied from `parent` (its keys indented `parent_ind`) and a `NUMERAL`.
fn name_block(d: &[u8], renamed: &HashMap<usize, Vec<u8>>, k: &str, format: &str, parent: (usize, usize), parent_ind: &str, numeral: &str) -> String {
    // A parent given a new name in the same save lends that one.
    let src = String::from_utf8_lossy(renamed.get(&parent.0).map_or(&d[parent.0..parent.1], Vec::as_slice));
    // Move the copied block to where it now stands.
    let to = format!("{k}\t\t\t");
    let mut block = String::new();
    for (i, line) in src.split('\n').enumerate() {
        if i > 0 {
            block.push('\n');
            match line.strip_prefix(parent_ind) {
                Some(rest) => {
                    block += &to;
                    block += rest;
                }
                None => block += line,
            }
        } else {
            block += line;
        }
    }
    format!(
        "{k}name=\n{k}{{\n{k}\tkey=\"{format}\"\n{k}\tvariables=\n{k}\t{{\n{k}\t\t\n{k}\t\t{{\n{k}\t\t\tkey=\"PARENT\"\n{k}\t\t\tvalue=\n{k}\t\t\t{block}\n{k}\t\t}}\n \n{k}\t\t{{\n{k}\t\t\tkey=\"NUMERAL\"\n{k}\t\t\tvalue=\n{k}\t\t\t{{\n{k}\t\t\t\tkey=\"{numeral}\"\n{k}\t\t\t\tliteral=yes\n{k}\t\t\t}}\n{k}\t\t}}\n \n{k}\t}}\n{k}}}\n"
    )
}

/// A new name for a system, body or empire: its synthetic `new_name` value (empty: the name
/// stays). Written over the `name` block as the game writes a name the player typed,
/// `{ key="…" literal=yes }`.
pub(super) fn name_leaves(b: &mut Builder, view: &mut Value) {
    let d = b.d;
    let mut names: Vec<(String, usize)> = vec![];
    for (p, &(k, e)) in &b.marks {
        let Some(base) = p.strip_suffix("/name") else { continue };
        let ok = base.starts_with("/country/") || base.starts_with("/galactic_object/") || base.starts_with("/planets/planet/") && base[16..].chars().all(|c| c.is_ascii_digit());
        if ok && b.toks.get(k + 2).is_some_and(|t| t.kind == super::Tok::Open) && e > k + 2 {
            names.push((base.to_string(), k));
        }
    }
    if names.is_empty() {
        return;
    }
    let mut inner: Vec<String> = vec![];
    for (base, k) in names {
        let (open, close) = (b.toks[k + 2].start, b.toks[b.marks[&format!("{base}/name")].1].end);
        let ls = line_start(d, open);
        if !d[ls..open].iter().all(|c| matches!(c, b' ' | b'\t')) {
            continue;
        }
        let Some(Value::Object(obj)) = view.pointer_mut(&base) else { continue };
        obj.insert("new_name".into(), Value::from(""));
        let ptr = format!("{base}/new_name");
        b.editable.insert(ptr.clone(), b.leaves.len());
        b.leaf_ptrs.push(ptr);
        b.leaves.push(Leaf { start: open, end: close, kind: Kind::Name });
        inner.push(format!("{base}/name/"));
    }
    // The old name's own values are written through `new_name`.
    let inner: HashSet<String> = inner.into_iter().collect();
    for p in &b.leaf_ptrs {
        if let Some(i) = p.find("/name/") {
            if inner.contains(&p[..i + 6]) {
                b.editable.remove(p);
            }
        }
    }
}

/// The `name` block for a typed name, its closing brace at the indentation of `open`'s line.
pub(super) fn literal_name(d: &[u8], utf8: bool, open: usize, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a name can't be empty".into());
    }
    if name.chars().any(char::is_control) || !utf8 && name.chars().any(|c| crate::fmt::bethesda_cp1252_encode(c).is_none()) {
        return Err("this save can't hold some of these letters".into());
    }
    if name.contains(['"', '\n', '\r', '\\']) || name.chars().count() > 64 {
        return Err("a name can't have quotes or line breaks, and is at most 64 letters".into());
    }
    let ind = String::from_utf8_lossy(&d[line_start(d, open)..open]).into_owned();
    Ok(format!("{{\n{ind}\tkey=\"{name}\"\n{ind}\tliteral=yes\n{ind}}}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numerals_and_items_read_back() {
        for n in [1, 4, 9, 14, 40, 99] {
            assert_eq!(from_roman(&roman(n)), Some(n));
        }
        assert_eq!(roman(6), "VI");
        for w in ["12", "+pc_barren:12:80.5:45", "+pc_frozen:8:15:270:12"] {
            assert_eq!(Item::parse(w).unwrap().text(), w);
        }
        assert!(Item::parse("+pc_barren:12").is_err());
        assert!(Item::parse("x").is_err());
        assert_eq!(num(-0.0000001), "0");
        assert_eq!(num(50.827691), "50.82769");
    }
}
