//! Éditeur : ouvre un fichier, retire les couches (gzip/base64/…), détecte JSON / INI / binaire,
//! applique les modifications puis re-encode à l'identique. Chaque format est isolé dans `Parsed`.

use crate::backup;
use crate::codec::{self, Layer};
use crate::error::{msg, AppError, Result};
use crate::games::{EDITABLE_EXT, NOT_SAVE_EXT};
use ini::{Ini, ParseOption};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::{fs, time::UNIX_EPOCH};
use walkdir::WalkDir;

pub const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FIELDS: usize = 60_000;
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

#[derive(Clone, Serialize)]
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
    /// "json" | "ini" | "gvas" | "nrbf" | "sol" | "renpy" | "reg" | "binary"
    pub format: String,
    /// Couches retirées, dans l'ordre (ex. ["gzip", "base64"]).
    pub layers: Vec<String>,
    pub fields: Vec<Field>,
    pub truncated: bool,
    /// Vrai si une partie du fichier n'a pas pu être lue (structure inconnue) : l'éditeur ne voit pas tout.
    pub partial: bool,
    pub size_bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_decrypt: Option<crate::crypto::AutoDecryptInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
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

/// Dossiers autorisés en plus du dossier personnel : on déplace souvent Documents / OneDrive
/// sur un autre disque, et « Documents publics » n'est pas dans le dossier de l'utilisateur.
static KNOWN_ROOTS_CACHE: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();

fn known_roots() -> &'static Vec<PathBuf> {
    KNOWN_ROOTS_CACHE.get_or_init(|| {
        [
            home(),
            dirs::document_dir(),
            dirs::data_dir(),
            dirs::data_local_dir(),
            dirs::public_dir(),
            dirs::desktop_dir(),
            std::env::var_os("ProgramData").map(PathBuf::from),
        ]
        .into_iter()
        .flatten()
        .filter_map(|p| p.canonicalize().ok())
        .collect()
    })
}

/// Chemins autorisés par l'utilisateur pendant la session : dossiers de jeux ajoutés à la main
/// et fichiers choisis dans une boîte de dialogue native.
static USER_ROOTS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Mémorise un chemin que l'utilisateur vient de choisir lui-même. Les emplacements système restent refusés.
pub fn allow_path(path: &str) -> Result<()> {
    let raw = Path::new(path);
    // Une destination « Enregistrer sous » n'existe pas encore : on autorise son dossier.
    let target = if raw.exists() { raw } else { raw.parent().ok_or_else(|| AppError::Msg("Chemin introuvable.".into()))? };
    let p = target.canonicalize().map_err(|_| AppError::Msg("Chemin introuvable.".into()))?;
    if is_system_path(&p) {
        return msg("Ce chemin appartient au système : il ne peut pas être édité.");
    }
    if let Ok(mut roots) = USER_ROOTS.lock() {
        if !roots.contains(&p) && roots.len() < 500 {
            roots.push(p);
        }
    }
    Ok(())
}

pub(crate) fn is_system_path(p: &Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    let s = s.trim_start_matches("//?/");
    // Dossiers de Windows / programmes / système Unix : jamais une sauvegarde de joueur.
    ["/windows/", "/program files/", "/program files (x86)/", "/system32/"].iter().any(|m| s.contains(m))
        || ["/etc/", "/usr/", "/bin/", "/sbin/", "/boot/", "/proc/", "/sys/", "/dev/"].iter().any(|m| s.starts_with(m))
}

fn is_allowed(p: &Path) -> bool {
    if is_system_path(p) {
        return false;
    }
    if known_roots().iter().any(|r| p.starts_with(r)) {
        return true;
    }
    USER_ROOTS.lock().map_or(false, |roots| roots.iter().any(|r| p.starts_with(r)))
}

/// Le fichier doit exister, être de taille raisonnable et se trouver dans un emplacement autorisé.
pub fn checked(path: &str) -> Result<PathBuf> {
    let p = Path::new(path)
        .canonicalize()
        .map_err(|_| AppError::Msg("Fichier introuvable.".into()))?;
    if !is_allowed(&p) {
        return msg("Ce fichier est dans un emplacement non autorisé (hors de vos dossiers personnels).");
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

/// Lit les octets bruts d'un fichier autorisé en gérant les erreurs Windows EFS / verrous.
fn read_raw_checked(path: &str) -> Result<(PathBuf, Vec<u8>)> {
    let p = checked(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_ENCRYPTED: u32 = 0x4000;
        if let Ok(md) = fs::metadata(&p) {
            if (md.file_attributes() & FILE_ATTRIBUTE_ENCRYPTED) != 0 {
                // Vérifie si l'utilisateur courant détient déjà la clé EFS avant de rejeter.
                if let Err(e) = fs::read(&p) {
                    return crate::error::coded(
                        "EFS_LOCKED",
                        format!("Fichier protégé par chiffrement matériel Windows EFS : {e}"),
                    );
                }
            }
        }
    }
    let meta = fs::metadata(&p)?;
    if meta.len() > MAX_BYTES {
        return msg(format!("Fichier trop volumineux ({} Mo, max 128 Mo).", meta.len() / (1024 * 1024)));
    }
    let raw = match fs::read(&p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && crate::wgs::is_wgs_path(&p) => {
            return crate::error::coded(
                "EFS_LOCKED",
                "Ce fichier Xbox PC / Microsoft Store est chiffré ou verrouillé par Windows (EFS / GamingServices). Fermez le jeu ou vérifiez vos droits d'accès.",
            );
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return crate::error::coded(
                "PERMISSION_DENIED",
                "Accès refusé au fichier de sauvegarde (fermez le jeu ou vérifiez EFS/antivirus).",
            );
        }
        Err(e) => return Err(e.into()),
    };
    Ok((p, raw))
}

pub fn load(path: &str) -> Result<Loaded> {
    let (p, raw) = read_raw_checked(path)?;
    let (layers, inner) = codec::unwrap_with_opts(&raw, Some(&p), None, None)?;
    Ok(Loaded { path: p, layers, inner })
}

#[allow(dead_code)]
pub fn load_with_opts(path: &str, password: Option<&str>, zip_entry: Option<&str>) -> Result<Loaded> {
    let (p, raw) = read_raw_checked(path)?;
    let (layers, inner) = codec::unwrap_with_opts(&raw, Some(&p), password, zip_entry)?;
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
            if !is_allowed(&parent) {
                return msg("La destination doit se trouver dans vos dossiers personnels.");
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

/// Reconnaît, d'après les premiers octets, un contenu que l'éditeur sait lire.
/// Sert pour les fichiers dont l'extension est inhabituelle (`.slot`, `.dta`) ou absente.
pub fn sniff(head: &[u8]) -> bool {
    if head.len() < 4 {
        return false;
    }
    let text = head.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(head);
    let trimmed = text
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map_or(&[][..], |i| &text[i..]);
    let first = trimmed.first().copied();
    crate::nrbf::is_nrbf(head)
        || crate::gvas::is_gvas(head)
        || crate::sol::is_sol(head)
        || crate::sqlite::is_sqlite(head)
        || head.starts_with(b"1TAD")
        || head.starts_with(b"FO4_SAVEGAME")
        || head.starts_with(b"FO3SAVEGAME")
        || head.starts_with(b"TESV_SAVEGAME")
        || head.starts_with(b"FALLOUT SAVE FILE")
        || head.starts_with(b"BND4")
        || head.starts_with(b"SNFHFZLC")
        || head.starts_with(b"NXZS")
        || head.starts_with(b"CSAV")
        || head.starts_with(b"1b8bg-/%ePe]P[-/921CG")
        || crate::esf::is_esf(head)
        || crate::reengine::is_reengine_dsss(head)
        || crate::northlight::is_northlight(head)
        || crate::gtasa_de::is_gtasa_de(head)
        || crate::nbt::is_nbt(head)
        || (head.len() >= 6 && head[4] == 0x78 && matches!(head[5], 0x01 | 0x5e | 0x9c | 0xda))
        || head.starts_with(&[0x28, 0xB5, 0x2F, 0xFD])
        || head.starts_with(&[0x04, 0x22, 0x4D, 0x18])
        || (head.len() >= 16 && head.iter().all(|b| b.is_ascii_hexdigit()))
        || (head.len() >= 12 && &head[8..11] == b"PlZ")
        || head.starts_with(&[0x1f, 0x8b])
        || head.starts_with(&[0xFF, 0xFE])
        || head.starts_with(&[0xFE, 0xFF])
        || text.starts_with(b"Binary")
        || text.starts_with(b"||")
        || text.starts_with(b"Windows Registry Editor")
        || trimmed.starts_with(b"<?xml")
        || matches!(first, Some(b'{') | Some(b'['))
}

fn sniff_file(path: &Path) -> bool {
    use std::io::Read;
    let mut buf = [0u8; 64];
    fs::File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .map_or(false, |n| sniff(&buf[..n]))
}

pub fn list_editable_files(save_path: &str) -> Result<Vec<EditableFile>> {
    let root = Path::new(save_path);
    if !root.is_dir() {
        return msg("Dossier de sauvegarde introuvable.");
    }
    let wgs_map = if crate::wgs::is_wgs_path(root) {
        crate::wgs::index_wgs_blobs(root)
    } else {
        HashMap::new()
    };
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
        let fname = e.file_name().to_string_lossy();
        // Nos propres fichiers temporaires et copies de sécurité ne sont jamais proposés.
        if ext.starts_with("savevault") || fname.contains(".savevault") {
            continue;
        }
        // Les fichiers index Xbox WGS (containers.index, container.1) ne sont pas des sauvegardes modifiables.
        if fname.eq_ignore_ascii_case("containers.index") || fname.to_ascii_lowercase().starts_with("container.") {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if md.len() > MAX_BYTES || md.len() == 0 {
            continue;
        }
        let is_wgs_blob = ext.is_empty() && (crate::wgs::is_wgs_blob_name(&fname) || wgs_map.contains_key(e.path()));
        let is_rdr2_save = ext.is_empty()
            && fname.starts_with("SRDR")
            && fname.len() > 4
            && fname[4..].chars().all(|c| c.is_ascii_digit());
        let is_png_save = ext == "png"
            && md.len() <= (16 * 1024 * 1024)
            && fs::read(e.path())
                .map(|b| {
                    crate::decoders::square_sega_atlus::ff16::looks(&b)
                        || crate::decoders::square_sega_atlus::khpng::looks(&b)
                        || crate::decoders::common::png_find(&b, &[*b"gbAs"]).is_some()
                })
                .unwrap_or(false);
        let catalog_hit = !NOT_SAVE_EXT.contains(&ext.as_str())
            && use_engine::games::catalog_file_matches(&fname);
        let known = EDITABLE_EXT.contains(&ext.as_str())
            || is_wgs_blob
            || is_rdr2_save
            || is_png_save
            || catalog_hit;
        let extensionless_binary = ext.is_empty()
            && !fname.starts_with('.')
            && !fname.eq_ignore_ascii_case("thumbs.db")
            && !fname.eq_ignore_ascii_case("desktop.ini")
            && fs::File::open(e.path())
                .and_then(|mut f| {
                    use std::io::Read;
                    let mut b = [0u8; 64];
                    let n = f.read(&mut b)?;
                    Ok(n >= 4 && (sniff(&b[..n]) || b[..n].iter().any(|&x| x == 0 || x >= 0x80 || (x < 0x20 && !matches!(x, b'\r' | b'\n' | b'\t')))))
                })
                .unwrap_or(false);
        if !known && !extensionless_binary && (NOT_SAVE_EXT.contains(&ext.as_str()) || !sniff_file(e.path())) {
            continue;
        }
        let rel_raw = e
            .path()
            .strip_prefix(root)
            .unwrap_or(e.path())
            .to_string_lossy()
            .replace('\\', "/");
        let relative = match wgs_map.get(e.path()) {
            Some(friendly) => format!("{friendly} ({})", &fname[..fname.len().min(8)]),
            None => rel_raw,
        };
        out.push(EditableFile {
            path: e.path().to_string_lossy().into_owned(),
            relative,
            format: if is_wgs_blob && ext.is_empty() { "wgs".into() } else { ext },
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
    Gvas(Vec<crate::gvas::GvasProperty>, crate::gvas::GvasMeta),
    Nrbf(crate::nrbf::NrbfDoc),
    Sol(Vec<crate::sol::SolProperty>),
    /// Fichier multi-lignes Unity : chaque ligne est un blob NRBF préfixé « Binary » ou « || ».
    /// Stocke : (index_ligne, préfixe, octets_décodés, propriétés).
    MultiNrbf(Vec<MultiNrbfBlob>),
    Renpy(crate::renpy::RenpySave),
    Reg(crate::reg::RegDoc),
    Xml(String),
    Dat1(crate::dat1::Dat1Doc),
    MsgPack(Value),
    Bethesda(crate::bethesda::BethesdaDoc),
    Bnd4(crate::bnd4::Bnd4Doc),
    Nbt(crate::nbt::NbtDoc),
    RedEngine(crate::redengine::RedEngineDoc),
    Aot2(crate::koei_aot2::Aot2Doc),
    Esf(crate::esf::EsfDoc),
    ReEngine(crate::reengine::ReEngineDoc),
    Ree {
        start: usize,
        base: usize,
        hidden: bool,
        fields: Vec<Field>,
        truncated: bool,
    },
    Northlight(crate::northlight::NorthlightDoc),
    GtaSaDe(crate::gtasa_de::GtaSaDeDoc),
    Sqlite,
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
    if crate::sqlite::is_sqlite(inner) {
        return Parsed::Sqlite;
    }
    // Fallout 1/2/3/NV/4 & Skyrim (.fos / .ess / SAVE.DAT)
    if crate::bethesda::is_bethesda(inner) {
        if let Some(doc) = crate::bethesda::parse_bethesda(inner) {
            return Parsed::Bethesda(doc);
        }
    }
    // Total War ESF (Napoleon, Empire, Shogun 2)
    if crate::esf::is_esf(inner) {
        if let Some(doc) = crate::esf::parse_esf(inner) {
            return Parsed::Esf(doc);
        }
    }
    // Capcom RE Engine déchiffré en clair (DSSS Autostrong / plain DSSS sans somme finale)
    if crate::decoders::re_engine::autostrong::is_plain(inner) {
        if let Ok((fields, truncated)) = crate::decoders::re_engine::ree::parse_ree_fields(inner, 0x20, 0, false) {
            return Parsed::Ree {
                start: 0x20,
                base: 0,
                hidden: false,
                fields,
                truncated,
            };
        }
    }
    if crate::decoders::re_engine::ree::is_plain_dsss(inner) {
        if let Ok((fields, truncated)) = crate::decoders::re_engine::ree::parse_ree_fields(
            inner,
            crate::decoders::re_engine::ree::PLAIN_DSSS_HEADER,
            0,
            false,
        ) {
            return Parsed::Ree {
                start: crate::decoders::re_engine::ree::PLAIN_DSSS_HEADER,
                base: 0,
                hidden: false,
                fields,
                truncated,
            };
        }
    }
    // Capcom RE Engine (DSSS — Resident Evil 2/3/7/Village)
    if crate::reengine::is_reengine_dsss(inner) {
        if let Some(doc) = crate::reengine::parse_reengine(inner) {
            return Parsed::ReEngine(doc);
        }
    }
    // Remedy Northlight Engine (.chunk — Control)
    if crate::northlight::is_northlight(inner) {
        if let Some(doc) = crate::northlight::parse_northlight(inner) {
            return Parsed::Northlight(doc);
        }
    }
    // GTA: San Andreas Definitive Edition (GTASAsf*.sav)
    if crate::gtasa_de::is_gtasa_de(inner) {
        if let Some(doc) = crate::gtasa_de::parse_gtasa_de(inner) {
            return Parsed::GtaSaDe(doc);
        }
    }
    // FromSoftware BND4 (Elden Ring, Dark Souls, Sekiro, Armored Core 6)
    if crate::bnd4::is_bnd4(inner) {
        if let Some(doc) = crate::bnd4::parse_bnd4(inner) {
            return Parsed::Bnd4(doc);
        }
    }
    // CD Projekt REDengine (The Witcher 3, Cyberpunk 2077)
    if crate::redengine::is_redengine(inner) {
        if let Some(doc) = crate::redengine::parse_redengine(inner) {
            return Parsed::RedEngine(doc);
        }
    }
    // Minecraft / NBT (Named Binary Tag)
    if crate::nbt::is_nbt(inner) {
        if let Some(doc) = crate::nbt::parse_nbt(inner) {
            return Parsed::Nbt(doc);
        }
    }
    // Insomniac DAT1 / 1TAD (Spider-Man Remastered, Miles Morales, Ratchet & Clank)
    if crate::dat1::is_dat1(inner) {
        if let Some(doc) = crate::dat1::parse_dat1(inner) {
            return Parsed::Dat1(doc);
        }
    }
    // Koei Tecmo Attack on Titan 2 (corps déchiffré par LCG + sum16)
    if crate::koei_aot2::is_aot2(inner) {
        if let Some(doc) = crate::koei_aot2::parse_aot2(inner) {
            return Parsed::Aot2(doc);
        }
    }
    // .NET BinaryFormatter (NRBF - Unity / Yes, Your Grace)
    if crate::nrbf::is_nrbf(inner) {
        if let Some(doc) = crate::nrbf::parse_nrbf(inner) {
            return Parsed::Nrbf(doc);
        }
    }
    // Unreal Engine GVAS (.sav)
    if crate::gvas::is_gvas(inner) {
        if let Some((props, meta)) = crate::gvas::parse_gvas(inner) {
            return Parsed::Gvas(props, meta);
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
        if crate::xml::is_xml(inner) {
            return Parsed::Xml(text.to_string());
        }
        if let Ok(ini) = Ini::load_from_str_opt(text, ini_opts()) {
            if ini.iter().any(|(_, props)| props.iter().next().is_some()) {
                return Parsed::Ini(ini);
            }
        }
    }
    if crate::msgpack::is_msgpack(inner) {
        if let Some(v) = crate::msgpack::parse_msgpack(inner) {
            return Parsed::MsgPack(v);
        }
    }
    if crate::decoders::re_engine::ree::looks(inner) {
        if let Ok((fields, truncated)) = crate::decoders::re_engine::ree::parse_ree_fields(inner, 0, 8, true) {
            return Parsed::Ree {
                start: 0,
                base: 8,
                hidden: true,
                fields,
                truncated,
            };
        }
        if let Ok((fields, truncated)) = crate::decoders::re_engine::ree::parse_ree_fields(inner, 0, 0, true) {
            return Parsed::Ree {
                start: 0,
                base: 0,
                hidden: true,
                fields,
                truncated,
            };
        }
    }
    Parsed::Binary
}

/// Essaie de décoder un fichier multi-blobs Unity où les blobs NRBF sont
/// préfixés par « Binary » ou séparés par « || » (sur plusieurs lignes ou sur une seule ligne).
/// Retourne None si ce n'est pas ce format.
fn try_parse_multi_nrbf(text: &str) -> Option<Vec<MultiNrbfBlob>> {
    use base64::{engine::general_purpose::STANDARD, Engine};

    let trimmed = text.trim();
    if !trimmed.starts_with("Binary") && !trimmed.starts_with("||") && !trimmed.contains("||") {
        return None;
    }

    let has_newlines = text.contains('\n');
    let mut blobs = Vec::new();

    if has_newlines {
        let lines: Vec<&str> = text.lines().collect();
        let unity_like = lines.iter().filter(|l| {
            let l = l.trim();
            l.starts_with("Binary") || l.starts_with("||")
        }).count();
        if unity_like >= 2 {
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
                    Err(_) => {
                        let missing_pad = match b64_part.len() % 4 {
                            2 => "==",
                            3 => "=",
                            _ => "",
                        };
                        if !missing_pad.is_empty() {
                            match STANDARD.decode(format!("{b64_part}{missing_pad}")) {
                                Ok(d) => d,
                                Err(_) => continue,
                            }
                        } else {
                            continue;
                        }
                    }
                };

                if crate::nrbf::is_nrbf(&decoded) {
                    let props = crate::nrbf::parse_nrbf(&decoded).map(|d| d.props).unwrap_or_default();
                    blobs.push(MultiNrbfBlob {
                        line_idx: idx,
                        prefix,
                        raw: decoded,
                        props,
                    });
                }
            }
        }
    }

    // Si pas de blobs trouvés via les lignes, tester le découpage par « || » sur une seule ligne (ex: Yes, Your Grace)
    if blobs.is_empty() && trimmed.contains("||") {
        let parts: Vec<&str> = trimmed.split("||").collect();
        if parts.len() >= 2 {
            for (idx, part) in parts.iter().enumerate() {
                let p = part.trim();
                if p.is_empty() {
                    continue;
                }
                let (prefix, b64_part) = if idx == 0 {
                    if let Some(rest) = p.strip_prefix("Binary") {
                        ("Binary".to_string(), rest.trim())
                    } else if let Some(rest) = p.strip_prefix("||") {
                        ("||".to_string(), rest.trim())
                    } else {
                        ("".to_string(), p)
                    }
                } else {
                    ("||".to_string(), p)
                };

                let decoded = match STANDARD.decode(b64_part) {
                    Ok(d) => d,
                    Err(_) => {
                        let missing_pad = match b64_part.len() % 4 {
                            2 => "==",
                            3 => "=",
                            _ => "",
                        };
                        if !missing_pad.is_empty() {
                            match STANDARD.decode(format!("{b64_part}{missing_pad}")) {
                                Ok(d) => d,
                                Err(_) => continue,
                            }
                        } else {
                            continue;
                        }
                    }
                };

                if crate::nrbf::is_nrbf(&decoded) {
                    let props = crate::nrbf::parse_nrbf(&decoded).map(|d| d.props).unwrap_or_default();
                    blobs.push(MultiNrbfBlob {
                        line_idx: idx,
                        prefix,
                        raw: decoded,
                        props,
                    });
                }
            }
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
        Parsed::Gvas(props, _) => {
            fields = crate::gvas::gvas_to_fields(props);
        }
        Parsed::Nrbf(doc) => {
            fields = crate::nrbf::nrbf_to_fields(&doc.props);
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
                    let mut path = vec![section.clone()];
                    path.extend(p.path.iter().cloned());
                    fields.push(Field {
                        path,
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
        Parsed::Xml(text) => {
            fields = crate::xml::fields_from_xml(text);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Dat1(doc) => {
            fields = crate::dat1::dat1_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::MsgPack(v) => {
            let mut path = Vec::new();
            flatten(v, &mut path, &mut fields, &mut truncated);
        }
        Parsed::Bethesda(doc) => {
            fields = crate::bethesda::bethesda_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Bnd4(doc) => {
            fields = crate::bnd4::bnd4_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::RedEngine(doc) => {
            fields = crate::redengine::redengine_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Nbt(doc) => {
            fields = crate::nbt::nbt_to_fields(doc, MAX_FIELDS + 1);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Aot2(doc) => {
            fields = crate::koei_aot2::aot2_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Esf(doc) => {
            fields = crate::esf::esf_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::ReEngine(doc) => {
            fields = crate::reengine::reengine_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Ree {
            fields: ree_fields,
            truncated: ree_trunc,
            ..
        } => {
            fields = ree_fields.clone();
            truncated = *ree_trunc;
        }
        Parsed::Northlight(doc) => {
            fields = crate::northlight::northlight_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::GtaSaDe(doc) => {
            fields = crate::gtasa_de::gtasa_de_to_fields(doc);
            if fields.len() > MAX_FIELDS {
                fields.truncate(MAX_FIELDS);
                truncated = true;
            }
        }
        Parsed::Sqlite | Parsed::Binary => {}
    }
    (fields, truncated)
}

fn format_name(parsed: &Parsed) -> &'static str {
    match parsed {
        Parsed::Json(_) => "json",
        Parsed::Ini(_) => "ini",
        Parsed::Gvas(..) => "gvas",
        Parsed::Nrbf(_) | Parsed::MultiNrbf(_) => "nrbf",
        Parsed::Sol(_) => "sol",
        Parsed::Renpy(_) => "renpy",
        Parsed::Reg(_) => "reg",
        Parsed::Xml(_) => "xml",
        Parsed::Dat1(_) => "dat1",
        Parsed::MsgPack(_) => "msgpack",
        Parsed::Bethesda(_) => "bethesda",
        Parsed::Bnd4(_) => "bnd4",
        Parsed::Nbt(_) => "nbt",
        Parsed::RedEngine(_) => "redengine",
        Parsed::Aot2(_) => "aot2",
        Parsed::Esf(_) => "esf",
        Parsed::ReEngine(_) | Parsed::Ree { .. } => "reengine",
        Parsed::Northlight(_) => "northlight",
        Parsed::GtaSaDe(_) => "gtasa_de",
        Parsed::Sqlite => "sqlite",
        Parsed::Binary => "binary",
    }
}

fn is_partial(parsed: &Parsed) -> bool {
    match parsed {
        Parsed::Gvas(_, meta) => meta.partial,
        Parsed::Nrbf(doc) => doc.partial,
        Parsed::ReEngine(doc) => doc.partial,
        Parsed::Ree { truncated, .. } => *truncated,
        _ => false,
    }
}

pub(crate) fn document(layers: &[Layer], inner: &[u8]) -> SaveDocument {
    let parsed = parse(inner);
    let (fields, truncated) = fields_of(&parsed);
    SaveDocument {
        format: format_name(&parsed).into(),
        layers: layers.iter().map(|x| x.label()).collect(),
        fields,
        truncated,
        partial: is_partial(&parsed),
        size_bytes: inner.len(),
        raw_text: codec::text_of(inner).map(|t| t.to_string()),
        auto_decrypt: None,
        note: None,
    }
}

fn flatten_tree_doc_walk(
    v: &Value,
    ptr: &str,
    editable: &HashMap<String, usize>,
    path: &mut Vec<String>,
    out: &mut Vec<Field>,
    truncated: &mut bool,
) {
    if *truncated {
        return;
    }
    match v {
        Value::Object(m) => {
            for (k, child) in m {
                path.push(k.clone());
                let cptr = format!("{ptr}/{}", use_engine::json_view::pointer_escape(k));
                flatten_tree_doc_walk(child, &cptr, editable, path, out, truncated);
                path.pop();
                if *truncated {
                    return;
                }
            }
        }
        Value::Array(arr) => {
            for (i, child) in arr.iter().enumerate() {
                path.push(i.to_string());
                let cptr = format!("{ptr}/{i}");
                flatten_tree_doc_walk(child, &cptr, editable, path, out, truncated);
                path.pop();
                if *truncated {
                    return;
                }
            }
        }
        leaf => {
            if !editable.is_empty() && !editable.contains_key(ptr) {
                return;
            }
            if out.len() >= MAX_FIELDS {
                *truncated = true;
                return;
            }
            let kind = match leaf {
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Bool(_) => "boolean",
                _ => "null",
            };
            out.push(Field {
                path: path.clone(),
                kind: kind.into(),
                value: leaf.clone(),
            });
        }
    }
}

fn spec_field_plan_for_value(kind_name: &str, view: &Value) -> Vec<(Field, String)> {
    let Some(idx) = use_engine::simple::detect(kind_name, view) else {
        return Vec::new();
    };
    let sv = use_engine::simple::extract_spec_view(idx, view);
    let mut out = Vec::new();
    let mut used_paths: std::collections::HashSet<Vec<String>> = std::collections::HashSet::new();
    for sec in sv.sections {
        for f in sec.fields {
            let Some(leaf) = view.pointer(&f.pointer) else {
                continue;
            };
            let kind = match leaf {
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Bool(_) => "boolean",
                _ => "null",
            };
            let mut path = vec![sec.title.clone(), f.label.clone()];
            if used_paths.contains(&path) {
                let mut n = 2usize;
                loop {
                    let cand = vec![sec.title.clone(), format!("{} #{n}", f.label)];
                    if !used_paths.contains(&cand) {
                        path = cand;
                        break;
                    }
                    n += 1;
                }
            }
            used_paths.insert(path.clone());
            out.push((
                Field {
                    path,
                    kind: kind.into(),
                    value: leaf.clone(),
                },
                f.pointer,
            ));
        }
    }
    out
}

fn spec_field_plan(doc: &use_engine::tree::TreeDoc) -> Vec<(Field, String)> {
    spec_field_plan_for_value(&doc.kind_name, &doc.view)
}

fn merge_spec_and_raw_fields(
    curated: Vec<(Field, String)>,
    raw_fields: Vec<Field>,
) -> (Vec<Field>, bool) {
    let mut out = Vec::with_capacity(curated.len() + 64);
    let mut covered_ptrs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut used_paths: std::collections::HashSet<Vec<String>> = std::collections::HashSet::new();
    let mut truncated = false;
    for (f, ptr) in curated {
        if out.len() >= MAX_FIELDS {
            truncated = true;
            break;
        }
        covered_ptrs.insert(ptr);
        used_paths.insert(f.path.clone());
        out.push(f);
    }
    if !truncated {
        for f in raw_fields {
            let ptr = path_to_pointer(&f.path);
            if covered_ptrs.contains(&ptr) || used_paths.contains(&f.path) {
                continue;
            }
            if out.len() >= MAX_FIELDS {
                truncated = true;
                break;
            }
            out.push(f);
        }
    }
    (out, truncated)
}

fn flatten_tree_doc(doc: &use_engine::tree::TreeDoc) -> (Vec<Field>, bool) {
    let curated = spec_field_plan(doc);
    let mut raw_fields = Vec::new();
    let mut truncated = false;
    flatten_tree_doc_walk(&doc.view, "", &doc.editable, &mut Vec::new(), &mut raw_fields, &mut truncated);
    let (out, truncated2) = merge_spec_and_raw_fields(curated, raw_fields);
    (out, truncated || truncated2)
}

fn path_to_pointer(path: &[String]) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!(
            "/{}",
            path.iter()
                .map(|s| use_engine::json_view::pointer_escape(s))
                .collect::<Vec<_>>()
                .join("/")
        )
    }
}

fn is_generic_tree_kind(kind: &str) -> bool {
    matches!(
        kind,
        "JSON"
            | "XML"
            | "SQLite database"
            | "MessagePack"
            | "Lua table"
            | "RE Engine save"
            | ".NET BinaryFormatter stream"
    ) || kind.starts_with("Unreal Engine")
        || kind.starts_with("Unreal save")
        || kind.contains("memory card")
}

/// Indique si le résultat `use_engine` doit remplacer l'analyseur générique SaveVault.
fn prefer_use_engine(dec: &use_engine::formats::Decoded, native: &Parsed) -> bool {
    match &dec.content {
        use_engine::formats::Content::Tree(doc) => {
            let kind = doc.kind_name.as_str();
            let has_spec = use_engine::simple::detect(kind, &doc.view).is_some();
            if kind == "INI / config" {
                return false;
            }
            if kind == "SQLite database" && matches!(native, Parsed::Sqlite) {
                return has_spec;
            }
            if kind == "XML" && matches!(native, Parsed::Xml(_)) {
                return has_spec || doc.view.pointer("/Unlocks").is_some() || !doc.advanced.is_empty();
            }
            if matches!(native, Parsed::MultiNrbf(_)) && kind == ".NET BinaryFormatter stream" {
                return has_spec;
            }
            if matches!(native, Parsed::Gvas(..))
                && (kind.starts_with("Unreal Engine save")
                    || kind.starts_with("Unreal save")
                    || kind.starts_with("Palworld"))
            {
                return has_spec;
            }
            if matches!(native, Parsed::Json(_)) && dec.layers.is_empty() {
                return has_spec;
            }
            if matches!(native, Parsed::Reg(_)) {
                return false;
            }
            true
        }
        use_engine::formats::Content::Json { value, .. } => {
            use_engine::simple::detect("JSON", value).is_some()
                || (!dec.layers.is_empty() && matches!(native, Parsed::Binary))
        }
        use_engine::formats::Content::Text(_) | use_engine::formats::Content::Binary(_) => false,
    }
}

fn try_open_use_engine(path: Option<&Path>, raw: &[u8]) -> use_engine::formats::Decoded {
    use_engine::set_language("fr");
    use_engine::open_bytes(path, raw, None, None)
}

fn use_engine_to_save_doc(
    dec: &use_engine::formats::Decoded,
    raw_len: usize,
) -> Option<SaveDocument> {
    let layers: Vec<String> = dec.layers.iter().map(|l| l.name()).collect();
    match &dec.content {
        use_engine::formats::Content::Tree(doc) => {
            let (fields, truncated) = flatten_tree_doc(doc);
            let spec_info = use_engine::simple::detect(&doc.kind_name, &doc.view)
                .map(|idx| use_engine::simple::extract_spec_view(idx, &doc.view));
            let display_name = if is_generic_tree_kind(&doc.kind_name) {
                use_engine::simple::detect_game_name(&doc.kind_name, &doc.view)
                    .unwrap_or(doc.kind_name.as_str())
                    .to_string()
            } else {
                doc.kind_name.clone()
            };
            let note = dec
                .hint
                .clone()
                .or_else(|| doc.note.clone())
                .or_else(|| spec_info.map(|s| s.subtitle).filter(|s| !s.is_empty()));
            Some(SaveDocument {
                format: format!("game:{display_name}"),
                layers,
                fields,
                truncated,
                partial: false,
                size_bytes: raw_len,
                raw_text: None,
                auto_decrypt: None,
                note,
            })
        }
        use_engine::formats::Content::Json { value, .. } => {
            let curated = spec_field_plan_for_value("JSON", value);
            let mut raw_fields = Vec::new();
            let mut raw_truncated = false;
            flatten(value, &mut Vec::new(), &mut raw_fields, &mut raw_truncated);
            let (fields, merged_truncated) = merge_spec_and_raw_fields(curated, raw_fields);
            let truncated = raw_truncated || merged_truncated;
            let spec_info = use_engine::simple::detect("JSON", value)
                .map(|idx| use_engine::simple::extract_spec_view(idx, value));
            let detected_name = use_engine::simple::detect_game_name("JSON", value);
            let format = match detected_name {
                Some(name) => format!("game:{name}"),
                None => "json".into(),
            };
            let raw_text = if detected_name.is_none() {
                serde_json::to_string_pretty(value).ok()
            } else {
                None
            };
            let note = dec
                .hint
                .clone()
                .or_else(|| spec_info.map(|s| s.subtitle).filter(|s| !s.is_empty()));
            Some(SaveDocument {
                format,
                layers,
                fields,
                truncated,
                partial: false,
                size_bytes: raw_len,
                raw_text,
                auto_decrypt: None,
                note,
            })
        }
        _ => None,
    }
}

pub fn read_save_file(path: &str) -> Result<SaveDocument> {
    let (p, raw) = read_raw_checked(path)?;
    let native_loaded = codec::unwrap_with_opts(&raw, Some(&p), None, None)?;
    let native_parsed = parse(&native_loaded.1);
    let dec = try_open_use_engine(Some(&p), &raw);
    if prefer_use_engine(&dec, &native_parsed) {
        if let Some(doc) = use_engine_to_save_doc(&dec, raw.len()) {
            return Ok(doc);
        }
    }
    let doc = document(&native_loaded.0, &native_loaded.1);
    if doc.format == "binary" {
        if let Some((mut auto_doc, info)) = crate::crypto::try_auto_decrypt_document(&p) {
            auto_doc.auto_decrypt = Some(info);
            return Ok(auto_doc);
        }
    }
    Ok(doc)
}

// ---------- modifications (écriture) ----------

fn navigate_or_insert<'a>(mut cur: &'a mut Value, path: &[String]) -> Result<&'a mut Value> {
    for (i, seg) in path.iter().enumerate() {
        let is_last = i == path.len() - 1;
        cur = match cur {
            Value::Object(m) => {
                if !m.contains_key(seg) {
                    m.insert(seg.clone(), if is_last { Value::Null } else { Value::Object(serde_json::Map::new()) });
                }
                m.get_mut(seg).ok_or_else(|| AppError::Msg("Clé introuvable.".into()))?
            }
            Value::Array(a) => {
                let idx = seg
                    .parse::<usize>()
                    .map_err(|_| AppError::Msg(format!("Indice de tableau invalide : {seg}")))?;
                // On peut ajouter à la fin, jamais créer un trou (un indice énorme viendrait du front).
                if idx > a.len() {
                    return msg(format!("Indice de tableau hors limites : {seg}"));
                }
                if idx == a.len() {
                    a.push(Value::Null);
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
        let label = ch.path.join(" › ");
        let target = navigate_or_insert(root, &ch.path)?;
        let new_value = match (&*target, &ch.value) {
            // Un entier du jeu doit rester un entier : 5.0 devient 5, 5.5 est refusé.
            (Value::Number(old), Value::Number(new)) if !old.is_f64() && new.is_f64() => match new.as_f64() {
                Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Value::from(f as i64),
                _ => return msg(format!("« {label} » est un entier : une valeur décimale n'est pas acceptée.")),
            },
            (Value::Number(_), Value::Number(_)) | (Value::String(_), Value::String(_)) | (Value::Bool(_), Value::Bool(_)) => ch.value.clone(),
            (Value::Null, v) if !v.is_array() && !v.is_object() => v.clone(),
            _ => return msg(format!("Type de valeur incompatible pour « {label} ».")),
        };
        *target = new_value;
    }
    Ok(())
}

/// Présentation d'un fichier JSON, pour le réécrire comme le jeu l'avait écrit.
struct JsonStyle {
    /// None = tout sur une ligne.
    indent: Option<String>,
    crlf: bool,
    trailing_newline: bool,
}

fn json_style(text: &str) -> JsonStyle {
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let trailing_newline = trimmed.len() != text.len();
    if !trimmed.contains('\n') {
        return JsonStyle { indent: None, crlf: false, trailing_newline };
    }
    let indent = trimmed
        .lines()
        .skip(1)
        .find_map(|l| {
            let ws: String = l.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            (!ws.is_empty() && ws.len() < l.len()).then_some(ws)
        })
        .unwrap_or_else(|| "  ".to_string());
    // Une indentation « 4 espaces sur la 2e ligne » peut cacher un pas de 2 : on retient le plus petit pas.
    let step = if indent.starts_with('\t') { "\t".to_string() } else { indent };
    JsonStyle { indent: Some(step), crlf: trimmed.contains("\r\n"), trailing_newline }
}

fn json_to_bytes(v: &Value, st: &JsonStyle) -> Result<Vec<u8>> {
    let mut out = match &st.indent {
        None => serde_json::to_vec(v)?,
        Some(ind) => {
            let mut buf = Vec::new();
            let fmt = serde_json::ser::PrettyFormatter::with_indent(ind.as_bytes());
            let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
            serde::Serialize::serialize(v, &mut ser)?;
            buf
        }
    };
    if st.crlf {
        let s = String::from_utf8(out).map_err(|_| AppError::Msg("JSON invalide.".into()))?;
        out = s.replace('\n', "\r\n").into_bytes();
    }
    if st.trailing_newline {
        out.extend_from_slice(if st.crlf { b"\r\n" } else { b"\n" });
    }
    Ok(out)
}

fn ini_value_text(old: Option<&str>, v: &Value) -> Result<String> {
    Ok(match v {
        Value::Bool(b) => match old.map(str::trim) {
            Some("True") => if *b { "True" } else { "False" }.into(),
            Some("TRUE") => if *b { "TRUE" } else { "FALSE" }.into(),
            _ => b.to_string(),
        },
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            let quoted = old.map(str::trim).map_or(false, |o| o.len() >= 2 && o.starts_with('"') && o.ends_with('"'));
            if quoted {
                format!("\"{s}\"")
            } else {
                s.clone()
            }
        }
        _ => return msg("Valeur INI invalide."),
    })
}

/// Index de la première occurrence de `=` ou `:` (rust-ini accepte les deux, on reste cohérent).
fn ini_delim(line: &str) -> Option<usize> {
    line.find(['=', ':'])
}

/// Modifie un INI **ligne par ligne** : commentaires, ordre, espacement et guillemets sont conservés.
fn patch_ini(text: &str, changes: &[FieldChange]) -> Result<String> {
    let crlf = text.contains("\r\n");
    let ends_nl = text.ends_with('\n');
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();

    for ch in changes {
        let [section, key] = ch.path.as_slice() else {
            return msg("Chemin INI invalide.");
        };
        // Repère la section et la ligne de la clé.
        let mut cur = String::new();
        let mut found: Option<usize> = None;
        let mut sec_start: Option<usize> = if section.is_empty() { Some(0) } else { None };
        let mut sec_end: usize = lines.len();
        let mut in_target = section.is_empty();
        for (i, l) in lines.iter().enumerate() {
            let t = l.trim();
            if t.starts_with('[') && t.ends_with(']') && t.len() >= 2 {
                cur = t[1..t.len() - 1].trim().to_string();
                let was = in_target;
                in_target = cur == *section;
                if in_target && sec_start.is_none() {
                    sec_start = Some(i + 1);
                }
                if was && !in_target {
                    sec_end = i;
                    break;
                }
                continue;
            }
            if in_target && found.is_none() && !t.starts_with(';') && !t.starts_with('#') {
                if let Some(d) = ini_delim(l) {
                    if l[..d].trim() == key {
                        found = Some(i);
                    }
                }
            }
        }
        let _ = cur;

        if let Some(i) = found {
            let l = &lines[i];
            let d = ini_delim(l).unwrap_or(0);
            let rest = &l[d + 1..];
            let lead: String = rest.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let old = rest.trim_start();
            let val = ini_value_text(Some(old), &ch.value)?;
            lines[i] = format!("{}{}{}", &l[..=d], lead, val);
        } else {
            let val = ini_value_text(None, &ch.value)?;
            let new_line = format!("{key}={val}");
            match sec_start {
                Some(start) => {
                    // Après la dernière ligne de réglage de la section (un commentaire final appartient souvent à la suite).
                    let mut at = start;
                    for (i, l) in lines.iter().enumerate().take(sec_end).skip(start) {
                        let t = l.trim();
                        if !t.is_empty() && !t.starts_with(';') && !t.starts_with('#') {
                            at = i + 1;
                        }
                    }
                    lines.insert(at, new_line);
                }
                None => {
                    if lines.last().map_or(false, |l| !l.trim().is_empty()) {
                        lines.push(String::new());
                    }
                    lines.push(format!("[{section}]"));
                    lines.push(new_line);
                }
            }
        }
    }
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut out = lines.join(nl);
    if ends_nl || out.is_empty() {
        out.push_str(nl);
    }
    Ok(out)
}

/// Applique des modifications au contenu **déjà décodé** (couches retirées) et renvoie le nouveau contenu.
pub(crate) fn apply_changes(inner: &[u8], changes: &[FieldChange]) -> Result<Vec<u8>> {
    // Tout est calculé en mémoire avant de toucher au disque.
    Ok(match parse(inner) {
        Parsed::Json(mut v) => {
            apply_json(&mut v, changes)?;
            let style = json_style(codec::text_of(inner).unwrap_or(""));
            json_to_bytes(&v, &style)?
        }
        Parsed::Ini(_) => {
            let text = codec::text_of(inner).unwrap_or("");
            patch_ini(text, changes)?.into_bytes()
        }
        Parsed::Gvas(props, meta) => crate::gvas::apply_gvas_changes_with_meta(inner, &props, &meta, changes)?,
        Parsed::Nrbf(doc) => crate::nrbf::apply_nrbf_changes(inner, &doc.props, changes)?,
        Parsed::Sol(props) => {
            let mut raw = inner.to_vec();
            crate::sol::apply_sol_changes(&mut raw, &props, changes)?;
            raw
        }
        Parsed::MultiNrbf(mut blobs) => {
            use base64::{engine::general_purpose::STANDARD, Engine};

            for ch in changes {
                let (Some(section), true) = (ch.path.first(), ch.path.len() >= 2) else {
                    return msg("Chemin NRBF multi-blobs invalide (section + nom attendus).");
                };
                let blob_idx: usize = section
                    .strip_prefix("Blob ")
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| AppError::Msg(format!("Section « {section} » non reconnue.")))?;
                let blob = blobs.get_mut(blob_idx).ok_or_else(|| AppError::Msg(format!("Blob {blob_idx} introuvable.")))?;
                let sub = FieldChange { path: ch.path[1..].to_vec(), value: ch.value.clone() };
                blob.raw = crate::nrbf::apply_nrbf_changes(&blob.raw, &blob.props, &[sub])?;
                // Les positions ont pu bouger (chaîne plus longue) : on relit avant le changement suivant.
                blob.props = crate::nrbf::parse_nrbf(&blob.raw).map(|d| d.props).unwrap_or_default();
            }

            let original = codec::text_of(inner).unwrap_or("");
            let crlf = original.contains("\r\n");
            let has_newlines = original.contains('\n');

            if has_newlines {
                let mut lines: Vec<String> = original.lines().map(|x| x.to_string()).collect();
                for blob in &blobs {
                    if let Some(slot) = lines.get_mut(blob.line_idx) {
                        *slot = format!("{}{}", blob.prefix, STANDARD.encode(&blob.raw));
                    }
                }
                let mut out = lines.join(if crlf { "\r\n" } else { "\n" });
                if original.ends_with('\n') {
                    out.push_str(if crlf { "\r\n" } else { "\n" });
                }
                out.into_bytes()
            } else {
                // Ligne unique sans retours à la ligne (ex: Yes, Your Grace)
                let mut out = String::new();
                for blob in &blobs {
                    out.push_str(&blob.prefix);
                    out.push_str(&STANDARD.encode(&blob.raw));
                }
                if original.ends_with('\n') {
                    out.push_str(if crlf { "\r\n" } else { "\n" });
                }
                out.into_bytes()
            }
        }
        Parsed::Renpy(save) => crate::renpy::apply_renpy_changes(&save, changes)?,
        Parsed::Reg(mut doc) => crate::reg::apply_changes(&mut doc, changes)?.into_bytes(),
        Parsed::Xml(text) => crate::xml::patch_xml(&text, changes)?.into_bytes(),
        Parsed::Dat1(mut doc) => crate::dat1::apply_changes(&mut doc, changes)?,
        Parsed::MsgPack(mut v) => {
            apply_json(&mut v, changes)?;
            crate::msgpack::encode_msgpack(&v)?
        }
        Parsed::Bethesda(mut doc) => crate::bethesda::apply_changes(&mut doc, changes)?,
        Parsed::Bnd4(mut doc) => crate::bnd4::apply_changes(&mut doc, changes)?,
        Parsed::RedEngine(mut doc) => crate::redengine::apply_changes(&mut doc, changes)?,
        Parsed::Nbt(mut doc) => crate::nbt::apply_changes(&mut doc, changes)?,
        Parsed::Aot2(mut doc) => crate::koei_aot2::apply_changes(&mut doc, changes)?,
        Parsed::Esf(mut doc) => crate::esf::apply_changes(&mut doc, changes)?,
        Parsed::ReEngine(mut doc) => crate::reengine::apply_changes(&mut doc, changes)?,
        Parsed::Ree {
            start,
            base,
            hidden,
            ..
        } => crate::decoders::re_engine::ree::apply_ree_changes(inner, start, base, hidden, changes)?,
        Parsed::Northlight(mut doc) => crate::northlight::apply_changes(&mut doc, changes)?,
        Parsed::GtaSaDe(mut doc) => crate::gtasa_de::apply_changes(&mut doc, changes)?,
        Parsed::Sqlite => {
            return msg("Ce fichier est une base SQLite : utilisez l'éditeur SQLite visuel.");
        }
        Parsed::Binary => {
            return msg("Ce fichier est binaire : utilisez le scanner de valeurs.");
        }
    })
}

pub fn write_save_file(path: &str, changes: &[FieldChange], dest: Option<&str>) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let (p, raw) = read_raw_checked(path)?;
    let (native_layers, native_inner) = codec::unwrap_with_opts(&raw, Some(&p), None, None)?;
    let native_parsed = parse(&native_inner);
    let mut dec = try_open_use_engine(Some(&p), &raw);
    if prefer_use_engine(&dec, &native_parsed) {
        match &mut dec.content {
            use_engine::formats::Content::Tree(doc) => {
                let spec_map: HashMap<Vec<String>, String> = spec_field_plan(doc)
                    .into_iter()
                    .map(|(f, ptr)| (f.path, ptr))
                    .collect();
                let mut edited_ptrs = Vec::with_capacity(changes.len());
                for ch in changes {
                    let ptr = spec_map
                        .get(&ch.path)
                        .cloned()
                        .unwrap_or_else(|| path_to_pointer(&ch.path));
                    doc.set(&ptr, ch.value.clone()).map_err(AppError::Msg)?;
                    edited_ptrs.push(ptr);
                }
                let kind_name = doc.kind_name.clone();
                use_engine::simple::sync_mirrors(&kind_name, doc, &edited_ptrs);
            }
            use_engine::formats::Content::Json { value, .. } => {
                let spec_map: HashMap<Vec<String>, String> = spec_field_plan_for_value("JSON", value)
                    .into_iter()
                    .map(|(f, ptr)| (f.path, ptr))
                    .collect();
                if spec_map.is_empty() {
                    apply_json(value, changes)?;
                } else {
                    let mut edited_ptrs = Vec::with_capacity(changes.len());
                    for ch in changes {
                        let ptr = spec_map
                            .get(&ch.path)
                            .cloned()
                            .unwrap_or_else(|| path_to_pointer(&ch.path));
                        if let Some(target) = value.pointer_mut(&ptr) {
                            let label = ch.path.join(" › ");
                            let new_value = match (&*target, &ch.value) {
                                (Value::Number(old), Value::Number(new)) if !old.is_f64() && new.is_f64() => {
                                    match new.as_f64() {
                                        Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Value::from(f as i64),
                                        _ => return msg(format!("« {label} » est un entier : une valeur décimale n'est pas acceptée.")),
                                    }
                                }
                                (Value::Number(_), Value::Number(_))
                                | (Value::String(_), Value::String(_))
                                | (Value::Bool(_), Value::Bool(_)) => ch.value.clone(),
                                (Value::Null, v) if !v.is_array() && !v.is_object() => v.clone(),
                                _ => return msg(format!("Type de valeur incompatible pour « {label} ».")),
                            };
                            *target = new_value;
                            edited_ptrs.push(ptr);
                        } else {
                            apply_json(value, std::slice::from_ref(ch))?;
                        }
                    }
                    use_engine::simple::sync_mirrors_value("JSON", value, &edited_ptrs);
                }
            }
            _ => return msg("Ce format ne supporte pas la modification par champs."),
        }
        let out = use_engine::formats::encode(&dec.layers, &dec.content).map_err(AppError::Msg)?;
        commit(&p, dest, &out)?;
        if dest.is_none() {
            let mut wrote = std::collections::HashSet::new();
            for (comp_path, comp_bytes) in use_engine::formats::companion_files(&p, &out) {
                if wrote.insert(comp_path.clone()) {
                    let _ = commit(&comp_path, None, &comp_bytes);
                }
            }
            for (comp_path, comp_bytes) in crate::decoders::companion_files(&p, &out) {
                if wrote.insert(comp_path.clone()) {
                    let _ = commit(&comp_path, None, &comp_bytes);
                }
            }
        }
        return Ok(());
    }
    let mut new_inner = apply_changes(&native_inner, changes)?;
    let _ = crate::decoders::fix_binary_checksums(&native_inner, &mut new_inner);
    let out = codec::wrap(&native_layers, new_inner)?;
    commit(&p, dest, &out)?;
    if dest.is_none() {
        for (comp_path, comp_bytes) in crate::decoders::companion_files(&p, &out) {
            let _ = commit(&comp_path, None, &comp_bytes);
        }
    }
    Ok(())
}

/// Applique des modifications à un code collé et renvoie le code ré-encodé avec les mêmes couches.
pub fn edit_save_code(code: &str, changes: &[FieldChange]) -> Result<String> {
    let clean = code.trim();
    if clean.is_empty() {
        return msg("Le code de sauvegarde est vide.");
    }
    let decoded_input = if clean.contains('%') { url_decode(clean) } else { clean.to_string() };
    let (layers, inner) = codec::unwrap(decoded_input.as_bytes())?;
    let new_inner = if changes.is_empty() { inner } else { apply_changes(&inner, changes)? };
    let wrapped = codec::wrap(&layers, new_inner)?;
    match String::from_utf8(wrapped) {
        Ok(s) => Ok(s),
        Err(e) => {
            use base64::{engine::general_purpose::STANDARD, Engine};
            Ok(STANDARD.encode(e.into_bytes()))
        }
    }
}

/// Exporte un texte tel quel dans un nouveau fichier (code de sauvegarde collé : déjà encodé).
pub fn write_export(dest: &str, content: &str) -> Result<()> {
    let d = PathBuf::from(dest);
    let parent = d
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| AppError::Msg("Destination invalide.".into()))?
        .canonicalize()
        .map_err(|_| AppError::Msg("Dossier de destination introuvable.".into()))?;
    if !is_allowed(&parent) {
        return msg("La destination doit se trouver dans vos dossiers personnels.");
    }
    commit(&d, None, content.as_bytes())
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
    commit(&l.path, dest, &out)?;
    if dest.is_none() {
        for (comp_path, comp_bytes) in crate::decoders::companion_files(&l.path, &out) {
            let _ = commit(&comp_path, None, &comp_bytes);
        }
    }
    Ok(())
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
    Ok(document(&layers, &inner))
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
    let (p, cur_raw) = read_raw_checked(file_path)?;
    let old_dec = try_open_use_engine(Some(&p), &old_raw);
    let cur_dec = try_open_use_engine(Some(&p), &cur_raw);
    let cur_native_loaded = codec::unwrap_with_opts(&cur_raw, Some(&p), None, None)?;
    let cur_native_parsed = parse(&cur_native_loaded.1);
    let (old_fields, new_fields) = if prefer_use_engine(&cur_dec, &cur_native_parsed) {
        let nf = use_engine_to_save_doc(&cur_dec, cur_raw.len())
            .map(|d| d.fields)
            .unwrap_or_default();
        let of = use_engine_to_save_doc(&old_dec, old_raw.len())
            .map(|d| d.fields)
            .unwrap_or_default();
        (of, nf)
    } else {
        let (_, old_inner) = codec::unwrap_with_opts(&old_raw, Some(&p), None, None)?;
        let (of, _) = fields_of(&parse(&old_inner));
        let (nf, _) = fields_of(&cur_native_parsed);
        (of, nf)
    };
    if old_fields.is_empty() && new_fields.is_empty() {
        return msg("La comparaison n'est disponible que pour les fichiers dont les champs sont lisibles (pas les binaires bruts).");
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

    /// Simule le vrai format de Yes, Your Grace (deux blobs sur une SEULE ligne séparés par « || »)
    #[test]
    fn multi_nrbf_yes_your_grace_single_line() {
        fn build_nrbf_blob(field_name: &str, value: i32) -> Vec<u8> {
            let mut buf = Vec::new();
            buf.push(0x00);
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.extend_from_slice(&(-1i32).to_le_bytes());
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
            buf.push(0x0C);
            buf.extend_from_slice(&2i32.to_le_bytes());
            buf.push(4);
            buf.extend_from_slice(b"Game");
            buf.push(0x05);
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.push(4);
            buf.extend_from_slice(b"Save");
            buf.extend_from_slice(&1i32.to_le_bytes());
            buf.push(field_name.len() as u8);
            buf.extend_from_slice(field_name.as_bytes());
            buf.push(0);
            buf.push(8);
            buf.extend_from_slice(&2i32.to_le_bytes());
            buf.extend_from_slice(&value.to_le_bytes());
            buf.push(0x0B);
            buf
        }

        let blob1 = build_nrbf_blob("gold", 777);
        let blob2 = build_nrbf_blob("food", 333);

        let b64_1 = base64::engine::general_purpose::STANDARD.encode(&blob1);
        let b64_2 = base64::engine::general_purpose::STANDARD.encode(&blob2);

        // Fichier une seule ligne séparé par ||
        let file_content = format!("Binary{b64_1}||{b64_2}");
        let inner = file_content.as_bytes();

        let parsed = parse(inner);
        let (fields, _truncated) = fields_of(&parsed);

        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].path, vec!["Blob 0", "gold"]);
        assert_eq!(fields[0].value, json!(777));
        assert_eq!(fields[1].path, vec!["Blob 1", "food"]);
        assert_eq!(fields[1].value, json!(333));

        // Test d'écriture / modification
        let changes = vec![FieldChange {
            path: vec!["Blob 0".into(), "gold".into()],
            value: json!(9999),
        }];
        let new_bytes = apply_changes(inner, &changes).expect("application des modifications multi-nrbf");
        let new_text = std::str::from_utf8(&new_bytes).unwrap();
        assert!(!new_text.contains('\n'), "doit rester sur une seule ligne");
        assert!(new_text.starts_with("Binary"));
        assert!(new_text.contains("||"));

        let re_parsed = parse(&new_bytes);
        let (re_fields, _) = fields_of(&re_parsed);
        assert_eq!(re_fields[0].value, json!(9999));
        assert_eq!(re_fields[1].value, json!(333));
    }

    // ---------- de bout en bout : fichier réel → lecture → écriture → relecture ----------

    /// Dossier de test dans le dossier personnel (seul emplacement toujours autorisé), supprimé à la fin.
    struct Sandbox(PathBuf);
    impl Sandbox {
        fn new(tag: &str) -> Option<Sandbox> {
            let dir = dirs::home_dir()?.join(format!(".savevault_test_{}_{tag}", std::process::id()));
            fs::create_dir_all(&dir).ok()?;
            Some(Sandbox(dir))
        }
        fn file(&self, name: &str, bytes: &[u8]) -> String {
            let p = self.0.join(name);
            fs::write(&p, bytes).unwrap();
            p.to_string_lossy().into_owned()
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn change(path: &[&str], value: Value) -> FieldChange {
        FieldChange { path: path.iter().map(|s| s.to_string()).collect(), value }
    }

    #[test]
    fn json_garde_tabulations_fins_de_ligne_et_ordre() {
        let Some(sb) = Sandbox::new("json") else { return };
        let src = "{\r\n\t\"zeta\": 1,\r\n\t\"player\": {\r\n\t\t\"gold\": 10,\r\n\t\t\"name\": \"Aria\"\r\n\t}\r\n}\r\n";
        let path = sb.file("a.json", src.as_bytes());
        write_save_file(&path, &[change(&["player", "gold"], json!(500))], None).unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert_eq!(out, src.replace("\"gold\": 10", "\"gold\": 500"));
    }

    #[test]
    fn json_entier_reste_entier_et_refuse_le_decimal() {
        let Some(sb) = Sandbox::new("jint") else { return };
        let path = sb.file("a.json", br#"{"gold": 10, "speed": 1.5}"#);
        write_save_file(&path, &[change(&["gold"], json!(7.0)), change(&["speed"], json!(2))], None).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"gold":7,"speed":2}"#);
        assert!(write_save_file(&path, &[change(&["gold"], json!(7.5))], None).is_err());
    }

    #[test]
    fn json_refuse_un_indice_de_tableau_enorme() {
        let Some(sb) = Sandbox::new("jidx") else { return };
        let path = sb.file("a.json", br#"{"items":[1,2]}"#);
        assert!(write_save_file(&path, &[change(&["items", "4000000000"], json!(1))], None).is_err());
    }

    #[test]
    fn ini_conserve_commentaires_guillemets_et_ajoute_les_cles_manquantes() {
        let Some(sb) = Sandbox::new("ini") else { return };
        let src = "; réglages\r\n[Player]\r\nGold = 100 \r\nName=\"Hero\"\r\n# note\r\n\r\n[Audio]\r\nVolume=0.5\r\n";
        let path = sb.file("a.ini", src.as_bytes());
        write_save_file(
            &path,
            &[
                change(&["Player", "Gold"], json!(999)),
                change(&["Player", "Name"], json!("Zed")),
                change(&["Player", "Lives"], json!(3)),
                change(&["Video", "Fullscreen"], json!(true)),
            ],
            None,
        )
        .unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert_eq!(
            out,
            "; réglages\r\n[Player]\r\nGold = 999\r\nName=\"Zed\"\r\nLives=3\r\n# note\r\n\r\n[Audio]\r\nVolume=0.5\r\n\r\n[Video]\r\nFullscreen=true\r\n"
        );
    }

    #[test]
    fn rpg_maker_lzstring_de_bout_en_bout() {
        let Some(sb) = Sandbox::new("rpg") else { return };
        let json_src = r#"{"party":{"_gold":1234},"system":{"_playtime":98}}"#;
        let raw = codec::wrap(&[Layer::LzBase64], json_src.as_bytes().to_vec()).unwrap();
        let path = sb.file("file1.rpgsave", &raw);
        let doc = read_save_file(&path).unwrap();
        assert_eq!(doc.layers, vec!["lzstring"]);
        assert_eq!(doc.format, "json");
        write_save_file(&path, &[change(&["party", "_gold"], json!(99_999))], None).unwrap();
        let doc = read_save_file(&path).unwrap();
        let gold = doc.fields.iter().find(|f| f.path == ["party", "_gold"]).unwrap();
        assert_eq!(gold.value, json!(99_999));
        // Un fichier lisible par le vrai lz-string : longueur multiple de 4.
        assert_eq!(fs::read(&path).unwrap().len() % 4, 0);
    }

    #[test]
    fn unreal_fichiers_reels_ue4_ue5_et_palworld() {
        let Some(sb) = Sandbox::new("ue") else { return };
        // UE4 : tous les types scalaires, dont une chaîne qu'on allonge.
        let ue4 = sb.file("Slot1.sav", include_bytes!("../test-fixtures/ue4_all_scalars.sav"));
        let doc = read_save_file(&ue4).unwrap();
        assert_eq!(doc.format, "gvas");
        assert!(!doc.partial);
        write_save_file(
            &ue4,
            &[change(&["str_property"], json!("Un texte bien plus long qu'avant ✓")), change(&["int32_test"], json!(1234))],
            None,
        )
        .unwrap();
        let doc = read_save_file(&ue4).unwrap();
        assert!(!doc.partial);
        let get = |n: &str| doc.fields.iter().find(|f| f.path == [n]).unwrap().value.clone();
        assert_eq!(get("str_property"), json!("Un texte bien plus long qu'avant ✓"));
        assert_eq!(get("int32_test"), json!(1234));
        assert_eq!(get("long_test"), json!(-9223372036854775807i64));

        // UE5
        let ue5 = sb.file("Settings.sav", include_bytes!("../test-fixtures/ue5_settings.sav"));
        let doc = read_save_file(&ue5).unwrap();
        assert!(doc.fields.len() > 100 && !doc.partial);

        // Palworld : en-tête PlZ + zlib, recompressé à l'écriture.
        let pal = sb.file("Player.sav", include_bytes!("../test-fixtures/palworld_player.sav"));
        let doc = read_save_file(&pal).unwrap();
        assert_eq!(doc.layers, vec!["palworld:31"]);
        assert_eq!(doc.format, "gvas");
        write_save_file(&pal, &[change(&["Version"], json!(101))], None).unwrap();
        let raw = fs::read(&pal).unwrap();
        assert_eq!(&raw[8..11], b"PlZ");
        let doc = read_save_file(&pal).unwrap();
        assert_eq!(doc.fields.iter().find(|f| f.path == ["Version"]).unwrap().value, json!(101));
    }

    #[test]
    fn palworld_recent_plm_se_lit_et_se_reecrit_en_plz() {
        let Some(sb) = Sandbox::new("plm") else { return };
        // On part du GVAS d'un vrai Palworld, qu'on remet dans un conteneur « PlM » (bloc Oodle non compressé).
        let (_, gvas) = codec::unwrap(include_bytes!("../test-fixtures/palworld_player.sav")).unwrap();
        let mut block = vec![0x4C, 0x06];
        block.extend_from_slice(&gvas);
        let mut raw = Vec::new();
        raw.extend_from_slice(&(gvas.len() as u32).to_le_bytes());
        raw.extend_from_slice(&(block.len() as u32).to_le_bytes());
        raw.extend_from_slice(b"PlM1");
        raw.extend(block);
        let path = sb.file("Level.sav", &raw);

        let doc = read_save_file(&path).unwrap();
        assert_eq!(doc.layers, vec!["palworld_oodle"]);
        assert_eq!(doc.format, "gvas");
        write_save_file(&path, &[change(&["Version"], json!(55))], None).unwrap();
        assert_eq!(&fs::read(&path).unwrap()[8..11], b"PlZ");
        let doc = read_save_file(&path).unwrap();
        assert_eq!(doc.fields.iter().find(|f| f.path == ["Version"]).unwrap().value, json!(55));
    }

    #[test]
    fn multi_nrbf_garde_les_fins_de_ligne_et_les_lignes_non_modifiees() {
        let Some(sb) = Sandbox::new("multi") else { return };
        use base64::Engine;
        fn blob(name: &str, v: i32) -> Vec<u8> {
            let mut b = vec![0u8];
            for x in [1i32, -1, 1, 0] {
                b.extend_from_slice(&x.to_le_bytes());
            }
            b.push(0x0C);
            b.extend_from_slice(&2i32.to_le_bytes());
            b.extend_from_slice(&[4]);
            b.extend_from_slice(b"Game");
            b.push(0x05);
            b.extend_from_slice(&1i32.to_le_bytes());
            b.extend_from_slice(&[4]);
            b.extend_from_slice(b"Save");
            b.extend_from_slice(&1i32.to_le_bytes());
            b.push(name.len() as u8);
            b.extend_from_slice(name.as_bytes());
            b.extend_from_slice(&[0, 8]);
            b.extend_from_slice(&2i32.to_le_bytes());
            b.extend_from_slice(&v.to_le_bytes());
            b.push(0x0B);
            b
        }
        let enc = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let src = format!("Binary{}\r\n||{}\r\n", enc(&blob("gold", 5)), enc(&blob("food", 9)));
        let path = sb.file("slot.dat", src.as_bytes());
        write_save_file(&path, &[change(&["Blob 1", "food"], json!(77))], None).unwrap();
        let out = fs::read_to_string(&path).unwrap();
        assert!(out.ends_with("\r\n") && out.contains("\r\n||"));
        let first = out.lines().next().unwrap();
        assert_eq!(first, format!("Binary{}", enc(&blob("gold", 5))));
        let doc = read_save_file(&path).unwrap();
        assert_eq!(doc.fields.iter().find(|f| f.path == ["Blob 1", "food"]).unwrap().value, json!(77));
    }

    #[test]
    fn liste_les_fichiers_par_extension_et_par_contenu() {
        let Some(sb) = Sandbox::new("list") else { return };
        sb.file("a.json", b"{}");
        sb.file("slot1.bin", b"{\"a\":1}");
        sb.file("profile", b"{\"gold\": 1}");
        sb.file("a.dta", b"GVAS\x03\0\0\0xxxxxxxx");
        sb.file("a.png", b"{\"pas une sauvegarde\"}");
        sb.file("notes.xyz", b"du texte quelconque");
        sb.file("a.json.savevault.bak", b"{}");
        let names: Vec<String> = list_editable_files(&sb.0.to_string_lossy()).unwrap().into_iter().map(|f| f.relative).collect();
        assert_eq!(names, vec!["a.dta", "a.json", "profile", "slot1.bin"]);
    }

    #[test]
    fn code_colle_unity_binary_applique_les_champs_et_garde_le_prefixe() {
        // Avant : le code collé d'un format binaire était ré-encodé vide.
        let nrbf = flat_nrbf_for_tests();
        let code = format!("Binary{}", base64::engine::general_purpose::STANDARD.encode(&nrbf));
        let out = edit_save_code(&code, &[change(&["gold"], json!(424_242))]).unwrap();
        assert!(out.starts_with("Binary"));
        let doc = decode_save_code(&out).unwrap();
        assert_eq!(doc.layers, vec!["unity_binary"]);
        assert_eq!(doc.fields.iter().find(|f| f.path == ["gold"]).unwrap().value, json!(424_242));
        assert_eq!(doc.fields.iter().find(|f| f.path == ["supplies"]).unwrap().value, json!(80));
    }

    #[test]
    fn code_colle_json_lzstring_garde_le_style() {
        let src = "{\n\t\"party\": {\n\t\t\"_gold\": 5\n\t}\n}";
        let code = String::from_utf8(codec::wrap(&[Layer::LzBase64], src.as_bytes().to_vec()).unwrap()).unwrap();
        let out = edit_save_code(&code, &[change(&["party", "_gold"], json!(77))]).unwrap();
        let (layers, inner) = codec::unwrap(out.as_bytes()).unwrap();
        assert_eq!(layers, vec![Layer::LzBase64]);
        assert_eq!(String::from_utf8(inner).unwrap(), src.replace("5", "77"));
    }

    fn flat_nrbf_for_tests() -> Vec<u8> {
        let mut b = vec![0u8];
        for x in [1i32, -1, 1, 0] {
            b.extend_from_slice(&x.to_le_bytes());
        }
        b.push(0x0C);
        b.extend_from_slice(&2i32.to_le_bytes());
        b.push(4);
        b.extend_from_slice(b"Game");
        b.push(0x05);
        b.extend_from_slice(&1i32.to_le_bytes());
        b.push(4);
        b.extend_from_slice(b"Save");
        b.extend_from_slice(&2i32.to_le_bytes());
        for n in ["gold", "supplies"] {
            b.push(n.len() as u8);
            b.extend_from_slice(n.as_bytes());
        }
        b.extend_from_slice(&[0, 0, 8, 8]);
        b.extend_from_slice(&2i32.to_le_bytes());
        b.extend_from_slice(&150i32.to_le_bytes());
        b.extend_from_slice(&80i32.to_le_bytes());
        b.push(0x0B);
        b
    }

    #[test]
    fn sqlite_format_detecte_dans_editor() {
        let mut hdr = b"SQLite format 3\0".to_vec();
        hdr.resize(100, 0);
        let parsed = parse(&hdr);
        assert_eq!(format_name(&parsed), "sqlite");
        assert!(sniff(&hdr));
    }

    #[test]
    fn aot2_real_save_parsed_if_exists() {
        let Some(docs) = dirs::document_dir() else { return };
        let fp = docs
            .join("KoeiTecmo")
            .join("Attack on Titan2_AOT2")
            .join("SAVEDATA")
            .join("Attack on Titan2_AOT2_PK_WIN0000.dat");
        if !fp.is_file() {
            return;
        }
        let raw = std::fs::read(&fp).unwrap();
        let (layers, inner) = codec::unwrap(&raw).unwrap();
        let doc = document(&layers, &inner);
        assert_eq!(doc.format, "aot2");
        assert!(!doc.fields.is_empty());
        assert!(doc.fields.iter().any(|f| f.path.first().map(String::as_str) == Some("StatsBlock (0x114D60)")));
    }

    #[test]
    fn fuzz_parseurs_sans_panique() {
        // Fuzzing déterministe multi-formats : vérifie que GVAS, NRBF, SOL, Ren'Py, XML, Reg et parse()
        // ne déclenchent jamais de panique sur des octets aléatoires ou tronqués.
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let mut buf = [0u8; 256];
        let prefixes: [&[u8]; 6] = [
            b"GVAS",
            b"\x00\x01\x00\x00\x00",
            b"\x00\xbf\x00\x00\x00\x10TCSO",
            b"PK\x03\x04",
            b"<?xml ",
            b"Windows Registry Editor",
        ];
        for i in 0..320usize {
            let len = 4 + (i * 7) % (buf.len() - 4);
            for b in &mut buf[..len] {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                *b = (seed >> 24) as u8;
            }
            if i % 2 == 0 {
                let pfx = prefixes[(i / 2) % prefixes.len()];
                let n = pfx.len().min(len);
                buf[..n].copy_from_slice(&pfx[..n]);
            }
            let sample = &buf[..len];
            let _ = parse(sample);
            let _ = crate::gvas::parse_gvas(sample);
            let _ = crate::nrbf::parse_nrbf(sample);
            let _ = crate::sol::parse_sol(sample);
            let _ = crate::renpy::parse_renpy(sample);
            let _ = crate::xml::fields_from_xml(&String::from_utf8_lossy(sample));
            let _ = crate::reg::parse_reg(&String::from_utf8_lossy(sample));
        }
    }

    #[test]
    fn real_user_collection_if_exists() {
        let root = Path::new(r"C:\Users\33665\Downloads\a lot of save of diffrent games");
        if !root.is_dir() {
            return;
        }
        let checks: &[(&str, &str)] = &[
            ("1196590/remote/1196590/remote/win64_save/data000.bin", "reengine"),
            ("1196590/remote/1196590/remote/win64_save/data002Slot.bin", "reengine"),
            ("Default-Epic-User/savegame-slot-00/persistent.chunk", "northlight"),
            ("Default-Epic-User/savegame-slot-00/global.chunk", "northlight"),
            ("GTASAsf1.sav", "gtasa_de"),
            ("SaveGame00.sav", "gvas"),
            ("GPData_1.sav", "gvas"),
        ];
        for (rel, expected) in checks {
            let fp = root.join(rel);
            if !fp.is_file() {
                continue;
            }
            let raw = fs::read(&fp).unwrap();
            let (layers, inner) = codec::unwrap(&raw).unwrap();
            let doc = document(&layers, &inner);
            assert_eq!(doc.format, *expected, "{rel}");
            assert!(!doc.fields.is_empty(), "{rel}");
        }
        // SaveGame00.sav doit maintenant exposer beaucoup plus que les 12 champs de tête grâce au zlib interne.
        let sg = root.join("SaveGame00.sav");
        if sg.is_file() {
            let raw = fs::read(&sg).unwrap();
            let (layers, inner) = codec::unwrap(&raw).unwrap();
            let doc = document(&layers, &inner);
            assert!(doc.fields.len() > 100, "SaveGame00 fields={}", doc.fields.len());
        }
    }

    #[test]
    fn lecture_auto_dechiffre_sans_configuration() {
        let Some(sb) = Sandbox::new("autodec") else { return };
        let payload = br#"{"hero":{"gold":2500,"level":12,"name":"Aria"},"hardcore":true}"#;
        let key = b"AutoKey77";
        let xored: Vec<u8> = payload.iter().enumerate().map(|(i, &b)| b ^ key[i % key.len()]).collect();
        let fp = sb.file("slot1.sav", &xored);
        let doc = read_save_file(&fp).expect("read_save_file doit déchiffrer automatiquement");
        assert_eq!(doc.format, "json");
        assert!(doc.auto_decrypt.is_some());
        assert_eq!(doc.fields.iter().find(|f| f.path == ["hero", "gold"]).unwrap().value, serde_json::json!(2500));
    }

    #[test]
    fn switch_collection_len32_et_nullpad_if_exists() {
        let root = Path::new(r"C:\Users\33665\Downloads\Save Data-20260526T191505Z-3-001\Save Data\user\save\0000000000000000\2EF61206A95717BE36048260B0E089F0");
        if !root.is_dir() {
            return;
        }
        for (rel, expected_fmt) in [
            ("01003DC0144B6000/data.owsave", "json"),
            ("010045301B86C000/DAT_0", "gvas"),
        ] {
            let fp = root.join(rel);
            if !fp.is_file() {
                continue;
            }
            let raw = fs::read(&fp).unwrap();
            let (layers, inner) = codec::unwrap(&raw).unwrap();
            let doc = document(&layers, &inner);
            assert_eq!(doc.format, expected_fmt, "{rel}");
            assert!(!doc.fields.is_empty(), "{rel}");
        }
    }

    #[test]
    fn use_engine_attack_on_titan_2_expose_vrais_champs_et_sauvegarde() {
        let Some(sb) = Sandbox::new("aot2_engine") else { return };
        // Sauvegarde synthétique fidèle d'Attack on Titan 2 (`Attack on Titan2_AOT2_PK_WIN0000.dat`), chiffrée par LCG + sum16.
        const P: usize = 4;
        const SIZE2: usize = 0x0038_461C;
        let mut plain = vec![0u8; SIZE2];
        plain[P..P + 17].copy_from_slice(b"004 06 29 040 003");
        for (i, n) in [4u32, 6, 29, 40, 3].iter().enumerate() {
            plain[P + 0x604 + 4 * i..P + 0x608 + 4 * i].copy_from_slice(&n.to_le_bytes());
        }
        plain[P + 0x114D74..P + 0x114D78].copy_from_slice(&12_500u32.to_le_bytes()); // Regiment funds
        plain[P + 0x247A4C..P + 0x247A50].copy_from_slice(&42u32.to_le_bytes()); // Wings of Freedom
        let ck: u16 = plain[P..][..plain.len() - P - 1]
            .chunks_exact(2)
            .fold(0u16, |a, c| a.wrapping_add(u16::from_le_bytes([c[0], c[1]])));
        let seed: u16 = 0x1234;
        plain[0..2].copy_from_slice(&ck.to_le_bytes());
        plain[2..4].copy_from_slice(&seed.to_le_bytes());
        let mut enc = plain.clone();
        let mut st = u32::from(seed);
        let end = enc[P..].len() - enc[P..].len() % 4;
        for c in enc[P..P + end].chunks_exact_mut(4) {
            st = st.wrapping_mul(0x5B1A_7851).wrapping_add(0xCE4E);
            let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) ^ st;
            c.copy_from_slice(&w.to_le_bytes());
        }
        let path = sb.file("Attack on Titan2_AOT2_PK_WIN0000.dat", &enc);
        let doc = read_save_file(&path).unwrap();
        assert_eq!(doc.format, "game:Attack on Titan 2 save");
        assert!(doc.fields.iter().any(|f| f.path == ["Resources", "Regiment funds"] && f.value == json!(12_500)));
        assert!(doc.fields.iter().any(|f| f.path == ["Resources", "Wings of Freedom"] && f.value == json!(42)));

        write_save_file(
            &path,
            &[
                change(&["Resources", "Regiment funds"], json!(999_999)),
                change(&["Resources", "Wings of Freedom"], json!(500)),
            ],
            None,
        )
        .unwrap();
        let doc2 = read_save_file(&path).unwrap();
        assert_eq!(
            doc2.fields.iter().find(|f| f.path == ["Resources", "Regiment funds"]).unwrap().value,
            json!(999_999)
        );
        assert_eq!(
            doc2.fields.iter().find(|f| f.path == ["Resources", "Wings of Freedom"]).unwrap().value,
            json!(500)
        );
    }

    #[test]
    fn use_engine_catalogue_et_spec_aot3_complet() {
        assert_eq!(use_engine::games::GAMES.len(), 679);
        assert!(use_engine::simple::all().len() >= 300);

        let Some(sb) = Sandbox::new("aot3_spec") else { return };
        let fp = sb.file(
            "00000007.json",
            br#"[{"9A4299A5": 5000, "F9F252DF": 120, "Items": {"Materials": {"0": 15}}}]"#,
        );
        let doc = read_save_file(&fp).unwrap();
        assert_eq!(doc.format, "game:Attack on Titan 3");
        assert_eq!(
            doc.fields.iter().find(|f| f.path == ["Regiment", "Money"]).unwrap().value,
            json!(5000)
        );
        assert_eq!(
            doc.fields
                .iter()
                .find(|f| f.path == ["Materials", "Iron Bamboo (Fragment) (0)"])
                .unwrap()
                .value,
            json!(15)
        );

        write_save_file(
            &fp,
            &[
                change(&["Regiment", "Money"], json!(88888)),
                change(&["Materials", "Iron Bamboo (Fragment) (0)"], json!(999)),
            ],
            None,
        )
        .unwrap();
        let doc2 = read_save_file(&fp).unwrap();
        assert_eq!(
            doc2.fields.iter().find(|f| f.path == ["Regiment", "Money"]).unwrap().value,
            json!(88888)
        );
        assert_eq!(
            doc2.fields
                .iter()
                .find(|f| f.path == ["Materials", "Iron Bamboo (Fragment) (0)"])
                .unwrap()
                .value,
            json!(999)
        );
    }
}
