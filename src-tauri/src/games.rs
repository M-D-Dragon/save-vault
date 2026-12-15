//! Détection des dossiers de sauvegarde.
//!
//! Ordre de priorité (un dossier n'est jamais compté deux fois) :
//!   1. la base `known_games.json` ;
//!   2. les dossiers ajoutés à la main ;
//!   3. l'heuristique, qui parcourt Documents, Documents publics, Saved Games, LocalLow,
//!      AppData\Roaming et AppData\Local (voir `default_roots`).
//!
//! Principe de l'heuristique : on cherche le dossier qui *contient réellement* des sauvegardes
//! (`dir_has_evidence`), puis on remonte les dossiers « génériques » (SAVEDATA, Saves, ID Steam,
//! slot1…) jusqu'au premier nom qui ressemble à un jeu (`pick_name`).
//! Ex. : `Documents\KoeiTecmo\Attack on Titan2_AOT2\SAVEDATA` → jeu « Attack on Titan2 AOT2 ».

use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const KNOWN_DB: &str = include_str!("../known_games.json");

/// Extensions qui prouvent, à elles seule, une sauvegarde de jeu.
const SAVE_EXT: &[&str] = &[
    "sav", "save", "sl2", "ess", "fos", "rsav", "sr", "savegame", "zsav", "rpgsave", "rmmzsave", "es3", "st", "set",
    "eu4", "ck3", "hoi4", "v3", "lsv", "whs", "plr", "wld", "fch", "mcworld", "zks", "civ5save", "civ6save", "civ7save",
    "dloop", "sv4", "sv6", "dci", "vms", "vmu", "psv", "psu", "cbs", "xps", "max", "dsv", "pcsave", "cres", "ccrs",
    "sr3s_pc", "sr4s_pc", "zwei", "fsav", "deadspace2saved", "ff7", "dr2s", "dsf",
];
/// Extensions plus ambiguës : acceptées seulement dans les dossiers 100 % jeux (Saved Games, LocalLow).
const WEAK_EXT: &[&str] = &["dat", "profile", "cache"];
/// Extensions que l'éditeur sait lire/écrire. Le contenu décide du format réel (voir `editor::parse`) ;
/// les fichiers d'une autre extension sont repérés par leur contenu (`editor::sniff`).
pub const EDITABLE_EXT: &[&str] = &[
    "json", "ini", "xml", "cfg", "conf", "sav", "save", "dat", "bin", "bytes", "nrbf", "gd", "rpgsave", "rmmzsave", "es3", "nson",
    "sol", "gz", "zlib", "b64", "base64", "lzstring", "msgpack", "fos", "ess", "plr", "wld", "eu4", "ck3", "hoi4", "v3", "lsv", "whs",
    "sqlite", "db", "txt", "res", "reg", "slot", "savegame", "profile",
    "data", "state", "userdata", "gamesave", "sl2", "sl3", "co2", "st", "set", "cache", "empire_save",
    "chunk", "owsave", "b", "s",
    "fch", "mcworld", "hg", "zks", "civ5save", "civ6save", "civ7save", "dloop", "sv4", "sv6", "dci", "vms", "vmu",
    "mcd", "mcr", "psv", "psu", "cbs", "xps", "max", "dsv", "srm", "sro", "bup", "cms", "pcsave", "cres", "ccrs",
    "sr3s_pc", "sr4s_pc", "zwei", "jkr", "fsav", "player", "split", "dsav", "pcc", "me1", "xcomsave", "bic", "mca",
    "mcc", "alf", "dr2s", "dsf", "deadspace2saved", "ff7", "lsf", "sii",
    "d2s", "d2i", "d2x", "sss", "d2c", "a7s", "rcdat", "civbeyondswordsave", "sgd", "csav", "pcsav", "ff8",
    "ps2", "mcs", "psx", "eep", "fla", "sa1", "sa2", "scop", "toml", "yaml", "yml", "plist", "cbor", "bson", "chr",
];
/// Fichiers qui ne sont jamais une sauvegarde (médias, logs, documents, code…).
pub const NOT_SAVE_EXT: &[&str] = &[
    "log", "txt", "md", "png", "jpg", "jpeg", "gif", "bmp", "webp", "dds", "tga", "psd", "svg", "ico", "mp3",
    "wav", "ogg", "flac", "mp4", "avi", "mkv", "webm", "tmp", "dmp", "crash", "etl", "lnk", "url", "exe", "dll",
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv", "py", "js", "ts", "tsx", "rs", "cs", "cpp", "h",
    "java", "html", "css", "bak",
];
/// Fichiers de configuration : ne prouvent pas une sauvegarde (un dossier qui ne contient que ça est ignoré).
const CONFIG_EXT: &[&str] = &["ini", "cfg", "config"];
/// Noms de dossiers qui contiennent des sauvegardes (comparés en minuscules).
const SAVE_DIR_NAMES: &[&str] = &[
    "save", "saves", "savedata", "save_data", "save data", "savegame", "savegames", "save_games", "save games",
    "gamesave", "gamesaves", "game saves", "game_saves", "slots",
];
/// Noms trop génériques pour nommer un jeu : on remonte au dossier parent.
const GENERIC_NAMES: &[&str] = &[
    "saved", "windowsnoeditor", "windows", "steam", "epic", "default", "user", "users", "player", "players",
    "profile", "profiles", "data", "remote", "cloud",
];
/// Dossiers « conteneurs » : jamais un jeu, on s'arrête quand on les atteint en remontant.
const CONTAINERS: &[&str] = &[
    "my games", "saved games", "documents", "appdata", "roaming", "local", "locallow", "public", "users", "renpy",
];
/// Dossiers système / applications / moteurs à ne jamais parcourir.
const IGNORED: &[&str] = &[
    "unity", "crashreports", "crashes", "crash reports", "temp", "tmp", "cache", "cache2", "caches",
    "gpucache", "code cache", "shadercache", "blob_storage", "crashpad", "ebwebview", "webview2", "dawncache",
    "logs", "microsoft", "nvidia", "nvidia corporation", "google", "mozilla", "adobe", "intel", "amd", "apple",
    "packages", "programs", "npm", "node_modules", ".git", "discord", "slack", "spotify", "zoom", "onedrive",
    "jetbrains", "vscode", "cursor", "antigravity", "obs-studio", "telemetry", "d3dscache", "crashdumps",
    "windowspowershell", "powershell", "custom office templates", "outlook files", "onenote notebooks",
    "sound recordings", "screenshots", "screenshot", "captures", "downloads", "desktop", "pip", "python",
    "docker", "target", "dist", "build", "venv", "__pycache__", "unreal projects", "isolatedstorage",
    "isolated storage", "user data", "chrome", "chromium", "chenxiang",
];
/// Éditeurs dont les sous-dossiers de Documents sont presque toujours des jeux (comparés sans espaces ni casse).
const PUBLISHERS: &[&str] = &[
    "koeitecmo", "koei", "tecmo", "nbgi", "bandainamco", "bandainamcoentertainment", "klei", "capcom",
    "squareenix", "sega", "atlus", "konami", "cdprojektred", "larianstudios", "rockstargames",
    "electronicarts", "ea", "eagames", "ubisoft", "bethesdasoftworks", "paradoxinteractive", "warhorsestudios",
    "2kgames", "2k", "thqnordic", "focusentertainment", "devolver", "devolverdigital", "annapurnainteractive",
    "activision", "blizzardentertainment", "wbgames", "fromsoftware", "spikechunsoft", "arcsystemworks",
    "marvelous", "ideafactory", "compileheart", "nisamerica", "aksysgames", "gust", "cygames", "falcom",
    "nipponichisoftware", "dotemu", "humblegames", "microids", "kalypso", "nacon", "deepsilver",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KnownGame {
    name: String,
    paths: Vec<String>,
    #[serde(default)]
    steam_app_id: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone)]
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
    /// Vrai si le dossier n'existe plus mais qu'il reste des backups (sauvegarde supprimée).
    pub missing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steam_app_id: Option<u32>,
    pub launcher: String,
    pub engine: String,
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

/// Hash court et stable (FNV-1a) d'un chemin : sert à départager deux jeux de même nom.
fn short_hash(s: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.to_lowercase().bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16_777_619);
    }
    format!("{h:08x}")
}

/* ------------------------------ Jeux connus ------------------------------ */

pub fn find_steam_dir_pub() -> Option<PathBuf> {
    find_steam_dir()
}

/// Dossiers racines des bibliothèques Steam installées localement (pour Oodle, etc.).
pub fn steam_libraries() -> Vec<PathBuf> {
    let Some(steam_dir) = find_steam_dir() else {
        return Vec::new();
    };
    let mut libs = vec![steam_dir.clone()];
    if let Ok(vdf) = fs::read_to_string(steam_dir.join("steamapps").join("libraryfolders.vdf")) {
        for line in vdf.lines() {
            if let Some(rest) = line.trim().strip_prefix("\"path\"") {
                if let Some(val) = rest.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    let lib = PathBuf::from(val.replace("\\\\", "\\"));
                    if lib.is_dir() && !libs.contains(&lib) {
                        libs.push(lib);
                    }
                }
            }
        }
    }
    libs
}

/// Dossiers `Steam/userdata` locaux pour retrouver les IDs de compte Steam.
pub fn steam_userdata_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(s) = find_steam_dir() {
        let u = s.join("userdata");
        if u.is_dir() {
            out.push(u);
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".local/share/Steam/userdata",
            ".steam/steam/userdata",
            "Library/Application Support/Steam/userdata",
        ] {
            let p = home.join(rel);
            if p.is_dir() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Retourne une map `steam_app_id -> Nom du jeu` depuis les manifestes `appmanifest_*.acf` locaux.
pub fn load_steam_appid_names() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    let Some(steam_dir) = find_steam_dir() else { return map };
    let mut libs = vec![steam_dir.join("steamapps")];
    if let Ok(vdf) = fs::read_to_string(steam_dir.join("steamapps").join("libraryfolders.vdf")) {
        for line in vdf.lines() {
            if let Some(rest) = line.trim().strip_prefix("\"path\"") {
                if let Some(val) = rest.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    let lib = PathBuf::from(val.replace("\\\\", "\\")).join("steamapps");
                    if lib.is_dir() && !libs.contains(&lib) {
                        libs.push(lib);
                    }
                }
            }
        }
    }
    for lib in libs {
        let Ok(rd) = fs::read_dir(&lib) else { continue };
        for entry in rd.filter_map(|e| e.ok()) {
            let fname = entry.file_name().to_string_lossy().to_lowercase();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else { continue };
            let mut appid: Option<u32> = None;
            let mut name: Option<String> = None;
            for line in text.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("\"appid\"") {
                    appid = rest.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')).and_then(|s| s.parse().ok());
                } else if let Some(rest) = t.strip_prefix("\"name\"") {
                    name = rest.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')).map(|s| s.to_string());
                }
            }
            if let (Some(id), Some(n)) = (appid, name) {
                map.entry(id).or_insert(n);
            }
        }
    }
    map
}

fn find_steam_dir() -> Option<PathBuf> {
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
        let p = PathBuf::from(pf86).join("Steam");
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        let p = PathBuf::from(pf).join("Steam");
        if p.is_dir() {
            return Some(p);
        }
    }
    for p in &[
        r"C:\Program Files (x86)\Steam",
        r"C:\Program Files\Steam",
        r"D:\Steam",
        r"E:\Steam",
    ] {
        let pb = PathBuf::from(p);
        if pb.is_dir() {
            return Some(pb);
        }
    }
    None
}

/// Remplace un jeton `{Documents}`, `{AppData}`… par le vrai dossier de l'utilisateur.
/// Un segment `*` correspond à n'importe quel sous-dossier (ex. un ID de compte).
fn expand_all(template: &str) -> Vec<PathBuf> {
    let Some(end) = template.find('}') else { return vec![] };
    if !template.starts_with('{') {
        return vec![];
    }
    let token = &template[1..end];
    let base = match token {
        "Documents" => dirs::document_dir(),
        "AppData" => dirs::config_dir(),          // Roaming sous Windows
        "LocalAppData" => dirs::data_local_dir(), // Local sous Windows
        "LocalLow" => dirs::home_dir().map(|h| h.join("AppData").join("LocalLow")),
        "SavedGames" => dirs::home_dir().map(|h| h.join("Saved Games")),
        "Home" => dirs::home_dir(),
        "ProgramData" => std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(r"C:\ProgramData"))),
        "PublicDocuments" => dirs::public_dir().map(|p| p.join("Documents")),
        "Steam" => find_steam_dir(),
        _ => None,
    };
    let Some(base) = base else { return vec![] };
    let mut current = vec![base];
    for seg in template[end + 1..].split(['/', '\\']).filter(|s| !s.is_empty()) {
        if seg == "*" {
            current = current.iter().flat_map(|p| child_dirs(p)).collect();
        } else {
            current = current.into_iter().map(|p| p.join(seg)).collect();
        }
    }
    current
}

/* ------------------------------- Statistiques ------------------------------ */

#[derive(Default)]
struct Stats {
    files: usize,
    size: u64,
    modified: Option<u64>,
    editable: usize,
    has_useful_content: bool,
    sample_files: Vec<PathBuf>,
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
        let fname = e.file_name().to_string_lossy().to_lowercase();
        let (stem, ext) = split_name(&fname);
        if EDITABLE_EXT.contains(&ext)
            || (ext.is_empty() && crate::wgs::is_wgs_blob_name(&fname))
            || (!NOT_SAVE_EXT.contains(&ext) && use_engine::games::catalog_file_matches(&fname))
        {
            s.editable += 1;
        }
        if !s.has_useful_content {
            let is_noise = NOT_SAVE_EXT.contains(&ext) && !is_save_or_stat_file(stem, ext);
            if !is_noise && !CONFIG_EXT.contains(&ext) {
                s.has_useful_content = true;
            }
        }
        if s.sample_files.len() < 30 {
            s.sample_files.push(e.path().to_path_buf());
        }
    }
    s
}

/* ------------------ Détection Launcher & Moteur de jeu -------------------- */

fn detect_engine_from_magic(buf: &[u8], ext: &str, fname: &str) -> Option<&'static str> {
    if buf.starts_with(b"GVAS") && buf.len() >= 14 {
        let save_ver = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
        let major = u16::from_le_bytes([buf[12], buf[13]]);
        return Some(if save_ver >= 3 || major >= 5 {
            "unreal5"
        } else if major == 4 {
            "unreal4"
        } else {
            "unreal"
        });
    }
    if buf.starts_with(b"GVAS") {
        return Some("unreal");
    }
    if buf.starts_with(b"PlZ") || buf.starts_with(b"PlM") {
        return Some("unreal5");
    }
    if buf.starts_with(b"1TAD") {
        return Some("insomniac");
    }
    if buf.starts_with(b"BND4") {
        return Some("fromsoftware");
    }
    if buf.starts_with(b"FO4_SAVEGAME")
        || buf.starts_with(b"FO3SAVEGAME")
        || buf.starts_with(b"TESV_SAVEGAME")
        || buf.starts_with(b"FALLOUT SAVE FILE")
    {
        return Some("bethesda");
    }
    if buf.starts_with(b"SNFHFZLC") || buf.starts_with(b"NXZS") || buf.starts_with(b"CSAV") {
        return Some("redengine");
    }
    if buf.starts_with(b"LSPK") {
        return Some("larian");
    }
    if buf.starts_with(b"PSIN") {
        return Some("rockstar");
    }
    if buf.starts_with(b"#USR") || buf.starts_with(b"#SYS") || buf.starts_with(b"#MNG") {
        return Some("koeitecmo");
    }
    if buf.starts_with(b"SGB1") {
        return Some("monogame");
    }
    if buf.starts_with(b"RSZ") || buf.starts_with(b"CFGM") || buf.starts_with(b"DSSS") {
        return Some("capcom");
    }
    if crate::northlight::is_northlight(buf) {
        return Some("northlight");
    }
    if crate::gtasa_de::is_gtasa_de(buf) {
        return Some("rockstar");
    }
    if buf.starts_with(b"EU4bin")
        || buf.starts_with(b"EU4txt")
        || buf.starts_with(b"CK3bin")
        || buf.starts_with(b"CK3txt")
        || buf.starts_with(b"HOI4bin")
        || buf.starts_with(b"HOI4txt")
        || buf.starts_with(b"SAV0")
    {
        return Some("clausewitz");
    }
    if buf.starts_with(b"JSAV") || buf.starts_with(b"VALVE") {
        return Some("source");
    }
    if buf.starts_with(&[0, 1, 0, 0, 0]) || buf.starts_with(b"Binary") {
        return Some("unity");
    }
    if buf.starts_with(&[0, 0xbf]) {
        return Some("sol");
    }
    if buf.starts_with(b"GDPC") {
        return Some("godot");
    }
    if buf.starts_with(&[0x50, 0x4b, 0x03, 0x04]) && ext == "save" {
        return Some("renpy");
    }
    if buf.starts_with(&[0x1f, 0x8b]) && fname == "level.dat" {
        return Some("minecraft");
    }
    if crate::nbt::is_nbt(buf) {
        return Some("minecraft");
    }
    None
}

fn detect_engine_from_path(lower: &str) -> Option<&'static str> {
    if lower.contains("windowsnoeditor") {
        return Some("unreal4");
    }
    if lower.contains("saved\\savegames") || lower.contains("saved/savegames") {
        return Some("unreal");
    }
    if lower.contains("godot") {
        return Some("godot");
    }
    if lower.contains("renpy") {
        return Some("renpy");
    }
    if lower.contains(".minecraft") {
        return Some("minecraft");
    }
    if lower.contains("paradox interactive") {
        return Some("clausewitz");
    }
    if [
        "ubisoft", "uplay", "assassin", "far cry", "watch dogs", "tom clancy",
        "the division", "ghost recon", "prince of persia", "anno ",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some("ubisoft");
    }
    if [
        "capcom", "resident evil", "biohazard", "monster hunter", "devil may cry",
        "street fighter", "dragon's dogma", "mega man", "megaman", "ace attorney",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some("capcom");
    }
    if ["rockstar", "grand theft auto", "gtav", "gta v", "red dead", "max payne"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some("rockstar");
    }
    if [
        "electronic arts", "ea games", "bioware", "battlefield", "dragon age",
        "mass effect", "need for speed", "dead space", "the sims", "star wars jedi",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return Some("frostbite");
    }
    if lower.contains("witcher") || lower.contains("cyberpunk") || lower.contains("cd projekt") {
        return Some("redengine");
    }
    if lower.contains("spider-man") || lower.contains("ratchet") || lower.contains("insomniac") {
        return Some("insomniac");
    }
    if ["koeitecmo", "fairy tail", "atelier", "nioh", "wo long", "dynasty warriors", "attack on titan"]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Some("koeitecmo");
    }
    if lower.contains("larian") || lower.contains("baldur") || lower.contains("divinity") {
        return Some("larian");
    }
    if lower.contains("kingdom come") || lower.contains("crysis") || lower.contains("hunt_showdown") || lower.contains("crytek") {
        return Some("cryengine");
    }
    if lower.contains("doom") || lower.contains("wolfenstein") || lower.contains("id software") {
        return Some("idtech");
    }
    if lower.contains("death stranding") || lower.contains("horizon zero dawn") || lower.contains("horizon forbidden") || lower.contains("decima") {
        return Some("decima");
    }
    if lower.contains("undertale") || lower.contains("deltarune") || lower.contains("gamemaker") {
        return Some("gamemaker");
    }
    if lower.contains("stardew") || lower.contains("celeste") || lower.contains("terraria") || lower.contains("hades") {
        return Some("monogame");
    }
    if lower.contains("locallow") {
        return Some("unity");
    }
    None
}

pub fn detect_engine(game_path: &Path, sample_files: &[PathBuf]) -> &'static str {
    let mut unreal_ini_hint = false;

    for file_path in sample_files {
        let ext = file_path
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.to_ascii_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "es3" | "reg" => return "unity",
            "rpgsave" | "rmmzsave" | "rxdata" | "rvdata" | "rvdata2" => return "rpgmaker",
            "tres" | "tscn" | "pck" => return "godot",
            "sl2" | "sl3" | "co2" => return "fromsoftware",
            "ess" | "fos" => return "bethesda",
            "sol" => return "sol",
            "eu4" | "ck3" | "hoi4" | "v3" => return "clausewitz",
            "lsv" => return "larian",
            "whs" => return "cryengine",
            "plr" | "wld" => return "monogame",
            _ => {}
        }

        let fname = file_path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();

        if fname == "engine.ini" || fname == "gameusersettings.ini" {
            unreal_ini_hint = true;
        } else if fname == "level.dat" {
            return "minecraft";
        } else if fname == "undertale.ini" || fname == "file0" {
            return "gamemaker";
        } else if fname == "savedata1000" || fname.starts_with("data00") {
            return "capcom";
        } else if fname.starts_with("sgta") || fname.starts_with("srdr") {
            return "rockstar";
        }

        if matches!(ext.as_str(), "sav" | "dat" | "save" | "bin" | "slot" | "data" | "") {
            if let Ok(mut f) = fs::File::open(file_path) {
                let mut buf = [0u8; 24];
                if let Ok(n) = f.read(&mut buf) {
                    if let Some(hit) = detect_engine_from_magic(&buf[..n], &ext, &fname) {
                        return hit;
                    }
                }
            }
        }
    }

    let lower_game_path = game_path.to_string_lossy().to_lowercase();
    if let Some(hit) = detect_engine_from_path(&lower_game_path) {
        return hit;
    }
    if unreal_ini_hint {
        return "unreal";
    }
    "custom"
}

/// ID de compte Steam (17 chiffres commençant par 7656119).
pub fn is_steam_account_id(name: &str) -> bool {
    let n = name.to_lowercase();
    n.len() == 17 && n.starts_with("7656119") && n.bytes().all(|b| b.is_ascii_digit())
}

/// ID de compte Epic (32 caractères hexadécimaux).
pub fn is_epic_account_id(name: &str) -> bool {
    let n = name.to_lowercase();
    n.len() == 32 && n.bytes().all(|b| b.is_ascii_hexdigit())
}

/// ID de compte Steam (64 bits) ou Epic (32 caractères hexadécimaux).
fn is_account_id(name: &str) -> bool {
    is_steam_account_id(name) || is_epic_account_id(name)
}

/// Charge la base de données Playnite en mémoire si elle existe sur la machine.
pub fn load_playnite_db() -> Option<Vec<u8>> {
    let p = dirs::config_dir()?.join("Playnite").join("library").join("games.db");
    fs::read(p).ok()
}

/// Scanne les manifestes cloud d'Epic Games Launcher pour identifier les dossiers de sauvegarde associés.
pub fn load_epic_cloud_folders() -> Vec<String> {
    let mut folders = Vec::new();
    let Some(local_app_data) = dirs::data_local_dir() else { return folders };
    let saves_dir = local_app_data.join("EpicGamesLauncher").join("Saved").join("Saves");
    if !saves_dir.is_dir() {
        return folders;
    }

    let Ok(user_dirs) = fs::read_dir(&saves_dir) else { return folders };
    for u in user_dirs.filter_map(|e| e.ok()) {
        let Ok(game_dirs) = fs::read_dir(u.path()) else { continue };
        for g in game_dirs.filter_map(|e| e.ok()) {
            let cache_dir = g.path().join("CloudCache");
            let Ok(manifests) = fs::read_dir(cache_dir) else { continue };
            for m in manifests.filter_map(|e| e.ok()) {
                if m.path().extension().and_then(|s| s.to_str()) == Some("manifest") {
                    if let Ok(bytes) = fs::read(m.path()) {
                        let text = if bytes.starts_with(&[0x78]) {
                            let mut decoder = flate2::read::ZlibDecoder::new(&bytes[..]);
                            let mut s = String::new();
                            decoder.read_to_string(&mut s).ok();
                            s
                        } else {
                            String::from_utf8_lossy(&bytes).into_owned()
                        };
                        for word in text.split_whitespace() {
                            if word.contains("CloudSaveFolder") || word.contains('/') || word.contains('\\') {
                                for segment in word.replace('\\', "/").split('/') {
                                    let s = segment.trim_matches(|c: char| c == '{' || c == '}').to_lowercase();
                                    if s.len() > 3
                                        && s.is_ascii()
                                        && !["appdata", "roaming", "local", "locallow", "saved", "saves", "documents"].contains(&s.as_str())
                                        && !folders.contains(&s)
                                    {
                                        folders.push(s);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    folders
}

fn check_playnite_data(data: &[u8], game_name: &str) -> Option<&'static str> {
    if game_name.trim().is_empty() {
        return None;
    }
    let without_colon = game_name.replace(':', "");
    let names: &[&str] = if without_colon != game_name {
        &[game_name, &without_colon]
    } else {
        &[game_name]
    };

    for n in names {
        let target = n.as_bytes();
        let mut pos = 0;
        while let Some(rel) = data[pos..].windows(target.len()).position(|w| w == target) {
            let idx = pos + rel;
            let start = idx.saturating_sub(1500);
            let end = (idx + 1500).min(data.len());
            let chunk = &data[start..end];

            // Epic : SourceId Epic ou PluginId Epic
            if chunk.windows(16).any(|w| {
                w == [0xdf, 0x85, 0x94, 0x7f, 0x2b, 0x11, 0x30, 0x42, 0xab, 0x6a, 0x87, 0xab, 0x1a, 0x9e, 0xf1, 0x82]
                    || w == [0x02, 0x00, 0x00, 0x00, 0xd1, 0xdb, 0xc6, 0x46, 0xb5, 0xd0, 0xb1, 0xba, 0x55, 0x9d, 0x10, 0xe4]
            }) || chunk.windows(15).any(|w| w == b"00000002-dbd1-46") {
                return Some("epic");
            }

            // Steam : SourceId Steam ou PluginId Steam
            if chunk.windows(16).any(|w| {
                w == [0xc7, 0xec, 0xc1, 0xb1, 0x8d, 0x0b, 0x12, 0x48, 0x82, 0xc0, 0x25, 0x21, 0x97, 0xea, 0x73, 0x21]
                    || w == [0xc9, 0xdf, 0x91, 0xcb, 0x77, 0xb9, 0xbf, 0x43, 0x8e, 0x70, 0x55, 0xf4, 0x6e, 0x41, 0x0f, 0xab]
            }) || chunk.windows(14).any(|w| w == b"cb91dfc9-b977-") {
                return Some("steam");
            }

            // GOG
            if chunk.windows(14).any(|w| w == b"aebe8b7c-6dc3-") {
                return Some("gog");
            }

            // Xbox
            if chunk.windows(14).any(|w| w == b"7e4fbb5e-2384-") {
                return Some("xbox");
            }

            // Amazon Games
            if chunk.windows(16).any(|w| {
                w == [0xe6, 0x38, 0xaa, 0x54, 0x25, 0xa7, 0x1d, 0x48, 0x8c, 0xe9, 0x09, 0x13, 0xf6, 0x6d, 0x7b, 0xab]
            }) || chunk.windows(14).any(|w| w == b"e6aad2c9-6e06-") {
                return Some("amazon");
            }

            // Ubisoft
            if chunk.windows(14).any(|w| w == b"c2f038e5-8b92-") {
                return Some("ubisoft");
            }

            // EA
            if chunk.windows(14).any(|w| w == b"85dd7072-a60f-") {
                return Some("ea");
            }

            pos = idx + target.len();
        }
    }
    None
}

/// Détermine le launcher d'un jeu PC avec inspection approfondie.
#[allow(dead_code)]
pub fn detect_launcher(game_path: &Path, game_name: &str) -> &'static str {
    let playnite_db = load_playnite_db();
    let epic_cloud_folders = load_epic_cloud_folders();
    detect_launcher_with_cache(game_path, game_name, playnite_db.as_deref(), Some(&epic_cloud_folders))
}

/// Charge les jeux réellement installés localement dans Steam (`libraryfolders.vdf` + `appmanifest_*.acf` + `userdata`).
fn load_steam_installed_index() -> (HashSet<String>, HashSet<u32>) {
    let mut names = HashSet::new();
    let mut userdata_appids = HashSet::new();
    let Some(steam_dir) = find_steam_dir() else {
        return (names, userdata_appids);
    };

    // 1. Dossiers userdata/<compte>/<appid> existants sur ce PC
    if let Ok(users) = fs::read_dir(steam_dir.join("userdata")) {
        for u in users.filter_map(|e| e.ok()) {
            if u.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                if let Ok(apps) = fs::read_dir(u.path()) {
                    for a in apps.filter_map(|e| e.ok()) {
                        if let Ok(id) = a.file_name().to_string_lossy().parse::<u32>() {
                            if id > 10 && id < 10_000_000 {
                                userdata_appids.insert(id);
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Bibliothèques Steam (libraryfolders.vdf) -> appmanifest_*.acf
    let mut libs = vec![steam_dir.join("steamapps")];
    if let Ok(vdf) = fs::read_to_string(steam_dir.join("steamapps").join("libraryfolders.vdf")) {
        for line in vdf.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("\"path\"") {
                if let Some(val) = rest.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    let lib = PathBuf::from(val.replace("\\\\", "\\")).join("steamapps");
                    if lib.is_dir() && !libs.contains(&lib) {
                        libs.push(lib);
                    }
                }
            }
        }
    }

    for lib in libs {
        let Ok(rd) = fs::read_dir(&lib) else { continue };
        for entry in rd.filter_map(|e| e.ok()) {
            let fname = entry.file_name().to_string_lossy().to_lowercase();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else { continue };
            for line in text.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("\"name\"") {
                    if let Some(val) = rest.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                        let k = norm_key(val);
                        if !k.is_empty() {
                            names.insert(k);
                        }
                    }
                } else if let Some(rest) = t.strip_prefix("\"appid\"") {
                    if let Some(val) = rest.trim().strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                        if let Ok(id) = val.parse::<u32>() {
                            userdata_appids.insert(id);
                        }
                    }
                }
            }
        }
    }

    (names, userdata_appids)
}

/// Charge les noms de jeux réellement installés via Epic Games Launcher (`ProgramData/Epic/EpicGamesLauncher/Data/Manifests/*.item`).
fn load_epic_installed_names() -> HashSet<String> {
    let mut names = HashSet::new();
    let program_data = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let manifests = program_data.join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests");
    let Ok(rd) = fs::read_dir(manifests) else { return names };
    for entry in rd.filter_map(|e| e.ok()) {
        if entry.path().extension().and_then(|s| s.to_str()) != Some("item") {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(entry.path()) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(dn) = v.get("DisplayName").and_then(|x| x.as_str()) {
                    let k = norm_key(dn);
                    if !k.is_empty() {
                        names.insert(k);
                    }
                }
            }
        }
    }
    names
}

pub fn detect_launcher_with_cache(
    game_path: &Path,
    game_name: &str,
    playnite_db: Option<&[u8]>,
    epic_cloud_folders: Option<&[String]>,
) -> &'static str {
    detect_launcher_full(game_path, game_name, None, playnite_db, epic_cloud_folders, None, None)
}

fn detect_launcher_full(
    game_path: &Path,
    game_name: &str,
    steam_app_id: Option<u32>,
    playnite_db: Option<&[u8]>,
    epic_cloud_folders: Option<&[String]>,
    steam_index: Option<&(HashSet<String>, HashSet<u32>)>,
    epic_installed: Option<&HashSet<String>>,
) -> &'static str {
    let lower_path = game_path.to_string_lossy().to_lowercase();

    // 1. Xbox PC / Microsoft Store / Game Pass
    if (lower_path.contains("packages") && (lower_path.contains("wgs") || lower_path.contains("microsoft") || lower_path.contains("xbox")))
        || lower_path.contains("xboxgames")
        || lower_path.contains("gamingpass")
        || lower_path.contains("gamingservices")
    {
        return "xbox";
    }

    // 2. Epic Games direct dans le chemin ou compte 32 hex
    if lower_path.contains("epic games")
        || lower_path.contains("epicgames")
        || lower_path.contains("com.epicgames")
        || lower_path.contains("eos")
    {
        return "epic";
    }

    for comp in game_path.components() {
        let s = comp.as_os_str().to_string_lossy();
        if is_epic_account_id(&s) {
            return "epic";
        }
        if is_steam_account_id(&s) {
            return "steam";
        }
    }

    // 3. Steam direct dans le chemin
    if lower_path.contains("steam/userdata")
        || lower_path.contains("steam\\userdata")
        || lower_path.contains("steamapps")
    {
        return "steam";
    }

    // 4. Autres launchers par arborescence
    if lower_path.contains("gog.com") || lower_path.contains("gog games") || lower_path.contains("galaxy") {
        return "gog";
    }
    if lower_path.contains("ubisoft") || lower_path.contains("uplay") {
        return "ubisoft";
    }
    if lower_path.contains("electronic arts") || lower_path.contains("ea games") || lower_path.contains("origin") {
        return "ea";
    }
    if lower_path.contains("battle.net") || lower_path.contains("blizzard") {
        return "battlenet";
    }
    if lower_path.contains("amazon games") {
        return "amazon";
    }

    // 5. Fichiers et dossiers enfants directs
    if let Ok(rd) = fs::read_dir(game_path) {
        for entry in rd.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.ends_with(".vdf") || is_steam_account_id(&name) {
                return "steam";
            }
            if is_epic_account_id(&name) || name.contains("epic") {
                return "epic";
            }
            if name.contains("gog") || name.ends_with(".gog") {
                return "gog";
            }
            if name.contains("uplay") || name.contains("ubisoft") {
                return "ubisoft";
            }
        }
    }

    // 6. Dossiers synchronisés par Epic Games Launcher Cloud
    if let Some(folders) = epic_cloud_folders {
        for kw in folders {
            if lower_path.contains(kw) {
                return "epic";
            }
        }
    }

    // 7. Manifestes locaux Steam & Epic (jeux réellement installés sur ce PC)
    let clean_target = norm_key(game_name);
    if !clean_target.is_empty() {
        if let Some((steam_names, steam_ids)) = steam_index {
            if steam_names.contains(&clean_target) || steam_app_id.map_or(false, |id| steam_ids.contains(&id)) {
                return "steam";
            }
        }
        if let Some(epic_names) = epic_installed {
            if epic_names.contains(&clean_target) {
                return "epic";
            }
        }
    }

    // 8. Base de données Playnite (si présente sur le système)
    if let Some(data) = playnite_db {
        if let Some(launcher) = check_playnite_data(data, game_name) {
            return launcher;
        }
    }

    "other"
}

/* ------------------------------ Aides de noms ------------------------------ */

fn child_dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(p)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                // file_type() ne suit pas les liens symboliques : pas de boucle, pas de sortie du dossier.
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn lower_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn is_ignored(p: &Path) -> bool {
    let n = lower_name(p);
    n.is_empty()
        || n.starts_with('.')
        || n.starts_with("visual studio")
        || (n.starts_with("my ") && n != "my games") // My Music, My Pictures, My Videos…
        || n.ends_with(".savevault_tmp")
        || n.ends_with(".savevault_old")
        || n.ends_with(".savevault_del")
        || IGNORED.contains(&n.as_str())
}

/// Extrait un App ID Steam d'un chemin (ex. Steam/userdata/<compte>/<appid>).
fn extract_steam_app_id(path: &Path) -> Option<u32> {
    let lower = path.to_string_lossy().to_lowercase();
    if !lower.contains("steam") && !lower.contains("userdata") {
        return None;
    }
    for comp in path.components() {
        let s = comp.as_os_str().to_string_lossy();
        if let Ok(id) = s.parse::<u32>() {
            // Un App ID Steam valide est généralement compris entre 10 et 10 000 000.
            if id > 10 && id < 10_000_000 {
                return Some(id);
            }
        }
    }
    None
}

/// slot1, save_02, profile 3, 12345… : des sous-dossiers de parties, pas des noms de jeux.
fn is_slot_like(lower: &str) -> bool {
    let stem = lower.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '_' || c == '-');
    stem.is_empty() || ["slot", "save", "profile", "player", "world", "character", "file", "game"].contains(&stem)
}

fn is_generic(name: &str) -> bool {
    let n = name.to_lowercase();
    SAVE_DIR_NAMES.contains(&n.as_str())
        || GENERIC_NAMES.contains(&n.as_str())
        || is_account_id(&n)
        || is_slot_like(&n)
}

fn is_container(name: &str) -> bool {
    CONTAINERS.contains(&name.to_lowercase().as_str())
}

fn norm_key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Cherche un App ID Steam dans la base des jeux connus d'après le nom du jeu.
fn find_known_steam_app_id(db: &[KnownGame], name: &str) -> Option<u32> {
    let target = norm_key(name);
    if target.is_empty() {
        return None;
    }
    for g in db {
        if norm_key(&g.name) == target {
            if let Some(id) = g.steam_app_id {
                return Some(id);
            }
        }
    }
    None
}

/// « Attack on Titan2_AOT2 » → « Attack on Titan2 AOT2 ».
fn clean_name(s: &str) -> String {
    let c = s.replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ");
    if c.is_empty() {
        "Jeu".into()
    } else {
        c
    }
}

/// Index du premier composant (en partant de la fin) qui ressemble à un nom de jeu.
fn pick_name(comps: &[String]) -> Option<usize> {
    for i in (0..comps.len()).rev() {
        if is_container(&comps[i]) {
            return None;
        }
        if !is_generic(&comps[i]) {
            return Some(i);
        }
    }
    None
}

fn components(p: &Path) -> Vec<String> {
    p.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect()
}

/// Nom lisible d'un dossier ajouté à la main : `…\Spider-Man\7656…\` → « Spider-Man ».
fn friendly_name(path: &Path) -> String {
    let comps = components(path);
    match pick_name(&comps) {
        Some(i) => clean_name(&comps[i]),
        None => clean_name(comps.last().map(String::as_str).unwrap_or("")),
    }
}

/* ------------------------------ Heuristique ------------------------------- */

/// Un emplacement à analyser.
struct Root {
    path: PathBuf,
    /// Libellé affiché pour départager deux jeux de même nom.
    label: &'static str,
    max_depth: usize,
    /// Zones bruyantes (AppData) : on n'accepte que des preuves fortes.
    strict: bool,
    /// Zones 100 % jeux (Saved Games, LocalLow) : .dat accepté.
    weak_ok: bool,
    /// Les sous-dossiers d'un éditeur connu (KoeiTecmo…) sont considérés comme des jeux.
    publishers: bool,
}

struct Candidate {
    path: PathBuf,
    name: String,
    label: &'static str,
}

fn split_name(fname: &str) -> (&str, &str) {
    match fname.rfind('.') {
        Some(i) if i > 0 => (&fname[..i], &fname[i + 1..]),
        _ => (fname, ""),
    }
}

/// Détermine si un fichier texte ou log est en réalité une sauvegarde ou des statistiques (ex. Cube Runner Stats.txt).
fn is_save_or_stat_file(stem: &str, ext: &str) -> bool {
    if ext == "txt" || ext == "log" {
        let s = stem.to_lowercase();
        return s.contains("stat")
            || s.contains("save")
            || s.contains("prog")
            || s.contains("score")
            || s.contains("data")
            || s.contains("player")
            || s.contains("item");
    }
    false
}

/// Ce dossier contient-il (directement) des fichiers de sauvegarde ?
fn dir_has_evidence(dir: &Path, root: &Root) -> bool {
    let name = lower_name(dir);
    let parent_name = dir.parent().map(lower_name).unwrap_or_default();
    let is_unreal_savegames = name == "savegames" && parent_name == "saved";
    let Ok(rd) = fs::read_dir(dir) else { return false };
    let mut content = 0usize;
    let mut has_child_dir = false;
    for e in rd.filter_map(|e| e.ok()).take(500) {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            has_child_dir = true;
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        let fname = e.file_name().to_string_lossy().to_lowercase();
        let (stem, ext) = split_name(&fname);
        if SAVE_EXT.contains(&ext) || ((root.weak_ok || is_unreal_savegames) && WEAK_EXT.contains(&ext)) {
            return true;
        }
        let noise = NOT_SAVE_EXT.contains(&ext) && !is_save_or_stat_file(stem, ext);
        if !root.strict && !noise && (stem.contains("save") || stem.starts_with("slot") || stem.contains("stat")) {
            return true;
        }
        if !noise && !CONFIG_EXT.contains(&ext) {
            content += 1;
        }
    }
    // Dossier Unreal explicitement nommé Saved/SaveGames (même avec sous-dossiers de profil/SteamID ou fichiers sans extension)
    if is_unreal_savegames && (content > 0 || (has_child_dir && has_content(dir, 3))) {
        return true;
    }
    // Dossier nommé « SAVEDATA », « Saves »… ou ID de compte (Steam/Epic) contenant de vrais fichiers.
    content > 0 && (SAVE_DIR_NAMES.contains(&name.as_str()) || (!root.strict && is_account_id(&name)))
}

fn walk(dir: &Path, depth: usize, root: &Root, budget: &mut usize, found: &mut Vec<PathBuf>) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    if depth >= 1 && dir_has_evidence(dir, root) {
        found.push(dir.to_path_buf());
        return; // inutile de descendre : on a trouvé les sauvegardes
    }
    if depth >= root.max_depth {
        return;
    }
    for sub in child_dirs(dir) {
        if !is_ignored(&sub) {
            walk(&sub, depth + 1, root, budget, found);
        }
    }
}

/// Un dossier contient-il des fichiers « utiles » (ni média, ni log, ni simple config) ?
fn has_content(dir: &Path, depth: usize) -> bool {
    WalkDir::new(dir)
        .max_depth(depth)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .take(500)
        .any(|e| {
            let f = e.file_name().to_string_lossy().to_lowercase();
            let (stem, ext) = split_name(&f);
            let is_noise = NOT_SAVE_EXT.contains(&ext) && !is_save_or_stat_file(stem, ext);
            !is_noise && !CONFIG_EXT.contains(&ext)
        })
}

/// Dossier du jeu (premier nom non générique en remontant) et son nom lisible.
fn game_folder(root: &Path, found: &Path) -> (PathBuf, String) {
    let rel = found.strip_prefix(root).unwrap_or(found);
    let comps = components(rel);
    match pick_name(&comps) {
        Some(i) => (
            comps[..=i].iter().fold(root.to_path_buf(), |p, c| p.join(c)),
            clean_name(&comps[i]),
        ),
        None => (found.to_path_buf(), clean_name(comps.last().map(String::as_str).unwrap_or(""))),
    }
}

fn path_starts_with_ci(a: &Path, b: &Path) -> bool {
    let a_comps: Vec<_> = a.components().collect();
    let b_comps: Vec<_> = b.components().collect();
    if a_comps.len() < b_comps.len() {
        return false;
    }
    a_comps.iter().zip(b_comps.iter()).all(|(ca, cb)| {
        ca.as_os_str().to_string_lossy().eq_ignore_ascii_case(&cb.as_os_str().to_string_lossy())
    })
}

fn overlaps(claimed: &[PathBuf], p: &Path) -> bool {
    claimed.iter().any(|c| path_starts_with_ci(c, p) || path_starts_with_ci(p, c))
}

fn detect_in_root(root: &Root) -> Vec<Candidate> {
    if !root.path.is_dir() {
        return vec![];
    }
    let mut budget = 20_000usize;
    let mut found = Vec::new();
    walk(&root.path, 0, root, &mut budget, &mut found);

    // Regroupe par dossier de jeu : un seul dossier de sauvegardes → on le prend tel quel ;
    // plusieurs (Saves + Profiles, plusieurs comptes Steam…) → on prend le dossier du jeu.
    let mut groups: BTreeMap<PathBuf, (String, Vec<PathBuf>)> = BTreeMap::new();
    for f in found {
        let (folder, name) = game_folder(&root.path, &f);
        groups.entry(folder).or_insert_with(|| (name, Vec::new())).1.push(f);
    }
    let mut out: Vec<Candidate> = groups
        .into_iter()
        .map(|(folder, (name, mut list))| Candidate {
            path: if list.len() == 1 { list.remove(0) } else { folder },
            name,
            label: root.label,
        })
        .collect();

    // Dossiers d'éditeurs (KoeiTecmo, Capcom…) : chaque sous-dossier non vide est un jeu.
    if root.publishers {
        for publisher in child_dirs(&root.path) {
            if !PUBLISHERS.contains(&norm_key(&lower_name(&publisher)).as_str()) {
                continue;
            }
            for game in child_dirs(&publisher) {
                if is_ignored(&game) || out.iter().any(|c| c.path.starts_with(&game) || game.starts_with(&c.path)) {
                    continue;
                }
                if has_content(&game, 3) {
                    out.push(Candidate { name: friendly_name(&game), path: game, label: root.label });
                }
            }
        }
    }
    out
}

fn default_roots() -> Vec<Root> {
    let mut roots = Vec::new();
    let mut add = |path: Option<PathBuf>, label, max_depth, strict, weak_ok, publishers| {
        if let Some(path) = path {
            roots.push(Root { path, label, max_depth, strict, weak_ok, publishers });
        }
    };
    let home = dirs::home_dir();
    add(dirs::document_dir(), "Documents", 5, false, false, true);
    add(dirs::public_dir().map(|p| p.join("Documents")), "Public", 5, false, false, true);
    add(home.as_ref().map(|h| h.join("Saved Games")), "Saved Games", 4, false, true, true);
    add(home.as_ref().map(|h| h.join("AppData").join("LocalLow")), "LocalLow", 3, false, true, false);
    add(dirs::config_dir(), "AppData Roaming", 4, true, false, false);
    add(dirs::data_local_dir(), "AppData Local", 4, true, false, false);
    roots
}

/* -------------------------------- Assemblage -------------------------------- */

struct Entry {
    /// Nom sur lequel repose l'identifiant (stable) et nom affiché.
    id_base: String,
    name: String,
    label: Option<&'static str>,
    path: PathBuf,
    source: &'static str,
    st: Stats,
    steam_app_id: Option<u32>,
    launcher: String,
    engine: String,
}

#[allow(dead_code)]
fn build(db: &[KnownGame], extra_paths: &[String], roots: &[Root]) -> Vec<DetectedGame> {
    build_with_catalog(db, extra_paths, roots, false)
}

fn build_with_catalog(
    db: &[KnownGame],
    extra_paths: &[String],
    roots: &[Root],
    include_catalog: bool,
) -> Vec<DetectedGame> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut claimed: Vec<PathBuf> = Vec::new();
    let playnite_db = load_playnite_db();
    let epic_cloud_folders = load_epic_cloud_folders();
    let steam_index = load_steam_installed_index();
    let epic_installed = load_epic_installed_names();

    // 1) Jeux connus
    for g in db {
        'game: for tpl in &g.paths {
            for p in expand_all(tpl) {
                if !p.is_dir() {
                    continue;
                }
                if overlaps(&claimed, &p) {
                    continue;
                }
                let st = stats(&p);
                if st.files > 0 && st.has_useful_content {
                    claimed.push(p.clone());
                    for other_tpl in &g.paths {
                        for op in expand_all(other_tpl) {
                            if op.is_dir() && !overlaps(&claimed, &op) {
                                claimed.push(op);
                            }
                        }
                    }
                    let steam_app_id = g.steam_app_id.or_else(|| extract_steam_app_id(&p));
                    let launcher = detect_launcher_full(&p, &g.name, steam_app_id, playnite_db.as_deref(), Some(&epic_cloud_folders), Some(&steam_index), Some(&epic_installed)).to_string();
                    let engine = detect_engine(&p, &st.sample_files).to_string();
                    entries.push(Entry {
                        id_base: g.name.clone(),
                        name: g.name.clone(),
                        label: None,
                        path: p,
                        source: "known",
                        st,
                        steam_app_id,
                        launcher,
                        engine,
                    });
                    break 'game;
                }
            }
        }
    }

    // 2) Dossiers ajoutés manuellement (l'identifiant garde le nom brut du dossier : compatibilité avec les anciens backups)
    for raw in extra_paths {
        let p = PathBuf::from(raw);
        if !p.is_dir() || overlaps(&claimed, &p) {
            continue;
        }
        let id_base = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Jeu personnalisé".into());
        let st = stats(&p);
        claimed.push(p.clone());
        let steam_app_id = extract_steam_app_id(&p)
            .or_else(|| find_known_steam_app_id(db, &id_base))
            .or_else(|| find_known_steam_app_id(db, &friendly_name(&p)));
        let launcher = detect_launcher_full(&p, &friendly_name(&p), steam_app_id, playnite_db.as_deref(), Some(&epic_cloud_folders), Some(&steam_index), Some(&epic_installed)).to_string();
        let engine = detect_engine(&p, &st.sample_files).to_string();
        entries.push(Entry {
            name: friendly_name(&p),
            id_base,
            label: None,
            path: p,
            source: "custom",
            st,
            steam_app_id,
            launcher,
            engine,
        });
    }

    // 2b) Catalogue embarqué de 679 jeux (`use_engine::games`)
    if include_catalog {
        for m in use_engine::games::discover_catalog_saves() {
            if !m.path.is_dir() || overlaps(&claimed, &m.path) {
                continue;
            }
            let st = stats(&m.path);
            if st.files == 0 || !st.has_useful_content {
                continue;
            }
            claimed.push(m.path.clone());
            let steam_app_id = m
                .steam_app_id
                .or_else(|| extract_steam_app_id(&m.path))
                .or_else(|| find_known_steam_app_id(db, m.name));
            let launcher = detect_launcher_full(
                &m.path,
                m.name,
                steam_app_id,
                playnite_db.as_deref(),
                Some(&epic_cloud_folders),
                Some(&steam_index),
                Some(&epic_installed),
            )
            .to_string();
            let engine = detect_engine(&m.path, &st.sample_files).to_string();
            entries.push(Entry {
                id_base: m.name.to_string(),
                name: m.name.to_string(),
                label: None,
                path: m.path,
                source: "known",
                st,
                steam_app_id,
                launcher,
                engine,
            });
        }
    }

    // 3) Heuristique
    for root in roots {
        for c in detect_in_root(root) {
            if overlaps(&claimed, &c.path) {
                continue;
            }
            let st = stats(&c.path);
            if st.files == 0 {
                continue;
            }
            claimed.push(c.path.clone());
            let engine = detect_engine(&c.path, &st.sample_files).to_string();
            let steam_app_id = if engine == "renpy" {
                None
            } else {
                extract_steam_app_id(&c.path)
                    .or_else(|| find_known_steam_app_id(db, &c.name))
            };
            let launcher = detect_launcher_full(&c.path, &c.name, steam_app_id, playnite_db.as_deref(), Some(&epic_cloud_folders), Some(&steam_index), Some(&epic_installed)).to_string();
            entries.push(Entry {
                id_base: c.name.clone(),
                name: c.name,
                label: Some(c.label),
                path: c.path,
                source: "heuristic",
                st,
                steam_app_id,
                launcher,
                engine,
            });
        }
    }

    // 4) Xbox PC / Microsoft Store (`AppData/Local/Packages/*/SystemAppData/wgs`)
    if let Some(local_data) = dirs::data_local_dir() {
        let pkgs = local_data.join("Packages");
        if let Ok(rd) = fs::read_dir(&pkgs) {
            for entry in rd.filter_map(|e| e.ok()) {
                if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    continue;
                }
                let pfn = entry.file_name().to_string_lossy().into_owned();
                let lower_pfn = pfn.to_lowercase();
                if lower_pfn.starts_with("microsoft.")
                    || lower_pfn.starts_with("windows.")
                    || lower_pfn.contains("gamingservices")
                    || lower_pfn.contains("xboxapp")
                    || lower_pfn.contains("xboxidentity")
                    || lower_pfn.contains("storepurchase")
                {
                    continue;
                }
                let wgs_dir = entry.path().join("SystemAppData").join("wgs");
                if !wgs_dir.is_dir() || overlaps(&claimed, &wgs_dir) {
                    continue;
                }
                let st = stats(&wgs_dir);
                if st.files == 0 {
                    continue;
                }
                claimed.push(wgs_dir.clone());
                let name = crate::wgs::friendly_package_name(&pfn);
                let steam_app_id = find_known_steam_app_id(db, &name);
                let engine = detect_engine(&wgs_dir, &st.sample_files).to_string();
                entries.push(Entry {
                    id_base: format!("{name}-xbox"),
                    name,
                    label: Some("Xbox PC"),
                    path: wgs_dir,
                    source: "heuristic",
                    st,
                    steam_app_id,
                    launcher: "xbox".into(),
                    engine,
                });
            }
        }
    }

    // 4. Émulateurs PC courants (RetroArch, Dolphin, PCSX2, PPSSPP, RPCS3, Ryujinx, yuzu)
    let emu_candidates: Vec<(&str, Option<PathBuf>)> = vec![
        ("RetroArch Saves", dirs::config_dir().map(|d| d.join("RetroArch").join("saves"))),
        ("RetroArch Saves", dirs::home_dir().map(|h| h.join("RetroArch").join("saves"))),
        ("Dolphin (GameCube / Wii)", dirs::document_dir().map(|d| d.join("Dolphin Emulator").join("GC"))),
        ("Dolphin (Wii)", dirs::document_dir().map(|d| d.join("Dolphin Emulator").join("Wii"))),
        ("PCSX2 (PlayStation 2)", dirs::document_dir().map(|d| d.join("PCSX2").join("memcards"))),
        ("PPSSPP (PSP)", dirs::document_dir().map(|d| d.join("PPSSPP").join("PSP").join("SAVEDATA"))),
        ("Ryujinx (Switch)", dirs::config_dir().map(|d| d.join("Ryujinx").join("bis").join("user").join("save"))),
        ("Yuzu / Suyu (Switch)", dirs::config_dir().map(|d| d.join("yuzu").join("nand").join("user").join("save"))),
    ];
    for (emu_name, path_opt) in emu_candidates {
        let Some(p) = path_opt else { continue };
        if !p.is_dir() || overlaps(&claimed, &p) {
            continue;
        }
        let st = stats(&p);
        if st.files == 0 {
            continue;
        }
        claimed.push(p.clone());
        entries.push(Entry {
            id_base: format!("{emu_name}-emu"),
            name: emu_name.to_string(),
            label: Some("Émulateur"),
            path: p,
            source: "heuristic",
            st,
            steam_app_id: None,
            launcher: "other".into(),
            engine: "custom".into(),
        });
    }

    // Noms affichés : deux jeux de même nom → le second reçoit l'emplacement entre parenthèses.
    let mut seen_names: HashMap<String, usize> = HashMap::new();
    for e in &entries {
        *seen_names.entry(e.name.to_lowercase()).or_insert(0) += 1;
    }
    // Identifiants uniques et stables : le premier garde le nom seul, les autres reçoivent un hash de leur chemin.
    let mut used_ids: HashMap<String, usize> = HashMap::new();
    let mut games: Vec<DetectedGame> = Vec::new();
    for e in entries {
        let base = slugify(&e.id_base);
        let mut id = base.clone();
        if used_ids.contains_key(&id) {
            id = format!("{base}-{}", short_hash(&e.path.to_string_lossy()));
        }
        *used_ids.entry(id.clone()).or_insert(0) += 1;

        let dup = seen_names.get(&e.name.to_lowercase()).copied().unwrap_or(0) > 1;
        let name = match (dup, e.label) {
            (true, Some(label)) => format!("{} ({label})", e.name),
            _ => e.name,
        };
        games.push(DetectedGame {
            id,
            name,
            save_path: e.path.to_string_lossy().into_owned(),
            source: e.source.into(),
            file_count: e.st.files,
            size_bytes: e.st.size,
            last_modified: e.st.modified,
            editable_count: e.st.editable,
            missing: false,
            steam_app_id: e.steam_app_id,
            launcher: e.launcher,
            engine: e.engine,
        });
    }
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    games
}

static PARSED_KNOWN_DB: std::sync::OnceLock<Vec<KnownGame>> = std::sync::OnceLock::new();

#[derive(Clone)]
pub struct KnownGameRef {
    pub name: String,
    pub paths: Vec<String>,
    pub steam_app_id: Option<u32>,
}

/// Retourne une vue en lecture seule des jeux connus pour la détection d'archives externes.
pub fn known_games_snapshot() -> Vec<KnownGameRef> {
    let db = PARSED_KNOWN_DB.get_or_init(|| serde_json::from_str(KNOWN_DB).unwrap_or_default());
    db.iter()
        .map(|k| KnownGameRef {
            name: k.name.clone(),
            paths: k.paths.clone(),
            steam_app_id: k.steam_app_id,
        })
        .collect()
}

/// Retourne les noms normalisés des processus actifs pour détecter les jeux ouverts.
pub fn running_game_hints() -> Vec<String> {
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(res) = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(0x0800_0000)
            .output()
        {
            let text = String::from_utf8_lossy(&res.stdout);
            for line in text.lines() {
                let first = line.split(',').next().unwrap_or("").trim_matches('"');
                let stem = first.strip_suffix(".exe").or_else(|| first.strip_suffix(".EXE")).unwrap_or(first);
                let n = norm_key(stem);
                if n.len() >= 4 && !out.contains(&n) {
                    out.push(n);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(rd) = fs::read_dir("/proc") {
            for e in rd.filter_map(|e| e.ok()) {
                if let Ok(comm) = fs::read_to_string(e.path().join("comm")) {
                    let n = norm_key(&comm);
                    if n.len() >= 4 && !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        }
    }
    out
}

/// Scanne les emplacements standards + les dossiers ajoutés par l'utilisateur.
pub fn scan(extra_paths: &[String]) -> Result<Vec<DetectedGame>> {
    let db = PARSED_KNOWN_DB.get_or_init(|| serde_json::from_str(KNOWN_DB).unwrap_or_default());
    Ok(build_with_catalog(db, extra_paths, &default_roots(), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(base: &Path, rel: &str) {
        let p = base.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("savevault_test_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn docs_root(path: PathBuf) -> Root {
        Root { path, label: "Documents", max_depth: 5, strict: false, weak_ok: false, publishers: true }
    }

    fn names(c: &[Candidate]) -> Vec<String> {
        let mut v: Vec<String> = c.iter().map(|c| c.name.clone()).collect();
        v.sort();
        v
    }

    #[test]
    fn documents_cas_de_l_utilisateur() {
        let d = tmp("docs");
        // Spider-Man : dossier d'ID Steam dans Documents (extension inconnue)
        touch(&d, "Marvel's Spider-Man Remastered/76561199859097845/progress.bin");
        // KoeiTecmo : dossier d'éditeur + SAVEDATA + jeu sans dossier SAVEDATA
        touch(&d, "KoeiTecmo/Attack on Titan2_AOT2/SAVEDATA/slot1.bin");
        touch(&d, "KoeiTecmo/FAIRY TAIL 2/data.bin");
        touch(&d, "KoeiTecmo/Vide/config.ini"); // que de la config : pas un jeu
        // Classiques
        touch(&d, "My Games/Foo Game/Saves/a.sav");
        // Faux positifs à éviter
        touch(&d, "Travail/rapport.docx");
        touch(&d, "Travail/Save the date.docx");
        touch(&d, "Projets/notes.txt");
        touch(&d, "Zoom/x.sav"); // dossier ignoré

        let found = detect_in_root(&docs_root(d.clone()));
        assert_eq!(
            names(&found),
            vec!["Attack on Titan2 AOT2", "FAIRY TAIL 2", "Foo Game", "Marvel's Spider-Man Remastered"],
            "trouvé : {:?}",
            names(&found)
        );
        // Un seul ID Steam → on garde le dossier de l'ID, comme le chemin donné
        let spider = found.iter().find(|c| c.name.starts_with("Marvel")).unwrap();
        assert!(spider.path.ends_with("76561199859097845"));
        let aot = found.iter().find(|c| c.name.starts_with("Attack")).unwrap();
        assert!(aot.path.ends_with("SAVEDATA"));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn plusieurs_comptes_steam_remontent_au_dossier_du_jeu() {
        let d = tmp("multi");
        touch(&d, "Some Game/76561199859097845/a.bin");
        touch(&d, "Some Game/76561198000000001/a.bin");
        let found = detect_in_root(&docs_root(d.clone()));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Some Game");
        assert!(found[0].path.ends_with("Some Game"));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn appdata_strict_et_locallow() {
        let d = tmp("strict");
        touch(&d, "MyUEGame/Saved/SaveGames/Slot.sav"); // Unreal Engine
        touch(&d, "SomeApp/state.dat"); // .dat seul ne suffit pas en AppData
        touch(&d, "Microsoft/thing.sav"); // ignoré
        touch(&d, "Notes/saved_notes.json"); // stem « save » ne suffit pas en mode strict
        let strict = Root { path: d.clone(), label: "AppData Local", max_depth: 4, strict: true, weak_ok: false, publishers: false };
        assert_eq!(names(&detect_in_root(&strict)), vec!["MyUEGame"]);

        let l = tmp("low");
        touch(&l, "Team Cherry/Hollow Knight/user1.dat");
        let low = Root { path: l.clone(), label: "LocalLow", max_depth: 3, strict: false, weak_ok: true, publishers: false };
        assert_eq!(names(&detect_in_root(&low)), vec!["Hollow Knight"]);
        let _ = fs::remove_dir_all(d);
        let _ = fs::remove_dir_all(l);
    }

    #[test]
    fn nom_d_un_dossier_perso() {
        // Séparateurs natifs : le test tourne aussi bien sous Windows que sous Linux.
        let native: PathBuf = ["Users", "moi", "Documents", "KoeiTecmo", "Attack on Titan2_AOT2", "SAVEDATA"].iter().collect();
        assert_eq!(friendly_name(&native), "Attack on Titan2 AOT2");
        let steam: PathBuf = ["Users", "moi", "Documents", "Spider-Man", "76561199859097845"].iter().collect();
        assert_eq!(friendly_name(&steam), "Spider-Man");
    }

    #[test]
    fn assemblage_ids_et_doublons() {
        let d = tmp("build");
        touch(&d, "Docs/Alpha/Saves/a.sav");
        touch(&d, "Local/Alpha/Saved/SaveGames/b.sav");
        let roots = vec![
            docs_root(d.join("Docs")),
            Root { path: d.join("Local"), label: "AppData Local", max_depth: 4, strict: true, weak_ok: false, publishers: false },
        ];
        let games = build(&[], &[], &roots);
        assert_eq!(games.len(), 2);
        let ids: Vec<&str> = games.iter().map(|g| g.id.as_str()).collect();
        assert!(ids.contains(&"alpha"));
        assert!(games.iter().any(|g| g.name == "Alpha (Documents)"));
        assert!(games.iter().any(|g| g.name == "Alpha (AppData Local)"));
        assert_ne!(games[0].id, games[1].id);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn detection_steam_app_id() {
        let p: PathBuf = ["Users", "demo", "Steam", "userdata", "12345678", "1245620", "remote"].iter().collect();
        assert_eq!(extract_steam_app_id(&p), Some(1245620));

        let non_steam: PathBuf = ["Users", "demo", "Documents", "MyGame"].iter().collect();
        assert_eq!(extract_steam_app_id(&non_steam), None);
    }

    #[test]
    fn resolution_steam_app_id_par_nom() {
        let db = PARSED_KNOWN_DB.get_or_init(|| serde_json::from_str(KNOWN_DB).unwrap_or_default());
        assert_eq!(find_known_steam_app_id(&db, "Elden Ring"), Some(1245620));
        assert_eq!(find_known_steam_app_id(&db, "eldenring"), Some(1245620));
        assert_eq!(find_known_steam_app_id(&db, "WarmSnow"), Some(1296830));
        assert_eq!(find_known_steam_app_id(&db, "Yes Your Grace"), Some(1115690));
        assert_eq!(find_known_steam_app_id(&db, "Agency-1643047951"), None);
        assert_eq!(find_known_steam_app_id(&db, "JeuTotalementInconnu123"), None);
    }

    #[test]
    fn detection_launcher_et_engine() {
        let p_steam: PathBuf = ["Steam", "userdata", "12345", "100", "remote"].iter().collect();
        assert_eq!(detect_launcher(&p_steam, "Jeu Steam"), "steam");

        let p_steam_id: PathBuf = ["Marvel's Spider-Man Remastered", "76561199859097845"].iter().collect();
        assert_eq!(detect_launcher(&p_steam_id, "Marvel's Spider-Man Remastered"), "steam");

        let p_xbox: PathBuf = ["AppData", "Local", "Packages", "Microsoft.XboxApp_8wekyb3d8bbwe", "SystemAppData", "wgs"].iter().collect();
        assert_eq!(detect_launcher(&p_xbox, "Jeu Xbox"), "xbox");

        let p_epic: PathBuf = ["AppData", "Local", "EpicGamesLauncher", "Saved"].iter().collect();
        assert_eq!(detect_launcher(&p_epic, "Jeu Epic"), "epic");

        let p_epic_acc: PathBuf = ["AppData", "Roaming", "Brotato", "1734772ce4c84636b87b1222309f937c"].iter().collect();
        assert_eq!(detect_launcher(&p_epic_acc, "Brotato"), "epic");

        let p_gog: PathBuf = ["Galaxy", "Games", "MyGame"].iter().collect();
        assert_eq!(detect_launcher(&p_gog, "Jeu GOG"), "gog");

        let p_ubisoft: PathBuf = ["Ubisoft Game Launcher", "savegames", "1234"].iter().collect();
        assert_eq!(detect_launcher(&p_ubisoft, "Jeu Ubisoft"), "ubisoft");

        let p_ea: PathBuf = ["Electronic Arts", "The Sims 4"].iter().collect();
        assert_eq!(detect_launcher(&p_ea, "The Sims 4"), "ea");

        let p_other: PathBuf = ["Documents", "The Wind Road"].iter().collect();
        assert_eq!(detect_launcher(&p_other, "The Wind Road"), "other");

        let p_standalone: PathBuf = ["AppData", "LocalLow", "Brave At Night", "Yes, Your Grace"].iter().collect();
        assert_eq!(detect_launcher(&p_standalone, "Yes, Your Grace"), "other");

        // Test moteurs
        let ue_path: PathBuf = ["AppData", "Local", "MyGame", "Saved", "SaveGames"].iter().collect();
        assert_eq!(detect_engine(&ue_path, &[]), "unreal");

        let unity_path: PathBuf = ["AppData", "LocalLow", "Company", "Game"].iter().collect();
        assert_eq!(detect_engine(&unity_path, &[]), "unity");

        let godot_path: PathBuf = ["AppData", "Roaming", "Godot", "app_userdata", "Game"].iter().collect();
        assert_eq!(detect_engine(&godot_path, &[]), "godot");

        let renpy_path: PathBuf = ["AppData", "Roaming", "RenPy", "Game"].iter().collect();
        assert_eq!(detect_engine(&renpy_path, &[]), "renpy");

        let sample_es3 = vec![PathBuf::from("save.es3")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_es3), "unity");

        let sample_rpg = vec![PathBuf::from("file1.rpgsave")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_rpg), "rpgmaker");

        let sample_fs = vec![PathBuf::from("ER0000.sl2")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_fs), "fromsoftware");

        let sample_beth = vec![PathBuf::from("quicksave.ess")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_beth), "bethesda");

        let sample_pdx = vec![PathBuf::from("ironman.eu4")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_pdx), "clausewitz");

        let sample_bg3 = vec![PathBuf::from("AutoSave.lsv")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_bg3), "larian");

        let sample_kcd = vec![PathBuf::from("save1.whs")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_kcd), "cryengine");

        let sample_terraria = vec![PathBuf::from("Player1.plr")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_terraria), "monogame");

        let sample_mc = vec![PathBuf::from("level.dat")];
        assert_eq!(detect_engine(Path::new("dummy"), &sample_mc), "minecraft");

        let ue4_path: PathBuf = ["AppData", "Local", "Game", "Saved", "Config", "WindowsNoEditor"].iter().collect();
        assert_eq!(detect_engine(&ue4_path, &[]), "unreal4");
        assert_eq!(detect_engine(Path::new("Documents/Ubisoft Game Launcher/savegames"), &[]), "ubisoft");
        assert_eq!(detect_engine(Path::new("Documents/My Games/Capcom/Resident Evil 4"), &[]), "capcom");
        assert_eq!(detect_engine(Path::new("Documents/Rockstar Games/GTAV"), &[]), "rockstar");
        assert_eq!(detect_engine(Path::new("Documents/Electronic Arts/Mass Effect"), &[]), "frostbite");
        assert_eq!(detect_engine(Path::new("Documents/The Witcher 3/gamesaves"), &[]), "redengine");
        assert_eq!(detect_engine(Path::new("Documents/Marvel's Spider-Man Remastered"), &[]), "insomniac");
        assert_eq!(detect_engine(Path::new("Documents/KoeiTecmo/FAIRY TAIL 2"), &[]), "koeitecmo");

        let ue5_hdr = [b"GVAS".as_slice(), &3u32.to_le_bytes(), &522u32.to_le_bytes(), &5u16.to_le_bytes()].concat();
        assert_eq!(detect_engine_from_magic(&ue5_hdr, "sav", "slot0.sav"), Some("unreal5"));
        let ue4_hdr = [b"GVAS".as_slice(), &2u32.to_le_bytes(), &518u32.to_le_bytes(), &4u16.to_le_bytes()].concat();
        assert_eq!(detect_engine_from_magic(&ue4_hdr, "sav", "slot0.sav"), Some("unreal4"));
    }

    #[test]
    fn test_pas_de_doublon_jeux_connus_meme_dossier() {
        let Some(doc) = dirs::document_dir() else { return };
        let rel_name = format!("savevault_test_dedup_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());
        let game_dir = doc.join(&rel_name);
        fs::create_dir_all(&game_dir).unwrap();
        fs::write(game_dir.join("save.dat"), b"savedata").unwrap();

        let tpl = format!("{{Documents}}/{rel_name}");
        let db = vec![
            KnownGame {
                name: "Doki Doki Literature Club Plus".into(),
                paths: vec![tpl.clone()],
                steam_app_id: Some(1388880),
            },
            KnownGame {
                name: "Doki Doki Literature Club Plus!".into(),
                paths: vec![tpl],
                steam_app_id: Some(1388880),
            },
        ];

        let roots = vec![];
        let games = build(&db, &[], &roots);
        assert_eq!(games.len(), 1, "Un seul jeu doit être détecté même si la base connue a deux entrées pour le même dossier");
        assert_eq!(games[0].name, "Doki Doki Literature Club Plus");
        assert_eq!(games[0].steam_app_id, Some(1388880));

        let _ = fs::remove_dir_all(&game_dir);
    }

    #[test]
    fn test_renpy_heuristique_dossiers_individuels() {
        let tmp = std::env::temp_dir().join(format!("savevault_test_renpy_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()));
        let renpy_root = tmp.join("AppData").join("Roaming");
        let g1 = renpy_root.join("RenPy").join("Agency-1643047951");
        let g2 = renpy_root.join("RenPy").join("FreshWomen-1593632962");
        let persistent = renpy_root.join("RenPy").join("persistent");

        fs::create_dir_all(&g1).unwrap();
        fs::write(g1.join("1-1-LT1.save"), b"renpy_save_data").unwrap();

        fs::create_dir_all(&g2).unwrap();
        fs::write(g2.join("1-1-LT1.save"), b"renpy_save_data").unwrap();

        fs::create_dir_all(&persistent).unwrap();
        fs::write(persistent.join("persistent.txt"), b"no_save").unwrap();

        let roots = vec![Root {
            path: renpy_root,
            label: "AppData Roaming",
            max_depth: 4,
            strict: true,
            weak_ok: false,
            publishers: false,
        }];

        let games = build(&[], &[], &roots);
        assert_eq!(games.len(), 2, "Chaque jeu Ren'Py doit avoir sa propre carte et persistent ne doit pas être inclus");
        let names: Vec<&str> = games.iter().map(|g| g.name.as_str()).collect();
        assert!(names.contains(&"Agency-1643047951"));
        assert!(names.contains(&"FreshWomen-1593632962"));
        for g in &games {
            assert_eq!(g.engine, "renpy");
            assert_eq!(g.source, "heuristic");
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_expand_tokens_programdata() {
        let p = expand_all("{ProgramData}/TestGame");
        if std::env::var_os("ProgramData").is_some() || Path::new(r"C:\ProgramData").is_dir() {
            assert!(!p.is_empty());
            assert!(p[0].to_string_lossy().contains("ProgramData"));
        }
    }

    #[test]
    fn test_multi_paths_jeu_connu_revendique_tous_les_chemins() {
        let Some(doc) = dirs::document_dir() else { return };
        let rel1 = format!("savevault_test_mp1_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());
        let rel2 = format!("savevault_test_mp2_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis());
        let p1 = doc.join(&rel1);
        let p2 = doc.join(&rel2);
        fs::create_dir_all(&p1).unwrap();
        fs::create_dir_all(&p2).unwrap();
        fs::write(p1.join("save1.sav"), b"data1").unwrap();
        fs::write(p2.join("save2.sav"), b"data2").unwrap();

        let db = vec![
            KnownGame {
                name: "Mon Jeu Test".into(),
                paths: vec![format!("{{Documents}}/{rel1}"), format!("{{Documents}}/{rel2}")],
                steam_app_id: None,
            },
        ];

        let roots = vec![Root {
            path: doc.clone(),
            label: "Documents",
            max_depth: 3,
            strict: false,
            weak_ok: false,
            publishers: false,
        }];

        let games = build(&db, &[], &roots);
        let my_games: Vec<_> = games.iter().filter(|g| g.name == "Mon Jeu Test").collect();
        assert_eq!(my_games.len(), 1, "Le jeu connu ne doit apparaître qu'une seule fois même si ses deux chemins existent");

        let _ = fs::remove_dir_all(&p1);
        let _ = fs::remove_dir_all(&p2);
    }

    #[test]
    fn test_the_wind_road_unique() {
        let games = super::scan(&[]).unwrap();
        let wr: Vec<_> = games.iter().filter(|g| g.name.contains("The Wind Road")).collect();
        if !wr.is_empty() {
            assert_eq!(wr.len(), 1, "The Wind Road ne doit apparaître qu'une seule fois");
            assert!(wr[0].save_path.contains("AppData") && wr[0].save_path.contains("LocalLow"),
                "The Wind Road doit pointer sur sa vraie sauvegarde dans LocalLow: {}", wr[0].save_path);
        }
    }

    #[test]
    fn test_known_games_coverage() {
        let db = PARSED_KNOWN_DB.get_or_init(|| serde_json::from_str(KNOWN_DB).unwrap_or_default());
        assert!(db.len() >= 40_000, "La base des jeux connus doit contenir plus de 40 000 jeux (actuellement {})", db.len());
        assert!(db.iter().any(|g| g.name == "Spider-Man: Web of Shadows"), "Spider-Man: Web of Shadows doit être présent");
        assert!(db.iter().any(|g| g.name == "Troublemaker"), "Troublemaker doit être présent");
        assert!(db.iter().any(|g| g.name == "Rotatex"), "Rotatex doit être présent");
        assert!(db.iter().any(|g| g.name == "Cube Runner"), "Cube Runner doit être présent");
        assert!(db.iter().any(|g| g.name.contains("Tale of Immortal")), "Tale of Immortal doit être présent");
        assert!(db.iter().any(|g| g.name.contains("Bloody Spell")), "Bloody Spell doit être présent");
        assert!(!db.iter().any(|g| g.name == "Lotus Lantern: Rescue Mother"), "Lotus Lantern: Rescue Mother ne doit pas être présent");
    }

    #[test]
    fn test_user_requested_games() {
        let games = super::scan(&[]).unwrap();
        // Rotatex
        let rotatex: Vec<_> = games.iter().filter(|g| g.name.to_lowercase().contains("rotatex")).collect();
        if !rotatex.is_empty() {
            assert_eq!(rotatex[0].steam_app_id, Some(1069270));
            assert!(rotatex[0].save_path.to_lowercase().contains("rotatex"));
        }

        // Cube Runner
        let cube_runner: Vec<_> = games.iter().filter(|g| g.name.to_lowercase() == "cube runner").collect();
        if !cube_runner.is_empty() {
            assert_eq!(cube_runner[0].steam_app_id, Some(567280));
            assert!(cube_runner[0].save_path.to_lowercase().contains("cube runner"));
        }

        // Tale of Immortal
        let toi: Vec<_> = games.iter().filter(|g| g.name.contains("Tale of Immortal") || g.name.contains("鬼谷八荒")).collect();
        if !toi.is_empty() {
            assert_eq!(toi[0].steam_app_id, Some(1468810));
        }

        // Botanicula
        let botanicula: Vec<_> = games.iter().filter(|g| g.name.to_lowercase() == "botanicula").collect();
        assert!(!botanicula.is_empty(), "Botanicula doit être détecté");
        assert_eq!(botanicula[0].steam_app_id, Some(207690));
        assert!(botanicula[0].save_path.to_lowercase().contains("botanicula"), "Botanicula doit pointer sur son dossier de sauvegarde: {}", botanicula[0].save_path);

        // Lotus Lantern / ChenXiang must NEVER be detected
        let lotus: Vec<_> = games.iter().filter(|g| g.name.to_lowercase().contains("lotus lantern") || g.save_path.to_lowercase().contains("chenxiang")).collect();
        assert!(lotus.is_empty(), "Lotus Lantern ou ChenXiang ne doit jamais être détecté");
    }

    #[test]
    fn upgun_appid_et_detection_manifeste_steam() {
        let db = PARSED_KNOWN_DB.get_or_init(|| serde_json::from_str(KNOWN_DB).unwrap_or_default());
        assert_eq!(find_known_steam_app_id(db, "UpGun"), Some(1575870));

        let mut steam_names = HashSet::new();
        steam_names.insert("upgun".to_string());
        let steam_ids = HashSet::new();
        let steam_index = (steam_names, steam_ids);
        let p: PathBuf = ["Users", "demo", "AppData", "Local", "UpGun", "Saved", "SaveGames"].iter().collect();
        assert_eq!(
            detect_launcher_full(&p, "UpGun", Some(1575870), None, None, Some(&steam_index), None),
            "steam"
        );
        // Sans manifeste local ni chemin Steam, reste "other" (jamais déduit du seul steamAppId)
        assert_eq!(
            detect_launcher_full(&p, "UpGun", Some(1575870), None, None, None, None),
            "other"
        );
    }

    #[test]
    fn unreal_saved_savegames_detecte_meme_avec_dat_ou_slot() {
        let base = std::env::temp_dir().join(format!("sv_ue_detect_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let ue_saves = base.join("Local").join("MyUnrealGame").join("Saved").join("SaveGames");
        let random_dat = base.join("Local").join("NotAGame").join("data.dat");
        fs::create_dir_all(ue_saves.join("Slot1")).unwrap();
        fs::write(ue_saves.join("Slot1").join("profile.dat"), b"unreal").unwrap();
        fs::create_dir_all(random_dat.parent().unwrap()).unwrap();
        fs::write(&random_dat, b"cache").unwrap();

        let root = Root {
            path: base.join("Local"),
            label: "AppData Local",
            max_depth: 4,
            strict: true,
            weak_ok: false,
            publishers: false,
        };
        let found = detect_in_root(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "MyUnrealGame");
        let _ = fs::remove_dir_all(&base);
    }
}
