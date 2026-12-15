//! Écrans de jeux pilotés par tables (`specs*.rs` + `data/games/*.toml`) en mode headless.
//! Fournit la détection exacte du jeu, la résolution des pointeurs (`/@hash`, `/=name`, `/**/?name`),
//! les sections/listes/tables avec noms lisibles des objets, et la synchronisation des champs miroirs.

use crate::i18n::{tr, tr_any};
use crate::tree::TreeDoc;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

pub mod choices;
pub mod defs;
mod hardpc_specs;
mod n64_specs;
mod new_specs;
mod ps2_specs;
mod ps_specs;
mod retro_specs;
mod spec_texts;
mod specs;
mod specs_more;
mod specs_np3;
mod words;

pub use specs::SPECS;

/// Toutes les fiches : tables principales, compléments, puis `data/games/*.toml`.
pub fn all() -> &'static [&'static Spec] {
    static ALL: std::sync::OnceLock<Vec<&'static Spec>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<&'static Spec> = SPECS
            .iter()
            .chain(specs_more::MORE.iter())
            .chain(specs_np3::NP3.iter())
            .collect();
        all.extend(
            defs::load()
                .into_iter()
                .map(|s| &*Box::leak(Box::new(s))),
        );
        all
    })
}

pub struct Section {
    pub title: &'static str,
    pub rows: &'static [(&'static str, &'static str)],
}

#[allow(dead_code)]
pub enum Shape {
    Array {
        id_key: &'static str,
        qty_keys: &'static [&'static str],
        empty: &'static [&'static str],
    },
    Map,
    Records {
        qty_key: &'static str,
    },
}

pub struct Max {
    pub ids: &'static [&'static str],
    pub cap: i64,
    pub caps: &'static [(&'static str, i64)],
    pub estimate: bool,
    pub label: &'static str,
    pub about: &'static str,
}

pub struct List {
    pub title: &'static str,
    pub path: &'static str,
    pub shape: Shape,
    pub names: &'static [(&'static str, &'static str)],
    pub max: Option<Max>,
}

pub struct Table {
    pub title: &'static str,
    pub path: &'static str,
    pub name: &'static [&'static str],
    pub cols: &'static [(&'static str, &'static str)],
    pub only: &'static [&'static str],
    pub names: &'static [(&'static str, &'static str)],
}

pub struct Spec {
    pub name: &'static str,
    pub tab: &'static str,
    pub accent: (u8, u8, u8),
    pub kind: Option<&'static str>,
    pub markers: &'static [&'static str],
    pub subtitle: &'static str,
    pub tiles: &'static [(&'static str, &'static str)],
    pub sections: &'static [Section],
    pub lists: &'static [List],
    pub tables: &'static [Table],
}

impl Spec {
    pub fn matches(&self, kind: &str, root: &Value) -> bool {
        let kind_ok = match self.kind {
            Some(k) => kind == k,
            None => kind == "JSON",
        };
        kind_ok
            && self
                .markers
                .iter()
                .all(|m| root.pointer(&resolve(root, m)).is_some())
    }
}

pub fn detect(kind: &str, root: &Value) -> Option<u16> {
    all()
        .iter()
        .position(|s| s.matches(kind, root))
        .map(|i| i as u16)
}

pub fn game_name(i: u16) -> &'static str {
    all()[i as usize].name
}

pub fn tab_label(i: u16) -> &'static str {
    all()[i as usize].tab
}

static HASH_KEYS: [&str; 2] = ["_Hash", "Hash"];

pub fn resolve(root: &Value, p: &str) -> String {
    if !p.contains("/@") && !p.contains("/=") && !p.contains("/**/") {
        return p.to_string();
    }
    if p.contains("/**/") {
        return deep::resolve_cached(root, p);
    }
    resolve_steps(root, p)
}

fn resolve_steps(root: &Value, p: &str) -> String {
    let mut out = String::new();
    let mut cur = Some(root);
    let segs: Vec<&str> = p.split('/').skip(1).collect();
    let mut i = 0;
    while i < segs.len() {
        let seg = segs[i];
        if seg == "**" {
            let Some(next) = segs.get(i + 1) else {
                return "/\u{0}no such entry".to_string();
            };
            let (key, stop) = match next.strip_prefix('?') {
                Some(k) => (k, true),
                None => (*next, false),
            };
            let key = key.replace("~1", "/").replace("~0", "~");
            let Some((path, found)) = cur.and_then(|c| deep::find(c, &key, 0)) else {
                return "/\u{0}no such entry".to_string();
            };
            for k in path {
                out.push('/');
                out.push_str(&k);
            }
            cur = Some(found);
            i += if stop { 2 } else { 1 };
            continue;
        }
        let seg = match (seg.strip_prefix('@').and_then(|h| h.parse::<u64>().ok()), cur) {
            (Some(h), Some(Value::Array(a))) => match a.iter().position(|e| {
                HASH_KEYS
                    .iter()
                    .any(|k| e.get(*k).and_then(Value::as_u64) == Some(h))
            }) {
                Some(idx) => idx.to_string(),
                None => return "/\u{0}no such entry".to_string(),
            },
            (None, Some(Value::Array(a))) if seg.starts_with('=') => {
                match a.iter().position(|e| {
                    ["key", "Key", "@key", "@identifier", "@xsi:type", "SaveGuid"]
                        .iter()
                        .any(|k| match e.get(*k) {
                            Some(Value::String(t)) => t == &seg[1..],
                            Some(n @ Value::Number(_)) => n.to_string() == seg[1..],
                            _ => false,
                        })
                }) {
                    Some(idx) => idx.to_string(),
                    None => return "/\u{0}no such entry".to_string(),
                }
            }
            _ => seg.to_string(),
        };
        cur = match cur {
            Some(Value::Array(a)) => seg.parse::<usize>().ok().and_then(|idx| a.get(idx)),
            Some(v) => v.get(seg.replace("~1", "/").replace("~0", "~")),
            None => None,
        };
        out.push('/');
        out.push_str(&seg);
        i += 1;
    }
    out
}

mod deep {
    use serde_json::Value;
    use std::cell::RefCell;
    use std::collections::HashMap;

    const MAX_DEPTH: usize = 64;

    pub(super) fn find<'a>(
        v: &'a Value,
        key: &str,
        depth: usize,
    ) -> Option<(Vec<String>, &'a Value)> {
        if depth > MAX_DEPTH {
            return None;
        }
        match v {
            Value::Object(m) => {
                if m.contains_key(key) {
                    return Some((vec![], v));
                }
                m.iter().find_map(|(k, c)| {
                    find(c, key, depth + 1).map(|(mut p, f)| {
                        p.insert(0, crate::json_view::pointer_escape(k));
                        (p, f)
                    })
                })
            }
            Value::Array(a) => a.iter().enumerate().find_map(|(idx, c)| {
                find(c, key, depth + 1).map(|(mut p, f)| {
                    p.insert(0, idx.to_string());
                    (p, f)
                })
            }),
            _ => None,
        }
    }

    fn fingerprint(root: &Value) -> (usize, u64) {
        use std::hash::{Hash, Hasher};
        fn walk(
            v: &Value,
            depth: usize,
            h: &mut std::collections::hash_map::DefaultHasher,
            n: &mut usize,
        ) {
            *n += 1;
            match v {
                Value::Object(o) => {
                    o.len().hash(h);
                    if depth < 3 {
                        for (k, c) in o {
                            k.hash(h);
                            walk(c, depth + 1, h, n);
                        }
                    }
                }
                Value::Array(a) => {
                    a.len().hash(h);
                    if depth < 3 {
                        a.iter().for_each(|c| walk(c, depth + 1, h, n));
                    }
                }
                _ => {}
            }
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut n = 0;
        walk(root, 0, &mut h, &mut n);
        (n, h.finish())
    }

    thread_local! {
        static CACHE: RefCell<HashMap<(usize, (usize, u64), String), String>> = RefCell::new(HashMap::new());
    }

    pub(super) fn resolve_cached(root: &Value, p: &str) -> String {
        let key = (root as *const Value as usize, fingerprint(root), p.to_string());
        if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
            if hit.starts_with("/\u{0}") || root.pointer(&hit).is_some() {
                return hit;
            }
        }
        let out = super::resolve_steps(root, p);
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if c.len() > 4096 {
                c.clear();
            }
            c.insert(key, out.clone());
        });
        out
    }
}

fn cell_path(t_path: &str, key: &str, k: &str) -> String {
    if key.is_empty() {
        format!("{t_path}{k}")
    } else {
        format!("{t_path}/{key}{k}")
    }
}

fn qty_path(base: &str, i: usize, key: &str) -> String {
    if key.starts_with('/') {
        return format!("{base}/{i}{key}");
    }
    format!("{base}/{i}/{}", crate::json_view::pointer_escape(key))
}

fn field<'a>(e: &'a Value, key: &str) -> Option<&'a Value> {
    if key.starts_with('/') {
        e.pointer(key)
    } else {
        e.get(key)
    }
}

fn list_entries(root: &Value, l: &List) -> Vec<(String, String, Vec<String>)> {
    let path = resolve(root, l.path);
    let l_path = path.as_str();
    let Some(v) = root.pointer(l_path) else {
        return vec![];
    };
    match (&l.shape, v) {
        (
            Shape::Array {
                id_key,
                qty_keys,
                empty,
            },
            Value::Array(a),
        ) => a
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let id = match field(e, id_key)? {
                    Value::String(s) => s.clone(),
                    n => n
                        .as_i64()
                        .map(|n| n.to_string())
                        .or_else(|| n.as_f64().map(|f| f.to_string()))?,
                };
                if empty.contains(&id.as_str()) {
                    return None;
                }
                field(e, qty_keys[0])?.as_f64()?;
                let primary = qty_path(l_path, i, qty_keys[0]);
                let mut mirrors = Vec::new();
                for k in qty_keys.iter().skip(1) {
                    let mp = qty_path(l_path, i, k);
                    if root.pointer(&mp).is_some() {
                        mirrors.push(mp);
                    }
                }
                Some((id, primary, mirrors))
            })
            .collect(),
        (Shape::Map, Value::Object(m)) => m
            .iter()
            .filter(|(k, v)| v.is_number() && k.as_str() != "@c")
            .map(|(k, _)| {
                (
                    k.clone(),
                    format!("{}/{}", l_path, crate::json_view::pointer_escape(k)),
                    Vec::new(),
                )
            })
            .collect(),
        (Shape::Records { qty_key }, Value::Object(m)) => m
            .iter()
            .filter(|(_, v)| v.get(*qty_key).is_some_and(|n| n.is_number()))
            .map(|(k, _)| {
                (
                    k.clone(),
                    format!(
                        "{}/{}/{}",
                        l_path,
                        crate::json_view::pointer_escape(k),
                        crate::json_view::pointer_escape(qty_key)
                    ),
                    Vec::new(),
                )
            })
            .collect(),
        _ => vec![],
    }
}

fn name_of(l: &List, id: &str) -> String {
    if l.names.is_empty() && (matches!(l.shape, Shape::Map) || id.parse::<f64>().is_err()) {
        return id.to_string();
    }
    l.names.iter().find(|(i, _)| *i == id).map_or_else(
        || {
            if id.parse::<f64>().is_ok() {
                format!("Item {id}")
            } else {
                id.to_string()
            }
        },
        |(_, n)| n.to_string(),
    )
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(c);
                        it.next();
                    }
                    n
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let o = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

fn table_row_name(t: &Table, name: String) -> String {
    if let Some((_, n)) = t.names.iter().find(|(id, _)| *id == name) {
        return n.to_string();
    }
    if t.names.is_empty() {
        return name;
    }
    let parts: Vec<&str> = name
        .split(' ')
        .filter(|p| !matches!(*p, "0" | "-1"))
        .collect();
    match parts.as_slice() {
        [id] if id.parse::<i64>().is_ok() => format!("Item {id}"),
        _ => name,
    }
}

fn only_keeps(only: &[&str], names: &[&str]) -> bool {
    let mut keep = only.iter().filter(|o| !o.starts_with('!')).peekable();
    !only
        .iter()
        .any(|o| o.strip_prefix('!').is_some_and(|x| names.contains(&x)))
        && (keep.peek().is_none() || keep.any(|o| names.contains(o)))
}

fn text_at(root: &Value, p: &str) -> Option<String> {
    match root.pointer(p)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn tr_text(s: &str) -> String {
    let t = tr_any(s);
    if t.is_empty() {
        s.to_string()
    } else {
        t.to_string()
    }
}

/// Champ curaté issu d'une `Spec` (pointeur résolu dans `TreeDoc::view`).
#[derive(Clone, Debug)]
pub struct SpecField {
    pub label: String,
    pub pointer: String,
}

/// Section curatée prête pour l'éditeur SaveVault.
#[derive(Clone, Debug)]
pub struct SpecSection {
    pub title: String,
    pub fields: Vec<SpecField>,
}

/// Vue complète matérialisée pour une sauvegarde reconnue par une `Spec`.
#[derive(Clone, Debug)]
pub struct SpecView {
    pub game_name: &'static str,
    pub subtitle: String,
    pub sections: Vec<SpecSection>,
}

/// Matérialise les sections, tuiles, choix, listes d'objets (nommées) et tableaux d'une `Spec`.
pub fn extract_spec_view(idx: u16, root: &Value) -> SpecView {
    let s = all()[idx as usize];
    let mut sections_out: Vec<SpecSection> = Vec::new();
    let mut emitted_ptrs: HashSet<String> = HashSet::new();

    // Choix nommés (difficulté, etc.)
    let picks: Vec<&choices::Choice> = choices::CHOICES
        .iter()
        .filter(|c| c.spec == s.name && root.pointer(&resolve(root, c.ptr)).is_some())
        .collect();
    if !picks.is_empty() {
        let mut fields = Vec::new();
        for c in &picks {
            let p = resolve(root, c.ptr);
            if root.pointer(&p).is_some() && emitted_ptrs.insert(p.clone()) {
                let levels = c
                    .levels
                    .iter()
                    .map(|(lbl, val)| format!("{val}={}", tr(lbl)))
                    .collect::<Vec<_>>()
                    .join(", ");
                fields.push(SpecField {
                    label: format!("{} ({levels})", c.caption),
                    pointer: p,
                });
            }
        }
        if !fields.is_empty() {
            sections_out.push(SpecSection {
                title: "Difficulty".to_string(),
                fields,
            });
        }
    }

    // Sections définies par la Spec
    for sec in s.sections {
        let mut fields = Vec::new();
        for (label, raw_ptr) in sec.rows {
            let p = resolve(root, raw_ptr);
            if let Some(v) = root.pointer(&p) {
                if is_scalar_value(v) && emitted_ptrs.insert(p.clone()) {
                    fields.push(SpecField {
                        label: (*label).to_string(),
                        pointer: p,
                    });
                }
            }
        }
        if !fields.is_empty() {
            sections_out.push(SpecSection {
                title: sec.title.to_string(),
                fields,
            });
        }
    }

    // Tuiles non déjà présentes dans les sections
    let mut tile_fields = Vec::new();
    for (cap, raw_ptr) in s.tiles {
        let p = resolve(root, raw_ptr);
        if let Some(v) = root.pointer(&p) {
            if is_scalar_value(v) && emitted_ptrs.insert(p.clone()) {
                tile_fields.push(SpecField {
                    label: (*cap).to_string(),
                    pointer: p,
                });
            }
        }
    }
        if !tile_fields.is_empty() {
        sections_out.insert(
            0,
            SpecSection {
                title: s.tab.to_string(),
                fields: tile_fields,
            },
        );
    }

    // Listes nommées (matériaux, objets, cadeaux…)
    let mut list_sections = Vec::new();
    for l in s.lists {
        let entries = list_entries(root, l);
        if entries.is_empty() {
            continue;
        }
        let mut named: Vec<(String, String, bool)> = entries
            .into_iter()
            .map(|(id, p, _)| {
                let unnamed = !l.names.is_empty()
                    && id.parse::<f64>().is_ok()
                    && !l.names.iter().any(|(i, _)| *i == id);
                let disp = name_of(l, &id);
                let full = if disp != id && !id.is_empty() {
                    format!("{disp} ({id})")
                } else {
                    disp
                };
                (full, p, unnamed)
            })
            .collect();
        named.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| natural_cmp(&a.0, &b.0)));

        let mut fields = Vec::new();
        for (label, p, _) in named {
            if emitted_ptrs.insert(p.clone()) {
                fields.push(SpecField { label, pointer: p });
            }
        }
        if !fields.is_empty() {
            list_sections.push(SpecSection {
                title: l.title.to_string(),
                fields,
            });
        }
    }

    // Tableaux (personnages, équipements, compétences…)
    let mut table_sections = Vec::new();
    for t in s.tables {
        let t_path = resolve(root, t.path);
        let t_path = t_path.as_str();
        let rows: Vec<(String, String)> = match root.pointer(t_path) {
            Some(Value::Array(a)) => (0..a.len()).map(|i| (i.to_string(), String::new())).collect(),
            Some(Value::Object(o))
                if !o.is_empty() && o.iter().all(|(k, v)| v.is_object() && !k.starts_with('@')) =>
            {
                o.keys()
                    .map(|k| (crate::json_view::pointer_escape(k), k.clone()))
                    .collect()
            }
            Some(Value::Object(o))
                if !o.keys().any(|k| k.starts_with('@')) && o.values().any(Value::is_object) =>
            {
                o.iter()
                    .filter(|(_, v)| v.is_object())
                    .map(|(k, _)| (crate::json_view::pointer_escape(k), k.clone()))
                    .collect()
            }
            Some(Value::Object(o)) if o.keys().any(|k| k.starts_with('@')) => {
                vec![(String::new(), String::new())]
            }
            _ => Vec::new(),
        };

        let mut fields = Vec::new();
        for (r_idx, (key, key_name)) in rows.into_iter().enumerate() {
            let raw = if t.name.is_empty() {
                key_name.clone()
            } else {
                t.name
                    .iter()
                    .filter_map(|k| text_at(root, &resolve(root, &cell_path(t_path, &key, k))))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let shown = choices::lookup_name(root, s.name, t.path, &raw).unwrap_or_else(|| raw.clone());
            let row_label = table_row_name(t, shown);
            if !only_keeps(t.only, &[&raw, &row_label]) {
                continue;
            }
            let row_disp = if row_label.is_empty() {
                format!("#{}", r_idx + 1)
            } else {
                row_label
            };
            for (col_h, col_k) in t.cols {
                let p = resolve(root, &cell_path(t_path, &key, col_k));
                if let Some(v) = root.pointer(&p) {
                    if is_scalar_value(v) && emitted_ptrs.insert(p.clone()) {
                        let label = if t.cols.len() == 1 {
                            format!("{row_disp} ({col_h})")
                        } else {
                            format!("{row_disp} — {col_h}")
                        };
                        fields.push(SpecField { label, pointer: p });
                    }
                }
            }
        }
        if !fields.is_empty() {
            table_sections.push(SpecSection {
                title: t.title.to_string(),
                fields,
            });
        }
    }

    if s.kind == Some(crate::fmt::aot::KIND2) {
        sections_out.extend(list_sections);
        sections_out.extend(table_sections);
    } else {
        sections_out.extend(table_sections);
        sections_out.extend(list_sections);
    }

    SpecView {
        game_name: s.name,
        subtitle: tr_text(s.subtitle),
        sections: sections_out,
    }
}

fn is_scalar_value(v: &Value) -> bool {
    matches!(v, Value::Bool(_) | Value::Number(_) | Value::String(_))
}

/// Collecte les paires `(pointer_cible, nouvelle_valeur)` pour les miroirs d'une `Spec`.
pub fn collect_mirror_updates(
    kind: &str,
    view: &Value,
    edited_pointers: &[String],
) -> Vec<(String, Value)> {
    let Some(idx) = detect(kind, view) else {
        return Vec::new();
    };
    let s = all()[idx as usize];
    let edited: HashSet<&str> = edited_pointers.iter().map(String::as_str).collect();
    let mut updates = Vec::new();

    for (spec_name, from, to) in choices::MIRRORS {
        if *spec_name == s.name {
            let from_p = resolve(view, from);
            let to_p = resolve(view, to);
            if edited.contains(from_p.as_str()) {
                if let Some(val) = view.pointer(&from_p).cloned() {
                    if view.pointer(&to_p) != Some(&val) {
                        updates.push((to_p, val));
                    }
                }
            }
        }
    }

    for l in s.lists {
        if !matches!(l.shape, Shape::Array { .. }) {
            continue;
        }
        for (_, primary, copies) in list_entries(view, l) {
            if copies.is_empty() || !edited.contains(primary.as_str()) {
                continue;
            }
            if let Some(val) = view.pointer(&primary).cloned() {
                for cp in copies {
                    if view.pointer(&cp) != Some(&val) {
                        updates.push((cp, val.clone()));
                    }
                }
            }
        }
    }
    updates
}

/// Propage les valeurs miroirs (`choices::MIRRORS` et `qty_keys` synchronisés) après édition dans `TreeDoc`.
pub fn sync_mirrors(kind: &str, doc: &mut TreeDoc, edited_pointers: &[String]) {
    let updates = collect_mirror_updates(kind, &doc.view, edited_pointers);
    for (cp, val) in updates {
        let _ = doc.set(&cp, val);
    }
}

/// Variante pour un `Value` JSON direct (`Content::Json`).
pub fn sync_mirrors_value(kind: &str, view: &mut Value, edited_pointers: &[String]) {
    let updates = collect_mirror_updates(kind, view, edited_pointers);
    for (cp, val) in updates {
        if let Some(slot) = view.pointer_mut(&cp) {
            *slot = val;
        }
    }
}

/// Nom complet du jeu détecté depuis `TreeDoc` (couvre les 686 `Spec`s + écrans dédiés JSON/XML/SQLite).
pub fn detect_game_name(kind: &str, root: &Value) -> Option<&'static str> {
    if let Some(idx) = detect(kind, root) {
        return Some(game_name(idx));
    }
    let has = |p: &str| root.pointer(p).is_some();
    if has("/GameState/Resources") {
        return Some("Hades");
    }
    if has("/SaveGame/player/farmName") {
        return Some("Stardew Valley");
    }
    if has("/Data/Player/Inventory") {
        return Some("Minecraft");
    }
    if has("/GAME/dollars") && has("/cardAreas") {
        return Some("Balatro");
    }
    if kind == "Lua table" && has("/unlocked") && has("/discovered") && has("/alerted") {
        return Some("Balatro");
    }
    if has("/playerData/geo") {
        return Some("Hollow Knight");
    }
    if has("/playerData/shellShards") && has("/playerData/geo") {
        return Some("Hollow Knight: Silksong");
    }
    if has("/current_health") && has("/relics") && has("/cards") {
        return Some("Slay the Spire");
    }
    if has("/actors/_data/@a") && has("/party/_actors/@a") {
        return Some("RPG Maker");
    }
    if has("/gameMode") && has("/changeSet") && has("/session") {
        return Some("Subnautica");
    }
    if kind == "RE Engine save" && root.pointer("/saveData/data/playerName").is_some() {
        return Some("Monster Hunter Wilds");
    }
    None
}
