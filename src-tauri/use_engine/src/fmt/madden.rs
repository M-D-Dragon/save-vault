//! Madden NFL franchise files (`CAREER-<name>` in `Documents\Madden NFL <year>\saves`).
//!
//! The file is an `FBCHUNKS` header (0x52 bytes, little-endian: the reserved size of the data
//! area at 0x0E, the game build name at 0x22, the zlib stream's length at 0x4A) and one zlib
//! stream at 0x52. The game packs the data in place, so the bytes after the stream, up to the
//! reserved size, are the end of the unpacked data; a rewritten file does the same and keeps
//! its size.
//!
//! The unpacked data is an `FrTk` table file (big-endian): a 0x80-byte header (the table count
//! at 0x14, the length of a reference list at 0x24 in 8-byte entries), the list, then the
//! tables one after another. Each table has a 0x80-byte name, a header with its record size in
//! 32-bit words, capacity, the index of the next free record and the bit offset of every field,
//! then the records, then the strings (and, for some tables, packed blobs). A field sits inside
//! one 32-bit word, counted from the word's lowest bit. Free records form a chain through their
//! first word, starting at the header's next free record.
//!
//! The file does not name its fields (the names live in the game's own schema files, which are
//! not used here). The player fields this reader knows were found by comparing public sample
//! franchise files of Madden NFL 25 and 26 with publicly listed player facts (age, height,
//! weight, jersey number, years in the league) and EA's published player ratings; a layout is
//! only used when every one of its fields sits at the bit offset it was found at, so another
//! game version is refused instead of misread. Contracts, teams and money are not read.

use crate::tree::{child, int_in, Backend, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::Arc;

pub const KIND: &str = "Madden NFL franchise file";

const MAGIC: &[u8] = b"FBCHUNKS";
const DATA: usize = 0x52;
/// Largest unpacked franchise file read (the samples are 13 to 16 MB).
const LIMIT: u64 = 96 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum F {
    Acceleration,
    Age,
    Agility,
    Awareness,
    BCVision,
    BlockShedding,
    BreakSack,
    BreakTackle,
    Carrying,
    Catching,
    CatchInTraffic,
    ChangeOfDirection,
    DeepRouteRunning,
    FinesseMoves,
    FirstName,
    Height,
    HitPower,
    ImpactBlocking,
    Injury,
    Jersey,
    JukeMove,
    Jumping,
    KickAccuracy,
    KickPower,
    KickReturn,
    LastName,
    LeadBlock,
    ManCoverage,
    MediumRouteRunning,
    Overall,
    PassBlockFinesse,
    PassBlockPower,
    PassBlock,
    PlayAction,
    PlayRecognition,
    Position,
    PowerMoves,
    Press,
    Pursuit,
    Release,
    RunBlockFinesse,
    RunBlockPower,
    RunBlock,
    ShortRouteRunning,
    SpectacularCatch,
    Speed,
    SpinMove,
    Stamina,
    StiffArm,
    Strength,
    Tackle,
    ThrowAccuracyDeep,
    ThrowAccuracyMid,
    ThrowAccuracyShort,
    ThrowOnTheRun,
    ThrowPower,
    ThrowUnderPressure,
    Toughness,
    Trucking,
    Weight,
    YearsPro,
    ZoneCoverage,
}
use F::*;

/// The label of a field in the tree, its width in bits, the stored value's offset (weight is
/// kept as pounds over 160) and the range the screen allows. `None` range: read-only.
fn spec(f: F) -> (&'static str, u32, i128, Option<(i128, i128)>) {
    // Legends in the game's own files reach 100.
    let rating = |l| (l, 7, 0, Some((0, 100)));
    match f {
        Age => ("Age", 6, 0, Some((18, 60))),
        YearsPro => ("Years pro", 5, 0, Some((0, 31))),
        Jersey => ("Jersey number", 7, 0, Some((0, 99))),
        Height => ("Height (inches)", 7, 0, Some((60, 90))),
        Weight => ("Weight (lb)", 8, 160, Some((160, 415))),
        Position => ("Position", 6, 0, None),
        // The game works the overall out from the ratings.
        Overall => ("Overall", 7, 0, None),
        FirstName | LastName => ("", 32, 0, None),
        Acceleration => rating("Acceleration"),
        Agility => rating("Agility"),
        Awareness => rating("Awareness"),
        BCVision => rating("Ball carrier vision"),
        BlockShedding => rating("Block shedding"),
        BreakSack => rating("Break sack"),
        BreakTackle => rating("Break tackle"),
        Carrying => rating("Carrying"),
        Catching => rating("Catching"),
        CatchInTraffic => rating("Catch in traffic"),
        ChangeOfDirection => rating("Change of direction"),
        DeepRouteRunning => rating("Deep route running"),
        FinesseMoves => rating("Finesse moves"),
        HitPower => rating("Hit power"),
        ImpactBlocking => rating("Impact blocking"),
        Injury => rating("Injury"),
        JukeMove => rating("Juke move"),
        Jumping => rating("Jumping"),
        KickAccuracy => rating("Kick accuracy"),
        KickPower => rating("Kick power"),
        KickReturn => rating("Kick return"),
        LeadBlock => rating("Lead block"),
        ManCoverage => rating("Man coverage"),
        MediumRouteRunning => rating("Medium route running"),
        PassBlockFinesse => rating("Pass block finesse"),
        PassBlockPower => rating("Pass block power"),
        PassBlock => rating("Pass block"),
        PlayAction => rating("Play action"),
        PlayRecognition => rating("Play recognition"),
        PowerMoves => rating("Power moves"),
        Press => rating("Press"),
        Pursuit => rating("Pursuit"),
        Release => rating("Release"),
        RunBlockFinesse => rating("Run block finesse"),
        RunBlockPower => rating("Run block power"),
        RunBlock => rating("Run block"),
        ShortRouteRunning => rating("Short route running"),
        SpectacularCatch => rating("Spectacular catch"),
        Speed => rating("Speed"),
        SpinMove => rating("Spin move"),
        Stamina => rating("Stamina"),
        StiffArm => rating("Stiff arm"),
        Strength => rating("Strength"),
        Tackle => rating("Tackle"),
        ThrowAccuracyDeep => rating("Throw accuracy deep"),
        ThrowAccuracyMid => rating("Throw accuracy mid"),
        ThrowAccuracyShort => rating("Throw accuracy short"),
        ThrowOnTheRun => rating("Throw on the run"),
        ThrowPower => rating("Throw power"),
        ThrowUnderPressure => rating("Throw under pressure"),
        Toughness => rating("Toughness"),
        Trucking => rating("Trucking"),
        ZoneCoverage => rating("Zone coverage"),
    }
}

/// (field, its index in the table's field list, its bit offset in the record).
const M26_FIELDS: &[(F, u16, u16)] = &[
    (Acceleration, 85, 1486), (Age, 86, 2060), (Agility, 87, 1472), (Awareness, 88, 1461),
    (BCVision, 90, 1447), (BlockShedding, 91, 1440), (BreakSack, 92, 1422), (BreakTackle, 93, 1390),
    (Carrying, 96, 1333), (Catching, 97, 1319), (CatchInTraffic, 98, 1312), (ChangeOfDirection, 99, 1301),
    (DeepRouteRunning, 125, 1269), (FinesseMoves, 128, 1287), (FirstName, 129, 352), (Height, 137, 1326),
    (HitPower, 138, 1344), (ImpactBlocking, 139, 1351), (Injury, 140, 1358), (Jersey, 152, 1376),
    (JukeMove, 153, 1383), (Jumping, 154, 1397), (KickAccuracy, 155, 1408), (KickPower, 156, 1415),
    (KickReturn, 157, 1429), (LastName, 158, 288), (LeadBlock, 164, 1454), (ManCoverage, 168, 1493),
    (MediumRouteRunning, 170, 1504), (Overall, 237, 1991), (PassBlockFinesse, 238, 1998),
    (PassBlockPower, 239, 2005), (PassBlock, 240, 2016), (PlayAction, 243, 2037),
    (PlayRecognition, 250, 1582), (Position, 3, 2066), (PowerMoves, 280, 1781), (Press, 284, 1774),
    (Pursuit, 287, 1767), (Release, 289, 1760), (RunBlockFinesse, 290, 1749), (RunBlockPower, 291, 1742),
    (RunBlock, 292, 1735), (ShortRouteRunning, 298, 1728), (SpectacularCatch, 300, 1717), (Speed, 301, 1710),
    (SpinMove, 302, 1685), (Stamina, 303, 1678), (StiffArm, 304, 1671), (Strength, 305, 1653),
    (Tackle, 307, 1646), (ThrowAccuracyDeep, 312, 1639), (ThrowAccuracyMid, 313, 1632),
    (ThrowAccuracyShort, 315, 1614), (ThrowOnTheRun, 316, 1607), (ThrowPower, 317, 1589),
    (ThrowUnderPressure, 318, 1575), (Toughness, 321, 1568), (Trucking, 324, 1557), (Weight, 329, 928),
    (YearsPro, 332, 2122), (ZoneCoverage, 333, 2023),
];
const M25_FIELDS: &[(F, u16, u16)] = &[
    (Acceleration, 1, 1216), (Age, 2, 1990), (Agility, 3, 1223), (Awareness, 4, 1230), (BCVision, 6, 1237),
    (BlockShedding, 7, 1248), (BreakSack, 8, 1255), (BreakTackle, 9, 1262), (Carrying, 12, 1269),
    (Catching, 13, 1280), (CatchInTraffic, 14, 1287), (ChangeOfDirection, 15, 1294),
    (DeepRouteRunning, 41, 1312), (FinesseMoves, 44, 1326), (FirstName, 45, 320), (Height, 53, 1333),
    (HitPower, 54, 1344), (ImpactBlocking, 55, 1351), (Injury, 56, 1358), (Jersey, 68, 1376),
    (JukeMove, 69, 1383), (Jumping, 70, 1390), (KickAccuracy, 71, 1397), (KickPower, 72, 1408),
    (KickReturn, 73, 1415), (LastName, 74, 256), (LeadBlock, 80, 1422), (ManCoverage, 84, 1440),
    (MediumRouteRunning, 86, 1447), (Overall, 152, 1902), (PassBlockFinesse, 153, 1895),
    (PassBlockPower, 154, 1888), (PassBlock, 155, 1877), (PlayAction, 158, 1856),
    (PlayRecognition, 165, 1813), (Position, 195, 2028), (PowerMoves, 196, 1710), (Press, 199, 1696),
    (Pursuit, 202, 1671), (Release, 204, 1664), (RunBlockFinesse, 205, 1653), (RunBlockPower, 206, 1646),
    (RunBlock, 207, 1639), (ShortRouteRunning, 213, 1614), (SpectacularCatch, 215, 1600), (Speed, 216, 1607),
    (SpinMove, 217, 1621), (Stamina, 218, 1632), (StiffArm, 219, 1678), (Strength, 220, 1685),
    (Tackle, 222, 1703), (ThrowAccuracyDeep, 227, 1717), (ThrowAccuracyMid, 228, 1728),
    (ThrowAccuracyShort, 230, 1760), (ThrowOnTheRun, 231, 1767), (ThrowPower, 232, 1781),
    (ThrowUnderPressure, 233, 1792), (Toughness, 236, 1806), (Trucking, 267, 1824), (Weight, 272, 912),
    (YearsPro, 275, 2090), (ZoneCoverage, 276, 1870),
];

struct Layout {
    game: &'static str,
    record_words: u32,
    field_count: usize,
    fields: &'static [(F, u16, u16)],
}

const LAYOUTS: &[Layout] = &[
    Layout { game: "Madden NFL 26", record_words: 70, field_count: 334, fields: M26_FIELDS },
    Layout { game: "Madden NFL 25", record_words: 66, field_count: 277, fields: M25_FIELDS },
];

/// Position codes as the game stores them (0 to 21).
const POSITIONS: [&str; 22] = ["QB", "HB", "FB", "WR", "TE", "LT", "LG", "C", "RG", "RT", "LE", "RE", "DT", "LOLB", "MLB", "ROLB", "CB", "FS", "SS", "K", "P", "LS"];

/// The screen's tables: title, the position codes in it, and the fields of each player row
/// after the ones every row has.
const GROUPS: &[(&str, &[u32], &[F])] = &[
    ("Quarterbacks", &[0], &[Speed, ThrowPower, ThrowAccuracyShort, ThrowAccuracyMid, ThrowAccuracyDeep, ThrowOnTheRun, ThrowUnderPressure, PlayAction, BreakSack]),
    ("Running backs", &[1, 2], &[Speed, Acceleration, Agility, Strength, Carrying, BreakTackle, Trucking, JukeMove, SpinMove, StiffArm, BCVision, ChangeOfDirection, Catching]),
    ("Receivers", &[3, 4], &[Speed, Acceleration, Agility, Catching, CatchInTraffic, SpectacularCatch, ShortRouteRunning, MediumRouteRunning, DeepRouteRunning, Release, Jumping, RunBlock]),
    ("Offensive line", &[5, 6, 7, 8, 9], &[Strength, RunBlock, RunBlockPower, RunBlockFinesse, PassBlock, PassBlockPower, PassBlockFinesse, ImpactBlocking, LeadBlock]),
    ("Defensive line", &[10, 11, 12], &[Speed, Strength, Tackle, HitPower, PowerMoves, FinesseMoves, BlockShedding, Pursuit, PlayRecognition]),
    ("Linebackers", &[13, 14, 15], &[Speed, Strength, Tackle, HitPower, PowerMoves, FinesseMoves, BlockShedding, Pursuit, PlayRecognition, ManCoverage, ZoneCoverage]),
    ("Defensive backs", &[16, 17, 18], &[Speed, Acceleration, Agility, ManCoverage, ZoneCoverage, Press, PlayRecognition, Catching, Jumping, Tackle, HitPower]),
    ("Kickers, punters and snappers", &[19, 20, 21], &[KickPower, KickAccuracy]),
];

/// Every row has these (the tables show the first few).
const COMMON: &[F] = &[Overall, Age, YearsPro, Awareness, Jersey, Height, Weight, Injury, Stamina, Toughness];

fn le32(d: &[u8], o: usize) -> Option<usize> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn looks(d: &[u8]) -> bool {
    d.len() > DATA + 2
        && d.starts_with(MAGIC)
        && d[8..10] == [1, 0]
        && d[DATA] == 0x78
        && le32(d, 0x4A).is_some_and(|n| n > 2 && DATA + n <= d.len())
        && le32(d, 0x0E).is_some_and(|n| DATA + n == d.len())
}

/// One table of the `FrTk` file (offsets into the unpacked data).
struct Table {
    name: String,
    record_words: usize,
    capacity: usize,
    next_free: usize,
    offsets: Vec<u32>,
    records: usize,
    strings: usize,
    strings_len: usize,
}

fn tables(p: &[u8]) -> Result<Vec<Table>, String> {
    let bad = || "the franchise data is damaged".to_string();
    if !p.starts_with(b"FrTk") {
        return Err("not a franchise file (no FrTk data inside)".into());
    }
    let count = be32(p, 0x14).ok_or_else(bad)? as usize;
    let refs = be32(p, 0x24).ok_or_else(bad)? as usize;
    let mut s = 0x80usize.checked_add(refs.checked_mul(8).ok_or_else(bad)?).ok_or_else(bad)?;
    let mut out = Vec::new();
    for _ in 0..count.min(100_000) {
        let n = s + 0x80;
        let extra = be32(p, n + 0x24).ok_or_else(bad)? as usize;
        let m = n.checked_add(0x28 + extra).ok_or_else(bad)?;
        let h = |k: usize| be32(p, m + 4 * k).map(|v| v as usize).ok_or_else(bad);
        let (t1, t2, t3, words) = (h(4)?, h(5)?, h(6)?, h(14)?);
        if h(9)? != t1 || h(10)? != t1.checked_add(t2).and_then(|x| x.checked_add(t3)).ok_or_else(bad)? || words < 8 {
            return Err(bad());
        }
        let first = m + 0x20;
        let end = first.checked_add(h(10)?).ok_or_else(bad)?;
        if end > p.len() {
            return Err(bad());
        }
        let list = m + 0x40;
        let nlist = words - 8;
        let records = list + 4 * nlist;
        let name = p[s..s + 0x80].split(|&b| b == 0).next().unwrap_or(&[]);
        let offsets = (0..nlist).map(|k| be32(p, list + 4 * k).ok_or_else(bad)).collect::<Result<Vec<_>, _>>()?;
        out.push(Table {
            name: String::from_utf8_lossy(name).into_owned(),
            record_words: h(11)?,
            capacity: h(12)?,
            next_free: h(15)?,
            offsets,
            records,
            strings: first + t1,
            strings_len: t2,
        });
        s = end;
    }
    Ok(out)
}

/// Where one stored number is: the byte offset of its 32-bit word, the lowest bit, the width.
#[derive(Clone, Copy, Debug)]
struct Slot {
    word: usize,
    shift: u32,
    width: u32,
}

impl Slot {
    fn get(&self, p: &[u8]) -> u32 {
        be32(p, self.word).map_or(0, |w| (w >> self.shift) & ((1u64 << self.width) - 1) as u32)
    }
}

#[derive(Clone, Debug)]
struct Leaf {
    slot: Slot,
    bias: i128,
    min: i128,
    max: i128,
}

#[derive(Clone, Debug)]
struct MaddenBackend {
    raw: Arc<Vec<u8>>,
    plain: Arc<Vec<u8>>,
    leaves: Vec<Leaf>,
}

fn unpack(d: &[u8]) -> Result<Vec<u8>, String> {
    unpack_limited(d, LIMIT as usize)
}

/// Unpacks the zlib stream; it must end (with its checksum) exactly at the length the header
/// gives, and unpack to at most `limit` bytes.
fn unpack_limited(d: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    use flate2::{Decompress, FlushDecompress, Status};
    let n = le32(d, 0x4A).ok_or("not a franchise file")?;
    let packed = d.get(DATA..DATA + n).ok_or("the packed data is cut short")?;
    let mut z = Decompress::new(true);
    let mut out: Vec<u8> = Vec::with_capacity(packed.len().saturating_mul(8).min(limit) + 1);
    loop {
        if out.len() == out.capacity() {
            if out.len() > limit {
                return Err("the packed data unpacks to more than this reader handles".into());
            }
            out.reserve((out.len() / 2).max(1 << 20));
        }
        let read = z.total_in() as usize;
        let status = z.decompress_vec(&packed[read..], &mut out, FlushDecompress::Finish).map_err(|e| format!("the packed data doesn't unpack: {e}"))?;
        if out.len() > limit {
            return Err("the packed data unpacks to more than this reader handles".into());
        }
        match status {
            Status::StreamEnd => break,
            _ if z.total_in() as usize == packed.len() && out.len() < out.capacity() => return Err("the packed data is cut short".into()),
            _ => {}
        }
    }
    if z.total_in() as usize != packed.len() {
        return Err("the packed data ends before the length its header gives".into());
    }
    Ok(out)
}

impl Backend for MaddenBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.to_vec());
        }
        let mut plain = self.plain.to_vec();
        for (leaf, v) in changes {
            let l = self.leaves.get(*leaf).ok_or("unknown value")?;
            let n = (int_in(v, l.min, l.max, "this value")? - l.bias) as u32;
            let s = l.slot;
            let mask = (((1u64 << s.width) - 1) as u32) << s.shift;
            let w = be32(&plain, s.word).ok_or("value outside the data")?;
            let w = (w & !mask) | ((n << s.shift) & mask);
            plain[s.word..s.word + 4].copy_from_slice(&w.to_be_bytes());
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::with_capacity(plain.len() / 6), flate2::Compression::best());
        z.write_all(&plain).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        let room = self.raw.len() - DATA;
        if packed.len() > room {
            return Err("the packed franchise data no longer fits the file's reserved size; nothing was written".into());
        }
        // Like the game: the stream, then the rest of the unpacked data up to the reserved size.
        let mut out = self.raw[..DATA].to_vec();
        out.extend_from_slice(&packed);
        let tail_end = room.min(plain.len());
        if packed.len() < tail_end {
            out.extend_from_slice(&plain[packed.len()..tail_end]);
        }
        out.resize(self.raw.len(), 0);
        out[0x4A..0x4E].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        Ok(out)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let l = self.leaves.get(leaf).ok_or("unknown value")?;
        int_in(v, l.min, l.max, "this value").map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

fn c_string(p: &[u8], start: usize, end: usize) -> String {
    let s = p.get(start..end).unwrap_or(&[]);
    let s = s.split(|&b| b == 0).next().unwrap_or(&[]);
    String::from_utf8_lossy(s).into_owned()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Madden NFL franchise file".into());
    }
    let plain = unpack(d)?;
    // The bytes after the stream must be what the game leaves there (the end of the unpacked
    // data, then zeros); anything else is refused, so a rewrite never drops unknown data.
    let n = le32(d, 0x4A).unwrap_or(0);
    // (The unpacked data is usually larger than the reserved size: the game packs it in place
    // and the file ends at the reserved size, so only its part up to there follows the stream.)
    let room = d.len() - DATA;
    let tail = &d[DATA + n..];
    let expect = plain.get(n..plain.len().min(room)).unwrap_or(&[]);
    if !tail.starts_with(expect) || tail[expect.len()..].iter().any(|&b| b != 0) {
        return Err("the bytes after the packed data are not the layout this reader knows".into());
    }
    let all = tables(&plain)?;
    let t = all.iter().find(|t| t.name == "Player").ok_or("this franchise file has no player table")?;
    let layout = LAYOUTS
        .iter()
        .find(|l| {
            l.record_words as usize == t.record_words
                && l.field_count == t.offsets.len()
                && l.fields.iter().all(|&(_, i, bit)| t.offsets.get(i as usize) == Some(&(bit as u32)))
        })
        .ok_or("this Madden version's player layout is not known (Madden NFL 25 and 26 franchise files are read)")?;
    let stride = t.record_words * 4;
    let records_end = t.records.checked_add(t.capacity.checked_mul(stride).ok_or("damaged player table")?).ok_or("damaged player table")?;
    if records_end > t.strings || t.strings + t.strings_len > plain.len() {
        return Err("the player table is damaged".into());
    }
    let slot = |r: usize, f: F| -> Slot {
        let bit = layout.fields.iter().find(|x| x.0 == f).map_or(0, |x| x.2 as usize);
        Slot { word: t.records + r * stride + bit / 32 * 4, shift: (bit % 32) as u32, width: spec(f).1 }
    };
    // Free records: a chain through each one's first word.
    let mut free = HashSet::new();
    let mut n = t.next_free;
    while n < t.capacity && free.insert(n) {
        n = be32(&plain, t.records + n * stride).map_or(usize::MAX, |v| v as usize);
    }
    let text = |r: usize, f: F| -> String {
        let at = slot(r, f).get(&plain) as usize;
        if at >= t.strings_len {
            return String::new();
        }
        c_string(&plain, t.strings + at, t.strings + t.strings_len)
    };
    let mut leaves: Vec<Leaf> = Vec::new();
    let mut editable = HashMap::new();
    let mut groups: Vec<Vec<(i64, String, Map<String, Value>)>> = vec![Vec::new(); GROUPS.len()];
    let mut players = 0;
    for r in 0..t.capacity {
        if free.contains(&r) {
            continue;
        }
        let name = format!("{} {}", text(r, FirstName), text(r, LastName)).trim().to_string();
        if name.is_empty() {
            continue;
        }
        let pos = slot(r, Position).get(&plain);
        let Some(g) = GROUPS.iter().position(|g| g.1.contains(&pos)) else { continue };
        players += 1;
        let mut row = Map::new();
        row.insert("Name".into(), json!(name));
        row.insert("Position".into(), json!(POSITIONS.get(pos as usize).copied().unwrap_or("?")));
        for &f in COMMON.iter().chain(GROUPS[g].2) {
            let (label, _, bias, range) = spec(f);
            if row.contains_key(label) {
                continue;
            }
            let s = slot(r, f);
            row.insert(label.into(), json!(s.get(&plain) as i128 + bias));
            if let Some((min, max)) = range {
                // The leaf's pointer is set once the rows are sorted.
                leaves.push(Leaf { slot: s, bias, min, max });
                row.insert(format!("\u{0}{label}"), json!(leaves.len() - 1));
            }
        }
        let ovr = slot(r, Overall).get(&plain) as i64;
        groups[g].push((ovr, name, row));
    }
    if players == 0 {
        return Err("no players in this franchise file".into());
    }
    let mut root = Map::new();
    root.insert("Game".into(), json!(layout.game));
    root.insert("Players".into(), json!(players));
    for (g, rows) in groups.iter_mut().enumerate() {
        // Best first, as the game's roster screens list them.
        rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let title = GROUPS[g].0;
        let mut arr = Vec::with_capacity(rows.len());
        for (i, (_, _, row)) in rows.drain(..).enumerate() {
            let ptr = child(title_ptr(title).as_str(), &i.to_string());
            let mut clean = Map::new();
            for (k, v) in row {
                if let Some(label) = k.strip_prefix('\u{0}') {
                    if let Some(leaf) = v.as_u64() {
                        editable.insert(child(&ptr, label), leaf as usize);
                    }
                } else {
                    clean.insert(k, v);
                }
            }
            arr.push(Value::Object(clean));
        }
        root.insert(title.into(), Value::Array(arr));
    }
    let backend = MaddenBackend { raw: Arc::new(d.to_vec()), plain: Arc::new(plain), leaves };
    Ok(TreeDoc::new(Value::Object(root), editable, KIND, Box::new(backend)))
}

fn title_ptr(title: &str) -> String {
    child("", title)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A franchise file with a Madden NFL 26 player table of three records: a quarterback,
    /// a free record, and a receiver.
    fn sample() -> Vec<u8> {
        let l = &LAYOUTS[0];
        let rw = l.record_words as usize;
        let cap = 3usize;
        let mut offsets = vec![32u32; l.field_count];
        for &(_, i, bit) in l.fields {
            offsets[i as usize] = bit as u32;
        }
        let strings = b"Player\0One\0\0\0Wide\0Out\0\0\0".to_vec();
        let mut recs = vec![0u8; cap * rw * 4];
        let mut put = |r: usize, f: F, v: u32| {
            let bit = l.fields.iter().find(|x| x.0 == f).unwrap().2 as usize;
            let at = r * rw * 4 + bit / 32 * 4;
            let w = u32::from_be_bytes(recs[at..at + 4].try_into().unwrap());
            let mask = (((1u64 << spec(f).1) - 1) as u32) << (bit % 32);
            let w = (w & !mask) | ((v << (bit % 32)) & mask);
            recs[at..at + 4].copy_from_slice(&w.to_be_bytes());
        };
        put(0, FirstName, 0);
        put(0, LastName, 7);
        put(0, Position, 0);
        put(0, Overall, 88);
        put(0, Speed, 81);
        put(0, ThrowPower, 95);
        put(0, Age, 27);
        put(0, Weight, 60);
        put(2, FirstName, 13);
        put(2, LastName, 18);
        put(2, Position, 3);
        put(2, Overall, 75);
        put(2, Catching, 90);
        put(2, Age, 23);
        // Record 1 is free: its first word points past the end.
        recs[rw * 4..rw * 4 + 4].copy_from_slice(&3u32.to_be_bytes());
        let t1 = 0x20 + 4 * offsets.len() + recs.len();
        let mut p = vec![0u8; 0x80];
        p[..4].copy_from_slice(b"FrTk");
        p[0x14..0x18].copy_from_slice(&1u32.to_be_bytes());
        let mut name = b"Player".to_vec();
        name.resize(0x80, 0);
        p.extend_from_slice(&name);
        let mut n = vec![0u8; 0x28];
        n[0x14..0x18].copy_from_slice(b"SPBF");
        p.extend_from_slice(&n);
        let h: [u32; 16] = [0x40, 0x1000, cap as u32, 0, t1 as u32, strings.len() as u32, 0, 0, u32::from_be_bytes(*b"BSFT"), t1 as u32, (t1 + strings.len()) as u32, rw as u32, cap as u32, offsets.len() as u32, 8 + offsets.len() as u32, 1];
        for v in h {
            p.extend_from_slice(&v.to_be_bytes());
        }
        for o in &offsets {
            p.extend_from_slice(&o.to_be_bytes());
        }
        p.extend_from_slice(&recs);
        p.extend_from_slice(&strings);
        p.extend_from_slice(&[0; 8]);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&p).unwrap();
        let packed = z.finish().unwrap();
        let reserved = p.len() + 64;
        let mut d = vec![0u8; DATA];
        d[..8].copy_from_slice(MAGIC);
        d[8] = 1;
        d[0x0A] = 0x40;
        d[0x0E..0x12].copy_from_slice(&(reserved as u32).to_le_bytes());
        d[0x22..0x2B].copy_from_slice(b"Madden-26");
        d[0x4A..0x4E].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        d.extend_from_slice(&packed);
        d.extend_from_slice(&p[packed.len()..]);
        d.resize(DATA + reserved, 0);
        d
    }

    #[test]
    fn reads_and_writes_players() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Game"), Some(&json!("Madden NFL 26")));
        assert_eq!(doc.view.pointer("/Players"), Some(&json!(2)));
        assert_eq!(doc.view.pointer("/Quarterbacks/0/Name"), Some(&json!("Player One")));
        assert_eq!(doc.view.pointer("/Quarterbacks/0/Throw power"), Some(&json!(95)));
        assert_eq!(doc.view.pointer("/Quarterbacks/0/Weight (lb)"), Some(&json!(220)));
        assert_eq!(doc.view.pointer("/Receivers/0/Position"), Some(&json!("WR")));
        assert_eq!(doc.view.pointer("/Receivers/0/Catching"), Some(&json!(90)));
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert!(!doc.editable.contains_key("/Quarterbacks/0/Overall"), "overall is read-only");
        assert!(!doc.editable.contains_key("/Quarterbacks/0/Position"));
        assert!(doc.set("/Quarterbacks/0/Speed", json!(101)).is_err());
        doc.set("/Quarterbacks/0/Speed", json!(99)).unwrap();
        doc.set("/Quarterbacks/0/Weight (lb)", json!(231)).unwrap();
        doc.set("/Receivers/0/Age", json!(30)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len(), "the file keeps its reserved size");
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Quarterbacks/0/Speed"), Some(&json!(99)));
        assert_eq!(back.view.pointer("/Quarterbacks/0/Throw power"), Some(&json!(95)));
        assert_eq!(back.view.pointer("/Quarterbacks/0/Weight (lb)"), Some(&json!(231)));
        assert_eq!(back.view.pointer("/Receivers/0/Age"), Some(&json!(30)));
        assert_eq!(back.view.pointer("/Receivers/0/Catching"), Some(&json!(90)));
        // Only the edited bits changed in the unpacked data.
        let (a, b) = (unpack(&d).unwrap(), unpack(&out).unwrap());
        assert_eq!(a.len(), b.len());
        assert_eq!(a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count(), 3, "three words changed");
    }

    #[test]
    fn an_unknown_layout_is_refused() {
        let d = sample();
        let mut p = unpack(&d).unwrap();
        // Move one known field: the layout no longer matches and nothing is guessed.
        let t = &tables(&p).unwrap()[0];
        let list = t.records - 4 * t.offsets.len();
        let at = list + 4 * LAYOUTS[0].fields[0].1 as usize;
        p[at + 3] ^= 1;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&p).unwrap();
        let packed = z.finish().unwrap();
        let mut e = d[..DATA].to_vec();
        e[0x4A..0x4E].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        e.extend_from_slice(&packed);
        e.extend_from_slice(&p[packed.len()..]);
        e.resize(d.len(), 0);
        assert!(parse(&e).unwrap_err().contains("not known"));
        assert!(!looks(&d[..d.len() - 1]));
    }

    #[test]
    fn damaged_or_oversized_streams_are_refused() {
        let d = sample();
        let plain = unpack(&d).unwrap();
        assert!(unpack_limited(&d, plain.len()).is_ok());
        assert!(unpack_limited(&d, plain.len() - 1).unwrap_err().contains("more than"));
        // A stream length one short: the stream doesn't reach its end.
        let mut e = d.clone();
        let n = le32(&d, 0x4A).unwrap();
        e[0x4A..0x4E].copy_from_slice(&((n - 1) as u32).to_le_bytes());
        assert!(parse(&e).is_err());
        // A stream length one long: the stream ends before it.
        let mut e = d.clone();
        e[0x4A..0x4E].copy_from_slice(&((n + 1) as u32).to_le_bytes());
        assert!(parse(&e).is_err());
    }

    #[test]
    fn an_unexpected_tail_is_refused() {
        let d = sample();
        let mut e = d.clone();
        *e.last_mut().unwrap() = 1;
        assert!(parse(&e).unwrap_err().contains("after the packed data"));
        let n = le32(&d, 0x4A).unwrap();
        let mut e = d.clone();
        e[DATA + n] ^= 0xFF;
        assert!(parse(&e).unwrap_err().contains("after the packed data"));
    }

    /// `MADDEN_SAVE=<CAREER-file> cargo test --release --lib madden -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_file_round_trips() {
        let Ok(p) = std::env::var("MADDEN_SAVE") else { return };
        let d = std::fs::read(p).unwrap();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        println!("{} players: {}", doc.view["Game"], doc.view["Players"]);
        for (title, _, _) in GROUPS {
            let rows = doc.view[*title].as_array().unwrap();
            println!("{title}: {} rows, first {}", rows.len(), rows.first().map(|r| r.to_string()).unwrap_or_default());
        }
        assert_eq!(doc.to_bytes().unwrap(), d);
        let speed = doc.view.pointer("/Quarterbacks/0/Speed").and_then(Value::as_i64).unwrap();
        let new = if speed >= 99 { 98 } else { speed + 1 };
        doc.set("/Quarterbacks/0/Speed", json!(new)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Quarterbacks/0/Speed"), Some(&json!(new)));
        let (a, b) = (unpack(&d).unwrap(), unpack(&out).unwrap());
        assert_eq!(a.len(), b.len());
        assert_eq!(a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count(), 1, "one word changed");
        assert_eq!(back.view, doc.view, "nothing else moved");
    }
}
