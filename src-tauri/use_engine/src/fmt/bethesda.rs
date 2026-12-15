//! Bethesda Creation Engine saves: Skyrim (LE, Special/Anniversary Edition, VR,
//! Enderal) `.ess` and Fallout 4 `.fos`.
//!
//! Layout: magic, header (player name, level, location, race…), screenshot, then the
//! game data (LZ4- or zlib-compressed in Skyrim SE). The game data starts with the
//! plugin list and a file location table, followed by "global data" tables. We
//! expose the header (read-only), the Misc Stats and the Global Variables (game
//! time, day counters…); those are fixed-size values, so they're patched in place
//! and the data is recompressed. Inventory, skills and the like live in "change
//! forms", whose format isn't documented well enough to edit safely.

use crate::tree::{Backend, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Game {
    Skyrim,
    Fallout4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compression {
    None,
    Zlib,
    Lz4,
}

mod achr;

struct R<'a> {
    d: &'a [u8],
    i: usize,
}

impl R<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8], String> {
        let b = self.d.get(self.i..self.i + n).ok_or("unexpected end of save")?;
        self.i += n;
        Ok(b)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    /// u16 length + text, see `legacy_text`.
    fn wstring(&mut self) -> Result<String, String> {
        Ok(legacy_text(self.wbytes()?))
    }
    /// u16 length + the text's bytes as stored.
    fn wbytes(&mut self) -> Result<&[u8], String> {
        let n = self.u16()? as usize;
        self.bytes(n)
    }
    /// Variable-size value: low two bits give the width (1, 2 or 4 bytes).
    fn vsval(&mut self) -> Result<u32, String> {
        let b0 = self.u8()? as u32;
        Ok(match b0 & 3 {
            0 => b0 >> 2,
            1 => (b0 | (self.u8()? as u32) << 8) >> 2,
            _ => (b0 | (self.u8()? as u32) << 8 | (self.u16()? as u32) << 16) >> 2,
        })
    }
}

/// Text the games write in the code page of the player's Windows: UTF-8 when the bytes are valid
/// UTF-8 (the newer games), Windows-1251 when they read as Cyrillic (the high bytes are all
/// Cyrillic letters, at least two of them side by side), otherwise Windows-1252.
pub(super) fn legacy_text(b: &[u8]) -> String {
    if !b.is_ascii() {
        if let Ok(s) = std::str::from_utf8(b) {
            return s.to_string();
        }
        if reads_as_cp1251(b) {
            return b.iter().map(|&c| cp1251(c)).collect();
        }
    }
    b.iter().map(|&c| cp1252(c)).collect()
}

/// The Cyrillic letters of Windows-1251 (Russian, Ukrainian, Belarusian, Bulgarian, Serbian).
fn cyrillic(b: u8) -> bool {
    matches!(b, 0xC0..=0xFF | 0xA8 | 0xB8 | 0xA5 | 0xB4 | 0xAA | 0xBA | 0xAF | 0xBF | 0xB2 | 0xB3)
}

fn reads_as_cp1251(b: &[u8]) -> bool {
    let high = b.iter().filter(|&&c| c >= 0x80).count();
    // A word with an accent among Latin letters ("pää") is Latin, not Cyrillic.
    let mixed = b.split(|c| !c.is_ascii_alphanumeric() && *c < 0x80).any(|w| w.iter().any(|&c| c >= 0x80) && w.iter().any(|c| c.is_ascii_alphabetic()));
    high >= 2 && !mixed && b.iter().filter(|&&c| c >= 0x80).all(|&c| cyrillic(c)) && b.windows(2).any(|w| w[0] >= 0x80 && w[1] >= 0x80)
}

fn cp1251(b: u8) -> char {
    let c = match b {
        0xC0..=0xFF => 0x0410 + (b as u32 - 0xC0),
        0xA8 => 0x0401,
        0xB8 => 0x0451,
        0xA5 => 0x0490,
        0xB4 => 0x0491,
        0xAA => 0x0404,
        0xBA => 0x0454,
        0xAF => 0x0407,
        0xBF => 0x0457,
        0xB2 => 0x0406,
        0xB3 => 0x0456,
        _ => b as u32,
    };
    char::from_u32(c).unwrap_or('?')
}

/// The code pages a player can pick to read a save's header text, for a save made on a
/// Windows set to a language `legacy_text` can't recognise. The first is automatic.
pub const TEXT_ENCODINGS: [&str; 10] = {
    use crate::i18n::tx;
    [
        tx("Auto"),
        tx("Western"),
        tx("Cyrillic"),
        tx("Central European"),
        tx("Greek"),
        tx("Turkish"),
        tx("Japanese"),
        tx("Simplified Chinese"),
        tx("Traditional Chinese"),
        tx("Korean"),
    ]
};

fn text_encoding(i: usize) -> Option<&'static encoding_rs::Encoding> {
    Some(match i {
        1 => encoding_rs::WINDOWS_1252,
        2 => encoding_rs::WINDOWS_1251,
        3 => encoding_rs::WINDOWS_1250,
        4 => encoding_rs::WINDOWS_1253,
        5 => encoding_rs::WINDOWS_1254,
        6 => encoding_rs::SHIFT_JIS,
        7 => encoding_rs::GBK,
        8 => encoding_rs::BIG5,
        9 => encoding_rs::EUC_KR,
        _ => return None,
    })
}

/// Text in the encoding at `TEXT_ENCODINGS[enc]`. Valid UTF-8 that isn't plain ASCII stays
/// UTF-8 whatever is picked (the newer games write UTF-8, which no code page reads correctly).
pub fn decode_text(b: &[u8], enc: usize) -> String {
    match text_encoding(enc) {
        Some(e) if b.is_ascii() || std::str::from_utf8(b).is_err() => e.decode_without_bom_handling(b).0.into_owned(),
        _ => legacy_text(b),
    }
}

/// The header's text fields as stored, so a screen can show them in another encoding
/// (the view holds them as `legacy_text` read them). Shown only: these are never written.
#[derive(Debug)]
pub struct HeaderText {
    /// (key under "Save", bytes)
    pub fields: Vec<(&'static str, Vec<u8>)>,
}

impl HeaderText {
    /// Does any field have bytes an encoding could read differently?
    pub fn needs_choice(&self) -> bool {
        self.fields.iter().any(|(_, b)| !b.is_ascii() && std::str::from_utf8(b).is_err())
    }

    pub fn get(&self, key: &str, enc: usize) -> Option<String> {
        self.fields.iter().find(|(k, _)| *k == key).map(|(_, b)| decode_text(b, enc))
    }

    /// Identifies the save for remembering the choice.
    pub fn id(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.fields.hash(&mut h);
        h.finish()
    }
}

pub(super) fn cp1252(b: u8) -> char {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8D}Ž\u{8F}\u{90}‘’“”•–—˜™š›œ\u{9D}žŸ";
    match b {
        0x80..=0x9F => HIGH.chars().nth((b - 0x80) as usize).unwrap(),
        _ => b as char,
    }
}

/// Where the game data starts and how it's stored.
struct Container {
    game: Game,
    /// Bytes before the game data (magic, header, screenshot).
    prefix: usize,
    compression: Compression,
    header: Map<String, Value>,
    /// Where the header keeps the level (a copy of the player's real level).
    level_at: usize,
    texts: HeaderText,
}

fn container(d: &[u8]) -> Result<Container, String> {
    let (game, magic) = if d.starts_with(b"TESV_SAVEGAME") {
        (Game::Skyrim, 13)
    } else if d.starts_with(b"FO4_SAVEGAME") {
        (Game::Fallout4, 12)
    } else {
        return Err("not a Bethesda save".into());
    };
    let mut r = R { d, i: magic };
    let header_size = r.u32()? as usize;
    let header_end = r.i + header_size;
    let version = r.u32()?;
    let save_number = r.u32()?;
    let mut h = Map::new();
    let mut texts = HeaderText { fields: vec![] };
    let mut text = |r: &mut R, h: &mut Map<String, Value>, key: &'static str| -> Result<(), String> {
        let b = r.wbytes()?.to_vec();
        h.insert(key.into(), Value::from(legacy_text(&b)));
        texts.fields.push((key, b));
        Ok(())
    };
    text(&mut r, &mut h, "Player name")?;
    let level_at = r.i;
    h.insert("Level".into(), Value::from(r.u32()?));
    text(&mut r, &mut h, "Location")?;
    text(&mut r, &mut h, if game == Game::Skyrim { "In-game date" } else { "Play time" })?;
    text(&mut r, &mut h, "Race")?;
    h.insert("Sex".into(), Value::from(if r.u16()? == 1 { "Female" } else { "Male" }));
    h.insert("Experience".into(), crate::tree::f32_value(r.f32()?));
    h.insert("Experience for next level".into(), crate::tree::f32_value(r.f32()?));
    h.insert("Save number".into(), Value::from(save_number));
    r.bytes(8)?; // file time
    let width = r.u32()? as usize;
    let height = r.u32()? as usize;
    let se = game == Game::Skyrim && version >= 12;
    let compression = if se {
        match r.u16()? {
            0 => Compression::None,
            1 => Compression::Zlib,
            2 => Compression::Lz4,
            _ => return Err("unknown compression".into()),
        }
    } else {
        Compression::None
    };
    if r.i != header_end {
        return Err("unexpected save header layout".into());
    }
    let bpp = if game == Game::Skyrim && version < 12 { 3 } else { 4 };
    let prefix = header_end + width * height * bpp;
    if prefix > d.len() {
        return Err("truncated save".into());
    }
    Ok(Container { game, prefix, compression, header: h, level_at, texts })
}

fn decompress(d: &[u8], c: &Container) -> Result<Vec<u8>, String> {
    let rest = &d[c.prefix..];
    match c.compression {
        Compression::None => Ok(rest.to_vec()),
        _ => {
            let mut r = R { d: rest, i: 0 };
            let len = r.u32()? as usize;
            let clen = r.u32()? as usize;
            let body = rest.get(8..8 + clen).ok_or("truncated save")?;
            if 8 + clen != rest.len() {
                return Err("unexpected data after the compressed save".into());
            }
            let out = match c.compression {
                Compression::Lz4 => lz4_flex::block::decompress(body, len).map_err(|e| e.to_string())?,
                _ => {
                    let mut out = Vec::new();
                    flate2::read::ZlibDecoder::new(body).read_to_end(&mut out).map_err(|e| e.to_string())?;
                    out
                }
            };
            if out.len() != len {
                return Err("decompressed size doesn't match".into());
            }
            Ok(out)
        }
    }
}

fn recompress(d: &[u8], c: &Container, body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = d[..c.prefix].to_vec();
    match c.compression {
        Compression::None => out.extend_from_slice(body),
        _ => {
            let packed = match c.compression {
                Compression::Lz4 => lz4_flex::block::compress(body),
                _ => {
                    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                    e.write_all(body).map_err(|e| e.to_string())?;
                    e.finish().map_err(|e| e.to_string())?
                }
            };
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&packed);
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum Field {
    I32(usize),
    F32(usize),
    /// The player's level: in the player's base record (`body`, 16-bit) and the header (`raw`).
    Level { body_at: usize, header_at: usize },
    /// An item count in the player's own change form: its position in that form's data,
    /// and how many the character starts with (the save stores the difference from that).
    Count { at: usize, base: i32 },
    /// Fallout 4 caps: the plain stack's count in the player's change form, and how many
    /// caps the other stacks hold (the game shows the sum).
    Caps { at: usize, others: i32 },
    /// A whole number kept as a float in the player's change form (Fallout 4 S.P.E.C.I.A.L.).
    Special { at: usize },
    /// A Fallout 4 magazine perk's rank byte (issues read), 1 to the magazine's issue count.
    PerkRank { at: usize, max: u8 },
    /// A Skyrim skill level (a float in the player's change form, 15 to 100), and where the
    /// "Skill Increases" statistic is in the game data: it moves by the same amount, so it
    /// keeps agreeing with the skills (the check the skills are offered on).
    Skill { at: usize, stat: usize },
}

/// The player's reference change form, unpacked.
#[derive(Clone, Debug)]
struct PlayerForm {
    form: Form,
    /// The form's data as the game reads it (inflated when it's stored packed).
    data: Vec<u8>,
    /// Where the file location table is in the game data.
    table: usize,
}

#[derive(Clone, Debug)]
struct BethBackend {
    raw: Vec<u8>,
    body: Vec<u8>,
    fields: Vec<Field>,
    texts: std::sync::Arc<HeaderText>,
    player: Option<PlayerForm>,
    /// Skyrim skills: the "Skill Increases" statistic and the skills' sum as read, so the
    /// statistic can follow skill edits on screen.
    skill_base: Option<(i64, i64)>,
}

/// The statistic that moves with Skyrim's skill levels.
const SKILL_INCREASES: &str = "/Misc stats/Skill Increases";

impl Backend for BethBackend {
    fn derived(&self, leaf: usize, view: &Value) -> Vec<(String, Value)> {
        let (Field::Skill { .. }, Some((stat, sum))) = (&self.fields[leaf], self.skill_base) else { return vec![] };
        let Some(skills) = view.get("Skills").and_then(Value::as_object) else { return vec![] };
        let now: i64 = skills.values().filter_map(Value::as_i64).sum();
        vec![(SKILL_INCREASES.into(), Value::from(stat + now - sum))]
    }

    fn write(&self, view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let mut body = self.body.clone();
        let mut raw = self.raw.clone();
        let mut player = None;
        // Where the statistic that follows skill changes is, once a skill changes.
        let mut skill_stat: Option<usize> = None;
        for (leaf, v) in changes {
            let (at, bytes) = match self.fields[*leaf] {
                Field::Caps { at, others } => {
                    let n = crate::tree::int_in(v, i128::from(others), i32::MAX as i128, "Caps")? as i32 - others;
                    let p = self.player.as_ref().ok_or("no item list")?;
                    let data = player.get_or_insert_with(|| p.data.clone());
                    data[at..at + 4].copy_from_slice(&n.to_le_bytes());
                    continue;
                }
                Field::Count { at, base } => {
                    let n = crate::tree::int_in(v, 0, i32::MAX as i128, "The count")? as i32 - base;
                    let p = self.player.as_ref().ok_or("no item list")?;
                    let data = player.get_or_insert_with(|| p.data.clone());
                    data[at..at + 4].copy_from_slice(&n.to_le_bytes());
                    continue;
                }
                Field::Special { at } => {
                    let n = crate::tree::int_in(v, 1, 100, "This value")? as f32;
                    let p = self.player.as_ref().ok_or("no item list")?;
                    let data = player.get_or_insert_with(|| p.data.clone());
                    data[at..at + 4].copy_from_slice(&n.to_le_bytes());
                    continue;
                }
                Field::Skill { at, stat } => {
                    let n = crate::tree::int_in(v, 15, 100, "The skill")? as f32;
                    let p = self.player.as_ref().ok_or("no skill list")?;
                    let data = player.get_or_insert_with(|| p.data.clone());
                    data[at..at + 4].copy_from_slice(&n.to_le_bytes());
                    skill_stat = Some(stat);
                    continue;
                }
                Field::PerkRank { at, max } => {
                    let n = crate::tree::int_in(v, 1, i128::from(max), "Issues read")? as u8;
                    let p = self.player.as_ref().ok_or("no perk list")?;
                    let data = player.get_or_insert_with(|| p.data.clone());
                    data[at] = n;
                    continue;
                }
                Field::I32(at) => (at, (crate::tree::int_in(v, i32::MIN as i128, i32::MAX as i128, "This value")? as i32).to_le_bytes()),
                Field::F32(at) => (at, (v.as_f64().ok_or("expected a number")? as f32).to_le_bytes()),
                Field::Level { body_at, header_at } => {
                    let n = crate::tree::int_in(v, 1, 32767, "The level")? as u16;
                    body[body_at..body_at + 2].copy_from_slice(&n.to_le_bytes());
                    raw[header_at..header_at + 4].copy_from_slice(&u32::from(n).to_le_bytes());
                    continue;
                }
            };
            body[at..at + 4].copy_from_slice(&bytes);
        }
        // The statistic as the screen shows it (it follows skill edits there and can't be
        // changed on its own while the skills are offered).
        if let Some(stat) = skill_stat {
            let v = view.pointer(SKILL_INCREASES).ok_or("no statistics")?;
            let now = crate::tree::int_in(v, i32::MIN as i128, i32::MAX as i128, "Skill Increases")? as i32;
            body.get_mut(stat..stat + 4).ok_or("no statistics")?.copy_from_slice(&now.to_le_bytes());
        }
        if let (Some(data), Some(p)) = (player, &self.player) {
            body = replace_form(&body, p, &data)?;
        }
        let c = container(&raw)?;
        recompress(&raw, &c, &body)
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        if matches!(self.fields[leaf], Field::F32(_)) {
            crate::tree::round_f32(v)
        } else {
            v
        }
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        match self.fields[leaf] {
            Field::Level { .. } => crate::tree::int_in(v, 1, 32767, "The level").map(|_| ()),
            Field::Caps { others, .. } => crate::tree::int_in(v, i128::from(others), i32::MAX as i128, "Caps").map(|_| ()),
            Field::Count { .. } => crate::tree::int_in(v, 0, i32::MAX as i128, "The count").map(|_| ()),
            Field::Special { .. } => crate::tree::int_in(v, 1, 100, "This value").map(|_| ()),
            Field::PerkRank { max, .. } => crate::tree::int_in(v, 1, i128::from(max), "Issues read").map(|_| ()),
            Field::Skill { .. } => crate::tree::int_in(v, 15, 100, "The skill").map(|_| ()),
            Field::I32(_) => crate::tree::int_in(v, i32::MIN as i128, i32::MAX as i128, "This value").map(|_| ()),
            Field::F32(_) => v.as_f64().filter(|f| f.is_finite() && f.abs() < 3e38).map(|_| ()).ok_or_else(|| "expected a number".into()),
        }
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }

    fn attachment(&self) -> Option<std::sync::Arc<dyn std::any::Any + Send + Sync>> {
        Some(self.texts.clone())
    }
}

/// Position of the file location table in the game data, by trying the possible
/// plugin-list layouts and checking the table's own consistency.
fn location_table(body: &[u8], game: Game) -> Result<usize, String> {
    let mut r = R { d: body, i: 0 };
    let _form_version = r.u8()?;
    if game == Game::Fallout4 {
        r.wstring()?; // game version
    }
    let plugin_size = r.u32()? as usize;
    r.bytes(plugin_size)?;
    let after_plugins = r.i;
    // With or without the light-plugin (ESL) list.
    let mut candidates = vec![after_plugins];
    if let Ok(n) = (R { d: body, i: after_plugins }).u16() {
        let mut r2 = R { d: body, i: after_plugins + 2 };
        if (0..n).all(|_| r2.wstring().is_ok()) {
            candidates.push(r2.i);
        }
    }
    for p in candidates {
        let mut t = R { d: body, i: p };
        let offs: Vec<u32> = (0..6).filter_map(|_| t.u32().ok()).collect();
        if offs.len() < 6 {
            continue;
        }
        // globalDataTable1 < globalDataTable2 < changeForms < globalDataTable3, and the first
        // global data entry right after the table is type 0 (Misc Stats).
        let first = p + 25 * 4;
        let ordered = offs[2] < offs[3] && offs[3] <= offs[4] && offs[4] <= offs[5];
        if ordered && body.get(first..first + 4) == Some(&[0, 0, 0, 0][..]) {
            return Ok(p);
        }
    }
    Err("couldn't find the save's data tables".into())
}

fn global_name(form: u32) -> Option<&'static str> {
    Some(match form {
        0x35 => crate::i18n::tx("Game year"),
        0x36 => crate::i18n::tx("Game month"),
        0x37 => crate::i18n::tx("Game day"),
        0x38 => crate::i18n::tx("Game hour"),
        0x39 => crate::i18n::tx("Days passed"),
        0x3A => crate::i18n::tx("Time scale"),
        _ => return None,
    })
}

/// One change form's place in the game data.
#[derive(Clone, Copy, Debug)]
struct Form {
    /// Start of the form's header.
    at: usize,
    /// Size of the header.
    head: usize,
    /// Stored size of the data.
    l1: usize,
    /// Unpacked size when the data is stored packed (zlib), else 0.
    l2: usize,
    flags: u32,
    ty: u8,
}

/// Start of the change forms in the game data and how many there are. The table's
/// offsets count from the start of the file, the game data from somewhere after it.
fn change_form_span(body: &[u8], table: usize) -> Option<(usize, usize)> {
    let u = |o: usize| body.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let base = (u(table + 8)? as usize).checked_sub(table + 100)?;
    Some(((u(table + 16)? as usize).checked_sub(base)?, u(table + 36)? as usize))
}

/// The change form with this id and type, when it lies whole inside the game data.
fn find_form(body: &[u8], table: usize, id: u32, ty: u8) -> Option<Form> {
    let u = |o: usize| body.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let (mut o, n) = change_form_span(body, table)?;
    for _ in 0..n {
        let fid = (u32::from(*body.get(o)?) << 16) | (u32::from(*body.get(o + 1)?) << 8) | u32::from(*body.get(o + 2)?);
        let flags = u(o + 3)?;
        let fty = *body.get(o + 7)?;
        let (l1, l2, head) = match fty >> 6 {
            0 => (usize::from(*body.get(o + 9)?), usize::from(*body.get(o + 10)?), 11),
            1 => (usize::from(u16::from_le_bytes([*body.get(o + 9)?, *body.get(o + 10)?])), usize::from(u16::from_le_bytes([*body.get(o + 11)?, *body.get(o + 12)?])), 13),
            _ => (u(o + 9)? as usize, u(o + 13)? as usize, 17),
        };
        let end = o.checked_add(head)?.checked_add(l1)?;
        if end > body.len() {
            return None;
        }
        if fid == id && fty & 0x3F == ty {
            return Some(Form { at: o, head, l1, l2, flags, ty: fty });
        }
        o = end;
    }
    None
}

/// Where the player's level is in the game data: the base record NPC_ 0x000007's change
/// form, when it holds actor base data (ACBS, level at +8) and isn't compressed. Order of
/// a change form's data follows UESP's table (form flags first, then ACBS).
fn player_level(body: &[u8], table: usize) -> Option<usize> {
    let f = find_form(body, table, 0x40_0007, 9)?;
    // ACBS present, data stored as is.
    if f.flags & 0x2 == 0 || f.l2 != 0 {
        return None;
    }
    let acbs = f.at + f.head + if f.flags & 0x1 != 0 { 6 } else { 0 };
    (acbs + 24 <= f.at + f.head + f.l1).then_some(acbs + 8)
}

/// The player's own reference (0x000014) with its data unpacked.
fn player_form(body: &[u8], table: usize) -> Option<PlayerForm> {
    let form = find_form(body, table, 0x40_0014, 1)?;
    let stored = &body[form.at + form.head..form.at + form.head + form.l1];
    let data = if form.l2 > 0 {
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(stored).take(form.l2 as u64 + 1).read_to_end(&mut out).ok()?;
        if out.len() != form.l2 {
            return None;
        }
        out
    } else {
        stored.to_vec()
    };
    Some(PlayerForm { form, data, table })
}

/// The game data with the player's change form holding `data` instead. A packed form is
/// packed again; when its stored size changes, the offsets of everything after it in the
/// file location table move by the difference.
fn replace_form(body: &[u8], p: &PlayerForm, data: &[u8]) -> Result<Vec<u8>, String> {
    let f = p.form;
    if data.len() != p.data.len() {
        return Err("the item list changed size".into());
    }
    let start = f.at + f.head;
    if f.l2 == 0 {
        let mut out = body.to_vec();
        out[start..start + f.l1].copy_from_slice(data);
        return Ok(out);
    }
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).map_err(|e| e.to_string())?;
    let packed = e.finish().map_err(|e| e.to_string())?;
    // The size fields keep their width.
    let limit = match f.ty >> 6 {
        0 => 0xFF,
        1 => 0xFFFF,
        _ => u32::MAX as usize,
    };
    if packed.len() > limit {
        return Err("the changed item list doesn't fit its place in the save".into());
    }
    let mut out = Vec::with_capacity(body.len() + packed.len());
    out.extend_from_slice(&body[..start]);
    out.extend_from_slice(&packed);
    out.extend_from_slice(&body[start + f.l1..]);
    match f.ty >> 6 {
        0 => out[f.at + 9] = packed.len() as u8,
        1 => out[f.at + 9..f.at + 11].copy_from_slice(&(packed.len() as u16).to_le_bytes()),
        _ => out[f.at + 9..f.at + 13].copy_from_slice(&(packed.len() as u32).to_le_bytes()),
    }
    // Offsets in the table count from the start of the file; this form's own, the same way.
    let u = |o: usize| u32::from_le_bytes(body[o..o + 4].try_into().unwrap());
    let base = u(p.table + 8) as usize - (p.table + 100);
    let form_at = (f.at + base) as u32;
    for i in 0..6 {
        let o = p.table + i * 4;
        let v = u(o);
        if v > form_at {
            let moved = i64::from(v) + packed.len() as i64 - f.l1 as i64;
            out[o..o + 4].copy_from_slice(&u32::try_from(moved).map_err(|_| "the save would grow too large")?.to_le_bytes());
        }
    }
    Ok(out)
}

/// The save's own form id list (items of add-ons and mods are stored as a place in it).
fn form_ids(body: &[u8], table: usize) -> Vec<u32> {
    let u = |o: usize| body.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let read = || {
        let base = (u(table + 8)? as usize).checked_sub(table + 100)?;
        let at = (u(table)? as usize).checked_sub(base)?;
        let n = u(at)? as usize;
        if n > (body.len().saturating_sub(at + 4)) / 4 {
            return None;
        }
        Some((0..n).filter_map(|i| u(at + 4 + i * 4)).collect())
    };
    read().unwrap_or_default()
}

/// The save's full (not light) plugin file names, lower case, in load order.
fn plugins(body: &[u8], game: Game) -> Vec<String> {
    let read = || -> Result<Vec<String>, String> {
        let mut r = R { d: body, i: 1 };
        if game == Game::Fallout4 {
            r.wstring()?;
        }
        r.u32()?;
        let n = r.u8()?;
        (0..n).map(|_| r.wstring().map(|s| s.to_lowercase())).collect()
    };
    read().unwrap_or_default()
}

/// Base-game and add-on items of Skyrim: (plugin, local form id) to (name, kind).
fn skyrim_items() -> &'static HashMap<(&'static str, u32), (&'static str, &'static str)> {
    static T: std::sync::OnceLock<HashMap<(&'static str, u32), (&'static str, &'static str)>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        include_str!("data/skyrim_items.tsv")
            .lines()
            .filter_map(|l| {
                let mut c = l.split('\t');
                let id = u32::from_str_radix(c.next()?, 16).ok()?;
                let (name, kind) = (c.next()?, c.next()?);
                Some(((c.next().unwrap_or(""), id), (name, kind)))
            })
            .collect()
    })
}

/// Fallout 4 and add-on items: (plugin, local form id) to (name, kind). Facts from the
/// game's data as listed on the Fallout wiki.
fn fallout4_items() -> &'static HashMap<(&'static str, u32), (&'static str, &'static str)> {
    static T: std::sync::OnceLock<HashMap<(&'static str, u32), (&'static str, &'static str)>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        include_str!("data/fallout4_items.tsv")
            .lines()
            .filter_map(|l| {
                let mut c = l.split('\t');
                let id = u32::from_str_radix(c.next()?, 16).ok()?;
                let (name, kind, plugin) = (c.next()?, c.next()?, c.next()?);
                Some(((plugin, id), (name, kind)))
            })
            .collect()
    })
}

/// Fallout 4 base-game perks: form id to (name, rank, group). The rank is the rank this
/// form gives for a perk of the S.P.E.C.I.A.L. chart, and the number of issues for a
/// magazine whose issues all raise one perk. Facts from the Fallout wiki's perk tables.
fn fallout4_perks() -> &'static HashMap<u32, (&'static str, u8, &'static str)> {
    static T: std::sync::OnceLock<HashMap<u32, (&'static str, u8, &'static str)>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        include_str!("data/fallout4_perks.tsv")
            .lines()
            .filter_map(|l| {
                let mut c = l.split('\t');
                let id = u32::from_str_radix(c.next()?, 16).ok()?;
                let (name, rank, group) = (c.next()?, c.next()?, c.next()?);
                Some((id, (name, rank.parse().unwrap_or(0), group)))
            })
            .collect()
    })
}

/// The player's Fallout 4 perks by group ("Perks", "Magazines", "Bobbleheads",
/// "Companions"): name to rank. Only base-game perks are named; add-on and hidden ones are
/// left out. `None` unless each ranked perk holds every rank up to its highest one and no
/// magazine count is above its issues, the check that the list was read right. Magazines
/// whose issues all raise one perk get an editable field.
fn fallout4_perk_groups(data: &[u8], ids: &[u32], editable: &mut HashMap<String, usize>, fields: &mut Vec<Field>) -> Option<Map<String, Value>> {
    let table = fallout4_perks();
    let named = |p: [u8; 3]| item_form(p, ids).and_then(|f| table.get(&f));
    let list = achr::fallout4_perks(data, |p| named(p).is_some())?;
    let mut ranks: HashMap<&str, Vec<u8>> = HashMap::new();
    let mut groups: std::collections::BTreeMap<&str, Map<String, Value>> = Default::default();
    let mut new_fields = Vec::new();
    for e in &list {
        let Some(&(name, rank, group)) = named(e.perk) else { continue };
        if group == "Perks" {
            if e.rank != 1 || rank == 0 {
                return None;
            }
            ranks.entry(name).or_default().push(rank);
            continue;
        }
        if rank > 0 && e.rank > rank {
            return None;
        }
        let map = groups.entry(group).or_default();
        if map.contains_key(name) {
            continue;
        }
        if rank > 1 {
            new_fields.push((format!("/Perks/{group}/{}", crate::tree::esc(name)), Field::PerkRank { at: e.rank_at, max: rank }));
        }
        map.insert(name.into(), Value::from(e.rank));
    }
    for (name, mut r) in ranks {
        r.sort_unstable();
        r.dedup();
        if r.iter().copied().ne(1..=r.len() as u8) {
            return None;
        }
        groups.entry("Perks").or_default().insert(name.into(), Value::from(r.len()));
    }
    if groups.is_empty() {
        return None;
    }
    for (path, f) in new_fields {
        editable.insert(path, fields.len());
        fields.push(f);
    }
    Some(groups.into_iter().map(|(g, m)| (g.to_string(), Value::Object(m))).collect())
}

/// How many of a base-game item Skyrim's player character starts with. The save stores
/// each count as the difference from this starting kit (so a new character who lost the
/// kit in the opening shows them as negative numbers). Worked out from public saves: the
/// stored counts never go below these, and "Most Gold Carried" is the stored gold plus 140
/// whenever the character is at their richest.
fn skyrim_start_count(form: u32) -> i32 {
    match form {
        0xF => 140,                                              // gold
        0xA => 10,                                               // lockpicks
        0x01397D => 23,                                          // iron arrows
        0x03EADD | 0x03EAE0 | 0x03EAE5 => 5,                     // minor healing, magicka, stamina
        0x01D4EC | 0x039B4A => 2,                                // torches, resist fire
        0x03EB2A | 0x03EB33 => 1,                                // potions of the warrior, light feet
        0x012EB7 | 0x012EB6 | 0x013790 | 0x03B562 | 0x0F86FE | 0x01397E => 1, // starting gear
        _ => 0,
    }
}

/// Section and name an item stack is shown under, whether its count may be changed
/// (quest items are shown only), and how many the character starts with.
/// The full form id a stored reference id points to: a base-game form, or one from the
/// save's form id table. `None` for items made during play or a missing table entry.
fn item_form(item: [u8; 3], ids: &[u32]) -> Option<u32> {
    let v = (u32::from(item[0] & 0x3F) << 16) | u32::from(item[1]) << 8 | u32::from(item[2]);
    match item[0] >> 6 {
        1 => Some(v),
        0 => ids.get((v as usize).wrapping_sub(1)).copied(),
        _ => None,
    }
}

fn item_label(game: Game, item: [u8; 3], ids: &[u32], plugins: &[String]) -> (&'static str, String, bool, i32) {
    let v = (u32::from(item[0] & 0x3F) << 16) | u32::from(item[1]) << 8 | u32::from(item[2]);
    let full = match item[0] >> 6 {
        1 => v,
        0 => match ids.get((v as usize).wrapping_sub(1)) {
            Some(id) => *id,
            None => return ("Other", format!("Item (unlisted {v})"), true, 0),
        },
        _ => return ("Other", format!("Made item FF{v:06X}"), true, 0),
    };
    let base = if game == Game::Skyrim && full >> 24 == 0 { skyrim_start_count(full) } else { 0 };
    let plugin = match full >> 24 {
        0 => Some(""),
        n => plugins.get(n as usize).map(String::as_str),
    };
    let known = match game {
        Game::Skyrim => plugin.and_then(|p| skyrim_items().get(&(p, full & 0xFF_FFFF))),
        Game::Fallout4 => match plugin {
            Some("") => fallout4_items().get(&("fallout4.esm", full)),
            Some(p) => fallout4_items().get(&(p, full & 0xFF_FFFF)),
            None => None,
        },
    };
    match known {
        Some((name, kind)) => {
            let section = match *kind {
                "Junk" => "Junk",
                "Ammo" => "Ammo",
                "Weapons" => "Weapons",
                "Aid" => "Aid",
                "Misc" => "Misc",
                "Holotapes" => "Holotapes",
                "Keys" => "Keys",
                "material" => "Materials",
                "ingredient" => "Ingredients",
                "potion" | "food" => "Potions and food",
                "ammo" => "Arrows and bolts",
                "quest" => "Quest items",
                _ => "Other",
            };
            (section, name.to_string(), !matches!(*kind, "quest" | "Keys" | "Holotapes"), base)
        }
        None => ("Other", format!("Item {full:08X}"), true, base),
    }
}

pub fn looks(d: &[u8]) -> bool {
    d.starts_with(b"TESV_SAVEGAME") || d.starts_with(b"FO4_SAVEGAME")
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let mut c = container(d)?;
    let body = decompress(d, &c)?;
    let table = location_table(&body, c.game)?;
    let texts = std::sync::Arc::new(std::mem::replace(&mut c.texts, HeaderText { fields: vec![] }));
    let mut t = R { d: &body, i: table + 24 };
    let count1 = t.u32()? as usize;
    let mut r = R { d: &body, i: table + 25 * 4 };
    let mut fields = Vec::new();
    let mut editable = HashMap::new();
    let mut stats = Map::new();
    let mut globals = Map::new();
    let mut time = Map::new();
    for _ in 0..count1.min(16) {
        let kind = r.u32()?;
        let len = r.u32()? as usize;
        let start = r.i;
        // A length running past the data is a damaged save: it doesn't open here.
        let data_end = start.checked_add(len).filter(|&e| e <= body.len()).ok_or("unexpected end of save")?;
        match kind {
            0 => {
                let mut s = R { d: &body[..data_end], i: start };
                let n = s.u32()?;
                for _ in 0..n {
                    let name = s.wstring()?;
                    s.u8()?; // category
                    let at = s.i;
                    let v = s.u32()? as i32;
                    let key = crate::tree::unique_key(&stats, &name);
                    editable.insert(format!("/Misc stats/{}", crate::tree::esc(&key)), fields.len());
                    fields.push(Field::I32(at));
                    stats.insert(key, Value::from(v));
                }
            }
            3 => {
                let mut s = R { d: &body[..data_end], i: start };
                let n = s.vsval()?;
                for _ in 0..n {
                    let id = s.bytes(3)?;
                    let (kind, value) = (id[0] >> 6, ((id[0] as u32 & 0x3F) << 16) | (id[1] as u32) << 8 | id[2] as u32);
                    let at = s.i;
                    let v = s.f32()?;
                    let name = match (kind, global_name(value)) {
                        (1, Some(n)) => n.to_string(),
                        (1, None) => format!("Global {value:06X}"),
                        _ => format!("Global {value:06X} (plugin)"),
                    };
                    // Named ones (game time) get their own section; the rest are advanced.
                    let (section, map) = if kind == 1 && global_name(value).is_some() { ("Game time", &mut time) } else { ("Global variables", &mut globals) };
                    let key = crate::tree::unique_key(map, &name);
                    editable.insert(format!("/{section}/{}", crate::tree::esc(&key)), fields.len());
                    fields.push(Field::F32(at));
                    let shown = crate::tree::f32_value(v);
                    map.insert(key, shown);
                }
            }
            _ => {}
        }
        r.i = data_end;
    }
    let level_note = match (c.game, player_level(&body, table)) {
        (Game::Skyrim, Some(at)) => {
            editable.insert("/Save/Level".into(), fields.len());
            fields.push(Field::Level { body_at: at, header_at: c.level_at });
            true
        }
        _ => false,
    };
    // Enderal runs on Skyrim and writes the same saves; its own master file is in the plugin list.
    let enderal = c.game == Game::Skyrim && body.get(..body.len().min(64 * 1024)).is_some_and(|b| b.windows(8).any(|w| w == b"Enderal "));
    // The player's items: only when the whole list reads cleanly. Enderal's character
    // starts with a different kit, which isn't known, so its counts can't be worked out.
    let mut items = Map::new();
    let mut gold = None;
    let mut player = player_form(&body, table);
    let mut fo4_list = false;
    let mut special_map: Option<Map<String, Value>> = None;
    let mut perk_map: Option<Map<String, Value>> = None;
    match player.as_ref().map(|p| achr::inventory(&p.data, p.form.flags, false)) {
        Some(Ok(Some(stacks))) if c.game == Game::Skyrim && !enderal => {
            let ids = form_ids(&body, table);
            let plugins = plugins(&body, c.game);
            for s in stacks {
                let (section, name, can_edit, base) = item_label(c.game, s.item, &ids, &plugins);
                let Some(count) = s.count.checked_add(base) else { continue };
                if name == "Gold" && gold.is_none() && count >= 0 {
                    editable.insert("/Gold".into(), fields.len());
                    fields.push(Field::Count { at: s.count_at, base });
                    gold = Some(count);
                    continue;
                }
                // Nothing carried (a starting item that's gone, or a stack the game emptied).
                if count <= 0 {
                    continue;
                }
                let Value::Object(map) = items.entry(section).or_insert_with(|| Value::Object(Map::new())) else { continue };
                let key = crate::tree::unique_key(map, &name);
                if can_edit {
                    editable.insert(format!("/Items/{section}/{}", crate::tree::esc(&key)), fields.len());
                    fields.push(Field::Count { at: s.count_at, base });
                }
                map.insert(key, Value::from(count));
            }
        }
        Some(_) if c.game == Game::Fallout4 => {
            // The plain stack takes the change; the stacks with extra data stay as they are.
            let caps = player.as_ref().and_then(|p| achr::fallout4_caps(&p.data)).and_then(|stacks| {
                let total = stacks.iter().try_fold(0i32, |a, s| a.checked_add(s.1))?;
                let plain = stacks.iter().find(|s| s.2)?;
                Some((plain.0, total, total - plain.1))
            });
            match caps {
                Some((at, total, others)) => {
                    editable.insert("/Caps".into(), fields.len());
                    fields.push(Field::Caps { at, others });
                    gold = Some(total);
                }
                None => player = None,
            }
            // The whole list, only when it reads to its end and agrees with the caps found
            // above: the same cap stacks, or no caps in either.
            let ids = form_ids(&body, table);
            let plugins = plugins(&body, c.game);
            let is_caps = |item: [u8; 3]| item_form(item, &ids) == Some(0xF);
            // A character without caps has the form dropped above: read it again for the list.
            let form = player.take().or_else(|| player_form(&body, table));
            let list = form.as_ref().and_then(|p| Some((achr::fallout4_items(&p.data)?, achr::fallout4_caps(&p.data).unwrap_or_default()))).filter(|(list, caps)| {
                let mine: Vec<usize> = list.iter().filter(|s| is_caps(s.item)).map(|s| s.count_at).collect();
                mine == caps.iter().map(|s| s.0).collect::<Vec<_>>()
            });
            if gold.is_some() || list.is_some() {
                player = form;
            }
            if let Some((list, _)) = list {
                for s in list.into_iter().filter(|s| s.count > 0 && !is_caps(s.item)) {
                    let (section, name, can_edit, _) = item_label(c.game, s.item, &ids, &plugins);
                    let Value::Object(map) = items.entry(section).or_insert_with(|| Value::Object(Map::new())) else { continue };
                    let key = crate::tree::unique_key(map, &name);
                    if can_edit && s.plain {
                        editable.insert(format!("/Items/{section}/{}", crate::tree::esc(&key)), fields.len());
                        fields.push(Field::Count { at: s.count_at, base: 0 });
                    }
                    map.insert(key, Value::from(s.count));
                }
                fo4_list = true;
            }
            // S.P.E.C.I.A.L. from the actor values, only when that list's experience is the
            // total the header's level and progress add up to (Fallout 4 asks 200 + 75 per
            // level before for each level).
            let level = c.header.get("Level").and_then(Value::as_f64);
            let progress = c.header.get("Experience").and_then(Value::as_f64);
            let form = player.take().or_else(|| player_form(&body, table));
            let special = form.as_ref().and_then(|p| achr::fallout4_special(&p.data)).filter(|(_, xp)| match (level, progress) {
                (Some(l), Some(x)) if l >= 1.0 => {
                    let l = l - 1.0;
                    let total = 200.0 * l + 75.0 * l * (l - 1.0) / 2.0 + x;
                    (f64::from(*xp) - total).abs() <= (total * 1e-6).max(1.0)
                }
                _ => false,
            });
            if let (Some((places, _)), Some(data)) = (special, form.as_ref().map(|p| &p.data)) {
                let values = places.map(|at| f32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]));
                // Whole numbers the game can hold; anything else is left alone.
                if values.iter().all(|v| v.fract() == 0.0 && (1.0..=100.0).contains(v)) {
                    let mut map = Map::new();
                    for ((name, at), v) in ["Strength", "Perception", "Endurance", "Charisma", "Intelligence", "Agility", "Luck"].into_iter().zip(places).zip(values) {
                        editable.insert(format!("/S.P.E.C.I.A.L./{name}"), fields.len());
                        fields.push(Field::Special { at });
                        map.insert(name.into(), Value::from(v as i64));
                    }
                    special_map = Some(map);
                }
            }
            // Perks: named base-game ones, with the check that every rank is there.
            perk_map = form.as_ref().and_then(|p| fallout4_perk_groups(&p.data, &ids, &mut editable, &mut fields));
            if gold.is_some() || fo4_list || special_map.is_some() || perk_map.is_some() {
                player = form;
            }
        }
        _ => player = None,
    }
    // Skyrim skills, only when they add up with the "Skill Increases" statistic: every race
    // starts with 305 skill levels in all (15 each, +10 for one and +5 for five), so the
    // levels gained are the sum less 305. Legendary skills and console changes break this,
    // and then nothing is offered.
    let mut skill_map: Option<Map<String, Value>> = None;
    let mut skill_base = None;
    if c.game == Game::Skyrim && !enderal {
        let had = player.is_some();
        let form = player.take().or_else(|| player_form(&body, table));
        let stat = editable.get("/Misc stats/Skill Increases").and_then(|&i| match fields[i] {
            Field::I32(at) => Some(at),
            _ => None,
        });
        let increases = stats.get("Skill Increases").and_then(Value::as_i64);
        let found = form.as_ref().and_then(|p| {
            let places = achr::skyrim_skills(&p.data)?;
            Some(places.map(|at| (at, f32::from_le_bytes([p.data[at], p.data[at + 1], p.data[at + 2], p.data[at + 3]]))))
        });
        if let (Some(skills), Some(stat), Some(increases)) = (found, stat, increases) {
            let whole = skills.iter().all(|&(_, v)| v.fract() == 0.0 && (15.0..=100.0).contains(&v));
            if whole && skills.iter().map(|&(_, v)| v as i64).sum::<i64>() - 305 == increases {
                // Marked for translation: the screen shows them in the player's language.
                use crate::i18n::tx;
                const NAMES: [&str; 18] = [
                    tx("One-handed"),
                    tx("Two-handed"),
                    tx("Archery"),
                    tx("Block"),
                    tx("Smithing"),
                    tx("Heavy Armor"),
                    tx("Light Armor"),
                    tx("Pickpocket"),
                    tx("Lockpicking"),
                    tx("Sneak"),
                    tx("Alchemy"),
                    tx("Speech"),
                    tx("Alteration"),
                    tx("Conjuration"),
                    tx("Destruction"),
                    tx("Illusion"),
                    tx("Restoration"),
                    tx("Enchanting"),
                ];
                let mut map = Map::new();
                for (name, (at, v)) in NAMES.into_iter().zip(skills) {
                    editable.insert(format!("/Skills/{name}"), fields.len());
                    fields.push(Field::Skill { at, stat });
                    map.insert(name.into(), Value::from(v as i64));
                }
                skill_base = Some((increases, increases + 305));
                // It follows the skills now; a change of its own would no longer add up, and
                // the skills would be gone when the save is opened again.
                editable.remove(SKILL_INCREASES);
                skill_map = Some(map);
            }
        }
        if had || skill_map.is_some() {
            player = form;
        }
    }
    let mut root = Map::new();
    root.insert("Save".into(), Value::Object(c.header.clone()));
    if let Some(g) = gold {
        root.insert(if c.game == Game::Fallout4 { "Caps" } else { "Gold" }.into(), Value::from(g));
    }
    if !items.is_empty() {
        root.insert("Items".into(), Value::Object(items));
    }
    if let Some(m) = special_map.clone() {
        root.insert("S.P.E.C.I.A.L.".into(), Value::Object(m));
    }
    if let Some(m) = perk_map.clone() {
        root.insert("Perks".into(), Value::Object(m));
    }
    if let Some(m) = skill_map.clone() {
        root.insert("Skills".into(), Value::Object(m));
    }
    root.insert("Game time".into(), Value::Object(time));
    root.insert("Misc stats".into(), Value::Object(stats));
    root.insert("Global variables".into(), Value::Object(globals));
    let name = match c.game {
        Game::Skyrim if enderal => "Enderal save",
        Game::Skyrim => "Skyrim save",
        Game::Fallout4 => "Fallout 4 save",
    };
    let has_items = player.is_some();
    let has_special = special_map.is_some();
    let has_skills = skill_map.is_some();
    let has_gold = root.contains_key("Gold") || root.contains_key("Items");
    let backend = BethBackend { raw: d.to_vec(), body, fields, texts, player, skill_base };
    let doc = TreeDoc::new(Value::Object(root), editable, name, Box::new(backend)).with_advanced(vec!["Global variables".into()]);
    use crate::i18n::tx;
    let mut note = vec![tx("Misc stats and global variables (game time, day counters\u{2026}) can be edited.")];
    if level_note {
        note.push(tx("The level is changed in the character itself (the game recalculates the experience needed)."));
    }
    note.push(if fo4_list && has_special {
        tx("Caps, S.P.E.C.I.A.L. and the number of each plain carried item can be changed; items with mods, condition or a name of their own, keys and holotapes are shown only. Item counts and S.P.E.C.I.A.L. are not yet tried in the game. Perks can't be changed here.")
    } else if has_special {
        tx("Caps and S.P.E.C.I.A.L. can be changed (S.P.E.C.I.A.L. is not yet tried in the game). Items and perks can't be changed here.")
    } else if fo4_list {
        tx("Caps and the number of each plain carried item can be changed; items with mods, condition or a name of their own, keys and holotapes are shown only. Item counts are not yet tried in the game. SPECIAL and perks can't be changed here.")
    } else if has_items && c.game == Game::Fallout4 {
        tx("Caps can be changed. Items, SPECIAL and perks can't be changed here.")
    } else if has_skills && has_gold {
        tx("Gold, skills and the number of each carried item can be changed (skills are not yet tried in the game). Perks can't be changed here.")
    } else if has_skills {
        tx("Skills can be changed (not yet tried in the game). Items, gold and perks can't be read in this save.")
    } else if has_items {
        tx("Gold and the number of each carried item can be changed. Skills and perks can't be changed here.")
    } else {
        tx("Items, gold and skills can't be read in this save, so they can't be changed here; the game's console can change them.")
    });
    // Joined here, so each part is put in the player's language first.
    Ok(doc.with_note(note.into_iter().map(crate::i18n::tr_any).collect::<Vec<_>>().join(" ")))
}

#[cfg(test)]
mod tests {
    #[test]
    fn cyrillic_code_page_names_are_not_garbled() {
        // "Привет" and "Ёжик" in Windows-1251, a Latin name with one accent, and a lone accented letter.
        assert_eq!(super::legacy_text(&[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2]), "Привет");
        assert_eq!(super::legacy_text(&[0xA8, 0xE6, 0xE8, 0xEA]), "Ёжик");
        assert_eq!(super::legacy_text(&[b'Z', b'o', 0xEB]), "Zoë");
        assert_eq!(super::legacy_text(&[b'p', 0xE4, 0xE4]), "pää");
        assert_eq!(super::legacy_text(b"Plain"), "Plain");
        assert_eq!(super::legacy_text("Привет".as_bytes()), "Привет");
    }

    #[test]
    fn header_text_is_utf8_or_cp1252() {
        let mut d = vec![0u8, 0];
        let ru = "8д 9ч".as_bytes();
        d[0] = ru.len() as u8;
        d.extend_from_slice(ru);
        d.extend_from_slice(&[3, 0, 0x63, 0x61, 0xE9]); // "caé" in Windows-1252 is not UTF-8
        let mut r = super::R { d: &d, i: 0 };
        assert_eq!(r.wstring().unwrap(), "8д 9ч");
        assert_eq!(r.wstring().unwrap(), "caé");
    }
    use super::*;

    /// A small Skyrim (LE) save: header with the given name, no screenshot, a plugin list,
    /// the file location table, one misc stat and one global variable (Days passed).
    fn synthetic_save(name: &[u8]) -> Vec<u8> {
        let ws = |out: &mut Vec<u8>, b: &[u8]| {
            out.extend_from_slice(&(b.len() as u16).to_le_bytes());
            out.extend_from_slice(b);
        };
        let mut h = Vec::new();
        h.extend_from_slice(&9u32.to_le_bytes()); // version
        h.extend_from_slice(&7u32.to_le_bytes()); // save number
        ws(&mut h, name);
        h.extend_from_slice(&12u32.to_le_bytes());
        ws(&mut h, b"Whiterun");
        ws(&mut h, b"Morndas, 8:00");
        ws(&mut h, b"NordRace");
        h.extend_from_slice(&0u16.to_le_bytes());
        h.extend_from_slice(&10f32.to_le_bytes());
        h.extend_from_slice(&200f32.to_le_bytes());
        h.extend_from_slice(&[0; 8]); // file time
        h.extend_from_slice(&[0; 8]); // 0 x 0 screenshot
        let mut d = b"TESV_SAVEGAME".to_vec();
        d.extend_from_slice(&(h.len() as u32).to_le_bytes());
        d.extend_from_slice(&h);
        let mut body = vec![74u8]; // form version
        body.extend_from_slice(&1u32.to_le_bytes());
        body.push(0); // no plugins
        let table = body.len();
        let mut stats = 1u32.to_le_bytes().to_vec();
        ws(&mut stats, b"Locations Discovered");
        stats.push(0);
        stats.extend_from_slice(&5u32.to_le_bytes());
        let mut globals = vec![1 << 2]; // vsval 1
        globals.extend_from_slice(&[0x40, 0x00, 0x39]);
        globals.extend_from_slice(&3.5f32.to_le_bytes());
        let mut data = Vec::new();
        for (kind, b) in [(0u32, &stats), (3, &globals)] {
            data.extend_from_slice(&kind.to_le_bytes());
            data.extend_from_slice(&(b.len() as u32).to_le_bytes());
            data.extend_from_slice(b);
        }
        let first = (table + 100) as u32;
        let end = first + data.len() as u32;
        for o in [end, end, first, end, end, end, 2, 0, 0, 0] {
            body.extend_from_slice(&o.to_le_bytes());
        }
        body.extend_from_slice(&[0; 60]);
        body.extend_from_slice(&data);
        body.extend_from_slice(&[0; 8]);
        d.extend_from_slice(&body);
        d
    }

    /// A Skyrim save whose player reference holds 60 stored gold and 3 iron ingots (one worn
    /// marker on them), with the change form stored as is or packed.
    fn synthetic_save_with_items(packed: bool) -> Vec<u8> {
        let mut d = synthetic_save(b"Player");
        // Drop the plain save's closing 8 bytes; the pieces below end the file instead.
        d.truncate(d.len() - 8);
        let body_at = d.windows(5).position(|w| w == [74, 1, 0, 0, 0]).unwrap();
        let table = body_at + 6;
        let mut achr = vec![0u8; 8];
        achr.push(2 << 2); // two stacks
        achr.extend_from_slice(&[0x40, 0x00, 0x0F]);
        achr.extend_from_slice(&60i32.to_le_bytes());
        achr.push(0);
        achr.extend_from_slice(&[0x45, 0xAC, 0xE4]);
        achr.extend_from_slice(&3i32.to_le_bytes());
        achr.extend_from_slice(&[1 << 2, 1 << 2, 22]); // one list of one entry: worn
        achr.extend_from_slice(&[7; 40]); // the rest of the actor, never read
        let stored = if packed {
            let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(&achr).unwrap();
            e.finish().unwrap()
        } else {
            achr.clone()
        };
        let form_at = (d.len() - body_at) as u32;
        d.extend_from_slice(&[0x40, 0x00, 0x14]);
        d.extend_from_slice(&(1u32 << 5).to_le_bytes());
        d.extend_from_slice(&[1 | 1 << 6, 74]);
        d.extend_from_slice(&(stored.len() as u16).to_le_bytes());
        d.extend_from_slice(&(if packed { achr.len() as u16 } else { 0 }).to_le_bytes());
        d.extend_from_slice(&stored);
        let ids_at = (d.len() - body_at) as u32;
        d.extend_from_slice(&0u32.to_le_bytes()); // no form ids
        d.extend_from_slice(&[0xEE; 8]);
        let first = u32::from_le_bytes(d[table + 8..table + 12].try_into().unwrap());
        for (i, o) in [ids_at, ids_at + 4, first, form_at, form_at, ids_at].into_iter().enumerate() {
            d[table + i * 4..table + i * 4 + 4].copy_from_slice(&o.to_le_bytes());
        }
        d[table + 36..table + 40].copy_from_slice(&1u32.to_le_bytes());
        d
    }

    #[test]
    fn gold_and_item_counts_are_read_and_written() {
        for packed in [false, true] {
            let d = synthetic_save_with_items(packed);
            let mut doc = parse(&d).unwrap();
            // Stored gold is the difference from the 140 the character starts with.
            assert_eq!(doc.view["Gold"], 200, "packed {packed}");
            assert_eq!(doc.view["Items"]["Materials"]["Iron Ingot"], 3);
            assert_eq!(doc.to_bytes().unwrap(), d);
            doc.set("/Gold", Value::from(1_000_000)).unwrap();
            doc.set("/Items/Materials/Iron Ingot", Value::from(50)).unwrap();
            doc.set("/Misc stats/Locations Discovered", Value::from(9)).unwrap();
            assert!(doc.set("/Gold", Value::from(-1)).is_err());
            let out = doc.to_bytes().unwrap();
            let again = parse(&out).unwrap();
            assert_eq!(again.view, doc.view, "packed {packed}");
            assert_eq!(again.view["Gold"], 1_000_000);
            // What follows the change form is still found: the tail is untouched.
            assert_eq!(out[out.len() - 12..], d[d.len() - 12..]);
        }
    }

    /// A damaged length or count anywhere in the save fails to open or opens, never panics.
    #[test]
    fn a_damaged_length_anywhere_never_panics() {
        let d = synthetic_save_with_items(false);
        for at in 0..d.len().saturating_sub(4) {
            for v in [u32::MAX, 0x7FFF_FFFF, 0x0100_0000] {
                let mut c = d.clone();
                c[at..at + 4].copy_from_slice(&v.to_le_bytes());
                let _ = parse(&c);
            }
        }
    }

    #[test]
    fn an_item_list_that_does_not_read_cleanly_is_not_offered() {
        let mut d = synthetic_save_with_items(false);
        // Turn the worn marker into an extra-data kind the reader doesn't know.
        let at = d.windows(3).rposition(|w| w == [4, 4, 22]).unwrap() + 2;
        d[at] = 250;
        let doc = parse(&d).unwrap();
        assert!(doc.view.get("Gold").is_none() && doc.view.get("Items").is_none());
        assert_eq!(doc.to_bytes().unwrap(), d);
    }

    fn header_text(doc: &TreeDoc) -> std::sync::Arc<HeaderText> {
        doc.attachment().unwrap().downcast::<HeaderText>().unwrap()
    }

    #[test]
    fn text_encoding_choice_only_changes_what_is_shown() {
        // "Zażółć" in Windows-1250 reads as Latin-1 letters automatically.
        let polish = [b'Z', b'a', 0xBF, 0xF3, 0xB3, 0xE6];
        let d = synthetic_save(&polish);
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.view["Save"]["Player name"], "Za\u{bf}\u{f3}\u{b3}\u{e6}");
        let texts = header_text(&doc);
        assert!(texts.needs_choice());
        let central = TEXT_ENCODINGS.iter().position(|e| *e == "Central European").unwrap();
        assert_eq!(texts.get("Player name", central).unwrap(), "Zażółć");
        assert_eq!(texts.get("Player name", 0).unwrap(), doc.view["Save"]["Player name"].as_str().unwrap());
        assert_eq!(texts.get("Location", central).unwrap(), "Whiterun");
        // Reading it differently writes nothing; an edit leaves the header's bytes as they were.
        assert_eq!(doc.to_bytes().unwrap(), d);
        doc.set("/Misc stats/Locations Discovered", Value::from(40)).unwrap();
        doc.set("/Game time/Days passed", Value::from(9.5)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        let changed: Vec<usize> = (0..d.len()).filter(|&i| d[i] != out[i]).collect();
        let body_at = container(&d).unwrap().prefix;
        assert!(changed.iter().all(|&i| i >= body_at), "{changed:?}");
        let again = parse(&out).unwrap();
        assert_eq!(again.view["Misc stats"]["Locations Discovered"], 40);
        assert_eq!(again.view["Save"], doc.view["Save"]);
    }

    #[test]
    fn every_text_encoding_reads_its_own_language() {
        let cases = [
            ("Western", "Zoë"),
            ("Cyrillic", "Довакин"),
            ("Central European", "Łukasz"),
            ("Greek", "Δρακόνι"),
            ("Turkish", "Şükrü"),
            ("Japanese", "ドヴァーキン"),
            ("Simplified Chinese", "龙裔"),
            ("Traditional Chinese", "龍裔"),
            ("Korean", "드래곤본"),
        ];
        for (name, text) in cases {
            let i = TEXT_ENCODINGS.iter().position(|e| *e == name).unwrap();
            let enc = text_encoding(i).unwrap();
            let (bytes, _, bad) = enc.encode(text);
            assert!(!bad, "{name}");
            assert_eq!(decode_text(&bytes, i), text, "{name}");
            // Plain ASCII and UTF-8 read the same whatever is picked.
            assert_eq!(decode_text(b"Lydia", i), "Lydia");
            assert_eq!(decode_text(text.as_bytes(), i), text, "{name} as UTF-8");
        }
        assert_eq!(text_encoding(0), None);
        assert_eq!(TEXT_ENCODINGS.len(), 10);
    }

    #[test]
    #[ignore]
    fn real_bethesda_saves() {
        let docs = std::env::var("BETHESDA_SAVES").expect("BETHESDA_SAVES");
        for game in ["Enderal Special Edition", "Fallout4VR", "Skyrim Special Edition", "Skyrim", "Fallout4"] {
            let Ok(dir) = std::fs::read_dir(format!("{docs}\\{game}\\Saves")) else { continue };
            for e in dir.flatten().take(3) {
                let p = e.path();
                if !p.extension().is_some_and(|x| x == "ess" || x == "fos") {
                    continue;
                }
                let d = std::fs::read(&p).unwrap();
                let mut doc = parse(&d).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                println!("{}: {} | {} stats, time {}", p.display(), doc.view["Save"], doc.view["Misc stats"].as_object().unwrap().len(), doc.view["Game time"]);
                assert_eq!(doc.to_bytes().unwrap(), d);
                let key = doc.view["Misc stats"].as_object().unwrap().keys().next().unwrap().clone();
                doc.set(&format!("/Misc stats/{}", crate::tree::esc(&key)), Value::from(12345)).unwrap();
                doc.set("/Game time/Days passed", Value::from(100.5)).unwrap();
                let out = doc.to_bytes().unwrap();
                let again = parse(&out).unwrap();
                assert_eq!(again.view, doc.view);
            }
        }
    }

    /// Public saves kept outside the repository: every one must give up its item list,
    /// stay byte-identical untouched, and take a new gold count.
    #[test]
    #[ignore]
    fn public_saves_items() {
        let dir = std::env::var("BETHESDA_PUBLIC").expect("BETHESDA_PUBLIC");
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x == "ess" || x == "fos") {
                continue;
            }
            let d = std::fs::read(&p).unwrap();
            let c = container(&d).unwrap();
            let body = decompress(&d, &c).unwrap();
            let table = location_table(&body, c.game).unwrap();
            let pf = player_form(&body, table);
            let inv = pf.as_ref().map(|p| achr::inventory(&p.data, p.form.flags, false));
            let brief = match &inv {
                Some(Ok(Some(s))) => format!("{} stacks, gold {:?}", s.len(), s.iter().find(|s| s.item == [0x40, 0, 0xF]).map(|s| s.count)),
                Some(Ok(None)) => "no list".into(),
                Some(Err(e)) => format!("ERR {e}"),
                None => "no player form".into(),
            };
            println!("{}: level {} | form {:?} | {brief}", p.file_name().unwrap().to_string_lossy(), c.header["Level"], pf.as_ref().map(|p| (p.form.flags, p.form.l1, p.form.l2, p.form.ty >> 6)));
            let mut doc = parse(&d).unwrap();
            assert_eq!(doc.to_bytes().unwrap(), d);
            if doc.view.get("Caps").is_some() {
                println!("   caps {}", doc.view["Caps"]);
                let was = doc.view["Caps"].as_i64().unwrap();
                doc.set("/Caps", Value::from(was + 5000)).unwrap();
                let again = parse(&doc.to_bytes().unwrap()).unwrap();
                assert_eq!(again.view, doc.view, "{}", p.display());
                assert_eq!(again.view["Caps"], was + 5000);
            }
            if let Some(m) = doc.view.get("S.P.E.C.I.A.L.").and_then(Value::as_object).cloned() {
                println!("   special {}", serde_json::to_string(&m).unwrap());
                let mut edited = doc.clone();
                edited.set("/S.P.E.C.I.A.L./Luck", Value::from(if m["Luck"] == 9 { 8 } else { 9 })).unwrap();
                let again = parse(&edited.to_bytes().unwrap()).unwrap();
                assert_eq!(again.view, edited.view, "{}", p.display());
            }
            if let Some(m) = doc.view.get("Perks").and_then(Value::as_object).cloned() {
                let counts: Vec<String> = m.iter().map(|(k, v)| format!("{k} {}", v.as_object().map_or(0, |o| o.len()))).collect();
                let paths: Vec<String> = doc.editable.keys().filter(|k| k.starts_with("/Perks/")).cloned().collect();
                println!("   perks: {} | {} editable", counts.join(", "), paths.len());
                let mut edited = doc.clone();
                for k in &paths {
                    edited.set(k, Value::from(1)).unwrap();
                }
                let again = parse(&edited.to_bytes().unwrap()).unwrap();
                assert_eq!(again.view, edited.view, "{}", p.display());
            }
            if let Some(m) = doc.view.get("Skills").and_then(Value::as_object).cloned() {
                println!("   skills {}", serde_json::to_string(&m).unwrap());
                let mut edited = doc.clone();
                let was = m["Smithing"].as_i64().unwrap();
                let to = if was == 100 { 90 } else { 100 };
                edited.set("/Skills/Smithing", Value::from(to)).unwrap();
                let again = parse(&edited.to_bytes().unwrap()).unwrap();
                // The whole document, as the app checks a save before writing it.
                assert_eq!(again.view, edited.view, "{}", p.display());
                let inc = |d: &TreeDoc| d.view["Misc stats"]["Skill Increases"].as_i64().unwrap();
                assert_eq!(inc(&again), inc(&doc) + to - was);
                // The statistic follows the skills only.
                assert!(!edited.editable.contains_key("/Misc stats/Skill Increases"));
            }
            if doc.view.get("Gold").is_none() && doc.view.get("Items").is_some() {
                let sections: Vec<String> = doc.view["Items"].as_object().unwrap().iter().map(|(k, v)| format!("{k} {}", v.as_object().map_or(0, |o| o.len()))).collect();
                let paths: Vec<String> = doc.editable.keys().filter(|k| k.starts_with("/Items/")).cloned().collect();
                println!("   items: {} | {} editable", sections.join(", "), paths.len());
                if std::env::var("DUMP").is_ok() {
                    println!("{}", serde_json::to_string(&doc.view["Items"]).unwrap());
                }
                for k in &paths {
                    let v = doc.view.pointer(k).unwrap().as_i64().unwrap();
                    doc.set(k, Value::from(v + 7)).unwrap();
                }
                let again = parse(&doc.to_bytes().unwrap()).unwrap();
                assert_eq!(again.view, doc.view, "{}", p.display());
            }
            if doc.view.get("Gold").is_some() {
                let sections: Vec<String> = doc.view["Items"].as_object().map(|m| m.iter().map(|(k, v)| format!("{k} {}", v.as_object().map_or(0, |o| o.len()))).collect()).unwrap_or_default();
                println!("   gold {} | most carried {} | {}", doc.view["Gold"], doc.view["Misc stats"]["Most Gold Carried"], sections.join(", "));
                for (sec, m) in doc.view["Items"].as_object().into_iter().flatten() {
                    for (k, v) in m.as_object().unwrap() {
                        assert!(v.as_i64().unwrap() > 0, "{sec}/{k} = {v}");
                    }
                }
                if let Some(Ok(Some(s))) = &inv {
                    for st in s.iter().filter(|st| st.count < 0) {
                        let id = (u32::from(st.item[0] & 0x3F) << 16) | u32::from(st.item[1]) << 8 | u32::from(st.item[2]);
                        assert!(st.item[0] >> 6 == 1 && st.count + skyrim_start_count(id) >= 0, "stored {} of {id:06X}", st.count);
                    }
                }
                if std::env::var("DUMP").is_ok() {
                    println!("{}", serde_json::to_string(&doc.view["Items"]).unwrap());
                }
                doc.set("/Gold", Value::from(123_456)).unwrap();
                let out = doc.to_bytes().unwrap();
                let again = parse(&out).unwrap();
                assert_eq!(again.view, doc.view, "{}", p.display());
                assert_eq!(again.view["Gold"], 123_456);
            }
        }
    }

    /// Research aid: dumps the player's change forms (base NPC_ 0x000007, reference 0x000014).
    #[test]
    #[ignore]
    fn player_change_forms() {
        let dir = std::env::var("BETHESDA_COPIES").expect("BETHESDA_COPIES");
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if std::env::var("ONLY").is_ok_and(|x| !e.file_name().to_string_lossy().ends_with(&x)) {
                continue;
            }
            let d = std::fs::read(e.path()).unwrap();
            let c = container(&d).unwrap();
            let body = decompress(&d, &c).unwrap();
            let table = location_table(&body, c.game).unwrap();
            let u = |o: usize| u32::from_le_bytes(body[o..o + 4].try_into().unwrap());
            // The table's offsets count from somewhere before the body; the first global data
            // table starts right after the location table.
            let base = u(table + 8) as usize - (table + 100);
            let (cf_at, cf_n) = (u(table + 16) as usize - base, u(table + 36) as usize);
            println!("{} level {} xp {} | change forms at {cf_at:#x} x{cf_n}", e.file_name().to_string_lossy(), c.header["Level"], c.header["Experience"]);
            let mut o = cf_at;
            for _ in 0..cf_n {
                let id = ((body[o] as u32) << 16) | (body[o + 1] as u32) << 8 | body[o + 2] as u32;
                let flags = u(o + 3);
                let ty = body[o + 7];
                let ver = body[o + 8];
                let (l1, l2, h) = match ty >> 6 {
                    0 => (body[o + 9] as usize, body[o + 10] as usize, 11),
                    1 => (u16::from_le_bytes([body[o + 9], body[o + 10]]) as usize, u16::from_le_bytes([body[o + 11], body[o + 12]]) as usize, 13),
                    _ => (u(o + 9) as usize, u(o + 13) as usize, 17),
                };
                if id == 0x40_0007 || id == 0x40_0014 {
                    let raw = &body[o + h..o + h + l1];
                    let data = if l2 > 0 {
                        let mut out = Vec::new();
                        flate2::read::ZlibDecoder::new(raw).read_to_end(&mut out).unwrap();
                        out
                    } else {
                        raw.to_vec()
                    };
                    let hex: String = data.iter().take(96).map(|b| format!("{b:02x} ")).collect();
                    println!("  id {id:06x} type {} ver {ver} flags {flags:#010x} len {l1}/{l2}: {hex}", ty & 0x3F);
                }
                o += h + l1;
            }
        }
    }
}
