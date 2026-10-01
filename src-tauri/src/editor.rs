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
    Gvas(Vec<crate::gvas::GvasProperty>),
    Nrbf(Vec<crate::nrbf::NrbfProperty>),
    Sol(Vec<crate::sol::SolProperty>),
    /// Fichier multi-lignes Unity : chaque ligne est un blob NRBF préfixé « Binary » ou « || ».
    /// Stocke : (index_ligne, préfixe, octets_décodés, propriétés).
    MultiNrbf(Vec<MultiNrbfBlob>),
    Renpy(crate::renpy::RenpySave),
    Reg(crate::reg::RegDoc),
    Binary,
}

/// Un blob NRBF issu d'une ligne d'un fichier multi-lignes Unity.
pub struct MultiNrbfBlob {
    pub line_idx: usize,
    pub prefix: String,
    pub raw: Vec<u8>,
    pub props: Vec<crate::nrbf::NrbfProperty>,
}

fn ini_opts() -> ParseOption {
    // enabled_escape=false : les chemins Windows (C:\Users\…) ne doivent pas être altérés.
    ParseOption { enabled_escape: false, ..Default::default() }
}

pub fn parse(inner: &[u8]) -> Parsed {
    // .NET BinaryFormatter (NRBF - Unity / Yes, Your Grace)
    if crate::nrbf::is_nrbf(inner) {
        if let Some(props) = crate::nrbf::parse_nrbf(inner) {
            return Parsed::Nrbf(props);
        }
    }
    // Unreal Engine GVAS (.sav)
    if crate::gvas::is_gvas(inner) {
        if let Some((props, _meta)) = crate::gvas::parse_gvas(inner) {
            return Parsed::Gvas(props);
        }
    }
    // Flash Local SharedObject (.sol)
    if crate::sol::is_sol(inner) {
        if let Some(props) = crate::sol::parse_sol(inner) {
            return Parsed::Sol(props);
        }
    }
    // Sauvegardes Ren'Py (.save / zip / pickle)
    if crate::renpy::is_renpy(inner) {
        if let Some(save) = crate::renpy::parse_renpy(inner) {
            return Parsed::Renpy(save);
        }
    }
    if let Some(text) = codec::text_of(inner) {
        let t = text.trim();

        // Multi-lignes Unity : chaque ligne est un blob « Binary... » ou « ||... » encodé en Base64 NRBF.
        // Très courant dans Yes, Your Grace et les jeux Unity utilisant BinaryFormatter.
        if let Some(multi) = try_parse_multi_nrbf(t) {
            if !multi.is_empty() {
                return Parsed::MultiNrbf(multi);
            }
        }

        // Fichiers de registre Windows (.reg / Unity PlayerPrefs, ex: The Wind Road)
        if crate::reg::is_reg(t) {
            if let Some(doc) = crate::reg::parse_reg(t) {
                return Parsed::Reg(doc);
            }
        }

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

/// Essaie de décoder un fichier multi-lignes Unity où chaque ligne est un blob NRBF
/// préfixé par « Binary » ou « || ». Retourne None si ce n'est pas ce format.
fn try_parse_multi_nrbf(text: &str) -> Option<Vec<MultiNrbfBlob>> {
    use base64::{engine::general_purpose::STANDARD, Engine};

    let lines: Vec<&str> = text.lines().collect();
    if lines.len() < 2 {
        return None;
    }

    // Au moins 2 lignes doivent ressembler à des blobs Unity pour considérer ce format
    let unity_like = lines.iter().filter(|l| {
        let l = l.trim();
        l.starts_with("Binary") || l.starts_with("||")
    }).count();
    if unity_like < 2 {
        return None;
    }

    let mut blobs = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }

        let (prefix, b64_part) = if let Some(rest) = l.strip_prefix("Binary") {
            ("Binary".to_string(), rest.trim())
        } else if let Some(rest) = l.strip_prefix("||") {
            ("||".to_string(), rest.trim())
        } else {
            continue;
        };

        let decoded = match STANDARD.decode(b64_part) {
            Ok(d) => d,
            Err(_) => continue,
        };

        if crate::nrbf::is_nrbf(&decoded) {
            let props = crate::nrbf::parse_nrbf(&decoded).unwrap_or_default();
            blobs.push(MultiNrbfBlob {
                line_idx: idx,
                prefix,
                raw: decoded,
                props,
            });
        }
    }

    if blobs.is_empty() {
        return None;
    }
    Some(blobs)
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
        Parsed::Gvas(props) => {
            fields = crate::gvas::gvas_to_fields(props);
        }
        Parsed::Nrbf(props) => {
            fields = crate::nrbf::nrbf_to_fields(props);
        }
        Parsed::Sol(props) => {
            fields = crate::sol::sol_to_fields(props);
        }
        Parsed::MultiNrbf(blobs) => {
            for (blob_i, blob) in blobs.iter().enumerate() {
                if fields.len() >= MAX_FIELDS {
                    truncated = true;
                    break;
                }
                let section = format!("Blob {blob_i}");
                for p in &blob.props {
                    fields.push(Field {
                        path: vec![section.clone(), p.name.clone()],
                        kind: p.kind.clone(),
                        value: p.value.clone(),
                    });
                }
            }
        }
        Parsed::Renpy(save) => {
            fields = crate::renpy::renpy_to_fields(&save.props);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Reg(doc) => {
            fields = crate::reg::reg_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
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
        Parsed::Gvas(_) => "gvas",
        Parsed::Nrbf(_) | Parsed::MultiNrbf(_) => "nrbf",
        Parsed::Sol(_) => "sol",
        Parsed::Renpy(_) => "renpy",
        Parsed::Reg(_) => "reg",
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
        Parsed::Gvas(props) => {
            let mut raw = l.inner.clone();
            crate::gvas::apply_gvas_changes(&mut raw, &props, changes)?;
            raw
        }
        Parsed::Nrbf(props) => {
            let mut raw = l.inner.clone();
            crate::nrbf::apply_nrbf_changes(&mut raw, &props, changes)?;
            raw
        }
        Parsed::Sol(props) => {
            let mut raw = l.inner.clone();
            crate::sol::apply_sol_changes(&mut raw, &props, changes)?;
            raw
        }
        Parsed::MultiNrbf(mut blobs) => {
            use base64::{engine::general_purpose::STANDARD, Engine};

            // Regrouper les modifications par blob
            for ch in changes {
                if ch.path.len() < 2 {
                    return msg("Chemin NRBF multi-blobs invalide (section + nom attendus).");
                }
                let blob_section = &ch.path[0]; // "Blob 0", "Blob 1"…
                let blob_idx: usize = blob_section
                    .strip_prefix("Blob ")
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| AppError::Msg(format!("Section « {blob_section} » non reconnue.")))?;
                let blob = blobs.get_mut(blob_idx)
                    .ok_or_else(|| AppError::Msg(format!("Blob {blob_idx} introuvable.")))?;

                // Appliquer le changement sur le blob individuel
                let sub_change = FieldChange {
                    path: vec![ch.path[1].clone()],
                    value: ch.value.clone(),
                };
                crate::nrbf::apply_nrbf_changes(&mut blob.raw, &blob.props, &[sub_change])?;
                // Re-parser les propriétés modifiées pour les prochains changements
                if let Some(new_props) = crate::nrbf::parse_nrbf(&blob.raw) {
                    blob.props = new_props;
                }
            }

            // Reconstruire le fichier texte multi-lignes
            let original_text = codec::text_of(&l.inner).unwrap_or("");
            let lines: Vec<&str> = original_text.lines().collect();
            let mut output_lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();

            for blob in &blobs {
                if blob.line_idx < output_lines.len() {
                    let encoded = STANDARD.encode(&blob.raw);
                    output_lines[blob.line_idx] = format!("{}{}", blob.prefix, encoded);
                }
            }

            output_lines.join("\n").into_bytes()
        }
        Parsed::Renpy(save) => {
            crate::renpy::apply_renpy_changes(&save, changes)?
        }
        Parsed::Reg(mut doc) => {
            let reg_text = crate::reg::apply_changes(&mut doc, changes)?;
            reg_text.into_bytes()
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

fn url_decode(s: &str) -> String {
    let mut bytes = Vec::new();
    let mut chars = s.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let h1 = chars.next();
            let h2 = chars.next();
            if let (Some(c1), Some(c2)) = (h1, h2) {
                if let Ok(val) = u8::from_str_radix(std::str::from_utf8(&[c1, c2]).unwrap_or(""), 16) {
                    bytes.push(val);
                    continue;
                }
                bytes.push(b'%');
                bytes.push(c1);
                bytes.push(c2);
            } else {
                bytes.push(b'%');
            }
        } else if b == b'+' {
            bytes.push(b' ');
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8_lossy(&bytes).to_string()
}

/// Décode un code de sauvegarde collé (Base64, LZString, JSON, URL-encodé...) inspiré de SaveEditOnline.
pub fn decode_save_code(code: &str) -> Result<SaveDocument> {
    let clean = code.trim();
    if clean.is_empty() {
        return msg("Le code de sauvegarde est vide.");
    }
    let decoded_input = if clean.contains('%') {
        url_decode(clean)
    } else {
        clean.to_string()
    };

    let (layers, inner) = codec::unwrap(decoded_input.as_bytes())?;
    let parsed = parse(&inner);
    let format = match parsed {
        Parsed::Json(_) => "json",
        Parsed::Ini(_) => "ini",
        Parsed::Gvas(_) => "gvas",
        Parsed::Nrbf(_) | Parsed::MultiNrbf(_) => "nrbf",
        Parsed::Sol(_) => "sol",
        Parsed::Renpy(_) => "renpy",
        Parsed::Reg(_) => "reg",
        Parsed::Binary => "binary",
    };
    let (fields, truncated) = fields_of(&parsed);
    let raw_text = codec::text_of(&inner).map(|t| t.to_string());
    Ok(SaveDocument {
        format: format.into(),
        layers: layers.iter().map(|x| x.label().to_string()).collect(),
        fields,
        truncated,
        size_bytes: inner.len(),
        raw_text,
    })
}

/// Ré-encode un contenu avec les couches indiquées (ex. LZString, Base64, Gzip...).
pub fn encode_save_code(layer_names: &[String], content: &str) -> Result<String> {
    let mut layers = Vec::new();
    for name in layer_names {
        if let Some(l) = codec::Layer::parse_label(name) {
            layers.push(l);
        }
    }
    let wrapped = codec::wrap(&layers, content.as_bytes().to_vec())?;
    if let Ok(s) = String::from_utf8(wrapped.clone()) {
        Ok(s)
    } else {
        use base64::{engine::general_purpose::STANDARD, Engine};
        Ok(STANDARD.encode(&wrapped))
    }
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
    use base64::Engine;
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

    #[test]
    fn decode_et_encode_save_code() {
        let original_json = r#"{"score":100,"hero":"Robin"}"#;
        // Encodage base64
        let b64 = base64::engine::general_purpose::STANDARD.encode(original_json.as_bytes());
        let doc = decode_save_code(&b64).expect("décodage code base64");
        assert_eq!(doc.format, "json");
        assert_eq!(doc.layers, vec!["base64"]);
        assert_eq!(doc.fields.len(), 2);

        // Ré-encodage avec couche base64
        let modified_json = r#"{"score":999,"hero":"Robin"}"#;
        let encoded = encode_save_code(&doc.layers, modified_json).expect("ré-encodage");
        let re_doc = decode_save_code(&encoded).expect("re-décodage");
        let score_field = re_doc.fields.iter().find(|f| f.path == vec!["score"]).unwrap();
        assert_eq!(score_field.value, json!(999));
    }

    #[test]
    fn decode_unity_binary_prefix() {
        // En-tête NRBF minimal
        let mut nrbf = vec![
            0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        // BinaryLibrary (12) + "Assembly-CSharp"
        nrbf.push(0x0C);
        nrbf.extend_from_slice(&1i32.to_le_bytes());
        nrbf.push(4); // length
        nrbf.extend_from_slice(b"Game");
        // ClassWithMembersAndTypes (5)
        nrbf.push(0x05);
        nrbf.extend_from_slice(&1i32.to_le_bytes()); // objectId
        nrbf.push(4); // name len
        nrbf.extend_from_slice(b"Slot");
        nrbf.extend_from_slice(&1i32.to_le_bytes()); // 1 member
        nrbf.push(4); // "gold" len
        nrbf.extend_from_slice(b"gold");
        nrbf.push(0); // Primitive
        nrbf.push(8); // Int32
        nrbf.extend_from_slice(&1i32.to_le_bytes()); // libId
        nrbf.extend_from_slice(&250i32.to_le_bytes()); // gold = 250
        nrbf.push(0x0B); // MessageEnd

        // Format Yes, Your Grace : "Binary" + Base64
        let b64 = base64::engine::general_purpose::STANDARD.encode(&nrbf);
        let save_code = format!("Binary{b64}");

        let doc = decode_save_code(&save_code).expect("décodage Unity Binary");
        assert_eq!(doc.format, "nrbf");
        assert_eq!(doc.layers, vec!["unity_binary"]);
        assert_eq!(doc.fields[0].path, vec!["gold"]);
        assert_eq!(doc.fields[0].value, json!(250));
    }

    /// Simule un fichier Yes, Your Grace avec deux lignes : « Binary... » et « ||... »
    #[test]
    fn multi_nrbf_yes_your_grace() {
        // Construit un blob NRBF minimal avec un champ Int32
        fn build_nrbf_blob(field_name: &str, value: i32) -> Vec<u8> {
            let mut buf = Vec::new();
            // SerializationHeaderRecord
            buf.push(0x00);
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.extend_from_slice(&(-1i32).to_le_bytes());
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
            // BinaryLibrary
            buf.push(0x0C);
            buf.extend_from_slice(&2i32.to_le_bytes());
            buf.push(4);
            buf.extend_from_slice(b"Game");
            // ClassWithMembersAndTypes
            buf.push(0x05);
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.push(4);
            buf.extend_from_slice(b"Save");
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.push(field_name.len() as u8);
            buf.extend_from_slice(field_name.as_bytes());
            buf.push(0); // Primitive
            buf.push(8); // Int32
            buf.extend_from_slice(&2i32.to_le_bytes()); // libId
            buf.extend_from_slice(&value.to_le_bytes());
            buf.push(0x0B); // MessageEnd
            buf
        }

        let blob1 = build_nrbf_blob("gold", 500);
        let blob2 = build_nrbf_blob("food", 200);

        let b64_1 = base64::engine::general_purpose::STANDARD.encode(&blob1);
        let b64_2 = base64::engine::general_purpose::STANDARD.encode(&blob2);

        // Fichier multi-lignes : première ligne « Binary... », deuxième « ||... »
        let file_content = format!("Binary{b64_1}\n||{b64_2}");
        let inner = file_content.as_bytes();

        let parsed = parse(inner);
        let (fields, _truncated) = fields_of(&parsed);

        // Vérifie qu'on a 2 champs dans 2 blobs
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].path, vec!["Blob 0", "gold"]);
        assert_eq!(fields[0].value, json!(500));
        assert_eq!(fields[1].path, vec!["Blob 1", "food"]);
        assert_eq!(fields[1].value, json!(200));

        // Vérifie que le format est bien nrbf
        match &parsed {
            Parsed::MultiNrbf(blobs) => {
                assert_eq!(blobs.len(), 2);
                assert_eq!(blobs[0].prefix, "Binary");
                assert_eq!(blobs[1].prefix, "||");
            }
            _ => panic!("attendu MultiNrbf, obtenu autre chose"),
        }
    }
}
