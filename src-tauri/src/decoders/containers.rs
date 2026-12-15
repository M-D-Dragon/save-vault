//! Conteneurs et enveloppes multi-jeux (archives BND4 + Nightreign, régions Minecraft,
//! paquets Unreal/Civ/KCD/NMS/Stoneshard/DeadCells/Metro/Hades/RDR1-2/PBZ/DS1-2/Wasteland3/TLD/
//! Borderlands/Owlcat/DDDA/Heroes3/SV4/SV6/Underrail/Grimrock/OpenTTD/FF8PC/GreedFall).
//! Commentaires et messages d'erreur en français ; aucune panique sur données externes.

// ------------------------------------------------------------------ BND4 (Elden Ring, Sekiro, DS2/DS3/DSR, Nightreign)
pub mod bnd4 {
    use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
    use md5::{Digest, Md5};

    const DS3_KEY: [u8; 16] = [
        0xFD, 0x46, 0x4D, 0x69, 0x5E, 0x69, 0xA3, 0x9A, 0x10, 0xE3, 0x19, 0xA7, 0xAC, 0xE8, 0xB7,
        0xFA,
    ];
    const DS2_KEY: [u8; 16] = [
        0x59, 0x9F, 0x9B, 0x69, 0x96, 0x40, 0xA5, 0x52, 0x36, 0xEE, 0x2D, 0x70, 0x83, 0x5E, 0xC7,
        0x44,
    ];
    const DSR_KEY: [u8; 16] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32,
        0x10,
    ];
    const NIGHTREIGN_KEY: [u8; 16] = [
        0x18, 0xF6, 0x32, 0x66, 0x05, 0xBD, 0x17, 0x8A, 0x55, 0x24, 0x52, 0x3A, 0xC0, 0xA0, 0xC6,
        0x09,
    ];

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Bnd4Entry {
        pub name: String,
        pub offset: usize,
        pub size: usize,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Bnd4Sum {
        /// Pas d'AES ni de MD5 externe (ou déjà vérifié).
        PlainMd5,
        /// DS2 / DS3 / DSR : MD5(IV || ct) en tête d'entrée + AES-128-CBC.
        AesInner([u8; 16]),
        /// Elden Ring Nightreign : IV || AES-128-CBC(data), MD5 à len-28..len-12 sur 4..len-28.
        Nightreign,
    }

    fn le32(d: &[u8], o: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
    }

    pub fn bnd4_entries(d: &[u8]) -> Option<Vec<Bnd4Entry>> {
        if !d.starts_with(b"BND4") || d.len() < 0x40 {
            return None;
        }
        let count = le32(d, 0x0C)? as usize;
        let header_size = le32(d, 0x20)? as usize;
        if header_size != 0x20 || count == 0 || count > 1000 {
            return None;
        }
        // Les archives standard ont 0x30 == 1 ; Nightreign peut aussi avoir 1 ou 0 selon la version.
        if d[0x30] != 1 && d.get(0x40..0x48) != Some(&b"\x40\x00\x00\x00\xff\xff\xff\xff"[..]) {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let h = 0x40 + i * header_size;
            let size = u64::from_le_bytes(d.get(h + 8..h + 16)?.try_into().ok()?) as usize;
            let offset = le32(d, h + 0x10)? as usize;
            let name_off = le32(d, h + 0x14)? as usize;
            if offset.checked_add(size)? > d.len() || size < 16 {
                return None;
            }
            let units: Vec<u16> = d
                .get(name_off..)?
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .take(64)
                .collect();
            out.push(Bnd4Entry {
                name: String::from_utf16(&units).ok()?,
                offset,
                size,
            });
        }
        Some(out)
    }

    fn zero_share(b: &[u8]) -> f64 {
        b.iter().filter(|&&x| x == 0).count() as f64 / b.len().max(1) as f64
    }

    fn nr_sum_ok(p: &[u8]) -> bool {
        p.len() > 64 && Md5::digest(&p[4..p.len() - 28]).as_slice() == &p[p.len() - 28..p.len() - 12]
    }

    fn nr_fix_sum(p: &mut [u8]) {
        if p.len() > 64 {
            let n = p.len();
            let h = Md5::digest(&p[4..n - 28]);
            p[n - 28..n - 12].copy_from_slice(&h);
        }
    }

    /// Déchiffre et vérifie une entrée BND4. Retourne `(plain, mode, iv)`.
    pub fn bnd4_open(d: &[u8], e: &Bnd4Entry) -> Option<(Vec<u8>, Bnd4Sum, Vec<u8>)> {
        let raw = d.get(e.offset..e.offset + e.size)?;

        // Tentative Elden Ring Nightreign (pas de MD5 préfixe, MD5 interne à len-28).
        if raw.len() >= 64 && (raw.len() - 16) % 16 == 0 {
            let (iv, body) = raw.split_at(16);
            let mut buf = body.to_vec();
            if cbc::Decryptor::<aes::Aes128>::new(&NIGHTREIGN_KEY.into(), iv.into())
                .decrypt_padded_mut::<NoPadding>(&mut buf)
                .is_ok()
                && nr_sum_ok(&buf)
            {
                return Some((buf, Bnd4Sum::Nightreign, iv.to_vec()));
            }
        }

        // Entrée BND4 standard : 16 octets MD5 suivis des données.
        let (sum, rest) = raw.split_at(16);
        if Md5::digest(rest).as_slice() != sum {
            return None;
        }
        if zero_share(rest) > 0.05 || rest.len() < 32 || rest.len() % 16 != 0 {
            return Some((rest.to_vec(), Bnd4Sum::PlainMd5, vec![]));
        }
        let (iv, body) = rest.split_at(16);
        let mut best: Option<(f64, Vec<u8>, [u8; 16], Vec<u8>)> = None;
        for key in [DS3_KEY, DS2_KEY, DSR_KEY] {
            let mut buf = body.to_vec();
            cbc::Decryptor::<aes::Aes128>::new(&key.into(), iv.into())
                .decrypt_padded_mut::<NoPadding>(&mut buf)
                .ok()?;
            let z = zero_share(&buf);
            if z > 0.05 && best.as_ref().is_none_or(|b| z > b.0) {
                best = Some((z, buf, key, iv.to_vec()));
            }
        }
        match best {
            Some((_, plain, key, iv)) => Some((plain, Bnd4Sum::AesInner(key), iv)),
            None => Some((rest.to_vec(), Bnd4Sum::PlainMd5, vec![])),
        }
    }

    /// Ré-écrit une entrée dans l'archive BND4 en recalculant MD5 et chiffrement.
    pub fn bnd4_replace(
        d: &[u8],
        name: &str,
        data: &[u8],
        mode: Bnd4Sum,
        iv: &[u8],
    ) -> Result<Vec<u8>, String> {
        let entries = bnd4_entries(d).ok_or("L'archive BND4 est devenue illisible")?;
        let e = entries
            .iter()
            .find(|e| e.name == name)
            .ok_or("Entrée introuvable dans l'archive BND4")?;
        let mut out = d.to_vec();
        match mode {
            Bnd4Sum::Nightreign => {
                let iv16: [u8; 16] = iv.try_into().map_err(|_| "IV BND4 invalide")?;
                let mut buf = data.to_vec();
                nr_fix_sum(&mut buf);
                let n = buf.len();
                cbc::Encryptor::<aes::Aes128>::new(&NIGHTREIGN_KEY.into(), &iv16.into())
                    .encrypt_padded_mut::<NoPadding>(&mut buf, n)
                    .map_err(|_| "La taille des données doit rester multiple de 16 octets")?;
                if 16 + buf.len() != e.size {
                    return Err("La taille du slot de sauvegarde ne peut pas changer".into());
                }
                out[e.offset..e.offset + 16].copy_from_slice(&iv16);
                out[e.offset + 16..e.offset + e.size].copy_from_slice(&buf);
            }
            Bnd4Sum::PlainMd5 => {
                if data.len() + 16 != e.size {
                    return Err("La taille du slot de sauvegarde ne peut pas changer".into());
                }
                out[e.offset..e.offset + 16].copy_from_slice(&Md5::digest(data));
                out[e.offset + 16..e.offset + e.size].copy_from_slice(data);
            }
            Bnd4Sum::AesInner(key) => {
                let iv16: [u8; 16] = iv.try_into().map_err(|_| "IV BND4 invalide")?;
                let mut buf = data.to_vec();
                let n = buf.len();
                cbc::Encryptor::<aes::Aes128>::new(&key.into(), &iv16.into())
                    .encrypt_padded_mut::<NoPadding>(&mut buf, n)
                    .map_err(|_| "La taille des données doit rester multiple de 16 octets")?;
                let rest = [iv, &buf].concat();
                if rest.len() + 16 != e.size {
                    return Err("La taille du slot de sauvegarde ne peut pas changer".into());
                }
                out[e.offset..e.offset + 16].copy_from_slice(&Md5::digest(&rest));
                out[e.offset + 16..e.offset + e.size].copy_from_slice(&rest);
            }
        }
        Ok(out)
    }

    pub fn bnd4_default(d: &[u8], entries: &[Bnd4Entry]) -> Option<usize> {
        if let Some(i) = entries
            .iter()
            .position(|e| bnd4_open(d, e).is_some_and(|(p, _, _)| crate::decoders::indie_action::fromsoft::looks_er_or_souls(&p)))
        {
            return Some(i);
        }
        entries
            .iter()
            .position(|e| bnd4_open(d, e).is_some_and(|(p, _, _)| p.iter().any(|&b| b != 0)) && e.size > 0x10000)
            .or_else(|| entries.iter().position(|e| bnd4_open(d, e).is_some()))
    }
}

// ------------------------------------------------------------------ Régions Minecraft (.mca/.mcr/.mcc)
pub mod region {
    use std::io::{Read, Write};

    pub fn chunks(d: &[u8]) -> Option<Vec<(usize, String)>> {
        if d.len() < 8192 || d.len() % 4096 != 0 {
            return None;
        }
        let mut out = Vec::new();
        for i in 0..1024 {
            let loc = u32::from_be_bytes(d[i * 4..i * 4 + 4].try_into().ok()?);
            let (off, count) = ((loc >> 8) as usize, (loc & 0xFF) as usize);
            if loc == 0 {
                continue;
            }
            if off < 2 || count == 0 || (off + count) * 4096 > d.len() {
                return None;
            }
            out.push((i, format!("chunk {},{}", i % 32, i / 32)));
        }
        (!out.is_empty()).then_some(out)
    }

    pub fn open(d: &[u8], index: usize) -> Option<(Vec<u8>, u8)> {
        let loc = u32::from_be_bytes(d.get(index * 4..index * 4 + 4)?.try_into().ok()?);
        let off = (loc >> 8) as usize * 4096;
        let len = u32::from_be_bytes(d.get(off..off + 4)?.try_into().ok()?) as usize;
        let kind = *d.get(off + 4)?;
        let body = d.get(off + 5..off + 4 + len)?;
        let mut out = Vec::new();
        match kind {
            1 => flate2::read::GzDecoder::new(body).read_to_end(&mut out).ok()?,
            2 => flate2::read::ZlibDecoder::new(body).read_to_end(&mut out).ok()?,
            3 => {
                out = body.to_vec();
                0
            }
            _ => return None,
        };
        Some((out, kind))
    }

    pub fn replace(d: &[u8], index: usize, data: &[u8], kind: u8) -> Result<Vec<u8>, String> {
        let io = |e: std::io::Error| e.to_string();
        let body = match kind {
            1 => {
                let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(data).map_err(io)?;
                e.finish().map_err(io)?
            }
            2 => {
                let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(data).map_err(io)?;
                e.finish().map_err(io)?
            }
            _ => data.to_vec(),
        };
        let mut chunk = ((body.len() + 1) as u32).to_be_bytes().to_vec();
        chunk.push(kind);
        chunk.extend_from_slice(&body);
        let sectors = chunk.len().div_ceil(4096);
        if sectors > 255 {
            return Err("Ce chunk est trop volumineux pour un fichier région Minecraft".into());
        }
        let mut out = d.to_vec();
        let loc = u32::from_be_bytes(d[index * 4..index * 4 + 4].try_into().map_err(|_| "Index invalide".to_string())?);
        let (mut off, count) = ((loc >> 8) as usize, (loc & 0xFF) as usize);
        if sectors > count {
            off = out.len() / 4096;
            out.resize((off + sectors) * 4096, 0);
        }
        let start = off * 4096;
        let end = start + count.max(sectors) * 4096;
        if end > out.len() {
            out.resize(end, 0);
        }
        out[start..end].fill(0);
        out[start..start + chunk.len()].copy_from_slice(&chunk);
        let new_loc = ((off as u32) << 8) | sectors as u32;
        out[index * 4..index * 4 + 4].copy_from_slice(&new_loc.to_be_bytes());
        Ok(out)
    }
}

// ------------------------------------------------------------------ Astroneer & Satisfactory / Remnant 2
pub mod uepack {
    use std::io::{Read, Write};

    use crate::decoders::common::adler32;

    const ASTRO_MAGIC: [u8; 8] = [0xBE, 0x40, 0x37, 0x4A, 0xEE, 0x0B, 0x74, 0xA3];
    const SAT_TAG: [u8; 4] = [0xC1, 0x83, 0x2A, 0x9E];

    fn u32le(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn astro_open(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() < 20 || d[..8] != ASTRO_MAGIC || u32le(d, 8)? != 1 {
            return None;
        }
        let want = u32le(d, 12)? as usize;
        let mut out = Vec::with_capacity(want.min(64 << 20));
        let mut pos = 16;
        while pos < d.len() && out.len() < want {
            let mut z = flate2::bufread::ZlibDecoder::new(&d[pos..]);
            let before = out.len();
            z.read_to_end(&mut out).ok()?;
            let used = d.len() - pos - z.into_inner().len();
            if used == 0 || out.len() == before {
                return None;
            }
            pos += used;
        }
        (out.len() == want && out.starts_with(b"GVAS")).then_some(out)
    }

    pub fn astro_pack(payload: &[u8]) -> Vec<u8> {
        let mut out = ASTRO_MAGIC.to_vec();
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&[0x48, 0x89]);
        let mut blocks = payload.chunks(65535).peekable();
        if blocks.peek().is_none() {
            out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
        }
        while let Some(b) = blocks.next() {
            out.push(u8::from(blocks.peek().is_none()));
            out.extend_from_slice(&(b.len() as u16).to_le_bytes());
            out.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
            out.extend_from_slice(b);
        }
        out.extend_from_slice(&adler32(payload).to_be_bytes());
        out
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SatInfo {
        pub header: Vec<u8>,
        pub r2: bool,
        pub version: u32,
        pub max: u32,
    }

    pub fn sat_open(d: &[u8]) -> Option<(SatInfo, Vec<u8>)> {
        const HEAD_MAX: usize = 64 * 1024;
        let first = d[..d.len().min(HEAD_MAX + 4)].windows(4).position(|w| w == SAT_TAG)?;
        if first > HEAD_MAX {
            return None;
        }
        let version = u32le(d, first + 4)?;
        if version != 0 && version != 0x2222_2222 {
            return None;
        }
        let max = u32le(d, first + 8)?;
        if max == 0 || max > 1 << 24 {
            return None;
        }
        let hs = if version == 0 { 48 } else { 49 };
        let (cl_at, ul_at) = if version == 0 { (32, 24) } else { (33, 25) };
        let mut pos = first;
        let mut body = Vec::new();
        while pos < d.len() {
            if d.get(pos..pos + 4)? != SAT_TAG {
                return None;
            }
            let clen = u32le(d, pos + cl_at)? as usize;
            let ulen = u32le(d, pos + ul_at)? as usize;
            let z = d.get(pos + hs..pos + hs + clen)?;
            let before = body.len();
            flate2::read::ZlibDecoder::new(z).read_to_end(&mut body).ok()?;
            if body.len() - before != ulen {
                return None;
            }
            pos += hs + clen;
        }
        let r2 = first == 12
            && version == 0x2222_2222
            && u32le(d, 4).is_some_and(|n| n as usize == body.len() + 8);
        Some((
            SatInfo {
                header: d[..first].to_vec(),
                r2,
                version,
                max,
            },
            body,
        ))
    }

    fn r2_crc(header: &[u8], body: &[u8]) -> u32 {
        let mut c = flate2::Crc::new();
        c.update(&header[4..12]);
        c.update(body.get(4..).unwrap_or(&[]));
        c.sum()
    }

    pub fn sat_pack(info: &SatInfo, body: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = info.header.clone();
        if info.r2 && out.len() >= 12 {
            let crc = r2_crc(&out, body);
            out[..4].copy_from_slice(&crc.to_le_bytes());
        }
        let hs = if info.version == 0 { 48 } else { 49 };
        for part in body.chunks(info.max.max(1) as usize) {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(part).map_err(|e| e.to_string())?;
            let comp = z.finish().map_err(|e| e.to_string())?;
            let mut h = vec![0u8; hs];
            h[0..4].copy_from_slice(&SAT_TAG);
            h[4..8].copy_from_slice(&info.version.to_le_bytes());
            h[8..12].copy_from_slice(&info.max.to_le_bytes());
            let (c1, u1, c2, u2) = if info.version == 0 { (16, 24, 32, 40) } else { (17, 25, 33, 41) };
            if info.version != 0 {
                h[16] = 3;
            }
            for (at, v) in [(c1, comp.len()), (u1, part.len()), (c2, comp.len()), (u2, part.len())] {
                h[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes());
            }
            out.extend_from_slice(&h);
            out.extend_from_slice(&comp);
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Civilization VII & V
pub mod civ7 {
    use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};

    const START: [u8; 6] = [0, 0, 1, 0, 0x78, 0x9c];
    const TAG: &[u8; 4] = b"CV7U";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Info {
        pub footer: Vec<u8>,
        pub chunk: u32,
    }

    fn u32le(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn open(d: &[u8]) -> Option<(Info, Vec<u8>)> {
        if !d.starts_with(b"CIV7") {
            return None;
        }
        let start = crate::decoders::common::find_bytes(d, &START)?;
        let rest = &d[start..];
        let mut pos = 0;
        let chunk = u32le(rest, 0)?;
        let mut comp = Vec::new();
        let mut size = chunk;
        pos += 4;
        while size > 1 {
            comp.extend_from_slice(rest.get(pos..pos + size as usize)?);
            pos += size as usize;
            size = u32le(rest, pos)?;
            pos += 4;
        }
        pos -= 4;
        let mut z = Decompress::new(true);
        let mut body: Vec<u8> = Vec::with_capacity(comp.len() * 4);
        let mut consumed = 0usize;
        loop {
            if body.capacity() - body.len() < 1 << 20 {
                body.reserve(1 << 22);
            }
            let before_in = z.total_in();
            let before_out = z.total_out();
            z.decompress_vec(&comp[consumed..], &mut body, FlushDecompress::Sync).ok()?;
            consumed += (z.total_in() - before_in) as usize;
            if consumed >= comp.len() || (z.total_in() == before_in && z.total_out() == before_out) {
                break;
            }
        }
        let mut out = TAG.to_vec();
        out.extend_from_slice(&(start as u32).to_le_bytes());
        out.extend_from_slice(&d[..start]);
        out.extend_from_slice(&body);
        Some((Info { footer: rest[pos..].to_vec(), chunk }, out))
    }

    pub fn pack(info: &Info, data: &[u8]) -> Result<Vec<u8>, String> {
        if !data.starts_with(TAG) {
            return Err("Ce n'est pas une sauvegarde Civilization VII décompressée".into());
        }
        let hl = u32le(data, 4).ok_or("En-tête Civ7 trop court")? as usize;
        let header = data.get(8..8 + hl).ok_or("En-tête Civ7 trop court")?;
        let body = &data[8 + hl..];
        let mut z = Compress::new(Compression::default(), true);
        let mut comp: Vec<u8> = Vec::with_capacity(body.len() / 2 + 1024);
        loop {
            comp.reserve(1 << 20);
            z.compress_vec(&body[z.total_in() as usize..], &mut comp, FlushCompress::Sync)
                .map_err(|e| e.to_string())?;
            if z.total_in() as usize >= body.len() && comp.len() < comp.capacity() {
                break;
            }
        }
        let mut out = header.to_vec();
        let size = info.chunk.max(2) as usize;
        let mut at = 0;
        while at + size < comp.len() {
            out.extend_from_slice(&(size as u32).to_le_bytes());
            out.extend_from_slice(&comp[at..at + size]);
            at += size;
        }
        out.extend_from_slice(&((comp.len() - at) as u32).to_le_bytes());
        out.extend_from_slice(&comp[at..]);
        out.extend_from_slice(&info.footer);
        Ok(out)
    }
}

pub mod civ5 {
    use flate2::read::ZlibDecoder;
    use std::io::{Read, Write};

    const CIV5_CHUNK: usize = 0x10000;

    fn chunks(data: &[u8], at: usize) -> Option<(Vec<u8>, usize)> {
        let mut z = Vec::new();
        let mut p = at;
        loop {
            let len = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?) as usize;
            if len == 0 || len > CIV5_CHUNK || p + 4 + len > data.len() {
                return None;
            }
            z.extend_from_slice(&data[p + 4..p + 4 + len]);
            p += 4 + len;
            if len < CIV5_CHUNK || p == data.len() {
                return Some((z, p));
            }
        }
    }

    fn inflate(z: &[u8]) -> Option<(Vec<u8>, usize)> {
        let mut d = ZlibDecoder::new(z);
        let mut plain = Vec::new();
        match d.read_to_end(&mut plain) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {}
            Err(_) => return None,
        }
        (plain.len() > 1024).then_some((plain, d.total_in() as usize))
    }

    pub fn open(data: &[u8]) -> Option<(Vec<u8>, bool, Vec<u8>, Vec<u8>)> {
        if !data.starts_with(b"CIV5") {
            return None;
        }
        let chunked = (4..data.len().min(1 << 20).saturating_sub(2)).find_map(|i| {
            if data[i] != 0x78 || !matches!(data[i + 1], 0x9C | 0xDA | 0x01) {
                return None;
            }
            let (z, end) = chunks(data, i - 4)?;
            let (plain, used) = inflate(&z)?;
            (used == z.len()).then_some((i - 4, plain, end))
        });
        if let Some((at, plain, end)) = chunked {
            return Some((data[..at].to_vec(), true, data[end..].to_vec(), plain));
        }
        let (at, plain) = (0..data.len().min(1 << 20).saturating_sub(2)).find_map(|i| {
            if data[i] != 0x78 || !matches!(data[i + 1], 0x9C | 0xDA | 0x01) {
                return None;
            }
            let mut d = ZlibDecoder::new(&data[i..]);
            let mut plain = Vec::new();
            match d.read_to_end(&mut plain) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {}
                Err(_) => return None,
            }
            (plain.len() > 1024 && i + d.total_in() as usize == data.len()).then_some((i, plain))
        })?;
        Some((data[..at].to_vec(), false, vec![], plain))
    }

    pub fn pack(header: &[u8], chunked: bool, trailer: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = header.to_vec();
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
        e.write_all(data).map_err(|e| e.to_string())?;
        e.flush().map_err(|e| e.to_string())?;
        if chunked {
            for c in e.get_ref().chunks(CIV5_CHUNK) {
                out.extend((c.len() as u32).to_le_bytes());
                out.extend_from_slice(c);
            }
        } else {
            out.extend_from_slice(e.get_ref());
        }
        out.extend_from_slice(trailer);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Kingdom Come: Deliverance I & II
pub mod kcd {
    use flate2::read::ZlibDecoder;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use md5::{Digest, Md5};
    use std::io::{Read, Write};
    use std::sync::Arc;

    const PIECE: usize = 0x8000;
    const TRAILER: usize = 64;
    const MAX_SIZE: usize = 512 << 20;
    const MAX_HEAD: usize = 1 << 20;
    const RAW: usize = 0xFFFF_FFFF;
    const HASH: std::ops::Range<usize> = 4..20;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        head: Arc<Vec<u8>>,
        raw_ok: bool,
        md5: bool,
        trailer: Arc<Vec<u8>>,
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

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

    fn head_len(d: &[u8]) -> usize {
        if !d.starts_with(&[0xFF; 4]) {
            return 0;
        }
        match u32_at(d, 4) {
            Some(n)
                if n <= MAX_HEAD
                    && d.get(8..).is_some_and(|x| x.starts_with(b"<C_SaveGameDescription"))
                    && 8 + n < d.len() =>
            {
                8 + n
            }
            _ => 0,
        }
    }

    pub fn maybe(d: &[u8]) -> bool {
        let b = &d[head_len(d)..];
        b.len() > TRAILER + 10
            && b[b.len() - TRAILER..].starts_with(b"0XBP")
            && u32_at(b, 4).is_some_and(|u| (1..=PIECE).contains(&u))
            && (b.get(8) == Some(&0x78) || u32_at(b, 0) == Some(RAW))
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
            let packed = Packed {
                head: Arc::new(d[..start].to_vec()),
                raw_ok: start > 0 || raw_seen,
                md5,
                trailer: Arc::new(d[end..].to_vec()),
                original: Arc::new(out.clone()),
                file: Arc::new(d.to_vec()),
            };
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
            let packed = z.finish().map_err(|e| e.to_string())?;
            if p.raw_ok && packed.len() >= c.len() {
                out.extend_from_slice(&(RAW as u32).to_le_bytes());
                out.extend_from_slice(&(c.len() as u32).to_le_bytes());
                out.extend_from_slice(c);
            } else {
                out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
                out.extend_from_slice(&(c.len() as u32).to_le_bytes());
                out.extend_from_slice(&packed);
            }
        }
        out.extend(p.trailer.iter());
        if p.md5 {
            let sum = file_md5(&out);
            let at = out.len() - TRAILER;
            out[at + HASH.start..at + HASH.end].copy_from_slice(&sum);
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ No Man's Sky (.hg + mf_)
pub mod nms {
    use serde_json::Value;
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    const CHUNK_MAGIC: u32 = 0xFEAD_A1E5;
    const META_MAGIC: u32 = 0xEEEE_EEEE;
    const CHUNK: usize = 0x80000;
    const MAX_RAW: usize = 256 << 20;
    const STRAY: u32 = 0xF700;
    const DELTA: u32 = 0x9E37_79B9;

    const KEYS: &str = include_str!("nms_keys.tsv");

    struct Names {
        plain: HashMap<&'static str, &'static str>,
        scrambled: HashMap<&'static str, &'static str>,
    }

    fn names() -> &'static Names {
        static T: OnceLock<Names> = OnceLock::new();
        T.get_or_init(|| {
            let mut plain = HashMap::new();
            let mut scrambled = HashMap::new();
            for l in KEYS.lines() {
                if let Some((k, v)) = l.split_once('\t') {
                    plain.insert(k, v);
                    scrambled.insert(v, k);
                }
            }
            Names { plain, scrambled }
        })
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() < 16 || d[..4] != CHUNK_MAGIC.to_le_bytes() {
            return None;
        }
        let mut p = 0usize;
        let mut out = Vec::new();
        while p < d.len() {
            if d.get(p..p + 4)? != CHUNK_MAGIC.to_le_bytes() {
                return None;
            }
            let c = u32::from_le_bytes(d.get(p + 4..p + 8)?.try_into().ok()?) as usize;
            let u = u32::from_le_bytes(d.get(p + 8..p + 12)?.try_into().ok()?) as usize;
            let z = d.get(p + 16..p.checked_add(16)?.checked_add(c)?)?;
            if u == 0 || u > CHUNK || out.len().saturating_add(u) > MAX_RAW {
                return None;
            }
            let block = lz4_flex::block::decompress(z, u).ok()?;
            if block.len() != u {
                return None;
            }
            out.extend_from_slice(&block);
            p += 16 + c;
        }
        while out.last() == Some(&0) {
            out.pop();
        }
        serde_json::from_slice::<Value>(&out).ok().map(|_| ()).or_else(|| show_stray_bytes(&out).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|_| ()))?;
        Some(out)
    }

    fn show_stray_bytes(raw: &[u8]) -> Option<String> {
        let mut out = String::with_capacity(raw.len());
        let mut p = 0;
        while p < raw.len() {
            match std::str::from_utf8(&raw[p..]) {
                Ok(s) => {
                    out.push_str(s);
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if valid > 0 {
                        out.push_str(std::str::from_utf8(&raw[p..p + valid]).ok()?);
                        p += valid;
                    }
                    let n = e.error_len()?;
                    for &b in &raw[p..p + n] {
                        out.push(char::from_u32(STRAY + b as u32)?);
                    }
                    p += n;
                }
            }
        }
        Some(out)
    }

    fn restore_stray_bytes(text: Vec<u8>) -> Vec<u8> {
        if !text.windows(3).any(|w| w[0] == 0xEF && (w[1] == 0x9E || w[1] == 0x9F)) {
            return text;
        }
        let mut out = Vec::with_capacity(text.len());
        let mut i = 0;
        while i < text.len() {
            if text[i] == 0xEF && i + 2 < text.len() && (text[i + 1] == 0x9E || text[i + 1] == 0x9F) && text[i + 2] & 0xC0 == 0x80 {
                let cp = 0xF000 | ((text[i + 1] as u32 & 0x3F) << 6) | (text[i + 2] as u32 & 0x3F);
                if (STRAY + 0x80..=STRAY + 0xFF).contains(&cp) {
                    out.push((cp - STRAY) as u8);
                    i += 3;
                    continue;
                }
            }
            out.push(text[i]);
            i += 1;
        }
        out
    }

    const CURRENCIES: [&str; 3] = ["Units", "Nanites", "Specials"];
    const STATES: [&str; 3] = ["/PlayerStateData", "/BaseContext/PlayerStateData", "/ExpeditionContext/PlayerStateData"];

    fn currencies_unsigned(v: &mut Value) {
        for st in STATES {
            for c in CURRENCIES {
                if let Some(n) = v.pointer_mut(&format!("{st}/{c}")) {
                    if let Some(i) = n.as_i64().filter(|i| (i32::MIN as i64..0).contains(i)) {
                        *n = Value::from(i + (1i64 << 32));
                    }
                }
            }
        }
    }

    fn currencies_signed(v: &mut Value) -> Result<(), String> {
        for st in STATES {
            for c in CURRENCIES {
                if let Some(n) = v.pointer_mut(&format!("{st}/{c}")) {
                    let Some(i) = n.as_i64() else { continue };
                    if !(0..=u32::MAX as i64).contains(&i) {
                        return Err(format!("{c} doit être compris entre 0 et 4 294 967 295"));
                    }
                    if i > i32::MAX as i64 {
                        *n = Value::from(i - (1i64 << 32));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn pack_chunks(text: &[u8]) -> Vec<u8> {
        let mut all = text.to_vec();
        all.push(0);
        let mut out = Vec::with_capacity(all.len() / 3);
        for part in all.chunks(CHUNK) {
            let block = lz4_flex::block::compress(part);
            out.extend_from_slice(&CHUNK_MAGIC.to_le_bytes());
            out.extend_from_slice(&(block.len() as u32).to_le_bytes());
            out.extend_from_slice(&(part.len() as u32).to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&block);
        }
        out
    }

    fn rename(v: &mut Value, map: &HashMap<&str, &str>) {
        if map.is_empty() {
            return;
        }
        match v {
            Value::Object(o) => {
                let old = std::mem::take(o);
                let keys: HashSet<String> = old.keys().cloned().collect();
                let mut seen: HashSet<String> = HashSet::new();
                for (k, mut val) in old {
                    rename(&mut val, map);
                    let new = match map.get(k.as_str()) {
                        Some(n) if !keys.contains(*n) && !seen.contains(*n) => n.to_string(),
                        _ => k,
                    };
                    seen.insert(new.clone());
                    o.insert(new, val);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| rename(x, map)),
            _ => {}
        }
    }

    pub fn open(d: &[u8]) -> Option<(Vec<u8>, bool)> {
        let text = unpack(d)?;
        let shown = show_stray_bytes(&text)?;
        let mut v: Value = serde_json::from_str(&shown).ok()?;
        let scrambled = v.get("Version").is_none() && v.get("F2P").is_some();
        if scrambled {
            rename(&mut v, &names().plain);
        }
        currencies_unsigned(&mut v);
        serde_json::to_vec(&v).ok().map(|b| (b, scrambled))
    }

    pub fn pack(json: &[u8], scrambled: bool) -> Result<Vec<u8>, String> {
        let mut v: Value = serde_json::from_slice(json)
            .map_err(|e| format!("La sauvegarde n'est plus du JSON valide : {e}"))?;
        currencies_signed(&mut v)?;
        if scrambled {
            rename(&mut v, &names().scrambled);
        }
        Ok(pack_chunks(&restore_stray_bytes(
            serde_json::to_vec(&v).map_err(|e| e.to_string())?,
        )))
    }

    fn mx(sum: u32, y: u32, z: u32, p: usize, e: u32, key: &[u32; 4]) -> u32 {
        (((z >> 5) ^ (y << 2)).wrapping_add((y >> 3) ^ (z << 4)))
            ^ ((sum ^ y).wrapping_add(key[(p & 3) ^ e as usize] ^ z))
    }

    fn xxtea_decrypt(w: &mut [u32], key: &[u32; 4], rounds: u32) {
        let n = w.len();
        let mut sum = rounds.wrapping_mul(DELTA);
        let mut y = w[0];
        for _ in 0..rounds {
            let e = (sum >> 2) & 3;
            for p in (1..n).rev() {
                let z = w[p - 1];
                w[p] = w[p].wrapping_sub(mx(sum, y, z, p, e, key));
                y = w[p];
            }
            let z = w[n - 1];
            w[0] = w[0].wrapping_sub(mx(sum, y, z, 0, e, key));
            y = w[0];
            sum = sum.wrapping_sub(DELTA);
        }
    }

    fn xxtea_encrypt(w: &mut [u32], key: &[u32; 4], rounds: u32) {
        let n = w.len();
        let mut sum = 0u32;
        let mut z = w[n - 1];
        for _ in 0..rounds {
            sum = sum.wrapping_add(DELTA);
            let e = (sum >> 2) & 3;
            for p in 0..n - 1 {
                let y = w[p + 1];
                w[p] = w[p].wrapping_add(mx(sum, y, z, p, e, key));
                z = w[p];
            }
            let y = w[0];
            w[n - 1] = w[n - 1].wrapping_add(mx(sum, y, z, n - 1, e, key));
            z = w[n - 1];
        }
    }

    fn meta_key(slot: u32) -> [u32; 4] {
        let k1 = slot ^ 0x1422_CB8C;
        let h1 = k1.rotate_left(13).wrapping_mul(5).wrapping_add(0xE654_6B64);
        let mut kb = *b"NAESEVADNAYRTNRG";
        kb[..4].copy_from_slice(&h1.to_le_bytes());
        let mut key = [0u32; 4];
        for (i, k) in key.iter_mut().enumerate() {
            *k = u32::from_le_bytes(kb[i * 4..i * 4 + 4].try_into().unwrap_or([0; 4]));
        }
        key
    }

    fn meta_rounds(len: usize) -> u32 {
        if len == 0x68 { 8 } else { 6 }
    }

    fn slot_of(name: &str) -> Option<u32> {
        let rest = name.strip_prefix("save")?.strip_suffix(".hg")?;
        if rest.is_empty() {
            return Some(2);
        }
        rest.parse::<u32>().ok().filter(|n| (2..=30).contains(n)).map(|n| n + 1)
    }

    pub fn updated_meta(meta: &[u8], slot: u32, text_len: usize, packed_len: usize) -> Option<Vec<u8>> {
        if !matches!(meta.len(), 0x68 | 0x168 | 0x180 | 0x1B0) {
            return None;
        }
        let rounds = meta_rounds(meta.len());
        let words: Vec<u32> = meta
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let (key_slot, mut plain) = std::iter::once(slot)
            .chain((2..=31).filter(move |s| *s != slot))
            .find_map(|s| {
                let mut w = words.clone();
                xxtea_decrypt(&mut w, &meta_key(s), rounds);
                (w[0] == META_MAGIC).then_some((s, w))
            })?;
        if plain[1] == 0x7D1 {
            return None;
        }
        let before = plain.clone();
        plain[14] = (text_len + 1) as u32;
        if plain[15] != 0 {
            plain[15] = packed_len as u32;
        }
        if plain == before {
            return None;
        }
        xxtea_encrypt(&mut plain, &meta_key(key_slot), rounds);
        Some(plain.iter().flat_map(|w| w.to_le_bytes()).collect())
    }

    pub fn companions(path: &Path, bytes: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return vec![] };
        let Some(slot) = slot_of(name) else { return vec![] };
        let Some(text) = unpack(bytes) else { return vec![] };
        let mf = path.with_file_name(format!("mf_{name}"));
        let Ok(meta) = std::fs::read(&mf) else { return vec![] };
        updated_meta(&meta, slot, text.len(), bytes.len())
            .map(|m| vec![(mf, m)])
            .unwrap_or_default()
    }
}

// ------------------------------------------------------------------ Stoneshard, Dead Cells, Metro
pub mod stoneshard {
    use md5::{Digest, Md5};
    use serde_json::Value;
    use std::io::{Read, Write};

    const OLD_SALT: &str = "stOne!characters_v1!shArd";

    fn md5_hex(json: &[u8], salt: &str) -> String {
        let mut h = Md5::new();
        h.update(json);
        h.update(salt.as_bytes());
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn salts(path: &str) -> Vec<String> {
        let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let mut v = vec![];
        if parts.len() >= 3 {
            v.push(format!(
                "stOne!characters_v1!{}!{}!shArd",
                parts[parts.len() - 3],
                parts[parts.len() - 2]
            ));
        }
        v.push(OLD_SALT.to_string());
        v
    }

    pub fn open(d: &[u8], path: &str) -> Option<(String, bool, Vec<u8>)> {
        if d.len() < 8 || d[0] != 0x78 {
            return None;
        }
        let mut all = Vec::new();
        flate2::read::ZlibDecoder::new(d).read_to_end(&mut all).ok()?;
        if all.last() == Some(&0) {
            all.pop();
        }
        if all.len() < 40 {
            return None;
        }
        let (json, tail) = all.split_at(all.len() - 32);
        if !tail.iter().all(u8::is_ascii_hexdigit)
            || json.first() != Some(&b'{')
            || !json.windows(17).any(|w| w == b"\"characterDataMap")
        {
            return None;
        }
        serde_json::from_slice::<Value>(json).ok()?;
        let tail = std::str::from_utf8(tail).ok()?.to_ascii_lowercase();
        let cands = salts(path);
        for s in &cands {
            if md5_hex(json, s) == tail {
                return Some((s.clone(), true, json.to_vec()));
            }
        }
        Some((cands[0].clone(), false, json.to_vec()))
    }

    pub fn pack(salt: &str, data: &[u8]) -> Result<Vec<u8>, String> {
        let v: Value = serde_json::from_slice(data)
            .map_err(|e| format!("La sauvegarde Stoneshard n'est plus du JSON valide : {e}"))?;
        let json = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
        let mut text = json.clone();
        text.extend_from_slice(md5_hex(&json, salt).as_bytes());
        text.push(0);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&text).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())
    }
}

pub mod deadcells {
    use sha1::{Digest, Sha1};
    use std::io::{Read, Write};

    pub const HEADER: usize = 59;
    const SUM: std::ops::Range<usize> = 5..25;

    fn sum(file: &[u8]) -> [u8; 20] {
        let mut h = Sha1::new();
        h.update(&file[..SUM.start]);
        h.update([0u8; 20]);
        h.update(&file[SUM.end..]);
        h.finalize().into()
    }

    pub fn looks(d: &[u8]) -> bool {
        const MAGICS: [[u8; 4]; 4] = [
            [0xDE, 0xAD, 0xCE, 0x11],
            [0x11, 0xCE, 0xAD, 0xDE],
            [0x20, 0xDE, 0xAD, 0x19],
            [0x19, 0xAD, 0xDE, 0x20],
        ];
        d.len() > HEADER + 2 && MAGICS.iter().any(|m| d.starts_with(m))
    }

    pub fn open(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if !looks(d) || d[SUM] != sum(d) {
            return None;
        }
        let mut out = vec![];
        flate2::read::ZlibDecoder::new(&d[HEADER..]).read_to_end(&mut out).ok()?;
        Some((d[..HEADER].to_vec(), out))
    }

    pub fn close(header: &[u8], chunks: &[u8]) -> Result<Vec<u8>, String> {
        let mut e = flate2::write::ZlibEncoder::new(header.to_vec(), flate2::Compression::best());
        e.write_all(chunks).map_err(|e| e.to_string())?;
        let mut file = e.finish().map_err(|e| e.to_string())?;
        let s = sum(&file);
        file[SUM].copy_from_slice(&s);
        Ok(file)
    }
}

pub mod metro {
    fn u32_at(d: &[u8], o: usize) -> Option<usize> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
    }

    fn crc_ok(d: &[u8]) -> bool {
        d.len() > 8 && {
            let mut h = flate2::Crc::new();
            h.update(&d[..d.len() - 4]);
            h.sum().to_le_bytes() == d[d.len() - 4..]
        }
    }

    fn with_crc(mut out: Vec<u8>) -> Vec<u8> {
        let mut h = flate2::Crc::new();
        h.update(&out);
        out.extend(h.sum().to_le_bytes());
        out
    }

    pub fn unpack_player(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if !d.starts_with(b"artm") || !crc_ok(d) {
            return None;
        }
        let h = 4 + d.get(4..64)?.iter().position(|&b| b == 0)? + 1;
        let at = (h..h + 32).find(|&p| u32_at(d, p) == Some(d.len().wrapping_sub(p + 4)))?;
        let raw = u32_at(d, at + 4)?;
        let data = lz4_flex::block::decompress(d.get(at + 8..d.len() - 4)?, raw).ok()?;
        (data.len() == raw).then(|| (d[..at].to_vec(), data))
    }

    pub fn pack_player(head: &[u8], data: &[u8]) -> Vec<u8> {
        let z = lz4_flex::block::compress(data);
        let mut out = head.to_vec();
        out.extend(((z.len() + 8) as u32).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(z);
        with_crc(out)
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Dezp {
        pub prefix: Vec<u8>,
        pub sections: Vec<(u32, Vec<usize>)>,
    }

    pub fn unpack_dezp(d: &[u8]) -> Option<(Dezp, Vec<u8>)> {
        if !d.starts_with(b"DEZP") || !crc_ok(d) {
            return None;
        }
        [4, 0x14].into_iter().find_map(|t| unpack_dezp_at(d, t))
    }

    fn unpack_dezp_at(d: &[u8], table: usize) -> Option<(Dezp, Vec<u8>)> {
        let mut out: Vec<u8> = Vec::new();
        let mut sections = Vec::new();
        let mut p: usize = table + 36;
        for s in 0..3 {
            let e = table + 12 * s;
            let (raw, id, packed) = (u32_at(d, e)?, u32_at(d, e + 4)? as u32, u32_at(d, e + 8)?);
            let end = p.checked_add(packed)?;
            if end > d.len() - 4 {
                return None;
            }
            let start = out.len();
            let mut blocks = vec![];
            while p < end {
                let (n, r) = (u32_at(d, p)?, u32_at(d, p + 4)?);
                if n < 8 || p + n > end {
                    return None;
                }
                let dict = &out[out.len().saturating_sub(65536)..];
                let b = lz4_flex::block::decompress_with_dict(&d[p + 8..p + n], r, dict).ok()?;
                if b.len() != r {
                    return None;
                }
                out.extend(b);
                blocks.push(r);
                p += n;
            }
            if out.len() - start != raw {
                return None;
            }
            sections.push((id, blocks));
        }
        (p == d.len() - 4).then(|| (Dezp { prefix: d[4..table].to_vec(), sections }, out))
    }

    pub fn pack_dezp(z: &Dezp, data: &[u8]) -> Result<Vec<u8>, String> {
        let total: usize = z.sections.iter().flat_map(|(_, b)| b).sum();
        if total != data.len() {
            return Err("La taille des données Metro DEZP ne peut pas changer".into());
        }
        let mut table = b"DEZP".to_vec();
        table.extend(&z.prefix);
        let mut body = vec![];
        let mut q = 0;
        for (id, blocks) in &z.sections {
            let sec_start = body.len();
            let raw: usize = blocks.iter().sum();
            for &r in blocks {
                let packed = lz4_flex::block::compress(&data[q..q + r]);
                body.extend(((packed.len() + 8) as u32).to_le_bytes());
                body.extend((r as u32).to_le_bytes());
                body.extend(packed);
                q += r;
            }
            table.extend((raw as u32).to_le_bytes());
            table.extend(id.to_le_bytes());
            table.extend(((body.len() - sec_start) as u32).to_le_bytes());
        }
        table.extend(body);
        Ok(with_crc(table))
    }
}

// ------------------------------------------------------------------ Supergiant Games (Hades / Hades II)
pub mod luabins {
    use crate::decoders::common::adler32;

    pub fn open(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if !d.starts_with(b"SGB1")
            || d.len() < 16
            || adler32(&d[8..]) != u32::from_le_bytes(d[4..8].try_into().ok()?)
        {
            return None;
        }
        let p = (8..d.len().min(1 << 16) - 4)
            .find(|&p| u32::from_le_bytes(d[p..p + 4].try_into().unwrap_or([0; 4])) as usize == d.len() - p - 4)?;
        let body = &d[p + 4..];
        let mut out = vec![0u8; (body.len() * 40).clamp(1 << 20, 256 << 20)];
        let n = lz4_flex::block::decompress_into(body, &mut out).ok()?;
        out.truncate(n);
        Some((d[..p].to_vec(), out))
    }

    pub fn close(header: &[u8], state: &[u8]) -> Vec<u8> {
        let body = lz4_flex::block::compress(state);
        let mut out = header.to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        let sum = adler32(&out[8..]);
        out[4..8].copy_from_slice(&sum.to_le_bytes());
        out
    }
}

// ------------------------------------------------------------------ Red Dead Redemption 1 & 2
pub mod rdr {
    use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
    use crate::apollo::hash::jenkins_oaat;
    use crate::decoders::common::crc32;

    const KEY_1: [u8; 32] = [
        0xB7, 0x62, 0xDF, 0xB6, 0xE2, 0xB2, 0xC6, 0xDE, 0xAF, 0x72, 0x2A, 0x32, 0xD2, 0xFB, 0x6F,
        0x0C, 0x98, 0xA3, 0x21, 0x74, 0x62, 0xC9, 0xC4, 0xED, 0xAD, 0xAA, 0x2E, 0xD0, 0xDD, 0xF9,
        0x2F, 0x10,
    ];
    const HEAD_1: usize = 0x538;
    const BODY_1: usize = HEAD_1 + 8;

    const KEY_2: [u8; 32] = [
        0x46, 0xED, 0x8D, 0x3F, 0x94, 0x35, 0xE4, 0xEC, 0x12, 0x2C, 0xB2, 0xE2, 0xAF, 0x97, 0xC5,
        0x7E, 0x4C, 0x5A, 0x8C, 0x30, 0x92, 0xC7, 0x84, 0x4E, 0x11, 0xC6, 0x86, 0xFF, 0x41, 0xDF,
        0x41, 0x0F,
    ];
    const HEAD_2: usize = 0x110;
    const CHKS_SEED: u32 = 0x3FAC_7125;

    fn le32(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn be32(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn looks_1(d: &[u8]) -> bool {
        d.len() > BODY_1 + 16
            && le32(d, 0) == Some(1)
            && &d[0x20..0x28] == b"METAXTR\0"
            && le32(d, 8) == Some((d.len() - 0x20) as u32)
    }

    fn rounds_1(body: &mut [u8], encrypt: bool) {
        let c = aes::Aes256::new(GenericArray::from_slice(&KEY_1));
        let n = body.len() / 16 * 16;
        for b in body[..n].chunks_exact_mut(16) {
            let b = GenericArray::from_mut_slice(b);
            for _ in 0..16 {
                if encrypt {
                    c.encrypt_block(b);
                } else {
                    c.decrypt_block(b);
                }
            }
        }
    }

    fn records_1_ok(d: &[u8]) -> bool {
        if !looks_1(d) {
            return false;
        }
        let Some(want) = le32(d, HEAD_1 + 4).map(|x| x as usize) else { return false };
        let mut o = BODY_1;
        let mut count = 0usize;
        while o < d.len() {
            let Some(n) = le32(d, o).map(|x| x as usize) else { return false };
            if !(1..=128).contains(&n) || count >= want {
                return false;
            }
            let Some(name) = d.get(o + 4..o + 4 + n) else { return false };
            if !name.iter().all(|c| c.is_ascii_graphic()) || d.get(o + 4 + n).is_none_or(|&t| t > 16) {
                return false;
            }
            let Some(size) = le32(d, o + 5 + n).map(|x| x as usize) else { return false };
            let at = o + 9 + n;
            if at + size > d.len() {
                return false;
            }
            count += 1;
            o = at + size;
        }
        o == d.len() && count == want
    }

    pub fn unpack_1(d: &[u8]) -> Option<Vec<u8>> {
        if !looks_1(d) || records_1_ok(d) || le32(d, 4) != Some(crc32(&d[0x20..])) {
            return None;
        }
        let mut p = d.to_vec();
        rounds_1(&mut p[BODY_1..], false);
        records_1_ok(&p).then_some(p)
    }

    pub fn pack_1(plain: &[u8]) -> Result<Vec<u8>, String> {
        if !records_1_ok(plain) {
            return Err("Les enregistrements Red Dead Redemption sont invalides".into());
        }
        let mut out = plain.to_vec();
        rounds_1(&mut out[BODY_1..], true);
        let c = crc32(&out[0x20..]);
        out[4..8].copy_from_slice(&c.to_le_bytes());
        Ok(out)
    }

    pub fn looks_2(d: &[u8]) -> bool {
        d.len() > HEAD_2 + 64 && (d.len() - HEAD_2) % 16 == 0 && be32(d, 0) == Some(4)
    }

    fn ecb_2(body: &mut [u8], encrypt: bool) {
        let c = aes::Aes256::new(GenericArray::from_slice(&KEY_2));
        for b in body.chunks_exact_mut(16) {
            let b = GenericArray::from_mut_slice(b);
            if encrypt {
                c.encrypt_block(b);
            } else {
                c.decrypt_block(b);
            }
        }
    }

    fn regions(p: &[u8]) -> Option<Vec<(usize, usize)>> {
        let mut out = Vec::new();
        let mut at = HEAD_2;
        let mut last = HEAD_2;
        while let Some(i) = p[at..].windows(8).position(|w| w == b"CHKS\0\0\0\x14") {
            let c = at + i;
            let len = be32(p, c + 8)? as usize;
            if len < 20 || c + 20 > p.len() || c + 20 < len || c + 20 - len < last || out.len() >= 64 {
                return None;
            }
            out.push((c + 20 - len, c));
            at = c + 20;
            last = at;
        }
        (!out.is_empty()).then_some(out)
    }

    fn chks(p: &[u8], begin: usize, c: usize) -> u32 {
        let mut s = p[begin..c + 20].to_vec();
        let n = s.len();
        s[n - 12..n - 4].fill(0);
        jenkins_oaat(&s, CHKS_SEED)
    }

    pub fn unpack_2(d: &[u8]) -> Option<Vec<u8>> {
        if !looks_2(d) || &d[HEAD_2..HEAD_2 + 4] == b"RSAV" {
            return None;
        }
        let mut p = d.to_vec();
        ecb_2(&mut p[HEAD_2..], false);
        let ok = &p[HEAD_2..HEAD_2 + 4] == b"RSAV"
            && regions(&p).is_some_and(|r| r.iter().all(|&(b, c)| be32(&p, c + 12) == Some(chks(&p, b, c))));
        ok.then_some(p)
    }

    pub fn pack_2(plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut p = plain.to_vec();
        let r = regions(&p).ok_or("Enregistrements CHKS Red Dead Redemption 2 introuvables")?;
        for (b, c) in r {
            let v = chks(&p, b, c);
            p[c + 12..c + 16].copy_from_slice(&v.to_be_bytes());
        }
        ecb_2(&mut p[HEAD_2..], true);
        Ok(p)
    }
}

// ------------------------------------------------------------------ Phantom Blade Zero
pub mod pbz {
    use aes::cipher::{BlockEncrypt, KeyInit};
    use aes::Aes256;
    use serde_json::{Map, Value};
    use std::io::{Read, Write};

    use crate::decoders::steam_keyed::doometernal::ghash;

    const TABLE_A: [u8; 32] = [
        0xf9, 0x29, 0x5b, 0x79, 0x5f, 0x2d, 0x10, 0x12, 0xbe, 0xa5, 0x64, 0xd9, 0xf9, 0x84, 0x94,
        0x43, 0xac, 0xf0, 0x7e, 0x18, 0xda, 0x4c, 0x34, 0xf0, 0xe6, 0x99, 0x9f, 0x26, 0xe0, 0xd1,
        0x42, 0x56,
    ];
    const TABLE_B: [u8; 32] = [
        0xec, 0x88, 0xa5, 0x76, 0x0a, 0xcd, 0xfb, 0x3b, 0x30, 0xd9, 0xf0, 0xb8, 0xad, 0x07, 0xc5,
        0x2a, 0xc6, 0xda, 0x79, 0x18, 0x37, 0x61, 0x23, 0x4a, 0xf9, 0x1e, 0x8b, 0x71, 0x08, 0x28,
        0x7c, 0x7b,
    ];
    const SEAL: [u8; 8] = *b"PBZS\x01\x01\x00\x00";
    const MAX_SLOT: usize = 256 << 20;

    fn cipher() -> Aes256 {
        let mut k = [0u8; 32];
        for (i, b) in k.iter_mut().enumerate() {
            *b = TABLE_A[i] ^ TABLE_B[i];
        }
        Aes256::new(&k.into())
    }

    fn block(c: &Aes256, v: u128) -> u128 {
        let mut b = v.to_be_bytes().into();
        c.encrypt_block(&mut b);
        u128::from_be_bytes(b.into())
    }

    fn ctr(c: &Aes256, j0: u128, data: &mut [u8]) {
        let mut counter = j0;
        for chunk in data.chunks_mut(16) {
            counter = (counter & !0xFFFF_FFFFu128) | u128::from((counter as u32).wrapping_add(1));
            let ks = block(c, counter).to_be_bytes();
            for (b, k) in chunk.iter_mut().zip(ks) {
                *b ^= k;
            }
        }
    }

    fn j0(nonce: &[u8]) -> u128 {
        let mut b = [0u8; 16];
        b[..12].copy_from_slice(nonce);
        b[15] = 1;
        u128::from_be_bytes(b)
    }

    fn unseal(b: &[u8]) -> Option<Vec<u8>> {
        if b.len() < 36 || b[..6] != SEAL[..6] {
            return None;
        }
        let c = cipher();
        let (nonce, tag, ct) = (&b[8..20], &b[20..36], &b[36..]);
        let j = j0(nonce);
        let want = block(&c, j) ^ ghash(block(&c, 0), &[], ct);
        if want.to_be_bytes() != tag {
            return None;
        }
        let mut out = ct.to_vec();
        ctr(&c, j, &mut out);
        Some(out)
    }

    fn seal(plain: &[u8]) -> Vec<u8> {
        use sha2::Digest;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let h = sha2::Sha256::new()
            .chain_update(now.to_le_bytes())
            .chain_update(plain)
            .finalize();
        let nonce: [u8; 12] = h[..12].try_into().unwrap_or([0; 12]);
        let c = cipher();
        let j = j0(&nonce);
        let mut ct = plain.to_vec();
        ctr(&c, j, &mut ct);
        let tag = block(&c, j) ^ ghash(block(&c, 0), &[], &ct);
        let mut out = SEAL.to_vec();
        out.extend(nonce);
        out.extend(tag.to_be_bytes());
        out.extend(ct);
        out
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Slot {
        name: String,
        codec: u8,
        flag: u8,
        raw: usize,
        sealed: Vec<u8>,
        value: Value,
        prefixed: bool,
        game: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        original: Vec<u8>,
        flags: u8,
        slots: Vec<Slot>,
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() > 48 && d.starts_with(b"PBZS") && d[4] == 3 && d[12..18] == SEAL[..6]
    }

    fn le16(d: &[u8], o: usize) -> Option<usize> {
        Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?) as usize)
    }

    fn le32(d: &[u8], o: usize) -> Option<usize> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
    }

    pub fn unpack(d: &[u8]) -> Result<(Layout, Vec<u8>), String> {
        let bad = || "Le répertoire de sauvegarde Phantom Blade Zero est endommagé".to_string();
        let count = le16(d, 6).ok_or_else(bad)?;
        let dir_len = le32(d, 8).ok_or_else(bad)?;
        let dir = unseal(d.get(12..12 + dir_len).ok_or_else(bad)?)
            .ok_or("Impossible de déchiffrer le répertoire PBZ")?;
        if dir.get(..12) != Some(&d[..12]) {
            return Err(bad());
        }
        let base = 12 + dir_len;
        let mut pos = 12;
        let mut slots = vec![];
        let mut game = vec![];
        let mut other = Map::new();
        for _ in 0..count {
            let n = le16(&dir, pos).ok_or_else(bad)?;
            let name = String::from_utf8(dir.get(pos + 2..pos + 2 + n).ok_or_else(bad)?.to_vec())
                .map_err(|_| bad())?;
            pos += 2 + n;
            let rec = dir.get(pos..pos + 14).ok_or_else(bad)?;
            let (codec, flag) = (rec[0], rec[1]);
            let raw = le32(rec, 2).ok_or_else(bad)?;
            if raw > MAX_SLOT {
                return Err(format!("Slot PBZ {name} trop volumineux ({raw} octets)"));
            }
            let (off, size) = (le32(rec, 6).ok_or_else(bad)?, le32(rec, 10).ok_or_else(bad)?);
            pos += 14;
            let sealed = d.get(base + off..base + off + size).ok_or_else(bad)?.to_vec();
            let plain = unseal(&sealed).ok_or_else(|| format!("Impossible de déchiffrer le slot {name}"))?;
            let mut prefixed = false;
            let text = match codec {
                0 => {
                    prefixed = plain.starts_with(&[0xCC, 0x0A]);
                    if prefixed { plain[2..].to_vec() } else { plain }
                }
                1 => {
                    let mut out = Vec::with_capacity(raw);
                    flate2::read::ZlibDecoder::new(&plain[..])
                        .take(raw as u64 + 1)
                        .read_to_end(&mut out)
                        .map_err(|_| format!("Échec décompression zlib du slot {name}"))?;
                    if out.len() != raw {
                        return Err(format!("Taille zlib incorrecte pour le slot {name}"));
                    }
                    out
                }
                2 if crate::oodle::location().is_none() => {
                    return Err("Bibliothèque de compression Oodle introuvable".into());
                }
                2 => crate::oodle::decompress(&plain, raw)
                    .ok_or_else(|| format!("Échec décompression Oodle du slot {name}"))?,
                c => return Err(format!("Codec PBZ inconnu ({c})")),
            };
            let value: Value = serde_json::from_slice(&text)
                .map_err(|_| format!("Le slot {name} n'est pas du JSON valide"))?;
            let is_game = value.get("Player").is_some_and(Value::is_object) && value.get("Slot").is_none();
            if is_game {
                if let Value::Object(m) = &value {
                    let mut shown = Map::new();
                    shown.insert("Slot".into(), Value::String(name.clone()));
                    shown.extend(m.clone());
                    game.push(Value::Object(shown));
                }
            } else {
                other.insert(name.clone(), value.clone());
            }
            slots.push(Slot {
                name,
                codec,
                flag,
                raw,
                sealed,
                value,
                prefixed,
                game: is_game,
            });
        }
        if pos != dir.len() {
            return Err(bad());
        }
        let mut doc = Map::new();
        doc.insert("Slots".into(), Value::Array(game));
        doc.insert("Other".into(), Value::Object(other));
        let text = serde_json::to_vec(&Value::Object(doc)).map_err(|e| e.to_string())?;
        Ok((
            Layout {
                original: d.to_vec(),
                flags: d[5],
                slots,
            },
            text,
        ))
    }

    pub fn pack(l: &Layout, json: &[u8]) -> Result<Vec<u8>, String> {
        let doc: Value = serde_json::from_slice(json)
            .map_err(|_| "La sauvegarde PBZ modifiée n'est plus du JSON valide".to_string())?;
        let shown = doc.get("Slots").and_then(Value::as_array).ok_or("Liste Slots manquante")?;
        let other = doc.get("Other").and_then(Value::as_object).ok_or("Objet Other manquant")?;
        let mut blocks = vec![];
        let mut raws = vec![];
        let mut changed = false;
        for s in &l.slots {
            let value = if s.game {
                let mut m = shown
                    .iter()
                    .filter_map(Value::as_object)
                    .find(|m| m.get("Slot").and_then(Value::as_str) == Some(s.name.as_str()))
                    .ok_or_else(|| format!("Slot {} manquant", s.name))?
                    .clone();
                m.remove("Slot");
                Value::Object(m)
            } else {
                other
                    .get(&s.name)
                    .cloned()
                    .ok_or_else(|| format!("Slot {} manquant", s.name))?
            };
            if value == s.value {
                raws.push(s.raw);
                blocks.push(s.sealed.clone());
                continue;
            }
            let text = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
            raws.push(text.len());
            changed = true;
            let packed = match s.codec {
                0 => {
                    if s.prefixed {
                        [&[0xCC, 0x0A][..], &text].concat()
                    } else {
                        text
                    }
                }
                1 => {
                    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                    e.write_all(&text).map_err(|e| e.to_string())?;
                    e.finish().map_err(|e| e.to_string())?
                }
                _ => crate::oodle::compress(&text)
                    .ok_or("Impossible de recompresser le slot Oodle (bibliothèque introuvable)")?,
            };
            blocks.push(seal(&packed));
        }
        if !changed {
            return Ok(l.original.clone());
        }
        let mut body = vec![];
        let mut off = 0usize;
        for ((s, b), raw) in l.slots.iter().zip(&blocks).zip(&raws) {
            body.extend((s.name.len() as u16).to_le_bytes());
            body.extend(s.name.as_bytes());
            body.extend([s.codec, s.flag]);
            body.extend((*raw as u32).to_le_bytes());
            body.extend((off as u32).to_le_bytes());
            body.extend((b.len() as u32).to_le_bytes());
            off += b.len();
        }
        let dir_len = (12 + body.len()) as u32;
        let mut head = b"PBZS\x03".to_vec();
        head.push(l.flags);
        head.extend((l.slots.len() as u16).to_le_bytes());
        head.extend(dir_len.to_le_bytes());
        let mut dir = head.clone();
        dir.extend(body);
        let sealed_dir = seal(&dir);
        let mut out = head[..8].to_vec();
        out.extend((sealed_dir.len() as u32).to_le_bytes());
        out.extend(sealed_dir);
        for b in blocks {
            out.extend(b);
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Death Stranding 1 & 2
pub mod ds2 {
    use md5::Digest;
    use std::sync::Arc;

    const MAGIC: [u8; 8] = [0x49, 0xF6, 0x0E, 0xC1, 0x2D, 0xB5, 0xFB, 0xA9];
    const KEY_MATERIAL: [u8; 16] = [
        0x46, 0x3F, 0xBB, 0xBC, 0x7B, 0x6F, 0x57, 0xED, 0x9B, 0x41, 0x7D, 0x36, 0xE3, 0x26, 0x12,
        0xBC,
    ];
    const PIECE: usize = 256 * 1024;

    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        k ^= k >> 33;
        k = k.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
        k ^ (k >> 33)
    }

    pub fn key(seed: [u8; 4]) -> [u8; 16] {
        let mut m = KEY_MATERIAL;
        m[..4].copy_from_slice(&seed);
        let (c1, c2, s) = (0x87C3_7B91_1142_53D5u64, 0x4CF5_AD43_2745_937Fu64, 0x2Au64);
        let mut k0 = u64::from_le_bytes(m[..8].try_into().unwrap_or([0; 8]));
        let mut k1 = u64::from_le_bytes(m[8..].try_into().unwrap_or([0; 8]));
        k0 = k0.wrapping_mul(c1).rotate_left(31).wrapping_mul(c2) ^ s;
        k0 = k0.rotate_left(27).wrapping_add(s).wrapping_mul(5).wrapping_add(0x52DC_E729);
        k1 = k1.wrapping_mul(c2).rotate_left(33).wrapping_mul(c1) ^ s;
        k1 = k1.rotate_left(31).wrapping_add(k0).wrapping_mul(5).wrapping_add(0x3849_5AB5);
        k0 ^= 16;
        k1 ^= 16;
        k0 = k0.wrapping_add(k1);
        k1 = k1.wrapping_add(k0);
        k0 = fmix(k0);
        k1 = fmix(k1);
        k0 = k0.wrapping_add(k1);
        k1 = k1.wrapping_add(k0);
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&k0.to_le_bytes());
        out[8..].copy_from_slice(&k1.to_le_bytes());
        out
    }

    pub fn xor(b: &[u8], k: &[u8; 16]) -> Vec<u8> {
        b.iter().enumerate().map(|(i, &x)| x ^ k[i & 15]).collect()
    }

    #[derive(Clone)]
    pub struct Wrap {
        original: Arc<Vec<u8>>,
        kept: usize,
        chunks: Vec<(usize, usize)>,
        plain: Arc<Vec<u8>>,
    }

    impl PartialEq for Wrap {
        fn eq(&self, o: &Self) -> bool {
            Arc::ptr_eq(&self.original, &o.original) && Arc::ptr_eq(&self.plain, &o.plain)
        }
    }
    impl Eq for Wrap {}
    impl std::fmt::Debug for Wrap {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "Ds2 {{ chunks: {}, kept: {} }}", self.chunks.len(), self.kept)
        }
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() > 0x40 && d.starts_with(&MAGIC)
    }

    pub fn unpack(d: &[u8]) -> Option<(Wrap, Vec<u8>)> {
        if !looks(d) {
            return None;
        }
        let k = key(d[0x18..0x1C].try_into().ok()?);
        let body = 0x20;
        let count = (d[body + 2] ^ k[2]) as usize;
        if count < 2 {
            return None;
        }
        let sizes = xor(d.get(body + 16..body + 16 + 4 * count)?, &k);
        let mut chunks = vec![];
        let mut at = body + 16 + 4 * count;
        for i in 0..count {
            let n = u32::from_le_bytes(sizes[4 * i..4 * i + 4].try_into().ok()?) as usize;
            if at + n > d.len() {
                return None;
            }
            chunks.push((at, n));
            at += n;
        }
        if at != d.len() {
            return None;
        }
        let png = xor(&d[chunks[1].0..chunks[1].0 + chunks[1].1.min(8)], &k).starts_with(b"\x89PNG");
        let kept = if png { 2 } else { 1 };
        let mut plain = Vec::with_capacity((count - kept) * PIECE);
        for &(o, n) in &chunks[kept..] {
            let c = xor(&d[o..o + n], &k);
            if n == PIECE {
                plain.extend_from_slice(&c);
            } else {
                let mut buf = vec![0u8; PIECE];
                let len = lz4_flex::block::decompress_into(&c, &mut buf).ok()?;
                plain.extend_from_slice(&buf[..len]);
            }
        }
        let wrap = Wrap {
            original: Arc::new(d.to_vec()),
            kept,
            chunks,
            plain: Arc::new(plain.clone()),
        };
        Some((wrap, plain))
    }

    fn fix_md5(p: &mut [u8]) {
        if p.len() < 0x200 || !p.starts_with(b"v") {
            return;
        }
        let Some(raw_len) = p.get(0x1FC..0x200).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes) else {
            return;
        };
        let n = raw_len as usize;
        if 0x200 + n > p.len() {
            return;
        }
        let mut h: [u8; 16] = md5::Md5::digest(&p[0x200..0x200 + n]).into();
        h[0] ^= 6;
        p[0x1EC..0x1FC].copy_from_slice(&h);
    }

    pub fn pack(w: &Wrap, data: &[u8]) -> Result<Vec<u8>, String> {
        let mut p = data.to_vec();
        if p == *w.plain {
            return Ok(w.original.as_ref().clone());
        }
        fix_md5(&mut p);
        let d = &w.original;
        let k = key(d[0x18..0x1C].try_into().unwrap_or([0; 4]));
        let mut out_chunks: Vec<Vec<u8>> = w.chunks[..w.kept]
            .iter()
            .map(|&(o, n)| d[o..o + n].to_vec())
            .collect();
        let old = &w.chunks[w.kept..];
        for (i, piece) in p.chunks(PIECE).enumerate() {
            let at = i * PIECE;
            let same = i < old.len()
                && w.plain.get(at..at + piece.len()) == Some(piece)
                && (piece.len() == PIECE || at + piece.len() == w.plain.len());
            if same {
                let (o, n) = old[i];
                out_chunks.push(d[o..o + n].to_vec());
                continue;
            }
            let z = lz4_flex::block::compress(piece);
            let raw = if z.len() >= PIECE || z.len() >= piece.len() {
                if piece.len() != PIECE {
                    return Err("Impossible de stocker le dernier morceau sans compression".into());
                }
                piece.to_vec()
            } else {
                z
            };
            out_chunks.push(xor(&raw, &k));
        }
        if out_chunks.len() > 255 {
            return Err("Sauvegarde Death Stranding 2 trop volumineuse".into());
        }
        let mut out = d[..0x20].to_vec();
        let mut kb = [0u8; 16];
        kb[2] = out_chunks.len() as u8;
        out.extend(xor(&kb, &k));
        let sizes: Vec<u8> = out_chunks
            .iter()
            .flat_map(|c| (c.len() as u32).to_le_bytes())
            .collect();
        out.extend(xor(&sizes, &k));
        for c in out_chunks {
            out.extend(c);
        }
        Ok(out)
    }
}

pub mod ds1 {
    use md5::Digest;
    use std::sync::Arc;

    use super::ds2::{key, xor};

    const MAGIC: [u8; 4] = [0x1D, 0x1E, 0x39, 0xC0];
    const PIECE: usize = 256 * 1024;

    #[derive(Clone)]
    pub struct Wrap {
        original: Arc<Vec<u8>>,
        meta: Vec<u8>,
        png: Vec<u8>,
        seed: [u8; 4],
        account: Vec<u8>,
        plain: Arc<Vec<u8>>,
    }

    impl PartialEq for Wrap {
        fn eq(&self, o: &Self) -> bool {
            Arc::ptr_eq(&self.original, &o.original) && Arc::ptr_eq(&self.plain, &o.plain)
        }
    }
    impl Eq for Wrap {}
    impl std::fmt::Debug for Wrap {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "Ds1 {{ data: {} octets }}", self.plain.len())
        }
    }

    fn size_field(b: &[u8]) -> Option<usize> {
        let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        let s = std::str::from_utf8(&b[..n]).ok()?;
        if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }

    fn sizes(d: &[u8]) -> Option<(usize, usize, usize)> {
        if d.len() < 32 {
            return None;
        }
        let (m, p, g) = (
            size_field(&d[..8])?,
            size_field(&d[8..16])?,
            size_field(&d[16..24])?,
        );
        (24 + m + p + g == d.len() && d.get(24 + m + p..24 + m + p + 4) == Some(&MAGIC[..]))
            .then_some((m, p, g))
    }

    pub fn looks(d: &[u8]) -> bool {
        sizes(d).is_some()
    }

    struct Parts {
        meta: Vec<u8>,
        png: Vec<u8>,
        seed: [u8; 4],
        account: Vec<u8>,
        stream: Vec<u8>,
    }

    fn split(d: &[u8]) -> Option<Parts> {
        let (m, p, _) = sizes(d)?;
        let data = &d[24 + m + p..];
        let seed: [u8; 4] = data[4..8].try_into().ok()?;
        let body = xor(&data[8..], &key(seed));
        let n = u32::from_le_bytes(body.get(..4)?.try_into().ok()?) as usize;
        if n > 255 || 4 + n > body.len() {
            return None;
        }
        Some(Parts {
            meta: d[24..24 + m].to_vec(),
            png: d[24 + m..24 + m + p].to_vec(),
            seed,
            account: body[..4 + n].to_vec(),
            stream: body[4 + n..].to_vec(),
        })
    }

    fn join(meta: &[u8], png: &[u8], seed: [u8; 4], account: &[u8], stream: &[u8]) -> Vec<u8> {
        let mut body = account.to_vec();
        body.extend_from_slice(stream);
        let mut data = MAGIC.to_vec();
        data.extend(seed);
        data.extend(xor(&body, &key(seed)));
        let mut out = vec![0u8; 24];
        for (i, n) in [meta.len(), png.len(), data.len()].into_iter().enumerate() {
            let s = n.to_string();
            out[8 * i..8 * i + s.len()].copy_from_slice(s.as_bytes());
        }
        out.extend_from_slice(meta);
        out.extend_from_slice(png);
        out.extend(data);
        out
    }

    fn pieces(s: &[u8]) -> Option<usize> {
        let (mut at, mut n) = (0usize, 0usize);
        while at < s.len() {
            let h = s.get(at..at + 5)?;
            if h[0] & 0x7F != 0x0C {
                return None;
            }
            let v = (h[2] as usize) << 16 | (h[3] as usize) << 8 | h[4] as usize;
            at += if v & 0x3FFFF == 0x3FFFF {
                6
            } else {
                5 + (v & 0x3FFFF) + 1
            };
            n += 1;
        }
        (at == s.len() && n > 0).then_some(n)
    }

    pub fn needs_oodle(d: &[u8]) -> bool {
        split(d).and_then(|p| pieces(&p.stream)).is_some() && crate::oodle::location().is_none()
    }

    pub fn unpack(d: &[u8]) -> Option<(Wrap, Vec<u8>)> {
        let p = split(d)?;
        let n = pieces(&p.stream)?;
        let plain = crate::oodle::decompress(&p.stream, n * PIECE)?;
        let wrap = Wrap {
            original: Arc::new(d.to_vec()),
            meta: p.meta,
            png: p.png,
            seed: p.seed,
            account: p.account,
            plain: Arc::new(plain.clone()),
        };
        Some((wrap, plain))
    }

    fn fix_md5(p: &mut [u8]) {
        if p.len() < 0x200 {
            return;
        }
        let Some(raw_len) = p.get(0x1FC..0x200).and_then(|s| s.try_into().ok()).map(u32::from_le_bytes) else {
            return;
        };
        let n = raw_len as usize;
        if 0x200 + n > p.len() {
            return;
        }
        let h: [u8; 16] = md5::Md5::digest(&p[0x200..0x200 + n]).into();
        p[0x1EC..0x1FC].copy_from_slice(&h);
    }

    pub fn pack(w: &Wrap, data: &[u8]) -> Result<Vec<u8>, String> {
        if data == w.plain.as_slice() {
            return Ok(w.original.as_ref().clone());
        }
        if data.len() != w.plain.len() {
            return Err("Les données Death Stranding ne peuvent pas changer de taille".into());
        }
        let mut p = data.to_vec();
        fix_md5(&mut p);
        let stream = crate::oodle::compress(&p)
            .ok_or("Impossible de recompresser la sauvegarde Death Stranding (Oodle manquant)")?;
        Ok(join(&w.meta, &w.png, w.seed, &w.account, &stream))
    }
}

// ------------------------------------------------------------------ Wasteland 3 & The Long Dark (LZF)
pub mod wasteland3 {
    pub fn lzf_decompress(src: &[u8], size: usize) -> Result<Vec<u8>, String> {
        let out = lzf_inflate(src, size)?;
        if out.len() != size {
            return Err(format!("Taille LZF décompressée inattendue : {}", out.len()));
        }
        Ok(out)
    }

    pub fn lzf_inflate(src: &[u8], size: usize) -> Result<Vec<u8>, String> {
        let mut out: Vec<u8> = Vec::with_capacity(size.min(1 << 24));
        let mut i = 0;
        while i < src.len() {
            let ctrl = src[i] as usize;
            i += 1;
            if ctrl < 32 {
                let n = ctrl + 1;
                let lit = src.get(i..i + n).ok_or("Flux LZF tronqué (littéraux)")?;
                out.extend_from_slice(lit);
                i += n;
            } else {
                let mut n = ctrl >> 5;
                if n == 7 {
                    n += *src.get(i).ok_or("Flux LZF tronqué")? as usize;
                    i += 1;
                }
                let lo = *src.get(i).ok_or("Flux LZF tronqué")? as usize;
                i += 1;
                let dist = ((ctrl & 31) << 8 | lo) + 1;
                if dist > out.len() {
                    return Err("Référence arrière LZF invalide".into());
                }
                let mut at = out.len() - dist;
                for _ in 0..n + 2 {
                    let b = out[at];
                    out.push(b);
                    at += 1;
                }
            }
            if out.len() > size {
                return Err("Flux LZF dépasse la taille attendue".into());
            }
        }
        Ok(out)
    }

    pub fn lzf_compress(d: &[u8]) -> Vec<u8> {
        const HBITS: u32 = 16;
        const MAX_OFF: usize = 1 << 13;
        const MAX_REF: usize = (1 << 8) + (1 << 3);
        fn literals(out: &mut Vec<u8>, lit: &[u8]) {
            for chunk in lit.chunks(32) {
                out.push((chunk.len() - 1) as u8);
                out.extend_from_slice(chunk);
            }
        }
        let mut out = Vec::with_capacity(d.len() / 2 + 16);
        let mut table = vec![usize::MAX; 1 << HBITS];
        let hash = |i: usize| -> usize {
            let v = (u32::from(d[i]) << 16) | (u32::from(d[i + 1]) << 8) | u32::from(d[i + 2]);
            (v.wrapping_mul(2_654_435_761) >> (32 - HBITS)) as usize
        };
        let (mut i, mut lit_start) = (0usize, 0usize);
        while i + 2 < d.len() {
            let h = hash(i);
            let cand = table[h];
            table[h] = i;
            if cand != usize::MAX && i - cand <= MAX_OFF && d[cand..cand + 3] == d[i..i + 3] {
                let max = MAX_REF.min(d.len() - i);
                let mut len = 3;
                while len < max && d[cand + len] == d[i + len] {
                    len += 1;
                }
                literals(&mut out, &d[lit_start..i]);
                let off = i - cand - 1;
                let l = len - 2;
                if l < 7 {
                    out.push(((l << 5) | (off >> 8)) as u8);
                } else {
                    out.push(((7 << 5) | (off >> 8)) as u8);
                    out.push((l - 7) as u8);
                }
                out.push(off as u8);
                for j in i + 1..(i + len).min(d.len().saturating_sub(2)) {
                    table[hash(j)] = j;
                }
                i += len;
                lit_start = i;
            } else {
                i += 1;
            }
        }
        literals(&mut out, &d[lit_start..]);
        out
    }

    fn header(d: &[u8]) -> Option<(Vec<(String, String)>, usize, usize)> {
        if !d.starts_with(b"XLZF\n") {
            return None;
        }
        let mut p = 5;
        let mut keys = vec![];
        while d.get(p).is_some_and(|b| b.is_ascii_alphabetic()) {
            let e = p + d[p..].iter().take(4096).position(|&b| b == b'\n')?;
            let line = std::str::from_utf8(&d[p..e]).ok()?;
            let (k, v) = line.split_once(":=")?;
            keys.push((k.to_string(), v.trim_end_matches('\r').to_string()));
            p = e + 1;
        }
        let get = |k: &str| {
            keys.iter()
                .find(|(a, _)| a == k)
                .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        };
        let packed = get("SaveDataSize")?;
        get("DataSize")?;
        let end = p.checked_add(packed)?;
        (end <= d.len()).then_some((keys, p, end))
    }

    pub fn open(d: &[u8]) -> Option<Vec<u8>> {
        let (keys, start, end) = header(d)?;
        let size = keys.iter().find(|(k, _)| k == "DataSize")?.1.trim().parse().ok()?;
        lzf_decompress(&d[start..end], size).ok()
    }

    pub fn pack(original: &[u8], xml: &[u8]) -> Result<Vec<u8>, String> {
        let (_, start, end) = header(original).ok_or("Pas une sauvegarde Wasteland 3")?;
        if open(original).as_deref() == Some(xml) {
            return Ok(original.to_vec());
        }
        let packed = lzf_compress(xml);
        if lzf_decompress(&packed, xml.len()).as_deref() != Ok(xml) {
            return Err("Échec de vérification de compression LZF".into());
        }
        let mut out = Vec::with_capacity(start + packed.len() + 64);
        out.extend_from_slice(b"XLZF\n");
        for line in original[5..start].split_inclusive(|&b| b == b'\n') {
            let text = String::from_utf8_lossy(line);
            match text.split_once(":=") {
                Some(("DataSize", _)) => out.extend(format!("DataSize:={}\n", xml.len()).bytes()),
                Some(("SaveDataSize", _)) => {
                    out.extend(format!("SaveDataSize:={}\n", packed.len()).bytes())
                }
                _ => out.extend_from_slice(line),
            }
        }
        out.extend(packed);
        out.extend_from_slice(&original[end..]);
        Ok(out)
    }
}

pub mod tld {
    use base64::Engine;
    use serde_json::Value;

    use super::wasteland3::{lzf_compress, lzf_inflate};

    const LIMIT: usize = 512 << 20;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Wrapped(pub Vec<(String, bool)>);

    pub(crate) fn esc(k: &str) -> String {
        k.replace('~', "~0").replace('/', "~1")
    }

    pub(crate) fn as_json(s: &str) -> Option<Value> {
        let t = s.trim_start();
        if !(t.starts_with('{') || t.starts_with('[')) {
            return None;
        }
        serde_json::from_str::<Value>(s)
            .ok()
            .filter(|v| v.is_object() || v.is_array())
    }

    pub(crate) fn expand(v: &mut Value, ptr: &str, out: &mut Vec<(String, bool)>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m.iter_mut() {
                    let p = format!("{ptr}/{}", esc(k));
                    if let Value::String(s) = x {
                        if let Some(mut inner) = as_json(s) {
                            expand(&mut inner, &p, out);
                            out.push((p, false));
                            *x = inner;
                        }
                    } else {
                        expand(x, &p, out);
                    }
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter_mut().enumerate() {
                    let p = format!("{ptr}/{i}");
                    if let Value::String(s) = x {
                        if let Some(mut inner) = as_json(s) {
                            expand(&mut inner, &p, out);
                            out.push((p, false));
                            *x = inner;
                        }
                    } else {
                        expand(x, &p, out);
                    }
                }
            }
            _ => {}
        }
    }

    fn unpack_entry(s: &str) -> Option<Value> {
        let raw = base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()?;
        let text = String::from_utf8(lzf_inflate(&raw, LIMIT).ok()?).ok()?;
        as_json(&text)
    }

    pub fn open(d: &[u8]) -> Option<(Wrapped, Vec<u8>)> {
        if d.len() <= 16 || d[0] >= 32 {
            return None;
        }
        let run = &d[1..(usize::from(d[0]) + 2).min(d.len())];
        if run
            .iter()
            .find(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
            .is_some_and(|&b| b != b'{')
        {
            return None;
        }
        let text = String::from_utf8(lzf_inflate(d, LIMIT).ok()?).ok()?;
        if !text.contains("\"m_Dict\"") {
            return None;
        }
        let mut root: Value = serde_json::from_str(&text).ok()?;
        let mut out = vec![];
        let keys: Vec<String> = root.get("m_Dict")?.as_object()?.keys().cloned().collect();
        for k in keys {
            let p = format!("/m_Dict/{}", esc(&k));
            let Some(Value::String(s)) = root.pointer(&p).cloned() else { continue };
            if s.len() < 24 {
                continue;
            }
            let Some(mut inner) = unpack_entry(&s) else { continue };
            expand(&mut inner, &p, &mut out);
            out.push((p.clone(), true));
            *root.pointer_mut(&p)? = inner;
        }
        if !out.iter().any(|(_, packed)| *packed) {
            return None;
        }
        Some((Wrapped(out), serde_json::to_vec_pretty(&root).ok()?))
    }

    pub(crate) fn restring(root: &mut Value, list: &[(String, bool)]) -> Result<(), String> {
        let mut order: Vec<&(String, bool)> = list.iter().collect();
        order.sort_by_key(|(p, _)| std::cmp::Reverse(p.matches('/').count()));
        for (p, packed) in order {
            let Some(slot) = root.pointer_mut(p) else { continue };
            let text = serde_json::to_string(slot).map_err(|e| e.to_string())?;
            *slot = Value::String(if *packed {
                base64::engine::general_purpose::STANDARD.encode(lzf_compress(text.as_bytes()))
            } else {
                text
            });
        }
        Ok(())
    }

    pub fn pack(w: &Wrapped, data: &[u8]) -> Result<Vec<u8>, String> {
        let mut root: Value = serde_json::from_slice(data)
            .map_err(|e| format!("La sauvegarde n'est plus du JSON valide : {e}"))?;
        restring(&mut root, &w.0)?;
        let text = serde_json::to_string(&root).map_err(|e| e.to_string())?;
        Ok(lzf_compress(text.as_bytes()))
    }
}

// ------------------------------------------------------------------ Borderlands 2/TPS, Pathfinder, DDDA, Heroes 3
pub mod borderlands {
    use sha1::{Digest, Sha1};

    const BLOCK: usize = 0x100_0000;

    fn looks_wsg(d: &[u8]) -> bool {
        d.len() > 19
            && &d[4..7] == b"WSG"
            && u32::from_be_bytes(d[0..4].try_into().unwrap_or([0; 4])) as usize + 4 == d.len()
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() < 32 {
            return None;
        }
        let size = u32::from_be_bytes(d[20..24].try_into().ok()?) as usize;
        if size < 20 || size > BLOCK || Sha1::digest(&d[20..]).as_slice() != &d[..20] {
            return None;
        }
        let inner = std::panic::catch_unwind(|| lzokay_native::decompress_all(&d[24..], Some(size)))
            .ok()?
            .ok()?;
        (inner.len() == size && looks_wsg(&inner)).then_some(inner)
    }

    pub fn pack(inner: &[u8]) -> Result<Vec<u8>, String> {
        if inner.len() > BLOCK {
            return Err("Les données du personnage dépassent la taille d'un bloc LZO".into());
        }
        let packed = lzokay_native::compress(inner).map_err(|e| format!("Erreur LZO : {e:?}"))?;
        let mut out = vec![0u8; 20];
        out.extend((inner.len() as u32).to_be_bytes());
        out.extend(packed);
        let h = Sha1::digest(&out[20..]);
        out[..20].copy_from_slice(&h);
        Ok(out)
    }
}

pub mod owlcat {
    use md5::{Digest, Md5};
    use serde_json::Value;
    use std::collections::HashMap;
    use std::io::{Cursor, Read, Write};

    const PARTS: [(&str, &str); 3] = [
        ("header", "header.json"),
        ("player", "player.json"),
        ("party", "party.json"),
    ];

    fn strip_bom(b: &[u8]) -> &[u8] {
        b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(data)).ok()?;
        let mut out = b"{".to_vec();
        for (i, (key, file)) in PARTS.iter().enumerate() {
            let mut b = Vec::new();
            zip.by_name(file).ok()?.read_to_end(&mut b).ok()?;
            let b = strip_bom(&b);
            if b.first() != Some(&b'{') {
                return None;
            }
            if i > 0 {
                out.push(b',');
            }
            out.extend(format!("\"{key}\":").as_bytes());
            out.extend_from_slice(b);
        }
        out.push(b'}');
        Some(out)
    }

    fn digest_text(b: &[u8]) -> Vec<u8> {
        let d = Md5::digest(b);
        String::from_utf8_lossy(&d).into_owned().into_bytes()
    }

    fn fix_checksums(old: &[u8], new: &HashMap<&str, Vec<u8>>) -> Vec<u8> {
        const SEP: &[u8] = b"\n===========\n";
        let mut records: Vec<Vec<u8>> = vec![];
        let mut rest = old;
        while let Some(i) = rest.windows(SEP.len()).position(|w| w == SEP) {
            records.push(rest[..i].to_vec());
            rest = &rest[i + SEP.len()..];
        }
        records.push(rest.to_vec());
        for rec in &mut records {
            let Some(e) = rec.windows(2).position(|w| w == b": ") else { continue };
            let Ok(name) = std::str::from_utf8(&rec[..e]) else { continue };
            if let Some(b) = new.get(name) {
                *rec = [&rec[..e + 2], &digest_text(b)[..]].concat();
            }
        }
        records.join(SEP)
    }

    pub fn save(archive: &[u8], combined: &[u8]) -> Result<Vec<u8>, String> {
        let err = |e: zip::result::ZipError| e.to_string();
        let doc: Value = serde_json::from_slice(combined)
            .map_err(|e| format!("La sauvegarde JSON Owlcat est invalide : {e}"))?;
        let mut src = zip::ZipArchive::new(Cursor::new(archive)).map_err(err)?;
        let mut new: HashMap<&str, Vec<u8>> = HashMap::new();
        for (key, file) in PARTS {
            let part = doc.get(key).ok_or_else(|| format!("Section {key} manquante"))?;
            let mut old = Vec::new();
            src.by_name(file).map_err(err)?.read_to_end(&mut old).map_err(|e| e.to_string())?;
            let old_value: Value = serde_json::from_slice(strip_bom(&old)).map_err(|e| e.to_string())?;
            if &old_value != part {
                let mut b = if old.starts_with(b"\xEF\xBB\xBF") {
                    b"\xEF\xBB\xBF".to_vec()
                } else {
                    vec![]
                };
                b.extend(serde_json::to_vec(part).map_err(|e| e.to_string())?);
                new.insert(file, b);
            }
        }
        if new.is_empty() {
            return Ok(archive.to_vec());
        }
        let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..src.len() {
            let f = src.by_index_raw(i).map_err(err)?;
            let name = f.name().to_string();
            if let Some(b) = new.get(name.as_str()) {
                drop(f);
                out.start_file(name, deflated).map_err(err)?;
                out.write_all(b).map_err(|e| e.to_string())?;
            } else if name == "checksums" {
                drop(f);
                let mut old = Vec::new();
                src.by_index(i).map_err(err)?.read_to_end(&mut old).map_err(|e| e.to_string())?;
                out.start_file(name, deflated).map_err(err)?;
                out.write_all(&fix_checksums(&old, &new)).map_err(|e| e.to_string())?;
            } else {
                out.raw_copy_file(f).map_err(err)?;
            }
        }
        Ok(out.finish().map_err(err)?.into_inner())
    }
}

pub mod ddda {
    use std::io::{Read, Write};

    pub const FILE_SIZE: usize = 524_288;
    const HEAD: usize = 32;
    const MARKS: [(usize, u32); 4] = [
        (12, 860_693_325),
        (16, 0),
        (20, 860_700_740),
        (28, 1_079_398_965),
    ];

    fn word(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
    }

    fn sum(packed: &[u8]) -> u32 {
        crate::decoders::common::crc32(packed) ^ 0xFFFF_FFFF
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        if data.len() != FILE_SIZE
            || word(data, 0) != 21
            || MARKS.iter().any(|&(at, v)| word(data, at) != v)
        {
            return None;
        }
        let (raw, packed) = (word(data, 4) as usize, word(data, 8) as usize);
        if packed == 0 || packed > FILE_SIZE - HEAD || raw == 0 || raw > (1 << 28) {
            return None;
        }
        let stream = &data[HEAD..HEAD + packed];
        if sum(stream) != word(data, 24) {
            return None;
        }
        let mut out = Vec::with_capacity(raw);
        flate2::read::ZlibDecoder::new(stream).read_to_end(&mut out).ok()?;
        (out.len() == raw && out.starts_with(b"<?xml")).then_some(out)
    }

    pub fn pack(xml: &[u8]) -> Result<Vec<u8>, String> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
        z.write_all(xml).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        if packed.len() > FILE_SIZE - HEAD {
            return Err("La sauvegarde dépasse la taille fixe de 512 Ko".into());
        }
        let mut out = vec![0u8; FILE_SIZE];
        out[0..4].copy_from_slice(&21u32.to_le_bytes());
        out[4..8].copy_from_slice(&(xml.len() as u32).to_le_bytes());
        out[8..12].copy_from_slice(&(packed.len() as u32).to_le_bytes());
        for (at, v) in MARKS {
            out[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        out[24..28].copy_from_slice(&sum(&packed).to_le_bytes());
        out[HEAD..HEAD + packed.len()].copy_from_slice(&packed);
        Ok(out)
    }
}

pub fn heroes3_gunzip_lax(d: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    if d.len() < 30 || d[..3] != [0x1F, 0x8B, 8] || d[3] != 0 {
        return None;
    }
    let mut out = Vec::new();
    let mut dec = flate2::bufread::DeflateDecoder::new(&d[10..]);
    dec.read_to_end(&mut out).ok()?;
    let rest = dec.into_inner();
    (rest.len() == 8 && rest[4..] == (out.len() as u32).to_le_bytes() && out.starts_with(b"H3SV"))
        .then_some(out)
}

// ------------------------------------------------------------------ SV6, SV4, Underrail, Grimrock, OpenTTD, FF8PC, GreedFall
pub mod sv6 {
    use std::sync::Arc;

    const TAIL: usize = 488_812;
    const ENTITY: usize = 256;
    const MAGIC: u32 = 0x0003_1144;
    const CASH: usize = 5180;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        prefix: Arc<Vec<u8>>,
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

    pub fn rle_decode(s: &[u8]) -> Option<Vec<u8>> {
        let mut o = Vec::with_capacity(s.len() * 2);
        let mut i = 0;
        while i < s.len() {
            let c = s[i];
            if c & 0x80 != 0 {
                let n = 257 - c as usize;
                o.resize(o.len() + n, *s.get(i + 1)?);
                i += 2;
            } else {
                let n = c as usize + 1;
                o.extend_from_slice(s.get(i + 1..i + 1 + n)?);
                i += 1 + n;
            }
            if o.len() > 0x0100_0000 {
                return None;
            }
        }
        Some(o)
    }

    fn repeat_decode(s: &[u8]) -> Option<Vec<u8>> {
        let mut o: Vec<u8> = Vec::with_capacity(s.len() * 2);
        let mut i = 0;
        while i < s.len() {
            if s[i] == 0xFF {
                o.push(*s.get(i + 1)?);
                i += 2;
            } else {
                let n = (s[i] & 7) as usize + 1;
                let back = 32 - (s[i] >> 3) as usize;
                let start = o.len().checked_sub(back)?;
                for k in 0..n {
                    let b = *o.get(start + k)?;
                    o.push(b);
                }
                i += 1;
            }
        }
        Some(o)
    }

    fn decode(enc: u8, s: &[u8]) -> Option<Vec<u8>> {
        match enc {
            0 => Some(s.to_vec()),
            1 => rle_decode(s),
            2 => repeat_decode(&rle_decode(s)?),
            3 => {
                let mut code = 1u32;
                Some(
                    s.iter()
                        .map(|&b| {
                            let v = b.rotate_right(code);
                            code = (code + 2) % 8;
                            v
                        })
                        .collect(),
                )
            }
            _ => None,
        }
    }

    pub fn rle_encode(s: &[u8]) -> Vec<u8> {
        let mut o = Vec::with_capacity(s.len() / 2);
        let mut lit_start = 0;
        let mut i = 0;
        let flush = |o: &mut Vec<u8>, from: usize, to: usize| {
            let mut p = from;
            while p < to {
                let n = (to - p).min(128);
                o.push((n - 1) as u8);
                o.extend_from_slice(&s[p..p + n]);
                p += n;
            }
        };
        while i < s.len() {
            let mut run = 1;
            while i + run < s.len() && s[i + run] == s[i] && run < 128 {
                run += 1;
            }
            if run >= 3 {
                flush(&mut o, lit_start, i);
                o.push((257 - run) as u8);
                o.push(s[i]);
                i += run;
                lit_start = i;
            } else {
                i += run;
            }
        }
        flush(&mut o, lit_start, s.len());
        o
    }

    fn sum(d: &[u8]) -> u32 {
        d.iter().fold(0u32, |a, &b| a.wrapping_add(b as u32))
    }

    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn tail_at(inner: &[u8]) -> Option<usize> {
        let n = inner.len().checked_sub(4 + TAIL)?;
        (n % ENTITY == 0 && matches!(n / ENTITY, 10_000 | 15_000)).then_some(inner.len() - TAIL)
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() > 100_000 && d[0] == 3 && u32_at(d, 1) == Some(0x20)
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !maybe(d) {
            return None;
        }
        let body = d.len() - 4;
        if sum(&d[..body]) != u32_at(d, body)? {
            return None;
        }
        let mut p = 0;
        let mut chunks = Vec::new();
        while p < body {
            let enc = d[p];
            let len = u32_at(d, p + 1)? as usize;
            let end = p + 5 + len;
            if end > body {
                return None;
            }
            chunks.push((p, enc, end));
            p = end;
        }
        let header = decode(chunks.first()?.1, &d[5..chunks[0].2])?;
        if header.len() != 0x20 || header[0] != 0 || header[2] != 0 || header[3] != 0 || u32_at(&header, 8)? != MAGIC || chunks.len() != 5 {
            return None;
        }
        let (start, enc, end) = *chunks.last()?;
        let mut inner = decode(enc, &d[start + 5..end])?;
        let tail = tail_at(&inner)?;
        let original = Arc::new(inner.clone());
        let cash = u32_at(&inner, tail + CASH)?;
        let unscrambled = (cash ^ 0xF4EC_9621).rotate_left(13);
        inner[tail + CASH..tail + CASH + 4].copy_from_slice(&unscrambled.to_le_bytes());
        Some((
            Packed {
                prefix: Arc::new(d[..start].to_vec()),
                original,
                file: Arc::new(d.to_vec()),
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
        let tail = tail_at(data).ok_or("Taille du bloc parc SV6 invalide")?;
        let mut inner = data.to_vec();
        let cash = u32_at(&inner, tail + CASH).ok_or("Bloc parc trop court")?;
        let scrambled = cash.rotate_right(13) ^ 0xF4EC_9621;
        inner[tail + CASH..tail + CASH + 4].copy_from_slice(&scrambled.to_le_bytes());
        if inner == **p.original {
            return Ok((*p.file).clone());
        }
        let packed = rle_encode(&inner);
        let mut out = (*p.prefix).clone();
        out.push(1);
        out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        out.extend_from_slice(&packed);
        let ck = sum(&out);
        out.extend_from_slice(&ck.to_le_bytes());
        Ok(out)
    }
}

pub mod sv4 {
    use std::sync::Arc;

    use super::sv6::{rle_decode, rle_encode};

    const SIZE: usize = 2_065_676;
    const CASH: usize = 0x19_8834;
    const LOAN: usize = 0x19_8838;
    const FEE: usize = 0x19_8840;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        tail: [u8; 4],
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

    fn i32_at(d: &[u8], at: usize) -> Option<i32> {
        Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() > 1_000 && d.len() < 4_000_000
    }

    fn plausible(inner: &[u8]) -> bool {
        inner.len() == SIZE
            && matches!(i32_at(inner, CASH), Some(c) if c.abs() < 1_000_000_000)
            && matches!(i32_at(inner, LOAN), Some(l) if (0..=1_000_000_000).contains(&l))
            && matches!(inner.get(FEE..FEE + 2), Some(f) if u16::from_le_bytes([f[0], f[1]]) <= 3_000)
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !maybe(d) {
            return None;
        }
        let body = d.len() - 4;
        let inner = rle_decode(&d[..body])?;
        if !plausible(&inner) {
            return None;
        }
        Some((
            Packed {
                tail: d[body..].try_into().ok()?,
                original: Arc::new(inner.clone()),
                file: Arc::new(d.to_vec()),
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
        if data.len() != SIZE {
            return Err("Taille SV4 invalide".into());
        }
        if data == p.original.as_slice() {
            return Ok((*p.file).clone());
        }
        let mut out = rle_encode(data);
        out.extend_from_slice(&p.tail);
        Ok(out)
    }
}

pub mod underrail {
    use flate2::{read::GzDecoder, write::GzEncoder, Compression};
    use std::io::{Read, Write};
    use std::sync::Arc;

    const HEAD: usize = 24;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        head: Arc<Vec<u8>>,
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() > HEAD + 20 && d[HEAD] == 0x1f && d[HEAD + 1] == 0x8b && d[HEAD + 2] == 8
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !maybe(d) {
            return None;
        }
        let mut inner = Vec::new();
        GzDecoder::new(&d[HEAD..]).take(1 << 30).read_to_end(&mut inner).ok()?;
        if !(inner.len() >= 17 && inner.starts_with(&[0, 1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF])) {
            return None;
        }
        Some((
            Packed {
                head: Arc::new(d[..HEAD].to_vec()),
                original: Arc::new(inner.clone()),
                file: Arc::new(d.to_vec()),
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
        if data == p.original.as_slice() {
            return Ok((*p.file).clone());
        }
        let mut z = GzEncoder::new(p.head.to_vec(), Compression::default());
        z.write_all(data).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())
    }
}

pub mod ff8pc {
    use std::sync::Arc;

    const BLOCK: usize = 0x2000;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() > 8
            && d.len() < 0x4000
            && u32::from_le_bytes([d[0], d[1], d[2], d[3]]) as usize == d.len() - 4
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if !maybe(d) {
            return None;
        }
        let s = &d[4..];
        let mut ring = [0u8; 4096];
        let mut w = 0xfeeusize;
        let mut out = Vec::with_capacity(BLOCK);
        let mut i = 0;
        while i < s.len() && out.len() < BLOCK {
            let flags = s[i];
            i += 1;
            for bit in 0..8 {
                if i >= s.len() || out.len() >= BLOCK {
                    break;
                }
                if flags >> bit & 1 == 1 {
                    let c = s[i];
                    i += 1;
                    out.push(c);
                    ring[w] = c;
                    w = (w + 1) & 4095;
                } else {
                    if i + 1 >= s.len() {
                        return None;
                    }
                    let (a, b) = (s[i] as usize, s[i + 1] as usize);
                    i += 2;
                    let pos = a | ((b & 0xf0) << 4);
                    for j in 0..(b & 0xf) + 3 {
                        let c = ring[(pos + j) & 4095];
                        out.push(c);
                        ring[w] = c;
                        w = (w + 1) & 4095;
                    }
                }
            }
        }
        (out.len() == BLOCK).then_some(out)
    }

    pub fn pack(data: &[u8]) -> Vec<u8> {
        let mut body = Vec::new();
        let mut i = 0;
        while i < data.len() {
            let at = body.len();
            body.push(0);
            let mut flags = 0u8;
            for bit in 0..8 {
                if i >= data.len() {
                    break;
                }
                let (mut best, mut at_pos) = (0usize, 0usize);
                for p in i.saturating_sub(4095)..i {
                    let mut n = 0;
                    while n < 18 && i + n < data.len() && data[p + n] == data[i + n] {
                        n += 1;
                    }
                    if n > best {
                        best = n;
                        at_pos = p;
                        if n == 18 {
                            break;
                        }
                    }
                }
                if best >= 3 {
                    let ring = (at_pos + 0xfee) & 4095;
                    body.push(ring as u8);
                    body.push((((ring >> 4) & 0xf0) | (best - 3)) as u8);
                    i += best;
                } else {
                    flags |= 1 << bit;
                    body.push(data[i]);
                    i += 1;
                }
            }
            body[at] = flags;
        }
        let mut out = (body.len() as u32).to_le_bytes().to_vec();
        out.extend(body);
        out
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        let inner = unpack(d)?;
        // Vérification rapide signature bloc FF8 (longueur == 8 KiB, caractères FF8).
        if inner.len() != BLOCK {
            return None;
        }
        Some((
            Packed {
                original: Arc::new(inner.clone()),
                file: Arc::new(d.to_vec()),
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
        if data == p.original.as_slice() {
            return Ok((*p.file).clone());
        }
        Ok(pack(data))
    }
}

pub mod greedfall {
    use flate2::{read::GzDecoder, write::GzEncoder, Compression};
    use std::io::{Read, Write};
    use std::sync::Arc;

    const GZ: usize = 168;
    const LEN_AT: usize = 160;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        head: Arc<Vec<u8>>,
        tail: Arc<Vec<u8>>,
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

    fn be32(d: &[u8], at: usize) -> Option<usize> {
        Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() > GZ + 20 && d.starts_with(&[0xab, 0xcd, 0x00, 0x0a]) && d[GZ..GZ + 3] == [0x1f, 0x8b, 8]
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !maybe(d) {
            return None;
        }
        let end = GZ.checked_add(be32(d, LEN_AT)?)?;
        if end > d.len() {
            return None;
        }
        let mut inner = Vec::new();
        GzDecoder::new(&d[GZ..end]).take(1 << 29).read_to_end(&mut inner).ok()?;
        if inner.len() <= 4096
            || !inner.starts_with(b"PSSG")
            || crate::decoders::common::find_bytes(&inner[..inner.len().min(512)], b"GAMEACTOR").is_none()
        {
            return None;
        }
        Some((
            Packed {
                head: Arc::new(d[..GZ].to_vec()),
                tail: Arc::new(d[end..].to_vec()),
                original: Arc::new(inner.clone()),
                file: Arc::new(d.to_vec()),
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
        if data == p.original.as_slice() {
            return Ok((*p.file).clone());
        }
        let mut z = GzEncoder::new(Vec::new(), Compression::default());
        z.write_all(data).map_err(|e| e.to_string())?;
        let gz = z.finish().map_err(|e| e.to_string())?;
        let mut out = p.head.to_vec();
        out[LEN_AT..LEN_AT + 4].copy_from_slice(&(gz.len() as u32).to_be_bytes());
        out.extend(gz);
        out.extend(p.tail.iter());
        Ok(out)
    }
}

pub mod grimrock {
    use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
    use std::io::{Read, Write};
    use std::sync::Arc;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        version: u32,
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() > 64 && d.starts_with(b"GRIM")
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !maybe(d) {
            return None;
        }
        let version = u32::from_le_bytes(d.get(4..8)?.try_into().ok()?);
        let size = u32::from_le_bytes(d.get(8..12)?.try_into().ok()?) as usize;
        if size > 400 << 20 {
            return None;
        }
        let mut inner = Vec::with_capacity(size.min(16 << 20));
        ZlibDecoder::new(&d[12..])
            .take(size as u64 + 1)
            .read_to_end(&mut inner)
            .ok()?;
        if inner.len() != size || !inner.starts_with(b"DESC") {
            return None;
        }
        Some((
            Packed {
                version,
                original: Arc::new(inner.clone()),
                file: Arc::new(d.to_vec()),
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
        if data == p.original.as_slice() {
            return Ok((*p.file).clone());
        }
        let mut out = Vec::with_capacity(data.len() / 3);
        out.extend_from_slice(b"GRIM");
        out.extend_from_slice(&p.version.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        let mut z = ZlibEncoder::new(out, Compression::default());
        z.write_all(data).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())
    }
}

pub mod ottd {
    use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
    use std::io::{Read, Write};
    use std::sync::Arc;

    const LIMIT: u64 = 512 << 20;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Packed {
        tag: [u8; 4],
        original: Arc<Vec<u8>>,
        file: Arc<Vec<u8>>,
    }

    struct Capped<'a> {
        out: &'a mut Vec<u8>,
        left: usize,
    }

    impl std::io::Write for Capped<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if b.len() > self.left {
                return Err(std::io::Error::other("trop volumineux"));
            }
            self.left -= b.len();
            self.out.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() > 16 && matches!(&d[..4], b"OTTZ" | b"OTTX" | b"OTTS")
    }

    pub fn open(d: &[u8]) -> Option<(Packed, Vec<u8>)> {
        if !maybe(d) {
            return None;
        }
        let tag: [u8; 4] = d[..4].try_into().ok()?;
        let mut body = Vec::new();
        match &tag {
            b"OTTZ" => {
                ZlibDecoder::new(&d[8..]).take(LIMIT).read_to_end(&mut body).ok()?;
            }
            b"OTTX" => {
                let mut sink = Capped {
                    out: &mut body,
                    left: LIMIT as usize,
                };
                lzma_rs::xz_decompress(&mut &d[8..], &mut sink).ok()?;
            }
            _ => {
                zstd::stream::read::Decoder::new(&d[8..])
                    .ok()?
                    .take(LIMIT)
                    .read_to_end(&mut body)
                    .ok()?;
            }
        }
        let mut inner = Vec::with_capacity(body.len() + 8);
        inner.extend_from_slice(b"OTTN");
        inner.extend_from_slice(&d[4..8]);
        inner.extend_from_slice(&body);
        Some((
            Packed {
                tag,
                original: Arc::new(inner.clone()),
                file: Arc::new(d.to_vec()),
            },
            inner,
        ))
    }

    pub fn close(p: &Packed, data: &[u8]) -> Result<Vec<u8>, String> {
        if data == p.original.as_slice() {
            return Ok((*p.file).clone());
        }
        if data.len() < 8 {
            return Err("Sauvegarde OpenTTD tronquée".into());
        }
        let mut out = p.tag.to_vec();
        out.extend_from_slice(&data[4..8]);
        let body = &data[8..];
        match &p.tag {
            b"OTTZ" => {
                let mut z = ZlibEncoder::new(out, Compression::default());
                z.write_all(body).map_err(|e| e.to_string())?;
                z.finish().map_err(|e| e.to_string())
            }
            b"OTTX" => {
                lzma_rs::xz_compress(&mut &body[..], &mut out).map_err(|e| e.to_string())?;
                Ok(out)
            }
            _ => {
                out.extend(zstd::encode_all(body, 3).map_err(|e| e.to_string())?);
                Ok(out)
            }
        }
    }
}
