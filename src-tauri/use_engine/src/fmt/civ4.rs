//! Civilization IV: Beyond the Sword saves (`.CivBeyondSwordSave`).
//!
//! An uncompressed header (game version, required mod, Lock Modified Assets strings, the size of the
//! CvInitCore block, then CvInitCore itself), then the game data as one zlib stream cut into chunks
//! of up to 64 KiB, each led by its length and the run ended by a zero length, then a footer that
//! ends in a checksum byte and an MD5 written as 32 hex characters. The MD5 is taken over a buffer
//! built from header fields, the password hashes, the MD5 of the compressed bytes, the MD5 of the
//! CvInitCore block and a fixed four-byte value. The stream is deflated with a sync flush and no
//! final block, as the game does.
//!
//! Inside the stream come CvGame, CvMap (every plot, then the areas), the 19 teams and then the
//! players; the first player's gold is the sixth value of its block. The layout, the checksum recipe
//! and the zlib details are those of c4lib by David Hankins (MIT, `doc/BTS.schema`,
//! `lib/md5/checksum.cpp`, `lib/layout/layout.cpp`, `lib/zlib/zlib-engine.cpp`), ported here. The
//! sizes of the game's info lists (buildings, techs, units ...) are those of the unmodded game, as
//! listed in civ4save by danofsteel32 (GPL-3.0, `vanilla/enums.py`); a save made with other game
//! data does not line up and is refused.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use md5::Digest;

pub const KIND: &str = "Civilization IV save";

const MP: usize = 19;
const MT: usize = 19;
const BONUS: usize = 35;
const BUILDING_CLASS: usize = 125;
const BUILDING: usize = 159;
const CIVIC: usize = 25;
const COMMERCE: usize = 4;
const CORPORATION: usize = 7;
const DOMAIN: usize = 4;
const IMPROVEMENT: usize = 25;
const PROJECT: usize = 11;
const RELIGION: usize = 7;
const ROUTE: usize = 2;
const SPECIAL_BUILDING: usize = 4;
const SPECIAL_UNIT: usize = 3;
const TECH: usize = 92;
const TERRAIN: usize = 9;
const UNIT_AI: usize = 41;
const UNIT_CLASS: usize = 89;
const UNIT: usize = 123;
const VICTORY: usize = 7;
const VOTE_SOURCE: usize = 2;
const VOTE: usize = 22;
const YIELD: usize = 3;
const GAME_OPTION: usize = 24;
const MP_OPTION: usize = 5;
const MAGIC: [u8; 4] = [0x4D, 0xE6, 0x40, 0xBB];
const CHUNK: usize = 1 << 16;
const MAX_RAW: usize = 256 << 20;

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
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }
    fn i16(&mut self) -> Option<i16> {
        self.take(2).map(|b| i16::from_le_bytes([b[0], b[1]]))
    }
    /// A count stored as a signed 32-bit number, refused when negative or absurd.
    fn count(&mut self) -> Option<usize> {
        let n = self.i32()?;
        (0..=1_000_000).contains(&n).then_some(n as usize)
    }
    /// A small count stored in one signed byte.
    fn count8(&mut self) -> Option<usize> {
        let n = self.take(1)?[0] as i8;
        (n >= 0).then_some(n as usize)
    }
    fn string(&mut self) -> Option<&'a [u8]> {
        let n = self.count()?;
        self.take(n)
    }
    fn wstring(&mut self) -> Option<&'a [u8]> {
        let n = self.count()?;
        self.take(n.checked_mul(2)?)
    }
    fn wtext(&mut self) -> Option<String> {
        let b = self.wstring()?;
        Some(String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
    }
}

/// Where the parts of the file are.
struct Layout {
    lma: Vec<(usize, usize)>,
    size_at: usize,
    init_len: usize,
    game_pw: (usize, usize),
    admin_pw: (usize, usize),
    player_pw: Vec<(usize, usize)>,
    leader: String,
    civ: String,
    chunks_at: usize,
    footer_at: usize,
}

fn layout(d: &[u8]) -> Option<Layout> {
    let mut r = Rd { d, p: 0 };
    let ver = r.u32()?;
    if !(300..400).contains(&ver) {
        return None;
    }
    // Only saves made without a mod: a mod brings its own lists and layout.
    if !r.string()?.is_empty() {
        return None;
    }
    r.string()?;
    r.u32()?;
    let mut lma = vec![];
    for _ in 0..5 {
        let n = r.count()?;
        lma.push((r.p - 4, 4 + n));
        r.skip(n)?;
    }
    let size_at = r.p;
    let init_len = r.u32()? as usize;
    let data_at = r.p + 4;
    r.u32()?; // CvInitCore save flag
    r.i32()?; // game type
    r.wstring()?; // game name
    let span = |r: &mut Rd| -> Option<(usize, usize)> {
        let at = r.p;
        r.wstring()?;
        Some((at, r.p - at))
    };
    let game_pw = span(&mut r)?;
    let admin_pw = span(&mut r)?;
    r.wstring()?; // map script
    r.skip(1 + 7 * 4)?;
    let custom = r.count()?;
    r.skip(4)?;
    r.skip(custom.checked_mul(4)?)?;
    let victories = r.count()?;
    r.skip(victories + GAME_OPTION + MP_OPTION + 1 + 6 * 4)?;
    let leader = r.wtext()?;
    for _ in 1..MP {
        r.wstring()?;
    }
    let civ = r.wtext()?;
    for _ in 1..3 * MP {
        r.wstring()?;
    }
    let mut player_pw = vec![];
    for _ in 0..MP {
        player_pw.push(span(&mut r)?);
    }
    let chunks_at = data_at.checked_add(init_len)?;
    let mut c = Rd { d, p: chunks_at };
    let first = c.u32()? as usize;
    if first == 0 || first > CHUNK || d.get(chunks_at + 4..chunks_at + 6)? != [0x78, 0x9C] {
        return None;
    }
    c.p = chunks_at;
    loop {
        let n = c.u32()? as usize;
        if n == 0 {
            break;
        }
        if n > CHUNK {
            return None;
        }
        c.skip(n)?;
    }
    let footer_at = c.p;
    // The footer ends in the checksum byte, then the MD5 as a 32-character string.
    if d.len() < footer_at + 37 || d[d.len() - 36..d.len() - 32] != 32u32.to_le_bytes() || !d[d.len() - 32..].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    Some(Layout { lma, size_at, init_len, game_pw, admin_pw, player_pw, leader, civ, chunks_at, footer_at })
}

fn packed(d: &[u8], l: &Layout) -> Vec<u8> {
    let mut out = vec![];
    let mut p = l.chunks_at;
    while p + 4 <= l.footer_at {
        let n = u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
        if n == 0 || p + 4 + n > l.footer_at {
            break;
        }
        out.extend_from_slice(&d[p + 4..p + 4 + n]);
        p += 4 + n;
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

/// The MD5 the game keeps at the end of the file, for a file whose compressed bytes are `packed`.
fn rollup(d: &[u8], l: &Layout, packed: &[u8]) -> Option<String> {
    let mut m = md5::Md5::new();
    // The value at offset 4 (the required mod's length) is what the recipe calls its checksum word.
    m.update(d.get(4..8)?);
    m.update(d.get(0..4)?);
    m.update([*d.get(d.len() - 37)?]);
    for &(at, n) in &l.lma {
        m.update(d.get(at..at + n)?);
    }
    m.update(d.get(l.admin_pw.0..l.admin_pw.0 + l.admin_pw.1)?);
    m.update(d.get(l.game_pw.0..l.game_pw.0 + l.game_pw.1)?);
    for &(at, n) in &l.player_pw {
        m.update(d.get(at..at + n)?);
    }
    m.update(32u32.to_le_bytes());
    m.update(hex(&md5::Md5::digest(packed)));
    m.update(32u32.to_le_bytes());
    m.update(hex(&md5::Md5::digest(d.get(l.size_at + 4..l.size_at + 4 + l.init_len)?)));
    m.update(MAGIC);
    Some(hex(&m.finalize()))
}

fn inflate(packed: &[u8]) -> Option<Vec<u8>> {
    let mut z = flate2::Decompress::new(true);
    let mut out = Vec::with_capacity(packed.len().saturating_mul(8).min(MAX_RAW) + CHUNK);
    loop {
        if out.capacity() - out.len() < CHUNK {
            if out.len() > MAX_RAW {
                return None;
            }
            out.reserve(out.len().max(CHUNK));
        }
        let before = (z.total_in(), z.total_out());
        let st = z.decompress_vec(&packed[z.total_in() as usize..], &mut out, flate2::FlushDecompress::Sync).ok()?;
        let all_in = z.total_in() as usize == packed.len();
        if st == flate2::Status::StreamEnd || (all_in && out.len() < out.capacity()) {
            break;
        }
        if (z.total_in(), z.total_out()) == before {
            return None;
        }
    }
    (z.total_in() as usize == packed.len()).then_some(out)
}

fn deflate(raw: &[u8]) -> Option<Vec<u8>> {
    let mut z = flate2::Compress::new(flate2::Compression::default(), true);
    // Room for the whole stream, so the sync flush comes once, at the end, as the game writes it.
    let mut out = Vec::with_capacity(raw.len() + raw.len() / 100 + 4096);
    loop {
        z.compress_vec(&raw[z.total_in() as usize..], &mut out, flate2::FlushCompress::Sync).ok()?;
        if z.total_in() as usize == raw.len() && out.len() < out.capacity() {
            break;
        }
        out.reserve(out.capacity().max(4096));
    }
    Some(out)
}

fn fl_array(r: &mut Rd, item: &mut dyn FnMut(&mut Rd) -> Option<()>) -> Option<()> {
    let slots = r.count()?;
    r.skip(16)?;
    r.skip(slots * 4)?;
    for _ in 0..r.count()? {
        item(r)?;
    }
    Some(())
}

fn vote_option(r: &mut Rd) -> Option<()> {
    r.skip(16)?;
    r.wstring().map(|_| ())
}

fn game(r: &mut Rd) -> Option<()> {
    let flag = r.u32()?;
    if flag < 1 {
        r.skip(4)?;
    }
    r.skip(22 * 4 + 5 + 6 * 4)?;
    r.string()?;
    if flag < 1 {
        r.skip(4)?;
    }
    r.skip(4 * 3 * (MP + MT))?;
    r.skip(4 * (UNIT + UNIT_CLASS + BUILDING_CLASS + PROJECT + CIVIC + VOTE + RELIGION + CORPORATION + 3 * VOTE_SOURCE))?;
    r.skip(SPECIAL_UNIT + SPECIAL_BUILDING + RELIGION + 8 * (RELIGION + CORPORATION))?;
    for _ in 0..2 {
        for _ in 0..r.count()? {
            r.wstring()?;
        }
    }
    fl_array(r, &mut |r| {
        r.skip(5 * 4)?;
        let a = r.count()?;
        r.skip(12 * a)?;
        let b = r.count()?;
        r.skip(12 * b)
    })?;
    fl_array(r, &mut |r| {
        r.skip(8)?;
        for _ in 0..r.count()? {
            vote_option(r)?;
        }
        Some(())
    })?;
    fl_array(r, &mut |r| {
        r.skip(8)?;
        vote_option(r)
    })?;
    r.skip(8)?; // the two random seeds
    for _ in 0..r.count()? {
        r.skip(20)?;
        r.wstring()?;
        r.skip(4)?;
    }
    r.skip(4)?; // sessions
    for size in [8 + 4 * YIELD, 12, 8, 4] {
        let n = r.count()?;
        r.skip(n * size)?;
    }
    r.skip(4 + 8 * BUILDING + 8)
}

fn plot(r: &mut Rd, x: usize, y: usize) -> Option<()> {
    r.skip(4)?;
    if r.i16()? as isize != x as isize || r.i16()? as isize != y as isize {
        return None;
    }
    r.skip(4 + 12 + 4 + 6 + 6 + 1 + 12 + 2 + 24 + 2 * YIELD)?;
    for w in [4, 2, 1, 4, 2, 2, 2, 1, 1, 1, 2, 2] {
        let n = r.count8()?;
        r.skip(w * n)?;
    }
    r.string()?;
    let n = r.count()?;
    r.skip(2 * n)?;
    for _ in 0..r.count8()? {
        let n = r.count()?;
        r.skip(n)?;
    }
    for _ in 0..r.count8()? {
        let n = r.count()?;
        r.skip(2 * n)?;
    }
    let n = r.count()?;
    r.skip(8 * n)
}

fn map(r: &mut Rd) -> Option<(usize, usize)> {
    r.skip(4 + 8)?;
    let w = r.count()?;
    let h = r.count()?;
    if w == 0 || h == 0 || w * h > 1_000_000 {
        return None;
    }
    r.skip(20 + 2 + 8 * BONUS)?;
    for y in 0..h {
        for x in 0..w {
            plot(r, x, y)?;
        }
    }
    fl_array(r, &mut |r| r.skip(4 + 32 + 1 + 4 * MP * 10 + 4 * MT * 4 + 8 * MP + 4 * MP * (YIELD + 2 * UNIT_AI) + 4 * (BONUS + IMPROVEMENT)))?;
    Some((w, h))
}

fn team(r: &mut Rd, id: usize) -> Option<()> {
    r.skip(4 + 24 * 4 + 2)?;
    if r.i32()? as isize != id as isize {
        return None;
    }
    r.skip(4 * MT * 6 + 4 * (COMMERCE + DOMAIN + VOTE_SOURCE) + MT * 7 + VICTORY + 4 * ROUTE)?;
    let mut counts = [0usize; PROJECT];
    for c in counts.iter_mut() {
        *c = r.count()?;
    }
    r.skip(4 * PROJECT)?;
    for c in counts {
        r.skip(4 * c)?;
    }
    r.skip(4 * (PROJECT + UNIT_CLASS + BUILDING_CLASS + BUILDING + 2 * TECH + TERRAIN + VICTORY) + 2 * TECH + 4 * IMPROVEMENT * YIELD)?;
    let n = r.count()?;
    r.skip(4 * n)?;
    r.skip(4 + 4 * MT * 11 + 4)
}

struct Player {
    gold_at: usize,
    per_turn: i32,
    population: i32,
}

fn first_player(raw: &[u8]) -> Option<Player> {
    let mut r = Rd { d: raw, p: 0 };
    game(&mut r)?;
    let (w, h) = map(&mut r)?;
    for id in 0..MT {
        team(&mut r, id)?;
    }
    if r.u32()? > 16 {
        return None;
    }
    let (sx, sy) = (r.i32()?, r.i32()?);
    let fits = |v: i32, n: usize| v == -1 || (0..n as i32).contains(&v);
    if !fits(sx, w) || !fits(sy, h) {
        return None;
    }
    let population = r.i32()?;
    r.skip(8)?;
    let gold_at = r.p;
    let gold = r.i32()?;
    let per_turn = r.i32()?;
    (gold >= 0 && population >= 0).then_some(Player { gold_at, per_turn, population })
}

/// True for a Beyond the Sword file whose header, chunk list and footer line up, even when its game
/// data is refused: other detectors must leave such a file alone.
pub fn is_bts_file(d: &[u8]) -> bool {
    d.len() > 64 && layout(d).is_some()
}

pub fn looks(d: &[u8]) -> bool {
    d.len() > 64 && (300..400).contains(&u32::from_le_bytes([d[0], d[1], d[2], d[3]])) && layout(d).is_some()
}

fn put(outer: &[u8], inner: &[u8]) -> Vec<u8> {
    let Some(l) = layout(outer) else { return vec![] };
    let Some(z) = deflate(inner) else { return vec![] };
    // Never hand over a stream that does not read back as the edited data.
    if inflate(&z).as_deref() != Some(inner) {
        return vec![];
    }
    let mut out = outer[..l.chunks_at].to_vec();
    for part in z.chunks(CHUNK) {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend_from_slice(part);
    }
    out.extend(0u32.to_le_bytes());
    out.extend_from_slice(&outer[l.footer_at..]);
    let Some(nl) = layout(&out) else { return vec![] };
    let Some(sum) = rollup(&out, &nl, &z) else { return vec![] };
    let n = out.len();
    out[n - 32..].copy_from_slice(sum.as_bytes());
    out
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let l = layout(d).ok_or("not a Beyond the Sword save this editor knows (saves made with a mod are not read)")?;
    let z = packed(d, &l);
    if rollup(d, &l, &z).as_deref().map(str::as_bytes) != Some(&d[d.len() - 32..]) {
        return Err("the save's checksum does not match its contents".into());
    }
    let raw = inflate(&z).ok_or("the save's game data could not be unpacked")?;
    let p = first_player(&raw).ok_or("this save's game data does not line up with the unmodded game (a scenario or mod with other lists); it is not opened")?;
    let mut b = Builder::new(&raw);
    b.info(&["Player", "Leader"], l.leader.clone());
    if !l.civ.is_empty() && !l.civ.starts_with("TXT_KEY") {
        b.info(&["Player", "Civilization"], l.civ.clone());
    }
    b.ranged(&["Player", "Gold"], p.gold_at, Kind::I32, 0, i32::MAX as i64);
    b.info(&["Player", "Gold per turn"], p.per_turn);
    b.info(&["Player", "Population"], p.population);
    b.inside(d, put);
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game first. The game data is packed again and the save's checksum is written again for you. Only the first player's gold is read.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &mut Vec<u8>, b: &[u8]) {
        v.extend((b.len() as u32).to_le_bytes());
        v.extend(b);
    }

    fn ws(v: &mut Vec<u8>, t: &str) {
        let u: Vec<u16> = t.encode_utf16().collect();
        v.extend((u.len() as u32).to_le_bytes());
        for c in u {
            v.extend(c.to_le_bytes());
        }
    }

    fn i(v: &mut Vec<u8>, n: i32) {
        v.extend(n.to_le_bytes());
    }

    /// Game data for a 2 x 1 map with nothing in it, then the first player's opening values.
    fn raw(gold: i32) -> Vec<u8> {
        let mut v = vec![];
        i(&mut v, 1);
        v.extend(vec![0u8; 22 * 4 + 5 + 6 * 4]);
        s(&mut v, b"");
        v.extend(vec![0u8; 4 * 3 * (MP + MT)]);
        v.extend(vec![0u8; 4 * (UNIT + UNIT_CLASS + BUILDING_CLASS + PROJECT + CIVIC + VOTE + RELIGION + CORPORATION + 3 * VOTE_SOURCE)]);
        v.extend(vec![0u8; SPECIAL_UNIT + SPECIAL_BUILDING + RELIGION + 8 * (RELIGION + CORPORATION)]);
        v.extend([0u8; 8]);
        for _ in 0..3 {
            v.extend([0u8; 24]);
        }
        v.extend([0u8; 8]);
        v.extend([0u8; 4 + 4 + 16]);
        v.extend(vec![0u8; 4 + 8 * BUILDING + 8]);
        // the map
        v.extend([0u8; 12]);
        i(&mut v, 2);
        i(&mut v, 1);
        v.extend(vec![0u8; 22 + 8 * BONUS]);
        for x in 0..2i16 {
            v.extend([0u8; 4]);
            v.extend(x.to_le_bytes());
            v.extend(0i16.to_le_bytes());
            v.extend(vec![0u8; 4 + 12 + 4 + 6 + 6 + 1 + 12 + 2 + 24 + 2 * YIELD]);
            v.extend([0u8; 12]);
            s(&mut v, b"");
            v.extend([0u8; 4 + 1 + 1 + 4]);
        }
        v.extend([0u8; 24]);
        for t in 0..MT as i32 {
            v.extend(vec![0u8; 4 + 24 * 4 + 2]);
            i(&mut v, t);
            v.extend(vec![0u8; 4 * MT * 6 + 4 * (COMMERCE + DOMAIN + VOTE_SOURCE) + MT * 7 + VICTORY + 4 * ROUTE]);
            v.extend(vec![0u8; 8 * PROJECT]);
            v.extend(vec![0u8; 4 * (PROJECT + UNIT_CLASS + BUILDING_CLASS + BUILDING + 2 * TECH + TERRAIN + VICTORY) + 2 * TECH + 4 * IMPROVEMENT * YIELD]);
            v.extend([0u8; 4]);
            v.extend(vec![0u8; 4 + 4 * MT * 11 + 4]);
        }
        for n in [1, 1, 0, 3, 0, 0, gold, 7] {
            i(&mut v, n);
        }
        v.extend([0u8; 64]);
        v
    }

    fn made(gold: i32) -> Vec<u8> {
        let mut init = vec![];
        i(&mut init, 1);
        i(&mut init, 0);
        ws(&mut init, "Game");
        ws(&mut init, "");
        ws(&mut init, "");
        ws(&mut init, "Map");
        init.extend([0u8; 1 + 28]);
        init.extend([0u8; 8]);
        i(&mut init, 0);
        init.extend([0u8; GAME_OPTION + MP_OPTION + 1 + 24]);
        ws(&mut init, "Player");
        for _ in 1..MP {
            ws(&mut init, "");
        }
        ws(&mut init, "Rome");
        for _ in 1..4 * MP {
            ws(&mut init, "");
        }
        init.extend([0u8; 64]);
        i(&mut init, 1); // the game AI flag
        let mut d = vec![];
        i(&mut d, 302);
        s(&mut d, b"");
        s(&mut d, b"");
        i(&mut d, 0);
        for _ in 0..5 {
            s(&mut d, b"");
        }
        i(&mut d, init.len() as i32 - 4);
        d.extend(&init);
        let z = deflate(&raw(gold)).unwrap();
        for part in z.chunks(CHUNK) {
            d.extend((part.len() as u32).to_le_bytes());
            d.extend(part);
        }
        d.extend([0u8; 4]);
        d.extend([0x11, 0x22, 0x07]);
        s(&mut d, &[b'0'; 32]);
        let l = layout(&d).unwrap();
        let sum = rollup(&d, &l, &z).unwrap();
        let n = d.len();
        d[n - 32..].copy_from_slice(sum.as_bytes());
        d
    }

    #[test]
    fn reads_and_edits_the_gold() {
        let d = made(1_058);
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Player/Gold").unwrap(), 1_058);
        assert_eq!(doc.view.pointer("/Player/Leader").unwrap(), "Player");
        assert_eq!(doc.view.pointer("/Player/Civilization").unwrap(), "Rome");
        assert_eq!(doc.view.pointer("/Player/Gold per turn").unwrap(), 7);
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Player/Gold", serde_json::Value::from(50_000)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_ne!(out[out.len() - 32..], d[d.len() - 32..]);
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Player/Gold").unwrap(), 50_000);
        assert_eq!(out[..100], d[..100]);
    }

    #[test]
    fn a_wrong_checksum_or_layout_is_refused() {
        let mut d = made(5);
        let n = d.len();
        d[n - 1] = if d[n - 1] == b'0' { b'1' } else { b'0' };
        assert!(parse(&d).is_err());
        assert!(!looks(&[0u8; 100]));
        // A Beyond the Sword file is never taken for another game's save (both start with 302).
        assert!(is_bts_file(&made(5)));
        assert!(!crate::fmt::chronicon::looks(&made(5)));
        assert!(parse(&b"\x2e\x01\0\0not a save at all"[..]).is_err());
    }

    #[test]
    fn the_rollup_matches_a_hand_built_buffer() {
        // With no strings, passwords or data, the buffer is: the word at offset 4, the version,
        // the checksum byte, empty strings, the two MD5 strings and the fixed value.
        let d = made(0);
        let l = layout(&d).unwrap();
        let z = packed(&d, &l);
        let mut buf = vec![];
        buf.extend(&d[4..8]);
        buf.extend(&d[0..4]);
        buf.push(d[d.len() - 37]);
        buf.extend([0u8; 4 * (5 + 2 + MP)]);
        buf.extend(32u32.to_le_bytes());
        buf.extend(hex(&md5::Md5::digest(&z)).as_bytes());
        buf.extend(32u32.to_le_bytes());
        buf.extend(hex(&md5::Md5::digest(&d[l.size_at + 4..l.size_at + 4 + l.init_len])).as_bytes());
        buf.extend(MAGIC);
        assert_eq!(rollup(&d, &l, &z).unwrap(), hex(&md5::Md5::digest(&buf)));
    }
}

