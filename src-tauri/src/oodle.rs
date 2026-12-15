//! Chargeur dynamique de la bibliothèque Oodle (`oo2core_*_win64.dll` / `liboo2corelinux64.so*`)
//! déjà installée par les jeux de l'utilisateur, avec repli `oozextract` pour la décompression.
//!
//! Aucun code propriétaire Oodle n'est embarqué dans l'application.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type Decompress = unsafe extern "C" fn(
    *const u8,
    i64,
    *mut u8,
    i64,
    i32,
    i32,
    i32,
    *mut u8,
    i64,
    *const u8,
    *const u8,
    *mut u8,
    i64,
    i32,
) -> i64;
type Compress = unsafe extern "C" fn(
    i32,
    *const u8,
    i64,
    *mut u8,
    i32,
    *const u8,
    *const u8,
    *const u8,
    *mut u8,
    i64,
) -> i64;

struct Lib {
    _lib: libloading::Library,
    decompress: Decompress,
    compress: Option<Compress>,
    path: PathBuf,
}

const KRAKEN: i32 = 8;
const NORMAL: i32 = 4;

fn is_oodle_name(n: &str) -> bool {
    let n = n.to_lowercase();
    (n.starts_with("oo2core_") && n.ends_with("_win64.dll")) || n.starts_with("liboo2corelinux64.so")
}

fn search() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SAVE_EDITOR_OODLE")
        .or_else(|| std::env::var_os("SAVEVAULT_OODLE"))
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let memo = dirs::config_dir().map(|d| d.join("SaveVault").join("oodle_library.txt"));
    if let Some(p) = memo
        .as_ref()
        .and_then(|m| std::fs::read_to_string(m).ok())
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let found = search_games();
    if let (Some(m), Some(f)) = (&memo, &found) {
        if let Some(parent) = m.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(m, f.to_string_lossy().as_bytes());
    }
    found
}

fn search_games() -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            if ft.is_dir() {
                if depth > 0 {
                    walk(&p, depth - 1, out);
                }
            } else if is_oodle_name(&e.file_name().to_string_lossy()) {
                out.push(p);
            }
        }
    }
    for lib in crate::games::steam_libraries() {
        walk(&lib.join("steamapps").join("common"), 3, &mut found);
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(var) {
            walk(&PathBuf::from(pf).join("Epic Games"), 3, &mut found);
        }
    }
    let version = |p: &PathBuf| {
        let n = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let tail = n
            .strip_prefix("oo2core_")
            .or_else(|| n.rsplit_once(".so.").map(|(_, v)| v))
            .unwrap_or("");
        tail.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    };
    found.sort_by_key(|p| std::cmp::Reverse(version(p)));
    found.into_iter().next()
}

fn lib() -> Option<&'static Lib> {
    static L: OnceLock<Option<Lib>> = OnceLock::new();
    L.get_or_init(|| {
        let path = search()?;
        unsafe {
            let lib = libloading::Library::new(&path).ok()?;
            let decompress = *lib.get::<Decompress>(b"OodleLZ_Decompress\0").ok()?;
            let compress = lib.get::<Compress>(b"OodleLZ_Compress\0").ok().map(|s| *s);
            Some(Lib {
                _lib: lib,
                decompress,
                compress,
                path,
            })
        }
    })
    .as_ref()
}

#[allow(dead_code)]
pub fn location() -> Option<&'static Path> {
    lib().map(|l| l.path.as_path())
}

pub const MISSING: &str = "Cette sauvegarde utilise la compression Oodle (oo2core_*.dll), introuvable sur cet ordinateur. Installez un jeu utilisant Oodle (ex. Sekiro, Palworld, Hogwarts Legacy) ou définissez SAVEVAULT_OODLE.";

/// Décompresse un flux Oodle : utilise d'abord `oo2core` si disponible, sinon le décompresseur pur Rust `oozextract`.
pub fn decompress(src: &[u8], raw_len: usize) -> Option<Vec<u8>> {
    if raw_len > 256 * 1024 * 1024 {
        return None;
    }
    if let Some(l) = lib() {
        let mut out = vec![0u8; raw_len];
        let n = unsafe {
            (l.decompress)(
                src.as_ptr(),
                src.len() as i64,
                out.as_mut_ptr(),
                raw_len as i64,
                1,
                0,
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                0,
                3,
            )
        };
        if n == raw_len as i64 {
            return Some(out);
        }
    }
    // Repli pur Rust (Kraken/Mermaid/Selkie…) via oozextract
    let mut out = vec![0u8; raw_len];
    let mut ext = oozextract::Extractor::new();
    ext.read_from_slice(src, &mut out).ok()?;
    Some(out)
}

pub fn compress(src: &[u8]) -> Option<Vec<u8>> {
    let l = lib()?;
    let f = l.compress?;
    let cap = src.len() + 274 * (src.len() / 0x40000 + 2) + 64;
    let mut out = vec![0u8; cap];
    let n = unsafe {
        f(
            KRAKEN,
            src.as_ptr(),
            src.len() as i64,
            out.as_mut_ptr(),
            NORMAL,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
        )
    };
    if n <= 0 || n as usize > cap {
        return None;
    }
    out.truncate(n as usize);
    (decompress(&out, src.len()).as_deref() == Some(src)).then_some(out)
}
