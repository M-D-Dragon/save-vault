//! Marvel's Midnight Suns saves (`ManualSave_<n>__<name>.sav`, auto saves alike): Firaxis' own
//! Unreal wrapper.
//!
//! The file starts with a header (magic `ADOC`, the header length, two FNV-1a checksums, `EMIT`,
//! a timestamp, the engine build and the uncompressed body size) followed by the header's tagged
//! properties. The body is a run of Unreal compressed chunks (tag `9E2A83C1`, zlib). Inside it,
//! the byte array property `SerializedHistory` holds the game-state history, compressed again the
//! same way. The history is a table of objects (class, frame, previous version) followed by each
//! object's tagged properties. A state object is saved once whole and then as changes only, so
//! the inventory's current count of an item is the one in the newest version that names it.
//!
//! Only those 32-bit counts are ever patched, so the history keeps its length; on save both
//! compressed layers are made again, the sizes that follow from them are written, and the two
//! checksums are worked out again (the first covers the header from offset 32 to the body, the
//! second the compressed body).

use crate::tree::{Backend, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};

pub const KIND: &str = "Marvel's Midnight Suns save";

const CHUNK_TAG: u64 = 0x9E2A_83C1;
const CHUNK_SIZE: usize = 0x20000;
/// Bigger than any save the game writes (the history of a finished campaign is about 30 MB).
const MAX_INFLATED: usize = 512 << 20;
const INVENTORY: &str = "GameState_CodaInventory";

/// The resources shown on the screen: (key in the view, template name).
const RESOURCES: &[(&str, &str)] = &[
    ("Gloss", "Currency_Gloss"),
    ("Credits", "Currency_Credits"),
    ("AttackEssence", "Currency_Crafting_Attack"),
    ("SkillEssence", "Currency_Crafting_Skill"),
    ("HeroicEssence", "Currency_Crafting_Heroic"),
    ("Intel", "Currency_Intel"),
];
const RESOURCE_MAX: f64 = 9_999_999.0;
const REAGENT_MAX: f64 = 9_999.0;

fn fnv1a(b: &[u8]) -> u32 {
    b.iter().fold(0x811C_9DC5u32, |h, &x| (h ^ x as u32).wrapping_mul(0x0100_0193))
}

fn i32_at(d: &[u8], p: usize) -> Result<i32, String> {
    Ok(i32::from_le_bytes(d.get(p..p + 4).ok_or("the save ends early")?.try_into().unwrap()))
}

fn i64_at(d: &[u8], p: usize) -> Result<i64, String> {
    Ok(i64::from_le_bytes(d.get(p..p + 8).ok_or("the save ends early")?.try_into().unwrap()))
}

fn usize_at(d: &[u8], p: usize) -> Result<usize, String> {
    usize::try_from(i64_at(d, p)?).map_err(|_| "a size in the save is negative".to_string())
}

/// An Unreal string at `p`: its text and the position after it.
fn fstring(d: &[u8], p: usize) -> Result<(String, usize), String> {
    let n = i32_at(d, p)?;
    let p = p + 4;
    if n >= 0 {
        let n = n as usize;
        if n == 0 {
            return Ok((String::new(), p));
        }
        let s = d.get(p..p + n).ok_or("a text runs past the end of the save")?;
        Ok((String::from_utf8_lossy(&s[..n - 1]).into_owned(), p + n))
    } else {
        let n = (n as i64).unsigned_abs() as usize * 2;
        let s = d.get(p..p + n).ok_or("a text runs past the end of the save")?;
        let units: Vec<u16> = s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Ok((String::from_utf16_lossy(&units).trim_end_matches('\0').to_string(), p + n))
    }
}

fn put_fstring(out: &mut Vec<u8>, s: &str) {
    out.extend(((s.len() + 1) as i32).to_le_bytes());
    out.extend(s.as_bytes());
    out.push(0);
}

/// Inflates a run of compressed chunk blocks starting at `p`; returns the data and the end.
fn inflate(d: &[u8], mut p: usize) -> Result<(Vec<u8>, usize), String> {
    let mut out = Vec::new();
    while d.get(p..p + 8).is_some_and(|t| u64::from_le_bytes(t.try_into().unwrap()) == CHUNK_TAG) {
        let chunk = usize_at(d, p + 8)?;
        let packed = usize_at(d, p + 16)?;
        let total = usize_at(d, p + 24)?;
        if chunk == 0 || chunk > MAX_INFLATED || total > MAX_INFLATED || out.len() + total > MAX_INFLATED {
            return Err("a compressed block of the save has impossible sizes".into());
        }
        p += 32;
        let n = total.div_ceil(chunk);
        if n.saturating_mul(16) > d.len().saturating_sub(p) {
            return Err("a compressed block of the save has impossible sizes".into());
        }
        let mut sizes = Vec::with_capacity(n);
        for _ in 0..n {
            sizes.push((usize_at(d, p)?, usize_at(d, p + 8)?));
            p += 16;
        }
        let sum = |f: fn(&(usize, usize)) -> usize| sizes.iter().try_fold(0usize, |a, s| a.checked_add(f(s)));
        if sizes.iter().any(|&(c, u)| u > chunk || c > d.len()) || sum(|s| s.0) != Some(packed) || sum(|s| s.1) != Some(total) {
            return Err("a compressed block of the save does not add up".into());
        }
        for (c, u) in sizes {
            let src = d.get(p..p + c).ok_or("a compressed block runs past the end of the save")?;
            let mut buf = Vec::with_capacity(u);
            flate2::read::ZlibDecoder::new(src).take(u as u64 + 1).read_to_end(&mut buf).map_err(|e| format!("a compressed block of the save is damaged: {e}"))?;
            if buf.len() != u {
                return Err("a compressed block of the save has the wrong size".into());
            }
            out.extend(buf);
            p += c;
        }
    }
    Ok((out, p))
}

/// Compresses `data` the way the game does: one block of 128 KiB zlib chunks.
fn deflate(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut packed = Vec::new();
    for c in data.chunks(CHUNK_SIZE) {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(c).map_err(|e| e.to_string())?;
        packed.push((z.finish().map_err(|e| e.to_string())?, c.len()));
    }
    let mut out = CHUNK_TAG.to_le_bytes().to_vec();
    out.extend((CHUNK_SIZE as i64).to_le_bytes());
    out.extend((packed.iter().map(|p| p.0.len()).sum::<usize>() as i64).to_le_bytes());
    out.extend((data.len() as i64).to_le_bytes());
    for (z, u) in &packed {
        out.extend((z.len() as i64).to_le_bytes());
        out.extend((*u as i64).to_le_bytes());
    }
    for (z, _) in packed {
        out.extend(z);
    }
    Ok(out)
}

/// Whether `d` starts as a Midnight Suns campaign save.
pub fn looks(d: &[u8]) -> bool {
    d.len() > 64 && d.starts_with(b"ADOC") && &d[16..20] == b"EMIT"
}

/// Where the layers of a save sit.
#[derive(Clone, Debug)]
struct Layout {
    /// Start of the compressed body (end of the header).
    body_at: usize,
    body: Vec<u8>,
    /// In the body: the property size, the array count and the start and end of the history.
    size_at: usize,
    count_at: usize,
    hist_end: usize,
    hist: Vec<u8>,
}

fn layout(d: &[u8]) -> Result<Layout, String> {
    if !looks(d) {
        return Err("not a Midnight Suns save".into());
    }
    let body_at = 32 + usize::try_from(i32_at(d, 4)?).map_err(|_| "bad header length")?;
    if body_at < 52 || body_at > d.len() {
        return Err("the save's header runs past its end".into());
    }
    if fnv1a(&d[32..body_at]) != u32::from_le_bytes(d[8..12].try_into().unwrap()) || fnv1a(&d[body_at..]) != u32::from_le_bytes(d[12..16].try_into().unwrap()) {
        return Err("the save's checksums do not match (damaged or a different version)".into());
    }
    let (body, end) = inflate(d, body_at)?;
    if end != d.len() || body.is_empty() {
        return Err("the save's body does not fill the file".into());
    }
    if i32_at(d, 48)? as i64 != body.len() as i64 {
        return Err("the save's header gives another body size".into());
    }
    let mut head = Vec::new();
    put_fstring(&mut head, "SerializedHistory");
    put_fstring(&mut head, "ArrayProperty");
    let at = crate::fmt::find_bytes(&body, &head).ok_or("the save holds no game history")?;
    if crate::fmt::find_bytes(&body[at + 1..], &head).is_some() {
        return Err("the save holds two game histories".into());
    }
    let size_at = at + head.len();
    let size = i32_at(&body, size_at)?;
    let (inner, p) = fstring(&body, size_at + 8)?;
    if inner != "ByteProperty" || body.get(p) != Some(&0) {
        return Err("the game history is not a byte array".into());
    }
    let count_at = p + 1;
    let count = i32_at(&body, count_at)?;
    if count < 0 || size as i64 != count as i64 + 4 {
        return Err("the game history's sizes disagree".into());
    }
    let hist_end = count_at + 4 + count as usize;
    if hist_end > body.len() {
        return Err("the game history runs past the body".into());
    }
    let (hist, end) = inflate(&body[..hist_end], count_at + 4)?;
    if end != hist_end || hist.is_empty() {
        return Err("the game history does not fill its array".into());
    }
    Ok(Layout { body_at, body, size_at, count_at, hist_end, hist })
}

/// One object of the history: its class, the version it changes (index), and its properties.
struct Obj {
    class: String,
    prev: i32,
    at: usize,
    end: usize,
}

fn objects(h: &[u8]) -> Result<Vec<Obj>, String> {
    let n = i32_at(h, 8)?;
    if n < 0 || n as usize > h.len() / 20 {
        return Err("the game history has an impossible object count".into());
    }
    let mut p = 12;
    let mut objs = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let (class, q) = fstring(h, p)?;
        let prev = i32_at(h, q + 12)?;
        objs.push(Obj { class, prev, at: 0, end: 0 });
        p = q + 16;
    }
    for o in &mut objs {
        let len = usize_at(h, p)?;
        o.at = p + 8;
        o.end = o.at.checked_add(len).filter(|&e| e <= h.len()).ok_or("an object runs past the game history")?;
        p = o.end;
    }
    if p != h.len() {
        return Err("the game history has data after its objects".into());
    }
    Ok(objs)
}

/// Finds the top-level property `name` of the object at `at..end`: (type's inner names, value start, value size).
fn property(h: &[u8], mut p: usize, end: usize, name: &str) -> Result<Option<(Vec<String>, usize, usize)>, String> {
    while p < end {
        let (n, q) = fstring(h, p)?;
        if n == "None" {
            return Ok(None);
        }
        let (typ, mut q) = fstring(h, q + 4)?;
        q += 4;
        let size = usize::try_from(i32_at(h, q)?).map_err(|_| "a property has a negative size")?;
        q += 8;
        let mut inner = vec![];
        match typ.as_str() {
            "StructProperty" => {
                let (s, r) = fstring(h, q)?;
                inner.push(s);
                q = r + 4 + 16;
            }
            "ArrayProperty" | "SetProperty" | "ByteProperty" | "EnumProperty" => {
                let (s, r) = fstring(h, q)?;
                inner.push(s);
                q = r + 4;
            }
            "MapProperty" => {
                let (k, r) = fstring(h, q)?;
                let (v, r) = fstring(h, r + 4)?;
                inner.extend([k, v]);
                q = r + 4;
            }
            "BoolProperty" => q += 1,
            _ => {}
        }
        let guid = *h.get(q).ok_or("the save ends early")?;
        q += 1 + if guid != 0 { 16 } else { 0 };
        if q + size > end {
            return Err("a property runs past its object".into());
        }
        if n == name {
            return Ok(Some((inner, q, size)));
        }
        p = q + size;
    }
    Ok(None)
}

/// A map key of the inventory: the template path and the eight bytes after it.
fn map_key(h: &[u8], p: usize) -> Result<((String, [u8; 8]), usize), String> {
    if i32_at(h, p)? != -1 {
        return Err("an inventory entry is stored in an unknown way".into());
    }
    let (path, q) = fstring(h, p + 4)?;
    let extra: [u8; 8] = h.get(q..q + 8).ok_or("the save ends early")?.try_into().unwrap();
    Ok(((path, extra), q + 8))
}

type Key = (String, [u8; 8]);

/// The inventory's current counts: template -> (count, offset of the count in the history).
fn inventory(h: &[u8]) -> Result<HashMap<Key, (i32, usize)>, String> {
    let objs = objects(h)?;
    // The root object of every inventory version, found through the previous versions.
    let mut root: HashMap<usize, usize> = HashMap::new();
    let mut chains: HashMap<usize, HashMap<Key, (i32, usize)>> = HashMap::new();
    for (i, o) in objs.iter().enumerate() {
        if !o.class.ends_with(INVENTORY) {
            continue;
        }
        let r = if o.prev < 0 {
            i
        } else {
            let prev = o.prev as usize;
            if prev >= i {
                return Err("an inventory version comes before the one it changes".into());
            }
            *root.get(&prev).ok_or("an inventory version changes an unknown one")?
        };
        root.insert(i, r);
        let state = chains.entry(r).or_default();
        let Some((inner, at, size)) = property(h, o.at, o.end, "TemplateSet")? else { continue };
        if inner != ["ObjectProperty", "IntProperty"] {
            return Err("the inventory is stored in an unknown way".into());
        }
        let removed = i32_at(h, at)?;
        let mut p = at + 4;
        for _ in 0..removed.max(0) {
            let (k, q) = map_key(h, p)?;
            state.remove(&k);
            p = q;
        }
        let count = i32_at(h, p)?;
        p += 4;
        for _ in 0..count.max(0) {
            let (k, q) = map_key(h, p)?;
            state.insert(k, (i32_at(h, q)?, q));
            p = q + 4;
        }
        if p != at + size {
            return Err("the inventory's size does not match its entries".into());
        }
    }
    let mut with_gloss = chains.into_values().filter(|s| s.keys().any(|k| template(&k.0) == "Currency_Gloss"));
    let inv = with_gloss.next().ok_or("the save has no inventory with resources")?;
    if with_gloss.next().is_some() {
        return Err("the save has two inventories with resources".into());
    }
    Ok(inv)
}

/// `/Game/.../Currency_Gloss.Currency_Gloss` -> `Currency_Gloss`.
fn template(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

#[derive(Clone, Debug)]
struct Leaf {
    at: usize,
    max: f64,
}

#[derive(Clone, Debug)]
struct Backing {
    raw: Vec<u8>,
    leaves: Vec<Leaf>,
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let l = layout(d)?;
    let inv = inventory(&l.hist)?;
    let mut leaves = vec![];
    let mut editable = HashMap::new();
    let mut resources = Map::new();
    let mut by_name: HashMap<&str, (i32, usize)> = HashMap::new();
    for (k, v) in inv.iter().filter(|(k, _)| k.1 == [0; 8]) {
        if by_name.insert(template(&k.0), *v).is_some() && (k.0.contains("/Currencies/") || k.0.contains("/Collectibles/Reagents/")) {
            return Err(format!("the save holds {} twice", template(&k.0)));
        }
    }
    for (key, name) in RESOURCES {
        if let Some(&(v, at)) = by_name.get(name) {
            resources.insert(key.to_string(), json!(v));
            editable.insert(format!("/Resources/{key}"), leaves.len());
            leaves.push(Leaf { at, max: RESOURCE_MAX });
        }
    }
    let mut reagents: Vec<(&str, i32, usize)> = inv
        .iter()
        .filter(|(k, _)| k.1 == [0; 8] && k.0.contains("/Collectibles/Reagents/") && template(&k.0).starts_with("Reagent_"))
        .map(|(k, v)| (template(&k.0), v.0, v.1))
        .collect();
    reagents.sort();
    let mut rmap = Map::new();
    for (name, v, at) in reagents {
        rmap.insert(name.to_string(), json!(v));
        editable.insert(format!("/Reagents/{name}"), leaves.len());
        leaves.push(Leaf { at, max: REAGENT_MAX });
    }
    if resources.is_empty() {
        return Err("no resources found".into());
    }
    let mut root = Map::new();
    root.insert("Resources".into(), Value::Object(resources));
    root.insert("Reagents".into(), Value::Object(rmap));
    Ok(TreeDoc::new(Value::Object(root), editable, KIND, Box::new(Backing { raw: d.to_vec(), leaves })))
}

impl Backend for Backing {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let l = layout(&self.raw)?;
        let mut hist = l.hist;
        for (id, v) in changes {
            let leaf = self.leaves.get(*id).ok_or("unknown value")?;
            hist[leaf.at..leaf.at + 4].copy_from_slice(&encode(leaf, v)?);
        }
        let before = layout(&self.raw)?.hist;
        let edited: Vec<usize> = changes.iter().map(|(id, _)| self.leaves[*id].at).collect();
        if before.iter().zip(&hist).enumerate().any(|(i, (a, b))| a != b && !edited.iter().any(|&at| (at..at + 4).contains(&i))) {
            return Err("an edit would change more than its own value".into());
        }
        let packed = deflate(&hist)?;
        let count = i32::try_from(packed.len()).map_err(|_| "the game history is too big")?;
        let mut body = l.body[..l.count_at + 4].to_vec();
        body[l.size_at..l.size_at + 4].copy_from_slice(&count.checked_add(4).ok_or("the game history is too big")?.to_le_bytes());
        body[l.count_at..l.count_at + 4].copy_from_slice(&count.to_le_bytes());
        body.extend(packed);
        body.extend(&l.body[l.hist_end..]);
        let mut out = self.raw[..l.body_at].to_vec();
        out[48..52].copy_from_slice(&i32::try_from(body.len()).map_err(|_| "the save is too big")?.to_le_bytes());
        let header_sum = fnv1a(&out[32..l.body_at]);
        out.extend(deflate(&body)?);
        let body_sum = fnv1a(&out[l.body_at..]);
        out[8..12].copy_from_slice(&header_sum.to_le_bytes());
        out[12..16].copy_from_slice(&body_sum.to_le_bytes());
        // Read the new file back: every value must be the one asked for.
        let again = inventory(&layout(&out)?.hist)?;
        let at_of: HashMap<usize, i32> = again.values().map(|&(v, at)| (at, v)).collect();
        for (id, v) in changes {
            let want = i32::from_le_bytes(encode(&self.leaves[*id], v)?.try_into().unwrap());
            if at_of.get(&self.leaves[*id].at) != Some(&want) {
                return Err("the written save did not read back as edited".into());
            }
        }
        Ok(out)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        encode(self.leaves.get(leaf).ok_or("unknown value")?, v).map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

fn encode(l: &Leaf, v: &Value) -> Result<Vec<u8>, String> {
    let n = v.as_f64().ok_or("must be a number")?;
    if !n.is_finite() || n < 0.0 || n > l.max {
        return Err(format!("must be between 0 and {}", l.max));
    }
    if n.fract() != 0.0 {
        return Err("must be a whole number".into());
    }
    Ok((n as i32).to_le_bytes().to_vec())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn name(out: &mut Vec<u8>, s: &str) {
        put_fstring(out, s);
        out.extend(0i32.to_le_bytes());
    }

    fn int_prop(out: &mut Vec<u8>, n: &str, v: i32) {
        name(out, n);
        name(out, "IntProperty");
        out.extend(4i32.to_le_bytes());
        out.extend(0i32.to_le_bytes());
        out.push(0);
        out.extend(v.to_le_bytes());
    }

    fn template_set(out: &mut Vec<u8>, removed: &[&str], items: &[(&str, i32)]) {
        let key = |m: &mut Vec<u8>, t: &str| {
            m.extend((-1i32).to_le_bytes());
            put_fstring(m, &format!("/Game/Coda/Templates/{t}.{}", t.rsplit('/').next().unwrap()));
            m.extend([0u8; 8]);
        };
        let mut m = (removed.len() as i32).to_le_bytes().to_vec();
        for t in removed {
            key(&mut m, t);
        }
        m.extend((items.len() as i32).to_le_bytes());
        for (t, v) in items {
            key(&mut m, t);
            m.extend(v.to_le_bytes());
        }
        name(out, "TemplateSet");
        name(out, "MapProperty");
        out.extend((m.len() as i32).to_le_bytes());
        out.extend(0i32.to_le_bytes());
        name(out, "ObjectProperty");
        name(out, "IntProperty");
        out.push(0);
        out.extend(m);
    }

    /// A history: a frame, the inventory saved whole, an unrelated object, and two later versions
    /// of the inventory that change some counts.
    fn history() -> Vec<u8> {
        let gloss = "Items/Resources/Currencies/Currency_Gloss";
        let credits = "Items/Resources/Currencies/Currency_Credits";
        let attack = "Items/Resources/Currencies/Currency_Crafting_Attack";
        let shade = "Environment/Strategy/Collectibles/Reagents/Reagent_Plant_NightShade";
        let cap = "Environment/Strategy/Collectibles/Reagents/Reagent_Mushroom_DeathCap";
        let outfit = "Items/Outfits/Outfit_Blade";
        let mut objs: Vec<(&str, i32, Vec<u8>)> = vec![];
        let mut o = vec![];
        int_prop(&mut o, "NumSessions", 3);
        name(&mut o, "None");
        objs.push(("/Script/TurnBasedCore.GameStateFrame", -1, o));
        let mut o = vec![];
        int_prop(&mut o, "ResultIndex", 0);
        template_set(&mut o, &[], &[(gloss, 100), (credits, 50), (attack, 7), (shade, 3), (cap, 9), (outfit, 1)]);
        name(&mut o, "None");
        objs.push(("/Script/CodaGame.GameState_CodaInventory", -1, o));
        let mut o = vec![];
        template_set(&mut o, &[], &[(gloss, 999)]);
        name(&mut o, "None");
        objs.push(("/Script/CodaGame.GameState_Gear", -1, o));
        let mut o = vec![];
        template_set(&mut o, &[], &[(gloss, 250), (shade, 4)]);
        int_prop(&mut o, "PreviousHistoryFrameIndex", 1);
        name(&mut o, "None");
        objs.push(("/Script/CodaGame.GameState_CodaInventory", 1, o));
        let mut o = vec![];
        template_set(&mut o, &[cap], &[(credits, 75)]);
        name(&mut o, "None");
        objs.push(("/Script/CodaGame.GameState_CodaInventory", 3, o));
        let mut h = 522i32.to_le_bytes().to_vec();
        h.extend(5i32.to_le_bytes());
        h.extend((objs.len() as i32).to_le_bytes());
        for (class, prev, _) in &objs {
            put_fstring(&mut h, class);
            h.extend([0u8; 8]);
            h.extend(320i32.to_le_bytes());
            h.extend(prev.to_le_bytes());
        }
        for (_, _, o) in &objs {
            h.extend((o.len() as i64).to_le_bytes());
            h.extend(o);
        }
        h
    }

    /// A save shaped like the game's: header, then the body holding the compressed history.
    pub fn sample() -> Vec<u8> {
        let mut body = vec![];
        put_fstring(&mut body, "SaveID");
        put_fstring(&mut body, "IntProperty");
        body.extend(4i32.to_le_bytes());
        body.extend(0i32.to_le_bytes());
        body.push(0);
        body.extend(7i32.to_le_bytes());
        let packed = deflate(&history()).unwrap();
        put_fstring(&mut body, "SerializedHistory");
        put_fstring(&mut body, "ArrayProperty");
        body.extend((packed.len() as i32 + 4).to_le_bytes());
        body.extend(0i32.to_le_bytes());
        put_fstring(&mut body, "ByteProperty");
        body.push(0);
        body.extend((packed.len() as i32).to_le_bytes());
        body.extend(packed);
        put_fstring(&mut body, "None");
        let mut head = vec![];
        head.extend(10i32.to_le_bytes());
        head.extend(10i32.to_le_bytes());
        head.extend(522i32.to_le_bytes());
        head.extend(930_465i32.to_le_bytes());
        head.extend((body.len() as i32).to_le_bytes());
        head.extend(1i32.to_le_bytes());
        put_fstring(&mut head, "++coda+branches+RTM+main+UE4");
        put_fstring(&mut head, "None");
        let mut d = b"ADOC".to_vec();
        d.extend((head.len() as i32).to_le_bytes());
        d.extend(fnv1a(&head).to_le_bytes());
        let packed = deflate(&body).unwrap();
        d.extend(fnv1a(&packed).to_le_bytes());
        d.extend(b"EMIT");
        d.extend([0u8; 4]);
        d.extend(0x08DC_8CBD_D646_5950u64.to_le_bytes());
        d.extend(head);
        d.extend(packed);
        d
    }

    #[test]
    fn the_newest_count_of_each_resource_is_shown() {
        let d = sample();
        assert!(looks(&d));
        let t = parse(&d).unwrap();
        assert_eq!(t.kind_name, KIND);
        assert_eq!(t.view.pointer("/Resources/Gloss"), Some(&json!(250)), "the newest version wins, not the gear's map");
        assert_eq!(t.view.pointer("/Resources/Credits"), Some(&json!(75)));
        assert_eq!(t.view.pointer("/Resources/AttackEssence"), Some(&json!(7)), "a count only in the whole save");
        assert_eq!(t.view.pointer("/Resources/Intel"), None, "a resource the save lacks is left out");
        assert_eq!(t.view.pointer("/Reagents/Reagent_Plant_NightShade"), Some(&json!(4)));
        assert_eq!(t.view.pointer("/Reagents/Reagent_Mushroom_DeathCap"), None, "a removed reagent is gone");
        assert!(t.view.pointer("/Reagents/Outfit_Blade").is_none());
        assert_eq!(t.editable.len(), 4);
    }

    #[test]
    fn an_edit_is_written_into_the_right_version_and_the_checksums_are_made_again() {
        let d = sample();
        let mut t = parse(&d).unwrap();
        assert_eq!(t.to_bytes().unwrap(), d, "an unedited save is written back unchanged");
        t.set("/Resources/Gloss", json!(5000)).unwrap();
        t.set("/Resources/AttackEssence", json!(1234)).unwrap();
        t.set("/Reagents/Reagent_Plant_NightShade", json!(99)).unwrap();
        let out = t.to_bytes().unwrap();
        assert_eq!(u32::from_le_bytes(out[12..16].try_into().unwrap()), fnv1a(&out[32 + i32_at(&out, 4).unwrap() as usize..]));
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Resources/Gloss"), Some(&json!(5000)));
        assert_eq!(again.view.pointer("/Resources/AttackEssence"), Some(&json!(1234)));
        assert_eq!(again.view.pointer("/Resources/Credits"), Some(&json!(75)));
        assert_eq!(again.view.pointer("/Reagents/Reagent_Plant_NightShade"), Some(&json!(99)));
        // Only the edited counts changed in the history.
        let (a, b) = (layout(&d).unwrap().hist, layout(&out).unwrap().hist);
        assert_eq!(a.len(), b.len());
        assert_eq!(a.iter().zip(&b).filter(|(x, y)| x != y).count() <= 12, true);
    }

    #[test]
    fn impossible_values_and_damaged_saves_are_refused() {
        let d = sample();
        let mut t = parse(&d).unwrap();
        assert!(t.set("/Resources/Gloss", json!(-1)).is_err());
        assert!(t.set("/Resources/Gloss", json!(1.5)).is_err());
        assert!(t.set("/Resources/Gloss", json!(RESOURCE_MAX + 1.0)).is_err());
        assert!(t.set("/Reagents/Reagent_Plant_NightShade", json!(REAGENT_MAX + 1.0)).is_err());
        let mut bad = d.clone();
        let last = bad.len() - 3;
        bad[last] ^= 0x40;
        assert!(parse(&bad).is_err(), "a changed byte breaks the checksum");
        assert!(parse(&d[..d.len() / 2]).is_err());
        assert!(!looks(&d[..20]));
        let mut other = d.clone();
        other[0] = b'F';
        assert!(!looks(&other));
    }
}
