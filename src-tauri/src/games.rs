//! Détection des dossiers de sauvegarde : base de jeux connus + heuristique + dossiers perso.

use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const KNOWN_DB: &str = include_str!("../known_games.json");

/// Extensions typiques de fichiers de sauvegarde (détection heuristique).
const SAVE_EXT: &[&str] = &[
    "sav", "save", "sl2", "ess", "fos", "rsav", "sr", "savegame", "dat", "profile", "zsav",
];
/// Extensions que l'éditeur sait lire/écrire.
pub const EDITABLE_EXT: &[&str] = &[
    "json", "ini", "sav", "save", "dat", "rpgsave", "rmmzsave", "es3", "sol", "gz",
];
/// Dossiers système / moteurs à ignorer pendant l'heuristique.
const IGNORED: &[&str] = &[
    "unity", "crashreports", "crashes", "temp", "cache", "logs", "microsoft", "nvidia",
];

#[derive(Deserialize)]
struct KnownGame {
    name: String,
    paths: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DetectedGame {
    pub id: String,
    pub name: String,
    pub save_path: String,
    /// "known" | "heuristic" | "custom"
    pub source: String,
    pub file_count: usize,
    pub size_bytes: u64,
    pub last_modified: Option<u64>,
    pub editable_count: usize,
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "game".into()
    } else {
        out
    }
}

/// Remplace un jeton `{Documents}`, `{AppData}`… par le vrai dossier de l'utilisateur.
fn expand(template: &str) -> Option<PathBuf> {
    let end = template.find('}')?;
    let token = &template[1..end];
    let rest = template[end + 1..].trim_start_matches(['/', '\\']);
    let base = match token {
        "Documents" => dirs::document_dir(),
        "AppData" => dirs::config_dir(),          // Roaming sous Windows
        "LocalAppData" => dirs::data_local_dir(), // Local sous Windows
        "LocalLow" => dirs::home_dir().map(|h| h.join("AppData").join("LocalLow")),
        "SavedGames" => dirs::home_dir().map(|h| h.join("Saved Games")),
        "Home" => dirs::home_dir(),
        _ => None,
    }?;
    Some(base.join(rest))
}

#[derive(Default)]
struct Stats {
    files: usize,
    size: u64,
    modified: Option<u64>,
    editable: usize,
    save_like: bool,
}

fn stats(path: &Path) -> Stats {
    let mut s = Stats::default();
    let files = WalkDir::new(path)
        .max_depth(5)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .take(20_000);
    for e in files {
        let Ok(md) = e.metadata() else { continue };
        s.files += 1;
        s.size += md.len();
        if let Ok(d) = md.modified().and_then(|t| {
            t.duration_since(UNIX_EPOCH)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))
        }) {
            let secs = d.as_secs();
            if s.modified.map_or(true, |m| secs > m) {
                s.modified = Some(secs);
            }
        }
        let ext = e
            .path()
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.to_ascii_lowercase())
            .unwrap_or_default();
        if EDITABLE_EXT.contains(&ext.as_str()) {
            s.editable += 1;
        }
        if SAVE_EXT.contains(&ext.as_str()) {
            s.save_like = true;
        }
    }
    s
}

fn child_dirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

fn is_ignored(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .map(|n| IGNORED.contains(&n.to_ascii_lowercase().as_str()))
        .unwrap_or(true)
}

fn make_game(name: &str, path: &Path, source: &str, st: Stats) -> DetectedGame {
    DetectedGame {
        id: slugify(name),
        name: name.to_string(),
        save_path: path.to_string_lossy().into_owned(),
        source: source.into(),
        file_count: st.files,
        size_bytes: st.size,
        last_modified: st.modified,
        editable_count: st.editable,
    }
}

fn overlaps(claimed: &[PathBuf], p: &Path) -> bool {
    claimed.iter().any(|c| c.starts_with(p) || p.starts_with(c))
}

/// Scanne les emplacements standards + les dossiers ajoutés par l'utilisateur.
pub fn scan(extra_paths: &[String]) -> Result<Vec<DetectedGame>> {
    let db: Vec<KnownGame> = serde_json::from_str(KNOWN_DB)?;
    let mut games: Vec<DetectedGame> = Vec::new();
    let mut claimed: Vec<PathBuf> = Vec::new();

    // 1) Jeux connus
    for g in &db {
        for tpl in &g.paths {
            let Some(p) = expand(tpl) else { continue };
            if !p.is_dir() {
                continue;
            }
            let st = stats(&p);
            if st.files > 0 {
                games.push(make_game(&g.name, &p, "known", st));
                claimed.push(p);
                break;
            }
        }
    }

    // 2) Dossiers ajoutés manuellement
    for raw in extra_paths {
        let p = PathBuf::from(raw);
        if !p.is_dir() || claimed.iter().any(|c| c == &p) {
            continue;
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Jeu personnalisé".into());
        let st = stats(&p);
        games.push(make_game(&name, &p, "custom", st));
        claimed.push(p);
    }

    // 3) Heuristique : Documents/My Games/*, Saved Games/*, LocalLow/*/*
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(docs) = dirs::document_dir() {
        candidates.extend(child_dirs(&docs.join("My Games")));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.extend(child_dirs(&home.join("Saved Games")));
        for studio in child_dirs(&home.join("AppData").join("LocalLow")) {
            if !is_ignored(&studio) {
                candidates.extend(child_dirs(&studio));
            }
        }
    }
    for p in candidates {
        if is_ignored(&p) || overlaps(&claimed, &p) {
            continue;
        }
        let st = stats(&p);
        if !st.save_like {
            continue;
        }
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        games.push(make_game(&name, &p, "heuristic", st));
        claimed.push(p);
    }

    // Identifiants uniques (deux jeux de même nom → suffixe)
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for g in games.iter_mut() {
        let n = seen.entry(g.id.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            g.id = format!("{}-{}", g.id, n);
        }
    }
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(games)
}
