//! Analyseur et modificateur XML non-destructif (Stardew Valley, Unity configs, mods).
//!
//! Extrait les balises feuilles et attributs en chemins hiérarchiques sans casser
//! l'indentation, les commentaires ni l'en-tête `<?xml ...?>` à l'écriture.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, Result};
use serde_json::Value;
use std::collections::HashMap;

pub fn is_xml(bytes: &[u8]) -> bool {
    let Ok(s) = std::str::from_utf8(bytes) else {
        return false;
    };
    let t = s.trim_start_matches('\u{feff}').trim();
    if !t.starts_with('<') || t.len() < 7 {
        return false;
    }
    if t.starts_with("<?xml") {
        return true;
    }
    // Vérifie qu'une balise ouvrante et fermante existent
    t.starts_with('<') && t.contains("</") && t.ends_with('>')
}

const MAX_XML_ENTRIES: usize = 60_000;

#[derive(Clone)]
struct XmlEntry {
    path: Vec<String>,
    /// Pour une balise feuille `<Tag>val</Tag>` ou un attribut `attr="val"` : `(start, end)` dans le texte original.
    span: (usize, usize),
    is_attr: Option<u8>,
    value: Value,
    kind: &'static str,
}

fn infer_value(raw: &str) -> (&'static str, Value) {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("true") {
        return ("boolean", Value::Bool(true));
    }
    if t.eq_ignore_ascii_case("false") {
        return ("boolean", Value::Bool(false));
    }
    if let Ok(i) = t.parse::<i64>() {
        return ("number", Value::Number(i.into()));
    }
    if let Ok(f) = t.parse::<f64>() {
        if let Some(n) = serde_json::Number::from_f64(f) {
            return ("number", Value::Number(n));
        }
    }
    ("string", Value::String(raw.to_string()))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn xml_escape_attr(s: &str, quote: u8) -> String {
    let base = xml_escape(s);
    if quote == b'\'' {
        base.replace('\'', "&apos;")
    } else {
        base.replace('"', "&quot;")
    }
}

/// Analyse les attributs d'une balise ouvrante en renvoyant `(nom, start_val, end_val, quote_char)`.
/// Les déclarations de namespace (`xmlns`, `xmlns:*`) sont ignorées pour éviter le bruit dans l'éditeur.
fn extract_attrs(text: &str, attrs_start: usize, attrs_end: usize) -> Vec<(String, usize, usize, u8)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = attrs_start;
    while i < attrs_end {
        while i < attrs_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= attrs_end || bytes[i] == b'/' {
            break;
        }
        let name_start = i;
        while i < attrs_end && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'/' {
            i += 1;
        }
        let name = text[name_start..i].trim();
        while i < attrs_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= attrs_end || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < attrs_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= attrs_end || (bytes[i] != b'"' && bytes[i] != b'\'') {
            continue;
        }
        let quote = bytes[i];
        i += 1;
        let val_start = i;
        while i < attrs_end && bytes[i] != quote {
            i += 1;
        }
        if i >= attrs_end {
            break;
        }
        let val_end = i;
        i += 1;
        if !name.is_empty() && name != "xmlns" && !name.starts_with("xmlns:") {
            out.push((name.to_string(), val_start, val_end, quote));
        }
    }
    out
}

fn scan_xml_entries(text: &str) -> Vec<XmlEntry> {
    let mut entries = Vec::new();
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    let mut stack: Vec<(String, String, usize)> = Vec::new();
    let mut sibling_counts: HashMap<String, usize> = HashMap::new();

    while pos < bytes.len() && entries.len() < MAX_XML_ENTRIES {
        let Some(lt_rel) = text[pos..].find('<') else { break };
        let lt = pos + lt_rel;
        let Some(gt_rel) = text[lt..].find('>') else { break };
        let gt = lt + gt_rel;
        let tag_body = text[lt + 1..gt].trim();

        if tag_body.starts_with("!--") {
            if let Some(end_cmt) = text[lt..].find("-->") {
                pos = lt + end_cmt + 3;
                continue;
            }
            break;
        }
        if tag_body.starts_with('?') || tag_body.starts_with('!') {
            pos = gt + 1;
            continue;
        }

        if let Some(closing) = tag_body.strip_prefix('/') {
            let close_name = closing.trim();
            if let Some((raw_open, _, inner_start)) = stack.last().cloned() {
                if raw_open == close_name {
                    let full_path: Vec<String> = stack.iter().map(|(_, seg, _)| seg.clone()).collect();
                    let inner = &text[inner_start..lt];
                    if !inner.contains('<') && !inner.trim().is_empty() && entries.len() < MAX_XML_ENTRIES {
                        let (kind, val) = infer_value(inner.trim());
                        entries.push(XmlEntry {
                            path: full_path,
                            span: (inner_start, lt),
                            is_attr: None,
                            value: val,
                            kind,
                        });
                    }
                    stack.pop();
                }
            }
            pos = gt + 1;
            continue;
        }

        let self_closing = tag_body.ends_with('/');
        let header = tag_body.trim_end_matches('/').trim();
        let tag_name = header
            .split(|c: char| c.is_whitespace())
            .next()
            .unwrap_or("")
            .to_string();

        if !tag_name.is_empty() {
            let parent_key = stack.iter().map(|(_, seg, _)| seg.as_str()).collect::<Vec<_>>().join("/");
            let sib_key = format!("{parent_key}/{tag_name}");
            let count = sibling_counts.entry(sib_key).or_insert(0);
            *count += 1;
            let seg = if *count > 1 {
                format!("{tag_name}#{count}")
            } else {
                tag_name.clone()
            };

            let name_pos = lt + 1 + text[lt + 1..gt].find(&tag_name).unwrap_or(0) + tag_name.len();
            let attrs_end = if self_closing { gt - 1 } else { gt };
            if name_pos < attrs_end {
                let attrs = extract_attrs(text, name_pos, attrs_end);
                if !attrs.is_empty() {
                    let mut base_path: Vec<String> = stack.iter().map(|(_, s, _)| s.clone()).collect();
                    base_path.push(seg.clone());
                    for (aname, vs, ve, quote) in attrs {
                        if entries.len() >= MAX_XML_ENTRIES {
                            break;
                        }
                        let mut apath = base_path.clone();
                        apath.push(format!("@{aname}"));
                        let (kind, val) = infer_value(text[vs..ve].trim());
                        entries.push(XmlEntry {
                            path: apath,
                            span: (vs, ve),
                            is_attr: Some(quote),
                            value: val,
                            kind,
                        });
                    }
                }
            }

            if !self_closing {
                stack.push((tag_name, seg, gt + 1));
            }
        }
        pos = gt + 1;
    }
    entries
}

pub fn fields_from_xml(text: &str) -> Vec<Field> {
    scan_xml_entries(text)
        .into_iter()
        .map(|e| Field {
            path: e.path,
            kind: e.kind.to_string(),
            value: e.value,
        })
        .collect()
}

pub fn patch_xml(text: &str, changes: &[FieldChange]) -> Result<String> {
    let entries = scan_xml_entries(text);
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();

    for ch in changes {
        let Some(entry) = entries.iter().find(|e| e.path == ch.path) else {
            return msg(format!("Champ XML introuvable : {}", ch.path.join(" › ")));
        };
        let encoded = match &ch.value {
            Value::String(s) => match entry.is_attr {
                Some(q) => xml_escape_attr(s, q),
                None => xml_escape(s),
            },
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Null => String::new(),
            _ => return msg("Valeur non supportée pour XML."),
        };
        replacements.push((entry.span.0, entry.span.1, encoded));
    }

    // Remplace de la fin vers le début pour ne pas décaler les offsets précédents
    replacements.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = text.to_string();
    for (start, end, val) in replacements {
        out.replace_range(start..end, &val);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_modify_xml() {
        let sample = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Save>\n  <Player>\n    <Name>Aria</Name>\n    <Gold>500</Gold>\n    <Hardcore>false</Hardcore>\n  </Player>\n</Save>\n";
        assert!(is_xml(sample.as_bytes()));
        let fields = fields_from_xml(sample);
        assert_eq!(fields.len(), 3);
        assert_eq!(fields[1].path, vec!["Save", "Player", "Gold"]);
        assert_eq!(fields[1].value, Value::Number(500.into()));

        let patched = patch_xml(
            sample,
            &[
                FieldChange {
                    path: vec!["Save".into(), "Player".into(), "Gold".into()],
                    value: Value::Number(99999.into()),
                },
                FieldChange {
                    path: vec!["Save".into(), "Player".into(), "Hardcore".into()],
                    value: Value::Bool(true),
                },
            ],
        )
        .unwrap();
        assert!(patched.contains("<Gold>99999</Gold>"));
        assert!(patched.contains("<Hardcore>true</Hardcore>"));
        assert!(patched.contains("<?xml version=\"1.0\" encoding=\"utf-8\"?>"));
    }

    #[test]
    fn xml_conteneurs_repetes_et_attributs() {
        let sample = "<?xml version=\"1.0\"?>\r\n<LevelData xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" cityId=\"150921582\">\r\n  <cash>89838</cash>\r\n  <squads>\r\n    <PoliceSquad><squadNo>1</squadNo><members><TeamMember><experience>4000</experience></TeamMember><TeamMember><experience>2500</experience></TeamMember></members></PoliceSquad>\r\n    <PoliceSquad><squadNo>2</squadNo></PoliceSquad>\r\n  </squads>\r\n</LevelData>\r\n";
        let fields = fields_from_xml(sample);
        assert!(fields.iter().any(|f| f.path == ["LevelData", "@cityId"] && f.value == 150921582));
        assert!(fields.iter().any(|f| f.path == ["LevelData", "cash"] && f.value == 89838));
        assert!(fields.iter().any(|f| f.path == ["LevelData", "squads", "PoliceSquad", "members", "TeamMember#2", "experience"] && f.value == 2500));
        assert!(fields.iter().any(|f| f.path == ["LevelData", "squads", "PoliceSquad#2", "squadNo"] && f.value == 2));

        let patched = patch_xml(
            sample,
            &[
                FieldChange { path: vec!["LevelData".into(), "cash".into()], value: Value::Number(999_999.into()) },
                FieldChange { path: vec!["LevelData".into(), "squads".into(), "PoliceSquad".into(), "members".into(), "TeamMember#2".into(), "experience".into()], value: Value::Number(9000.into()) },
            ],
        ).unwrap();
        assert!(patched.contains("<cash>999999</cash>"));
        assert!(patched.contains("<experience>4000</experience>"));
        assert!(patched.contains("<experience>9000</experience>"));
    }

    #[test]
    fn parse_real_911_operator_if_exists() {
        let Some(local_low) = dirs::data_local_dir().and_then(|p| p.parent().map(|pp| pp.join("LocalLow"))) else {
            return;
        };
        let root = local_low.join("JutsuGames").join("911 Operator");
        if !root.is_dir() {
            return;
        }
        let files = crate::editor::list_editable_files(&root.to_string_lossy()).unwrap();
        assert!(files.iter().any(|f| f.relative.starts_with("Career/") && f.relative.ends_with(".xml")));
        assert!(files.iter().any(|f| f.relative.starts_with("Stories/") && f.relative.ends_with(".xml")));

        let career_xml = root.join("Career").join("150921582.xml");
        if career_xml.is_file() {
            let txt = std::fs::read_to_string(&career_xml).unwrap();
            let fields = fields_from_xml(&txt);
            assert!(fields.iter().any(|f| f.path == ["LevelData", "cash"]));
            assert!(fields.iter().any(|f| f.path == ["LevelData", "baseIncome"]));
        }
    }
}
