//! Scanner de valeurs binaires (façon Cheat Engine, mais sur le fichier) :
//! on cherche une valeur connue, on la change en jeu, on sauvegarde, puis on « affine »
//! sur les mêmes emplacements jusqu'à isoler le bon. Les valeurs sont en little-endian.

use crate::codec;
use crate::editor;
use crate::error::{msg, AppError, Result};
use serde::{Deserialize, Serialize};

const MAX_HITS: usize = 500;

#[derive(Deserialize, Clone, Copy, Debug)]
pub enum NumKind {
    #[serde(rename = "i32")]
    I32,
    #[serde(rename = "i64")]
    I64,
    #[serde(rename = "f32")]
    F32,
    #[serde(rename = "f64")]
    F64,
}

impl NumKind {
    fn encode(self, v: f64) -> Result<Vec<u8>> {
        match self {
            NumKind::I32 => {
                if v.fract() != 0.0 || v < i32::MIN as f64 || v > i32::MAX as f64 {
                    return msg("Valeur invalide pour un entier 32 bits.");
                }
                Ok((v as i32).to_le_bytes().to_vec())
            }
            NumKind::I64 => {
                // f64 représente exactement les entiers jusqu'à 2^53.
                if v.fract() != 0.0 || v.abs() > 9_007_199_254_740_992.0 {
                    return msg("Valeur invalide pour un entier 64 bits (max ±9 007 199 254 740 992).");
                }
                Ok((v as i64).to_le_bytes().to_vec())
            }
            NumKind::F32 => {
                if !v.is_finite() {
                    return msg("Valeur invalide.");
                }
                Ok((v as f32).to_le_bytes().to_vec())
            }
            NumKind::F64 => {
                if !v.is_finite() {
                    return msg("Valeur invalide.");
                }
                Ok(v.to_le_bytes().to_vec())
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub offset: u64,
    pub value: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub hits: Vec<Hit>,
    pub total: usize,
    pub truncated: bool,
}

#[derive(Deserialize)]
pub struct BinaryEdit {
    pub offset: u64,
    pub kind: NumKind,
    pub value: f64,
}

/// `restrict` : si présent, on ne teste que ces positions (mode « affiner »).
pub fn scan(path: &str, kind: NumKind, value: f64, restrict: Option<&[u64]>) -> Result<ScanResult> {
    let l = editor::load(path)?;
    let pat = kind.encode(value)?;
    let n = pat.len();
    let data = &l.inner;

    let mut hits: Vec<Hit> = Vec::new();
    let mut total = 0usize;
    let mut check = |off: usize| {
        if data.get(off) == Some(&pat[0]) && off + n <= data.len() && data[off..off + n] == pat[..] {
            total += 1;
            if hits.len() < MAX_HITS {
                hits.push(Hit { offset: off as u64, value });
            }
        }
    };
    match restrict {
        Some(list) => {
            for &o in list {
                check(o as usize);
            }
        }
        None => {
            for i in 0..data.len().saturating_sub(n - 1) {
                check(i);
            }
        }
    }
    Ok(ScanResult { truncated: total > hits.len(), hits, total })
}

pub fn write_binary(path: &str, edits: &[BinaryEdit], dest: Option<&str>) -> Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    let mut l = editor::load(path)?;
    let orig_inner = l.inner.clone();
    for e in edits {
        let bytes = e.kind.encode(e.value)?;
        let off = e.offset as usize;
        let end = off
            .checked_add(bytes.len())
            .filter(|&x| x <= l.inner.len())
            .ok_or_else(|| AppError::Msg("Position hors du fichier : rechargez puis rescannez.".into()))?;
        l.inner[off..end].copy_from_slice(&bytes);
    }
    if l.inner.starts_with(b"BND4") && l.inner.len() >= 0x40 {
        let _ = recalc_bnd4_checksums(&mut l.inner);
    }
    let _ = crate::decoders::fix_binary_checksums(&orig_inner, &mut l.inner);
    let out = codec::wrap(&l.layers, l.inner)?;
    editor::commit(&l.path, dest, &out)?;
    if dest.is_none() {
        for (comp_path, comp_bytes) in crate::decoders::companion_files(&l.path, &out) {
            let _ = editor::commit(&comp_path, None, &comp_bytes);
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HexChunk {
    pub offset: u64,
    pub total_size: usize,
    pub bytes: Vec<u8>,
}

/// Lit un extrait d'octets d'un fichier binaire pour affichage dans l'inspecteur hexadécimal.
pub fn read_chunk(path: &str, offset: u64, length: usize) -> Result<HexChunk> {
    let l = editor::load(path)?;
    let total = l.inner.len();
    let start = (offset as usize).min(total);
    let end = (start + length).min(total);
    let bytes = l.inner[start..end].to_vec();
    Ok(HexChunk {
        offset: start as u64,
        total_size: total,
        bytes,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryDiffEntry {
    pub offset: u64,
    pub before: u8,
    pub after: u8,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryDiffResult {
    pub before_size: usize,
    pub after_size: usize,
    pub total_diffs: usize,
    pub truncated: bool,
    pub diffs: Vec<BinaryDiffEntry>,
}

/// Compare octet par octet le fichier actif avec un backup (après déballage des couches codec).
pub fn diff_with_backup(
    root: &std::path::Path,
    game_id: &str,
    backup_id: &str,
    save_path: &str,
    file_path: &str,
) -> Result<BinaryDiffResult> {
    let rel = std::path::Path::new(file_path)
        .strip_prefix(save_path)
        .map_err(|_| AppError::Msg("Ce fichier n'appartient pas à la sauvegarde de ce jeu.".into()))?
        .to_string_lossy()
        .replace('\\', "/");
    let old_raw = crate::backup::read_entry(root, game_id, backup_id, &rel)?;
    let (_, old_inner) = codec::unwrap(&old_raw)?;
    let cur = editor::load(file_path)?;

    let min_len = old_inner.len().min(cur.inner.len());
    let mut diffs = Vec::new();
    let mut total_diffs = 0usize;
    for i in 0..min_len {
        if old_inner[i] != cur.inner[i] {
            total_diffs += 1;
            if diffs.len() < 500 {
                diffs.push(BinaryDiffEntry {
                    offset: i as u64,
                    before: old_inner[i],
                    after: cur.inner[i],
                });
            }
        }
    }
    let size_delta = old_inner.len().abs_diff(cur.inner.len());
    total_diffs += size_delta;
    Ok(BinaryDiffResult {
        before_size: old_inner.len(),
        after_size: cur.inner.len(),
        total_diffs,
        truncated: total_diffs > diffs.len(),
        diffs,
    })
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in bytes {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChecksumReport {
    pub size_bytes: usize,
    pub crc32: String,
    pub adler32: String,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
    pub is_fromsoft_bnd4: bool,
    pub fromsoft_slots: usize,
}

/// Calcule CRC32, Adler32, MD5, SHA-1 et SHA-256 d'un fichier de sauvegarde (après déballage codec).
pub fn file_checksums(path: &str) -> Result<ChecksumReport> {
    let l = editor::load(path)?;
    let data = &l.inner;
    let is_bnd4 = data.starts_with(b"BND4") && data.len() >= 0x40;
    let fromsoft_slots = if is_bnd4 {
        u32::from_le_bytes([data[12], data[13], data[14], data[15]]) as usize
    } else {
        0
    };
    Ok(ChecksumReport {
        size_bytes: data.len(),
        crc32: format!("{:08X}", crc32_ieee(data)),
        adler32: format!("{:08X}", adler32(data)),
        md5: hex_lower(&crate::crypto::md5(data)),
        sha1: hex_lower(&crate::crypto::sha1(data)),
        sha256: hex_lower(&crate::crypto::sha256(data)),
        is_fromsoft_bnd4: is_bnd4,
        fromsoft_slots,
    })
}

/// Recalcule en place les sommes MD5 d'une archive FromSoftware `BND4` (`.sl2` / `.sl3`).
pub(crate) fn recalc_bnd4_checksums(data: &mut [u8]) -> Result<usize> {
    if !data.starts_with(b"BND4") || data.len() < 0x40 {
        return msg("Ce fichier n'est pas un conteneur FromSoftware BND4 (.sl2/.sl3) valide.");
    }
    let count = u32::from_le_bytes([data[12], data[13], data[14], data[15]]) as usize;
    let entry_size = u32::from_le_bytes([data[24], data[25], data[26], data[27]]) as usize;
    if count == 0 || count > 128 || entry_size < 0x20 || 0x40 + count * entry_size > data.len() {
        return msg("En-tête BND4 incompatible pour le recalcul automatique.");
    }

    let mut updated = 0usize;
    for i in 0..count {
        let off = 0x40 + i * entry_size;
        let size = u64::from_le_bytes(data[off + 8..off + 16].try_into().unwrap()) as usize;
        let data_off = u32::from_le_bytes(data[off + 16..off + 20].try_into().unwrap()) as usize;
        if size <= 16 || data_off.saturating_add(size) > data.len() {
            continue;
        }
        let digest = crate::crypto::md5(&data[data_off + 16..data_off + size]);
        if data[data_off..data_off + 16] != digest {
            data[data_off..data_off + 16].copy_from_slice(&digest);
            updated += 1;
        }
    }
    Ok(updated)
}

/// Recalcule les sommes MD5 des emplacements d'une archive FromSoftware `BND4` (`.sl2` / `.sl3`).
/// Vérifie la signature `BND4` et conserve les sauvegardes intactes en cas de format inattendu.
pub fn repair_fromsoft_checksums(path: &str) -> Result<usize> {
    let l = editor::load(path)?;
    let mut data = l.inner;
    let updated = recalc_bnd4_checksums(&mut data)?;

    let out = codec::wrap(&l.layers, data)?;
    editor::commit(&l.path, None, &out)?;
    Ok(updated)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryStringHit {
    pub offset: u64,
    pub encoding: &'static str,
    pub text: String,
    pub nearby_offset: Option<u64>,
    pub nearby_i32: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryChunkTag {
    pub offset: u64,
    pub tag: String,
    pub detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryCandidateNum {
    pub offset: u64,
    pub kind: &'static str,
    pub value: f64,
    pub context: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryAutoInspect {
    pub strings: Vec<BinaryStringHit>,
    pub chunks: Vec<BinaryChunkTag>,
    pub candidates: Vec<BinaryCandidateNum>,
}

fn extract_strings(data: &[u8]) -> Vec<BinaryStringHit> {
    let scan_len = data.len().min(8 * 1024 * 1024);
    let mut hits = Vec::new();

    let nearby_i32_at = |end_off: usize| -> (Option<u64>, Option<i32>) {
        // Saute les zéros de terminaison éventuels (1..=4) puis vérifie un entier i32 crédible
        let mut p = end_off;
        while p < data.len() && p < end_off + 4 && data[p] == 0 {
            p += 1;
        }
        let aligned = (p + 3) & !3;
        for cand in [p, aligned] {
            if let Some(slice) = data.get(cand..cand + 4) {
                let v = i32::from_le_bytes(slice.try_into().unwrap());
                if (1..=100_000_000).contains(&v) {
                    return (Some(cand as u64), Some(v));
                }
            }
        }
        (None, None)
    };

    // Passe ASCII (>= 4 caractères imprimables)
    let mut i = 0usize;
    while i < scan_len && hits.len() < 150 {
        if (0x20..=0x7E).contains(&data[i]) {
            let start = i;
            while i < scan_len && (0x20..=0x7E).contains(&data[i]) && i - start < 96 {
                i += 1;
            }
            if i - start >= 4 {
                let text = String::from_utf8_lossy(&data[start..i]).into_owned();
                if text.chars().any(|c| c.is_ascii_alphabetic()) {
                    let (nearby_offset, nearby_i32) = nearby_i32_at(i);
                    hits.push(BinaryStringHit {
                        offset: start as u64,
                        encoding: "ascii",
                        text,
                        nearby_offset,
                        nearby_i32,
                    });
                }
            }
        } else {
            i += 1;
        }
    }

    // Passe UTF-16LE (>= 4 caractères imprimables) si peu de résultats ASCII
    if hits.len() < 150 {
        let mut j = 0usize;
        while j + 8 <= scan_len && hits.len() < 200 {
            if (0x20..=0x7E).contains(&data[j]) && data[j + 1] == 0 {
                let start = j;
                let mut s = String::new();
                while j + 1 < scan_len && (0x20..=0x7E).contains(&data[j]) && data[j + 1] == 0 && s.len() < 64 {
                    s.push(data[j] as char);
                    j += 2;
                }
                if s.len() >= 4 && s.chars().any(|c| c.is_ascii_alphabetic()) {
                    let (nearby_offset, nearby_i32) = nearby_i32_at(j);
                    hits.push(BinaryStringHit {
                        offset: start as u64,
                        encoding: "utf16",
                        text: s,
                        nearby_offset,
                        nearby_i32,
                    });
                }
            } else {
                j += 1;
            }
        }
    }

    hits
}

/// Extrait les chaînes lisibles (ASCII et UTF-16LE) d'un fichier binaire avec une valeur `i32` voisine éventuelle.
/// Permet d'inspecter et de modifier plus facilement les sauvegardes propriétaires sans parseur nommé.
pub fn scan_strings(path: &str) -> Result<Vec<BinaryStringHit>> {
    let l = editor::load(path)?;
    Ok(extract_strings(&l.inner))
}

/// Analyse heuristique sans schéma d'un fichier binaire : chaînes, balises 4CC/sections et valeurs numériques probables.
pub fn auto_inspect(path: &str) -> Result<BinaryAutoInspect> {
    let l = editor::load(path)?;
    let data = &l.inner;
    let strings = extract_strings(data);

    let scan_len = data.len().min(512 * 1024);
    let mut chunks = Vec::new();
    let mut i = 0usize;
    while i + 8 <= scan_len && chunks.len() < 40 {
        let w = &data[i..i + 4];
        // Tag structuré type `#SYS`, `EVAS`, `GVAS`, etc. sur frontière alignée 4 octets
        if (w[0] == b'#' || w.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
            && w.iter().all(|c| c.is_ascii_graphic())
            && w.iter().filter(|c| c.is_ascii_alphabetic()).count() >= 2
        {
            let tag = String::from_utf8_lossy(w).into_owned();
            let next_u32 = u32::from_le_bytes(data[i + 4..i + 8].try_into().unwrap());
            if !chunks.iter().any(|c: &BinaryChunkTag| c.offset == i as u64) {
                chunks.push(BinaryChunkTag {
                    offset: i as u64,
                    tag,
                    detail: format!("u32 suivante = {next_u32} (0x{next_u32:X})"),
                });
            }
        }
        i += 4;
    }

    let mut candidates = Vec::new();
    for s in strings.iter().take(24) {
        if let (Some(off), Some(val)) = (s.nearby_offset, s.nearby_i32) {
            candidates.push(BinaryCandidateNum {
                offset: off,
                kind: "i32",
                value: val as f64,
                context: s.text.clone(),
            });
        }
    }
    let val_scan = data.len().min(64 * 1024);
    let mut pos = 0usize;
    while pos + 4 <= val_scan && candidates.len() < 48 {
        if !candidates.iter().any(|c| c.offset == pos as u64) {
            let v = i32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
            let f = f32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
            if (50..=999_999).contains(&v) && (v % 10 == 0 || (100..=10_000).contains(&v)) {
                candidates.push(BinaryCandidateNum {
                    offset: pos as u64,
                    kind: "i32",
                    value: v as f64,
                    context: format!("0x{pos:04X}"),
                });
            } else if f.is_finite() && (1.0..=10_000.0).contains(&f) && (f.fract() == 0.0 || (f * 10.0).fract().abs() < 1e-4) {
                candidates.push(BinaryCandidateNum {
                    offset: pos as u64,
                    kind: "f32",
                    value: (f as f64 * 100.0).round() / 100.0,
                    context: format!("0x{pos:04X}"),
                });
            }
        }
        pos += 4;
    }

    Ok(BinaryAutoInspect { strings, chunks, candidates })
}
