//! Éditeur : ouvre un fichier, retire les couches (gzip/base64/…), détecte JSON / INI / binaire,
//! applique les modifications puis re-encode à l'identique. Chaque format est isolé dans `Parsed`.

use crate::backup;
use crate::codec::{self, Layer};
use crate::error::{msg, AppError, Result};
use crate::games::EDITABLE_EXT;
use ini::{Ini, ParseOption};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::{fs, time::UNIX_EPOCH};
use walkdir::WalkDir;

pub const MAX_BYTES: u64 = 20 * 1024 * 1024;
const MAX_FIELDS: usize = 3000;
const MAX_DIFFS: usize = 2000;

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
    /// JSON : clés/indices ; INI : [section, clé].
    pub path: Vec<String>,
    /// "number" | "string" | "boolean" | "null"
    pub kind: String,
    pub value: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDocument {
    /// "json" | "ini" | "binary"
    pub format: String,
    /// Couches retirées, dans l'ordre (ex. ["gzip", "base64"]).
    pub layers: Vec<String>,
    pub fields: Vec<Field>,
    pub truncated: bool,
    pub size_bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_text: Option<String>,
}

#[derive(Deserialize)]
pub struct FieldChange {
    pub path: Vec<String>,
    pub value: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDiff {
    pub path: Vec<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

// ---------- accès fichier ----------

fn home() -> Option<PathBuf> {
    dirs::home_dir().and_then(|h| h.canonicalize().ok())
}

/// Le fichier doit exister, être de taille raisonnable et se trouver dans le dossier utilisateur.
pub fn checked(path: &str) -> Result<PathBuf> {
    let p = Path::new(path)
        .canonicalize()
        .map_err(|_| AppError::Msg("Fichier introuvable.".into()))?;
    if !home().map_or(false, |h| p.starts_with(h)) {
        return msg("Ce fichier est en dehors de votre dossier utilisateur.");
    }
    let md = fs::metadata(&p)?;
    if !md.is_file() || md.len() > MAX_BYTES {
        return msg("Fichier invalide ou trop volumineux (max 20 Mo).");
    }
    Ok(p)
}

pub struct Loaded {
    pub path: PathBuf,
    pub layers: Vec<Layer>,
    pub inner: Vec<u8>,
}

pub fn load(path: &str) -> Result<Loaded> {
    let p = checked(path)?;
    let raw = fs::read(&p)?;
    let (layers, inner) = codec::unwrap(&raw)?;
    Ok(Loaded { path: p, layers, inner })
}

fn suffixed(p: &Path, suffix: &str) -> PathBuf {
    let mut os = p.as_os_str().to_owned();
    os.push(suffix);
    PathBuf::from(os)
}

/// Écriture sûre : copie `.savevault.bak` de la cible existante, puis fichier temporaire + renommage.
/// Avec `dest`, l'original n'est pas touché (équivalent du bouton « Télécharger »).
pub fn commit(orig: &Path, dest: Option<&str>, bytes: &[u8]) -> Result<()> {
    let target = match dest {
        Some(d) => {
            let d = PathBuf::from(d);
            let parent = d
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .ok_or_else(|| AppError::Msg("Destination invalide.".into()))?
                .canonicalize()
                .map_err(|_| AppError::Msg("Dossier de destination introuvable.".into()))?;
            if !home().map_or(false, |h| parent.starts_with(h)) {
                return msg("La destination doit se trouver dans votre dossier utilisateur.");
            }
            d
        }
        None => orig.to_path_buf(),
    };
    if target.exists() {
        fs::copy(&target, suffixed(&target, ".savevault.bak"))?;
    }
    let tmp = suffixed(&target, ".savevault.tmp");
    fs::write(&tmp, bytes)?;
    if let Err(e) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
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
            format: ext,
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

// ---------- détection du format ----------

pub enum Parsed {
    Json(Value),
    Ini(Ini),
    Binary,
}

fn ini_opts() -> ParseOption {
    // enabled_escape=false : les chemins Windows (C:\Users\…) ne doivent pas être altérés.
    ParseOption { enabled_escape: false, ..Default::default() }
}

pub fn parse(inner: &[u8]) -> Parsed {
    if let Some(text) = codec::text_of(inner) {
        let t = text.trim();
        if t.starts_with('{') || t.starts_with('[') {
            if let Ok(v) = serde_json::from_str::<Value>(t) {
                return Parsed::Json(v);
            }
        }
        if let Ok(ini) = Ini::load_from_str_opt(text, ini_opts()) {
            if ini.iter().any(|(_, props)| props.iter().next().is_some()) {
                return Parsed::Ini(ini);
            }
        }
    }
    Parsed::Binary
}

// ---------- champs (lecture) ----------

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

fn fields_of(parsed: &Parsed) -> (Vec<Field>, bool) {
    let mut fields = Vec::new();
    let mut truncated = false;
    match parsed {
        Parsed::Json(v) => flatten(v, &mut Vec::new(), &mut fields, &mut truncated),
        Parsed::Ini(ini) => {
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
        }
        Parsed::Binary => {}
    }
    (fields, truncated)
}

pub fn read_save_file(path: &str) -> Result<SaveDocument> {
    let l = load(path)?;
    let parsed = parse(&l.inner);
    let format = match parsed {
        Parsed::Json(_) => "json",
        Parsed::Ini(_) => "ini",
        Parsed::Binary => "binary",
    };
    let (fields, truncated) = fields_of(&parsed);
    let raw_text = codec::text_of(&l.inner).map(|t| t.to_string());
    Ok(SaveDocument {
        format: format.into(),
        layers: l.layers.iter().map(|x| x.label().to_string()).collect(),
        fields,
        truncated,
        size_bytes: l.inner.len(),
        raw_text,
    })
}

// ---------- modifications (écriture) ----------

fn navigate_or_insert<'a>(mut cur: &'a mut Value, path: &[String]) -> Result<&'a mut Value> {
    if path.is_empty() {
        return Ok(cur);
    }
    for (i, seg) in path.iter().enumerate() {
        let is_last = i == path.len() - 1;
        cur = match cur {
            Value::Object(m) => {
                if !m.contains_key(seg) {
                    if is_last {
                        m.insert(seg.clone(), Value::Null);
                    } else {
                        m.insert(seg.clone(), Value::Object(serde_json::Map::new()));
                    }
                }
                m.get_mut(seg).unwrap()
            }
            Value::Array(a) => {
                let idx = seg.parse::<usize>().map_err(|_| {
                    AppError::Msg(format!("Indice de tableau invalide : {seg}"))
                })?;
                if idx >= a.len() {
                    a.resize(idx + 1, Value::Null);
                }
                &mut a[idx]
            }
            _ => return msg(format!("Impossible d'insérer dans {}", path[..i].join(" › "))),
        };
    }
    Ok(cur)
}

fn apply_json(root: &mut Value, changes: &[FieldChange]) -> Result<()> {
    for ch in changes {
        let target = navigate_or_insert(root, &ch.path)?;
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
    Ok(())
}

fn scalar_to_string(v: &Value) -> Result<String> {
    Ok(match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => return msg("Valeur INI invalide."),
    })
}

fn apply_ini(ini: &mut Ini, changes: &[FieldChange]) -> Result<()> {
    for ch in changes {
        let [section, key] = ch.path.as_slice() else {
            return msg("Chemin INI invalide.");
        };
        let value = scalar_to_string(&ch.value)?;
        let sec: Option<String> = if section.is_empty() { None } else { Some(section.clone()) };
        ini.with_section(sec).set(key.clone(), value);
    }
    Ok(())
}

pub fn write_save_file(path: &str, changes: &[FieldChange], dest: Option<&str>) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let l = load(path)?;
    // Tout est calculé en mémoire avant de toucher au disque.
    let new_inner = match parse(&l.inner) {
        Parsed::Json(mut v) => {
            apply_json(&mut v, changes)?;
            // On garde le style d'origine : compact si le fichier tenait sur une ligne.
            let compact = codec::text_of(&l.inner).map_or(false, |t| !t.trim().contains('\n'));
            if compact {
                serde_json::to_string(&v)?.into_bytes()
            } else {
                serde_json::to_string_pretty(&v)?.into_bytes()
            }
        }
        Parsed::Ini(mut ini) => {
            apply_ini(&mut ini, changes)?;
            let mut buf = Vec::new();
            ini.write_to_policy(&mut buf, ini::EscapePolicy::Nothing)?;
            buf
        }
        Parsed::Binary => {
            return msg("Ce fichier est binaire : utilisez le scanner de valeurs.");
        }
    };
    let out = codec::wrap(&l.layers, new_inner)?;
    commit(&l.path, dest, &out)
}

/// Écrit directement un texte brut (JSON complet, INI, configuration).
/// Si le format d'origine était JSON, valide la syntaxe avant d'écrire pour éviter la corruption.
pub fn write_raw_save_file(path: &str, content: &str, dest: Option<&str>) -> Result<()> {
    let l = load(path)?;
    if let Parsed::Json(_) = parse(&l.inner) {
        let _: Value = serde_json::from_str(content)
            .map_err(|e| AppError::Msg(format!("JSON invalide : {e}")))?;
    }
    let out = codec::wrap(&l.layers, content.as_bytes().to_vec())?;
    commit(&l.path, dest, &out)
}

// ---------- comparaison ----------

pub fn diff_fields(before: &[Field], after: &[Field]) -> Vec<FieldDiff> {
    let b: HashMap<&Vec<String>, &Value> = before.iter().map(|f| (&f.path, &f.value)).collect();
    let a: HashMap<&Vec<String>, &Value> = after.iter().map(|f| (&f.path, &f.value)).collect();
    let mut out = Vec::new();
    for f in after {
        match b.get(&f.path) {
            Some(v) if **v == f.value => {}
            Some(v) => out.push(FieldDiff {
                path: f.path.clone(),
                before: Some((*v).clone()),
                after: Some(f.value.clone()),
            }),
            None => out.push(FieldDiff { path: f.path.clone(), before: None, after: Some(f.value.clone()) }),
        }
        if out.len() >= MAX_DIFFS {
            return out;
        }
    }
    for f in before {
        if !a.contains_key(&f.path) && out.len() < MAX_DIFFS {
            out.push(FieldDiff { path: f.path.clone(), before: Some(f.value.clone()), after: None });
        }
    }
    out
}

/// Compare le fichier actuel avec sa version contenue dans un backup.
pub fn compare_with_backup(
    root: &Path,
    game_id: &str,
    backup_id: &str,
    save_path: &str,
    file_path: &str,
) -> Result<Vec<FieldDiff>> {
    let rel = Path::new(file_path)
        .strip_prefix(save_path)
        .map_err(|_| AppError::Msg("Ce fichier n'appartient pas à la sauvegarde de ce jeu.".into()))?
        .to_string_lossy()
        .replace('\\', "/");
    let old_raw = backup::read_entry(root, game_id, backup_id, &rel)?;
    let (_, old_inner) = codec::unwrap(&old_raw)?;
    let cur = load(file_path)?;
    let (old_fields, _) = fields_of(&parse(&old_inner));
    let (new_fields, _) = fields_of(&parse(&cur.inner));
    if old_fields.is_empty() && new_fields.is_empty() {
        return msg("La comparaison n'est disponible que pour les fichiers JSON et INI.");
    }
    Ok(diff_fields(&old_fields, &new_fields))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn insertion_nouveau_champ_json() {
        let mut v = json!({
            "player": {
                "name": "Alex"
            }
        });
        let changes = vec![
            FieldChange {
                path: vec!["player".into(), "gold".into()],
                value: json!(9999),
            },
            FieldChange {
                path: vec!["stats".into(), "kills".into()],
                value: json!(42),
            },
        ];
        apply_json(&mut v, &changes).expect("insertion de champ");
        assert_eq!(v["player"]["gold"], 9999);
        assert_eq!(v["stats"]["kills"], 42);
    }
}
