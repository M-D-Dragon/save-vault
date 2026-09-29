//! Éditeur modulaire : lecture d'un JSON/INI en liste de champs plats, réécriture ciblée.
//! Les formats sont isolés dans read_json/write_json et read_ini/write_ini : pour en ajouter
//! un (XML, TOML…), il suffit d'ajouter une paire de fonctions et une entrée dans `format_of`.

use crate::error::{msg, AppError, Result};
use crate::games::EDITABLE_EXT;
use ini::{Ini, ParseOption};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::{fs, time::UNIX_EPOCH};
use walkdir::WalkDir;

const MAX_BYTES: u64 = 20 * 1024 * 1024;
const MAX_FIELDS: usize = 3000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditableFile {
    pub path: String,
    pub relative: String,
    pub format: String,
    pub size_bytes: u64,
    pub modified: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    /// Chemin sous forme de segments (JSON : clés/indices ; INI : [section, clé]).
    pub path: Vec<String>,
    /// "number" | "string" | "boolean" | "null"
    pub kind: String,
    pub value: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDocument {
    pub format: String,
    pub fields: Vec<Field>,
    pub truncated: bool,
}

#[derive(Deserialize)]
pub struct FieldChange {
    pub path: Vec<String>,
    pub value: Value,
}

fn format_of(p: &Path) -> Option<&'static str> {
    match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "json" => Some("json"),
        "ini" => Some("ini"),
        _ => None,
    }
}

/// Garde-fou : le fichier doit exister, être un .json/.ini de taille raisonnable
/// et se trouver dans le dossier personnel de l'utilisateur.
fn checked(path: &str) -> Result<(PathBuf, &'static str)> {
    let p = Path::new(path)
        .canonicalize()
        .map_err(|_| AppError::Msg("Fichier introuvable.".into()))?;
    let Some(fmt) = format_of(&p) else {
        return msg("Seuls les fichiers .json et .ini sont modifiables.");
    };
    let home = dirs::home_dir().and_then(|h| h.canonicalize().ok());
    if !home.map_or(false, |h| p.starts_with(h)) {
        return msg("Ce fichier est en dehors de votre dossier utilisateur.");
    }
    let md = fs::metadata(&p)?;
    if !md.is_file() || md.len() > MAX_BYTES {
        return msg("Fichier trop volumineux ou invalide (max 20 Mo).");
    }
    Ok((p, fmt))
}

pub fn list_editable_files(save_path: &str) -> Result<Vec<EditableFile>> {
    let root = Path::new(save_path);
    if !root.is_dir() {
        return msg("Dossier de sauvegarde introuvable.");
    }
    let mut out = Vec::new();
    for e in WalkDir::new(root)
        .max_depth(4)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let ext = e
            .path()
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.to_ascii_lowercase())
            .unwrap_or_default();
        if !EDITABLE_EXT.contains(&ext.as_str()) {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if md.len() > MAX_BYTES {
            continue;
        }
        out.push(EditableFile {
            path: e.path().to_string_lossy().into_owned(),
            relative: e
                .path()
                .strip_prefix(root)
                .unwrap_or(e.path())
                .to_string_lossy()
                .replace('\\', "/"),
            format: format_of(e.path()).unwrap_or("json").into(),
            size_bytes: md.len(),
            modified: md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
        });
        if out.len() >= 300 {
            break;
        }
    }
    out.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(out)
}

// ---------- JSON ----------

fn parse_json(p: &Path) -> Result<Value> {
    let text = fs::read_to_string(p)?;
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text).map_err(|e| AppError::Msg(format!("JSON invalide : {e}")))
}

fn flatten(v: &Value, path: &mut Vec<String>, out: &mut Vec<Field>, truncated: &mut bool) {
    if out.len() >= MAX_FIELDS {
        *truncated = true;
        return;
    }
    match v {
        Value::Object(map) => {
            for (k, child) in map {
                path.push(k.clone());
                flatten(child, path, out, truncated);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                path.push(i.to_string());
                flatten(child, path, out, truncated);
                path.pop();
            }
        }
        leaf => {
            let kind = match leaf {
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Bool(_) => "boolean",
                _ => "null",
            };
            out.push(Field { path: path.clone(), kind: kind.into(), value: leaf.clone() });
        }
    }
}

fn navigate<'a>(mut cur: &'a mut Value, path: &[String]) -> Result<&'a mut Value> {
    for seg in path {
        cur = match cur {
            Value::Object(m) => m.get_mut(seg),
            Value::Array(a) => seg.parse::<usize>().ok().and_then(|i| a.get_mut(i)),
            _ => None,
        }
        .ok_or_else(|| AppError::Msg(format!("Champ introuvable : {}", path.join(" › "))))?;
    }
    Ok(cur)
}

fn write_json(p: &Path, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut root = parse_json(p)?;
    for ch in changes {
        let target = navigate(&mut root, &ch.path)?;
        let compatible = match (&*target, &ch.value) {
            (Value::Number(_), Value::Number(_))
            | (Value::String(_), Value::String(_))
            | (Value::Bool(_), Value::Bool(_)) => true,
            (Value::Null, v) => !v.is_array() && !v.is_object(),
            _ => false,
        };
        if !compatible {
            return msg(format!("Type de valeur incompatible pour « {} ».", ch.path.join(" › ")));
        }
        *target = ch.value.clone();
    }
    Ok(serde_json::to_string_pretty(&root)?.into_bytes())
}

// ---------- INI ----------

fn load_ini(p: &Path) -> Result<Ini> {
    // enabled_escape=false : les chemins Windows (C:\Users\…) ne doivent pas être altérés.
    let opt = ParseOption { enabled_escape: false, ..Default::default() };
    Ini::load_from_file_opt(p, opt).map_err(|e| AppError::Msg(format!("INI invalide : {e}")))
}

fn infer(raw: &str) -> (&'static str, Value) {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" => return ("boolean", Value::Bool(true)),
        "false" => return ("boolean", Value::Bool(false)),
        _ => {}
    }
    if let Ok(i) = raw.trim().parse::<i64>() {
        return ("number", Value::from(i));
    }
    if let Ok(f) = raw.trim().parse::<f64>() {
        if let Some(n) = serde_json::Number::from_f64(f) {
            return ("number", Value::Number(n));
        }
    }
    ("string", Value::String(raw.to_string()))
}

fn read_ini(p: &Path) -> Result<SaveDocument> {
    let ini = load_ini(p)?;
    let mut fields = Vec::new();
    let mut truncated = false;
    'outer: for (section, props) in ini.iter() {
        for (k, v) in props.iter() {
            if fields.len() >= MAX_FIELDS {
                truncated = true;
                break 'outer;
            }
            let (kind, value) = infer(v);
            fields.push(Field {
                path: vec![section.unwrap_or("").to_string(), k.to_string()],
                kind: kind.into(),
                value,
            });
        }
    }
    Ok(SaveDocument { format: "ini".into(), fields, truncated })
}

fn scalar_to_string(v: &Value) -> Result<String> {
    Ok(match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => return msg("Valeur INI invalide."),
    })
}

fn write_ini(p: &Path, changes: &[FieldChange]) -> Result<Vec<u8>> {
    let mut ini = load_ini(p)?;
    for ch in changes {
        let [section, key] = ch.path.as_slice() else {
            return msg("Chemin INI invalide.");
        };
        let value = scalar_to_string(&ch.value)?;
        let sec: Option<String> = if section.is_empty() { None } else { Some(section.clone()) };
        ini.with_section(sec).set(key.clone(), value);
    }
    let mut buf = Vec::new();
    ini.write_to_policy(&mut buf, ini::EscapePolicy::Nothing)?;
    Ok(buf)
}

// ---------- API publique ----------

pub fn read_save_file(path: &str) -> Result<SaveDocument> {
    let (p, fmt) = checked(path)?;
    match fmt {
        "json" => {
            let root = parse_json(&p)?;
            let (mut fields, mut truncated) = (Vec::new(), false);
            flatten(&root, &mut Vec::new(), &mut fields, &mut truncated);
            Ok(SaveDocument { format: "json".into(), fields, truncated })
        }
        _ => read_ini(&p),
    }
}

fn suffixed(p: &Path, suffix: &str) -> PathBuf {
    let mut os = p.as_os_str().to_owned();
    os.push(suffix);
    PathBuf::from(os)
}

pub fn write_save_file(path: &str, changes: &[FieldChange]) -> Result<()> {
    let (p, fmt) = checked(path)?;
    if changes.is_empty() {
        return Ok(());
    }
    // Tout est calculé en mémoire avant de toucher au disque.
    let bytes = match fmt {
        "json" => write_json(&p, changes)?,
        _ => write_ini(&p, changes)?,
    };
    // Copie de l'original, puis écriture atomique (fichier temporaire + renommage).
    fs::copy(&p, suffixed(&p, ".savevault.bak"))?;
    let tmp = suffixed(&p, ".savevault.tmp");
    fs::write(&tmp, bytes)?;
    if let Err(e) = fs::rename(&tmp, &p) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}
