//! Détection des dossiers de sauvegarde : base de jeux connus + heuristique + dossiers perso.
//!
//! Ordre de priorité (le premier qui « réclame » un dossier gagne, les suivants l'ignorent) :
//!   1. `known_games.json` (noms propres, chemins exacts, jokers `*`, dossiers d'éditeur `each`)
//!   2. dossiers ajoutés à la main
//!   3. heuristique (voir `Scanner`) sur Documents, Documents publics, My Games, Saved Games,
//!      LocalLow, puis AppData (Roaming/Local) en mode strict.
//!
//! IMPORTANT : `save_path` est le dossier qui sera remplacé en bloc par « restaurer » et « importer ».
//! Changer le `save_path` d'un jeu déjà détecté rend ses anciens backups incohérents. C'est pourquoi les
//! racines historiques (My Games, Saved Games, LocalLow) gardent `descend = false`.

use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const KNOWN_DB: &str = include_str!("../known_games.json");

/// Extensions que l'éditeur sait lire/écrire.
pub const EDITABLE_EXT: &[&str] = &[
    "json", "ini", "sav", "save", "dat", "rpgsave", "rmmzsave", "es3", "sol", "gz",
];

/// Extensions qui ne peuvent être que des sauvegardes (signal fort).
const STRONG_EXT: &[&str] = &[
    "sav", "save", "sl2", "ess", "fos", "rsav", "sr", "savegame", "zsav", "srm", "sgd", "rpgsave",
    "rmmzsave", "es3", "sol", "gsave", "sve", "sav2",
];
/// Extensions génériques : signal faible, sauf si le nom du fichier contient « save » ou « slot ».
const DATA_EXT: &[&str] = &["dat", "bin", "data", "sd", "db", "profile"];
const SAVE_WORDS: &[&str] = &["save", "slot"];

/// Noms de sous-dossiers qui contiennent des sauvegardes (normalisés : minuscules, sans espaces ni tirets).
const STRONG_DIRS: &[&str] = &[
    "savedata", "saves", "save", "savegames", "savegame", "gamesaves", "gamesave", "savefiles",
    "savefile", "savedgames", "savedgame",
];
/// Noms plausibles mais ambigus (ex. « Profiles » existe aussi dans Firefox) : acceptés seulement en contexte de confiance.
const WEAK_DIRS: &[&str] = &["profiles", "profile", "players", "slots", "userdata"];

/// Dossiers d'éditeurs / studios : leurs sous-dossiers sont des jeux, jamais le dossier lui-même.
/// Comparaison sur le nom normalisé (voir `norm`).
const PUBLISHERS: &[&str] = &[
    "mygames", "koeitecmo", "tecmo", "omegaforce", "rockstargames", "electronicarts", "ea", "bioware",
    "nbgi", "bandainamco", "bandainamcoentertainment", "capcom", "sega", "atlus", "squareenix",
    "ubisoft", "bethesda", "cdprojektred", "klei", "paradoxinteractive", "warnerbros", "2k", "2kgames",
    "konami", "fromsoftware", "devolverdigital", "thqnordic", "focusentertainment", "larianstudios",
    "gearboxsoftware", "arcsystemworks", "spikechunsoft", "nisamerica", "xseed", "gust", "falcom",
    "nihonfalcom", "cygames", "marvelous", "idefactory", "humblebundle", "annapurnainteractive",
];

/// Dossiers à ne jamais considérer comme des jeux (Documents, Documents publics et AppData).
const IGNORED: &[&str] = &[
    "unity", "crashreports", "crashes", "temp", "cache", "logs", "microsoft", "nvidia", "socialclub",
    "launcher", "customofficetemplates", "powershell", "windowspowershell", "zoom", "adobe",
    "onenotenotebooks", "outlookfiles", "mymusic", "mypictures", "myvideos", "fax", "scanneddocuments",
    "sqlservermanagementstudio", "iisexpress", "pythonscripts", "arduino", "blender", "autodesk",
    "soundrecordings", "snagit", "virtualmachines", "systemvolumeinformation", "recyclebin",
];
const IGNORED_PREFIX: &[&str] = &["visualstudio", "sqlserver", "vmware", "jetbrains"];
/// Applications courantes de AppData à écarter en plus (l'heuristique y est déjà très stricte).
const IGNORED_APPDATA: &[&str] = &[
    "mozilla", "google", "discord", "slack", "spotify", "code", "npm", "pip", "packages", "programs",
    "steam", "epicgameslauncher", "battlenet", "ubisoftgamelauncher", "origin", "eadesktop", "riotgames",
    "opera", "operasoftware", "brave", "teamviewer", "whatsapp", "telegramdesktop", "python", "nuget",
    "docker", "comms", "connecteddevices", "d3dscache", "virtualstore", "apple", "dropbox", "onedrive",
    "obsstudio", "vlc", "skype", "teams", "msteams", "electron", "claude", "anthropic", "cursor",
    "gpucache", "publishers", "temp", "cache",
];

/// Garde-fous : nombre maximal de lectures de dossiers pour un scan complet.
const DIR_BUDGET: usize = 40_000;

#[derive(Deserialize)]
struct KnownGame {
    name: String,
    paths: Vec<String>,
    /// `true` : chaque sous-dossier de `paths` est un jeu (dossier d'éditeur, ex. KoeiTecmo).
    #[serde(default)]
    each: bool,
}

#[derive(Serialize, Clone)]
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

/* -------------------------------------------------------------------------- */
/*  Emplacements de l'utilisateur (injectables pour les tests)                */
/* -------------------------------------------------------------------------- */

#[derive(Default, Clone)]
pub struct Roots {
    pub documents: Option<PathBuf>,
    pub public_documents: Option<PathBuf>,
    pub saved_games: Option<PathBuf>,
    pub local_low: Option<PathBuf>,
    pub roaming: Option<PathBuf>,
    pub local: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

impl Roots {
    pub fn system() -> Self {
        let home = dirs::home_dir();
        Roots {
            documents: dirs::document_dir(),
            public_documents: dirs::public_dir().map(|p| p.join("Documents")),
            saved_games: home.as_ref().map(|h| h.join("Saved Games")),
            local_low: home.as_ref().map(|h| h.join("AppData").join("LocalLow")),
            roaming: dirs::config_dir(),
            local: dirs::data_local_dir(),
            home,
        }
    }

    fn token(&self, token: &str) -> Option<PathBuf> {
        match token {
            "Documents" => self.documents.clone(),
            "PublicDocuments" => self.public_documents.clone(),
            "AppData" => self.roaming.clone(),      // Roaming sous Windows
            "LocalAppData" => self.local.clone(),   // Local sous Windows
            "LocalLow" => self.local_low.clone(),
            "SavedGames" => self.saved_games.clone(),
            "Home" => self.home.clone(),
            _ => None,
        }
    }
}

/// Remplace un jeton `{Documents}`, `{AppData}`… par le vrai dossier de l'utilisateur.
/// Un segment `*` représente un sous-dossier quelconque (ex. l'identifiant Steam) :
/// un seul résultat → on l'utilise ; plusieurs → on renvoie le dossier parent (tous les profils) ;
/// aucun → `None`.
fn expand(roots: &Roots, template: &str) -> Option<PathBuf> {
    let end = template.find('}')?;
    let token = template.get(1..end)?;
    let rest = template[end + 1..].trim_start_matches(['/', '\\']);
    let mut cur = roots.token(token)?;
    for seg in rest.split(['/', '\\']).filter(|s| !s.is_empty()) {
        if seg == "*" {
            let kids = child_dirs(&cur);
            match kids.len() {
                0 => return None,
                1 => cur = kids.into_iter().next()?,
                _ => return Some(cur),
            }
        } else {
            cur.push(seg);
        }
    }
    Some(cur)
}

/* -------------------------------------------------------------------------- */
/*  Utilitaires                                                                */
/* -------------------------------------------------------------------------- */

#[derive(Default)]
struct Stats {
    files: usize,
    size: u64,
    modified: Option<u64>,
    editable: usize,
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
        let ext = ext_of(e.path());
        if EDITABLE_EXT.contains(&ext.as_str()) {
            s.editable += 1;
        }
    }
    s
}

/// Sous-dossiers réels (les liens/jonctions sont ignorés), triés par nom pour un résultat stable.
fn child_dirs(p: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else { return vec![] };
    let mut v: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map_or(false, |t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    v.sort_by_key(|p| dir_name(p).to_lowercase());
    v
}

fn dir_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase()).unwrap_or_default()
}

/// Minuscules, lettres et chiffres uniquement : « Saved Games », « saved_games » → « savedgames ».
fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn make_game(name: &str, path: &Path, source: &str, st: Stats) -> DetectedGame {
    DetectedGame {
        id: slugify(name),
        name: name.to_string(),
        save_path: path.to_string_lossy().into_owned(),
        source: source.into(),
        file_count: st.files,
        size_bytes: st.size,
        last_modified: st.modified,
        editable_count: st.editable,
    }
}

fn overlaps(claimed: &[PathBuf], p: &Path) -> bool {
    claimed.iter().any(|c| c.starts_with(p) || p.starts_with(c))
}

/* -------------------------------------------------------------------------- */
/*  Signaux : qu'est-ce qui ressemble à une sauvegarde ?                       */
/* -------------------------------------------------------------------------- */

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Sig {
    None,
    Weak,
    Strong,
}

fn file_sig(path: &Path) -> Sig {
    let ext = ext_of(path);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let named = SAVE_WORDS.iter().any(|w| stem.contains(w));
    if STRONG_EXT.contains(&ext.as_str()) {
        Sig::Strong
    } else if DATA_EXT.contains(&ext.as_str()) {
        if named { Sig::Strong } else { Sig::Weak }
    } else if ext.is_empty() && named {
        Sig::Strong
    } else {
        Sig::None
    }
}

fn is_steam_id(n: &str) -> bool {
    n.len() == 17 && n.starts_with("7656119") && n.bytes().all(|b| b.is_ascii_digit())
}

fn is_guid(n: &str) -> bool {
    n.len() == 36
        && n.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Un nom de dossier qui décrit la structure (« SAVEDATA », identifiant Steam…) plutôt qu'un jeu.
fn dir_sig(name: &str) -> Sig {
    if is_steam_id(name) || is_guid(name) {
        return Sig::Strong;
    }
    let n = norm(name);
    if STRONG_DIRS.contains(&n.as_str()) {
        Sig::Strong
    } else if WEAK_DIRS.contains(&n.as_str())
        || (n.len() >= 6 && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
        || (n.len() == 32 && n.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        Sig::Weak
    } else {
        Sig::None
    }
}

fn is_ignored(name: &str, extra: &[&str]) -> bool {
    let n = norm(name);
    n.is_empty()
        || IGNORED.contains(&n.as_str())
        || IGNORED_PREFIX.iter().any(|p| n.starts_with(p))
        || extra.contains(&n.as_str())
}

/// Réglages d'une racine de scan.
#[derive(Clone, Copy)]
struct Cfg {
    /// Accepte aussi les signaux faibles (.dat, .bin, « Profiles »…). Faux pour les dossiers « bruités ».
    weak_ok: bool,
    /// Se place dans le sous-dossier de sauvegardes (SAVEDATA, identifiant Steam) quand il est unique.
    descend: bool,
    max_depth: u8,
    /// Profondeur de recherche d'indices sous un dossier candidat.
    evidence_depth: usize,
    /// Les enfants directs de la racine sont des studios, pas des jeux (LocalLow).
    force_container: bool,
    extra_ignored: &'static [&'static str],
}

/* -------------------------------------------------------------------------- */
/*  Heuristique                                                                */
/* -------------------------------------------------------------------------- */

struct Scanner<'a> {
    claimed: &'a mut Vec<PathBuf>,
    games: &'a mut Vec<DetectedGame>,
    budget: usize,
}

impl Scanner<'_> {
    fn kids(&mut self, dir: &Path) -> Vec<PathBuf> {
        self.budget = self.budget.saturating_sub(1);
        child_dirs(dir)
    }

    /// Meilleur signal parmi les fichiers posés directement dans `dir`.
    fn direct_sig(&mut self, dir: &Path) -> Sig {
        self.budget = self.budget.saturating_sub(1);
        let Ok(rd) = std::fs::read_dir(dir) else { return Sig::None };
        let mut best = Sig::None;
        for e in rd.filter_map(|e| e.ok()).take(400) {
            if e.file_type().map_or(false, |t| t.is_file()) {
                best = best.max(file_sig(&e.path()));
                if best == Sig::Strong {
                    break;
                }
            }
        }
        best
    }

    fn has_any_file(&mut self, dir: &Path, depth: usize) -> bool {
        self.budget = self.budget.saturating_sub(1);
        WalkDir::new(dir)
            .min_depth(1)
            .max_depth(depth)
            .into_iter()
            .filter_map(|e| e.ok())
            .take(500)
            .any(|e| e.file_type().is_file())
    }

    /// Y a-t-il, sous `dir` (jusqu'à `depth` niveaux), un fichier ou un dossier qui ressemble à une sauvegarde ?
    fn has_evidence(&mut self, dir: &Path, depth: usize, weak_ok: bool) -> bool {
        self.budget = self.budget.saturating_sub(1);
        let accept = |s: Sig| s == Sig::Strong || (s == Sig::Weak && weak_ok);
        for e in WalkDir::new(dir)
            .min_depth(1)
            .max_depth(depth)
            .into_iter()
            .filter_map(|e| e.ok())
            .take(3000)
        {
            if !e.file_type().is_file() {
                continue;
            }
            let rel = e.path().strip_prefix(dir).unwrap_or(e.path());
            if let Some(parent) = rel.parent() {
                let structural = parent
                    .components()
                    .any(|c| accept(dir_sig(&c.as_os_str().to_string_lossy())));
                if structural {
                    return true;
                }
            }
            if accept(file_sig(e.path())) {
                return true;
            }
        }
        false
    }

    /// `dir` est-il lui-même un jeu ? Renvoie le dossier à sauvegarder :
    /// `dir`, ou (avec `descend`) son unique sous-dossier de sauvegardes.
    fn structural(&mut self, dir: &Path, kids: &[PathBuf], cfg: &Cfg, weak_ok: bool) -> Option<PathBuf> {
        let accept = |s: Sig| s == Sig::Strong || (s == Sig::Weak && weak_ok);
        if accept(self.direct_sig(dir)) {
            return Some(dir.to_path_buf());
        }
        let mut holders: Vec<&PathBuf> = Vec::new();
        for k in kids {
            if accept(dir_sig(&dir_name(k))) && self.has_any_file(k, 2) {
                holders.push(k);
            }
        }
        match holders.len() {
            0 => None,
            1 if cfg.descend => Some(holders[0].clone()),
            _ => Some(dir.to_path_buf()),
        }
    }

    fn push(&mut self, name: &str, path: PathBuf) -> bool {
        if overlaps(self.claimed, &path) {
            return false;
        }
        let st = stats(&path);
        if st.files == 0 {
            return false;
        }
        self.games.push(make_game(name.trim(), &path, "heuristic", st));
        self.claimed.push(path);
        true
    }

    fn scan_root(&mut self, root: &Path, cfg: &Cfg, skip: &[&str]) {
        for k in child_dirs(root) {
            let name = dir_name(&k);
            if skip.contains(&norm(&name).as_str()) || dir_sig(&name) != Sig::None {
                continue;
            }
            self.visit(&k, 1, cfg.weak_ok, cfg, cfg.force_container);
        }
    }

    fn visit_kids(&mut self, kids: &[PathBuf], depth: u8, weak_ok: bool, cfg: &Cfg) -> bool {
        let mut any = false;
        for k in kids {
            // « SAVEDATA », un identifiant Steam… ne sont jamais des jeux : ils décrivent la structure.
            if dir_sig(&dir_name(k)) != Sig::None {
                continue;
            }
            any |= self.visit(k, depth + 1, weak_ok, cfg, false);
        }
        any
    }

    /// Cherche des jeux dans `dir`. Renvoie `true` si au moins un jeu a été ajouté.
    fn visit(&mut self, dir: &Path, depth: u8, weak_ok: bool, cfg: &Cfg, force_container: bool) -> bool {
        if self.budget == 0 {
            return false;
        }
        let name = dir_name(dir);
        // Déjà réclamé (jeu connu / dossier perso) ou dossier système : on n'y touche pas.
        if is_ignored(&name, cfg.extra_ignored) || self.claimed.iter().any(|c| dir.starts_with(c)) {
            return false;
        }
        let kids = self.kids(dir);

        if force_container || PUBLISHERS.contains(&norm(&name).as_str()) {
            // Dossier d'éditeur ou de studio : ses sous-dossiers sont des jeux, et des jeux d'un éditeur connu
            // méritent qu'on accepte aussi les signaux faibles.
            return depth < cfg.max_depth && self.visit_kids(&kids, depth, true, cfg);
        }

        if let Some(path) = self.structural(dir, &kids, cfg, weak_ok) {
            return self.push(&name, path);
        }

        // Plusieurs sous-dossiers qui contiennent chacun des sauvegardes → dossier d'éditeur inconnu (ex. KoeiTecmo).
        if depth < cfg.max_depth {
            let mut with_saves = 0;
            for k in &kids {
                if dir_sig(&dir_name(k)) == Sig::None
                    && !is_ignored(&dir_name(k), cfg.extra_ignored)
                    && self.has_evidence(k, 2, weak_ok)
                {
                    with_saves += 1;
                }
            }
            if with_saves >= 2 {
                return self.visit_kids(&kids, depth, true, cfg);
            }
        }

        // Dernier recours : des sauvegardes plus profondes (Jeu/Data/Slot1/x.sav) → le dossier est le jeu.
        if self.has_evidence(dir, cfg.evidence_depth, weak_ok) {
            return self.push(&name, dir.to_path_buf());
        }
        false
    }
}

/* -------------------------------------------------------------------------- */
/*  Point d'entrée                                                             */
/* -------------------------------------------------------------------------- */

/// Scanne les emplacements standards + les dossiers ajoutés par l'utilisateur.
pub fn scan(extra_paths: &[String]) -> Result<Vec<DetectedGame>> {
    scan_with(&Roots::system(), extra_paths)
}

fn scan_with(roots: &Roots, extra_paths: &[String]) -> Result<Vec<DetectedGame>> {
    let db: Vec<KnownGame> = serde_json::from_str(KNOWN_DB)?;
    let mut games: Vec<DetectedGame> = Vec::new();
    let mut claimed: Vec<PathBuf> = Vec::new();

    // 1) Jeux connus
    // Le scanner sert aussi ici à retrouver le sous-dossier de sauvegardes (SAVEDATA, identifiant Steam) des dossiers « each ».
    let (mut no_claims, mut no_games) = (Vec::new(), Vec::new());
    let mut helper = Scanner { claimed: &mut no_claims, games: &mut no_games, budget: DIR_BUDGET };
    let each_cfg = Cfg { weak_ok: true, descend: true, max_depth: 1, evidence_depth: 3, force_container: false, extra_ignored: &[] };
    for g in &db {
        if g.each {
            for tpl in &g.paths {
                let Some(base) = expand(roots, tpl) else { continue };
                for kid in child_dirs(&base) {
                    if is_ignored(&dir_name(&kid), &[]) || overlaps(&claimed, &kid) {
                        continue;
                    }
                    // Même règle que l'heuristique : on se place dans SAVEDATA / l'identifiant Steam s'il est unique.
                    let kids = helper.kids(&kid);
                    let path = helper.structural(&kid, &kids, &each_cfg, true).unwrap_or_else(|| kid.clone());
                    let st = stats(&path);
                    if st.files > 0 {
                        games.push(make_game(&dir_name(&kid), &path, "known", st));
                        claimed.push(path);
                    }
                }
            }
            continue;
        }
        for tpl in &g.paths {
            let Some(p) = expand(roots, tpl) else { continue };
            if !p.is_dir() || overlaps(&claimed, &p) {
                continue;
            }
            let st = stats(&p);
            if st.files > 0 {
                games.push(make_game(&g.name, &p, "known", st));
                claimed.push(p);
                break;
            }
        }
    }

    // 2) Dossiers ajoutés manuellement
    for raw in extra_paths {
        let p = PathBuf::from(raw);
        if !p.is_dir() || claimed.iter().any(|c| c == &p) {
            continue;
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Jeu personnalisé".into());
        let st = stats(&p);
        games.push(make_game(&name, &p, "custom", st));
        claimed.push(p);
    }

    // 3) Heuristique
    let mut sc = Scanner { claimed: &mut claimed, games: &mut games, budget: DIR_BUDGET };

    // 3a) Racines historiques : chemin = dossier du jeu (descend = false), comme avant.
    let legacy = Cfg { weak_ok: true, descend: false, max_depth: 3, evidence_depth: 5, force_container: false, extra_ignored: &[] };
    if let Some(docs) = &roots.documents {
        sc.scan_root(&docs.join("My Games"), &legacy, &[]);
    }
    if let Some(sg) = &roots.saved_games {
        sc.scan_root(sg, &legacy, &[]);
    }
    if let Some(ll) = &roots.local_low {
        sc.scan_root(ll, &Cfg { force_container: true, ..legacy }, &[]);
    }

    // 3b) Documents et Documents publics : très fréquenté par les jeux (Spider-Man, KoeiTecmo…) mais aussi
    //     par tout le reste → signaux forts uniquement, sauf dans un dossier d'éditeur.
    let docs_cfg = Cfg { weak_ok: false, descend: true, max_depth: 3, evidence_depth: 3, force_container: false, extra_ignored: &[] };
    for root in [&roots.documents, &roots.public_documents].into_iter().flatten() {
        sc.scan_root(root, &docs_cfg, &["mygames"]);
    }

    // 3c) AppData (Roaming puis Local) : mode strict, beaucoup de bruit.
    let appdata = Cfg { weak_ok: false, descend: true, max_depth: 2, evidence_depth: 2, force_container: false, extra_ignored: IGNORED_APPDATA };
    for root in [&roots.roaming, &roots.local].into_iter().flatten() {
        sc.scan_root(root, &appdata, &[]);
    }

    // Identifiants uniques (deux jeux de même nom → suffixe)
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for g in games.iter_mut() {
        let n = seen.entry(g.id.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            g.id = format!("{}-{}", g.id, n);
        }
    }
    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(games)
}

/* -------------------------------------------------------------------------- */
/*  Tests : faux profil utilisateur qui reproduit de vrais cas                 */
/* -------------------------------------------------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!("savevault-test-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Fixture(root)
        }
        fn file(&self, rel: &str) {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        fn roots(&self) -> Roots {
            Roots {
                documents: Some(self.0.join("Documents")),
                public_documents: Some(self.0.join("Public/Documents")),
                saved_games: Some(self.0.join("Saved Games")),
                local_low: Some(self.0.join("AppData/LocalLow")),
                roaming: Some(self.0.join("AppData/Roaming")),
                local: Some(self.0.join("AppData/Local")),
                home: Some(self.0.clone()),
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn find<'a>(games: &'a [DetectedGame], name: &str) -> &'a DetectedGame {
        games
            .iter()
            .find(|g| g.name == name)
            .unwrap_or_else(|| panic!("jeu « {name} » non détecté. Détectés : {:?}", games.iter().map(|g| &g.name).collect::<Vec<_>>()))
    }
    fn ends(g: &DetectedGame, tail: &str) -> bool {
        g.save_path.replace('\\', "/").ends_with(tail)
    }

    #[test]
    fn known_db_parses() {
        let db: Vec<KnownGame> = serde_json::from_str(KNOWN_DB).unwrap();
        assert!(db.len() > 20);
    }

    #[test]
    fn spider_man_steam_id_folder() {
        let f = Fixture::new("spidey");
        f.file("Documents/Marvel's Spider-Man Remastered/76561199859097845/slot.dat");
        let games = scan_with(&f.roots(), &[]).unwrap();
        let g = find(&games, "Marvel's Spider-Man Remastered");
        assert!(ends(g, "Marvel's Spider-Man Remastered/76561199859097845"), "{}", g.save_path);
        assert_eq!(g.source, "known");
    }

    #[test]
    fn spider_man_two_accounts_uses_game_folder() {
        let f = Fixture::new("spidey2");
        f.file("Documents/Marvel's Spider-Man Remastered/76561199859097845/a.dat");
        f.file("Documents/Marvel's Spider-Man Remastered/76561198000000001/a.dat");
        let games = scan_with(&f.roots(), &[]).unwrap();
        let g = find(&games, "Marvel's Spider-Man Remastered");
        assert!(ends(g, "Documents/Marvel's Spider-Man Remastered"), "{}", g.save_path);
    }

    #[test]
    fn unknown_steam_id_game_found_by_heuristic() {
        let f = Fixture::new("steamid");
        f.file("Documents/Some Unknown Game/76561199859097845/progress.bin");
        let games = scan_with(&f.roots(), &[]).unwrap();
        let g = find(&games, "Some Unknown Game");
        assert_eq!(g.source, "heuristic");
        assert!(ends(g, "Some Unknown Game/76561199859097845"), "{}", g.save_path);
    }

    #[test]
    fn koei_tecmo_publisher_folder() {
        let f = Fixture::new("koei");
        f.file("Documents/KoeiTecmo/Attack on Titan2_AOT2/SAVEDATA/slot0.bin");
        f.file("Documents/KoeiTecmo/FAIRY TAIL 2/system.xyz");
        f.file("Documents/KoeiTecmo/NIOH/SAVEDATA/a.bin");
        let games = scan_with(&f.roots(), &[]).unwrap();
        assert!(games.iter().all(|g| g.name != "KoeiTecmo"), "l'éditeur ne doit pas être un jeu");
        let aot = find(&games, "Attack on Titan 2");
        assert!(ends(aot, "Attack on Titan2_AOT2/SAVEDATA"), "{}", aot.save_path);
        let ft = find(&games, "Fairy Tail 2");
        assert!(ends(ft, "KoeiTecmo/FAIRY TAIL 2"), "{}", ft.save_path);
        // jeu inconnu de la base : trouvé par l'heuristique (dossier d'éditeur → « each »)
        let nioh = find(&games, "NIOH");
        assert!(ends(nioh, "KoeiTecmo/NIOH/SAVEDATA"), "{}", nioh.save_path);
    }

    #[test]
    fn unknown_publisher_with_two_games_is_split() {
        let f = Fixture::new("pub");
        f.file("Documents/MysteryStudio/GameA/SAVEDATA/a.bin");
        f.file("Documents/MysteryStudio/GameB/save1.sav");
        f.file("Documents/MysteryStudio/GameC/notes.dat"); // frère d'un jeu confirmé → signal faible accepté
        let games = scan_with(&f.roots(), &[]).unwrap();
        assert!(games.iter().all(|g| g.name != "MysteryStudio"));
        assert!(ends(find(&games, "GameA"), "GameA/SAVEDATA"));
        assert!(ends(find(&games, "GameB"), "MysteryStudio/GameB"));
        find(&games, "GameC");
    }

    #[test]
    fn listed_publisher_with_a_single_game_is_not_the_game() {
        let f = Fixture::new("single");
        f.file("Documents/Capcom/Solo Game/SAVEDATA/a.bin");
        f.file("Documents/SEGA/Weak Game/progress.dat"); // signal faible accepté chez un éditeur connu
        let games = scan_with(&f.roots(), &[]).unwrap();
        assert!(games.iter().all(|g| g.name != "Capcom" && g.name != "SEGA"), "{:?}", games.iter().map(|g| &g.name).collect::<Vec<_>>());
        assert!(ends(find(&games, "Solo Game"), "Solo Game/SAVEDATA"));
        assert!(ends(find(&games, "Weak Game"), "SEGA/Weak Game"));
    }

    #[test]
    fn plain_game_folder_and_deep_saves() {
        let f = Fixture::new("plain");
        f.file("Documents/LoneGame/quicksave.sav");
        f.file("Documents/Deep Game/Data/Slot1/game.sav");
        let games = scan_with(&f.roots(), &[]).unwrap();
        assert!(ends(find(&games, "LoneGame"), "Documents/LoneGame"));
        assert!(ends(find(&games, "Deep Game"), "Documents/Deep Game"));
    }

    #[test]
    fn ordinary_documents_are_not_games() {
        let f = Fixture::new("noise");
        f.file("Documents/Zoom/cache.dat");
        f.file("Documents/Custom Office Templates/a.dotx");
        f.file("Documents/Projects/notes.docx");
        f.file("Documents/Projects/export.dat"); // signal faible hors contexte de confiance
        f.file("Documents/Visual Studio 2022/Settings/save.sav");
        f.file("Documents/Invoices/2024/facture.pdf");
        let games = scan_with(&f.roots(), &[]).unwrap();
        assert!(games.is_empty(), "faux positifs : {:?}", games.iter().map(|g| &g.name).collect::<Vec<_>>());
    }

    #[test]
    fn legacy_roots_keep_game_folder_as_save_path() {
        let f = Fixture::new("legacy");
        f.file("Documents/My Games/Foo/profile.dat");
        f.file("Documents/My Games/Bar/Saves/a.xyz");
        f.file("Saved Games/Lantern Drift/slot1.sav");
        f.file("AppData/LocalLow/SomeStudio/PixelGame/data.dat");
        let games = scan_with(&f.roots(), &[]).unwrap();
        assert!(ends(find(&games, "Foo"), "My Games/Foo"));
        assert!(ends(find(&games, "Bar"), "My Games/Bar"), "pas de descente dans Saves/ pour les racines historiques");
        assert!(ends(find(&games, "Lantern Drift"), "Saved Games/Lantern Drift"));
        assert!(ends(find(&games, "PixelGame"), "SomeStudio/PixelGame"));
        assert!(games.iter().all(|g| g.name != "SomeStudio"));
    }

    #[test]
    fn appdata_is_strict() {
        let f = Fixture::new("appdata");
        f.file("AppData/Roaming/Mozilla/Firefox/Profiles/abc.default/prefs.dat");
        f.file("AppData/Roaming/SomeApp/config.dat");
        f.file("AppData/Roaming/RoamingGame/slot1.sav");
        f.file("AppData/Local/LocalGame/SaveGames/a.bin");
        let games = scan_with(&f.roots(), &[]).unwrap();
        let names: Vec<_> = games.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["LocalGame", "RoamingGame"], "détectés : {names:?}");
        assert!(ends(find(&games, "LocalGame"), "LocalGame/SaveGames"));
    }

    #[test]
    fn known_games_win_and_are_not_duplicated() {
        let f = Fixture::new("dupe");
        f.file("AppData/Roaming/EldenRing/76561199859097845/ER0000.sl2");
        f.file("Documents/Rockstar Games/GTA V/Profiles/ABCDEF12/pc.dat");
        let games = scan_with(&f.roots(), &[]).unwrap();
        assert_eq!(games.iter().filter(|g| g.name == "Elden Ring").count(), 1);
        assert!(games.iter().all(|g| g.name != "EldenRing"));
        assert_eq!(games.iter().filter(|g| g.save_path.contains("GTA V")).count(), 1);
        assert_eq!(find(&games, "Grand Theft Auto V").source, "known");
    }

    #[test]
    fn custom_folder_is_reported_and_claims_its_path() {
        let f = Fixture::new("custom");
        f.file("Documents/Deep Game/x/slot1.sav");
        let custom = f.0.join("Documents/Deep Game").to_string_lossy().into_owned();
        let games = scan_with(&f.roots(), &[custom]).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].source, "custom");
    }

    #[test]
    fn wildcard_expansion() {
        let f = Fixture::new("wild");
        f.file("Documents/G/111/a");
        let r = f.roots();
        assert!(expand(&r, "{Documents}/G/*").unwrap().ends_with("111"));
        f.file("Documents/G/222/a");
        assert!(expand(&r, "{Documents}/G/*").unwrap().ends_with("G"));
        assert!(expand(&r, "{Documents}/Missing/*").is_none());
    }

    #[test]
    fn ids_are_unique() {
        let f = Fixture::new("ids");
        f.file("Documents/Twin/a.sav");
        f.file("AppData/Roaming/Twin/a.sav");
        let games = scan_with(&f.roots(), &[]).unwrap();
        let mut ids: Vec<_> = games.iter().map(|g| g.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), games.len());
    }
}
