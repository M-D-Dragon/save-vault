//! Détection et (dé)codage des couches qui enveloppent souvent une sauvegarde :
//! gzip, zlib, base64, LZString-base64 (RPG Maker), préfixes Unity, UTF-16, BOM UTF-8, Palworld (PlZ, PlM).
//! `unwrap` retire les couches, `wrap` les remet dans l'ordre inverse à l'enregistrement.
//!
//! Règle : une couche doit être **remise à l'identique**. Chaque variante garde donc ce qu'il faut
//! pour ça (BOM présent ou non, alphabet / remplissage / retours à la ligne du base64, niveau zlib…) :
//! un jeu qui relit son fichier est souvent très pointilleux sur ces détails.

use crate::error::{msg, AppError, Result};
use base64::{
    alphabet,
    engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig},
    Engine,
};
use flate2::{
    read::{DeflateDecoder, GzDecoder, ZlibDecoder},
    write::{DeflateEncoder, GzEncoder, ZlibEncoder},
    Compression,
};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

const MAX_OUT: u64 = 100 * 1024 * 1024; // garde-fou contre les « bombes » de décompression
const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// Présentation d'un texte base64, pour le réécrire comme il était.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct B64Style {
    pub url_safe: bool,
    pub pad: bool,
    /// Largeur des lignes (0 = une seule ligne).
    pub wrap: u16,
    pub crlf: bool,
    pub trailing_newline: bool,
}

impl Default for B64Style {
    fn default() -> Self {
        B64Style { url_safe: false, pad: true, wrap: 0, crlf: false, trailing_newline: false }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Layer {
    Gzip,
    /// Zlib ; l'octet est le second octet de l'en-tête (il indique le niveau de compression).
    Zlib(u8),
    /// Zstandard (`28 B5 2F FD`, très utilisé par UE5 et jeux récents).
    Zstd,
    /// LZ4 Frame (`04 22 4D 18`).
    Lz4Frame,
    Deflate,
    Base64(B64Style),
    /// Chaîne hexadécimale pure enveloppant un format structuré ou compressé.
    Hex { uppercase: bool },
    FalloutShelter,
    HollowKnight,
    HollowKnightAes,
    KoeiAot2(u16),
    GuiguCache,
    LzBase64,
    UrlEncoded,
    UnityBinary,
    /// Préfixe « || » + Base64 (variante Unity PlayerPrefs / Yes, Your Grace)
    UnityPipes,
    Utf16Le { bom: bool },
    Utf16Be,
    Utf8Bom,
    /// Palworld : en-tête de 12 octets + zlib simple (0x31) ou double (0x32).
    PalSav(u8),
    /// Palworld récent (« PlM ») : compression Oodle. On sait la lire mais pas la produire : à l'écriture,
    /// le fichier est enregistré au format « PlZ » (zlib), que le jeu relit.
    PalOodle,
    /// Conteneur `[taille_décompressée u32 LE][flux zlib]` (Switch / Unreal / jeux portés).
    Len32Zlib(u8),
    /// Conteneur `[taille_décompressée u32 BE][flux zlib]` (consoles / Unity).
    Len32BeZlib(u8),
    /// Tampon texte de taille fixe rempli de zéros en fin de fichier (ex. Outer Wilds `.owsave` 128 Ko).
    NullPad(usize),
    /// Patch console Apollo (PS3 / PS4 / PSP / PSVita).
    Apollo {
        id: String,
        file: String,
        var: Option<String>,
        original: Arc<Vec<u8>>,
    },
    /// Couche de déchiffrement / conteneur spécifique issue de `decoders/`.
    Game(Arc<crate::decoders::GameLayer>),
}

impl Layer {
    /// Nom de la couche. Les détails de présentation (base64, zlib, Palworld) sont ajoutés après « : »
    /// pour que le front puisse les rendre tels quels à `encode_save_code`.
    pub fn label(&self) -> String {
        match self {
            Layer::Gzip => "gzip".into(),
            Layer::Zlib(h) if *h == 0x9c => "zlib".into(),
            Layer::Zlib(h) => format!("zlib:{h:02x}"),
            Layer::Zstd => "zstd".into(),
            Layer::Lz4Frame => "lz4".into(),
            Layer::Deflate => "deflate".into(),
            Layer::Hex { uppercase: true } => "hex:upper".into(),
            Layer::Hex { uppercase: false } => "hex".into(),
            Layer::Base64(st) if *st == B64Style::default() => "base64".into(),
            Layer::Base64(st) => {
                let mut f = Vec::new();
                if st.url_safe {
                    f.push("url".to_string());
                }
                if !st.pad {
                    f.push("nopad".into());
                }
                if st.wrap > 0 {
                    f.push(format!("wrap{}", st.wrap));
                }
                if st.crlf {
                    f.push("crlf".into());
                }
                if st.trailing_newline {
                    f.push("nl".into());
                }
                format!("base64:{}", f.join(","))
            }
            Layer::FalloutShelter => "fallout_shelter".into(),
            Layer::HollowKnight => "hollow_knight".into(),
            Layer::HollowKnightAes => "hollow_knight_aes".into(),
            Layer::KoeiAot2(seed) => format!("koei_aot2:{seed:04x}"),
            Layer::GuiguCache => "guigu_cache".into(),
            Layer::LzBase64 => "lzstring".into(),
            Layer::UrlEncoded => "url".into(),
            Layer::UnityBinary => "unity_binary".into(),
            Layer::UnityPipes => "unity_pipes".into(),
            Layer::Utf16Le { bom: true } => "utf16le".into(),
            Layer::Utf16Le { bom: false } => "utf16le_nobom".into(),
            Layer::Utf16Be => "utf16be".into(),
            Layer::Utf8Bom => "utf8bom".into(),
            Layer::PalSav(k) => format!("palworld:{k:02x}"),
            Layer::PalOodle => "palworld_oodle".into(),
            Layer::Len32Zlib(h) if *h == 0x9c => "len32_zlib".into(),
            Layer::Len32Zlib(h) => format!("len32_zlib:{h:02x}"),
            Layer::Len32BeZlib(h) if *h == 0x9c => "len32_be_zlib".into(),
            Layer::Len32BeZlib(h) => format!("len32_be_zlib:{h:02x}"),
            Layer::NullPad(n) => format!("nullpad:{n}"),
            Layer::Apollo { id, .. } => format!("apollo:{id}"),
            Layer::Game(g) => g.label(),
        }
    }

    pub fn parse_label(s: &str) -> Option<Layer> {
        let (name, arg) = s.split_once(':').unwrap_or((s, ""));
        match name {
            "gzip" => Some(Layer::Gzip),
            "zlib" => Some(Layer::Zlib(u8::from_str_radix(arg, 16).unwrap_or(0x9c))),
            "zstd" => Some(Layer::Zstd),
            "lz4" => Some(Layer::Lz4Frame),
            "deflate" => Some(Layer::Deflate),
            "hex" => Some(Layer::Hex { uppercase: arg == "upper" }),
            "url" => Some(Layer::UrlEncoded),
            "fallout_shelter" => Some(Layer::FalloutShelter),
            "hollow_knight" => Some(Layer::HollowKnight),
            "hollow_knight_aes" => Some(Layer::HollowKnightAes),
            "koei_aot2" => u16::from_str_radix(arg, 16).ok().map(Layer::KoeiAot2),
            "guigu_cache" => Some(Layer::GuiguCache),
            "base64" => {
                let mut st = B64Style::default();
                for f in arg.split(',').filter(|f| !f.is_empty()) {
                    match f {
                        "url" => st.url_safe = true,
                        "nopad" => st.pad = false,
                        "crlf" => st.crlf = true,
                        "nl" => st.trailing_newline = true,
                        w => st.wrap = w.strip_prefix("wrap").and_then(|n| n.parse().ok()).unwrap_or(0),
                    }
                }
                Some(Layer::Base64(st))
            }
            "lzstring" => Some(Layer::LzBase64),
            "unity_binary" => Some(Layer::UnityBinary),
            "unity_pipes" => Some(Layer::UnityPipes),
            "utf16le" => Some(Layer::Utf16Le { bom: true }),
            "utf16le_nobom" => Some(Layer::Utf16Le { bom: false }),
            "utf16be" => Some(Layer::Utf16Be),
            "utf8bom" => Some(Layer::Utf8Bom),
            "palworld" => Some(Layer::PalSav(if arg == "32" { 0x32 } else { 0x31 })),
            "palworld_oodle" => Some(Layer::PalOodle),
            "len32_zlib" => Some(Layer::Len32Zlib(u8::from_str_radix(arg, 16).unwrap_or(0x9c))),
            "len32_be_zlib" => Some(Layer::Len32BeZlib(u8::from_str_radix(arg, 16).unwrap_or(0x9c))),
            "nullpad" => arg.parse().ok().map(Layer::NullPad),
            _ => None,
        }
    }
}

/// Texte UTF-8 (BOM ignoré), ou None si le contenu ressemble à du binaire.
pub fn text_of(b: &[u8]) -> Option<&str> {
    let b = b.strip_prefix(&BOM).unwrap_or(b);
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

// ---------- base64 ----------

fn is_b64_text(b: &[u8]) -> bool {
    b.len() >= 12
        && b.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'-' | b'_' | b'=' | b'\r' | b'\n' | b' ' | b'\t'))
}

fn b64_engine(url_safe: bool, pad: bool) -> GeneralPurpose {
    let cfg = GeneralPurposeConfig::new().with_encode_padding(pad).with_decode_padding_mode(DecodePaddingMode::Indifferent);
    GeneralPurpose::new(if url_safe { &alphabet::URL_SAFE } else { &alphabet::STANDARD }, cfg)
}

/// Décode un texte base64 (alphabet, remplissage et retours à la ligne quelconques) et en note la présentation.
fn b64_decode(text: &str) -> Option<(Vec<u8>, B64Style)> {
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let trailing_newline = trimmed.len() != text.len();
    let first_line = trimmed.lines().next().unwrap_or("").trim_end();
    let multi = trimmed.lines().count() > 1;
    let clean: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    let url_safe = clean.contains('-') || clean.contains('_');
    if url_safe && (clean.contains('+') || clean.contains('/')) {
        return None;
    }
    let pad = clean.ends_with('=');
    let missing_pad = match clean.len() % 4 {
        2 => "==",
        3 => "=",
        _ => "",
    };
    let clean_padded = if !missing_pad.is_empty() {
        format!("{clean}{missing_pad}")
    } else {
        clean
    };
    let dec = b64_engine(url_safe, pad).decode(clean_padded.as_bytes()).ok()?;
    let style = B64Style {
        url_safe,
        pad,
        wrap: if multi { first_line.len().min(u16::MAX as usize) as u16 } else { 0 },
        crlf: multi && trimmed.contains("\r\n"),
        trailing_newline,
    };
    Some((dec, style))
}

fn b64_encode(bytes: &[u8], st: B64Style) -> Vec<u8> {
    let s = b64_engine(st.url_safe, st.pad).encode(bytes);
    let nl = if st.crlf { "\r\n" } else { "\n" };
    let mut out = if st.wrap > 0 {
        s.as_bytes().chunks(st.wrap as usize).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(nl)
    } else {
        s
    };
    if st.trailing_newline {
        out.push_str(nl);
    }
    out.into_bytes()
}

/// On n'accepte une couche base64 que si ce qu'elle contient est reconnaissable.
fn plausible(dec: &[u8]) -> bool {
    let has = |p: &[u8]| dec.len() >= p.len() && &dec[..p.len()] == p;
    // Gzip, zlib, zstd, lz4
    if has(&[0x1f, 0x8b])
        || has(&[0x28, 0xB5, 0x2F, 0xFD])
        || has(&[0x04, 0x22, 0x4D, 0x18])
        || (dec.len() >= 2 && dec[0] == 0x78 && matches!(dec[1], 0x01 | 0x5e | 0x9c | 0xda))
    {
        return true;
    }
    // .NET BinaryFormatter, GVAS, Insomniac DAT1, Bethesda, FromSoftware BND4, REDengine, Minecraft NBT, MessagePack, Ruby Marshal, pickle, SQLite
    if crate::nrbf::is_nrbf(dec)
        || has(b"GVAS")
        || crate::dat1::is_dat1(dec)
        || crate::bethesda::is_bethesda(dec)
        || crate::bnd4::is_bnd4(dec)
        || crate::redengine::is_redengine(dec)
        || crate::nbt::is_nbt(dec)
        || crate::msgpack::is_msgpack(dec)
        || has(&[0x04, 0x08])
        || has(b"SQLite format 3\0")
    {
        return true;
    }
    if dec.len() >= 2 && dec[0] == 0x80 && (2..=5).contains(&dec[1]) {
        return true;
    }
    // Flash SOL
    if dec.len() >= 10 && dec[0] == 0x00 && dec[1] == 0xBF && &dec[6..10] == b"TCSO" {
        return true;
    }
    // JSON / XML
    text_of(dec).map_or(false, |s| {
        let t = s.trim_start();
        t.starts_with('{') || t.starts_with('[') || t.starts_with('<')
    })
}

fn decode_hex_str(t: &str) -> Option<(Vec<u8>, bool)> {
    let clean: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() < 16 || clean.len() % 2 != 0 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        out.push(u8::from_str_radix(&clean[i..i + 2], 16).ok()?);
    }
    let uppercase = clean.chars().any(|c| matches!(c, 'A'..='F'));
    Some((out, uppercase))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Décode du texte percent-encodé (%XX). Exige au moins 2 séquences valides et aucune invalide
/// pour éviter de décoder du texte ordinaire contenant « % ».
fn url_decode_bytes(text: &str) -> Option<Vec<u8>> {
    let raw = text.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    let mut pct_count = 0usize;
    while i < raw.len() {
        if raw[i] == b'%' {
            if i + 2 >= raw.len() {
                return None;
            }
            let hi = hex_val(raw[i + 1])?;
            let lo = hex_val(raw[i + 2])?;
            out.push((hi << 4) | lo);
            pct_count += 1;
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    (pct_count >= 2).then_some(out)
}

fn url_encode_bytes(raw: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(raw.len() * 2);
    for &b in raw {
        if matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~') {
            out.push(b);
        } else {
            out.push(b'%');
            out.push(HEX[(b >> 4) as usize]);
            out.push(HEX[(b & 0x0F) as usize]);
        }
    }
    out
}

// ---------- LZString ----------

/// Même sortie que `LZString.compressToBase64` (JS). La crate `lz-str` ajoute un « = » de trop :
/// on garde son contenu et on refait le remplissage comme lz-string (longueur multiple de 4).
fn lz_encode(s: &str) -> String {
    let mut out = lz_str::compress_to_base64(s).trim_end_matches('=').to_string();
    out.push_str(match out.len() % 4 {
        1 => "===",
        2 => "==",
        3 => "=",
        _ => "",
    });
    out
}

fn lz_decode(t: &str) -> Option<String> {
    let units = lz_str::decompress_from_base64(t)?;
    String::from_utf16(&units).ok()
}

// ---------- UTF-16 ----------

fn is_likely_utf16_le_no_bom(bytes: &[u8]) -> bool {
    if bytes.len() < 8 || bytes.len() % 2 != 0 {
        return false;
    }
    let sample = &bytes[..bytes.len().min(256)];
    let chunks = sample.len() / 2;
    let ascii_null_pairs = sample
        .chunks_exact(2)
        .filter(|c| c[1] == 0 && (c[0].is_ascii_graphic() || matches!(c[0], b' ' | b'\r' | b'\n' | b'\t')))
        .count();
    if chunks > 0 && ascii_null_pairs * 100 / chunks >= 80 {
        let u16s: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16(&u16s).is_ok();
    }
    false
}

fn utf16_to_utf8(bytes: &[u8], be: bool) -> Option<Vec<u8>> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let u: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
        .collect();
    String::from_utf16(&u).ok().map(String::into_bytes)
}

fn zlib_compression(header2: u8) -> Compression {
    match header2 {
        0x01 => Compression::fast(),
        0x5e => Compression::new(4),
        0xda => Compression::best(),
        _ => Compression::default(),
    }
}

fn zlib_bytes(data: &[u8], level: Compression) -> Result<Vec<u8>> {
    let mut enc = ZlibEncoder::new(Vec::new(), level);
    enc.write_all(data)?;
    Ok(enc.finish()?)
}

/// Palworld : [taille décompressée u32][taille 1re compression u32]["PlZ"][type] puis zlib (×1 ou ×2).
fn unwrap_palworld(cur: &[u8]) -> Option<(u8, Vec<u8>)> {
    if cur.len() < 12 || &cur[8..11] != b"PlZ" {
        return None;
    }
    let kind = cur[11];
    let first = read_limited(ZlibDecoder::new(&cur[12..])).ok()?;
    match kind {
        0x31 => Some((kind, first)),
        0x32 => Some((kind, read_limited(ZlibDecoder::new(&first[..])).ok()?)),
        _ => None,
    }
}

/// Palworld « PlM » : [taille décompressée u32][taille compressée u32]["PlM"][type] puis un bloc Oodle.
fn unwrap_palworld_oodle(cur: &[u8]) -> Option<Vec<u8>> {
    if cur.len() < 13 || &cur[8..11] != b"PlM" {
        return None;
    }
    let ulen = u32::from_le_bytes(cur[0..4].try_into().ok()?) as usize;
    let clen = u32::from_le_bytes(cur[4..8].try_into().ok()?) as usize;
    if ulen == 0 || ulen as u64 > MAX_OUT || clen > cur.len() - 12 {
        return None;
    }
    let mut out = vec![0u8; ulen];
    let n = oozextract::Extractor::new().read_from_slice(&cur[12..12 + clen], &mut out).ok()?;
    (n == ulen).then_some(out)
}

pub fn unwrap(raw: &[u8]) -> Result<(Vec<Layer>, Vec<u8>)> {
    unwrap_impl(raw, None, None, None, true)
}

pub fn unwrap_with_opts(
    raw: &[u8],
    path: Option<&Path>,
    password: Option<&str>,
    zip_entry: Option<&str>,
) -> Result<(Vec<Layer>, Vec<u8>)> {
    unwrap_impl(raw, path, password, zip_entry, true)
}

/// Déballe uniquement les couches de transport (BOM, UTF-16, compression, base64, hex) sans
/// appliquer les déchiffreurs de jeux ni le craqueur XOR 1 octet (pour l'analyseur crypto).
pub fn unwrap_transport(raw: &[u8]) -> Result<(Vec<Layer>, Vec<u8>)> {
    unwrap_impl(raw, None, None, None, false)
}

fn unwrap_impl(
    raw: &[u8],
    path: Option<&Path>,
    password: Option<&str>,
    zip_entry: Option<&str>,
    use_game_decoders: bool,
) -> Result<(Vec<Layer>, Vec<u8>)> {
    let mut layers = Vec::new();
    let mut cur = raw.to_vec();
    let mut virtual_entry: Option<String> = None;

    for _ in 0..10 {
        // Patch console Apollo (PS3/PS4/PSP/Vita) : exécuté une seule fois sur le chemin ou le nom d'entrée.
        if use_game_decoders && !layers.iter().any(|l| matches!(l, Layer::Apollo { .. })) {
            let apollo_name = virtual_entry
                .as_deref()
                .map(|e| e.to_string())
                .or_else(|| path.map(|p| p.to_string_lossy().to_string()));
            if let Some(ref ap_path) = apollo_name {
                if let Some(o) = crate::apollo::console::open(ap_path, &cur) {
                    layers.push(Layer::Apollo {
                        id: o.id,
                        file: ap_path.clone(),
                        var: o.var,
                        original: Arc::new(cur),
                    });
                    cur = o.plain;
                    continue;
                }
            }
        }

        // BOM UTF-8 et UTF-16 (avec BOM, ou sans BOM pour le LE très reconnaissable)
        if cur.starts_with(&BOM) {
            layers.push(Layer::Utf8Bom);
            cur.drain(..3);
            continue;
        }
        if cur.len() >= 2 && cur[0] == 0xFF && cur[1] == 0xFE {
            if let Some(s) = utf16_to_utf8(&cur[2..], false) {
                layers.push(Layer::Utf16Le { bom: true });
                cur = s;
                continue;
            }
        } else if cur.len() >= 2 && cur[0] == 0xFE && cur[1] == 0xFF {
            if let Some(s) = utf16_to_utf8(&cur[2..], true) {
                layers.push(Layer::Utf16Be);
                cur = s;
                continue;
            }
        } else if is_likely_utf16_le_no_bom(&cur) {
            if let Some(s) = utf16_to_utf8(&cur, false) {
                layers.push(Layer::Utf16Le { bom: false });
                cur = s;
                continue;
            }
        }
        if let Some(inner) = unwrap_palworld_oodle(&cur) {
            layers.push(Layer::PalOodle);
            cur = inner;
            continue;
        }
        if let Some((kind, inner)) = unwrap_palworld(&cur) {
            layers.push(Layer::PalSav(kind));
            cur = inner;
            continue;
        }
        if cur.len() >= 2 && cur[0] == 0x1f && cur[1] == 0x8b {
            match read_limited(GzDecoder::new(&cur[..])) {
                Ok(out) => {
                    layers.push(Layer::Gzip);
                    cur = out;
                    continue;
                }
                Err(_) if !use_game_decoders => break,
                Err(_) => {}
            }
        }
        if cur.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
            if let Ok(dec) = zstd::stream::Decoder::new(&cur[..]) {
                if let Ok(out) = read_limited(dec) {
                    layers.push(Layer::Zstd);
                    cur = out;
                    continue;
                }
            }
        }
        if cur.starts_with(&[0x04, 0x22, 0x4D, 0x18]) {
            if let Ok(out) = crate::crypto::lz4_frame_decompress(&cur) {
                if !out.is_empty() {
                    layers.push(Layer::Lz4Frame);
                    cur = out;
                    continue;
                }
            }
        }
        if cur.len() >= 2 && cur[0] == 0x78 && matches!(cur[1], 0x01 | 0x5e | 0x9c | 0xda) {
            if let Ok(out) = read_limited(ZlibDecoder::new(&cur[..])) {
                layers.push(Layer::Zlib(cur[1]));
                cur = out;
                continue;
            }
        }
        if cur.len() >= 6 && cur[4] == 0x78 && matches!(cur[5], 0x01 | 0x5e | 0x9c | 0xda) {
            let ulen_le = u32::from_le_bytes([cur[0], cur[1], cur[2], cur[3]]) as u64;
            let ulen_be = u32::from_be_bytes([cur[0], cur[1], cur[2], cur[3]]) as u64;
            if (ulen_le > 0 && ulen_le <= MAX_OUT) || (ulen_be > 0 && ulen_be <= MAX_OUT) {
                if let Ok(out) = read_limited(ZlibDecoder::new(&cur[4..])) {
                    if out.len() as u64 == ulen_le {
                        layers.push(Layer::Len32Zlib(cur[5]));
                        cur = out;
                        continue;
                    }
                    if out.len() as u64 == ulen_be {
                        layers.push(Layer::Len32BeZlib(cur[5]));
                        cur = out;
                        continue;
                    }
                }
            }
        }
        // Tampon de zéros en fin de texte structuré (ex. sauvegardes JSON de taille fixe 128 Ko)
        if cur.len() >= 8 && cur.ends_with(&[0, 0, 0, 0]) {
            let trimmed_zero = cur.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
            if trimmed_zero >= 2 && trimmed_zero < cur.len() {
                if let Some(t) = text_of(&cur[..trimmed_zero]) {
                    let ts = t.trim_start();
                    if ts.starts_with('{')
                        || ts.starts_with('[')
                        || ts.starts_with('<')
                        || ts.starts_with("Windows Registry Editor")
                    {
                        layers.push(Layer::NullPad(cur.len()));
                        cur.truncate(trimmed_zero);
                        continue;
                    }
                }
            }
        }
        if let Some(json_bytes) = crate::crypto::try_unwrap_hollow_knight(&cur) {
            layers.push(Layer::HollowKnight);
            cur = json_bytes;
            continue;
        }
        if let Some(dec) = crate::crypto::try_unwrap_guigu_cache(&cur) {
            layers.push(Layer::GuiguCache);
            cur = dec;
            continue;
        }
        if let Some((seed, dec)) = crate::crypto::try_unwrap_koei_aot2(&cur) {
            layers.push(Layer::KoeiAot2(seed));
            cur = dec;
            continue;
        }
        if let Some(text) = text_of(&cur) {
            let t = text.trim();
            if (t.starts_with('{') || t.starts_with('[')) && serde_json::from_str::<serde_json::Value>(t).is_ok() {
                // JSON déjà valide : on ne laisse passer que si un wrapper imbriqué (CrossCode, NestedJson) doit encore être ouvert.
                let needs_deep = t.len() <= (8 << 20) && (t.contains("AUTO_ENCRYPT") || t.contains("\\\"{"));
                if !needs_deep {
                    break;
                }
            } else if t.starts_with('<') && crate::xml::is_xml(t.as_bytes()) {
                break;
            }

            if t.contains('%') {
                if let Some(dec) = url_decode_bytes(t) {
                    if dec != cur && plausible(&dec) {
                        layers.push(Layer::UrlEncoded);
                        cur = dec;
                        continue;
                    }
                }
            }

            // Unity : préfixe « Binary » ou « || » suivi de Base64 (ex. Yes, Your Grace)
            let unity = t.strip_prefix("Binary").map(|r| (Layer::UnityBinary, r)).or_else(|| t.strip_prefix("||").map(|r| (Layer::UnityPipes, r)));
            if let Some((layer, rest)) = unity {
                let rest = rest.trim();
                if is_b64_text(rest.as_bytes()) {
                    if let Some((dec, _)) = b64_decode(rest) {
                        if plausible(&dec) {
                            layers.push(layer);
                            cur = dec;
                            continue;
                        }
                    }
                }
            }

            if let Some((dec, uppercase)) = decode_hex_str(t) {
                if plausible(&dec) {
                    layers.push(Layer::Hex { uppercase });
                    cur = dec;
                    continue;
                }
            }

            if is_b64_text(t.as_bytes()) {
                if let Some((dec, style)) = b64_decode(text) {
                    if plausible(&dec) {
                        layers.push(Layer::Base64(style));
                        cur = dec;
                        continue;
                    }
                    if let Some(plain) = crate::crypto::decrypt_fallout_shelter(&dec) {
                        layers.push(Layer::Base64(style));
                        layers.push(Layer::FalloutShelter);
                        cur = plain;
                        continue;
                    }
                    if let Some(plain) = crate::crypto::decrypt_hollow_knight_aes(&dec) {
                        layers.push(Layer::Base64(style));
                        layers.push(Layer::HollowKnightAes);
                        cur = plain;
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
        }
        // Deflate brut (sans en-tête zlib/gzip) : uniquement si tout le flux est consommé et le résultat est structuré.
        if cur.len() >= 8 && !plausible(&cur) {
            let mut limited = DeflateDecoder::new(&cur[..]).take(MAX_OUT + 1);
            let mut out = Vec::new();
            if limited.read_to_end(&mut out).is_ok()
                && (out.len() as u64) <= MAX_OUT
                && limited.into_inner().total_in() == cur.len() as u64
                && !out.is_empty()
                && plausible(&out)
            {
                layers.push(Layer::Deflate);
                cur = out;
                continue;
            }
        }
        if !use_game_decoders {
            break;
        }
        // Préserver les archives natives Elden Ring / Sekiro (BND4 non chiffrées), Remedy Northlight et GVAS Jedi pour les éditeurs dédiés.
        let keep_bnd4 = crate::bnd4::is_bnd4(&cur) && crate::bnd4::parse_bnd4(&cur).is_some();
        let keep_northlight = crate::northlight::is_northlight(&cur);
        let keep_jedi_gvas = cur.starts_with(b"GVAS")
            && crate::decoders::containers_extra::jedi::open(&cur).is_some();
        if keep_bnd4 || keep_northlight || keep_jedi_gvas {
            break;
        }
        let mut ctx = crate::decoders::PeelContext::new(path, password, zip_entry);
        ctx.skip_renpy_zip = true;
        if let Some((gl, next)) = crate::decoders::peel_one(&cur, &mut ctx) {
            match &gl {
                crate::decoders::GameLayer::ZipEntry { name, .. }
                | crate::decoders::GameLayer::PsSave { name, .. }
                | crate::decoders::GameLayer::FileBundle { name, .. } => {
                    virtual_entry = Some(name.clone());
                }
                crate::decoders::GameLayer::Ps2Card { file, .. } => {
                    virtual_entry = Some(file.name.clone());
                }
                _ => {}
            }
            layers.push(Layer::Game(Arc::new(gl)));
            cur = next;
            continue;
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
            Layer::Zlib(h) => zlib_bytes(&cur, zlib_compression(*h))?,
            Layer::Zstd => zstd::stream::encode_all(&cur[..], 3)?,
            Layer::Lz4Frame => crate::crypto::lz4_frame_wrap_uncompressed(&cur),
            Layer::Deflate => {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(&cur)?;
                enc.finish()?
            }
            Layer::Base64(st) => b64_encode(&cur, *st),
            Layer::Hex { uppercase } => {
                let mut s = String::with_capacity(cur.len() * 2);
                for b in &cur {
                    if *uppercase {
                        s.push_str(&format!("{b:02X}"));
                    } else {
                        s.push_str(&format!("{b:02x}"));
                    }
                }
                s.into_bytes()
            }
            Layer::FalloutShelter => crate::crypto::encrypt_fallout_shelter(&cur)?,
            Layer::HollowKnight => crate::crypto::wrap_hollow_knight(&cur)?,
            Layer::HollowKnightAes => crate::crypto::encrypt_hollow_knight_aes(&cur)?,
            Layer::KoeiAot2(seed) => crate::crypto::wrap_koei_aot2(*seed, &cur),
            Layer::GuiguCache => crate::crypto::wrap_guigu_cache(&cur),
            Layer::UnityBinary => [b"Binary".as_slice(), &b64_encode(&cur, B64Style::default())].concat(),
            Layer::UnityPipes => [b"||".as_slice(), &b64_encode(&cur, B64Style::default())].concat(),
            Layer::LzBase64 => {
                let s = String::from_utf8(cur).map_err(|_| AppError::Msg("Contenu LZString invalide.".into()))?;
                lz_encode(&s).into_bytes()
            }
            Layer::UrlEncoded => url_encode_bytes(&cur),
            Layer::Utf16Le { bom } => {
                let s = String::from_utf8(cur).map_err(|_| AppError::Msg("Contenu UTF-16 invalide.".into()))?;
                let mut res = if *bom { vec![0xFF, 0xFE] } else { Vec::new() };
                for unit in s.encode_utf16() {
                    res.extend_from_slice(&unit.to_le_bytes());
                }
                res
            }
            Layer::Utf16Be => {
                let s = String::from_utf8(cur).map_err(|_| AppError::Msg("Contenu UTF-16 invalide.".into()))?;
                let mut res = vec![0xFE, 0xFF];
                for unit in s.encode_utf16() {
                    res.extend_from_slice(&unit.to_be_bytes());
                }
                res
            }
            Layer::Utf8Bom => [BOM.as_slice(), &cur].concat(),
            Layer::PalSav(_) | Layer::PalOodle => {
                let kind = match layer {
                    Layer::PalSav(k) => *k,
                    _ => 0x31,
                };
                let uncompressed_len = cur.len() as u32;
                let first = zlib_bytes(&cur, Compression::default())?;
                let first_len = first.len() as u32;
                let body = if kind == 0x32 { zlib_bytes(&first, Compression::default())? } else { first };
                let mut out = Vec::with_capacity(body.len() + 12);
                out.extend_from_slice(&uncompressed_len.to_le_bytes());
                out.extend_from_slice(&first_len.to_le_bytes());
                out.extend_from_slice(b"PlZ");
                out.push(kind);
                out.extend_from_slice(&body);
                out
            }
            Layer::Len32Zlib(h) => {
                let ulen = u32::try_from(cur.len()).map_err(|_| AppError::Msg("Données trop volumineuses.".into()))?;
                let comp = zlib_bytes(&cur, zlib_compression(*h))?;
                let mut out = Vec::with_capacity(4 + comp.len());
                out.extend_from_slice(&ulen.to_le_bytes());
                out.extend_from_slice(&comp);
                out
            }
            Layer::Len32BeZlib(h) => {
                let ulen = u32::try_from(cur.len()).map_err(|_| AppError::Msg("Données trop volumineuses.".into()))?;
                let comp = zlib_bytes(&cur, zlib_compression(*h))?;
                let mut out = Vec::with_capacity(4 + comp.len());
                out.extend_from_slice(&ulen.to_be_bytes());
                out.extend_from_slice(&comp);
                out
            }
            Layer::NullPad(target_len) => {
                if cur.len() < *target_len {
                    cur.resize(*target_len, 0);
                }
                cur
            }
            Layer::Apollo { id, file, var, original } => {
                crate::apollo::console::close(id, file, var, original, &cur).map_err(AppError::Msg)?
            }
            Layer::Game(g) => crate::decoders::wrap_one(g, cur).map_err(AppError::Msg)?,
        };
    }
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(raw: &[u8]) -> (Vec<Layer>, Vec<u8>) {
        let (layers, inner) = unwrap(raw).unwrap();
        assert_eq!(wrap(&layers, inner.clone()).unwrap(), raw, "réécriture non identique pour {layers:?}");
        (layers, inner)
    }

    #[test]
    fn bom_utf8_conserve() {
        let raw = b"\xEF\xBB\xBF{\"gold\": 5}";
        let (layers, inner) = roundtrip(raw);
        assert_eq!(layers, vec![Layer::Utf8Bom]);
        assert_eq!(inner, b"{\"gold\": 5}");
    }

    #[test]
    fn utf16_avec_et_sans_bom() {
        for bom in [true, false] {
            let s = "{\"name\": \"héros\"}";
            let mut raw = if bom { vec![0xFF, 0xFE] } else { vec![] };
            for u in s.encode_utf16() {
                raw.extend_from_slice(&u.to_le_bytes());
            }
            let (layers, inner) = roundtrip(&raw);
            assert_eq!(layers, vec![Layer::Utf16Le { bom }]);
            assert_eq!(inner, s.as_bytes());
        }
    }

    #[test]
    fn base64_conserve_alphabet_remplissage_et_lignes() {
        let payload = br#"{"gold": 100, "name": "abcdefghijklmnopqrstuvwxyz", "x": [1,2,3,4,5,6,7,8,9,10]}"#;
        let enc = |url: bool, pad: bool| b64_engine(url, pad).encode(payload);
        let std = enc(false, true);
        let cases: Vec<String> = vec![
            std.clone(),
            format!("{std}\n"),
            enc(true, false),
            enc(false, false),
            std.as_bytes().chunks(40).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("\r\n") + "\r\n",
        ];
        for c in cases {
            let (layers, inner) = roundtrip(c.as_bytes());
            assert!(matches!(layers.as_slice(), [Layer::Base64(_)]), "{layers:?}");
            assert_eq!(inner, payload);
        }
    }

    #[test]
    fn gzip_zlib_et_base64_imbriques() {
        let payload = br#"{"level": 12, "items": [1,2,3]}"#;
        let z = zlib_bytes(payload, Compression::default()).unwrap();
        let (layers, inner) = roundtrip(&z);
        assert_eq!(layers, vec![Layer::Zlib(0x9c)]);
        assert_eq!(inner, payload);
        let b64 = b64_encode(&z, B64Style::default());
        let (layers, inner) = unwrap(&b64).unwrap();
        assert!(matches!(layers.as_slice(), [Layer::Base64(_), Layer::Zlib(_)]));
        assert_eq!(inner, payload);
    }

    #[test]
    fn lzstring_identique_a_la_bibliotheque_js() {
        // Vecteurs produits par lz-string 1.5 (compressToBase64), la bibliothèque de RPG Maker.
        let vectors: serde_json::Value = serde_json::from_str(include_str!("../test-fixtures/lz_vectors.json")).unwrap();
        for v in vectors.as_array().unwrap() {
            let src = v["src"].as_str().unwrap();
            let b64 = v["b64"].as_str().unwrap();
            assert_eq!(lz_encode(src), b64, "compression différente de lz-string JS");
            let (layers, inner) = roundtrip(b64.as_bytes());
            assert_eq!(layers, vec![Layer::LzBase64]);
            assert_eq!(inner, src.as_bytes());
        }
    }

    #[test]
    fn palworld_simple_et_double() {
        let gvas = [b"GVAS".as_slice(), &[0u8; 60]].concat();
        for kind in [0x31u8, 0x32] {
            let raw = wrap(&[Layer::PalSav(kind)], gvas.clone()).unwrap();
            assert_eq!(&raw[8..11], b"PlZ");
            let (layers, inner) = unwrap(&raw).unwrap();
            assert_eq!(layers, vec![Layer::PalSav(kind)]);
            assert_eq!(inner, gvas);
        }
    }

    #[test]
    fn etiquettes_aller_retour() {
        let all = [
            Layer::Gzip,
            Layer::Zlib(0x9c),
            Layer::Zlib(0xda),
            Layer::Zstd,
            Layer::Lz4Frame,
            Layer::Deflate,
            Layer::Base64(B64Style::default()),
            Layer::Base64(B64Style { url_safe: true, pad: false, wrap: 76, crlf: true, trailing_newline: true }),
            Layer::Hex { uppercase: false },
            Layer::Hex { uppercase: true },
            Layer::Len32Zlib(0x9c),
            Layer::Len32BeZlib(0x9c),
            Layer::FalloutShelter,
            Layer::LzBase64,
            Layer::UrlEncoded,
            Layer::UnityBinary,
            Layer::UnityPipes,
            Layer::Utf16Le { bom: true },
            Layer::Utf16Le { bom: false },
            Layer::Utf16Be,
            Layer::Utf8Bom,
            Layer::PalSav(0x31),
            Layer::PalSav(0x32),
            Layer::PalOodle,
        ];
        for l in all {
            assert_eq!(Layer::parse_label(&l.label()), Some(l.clone()), "{}", l.label());
        }
    }

    /// Conteneur « PlM » dont le bloc Oodle est stocké sans compression (en-tête de bloc 0x4C 0x06).
    fn plm_container(payload: &[u8]) -> Vec<u8> {
        let mut block = vec![0x4C, 0x06];
        block.extend_from_slice(payload);
        let mut out = Vec::new();
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(block.len() as u32).to_le_bytes());
        out.extend_from_slice(b"PlM");
        out.push(0x31);
        out.extend(block);
        out
    }

    #[test]
    fn palworld_oodle_se_lit_et_se_reecrit_en_plz() {
        let gvas = [b"GVAS".as_slice(), &(0u8..200).collect::<Vec<u8>>()].concat();
        let raw = plm_container(&gvas);
        let (layers, inner) = unwrap(&raw).unwrap();
        assert_eq!(layers, vec![Layer::PalOodle]);
        assert_eq!(inner, gvas);
        // On ne sait pas écrire de l'Oodle : le fichier ressort au format « PlZ », relisible.
        let out = wrap(&layers, inner.clone()).unwrap();
        assert_eq!(&out[8..11], b"PlZ");
        let (layers2, inner2) = unwrap(&out).unwrap();
        assert_eq!(layers2, vec![Layer::PalSav(0x31)]);
        assert_eq!(inner2, inner);
    }

    #[test]
    fn palworld_oodle_corrompu_ne_plante_pas() {
        let raw = plm_container(&[7u8; 300]);
        for cut in 0..raw.len() {
            let _ = unwrap(&raw[..cut]);
        }
        let mut bad = raw.clone();
        bad[0..4].copy_from_slice(&u32::MAX.to_le_bytes()); // taille annoncée absurde
        let _ = unwrap(&bad);
    }

    #[test]
    fn contenu_quelconque_ne_plante_pas() {
        for raw in [&b""[..], b"\x00\x01", b"AAAA", b"\xFF\xFE\x00", b"\x1f\x8b\x08", b"||", b"Binary"] {
            let _ = unwrap(raw);
        }
    }

    #[test]
    fn zstd_aller_retour() {
        let payload = br#"{"zstd":true,"gold":9001,"hero":"Frieren"}"#;
        let compressed = zstd::stream::encode_all(&payload[..], 3).unwrap();
        assert!(compressed.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]));
        let (layers, inner) = unwrap(&compressed).unwrap();
        assert_eq!(layers, vec![Layer::Zstd]);
        assert_eq!(inner, payload);
        let rewrapped = wrap(&layers, inner).unwrap();
        let (layers2, inner2) = unwrap(&rewrapped).unwrap();
        assert_eq!(layers2, vec![Layer::Zstd]);
        assert_eq!(inner2, payload);
    }

    #[test]
    fn lz4_hex_et_len32_be_aller_retour() {
        let payload = br#"{"gold":555,"player":"Hunter","flag":true}"#;
        // LZ4 Frame round-trip
        let lz4 = crate::crypto::lz4_frame_wrap_uncompressed(payload);
        let (l_lz4, out_lz4) = unwrap(&lz4).unwrap();
        assert_eq!(l_lz4, vec![Layer::Lz4Frame]);
        assert_eq!(out_lz4, payload);
        let re_lz4 = wrap(&l_lz4, out_lz4).unwrap();
        assert_eq!(unwrap(&re_lz4).unwrap().1, payload);

        // Hex + Zlib round-trip
        let z = zlib_bytes(payload, Compression::default()).unwrap();
        let hex_up: String = z.iter().map(|b| format!("{b:02X}")).collect();
        let (l_hex, out_hex) = roundtrip(hex_up.as_bytes());
        assert_eq!(l_hex, vec![Layer::Hex { uppercase: true }, Layer::Zlib(0x9c)]);
        assert_eq!(out_hex, payload);

        // Len32BeZlib round-trip
        let mut be = (payload.len() as u32).to_be_bytes().to_vec();
        be.extend_from_slice(&z);
        let (l_be, out_be) = roundtrip(&be);
        assert_eq!(l_be, vec![Layer::Len32BeZlib(0x9c)]);
        assert_eq!(out_be, payload);
    }

    #[test]
    fn url_encoded_aller_retour() {
        let payload = br#"{"gold":4200,"hero":"Spider-Man"}"#;
        let encoded = b"%7B%22gold%22%3A4200%2C%22hero%22%3A%22Spider-Man%22%7D";
        let (layers, inner) = unwrap(encoded).unwrap();
        assert_eq!(layers, vec![Layer::UrlEncoded]);
        assert_eq!(inner, payload);
        let rewrapped = wrap(&layers, inner.clone()).unwrap();
        let (layers2, inner2) = unwrap(&rewrapped).unwrap();
        assert_eq!(layers2, vec![Layer::UrlEncoded]);
        assert_eq!(inner2, payload);
    }

    #[test]
    fn deflate_brut_aller_retour() {
        let payload = br#"{"deflate":true,"xp":12500,"tokens":99,"suit":"Advanced"}"#;
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(payload).unwrap();
        let compressed = enc.finish().unwrap();
        let (layers, inner) = unwrap(&compressed).unwrap();
        assert_eq!(layers, vec![Layer::Deflate]);
        assert_eq!(inner, payload);
        let rewrapped = wrap(&layers, inner).unwrap();
        let (layers2, inner2) = unwrap(&rewrapped).unwrap();
        assert_eq!(layers2, vec![Layer::Deflate]);
        assert_eq!(inner2, payload);
    }

    #[test]
    fn fallout_shelter_aller_retour() {
        let json_payload = br#"{"vault":{"VaultName":"Vault111","LunchBoxesCount":5,"Caps":99}}"#;
        let enc = crate::crypto::encrypt_fallout_shelter(json_payload).unwrap();
        let b64 = b64_encode(&enc, B64Style::default());
        let (layers, inner) = unwrap(&b64).unwrap();
        assert_eq!(layers, vec![Layer::Base64(B64Style::default()), Layer::FalloutShelter]);
        assert_eq!(inner, json_payload);
        let rewrapped = wrap(&layers, inner).unwrap();
        assert_eq!(rewrapped, b64);
    }

    #[test]
    fn hollow_knight_aller_retour() {
        assert_eq!(Layer::parse_label(&Layer::HollowKnight.label()), Some(Layer::HollowKnight));
        assert_eq!(Layer::parse_label(&Layer::HollowKnightAes.label()), Some(Layer::HollowKnightAes));
        let json_payload = br#"{"playerData":{"geo":1250,"health":9,"maxHealth":9,"nailDamage":21}}"#;
        let dat = crate::crypto::wrap_hollow_knight(json_payload).unwrap();
        let (layers, inner) = unwrap(&dat).unwrap();
        assert_eq!(layers, vec![Layer::HollowKnight]);
        assert_eq!(inner, json_payload);
        let rewrapped = wrap(&layers, inner).unwrap();
        assert_eq!(rewrapped, dat);
    }

    #[test]
    fn koei_aot2_aller_retour() {
        let seed = 0x884Au16;
        assert_eq!(Layer::parse_label(&Layer::KoeiAot2(seed).label()), Some(Layer::KoeiAot2(seed)));
        let mut plain = vec![0u8; 64];
        plain[..26].copy_from_slice(b"004 17 035 011 000 000 000");
        let wrapped = crate::crypto::wrap_koei_aot2(seed, &plain);
        let (layers, mut inner) = unwrap(&wrapped).unwrap();
        assert_eq!(layers, vec![Layer::KoeiAot2(seed)]);
        assert_eq!(inner, plain);

        // Modification puis ré-emballage : sum16 recalculé automatiquement et toujours lisible
        inner[40] = 0x7B;
        let rewrapped = wrap(&layers, inner.clone()).unwrap();
        let (layers2, inner2) = unwrap(&rewrapped).unwrap();
        assert_eq!(layers2, vec![Layer::KoeiAot2(seed)]);
        assert_eq!(inner2, inner);
    }

    #[test]
    fn decrypt_real_aot2_save_if_exists() {
        let Some(docs) = dirs::document_dir() else { return };
        let aot2 = docs.join("KoeiTecmo").join("Attack on Titan2_AOT2").join("SAVEDATA");
        if !aot2.is_dir() {
            return;
        }
        for e in std::fs::read_dir(&aot2).unwrap().filter_map(|x| x.ok()) {
            let p = e.path();
            if p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("dat") {
                let raw = std::fs::read(&p).unwrap();
                let (layers, inner) = unwrap(&raw).unwrap();
                assert!(matches!(layers.first(), Some(Layer::KoeiAot2(_))), "AOT2 non déchiffré");
                assert!(inner.starts_with(b"004 "));
                assert_eq!(wrap(&layers, inner).unwrap(), raw);
                break;
            }
        }
    }

    #[test]
    fn guigu_cache_aller_retour() {
        assert_eq!(Layer::parse_label(&Layer::GuiguCache.label()), Some(Layer::GuiguCache));
        let json_payload = br#"{"worldDay":930,"name":"Test","allBuild":{}}"#;
        let wrapped = wrap(&[Layer::GuiguCache, Layer::Gzip], json_payload.to_vec()).unwrap();
        assert!(wrapped.starts_with(b"1b8bg-/%ePe]P[-/921CG"));

        let (layers, mut inner) = unwrap(&wrapped).unwrap();
        assert_eq!(layers, vec![Layer::GuiguCache, Layer::Gzip]);
        assert_eq!(inner, json_payload);

        inner = br#"{"worldDay":999,"name":"Edited","allBuild":{}}"#.to_vec();
        let rewrapped = wrap(&layers, inner.clone()).unwrap();
        let (layers2, inner2) = unwrap(&rewrapped).unwrap();
        assert_eq!(layers2, vec![Layer::GuiguCache, Layer::Gzip]);
        assert_eq!(inner2, inner);
    }

    #[test]
    fn decrypt_real_guigu_cache_if_exists() {
        let Some(local_low) = dirs::data_local_dir().and_then(|p| p.parent().map(|pp| pp.join("LocalLow"))) else {
            return;
        };
        let cache_dir = local_low.join("guigugame").join("guigubahuang").join("Steam").join("CacheData");
        if !cache_dir.is_dir() {
            return;
        }
        let sample = cache_dir.join("DataGloble.cache");
        if sample.is_file() {
            let raw = std::fs::read(&sample).unwrap();
            let (layers, inner) = unwrap(&raw).unwrap();
            assert_eq!(layers, vec![Layer::GuiguCache, Layer::Gzip]);
            assert!(inner.starts_with(b"{"));
            let rewrapped = wrap(&layers, inner.clone()).unwrap();
            let (_, roundtrip) = unwrap(&rewrapped).unwrap();
            assert_eq!(roundtrip, inner);
        }
    }
}
