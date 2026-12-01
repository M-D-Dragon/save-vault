//! Media Vault : indexation non-destructive (in-place) des captures d'écran et clips vidéo par jeu.
//!
//! Sources détectées automatiquement sans dupliquer les fichiers :
//! - Steam (`Steam/userdata/*/760/remote/<appid>/screenshots`, hors dossier `thumbnails`)
//! - NVIDIA App / GeForce Experience (`Videos/NVIDIA/<Jeu>` et `Pictures/NVIDIA/<Jeu>`)
//! - Xbox Game Bar / Captures Windows (`Videos/Captures`, `Pictures/Screenshots`)
//! - Dossiers personnalisés ajoutés par l'utilisateur (OBS, ReShade, etc.)

use crate::error::Result;
use crate::games::{self, DetectedGame};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "avif"];
const VIDEO_EXT: &[&str] = &["mp4", "mkv", "webm", "mov", "avi", "m4v"];
const MAX_MEDIA_FILES: usize = 10_000;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    pub id: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_path: Option<String>,
    pub file_name: String,
    pub kind: String, // "image" | "video"
    pub ext: String,
    pub source: String, // "steam" | "nvidia" | "xbox" | "custom"
    pub size_bytes: u64,
    pub modified: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    pub game_name: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameMediaGroup {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    pub game_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steam_app_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    pub photo_count: usize,
    pub video_count: usize,
    pub total_size_bytes: u64,
    pub latest_modified: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_image: Option<String>,
    pub items: Vec<MediaItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaLibrary {
    pub total_photos: usize,
    pub total_videos: usize,
    pub total_size_bytes: u64,
    pub duplicates_skipped: usize,
    pub groups: Vec<GameMediaGroup>,
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn hash_path(p: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in p.to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    format!("{h:016x}")
}

fn media_kind(path: &Path) -> Option<(&'static str, String)> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if IMAGE_EXT.contains(&ext.as_str()) {
        Some(("image", ext))
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        Some(("video", ext))
    } else {
        None
    }
}

fn modified_secs(md: &fs::Metadata) -> u64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

struct GameMatcher<'a> {
    by_app_id: HashMap<u32, &'a DetectedGame>,
    by_norm_name: Vec<(String, &'a DetectedGame)>,
    steam_names_by_id: HashMap<u32, String>,
}

fn extract_xbox_capture_game_name(file_name: &str) -> Option<String> {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())?
        .trim();
    // Formats Xbox Game Bar : "<Jeu> 03-Nov-26 10_19_36 AM" ou "<Jeu> 2026-11-05 15-38-03"
    let tokens: Vec<(usize, &str)> = stem.match_indices(' ').collect();
    let mut candidate: Option<&str> = None;
    for (idx, _) in tokens {
        let rest = stem[idx + 1..].trim_start();
        let bytes = rest.as_bytes();
        // JJ-Mon-AA (ex: "03-Nov-26", "3-Oct-26")
        let is_mon_date = (bytes.len() >= 9
            && bytes[0].is_ascii_digit()
            && bytes[1].is_ascii_digit()
            && bytes[2] == b'-'
            && bytes[3].is_ascii_alphabetic()
            && bytes[6] == b'-')
            || (bytes.len() >= 8
                && bytes[0].is_ascii_digit()
                && bytes[1] == b'-'
                && bytes[2].is_ascii_alphabetic()
                && bytes[5] == b'-');
        // YYYY-MM-DD ou YYYY_MM_DD
        let is_iso_date = bytes.len() >= 10
            && bytes[0..4].iter().all(|b| b.is_ascii_digit())
            && (bytes[4] == b'-' || bytes[4] == b'_')
            && bytes[5..7].iter().all(|b| b.is_ascii_digit());
        if is_mon_date || is_iso_date {
            candidate = Some(stem[..idx].trim());
            break;
        }
    }
    let name = candidate?.trim_matches(|c: char| c == '-' || c == '_' || c.is_whitespace());
    if name.len() < 3 {
        return None;
    }
    let low = name.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "screenshot" | "screenshots" | "capture" | "captures" | "screen recording" | "desktop" | "windows" | "video"
    ) {
        return None;
    }
    Some(name.to_string())
}

fn find_steam_id_by_title(map: &HashMap<u32, String>, raw_name: &str) -> Option<u32> {
    let target = norm(raw_name);
    if target.len() < 3 {
        return None;
    }
    map.iter()
        .find(|(_, title)| norm(title) == target)
        .or_else(|| {
            map.iter()
                .find(|(_, title)| target.len() >= 5 && norm(title).contains(&target))
        })
        .map(|(&id, _)| id)
}

impl<'a> GameMatcher<'a> {
    fn new(games: &'a [DetectedGame], steam_names_by_id: HashMap<u32, String>) -> Self {
        let mut by_app_id = HashMap::new();
        let mut by_norm_name = Vec::new();
        for g in games {
            if let Some(id) = g.steam_app_id {
                by_app_id.entry(id).or_insert(g);
            }
            let k = norm(&g.name);
            if k.len() >= 3 {
                by_norm_name.push((k, g));
            }
        }
        // Trier par longueur décroissante pour privilégier le nom le plus spécifique
        by_norm_name.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        Self {
            by_app_id,
            by_norm_name,
            steam_names_by_id,
        }
    }

    fn match_by_name(&self, raw_name: &str) -> Option<&'a DetectedGame> {
        let target = norm(raw_name);
        if target.len() < 3 {
            return None;
        }
        if let Some((_, g)) = self.by_norm_name.iter().find(|(k, _)| *k == target) {
            return Some(g);
        }
        self.by_norm_name
            .iter()
            .find(|(k, _)| k.len() >= 4 && (target.starts_with(k.as_str()) || target.contains(k.as_str())))
            .map(|(_, g)| *g)
    }

    fn match_by_filename(&self, file_name: &str) -> Option<&'a DetectedGame> {
        let stem = Path::new(file_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(file_name);
        let n = norm(stem);
        self.by_norm_name
            .iter()
            .find(|(k, _)| k.len() >= 3 && n.starts_with(k.as_str()))
            .map(|(_, g)| *g)
    }
}

struct DedupTracker {
    seen_paths: HashSet<String>,
    pending_by_size: HashMap<u64, PathBuf>,
    hashes_by_size: HashMap<u64, Vec<[u8; 32]>>,
    duplicates_skipped: usize,
}

impl DedupTracker {
    fn new() -> Self {
        Self {
            seen_paths: HashSet::new(),
            pending_by_size: HashMap::new(),
            hashes_by_size: HashMap::new(),
            duplicates_skipped: 0,
        }
    }

    fn sha256_file(path: &Path) -> Option<[u8; 32]> {
        let bytes = fs::read(path).ok()?;
        Some(crate::crypto::sha256(&bytes))
    }

    fn accept(&mut self, path: &Path, size_bytes: u64) -> bool {
        let dedup = path.to_string_lossy().to_lowercase();
        if !self.seen_paths.insert(dedup) {
            return false;
        }
        // Dédoublonnage par contenu SHA-256 dès que deux fichiers ont la même taille (<= 128 Mo)
        if size_bytes == 0 || size_bytes > 128 * 1024 * 1024 {
            return true;
        }
        if let Some(existing_hashes) = self.hashes_by_size.get_mut(&size_bytes) {
            let Some(h) = Self::sha256_file(path) else {
                return true;
            };
            if existing_hashes.contains(&h) {
                self.duplicates_skipped += 1;
                return false;
            }
            existing_hashes.push(h);
            return true;
        }
        if let Some(first_path) = self.pending_by_size.remove(&size_bytes) {
            let Some(h1) = Self::sha256_file(&first_path) else {
                return true;
            };
            let Some(h2) = Self::sha256_file(path) else {
                self.hashes_by_size.insert(size_bytes, vec![h1]);
                return true;
            };
            if h1 == h2 {
                self.hashes_by_size.insert(size_bytes, vec![h1]);
                self.duplicates_skipped += 1;
                return false;
            }
            self.hashes_by_size.insert(size_bytes, vec![h1, h2]);
            return true;
        }
        self.pending_by_size.insert(size_bytes, path.to_path_buf());
        true
    }
}

fn push_item(
    path: &Path,
    thumbnail_path: Option<String>,
    source: &str,
    game_id: Option<String>,
    game_name: String,
    steam_app_id: Option<u32>,
    engine: Option<String>,
    tracker: &mut DedupTracker,
    groups: &mut BTreeMap<String, GameMediaGroup>,
    total_count: &mut usize,
) {
    if *total_count >= MAX_MEDIA_FILES {
        return;
    }
    let Some((kind, ext)) = media_kind(path) else {
        return;
    };
    let Ok(md) = fs::metadata(path) else { return };
    if !md.is_file() || md.len() == 0 {
        return;
    }

    let size_bytes = md.len();
    if !tracker.accept(path, size_bytes) {
        return;
    }

    let path_str = path.to_string_lossy().into_owned();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path_str.clone());
    let modified = modified_secs(&md);

    let group_key = game_id
        .clone()
        .unwrap_or_else(|| format!("media-{}", games::slugify(&game_name)));

    let item = MediaItem {
        id: hash_path(&path_str),
        path: path_str.clone(),
        thumbnail_path: thumbnail_path.clone(),
        file_name,
        kind: kind.to_string(),
        ext,
        source: source.to_string(),
        size_bytes,
        modified,
        game_id: game_id.clone(),
        game_name: game_name.clone(),
    };

    let entry = groups.entry(group_key.clone()).or_insert_with(|| GameMediaGroup {
        key: group_key,
        game_id,
        game_name,
        steam_app_id,
        engine,
        photo_count: 0,
        video_count: 0,
        total_size_bytes: 0,
        latest_modified: 0,
        preview_image: None,
        items: Vec::new(),
    });

    if kind == "image" {
        entry.photo_count += 1;
        if entry.preview_image.is_none() || modified > entry.latest_modified {
            entry.preview_image = Some(thumbnail_path.unwrap_or(path_str));
        }
    } else {
        entry.video_count += 1;
    }
    if entry.steam_app_id.is_none() {
        entry.steam_app_id = steam_app_id;
    }
    entry.total_size_bytes += size_bytes;
    if modified > entry.latest_modified {
        entry.latest_modified = modified;
    }
    entry.items.push(item);
    *total_count += 1;
}

/// Scanne les captures d'écran et vidéos locales (Steam, NVIDIA, Xbox Game Bar, dossiers personnalisés)
/// et les regroupe par jeu sans copier les fichiers.
///
/// Lorsque `include_all_media` vaut `false`, seuls les médias associés à un jeu détecté (ou situés dans un
/// dossier dédié par jeu Steam/NVIDIA) sont inclus. Lorsqu'il vaut `true`, toutes les captures Xbox Game Bar
/// ainsi que les images/vidéos des bibliothèques `Images` et `Vidéos` du PC sont également indexées.
pub fn scan_media(games: &[DetectedGame], extra_dirs: &[String], include_all_media: bool) -> Result<MediaLibrary> {
    let steam_names_by_id = games::load_steam_appid_names();
    let matcher = GameMatcher::new(games, steam_names_by_id);

    let mut tracker = DedupTracker::new();
    let mut groups: BTreeMap<String, GameMediaGroup> = BTreeMap::new();
    let mut total_count = 0usize;

    // 1. Steam Screenshots : {Steam}/userdata/<uid>/760/remote/<appid>/screenshots
    if let Some(steam_dir) = games::find_steam_dir_pub() {
        let userdata = steam_dir.join("userdata");
        if let Ok(users) = fs::read_dir(userdata) {
            for u in users.filter_map(|e| e.ok()) {
                let remote = u.path().join("760").join("remote");
                if !remote.is_dir() {
                    continue;
                }
                let Ok(apps) = fs::read_dir(remote) else { continue };
                for app_entry in apps.filter_map(|e| e.ok()) {
                    let app_str = app_entry.file_name().to_string_lossy().into_owned();
                    let Ok(appid) = app_str.parse::<u32>() else { continue };
                    let shots_dir = app_entry.path().join("screenshots");
                    if !shots_dir.is_dir() {
                        continue;
                    }
                    let thumbs_dir = shots_dir.join("thumbnails");
                    let matched_game = matcher.by_app_id.get(&appid).copied().or_else(|| {
                        matcher
                            .steam_names_by_id
                            .get(&appid)
                            .and_then(|n| matcher.match_by_name(n))
                    });
                    if !include_all_media && matched_game.is_none() && !matcher.steam_names_by_id.contains_key(&appid) {
                        continue;
                    }
                    let game_id = matched_game.map(|g| g.id.clone());
                    let game_name = matched_game
                        .map(|g| g.name.clone())
                        .or_else(|| matcher.steam_names_by_id.get(&appid).cloned())
                        .unwrap_or_else(|| format!("Steam #{appid}"));
                    let engine = matched_game.map(|g| g.engine.clone());

                    let Ok(files) = fs::read_dir(&shots_dir) else { continue };
                    for f in files.filter_map(|e| e.ok()) {
                        if f.file_type().map(|t| t.is_file()).unwrap_or(false) {
                            let thumb_path = thumbs_dir
                                .join(f.file_name())
                                .is_file()
                                .then(|| thumbs_dir.join(f.file_name()).to_string_lossy().into_owned());
                            push_item(
                                &f.path(),
                                thumb_path,
                                "steam",
                                game_id.clone(),
                                game_name.clone(),
                                Some(appid),
                                engine.clone(),
                                &mut tracker,
                                &mut groups,
                                &mut total_count,
                            );
                        }
                    }
                }
            }
        }
    }

    // 2. NVIDIA App / GeForce Experience : {Videos}/NVIDIA/<Jeu> et {Pictures}/NVIDIA/<Jeu>
    for base_opt in [dirs::video_dir(), dirs::picture_dir()] {
        let Some(base) = base_opt else { continue };
        let nv = base.join("NVIDIA");
        if !nv.is_dir() {
            continue;
        }
        let Ok(subdirs) = fs::read_dir(&nv) else { continue };
        for sub in subdirs.filter_map(|e| e.ok()) {
            if !sub.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let folder_name = sub.file_name().to_string_lossy().into_owned();
            let matched = matcher.match_by_name(&folder_name);
            let game_id = matched.map(|g| g.id.clone());
            let game_name = matched.map(|g| g.name.clone()).unwrap_or(folder_name);
            let steam_app_id = matched.and_then(|g| g.steam_app_id);
            let engine = matched.map(|g| g.engine.clone());

            for e in WalkDir::new(sub.path())
                .max_depth(2)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
            {
                push_item(
                    e.path(),
                    None,
                    "nvidia",
                    game_id.clone(),
                    game_name.clone(),
                    steam_app_id,
                    engine.clone(),
                    &mut tracker,
                    &mut groups,
                    &mut total_count,
                );
            }
        }
    }

    // 3. Xbox Game Bar & Captures Windows : {Videos}/Captures, {Pictures}/Screenshots
    let win_dirs: Vec<PathBuf> = [
        dirs::video_dir().map(|d| d.join("Captures")),
        dirs::picture_dir().map(|d| d.join("Screenshots")),
    ]
    .into_iter()
    .flatten()
    .filter(|p| p.is_dir())
    .collect();

    for wdir in win_dirs {
        for e in WalkDir::new(&wdir)
            .max_depth(2)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let fname = e.file_name().to_string_lossy();
            let extracted = extract_xbox_capture_game_name(&fname);
            let matched = matcher
                .match_by_filename(&fname)
                .or_else(|| extracted.as_deref().and_then(|n| matcher.match_by_name(n)));

            let guessed_steam_id = if matched.is_none() {
                extracted
                    .as_deref()
                    .and_then(|n| find_steam_id_by_title(&matcher.steam_names_by_id, n))
            } else {
                None
            };

            if !include_all_media && matched.is_none() && guessed_steam_id.is_none() {
                continue;
            }
            let game_id = matched.map(|g| g.id.clone());
            let game_name = matched
                .map(|g| g.name.clone())
                .or(extracted)
                .unwrap_or_else(|| "Xbox Game Bar / Windows".to_string());
            let steam_app_id = matched.and_then(|g| g.steam_app_id).or(guessed_steam_id);
            let engine = matched.map(|g| g.engine.clone());

            push_item(
                e.path(),
                None,
                "xbox",
                game_id,
                game_name,
                steam_app_id,
                engine,
                &mut tracker,
                &mut groups,
                &mut total_count,
            );
        }
    }

    // 4. Dossiers personnalisés (OBS, ReShade, dossiers choisis par l'utilisateur)
    for raw_dir in extra_dirs {
        let root = PathBuf::from(raw_dir);
        if !root.is_dir() {
            continue;
        }
        let root_name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Captures perso".to_string());

        for e in WalkDir::new(&root)
            .max_depth(3)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let rel = e.path().strip_prefix(&root).unwrap_or(e.path());
            let first_sub = rel
                .components()
                .next()
                .filter(|_| rel.components().count() > 1)
                .map(|c| c.as_os_str().to_string_lossy().into_owned());
            let fname = e.file_name().to_string_lossy();

            let matched = first_sub
                .as_deref()
                .and_then(|s| matcher.match_by_name(s))
                .or_else(|| matcher.match_by_filename(&fname))
                .or_else(|| matcher.match_by_name(&root_name));

            if !include_all_media && matched.is_none() && first_sub.is_none() {
                continue;
            }

            let game_id = matched.map(|g| g.id.clone());
            let game_name = matched
                .map(|g| g.name.clone())
                .or(first_sub)
                .unwrap_or_else(|| root_name.clone());
            let steam_app_id = matched.and_then(|g| g.steam_app_id);
            let engine = matched.map(|g| g.engine.clone());

            push_item(
                e.path(),
                None,
                "custom",
                game_id,
                game_name,
                steam_app_id,
                engine,
                &mut tracker,
                &mut groups,
                &mut total_count,
            );
        }
    }

    // 5. Mode « Tout afficher (PC) » : indexe aussi les dossiers généraux Images et Vidéos
    if include_all_media {
        for (base_opt, default_album) in [
            (dirs::picture_dir(), "Images PC"),
            (dirs::video_dir(), "Vidéos PC"),
        ] {
            let Some(base) = base_opt else { continue };
            if !base.is_dir() {
                continue;
            }
            for e in WalkDir::new(&base)
                .max_depth(3)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
            {
                let rel = e.path().strip_prefix(&base).unwrap_or(e.path());
                let first_sub = rel
                    .components()
                    .next()
                    .filter(|_| rel.components().count() > 1)
                    .map(|c| c.as_os_str().to_string_lossy().into_owned());
                let fname = e.file_name().to_string_lossy();
                let matched = first_sub
                    .as_deref()
                    .and_then(|s| matcher.match_by_name(s))
                    .or_else(|| matcher.match_by_filename(&fname));

                let game_id = matched.map(|g| g.id.clone());
                let game_name = matched
                    .map(|g| g.name.clone())
                    .or(first_sub)
                    .unwrap_or_else(|| default_album.to_string());
                let steam_app_id = matched.and_then(|g| g.steam_app_id);
                let engine = matched.map(|g| g.engine.clone());

                push_item(
                    e.path(),
                    None,
                    "custom",
                    game_id,
                    game_name,
                    steam_app_id,
                    engine,
                    &mut tracker,
                    &mut groups,
                    &mut total_count,
                );
            }
        }
    }

    let mut out_groups: Vec<GameMediaGroup> = groups.into_values().collect();
    for g in &mut out_groups {
        g.items.sort_by(|a, b| b.modified.cmp(&a.modified));
    }
    out_groups.sort_by(|a, b| b.latest_modified.cmp(&a.latest_modified));

    let total_photos = out_groups.iter().map(|g| g.photo_count).sum();
    let total_videos = out_groups.iter().map(|g| g.video_count).sum();
    let total_size_bytes = out_groups.iter().map(|g| g.total_size_bytes).sum();

    Ok(MediaLibrary {
        total_photos,
        total_videos,
        total_size_bytes,
        duplicates_skipped: tracker.duplicates_skipped,
        groups: out_groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_media_regroupe_images_et_videos_par_jeu() {
        let dir = std::env::temp_dir().join(format!("sv_media_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let game_dir = dir.join("Elden Ring");
        fs::create_dir_all(&game_dir).unwrap();
        fs::write(game_dir.join("boss.png"), b"pngdata-unique").unwrap();
        fs::write(game_dir.join("boss_copy.png"), b"pngdata-unique").unwrap(); // doublon exact SHA-256
        fs::write(game_dir.join("clip.mp4"), b"mp4data").unwrap();
        fs::write(dir.join("desktop_note.png"), b"desktop").unwrap();

        let games = vec![DetectedGame {
            id: "elden-ring".into(),
            name: "Elden Ring".into(),
            save_path: "C:/demo".into(),
            source: "known".into(),
            file_count: 1,
            size_bytes: 100,
            last_modified: None,
            editable_count: 1,
            missing: false,
            steam_app_id: Some(1245620),
            launcher: "steam".into(),
            engine: "fromsoftware".into(),
        }];

        let games_only = scan_media(&games, &[dir.to_string_lossy().into_owned()], false).unwrap();
        let er = games_only.groups.iter().find(|g| g.game_id.as_deref() == Some("elden-ring")).unwrap();
        assert_eq!(er.photo_count, 1, "le doublon SHA-256 doit être ignoré");
        assert_eq!(er.video_count, 1);
        assert!(games_only.duplicates_skipped >= 1);

        let all_media = scan_media(&games, &[dir.to_string_lossy().into_owned()], true).unwrap();
        assert!(all_media.total_photos >= games_only.total_photos);

        assert_eq!(
            extract_xbox_capture_game_name("The Witcher 3 03-Nov-26 10_19_36 AM.png").as_deref(),
            Some("The Witcher 3")
        );
        assert_eq!(
            extract_xbox_capture_game_name("STAR DIVE 21-Oct-26 9_18_50 AM.png").as_deref(),
            Some("STAR DIVE")
        );
        assert_eq!(extract_xbox_capture_game_name("Screenshot 2026-11-05 153803.png"), None);

        let _ = fs::remove_dir_all(&dir);
    }
}
