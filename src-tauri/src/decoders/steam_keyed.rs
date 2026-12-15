//! Chiffrements liés au compte Steam / Epic :
//! - Borderlands 4 (`bl4`) : AES-256-ECB + zlib + Adler-32 + taille
//! - Samurai Warriors 5 (`sw5`) : AES-128-CBC + clé dérivée du compte Steam
//! - Middle-earth: Shadow of War (`sow`) : SOM3 + AES-256-CBC + CRC-32 + user id
//! - DOOM Eternal (`doometernal`) : AES-128-GCM (`<SteamID64>MANCUBUS<filename>`)
//! - Kingdom Hearts III (`kh3`) : AES-256-ECB + `S@vE` CRC-32 + MD5

// ------------------------------------------------------------------ Borderlands 4
pub mod bl4 {
    use aes::cipher::generic_array::GenericArray;
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use aes::Aes256;
    use std::io::{Read, Write};

    use crate::decoders::common::adler32;

    const PUBLIC_KEY: [u8; 32] = [
        0x35, 0xEC, 0x33, 0x77, 0xF3, 0x5D, 0xB0, 0xEA, 0xBE, 0x6B, 0x83, 0x11, 0x54, 0x03, 0xEB, 0xFB,
        0x27, 0x25, 0x64, 0x2E, 0xD5, 0x49, 0x06, 0x29, 0x05, 0x78, 0xBD, 0x60, 0xBA, 0x4A, 0xA7, 0x87,
    ];

    pub fn steam_id(id: u64) -> Vec<u8> {
        id.to_le_bytes().to_vec()
    }

    pub fn epic_id(id: &str) -> Vec<u8> {
        id.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn key_for(id: &[u8]) -> [u8; 32] {
        let mut k = PUBLIC_KEY;
        for (x, b) in k.iter_mut().zip(id) {
            *x ^= b;
        }
        k
    }

    fn ecb(data: &[u8], id: &[u8], enc: bool) -> Vec<u8> {
        let c = Aes256::new(GenericArray::from_slice(&key_for(id)));
        let mut out = data.to_vec();
        for blk in out.chunks_exact_mut(16) {
            let b = GenericArray::from_mut_slice(blk);
            if enc {
                c.encrypt_block(b);
            } else {
                c.decrypt_block(b);
            }
        }
        out
    }

    fn unpack(body: &[u8]) -> Option<Vec<u8>> {
        if body.len() < 10 {
            return None;
        }
        let n = body.len();
        let len = u32::from_le_bytes(body[n - 4..].try_into().ok()?) as usize;
        let sum = u32::from_be_bytes(body[n - 8..n - 4].try_into().ok()?);
        let mut plain = Vec::new();
        flate2::read::ZlibDecoder::new(&body[..n - 8]).read_to_end(&mut plain).ok()?;
        let a = adler32(&plain);
        (plain.len() == len && (a == sum || a == sum.swap_bytes())).then_some(plain)
    }

    pub fn decrypt(data: &[u8], id: &[u8]) -> Option<Vec<u8>> {
        if data.len() < 32 || data.len() % 16 != 0 {
            return None;
        }
        let first = ecb(&data[..16], id, false);
        if first[0] != 0x78 {
            return None;
        }
        let dec = ecb(data, id, false);
        let pad = *dec.last()? as usize;
        if (1..=16).contains(&pad) && dec.len() > pad && dec[dec.len() - pad..].iter().all(|&b| b as usize == pad) {
            if let Some(p) = unpack(&dec[..dec.len() - pad]) {
                return Some(p);
            }
        }
        unpack(&dec)
    }

    pub fn ids_in_path(path: &std::path::Path) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for s in path.components().filter_map(|c| c.as_os_str().to_str()) {
            if let Some(n) = s.parse::<u64>().ok().filter(|n| *n > 76_561_190_000_000_000) {
                out.push(steam_id(n));
            } else if s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                out.push(epic_id(s));
                out.push(epic_id(&s.to_ascii_lowercase()));
            }
        }
        out
    }

    pub fn typed_id(s: &str) -> Option<Vec<u8>> {
        let s = s.trim();
        if s.is_empty() {
            None
        } else if let Ok(n) = s.parse::<u64>() {
            Some(steam_id(n))
        } else if s.len() >= 10 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            Some(epic_id(s))
        } else {
            None
        }
    }

    pub fn find(data: &[u8], accounts: &[Vec<u8>]) -> Option<(Vec<u8>, Vec<u8>)> {
        accounts.iter().find_map(|a| decrypt(data, a).map(|p| (a.clone(), p)))
    }

    pub fn encrypt(plain: &[u8], id: &[u8]) -> Result<Vec<u8>, String> {
        let text = String::from_utf8_lossy(plain).replace("\r\n", "\n");
        let plain = text.as_bytes();
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(plain).map_err(|e| e.to_string())?;
        let mut body = z.finish().map_err(|e| e.to_string())?;
        body.extend_from_slice(&adler32(plain).to_be_bytes());
        body.extend_from_slice(&(plain.len() as u32).to_le_bytes());
        let pad = 16 - body.len() % 16;
        body.extend(std::iter::repeat(pad as u8).take(pad));
        Ok(ecb(&body, id, true))
    }
}

// ------------------------------------------------------------------ Samurai Warriors 5
pub mod sw5 {
    use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};

    pub const SIZE: usize = 4_493_236;
    const FINGERPRINT: &[u8; 16] = b"01Finger2Print34";
    const PAD_START: usize = 4_493_211;
    const MANAGER_END: usize = 0x18CF9B;
    const SECOND_RESUME: usize = 0x2EAF9B;

    fn key(account: u32) -> [u8; 16] {
        let mut x = 0.5_f64 / 6.0;
        x = (1.0 - x) * (x * 3.66);
        for _ in 0..9 {
            x = (x * 3.66) * (1.0 - x);
        }
        let mut s = (x.to_bits() as u32) ^ account;
        let mut k = [0u8; 16];
        for b in &mut k {
            s = s.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
            *b = (s >> 24) as u8;
        }
        k
    }

    fn iv(seed: u32) -> [u8; 16] {
        let mut s = seed;
        let mut v = [0u8; 16];
        for b in &mut v {
            s = s.wrapping_mul(0x015A_4E35).wrapping_add(1);
            *b = (s >> 16) as u8;
        }
        v
    }

    pub fn seed_of(d: &[u8]) -> u32 {
        u32::from_le_bytes([d[SIZE - 4], d[SIZE - 3], d[SIZE - 2], d[SIZE - 1]])
    }

    pub fn decrypt(d: &[u8], account: u32) -> Option<Vec<u8>> {
        if d.len() != SIZE {
            return None;
        }
        let (k, v) = (key(account), iv(seed_of(d)));
        let tail = &d[SIZE - 4 - 32..SIZE - 4];
        let mut blk = [0u8; 16];
        blk.copy_from_slice(&tail[16..]);
        cbc::Decryptor::<aes::Aes128>::new(&k.into(), &[0u8; 16].into())
            .decrypt_padded_mut::<NoPadding>(&mut blk)
            .ok()?;
        for (b, p) in blk.iter_mut().zip(&tail[..16]) {
            *b ^= p;
        }
        if &blk != FINGERPRINT {
            return None;
        }
        let mut p = d[..SIZE - 4].to_vec();
        cbc::Decryptor::<aes::Aes128>::new(&k.into(), &v.into())
            .decrypt_padded_mut::<NoPadding>(&mut p)
            .ok()?;
        valid(&p).then_some(p)
    }

    pub fn find(d: &[u8], accounts: &[u32]) -> Option<(u32, Vec<u8>)> {
        accounts.iter().find_map(|&a| decrypt(d, a).map(|p| (a, p)))
    }

    pub fn encrypt(plain: &[u8], account: u32, seed: u32) -> Result<Vec<u8>, String> {
        if plain.len() != SIZE - 4 {
            return Err("Pas une sauvegarde Samurai Warriors 5".into());
        }
        let mut p = plain.to_vec();
        let n = p.len();
        cbc::Encryptor::<aes::Aes128>::new(&key(account).into(), &iv(seed).into())
            .encrypt_padded_mut::<NoPadding>(&mut p, n)
            .map_err(|e| e.to_string())?;
        p.extend_from_slice(&seed.to_le_bytes());
        Ok(p)
    }

    fn valid(p: &[u8]) -> bool {
        p.len() == SIZE - 4
            && p[p.len() - 16..] == *FINGERPRINT
            && p[..8] == [39, 0, 0, 0, 39, 0, 0, 0]
            && p[PAD_START..p.len() - 16].iter().all(|&b| b == 0)
            && p[MANAGER_END] <= 1
            && p[SECOND_RESUME] == 0
    }
}

// ------------------------------------------------------------------ Middle-earth: Shadow of War
pub mod sow {
    use aes::cipher::block_padding::NoPadding;
    use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};

    use crate::decoders::common::crc32;

    const RAW_KEY: &[u8; 32] = b"ad@210766@vac94Cd_?dVt5$alivjz$e";
    const IV: &[u8; 16] = b"yuwgb@oftv@gx$t3";

    fn key(key_data: [u8; 4], user: u32) -> [u8; 32] {
        let mut k = *RAW_KEY;
        for (pos, idx) in [(11, 1), (26, 0), (17, 3), (18, 2)] {
            k[pos] = key_data[idx];
        }
        let u = user.to_be_bytes();
        for (pos, idx) in [(30, 2), (10, 3), (2, 0), (22, 1)] {
            k[pos] = u[idx];
        }
        k
    }

    pub fn maybe(d: &[u8]) -> bool {
        d.len() >= 48 && d.starts_with(b"SOM3") && (d.len() - 16) % 16 == 0
    }

    pub fn decrypt(d: &[u8], user: u32) -> Option<Vec<u8>> {
        if !maybe(d) {
            return None;
        }
        let key_data: [u8; 4] = d[4..8].try_into().ok()?;
        let real = u32::from_le_bytes(d[12..16].try_into().ok()?) as usize;
        let body = &d[16..];
        if u32::from_le_bytes(d[8..12].try_into().ok()?) as usize != body.len()
            || real > body.len()
            || body.len() - real > 16
        {
            return None;
        }
        let mut first = [0u8; 16];
        first.copy_from_slice(&body[..16]);
        let k = key(key_data, user);
        cbc::Decryptor::<aes::Aes256>::new(&k.into(), IV.into())
            .decrypt_padded_mut::<NoPadding>(&mut first)
            .ok()?;
        if &first[..4] != b"SAVE" {
            return None;
        }
        let mut plain = body.to_vec();
        cbc::Decryptor::<aes::Aes256>::new(&k.into(), IV.into())
            .decrypt_padded_mut::<NoPadding>(&mut plain)
            .ok()?;
        plain.truncate(real);
        (crc32(&plain).to_le_bytes() == key_data).then_some(plain)
    }

    pub fn encrypt(plain: &[u8], user: u32) -> Vec<u8> {
        let key_data = crc32(plain).to_le_bytes();
        let pad = 16 - plain.len() % 16;
        let mut body = plain.to_vec();
        body.extend(std::iter::repeat(pad as u8).take(pad));
        let k = key(key_data, user);
        let len = body.len();
        let _ = cbc::Encryptor::<aes::Aes256>::new(&k.into(), IV.into()).encrypt_padded_mut::<NoPadding>(&mut body, len);
        let mut out = b"SOM3".to_vec();
        out.extend_from_slice(&key_data);
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&(plain.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    pub fn users(path: Option<&std::path::Path>, typed: Option<&str>) -> Vec<u32> {
        let mut out: Vec<u32> = vec![];
        if let Some(name) = path.and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
            if let Some(id) = name
                .split('_')
                .next()
                .filter(|h| (1..=8).contains(&h.len()))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
            {
                out.push(id);
            }
        }
        if let Some(t) = typed.map(str::trim).filter(|t| !t.is_empty()) {
            let t = t.trim_start_matches("0x");
            out.extend(u32::from_str_radix(t, 16).ok());
            out.extend(t.parse::<u32>().ok());
        }
        out.push(0);
        out.dedup();
        out
    }

    pub fn find(d: &[u8], users: &[u32]) -> Option<(u32, Vec<u8>)> {
        users.iter().find_map(|u| decrypt(d, *u).map(|p| (*u, p)))
    }
}

// ------------------------------------------------------------------ DOOM Eternal
pub mod doometernal {
    use aes::cipher::{BlockEncrypt, KeyInit};
    use aes::Aes128;
    use sha2::{Digest, Sha256};

    const MIN: usize = 12 + 16 + 1;
    pub const FILES: [&str; 6] = [
        "profile.bin",
        "game.details",
        "game_duration.dat",
        "profile.bin-BACKUP",
        "game.details-BACKUP",
        "game_duration.dat-BACKUP",
    ];

    pub fn maybe(d: &[u8], name: &str) -> bool {
        d.len() >= MIN && FILES.iter().any(|f| f.eq_ignore_ascii_case(name))
    }

    fn key(steam: u64, name: &str) -> ([u8; 16], Vec<u8>) {
        let text = format!("{steam}MANCUBUS{name}").into_bytes();
        let h = Sha256::digest(&text);
        let mut k = [0u8; 16];
        k.copy_from_slice(&h[..16]);
        (k, text)
    }

    pub fn gmul(x: u128, y: u128) -> u128 {
        let mut z = 0u128;
        let mut v = y;
        for i in 0..128 {
            if (x >> (127 - i)) & 1 == 1 {
                z ^= v;
            }
            v = if v & 1 == 1 { (v >> 1) ^ (0xE1u128 << 120) } else { v >> 1 };
        }
        z
    }

    pub fn ghash(h: u128, aad: &[u8], ct: &[u8]) -> u128 {
        let mut x = 0u128;
        for part in [aad, ct] {
            for c in part.chunks(16) {
                let mut b = [0u8; 16];
                b[..c.len()].copy_from_slice(c);
                x = gmul(x ^ u128::from_be_bytes(b), h);
            }
        }
        let lens = ((aad.len() as u128 * 8) << 64) | (ct.len() as u128 * 8);
        gmul(x ^ lens, h)
    }

    fn block(c: &Aes128, v: u128) -> u128 {
        let mut b = v.to_be_bytes().into();
        c.encrypt_block(&mut b);
        u128::from_be_bytes(b.into())
    }

    fn ctr(c: &Aes128, j0: u128, data: &mut [u8]) {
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

    pub fn decrypt(d: &[u8], steam: u64, name: &str) -> Option<Vec<u8>> {
        if d.len() < MIN {
            return None;
        }
        let (k, aad) = key(steam, name);
        let c = Aes128::new(&k.into());
        let (nonce, rest) = d.split_at(12);
        let (ct, tag) = rest.split_at(rest.len() - 16);
        let h = block(&c, 0);
        let j = j0(nonce);
        let want = block(&c, j) ^ ghash(h, &aad, ct);
        if want.to_be_bytes() != tag {
            return None;
        }
        let mut out = ct.to_vec();
        ctr(&c, j, &mut out);
        Some(out)
    }

    pub fn encrypt(plain: &[u8], nonce: &[u8; 12], steam: u64, name: &str) -> Vec<u8> {
        let (k, aad) = key(steam, name);
        let c = Aes128::new(&k.into());
        let j = j0(nonce);
        let mut ct = plain.to_vec();
        ctr(&c, j, &mut ct);
        let tag = block(&c, j) ^ ghash(block(&c, 0), &aad, &ct);
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        out.extend_from_slice(&tag.to_be_bytes());
        out
    }

    pub fn ids(accounts: &[u64]) -> Vec<u64> {
        let mut out = vec![];
        for &a in accounts {
            let id = if a < (1 << 32) { a + 76_561_197_960_265_728 } else { a };
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    pub fn find(d: &[u8], name: &str, accounts: &[u64]) -> Option<(u64, [u8; 12], Vec<u8>)> {
        let nonce: [u8; 12] = d.get(..12)?.try_into().ok()?;
        ids(accounts).into_iter().find_map(|s| decrypt(d, s, name).map(|p| (s, nonce, p)))
    }
}

// ------------------------------------------------------------------ Kingdom Hearts III
pub mod kh3 {
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use md5::{Digest, Md5};

    use crate::decoders::common::crc32;

    pub const MAGIC: &[u8; 4] = b"S@vE";
    const TRAILER: usize = 17;
    const KEY_MASK: &[u8; 32] = b"hN96q4X9f%BCURBV&pMT4kcvqTMhHYD&";
    const KEY_INDEX: &[u8] =
        b"ABCDE!#$%&FGHIJ012345KLMNOPqrstuvwxyzQRSTUVWXYZ6789abcdefgh},.<>ijklmnop()=~|-^+*;:[]{/?_@";
    pub const EPIC: &str = "1638";

    pub fn key(account: &str) -> [u8; 32] {
        let a = account.as_bytes();
        let mut k = [0u8; 32];
        for (i, b) in k.iter_mut().enumerate() {
            *b = KEY_INDEX[((KEY_MASK[i] ^ a[(i + 1) % a.len()]) % 0x5A) as usize];
        }
        k
    }

    fn size(plain: &[u8]) -> usize {
        u32::from_le_bytes(plain[4..8].try_into().unwrap_or([0; 4])) as usize
    }

    pub fn reseal(plain: &mut [u8]) -> Result<(), String> {
        if plain.len() < 0x20 || &plain[..4] != MAGIC {
            return Err("La sauvegarde KH3 ne commence plus par S@vE".into());
        }
        let fs = size(plain);
        if fs == 0 || fs + 0x10 > plain.len() {
            return Err("Le champ taille KH3 est hors limites".into());
        }
        let c = crc32(&plain[0x10..0x10 + fs]);
        plain[0x0C..0x10].copy_from_slice(&c.to_le_bytes());
        Ok(())
    }

    fn crc_ok(plain: &[u8]) -> bool {
        let fs = size(plain);
        fs != 0 && fs + 0x10 <= plain.len() && crc32(&plain[0x10..0x10 + fs]).to_le_bytes() == plain[0x0C..0x10]
    }

    pub fn key_matches(blob: &[u8], account: &str) -> bool {
        if account.is_empty() || blob.len() < TRAILER + 16 {
            return false;
        }
        let c = aes::Aes256::new(&key(account).into());
        let mut b = aes::Block::clone_from_slice(&blob[..16]);
        c.decrypt_block(&mut b);
        &b[..4] == MAGIC
    }

    pub fn candidates(path: &str, extra: &[String]) -> Vec<String> {
        let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        let mut out: Vec<String> = vec![];
        let mut add = |s: &str| {
            if !s.is_empty() && !out.iter().any(|o| o == s) {
                out.push(s.to_string());
            }
        };
        for w in parts.windows(2) {
            if w[1].eq_ignore_ascii_case("SaveGames") {
                add(w[0]);
            }
        }
        for p in parts.iter().rev() {
            if p.parse::<u64>().is_ok() {
                add(p);
            }
        }
        for e in extra {
            add(e);
        }
        add(EPIC);
        out
    }

    pub fn open(blob: &[u8], accounts: &[String]) -> Option<(String, Vec<u8>)> {
        if blob.len() <= TRAILER || (blob.len() - TRAILER) % 16 != 0 || blob[blob.len() - TRAILER] != 0x08 {
            return None;
        }
        let account = accounts.iter().find(|a| key_matches(blob, a))?.clone();
        let c = aes::Aes256::new(&key(&account).into());
        let mut plain = blob[..blob.len() - TRAILER].to_vec();
        for chunk in plain.chunks_exact_mut(16) {
            c.decrypt_block(aes::Block::from_mut_slice(chunk));
        }
        let fs = size(&plain);
        if fs == 0 || fs + 24 > plain.len() {
            return None;
        }
        let sum = Md5::digest(&plain[..fs + 16]);
        (sum[..] == blob[blob.len() - 16..] && crc_ok(&plain)).then_some((account, plain))
    }

    pub fn close(account: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
        if plain.len() % 16 != 0 {
            return Err("La taille de la sauvegarde KH3 doit rester multiple de 16".into());
        }
        let mut out = plain.to_vec();
        reseal(&mut out)?;
        let fs = size(&out);
        let sum = Md5::digest(&out[..fs + 16]);
        let c = aes::Aes256::new(&key(account).into());
        for chunk in out.chunks_exact_mut(16) {
            c.encrypt_block(aes::Block::from_mut_slice(chunk));
        }
        out.push(0x08);
        out.extend_from_slice(&sum);
        Ok(out)
    }
}
