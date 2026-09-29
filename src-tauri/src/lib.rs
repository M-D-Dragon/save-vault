mod backup;
mod editor;
mod error;
mod games;

use backup::BackupInfo;
use editor::{EditableFile, FieldChange, SaveDocument};
use error::{AppError, Result};
use games::DetectedGame;
use std::path::PathBuf;
use tauri::Manager;

const DEFAULT_MAX_BACKUPS: usize = 20;

fn backups_root(app: &tauri::AppHandle) -> Result<PathBuf> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::Msg(e.to_string()))?
        .join("backups");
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
async fn scan_games(extra_paths: Vec<String>) -> Result<Vec<DetectedGame>> {
    blocking(move || games::scan(&extra_paths)).await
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
) -> Result<BackupInfo> {
    let root = backups_root(&app)?;
    blocking(move || {
        backup::create_backup(
            &root,
            &game_id,
            PathBuf::from(save_path).as_path(),
            label.as_deref().unwrap_or("manuel"),
            max_backups.unwrap_or(DEFAULT_MAX_BACKUPS),
        )
    })
    .await
}

#[tauri::command]
async fn list_backups(app: tauri::AppHandle, game_id: String) -> Result<Vec<BackupInfo>> {
    let root = backups_root(&app)?;
    blocking(move || backup::list_backups(&root, &game_id)).await
}

#[tauri::command]
async fn delete_backup(app: tauri::AppHandle, game_id: String, backup_id: String) -> Result<()> {
    let root = backups_root(&app)?;
    blocking(move || backup::delete_backup(&root, &game_id, &backup_id)).await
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

#[tauri::command]
async fn list_editable_files(save_path: String) -> Result<Vec<EditableFile>> {
    blocking(move || editor::list_editable_files(&save_path)).await
}

#[tauri::command]
async fn read_save_file(path: String) -> Result<SaveDocument> {
    blocking(move || editor::read_save_file(&path)).await
}

#[tauri::command]
async fn write_save_file(path: String, changes: Vec<FieldChange>) -> Result<()> {
    blocking(move || editor::write_save_file(&path, &changes)).await
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            scan_games,
            get_backups_dir,
            create_backup,
            list_backups,
            delete_backup,
            restore_backup,
            import_save,
            list_editable_files,
            read_save_file,
            write_save_file
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de SaveVault");
}
