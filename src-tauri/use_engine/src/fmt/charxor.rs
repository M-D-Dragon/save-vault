//! JSON whose every character is XORed with 0x81 (The Messenger's `SaveGame.txt`): the file is
//! UTF-8 text, and each character's code point is the JSON character's code point XOR 0x81.

const KEY: u32 = 0x81;

fn xor(text: &str) -> Option<String> {
    text.chars().map(|c| char::from_u32(c as u32 ^ KEY)).collect()
}

/// The decoded JSON text and the line break bytes the file ends in, kept as they are (a plain
/// "\n", or "\r\n" in a Windows save: line breaks are not XORed), when the file is such a save.
pub fn open(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    // `{` XOR 0x81 is U+00FA, UTF-8 C3 BA.
    if !data.starts_with(&[0xC3, 0xBA]) {
        return None;
    }
    let mut end = data.len();
    loop {
        if data[..end].ends_with(b"\n") || data[..end].ends_with(b"\r") {
            end -= 1;
        } else {
            break;
        }
    }
    let plain = xor(std::str::from_utf8(&data[..end]).ok()?)?;
    serde_json::from_str::<serde_json::Value>(&plain).ok()?;
    Some((plain.into_bytes(), data[end..].to_vec()))
}

pub fn pack(json: &[u8], tail: &[u8]) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(json).map_err(|e| e.to_string())?;
    let mut out = xor(text).map(String::into_bytes).ok_or_else(|| "a character can't be written back".to_string())?;
    out.extend_from_slice(tail);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let json = "{\"a\": [1, 2], \"b\": \"é\"}".as_bytes();
        let packed = pack(json, b"\n").unwrap();
        assert_eq!(open(&packed).unwrap(), (json.to_vec(), b"\n".to_vec()));
        assert!(open(json).is_none());
        // Windows saves end in "\r\n".
        let packed = pack(json, b"\r\n").unwrap();
        assert_eq!(open(&packed).unwrap(), (json.to_vec(), b"\r\n".to_vec()));
    }
}
