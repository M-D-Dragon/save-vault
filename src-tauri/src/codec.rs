//! Détection et (dé)codage des couches qui enveloppent souvent une sauvegarde :
//! gzip, zlib, base64 et LZString-base64 (RPG Maker .rpgsave / .rmmzsave).
//! `unwrap` retire les couches, `wrap` les remet dans l'ordre inverse à l'enregistrement.

use crate::error::{msg, AppError, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{
    read::{GzDecoder, ZlibDecoder},
    write::{GzEncoder, ZlibEncoder},
    Compression,
};
use std::io::{Read, Write};

const MAX_OUT: u64 = 100 * 1024 * 1024; // garde-fou contre les "bombes" de décompression

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Gzip,
    Zlib,
    Base64,
    LzBase64,
    UnityBinary,
    /// Préfixe « || » + Base64 (variante Unity PlayerPrefs / Yes, Your Grace)
    UnityPipes,
    Utf16Le,
    Utf16Be,
}

impl Layer {
    pub fn label(self) -> &'static str {
        match self {
            Layer::Gzip => "gzip",
            Layer::Zlib => "zlib",
            Layer::Base64 => "base64",
            Layer::LzBase64 => "lzstring",
            Layer::UnityBinary => "unity_binary",
            Layer::UnityPipes => "unity_pipes",
            Layer::Utf16Le => "utf16le",
            Layer::Utf16Be => "utf16be",
        }
    }

    pub fn parse_label(s: &str) -> Option<Layer> {
        match s {
            "gzip" => Some(Layer::Gzip),
            "zlib" => Some(Layer::Zlib),
            "base64" => Some(Layer::Base64),
            "lzstring" => Some(Layer::LzBase64),
            "unity_binary" => Some(Layer::UnityBinary),
            "unity_pipes" => Some(Layer::UnityPipes),
            "utf16le" => Some(Layer::Utf16Le),
            "utf16be" => Some(Layer::Utf16Be),
            _ => None,
        }
    }
}

/// Texte UTF-8 sans BOM, ou None si le contenu ressemble à du binaire.
pub fn text_of(b: &[u8]) -> Option<&str> {
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    let s = std::str::from_utf8(b).ok()?;
    if s.contains('\0') {
        None
    } else {
        Some(s)
    }
}

fn read_limited<R: Read>(r: R) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut limited = r.take(MAX_OUT + 1);
    limited.read_to_end(&mut out)?;
    if out.len() as u64 > MAX_OUT {
        return msg("Contenu décompressé trop volumineux.");
    }
    Ok(out)
}

fn is_b64_text(b: &[u8]) -> bool {
    b.len() >= 16
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=' | b'\r' | b'\n' | b' '))
}

fn b64_decode(t: &str) -> Option<Vec<u8>> {
    let clean: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    STANDARD.decode(clean.as_bytes()).ok()
}

/// On n'accepte une couche base64 que si ce qu'elle contient est reconnaissable.
fn plausible(dec: &[u8]) -> bool {
    // Gzip ou Zlib
    if dec.len() >= 2 && ((dec[0] == 0x1f && dec[1] == 0x8b) || (dec[0] == 0x78 && matches!(dec[1], 0x01 | 0x5e | 0x9c | 0xda))) {
        return true;
    }
    // .NET BinaryFormatter (NRBF - Unity)
    if dec.len() >= 9 && dec[0..9] == [0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF] {
        return true;
    }
    // Unreal Engine GVAS
    if dec.len() >= 4 && &dec[0..4] == b"GVAS" {
        return true;
    }
    // Flash SOL
    if dec.len() >= 10 && dec[0] == 0x00 && dec[1] == 0xBF && &dec[6..10] == b"TCSO" {
        return true;
    }
    // SQLite
    if dec.len() >= 16 && &dec[0..16] == b"SQLite format 3\0" {
        return true;
    }
    // JSON / INI / XML
    text_of(dec).map_or(false, |s| {
        let t = s.trim_start();
        t.starts_with('{') || t.starts_with('[') || t.starts_with('<')
    })
}

fn lz_decode(t: &str) -> Option<String> {
    let units = lz_str::decompress_from_base64(t)?;
    String::from_utf16(&units).ok()
}

fn is_likely_utf16_le_no_bom(bytes: &[u8]) -> bool {
    if bytes.len() < 8 || bytes.len() % 2 != 0 {
        return false;
    }
    let sample = &bytes[..bytes.len().min(256)];
    let mut ascii_null_pairs = 0;
    let chunks = sample.len() / 2;
    for chunk in sample.chunks_exact(2) {
        if chunk[1] == 0 && (chunk[0].is_ascii_graphic() || chunk[0] == b' ' || chunk[0] == b'\r' || chunk[0] == b'\n' || chunk[0] == b'\t') {
            ascii_null_pairs += 1;
        }
    }
    if chunks > 0 && ascii_null_pairs * 100 / chunks >= 80 {
        let u16s: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16(&u16s).is_ok();
    }
    false
}

pub fn unwrap(raw: &[u8]) -> Result<(Vec<Layer>, Vec<u8>)> {
    let mut layers = Vec::new();
    let mut cur = raw.to_vec();

    // Détection UTF-16 (BOM LE, BOM BE ou détection heuristique LE sans BOM)
    if cur.len() >= 2 && cur[0] == 0xFF && cur[1] == 0xFE {
        let u16s: Vec<u16> = cur[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        if let Ok(s) = String::from_utf16(&u16s) {
            layers.push(Layer::Utf16Le);
            cur = s.into_bytes();
        }
    } else if cur.len() >= 2 && cur[0] == 0xFE && cur[1] == 0xFF {
        let u16s: Vec<u16> = cur[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        if let Ok(s) = String::from_utf16(&u16s) {
            layers.push(Layer::Utf16Be);
            cur = s.into_bytes();
        }
    } else if is_likely_utf16_le_no_bom(&cur) {
        let u16s: Vec<u16> = cur
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        if let Ok(s) = String::from_utf16(&u16s) {
            layers.push(Layer::Utf16Le);
            cur = s.into_bytes();
        }
    }

    for _ in 0..4 {
        if cur.len() >= 2 && cur[0] == 0x1f && cur[1] == 0x8b {
            match read_limited(GzDecoder::new(&cur[..])) {
                Ok(out) => {
                    layers.push(Layer::Gzip);
                    cur = out;
                    continue;
                }
                Err(_) => break,
            }
        }
        if cur.len() >= 2 && cur[0] == 0x78 && matches!(cur[1], 0x01 | 0x5e | 0x9c | 0xda) {
            if let Ok(out) = read_limited(ZlibDecoder::new(&cur[..])) {
                layers.push(Layer::Zlib);
                cur = out;
                continue;
            }
        }
        let Some(text) = text_of(&cur) else { break };
        let t = text.trim();
        if t.starts_with('{') || t.starts_with('[') || t.starts_with('<') {
            break; // déjà du JSON / INI / XML lisible
        }

        // Cas Unity : préfixe "Binary" suivi de Base64 (ex. Yes, Your Grace)
        if let Some(b64_candidate) = t.strip_prefix("Binary") {
            let b64_clean = b64_candidate.trim();
            if is_b64_text(b64_clean.as_bytes()) {
                if let Some(dec) = b64_decode(b64_clean) {
                    if plausible(&dec) {
                        layers.push(Layer::UnityBinary);
                        cur = dec;
                        continue;
                    }
                }
            }
        }

        // Cas Unity : préfixe "||" suivi de Base64 (variante Yes, Your Grace, PlayerPrefs)
        if let Some(b64_candidate) = t.strip_prefix("||") {
            let b64_clean = b64_candidate.trim();
            if is_b64_text(b64_clean.as_bytes()) {
                if let Some(dec) = b64_decode(b64_clean) {
                    if plausible(&dec) {
                        layers.push(Layer::UnityPipes);
                        cur = dec;
                        continue;
                    }
                }
            }
        }

        if is_b64_text(t.as_bytes()) {
            if let Some(dec) = b64_decode(t) {
                if plausible(&dec) {
                    layers.push(Layer::Base64);
                    cur = dec;
                    continue;
                }
            }
            if let Some(s) = lz_decode(t) {
                let st = s.trim_start();
                if st.starts_with('{') || st.starts_with('[') {
                    layers.push(Layer::LzBase64);
                    cur = s.into_bytes();
                    continue;
                }
            }
        }
        break;
    }
    Ok((layers, cur))
}

pub fn wrap(layers: &[Layer], inner: Vec<u8>) -> Result<Vec<u8>> {
    let mut cur = inner;
    for layer in layers.iter().rev() {
        cur = match layer {
            Layer::Gzip => {
                let mut enc = GzEncoder::new(Vec::new(), Compression::default());
                enc.write_all(&cur)?;
                enc.finish()?
            }
            Layer::Zlib => {
                let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
                enc.write_all(&cur)?;
                enc.finish()?
            }
            Layer::Base64 => STANDARD.encode(&cur).into_bytes(),
            Layer::UnityBinary => {
                let b64 = STANDARD.encode(&cur);
                let mut res = b"Binary".to_vec();
                res.extend_from_slice(b64.as_bytes());
                res
            }
            Layer::UnityPipes => {
                let b64 = STANDARD.encode(&cur);
                let mut res = b"||".to_vec();
                res.extend_from_slice(b64.as_bytes());
                res
            }
            Layer::LzBase64 => {
                let s = String::from_utf8(cur)
                    .map_err(|_| AppError::Msg("Contenu LZString invalide.".into()))?;
                lz_str::compress_to_base64(&s).into_bytes()
            }
            Layer::Utf16Le => {
                let s = String::from_utf8(cur)
                    .map_err(|_| AppError::Msg("Contenu UTF-16 invalide.".into()))?;
                let mut res = vec![0xFF, 0xFE];
                for unit in s.encode_utf16() {
                    res.extend_from_slice(&unit.to_le_bytes());
                }
                res
            }
            Layer::Utf16Be => {
                let s = String::from_utf8(cur)
                    .map_err(|_| AppError::Msg("Contenu UTF-16 invalide.".into()))?;
                let mut res = vec![0xFE, 0xFF];
                for unit in s.encode_utf16() {
                    res.extend_from_slice(&unit.to_be_bytes());
                }
                res
            }
        };
    }
    Ok(cur)
}
