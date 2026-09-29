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
}

impl Layer {
    pub fn label(self) -> &'static str {
        match self {
            Layer::Gzip => "gzip",
            Layer::Zlib => "zlib",
            Layer::Base64 => "base64",
            Layer::LzBase64 => "lzstring",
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
    if dec.len() >= 2 && ((dec[0] == 0x1f && dec[1] == 0x8b) || (dec[0] == 0x78 && matches!(dec[1], 0x01 | 0x5e | 0x9c | 0xda))) {
        return true;
    }
    text_of(dec).map_or(false, |s| {
        let t = s.trim_start();
        t.starts_with('{') || t.starts_with('[') || t.starts_with('<')
    })
}

fn lz_decode(t: &str) -> Option<String> {
    let units = lz_str::decompress_from_base64(t)?;
    String::from_utf16(&units).ok()
}

pub fn unwrap(raw: &[u8]) -> Result<(Vec<Layer>, Vec<u8>)> {
    let mut layers = Vec::new();
    let mut cur = raw.to_vec();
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
            Layer::LzBase64 => {
                let s = String::from_utf8(cur)
                    .map_err(|_| AppError::Msg("Contenu LZString invalide.".into()))?;
                lz_str::compress_to_base64(&s).into_bytes()
            }
        };
    }
    Ok(cur)
}
