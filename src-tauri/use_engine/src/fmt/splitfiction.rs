//! Split Fiction `SaveData.Split`: a JSON object whose every value is a string, written with tabs
//! and (on Windows) CRLF line ends. Flags are the text `true` or `True`, counters are numbers in
//! quotes. They are shown as real booleans and numbers while editing and written back as the
//! same kind of text, in the same layout, so a save nobody edited is byte for byte the same.

use serde_json::{Map, Value};

/// How the file was laid out (everything the data itself doesn't say).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The line end used between entries.
    pub nl: String,
    /// What follows the closing brace (a line end, or nothing).
    pub tail: String,
    /// Keys whose flag is written `True`/`False` rather than `true`/`false`.
    pub capital: Vec<String>,
}

fn plain_number(s: &str) -> bool {
    let (int, frac) = s.strip_prefix('-').unwrap_or(s).split_once('.').map_or((s.strip_prefix('-').unwrap_or(s), None), |(a, b)| (a, Some(b)));
    let digits = |t: &str| !t.is_empty() && t.len() < 19 && t.bytes().all(|b| b.is_ascii_digit());
    digits(int) && (int == "0" || !int.starts_with('0')) && frac.map_or(true, digits)
}

fn render(map: &Map<String, Value>, l: &Layout) -> Option<String> {
    if map.is_empty() {
        return None;
    }
    let mut parts = Vec::with_capacity(map.len());
    for (k, v) in map {
        let text = match v {
            Value::Bool(b) => {
                let word = match (*b, l.capital.iter().any(|c| c == k)) {
                    (true, false) => "true",
                    (false, false) => "false",
                    (true, true) => "True",
                    (false, true) => "False",
                };
                format!("\"{word}\"")
            }
            Value::Number(n) => format!("\"{n}\""),
            Value::String(s) => serde_json::to_string(s).ok()?,
            _ => return None,
        };
        parts.push(format!("\t{}: {}", serde_json::to_string(k).ok()?, text));
    }
    Some(format!("{{{nl}{}{nl}}}{}", parts.join(&format!(",{}", l.nl)), l.tail, nl = l.nl))
}

/// The typed object and its layout, when `data` is a Split Fiction save in the game's own layout.
pub fn open(data: &[u8]) -> Option<(Vec<u8>, Layout)> {
    let text = std::str::from_utf8(data).ok()?;
    if !text.starts_with('{') || data.len() > 1 << 20 {
        return None;
    }
    let raw: Map<String, Value> = serde_json::from_str(text).ok()?;
    if !raw.contains_key("EULA_Accepted") || !raw.contains_key("FurthestUnlockedChapter") || !raw.values().all(Value::is_string) {
        return None;
    }
    let end = text.rfind('}')?;
    let layout = Layout { nl: if text.contains("\r\n") { "\r\n" } else { "\n" }.into(), tail: text[end + 1..].to_string(), capital: vec![] };
    let mut capital = vec![];
    let mut typed = Map::new();
    for (k, v) in &raw {
        let s = v.as_str()?;
        let t = match s {
            "true" | "True" => {
                if s == "True" {
                    capital.push(k.clone());
                }
                Value::Bool(true)
            }
            "false" | "False" => {
                if s == "False" {
                    capital.push(k.clone());
                }
                Value::Bool(false)
            }
            _ if plain_number(s) => serde_json::from_str::<Value>(s).ok().filter(Value::is_number)?,
            _ => v.clone(),
        };
        typed.insert(k.clone(), t);
    }
    let layout = Layout { capital, ..layout };
    // Only when writing it back gives the very same bytes.
    if render(&typed, &layout)?.as_bytes() != data {
        return None;
    }
    Some((serde_json::to_vec_pretty(&Value::Object(typed)).ok()?, layout))
}

/// The save's text from the (edited) typed object.
pub fn pack(json: &[u8], layout: &Layout) -> Result<Vec<u8>, String> {
    let Value::Object(map) = serde_json::from_slice::<Value>(json).map_err(|e| e.to_string())? else {
        return Err("a Split Fiction save is one JSON object".into());
    };
    render(&map, layout).map(String::into_bytes).ok_or_else(|| "a Split Fiction save holds only text, numbers and true/false values".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(nl: &str, tail: &str) -> String {
        let body = [
            "\t\"EULA_Accepted\": \"true\"",
            "\t\"UID\": \"9A0BABD54146422EA9C250A5389AD010\"",
            "\t\"FurthestUnlockedChapter\": \"/Game/Maps/Intro##Start\"",
            "\t\"ProfileCounter.TotalJumps\": \"4597\"",
            "\t\"ProfileCounter.Ratio\": \"30.288012\"",
            "\t\"SideContent.Unlock./Game/Maps/Desert/Desert_BP##Intro\": \"true\"",
            "\t\"ProfileFlag.GardenCat\": \"True\"",
            "\t\"Bench.0\": \"false\"",
        ];
        format!("{{{nl}{}{nl}}}{tail}", body.join(&format!(",{nl}")))
    }

    #[test]
    fn typed_values_round_trip_exactly() {
        for (nl, tail) in [("\r\n", "\n"), ("\n", ""), ("\r\n", "")] {
            let text = sample(nl, tail);
            let (json, layout) = open(text.as_bytes()).expect("opens");
            let v: Value = serde_json::from_slice(&json).unwrap();
            assert_eq!(v["EULA_Accepted"], Value::Bool(true));
            assert_eq!(v["ProfileFlag.GardenCat"], Value::Bool(true));
            assert_eq!(v["ProfileCounter.TotalJumps"].as_i64(), Some(4597));
            assert_eq!(v["ProfileCounter.Ratio"].to_string(), "30.288012");
            assert_eq!(v["UID"], "9A0BABD54146422EA9C250A5389AD010");
            assert_eq!(pack(&json, &layout).unwrap(), text.as_bytes());
        }
    }

    #[test]
    fn an_edit_is_written_in_the_games_own_style() {
        let text = sample("\r\n", "\n");
        let (json, layout) = open(text.as_bytes()).unwrap();
        let mut v: Value = serde_json::from_slice(&json).unwrap();
        v["ProfileCounter.TotalJumps"] = 9000.into();
        v["ProfileFlag.GardenCat"] = false.into();
        v["Bench.0"] = true.into();
        let out = String::from_utf8(pack(&serde_json::to_vec(&v).unwrap(), &layout).unwrap()).unwrap();
        assert!(out.contains("\t\"ProfileCounter.TotalJumps\": \"9000\",\r\n"));
        assert!(out.contains("\"ProfileFlag.GardenCat\": \"False\""));
        assert!(out.contains("\"Bench.0\": \"true\""));
        assert!(out.ends_with("}\n"));
        // Opened again, it reads the edited values.
        let (again, _) = open(out.as_bytes()).unwrap();
        let a: Value = serde_json::from_slice(&again).unwrap();
        assert_eq!(a["ProfileCounter.TotalJumps"].as_i64(), Some(9000));
    }

    #[test]
    fn other_files_are_not_taken() {
        assert!(open(b"{\"a\": \"1\"}").is_none());
        assert!(open(b"{\"EULA_Accepted\": \"true\", \"FurthestUnlockedChapter\": 5}").is_none());
        // Written another way (no tabs): left to the plain JSON reader.
        assert!(open(b"{\"EULA_Accepted\":\"true\",\"FurthestUnlockedChapter\":\"x\"}").is_none());
        assert!(open(b"[]").is_none());
        assert!(open(&[0xff, 0xfe]).is_none());
        assert!(pack(b"[1]", &Layout { nl: "\n".into(), tail: String::new(), capital: vec![] }).is_err());
    }
}
