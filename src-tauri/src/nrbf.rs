//! Analyseur et modificateur de sauvegardes .NET BinaryFormatter (MS-NRBF), très utilisé par Unity.
//!
//! Le flux est lu enregistrement par enregistrement (classes, tableaux, références, valeurs nulles…) :
//! on reconstruit l'arbre des objets et on expose les feuilles scalaires avec un chemin unique
//! (`Joueur › Inventaire › _items › [2] › count`) et leur position exacte. Les valeurs de taille
//! fixe s'écrivent sur place ; une chaîne peut changer de longueur car NRBF ne référence jamais
//! d'octets par leur position (seulement des identifiants d'objets).

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::rc::Rc;

const MAX_LEAVES: usize = 60_000;
const MAX_DEPTH: usize = 80;
const MAX_ARRAY_EXPOSED: usize = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NrbfType {
    Bool,
    Byte,
    SByte,
    Int16,
    UInt16,
    Int32,
    UInt32,
    Int64,
    UInt64,
    Single,
    Double,
    Str,
}

#[derive(Debug, Clone)]
pub struct NrbfProperty {
    pub path: Vec<String>,
    pub kind: String, // "number" | "string" | "boolean"
    pub value: Value,
    pub val_offset: usize,
    pub val_size: usize,
    pub prop_type: NrbfType,
}

pub struct NrbfDoc {
    pub props: Vec<NrbfProperty>,
    /// Vrai si la lecture s'est arrêtée avant `MessageEnd` (enregistrement inconnu).
    pub partial: bool,
}

/// En-tête de flux BinaryFormatter : [0][rootId][headerId][major = 1][minor = 0].
/// `rootId` et `headerId` varient selon l'outil qui a écrit le flux : on ne les impose pas.
pub fn is_nrbf(b: &[u8]) -> bool {
    b.len() >= 17 && b[0] == 0x00 && b[9..13] == [1, 0, 0, 0] && b[13..17] == [0, 0, 0, 0]
}

#[derive(Clone)]
struct Member {
    name: String,
    bt: u8,
    prim: u8,
}

struct ClassMeta {
    name: String,
    members: Vec<Member>,
}

struct P<'a> {
    b: &'a [u8],
    off: usize,
    classes: HashMap<i32, Rc<ClassMeta>>,
    out: Vec<NrbfProperty>,
    root_id: i32,
    truncated: bool,
}

/// `<Gold>k__BackingField` → `Gold`.
fn clean_member(name: &str) -> String {
    name.strip_prefix('<').and_then(|n| n.strip_suffix(">k__BackingField")).unwrap_or(name).to_string()
}

/// `System.Collections.Generic.List`1[[Item, Game]]` → `List`.
fn short_name(full: &str) -> String {
    let base = full.split(['`', '[']).next().unwrap_or(full);
    base.rsplit('.').next().unwrap_or(base).to_string()
}

impl<'a> P<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.off.checked_add(n)?;
        let s = self.b.get(self.off..end)?;
        self.off = end;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    /// Chaîne préfixée par sa longueur (entier 7 bits) ; renvoie aussi la position de début.
    fn lps(&mut self) -> Option<(String, usize)> {
        let start = self.off;
        let mut len = 0usize;
        for shift in (0..35).step_by(7) {
            let byte = self.u8()?;
            len |= ((byte & 0x7f) as usize) << shift;
            if byte & 0x80 == 0 {
                let s = self.take(len)?;
                return Some((String::from_utf8_lossy(s).into_owned(), start));
            }
        }
        None
    }

    fn leaf(&mut self, path: &[String], kind: &str, value: Value, off: usize, size: usize, ty: NrbfType) {
        if self.out.len() >= MAX_LEAVES {
            self.truncated = true;
            return;
        }
        self.out.push(NrbfProperty { path: path.to_vec(), kind: kind.into(), value, val_offset: off, val_size: size, prop_type: ty });
    }

    /// Valeur primitive brute (sans en-tête d'enregistrement).
    fn prim(&mut self, pt: u8, path: &[String], expose: bool) -> Option<()> {
        let off = self.off;
        macro_rules! num {
            ($n:expr, $t:ty, $nt:expr, $conv:expr) => {{
                let raw = self.take($n)?;
                if expose {
                    let v = <$t>::from_le_bytes(raw.try_into().ok()?);
                    if let Some(val) = $conv(v) {
                        self.leaf(path, "number", val, off, $n, $nt);
                    }
                }
                Some(())
            }};
        }
        match pt {
            1 => {
                let v = self.u8()?;
                if expose {
                    self.leaf(path, "boolean", Value::Bool(v != 0), off, 1, NrbfType::Bool);
                }
                Some(())
            }
            2 => num!(1, u8, NrbfType::Byte, |v| Some(json!(v))),
            10 => num!(1, i8, NrbfType::SByte, |v| Some(json!(v))),
            7 => num!(2, i16, NrbfType::Int16, |v| Some(json!(v))),
            14 => num!(2, u16, NrbfType::UInt16, |v| Some(json!(v))),
            8 => num!(4, i32, NrbfType::Int32, |v| Some(json!(v))),
            15 => num!(4, u32, NrbfType::UInt32, |v| Some(json!(v))),
            9 => num!(8, i64, NrbfType::Int64, |v| Some(json!(v))),
            16 => num!(8, u64, NrbfType::UInt64, |v| Some(json!(v))),
            11 => num!(4, f32, NrbfType::Single, |v: f32| {
                let d: f64 = format!("{v}").parse().ok()?;
                serde_json::Number::from_f64(d).map(Value::Number)
            }),
            6 => num!(8, f64, NrbfType::Double, |v: f64| serde_json::Number::from_f64(v).map(Value::Number)),
            // Char (UTF-8, 1 à 4 octets), Decimal (texte), TimeSpan / DateTime (8 octets) : lus, non exposés.
            3 => {
                let first = self.u8()?;
                let extra = match first {
                    0..=0x7f => 0,
                    0xc0..=0xdf => 1,
                    0xe0..=0xef => 2,
                    0xf0..=0xf7 => 3,
                    _ => return None,
                };
                self.take(extra)?;
                Some(())
            }
            5 | 18 => self.lps().map(|_| ()),
            12 | 13 => self.take(8).map(|_| ()),
            17 => Some(()),
            _ => None,
        }
    }

    fn prim_width(pt: u8) -> Option<usize> {
        Some(match pt {
            1 | 2 | 10 => 1,
            7 | 14 => 2,
            8 | 15 | 11 => 4,
            9 | 16 | 6 | 12 | 13 => 8,
            _ => return None,
        })
    }

    /// Informations complémentaires d'un type binaire (MemberTypeInfo / BinaryArray).
    fn additional(&mut self, bt: u8) -> Option<u8> {
        match bt {
            0 | 7 => self.u8(),
            3 => self.lps().map(|_| 0),
            4 => {
                self.lps()?;
                self.i32()?;
                Some(0)
            }
            1 | 2 | 5 | 6 => Some(0),
            _ => None,
        }
    }

    fn members(&mut self, meta: &ClassMeta, path: &mut Vec<String>, depth: usize) -> Option<()> {
        for m in &meta.members {
            path.push(clean_member(&m.name));
            let r = if m.bt == 0 { self.prim(m.prim, path, true) } else { self.record(path, false, depth + 1).map(|_| ()) };
            path.pop();
            r?;
        }
        Some(())
    }

    /// Lit les éléments d'un tableau d'enregistrements (`count` emplacements, les « null multiples » en comptent plusieurs).
    fn slots(&mut self, count: usize, path: &mut Vec<String>, depth: usize) -> Option<()> {
        let mut i = 0usize;
        while i < count {
            path.push(format!("[{i}]"));
            let first = self.out.len();
            let r = self.record(path, false, depth + 1);
            // Paire clé/valeur : on nomme l'entrée d'après sa clé et on retire la clé des champs modifiables.
            let idx_depth = path.len() - 1;
            if let Some(pos) = self.out[first..].iter().position(|l| l.path.len() == idx_depth + 2 && l.path[idx_depth + 1].eq_ignore_ascii_case("key")) {
                let key = self.out.remove(first + pos);
                let shown = match &key.value {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let label = format!("[{i}] {shown}");
                for leaf in &mut self.out[first..] {
                    if leaf.path.len() > idx_depth {
                        leaf.path[idx_depth] = label.clone();
                    }
                }
            }
            path.pop();
            i += r?.max(1);
        }
        Some(())
    }

    /// Lit un enregistrement. Renvoie le nombre d'emplacements qu'il occupe (> 1 pour les nulls multiples).
    fn record(&mut self, path: &mut Vec<String>, top: bool, depth: usize) -> Option<usize> {
        if depth > MAX_DEPTH {
            return None;
        }
        let tag = self.u8()?;
        match tag {
            // BinaryLibrary : suivi de l'enregistrement qu'il introduit.
            12 => {
                self.i32()?;
                self.lps()?;
                self.record(path, top, depth + 1)
            }
            // ClassWithId
            1 => {
                let id = self.i32()?;
                let meta_id = self.i32()?;
                let meta = self.classes.get(&meta_id)?.clone();
                self.classes.insert(id, meta.clone());
                self.object(id, &meta, path, top, depth)
            }
            // SystemClassWithMembersAndTypes / ClassWithMembersAndTypes
            4 | 5 => {
                let id = self.i32()?;
                let (name, _) = self.lps()?;
                let n = self.i32()?;
                if !(0..=4096).contains(&n) {
                    return None;
                }
                let mut names = Vec::new();
                for _ in 0..n {
                    names.push(self.lps()?.0);
                }
                let mut bts = Vec::new();
                for _ in 0..n {
                    bts.push(self.u8()?);
                }
                let mut members = Vec::new();
                for (nm, bt) in names.into_iter().zip(bts) {
                    let prim = self.additional(bt)?;
                    members.push(Member { name: nm, bt, prim });
                }
                if tag == 5 {
                    self.i32()?;
                }
                let meta = Rc::new(ClassMeta { name, members });
                self.classes.insert(id, meta.clone());
                self.object(id, &meta, path, top, depth)
            }
            // BinaryObjectString
            6 => {
                let id = self.i32()?;
                let (s, start) = self.lps()?;
                let n = self.off - start;
                let pushed = top && id != self.root_id;
                if pushed {
                    path.push(format!("String#{id}"));
                }
                self.leaf(path, "string", Value::String(s), start, n, NrbfType::Str);
                if pushed {
                    path.pop();
                }
                Some(1)
            }
            // BinaryArray
            7 => {
                let id = self.i32()?;
                let atype = self.u8()?;
                let rank = self.i32()?;
                if !(1..=16).contains(&rank) {
                    return None;
                }
                let mut total = 1usize;
                for _ in 0..rank {
                    let l = self.i32()?;
                    if l < 0 {
                        return None;
                    }
                    total = total.checked_mul(l as usize)?;
                }
                if atype >= 3 {
                    self.take(rank as usize * 4)?;
                }
                let bt = self.u8()?;
                let prim = self.additional(bt)?;
                if total > 10_000_000 {
                    return None;
                }
                self.array_body(id, bt, prim, total, path, top, depth).map(|_| 1)
            }
            // MemberPrimitiveTyped
            8 => {
                let pt = self.u8()?;
                self.prim(pt, path, true)?;
                Some(1)
            }
            // MemberReference, ObjectNull
            9 => {
                self.i32()?;
                Some(1)
            }
            10 => Some(1),
            13 => Some(self.u8()? as usize),
            14 => {
                let n = self.i32()?;
                (n >= 0).then_some(n as usize)
            }
            // ArraySinglePrimitive
            15 => {
                let id = self.i32()?;
                let len = self.i32()?;
                let pt = self.u8()?;
                if len < 0 || len > 10_000_000 {
                    return None;
                }
                self.array_body(id, 0, pt, len as usize, path, top, depth).map(|_| 1)
            }
            // ArraySingleObject / ArraySingleString
            16 | 17 => {
                let id = self.i32()?;
                let len = self.i32()?;
                if len < 0 || len > 10_000_000 {
                    return None;
                }
                let bt = if tag == 17 { 1 } else { 2 };
                self.array_body(id, bt, 0, len as usize, path, top, depth).map(|_| 1)
            }
            _ => None,
        }
    }

    fn object(&mut self, id: i32, meta: &Rc<ClassMeta>, path: &mut Vec<String>, top: bool, depth: usize) -> Option<usize> {
        let pushed = top && id != self.root_id;
        if pushed {
            path.push(format!("{}#{id}", short_name(&meta.name)));
        }
        let r = self.members(meta, path, depth);
        if pushed {
            path.pop();
        }
        r.map(|_| 1)
    }

    fn array_body(&mut self, id: i32, bt: u8, prim: u8, total: usize, path: &mut Vec<String>, top: bool, depth: usize) -> Option<()> {
        let pushed = top && id != self.root_id;
        if pushed {
            path.push(format!("Array#{id}"));
        }
        let r = (|| {
            if bt == 0 {
                let width = Self::prim_width(prim);
                // Blobs d'octets / Char / Decimal : on saute sans exposer.
                let expose = total <= MAX_ARRAY_EXPOSED && !matches!(prim, 2 | 10 | 3 | 5 | 12 | 13) || (total <= 32 && matches!(prim, 2 | 10));
                if let (false, Some(w)) = (expose, width) {
                    self.take(total.checked_mul(w)?)?;
                    return Some(());
                }
                for i in 0..total {
                    path.push(format!("[{i}]"));
                    let r = self.prim(prim, path, expose);
                    path.pop();
                    r?;
                }
                Some(())
            } else {
                self.slots(total, path, depth)
            }
        })();
        if pushed {
            path.pop();
        }
        r
    }
}

/// Analyse un flux NRBF. `None` si ce n'en est pas un ou s'il ne contient aucun champ scalaire.
pub fn parse_nrbf(b: &[u8]) -> Option<NrbfDoc> {
    if !is_nrbf(b) {
        return None;
    }
    let root_id = i32::from_le_bytes(b[1..5].try_into().ok()?);
    let mut p = P { b, off: 17, classes: HashMap::new(), out: Vec::new(), root_id, truncated: false };
    let mut partial = false;
    loop {
        match b.get(p.off) {
            None => {
                partial = true;
                break;
            }
            Some(0x0B) => break,
            Some(_) => {}
        }
        if p.record(&mut Vec::new(), true, 0).is_none() {
            partial = true;
            break;
        }
    }
    if p.out.is_empty() {
        return None;
    }
    Some(NrbfDoc { partial: partial || p.truncated, props: p.out })
}

pub fn nrbf_to_fields(props: &[NrbfProperty]) -> Vec<Field> {
    props.iter().map(|p| Field { path: p.path.clone(), kind: p.kind.clone(), value: p.value.clone() }).collect()
}

fn write_7bit(out: &mut Vec<u8>, mut v: usize) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn int_in_range(v: &Value, lo: i128, hi: i128, name: &str) -> Result<i128> {
    let n: i128 = if let Some(i) = v.as_i64() {
        i as i128
    } else if let Some(u) = v.as_u64() {
        u as i128
    } else if let Some(f) = v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e19) {
        f as i128
    } else {
        return msg(format!("« {name} » attend un nombre entier."));
    };
    if n < lo || n > hi {
        return msg(format!("« {name} » : valeur hors limites ({lo} à {hi})."));
    }
    Ok(n)
}

/// Applique les modifications et renvoie le nouveau flux (les chaînes peuvent changer de longueur).
pub fn apply_nrbf_changes(raw: &[u8], props: &[NrbfProperty], changes: &[FieldChange]) -> Result<Vec<u8>> {
    let index: HashMap<&Vec<String>, usize> = props.iter().enumerate().map(|(i, p)| (&p.path, i)).collect();
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    for ch in changes {
        let label = ch.path.join(" › ");
        let Some(&i) = index.get(&ch.path) else {
            return msg(format!("Champ .NET « {label} » introuvable."));
        };
        let p = &props[i];
        let num = |name: &str| ch.value.as_f64().ok_or_else(|| AppError::Msg(format!("« {name} » attend un nombre.")));
        let bytes: Vec<u8> = match p.prop_type {
            NrbfType::Bool => vec![ch.value.as_bool().ok_or_else(|| AppError::Msg(format!("« {label} » attend un booléen.")))? as u8],
            NrbfType::Byte => vec![int_in_range(&ch.value, 0, 255, &label)? as u8],
            NrbfType::SByte => vec![int_in_range(&ch.value, -128, 127, &label)? as i8 as u8],
            NrbfType::Int16 => (int_in_range(&ch.value, i16::MIN as i128, i16::MAX as i128, &label)? as i16).to_le_bytes().to_vec(),
            NrbfType::UInt16 => (int_in_range(&ch.value, 0, u16::MAX as i128, &label)? as u16).to_le_bytes().to_vec(),
            NrbfType::Int32 => (int_in_range(&ch.value, i32::MIN as i128, i32::MAX as i128, &label)? as i32).to_le_bytes().to_vec(),
            NrbfType::UInt32 => (int_in_range(&ch.value, 0, u32::MAX as i128, &label)? as u32).to_le_bytes().to_vec(),
            NrbfType::Int64 => (int_in_range(&ch.value, i64::MIN as i128, i64::MAX as i128, &label)? as i64).to_le_bytes().to_vec(),
            NrbfType::UInt64 => (int_in_range(&ch.value, 0, u64::MAX as i128, &label)? as u64).to_le_bytes().to_vec(),
            NrbfType::Single => (num(&label)? as f32).to_le_bytes().to_vec(),
            NrbfType::Double => num(&label)?.to_le_bytes().to_vec(),
            NrbfType::Str => {
                let s = ch.value.as_str().ok_or_else(|| AppError::Msg(format!("« {label} » attend du texte.")))?;
                let mut v = Vec::new();
                write_7bit(&mut v, s.len());
                v.extend_from_slice(s.as_bytes());
                v
            }
        };
        edits.push((p.val_offset, p.val_size, bytes));
    }
    edits.sort_by(|a, b| b.0.cmp(&a.0));
    edits.dedup_by(|a, b| a.0 == b.0);
    let mut out = raw.to_vec();
    for (off, old, bytes) in edits {
        if off + old > out.len() {
            return msg("Position invalide dans le flux .NET.");
        }
        out.splice(off..off + old, bytes);
    }
    match parse_nrbf(&out) {
        Some(d) if d.props.len() == props.len() => Ok(out),
        _ => msg("La modification rendrait la sauvegarde illisible : rien n'a été écrit."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lps(buf: &mut Vec<u8>, s: &str) {
        write_7bit(buf, s.len());
        buf.extend_from_slice(s.as_bytes());
    }
    fn i32b(buf: &mut Vec<u8>, v: i32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    fn header() -> Vec<u8> {
        let mut b = vec![0u8];
        i32b(&mut b, 1);
        i32b(&mut b, -1);
        i32b(&mut b, 1);
        i32b(&mut b, 0);
        b
    }

    /// Le cas historique : une classe avec 3 primitives.
    fn flat() -> Vec<u8> {
        let mut b = header();
        b.push(0x0C);
        i32b(&mut b, 2);
        lps(&mut b, "Assembly-CSharp");
        b.push(0x05);
        i32b(&mut b, 1);
        lps(&mut b, "GameSaveData");
        i32b(&mut b, 3);
        for n in ["gold", "supplies", "isKingAlive"] {
            lps(&mut b, n);
        }
        b.extend_from_slice(&[0, 0, 0, 8, 8, 1]);
        i32b(&mut b, 2);
        i32b(&mut b, 150);
        i32b(&mut b, 80);
        b.push(1);
        b.push(0x0B);
        b
    }

    /// Un joueur (chaîne + niveau + classe imbriquée + tableau de 3 ints) et une liste d'objets
    /// dont le second utilise ClassWithId, suivi de nulls.
    fn nested() -> Vec<u8> {
        let mut b = header();
        b.push(0x0C);
        i32b(&mut b, 2);
        lps(&mut b, "Game");
        // Racine (id 1) : <Name>k__BackingField (string), level (int), stats (classe), scores (int[]), items (object[])
        b.push(0x05);
        i32b(&mut b, 1);
        lps(&mut b, "Game.Player");
        i32b(&mut b, 5);
        for n in ["<Name>k__BackingField", "level", "stats", "scores", "items"] {
            lps(&mut b, n);
        }
        b.extend_from_slice(&[1, 0, 4, 7, 5]);
        b.push(8); // level : Int32
        lps(&mut b, "Game.Stats");
        i32b(&mut b, 2);
        b.push(8); // scores : tableau de primitives Int32
        i32b(&mut b, 2);
        // valeurs
        b.push(0x06);
        i32b(&mut b, 3);
        lps(&mut b, "Aria");
        i32b(&mut b, 27);
        // stats : classe imbriquée (id 4)
        b.push(0x05);
        i32b(&mut b, 4);
        lps(&mut b, "Game.Stats");
        i32b(&mut b, 2);
        lps(&mut b, "hp");
        lps(&mut b, "speed");
        b.extend_from_slice(&[0, 0, 8, 11]);
        i32b(&mut b, 2);
        i32b(&mut b, 100);
        b.extend_from_slice(&2.5f32.to_le_bytes());
        // scores : ArraySinglePrimitive (id 5)
        b.push(15);
        i32b(&mut b, 5);
        i32b(&mut b, 3);
        b.push(8);
        for v in [10, 20, 30] {
            i32b(&mut b, v);
        }
        // items : ArraySingleObject (id 6) de 4 emplacements : objet, ClassWithId, null x2
        b.push(16);
        i32b(&mut b, 6);
        i32b(&mut b, 4);
        b.push(0x05);
        i32b(&mut b, 7);
        lps(&mut b, "Game.Item");
        i32b(&mut b, 2);
        lps(&mut b, "id");
        lps(&mut b, "count");
        b.extend_from_slice(&[1, 0, 8]);
        i32b(&mut b, 2);
        b.push(0x06);
        i32b(&mut b, 8);
        lps(&mut b, "sword");
        i32b(&mut b, 1);
        b.push(1); // ClassWithId
        i32b(&mut b, 9);
        i32b(&mut b, 7);
        b.push(0x06);
        i32b(&mut b, 10);
        lps(&mut b, "potion");
        i32b(&mut b, 5);
        b.push(13); // ObjectNullMultiple256
        b.push(2);
        b.push(0x0B);
        b
    }

    fn get<'a>(props: &'a [NrbfProperty], p: &[&str]) -> &'a NrbfProperty {
        props.iter().find(|x| x.path.iter().map(|s| s.as_str()).eq(p.iter().copied())).unwrap_or_else(|| panic!("introuvable : {p:?}"))
    }

    #[test]
    fn classe_a_plat_et_modification() {
        let data = flat();
        assert!(is_nrbf(&data));
        let doc = parse_nrbf(&data).unwrap();
        assert!(!doc.partial);
        assert_eq!(doc.props.len(), 3);
        assert_eq!(get(&doc.props, &["gold"]).value, json!(150));
        assert_eq!(get(&doc.props, &["isKingAlive"]).value, json!(true));
        let ch = vec![
            FieldChange { path: vec!["gold".into()], value: json!(999_999) },
            FieldChange { path: vec!["isKingAlive".into()], value: json!(false) },
        ];
        let out = apply_nrbf_changes(&data, &doc.props, &ch).unwrap();
        let again = parse_nrbf(&out).unwrap();
        assert_eq!(get(&again.props, &["gold"]).value, json!(999_999));
        assert_eq!(get(&again.props, &["supplies"]).value, json!(80));
        assert_eq!(get(&again.props, &["isKingAlive"]).value, json!(false));
    }

    #[test]
    fn objets_imbriques_tableaux_et_classwithid() {
        let data = nested();
        let doc = parse_nrbf(&data).unwrap();
        assert!(!doc.partial, "lecture complète attendue");
        let p = &doc.props;
        assert_eq!(get(p, &["Name"]).value, json!("Aria"));
        assert_eq!(get(p, &["level"]).value, json!(27));
        assert_eq!(get(p, &["stats", "hp"]).value, json!(100));
        assert_eq!(get(p, &["stats", "speed"]).value, json!(2.5));
        assert_eq!(get(p, &["scores", "[2]"]).value, json!(30));
        // Deux objets de même classe : les champs `count` restent distincts.
        assert_eq!(get(p, &["items", "[0]", "count"]).value, json!(1));
        assert_eq!(get(p, &["items", "[1]", "count"]).value, json!(5));
        assert_eq!(get(p, &["items", "[1]", "id"]).value, json!("potion"));
    }

    #[test]
    fn modifier_le_second_objet_ne_touche_pas_le_premier_et_allonge_les_chaines() {
        let data = nested();
        let doc = parse_nrbf(&data).unwrap();
        let ch = vec![
            FieldChange { path: vec!["items".into(), "[1]".into(), "count".into()], value: json!(99) },
            FieldChange { path: vec!["Name".into()], value: json!("Alexandre le Grand") },
            FieldChange { path: vec!["items".into(), "[1]".into(), "id".into()], value: json!("élixir") },
        ];
        let out = apply_nrbf_changes(&data, &doc.props, &ch).unwrap();
        assert!(out.len() > data.len());
        let again = parse_nrbf(&out).unwrap();
        assert!(!again.partial);
        assert_eq!(again.props.len(), doc.props.len());
        assert_eq!(get(&again.props, &["items", "[0]", "count"]).value, json!(1));
        assert_eq!(get(&again.props, &["items", "[1]", "count"]).value, json!(99));
        assert_eq!(get(&again.props, &["Name"]).value, json!("Alexandre le Grand"));
        assert_eq!(get(&again.props, &["items", "[1]", "id"]).value, json!("élixir"));
        assert_eq!(get(&again.props, &["scores", "[1]"]).value, json!(20));
    }

    #[test]
    fn flux_tronque_ou_corrompu_ne_plante_pas() {
        let data = nested();
        for cut in 17..data.len() {
            let _ = parse_nrbf(&data[..cut]);
        }
        let mut junk = data.clone();
        for i in (20..junk.len()).step_by(11) {
            junk[i] = junk[i].wrapping_add(97);
            let _ = parse_nrbf(&junk);
        }
    }
}
