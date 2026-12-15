//! Utilitaires communs aux décodeurs et déchiffreurs de sauvegardes (CRC, hash, SteamID, JSON, PNG, compression).

use flate2::{
    bufread::{DeflateDecoder, GzDecoder, ZlibDecoder},
    write::{DeflateEncoder, GzEncoder, ZlibEncoder},
    Compression,
};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;

pub const STEAM_BASE: u64 = 76_561_197_960_265_728;
pub const MAX_UNPACK: u64 = 256 * 1024 * 1024;

pub fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

pub fn pointer_escape(s: &str) -> String {
    if s.contains('~') || s.contains('/') {
        s.replace('~', "~0").replace('/', "~1")
    } else {
        s.to_string()
    }
}

pub fn xor_key(data: &[u8], key: &[u8]) -> Vec<u8> {
    if key.is_empty() {
        return data.to_vec();
    }
    data.iter().zip(key.iter().cycle()).map(|(b, k)| b ^ k).collect()
}

pub fn crc32(d: &[u8]) -> u32 {
    let mut h = flate2::Crc::new();
    h.update(d);
    h.sum()
}

/// CRC-32/BZIP2 (polynôme normal 0x04C11DB7, sans inversion finale inversée ni réflexion d'octets).
pub fn crc32_bzip2(d: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in d {
        c ^= u32::from(b) << 24;
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 {
                (c << 1) ^ 0x04C1_1DB7
            } else {
                c << 1
            };
        }
    }
    !c
}

/// CRC-32C (Castagnoli).
pub fn crc32c(d: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in d {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0x82F6_3B78
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Adler-32 avec sommes initiales à 0 (Anvil / Ubisoft).
pub fn adler0(d: &[u8]) -> u32 {
    let (mut a, mut b) = (0u32, 0u32);
    for chunk in d.chunks(5000) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Adler-32 standard (somme initiale a=1, b=0).
pub fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in d.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// MurmurHash3_x86_32.
pub fn murmur3(data: &[u8], seed: u32) -> u32 {
    const C1: u32 = 0xCC9E_2D51;
    const C2: u32 = 0x1B87_3593;
    let mut h = seed;
    let mut chunks = data.chunks_exact(4);
    for c in &mut chunks {
        let k = u32::from_le_bytes(c.try_into().unwrap())
            .wrapping_mul(C1)
            .rotate_left(15)
            .wrapping_mul(C2);
        h = (h ^ k).rotate_left(13).wrapping_mul(5).wrapping_add(0xE654_6B64);
    }
    let tail = chunks.remainder();
    if !tail.is_empty() {
        let mut k = 0u32;
        for (i, &b) in tail.iter().enumerate() {
            k |= (b as u32) << (8 * i);
        }
        h ^= k.wrapping_mul(C1).rotate_left(15).wrapping_mul(C2);
    }
    h ^= data.len() as u32;
    h ^= h >> 16;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^ (h >> 16)
}

pub fn is_printable(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
}

pub fn parse_json(s: &str) -> Option<Value> {
    if !(s.starts_with('{') || s.starts_with('[')) {
        return None;
    }
    serde_json::from_str(s).ok()
}

pub fn looks_json(d: &[u8]) -> bool {
    let d = d.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(d);
    let t = d
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| &d[i..])
        .unwrap_or(&[]);
    (t.starts_with(b"{") || t.starts_with(b"[")) && std::str::from_utf8(d).is_ok()
}

pub fn json_ruled_out_by_start(head: &[u8]) -> bool {
    let text = match std::str::from_utf8(head) {
        Ok(t) => t,
        Err(e) if e.error_len().is_some() => return true,
        Err(e) => std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or_default(),
    };
    match text.chars().find(|c| !c.is_whitespace()) {
        Some('{' | '[') | None => false,
        Some(_) => true,
    }
}

pub fn not_json_start(data: &[u8]) -> bool {
    json_ruled_out_by_start(&data[..data.len().min(256)])
        || data
            .iter()
            .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
}

pub fn looks_zlib(d: &[u8]) -> bool {
    d.len() >= 2
        && d[0] & 0x0F == 8
        && d[0] >> 4 <= 7
        && (u16::from(d[0]) * 256 + u16::from(d[1])) % 31 == 0
}

pub fn is_recognisable(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0x1F, 0x8B]) || looks_zlib(bytes) || bytes.starts_with(b"GVAS") {
        return true;
    }
    if bytes.len() >= 9 && bytes.starts_with(&[0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF]) {
        return true;
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => parse_json(s.trim()).is_some() || (s.len() >= 4 && is_printable(s)),
        Err(_) => false,
    }
}

pub fn gunzip_exact(d: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut dec = GzDecoder::new(d);
    (&mut dec).take(MAX_UNPACK).read_to_end(&mut out).ok()?;
    if (out.len() as u64) < MAX_UNPACK && !dec.into_inner().is_empty() {
        return None;
    }
    Some(out)
}

pub fn gunzip_strict(d: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut dec = GzDecoder::new(d);
    dec.read_to_end(&mut out)?;
    if !dec.into_inner().is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "données résiduelles après flux gzip",
        ));
    }
    Ok(out)
}

pub fn inflate_with_rest(d: &[u8]) -> std::io::Result<(Vec<u8>, &[u8])> {
    let mut out = Vec::new();
    let mut dec = ZlibDecoder::new(d);
    dec.read_to_end(&mut out)?;
    Ok((out, dec.into_inner()))
}

pub fn inflate_strict(d: &[u8]) -> std::io::Result<Vec<u8>> {
    match inflate_with_rest(d)? {
        (out, []) => Ok(out),
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "données résiduelles après flux zlib",
        )),
    }
}

pub fn inflate_raw_strict(d: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut dec = DeflateDecoder::new(d);
    dec.read_to_end(&mut out)?;
    if !dec.into_inner().is_empty() || out.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "données résiduelles après flux deflate",
        ));
    }
    Ok(out)
}

pub fn gzip_pack(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut e = GzEncoder::new(Vec::new(), Compression::default());
    e.write_all(d).map_err(|e| e.to_string())?;
    e.finish().map_err(|e| e.to_string())
}

pub fn zlib_pack(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(d).map_err(|e| e.to_string())?;
    e.finish().map_err(|e| e.to_string())
}

pub fn deflate_pack(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
    e.write_all(d).map_err(|e| e.to_string())?;
    e.finish().map_err(|e| e.to_string())
}

pub fn png_find(png: &[u8], kinds: &[[u8; 4]]) -> Option<([u8; 4], Vec<u8>)> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut i = 8;
    while i + 12 <= png.len() {
        let len = u32::from_be_bytes(png[i..i + 4].try_into().ok()?) as usize;
        let kind: [u8; 4] = png[i + 4..i + 8].try_into().ok()?;
        let data = png.get(i + 8..i + 8 + len)?;
        if kinds.contains(&kind) {
            return Some((kind, data.to_vec()));
        }
        i += 12 + len;
    }
    None
}

pub fn png_replace(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Result<Vec<u8>, String> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("fichier PNG invalide".into());
    }
    let mut out = png[..8].to_vec();
    let mut i = 8;
    let mut done = false;
    while i + 12 <= png.len() {
        let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
        let end = i + 12 + len;
        if end > png.len() {
            return Err("PNG endommagé".into());
        }
        if &png[i + 4..i + 8] == kind && !done {
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&crc.sum().to_be_bytes());
            done = true;
        } else {
            out.extend_from_slice(&png[i..end]);
        }
        i = end;
    }
    out.extend_from_slice(&png[i..]);
    done.then_some(out)
        .ok_or_else(|| "bloc PNG introuvable".into())
}

/// Comptes Steam candidats (numéro de compte 32 bits ou SteamID64) :
/// d'abord le chemin (`userdata\<id>\`), puis ceux détectés sur ce PC, puis le mot de passe fourni.
pub fn steam_accounts_for(path: Option<&Path>, password: Option<&str>) -> Vec<u64> {
    let mut out = Vec::new();
    let mut push = |n: u64| {
        if !out.contains(&n) {
            out.push(n);
        }
    };
    if let Some(pw) = password.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(id) = pw.parse::<u64>() {
            if id > u32::MAX as u64 {
                push(id);
                push(id & 0xFFFF_FFFF);
            } else {
                push(id);
                push(STEAM_BASE + id);
            }
        }
    }
    if let Some(p) = path {
        let comps: Vec<String> = p
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        for w in comps.windows(2) {
            if w[0] == "userdata" {
                if let Ok(n) = w[1].parse::<u64>() {
                    push(n);
                }
            }
        }
        for c in &comps {
            if c.len() == 17 && c.starts_with("7656119") {
                if let Ok(id64) = c.parse::<u64>() {
                    push(id64);
                    push(id64 & 0xFFFF_FFFF);
                }
            }
        }
    }
    for dir in crate::games::steam_userdata_dirs() {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if let Ok(n) = e.file_name().to_string_lossy().parse::<u64>() {
                    push(n);
                }
            }
        }
    }
    out
}

pub fn steam_id64(account: u64) -> u64 {
    if account > u32::MAX as u64 {
        account
    } else {
        STEAM_BASE + account
    }
}
