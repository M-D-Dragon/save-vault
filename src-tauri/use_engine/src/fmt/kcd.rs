//! Kingdom Come: Deliverance saves (`*.whs`): the save data cut into pieces of at most 32 KB,
//! each stored as `[u32 packed size][u32 unpacked size][zlib stream]`, then a 64-byte trailer
//! (`0XBP`, a 16-byte MD5, zeros). The MD5 is of the whole file with those 16 bytes set to zero
//! (checked on public saves of both games); it is worked out again when the data changes. A piece
//! that zlib can't make smaller is stored as it is, with `FF FF FF FF` as its packed size.
//!
//! Kingdom Come: Deliverance II puts a description in front: `FF FF FF FF`, a u32 length and that
//! many bytes of plain XML (`<C_SaveGameDescription …>`: save type, place, game build, DLC and mods).
//! It is kept as it is too; the pieces after it are the same as in the first game.
//!
//! The first game's unpacked data opens for the Hex view and Value search; the second game's is
//! read by `kcd2`.

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use md5::{Digest, Md5};
use std::io::{Read, Write};
use std::sync::Arc;

const PIECE: usize = 0x8000;
const TRAILER: usize = 64;
/// Unpacked saves are tens of MB; anything far larger is refused.
const MAX_SIZE: usize = 512 << 20;
/// The second game's description is a few KB of XML.
const MAX_HEAD: usize = 1 << 20;
/// The packed size of a piece stored without zlib.
const RAW: usize = 0xFFFF_FFFF;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    /// The second game's description block (empty for the first game).
    head: Arc<Vec<u8>>,
    /// Whether pieces may be written without zlib: only for the second game, or a file that
    /// already held such a piece (the first game is only known to read zlib pieces).
    raw_ok: bool,
    /// Whether the trailer holds the file's MD5 (kept as it is otherwise).
    md5: bool,
    trailer: Arc<Vec<u8>>,
    original: Arc<Vec<u8>>,
    file: Arc<Vec<u8>>,
}

/// Where the MD5 sits in the trailer.
const HASH: std::ops::Range<usize> = 4..20;

/// The MD5 of `file` with its trailer's hash set to zero.
fn file_md5(file: &[u8]) -> [u8; 16] {
    let at = file.len() - TRAILER;
    let mut h = Md5::new();
    h.update(&file[..at + HASH.start]);
    h.update([0u8; 16]);
    h.update(&file[at + HASH.end..]);
    h.finalize().into()
}

fn u32_at(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Length of the second game's description block in front of the pieces (0 when there is none).
fn head_len(d: &[u8]) -> usize {
    if !d.starts_with(&[0xFF; 4]) {
        return 0;
    }
    match u32_at(d, 4) {
        Some(n) if n <= MAX_HEAD && d.get(8..).is_some_and(|x| x.starts_with(b"<C_SaveGameDescription")) && 8 + n < d.len() => 8 + n,
        _ => 0,
    }
}

pub fn maybe(d: &[u8]) -> bool {
    let b = &d[head_len(d)..];
    b.len() > TRAILER + 10 && b[b.len() - TRAILER..].starts_with(b"0XBP") && u32_at(b, 4).is_some_and(|u| (1..=PIECE).contains(&u)) && (b.get(8) == Some(&0x78) || u32_at(b, 0) == Some(RAW))
}

pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
    if !maybe(d) {
        return None;
    }
    let start = head_len(d);
    let end = d.len() - TRAILER;
    let mut out = Vec::new();
    let mut p = start;
    let mut raw_seen = false;
    while p < end {
        let (c, u) = (u32_at(d, p)?, u32_at(d, p + 4)?);
        if u == 0 || u > PIECE {
            return None;
        }
        if c == RAW {
            raw_seen = true;
            out.extend_from_slice(d.get(p + 8..p + 8 + u)?);
            p += 8 + u;
            continue;
        }
        let z = d.get(p + 8..(p + 8).checked_add(c)?)?;
        let before = out.len();
        ZlibDecoder::new(z).take(u as u64 + 1).read_to_end(&mut out).ok()?;
        if out.len() - before != u || out.len() > MAX_SIZE {
            return None;
        }
        p += 8 + c;
    }
    (p == end).then(|| {
        let md5 = d[end + HASH.start..end + HASH.end] == file_md5(d);
        let packed = Packed { head: Arc::new(d[..start].to_vec()), raw_ok: start > 0 || raw_seen, md5, trailer: Arc::new(d[end..].to_vec()), original: Arc::new(out.clone()), file: Arc::new(d.to_vec()) };
        (packed, out)
    })
}

pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
    if data == p.original.as_slice() {
        return Ok((*p.file).clone());
    }
    let mut out = Vec::with_capacity(p.head.len() + data.len() / 4);
    out.extend(p.head.iter());
    for c in data.chunks(PIECE) {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(c).map_err(|e| e.to_string())?;
        let z = z.finish().map_err(|e| e.to_string())?;
        if p.raw_ok && z.len() >= c.len() {
            out.extend((RAW as u32).to_le_bytes());
            out.extend((c.len() as u32).to_le_bytes());
            out.extend_from_slice(c);
            continue;
        }
        out.extend((z.len() as u32).to_le_bytes());
        out.extend((c.len() as u32).to_le_bytes());
        out.extend(z);
    }
    out.extend(p.trailer.iter());
    if p.md5 {
        let hash = file_md5(&out);
        let at = out.len() - TRAILER;
        out[at + HASH.start..at + HASH.end].copy_from_slice(&hash);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save_with(head: &[u8], data: &[u8]) -> Vec<u8> {
        let mut trailer = b"0XBP".to_vec();
        trailer.extend([0xAB; 16]);
        trailer.resize(TRAILER, 0);
        let p = Packed { head: Arc::new(head.to_vec()), raw_ok: !head.is_empty(), md5: false, trailer: Arc::new(trailer), original: Arc::new(vec![]), file: Arc::new(vec![]) };
        close(&p, data).unwrap()
    }

    /// A save whose trailer holds its MD5, as the games write it.
    fn signed(head: &[u8], data: &[u8]) -> Vec<u8> {
        let mut d = save_with(head, data);
        let hash = file_md5(&d);
        let at = d.len() - TRAILER;
        d[at + HASH.start..at + HASH.end].copy_from_slice(&hash);
        d
    }

    fn save(data: &[u8]) -> Vec<u8> {
        save_with(&[], data)
    }

    /// The second game's description block, as the game writes it.
    fn description() -> Vec<u8> {
        let xml = b"<C_SaveGameDescription FormatVersion=\"0\" SaveType=\"ExitSave\" LevelName=\"kutnohorsko\">\n</C_SaveGameDescription>\n ";
        let mut h = vec![0xFF; 4];
        h.extend((xml.len() as u32).to_le_bytes());
        h.extend_from_slice(xml);
        h
    }

    #[test]
    fn opens_and_packs_again() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i % 97) as u8).collect();
        let d = save(&data);
        let (p, inner) = open(&d).unwrap();
        assert_eq!(inner, data);
        assert_eq!(close(&p, &inner).unwrap(), d, "unchanged data gives back the file");
        let mut edited = inner.clone();
        edited[40_000] = 0xFF;
        let out = close(&p, &edited).unwrap();
        assert_eq!(open(&out).unwrap().1, edited);
        assert_eq!(&out[out.len() - TRAILER..], &d[d.len() - TRAILER..], "the trailer is kept");
    }

    #[test]
    fn the_second_games_description_is_kept() {
        let data: Vec<u8> = (0..70_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let head = description();
        let d = save_with(&head, &data);
        assert!(maybe(&d));
        let (p, inner) = open(&d).unwrap();
        assert_eq!(inner, data);
        assert_eq!(close(&p, &inner).unwrap(), d);
        let mut edited = inner.clone();
        edited[33_000] ^= 0x55;
        let out = close(&p, &edited).unwrap();
        assert!(out.starts_with(&head), "the description stays in front");
        assert_eq!(open(&out).unwrap().1, edited);
        // A broken length in front is not taken for a description.
        let mut bad = d.clone();
        bad[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(open(&bad).is_none());
    }

    #[test]
    fn the_md5_in_the_trailer_is_worked_out_again() {
        let data: Vec<u8> = (0..50_000u32).map(|i| (i % 13) as u8).collect();
        for head in [vec![], description()] {
            let d = signed(&head, &data);
            let (p, inner) = open(&d).unwrap();
            assert!(p.md5);
            assert_eq!(close(&p, &inner).unwrap(), d);
            let mut edited = inner.clone();
            edited[100] ^= 0x20;
            let out = close(&p, &edited).unwrap();
            assert_ne!(out[out.len() - TRAILER..], d[d.len() - TRAILER..], "a new hash");
            let at = out.len() - TRAILER;
            assert_eq!(out[at + HASH.start..at + HASH.end], file_md5(&out));
            assert!(open(&out).unwrap().0.md5);
        }
    }

    /// A piece of bytes zlib can't make smaller (a simple generator), then bytes that pack well.
    fn incompressible() -> Vec<u8> {
        let mut x = 0x1234_5678u32;
        let mut data: Vec<u8> = (0..PIECE)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect();
        data.extend(std::iter::repeat(7u8).take(1000));
        data
    }

    #[test]
    fn the_first_games_pieces_stay_zlib() {
        let data = incompressible();
        let d = save(&data);
        assert_ne!(u32_at(&d, 0), Some(RAW));
        assert_eq!(d.get(8), Some(&0x78), "zlib even where it doesn't shrink");
        let (p, inner) = open(&d).unwrap();
        assert_eq!(inner, data);
        let mut edited = inner.clone();
        edited[5] ^= 1;
        let out = close(&p, &edited).unwrap();
        assert_eq!(out.get(8), Some(&0x78), "an edit keeps zlib for the first game");
        assert_eq!(open(&out).unwrap().1, edited);
    }

    #[test]
    fn pieces_zlib_cannot_shrink_are_stored_as_they_are() {
        let data = incompressible();
        let d = save_with(&description(), &data);
        let at = description().len();
        assert_eq!(u32_at(&d, at), Some(RAW), "the first piece is stored as it is");
        let (p, inner) = open(&d).unwrap();
        assert_eq!(inner, data);
        assert_eq!(close(&p, &inner).unwrap(), d);
    }

    #[test]
    fn other_files_are_refused() {
        assert!(open(&[0u8; 200]).is_none());
        let mut d = save(b"hello");
        d[0] ^= 1;
        assert!(open(&d).is_none());
        assert!(open(&[0xFF; 200]).is_none());
    }

    #[test]
    fn public_samples_if_given() {
        let Ok(dir) = std::env::var("KCD_SAMPLES") else { return };
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            let d = std::fs::read(&path).unwrap();
            let (p, inner) = open(&d).unwrap_or_else(|| panic!("{} does not open", path.display()));
            assert_eq!(close(&p, &inner).unwrap(), d);
            let mut edited = inner.clone();
            let at = edited.len() / 2;
            edited[at] ^= 1;
            let out = close(&p, &edited).unwrap();
            assert_eq!(open(&out).unwrap().1, edited);
            assert_eq!(&out[..head_len(&d)], &d[..head_len(&d)]);
            assert!(p.md5, "{}: the trailer holds the file's MD5", path.display());
            assert!(open(&out).unwrap().0.md5);
            println!("{}: {} bytes, {} unpacked, description {} bytes", path.display(), d.len(), inner.len(), head_len(&d));
            n += 1;
        }
        assert!(n > 0);
    }
}
