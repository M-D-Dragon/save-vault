//! Lists of an XML save whose entries can be added and removed, shown as on/off values.
//!
//! Stardew Valley keeps the professions, the known recipes and the mail flags as lists in the
//! XML. Each entry of a known list (and each one already in the file) becomes a true/false value
//! under `Unlocks`; setting it adds or removes that element, and everything else in the file
//! stays byte for byte as it was.

use super::{Builder, Elem, Leaf};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// `<int>5</int>`
    Int,
    /// `<string>name</string>`
    Text,
    /// `<item><key><string>name</string></key><value><int>0</int></value></item>`
    Recipe,
    /// `<item><key><string>or <int>id</key><value>one (or a pair of) int(s)</value></item>`
    Entry(Val),
}

/// What a new `Kind::Entry` carries as its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Val {
    /// `<int>1</int>`: seen once.
    One,
    /// `<ArrayOfInt><int>1</int><int>1</int></ArrayOfInt>`: caught or found once, with a size.
    Pair,
}

/// One list: where it lives, what its entries look like and the entries worth offering.
pub(super) struct Spec {
    /// Name under `Unlocks`.
    pub view: &'static str,
    /// Element names from the root.
    pub path: &'static [&'static str],
    pub kind: Kind,
    /// Ids are written with the `(O)` prefix of newer saves where the file's keys are text.
    pub qualified: bool,
}

/// A list element in the file and the entries it holds.
#[derive(Clone, Debug)]
pub(super) struct Container {
    pub name: String,
    /// `<name />`: written out in full when something is added.
    pub self_closing: bool,
    pub tag: (usize, usize),
    /// Where new entries go: after the last one, or at the start of the content.
    pub insert_at: usize,
    pub kind: Kind,
    /// Tag of the key of an `Entry` or `Recipe` (`string` or `int`).
    pub key_tag: &'static str,
    pub indent: String,
    pub unit: String,
    pub nl: &'static str,
    pub members: Vec<usize>,
}

impl Container {
    fn element(&self, key: &str, depth: &str) -> String {
        let (nl, u) = (self.nl, self.unit.as_str());
        let esc = |s: &str| super::escape(s, None);
        match self.kind {
            Kind::Int => format!("<int>{key}</int>"),
            Kind::Text => format!("<string>{}</string>", esc(key)),
            Kind::Recipe => self.item(key, depth, "<int>0</int>".to_string()),
            Kind::Entry(Val::One) => self.item(key, depth, "<int>1</int>".to_string()),
            Kind::Entry(Val::Pair) => {
                let (d3, d4) = (format!("{depth}{u}{u}"), format!("{depth}{u}{u}{u}"));
                self.item(key, depth, format!("<ArrayOfInt>{nl}{d4}<int>1</int>{nl}{d4}<int>1</int>{nl}{d3}</ArrayOfInt>"))
            }
        }
    }

    /// An `<item>` with a key and the given value element.
    fn item(&self, key: &str, depth: &str, value: String) -> String {
        let (nl, u, kt) = (self.nl, self.unit.as_str(), self.key_tag);
        format!("<item>{nl}{depth}{u}<key>{nl}{depth}{u}{u}<{kt}>{}</{kt}>{nl}{depth}{u}</key>{nl}{depth}{u}<value>{nl}{depth}{u}{u}{value}{nl}{depth}{u}</value>{nl}{depth}</item>", super::escape(key, None))
    }

    /// The text to put in place of the element for each entry added, and the span to cut out for each removed.
    pub fn patch(&self, raw: &[u8], added: &[&str], removed: &[(usize, usize)]) -> Vec<(usize, usize, Vec<u8>)> {
        let mut out = vec![];
        for &(s, e) in removed {
            // Take the line break and indentation before the element with it.
            let mut from = s;
            while from > 0 && matches!(raw[from - 1], b' ' | b'\t') {
                from -= 1;
            }
            if from > 0 && raw[from - 1] == b'\n' {
                from -= 1;
                if from > 0 && raw[from - 1] == b'\r' {
                    from -= 1;
                }
            } else {
                from = s;
            }
            out.push((from, e, vec![]));
        }
        if !added.is_empty() {
            let depth = format!("{}{}", self.indent, self.unit);
            let items: String = added.iter().map(|k| format!("{}{depth}{}", self.nl, self.element(k, &depth))).collect();
            if self.self_closing {
                out.push((self.tag.0, self.tag.1, format!("<{}>{items}{}{}</{}>", self.name, self.nl, self.indent, self.name).into_bytes()));
            } else {
                out.push((self.insert_at, self.insert_at, items.into_bytes()));
            }
        }
        out
    }
}

fn find<'a>(e: &'a Elem, path: &[&str]) -> Option<&'a Elem> {
    match path.split_first() {
        None => Some(e),
        Some((n, rest)) => e.children.iter().find(|c| &c.name == n).and_then(|c| find(c, rest)),
    }
}

fn text_of(e: &Elem) -> Option<String> {
    match e.texts.as_slice() {
        [(_, _, _, Some(t))] => Some(t.trim().to_string()),
        _ => None,
    }
}

/// The key an existing entry stands for.
fn key_of(kind: Kind, e: &Elem) -> Option<String> {
    match kind {
        Kind::Int if e.name == "int" => text_of(e),
        Kind::Text if e.name == "string" => text_of(e),
        Kind::Recipe if e.name == "item" => e.children.iter().find(|c| c.name == "key")?.children.iter().find(|c| c.name == "string").and_then(text_of),
        Kind::Entry(_) if e.name == "item" => e.children.iter().find(|c| c.name == "key")?.children.iter().find(|c| c.name == "string" || c.name == "int").and_then(text_of),
        _ => None,
    }
}

/// The whitespace at the start of the line that `at` is on, when only whitespace precedes it.
fn line_indent(raw: &[u8], at: usize) -> Option<String> {
    let mut from = at;
    while from > 0 && matches!(raw[from - 1], b' ' | b'\t') {
        from -= 1;
    }
    (from > 0 && raw[from - 1] == b'\n').then(|| String::from_utf8_lossy(&raw[from..at]).into_owned())
}

const SPECS: &[Spec] = &[
    Spec { view: "professions", path: &["player", "professions"], kind: Kind::Int, qualified: false },
    Spec { view: "cooking", path: &["player", "cookingRecipes"], kind: Kind::Recipe, qualified: false },
    Spec { view: "crafting", path: &["player", "craftingRecipes"], kind: Kind::Recipe, qualified: false },
    Spec { view: "mail", path: &["player", "mailReceived"], kind: Kind::Text, qualified: false },
    Spec { view: "fish", path: &["player", "fishCaught"], kind: Kind::Entry(Val::Pair), qualified: true },
    Spec { view: "minerals", path: &["player", "mineralsFound"], kind: Kind::Entry(Val::One), qualified: false },
    Spec { view: "artifacts", path: &["player", "archaeologyFound"], kind: Kind::Entry(Val::Pair), qualified: false },
];

/// Adds the `Unlocks` lists of a Stardew Valley save. `offered` gives, per list name, the entries
/// to offer besides those in the file.
pub(super) fn add(b: &mut Builder, root: &Elem, raw: &[u8], offered: &dyn Fn(&str) -> Vec<String>, map: &mut Map<String, Value>) -> Vec<Container> {
    let nl = if raw.windows(2).any(|w| w == b"\r\n") { "\r\n" } else { "\n" };
    let mut unit = String::from("  ");
    if let (Some(ind), Some(first)) = (line_indent(raw, root.tag_start), root.children.first()) {
        if let Some(c) = line_indent(raw, first.tag_start) {
            if let Some(u) = c.strip_prefix(&ind).filter(|u| !u.is_empty()) {
                unit = u.to_string();
            }
        }
    }
    let mut unlocks = Map::new();
    let mut containers = vec![];
    for spec in SPECS {
        let Some(e) = find(root, spec.path) else { continue };
        if !e.attrs.is_empty() || !(e.self_closing || e.texts.iter().all(|t| t.3.as_deref().is_some_and(|s| s.trim().is_empty()))) {
            continue;
        }
        let pretty = line_indent(raw, e.tag_start);
        let ci = containers.len();
        let insert_at = e.children.last().map_or(e.content_start, |c| c.tag_end);
        // Newer saves (1.6) key these lists by text, older ones by number; follow what the list already uses.
        let key_tag = match e.children.iter().find_map(|i| i.children.iter().find(|c| c.name == "key")).and_then(|k| k.children.first()) {
            Some(k) if k.name == "int" => "int",
            Some(_) => "string",
            None if find(root, &["gameVersion"]).and_then(text_of).is_some_and(|v| v.starts_with("1.6")) => "string",
            None if matches!(spec.kind, Kind::Recipe) => "string",
            None => "int",
        };
        let mut c = Container {
            name: e.name.clone(),
            key_tag,
            self_closing: e.self_closing,
            tag: (e.tag_start, e.tag_end),
            insert_at,
            kind: spec.kind,
            indent: pretty.clone().unwrap_or_default(),
            unit: if pretty.is_some() { unit.clone() } else { String::new() },
            nl: if pretty.is_some() { nl } else { "" },
            members: vec![],
        };
        // Existing entries first, in file order, then the ones on offer that the file lacks.
        let mut keys: Vec<(String, Vec<(usize, usize)>)> = vec![];
        for ch in &e.children {
            let Some(k) = key_of(spec.kind, ch) else { continue };
            match keys.iter_mut().find(|(n, _)| *n == k) {
                Some((_, spans)) => spans.push((ch.tag_start, ch.tag_end)),
                None => keys.push((k, vec![(ch.tag_start, ch.tag_end)])),
            }
        }
        for k in offered(spec.view) {
            let k = if spec.qualified && key_tag == "string" { format!("(O){k}") } else { k };
            if !keys.iter().any(|(n, _)| *n == k) {
                keys.push((k, vec![]));
            }
        }
        let mut list = Map::new();
        for (k, spans) in keys {
            let present = !spans.is_empty();
            let ptr = crate::tree::child(&crate::tree::child(&crate::tree::child("", "Unlocks"), spec.view), &k);
            let id = b.leaves.len();
            b.leaves.push(Leaf::Member { container: ci, key: k.clone(), spans });
            b.editable.insert(ptr, id);
            c.members.push(id);
            list.insert(k, Value::Bool(present));
        }
        unlocks.insert(spec.view.to_string(), Value::Object(list));
        containers.push(c);
    }
    if !unlocks.is_empty() {
        map.insert("Unlocks".into(), Value::Object(unlocks));
    }
    containers
}

#[cfg(test)]
mod tests {
    use crate::fmt::xml::parse;
    use serde_json::Value;

    const SAVE: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<SaveGame>\r\n  <player>\r\n    <name>A</name>\r\n    <professions>\r\n      <int>1</int>\r\n      <int>4</int>\r\n    </professions>\r\n    <cookingRecipes>\r\n      <item>\r\n        <key>\r\n          <string>Fried Egg</string>\r\n        </key>\r\n        <value>\r\n          <int>0</int>\r\n        </value>\r\n      </item>\r\n    </cookingRecipes>\r\n    <craftingRecipes />\r\n    <mailReceived>\r\n      <string>ccPantry</string>\r\n      <string>x &amp; y</string>\r\n    </mailReceived>\r\n    <farmName>F</farmName>\r\n  </player>\r\n</SaveGame>\r\n";

    fn set(doc: &mut crate::tree::TreeDoc, p: &str, v: bool) {
        doc.set(p, Value::Bool(v)).unwrap().expect("exists");
    }

    #[test]
    fn untouched_is_identical_and_lists_are_read() {
        let doc = parse(SAVE).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), SAVE.as_bytes());
        assert_eq!(doc.view.pointer("/Unlocks/professions/1"), Some(&Value::Bool(true)));
        assert_eq!(doc.view.pointer("/Unlocks/professions/0"), Some(&Value::Bool(false)));
        assert_eq!(doc.view.pointer("/Unlocks/mail/x & y"), Some(&Value::Bool(true)));
        assert_eq!(doc.view.pointer("/Unlocks/cooking/Fried Egg"), Some(&Value::Bool(true)));
        assert_eq!(doc.view.pointer("/Unlocks/crafting/Chest"), Some(&Value::Bool(false)));
    }

    #[test]
    fn adds_and_removes_entries_and_nothing_else() {
        let mut doc = parse(SAVE).unwrap();
        set(&mut doc, "/Unlocks/professions/5", true);
        set(&mut doc, "/Unlocks/professions/1", false);
        set(&mut doc, "/Unlocks/cooking/Salad", true);
        set(&mut doc, "/Unlocks/crafting/Chest", true);
        set(&mut doc, "/Unlocks/crafting/Gate", true);
        set(&mut doc, "/Unlocks/mail/ccPantry", false);
        set(&mut doc, "/Unlocks/mail/ccVault", true);
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        let expected = SAVE
            .replace("      <int>1</int>\r\n      <int>4</int>\r\n", "      <int>4</int>\r\n      <int>5</int>\r\n")
            .replace("      </item>\r\n    </cookingRecipes>", "      </item>\r\n      <item>\r\n        <key>\r\n          <string>Salad</string>\r\n        </key>\r\n        <value>\r\n          <int>0</int>\r\n        </value>\r\n      </item>\r\n    </cookingRecipes>")
            .replace("<craftingRecipes />", "<craftingRecipes>\r\n      <item>\r\n        <key>\r\n          <string>Gate</string>\r\n        </key>\r\n        <value>\r\n          <int>0</int>\r\n        </value>\r\n      </item>\r\n      <item>\r\n        <key>\r\n          <string>Chest</string>\r\n        </key>\r\n        <value>\r\n          <int>0</int>\r\n        </value>\r\n      </item>\r\n    </craftingRecipes>")
            .replace("      <string>ccPantry</string>\r\n      <string>x &amp; y</string>\r\n", "      <string>x &amp; y</string>\r\n      <string>ccVault</string>\r\n");
        // Order of entries added together follows the lists' own order; compare as sets of lines for crafting.
        let norm = |s: &str| {
            let mut v: Vec<&str> = s.split("\r\n").collect();
            v.sort();
            v.join("\n")
        };
        assert_eq!(norm(&out), norm(&expected), "{out}");
        let again = parse(&out).unwrap();
        for (p, v) in [("professions/5", true), ("professions/1", false), ("professions/4", true), ("cooking/Salad", true), ("crafting/Gate", true), ("crafting/Chest", true), ("mail/ccPantry", false), ("mail/ccVault", true), ("mail/x & y", true)] {
            assert_eq!(again.view.pointer(&format!("/Unlocks/{p}")), Some(&Value::Bool(v)), "{p}");
        }
        // Reading it back and saving again changes nothing.
        assert_eq!(again.to_bytes().unwrap(), out.as_bytes());
    }

    #[test]
    fn removing_every_entry_and_editing_a_removed_one() {
        let mut doc = parse(SAVE).unwrap();
        set(&mut doc, "/Unlocks/mail/ccPantry", false);
        set(&mut doc, "/Unlocks/mail/x & y", false);
        // An ordinary edit inside an entry that is removed goes with it.
        doc.set("/SaveGame/player/mailReceived/string/0", Value::from("zzz")).unwrap();
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains("<mailReceived>\r\n    </mailReceived>"), "{out}");
        assert!(parse(&out).is_ok());
    }

    #[test]
    fn compact_files_get_compact_entries() {
        let xml = "<SaveGame><player><professions /><farmName>F</farmName></player></SaveGame>";
        let mut doc = parse(xml).unwrap();
        set(&mut doc, "/Unlocks/professions/3", true);
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert_eq!(out, "<SaveGame><player><professions><int>3</int></professions><farmName>F</farmName></player></SaveGame>");
    }

    #[test]
    fn real_save_round_trips() {
        let Ok(text) = std::fs::read_to_string(std::env::var("SDV_SAMPLE").unwrap_or_default()) else { return };
        let text = text.trim_start_matches('\u{feff}').to_string();
        let mut doc = parse(&text).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), text.as_bytes());
        set(&mut doc, "/Unlocks/professions/0", true);
        set(&mut doc, "/Unlocks/cooking/Pizza", true);
        set(&mut doc, "/Unlocks/mail/ccVault", true);
        for list in ["fish", "minerals", "artifacts"] {
            if let Some(Value::Object(m)) = doc.view.pointer(&format!("/Unlocks/{list}")).cloned() {
                for (k, v) in m {
                    if v == Value::Bool(false) {
                        set(&mut doc, &format!("/Unlocks/{list}/{k}"), true);
                    }
                }
            }
        }
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        let again = parse(&out).unwrap();
        assert!(doc.agrees_with(&again));
        assert_eq!(again.view.pointer("/Unlocks/professions/0"), Some(&Value::Bool(true)));
        assert_eq!(again.view.pointer("/Unlocks/cooking/Pizza"), Some(&Value::Bool(true)));
        assert_eq!(again.view.pointer("/Unlocks/mail/ccVault"), Some(&Value::Bool(true)));
        assert_eq!(again.to_bytes().unwrap(), out.as_bytes());
        // Only the three insertions differ.
        assert!(out.len() > text.len() && out.len() < text.len() + 60_000);
    }

    #[test]
    fn collections_new_style_and_old_style_keys() {
        // 1.6: text keys, fish qualified with (O), values on their own lines.
        let new = "<SaveGame>\n  <gameVersion>1.6.8</gameVersion>\n  <player>\n    <fishCaught>\n      <item>\n        <key>\n          <string>(O)131</string>\n        </key>\n        <value>\n          <ArrayOfInt>\n            <int>2</int>\n            <int>9</int>\n          </ArrayOfInt>\n        </value>\n      </item>\n    </fishCaught>\n    <mineralsFound />\n    <archaeologyFound />\n    <farmName>F</farmName>\n  </player>\n</SaveGame>\n";
        let mut doc = parse(new).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), new.as_bytes());
        assert_eq!(doc.view.pointer("/Unlocks/fish/(O)131"), Some(&Value::Bool(true)));
        assert_eq!(doc.view.pointer("/Unlocks/fish/(O)128"), Some(&Value::Bool(false)));
        assert_eq!(doc.view.pointer("/Unlocks/minerals/80"), Some(&Value::Bool(false)));
        set(&mut doc, "/Unlocks/fish/(O)128", true);
        set(&mut doc, "/Unlocks/minerals/80", true);
        set(&mut doc, "/Unlocks/artifacts/102", true);
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert!(out.contains("<string>(O)128</string>") && out.contains("<string>80</string>") && out.contains("<string>102</string>"), "{out}");
        let again = parse(&out).unwrap();
        for p in ["fish/(O)131", "fish/(O)128", "minerals/80", "artifacts/102"] {
            assert_eq!(again.view.pointer(&format!("/Unlocks/{p}")), Some(&Value::Bool(true)), "{p}");
        }
        assert_eq!(again.to_bytes().unwrap(), out.as_bytes());
        assert!(doc.reshaped() && doc.agrees_with(&again));
        // Older compact save: number keys, plain ids.
        let old = "<SaveGame><player><fishCaught /><mineralsFound><item><key><int>86</int></key><value><int>3</int></value></item></mineralsFound><farmName>F</farmName></player></SaveGame>";
        let mut doc = parse(old).unwrap();
        assert_eq!(doc.view.pointer("/Unlocks/minerals/86"), Some(&Value::Bool(true)));
        set(&mut doc, "/Unlocks/fish/128", true);
        set(&mut doc, "/Unlocks/minerals/86", false);
        let out = String::from_utf8(doc.to_bytes().unwrap()).unwrap();
        assert_eq!(out, "<SaveGame><player><fishCaught><item><key><int>128</int></key><value><ArrayOfInt><int>1</int><int>1</int></ArrayOfInt></value></item></fishCaught><mineralsFound></mineralsFound><farmName>F</farmName></player></SaveGame>");
    }

    /// The save is checked by reading the file back; list changes must pass that check.
    #[test]
    fn list_changes_read_back_as_edited() {
        let cases: [(&str, &[(&str, bool)]); 4] = [
            ("<SaveGame><player><professions /><farmName>F</farmName></player></SaveGame>", &[("professions/0", true)]),
            ("<SaveGame><player><professions><int>0</int></professions><farmName>F</farmName></player></SaveGame>", &[("professions/3", true)]),
            ("<SaveGame><player><mailReceived><string>a</string><string>b</string><string>c</string></mailReceived><farmName>F</farmName></player></SaveGame>", &[("mail/a", false)]),
            ("<SaveGame><player><mailReceived><string>a</string><string>b</string></mailReceived><farmName>F</farmName></player></SaveGame>", &[("mail/a", false), ("mail/b", false)]),
        ];
        for (xml, edits) in cases {
            let mut doc = parse(xml).unwrap();
            for (p, v) in edits {
                set(&mut doc, &format!("/Unlocks/{p}"), *v);
            }
            let out = doc.to_bytes().unwrap();
            let again = parse(std::str::from_utf8(&out).unwrap()).unwrap();
            assert!(doc.reshaped() && doc.agrees_with(&again), "{xml}");
        }
    }
}
