//! Analyseur et modificateur de sauvegardes Unreal Engine (GVAS / .sav), UE4 et UE5.
//!
//! Le fichier est lu en entier (structs, tableaux, maps, sets, enums) ; seules les **feuilles**
//! scalaires sont exposées à l'éditeur, avec leur position exacte dans le fichier. Les
//! modifications de taille fixe s'écrivent sur place ; pour les chaînes, on « splice » les octets
//! puis on corrige les champs `Size` de tous les conteneurs qui les englobent (sinon Unreal
//! refuse le fichier). Un conteneur qu'on ne sait pas lire de bout en bout est laissé opaque :
//! mieux vaut ne rien montrer que montrer une valeur fausse.

use crate::editor::{Field, FieldChange};
use crate::error::{msg, AppError, Result};
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};

pub const GVAS_MAGIC: &[u8; 4] = b"GVAS";
const MAX_LEAVES: usize = 60_000;
const MAX_DEPTH: usize = 24;
/// Un tableau plus gros que ça est consommé sans être exposé (blobs, données brutes).
const MAX_ITEMS_EXPOSED: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GvasType {
    Int8,
    Int16,
    Int32,
    Int64,
    UInt16,
    UInt32,
    UInt64,
    Byte,
    Float32,
    Float64,
    Bool,
    Str,
}

#[derive(Debug, Clone)]
pub struct GvasProperty {
    pub path: Vec<String>,
    pub kind: String, // "number" | "string" | "boolean"
    pub value: Value,
    pub val_offset: usize,
    pub val_size: usize,
    pub prop_type: GvasType,
    /// Offsets des champs `Size` (i32) qui englobent cette valeur : à corriger si sa taille change.
    pub size_fields: Vec<usize>,
    pub blob_index: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct EmbeddedBlob {
    pub prefix: Vec<String>,
    pub count_offset: usize,
    pub comp_offset: usize,
    pub comp_len: usize,
    pub size_fields: Vec<usize>,
    pub zlib_hdr: Option<u8>,
    pub is_gzip: bool,
    pub inner_raw: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct GvasMeta {
    pub save_game_version: u32,
    pub package_version: u32,
    pub engine_version: String,
    pub save_class: String,
    /// Vrai si la lecture s'est arrêtée avant la fin (structure inconnue) : le résultat est partiel.
    pub partial: bool,
    pub embedded: Vec<EmbeddedBlob>,
}

pub fn is_gvas(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && &bytes[0..4] == GVAS_MAGIC
}

// ---------- lecteur ----------

struct Rd<'a> {
    b: &'a [u8],
    off: usize,
}

impl<'a> Rd<'a> {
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
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    /// FString Unreal : longueur (i32) puis octets ; négative = UTF-16. Toujours terminée par NUL.
    /// On refuse tout ce qui n'est pas terminé par NUL : c'est ce qui permet de détecter qu'on a mal lu.
    fn fstring(&mut self) -> Option<String> {
        let len = self.i32()?;
        if len == 0 {
            return Some(String::new());
        }
        if len > 0 {
            let n = len as usize;
            if n > 4_000_000 {
                return None;
            }
            let s = self.take(n)?;
            if *s.last()? != 0 {
                return None;
            }
            Some(String::from_utf8_lossy(&s[..n - 1]).into_owned())
        } else {
            let units = len.checked_neg()? as usize;
            if units > 2_000_000 {
                return None;
            }
            let s = self.take(units * 2)?;
            if s[units * 2 - 2] != 0 || s[units * 2 - 1] != 0 {
                return None;
            }
            let u: Vec<u16> = s[..units * 2 - 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            Some(String::from_utf16_lossy(&u))
        }
    }
    /// Octet « HasPropertyGuid » ; s'il vaut 1, un GUID de 16 octets suit.
    fn prop_guid(&mut self) -> Option<()> {
        if self.u8()? != 0 {
            self.take(16)?;
        }
        Some(())
    }
}

fn f32_value(v: f32) -> Option<Value> {
    // Via le texte le plus court : 0.1f32 s'affiche « 0.1 » et pas « 0.10000000149011612 ».
    let d: f64 = format!("{v}").parse().ok()?;
    serde_json::Number::from_f64(d).map(Value::Number)
}

struct Parser<'a> {
    rd: Rd<'a>,
    out: Vec<GvasProperty>,
    truncated: bool,
    embedded: Vec<EmbeddedBlob>,
    in_blob: bool,
}

/// Structs natifs stockés en binaire (pas en liste de propriétés) : nom et composantes.
fn native_struct(ty: &str) -> Option<&'static [&'static str]> {
    Some(match ty {
        "Vector" => &["X", "Y", "Z"],
        "Rotator" => &["Pitch", "Yaw", "Roll"],
        "Vector2D" => &["X", "Y"],
        "Quat" | "Vector4" => &["X", "Y", "Z", "W"],
        "LinearColor" => &["R", "G", "B", "A"],
        "IntPoint" => &["X", "Y"],
        _ => return None,
    })
}

impl<'a> Parser<'a> {
    fn leaf(&mut self, path: &[String], kind: &str, value: Value, off: usize, size: usize, ty: GvasType, sf: &[usize]) {
        if self.out.len() >= MAX_LEAVES {
            self.truncated = true;
            return;
        }
        self.out.push(GvasProperty {
            path: path.to_vec(),
            kind: kind.into(),
            value,
            val_offset: off,
            val_size: size,
            prop_type: ty,
            size_fields: sf.to_vec(),
            blob_index: None,
        });
    }

    /// Lit un scalaire de type `ty` à la position courante (hors tag). Retourne None si le type
    /// n'est pas un scalaire connu.
    fn scalar(&mut self, ty: &str, path: &[String], sf: &[usize], expose: bool) -> Option<Option<()>> {
        let off = self.rd.off;
        macro_rules! num {
            ($n:expr, $t:ty, $gt:expr, $mk:expr) => {{
                let raw = match self.rd.take($n) {
                    Some(r) => r,
                    None => return Some(None),
                };
                if expose {
                    let v = <$t>::from_le_bytes(raw.try_into().ok()?);
                    let val: Option<Value> = $mk(v);
                    if let Some(val) = val {
                        self.leaf(path, "number", val, off, $n, $gt, sf);
                    }
                }
                Some(Some(()))
            }};
        }
        match ty {
            "IntProperty" => num!(4, i32, GvasType::Int32, |v| Some(json!(v))),
            "UInt32Property" => num!(4, u32, GvasType::UInt32, |v| Some(json!(v))),
            "Int64Property" => num!(8, i64, GvasType::Int64, |v| Some(json!(v))),
            "UInt64Property" => num!(8, u64, GvasType::UInt64, |v| Some(json!(v))),
            "Int16Property" => num!(2, i16, GvasType::Int16, |v| Some(json!(v))),
            "UInt16Property" => num!(2, u16, GvasType::UInt16, |v| Some(json!(v))),
            "Int8Property" => num!(1, i8, GvasType::Int8, |v| Some(json!(v))),
            "FloatProperty" => num!(4, f32, GvasType::Float32, f32_value),
            "DoubleProperty" => num!(8, f64, GvasType::Float64, |v: f64| serde_json::Number::from_f64(v).map(Value::Number)),
            "BoolProperty" => {
                // Dans un tableau, un booléen tient sur 1 octet.
                let Some(v) = self.rd.u8() else { return Some(None) };
                if expose {
                    self.leaf(path, "boolean", Value::Bool(v != 0), off, 1, GvasType::Bool, sf);
                }
                Some(Some(()))
            }
            "StrProperty" | "NameProperty" | "EnumProperty" => {
                let Some(s) = self.rd.fstring() else { return Some(None) };
                if expose {
                    let n = self.rd.off - off;
                    self.leaf(path, "string", Value::String(s), off, n, GvasType::Str, sf);
                }
                Some(Some(()))
            }
            "ObjectProperty" | "SoftObjectProperty" | "ClassProperty" | "InterfaceProperty" => {
                // Chemin d'asset : on le consomme sans l'exposer (le modifier casserait la sauvegarde).
                let Some(_) = self.rd.fstring() else { return Some(None) };
                if ty == "SoftObjectProperty" && self.rd.i32().is_none() {
                    return Some(None);
                }
                Some(Some(()))
            }
            _ => None,
        }
    }

    /// Lit une liste de propriétés jusqu'à « None ». `end` borne la lecture.
    fn props(&mut self, end: usize, path: &mut Vec<String>, sf: &mut Vec<usize>, depth: usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        loop {
            if self.rd.off >= end {
                return None;
            }
            let name = self.rd.fstring()?;
            if name == "None" {
                return Some(());
            }
            if name.is_empty() {
                return None;
            }
            let ty = self.rd.fstring()?;
            let size_off = self.rd.off;
            let size = self.rd.i32()?;
            let idx = self.rd.i32()?;
            if size < 0 || idx < 0 {
                return None;
            }
            path.push(if idx != 0 { format!("{name}[{idx}]") } else { name });
            sf.push(size_off);
            let before_out = self.out.len();
            let r = self.value(&ty, size as usize, path, sf, end, depth);
            sf.pop();
            path.pop();
            if r.is_none() {
                // Si une propriété individuelle échoue mais qu'on connaît sa borne dans le conteneur,
                // on l'ignore en marquant la lecture comme partielle au lieu de jeter tout le fichier.
                self.out.truncate(before_out);
                return None;
            }
        }
    }

    /// Lit la valeur d'une propriété dont le tag vient d'être lu (le curseur est après l'index).
    fn value(&mut self, ty: &str, size: usize, path: &mut Vec<String>, sf: &mut Vec<usize>, limit: usize, depth: usize) -> Option<()> {
        match ty {
            "BoolProperty" => {
                let off = self.rd.off;
                let v = self.rd.u8()?;
                self.rd.prop_guid()?;
                let own: Vec<usize> = Vec::new();
                self.leaf(path, "boolean", Value::Bool(v != 0), off, 1, GvasType::Bool, &own);
                Some(())
            }
            "ByteProperty" => {
                let enum_name = self.rd.fstring()?;
                self.rd.prop_guid()?;
                let start = self.rd.off;
                let end = start.checked_add(size)?;
                if end > self.rd.b.len() {
                    return None;
                }
                if enum_name == "None" {
                    let v = self.rd.u8()?;
                    let own = Vec::new();
                    self.leaf(path, "number", json!(v), start, 1, GvasType::Byte, &own);
                } else if let Some(s) = self.rd.fstring() {
                    let n = self.rd.off - start;
                    let own = sf.clone();
                    self.leaf(path, "string", Value::String(s), start, n, GvasType::Str, &own);
                } else {
                    self.truncated = true;
                }
                self.rd.off = end;
                Some(())
            }
            "StructProperty" => {
                let st = self.rd.fstring()?;
                self.rd.take(16)?;
                self.rd.prop_guid()?;
                let start = self.rd.off;
                let end = start.checked_add(size)?;
                if end > limit.max(self.rd.b.len()) || end > self.rd.b.len() {
                    return None;
                }
                self.struct_body(&st, start, end, path, sf, depth);
                self.rd.off = end;
                Some(())
            }
            "ArrayProperty" | "SetProperty" => {
                let inner = self.rd.fstring()?;
                self.rd.prop_guid()?;
                let start = self.rd.off;
                let end = start.checked_add(size)?;
                if end > self.rd.b.len() {
                    return None;
                }
                let before = self.out.len();
                let ok = self.collection(ty == "SetProperty", &inner, end, path, sf, depth).is_some() && self.rd.off == end;
                if !ok {
                    self.out.truncate(before);
                }
                self.rd.off = end;
                Some(())
            }
            "MapProperty" => {
                let kt = self.rd.fstring()?;
                let vt = self.rd.fstring()?;
                self.rd.prop_guid()?;
                let start = self.rd.off;
                let end = start.checked_add(size)?;
                if end > self.rd.b.len() {
                    return None;
                }
                let before = self.out.len();
                let ok = self.map(&kt, &vt, end, path, sf, depth).is_some() && self.rd.off == end;
                if !ok {
                    self.out.truncate(before);
                }
                self.rd.off = end;
                Some(())
            }
            other => {
                // Scalaires « simples » : tag, puis GUID optionnel, puis valeur.
                if matches!(
                    other,
                    "IntProperty" | "UInt32Property" | "Int64Property" | "UInt64Property" | "Int16Property" | "UInt16Property"
                        | "Int8Property" | "FloatProperty" | "DoubleProperty" | "StrProperty" | "NameProperty"
                ) {
                    self.rd.prop_guid()?;
                    let start = self.rd.off;
                    let own = sf.clone();
                    self.scalar(other, path, &own, true)??;
                    return (self.rd.off == start + size).then_some(());
                }
                if other == "EnumProperty" {
                    let _enum_type = self.rd.fstring()?;
                    self.rd.prop_guid()?;
                    let start = self.rd.off;
                    let own = sf.clone();
                    self.scalar("EnumProperty", path, &own, true)??;
                    return (self.rd.off == start + size).then_some(());
                }
                // Type inconnu (TextProperty, OptionalProperty, ObjectProperty, Delegate…) : on saute `size` octets.
                if other == "OptionalProperty" {
                    let _ = self.rd.fstring()?;
                }
                self.rd.prop_guid()?;
                self.rd.take(size)?;
                Some(())
            }
        }
    }

    fn struct_body(&mut self, st: &str, start: usize, end: usize, path: &mut Vec<String>, sf: &mut Vec<usize>, depth: usize) {
        if let Some(comps) = native_struct(st) {
            let n = comps.len();
            let size = end - start;
            let width = if st == "IntPoint" { 4 } else if size == n * 4 { 4 } else if size == n * 8 { 8 } else { 0 };
            if width != 0 {
                for (i, c) in comps.iter().enumerate() {
                    let off = start + i * width;
                    let raw = &self.rd.b[off..off + width];
                    path.push((*c).to_string());
                    if st == "IntPoint" {
                        let v = i32::from_le_bytes(raw.try_into().unwrap_or([0; 4]));
                        self.leaf(path, "number", json!(v), off, 4, GvasType::Int32, &[]);
                    } else if width == 4 {
                        if let Some(v) = f32_value(f32::from_le_bytes(raw.try_into().unwrap_or([0; 4]))) {
                            self.leaf(path, "number", v, off, 4, GvasType::Float32, &[]);
                        }
                    } else if let Some(v) = serde_json::Number::from_f64(f64::from_le_bytes(raw.try_into().unwrap_or([0; 8]))) {
                        self.leaf(path, "number", Value::Number(v), off, 8, GvasType::Float64, &[]);
                    }
                    path.pop();
                }
            }
            return;
        }
        // Struct générique : liste de propriétés qui doit se terminer exactement à `end`.
        let before = self.out.len();
        self.rd.off = start;
        let ok = self.props(end, path, sf, depth + 1).is_some() && self.rd.off == end;
        if !ok {
            self.out.truncate(before);
        }
    }

    /// Éléments d'un tableau ou d'un set. `end` est la fin de la valeur.
    fn collection(&mut self, is_set: bool, inner: &str, end: usize, path: &mut Vec<String>, sf: &mut Vec<usize>, depth: usize) -> Option<()> {
        if is_set {
            let _removed = self.rd.i32()?;
        }
        let count_offset = self.rd.off;
        let count = self.rd.i32()?;
        if count < 0 || count as usize > end {
            return None;
        }
        let count = count as usize;
        let expose = count <= MAX_ITEMS_EXPOSED;
        if inner == "ByteProperty" && !is_set && count >= 16 && !self.in_blob {
            let start = self.rd.off;
            if let Some(blob) = self.rd.b.get(start..start + count) {
                let is_gzip = blob.starts_with(&[0x1f, 0x8b]);
                let zlib_hdr = (blob.len() >= 2 && blob[0] == 0x78 && matches!(blob[1], 0x01 | 0x5e | 0x9c | 0xda)).then_some(blob[1]);
                if is_gzip || zlib_hdr.is_some() {
                    let mut inner_bytes = Vec::new();
                    let ok = if is_gzip {
                        GzDecoder::new(blob).take(64 * 1024 * 1024 + 1).read_to_end(&mut inner_bytes).is_ok()
                    } else {
                        ZlibDecoder::new(blob).take(64 * 1024 * 1024 + 1).read_to_end(&mut inner_bytes).is_ok()
                    };
                    if ok && inner_bytes.len() <= 64 * 1024 * 1024 {
                        let mut sub = Parser {
                            rd: Rd { b: &inner_bytes, off: 0 },
                            out: Vec::new(),
                            truncated: false,
                            embedded: Vec::new(),
                            in_blob: true,
                        };
                        if sub.props(inner_bytes.len(), &mut Vec::new(), &mut Vec::new(), 0).is_some() && !sub.out.is_empty() {
                            let sub_out = sub.out;
                            let sub_truncated = sub.truncated;
                            let blob_idx = self.embedded.len();
                            self.embedded.push(EmbeddedBlob {
                                prefix: path.to_vec(),
                                count_offset,
                                comp_offset: start,
                                comp_len: count,
                                size_fields: sf.to_vec(),
                                zlib_hdr,
                                is_gzip,
                                inner_raw: inner_bytes,
                            });
                            for mut leaf in sub_out {
                                if self.out.len() >= MAX_LEAVES {
                                    self.truncated = true;
                                    break;
                                }
                                let mut full_path = path.to_vec();
                                full_path.extend(leaf.path);
                                leaf.path = full_path;
                                leaf.blob_index = Some(blob_idx);
                                self.out.push(leaf);
                            }
                            if sub_truncated {
                                self.truncated = true;
                            }
                            self.rd.off = start + count;
                            return Some(());
                        }
                    }
                }
            }
        }
        if inner == "StructProperty" && !is_set {
            // Tag interne : nom, type, taille, index, nom du struct, GUID, flag.
            let _n = self.rd.fstring()?;
            let _t = self.rd.fstring()?;
            let inner_size_off = self.rd.off;
            let _sz = self.rd.i32()?;
            let _ix = self.rd.i32()?;
            let st = self.rd.fstring()?;
            self.rd.take(16)?;
            self.rd.prop_guid()?;
            sf.push(inner_size_off);
            let r = self.struct_items(&st, count, end, expose, path, sf, depth);
            sf.pop();
            return r;
        }
        if inner == "StructProperty" {
            return None;
        }
        for i in 0..count {
            path.push(format!("[{i}]"));
            let r = self.item(inner, path, sf, expose, end);
            path.pop();
            r?;
        }
        Some(())
    }

    fn struct_items(&mut self, st: &str, count: usize, end: usize, expose: bool, path: &mut Vec<String>, sf: &mut Vec<usize>, depth: usize) -> Option<()> {
        for i in 0..count {
            path.push(format!("[{i}]"));
            let start = self.rd.off;
            let item_expose = (expose || self.in_blob) && i < MAX_ITEMS_EXPOSED && self.out.len() < MAX_LEAVES;
            if let Some(comps) = native_struct(st) {
                // Taille d'un élément inconnue : déduite de la place restante.
                let remaining = end.checked_sub(start)?;
                let each = remaining / (count - i);
                if each != comps.len() * 4 && each != comps.len() * 8 {
                    path.pop();
                    return None;
                }
                if item_expose {
                    self.struct_body(st, start, start + each, path, sf, depth);
                }
                self.rd.off = start + each;
            } else {
                let before = self.out.len();
                let ok = self.props(end, path, sf, depth + 1).is_some();
                if !ok {
                    self.out.truncate(before);
                    path.pop();
                    return None;
                }
                if !item_expose {
                    self.out.truncate(before);
                }
            }
            path.pop();
        }
        Some(())
    }

    /// Un élément de tableau / set / map, sans tag.
    fn item(&mut self, ty: &str, path: &mut Vec<String>, sf: &mut Vec<usize>, expose: bool, end: usize) -> Option<()> {
        if ty == "ByteProperty" {
            // Les tableaux d'octets sont des blobs : on les consomme sans les exposer.
            self.rd.u8()?;
            return Some(());
        }
        if ty == "StructProperty" {
            let before = self.out.len();
            let ok = self.props(end, path, sf, 1).is_some();
            if !ok {
                self.out.truncate(before);
                return None;
            }
            return Some(());
        }
        let own = sf.clone();
        self.scalar(ty, path, &own, expose)?
    }

    fn map(&mut self, kt: &str, vt: &str, end: usize, path: &mut Vec<String>, sf: &mut Vec<usize>, depth: usize) -> Option<()> {
        let _removed = self.rd.i32()?;
        let count = self.rd.i32()?;
        if count < 0 || count as usize > end {
            return None;
        }
        let count = count as usize;
        let expose = count <= MAX_ITEMS_EXPOSED;
        for i in 0..count {
            let entry_depth = path.len();
            path.push(format!("[{i}]"));
            let first = self.out.len();
            path.push("key".into());
            let rk = self.map_item(kt, path, sf, expose, end, depth);
            path.pop();
            if rk.is_none() {
                path.pop();
                return None;
            }
            // Clé scalaire : on l'affiche dans le nom de l'entrée (« [3] Sword »).
            let key_leaf = (self.out.len() == first + 1).then(|| self.out[first].value.clone());
            path.push("value".into());
            let rv = self.map_item(vt, path, sf, expose, end, depth);
            path.pop();
            path.pop();
            rv?;
            if let Some(k) = key_leaf {
                let shown = match &k {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let label = format!("[{i}] {shown}");
                for leaf in &mut self.out[first..] {
                    if leaf.path.len() > entry_depth {
                        leaf.path[entry_depth] = label.clone();
                    }
                }
            }
        }
        Some(())
    }

    fn map_item(&mut self, ty: &str, path: &mut Vec<String>, sf: &mut Vec<usize>, expose: bool, end: usize, _depth: usize) -> Option<()> {
        if ty == "StructProperty" {
            let before = self.out.len();
            let ok = self.props(end, path, sf, 1).is_some();
            if !ok {
                self.out.truncate(before);
                return None;
            }
            if !expose {
                self.out.truncate(before);
            }
            return Some(());
        }
        self.item(ty, path, sf, expose, end)
    }
}

/// Analyse une sauvegarde GVAS : métadonnées + feuilles scalaires éditables.
fn parse_gvas_header(bytes: &[u8], skip_ue5_pkg: bool) -> Option<(GvasMeta, usize)> {
    let mut rd = Rd { b: bytes, off: 4 };
    let mut meta = GvasMeta { save_game_version: rd.u32()?, ..Default::default() };
    meta.package_version = rd.u32()?;
    if skip_ue5_pkg && meta.save_game_version >= 3 {
        rd.u32()?;
    }
    let (major, minor, patch) = (rd.u16()?, rd.u16()?, rd.u16()?);
    let build = rd.u32()?;
    let branch = rd.fstring()?;
    meta.engine_version = format!("{major}.{minor}.{patch}-{build} {branch}").trim().to_string();
    if meta.save_game_version >= 2 {
        let _format = rd.u32()?;
        let n = rd.u32()? as usize;
        if n > 4096 {
            return None;
        }
        rd.take(n.checked_mul(20)?)?;
    }
    meta.save_class = rd.fstring()?;
    Some((meta, rd.off))
}

pub fn parse_gvas(bytes: &[u8]) -> Option<(Vec<GvasProperty>, GvasMeta)> {
    if !is_gvas(bytes) {
        return None;
    }

    let attempts: Vec<bool> = if u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) >= 3 {
        vec![true, false]
    } else {
        vec![false]
    };

    for skip_ue5 in attempts {
        let Some((mut meta, first)) = parse_gvas_header(bytes, skip_ue5) else {
            continue;
        };
        let mut best: Option<(Vec<GvasProperty>, bool, Vec<EmbeddedBlob>)> = None;
        for delta in [0isize, -4, 4, 8, -8, 12, 16, 20, 24, 32] {
            let Some(start) = first.checked_add_signed(delta) else { continue };
            if start >= bytes.len() {
                continue;
            }
            let mut p = Parser {
                rd: Rd { b: bytes, off: start },
                out: Vec::new(),
                truncated: false,
                embedded: Vec::new(),
                in_blob: false,
            };
            let ok = p.props(bytes.len(), &mut Vec::new(), &mut Vec::new(), 0).is_some();
            let better = best.as_ref().map_or(true, |(b, _, _)| p.out.len() > b.len());
            if ok {
                best = Some((p.out, p.truncated, p.embedded));
                break;
            }
            if better && !p.out.is_empty() {
                best = Some((p.out, true, p.embedded));
            }
        }
        if let Some((props, partial, embedded)) = best {
            meta.partial = partial;
            meta.embedded = embedded;
            return Some((props, meta));
        }
    }
    None
}

pub fn gvas_to_fields(props: &[GvasProperty]) -> Vec<Field> {
    props
        .iter()
        .map(|p| Field { path: p.path.clone(), kind: p.kind.clone(), value: p.value.clone() })
        .collect()
}

fn fstring_bytes(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    if s.is_empty() {
        out.extend_from_slice(&0i32.to_le_bytes());
    } else if s.is_ascii() {
        out.extend_from_slice(&((s.len() + 1) as i32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    } else {
        let units: Vec<u16> = s.encode_utf16().collect();
        out.extend_from_slice(&(-((units.len() + 1) as i32)).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
    }
    out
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

/// Applique les modifications et renvoie le nouveau contenu. Vérifie que le résultat se relit.
pub fn apply_gvas_changes(raw: &[u8], props: &[GvasProperty], changes: &[FieldChange]) -> Result<Vec<u8>> {
    apply_gvas_changes_with_meta(raw, props, &GvasMeta::default(), changes)
}

pub fn apply_gvas_changes_with_meta(
    raw: &[u8],
    props: &[GvasProperty],
    meta: &GvasMeta,
    changes: &[FieldChange],
) -> Result<Vec<u8>> {
    let index: HashMap<&Vec<String>, usize> = props.iter().enumerate().map(|(i, p)| (&p.path, i)).collect();
    // (offset, taille d'origine, nouveaux octets, champs Size à corriger)
    let mut edits: Vec<(usize, usize, Vec<u8>, Vec<usize>)> = Vec::new();
    let mut blob_changes: HashMap<usize, Vec<FieldChange>> = HashMap::new();

    for ch in changes {
        let label = ch.path.join(" › ");
        let Some(&i) = index.get(&ch.path) else {
            return msg(format!("Propriété Unreal « {label} » introuvable."));
        };
        let p = &props[i];
        if let Some(bi) = p.blob_index {
            let Some(blob) = meta.embedded.get(bi) else {
                return msg(format!("Conteneur compressé introuvable pour « {label} »."));
            };
            let stripped = ch.path.get(blob.prefix.len()..).unwrap_or(&ch.path).to_vec();
            blob_changes.entry(bi).or_default().push(FieldChange { path: stripped, value: ch.value.clone() });
            continue;
        }
        let bytes: Vec<u8> = match p.prop_type {
            GvasType::Bool => {
                let b = ch.value.as_bool().ok_or_else(|| AppError::Msg(format!("« {label} » attend un booléen.")))?;
                vec![b as u8]
            }
            GvasType::Int8 => (int_in_range(&ch.value, i8::MIN as i128, i8::MAX as i128, &label)? as i8).to_le_bytes().to_vec(),
            GvasType::Int16 => (int_in_range(&ch.value, i16::MIN as i128, i16::MAX as i128, &label)? as i16).to_le_bytes().to_vec(),
            GvasType::Int32 => (int_in_range(&ch.value, i32::MIN as i128, i32::MAX as i128, &label)? as i32).to_le_bytes().to_vec(),
            GvasType::Int64 => (int_in_range(&ch.value, i64::MIN as i128, i64::MAX as i128, &label)? as i64).to_le_bytes().to_vec(),
            GvasType::UInt16 => (int_in_range(&ch.value, 0, u16::MAX as i128, &label)? as u16).to_le_bytes().to_vec(),
            GvasType::UInt32 => (int_in_range(&ch.value, 0, u32::MAX as i128, &label)? as u32).to_le_bytes().to_vec(),
            GvasType::UInt64 => (int_in_range(&ch.value, 0, u64::MAX as i128, &label)? as u64).to_le_bytes().to_vec(),
            GvasType::Byte => vec![int_in_range(&ch.value, 0, 255, &label)? as u8],
            GvasType::Float32 => {
                let f = ch.value.as_f64().ok_or_else(|| AppError::Msg(format!("« {label} » attend un nombre.")))?;
                (f as f32).to_le_bytes().to_vec()
            }
            GvasType::Float64 => {
                let f = ch.value.as_f64().ok_or_else(|| AppError::Msg(format!("« {label} » attend un nombre.")))?;
                f.to_le_bytes().to_vec()
            }
            GvasType::Str => {
                let s = ch.value.as_str().ok_or_else(|| AppError::Msg(format!("« {label} » attend du texte.")))?;
                fstring_bytes(s)
            }
        };
        edits.push((p.val_offset, p.val_size, bytes, p.size_fields.clone()));
    }

    for (bi, sub_changes) in blob_changes {
        let blob = &meta.embedded[bi];
        let mut sub_p = Parser {
            rd: Rd { b: &blob.inner_raw, off: 0 },
            out: Vec::new(),
            truncated: false,
            embedded: Vec::new(),
            in_blob: true,
        };
        if sub_p.props(blob.inner_raw.len(), &mut Vec::new(), &mut Vec::new(), 0).is_none() {
            return msg("Impossible de relire le bloc Unreal compressé.");
        }
        // Applique les modifications sur les octets internes décompressés.
        let inner_index: HashMap<&Vec<String>, usize> = sub_p.out.iter().enumerate().map(|(i, p)| (&p.path, i)).collect();
        let mut inner_edits: Vec<(usize, usize, Vec<u8>, &[usize])> = Vec::new();
        for sc in &sub_changes {
            let lbl = sc.path.join(" › ");
            let Some(&idx) = inner_index.get(&sc.path) else {
                return msg(format!("Propriété interne « {lbl} » introuvable."));
            };
            let ip = &sub_p.out[idx];
            let b: Vec<u8> = match ip.prop_type {
                GvasType::Bool => vec![sc.value.as_bool().ok_or_else(|| AppError::Msg(format!("« {lbl} » attend un booléen.")))? as u8],
                GvasType::Int8 => (int_in_range(&sc.value, i8::MIN as i128, i8::MAX as i128, &lbl)? as i8).to_le_bytes().to_vec(),
                GvasType::Int16 => (int_in_range(&sc.value, i16::MIN as i128, i16::MAX as i128, &lbl)? as i16).to_le_bytes().to_vec(),
                GvasType::Int32 => (int_in_range(&sc.value, i32::MIN as i128, i32::MAX as i128, &lbl)? as i32).to_le_bytes().to_vec(),
                GvasType::Int64 => (int_in_range(&sc.value, i64::MIN as i128, i64::MAX as i128, &lbl)? as i64).to_le_bytes().to_vec(),
                GvasType::UInt16 => (int_in_range(&sc.value, 0, u16::MAX as i128, &lbl)? as u16).to_le_bytes().to_vec(),
                GvasType::UInt32 => (int_in_range(&sc.value, 0, u32::MAX as i128, &lbl)? as u32).to_le_bytes().to_vec(),
                GvasType::UInt64 => (int_in_range(&sc.value, 0, u64::MAX as i128, &lbl)? as u64).to_le_bytes().to_vec(),
                GvasType::Byte => vec![int_in_range(&sc.value, 0, 255, &lbl)? as u8],
                GvasType::Float32 => (sc.value.as_f64().ok_or_else(|| AppError::Msg(format!("« {lbl} » attend un nombre.")))? as f32).to_le_bytes().to_vec(),
                GvasType::Float64 => sc.value.as_f64().ok_or_else(|| AppError::Msg(format!("« {lbl} » attend un nombre.")))?.to_le_bytes().to_vec(),
                GvasType::Str => fstring_bytes(sc.value.as_str().ok_or_else(|| AppError::Msg(format!("« {lbl} » attend du texte.")))?),
            };
            inner_edits.push((ip.val_offset, ip.val_size, b, &ip.size_fields));
        }
        inner_edits.sort_by(|a, b| b.0.cmp(&a.0));
        inner_edits.dedup_by(|a, b| a.0 == b.0);
        let mut new_inner = blob.inner_raw.clone();
        for (off, old_len, bytes, sfs) in inner_edits {
            let delta = bytes.len() as i64 - old_len as i64;
            new_inner.splice(off..off + old_len, bytes);
            if delta != 0 {
                for &sf in sfs {
                    let cur = i32::from_le_bytes(new_inner[sf..sf + 4].try_into().unwrap());
                    new_inner[sf..sf + 4].copy_from_slice(&((cur as i64 + delta) as i32).to_le_bytes());
                }
            }
        }
        let comp = if blob.is_gzip {
            let mut enc = GzEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&new_inner)?;
            enc.finish()?
        } else {
            let lvl = match blob.zlib_hdr {
                Some(0x01) => Compression::fast(),
                Some(0xda) => Compression::best(),
                _ => Compression::default(),
            };
            let mut enc = ZlibEncoder::new(Vec::new(), lvl);
            enc.write_all(&new_inner)?;
            enc.finish()?
        };
        let new_len_bytes = (comp.len() as i32).to_le_bytes().to_vec();
        edits.push((blob.comp_offset, blob.comp_len, comp, blob.size_fields.clone()));
        edits.push((blob.count_offset, 4, new_len_bytes, Vec::new()));
        if new_inner.len() != blob.inner_raw.len() {
            if let Some(up) = props.iter().find(|p| p.blob_index.is_none() && p.path.last().map_or(false, |k| k.starts_with("Uncompressed") && k.ends_with("Size"))) {
                if up.prop_type == GvasType::UInt32 {
                    edits.push((up.val_offset, 4, (new_inner.len() as u32).to_le_bytes().to_vec(), Vec::new()));
                }
            }
        }
    }

    // Du dernier octet au premier : un « splice » ne décale jamais les positions encore à traiter.
    edits.sort_by(|a, b| b.0.cmp(&a.0));
    edits.dedup_by(|a, b| a.0 == b.0);
    let mut out = raw.to_vec();
    for (off, old_len, bytes, size_fields) in edits {
        let end = off + old_len;
        if end > out.len() {
            return msg("Position invalide dans le fichier Unreal.");
        }
        let delta = bytes.len() as i64 - old_len as i64;
        out.splice(off..end, bytes);
        if delta != 0 {
            for sf in size_fields {
                let cur = i32::from_le_bytes(out[sf..sf + 4].try_into().map_err(|_| AppError::Msg("Champ Size illisible.".into()))?);
                let new = cur as i64 + delta;
                if new < 0 || new > i32::MAX as i64 {
                    return msg("Taille Unreal invalide après modification.");
                }
                out[sf..sf + 4].copy_from_slice(&(new as i32).to_le_bytes());
            }
        }
    }
    // Garde-fou : le fichier modifié doit se relire avec autant de champs.
    match parse_gvas(&out) {
        Some((again, _)) if again.len() == props.len() => Ok(out),
        _ => msg("La modification rendrait la sauvegarde illisible : rien n'a été écrit."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fs(s: &str) -> Vec<u8> {
        fstring_bytes(s)
    }

    fn header(version: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(GVAS_MAGIC);
        b.extend_from_slice(&version.to_le_bytes());
        b.extend_from_slice(&522u32.to_le_bytes());
        if version >= 3 {
            b.extend_from_slice(&1008u32.to_le_bytes());
        }
        for v in [5u16, 3, 2] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend(fs("++UE5+Release-5.3"));
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&[7u8; 16]);
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend(fs("/Script/Game.SaveState"));
        b
    }

    fn tag(name: &str, ty: &str, size: usize) -> Vec<u8> {
        let mut b = fs(name);
        b.extend(fs(ty));
        b.extend_from_slice(&(size as i32).to_le_bytes());
        b.extend_from_slice(&0i32.to_le_bytes());
        b
    }

    fn int_prop(name: &str, v: i32) -> Vec<u8> {
        let mut b = tag(name, "IntProperty", 4);
        b.push(0);
        b.extend_from_slice(&v.to_le_bytes());
        b
    }

    fn str_prop(name: &str, v: &str) -> Vec<u8> {
        let data = fs(v);
        let mut b = tag(name, "StrProperty", data.len());
        b.push(0);
        b.extend(data);
        b
    }

    fn struct_prop(name: &str, st: &str, body: Vec<u8>) -> Vec<u8> {
        let mut b = tag(name, "StructProperty", body.len());
        b.extend(fs(st));
        b.extend_from_slice(&[0u8; 16]);
        b.push(0);
        b.extend(body);
        b
    }

    fn sample(version: u32) -> Vec<u8> {
        let mut b = header(version);
        b.extend(int_prop("Gold", 1500));
        // Struct imbriqué avec une chaîne
        let mut inner = str_prop("Name", "Hero");
        inner.extend(int_prop("Level", 7));
        inner.extend(fs("None"));
        b.extend(struct_prop("Player", "PlayerData", inner));
        // Tableau d'ints
        let mut arr = 3i32.to_le_bytes().to_vec();
        for v in [10i32, 20, 30] {
            arr.extend_from_slice(&v.to_le_bytes());
        }
        let mut t = tag("Counts", "ArrayProperty", arr.len());
        t.extend(fs("IntProperty"));
        t.push(0);
        t.extend(arr);
        b.extend(t);
        // Tableau de structs (inventaire)
        let mut items = Vec::new();
        for (n, q) in [("Sword", 1), ("Potion", 5)] {
            items.extend(str_prop("Id", n));
            items.extend(int_prop("Qty", q));
            items.extend(fs("None"));
        }
        let mut body = 2i32.to_le_bytes().to_vec();
        let mut inner_tag = tag("Inventory", "StructProperty", items.len());
        inner_tag.extend(fs("ItemStruct"));
        inner_tag.extend_from_slice(&[0u8; 16]);
        inner_tag.push(0);
        body.extend(inner_tag);
        body.extend(items);
        let mut t = tag("Inventory", "ArrayProperty", body.len());
        t.extend(fs("StructProperty"));
        t.push(0);
        t.extend(body);
        b.extend(t);
        // Vector
        let mut v = Vec::new();
        for f in [1.5f64, 2.0, -3.25] {
            v.extend_from_slice(&f.to_le_bytes());
        }
        b.extend(struct_prop("Pos", "Vector", v));
        b.extend(fs("None"));
        b.extend_from_slice(&0i32.to_le_bytes());
        b
    }

    fn find<'a>(props: &'a [GvasProperty], p: &[&str]) -> &'a GvasProperty {
        props.iter().find(|x| x.path.iter().map(|s| s.as_str()).eq(p.iter().copied())).unwrap_or_else(|| panic!("introuvable : {p:?}"))
    }

    #[test]
    fn lit_ue4_et_ue5_avec_structs_tableaux_et_vecteurs() {
        for version in [2u32, 3] {
            let data = sample(version);
            let (props, meta) = parse_gvas(&data).expect("parse");
            assert!(!meta.partial);
            assert_eq!(find(&props, &["Gold"]).value, json!(1500));
            assert_eq!(find(&props, &["Player", "Name"]).value, json!("Hero"));
            assert_eq!(find(&props, &["Player", "Level"]).value, json!(7));
            assert_eq!(find(&props, &["Counts", "[1]"]).value, json!(20));
            assert_eq!(find(&props, &["Inventory", "[1]", "Id"]).value, json!("Potion"));
            assert_eq!(find(&props, &["Inventory", "[1]", "Qty"]).value, json!(5));
            assert_eq!(find(&props, &["Pos", "Z"]).value, json!(-3.25));
        }
    }

    #[test]
    fn modifie_scalaires_sur_place() {
        let data = sample(3);
        let (props, _) = parse_gvas(&data).unwrap();
        let ch = vec![
            FieldChange { path: vec!["Gold".into()], value: json!(999_999) },
            FieldChange { path: vec!["Inventory".into(), "[0]".into(), "Qty".into()], value: json!(99) },
            FieldChange { path: vec!["Pos".into(), "X".into()], value: json!(10.5) },
        ];
        let out = apply_gvas_changes(&data, &props, &ch).unwrap();
        assert_eq!(out.len(), data.len());
        let (again, _) = parse_gvas(&out).unwrap();
        assert_eq!(find(&again, &["Gold"]).value, json!(999_999));
        assert_eq!(find(&again, &["Inventory", "[0]", "Qty"]).value, json!(99));
        assert_eq!(find(&again, &["Pos", "X"]).value, json!(10.5));
    }

    #[test]
    fn allonger_une_chaine_corrige_les_tailles_des_conteneurs() {
        let data = sample(3);
        let (props, _) = parse_gvas(&data).unwrap();
        let ch = vec![
            FieldChange { path: vec!["Player".into(), "Name".into()], value: json!("Alexandre le Grand") },
            FieldChange { path: vec!["Inventory".into(), "[1]".into(), "Id".into()], value: json!("Élixir") },
        ];
        let out = apply_gvas_changes(&data, &props, &ch).unwrap();
        assert!(out.len() > data.len());
        let (again, meta) = parse_gvas(&out).unwrap();
        assert!(!meta.partial);
        assert_eq!(again.len(), props.len());
        assert_eq!(find(&again, &["Player", "Name"]).value, json!("Alexandre le Grand"));
        assert_eq!(find(&again, &["Inventory", "[1]", "Id"]).value, json!("Élixir"));
        // Les valeurs voisines sont intactes.
        assert_eq!(find(&again, &["Player", "Level"]).value, json!(7));
        assert_eq!(find(&again, &["Inventory", "[1]", "Qty"]).value, json!(5));
    }

    #[test]
    fn refuse_les_valeurs_hors_limites() {
        let data = sample(3);
        let (props, _) = parse_gvas(&data).unwrap();
        let ch = vec![FieldChange { path: vec!["Gold".into()], value: json!(9_999_999_999i64) }];
        assert!(apply_gvas_changes(&data, &props, &ch).is_err());
    }

    #[test]
    fn fichier_tronque_ne_plante_pas() {
        let data = sample(3);
        for cut in (0..data.len()).step_by(7) {
            let _ = parse_gvas(&data[..cut]);
        }
    }
}
