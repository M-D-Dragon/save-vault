//! Auto-mise à jour sécurisée inspirée de craft-launcher (`storytold/craft-launcher`) :
//! - Détection du mode d'installation (`portable`, `nsis`, `msi`) et de la version compilée (`CARGO_PKG_VERSION`).
//! - Validation stricte des URL GitHub Releases (`https://github.com/M-D-Dragon/save-vault/releases/download/...`)
//!   et des noms de fichiers (anti-traversée, anti-métacaractères shell).
//! - Téléchargement vers un fichier temporaire, vérification SHA-256 obligatoire si un condensat est fourni,
//!   puis installation / remplacement atomique après fermeture propre de l'application.

use crate::error::{msg, AppError, Result};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

pub const GITHUB_REPO: &str = "M-D-Dragon/save-vault";
const LEGACY_GITHUB_REPOS: &[&str] = &["MohamedDaboub/save-vault"];

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum InstallKind {
    Portable,
    Nsis,
    Msi,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRuntimeInfo {
    pub version: String,
    pub install_kind: InstallKind,
    pub portable: bool,
}

pub fn detect_install_kind() -> InstallKind {
    let Ok(exe) = std::env::current_exe() else {
        return InstallKind::Portable;
    };
    let Some(dir) = exe.parent() else {
        return InstallKind::Portable;
    };
    if dir.join("SaveVaultData").is_dir() {
        return InstallKind::Portable;
    }
    if dir.join("uninstall.exe").is_file() || dir.join("Uninstall SaveVault.exe").is_file() {
        return InstallKind::Nsis;
    }
    let norm = dir.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    if norm.contains("/program files/") || norm.contains("/program files (x86)/") {
        return InstallKind::Msi;
    }
    if norm.contains("/appdata/local/savevault") || norm.contains("/appdata/local/programs/") {
        return InstallKind::Nsis;
    }
    InstallKind::Portable
}

pub fn runtime_info() -> AppRuntimeInfo {
    let kind = detect_install_kind();
    AppRuntimeInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        install_kind: kind,
        portable: kind == InstallKind::Portable,
    }
}

fn is_shell_meta(c: char) -> bool {
    matches!(
        c,
        '|' | '&'
            | ';'
            | '<'
            | '>'
            | '('
            | ')'
            | '$'
            | '`'
            | '"'
            | '\''
            | '^'
            | '!'
            | '*'
            | '%'
            | '{'
            | '}'
            | '['
            | ']'
    )
}

pub fn valid_file_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 200 || name.starts_with('.') || name.ends_with('.') {
        return false;
    }
    if name.contains(['/', '\\', ':', '#', '?', '%']) || name.chars().any(|c| c.is_control() || c.is_whitespace() || is_shell_meta(c)) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

pub fn download_prefix(repo: &str) -> String {
    format!("https://github.com/{repo}/releases/download/")
}

pub fn safe_download_url(url: &str, repo: &str) -> bool {
    let mut rest_opt = url.strip_prefix(&download_prefix(repo));
    if rest_opt.is_none() && repo == GITHUB_REPO {
        for legacy in LEGACY_GITHUB_REPOS {
            if let Some(rest) = url.strip_prefix(&download_prefix(legacy)) {
                rest_opt = Some(rest);
                break;
            }
        }
    }
    let Some(rest) = rest_opt else {
        return false;
    };
    if url.len() > 2000 || rest.is_empty() || rest.contains(['?', '#', '\\']) {
        return false;
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || is_shell_meta(c)) {
        return false;
    }
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() != 2 {
        return false;
    }
    let (tag, file) = (parts[0], parts[1]);
    !tag.is_empty()
        && tag != "."
        && tag != ".."
        && !tag.contains("%2f")
        && !tag.contains("%2F")
        && valid_file_name(file)
}

fn sha256_hex_file(path: &Path) -> Result<String> {
    let bytes = fs::read(path)?;
    let sum = crate::crypto::sha256(&bytes);
    Ok(sum.iter().map(|b| format!("{b:02x}")).collect())
}

fn normalize_expected_sha256(raw: Option<&str>) -> Result<Option<String>> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let hex = s.strip_prefix("sha256:").unwrap_or(s).to_ascii_lowercase();
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return msg("Empreinte SHA-256 attendue invalide.");
    }
    Ok(Some(hex))
}

fn temp_update_dir() -> Result<PathBuf> {
    let dir = std::env::temp_dir().join("SaveVaultUpdate");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Télécharge l'artefact de mise à jour, vérifie son SHA-256 et prépare son exécution après fermeture.
pub fn download_and_prepare(url: &str, asset_name: &str, expected_sha256: Option<&str>) -> Result<PathBuf> {
    if !valid_file_name(asset_name) {
        return msg("Nom de fichier de mise à jour invalide.");
    }
    if !safe_download_url(url, GITHUB_REPO) {
        return msg("L'URL de téléchargement ne provient pas des releases officielles de SaveVault.");
    }
    let lower = asset_name.to_ascii_lowercase();
    if !(lower.ends_with(".exe") || lower.ends_with(".msi")) {
        return msg("Format d'installeur Windows non reconnu (.exe ou .msi requis).");
    }

    let expected = normalize_expected_sha256(expected_sha256)?;
    let dir = temp_update_dir()?;
    let target = dir.join(asset_name);
    let part = dir.join(format!("{asset_name}.part"));
    let _ = fs::remove_file(&part);

    // Utilise curl.exe natif Windows (TLS système) avec arguments directs sans interpréteur shell.
    #[cfg(target_os = "windows")]
    let status = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("curl.exe")
            .args([
                "-f",
                "-s",
                "-S",
                "-L",
                "--proto",
                "=https",
                "--connect-timeout",
                "15",
                "-o",
            ])
            .arg(&part)
            .arg(url)
            .creation_flags(0x0800_0000)
            .status()
            .map_err(|e| AppError::Msg(format!("Impossible de lancer curl.exe : {e}")))?
    };

    #[cfg(not(target_os = "windows"))]
    let status = std::process::Command::new("curl")
        .args(["-f", "-s", "-S", "-L", "--proto", "=https", "-o"])
        .arg(&part)
        .arg(url)
        .status()
        .map_err(|e| AppError::Msg(format!("Impossible de lancer curl : {e}")))?;

    if !status.success() {
        let _ = fs::remove_file(&part);
        return msg("Le téléchargement de la mise à jour depuis GitHub a échoué.");
    }

    let md = fs::metadata(&part)?;
    if md.len() < 1024 * 100 {
        let _ = fs::remove_file(&part);
        return msg("Fichier téléchargé incomplet ou corrompu.");
    }

    if let Some(exp) = expected {
        let actual = sha256_hex_file(&part)?;
        if actual != exp {
            let _ = fs::remove_file(&part);
            return msg("Vérification SHA-256 échouée : l'archive téléchargée ne correspond pas à la release GitHub.");
        }
    }

    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    fs::rename(&part, &target)?;
    Ok(target)
}

/// Lance l'installation ou le remplacement de l'exécutable portable puis demande la fermeture propre de l'app.
#[cfg(target_os = "windows")]
pub fn launch_prepared_update(downloaded: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let lower = downloaded
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let pid = std::process::id();

    let src_escaped = downloaded.to_string_lossy().replace('\'', "''");

    if lower.ends_with(".msi") {
        let ps_cmd = format!(
            "Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 300; Start-Process -FilePath 'msiexec.exe' -ArgumentList '/i', '\"{src_escaped}\"', '/passive'"
        );
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| AppError::Msg(format!("Impossible de lancer l'installeur MSI : {e}")))?;
        return Ok(());
    }

    if lower.ends_with("-setup.exe") {
        let ps_cmd = format!(
            "Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 300; Start-Process -FilePath '{src_escaped}'"
        );
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| AppError::Msg(format!("Impossible de lancer l'installeur NSIS : {e}")))?;
        return Ok(());
    }

    // Exécutable autonome portable (`save-vault.exe`) : attend la sortie du processus courant puis remplace & relance.
    let current_exe = std::env::current_exe()
        .map_err(|e| AppError::Msg(format!("Chemin de l'exécutable introuvable : {e}")))?;
    let dst_escaped = current_exe.to_string_lossy().replace('\'', "''");
    let ps_cmd = format!(
        "Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 350; Move-Item -Force -LiteralPath '{src_escaped}' -Destination '{dst_escaped}'; Start-Process -FilePath '{dst_escaped}'"
    );
    std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| AppError::Msg(format!("Impossible de lancer le helper de mise à jour : {e}")))?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn launch_prepared_update(_downloaded: &Path) -> Result<()> {
    msg("L'auto-installation n'est disponible que sous Windows.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_et_nom_fichier_strictement_valides() {
        assert!(safe_download_url(
            "https://github.com/M-D-Dragon/save-vault/releases/download/v0.2.1/SaveVault_0.2.1_x64-setup.exe",
            GITHUB_REPO
        ));
        assert!(safe_download_url(
            "https://github.com/M-D-Dragon/save-vault/releases/download/v0.2.1/save-vault.exe",
            GITHUB_REPO
        ));
        assert!(safe_download_url(
            "https://github.com/MohamedDaboub/save-vault/releases/download/v0.1.3/SaveVault_0.1.3_x64-setup.exe",
            GITHUB_REPO
        ));
        assert!(!safe_download_url(
            "https://evil.example.com/M-D-Dragon/save-vault/releases/download/v0.2.1/save-vault.exe",
            GITHUB_REPO
        ));
        assert!(!safe_download_url(
            "https://github.com/M-D-Dragon/save-vault/releases/download/v0.2.1/..%2Fsave-vault.exe",
            GITHUB_REPO
        ));
        assert!(!safe_download_url(
            "https://github.com/M-D-Dragon/save-vault/releases/download/v0.2.1/save.exe&calc",
            GITHUB_REPO
        ));
        assert!(!valid_file_name("CON.exe"));
        assert!(!valid_file_name("../save.exe"));
    }

    #[test]
    fn sha256_normalisation_et_version_compilee() {
        let info = runtime_info();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        let h = "a".repeat(64);
        assert_eq!(normalize_expected_sha256(Some(&format!("sha256:{h}"))).unwrap(), Some(h));
        assert!(normalize_expected_sha256(Some("bad")).is_err());
    }
}
