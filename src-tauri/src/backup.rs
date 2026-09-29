//! Backups (zip), restauration et import — toujours avec une copie de sécurité avant remplacement.

use crate::error::{msg, AppError, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::{fs, time::UNIX_EPOCH};
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub id: String,
    pub path: String,
    pub game_id: String,
    pub label: String,
    pub created_at: u64,
    pub size_bytes: u64,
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
        .take(24)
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
    Ok(BackupInfo {
        id,
        path: p.to_string_lossy().into_owned(),
        game_id: game_id.into(),
        label,
        created_at,
        size_bytes: md.len(),
    })
}

fn write_zip(src: &Path, dest: &Path) -> Result<()> {
    let mut zip = ZipWriter::new(fs::File::create(dest)?);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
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
            let mut f = fs::File::open(entry.path())?;
            io::copy(&mut f, &mut zip)?;
        }
    }
    zip.finish()?;
    Ok(())
}

fn prune(dir: &Path, max: usize) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut zips: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "zip"))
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

pub fn delete_backup(root: &Path, game_id: &str, backup_id: &str) -> Result<()> {
    fs::remove_file(backup_file(root, game_id, backup_id)?)?;
    Ok(())
}

fn extract_zip(zip_path: &Path, dest: &Path, folder_name: &str) -> Result<()> {
    let mut archive = ZipArchive::new(fs::File::open(zip_path)?)?;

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
            io::copy(&mut f, &mut fs::File::create(&out)?)?;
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
    let parent = save_path
        .parent()
        .ok_or_else(|| AppError::Msg("Chemin de sauvegarde invalide.".into()))?;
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
    let mut archive = ZipArchive::new(fs::File::open(zip_path)?)?;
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
