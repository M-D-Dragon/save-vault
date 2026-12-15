//! Moteur headless d'édition multi-jeux intégré pour SaveVault.
//! Expose `formats` (décodage/ré-encodage 670+ jeux), `tree::TreeDoc` et `fmt`.

#![allow(dead_code, unused_imports)]

pub mod apollo;
pub mod fmt;
pub mod formats;
pub mod i18n;
pub mod oodle;
pub mod par;
pub mod pickle;
pub mod renpy_sign;
pub mod steamid;
pub mod tree;
pub mod xgp;

pub mod progress {
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Stage {
        Unpacking,
        Values,
    }

    static TOO_BIG: AtomicUsize = AtomicUsize::new(0);

    pub fn stage(_s: Stage) {}
    pub fn report(_done: u64, _total: u64) {}
    pub fn cancelled() -> bool {
        false
    }
    pub fn note_too_big(len: usize) {
        TOO_BIG.store(len, Ordering::Relaxed);
    }
    pub fn take_too_big() -> Option<usize> {
        let v = TOO_BIG.swap(0, Ordering::Relaxed);
        (v > 0).then_some(v)
    }
}

pub mod memory {
    pub fn tree_budget() -> u64 {
        512 << 20
    }
}

pub mod json_view {
    pub fn pointer_escape(key: &str) -> String {
        key.replace('~', "~0").replace('/', "~1")
    }
}

pub mod platform {
    use std::path::PathBuf;

    pub fn config_dir() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("SaveVault"))
    }

    pub fn steam_userdata_dirs() -> Vec<PathBuf> {
        let mut dirs_out = Vec::new();
        #[cfg(windows)]
        {
            if let Ok(out) = std::process::Command::new("reg")
                .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
                .output()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Some(pos) = line.find("REG_SZ") {
                        let p = line[pos + 6..].trim();
                        if !p.is_empty() {
                            let ud = PathBuf::from(p).join("userdata");
                            if ud.is_dir() && !dirs_out.contains(&ud) {
                                dirs_out.push(ud);
                            }
                        }
                    }
                }
            }
            for base in [
                r"C:\Program Files (x86)\Steam",
                r"C:\Program Files\Steam",
                r"D:\Steam",
                r"E:\Steam",
            ] {
                let ud = PathBuf::from(base).join("userdata");
                if ud.is_dir() && !dirs_out.contains(&ud) {
                    dirs_out.push(ud);
                }
            }
        }
        #[cfg(not(windows))]
        if let Some(home) = dirs::home_dir() {
            for rel in [
                ".local/share/Steam/userdata",
                ".steam/steam/userdata",
                "Library/Application Support/Steam/userdata",
            ] {
                let ud = home.join(rel);
                if ud.is_dir() && !dirs_out.contains(&ud) {
                    dirs_out.push(ud);
                }
            }
        }
        dirs_out
    }
}

pub mod games {
    use std::path::{Path, PathBuf};

    pub fn steam_libraries() -> Vec<PathBuf> {
        let mut out = Vec::new();
        for ud in crate::platform::steam_userdata_dirs() {
            if let Some(steam) = ud.parent().map(Path::to_path_buf) {
                if !out.contains(&steam) {
                    out.push(steam.clone());
                }
                for vdf in [
                    steam.join("steamapps").join("libraryfolders.vdf"),
                    steam.join("config").join("libraryfolders.vdf"),
                ] {
                    if let Ok(text) = std::fs::read_to_string(vdf) {
                        for line in text.lines() {
                            let t = line.trim();
                            if let Some(rest) = t.strip_prefix("\"path\"") {
                                let p = rest.trim().trim_matches('"').replace("\\\\", "\\");
                                let pb = PathBuf::from(p);
                                if pb.is_dir() && !out.contains(&pb) {
                                    out.push(pb);
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }
}

pub mod game_ui {
    pub fn words(key: &str) -> String {
        let mut out = String::new();
        let mut prev_lower = false;
        for c in key.chars() {
            if c == '_' {
                out.push(' ');
                prev_lower = false;
                continue;
            }
            if c.is_uppercase() && prev_lower {
                out.push(' ');
            }
            prev_lower = c.is_lowercase() || c.is_ascii_digit();
            out.push(c);
        }
        out
    }

    pub mod stardew {
        const NAMES: &str = include_str!("game_ui/stardew_names.tsv");
        const ITEMS: &str = include_str!("game_ui/stardew_items.tsv");

        pub fn offered(list: &str) -> Vec<String> {
            match list {
                "professions" => (0u8..30).map(|n| n.to_string()).collect(),
                "cooking" | "crafting" => NAMES
                    .lines()
                    .filter_map(|l| l.split_once('\t'))
                    .filter(|(k, _)| *k == list)
                    .map(|(_, n)| n.to_string())
                    .collect(),
                "fish" | "minerals" | "artifacts" => {
                    let kind = match list {
                        "fish" => "fish",
                        "minerals" => "mineral",
                        _ => "artifact",
                    };
                    ITEMS
                        .lines()
                        .filter_map(|l| l.split_once('\t'))
                        .filter(|(k, _)| *k == kind)
                        .filter_map(|(_, r)| r.split_once('\t'))
                        .map(|(id, _)| id.to_string())
                        .collect()
                }
                "mail" => [
                    "ccPantry",
                    "ccCraftsRoom",
                    "ccFishTank",
                    "ccBoilerRoom",
                    "ccVault",
                    "ccBulletin",
                    "ccIsComplete",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
                _ => vec![],
            }
        }
    }
}

pub fn set_language(code: &str) {
    i18n::set(Some(code));
}

pub fn open_bytes(
    path: Option<&std::path::Path>,
    raw: &[u8],
    password: Option<&str>,
    zip_entry: Option<&str>,
) -> formats::Decoded {
    let mut opts = match path {
        Some(p) => formats::Options::for_path(p),
        None => formats::Options::default(),
    };
    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        opts.password = Some(pw.to_string());
    }
    if let Some(ze) = zip_entry.filter(|z| !z.is_empty()) {
        opts.zip_entry = Some(ze.to_string());
    }
    formats::decode_with(raw, &opts)
}
