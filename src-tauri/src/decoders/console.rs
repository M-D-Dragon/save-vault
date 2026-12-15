//! Conteneurs et images mémoires consoles (PlayStation 1/2, PS3 .psv, Action Replay .max LZARI,
//! CodeBreaker .cbs RC4, Sega Saturn, Dreamcast VMU/DCI, DeSmuME .dsv, .hack//DOTHACK).
//! Commentaires et messages d'erreur en français ; aucune panique sur données externes.

// ------------------------------------------------------------------ .hack PS2 system sync
pub mod dothack {
    const SIZES: [usize; 2] = [0x8530, 0x8d84];
    const PARTY: usize = 0x7496;

    fn slot_number(name: &str) -> Option<usize> {
        let n = name.rsplit('/').next()?;
        let digits = n.strip_prefix("dhdata")?;
        let k: usize = digits.parse().ok()?;
        (1..=12).contains(&k).then_some(k)
    }

    pub fn is_slot_file(name: &str) -> bool {
        slot_number(name).is_some()
    }

    pub fn is_system_file(name: &str) -> bool {
        name.rsplit('/').next().is_some_and(|n| n.ends_with("DOTHACK"))
    }

    pub fn system_after(name: &str, sys: &[u8], slot: &[u8]) -> Option<Vec<u8>> {
        let k = slot_number(name)?;
        if sys.len() < 12 * 0x1c || !SIZES.contains(&slot.len()) {
            return None;
        }
        let mut out = sys.to_vec();
        let e = (k - 1) * 0x1c;
        let sum = slot.iter().fold(0u32, |a, b| a.wrapping_add(*b as u32)) as u16;
        if out[e] != 0 {
            out[e + 0x16..e + 0x18].copy_from_slice(&sum.to_le_bytes());
            out[e + 1] = slot[PARTY];
            let n = (slot[..0xe].iter().position(|b| *b == 0).unwrap_or(0xd) + 1).min(0xe);
            out[e + 4..e + 4 + n].copy_from_slice(&slot[..n]);
            let play = u32::from_le_bytes(slot[0x8400..0x8404].try_into().ok()?).min(215_999_940);
            out[e + 0x18..e + 0x1c].copy_from_slice(&play.to_le_bytes());
        }
        Some(out)
    }
}

// ------------------------------------------------------------------ Dreamcast (.VMS / .DCI)
pub mod dreamcast {
    const CRC_AT: usize = 0x46;
    const ICON_SIZE: usize = 512;
    const DCI_HEADER: usize = 32;
    const BLOCK: usize = 512;

    fn le16(d: &[u8], at: usize) -> usize {
        u16::from_le_bytes([d[at], d[at + 1]]) as usize
    }

    fn vms_span(d: &[u8], off: usize) -> Option<usize> {
        let h = d.get(off..off + 0x80)?;
        let icons = le16(h, 0x40);
        let eyecatch = le16(h, 0x44);
        if icons == 0 || icons > 16 || eyecatch > 3 {
            return None;
        }
        let eye = [0, 72 * 56 * 2, 512 + 72 * 56, 32 + 72 * 56 / 2][eyecatch];
        let payload = u32::from_le_bytes(h[0x48..0x4C].try_into().ok()?) as usize;
        let n = 0x80 + icons * ICON_SIZE + eye + payload;
        (off + n <= d.len()).then_some(n)
    }

    fn crc(d: &[u8], off: usize, n: usize) -> u16 {
        let mut c: u16 = 0;
        for i in 0..n {
            let b = if i == CRC_AT || i == CRC_AT + 1 { 0 } else { d[off + i] };
            c ^= (b as u16) << 8;
            for _ in 0..8 {
                c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
            }
        }
        c
    }

    pub fn vms_header(d: &[u8]) -> Option<usize> {
        [0, BLOCK].into_iter().find(|&off| {
            vms_span(d, off)
                .is_some_and(|n| d[off + CRC_AT..off + CRC_AT + 2] != [0, 0] && crc(d, off, n) == le16(d, off + CRC_AT) as u16)
        })
    }

    pub fn vms_open(d: &[u8], off: usize) -> Vec<u8> {
        let mut v = d.to_vec();
        v[off + CRC_AT..off + CRC_AT + 2].fill(0);
        v
    }

    pub fn vms_close(d: &[u8], off: usize) -> Result<Vec<u8>, String> {
        let n = vms_span(d, off).ok_or("En-tête VMS Dreamcast invalide")?;
        let mut v = d.to_vec();
        let c = crc(&v, off, n);
        v[off + CRC_AT..off + CRC_AT + 2].copy_from_slice(&c.to_le_bytes());
        Ok(v)
    }

    fn swap32(d: &mut [u8]) {
        for w in d.chunks_exact_mut(4) {
            w.reverse();
        }
    }

    pub fn dci_open(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
        if d.len() < DCI_HEADER + BLOCK || !matches!(d[0], 0x33 | 0xCC) {
            return None;
        }
        let n = le16(d, 0x18) * BLOCK;
        if n == 0 || d.len() != DCI_HEADER + n {
            return None;
        }
        let mut data = d[DCI_HEADER..].to_vec();
        swap32(&mut data);
        Some((d[..DCI_HEADER].to_vec(), data))
    }

    pub fn dci_close(header: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
        if data.len() != le16(header, 0x18) * BLOCK {
            return Err("La taille d'une sauvegarde DCI Dreamcast doit rester multiple de 512 octets".into());
        }
        let mut out = header.to_vec();
        let mut body = data.to_vec();
        swap32(&mut body);
        out.extend(body);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Sega Saturn (.bup / .sro / .xml / .b64 / .cms & images RAM/SAROO)
pub mod saturn {
    use base64::Engine;
    use std::collections::HashMap;

    use crate::decoders::common::crc32;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Bup,
        Sro,
        Xml,
        B64,
        Cms,
    }

    impl Kind {
        pub fn label(self) -> &'static str {
            match self {
                Kind::Bup => "Saturn (.bup, Pseudo Saturn Kai)",
                Kind::Sro => "Saturn (.sro, SAROO)",
                Kind::Xml => "Saturn (.xml, SS Backup RAM Parser)",
                Kind::B64 => "Saturn (.b64, Save Game Manager)",
                Kind::Cms => "Saturn (.cms, PC Comms Link)",
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Image {
        BackupRam(bool),
        Saroo,
        Mems,
    }

    impl Image {
        pub fn label(self) -> &'static str {
            match self {
                Image::BackupRam(_) => "RAM de sauvegarde Saturn",
                Image::Saroo => "Image SAROO Saturn",
                Image::Mems => "Image SaroMems Saturn",
            }
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Save {
        pub name: String,
        pub at: Vec<usize>,
    }

    fn be16(d: &[u8], o: usize) -> Option<usize> {
        Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?) as usize)
    }

    fn be32(d: &[u8], o: usize) -> Option<usize> {
        Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
    }

    fn name(d: &[u8]) -> String {
        let end = d.iter().position(|&b| b == 0).unwrap_or(d.len());
        d[..end]
            .iter()
            .map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '_' })
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    const XML_HEAD: &[u8] = b"<?xml";

    fn b64() -> base64::engine::GeneralPurpose {
        base64::engine::general_purpose::STANDARD
    }

    fn tag<'a>(s: &'a str, t: &str) -> Option<(usize, &'a str)> {
        let open = format!("<{t}>");
        let start = s.find(&open)? + open.len();
        let end = start + s[start..].find(&format!("</{t}>"))?;
        Some((start, &s[start..end]))
    }

    pub fn open(d: &[u8], ext: &str) -> Option<(Kind, String, Vec<u8>)> {
        if d.len() >= 0x40 && &d[..8] == b"SSAVERAW" {
            let size = be32(d, 0x1c)?;
            let data = d.get(0x40..0x40 + size)?.to_vec();
            return Some((Kind::Sro, name(&d[0x10..0x1b]), data));
        }
        if d.len() >= 0x40 && &d[..4] == b"Vmem" && (ext == "bup" || d.len() == 0x40 + be32(d, 0x2c)?) {
            let size = be32(d, 0x2c)?;
            let data = d.get(0x40..0x40 + size)?.to_vec();
            return Some((Kind::Bup, name(&d[0x10..0x1b]), data));
        }
        if d.starts_with(XML_HEAD) {
            let s = std::str::from_utf8(d).ok()?;
            if !s.contains("<Sega_Saturn_Save>") {
                return None;
            }
            let (_, body) = tag(s, "data")?;
            let data = b64()
                .decode(body.split_whitespace().collect::<String>())
                .ok()?;
            let size: usize = tag(s, "size")?.1.trim().parse().ok()?;
            if size != data.len() {
                return None;
            }
            let n = tag(s, "name").map(|t| t.1.to_string()).unwrap_or_default();
            return Some((Kind::Xml, n, data));
        }
        if ext == "b64" && d.len() > 56 && d[54] == b'=' && d[55] == b'=' {
            let nl = d.iter().position(|&b| b == b'\n')?;
            let head = b64().decode(&d[..56]).ok()?;
            if head.len() != 40 {
                return None;
            }
            let body: Vec<u8> = d[nl + 1..].iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
            let data = b64().decode(body).ok()?;
            if be32(&head, 32)? != data.len() {
                return None;
            }
            return Some((Kind::B64, name(&head[..12]), data));
        }
        if ext == "cms" && d.len() >= 0x40 && d.len() % 0x40 == 0 && d[..4] == [0x80, 0, 0, 0] {
            let at = cms_positions(d)?;
            return Some((Kind::Cms, name(&d[4..15]), at.iter().map(|&p| d[p]).collect()));
        }
        None
    }

    fn cms_positions(d: &[u8]) -> Option<Vec<usize>> {
        let size = be32(d, 0x1e)?;
        let stream: Vec<usize> = (0..d.len() / 0x40)
            .flat_map(|b| (b * 0x40 + 4)..(b + 1) * 0x40)
            .collect();
        let mut i = 0x1e;
        loop {
            let a = *stream.get(i)?;
            let b = *stream.get(i + 1)?;
            i += 2;
            if d[a] == 0 && d[b] == 0 {
                break;
            }
        }
        let at = stream.get(i..i + size)?.to_vec();
        Some(at)
    }

    pub fn save(kind: Kind, original: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
        let (_, _, old) = open(
            original,
            match kind {
                Kind::B64 => "b64",
                Kind::Cms => "cms",
                Kind::Bup => "bup",
                _ => "",
            },
        )
        .ok_or("La sauvegarde Saturn originale est illisible")?;
        if old == data {
            return Ok(original.to_vec());
        }
        let size32 = (data.len() as u32).to_be_bytes();
        match kind {
            Kind::Bup | Kind::Sro => {
                let (size_at, crc) = if kind == Kind::Sro {
                    (0x1c, be32(original, 0x0c).unwrap_or(0) != 0)
                } else {
                    (0x2c, false)
                };
                let mut out = original[..0x40].to_vec();
                out[size_at..size_at + 4].copy_from_slice(&size32);
                out.extend_from_slice(data);
                out.extend_from_slice(&original[(0x40 + old.len()).min(original.len())..]);
                if crc {
                    let c = crc32(&out[0x10..0x40 + data.len()]);
                    out[0x0c..0x10].copy_from_slice(&c.to_be_bytes());
                }
                Ok(out)
            }
            Kind::Xml => {
                let s = std::str::from_utf8(original).map_err(|_| "Le XML Saturn n'est plus du texte")?;
                let (at, body) = tag(s, "data").ok_or("Balise data introuvable")?;
                let mut out = format!("{}{}{}", &s[..at], b64().encode(data), &s[at + body.len()..]);
                if data.len() != old.len() {
                    let (at, body) = tag(&out, "size").ok_or("Balise size introuvable")?;
                    out = format!("{}{}{}", &out[..at], data.len(), &out[at + body.len()..]);
                }
                Ok(out.into_bytes())
            }
            Kind::B64 => {
                let nl = original.iter().position(|&b| b == b'\n').ok_or("En-tête B64 invalide")?;
                let crlf = nl > 0 && original[nl - 1] == b'\r';
                let eol: &[u8] = if crlf { b"\r\n" } else { b"\n" };
                let rest = &original[nl + 1..];
                let lines: Vec<&[u8]> = rest
                    .split(|&b| b == b'\n')
                    .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
                    .filter(|l| !l.is_empty())
                    .collect();
                let width = if lines.len() > 1 { lines[0].len() } else { usize::MAX };
                let mut head = b64().decode(&original[..56]).map_err(|_| "En-tête B64 invalide")?;
                head[32..36].copy_from_slice(&size32);
                let mut out = b64().encode(&head).into_bytes();
                out.extend_from_slice(eol);
                let enc = b64().encode(data).into_bytes();
                for chunk in enc.chunks(width.max(4)) {
                    out.extend_from_slice(chunk);
                    out.extend_from_slice(eol);
                }
                if !rest.ends_with(b"\n") {
                    out.truncate(out.len() - eol.len());
                }
                Ok(out)
            }
            Kind::Cms => {
                if data.len() != old.len() {
                    return Err("Une sauvegarde Comms Link ne peut pas changer de taille".into());
                }
                let mut out = original.to_vec();
                for (p, &b) in cms_positions(original)
                    .ok_or("Sauvegarde Comms Link illisible")?
                    .iter()
                    .zip(data)
                {
                    out[*p] = b;
                }
                Ok(out)
            }
        }
    }

    pub fn image(d: &[u8]) -> Option<(Image, Vec<Save>)> {
        let kind = if d.len() == 0x10000 && d[1] == b'B' && d[3] == b'a' && d[5] == b'c' && d[7] == b'k' {
            let s: Vec<u8> = (0..16).map(|i| d[i * 2 + 1]).collect();
            if s != b"BackUpRam Format" {
                return None;
            }
            Image::BackupRam(true)
        } else if d.len() == 0x8000 && d.starts_with(b"BackUpRam Format") {
            Image::BackupRam(false)
        } else if d.len() >= 0x20000 && d.len() % 0x10000 == 0 && d.starts_with(b"Saroo Save File") {
            Image::Saroo
        } else if d.len() >= 0x400 * 8 && d.starts_with(b"SaroMems") {
            Image::Mems
        } else {
            return None;
        };
        let mut saves = match kind {
            Image::BackupRam(odd) => backup_ram(d, odd)?,
            Image::Saroo => saroo(d)?,
            Image::Mems => mems(d)?,
        };
        let mut seen = HashMap::<String, usize>::new();
        for s in &mut saves {
            let n = seen.entry(s.name.clone()).or_insert(0);
            *n += 1;
            if *n > 1 {
                s.name = format!("{} ({})", s.name, n);
            }
        }
        Some((kind, saves))
    }

    pub fn read(d: &[u8], s: &Save) -> Vec<u8> {
        s.at.iter().map(|&p| d[p]).collect()
    }

    pub fn write(d: &[u8], s: &Save, data: &[u8]) -> Result<Vec<u8>, String> {
        if data.len() != s.at.len() {
            return Err(format!(
                "Cette sauvegarde doit rester à {} octets dans l'image mémoire",
                s.at.len()
            ));
        }
        let mut out = d.to_vec();
        for (&p, &b) in s.at.iter().zip(data) {
            out[p] = b;
        }
        Ok(out)
    }

    fn backup_ram(d: &[u8], odd: bool) -> Option<Vec<Save>> {
        const BS: usize = 64;
        let m: Vec<u8> = if odd {
            (0..0x8000).map(|i| d[i * 2 + 1]).collect()
        } else {
            d.to_vec()
        };
        let file = |p: usize| if odd { p * 2 + 1 } else { p };
        let mut out = vec![];
        for start in 2..512 {
            let bp0 = start * BS;
            if be32(&m, bp0)? != 0x8000_0000 {
                continue;
            }
            let dsize = be32(&m, bp0 + 0x1e)?;
            if dsize > 0x8000 {
                return None;
            }
            let mut list = vec![start];
            let (mut nbp, mut dp) = (1usize, 0x22usize);
            {
                let mut bp = bp0;
                loop {
                    let b = be16(&m, bp + dp)?;
                    if b == 0 {
                        break;
                    }
                    if !(2..512).contains(&b) || list.len() > 512 {
                        return None;
                    }
                    list.push(b);
                    dp += 2;
                    if dp == BS {
                        bp = *list.get(nbp)? * BS;
                        nbp += 1;
                        dp = 4;
                    }
                }
                dp += 2;
                if dp == BS {
                    nbp += 1;
                    dp = 4;
                }
            }
            let mut bp = *list.get(nbp - 1)? * BS;
            let mut at = Vec::with_capacity(dsize + 1);
            while at.len() < dsize {
                at.push(file(bp + dp));
                at.push(file(bp + dp + 1));
                dp += 2;
                if dp == BS && at.len() < dsize {
                    bp = *list.get(nbp)? * BS;
                    nbp += 1;
                    dp = 4;
                }
            }
            at.truncate(dsize);
            out.push(Save {
                name: name(&m[bp0 + 4..bp0 + 15]),
                at,
            });
        }
        Some(out)
    }

    fn bit(d: &[u8], base: usize, i: usize) -> bool {
        d.get(base + (i >> 3)).is_some_and(|b| (b >> (i & 7)) & 1 == 1)
    }

    fn saroo(d: &[u8]) -> Option<Vec<Save>> {
        let mut out = vec![];
        for slot in 1..4096 {
            let o = slot * 16;
            if o + 16 > 0x10000 || be32(d, o)? == 0 || (slot + 1) * 0x10000 > d.len() {
                break;
            }
            let game = name(&d[o..o + 16]);
            let base = slot * 0x10000;
            if &d[base..base + 8] != b"SaroSave" {
                continue;
            }
            let bs = be16(d, base + 0x0c)?;
            if bs == 0 || bs * 512 > 0x10000 {
                return None;
            }
            let mut block = be16(d, base + 0x3e)?;
            let mut guard = 0;
            while block != 0 {
                guard += 1;
                if guard > 512 || block >= 512 {
                    return None;
                }
                let bp = base + block * bs;
                let dsize = be32(d, bp + 0x0c)?;
                let mut at = Vec::with_capacity(dsize);
                let mut blk = 1;
                while at.len() < dsize {
                    while blk < 512 && !bit(d, bp + 0x40, blk) {
                        blk += 1;
                    }
                    if blk >= 512 {
                        return None;
                    }
                    let src = base + blk * bs;
                    let n = (dsize - at.len()).min(bs);
                    at.extend(src..src + n);
                    blk += 1;
                }
                out.push(Save {
                    name: format!("{}/{}", game, name(&d[bp..bp + 11])),
                    at,
                });
                block = be16(d, bp + 0x3e)?;
            }
        }
        Some(out)
    }

    fn mems(d: &[u8]) -> Option<Vec<Save>> {
        const BS: usize = 1024;
        let mut out = vec![];
        for i in 0..448 {
            let e = 1024 + i * 16;
            if *d.get(e)? == 0 {
                continue;
            }
            let bp = be16(d, e + 0x0e)? * BS;
            let dsize = be32(d, bp + 0x0c)?;
            let at: Vec<usize> = if dsize <= BS - 64 {
                (bp + 0x40..bp + 0x40 + dsize).collect()
            } else {
                let mut at = Vec::with_capacity(dsize);
                let mut list = bp + 0x40;
                while at.len() < dsize {
                    let b = be16(d, list)?;
                    if b == 0 || list >= bp + BS {
                        return None;
                    }
                    list += 2;
                    let n = (dsize - at.len()).min(BS);
                    at.extend(b * BS..b * BS + n);
                }
                at
            };
            if at.last().is_some_and(|&p| p >= d.len()) {
                return None;
            }
            out.push(Save {
                name: name(&d[bp..bp + 11]),
                at,
            });
        }
        Some(out)
    }
}

// ------------------------------------------------------------------ Cartes mémoire PS1, PS2, DeSmuME .DSV
pub mod memcard {
    pub const PS1_CARD: usize = 128 * 1024;
    const BLOCK: usize = 8192;
    const FRAME: usize = 128;

    pub fn ps1_offset(d: &[u8]) -> Option<usize> {
        [0usize, 64, 3904].into_iter().find(|&o| {
            d.len() == o + PS1_CARD
                && d[o..].starts_with(b"MC\0")
                && (o != 64 || d.starts_with(b"VgsM"))
                && (o != 3904 || d.starts_with(b"123-456-STD"))
        })
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Ps1Save {
        pub name: String,
        pub blocks: Vec<usize>,
    }

    fn title(b: &[u8]) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < b.len() && b[i] != 0 {
            let c = b[i];
            if c < 0x80 {
                out.push(c as char);
                i += 1;
                continue;
            }
            let Some(&d) = b.get(i + 1) else { break };
            i += 2;
            let ch = match (c, d) {
                (0x81, 0x40) => ' ',
                (0x81, 0x43) => ',',
                (0x81, 0x44) => '.',
                (0x81, 0x46) => ':',
                (0x81, 0x5E) => '/',
                (0x81, 0x5B) | (0x81, 0x7C) => '-',
                (0x81, 0x69) => '(',
                (0x81, 0x6A) => ')',
                (0x81, 0x6D) => '[',
                (0x81, 0x6E) => ']',
                (0x81, 0x95) => '&',
                (0x81, 0x96) => '*',
                (0x81, 0x93) => '%',
                (0x81, 0x94) => '#',
                (0x81, 0x49) => '!',
                (0x81, 0x48) => '?',
                (0x81, 0x7B) => '+',
                (0x81, 0x66) => '\'',
                (0x82, 0x4F..=0x58) => (b'0' + d - 0x4F) as char,
                (0x82, 0x60..=0x79) => (b'A' + d - 0x60) as char,
                (0x82, 0x81..=0x9A) => (b'a' + d - 0x81) as char,
                _ => continue,
            };
            out.push(ch);
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn ps1_saves(card: &[u8]) -> Vec<Ps1Save> {
        let mut out = vec![];
        for first in 1..16 {
            let f = &card[first * FRAME..(first + 1) * FRAME];
            if f[0] != 0x51 {
                continue;
            }
            let mut blocks = vec![first];
            let mut next = u16::from_le_bytes([f[8], f[9]]);
            while next != 0xFFFF && blocks.len() < 15 {
                let b = next as usize + 1;
                if !(1..16).contains(&b) || blocks.contains(&b) {
                    break;
                }
                blocks.push(b);
                let e = &card[b * FRAME..];
                next = u16::from_le_bytes([e[8], e[9]]);
            }
            let file: String = f[10..31]
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| c as char)
                .collect();
            let t = if card[first * BLOCK..].starts_with(b"SC") {
                title(&card[first * BLOCK + 4..first * BLOCK + 68])
            } else {
                String::new()
            };
            let name = if t.is_empty() {
                format!("{first:02} {file}")
            } else {
                format!("{first:02} {file} \u{2014} {t}")
            };
            out.push(Ps1Save { name, blocks });
        }
        out
    }

    pub fn ps1_read(card: &[u8], s: &Ps1Save) -> Vec<u8> {
        s.blocks
            .iter()
            .flat_map(|&b| card[b * BLOCK..(b + 1) * BLOCK].iter().copied())
            .collect()
    }

    pub fn ps1_write(image: &[u8], offset: usize, blocks: &[usize], data: &[u8]) -> Result<Vec<u8>, String> {
        if data.len() != blocks.len() * BLOCK {
            return Err(format!(
                "Une sauvegarde sur carte mémoire PS1 doit garder sa taille ({} octets)",
                blocks.len() * BLOCK
            ));
        }
        let mut out = image.to_vec();
        for (i, &b) in blocks.iter().enumerate() {
            out[offset + b * BLOCK..offset + (b + 1) * BLOCK]
                .copy_from_slice(&data[i * BLOCK..(i + 1) * BLOCK]);
        }
        Ok(out)
    }

    pub struct Ps2Card {
        page: usize,
        per_cluster: usize,
        spare: usize,
        alloc: usize,
        ifc: Vec<u32>,
        root: u32,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Ps2File {
        pub name: String,
        pub cluster: u32,
        pub len: usize,
    }

    fn le32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
    }

    fn parity(b: u8) -> u8 {
        (b.count_ones() & 1) as u8
    }

    fn ecc128(s: &[u8]) -> [u8; 3] {
        const MASKS: [u8; 7] = [0x55, 0x33, 0x0F, 0x00, 0xAA, 0xCC, 0xF0];
        let (mut cp, mut lp0, mut lp1) = (0x77u8, 0x7Fu8, 0x7Fu8);
        for (i, &b) in s.iter().enumerate() {
            cp ^= MASKS.iter().enumerate().fold(0, |m, (k, &mask)| m | parity(b & mask) << k);
            if parity(b) == 1 {
                lp0 ^= !(i as u8);
                lp1 ^= i as u8;
            }
        }
        [cp, lp0 & 0x7F, lp1]
    }

    impl Ps2Card {
        pub fn open(d: &[u8]) -> Option<Self> {
            if d.len() < 0x154 || !d.starts_with(b"Sony PS2 Memory Card Format ") {
                return None;
            }
            let u16at = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as usize;
            let (page, per_cluster) = (u16at(0x28), u16at(0x2A));
            let clusters = le32(d, 0x30) as usize;
            if !(page == 512 || page == 1024) || !(1..=16).contains(&per_cluster) || clusters == 0 {
                return None;
            }
            let pages = clusters * per_cluster;
            let spare = if d.len() == pages * page {
                0
            } else if d.len() == pages * (page + page / 128 * 4) {
                page / 128 * 4
            } else {
                return None;
            };
            let ifc = (0..32).map(|i| le32(d, 0x50 + i * 4)).collect();
            Some(Self {
                page,
                per_cluster,
                spare,
                alloc: le32(d, 0x34) as usize,
                ifc,
                root: le32(d, 0x3C),
            })
        }

        fn cluster_bytes(&self) -> usize {
            self.page * self.per_cluster
        }

        fn pages(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
            (0..self.per_cluster).map(move |p| (n * self.per_cluster + p) * (self.page + self.spare))
        }

        fn cluster(&self, d: &[u8], n: usize) -> Option<Vec<u8>> {
            let mut out = Vec::with_capacity(self.cluster_bytes());
            for at in self.pages(n) {
                out.extend_from_slice(d.get(at..at + self.page)?);
            }
            Some(out)
        }

        fn fat(&self, d: &[u8], n: u32) -> Option<u32> {
            let per = self.cluster_bytes() / 4;
            let (fat_index, offset) = (n as usize / per, n as usize % per);
            let indirect = self.cluster(d, *self.ifc.get(fat_index / per)? as usize)?;
            let fat_cluster = le32(&indirect, fat_index % per * 4);
            let fat = self.cluster(d, fat_cluster as usize)?;
            Some(le32(&fat, offset * 4))
        }

        fn chain(&self, d: &[u8], first: u32, max: usize) -> Option<Vec<u32>> {
            let mut out = vec![first];
            let mut cur = first;
            while out.len() < max {
                let next = self.fat(d, cur)?;
                if next == 0xFFFF_FFFF || next & 0x8000_0000 == 0 {
                    break;
                }
                cur = next & 0x7FFF_FFFF;
                if out.contains(&cur) {
                    return None;
                }
                out.push(cur);
            }
            Some(out)
        }

        fn read(&self, d: &[u8], first: u32, len: usize) -> Option<Vec<u8>> {
            let cb = self.cluster_bytes();
            let mut out = vec![];
            for c in self.chain(d, first, len.div_ceil(cb).max(1))? {
                out.extend(self.cluster(d, c as usize + self.alloc)?);
            }
            (out.len() >= len).then(|| {
                out.truncate(len);
                out
            })
        }

        fn dir(&self, d: &[u8], first: u32, count: usize) -> Option<Vec<(u16, usize, u32, String)>> {
            let raw = self.read(d, first, count * 512)?;
            Some(
                raw.chunks(512)
                    .map(|e| {
                        let name = e[0x40..0x60]
                            .iter()
                            .take_while(|&&c| c != 0)
                            .map(|&c| c as char)
                            .collect();
                        (u16::from_le_bytes([e[0], e[1]]), le32(e, 4) as usize, le32(e, 0x10), name)
                    })
                    .collect(),
            )
        }

        pub fn files(&self, d: &[u8]) -> Option<Vec<Ps2File>> {
            let first = self.dir(d, self.root, 1)?;
            let root = self.dir(d, self.root, first.first()?.1.min(4096))?;
            let mut out = vec![];
            for (mode, len, cluster, name) in root.iter().skip(2) {
                if mode & 0xA020 != 0xA020 && mode & 0x8020 != 0x8020 {
                    continue;
                }
                for (m, flen, c, fname) in self.dir(d, *cluster, (*len).min(4096))?.into_iter().skip(2) {
                    if m & 0x8010 == 0x8010 {
                        out.push(Ps2File {
                            name: format!("{name}/{fname}"),
                            cluster: c,
                            len: flen,
                        });
                    }
                }
            }
            Some(out)
        }

        pub fn read_file(&self, d: &[u8], f: &Ps2File) -> Option<Vec<u8>> {
            self.read(d, f.cluster, f.len)
        }

        pub fn write_file(&self, d: &[u8], f: &Ps2File, data: &[u8]) -> Result<Vec<u8>, String> {
            if data.len() != f.len {
                return Err(format!(
                    "Un fichier sur carte mémoire PS2 doit garder sa taille ({} octets)",
                    f.len
                ));
            }
            let cb = self.cluster_bytes();
            let chain = self
                .chain(d, f.cluster, f.len.div_ceil(cb).max(1))
                .ok_or("Chaîne de clusters PS2 illisible")?;
            let mut out = d.to_vec();
            for (i, c) in chain.iter().enumerate() {
                for (p, at) in self.pages(*c as usize + self.alloc).enumerate() {
                    let from = i * cb + p * self.page;
                    if from >= data.len() {
                        break;
                    }
                    let to = (from + self.page).min(data.len());
                    let page = &mut out[at..at + self.page];
                    if page[..to - from] == data[from..to] {
                        continue;
                    }
                    page[..to - from].copy_from_slice(&data[from..to]);
                    if self.spare > 0 {
                        let codes: Vec<u8> = out[at..at + self.page].chunks(128).flat_map(ecc128).collect();
                        out[at + self.page..at + self.page + codes.len()].copy_from_slice(&codes);
                    }
                }
            }
            Ok(out)
        }
    }

    pub fn dsv_split(d: &[u8]) -> Option<usize> {
        const SNIP: &[u8] = b"|<--Snip above here to create a raw sav by excluding this DeSmuME savedata footer:";
        if !d.ends_with(b"|-DESMUME SAVE-|") || d.len() > 64 * 1024 * 1024 {
            return None;
        }
        let from = d.len().saturating_sub(256);
        d[from..]
            .windows(SNIP.len())
            .position(|w| w == SNIP)
            .map(|p| from + p)
            .filter(|&p| p > 0)
    }
}

// ------------------------------------------------------------------ LZARI (Action Replay Max .max)
pub mod lzari {
    const N: usize = 4096;
    const F: usize = 60;
    const THRESHOLD: usize = 2;
    const NIL: usize = N;
    const M: u32 = 15;
    const Q1: u64 = 1 << M;
    const Q2: u64 = 2 * Q1;
    const Q3: u64 = 3 * Q1;
    const Q4: u64 = 4 * Q1;
    const MAX_CUM: u32 = (Q1 - 1) as u32;
    const N_CHAR: usize = 256 - THRESHOLD + F;
    const FLUSH_SLACK: usize = 8;

    struct Model {
        char_to_sym: Vec<usize>,
        sym_to_char: Vec<usize>,
        sym_freq: Vec<u32>,
        sym_cum: Vec<u32>,
        position_cum: Vec<u32>,
    }

    impl Model {
        fn new() -> Self {
            let mut m = Model {
                char_to_sym: vec![0; N_CHAR],
                sym_to_char: vec![0; N_CHAR + 1],
                sym_freq: vec![0; N_CHAR + 1],
                sym_cum: vec![0; N_CHAR + 1],
                position_cum: vec![0; N + 1],
            };
            for sym in (1..=N_CHAR).rev() {
                let ch = sym - 1;
                m.char_to_sym[ch] = sym;
                m.sym_to_char[sym] = ch;
                m.sym_freq[sym] = 1;
                m.sym_cum[sym - 1] = m.sym_cum[sym] + m.sym_freq[sym];
            }
            m.sym_freq[0] = 0;
            for i in (1..=N).rev() {
                m.position_cum[i - 1] = m.position_cum[i] + (10000 / (i + 200)) as u32;
            }
            m
        }

        fn update(&mut self, sym: usize) {
            if self.sym_cum[0] >= MAX_CUM {
                let mut c = 0;
                for i in (1..=N_CHAR).rev() {
                    self.sym_cum[i] = c;
                    self.sym_freq[i] = (self.sym_freq[i] + 1) >> 1;
                    c += self.sym_freq[i];
                }
                self.sym_cum[0] = c;
            }
            let mut i = sym;
            while self.sym_freq[i] == self.sym_freq[i - 1] {
                i -= 1;
            }
            if i < sym {
                let (ch_i, ch_sym) = (self.sym_to_char[i], self.sym_to_char[sym]);
                self.sym_to_char[i] = ch_sym;
                self.sym_to_char[sym] = ch_i;
                self.char_to_sym[ch_i] = sym;
                self.char_to_sym[ch_sym] = i;
            }
            self.sym_freq[i] += 1;
            for k in 0..i {
                self.sym_cum[k] += 1;
            }
        }
    }

    pub fn decompress(input: &[u8]) -> Option<Vec<u8>> {
        let size = u32::from_le_bytes(input.get(..4)?.try_into().ok()?) as usize;
        if size == 0 || size > 256 << 20 {
            return None;
        }
        let mut pos = 4;
        let (mut buffer, mut mask) = (0u32, 0u32);
        let mut past_end = 0;
        let mut get_bit = |pos: &mut usize, past_end: &mut usize| -> u64 {
            mask >>= 1;
            if mask == 0 {
                buffer = match input.get(*pos) {
                    Some(&b) => b as u32,
                    None => {
                        *past_end += 1;
                        0
                    }
                };
                *pos += 1;
                mask = 128;
            }
            u64::from(buffer & mask != 0)
        };
        let mut m = Model::new();
        let (mut low, mut high, mut value) = (0u64, Q4, 0u64);
        for _ in 0..M + 2 {
            value = 2 * value + get_bit(&mut pos, &mut past_end);
        }
        let mut text = [b' '; N];
        let mut r = N - F;
        let mut out = Vec::with_capacity(size);
        while out.len() < size {
            if past_end > FLUSH_SLACK {
                return None;
            }
            let range = high - low;
            if value < low || value >= Q4 || range == 0 {
                return None;
            }
            let x = (((value - low + 1) * m.sym_cum[0] as u64 - 1) / range) as u32;
            let (mut i, mut j) = (1, N_CHAR);
            while i < j {
                let k = (i + j) / 2;
                if m.sym_cum[k] > x {
                    i = k + 1;
                } else {
                    j = k;
                }
            }
            let sym = i;
            high = low + (range * m.sym_cum[sym - 1] as u64) / m.sym_cum[0] as u64;
            low += (range * m.sym_cum[sym] as u64) / m.sym_cum[0] as u64;
            loop {
                if low >= Q2 {
                    value = value.wrapping_sub(Q2);
                    low -= Q2;
                    high -= Q2;
                } else if low >= Q1 && high <= Q3 {
                    value = value.wrapping_sub(Q1);
                    low -= Q1;
                    high -= Q1;
                } else if high > Q2 {
                    break;
                }
                low += low;
                high += high;
                value = 2 * value + get_bit(&mut pos, &mut past_end);
            }
            let c = m.sym_to_char[sym];
            m.update(sym);
            if c < 256 {
                out.push(c as u8);
                text[r] = c as u8;
                r = (r + 1) & (N - 1);
                continue;
            }
            let range = high - low;
            if value < low || value >= Q4 || range == 0 {
                return None;
            }
            let x = (((value - low + 1) * m.position_cum[0] as u64 - 1) / range) as u32;
            let (mut i, mut j) = (1, N);
            while i < j {
                let k = (i + j) / 2;
                if m.position_cum[k] > x {
                    i = k + 1;
                } else {
                    j = k;
                }
            }
            let position = i - 1;
            high = low + (range * m.position_cum[position] as u64) / m.position_cum[0] as u64;
            low += (range * m.position_cum[position + 1] as u64) / m.position_cum[0] as u64;
            loop {
                if low >= Q2 {
                    value = value.wrapping_sub(Q2);
                    low -= Q2;
                    high -= Q2;
                } else if low >= Q1 && high <= Q3 {
                    value = value.wrapping_sub(Q1);
                    low -= Q1;
                    high -= Q1;
                } else if high > Q2 {
                    break;
                }
                low += low;
                high += high;
                value = 2 * value + get_bit(&mut pos, &mut past_end);
            }
            let from = (r + N - position - 1) & (N - 1);
            for k in 0..c - 255 + THRESHOLD {
                let b = text[(from + k) & (N - 1)];
                out.push(b);
                text[r] = b;
                r = (r + 1) & (N - 1);
            }
        }
        out.truncate(size);
        Some(out)
    }

    struct Encoder {
        out: Vec<u8>,
        buffer: u8,
        mask: u8,
        low: u64,
        high: u64,
        shifts: u32,
        m: Model,
    }

    impl Encoder {
        fn put_bit(&mut self, bit: bool) {
            if bit {
                self.buffer |= self.mask;
            }
            self.mask >>= 1;
            if self.mask == 0 {
                self.out.push(self.buffer);
                self.buffer = 0;
                self.mask = 128;
            }
        }

        fn output(&mut self, bit: bool) {
            self.put_bit(bit);
            while self.shifts > 0 {
                self.put_bit(!bit);
                self.shifts -= 1;
            }
        }

        fn settle(&mut self) {
            loop {
                if self.high <= Q2 {
                    self.output(false);
                } else if self.low >= Q2 {
                    self.output(true);
                    self.low -= Q2;
                    self.high -= Q2;
                } else if self.low >= Q1 && self.high <= Q3 {
                    self.shifts += 1;
                    self.low -= Q1;
                    self.high -= Q1;
                } else {
                    break;
                }
                self.low += self.low;
                self.high += self.high;
            }
        }

        fn char(&mut self, ch: usize) {
            let sym = self.m.char_to_sym[ch];
            let range = self.high - self.low;
            let total = self.m.sym_cum[0] as u64;
            self.high = self.low + (range * self.m.sym_cum[sym - 1] as u64) / total;
            self.low += (range * self.m.sym_cum[sym] as u64) / total;
            self.settle();
            self.m.update(sym);
        }

        fn position(&mut self, p: usize) {
            let range = self.high - self.low;
            let total = self.m.position_cum[0] as u64;
            self.high = self.low + (range * self.m.position_cum[p] as u64) / total;
            self.low += (range * self.m.position_cum[p + 1] as u64) / total;
            self.settle();
        }
    }

    struct Tree {
        text: Vec<u8>,
        lson: Vec<usize>,
        rson: Vec<usize>,
        dad: Vec<usize>,
        match_position: usize,
        match_length: usize,
    }

    impl Tree {
        fn new() -> Self {
            let mut t = Tree {
                text: vec![0; N + F - 1],
                lson: vec![NIL; N + 1],
                rson: vec![NIL; N + 257],
                dad: vec![NIL; N + 1],
                match_position: 0,
                match_length: 0,
            };
            for i in N + 1..=N + 256 {
                t.rson[i] = NIL;
            }
            t
        }

        fn insert(&mut self, r: usize) {
            let mut cmp: i32 = 1;
            let mut p = N + 1 + self.text[r] as usize;
            self.rson[r] = NIL;
            self.lson[r] = NIL;
            self.match_length = 0;
            loop {
                if cmp >= 0 {
                    if self.rson[p] != NIL {
                        p = self.rson[p];
                    } else {
                        self.rson[p] = r;
                        self.dad[r] = p;
                        return;
                    }
                } else if self.lson[p] != NIL {
                    p = self.lson[p];
                } else {
                    self.lson[p] = r;
                    self.dad[r] = p;
                    return;
                }
                let mut i = 1;
                while i < F {
                    cmp = self.text[r + i] as i32 - self.text[p + i] as i32;
                    if cmp != 0 {
                        break;
                    }
                    i += 1;
                }
                if i > THRESHOLD {
                    if i > self.match_length {
                        self.match_position = (r.wrapping_sub(p)) & (N - 1);
                        self.match_length = i;
                        if i >= F {
                            break;
                        }
                    } else if i == self.match_length {
                        let t = (r.wrapping_sub(p)) & (N - 1);
                        if t < self.match_position {
                            self.match_position = t;
                        }
                    }
                }
            }
            self.dad[r] = self.dad[p];
            self.lson[r] = self.lson[p];
            self.rson[r] = self.rson[p];
            let (lp, rp) = (self.lson[p], self.rson[p]);
            self.dad[lp] = r;
            self.dad[rp] = r;
            let dp = self.dad[p];
            if self.rson[dp] == p {
                self.rson[dp] = r;
            } else {
                self.lson[dp] = r;
            }
            self.dad[p] = NIL;
        }

        fn delete(&mut self, p: usize) {
            if self.dad[p] == NIL {
                return;
            }
            let q;
            if self.rson[p] == NIL {
                q = self.lson[p];
            } else if self.lson[p] == NIL {
                q = self.rson[p];
            } else {
                let mut qq = self.lson[p];
                if self.rson[qq] != NIL {
                    while self.rson[qq] != NIL {
                        qq = self.rson[qq];
                    }
                    let (dq, lq) = (self.dad[qq], self.lson[qq]);
                    self.rson[dq] = lq;
                    self.dad[lq] = dq;
                    self.lson[qq] = self.lson[p];
                    let lp = self.lson[p];
                    self.dad[lp] = qq;
                }
                self.rson[qq] = self.rson[p];
                let rp = self.rson[p];
                self.dad[rp] = qq;
                q = qq;
            }
            self.dad[q] = self.dad[p];
            let dp = self.dad[p];
            if self.rson[dp] == p {
                self.rson[dp] = q;
            } else {
                self.lson[dp] = q;
            }
            self.dad[p] = NIL;
        }
    }

    pub fn compress(input: &[u8]) -> Vec<u8> {
        let mut e = Encoder {
            out: (input.len() as u32).to_le_bytes().to_vec(),
            buffer: 0,
            mask: 128,
            low: 0,
            high: Q4,
            shifts: 0,
            m: Model::new(),
        };
        if input.is_empty() {
            return e.out;
        }
        let mut t = Tree::new();
        let mut src = input.iter().copied();
        let mut s = 0;
        let mut r = N - F;
        for i in s..r {
            t.text[i] = b' ';
        }
        let mut len = 0;
        while len < F {
            let Some(c) = src.next() else { break };
            t.text[r + len] = c;
            len += 1;
        }
        for i in 1..=F {
            t.insert(r - i);
        }
        t.insert(r);
        loop {
            if t.match_length > len {
                t.match_length = len;
            }
            if t.match_length <= THRESHOLD {
                t.match_length = 1;
                e.char(t.text[r] as usize);
            } else {
                e.char(255 - THRESHOLD + t.match_length);
                e.position(t.match_position - 1);
            }
            let last = t.match_length;
            let mut i = 0;
            while i < last {
                let Some(c) = src.next() else { break };
                t.delete(s);
                t.text[s] = c;
                if s < F - 1 {
                    t.text[s + N] = c;
                }
                s = (s + 1) & (N - 1);
                r = (r + 1) & (N - 1);
                t.insert(r);
                i += 1;
            }
            while i < last {
                i += 1;
                t.delete(s);
                s = (s + 1) & (N - 1);
                r = (r + 1) & (N - 1);
                len -= 1;
                if len > 0 {
                    t.insert(r);
                }
            }
            if len == 0 {
                break;
            }
        }
        e.shifts += 1;
        let bit = e.low >= Q1;
        e.output(bit);
        for _ in 0..7 {
            e.put_bit(false);
        }
        e.out
    }
}

// ------------------------------------------------------------------ PS1 / PS2 / PS3 (.mcs, .psx, .psv, .psu, .max, .cbs, .xps)
pub mod pssave {
    use crate::decoders::common::crc32;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Mcs,
        Psx,
        Psv1,
        Psv2,
        Psu,
        Max,
        Cbs,
        Xps,
    }

    impl Kind {
        pub fn label(self) -> &'static str {
            match self {
                Kind::Mcs => "PlayStation (.mcs)",
                Kind::Psx => "PlayStation (.psx, Action Replay / GameShark)",
                Kind::Psv1 => "PlayStation pour PS3 (.psv)",
                Kind::Psv2 => "PlayStation 2 pour PS3 (.psv)",
                Kind::Psu => "PlayStation 2 (.psu, uLaunchELF)",
                Kind::Max => "PlayStation 2 (.max, Action Replay Max)",
                Kind::Cbs => "PlayStation 2 (.cbs, CodeBreaker)",
                Kind::Xps => "PlayStation 2 (.xps, Xploder / SharkPort)",
            }
        }
    }

    #[derive(Clone, Debug)]
    pub struct Entry {
        pub name: String,
        pub data: Vec<u8>,
    }

    fn le32(d: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
    }

    fn put32(d: &mut [u8], at: usize, v: u32) {
        d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn cstr(b: &[u8]) -> String {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..end]).into_owned()
    }

    fn join(dir: &str, name: &str) -> String {
        format!("{dir}/{name}")
    }

    const PSV_MAGIC: &[u8] = b"\0VSP";
    const MAX_MAGIC: &[u8] = b"Ps2PowerSave";
    const CBS_MAGIC: &[u8] = b"CFU\0";
    const XPS_MAGIC: &[u8] = b"\x0d\0\0\0SharkPortSave";
    const MAX_HEADER: usize = 0x5C;
    const CBS_HEADER: usize = 0x128;
    const CBS_ENTRY: usize = 64;
    const XPS_ENTRY_MIN: usize = 70;
    const PSU_ENTRY: usize = 512;

    fn mcs_ok(d: &[u8]) -> bool {
        d.len() > 0x80
            && d[0] == 0x51
            && (d.len() - 0x80) % 0x2000 == 0
            && d[..0x7F].iter().fold(0, |a, b| a ^ b) == d[0x7F]
            && d[0x80..0x82] == *b"SC"
    }

    pub fn open(d: &[u8], ext: &str) -> Option<(Kind, Vec<Entry>)> {
        if d.starts_with(PSV_MAGIC) && d.len() > 0x84 {
            return match d[0x3C] {
                1 => Some((
                    Kind::Psv1,
                    vec![Entry {
                        name: cstr(&d[0x64..0x78]),
                        data: d[0x84..].to_vec(),
                    }],
                )),
                2 => Some((Kind::Psv2, psv2_files(d)?)),
                _ => None,
            };
        }
        if d.starts_with(MAX_MAGIC) {
            return Some((Kind::Max, max_files(d)?));
        }
        if d.starts_with(CBS_MAGIC) {
            return Some((Kind::Cbs, cbs_files(d)?));
        }
        if d.get(..17) == Some(XPS_MAGIC) {
            return Some((Kind::Xps, xps_files(d)?.0));
        }
        if mcs_ok(d) {
            return Some((
                Kind::Mcs,
                vec![Entry {
                    name: cstr(&d[0x0A..0x1E]),
                    data: d[0x80..].to_vec(),
                }],
            ));
        }
        if ext.eq_ignore_ascii_case("psx") && d.len() > 0x38 && d[0x36..0x38] == *b"SC" {
            return Some((
                Kind::Psx,
                vec![Entry {
                    name: cstr(&d[..0x14]),
                    data: d[0x36..].to_vec(),
                }],
            ));
        }
        if let Some(files) = psu_files(d) {
            return Some((Kind::Psu, files));
        }
        None
    }

    fn psv2_files(d: &[u8]) -> Option<Vec<Entry>> {
        let n = le32(d, 0x64)? as usize;
        let dir = cstr(d.get(0x68 + 24..0x68 + 56)?);
        if n == 0 || n > 4096 {
            return None;
        }
        (0..n)
            .map(|i| {
                let at = 0xA0 + i * 0x3C;
                let size = le32(d, at + 16)? as usize;
                let pos = le32(d, at + 56)? as usize;
                Some(Entry {
                    name: join(&dir, &cstr(d.get(at + 24..at + 56)?)),
                    data: d.get(pos..pos.checked_add(size)?)?.to_vec(),
                })
            })
            .collect()
    }

    fn psu_files(d: &[u8]) -> Option<Vec<Entry>> {
        if d.len() < PSU_ENTRY * 3 || d.len() % PSU_ENTRY != 0 {
            return None;
        }
        let mode = u16::from_le_bytes([d[0], d[1]]);
        if mode & 0x20 == 0
            || cstr(&d[PSU_ENTRY + 64..PSU_ENTRY + 96]) != "."
            || cstr(&d[2 * PSU_ENTRY + 64..2 * PSU_ENTRY + 96]) != ".."
        {
            return None;
        }
        let dir = cstr(&d[64..96]);
        let count = le32(d, 4)?.checked_sub(2)? as usize;
        let mut at = 3 * PSU_ENTRY;
        let mut out = vec![];
        for _ in 0..count {
            let len = le32(d, at + 4)? as usize;
            let name = cstr(d.get(at + 64..at + 96)?);
            at += PSU_ENTRY;
            out.push(Entry {
                name: join(&dir, &name),
                data: d.get(at..at.checked_add(len)?)?.to_vec(),
            });
            at += len.div_ceil(1024) * 1024;
        }
        (!dir.is_empty()).then_some(out)
    }

    fn max_next(off: usize) -> usize {
        off + (16 - ((off + 8) % 16)) % 16
    }

    fn max_files(d: &[u8]) -> Option<Vec<Entry>> {
        if d.len() < MAX_HEADER {
            return None;
        }
        let dir = cstr(&d[16..48]);
        let n = le32(d, 0x54)? as usize;
        let raw = super::lzari::decompress(&d[MAX_HEADER - 4..])?;
        let mut at = 0;
        let mut out = vec![];
        for _ in 0..n {
            let len = le32(&raw, at)? as usize;
            let name = cstr(raw.get(at + 4..at + 36)?);
            at += 36;
            out.push(Entry {
                name: join(&dir, &name),
                data: raw.get(at..at.checked_add(len)?)?.to_vec(),
            });
            at = max_next(at + len);
        }
        (n > 0).then_some(out)
    }

    const CBS_KEY: [u8; 256] = [
        0x5f, 0x1f, 0x85, 0x6f, 0x31, 0xaa, 0x3b, 0x18, 0x21, 0xb9, 0xce, 0x1c, 0x07, 0x4c, 0x9c,
        0xb4, 0x81, 0xb8, 0xef, 0x98, 0x59, 0xae, 0xf9, 0x26, 0xe3, 0x80, 0xa3, 0x29, 0x2d, 0x73,
        0x51, 0x62, 0x7c, 0x64, 0x46, 0xf4, 0x34, 0x1a, 0xf6, 0xe1, 0xba, 0x3a, 0x0d, 0x82, 0x79,
        0x0a, 0x5c, 0x16, 0x71, 0x49, 0x8e, 0xac, 0x8c, 0x9f, 0x35, 0x19, 0x45, 0x94, 0x3f, 0x56,
        0x0c, 0x91, 0x00, 0x0b, 0xd7, 0xb0, 0xdd, 0x39, 0x66, 0xa1, 0x76, 0x52, 0x13, 0x57, 0xf3,
        0xbb, 0x4e, 0xe5, 0xdc, 0xf0, 0x65, 0x84, 0xb2, 0xd6, 0xdf, 0x15, 0x3c, 0x63, 0x1d, 0x89,
        0x14, 0xbd, 0xd2, 0x36, 0xfe, 0xb1, 0xca, 0x8b, 0xa4, 0xc6, 0x9e, 0x67, 0x47, 0x37, 0x42,
        0x6d, 0x6a, 0x03, 0x92, 0x70, 0x05, 0x7d, 0x96, 0x2f, 0x40, 0x90, 0xc4, 0xf1, 0x3e, 0x3d,
        0x01, 0xf7, 0x68, 0x1e, 0xc3, 0xfc, 0x72, 0xb5, 0x54, 0xcf, 0xe7, 0x41, 0xe4, 0x4d, 0x83,
        0x55, 0x12, 0x22, 0x09, 0x78, 0xfa, 0xde, 0xa7, 0x06, 0x08, 0x23, 0xbf, 0x0f, 0xcc, 0xc1,
        0x97, 0x61, 0xc5, 0x4a, 0xe6, 0xa0, 0x11, 0xc2, 0xea, 0x74, 0x02, 0x87, 0xd5, 0xd1, 0x9d,
        0xb7, 0x7e, 0x38, 0x60, 0x53, 0x95, 0x8d, 0x25, 0x77, 0x10, 0x5e, 0x9b, 0x7f, 0xd8, 0x6e,
        0xda, 0xa2, 0x2e, 0x20, 0x4f, 0xcd, 0x8f, 0xcb, 0xbe, 0x5a, 0xe0, 0xed, 0x2c, 0x9a, 0xd4,
        0xe2, 0xaf, 0xd0, 0xa9, 0xe8, 0xad, 0x7a, 0xbc, 0xa8, 0xf2, 0xee, 0xeb, 0xf5, 0xa6, 0x99,
        0x28, 0x24, 0x6c, 0x2b, 0x75, 0x5d, 0xf8, 0xd3, 0x86, 0x17, 0xfb, 0xc0, 0x7b, 0xb3, 0x58,
        0xdb, 0xc7, 0x4b, 0xff, 0x04, 0x50, 0xe9, 0x88, 0x69, 0xc9, 0x2a, 0xab, 0xfd, 0x5b, 0x1b,
        0x8a, 0xd9, 0xec, 0x27, 0x44, 0x0e, 0x33, 0xc8, 0x6b, 0x93, 0x32, 0x48, 0xb6, 0x30, 0x43,
        0xa5,
    ];

    fn rc4(buf: &mut [u8]) {
        let mut s = CBS_KEY;
        let (mut j, mut k) = (0u8, 0u8);
        for b in buf {
            j = j.wrapping_add(1);
            k = k.wrapping_add(s[j as usize]);
            s.swap(j as usize, k as usize);
            *b ^= s[(s[j as usize].wrapping_add(s[k as usize])) as usize];
        }
    }

    fn cbs_files(d: &[u8]) -> Option<Vec<Entry>> {
        if d.len() < CBS_HEADER {
            return None;
        }
        let dir = cstr(&d[0x14..0x34]);
        let start = le32(d, 8)? as usize;
        let mut z = d.get(start..)?.to_vec();
        rc4(&mut z);
        let mut raw = vec![];
        std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(&z[..]), &mut raw).ok()?;
        let mut at = 0;
        let mut out = vec![];
        while at + CBS_ENTRY <= raw.len() {
            let len = le32(&raw, at + 16)? as usize;
            let name = cstr(&raw[at + 32..at + 64]);
            at += CBS_ENTRY;
            out.push(Entry {
                name: join(&dir, &name),
                data: raw.get(at..at.checked_add(len)?)?.to_vec(),
            });
            at += len;
        }
        (!out.is_empty()).then_some(out)
    }

    fn xps_body(d: &[u8]) -> Option<usize> {
        let mut at: usize = 0x15;
        for _ in 0..3 {
            at = at.checked_add(4 + le32(d, at)? as usize)?;
        }
        Some(at + 4)
    }

    fn xps_entry(d: &[u8], at: usize) -> Option<&[u8]> {
        let n = u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?) as usize;
        if n < XPS_ENTRY_MIN {
            return None;
        }
        d.get(at..at + n)
    }

    fn xps_files(d: &[u8]) -> Option<(Vec<Entry>, usize)> {
        let body = xps_body(d)?;
        let dir_entry = xps_entry(d, body)?;
        let dir = cstr(&dir_entry[2..66]);
        let count = le32(dir_entry, 66)?.checked_sub(2)? as usize;
        let mut at = body + dir_entry.len();
        let mut out = vec![];
        for _ in 0..count {
            let e = xps_entry(d, at)?;
            let len = le32(e, 66)? as usize;
            at += e.len();
            out.push(Entry {
                name: join(&dir, &cstr(&e[2..66])),
                data: d.get(at..at.checked_add(len)?)?.to_vec(),
            });
            at += len;
        }
        Some((out, at))
    }

    fn xps_sum(body: &[u8]) -> u32 {
        let mut sum: u32 = 0;
        for &b in body {
            sum = sum.wrapping_add((b as u32) << (sum % 24));
        }
        sum
    }

    const PSV_KEYS: [[u8; 16]; 2] = [
        [0xEA, 0x02, 0xCE, 0xEF, 0x5B, 0xB4, 0xD2, 0x99, 0x8F, 0x61, 0x19, 0x10, 0xD7, 0x7F, 0x51, 0xC6],
        [0xAB, 0x5A, 0xBC, 0x9F, 0xC1, 0xF4, 0x9D, 0xE6, 0xA0, 0x51, 0xDB, 0xAE, 0xFA, 0x51, 0x88, 0x59],
    ];
    const PSV_IV: [u8; 16] = [
        0xB3, 0x0F, 0xFE, 0xED, 0xB7, 0xDC, 0x5E, 0xB7, 0x13, 0x3D, 0xA6, 0x0D, 0x1B, 0x6B, 0x2C,
        0xDC,
    ];

    pub fn psv_signature(d: &[u8]) -> Option<[u8; 20]> {
        use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
        use hmac::Mac;
        let seed = d.get(8..0x1C)?;
        let mut key = [0u8; 0x40];
        match d.get(0x3C)? {
            1 => {
                let c = aes::Aes128::new((&PSV_KEYS[1]).into());
                let mut a = aes::Block::clone_from_slice(&seed[..16]);
                c.decrypt_block(&mut a);
                let mut b = aes::Block::clone_from_slice(&seed[..16]);
                c.encrypt_block(&mut b);
                for i in 0..16 {
                    key[i] = a[i] ^ PSV_IV[i];
                    key[16 + i] = b[i] ^ if i < 4 { seed[16 + i] } else { 0xFF };
                }
            }
            2 => {
                let c = aes::Aes128::new((&PSV_KEYS[0]).into());
                let mut buf = [0u8; 0x40];
                buf[..0x14].copy_from_slice(seed);
                let mut prev = PSV_IV;
                for blk in buf.chunks_mut(16) {
                    let ct: [u8; 16] = blk.try_into().unwrap_or([0; 16]);
                    let mut b = aes::Block::clone_from_slice(blk);
                    c.decrypt_block(&mut b);
                    for i in 0..16 {
                        blk[i] = b[i] ^ prev[i];
                    }
                    prev = ct;
                }
                key[..0x14].copy_from_slice(&buf[..0x14]);
            }
            _ => return None,
        }
        let mut m = <hmac::Hmac<sha1::Sha1> as Mac>::new_from_slice(&key[..0x14]).ok()?;
        m.update(&d[..0x1C]);
        m.update(&[0; 0x14]);
        m.update(d.get(0x30..)?);
        Some(m.finalize().into_bytes().into())
    }

    fn psv_sign(d: &mut [u8]) {
        if let Some(s) = psv_signature(d) {
            d[0x1C..0x30].copy_from_slice(&s);
        }
    }

    fn psv2_rebuild(original: &[u8], files: &[Entry]) -> Vec<u8> {
        let n = files.len();
        let mut head = original[..0xA0 + n * 0x3C].to_vec();
        let mut pos = head.len();
        let olds: Vec<(usize, usize)> = (0..n)
            .map(|i| {
                (
                    le32(original, 0xA0 + i * 0x3C + 56).unwrap_or_default() as usize,
                    le32(original, 0xA0 + i * 0x3C + 16).unwrap_or_default() as usize,
                )
            })
            .collect();
        let mut news = vec![];
        for (i, f) in files.iter().enumerate() {
            let at = 0xA0 + i * 0x3C;
            put32(&mut head, at + 16, f.data.len() as u32);
            put32(&mut head, at + 56, pos as u32);
            news.push((pos, f.data.len()));
            pos += f.data.len();
        }
        put32(&mut head, 0x40, files.iter().map(|f| f.data.len() as u32).sum());
        for k in 0..4 {
            let at = 0x44 + k * 8;
            let old = le32(original, at).unwrap_or_default() as usize;
            if let Some(i) = olds.iter().position(|o| o.0 == old && o.1 > 0) {
                put32(&mut head, at, news[i].0 as u32);
                put32(&mut head, at + 4, news[i].1 as u32);
            }
        }
        for f in files {
            head.extend(&f.data);
        }
        head
    }

    pub fn save(kind: Kind, original: &[u8], name: &str, data: &[u8]) -> Result<Vec<u8>, String> {
        let (_, mut files) = open(original, if kind == Kind::Psx { "psx" } else { "" })
            .ok_or("La sauvegarde console originale est illisible")?;
        let idx = files
            .iter()
            .position(|f| f.name == name)
            .ok_or_else(|| format!("{name} absent de cette sauvegarde"))?;
        let same = files[idx].data.len() == data.len();
        if files[idx].data == data && !matches!(kind, Kind::Psv1 | Kind::Psv2) {
            return Ok(original.to_vec());
        }
        files[idx].data = data.to_vec();
        let mut other_changed = false;
        if super::dothack::is_slot_file(name) {
            let folder = name.rsplit_once('/').map_or("", |x| x.0).to_string();
            if let Some(s) = files
                .iter()
                .position(|f| super::dothack::is_system_file(&f.name) && f.name.starts_with(&folder))
            {
                if let Some(n) = super::dothack::system_after(name, &files[s].data, data) {
                    other_changed = n != files[s].data;
                    files[s].data = n;
                }
            }
        }
        Ok(match kind {
            Kind::Mcs => {
                if data.is_empty() || data.len() % 0x2000 != 0 {
                    return Err("Une sauvegarde MCS doit être multiple de 8 Ko".into());
                }
                let mut h = original[..0x80].to_vec();
                if !same {
                    let old = le32(&h, 4);
                    put32(&mut h, 4, data.len() as u32);
                    if le32(&h, 0x38) == old {
                        put32(&mut h, 0x38, data.len() as u32);
                    }
                    h[0x7F] = h[..0x7F].iter().fold(0, |a, b| a ^ b);
                }
                [h, data.to_vec()].concat()
            }
            Kind::Psx => [&original[..0x36], data].concat(),
            Kind::Psv1 => {
                let mut out = [&original[..0x84], data].concat();
                if !same {
                    let old = le32(&out, 0x40);
                    put32(&mut out, 0x40, data.len() as u32);
                    if le32(&out, 0x5C) == old {
                        put32(&mut out, 0x5C, data.len() as u32);
                    }
                }
                psv_sign(&mut out);
                out
            }
            Kind::Psv2 => {
                let mut out = if same && !other_changed {
                    let at = 0xA0 + idx * 0x3C;
                    let pos = le32(original, at + 56).unwrap_or_default() as usize;
                    let mut o = original.to_vec();
                    o[pos..pos + data.len()].copy_from_slice(data);
                    o
                } else {
                    psv2_rebuild(original, &files)
                };
                psv_sign(&mut out);
                out
            }
            Kind::Psu => {
                let mut out = original[..3 * PSU_ENTRY].to_vec();
                let mut at = 3 * PSU_ENTRY;
                for f in &files {
                    let mut e = original[at..at + PSU_ENTRY].to_vec();
                    let old = le32(&e, 4).unwrap_or_default() as usize;
                    put32(&mut e, 4, f.data.len() as u32);
                    out.extend(e);
                    out.extend(&f.data);
                    let pad = original
                        .get(at + PSU_ENTRY + old)
                        .copied()
                        .filter(|_| old % 1024 != 0)
                        .unwrap_or(0xFF);
                    out.resize(out.len() + (1024 - f.data.len() % 1024) % 1024, pad);
                    at += PSU_ENTRY + old.div_ceil(1024) * 1024;
                }
                out
            }
            Kind::Max => {
                let n = le32(original, 0x54).unwrap_or_default() as usize;
                let raw = super::lzari::decompress(&original[MAX_HEADER - 4..])
                    .ok_or("Données MAX illisibles")?;
                let mut packed = vec![];
                let mut at = 0;
                for f in files.iter().take(n) {
                    let len = le32(&raw, at).unwrap_or_default() as usize;
                    packed.extend((f.data.len() as u32).to_le_bytes());
                    packed.extend(&raw[at + 4..at + 36]);
                    packed.extend(&f.data);
                    packed.resize(max_next(packed.len()), 0);
                    at = max_next(at + 36 + len);
                }
                let stream = super::lzari::compress(&packed);
                let old_stream = original.len() - (MAX_HEADER - 4);
                let old_size = le32(original, 0x50).unwrap_or_default() as usize;
                let mut out = original[..MAX_HEADER - 4].to_vec();
                put32(
                    &mut out,
                    0x50,
                    (old_size + stream.len()).saturating_sub(old_stream) as u32,
                );
                out.extend(stream);
                if le32(original, 12) != Some(0) {
                    put32(&mut out, 12, 0);
                    let c = crc32(&out);
                    put32(&mut out, 12, c);
                }
                out
            }
            Kind::Cbs => {
                let start = le32(original, 8).unwrap_or_default() as usize;
                let mut z = original[start..].to_vec();
                rc4(&mut z);
                let mut old = vec![];
                std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(&z[..]), &mut old)
                    .map_err(|e| e.to_string())?;
                let mut raw = vec![];
                let mut at = 0;
                for f in &files {
                    let mut e = old[at..at + CBS_ENTRY].to_vec();
                    let len = le32(&e, 16).unwrap_or_default() as usize;
                    put32(&mut e, 16, f.data.len() as u32);
                    raw.extend(e);
                    raw.extend(&f.data);
                    at += CBS_ENTRY + len;
                }
                let mut enc = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
                std::io::Write::write_all(&mut enc, &raw).map_err(|e| e.to_string())?;
                let mut z = enc.finish().map_err(|e| e.to_string())?;
                rc4(&mut z);
                let mut out = original[..start].to_vec();
                put32(&mut out, 0x0C, raw.len() as u32);
                put32(&mut out, 0x10, z.len() as u32);
                out.extend(z);
                out
            }
            Kind::Xps => {
                let body = xps_body(original).ok_or("En-tête XPS illisible")?;
                let (_, end) = xps_files(original).ok_or("Fichiers XPS illisibles")?;
                let first = xps_entry(original, body).ok_or("Entrée XPS illisible")?.len();
                let mut out = original[..body + first].to_vec();
                let mut at = body + first;
                for f in &files {
                    let mut e = xps_entry(original, at).ok_or("Entrée XPS illisible")?.to_vec();
                    let (n, len) = (e.len(), le32(&e, 66).unwrap_or_default() as usize);
                    put32(&mut e, 66, f.data.len() as u32);
                    out.extend(e);
                    out.extend(&f.data);
                    at += n + len;
                }
                let body_len = (out.len() - body) as u32;
                put32(&mut out, body - 4, body_len);
                if original.len() == end + 4 {
                    let stored = le32(original, end).unwrap_or_default();
                    let sum = if stored == 0 { 0 } else { xps_sum(&out[body..]) };
                    out.extend(sum.to_le_bytes());
                }
                out
            }
        })
    }
}
