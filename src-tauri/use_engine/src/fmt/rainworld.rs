//! Rain World `sav`: a .NET DataContract `Hashtable` written as XML (UTF-8 with a byte order
//! mark, often padded with NUL bytes). The value under the key `save` is a 32-character MD5
//! checksum followed by the progression text, whose parts are split by `<progDivA>`,
//! `<svA>`/`<svB>` and `<dpA>`/`<dpB>` markers (escaped in the XML). The checksum is the MD5 of
//! the unescaped text and a salt. Layout and salt as published by the MIT rain-world-save-editor
//! (rostok); the code here is written fresh.
//!
//! Only a few numbers of each campaign are edited, in place; the checksum is made again and
//! the file keeps its size (the NUL padding grows or shrinks to make up for it).

use crate::tree::{child, int_in, Backend, Patches, TreeDoc};
use md5::{Digest, Md5};
use serde_json::{Map, Value};
use std::collections::HashMap;

pub const KIND: &str = "Rain World save";

/// The checksum salt (characters 64 to 160 of the string the game encrypts with).
const SALT: &str = "WY+Nhg+PuYNEz6WVOo9DpOoPZ11fT3DuTU9WigSP9yeKT8U+EQ/EghqPxKqbj8AAIA/pihwPzuncT9L2XI/In50PzpJdj9D4n";

const BOM: &[u8] = b"\xEF\xBB\xBF";

pub fn looks(d: &[u8]) -> bool {
    let d = d.strip_prefix(BOM).unwrap_or(d);
    let head = &d[..d.len().min(600)];
    d.starts_with(b"<ArrayOfKeyValueOfanyTypeanyType")
        && (head.windows(29).any(|w| w == b"System.Collections.Hashtable\"") || head.windows(26).any(|w| w == b"<KeyValueOfanyTypeanyType>"))
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let c = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|n| n.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn checksum(escaped_payload: &str) -> String {
    let mut h = Md5::new();
    h.update(unescape(escaped_payload).as_bytes());
    h.update(SALT.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The text of each `<anyType>` in the element `list` (`Keys` or `Values`), with where it is.
fn strings_in(text: &str, list: &str) -> Vec<(usize, usize)> {
    let open = format!("<{list} ");
    let close = format!("</{list}>");
    let Some(start) = text.find(&open) else { return vec![] };
    let Some(end) = text[start..].find(&close).map(|e| start + e) else { return vec![] };
    let mut out = vec![];
    let mut i = start;
    while let Some(at) = text[i..end].find("<anyType") {
        let tag = i + at;
        let Some(gt) = text[tag..end].find('>').map(|g| tag + g) else { break };
        if text[..gt].ends_with('/') {
            out.push((gt + 1, gt + 1));
            i = gt + 1;
            continue;
        }
        let Some(close) = text[gt..end].find("</anyType>").map(|c| gt + c) else { break };
        out.push((gt + 1, close));
        i = close + 10;
    }
    out
}

/// The (key text, value range) pairs of the file, in either layout the game has written: a
/// serialized `Hashtable` (`<Keys>` and `<Values>` lists) or `<KeyValueOfanyTypeanyType>` pairs.
fn pairs(text: &str) -> Vec<(String, (usize, usize))> {
    let keys = strings_in(text, "Keys");
    let values = strings_in(text, "Values");
    if !keys.is_empty() && keys.len() == values.len() {
        return keys.iter().zip(values).map(|(&(s, e), v)| (text[s..e].to_string(), v)).collect();
    }
    let mut out = vec![];
    let mut i = 0;
    while let Some(at) = text[i..].find("<KeyValueOfanyTypeanyType>") {
        let start = i + at;
        let Some(end) = text[start..].find("</KeyValueOfanyTypeanyType>").map(|e| start + e) else { break };
        let inner = |tag: &str| -> Option<(usize, usize)> {
            let open = text[start..end].find(&format!("<{tag} ")).or_else(|| text[start..end].find(&format!("<{tag}>")))? + start;
            let gt = text[open..end].find('>')? + open + 1;
            let close = text[gt..end].find(&format!("</{tag}>"))? + gt;
            Some((gt, close))
        };
        if let (Some((ks, ke)), Some(v)) = (inner("Key"), inner("Value")) {
            out.push((text[ks..ke].to_string(), v));
        }
        i = end;
    }
    out
}

#[derive(Clone, Debug)]
struct Span {
    start: usize,
    end: usize,
    min: i128,
    max: i128,
}

#[derive(Clone, Debug)]
struct RwBackend {
    raw: Vec<u8>,
    /// Where the `save` value (checksum + text) starts and ends in `raw`.
    value: (usize, usize),
    spans: Vec<Span>,
}

impl Backend for RwBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        // The game pads the file after the XML (NULs, spaces, a line break); the padding
        // grows or shrinks so the file keeps its size.
        let body_end = self.raw.iter().rposition(|&b| b == b'>').map_or(self.raw.len(), |i| i + 1);
        let (body, tail) = self.raw.split_at(body_end);
        let mut p = Patches::default();
        let mut delta: isize = 0;
        for (leaf, v) in changes {
            let s = self.spans.get(*leaf).ok_or("unknown value")?;
            let n = int_in(v, s.min, s.max, "this number")?.to_string();
            delta += n.len() as isize - (s.end - s.start) as isize;
            p.add(s.start, s.end, n.into_bytes());
        }
        let mut out = p.apply(body)?;
        let (vs, ve) = self.value;
        let ve = (ve as isize + delta) as usize;
        let text = std::str::from_utf8(out.get(vs + 32..ve).ok_or("the save text moved")?).map_err(|e| e.to_string())?;
        let sum = checksum(text);
        out[vs..vs + 32].copy_from_slice(sum.as_bytes());
        match tail.first() {
            Some(&fill) if fill == 0 || fill == b' ' => {
                let lead = tail.iter().take_while(|&&b| b == fill).count();
                if delta > 0 {
                    out.extend_from_slice(&tail[(delta as usize).min(lead)..]);
                } else {
                    out.extend(std::iter::repeat(fill).take(delta.unsigned_abs()));
                    out.extend_from_slice(tail);
                }
            }
            _ => out.extend_from_slice(tail),
        }
        Ok(out)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let s = self.spans.get(leaf).ok_or("unknown value")?;
        int_in(v, s.min, s.max, "this number").map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// `NAME<b>VALUE` parts of `text` (escaped) split by `<a>`, with absolute offsets of each value.
fn fields<'a>(text: &'a str, base: usize, a: &str, b: &str) -> Vec<(&'a str, usize, usize)> {
    let sep_a = format!("&lt;{a}&gt;");
    let sep_b = format!("&lt;{b}&gt;");
    let mut out = vec![];
    let mut pos = 0;
    for part in text.split(sep_a.as_str()) {
        if let Some(i) = part.find(sep_b.as_str()) {
            let vstart = base + pos + i + sep_b.len();
            out.push((&part[..i], vstart, base + pos + part.len()));
        } else {
            out.push((part, base + pos + part.len(), base + pos + part.len()));
        }
        pos += part.len() + sep_a.len();
    }
    out
}

const CAMPAIGN: &[(&str, &str, i128, i128)] = &[("CYCLENUM", "Cycle", 0, 100_000), ("FOOD", "Food", 0, 20)];
const PERSIST: &[(&str, &str, i128, i128)] = &[("KARMA", "Karma (0 to 9)", 0, 9), ("KARMACAP", "Karma cap (0 to 9)", 0, 9), ("REINFORCEDKARMA", "Karma flower (0 or 1)", 0, 1)];

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Rain World save".into());
    }
    let text = std::str::from_utf8(d).map_err(|_| "not UTF-8 text")?;
    let (vs, ve) = pairs(text).into_iter().find(|(k, _)| k == "save").map(|p| p.1).ok_or("no progression in this file")?;
    let value = &text[vs..ve];
    if value.len() < 32 || !value.as_bytes()[..32].iter().all(|b| b.is_ascii_hexdigit()) {
        return Err("no checksum in front of the progression".into());
    }
    let payload = &value[32..];
    let base = vs + 32;
    let mut spans = vec![];
    let mut editable = HashMap::new();
    let mut campaigns: Vec<Value> = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut current = None;
    for (name, s, e) in fields(payload, base, "progDivA", "progDivB") {
        let body = &text[s..e];
        if name == "MISCPROG" {
            if let Some((_, cs, ce)) = fields(body, s, "mpdA", "mpdB").into_iter().find(|f| f.0 == "CURRENTSLUGCAT") {
                current = Some(text[cs..ce].split("&lt;").next().unwrap_or("").to_string());
            }
            continue;
        }
        if name != "SAVE STATE" {
            continue;
        }
        let parts = fields(body, s, "svA", "svB");
        let Some(&(_, ns, ne)) = parts.iter().find(|f| f.0 == "SAV STATE NUMBER") else { continue };
        let slugcat = text[ns..ne].to_string();
        if !seen.insert(slugcat.clone()) {
            continue;
        }
        let ptr = child("/Campaigns", &campaigns.len().to_string());
        let mut obj = Map::new();
        obj.insert("Slugcat".into(), Value::from(slugcat.as_str()));
        let mut add = |obj: &mut Map<String, Value>, label: &str, fs: usize, fe: usize, min: i128, max: i128| {
            if let Ok(n) = text[fs..fe].parse::<i64>() {
                editable.insert(child(&ptr, label), spans.len());
                spans.push(Span { start: fs, end: fe, min, max });
                obj.insert(label.to_string(), Value::from(n));
            }
        };
        for &(key, label, min, max) in CAMPAIGN {
            if let Some(&(_, fs, fe)) = parts.iter().find(|f| f.0 == key) {
                add(&mut obj, label, fs, fe, min, max);
            }
        }
        if let Some(&(_, fs, fe)) = parts.iter().find(|f| f.0 == "DENPOS") {
            obj.insert("Shelter".into(), Value::from(&text[fs..fe]));
        }
        if let Some(&(_, ds, de)) = parts.iter().find(|f| f.0 == "DEATHPERSISTENTSAVEDATA") {
            let dp = fields(&text[ds..de], ds, "dpA", "dpB");
            for &(key, label, min, max) in PERSIST {
                if let Some(&(_, fs, fe)) = dp.iter().find(|f| f.0 == key) {
                    add(&mut obj, label, fs, fe, min, max);
                }
            }
        }
        campaigns.push(Value::Object(obj));
    }
    if campaigns.is_empty() {
        return Err("no campaign in this save".into());
    }
    let mut root = Map::new();
    if let Some(c) = current {
        root.insert("Current slugcat".into(), Value::from(c));
    }
    root.insert("Campaigns".into(), Value::Array(campaigns));
    let backend = RwBackend { raw: d.to_vec(), value: (vs, ve), spans };
    // A checksum that doesn't match is not refused: saving writes a correct one.
    Ok(TreeDoc::new(Value::Object(root), editable, KIND, Box::new(backend)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esc(s: &str) -> String {
        s.replace('<', "&lt;").replace('>', "&gt;")
    }

    fn file(payload: &str, pad: usize) -> Vec<u8> {
        let sum = {
            let mut h = Md5::new();
            h.update(payload.as_bytes());
            h.update(SALT.as_bytes());
            h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        let mut v = BOM.to_vec();
        v.extend_from_slice(format!(r#"<ArrayOfKeyValueOfanyTypeanyType xmlns:i="x" z:Id="1" z:Type="System.Collections.Hashtable" z:Assembly="0"><Keys z:Id="5" z:Size="2" xmlns=""><anyType i:type="x:string" z:Id="6">save__Backup</anyType><anyType i:type="x:string" z:Id="7">save</anyType></Keys><Values z:Id="8" z:Size="2" xmlns=""><anyType i:type="x:string" z:Id="9">{sum}{p}</anyType><anyType i:type="x:string" z:Id="10">{sum}{p}</anyType></Values></ArrayOfKeyValueOfanyTypeanyType>"#, p = esc(payload)).as_bytes());
        v.resize(v.len() + pad, 0);
        v
    }

    fn sum_ok(d: &[u8]) -> bool {
        let t = std::str::from_utf8(d).unwrap();
        let (s, e) = strings_in(t, "Values")[1];
        t[s..s + 32] == checksum(&t[s + 32..e])
    }

    const PAYLOAD: &str = "MISCPROG<progDivB>CURRENTSLUGCAT<mpdB>White<mpdA>OTHER<mpdB>1<progDivA>SAVE STATE<progDivB>SAV STATE NUMBER<svB>White<svA>SEED<svB>3037<svA>DENPOS<svB>SB_S01<svA>CYCLENUM<svB>145<svA>FOOD<svB>3<svA>HASTHEGLOW<svA>DEATHPERSISTENTSAVEDATA<svB>ASCENDED<dpA>REINFORCEDKARMA<dpB>0<dpA>KARMA<dpB>4<dpA>KARMACAP<dpB>6<dpA>HASTHEMARK<svA>TOTFOOD<svB>9<svA><progDivA>";

    #[test]
    fn reads_and_writes_the_campaign() {
        let d = file(PAYLOAD, 64);
        let mut doc = parse(&d).unwrap();
        assert!(sum_ok(&d));
        assert_eq!(doc.view.pointer("/Current slugcat"), Some(&Value::from("White")));
        assert_eq!(doc.view.pointer("/Campaigns/0/Cycle"), Some(&Value::from(145)));
        assert_eq!(doc.view.pointer("/Campaigns/0/Karma (0 to 9)"), Some(&Value::from(4)));
        assert_eq!(doc.view.pointer("/Campaigns/0/Shelter"), Some(&Value::from("SB_S01")));
        assert_eq!(doc.to_bytes().unwrap(), d);
        assert!(doc.set("/Campaigns/0/Karma (0 to 9)", Value::from(10)).is_err());
        doc.set("/Campaigns/0/Karma (0 to 9)", Value::from(9)).unwrap();
        doc.set("/Campaigns/0/Karma cap (0 to 9)", Value::from(9)).unwrap();
        doc.set("/Campaigns/0/Cycle", Value::from(1000)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len(), "the padding keeps the size");
        let want = file(&PAYLOAD.replace("KARMA<dpB>4", "KARMA<dpB>9").replace("KARMACAP<dpB>6", "KARMACAP<dpB>9").replace("CYCLENUM<svB>145", "CYCLENUM<svB>1000"), 63);
        // Only the main copy changes; the backup keeps the old text.
        let back = parse(&out).unwrap();
        assert!(sum_ok(&out), "the checksum was made again");
        assert_eq!(back.view.pointer("/Campaigns/0/Cycle"), Some(&Value::from(1000)));
        assert_eq!(back.view.pointer("/Campaigns/0/Karma cap (0 to 9)"), Some(&Value::from(9)));
        let text = String::from_utf8_lossy(&out);
        let want_text = String::from_utf8_lossy(&want);
        let main = |t: &str| t.rsplit_once("z:Id=\"10\">").map(|x| x.1.split("</anyType>").next().unwrap().to_string()).unwrap();
        assert_eq!(main(&text), main(&want_text));
    }

    #[test]
    fn the_pair_layout_is_read_too() {
        let p = esc(PAYLOAD);
        let sum = file(PAYLOAD, 0);
        let sum = std::str::from_utf8(&sum).unwrap();
        let sum = &sum[sum.find("z:Id=\"10\">").unwrap() + 10..][..32];
        let mut d = BOM.to_vec();
        d.extend_from_slice(format!(r#"<ArrayOfKeyValueOfanyTypeanyType xmlns:i="x"><KeyValueOfanyTypeanyType><Key i:type="d3p1:string">save</Key><Value i:type="d3p1:string">{sum}{p}</Value></KeyValueOfanyTypeanyType></ArrayOfKeyValueOfanyTypeanyType>   "#).as_bytes());
        let mut doc = parse(&d[3..]).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), &d[3..]);
        doc.set("/Campaigns/0/Food", Value::from(7)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), d.len() - 3);
        assert!(out.ends_with(b"ArrayOfKeyValueOfanyTypeanyType>   "));
        assert_eq!(parse(&out).unwrap().view.pointer("/Campaigns/0/Food"), Some(&Value::from(7)));
    }

    #[test]
    fn other_hashtables_are_left_alone() {
        let d = file("MISCPROG<progDivB>CURRENTSLUGCAT<mpdB>White<progDivA>", 0);
        assert!(looks(&d));
        assert!(parse(&d).is_err());
    }
}
