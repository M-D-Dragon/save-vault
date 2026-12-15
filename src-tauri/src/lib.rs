pub mod apollo;
mod backup;
pub mod bethesda;
mod binary;
pub mod bnd4;
mod codec;
pub mod crypto;
pub mod dat1;
pub mod decoders;
mod editor;
mod error;
pub mod esf;
mod games;
pub mod gtasa_de;
pub mod gvas;
pub mod koei_aot2;
pub mod media;
pub mod msgpack;
pub mod nbt;
pub mod northlight;
pub mod nrbf;
pub mod oodle;
pub mod par;
pub mod redengine;
pub mod reengine;
pub mod reg;
pub mod renpy;
pub mod renpy_sign;
pub mod sol;
pub mod sqlite;
pub mod updater;
pub mod wgs;
pub mod xml;

use backup::BackupInfo;
use binary::{BinaryEdit, NumKind, ScanResult};
use editor::{EditableFile, FieldChange, FieldDiff, SaveDocument};
use error::{AppError, Result};
use games::DetectedGame;
use std::path::PathBuf;
use tauri::Manager;

const DEFAULT_MAX_BACKUPS: usize = 20;

fn portable_data_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("SaveVaultData");
    dir.is_dir().then_some(dir)
}

fn backups_root(app: &tauri::AppHandle) -> Result<PathBuf> {
    let base = if let Some(p) = portable_data_dir() {
        p
    } else {
        app.path()
            .app_data_dir()
            .map_err(|e| AppError::Msg(e.to_string()))?
    };
    let dir = base.join("backups");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Les opérations fichiers sont bloquantes : on les sort du thread principal.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Msg(e.to_string()))?
}

#[tauri::command]
async fn scan_games(app: tauri::AppHandle, extra_paths: Vec<String>) -> Result<Vec<DetectedGame>> {
    let root = backups_root(&app)?;
    blocking(move || {
        // Les dossiers ajoutés à la main sont choisis par l'utilisateur : l'éditeur peut y écrire.
        for p in &extra_paths {
            let _ = editor::allow_path(p);
        }
        let mut found = games::scan(&extra_paths)?;
        // Ajoute les jeux dont la sauvegarde a été supprimée mais qui ont encore des backups.
        backup::sync_games(&root, &mut found);
        Ok(found)
    })
    .await
}

#[tauri::command]
async fn get_backups_dir(app: tauri::AppHandle) -> Result<String> {
    Ok(backups_root(&app)?.to_string_lossy().into_owned())
}

#[tauri::command]
async fn create_backup(
    app: tauri::AppHandle,
    game_id: String,
    save_path: String,
    label: Option<String>,
    max_backups: Option<usize>,
    cloud_mirror_dir: Option<String>,
) -> Result<BackupInfo> {
    let root = backups_root(&app)?;
    blocking(move || {
        let info = backup::create_backup(
            &root,
            &game_id,
            PathBuf::from(save_path).as_path(),
            label.as_deref().unwrap_or("manuel"),
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )?;
        if let Some(mirror) = cloud_mirror_dir.filter(|s| !s.trim().is_empty()) {
            let _ = backup::mirror_backup_to_cloud(PathBuf::from(&info.path).as_path(), &game_id, PathBuf::from(mirror).as_path());
        }
        Ok(info)
    })
    .await
}

#[tauri::command]
async fn file_checksums(path: String) -> Result<binary::ChecksumReport> {
    blocking(move || binary::file_checksums(&path)).await
}

#[tauri::command]
async fn repair_fromsoft_checksums(path: String) -> Result<usize> {
    blocking(move || binary::repair_fromsoft_checksums(&path)).await
}

#[tauri::command]
async fn sqlite_list_tables(path: String) -> Result<Vec<sqlite::SqliteTableInfo>> {
    blocking(move || sqlite::list_tables(&path)).await
}

#[tauri::command]
async fn sqlite_read_table(
    path: String,
    table: String,
    search: Option<String>,
    page: usize,
    page_size: usize,
) -> Result<sqlite::SqliteTablePage> {
    blocking(move || sqlite::read_table(&path, &table, search.as_deref(), page, page_size)).await
}

#[tauri::command]
async fn sqlite_apply_edits(path: String, edits: Vec<sqlite::SqliteCellEdit>, dest: Option<String>) -> Result<usize> {
    blocking(move || sqlite::apply_edits(&path, &edits, dest.as_deref())).await
}

#[tauri::command]
async fn get_running_processes() -> Result<Vec<String>> {
    blocking(|| Ok(games::running_game_hints())).await
}

#[tauri::command]
async fn is_portable_mode() -> Result<bool> {
    Ok(portable_data_dir().is_some())
}

#[tauri::command]
async fn list_backups(app: tauri::AppHandle, game_id: String) -> Result<Vec<BackupInfo>> {
    let root = backups_root(&app)?;
    blocking(move || backup::list_backups(&root, &game_id)).await
}

#[tauri::command]
async fn list_all_backups(app: tauri::AppHandle) -> Result<Vec<BackupInfo>> {
    let root = backups_root(&app)?;
    blocking(move || backup::list_all_backups(&root)).await
}

#[tauri::command]
async fn toggle_pin_backup(app: tauri::AppHandle, game_id: String, backup_id: String) -> Result<bool> {
    let root = backups_root(&app)?;
    blocking(move || backup::toggle_pin_backup(&root, &game_id, &backup_id)).await
}

#[tauri::command]
async fn delete_backup(app: tauri::AppHandle, game_id: String, backup_id: String) -> Result<()> {
    let root = backups_root(&app)?;
    blocking(move || backup::delete_backup(&root, &game_id, &backup_id)).await
}

#[tauri::command]
async fn delete_all_backups(app: tauri::AppHandle, game_id: String) -> Result<usize> {
    let root = backups_root(&app)?;
    blocking(move || backup::delete_all_backups(&root, &game_id)).await
}

/// Supprime la sauvegarde complète d'un jeu (avec backup préalable sauf si `backup_first` est faux).
#[tauri::command]
async fn delete_save(
    app: tauri::AppHandle,
    game_id: String,
    game_name: String,
    source: String,
    save_path: String,
    backup_first: bool,
    max_backups: Option<usize>,
) -> Result<()> {
    let root = backups_root(&app)?;
    blocking(move || {
        // La fiche est écrite AVANT de supprimer : le jeu restera visible (et restaurable) ensuite.
        if backup_first {
            let meta = backup::GameMeta {
                name: game_name,
                save_path: save_path.clone(),
                source,
                launcher: None,
                engine: None,
            };
            backup::write_meta(&root, &game_id, &meta)?;
        }
        backup::delete_save(
            &root,
            &game_id,
            PathBuf::from(save_path).as_path(),
            backup_first,
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )
    })
    .await
}

/// Supprime un ou plusieurs fichiers de sauvegarde spécifiques (nettoyage de vieux slots).
#[tauri::command]
async fn delete_save_files(
    app: tauri::AppHandle,
    game_id: String,
    save_path: String,
    file_paths: Vec<String>,
    backup_first: bool,
    max_backups: Option<usize>,
) -> Result<usize> {
    let root = backups_root(&app)?;
    blocking(move || {
        backup::delete_save_files(
            &root,
            &game_id,
            PathBuf::from(save_path).as_path(),
            &file_paths,
            backup_first,
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )
    })
    .await
}

#[tauri::command]
async fn restore_backup(
    app: tauri::AppHandle,
    game_id: String,
    backup_id: String,
    save_path: String,
    max_backups: Option<usize>,
) -> Result<()> {
    let root = backups_root(&app)?;
    blocking(move || {
        backup::restore_backup(
            &root,
            &game_id,
            &backup_id,
            PathBuf::from(save_path).as_path(),
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )
    })
    .await
}

#[tauri::command]
async fn import_save(
    app: tauri::AppHandle,
    game_id: String,
    source_path: String,
    save_path: String,
    max_backups: Option<usize>,
) -> Result<()> {
    let root = backups_root(&app)?;
    blocking(move || {
        backup::import_save(
            &root,
            &game_id,
            PathBuf::from(source_path).as_path(),
            PathBuf::from(save_path).as_path(),
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )
    })
    .await
}

/// Autorise l'édition d'un fichier ou dossier que l'utilisateur vient de choisir dans une boîte de dialogue native.
#[tauri::command]
async fn allow_path(path: String) -> Result<()> {
    blocking(move || editor::allow_path(&path)).await
}

#[tauri::command]
async fn list_editable_files(save_path: String) -> Result<Vec<EditableFile>> {
    blocking(move || editor::list_editable_files(&save_path)).await
}

#[tauri::command]
async fn read_save_file(path: String) -> Result<SaveDocument> {
    blocking(move || editor::read_save_file(&path)).await
}

#[tauri::command]
async fn write_save_file(path: String, changes: Vec<FieldChange>, dest: Option<String>) -> Result<()> {
    blocking(move || editor::write_save_file(&path, &changes, dest.as_deref())).await
}

#[tauri::command]
async fn compare_with_backup(
    app: tauri::AppHandle,
    game_id: String,
    backup_id: String,
    save_path: String,
    path: String,
) -> Result<Vec<FieldDiff>> {
    let root = backups_root(&app)?;
    blocking(move || editor::compare_with_backup(&root, &game_id, &backup_id, &save_path, &path)).await
}

#[tauri::command]
async fn scan_binary(
    path: String,
    kind: NumKind,
    value: f64,
    restrict: Option<Vec<u64>>,
) -> Result<ScanResult> {
    blocking(move || binary::scan(&path, kind, value, restrict.as_deref())).await
}

#[tauri::command]
async fn write_binary_values(path: String, edits: Vec<BinaryEdit>, dest: Option<String>) -> Result<()> {
    blocking(move || binary::write_binary(&path, &edits, dest.as_deref())).await
}

#[tauri::command]
async fn open_save_folder(path: String) -> Result<()> {
    blocking(move || {
        let p = PathBuf::from(&path)
            .canonicalize()
            .map_err(|_| AppError::Msg("Le dossier ou fichier de sauvegarde est introuvable.".into()))?;
        let dir = if p.is_file() {
            p.parent().map(|d| d.to_path_buf()).unwrap_or(p)
        } else {
            p
        };
        if !dir.is_dir() || editor::is_system_path(&dir) {
            return crate::error::coded("UNSAFE_PATH", "Ouverture refusée sur cet emplacement.");
        }
        #[cfg(target_os = "windows")]
        {
            let clean = dir
                .to_string_lossy()
                .replace('/', "\\")
                .trim_start_matches(r"\\?\")
                .to_string();
            std::process::Command::new("explorer")
                .arg(&clean)
                .spawn()
                .map_err(|e| AppError::Msg(format!("Impossible d'ouvrir l'explorateur : {e}")))?;
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open")
                .arg(&dir)
                .spawn()
                .map_err(|e| AppError::Msg(format!("Impossible d'ouvrir le dossier : {e}")))?;
        }
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("xdg-open")
                .arg(&dir)
                .spawn()
                .map_err(|e| AppError::Msg(format!("Impossible d'ouvrir le dossier : {e}")))?;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
async fn auto_decrypt_all(path: String, custom_key: Option<String>) -> Result<Vec<crypto::AutoCandidate>> {
    blocking(move || crypto::auto_decrypt_all(&path, custom_key.as_deref())).await
}

#[tauri::command]
async fn write_raw_save_file(path: String, content: String, dest: Option<String>) -> Result<()> {
    blocking(move || editor::write_raw_save_file(&path, &content, dest.as_deref())).await
}

#[tauri::command]
async fn write_export(dest: String, content: String) -> Result<()> {
    blocking(move || editor::write_export(&dest, &content)).await
}

#[tauri::command]
async fn read_binary_chunk(path: String, offset: u64, length: usize) -> Result<binary::HexChunk> {
    blocking(move || binary::read_chunk(&path, offset, length)).await
}

#[tauri::command]
async fn scan_binary_strings(path: String) -> Result<Vec<binary::BinaryStringHit>> {
    blocking(move || binary::scan_strings(&path)).await
}

#[tauri::command]
async fn auto_inspect_binary(path: String) -> Result<binary::BinaryAutoInspect> {
    blocking(move || binary::auto_inspect(&path)).await
}

#[tauri::command]
async fn get_app_info() -> Result<updater::AppRuntimeInfo> {
    Ok(updater::runtime_info())
}

#[tauri::command]
async fn install_app_update(
    app: tauri::AppHandle,
    url: String,
    asset_name: String,
    expected_sha256: Option<String>,
) -> Result<()> {
    let prepared = blocking(move || updater::download_and_prepare(&url, &asset_name, expected_sha256.as_deref())).await?;
    updater::launch_prepared_update(&prepared)?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
async fn decode_save_code(code: String) -> Result<SaveDocument> {
    blocking(move || editor::decode_save_code(&code)).await
}

#[tauri::command]
async fn edit_save_code(code: String, changes: Vec<FieldChange>) -> Result<String> {
    blocking(move || editor::edit_save_code(&code, &changes)).await
}

#[tauri::command]
async fn encode_save_code(layers: Vec<String>, content: String) -> Result<String> {
    blocking(move || editor::encode_save_code(&layers, &content)).await
}

#[tauri::command]
async fn analyze_save_encryption(path: String) -> Result<crypto::EncryptionAnalysis> {
    blocking(move || crypto::analyze_file(&path)).await
}

#[tauri::command]
async fn crack_xor_with_crib(path: String, crib: String, header_skip: usize) -> Result<Vec<crypto::AutoCandidate>> {
    blocking(move || crypto::crack_xor_with_crib(&path, &crib, header_skip)).await
}

#[tauri::command]
async fn decrypt_save_preview(path: String, spec: crypto::DecryptSpec) -> Result<crypto::DecryptedPreview> {
    blocking(move || crypto::decrypt_preview(&path, &spec)).await
}

#[tauri::command]
async fn write_decrypted_save_file(
    path: String,
    spec: crypto::DecryptSpec,
    changes: Vec<FieldChange>,
    dest: Option<String>,
) -> Result<()> {
    blocking(move || crypto::write_decrypted_save_file(&path, &spec, &changes, dest.as_deref())).await
}

#[tauri::command]
async fn write_raw_decrypted_save_file(
    path: String,
    spec: crypto::DecryptSpec,
    content: String,
    dest: Option<String>,
) -> Result<()> {
    blocking(move || crypto::write_raw_decrypted_save_file(&path, &spec, &content, dest.as_deref())).await
}

#[tauri::command]
async fn scan_media(
    games: Vec<DetectedGame>,
    extra_dirs: Vec<String>,
    include_all_media: Option<bool>,
) -> Result<media::MediaLibrary> {
    blocking(move || media::scan_media(&games, &extra_dirs, include_all_media.unwrap_or(false))).await
}

#[tauri::command]
async fn inspect_external_save(
    source_path: String,
    games: Vec<DetectedGame>,
) -> Result<backup::ExternalSaveInspection> {
    blocking(move || backup::inspect_external_save(PathBuf::from(source_path).as_path(), &games)).await
}

#[tauri::command]
async fn install_external_save(
    app: tauri::AppHandle,
    source_path: String,
    game_id: Option<String>,
    game_name: String,
    target_save_path: String,
    max_backups: Option<usize>,
) -> Result<String> {
    let root = backups_root(&app)?;
    blocking(move || {
        backup::install_external_save(
            &root,
            PathBuf::from(source_path).as_path(),
            game_id.as_deref(),
            &game_name,
            PathBuf::from(target_save_path).as_path(),
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )
    })
    .await
}

#[tauri::command]
async fn open_media_external(path: String) -> Result<()> {
    blocking(move || {
        const MEDIA_EXT: &[&str] = &[
            "png", "jpg", "jpeg", "gif", "bmp", "webp", "avif",
            "mp4", "webm", "mkv", "avi", "mov", "m4v", "wmv",
        ];
        let p = PathBuf::from(&path)
            .canonicalize()
            .map_err(|_| AppError::Msg("Fichier média introuvable.".into()))?;
        if !p.is_file() || editor::is_system_path(&p) {
            return crate::error::coded("UNSAFE_PATH", "Fichier média refusé.");
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !MEDIA_EXT.contains(&ext.as_str()) {
            return crate::error::coded("UNSAFE_PATH", "Seuls les fichiers image et vidéo peuvent être ouverts.");
        }
        #[cfg(target_os = "windows")]
        {
            // Appelle directement explorer.exe sans cmd /C pour éviter toute interprétation shell du nom de fichier.
            let clean = p
                .to_string_lossy()
                .replace('/', "\\")
                .trim_start_matches(r"\\?\")
                .to_string();
            std::process::Command::new("explorer")
                .arg(&clean)
                .spawn()
                .map_err(|e| AppError::Msg(format!("Impossible d'ouvrir le média : {e}")))?;
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open")
                .arg(&p)
                .spawn()
                .map_err(|e| AppError::Msg(format!("Impossible d'ouvrir le média : {e}")))?;
        }
        #[cfg(target_os = "linux")]
        {
            std::process::Command::new("xdg-open")
                .arg(&p)
                .spawn()
                .map_err(|e| AppError::Msg(format!("Impossible d'ouvrir le média : {e}")))?;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
async fn diff_binary_with_backup(
    app: tauri::AppHandle,
    game_id: String,
    backup_id: String,
    save_path: String,
    path: String,
) -> Result<binary::BinaryDiffResult> {
    let root = backups_root(&app)?;
    blocking(move || binary::diff_with_backup(&root, &game_id, &backup_id, &save_path, &path)).await
}

#[tauri::command]
async fn export_all_games(games: Vec<DetectedGame>, dest_path: String) -> Result<backup::GlobalBackupManifest> {
    blocking(move || backup::create_global_backup(&games, PathBuf::from(dest_path).as_path())).await
}

#[tauri::command]
async fn inspect_global_backup(archive_path: String) -> Result<backup::GlobalBackupManifest> {
    blocking(move || backup::inspect_global_backup(PathBuf::from(archive_path).as_path())).await
}

#[tauri::command]
async fn restore_global_backup(
    app: tauri::AppHandle,
    archive_path: String,
    selected_game_ids: Vec<String>,
    max_backups: Option<usize>,
) -> Result<backup::GlobalImportReport> {
    let root = backups_root(&app)?;
    blocking(move || {
        backup::restore_global_backup(
            &root,
            PathBuf::from(archive_path).as_path(),
            &selected_game_ids,
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )
    })
    .await
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            scan_games,
            get_backups_dir,
            create_backup,
            file_checksums,
            repair_fromsoft_checksums,
            sqlite_list_tables,
            sqlite_read_table,
            sqlite_apply_edits,
            get_running_processes,
            is_portable_mode,
            list_backups,
            list_all_backups,
            toggle_pin_backup,
            delete_backup,
            delete_all_backups,
            delete_save,
            delete_save_files,
            restore_backup,
            import_save,
            inspect_external_save,
            install_external_save,
            export_all_games,
            inspect_global_backup,
            restore_global_backup,
            allow_path,
            list_editable_files,
            read_save_file,
            write_save_file,
            write_raw_save_file,
            write_export,
            compare_with_backup,
            scan_binary,
            write_binary_values,
            read_binary_chunk,
            scan_binary_strings,
            auto_inspect_binary,
            get_app_info,
            install_app_update,
            diff_binary_with_backup,
            open_save_folder,
            scan_media,
            open_media_external,
            decode_save_code,
            edit_save_code,
            encode_save_code,
            analyze_save_encryption,
            auto_decrypt_all,
            crack_xor_with_crib,
            decrypt_save_preview,
            write_decrypted_save_file,
            write_raw_decrypted_save_file
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de SaveVault");
}
