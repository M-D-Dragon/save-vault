//! Monster Hunter: World saves (`SAVEDATA1000`, no extension).
//!
//! The whole file is Blowfish-ECB with a fixed key, read with little-endian 32-bit halves
//! (the same as swapping the bytes of every word around a big-endian Blowfish), and signed
//! with SHA-1 of everything after the first 64 bytes, stored at bytes 12..32 with every word
//! byte-swapped. Only saves from before Iceborne (9,438,432 bytes) are read. Every save the
//! game has written since Iceborne is 11,284,704 bytes and has a second encryption layer on
//! each hunter slot; those files are not supported yet and are left to the other readers.
//!
//! Ported with credit: the Blowfish layer, the SHA-1 signature and the slot offsets from
//! MHW-Save-Editor by AsteriskAmpersand and contributors (GPL-3.0). Item names are from
//! mhw-save-editor by Emanem (GPL-3.0).
//!
//! The screen edits zenny, research points and the counts in the item, ammo, material and
//! decoration boxes. Everything is patched in the decrypted bytes and encrypted again, so a
//! save written without changes is the same file.

use crate::tree::{int_in, Backend, TreeDoc};
use blowfish::cipher::generic_array::GenericArray;
use blowfish::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::sync::OnceLock;

const KEY: &[u8] = b"xieZjoe#P2134-3zmaghgpqoe0z8$3azeq";
const BASE_SIZE: usize = 9_438_432;
/// Size of every save written since Iceborne (not supported: a second layer per hunter slot).
#[cfg(test)]
const IB_SIZE: usize = 11_284_704;
const BASE_SLOT: usize = 0x3004DC;
const BASE_SLOT_SIZE: usize = 0xF6110;
const STEAM_ID: usize = 0x28;
const MAX_MONEY: i128 = 99_999_999;
const MAX_BOX: i128 = 9999;

fn bf() -> blowfish::BlowfishLE {
    blowfish::BlowfishLE::new_from_slice(KEY).expect("fixed key length is valid")
}

fn blowfish_all(d: &mut [u8], encrypt: bool) {
    let c = bf();
    for b in d.chunks_exact_mut(8) {
        let b = GenericArray::from_mut_slice(b);
        if encrypt {
            c.encrypt_block(b)
        } else {
            c.decrypt_block(b)
        }
    }
}

fn u32_at(d: &[u8], o: usize) -> u32 {
    d.get(o..o + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn sha_field(d: &[u8]) -> [u8; 20] {
    let h = Sha1::digest(&d[64..]);
    let mut out = [0u8; 20];
    out.copy_from_slice(&h);
    for w in out.chunks_exact_mut(4) {
        w.reverse();
    }
    out
}

/// The decrypted header: version word 1, then the date stamp 2017-05-19 and the header size.
fn header_ok(d: &[u8]) -> bool {
    u32_at(d, 0) == 1 && u32_at(d, 4) == 0x2017_0519 && u32_at(d, 8) == 0x20
}

/// The pre-Iceborne size, and the first block decrypts to the save header.
pub fn looks(d: &[u8]) -> bool {
    if d.len() != BASE_SIZE {
        return false;
    }
    let mut head = [0u8; 16];
    head.copy_from_slice(&d[..16]);
    blowfish_all(&mut head, false);
    header_ok(&head)
}

/// The whole file decrypted, checked against its signature.
pub fn decrypt(raw: &[u8]) -> Result<Vec<u8>, String> {
    if !looks(raw) {
        return Err("not a Monster Hunter: World save".into());
    }
    let mut d = raw.to_vec();
    blowfish_all(&mut d, false);
    if d[12..32] != sha_field(&d) {
        return Err("the save's SHA-1 signature doesn't match (damaged file?)".into());
    }
    Ok(d)
}

/// Encrypts plain save bytes again: SHA-1 signature, then Blowfish.
pub fn encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    if plain.len() != BASE_SIZE || !header_ok(plain) {
        return Err("not a decrypted Monster Hunter: World save".into());
    }
    let mut d = plain.to_vec();
    let sig = sha_field(&d);
    d[12..32].copy_from_slice(&sig);
    blowfish_all(&mut d, true);
    Ok(d)
}

// ---- tree ----

fn names() -> &'static HashMap<u32, &'static str> {
    static N: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    N.get_or_init(|| {
        include_str!("data/mhw_items.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let (id, name) = l.split_once('\t')?;
                Some((id.parse().ok()?, name))
            })
            .collect()
    })
}

#[derive(Clone, Copy, Debug)]
enum Field {
    Money,
    Count,
}

#[derive(Clone, Debug)]
struct MhwBackend {
    raw: Vec<u8>,
    plain: Vec<u8>,
    leaves: Vec<(usize, Field)>,
}

impl Backend for MhwBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let mut d = self.plain.clone();
        for (id, v) in changes {
            self.check(*id, v)?;
            let (off, f) = *self.leaves.get(*id).ok_or("couldn't locate an edited value")?;
            let (lo, hi) = range(f);
            let n = int_in(v, lo, hi, "this number")? as u32;
            d[off..off + 4].copy_from_slice(&n.to_le_bytes());
        }
        encrypt(&d)
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        let (_, f) = *self.leaves.get(leaf).ok_or("missing value")?;
        let (lo, hi) = range(f);
        int_in(v, lo, hi, "this number").map(|_| ())
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

fn range(f: Field) -> (i128, i128) {
    match f {
        Field::Money => (0, MAX_MONEY),
        // A stack the box holds; 0 would leave an id with nothing, so the least is 1.
        Field::Count => (1, MAX_BOX),
    }
}

struct Build<'a> {
    d: &'a [u8],
    editable: HashMap<String, usize>,
    leaves: Vec<(usize, Field)>,
}

impl Build<'_> {
    fn num(&mut self, o: &mut Map<String, Value>, ptr: &str, key: &str, off: usize, edit: Option<Field>) {
        o.insert(key.into(), json!(u32_at(self.d, off)));
        if let Some(f) = edit {
            self.editable.insert(crate::tree::child(ptr, key), self.leaves.len());
            self.leaves.push((off, f));
        }
    }

    /// `count` (id, amount) pairs at `off`; only the filled ones are listed.
    fn items(&mut self, o: &mut Map<String, Value>, ptr: &str, key: &str, off: usize, count: usize, edit: bool) {
        let mut arr = vec![];
        let base = crate::tree::child(ptr, key);
        for i in 0..count {
            let at = off + i * 8;
            let (id, n) = (u32_at(self.d, at), u32_at(self.d, at + 4));
            if id == 0 || n == 0 {
                continue;
            }
            let item = names().get(&id).map_or_else(|| json!(id.to_string()), |s| json!(s));
            if edit {
                self.editable.insert(format!("{base}/{}/Count", arr.len()), self.leaves.len());
                self.leaves.push((at + 4, Field::Count));
            }
            arr.push(json!({"Item": item, "Id": id, "Count": n}));
        }
        if !arr.is_empty() {
            o.insert(key.into(), Value::Array(arr));
        }
    }
}

fn name_at(d: &[u8], off: usize) -> String {
    let b = &d[off..off + 64];
    let end = b.iter().position(|&c| c == 0).unwrap_or(64);
    String::from_utf8_lossy(&b[..end]).into_owned()
}

pub fn parse(raw: &[u8]) -> Result<TreeDoc, String> {
    let d = decrypt(raw)?;
    let mut b = Build { d: &d, editable: HashMap::new(), leaves: vec![] };
    let mut hunters = vec![];
    for n in 0..3 {
        let ptr = format!("/Hunters/{n}");
        let mut o = Map::new();
        o.insert("Slot".into(), json!(n + 1));
        let s = BASE_SLOT + n * BASE_SLOT_SIZE;
        let name = name_at(&d, s);
        let empty = name.is_empty() && u32_at(&d, s + 64) == 0;
        if empty {
            // An unused slot: only its number, so the screen leaves its panels out.
            hunters.push(Value::Object(o));
            continue;
        }
        o.insert("Name".into(), json!(name));
        let rows: [(&str, usize, Option<Field>); 5] = [
            ("Hunter rank", 64, None),
            ("Zenny", 68, Some(Field::Money)),
            ("Research points", 72, Some(Field::Money)),
            ("HR points", 76, None),
            ("Play time (seconds)", 80, None),
        ];
        for (k, off, edit) in rows {
            b.num(&mut o, &ptr, k, s + off, edit);
        }
        // (pouch, ammo pouch, item box, ammo box, material box, decoration box): offset, slots
        let lists: [(&str, usize, usize, bool); 6] = [
            ("Item pouch", s + 0xa2c79, 24, false),
            ("Ammo pouch", s + 0xa2d39, 16, false),
            ("Item box", s + 0xa2ed9, 200, true),
            ("Ammo box", s + 0xa3519, 200, true),
            ("Material box", s + 0xa3b59, 800, true),
            ("Decoration box", s + 0xa5459, 200, true),
        ];
        for (k, off, count, edit) in lists {
            b.items(&mut o, &ptr, k, off, count, edit);
        }
        hunters.push(Value::Object(o));
    }
    let mut root = Map::new();
    root.insert("Format".into(), json!("Before Iceborne"));
    root.insert("Steam ID".into(), json!(u64::from_le_bytes(d[STEAM_ID..STEAM_ID + 8].try_into().unwrap_or([0; 8])).to_string()));
    root.insert("Hunters".into(), Value::Array(hunters));
    let Build { editable, leaves, .. } = b;
    let backend = MhwBackend { raw: raw.to_vec(), plain: d, leaves };
    Ok(TreeDoc::new(Value::Object(root), editable, "Monster Hunter: World save", Box::new(backend)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up plain save: header, a hunter in slot 1 with a few stacks, signatures added
    /// by `encrypt`.
    fn plain(size: usize) -> Vec<u8> {
        let mut d = vec![0u8; size];
        d[0..4].copy_from_slice(&1u32.to_le_bytes());
        d[4..8].copy_from_slice(&0x2017_0519u32.to_le_bytes());
        d[8..12].copy_from_slice(&0x20u32.to_le_bytes());
        d[STEAM_ID..STEAM_ID + 8].copy_from_slice(&76561197960265729u64.to_le_bytes());
        let s = BASE_SLOT;
        let (name, hr, zenny, rp, items) = (s, s + 64, s + 68, s + 72, s + 0xa2ed9);
        d[name..name + 6].copy_from_slice(b"Player");
        d[hr..hr + 4].copy_from_slice(&49u32.to_le_bytes());
        d[zenny..zenny + 4].copy_from_slice(&123_456u32.to_le_bytes());
        d[rp..rp + 4].copy_from_slice(&7_890u32.to_le_bytes());
        // Potion x10, then an unknown id x3
        d[items..items + 4].copy_from_slice(&1u32.to_le_bytes());
        d[items + 4..items + 8].copy_from_slice(&10u32.to_le_bytes());
        d[items + 8..items + 12].copy_from_slice(&5000u32.to_le_bytes());
        d[items + 12..items + 16].copy_from_slice(&3u32.to_le_bytes());
        d
    }

    #[test]
    fn base_game_round_trip_and_edit() {
        let size = BASE_SIZE;
        let enc = encrypt(&plain(size)).unwrap();
        assert!(looks(&enc));
        let mut doc = parse(&enc).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), enc);
        let v = &doc.view;
        assert_eq!(v.pointer("/Hunters/0/Name").unwrap(), "Player");
        assert_eq!(v.pointer("/Hunters/0/Zenny").unwrap(), 123_456);
        assert_eq!(v.pointer("/Hunters/0/Item box/0/Item").unwrap(), "Potion");
        assert_eq!(v.pointer("/Hunters/0/Item box/1/Item").unwrap(), "5000");
        assert!(v.pointer("/Hunters/1/Zenny").is_none());
        assert!(!doc.editable.contains_key("/Hunters/0/Hunter rank") && !doc.editable.contains_key("/Hunters/0/Item pouch/0/Count"));
        assert!(doc.set("/Hunters/0/Zenny", json!(100_000_000)).is_err());
        assert!(doc.set("/Hunters/0/Item box/0/Count", json!(0)).is_err());
        doc.set("/Hunters/0/Zenny", json!(99_999_999)).unwrap();
        doc.set("/Hunters/0/Research points", json!(1)).unwrap();
        doc.set("/Hunters/0/Item box/0/Count", json!(9999)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert_eq!(out.len(), size);
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Hunters/0/Zenny").unwrap(), 99_999_999);
        assert_eq!(back.view.pointer("/Hunters/0/Research points").unwrap(), 1);
        assert_eq!(back.view.pointer("/Hunters/0/Item box/0/Count").unwrap(), 9999);
        assert_eq!(back.view.pointer("/Hunters/0/Item box/1/Count").unwrap(), 3);
    }

    #[test]
    fn damaged_or_other_files_are_refused() {
        let mut enc = encrypt(&plain(BASE_SIZE)).unwrap();
        enc[5000] ^= 1;
        assert!(parse(&enc).is_err());
        assert!(!looks(&vec![0u8; BASE_SIZE]));
        assert!(!looks(b"short"));
    }

    /// A save written since Iceborne has a valid Blowfish header too, but is never taken (and
    /// so never read with the pre-Iceborne layout).
    #[test]
    fn iceborne_saves_are_not_claimed() {
        let mut d = plain(IB_SIZE);
        let sig = sha_field(&d);
        d[12..32].copy_from_slice(&sig);
        blowfish_all(&mut d, true);
        assert!(!looks(&d));
        assert!(parse(&d).is_err());
        assert!(crate::fmt::parse_binary(&d).map_or(true, |t| t.kind_name != "Monster Hunter: World save"));
    }

    /// Checks a real save: `MHW_SAVE=<path> cargo test --lib mhw::tests::real_save -- --ignored`.
    #[test]
    #[ignore]
    fn real_save() {
        let Ok(p) = std::env::var("MHW_SAVE") else { return };
        let raw = std::fs::read(p).unwrap();
        let plain = decrypt(&raw).unwrap();
        assert_eq!(encrypt(&plain).unwrap(), raw, "full re-encryption differs");
        let mut doc = parse(&raw).unwrap();
        println!("{}", serde_json::to_string(&doc.view).unwrap().chars().take(3000).collect::<String>());
        assert_eq!(doc.to_bytes().unwrap(), raw);
        doc.set("/Hunters/0/Zenny", json!(4321)).unwrap();
        let out = doc.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Hunters/0/Zenny").unwrap(), 4321);
    }
}
