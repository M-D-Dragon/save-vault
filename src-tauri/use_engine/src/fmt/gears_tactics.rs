//! Gears Tactics saves (`geargamesavegame_slot_<n>`): an older Unreal GVAS layout (save version 1,
//! no custom-version table, no property GUID byte) whose soldiers live inside byte blobs.
//!
//! The soldiers are not decoded as a whole. Each one's fixed-width values (health, strength,
//! movement, ability points, accuracy) sit in a run of tagged properties; those runs are found by
//! their exact tags (name, type, size 4, index 0) and only the four value bytes are ever patched,
//! as the game's open-source (MIT) save editor does. A soldier whose values cannot be told apart
//! without doubt is left out. Everything else in the file is kept byte for byte.

use crate::tree::{Backend, Patches, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const KIND: &str = "Gears Tactics save";

fn fstring(s: &str) -> Vec<u8> {
    let mut out = ((s.len() + 1) as i32).to_le_bytes().to_vec();
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    out
}

fn read_fstring(d: &[u8], pos: usize) -> Option<(&str, usize)> {
    let n = i32::from_le_bytes(d.get(pos..pos + 4)?.try_into().ok()?);
    if !(1..=256).contains(&n) {
        return None;
    }
    let end = pos + 4 + n as usize;
    let s = d.get(pos + 4..end - 1)?;
    (*d.get(end - 1)? == 0).then_some(())?;
    Some((std::str::from_utf8(s).ok()?, end))
}

/// Whether `d` starts as a Gears Tactics save: GVAS, save version 1, the game's save class.
pub fn looks(d: &[u8]) -> bool {
    if d.len() < 64 || !d.starts_with(b"GVAS") || d[4..8] != 1i32.to_le_bytes() {
        return false;
    }
    let Some((_, after_branch)) = read_fstring(d, 8 + 4 + 10) else { return false };
    read_fstring(d, after_branch).is_some_and(|(class, _)| class == "GanderSaveGameObject")
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Int,
    Float,
}

#[derive(Clone, Debug)]
struct Leaf {
    at: usize,
    kind: Kind,
    min: f64,
    max: f64,
}

#[derive(Clone, Debug)]
struct Backing {
    raw: Vec<u8>,
    leaves: Vec<Leaf>,
}

/// Every place where the property `name` of type `typ` (four value bytes) is tagged: the offset of
/// its tag and of its value.
fn tags(d: &[u8], name: &str, typ: &str) -> Vec<(usize, usize)> {
    let mut tag = fstring(name);
    tag.extend(fstring(typ));
    tag.extend(4i32.to_le_bytes());
    tag.extend(0i32.to_le_bytes());
    let mut out = vec![];
    let mut from = 0;
    while let Some(p) = super::find_bytes(&d[from..], &tag) {
        let at = from + p;
        if at + tag.len() + 4 <= d.len() {
            out.push((at, at + tag.len()));
        }
        from = at + 1;
    }
    out
}

/// The text value of the enum property `name` tagged at `at`: after the tag come the enum's name
/// and the value as strings ("EGanderCharacterClass::Medic").
fn enum_values(d: &[u8], name: &str) -> Vec<(usize, String)> {
    let mut head = fstring(name);
    head.extend(fstring("ByteProperty"));
    let mut out = vec![];
    let mut from = 0;
    while let Some(p) = super::find_bytes(&d[from..], &head) {
        let at = from + p;
        from = at + 1;
        let mut pos = at + head.len() + 8;
        let Some((_, next)) = read_fstring(d, pos) else { continue };
        pos = next;
        if let Some((value, _)) = read_fstring(d, pos) {
            out.push((at, value.rsplit("::").next().unwrap_or(value).to_string()));
        }
    }
    out
}

fn int_at(d: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(d[at..at + 4].try_into().unwrap_or([0; 4]))
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    if !looks(d) {
        return Err("not a Gears Tactics save".into());
    }
    let levels = tags(d, "Level", "IntProperty");
    let healths = tags(d, "Health", "IntProperty");
    let accs = tags(d, "Accuracy", "FloatProperty");
    let strs = tags(d, "Strength", "IntProperty");
    let moves = tags(d, "MovementPoints", "IntProperty");
    let aps = tags(d, "CurrentAbilityPoints", "IntProperty");
    let classes = enum_values(d, "CombatClass");
    let heroes = enum_values(d, "CharacterHero");

    let mut leaves: Vec<Leaf> = vec![];
    let mut editable: HashMap<String, usize> = HashMap::new();
    let mut add = |ptr: String, at: usize, kind: Kind, min: f64, max: f64, leaves: &mut Vec<Leaf>| {
        editable.insert(ptr, leaves.len());
        leaves.push(Leaf { at, kind, min, max });
    };

    let mut root = Map::new();
    let mut soldiers = vec![];
    // A soldier is the run Level, CachedLevel, Health ...; the next run starts the next soldier.
    let starts: Vec<usize> = healths
        .iter()
        .filter_map(|&(h, _)| levels.iter().rev().find(|&&(l, _)| l < h && h - l < 120).map(|&(l, _)| l))
        .collect();
    for (i, &(h, h_val)) in healths.iter().enumerate() {
        let Some(&start) = starts.get(i) else { break };
        let end = starts.get(i + 1).copied().unwrap_or(d.len());
        let within = |v: &[(usize, usize)]| -> Vec<(usize, usize)> { v.iter().copied().filter(|&(a, _)| a > h && a < end).collect() };
        let (a, s, m, p) = (within(&accs), within(&strs), within(&moves), within(&aps));
        // Exactly one of each, close to the health tag; otherwise this soldier is not shown.
        if a.len() != 1 || s.len() != 1 || m.len() != 1 || p.len() != 1 || a[0].0 - h > 160 || s[0].0 - h > 160 || m[0].0 - h > 160 {
            continue;
        }
        // The class is tagged before the run, back to the previous soldier's ability points.
        let prev_end = if i == 0 { 0 } else { aps.iter().rev().find(|&&(a, _)| a < start).map_or(0, |x| x.0) };
        let class = classes.iter().rev().find(|(c, _)| *c > prev_end && *c < start).map(|(_, v)| v.clone());
        let hero = heroes.iter().find(|(c, _)| *c > h && *c < end).map(|(_, v)| v.clone());
        let who = match (&hero, &class) {
            (Some(hero), _) => hero.strip_prefix("SpecialHero_").unwrap_or(hero).to_string(),
            (None, Some(class)) => class.clone(),
            (None, None) => "Soldier".to_string(),
        };
        let n = soldiers.len();
        let ptr = |k: &str| format!("/Soldiers/{n}/{k}");
        let mut o = Map::new();
        o.insert("Name".into(), json!(format!("{}. {}", n + 1, who)));
        o.insert("Health".into(), json!(int_at(d, h_val)));
        o.insert("Accuracy".into(), json!(crate::tree::round_f32(json!(f32::from_le_bytes(d[a[0].1..a[0].1 + 4].try_into().map_err(|_| "short")?) as f64)).as_f64().unwrap_or(0.0)));
        o.insert("Strength".into(), json!(int_at(d, s[0].1)));
        o.insert("MovementPoints".into(), json!(int_at(d, m[0].1)));
        o.insert("CurrentAbilityPoints".into(), json!(int_at(d, p[0].1)));
        add(ptr("Health"), h_val, Kind::Int, 1.0, 1_000_000.0, &mut leaves);
        add(ptr("Accuracy"), a[0].1, Kind::Float, 0.0, 2.0, &mut leaves);
        add(ptr("Strength"), s[0].1, Kind::Int, 0.0, 1_000_000.0, &mut leaves);
        add(ptr("MovementPoints"), m[0].1, Kind::Int, 0.0, 100.0, &mut leaves);
        add(ptr("CurrentAbilityPoints"), p[0].1, Kind::Int, 0.0, 1_000_000.0, &mut leaves);
        soldiers.push(Value::Object(o));
    }
    if soldiers.is_empty() {
        return Err("no soldiers found".into());
    }
    root.insert("Soldiers".into(), Value::Array(soldiers));
    let roster = tags(d, "SoldierRosterSize", "IntProperty");
    if let [(_, v)] = roster[..] {
        root.insert("Campaign".into(), json!({"SoldierRosterSize": int_at(d, v)}));
        add("/Campaign/SoldierRosterSize".into(), v, Kind::Int, 1.0, 100.0, &mut leaves);
    }
    let backing = Backing { raw: d.to_vec(), leaves };
    Ok(TreeDoc::new(Value::Object(root), editable, KIND, Box::new(backing)))
}

impl Backend for Backing {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut p = Patches::default();
        for (id, v) in changes {
            let l = &self.leaves[*id];
            p.add(l.at, l.at + 4, encode(l, v)?);
        }
        p.apply(&self.raw)
    }

    fn normalize(&self, leaf: usize, v: Value) -> Value {
        match self.leaves[leaf].kind {
            Kind::Float => crate::tree::round_f32(v),
            Kind::Int => v,
        }
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        encode(&self.leaves[leaf], v).map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

fn encode(l: &Leaf, v: &Value) -> Result<Vec<u8>, String> {
    let n = v.as_f64().ok_or("must be a number")?;
    if !n.is_finite() || n < l.min || n > l.max {
        return Err(format!("must be between {} and {}", l.min, l.max));
    }
    Ok(match l.kind {
        Kind::Int => {
            if n.fract() != 0.0 {
                return Err("must be a whole number".into());
            }
            (n as i32).to_le_bytes().to_vec()
        }
        Kind::Float => (n as f32).to_le_bytes().to_vec(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn prop(name: &str, typ: &str, value: &[u8]) -> Vec<u8> {
        let mut v = fstring(name);
        v.extend(fstring(typ));
        v.extend((value.len() as i32).to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(value);
        v
    }

    fn enum_prop(name: &str, enum_name: &str, value: &str) -> Vec<u8> {
        let mut payload = fstring(&format!("{enum_name}::{value}"));
        let mut v = fstring(name);
        v.extend(fstring("ByteProperty"));
        v.extend((payload.len() as i32).to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fstring(enum_name));
        v.append(&mut payload);
        v
    }

    /// A save with `n` soldiers, built from the same runs of tags the game writes.
    pub fn sample(n: usize) -> Vec<u8> {
        let mut v = b"GVAS".to_vec();
        v.extend(1i32.to_le_bytes());
        v.extend(502i32.to_le_bytes());
        v.extend([4, 0, 11, 0, 2, 0, 0, 0, 0, 0]);
        v.extend(fstring("++depot+UE4-Releases+4.9"));
        v.extend(fstring("GanderSaveGameObject"));
        v.extend(prop("BaseRandomSeed", "IntProperty", &7i32.to_le_bytes()));
        for i in 0..n {
            if i == 1 {
                v.extend(enum_prop("CombatClass", "EGanderCharacterClass", "Vanguard"));
            }
            v.extend(prop("Level", "IntProperty", &(i as i32 + 2).to_le_bytes()));
            v.extend(prop("CachedLevel", "IntProperty", &(i as i32 + 2).to_le_bytes()));
            v.extend(prop("Health", "IntProperty", &500i32.to_le_bytes()));
            v.extend(prop("Accuracy", "FloatProperty", &0.6f32.to_le_bytes()));
            v.extend(prop("Strength", "IntProperty", &(60 + i as i32).to_le_bytes()));
            v.extend(prop("MovementPoints", "IntProperty", &6i32.to_le_bytes()));
            v.extend(prop("ActionPoints", "IntProperty", &3i32.to_le_bytes()));
            v.extend(prop("Name", "StrProperty", &fstring("filler text to keep the runs apart")));
            v.extend(prop("CurrentAbilityPoints", "IntProperty", &(i as i32).to_le_bytes()));
            if i == 0 {
                v.extend(enum_prop("CharacterHero", "EGanderCharacterHero", "Gabriel"));
            }
        }
        v.extend(prop("SoldierRosterSize", "IntProperty", &14i32.to_le_bytes()));
        v.extend([0u8; 4]);
        v
    }

    #[test]
    fn soldiers_are_found_and_named() {
        let d = sample(3);
        assert!(looks(&d));
        let t = parse(&d).unwrap();
        assert_eq!(t.kind_name, KIND);
        assert_eq!(t.view.pointer("/Soldiers").and_then(Value::as_array).map(Vec::len), Some(3));
        assert_eq!(t.view.pointer("/Soldiers/0/Name").and_then(Value::as_str), Some("1. Gabriel"));
        assert_eq!(t.view.pointer("/Soldiers/1/Name").and_then(Value::as_str), Some("2. Vanguard"));
        assert_eq!(t.view.pointer("/Soldiers/2/Name").and_then(Value::as_str), Some("3. Soldier"));
        assert_eq!(t.view.pointer("/Soldiers/1/Strength"), Some(&json!(61)));
        assert_eq!(t.view.pointer("/Soldiers/2/CurrentAbilityPoints"), Some(&json!(2)));
        assert_eq!(t.view.pointer("/Campaign/SoldierRosterSize"), Some(&json!(14)));
        assert!(t.editable.contains_key("/Soldiers/0/Health"));
        assert!(!t.editable.contains_key("/Soldiers/0/Name"));
    }

    #[test]
    fn an_unedited_save_is_written_back_unchanged_and_an_edit_changes_four_bytes() {
        let d = sample(3);
        let mut t = parse(&d).unwrap();
        assert_eq!(t.to_bytes().unwrap(), d);
        t.set("/Soldiers/1/CurrentAbilityPoints", json!(40)).unwrap();
        t.set("/Soldiers/2/Accuracy", json!(0.75)).unwrap();
        t.set("/Campaign/SoldierRosterSize", json!(20)).unwrap();
        let out = t.to_bytes().unwrap();
        assert_eq!(out.len(), d.len());
        // Three four-byte values changed and nothing else.
        let changed: Vec<usize> = out.iter().zip(&d).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i).collect();
        assert!(changed.len() >= 3 && changed.len() <= 9, "{} bytes changed", changed.len());
        assert!(changed.windows(2).all(|w| w[1] - w[0] < 4 || w[1] - w[0] > 20), "edits stay inside their value");
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Soldiers/1/CurrentAbilityPoints"), Some(&json!(40)));
        assert_eq!(again.view.pointer("/Soldiers/2/Accuracy"), Some(&json!(0.75)));
        assert_eq!(again.view.pointer("/Campaign/SoldierRosterSize"), Some(&json!(20)));
        assert_eq!(again.view.pointer("/Soldiers/0/CurrentAbilityPoints"), Some(&json!(0)));
    }

    #[test]
    fn impossible_values_are_refused() {
        let mut t = parse(&sample(2)).unwrap();
        assert!(t.set("/Soldiers/0/Health", json!(0)).is_err());
        assert!(t.set("/Soldiers/0/Health", json!(12.5)).is_err());
        assert!(t.set("/Soldiers/0/Accuracy", json!(f64::NAN)).is_err());
        assert!(t.set("/Soldiers/0/MovementPoints", json!(-1)).is_err());
    }

    #[test]
    fn other_gvas_saves_and_damaged_files_are_not_taken() {
        let mut d = sample(2);
        assert!(!looks(&d[..10]));
        d[4] = 2;
        assert!(!looks(&d));
        assert!(parse(&d).is_err());
        // Soldiers whose runs cannot be told apart are left out, not guessed.
        let mut dup = sample(1);
        let again = dup.clone();
        let tail = dup.len() - 4;
        dup.splice(tail..tail, prop("CurrentAbilityPoints", "IntProperty", &9i32.to_le_bytes()));
        assert!(parse(&dup).is_err());
        assert!(parse(&again).is_ok());
    }
}
