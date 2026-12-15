//! Stardew Valley: `SaveGameInfo`, the summary the Load menu shows, sits beside the save and
//! repeats a few of the player's values. It is rewritten after a save so the menu agrees.

use std::ops::Range;
use std::path::{Path, PathBuf};

/// The player values the summary repeats (the same element names as in the save).
const MIRRORED: [&str; 14] = [
    "name", "farmName", "favoriteThing", "money", "totalMoneyEarned", "millisecondsPlayed", "qiGems", "farmingLevel", "miningLevel", "foragingLevel", "fishingLevel",
    "combatLevel", "luckLevel", "deepestMineLevel",
];

/// Text-only children of the element at `depth` whose name is `parent` (the root is depth 0),
/// as (name, text range). Elements with children, attributes that matter or CDATA are skipped.
fn scalars(text: &str, depth: usize, parent: &str) -> Vec<(String, Range<usize>)> {
    let mut stack: Vec<(String, usize, bool)> = vec![]; // (name, text start, has child element)
    let mut out = vec![];
    let mut i = 0;
    while let Some(off) = text[i..].find('<') {
        let lt = i + off;
        let rest = &text[lt..];
        if rest.starts_with("<?") || rest.starts_with("<!--") || rest.starts_with("<![CDATA[") {
            let end = if rest.starts_with("<?") { "?>" } else if rest.starts_with("<!--") { "-->" } else { "]]>" };
            let Some(e) = rest.find(end) else { return out };
            if rest.starts_with("<![CDATA[") {
                if let Some(top) = stack.last_mut() {
                    top.2 = true;
                }
            }
            i = lt + e + end.len();
            continue;
        }
        let Some(gt) = rest.find('>') else { return out };
        let inner = &rest[1..gt];
        i = lt + gt + 1;
        if let Some(name) = inner.strip_prefix('/') {
            let Some((open, start, child)) = stack.pop() else { return out };
            if open != name.trim() {
                return out;
            }
            if !child && stack.len() == depth + 1 && stack.get(depth).is_some_and(|p| p.0 == parent) {
                out.push((open, start..lt));
            }
        } else {
            if let Some(top) = stack.last_mut() {
                top.2 = true;
            }
            let name: String = inner.chars().take_while(|c| !c.is_whitespace() && *c != '/').collect();
            if !inner.ends_with('/') {
                stack.push((name, i, false));
            }
        }
    }
    out
}

/// After a farm save is written: the summary beside it gets the same name, money and the like.
pub fn companions(path: &Path, bytes: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
    let (Some(name), Some(dir)) = (path.file_name().and_then(|n| n.to_str()), path.parent()) else { return vec![] };
    if dir.file_name().and_then(|n| n.to_str()) != Some(name) {
        return vec![];
    }
    let info = dir.join("SaveGameInfo");
    let (Ok(main), Ok(old)) = (std::str::from_utf8(bytes), std::fs::read(&info)) else { return vec![] };
    let Ok(old) = String::from_utf8(old) else { return vec![] };
    if !main.contains("<SaveGame") || !old.contains("<Farmer") {
        return vec![];
    }
    let mine = scalars(main, 1, "player");
    let theirs = scalars(&old, 0, "Farmer");
    let mut new = old.clone();
    // Back to front, so the ranges still fit as earlier values change length.
    let mut edits: Vec<(Range<usize>, &str)> = vec![];
    for (key, range) in &theirs {
        if !MIRRORED.contains(&key.as_str()) {
            continue;
        }
        if let Some((_, from)) = mine.iter().find(|(k, _)| k == key) {
            if main[from.clone()] != old[range.clone()] {
                edits.push((range.clone(), &main[from.clone()]));
            }
        }
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
    for (range, text) in edits {
        new.replace_range(range, text);
    }
    if new == old {
        return vec![];
    }
    vec![(info, new.into_bytes())]
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "<?xml version=\"1.0\"?>\n<SaveGame>\n  <player>\n    <name>Test</name>\n    <money>999999</money>\n    <items><Item><money>1</money></Item></items>\n    <farmName>Lantern</farmName>\n  </player>\n  <money>5</money>\n</SaveGame>";
    const INFO: &str = "<?xml version=\"1.0\"?>\n<Farmer>\n  <name>Test</name>\n  <money>500</money>\n  <farmName>Lantern</farmName>\n  <other>keep</other>\n</Farmer>";

    #[test]
    fn summary_follows_the_save() {
        let d = std::env::temp_dir().join(format!("sdv_info_{}", std::process::id())).join("Lantern_1");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SaveGameInfo"), INFO).unwrap();
        let c = companions(&d.join("Lantern_1"), MAIN.as_bytes());
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
        assert_eq!(c.len(), 1);
        let text = String::from_utf8(c[0].1.clone()).unwrap();
        assert_eq!(text, INFO.replace("<money>500", "<money>999999"));
    }

    #[test]
    fn other_files_are_left_alone() {
        let d = std::env::temp_dir().join(format!("sdv_info2_{}", std::process::id())).join("Lantern_1");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SaveGameInfo"), INFO).unwrap();
        let c = companions(&d.join("Lantern_1_old"), MAIN.as_bytes());
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
        assert!(c.is_empty());
    }
}
