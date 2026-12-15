//! Diablo II: Resurrected shared stash (`SharedStash*.d2i`): a run of tabs, each with a 64-byte
//! header (magic AA55AA55, format, version, gold, size) and an item list ("JM", count, items).
//!
//! Read and written by the d2s crate (ResurrectedTrader, MIT). Nothing is editable unless that
//! crate writes the unchanged file back byte for byte. The shared gold sits on the first tab;
//! D2CE (Walter Couto, GPL-3.0) caps stash gold at 2,500,000.

use crate::fmt::d2_items::Data;
use crate::fmt::d2s::{item_view, set_item_field, ItemField};
use crate::tree::{Backend, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

const MAGIC: [u8; 4] = [0x55, 0xAA, 0x55, 0xAA];
pub const GOLD_CAP: i64 = 2_500_000;

pub fn looks(d: &[u8]) -> bool {
    d.len() >= 68 && d[0..4] == MAGIC && u32::from_le_bytes([d[16], d[17], d[18], d[19]]) as usize <= d.len() && d[64..66] == *b"JM"
}

#[derive(Clone, Debug)]
enum Target {
    Gold(usize),
    Item { tab: usize, index: usize, field: ItemField, lo: i64, hi: i64 },
}

#[derive(Clone, Debug)]
struct StashBackend {
    data: Arc<Vec<u8>>,
    targets: Vec<Target>,
}

fn whole(v: &Value) -> Result<i64, String> {
    v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)).ok_or_else(|| "expected a whole number".to_string())
}

impl StashBackend {
    fn range(&self, leaf: usize) -> (i64, i64) {
        match &self.targets[leaf] {
            Target::Gold(_) => (0, GOLD_CAP),
            Target::Item { lo, hi, .. } => (*lo, *hi),
        }
    }
}

impl Backend for StashBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.data.as_ref().clone());
        }
        let mut s = ::d2s::D2StashSave::from_bytes_with(&self.data, &Data).map_err(|e| format!("the stash couldn't be read: {e}"))?;
        for (leaf, v) in changes {
            self.check(*leaf, v)?;
            let n = whole(v)?;
            match &self.targets[*leaf] {
                Target::Gold(t) => s.0.get_mut(*t).ok_or("no such tab")?.gold = n as u32,
                Target::Item { tab, index, field, .. } => {
                    let it = s.0.get_mut(*tab).and_then(|t| t.items.0.get_mut(*index)).ok_or("an edited item wasn't found")?;
                    set_item_field(it, *field, n);
                }
            }
        }
        s.to_bytes_with(&Data).map_err(|e| format!("the stash couldn't be written: {e}"))
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let n = whole(v)?;
        let (lo, hi) = self.range(leaf);
        if n < lo || n > hi {
            return Err(format!("must be between {lo} and {hi}"));
        }
        Ok(())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Diablo II shared stash".into());
    }
    let stash = ::d2s::D2StashSave::from_bytes_with(d, &Data).map_err(|e| format!("the stash couldn't be read: {e}"))?;
    let exact = stash.to_bytes_with(&Data).ok().as_deref() == Some(d);
    let mut view = Map::new();
    let mut editable = HashMap::new();
    let mut targets = vec![];
    let mut info = Map::new();
    info.insert("Version".into(), stash.0.first().map_or(0, |t| t.save_version).into());
    info.insert("Tabs".into(), stash.0.len().into());
    view.insert("Stash".into(), Value::Object(info));
    let mut tabs = vec![];
    for (ti, tab) in stash.0.iter().enumerate() {
        let mut o = Map::new();
        let kind = match tab.tab_type {
            ::d2s::StashTabType::AdvancedStash => "Materials",
            ::d2s::StashTabType::Chronicle => "Chronicle",
            _ => "Items",
        };
        o.insert("Kind".into(), kind.into());
        // The game keeps the shared gold on the first tab.
        if ti == 0 {
            o.insert("Gold".into(), i64::from(tab.gold).into());
            if exact {
                editable.insert(format!("/Tabs/{ti}/Gold"), targets.len());
                targets.push(Target::Gold(ti));
            }
        }
        let mut items = vec![];
        for (i, it) in tab.items.0.iter().enumerate() {
            let (item, edits) = item_view(it, "Stash", exact);
            for (key, field, lo, hi) in edits {
                editable.insert(format!("/Tabs/{ti}/Items/{i}/{}", crate::json_view::pointer_escape(key)), targets.len());
                targets.push(Target::Item { tab: ti, index: i, field, lo, hi });
            }
            items.push(Value::Object(item));
        }
        o.insert("Items".into(), Value::Array(items));
        tabs.push(Value::Object(o));
    }
    view.insert("Tabs".into(), Value::Array(tabs));
    let backend = StashBackend { data: Arc::new(d.to_vec()), targets };
    let note = if exact {
        crate::i18n::tx("The shared stash: gold (at most 2,500,000) and item levels, stack sizes and empty sockets. Close the game before saving.")
    } else {
        crate::i18n::tx("Items are shown but can't be changed in this file: it isn't written back exactly as it was read.")
    };
    Ok(TreeDoc::new(Value::Object(view), editable, "Diablo II shared stash", Box::new(backend)).with_note(note))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An empty two-tab stash, as D2R writes it for a fresh account (format 1, version 99).
    pub fn sample() -> Vec<u8> {
        let mut d = vec![];
        for gold in [1234u32, 0] {
            let mut h = vec![0u8; 64];
            h[0..4].copy_from_slice(&MAGIC);
            h[4..8].copy_from_slice(&1u32.to_le_bytes());
            h[8..12].copy_from_slice(&99u32.to_le_bytes());
            h[12..16].copy_from_slice(&gold.to_le_bytes());
            h[16..20].copy_from_slice(&68u32.to_le_bytes());
            h.extend(b"JM\0\0");
            d.extend(h);
        }
        d
    }

    #[test]
    fn reads_and_sets_gold() {
        let d = sample();
        assert!(looks(&d));
        let mut doc = parse(&d).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert_eq!(doc.view.pointer("/Tabs/0/Gold"), Some(&1234.into()));
        assert!(doc.set("/Tabs/0/Gold", 2_600_000.into()).is_err());
        doc.set("/Tabs/0/Gold", 2_500_000.into()).unwrap();
        let again = parse(&doc.to_bytes().unwrap()).unwrap();
        assert_eq!(again.view.pointer("/Tabs/0/Gold"), Some(&2_500_000.into()));
    }

    /// Research aid: SAVE_EDITOR_D2I = a folder of shared stashes.
    #[test]
    #[ignore]
    fn real_stashes() {
        let dir = std::env::var("SAVE_EDITOR_D2I").unwrap();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let d = std::fs::read(e.path()).unwrap();
            let mut doc = parse(&d).unwrap();
            assert_eq!(doc.to_bytes().unwrap(), d);
            let ptrs: Vec<String> = doc.editable.keys().cloned().collect();
            println!("{}: {} tabs, {} editable", e.path().display(), doc.view["Tabs"].as_array().unwrap().len(), ptrs.len());
            let mut want = vec![];
            for p in ptrs.iter().take(30) {
                let (lo, hi) = doc.range(p).map(|(a, b)| (a.as_i64().unwrap(), b.as_i64().unwrap())).unwrap();
                let cur = doc.view.pointer(p).and_then(Value::as_i64).unwrap();
                let n = if cur < hi { cur + 1 } else if cur > lo { cur - 1 } else { continue };
                doc.set(p, n.into()).unwrap();
                want.push((p.clone(), n));
            }
            let again = parse(&doc.to_bytes().unwrap()).unwrap();
            for (p, n) in want {
                assert_eq!(again.view.pointer(&p).and_then(Value::as_i64), Some(n), "{p}");
            }
        }
    }
}
