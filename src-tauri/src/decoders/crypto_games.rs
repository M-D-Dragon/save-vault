//! Chiffrements et désobfuscations de jeux (ES3, Godot, Terraria, Hollow Knight, Fallout Shelter,
//! Axiom Verge, jeux à clé fixe, XOR connus, Clicker Heroes, Last Epoch, Enter the Gungeon,
//! The Messenger, Aliens: Fireteam Elite, XOR 1 octet).

use aes::cipher::{block_padding::Pkcs7, AsyncStreamCipher, BlockDecrypt, BlockDecryptMut, BlockEncrypt, BlockEncryptMut, KeyInit, KeyIvInit};
use base64::Engine;
use md5::{Digest as _, Md5};
use sha2::Sha256;

use super::common::{deflate_pack, inflate_raw_strict, is_recognisable, json_ruled_out_by_start, looks_json, parse_json, xor_key};

pub const ES3_DEFAULT_PASSWORD: &str = "password";

/// Mots de passe publics de jeux utilisant Easy Save 3 (Phasmophobia, Lethal Company, R.E.P.O.).
pub const ES3_GAME_PASSWORDS: &[&str] = &[
    "t36gref9u84y7f43g",
    "lcslime14a5",
    "Why would you want to cheat?... :o It's no fun. :') :'D",
];

fn es3_key(password: &str, iv: &[u8]) -> [u8; 16] {
    let mut key = [0u8; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password.as_bytes(), iv, 100, &mut key);
    key
}

pub fn es3_decrypt(data: &[u8], password: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    if data.len() < 32 || (data.len() - 16) % 16 != 0 {
        return None;
    }
    let (iv, body) = data.split_at(16);
    let key = es3_key(password, iv);
    let mut last = aes::cipher::generic_array::GenericArray::clone_from_slice(&body[body.len() - 16..]);
    aes::Aes128::new(&key.into()).decrypt_block(&mut last);
    let before = if body.len() >= 32 { &body[body.len() - 32..body.len() - 16] } else { iv };
    last.iter_mut().zip(before).for_each(|(b, c)| *b ^= c);
    let n = last[15];
    if n == 0 || n > 16 || last[16 - n as usize..].iter().any(|&b| b != n) {
        return None;
    }
    let plain = cbc::Decryptor::<aes::Aes128>::new(&key.into(), iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(body)
        .ok()?;
    Some((iv.to_vec(), plain))
}

pub fn es3_decrypt_any(data: &[u8], password: Option<&str>, accept: fn(&[u8]) -> bool) -> Option<(String, Vec<u8>, Vec<u8>)> {
    if std::str::from_utf8(data).is_ok() {
        return None;
    }
    let mut candidates: Vec<&str> = password.into_iter().collect();
    for pw in std::iter::once(&ES3_DEFAULT_PASSWORD).chain(ES3_GAME_PASSWORDS) {
        if !candidates.contains(pw) {
            candidates.push(pw);
        }
    }
    for pw in candidates {
        if let Some((iv, plain)) = es3_decrypt(data, pw) {
            if accept(&plain) {
                return Some((pw.to_string(), iv, plain));
            }
        }
    }
    None
}

pub fn es3_encrypt(plain: &[u8], password: &str, iv: &[u8]) -> Result<Vec<u8>, String> {
    let key = es3_key(password, iv);
    let iv16: [u8; 16] = iv.try_into().map_err(|_| "IV ES3 invalide".to_string())?;
    let body = cbc::Encryptor::<aes::Aes128>::new(&key.into(), &iv16.into()).encrypt_padded_vec_mut::<Pkcs7>(plain);
    Ok([iv, &body].concat())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GodotEnc {
    pub password: String,
    /// Godot 4 stocke un IV (AES-256-CFB) ; Godot 3 n'en a pas (AES-256-ECB).
    pub iv: Option<Vec<u8>>,
    pub mode: u32,
}

fn godot_key(password: &str) -> [u8; 32] {
    let hex: String = Md5::digest(password.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    hex.as_bytes().try_into().unwrap_or([0u8; 32])
}

fn padded16(len: usize) -> usize {
    len.div_ceil(16) * 16
}

pub fn godot_decrypt(data: &[u8], password: Option<&str>) -> Option<(GodotEnc, Vec<u8>)> {
    let password = password?;
    if !data.starts_with(b"GDEC") || data.len() < 32 {
        return None;
    }
    let mode = u32::from_le_bytes(data[4..8].try_into().ok()?);
    let md5_sum: [u8; 16] = data[8..24].try_into().ok()?;
    let length = u64::from_le_bytes(data[24..32].try_into().ok()?) as usize;
    let key = godot_key(password);
    if let Some(iv) = data.get(32..48) {
        if let Some(enc) = data.get(48..48 + padded16(length)) {
            let mut buf = enc.to_vec();
            cfb_mode::Decryptor::<aes::Aes256>::new(&key.into(), iv.into()).decrypt(&mut buf);
            buf.truncate(length);
            if Md5::digest(&buf).as_slice() == md5_sum {
                return Some((GodotEnc { password: password.into(), iv: Some(iv.to_vec()), mode }, buf));
            }
        }
    }
    if let Some(enc) = data.get(32..32 + padded16(length)) {
        let cipher = aes::Aes256::new(&key.into());
        let mut buf = enc.to_vec();
        for block in buf.chunks_mut(16) {
            cipher.decrypt_block(block.into());
        }
        buf.truncate(length);
        if Md5::digest(&buf).as_slice() == md5_sum {
            return Some((GodotEnc { password: password.into(), iv: None, mode }, buf));
        }
    }
    None
}

pub fn godot_encrypt(plain: &[u8], info: &GodotEnc) -> Result<Vec<u8>, String> {
    let key = godot_key(&info.password);
    let mut out = b"GDEC".to_vec();
    out.extend_from_slice(&info.mode.to_le_bytes());
    out.extend_from_slice(&Md5::digest(plain));
    out.extend_from_slice(&(plain.len() as u64).to_le_bytes());
    let mut buf = plain.to_vec();
    buf.resize(padded16(plain.len()), 0);
    match &info.iv {
        Some(iv) => {
            out.extend_from_slice(iv);
            let iv16: [u8; 16] = iv.as_slice().try_into().map_err(|_| "IV Godot invalide".to_string())?;
            cfb_mode::Encryptor::<aes::Aes256>::new(&key.into(), &iv16.into()).encrypt(&mut buf);
        }
        None => {
            let cipher = aes::Aes256::new(&key.into());
            for block in buf.chunks_mut(16) {
                cipher.encrypt_block(block.into());
            }
        }
    }
    out.extend_from_slice(&buf);
    Ok(out)
}

/// Terraria `.plr` : AES-128-CBC avec clé = IV = "h3y_gUyZ" en UTF-16LE.
fn terraria_key() -> [u8; 16] {
    let mut k = [0u8; 16];
    for (i, u) in "h3y_gUyZ".encode_utf16().enumerate() {
        k[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
    }
    k
}

pub fn terraria_decrypt(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 32 || data.len() % 16 != 0 {
        return None;
    }
    let k = terraria_key();
    let plain = cbc::Decryptor::<aes::Aes128>::new(&k.into(), &k.into())
        .decrypt_padded_vec_mut::<Pkcs7>(data)
        .ok()?;
    (plain.len() > 12 && &plain[4..11] == b"relogic" && plain[11] == 3).then_some(plain)
}

pub fn terraria_encrypt(plain: &[u8]) -> Vec<u8> {
    let k = terraria_key();
    cbc::Encryptor::<aes::Aes128>::new(&k.into(), &k.into()).encrypt_padded_vec_mut::<Pkcs7>(plain)
}

/// Hollow Knight `user*.dat` : chaîne .NET BinaryFormatter contenant base64(AES-256-ECB(PKCS7)).
const HK_KEY: &[u8; 32] = b"UKu52ePUBwetZ9wNX88o54dnfKRu0T1l";
const HK_HEADER: [u8; 22] = [0, 1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 1, 0, 0, 0, 0, 0, 0, 0, 6, 1, 0, 0, 0];

pub fn hollow_knight_decrypt(data: &[u8]) -> Option<Vec<u8>> {
    let rest = data.strip_prefix(&HK_HEADER[..])?;
    let (mut len, mut shift, mut i) = (0usize, 0, 0);
    loop {
        let b = *rest.get(i)?;
        len |= ((b & 0x7F) as usize) << shift;
        i += 1;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
    let text = rest.get(i..i + len)?;
    if rest.get(i + len..) != Some(&[0x0B][..]) {
        return None;
    }
    let mut buf = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
    if buf.is_empty() || buf.len() % 16 != 0 {
        return None;
    }
    let cipher = aes::Aes256::new(HK_KEY.into());
    for block in buf.chunks_exact_mut(16) {
        cipher.decrypt_block(block.into());
    }
    let pad = *buf.last()? as usize;
    if !(1..=16).contains(&pad) || buf[buf.len() - pad..].iter().any(|&b| b as usize != pad) {
        return None;
    }
    buf.truncate(buf.len() - pad);
    Some(buf)
}

pub fn hollow_knight_encrypt(plain: &[u8]) -> Vec<u8> {
    let pad = 16 - plain.len() % 16;
    let mut buf = plain.to_vec();
    buf.extend(std::iter::repeat(pad as u8).take(pad));
    let cipher = aes::Aes256::new(HK_KEY.into());
    for block in buf.chunks_exact_mut(16) {
        cipher.encrypt_block(block.into());
    }
    let text = base64::engine::general_purpose::STANDARD.encode(&buf);
    let mut out = HK_HEADER.to_vec();
    let mut n = text.len();
    while n >= 0x80 {
        out.push((n as u8 & 0x7F) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    out.extend_from_slice(text.as_bytes());
    out.push(0x0B);
    out
}

/// Fallout Shelter `Vault<n>.sav` : base64(AES-256-CBC(PKCS7)).
const FS_KEY: [u8; 32] = [
    0xa7, 0xca, 0x9f, 0x33, 0x66, 0xd8, 0x92, 0xc2, 0xf0, 0xbe, 0xf4, 0x17, 0x34, 0x1c, 0xa9, 0x71,
    0xb6, 0x9a, 0xe9, 0xf7, 0xba, 0xcc, 0xcf, 0xfc, 0xf4, 0x3c, 0x62, 0xd1, 0xd7, 0xd0, 0x21, 0xf9,
];
const FS_IV: &[u8; 16] = b"tu89geji340t89u2";

pub fn fallout_shelter_decrypt(data: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(data).ok()?.trim();
    if text.len() < 24 || !text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')) {
        return None;
    }
    let raw = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
    if raw.is_empty() || raw.len() % 16 != 0 {
        return None;
    }
    let plain = cbc::Decryptor::<aes::Aes256>::new(&FS_KEY.into(), FS_IV.into())
        .decrypt_padded_vec_mut::<Pkcs7>(&raw)
        .ok()?;
    plain.first().is_some_and(|&b| b == b'{').then_some(plain)
}

pub fn fallout_shelter_encrypt(plain: &[u8]) -> Vec<u8> {
    let body = cbc::Encryptor::<aes::Aes256>::new(&FS_KEY.into(), FS_IV.into()).encrypt_padded_vec_mut::<Pkcs7>(plain);
    base64::engine::general_purpose::STANDARD.encode(body).into_bytes()
}

/// Axiom Verge `Save<n>.sav` : AES-128-CBC XML.
const AV_KEY: [u8; 16] = [186, 173, 240, 13, 0, 0, 0, 0, 32, 48, 68, 194, 19, 228, 31, 255];
const AV_IV: [u8; 16] = [229, 255, 255, 255, 229, 186, 7, 0, 186, 173, 240, 13, 255, 0, 255, 0];

pub fn axiom_verge_decrypt(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 32 || data.len() % 16 != 0 {
        return None;
    }
    let mut head = [0u8; 16];
    head.copy_from_slice(&data[..16]);
    let first = cbc::Decryptor::<aes::Aes128>::new(&AV_KEY.into(), &AV_IV.into())
        .decrypt_padded_vec_mut::<aes::cipher::block_padding::NoPadding>(&head)
        .ok()?;
    if !first.starts_with(b"<?xml") && !first.starts_with(b"\xEF\xBB\xBF<?xml") {
        return None;
    }
    let plain = cbc::Decryptor::<aes::Aes128>::new(&AV_KEY.into(), &AV_IV.into())
        .decrypt_padded_vec_mut::<Pkcs7>(data)
        .ok()?;
    plain.windows(11).any(|w| w == b"THSaveData>" || w == b"<THSaveData").then_some(plain)
}

pub fn axiom_verge_encrypt(plain: &[u8]) -> Vec<u8> {
    cbc::Encryptor::<aes::Aes128>::new(&AV_KEY.into(), &AV_IV.into()).encrypt_padded_vec_mut::<Pkcs7>(plain)
}

// ------------------------------------------------------------------ Clés fixes (keyed)

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyedWrap {
    Megabonk,
    Eiyuden,
    Suikoden(Vec<u8>),
    DaveTheDiver,
}

impl KeyedWrap {
    pub fn label(&self) -> &'static str {
        match self {
            KeyedWrap::Megabonk => "Megabonk (AES-256-CBC)",
            KeyedWrap::Eiyuden => "Eiyuden Chronicle (3DES-CBC)",
            KeyedWrap::Suikoden(_) => "Suikoden I & II HD (AES-256-CBC)",
            KeyedWrap::DaveTheDiver => "Dave the Diver (XOR GameData)",
        }
    }
}

const fn nib(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => c - b'A' + 10,
    }
}

const fn hexn<const N: usize>(s: &str) -> [u8; N] {
    let b = s.as_bytes();
    let mut out = [0u8; N];
    let mut i = 0;
    while i < N {
        out[i] = nib(b[i * 2]) << 4 | nib(b[i * 2 + 1]);
        i += 1;
    }
    out
}

const MEGABONK_KEY: [u8; 32] = hexn::<32>("D940840D5AE7C7907B092437BC0C5B44AAF70E273E12D0FB4DA2B8C767CC911D");
const MEGABONK_IV: [u8; 16] = hexn::<16>("37864EF15C24BC0ACBC60E3978EF1F06");
const EIYUDEN_KEY: [u8; 24] = hexn::<24>("b3ba76ead29507bad9e68bab87b6e920fe5193bdce92a870");
const EIYUDEN_IV: [u8; 8] = hexn::<8>("2f6e9693c9779505");
const SUIKODEN_PASSWORD: &[u8] = b"auDotXSC3fCBCwQk1nQ3aT7Xe1Vk3BmG";
const SUIKODEN_HEAD: &[u8] = b"GR_DATA:";
const DAVE_KEY: &[u8; 8] = b"GameData";

fn may_start_json(first: &[u8]) -> bool {
    let d = first.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(first);
    match d.iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b) => matches!(b, b'{' | b'['),
        None => true,
    }
}

fn suikoden_key(salt: &[u8]) -> ([u8; 32], [u8; 16]) {
    let mut out = Vec::with_capacity(64);
    let mut prev: Vec<u8> = vec![];
    while out.len() < 48 {
        let h = Sha256::new()
            .chain_update(&prev)
            .chain_update(SUIKODEN_PASSWORD)
            .chain_update(salt)
            .finalize();
        prev = h.to_vec();
        out.extend_from_slice(&h);
    }
    (out[..32].try_into().unwrap_or([0u8; 32]), out[32..48].try_into().unwrap_or([0u8; 16]))
}

fn dave_xor(text: &str) -> String {
    text.chars()
        .enumerate()
        .map(|(i, c)| char::from_u32(c as u32 ^ DAVE_KEY[i % 8] as u32).unwrap_or(c))
        .collect()
}

pub fn keyed_open(d: &[u8]) -> Option<(KeyedWrap, Vec<u8>)> {
    if d.len() > 2 && d[0] ^ DAVE_KEY[0] == b'{' && d[1] ^ DAVE_KEY[1] == b'"' {
        let text = std::str::from_utf8(d).ok()?;
        let plain = dave_xor(text).into_bytes();
        if looks_json(&plain) && serde_json::from_slice::<serde_json::Value>(&plain).is_ok() {
            return Some((KeyedWrap::DaveTheDiver, plain));
        }
    }
    if let Some(rest) = d.strip_prefix(SUIKODEN_HEAD) {
        let text: Vec<u8> = rest.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
        let raw = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
        if raw.len() < 32 || (raw.len() - 16) % 16 != 0 {
            return None;
        }
        let (key, iv) = suikoden_key(&raw[..16]);
        let plain = cbc::Decryptor::<aes::Aes256>::new(&key.into(), &iv.into())
            .decrypt_padded_vec_mut::<Pkcs7>(&raw[16..])
            .ok()?;
        return looks_json(&plain).then(|| (KeyedWrap::Suikoden(raw[..16].to_vec()), plain));
    }
    if d.len() >= 16 && d.len() % 16 == 0 {
        let mut first = [0u8; 16];
        first.copy_from_slice(&d[..16]);
        cbc::Decryptor::<aes::Aes256>::new(&MEGABONK_KEY.into(), &MEGABONK_IV.into()).decrypt_block_mut((&mut first).into());
        if may_start_json(&first) {
            if let Some(p) = cbc::Decryptor::<aes::Aes256>::new(&MEGABONK_KEY.into(), &MEGABONK_IV.into())
                .decrypt_padded_vec_mut::<Pkcs7>(d)
                .ok()
                .filter(|p| looks_json(p))
            {
                return Some((KeyedWrap::Megabonk, p));
            }
        }
    }
    if d.len() >= 8 && d.len() % 8 == 0 {
        let mut first = [0u8; 8];
        first.copy_from_slice(&d[..8]);
        cbc::Decryptor::<des::TdesEde3>::new(&EIYUDEN_KEY.into(), &EIYUDEN_IV.into()).decrypt_block_mut((&mut first).into());
        if may_start_json(&first) {
            let p = cbc::Decryptor::<des::TdesEde3>::new(&EIYUDEN_KEY.into(), &EIYUDEN_IV.into())
                .decrypt_padded_vec_mut::<Pkcs7>(d)
                .ok();
            if let Some(p) = p.filter(|p| looks_json(p)) {
                return Some((KeyedWrap::Eiyuden, p));
            }
        }
    }
    None
}

pub fn keyed_close(w: &KeyedWrap, plain: &[u8]) -> Vec<u8> {
    match w {
        KeyedWrap::DaveTheDiver => dave_xor(&String::from_utf8_lossy(plain)).into_bytes(),
        KeyedWrap::Megabonk => cbc::Encryptor::<aes::Aes256>::new(&MEGABONK_KEY.into(), &MEGABONK_IV.into())
            .encrypt_padded_vec_mut::<Pkcs7>(plain),
        KeyedWrap::Eiyuden => cbc::Encryptor::<des::TdesEde3>::new(&EIYUDEN_KEY.into(), &EIYUDEN_IV.into())
            .encrypt_padded_vec_mut::<Pkcs7>(plain),
        KeyedWrap::Suikoden(salt) => {
            let (key, iv) = suikoden_key(salt);
            let mut raw = salt.clone();
            raw.extend(
                cbc::Encryptor::<aes::Aes256>::new(&key.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(plain),
            );
            [SUIKODEN_HEAD, base64::engine::general_purpose::STANDARD.encode(raw).as_bytes()].concat()
        }
    }
}

// ------------------------------------------------------------------ Clés XOR connues, en-têtes & jeux texte simples

pub const KNOWN_XOR_KEYS: &[(&str, &str)] = &[
    ("", "key"),
    ("Bounty of One", "cheh"),
    ("Magicraft", "Encrypt"),
    ("Idle Slayer", "If you manage to get this string you are allowed to hack the game all you want"),
    ("CloverPit", "H\x06\\\x11\x06C\x01`\x18UB\x18\x19\x1a\x00JZ\x1a\x00QVFNG\x0c\x1b\x01"),
];

pub fn known_xor_label(key: &str) -> String {
    match KNOWN_XOR_KEYS.iter().find(|(_, k)| *k == key) {
        Some((game, _)) if !game.is_empty() => format!("Chiffrement {game} (XOR)"),
        _ => format!("XOR (clé {key:?})"),
    }
}

pub fn peel_known_xor(data: &[u8]) -> Option<(String, Vec<u8>)> {
    if looks_json(data) {
        return None;
    }
    KNOWN_XOR_KEYS.iter().find_map(|(_, k)| {
        if json_ruled_out_by_start(&xor_key(&data[..data.len().min(64)], k.as_bytes())) {
            return None;
        }
        let plain = xor_key(data, k.as_bytes());
        std::str::from_utf8(&plain).ok().and_then(|t| parse_json(t.trim())).map(|_| (k.to_string(), plain))
    })
}

pub const CLICKER_KEY: &str = "7e8bb5a89f2842ac4af01b3b7e228592";
pub const GUNGEON_KEY: &str = "Putting in a super basic encryption pass so our saves are a little harder to edit than just opening a text or hex editor.  Need a secret key or some such... so here's some nonsense.";

pub fn clicker_heroes_open(data: &[u8]) -> Option<Vec<u8>> {
    let body = data.strip_prefix(CLICKER_KEY.as_bytes())?;
    let trimmed: Vec<u8> = body.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let zipped = base64::engine::general_purpose::STANDARD.decode(trimmed).ok()?;
    inflate_raw_strict(&zipped).ok()
}

pub fn clicker_heroes_pack(data: &[u8]) -> Result<Vec<u8>, String> {
    let zipped = deflate_pack(data)?;
    let mut out = CLICKER_KEY.as_bytes().to_vec();
    out.extend_from_slice(base64::engine::general_purpose::STANDARD.encode(zipped).as_bytes());
    Ok(out)
}

/// Last Epoch (`EPOCH`) et Enter the Gungeon (`version: ...\n` + XOR).
pub fn peel_header(data: &[u8]) -> Option<(Vec<u8>, &'static str, &'static str, Vec<u8>)> {
    if let Some(body) = data.strip_prefix(b"EPOCH") {
        if std::str::from_utf8(body).is_ok_and(|t| parse_json(t.trim()).is_some()) {
            return Some((b"EPOCH".to_vec(), "", "En-tête Last Epoch", body.to_vec()));
        }
    }
    if data.starts_with(b"version: ") {
        let at = data.iter().position(|&b| b == b'\n')? + 1;
        let plain = xor_key(&data[at..], GUNGEON_KEY.as_bytes());
        if std::str::from_utf8(&plain).is_ok_and(|t| parse_json(t.trim()).is_some()) {
            return Some((data[..at].to_vec(), GUNGEON_KEY, "Enter the Gungeon (XOR)", plain));
        }
    }
    None
}

/// The Messenger (`SaveGame.txt`) : chaque point de code UTF-8 XOR 0x81 (hors retours ligne).
pub fn charxor_open(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if !data.starts_with(&[0xC3, 0xBA]) {
        return None;
    }
    let mut end = data.len();
    while end > 0 && matches!(data[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    let text = std::str::from_utf8(&data[..end]).ok()?;
    let plain: String = text.chars().map(|c| char::from_u32(c as u32 ^ 0x81)).collect::<Option<_>>()?;
    serde_json::from_str::<serde_json::Value>(&plain).ok()?;
    Some((plain.into_bytes(), data[end..].to_vec()))
}

pub fn charxor_pack(json: &[u8], tail: &[u8]) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(json).map_err(|e| e.to_string())?;
    let mut out = text
        .chars()
        .map(|c| char::from_u32(c as u32 ^ 0x81))
        .collect::<Option<String>>()
        .ok_or_else(|| "caractère impossible à ré-encoder pour The Messenger".to_string())?
        .into_bytes();
    out.extend_from_slice(tail);
    Ok(out)
}

/// Aliens: Fireteam Elite : JSON avec chaque octet décalé de -1.
pub fn shifted_open(data: &[u8]) -> Option<Vec<u8>> {
    if data.first() != Some(&0x7A) || data.len() < 16 {
        return None;
    }
    let plain: Vec<u8> = data.iter().map(|b| b.wrapping_add(1)).collect();
    let head = std::str::from_utf8(&plain[..16]).ok()?;
    if !head.trim_start_matches('{').trim_start().starts_with('"') {
        return None;
    }
    serde_json::from_slice::<serde_json::Value>(&plain).ok()?;
    Some(plain)
}

pub fn shifted_pack(plain: &[u8]) -> Vec<u8> {
    plain.iter().map(|b| b.wrapping_sub(1)).collect()
}

fn looks_like_xml_text(t: &str) -> bool {
    let s = t.trim_start_matches('\u{FEFF}').trim();
    if s.starts_with("<?xml") {
        return s.contains("?>");
    }
    s.starts_with('<') && s.ends_with('>') && !s.starts_with("<!DOCTYPE html") && crate::xml::is_xml(s.as_bytes())
}

/// XOR 1 octet vers JSON ou XML.
pub fn peel_xor_byte(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    if data.len() < 8 {
        return None;
    }
    if let Ok(t) = std::str::from_utf8(data) {
        if t.trim_start().starts_with('<') || looks_json(data) {
            return None;
        }
    }
    for target in [b'{', b'[', b'<'] {
        let k = data[0] ^ target;
        if k == 0 {
            continue;
        }
        let plain: Vec<u8> = data.iter().map(|b| b ^ k).collect();
        let Ok(text) = std::str::from_utf8(&plain) else { continue };
        let t = text.trim();
        if parse_json(t).is_some() || (target == b'<' && looks_like_xml_text(t)) {
            return Some((k, plain));
        }
    }
    None
}

/// Helper ES3 avec validation standard SaveVault/use-ref.
pub fn peel_es3(data: &[u8], password: Option<&str>) -> Option<(String, Vec<u8>, Vec<u8>)> {
    es3_decrypt_any(data, password, is_recognisable)
}
