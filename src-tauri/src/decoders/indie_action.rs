//! Décodeurs et déchiffrements pour jeux indie / action / RPG / Ubisoft Anvil / FromSoftware :
//! SCS `ScsC` (`sii`), MGS V (`mgsv`), Minecraft Dungeons (`mcd`), LEGO Batman TT Games (`ttgames`),
//! Prey 2017 (`prey`), Earth Defense Force 5 (`edf5`), Dragon Ball Xenoverse 2 (`xenoverse2`),
//! Monster Hunter: World (`mhw`), Elden Ring Nightreign (`nightreign`), Ys Oath in Felghana (`ysf`),
//! Disgaea PC (`disgaea`), Grim Dawn (`grimdawn`), Torchlight II (`torchlight2`), PAYDAY 2 (`payday2`),
//! Bloodstained RotN (`bloodstained`), World War Z (`wwz`), Mad Max (`madmax`), CrossCode (`crosscode`),
//! Geometry Dash (`geometrydash`), Don't Starve (`dontstarve`), Hyper Light Drifter (`hld`),
//! Potion Craft (`potion`), Bug Fables (`bugfables`), Dead Island (`deadisland`), Hotline Miami (`hotlinemiami`),
//! Split Fiction (`splitfiction`), Torchlight III (`torchlight`), Chronicon (`chronicon`),
//! Ubisoft Anvil AC Brotherhood..Odyssey (`anvil`), FromSoftware DS1 PTDE (`fromsoft`).

// ------------------------------------------------------------------ SCS Software (ETS2 / ATS)
pub mod sii {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    use std::io::{Read, Write};

    const KEY: [u8; 32] = [
        0x2a, 0x5f, 0xcb, 0x17, 0x91, 0xd2, 0x2f, 0xb6, 0x02, 0x45, 0xb3, 0xd8, 0x36, 0x9e, 0xd0, 0xb2,
        0xc2, 0x73, 0x71, 0x56, 0x3f, 0xbf, 0x1f, 0x3c, 0x9e, 0xdf, 0x6b, 0x11, 0x82, 0x5a, 0x5d, 0x0a,
    ];

    pub fn looks_encrypted(d: &[u8]) -> bool {
        d.len() > 56 && d.starts_with(b"ScsC")
    }

    pub fn decrypt(d: &[u8]) -> Result<Vec<u8>, String> {
        if !looks_encrypted(d) {
            return Err("Pas un fichier ScsC".into());
        }
        let iv: [u8; 16] = d[36..52].try_into().map_err(|_| "IV ScsC invalide".to_string())?;
        let size = u32::from_le_bytes(d[52..56].try_into().map_err(|_| "Taille ScsC invalide".to_string())?) as usize;
        let mut body = d[56..].to_vec();
        body.truncate(body.len() / 16 * 16);
        let plain = cbc::Decryptor::<aes::Aes256>::new(&KEY.into(), &iv.into())
            .decrypt_padded_mut::<aes::cipher::block_padding::NoPadding>(&mut body)
            .map_err(|_| "Déchiffrement ScsC impossible".to_string())?
            .to_vec();
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(&plain[..])
            .read_to_end(&mut out)
            .map_err(|e| format!("Flux zlib ScsC invalide : {e}"))?;
        if out.len() != size {
            return Err("Taille décompressée ScsC inattendue".into());
        }
        Ok(out)
    }

    pub fn encrypt(text: &[u8], iv: [u8; 16]) -> Result<Vec<u8>, String> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(text).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        let body = cbc::Encryptor::<aes::Aes256>::new(&KEY.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(&packed);
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&KEY).map_err(|e| e.to_string())?;
        mac.update(&iv);
        mac.update(&body);
        let mut out = b"ScsC".to_vec();
        out.extend_from_slice(&mac.finalize().into_bytes());
        out.extend_from_slice(&iv);
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Metal Gear Solid V
pub mod mgsv {
    use md5::{Digest, Md5};

    pub const KEYS: [&str; 5] = [
        "TPP_GAME_DATA",
        "PERSONAL_DATA",
        "TPP_CONFIG_DATA",
        "MGO_GAME_DATA",
        "MGSV_GZ_Save_Data_GL_EN",
    ];

    fn marker_ok(m: &[u8]) -> bool {
        matches!(m, b"SVCS" | b"SVAR" | b"gzwi")
    }

    fn stream(key: &str, d: &mut [u8]) {
        let h = Md5::digest(key.as_bytes());
        let mut k = u32::from_le_bytes(h[..4].try_into().unwrap_or([0; 4]));
        let step = |k: &mut u32| {
            *k ^= *k << 13;
            *k ^= *k >> 7;
            *k ^= *k << 5;
        };
        let full = d.len() / 4 * 4;
        for c in d[..full].chunks_exact_mut(4) {
            step(&mut k);
            let v = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) ^ k;
            c.copy_from_slice(&v.to_le_bytes());
        }
        if full < d.len() {
            k ^= k << 13;
            k ^= k >> 7;
            let t = k ^ (k << 5);
            for (i, b) in d[full..].iter_mut().enumerate() {
                *b ^= (t >> (8 * i)) as u8;
            }
        }
    }

    pub fn decrypt(d: &[u8]) -> Option<(&'static str, Vec<u8>)> {
        if d.len() < 28 {
            return None;
        }
        KEYS.iter().find_map(|k| {
            let mut head = [0u8; 20];
            head.copy_from_slice(&d[..20]);
            stream(k, &mut head);
            if !marker_ok(&head[16..20]) {
                return None;
            }
            let mut p = d.to_vec();
            stream(k, &mut p);
            (Md5::digest(&p[16..]).as_slice() == &p[..16]).then_some((*k, p))
        })
    }

    pub fn encrypt(key: &str, plain: &[u8]) -> Vec<u8> {
        let mut p = plain.to_vec();
        if p.len() >= 16 {
            let h = Md5::digest(&p[16..]);
            p[..16].copy_from_slice(&h);
        }
        stream(key, &mut p);
        p
    }
}

// ------------------------------------------------------------------ Minecraft Dungeons
pub mod mcd {
    use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};

    const MAGIC: &[u8; 8] = b"D001\0\0\0\0";
    const KEY: [u8; 32] = [
        0x5C, 0xEB, 0x9D, 0x0A, 0xEB, 0xB9, 0x5A, 0xC0, 0x27, 0x0B, 0x0A, 0xF6, 0x75, 0x3D, 0xFC, 0x0E,
        0xE3, 0xE6, 0x8B, 0xB6, 0x94, 0x79, 0x02, 0x0F, 0x24, 0x30, 0xE2, 0xEA, 0x00, 0x2B, 0xD4, 0xC9,
    ];

    pub fn looks(d: &[u8]) -> bool {
        d.len() >= 24 && d.starts_with(MAGIC) && (d.len() - 8) % 16 == 0
    }

    pub fn open(d: &[u8]) -> Option<Vec<u8>> {
        if !looks(d) {
            return None;
        }
        let c = aes::Aes256::new(GenericArray::from_slice(&KEY));
        let mut out = d[8..].to_vec();
        for blk in out.chunks_mut(16) {
            c.decrypt_block(GenericArray::from_mut_slice(blk));
        }
        if let Some(z) = out.iter().position(|b| *b == 0) {
            out.truncate(z);
        }
        let t = std::str::from_utf8(&out).ok()?.trim_start();
        (t.starts_with('{') || t.starts_with('[')).then_some(out)
    }

    pub fn pack(json: &[u8]) -> Vec<u8> {
        let c = aes::Aes256::new(GenericArray::from_slice(&KEY));
        let mut data = json.to_vec();
        while data.len() % 16 != 0 {
            data.push(0);
        }
        for blk in data.chunks_mut(16) {
            c.encrypt_block(GenericArray::from_mut_slice(blk));
        }
        [&MAGIC[..], &data].concat()
    }
}

// ------------------------------------------------------------------ LEGO Batman TT Games (UE5 RC4)
pub mod ttgames {
    const KEY: [u8; 32] = [
        0x21, 0x38, 0x11, 0x60, 0x17, 0x47, 0x2f, 0x53, 0x5d, 0x37, 0x24, 0x0e, 0x0e, 0x0f, 0x60, 0x43,
        0x2f, 0x0e, 0x3f, 0x0a, 0x27, 0x55, 0x4b, 0x0b, 0x4f, 0x59, 0x25, 0x38, 0x0b, 0x3a, 0x44, 0x17,
    ];

    pub fn rc4(data: &[u8]) -> Vec<u8> {
        let mut s: Vec<u8> = (0..=255).collect();
        let mut j = 0usize;
        for i in 0..256 {
            j = (j + s[i] as usize + KEY[i % KEY.len()] as usize) & 255;
            s.swap(i, j);
        }
        let (mut i, mut j) = (0usize, 0usize);
        data.iter()
            .map(|&b| {
                i = (i + 1) & 255;
                j = (j + s[i] as usize) & 255;
                s.swap(i, j);
                b ^ s[(s[i] as usize + s[j] as usize) & 255]
            })
            .collect()
    }

    pub fn open(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() < 64 || d.starts_with(b"GVAS") || rc4(&d[..4]) != b"GVAS" {
            return None;
        }
        Some(rc4(d))
    }

    pub fn close(data: &[u8]) -> Vec<u8> {
        rc4(data)
    }
}

// ------------------------------------------------------------------ Prey (2017)
pub mod prey {
    use md5::{Digest, Md5};
    use std::io::{Read, Write};

    const MAGIC: &[u8] = b"CRY3SDK";
    const XMLCPB: &[u8] = b"0XBP";
    const CHUNK: usize = 0x8000;

    fn rc4(data: &mut [u8]) {
        let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]);
            s.swap(i, j as usize);
        }
        let (mut i, mut j) = (0u8, 0u8);
        let mut next = || {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[i as usize]);
            s.swap(i as usize, j as usize);
            s[(s[i as usize].wrapping_add(s[j as usize])) as usize]
        };
        for _ in 0..1024 {
            next();
        }
        for b in data {
            *b ^= next();
        }
    }

    fn digest(body: &[u8], header: &[u8]) -> [u8; 16] {
        let mut h = Md5::new();
        h.update(body);
        h.update(&header[..4]);
        h.update([0u8; 16]);
        h.update(&header[20..]);
        h.finalize().into()
    }

    pub fn open(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if !d.starts_with(MAGIC) || d.len() < MAGIC.len() + 64 {
            return None;
        }
        let mut p = d[MAGIC.len()..].to_vec();
        rc4(&mut p);
        let (body, header) = p.split_at(p.len() - 64);
        if &header[..4] != XMLCPB || digest(body, header)[..] != header[4..20] {
            return None;
        }
        let mut out = Vec::new();
        let mut at = 0;
        while at < body.len() {
            let c = u32::from_le_bytes(body.get(at..at + 4)?.try_into().ok()?) as usize;
            let u = u32::from_le_bytes(body.get(at + 4..at + 8)?.try_into().ok()?) as usize;
            let before = out.len();
            flate2::read::ZlibDecoder::new(body.get(at + 8..at + 8 + c)?)
                .read_to_end(&mut out)
                .ok()?;
            if out.len() - before != u {
                return None;
            }
            at += 8 + c;
        }
        Some((out, header.to_vec()))
    }

    pub fn close(header: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
        let mut body = Vec::with_capacity(data.len() / 2);
        for blk in data.chunks(CHUNK) {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(5));
            z.write_all(blk).map_err(|e| e.to_string())?;
            let c = z.finish().map_err(|e| e.to_string())?;
            body.extend_from_slice(&(c.len() as u32).to_le_bytes());
            body.extend_from_slice(&(blk.len() as u32).to_le_bytes());
            body.extend_from_slice(&c);
        }
        let mut h = header.to_vec();
        if h.len() < 20 {
            return Err("En-tête Prey invalide".into());
        }
        let sum = digest(&body, &h);
        h[4..20].copy_from_slice(&sum);
        body.extend_from_slice(&h);
        rc4(&mut body);
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Earth Defense Force 5
pub mod edf5 {
    use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
    use aes::Aes256;
    use md5::{Digest, Md5};

    use crate::decoders::common::crc32c;

    const NAME: &str = "MAIN.GST";

    fn md5_utf16(s: &str) -> [u8; 16] {
        let bytes: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        Md5::digest(&bytes).into()
    }

    fn ctr(d: &[u8]) -> Vec<u8> {
        let mut key = md5_utf16(&format!("edf5{NAME}.sav")).to_vec();
        key.extend_from_slice(b"Edf5.*_Steam_Ver");
        let cipher = Aes256::new(GenericArray::from_slice(&key));
        let mut counter = u128::from_be_bytes(md5_utf16(&format!("edf5{NAME}.stm")));
        let mut out = d.to_vec();
        for chunk in out.chunks_mut(16) {
            let mut block = GenericArray::clone_from_slice(&counter.to_be_bytes());
            cipher.encrypt_block(&mut block);
            for (b, k) in chunk.iter_mut().zip(block.iter()) {
                *b ^= k;
            }
            counter = counter.wrapping_add(1);
        }
        out
    }

    fn sum_ok(p: &[u8]) -> bool {
        p.len() > 0x150
            && p.starts_with(b"MDB0")
            && u32::from_le_bytes([p[12], p[13], p[14], p[15]]) == !crc32c(&p[0x20..])
    }

    pub fn fix(p: &mut [u8]) {
        if p.len() > 0x20 {
            let c = !crc32c(&p[0x20..]);
            p[12..16].copy_from_slice(&c.to_le_bytes());
        }
    }

    pub fn open(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() <= 0x150 || d.len() >= 0x10_0000 || !ctr(&d[..16]).starts_with(b"MDB0") {
            return None;
        }
        let plain = ctr(d);
        sum_ok(&plain).then_some(plain)
    }

    pub fn close(plain: &[u8]) -> Vec<u8> {
        let mut p = plain.to_vec();
        fix(&mut p);
        ctr(&p)
    }
}

// ------------------------------------------------------------------ Dragon Ball Xenoverse 2
pub mod xenoverse2 {
    use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
    use md5::{Digest, Md5};

    const KEY: &[u8; 32] = b"PR]-<Q9*WxHsV8rcW!JuH7k_ug:T5ApX";
    const IV: &[u8; 16] = b"_Y7]mD1ziyH#Ar=0";
    const SIG: u32 = 0x4C01_8948;
    const SIZES: [(usize, usize); 4] = [
        (504_896, 504_720),
        (723_136, 722_968),
        (914_080, 913_912),
        (0x12A2A0, 0x12A1F8),
    ];

    fn ctr(buf: &mut [u8], key: &[u8; 32], iv: &[u8; 16]) {
        let aes = aes::Aes256::new(GenericArray::from_slice(key));
        let mut counter = *iv;
        for chunk in buf.chunks_mut(16) {
            let mut block = GenericArray::clone_from_slice(&counter);
            aes.encrypt_block(&mut block);
            for (b, k) in chunk.iter_mut().zip(block.iter()) {
                *b ^= k;
            }
            for i in (0..16).rev() {
                counter[i] = counter[i].wrapping_add(1);
                if counter[i] != 0 {
                    break;
                }
            }
        }
    }

    fn sum_every_32(b: &[u8]) -> u8 {
        b.iter().step_by(0x20).fold(0u8, |a, &x| a.wrapping_add(x))
    }

    pub fn open(d: &[u8]) -> Option<Vec<u8>> {
        let (_, dsize) = *SIZES.iter().find(|s| s.0 == d.len())?;
        if u32::from_le_bytes(d[..4].try_into().ok()?) != SIG {
            return None;
        }
        let es = u32::from_le_bytes(d[8..12].try_into().ok()?) as usize;
        if es != dsize + 0x80 || 0x20 + es > d.len() {
            return None;
        }
        let mut copy = d[0x20..0x20 + es].to_vec();
        if Md5::digest(&copy)[..] != d[0x10..0x20] {
            return None;
        }
        ctr(&mut copy[..0x80], KEY, IV);
        if &copy[..4] != b"#SAV" {
            return None;
        }
        let at = if copy[5] & 4 != 0 { 0x4C } else { 0x1C };
        let key2: [u8; 32] = copy[at..at + 32].try_into().ok()?;
        let iv2: [u8; 16] = copy[at + 32..at + 48].try_into().ok()?;
        let mut data = copy[0x80..].to_vec();
        ctr(&mut data, &key2, &iv2);
        (data.starts_with(b"#SAV") && data.len() == dsize).then_some(data)
    }

    pub fn close(outer: &[u8], inner: &[u8]) -> Result<Vec<u8>, String> {
        let (_, dsize) = *SIZES
            .iter()
            .find(|s| s.0 == outer.len())
            .ok_or("Conteneur Xenoverse 2 invalide")?;
        if inner.len() != dsize || !inner.starts_with(b"#SAV") {
            return Err("La taille ou l'en-tête #SAV Xenoverse 2 est invalide".into());
        }
        let es = dsize + 0x80;
        let mut copy = outer[0x20..0x20 + es].to_vec();
        ctr(&mut copy[..0x80], KEY, IV);
        let at = if copy[5] & 4 != 0 { 0x4C } else { 0x1C };
        let key2: [u8; 32] = copy[at..at + 32].try_into().map_err(|_| "Clé interne invalide".to_string())?;
        let iv2: [u8; 16] = copy[at + 32..at + 48].try_into().map_err(|_| "IV interne invalide".to_string())?;
        let mut head = copy[..0x80].to_vec();
        head[0x1A] = sum_every_32(inner);
        let mut data = inner.to_vec();
        ctr(&mut data, &key2, &iv2);
        head[0x1B] = sum_every_32(&data);
        head[0x14] = head[5].wrapping_add(head[0x15..0x1C].iter().fold(0u8, |a, &x| a.wrapping_add(x)));
        let mut section = head;
        ctr(&mut section, KEY, IV);
        section.extend_from_slice(&data);
        let mut out = outer.to_vec();
        out[0x20..0x20 + es].copy_from_slice(&section);
        let md5 = Md5::digest(&out[0x20..0x20 + es]);
        out[0x10..0x20].copy_from_slice(&md5);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Monster Hunter: World (pré-Iceborne)
pub mod mhw {
    use blowfish::cipher::generic_array::GenericArray;
    use blowfish::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use sha1::{Digest, Sha1};

    const KEY: &[u8] = b"xieZjoe#P2134-3zmaghgpqoe0z8$3azeq";
    const BASE_SIZE: usize = 9_438_432;

    fn blowfish_all(d: &mut [u8], encrypt: bool) {
        let Ok(c) = blowfish::BlowfishLE::new_from_slice(KEY) else { return };
        for b in d.chunks_exact_mut(8) {
            let b = GenericArray::from_mut_slice(b);
            if encrypt {
                c.encrypt_block(b);
            } else {
                c.decrypt_block(b);
            }
        }
    }

    fn u32_at(d: &[u8], o: usize) -> u32 {
        d.get(o..o + 4)
            .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn sha_field(d: &[u8]) -> [u8; 20] {
        let h = Sha1::digest(&d[64..]);
        let mut out = [0u8; 20];
        out.copy_from_slice(&h);
        for w in out.chunks_exact_mut(4) {
            w.reverse();
        }
        out
    }

    fn header_ok(d: &[u8]) -> bool {
        u32_at(d, 0) == 1 && u32_at(d, 4) == 0x2017_0519 && u32_at(d, 8) == 0x20
    }

    pub fn looks(d: &[u8]) -> bool {
        if d.len() != BASE_SIZE {
            return false;
        }
        let mut head = [0u8; 16];
        head.copy_from_slice(&d[..16]);
        blowfish_all(&mut head, false);
        header_ok(&head)
    }

    pub fn decrypt(raw: &[u8]) -> Option<Vec<u8>> {
        if !looks(raw) {
            return None;
        }
        let mut d = raw.to_vec();
        blowfish_all(&mut d, false);
        (d[12..32] == sha_field(&d)).then_some(d)
    }

    pub fn encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
        if plain.len() != BASE_SIZE || !header_ok(plain) {
            return Err("Sauvegarde MHW invalide".into());
        }
        let mut d = plain.to_vec();
        let sig = sha_field(&d);
        d[12..32].copy_from_slice(&sig);
        blowfish_all(&mut d, true);
        Ok(d)
    }
}

// ------------------------------------------------------------------ Ys: The Oath in Felghana
pub mod ysf {
    use crate::decoders::common::crc32;

    const SIZE: usize = 7208;
    const B1: usize = 0x30;
    const B1_LEN: usize = 0x8C;
    const B2: usize = 0xBC;

    fn le32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
    }
    fn put32(d: &mut [u8], at: usize, v: u32) {
        d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn nacci(buf: &mut [u8], seed: u32, add: bool) {
        let mut n = seed;
        for b in buf {
            n = n.wrapping_mul(0x3D09);
            let k = (n >> 16) as u8;
            *b = if add { b.wrapping_add(k) } else { b.wrapping_sub(k) };
        }
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() == SIZE && d.starts_with(b"Ys3\0") && &d[0x27..0x30] == b"Nacci,Thx" && le32(d, 8) as usize == SIZE
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if !looks(d) || crc32(&d[B1..B1 + 0x30]) != le32(d, 0xC) {
            return None;
        }
        let mut p = d.to_vec();
        nacci(&mut p[B1..B1 + B1_LEN], le32(d, 0x10), false);
        if crc32(&d[B2..]) != le32(&p, 0xB0) {
            return None;
        }
        let seed2 = le32(&p, 0xAC);
        nacci(&mut p[B2..], seed2, false);
        Some(p)
    }

    pub fn pack(p: &[u8]) -> Result<Vec<u8>, String> {
        if p.len() != SIZE {
            return Err("La sauvegarde Ys doit garder sa taille de 7208 octets".into());
        }
        let mut out = p.to_vec();
        let seed2 = le32(&out, 0xAC);
        nacci(&mut out[B2..], seed2, true);
        let crc2 = crc32(&out[B2..]);
        put32(&mut out, 0xB0, crc2);
        let seed1 = le32(&out, 0x10);
        nacci(&mut out[B1..B1 + B1_LEN], seed1, true);
        let crc1 = crc32(&out[B1..B1 + 0x30]);
        put32(&mut out, 0xC, crc1);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Disgaea PC (YKCMP_V1 + XOR4)
pub mod disgaea {
    const DATA: usize = 0x44;
    const UNPACKED: usize = 0x48878;
    const COUNT_AT: usize = 0x44830;
    const MAX_CHARS: usize = 0x80;

    fn decrypt(raw: &[u8]) -> Option<Vec<u8>> {
        let key: [u8; 4] = raw.get(0x20..0x24)?.try_into().ok()?;
        let mut d = raw.to_vec();
        for (i, b) in d.iter_mut().enumerate() {
            if (0x20..0x24).contains(&i) || i >= 0x30 {
                *b ^= key[i % 4];
            }
        }
        Some(d)
    }

    fn le32(d: &[u8], at: usize) -> Option<usize> {
        d.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }

    fn unpack(c: &[u8], size: usize) -> Option<Vec<u8>> {
        let mut out: Vec<u8> = Vec::with_capacity(size);
        let mut p = 0usize;
        while p < c.len() && out.len() < size {
            let b = c[p] as usize;
            let (len, back) = match b {
                0 => {
                    p += 1;
                    continue;
                }
                1..=0x7F => {
                    out.extend(c.get(p + 1..p + 1 + b)?);
                    p += 1 + b;
                    continue;
                }
                0x80..=0xBF => {
                    p += 1;
                    (((b - 0x80) >> 4) + 1, ((b - 0x80) & 15) + 1)
                }
                0xC0..=0xDF => {
                    let v = (b - 0xC0 + 2, *c.get(p + 1)? as usize + 1);
                    p += 2;
                    v
                }
                _ => {
                    let (t, t2) = (*c.get(p + 1)? as usize, *c.get(p + 2)? as usize);
                    p += 3;
                    (((b - 0xE0) << 4) + (t >> 4) + 3, ((t & 15) << 8) + t2 + 1)
                }
            };
            if back > out.len() || out.len() + len > size {
                return None;
            }
            for _ in 0..len {
                out.push(out[out.len() - back]);
            }
        }
        (out.len() == size).then_some(out)
    }

    fn pack_lz(d: &[u8]) -> Vec<u8> {
        const WINDOW: usize = 4096;
        const MAX_LEN: usize = 514;
        fn flush(out: &mut Vec<u8>, lit: &mut Vec<u8>) {
            for c in lit.chunks(0x7F) {
                out.push(c.len() as u8);
                out.extend(c);
            }
            lit.clear();
        }
        let hash = |i: usize| ((usize::from(d[i]) << 8) ^ (usize::from(d[i + 1]) << 4) ^ usize::from(d[i + 2])) & 0xFFFF;
        let mut head = vec![usize::MAX; 0x10000];
        let mut prev = vec![usize::MAX; d.len()];
        let mut out = Vec::with_capacity(d.len() / 8 + 64);
        let mut lit: Vec<u8> = vec![];
        let mut i = 0usize;
        let insert = |head: &mut Vec<usize>, prev: &mut Vec<usize>, i: usize| {
            if i + 3 <= d.len() {
                let h = hash(i);
                prev[i] = head[h];
                head[h] = i;
            }
        };
        while i < d.len() {
            let (mut best, mut best_back) = (0usize, 0usize);
            if i + 3 <= d.len() {
                let max = MAX_LEN.min(d.len() - i);
                let mut cand = head[hash(i)];
                let mut tries = 0;
                while cand != usize::MAX && i - cand <= WINDOW && tries < 48 {
                    let mut l = 0;
                    while l < max && d[cand + l] == d[i + l] {
                        l += 1;
                    }
                    if l > best {
                        best = l;
                        best_back = i - cand;
                        if l == max {
                            break;
                        }
                    }
                    cand = prev[cand];
                    tries += 1;
                }
            }
            let code = if best >= 2 && best_back <= 16 {
                let l = best.min(4);
                Some((l, vec![0x80 + (((l - 1) << 4) | (best_back - 1)) as u8]))
            } else if best >= 2 && best_back <= 256 {
                let l = best.min(33);
                Some((l, vec![0xC0 + (l - 2) as u8, (best_back - 1) as u8]))
            } else if best >= 3 {
                let l = best;
                Some((
                    l,
                    vec![
                        0xE0 + ((l - 3) >> 4) as u8,
                        ((((l - 3) & 15) << 4) | ((best_back - 1) >> 8)) as u8,
                        ((best_back - 1) & 0xFF) as u8,
                    ],
                ))
            } else {
                None
            };
            match code {
                Some((l, bytes)) => {
                    flush(&mut out, &mut lit);
                    out.extend(bytes);
                    for k in 0..l {
                        insert(&mut head, &mut prev, i + k);
                    }
                    i += l;
                }
                None => {
                    lit.push(d[i]);
                    insert(&mut head, &mut prev, i);
                    i += 1;
                }
            }
        }
        flush(&mut out, &mut lit);
        out
    }

    pub fn open(raw: &[u8]) -> Option<Vec<u8>> {
        if raw.len() < DATA + 8 || raw.len() > (4 << 20) {
            return None;
        }
        let d = decrypt(raw)?;
        if &d[0x30..0x38] != b"YKCMP_V1" || le32(&d, 0x40)? != UNPACKED {
            return None;
        }
        let length = le32(&d, 0x2C)?;
        let end = 0x30 + length;
        if length < 0x14 || end > d.len() || ((end + 3) & !3) != d.len() || le32(&d, 0x3C)? != length {
            return None;
        }
        let unpacked = unpack(&d[DATA..end], UNPACKED)?;
        let count = u16::from_le_bytes([unpacked[COUNT_AT], unpacked[COUNT_AT + 1]]) as usize;
        (1..=MAX_CHARS).contains(&count).then_some(unpacked)
    }

    pub fn close(outer: &[u8], inner: &[u8]) -> Result<Vec<u8>, String> {
        if inner.len() != UNPACKED {
            return Err("La taille décompressée de Disgaea PC ne peut pas changer".into());
        }
        let mut d = decrypt(outer).ok_or("Conteneur Disgaea PC invalide")?;
        let comp = pack_lz(inner);
        let length = 0x14 + comp.len();
        d.truncate(DATA);
        d.extend_from_slice(&comp);
        d[0x2C..0x30].copy_from_slice(&(length as u32).to_le_bytes());
        d[0x28..0x2C].copy_from_slice(&(length.div_ceil(4) as u32).to_le_bytes());
        d[0x3C..0x40].copy_from_slice(&(length as u32).to_le_bytes());
        d.resize((0x30 + length + 3) & !3, 0);
        let key: [u8; 4] = [outer[0x20], outer[0x21], outer[0x22], outer[0x23]];
        for (i, b) in d.iter_mut().enumerate() {
            if (0x20..0x24).contains(&i) || i >= 0x30 {
                *b ^= key[i % 4];
            }
        }
        Ok(d)
    }
}

// ------------------------------------------------------------------ Grim Dawn
pub mod grimdawn {
    const SEED_MASK: u32 = 0x5555_5555;
    const MAGIC: u32 = u32::from_le_bytes(*b"GDCX");

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Seg {
        Words(u32),
        Bytes(u32),
        Len,
        Sum,
    }

    fn table(seed: u32) -> Box<[u32; 256]> {
        let mut t = Box::new([0u32; 256]);
        let mut v = seed;
        for e in t.iter_mut() {
            v = v.rotate_right(1).wrapping_mul(39_916_801);
            *e = v;
        }
        t
    }

    struct Cur<'a> {
        d: &'a [u8],
        pos: usize,
        t: Box<[u32; 256]>,
        k: u32,
        plain: Vec<u8>,
        plan: Vec<Seg>,
    }

    impl<'a> Cur<'a> {
        fn need(&self, n: usize) -> Result<&'a [u8], String> {
            self.d
                .get(self.pos..self.pos + n)
                .ok_or_else(|| format!("Fin de sauvegarde Grim Dawn inattendue à {}", self.pos))
        }
        fn seg(&mut self, s: Seg) {
            match (self.plan.last_mut(), s) {
                (Some(Seg::Words(n)), Seg::Words(m)) => *n += m,
                (Some(Seg::Bytes(n)), Seg::Bytes(m)) => *n += m,
                _ => self.plan.push(s),
            }
        }
        fn word(&mut self, absorb: bool, seg: Seg) -> Result<u32, String> {
            let raw = self.need(4)?;
            let c = u32::from_le_bytes(raw.try_into().map_err(|_| "u32".to_string())?);
            self.pos += 4;
            let v = c ^ self.k;
            if absorb {
                for &b in raw {
                    self.k ^= self.t[b as usize];
                }
            }
            self.plain.extend_from_slice(&v.to_le_bytes());
            self.seg(seg);
            Ok(v)
        }
        fn u32(&mut self) -> Result<u32, String> {
            self.word(true, Seg::Words(1))
        }
        fn bytes(&mut self, n: usize) -> Result<Vec<u8>, String> {
            let raw = self.need(n)?;
            self.pos += n;
            let out: Vec<u8> = raw
                .iter()
                .map(|&b| {
                    let v = b ^ (self.k as u8);
                    self.k ^= self.t[b as usize];
                    v
                })
                .collect();
            self.plain.extend_from_slice(&out);
            self.seg(Seg::Bytes(n as u32));
            Ok(out)
        }
        fn byte(&mut self) -> Result<u8, String> {
            Ok(self.bytes(1)?[0])
        }
        fn str(&mut self) -> Result<String, String> {
            let n = self.u32()? as usize;
            if n > 0x10_000 {
                return Err("Chaîne Grim Dawn trop longue".into());
            }
            let b = self.bytes(n)?;
            Ok(String::from_utf8_lossy(&b).into_owned())
        }
        fn wstr(&mut self) -> Result<String, String> {
            let n = self.u32()? as usize;
            if n > 0x10_000 {
                return Err("Chaîne UTF-16 Grim Dawn trop longue".into());
            }
            let b = self.bytes(n * 2)?;
            let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            Ok(String::from_utf16_lossy(&u))
        }
        fn skip_words(&mut self, n: usize) -> Result<(), String> {
            for _ in 0..n {
                self.u32()?;
            }
            Ok(())
        }
        fn left(&self) -> usize {
            self.d.len().saturating_sub(self.pos)
        }
        fn count(&mut self, each: usize) -> Result<usize, String> {
            let n = self.u32()? as usize;
            if n.saturating_mul(each) > self.left() {
                return Err(format!("Compteur Grim Dawn invalide {n}"));
            }
            Ok(n)
        }
        fn begin(&mut self) -> Result<(u32, usize), String> {
            let id = self.u32()?;
            let len = self.word(false, Seg::Len)? as usize;
            let end = self
                .pos
                .checked_add(len)
                .filter(|&e| e + 4 <= self.d.len())
                .ok_or_else(|| format!("Bloc Grim Dawn {id} hors limites"))?;
            Ok((id, end))
        }
        fn end(&mut self, id: u32, end: usize) -> Result<(), String> {
            if self.pos != end {
                return Err(format!("Bloc Grim Dawn {id} mal aligné"));
            }
            self.sum()
        }
        fn rest(&mut self, end: usize) -> Result<(), String> {
            if self.pos > end {
                return Err("Bloc Grim Dawn dépassé".into());
            }
            let n = end - self.pos;
            if n % 4 != 0 {
                return Err(format!("{n} octets inconnus à la fin d'un bloc Grim Dawn"));
            }
            self.skip_words(n / 4)
        }
        fn sum(&mut self) -> Result<(), String> {
            let raw = self.need(4)?;
            let c = u32::from_le_bytes(raw.try_into().map_err(|_| "sum".to_string())?);
            if c != self.k {
                return Err("Somme de contrôle Grim Dawn invalide".into());
            }
            self.pos += 4;
            self.plain.extend_from_slice(&c.to_le_bytes());
            self.seg(Seg::Sum);
            Ok(())
        }
    }

    fn item(c: &mut Cur, v2: bool) -> Result<(), String> {
        for _ in 0..5 {
            let _ = c.str()?;
        }
        let _ = c.u32()?;
        let _ = c.str()?;
        let _ = c.str()?;
        let _ = c.u32()?;
        let _ = c.str()?;
        let _ = c.str()?;
        let _ = c.u32()?;
        if v2 {
            let _ = c.str()?;
            let _ = c.str()?;
        }
        let _ = c.u32()?;
        let _ = c.u32()?;
        if v2 {
            c.skip_words(2)?;
        }
        Ok(())
    }

    fn uid_lists(c: &mut Cur, n: usize) -> Result<(), String> {
        for _ in 0..n {
            let k = c.count(16)?;
            let _ = c.bytes(16 * k)?;
        }
        Ok(())
    }

    fn hotslot(c: &mut Cur) -> Result<(), String> {
        match c.u32()? {
            0 => {
                let _ = c.str()?;
                let _ = c.byte()?;
                let _ = c.str()?;
                let _ = c.u32()?;
            }
            4 => {
                let _ = c.str()?;
                let _ = c.str()?;
                let _ = c.str()?;
                let _ = c.wstr()?;
            }
            _ => {}
        }
        Ok(())
    }

    fn block(c: &mut Cur, id: u32, end: usize) -> Result<(), String> {
        let v = c.u32()?;
        match id {
            1 => {
                let _ = c.bytes(2)?;
                let _ = c.byte()?;
                let _ = c.byte()?;
                let _ = c.u32()?;
                let _ = c.byte()?;
                let _ = c.u32()?;
                let _ = c.byte()?;
                if (2..=4).contains(&v) {
                    let _ = c.u32()?;
                }
                let _ = c.bytes(3)?;
                let _ = c.str()?;
                if v >= 5 {
                    let n = c.count(1)?;
                    let _ = c.bytes(n)?;
                }
            }
            2 => {
                c.skip_words(6)?;
                c.skip_words(5)?;
            }
            3 => {
                let v2 = v >= 11;
                if c.byte()? != 0 {
                    let sacks = c.count(4)?;
                    c.skip_words(2)?;
                    for _ in 0..sacks {
                        let (sid, send) = c.begin()?;
                        let _ = c.byte()?;
                        for _ in 0..c.count(4)? {
                            item(c, v2)?;
                            c.skip_words(2)?;
                        }
                        c.end(sid, send)?;
                    }
                    let _ = c.byte()?;
                    for _ in 0..12 {
                        item(c, v2)?;
                        let _ = c.byte()?;
                    }
                    for _ in 0..2 {
                        let _ = c.byte()?;
                        for _ in 0..2 {
                            item(c, v2)?;
                            let _ = c.byte()?;
                        }
                    }
                }
            }
            4 => {
                let v2 = v >= 11;
                for _ in 0..c.count(4)? {
                    let (sid, send) = c.begin()?;
                    c.skip_words(2)?;
                    for _ in 0..c.count(4)? {
                        item(c, v2)?;
                        c.skip_words(2)?;
                    }
                    if v2 {
                        c.skip_words(4)?;
                        let _ = c.wstr()?;
                    }
                    c.end(sid, send)?;
                }
            }
            5 => {
                uid_lists(c, 3)?;
                let _ = c.bytes(48)?;
            }
            6 | 7 => uid_lists(c, 3)?,
            17 => uid_lists(c, 6)?,
            8 => {
                let v2 = v >= 8;
                for _ in 0..c.count(4)? {
                    let _ = c.str()?;
                    let _ = c.u32()?;
                    let _ = c.byte()?;
                    if v2 {
                        let _ = c.byte()?;
                    }
                    c.skip_words(3)?;
                    let _ = c.bytes(2)?;
                    let _ = c.str()?;
                    let _ = c.str()?;
                }
                let _ = c.u32()?;
                c.skip_words(2)?;
                for _ in 0..c.count(4)? {
                    for _ in 0..3 {
                        let _ = c.str()?;
                    }
                    let _ = c.u32()?;
                    let _ = c.str()?;
                }
                if v >= 6 {
                    for _ in 0..c.count(16)? {
                        for _ in 0..4 {
                            let _ = c.str()?;
                        }
                    }
                }
            }
            10 => {
                for _ in 0..3 {
                    for _ in 0..c.count(4)? {
                        let _ = c.str()?;
                    }
                }
            }
            12 => {
                for _ in 0..c.count(4)? {
                    let _ = c.str()?;
                }
            }
            13 => {
                let _ = c.u32()?;
                for _ in 0..c.count(14)? {
                    let _ = c.byte()?;
                    let _ = c.byte()?;
                    let _ = c.u32()?;
                    c.skip_words(2)?;
                }
            }
            14 => {
                let _ = c.byte()?;
                let _ = c.u32()?;
                let _ = c.byte()?;
                for _ in 0..5 {
                    let _ = c.str()?;
                    let _ = c.str()?;
                    let _ = c.byte()?;
                }
                if v >= 7 {
                    for _ in 0..c.count(8)? {
                        c.skip_words(2)?;
                        for _ in 0..46 {
                            hotslot(c)?;
                        }
                    }
                    let _ = c.u32()?;
                } else {
                    for _ in 0..if v == 4 { 36 } else { 46 } {
                        hotslot(c)?;
                    }
                    let _ = c.u32()?;
                    if v == 6 {
                        let _ = c.u32()?;
                    }
                }
            }
            15 => {
                let n = c.count(4)?;
                c.skip_words(n)?;
            }
            16 => {
                c.skip_words(12)?;
                for _ in 0..3 {
                    let _ = c.str()?;
                    c.skip_words(2)?;
                    let _ = c.str()?;
                    let _ = c.str()?;
                }
                c.skip_words(19)?;
                if v >= 11 {
                    for _ in 0..c.count(8)? {
                        let _ = c.str()?;
                        let _ = c.u32()?;
                    }
                    c.skip_words(2)?;
                    let _ = c.byte()?;
                }
                c.skip_words(2)?;
                if v >= 12 {
                    c.skip_words(2)?;
                }
            }
            _ => {}
        }
        c.rest(end)
    }

    pub fn decrypt(file: &[u8]) -> Option<(u32, Vec<u8>, Vec<Seg>)> {
        let seed = u32::from_le_bytes(file.get(..4)?.try_into().ok()?) ^ SEED_MASK;
        if u32::from_le_bytes(file.get(4..8)?.try_into().ok()?) ^ seed != MAGIC {
            return None;
        }
        let mut c = Cur {
            d: file,
            pos: 4,
            t: table(seed),
            k: seed,
            plain: Vec::with_capacity(file.len()),
            plan: Vec::new(),
        };
        if c.u32().ok()? != MAGIC {
            return None;
        }
        let pre = c.u32().ok()?;
        let _ = c.wstr().ok()?;
        let _ = c.byte().ok()?;
        let _ = c.str().ok()?;
        let _ = c.u32().ok()?;
        let _ = c.byte().ok()?;
        if pre >= 2 {
            let _ = c.byte().ok()?;
        }
        c.sum().ok()?;
        let _ = c.u32().ok()?;
        let _ = c.bytes(16).ok()?;
        while c.pos < c.d.len() {
            let (id, end) = c.begin().ok()?;
            block(&mut c, id, end).ok()?;
            c.end(id, end).ok()?;
        }
        Some((seed, c.plain, c.plan))
    }

    pub fn encrypt(seed: u32, plan: &[Seg], plain: &[u8]) -> Result<Vec<u8>, String> {
        let t = table(seed);
        let mut k = seed;
        let mut out = Vec::with_capacity(plain.len() + 4);
        out.extend_from_slice(&(seed ^ SEED_MASK).to_le_bytes());
        let mut i = 0;
        let short = || "La taille des données Grim Dawn ne peut pas changer".to_string();
        let word = |i: usize| {
            plain
                .get(i..i + 4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap_or([0; 4])))
                .ok_or_else(short)
        };
        for s in plan {
            match *s {
                Seg::Words(n) => {
                    for _ in 0..n {
                        let cb = (word(i)? ^ k).to_le_bytes();
                        out.extend_from_slice(&cb);
                        for b in cb {
                            k ^= t[b as usize];
                        }
                        i += 4;
                    }
                }
                Seg::Bytes(n) => {
                    for _ in 0..n {
                        let b = *plain.get(i).ok_or_else(short)? ^ (k as u8);
                        out.push(b);
                        k ^= t[b as usize];
                        i += 1;
                    }
                }
                Seg::Len => {
                    out.extend_from_slice(&(word(i)? ^ k).to_le_bytes());
                    i += 4;
                }
                Seg::Sum => {
                    word(i)?;
                    out.extend_from_slice(&k.to_le_bytes());
                    i += 4;
                }
            }
        }
        if i != plain.len() {
            return Err(short());
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Torchlight II
pub mod torchlight2 {
    const VERSION: u32 = 0x44;

    fn invert(b: u8) -> u8 {
        if b == 0 || b == 0xFF { b } else { b ^ 0xFF }
    }
    fn checksum(d: &[u8]) -> u32 {
        d.iter().fold(0x14D3u32, |c, &b| c.wrapping_mul(33).wrapping_add(u32::from(b)))
    }
    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    pub fn unpack(file: &[u8]) -> Option<Vec<u8>> {
        if file.len() < 13
            || u32_at(file, 0)? != VERSION
            || file[4] != 1
            || u32_at(file, file.len() - 4)? as usize != file.len()
        {
            return None;
        }
        let body = &file[9..file.len() - 4];
        let n = body.len();
        let plain: Vec<u8> = (0..n).map(|i| invert((body[i] >> 4) | (body[n - 1 - i] << 4))).collect();
        (checksum(&plain) == u32_at(file, 5)?).then_some(plain)
    }

    pub fn pack(plain: &[u8]) -> Vec<u8> {
        let n = plain.len();
        let mut body = vec![0u8; n];
        let (mut i, mut j) = (0usize, n.wrapping_sub(1));
        while n > 0 && i <= j {
            let (s, e) = (invert(plain[i]), invert(plain[j]));
            body[i] = (s << 4) | (e >> 4);
            body[j] = (s >> 4) | (e << 4);
            i += 1;
            if j == 0 {
                break;
            }
            j -= 1;
        }
        let mut out = Vec::with_capacity(n + 13);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.push(1);
        out.extend_from_slice(&checksum(plain).to_le_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&((n + 13) as u32).to_le_bytes());
        out
    }
}

// ------------------------------------------------------------------ PAYDAY 2
pub mod payday2 {
    use md5::{Digest, Md5};
    use serde_json::{Map, Value};

    const XOR_KEY: [u8; 34] = [
        0x74, 0x3E, 0x3F, 0xA4, 0x32, 0x43, 0x26, 0x2E, 0x23, 0x36, 0x37, 0x6A, 0x6D, 0x3A, 0x48, 0x47,
        0x3D, 0x53, 0x2D, 0x63, 0x41, 0x6B, 0x29, 0x38, 0x6A, 0x68, 0x5F, 0x4D, 0x4A, 0x68, 0x3C, 0x6E,
        0x66, 0xF6,
    ];
    const HASH_KEY: [u8; 4] = [0x1A, 0x1F, 0x32, 0x2C];
    const PADDING: [u8; 12] = [0xDF, 0xC1, 0xA3, 0x85, 0x67, 0x49, 0x2B, 0x0D, 0xED, 0xCF, 0xB1, 0x93];
    const VERSION: u32 = 10;

    fn transform(data: &[u8]) -> Vec<u8> {
        let n = data.len();
        data.iter()
            .enumerate()
            .map(|(i, b)| b ^ (XOR_KEY[((n + i) * 7) % 34].wrapping_mul((n - i) as u8)))
            .collect()
    }

    fn md5(d: &[u8]) -> [u8; 16] {
        Md5::digest(d).into()
    }

    fn final_hash(body: &[u8]) -> [u8; 16] {
        let t: Vec<u8> = body
            .iter()
            .enumerate()
            .map(|(i, &b)| if b.wrapping_add(HASH_KEY[i % 4]) % 2 != 0 { (i % 7) as u8 } else { b })
            .collect();
        md5(&t)
    }

    #[derive(Clone, Debug, PartialEq)]
    enum Node {
        Str { s: String, enc: bool },
        Float(f32),
        Null,
        Byte(u8),
        Short(i16),
        Bool(bool),
        Dict(Vec<(Node, Node)>),
    }

    struct Rd<'a> {
        d: &'a [u8],
        p: usize,
    }

    impl Rd<'_> {
        fn take(&mut self, n: usize) -> Option<&[u8]> {
            let s = self.d.get(self.p..self.p.checked_add(n)?)?;
            self.p += n;
            Some(s)
        }
        fn node(&mut self, depth: usize) -> Option<Node> {
            if depth > 64 {
                return None;
            }
            Some(match self.take(1)?[0] {
                1 => {
                    let end = self.p + self.d.get(self.p..)?.iter().position(|&b| b == 0)?;
                    let raw = &self.d[self.p..end];
                    self.p = end + 1;
                    let enc = !raw.is_empty()
                        && raw.len() % 2 == 0
                        && raw.len() <= 24
                        && (1..raw.len()).step_by(2).all(|i| raw[i] == PADDING[(i - 1) / 2]);
                    if enc {
                        Node::Str {
                            s: (0..raw.len()).step_by(2).map(|i| char::from(0xFEu8.wrapping_sub(raw[i]))).collect(),
                            enc: true,
                        }
                    } else {
                        Node::Str {
                            s: raw.iter().map(|&b| char::from(b)).collect(),
                            enc: false,
                        }
                    }
                }
                2 => Node::Float(f32::from_le_bytes(self.take(4)?.try_into().ok()?)),
                3 => Node::Null,
                4 => Node::Byte(self.take(1)?[0]),
                5 => Node::Short(i16::from_le_bytes(self.take(2)?.try_into().ok()?)),
                6 => Node::Bool(self.take(1)?[0] != 0),
                7 => {
                    let n = u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize;
                    let mut v = Vec::new();
                    for _ in 0..n {
                        let k = self.node(depth + 1)?;
                        let x = self.node(depth + 1)?;
                        v.push((k, x));
                    }
                    Node::Dict(v)
                }
                _ => return None,
            })
        }
    }

    fn put(n: &Node, out: &mut Vec<u8>) {
        match n {
            Node::Str { s, enc } => {
                out.push(1);
                if *enc {
                    for (i, c) in s.chars().enumerate() {
                        out.push(0xFEu8.wrapping_sub(c as u32 as u8));
                        out.push(PADDING[i % 12]);
                    }
                } else {
                    out.extend(s.chars().map(|c| c as u32 as u8));
                }
                out.push(0);
            }
            Node::Float(f) => {
                out.push(2);
                out.extend_from_slice(&f.to_le_bytes());
            }
            Node::Null => out.push(3),
            Node::Byte(b) => out.extend_from_slice(&[4, *b]),
            Node::Short(s) => {
                out.push(5);
                out.extend_from_slice(&s.to_le_bytes());
            }
            Node::Bool(b) => out.extend_from_slice(&[6, *b as u8]),
            Node::Dict(v) => {
                out.push(7);
                out.extend_from_slice(&(v.len() as u32).to_le_bytes());
                for (k, x) in v {
                    put(k, out);
                    put(x, out);
                }
            }
        }
    }

    fn key_text(n: &Node) -> String {
        match n {
            Node::Str { s, .. } => s.clone(),
            Node::Float(f) => f.to_string(),
            Node::Byte(b) => b.to_string(),
            Node::Short(s) => s.to_string(),
            Node::Bool(b) => b.to_string(),
            _ => "null".into(),
        }
    }

    fn number(text: &str) -> Value {
        serde_json::from_str(text).unwrap_or(Value::Null)
    }

    fn to_json(n: &Node) -> Option<Value> {
        Some(match n {
            Node::Str { s, enc: true } => match s.parse::<f64>() {
                Ok(f) if f.is_finite() && !s.is_empty() && s.trim() == s => number(&format!("{f}")),
                _ => Value::String(s.clone()),
            },
            Node::Str { s, .. } => Value::String(s.clone()),
            Node::Float(f) => number(&f.to_string()),
            Node::Null => Value::Null,
            Node::Byte(b) => Value::from(*b),
            Node::Short(s) => Value::from(*s),
            Node::Bool(b) => Value::Bool(*b),
            Node::Dict(v) => {
                let mut m = Map::new();
                for (k, x) in v {
                    if m.insert(key_text(k), to_json(x)?).is_some() {
                        return None;
                    }
                }
                Value::Object(m)
            }
        })
    }

    fn enc_number(f: f64) -> String {
        if f.fract() == 0.0 && f.abs() < 1e15 {
            format!("{}", f as i64)
        } else {
            format!("{f}")
        }
    }

    fn infer(v: &Value) -> Node {
        match v {
            Value::Null => Node::Null,
            Value::Bool(b) => Node::Bool(*b),
            Value::Number(n) => match n.as_i64() {
                Some(i) if i16::try_from(i).is_ok() => Node::Short(i as i16),
                _ => Node::Float(n.as_f64().unwrap_or(0.0) as f32),
            },
            Value::String(s) => Node::Str { s: s.clone(), enc: false },
            Value::Object(m) => Node::Dict(
                m.iter()
                    .map(|(k, x)| (Node::Str { s: k.clone(), enc: false }, infer(x)))
                    .collect(),
            ),
            Value::Array(a) => Node::Dict(
                a.iter()
                    .enumerate()
                    .map(|(i, x)| (Node::Str { s: i.to_string(), enc: false }, infer(x)))
                    .collect(),
            ),
        }
    }

    fn rebuild(skel: &Node, v: &Value) -> Node {
        match (skel, v) {
            (Node::Dict(old), Value::Object(m)) => Node::Dict(
                m.iter()
                    .map(|(k, x)| match old.iter().find(|(ok, _)| key_text(ok) == *k) {
                        Some((ok, ov)) => (ok.clone(), rebuild(ov, x)),
                        None => (Node::Str { s: k.clone(), enc: false }, infer(x)),
                    })
                    .collect(),
            ),
            (Node::Str { s: old, enc: true }, Value::Number(n)) => {
                let f = n.as_f64().unwrap_or(0.0);
                let same = old.parse::<f64>().is_ok_and(|o| format!("{o}") == format!("{f}"));
                Node::Str {
                    s: if same { old.clone() } else { enc_number(f) },
                    enc: true,
                }
            }
            (Node::Str { enc, .. }, Value::String(s)) => Node::Str {
                s: s.clone(),
                enc: *enc,
            },
            (Node::Float(_), Value::Number(n)) => Node::Float(n.as_f64().unwrap_or(0.0) as f32),
            (Node::Byte(_), Value::Number(n)) => Node::Byte(n.as_f64().unwrap_or(0.0).clamp(0.0, 255.0) as u8),
            (Node::Short(_), Value::Number(n)) => {
                Node::Short(n.as_f64().unwrap_or(0.0).clamp(-32768.0, 32767.0) as i16)
            }
            (Node::Bool(_), Value::Bool(b)) => Node::Bool(*b),
            (Node::Null, Value::Null) => Node::Null,
            _ => infer(v),
        }
    }

    fn blocks(p: &[u8]) -> Option<[Vec<u8>; 3]> {
        if p.len() < 4 + 3 * 20 + 32 || u32::from_le_bytes(p[..4].try_into().ok()?) != VERSION {
            return None;
        }
        let mut o = 4;
        let mut out: [Vec<u8>; 3] = Default::default();
        for b in out.iter_mut() {
            let size = u32::from_le_bytes(p.get(o..o + 4)?.try_into().ok()?) as usize;
            if size < 20 || u32::from_le_bytes(p.get(o + 4..o + 8)?.try_into().ok()?) != VERSION {
                return None;
            }
            let data = p.get(o + 8..o + 4 + size - 16)?;
            if md5(data) != p.get(o + 4 + size - 16..o + 4 + size)? {
                return None;
            }
            *b = data.to_vec();
            o += 4 + size;
        }
        (p.len() == o + 32).then_some(out)
    }

    pub fn open(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if data.len() < 128 {
            return None;
        }
        let n = data.len();
        let head: Vec<u8> = data[..4]
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ (XOR_KEY[((n + i) * 7) % 34].wrapping_mul((n - i) as u8)))
            .collect();
        if head != VERSION.to_le_bytes() {
            return None;
        }
        let plain = transform(data);
        let b = blocks(&plain)?;
        let mut rd = Rd { d: &b[1], p: 0 };
        let root = rd.node(0)?;
        if rd.p != b[1].len() || !matches!(root, Node::Dict(_)) {
            return None;
        }
        let json = serde_json::to_vec_pretty(&to_json(&root)?).ok()?;
        Some((plain, json))
    }

    pub fn pack(original: &[u8], json: &[u8]) -> Result<Vec<u8>, String> {
        let b = blocks(original).ok_or("La sauvegarde PAYDAY 2 d'origine n'est plus valide")?;
        let skel = Rd { d: &b[1], p: 0 }
            .node(0)
            .ok_or("Impossible de relire la structure PAYDAY 2")?;
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let mut game = Vec::new();
        put(&rebuild(&skel, &v), &mut game);
        let mut out = VERSION.to_le_bytes().to_vec();
        for d in [&b[0], &game, &b[2]] {
            out.extend_from_slice(&((d.len() + 20) as u32).to_le_bytes());
            out.extend_from_slice(&VERSION.to_le_bytes());
            out.extend_from_slice(d);
            out.extend_from_slice(&md5(d));
        }
        out.extend_from_slice(&[0u8; 16]);
        let h = final_hash(&out);
        out.extend_from_slice(&h);
        Ok(transform(&out))
    }
}

// ------------------------------------------------------------------ Bloodstained, WWZ, Mad Max, CrossCode
pub mod bloodstained {
    fn key(i: usize) -> u8 {
        ((0x3A + i) % 255) as u8
    }
    fn xor(d: &[u8]) -> Vec<u8> {
        d.iter().enumerate().map(|(i, b)| b ^ key(i)).collect()
    }
    pub fn open(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if data.len() < 32 || data.starts_with(b"GVAS") {
            return None;
        }
        let head: Vec<u8> = data[..4].iter().enumerate().map(|(i, b)| b ^ key(i)).collect();
        if head != b"GVAS" {
            return None;
        }
        let plain = xor(data);
        [20usize, 16, 4, 0].into_iter().find_map(|n| {
            let body = plain.get(..plain.len().checked_sub(n)?)?;
            crate::gvas::parse_gvas(body)?;
            Some((body.to_vec(), plain[plain.len() - n..].to_vec()))
        })
    }
    pub fn pack(plain: &[u8], tail: &[u8]) -> Vec<u8> {
        let mut all = plain.to_vec();
        all.extend_from_slice(tail);
        xor(&all)
    }
}

pub mod wwz {
    use flate2::{bufread::ZlibDecoder, write::ZlibEncoder, Compression};
    use std::io::{Read, Write};

    fn key(seed: u8) -> [u8; 4] {
        0x3586_37BDu32
            .wrapping_mul(0x49F4_2400)
            .wrapping_add(0x4049_0FDB)
            .wrapping_mul(u32::from(seed))
            .to_le_bytes()
    }
    fn xor4(d: &mut [u8], seed: u8) {
        let k = key(seed);
        for (b, kv) in d.iter_mut().zip(k) {
            *b ^= kv;
        }
    }
    pub fn open(data: &[u8], file_name: &str) -> Option<(u8, Vec<u8>)> {
        let seed = *file_name.as_bytes().get(3)?;
        if data.len() < 8 {
            return None;
        }
        let mut d = data.to_vec();
        xor4(&mut d, seed);
        if d[0] != 0x78 {
            return None;
        }
        let mut out = Vec::new();
        ZlibDecoder::new(&d[..]).read_to_end(&mut out).ok()?;
        (out.first() == Some(&b'{')).then_some((seed, out))
    }
    pub fn pack(seed: u8, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::new(1));
        e.write_all(plain).map_err(|err| err.to_string())?;
        let mut d = e.finish().map_err(|err| err.to_string())?;
        xor4(&mut d, seed);
        Ok(d)
    }
}

pub mod madmax {
    use serde_json::{json, Value};

    const KEY: [u8; 32] = [
        0xea, 0xd5, 0xba, 0xd5, 0xee, 0xd5, 0xab, 0xee, 0xba, 0x57, 0xab, 0xaa, 0xab, 0xba, 0xab, 0xee,
        0xba, 0x75, 0xaa, 0x57, 0xae, 0xd5, 0xab, 0xea, 0xba, 0x75, 0xae, 0x75, 0xab, 0xab, 0x5d, 0xd5,
    ];
    const MAGIC: u32 = 0x3311_6F7F;

    fn xor(d: &[u8]) -> Vec<u8> {
        d.iter().enumerate().map(|(i, b)| b ^ KEY[i % 32]).collect()
    }
    fn crc(d: &[u8]) -> u32 {
        let mut r = 0xBCEA_C598u32;
        for &b in d {
            r ^= u32::from(b);
            for _ in 0..8 {
                r = if r & 1 != 0 { (r >> 1) ^ 0xEDB8_8320 } else { r >> 1 };
            }
        }
        r ^ 0x7B7A_D18A
    }
    fn u32_at(d: &[u8], p: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
    }
    fn scrap_spots(d: &[u8]) -> Vec<usize> {
        let mut out = vec![];
        if d.len() < 48 {
            return out;
        }
        for i in 0..d.len() - 41 {
            let Some(k) = u32_at(d, i) else { break };
            if u32_at(d, i + 4) == Some(4)
                && u32_at(d, i + 8) == Some(k.wrapping_add(1))
                && u32_at(d, i + 12) == Some(k.wrapping_add(1))
                && u32_at(d, i + 16) == Some(4)
                && u32_at(d, i + 24) == Some(k.wrapping_add(2))
                && u32_at(d, i + 28) == Some(4)
                && u32_at(d, i + 36) == Some(k.wrapping_add(3))
                && u32_at(d, i + 40) == Some(1)
                && d.get(i + 44) == Some(&1)
            {
                out.push(i + 32);
            }
        }
        out
    }

    pub fn open(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if data.len() < 0x100 || data.len() % 512 != 0 {
            return None;
        }
        if u32_at(&xor(&data[..8]), 4)? != MAGIC {
            return None;
        }
        let plain = xor(data);
        let spots = scrap_spots(&plain);
        let at = *spots.first()?;
        let scrap = f32::from_le_bytes(plain.get(at..at + 4)?.try_into().ok()?);
        let shown = if scrap.fract() == 0.0 && scrap.abs() < 1e9 {
            json!(scrap as i64)
        } else {
            json!(scrap)
        };
        let json = serde_json::to_vec_pretty(&json!({ "Mad Max scrap": shown })).ok()?;
        Some((plain, json))
    }

    pub fn pack(original: &[u8], json: &[u8]) -> Result<Vec<u8>, String> {
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let scrap = v
            .get("Mad Max scrap")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .ok_or("Mad Max scrap doit être un nombre positif")? as f32;
        let spots = scrap_spots(original);
        if spots.is_empty() {
            return Err("Sauvegarde Mad Max invalide".into());
        }
        let delta = u32_at(original, 0).ok_or("Fichier trop court")? ^ crc(&original[4..]);
        let mut out = original.to_vec();
        for at in spots {
            out[at..at + 4].copy_from_slice(&scrap.to_le_bytes());
        }
        let sum = crc(&out[4..]) ^ delta;
        out[0..4].copy_from_slice(&sum.to_le_bytes());
        Ok(xor(&out))
    }
}

pub mod crosscode {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use md5::{Digest, Md5};
    use serde_json::{Map, Value};

    const PREFIX: &str = "[-!_0_!-]";
    const PASS: &[u8] = b":_.NaN0";

    fn key_iv(salt: &[u8]) -> ([u8; 32], [u8; 16]) {
        let mut out = Vec::with_capacity(48);
        let mut prev: Vec<u8> = Vec::new();
        while out.len() < 48 {
            let mut h = Md5::new();
            h.update(&prev);
            h.update(PASS);
            h.update(salt);
            prev = h.finalize().to_vec();
            out.extend_from_slice(&prev);
        }
        (out[..32].try_into().unwrap_or([0; 32]), out[32..48].try_into().unwrap_or([0; 16]))
    }

    fn decrypt(s: &str) -> Option<([u8; 8], Vec<u8>)> {
        let raw = STANDARD.decode(s.strip_prefix(PREFIX)?).ok()?;
        if raw.len() < 32 || !raw.starts_with(b"Salted__") || (raw.len() - 16) % 16 != 0 {
            return None;
        }
        let salt: [u8; 8] = raw[8..16].try_into().ok()?;
        let (key, iv) = key_iv(&salt);
        let plain = cbc::Decryptor::<aes::Aes256>::new(&key.into(), &iv.into())
            .decrypt_padded_vec_mut::<Pkcs7>(&raw[16..])
            .ok()?;
        Some((salt, plain))
    }

    fn encrypt(salt: &[u8; 8], plain: &[u8]) -> String {
        let (key, iv) = key_iv(salt);
        let body = cbc::Encryptor::<aes::Aes256>::new(&key.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(plain);
        let mut raw = b"Salted__".to_vec();
        raw.extend_from_slice(salt);
        raw.extend_from_slice(&body);
        format!("{PREFIX}{}", STANDARD.encode(raw))
    }

    fn open_value(v: &mut Value) -> usize {
        match v {
            Value::String(s) if s.starts_with(PREFIX) => {
                match decrypt(s).and_then(|(_, p)| serde_json::from_slice::<Value>(&p).ok()) {
                    Some(j) => {
                        *v = j;
                        1
                    }
                    None => 0,
                }
            }
            Value::Array(a) => a.iter_mut().map(open_value).sum(),
            Value::Object(m) => m.values_mut().map(open_value).sum(),
            _ => 0,
        }
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        let head = &data[..data.len().min(64)];
        if !data.starts_with(b"{") || !head.windows(PREFIX.len()).any(|w| w == PREFIX.as_bytes()) {
            return None;
        }
        let mut v: Value = serde_json::from_slice(data).ok()?;
        if !v.is_object() || open_value(&mut v) == 0 {
            return None;
        }
        serde_json::to_vec(&v).ok()
    }

    fn close_value(orig: &Value, new: &Value) -> Result<Value, String> {
        Ok(match (orig, new) {
            (Value::String(s), Value::String(n)) if s.starts_with(PREFIX) && s == n => orig.clone(),
            (Value::String(s), _) if s.starts_with(PREFIX) => {
                let (salt, plain) = decrypt(s).ok_or("Impossible de relire un slot CrossCode")?;
                let before: Value = serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
                if &before == new {
                    orig.clone()
                } else {
                    Value::String(encrypt(&salt, &serde_json::to_vec(new).map_err(|e| e.to_string())?))
                }
            }
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => Value::Array(
                a.iter()
                    .zip(b)
                    .map(|(x, y)| close_value(x, y))
                    .collect::<Result<_, _>>()?,
            ),
            (Value::Object(a), Value::Object(b)) => {
                let mut m = Map::new();
                for (k, y) in b {
                    m.insert(
                        k.clone(),
                        match a.get(k) {
                            Some(x) => close_value(x, y)?,
                            None => y.clone(),
                        },
                    );
                }
                Value::Object(m)
            }
            _ => new.clone(),
        })
    }

    pub fn pack(data: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
        if open(original).as_deref() == Some(data) {
            return Ok(original.to_vec());
        }
        let orig: Value = serde_json::from_slice(original).map_err(|e| e.to_string())?;
        let new: Value = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        serde_json::to_vec(&close_value(&orig, &new)?).map_err(|e| e.to_string())
    }
}

// ------------------------------------------------------------------ Indie wrappers divers
pub mod geometrydash {
    use base64::engine::{general_purpose::GeneralPurposeConfig, DecodePaddingMode, GeneralPurpose};
    use base64::{alphabet, Engine};
    use std::io::{Read, Write};

    const B64: GeneralPurpose = GeneralPurpose::new(
        &alphabet::URL_SAFE,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );

    fn is_b64(b: u8) -> bool {
        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=')
    }

    pub fn looks(text: &str) -> bool {
        let mut end = text.len().min(400);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let head = &text[..end];
        head.contains("<plist") && head.contains("gjver") && (head.contains("<k>") || head.contains("<key>"))
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        if !data.starts_with(b"C?xB") || data.len() < 32 {
            return None;
        }
        let text: Vec<u8> = data.iter().map(|b| b ^ 11).collect();
        let end = text.iter().rposition(|&b| is_b64(b))? + 1;
        let body = &text[..end];
        if !body.iter().all(|&b| is_b64(b)) {
            return None;
        }
        let packed = B64.decode(body).ok()?;
        let mut plain = Vec::new();
        flate2::read::GzDecoder::new(packed.as_slice()).read_to_end(&mut plain).ok()?;
        let head = &plain[..plain.len().min(200)];
        (head.windows(6).any(|w| w == b"<plist") && looks(std::str::from_utf8(&plain).ok()?)).then_some(plain)
    }

    pub fn pack(plain: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
        if open(original).as_deref() == Some(plain) {
            return Ok(original.to_vec());
        }
        let packed_orig = {
            let text: Vec<u8> = original.iter().map(|b| b ^ 11).collect();
            let end = text.iter().rposition(|&b| is_b64(b)).map_or(0, |e| e + 1);
            (B64.decode(&text[..end]).unwrap_or_default(), original[end..].to_vec())
        };
        let os = packed_orig.0.first().copied().filter(|_| false).unwrap_or_else(|| packed_orig.0.get(9).copied().unwrap_or(0x0a));
        let mut gz = flate2::GzBuilder::new()
            .operating_system(os)
            .write(Vec::new(), flate2::Compression::default());
        gz.write_all(plain).map_err(|e| e.to_string())?;
        let packed = gz.finish().map_err(|e| e.to_string())?;
        let mut out: Vec<u8> = base64::engine::general_purpose::URL_SAFE
            .encode(packed)
            .into_bytes()
            .into_iter()
            .map(|b| b ^ 11)
            .collect();
        out.extend_from_slice(&packed_orig.1);
        Ok(out)
    }
}

pub mod dontstarve {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::io::{Read, Write};

    const MAGIC: &[u8] = b"KLEI     1D";

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        let body = data.strip_prefix(MAGIC)?;
        let raw = STANDARD
            .decode(body.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect::<Vec<u8>>())
            .ok()?;
        let packed = raw.get(16..)?;
        let mut text = Vec::new();
        flate2::read::ZlibDecoder::new(packed).read_to_end(&mut text).ok()?;
        Some(text)
    }

    pub fn pack(text: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        let _ = z.write_all(text);
        let packed = z.finish().unwrap_or_default();
        let mut raw = Vec::with_capacity(16 + packed.len());
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&16u32.to_le_bytes());
        raw.extend_from_slice(&(text.len() as u32).to_le_bytes());
        raw.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        raw.extend_from_slice(&packed);
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(STANDARD.encode(&raw).as_bytes());
        out
    }
}

pub mod hld {
    use base64::{engine::general_purpose::STANDARD, Engine};

    pub fn open(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if data.iter().take(16).any(|b| !b.is_ascii_hexdigit()) || data.len() < 16 {
            return None;
        }
        let text = std::str::from_utf8(data).ok()?;
        let at = text.bytes().position(|b| !b.is_ascii_hexdigit())?.checked_sub(1)?;
        if !text[at..].starts_with("ey") {
            return None;
        }
        let (head, body) = text.split_at(at);
        if head.len() < 16 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let body = body.trim_end_matches(['\r', '\n']);
        let mut json = STANDARD.decode(body).ok()?;
        if json.pop() != Some(0) || !json.starts_with(b"{") {
            return None;
        }
        Some((head.as_bytes().to_vec(), json))
    }

    pub fn pack(head: &[u8], original: &[u8], json: &[u8]) -> Vec<u8> {
        let same = |a: &[u8], b: &[u8]| {
            matches!(
                (
                    serde_json::from_slice::<serde_json::Value>(a),
                    serde_json::from_slice::<serde_json::Value>(b)
                ),
                (Ok(x), Ok(y)) if x == y
            )
        };
        let mut body = if same(original, json) {
            original.to_vec()
        } else {
            json.to_vec()
        };
        body.push(0);
        let mut out = head.to_vec();
        out.extend_from_slice(STANDARD.encode(&body).as_bytes());
        out
    }
}

pub mod potion {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde_json::Value;

    const KEY: &[u8; 16] = b"a^19uh%47x71e%sd";

    fn xor(d: &[u8]) -> Vec<u8> {
        d.iter().enumerate().map(|(i, b)| b ^ KEY[i % 16]).collect()
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        let text = std::str::from_utf8(data).ok()?;
        let base64 = |l: &str| l.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
        if !text.lines().map(str::trim).filter(|l| !l.is_empty()).all(base64) {
            return None;
        }
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.len() < 2 {
            return None;
        }
        let mut out = b"[".to_vec();
        for (i, l) in lines.iter().enumerate() {
            let plain = xor(&STANDARD.decode(l).ok()?);
            if plain.first() != Some(&b'{') {
                return None;
            }
            serde_json::from_slice::<Value>(&plain).ok()?;
            if i > 0 {
                out.push(b',');
            }
            out.extend_from_slice(&plain);
        }
        out.push(b']');
        Some(out)
    }

    pub fn pack(data: &[u8]) -> Result<Vec<u8>, String> {
        let parts: Vec<Value> = serde_json::from_slice(data).map_err(|e| format!("Potion Craft JSON : {e}"))?;
        let lines: Vec<String> = parts
            .iter()
            .map(|p| {
                serde_json::to_string(p)
                    .map(|s| STANDARD.encode(xor(s.as_bytes())))
                    .map_err(|e| e.to_string())
            })
            .collect::<Result<_, _>>()?;
        Ok(lines.join("\n").into_bytes())
    }
}

pub mod bugfables {
    use serde_json::{json, Map, Value};

    const KEY: u32 = 543;
    const GAME: &str = "Bug Fables";
    const GLOBAL: [(&str, usize); 13] = [
        ("Rank", 0),
        ("Experience", 1),
        ("Experience needed", 2),
        ("Max TP", 3),
        ("TP", 4),
        ("Berries", 5),
        ("MP", 8),
        ("Max MP", 9),
        ("Inventory slots", 10),
        ("Storage slots", 11),
        ("Play time (hours)", 12),
        ("Play time (minutes)", 13),
        ("Play time (seconds)", 14),
    ];
    const MEMBER: [(&str, usize); 7] = [
        ("HP", 1),
        ("Max HP", 2),
        ("Base HP", 3),
        ("Attack", 4),
        ("Base attack", 5),
        ("Defense", 6),
        ("Base defense", 7),
    ];
    const NAMES: [&str; 3] = ["Vi", "Kabbu", "Leif"];

    fn xor(text: &str) -> Option<String> {
        text.chars().map(|c| char::from_u32(c as u32 ^ KEY)).collect()
    }
    fn int(t: &str) -> Option<i64> {
        t.trim().parse().ok()
    }

    pub fn open(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let first = std::str::from_utf8(data.get(..2)?).ok()?.chars().next()? as u32 ^ KEY;
        if !(first == 0x2D || (0x30..=0x39).contains(&first)) {
            return None;
        }
        let plain = xor(std::str::from_utf8(data).ok()?)?;
        let lines: Vec<&str> = plain.split('\n').collect();
        if lines.len() < 18 || lines[0].split(',').count() != 10 {
            return None;
        }
        let global: Vec<&str> = lines[2].split(',').collect();
        if global.len() != 16 || global.iter().any(|t| int(t).is_none()) {
            return None;
        }
        let mut g = Map::new();
        for (k, i) in GLOBAL {
            g.insert(k.into(), json!(int(global[i])?));
        }
        let mut party = vec![];
        for m in lines[1].split('@') {
            let f: Vec<&str> = m.split(',').collect();
            if f.len() != 8 || f.iter().any(|t| int(t).is_none()) {
                return None;
            }
            let id = int(f[0])?;
            let name = usize::try_from(id)
                .ok()
                .and_then(|i| NAMES.get(i))
                .map(|n| n.to_string())
                .unwrap_or_else(|| format!("Member {id}"));
            let mut o = Map::new();
            o.insert("Member".into(), json!(name));
            for (k, i) in MEMBER {
                o.insert(k.into(), json!(int(f[i])?));
            }
            party.push(Value::Object(o));
        }
        let js = serde_json::to_vec_pretty(&json!({ GAME: Value::Object(g), "Party": party })).ok()?;
        Some((plain.into_bytes(), js))
    }

    fn patch(tok: &mut String, new: Option<&Value>) {
        if let Some(n) = new.and_then(Value::as_i64) {
            if int(tok) != Some(n) {
                *tok = n.clamp(i64::from(i32::MIN), i64::from(i32::MAX)).to_string();
            }
        }
    }

    pub fn pack(plain: &[u8], json: &[u8]) -> Result<Vec<u8>, String> {
        let text = std::str::from_utf8(plain).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        if lines.len() < 3 {
            return Err("Pas une sauvegarde Bug Fables".into());
        }
        if let Some(g) = v.get(GAME) {
            let mut f: Vec<String> = lines[2].split(',').map(str::to_string).collect();
            for (k, i) in GLOBAL {
                if let Some(t) = f.get_mut(i) {
                    patch(t, g.get(k));
                }
            }
            lines[2] = f.join(",");
        }
        if let Some(p) = v.get("Party").and_then(Value::as_array) {
            let mut ms: Vec<String> = lines[1].split('@').map(str::to_string).collect();
            for (m, o) in ms.iter_mut().zip(p) {
                let mut f: Vec<String> = m.split(',').map(str::to_string).collect();
                for (k, i) in MEMBER {
                    if let Some(t) = f.get_mut(i) {
                        patch(t, o.get(k));
                    }
                }
                *m = f.join(",");
            }
            lines[1] = ms.join("@");
        }
        let out = xor(&lines.join("\n")).ok_or("Caractère non ré-encodable pour Bug Fables")?;
        Ok(out.into_bytes())
    }
}

pub mod deadisland {
    use serde_json::{json, Value};

    struct Spots {
        level: usize,
        max_health: usize,
        health: usize,
        money: usize,
    }
    fn u32_at(d: &[u8], p: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
    }
    fn wstr(d: &[u8], p: &mut usize) -> Option<()> {
        let n = u16::from_le_bytes(d.get(*p..*p + 2)?.try_into().ok()?) as usize;
        d.get(*p + 2..*p + 2 + n)?;
        *p += 2 + n;
        Some(())
    }
    fn spots(d: &[u8]) -> Option<Spots> {
        if d.len() < 0x40 || u32_at(d, 0)? != u32::MAX || u32_at(d, 4)? != 0 || u32_at(d, 8)? != 5 {
            return None;
        }
        let mut p = 0x30;
        for _ in 0..3 {
            wstr(d, &mut p)?;
        }
        p += 4;
        wstr(d, &mut p)?;
        p += 12;
        wstr(d, &mut p)?;
        p += 8;
        u32_at(d, p)?;
        let level = u32_at(d, 0x14)?;
        if !(1..=200).contains(&level) {
            return None;
        }
        Some(Spots {
            level: 0x14,
            max_health: 0x18,
            health: 0x1C,
            money: p,
        })
    }
    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        let s = spots(data)?;
        let v = json!({
            "Level": u32_at(data, s.level)?,
            "Maximum health": u32_at(data, s.max_health)?,
            "Health": u32_at(data, s.health)?,
            "Money": u32_at(data, s.money)?,
        });
        serde_json::to_vec_pretty(&v).ok()
    }
    pub fn pack(original: &[u8], json: &[u8]) -> Result<Vec<u8>, String> {
        let s = spots(original).ok_or("Sauvegarde Dead Island invalide")?;
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let mut out = original.to_vec();
        for (key, at) in [
            ("Level", s.level),
            ("Maximum health", s.max_health),
            ("Health", s.health),
            ("Money", s.money),
        ] {
            let n = v
                .get(key)
                .and_then(Value::as_u64)
                .filter(|n| *n <= u32::MAX as u64)
                .ok_or_else(|| format!("{key} doit être un entier positif"))?;
            out[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
        }
        Ok(out)
    }
}

pub mod hotlinemiami {
    use serde_json::{json, Map, Value};

    const MASKS: [&str; 26] = [
        "Richard", "Rasmus", "Tony", "Aubrey", "Don Juan", "Graham", "Dennis", "George", "Ted", "Rufus", "Rami",
        "Willem", "Peter", "Zack", "Oscar", "Rick", "Brandon", "Charlie", "Louie", "Phil", "Nigel", "Earl", "Jones",
        "Carl", "Jake", "Richter",
    ];
    const LEVELS: [&str; 20] = [
        "The Metro", "No Talk", "Overdose", "Decadence", "Tension", "Full House", "Clean Hit", "Neighbors", "Push It",
        "Crackdown", "Hot & Heavy", "Deadline", "Trauma", "Assault", "Vengeance", "Showdown", "Safehouse", "Fun & Games",
        "Prank Call", "Resolution",
    ];
    const WEAPONS: [&str; 16] = [
        "Katana", "Glass Bottle", "Magnum", "Machete", "Beer Can", "Skorpion", "Hammer", "Brick", "Uzi", "Sledgehammer",
        "Ninja Star", "Dart", "MP5", "Fireaxe", "Scissors", "Silenced Pistol",
    ];
    const LETTERS: &str = "IWASBORNINTHEUSA";
    const SAVES: &[u8] = b"saves.dat";
    const END: u32 = 0xDEAD_BEEF;

    fn locate(data: &[u8]) -> Option<(usize, usize, usize)> {
        if data.first() != Some(&1) {
            return None;
        }
        let mut p = 1;
        let mut found = None;
        for _ in 0..64 {
            let n = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?);
            if n == END {
                return found;
            }
            let n = n as usize;
            if n == 0 || n > 64 {
                return None;
            }
            let name = data.get(p + 4..p + 4 + n)?;
            if !name.iter().all(|c| c.is_ascii_graphic()) {
                return None;
            }
            let size_at = p + 4 + n;
            let m = u32::from_le_bytes(data.get(size_at..size_at + 4)?.try_into().ok()?) as usize;
            data.get(size_at + 4..size_at + 4 + m)?;
            if name == SAVES {
                found = Some((size_at, size_at + 4, m));
            }
            p = size_at + 4 + m;
        }
        None
    }

    fn locate_end(data: &[u8]) -> Option<usize> {
        let mut p = 1;
        for _ in 0..64 {
            let n = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?);
            if n == END {
                return Some(p + 4);
            }
            p += 4 + n as usize;
            let m = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?) as usize;
            p += 4 + m;
        }
        None
    }

    fn flags(line: &str, names: &[&str]) -> Value {
        let b = line.as_bytes();
        let mut o = Map::new();
        for (i, n) in names.iter().enumerate() {
            o.insert(n.to_string(), json!({ "Unlocked": b.get(i) == Some(&b'1') }));
        }
        Value::Object(o)
    }
    fn level_name(i: usize) -> String {
        LEVELS.get(i).map_or_else(|| format!("Level {}", i + 1), |n| n.to_string())
    }
    fn letters() -> Vec<String> {
        LETTERS.chars().enumerate().map(|(i, c)| format!("{} ({c})", i + 1)).collect()
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        let (_, at, n) = locate(data)?;
        let text = std::str::from_utf8(&data[at..at + n]).ok()?;
        let lines: Vec<&str> = text.split('\n').collect();
        if lines.len() < 50 || lines[0].len() < 20 || !lines[0].bytes().all(|c| c == b'0' || c == b'1') {
            return None;
        }
        let score = lines[4].trim().parse::<f64>().ok()?;
        let mut ranks = Map::new();
        for i in 0..22 {
            let r: i64 = lines[5 + i].trim().parse().ok()?;
            let s: i64 = lines[27 + i].trim().parse().ok()?;
            ranks.insert(level_name(i), json!({ "Rank": r, "High score": s }));
        }
        let names = letters();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let v = json!({
            "Hotline Miami": { "Overall score": score.round() as i64, "Puzzle solved": lines[49].trim() == "1" },
            "Masks": flags(lines[0], &MASKS),
            "Levels": flags(lines[1], &LEVELS),
            "Weapons": flags(lines[2], &WEAPONS),
            "Puzzle letters": flags(lines[3], &names),
            "Level ranks": Value::Object(ranks),
        });
        serde_json::to_vec_pretty(&v).ok()
    }

    fn set_flags(line: &mut String, names: &[&str], o: Option<&Value>) {
        let Some(o) = o else { return };
        let mut b = line.clone().into_bytes();
        for (i, n) in names.iter().enumerate() {
            if let (Some(c), Some(u)) = (
                b.get_mut(i),
                o.get(*n).and_then(|e| e.get("Unlocked")).and_then(Value::as_bool),
            ) {
                *c = if u { b'1' } else { b'0' };
            }
        }
        *line = String::from_utf8(b).unwrap_or_else(|_| line.clone());
    }

    fn set_int(tok: &mut String, v: Option<&Value>) {
        if let Some(n) = v.and_then(Value::as_i64) {
            if tok.trim().parse::<i64>().ok() != Some(n) {
                *tok = n.max(0).to_string();
            }
        }
    }

    pub fn pack(original: &[u8], json: &[u8]) -> Result<Vec<u8>, String> {
        let (size_at, at, n) = locate(original).ok_or("Pas une sauvegarde Hotline Miami")?;
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let text = std::str::from_utf8(&original[at..at + n]).map_err(|e| e.to_string())?;
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        if lines.len() < 50 {
            return Err("saves.dat Hotline Miami trop court".into());
        }
        set_flags(&mut lines[0], &MASKS, v.get("Masks"));
        set_flags(&mut lines[1], &LEVELS, v.get("Levels"));
        set_flags(&mut lines[2], &WEAPONS, v.get("Weapons"));
        let names = letters();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        set_flags(&mut lines[3], &names, v.get("Puzzle letters"));
        if let Some(h) = v.get("Hotline Miami") {
            if let Some(s) = h.get("Overall score").and_then(Value::as_i64) {
                let old = lines[4].trim().parse::<f64>().unwrap_or(-1.0).round() as i64;
                if old != s {
                    lines[4] = s.max(0).to_string();
                }
            }
            if let Some(p) = h.get("Puzzle solved").and_then(Value::as_bool) {
                if (lines[49].trim() == "1") != p {
                    lines[49] = if p { "1".into() } else { "0".into() };
                }
            }
        }
        if let Some(r) = v.get("Level ranks") {
            for i in 0..22 {
                let Some(e) = r.get(level_name(i)) else { continue };
                set_int(&mut lines[5 + i], e.get("Rank"));
                set_int(&mut lines[27 + i], e.get("High score"));
            }
        }
        let new = lines.join("\n").into_bytes();
        let mut out = original[..size_at].to_vec();
        out.extend_from_slice(&(new.len() as u32).to_le_bytes());
        out.extend_from_slice(&new);
        out.extend_from_slice(&original[at + n..]);
        let keep = locate_end(&out).ok_or("Marqueur de fin manquant")?.max(original.len());
        out.truncate(keep);
        out.resize(keep, 0);
        Ok(out)
    }
}

pub mod splitfiction {
    use serde_json::{Map, Value};

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Layout {
        pub nl: String,
        pub tail: String,
        pub capital: Vec<String>,
    }

    fn plain_number(s: &str) -> bool {
        let bare = s.strip_prefix('-').unwrap_or(s);
        let (int, frac) = bare.split_once('.').map_or((bare, None), |(a, b)| (a, Some(b)));
        let digits = |t: &str| !t.is_empty() && t.len() < 19 && t.bytes().all(|b| b.is_ascii_digit());
        digits(int) && (int == "0" || !int.starts_with('0')) && frac.map_or(true, digits)
    }

    fn render(map: &Map<String, Value>, l: &Layout) -> Option<String> {
        if map.is_empty() {
            return None;
        }
        let mut parts = Vec::with_capacity(map.len());
        for (k, v) in map {
            let text = match v {
                Value::Bool(b) => {
                    let word = match (*b, l.capital.iter().any(|c| c == k)) {
                        (true, false) => "true",
                        (false, false) => "false",
                        (true, true) => "True",
                        (false, true) => "False",
                    };
                    format!("\"{word}\"")
                }
                Value::Number(n) => format!("\"{n}\""),
                Value::String(s) => serde_json::to_string(s).ok()?,
                _ => return None,
            };
            parts.push(format!("\t{}: {}", serde_json::to_string(k).ok()?, text));
        }
        Some(format!(
            "{{{nl}{}{nl}}}{}",
            parts.join(&format!(",{}", l.nl)),
            l.tail,
            nl = l.nl
        ))
    }

    pub fn open(data: &[u8]) -> Option<(Vec<u8>, Layout)> {
        let text = std::str::from_utf8(data).ok()?;
        if !text.starts_with('{') || data.len() > (1 << 20) {
            return None;
        }
        let raw: Map<String, Value> = serde_json::from_str(text).ok()?;
        if !raw.contains_key("EULA_Accepted")
            || !raw.contains_key("FurthestUnlockedChapter")
            || !raw.values().all(Value::is_string)
        {
            return None;
        }
        let end = text.rfind('}')?;
        let layout = Layout {
            nl: if text.contains("\r\n") { "\r\n" } else { "\n" }.into(),
            tail: text[end + 1..].to_string(),
            capital: vec![],
        };
        let mut capital = vec![];
        let mut typed = Map::new();
        for (k, v) in &raw {
            let s = v.as_str()?;
            let t = match s {
                "true" | "True" => {
                    if s == "True" {
                        capital.push(k.clone());
                    }
                    Value::Bool(true)
                }
                "false" | "False" => {
                    if s == "False" {
                        capital.push(k.clone());
                    }
                    Value::Bool(false)
                }
                _ if plain_number(s) => serde_json::from_str::<Value>(s).ok().filter(Value::is_number)?,
                _ => v.clone(),
            };
            typed.insert(k.clone(), t);
        }
        let layout = Layout { capital, ..layout };
        if render(&typed, &layout)?.as_bytes() != data {
            return None;
        }
        Some((serde_json::to_vec_pretty(&Value::Object(typed)).ok()?, layout))
    }

    pub fn pack(json: &[u8], layout: &Layout) -> Result<Vec<u8>, String> {
        let Value::Object(map) = serde_json::from_slice::<Value>(json).map_err(|e| e.to_string())? else {
            return Err("La sauvegarde Split Fiction doit rester un objet JSON".into());
        };
        render(&map, layout)
            .map(String::into_bytes)
            .ok_or_else(|| "Valeurs non supportées pour Split Fiction".into())
    }
}

pub mod torchlight {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Wrap {
        pub head: Vec<u8>,
        pub tail: Vec<u8>,
    }

    const NAME: &[u8] = b"\x0b\0\0\0JsonString\0\x0c\0\0\0StrProperty\0";

    pub fn unpack(d: &[u8]) -> Option<(Wrap, Vec<u8>)> {
        if d.len() < 64 || !d.starts_with(b"GVAS") {
            return None;
        }
        let at = d.windows(NAME.len()).position(|w| w == NAME)?;
        let size_at = at + NAME.len();
        let size = i64::from_le_bytes(d.get(size_at..size_at + 8)?.try_into().ok()?);
        let len_at = size_at + 9;
        let len = i32::from_le_bytes(d.get(len_at..len_at + 4)?.try_into().ok()?);
        if len < 3 || size != len as i64 + 4 {
            return None;
        }
        let start = len_at + 4;
        let end = start + len as usize - 1;
        if *d.get(end)? != 0 {
            return None;
        }
        let text = &d[start..end];
        let first = text.iter().find(|b| !b.is_ascii_whitespace())?;
        if (*first != b'{' && *first != b'[') || std::str::from_utf8(text).is_err() {
            return None;
        }
        Some((
            Wrap {
                head: d[..start].to_vec(),
                tail: d[end + 1..].to_vec(),
            },
            text.to_vec(),
        ))
    }

    pub fn pack(w: &Wrap, text: &[u8]) -> Result<Vec<u8>, String> {
        let len = text.len() as i32 + 1;
        let mut out = w.head.clone();
        let n = out.len();
        let size_at = n.checked_sub(13).ok_or("En-tête Torchlight III invalide")?;
        out[size_at..size_at + 8].copy_from_slice(&(len as i64 + 4).to_le_bytes());
        out[n - 4..].copy_from_slice(&len.to_le_bytes());
        out.extend_from_slice(text);
        out.push(0);
        out.extend_from_slice(&w.tail);
        Ok(out)
    }
}

pub mod chronicon {
    use crate::decoders::common::find_bytes;

    const LEN_MIN: usize = 232;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Wrap {
        pub pre: Vec<u8>,
        pub post: Vec<u8>,
        pub lower: bool,
    }

    fn from_hex(h: &[u8]) -> Option<Vec<u8>> {
        if h.len() % 2 != 0 {
            return None;
        }
        h.chunks(2)
            .map(|p| Some((char::from(p[0]).to_digit(16)? * 16 + char::from(p[1]).to_digit(16)?) as u8))
            .collect()
    }

    fn looks(d: &[u8]) -> bool {
        if d.len() < LEN_MIN || u32::from_le_bytes([d[0], d[1], d[2], d[3]]) != 302 {
            return false;
        }
        let level = f64::from_le_bytes([d[24], d[25], d[26], d[27], d[28], d[29], d[30], d[31]]);
        level.fract() == 0.0 && (1.0..=300.0).contains(&level)
    }

    fn find(d: &[u8]) -> Option<(usize, usize)> {
        if d.starts_with(b"timestamp") {
            let a = d.iter().position(|b| *b == b'\n')? + 1;
            let mut e = a + d[a..].iter().position(|b| *b == b'\n').unwrap_or(d.len() - a);
            if e > a && d[e - 1] == b'\r' {
                e -= 1;
            }
            return Some((a, e));
        }
        let first = d.iter().find(|b| !b.is_ascii_whitespace())?;
        if *first != b'{' {
            return None;
        }
        let key = b"\"c\"";
        let mut from = 0;
        while let Some(p) = find_bytes(&d[from..], key) {
            let mut i = from + p + key.len();
            while d.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
                i += 1;
            }
            if d.get(i) == Some(&b':') {
                i += 1;
                while d.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
                    i += 1;
                }
                if d.get(i) == Some(&b'"') {
                    let s = i + 1;
                    let e = s + d[s..].iter().position(|b| *b == b'"')?;
                    return Some((s, e));
                }
            }
            from += p + key.len();
        }
        None
    }

    pub fn unpack(d: &[u8]) -> Option<(Wrap, Vec<u8>)> {
        let (s, e) = find(d)?;
        let plain = from_hex(&d[s..e])?;
        if !looks(&plain) {
            return None;
        }
        let lower = d[s..e].iter().any(|b| b.is_ascii_lowercase());
        Some((
            Wrap {
                pre: d[..s].to_vec(),
                post: d[e..].to_vec(),
                lower,
            },
            plain,
        ))
    }

    pub fn pack(w: &Wrap, plain: &[u8]) -> Vec<u8> {
        let mut out = w.pre.clone();
        for b in plain {
            let h = if w.lower { format!("{b:02x}") } else { format!("{b:02X}") };
            out.extend_from_slice(h.as_bytes());
        }
        out.extend_from_slice(&w.post);
        out
    }
}

// ------------------------------------------------------------------ Ubisoft Anvil (AC Brotherhood..Odyssey)
pub mod anvil {
    use crate::decoders::common::adler0;

    const MAGIC: [u8; 4] = [0xAC, 0xDB, 0xFE, 0x00];
    const SIG: [u8; 8] = [0x33, 0xAA, 0xFB, 0x57, 0x99, 0xFA, 0x04, 0x10];
    const VERSIONS: [u32; 7] = [0x16, 0x21, 0x23, 0x24, 0x2A, 0x2C, 0x31];

    fn lzo2a_decode(src: &[u8], want: usize) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(want);
        let (mut ip, mut bits, mut k) = (0usize, 0u32, 0u32);
        macro_rules! need {
            ($j:expr) => {
                while k < $j {
                    bits |= (*src.get(ip)? as u32) << k;
                    ip += 1;
                    k += 8;
                }
            };
        }
        macro_rules! take {
            ($j:expr) => {{
                let v = bits & ((1 << $j) - 1);
                bits >>= $j;
                k -= $j;
                v
            }};
        }
        loop {
            if out.len() > want {
                return None;
            }
            need!(1);
            if take!(1) == 0 {
                out.push(*src.get(ip)?);
                ip += 1;
                continue;
            }
            need!(1);
            if take!(1) == 0 {
                need!(2);
                let len = 2 + take!(2) as usize;
                let dist = 1 + *src.get(ip)? as usize;
                ip += 1;
                let from = out.len().checked_sub(dist)?;
                for i in 0..len {
                    out.push(out[from + i]);
                }
                continue;
            }
            let t = *src.get(ip)? as usize;
            let u = *src.get(ip + 1)? as usize;
            ip += 2;
            let dist = (t & 31) | (u << 5);
            let mut len = t >> 5;
            if len == 0 {
                len = 9;
                while *src.get(ip)? == 0 {
                    len += 255;
                    ip += 1;
                }
                len += src[ip] as usize;
                ip += 1;
            } else {
                if dist == 0 {
                    break;
                }
                len += 2;
            }
            let from = out.len().checked_sub(dist).filter(|_| dist > 0)?;
            for i in 0..len {
                out.push(out[from + i]);
            }
        }
        (out.len() == want).then_some(out)
    }

    fn lzo2a_encode(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() / 2 + 16);
        let (mut flag, mut used) = (0usize, 8u32);
        let mut bit = |out: &mut Vec<u8>, b: u8| {
            if used == 8 {
                flag = out.len();
                out.push(0);
                used = 0;
            }
            out[flag] |= b << used;
            used += 1;
        };
        const SLOTS: usize = 4;
        let mut table = vec![[usize::MAX; SLOTS]; 1 << 14];
        let hash = |i: usize| {
            ((u32::from_le_bytes([data[i], data[i + 1], data[i + 2], 0]).wrapping_mul(2_654_435_761)) >> 18) as usize
        };
        let mut i = 0;
        while i < data.len() {
            let (mut best_len, mut best_dist) = (0usize, 0usize);
            if i + 3 <= data.len() {
                let h = hash(i);
                for &c in &table[h] {
                    if c == usize::MAX || i - c > 8191 {
                        continue;
                    }
                    let max = (data.len() - i).min(4096);
                    let mut l = 0;
                    while l < max && data[c + l] == data[i + l] {
                        l += 1;
                    }
                    if l > best_len {
                        best_len = l;
                        best_dist = i - c;
                    }
                }
                let row = &mut table[h];
                row.rotate_right(1);
                row[0] = i;
            }
            if best_len >= 3 {
                bit(&mut out, 1);
                bit(&mut out, 1);
                if best_len <= 9 {
                    out.push((((best_len - 2) << 5) | (best_dist & 31)) as u8);
                    out.push((best_dist >> 5) as u8);
                } else {
                    out.push((best_dist & 31) as u8);
                    out.push((best_dist >> 5) as u8);
                    let mut rem = best_len - 9;
                    while rem > 255 {
                        out.push(0);
                        rem -= 255;
                    }
                    out.push(rem as u8);
                }
                for j in i + 1..(i + best_len).min(data.len().saturating_sub(2)) {
                    let row = &mut table[hash(j)];
                    row.rotate_right(1);
                    row[0] = j;
                }
                i += best_len;
            } else {
                bit(&mut out, 0);
                out.push(data[i]);
                i += 1;
            }
        }
        bit(&mut out, 1);
        bit(&mut out, 1);
        out.extend_from_slice(&[0x20, 0x00]);
        out
    }

    fn unpack_lzo(ctype: u8, comp: &[u8], us: usize) -> Option<Vec<u8>> {
        if comp.len() == us {
            return Some(comp.to_vec());
        }
        match ctype {
            0 | 1 => std::panic::catch_unwind(|| lzokay_native::decompress_all(comp, Some(us)))
                .ok()?
                .ok()
                .filter(|v| v.len() == us),
            2 => lzo2a_decode(comp, us),
            _ => None,
        }
    }

    fn pack_lzo(ctype: u8, data: &[u8]) -> Result<Vec<u8>, String> {
        let out = match ctype {
            0 | 1 => lzokay_native::compress(data).map_err(|e| format!("LZO: {e:?}"))?,
            _ => lzo2a_encode(data),
        };
        if out.len() == data.len() || unpack_lzo(ctype, &out, data.len()).as_deref() != Some(data) {
            return Err("Impossible de recompresser un bloc Anvil LZO".into());
        }
        Ok(out)
    }

    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn body_offset(d: &[u8]) -> Option<usize> {
        if d.starts_with(b"CDX\0") {
            return Some(0x110);
        }
        let first = u32_at(d, 0)?;
        if matches!(first, 0x224 | 0x204 | 0x24) && u32_at(d, 4)? == 0 {
            return Some(first as usize + 4);
        }
        if d.len() > 0x220 && d[..0x208].iter().all(|&b| b == 0) {
            return Some(0x208);
        }
        if first == 0x16 && d.get(4..8)? == MAGIC {
            return Some(0);
        }
        None
    }

    fn first_container(version: u32) -> Option<usize> {
        Some(match version {
            0x16 => 16,
            0x21 | 0x23 | 0x24 => 24,
            0x2A | 0x2C => 20,
            0x31 => 28,
            _ => return None,
        })
    }

    fn xor(d: &mut [u8], from: usize, n: usize, key: &[u8]) {
        if key.is_empty() {
            return;
        }
        for (i, b) in d.iter_mut().enumerate() {
            *b ^= key[(n - (from + i)) % key.len()];
        }
    }

    fn first_block_ok(d: &[u8], o: usize, s: usize, key: &[u8]) -> bool {
        let n = d.len();
        let at = o + s + 15;
        let Some(head) = d.get(at..at + 13) else { return false };
        let mut head = head.to_vec();
        xor(&mut head, at, n, key);
        if head[0] != 1 {
            return false;
        }
        let cs = u32::from_le_bytes(head[1..5].try_into().unwrap_or([0; 4])) as usize;
        let ck = u32::from_le_bytes(head[9..13].try_into().unwrap_or([0; 4]));
        let Some(comp) = d.get(at + 13..at + 13 + cs).filter(|_| cs > 0) else {
            return false;
        };
        let mut comp = comp.to_vec();
        xor(&mut comp, at + 13, n, key);
        adler0(&comp) == ck
    }

    fn solve(d: &[u8], o: usize) -> Option<(Vec<u8>, u32)> {
        let n = d.len();
        let body = d.get(o..)?;
        if body.len() < 64 {
            return None;
        }
        let v = u32_at(body, 0)?;
        if body[4..8] == MAGIC {
            if let Some(s) = first_container(v) {
                if body.get(s..s + 8) == Some(&SIG) && first_block_ok(d, o, s, &[]) {
                    return Some((vec![], v));
                }
            }
        }
        for version in VERSIONS {
            let s = first_container(version)?;
            for cver in [1u16, 2] {
                for ctype in [0u8, 2] {
                    for bsize in [0x8000u32, 0x40000] {
                        let mut known: Vec<(usize, u8)> = vec![];
                        known.extend(version.to_le_bytes().iter().enumerate().map(|(i, &b)| (i, b)));
                        known.extend(MAGIC.iter().enumerate().map(|(i, &b)| (4 + i, b)));
                        let mut c = SIG.to_vec();
                        c.extend_from_slice(&cver.to_le_bytes());
                        c.push(ctype);
                        c.extend_from_slice(&bsize.to_le_bytes());
                        c.push(1);
                        known.extend(c.iter().enumerate().map(|(i, &b)| (s + i, b)));
                        'len: for l in 1..=16usize {
                            let mut key: Vec<Option<u8>> = vec![None; l];
                            for &(i, p) in &known {
                                let at = o + i;
                                let kb = d.get(at)? ^ p;
                                let slot = &mut key[(n - at) % l];
                                match slot {
                                    Some(x) if *x != kb => continue 'len,
                                    _ => *slot = Some(kb),
                                }
                            }
                            let Some(key) = key.into_iter().collect::<Option<Vec<u8>>>() else { continue };
                            if first_block_ok(d, o, s, &key) {
                                return Some((key, version));
                            }
                        }
                    }
                }
            }
        }
        None
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct BlockMeta {
        stored: bool,
        bytes: Vec<u8>,
        size: usize,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Container {
        pos: usize,
        end: usize,
        ctype: u8,
        blocks: Vec<BlockMeta>,
        data: Vec<u8>,
        starts: Vec<usize>,
        size_field: Option<usize>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Wrap {
        head: Vec<u8>,
        body: Vec<u8>,
        key: Vec<u8>,
        containers: Vec<Container>,
        tail: Vec<u8>,
        offsets: Vec<(usize, usize)>,
    }

    fn read_container(b: &[u8], pos: usize, lower: usize) -> Option<Container> {
        if b.get(pos..pos + 8)? != SIG {
            return None;
        }
        let ctype = b[pos + 10];
        let total = u32_at(b, pos.checked_sub(4)?)? as usize;
        let mut q = pos + 15;
        let (mut blocks, mut data, mut starts) = (vec![], vec![], vec![]);
        while data.len() < total {
            let kind = *b.get(q)?;
            let (stored, size, bytes) = match kind {
                1 => {
                    let cs = u32_at(b, q + 1)? as usize;
                    let us = u32_at(b, q + 5)? as usize;
                    let ck = u32_at(b, q + 9)?;
                    let comp = b.get(q + 13..q + 13 + cs)?;
                    if cs == 0 || adler0(comp) != ck {
                        return None;
                    }
                    q += 13 + cs;
                    (false, us, comp)
                }
                0 => {
                    let sz = u32_at(b, q + 1)? as usize;
                    if sz == 0 {
                        return None;
                    }
                    let raw = b.get(q + 5..q + 5 + sz)?;
                    q += 5 + sz;
                    (true, sz, raw)
                }
                _ => return None,
            };
            let plain = if stored { bytes.to_vec() } else { unpack_lzo(ctype, bytes, size)? };
            starts.push(data.len());
            data.extend_from_slice(&plain);
            blocks.push(BlockMeta {
                stored,
                bytes: bytes.to_vec(),
                size,
            });
        }
        if data.len() != total {
            return None;
        }
        let clen = (q - pos) as i64;
        let size_field = [8usize, 16]
            .into_iter()
            .filter_map(|back| pos.checked_sub(back))
            .filter(|&f| f >= lower)
            .find(|&f| {
                let v = u32_at(b, f).map_or(-1, |v| v as i64);
                matches!(v - clen, 4 | 12)
            });
        Some(Container {
            pos,
            end: q,
            ctype,
            blocks,
            data,
            starts,
            size_field,
        })
    }

    pub fn open(raw: &[u8]) -> Option<(Wrap, Vec<u8>)> {
        let o = body_offset(raw)?;
        let (key, version) = solve(raw, o)?;
        let first = first_container(version)?;
        let mut body = raw[o..].to_vec();
        xor(&mut body, o, raw.len(), &key);
        let mut containers = Vec::new();
        let mut pos = first;
        loop {
            let lower = containers.last().map_or(0, |c: &Container| c.end);
            containers.push(read_container(&body, pos, lower)?);
            let end = containers.last()?.end;
            if body.get(end + 16..end + 24) == Some(&SIG) {
                pos = end + 16;
            } else {
                break;
            }
        }
        let tail = body[containers.last()?.end..].to_vec();
        let mut joined = Vec::new();
        let mut offsets = Vec::new();
        for c in &containers {
            offsets.push((joined.len(), c.data.len()));
            joined.extend_from_slice(&c.data);
        }
        Some((
            Wrap {
                head: raw[..o].to_vec(),
                body,
                key,
                containers,
                tail,
                offsets,
            },
            joined,
        ))
    }

    pub fn pack(w: &Wrap, joined: &[u8]) -> Result<Vec<u8>, String> {
        let expected: usize = w.offsets.iter().map(|&(_, l)| l).sum();
        if joined.len() != expected {
            return Err("La taille des conteneurs Anvil ne peut pas changer".into());
        }
        let mut body = Vec::new();
        let mut cur = 0usize;
        for (idx, c) in w.containers.iter().enumerate() {
            let chunk = &joined[w.offsets[idx].0..w.offsets[idx].0 + w.offsets[idx].1];
            body.extend_from_slice(&w.body[cur..c.pos + 15]);
            let start_pos = body.len() - 15;
            for (bi, blk) in c.blocks.iter().enumerate() {
                let s = c.starts[bi];
                let slice = &chunk[s..s + blk.size];
                if blk.stored {
                    body.push(0);
                    body.extend_from_slice(&(slice.len() as u32).to_le_bytes());
                    body.extend_from_slice(slice);
                } else {
                    let comp = if slice == &c.data[s..s + blk.size] {
                        blk.bytes.clone()
                    } else {
                        pack_lzo(c.ctype, slice)?
                    };
                    body.push(1);
                    body.extend_from_slice(&(comp.len() as u32).to_le_bytes());
                    body.extend_from_slice(&(blk.size as u32).to_le_bytes());
                    body.extend_from_slice(&adler0(&comp).to_le_bytes());
                    body.extend_from_slice(&comp);
                }
            }
            if let Some(sf) = c.size_field {
                let old_clen = (c.end - c.pos) as i64;
                let old_sf = u32_at(&w.body, sf).unwrap_or(0) as i64;
                let delta = old_sf - old_clen;
                let new_clen = (body.len() - start_pos) as i64;
                let new_sf = (new_clen + delta) as u32;
                body[sf..sf + 4].copy_from_slice(&new_sf.to_le_bytes());
            }
            cur = c.end;
        }
        body.extend_from_slice(&w.tail);
        let mut out = w.head.clone();
        let total_len = out.len() + body.len();
        xor(&mut body, out.len(), total_len, &w.key);
        out.extend_from_slice(&body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ FromSoftware (DS1 PTDE)
pub mod fromsoft {
    const DS1_SLOT: usize = 0x6_0010;

    pub fn ptde_pad(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() != DS1_SLOT - 12 {
            return None;
        }
        let mut p = b"PTDE\0\0\0\0".to_vec();
        p.extend_from_slice(d);
        p.extend_from_slice(&[0; 4]);
        Some(p)
    }

    pub fn looks_er_or_souls(d: &[u8]) -> bool {
        d.len() >= 0x10000 && d.iter().take(0x1000).any(|&b| b != 0)
    }

    pub fn ptde_unpad(d: &[u8]) -> Result<Vec<u8>, String> {
        d.get(8..d.len().checked_sub(4).ok_or("Slot DS1 trop court")?)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "Slot DS1 trop court".into())
    }
}

// ------------------------------------------------------------------ Wreckfest (.cres / .ccrs LZ4 + CRC-32C)
pub mod wreckfest {
    const BLOCK: usize = 65536;
    const CAREER_TAG: &[u8; 4] = b"serc";

    fn crc32c(d: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in d {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0x82F6_3B78 } else { crc >> 1 };
            }
        }
        !crc
    }

    fn u32at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn lz4_into(out: &mut Vec<u8>, src: &[u8]) -> Option<()> {
        let (mut i, n) = (0usize, src.len());
        while i < n {
            let token = *src.get(i)?;
            i += 1;
            let mut lit = (token >> 4) as usize;
            if lit == 15 {
                loop {
                    let b = *src.get(i)? as usize;
                    i += 1;
                    lit += b;
                    if b != 255 {
                        break;
                    }
                }
            }
            out.extend_from_slice(src.get(i..i + lit)?);
            i += lit;
            if i >= n {
                break;
            }
            let off = *src.get(i)? as usize | (*src.get(i + 1)? as usize) << 8;
            i += 2;
            let mut ml = (token & 15) as usize;
            if ml == 15 {
                loop {
                    let b = *src.get(i)? as usize;
                    i += 1;
                    ml += b;
                    if b != 255 {
                        break;
                    }
                }
            }
            ml += 4;
            if off == 0 || off > out.len() || out.len() + ml > 1 << 28 {
                return None;
            }
            let s = out.len() - off;
            for k in 0..ml {
                out.push(out[s + k]);
            }
        }
        Some(())
    }

    pub fn open(data: &[u8]) -> Option<Vec<u8>> {
        if data.len() < 12 || !matches!(u32at(data, 0)?, 4 | 7) || data.get(4..8)? != CAREER_TAG {
            return None;
        }
        let mut out = data[..12].to_vec();
        if u32at(data, 0)? == 4 {
            let csize = u32at(data, 12)? as usize;
            if 16 + csize != data.len() {
                return None;
            }
            let mut stream = Vec::new();
            lz4_into(&mut stream, &data[16..])?;
            if stream.len() > BLOCK {
                return None;
            }
            out.extend_from_slice(&stream);
            return Some(out);
        }
        let mut stream = Vec::new();
        let mut p = 12;
        while p < data.len() {
            let (csize, crc) = (u32at(data, p)? as usize, u32at(data, p + 4)?);
            p += 8;
            let before = stream.len();
            lz4_into(&mut stream, data.get(p..p + csize)?)?;
            p += csize;
            if stream.len() - before > BLOCK || crc32c(&stream[before..]) != crc {
                return None;
            }
        }
        out.extend_from_slice(&stream);
        Some(out)
    }

    pub fn pack(plain: &[u8]) -> Result<Vec<u8>, String> {
        let (head, stream) = plain.split_at(12.min(plain.len()));
        let mut out = head.to_vec();
        if u32at(head, 0) == Some(4) {
            if stream.len() > BLOCK {
                return Err("Les données Wreckfest dépassent la taille d'un bloc".into());
            }
            let comp = lz4_flex::block::compress(stream);
            out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            out.extend_from_slice(&comp);
            return Ok(out);
        }
        for chunk in stream.chunks(BLOCK) {
            let comp = lz4_flex::block::compress(chunk);
            out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            out.extend_from_slice(&crc32c(chunk).to_le_bytes());
            out.extend_from_slice(&comp);
        }
        Ok(out)
    }
}

pub fn ninesols_looks(d: &[u8]) -> bool {
    if d.len() < 8 || d[0] != 0x93 || d[1] > 0x7F {
        return false;
    }
    let start = match d[2] {
        0xD9 => 4,
        0xDA => 5,
        0xDB => 7,
        0xA0..=0xBF => 3,
        _ => return false,
    };
    d.get(start) == Some(&b'{')
}

// ------------------------------------------------------------------ Resident Evil 5 (Steam savedata.bin)
pub mod re5 {
    const KEY: [u8; 8] = [0x00, 0x21, 0x11, 0x08, 0xC0, 0x4B, 0x00, 0x00];
    const SUM_AT: usize = 0x08;
    const MIN_LEN: usize = 0x3BB0 + 0x5C0 * 4;

    fn decode(d: &[u8]) -> Vec<u8> {
        let mut key = KEY;
        let mut out = Vec::with_capacity(d.len());
        for blk in d.chunks(8) {
            out.extend(blk.iter().zip(key).map(|(a, b)| a ^ b));
            if blk.len() == 8 {
                key.copy_from_slice(blk);
            }
        }
        out
    }

    fn encode(p: &[u8]) -> Vec<u8> {
        let mut key = KEY;
        let mut out = Vec::with_capacity(p.len());
        for blk in p.chunks(8) {
            let enc: Vec<u8> = blk.iter().zip(key).map(|(a, b)| a ^ b).collect();
            if enc.len() == 8 {
                key.copy_from_slice(&enc);
            }
            out.extend(enc);
        }
        out
    }

    fn u32at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn sum(p: &[u8]) -> u32 {
        let add = |r: u32, from: usize, n: usize| {
            (0..n).fold(r, |r, i| r.wrapping_add(u32at(p, from + i * 4).unwrap_or(0)))
        };
        add(add(0, 0x10, 0xEE7), 0x3BB0, 0x5C0)
    }

    pub fn open(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() < MIN_LEN || d.len() % 8 != 0 {
            return None;
        }
        let head = decode(&d[..0x18]);
        if !(2009..2100).contains(&u32at(&head, 0x10)?) {
            return None;
        }
        let p = decode(d);
        (u32at(&p, SUM_AT) == Some(sum(&p)) && (2009..2100).contains(&u32at(&p, 0x10)?)).then_some(p)
    }

    pub fn pack(plain: &[u8]) -> Result<Vec<u8>, String> {
        if plain.len() < MIN_LEN || plain.len() % 8 != 0 {
            return Err("Taille de sauvegarde Resident Evil 5 invalide".into());
        }
        let mut p = plain.to_vec();
        let s = sum(&p);
        p[SUM_AT..SUM_AT + 4].copy_from_slice(&s.to_le_bytes());
        Ok(encode(&p))
    }
}
