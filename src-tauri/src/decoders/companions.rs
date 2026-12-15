//! Recherche générique de sommes de contrôle (`sumfind`), correctifs de sommes post-édition
//! pour les formats binaires connus, et mise à jour des fichiers compagnons.

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

// ------------------------------------------------------------------ Détecteur générique de somme (sumfind)

pub mod sumfind {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Algo {
        Crc32,
        Crc32c,
        Adler32,
        Fletcher32,
        Fnv1a32,
        Sum32,
        Words32,
        Crc16Ccitt,
        Crc16Arc,
        Sum16,
        Sum8,
        Xor8,
        Md5,
        Sha1,
        Sha256,
    }

    pub const ALGOS: [Algo; 15] = [
        Algo::Crc32,
        Algo::Crc32c,
        Algo::Adler32,
        Algo::Fletcher32,
        Algo::Fnv1a32,
        Algo::Sum32,
        Algo::Words32,
        Algo::Crc16Ccitt,
        Algo::Crc16Arc,
        Algo::Sum16,
        Algo::Sum8,
        Algo::Xor8,
        Algo::Md5,
        Algo::Sha1,
        Algo::Sha256,
    ];

    impl Algo {
        pub fn name(self) -> &'static str {
            match self {
                Algo::Crc32 => "CRC-32",
                Algo::Crc32c => "CRC-32C",
                Algo::Adler32 => "Adler-32",
                Algo::Fletcher32 => "Fletcher-32",
                Algo::Fnv1a32 => "FNV-1a (32 bits)",
                Algo::Sum32 => "Somme des octets (32 bits)",
                Algo::Words32 => "Somme des mots 32 bits",
                Algo::Crc16Ccitt => "CRC-16/CCITT",
                Algo::Crc16Arc => "CRC-16/ARC",
                Algo::Sum16 => "Somme des octets (16 bits)",
                Algo::Sum8 => "Somme des octets (8 bits)",
                Algo::Xor8 => "XOR des octets",
                Algo::Md5 => "MD5",
                Algo::Sha1 => "SHA-1",
                Algo::Sha256 => "SHA-256",
            }
        }

        pub fn width(self) -> usize {
            match self {
                Algo::Crc16Ccitt | Algo::Crc16Arc | Algo::Sum16 => 2,
                Algo::Sum8 | Algo::Xor8 => 1,
                Algo::Md5 => 16,
                Algo::Sha1 => 20,
                Algo::Sha256 => 32,
                _ => 4,
            }
        }

        fn is_hash(self) -> bool {
            self.width() > 4
        }

        fn value(self, d: &[u8]) -> u64 {
            match self {
                Algo::Crc32 => {
                    let mut h = flate2::Crc::new();
                    h.update(d);
                    h.sum() as u64
                }
                Algo::Crc32c => {
                    let mut c = !0u32;
                    for &b in d {
                        c ^= b as u32;
                        for _ in 0..8 {
                            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
                        }
                    }
                    !c as u64
                }
                Algo::Adler32 => {
                    let (mut a, mut b) = (1u32, 0u32);
                    for chunk in d.chunks(5552) {
                        for &x in chunk {
                            a += x as u32;
                            b += a;
                        }
                        a %= 65521;
                        b %= 65521;
                    }
                    ((b << 16) | a) as u64
                }
                Algo::Fletcher32 => {
                    let (mut a, mut b) = (0u32, 0u32);
                    for w in d.chunks(2) {
                        let v = u16::from_le_bytes([w[0], *w.get(1).unwrap_or(&0)]) as u32;
                        a = (a + v) % 65535;
                        b = (b + a) % 65535;
                    }
                    ((b << 16) | a) as u64
                }
                Algo::Fnv1a32 => d
                    .iter()
                    .fold(0x811C_9DC5u32, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193))
                    as u64,
                Algo::Sum32 => d.iter().fold(0u32, |s, &b| s.wrapping_add(b as u32)) as u64,
                Algo::Words32 => d.chunks(4).fold(0u32, |s, w| {
                    let mut b = [0u8; 4];
                    b[..w.len()].copy_from_slice(w);
                    s.wrapping_add(u32::from_le_bytes(b))
                }) as u64,
                Algo::Crc16Ccitt => {
                    let mut c = 0xFFFFu16;
                    for &b in d {
                        c ^= (b as u16) << 8;
                        for _ in 0..8 {
                            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
                        }
                    }
                    c as u64
                }
                Algo::Crc16Arc => {
                    let mut c = 0u16;
                    for &b in d {
                        c ^= b as u16;
                        for _ in 0..8 {
                            c = if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 };
                        }
                    }
                    c as u64
                }
                Algo::Sum16 => d.iter().fold(0u16, |s, &b| s.wrapping_add(b as u16)) as u64,
                Algo::Sum8 => d.iter().fold(0u8, |s, &b| s.wrapping_add(b)) as u64,
                Algo::Xor8 => d.iter().fold(0u8, |s, &b| s ^ b) as u64,
                _ => 0,
            }
        }

        fn bytes(self, d: &[u8], be: bool) -> Vec<u8> {
            match self {
                Algo::Md5 => Md5::digest(d).to_vec(),
                Algo::Sha1 => Sha1::digest(d).to_vec(),
                Algo::Sha256 => Sha256::digest(d).to_vec(),
                _ => {
                    let w = self.width();
                    let v = self.value(d).to_le_bytes();
                    let mut b = v[..w].to_vec();
                    if be {
                        b.reverse();
                    }
                    b
                }
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Span {
        After,
        Before,
        Zeroed,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Sum {
        pub algo: Algo,
        pub at: usize,
        pub be: bool,
        pub span: Span,
    }

    impl Sum {
        fn compute(&self, d: &[u8]) -> Option<Vec<u8>> {
            let w = self.algo.width();
            if self.at.checked_add(w)? > d.len() {
                return None;
            }
            Some(match self.span {
                Span::After => self.algo.bytes(&d[self.at + w..], self.be),
                Span::Before => self.algo.bytes(&d[..self.at], self.be),
                Span::Zeroed => {
                    let mut z = d.to_vec();
                    z[self.at..self.at + w].fill(0);
                    self.algo.bytes(&z, self.be)
                }
            })
        }

        pub fn holds(&self, d: &[u8]) -> bool {
            self.compute(d)
                .is_some_and(|v| d.get(self.at..self.at + v.len()) == Some(&v[..]))
        }

        pub fn fix(&self, d: &mut [u8]) -> Result<(), String> {
            let v = self
                .compute(d)
                .ok_or_else(|| "Le fichier est trop court pour sa somme de contrôle".to_string())?;
            d[self.at..self.at + v.len()].copy_from_slice(&v);
            Ok(())
        }

        pub fn describe(&self) -> String {
            let span = match self.span {
                Span::After => "les octets suivants",
                Span::Before => "les octets précédents",
                Span::Zeroed => "tout le fichier (empreinte à zéro)",
            };
            let order = if self.algo.width() > 1 && !self.algo.is_hash() {
                if self.be {
                    ", big-endian"
                } else {
                    ", little-endian"
                }
            } else {
                ""
            };
            format!("{} à 0x{:X}{order}, sur {span}", self.algo.name(), self.at)
        }
    }

    pub fn find(d: &[u8], others: &[Vec<u8>]) -> Vec<Sum> {
        let n = d.len();
        if !(8..=32 << 20).contains(&n) {
            return vec![];
        }
        let step = if n <= 1 << 20 { 1 } else { 4 };
        let near = |w: usize| -> Vec<usize> {
            let mut v: Vec<usize> = (0..=64.min(n - w)).step_by(step).collect();
            v.extend((0..=64.min(n - w)).step_by(step).map(|k| n - w - k));
            v.sort_unstable();
            v.dedup();
            v
        };
        let mut out = vec![];
        for algo in ALGOS {
            let w = algo.width();
            if w >= n {
                continue;
            }
            let places = if algo.is_hash() || w == 1 {
                vec![0, n - w]
            } else {
                near(w)
            };
            for &at in &places {
                for span in [Span::After, Span::Before, Span::Zeroed] {
                    if (span == Span::After && at + w == n) || (span == Span::Before && at == 0) {
                        continue;
                    }
                    let stored = &d[at..at + w];
                    if stored.iter().all(|&b| b == 0) || stored.iter().all(|&b| b == 0xFF) {
                        continue;
                    }
                    for be in if w == 1 || algo.is_hash() {
                        vec![false]
                    } else {
                        vec![false, true]
                    } {
                        let s = Sum { algo, at, be, span };
                        if s.holds(d)
                            && others
                                .iter()
                                .filter(|o| o.len() == n && o[..] != d[..])
                                .all(|o| s.holds(o))
                        {
                            out.push(s);
                        }
                    }
                }
            }
        }
        out
    }
}

// ------------------------------------------------------------------ Helpers binaires sûrs

fn u16le(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32le(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn u32be(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn i32le(d: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn crc32_raw(mut c: u32, d: &[u8]) -> u32 {
    static T: OnceLock<[u32; 256]> = OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut v = i as u32;
            for _ in 0..8 {
                v = if v & 1 != 0 { 0xEDB8_8320 ^ (v >> 1) } else { v >> 1 };
            }
            *e = v;
        }
        t
    });
    for &b in d {
        c = t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c
}

fn crc32_std(d: &[u8]) -> u32 {
    !crc32_raw(!0, d)
}

fn crc16_ccitt_inv(b: &[u8]) -> u16 {
    let mut r: u32 = 0xFFFF;
    for &t in b {
        r ^= u32::from(t) << 8;
        for _ in 0..8 {
            r = if r & 0x8000 != 0 {
                (r << 1) ^ 0x1021
            } else {
                r << 1
            };
            r &= 0xFFFF;
        }
    }
    (r ^ 0xFFFF) as u16
}

// ------------------------------------------------------------------ Recalcul des sommes binaires connues

/// Vérifie sur `orig` si le buffer correspond exactement à un format binaire à somme de contrôle
/// connu (avec empreinte initiale valide) et, si oui, met à jour les sommes dans `edited`.
pub fn fix_binary_checksums(orig: &[u8], edited: &mut Vec<u8>) -> Option<&'static str> {
    if orig.len() != edited.len() {
        return None;
    }

    // ASTLIBRA Revision: `ALBR_SAV`, 2 CRC-32 sur les 8 derniers octets.
    if orig.len() >= 0x73D0 && orig.starts_with(b"ALBR_SAV") {
        let n = orig.len();
        let body = n - 8;
        let left = body - 400;
        if u32le(orig, n - 8) == Some(crc32_std(&orig[..left]))
            && u32le(orig, n - 4) == Some(crc32_std(&orig[left..body]))
        {
            let l = crc32_std(&edited[..left]);
            let r = crc32_std(&edited[left..body]);
            edited[n - 8..n - 4].copy_from_slice(&l.to_le_bytes());
            edited[n - 4..].copy_from_slice(&r.to_le_bytes());
            return Some("ASTLIBRA Revision");
        }
    }

    // Bayonetta PC (70 992 octets, magic 0x20090217, XOR mots 32 bits à 0x14).
    if orig.len() == 70_992 && u32le(orig, 0) == Some(0x2009_0217) {
        let xor_words = |d: &[u8]| -> u32 {
            d[0x18..]
                .chunks_exact(4)
                .fold(0u32, |a, c| a ^ u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        };
        if u32le(orig, 0x14) == Some(xor_words(orig)) {
            let x = xor_words(edited);
            edited[0x14..0x18].copy_from_slice(&x.to_le_bytes());
            return Some("Bayonetta");
        }
    }

    // Dead Space 2 (`RGMH` + `20CM` à 0x2834).
    if orig.len() > 0x2A00 && orig.starts_with(b"RGMH") && orig.get(0x2834..0x2838) == Some(b"20CM") {
        let mc02 = 0x2834usize;
        let mc02_sum = |b: &[u8]| -> u32 {
            static T: OnceLock<[u32; 256]> = OnceLock::new();
            let t = T.get_or_init(|| {
                let mut t = [0u32; 256];
                for (i, e) in t.iter_mut().enumerate() {
                    let mut c = (i as u32) << 24;
                    for _ in 0..8 {
                        c = if c & 0x8000_0000 != 0 {
                            (c << 1) ^ 0x04C1_1DB7
                        } else {
                            c << 1
                        };
                    }
                    *e = c;
                }
                t
            });
            if b.len() < 4 {
                return 0;
            }
            let (b0, b1, b2, b3) = (
                u32::from(b[0]),
                u32::from(b[1]),
                u32::from(b[2]),
                u32::from(b[3]),
            );
            let mut s = !((b2 << 8) | ((b0 << 24) | (b0 >> 8)) | ((b1 << 16) | (b1 >> 16)) | b3);
            for &x in &b[4..] {
                s = t[((s >> 24) & 0xFF) as usize] ^ (u32::from(x) | (s << 8));
            }
            !s
        };
        let hash = |d: &[u8], at: usize, len: usize, init: u32| -> u32 {
            d[at..at + len]
                .iter()
                .fold(init, |r, &b| r.wrapping_mul(0x1003F).wrapping_add(u32::from(b)))
        };
        if let (Some(total), Some(c0), Some(c1), Some(len1)) = (
            u32le(orig, mc02 + 4).map(|x| x as usize),
            u32le(orig, mc02 + 8).map(|x| x as usize),
            u32le(orig, mc02 + 12).map(|x| x as usize),
            u32le(orig, 0x28BC).map(|x| x as usize),
        ) {
            if total == c0.saturating_add(c1).saturating_add(0x1C)
                && mc02 + 0x1C + c0 + c1 <= orig.len()
                && 0x29C0 + len1 <= orig.len()
            {
                let start = mc02 + 0x1C;
                if u32le(orig, mc02 + 16) == Some(mc02_sum(&orig[start..start + c0]))
                    && u32le(orig, mc02 + 20) == Some(mc02_sum(&orig[start + c0..start + c0 + c1]))
                    && u32le(orig, mc02 + 24) == Some(mc02_sum(&orig[mc02..mc02 + 0x18]))
                {
                    edited[0x2854..0x2858].fill(0);
                    let h = hash(edited, 0x29C0, len1, hash(edited, 0x2850, 0x170, 0));
                    edited[0x2854..0x2858].copy_from_slice(&h.to_le_bytes());
                    let s0 = mc02_sum(&edited[start..start + c0]);
                    let s1 = mc02_sum(&edited[start + c0..start + c0 + c1]);
                    edited[mc02 + 16..mc02 + 20].copy_from_slice(&s0.to_le_bytes());
                    edited[mc02 + 20..mc02 + 24].copy_from_slice(&s1.to_le_bytes());
                    let s2 = mc02_sum(&edited[mc02..mc02 + 0x18]);
                    edited[mc02 + 24..mc02 + 28].copy_from_slice(&s2.to_le_bytes());
                    return Some("Dead Space 2");
                }
            }
        }
    }

    // Dead Rising 1 (508 000 octets, blocs de 20 octets)
    if orig.len() == 508_000 && orig[..4] == [0x01, 0x10, 0, 0] {
        let block_sums = |b: &[u8]| -> (u16, u16) {
            let (mut l, mut h) = (0u16, 0u16);
            for (i, &x) in b.iter().enumerate() {
                l = l.wrapping_add(u16::from(x));
                h = if i % 2 == 0 {
                    h.wrapping_add(u16::from(x))
                } else {
                    h.wrapping_sub(u16::from(x))
                };
            }
            (l, h)
        };
        let all_ok = (0..orig.len()).step_by(20).all(|at| {
            let (l, h) = block_sums(&orig[at..at + 16]);
            orig[at + 16..at + 18] == l.to_le_bytes() && orig[at + 18..at + 20] == h.to_le_bytes()
        });
        if all_ok {
            for at in (0..edited.len()).step_by(20) {
                let (l, h) = block_sums(&edited[at..at + 16]);
                edited[at + 16..at + 18].copy_from_slice(&l.to_le_bytes());
                edited[at + 18..at + 20].copy_from_slice(&h.to_le_bytes());
            }
            return Some("Dead Rising");
        }
    }

    // Dead Rising 2 & Off the Record
    if orig.len() == 303_724 || orig.len() == 257_294 {
        fn crc_dr2(d: &[u8]) -> u32 {
            static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
            let t = TABLE.get_or_init(|| {
                let mut t = [0u32; 256];
                for (i, e) in t.iter_mut().enumerate() {
                    let mut c = (i as u32) << 24;
                    for _ in 0..8 {
                        c = if c & 0x8000_0000 != 0 {
                            (c << 1) ^ 0xEDB8_8320
                        } else {
                            c << 1
                        };
                    }
                    *e = c;
                }
                t
            });
            d.iter().fold(0u32, |c, &b| {
                (c << 8) ^ t[((c >> 24) as u8 ^ b.reverse_bits()) as usize]
            })
        }
        let secs: &[(usize, usize)] = if orig.len() == 303_724 {
            &[(0, 0x4A104)]
        } else {
            &[
                (0, 0x199),
                (0x6E8, 0x108D),
                (0x1770, 0x20E1),
                (0xA028, 0x24AE6),
                (0x29BF8, 0x3EBAE),
            ]
        };
        let ok = secs.iter().all(|&(a, z)| {
            orig.get(a..a + 4) == orig.get(z..z + 4)
                && u32le(orig, a) == Some(crc_dr2(&orig[a + 4..z]))
        });
        if ok {
            for &(a, z) in secs {
                let c = crc_dr2(&edited[a + 4..z]).to_le_bytes();
                edited[a..a + 4].copy_from_slice(&c);
                edited[z..z + 4].copy_from_slice(&c);
            }
            return Some("Dead Rising 2");
        }
    }

    // The Evil Within (`inventory.zwei`): MD5 replié sur 4 octets BE en tête
    if orig.len() > 4096 && orig.windows(12).any(|w| w == b"zwei/player/") {
        let fold = |d: &[u8]| -> u32 {
            let h = Md5::digest(d);
            let be = |a: usize| u32::from_be_bytes([h[a], h[(a + 1) % 16], h[(a + 2) % 16], h[(a + 3) % 16]]);
            let f = (be(10) ^ be(14)) ^ (be(2) ^ be(6));
            (((f >> 16) & 0xFF) << 24) | (((f >> 24) & 0xFF) << 16) | ((f & 0xFF) << 8) | ((f >> 8) & 0xFF)
        };
        if u32be(orig, 0) == Some(fold(&orig[4..])) {
            let sum = fold(&edited[4..]);
            edited[..4].copy_from_slice(&sum.to_be_bytes());
            return Some("The Evil Within");
        }
    }

    // Trails of Cold Steel IV (1 463 976 octets, CRC-32 graine len-16)
    if orig.len() == 0x1656A8
        && u32le(orig, 0) == Some(3)
        && u32le(orig, 4) == Some(2)
        && u32le(orig, 8) == Some(0x1656A8)
    {
        let cs4_sum = |d: &[u8]| crc32_raw((d.len() as u32).wrapping_sub(16), &d[16..]);
        if u32le(orig, 12) == Some(cs4_sum(orig)) {
            let c = cs4_sum(edited);
            edited[12..16].copy_from_slice(&c.to_le_bytes());
            return Some("Trails of Cold Steel IV");
        }
    }

    // Final Fantasy VII PC
    if orig.len() == 9 + 15 * 0x10F4 {
        let all_ok = (0..15).all(|i| {
            let s = 9 + i * 0x10F4;
            let sl = &orig[s..s + 0x10F4];
            sl[4..].iter().all(|&b| b == 0) || u16le(sl, 0) == Some(crc16_ccitt_inv(&sl[4..4 + 0x10F0]))
        });
        let has_used = (0..15).any(|i| {
            let s = 9 + i * 0x10F4;
            !orig[s + 4..s + 0x10F4].iter().all(|&b| b == 0)
        });
        if all_ok && has_used {
            for i in 0..15 {
                let s = 9 + i * 0x10F4;
                if edited[s + 4..s + 0x10F4].iter().all(|&b| b == 0) {
                    continue;
                }
                let c = crc16_ccitt_inv(&edited[s + 4..s + 4 + 0x10F0]);
                edited[s..s + 2].copy_from_slice(&c.to_le_bytes());
            }
            return Some("Final Fantasy VII");
        }
    }

    // Final Fantasy X & Final Fantasy X-2 (CRC-16 table spécifique)
    if orig.len() >= 0x64F8 && orig.len() <= 0x40000 {
        let crc16_ffx = |d: &[u8]| -> u16 {
            static TABLE: OnceLock<[u16; 256]> = OnceLock::new();
            let t = TABLE.get_or_init(|| {
                let mut t = [0u16; 256];
                for (i, e) in t.iter_mut().enumerate() {
                    let mut c = (i as u16) << 8;
                    for _ in 0..8 {
                        c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
                    }
                    *e = c;
                }
                t[255] = 0;
                t
            });
            d.iter()
                .fold(0xFFFFu16, |c, &b| t[((c >> 8) as u8 ^ b) as usize] ^ (c << 8))
                ^ 0xFFFF
        };
        if (0x64F8..=0x6900).contains(&orig.len()) {
            let sum_ffx = |d: &[u8]| -> u16 {
                let mut v = d[0x40..0x64F8].to_vec();
                v[0x64F4 - 0x40..0x64F4 - 0x40 + 2].fill(0);
                crc16_ffx(&v)
            };
            if let Some(s) = u16le(orig, 0x64F4) {
                if s == sum_ffx(orig) && u16le(orig, 0x1A) == Some(s) {
                    let ns = sum_ffx(edited).to_le_bytes();
                    edited[0x64F4..0x64F6].copy_from_slice(&ns);
                    edited[0x1A..0x1C].copy_from_slice(&ns);
                    return Some("Final Fantasy X");
                }
            }
        }
        if orig.len() >= 0x1626C {
            let sum_ffx2 = |d: &[u8], zero: usize| -> u16 {
                let mut v = d[0x40..0x1626C].to_vec();
                v[0x16268 - 0x40..0x16268 - 0x40 + zero].fill(0);
                crc16_ffx(&v)
            };
            if let Some(s) = u16le(orig, 0x16268) {
                if (s == sum_ffx2(orig, 2) || s == sum_ffx2(orig, 4)) && u16le(orig, 0x1A) == Some(s) {
                    edited[0x16268..0x1626C].fill(0);
                    let ns = sum_ffx2(edited, 4).to_le_bytes();
                    edited[0x16268..0x1626A].copy_from_slice(&ns);
                    edited[0x1A..0x1C].copy_from_slice(&ns);
                    return Some("Final Fantasy X-2");
                }
            }
        }
    }

    // Ghost of Tsushima Director's Cut PC
    if orig.len() >= 0x200 && u32le(orig, 0) == Some(334) {
        if let (Some(sz), Some(ver)) = (u32le(orig, 4).map(|x| x as usize), u32le(orig, 12)) {
            if (48..=64).contains(&ver) && sz >= 0x200 && sz <= orig.len() {
                let got_sum = |d: &[u8]| -> u32 {
                    let v = u32le(d, 12).unwrap_or(0);
                    d[16..sz]
                        .iter()
                        .fold(0u32, |s, &b| s.wrapping_add(u32::from(b)))
                        .wrapping_add(sz as u32)
                        .wrapping_add(334)
                        .wrapping_add(v)
                };
                if u32le(orig, 8) == Some(got_sum(orig)) {
                    let c = got_sum(edited);
                    edited[8..12].copy_from_slice(&c.to_le_bytes());
                    return Some("Ghost of Tsushima");
                }
            }
        }
    }

    // GTA: San Andreas (PC original, 202 752 octets, marqueurs `BLOCK`)
    if orig.len() == 202_752 && orig.starts_with(b"BLOCK") {
        let sum_sa = |d: &[u8]| d[..202_748].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
        if u32le(orig, 202_748) == Some(sum_sa(orig)) {
            let s = sum_sa(edited);
            edited[202_748..].copy_from_slice(&s.to_le_bytes());
            return Some("GTA: San Andreas");
        }
    }

    // The Binding of Isaac: Rebirth / Repentance
    if orig.len() > 0x100 && orig.starts_with(b"ISAACNGSAVE") {
        const ISAAC_CRC: [u32; 256] = [
            0x00000000, 0x09073096, 0x120E612C, 0x1B0951BA, 0xFF6DC419, 0xF66AF48F, 0xED63A535, 0xE46495A3,
            0xFEDB8832, 0xF7DCB8A4, 0xECD5E91E, 0xE5D2D988, 0x01B64C2B, 0x08B17CBD, 0x13B82D07, 0x1ABF1D91,
            0xFDB71064, 0xF4B020F2, 0xEFB97148, 0xE6BE41DE, 0x02DAD47D, 0x0BDDE4EB, 0x10D4B551, 0x19D385C7,
            0x036C9856, 0x0A6BA8C0, 0x1162F97A, 0x1865C9EC, 0xFC015C4F, 0xF5066CD9, 0xEE0F3D63, 0xE7080DF5,
            0xFB6E20C8, 0xF269105E, 0xE96041E4, 0xE0677172, 0x0403E4D1, 0x0D04D447, 0x160D85FD, 0x1F0AB56B,
            0x05B5A8FA, 0x0CB2986C, 0x17BBC9D6, 0x1EBCF940, 0xFAD86CE3, 0xF3DF5C75, 0xE8D60DCF, 0xE1D13D59,
            0x06D930AC, 0x0FDE003A, 0x14D75180, 0x1DD06116, 0xF9B4F4B5, 0xF0B3C423, 0xEBBA9599, 0xE2BDA50F,
            0xF802B89E, 0xF1058808, 0xEA0CD9B2, 0xE30BE924, 0x076F7C87, 0x0E684C11, 0x15611DAB, 0x1C662D3D,
            0xF6DC4190, 0xFFDB7106, 0xE4D220BC, 0xEDD5102A, 0x09B18589, 0x00B6B51F, 0x1BBFE4A5, 0x12B8D433,
            0x0807C9A2, 0x0100F934, 0x1A09A88E, 0x130E9818, 0xF76A0DBB, 0xFE6D3D2D, 0xE5646C97, 0xEC635C01,
            0x0B6B51F4, 0x026C6162, 0x196530D8, 0x1062004E, 0xF40695ED, 0xFD01A57B, 0xE608F4C1, 0xEF0FC457,
            0xF5B0D9C6, 0xFCB7E950, 0xE7BEB8EA, 0xEEB9887C, 0x0ADD1DDF, 0x03DA2D49, 0x18D37CF3, 0x11D44C65,
            0x0DB26158, 0x04B551CE, 0x1FBC0074, 0x16BB30E2, 0xF2DFA541, 0xFBD895D7, 0xE0D1C46D, 0xE9D6F4FB,
            0xF369E96A, 0xFA6ED9FC, 0xE1678846, 0xE860B8D0, 0x0C042D73, 0x05031DE5, 0x1E0A4C5F, 0x170D7CC9,
            0xF005713C, 0xF90241AA, 0xE20B1010, 0xEB0C2086, 0x0F68B525, 0x066F85B3, 0x1D66D409, 0x1461E49F,
            0x0EDEF90E, 0x07D9C998, 0x1CD09822, 0x15D7A8B4, 0xF1B33D17, 0xF8B40D81, 0xE3BD5C3B, 0xEABA6CAD,
            0xEDB88320, 0xE4BFB3B6, 0xFFB6E20C, 0xF6B1D29A, 0x12D54739, 0x1BD277AF, 0x00DB2615, 0x09DC1683,
            0x13630B12, 0x1A643B84, 0x016D6A3E, 0x086A5AA8, 0xEC0ECF0B, 0xE509FF9D, 0xFE00AE27, 0xF7079EB1,
            0x100F9344, 0x1908A3D2, 0x0201F268, 0x0B06C2FE, 0xEF62575D, 0xE66567CB, 0xFD6C3671, 0xF46B06E7,
            0xEED41B76, 0xE7D32BE0, 0xFCDA7A5A, 0xF5DD4ACC, 0x11B9DF6F, 0x18BEEFF9, 0x03B7BE43, 0x0AB08ED5,
            0x16D6A3E8, 0x1FD1937E, 0x04D8C2C4, 0x0DDFF252, 0xE9BB67F1, 0xE0BC5767, 0xFBB506DD, 0xF2B2364B,
            0xE80D2BDA, 0xE10A1B4C, 0xFA034AF6, 0xF3047A60, 0x1760EFC3, 0x1E67DF55, 0x056E8EEF, 0x0C69BE79,
            0xEB61B38C, 0xE266831A, 0xF96FD2A0, 0xF068E236, 0x140C7795, 0x1D0B4703, 0x060216B9, 0x0F05262F,
            0x15BA3BBE, 0x1CBD0B28, 0x07B45A92, 0x0EB36A04, 0xEAD7FFA7, 0xE3D0CF31, 0xF8D99E8B, 0xF1DEAE1D,
            0x1B64C2B0, 0x1263F226, 0x096AA39C, 0x006D930A, 0xE40906A9, 0xED0E363F, 0xF6076785, 0xFF005713,
            0xE5BF4A82, 0xECB87A14, 0xF7B12BAE, 0xFEB61B38, 0x1AD28E9B, 0x13D5BE0D, 0x08DCEFB7, 0x01DBDF21,
            0xE6D3D2D4, 0xEFD4E242, 0xF4DDB3F8, 0xFDDA836E, 0x19BE16CD, 0x10B9265B, 0x0BB077E1, 0x02B74777,
            0x18085AE6, 0x110F6A70, 0x0A063BCA, 0x03010B5C, 0xE7659EFF, 0xEE62AE69, 0xF56BFFD3, 0xFC6CCF45,
            0xE00AE278, 0xE90DD2EE, 0xF2048354, 0xFB03B3C2, 0x1F672661, 0x166016F7, 0x0D69474D, 0x046E77DB,
            0x1ED16A4A, 0x17D65ADC, 0x0CDF0B66, 0x05D83BF0, 0xE1BCAE53, 0xE8BB9EC5, 0xF3B2CF7F, 0xFAB5FFE9,
            0x1DBDF21C, 0x14BAC28A, 0x0FB39330, 0x06B4A3A6, 0xE2D03605, 0xEBD70693, 0xF0DE5729, 0xF9D967BF,
            0xE3667A2E, 0xEA614AB8, 0xF1681B02, 0xF86F2B94, 0x1C0BBE37, 0x150C8EA1, 0x0E05DF1B, 0x0702EF8D,
        ];
        let isaac_crc = |d: &[u8]| -> u32 {
            let mut c = !0xFEDC_BA76u32;
            for &b in d {
                c = ISAAC_CRC[((c & 0xFF) as u8 ^ b) as usize] ^ (c >> 8);
            }
            !c
        };
        let n = orig.len() - 4;
        if u32le(orig, n) == Some(isaac_crc(&orig[0x10..n])) {
            let c = isaac_crc(&edited[0x10..n]);
            edited[n..].copy_from_slice(&c.to_le_bytes());
            return Some("The Binding of Isaac");
        }
    }

    // Legend of Mana (24 576 octets, `SC`)
    if orig.len() == 24_576 && orig.starts_with(b"SC") {
        let sum_lom = |d: &[u8]| -> u32 {
            d[..0x58D0]
                .iter()
                .fold(0u32, |a, b| a.wrapping_add(*b as u32))
                .wrapping_mul(2)
                .wrapping_add(0x0414_E410)
        };
        if u32le(orig, 0x58D0) == Some(sum_lom(orig)) {
            let s = sum_lom(edited);
            edited[0x58D0..0x58D4].copy_from_slice(&s.to_le_bytes());
            return Some("Legend of Mana");
        }
    }

    // LEGO classiques (`HMGR` / `LSW1` / `LSW2`)
    if orig.starts_with(b"HMGR") && u32le(orig, 8) == Some(0x2028) && orig.len() > 0x2038 {
        let words_sum = |d: &[u8]| -> u32 {
            d.chunks_exact(4)
                .fold(0u32, |a, c| a.wrapping_add(u32::from_le_bytes([c[0], c[1], c[2], c[3]])))
        };
        let n = orig.len();
        if u32le(orig, n - 8) == Some(words_sum(&orig[0x2028..n - 8]).wrapping_add(0x5C0999)) {
            let s = words_sum(&edited[0x2028..n - 8]).wrapping_add(0x5C0999);
            edited[n - 8..n - 4].copy_from_slice(&s.to_le_bytes());
            return Some("LEGO (HMGR)");
        }
    }
    if orig.len() == 532 || orig.len() == 1008 {
        let words_sum = |d: &[u8]| -> u32 {
            d.chunks_exact(4)
                .fold(0u32, |a, c| a.wrapping_add(u32::from_le_bytes([c[0], c[1], c[2], c[3]])))
        };
        let n = orig.len();
        if u32le(orig, n - 4) == Some(words_sum(&orig[..n - 4])) {
            let s = words_sum(&edited[..n - 4]);
            edited[n - 4..].copy_from_slice(&s.to_le_bytes());
            return Some("LEGO Star Wars");
        }
    }

    // Yu-Gi-Oh! Legacy of the Duelist / Link Evolution
    if orig.len() > 20
        && u32le(orig, 0) == Some(0x54CE_29F9)
        && u32le(orig, 8) == Some(orig.len() as u32)
        && ((u32le(orig, 4) == Some(0x0471_4D02) && orig.len() == 29005)
            || (u32le(orig, 4) == Some(0x04AB_E802) && orig.len() == 44008))
    {
        let count = u32le(edited, 16).unwrap_or(0).wrapping_add(1);
        edited[16..20].copy_from_slice(&count.to_le_bytes());
        edited[12..16].fill(0);
        let crc = crc32_raw(0xFFFF_FFFF, edited);
        edited[12..16].copy_from_slice(&crc.to_le_bytes());
        return Some("Yu-Gi-Oh! Legacy of the Duelist");
    }

    // Mafia III (`GENR`)
    if orig.len() > 64 && orig.starts_with(b"GENR") {
        let n = orig.len() - 4;
        if u32le(orig, n) == Some(crc32_std(&orig[..n])) {
            let c = crc32_std(&edited[..n]);
            edited[n..].copy_from_slice(&c.to_le_bytes());
            return Some("Mafia III");
        }
    }

    // Mass Effect: Andromeda (`FBCHUNKS`)
    if orig.len() >= 18 && orig.starts_with(b"FBCHUNKS") && u16le(orig, 8) == Some(1) {
        if let (Some(meta), Some(data)) = (u32le(orig, 10).map(|x| x as usize), u32le(orig, 14).map(|x| x as usize)) {
            if meta >= 4 && data >= 4 && 18 + meta + data <= orig.len() {
                let crc_mea = |d: &[u8]| !crc32_raw(!0x1234_5678, d);
                if u32le(orig, 18) == Some(crc_mea(&orig[22..18 + meta]))
                    && u32le(orig, 18 + meta) == Some(crc_mea(&orig[22 + meta..18 + meta + data]))
                {
                    let c1 = crc_mea(&edited[22..18 + meta]);
                    let c2 = crc_mea(&edited[22 + meta..18 + meta + data]);
                    edited[18..22].copy_from_slice(&c1.to_le_bytes());
                    edited[18 + meta..22 + meta].copy_from_slice(&c2.to_le_bytes());
                    return Some("Mass Effect: Andromeda");
                }
            }
        }
    }

    // NieR Replicant ver.1.22474487139... (`GAMEDATA`, 295 424 octets)
    if orig.len() == 295_424 {
        let head = 33_120usize;
        let slot = 37_472usize;
        let ok = (0..7).all(|i| {
            let b = head + i * slot;
            let s: u32 = orig[b..b + 3104].iter().map(|&x| u32::from(x)).sum();
            u32le(orig, b) == Some(200) && orig[b + 37456..b + 37460] == s.to_le_bytes()
        });
        if ok {
            for i in 0..7 {
                let b = head + i * slot;
                let s: u32 = edited[b..b + 3104].iter().map(|&x| u32::from(x)).sum();
                edited[b + 37456..b + 37460].copy_from_slice(&s.to_le_bytes());
            }
            return Some("NieR Replicant");
        }
    }

    // Nioh 3 (`SAVEDATA.BIN` déchiffré par katana, 0x9001B0 - 0x158 octets)
    if orig.len() == 0x9001B0 - 0x158 {
        let sum_nioh3 = |d: &[u8]| -> u32 {
            let header = 0x158usize;
            let sum_from = 0x190 - header;
            let seed_at = 0x900190 - header;
            let seed = u64::from(u32le(d, seed_at).unwrap_or(0));
            let mut total = 0u64;
            for block in d[sum_from..sum_from + 0x900000].chunks_exact(0x400) {
                let mut a = 0u64;
                for q in block.chunks_exact(8) {
                    if let Ok(arr) = q.try_into() {
                        a = a.wrapping_add(u64::from_le_bytes(arr));
                    }
                }
                total = total.wrapping_add(a) ^ seed;
            }
            ((total / 0xFFFF_FFFF + (total & 0xFFFF_FFFF)) & 0xFFFF_FFFF) as u32
        };
        let sum_at = 0x900194 - 0x158;
        if u32le(orig, sum_at) == Some(sum_nioh3(orig)) {
            let s = sum_nioh3(edited);
            edited[sum_at..sum_at + 4].copy_from_slice(&s.to_le_bytes());
            return Some("Nioh 3");
        }
    }

    // Rune Factory 4 Special (PC: 140 424, Switch: 140 416)
    if orig.len() == 140_424 || orig.len() == 140_416 {
        let end = orig.len() - 224;
        if u32le(orig, 0) == Some(crc32_std(&orig[4..end])) {
            let c = crc32_std(&edited[4..end]);
            edited[..4].copy_from_slice(&c.to_le_bytes());
            return Some("Rune Factory 4 Special");
        }
    }

    // Sonic Adventure 2 Chao garden (`SONIC2B__ALF`, 64 Kio)
    if orig.len() == 0x10000 {
        const SA2_TABLE: [u32; 256] = [
            0x00000000, 0xC9073096, 0x920E612C, 0xA50951BA, 0xFF6DC419, 0xCA6AF48F, 0x9163A535, 0xA66495A3,
            0xFEDB8832, 0xCFDCB8A4, 0x94D5E91E, 0xA3D2D988, 0xF9B64C2B, 0xCCB17CBD, 0x97B82D07, 0xA0BF1D91,
            0xFDB71064, 0xC4B020F2, 0x9FB97148, 0xA8BE41DE, 0xF2DAD47D, 0xC7DDE4EB, 0x9CD4B551, 0xABD385C7,
            0xF36C9856, 0xC26BA8C0, 0x9962F97A, 0xAE65C9EC, 0xF4015C4F, 0xC1066CD9, 0x9A0F3D63, 0xAD080DF5,
            0xFB6E20C8, 0xD269105E, 0x896041E4, 0xBE677172, 0xE403E4D1, 0xD104D447, 0x8A0D85FD, 0xBD0AB56B,
            0xE5B5A8FA, 0xD4B2986C, 0x8FBBC9D6, 0xB8BCF940, 0xE2D86CE3, 0xD7DF5C75, 0x8CD60DCF, 0xBBD13D59,
            0xE6D930AC, 0xDFDE003A, 0x84D75180, 0xB3D06116, 0xE9B4F4B5, 0xDCB3C423, 0x87BA9599, 0xB0BDA50F,
            0xE802B89E, 0xD9058808, 0x820CD9B2, 0xB50BE924, 0xEF6F7C87, 0xDA684C11, 0x81611DAB, 0xB6662D3D,
            0xF6DC4190, 0xFFDB7106, 0xA4D220BC, 0x93D5102A, 0xC9B18589, 0xFCB6B51F, 0xA7BFE4A5, 0x90B8D433,
            0xC807C9A2, 0xF900F934, 0xA209A88E, 0x950E9818, 0xCF6A0DBB, 0xFA6D3D2D, 0xA1646C97, 0x96635C01,
            0xCB6B51F4, 0xF26C6162, 0xA96530D8, 0x9E62004E, 0xC40695ED, 0xF101A57B, 0xAA08F4C1, 0x9D0FC457,
            0xC5B0D9C6, 0xF4B7E950, 0xAFBEB8EA, 0x98B9887C, 0xC2DD1DDF, 0xF7DA2D49, 0xACD37CF3, 0x9BD44C65,
            0xCDB26158, 0xE4B551CE, 0xBFBC0074, 0x88BB30E2, 0xD2DFA541, 0xE7D895D7, 0xBCD1C46D, 0x8BD6F4FB,
            0xD369E96A, 0xE26ED9FC, 0xB9678846, 0x8E60B8D0, 0xD4042D73, 0xE1031DE5, 0xBA0A4C5F, 0x8D0D7CC9,
            0xD005713C, 0xE90241AA, 0xB20B1010, 0x850C2086, 0xDF68B525, 0xEA6F85B3, 0xB166D409, 0x8661E49F,
            0xDEDEF90E, 0xEFD9C998, 0xB4D09822, 0x83D7A8B4, 0xD9B33D17, 0xECB40D81, 0xB7BD5C3B, 0x80BA6CAD,
            0xEDB88320, 0xA4BFB3B6, 0xFFB6E20C, 0xC8B1D29A, 0x92D54739, 0xA7D277AF, 0xFCDB2615, 0xCBDC1683,
            0x93630B12, 0xA2643B84, 0xF96D6A3E, 0xCE6A5AA8, 0x940ECF0B, 0xA109FF9D, 0xFA00AE27, 0xCD079EB1,
            0x900F9344, 0xA908A3D2, 0xF201F268, 0xC506C2FE, 0x9F62575D, 0xAA6567CB, 0xF16C3671, 0xC66B06E7,
            0x9ED41B76, 0xAFD32BE0, 0xF4DA7A5A, 0xC3DD4ACC, 0x99B9DF6F, 0xACBEEFF9, 0xF7B7BE43, 0xC0B08ED5,
            0x96D6A3E8, 0xBFD1937E, 0xE4D8C2C4, 0xD3DFF252, 0x89BB67F1, 0xBCBC5767, 0xE7B506DD, 0xD0B2364B,
            0x880D2BDA, 0xB90A1B4C, 0xE2034AF6, 0xD5047A60, 0x8F60EFC3, 0xBA67DF55, 0xE16E8EEF, 0xD669BE79,
            0x8B61B38C, 0xB266831A, 0xE96FD2A0, 0xDE68E236, 0x840C7795, 0xB10B4703, 0xEA0216B9, 0xDD05262F,
            0x85BA3BBE, 0xB4BD0B28, 0xEFB45A92, 0xD8B36A04, 0x82D7FFA7, 0xB7D0CF31, 0xECD99E8B, 0xDBDEAE1D,
            0x9B64C2B0, 0x9263F226, 0xC96AA39C, 0xFE6D930A, 0xA40906A9, 0x910E363F, 0xCA076785, 0xFD005713,
            0xA5BF4A82, 0x94B87A14, 0xCFB12BAE, 0xF8B61B38, 0xA2D28E9B, 0x97D5BE0D, 0xCCDCEFB7, 0xFBDBDF21,
            0xA6D3D2D4, 0x9FD4E242, 0xC4DDB3F8, 0xF3DA836E, 0xA9BE16CD, 0x9CB9265B, 0xC7B077E1, 0xF0B74777,
            0xA8085AE6, 0x990F6A70, 0xC2063BCA, 0xF5010B5C, 0xAF659EFF, 0x9A62AE69, 0xC16BFFD3, 0xF66CCF45,
            0xA00AE278, 0x890DD2EE, 0xD2048354, 0xE503B3C2, 0xBF672661, 0x8A6016F7, 0xD169474D, 0xE66E77DB,
            0xBED16A4A, 0x8FD65ADC, 0xD4DF0B66, 0xE3D83BF0, 0xB9BCAE53, 0x8CBB9EC5, 0xD7B2CF7F, 0xE0B5FFE9,
            0xBDBDF21C, 0x84BAC28A, 0xDFB39330, 0xE8B4A3A6, 0xB2D03605, 0x87D70693, 0xDCDE5729, 0xEBD967BF,
            0xB3667A2E, 0x82614AB8, 0xD9681B02, 0xEE6F2B94, 0xB40BBE37, 0x810C8EA1, 0xDA05DF1B, 0xED02EF8D,
        ];
        const SA2_SUM_AT: [usize; 4] = [0xC81D, 0xC818, 0xC81F, 0xC81A];
        const BASE: usize = 0x3040;
        const OFF: usize = 0x24C;
        let zeroed = |d: &[u8]| -> Vec<u8> {
            let mut c = d.to_vec();
            for k in SA2_SUM_AT.into_iter().chain([0xC81B]) {
                c[BASE + OFF + k] = 0;
            }
            c
        };
        let compute = |d: &[u8]| -> u32 {
            let z = zeroed(d);
            let mut v: u32 = 0x6368_616F;
            for &b in &z[BASE..BASE + 0xC820 + OFF] {
                v = SA2_TABLE[usize::from(b ^ v as u8)] ^ (v >> 8);
            }
            0x686F_6765 ^ v
        };
        let stored = |d: &[u8]| -> u32 {
            let g = |i: usize| u32::from(d[BASE + OFF + SA2_SUM_AT[i]]);
            g(0) | g(1) << 8 | g(2) << 16 | g(3) << 24
        };
        if compute(orig) == stored(orig) {
            let v = compute(edited);
            for (i, k) in SA2_SUM_AT.into_iter().enumerate() {
                edited[BASE + OFF + k] = (v >> (8 * i)) as u8;
            }
            return Some("Sonic Adventure 2 (Chao)");
        }
    }

    // Saints Row: The Third (0x1A8E8 octets)
    if orig.len() == 0x1A8E8 && u32le(orig, 4) == Some(0) {
        let crc_sr3 = |d: &[u8]| -> u32 {
            let mut c = crc32_raw(0, &d[4..0x1A8E8]);
            let zeros = [0u8; 0x1AA00 - 0x1A8E8];
            c = crc32_raw(c, &zeros);
            c
        };
        if u32le(orig, 0) == Some(crc_sr3(orig)) {
            let c = crc_sr3(edited);
            edited[..4].copy_from_slice(&c.to_le_bytes());
            return Some("Saints Row: The Third");
        }
    }

    // Saints Row IV
    if orig.len() > 64 && u32le(orig, 0) == Some(0x050C_0914) {
        if u32le(orig, 8) == Some(crc32_raw(0, &orig[12..])) {
            let c = crc32_raw(0, &edited[12..]);
            edited[8..12].copy_from_slice(&c.to_le_bytes());
            return Some("Saints Row IV");
        }
    }

    // Samurai Warriors 2 (`save.dat`, 0x22EB4 octets)
    if orig.len() == 0x22EB4 && u16le(orig, 4) == Some(2) {
        let ck = 0x22E94usize;
        let s = orig[..ck].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
        if u32le(orig, ck) == Some(s) {
            let ns = edited[..ck].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
            edited[ck..ck + 4].copy_from_slice(&ns.to_le_bytes());
            return Some("Samurai Warriors 2");
        }
    }

    // Warriors Orochi 1 (`save.dat`, 0x24180 octets)
    if orig.len() == 0x24180 && u16le(orig, 4) == Some(2) {
        let ck = 0x24160usize;
        let s = orig[..ck].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
        if u32le(orig, ck) == Some(s) {
            let ns = edited[..ck].iter().fold(0u32, |a, &b| a.wrapping_add(u32::from(b)));
            edited[ck..ck + 4].copy_from_slice(&ns.to_le_bytes());
            return Some("Warriors Orochi");
        }
    }

    // Valheim character (`.fch`, i32 len N + N bytes + i32 64 + SHA-512)
    if let Some(n) = i32le(orig, 0).filter(|&n| n > 8).map(|n| n as usize) {
        if orig.len() == n + 72 && i32le(orig, 4 + n) == Some(64) {
            if let Some(p) = orig.get(4..4 + n) {
                if Sha512::digest(p)[..] == orig[8 + n..] {
                    let h = Sha512::digest(&edited[4..4 + n]);
                    edited[8 + n..].copy_from_slice(&h);
                    return Some("Valheim");
                }
            }
        }
    }

    // Trails in the Sky 1st Chapter (2025)
    if orig.len() >= 0x0C + 0x1F3FFC {
        let crc_sky = |d: &[u8]| crc32_raw(0x1F3FFC, &d[0x0C..0x0C + 0x1F3FFC]);
        if u32le(orig, 8) == Some(crc_sky(orig)) {
            let c = crc_sky(edited);
            edited[8..12].copy_from_slice(&c.to_le_bytes());
            return Some("Trails in the Sky 1st Chapter");
        }
    }

    // Need for Speed: Most Wanted (2005, PC 63 596 / PS2 62 689)
    if orig.len() == 63_596 || orig.len() == 62_689 {
        let n = orig.len();
        if Md5::digest(&orig[0x34..n - 16])[..] == orig[n - 16..] {
            let h = Md5::digest(&edited[0x34..n - 16]);
            edited[n - 16..].copy_from_slice(&h);
            return Some("Need for Speed: Most Wanted");
        }
    }

    // Mass Effect 2 / 3 (`.pcsav`, versions 29, 30, 59, CRC-32/BZIP2 final)
    if orig.len() >= 64 && matches!(u32le(orig, 0), Some(29 | 30 | 59)) {
        let n = orig.len() - 4;
        if u32le(orig, n) == Some(super::common::crc32_bzip2(&orig[..n])) {
            let c = super::common::crc32_bzip2(&edited[..n]);
            edited[n..].copy_from_slice(&c.to_le_bytes());
            return Some("Mass Effect 2 / 3");
        }
    }

    // Ys VIII: Lacrimosa of DANA (`savedata.dat`, 819 200 octets)
    if orig.len() == 819_200 {
        let ys8_sums = |d: &[u8]| -> (u32, u32) {
            let (mut a, mut b) = (0u32, 0u32);
            for c in d[..d.len() - 8].chunks_exact(4) {
                let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                a = a.wrapping_add(w);
                b = b.wrapping_add(!w);
            }
            (a, b)
        };
        let n = orig.len();
        let (a, b) = ys8_sums(orig);
        if orig[n - 8..n - 4] == a.to_le_bytes() && orig[n - 4..] == b.to_le_bytes() {
            let (na, nb) = ys8_sums(edited);
            edited[n - 8..n - 4].copy_from_slice(&na.to_le_bytes());
            edited[n - 4..].copy_from_slice(&nb.to_le_bytes());
            return Some("Ys VIII");
        }
    }

    None
}

// ------------------------------------------------------------------ Fichiers compagnons

fn sibling_ci(path: &Path, name: &str) -> Option<PathBuf> {
    let dir = path.parent()?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
        })
}

fn neptunia_looks(d: &[u8]) -> bool {
    if d.len() != 794_136 || d[..2] != [0, 0] {
        return false;
    }
    let credits = u32le(d, 0xF92C).unwrap_or(u32::MAX);
    let level = u16le(d, 0xF38 + 0x26).unwrap_or(0);
    let name_ok = d.get(0xF38..0xF38 + 16).is_some_and(|raw| {
        raw.iter()
            .position(|&c| c == 0)
            .is_some_and(|end| end > 0 && raw[..end].iter().all(|c| c.is_ascii_alphabetic()))
    });
    name_ok && credits <= 99_999_999 && (1..=999).contains(&level)
}

fn stardew_scalars(text: &str, depth: usize, parent: &str) -> Vec<(String, Range<usize>)> {
    let mut stack: Vec<(String, usize, bool)> = vec![];
    let mut out = vec![];
    let mut i = 0;
    while let Some(off) = text[i..].find('<') {
        let lt = i + off;
        let rest = &text[lt..];
        if rest.starts_with("<?") || rest.starts_with("<!--") || rest.starts_with("<![CDATA[") {
            let end = if rest.starts_with("<?") {
                "?>"
            } else if rest.starts_with("<!--") {
                "-->"
            } else {
                "]]>"
            };
            let Some(e) = rest.find(end) else { return out };
            if rest.starts_with("<![CDATA[") {
                if let Some(top) = stack.last_mut() {
                    top.2 = true;
                }
            }
            i = lt + e + end.len();
            continue;
        }
        let Some(gt) = rest.find('>') else { return out };
        let inner = &rest[1..gt];
        i = lt + gt + 1;
        if let Some(name) = inner.strip_prefix('/') {
            let Some((open, start, child)) = stack.pop() else {
                return out;
            };
            if open != name.trim() {
                return out;
            }
            if !child && stack.len() == depth + 1 && stack.get(depth).is_some_and(|p| p.0 == parent) {
                out.push((open, start..lt));
            }
        } else {
            if let Some(top) = stack.last_mut() {
                top.2 = true;
            }
            let name: String = inner
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '/')
                .collect();
            if !inner.ends_with('/') {
                stack.push((name, i, false));
            }
        }
    }
    out
}

/// Fichiers annexes qu'un jeu vérifie en parallèle de sa sauvegarde et qu'il faut réécrire après sauvegarde.
pub fn companion_files(path: &Path, bytes: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = vec![];

    // Persona 4 Golden : `dataNNNN.binslot` (MD5 à 0x18..0x28)
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin")) {
        let found = ["binslot", "BINslot", "BINSLOT"]
            .iter()
            .map(|e| path.with_extension(e))
            .find(|p| p.exists());
        let slot = found.unwrap_or_else(|| path.with_extension("binslot"));
        if let Ok(mut s) = std::fs::read(&slot) {
            if s.len() >= 0x28 && s.starts_with(b"SAVE") {
                let sum = Md5::digest(bytes);
                if s[0x18..0x28] != sum[..] {
                    s[0x18..0x28].copy_from_slice(&sum);
                    out.push((slot, s));
                }
            }
        }
    }

    // Hyperdimension Neptunia Re;Birth1 : `dataNNNN.savslot` (MD5 à 0x18..0x28)
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("sav")) && neptunia_looks(bytes) {
        let slot = path.with_extension("savslot");
        if let Ok(mut s) = std::fs::read(&slot) {
            if s.len() == 884 && s.starts_with(b"SAVE0001") {
                let sum = Md5::digest(bytes);
                if s[0x18..0x28] != sum[..] {
                    s[0x18..0x28].copy_from_slice(&sum);
                    out.push((slot, s));
                }
            }
        }
    }

    // LEGO Star Wars (2005) : `CODE.BIN` à côté de `LSW.BIN`
    if bytes.len() == 532 {
        let words_sum = |d: &[u8]| -> u32 {
            d.chunks_exact(4)
                .fold(0u32, |a, c| a.wrapping_add(u32::from_le_bytes([c[0], c[1], c[2], c[3]])))
        };
        if u32le(bytes, 528) == Some(words_sum(&bytes[..528]))
            && u32le(bytes, 0x204).is_some_and(|st| st <= 9_999_999)
        {
            if let Some(code_bin) = sibling_ci(path, "CODE.BIN") {
                let new = bytes[0x204..0x208].to_vec();
                if std::fs::read(&code_bin).is_ok_and(|old| old != new) {
                    out.push((code_bin, new));
                }
            }
        }
    }

    // Warhammer 40,000: Mechanicus : `SaveState.sav` conserve le CRC-32 de `Meta.sav`
    if path.file_name().and_then(|n| n.to_str()) == Some("Meta.sav") && bytes.starts_with(b"{") {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(600)]);
        if head.contains("Mechanicus.Saves.SaveDataArkMechanicus") {
            let state = path.with_file_name("SaveState.sav");
            if let Ok(old) = std::fs::read_to_string(&state) {
                let mut h = flate2::Crc::new();
                h.update(bytes);
                let sum = format!("{:08x}", h.sum());
                let key = "\"crc32Meta\": \"";
                if let Some(at) = old.find(key) {
                    let from = at + key.len();
                    if let Some(len) = old[from..].find('"') {
                        if old[from..from + len] != sum {
                            let new = format!("{}{}{}", &old[..from], sum, &old[from + len..]);
                            out.push((state, new.into_bytes()));
                        }
                    }
                }
            }
        }
    }

    // No Man's Sky : `mf_saveN.hg` à côté de `saveN.hg`
    out.extend(super::containers::nms::companions(path, bytes));

    // Stardew Valley : `SaveGameInfo` à côté du fichier de ferme
    if let (Some(name), Some(dir)) = (path.file_name().and_then(|n| n.to_str()), path.parent()) {
        if dir.file_name().and_then(|n| n.to_str()) == Some(name) {
            let info = dir.join("SaveGameInfo");
            if let (Ok(main), Ok(old_raw)) = (std::str::from_utf8(bytes), std::fs::read(&info)) {
                if let Ok(old) = String::from_utf8(old_raw) {
                    if main.contains("<SaveGame") && old.contains("<Farmer") {
                        const MIRRORED: [&str; 14] = [
                            "name",
                            "farmName",
                            "favoriteThing",
                            "money",
                            "totalMoneyEarned",
                            "millisecondsPlayed",
                            "qiGems",
                            "farmingLevel",
                            "miningLevel",
                            "foragingLevel",
                            "fishingLevel",
                            "combatLevel",
                            "luckLevel",
                            "deepestMineLevel",
                        ];
                        let mine = stardew_scalars(main, 1, "player");
                        let theirs = stardew_scalars(&old, 0, "Farmer");
                        let mut edits: Vec<(Range<usize>, &str)> = vec![];
                        for (key, range) in &theirs {
                            if !MIRRORED.contains(&key.as_str()) {
                                continue;
                            }
                            if let Some((_, from)) = mine.iter().find(|(k, _)| k == key) {
                                if main[from.clone()] != old[range.clone()] {
                                    edits.push((range.clone(), &main[from.clone()]));
                                }
                            }
                        }
                        edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
                        let mut new = old.clone();
                        for (range, text) in edits {
                            new.replace_range(range, text);
                        }
                        if new != old {
                            out.push((info, new.into_bytes()));
                        }
                    }
                }
            }
        }
    }

    out
}
