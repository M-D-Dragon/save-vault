//! Satisfactory saves (`*.sav`, Update 6 to 1.2): what the game screen shows and edits.
//!
//! The container (header, then zlib chunks) is unpacked by `uepack`. The unpacked body holds a
//! list of levels; each level has a table of object headers (class, name, owner) and a blob
//! with each object's data, which starts with an Unreal property list. Only the objects the
//! screen needs are read: inventories of players and storage, the dimensional depot, the
//! purchased schematics and the lists of picked-up objects (power slugs). Every other object
//! stays as the bytes it was, so a 100 MB world is held once.
//!
//! Edits are stack counts (a 32-bit number in place), so no size in the file changes. Layout
//! facts from satisfactory-file-parser (etothepii4, MIT); item names and stack sizes from
//! SatisfactoryTools' game data (greeny, MIT). See THIRD_PARTY_NOTICES.md.

use crate::tree::{int_in, Backend, TreeDoc};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

pub const KIND: &str = "Satisfactory save";

/// Save versions (the game's `FSaveCustomVersion`) where the layout changes.
const UE5: i32 = 37;
const WORLD_PARTITION: i32 = 38;
const OBJECT_FLAGS: i32 = 49;
const LEVEL_VERSION: i32 = 51;
const VERSION_DATA: i32 = 53;
/// Unreal 5's package version from which property tags carry their full type.
const COMPLETE_TAGS: i32 = 1012;
/// Oldest save read (Update 6, when levels came in).
const OLDEST: i32 = 29;

/// One item in the editor's item table: English name, stack size, liquid or gas, radioactive.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub name: &'static str,
    pub stack: i64,
    pub liquid: bool,
    pub radioactive: bool,
}

/// The game's items by descriptor class (`Desc_IronPlate_C`).
pub fn items() -> &'static HashMap<&'static str, Item> {
    static T: OnceLock<HashMap<&'static str, Item>> = OnceLock::new();
    T.get_or_init(|| {
        include_str!("data/satisfactory_items.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let mut c = l.split('\t');
                let (class, name, stack) = (c.next()?, c.next()?, c.next()?.trim().parse().ok()?);
                let flags = c.next().unwrap_or("");
                Some((class, Item { name, stack, liquid: flags.contains('L'), radioactive: flags.contains('R') }))
            })
            .collect()
    })
}

/// Parts left out of "Max crafting materials" although they sit with the parts: creature
/// remains, ammunition and the Space Elevator's project parts (which move the game on a phase).
const NOT_MATERIALS: &[&str] = &[
    "Desc_AlienProtein_C",
    "Desc_AlienDNACapsule_C",
    "Desc_HatcherParts_C",
    "Desc_HogParts_C",
    "Desc_SpitterParts_C",
    "Desc_StingerParts_C",
    "Desc_CartridgeStandard_C",
    "Desc_CartridgeChaos_C",
    "Desc_CartridgeSmartProjectile_C",
    "Desc_NobeliskExplosive_C",
    "Desc_Rebar_Spreadshot_C",
    "Desc_Rebar_Stunshot_C",
    "Desc_Rebar_Explosive_C",
    "Desc_SpikedRebar_C",
];

/// Is this item a plain crafting material? Ores and parts by the game's own folders
/// (`Resource/RawResources`, `Resource/Parts`), less fluids, radioactive items, creature
/// remains, ammunition and Space Elevator parts.
pub fn is_material(path: &str, class: &str) -> bool {
    let Some(it) = items().get(class) else { return false };
    (path.contains("/Resource/Parts/") || path.contains("/Resource/RawResources/"))
        && !it.liquid
        && !it.radioactive
        && !class.starts_with("Desc_SpaceElevatorPart")
        && !NOT_MATERIALS.contains(&class)
}

/// The class of an item from its path (`/Game/.../Desc_IronPlate.Desc_IronPlate_C`).
fn class_of(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// An item's English name, or its class made readable for an item the table doesn't know.
pub fn item_name(class: &str) -> String {
    match items().get(class) {
        Some(it) => it.name.to_string(),
        None => readable(class),
    }
}

/// `Desc_FooBar_C` → `Foo Bar`; `Research_Caterium_0_C` → `Caterium 0`.
fn readable(class: &str) -> String {
    let s = class.strip_suffix("_C").unwrap_or(class);
    let s = ["Desc_", "BP_EquipmentDescriptor", "BP_ItemDescriptor", "Schematic_", "Research_", "ResourceSink_"]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s);
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in s.chars() {
        if ch == '_' {
            out.push(' ');
            prev_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        out.push(ch);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------ reading

struct Rd<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn new(d: &'a [u8], p: usize) -> Self {
        Self { d, p }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.d.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(s)
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }
    /// A length-prefixed Unreal string (Latin-1 when the length is positive, UTF-16 when not).
    fn str(&mut self) -> Option<String> {
        let n = self.i32()?;
        if n == 0 {
            return Some(String::new());
        }
        if n < 0 {
            let b = self.take(n.unsigned_abs() as usize * 2)?;
            let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            return Some(String::from_utf16_lossy(&units[..units.len() - 1]));
        }
        let b = self.take(n as usize)?;
        Some(b[..b.len() - 1].iter().map(|&c| c as char).collect())
    }
    /// Skips a string without building it.
    fn skip_str(&mut self) -> Option<()> {
        let n = self.i32()?;
        let len = if n < 0 { n.unsigned_abs() as usize * 2 } else { n as usize };
        self.skip(len)
    }
    /// A blob length: 32 bits, then (from Unreal 5 on) 32 more that are zero.
    fn blob_len(&mut self, sv: i32) -> Option<usize> {
        let n = usize::try_from(self.i32()?).ok()?;
        if sv >= UE5 {
            self.i32()?;
        }
        Some(n)
    }
    /// `FSaveObjectVersionData`: returns its Unreal 5 package version.
    fn version_data(&mut self) -> Option<i32> {
        self.i32()?;
        self.i32()?;
        let ue5 = self.i32()?;
        self.i32()?;
        self.skip(10)?;
        self.skip_str()?;
        let n = usize::try_from(self.i32()?).ok()?;
        self.skip(n.checked_mul(20)?)?;
        Some(ue5)
    }
}

/// What the save's header says.
#[derive(Debug, Default, Clone)]
pub struct Header {
    pub save_version: i32,
    pub map: String,
    pub session: String,
    pub play_seconds: i32,
}

pub fn header(h: &[u8]) -> Option<Header> {
    let mut r = Rd::new(h, 0);
    let ht = r.i32()?;
    let save_version = r.i32()?;
    r.i32()?;
    if ht >= 14 {
        r.skip_str()?;
    }
    let map = r.str()?;
    r.skip_str()?; // options: hold the players' account ids, never shown
    let session = r.str()?;
    let play_seconds = r.i32()?;
    Some(Header { save_version, map, session, play_seconds })
}

/// A property tag: name, type, value start and size.
struct Tag {
    name: String,
    ty: String,
    /// The inner type of an array or the struct name, when the tag says.
    sub: String,
    at: usize,
    size: usize,
}

/// A type node of a complete tag. Real ones nest 3 or 4 deep; a deeper one is a bad save.
fn tag_node(r: &mut Rd, depth: u8) -> Option<(String, Vec<String>)> {
    let name = r.str()?;
    let n = r.i32()?;
    if depth > 16 || !(0..=64).contains(&n) {
        return None;
    }
    let mut kids = vec![];
    for _ in 0..n {
        let (k, _) = tag_node(r, depth + 1)?;
        kids.push(k);
    }
    Some((name, kids))
}

fn read_tag(r: &mut Rd, complete: bool) -> Option<Option<Tag>> {
    let name = r.str()?;
    if name == "None" {
        return Some(None);
    }
    let (ty, sub, size);
    if complete {
        let (t, kids) = tag_node(r, 0)?;
        size = usize::try_from(r.i32()?).ok()?;
        let flags = r.u8()?;
        if flags & 1 != 0 {
            r.i32()?;
        }
        if flags & 2 != 0 {
            r.skip(16)?;
        }
        if flags & 4 != 0 {
            return None; // property extensions: not seen in Satisfactory saves
        }
        ty = t;
        sub = kids.into_iter().next().unwrap_or_default();
    } else {
        ty = r.str()?;
        size = usize::try_from(r.i32()?).ok()?;
        r.i32()?;
        let mut s = String::new();
        match ty.as_str() {
            "ArrayProperty" | "SetProperty" => s = r.str()?,
            "StructProperty" => {
                s = r.str()?;
                r.skip(16)?;
            }
            "BoolProperty" => {
                r.u8()?;
            }
            "ByteProperty" | "EnumProperty" => r.skip_str()?,
            "MapProperty" => {
                r.skip_str()?;
                r.skip_str()?;
            }
            _ => {}
        }
        if r.u8()? != 0 {
            r.skip(16)?;
        }
        sub = s;
    }
    let at = r.p;
    Some(Some(Tag { name, ty, sub, at, size }))
}

/// A property list from `r`; the reader ends after its `None`.
fn props(r: &mut Rd, complete: bool) -> Option<Vec<Tag>> {
    let mut out = vec![];
    while let Some(t) = read_tag(r, complete)? {
        r.p = t.at.checked_add(t.size)?;
        if r.p > r.d.len() {
            return None;
        }
        out.push(t);
    }
    Some(out)
}

/// The elements of an array of structs, each a property list.
fn struct_array(d: &[u8], t: &Tag, complete: bool) -> Option<Vec<Vec<Tag>>> {
    let mut r = Rd::new(d, t.at);
    let n = usize::try_from(r.i32()?).ok()?;
    if !complete {
        read_tag(&mut r, false)??;
    }
    let mut out = Vec::with_capacity(n.min(4096));
    for _ in 0..n {
        out.push(props(&mut r, complete)?);
    }
    (r.p == t.at + t.size).then_some(out)
}

/// An object reference (level, path) at `at`: the path.
fn object_path(d: &[u8], at: usize) -> Option<String> {
    let mut r = Rd::new(d, at);
    r.skip_str()?;
    r.str()
}

fn int_at(d: &[u8], at: usize) -> Option<i64> {
    Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as i64)
}

/// One object the screen reads.
struct Obj {
    class: String,
    name: String,
    /// The object's data: its start and size.
    at: usize,
    size: usize,
    entity: bool,
    complete: bool,
}

/// Where a stack's count lives, and what it holds.
pub struct Stack {
    pub path: String,
    pub count: i64,
    pub count_at: usize,
}

/// What `walk` found.
#[derive(Default)]
struct Found {
    /// (label, owner class, stacks), in the save's order.
    inventories: Vec<(String, String, Vec<Stack>)>,
    depot: Vec<(String, i64)>,
    schematics: Vec<String>,
    collected: HashSet<String>,
    phase: Option<String>,
}

/// The class of the object that owns `name` (`...PersistentLevel.Build_StorageContainerMk1_C_2147.inventory`).
fn owner_class(name: &str) -> &str {
    let owner = name.rsplit_once('.').map_or(name, |(o, _)| o);
    let last = owner.rsplit(['.', ':']).next().unwrap_or(owner);
    last.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('_')
}

fn is_storage(class: &str) -> bool {
    class.starts_with("Build_Storage") || class == "Build_CentralStorage_C"
}

fn walk(body: &[u8], h: &Header) -> Option<Found> {
    let sv = h.save_version;
    let mut r = Rd::new(body, 0);
    let mut ue5 = 1000;
    r.i32()?;
    if sv >= UE5 {
        r.i32()?;
    }
    if sv >= VERSION_DATA {
        ue5 = r.version_data()?;
    }
    if sv >= WORLD_PARTITION {
        let grids = r.i32()?;
        for _ in 0..grids {
            r.skip_str()?;
            r.skip(8)?;
            let n = r.i32()?;
            for _ in 0..n {
                r.skip_str()?;
                r.skip(4)?;
            }
        }
    }
    let levels = usize::try_from(r.i32()?).ok()?;
    let mut found = Found::default();
    let mut wanted: Vec<Obj> = vec![];
    for i in 0..=levels {
        if crate::progress::cancelled() {
            return None;
        }
        let persistent = i == levels;
        if !persistent {
            r.skip_str()?;
        }
        let toc_len = r.blob_len(sv)?;
        let toc_at = r.p;
        r.skip(toc_len)?;
        let data_len = r.blob_len(sv)?;
        let data_at = r.p;
        r.skip(data_len)?;
        let (mut lsv, mut lue5) = (sv, ue5);
        let mut collected = |name: String| {
            if name.contains(".BP_Crystal") {
                found.collected.insert(name);
            }
        };
        if persistent {
            let n = r.i32()?;
            for _ in 0..n {
                r.skip_str()?;
                let m = r.i32()?;
                for _ in 0..m {
                    r.skip_str()?;
                    collected(r.str()?);
                }
            }
        } else {
            if sv >= LEVEL_VERSION {
                lsv = r.i32()?;
            }
            let n = r.i32()?;
            for _ in 0..n {
                r.skip_str()?;
                collected(r.str()?);
            }
            if sv >= VERSION_DATA && r.i32()? >= 1 {
                lue5 = r.version_data()?;
            }
        }
        // The table of object headers.
        let mut t = Rd::new(body, toc_at);
        let count = usize::try_from(t.i32()?).ok()?;
        let mut heads: Vec<Option<(String, String, bool)>> = Vec::with_capacity(count.min(1 << 16));
        for _ in 0..count {
            let kind = t.i32()?;
            let class = t.str()?;
            t.skip_str()?;
            let name = t.str()?;
            if lsv >= OBJECT_FLAGS {
                t.skip(4)?;
            }
            match kind {
                1 => t.skip(48)?,
                0 => t.skip_str()?,
                _ => return None,
            }
            let short = class.rsplit('.').next().unwrap_or(&class);
            let keep = match short {
                "FGInventoryComponent" => {
                    let owner = owner_class(&name);
                    (owner == "Char_Player_C" && name.to_ascii_lowercase().ends_with(".inventory")) || is_storage(owner)
                }
                "BP_SchematicManager_C" | "FGCentralStorageSubsystem" | "BP_GamePhaseManager_C" => true,
                _ => false,
            };
            heads.push(keep.then(|| (short.to_string(), name, kind == 1)));
        }
        // Picked-up objects the table's blob also lists (some versions write them there).
        if t.p < toc_at + toc_len {
            let n = t.i32()?;
            for _ in 0..n {
                if persistent {
                    t.skip_str()?;
                    let m = t.i32()?;
                    for _ in 0..m {
                        t.skip_str()?;
                        collected(t.str()?);
                    }
                } else {
                    t.skip_str()?;
                    collected(t.str()?);
                }
            }
        }
        // The objects' data.
        let mut b = Rd::new(body, data_at);
        if usize::try_from(b.i32()?).ok()? != count {
            return None;
        }
        for head in heads {
            let mut osv = lsv;
            if lsv >= WORLD_PARTITION {
                osv = b.i32()?;
                b.i32()?;
            }
            let size = usize::try_from(b.i32()?).ok()?;
            let at = b.p;
            b.skip(size)?;
            let mut oue5 = lue5;
            if osv >= VERSION_DATA && b.i32()? == 1 {
                oue5 = b.version_data()?;
            }
            if let Some((class, name, entity)) = head {
                wanted.push(Obj { class, name, at, size, entity, complete: osv >= VERSION_DATA && oue5 >= COMPLETE_TAGS });
            }
        }
        if b.p != data_at + data_len {
            return None;
        }
    }
    let mut players = 0;
    for o in &wanted {
        let Some(list) = object_props(body, o) else { continue };
        match o.class.as_str() {
            "FGInventoryComponent" => {
                let Some(t) = list.iter().find(|t| t.name == "mInventoryStacks") else { continue };
                let Some(stacks) = inventory_stacks(body, t, o.complete) else { continue };
                let owner = owner_class(&o.name).to_string();
                let label = if owner == "Char_Player_C" {
                    players += 1;
                    format!("Player {players}")
                } else {
                    String::new()
                };
                found.inventories.push((label, owner, stacks));
            }
            "BP_SchematicManager_C" => {
                let Some(t) = list.iter().find(|t| t.name == "mPurchasedSchematics") else { continue };
                // A list that doesn't parse is left out; it never stops the rest of the screen.
                let read = || -> Option<Vec<String>> {
                    let mut r = Rd::new(body, t.at);
                    let n = r.i32()?;
                    let mut v = vec![];
                    for _ in 0..n {
                        r.skip_str()?;
                        v.push(class_of(&r.str()?).to_string());
                    }
                    Some(v)
                };
                found.schematics.extend(read().unwrap_or_default());
            }
            "BP_GamePhaseManager_C" => {
                if let Some(t) = list.iter().find(|t| t.name == "mCurrentGamePhase") {
                    found.phase = object_path(body, t.at).map(|p| class_of(&p).to_string());
                }
            }
            "FGCentralStorageSubsystem" => {
                let Some(t) = list.iter().find(|t| t.name == "mStoredItems") else { continue };
                for el in struct_array(body, t, o.complete).unwrap_or_default() {
                    let class = el.iter().find(|t| t.name == "ItemClass").and_then(|t| object_path(body, t.at));
                    let n = el.iter().find(|t| t.name == "ItemAmount").and_then(|t| int_at(body, t.at));
                    if let (Some(c), Some(n)) = (class, n) {
                        if !c.is_empty() {
                            found.depot.push((class_of(&c).to_string(), n));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // Storage gets numbered per kind, in the save's order.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for inv in found.inventories.iter_mut().filter(|i| i.0.is_empty()) {
        let n = seen.entry(inv.1.clone()).or_default();
        *n += 1;
        inv.0 = format!("{} {n}", storage_name(&inv.1));
    }
    Some(found)
}

/// The game's name for a storage building.
fn storage_name(class: &str) -> String {
    match class {
        "Build_StorageContainerMk1_C" => "Storage Container".into(),
        "Build_StorageContainerMk2_C" => "Industrial Storage Container".into(),
        "Build_StoragePlayer_C" => "Personal Storage Box".into(),
        "Build_StorageIntegrated_C" => "HUB Storage".into(),
        "Build_StorageBlueprint_C" => "Blueprint Storage Box".into(),
        "Build_StorageMedkit_C" => "Medical Storage Box".into(),
        "Build_StorageHazard_C" => "Hazard Storage Box".into(),
        "Build_CentralStorage_C" => "Dimensional Depot Uploader".into(),
        c => readable(c.strip_prefix("Build_").unwrap_or(c)),
    }
}

/// An object's property list (after an entity's owner and component references).
fn object_props(body: &[u8], o: &Obj) -> Option<Vec<Tag>> {
    let end = o.at.checked_add(o.size)?;
    let mut r = Rd::new(body.get(..end)?, o.at);
    if o.entity {
        r.skip_str()?;
        r.skip_str()?;
        let n = r.i32()?;
        for _ in 0..n {
            r.skip_str()?;
            r.skip_str()?;
        }
    }
    if o.complete {
        r.u8()?;
    }
    props(&mut r, o.complete)
}

/// The stacks of an inventory's `mInventoryStacks` that hold an item.
fn inventory_stacks(body: &[u8], t: &Tag, complete: bool) -> Option<Vec<Stack>> {
    if t.ty != "ArrayProperty" {
        return None;
    }
    let mut out = vec![];
    for el in struct_array(body, t, complete)? {
        let path = el.iter().find(|t| t.name == "Item" && (t.sub == "InventoryItem" || t.sub.is_empty())).and_then(|t| object_path(body, t.at));
        let num = el.iter().find(|t| t.name == "NumItems" && t.ty == "IntProperty");
        if let (Some(path), Some(num)) = (path, num) {
            if !path.is_empty() && num.size == 4 {
                out.push(Stack { path, count: int_at(body, num.at)?, count_at: num.at });
            }
        }
    }
    Some(out)
}

/// The game version that writes this save version (approximate: many builds share one).
fn game_version(sv: i32) -> &'static str {
    match sv {
        58.. => "1.2",
        51..=57 => "1.1",
        46..=50 => "1.0",
        42..=45 => "Update 8",
        37..=41 => "Update 8",
        _ => "Update 6 or 7",
    }
}

/// The kind of a purchased schematic, by the game's naming: milestone, MAM research, alternate
/// recipe, AWESOME Shop, or something else (tutorial, events, mods).
pub fn schematic_kind(class: &str) -> &'static str {
    let s = class.strip_suffix("_C").unwrap_or(class);
    if let Some(rest) = s.strip_prefix("Schematic_") {
        if rest.starts_with("Alternate_") {
            return "Alternate recipes";
        }
        let mut parts = rest.splitn(2, '-');
        if let (Some(a), Some(b)) = (parts.next(), parts.next()) {
            if !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()) && b.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return "Milestones";
            }
        }
    }
    if s.starts_with("Research_") {
        return "MAM research";
    }
    if s.starts_with("ResourceSink_") {
        return "AWESOME Shop";
    }
    "Other unlocks"
}

/// How a schematic is shown: `Schematic_2-3_C` → `Tier 2 · 3`, else its readable class.
fn schematic_name(class: &str) -> String {
    if schematic_kind(class) == "Milestones" {
        let s = class.trim_start_matches("Schematic_").trim_end_matches("_C");
        if let Some((a, b)) = s.split_once('-') {
            return format!("Tier {a} \u{00B7} {b}");
        }
    }
    readable(class)
}

/// Which power slug a picked-up object was, by its name.
fn slug_kind(name: &str) -> Option<usize> {
    let last = name.rsplit('.').next()?;
    let rest = last.strip_prefix("BP_Crystal")?;
    Some(if rest.starts_with("_mk3") {
        2
    } else if rest.starts_with("_mk2") {
        1
    } else if rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_digit() || c == '_') {
        0
    } else {
        return None;
    })
}

// ------------------------------------------------------------------ the tree

#[derive(Clone, Debug)]
struct B {
    body: Arc<Vec<u8>>,
    /// Each editable count: where it is and its stack size.
    leaves: Vec<(usize, i64)>,
}

impl Backend for B {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let mut out = self.body.as_ref().clone();
        for (leaf, v) in changes {
            let &(at, cap) = self.leaves.get(*leaf).ok_or("Unknown value")?;
            let n = int_in(v, 1, cap as i128, "A stack")? as i32;
            out.get_mut(at..at + 4).ok_or("The value is outside the save")?.copy_from_slice(&n.to_le_bytes());
        }
        Ok(out)
    }
    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let cap = self.leaves.get(leaf).map_or(1, |l| l.1);
        int_in(v, 1, cap as i128, "A stack").map(|_| ())
    }
    fn read_only_reason(&self, _view: &Value, ptr: &str) -> Option<String> {
        if ptr.ends_with("/Count") && ptr.starts_with("/Inventories/") {
            return Some(crate::i18n::tr("Counts go up to the item's stack size. Fluids and items the editor doesn't know are shown only.").to_string());
        }
        if ptr.starts_with("/Dimensional Depot/") {
            return Some(crate::i18n::tr("The depot's limit depends on your upgrades, so its counts are shown only.").to_string());
        }
        None
    }
    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// Is `body` (unpacked) with this container header a Satisfactory save the screen can read?
/// Takes the body and gives it back when it can't.
pub fn parse(body: Vec<u8>, header_bytes: &[u8]) -> Result<TreeDoc, Vec<u8>> {
    let Some(h) = header(header_bytes).filter(|h| h.save_version >= OLDEST && !h.map.is_empty()) else { return Err(body) };
    let Some(found) = walk(&body, &h) else { return Err(body) };
    let mut leaves = vec![];
    let mut editable = HashMap::new();
    let mut invs = vec![];
    for (i, (label, owner, stacks)) in found.inventories.iter().enumerate() {
        let mut rows = vec![];
        for (j, s) in stacks.iter().enumerate() {
            let class = class_of(&s.path);
            let item = items().get(class);
            let mut row = Map::new();
            row.insert("Item".into(), Value::from(item_name(class)));
            row.insert("Class".into(), Value::from(class));
            row.insert("Count".into(), Value::from(s.count));
            if let Some(it) = item {
                row.insert("Stack size".into(), Value::from(it.stack));
                row.insert("Material".into(), Value::from(is_material(&s.path, class)));
                // Fluids are kept in thousandths and buildings hold more than a stack: only
                // counts that fit a stack are editable.
                if !it.liquid && (1..=it.stack).contains(&s.count) {
                    editable.insert(format!("/Inventories/{i}/Stacks/{j}/Count"), leaves.len());
                    leaves.push((s.count_at, it.stack));
                }
            }
            rows.push(Value::Object(row));
        }
        invs.push(json!({ "Name": label, "Building": owner, "Stacks": rows }));
    }
    let depot: Vec<Value> = found.depot.iter().map(|(c, n)| json!({ "Item": item_name(c), "Class": c, "Count": n })).collect();
    let mut unlocks: Map<String, Value> = Map::new();
    for k in ["Milestones", "MAM research", "Alternate recipes", "AWESOME Shop", "Other unlocks"] {
        let list: Vec<Value> = found.schematics.iter().filter(|s| schematic_kind(s) == k).map(|s| Value::from(schematic_name(s))).collect();
        unlocks.insert(k.into(), Value::Array(list));
    }
    let mut slugs = [0usize; 3];
    for n in &found.collected {
        if let Some(k) = slug_kind(n) {
            slugs[k] += 1;
        }
    }
    let phase = found.phase.as_deref().and_then(|p| p.rsplit('_').next()?.parse::<i64>().ok());
    let mut session = Map::new();
    session.insert("Session name".into(), Value::from(h.session.clone()));
    session.insert("Game version".into(), Value::from(game_version(h.save_version)));
    session.insert("Save version".into(), Value::from(h.save_version));
    session.insert("Play time (hours)".into(), Value::from((h.play_seconds.max(0) as f64 / 360.0).round() / 10.0));
    if let Some(p) = phase {
        session.insert("Space Elevator phase".into(), Value::from(p));
    }
    let view = json!({
        "Session": session,
        "Inventories": invs,
        "Dimensional Depot": depot,
        "Unlocks": unlocks,
        "Collectibles": {
            "Blue power slugs picked up": slugs[0],
            "Yellow power slugs picked up": slugs[1],
            "Purple power slugs picked up": slugs[2],
        },
    });
    Ok(TreeDoc::new(view, editable, KIND, Box::new(B { body: Arc::new(body), leaves })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_and_names() {
        assert!(items().len() > 150);
        assert_eq!(items()["Desc_IronPlate_C"].stack, 200);
        assert!(items()["Desc_Water_C"].liquid);
        assert!(items()["Desc_OreUranium_C"].radioactive);
        assert!(is_material("/Game/FactoryGame/Resource/Parts/IronPlate/Desc_IronPlate.Desc_IronPlate_C", "Desc_IronPlate_C"));
        assert!(!is_material("/Game/FactoryGame/Resource/RawResources/OreUranium/Desc_OreUranium.Desc_OreUranium_C", "Desc_OreUranium_C"));
        assert!(!is_material("/Game/FactoryGame/Resource/Parts/SpaceElevatorParts/Desc_SpaceElevatorPart_1.Desc_SpaceElevatorPart_1_C", "Desc_SpaceElevatorPart_1_C"));
        assert!(!is_material("/Game/FactoryGame/Resource/Environment/Crystal/Desc_Crystal.Desc_Crystal_C", "Desc_Crystal_C"));
        assert_eq!(item_name("Desc_SomethingNew_C"), "Something New");
        assert_eq!(schematic_kind("Schematic_2-3_C"), "Milestones");
        assert_eq!(schematic_name("Schematic_2-3_C"), "Tier 2 \u{00B7} 3");
        assert_eq!(schematic_kind("Schematic_Alternate_Wire_C"), "Alternate recipes");
        assert_eq!(schematic_kind("Research_Caterium_0_C"), "MAM research");
        assert_eq!(schematic_kind("Schematic_Tutorial1_5_C"), "Other unlocks");
        assert_eq!(slug_kind("Persistent_Level:PersistentLevel.BP_Crystal14"), Some(0));
        assert_eq!(slug_kind("x.BP_Crystal_mk2_7"), Some(1));
        assert_eq!(slug_kind("x.BP_Crystal_mk3"), Some(2));
        assert_eq!(slug_kind("x.BP_CrystalShard"), None);
        assert_eq!(owner_class("Persistent_Level:PersistentLevel.Build_StorageContainerMk1_C_2147.StorageInventory"), "Build_StorageContainerMk1_C");
        assert_eq!(owner_class("Persistent_Level:PersistentLevel.Char_Player_C_2147476652.inventory"), "Char_Player_C");
    }

    /// Every public sample in `SATISFACTORY_SAMPLES` (a folder) opens, reads sensibly and writes
    /// back unchanged, and an edit lands where it should. Run with `--ignored`.
    #[test]
    #[ignore]
    fn public_samples() {
        let Ok(dir) = std::env::var("SATISFACTORY_SAMPLES") else { return };
        let mut seen = 0;
        let mut failed = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "sav") {
                continue;
            }
            let raw = std::fs::read(&path).unwrap();
            let d = crate::formats::decode_with(&raw, &crate::formats::Options { ext: "sav".into(), ..Default::default() });
            let crate::formats::Content::Tree(doc) = &d.content else {
                failed.push(path.display().to_string());
                continue;
            };
            assert_eq!(doc.kind_name, KIND);
            let invs = doc.view["Inventories"].as_array().unwrap();
            let n: usize = invs.iter().map(|i| i["Stacks"].as_array().unwrap().len()).sum();
            eprintln!(
                "{}: {} inventories, {n} stacks, {} editable, {} unlocks, slugs {}",
                path.file_name().unwrap().to_string_lossy(),
                invs.len(),
                doc.editable.len(),
                doc.view["Unlocks"].as_object().unwrap().values().map(|v| v.as_array().unwrap().len()).sum::<usize>(),
                doc.view["Collectibles"]
            );
            assert!(invs.iter().any(|i| i["Name"] == "Player 1"), "{}", path.display());
            assert_eq!(crate::formats::encode(&d.layers, &d.content).unwrap(), raw_repacked(&raw), "{}", path.display());
            if let Some(ptr) = doc.editable.keys().next().cloned() {
                let mut doc2 = (**doc).clone();
                doc2.set(&ptr, Value::from(1)).unwrap();
                let out = crate::formats::encode(&d.layers, &crate::formats::Content::Tree(Box::new(doc2))).unwrap();
                let back = crate::formats::decode_with(&out, &crate::formats::Options { ext: "sav".into(), ..Default::default() });
                let crate::formats::Content::Tree(b) = &back.content else { panic!() };
                assert_eq!(b.view.pointer(&ptr), Some(&Value::from(1)));
            }
            seen += 1;
        }
        assert!(failed.is_empty(), "not read: {failed:?}");
        assert!(seen > 0);
    }

    /// The file as this editor packs it with no change (zlib output can differ from the game's).
    fn raw_repacked(raw: &[u8]) -> Vec<u8> {
        let (info, body) = crate::fmt::uepack::sat_open(raw).unwrap();
        crate::fmt::uepack::sat_pack(&info, &body).unwrap()
    }
}
