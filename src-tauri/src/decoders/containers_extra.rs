//! Suite des conteneurs : Jedi Fallen Order/Survivor, Ace Combat 8, Subnautica 2,
//! Atomic Heart, Deathloop, Oblivion Remastered, Hogwarts Legacy, Dishonored (UE3),
//! BioShock Infinite, BioShock Remastered (RGMH), CD Projekt RED (Cyberpunk/Witcher 3),
//! XCOM EU/2, Mass Effect LE 1, Cairn (COPECK), FileBundle, Paradox SAV, Larian LSPK/LSF/LSMF,
//! Minecraft Bedrock (.mcworld).
//! Commentaires et messages d'erreur en français ; aucune panique sur données externes.

// ------------------------------------------------------------------ Jedi Fallen Order / Survivor
pub mod jedi {
    use std::io::{Read, Write};
    use std::sync::Arc;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        pub original: Arc<Vec<u8>>,
        size_at: usize,
        count_at: usize,
        start: usize,
        end: usize,
    }

    fn fstring(name: &str) -> Vec<u8> {
        let mut v = ((name.len() + 1) as i32).to_le_bytes().to_vec();
        v.extend_from_slice(name.as_bytes());
        v.push(0);
        v
    }

    fn find(d: &[u8], what: &[u8], from: usize) -> Option<usize> {
        d.get(from..)?.windows(what.len()).position(|w| w == what).map(|i| i + from)
    }

    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !d.starts_with(b"GVAS") || d.len() < 64 {
            return None;
        }
        let name = find(d, &fstring("CompressedActorRecords"), 0)?;
        let mut p = name + fstring("CompressedActorRecords").len();
        if d.get(p..p + fstring("ArrayProperty").len())? != fstring("ArrayProperty").as_slice() {
            return None;
        }
        p += fstring("ArrayProperty").len();
        let size_at = p;
        p += 8;
        if d.get(p..p + fstring("ByteProperty").len())? != fstring("ByteProperty").as_slice() {
            return None;
        }
        p += fstring("ByteProperty").len() + 1;
        let count_at = p;
        let n = u32_at(d, count_at)? as usize;
        let (start, end) = (count_at + 4, count_at + 4 + n);
        if u32_at(d, size_at)? as usize != n + 4 || end > d.len() || d.get(start)? != &0x78 {
            return None;
        }
        let mut inner = Vec::new();
        flate2::read::ZlibDecoder::new(&d[start..end])
            .read_to_end(&mut inner)
            .ok()?;
        if !inner.starts_with(&fstring("ActorRecords"))
            || inner.len() <= 4096
            || !inner[..2048].windows(14).any(|w| w == b"RsActorRecord\0")
        {
            return None;
        }
        Some((
            Packed {
                original: Arc::new(d.to_vec()),
                size_at,
                count_at,
                start,
                end,
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, inner: &[u8]) -> Result<Vec<u8>, String> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
        e.write_all(inner).map_err(|e| e.to_string())?;
        let z = e.finish().map_err(|e| e.to_string())?;
        let o = &p.original;
        let mut out = o[..p.start].to_vec();
        out.extend_from_slice(&z);
        out.extend_from_slice(&o[p.end..]);
        out[p.size_at..p.size_at + 4].copy_from_slice(&(z.len() as u32 + 4).to_le_bytes());
        out[p.count_at..p.count_at + 4].copy_from_slice(&(z.len() as u32).to_le_bytes());
        Ok(out)
    }
}

// ------------------------------------------------------------------ Ace Combat 8
pub mod ac8 {
    use std::sync::Arc;

    const SALT: &str = "XnMVqmFJnH!2";

    fn update(mut c: u32, bytes: impl IntoIterator<Item = u8>) -> u32 {
        c = !c;
        for b in bytes {
            c ^= b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
        }
        !c
    }

    fn checksum(packed: &[u8]) -> u32 {
        let seed = update(0, SALT.chars().flat_map(|c| (c as u32).to_le_bytes()));
        update(seed, packed.iter().copied())
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        pub original: Arc<Vec<u8>>,
        header: usize,
        size_at: usize,
        count_at: usize,
        start: usize,
        end: usize,
        sum_at: usize,
    }

    fn fstring(name: &str) -> Vec<u8> {
        let mut v = ((name.len() + 1) as i32).to_le_bytes().to_vec();
        v.extend_from_slice(name.as_bytes());
        v.push(0);
        v
    }

    fn find(d: &[u8], what: &[u8], from: usize) -> Option<usize> {
        d.get(from..)?.windows(what.len()).position(|w| w == what).map(|i| i + from)
    }

    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !d.starts_with(b"GVAS") || d.len() < 64 {
            return None;
        }
        let header = find(d, &fstring("SavedVersion"), 0)?;
        let name = find(d, &fstring("PackedData"), header)?;
        let (size_at, count_at, start, end) = (name..name + 128).find_map(|p| {
            let s = u32_at(d, p)? as usize;
            let n = u32_at(d, p + 5)? as usize;
            (s >= 4 && n == s - 4 && p + 9 + n <= d.len()).then_some((p, p + 5, p + 9, p + 9 + n))
        })?;
        let tail = fstring("None").len() + 4;
        let sum_at = d.len().checked_sub(tail + 4)?;
        if sum_at < end
            || find(d, &fstring("Checksum"), end).is_none()
            || u32_at(d, sum_at)? != checksum(&d[start..end])
        {
            return None;
        }
        let mut inner = d[..header].to_vec();
        inner.extend_from_slice(&d[start..end]);
        Some((
            Packed {
                original: Arc::new(d.to_vec()),
                header,
                size_at,
                count_at,
                start,
                end,
                sum_at,
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, inner: &[u8]) -> Result<Vec<u8>, String> {
        let packed = inner.get(p.header..).ok_or("En-tête AC8 manquant")?;
        let o = &p.original;
        let mut out = o[..p.start].to_vec();
        out.extend_from_slice(packed);
        out.extend_from_slice(&o[p.end..]);
        let n = packed.len() as u32;
        out[p.size_at..p.size_at + 4].copy_from_slice(&(n + 4).to_le_bytes());
        out[p.count_at..p.count_at + 4].copy_from_slice(&n.to_le_bytes());
        let sum_at = p.sum_at + packed.len() - (p.end - p.start);
        out[sum_at..sum_at + 4].copy_from_slice(&checksum(packed).to_le_bytes());
        Ok(out)
    }
}

// ------------------------------------------------------------------ Subnautica 2
pub mod sn2 {
    const TAG: [u8; 8] = [0xc1, 0x83, 0x2a, 0x9e, 0x22, 0x22, 0x22, 0x22];
    const CHUNK: usize = 131072;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        head: Vec<u8>,
        tail: Vec<u8>,
        size_at: [usize; 3],
        count_at: usize,
        old_len: usize,
    }

    fn i32_at(d: &[u8], at: usize) -> Option<i32> {
        Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn put_i32(d: &mut [u8], at: usize, v: i64) -> Result<(), String> {
        let v = i32::try_from(v).map_err(|_| "La sauvegarde dépasse la taille 32 bits".to_string())?;
        d.get_mut(at..at + 4)
            .ok_or("Structure Subnautica 2 invalide")?
            .copy_from_slice(&v.to_le_bytes());
        Ok(())
    }

    fn fstring(d: &[u8], at: usize) -> Option<(String, usize)> {
        let n = i32_at(d, at)?;
        if n == 0 {
            return Some((String::new(), at + 4));
        }
        if n > 0 {
            let n = n as usize;
            if n > 4096 {
                return None;
            }
            let s = d.get(at + 4..at + 4 + n)?;
            if s[n - 1] != 0 {
                return None;
            }
            Some((s[..n - 1].iter().map(|&c| c as char).collect(), at + 4 + n))
        } else {
            let n = n.unsigned_abs() as usize;
            if n > 4096 {
                return None;
            }
            let s = d.get(at + 4..at + 4 + 2 * n)?;
            let u: Vec<u16> = s
                .chunks(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&x| x != 0)
                .collect();
            Some((String::from_utf16_lossy(&u), at + 4 + 2 * n))
        }
    }

    fn skip_tree(d: &[u8], at: usize, depth: usize) -> Option<usize> {
        if depth > 8 {
            return None;
        }
        let (_, mut p) = fstring(d, at)?;
        let n = i32_at(d, p)?;
        p += 4;
        if !(0..=8).contains(&n) {
            return None;
        }
        for _ in 0..n {
            p = skip_tree(d, p, depth + 1)?;
        }
        Some(p)
    }

    struct Tag {
        name: String,
        size: usize,
        flags: u8,
        payload: usize,
    }

    enum Next {
        End,
        Tag(Tag),
    }

    fn next_tag(d: &[u8], at: usize, end: usize) -> Option<Next> {
        if at >= end {
            return None;
        }
        let (name, p) = fstring(d, at)?;
        if name == "None" {
            return Some(Next::End);
        }
        if name.is_empty() {
            return None;
        }
        let p = skip_tree(d, p, 0)?;
        let size = i32_at(d, p)?;
        let flags = *d.get(p + 4)?;
        let mut q = p + 5;
        if flags & 4 != 0 {
            return None;
        }
        if flags & 1 != 0 {
            q += 4;
        }
        if flags & 2 != 0 {
            q += 16;
        }
        let size = usize::try_from(size).ok()?;
        if q + size > end {
            return None;
        }
        Some(Next::Tag(Tag {
            name,
            size,
            flags,
            payload: q,
        }))
    }

    fn decode(d: &[u8], start: usize, end: usize) -> Result<Vec<u8>, String> {
        let mut jobs: Vec<(&[u8], usize, bool)> = vec![];
        let mut p = start;
        let rd = |at: usize| -> Result<i64, String> {
            Ok(i64::from_le_bytes(
                d.get(at..at + 8).ok_or("Sauvegarde SN2 tronquée")?.try_into().unwrap_or([0; 8]),
            ))
        };
        while p < end {
            if d.get(p..p + 8) != Some(&TAG[..]) {
                return Err("Bloc inattendu dans la sauvegarde SN2".into());
            }
            let chunk = rd(p + 8)?;
            let comp = *d.get(p + 16).ok_or("Sauvegarde SN2 tronquée")?;
            let usum = rd(p + 25)?;
            p += 33;
            if chunk <= 0 || usum < 0 {
                return Err("En-tête de bloc SN2 invalide".into());
            }
            let n = ((usum + chunk - 1) / chunk) as usize;
            let mut sizes = vec![];
            for _ in 0..n {
                sizes.push((rd(p)? as usize, rd(p + 8)? as usize));
                p += 16;
            }
            for (c, u) in sizes {
                jobs.push((d.get(p..p + c).ok_or("Sauvegarde SN2 tronquée")?, u, comp == 2));
                p += c;
            }
        }
        let out = crate::par::map(&jobs, |(src, u, packed)| {
            if *packed {
                crate::oodle::decompress(src, *u)
            } else {
                Some(src.to_vec())
            }
        });
        let mut all = Vec::with_capacity(jobs.iter().map(|j| j.1).sum());
        for o in out {
            all.extend(o.ok_or("Impossible de décompresser Subnautica 2 (Oodle requis)")?);
        }
        Ok(all)
    }

    fn encode(stream: &[u8]) -> Result<Vec<u8>, String> {
        let pieces: Vec<&[u8]> = stream.chunks(CHUNK).collect();
        let packed = crate::par::map(&pieces, |p| {
            let c = crate::oodle::compress(p)?;
            (crate::oodle::decompress(&c, p.len())? == *p).then_some(c)
        });
        let mut out = vec![];
        for (p, c) in pieces.iter().zip(packed) {
            let c = c.ok_or("Impossible de recompresser Subnautica 2 (Oodle requis)")?;
            out.extend(TAG);
            out.extend((CHUNK as i64).to_le_bytes());
            out.push(2);
            for _ in 0..2 {
                out.extend((c.len() as i64).to_le_bytes());
                out.extend((p.len() as i64).to_le_bytes());
            }
            out.extend(c);
        }
        Ok(out)
    }

    pub fn unpack(data: &[u8]) -> Result<(Layout, Vec<u8>), String> {
        if !data.starts_with(b"GSWU") {
            return Err("Pas une sauvegarde Subnautica 2".into());
        }
        let marker: &[u8] = b"\x0e\x00\x00\x00ContainerInfo\x00";
        let top = data
            .windows(marker.len())
            .position(|w| w == marker)
            .ok_or("Pas une sauvegarde Subnautica 2")?;
        let end = data.len();
        let mut p = top;
        let ss = loop {
            match next_tag(data, p, end).ok_or("Structure SN2 illisible")? {
                Next::End => return Err("Aucun slot dans la sauvegarde SN2".into()),
                Next::Tag(t) if t.name == "SerializedSaveGames" => break t,
                Next::Tag(t) => p = t.payload + t.size,
            }
        };
        let mut q = ss.payload + 4;
        let mut gd = None;
        loop {
            match next_tag(data, q, ss.payload + ss.size).ok_or("Structure SN2 illisible")? {
                Next::End => break,
                Next::Tag(t) => {
                    q = t.payload + t.size;
                    if t.name == "GameData" {
                        gd = Some(t);
                        break;
                    }
                }
            }
        }
        let gd = gd.ok_or("Section GameData introuvable dans SN2")?;
        let mut r = gd.payload;
        let dt = loop {
            match next_tag(data, r, gd.payload + gd.size).ok_or("Structure SN2 illisible")? {
                Next::End => return Err("Section Data introuvable dans SN2".into()),
                Next::Tag(t) if t.name == "Data" => break t,
                Next::Tag(t) => r = t.payload + t.size,
            }
        };
        if [ss.flags, gd.flags, dt.flags].iter().any(|f| *f != 0) {
            return Err("Indicateurs de propriété SN2 inattendus".into());
        }
        let count = i32_at(data, dt.payload).filter(|c| *c >= 0).ok_or("Taille Data invalide")? as usize;
        let s = dt.payload + 4;
        let e = s + count;
        if e > data.len() {
            return Err("Données SN2 tronquées".into());
        }
        let stream = decode(data, s, e)?;
        let layout = Layout {
            head: data[..s].to_vec(),
            tail: data[e..].to_vec(),
            size_at: [ss.payload - 5, gd.payload - 5, dt.payload - 5],
            count_at: dt.payload,
            old_len: count,
        };
        Ok((layout, stream))
    }

    pub fn pack(l: &Layout, stream: &[u8]) -> Result<Vec<u8>, String> {
        let blocks = encode(stream)?;
        let delta = blocks.len() as i64 - l.old_len as i64;
        let mut head = l.head.clone();
        for at in l.size_at {
            let old = i32_at(&head, at).ok_or("Structure SN2 invalide")?;
            put_i32(&mut head, at, i64::from(old) + delta)?;
        }
        put_i32(&mut head, l.count_at, blocks.len() as i64)?;
        head.extend(blocks);
        head.extend(&l.tail);
        Ok(head)
    }
}

// ------------------------------------------------------------------ Atomic Heart & Deathloop
pub mod atomic_heart {
    use sha1::{Digest, Sha1};

    const MARKER: &[u8] = b"/Script/SaveExtension.SlotData";
    const TAG: i64 = 0x9E2A_83C1;
    const CHUNK: usize = 131_072;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        head: Vec<u8>,
        zlib: bool,
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() > 4096
            && d.starts_with(&[1, 0, 0, 0, 2, 0, 0, 0])
            && d[..4096.min(d.len())]
                .windows(30)
                .any(|w| w == b"/Script/SaveExtension.SlotInfo")
    }

    fn i64_at(d: &[u8], at: usize) -> Option<i64> {
        Some(i64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?))
    }

    fn start(d: &[u8]) -> Option<usize> {
        let m = d.windows(MARKER.len()).position(|w| w == MARKER)? + MARKER.len() + 1;
        let name = b"\x06\x00\x00\x00Oodle\x00";
        (d.get(m..m + name.len())? == name).then_some(m + name.len())
    }

    fn start_zlib(d: &[u8]) -> Option<usize> {
        let m = d.windows(MARKER.len()).position(|w| w == MARKER)? + MARKER.len() + 1;
        let at = m + 4;
        let total = u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize;
        (d.get(m..m + 4)? != b"\x06\x00\x00\x00"
            && at.checked_add(4 + total)? == d.len()
            && i64_at(d, at + 4) == Some(TAG))
        .then_some(at)
    }

    fn split_blocks(d: &[u8], first: usize, end: usize) -> Result<Vec<(&[u8], usize)>, String> {
        let mut blocks: Vec<(&[u8], usize)> = vec![];
        let mut p = first;
        while p < end {
            let (Some(tag), Some(size), Some(sc), Some(su), Some(cc), Some(cu)) = (
                i64_at(d, p),
                i64_at(d, p + 8),
                i64_at(d, p + 16),
                i64_at(d, p + 24),
                i64_at(d, p + 32),
                i64_at(d, p + 40),
            ) else {
                return Err("Bloc Atomic Heart tronqué".into());
            };
            if tag != TAG
                || size != CHUNK as i64
                || sc != cc
                || su != cu
                || cc < 0
                || !(0..=CHUNK as i64).contains(&cu)
            {
                return Err("En-tête de bloc Atomic Heart inattendu".into());
            }
            let body = d
                .get(p + 48..p + 48 + cc as usize)
                .filter(|_| p + 48 + cc as usize <= end)
                .ok_or("Bloc Atomic Heart tronqué")?;
            blocks.push((body, cu as usize));
            p += 48 + cc as usize;
        }
        Ok(blocks)
    }

    fn zlib_unpack(b: &[u8], n: usize) -> Option<Vec<u8>> {
        use std::io::Read;
        let mut out = Vec::with_capacity(n);
        flate2::read::ZlibDecoder::new(b).take(n as u64 + 1).read_to_end(&mut out).ok()?;
        (out.len() == n).then_some(out)
    }

    fn zlib_pack(b: &[u8]) -> Option<Vec<u8>> {
        use std::io::Write;
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(b).ok()?;
        e.finish().ok()
    }

    pub fn unpack(d: &[u8]) -> Result<(Layout, Vec<u8>), String> {
        if !looks(d) {
            return Err("Pas une sauvegarde Atomic Heart".into());
        }
        if let Some(at) = start_zlib(d) {
            let blocks = split_blocks(d, at + 4, d.len())?;
            let mut out = Vec::with_capacity(blocks.len() * CHUNK);
            for b in crate::par::map(&blocks, |&(b, n)| zlib_unpack(b, n)) {
                out.extend(b.ok_or("Bloc zlib Atomic Heart endommagé")?);
            }
            return Ok((
                Layout {
                    head: d[..at].to_vec(),
                    zlib: true,
                },
                out,
            ));
        }
        let at = start(d).ok_or("Structure Atomic Heart non reconnue")?;
        let total = u32::from_le_bytes(d.get(at..at + 4).ok_or("Tronqué")?.try_into().unwrap_or([0; 4])) as usize;
        let first = at + 4;
        let end = first
            .checked_add(total)
            .filter(|&e| e + 20 == d.len())
            .ok_or("Longueur des blocs Atomic Heart invalide")?;
        if Sha1::digest(&d[..end]).as_slice() != &d[end..] {
            return Err("Empreinte SHA-1 Atomic Heart invalide".into());
        }
        let blocks = split_blocks(d, first, end)?;
        let mut out = Vec::with_capacity(blocks.len() * CHUNK);
        for b in crate::par::map(&blocks, |&(b, n)| crate::oodle::decompress(b, n)) {
            out.extend(b.ok_or("Impossible de décompresser Atomic Heart (Oodle requis)")?);
        }
        Ok((
            Layout {
                head: d[..at].to_vec(),
                zlib: false,
            },
            out,
        ))
    }

    pub fn pack(l: &Layout, stream: &[u8]) -> Result<Vec<u8>, String> {
        let parts: Vec<&[u8]> = stream.chunks(CHUNK).collect();
        let mut blocks = vec![];
        if l.zlib {
            for p in crate::par::map(&parts, |p| zlib_pack(p)) {
                blocks.push(p.ok_or("Échec de recompression zlib")?);
            }
        } else {
            for p in crate::par::map(&parts, |p| crate::oodle::compress(p)) {
                blocks.push(p.ok_or("Impossible de recompresser Atomic Heart (Oodle requis)")?);
            }
        }
        let mut body = vec![];
        for (raw, packed) in parts.iter().zip(&blocks) {
            for v in [
                TAG,
                CHUNK as i64,
                packed.len() as i64,
                raw.len() as i64,
                packed.len() as i64,
                raw.len() as i64,
            ] {
                body.extend(v.to_le_bytes());
            }
            body.extend(packed);
        }
        let mut out = l.head.clone();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        if !l.zlib {
            let sum = Sha1::digest(&out);
            out.extend(sum);
        }
        Ok(out)
    }
}

pub mod deathloop {
    use md5::{Digest, Md5};

    const HEAD: usize = 0x58;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        mid: Vec<u8>,
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() > HEAD && &d[4..8] == b"SAVE" && &d[0x4C..0x50] == b"OOD\0"
    }

    pub fn checksum(body: &[u8]) -> u32 {
        let m = Md5::digest(body);
        m.chunks(4)
            .fold(0, |a, c| a ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
    }

    pub fn unpack(d: &[u8]) -> Result<(Layout, Vec<u8>), String> {
        if !looks(d) {
            return Err("Pas une sauvegarde Deathloop".into());
        }
        if u32::from_le_bytes(d[..4].try_into().unwrap_or([0; 4])) != checksum(&d[4..]) {
            return Err("Somme de contrôle Deathloop invalide".into());
        }
        let raw = u32::from_le_bytes(d[0x54..0x58].try_into().unwrap_or([0; 4])) as usize;
        if raw == 0 || raw > 256 << 20 {
            return Err("Taille inattendue dans la sauvegarde Deathloop".into());
        }
        let out = crate::oodle::decompress(&d[HEAD..], raw)
            .ok_or("Impossible de décompresser Deathloop (Oodle requis)")?;
        Ok((Layout { mid: d[4..0x54].to_vec() }, out))
    }

    pub fn pack(l: &Layout, json: &[u8]) -> Result<Vec<u8>, String> {
        let packed = crate::oodle::compress(json)
            .ok_or("Impossible de recompresser Deathloop (Oodle requis)")?;
        let mut body = l.mid.clone();
        body.extend((json.len() as u32).to_le_bytes());
        body.extend(packed);
        let mut out = checksum(&body).to_le_bytes().to_vec();
        out.extend(body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Oblivion Remastered & Hogwarts Legacy
pub mod oblivion_remastered {
    const TAG: u64 = 0x2222_2222_9E2A_83C1;
    const CHUNK: usize = 0x20000;
    const OODLE: u8 = 2;
    const CLASS: &[u8] = b"/Script/Altar.VAltarSaveContainer";
    const MAX_RAW: usize = 512 << 20;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        outer_head: Vec<u8>,
        size_at: usize,
        count_at: usize,
        outer_tail: Vec<u8>,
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
        if *d.get(q)? != 0 {
            return None;
        }
        let count_at = q + 1;
        let len = u32_at(d, count_at)? as usize;
        let data_at = count_at + 4;
        (size == len + 4 && data_at.checked_add(len)? <= d.len()).then_some(ByteArray {
            size_at,
            count_at,
            data_at,
            len,
        })
    }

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

    fn decode(d: &[u8]) -> Result<Vec<u8>, String> {
        let mut chunks: Vec<(&[u8], usize)> = vec![];
        let mut total = 0usize;
        let mut p = 0;
        while p < d.len() {
            let cut = || "Données Oblivion Remastered tronquées".to_string();
            if i64_at(d, p).ok_or_else(cut)? as u64 != TAG {
                return Err("En-tête de bloc Oblivion Remastered inattendu".into());
            }
            let chunk = i64_at(d, p + 8).ok_or_else(cut)?;
            if *d.get(p + 16).ok_or_else(cut)? != OODLE {
                return Err("Compresseur inconnu dans Oblivion Remastered".into());
            }
            let (sc, su) = (i64_at(d, p + 17).ok_or_else(cut)?, i64_at(d, p + 25).ok_or_else(cut)?);
            if !(1..=0x100_0000).contains(&chunk) || su < 0 || sc < 0 || su as usize > MAX_RAW - total {
                return Err("Tailles de blocs impossibles dans Oblivion Remastered".into());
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
                    return Err("Tailles de chunks invalides dans Oblivion Remastered".into());
                }
                sizes.push((c as usize, u as usize));
            }
            p += 16 * n;
            if sizes.iter().map(|s| s.0).sum::<usize>() != sc as usize
                || sizes.iter().map(|s| s.1).sum::<usize>() != su as usize
            {
                return Err("Sommes de tailles incohérentes dans Oblivion Remastered".into());
            }
            for (c, u) in sizes {
                chunks.push((d.get(p..p + c).ok_or_else(cut)?, u));
                p += c;
            }
            total += su as usize;
        }
        let mut out = Vec::with_capacity(total);
        for b in crate::par::map(&chunks, |&(b, n)| unpack_chunk(b, n)) {
            let b = b.ok_or("Impossible de décompresser Oblivion Remastered (Oodle requis)")?;
            out.extend(b);
        }
        Ok(out)
    }

    fn encode(payload: &[u8]) -> Vec<u8> {
        let parts: Vec<&[u8]> = payload.chunks(CHUNK).collect();
        let packed = crate::par::map(&parts, |p| stored(p));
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

    pub fn unpack(d: &[u8]) -> Result<(Layout, Vec<u8>), String> {
        if !looks(d) {
            return Err("Pas une sauvegarde Oblivion Remastered".into());
        }
        let outer = byte_array(d, "AltarSaveData").ok_or("AltarSaveData introuvable")?;
        let payload = decode(&d[outer.data_at..outer.data_at + outer.len])?;
        if u32_at(&payload, 0).map(|n| n as usize) != Some(payload.len().wrapping_sub(4))
            || !payload[4..].starts_with(b"GVAS")
        {
            return Err("Payload GVAS interne Oblivion Remastered invalide".into());
        }
        let ess = byte_array(&payload, "OblivionData").ok_or("OblivionData introuvable")?;
        let body = &payload[ess.data_at..ess.data_at + ess.len];
        if !body.starts_with(b"TES4SAVEGAME") {
            return Err("Flux TES4SAVEGAME Oblivion invalide".into());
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
            return Err("La taille des données Oblivion ne peut pas changer".into());
        }
        let mut payload = Vec::with_capacity(l.inner_head.len() + ess.len() + l.inner_tail.len());
        payload.extend(&l.inner_head);
        payload.extend(ess);
        payload.extend(&l.inner_tail);
        let body = encode(&payload);
        let len = u32::try_from(body.len() + 4).map_err(|_| "Sauvegarde trop volumineuse".to_string())?;
        let mut out = l.outer_head.clone();
        out[l.size_at..l.size_at + 4].copy_from_slice(&len.to_le_bytes());
        out[l.count_at..l.count_at + 4].copy_from_slice(&(len - 4).to_le_bytes());
        out.extend(body);
        out.extend(&l.outer_tail);
        Ok(out)
    }
}

pub mod hogwarts {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub head: Vec<u8>,
        pub size_at: usize,
        pub count_at: usize,
        pub tail: Vec<u8>,
        pub block: u64,
    }

    pub fn open(data: &[u8]) -> Option<(Layout, Vec<u8>)> {
        const NAME: &[u8] = b"\x11\x00\x00\x00RawDatabaseImage\x00";
        const TYPE: &[u8] = b"\x0e\x00\x00\x00ArrayProperty\x00";
        const INNER: &[u8] = b"\x0d\x00\x00\x00ByteProperty\x00";
        if !data.starts_with(b"GVAS") {
            return None;
        }
        let at = data.windows(NAME.len()).position(|w| w == NAME)? + NAME.len();
        if data.get(at..at + TYPE.len())? != TYPE {
            return None;
        }
        let size_at = at + TYPE.len();
        let p = size_at + 8;
        if data.get(p..p + INNER.len())? != INNER {
            return None;
        }
        let count_at = p + INNER.len() + 1;
        let count = u32::from_le_bytes(data.get(count_at..count_at + 4)?.try_into().ok()?) as usize;
        let start = count_at + 4;
        let end = start.checked_add(count).filter(|&e| e <= data.len())?;
        if data[start..end].starts_with(b"SQLite format 3\0") {
            return Some((
                Layout {
                    head: data[..start].to_vec(),
                    size_at,
                    count_at,
                    tail: data[end..].to_vec(),
                    block: 0,
                },
                data[start..end].to_vec(),
            ));
        }
        let u64_at = |o: usize| {
            data.get(o..o + 8)
                .and_then(|b| b.try_into().ok())
                .map(u64::from_le_bytes)
        };
        let mut q = start;
        let mut parts = vec![];
        let mut block = 0;
        while q < end {
            if u64_at(q)? != 0x9E2A_83C1 {
                return None;
            }
            block = u64_at(q + 8).filter(|&b| b != 0)?;
            let (c, u) = (u64_at(q + 16)? as usize, u64_at(q + 24)? as usize);
            if u64_at(q + 32)? as usize != c || u64_at(q + 40)? as usize != u {
                return None;
            }
            parts.push((data.get(q + 48..q + 48 + c)?, u));
            q += 48 + c;
        }
        if q != end || parts.is_empty() {
            return None;
        }
        let mut inner = Vec::new();
        for b in crate::par::map(&parts, |&(b, u)| crate::oodle::decompress(b, u)) {
            inner.extend(b?);
        }
        let n = u32::from_le_bytes(inner.get(4..8)?.try_into().ok()?) as usize;
        let db = inner.get(8..8 + n)?.to_vec();
        if !db.starts_with(b"SQLite format 3\0") {
            return None;
        }
        Some((
            Layout {
                head: data[..start].to_vec(),
                size_at,
                count_at,
                tail: data[end..].to_vec(),
                block,
            },
            db,
        ))
    }

    pub fn pack(l: &Layout, data: &[u8]) -> Result<Vec<u8>, String> {
        if l.block == 0 {
            let mut out = l.head.clone();
            let n32 = u32::try_from(data.len()).map_err(|_| "Base Hogwarts trop volumineuse".to_string())?;
            out[l.count_at..l.count_at + 4].copy_from_slice(&n32.to_le_bytes());
            out[l.size_at..l.size_at + 8].copy_from_slice(&((data.len() + 4) as u64).to_le_bytes());
            out.extend_from_slice(data);
            out.extend_from_slice(&l.tail);
            return Ok(out);
        }
        let mut inner = ((data.len() + 4) as u32).to_le_bytes().to_vec();
        inner.extend((data.len() as u32).to_le_bytes());
        inner.extend_from_slice(data);
        let parts: Vec<&[u8]> = inner.chunks(l.block as usize).collect();
        let packed = crate::par::map(&parts, |p| crate::oodle::compress(p));
        let mut arr = Vec::with_capacity(inner.len() / 3);
        for (c, p) in packed.into_iter().zip(&parts) {
            let c = c.ok_or("Impossible de recompresser la base Hogwarts Legacy (Oodle requis)")?;
            for v in [
                0x9E2A_83C1u64,
                l.block,
                c.len() as u64,
                p.len() as u64,
                c.len() as u64,
                p.len() as u64,
            ] {
                arr.extend(v.to_le_bytes());
            }
            arr.extend(c);
        }
        let mut out = l.head.clone();
        out[l.count_at..l.count_at + 4].copy_from_slice(&(arr.len() as u32).to_le_bytes());
        out[l.size_at..l.size_at + 8].copy_from_slice(&((arr.len() + 4) as u64).to_le_bytes());
        out.extend(arr);
        out.extend_from_slice(&l.tail);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Dishonored, BioShock Infinite, BioShock Remastered (RGMH)
pub mod ue3pkg {
    use std::io::{Read, Write};

    const MAGIC: [u8; 4] = [0xC1, 0x83, 0x2A, 0x9E];

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        head: Vec<u8>,
        sections: Vec<Vec<(usize, usize)>>,
        tail: Vec<u8>,
    }

    fn u32_at(d: &[u8], o: usize) -> Option<usize> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
    }

    fn chunk(d: &[u8], i: usize) -> Option<(Vec<u8>, usize, usize)> {
        if d.get(i..i + 4)? != MAGIC {
            return None;
        }
        let (bs, packed, raw) = (u32_at(d, i + 4)?, u32_at(d, i + 8)?, u32_at(d, i + 12)?);
        if bs == 0 || raw > 64 << 20 {
            return None;
        }
        let n = raw.div_ceil(bs).max(1);
        let mut q = i + 16 + 8 * n;
        let end = q.checked_add(packed).filter(|&e| e <= d.len())?;
        let mut out = Vec::with_capacity(raw);
        for k in 0..n {
            let (c, r) = (u32_at(d, i + 16 + 8 * k)?, u32_at(d, i + 20 + 8 * k)?);
            let before = out.len();
            flate2::read::ZlibDecoder::new(d.get(q..q + c)?).read_to_end(&mut out).ok()?;
            if out.len() - before != r {
                return None;
            }
            q += c;
        }
        (q == end && out.len() == raw).then_some((out, bs, end))
    }

    pub fn unpack(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        let first = d.get(..256.min(d.len()))?.windows(4).position(|w| w == MAGIC)?;
        let mut p = first.checked_sub(4)?;
        let head = d[..p].to_vec();
        let mut view = Vec::with_capacity(d.len() * 4);
        let mut sections = Vec::new();
        while d.get(p + 4..p + 8) == Some(&MAGIC[..]) {
            let len = u32_at(d, p)?;
            let stop = (p + 4).checked_add(len)?;
            let mut at = p + 4;
            let mut list = Vec::new();
            while at < stop {
                let (raw, bs, end) = chunk(d, at)?;
                list.push((raw.len(), bs));
                view.extend(raw);
                at = end;
            }
            if at != stop {
                return None;
            }
            sections.push(list);
            p = stop;
        }
        (!sections.is_empty()).then(|| (Layout { head, sections, tail: d[p..].to_vec() }, view))
    }

    fn pack_chunk(data: &[u8], bs: usize, out: &mut Vec<u8>) -> Result<(), String> {
        let mut blocks: Vec<Vec<u8>> = Vec::new();
        for b in data.chunks(bs.max(1)) {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(b).map_err(|e| e.to_string())?;
            blocks.push(z.finish().map_err(|e| e.to_string())?);
        }
        if blocks.is_empty() {
            let empty = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default())
                .finish()
                .map_err(|e| e.to_string())?;
            blocks.push(empty);
        }
        let packed: usize = blocks.iter().map(Vec::len).sum();
        out.extend(MAGIC);
        for v in [bs, packed, data.len()] {
            out.extend((v as u32).to_le_bytes());
        }
        for (k, b) in blocks.iter().enumerate() {
            out.extend((b.len() as u32).to_le_bytes());
            out.extend((data.len().saturating_sub(k * bs).min(bs) as u32).to_le_bytes());
        }
        blocks.iter().for_each(|b| out.extend(b));
        Ok(())
    }

    pub fn pack(l: &Layout, view: &[u8]) -> Result<Vec<u8>, String> {
        let total: usize = l.sections.iter().flatten().map(|c| c.0).sum();
        if total != view.len() {
            return Err("La taille des données UE3 ne peut pas changer".into());
        }
        let mut out = l.head.clone();
        let mut p = 0;
        for list in &l.sections {
            let at = out.len();
            out.extend([0u8; 4]);
            for &(raw, bs) in list {
                pack_chunk(&view[p..p + raw], bs, &mut out)?;
                p += raw;
            }
            let len = (out.len() - at - 4) as u32;
            out[at..at + 4].copy_from_slice(&len.to_le_bytes());
        }
        out.extend_from_slice(&l.tail);
        Ok(out)
    }
}

pub mod bioshock {
    use md5::Digest;
    use std::io::{Read, Write};

    const MAGIC: [u8; 4] = [0xC1, 0x83, 0x2A, 0x9E];
    pub type Chunks = Vec<(usize, usize, usize)>;

    fn u32_at(d: &[u8], o: usize) -> Option<usize> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
    }

    fn chunk(d: &[u8], i: usize) -> Option<(Vec<u8>, usize, usize)> {
        let len = u32_at(d, i.checked_sub(4)?)?;
        let (bs, packed, raw) = (u32_at(d, i + 4)?, u32_at(d, i + 8)?, u32_at(d, i + 12)?);
        if bs == 0 || raw > 64 << 20 {
            return None;
        }
        let n = raw.div_ceil(bs).max(1);
        if len != 16 + 8 * n + packed || i + len > d.len() {
            return None;
        }
        let mut q = i + 16 + 8 * n;
        let mut out = Vec::with_capacity(raw);
        for k in 0..n {
            let (c, r) = (u32_at(d, i + 16 + 8 * k)?, u32_at(d, i + 20 + 8 * k)?);
            let before = out.len();
            flate2::read::ZlibDecoder::new(d.get(q..q + c)?).read_to_end(&mut out).ok()?;
            if out.len() - before != r {
                return None;
            }
            q += c;
        }
        (out.len() == raw).then_some((out, bs, i + len))
    }

    pub fn unpack(d: &[u8]) -> Option<(Chunks, Vec<u8>)> {
        if d.len() < 64 || md5::Md5::digest(&d[16..])[..] != d[..16] {
            return None;
        }
        let mut view = Vec::with_capacity(d.len() * 4);
        let mut chunks = Vec::new();
        let mut p = 16;
        let mut q = 16;
        while let Some(i) = d[q..].windows(4).position(|w| w == MAGIC).map(|i| i + q) {
            q = i + 4;
            let Some((raw, bs, end)) = chunk(d, i) else { continue };
            view.extend(&d[p..i - 4]);
            chunks.push((view.len(), raw.len(), bs));
            view.extend(raw);
            p = end;
            q = end;
        }
        if chunks.is_empty() {
            return None;
        }
        view.extend(&d[p..]);
        Some((chunks, view))
    }

    pub fn pack(chunks: &Chunks, view: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; 16];
        let mut p = 0;
        for &(at, raw, bs) in chunks {
            if at + raw > view.len() || at < p {
                return Err("La taille des données BioShock Infinite ne peut pas changer".into());
            }
            out.extend(&view[p..at]);
            let data = &view[at..at + raw];
            let mut blocks: Vec<Vec<u8>> = Vec::new();
            for b in data.chunks(bs.max(1)) {
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                z.write_all(b).map_err(|e| e.to_string())?;
                blocks.push(z.finish().map_err(|e| e.to_string())?);
            }
            if blocks.is_empty() {
                blocks.push(
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default())
                        .finish()
                        .map_err(|e| e.to_string())?,
                );
            }
            let packed: usize = blocks.iter().map(Vec::len).sum();
            out.extend(((16 + 8 * blocks.len() + packed) as u32).to_le_bytes());
            out.extend(MAGIC);
            for v in [bs, packed, raw] {
                out.extend((v as u32).to_le_bytes());
            }
            for (k, b) in blocks.iter().enumerate() {
                out.extend((b.len() as u32).to_le_bytes());
                out.extend((data.len().saturating_sub(k * bs).min(bs) as u32).to_le_bytes());
            }
            blocks.iter().for_each(|b| out.extend(b));
            p = at + raw;
        }
        out.extend(&view[p..]);
        let sum = md5::Md5::digest(&out[16..]);
        out[..16].copy_from_slice(&sum);
        Ok(out)
    }
}

pub mod rgmh {
    use std::io::{Read, Write};

    pub type Blocks = Vec<(usize, usize, usize, usize)>;

    pub fn looks(d: &[u8]) -> bool {
        let ds2_title: Vec<u8> = "Dead Space 2".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let is_ds2 = d.len() > 0x2a00
            && d.starts_with(b"RGMH")
            && d.get(0x28..0x28 + ds2_title.len()) == Some(&ds2_title[..])
            && d.get(0x2a3c..0x2a40) == Some(&b"20CM"[..]);
        d.len() > 0x2100 && d.starts_with(b"RGMH") && !is_ds2
    }

    fn inflate_exact(z: &[u8]) -> Option<Vec<u8>> {
        let mut dec = flate2::read::ZlibDecoder::new(z);
        let mut out = Vec::new();
        dec.read_to_end(&mut out).ok()?;
        let used = dec.total_in() as usize;
        (used >= z.len().min(8) && z[used..].iter().all(|&b| b == 0)).then_some(out)
    }

    pub fn unpack(d: &[u8]) -> Option<(Blocks, Vec<u8>)> {
        if !looks(d) {
            return None;
        }
        let mut view = Vec::with_capacity(d.len() * 3);
        let mut blocks = Vec::new();
        let mut p = 0;
        let mut q = 0x2028;
        while q + 6 < d.len() {
            if d[q] == 0x78 && matches!(d[q + 1], 0x01 | 0x5e | 0x9c | 0xda) && q >= 4 {
                let len = u32::from_le_bytes(d[q - 4..q].try_into().unwrap_or([0; 4])) as usize;
                if len > 2 && q.checked_add(len).is_some_and(|end| end <= d.len()) {
                    if let Some(raw) = inflate_exact(&d[q..q + len]) {
                        view.extend(&d[p..q]);
                        blocks.push((q, len, view.len(), raw.len()));
                        view.extend(raw);
                        q += len;
                        p = q;
                        continue;
                    }
                }
            }
            q += 1;
        }
        view.extend(&d[p..]);
        (!blocks.is_empty()).then_some((blocks, view))
    }

    pub fn pack_from(original: &[u8], blocks: &Blocks, view: &[u8]) -> Result<Vec<u8>, String> {
        let (_, old) = unpack(original).ok_or("La sauvegarde RGMH originale est illisible")?;
        let mut out = Vec::with_capacity(original.len());
        let mut v = 0;
        for &(at, space, from, raw) in blocks {
            if from < v || from + raw > view.len() {
                return Err("La taille des données BioShock Remastered ne peut pas changer".into());
            }
            out.extend(&view[v..from]);
            if out.len() != at {
                return Err("Décalage de bloc BioShock Remastered interdit".into());
            }
            let data = &view[from..from + raw];
            if old.get(from..from + raw) == Some(data) {
                out.extend(&original[at..at + space]);
            } else {
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
                z.write_all(data).map_err(|e| e.to_string())?;
                let mut z = z.finish().map_err(|e| e.to_string())?;
                if z.len() > space {
                    return Err("La modification dépasse l'espace réservé du bloc BioShock".into());
                }
                z.resize(space, 0);
                out.extend(z);
            }
            v = from + raw;
        }
        out.extend(&view[v..]);
        Ok(out)
    }
}

// ------------------------------------------------------------------ CDPR (Cyberpunk / TW3), XCOM, ME1LE
pub mod cdpr {
    pub fn open(data: &[u8]) -> Option<(Vec<u8>, usize, Vec<u32>, Vec<u8>, bool, Vec<u8>)> {
        let fzlc = data[..data.len().min(64)].windows(4).position(|w| w == b"FZLC")?;
        let u = |o: usize| {
            data.get(o..o + 4)
                .and_then(|b| b.try_into().ok())
                .map(|a| u32::from_le_bytes(a) as usize)
        };
        let n = u(fzlc + 4)?;
        let start = u(fzlc + 8)?;
        if n == 0 || n > 4096 || start > data.len() || fzlc + 12 + 12 * n > start {
            return None;
        }
        let mut at = start;
        let mut parts = vec![];
        let mut sizes = vec![];
        for k in 0..n {
            let (c, un) = (u(fzlc + 12 + 12 * k)?, u(fzlc + 16 + 12 * k)?);
            let chunk = data.get(at..at + c)?;
            parts.push((if chunk.starts_with(b"4ZLX") { chunk.get(8..)? } else { chunk }, un));
            sizes.push(un as u32);
            at += c;
            if k + 1 < n && u(fzlc + 20 + 12 * k)? != at {
                return None;
            }
        }
        let mut plain = Vec::new();
        for c in crate::par::map(&parts, |&(body, un)| lz4_flex::block::decompress(body, un).ok()) {
            plain.extend(c?);
        }
        let tagged = data[start..].starts_with(b"4ZLX");
        Some((
            data[..start].to_vec(),
            fzlc,
            sizes,
            data[at..].to_vec(),
            tagged,
            plain,
        ))
    }

    pub fn pack(
        prefix: &[u8],
        fzlc: usize,
        sizes: &[u32],
        footer: &[u8],
        tagged: bool,
        data: &[u8],
    ) -> Result<Vec<u8>, String> {
        if data.len() != sizes.iter().map(|&n| n as usize).sum::<usize>() {
            return Err("La taille des données CDPR ne peut pas changer".into());
        }
        let mut out = prefix.to_vec();
        let mut at = 0;
        let parts: Vec<(usize, u32)> = sizes
            .iter()
            .map(|&n| {
                let from = at;
                at += n as usize;
                (from, n)
            })
            .collect();
        let chunks = crate::par::map(&parts, |&(from, n)| {
            let mut chunk = if tagged {
                [&b"4ZLX"[..], &n.to_le_bytes()].concat()
            } else {
                vec![]
            };
            chunk.extend(lz4_flex::block::compress(&data[from..from + n as usize]));
            chunk
        });
        let mut end = out.len();
        for (k, chunk) in chunks.into_iter().enumerate() {
            end += chunk.len();
            let e = fzlc + 12 + 12 * k;
            out[e..e + 4].copy_from_slice(&(chunk.len() as u32).to_le_bytes());
            if k + 1 < sizes.len() {
                out[e + 8..e + 12].copy_from_slice(&(end as u32).to_le_bytes());
            }
            out.extend(chunk);
        }
        let mut tail = footer.to_vec();
        if tail.len() >= 8 && tail.ends_with(b"ENOD") {
            if let Some(pos) = tail.windows(4).position(|w| w == b"EDON") {
                let n = tail.len();
                tail[n - 8..n - 4].copy_from_slice(&((out.len() + pos) as u32).to_le_bytes());
            }
        }
        out.extend_from_slice(&tail);
        Ok(out)
    }
}

pub mod xcom_me {
    use crate::decoders::common::crc32_bzip2;
    use std::io::{Read, Write};

    pub fn open_me1le(data: &[u8]) -> Option<(u32, Vec<u8>)> {
        let u = |o: usize| {
            data.get(o..o + 4)
                .and_then(|b| b.try_into().ok())
                .map(|a| u32::from_le_bytes(a) as usize)
        };
        if u(0)? != 0x9E2A_83C1 || data.len() < 40 {
            return None;
        }
        let (bs, cs, us) = (u(4)?, u(8)?, u(12)?);
        if bs == 0 || us == 0 {
            return None;
        }
        let n = us.div_ceil(bs);
        let mut at = 16 + 8 * n;
        if at + cs + 12 != data.len() || u(data.len() - 4)? != us || u(data.len() - 8)? != 1 {
            return None;
        }
        if crc32_bzip2(&data[..data.len() - 12]) as usize != u(data.len() - 12)? {
            return None;
        }
        let mut plain = Vec::with_capacity(us);
        for i in 0..n {
            let c = u(16 + 8 * i)?;
            let mut d = flate2::read::ZlibDecoder::new(data.get(at..at + c)?);
            d.read_to_end(&mut plain).ok()?;
            at += c;
        }
        (plain.len() == us).then_some((bs as u32, plain))
    }

    pub fn pack_me1le(block: u32, data: &[u8]) -> Result<Vec<u8>, String> {
        let bs = (block as usize).max(1);
        let parts: Vec<&[u8]> = data.chunks(bs).collect();
        let packed = crate::par::map(&parts, |p| {
            let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(p).map_err(|e| e.to_string())?;
            e.finish().map_err(|e| e.to_string())
        });
        let mut table = Vec::new();
        let mut body = Vec::new();
        for (c, p) in packed.into_iter().zip(&parts) {
            let c = c?;
            table.extend((c.len() as u32).to_le_bytes());
            table.extend((p.len() as u32).to_le_bytes());
            body.extend(c);
        }
        let mut out = Vec::with_capacity(body.len() + 64);
        for v in [0x9E2A_83C1u32, block, body.len() as u32, data.len() as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend(table);
        out.extend(body);
        let crc = crc32_bzip2(&out);
        out.extend(crc.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        Ok(out)
    }

    pub fn open_xcom(data: &[u8]) -> Option<(Vec<u8>, usize, bool, Vec<u32>, u32, Vec<u8>)> {
        const TAG: [u8; 4] = [0xC1, 0x83, 0x2A, 0x9E];
        let u = |o: usize| {
            data.get(o..o + 4)
                .and_then(|b| b.try_into().ok())
                .map(|a| u32::from_le_bytes(a) as usize)
        };
        let version = u(0)?;
        let (start, xcom2) = if matches!(version, 0x0F | 0x10) && data.get(1024..1028) == Some(&TAG[..]) {
            (1024, false)
        } else if (0x13..0x40).contains(&version)
            && u(4).is_some_and(|h| h > 16 && data.get(h..h + 4) == Some(&TAG[..]))
        {
            (u(4)?, true)
        } else {
            return None;
        };
        let mut at = start;
        let mut blocks = vec![];
        let mut block = 0;
        while at < data.len() {
            if data.get(at..at + 4) != Some(&TAG[..]) {
                return None;
            }
            let (bs, cs, us) = (u(at + 4)?, u(at + 8)?, u(at + 12)?);
            if us > bs || u(at + 16)? != cs || u(at + 20)? != us {
                return None;
            }
            block = bs as u32;
            blocks.push((data.get(at + 24..at + 24 + cs)?, us));
            at += 24 + cs;
        }
        let crc = crc32_bzip2(&data[start..]).to_le_bytes();
        let crc_at = data[..start].windows(4).position(|w| w == crc)?;
        let mut plain = Vec::new();
        for b in crate::par::map(&blocks, |&(b, us)| {
            std::panic::catch_unwind(|| lzokay_native::decompress_all(b, Some(us)))
                .ok()
                .and_then(|r| r.ok())
        }) {
            plain.extend(b?);
        }
        let sizes = blocks.iter().map(|b| b.1 as u32).collect();
        Some((data[..start].to_vec(), crc_at, xcom2, sizes, block, plain))
    }

    pub fn pack_xcom(
        header: &[u8],
        crc_at: usize,
        xcom2: bool,
        sizes: &[u32],
        block: u32,
        data: &[u8],
    ) -> Result<Vec<u8>, String> {
        if data.len() != sizes.iter().map(|&n| n as usize).sum::<usize>() {
            return Err("La taille des données XCOM ne peut pas changer".into());
        }
        let mut at = 0;
        let parts: Vec<(usize, u32)> = sizes
            .iter()
            .map(|&n| {
                let from = at;
                at += n as usize;
                (from, n)
            })
            .collect();
        let packed = crate::par::map(&parts, |&(from, n)| {
            lzokay_native::compress(&data[from..from + n as usize]).map_err(|e| format!("{e:?}"))
        });
        let mut body = Vec::with_capacity(data.len() / 2);
        for (c, &(_, n)) in packed.into_iter().zip(&parts) {
            let c = c?;
            for v in [0x9E2A_83C1u32, block, c.len() as u32, n, c.len() as u32, n] {
                body.extend(v.to_le_bytes());
            }
            body.extend(c);
        }
        let mut out = header.to_vec();
        out[crc_at..crc_at + 4].copy_from_slice(&crc32_bzip2(&body).to_le_bytes());
        if xcom2 {
            out[8..12].fill(0);
            let crc = crc32_bzip2(&out);
            out[8..12].copy_from_slice(&crc.to_le_bytes());
        } else {
            let len = u32::from_le_bytes(out[1016..1020].try_into().unwrap_or([0; 4])) as usize;
            let crc = crc32_bzip2(&out[..len]);
            out[1020..1024].copy_from_slice(&crc.to_le_bytes());
        }
        out.extend(body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Cairn COPECK & FileBundle (Barotrauma / Hotline Miami)
pub mod copeck {
    pub fn entries(data: &[u8]) -> Option<Vec<(usize, String, usize, usize, u64)>> {
        if !data.starts_with(b"COPECK") {
            return None;
        }
        let u32_at = |p: usize| {
            data.get(p..p + 4)
                .and_then(|b| b.try_into().ok())
                .map(|a| u32::from_le_bytes(a) as usize)
        };
        let mut out = Vec::new();
        let mut p = 0x10;
        while p + 0xA0 <= data.len() {
            let raw = data[p + 0x15..p + 0xA0].split(|&b| b == 0).next()?;
            if raw.is_empty() {
                break;
            }
            if !raw.iter().all(|&c| (32..127).contains(&c)) {
                return None;
            }
            let (at, size) = (u32_at(p)?, u32_at(p + 4)?);
            if at != 0xFFFF_FFFF {
                if at.checked_add(size)? > data.len() {
                    return None;
                }
                let time = u64::from_le_bytes(data[p + 0x0C..p + 0x14].try_into().ok()?)
                    & 0x3FFF_FFFF_FFFF_FFFF;
                out.push((p, String::from_utf8_lossy(raw).into_owned(), at, size, time));
            }
            p += 0xA0;
        }
        (!out.is_empty()).then_some(out)
    }

    pub fn open(data: &[u8], wanted: Option<&str>) -> Option<(Vec<String>, String, usize, Vec<u8>)> {
        let files = entries(data)?;
        let chosen = wanted
            .and_then(|n| files.iter().find(|f| f.1 == n))
            .or_else(|| files.iter().filter(|f| f.1.ends_with(".SAV")).max_by_key(|f| f.4))
            .or_else(|| files.iter().max_by_key(|f| f.3))?
            .clone();
        let all = files.iter().map(|f| f.1.clone()).collect();
        let bytes = data[chosen.2..chosen.2 + chosen.3].to_vec();
        Some((all, chosen.1, chosen.0, bytes))
    }

    pub fn put(pack: &[u8], entry: usize, data: &[u8]) -> Result<Vec<u8>, String> {
        let files = entries(pack).ok_or("Pack Cairn COPECK illisible")?;
        let (_, _, at, size, _) = files
            .iter()
            .find(|f| f.0 == entry)
            .cloned()
            .ok_or("Entrée absente du pack COPECK")?;
        let mut out = pack.to_vec();
        let new_at = if data.len() <= size {
            out[at..at + size].fill(0);
            at
        } else {
            let end = files.iter().map(|f| f.2 + f.3).max().unwrap_or(0);
            let a = (end + 15) & !15;
            if a + data.len() > out.len() {
                return Err("Le pack Cairn est plein".into());
            }
            out[at..at + size].fill(0);
            a
        };
        out[new_at..new_at + data.len()].copy_from_slice(data);
        out[entry..entry + 4].copy_from_slice(&(new_at as u32).to_le_bytes());
        out[entry + 4..entry + 8].copy_from_slice(&(data.len() as u32).to_le_bytes());
        if data.starts_with(&[0x1F, 0x8B]) && data.len() >= 18 {
            let isize: [u8; 4] = data[data.len() - 4..].try_into().unwrap_or([0; 4]);
            out[entry + 8..entry + 12].copy_from_slice(&isize);
        }
        Ok(out)
    }
}

pub mod filebundle {
    pub fn open(
        data: &[u8],
        wanted: Option<&str>,
    ) -> Option<(Vec<(String, Vec<u8>)>, Vec<String>, String, Vec<u8>)> {
        let i32_at = |p: usize| {
            data.get(p..p + 4)
                .and_then(|b| b.try_into().ok())
                .map(i32::from_le_bytes)
        };
        let mut files = Vec::new();
        let mut pos = 0;
        while pos < data.len() {
            let nc = i32_at(pos)?;
            if !(1..=512).contains(&nc) {
                return None;
            }
            pos += 4;
            let units: Vec<u16> = data
                .get(pos..pos + nc as usize * 2)?
                .chunks(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let name = String::from_utf16(&units).ok()?;
            if name.chars().any(|c| c.is_control()) {
                return None;
            }
            pos += nc as usize * 2;
            let len = usize::try_from(i32_at(pos)?).ok()?;
            pos += 4;
            files.push((name, data.get(pos..pos + len)?.to_vec()));
            pos += len;
        }
        if files.is_empty() {
            return None;
        }
        let names: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
        let save_like = |name: &str| -> u8 {
            let n = name.to_lowercase();
            ["session", "save", "player", "profile", "progress", "game"]
                .iter()
                .filter(|k| n.contains(*k))
                .count() as u8
        };
        let chosen = match wanted.filter(|n| names.iter().any(|x| x == n)) {
            Some(n) => n.to_string(),
            None => {
                let mut ranked: Vec<&(String, Vec<u8>)> = files.iter().collect();
                ranked.sort_by_key(|(n, _)| std::cmp::Reverse(save_like(n)));
                ranked
                    .iter()
                    .find(|(_, b)| crate::decoders::common::is_recognisable(b))
                    .or_else(|| ranked.iter().max_by_key(|(_, b)| b.len()))?
                    .0
                    .clone()
            }
        };
        let bytes = files.iter().find(|f| f.0 == chosen)?.1.clone();
        Some((files, names, chosen, bytes))
    }

    pub fn pack(files: &[(String, Vec<u8>)], name: &str, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for (n, bytes) in files {
            let units: Vec<u16> = n.encode_utf16().collect();
            out.extend((units.len() as i32).to_le_bytes());
            units.iter().for_each(|u| out.extend(u.to_le_bytes()));
            let body = if n == name { data } else { bytes };
            out.extend((body.len() as i32).to_le_bytes());
            out.extend(body);
        }
        out
    }
}

// ------------------------------------------------------------------ Larian LSPK/LSF/LSMF (.lsv DOS2 & BG3)
pub mod larian {
    use md5::{Digest, Md5};
    use std::collections::HashMap;
    use std::io::{Read, Write};

    #[derive(Clone, Debug)]
    pub struct Entry {
        pub name: String,
        pub offset: u64,
        pub size_on_disk: u64,
        pub size: u64,
        pub flags: u8,
        raw: Vec<u8>,
    }

    #[derive(Clone, Debug)]
    pub struct Package {
        pub version: u32,
        pub entries: Vec<Entry>,
        data_start: usize,
    }

    fn u16_at(d: &[u8], at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
    }
    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }
    fn u64_at(d: &[u8], at: usize) -> Option<u64> {
        Some(u64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?))
    }

    fn entry_size(version: u32) -> Option<usize> {
        match version {
            10 | 13 => Some(280),
            15 | 16 => Some(296),
            18 => Some(272),
            _ => None,
        }
    }

    pub fn looks_lspk(d: &[u8]) -> bool {
        d.len() > 48 && (d.starts_with(b"LSPK") || d.ends_with(b"LSPK"))
    }

    pub fn decompress(data: &[u8], flags: u8, size: usize, frame: bool) -> Option<Vec<u8>> {
        let out = match flags & 0x0F {
            0 => data.to_vec(),
            1 => {
                let mut out = Vec::with_capacity(size);
                flate2::read::ZlibDecoder::new(data).read_to_end(&mut out).ok()?;
                out
            }
            2 if frame => {
                let mut out = Vec::with_capacity(size);
                lz4_flex::frame::FrameDecoder::new(data).read_to_end(&mut out).ok()?;
                out
            }
            2 => lz4_flex::block::decompress(data, size).ok()?,
            3 => zstd::decode_all(data).ok()?,
            _ => return None,
        };
        (out.len() == size).then_some(out)
    }

    pub fn compress(data: &[u8], flags: u8, frame: bool) -> Result<Vec<u8>, String> {
        let io = |e: std::io::Error| e.to_string();
        let level = flags & 0xF0;
        Ok(match flags & 0x0F {
            0 => data.to_vec(),
            1 => {
                let l = match level {
                    0x10 => flate2::Compression::fast(),
                    0x40 => flate2::Compression::best(),
                    _ => flate2::Compression::default(),
                };
                let mut e = flate2::write::ZlibEncoder::new(Vec::new(), l);
                e.write_all(data).map_err(io)?;
                e.finish().map_err(io)?
            }
            2 if frame => {
                use lz4_flex::frame::{BlockMode, BlockSize, FrameInfo};
                let info = FrameInfo::new()
                    .block_size(BlockSize::Max64KB)
                    .block_mode(BlockMode::Linked);
                let mut e = lz4_flex::frame::FrameEncoder::with_frame_info(info, Vec::new());
                e.write_all(data).map_err(io)?;
                e.finish().map_err(|e| e.to_string())?
            }
            2 => lz4_flex::block::compress(data),
            3 => zstd::encode_all(data, if level == 0x40 { 9 } else { 3 }).map_err(io)?,
            m => return Err(format!("Méthode de compression Larian inconnue : {m}")),
        })
    }

    pub fn read_pkg(d: &[u8]) -> Option<Package> {
        if !looks_lspk(d) {
            return None;
        }
        let (version, list_at, data_start, table) = if d.starts_with(b"LSPK") {
            let version = u32_at(d, 4)?;
            if !matches!(version, 15 | 16 | 18) {
                return None;
            }
            let list_at = usize::try_from(u64_at(d, 8)?).ok()?;
            let parts = if version >= 16 { u16_at(d, 38)? } else { 1 };
            if parts != 1 {
                return None;
            }
            let csize = u32_at(d, list_at + 4)? as usize;
            (version, list_at, if version >= 16 { 40 } else { 38 }, d.get(list_at + 8..list_at + 8 + csize)?)
        } else {
            let hsize = u32_at(d, d.len() - 8)? as usize;
            let h = d.len().checked_sub(hsize)?;
            let version = u32_at(d, h)?;
            if version != 13 {
                return None;
            }
            let list_at = u32_at(d, h + 4)? as usize;
            let list_size = u32_at(d, h + 8)? as usize;
            if u16_at(d, h + 12)? != 1 {
                return None;
            }
            (version, list_at, 0, d.get(list_at + 4..list_at + list_size)?)
        };
        let esz = entry_size(version)?;
        let n = u32_at(d, list_at)? as usize;
        if n == 0 || n > 100_000 {
            return None;
        }
        let table = lz4_flex::block::decompress(table, n * esz).ok()?;
        if table.len() != n * esz {
            return None;
        }
        let mut entries = Vec::with_capacity(n);
        for e in table.chunks(esz) {
            let name_len = e[..256].iter().position(|&c| c == 0).unwrap_or(256);
            let name = String::from_utf8_lossy(&e[..name_len]).into_owned();
            let (offset, size_on_disk, size, part, flags) = match version {
                18 => (
                    u64::from(u32_at(e, 256)?) | u64::from(u16_at(e, 260)?) << 32,
                    u64::from(u32_at(e, 264)?),
                    u64::from(u32_at(e, 268)?),
                    u32::from(e[262]),
                    e[263],
                ),
                15 | 16 => (
                    u64_at(e, 256)?,
                    u64_at(e, 264)?,
                    u64_at(e, 272)?,
                    u32_at(e, 280)?,
                    u32_at(e, 284)? as u8,
                ),
                _ => (
                    u64::from(u32_at(e, 256)?),
                    u64::from(u32_at(e, 260)?),
                    u64::from(u32_at(e, 264)?),
                    u32_at(e, 268)?,
                    u32_at(e, 272)? as u8,
                ),
            };
            if part != 0 || offset.checked_add(size_on_disk)? > list_at as u64 {
                return None;
            }
            entries.push(Entry {
                name,
                offset,
                size_on_disk,
                size,
                flags,
                raw: e.to_vec(),
            });
        }
        Some(Package {
            version,
            entries,
            data_start,
        })
    }

    impl Package {
        pub fn find(&self, name: &str) -> Option<&Entry> {
            self.entries.iter().find(|e| e.name.eq_ignore_ascii_case(name))
        }

        pub fn file(&self, d: &[u8], e: &Entry) -> Option<Vec<u8>> {
            let raw = d.get(usize::try_from(e.offset).ok()?..usize::try_from(e.offset + e.size_on_disk).ok()?)?;
            if e.size == 0 {
                return Some(vec![]);
            }
            decompress(raw, e.flags, e.size as usize, false)
        }

        fn checksum(&self, files: &HashMap<String, Vec<u8>>) -> [u8; 16] {
            let mut names: Vec<&String> = files.keys().collect();
            names.sort_by_key(|n| n.to_ascii_lowercase());
            let mut h = Md5::new();
            for n in names {
                h.update(&files[n]);
            }
            let mut out: [u8; 16] = h.finalize().into();
            for b in &mut out {
                *b = b.wrapping_add(1);
            }
            out
        }

        pub fn rebuild(&self, d: &[u8], replace: &HashMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
            let mut unpacked: HashMap<String, Vec<u8>> = HashMap::new();
            let mut stored: Vec<Vec<u8>> = Vec::with_capacity(self.entries.len());
            for e in &self.entries {
                let new = replace
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&e.name))
                    .map(|(_, v)| v);
                let plain = match new {
                    Some(v) => v.clone(),
                    None => self.file(d, e).ok_or_else(|| format!("Impossible de décompresser {}", e.name))?,
                };
                let disk = match new {
                    Some(v) if v.is_empty() => vec![],
                    Some(v) => compress(v, e.flags, false)?,
                    None => d[e.offset as usize..(e.offset + e.size_on_disk) as usize].to_vec(),
                };
                unpacked.insert(e.name.clone(), plain);
                stored.push(disk);
            }
            let mut order: Vec<usize> = (0..self.entries.len()).collect();
            order.sort_by_key(|&i| self.entries[i].offset);
            let mut out = if self.data_start > 0 {
                d[..self.data_start].to_vec()
            } else {
                vec![]
            };
            let mut table = Vec::with_capacity(self.entries.len() * entry_size(self.version).unwrap_or(0));
            let mut new_at = vec![0u64; self.entries.len()];
            for &i in &order {
                new_at[i] = out.len() as u64;
                out.extend_from_slice(&stored[i]);
                while (out.len() - self.data_start) % 64 != 0 {
                    out.push(0xAD);
                }
            }
            for (i, e) in self.entries.iter().enumerate() {
                let mut raw = e.raw.clone();
                let (at, n) = (new_at[i], stored[i].len() as u64);
                let size = unpacked[&e.name].len() as u64;
                let crc = || {
                    let mut c = flate2::Crc::new();
                    c.update(&stored[i]);
                    c.sum()
                };
                match self.version {
                    18 => {
                        raw[256..260].copy_from_slice(&(at as u32).to_le_bytes());
                        raw[260..262].copy_from_slice(&((at >> 32) as u16).to_le_bytes());
                        raw[264..268].copy_from_slice(&(n as u32).to_le_bytes());
                        raw[268..272].copy_from_slice(&(size as u32).to_le_bytes());
                    }
                    15 | 16 => {
                        raw[256..264].copy_from_slice(&at.to_le_bytes());
                        raw[264..272].copy_from_slice(&n.to_le_bytes());
                        raw[272..280].copy_from_slice(&size.to_le_bytes());
                        raw[288..292].copy_from_slice(&crc().to_le_bytes());
                    }
                    _ => {
                        let at = u32::try_from(at).map_err(|_| "Archive Larian trop volumineuse".to_string())?;
                        raw[256..260].copy_from_slice(&at.to_le_bytes());
                        raw[260..264].copy_from_slice(&(n as u32).to_le_bytes());
                        raw[264..268].copy_from_slice(&(size as u32).to_le_bytes());
                        raw[276..280].copy_from_slice(&crc().to_le_bytes());
                    }
                }
                table.extend(raw);
            }
            let md5 = self.checksum(&unpacked);
            let packed_table = lz4_flex::block::compress(&table);
            let list_at = out.len();
            out.extend((self.entries.len() as u32).to_le_bytes());
            if self.version == 13 {
                out.extend(&packed_table);
                let h = d.len() - u32_at(d, d.len() - 8).unwrap_or(40) as usize;
                let mut head = d[h..].to_vec();
                head[4..8].copy_from_slice(&(list_at as u32).to_le_bytes());
                head[8..12].copy_from_slice(&(4 + packed_table.len() as u32).to_le_bytes());
                head[16..32].copy_from_slice(&md5);
                out.extend(head);
            } else {
                out.extend((packed_table.len() as u32).to_le_bytes());
                out.extend(&packed_table);
                out[8..16].copy_from_slice(&(list_at as u64).to_le_bytes());
                out[16..20].copy_from_slice(&(8 + packed_table.len() as u32).to_le_bytes());
                out[22..38].copy_from_slice(&md5);
            }
            Ok(out)
        }
    }

    struct LsfHead {
        version: u32,
        pairs: Vec<usize>,
        flags: u8,
        metadata_format: u32,
        len: usize,
    }

    fn lsf_head(d: &[u8]) -> Option<LsfHead> {
        if !d.starts_with(b"LSOF") {
            return None;
        }
        let version = u32_at(d, 4)?;
        if !(1..=7).contains(&version) {
            return None;
        }
        let m = if version >= 5 { 16 } else { 12 };
        let n = if version >= 6 { 5 } else { 4 };
        let flags = *d.get(m + 8 * n)?;
        let metadata_format = u32_at(d, m + 8 * n + 4)?;
        let at = |i: usize| m + 8 * i;
        let pairs = if version >= 6 {
            vec![at(0), at(2), at(3), at(4), at(1)]
        } else {
            vec![at(0), at(1), at(2), at(3)]
        };
        Some(LsfHead {
            version,
            pairs,
            flags,
            metadata_format,
            len: m + 8 * n + 8,
        })
    }

    fn lsf_sections<'a>(d: &'a [u8], h: &LsfHead) -> Option<Vec<(usize, usize, &'a [u8])>> {
        let mut at = h.len;
        let mut out = vec![];
        for (i, &p) in h.pairs.iter().enumerate() {
            if i == 4 && h.metadata_format != 1 {
                out.push((0, 0, &d[0..0]));
                continue;
            }
            let (us, ps) = (u32_at(d, p)? as usize, u32_at(d, p + 4)? as usize);
            let n = if ps == 0 || h.flags & 0x0F == 0 { us } else { ps };
            out.push((us, ps, d.get(at..at + n)?));
            at += n;
        }
        Some(out)
    }

    pub fn lsf_unpack(d: &[u8]) -> Option<Vec<u8>> {
        let h = lsf_head(d)?;
        let secs = lsf_sections(d, &h)?;
        let mut out = d[..h.len].to_vec();
        for (i, (us, ps, b)) in secs.into_iter().enumerate() {
            let plain = if ps == 0 || h.flags & 0x0F == 0 {
                (b.len() == us).then(|| b.to_vec())?
            } else {
                decompress(b, h.flags, us, i != 0 && h.version >= 2)?
            };
            if i < 4 || h.metadata_format == 1 {
                out[h.pairs[i] + 4..h.pairs[i] + 8].fill(0);
            }
            out.extend(plain);
        }
        Some(out)
    }

    pub fn lsf_pack(plain: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
        let bad = || "Les données ne sont plus une ressource LSF valide".to_string();
        let h = lsf_head(plain).ok_or_else(bad)?;
        let oh = lsf_head(original).ok_or_else(bad)?;
        let ps = lsf_sections(plain, &h).ok_or_else(bad)?;
        let os = lsf_sections(original, &oh).ok_or_else(bad)?;
        let mut out = plain[..h.len].to_vec();
        for (i, s) in ps.into_iter().enumerate() {
            if i == 4 && h.metadata_format != 1 {
                continue;
            }
            let new = s.2;
            let old = os.get(i).copied().and_then(|o| {
                let p = if o.1 == 0 || oh.flags & 0x0F == 0 {
                    (o.2.len() == o.0).then(|| o.2.to_vec())?
                } else {
                    decompress(o.2, oh.flags, o.0, i != 0 && oh.version >= 2)?
                };
                Some((o, p))
            });
            let (ps_new, bytes) = match old {
                Some((o, p)) if p == new => (o.1, o.2.to_vec()),
                _ if h.flags & 0x0F == 0 || new.is_empty() => (0, new.to_vec()),
                _ => {
                    let c = compress(new, h.flags, i != 0 && h.version >= 2)?;
                    (c.len(), c)
                }
            };
            out[h.pairs[i]..h.pairs[i] + 4].copy_from_slice(&(new.len() as u32).to_le_bytes());
            out[h.pairs[i] + 4..h.pairs[i] + 8].copy_from_slice(&(ps_new as u32).to_le_bytes());
            out.extend(bytes);
        }
        Ok(out)
    }

    fn lsmf_murmur3_h1(data: &[u8], seed: u64) -> u64 {
        const C1: u64 = 0x87c3_7b91_1142_53d5;
        const C2: u64 = 0x4cf5_ad43_2745_937f;
        fn fmix(mut k: u64) -> u64 {
            k ^= k >> 33;
            k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
            k ^= k >> 33;
            k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
            k ^ (k >> 33)
        }
        let (mut h1, mut h2) = (seed, seed);
        let mut blocks = data.chunks_exact(16);
        for b in &mut blocks {
            let k1 = u64::from_le_bytes(b[..8].try_into().unwrap_or([0; 8]));
            let k2 = u64::from_le_bytes(b[8..].try_into().unwrap_or([0; 8]));
            h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
            h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
            h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
            h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
        }
        let tail = blocks.remainder();
        let mut pad = [0u8; 16];
        pad[..tail.len()].copy_from_slice(tail);
        if tail.len() > 8 {
            let k2 = u64::from_le_bytes(pad[8..].try_into().unwrap_or([0; 8]));
            h2 ^= k2.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
        }
        if !tail.is_empty() {
            let k1 = u64::from_le_bytes(pad[..8].try_into().unwrap_or([0; 8]));
            h1 ^= k1.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
        }
        let len = data.len() as u64;
        h1 ^= len;
        h2 ^= len;
        h1 = h1.wrapping_add(h2);
        h2 = h2.wrapping_add(h1);
        h1 = fmix(h1);
        h2 = fmix(h2);
        h1.wrapping_add(h2)
    }

    pub fn fix_lsmf_checksums(plain: &mut [u8]) {
        // Recalcule la somme MurmurHash3 x64-128 de tout blob LSMF embarqué (Baldur's Gate 3).
        let mut pos = 0;
        while let Some(rel) = plain[pos..].windows(4).position(|w| w == b"LSMF") {
            let at = pos + rel;
            if let (Some(dir), Some(names)) = (u64_at(plain, at + 16), u64_at(plain, at + 24)) {
                if let Some(end) = dir.checked_add(names).and_then(|x| x.checked_add(48)) {
                    if let Ok(end) = usize::try_from(end) {
                        if at + end <= plain.len() && end > 48 {
                            let h = lsmf_murmur3_h1(&plain[at + 48..at + end], 0xf001_5eed_5eed_f001);
                            plain[at + 8..at + 16].copy_from_slice(&h.to_le_bytes());
                        }
                    }
                }
            }
            pos = at + 4;
        }
    }

    pub fn open(data: &[u8]) -> Option<(String, Vec<u8>)> {
        let pkg = read_pkg(data)?;
        let is_bg3 = pkg.find("SaveInfo.json").is_some();
        if is_bg3 {
            if let Some(e) = pkg.find("Globals.lsf") {
                if let Some(plain) = pkg.file(data, e).and_then(|r| lsf_unpack(&r)).filter(|p| lsf_head(p).is_some()) {
                    return Some((e.name.clone(), plain));
                }
            }
        }
        let e = if is_bg3 {
            pkg.find("meta.lsf")
        } else {
            pkg.find("globals.lsf")
        }?;
        let plain = lsf_unpack(&pkg.file(data, e)?)?;
        Some((e.name.clone(), plain))
    }

    pub fn save(archive: &[u8], file: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
        let pkg = read_pkg(archive).ok_or("L'archive Larian n'est plus lisible")?;
        let e = pkg.find(file).ok_or_else(|| format!("{file} introuvable dans l'archive"))?;
        let raw = pkg.file(archive, e).ok_or_else(|| format!("Impossible de lire {file}"))?;
        if lsf_unpack(&raw).as_deref() == Some(plain) {
            return Ok(archive.to_vec());
        }
        let mut fixed = plain.to_vec();
        fix_lsmf_checksums(&mut fixed);
        let packed = lsf_pack(&fixed, &raw)?;
        let replace = HashMap::from([(e.name.clone(), packed)]);
        pkg.rebuild(archive, &replace)
    }
}

// ------------------------------------------------------------------ Minecraft Bedrock (.mcworld LevelDB)
pub mod bedrock_db {
    use rusty_leveldb::env::Env;
    use rusty_leveldb::{Compressor, CompressorList, MemEnv, Options, Status, StatusCode, DB};
    use std::io::{Cursor, Read, Write};
    use std::path::Path;
    use std::rc::Rc;

    pub const PLAYER: &str = "db/~local_player";
    const KEY: &[u8] = b"~local_player";
    const MAX: usize = 512 << 20;

    fn fail(e: std::io::Error) -> Status {
        Status::new(StatusCode::CompressionError, &e.to_string())
    }

    struct Zlib;
    impl Compressor for Zlib {
        fn encode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
            let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
            e.write_all(&b).map_err(fail)?;
            e.finish().map_err(fail)
        }
        fn decode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
            let mut o = vec![];
            flate2::read::ZlibDecoder::new(&b[..]).read_to_end(&mut o).map_err(fail)?;
            Ok(o)
        }
    }

    struct Deflate;
    impl Compressor for Deflate {
        fn encode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
            let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
            e.write_all(&b).map_err(fail)?;
            e.finish().map_err(fail)
        }
        fn decode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
            let mut o = vec![];
            flate2::read::DeflateDecoder::new(&b[..]).read_to_end(&mut o).map_err(fail)?;
            Ok(o)
        }
    }

    pub fn is_world(names: &[String]) -> bool {
        names.iter().any(|n| n == "level.dat") && names.iter().any(|n| n == "db/CURRENT")
    }

    fn open(archive: &[u8]) -> Result<(DB, Rc<Box<dyn Env>>), String> {
        if archive.len() > MAX {
            return Err("Monde Bedrock trop volumineux".into());
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|e| e.to_string())?;
        let env: Rc<Box<dyn Env>> = Rc::new(Box::new(MemEnv::new()));
        env.mkdir(Path::new("db")).map_err(|e| e.to_string())?;
        let mut total = 0usize;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = f.name().to_string();
            let Some(rest) = name.strip_prefix("db/") else { continue };
            if rest.is_empty() || rest.contains('/') || rest == "LOCK" || !f.is_file() {
                continue;
            }
            let room = MAX.saturating_sub(total);
            if f.size() as usize > room {
                return Err("Base LevelDB trop volumineuse".into());
            }
            let mut b = vec![];
            (&mut f).take(room as u64 + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
            total += b.len();
            if total > MAX {
                return Err("Base LevelDB trop volumineuse".into());
            }
            let mut w = env.open_writable_file(Path::new(&name)).map_err(|e| e.to_string())?;
            w.write_all(&b).map_err(|e| e.to_string())?;
        }
        let mut list = CompressorList::new();
        list.set_with_id(0, rusty_leveldb::compressor::NoneCompressor);
        list.set_with_id(2, Zlib);
        list.set_with_id(4, Deflate);
        let mut opt = Options::default();
        opt.env = env.clone();
        opt.compressor_list = Rc::new(list);
        opt.compressor = 4;
        opt.create_if_missing = false;
        opt.reuse_logs = false;
        Ok((DB::open("db", opt).map_err(|e| e.to_string())?, env))
    }

    pub fn read_player(archive: &[u8]) -> Option<Vec<u8>> {
        std::panic::catch_unwind(|| open(archive).ok()?.0.get(KEY).map(|b| b.to_vec()))
            .ok()
            .flatten()
    }

    pub fn write_player(archive: &[u8], player: &[u8]) -> Result<Vec<u8>, String> {
        std::panic::catch_unwind(|| write_player_inner(archive, player))
            .unwrap_or_else(|_| Err("La base LevelDB Bedrock est illisible".into()))
    }

    fn write_player_inner(archive: &[u8], player: &[u8]) -> Result<Vec<u8>, String> {
        if read_player(archive).as_deref() == Some(player) {
            return Ok(archive.to_vec());
        }
        let (mut db, env) = open(archive)?;
        if db.get(KEY).is_none() {
            return Err("Aucun joueur local dans le monde Bedrock".into());
        }
        db.put(KEY, player).map_err(|e| e.to_string())?;
        db.flush().map_err(|e| e.to_string())?;
        db.close().map_err(|e| e.to_string())?;
        let mut files = vec![];
        let mut children = env.children(Path::new("db")).map_err(|e| e.to_string())?;
        children.sort();
        for c in children {
            let name = c.to_string_lossy().replace('\\', "/");
            if name == "LOCK" || name.is_empty() {
                continue;
            }
            let p = Path::new("db").join(&c);
            let mut b = vec![];
            env.open_sequential_file(&p)
                .map_err(|e| e.to_string())?
                .read_to_end(&mut b)
                .map_err(|e| e.to_string())?;
            files.push((format!("db/{name}"), b));
        }
        use zip::write::SimpleFileOptions;
        let err = |e: zip::result::ZipError| e.to_string();
        let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut src = zip::ZipArchive::new(Cursor::new(archive)).map_err(err)?;
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut placed = false;
        for i in 0..src.len() {
            let f = src.by_index_raw(i).map_err(err)?;
            let entry = f.name().to_string();
            match entry.strip_prefix("db/") {
                Some(rest) if !rest.is_empty() && rest != "LOCK" && !rest.contains('/') => {
                    drop(f);
                    if !placed {
                        for (n, b) in &files {
                            out.start_file(n.as_str(), deflated).map_err(err)?;
                            out.write_all(b).map_err(|e| e.to_string())?;
                        }
                        placed = true;
                    }
                }
                _ => out.raw_copy_file(f).map_err(err)?,
            }
        }
        let new = out.finish().map_err(err)?.into_inner();
        if read_player(&new).as_deref() != Some(player) {
            return Err("Échec de relecture du monde Bedrock modifié".into());
        }
        Ok(new)
    }
}

// ------------------------------------------------------------------ Paradox SAV... (CK3 / Victoria 3 / EU5 / IR)
pub mod pdx_sav {
    use std::io::{Cursor, Read, Write};

    #[derive(Clone, Copy, Debug)]
    pub struct SavHeader {
        pub kind: u8,
        pub len: usize,
        pub meta_len: usize,
    }

    impl SavHeader {
        pub fn read(d: &[u8]) -> Option<SavHeader> {
            if d.len() < 24 || !d.starts_with(b"SAV") || !d[3..23].iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let hex = |r: std::ops::Range<usize>| {
                usize::from_str_radix(std::str::from_utf8(&d[r]).ok()?, 16).ok()
            };
            let nl = d[23..d.len().min(64)].iter().position(|&c| c == b'\n')? + 23;
            Some(SavHeader {
                kind: hex(5..7)? as u8,
                len: nl + 1,
                meta_len: hex(15..23)?,
            })
        }

        pub fn zipped(&self) -> bool {
            self.kind >= 2
        }
    }

    pub fn peel(data: &[u8]) -> Option<(Vec<u8>, usize, Vec<u8>)> {
        let h = SavHeader::read(data).filter(|h| h.zipped())?;
        let after = h.len + h.meta_len;
        let zip_at = if data.get(after..after + 4) == Some(b"PK\x03\x04") {
            after
        } else {
            h.len + data[h.len..].windows(4).position(|w| w == b"PK\x03\x04")?
        };
        let mut zip = zip::ZipArchive::new(Cursor::new(data)).ok()?;
        let mut out = Vec::new();
        zip.by_name("gamestate").ok()?.read_to_end(&mut out).ok()?;
        Some((data.to_vec(), zip_at, out))
    }

    pub fn rezip_after(
        prefix: Vec<u8>,
        archive: &[u8],
        files: &[(&str, &[u8])],
        renpy: bool,
    ) -> Result<Vec<u8>, String> {
        use zip::write::SimpleFileOptions;
        let err = |e: zip::result::ZipError| e.to_string();
        let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut src = zip::ZipArchive::new(Cursor::new(archive)).map_err(err)?;
        let mut start = Cursor::new(prefix);
        start.set_position(start.get_ref().len() as u64);
        let mut out = zip::ZipWriter::new(start);
        for i in 0..src.len() {
            let f = src.by_index_raw(i).map_err(err)?;
            let entry = f.name().to_string();
            if let Some((_, data)) = files.iter().find(|(n, _)| *n == entry) {
                drop(f);
                out.start_file(entry, deflated).map_err(err)?;
                out.write_all(data).map_err(|e| e.to_string())?;
            } else if renpy && entry == "signatures" {
                drop(f);
                if let Some(sig) = files.first().and_then(|(_, log)| crate::renpy_sign::sign(log)) {
                    out.start_file("signatures", deflated).map_err(err)?;
                    out.write_all(sig.as_bytes()).map_err(|e| e.to_string())?;
                }
            } else {
                out.raw_copy_file(f).map_err(err)?;
            }
        }
        Ok(out.finish().map_err(err)?.into_inner())
    }

    pub fn wrap(original: &[u8], zip_at: usize, data: &[u8]) -> Result<Vec<u8>, String> {
        let prefix = original[..zip_at].to_vec();
        rezip_after(prefix, original, &[("gamestate", data)], false)
    }

    fn pdx_name_line(d: &[u8]) -> Option<(usize, usize)> {
        let head = &d[..d.len().min(4096)];
        let start = if head.starts_with(b"name=\"") {
            0
        } else {
            head.windows(7).position(|w| w == b"\nname=\"")? + 1
        };
        let end = head[start..].iter().position(|&c| c == b'\n').map(|i| start + i)?;
        Some((start, end))
    }

    pub fn pdx_meta_named(meta: &[u8], state: &[u8]) -> Option<Vec<u8>> {
        let (a, b) = pdx_name_line(state)?;
        let (c, e) = pdx_name_line(meta)?;
        if meta[c..e] == state[a..b] {
            return None;
        }
        Some([&meta[..c], &state[a..b], &meta[e..]].concat())
    }
}
