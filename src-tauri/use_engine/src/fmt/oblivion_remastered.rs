//! The Elder Scrolls IV: Oblivion Remastered saves (`.sav`).
//!
//! ```text
//! GVAS (class /Script/Altar.VAltarSaveContainer), one property:
//!   AltarSaveData: ArrayProperty of bytes = a run of Unreal compressed segments, each
//!     u64 0x222222229E2A83C1, i64 chunk size (0x20000), u8 compressor (2 = Oodle),
//!     i64 packed, i64 unpacked (the whole segment), then (i64 packed, i64 unpacked) per chunk,
//!     then the chunks (Oodle Kraken streams)
//! unpacked: u32 length, then a second GVAS (class /Script/Altar.VAltarSaveGame) whose
//!   OblivionData: ArrayProperty of bytes = a classic Oblivion `.ess` (version 0.127), zero padded
//!   SaveGameDetails, SerializedAltarSaveDataArray: the Unreal side (kept as they are)
//! ```
//!
//! This layer hands the `.ess` to the classic Oblivion reader (`oblivion.rs`), which edits it in
//! place, so its length never changes and everything around it is written back as it was. Only
//! the outer byte array is rebuilt: the segments are unpacked with the Oodle library the user's
//! games install (see `oodle.rs`) and written as stored Kraken blocks (header `CC 06` and the raw
//! bytes, a valid stream that needs no compressor). Stored blocks are what a public converter
//! writes and has recorded as loading in the game; packing with Oodle (`PACK_WITH_OODLE`) stays
//! off until a real save has been checked with the `real_save` test. The layout follows the public format notes of ORSE (MIT) and Nickeno's Oblivion
//! Converter (GPL-3.0); no code was taken from either.

const TAG: u64 = 0x2222_2222_9E2A_83C1;
const CHUNK: usize = 0x20000;
const OODLE: u8 = 2;
const CLASS: &[u8] = b"/Script/Altar.VAltarSaveContainer";
/// Compress the segments with the Oodle library instead of storing them. Off: stored blocks are
/// the packing known to load in the game.
const PACK_WITH_OODLE: bool = false;
/// Real saves unpack to about 20 MB; this stops a broken file from asking for gigabytes.
const MAX_RAW: usize = 512 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The outer file up to the byte array's data (its size and count are rewritten).
    outer_head: Vec<u8>,
    /// Where the property's size and the array's count sit in `outer_head`.
    size_at: usize,
    count_at: usize,
    outer_tail: Vec<u8>,
    /// The unpacked data before and after the `.ess`.
    inner_head: Vec<u8>,
    inner_tail: Vec<u8>,
    ess_len: usize,
}

pub fn looks(d: &[u8]) -> bool {
    d.starts_with(b"GVAS") && d[..d.len().min(4096)].windows(CLASS.len()).any(|w| w == CLASS)
}

fn fstring(s: &str) -> Vec<u8> {
    let mut v = ((s.len() + 1) as i32).to_le_bytes().to_vec();
    v.extend(s.as_bytes());
    v.push(0);
    v
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn i64_at(d: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_le_bytes(d.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// A byte-array property: where its size field, its count and its data are, and the data length.
struct ByteArray {
    size_at: usize,
    count_at: usize,
    data_at: usize,
    len: usize,
}

fn byte_array(d: &[u8], name: &str) -> Option<ByteArray> {
    let mut tag = fstring(name);
    tag.extend(fstring("ArrayProperty"));
    let size_at = d.windows(tag.len()).position(|w| w == tag.as_slice())? + tag.len();
    let size = u32_at(d, size_at)? as usize;
    let inner = fstring("ByteProperty");
    let mut q = size_at + 8;
    if d.get(q..q + inner.len())? != inner.as_slice() {
        return None;
    }
    q += inner.len();
    // No property guid.
    if *d.get(q)? != 0 {
        return None;
    }
    let count_at = q + 1;
    let len = u32_at(d, count_at)? as usize;
    let data_at = count_at + 4;
    (size == len + 4 && data_at.checked_add(len)? <= d.len()).then_some(ByteArray { size_at, count_at, data_at, len })
}

/// One stored Kraken block: no compression, so no library is needed to read or write it.
fn stored(raw: &[u8]) -> Vec<u8> {
    let mut v = vec![0xCC, 0x06];
    v.extend(raw);
    v
}

fn unpack_chunk(packed: &[u8], raw: usize) -> Option<Vec<u8>> {
    if packed.len() == raw + 2 && packed.starts_with(&[0xCC, 0x06]) {
        return Some(packed[2..].to_vec());
    }
    crate::oodle::decompress(packed, raw)
}

/// Unpacks the segments of the outer byte array.
fn decode(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut chunks: Vec<(&[u8], usize)> = vec![];
    let mut total = 0usize;
    let mut p = 0;
    while p < d.len() {
        let cut = || "the save's compressed data is cut off".to_string();
        if i64_at(d, p).ok_or_else(cut)? as u64 != TAG {
            return Err("the save's compressed data has an unexpected block header".into());
        }
        let chunk = i64_at(d, p + 8).ok_or_else(cut)?;
        if *d.get(p + 16).ok_or_else(cut)? != OODLE {
            return Err("the save uses an unknown compressor".into());
        }
        let (sc, su) = (i64_at(d, p + 17).ok_or_else(cut)?, i64_at(d, p + 25).ok_or_else(cut)?);
        if !(1..=0x100_0000).contains(&chunk) || su < 0 || sc < 0 || su as usize > MAX_RAW - total {
            return Err("the save's compressed data has impossible sizes".into());
        }
        let n = (su as usize).div_ceil(chunk as usize);
        p += 33;
        if n.checked_mul(16).is_none_or(|b| p + b > d.len()) {
            return Err(cut());
        }
        let mut sizes = vec![];
        for i in 0..n {
            let (c, u) = (i64_at(d, p + 16 * i).ok_or_else(cut)?, i64_at(d, p + 16 * i + 8).ok_or_else(cut)?);
            if !(0..=d.len() as i64).contains(&c) || !(0..=chunk).contains(&u) {
                return Err("the save's compressed data has impossible sizes".into());
            }
            sizes.push((c as usize, u as usize));
        }
        p += 16 * n;
        if sizes.iter().map(|s| s.0).sum::<usize>() != sc as usize || sizes.iter().map(|s| s.1).sum::<usize>() != su as usize {
            return Err("the save's compressed block sizes don't add up".into());
        }
        for (c, u) in sizes {
            chunks.push((d.get(p..p + c).ok_or_else(cut)?, u));
            p += c;
        }
        total += su as usize;
    }
    let mut out = Vec::with_capacity(total);
    for b in crate::par::map(&chunks, |&(b, n)| unpack_chunk(b, n)) {
        let Some(b) = b else {
            return Err(if crate::oodle::location().is_none() {
                "Couldn't unpack the save's data (no compression library found)".into()
            } else {
                "the save's compressed data is damaged".into()
            });
        };
        out.extend(b);
    }
    Ok(out)
}

/// Packs the data again as segments of one chunk each, as the game writes them.
fn encode(payload: &[u8]) -> Vec<u8> {
    let parts: Vec<&[u8]> = payload.chunks(CHUNK).collect();
    let packed = crate::par::map(&parts, |p| {
        let squeezed = if PACK_WITH_OODLE { crate::oodle::compress(p).filter(|c| c.len() < p.len()) } else { None };
        squeezed.unwrap_or_else(|| stored(p))
    });
    let mut out = vec![];
    for (raw, c) in parts.iter().zip(&packed) {
        out.extend(TAG.to_le_bytes());
        out.extend((CHUNK as i64).to_le_bytes());
        out.push(OODLE);
        for _ in 0..2 {
            out.extend((c.len() as i64).to_le_bytes());
            out.extend((raw.len() as i64).to_le_bytes());
        }
        out.extend(c);
    }
    out
}

/// The `.ess` inside the save, and what is needed to put it back.
pub fn unpack(d: &[u8]) -> Result<(Layout, Vec<u8>), String> {
    if !looks(d) {
        return Err("not an Oblivion Remastered save".into());
    }
    let outer = byte_array(d, "AltarSaveData").ok_or("the save's data array wasn't found")?;
    let payload = decode(&d[outer.data_at..outer.data_at + outer.len])?;
    if u32_at(&payload, 0).map(|n| n as usize) != Some(payload.len().wrapping_sub(4)) || !payload[4..].starts_with(b"GVAS") {
        return Err("the save's unpacked data has an unexpected layout".into());
    }
    let ess = byte_array(&payload, "OblivionData").ok_or("the save has no Oblivion data")?;
    let body = &payload[ess.data_at..ess.data_at + ess.len];
    if !body.starts_with(b"TES4SAVEGAME") {
        return Err("the save's Oblivion data has an unexpected layout".into());
    }
    let layout = Layout {
        outer_head: d[..outer.data_at].to_vec(),
        size_at: outer.size_at,
        count_at: outer.count_at,
        outer_tail: d[outer.data_at + outer.len..].to_vec(),
        inner_head: payload[..ess.data_at].to_vec(),
        inner_tail: payload[ess.data_at + ess.len..].to_vec(),
        ess_len: ess.len,
    };
    Ok((layout, body.to_vec()))
}

pub fn pack(l: &Layout, ess: &[u8]) -> Result<Vec<u8>, String> {
    if ess.len() != l.ess_len {
        return Err("the Oblivion data changed size, which this save can't hold".into());
    }
    let mut payload = Vec::with_capacity(l.inner_head.len() + ess.len() + l.inner_tail.len());
    payload.extend(&l.inner_head);
    payload.extend(ess);
    payload.extend(&l.inner_tail);
    let body = encode(&payload);
    let len = u32::try_from(body.len() + 4).map_err(|_| "the save got too big")?;
    let mut out = l.outer_head.clone();
    out[l.size_at..l.size_at + 4].copy_from_slice(&len.to_le_bytes());
    out[l.count_at..l.count_at + 4].copy_from_slice(&(len - 4).to_le_bytes());
    out.extend(body);
    out.extend(&l.outer_tail);
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn gvas(class: &str, props: &[u8]) -> Vec<u8> {
        let mut v = b"GVAS".to_vec();
        v.extend(3i32.to_le_bytes());
        v.extend(522u32.to_le_bytes());
        v.extend(1009u32.to_le_bytes());
        v.extend([5, 0, 3, 0, 2, 0]);
        v.extend(0u32.to_le_bytes());
        v.extend(fstring("++UE5+Release-5.3"));
        v.extend(3i32.to_le_bytes());
        v.extend(0i32.to_le_bytes());
        v.extend(fstring(class));
        v.extend(props);
        v.extend(fstring("None"));
        v.extend(0u32.to_le_bytes());
        v
    }

    fn array_prop(name: &str, data: &[u8]) -> Vec<u8> {
        let mut v = fstring(name);
        v.extend(fstring("ArrayProperty"));
        v.extend(((data.len() + 4) as u32).to_le_bytes());
        v.extend(0u32.to_le_bytes());
        v.extend(fstring("ByteProperty"));
        v.push(0);
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        v
    }

    /// A Remastered save around `ess`, packed as stored blocks (no Oodle needed). The inner data
    /// is made big enough to need several chunks.
    pub fn synthetic(ess: &[u8]) -> Vec<u8> {
        let mut padded = ess.to_vec();
        padded.resize(ess.len() + 4096, 0);
        let mut props = array_prop("OblivionData", &padded);
        props.extend(array_prop("SerializedAltarSaveDataArray", &(0..300_000u32).map(|i| (i * 31 % 251) as u8).collect::<Vec<_>>()));
        let inner = gvas("/Script/Altar.VAltarSaveGame", &props);
        let mut payload = (inner.len() as u32).to_le_bytes().to_vec();
        payload.extend(inner);
        let mut body = vec![];
        for c in payload.chunks(CHUNK) {
            let s = stored(c);
            body.extend(TAG.to_le_bytes());
            body.extend((CHUNK as i64).to_le_bytes());
            body.push(OODLE);
            for _ in 0..2 {
                body.extend((s.len() as i64).to_le_bytes());
                body.extend((c.len() as i64).to_le_bytes());
            }
            body.extend(s);
        }
        gvas(std::str::from_utf8(CLASS).unwrap(), &array_prop("AltarSaveData", &body))
    }

    fn remastered_ess() -> Vec<u8> {
        let mut e = crate::fmt::oblivion::tests::synthetic(9, 1234);
        e[13] = 127;
        e
    }

    #[test]
    fn unpacks_and_packs_the_ess_unchanged() {
        let ess = remastered_ess();
        let d = synthetic(&ess);
        assert!(looks(&d));
        let (l, inner) = unpack(&d).unwrap();
        assert_eq!(&inner[..ess.len()], ess.as_slice());
        // Stored blocks are written again exactly as they were.
        assert_eq!(pack(&l, &inner).unwrap(), d);
        assert_eq!(unpack(&pack(&l, &inner).unwrap()).unwrap().1, inner);
        assert!(pack(&l, &inner[1..]).is_err());
    }

    #[test]
    fn edits_reach_the_ess_inside() {
        let d = synthetic(&remastered_ess());
        let (l, inner) = unpack(&d).unwrap();
        let mut doc = crate::fmt::oblivion::parse(&inner).unwrap();
        assert_eq!(doc.kind_name, crate::fmt::oblivion::KIND_REMASTERED);
        assert_eq!(doc.view.pointer("/Character/Gold"), Some(&serde_json::json!(1234)));
        doc.set("/Character/Gold", serde_json::json!(99_999)).unwrap();
        let out = pack(&l, &doc.to_bytes().unwrap()).unwrap();
        let (_, back) = unpack(&out).unwrap();
        assert_eq!(crate::fmt::oblivion::parse(&back).unwrap().view.pointer("/Character/Gold"), Some(&serde_json::json!(99_999)));
    }

    #[test]
    fn refuses_broken_saves() {
        let d = synthetic(&remastered_ess());
        assert!(unpack(&d[..d.len() / 2]).is_err());
        let mut bad = d.clone();
        let at = byte_array(&d, "AltarSaveData").unwrap().data_at;
        bad[at] ^= 1;
        assert!(unpack(&bad).is_err());
        assert!(!looks(b"GVAS but nothing else"));
        for cut in [10, 200, 2000] {
            assert!(unpack(&d[..cut]).is_err());
        }
    }

    #[test]
    fn damaged_headers_never_panic() {
        let d = synthetic(&remastered_ess());
        let at = byte_array(&d, "AltarSaveData").unwrap().data_at;
        // Every byte of the first segment's header and chunk table, set to each extreme.
        for i in at..at + 49 {
            for v in [0x00, 0x7F, 0x80, 0xFF] {
                let mut bad = d.clone();
                bad[i] = v;
                let _ = unpack(&bad);
            }
        }
        // A chunk claiming an enormous packed size.
        let mut bad = d.clone();
        bad[at + 33..at + 41].copy_from_slice(&i64::MAX.to_le_bytes());
        assert!(unpack(&bad).is_err());
        // Oblivion data that isn't a classic save.
        let mut not_ess = remastered_ess();
        not_ess[0] = b'X';
        assert!(unpack(&synthetic(&not_ess)).is_err());
    }

    /// Research aid: SAVE_EDITOR_OBR = an Oblivion Remastered `.sav` (needs an Oodle library).
    #[test]
    #[ignore]
    fn real_save() {
        let d = std::fs::read(std::env::var("SAVE_EDITOR_OBR").unwrap()).unwrap();
        let (l, ess) = unpack(&d).unwrap();
        let mut doc = crate::fmt::oblivion::parse(&ess).unwrap();
        println!("{}", serde_json::to_string_pretty(&doc.view).unwrap());
        doc.set("/Character/Gold", serde_json::json!(777_777)).unwrap();
        let out = pack(&l, &doc.to_bytes().unwrap()).unwrap();
        let (_, back) = unpack(&out).unwrap();
        assert_eq!(crate::fmt::oblivion::parse(&back).unwrap().view.pointer("/Character/Gold"), Some(&serde_json::json!(777_777)));
    }
}
