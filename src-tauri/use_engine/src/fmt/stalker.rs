//! S.T.A.L.K.E.R.: Shadow of Chernobyl, Clear Sky and Call of Pripyat saves (`.sav`, `.scop`).
//!
//! The file is `FF FF FF FF`, a container version (3 = SoC, 5 = CS, 6 = CoP), the unpacked size,
//! then one LZO1X stream. Unpacked, it is a run of chunks (`u32 type, u32 size, data`): chunk 0 holds
//! the ALife version, chunk 5 the game time and chunk 2 the server objects, each a spawn packet and an
//! update packet. The actor is the object named `actor`; its spawn STATE holds the money after the
//! creature block. The layout follows the GPL-3.0 S.T.A.L.K.E.R. Save Editor by Dmitriy-DE
//! (`XRayContainer`, `XRayTrilogyReader`), ported here.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "S.T.A.L.K.E.R. save";

const MAX_UNPACKED: usize = 256 << 20;

/// (container version, ALife version, actor spawn versions, game name) of the original games.
const FORMATS: &[(u32, u32, &[u16], &str)] = &[
    (3, 3, &[118], "Shadow of Chernobyl"),
    (5, 5, &[122, 123, 124], "Clear Sky"),
    (6, 6, &[128], "Call of Pripyat"),
];

struct Rd<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.d.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(s)
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits)
    }
    fn sz(&mut self) -> Option<&'a [u8]> {
        let n = self.d.get(self.p..)?.iter().position(|c| *c == 0)?;
        let s = self.take(n)?;
        self.p += 1;
        Some(s)
    }
    fn u16_vec(&mut self) -> Option<()> {
        let n = self.u32()? as usize;
        self.skip(n.checked_mul(2)?)
    }
}

fn header(d: &[u8]) -> Option<(u32, usize)> {
    let w = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
    if d.len() < 16 || w(0) != u32::MAX || !FORMATS.iter().any(|f| f.0 == w(4)) {
        return None;
    }
    let size = w(8) as usize;
    (size >= 16 && size <= MAX_UNPACKED).then_some((w(4), size))
}

pub fn looks(d: &[u8]) -> bool {
    header(d).is_some()
}

fn unpack(d: &[u8]) -> Option<Vec<u8>> {
    let (_, size) = header(d)?;
    let body = &d[12..];
    super::lzo1x::decompress(body, size)
}

fn chunks(raw: &[u8]) -> Option<Vec<(u32, usize, usize)>> {
    let mut out = vec![];
    let mut r = Rd { d: raw, p: 0 };
    while r.p < raw.len() {
        let t = r.u32()?;
        let n = r.u32()? as usize;
        let at = r.p;
        r.skip(n)?;
        out.push((t, at, n));
    }
    (!out.is_empty()).then_some(out)
}

fn only(ch: &[(u32, usize, usize)], t: u32) -> Option<(usize, usize)> {
    let mut it = ch.iter().filter(|c| c.0 == t);
    let first = it.next()?;
    it.next().is_none().then_some((first.1, first.2))
}

struct Object {
    name: String,
    id: u16,
    parent: u16,
    version: u16,
    state: usize,
    state_len: usize,
}

fn spawn(p: &[u8], base: usize) -> Option<Object> {
    let mut r = Rd { d: p, p: 0 };
    if r.u16()? != 1 {
        return None;
    }
    let name = String::from_utf8_lossy(r.sz()?).into_owned();
    r.sz()?;
    r.skip(2 + 24 + 2)?;
    let id = r.u16()?;
    let parent = r.u16()?;
    r.skip(2)?;
    let flags = r.u16()?;
    if flags & (1 << 5) == 0 {
        return None;
    }
    let version = r.u16()?;
    if version < 112 {
        return None;
    }
    if version > 120 {
        r.skip(2)?;
    }
    r.skip(2)?;
    let client = if version > 93 { r.u16()? as usize } else { r.u8()? as usize };
    r.skip(client)?;
    r.skip(2)?;
    let state_size = r.u16()? as usize;
    let state_len = state_size.checked_sub(2)?;
    if p.len() - r.p != state_len {
        return None;
    }
    Some(Object { name, id, parent, version, state: base + r.p, state_len })
}

fn objects(raw: &[u8], at: usize, n: usize) -> Option<Vec<Object>> {
    let mut r = Rd { d: &raw[..at + n], p: at };
    let count = r.u32()? as usize;
    if count == 0 || count > 1_000_000 {
        return None;
    }
    let mut out = Vec::with_capacity(count.min(65_536));
    let mut seen = std::collections::HashSet::new();
    for _ in 0..count {
        let sn = r.u16()? as usize;
        let base = r.p;
        let o = spawn(r.take(sn)?, base)?;
        let un = r.u16()? as usize;
        let up = r.take(un)?;
        if up.len() < 2 || up[0] != 0 || up[1] != 0 || !seen.insert(o.id) {
            return None;
        }
        out.push(o);
    }
    (r.p == at + n).then_some(out)
}

struct Actor {
    health: Option<f32>,
    money_at: usize,
    rank: Option<i32>,
    reputation: Option<i32>,
    name: Option<String>,
}

fn visual(r: &mut Rd, v: u16) -> Option<()> {
    // The versions here are all above 111: graph id, distance, direct control, node id, ALife flags,
    // ini string, story id, spawn story id, visual name and flags.
    if v < 83 {
        return None;
    }
    r.skip(2 + 4 + 4 + 4 + 4)?;
    r.sz()?;
    r.skip(4 + 4)?;
    r.sz()?;
    r.skip(1)
}

fn actor(raw: &[u8], o: &Object) -> Option<Actor> {
    let mut r = Rd { d: raw.get(o.state..o.state + o.state_len)?, p: 0 };
    let v = o.version;
    visual(&mut r, v)?;
    r.skip(3)?;
    let h = r.f32()?;
    let health = (0.0..=1.0).contains(&h).then_some(h);
    r.u16_vec()?;
    r.u16_vec()?;
    r.skip(2)?;
    r.skip(8)?;
    let money_at = o.state + r.p;
    r.skip(4)?;
    r.sz()?;
    r.skip(4)?;
    r.sz()?;
    r.skip(4)?; // community
    let rank = Some(r.u32()? as i32);
    let reputation = Some(r.u32()? as i32);
    let name = r.sz().map(super::bethesda::legacy_text).filter(|s| !s.is_empty());
    Some(Actor { health, money_at, rank, reputation, name })
}

fn put(outer: &[u8], inner: &[u8]) -> Vec<u8> {
    let Ok(packed) = lzokay_native::compress(inner) else { return vec![] };
    // Read the packed stream back before handing it over: a stream that does not unpack to the
    // edited bytes is never written.
    if super::lzo1x::decompress(&packed, inner.len()).as_deref() != Some(inner) {
        return vec![];
    }
    let mut out = Vec::with_capacity(12 + packed.len());
    out.extend_from_slice(&outer[..8]);
    out.extend_from_slice(&(inner.len() as u32).to_le_bytes());
    out.extend_from_slice(&packed);
    out
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let bad = || "not a S.T.A.L.K.E.R. save this editor knows".to_string();
    let (cv, _) = header(d).ok_or_else(bad)?;
    let raw = unpack(d).ok_or("the save's packed data could not be unpacked")?;
    let ch = chunks(&raw).ok_or_else(bad)?;
    let (aat, an) = only(&ch, 0).ok_or_else(bad)?;
    if an != 4 {
        return Err(bad());
    }
    let alife = u32::from_le_bytes(raw[aat..aat + 4].try_into().map_err(|_| bad())?);
    let (_, _, actor_versions, game) = *FORMATS.iter().find(|f| f.0 == cv && f.1 == alife).ok_or_else(bad)?;
    let (_, tn) = only(&ch, 5).ok_or_else(bad)?;
    if tn < 16 {
        return Err(bad());
    }
    let (oat, on) = only(&ch, 2).ok_or_else(bad)?;
    let objs = objects(&raw, oat, on).ok_or_else(bad)?;
    let mut actors = objs.iter().filter(|o| o.name.eq_ignore_ascii_case("actor"));
    let a = actors.next().ok_or_else(bad)?;
    if actors.next().is_some() || !actor_versions.contains(&a.version) {
        return Err(bad());
    }
    let st = actor(&raw, a).ok_or_else(bad)?;

    let mut b = Builder::new(&raw);
    b.info(&["Actor", "Game"], game);
    if let Some(n) = &st.name {
        b.info(&["Actor", "Name"], n.clone());
    }
    b.ranged(&["Actor", "Money"], st.money_at, Kind::U32, 0, i32::MAX as i64);
    if let Some(h) = st.health {
        b.info(&["Actor", "Health (%)"], (h as f64 * 100.0).round());
    }
    if let Some(r) = st.rank {
        b.info(&["Actor", "Rank"], r);
    }
    if let Some(r) = st.reputation {
        b.info(&["Actor", "Reputation"], r);
    }
    let mut items: Vec<(String, u32)> = vec![];
    for o in objs.iter().filter(|o| o.parent == a.id && o.id != a.id) {
        match items.iter_mut().find(|i| i.0 == o.name) {
            Some(i) => i.1 += 1,
            None => items.push((o.name.clone(), 1)),
        }
    }
    items.sort();
    for (name, n) in items {
        b.info(&["Inventory", name.as_str()], n);
    }
    b.inside(d, put);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. The save is packed again for you; only the money is changed.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(t: u32, data: &[u8]) -> Vec<u8> {
        let mut v = t.to_le_bytes().to_vec();
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        v
    }

    fn object(name: &str, id: u16, parent: u16, version: u16, state: &[u8]) -> Vec<u8> {
        let mut s = 1u16.to_le_bytes().to_vec();
        s.extend(name.as_bytes());
        s.push(0);
        s.extend(b"x\0");
        s.extend([0u8; 2 + 24 + 2]);
        s.extend(id.to_le_bytes());
        s.extend(parent.to_le_bytes());
        s.extend([0xFF, 0xFF]);
        s.extend(0x20u16.to_le_bytes());
        s.extend(version.to_le_bytes());
        s.extend([0u8; 4]); // game type, script version
        s.extend(0u16.to_le_bytes()); // client data
        s.extend([0u8; 2]); // spawn id
        s.extend(((state.len() + 2) as u16).to_le_bytes());
        s.extend(state);
        let mut v = (s.len() as u16).to_le_bytes().to_vec();
        v.extend(s);
        v.extend(2u16.to_le_bytes());
        v.extend([0, 0]);
        v
    }

    fn actor_state(money: u32) -> Vec<u8> {
        let mut s = vec![0u8; 18];
        s.extend(b"\0");
        s.extend([0u8; 8]);
        s.extend(b"actors\\stalker\0");
        s.push(0);
        s.extend([0u8; 3]);
        s.extend(0.5f32.to_le_bytes());
        s.extend([0u8; 8]); // two empty u16 vectors
        s.extend([0u8; 2 + 8]);
        s.extend(money.to_le_bytes());
        s.extend(b"\0");
        s.extend([0u8; 4]);
        s.extend(b"\0");
        s.extend(3i32.to_le_bytes());
        s.extend(250i32.to_le_bytes());
        s.extend(10i32.to_le_bytes());
        s.extend(b"Player\0");
        s.extend([0u8; 2]);
        s
    }

    fn made(money: u32) -> Vec<u8> {
        let mut objs = 2u32.to_le_bytes().to_vec();
        objs.extend(object("actor", 0, 0xFFFF, 128, &actor_state(money)));
        objs.extend(object("wpn_pm", 1, 0, 128, &[]));
        let mut raw = chunk(0, &6u32.to_le_bytes());
        raw.extend(chunk(5, &[0u8; 16]));
        raw.extend(chunk(2, &objs));
        let mut d = vec![0xFF; 4];
        d.extend(6u32.to_le_bytes());
        d.extend((raw.len() as u32).to_le_bytes());
        d.extend(lzokay_native::compress(&raw).unwrap());
        d
    }

    #[test]
    fn reads_and_edits_the_money() {
        let d = made(12_345);
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Actor/Money").unwrap(), 12_345);
        assert_eq!(doc.view.pointer("/Actor/Name").unwrap(), "Player");
        assert_eq!(doc.view.pointer("/Actor/Game").unwrap(), "Call of Pripyat");
        assert_eq!(doc.view.pointer("/Actor/Rank").unwrap(), 250);
        assert_eq!(doc.view.pointer("/Inventory/wpn_pm").unwrap(), 1);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Actor/Money", serde_json::Value::from(500_000)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(&out[..8], &d[..8]);
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Actor/Money").unwrap(), 500_000);
        let (a, b) = (unpack(&d).unwrap(), unpack(&out).unwrap());
        assert_eq!(a.len(), b.len());
        assert!((1..=4).contains(&a.iter().zip(&b).filter(|(x, y)| x != y).count()));
    }

    #[test]
    fn other_files_are_not_taken() {
        let mut d = made(1);
        d[4] = 4;
        assert!(!looks(&d));
        assert!(parse(&d).is_err());
        let mut d = made(1);
        d[20] ^= 0x55;
        let _ = parse(&d);
        assert!(parse(&[0xFF; 40]).is_err());
    }
}


