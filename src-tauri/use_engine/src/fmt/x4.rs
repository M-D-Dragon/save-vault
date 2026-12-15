//! X4: Foundations saves too big for the XML tree (a late-game save is a 150 MB text): only
//! the places that hold the player's credits are read, and an edit rewrites just those numbers
//! in the file's text. The view has the same shape as the XML tree's, so the game screen works
//! the same: the save's info line, the player faction's account (under `universe/factions`)
//! and the `money_player` statistic (under `stats`).

use crate::tree::{Backend, Patches, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Credits the screen accepts (the game keeps them as a 64-bit number; the screen's box stops here too).
pub const MAX_CREDITS: i64 = i64::MAX / 4;

fn find(b: &[u8], what: &[u8], from: usize, to: usize) -> Option<usize> {
    let to = to.min(b.len());
    (from < to).then_some(())?;
    b[from..to].windows(what.len()).position(|w| w == what).map(|p| p + from)
}

/// The value of attribute `name` in the tag starting at `tag`: (start, end) of the text inside the quotes.
fn attr(b: &[u8], tag: usize, name: &str) -> Option<(usize, usize)> {
    let end = find(b, b">", tag, tag + 4096)?;
    let key = format!(" {name}=\"");
    let s = find(b, key.as_bytes(), tag, end)? + key.len();
    let e = find(b, b"\"", s, end)?;
    Some((s, e))
}

pub fn looks(text: &str) -> bool {
    let head = &text.as_bytes()[..text.len().min(4096)];
    head.starts_with(b"<?xml") && find(head, b"<savegame>", 0, head.len()).is_some() && find(head, b"<game id=\"X4\"", 0, head.len()).is_some()
}

#[derive(Clone, Debug)]
struct Lite {
    raw: Vec<u8>,
    /// The number spans, by leaf.
    spans: Vec<(usize, usize)>,
}

impl Backend for Lite {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        for (leaf, v) in changes {
            let n = v.as_i64().ok_or("credits are a whole number")?;
            let (s, e) = self.spans[*leaf];
            p.add(s, e, n.to_string().into_bytes());
        }
        p.apply(&self.raw)
    }

    fn check(&self, _leaf: usize, v: &Value) -> Result<(), String> {
        match v.as_i64() {
            Some(n) if (0..=MAX_CREDITS).contains(&n) => Ok(()),
            _ => Err(format!("credits go from 0 to {MAX_CREDITS}")),
        }
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

pub fn parse(text: &str) -> Result<TreeDoc, String> {
    if !looks(text) {
        return Err("not an X4: Foundations save".into());
    }
    let b = text.as_bytes();
    let bad = || "unexpected X4: Foundations save layout".to_string();
    let info = find(b, b"<info>", 0, 4096).ok_or_else(bad)?;
    let info_end = find(b, b"</info>", info, info + 65536).ok_or_else(bad)?;
    let tag = |name: &[u8]| find(b, name, info, info_end);
    let text_at = |(s, e): (usize, usize)| String::from_utf8_lossy(&b[s..e]).into_owned();
    let num_at = |(s, e): (usize, usize)| std::str::from_utf8(&b[s..e]).ok()?.parse::<i64>().ok();

    let mut spans = vec![];
    let mut editable = HashMap::new();
    let mut money = |at: (usize, usize), ptr: &str, spans: &mut Vec<(usize, usize)>| -> Option<Value> {
        let n = num_at(at)?;
        editable.insert(ptr.to_string(), spans.len());
        spans.push(at);
        Some(Value::from(n))
    };

    let player = tag(b"<player ").ok_or_else(bad)?;
    let mut info_v = Map::new();
    let mut player_v = Map::new();
    if let Some(a) = attr(b, player, "name") {
        player_v.insert("@name".into(), Value::from(text_at(a)));
    }
    let m = attr(b, player, "money").ok_or_else(bad)?;
    player_v.insert("@money".into(), money(m, "/savegame/info/player/@money", &mut spans).ok_or_else(bad)?);
    info_v.insert("player".into(), Value::Object(player_v));
    if let Some(a) = tag(b"<save ").and_then(|t| attr(b, t, "name")) {
        info_v.insert("save".into(), json!({ "@name": text_at(a) }));
    }
    let game = tag(b"<game ").ok_or_else(bad)?;
    let mut game_v = Map::new();
    game_v.insert("@build".into(), Value::from(text_at(attr(b, game, "build").ok_or_else(bad)?)));
    if let Some(a) = attr(b, game, "version") {
        game_v.insert("@version".into(), Value::from(text_at(a)));
    }
    info_v.insert("game".into(), Value::Object(game_v));

    let mut root = Map::new();
    root.insert("info".into(), Value::Object(info_v));
    // The player faction's account.
    let mut faction = Map::new();
    faction.insert("@id".into(), Value::from("player"));
    if let Some(f) = find(b, b"<faction id=\"player\">", info_end, b.len()) {
        let f_end = find(b, b"</faction>", f, b.len()).unwrap_or(b.len());
        if let Some(acc) = find(b, b"<account ", f, f_end) {
            if let Some(v) = attr(b, acc, "amount").and_then(|a| money(a, "/savegame/universe/factions/faction/account/@amount", &mut spans)) {
                faction.insert("account".into(), json!({ "@amount": v }));
            }
        }
    }
    root.insert("universe".into(), json!({ "factions": { "faction": Value::Object(faction) } }));
    // The money_player statistic.
    let key = b"<stat id=\"money_player\" ";
    if let Some(st) = find(b, key, info_end, b.len()) {
        if let Some(v) = attr(b, st, "value").and_then(|a| money(a, "/savegame/stats/stat/@value", &mut spans)) {
            root.insert("stats".into(), json!({ "stat": { "@id": "money_player", "@value": v } }));
        }
    }
    let view = json!({ "savegame": Value::Object(root) });
    let doc = TreeDoc::new(view, editable, "XML", Box::new(Lite { raw: b.to_vec(), spans }));
    Ok(doc.with_note(crate::i18n::tr("This save is too big to open whole with the memory free on this computer, so only the player's credits are read and edited; the rest of the file is kept exactly as it is.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<savegame>\n<info>\n<save name=\"Quick\" date=\"1\"/>\n<game id=\"X4\" version=\"120\" build=\"323307\"/>\n<player name=\"Pilot\" location=\"{1,2}\" money=\"1000\"/>\n</info>\n<universe>\n<factions>\n<faction id=\"argon\">\n<account id=\"[0x1]\" amount=\"5\"/>\n</faction>\n<faction id=\"player\">\n<relations/>\n<account id=\"[0x256]\" amount=\"1000\"/>\n</faction>\n</factions>\n</universe>\n<stats>\n<stat id=\"money_player\" value=\"1000\"/>\n</stats>\n</savegame>\n";

    #[test]
    fn credits_are_read_and_written_in_place() {
        assert!(looks(SAVE));
        let mut doc = parse(SAVE).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), SAVE.as_bytes());
        assert_eq!(doc.view.pointer("/savegame/universe/factions/faction/account/@amount").unwrap(), 1000);
        assert_eq!(doc.view.pointer("/savegame/info/player/@name").unwrap(), "Pilot");
        for p in ["/savegame/info/player/@money", "/savegame/universe/factions/faction/account/@amount", "/savegame/stats/stat/@value"] {
            doc.set(p, Value::from(123_456_789)).unwrap();
        }
        assert!(doc.set("/savegame/stats/stat/@value", Value::from(-1)).is_err());
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert_eq!(out, SAVE.replace("money=\"1000\"", "money=\"123456789\"").replace("amount=\"1000\"", "amount=\"123456789\"").replace("value=\"1000\"", "value=\"123456789\""));
        assert!(out.contains("amount=\"5\""), "another faction's account is left alone");
        assert!(!looks("<?xml version=\"1.0\"?>\n<savegame>\n<info>\n<game id=\"X3\"/>"));
        for n in 0..SAVE.len() {
            if SAVE.is_char_boundary(n) {
                let _ = parse(&SAVE[..n]);
            }
        }
    }
}
