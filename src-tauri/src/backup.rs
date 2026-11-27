//! Backups (zip), restauration et import — toujours avec une copie de sécurité avant remplacement.

use crate::error::{msg, AppError, Result};
use crate::games::DetectedGame;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::{fs, time::UNIX_EPOCH};
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub id: String,
    pub path: String,
    pub game_id: String,
    #[serde(default)]
    pub game_name: Option<String>,
    pub label: String,
    pub created_at: u64,
    pub size_bytes: u64,
    #[serde(default)]
    pub pinned: bool,
}

const PINNED_FILE: &str = "pinned.json";

fn read_pinned(dir: &Path) -> HashSet<String> {
    fs::read_to_string(dir.join(PINNED_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

fn write_pinned(dir: &Path, set: &HashSet<String>) -> Result<()> {
    let list: Vec<&String> = set.iter().collect();
    let json = serde_json::to_string_pretty(&list)?;
    let tmp = dir.join(format!("{PINNED_FILE}.part"));
    fs::write(&tmp, json)?;
    fs::rename(&tmp, dir.join(PINNED_FILE))?;
    Ok(())
}

pub fn toggle_pin_backup(root: &Path, game_id: &str, backup_id: &str) -> Result<bool> {
    let _ = backup_file(root, game_id, backup_id)?;
    let dir = game_dir(root, game_id)?;
    let mut set = read_pinned(&dir);
    let now_pinned = if set.contains(backup_id) {
        set.remove(backup_id);
        false
    } else {
        set.insert(backup_id.to_string());
        true
    };
    write_pinned(&dir, &set)?;
    Ok(now_pinned)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn game_dir(root: &Path, game_id: &str) -> Result<PathBuf> {
    if !valid_id(game_id) {
        return msg("Identifiant de jeu invalide.");
    }
    Ok(root.join(game_id))
}

fn backup_file(root: &Path, game_id: &str, backup_id: &str) -> Result<PathBuf> {
    if backup_id.contains(['/', '\\']) || backup_id.contains("..") || !backup_id.ends_with(".zip") {
        return msg("Identifiant de backup invalide.");
    }
    let p = game_dir(root, game_id)?.join(backup_id);
    if !p.is_file() {
        return msg("Ce backup n'existe plus.");
    }
    Ok(p)
}

fn sanitize_label(label: &str) -> String {
    let s: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .take(32)
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "manuel".into() } else { s }
}

fn info_from_path(game_id: &str, p: &Path) -> Result<BackupInfo> {
    let md = fs::metadata(p)?;
    let id = p.file_name().unwrap().to_string_lossy().into_owned();
    let stem = id.trim_end_matches(".zip");
    let label = stem.split_once('_').map(|(_, l)| l).unwrap_or("manuel").to_string();
    let created_at = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let game_name = p.parent().and_then(|dir| {
        fs::read_to_string(dir.join(META_FILE)).ok().and_then(|txt| {
            serde_json::from_str::<GameMeta>(&txt).ok().map(|m| m.name)
        })
    });
    let pinned = p
        .parent()
        .and_then(|dir| p.file_name().map(|f| read_pinned(dir).contains(&f.to_string_lossy().into_owned())))
        .unwrap_or(false);
    Ok(BackupInfo {
        id,
        path: p.to_string_lossy().into_owned(),
        game_id: game_id.into(),
        game_name,
        label,
        created_at,
        size_bytes: md.len(),
        pinned,
    })
}

fn write_zip(src: &Path, dest: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(std::io::BufWriter::new(fs::File::create(dest)?));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(1));
    for entry in WalkDir::new(src).min_depth(1).into_iter().filter_map(|e| e.ok()) {
        let rel = entry
            .path()
            .strip_prefix(src)
            .map_err(|e| AppError::Msg(e.to_string()))?;
        let name = rel.to_string_lossy().replace('\\', "/");
        if entry.file_type().is_dir() {
            zip.add_directory(format!("{name}/"), opts)?;
        } else if entry.file_type().is_file() {
            zip.start_file(name, opts)?;
            let mut f = std::io::BufReader::new(fs::File::open(entry.path())?);
            io::copy(&mut f, &mut zip)?;
        }
    }
    zip.finish()?;
    Ok(())
}

fn prune(dir: &Path, max: usize) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let pinned = read_pinned(dir);
    let mut zips: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "zip"))
        .filter(|p| {
            p.file_name()
                .map(|n| !pinned.contains(&n.to_string_lossy().into_owned()))
                .unwrap_or(true)
        })
        .collect();
    zips.sort(); // les noms commencent par l'horodatage → ordre chronologique
    while zips.len() > max {
        let _ = fs::remove_file(zips.remove(0));
    }
}

pub fn create_backup(
    root: &Path,
    game_id: &str,
    save_path: &Path,
    label: &str,
    max_backups: usize,
) -> Result<BackupInfo> {
    if !save_path.is_dir() {
        return msg("Le dossier de sauvegarde est introuvable.");
    }
    let dir = game_dir(root, game_id)?;
    fs::create_dir_all(&dir)?;

    let label = sanitize_label(label);
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let mut file_name = format!("{ts}_{label}.zip");
    let mut n = 1;
    while dir.join(&file_name).exists() {
        n += 1;
        file_name = format!("{ts}_{label}-{n}.zip");
    }
    let final_path = dir.join(&file_name);
    let part_path = dir.join(format!("{file_name}.part"));

    // Écriture dans un .part puis renommage : jamais d'archive à moitié écrite.
    if let Err(e) = write_zip(save_path, &part_path) {
        let _ = fs::remove_file(&part_path);
        return Err(e);
    }
    fs::rename(&part_path, &final_path)?;
    if max_backups > 0 {
        prune(&dir, max_backups);
    }
    info_from_path(game_id, &final_path)
}

/// Copie atomiquement un backup vers un dossier miroir local (OneDrive, NAS, disque externe, etc.).
pub fn mirror_backup_to_cloud(backup_zip: &Path, game_id: &str, mirror_dir: &Path) -> Result<()> {
    if !backup_zip.is_file() {
        return Ok(());
    }
    let clean_id: String = game_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean_id.is_empty() {
        return msg("Identifiant de jeu invalide pour le miroir.");
    }
    let dest_dir = mirror_dir.join("SaveVault").join(clean_id);
    fs::create_dir_all(&dest_dir)?;
    let Some(name) = backup_zip.file_name() else { return Ok(()) };
    let dest_file = dest_dir.join(name);
    let part_file = dest_dir.join(format!("{}.part", name.to_string_lossy()));
    fs::copy(backup_zip, &part_file)?;
    fs::rename(&part_file, &dest_file)?;
    Ok(())
}

pub fn list_backups(root: &Path, game_id: &str) -> Result<Vec<BackupInfo>> {
    let dir = game_dir(root, game_id)?;
    let Ok(rd) = fs::read_dir(&dir) else { return Ok(vec![]) };
    let mut out: Vec<BackupInfo> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "zip"))
        .filter_map(|p| info_from_path(game_id, &p).ok())
        .collect();
    out.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(out)
}

/// Liste tous les backups existants dans le coffre, tous jeux confondus, triés par date décroissante.
pub fn list_all_backups(root: &Path) -> Result<Vec<BackupInfo>> {
    let Ok(rd) = fs::read_dir(root) else { return Ok(vec![]) };
    let mut out: Vec<BackupInfo> = Vec::new();
    for entry in rd.filter_map(|e| e.ok()) {
        if !entry.file_type().map_or(false, |ft| ft.is_dir()) {
            continue;
        }
        let game_id = entry.file_name().to_string_lossy().into_owned();
        if !valid_id(&game_id) {
            continue;
        }
        if let Ok(backups) = list_backups(root, &game_id) {
            out.extend(backups);
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

pub fn delete_backup(root: &Path, game_id: &str, backup_id: &str) -> Result<()> {
    fs::remove_file(backup_file(root, game_id, backup_id)?)?;
    Ok(())
}

/// Supprime tous les backups d'un jeu (et sa fiche `game.json`). Renvoie le nombre de backups supprimés.
pub fn delete_all_backups(root: &Path, game_id: &str) -> Result<usize> {
    let dir = game_dir(root, game_id)?;
    let mut count = 0;
    if let Ok(rd) = fs::read_dir(&dir) {
        for p in rd.filter_map(|e| e.ok()).map(|e| e.path()) {
            match p.extension().and_then(|x| x.to_str()) {
                Some("zip") => {
                    fs::remove_file(&p)?;
                    count += 1;
                }
                Some("part") => {
                    let _ = fs::remove_file(&p);
                }
                _ => {}
            }
        }
    }
    let _ = fs::remove_file(dir.join(META_FILE));
    let _ = fs::remove_dir(&dir); // seulement si le dossier est vide
    Ok(count)
}

/* ------------------- Fiche du jeu (retrouver un jeu supprimé) ------------------- */

const META_FILE: &str = "game.json";

/// Mémorise le nom et l'emplacement d'un jeu à côté de ses backups : si sa sauvegarde est supprimée,
/// le jeu reste visible dans « Mes Jeux » et ses backups restent restaurables.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameMeta {
    pub name: String,
    pub save_path: String,
    pub source: String,
    #[serde(default)]
    pub launcher: Option<String>,
    #[serde(default)]
    pub engine: Option<String>,
}

pub fn write_meta(root: &Path, game_id: &str, meta: &GameMeta) -> Result<()> {
    let dir = game_dir(root, game_id)?;
    fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(meta)?;
    let file = dir.join(META_FILE);
    if fs::read_to_string(&file).map_or(false, |old| old == json) {
        return Ok(()); // rien n'a changé : pas d'écriture inutile
    }
    fs::write(file, json)?;
    Ok(())
}

fn same_path(a: &str, b: &str) -> bool {
    let n = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    n(a) == n(b)
}

/// Après un scan : met à jour la fiche des jeux qui ont des backups, puis ajoute les jeux disparus
/// (dossier de sauvegarde absent) dont il reste des backups, marqués `missing`.
pub fn sync_games(root: &Path, games: &mut Vec<DetectedGame>) {
    for g in games.iter() {
        if root.join(&g.id).is_dir() {
            let meta = GameMeta {
                name: g.name.clone(),
                save_path: g.save_path.clone(),
                source: g.source.clone(),
                launcher: Some(g.launcher.clone()),
                engine: Some(g.engine.clone()),
            };
            let _ = write_meta(root, &g.id, &meta);
        }
    }
    let Ok(rd) = fs::read_dir(root) else { return };
    for entry in rd.filter_map(|e| e.ok()) {
        let id = entry.file_name().to_string_lossy().into_owned();
        if !valid_id(&id) || games.iter().any(|g| g.id == id) {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path().join(META_FILE)) else { continue };
        let Ok(meta) = serde_json::from_str::<GameMeta>(&text) else { continue };
        // Le dossier existe encore (ex. suivi retiré par l'utilisateur) : ce n'est pas une sauvegarde supprimée.
        if Path::new(&meta.save_path).exists() || games.iter().any(|g| same_path(&g.save_path, &meta.save_path)) {
            continue;
        }
        if list_backups(root, &id).map_or(true, |b| b.is_empty()) {
            let _ = fs::remove_file(entry.path().join(META_FILE));
            let _ = fs::remove_dir(entry.path());
            continue;
        }
        games.push(DetectedGame {
            id,
            name: meta.name,
            save_path: meta.save_path,
            source: meta.source,
            file_count: 0,
            size_bytes: 0,
            last_modified: None,
            editable_count: 0,
            missing: true,
            steam_app_id: None,
            launcher: meta.launcher.unwrap_or_else(|| "other".into()),
            engine: meta.engine.unwrap_or_else(|| "custom".into()),
        });
    }
}

/* ------------------------- Suppression d'une sauvegarde ------------------------- */

fn norm_parts(p: &Path) -> Vec<String> {
    p.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
            Component::Prefix(x) => Some(x.as_os_str().to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

/// Dossiers qu'on ne supprimera jamais, ni aucun de leurs parents.
fn protected_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [
        dirs::home_dir(),
        dirs::document_dir(),
        dirs::desktop_dir(),
        dirs::download_dir(),
        dirs::picture_dir(),
        dirs::audio_dir(),
        dirs::video_dir(),
        dirs::config_dir(),
        dirs::data_local_dir(),
        dirs::public_dir(),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(h) = dirs::home_dir() {
        for n in ["Saved Games", "AppData", "OneDrive"] {
            v.push(h.join(n));
        }
        v.push(h.join("AppData").join("LocalLow"));
    }
    if let Some(d) = dirs::document_dir() {
        v.push(d.join("My Games"));
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        v.push(PathBuf::from(pd));
    }
    for sys in [r"C:\Windows", r"C:\Program Files", r"C:\Program Files (x86)"] {
        v.push(PathBuf::from(sys));
    }
    v
}

/// Refuse un chemin trop général (racine d'un disque, dossier personnel, Documents, AppData…).
fn ensure_deletable(path: &Path) -> Result<()> {
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return crate::error::coded("UNSAFE_PATH", "Traversée de répertoire (« .. ») refusée par sécurité.");
    }
    let me = norm_parts(path);
    if me.len() < 2 {
        return crate::error::coded("UNSAFE_PATH", "Chemin trop général : suppression refusée.");
    }
    for p in protected_dirs() {
        let pp = norm_parts(&p);
        if me.len() <= pp.len() && pp[..me.len()] == me[..] {
            return crate::error::coded(
                "UNSAFE_PATH",
                "Ce dossier est un dossier système ou personnel : suppression refusée.",
            );
        }
    }
    Ok(())
}

/// Supprime le dossier de sauvegarde complet d'un jeu. Par défaut, un backup « avant-suppression »
/// est créé d'abord (et la suppression est annulée s'il échoue).
/// Le dossier est renommé avant d'être effacé : si le jeu garde un fichier ouvert, on le sait tout de suite
/// et rien n'est supprimé à moitié.
pub fn delete_save(
    root: &Path,
    game_id: &str,
    save_path: &Path,
    backup_first: bool,
    max_backups: usize,
) -> Result<()> {
    game_dir(root, game_id)?; // valide l'identifiant
    if !save_path.is_dir() {
        return crate::error::coded("NOT_FOUND", "Le dossier de sauvegarde est introuvable.");
    }
    ensure_deletable(save_path)?;
    if backup_first {
        create_backup(root, game_id, save_path, "avant-suppression", max_backups)?;
    }
    let parent = save_path
        .parent()
        .ok_or_else(|| AppError::Msg("Chemin de sauvegarde invalide.".into()))?;
    let name = folder_name(save_path);
    let doomed = parent.join(format!("{name}.savevault_del"));
    if doomed.exists() {
        fs::remove_dir_all(&doomed)?;
    }
    if let Err(e) = fs::rename(save_path, &doomed) {
        return crate::error::coded(
            "GAME_OPEN",
            format!("Impossible de déplacer le dossier (le jeu est-il fermé ?) : {e}"),
        );
    }
    if let Err(e) = fs::remove_dir_all(&doomed) {
        let _ = fs::rename(&doomed, save_path); // on remet ce qui reste à sa place
        return msg(format!("Suppression incomplète : {e}"));
    }
    Ok(())
}

/// Supprime un ou plusieurs fichiers de sauvegarde spécifiques d'un jeu (nettoyage d'anciens slots).
/// Par défaut, un backup de sécurité « avant-suppression-fichier » est créé d'abord.
/// Chaque fichier supprimé doit se trouver obligatoirement à l'intérieur du dossier de sauvegarde du jeu.
pub fn delete_save_files(
    root: &Path,
    game_id: &str,
    save_path: &Path,
    file_paths: &[String],
    backup_first: bool,
    max_backups: usize,
) -> Result<usize> {
    game_dir(root, game_id)?; // Valide l'identifiant du jeu
    if !save_path.is_dir() {
        return msg("Le dossier de sauvegarde est introuvable.");
    }
    ensure_deletable(save_path)?;
    if file_paths.is_empty() {
        return Ok(0);
    }

    let canonical_save = save_path
        .canonicalize()
        .map_err(|_| AppError::Msg("Dossier de sauvegarde introuvable.".into()))?;

    // Valider au préalable TOUS les fichiers avant de commencer toute suppression
    let mut resolved_files: Vec<PathBuf> = Vec::with_capacity(file_paths.len());
    for raw in file_paths {
        let p = Path::new(raw);
        let target = if p.is_absolute() {
            p.to_path_buf()
        } else {
            save_path.join(p)
        };
        let canonical_file = target
            .canonicalize()
            .map_err(|_| AppError::Msg(format!("Fichier introuvable : {}", raw)))?;

        // Sécurité stricte : le fichier doit être strictement contenu dans le dossier de sauvegarde
        if !canonical_file.starts_with(&canonical_save) || canonical_file == canonical_save {
            return msg("Suppression refusée : le fichier est hors du dossier de sauvegarde.");
        }
        if !canonical_file.is_file() {
            return msg("Suppression refusée : la cible n'est pas un fichier.");
        }
        if !resolved_files.contains(&canonical_file) {
            resolved_files.push(canonical_file);
        }
    }

    // Backup de sécurité préalable si demandé
    if backup_first {
        create_backup(root, game_id, save_path, "avant-suppression-fichier", max_backups)?;
    }

    // Suppression sécurisée : renommer d'abord en .savevault_del pour détecter tout verrou actif (jeu ouvert),
    // puis effacer.
    let mut deleted_count = 0;
    for file in resolved_files {
        let parent = file
            .parent()
            .ok_or_else(|| AppError::Msg("Emplacement de fichier invalide.".into()))?;
        let file_name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into());
        let doomed = parent.join(format!("{file_name}.savevault_del"));
        if doomed.exists() {
            let _ = fs::remove_file(&doomed);
        }
        if let Err(e) = fs::rename(&file, &doomed) {
            return msg(format!(
                "Impossible de supprimer le fichier {file_name} (le jeu est-il ouvert ?) : {e}"
            ));
        }
        if let Err(e) = fs::remove_file(&doomed) {
            let _ = fs::rename(&doomed, &file); // Restauration en place si échec de suppression
            return msg(format!("Suppression incomplète de {file_name} : {e}"));
        }

        // Si le sous-dossier parent est devenu vide et se trouve dans le dossier de sauvegarde, on le nettoie
        if parent != canonical_save && parent.starts_with(&canonical_save) {
            if let Ok(mut rd) = fs::read_dir(parent) {
                if rd.next().is_none() {
                    let _ = fs::remove_dir(parent);
                }
            }
        }

        deleted_count += 1;
    }

    Ok(deleted_count)
}

fn extract_zip(zip_path: &Path, dest: &Path, folder_name: &str) -> Result<()> {
    let mut archive = ZipArchive::new(std::io::BufReader::new(fs::File::open(zip_path)?))?;

    // Analyse : refuse les chemins dangereux (zip-slip) et détecte un dossier racine unique.
    let mut tops: HashSet<String> = HashSet::new();
    let mut root_file = false;
    for i in 0..archive.len() {
        let f = archive.by_index(i)?;
        let Some(p) = f.enclosed_name() else {
            return msg("L'archive contient un chemin dangereux : import refusé.");
        };
        let mut comps = p.components();
        if let Some(first) = comps.next() {
            tops.insert(first.as_os_str().to_string_lossy().to_lowercase());
            if comps.next().is_none() && f.is_file() {
                root_file = true;
            }
        }
    }
    // Sauvegarde téléchargée emballée dans un dossier du même nom que la cible → on l'aplatit.
    let strip = tops.len() == 1 && !root_file && tops.contains(&folder_name.to_lowercase());

    const MAX_ARCHIVE_ENTRIES: usize = 20_000;
    const MAX_EXTRACT_BYTES: u64 = 8 * 1024 * 1024 * 1024; // 8 Gio max contre les zip bombs
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return msg("L'archive contient trop de fichiers (limite de sécurité dépassée).");
    }
    let mut extracted_total: u64 = 0;

    for i in 0..archive.len() {
        let mut f = archive.by_index(i)?;
        let Some(rel) = f.enclosed_name() else { continue };
        let rel: PathBuf = if strip { rel.components().skip(1).collect() } else { rel };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(&rel);
        if f.is_dir() {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let remaining = MAX_EXTRACT_BYTES.saturating_sub(extracted_total);
            let mut limited = std::io::Read::take(&mut f, remaining.saturating_add(1));
            let mut w = std::io::BufWriter::new(fs::File::create(&out)?);
            let copied = io::copy(&mut limited, &mut w)?;
            extracted_total = extracted_total.saturating_add(copied);
            if extracted_total > MAX_EXTRACT_BYTES {
                return msg("L'archive dépasse la taille maximale autorisée à l'extraction (8 Gio).");
            }
        }
    }
    Ok(())
}

fn copy_dir(src: &Path, dest: &Path) -> Result<()> {
    for entry in WalkDir::new(src).min_depth(1).into_iter().filter_map(|e| e.ok()) {
        let rel = entry.path().strip_prefix(src).map_err(|e| AppError::Msg(e.to_string()))?;
        let out = dest.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&out)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &out)?;
        }
    }
    Ok(())
}

/// Remplacement sûr : 1) on prépare le nouveau contenu à côté, 2) backup de l'existant,
/// 3) échange par renommages, avec retour arrière si le dernier renommage échoue.
fn replace_with(
    root: &Path,
    game_id: &str,
    save_path: &Path,
    max_backups: usize,
    stage: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    ensure_deletable(save_path)?;
    let parent = save_path
        .parent()
        .ok_or_else(|| AppError::Msg("Chemin de sauvegarde invalide.".into()))?;
    if !parent.exists() {
        fs::create_dir_all(parent)?;
    }
    let name = save_path
        .file_name()
        .ok_or_else(|| AppError::Msg("Chemin de sauvegarde invalide.".into()))?
        .to_string_lossy()
        .into_owned();
    let tmp = parent.join(format!("{name}.savevault_tmp"));
    let old = parent.join(format!("{name}.savevault_old"));

    for p in [&tmp, &old] {
        if p.exists() {
            fs::remove_dir_all(p)?;
        }
    }
    fs::create_dir_all(&tmp)?;

    if let Err(e) = stage(&tmp) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }

    if save_path.exists() {
        if let Err(e) = create_backup(root, game_id, save_path, "avant-remplacement", max_backups) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }
        if let Err(e) = fs::rename(save_path, &old) {
            let _ = fs::remove_dir_all(&tmp);
            return msg(format!(
                "Impossible de remplacer le dossier (le jeu est-il fermé ?) : {e}"
            ));
        }
    }
    if let Err(e) = fs::rename(&tmp, save_path) {
        if old.exists() {
            let _ = fs::rename(&old, save_path);
        }
        let _ = fs::remove_dir_all(&tmp);
        return Err(e.into());
    }
    if old.exists() {
        let _ = fs::remove_dir_all(&old);
    }
    Ok(())
}

fn folder_name(save_path: &Path) -> String {
    save_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn restore_backup(
    root: &Path,
    game_id: &str,
    backup_id: &str,
    save_path: &Path,
    max_backups: usize,
) -> Result<()> {
    let zip_path = backup_file(root, game_id, backup_id)?;
    let fname = folder_name(save_path);
    replace_with(root, game_id, save_path, max_backups, |tmp| {
        extract_zip(&zip_path, tmp, &fname)
    })
}

/// Importe une sauvegarde téléchargée : archive .zip, dossier, ou fichier unique.
pub fn import_save(
    root: &Path,
    game_id: &str,
    source: &Path,
    save_path: &Path,
    max_backups: usize,
) -> Result<()> {
    let fname = folder_name(save_path);
    let is_zip = source
        .extension()
        .map_or(false, |x| x.eq_ignore_ascii_case("zip"));

    if source.is_dir() {
        replace_with(root, game_id, save_path, max_backups, |tmp| copy_dir(source, tmp))
    } else if source.is_file() && is_zip {
        replace_with(root, game_id, save_path, max_backups, |tmp| {
            extract_zip(source, tmp, &fname)
        })
    } else if source.is_file() {
        // Fichier unique : on l'ajoute au dossier existant sans rien supprimer.
        replace_with(root, game_id, save_path, max_backups, |tmp| {
            if save_path.is_dir() {
                copy_dir(save_path, tmp)?;
            }
            let file_name = source
                .file_name()
                .ok_or_else(|| AppError::Msg("Fichier invalide.".into()))?;
            fs::copy(source, tmp.join(file_name))?;
            Ok(())
        })
    } else {
        msg("Source d'import introuvable.")
    }
}

/// Lit un fichier précis à l'intérieur d'un backup (pour la comparaison avant/après).
pub fn read_entry(root: &Path, game_id: &str, backup_id: &str, rel: &str) -> Result<Vec<u8>> {
    let zip_path = backup_file(root, game_id, backup_id)?;
    let mut archive = ZipArchive::new(std::io::BufReader::new(fs::File::open(zip_path)?))?;
    for i in 0..archive.len() {
        let f = archive.by_index(i)?;
        let Some(p) = f.enclosed_name() else { continue };
        let name = p.to_string_lossy().replace('\\', "/");
        if f.is_file() && name.eq_ignore_ascii_case(rel) {
            let mut out = Vec::new();
            let mut limited = f.take(crate::editor::MAX_BYTES * 2);
            limited.read_to_end(&mut out)?;
            return Ok(out);
        }
    }
    msg("Ce fichier n'existe pas dans ce backup.")
}

/* ------------------- Sauvegarde Globale & Import Multi-Jeux ------------------- */

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GlobalGameEntry {
    pub id: String,
    pub name: String,
    pub original_path: String,
    pub path_template: Option<String>,
    pub launcher: String,
    pub engine: String,
    pub steam_app_id: Option<u32>,
    pub file_count: usize,
    pub size_bytes: u64,
    pub zip_prefix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_target_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_exists: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GlobalBackupManifest {
    pub version: u32,
    pub created_at: u64,
    pub app_version: String,
    pub total_games: usize,
    pub total_size_bytes: u64,
    pub games: Vec<GlobalGameEntry>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GlobalImportReport {
    pub imported_games: usize,
    pub skipped_games: usize,
    pub errors: Vec<String>,
}

pub fn to_portable_template(path: &Path) -> Option<String> {
    let check_base = |base_opt: Option<PathBuf>, token: &str| -> Option<String> {
        let base = base_opt?;
        if path.starts_with(&base) {
            let rel = path.strip_prefix(&base).ok()?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let clean_rel = rel_str.trim_start_matches('/');
            if clean_rel.is_empty() {
                Some(format!("{{{token}}}"))
            } else {
                Some(format!("{{{token}}}/{clean_rel}"))
            }
        } else {
            None
        }
    };

    let home = dirs::home_dir();
    if let Some(res) = check_base(home.as_ref().map(|h| h.join("AppData").join("LocalLow")), "LocalLow") {
        return Some(res);
    }
    if let Some(res) = check_base(home.as_ref().map(|h| h.join("Saved Games")), "SavedGames") {
        return Some(res);
    }
    if let Some(res) = check_base(dirs::data_local_dir(), "LocalAppData") {
        return Some(res);
    }
    if let Some(res) = check_base(dirs::config_dir(), "AppData") {
        return Some(res);
    }
    if let Some(res) = check_base(dirs::document_dir(), "Documents") {
        return Some(res);
    }
    if let Some(res) = check_base(dirs::public_dir().map(|p| p.join("Documents")), "Public") {
        return Some(res);
    }
    if let Some(res) = check_base(home, "Home") {
        return Some(res);
    }

    None
}

pub fn resolve_portable_template(template: &str, fallback_name: &str) -> PathBuf {
    if template.starts_with('{') {
        if let Some(end) = template.find('}') {
            let token = &template[1..end];
            let rest = template[end + 1..].trim_start_matches(['/', '\\']);
            let base = match token {
                "Documents" => dirs::document_dir(),
                "AppData" => dirs::config_dir(),
                "LocalAppData" => dirs::data_local_dir(),
                "LocalLow" => dirs::home_dir().map(|h| h.join("AppData").join("LocalLow")),
                "SavedGames" => dirs::home_dir().map(|h| h.join("Saved Games")),
                "Public" => dirs::public_dir().map(|p| p.join("Documents")),
                "Home" => dirs::home_dir(),
                _ => None,
            };
            if let Some(base) = base {
                let mut path = base;
                for part in rest.split(['/', '\\']).filter(|s| !s.is_empty()) {
                    path.push(part);
                }
                return path;
            }
        }
    }

    let p = Path::new(template);
    if let Some(Component::Prefix(prefix)) = p.components().next() {
        let prefix_path = PathBuf::from(format!("{}:\\", prefix.as_os_str().to_string_lossy().trim_end_matches([':', '\\'])));
        if prefix_path.exists() {
            return p.to_path_buf();
        }
    }

    let base = dirs::home_dir()
        .map(|h| h.join("Saved Games"))
        .or_else(dirs::document_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(fallback_name)
}

pub fn create_global_backup(
    games: &[DetectedGame],
    dest_zip: &Path,
) -> Result<GlobalBackupManifest> {
    if let Some(parent) = dest_zip.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut valid_games: Vec<GlobalGameEntry> = Vec::new();
    let mut total_size = 0u64;

    for g in games {
        if g.missing {
            continue;
        }
        let sp = Path::new(&g.save_path);
        if !sp.is_dir() {
            continue;
        }
        let tpl = to_portable_template(sp);
        let prefix = format!("games/{}", g.id);
        total_size += g.size_bytes;
        valid_games.push(GlobalGameEntry {
            id: g.id.clone(),
            name: g.name.clone(),
            original_path: g.save_path.clone(),
            path_template: tpl,
            launcher: g.launcher.clone(),
            engine: g.engine.clone(),
            steam_app_id: g.steam_app_id,
            file_count: g.file_count,
            size_bytes: g.size_bytes,
            zip_prefix: prefix,
            resolved_target_path: None,
            already_exists: None,
        });
    }

    if valid_games.is_empty() {
        return msg("Aucun jeu valide à sauvegarder.");
    }

    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let manifest = GlobalBackupManifest {
        version: 1,
        created_at: now,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        total_games: valid_games.len(),
        total_size_bytes: total_size,
        games: valid_games,
    };

    let part_path = dest_zip.with_extension("zip.part");
    if part_path.exists() {
        let _ = fs::remove_file(&part_path);
    }

    let file = std::io::BufWriter::new(fs::File::create(&part_path)?);
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(1));

    // 1. Écrire le manifest.json
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    zip.start_file("manifest.json", opts)?;
    zip.write_all(&manifest_bytes)?;

    // 2. Écrire les fichiers de chaque jeu
    for entry in &manifest.games {
        let src_path = Path::new(&entry.original_path);
        if !src_path.is_dir() {
            continue;
        }
        for file_entry in WalkDir::new(src_path).min_depth(1).into_iter().filter_map(|e| e.ok()) {
            let rel = match file_entry.path().strip_prefix(src_path) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let zip_entry_name = format!("{}/{}", entry.zip_prefix, rel_str);

            if file_entry.file_type().is_dir() {
                zip.add_directory(format!("{zip_entry_name}/"), opts)?;
            } else if file_entry.file_type().is_file() {
                zip.start_file(zip_entry_name, opts)?;
                if let Ok(f) = fs::File::open(file_entry.path()) {
                    let mut reader = std::io::BufReader::new(f);
                    let _ = io::copy(&mut reader, &mut zip);
                }
            }
        }
    }

    zip.finish()?;

    if dest_zip.exists() {
        let _ = fs::remove_file(dest_zip);
    }
    fs::rename(&part_path, dest_zip)?;

    Ok(manifest)
}

pub fn inspect_global_backup(archive_path: &Path) -> Result<GlobalBackupManifest> {
    if !archive_path.is_file() {
        return msg("Le fichier d'archive globale spécifié est introuvable.");
    }
    let file = std::io::BufReader::new(fs::File::open(archive_path)?);
    let mut archive = ZipArchive::new(file)?;

    let mut manifest_file = archive.by_name("manifest.json").map_err(|_| {
        AppError::Msg("L'archive ne contient pas de manifest.json valide (ce n'est pas un pack global SaveVault).".into())
    })?;

    let mut manifest_content = String::new();
    manifest_file.read_to_string(&mut manifest_content)?;
    let mut manifest: GlobalBackupManifest = serde_json::from_str(&manifest_content)?;

    // Enrichit avec la résolution locale sur ce PC
    for g in &mut manifest.games {
        let target = if let Some(tpl) = &g.path_template {
            resolve_portable_template(tpl, &g.name)
        } else {
            resolve_portable_template(&g.original_path, &g.name)
        };
        g.already_exists = Some(target.exists());
        g.resolved_target_path = Some(target.to_string_lossy().into_owned());
    }

    Ok(manifest)
}

pub fn restore_global_backup(
    root: &Path,
    archive_path: &Path,
    selected_game_ids: &[String],
    max_backups: usize,
) -> Result<GlobalImportReport> {
    if !archive_path.is_file() {
        return msg("L'archive spécifiée est introuvable.");
    }
    let manifest = inspect_global_backup(archive_path)?;

    let selected_set: HashSet<&str> = selected_game_ids.iter().map(|s| s.as_str()).collect();
    let mut report = GlobalImportReport {
        imported_games: 0,
        skipped_games: 0,
        errors: Vec::new(),
    };

    let file = fs::File::open(archive_path)?;
    let mut archive = ZipArchive::new(std::io::BufReader::new(file))?;

    for game in &manifest.games {
        if !selected_set.contains(game.id.as_str()) {
            report.skipped_games += 1;
            continue;
        }

        let target_path_str = match &game.resolved_target_path {
            Some(t) => t.clone(),
            None => {
                let target = if let Some(tpl) = &game.path_template {
                    resolve_portable_template(tpl, &game.name)
                } else {
                    resolve_portable_template(&game.original_path, &game.name)
                };
                target.to_string_lossy().into_owned()
            }
        };
        let target_path = PathBuf::from(&target_path_str);

        if let Err(e) = ensure_deletable(&target_path) {
            report.errors.push(format!("{}: chemin protégé ({e})", game.name));
            continue;
        }

        let parent = match target_path.parent() {
            Some(p) => p,
            None => {
                report.errors.push(format!("{}: chemin parent invalide", game.name));
                continue;
            }
        };
        if let Err(e) = fs::create_dir_all(parent) {
            report.errors.push(format!("{}: impossible de créer le dossier parent : {e}", game.name));
            continue;
        }

        let fname = folder_name(&target_path);
        let tmp = parent.join(format!("{fname}.savevault_tmp"));
        let old = parent.join(format!("{fname}.savevault_old"));

        for p in [&tmp, &old] {
            if p.exists() {
                let _ = fs::remove_dir_all(p);
            }
        }
        if let Err(e) = fs::create_dir_all(&tmp) {
            report.errors.push(format!("{}: impossible de créer le dossier temporaire : {e}", game.name));
            continue;
        }

        let extract_res = (|| -> Result<()> {
            let prefix = format!("{}/", game.zip_prefix.trim_end_matches('/'));

            for i in 0..archive.len() {
                let mut f = archive.by_index(i)?;
                let name = f.name().to_string();
                if !name.starts_with(&prefix) {
                    continue;
                }
                let rel_in_game = &name[prefix.len()..];
                if rel_in_game.is_empty() {
                    continue;
                }
                let Some(enclosed) = f.enclosed_name() else { continue };
                let clean_rel: PathBuf = enclosed.components().skip(2).collect();
                if clean_rel.as_os_str().is_empty() {
                    continue;
                }
                let out = tmp.join(&clean_rel);
                if f.is_dir() {
                    fs::create_dir_all(&out)?;
                } else {
                    if let Some(p) = out.parent() {
                        fs::create_dir_all(p)?;
                    }
                    let mut dest_file = std::io::BufWriter::new(fs::File::create(&out)?);
                    io::copy(&mut f, &mut dest_file)?;
                }
            }
            Ok(())
        })();

        if let Err(e) = extract_res {
            let _ = fs::remove_dir_all(&tmp);
            report.errors.push(format!("{}: échec d'extraction : {e}", game.name));
            continue;
        }

        if target_path.exists() {
            let _ = create_backup(root, &game.id, &target_path, "avant-import-global", max_backups);
            if let Err(e) = fs::rename(&target_path, &old) {
                let _ = fs::remove_dir_all(&tmp);
                report.errors.push(format!("{}: impossible de remplacer le dossier existant (jeu ouvert ?) : {e}", game.name));
                continue;
            }
        }

        if let Err(e) = fs::rename(&tmp, &target_path) {
            if old.exists() {
                let _ = fs::rename(&old, &target_path);
            }
            let _ = fs::remove_dir_all(&tmp);
            report.errors.push(format!("{}: échec du renommage final : {e}", game.name));
            continue;
        }

        if old.exists() {
            let _ = fs::remove_dir_all(&old);
        }

        let meta = GameMeta {
            name: game.name.clone(),
            save_path: target_path.to_string_lossy().into_owned(),
            source: "custom".into(),
            launcher: Some(game.launcher.clone()),
            engine: Some(game.engine.clone()),
        };
        let _ = write_meta(root, &game.id, &meta);

        report.imported_games += 1;
    }

    Ok(report)
}

/* ------------------- Inspection & Installation Intelligente (Web/PC) ------------------- */

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SaveMatchSuggestion {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    pub game_name: String,
    pub target_save_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steam_app_id: Option<u32>,
    pub engine: String,
    pub already_detected: bool,
    pub confidence: u8,
    pub reason: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExternalSaveInspection {
    pub source_path: String,
    pub source_kind: String, // "zip" | "folder" | "file"
    pub file_count: usize,
    pub total_size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_engine: Option<String>,
    pub sample_files: Vec<String>,
    pub suggestions: Vec<SaveMatchSuggestion>,
}

fn norm_alpha(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_generic_segment(seg_norm: &str) -> bool {
    matches!(
        seg_norm,
        "" | "save"
            | "saves"
            | "saved"
            | "savegame"
            | "savegames"
            | "savedata"
            | "slot"
            | "slots"
            | "profile"
            | "profiles"
            | "data"
            | "backup"
            | "backups"
            | "zip"
            | "game"
            | "games"
            | "user"
            | "users"
            | "appdata"
            | "local"
            | "roaming"
            | "locallow"
            | "documents"
            | "mydocuments"
            | "mygames"
            | "steam"
            | "userdata"
            | "remote"
            | "windows"
            | "windowsnoeditor"
            | "desktop"
            | "downloads"
            | "common"
            | "config"
            | "settings"
    )
}

fn detect_engine_from_samples(paths: &[String], snippets: &[Vec<u8>]) -> Option<String> {
    for snippet in snippets {
        if snippet.starts_with(b"GVAS") || snippet.starts_with(b"PlZ") || snippet.starts_with(b"PlM") {
            return Some("unreal".into());
        }
        if snippet.len() >= 5 && snippet.starts_with(b"\x00\x01\x00\x00") {
            return Some("unity".into());
        }
        if snippet.len() >= 16 && &snippet[0..2] == b"\x00\xbf" && snippet[6..].windows(4).any(|w| w == b"TCSO") {
            return Some("sol".into());
        }
    }
    for p in paths {
        let lower = p.to_lowercase();
        let ext = Path::new(&lower)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        match ext {
            "sl2" | "sl3" | "co2" => return Some("fromsoftware".into()),
            "rpgsave" | "rmmzsave" | "rxdata" | "rvdata" | "rvdata2" => return Some("rpgmaker".into()),
            "save" => return Some("renpy".into()),
            "es3" => return Some("unity".into()),
            "ess" | "fos" => return Some("bethesda".into()),
            "sol" => return Some("sol".into()),
            _ => {}
        }
        if lower.contains("saved/savegames") || lower.contains("windowsnoeditor") {
            return Some("unreal".into());
        }
    }
    if paths.iter().any(|p| p.to_lowercase().ends_with(".sav")) {
        return Some("unreal".into());
    }
    None
}

fn collect_target_filenames(dir: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    if !dir.is_dir() {
        return out;
    }
    for e in WalkDir::new(dir)
        .max_depth(3)
        .into_iter()
        .take(120)
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        let fname = e.file_name().to_string_lossy().to_lowercase();
        if !fname.is_empty() {
            out.insert(fname);
        }
    }
    out
}

/// Inspecte une sauvegarde téléchargée (.zip, dossier ou fichier unique) et suggère
/// les jeux correspondants présents sur le PC ou dans la base `known_games.json`.
pub fn inspect_external_save(
    source: &Path,
    games: &[crate::games::DetectedGame],
) -> Result<ExternalSaveInspection> {
    if !source.exists() {
        return msg("La source sélectionnée est introuvable.");
    }

    let is_zip = source
        .is_file()
        .then(|| {
            source
                .extension()
                .map_or(false, |e| e.eq_ignore_ascii_case("zip"))
        })
        .unwrap_or(false);

    let source_kind = if source.is_dir() {
        "folder"
    } else if is_zip {
        "zip"
    } else {
        "file"
    };

    let mut rel_paths: Vec<String> = Vec::new();
    let mut basenames: HashSet<String> = HashSet::new();
    let mut dir_tokens: Vec<String> = Vec::new();
    let mut snippets: Vec<Vec<u8>> = Vec::new();
    let mut total_size: u64 = 0;

    if let Some(stem) = source.file_stem().and_then(|s| s.to_str()) {
        let n = norm_alpha(stem);
        if n.len() >= 3 && !is_generic_segment(&n) {
            dir_tokens.push(n);
        }
    }

    if source.is_dir() {
        for e in WalkDir::new(source)
            .max_depth(6)
            .into_iter()
            .take(500)
            .filter_map(|e| e.ok())
        {
            if e.file_type().is_file() {
                if let Ok(md) = e.metadata() {
                    total_size = total_size.saturating_add(md.len());
                }
                let rel = e
                    .path()
                    .strip_prefix(source)
                    .unwrap_or(e.path())
                    .to_string_lossy()
                    .replace('\\', "/");
                if let Some(bn) = e.path().file_name().and_then(|n| n.to_str()) {
                    basenames.insert(bn.to_lowercase());
                }
                for comp in rel.split('/') {
                    let n = norm_alpha(comp);
                    if n.len() >= 4 && !is_generic_segment(&n) && !dir_tokens.contains(&n) {
                        dir_tokens.push(n);
                    }
                }
                if snippets.len() < 6 {
                    if let Ok(mut f) = fs::File::open(e.path()) {
                        let mut buf = vec![0u8; 4096];
                        if let Ok(read_len) = f.read(&mut buf) {
                            buf.truncate(read_len);
                            if !buf.is_empty() {
                                snippets.push(buf);
                            }
                        }
                    }
                }
                rel_paths.push(rel);
            }
        }
    } else if is_zip {
        let mut archive = ZipArchive::new(std::io::BufReader::new(fs::File::open(source)?))?;
        for i in 0..archive.len().min(600) {
            let mut f = archive.by_index(i)?;
            let Some(enclosed) = f.enclosed_name() else {
                return msg("L'archive contient un chemin dangereux : analyse refusée.");
            };
            if f.is_dir() {
                continue;
            }
            total_size = total_size.saturating_add(f.size());
            let rel = enclosed.to_string_lossy().replace('\\', "/");
            if let Some(bn) = enclosed.file_name().and_then(|n| n.to_str()) {
                basenames.insert(bn.to_lowercase());
            }
            for comp in rel.split('/') {
                let n = norm_alpha(comp);
                if n.len() >= 4 && !is_generic_segment(&n) && !dir_tokens.contains(&n) {
                    dir_tokens.push(n);
                }
            }
            if snippets.len() < 6 && f.size() > 0 {
                let mut buf = Vec::new();
                let mut limited = (&mut f).take(4096);
                if limited.read_to_end(&mut buf).is_ok() && !buf.is_empty() {
                    snippets.push(buf);
                }
            }
            rel_paths.push(rel);
        }
    } else {
        let md = fs::metadata(source)?;
        total_size = md.len();
        let fname = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        basenames.insert(fname.to_lowercase());
        if let Some(parent_name) = source.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
            let pn = norm_alpha(parent_name);
            if pn.len() >= 4 && !is_generic_segment(&pn) && !dir_tokens.contains(&pn) {
                dir_tokens.push(pn);
            }
        }
        if let Ok(mut f) = fs::File::open(source) {
            let mut buf = vec![0u8; 4096];
            if let Ok(n) = f.read(&mut buf) {
                buf.truncate(n);
                if !buf.is_empty() {
                    snippets.push(buf);
                }
            }
        }
        rel_paths.push(fname);
    }

    let snippet_text = snippets
        .iter()
        .map(|b| String::from_utf8_lossy(b).to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let snippet_norm = norm_alpha(&snippet_text);
    let detected_engine = detect_engine_from_samples(&rel_paths, &snippets);

    let mut suggestions: Vec<SaveMatchSuggestion> = Vec::new();
    let mut seen_targets: HashSet<String> = HashSet::new();

    // 1. Correspondance avec les jeux déjà détectés sur ce PC
    for g in games {
        let mut score: i32 = 0;
        let mut reasons: Vec<&str> = Vec::new();

        let gnorm = norm_alpha(&g.name);
        if gnorm.len() >= 3 {
            if dir_tokens.iter().any(|t| *t == gnorm) {
                score += 60;
                reasons.push("nom de dossier/archive exact");
            } else if dir_tokens
                .iter()
                .any(|t| t.len() >= 4 && (t.contains(&gnorm) || (gnorm.len() >= 5 && gnorm.contains(t.as_str()))))
            {
                score += 42;
                reasons.push("nom similaire");
            } else if gnorm.len() >= 5 && snippet_norm.contains(&gnorm) {
                score += 35;
                reasons.push("signature trouvée dans le fichier");
            }
        }

        if let Some(appid) = g.steam_app_id {
            let id_s = appid.to_string();
            if rel_paths.iter().any(|p| p.contains(&id_s)) || source.to_string_lossy().contains(&id_s) {
                score += 55;
                reasons.push("Steam AppID");
            }
        }

        // Compare avec les noms de fichiers réels déjà présents dans save_path
        let existing_files = collect_target_filenames(Path::new(&g.save_path));
        let shared_files: usize = basenames
            .iter()
            .filter(|b| existing_files.contains(*b))
            .count();
        if shared_files > 0 {
            score += 45 + ((shared_files.min(3) as i32) * 8);
            reasons.push("fichiers de sauvegarde identiques");
        }

        // Segments du dossier cible
        for part in Path::new(&g.save_path).components() {
            let pnorm = norm_alpha(&part.as_os_str().to_string_lossy());
            if pnorm.len() >= 4 && !is_generic_segment(&pnorm) && dir_tokens.iter().any(|t| t == &pnorm) {
                score += 30;
                if !reasons.contains(&"chemin compatible") {
                    reasons.push("chemin compatible");
                }
                break;
            }
        }

        if let Some(ref eng) = detected_engine {
            if &g.engine == eng {
                score += 18;
                reasons.push("même moteur");
            }
        }

        if score >= 35 {
            let conf = score.clamp(1, 99) as u8;
            let key = g.save_path.to_lowercase();
            if seen_targets.insert(key) {
                suggestions.push(SaveMatchSuggestion {
                    game_id: Some(g.id.clone()),
                    game_name: g.name.clone(),
                    target_save_path: g.save_path.clone(),
                    steam_app_id: g.steam_app_id,
                    engine: g.engine.clone(),
                    already_detected: true,
                    confidence: conf,
                    reason: reasons.join(" + "),
                });
            }
        }
    }

    // 2. Jeux connus (`known_games.json`) pas encore détectés sur le PC
    for k in crate::games::known_games_snapshot() {
        let knorm = norm_alpha(&k.name);
        if knorm.len() < 4 {
            continue;
        }
        let mut score: i32 = 0;
        let mut reasons: Vec<&str> = Vec::new();
        if dir_tokens.iter().any(|t| t == &knorm) {
            score += 55;
            reasons.push("base jeux connus");
        } else if dir_tokens
            .iter()
            .any(|t| t.len() >= 5 && (t.contains(&knorm) || (knorm.len() >= 6 && knorm.contains(t.as_str()))))
        {
            score += 36;
            reasons.push("base jeux connus (partiel)");
        }
        if score < 35 {
            continue;
        }
        let Some(raw_tpl) = k.paths.iter().find(|p| !p.contains('*')) else {
            continue;
        };
        let resolved = resolve_portable_template(raw_tpl, &k.name);
        let target_str = resolved.to_string_lossy().into_owned();
        if !seen_targets.insert(target_str.to_lowercase()) {
            continue;
        }
        suggestions.push(SaveMatchSuggestion {
            game_id: None,
            game_name: k.name.clone(),
            target_save_path: target_str,
            steam_app_id: k.steam_app_id,
            engine: detected_engine.clone().unwrap_or_else(|| "custom".into()),
            already_detected: false,
            confidence: score.clamp(1, 95) as u8,
            reason: reasons.join(" + "),
        });
    }

    suggestions.sort_by(|a, b| b.confidence.cmp(&a.confidence).then(b.already_detected.cmp(&a.already_detected)));
    suggestions.truncate(6);

    Ok(ExternalSaveInspection {
        source_path: source.to_string_lossy().into_owned(),
        source_kind: source_kind.into(),
        file_count: rel_paths.len(),
        total_size_bytes: total_size,
        detected_engine,
        sample_files: rel_paths.into_iter().take(15).collect(),
        suggestions,
    })
}

/// Installe une sauvegarde téléchargée vers le jeu choisi (avec backup préalable et fiche `game.json`).
pub fn install_external_save(
    root: &Path,
    source: &Path,
    game_id: Option<&str>,
    game_name: &str,
    target_save_path: &Path,
    max_backups: usize,
) -> Result<String> {
    let clean_name = game_name.trim();
    if clean_name.is_empty() {
        return msg("Le nom du jeu est requis.");
    }
    let id = match game_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(existing) => existing.to_string(),
        None => crate::games::slugify(clean_name),
    };
    let dir = game_dir(root, &id)?;
    import_save(root, &id, source, target_save_path, max_backups)?;

    if !dir.join(META_FILE).exists() {
        let meta = GameMeta {
            name: clean_name.to_string(),
            save_path: target_save_path.to_string_lossy().into_owned(),
            source: "custom".into(),
            launcher: None,
            engine: None,
        };
        let _ = write_meta(root, &id, &meta);
    }

    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("savevault_bk_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn make_save(base: &Path) -> PathBuf {
        let save = base.join("games").join("Foo");
        fs::create_dir_all(save.join("slot1")).unwrap();
        fs::write(save.join("slot1").join("a.sav"), b"gold=100").unwrap();
        fs::write(save.join("profile.dat"), b"p").unwrap();
        save
    }

    #[test]
    fn suppression_avec_backup_puis_restauration() {
        let base = tmp("del");
        let root = base.join("backups");
        let save = make_save(&base);

        delete_save(&root, "foo", &save, true, 20).unwrap();
        assert!(!save.exists(), "le dossier doit avoir disparu");
        assert!(!base.join("games").join("Foo.savevault_del").exists(), "pas de résidu");

        let backups = list_backups(&root, "foo").unwrap();
        assert_eq!(backups.len(), 1);
        assert!(backups[0].label.starts_with("avant-suppression"));

        // Le jeu réapparaît comme « supprimé » grâce à sa fiche
        write_meta(&root, "foo", &GameMeta {
            name: "Foo".into(),
            save_path: save.to_string_lossy().into(),
            source: "custom".into(),
            launcher: None,
            engine: None,
        }).unwrap();
        let mut games = Vec::new();
        sync_games(&root, &mut games);
        assert_eq!(games.len(), 1);
        assert!(games[0].missing);
        assert_eq!(games[0].name, "Foo");

        // Et le contenu est bien restaurable
        restore_backup(&root, "foo", &backups[0].id, &save, 20).unwrap();
        assert_eq!(fs::read(save.join("slot1").join("a.sav")).unwrap(), b"gold=100");
        let mut games = Vec::new();
        sync_games(&root, &mut games);
        assert!(games.is_empty(), "le dossier existe à nouveau : plus de jeu fantôme");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn suppression_sans_backup() {
        let base = tmp("nobk");
        let root = base.join("backups");
        let save = make_save(&base);
        delete_save(&root, "foo", &save, false, 20).unwrap();
        assert!(!save.exists());
        assert!(list_backups(&root, "foo").unwrap().is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn refuse_les_dossiers_proteges_et_les_ids_invalides() {
        let base = tmp("guard");
        let root = base.join("backups");
        if let Some(home) = dirs::home_dir() {
            assert!(ensure_deletable(&home).is_err(), "le dossier personnel est protégé");
            if let Some(parent) = home.parent() {
                assert!(ensure_deletable(parent).is_err(), "un parent du dossier personnel aussi");
            }
        }
        if let Some(docs) = dirs::document_dir() {
            assert!(ensure_deletable(&docs).is_err());
        }
        assert!(ensure_deletable(Path::new("/")).is_err());
        assert!(ensure_deletable(&base.join("..").join("foo")).is_err(), "la traversée .. est refusée");
        #[cfg(windows)]
        assert!(ensure_deletable(Path::new(r"C:\Windows")).is_err(), "C:\\Windows est protégé");
        let save = make_save(&base);
        assert!(delete_save(&root, "../evil", &save, false, 20).is_err());
        assert!(save.exists(), "rien n'a été supprimé");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn supprimer_tous_les_backups() {
        let base = tmp("all");
        let root = base.join("backups");
        let save = make_save(&base);
        create_backup(&root, "foo", &save, "manuel", 20).unwrap();
        create_backup(&root, "foo", &save, "manuel", 20).unwrap();
        assert_eq!(delete_all_backups(&root, "foo").unwrap(), 2);
        assert!(list_backups(&root, "foo").unwrap().is_empty());
        assert!(!root.join("foo").exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn export_et_import_global_multi_jeux() {
        let base = tmp("global");
        let root = base.join("backups");
        let save_a = base.join("game_a");
        let save_b = base.join("game_b");
        fs::create_dir_all(&save_a).unwrap();
        fs::create_dir_all(&save_b).unwrap();
        fs::write(save_a.join("slot.sav"), b"data_a").unwrap();
        fs::write(save_b.join("config.ini"), b"data_b").unwrap();

        let games = vec![
            DetectedGame {
                id: "game-a".into(),
                name: "Game A".into(),
                save_path: save_a.to_string_lossy().into(),
                source: "custom".into(),
                file_count: 1,
                size_bytes: 6,
                last_modified: None,
                editable_count: 1,
                missing: false,
                steam_app_id: None,
                launcher: "steam".into(),
                engine: "unreal".into(),
            },
            DetectedGame {
                id: "game-b".into(),
                name: "Game B".into(),
                save_path: save_b.to_string_lossy().into(),
                source: "custom".into(),
                file_count: 1,
                size_bytes: 6,
                last_modified: None,
                editable_count: 1,
                missing: false,
                steam_app_id: None,
                launcher: "gog".into(),
                engine: "unity".into(),
            },
        ];

        let archive_zip = base.join("savevault_all.zip");
        let manifest = create_global_backup(&games, &archive_zip).unwrap();
        assert_eq!(manifest.total_games, 2);
        assert!(archive_zip.exists());

        // Inspection
        let inspected = inspect_global_backup(&archive_zip).unwrap();
        assert_eq!(inspected.games.len(), 2);
        assert_eq!(inspected.games[0].id, "game-a");
        assert_eq!(inspected.games[0].launcher, "steam");
        assert_eq!(inspected.games[0].engine, "unreal");

        let selected = vec!["game-a".to_string(), "game-b".to_string()];
        
        let report = restore_global_backup(&root, &archive_zip, &selected, 20).unwrap();
        assert_eq!(report.imported_games, 2);
        assert_eq!(report.skipped_games, 0);

        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn suppression_de_fichiers_specifiques_avec_backup() {
        let base = tmp("delete_files");
        let root = base.join("backups");
        let save = base.join("saves");
        let sub = save.join("profiles");
        fs::create_dir_all(&sub).unwrap();

        let f1 = save.join("slot1.sav");
        let f2 = save.join("slot2.sav");
        let f10 = save.join("slot10.sav");
        let sub_file = sub.join("user.dat");

        fs::write(&f1, b"slot 1 content").unwrap();
        fs::write(&f2, b"slot 2 content").unwrap();
        fs::write(&f10, b"slot 10 content").unwrap();
        fs::write(&sub_file, b"profile content").unwrap();

        // Tentative malveillante / hors dossier
        let outside = base.join("outside.txt");
        fs::write(&outside, b"secret").unwrap();
        assert!(delete_save_files(
            &root,
            "mygame",
            &save,
            &[outside.to_string_lossy().into()],
            false,
            20
        ).is_err());
        assert!(outside.exists(), "le fichier hors dossier est protégé");

        // Suppression de slot1 et slot2 avec backup
        let files_to_delete = vec![
            f1.to_string_lossy().into(),
            f2.to_string_lossy().into(),
        ];
        let deleted = delete_save_files(&root, "mygame", &save, &files_to_delete, true, 20).unwrap();
        assert_eq!(deleted, 2);

        // slot1 et slot2 n'existent plus
        assert!(!f1.exists());
        assert!(!f2.exists());

        // slot10 et profile existent toujours
        assert!(f10.exists());
        assert!(sub_file.exists());

        // Le backup automatique "avant-suppression-fichier" existe bien
        let backups = list_backups(&root, "mygame").unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].label, "avant-suppression-fichier");

        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn liste_tous_les_backups() {
        let base = tmp("list_all");
        let root = base.join("backups");
        let save_a = base.join("save_a");
        let save_b = base.join("save_b");
        fs::create_dir_all(&save_a).unwrap();
        fs::create_dir_all(&save_b).unwrap();
        fs::write(save_a.join("a.sav"), b"data-a").unwrap();
        fs::write(save_b.join("b.sav"), b"data-b").unwrap();

        // Crée des backups pour deux jeux différents
        let b1 = create_backup(&root, "game-one", &save_a, "manuel", 20).unwrap();
        let b2 = create_backup(&root, "game-two", &save_b, "auto", 20).unwrap();

        let all = list_all_backups(&root).unwrap();
        assert_eq!(all.len(), 2);
        let ids: Vec<&str> = all.iter().map(|b| b.id.as_str()).collect();
        assert!(ids.contains(&b1.id.as_str()));
        assert!(ids.contains(&b2.id.as_str()));

        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn inspect_et_install_sauvegarde_externe() {
        let base = tmp("smart_import");
        let root = base.join("backups");
        let existing_save = base.join("EldenRingSave");
        fs::create_dir_all(&existing_save).unwrap();
        fs::write(existing_save.join("ER0000.sl2"), b"old_sl2_data").unwrap();

        let dl_zip = base.join("Elden_Ring_100Percent.zip");
        {
            let f = fs::File::create(&dl_zip).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("EldenRing/ER0000.sl2", opts).unwrap();
            z.write_all(b"new_ngplus_sl2_data").unwrap();
            z.finish().unwrap();
        }

        let games = vec![crate::games::DetectedGame {
            id: "elden-ring".into(),
            name: "Elden Ring".into(),
            save_path: existing_save.to_string_lossy().into_owned(),
            source: "known".into(),
            file_count: 1,
            size_bytes: 12,
            last_modified: None,
            editable_count: 1,
            missing: false,
            steam_app_id: Some(1245620),
            launcher: "steam".into(),
            engine: "fromsoftware".into(),
        }];

        let inspection = inspect_external_save(&dl_zip, &games).unwrap();
        assert_eq!(inspection.source_kind, "zip");
        assert_eq!(inspection.detected_engine.as_deref(), Some("fromsoftware"));
        assert!(!inspection.suggestions.is_empty());
        assert_eq!(inspection.suggestions[0].game_id.as_deref(), Some("elden-ring"));

        let new_target = base.join("CustomTarget").join("MySave");
        let installed_id = install_external_save(
            &root,
            &dl_zip,
            None,
            "My Custom Game",
            &new_target,
            20,
        )
        .unwrap();
        assert_eq!(installed_id, "my-custom-game");
        assert!(new_target.join("EldenRing").join("ER0000.sl2").exists());

        let _ = fs::remove_dir_all(base);
    }
}
