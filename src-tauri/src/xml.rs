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

#[derive(Clone)]
struct XmlEntry {
    path: Vec<String>,
    /// Pour une balise feuille `<Tag>val</Tag>` : (start_inner, end_inner) dans le texte original.
    span: (usize, usize),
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

fn scan_xml_entries(text: &str) -> Vec<XmlEntry> {
    let mut entries = Vec::new();
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut sibling_counts: HashMap<String, usize> = HashMap::new();

    while pos < bytes.len() {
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
            if let Some((open_name, inner_start)) = stack.last().cloned() {
                if open_name == close_name {
                    let mut full_path: Vec<String> = stack.iter().map(|(n, _)| n.clone()).collect();
                    // Ne garder que les balises feuilles (sans balises enfants à l'intérieur)
                    let inner = &text[inner_start..lt];
                    if !inner.contains('<') && !inner.trim().is_empty() {
                        let parent_key = full_path[..full_path.len() - 1].join("/");
                        let key = format!("{parent_key}/{open_name}");
                        let c = sibling_counts.entry(key).or_insert(0);
                        *c += 1;
                        if *c > 1 {
                            if let Some(last) = full_path.last_mut() {
                                *last = format!("{last}#{c}");
                            }
                        }
                        let (kind, val) = infer_value(inner.trim());
                        entries.push(XmlEntry {
                            path: full_path,
                            span: (inner_start, lt),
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

        if !tag_name.is_empty() && !self_closing {
            stack.push((tag_name, gt + 1));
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
            Value::String(s) => xml_escape(s),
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
}
