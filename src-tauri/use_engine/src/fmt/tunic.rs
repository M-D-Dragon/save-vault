//! TUNIC saves (`*.tunic`): plain text, one `name|value` per line (`inventory quantity
//! MoneySmall|777`, `playtime|33952.06`, `last spawn scene name|Waterfall`). Whole numbers
//! and text can be edited; only the value after the bar is rewritten, so every other byte
//! of the file stays as it was.

use crate::tree::{int_in, unique_key, Backend, Patches, TreeDoc};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Every line is `name|value` (one bar, a name, no spaces at the ends) and the save has the
/// game's own counters, so a list of settings that happens to use bars is not taken.
pub fn looks(text: &str) -> bool {
    if text.len() < 64 || text.contains('\r') || !text.ends_with('\n') {
        return false;
    }
    let mut lines = 0usize;
    let mut marker = false;
    for l in text[..text.len() - 1].split('\n') {
        let Some((k, v)) = l.split_once('|') else { return false };
        if k.is_empty() || v.contains('|') || k != k.trim() {
            return false;
        }
        marker |= k.starts_with("inventory quantity ") || k == "playtime" || k.starts_with("hp_lost");
        lines += 1;
    }
    lines >= 10 && marker
}

#[derive(Clone, Debug)]
struct TunicBackend {
    raw: Vec<u8>,
    /// Per leaf: byte range of the value, and whether it was a whole number.
    spans: Vec<(usize, usize, bool)>,
}

impl Backend for TunicBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        for (id, v) in changes {
            let (s, e, is_int) = *self.spans.get(*id).ok_or("couldn't locate an edited value")?;
            let text = if is_int {
                int_in(v, i64::MIN as i128, i64::MAX as i128, "this number")?.to_string()
            } else {
                v.as_str().ok_or("must be text")?.to_string()
            };
            p.add(s, e, text.into_bytes());
        }
        p.apply(&self.raw)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let (_, _, is_int) = *self.spans.get(leaf).ok_or("missing value")?;
        if is_int {
            int_in(v, i64::MIN as i128, i64::MAX as i128, "this number").map(|_| ())
        } else {
            let t = v.as_str().ok_or("must be text")?;
            if t.contains(['\n', '\r', '|']) {
                return Err("can't hold a line break or a bar".into());
            }
            Ok(())
        }
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

pub fn parse(text: &str) -> Result<TreeDoc, String> {
    if !looks(text) {
        return Err("not a TUNIC save".into());
    }
    let mut view = Map::new();
    let mut editable = HashMap::new();
    let mut spans = vec![];
    let mut pos = 0usize;
    for l in text[..text.len() - 1].split('\n') {
        let (k, v) = l.split_once('|').unwrap_or((l, ""));
        let start = pos + k.len() + 1;
        let end = pos + l.len();
        pos = end + 1;
        let key = unique_key(&view, k);
        let is_int = {
            let d = v.strip_prefix('-').unwrap_or(v);
            !d.is_empty() && d.len() < 19 && d.bytes().all(|b| b.is_ascii_digit()) && (d == "0" || !d.starts_with('0')) && v != "-0"
        };
        let val = if is_int { v.parse::<i64>().map(Value::from).unwrap_or_else(|_| Value::String(v.into())) } else { Value::String(v.into()) };
        editable.insert(crate::tree::child("", &key), spans.len());
        spans.push((start, end, is_int));
        view.insert(key, val);
    }
    let backend = TunicBackend { raw: text.as_bytes().to_vec(), spans };
    Ok(TreeDoc::new(Value::Object(view), editable, "TUNIC save", Box::new(backend)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        let mut s = String::from("true|1\ngame started|1\ninventory quantity MoneySmall|777\ninventory quantity Key|0\nplaytime|33952.06\nlast spawn scene name|Waterfall\nbloodstain position y|.0606155\nhp_lost|25\nunlocked page 5|\n");
        s.push_str("Achievement_1|1\nAchievement_2|0\n");
        s
    }

    #[test]
    fn round_trip_and_edit() {
        let text = sample();
        assert!(looks(&text));
        let mut doc = parse(&text).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), text.as_bytes());
        assert_eq!(doc.view.pointer("/inventory quantity MoneySmall").unwrap(), 777);
        doc.set("/inventory quantity MoneySmall", Value::from(99999)).unwrap();
        doc.set("/last spawn scene name", Value::from("Overworld")).unwrap();
        assert!(doc.set("/inventory quantity Key", Value::from("x")).is_err());
        assert!(doc.set("/last spawn scene name", Value::from("a|b")).is_err());
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains("inventory quantity MoneySmall|99999\n") && out.contains("last spawn scene name|Overworld\n"));
        assert!(out.contains("playtime|33952.06\n") && out.contains("unlocked page 5|\n"));
        assert_eq!(parse(&out).unwrap().view.pointer("/inventory quantity MoneySmall").unwrap(), 99999);
    }

    #[test]
    fn other_text_is_not_taken() {
        assert!(!looks("a|b\nc|d\n"));
        assert!(!looks("{\"a\": 1}"));
    }
}
