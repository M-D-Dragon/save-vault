//! Palworld's world save (`Level.sav`): what the Unreal reader needs to show and edit the
//! players and Pals kept in `CharacterSaveParameterMap`.
//!
//! Each character there is a struct whose `RawData` byte array holds another property list
//! (`SaveParameter`, then 4 bytes and a group GUID); the reader reads it as properties.
//! Unreal leaves out a property whose value is the default, so a Pal at level 1, rank 1 or
//! with 0 in a stat has no field for it at all. Those fields are shown with their default
//! value and, when changed, written as a new property just before the list's `None`, with
//! every size around it grown to match. Layout facts: palworld-save-tools (MIT) and
//! palworld-save-pal (GPL-3.0); see THIRD_PARTY_NOTICES.md.

/// How wide a field the save itself uses. Early saves (before 0.2) used `IntProperty` for
/// level, rank and talents and `IntProperty` for experience; later ones `ByteProperty` and
/// `Int64Property`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Small,
    Exp,
    U16,
}

/// Who a field belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Both,
    Pal,
    Player,
}

/// Fields shown even when the save leaves them out: (name, width, value when left out, who).
pub const FIELDS: &[(&str, Width, u8, Who)] = &[
    ("Level", Width::Small, 1, Who::Both),
    ("Exp", Width::Exp, 0, Who::Both),
    ("Rank", Width::Small, 1, Who::Pal),
    ("Rank_HP", Width::Small, 0, Who::Pal),
    ("Rank_Attack", Width::Small, 0, Who::Pal),
    ("Rank_Defence", Width::Small, 0, Who::Pal),
    ("Rank_CraftSpeed", Width::Small, 0, Who::Pal),
    ("Talent_HP", Width::Small, 0, Who::Pal),
    ("Talent_Shot", Width::Small, 0, Who::Pal),
    ("Talent_Defense", Width::Small, 0, Who::Pal),
    ("UnusedStatusPoint", Width::U16, 0, Who::Player),
];

/// Most passive skills a Pal can have.
pub const PASSIVE_SLOTS: usize = 4;

/// The struct type of a character's save parameters.
pub const CHARACTER_STRUCT: &str = "PalIndividualCharacterSaveParameter";

/// Is `ptr` a map whose keys are property lists (Palworld's character map)?
pub fn struct_keyed_map(ptr: &str) -> bool {
    ptr.ends_with("/CharacterSaveParameterMap")
}

/// Is `ptr` the raw bytes of one character in that map?
pub fn character_raw(ptr: &str) -> bool {
    ptr.ends_with("/RawData") && ptr.contains("/CharacterSaveParameterMap/")
}

/// Lists and structs of a character in a world that the world screen shows; the others (moves,
/// work speeds, equipment, health) are kept as bytes, unread, so that a world of tens of
/// thousands of Pals opens in seconds. Single values are all read.
const READ_LISTS: &[&str] = &["PassiveSkillList", "GotStatusPointList", "GotExStatusPointList"];

/// Is property `ptr` of type `ty` a part of a world's character that is left unread?
pub fn left_unread(ptr: &str, ty: &str) -> bool {
    let Some((parent, name)) = ptr.rsplit_once('/') else { return false };
    let single = !matches!(ty, "StructProperty" | "ArrayProperty" | "MapProperty" | "SetProperty");
    !single && character_params(parent) && !READ_LISTS.contains(&name)
}

/// Is `ptr` the parameters of one character in a world's character map?
pub fn character_params(ptr: &str) -> bool {
    ptr.ends_with("/RawData/SaveParameter") && ptr.contains("/CharacterSaveParameterMap/")
}

/// Is `name` one of the lists only a player's record means something by (stat points)?
pub fn player_list(name: &str) -> bool {
    matches!(name, "GotStatusPointList" | "GotExStatusPointList")
}

/// Is `ptr` a character's list of passive skills?
pub fn passive_list(ptr: &str) -> bool {
    ptr.ends_with("/SaveParameter/PassiveSkillList") && ptr.contains("/CharacterSaveParameterMap/")
}

/// What a property type in a character's parameters says about the save's widths: `Some(true)`
/// for the early (`IntProperty`) layout.
pub fn early_layout(name: &str, ty: &str) -> Option<bool> {
    let (_, w, _, _) = FIELDS.iter().find(|f| f.0 == name)?;
    match (w, ty) {
        (Width::Small, "IntProperty") | (Width::Exp, "IntProperty") => Some(true),
        (Width::Small, "ByteProperty") | (Width::Exp, "Int64Property") => Some(false),
        _ => None,
    }
}

/// The property type and value size of field `f` in a save of that layout.
pub fn property_type(f: usize, early: bool) -> (&'static str, usize) {
    match (FIELDS[f].1, early) {
        (Width::Small, false) => ("ByteProperty", 1),
        (Width::Small, true) | (Width::Exp, true) => ("IntProperty", 4),
        (Width::Exp, false) => ("Int64Property", 8),
        (Width::U16, _) => ("UInt16Property", 2),
    }
}

/// Passive skills a Pal can have, as (id, English name). From palworld-save-pal's game data:
/// the ones the game rolls on Pals, plus species and rare-only ones.
pub fn passives() -> &'static [(&'static str, &'static str)] {
    static LIST: std::sync::OnceLock<Vec<(&'static str, &'static str)>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| table(include_str!("data/palworld_passives.tsv")))
}

/// Pal species, as (character id, English name).
pub fn species() -> &'static [(&'static str, &'static str)] {
    static LIST: std::sync::OnceLock<Vec<(&'static str, &'static str)>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| table(include_str!("data/palworld_pals.tsv")))
}

/// Total experience at each level from 1 (player, Pal).
pub fn exp_table() -> &'static [(u64, u64)] {
    static LIST: std::sync::OnceLock<Vec<(u64, u64)>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        include_str!("data/palworld_exp.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let mut c = l.split('\t').skip(1).map(|x| x.trim().parse::<u64>());
                Some((c.next()?.ok()?, c.next()?.ok()?))
            })
            .collect()
    })
}

fn table(s: &'static str) -> Vec<(&'static str, &'static str)> {
    s.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).filter_map(|l| l.split_once('\t')).collect()
}

/// The English name of a passive skill id, if known.
pub fn passive_name(id: &str) -> Option<&'static str> {
    passives().iter().find(|(k, _)| *k == id).map(|(_, n)| *n)
}

/// The English name of a Pal species, if known. Alpha and raid versions (`BOSS_`, `RAID_`
/// and similar prefixes) take the name of the Pal.
pub fn species_name(id: &str) -> Option<&'static str> {
    let find = |k: &str| species().iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|(_, n)| *n);
    find(id).or_else(|| id.split_once('_').and_then(|(_, rest)| find(rest)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_read() {
        assert!(passives().len() > 100, "{}", passives().len());
        assert!(species().len() > 200, "{}", species().len());
        assert_eq!(exp_table()[0], (0, 0));
        assert!(exp_table().len() >= 80);
        assert!(exp_table().windows(2).all(|w| w[0].0 <= w[1].0 && w[0].1 <= w[1].1), "totals only grow");
        assert_eq!(passive_name("Legend"), Some("Legend"));
        assert_eq!(species_name("SheepBall"), Some("Lamball"));
        assert_eq!(species_name("BOSS_SheepBall"), Some("Lamball"));
        let mut ids: Vec<&str> = passives().iter().map(|p| p.0).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), passives().len(), "no passive twice");
    }
}
