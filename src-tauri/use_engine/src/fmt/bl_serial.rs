//! Borderlands item serials, shared by Borderlands 2 and Borderlands 3.
//!
//! A serial is a header byte, a 32-bit seed (big-endian), then the rest "encrypted" with
//! that seed: rotated by `seed & 31` bytes and XORed with a running multiply-mod sequence.
//! The first two bytes of the decrypted part are a check: CRC-32 of the header, 0xFFFF in
//! place of the check and the rest, folded to 16 bits. A seed of 0 means no encryption,
//! which is how gear codes ("BL2(…)", "BL3(…)") are usually shared. The data after the
//! check is a stream of bit fields, least significant bit first.
//!
//! Method from Gibbed's Borderlands 2 tools (zlib) and apocalyptech's bl3-cli-saveedit (zlib).

use base64::Engine;

fn xor(seed: i32, data: &mut [u8]) {
    let mut x = (seed >> 5) as u32 as u64;
    for b in data.iter_mut() {
        x = (x * 0x10A8_60C1) % 0xFFFF_FFFB;
        *b ^= x as u8;
    }
}

/// The seed a serial was written with.
pub fn seed(s: &[u8]) -> Option<i32> {
    Some(i32::from_be_bytes(s.get(1..5)?.try_into().ok()?))
}

/// The serial with its body decrypted (same length; bytes 5 and 6 are the stored check).
pub fn decrypt(s: &[u8]) -> Option<Vec<u8>> {
    let seed = seed(s)?;
    if s.len() < 8 {
        return None;
    }
    let mut out = s.to_vec();
    let body = &mut out[5..];
    if seed != 0 {
        xor(seed, body);
        let r = (seed as u32 & 31) as usize % body.len();
        body.rotate_right(r);
    }
    Some(out)
}

/// Encrypt a decrypted serial with the seed in its bytes 1 to 4.
pub fn encrypt(plain: &[u8]) -> Vec<u8> {
    let seed = seed(plain).unwrap_or(0);
    let mut out = plain.to_vec();
    if seed != 0 && out.len() > 5 {
        let body = &mut out[5..];
        let r = (seed as u32 & 31) as usize % body.len();
        body.rotate_left(r);
        xor(seed, body);
    }
    out
}

/// The 16-bit check of a decrypted serial. Borderlands 2 pads the data to 40 bytes with
/// 0xFF before the CRC (`pad`); Borderlands 3 doesn't.
pub fn check(plain: &[u8], pad: bool) -> u16 {
    let mut b = plain.to_vec();
    if b.len() >= 7 {
        b[5] = 0xFF;
        b[6] = 0xFF;
    }
    if pad && b.len() < 40 {
        b.resize(40, 0xFF);
    }
    let mut h = flate2::Crc::new();
    h.update(&b);
    let c = h.sum();
    ((c >> 16) ^ (c & 0xFFFF)) as u16
}

pub fn check_ok(plain: &[u8], pad: bool) -> bool {
    plain.len() >= 7 && u16::from_be_bytes([plain[5], plain[6]]) == check(plain, pad)
}

/// Write the check into a decrypted serial.
pub fn seal(plain: &mut [u8], pad: bool) {
    let c = check(plain, pad);
    plain[5..7].copy_from_slice(&c.to_be_bytes());
}

/// Read `n` bits at bit `at` of `data`, least significant first. `None` past the end.
pub fn bits(data: &[u8], at: usize, n: usize) -> Option<u64> {
    if at + n > data.len() * 8 {
        return None;
    }
    Some((0..n).fold(0u64, |v, k| v | (u64::from((data[(at + k) / 8] >> ((at + k) % 8)) & 1) << k)))
}

pub fn set_bits(data: &mut [u8], at: usize, n: usize, v: u64) {
    for k in 0..n {
        let i = at + k;
        if v >> k & 1 == 1 {
            data[i / 8] |= 1 << (i % 8);
        } else {
            data[i / 8] &= !(1 << (i % 8));
        }
    }
}

/// A gear code: `PREFIX(base64)`.
pub fn code(prefix: &str, serial: &[u8]) -> String {
    format!("{prefix}({})", base64::engine::general_purpose::STANDARD.encode(serial))
}

/// Every `PREFIX(…)` code in a piece of text (spaces and line breaks inside are ignored),
/// decoded. A code that isn't valid base64 is an error.
pub fn parse_codes(prefix: &str, text: &str) -> Result<Vec<Vec<u8>>, String> {
    let flat: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = flat.to_ascii_lowercase();
    let open = format!("{}(", prefix.to_ascii_lowercase());
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = lower[from..].find(&open) {
        let start = from + i + open.len();
        let Some(len) = flat[start..].find(')') else { return Err(format!("a {prefix}( code isn't closed")) };
        let body = &flat[start..start + len];
        let bytes = base64::engine::general_purpose::STANDARD.decode(body).map_err(|_| format!("{prefix}({body}) isn't a valid code"))?;
        out.push(bytes);
        from = start + len + 1;
    }
    Ok(out)
}

/// A new seed for an added item, from its bytes and position (repeatable, so saving twice
/// writes the same file).
pub fn new_seed(serial: &[u8], n: usize) -> i32 {
    let mut h = flate2::Crc::new();
    h.update(serial);
    h.update(&(n as u64).to_le_bytes());
    let s = h.sum() as i32;
    if s == 0 {
        1
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encryption_round_trip() {
        let mut plain = vec![7u8, 0x12, 0x34, 0x56, 0x78, 0, 0];
        plain.extend((0..25u8).map(|i| i.wrapping_mul(37)));
        seal(&mut plain, true);
        let enc = encrypt(&plain);
        assert_ne!(enc, plain);
        assert_eq!(decrypt(&enc).unwrap(), plain);
        assert!(check_ok(&plain, true));
        let mut zero = plain.clone();
        zero[1..5].fill(0);
        assert_eq!(encrypt(&zero), zero, "seed 0: not encrypted");
    }

    #[test]
    fn bit_fields() {
        let mut d = vec![0u8; 4];
        set_bits(&mut d, 5, 7, 0x55);
        assert_eq!(bits(&d, 5, 7), Some(0x55));
        assert_eq!(bits(&d, 0, 5), Some(0));
        assert_eq!(bits(&d, 30, 7), None);
    }

    #[test]
    fn codes() {
        let c = code("BL2", &[1, 2, 3, 250]);
        assert_eq!(c, "BL2(AQID+g==)");
        assert_eq!(parse_codes("BL2", &format!("junk {c}\n bl2( AQID\n+g== )")).unwrap(), vec![vec![1, 2, 3, 250]; 2]);
        assert!(parse_codes("BL2", "BL2(!!)").is_err());
        assert!(parse_codes("BL2", "BL3(AQID)").unwrap().is_empty());
    }
}
