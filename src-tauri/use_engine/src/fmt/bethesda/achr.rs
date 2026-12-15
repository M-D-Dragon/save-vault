//! The item list of an actor reference's change form (Skyrim).
//!
//! Field order and the extra-data shapes are ported from ReSaver (FallrimTools,
//! Apache-2.0): `ChangeFormACHR`, `ChangeFormInitialData`, `ChangeFormExtraData`,
//! `ChangeFormExtraDataData` and `ChangeFormInventoryItem`. One difference: an item stack
//! holds a counted run of extra-data lists (one per distinct copy), which ReSaver reads as
//! nested entries of kinds 4, 8 and 12. Only what comes before and
//! inside the item list is read; an actor's later data (process state) stays untouched.

use super::R;

/// One item stack of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    /// The item's reference id as stored (3 bytes).
    pub item: [u8; 3],
    pub count: i32,
    /// Where the count is in the change form's data.
    pub count_at: usize,
}

const FORM_FLAGS: u32 = 1 << 0;
const MOVE: u32 = 1 << 1;
const HAVOK_MOVE: u32 = 1 << 2;
const CELL_CHANGED: u32 = 1 << 3;
const SCALE: u32 = 1 << 4;
const INVENTORY: u32 = 1 << 5;
const BASE_OBJECT: u32 = 1 << 7;
const PROMOTED: u32 = 1 << 25;
const LEVELED_INVENTORY: u32 = 1 << 27;
/// Any of these means an extra-data list sits before the items: ownership, package data,
/// merchant container, dismembered limbs, leveled actor, promoted, activating children,
/// encounter zone, created only, game only.
const EXTRA: u32 = 1 << 6 | 1 << 9 | 1 << 11 | 1 << 17 | 1 << 18 | PROMOTED | 1 << 26 | 1 << 29 | 1 << 30 | 1 << 31;

/// The item stacks of an actor reference. `created`: the reference itself was made
/// during play (its id is of the "created" kind). `None` when the form holds no item list.
pub fn inventory(d: &[u8], flags: u32, created: bool) -> Result<Option<Vec<Stack>>, String> {
    if flags & (INVENTORY | LEVELED_INVENTORY) == 0 {
        return Ok(None);
    }
    let mut r = R { d, i: 0 };
    // Where the actor is.
    if created {
        r.bytes(3 + 24 + 1 + 3)?;
    } else if flags & (PROMOTED | CELL_CHANGED) != 0 {
        r.bytes(3 + 24 + 3 + 4)?;
    } else if flags & (HAVOK_MOVE | MOVE) != 0 {
        r.bytes(3 + 24)?;
    }
    if flags & HAVOK_MOVE != 0 {
        let n = r.vsval()? as usize;
        r.bytes(n)?;
    }
    r.bytes(8)?;
    if flags & FORM_FLAGS != 0 {
        r.bytes(6)?;
    }
    if flags & BASE_OBJECT != 0 {
        r.bytes(3)?;
    }
    if flags & SCALE != 0 {
        r.bytes(4)?;
    }
    if flags & EXTRA != 0 {
        extra_list(&mut r)?;
    }
    let n = r.vsval()? as usize;
    // A stack is at least 8 bytes.
    if n > (d.len() - r.i.min(d.len())) / 8 {
        return Err("the item list is longer than its data".into());
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let item: [u8; 3] = r.bytes(3)?.try_into().unwrap();
        let count_at = r.i;
        let count = r.u32()? as i32;
        // One extra-data list per distinct copy of the item (worn, enchanted, renamed...).
        let lists = r.vsval()?;
        if lists > 4096 {
            return Err("too many extra-data lists".into());
        }
        for _ in 0..lists {
            extra_list(&mut r)?;
        }
        out.push(Stack { item, count, count_at });
    }
    Ok(Some(out))
}

fn extra_list(r: &mut R) -> Result<(), String> {
    let n = r.vsval()?;
    if n > 1024 {
        return Err("too many extra-data entries".into());
    }
    for _ in 0..n {
        extra(r)?;
    }
    Ok(())
}

/// A counted array (variable-size count) of fixed-size entries.
fn skip_vs(r: &mut R, each: usize) -> Result<(), String> {
    let n = r.vsval()? as usize;
    r.bytes(n.checked_mul(each).ok_or("bad array size")?)?;
    Ok(())
}

fn skip_wstring(r: &mut R) -> Result<(), String> {
    r.wbytes().map(|_| ())
}

fn extra(r: &mut R) -> Result<(), String> {
    let ty = r.u8()?;
    let fixed = match ty {
        // null, worn, worn left, three empty markers, cannot wear
        0 | 22 | 23 | 29 | 32 | 53 | 61 => 0,
        24 => 3 + 12 + 4, // package start location
        25 => 3 + 3 + 4 + 3, // package
        26 => {
            // trespass package
            if r.bytes(3)? == [0, 0, 0] {
                return Err("incomplete trespass package".into());
            }
            0
        }
        27 => return skip_vs(r, 4), // run-once packages
        28 | 33 | 34 | 35 | 56 | 69 | 72 | 101 | 104 | 112 | 133 | 142 | 146 | 157 | 164 => 3, // one reference
        30 | 37 | 39 | 40 | 47 | 83 | 85 | 89 | 93 | 160 => 4, // one number
        31 | 44 | 73 | 77 | 84 | 150 | 156 => 1,
        36 | 79 => 2, // count; terminal state
        42 => 2 + 3 + 8, // lock
        43 => 24 + 1 + 3, // teleport
        46 => 5, // leveled item
        49 => 4 + 3 + 4 + 4 + 3 + 4 + 3 + 3, // magic caster
        50 => {
            // magic targets
            r.bytes(3)?;
            for _ in 0..r.vsval()? {
                r.bytes(3 + 1)?;
                r.vsval()?;
                skip_vs(r, 1)?;
            }
            0
        }
        52 => return skip_vs(r, 8), // player crime list
        62 => 3 + 4, // poison
        68 => return skip_vs(r, 4), // friend hits
        76 => {
            skip_wstring(r)?;
            5 + 12
        }
        88 => 3 + 4, // model swap
        91 => {
            skip_vs(r, 4)?; // faction changes
            3 + 1
        }
        92 => {
            // dismembered limbs
            r.bytes(2 + 4 + 4 + 1 + 3)?;
            for _ in 0..r.vsval()? {
                r.bytes(4)?;
                skip_vs(r, 3)?;
            }
            0
        }
        102 => 6,
        106 => 3 + 4, // ammo
        111 => return skip_vs(r, 3 + 4 + 4),
        113 => {
            r.bytes(3 + 1 + 4 + 3)?;
            skip_wstring(r)?;
            skip_wstring(r)?;
            4 + 4 + 1 + 9 + 1
        }
        120 => return skip_vs(r, 3 + 4 + 1), // guarded references
        135 => 12,
        136 => return skip_vs(r, 3 + 4), // quest aliases
        140 => return skip_vs(r, 3),     // promoted references
        149 => 3 + 4,                    // from alias
        152 => {
            // attached arrows
            for _ in 0..r.vsval()? {
                if r.bytes(3)? != [0, 0, 0] && r.u16()? != 0xFFFF {
                    r.bytes(4 + 32)?;
                }
            }
            4
        }
        153 => {
            // display name
            let refs_zero = r.bytes(6)? == [0; 6];
            if r.u32()? as i32 == -2 && refs_zero {
                skip_wstring(r)?;
            }
            0
        }
        155 => 3 + 2, // enchantment
        159 => 4 + 2, // unique id
        161 => 18 * 4 + 16,
        169 => 4 + 3 + 3 + 1,
        174 => {
            r.bytes(4 + 3)?;
            skip_wstring(r)?;
            skip_wstring(r)?;
            24 + 4 + 4
        }
        175 => {
            let n = r.u32()? as usize;
            n.checked_mul(7).ok_or("bad array size")?
        }
        176 => 8,
        // 45 (leveled creature) carries a whole base-actor record; not read here.
        _ => return Err(format!("extra data of a kind this reader doesn't know ({ty})")),
    };
    r.bytes(fixed)?;
    Ok(())
}

/// Fallout 4: the bottle cap stacks of the player's reference, as (place of the count in
/// the form's data, count, has no extra data). The game keeps caps as one plain stack
/// plus small stacks that carry extra data (who owned them, and so on); what the Pip-Boy
/// shows is their sum.
///
/// Fallout 4's item list differs from Skyrim's and is only partly worked out (from public
/// saves): an item is its reference id, a 32-bit stack count, then per stack an extra-data
/// list, the 32-bit count and two zero bytes. Only the extra data seen on cap stacks is
/// known, so the caps entry is found by its id and must read cleanly to its end, and be
/// the only such place; otherwise nothing is offered.
pub fn fallout4_caps(d: &[u8]) -> Option<Vec<(usize, i32, bool)>> {
    let mut found = None;
    let mut at = 0;
    while let Some(k) = d.get(at..)?.windows(3).position(|w| w == [0x40, 0x00, 0x0F]) {
        let start = at + k;
        at = start + 1;
        if let Some(stacks) = cap_stacks(d, start + 3) {
            if found.is_some() {
                return None;
            }
            found = Some(stacks);
        }
    }
    found
}

fn cap_stacks(d: &[u8], at: usize) -> Option<Vec<(usize, i32, bool)>> {
    let mut r = R { d, i: at };
    let n = r.u32().ok()?;
    if n == 0 || n > 4096 {
        return None;
    }
    let mut out = Vec::new();
    for _ in 0..n {
        let extras = r.vsval().ok()?;
        if extras > 8 {
            return None;
        }
        for _ in 0..extras {
            let size = match r.u8().ok()? {
                0x1C => 6,
                0x21 => 7,
                0x2E | 0xA0 => 4,
                0x48 => 3,
                0x9F => 5,
                _ => return None,
            };
            r.bytes(size).ok()?;
        }
        let count_at = r.i;
        let count = r.u32().ok()? as i32;
        if count < 0 || r.bytes(2).ok()? != [0, 0] {
            return None;
        }
        out.push((count_at, count, extras == 0));
    }
    // What follows is the next item: a reference id and its own small stack count.
    let id = r.bytes(3).ok()?;
    if id[0] >> 6 == 3 {
        return None;
    }
    let next = r.u32().ok()?;
    (next >= 1 && next <= 4096).then_some(out)
}

/// One item stack of Fallout 4's player item list.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack4 {
    pub item: [u8; 3],
    pub count: i32,
    pub count_at: usize,
    /// No extra data on the stack (no condition, mods, owner, name...).
    pub plain: bool,
}

/// Fallout 4's whole item list, worked out from public saves. The list is a 32-bit item
/// count, then per item its reference id and a 32-bit stack count, and per stack a counted
/// run of extra data, the 32-bit count and two bytes. Right after the list comes the
/// character's animation graph, so the list must end exactly where that block starts, and
/// only one place in the form may read that way; otherwise nothing is offered.
pub fn fallout4_items(d: &[u8]) -> Option<Vec<Stack4>> {
    const GRAPH: &[u8] = b"\x13\x00BShkbAnimationGraph";
    let mark = d.windows(GRAPH.len()).position(|w| w == GRAPH)?;
    // Before the name: the block's reference id, a byte and a 32-bit number.
    let end = mark.checked_sub(3 + 1 + 4)?;
    let mut found = None;
    for at in 0..end.saturating_sub(4) {
        let mut r = R { d: &d[..end], i: at };
        let Ok(n) = r.u32() else { continue };
        if n == 0 || n > 16_384 {
            continue;
        }
        if let Some(list) = items4(&mut r, n).filter(|_| r.i == end) {
            if found.is_some() {
                return None;
            }
            found = Some(list);
        }
    }
    found
}

fn items4(r: &mut R, n: u32) -> Option<Vec<Stack4>> {
    let mut out = Vec::new();
    for _ in 0..n {
        let item: [u8; 3] = r.bytes(3).ok()?.try_into().ok()?;
        if item[0] >> 6 == 3 {
            return None;
        }
        let stacks = r.u32().ok()?;
        if stacks == 0 || stacks > 4096 {
            return None;
        }
        for _ in 0..stacks {
            let extras = r.vsval().ok()?;
            if extras > 16 {
                return None;
            }
            for _ in 0..extras {
                extra4(r)?;
            }
            let count_at = r.i;
            let count = r.u32().ok()? as i32;
            if r.bytes(2).ok()?[1] != 0 {
                return None;
            }
            out.push(Stack4 { item, count, count_at, plain: extras == 0 });
        }
    }
    Some(out)
}

/// One entry of a stack's extra data: a type byte and its payload. Only the kinds seen in
/// public saves are known; any other ends the read.
fn extra4(r: &mut R) -> Option<()> {
    let size = match r.u8().ok()? {
        0x49 => 1,
        0x48 | 0x8E => 3,
        0x23 | 0x25 | 0x2E | 0x2F | 0xA0 | 0xC9 => 4,
        0x9F => 5,
        0x1C => 6,
        0x21 => 7,
        // References with a 32-bit number each.
        0x88 => {
            let m = r.vsval().ok()? as usize;
            r.bytes(m.checked_mul(7)?).ok()?;
            return Some(());
        }
        0x35 => {
            r.bytes(2).ok()?;
            let m = r.u32().ok()? as usize;
            r.bytes(m.checked_mul(6)?).ok()?;
            return Some(());
        }
        // Display name: references, a number (-2: a name of its own follows), then a
        // counted list of (text, reference) replacements.
        0x99 => {
            r.bytes(6).ok()?;
            let kind = r.u32().ok()? as i32;
            r.bytes(2).ok()?;
            if kind == -2 {
                let len = r.u16().ok()? as usize;
                r.bytes(len).ok()?;
            }
            for _ in 0..r.vsval().ok()? {
                let len = r.u16().ok()? as usize;
                r.bytes(len + 3).ok()?;
            }
            return Some(());
        }
        _ => return None,
    };
    r.bytes(size).ok()?;
    Some(())
}

/// Fallout 4's actor values list in the player's form: a counted run of (reference id,
/// 32-bit float). It is the one run that holds the seven S.P.E.C.I.A.L. values and
/// Experience (base-game ids 0x2C2..0x2C9); any second such run means nothing is offered.
/// Returns where the float of each S.P.E.C.I.A.L. value is, and the stored experience.
pub fn fallout4_special(d: &[u8]) -> Option<([usize; 7], f32)> {
    let mut found = None;
    for at in 0..d.len() {
        let mut r = R { d, i: at };
        let Ok(n) = r.vsval() else { continue };
        if !(16..=2048).contains(&n) {
            continue;
        }
        let start = r.i;
        let Some(list) = d.get(start..start + n as usize * 7) else { continue };
        let mut special = [usize::MAX; 7];
        let mut xp = None;
        let mut ok = true;
        for (k, e) in list.chunks(7).enumerate() {
            let v = f32::from_le_bytes([e[3], e[4], e[5], e[6]]);
            if e[0] >> 6 == 3 || !v.is_finite() {
                ok = false;
                break;
            }
            if e[0] == 0x40 && e[1] == 0x02 && (0xC2..=0xC9).contains(&e[2]) {
                match e[2] {
                    0xC9 => xp = Some(v),
                    i => special[usize::from(i - 0xC2)] = start + k * 7 + 3,
                }
            }
        }
        if ok && special.iter().all(|&a| a != usize::MAX) {
            if let Some(xp) = xp {
                if found.is_some() {
                    return None;
                }
                found = Some((special, xp));
            }
        }
    }
    found
}

/// One entry of Fallout 4's perk list: the perk's reference id, its rank (1 for each rank
/// of a ranked perk, which has a form of its own; the number of issues read for a magazine
/// perk) and where that rank byte is in the form's data.
#[derive(Clone, Debug, PartialEq)]
pub struct Perk4 {
    pub perk: [u8; 3],
    pub rank: u8,
    pub rank_at: usize,
}

/// Fallout 4's perk list in the player's form, worked out from public saves: a counted run
/// of (reference id, one rank byte), followed at once by a counted run of reference ids that
/// names only perks of the first run. `known` says whether a reference id is a perk the
/// caller knows; at least half the first run must be known ones. The one place in the form
/// that reads this way is the list; none or more than one means nothing is offered.
pub fn fallout4_perks(d: &[u8], known: impl Fn([u8; 3]) -> bool) -> Option<Vec<Perk4>> {
    let mut found = None;
    for at in 0..d.len() {
        let mut r = R { d, i: at };
        let Ok(n) = r.vsval() else { continue };
        if !(3..=2048).contains(&n) {
            continue;
        }
        let start = r.i;
        let Some(list) = d.get(start..start + n as usize * 4) else { continue };
        if list.chunks(4).any(|e| e[0] >> 6 >= 2 || !(1..=10).contains(&e[3])) {
            continue;
        }
        let ids: Vec<[u8; 3]> = list.chunks(4).map(|e| [e[0], e[1], e[2]]).collect();
        if ids.iter().filter(|&&p| known(p)).count() * 2 < ids.len() {
            continue;
        }
        let mut r = R { d, i: start + n as usize * 4 };
        let Ok(m) = r.vsval() else { continue };
        let Some(second) = d.get(r.i..r.i + m as usize * 3) else { continue };
        if m == 0 || second.chunks(3).any(|e| !ids.contains(&[e[0], e[1], e[2]])) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(list.chunks(4).enumerate().map(|(k, e)| Perk4 { perk: [e[0], e[1], e[2]], rank: e[3], rank_at: start + k * 4 + 3 }).collect());
    }
    found
}

/// Skyrim's actor values list in the player's form, worked out from public saves: a
/// counted run of (actor value index, 32-bit float), where the index is one byte stored as
/// a sign-extended 32-bit number and the indices rise. It is the one such run holding the 18
/// skills (indices 6 to 23); none or more than one means nothing is offered. Returns where
/// each skill's float is, from One-handed to Enchanting.
pub fn skyrim_skills(d: &[u8]) -> Option<[usize; 18]> {
    let mut found = None;
    for at in 0..d.len() {
        let mut r = R { d, i: at };
        let Ok(n) = r.vsval() else { continue };
        if !(18..=255).contains(&n) {
            continue;
        }
        let start = r.i;
        let Some(list) = d.get(start..start + n as usize * 8) else { continue };
        let mut skills = [usize::MAX; 18];
        let mut last: Option<u8> = None;
        let mut ok = true;
        for (k, e) in list.chunks(8).enumerate() {
            let pad = if e[0] < 0x80 { 0 } else { 0xFF };
            let v = f32::from_le_bytes([e[4], e[5], e[6], e[7]]);
            if e[1..4].iter().any(|&b| b != pad) || last.is_some_and(|l| e[0] <= l) || !v.is_finite() {
                ok = false;
                break;
            }
            last = Some(e[0]);
            if (6..24).contains(&e[0]) {
                skills[usize::from(e[0] - 6)] = start + k * 8 + 4;
            }
        }
        if ok && skills.iter().all(|&a| a != usize::MAX) {
            if found.is_some() {
                return None;
            }
            found = Some(skills);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallout4_special_is_the_one_value_list_with_all_seven() {
        let mut d = vec![0xFFu8; 5];
        d.push(20 << 2);
        let mut at = [0; 7];
        for i in 0..20u8 {
            let id = if i < 7 { 0xC2 + i } else if i == 7 { 0xC9 } else { 0x10 + i };
            if i < 7 {
                at[usize::from(i)] = d.len() + 3;
            }
            d.extend_from_slice(&[0x40, 0x02, id]);
            let v: f32 = if i < 7 { f32::from(i + 1) } else if i == 7 { 1234.5 } else { 0.0 };
            d.extend_from_slice(&v.to_le_bytes());
        }
        d.extend_from_slice(&[9; 8]);
        let (places, xp) = fallout4_special(&d).unwrap();
        assert_eq!(places, at);
        assert_eq!(xp, 1234.5);
        assert_eq!(f32::from_le_bytes(d[places[6]..places[6] + 4].try_into().unwrap()), 7.0);
        // A second copy of the list: nothing.
        let twice = [d.clone(), d.clone()].concat();
        assert!(fallout4_special(&twice).is_none());
        // Without Experience: nothing.
        let mut no_xp = d.clone();
        no_xp[6 + 7 * 7 + 2] = 0x50;
        assert!(fallout4_special(&no_xp).is_none());
    }

    #[test]
    fn fallout4_perk_list_is_followed_by_its_own_ids() {
        let known = |p: [u8; 3]| p[0] == 0x41;
        // 3 perks (ranks 1, 1, 4), then 2 of them again, then other data.
        let mut d = vec![9u8, 9];
        d.extend_from_slice(&[3 << 2, 0x41, 0, 1, 1, 0x41, 0, 2, 1, 0x00, 0, 7, 4]);
        d.extend_from_slice(&[2 << 2, 0x41, 0, 1, 0x00, 0, 7, 0x55]);
        let list = fallout4_perks(&d, known).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!((list[2].perk, list[2].rank, list[2].rank_at), ([0, 0, 7], 4, 14));
        // The second run naming a perk that isn't in the first: not the list.
        let mut other = d.clone();
        other[19] = 9;
        assert!(fallout4_perks(&other, known).is_none());
        // Mostly unknown ids: not the list.
        assert!(fallout4_perks(&d, |p| p == [0x41, 0, 1]).is_none());
        // Two places that read as the list: nothing.
        let mut twice = d.clone();
        twice.extend_from_slice(&d);
        assert!(fallout4_perks(&twice, known).is_none());
    }

    #[test]
    fn skyrim_skills_are_the_one_rising_value_list_with_all_eighteen() {
        // Indices 0, 6..=23 and 0x85 (stored as 0xFFFFFF85), each with a float.
        let mut d = vec![7u8, 7, 20 << 2];
        for i in std::iter::once(0u8).chain(6..24).chain(std::iter::once(0x85)) {
            let pad = if i < 0x80 { 0 } else { 0xFF };
            d.extend_from_slice(&[i, pad, pad, pad]);
            d.extend_from_slice(&f32::from(i.max(15)).to_le_bytes());
        }
        let places = skyrim_skills(&d).unwrap();
        assert_eq!(places[0], 3 + 8 + 4);
        assert_eq!(f32::from_le_bytes(d[places[17]..places[17] + 4].try_into().unwrap()), 23.0);
        // Indices out of order: not the list.
        let mut swapped = d.clone();
        swapped.swap(3 + 8, 3 + 16);
        assert!(skyrim_skills(&swapped).is_none());
        // Two lists: nothing.
        let mut twice = d.clone();
        twice.extend_from_slice(&d);
        assert!(skyrim_skills(&twice).is_none());
    }

    #[test]
    fn fallout4_item_list_reads_to_the_animation_graph() {
        let mut d = vec![7u8; 9];
        d.extend_from_slice(&3u32.to_le_bytes());
        // A plain stack of 5.
        d.extend_from_slice(&[0x40, 0x01, 0x23, 1, 0, 0, 0, 0]);
        d.extend_from_slice(&5u32.to_le_bytes());
        d.extend_from_slice(&[0, 0]);
        // Two stacks: one with a name of its own and a text replacement, one plain.
        d.extend_from_slice(&[0x40, 0x45, 0x67, 2, 0, 0, 0, 2 << 2]);
        d.extend_from_slice(&[0x99, 0, 0, 0, 0, 0, 0, 0xFE, 0xFF, 0xFF, 0xFF, 0, 0, 3, 0, b'G', b'u', b'n', 1 << 2, 2, 0, b'I', b'0', 1, 2, 3]);
        d.extend_from_slice(&[0x88, 1 << 2, 1, 2, 3, 4, 0, 0, 0]);
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&[1, 0, 0]);
        d.extend_from_slice(&9u32.to_le_bytes());
        d.extend_from_slice(&[0, 0]);
        // Caps.
        d.extend_from_slice(&[0x40, 0x00, 0x0F, 1, 0, 0, 0, 0]);
        d.extend_from_slice(&250u32.to_le_bytes());
        d.extend_from_slice(&[0, 0]);
        let end = d.len();
        d.extend_from_slice(&[0x44, 1, 2, 1, 2, 0, 0, 0, 0x13, 0]);
        d.extend_from_slice(b"BShkbAnimationGraph");
        d.extend_from_slice(&[0; 12]);
        let list = fallout4_items(&d).unwrap();
        let brief: Vec<_> = list.iter().map(|s| (s.item, s.count, s.plain)).collect();
        assert_eq!(brief, [([0x40, 1, 0x23], 5, true), ([0x40, 0x45, 0x67], 1, false), ([0x40, 0x45, 0x67], 9, true), ([0x40, 0, 0xF], 250, true)]);
        assert_eq!(list[0].count_at, 9 + 4 + 8);
        assert_eq!(&d[list[3].count_at..list[3].count_at + 4], &250u32.to_le_bytes());
        // Extra data of an unknown kind, or a list that stops short of the graph: nothing.
        let mut odd = d.clone();
        odd[35] = 0x77;
        assert!(fallout4_items(&odd).is_none());
        let mut short = d.clone();
        short.insert(end, 0);
        assert!(fallout4_items(&short).is_none());
        assert!(fallout4_items(&d[..end]).is_none());
    }

    #[test]
    fn fallout4_caps_are_the_sum_of_their_stacks() {
        let mut d = vec![9u8; 20];
        d.extend_from_slice(&[0x40, 0x00, 0x0F]);
        d.extend_from_slice(&3u32.to_le_bytes());
        d.push(0); // plain stack
        d.extend_from_slice(&500u32.to_le_bytes());
        d.extend_from_slice(&[0, 0]);
        d.extend_from_slice(&[1 << 2, 0x21, 1, 2, 3, 0, 0, 0, 0]); // one entry: owner
        d.extend_from_slice(&7u32.to_le_bytes());
        d.extend_from_slice(&[0, 0]);
        d.extend_from_slice(&[2 << 2, 0x1C, 0, 0, 0, 1, 2, 3, 0x9F, 1, 0, 0x40, 0, 0x14]);
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&[0, 0]);
        let next = d.len();
        d.extend_from_slice(&[0x41, 2, 3, 1, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0]);
        let stacks = fallout4_caps(&d).unwrap();
        assert_eq!(stacks.iter().map(|s| (s.1, s.2)).collect::<Vec<_>>(), [(500, true), (7, false), (1, false)]);
        assert_eq!(stacks[0].0, 28);
        // Extra data of an unknown kind, or a second place that reads as caps: nothing is offered.
        let mut odd = d.clone();
        odd[35] = 0x77;
        assert!(fallout4_caps(&odd).is_none());
        let mut twice = d.clone();
        twice.extend_from_slice(&d[20..next + 7]);
        assert!(fallout4_caps(&twice).is_none());
    }
}
