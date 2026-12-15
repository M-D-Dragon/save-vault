//! Décodeurs Square Enix, Sega / RGG Studio, Atlus et Bandai Namco :
//! FF9, FF13, FF16, KH 1.5+2.5 PNG, FF Pixel Remaster (Rijndael-256), FF Resonance, FFXV,
//! Forspoken, Dragon Quest XI S, Dragon Quest Builders 2, Persona 3 Reload, Persona 5 Royal,
//! Trails to Azure (NISA/KAI), Trails in the Sky 1st Chapter, SAO Fatal Bullet,
//! RGG Dragon Engine (Yakuza / Judgment / Ishin), FANTASIAN Neo Dimension.

// ------------------------------------------------------------------ Final Fantasy IX
pub mod ff9 {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};

    pub const FILE_LEN: usize = 320 + 150 * 1024 + 151 * 18432;
    const META: (usize, usize) = (288, 320);
    const PREVIEW: (usize, usize) = (965, 1024);
    const SLOT: (usize, usize) = (17970, 18432);
    const PLAIN_LEN: usize = META.0 + 150 * PREVIEW.0 + 151 * SLOT.0;

    fn key_iv() -> ([u8; 32], [u8; 16]) {
        let mut kv = [0u8; 48];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(
            b"System.Security.SecureString",
            &[3, 3, 1, 4, 7, 0, 9, 7],
            1000,
            &mut kv,
        );
        let mut k = [0u8; 32];
        let mut iv = [0u8; 16];
        k.copy_from_slice(&kv[..32]);
        iv.copy_from_slice(&kv[32..]);
        (k, iv)
    }

    fn sections() -> Vec<(usize, usize, usize)> {
        let mut out = vec![(0, META.0, META.1)];
        let mut at = META.1;
        for _ in 0..150 {
            out.push((at, PREVIEW.0, PREVIEW.1));
            at += PREVIEW.1;
        }
        for _ in 0..151 {
            out.push((at, SLOT.0, SLOT.1));
            at += SLOT.1;
        }
        out
    }

    pub fn decrypt(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() != FILE_LEN {
            return None;
        }
        let (k, iv) = key_iv();
        let mut plain = Vec::with_capacity(PLAIN_LEN);
        for (at, n, space) in sections() {
            let c = n + 16 - n % 16;
            if d[at + c..at + space].iter().any(|&b| b != 0) {
                return None;
            }
            let mut buf = d[at..at + c].to_vec();
            let p = cbc::Decryptor::<aes::Aes256>::new(&k.into(), &iv.into())
                .decrypt_padded_mut::<Pkcs7>(&mut buf)
                .ok()?;
            if p.len() != n {
                return None;
            }
            plain.extend_from_slice(p);
        }
        plain.starts_with(b"SAVE").then_some(plain)
    }

    pub fn encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
        if plain.len() != PLAIN_LEN {
            return Err("La taille de la sauvegarde FF9 ne peut pas changer".into());
        }
        let (k, iv) = key_iv();
        let mut out = vec![0u8; FILE_LEN];
        let mut p = 0;
        for (at, n, _) in sections() {
            let c = cbc::Encryptor::<aes::Aes256>::new(&k.into(), &iv.into())
                .encrypt_padded_vec_mut::<Pkcs7>(&plain[p..p + n]);
            out[at..at + c.len()].copy_from_slice(&c);
            p += n;
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Final Fantasy XIII
pub mod ff13 {
    pub const HEAD: usize = 0x208;
    const SIZE: usize = 300_600;
    const CONST: u32 = 0xA165_2347;

    struct Keys {
        ab: [(u32, u32); 32],
        sum: [u8; 32],
    }

    fn keys() -> Keys {
        let mut ab = [(0u32, 0u32); 32];
        let mut sum = [0u8; 32];
        let mut k: u64 = 0xC9FB_2201_23D7_E0EF;
        for i in 0..32 {
            let bytes = k.to_le_bytes();
            ab[i] = (
                u32::from_le_bytes(bytes[..4].try_into().unwrap_or([0; 4])),
                u32::from_le_bytes(bytes[4..].try_into().unwrap_or([0; 4])),
            );
            let s: u32 = bytes.iter().map(|&b| u32::from(b)).sum();
            sum[i] = (8u32 * 0x78).wrapping_sub(s) as u8;
            k = k.wrapping_mul(5);
        }
        Keys { ab, sum }
    }

    fn gears(bc: u64) -> (u32, u32) {
        let v = bc << 20;
        let (lo, hi) = (v as u32, (v >> 32) as u32);
        let g1 = lo | ((bc << 10) as u32) | (bc as u32);
        let (g1, o) = g1.overflowing_add(CONST);
        let cf = u32::from(o);
        let g2 = (((bc / 8) * 2) as u32 | hi).wrapping_add(cf);
        (g1, g2)
    }

    pub fn decrypt(src: &[u8]) -> Vec<u8> {
        let k = keys();
        let mut out = vec![0u8; src.len()];
        for blk in 0..src.len() / 8 {
            let bc = blk * 8;
            let ks = k.sum[blk & 31];
            let mut b = [0u8; 8];
            for p in 0..8 {
                let c = src[bc + p];
                let x = if p == 0 { 0x45 ^ (blk as u8) ^ c } else { c ^ src[bc + p - 1] };
                b[p] = x.wrapping_add(ks);
            }
            let ta = u32::from_le_bytes(b[..4].try_into().unwrap_or([0; 4]));
            let tb = u32::from_le_bytes(b[4..].try_into().unwrap_or([0; 4]));
            let (ka, kb) = k.ab[blk & 31];
            let (g1, g2) = gears(bc as u64);
            let cf2 = u32::from(ta < ka);
            let na = ka ^ g1 ^ ta.wrapping_sub(ka);
            let nb = kb ^ g2 ^ tb.wrapping_sub(kb).wrapping_sub(cf2);
            out[bc..bc + 4].copy_from_slice(&nb.to_le_bytes());
            out[bc + 4..bc + 8].copy_from_slice(&na.to_le_bytes());
        }
        out
    }

    pub fn encrypt(plain: &[u8]) -> Vec<u8> {
        let k = keys();
        let mut out = vec![0u8; plain.len()];
        for blk in 0..plain.len() / 8 {
            let bc = blk * 8;
            let nb = u32::from_le_bytes(plain[bc..bc + 4].try_into().unwrap_or([0; 4]));
            let na = u32::from_le_bytes(plain[bc + 4..bc + 8].try_into().unwrap_or([0; 4]));
            let (ka, kb) = k.ab[blk & 31];
            let (g1, g2) = gears(bc as u64);
            let ta = (na ^ ka ^ g1).wrapping_add(ka);
            let cf2 = u32::from(ta < ka);
            let tb = (nb ^ kb ^ g2).wrapping_add(kb).wrapping_add(cf2);
            let mut b = [0u8; 8];
            b[..4].copy_from_slice(&ta.to_le_bytes());
            b[4..].copy_from_slice(&tb.to_le_bytes());
            let ks = k.sum[blk & 31];
            for p in 0..8 {
                let x = b[p].wrapping_sub(ks);
                out[bc + p] = if p == 0 { x ^ 0x45 ^ (blk as u8) } else { x ^ out[bc + p - 1] };
            }
        }
        out
    }

    fn checksum(d: &[u8]) -> u32 {
        let end = d.len().saturating_sub(8);
        (0..end).step_by(4).fold(0u32, |a, i| a.wrapping_add(u32::from(d[i])))
    }

    pub fn fix_sum(d: &mut [u8]) {
        if d.len() >= 8 {
            let n = d.len() - 4;
            let s = checksum(d);
            d[n..].copy_from_slice(&s.to_le_bytes());
        }
    }

    pub fn unpack(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if d.len() != SIZE {
            return None;
        }
        let body = decrypt(&d[HEAD..]);
        let stored = u32::from_le_bytes(body.get(body.len().checked_sub(4)?..)?.try_into().ok()?);
        (body.starts_with(b"Sound::Snapshot") && checksum(&body) == stored).then(|| (d[..HEAD].to_vec(), body))
    }

    pub fn pack(head: &[u8], data: &[u8]) -> Vec<u8> {
        let mut body = data.to_vec();
        fix_sum(&mut body);
        let mut out = head.to_vec();
        out.extend_from_slice(&encrypt(&body));
        out
    }
}

// ------------------------------------------------------------------ Final Fantasy XVI (PNG faTh)
pub mod ff16 {
    use std::io::{Read, Write};
    use std::path::PathBuf;
    use std::sync::Mutex;

    use crate::decoders::common::{adler32, crc32};

    pub const CHUNK: [u8; 4] = *b"faTh";
    const MAGIC: &[u8; 4] = b"UMIF";
    const KEY: [u8; 8] = [0xf3, 0xc4, 0x1f, 0x5f, 0xfe, 0x80, 0x3f, 0x0f];
    const DICT_LEN: usize = 32768;

    pub fn xor(d: &mut [u8]) {
        let mut i = 0;
        while i + 8 <= d.len() {
            for (b, k) in d[i..i + 8].iter_mut().zip(KEY) {
                *b ^= k;
            }
            i += 8;
        }
        for w in [4, 2, 1] {
            if d.len() & w != 0 {
                for (b, k) in d[i..i + w].iter_mut().zip(KEY) {
                    *b ^= k;
                }
                i += w;
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Entry {
        pub name: String,
        pub unpacked: u64,
        pub data: Vec<u8>,
        name_raw: Vec<u8>,
    }

    fn u32_at(d: &[u8], p: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
    }

    fn u64_at(d: &[u8], p: usize) -> Option<u64> {
        Some(u64::from_le_bytes(d.get(p..p + 8)?.try_into().ok()?))
    }

    pub fn looks_archive(c: &[u8]) -> bool {
        c.len() >= 0x30 && &c[8..12] == MAGIC
    }

    pub fn entries(c: &[u8]) -> Result<Vec<Entry>, String> {
        let bad = || "L'archive de sauvegarde Final Fantasy XVI est endommagée".to_string();
        if !looks_archive(c) {
            return Err(bad());
        }
        let n = u32_at(c, 12).ok_or_else(bad)? as usize;
        if n == 0 || n > 64 {
            return Err(bad());
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let e = 0x10 + i * 0x20;
            let name_len = u32_at(c, e).ok_or_else(bad)? as usize;
            let data_len = u32_at(c, e + 4).ok_or_else(bad)? as usize;
            let name_at = usize::try_from(u64_at(c, e + 8).ok_or_else(bad)?).map_err(|_| bad())?;
            let unpacked = u64_at(c, e + 16).ok_or_else(bad)?;
            let data_at = usize::try_from(u64_at(c, e + 24).ok_or_else(bad)?).map_err(|_| bad())?;
            let name_raw = c
                .get(name_at..name_at.checked_add(name_len).ok_or_else(bad)?)
                .ok_or_else(bad)?
                .to_vec();
            let data = c
                .get(data_at..data_at.checked_add(data_len).ok_or_else(bad)?)
                .ok_or_else(bad)?
                .to_vec();
            let mut name = name_raw.clone();
            xor(&mut name);
            let name = String::from_utf8_lossy(name.split(|&b| b == 0).next().unwrap_or(&[])).into_owned();
            out.push(Entry {
                name,
                unpacked,
                data,
                name_raw,
            });
        }
        Ok(out)
    }

    pub fn build(entries: &[Entry]) -> Vec<u8> {
        let pad = |v: &mut Vec<u8>| v.resize((v.len() + 3) & !3, 0);
        let head = 0x10 + entries.len() * 0x20;
        let mut body = vec![0u8; head];
        let mut names = vec![];
        for e in entries {
            names.push(body.len());
            body.extend_from_slice(&e.name_raw);
            pad(&mut body);
        }
        let mut datas = vec![];
        for e in entries {
            datas.push(body.len());
            body.extend_from_slice(&e.data);
            pad(&mut body);
        }
        body[0..8].copy_from_slice(&(head as u64).to_le_bytes());
        body[8..12].copy_from_slice(MAGIC);
        body[12..16].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        for (i, e) in entries.iter().enumerate() {
            let p = 0x10 + i * 0x20;
            body[p..p + 4].copy_from_slice(&(e.name_raw.len() as u32).to_le_bytes());
            body[p + 4..p + 8].copy_from_slice(&(e.data.len() as u32).to_le_bytes());
            body[p + 8..p + 16].copy_from_slice(&(names[i] as u64).to_le_bytes());
            body[p + 16..p + 24].copy_from_slice(&e.unpacked.to_le_bytes());
            body[p + 24..p + 32].copy_from_slice(&(datas[i] as u64).to_le_bytes());
        }
        body
    }

    pub fn find_dictionary(exe: &[u8], id: u32) -> Option<Vec<u8>> {
        const M: u64 = 65521;
        if exe.len() < DICT_LEN {
            return None;
        }
        let (mut a, mut b) = (1u64, 0u64);
        for &x in &exe[..DICT_LEN] {
            a = (a + x as u64) % M;
            b = (b + a) % M;
        }
        let want_a = (id & 0xffff) as u64;
        let want_b = (id >> 16) as u64;
        let n = DICT_LEN as u64 % M;
        let mut i = 0;
        loop {
            if a == want_a && b == want_b && adler32(&exe[i..i + DICT_LEN]) == id {
                return Some(exe[i..i + DICT_LEN].to_vec());
            }
            if i + DICT_LEN >= exe.len() {
                return None;
            }
            let out = exe[i] as u64;
            let inn = exe[i + DICT_LEN] as u64;
            a = (a + M - out + inn) % M;
            b = (b + M * M - (n * out) % M + a + M - 1) % M;
            i += 1;
        }
    }

    fn memo_file() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("SaveVault").join("ff16_game.txt"))
    }

    fn exe_candidates() -> Vec<PathBuf> {
        let mut out = vec![];
        for var in ["SAVEVAULT_FF16_EXE", "SAVE_EDITOR_FF16_EXE"] {
            if let Some(p) = std::env::var_os(var) {
                out.push(PathBuf::from(p));
            }
        }
        if let Some(m) = memo_file().and_then(|m| std::fs::read_to_string(m).ok()) {
            out.push(PathBuf::from(m.trim()));
        }
        for lib in crate::games::steam_libraries() {
            out.push(lib.join("steamapps").join("common").join("FINAL FANTASY XVI").join("ffxvi.exe"));
        }
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(pf) = std::env::var_os(var) {
                out.push(PathBuf::from(pf).join("Epic Games").join("FINAL FANTASY XVI").join("ffxvi.exe"));
            }
        }
        out
    }

    static FOUND: Mutex<Vec<(u32, Vec<u8>)>> = Mutex::new(Vec::new());

    pub const MISSING: &str = "Les sauvegardes Final Fantasy XVI utilisent un dictionnaire présent dans ffxvi.exe (introuvable dans les dossiers Steam/Epic). Définissez SAVEVAULT_FF16_EXE vers ffxvi.exe.";

    pub fn dictionary(id: u32) -> Result<Vec<u8>, String> {
        if let Some((_, d)) = FOUND
            .lock()
            .map_err(|_| MISSING.to_string())?
            .iter()
            .find(|(i, _)| *i == id)
        {
            return Ok(d.clone());
        }
        for p in exe_candidates() {
            let Ok(exe) = std::fs::read(&p) else { continue };
            if let Some(d) = find_dictionary(&exe, id) {
                if let Some(m) = memo_file() {
                    if let Some(parent) = m.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(&m, p.to_string_lossy().as_bytes());
                }
                if let Ok(mut f) = FOUND.lock() {
                    f.push((id, d.clone()));
                }
                return Ok(d);
            }
        }
        Err(MISSING.into())
    }

    pub fn remember_dictionary(dict: Vec<u8>) {
        let id = adler32(&dict);
        if let Ok(mut f) = FOUND.lock() {
            if !f.iter().any(|(i, _)| *i == id) {
                f.push((id, dict));
            }
        }
    }

    pub fn unpack_with(stored: &[u8], dict: &[u8]) -> Result<Vec<u8>, String> {
        let mut d = stored.to_vec();
        xor(&mut d);
        if d.len() < 8 {
            return Err("Sauvegarde FF16 trop courte".into());
        }
        let id = u32::from_be_bytes(d[0..4].try_into().map_err(|_| "En-tête FF16 invalide".to_string())?);
        if adler32(dict) != id {
            return Err("Dictionnaire FF16 différent".into());
        }
        let mut s = Vec::with_capacity(dict.len() + d.len() + 16);
        for part in dict.chunks(0xffff) {
            s.push(0);
            s.extend_from_slice(&(part.len() as u16).to_le_bytes());
            s.extend_from_slice(&(!(part.len() as u16)).to_le_bytes());
            s.extend_from_slice(part);
        }
        s.extend_from_slice(&d[4..d.len() - 4]);
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(&s[..])
            .read_to_end(&mut out)
            .map_err(|e| format!("Décompression FF16 impossible : {e}"))?;
        if out.len() < dict.len() {
            return Err("Décompression FF16 tronquée".into());
        }
        let out = out.split_off(dict.len());
        let sum = u32::from_be_bytes(d[d.len() - 4..].try_into().map_err(|_| "Checksum FF16 absent".to_string())?);
        if adler32(&out) != sum {
            return Err("Checksum FF16 invalide".into());
        }
        Ok(out)
    }

    pub fn pack_with_id(data: &[u8], id: u32) -> Result<Vec<u8>, String> {
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).map_err(|err| err.to_string())?;
        let body = e.finish().map_err(|err| err.to_string())?;
        let mut out = id.to_be_bytes().to_vec();
        out.extend_from_slice(&body);
        out.extend_from_slice(&adler32(data).to_be_bytes());
        xor(&mut out);
        Ok(out)
    }

    pub fn dictionary_id(stored: &[u8]) -> Option<u32> {
        let mut d = stored.get(0..4)?.to_vec();
        xor(&mut d);
        Some(u32::from_be_bytes(d[..4].try_into().ok()?))
    }

    pub fn chunk(png: &[u8]) -> Option<&[u8]> {
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        let mut i = 8;
        while i + 12 <= png.len() {
            let len = u32::from_be_bytes(png[i..i + 4].try_into().ok()?) as usize;
            let kind = &png[i + 4..i + 8];
            let data = png.get(i + 8..i + 8 + len)?;
            if kind == CHUNK {
                return Some(data);
            }
            i += 12 + len;
        }
        None
    }

    pub fn looks(png: &[u8]) -> bool {
        chunk(png).is_some_and(looks_archive)
    }

    pub fn unpack(png: &[u8], pick: Option<&str>) -> Result<(usize, Vec<String>, Vec<u8>), String> {
        let c = chunk(png).ok_or("Aucune donnée Final Fantasy XVI dans ce PNG")?;
        let all = entries(c)?;
        let i = pick.and_then(|n| all.iter().position(|e| e.name == n)).unwrap_or(0);
        let id = dictionary_id(&all[i].data).ok_or("Entrée FF16 trop courte")?;
        let dict = dictionary(id)?;
        let data = unpack_with(&all[i].data, &dict)?;
        if data.len() as u64 != all[i].unpacked {
            return Err("Taille décompressée FF16 inattendue".into());
        }
        Ok((i, all.iter().map(|e| e.name.clone()).collect(), data))
    }

    pub fn with_crc(data: &[u8]) -> Vec<u8> {
        let mut d = data.to_vec();
        if d.len() > 16 && d[0..4] == 16u32.to_le_bytes() {
            let sum = crc32(&d[16..]);
            d[4..8].copy_from_slice(&sum.to_le_bytes());
        }
        d
    }

    pub fn repack_chunk(c: &[u8], index: usize, data: &[u8]) -> Result<Vec<u8>, String> {
        let mut all = entries(c)?;
        let e = all.get_mut(index).ok_or("Emplacement absent de l'archive FF16")?;
        let id = dictionary_id(&e.data).ok_or("Entrée FF16 invalide")?;
        let data = with_crc(data);
        e.data = pack_with_id(&data, id)?;
        e.unpacked = data.len() as u64;
        Ok(build(&all))
    }
}

// ------------------------------------------------------------------ Kingdom Hearts HD 1.5+2.5 PNG
pub mod khpng {
    pub const CHUNK: [u8; 4] = *b"sqEX";
    const DIR: usize = 0x10;
    const RECORD: usize = 0x158;

    struct Layout {
        count: usize,
        stride: usize,
        save: usize,
        check: fn(&[u8]) -> bool,
    }

    const LAYOUTS: [Layout; 2] = [
        Layout {
            count: 200,
            stride: 0x16C40,
            save: 93_184,
            check: |d| d.len() > 8 && (4..=5).contains(&d[0]) && d[1..4] == [0, 0, 0],
        },
        Layout {
            count: 100,
            stride: 0x10FC0,
            save: 69_568,
            check: |d| d.starts_with(b"KH2J"),
        },
    ];

    pub fn chunk(png: &[u8]) -> Option<&[u8]> {
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        let mut i = 8;
        while i + 12 <= png.len() {
            let len = u32::from_be_bytes(png[i..i + 4].try_into().ok()?) as usize;
            if png[i + 4..i + 8] == CHUNK {
                return png.get(i + 8..i + 8 + len);
            }
            i += 12 + len;
        }
        None
    }

    fn slots(c: &[u8]) -> Option<(&'static Layout, Vec<(usize, String, usize)>)> {
        for l in &LAYOUTS {
            let Some(dir) = c.get(DIR..DIR + l.count * RECORD) else { continue };
            let mut dir = dir.to_vec();
            let key: Vec<u8> = dir[0xE0..0xF0].to_vec();
            for (k, b) in dir[..0xF0].iter_mut().enumerate() {
                *b ^= key[k % 16];
            }
            let base = DIR + l.count * RECORD;
            let mut v = vec![];
            for i in 0..l.count {
                let r = &dir[i * RECORD..(i + 1) * RECORD];
                let len = i32::from_le_bytes(r[0x50..0x54].try_into().ok()?);
                let at = base + i * l.stride;
                if len as usize != l.save || at + l.save > c.len() {
                    continue;
                }
                let end = r[..0x40].iter().position(|&b| b == 0).unwrap_or(0x40);
                let name = String::from_utf8_lossy(&r[..end]).to_string();
                v.push((i, format!("Slot {}: {name}", v.len() + 1), at));
            }
            if v.first().is_some_and(|e| (l.check)(&c[e.2..e.2 + l.save])) {
                return Some((l, v));
            }
        }
        None
    }

    pub fn looks(png: &[u8]) -> bool {
        chunk(png).and_then(slots).is_some()
    }

    pub fn unpack(png: &[u8], pick: Option<&str>) -> Result<(usize, Vec<String>, Vec<u8>), String> {
        let c = chunk(png).ok_or("Aucune donnée Kingdom Hearts dans ce PNG")?;
        let (l, all) = slots(c).ok_or("Aucun slot enregistré dans ce PNG")?;
        let i = pick.and_then(|n| all.iter().position(|e| e.1 == n)).unwrap_or(0);
        let at = all[i].2;
        Ok((i, all.into_iter().map(|e| e.1).collect(), c[at..at + l.save].to_vec()))
    }

    pub fn repack(png: &[u8], slot: usize, data: &[u8]) -> Result<Vec<u8>, String> {
        let c = chunk(png).ok_or("Le PNG a perdu son bloc sqEX")?;
        let (l, all) = slots(c).ok_or("Archive Kingdom Hearts endommagée")?;
        if data.len() != l.save {
            return Err("La sauvegarde Kingdom Hearts doit garder sa taille".into());
        }
        let at = all.get(slot).ok_or("Slot introuvable")?.2;
        let mut out = c.to_vec();
        out[at..at + l.save].copy_from_slice(data);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Final Fantasy Pixel Remaster (Rijndael-256)
pub mod ffpr {
    use base64::Engine;
    use serde_json::Value;
    use std::io::{Read, Write};

    use crate::decoders::common::pointer_escape;

    const PASSWORD: &[u8] = b"TKX73OHHK1qMonoICbpVT0hIDGe7SkW0";
    const SALT: &[u8] = b"71Ba2p0ULBGaE6oJ7TjCqwsls1jBKmRL";
    pub const BOM: &[u8] = b"\xEF\xBB\xBF";
    const NB: usize = 8;
    const NK: usize = 8;
    const NR: usize = 14;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Wrapped(pub Vec<(String, bool)>);

    pub fn as_json(s: &str) -> Option<Value> {
        let t = s.trim_start();
        if !(t.starts_with('{') || t.starts_with('[')) {
            return None;
        }
        serde_json::from_str::<Value>(s).ok().filter(|v| v.is_object() || v.is_array())
    }

    pub fn expand(v: &mut Value, ptr: &str, out: &mut Vec<(String, bool)>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m.iter_mut() {
                    let p = format!("{ptr}/{}", pointer_escape(k));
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

    fn restring(root: &mut Value, list: &[(String, bool)]) -> Result<(), String> {
        let mut order: Vec<&(String, bool)> = list.iter().collect();
        order.sort_by_key(|(p, _)| std::cmp::Reverse(p.matches('/').count()));
        for (p, _) in order {
            let Some(slot) = root.pointer_mut(p) else { continue };
            let text = serde_json::to_string(slot).map_err(|e| e.to_string())?;
            *slot = Value::String(text);
        }
        Ok(())
    }

    fn xtime(a: u8) -> u8 {
        (a << 1) ^ if a & 0x80 != 0 { 0x1B } else { 0 }
    }

    fn gmul(mut a: u8, mut b: u8) -> u8 {
        let mut p = 0;
        while b != 0 {
            if b & 1 != 0 {
                p ^= a;
            }
            a = xtime(a);
            b >>= 1;
        }
        p
    }

    fn sboxes() -> ([u8; 256], [u8; 256]) {
        let mut s = [0u8; 256];
        let mut inv = [0u8; 256];
        for x in 0..256usize {
            let y = if x == 0 {
                0u8
            } else {
                (1..=255u8).find(|&c| gmul(x as u8, c) == 1).unwrap_or(0)
            };
            let mut b = y;
            let mut r = y;
            for _ in 0..4 {
                b = b.rotate_left(1);
                r ^= b;
            }
            let v = r ^ 0x63;
            s[x] = v;
            inv[v as usize] = x as u8;
        }
        (s, inv)
    }

    struct Rijndael256 {
        rk: Vec<[u8; 4]>,
        sb: [u8; 256],
        isb: [u8; 256],
    }

    impl Rijndael256 {
        fn new(key: &[u8; 32]) -> Self {
            let (sb, isb) = sboxes();
            let total = NB * (NR + 1);
            let mut w: Vec<[u8; 4]> = key.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
            let mut rcon = 1u8;
            for i in NK..total {
                let mut t = w[i - 1];
                if i % NK == 0 {
                    t = [sb[t[1] as usize] ^ rcon, sb[t[2] as usize], sb[t[3] as usize], sb[t[0] as usize]];
                    rcon = xtime(rcon);
                } else if i % NK == 4 {
                    t = [sb[t[0] as usize], sb[t[1] as usize], sb[t[2] as usize], sb[t[3] as usize]];
                }
                let p = w[i - NK];
                w.push([p[0] ^ t[0], p[1] ^ t[1], p[2] ^ t[2], p[3] ^ t[3]]);
            }
            Self { rk: w, sb, isb }
        }

        fn add_key(&self, st: &mut [u8; 32], round: usize) {
            for c in 0..NB {
                for r in 0..4 {
                    st[c * 4 + r] ^= self.rk[round * NB + c][r];
                }
            }
        }

        const SHIFT: [usize; 4] = [0, 1, 3, 4];

        fn shift_rows(st: &mut [u8; 32], inverse: bool) {
            let mut out = [0u8; 32];
            for c in 0..NB {
                for r in 0..4 {
                    let from = if inverse {
                        (c + NB - Self::SHIFT[r]) % NB
                    } else {
                        (c + Self::SHIFT[r]) % NB
                    };
                    out[c * 4 + r] = st[from * 4 + r];
                }
            }
            *st = out;
        }

        fn mix(st: &mut [u8; 32], inverse: bool) {
            let m: [u8; 4] = if inverse { [14, 11, 13, 9] } else { [2, 3, 1, 1] };
            for c in 0..NB {
                let col = [st[c * 4], st[c * 4 + 1], st[c * 4 + 2], st[c * 4 + 3]];
                for r in 0..4 {
                    let mut v = 0;
                    for k in 0..4 {
                        v ^= gmul(col[k], m[(k + 4 - r) % 4]);
                    }
                    st[c * 4 + r] = v;
                }
            }
        }

        fn encrypt_block(&self, b: &mut [u8; 32]) {
            self.add_key(b, 0);
            for round in 1..=NR {
                for x in b.iter_mut() {
                    *x = self.sb[*x as usize];
                }
                Self::shift_rows(b, false);
                if round != NR {
                    Self::mix(b, false);
                }
                self.add_key(b, round);
            }
        }

        fn decrypt_block(&self, b: &mut [u8; 32]) {
            self.add_key(b, NR);
            for round in (0..NR).rev() {
                Self::shift_rows(b, true);
                for x in b.iter_mut() {
                    *x = self.isb[*x as usize];
                }
                self.add_key(b, round);
                if round != 0 {
                    Self::mix(b, true);
                }
            }
        }
    }

    fn cipher() -> (Rijndael256, [u8; 32]) {
        let mut dk = [0u8; 64];
        pbkdf2::pbkdf2_hmac::<sha1::Sha1>(PASSWORD, SALT, 10, &mut dk);
        let key: [u8; 32] = dk[..32].try_into().unwrap_or([0; 32]);
        let iv: [u8; 32] = dk[32..].try_into().unwrap_or([0; 32]);
        (Rijndael256::new(&key), iv)
    }

    fn cbc_decrypt(data: &[u8]) -> Option<Vec<u8>> {
        if data.is_empty() || data.len() % 32 != 0 {
            return None;
        }
        let (c, mut prev) = cipher();
        let mut out = Vec::with_capacity(data.len());
        for blk in data.chunks(32) {
            let mut b: [u8; 32] = blk.try_into().ok()?;
            c.decrypt_block(&mut b);
            for i in 0..32 {
                b[i] ^= prev[i];
            }
            prev = blk.try_into().ok()?;
            out.extend_from_slice(&b);
        }
        Some(out)
    }

    fn cbc_encrypt(data: &[u8]) -> Vec<u8> {
        let (c, mut prev) = cipher();
        let mut padded = data.to_vec();
        while padded.len() % 32 != 0 {
            padded.push(0);
        }
        let mut out = Vec::with_capacity(padded.len());
        for blk in padded.chunks(32) {
            let mut b: [u8; 32] = blk.try_into().unwrap_or([0; 32]);
            for i in 0..32 {
                b[i] ^= prev[i];
            }
            c.encrypt_block(&mut b);
            prev = b;
            out.extend_from_slice(&b);
        }
        out
    }

    fn plausible(d: &[u8]) -> bool {
        let t = d.strip_prefix(BOM).unwrap_or(d);
        t.len() >= 64
            && t.len() < (64 << 20)
            && t.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'\r' | b'\n'))
    }

    pub fn open(d: &[u8]) -> Option<(Wrapped, Vec<u8>)> {
        if !plausible(d) {
            return None;
        }
        let t = d.strip_prefix(BOM).unwrap_or(d);
        let b64: Vec<u8> = t.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
        let enc = base64::engine::general_purpose::STANDARD.decode(&b64).ok()?;
        let packed = cbc_decrypt(&enc)?;
        let mut json = Vec::new();
        flate2::read::DeflateDecoder::new(&packed[..]).read_to_end(&mut json).ok()?;
        let text = String::from_utf8(json).ok()?;
        let mut root: Value = serde_json::from_str(&text).ok()?;
        if !root.get("userData").is_some_and(Value::is_string) {
            return None;
        }
        let mut ptrs: Vec<(String, bool)> = vec![];
        let keys: Vec<String> = root.as_object()?.keys().cloned().collect();
        for k in keys {
            let p = format!("/{}", pointer_escape(&k));
            let slot = root.pointer_mut(&p)?;
            if let Value::String(s) = slot {
                if let Some(mut inner) = as_json(s) {
                    expand(&mut inner, &p, &mut ptrs);
                    ptrs.push((p, false));
                    *slot = inner;
                }
            }
        }
        Some((Wrapped(ptrs), serde_json::to_vec_pretty(&root).ok()?))
    }

    pub fn pack(w: &Wrapped, bom: bool, data: &[u8]) -> Result<Vec<u8>, String> {
        let mut root: Value = serde_json::from_slice(data).map_err(|e| format!("JSON invalide : {e}"))?;
        restring(&mut root, &w.0)?;
        let text = serde_json::to_vec(&root).map_err(|e| e.to_string())?;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&text).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        let mut out = if bom { BOM.to_vec() } else { vec![] };
        out.extend_from_slice(base64::engine::general_purpose::STANDARD.encode(cbc_encrypt(&packed)).as_bytes());
        out.extend_from_slice(b"\r\n");
        Ok(out)
    }
}

// ------------------------------------------------------------------ Final Fantasy Resonance
pub mod ffr {
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use sha1::{Digest, Sha1};

    const HEAD: usize = 32;
    const KEY: &[u8; 32] = b"wwrqPkdwzPvgfchQ8kTYHVbn4umTf3d7";

    pub fn looks(d: &[u8]) -> bool {
        d.len() > HEAD && d.starts_with(b"SVHD") && (d.len() - HEAD) % 16 == 0
    }

    pub fn unpack(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if !looks(d) {
            return None;
        }
        let body = &d[HEAD..];
        if Sha1::digest(body).as_slice() != &d[8..28] {
            return None;
        }
        let cipher = aes::Aes256::new(KEY.into());
        let mut plain = body.to_vec();
        for block in plain.chunks_exact_mut(16) {
            cipher.decrypt_block(block.into());
        }
        plain.starts_with(b"GVAS").then(|| (d[..HEAD].to_vec(), plain))
    }

    pub fn pack(head: &[u8], plain: &[u8]) -> Vec<u8> {
        let mut buf = plain.to_vec();
        buf.resize(buf.len().div_ceil(16) * 16, 0);
        let cipher = aes::Aes256::new(KEY.into());
        for block in buf.chunks_exact_mut(16) {
            cipher.encrypt_block(block.into());
        }
        let mut out = head[..HEAD.min(head.len())].to_vec();
        out.resize(HEAD, 0);
        out[8..28].copy_from_slice(&Sha1::digest(&buf));
        out.extend_from_slice(&buf);
        out
    }
}

// ------------------------------------------------------------------ Final Fantasy XV & Forspoken
pub mod ffxv {
    use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};

    const KEY: [u8; 24] = [
        0x54, 0x5f, 0xd4, 0x9b, 0xce, 0x5d, 0xc2, 0x76, 0xa5, 0x1a, 0xcb, 0x86, 0x44, 0x79, 0x1d, 0x6d,
        0xf4, 0xb7, 0xe7, 0xb1, 0x33, 0x0c, 0x3f, 0x1d,
    ];
    pub const FOOTER: usize = 53;

    struct Mt {
        s: [u32; 624],
        i: usize,
    }

    impl Mt {
        fn new(seed: u32) -> Self {
            let mut s = [0u32; 624];
            s[0] = seed;
            for i in 1..624 {
                s[i] = 1_812_433_253u32
                    .wrapping_mul(s[i - 1] ^ (s[i - 1] >> 30))
                    .wrapping_add(i as u32);
            }
            Mt { s, i: 624 }
        }
        fn next(&mut self) -> u32 {
            if self.i >= 624 {
                for k in 0..624 {
                    let y = (self.s[k] & 0x8000_0000) | (self.s[(k + 1) % 624] & 0x7fff_ffff);
                    self.s[k] = self.s[(k + 397) % 624] ^ (y >> 1) ^ if y & 1 != 0 { 0x9908_b0df } else { 0 };
                }
                self.i = 0;
            }
            let mut y = self.s[self.i];
            self.i += 1;
            y ^= y >> 11;
            y ^= (y << 7) & 0x9d2c_5680;
            y ^= (y << 15) & 0xefc6_0000;
            y ^ (y >> 18)
        }
    }

    fn swaps(seed: u32, n: usize) -> Vec<usize> {
        let mut ks = vec![0usize; n];
        let mut mt = Mt::new(seed);
        for i in (2..n).rev() {
            let lim = u32::MAX - (u32::MAX % i as u32);
            loop {
                let v = mt.next();
                if v < lim {
                    ks[i] = (v % i as u32) as usize;
                    break;
                }
            }
        }
        ks
    }

    fn swap_blocks(b: &mut [u8], i: usize, j: usize) {
        if i != j {
            let (lo, hi) = (i.min(j), i.max(j));
            let (a, c) = b.split_at_mut(hi * 16);
            a[lo * 16..lo * 16 + 16].swap_with_slice(&mut c[..16]);
        }
    }

    fn footer_ok(d: &[u8]) -> bool {
        d.len() >= FOOTER + 64
            && (d.len() - FOOTER) % 16 == 0
            && d[d.len() - 1] == 2
            && d[d.len() - 17..d.len() - 1].iter().all(|&b| b == 0)
    }

    pub fn decrypt_with(key: &[u8; 24], d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if !footer_ok(d) {
            return None;
        }
        let (body, foot) = d.split_at(d.len() - FOOTER);
        let iv: [u8; 16] = foot[..16].try_into().ok()?;
        let tweak = &foot[16..32];
        let seed = u32::from_le_bytes(foot[32..36].try_into().ok()?);
        let mut b: Vec<u8> = body
            .iter()
            .enumerate()
            .map(|(i, &x)| x.wrapping_sub(tweak[i & 15]))
            .collect();
        let n = b.len() / 16;
        let ks = swaps(seed, n);
        for i in 1..n {
            swap_blocks(&mut b, i, ks[i]);
        }
        let plain = cbc::Decryptor::<aes::Aes192>::new(&(*key).into(), &iv.into())
            .decrypt_padded_mut::<NoPadding>(&mut b)
            .ok()?
            .to_vec();
        Some((plain, foot.to_vec()))
    }

    pub fn encrypt_with(key: &[u8; 24], plain: &[u8], foot: &[u8]) -> Result<Vec<u8>, String> {
        if plain.len() % 16 != 0 || foot.len() != FOOTER {
            return Err("La sauvegarde Final Fantasy XV doit rester multiple de 16 octets".into());
        }
        let iv: [u8; 16] = foot[..16].try_into().map_err(|_| "IV FFXV invalide".to_string())?;
        let tweak = &foot[16..32];
        let seed = u32::from_le_bytes(foot[32..36].try_into().map_err(|_| "Seed FFXV invalide".to_string())?);
        let mut b = cbc::Encryptor::<aes::Aes192>::new(&(*key).into(), &iv.into())
            .encrypt_padded_vec_mut::<NoPadding>(plain);
        let n = b.len() / 16;
        let ks = swaps(seed, n);
        for i in (1..n).rev() {
            swap_blocks(&mut b, i, ks[i]);
        }
        for (i, x) in b.iter_mut().enumerate() {
            *x = x.wrapping_add(tweak[i & 15]);
        }
        b.extend_from_slice(foot);
        Ok(b)
    }

    pub fn decrypt(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let (plain, foot) = decrypt_with(&KEY, d)?;
        let le = |at: usize| u32::from_le_bytes(plain[at..at + 4].try_into().unwrap_or([0; 4])) as usize;
        (le(4) == 4 && le(8) == 0 && le(12) < plain.len()).then_some((plain, foot))
    }

    pub fn encrypt(plain: &[u8], foot: &[u8]) -> Result<Vec<u8>, String> {
        encrypt_with(&KEY, plain, foot)
    }
}

pub mod forspoken {
    use md5::{Digest, Md5};

    const KEY: [u8; 24] = [
        0xEE, 0xD1, 0x9D, 0xE5, 0x59, 0x07, 0xDA, 0xC3, 0x64, 0x94, 0x66, 0xB4, 0x31, 0x0E, 0xE4, 0x79,
        0x29, 0xB9, 0x3F, 0xFA, 0x09, 0x9D, 0x4F, 0x9E,
    ];

    fn payload(d: &[u8]) -> Option<&[u8]> {
        let size = u64::from_le_bytes(d.get(40..48)?.try_into().ok()?) as usize;
        d.get(48..48usize.checked_add(size)?)
    }

    pub fn looks(d: &[u8]) -> bool {
        payload(d).is_some_and(|p| !p.is_empty() && Md5::digest(p)[..] == d[24..40])
    }

    pub fn decrypt(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let (plain, foot) = super::ffxv::decrypt_with(&KEY, d)?;
        looks(&plain).then_some((plain, foot))
    }

    pub fn encrypt(plain: &[u8], foot: &[u8]) -> Result<Vec<u8>, String> {
        let mut d = plain.to_vec();
        let sum = Md5::digest(payload(&d).ok_or("La sauvegarde Forspoken a perdu son corps")?);
        d[24..40].copy_from_slice(&sum);
        super::ffxv::encrypt_with(&KEY, &d, foot)
    }
}

// ------------------------------------------------------------------ Dragon Quest XI S & Builders 2
pub mod dq11 {
    use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};

    use crate::decoders::common::crc32;

    const KEY: &[u8; 32] = b"C5VbD9SJxe4FhK7wnWxy_LVSuHfbQjAU";

    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn crc_ok(plain: &[u8]) -> bool {
        let n = plain.len();
        if n < 32 || !plain.starts_with(b"SQEX") {
            return false;
        }
        match (u32_at(plain, n - 16), u32_at(plain, n - 12)) {
            (Some(size), Some(crc)) => (size as usize) <= n - 16 && crc32(&plain[..size as usize]) == crc,
            _ => false,
        }
    }

    pub fn unpack(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if d.len() < 40 || (d.len() - 8) % 16 != 0 {
            return None;
        }
        let cipher = aes::Aes256::new(GenericArray::from_slice(KEY));
        let mut plain = d[8..].to_vec();
        for blk in plain.chunks_exact_mut(16) {
            cipher.decrypt_block(GenericArray::from_mut_slice(blk));
        }
        crc_ok(&plain).then(|| (d[..8].to_vec(), plain))
    }

    pub fn fix(d: &mut [u8]) {
        let n = d.len();
        if n >= 32 {
            if let Some(size) = u32_at(d, n - 16) {
                if (size as usize) <= n - 16 {
                    let c = crc32(&d[..size as usize]);
                    d[n - 12..n - 8].copy_from_slice(&c.to_le_bytes());
                }
            }
        }
    }

    pub fn pack(plain: &[u8], header: &[u8]) -> Result<Vec<u8>, String> {
        let mut p = plain.to_vec();
        fix(&mut p);
        let cipher = aes::Aes256::new(GenericArray::from_slice(KEY));
        for blk in p.chunks_exact_mut(16) {
            cipher.encrypt_block(GenericArray::from_mut_slice(blk));
        }
        let mut out = header.to_vec();
        out.extend_from_slice(&p);
        Ok(out)
    }
}

pub mod dqb2 {
    use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
    use std::io::{Read, Write};

    const HEADER: usize = 0x2A444;
    const MAX_PLAIN: u64 = 64 << 20;

    pub fn looks(d: &[u8]) -> bool {
        let texty = d.iter().take(256).all(|b| matches!(b, 9 | 10 | 13 | 0x20..=0x7E))
            || d.starts_with(&[0xEF, 0xBB, 0xBF]);
        d.len() > 0x55B9A0 && d.len() < (32 << 20) && !texty && (1..=99).contains(&d[0x6A9CF])
    }

    pub fn unpack(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if d.len() < HEADER + 8 || !d.starts_with(b"aerC") || d[HEADER] != 0x78 {
            return None;
        }
        let mut plain = Vec::new();
        ZlibDecoder::new(&d[HEADER..]).take(MAX_PLAIN).read_to_end(&mut plain).ok()?;
        looks(&plain).then(|| (d[..HEADER].to_vec(), plain))
    }

    pub fn pack(plain: &[u8], header: &[u8]) -> Result<Vec<u8>, String> {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(plain).map_err(|e| e.to_string())?;
        let body = z.finish().map_err(|e| e.to_string())?;
        let mut out = header.to_vec();
        out.extend_from_slice(&body);
        if out.len() >= 0x14 {
            let n = out.len() as u32;
            out[0x10..0x14].copy_from_slice(&n.to_le_bytes());
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Persona 3 Reload & Persona 5 Royal
pub mod p3r {
    const KEY: &[u8] = b"ae5zeitaix1joowooNgie3fahP5Ohph";
    pub const STEAM_MAGIC: [u8; 4] = [0x15, 0x00, 0x65, 0x0b];

    fn permute(v: u8) -> u8 {
        ((v >> 4) & 0x03) | ((v & 0x03) << 4) | (v & 0xcc)
    }

    pub fn steam_decrypt(data: &[u8]) -> Option<Vec<u8>> {
        if !data.starts_with(&STEAM_MAGIC) {
            return None;
        }
        let plain: Vec<u8> = data
            .iter()
            .enumerate()
            .map(|(i, b)| permute(b ^ KEY[i % KEY.len()]))
            .collect();
        plain.starts_with(b"GVAS").then_some(plain)
    }

    pub fn steam_encrypt(plain: &[u8]) -> Vec<u8> {
        plain
            .iter()
            .enumerate()
            .map(|(i, b)| permute(*b) ^ KEY[i % KEY.len()])
            .collect()
    }
}

pub mod p5r {
    use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};

    use crate::decoders::common::crc32_bzip2;

    const KEY: [u8; 32] = [
        0xde, 0x53, 0x99, 0x4b, 0x49, 0x18, 0x4a, 0x83, 0x8e, 0xb6, 0x40, 0xb8, 0x73, 0xb2, 0x03, 0x7e,
        0xf3, 0x57, 0x9f, 0x12, 0x29, 0xad, 0x43, 0xd3, 0x95, 0x41, 0x95, 0x0b, 0x7c, 0x81, 0x24, 0x5d,
    ];

    fn u32_at(d: &[u8], o: usize) -> usize {
        u32::from_le_bytes(d[o..o + 4].try_into().unwrap_or([0; 4])) as usize
    }
    fn u16_at(d: &[u8], o: usize) -> usize {
        u16::from_le_bytes(d[o..o + 2].try_into().unwrap_or([0; 2])) as usize
    }
    fn align16(v: usize) -> usize {
        (v + 15) & !15
    }
    fn iv(d: &[u8]) -> [u8; 16] {
        d[0x10..0x20].try_into().unwrap_or([0; 16])
    }

    fn plain(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() < 0x40 || !d.starts_with(b"DATA") || (d.len() - 0x20) % 16 != 0 {
            return None;
        }
        if crc32_bzip2(&d[8..]) != u32_at(d, 4) as u32 {
            return None;
        }
        let mut out = d.to_vec();
        if u32_at(d, 12) >> 31 == 1 {
            let mut c = cbc::Decryptor::<aes::Aes256>::new(&KEY.into(), &iv(d).into());
            for b in out[0x20..].chunks_exact_mut(16) {
                c.decrypt_block_mut(b.into());
            }
        }
        Some(out)
    }

    pub fn unpack(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        let p = plain(d)?;
        let (hs, hsc, ds, dsc, flags) = (
            u16_at(&p, 0x20),
            u16_at(&p, 0x22),
            u32_at(&p, 0x24),
            u32_at(&p, 0x28),
            u32_at(&p, 0x2C),
        );
        let at = align16(if flags & 1 != 0 { hsc } else { hs });
        if at < 0x40 || at > p.len() {
            return None;
        }
        let data = if flags & 2 != 0 {
            let raw = p.get(at..at + dsc)?;
            let mut out = Vec::with_capacity(ds.min(64 << 20));
            std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(raw), &mut out).ok()?;
            out
        } else {
            p.get(at..at + ds)?.to_vec()
        };
        if data.len() != ds || crc32_bzip2(&data) != u32_at(&p, 0x30) as u32 {
            return None;
        }
        Some((p[..at].to_vec(), data))
    }

    pub fn pack(head: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
        if head.len() < 0x40 {
            return Err("En-tête P5R trop court".into());
        }
        let mut out = head.to_vec();
        let flags = u32_at(head, 0x2C);
        out[0x24..0x28].copy_from_slice(&(data.len() as u32).to_le_bytes());
        out[0x30..0x34].copy_from_slice(&crc32_bzip2(data).to_le_bytes());
        let body = if flags & 2 != 0 {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
            std::io::Write::write_all(&mut z, data).map_err(|e| e.to_string())?;
            let z = z.finish().map_err(|e| e.to_string())?;
            out[0x28..0x2C].copy_from_slice(&(z.len() as u32).to_le_bytes());
            z
        } else {
            data.to_vec()
        };
        out.extend_from_slice(&body);
        out.resize(align16(out.len()), 0);
        if u32_at(head, 12) >> 31 == 1 {
            let mut c = cbc::Encryptor::<aes::Aes256>::new(&KEY.into(), &iv(head).into());
            for b in out[0x20..].chunks_exact_mut(16) {
                c.encrypt_block_mut(b.into());
            }
        }
        let sum = crc32_bzip2(&out[8..]);
        out[4..8].copy_from_slice(&sum.to_le_bytes());
        Ok(out)
    }
}

// ------------------------------------------------------------------ Trails to Azure & Trails in the Sky 1st
pub mod ao {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
    use sha2::{Digest, Sha256};

    pub const SIZE: usize = 0x2643C;
    pub const CLE_SIZE: usize = 0x27448;
    const SCENE: (usize, usize) = (0x4B64, 0x4B68);
    const ACTORS: (usize, usize) = (0x4C04, 0x4C10);
    const ACTOR_SIZE: (usize, usize) = (0x2A0, 0x2C0);
    const THREAD_SIZE: (usize, usize) = (0xA0, 0xA8);
    const TAIL: (usize, usize) = (0x19C04, 0x1AC10);

    fn sums(d: &[u8]) -> (u32, u32) {
        let n = (d.len() - 8) / 4;
        let total = d[..n * 4]
            .chunks_exact(4)
            .fold(0u32, |a, w| a.wrapping_add(u32::from_le_bytes([w[0], w[1], w[2], w[3]])));
        (total, 0u32.wrapping_sub(n as u32).wrapping_sub(total))
    }

    pub fn fix_sums(d: &mut [u8]) {
        if d.len() == SIZE {
            let (a, b) = sums(d);
            let n = d.len();
            d[n - 8..n - 4].copy_from_slice(&a.to_le_bytes());
            d[n - 4..].copy_from_slice(&b.to_le_bytes());
        }
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() == SIZE && {
            let (a, b) = sums(d);
            d[SIZE - 8..SIZE - 4] == a.to_le_bytes() && d[SIZE - 4..] == b.to_le_bytes()
        }
    }

    fn digest() -> [u8; 32] {
        let mut d = b"5e84w@ypz p@kgpg te".to_vec();
        for _ in 0..3 {
            d = Sha256::digest(&d).to_vec();
        }
        d.try_into().unwrap_or([0; 32])
    }

    fn threads() -> impl Iterator<Item = (usize, usize)> {
        std::iter::once(SCENE).chain((0..128).flat_map(|a| {
            (0..4).map(move |t| {
                (
                    ACTORS.0 + a * ACTOR_SIZE.0 + 0x20 + t * THREAD_SIZE.0,
                    ACTORS.1 + a * ACTOR_SIZE.1 + 0x20 + t * THREAD_SIZE.1,
                )
            })
        }))
    }

    fn cle_to_nisa(p: &[u8]) -> Vec<u8> {
        let mut r = vec![0u8; SIZE];
        r[..SCENE.0].copy_from_slice(&p[..SCENE.0]);
        for a in 0..128 {
            let (n, c) = (ACTORS.0 + a * ACTOR_SIZE.0, ACTORS.1 + a * ACTOR_SIZE.1);
            r[n..n + 0x20].copy_from_slice(&p[c..c + 0x20]);
        }
        for (n, c) in threads() {
            r[n..n + 0x3C].copy_from_slice(&p[c..c + 0x3C]);
            r[n + 0x3C..n + 0x96].copy_from_slice(&p[c + 0x40..c + 0x9A]);
        }
        r[TAIL.0..SIZE - 8].copy_from_slice(&p[TAIL.1..CLE_SIZE - 8]);
        fix_sums(&mut r);
        r
    }

    fn nisa_to_cle(d: &[u8], original: &[u8]) -> Vec<u8> {
        let mut r = original.to_vec();
        r[..SCENE.0].copy_from_slice(&d[..SCENE.0]);
        for a in 0..128 {
            let (n, c) = (ACTORS.0 + a * ACTOR_SIZE.0, ACTORS.1 + a * ACTOR_SIZE.1);
            r[c..c + 0x20].copy_from_slice(&d[n..n + 0x20]);
        }
        for (n, c) in threads() {
            r[c..c + 0x3C].copy_from_slice(&d[n..n + 0x3C]);
            r[c + 0x40..c + 0x9A].copy_from_slice(&d[n + 0x3C..n + 0x96]);
        }
        r[TAIL.1..CLE_SIZE - 8].copy_from_slice(&d[TAIL.0..SIZE - 8]);
        r
    }

    pub fn unzstd(d: &[u8]) -> Option<Vec<u8>> {
        if d.get(..4)? != [0x28, 0xB5, 0x2F, 0xFD] {
            return None;
        }
        let plain = zstd::stream::decode_all(d).ok()?;
        looks(&plain).then_some(plain)
    }

    pub fn zstd_pack(plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut p = plain.to_vec();
        fix_sums(&mut p);
        zstd::stream::encode_all(&p[..], 3).map_err(|e| e.to_string())
    }

    pub fn uncle(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if d.len() != ((CLE_SIZE + 4) / 16 + 1) * 16 {
            return None;
        }
        let dg = digest();
        let plain = cbc::Decryptor::<aes::Aes128>::new((&dg[..16]).into(), (&dg[16..]).into())
            .decrypt_padded_vec_mut::<Pkcs7>(d)
            .ok()?;
        let declared = u32::from_le_bytes(plain.get(..4)?.try_into().ok()?) as usize;
        if declared != CLE_SIZE || plain.len() != CLE_SIZE + 4 {
            return None;
        }
        let payload = plain[4..].to_vec();
        Some((cle_to_nisa(&payload), payload))
    }

    pub fn cle_pack(plain: &[u8], original: &[u8]) -> Result<Vec<u8>, String> {
        if plain.len() != SIZE || original.len() != CLE_SIZE {
            return Err("La sauvegarde Trails to Azure doit garder sa taille".into());
        }
        let payload = nisa_to_cle(plain, original);
        let mut buf = (CLE_SIZE as u32).to_le_bytes().to_vec();
        buf.extend_from_slice(&payload);
        let dg = digest();
        Ok(cbc::Encryptor::<aes::Aes128>::new((&dg[..16]).into(), (&dg[16..]).into())
            .encrypt_padded_vec_mut::<Pkcs7>(&buf))
    }
}

pub mod sky1st {
    const SPAN: usize = 0x1F3FFC;

    fn crc32_raw(seed: u32, d: &[u8]) -> u32 {
        let mut c = seed;
        for &b in d {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 == 0 { c >> 1 } else { 0xEDB8_8320 ^ (c >> 1) };
            }
        }
        c
    }

    fn crc(d: &[u8]) -> u32 {
        crc32_raw(SPAN as u32, &d[0x0C..0x0C + SPAN])
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() >= 0x0C + SPAN && crc(d).to_le_bytes() == d[8..12]
    }

    pub fn fix(d: &mut [u8]) {
        if d.len() >= 0x0C + SPAN {
            let c = crc(d);
            d[8..12].copy_from_slice(&c.to_le_bytes());
        }
    }
}

// ------------------------------------------------------------------ Sword Art Online: Fatal Bullet
pub mod saofb {
    use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
    use hmac::{Hmac, Mac};
    use sha1::Sha1;
    use std::collections::HashMap;
    use std::sync::OnceLock;

    use crate::decoders::common::find_bytes;

    const KEY: &[u8; 32] = b"A3fzg98u0cPO4dgrnjE0o78ie43g75w2";
    const HMAC_KEY: &[u8] = b"1FB00CC8D8D94CD0A94C847C2F04A921";
    const MARK: [u8; 8] = [0, 0, 0, 0, 20, 0, 0, 0];
    const MAX_CHIP: u8 = 60;

    fn names() -> &'static HashMap<&'static str, &'static str> {
        static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
        T.get_or_init(|| {
            include_str!("saofb_items.tsv")
                .lines()
                .filter_map(|l| l.split_once('\t'))
                .collect()
        })
    }

    fn code_lens() -> &'static [usize] {
        static T: OnceLock<Vec<usize>> = OnceLock::new();
        T.get_or_init(|| {
            let mut v: Vec<usize> = names().keys().map(|k| k.len()).collect();
            v.sort_unstable();
            v.dedup();
            v
        })
    }

    fn may_be_known(len: usize, first: u8) -> bool {
        static FIRST: OnceLock<[bool; 256]> = OnceLock::new();
        let firsts = FIRST.get_or_init(|| {
            let mut t = [false; 256];
            names().keys().filter_map(|k| k.bytes().next()).for_each(|b| t[usize::from(b)] = true);
            t
        });
        firsts[usize::from(first)] && code_lens().binary_search(&len).is_ok()
    }

    fn holds_a_code(skip: &[u8]) -> bool {
        code_lens()
            .iter()
            .any(|&n| skip.windows(n).any(|w| std::str::from_utf8(w).is_ok_and(|s| names().contains_key(s))))
    }

    fn u32_at(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn code_at(d: &[u8], at: usize) -> Option<(&str, usize)> {
        let len = u32_at(d, at)? as usize;
        if !(4..=64).contains(&len) {
            return None;
        }
        let raw = d.get(at + 4..at + 4 + len)?;
        if *raw.last()? != 0 {
            return None;
        }
        let s = std::str::from_utf8(&raw[..len - 1]).ok()?;
        s.is_ascii().then_some((s, at + 4 + len))
    }

    fn valid_slot(d: &[u8], base: usize) -> bool {
        let chips = base + 4 + 0x23;
        if chips + 40 > d.len() {
            return false;
        }
        if let Some(q) = u32_at(d, base) {
            if (4..=64).contains(&q) {
                if let Some((c, _)) = code_at(d, base) {
                    if names().contains_key(c) {
                        return false;
                    }
                }
            }
        }
        if (0..8).any(|i| d[chips + i * 5] > MAX_CHIP) {
            return false;
        }
        !holds_a_code(&d[base + 4..chips])
    }

    fn count_slots(d: &[u8]) -> usize {
        let mut start = find_bytes(d, &[0xff; 16]).unwrap_or(0);
        if start < 0x20000 {
            start = 0x20000;
        }
        let end_zero = |from: usize| find_bytes(&d[from..], &[0; 0x30]).map_or(d.len(), |p| from + p);
        let mut first = None;
        let mut p = start;
        while p + 8 < d.len() {
            let w = u64::from_le_bytes(d[p..p + 8].try_into().unwrap_or([0; 8]));
            if w == 0 {
                p += 8;
                continue;
            }
            if (w >> 24) & 0xFF != 0 {
                p += 3;
                continue;
            }
            let len = w as u32;
            if !(4..=64).contains(&len) || !may_be_known(len as usize - 1, d[p + 4]) {
                p += 1;
                continue;
            }
            if let Some((c, _)) = code_at(d, p) {
                if names().contains_key(c) {
                    first = Some(p);
                    break;
                }
            }
            p += 1;
        }
        let Some(first) = first else { return 0 };
        let end = end_zero(first);
        let mut pos = start;
        let mut count = 0usize;
        while pos + 4 < end {
            if d[pos + 3] != 0 {
                pos += 3;
                continue;
            }
            let Some((code, base)) = code_at(&d[..end], pos) else {
                pos += 1;
                continue;
            };
            if !names().contains_key(code) {
                pos += 1;
                continue;
            }
            let cat = code.as_bytes()[0];
            let body = match cat {
                b'W' | b'C' | b'B' => 71,
                b'A' => 51,
                b'M' => 9,
                _ => {
                    pos += 1;
                    continue;
                }
            };
            if base + body > d.len() || (body >= 51 && !valid_slot(d, base)) {
                pos += 1;
                continue;
            }
            count += 1;
            if count >= 3 {
                return count;
            }
            pos = base + body;
        }
        count
    }

    pub fn looks(d: &[u8]) -> bool {
        d.len() >= 0x20100 && count_slots(d) >= 3
    }

    pub fn unpack(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if d.len() < 0x20100 || d.len() > (64 << 20) {
            return None;
        }
        let n = d.len() / 16 * 16;
        let c = aes::Aes256::new(GenericArray::from_slice(KEY));
        let mut plain = d[..n].to_vec();
        for blk in plain.chunks_exact_mut(16) {
            c.decrypt_block(GenericArray::from_mut_slice(blk));
        }
        looks(&plain).then(|| (d[n..].to_vec(), plain))
    }

    pub fn pack(plain: &[u8], tail: &[u8]) -> Result<Vec<u8>, String> {
        let mut p = plain.to_vec();
        let from = p.len().saturating_sub(0x1000);
        if let Some(i) = p[from..].windows(8).position(|w| w == MARK) {
            let cut = from + i + 4;
            if p.len() - cut == 24 {
                let mut m = <Hmac<Sha1> as Mac>::new_from_slice(HMAC_KEY).map_err(|e| e.to_string())?;
                m.update(&p[..cut]);
                let sum = m.finalize().into_bytes();
                p[cut + 4..].copy_from_slice(&sum);
            }
        }
        let c = aes::Aes256::new(GenericArray::from_slice(KEY));
        for blk in p.chunks_exact_mut(16) {
            c.encrypt_block(GenericArray::from_mut_slice(blk));
        }
        p.extend_from_slice(tail);
        Ok(p)
    }
}

// ------------------------------------------------------------------ RGG Studio (Dragon Engine)
pub mod rgg {
    use crate::decoders::common::{adler0, crc32};

    pub const KEYS: [(&str, &[u8]); 6] = [
        ("Kiwami 2, Like a Dragon, Infinite Wealth, Kiwami 3, Pirate Yakuza", b"STarYZgr3DL11"),
        ("Like a Dragon (GOG)", b"r3DL11STarYZg"),
        ("Yakuza 6", b"VI3rbPckNsea7JOUMrgT"),
        ("Judgment", b"OphYnzbPoV5lj"),
        ("Lost Judgment, Gaiden", b"jKMQEv7S4l9hd"),
        ("Ishin", b"fuEw5rWN8MBS"),
    ];
    const ISHIN: usize = 5;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Check {
        Crc32,
        Adler0,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Wrap {
        pub key: u8,
        pub check: Check,
        pub trailer: Option<[u8; 16]>,
    }

    fn xor(d: &[u8], key: &[u8]) -> Vec<u8> {
        let mut out = d.to_vec();
        for c in out.chunks_mut(key.len()) {
            c.iter_mut().zip(key).for_each(|(b, k)| *b ^= k);
        }
        out
    }

    fn sum(check: Check, d: &[u8]) -> u32 {
        match check {
            Check::Crc32 => crc32(d),
            Check::Adler0 => adler0(d),
        }
    }

    fn plausible(key: usize, first: &[u8]) -> bool {
        match key {
            ISHIN => first.len() >= 4 && first[1..4] == [0, 0, 0],
            _ => first.starts_with(b"{\"") || matches!(first.first(), Some(0x80..=0x8F | 0xDE | 0xDF)),
        }
    }

    pub fn decrypt(d: &[u8]) -> Option<(Wrap, Vec<u8>)> {
        if d.len() < 32 {
            return None;
        }
        for (k, (_, key)) in KEYS.iter().enumerate() {
            let first = xor(&d[..4], key);
            if !plausible(k, &first) {
                continue;
            }
            let tail = if k == ISHIN { 16 } else { 4 };
            let body = &d[..d.len() - tail];
            let stored = if k == ISHIN {
                &d[d.len() - 8..d.len() - 4]
            } else {
                &d[d.len() - 4..]
            };
            let stored = u32::from_le_bytes(stored.try_into().ok()?);
            let plain = xor(body, key);
            for check in [Check::Crc32, Check::Adler0] {
                if sum(check, &plain) == stored {
                    let trailer = (k == ISHIN).then(|| d[d.len() - 16..].try_into().unwrap_or([0; 16]));
                    return Some((Wrap { key: k as u8, check, trailer }, plain));
                }
            }
        }
        None
    }

    pub fn encrypt(w: &Wrap, plain: &[u8]) -> Vec<u8> {
        let key = KEYS[w.key as usize].1;
        let mut out = xor(plain, key);
        let s = sum(w.check, plain).to_le_bytes();
        match w.trailer {
            Some(mut t) => {
                t[8..12].copy_from_slice(&s);
                out.extend_from_slice(&t);
            }
            None => out.extend_from_slice(&s),
        }
        out
    }

    pub fn games(w: &Wrap) -> &'static str {
        KEYS[w.key as usize].0
    }
}

// ------------------------------------------------------------------ FANTASIAN Neo Dimension
pub mod fantasian {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
    use base64::Engine;
    use serde_json::{Map, Value};

    use crate::decoders::common::find_bytes;

    const KEY: &[u8; 16] = b"yrhWj8EiU83kXupm";
    const IV: &[u8; 16] = b"Nq4G3pTQFLTCeiB7";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Record {
        pub name: String,
        pub span: (usize, usize),
        pub escaped_slash: bool,
        pub merged: bool,
    }

    fn decrypt(d: &[u8]) -> Option<Vec<u8>> {
        cbc::Decryptor::<aes::Aes128>::new(KEY.into(), IV.into())
            .decrypt_padded_vec_mut::<Pkcs7>(d)
            .ok()
    }

    fn encrypt(d: &[u8]) -> Vec<u8> {
        cbc::Encryptor::<aes::Aes128>::new(KEY.into(), IV.into()).encrypt_padded_vec_mut::<Pkcs7>(d)
    }

    fn spans(text: &str) -> Vec<(usize, usize, bool)> {
        let b = text.as_bytes();
        let mut out = vec![];
        let mut from = 0;
        while let Some(i) = text[from..].find("encryptedString") {
            let mut p = from + i + "encryptedString".len();
            while p < b.len() && matches!(b[p], b'\\' | b'"' | b':' | b' ' | b'\t' | b'\r' | b'\n') {
                p += 1;
            }
            let start = p;
            let mut escaped = false;
            while p < b.len() {
                match b[p] {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' | b'=' => p += 1,
                    b'\\' if b.get(p + 1) == Some(&b'/') => {
                        escaped = true;
                        p += 2;
                    }
                    _ => break,
                }
            }
            out.push((start, p, escaped));
            from = p;
        }
        out
    }

    fn py_string(s: &str, out: &mut String) {
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                    let mut buf = [0u16; 2];
                    for u in c.encode_utf16(&mut buf) {
                        out.push_str(&format!("\\u{:04x}", u));
                    }
                }
                c => out.push(c),
            }
        }
        out.push('"');
    }

    fn py_dump(keys: &[String], values: &[String]) -> String {
        let mut out = String::from("{\n    \"keys\": [");
        for (i, k) in keys.iter().enumerate() {
            out.push_str(if i == 0 { "\n        " } else { ",\n        " });
            py_string(k, &mut out);
        }
        out.push_str(if keys.is_empty() { "],\n    \"values\": [" } else { "\n    ],\n    \"values\": [" });
        for (i, v) in values.iter().enumerate() {
            out.push_str(if i == 0 { "\n        " } else { ",\n        " });
            py_string(v, &mut out);
        }
        out.push_str(if values.is_empty() { "]\n}" } else { "\n    ]\n}" });
        out
    }

    fn pairs(plain: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
        let v: Value = serde_json::from_slice(plain).ok()?;
        let strs = |k: &str| -> Option<Vec<String>> {
            v.get(k)?
                .as_array()?
                .iter()
                .map(|x| x.as_str().map(String::from))
                .collect()
        };
        let (k, vals) = (strs("keys")?, strs("values")?);
        (k.len() == vals.len()).then_some((k, vals))
    }

    pub fn looks(d: &[u8]) -> bool {
        d.first() == Some(&b'{')
            && d.len() < (64 << 20)
            && find_bytes(d, b"encryptedString").is_some()
            && find_bytes(d, b"dataString").is_some()
    }

    pub fn records(d: &[u8]) -> Option<Vec<Record>> {
        let text = std::str::from_utf8(d).ok()?;
        let root: Value = serde_json::from_str(text).ok()?;
        let inner: Value = serde_json::from_str(root.get("dataString")?.as_str()?).ok()?;
        let recs = inner.get("records")?.as_array()?;
        let found = spans(text);
        if found.len() != recs.len() {
            return None;
        }
        let mut out = vec![];
        for (i, (r, &(a, b, esc))) in recs.iter().zip(&found).enumerate() {
            let enc = r.get("encryptedString")?.as_str()?;
            if text[a..b].replace("\\/", "/") != enc {
                return None;
            }
            let name = r
                .get("path")
                .and_then(|p| p.as_str())
                .map(String::from)
                .unwrap_or_else(|| format!("record {i}"));
            out.push(Record {
                name,
                span: (a, b),
                escaped_slash: esc,
                merged: false,
            });
        }
        Some(out)
    }

    pub fn open(d: &[u8], mut r: Record) -> Option<(Record, Vec<u8>)> {
        let text = std::str::from_utf8(d).ok()?;
        let enc = text[r.span.0..r.span.1].replace("\\/", "/");
        if enc.is_empty() {
            return Some((r, vec![]));
        }
        let plain = decrypt(&base64::engine::general_purpose::STANDARD.decode(enc).ok()?)?;
        if let Some((k, v)) = pairs(&plain) {
            if py_dump(&k, &v).as_bytes() == plain {
                let mut obj = Map::new();
                for (k, v) in k.into_iter().zip(v) {
                    obj.insert(k, Value::String(v));
                }
                if obj.len() == pairs(&plain)?.0.len() {
                    r.merged = true;
                    return Some((r, serde_json::to_vec_pretty(&Value::Object(obj)).ok()?));
                }
            }
        }
        Some((r, plain))
    }

    pub fn close(d: &[u8], r: &Record, shown: &[u8]) -> Result<Vec<u8>, String> {
        let plain = if r.merged {
            let v: Value = serde_json::from_slice(shown).map_err(|e| format!("JSON invalide : {e}"))?;
            let obj = v.as_object().ok_or("La sauvegarde Fantasian doit rester un objet JSON")?;
            let mut keys = vec![];
            let mut values = vec![];
            for (k, v) in obj {
                keys.push(k.clone());
                values.push(
                    v.as_str()
                        .map(String::from)
                        .ok_or_else(|| format!("{k} doit rester une chaîne de texte"))?,
                );
            }
            py_dump(&keys, &values).into_bytes()
        } else {
            shown.to_vec()
        };
        let mut enc = base64::engine::general_purpose::STANDARD.encode(encrypt(&plain));
        if r.escaped_slash {
            enc = enc.replace('/', "\\/");
        }
        Ok([&d[..r.span.0], enc.as_bytes(), &d[r.span.1..]].concat())
    }
}
