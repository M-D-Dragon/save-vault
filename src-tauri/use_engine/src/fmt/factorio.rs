//! Factorio 2.x saves (`<name>.zip`): the `level-init.dat` entry's header, read only.
//!
//! The header is the game version (four 16-bit numbers), a flag, the level name, the campaign and
//! the base mod (strings whose length is one byte, or 0xFF and a 32-bit length), the difficulty and
//! a few flags, the version the save was loaded from and its build, whether commands were allowed,
//! four more bytes, then the mods (name, version as three short numbers, CRC). Written for this
//! editor from that published field order; nothing in the save is changed.

use super::fields::Builder;
use crate::tree::TreeDoc;

pub const KIND: &str = "Factorio save";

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
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn flag(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    /// A number kept in one byte when it is below 255.
    fn short(&mut self, wide: bool) -> Option<u32> {
        match self.u8()? {
            0xFF if wide => self.u32(),
            0xFF => self.u16().map(u32::from),
            v => Some(u32::from(v)),
        }
    }
    fn text(&mut self) -> Option<String> {
        let n = self.short(true)? as usize;
        if n > 4096 {
            return None;
        }
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn version3(&mut self) -> Option<String> {
        Some(format!("{}.{}.{}", self.short(false)?, self.short(false)?, self.short(false)?))
    }
}

struct Header {
    version: String,
    name: String,
    campaign: String,
    base: String,
    loaded_from: String,
    mods: Vec<(String, String)>,
}

fn header(d: &[u8]) -> Option<Header> {
    let mut r = Rd { d, p: 0 };
    let v: Vec<u16> = (0..4).map(|_| r.u16()).collect::<Option<_>>()?;
    // Only the 2.x layout has been checked on a real save.
    if v[0] != 2 || v[1] > 99 {
        return None;
    }
    r.u8()?;
    let name = r.text()?;
    let campaign = r.text()?;
    let base = r.text()?;
    if base.is_empty() {
        return None;
    }
    r.u8()?; // difficulty
    r.flag()?; // finished
    r.flag()?; // player won
    r.text()?; // next level
    for _ in 0..4 {
        r.flag()?;
    }
    let loaded_from = r.version3()?;
    r.u32()?; // build
    r.flag()?; // commands allowed
    r.take(4)?;
    let n = r.short(true)? as usize;
    if n == 0 || n > 10_000 {
        return None;
    }
    let mut mods = Vec::with_capacity(n);
    for _ in 0..n {
        let m = r.text()?;
        let ver = r.version3()?;
        r.u32()?; // CRC
        if m.is_empty() {
            return None;
        }
        mods.push((m, ver));
    }
    // The base mod is always listed first.
    if mods[0].0 != base {
        return None;
    }
    Some(Header { version: format!("{}.{}.{}", v[0], v[1], v[2]), name, campaign, base, loaded_from, mods })
}

pub fn looks(d: &[u8]) -> bool {
    d.len() > 40 && d[0] == 2 && d[1] == 0 && header(d).is_some()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let h = header(d).ok_or("not a Factorio 2 save header")?;
    let mut b = Builder::new(d);
    b.info(&["Save", "Game version"], h.version);
    b.info(&["Save", "Loaded from"], h.loaded_from);
    if !h.campaign.is_empty() {
        b.info(&["Save", "Scenario"], h.campaign);
    }
    if !h.name.is_empty() {
        b.info(&["Save", "Level"], h.name);
    }
    b.info(&["Save", "Base mod"], h.base);
    b.info(&["Save", "Mods"], h.mods.len());
    for (m, v) in h.mods {
        b.info(&["Mods", m.as_str()], v);
    }
    Ok(b.finish(KIND, super::fields::Checksum::None).with_note(crate::i18n::tx("Read only: the save's header (game version, scenario and mods). Nothing in the save is changed.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &mut Vec<u8>, t: &str) {
        v.push(t.len() as u8);
        v.extend(t.as_bytes());
    }

    fn made(major: u16) -> Vec<u8> {
        let mut v = vec![];
        for n in [major, 0, 72, 0] {
            v.extend(n.to_le_bytes());
        }
        v.push(0);
        s(&mut v, "");
        s(&mut v, "freeplay");
        s(&mut v, "base");
        v.extend([1, 0, 0]);
        s(&mut v, "");
        v.extend([0, 0, 0, 1]);
        v.extend([2, 0, 72]);
        v.extend(84_292u32.to_le_bytes());
        v.push(1);
        v.extend([0, 0, 0xA0, 0]);
        v.push(2);
        for m in ["base", "quality"] {
            s(&mut v, m);
            v.extend([2, 0, 72]);
            v.extend(7u32.to_le_bytes());
        }
        v.extend([0u8; 32]);
        v
    }

    #[test]
    fn reads_the_header_and_writes_nothing_new() {
        let d = made(2);
        assert!(looks(&d));
        let doc = parse(&d).unwrap();
        assert_eq!(doc.view.pointer("/Save/Game version").unwrap(), "2.0.72");
        assert_eq!(doc.view.pointer("/Save/Scenario").unwrap(), "freeplay");
        assert_eq!(doc.view.pointer("/Mods/quality").unwrap(), "2.0.72");
        assert_eq!(doc.to_bytes().unwrap(), d);
    }

    #[test]
    fn other_versions_and_files_are_not_taken() {
        assert!(!looks(&made(1)));
        let mut d = made(2);
        d[30] = 0xFE;
        assert!(!looks(&d));
        assert!(!looks(&[2u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    }
}

