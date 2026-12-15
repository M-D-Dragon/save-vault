//! Far Cry 4 saves (`1.save`, `2.save` … in the Ubisoft Connect save folder, or `Save001.sav` without the
//! launcher's header). After the optional 0x224-byte launcher header comes the game's own block (a word, the
//! marker `F3 73 AF 63`, and the map name `fcc_main`), then an `nbCF` object tree of Ubisoft's Dunia engine:
//! each node is a child count, a name hash, a value count and the values (name hash, size, bytes); counts
//! below 0xFE are one byte, 0xFF is followed by a u32, and 0xFE by a u32 reference to data written earlier.
//! Names are CRC-32s of the property names.
//!
//! The tree holds two worlds that each have a player. The one that also holds the menu record
//! (`CMenuSaveable`, with the completion shown in the save list) is the game in progress; a child of its
//! player's `Inventory` node carries `Money`. That value is changed in place; the file has no checksum over the tree.
//! The node layout follows the description in far-cry-primal-map by programgames (MIT).

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;

pub const KIND: &str = "Far Cry 4 save";

const MARKER: [u8; 4] = [0xF3, 0x73, 0xAF, 0x63];
const MENU: u32 = 0xB3FE_1E1B; // CMenuSaveable
const PROGRESSION: u32 = 0x532E_DFA4;
const PLAYER: u32 = 0x9FB5_7F53;
const INVENTORY: u32 = 0x33DC_C895;
const MONEY: u32 = 0x761E_3CE0;

struct R<'a> {
    d: &'a [u8],
    p: usize,
}

impl R<'_> {
    fn u8(&mut self) -> Option<u8> {
        let b = *self.d.get(self.p)?;
        self.p += 1;
        Some(b)
    }
    fn u32(&mut self) -> Option<u32> {
        let v = u32::from_le_bytes(self.d.get(self.p..self.p + 4)?.try_into().ok()?);
        self.p += 4;
        Some(v)
    }
    /// A count; true when it is a reference to earlier data instead.
    fn count(&mut self) -> Option<(usize, bool)> {
        match self.u8()? {
            b if b < 0xFE => Some((b as usize, false)),
            0xFE => Some((self.u32()? as usize, true)),
            _ => Some((self.u32()? as usize, false)),
        }
    }
}

/// What one top-level branch holds.
#[derive(Default)]
struct Branch {
    /// Completion (percent) from the menu record, when the branch has one.
    progress: Option<f32>,
    /// Where each `Money` value of a child of a player's inventory is: (at, size).
    money: Vec<(usize, usize)>,
}

fn node(r: &mut R, depth: usize, path: &mut Vec<u32>, out: &mut Branch) -> Option<()> {
    if depth > 64 {
        return None;
    }
    let (children, is_ref) = r.count()?;
    if is_ref {
        return Some(());
    }
    let hash = r.u32()?;
    let (values, _) = r.count()?;
    for _ in 0..values {
        let name = r.u32()?;
        let (size, is_ref) = r.count()?;
        if is_ref {
            continue;
        }
        let at = r.p;
        r.p = at.checked_add(size).filter(|&e| e <= r.d.len())?;
        if hash == MENU && name == PROGRESSION && size == 4 {
            out.progress = Some(f32::from_le_bytes(r.d[at..at + 4].try_into().ok()?));
        }
        if name == MONEY && path.last() == Some(&INVENTORY) && path.contains(&PLAYER) {
            out.money.push((at, size));
        }
    }
    path.push(hash);
    for _ in 0..children {
        node(r, depth + 1, path, out)?;
    }
    path.pop();
    Some(())
}

/// The branches of the tree, or None when this is not a whole Far Cry 4 tree.
fn branches(d: &[u8]) -> Option<Vec<Branch>> {
    let start = if d.get(..4) == Some(&0x224u32.to_le_bytes()[..]) { 0x228 } else { 0 };
    if d.get(start + 4..start + 8) != Some(&MARKER[..]) {
        return None;
    }
    let name_len = u32::from_le_bytes(d.get(start + 20..start + 24)?.try_into().ok()?) as usize;
    if d.get(start + 24..start + 24 + name_len) != Some(&b"fcc_main"[..]) {
        return None;
    }
    let tree = d.get(start..d.len().min(start + 0x200))?.windows(4).position(|w| w == b"nbCF")? + start;
    let mut r = R { d, p: tree + 16 };
    // The root: its children are the branches.
    let (children, is_ref) = r.count()?;
    if is_ref {
        return None;
    }
    r.u32()?;
    let (values, _) = r.count()?;
    for _ in 0..values {
        r.u32()?;
        let (size, is_ref) = r.count()?;
        if !is_ref {
            r.p = r.p.checked_add(size).filter(|&e| e <= d.len())?;
        }
    }
    let mut out = Vec::new();
    for _ in 0..children {
        let mut b = Branch::default();
        node(&mut r, 1, &mut vec![], &mut b)?;
        out.push(b);
    }
    (r.p == d.len()).then_some(out)
}

/// The money of the game in progress: the branch with the menu record, which must have exactly one.
fn money(d: &[u8]) -> Option<(usize, usize, f32)> {
    let all = branches(d)?;
    let mut live = all.iter().filter(|b| b.progress.is_some());
    let b = live.next()?;
    if live.next().is_some() || b.money.len() != 1 {
        return None;
    }
    Some((b.money[0].0, b.money[0].1, b.progress?))
}

pub fn looks(d: &[u8]) -> bool {
    money(d).is_some()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (at, size, progress) = money(d).ok_or("not a Far Cry 4 save")?;
    let mut b = Builder::new(d);
    // The game stores each number in as few bytes as it needs, so a value can only grow up to
    // what its current width holds.
    match size {
        4 => b.ranged(&["Ajay", "Money"], at, Kind::I32, 0, 9_999_999),
        2 => b.ranged(&["Ajay", "Money"], at, Kind::U16, 0, 65_535),
        1 => b.ranged(&["Ajay", "Money"], at, Kind::U8, 0, 255),
        _ => None,
    };
    if progress.is_finite() {
        b.info(&["Ajay", "Completion (%)"], (progress as f64 * 100.0).round() / 100.0);
    }
    Ok(b.finish(KIND, Checksum::None).with_note(crate::i18n::tx("Close the game and turn off Ubisoft Connect cloud saves first. Money is stored in only as many bytes as it needs, so a small amount can be raised only up to 255 or 65,535 until the game itself saves a bigger one.")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn value(d: &mut Vec<u8>, name: u32, bytes: &[u8]) {
        d.extend(name.to_le_bytes());
        d.push(bytes.len() as u8);
        d.extend(bytes);
    }

    /// A node with no children and the given values.
    fn leaf(d: &mut Vec<u8>, hash: u32, values: &[(u32, &[u8])]) {
        d.push(0);
        d.extend(hash.to_le_bytes());
        d.push(values.len() as u8);
        for (n, b) in values {
            value(d, *n, b);
        }
    }

    /// The node that holds the money in the sample saves (its name is not known).
    const WALLET: u32 = 0x1810_63DB;

    /// A node with children and no values.
    fn open(d: &mut Vec<u8>, hash: u32, children: u8) {
        d.push(children);
        d.extend(hash.to_le_bytes());
        d.push(0);
    }

    /// The crack-style file (no launcher header): an old world with a player but no menu record, and the game
    /// in progress with the menu record and the player's money.
    fn made(launcher: bool) -> Vec<u8> {
        let mut d = vec![];
        if launcher {
            d = vec![0u8; 0x228];
            d[..4].copy_from_slice(&0x224u32.to_le_bytes());
        }
        d.extend(0x13u32.to_le_bytes());
        d.extend(MARKER);
        d.extend([0; 12]);
        d.extend(8u32.to_le_bytes());
        d.extend(b"fcc_main");
        d.extend([0; 16]);
        d.extend(b"nbCF");
        d.extend([2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
        open(&mut d, 0x5868_18E3, 2);
        // Old world: player inventory with money 0.
        open(&mut d, 0x1AFD_8814, 1);
        open(&mut d, PLAYER, 1);
        open(&mut d, INVENTORY, 1);
        leaf(&mut d, WALLET, &[(MONEY, &0u32.to_le_bytes())]);
        // The game in progress.
        open(&mut d, 0x7E51_E3E7, 2);
        leaf(&mut d, MENU, &[(PROGRESSION, &45.25f32.to_le_bytes()), (0x53CB_54E8, &[1, 2, 3, 4])]);
        open(&mut d, PLAYER, 2);
        // Money directly in the inventory node is not the wallet.
        leaf(&mut d, INVENTORY, &[(MONEY, &7u32.to_le_bytes())]);
        open(&mut d, INVENTORY, 1);
        leaf(&mut d, WALLET, &[(0x3E2F_4A45, &[0]), (MONEY, &258_205u32.to_le_bytes())]);
        d
    }

    #[test]
    fn the_names_are_crc32_hashes() {
        let h = |s: &str| !super::super::crc32_raw(!0, s.as_bytes());
        assert_eq!(h("CMenuSaveable"), MENU);
        assert_eq!(h("Progression"), PROGRESSION);
        assert_eq!(h("Player"), PLAYER);
        assert_eq!(h("Inventory"), INVENTORY);
        assert_eq!(h("Money"), MONEY);
    }

    #[test]
    fn money_of_the_game_in_progress_is_written_in_place() {
        for launcher in [false, true] {
            let d = made(launcher);
            assert!(looks(&d));
            let mut doc = parse(&d).unwrap();
            assert_eq!(doc.view.pointer("/Ajay/Money"), Some(&Value::from(258_205)));
            assert_eq!(doc.view.pointer("/Ajay/Completion (%)"), Some(&Value::from(45.25)));
            assert_eq!(doc.to_bytes().unwrap(), d);
            doc.set("/Ajay/Money", Value::from(999_999)).unwrap();
            assert!(doc.set("/Ajay/Money", Value::from(10_000_000)).is_err());
            let out = doc.to_bytes().unwrap();
            assert_eq!(out.len(), d.len());
            let n = out.len();
            assert_eq!(&out[n - 4..], &999_999u32.to_le_bytes());
            assert_eq!(&out[..n - 4], &d[..n - 4]);
            assert_eq!(parse(&out).unwrap().view.pointer("/Ajay/Money"), Some(&Value::from(999_999)));
        }
    }

    #[test]
    fn other_dunia_files_are_not_taken() {
        let mut d = made(false);
        let at = d.windows(8).position(|w| w == b"fcc_main").unwrap();
        d[at..at + 8].copy_from_slice(b"fcp_main");
        assert!(!looks(&d));
        let mut cut = made(false);
        cut.pop();
        assert!(!looks(&cut));
        let mut extra = made(false);
        extra.push(0);
        assert!(!looks(&extra));
    }

    #[test]
    fn sample_saves_round_trip_and_edit() {
        let Ok(dir) = std::env::var("FC4_SAMPLES") else { return };
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let d = std::fs::read(f.path()).unwrap();
            assert!(looks(&d), "{:?}", f.path());
            let mut doc = parse(&d).unwrap();
            eprintln!("{:?} {}", f.path(), doc.view);
            assert_eq!(doc.to_bytes().unwrap(), d);
            doc.set("/Ajay/Money", Value::from(1_234_567)).unwrap();
            let out = doc.to_bytes().unwrap();
            assert_eq!(out.len(), d.len());
            assert_eq!(out.iter().zip(&d).filter(|(a, b)| a != b).count() <= 4, true);
            assert_eq!(parse(&out).unwrap().view.pointer("/Ajay/Money"), Some(&Value::from(1_234_567)));
        }
    }
}
