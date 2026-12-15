//! CrossCode `cc.save`: a JSON object whose slots (`slots`, `autoSlot`, `globals`) are strings
//! `[-!_0_!-]` + base64 of OpenSSL "Salted__" data: AES-256-CBC with the key and IV made by
//! EVP_BytesToKey (MD5) from the game's fixed passphrase and the 8-byte salt. Each decrypted
//! slot is JSON. Format as documented by the MIT cc_save_crypto project; code written fresh.
//!
//! The editor shows the file with every encrypted string replaced by its JSON. On save a slot
//! that was not changed keeps its original string; a changed one is encrypted again with its
//! own salt.

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose::STANDARD, Engine};
use md5::{Digest, Md5};
use serde_json::Value;

const PREFIX: &str = "[-!_0_!-]";
const PASS: &[u8] = b":_.NaN0";

fn key_iv(salt: &[u8]) -> ([u8; 32], [u8; 16]) {
    let mut out = Vec::with_capacity(48);
    let mut prev: Vec<u8> = Vec::new();
    while out.len() < 48 {
        let mut h = Md5::new();
        h.update(&prev);
        h.update(PASS);
        h.update(salt);
        prev = h.finalize().to_vec();
        out.extend_from_slice(&prev);
    }
    let mut key = [0u8; 32];
    let mut iv = [0u8; 16];
    key.copy_from_slice(&out[..32]);
    iv.copy_from_slice(&out[32..48]);
    (key, iv)
}

/// The salt and the decrypted JSON text of one encrypted slot string.
fn decrypt(s: &str) -> Option<([u8; 8], Vec<u8>)> {
    let raw = STANDARD.decode(s.strip_prefix(PREFIX)?).ok()?;
    if raw.len() < 32 || !raw.starts_with(b"Salted__") || (raw.len() - 16) % 16 != 0 {
        return None;
    }
    let mut salt = [0u8; 8];
    salt.copy_from_slice(&raw[8..16]);
    let (key, iv) = key_iv(&salt);
    let plain = cbc::Decryptor::<aes::Aes256>::new(&key.into(), &iv.into()).decrypt_padded_vec_mut::<Pkcs7>(&raw[16..]).ok()?;
    Some((salt, plain))
}

fn encrypt(salt: &[u8; 8], plain: &[u8]) -> String {
    let (key, iv) = key_iv(salt);
    let body = cbc::Encryptor::<aes::Aes256>::new(&key.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(plain);
    let mut raw = b"Salted__".to_vec();
    raw.extend_from_slice(salt);
    raw.extend_from_slice(&body);
    format!("{PREFIX}{}", STANDARD.encode(raw))
}

/// Replace every encrypted slot string in `v` by its JSON; how many were opened.
fn open_value(v: &mut Value) -> usize {
    match v {
        Value::String(s) if s.starts_with(PREFIX) => match decrypt(s).and_then(|(_, p)| serde_json::from_slice::<Value>(&p).ok()) {
            Some(j) => {
                *v = j;
                1
            }
            None => 0,
        },
        Value::Array(a) => a.iter_mut().map(open_value).sum(),
        Value::Object(m) => m.values_mut().map(open_value).sum(),
        _ => 0,
    }
}

/// The save with its slots decrypted, if `data` is a CrossCode save.
pub fn open(data: &[u8]) -> Option<Vec<u8>> {
    let head = &data[..data.len().min(64)];
    if !data.starts_with(b"{") || !head.windows(PREFIX.len()).any(|w| w == PREFIX.as_bytes()) {
        return None;
    }
    let mut v: Value = serde_json::from_slice(data).ok()?;
    if !v.is_object() || open_value(&mut v) == 0 {
        return None;
    }
    serde_json::to_vec(&v).ok()
}

/// Put edited slots back where `orig` had encrypted strings.
fn close_value(orig: &Value, new: &Value) -> Result<Value, String> {
    Ok(match (orig, new) {
        // A slot that couldn't be opened stays the same string: keep it as it was.
        (Value::String(s), Value::String(n)) if s.starts_with(PREFIX) && s == n => orig.clone(),
        (Value::String(s), _) if s.starts_with(PREFIX) => {
            let (salt, plain) = decrypt(s).ok_or("a save slot could not be read again")?;
            let before: Value = serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
            if &before == new {
                orig.clone()
            } else {
                Value::String(encrypt(&salt, &serde_json::to_vec(new).map_err(|e| e.to_string())?))
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => Value::Array(a.iter().zip(b).map(|(x, y)| close_value(x, y)).collect::<Result<_, _>>()?),
        (Value::Object(a), Value::Object(b)) => {
            let mut m = serde_json::Map::new();
            for (k, y) in b {
                m.insert(k.clone(), match a.get(k) {
                    Some(x) => close_value(x, y)?,
                    None => y.clone(),
                });
            }
            Value::Object(m)
        }
        _ => new.clone(),
    })
}

/// Pack the edited save. `original` is the file it came from: unchanged slots keep their
/// bytes, and an unchanged save is written back as it was.
pub fn pack(data: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
    if open(original).as_deref() == Some(data) {
        return Ok(original.to_vec());
    }
    let orig: Value = serde_json::from_slice(original).map_err(|e| e.to_string())?;
    let new: Value = serde_json::from_slice(data).map_err(|e| e.to_string())?;
    serde_json::to_vec(&close_value(&orig, &new)?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save() -> Vec<u8> {
        let slot = br#"{"map":"a","player":{"credit":1500,"level":12,"exp":40,"skillPoints":[1,0,0,0,0]}}"#;
        let globals = br#"{"feats":{"story-01":true}}"#;
        format!(r#"{{"slots":["{}"],"autoSlot":"{}","globals":"{}","lastSlot":0}}"#, encrypt(b"saltsalt", slot), encrypt(b"12345678", slot), encrypt(b"abcdefgh", globals)).into_bytes()
    }

    #[test]
    fn opens_and_packs() {
        let file = save();
        let plain = open(&file).unwrap();
        let v: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(v.pointer("/slots/0/player/credit"), Some(&Value::from(1500)));
        assert_eq!(v.pointer("/globals/feats/story-01"), Some(&Value::Bool(true)));
        assert_eq!(pack(&plain, &file).unwrap(), file, "an unchanged save is written back as it was");
        let mut e = v.clone();
        *e.pointer_mut("/slots/0/player/credit").unwrap() = Value::from(999999);
        let out = pack(&serde_json::to_vec(&e).unwrap(), &file).unwrap();
        let back: Value = serde_json::from_slice(&open(&out).unwrap()).unwrap();
        assert_eq!(back, e);
        let raw: Value = serde_json::from_slice(&out).unwrap();
        let orig: Value = serde_json::from_slice(&file).unwrap();
        assert_eq!(raw["autoSlot"], orig["autoSlot"], "an unchanged slot keeps its string");
        assert_ne!(raw["slots"][0], orig["slots"][0]);
        assert!(open(br#"{"slots":["plain"]}"#).is_none());
    }

    #[test]
    fn an_unreadable_slot_is_kept() {
        let good = encrypt(b"saltsalt", br#"{"player":{"credit":5}}"#);
        let bad = format!("{PREFIX}U2FsdGVkX1+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=");
        let file = format!(r#"{{"slots":["{good}"],"autoSlot":"{good}","globals":"{bad}","lastSlot":0}}"#).into_bytes();
        let plain = open(&file).unwrap();
        let mut v: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(v["globals"], Value::from(bad.as_str()));
        assert_eq!(pack(&plain, &file).unwrap(), file);
        *v.pointer_mut("/autoSlot/player/credit").unwrap() = Value::from(9);
        let out = pack(&serde_json::to_vec(&v).unwrap(), &file).unwrap();
        let back: Value = serde_json::from_slice(&open(&out).unwrap()).unwrap();
        assert_eq!(back.pointer("/autoSlot/player/credit"), Some(&Value::from(9)));
        assert_eq!(back["globals"], Value::from(bad.as_str()));
        *v.pointer_mut("/globals").unwrap() = Value::from("changed");
        assert!(pack(&serde_json::to_vec(&v).unwrap(), &file).is_err());
    }

    #[test]
    fn decodes_through_the_layers() {
        let file = save();
        let d = crate::formats::decode(&file);
        let crate::formats::Content::Json { value, .. } = &d.content else { panic!("not JSON") };
        assert_eq!(value.pointer("/autoSlot/player/level"), Some(&Value::from(12)));
        assert_eq!(crate::formats::encode(&d.layers, &d.content).unwrap(), file);
    }
}
