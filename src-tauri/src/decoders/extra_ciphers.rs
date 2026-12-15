//! Chiffrements et conteneurs complémentaires : Black Myth: Wukong, Borderlands 3 / Wonderlands,
//! Dishonored 2, S.T.A.L.K.E.R. (LZO1X), Batman: Arkham City (.sgd), The Witcher 2 (DZIP/LZF),
//! Dragon Age: The Veilguard, Fable: The Lost Chapters, Sleeping Dogs, Frontier Cobra et Deus Ex MD.
//! Commentaires et messages d'erreur en français ; aucune panique sur données externes.

// ------------------------------------------------------------------ LZO1X (décompression bornée)
pub mod lzo1x {
    /// Décompresse `src` dans exactement `size` octets, ou `None` si le flux est invalide.
    pub fn decompress(src: &[u8], size: usize) -> Option<Vec<u8>> {
        let mut out: Vec<u8> = Vec::with_capacity(size.min(64 << 20));
        let mut ip = 0usize;
        let mut state: usize;

        let byte = |ip: &mut usize| -> Option<usize> {
            let b = *src.get(*ip)?;
            *ip += 1;
            Some(b as usize)
        };
        let long = |ip: &mut usize, base: usize| -> Option<usize> {
            let mut n = base;
            loop {
                let b = *src.get(*ip)? as usize;
                *ip += 1;
                if b != 0 {
                    n = n.checked_add(b)?;
                    break;
                }
                n = n.checked_add(255)?;
                if n > size {
                    return None;
                }
            }
            (n <= size).then_some(n)
        };
        let literals = |out: &mut Vec<u8>, ip: &mut usize, n: usize| -> Option<()> {
            if n > size.saturating_sub(out.len()) {
                return None;
            }
            let end = ip.checked_add(n)?;
            let s = src.get(*ip..end)?;
            out.extend_from_slice(s);
            *ip = end;
            Some(())
        };
        let copy = |out: &mut Vec<u8>, dist: usize, n: usize| -> Option<()> {
            if dist == 0 || dist > out.len() || n > size.saturating_sub(out.len()) {
                return None;
            }
            let from = out.len() - dist;
            for i in 0..n {
                let b = out[from + i];
                out.push(b);
            }
            Some(())
        };

        match src.first() {
            Some(&b) if b > 17 => {
                ip = 1;
                let n = b as usize - 17;
                literals(&mut out, &mut ip, n)?;
                state = n.min(4);
            }
            Some(_) => state = 0,
            None => return None,
        }

        loop {
            let t = byte(&mut ip)?;
            let trailing;
            if t < 16 {
                match state {
                    0 => {
                        let n = if t == 0 { long(&mut ip, 15)? } else { t };
                        literals(&mut out, &mut ip, n + 3)?;
                        state = 4;
                        continue;
                    }
                    1..=3 => {
                        let h = byte(&mut ip)?;
                        copy(&mut out, (h << 2) + (t >> 2) + 1, 2)?;
                    }
                    _ => {
                        let h = byte(&mut ip)?;
                        copy(&mut out, (h << 2) + (t >> 2) + 2049, 3)?;
                    }
                }
                trailing = t & 3;
            } else if t < 32 {
                let n = if t & 7 == 0 { long(&mut ip, 7)? } else { t & 7 };
                let v = byte(&mut ip)? | (byte(&mut ip)? << 8);
                let dist = 16384 + ((t & 8) << 11) + (v >> 2);
                if dist == 16384 {
                    return (out.len() == size && ip == src.len()).then_some(out);
                }
                copy(&mut out, dist, n + 2)?;
                trailing = v & 3;
            } else if t < 64 {
                let n = if t & 31 == 0 { long(&mut ip, 31)? } else { t & 31 };
                let v = byte(&mut ip)? | (byte(&mut ip)? << 8);
                copy(&mut out, (v >> 2) + 1, n + 2)?;
                trailing = v & 3;
            } else {
                let h = byte(&mut ip)?;
                copy(&mut out, (h << 3) + ((t >> 2) & 7) + 1, (t >> 5) + 1)?;
                trailing = t & 3;
            }
            literals(&mut out, &mut ip, trailing)?;
            state = trailing;
        }
    }
}

// ------------------------------------------------------------------ Black Myth: Wukong
pub mod wukong {
    use md5::{Digest, Md5};
    use std::sync::Arc;

    const KEY: [u8; 8] = [0x7B, 0x5C, 0xDA, 0x91, 0x3E, 0xFC, 0xDA, 0x37];
    const SALT: &[u8] = b"lhx2tkh6lj1wj8jmrgs3k1xb2brusehx";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub header: Arc<Vec<u8>>,
        sum_start: usize,
        sum_end: usize,
    }

    fn xor(d: &mut [u8]) {
        for (i, b) in d.iter_mut().enumerate() {
            *b ^= KEY[i & 7];
        }
    }

    fn md5hex(enc: &[u8]) -> String {
        let mut h = Md5::new();
        h.update(enc);
        h.update(SALT);
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    fn read_varint(b: &[u8], i: &mut usize) -> Option<u64> {
        let (mut x, mut s) = (0u64, 0u32);
        loop {
            let c = *b.get(*i)?;
            *i += 1;
            if s >= 64 {
                return None;
            }
            x |= ((c & 0x7F) as u64) << s;
            s += 7;
            if c < 0x80 {
                return Some(x);
            }
        }
    }

    fn put_varint(out: &mut Vec<u8>, mut v: u64) {
        loop {
            let c = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                out.push(c);
                return;
            }
            out.push(c | 0x80);
        }
    }

    fn scan_header_and_body(b: &[u8]) -> Option<((usize, usize), (usize, usize))> {
        let (mut h, mut body) = (None, None);
        let mut i = 0;
        while i < b.len() {
            let k = read_varint(b, &mut i)?;
            let (num, wire) = ((k >> 3) as u32, (k & 7) as u8);
            match wire {
                0 => {
                    read_varint(b, &mut i)?;
                }
                1 => i = i.checked_add(8)?,
                5 => i = i.checked_add(4)?,
                2 => {
                    let l = usize::try_from(read_varint(b, &mut i)?).ok()?;
                    let s = i;
                    i = i.checked_add(l)?;
                    if i > b.len() {
                        return None;
                    }
                    if num == 1 && h.is_none() {
                        h = Some((s, i));
                    } else if num == 2 && body.is_none() {
                        body = Some((s, i));
                    }
                }
                _ => return None,
            }
        }
        (i == b.len()).then_some((h?, body?))
    }

    fn header_checksum_span(h: &[u8]) -> Option<(usize, usize)> {
        let mut i = 0;
        while i < h.len() {
            let k = read_varint(h, &mut i)?;
            let (num, wire) = ((k >> 3) as u32, (k & 7) as u8);
            match wire {
                0 => {
                    read_varint(h, &mut i)?;
                }
                1 => i = i.checked_add(8)?,
                5 => i = i.checked_add(4)?,
                2 => {
                    let l = usize::try_from(read_varint(h, &mut i)?).ok()?;
                    let s = i;
                    i = i.checked_add(l)?;
                    if i > h.len() {
                        return None;
                    }
                    if num == 1 && l == 32 {
                        return Some((s, i));
                    }
                }
                _ => return None,
            }
        }
        None
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        let ((hs, he), (bs, be)) = scan_header_and_body(d)?;
        let header = d[hs..he].to_vec();
        let (cs, ce) = header_checksum_span(&header)?;
        let enc = &d[bs..be];
        if &header[cs..ce] != md5hex(enc).as_bytes() {
            return None;
        }
        let mut plain = enc.to_vec();
        xor(&mut plain);
        Some((
            Layout {
                header: Arc::new(header),
                sum_start: cs,
                sum_end: ce,
            },
            plain,
        ))
    }

    pub fn pack(l: &Layout, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut enc = plain.to_vec();
        xor(&mut enc);
        let sum = md5hex(&enc);
        if sum.len() != l.sum_end.saturating_sub(l.sum_start) {
            return Err("En-tête Black Myth: Wukong invalide".into());
        }
        let mut header = (*l.header).clone();
        header[l.sum_start..l.sum_end].copy_from_slice(sum.as_bytes());
        let mut out = Vec::with_capacity(header.len() + enc.len() + 16);
        put_varint(&mut out, (1 << 3) | 2);
        put_varint(&mut out, header.len() as u64);
        out.extend_from_slice(&header);
        put_varint(&mut out, (2 << 3) | 2);
        put_varint(&mut out, enc.len() as u64);
        out.extend_from_slice(&enc);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Borderlands 3 / Wonderlands
pub mod borderlands3 {
    use std::sync::Arc;

    const PREFIX: [u8; 32] = [
        0x71, 0x34, 0x36, 0xB3, 0x56, 0x63, 0x25, 0x5F, 0xEA, 0xE2, 0x83, 0x73, 0xF4, 0x98, 0xB8, 0x18,
        0x2E, 0xE5, 0x42, 0x2E, 0x50, 0xA2, 0x0F, 0x49, 0x87, 0x24, 0xE6, 0x65, 0x9A, 0xF0, 0x7C, 0xD7,
    ];
    const XOR: [u8; 32] = [
        0x7C, 0x07, 0x69, 0x83, 0x31, 0x7E, 0x0C, 0x82, 0x5F, 0x2E, 0x36, 0x7F, 0x76, 0xB4, 0xA2, 0x71,
        0x38, 0x2B, 0x6E, 0x87, 0x39, 0x05, 0x02, 0xC6, 0xCD, 0xD8, 0xB1, 0xCC, 0xA1, 0x33, 0xF9, 0xB6,
    ];
    const PROFILE_PREFIX: [u8; 32] = [
        0xD8, 0x04, 0xB9, 0x08, 0x5C, 0x4E, 0x2B, 0xC0, 0x61, 0x9F, 0x7C, 0x8D, 0x5D, 0x34, 0x00, 0x56,
        0xE7, 0x7B, 0x4E, 0xC0, 0xA4, 0xD6, 0xA7, 0x01, 0x14, 0x15, 0xA9, 0x93, 0x1F, 0x27, 0x2C, 0x8F,
    ];
    const PROFILE_XOR: [u8; 32] = [
        0xE8, 0xDC, 0x3A, 0x66, 0xF7, 0xEF, 0x85, 0xE0, 0xBD, 0x4A, 0xA9, 0x73, 0x57, 0x99, 0x30, 0x8C,
        0x94, 0x63, 0x59, 0xA8, 0xC9, 0xAE, 0xD9, 0x58, 0x7D, 0x51, 0xB0, 0x1E, 0xBE, 0xD0, 0x77, 0x43,
    ];

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub head: Arc<Vec<u8>>,
        pub profile: bool,
    }

    fn u32_at(d: &[u8], o: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
    }

    fn fstring(d: &[u8], o: usize) -> Option<(String, usize)> {
        let n = i32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?);
        if !(0..=1024).contains(&n) {
            return None;
        }
        let n = n as usize;
        let s = d.get(o + 4..o + 4 + n)?;
        Some((
            String::from_utf8_lossy(s.strip_suffix(&[0]).unwrap_or(s)).into_owned(),
            o + 4 + n,
        ))
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        if !d.starts_with(b"GVAS") || d.len() < 32 || u32_at(d, 4)? != 2 {
            return None;
        }
        let (build, at) = fstring(d, 4 + 4 + 4 + 6 + 4)?;
        let count = u32_at(d, at + 4)? as usize;
        if count > 4096 {
            return None;
        }
        let custom_end = at.checked_add(8)?.checked_add(count.checked_mul(20)?)?;
        let (kind, at) = fstring(d, custom_end)?;
        let daffodil = build.starts_with("DAFFODIL");
        let profile = (kind == "BP_DefaultOakProfile_C" && build.starts_with("OAK"))
            || (daffodil && kind.ends_with("Profile_C"));
        let wl = daffodil && (kind == "BPSaveGame_Default_C" || profile);
        if kind != "OakSaveGame" && !wl && !profile {
            return None;
        }
        let len = u32_at(d, at)? as usize;
        if at + 4 + len != d.len() {
            return None;
        }
        let mut body = d[at + 4..].to_vec();
        let (prefix, xor) = if profile {
            (&PROFILE_PREFIX, &PROFILE_XOR)
        } else {
            (&PREFIX, &XOR)
        };
        for i in (0..body.len()).rev() {
            let k = if i < 32 { prefix[i] } else { body[i - 32] };
            body[i] ^= k ^ xor[i % 32];
        }
        Some((
            Layout {
                head: Arc::new(d[..at].to_vec()),
                profile,
            },
            body,
        ))
    }

    pub fn pack(l: &Layout, plain: &[u8]) -> Result<Vec<u8>, String> {
        let len = u32::try_from(plain.len())
            .map_err(|_| "Sauvegarde Borderlands 3 / Wonderlands trop volumineuse")?;
        let mut body = plain.to_vec();
        let (prefix, xor) = if l.profile {
            (&PROFILE_PREFIX, &PROFILE_XOR)
        } else {
            (&PREFIX, &XOR)
        };
        for i in 0..body.len() {
            let k = if i < 32 { prefix[i] } else { body[i - 32] };
            body[i] ^= k ^ xor[i % 32];
        }
        let mut out = Vec::with_capacity(l.head.len() + 4 + body.len());
        out.extend_from_slice(&l.head);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Dishonored 2 (checkpoint.dat)
pub mod dishonored2 {
    use md5::Digest;

    const BLOCK: usize = 16 * 1024;
    const LZ_BLOCK: usize = 128 * 1024;
    const MAX_OUT: usize = 128 << 20;

    fn check(body: &[u8]) -> Option<u32> {
        let h = md5::Md5::digest(body);
        let mut x = 0u32;
        for i in 0..4 {
            let w: [u8; 4] = h.get(4 * i..4 * i + 4)?.try_into().ok()?;
            x ^= u32::from_le_bytes(w);
        }
        Some(x)
    }

    struct Model {
        lo: [u32; 256],
        hi: [u32; 256],
        scale: u32,
    }

    impl Model {
        fn new() -> Self {
            let mut m = Self {
                lo: [0; 256],
                hi: [0; 256],
                scale: 256,
            };
            for i in 0..256 {
                m.lo[i] = i as u32;
                m.hi[i] = i as u32 + 1;
            }
            m
        }
        fn bump(&mut self, s: usize) {
            self.hi[s] += 1;
            for i in s + 1..256 {
                self.lo[i] += 1;
                self.hi[i] += 1;
            }
            self.scale += 1;
        }
    }

    fn ac_decode(d: &[u8]) -> Option<Vec<u8>> {
        let bits = d.len().checked_mul(8)?;
        let mut pos = 0usize;
        let bit = |pos: &mut usize| -> u32 {
            let p = *pos;
            *pos += 1;
            if p < bits {
                (d[p >> 3] >> (p & 7)) as u32 & 1
            } else {
                0
            }
        };
        let mut out = Vec::with_capacity(d.len().saturating_mul(3).min(MAX_OUT));
        let (mut low, mut high, mut code) = (0u32, 0xffffu32, 0u32);
        let mut m = Model::new();
        while pos < bits + 32 {
            if out.len().is_multiple_of(BLOCK) {
                low = 0;
                high = 0xffff;
                code = 0;
                m = Model::new();
                for _ in 0..16 {
                    code = ((code << 1) | bit(&mut pos)) & 0xffff;
                }
            }
            let range = high - low + 1;
            let count = ((code.wrapping_sub(low) + 1) * m.scale - 1) / range;
            let s = match m.hi.partition_point(|&h| h <= count) {
                s if s < 256 && m.lo[s] <= count => s,
                _ => break,
            };
            high = (low + range * m.hi[s] / m.scale - 1) & 0xffff;
            low = (low + range * m.lo[s] / m.scale) & 0xffff;
            loop {
                if (high & 0x8000) == (low & 0x8000) {
                } else if (low & 0x4000) != 0 && (high & 0x4000) == 0 {
                    code ^= 0x4000;
                    low &= 0x3fff;
                    high |= 0x4000;
                } else {
                    m.bump(s);
                    break;
                }
                low = (low << 1) & 0xffff;
                high = ((high << 1) | 1) & 0xffff;
                code = ((code << 1) | bit(&mut pos)) & 0xffff;
            }
            out.push(s as u8);
            if out.len() > MAX_OUT {
                return None;
            }
        }
        Some(out)
    }

    struct Bits {
        buf: Vec<u8>,
        n: usize,
    }

    impl Bits {
        fn put(&mut self, b: u32) {
            if self.n.is_multiple_of(8) {
                self.buf.push(0);
            }
            if b != 0 {
                if let Some(last) = self.buf.last_mut() {
                    *last |= 1 << (self.n % 8);
                }
            }
            self.n += 1;
        }
    }

    fn ac_encode(data: &[u8]) -> Vec<u8> {
        let mut w = Bits {
            buf: Vec::with_capacity(data.len() / 2),
            n: 0,
        };
        for blk in data.chunks(BLOCK) {
            let (mut low, mut high, mut under) = (0u32, 0xffffu32, 0u32);
            let mut m = Model::new();
            for &s in blk {
                let s = s as usize;
                let range = high - low + 1;
                high = (low + range * m.hi[s] / m.scale - 1) & 0xffff;
                low = (low + range * m.lo[s] / m.scale) & 0xffff;
                loop {
                    if (high & 0x8000) == (low & 0x8000) {
                        let b = high >> 15;
                        w.put(b);
                        while under > 0 {
                            w.put(b ^ 1);
                            under -= 1;
                        }
                    } else if (low & 0x4000) != 0 && (high & 0x4000) == 0 {
                        under += 1;
                        low &= 0x3fff;
                        high |= 0x4000;
                    } else {
                        m.bump(s);
                        break;
                    }
                    low = (low << 1) & 0xffff;
                    high = ((high << 1) | 1) & 0xffff;
                }
            }
            let b = (low >> 14) & 1;
            w.put(b);
            under += 1;
            while under > 0 {
                w.put(b ^ 1);
                under -= 1;
            }
            for _ in 0..14 {
                w.put(0);
            }
        }
        w.buf
    }

    fn lz_decode(d: &[u8]) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(d.len().saturating_mul(3).min(MAX_OUT));
        let mut i = 0usize;
        while i < d.len() {
            let len = d[i] as usize;
            i += 1;
            if len == 0 {
                let Some(&b) = d.get(i) else { break };
                out.push(b);
                i += 1;
            } else {
                let Some(o) = d.get(i..i + 2) else { break };
                let off = u16::from_le_bytes([o[0], o[1]]) as usize;
                i += 2;
                if off == 0 || off > out.len() {
                    break;
                }
                let st = out.len() - off;
                for k in 0..len + 3 {
                    let b = out[st + k];
                    out.push(b);
                }
            }
            if out.len() > MAX_OUT {
                return None;
            }
        }
        Some(out)
    }

    fn lz_encode(d: &[u8]) -> Vec<u8> {
        const HASH: usize = 1 << 16;
        let mut head = vec![usize::MAX; HASH];
        let mut prev = vec![usize::MAX; d.len()];
        let hash = |i: usize| -> usize {
            let b = &d[i..i + 4];
            let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            (v.wrapping_mul(2_654_435_761) >> 16) as usize
        };
        let mut out = Vec::with_capacity(d.len());
        let mut i = 0;
        while i < d.len() {
            if i.is_multiple_of(LZ_BLOCK) {
                head.fill(usize::MAX);
            }
            let start = i - (i % LZ_BLOCK);
            let end = (start + LZ_BLOCK).min(d.len());
            let (mut best, mut boff) = (0usize, 0usize);
            if i + 4 <= end {
                let mut p = head[hash(i)];
                while p != usize::MAX && p >= start && i - p <= 0xffff {
                    let lim = 258.min(i - p).min(end - i);
                    if lim > best && lim >= 4 {
                        let mut l = 0;
                        while l < lim && d[p + l] == d[i + l] {
                            l += 1;
                        }
                        if l >= 4 && l > best {
                            best = l;
                            boff = i - p;
                            if l == 258 {
                                break;
                            }
                        }
                    }
                    p = prev[p];
                }
            }
            let step = if best >= 4 {
                out.push((best - 3) as u8);
                out.extend_from_slice(&(boff as u16).to_le_bytes());
                best
            } else {
                out.push(0);
                out.push(d[i]);
                1
            };
            for k in i..i + step {
                if k + 4 <= d.len() {
                    let h = hash(k);
                    prev[k] = head[h];
                    head[h] = k;
                }
            }
            i += step;
        }
        out
    }

    pub fn open(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() <= 16 {
            return None;
        }
        let sum = u32::from_le_bytes(d.get(..4)?.try_into().ok()?);
        if check(&d[4..]) != Some(sum) {
            return None;
        }
        let mut plain = lz_decode(&ac_decode(&d[4..])?)?;
        let len = u32::from_le_bytes(plain.get(..4)?.try_into().ok()?) as usize + 4;
        if plain.get(4..9) != Some(b"ARKS6") || plain.len() < len {
            return None;
        }
        plain.truncate(len);
        Some(plain)
    }

    pub fn pack(plain: &[u8]) -> Result<Vec<u8>, String> {
        let body = ac_encode(&lz_encode(plain));
        let sum = check(&body).ok_or("Erreur MD5 Dishonored 2")?;
        let mut out = Vec::with_capacity(4 + body.len());
        out.extend_from_slice(&sum.to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ S.T.A.L.K.E.R. (LZO1X)
pub mod stalker {
    const MAX_UNPACKED: usize = 256 << 20;

    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn open(d: &[u8]) -> Option<(u32, Vec<u8>)> {
        if d.len() < 16 || u32_at(d, 0)? != u32::MAX {
            return None;
        }
        let ver = u32_at(d, 4)?;
        if !matches!(ver, 3 | 5 | 6) {
            return None;
        }
        let size = u32_at(d, 8)? as usize;
        if !(16..=MAX_UNPACKED).contains(&size) {
            return None;
        }
        let inner = super::lzo1x::decompress(&d[12..], size)?;
        Some((ver, inner))
    }

    pub fn pack(ver: u32, inner: &[u8]) -> Result<Vec<u8>, String> {
        let size = u32::try_from(inner.len()).map_err(|_| "Sauvegarde S.T.A.L.K.E.R. trop grande")?;
        let body = lzokay_native::compress(inner)
            .map_err(|_| "Échec compression LZO1X S.T.A.L.K.E.R.".to_string())?;
        let mut out = Vec::with_capacity(12 + body.len());
        out.extend_from_slice(&u32::MAX.to_le_bytes());
        out.extend_from_slice(&ver.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Batman: Arkham City (.sgd)
pub mod arkhamcity {
    use std::sync::Arc;

    const TAG: [u8; 4] = [0x9e, 0x2a, 0x83, 0xc1];
    const BLOCK: usize = 0x20000;
    const FILE_MIN: usize = 294_912;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Seg {
        pub len: usize,
        pub unc: usize,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub original: Arc<Vec<u8>>,
        pub segs: Vec<Seg>,
    }

    fn be(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        if d.len() < 80
            || be(d, 0)? != 3
            || be(d, 4)? != 1
            || be(d, 20)? != 4
            || d.get(40..44) != Some(&TAG[..])
        {
            return None;
        }
        let (mut segs, mut rec, mut p) = (Vec::new(), Vec::new(), 40usize);
        while d.get(p..p + 4) == Some(&TAG[..]) {
            let (comp, unc) = (be(d, p + 8)? as usize, be(d, p + 12)? as usize);
            let n = unc.div_ceil(BLOCK);
            if be(d, p + 4)? as usize != BLOCK || n == 0 || segs.len() > 8 {
                return None;
            }
            let mut at = p.checked_add(16)?.checked_add(8 * n)?;
            for i in 0..n {
                let bc = be(d, p + 16 + 8 * i)? as usize;
                let bu = be(d, p + 20 + 8 * i)? as usize;
                let data = d.get(at..at.checked_add(bc)?)?;
                let out = std::panic::catch_unwind(|| lzokay_native::decompress_all(data, Some(bu)))
                    .ok()?
                    .ok()?;
                if out.len() != bu {
                    return None;
                }
                rec.extend_from_slice(&out);
                at += bc;
            }
            if at - p - 16 - 8 * n != comp {
                return None;
            }
            segs.push(Seg { len: at - p, unc });
            p = at;
        }
        let total: usize = segs.iter().map(|s| s.unc).sum();
        if segs.is_empty() || rec.len() != total {
            return None;
        }
        Some((
            Layout {
                original: Arc::new(d.to_vec()),
                segs,
            },
            rec,
        ))
    }

    pub fn pack(l: &Layout, rec: &[u8]) -> Result<Vec<u8>, String> {
        let total: usize = l.segs.iter().map(|s| s.unc).sum();
        if rec.len() != total {
            return Err("La taille du flux Batman: Arkham City ne doit pas changer".into());
        }
        let mut out = l.original[..40].to_vec();
        let mut from = 0usize;
        for (k, s) in l.segs.iter().enumerate() {
            let old = s.len as u32;
            let mut blocks = Vec::new();
            for part in rec[from..from + s.unc].chunks(BLOCK) {
                let c = lzokay_native::compress(part)
                    .map_err(|_| "Échec compression LZO1X Batman: Arkham City".to_string())?;
                blocks.push((c, part.len()));
            }
            from += s.unc;
            let comp: usize = blocks.iter().map(|b| b.0.len()).sum();
            let mut seg = Vec::new();
            seg.extend_from_slice(&TAG);
            seg.extend_from_slice(&(BLOCK as u32).to_be_bytes());
            seg.extend_from_slice(&(comp as u32).to_be_bytes());
            seg.extend_from_slice(&(s.unc as u32).to_be_bytes());
            for (c, u) in &blocks {
                seg.extend_from_slice(&(c.len() as u32).to_be_bytes());
                seg.extend_from_slice(&(*u as u32).to_be_bytes());
            }
            for (c, _) in &blocks {
                seg.extend_from_slice(c);
            }
            if let Some(w) = [3usize, 4, 6, 9].get(k) {
                let word = w * 4;
                if be(&out, word) == Some(old) {
                    out[word..word + 4].copy_from_slice(&(seg.len() as u32).to_be_bytes());
                }
            }
            out.extend_from_slice(&seg);
        }
        let cap = l.original.len().max(FILE_MIN);
        if out.len() > cap {
            return Err("Sauvegarde Batman: Arkham City trop grande après recompression".into());
        }
        out.resize(cap, 0);
        Ok(out)
    }
}

// ------------------------------------------------------------------ The Witcher 2 (DZIP / LZF)
pub mod witcher2 {
    use std::sync::Arc;

    const PIECE: usize = 0x1_0000;
    const MAX_SIZE: usize = 256 << 20;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub head_32: [u8; 32],
        pub name: Arc<Vec<u8>>,
        pub time: [u8; 8],
    }

    fn u32le(d: &[u8], at: usize) -> Option<usize> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
    }

    fn u64le(d: &[u8], at: usize) -> Option<usize> {
        usize::try_from(u64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?)).ok()
    }

    fn unlzf(src: &[u8], limit: usize) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(limit);
        let mut i = 0;
        while i < src.len() {
            let c = src[i] as usize;
            i += 1;
            if c < 32 {
                out.extend_from_slice(src.get(i..i + c + 1)?);
                i += c + 1;
            } else {
                let mut len = c >> 5;
                if len == 7 {
                    len += *src.get(i)? as usize;
                    i += 1;
                }
                let back = ((c & 31) << 8) + *src.get(i)? as usize + 1;
                i += 1;
                let from = out.len().checked_sub(back)?;
                for k in 0..len + 2 {
                    let b = out[from + k];
                    out.push(b);
                }
            }
            if out.len() > limit {
                return None;
            }
        }
        Some(out)
    }

    fn lzf(src: &[u8]) -> Vec<u8> {
        const HBITS: u32 = 14;
        let hash = |p: usize| -> usize {
            let v = (u32::from(src[p]) << 16) | (u32::from(src[p + 1]) << 8) | u32::from(src[p + 2]);
            (v.wrapping_mul(2_654_435_761) >> (32 - HBITS)) as usize
        };
        let mut table = vec![usize::MAX; 1 << HBITS];
        let mut out = Vec::with_capacity(src.len() / 2 + 16);
        let mut lit: Vec<u8> = Vec::new();
        let flush = |out: &mut Vec<u8>, lit: &mut Vec<u8>| {
            for c in lit.chunks(32) {
                out.push((c.len() - 1) as u8);
                out.extend_from_slice(c);
            }
            lit.clear();
        };
        let n = src.len();
        let mut i = 0;
        while i + 2 < n {
            let h = hash(i);
            let r = table[h];
            table[h] = i;
            let dist = if r != usize::MAX && i - r <= 8192 {
                i - r
            } else {
                0
            };
            if dist > 0 && src[r..r + 3] == src[i..i + 3] {
                flush(&mut out, &mut lit);
                let lim = (n - i).min(264);
                let mut len = 3;
                while len < lim && src[r + len] == src[i + len] {
                    len += 1;
                }
                let (e, b) = (len - 2, dist - 1);
                if e < 7 {
                    out.push(((e << 5) | (b >> 8)) as u8);
                } else {
                    out.push((7 << 5 | (b >> 8)) as u8);
                    out.push((e - 7) as u8);
                }
                out.push((b & 0xFF) as u8);
                for k in i + 1..i + len {
                    if k + 2 < n {
                        table[hash(k)] = k;
                    }
                }
                i += len;
            } else {
                lit.push(src[i]);
                i += 1;
            }
        }
        lit.extend_from_slice(&src[i..]);
        flush(&mut out, &mut lit);
        out
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        if !d.starts_with(b"DZIP") || u32le(d, 4)? != 2 || u32le(d, 8)? != 1 {
            return None;
        }
        let index = u64le(d, 0x10)?;
        let n = u16::from_le_bytes(d.get(index..)?.get(..2)?.try_into().ok()?) as usize;
        let p = index.checked_add(2)?.checked_add(n)?;
        let time: [u8; 8] = d.get(p..p + 8)?.try_into().ok()?;
        let size = u64le(d, p + 8)?;
        let (off, packed) = (u64le(d, p + 16)?, u64le(d, p + 24)?);
        if off != 0x20 || off.checked_add(packed)? != index || p + 32 != d.len() || size == 0 || size > MAX_SIZE {
            return None;
        }
        let pieces = size.div_ceil(PIECE);
        let mut out = Vec::with_capacity(size.min(d.len().saturating_mul(16)));
        for k in 0..pieces {
            let a = 0x20 + u32le(d, 0x20 + k * 4)?;
            let b = if k + 1 < pieces {
                0x20 + u32le(d, 0x20 + (k + 1) * 4)?
            } else {
                index
            };
            let want = PIECE.min(size - out.len());
            let chunk = unlzf(d.get(a..b)?, want)?;
            if chunk.len() != want {
                return None;
            }
            out.extend_from_slice(&chunk);
        }
        Some((
            Layout {
                head_32: d.get(..32)?.try_into().ok()?,
                name: Arc::new(d[index..index + 2 + n].to_vec()),
                time,
            },
            out,
        ))
    }

    pub fn pack(l: &Layout, inner: &[u8]) -> Result<Vec<u8>, String> {
        let pieces: Vec<Vec<u8>> = inner.chunks(PIECE).map(lzf).collect();
        let mut body = Vec::new();
        let mut at = pieces.len() * 4;
        for p in &pieces {
            let at32 = u32::try_from(at).map_err(|_| "Archive DZIP trop grande")?;
            body.extend_from_slice(&at32.to_le_bytes());
            at += p.len();
        }
        for p in &pieces {
            body.extend_from_slice(p);
        }
        let index = 0x20 + body.len();
        let mut out = l.head_32[..0x10].to_vec();
        out.extend_from_slice(&(index as u64).to_le_bytes());
        out.extend_from_slice(&l.head_32[0x18..0x20]);
        out.extend_from_slice(&body);
        out.extend_from_slice(&l.name);
        out.extend_from_slice(&l.time);
        out.extend_from_slice(&(inner.len() as u64).to_le_bytes());
        out.extend_from_slice(&0x20u64.to_le_bytes());
        out.extend_from_slice(&((index - 0x20) as u64).to_le_bytes());
        Ok(out)
    }
}

// ------------------------------------------------------------------ Dragon Age: The Veilguard (<!--DAS)
pub mod veilguard {
    use std::io::{Read, Write};
    use std::sync::Arc;

    const MAGIC: &[u8] = b"<!--DAS";
    const HEADER: usize = 56;
    const SEED: u32 = 0xA018_471F;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub head_and_meta: Arc<Vec<u8>>,
    }

    fn crc(d: &[u8]) -> u32 {
        let mut c = !SEED;
        c = !c;
        for &b in d {
            c ^= b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
        }
        c
    }

    fn le32(d: &[u8], o: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
    }

    fn le64(d: &[u8], o: usize) -> Option<usize> {
        usize::try_from(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?)).ok()
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        if d.len() <= HEADER + 20 || !d.starts_with(MAGIC) || !d[7].is_ascii_uppercase() || le32(d, 8)? != 2 {
            return None;
        }
        let (dc, mc) = (le64(d, 24)?, le64(d, 40)?);
        if HEADER.checked_add(dc)?.checked_add(mc)? != d.len() {
            return None;
        }
        let data_gz = d.get(HEADER + mc..)?;
        if le32(d, 12)? != crc(data_gz) {
            return None;
        }
        let mut inner = Vec::new();
        flate2::read::GzDecoder::new(data_gz)
            .take(128 << 20)
            .read_to_end(&mut inner)
            .ok()?;
        Some((
            Layout {
                head_and_meta: Arc::new(d[..HEADER + mc].to_vec()),
            },
            inner,
        ))
    }

    pub fn pack(l: &Layout, inner: &[u8]) -> Result<Vec<u8>, String> {
        let mut e = flate2::GzBuilder::new()
            .operating_system(10)
            .write(Vec::new(), flate2::Compression::default());
        e.write_all(inner).map_err(|e| e.to_string())?;
        let packed = e.finish().map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(l.head_and_meta.len() + packed.len());
        out.extend_from_slice(&l.head_and_meta);
        out[12..16].copy_from_slice(&crc(&packed).to_le_bytes());
        out[16..24].copy_from_slice(&(inner.len() as u64).to_le_bytes());
        out[24..32].copy_from_slice(&(packed.len() as u64).to_le_bytes());
        out.extend_from_slice(&packed);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Fable: The Lost Chapters (FableSave!)
pub mod fable {
    use std::io::{Read, Write};
    use std::sync::Arc;

    const MAGIC: &[u8] = b"FableSave!";
    const SLAB: usize = 0x4B000;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub chunk0_len: u32,
        pub chunk0_raw: Arc<Vec<u8>>,
        pub min_len: usize,
    }

    fn crc(d: &[u8]) -> u32 {
        let mut c = 0u32;
        for &b in d {
            let mut x = (c ^ b as u32) & 0xFF;
            for _ in 0..8 {
                x = if x & 1 != 0 {
                    (x >> 1) ^ 0xEDB8_8320
                } else {
                    x >> 1
                };
            }
            c = (c >> 8) ^ x;
        }
        c
    }

    fn u32at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        if !d.starts_with(MAGIC) || d.len() < 36 {
            return None;
        }
        let end = u32at(d, 12)? as usize;
        let (u0, u1, c0) = (u32at(d, 16)?, u32at(d, 20)? as usize, u32at(d, 24)? as usize);
        let c1 = u32at(d, 28 + c0)? as usize;
        if 32 + c0 + c1 != end || u32at(d, end)? != crc(&d[..end]) {
            return None;
        }
        let mut chunk1 = Vec::new();
        flate2::read::ZlibDecoder::new(d.get(32 + c0..end)?)
            .take(128 << 20)
            .read_to_end(&mut chunk1)
            .ok()?;
        if chunk1.len() != u1 {
            return None;
        }
        Some((
            Layout {
                chunk0_len: u0,
                chunk0_raw: Arc::new(d[28..28 + c0].to_vec()),
                min_len: d.len().max(SLAB),
            },
            chunk1,
        ))
    }

    pub fn pack(l: &Layout, chunk1: &[u8]) -> Result<Vec<u8>, String> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(chunk1).map_err(|e| e.to_string())?;
        let packed1 = z.finish().map_err(|e| e.to_string())?;
        let end = 32 + l.chunk0_raw.len() + packed1.len();
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&[0, 0]);
        for n in [end, l.chunk0_len as usize, chunk1.len(), l.chunk0_raw.len()] {
            out.extend_from_slice(&(n as u32).to_le_bytes());
        }
        out.extend_from_slice(&l.chunk0_raw);
        out.extend_from_slice(&(packed1.len() as u32).to_le_bytes());
        out.extend_from_slice(&packed1);
        let sig = crc(&out);
        out.extend_from_slice(&sig.to_le_bytes());
        if out.len() < l.min_len {
            out.resize(l.min_len, 0);
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Sleeping Dogs: Definitive Edition (TC01)
pub mod sleeping_dogs {
    use std::sync::Arc;

    const HEAD: usize = 0x34;
    const KEY: [u8; 32] = [
        0x37, 0x0c, 0x43, 0xb9, 0x91, 0xc9, 0x8c, 0x6c, 0xe5, 0x6f, 0x9d, 0x69, 0xb4, 0xc7, 0x20, 0xd0,
        0x81, 0xae, 0x0d, 0x93, 0xe9, 0xb5, 0x65, 0x6e, 0xb2, 0xf2, 0x11, 0x7c, 0x74, 0xe8, 0x36, 0xd8,
    ];

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub head: Arc<[u8; HEAD]>,
        bits: usize,
    }

    fn crc_msb(d: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in d {
            c ^= (b as u32) << 24;
            for _ in 0..8 {
                c = if c & 0x8000_0000 != 0 {
                    (c << 1) ^ 0x04c1_1db7
                } else {
                    c << 1
                };
            }
        }
        c
    }

    fn key(n: usize, i: usize, s: u8) -> u8 {
        KEY[(n + i) & 31]
            .wrapping_add(KEY[s as usize & 31])
            .wrapping_add(i as u8)
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        if d.len() <= HEAD + 0x84 || !d.starts_with(b"TC01\x01\x00\x06\x00") {
            return None;
        }
        let decl = u32::from_le_bytes(d.get(0x30..0x34)?.try_into().ok()?) as usize;
        if decl != d.len() {
            return None;
        }
        let bits = u64::from_le_bytes(d.get(8..16)?.try_into().ok()?).count_ones() as usize;
        let body_len = d.len() - HEAD - 4;
        let mut plain = vec![0u8; body_len];
        let mut s = 0u8;
        for i in 0..body_len {
            let p = d[HEAD + i] ^ key(bits, i, s);
            plain[i] = p;
            s = s.wrapping_add(p);
        }
        let want_crc = u32::from_le_bytes(d.get(d.len() - 4..)?.try_into().ok()?);
        if crc_msb(&plain) != want_crc {
            return None;
        }
        let head: [u8; HEAD] = d.get(..HEAD)?.try_into().ok()?;
        Some((
            Layout {
                head: Arc::new(head),
                bits,
            },
            plain,
        ))
    }

    pub fn pack(l: &Layout, plain: &[u8]) -> Result<Vec<u8>, String> {
        let total = u32::try_from(HEAD + plain.len() + 4)
            .map_err(|_| "Sauvegarde Sleeping Dogs trop grande")?;
        let sig = crc_msb(plain);
        let mut out = Vec::with_capacity(total as usize);
        out.extend_from_slice(&*l.head);
        out[0x30..0x34].copy_from_slice(&total.to_le_bytes());
        let mut s = 0u8;
        for (i, &p) in plain.iter().enumerate() {
            out.push(p ^ key(l.bits, i, s));
            s = s.wrapping_add(p);
        }
        out.extend_from_slice(&sig.to_le_bytes());
        Ok(out)
    }
}

// ------------------------------------------------------------------ Frontier Cobra (JWE / Planet Zoo / Coaster)
pub mod cobra {
    fn crc32_raw(mut c: u32, d: &[u8]) -> u32 {
        for &b in d {
            c ^= b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
        }
        c
    }

    pub fn open(d: &[u8]) -> Option<([u8; 4], bool, Vec<u8>)> {
        if d.len() < 16 || d[..4] != [0xff, 0x00, 0xfe, 0x01] {
            return None;
        }
        let want = u32::from_be_bytes(d[4..8].try_into().ok()?);
        if crc32_raw(0, &d[16..]) != want {
            return None;
        }
        let ver: [u8; 4] = d[8..12].try_into().ok()?;
        let body_len = u32::from_le_bytes(d[12..16].try_into().ok()?) as usize;
        let body_len_be = u32::from_be_bytes(d[12..16].try_into().ok()?) as usize;
        if body_len != d.len() - 16 && body_len_be != d.len() - 16 {
            return None;
        }
        let big_endian_len = body_len_be == d.len() - 16 && body_len != d.len() - 16;
        Some((ver, big_endian_len, d[16..].to_vec()))
    }

    pub fn pack(ver: &[u8; 4], body: &[u8], big_endian_len: bool) -> Result<Vec<u8>, String> {
        let len = u32::try_from(body.len()).map_err(|_| "Conteneur Cobra trop volumineux")?;
        let crc = crc32_raw(0, body);
        let mut out = Vec::with_capacity(16 + body.len());
        out.extend_from_slice(&[0xff, 0x00, 0xfe, 0x01]);
        out.extend_from_slice(&crc.to_be_bytes());
        out.extend_from_slice(ver);
        if big_endian_len {
            out.extend_from_slice(&len.to_be_bytes());
        } else {
            out.extend_from_slice(&len.to_le_bytes());
        }
        out.extend_from_slice(body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Deus Ex: Mankind Divided (SGD6)
pub mod dxmd {
    use std::io::{Read, Write};
    use std::sync::Arc;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub original: Arc<Vec<u8>>,
        slot: usize,
        off: usize,
        size: usize,
    }

    fn u16_at(d: &[u8], o: usize) -> Option<u16> {
        Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
    }

    fn u32_at(d: &[u8], o: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
    }

    fn u64_at(d: &[u8], o: usize) -> Option<u64> {
        Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
    }

    pub fn open(d: &[u8]) -> Option<(Layout, Vec<u8>)> {
        if d.len() <= 12 + 24 * 5 || !d.starts_with(b"SGD6\x01\x00") {
            return None;
        }
        let n = u16_at(d, 6)? as usize;
        if !(5..=16).contains(&n) {
            return None;
        }
        let mut end = 0usize;
        let mut found = None;
        for k in 0..n {
            let e = 12 + 24 * k;
            let (idx, off, size) = (
                u64_at(d, e)?,
                u64_at(d, e + 8)? as usize,
                u64_at(d, e + 16)? as usize,
            );
            let stop = off.checked_add(size)?;
            if stop > d.len() || off < 12 + 24 * n {
                return None;
            }
            end = end.max(stop);
            if idx == 4 {
                found = Some((k, off, size));
            }
        }
        let (slot, off, size) = found?;
        if off + size != end || u32_at(d, 8)? as usize != end - 12 {
            return None;
        }
        let mut inner = Vec::new();
        flate2::read::ZlibDecoder::new(d.get(off..off + size)?)
            .take(256 << 20)
            .read_to_end(&mut inner)
            .ok()?;
        Some((
            Layout {
                original: Arc::new(d.to_vec()),
                slot,
                off,
                size,
            },
            inner,
        ))
    }

    pub fn pack(l: &Layout, inner: &[u8]) -> Result<Vec<u8>, String> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(inner).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(l.original.len() + packed.len());
        out.extend_from_slice(&l.original[..l.off]);
        out.extend_from_slice(&packed);
        out.extend_from_slice(&l.original[l.off + l.size..]);
        let e = 12 + 24 * l.slot;
        out[e + 16..e + 24].copy_from_slice(&(packed.len() as u64).to_le_bytes());
        let end = l.off + packed.len();
        let total = u32::try_from(end - 12).map_err(|_| "Sauvegarde Deus Ex MD trop grande")?;
        out[8..12].copy_from_slice(&total.to_le_bytes());
        Ok(out)
    }
}
