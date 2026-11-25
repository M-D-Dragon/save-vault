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
    for e in edits {
        let bytes = e.kind.encode(e.value)?;
        let off = e.offset as usize;
        let end = off
            .checked_add(bytes.len())
            .filter(|&x| x <= l.inner.len())
            .ok_or_else(|| AppError::Msg("Position hors du fichier : rechargez puis rescannez.".into()))?;
        l.inner[off..end].copy_from_slice(&bytes);
    }
    let out = codec::wrap(&l.layers, l.inner)?;
    editor::commit(&l.path, dest, &out)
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
