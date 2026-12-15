//! Attack on Titan 3 (A.O.T. 3, PC): the files of a save folder (`AUTOSAVE`, `COMMONSAVE`,
//! `SAVEDATA1` to `SAVEDATA4`, `SYSTEMSAVE`). Each file is one chunk of the save: four ASCII
//! tag letters, the version 2, the encrypted length of the JSON text and the JSON text itself,
//! then zero bytes up to the chunk's fixed size.
//!
//! The text is encrypted with AES-256 in CBC mode; the bytes that do not fill a last block are
//! mixed with a second table instead. The key and the tables are constants of the game and are
//! the same for every player. Nothing in the files is signed or summed.
//!
//! The text is `[{ "<hashed name>": value, ... }]`. The item counts (an object keyed by item id)
//! are shown without the ids that are not known and hold nothing, and the game's "owned" bit for
//! every id that holds something is set again on save.

use super::aot3_tables::{IV, TAIL};
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes256;
use serde_json::{Map, Number, Value};

const KEY: [u8; 32] = [
    0xf2, 0xd7, 0xe4, 0xcf, 0x17, 0xe3, 0x27, 0xde, 0x9f, 0x15, 0xe0, 0xc5, 0x54, 0x0f, 0xe7, 0xad, 0x26, 0x4a, 0x66, 0x49, 0xcc, 0xae, 0xdc, 0xbe,
    0xa7, 0x2b, 0x03, 0x67, 0x23, 0x6b, 0xa8, 0xaf,
];

/// The chunk tags; the position is also the file's number (`00000005.bin` is `MOTI`).
const TAGS: [&[u8; 4]; 23] = [
    b"SISU", b"KYOU", b"CHUU", b"KURI", b"HIBI", b"MOTI", b"HEKI", b"PURE", b"SEBU", b"UNEI", b"TUUJ", b"MORI", b"HEIG", b"ISEK", b"SIGA",
    b"TORO", b"YAMA", b"SITI", b"MSBI", b"DOTE", b"MONO", b"IYOU", b"YUZA",
];

const ITEMS: &str = "CD7F1003";
const OWNED: &str = "090A4893";

/// Item ids that are named on the screen; the others show only while they hold something.
pub const KNOWN: &[u16] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 165, 166, 167, 168, 169, 170, 171, 172, 173, 174, 175, 176, 177, 178, 179, 180, 181, 182, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194, 195, 196, 197, 198, 199, 200, 201, 202, 203, 210, 211, 212, 213, 214, 215, 216, 217, 218, 250, 251, 252, 253, 254, 255, 256, 257, 258, 259, 260, 261, 262, 263, 264, 265, 266, 267, 268, 269, 270, 271, 272, 273, 274, 280, 281, 282, 283, 284, 285, 286, 287, 288, 289, 290];

fn cipher() -> Aes256 {
    Aes256::new(GenericArray::from_slice(&KEY))
}

fn tail_decrypt(input: &[u8], prev: &[u8]) -> Vec<u8> {
    let mut c = prev[0] as usize;
    let mut out = Vec::with_capacity(input.len());
    for (j, b) in input.iter().enumerate() {
        out.push(b ^ TAIL[c % 19][j] ^ prev[j]);
        c = *b as usize;
    }
    out
}

fn tail_encrypt(input: &[u8], prev: &[u8]) -> Vec<u8> {
    let mut c = prev[0] as usize;
    let mut out = Vec::with_capacity(input.len());
    for (j, b) in input.iter().enumerate() {
        let o = b ^ prev[j] ^ TAIL[c % 19][j];
        out.push(o);
        c = o as usize;
    }
    out
}

fn tag_index(d: &[u8]) -> Option<usize> {
    if d.len() < 12 || d[4..8] != 2u32.to_le_bytes() {
        return None;
    }
    TAGS.iter().position(|t| d[..4] == t[..])
}

fn decrypt(d: &[u8]) -> Option<Vec<u8>> {
    let idx = tag_index(d)?;
    let len_bytes = tail_decrypt(&d[8..12], &IV[idx]);
    let len = u32::from_le_bytes(len_bytes.try_into().ok()?) as usize;
    let end = len.checked_add(12)?;
    if len < 2 || end > d.len() {
        return None;
    }
    let body = &d[12..end];
    let iv = IV[(len + 1) & 0xff];
    let n = len / 16;
    let aes = cipher();
    let mut out = Vec::with_capacity(len);
    let mut prev = iv;
    for i in 0..n {
        let mut block = GenericArray::clone_from_slice(&body[i * 16..i * 16 + 16]);
        aes.decrypt_block(&mut block);
        for (b, p) in block.iter().zip(prev.iter()) {
            out.push(b ^ p);
        }
        prev.copy_from_slice(&body[i * 16..i * 16 + 16]);
    }
    out.extend(tail_decrypt(&body[n * 16..], &prev));
    Some(out)
}

fn encrypt(tag: usize, plain: &[u8], size: usize) -> Result<Vec<u8>, String> {
    let len = plain.len();
    if len.checked_add(12).is_none_or(|n| n > size) {
        return Err("The edited data no longer fits in this save file".into());
    }
    let aes = cipher();
    let mut prev = IV[(len + 1) & 0xff];
    let n = len / 16;
    let mut body = Vec::with_capacity(len);
    for i in 0..n {
        let mut block = [0u8; 16];
        for j in 0..16 {
            block[j] = plain[i * 16 + j] ^ prev[j];
        }
        let mut g = GenericArray::from(block);
        aes.encrypt_block(&mut g);
        prev.copy_from_slice(&g);
        body.extend_from_slice(&g);
    }
    body.extend(tail_encrypt(&plain[n * 16..], &prev));
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(TAGS[tag]);
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend(tail_encrypt(&(len as u32).to_le_bytes(), &IV[tag]));
    out.extend(body);
    out.resize(size, 0);
    Ok(out)
}

fn plain_json(d: &[u8]) -> Option<(usize, Value)> {
    let idx = tag_index(d)?;
    let plain = decrypt(d)?;
    if !plain.starts_with(b"[{") {
        return None;
    }
    let v: Value = serde_json::from_slice(&plain).ok()?;
    Some((idx, v))
}

fn shown(id: &str, v: &Value) -> bool {
    id.parse::<u16>().is_ok_and(|n| KNOWN.contains(&n)) || v.as_i64() != Some(0)
}

/// The category of an item id (the game's own tabs of the inventory).
fn category(id: usize) -> &'static str {
    match id {
        0..=31 | 60..=91 => "Materials",
        45..=59 => "Recon squad supplies",
        100..=112 => "Ingredients",
        150..=203 => "Gifts",
        210..=218 => "Training manuals",
        250..=290 => "Key items",
        _ => "Other items",
    }
}

const CATEGORIES: [&str; 7] = ["Materials", "Ingredients", "Recon squad supplies", "Training manuals", "Gifts", "Key items", "Other items"];
const VIEW_ITEMS: &str = "Items";

/// The object `map` with the key `from` called `to` and holding `value`, in the same place.
fn replace_key(map: &Map<String, Value>, from: &str, to: &str, value: Value) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in map {
        if k == from {
            out.insert(to.to_string(), value.clone());
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// The chunk's JSON text as the screen shows it: the item counts sorted into the inventory's tabs.
pub fn open(d: &[u8]) -> Option<Vec<u8>> {
    let (_, mut v) = plain_json(d)?;
    let top = v.get_mut(0)?.as_object_mut()?;
    if let Some(Value::Object(items)) = top.get(ITEMS) {
        let mut tabs: Map<String, Value> = CATEGORIES.iter().map(|c| (c.to_string(), Value::Object(Map::new()))).collect();
        for (k, n) in items.iter().filter(|(k, n)| shown(k, n)) {
            let Ok(id) = k.parse::<usize>() else { continue };
            if let Some(Value::Object(t)) = tabs.get_mut(category(id)) {
                t.insert(k.clone(), n.clone());
            }
        }
        tabs.retain(|_, t| t.as_object().is_some_and(|o| !o.is_empty()));
        *top = replace_key(top, ITEMS, VIEW_ITEMS, Value::Object(tabs));
    }
    serde_json::to_vec(&v).ok()
}

/// The game writes a float's exponent without a plus sign (`3.4028234663852886e38`); the JSON writer adds
/// one. Outside of text, `e+` between digits goes back to `e`, so an unchanged chunk reads back byte for byte.
fn game_exponents(json: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(json.len());
    let (mut in_text, mut escaped) = (false, false);
    for (i, &b) in json.iter().enumerate() {
        if in_text {
            escaped = !escaped && b == b'\\';
            if b == b'"' && !escaped {
                in_text = false;
            }
        } else if b == b'"' {
            in_text = true;
            escaped = false;
        } else if b == b'+' && i > 0 && json[i - 1] == b'e' && i > 1 && json[i - 2].is_ascii_digit() && json.get(i + 1).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        out.push(b);
    }
    out
}

/// The file again, from the original file and the edited JSON text of `open`.
pub fn close(original: &[u8], edited: &[u8]) -> Result<Vec<u8>, String> {
    let (tag, full) = plain_json(original).ok_or("This is not an Attack on Titan 3 save file")?;
    let mut rest: Value = serde_json::from_slice(edited).map_err(|e| e.to_string())?;
    let top = rest.get_mut(0).and_then(Value::as_object_mut).ok_or("This is not an Attack on Titan 3 save file")?;
    if let Some(Value::Object(tabs)) = top.get(VIEW_ITEMS) {
        let mut counts = match full.pointer(&format!("/0/{ITEMS}")) {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        for tab in tabs.values().filter_map(Value::as_object) {
            for (k, n) in tab {
                counts.insert(k.clone(), n.clone());
            }
        }
        // The game sets an item's bit when it is first obtained; an item that holds something needs it.
        let mut bits: Vec<(usize, u64)> = vec![];
        for (k, n) in &counts {
            if let (Ok(id), Some(n)) = (k.parse::<usize>(), n.as_i64()) {
                if n > 0 {
                    bits.push((id, 1u64 << (id % 32)));
                }
            }
        }
        *top = replace_key(top, VIEW_ITEMS, ITEMS, Value::Object(counts));
        if let Some(Value::Object(flags)) = top.get_mut(OWNED) {
            for (id, bit) in bits {
                let key = format!("flag{}", id / 32);
                if let Some(f) = flags.get(&key).and_then(Value::as_u64) {
                    flags.insert(key, Value::Number(Number::from(f | bit)));
                }
            }
        }
    }
    let plain = game_exponents(serde_json::to_vec(&rest).map_err(|e| e.to_string())?);
    encrypt(tag, &plain, original.len())
}

/// A chunk of made-up text, for tests of the screens.
#[cfg(test)]
pub fn synthetic(file_number: usize, json: &str, size: usize) -> Vec<u8> {
    encrypt(file_number, json.as_bytes(), size).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// Chunks made from made-up text with the game's own routine.
    const VECTORS: [(&str, &str); 3] = [
        ("[1,2]", "4d4f544902000000e0b3312ec61bd1d191"),
        ("[{\"a\":12345678}]", "4d4f544902000000f5225003e20c9ae67a6daac2a7237c2e12e2d78b"),
        (
            "[{\"9A4299A5\":500,\"F9F252DF\":0,\"x\":1}]",
            "4d4f544902000000c067312e9dae10163242adc1928e60335c8208e11d3018ff1eabd229a2292e94e77b52b778c0fbe407",
        ),
    ];

    #[test]
    fn matches_the_games_own_chunks() {
        for (plain, hex) in VECTORS {
            let want = unhex(hex);
            let got = encrypt(5, plain.as_bytes(), want.len() + 20).unwrap();
            assert_eq!(&got[..want.len()], &want[..], "{plain}");
            assert!(got[want.len()..].iter().all(|b| *b == 0));
            assert_eq!(decrypt(&got).unwrap(), plain.as_bytes());
        }
    }

    fn sample() -> Vec<u8> {
        let mut items = String::new();
        for i in 0..300 {
            items += &format!("{}\"{i}\":{}", if i == 0 { "" } else { "," }, if i == 4 { 9 } else { 0 });
        }
        let json = format!(
            "[{{\"9A4299A5\":500,\"{ITEMS}\":{{{items}}},\"{OWNED}\":{{\"flag0\":16,\"flag1\":0,\"flag2\":0,\"flag3\":0}}}}]"
        );
        encrypt(5, json.as_bytes(), 20_000).unwrap()
    }

    #[test]
    fn opens_hides_empty_items_and_closes_unchanged() {
        let d = sample();
        let view: Value = serde_json::from_slice(&open(&d).unwrap()).unwrap();
        let items = view.pointer("/0/Items/Materials").unwrap().as_object().unwrap();
        assert!(items.contains_key("0") && items.contains_key("4") && !items.contains_key("120"));
        assert!(view.pointer("/0/Items/Other items/120").is_none());
        assert_eq!(close(&d, &open(&d).unwrap()).unwrap(), d);
    }

    #[test]
    fn a_raised_count_sets_the_owned_bit() {
        let d = sample();
        let mut view: Value = serde_json::from_slice(&open(&d).unwrap()).unwrap();
        *view.pointer_mut("/0/Items/Materials/1").unwrap() = Value::from(25);
        let out = close(&d, &serde_json::to_vec(&view).unwrap()).unwrap();
        let back: Value = serde_json::from_slice(&decrypt(&out).unwrap()).unwrap();
        assert_eq!(back.pointer(&format!("/0/{ITEMS}/1")), Some(&Value::from(25)));
        assert_eq!(back.pointer(&format!("/0/{ITEMS}/120")), Some(&Value::from(0)));
        assert_eq!(back.pointer(&format!("/0/{OWNED}/flag0")).and_then(Value::as_u64), Some(18));
    }

    #[test]
    fn keeps_the_games_exponent_style() {
        let json = "[{\"a\":3.4028234663852886e38,\"b\":\"x1e+5\",\"c\":[0.5,1e-7]}]";
        let d = encrypt(20, json.as_bytes(), 4096).unwrap();
        let out = close(&d, &open(&d).unwrap()).unwrap();
        assert_eq!(out, d);
        assert_eq!(game_exponents(b"[1.5e+10,\"2e+3\"]".to_vec()), b"[1.5e10,\"2e+3\"]".to_vec());
    }

    #[test]
    fn refuses_other_files() {
        assert!(open(b"MOTI\x02\0\0\0 not a save").is_none());
        assert!(open(&[0u8; 64]).is_none());
        // A length field that decrypts to a huge number must not overflow or panic.
        let mut d = b"MOTI\x02\0\0\0".to_vec();
        d.extend(tail_encrypt(&0xFFFF_FFF8u32.to_le_bytes(), &IV[5]));
        d.extend([0u8; 32]);
        assert!(open(&d).is_none());
    }
}
