//! Déchiffrement, désentrelacement et cryptanalyse des sauvegardes de jeux (Unreal Engine, Unity ES3, Godot, XOR, AES, RC4).
//!
//! Implémentation pure Rust (FIPS-197 AES, SHA-1/SHA-256, HMAC, PBKDF2, RC4, XOR) sans dépendance externe :
//! - Prise en charge de **Unity Easy Save 3 (ES3)** : `[IV 16o][AES-128-CBC PKCS7]` avec clé dérivée via PBKDF2-HMAC-SHA1 (100 itérations, sel = IV).
//! - Prise en charge d'**Unreal Engine** : AES-256-ECB / CBC (clé UTF-8, Hex ou SHA-256) et conteneurs à en-tête personnalisé précédant `GVAS` / `PlZ` / zlib.
//! - Prise en charge de **Godot** (`AES-256-CFB` / `CBC` avec MD5/SHA256) et des jeux indépendants (**XOR**, **RC4**, **ROT**).
//! - **Cryptanalyse automatique sans clé** : calcul d'entropie, recherche d'en-têtes imbriqués (`GVAS`, `NRBF`, `GZip`, `Zlib`, `JSON`),
//!   cassage XOR 1 octet (255 clés) et multi-octets par texte clair connu (*crib dragging* sur `GVAS`, `{`, `NRBF`, `Windows Registry`),
//!   ainsi que test de mots de passe courants pour ES3 / Unreal.

use crate::codec::{self, Layer};
use crate::editor::{self, FieldChange, SaveDocument};
use crate::error::{msg, AppError, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::read::DeflateDecoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

const MAX_OUT: u64 = 100 * 1024 * 1024;

// ============================================================================
//  Primitives cryptographiques (SHA-1, SHA-256, MD5, HMAC, PBKDF2, AES, RC4)
// ============================================================================

pub(crate) fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg_buf = data.to_vec();
    msg_buf.push(0x80);
    while (msg_buf.len() % 64) != 56 {
        msg_buf.push(0);
    }
    msg_buf.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg_buf.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, val) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&val.to_be_bytes());
    }
    out
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k_pad = [0u8; 64];
    if key.len() > 64 {
        let hk = sha1(key);
        k_pad[..20].copy_from_slice(&hk);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }
    let mut i_key = [0u8; 64];
    let mut o_key = [0u8; 64];
    for i in 0..64 {
        i_key[i] = k_pad[i] ^ 0x36;
        o_key[i] = k_pad[i] ^ 0x5C;
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    inner.extend_from_slice(&i_key);
    inner.extend_from_slice(data);
    let inner_hash = sha1(&inner);

    let mut outer = Vec::with_capacity(64 + 20);
    outer.extend_from_slice(&o_key);
    outer.extend_from_slice(&inner_hash);
    sha1(&outer)
}

fn pbkdf2_hmac_sha1(password: &[u8], salt: &[u8], iterations: u32, dk_len: usize) -> Vec<u8> {
    let mut dk = Vec::with_capacity(dk_len);
    let mut block_idx = 1u32;
    while dk.len() < dk_len {
        let mut s_input = Vec::with_capacity(salt.len() + 4);
        s_input.extend_from_slice(salt);
        s_input.extend_from_slice(&block_idx.to_be_bytes());
        let mut u = hmac_sha1(password, &s_input);
        let mut t = u;
        for _ in 1..iterations {
            u = hmac_sha1(password, &u);
            for (ti, ui) in t.iter_mut().zip(u.iter()) {
                *ti ^= *ui;
            }
        }
        dk.extend_from_slice(&t);
        block_idx += 1;
    }
    dk.truncate(dk_len);
    dk
}

pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg_buf = data.to_vec();
    msg_buf.push(0x80);
    while (msg_buf.len() % 64) != 56 {
        msg_buf.push(0);
    }
    msg_buf.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg_buf.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&val.to_be_bytes());
    }
    out
}

pub(crate) fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let bit_len = (data.len() as u64) * 8;
    let mut msg_buf = data.to_vec();
    msg_buf.push(0x80);
    while (msg_buf.len() % 64) != 56 {
        msg_buf.push(0);
    }
    msg_buf.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in msg_buf.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

// --- AES (FIPS-197 : AES-128, AES-192, AES-256) ---

#[rustfmt::skip]
const SBOX: [u8; 256] = [
    0x63,0x7c,0x77,0x7b,0xf2,0x6b,0x6f,0xc5,0x30,0x01,0x67,0x2b,0xfe,0xd7,0xab,0x76,
    0xca,0x82,0xc9,0x7d,0xfa,0x59,0x47,0xf0,0xad,0xd4,0xa2,0xaf,0x9c,0xa4,0x72,0xc0,
    0xb7,0xfd,0x93,0x26,0x36,0x3f,0xf7,0xcc,0x34,0xa5,0xe5,0xf1,0x71,0xd8,0x31,0x15,
    0x04,0xc7,0x23,0xc3,0x18,0x96,0x05,0x9a,0x07,0x12,0x80,0xe2,0xeb,0x27,0xb2,0x75,
    0x09,0x83,0x2c,0x1a,0x1b,0x6e,0x5a,0xa0,0x52,0x3b,0xd6,0xb3,0x29,0xe3,0x2f,0x84,
    0x53,0xd1,0x00,0xed,0x20,0xfc,0xb1,0x5b,0x6a,0xcb,0xbe,0x39,0x4a,0x4c,0x58,0xcf,
    0xd0,0xef,0xaa,0xfb,0x43,0x4d,0x33,0x85,0x45,0xf9,0x02,0x7f,0x50,0x3c,0x9f,0xa8,
    0x51,0xa3,0x40,0x8f,0x92,0x9d,0x38,0xf5,0xbc,0xb6,0xda,0x21,0x10,0xff,0xf3,0xd2,
    0xcd,0x0c,0x13,0xec,0x5f,0x97,0x44,0x17,0xc4,0xa7,0x7e,0x3d,0x64,0x5d,0x19,0x73,
    0x60,0x81,0x4f,0xdc,0x22,0x2a,0x90,0x88,0x46,0xee,0xb8,0x14,0xde,0x5e,0x0b,0xdb,
    0xe0,0x32,0x3a,0x0a,0x49,0x06,0x24,0x5c,0xc2,0xd3,0xac,0x62,0x91,0x95,0xe4,0x79,
    0xe7,0xc8,0x37,0x6d,0x8d,0xd5,0x4e,0xa9,0x6c,0x56,0xf4,0xea,0x65,0x7a,0xae,0x08,
    0xba,0x78,0x25,0x2e,0x1c,0xa6,0xb4,0xc6,0xe8,0xdd,0x74,0x1f,0x4b,0xbd,0x8b,0x8a,
    0x70,0x3e,0xb5,0x66,0x48,0x03,0xf6,0x0e,0x61,0x35,0x57,0xb9,0x86,0xc1,0x1d,0x9e,
    0xe1,0xf8,0x98,0x11,0x69,0xd9,0x8e,0x94,0x9b,0x1e,0x87,0xe9,0xce,0x55,0x28,0xdf,
    0x8c,0xa1,0x89,0x0d,0xbf,0xe6,0x42,0x68,0x41,0x99,0x2d,0x0f,0xb0,0x54,0xbb,0x16,
];

#[rustfmt::skip]
const INV_SBOX: [u8; 256] = [
    0x52,0x09,0x6a,0xd5,0x30,0x36,0xa5,0x38,0xbf,0x40,0xa3,0x9e,0x81,0xf3,0xd7,0xfb,
    0x7c,0xe3,0x39,0x82,0x9b,0x2f,0xff,0x87,0x34,0x8e,0x43,0x44,0xc4,0xde,0xe9,0xcb,
    0x54,0x7b,0x94,0x32,0xa6,0xc2,0x23,0x3d,0xee,0x4c,0x95,0x0b,0x42,0xfa,0xc3,0x4e,
    0x08,0x2e,0xa1,0x66,0x28,0xd9,0x24,0xb2,0x76,0x5b,0xa2,0x49,0x6d,0x8b,0xd1,0x25,
    0x72,0xf8,0xf6,0x64,0x86,0x68,0x98,0x16,0xd4,0xa4,0x5c,0xcc,0x5d,0x65,0xb6,0x92,
    0x6c,0x70,0x48,0x50,0xfd,0xed,0xb9,0xda,0x5e,0x15,0x46,0x57,0xa7,0x8d,0x9d,0x84,
    0x90,0xd8,0xab,0x00,0x8c,0xbc,0xd3,0x0a,0xf7,0xe4,0x58,0x05,0xb8,0xb3,0x45,0x06,
    0xd0,0x2c,0x1e,0x8f,0xca,0x3f,0x0f,0x02,0xc1,0xaf,0xbd,0x03,0x01,0x13,0x8a,0x6b,
    0x3a,0x91,0x11,0x41,0x4f,0x67,0xdc,0xea,0x97,0xf2,0xcf,0xce,0xf0,0xb4,0xe6,0x73,
    0x96,0xac,0x74,0x22,0xe7,0xad,0x35,0x85,0xe2,0xf9,0x37,0xe8,0x1c,0x75,0xdf,0x6e,
    0x47,0xf1,0x1a,0x71,0x1d,0x29,0xc5,0x89,0x6f,0xb7,0x62,0x0e,0xaa,0x18,0xbe,0x1b,
    0xfc,0x56,0x3e,0x4b,0xc6,0xd2,0x79,0x20,0x9a,0xdb,0xc0,0xfe,0x78,0xcd,0x5a,0xf4,
    0x1f,0xdd,0xa8,0x33,0x88,0x07,0xc7,0x31,0xb1,0x12,0x10,0x59,0x27,0x80,0xec,0x5f,
    0x60,0x51,0x7f,0xa9,0x19,0xb5,0x4a,0x0d,0x2d,0xe5,0x7a,0x9f,0x93,0xc9,0x9c,0xef,
    0xa0,0xe0,0x3b,0x4d,0xae,0x2a,0xf5,0xb0,0xc8,0xeb,0xbb,0x3c,0x83,0x53,0x99,0x61,
    0x17,0x2b,0x04,0x7e,0xba,0x77,0xd6,0x26,0xe1,0x69,0x14,0x63,0x55,0x21,0x0c,0x7d,
];

const RCON: [u8; 11] = [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ (((x >> 7) & 1) * 0x1b)
}

#[inline]
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

struct Aes {
    rk: Vec<[u8; 16]>,
    nr: usize,
}

impl Aes {
    fn new(key: &[u8]) -> Result<Self> {
        let (nk, nr) = match key.len() {
            16 => (4, 10),
            24 => (6, 12),
            32 => (8, 14),
            n => return msg(format!("Longueur de clé AES invalide ({n} octets : 16, 24 ou 32 requis).")),
        };
        let total_words = 4 * (nr + 1);
        let mut w = vec![[0u8; 4]; total_words];
        for i in 0..nk {
            w[i].copy_from_slice(&key[4 * i..4 * i + 4]);
        }
        for i in nk..total_words {
            let mut temp = w[i - 1];
            if i % nk == 0 {
                temp = [SBOX[temp[1] as usize] ^ RCON[i / nk], SBOX[temp[2] as usize], SBOX[temp[3] as usize], SBOX[temp[0] as usize]];
            } else if nk > 6 && i % nk == 4 {
                temp = [SBOX[temp[0] as usize], SBOX[temp[1] as usize], SBOX[temp[2] as usize], SBOX[temp[3] as usize]];
            }
            for j in 0..4 {
                w[i][j] = w[i - nk][j] ^ temp[j];
            }
        }
        let mut rk = Vec::with_capacity(nr + 1);
        for r in 0..=nr {
            let mut block = [0u8; 16];
            for c in 0..4 {
                block[4 * c..4 * c + 4].copy_from_slice(&w[4 * r + c]);
            }
            rk.push(block);
        }
        Ok(Self { rk, nr })
    }

    fn encrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        for i in 0..16 {
            s[i] ^= self.rk[0][i];
        }
        for r in 1..self.nr {
            for b in &mut s {
                *b = SBOX[*b as usize];
            }
            // ShiftRows
            s = [
                s[0], s[5], s[10], s[15],
                s[4], s[9], s[14], s[3],
                s[8], s[13], s[2], s[7],
                s[12], s[1], s[6], s[11],
            ];
            // MixColumns
            for c in 0..4 {
                let i = c * 4;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                s[i] = gf_mul(a0, 2) ^ gf_mul(a1, 3) ^ a2 ^ a3;
                s[i + 1] = a0 ^ gf_mul(a1, 2) ^ gf_mul(a2, 3) ^ a3;
                s[i + 2] = a0 ^ a1 ^ gf_mul(a2, 2) ^ gf_mul(a3, 3);
                s[i + 3] = gf_mul(a0, 3) ^ a1 ^ a2 ^ gf_mul(a3, 2);
            }
            for i in 0..16 {
                s[i] ^= self.rk[r][i];
            }
        }
        for b in &mut s {
            *b = SBOX[*b as usize];
        }
        s = [
            s[0], s[5], s[10], s[15],
            s[4], s[9], s[14], s[3],
            s[8], s[13], s[2], s[7],
            s[12], s[1], s[6], s[11],
        ];
        for i in 0..16 {
            s[i] ^= self.rk[self.nr][i];
        }
        s
    }

    fn decrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        for i in 0..16 {
            s[i] ^= self.rk[self.nr][i];
        }
        for r in (1..self.nr).rev() {
            // InvShiftRows
            s = [
                s[0], s[13], s[10], s[7],
                s[4], s[1], s[14], s[11],
                s[8], s[5], s[2], s[15],
                s[12], s[9], s[6], s[3],
            ];
            for b in &mut s {
                *b = INV_SBOX[*b as usize];
            }
            for i in 0..16 {
                s[i] ^= self.rk[r][i];
            }
            // InvMixColumns
            for c in 0..4 {
                let i = c * 4;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                s[i] = gf_mul(a0, 14) ^ gf_mul(a1, 11) ^ gf_mul(a2, 13) ^ gf_mul(a3, 9);
                s[i + 1] = gf_mul(a0, 9) ^ gf_mul(a1, 14) ^ gf_mul(a2, 11) ^ gf_mul(a3, 13);
                s[i + 2] = gf_mul(a0, 13) ^ gf_mul(a1, 9) ^ gf_mul(a2, 14) ^ gf_mul(a3, 11);
                s[i + 3] = gf_mul(a0, 11) ^ gf_mul(a1, 13) ^ gf_mul(a2, 9) ^ gf_mul(a3, 14);
            }
        }
        s = [
            s[0], s[13], s[10], s[7],
            s[4], s[1], s[14], s[11],
            s[8], s[5], s[2], s[15],
            s[12], s[9], s[6], s[3],
        ];
        for b in &mut s {
            *b = INV_SBOX[*b as usize];
        }
        for i in 0..16 {
            s[i] ^= self.rk[0][i];
        }
        s
    }
}

fn pkcs7_pad(data: &[u8]) -> Vec<u8> {
    let pad = 16 - (data.len() % 16);
    let mut out = Vec::with_capacity(data.len() + pad);
    out.extend_from_slice(data);
    out.resize(data.len() + pad, pad as u8);
    out
}

fn pkcs7_unpad(data: &[u8]) -> Result<Vec<u8>> {
    if data.is_empty() || data.len() % 16 != 0 {
        return msg("Données AES invalides (taille non multiple de 16).");
    }
    let pad = *data.last().unwrap() as usize;
    if pad == 0 || pad > 16 || pad > data.len() {
        return msg("Bourrage PKCS#7 invalide : la clé ou le mode est probablement incorrect.");
    }
    if !data[data.len() - pad..].iter().all(|&b| b as usize == pad) {
        return msg("Bourrage PKCS#7 invalide : la clé ou le mode est probablement incorrect.");
    }
    Ok(data[..data.len() - pad].to_vec())
}

// Clé et IV connus de Fallout Shelter (.sav = Base64(AES-256-CBC(JSON)))
const FALLOUT_SHELTER_KEY: [u8; 32] = [
    0xA7, 0xCA, 0x9F, 0x33, 0x66, 0xD8, 0x92, 0xC2,
    0xF0, 0xBE, 0xF4, 0x17, 0x34, 0x1C, 0xA9, 0x71,
    0xB6, 0x9A, 0xE9, 0xF7, 0xBA, 0xCC, 0xCF, 0xFC,
    0xF4, 0x3C, 0x62, 0xD1, 0xD7, 0xD0, 0x21, 0xF9,
];
const FALLOUT_SHELTER_IV: [u8; 16] = *b"tu89geji340t89u2";

/// Déchiffre un bloc binaire Fallout Shelter (AES-256-CBC + PKCS#7) si le résultat est un objet/tableau JSON valide.
pub(crate) fn decrypt_fallout_shelter(cipher: &[u8]) -> Option<Vec<u8>> {
    if cipher.len() < 16 || cipher.len() % 16 != 0 {
        return None;
    }
    let ctx = Aes::new(&FALLOUT_SHELTER_KEY).ok()?;
    let mut prev = FALLOUT_SHELTER_IV;
    let mut plain = Vec::with_capacity(cipher.len());
    for blk in cipher.chunks_exact(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(blk);
        let dec = ctx.decrypt_block(&block);
        for i in 0..16 {
            plain.push(dec[i] ^ prev[i]);
        }
        prev = block;
    }
    let unpadded = pkcs7_unpad(&plain).ok()?;
    let text = std::str::from_utf8(&unpadded).ok()?.trim_start();
    if !(text.starts_with('{') || text.starts_with('[')) {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(text).ok()?;
    Some(unpadded)
}

/// Chiffre un JSON Fallout Shelter en AES-256-CBC + PKCS#7.
pub(crate) fn encrypt_fallout_shelter(plain: &[u8]) -> Result<Vec<u8>> {
    let ctx = Aes::new(&FALLOUT_SHELTER_KEY)?;
    let padded = pkcs7_pad(plain);
    let mut prev = FALLOUT_SHELTER_IV;
    let mut out = Vec::with_capacity(padded.len());
    for blk in padded.chunks_exact(16) {
        let mut xored = [0u8; 16];
        for i in 0..16 {
            xored[i] = blk[i] ^ prev[i];
        }
        let enc = ctx.encrypt_block(&xored);
        out.extend_from_slice(&enc);
        prev = enc;
    }
    Ok(out)
}



// Clé AES-256-ECB connue de Hollow Knight / Silksong (`user*.dat`)
const HK_KEY: &[u8; 32] = b"UKu52ePUBwetZ9wNX88o54dnfKRu0T1l";
const HK_NRBF_HEADER: [u8; 22] = [
    0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF,
    0xFF, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x06, 0x01, 0x00, 0x00, 0x00,
];

pub(crate) fn decrypt_hollow_knight_aes(cipher: &[u8]) -> Option<Vec<u8>> {
    if cipher.len() < 16 || cipher.len() % 16 != 0 {
        return None;
    }
    let ctx = Aes::new(HK_KEY).ok()?;
    let mut plain = Vec::with_capacity(cipher.len());
    for blk in cipher.chunks_exact(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(blk);
        plain.extend_from_slice(&ctx.decrypt_block(&block));
    }
    let unpadded = pkcs7_unpad(&plain).ok()?;
    let text = std::str::from_utf8(&unpadded).ok()?.trim_start();
    if !(text.starts_with('{') || text.starts_with('[')) {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(text).ok()?;
    Some(unpadded)
}

pub(crate) fn encrypt_hollow_knight_aes(plain: &[u8]) -> Result<Vec<u8>> {
    let ctx = Aes::new(HK_KEY)?;
    let padded = pkcs7_pad(plain);
    let mut out = Vec::with_capacity(padded.len());
    for blk in padded.chunks_exact(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(blk);
        out.extend_from_slice(&ctx.encrypt_block(&block));
    }
    Ok(out)
}



/// Déballe un fichier Hollow Knight PC (`user1.dat` = en-tête C# BinaryFormatter + LEB128 + Base64 + AES-256-ECB).
pub(crate) fn try_unwrap_hollow_knight(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < HK_NRBF_HEADER.len() + 20 || !raw.starts_with(&HK_NRBF_HEADER) {
        return None;
    }
    let mut pos = HK_NRBF_HEADER.len();
    let mut slen = 0usize;
    let mut shift = 0u32;
    loop {
        let b = *raw.get(pos)?;
        pos += 1;
        slen |= ((b & 0x7F) as usize) << shift;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
    if slen == 0 || pos + slen + 1 > raw.len() || raw[pos + slen] != 0x0B {
        return None;
    }
    let b64_str = std::str::from_utf8(&raw[pos..pos + slen]).ok()?.trim();
    let cipher = STANDARD.decode(b64_str).ok()?;
    decrypt_hollow_knight_aes(&cipher)
}

/// Ré-emballe un JSON Hollow Knight au format `user*.dat` d'origine.
pub(crate) fn wrap_hollow_knight(plain: &[u8]) -> Result<Vec<u8>> {
    let cipher = encrypt_hollow_knight_aes(plain)?;
    let b64 = STANDARD.encode(&cipher);
    let mut out = Vec::with_capacity(HK_NRBF_HEADER.len() + 6 + b64.len());
    out.extend_from_slice(&HK_NRBF_HEADER);
    let mut n = b64.len();
    while n >= 0x80 {
        out.push(((n & 0x7F) as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    out.extend_from_slice(b64.as_bytes());
    out.push(0x0B);
    Ok(out)
}



/// Clé/IV AES-128-CBC UTF-16LE de Terraria (`.plr`) : `"h3y_gUyZ"`.
const TERRARIA_KEY_IV: [u8; 16] = [
    b'h', 0, b'3', 0, b'y', 0, b'_', 0, b'g', 0, b'U', 0, b'y', 0, b'Z', 0,
];

pub(crate) fn decrypt_terraria_plr(cipher: &[u8]) -> Option<Vec<u8>> {
    if cipher.len() < 32 || cipher.len() % 16 != 0 {
        return None;
    }
    let ctx = Aes::new(&TERRARIA_KEY_IV).ok()?;
    let mut prev = TERRARIA_KEY_IV;
    let mut plain = Vec::with_capacity(cipher.len());
    for blk in cipher.chunks_exact(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(blk);
        let dec = ctx.decrypt_block(&block);
        for i in 0..16 {
            plain.push(dec[i] ^ prev[i]);
        }
        prev = block;
    }
    let unpadded = pkcs7_unpad(&plain).ok()?;
    if unpadded.len() >= 12 && &unpadded[4..11] == b"relogic" {
        Some(unpadded)
    } else {
        None
    }
}

const AOT2_LCG_A: u32 = 0x5B1A_7851;
const AOT2_LCG_C: u32 = 0x0000_CE4E;

fn aot2_sum16_le(data: &[u8]) -> u16 {
    let mut sum = 0u16;
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        sum = sum.wrapping_add(u16::from_le_bytes([c[0], c[1]]));
    }
    if let Some(&rem) = chunks.remainder().first() {
        sum = sum.wrapping_add(rem as u16);
    }
    sum
}

/// Déchiffre un fichier Attack on Titan 2 (`WIN0000.dat` : `[sum16][seed16]` + flux LCG 32 bits).
pub(crate) fn try_unwrap_koei_aot2(raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    if raw.len() < 36 || raw.len() > MAX_OUT as usize || raw.len() % 2 != 0 {
        return None;
    }
    let expected_sum = u16::from_le_bytes([raw[0], raw[1]]);
    let seed = u16::from_le_bytes([raw[2], raw[3]]);
    let payload = &raw[4..];

    let mut state = seed as u32;
    let mut out = vec![0u8; payload.len()];
    let mut off = 0usize;
    while off + 4 <= payload.len() {
        state = state.wrapping_mul(AOT2_LCG_A).wrapping_add(AOT2_LCG_C);
        let w = u32::from_le_bytes(payload[off..off + 4].try_into().ok()?) ^ state;
        out[off..off + 4].copy_from_slice(&w.to_le_bytes());
        off += 4;
    }
    if off < payload.len() {
        state = state.wrapping_mul(AOT2_LCG_A).wrapping_add(AOT2_LCG_C);
        let ks = state.to_le_bytes();
        for (i, b) in payload[off..].iter().enumerate() {
            out[off + i] = b ^ ks[i];
        }
    }

    if aot2_sum16_le(&out) != expected_sum {
        return None;
    }
    let ascii_ver = out.get(..3).map_or(false, |h| h.iter().all(|b| b.is_ascii_digit()));
    let zero_heavy = out.iter().take(4096).filter(|&&b| b == 0).count() > out.len().min(4096) / 2;
    if !(ascii_ver || zero_heavy) {
        return None;
    }
    Some((seed, out))
}

/// Ré-emballage Koei Tecmo AOT2 : recalcule automatiquement `sum16` et rechiffre par flux LCG.
pub(crate) fn wrap_koei_aot2(seed: u16, plain: &[u8]) -> Vec<u8> {
    let sum = aot2_sum16_le(plain);
    let mut out = Vec::with_capacity(4 + plain.len());
    out.extend_from_slice(&sum.to_le_bytes());
    out.extend_from_slice(&seed.to_le_bytes());

    let mut state = seed as u32;
    let mut off = 0usize;
    while off + 4 <= plain.len() {
        state = state.wrapping_mul(AOT2_LCG_A).wrapping_add(AOT2_LCG_C);
        let w = u32::from_le_bytes([plain[off], plain[off + 1], plain[off + 2], plain[off + 3]]) ^ state;
        out.extend_from_slice(&w.to_le_bytes());
        off += 4;
    }
    if off < plain.len() {
        state = state.wrapping_mul(AOT2_LCG_A).wrapping_add(AOT2_LCG_C);
        let ks = state.to_le_bytes();
        for (i, &b) in plain[off..].iter().enumerate() {
            out.push(b ^ ks[i]);
        }
    }
    out
}

const GUIGU_CACHE_PREFIX: &[u8] = b"1b8bg-/%ePe]P[-/921CG";
const GUIGU_CACHE_KEY: [u8; 23] = [
    0x2E, 0x41, 0x25, 0x4B, 0x4C, 0x3B, 0x2C, 0x2E,
    0x3F, 0x3C, 0x61, 0x48, 0x2E, 0x5F, 0x3D, 0x2D,
    0x2F, 0x44, 0x46, 0x34, 0x73, 0x35, 0x3A,
];

/// Déchiffre un fichier `.cache` / `CacheData` de **鬼谷八荒 Tale of Immortal**
/// (préfixe fixe de 21 octets + soustraction modulaire 8 bits de clé de 23 octets → flux GZip).
pub(crate) fn try_unwrap_guigu_cache(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < GUIGU_CACHE_PREFIX.len() + 10 || raw.len() > MAX_OUT as usize {
        return None;
    }
    if !raw.starts_with(GUIGU_CACHE_PREFIX) {
        return None;
    }
    let start = GUIGU_CACHE_PREFIX.len();
    let mut out = Vec::with_capacity(raw.len() - start);
    for (idx, &b) in raw[start..].iter().enumerate() {
        let pos = start + idx;
        out.push(b.wrapping_sub(GUIGU_CACHE_KEY[pos % GUIGU_CACHE_KEY.len()]));
    }
    if out.starts_with(&[0x1F, 0x8B, 0x08]) {
        Some(out)
    } else {
        None
    }
}

/// Ré-emballe un flux GZip dans le format `.cache` de **Tale of Immortal** (préfixe 21 octets + addition modulaire).
pub(crate) fn wrap_guigu_cache(gzip_bytes: &[u8]) -> Vec<u8> {
    let start = GUIGU_CACHE_PREFIX.len();
    let mut out = Vec::with_capacity(start + gzip_bytes.len());
    out.extend_from_slice(GUIGU_CACHE_PREFIX);
    for (idx, &b) in gzip_bytes.iter().enumerate() {
        let pos = start + idx;
        out.push(b.wrapping_add(GUIGU_CACHE_KEY[pos % GUIGU_CACHE_KEY.len()]));
    }
    out
}

fn zero_pad(data: &[u8]) -> Vec<u8> {
    let rem = data.len() % 16;
    if rem == 0 && !data.is_empty() {
        return data.to_vec();
    }
    let mut out = data.to_vec();
    out.resize(data.len() + (16 - rem), 0);
    out
}

fn zero_unpad(data: &[u8]) -> Vec<u8> {
    let mut end = data.len();
    while end > 0 && data[end - 1] == 0 {
        end -= 1;
    }
    data[..end].to_vec()
}

fn rc4_crypt(key: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    if key.is_empty() {
        return msg("La clé RC4 est vide.");
    }
    let mut s = [0u8; 256];
    for (i, v) in s.iter_mut().enumerate() {
        *v = i as u8;
    }
    let mut j: u8 = 0;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let mut i: u8 = 0;
    let mut j: u8 = 0;
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        let k = s[(s[i as usize].wrapping_add(s[j as usize])) as usize];
        out.push(b ^ k);
    }
    Ok(out)
}



fn random_iv16() -> [u8; 16] {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0x1234_5678_9abc_def0u128, |d| d.as_nanos());
    let pid = std::process::id() as u128;
    let seed = nanos ^ (pid.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let h = sha256(&seed.to_le_bytes());
    let mut iv = [0u8; 16];
    iv.copy_from_slice(&h[..16]);
    iv
}

// --- ChaCha20 (RFC 8439) ---

fn chacha20_qr(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]); s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]); s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]); s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]); s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn chacha20_crypt(key: &[u8], nonce: &[u8; 12], data: &[u8]) -> Result<Vec<u8>> {
    if key.len() != 32 {
        return msg("ChaCha20 requiert une clé de 32 octets (256 bits).");
    }
    let mut out = Vec::with_capacity(data.len());
    for (blk_idx, chunk) in data.chunks(64).enumerate() {
        let mut state = [
            0x61707865, 0x3320646e, 0x79622d32, 0x6b206574,
            u32::from_le_bytes(key[0..4].try_into().unwrap()),
            u32::from_le_bytes(key[4..8].try_into().unwrap()),
            u32::from_le_bytes(key[8..12].try_into().unwrap()),
            u32::from_le_bytes(key[12..16].try_into().unwrap()),
            u32::from_le_bytes(key[16..20].try_into().unwrap()),
            u32::from_le_bytes(key[20..24].try_into().unwrap()),
            u32::from_le_bytes(key[24..28].try_into().unwrap()),
            u32::from_le_bytes(key[28..32].try_into().unwrap()),
            blk_idx as u32,
            u32::from_le_bytes(nonce[0..4].try_into().unwrap()),
            u32::from_le_bytes(nonce[4..8].try_into().unwrap()),
            u32::from_le_bytes(nonce[8..12].try_into().unwrap()),
        ];
        let orig = state;
        for _ in 0..10 {
            chacha20_qr(&mut state, 0, 4, 8, 12);
            chacha20_qr(&mut state, 1, 5, 9, 13);
            chacha20_qr(&mut state, 2, 6, 10, 14);
            chacha20_qr(&mut state, 3, 7, 11, 15);
            chacha20_qr(&mut state, 0, 5, 10, 15);
            chacha20_qr(&mut state, 1, 6, 11, 12);
            chacha20_qr(&mut state, 2, 7, 8, 13);
            chacha20_qr(&mut state, 3, 4, 9, 14);
        }
        let mut ks = [0u8; 64];
        for i in 0..16 {
            ks[i * 4..i * 4 + 4].copy_from_slice(&state[i].wrapping_add(orig[i]).to_le_bytes());
        }
        for (b, k) in chunk.iter().zip(ks.iter()) {
            out.push(b ^ k);
        }
    }
    Ok(out)
}



// --- XTEA (64-bit block, 128-bit key) ---

fn xtea_encrypt_block(key: &[u32; 4], block: [u8; 8]) -> [u8; 8] {
    let mut v0 = u32::from_le_bytes(block[0..4].try_into().unwrap());
    let mut v1 = u32::from_le_bytes(block[4..8].try_into().unwrap());
    let mut sum = 0u32;
    const DELTA: u32 = 0x9E37_79B9;
    for _ in 0..32 {
        v0 = v0.wrapping_add((((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1)) ^ (sum.wrapping_add(key[(sum & 3) as usize])));
        sum = sum.wrapping_add(DELTA);
        v1 = v1.wrapping_add((((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0)) ^ (sum.wrapping_add(key[((sum >> 11) & 3) as usize])));
    }
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&v0.to_le_bytes());
    out[4..8].copy_from_slice(&v1.to_le_bytes());
    out
}

fn xtea_decrypt_block(key: &[u32; 4], block: [u8; 8]) -> [u8; 8] {
    let mut v0 = u32::from_le_bytes(block[0..4].try_into().unwrap());
    let mut v1 = u32::from_le_bytes(block[4..8].try_into().unwrap());
    const DELTA: u32 = 0x9E37_79B9;
    let mut sum = DELTA.wrapping_mul(32);
    for _ in 0..32 {
        v1 = v1.wrapping_sub((((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0)) ^ (sum.wrapping_add(key[((sum >> 11) & 3) as usize])));
        sum = sum.wrapping_sub(DELTA);
        v0 = v0.wrapping_sub((((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1)) ^ (sum.wrapping_add(key[(sum & 3) as usize])));
    }
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&v0.to_le_bytes());
    out[4..8].copy_from_slice(&v1.to_le_bytes());
    out
}

fn xtea_key(raw: &[u8]) -> Result<[u32; 4]> {
    if raw.len() != 16 {
        return msg("XTEA requiert une clé de 16 octets (128 bits).");
    }
    Ok([
        u32::from_le_bytes(raw[0..4].try_into().unwrap()),
        u32::from_le_bytes(raw[4..8].try_into().unwrap()),
        u32::from_le_bytes(raw[8..12].try_into().unwrap()),
        u32::from_le_bytes(raw[12..16].try_into().unwrap()),
    ])
}

// --- DES / 3DES (FIPS 46-3, utilisé par .NET DESCryptoServiceProvider / Unity / Xbox) ---

#[rustfmt::skip]
const DES_IP: [u8; 64] = [
    58,50,42,34,26,18,10,2, 60,52,44,36,28,20,12,4, 62,54,46,38,30,22,14,6, 64,56,48,40,32,24,16,8,
    57,49,41,33,25,17,9,1,  59,51,43,35,27,19,11,3, 61,53,45,37,29,21,13,5, 63,55,47,39,31,23,15,7,
];
#[rustfmt::skip]
const DES_FP: [u8; 64] = [
    40,8,48,16,56,24,64,32, 39,7,47,15,55,23,63,31, 38,6,46,14,54,22,62,30, 37,5,45,13,53,21,61,29,
    36,4,44,12,52,20,60,28, 35,3,43,11,51,19,59,27, 34,2,42,10,50,18,58,26, 33,1,41,9,49,17,57,25,
];
#[rustfmt::skip]
const DES_E: [u8; 48] = [
    32,1,2,3,4,5, 4,5,6,7,8,9, 8,9,10,11,12,13, 12,13,14,15,16,17,
    16,17,18,19,20,21, 20,21,22,23,24,25, 24,25,26,27,28,29, 28,29,30,31,32,1,
];
#[rustfmt::skip]
const DES_P: [u8; 32] = [
    16,7,20,21,29,12,28,17, 1,15,23,26,5,18,31,10, 2,8,24,14,32,27,3,9, 19,13,30,6,22,11,4,25,
];
#[rustfmt::skip]
const DES_PC1: [u8; 56] = [
    57,49,41,33,25,17,9, 1,58,50,42,34,26,18, 10,2,59,51,43,35,27, 19,11,3,60,52,44,36,
    63,55,47,39,31,23,15, 7,62,54,46,38,30,22, 14,6,61,53,45,37,29, 21,13,5,28,20,12,4,
];
#[rustfmt::skip]
const DES_PC2: [u8; 48] = [
    14,17,11,24,1,5, 3,28,15,6,21,10, 23,19,12,4,26,8, 16,7,27,20,13,2,
    41,52,31,37,47,55, 30,40,51,45,33,48, 44,49,39,56,34,53, 46,42,50,36,29,32,
];
const DES_SHIFTS: [u32; 16] = [1,1,2,2,2,2,2,2,1,2,2,2,2,2,2,1];
#[rustfmt::skip]
const DES_S: [[u8; 64]; 8] = [
    [14,4,13,1,2,15,11,8,3,10,6,12,5,9,0,7, 0,15,7,4,14,2,13,1,10,6,12,11,9,5,3,8, 4,1,14,8,13,6,2,11,15,12,9,7,3,10,5,0, 15,12,8,2,4,9,1,7,5,11,3,14,10,0,6,13],
    [15,1,8,14,6,11,3,4,9,7,2,13,12,0,5,10, 3,13,4,7,15,2,8,14,12,0,1,10,6,9,11,5, 0,14,7,11,10,4,13,1,5,8,12,6,9,3,2,15, 13,8,10,1,3,15,4,2,11,6,7,12,0,5,14,9],
    [10,0,9,14,6,3,15,5,1,13,12,7,11,4,2,8, 13,7,0,9,3,4,6,10,2,8,5,14,12,11,15,1, 13,6,4,9,8,15,3,0,11,1,2,12,5,10,14,7, 1,10,13,0,6,9,8,7,4,15,14,3,11,5,2,12],
    [7,13,14,3,0,6,9,10,1,2,8,5,11,12,4,15, 13,8,11,5,6,15,0,3,4,7,2,12,1,10,14,9, 10,6,9,0,12,11,7,13,15,1,3,14,5,2,8,4, 3,15,0,6,10,1,13,8,9,4,5,11,12,7,2,14],
    [2,12,4,1,7,10,11,6,8,5,3,15,13,0,14,9, 14,11,2,12,4,7,13,1,5,0,15,10,3,9,8,6, 4,2,1,11,10,13,7,8,15,9,12,5,6,3,0,14, 11,8,12,7,1,14,2,13,6,15,0,9,10,4,5,3],
    [12,1,10,15,9,2,6,8,0,13,3,4,14,7,5,11, 10,15,4,2,7,12,9,5,6,1,13,14,0,11,3,8, 9,14,15,5,2,8,12,3,7,0,4,10,1,13,11,6, 4,3,2,12,9,5,15,10,11,14,1,7,6,0,8,13],
    [4,11,2,14,15,0,8,13,3,12,9,7,5,10,6,1, 13,0,11,7,4,9,1,10,14,3,5,12,2,15,8,6, 1,4,11,13,12,3,7,14,10,15,6,8,0,5,9,2, 6,11,13,8,1,4,10,7,9,5,0,15,14,2,3,12],
    [13,2,8,4,6,15,11,1,10,9,3,14,5,0,12,7, 1,15,13,8,10,3,7,4,12,5,6,11,0,14,9,2, 7,11,4,1,9,12,14,2,0,6,10,13,15,3,5,8, 2,1,14,7,4,10,8,13,15,12,9,0,3,5,6,11],
];

fn permute64(val: u64, table: &[u8], in_bits: usize) -> u64 {
    let mut out = 0u64;
    for &pos in table {
        out = (out << 1) | ((val >> (in_bits - pos as usize)) & 1);
    }
    out
}

fn des_subkeys(key: &[u8]) -> [u64; 16] {
    let k64 = u64::from_be_bytes(key[0..8].try_into().unwrap());
    let k56 = permute64(k64, &DES_PC1, 64);
    let mut c = ((k56 >> 28) & 0x0FFF_FFFF) as u32;
    let mut d = (k56 & 0x0FFF_FFFF) as u32;
    let mut sub = [0u64; 16];
    for i in 0..16 {
        let s = DES_SHIFTS[i];
        c = ((c << s) | (c >> (28 - s))) & 0x0FFF_FFFF;
        d = ((d << s) | (d >> (28 - s))) & 0x0FFF_FFFF;
        let cd = ((c as u64) << 28) | (d as u64);
        sub[i] = permute64(cd, &DES_PC2, 56);
    }
    sub
}

fn des_f(r: u32, sk: u64) -> u32 {
    let er = permute64(r as u64, &DES_E, 32) ^ sk;
    let mut s_out = 0u32;
    for i in 0..8 {
        let b6 = ((er >> (42 - i * 6)) & 0x3F) as usize;
        let row = ((b6 & 0x20) >> 4) | (b6 & 1);
        let col = (b6 >> 1) & 0x0F;
        s_out = (s_out << 4) | (DES_S[i][row * 16 + col] as u32);
    }
    permute64(s_out as u64, &DES_P, 32) as u32
}

fn des_block(block: [u8; 8], subkeys: &[u64; 16], encrypt: bool) -> [u8; 8] {
    let ip = permute64(u64::from_be_bytes(block), &DES_IP, 64);
    let mut l = (ip >> 32) as u32;
    let mut r = ip as u32;
    for i in 0..16 {
        let k = if encrypt { subkeys[i] } else { subkeys[15 - i] };
        let next_r = l ^ des_f(r, k);
        l = r;
        r = next_r;
    }
    let pre = ((r as u64) << 32) | (l as u64);
    permute64(pre, &DES_FP, 64).to_be_bytes()
}

fn pkcs7_unpad_n(data: &[u8], block_size: usize) -> Result<Vec<u8>> {
    if data.is_empty() || data.len() % block_size != 0 {
        return msg("Taille de données déchiffrées invalide.");
    }
    let pad = *data.last().unwrap() as usize;
    if pad == 0 || pad > block_size || pad > data.len() || !data[data.len() - pad..].iter().all(|&b| b as usize == pad) {
        return msg("Bourrage PKCS#7 invalide : la clé ou le mode est probablement incorrect.");
    }
    Ok(data[..data.len() - pad].to_vec())
}

fn pkcs7_pad_n(data: &[u8], block_size: usize) -> Vec<u8> {
    let pad = block_size - (data.len() % block_size);
    let mut out = Vec::with_capacity(data.len() + pad);
    out.extend_from_slice(data);
    out.resize(data.len() + pad, pad as u8);
    out
}

/// Décompresse un flux LZ4 Frame (`04 22 4D 18`) en pure Rust.
pub(crate) fn lz4_frame_decompress(src: &[u8]) -> Result<Vec<u8>> {
    if src.len() < 7 || src[0..4] != [0x04, 0x22, 0x4D, 0x18] {
        return msg("En-tête LZ4 Frame absent.");
    }
    let flg = src[4];
    let has_content_size = (flg & 0x08) != 0;
    let has_dict_id = (flg & 0x01) != 0;
    let has_block_checksum = (flg & 0x10) != 0;
    let mut pos = 6 + if has_content_size { 8 } else { 0 } + if has_dict_id { 4 } else { 0 } + 1;
    let mut out = Vec::new();
    while pos + 4 <= src.len() {
        let blk_size_raw = u32::from_le_bytes(src[pos..pos + 4].try_into().unwrap());
        pos += 4;
        if blk_size_raw == 0 {
            return Ok(out);
        }
        let uncompressed = (blk_size_raw & 0x8000_0000) != 0;
        let blk_len = (blk_size_raw & 0x7FFF_FFFF) as usize;
        if pos + blk_len > src.len() {
            return msg("Bloc LZ4 tronqué.");
        }
        let blk = &src[pos..pos + blk_len];
        pos += blk_len + if has_block_checksum { 4 } else { 0 };
        if uncompressed {
            if out.len() + blk.len() > MAX_OUT as usize {
                return msg("Flux LZ4 trop volumineux.");
            }
            out.extend_from_slice(blk);
        } else {
            let mut bi = 0usize;
            while bi < blk.len() {
                let tok = blk[bi];
                bi += 1;
                let mut lit_len = (tok >> 4) as usize;
                if lit_len == 15 {
                    while bi < blk.len() {
                        let add = blk[bi] as usize;
                        bi += 1;
                        lit_len += add;
                        if add != 255 {
                            break;
                        }
                    }
                }
                if bi + lit_len > blk.len() || out.len() + lit_len > MAX_OUT as usize {
                    return msg("Données LZ4 invalides.");
                }
                out.extend_from_slice(&blk[bi..bi + lit_len]);
                bi += lit_len;
                if bi >= blk.len() {
                    break;
                }
                if bi + 2 > blk.len() {
                    return msg("Offset LZ4 invalide.");
                }
                let offset = u16::from_le_bytes([blk[bi], blk[bi + 1]]) as usize;
                bi += 2;
                if offset == 0 || offset > out.len() {
                    return msg("Offset LZ4 hors limites.");
                }
                let mut match_len = ((tok & 0x0F) as usize) + 4;
                if (tok & 0x0F) == 15 {
                    while bi < blk.len() {
                        let add = blk[bi] as usize;
                        bi += 1;
                        match_len += add;
                        if add != 255 {
                            break;
                        }
                    }
                }
                if out.len() + match_len > MAX_OUT as usize {
                    return msg("Flux LZ4 trop volumineux.");
                }
                for _ in 0..match_len {
                    let b = out[out.len() - offset];
                    out.push(b);
                }
            }
        }
    }
    Ok(out)
}



/// Encapsule un buffer dans un flux LZ4 Frame valide (blocs littéraux non compressés 64 Ko).
pub(crate) fn lz4_frame_wrap_uncompressed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    // Magic + FLG(0x60: version 01, B.Indep=1) + BD(0x40: 64 Ko) + HC(0x82)
    out.extend_from_slice(&[0x04, 0x22, 0x4D, 0x18, 0x60, 0x40, 0x82]);
    for chunk in data.chunks(65_536) {
        let len_flag = (chunk.len() as u32) | 0x8000_0000;
        out.extend_from_slice(&len_flag.to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

// ============================================================================
//  Blowfish (Schneier 64-bit Feistel cipher, clé 1..56 octets)
// ============================================================================

const BF_P_INIT: [u32; 18] = [
    0x243F6A88, 0x85A308D3, 0x13198A2E, 0x03707344, 0xA4093822, 0x299F31D0,
    0x082EFA98, 0xEC4E6C89, 0x452821E6, 0x38D01377, 0xBE5466CF, 0x34E90C6C,
    0xC0AC29B7, 0xC97C50DD, 0x3F84D5B5, 0xB5470917, 0x9216D5D9, 0x8979FB1B,
];

const BF_S_INIT: [[u32; 256]; 4] = [
    [
        0xD1310BA6, 0x98DFB5AC, 0x2FFD72DB, 0xD01ADFB7, 0xB8E1AFED, 0x6A267E96, 0xBA7C9045, 0xF12C7F99,
        0x24A19947, 0xB3916CF7, 0x0801F2E2, 0x858EFC16, 0x636920D8, 0x71574E69, 0xA458FEA3, 0xF4933D7E,
        0x0D95748F, 0x728EB658, 0x718BCD58, 0x82154AEE, 0x7B54A41D, 0xC25A59B5, 0x9C30D539, 0x2AF26013,
        0xC5D1B023, 0x286085F0, 0xCA417918, 0xB8DB38EF, 0x8E79DCB0, 0x603A180E, 0x6C9E0E8B, 0xB01E8A3E,
        0xD71577C1, 0xBD314B27, 0x78AF2FDA, 0x55605C60, 0xE65525F3, 0xAA55AB94, 0x57489862, 0x63E81440,
        0x55CA396A, 0x2AAB10B6, 0xB4CC5C34, 0x1141E8CE, 0xA15486AF, 0x7C72E993, 0xB3EE1411, 0x636FBC2A,
        0x2BA9C55D, 0x741831F6, 0xCE5C3E16, 0x9B87931E, 0xAFD6BA33, 0x6C24CF5C, 0x7A325381, 0x28958677,
        0x3B8F4898, 0x6B4BB9AF, 0xC4BFE81B, 0x66282193, 0x61D809CC, 0xFB21A991, 0x487CAC60, 0x5DEC8032,
        0xEF845D5D, 0xE98575B1, 0xDC262302, 0xEB651B88, 0x23893E81, 0xD396ACC5, 0x0F6D6FF3, 0x83F44239,
        0x2E0B4482, 0xA4842004, 0x69C8F04A, 0x9E1F9B5E, 0x21C66842, 0xF6E96C9A, 0x670C9C61, 0xABD388F0,
        0x6A51A0D2, 0xD8542F68, 0x960FA728, 0xAB5133A3, 0x6EEF0B6C, 0x137A3BE4, 0xBA3BF050, 0x7EFB2A98,
        0xA1F1651D, 0x39AF0176, 0x66CA593E, 0x82430E88, 0x8CEE8619, 0x456F9FB4, 0x7D84A5C3, 0x3B8B5EBE,
        0xE06F75D8, 0x85C12073, 0x401A449F, 0x56C16AA6, 0x4ED3AA62, 0x363F7706, 0x1BFEDF72, 0x429B023D,
        0x37D0D724, 0xD00A1248, 0xDB0FEAD3, 0x49F1C09B, 0x075372C9, 0x80991B7B, 0x25D479D8, 0xF6E8DEF7,
        0xE3FE501A, 0xB6794C3B, 0x976CE0BD, 0x04C006BA, 0xC1A94FB6, 0x409F60C4, 0x5E5C9EC2, 0x196A2463,
        0x68FB6FAF, 0x3E6C53B5, 0x1339B2EB, 0x3B52EC6F, 0x6DFC511F, 0x9B30952C, 0xCC814544, 0xAF5EBD09,
        0xBEE3D004, 0xDE334AFD, 0x660F2807, 0x192E4BB3, 0xC0CBA857, 0x45C8740F, 0xD20B5F39, 0xB9D3FBDB,
        0x5579C0BD, 0x1A60320A, 0xD6A100C6, 0x402C7279, 0x679F25FE, 0xFB1FA3CC, 0x8EA5E9F8, 0xDB3222F8,
        0x3C7516DF, 0xFD616B15, 0x2F501EC8, 0xAD0552AB, 0x323DB5FA, 0xFD238760, 0x53317B48, 0x3E00DF82,
        0x9E5C57BB, 0xCA6F8CA0, 0x1A87562E, 0xDF1769DB, 0xD542A8F6, 0x287EFFC3, 0xAC6732C6, 0x8C4F5573,
        0x695B27B0, 0xBBCA58C8, 0xE1FFA35D, 0xB8F011A0, 0x10FA3D98, 0xFD2183B8, 0x4AFCB56C, 0x2DD1D35B,
        0x9A53E479, 0xB6F84565, 0xD28E49BC, 0x4BFB9790, 0xE1DDF2DA, 0xA4CB7E33, 0x62FB1341, 0xCEE4C6E8,
        0xEF20CADA, 0x36774C01, 0xD07E9EFE, 0x2BF11FB4, 0x95DBDA4D, 0xAE909198, 0xEAAD8E71, 0x6B93D5A0,
        0xD08ED1D0, 0xAFC725E0, 0x8E3C5B2F, 0x8E7594B7, 0x8FF6E2FB, 0xF2122B64, 0x8888B812, 0x900DF01C,
        0x4FAD5EA0, 0x688FC31C, 0xD1CFF191, 0xB3A8C1AD, 0x2F2F2218, 0xBE0E1777, 0xEA752DFE, 0x8B021FA1,
        0xE5A0CC0F, 0xB56F74E8, 0x18ACF3D6, 0xCE89E299, 0xB4A84FE0, 0xFD13E0B7, 0x7CC43B81, 0xD2ADA8D9,
        0x165FA266, 0x80957705, 0x93CC7314, 0x211A1477, 0xE6AD2065, 0x77B5FA86, 0xC75442F5, 0xFB9D35CF,
        0xEBCDAF0C, 0x7B3E89A0, 0xD6411BD3, 0xAE1E7E49, 0x00250E2D, 0x2071B35E, 0x226800BB, 0x57B8E0AF,
        0x2464369B, 0xF009B91E, 0x5563911D, 0x59DFA6AA, 0x78C14389, 0xD95A537F, 0x207D5BA2, 0x02E5B9C5,
        0x83260376, 0x6295CFA9, 0x11C81968, 0x4E734A41, 0xB3472DCA, 0x7B14A94A, 0x1B510052, 0x9A532915,
        0xD60F573F, 0xBC9BC6E4, 0x2B60A476, 0x81E67400, 0x08BA6FB5, 0x571BE91F, 0xF296EC6B, 0x2A0DD915,
        0xB6636521, 0xE7B9F9B6, 0xFF34052E, 0xC5855664, 0x53B02D5D, 0xA99F8FA1, 0x08BA4799, 0x6E85076A,
    ],
    [
        0x4B7A70E9, 0xB5B32944, 0xDB75092E, 0xC4192623, 0xAD6EA6B0, 0x49A7DF7D, 0x9CEE60B8, 0x8FEDB266,
        0xECAA8C71, 0x699A17FF, 0x5664526C, 0xC2B19EE1, 0x193602A5, 0x75094C29, 0xA0591340, 0xE4183A3E,
        0x3F54989A, 0x5B429D65, 0x6B8FE4D6, 0x99F73FD6, 0xA1D29C07, 0xEFE830F5, 0x4D2D38E6, 0xF0255DC1,
        0x4CDD2086, 0x8470EB26, 0x6382E9C6, 0x021ECC5E, 0x09686B3F, 0x3EBAEFC9, 0x3C971814, 0x6B6A70A1,
        0x687F3584, 0x52A0E286, 0xB79C5305, 0xAA500737, 0x3E07841C, 0x7FDEAE5C, 0x8E7D44EC, 0x5716F2B8,
        0xB03ADA37, 0xF0500C0D, 0xF01C1F04, 0x0200B3FF, 0xAE0CF51A, 0x3CB574B2, 0x25837A58, 0xDC0921BD,
        0xD19113F9, 0x7CA92FF6, 0x94324773, 0x22F54701, 0x3AE5E581, 0x37C2DADC, 0xC8B57634, 0x9AF3DDA7,
        0xA9446146, 0x0FD0030E, 0xECC8C73E, 0xA4751E41, 0xE238CD99, 0x3BEA0E2F, 0x3280BBA1, 0x183EB331,
        0x4E548B38, 0x4F6DB908, 0x6F420D03, 0xF60A04BF, 0x2CB81290, 0x24977C79, 0x5679B072, 0xBCAF89AF,
        0xDE9A771F, 0xD9930810, 0xB38BAE12, 0xDCCF3F2E, 0x5512721F, 0x2E6B7124, 0x501ADDE6, 0x9F84CD87,
        0x7A584718, 0x7408DA17, 0xBC9F9ABC, 0xE94B7D8C, 0xEC7AEC3A, 0xDB851DFA, 0x63094366, 0xC464C3D2,
        0xEF1C1847, 0x3215D908, 0xDD433B37, 0x24C2BA16, 0x12A14D43, 0x2A65C451, 0x50940002, 0x133AE4DD,
        0x71DFF89E, 0x10314E55, 0x81AC77D6, 0x5F11199B, 0x043556F1, 0xD7A3C76B, 0x3C11183B, 0x5924A509,
        0xF28FE6ED, 0x97F1FBFA, 0x9EBABF2C, 0x1E153C6E, 0x86E34570, 0xEAE96FB1, 0x860E5E0A, 0x5A3E2AB3,
        0x771FE71C, 0x4E3D06FA, 0x2965DCB9, 0x99E71D0F, 0x803E89D6, 0x5266C825, 0x2E4CC978, 0x9C10B36A,
        0xC6150EBA, 0x94E2EA78, 0xA5FC3C53, 0x1E0A2DF4, 0xF2F74EA7, 0x361D2B3D, 0x1939260F, 0x19C27960,
        0x5223A708, 0xF71312B6, 0xEBADFE6E, 0xEAC31F66, 0xE3BC4595, 0xA67BC883, 0xB17F37D1, 0x018CFF28,
        0xC332DDEF, 0xBE6C5AA5, 0x65582185, 0x68AB9802, 0xEECEA50F, 0xDB2F953B, 0x2AEF7DAD, 0x5B6E2F84,
        0x1521B628, 0x29076170, 0xECDD4775, 0x619F1510, 0x13CCA830, 0xEB61BD96, 0x0334FE1E, 0xAA0363CF,
        0xB5735C90, 0x4C70A239, 0xD59E9E0B, 0xCBAADE14, 0xEECC86BC, 0x60622CA7, 0x9CAB5CAB, 0xB2F3846E,
        0x648B1EAF, 0x19BDF0CA, 0xA02369B9, 0x655ABB50, 0x40685A32, 0x3C2AB4B3, 0x319EE9D5, 0xC021B8F7,
        0x9B540B19, 0x875FA099, 0x95F7997E, 0x623D7DA8, 0xF837889A, 0x97E32D77, 0x11ED935F, 0x16681281,
        0x0E358829, 0xC7E61FD6, 0x96DEDFA1, 0x7858BA99, 0x57F584A5, 0x1B227263, 0x9B83C3FF, 0x1AC24696,
        0xCDB30AEB, 0x532E3054, 0x8FD948E4, 0x6DBC3128, 0x58EBF2EF, 0x34C6FFEA, 0xFE28ED61, 0xEE7C3C73,
        0x5D4A14D9, 0xE864B7E3, 0x42105D14, 0x203E13E0, 0x45EEE2B6, 0xA3AAABEA, 0xDB6C4F15, 0xFACB4FD0,
        0xC742F442, 0xEF6ABBB5, 0x654F3B1D, 0x41CD2105, 0xD81E799E, 0x86854DC7, 0xE44B476A, 0x3D816250,
        0xCF62A1F2, 0x5B8D2646, 0xFC8883A0, 0xC1C7B6A3, 0x7F1524C3, 0x69CB7492, 0x47848A0B, 0x5692B285,
        0x095BBF00, 0xAD19489D, 0x1462B174, 0x23820E00, 0x58428D2A, 0x0C55F5EA, 0x1DADF43E, 0x233F7061,
        0x3372F092, 0x8D937E41, 0xD65FECF1, 0x6C223BDB, 0x7CDE3759, 0xCBEE7460, 0x4085F2A7, 0xCE77326E,
        0xA6078084, 0x19F8509E, 0xE8EFD855, 0x61D99735, 0xA969A7AA, 0xC50C06C2, 0x5A04ABFC, 0x800BCADC,
        0x9E447A2E, 0xC3453484, 0xFDD56705, 0x0E1E9EC9, 0xDB73DBD3, 0x105588CD, 0x675FDA79, 0xE3674340,
        0xC5C43465, 0x713E38D8, 0x3D28F89E, 0xF16DFF20, 0x153E21E7, 0x8FB03D4A, 0xE6E39F2B, 0xDB83ADF7,
    ],
    [
        0xE93D5A68, 0x948140F7, 0xF64C261C, 0x94692934, 0x411520F7, 0x7602D4F7, 0xBCF46B2E, 0xD4A20068,
        0xD4082471, 0x3320F46A, 0x43B7D4B7, 0x500061AF, 0x1E39F62E, 0x97244546, 0x14214F74, 0xBF8B8840,
        0x4D95FC1D, 0x96B591AF, 0x70F4DDD3, 0x66A02F45, 0xBFBC09EC, 0x03BD9785, 0x7FAC6DD0, 0x31CB8504,
        0x96EB27B3, 0x55FD3941, 0xDA2547E6, 0xABCA0A9A, 0x28507825, 0x530429F4, 0x0A2C86DA, 0xE9B66DFB,
        0x68DC1462, 0xD7486900, 0x680EC0A4, 0x27A18DEE, 0x4F3FFEA2, 0xE887AD8C, 0xB58CE006, 0x7AF4D6B6,
        0xAACE1E7C, 0xD3375FEC, 0xCE78A399, 0x406B2A42, 0x20FE9E35, 0xD9F385B9, 0xEE39D7AB, 0x3B124E8B,
        0x1DC9FAF7, 0x4B6D1856, 0x26A36631, 0xEAE397B2, 0x3A6EFA74, 0xDD5B4332, 0x6841E7F7, 0xCA7820FB,
        0xFB0AF54E, 0xD8FEB397, 0x454056AC, 0xBA489527, 0x55533A3A, 0x20838D87, 0xFE6BA9B7, 0xD096954B,
        0x55A867BC, 0xA1159A58, 0xCCA92963, 0x99E1DB33, 0xA62A4A56, 0x3F3125F9, 0x5EF47E1C, 0x9029317C,
        0xFDF8E802, 0x04272F70, 0x80BB155C, 0x05282CE3, 0x95C11548, 0xE4C66D22, 0x48C1133F, 0xC70F86DC,
        0x07F9C9EE, 0x41041F0F, 0x404779A4, 0x5D886E17, 0x325F51EB, 0xD59BC0D1, 0xF2BCC18F, 0x41113564,
        0x257B7834, 0x602A9C60, 0xDFF8E8A3, 0x1F636C1B, 0x0E12B4C2, 0x02E1329E, 0xAF664FD1, 0xCAD18115,
        0x6B2395E0, 0x333E92E1, 0x3B240B62, 0xEEBEB922, 0x85B2A20E, 0xE6BA0D99, 0xDE720C8C, 0x2DA2F728,
        0xD0127845, 0x95B794FD, 0x647D0862, 0xE7CCF5F0, 0x5449A36F, 0x877D48FA, 0xC39DFD27, 0xF33E8D1E,
        0x0A476341, 0x992EFF74, 0x3A6F6EAB, 0xF4F8FD37, 0xA812DC60, 0xA1EBDDF8, 0x991BE14C, 0xDB6E6B0D,
        0xC67B5510, 0x6D672C37, 0x2765D43B, 0xDCD0E804, 0xF1290DC7, 0xCC00FFA3, 0xB5390F92, 0x690FED0B,
        0x667B9FFB, 0xCEDB7D9C, 0xA091CF0B, 0xD9155EA3, 0xBB132F88, 0x515BAD24, 0x7B9479BF, 0x763BD6EB,
        0x37392EB3, 0xCC115979, 0x8026E297, 0xF42E312D, 0x6842ADA7, 0xC66A2B3B, 0x12754CCC, 0x782EF11C,
        0x6A124237, 0xB79251E7, 0x06A1BBE6, 0x4BFB6350, 0x1A6B1018, 0x11CAEDFA, 0x3D25BDD8, 0xE2E1C3C9,
        0x44421659, 0x0A121386, 0xD90CEC6E, 0xD5ABEA2A, 0x64AF674E, 0xDA86A85F, 0xBEBFE988, 0x64E4C3FE,
        0x9DBC8057, 0xF0F7C086, 0x60787BF8, 0x6003604D, 0xD1FD8346, 0xF6381FB0, 0x7745AE04, 0xD736FCCC,
        0x83426B33, 0xF01EAB71, 0xB0804187, 0x3C005E5F, 0x77A057BE, 0xBDE8AE24, 0x55464299, 0xBF582E61,
        0x4E58F48F, 0xF2DDFDA2, 0xF474EF38, 0x8789BDC2, 0x5366F9C3, 0xC8B38E74, 0xB475F255, 0x46FCD9B9,
        0x7AEB2661, 0x8B1DDF84, 0x846A0E79, 0x915F95E2, 0x466E598E, 0x20B45770, 0x8CD55591, 0xC902DE4C,
        0xB90BACE1, 0xBB8205D0, 0x11A86248, 0x7574A99E, 0xB77F19B6, 0xE0A9DC09, 0x662D09A1, 0xC4324633,
        0xE85A1F02, 0x09F0BE8C, 0x4A99A025, 0x1D6EFE10, 0x1AB93D1D, 0x0BA5A4DF, 0xA186F20F, 0x2868F169,
        0xDCB7DA83, 0x573906FE, 0xA1E2CE9B, 0x4FCD7F52, 0x50115E01, 0xA70683FA, 0xA002B5C4, 0x0DE6D027,
        0x9AF88C27, 0x773F8641, 0xC3604C06, 0x61A806B5, 0xF0177A28, 0xC0F586E0, 0x006058AA, 0x30DC7D62,
        0x11E69ED7, 0x2338EA63, 0x53C2DD94, 0xC2C21634, 0xBBCBEE56, 0x90BCB6DE, 0xEBFC7DA1, 0xCE591D76,
        0x6F05E409, 0x4B7C0188, 0x39720A3D, 0x7C927C24, 0x86E3725F, 0x724D9DB9, 0x1AC15BB4, 0xD39EB8FC,
        0xED545578, 0x08FCA5B5, 0xD83D7CD3, 0x4DAD0FC4, 0x1E50EF5E, 0xB161E6F8, 0xA28514D9, 0x6C51133C,
        0x6FD5C7E7, 0x56E14EC4, 0x362ABFCE, 0xDDC6C837, 0xD79A3234, 0x92638212, 0x670EFA8E, 0x406000E0,
    ],
    [
        0x3A39CE37, 0xD3FAF5CF, 0xABC27737, 0x5AC52D1B, 0x5CB0679E, 0x4FA33742, 0xD3822740, 0x99BC9BBE,
        0xD5118E9D, 0xBF0F7315, 0xD62D1C7E, 0xC700C47B, 0xB78C1B6B, 0x21A19045, 0xB26EB1BE, 0x6A366EB4,
        0x5748AB2F, 0xBC946E79, 0xC6A376D2, 0x6549C2C8, 0x530FF8EE, 0x468DDE7D, 0xD5730A1D, 0x4CD04DC6,
        0x2939BBDB, 0xA9BA4650, 0xAC9526E8, 0xBE5EE304, 0xA1FAD5F0, 0x6A2D519A, 0x63EF8CE2, 0x9A86EE22,
        0xC089C2B8, 0x43242EF6, 0xA51E03AA, 0x9CF2D0A4, 0x83C061BA, 0x9BE96A4D, 0x8FE51550, 0xBA645BD6,
        0x2826A2F9, 0xA73A3AE1, 0x4BA99586, 0xEF5562E9, 0xC72FEFD3, 0xF752F7DA, 0x3F046F69, 0x77FA0A59,
        0x80E4A915, 0x87B08601, 0x9B09E6AD, 0x3B3EE593, 0xE990FD5A, 0x9E34D797, 0x2CF0B7D9, 0x022B8B51,
        0x96D5AC3A, 0x017DA67D, 0xD1CF3ED6, 0x7C7D2D28, 0x1F9F25CF, 0xADF2B89B, 0x5AD6B472, 0x5A88F54C,
        0xE029AC71, 0xE019A5E6, 0x47B0ACFD, 0xED93FA9B, 0xE8D3C48D, 0x283B57CC, 0xF8D56629, 0x79132E28,
        0x785F0191, 0xED756055, 0xF7960E44, 0xE3D35E8C, 0x15056DD4, 0x88F46DBA, 0x03A16125, 0x0564F0BD,
        0xC3EB9E15, 0x3C9057A2, 0x97271AEC, 0xA93A072A, 0x1B3F6D9B, 0x1E6321F5, 0xF59C66FB, 0x26DCF319,
        0x7533D928, 0xB155FDF5, 0x03563482, 0x8ABA3CBB, 0x28517711, 0xC20AD9F8, 0xABCC5167, 0xCCAD925F,
        0x4DE81751, 0x3830DC8E, 0x379D5862, 0x9320F991, 0xEA7A90C2, 0xFB3E7BCE, 0x5121CE64, 0x774FBE32,
        0xA8B6E37E, 0xC3293D46, 0x48DE5369, 0x6413E680, 0xA2AE0810, 0xDD6DB224, 0x69852DFD, 0x09072166,
        0xB39A460A, 0x6445C0DD, 0x586CDECF, 0x1C20C8AE, 0x5BBEF7DD, 0x1B588D40, 0xCCD2017F, 0x6BB4E3BB,
        0xDDA26A7E, 0x3A59FF45, 0x3E350A44, 0xBCB4CDD5, 0x72EACEA8, 0xFA6484BB, 0x8D6612AE, 0xBF3C6F47,
        0xD29BE463, 0x542F5D9E, 0xAEC2771B, 0xF64E6370, 0x740E0D8D, 0xE75B1357, 0xF8721671, 0xAF537D5D,
        0x4040CB08, 0x4EB4E2CC, 0x34D2466A, 0x0115AF84, 0xE1B00428, 0x95983A1D, 0x06B89FB4, 0xCE6EA048,
        0x6F3F3B82, 0x3520AB82, 0x011A1D4B, 0x277227F8, 0x611560B1, 0xE7933FDC, 0xBB3A792B, 0x344525BD,
        0xA08839E1, 0x51CE794B, 0x2F32C9B7, 0xA01FBAC9, 0xE01CC87E, 0xBCC7D1F6, 0xCF0111C3, 0xA1E8AAC7,
        0x1A908749, 0xD44FBD9A, 0xD0DADECB, 0xD50ADA38, 0x0339C32A, 0xC6913667, 0x8DF9317C, 0xE0B12B4F,
        0xF79E59B7, 0x43F5BB3A, 0xF2D519FF, 0x27D9459C, 0xBF97222C, 0x15E6FC2A, 0x0F91FC71, 0x9B941525,
        0xFAE59361, 0xCEB69CEB, 0xC2A86459, 0x12BAA8D1, 0xB6C1075E, 0xE3056A0C, 0x10D25065, 0xCB03A442,
        0xE0EC6E0E, 0x1698DB3B, 0x4C98A0BE, 0x3278E964, 0x9F1F9532, 0xE0D392DF, 0xD3A0342B, 0x8971F21E,
        0x1B0A7441, 0x4BA3348C, 0xC5BE7120, 0xC37632D8, 0xDF359F8D, 0x9B992F2E, 0xE60B6F47, 0x0FE3F11D,
        0xE54CDA54, 0x1EDAD891, 0xCE6279CF, 0xCD3E7E6F, 0x1618B166, 0xFD2C1D05, 0x848FD2C5, 0xF6FB2299,
        0xF523F357, 0xA6327623, 0x93A83531, 0x56CCCD02, 0xACF08162, 0x5A75EBB5, 0x6E163697, 0x88D273CC,
        0xDE966292, 0x81B949D0, 0x4C50901B, 0x71C65614, 0xE6C6C7BD, 0x327A140A, 0x45E1D006, 0xC3F27B9A,
        0xC9AA53FD, 0x62A80F00, 0xBB25BFE2, 0x35BDD2F6, 0x71126905, 0xB2040222, 0xB6CBCF7C, 0xCD769C2B,
        0x53113EC0, 0x1640E3D3, 0x38ABBD60, 0x2547ADF0, 0xBA38209C, 0xF746CE76, 0x77AFA1C5, 0x20756060,
        0x85CBFE4E, 0x8AE88DD8, 0x7AAAF9B0, 0x4CF9AA7E, 0x1948C25C, 0x02FB8A8C, 0x01C36AE4, 0xD6EBE1F9,
        0x90D4F869, 0xA65CDEA0, 0x3F09252D, 0xC208E69F, 0xB74E6132, 0xCE77E25B, 0x578FDFE3, 0x3AC372E6,
    ],
];

pub(crate) fn murmur3_32(data: &[u8], seed: u32) -> u32 {
    const C1: u32 = 0xcc9e2d51;
    const C2: u32 = 0x1b873593;
    let mut h1 = seed;
    for chunk in data.chunks_exact(4) {
        let mut k1 = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        k1 = k1.wrapping_mul(C1).rotate_left(15).wrapping_mul(C2);
        h1 ^= k1;
        h1 = h1.rotate_left(13).wrapping_mul(5).wrapping_add(0xe6546b64);
    }
    let rem = data.len() % 4;
    if rem > 0 {
        let tail = &data[data.len() - rem..];
        let mut k1 = 0u32;
        if rem >= 3 { k1 ^= (tail[2] as u32) << 16; }
        if rem >= 2 { k1 ^= (tail[1] as u32) << 8; }
        k1 ^= tail[0] as u32;
        k1 = k1.wrapping_mul(C1).rotate_left(15).wrapping_mul(C2);
        h1 ^= k1;
    }
    h1 ^= data.len() as u32;
    h1 ^= h1 >> 16;
    h1 = h1.wrapping_mul(0x85ebca6b);
    h1 ^= h1 >> 13;
    h1 = h1.wrapping_mul(0xc2b2ae35);
    h1 ^ (h1 >> 16)
}

pub(crate) struct Blowfish {
    p: [u32; 18],
    s: [[u32; 256]; 4],
}

impl Blowfish {
    pub(crate) fn new(key: &[u8]) -> Result<Self> {
        if key.is_empty() {
            return msg("Blowfish requiert une clé non vide (1 à 56 octets).");
        }
        let k = &key[..key.len().min(56)];
        let mut bf = Self { p: BF_P_INIT, s: BF_S_INIT };
        let mut idx = 0usize;
        for pi in &mut bf.p {
            let mut data = 0u32;
            for _ in 0..4 {
                data = (data << 8) | (k[idx] as u32);
                idx = (idx + 1) % k.len();
            }
            *pi ^= data;
        }
        let (mut l, mut r) = (0u32, 0u32);
        for i in (0..18).step_by(2) {
            (l, r) = bf.encrypt_pair(l, r);
            bf.p[i] = l;
            bf.p[i + 1] = r;
        }
        for box_i in 0..4 {
            for i in (0..256).step_by(2) {
                (l, r) = bf.encrypt_pair(l, r);
                bf.s[box_i][i] = l;
                bf.s[box_i][i + 1] = r;
            }
        }
        Ok(bf)
    }

    #[inline]
    fn f(&self, x: u32) -> u32 {
        let a = ((x >> 24) & 0xFF) as usize;
        let b = ((x >> 16) & 0xFF) as usize;
        let c = ((x >> 8) & 0xFF) as usize;
        let d = (x & 0xFF) as usize;
        (self.s[0][a].wrapping_add(self.s[1][b]) ^ self.s[2][c]).wrapping_add(self.s[3][d])
    }

    fn encrypt_pair(&self, mut l: u32, mut r: u32) -> (u32, u32) {
        for i in 0..16 {
            l ^= self.p[i];
            r ^= self.f(l);
            std::mem::swap(&mut l, &mut r);
        }
        std::mem::swap(&mut l, &mut r);
        r ^= self.p[16];
        l ^= self.p[17];
        (l, r)
    }

    fn decrypt_pair(&self, mut l: u32, mut r: u32) -> (u32, u32) {
        for i in (2..18).rev() {
            l ^= self.p[i];
            r ^= self.f(l);
            std::mem::swap(&mut l, &mut r);
        }
        std::mem::swap(&mut l, &mut r);
        r ^= self.p[1];
        l ^= self.p[0];
        (l, r)
    }

    fn encrypt_block(&self, blk: [u8; 8]) -> [u8; 8] {
        let (l, r) = self.encrypt_pair(
            u32::from_be_bytes([blk[0], blk[1], blk[2], blk[3]]),
            u32::from_be_bytes([blk[4], blk[5], blk[6], blk[7]]),
        );
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&l.to_be_bytes());
        out[4..8].copy_from_slice(&r.to_be_bytes());
        out
    }

    fn decrypt_block(&self, blk: [u8; 8]) -> [u8; 8] {
        let (l, r) = self.decrypt_pair(
            u32::from_be_bytes([blk[0], blk[1], blk[2], blk[3]]),
            u32::from_be_bytes([blk[4], blk[5], blk[6], blk[7]]),
        );
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&l.to_be_bytes());
        out[4..8].copy_from_slice(&r.to_be_bytes());
        out
    }

    pub(crate) fn encrypt_block_le(&self, blk: [u8; 8]) -> [u8; 8] {
        let (l, r) = self.encrypt_pair(
            u32::from_le_bytes([blk[0], blk[1], blk[2], blk[3]]),
            u32::from_le_bytes([blk[4], blk[5], blk[6], blk[7]]),
        );
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&l.to_le_bytes());
        out[4..8].copy_from_slice(&r.to_le_bytes());
        out
    }

    pub(crate) fn decrypt_block_le(&self, blk: [u8; 8]) -> [u8; 8] {
        let (l, r) = self.decrypt_pair(
            u32::from_le_bytes([blk[0], blk[1], blk[2], blk[3]]),
            u32::from_le_bytes([blk[4], blk[5], blk[6], blk[7]]),
        );
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&l.to_le_bytes());
        out[4..8].copy_from_slice(&r.to_le_bytes());
        out
    }
}

// ============================================================================
//  Spécifications & Modèles exposés au Frontend
// ============================================================================

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CipherAlgorithm {
    /// Aucun chiffrement : retrait d'un en-tête binaire personnalisé (ex. Unreal / Xbox WGS 4..256 octets avant GVAS/Zlib).
    HeaderOnly,
    /// XOR répétitif (1 octet ou multi-octets).
    Xor,
    /// XOR roulant dépendant de l'index (`b ^ (key[i % k] + i)`).
    RollingXor,
    /// Inversion de bits (^ 0xFF).
    BitNot,
    /// Rotation binaire vers la droite sur chaque octet (`shift`: 1..=7 bits).
    RotateBits,
    /// Inversion d'endianness par mots de 16 bits (`shift = 2`) ou 32 bits (`shift = 4`).
    ByteSwap,
    /// Décalage d'octets (ROT / César binaire).
    ByteShift,
    /// Stream cipher RC4.
    Rc4,
    /// ChaCha20 (clé 32 octets, nonce 12 octets préfixé ou nul).
    ChaCha20,
    /// XTEA (blocs 64 bits, clé 128 bits, ECB/CBC).
    XteaCbc,
    /// Blowfish (blocs 64 bits, clé 1..56 octets, ECB/CBC).
    BlowfishEcb,
    BlowfishCbc,
    /// DES / 3DES (blocs 64 bits, clé 8/16/24 octets, CBC/ECB — utilisé par Unity .NET & Microsoft Store).
    DesCbc,
    TripleDesCbc,
    /// Unity Easy Save 3 : [16o IV][AES-128-CBC PKCS7] avec clé PBKDF2-HMAC-SHA1(mdp, IV, 100 itérations).
    UnityEs3,
    /// AES-ECB (128 / 192 / 256 selon la taille de clé).
    AesEcb,
    /// AES-CBC (IV préfixé 16 octets, IV nul, ou IV hexadécimal fourni).
    AesCbc,
    /// AES-CTR (nonce 16 octets préfixé ou nul).
    AesCtr,
    /// AES-CFB128 (utilisé par Godot / moteurs custom).
    AesCfb,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum KeyEncoding {
    Utf8,
    Hex,
    Sha256,
    Md5,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PaddingMode {
    Pkcs7,
    Zero,
    None,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum IvMode {
    Prepended,
    Zero,
    Hex,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DecryptSpec {
    pub algorithm: CipherAlgorithm,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_key_enc")]
    pub key_encoding: KeyEncoding,
    #[serde(default = "default_padding")]
    pub padding: PaddingMode,
    #[serde(default = "default_iv_mode")]
    pub iv_mode: IvMode,
    #[serde(default)]
    pub iv_hex: String,
    /// Nombre d'octets d'en-tête conservés intacts au début du fichier (avant déchiffrement / décompression).
    #[serde(default)]
    pub header_skip: usize,
    /// Applique un décalage fixe sur les octets si `algorithm == ByteShift`.
    #[serde(default)]
    pub shift: u8,
    /// Tente de décoder une couche Base64/Hex externe avant déchiffrement (ex. JSON/texte enveloppant le chiffré).
    #[serde(default = "default_true")]
    pub unwrap_outer_text: bool,
}

fn default_key_enc() -> KeyEncoding {
    KeyEncoding::Utf8
}
fn default_padding() -> PaddingMode {
    PaddingMode::Pkcs7
}
fn default_iv_mode() -> IvMode {
    IvMode::Prepended
}
fn default_true() -> bool {
    true
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AutoDecryptInfo {
    pub title: String,
    pub detail: String,
    pub confidence: u8,
    pub spec: DecryptSpec,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AutoCandidate {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub detected_format: String,
    pub field_count: usize,
    pub confidence: u8,
    pub spec: DecryptSpec,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncryptionAnalysis {
    pub file_size: usize,
    pub entropy: f64,
    pub aes_block_aligned: bool,
    pub aes_minus_iv_aligned: bool,
    pub printable_ratio: f64,
    pub outer_encoding: Option<String>,
    pub head_hex: String,
    pub head_ascii: String,
    pub embedded_signatures: Vec<String>,
    pub candidates: Vec<AutoCandidate>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecryptedPreview {
    pub document: SaveDocument,
    pub detected_format: String,
    pub hex_preview: String,
    pub text_preview: Option<String>,
    pub post_layers: Vec<String>,
}

// ============================================================================
//  Utilitaires d'encodage & dérivation
// ============================================================================

fn parse_hex(s: &str) -> Result<Vec<u8>> {
    let clean: String = s
        .trim()
        .strip_prefix("0x")
        .or_else(|| s.trim().strip_prefix("0X"))
        .unwrap_or(s.trim())
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':' && *c != '-')
        .collect();
    if clean.is_empty() || clean.len() % 2 != 0 {
        return msg("Chaîne hexadécimale invalide (nombre pair de chiffres hexadécimaux requis).");
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for i in (0..clean.len()).step_by(2) {
        let b = u8::from_str_radix(&clean[i..i + 2], 16)
            .map_err(|_| AppError::Msg("Caractère hexadécimal invalide dans la clé.".into()))?;
        out.push(b);
    }
    Ok(out)
}



fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn looks_like_hex_text(raw: &[u8]) -> Option<Vec<u8>> {
    let s = std::str::from_utf8(raw).ok()?.trim();
    if s.len() < 16 || s.len() % 2 != 0 {
        return None;
    }
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    parse_hex(s).ok()
}

fn derive_key_bytes(spec: &DecryptSpec) -> Result<Vec<u8>> {
    let raw = match spec.key_encoding {
        KeyEncoding::Utf8 => spec.key.as_bytes().to_vec(),
        KeyEncoding::Hex => parse_hex(&spec.key)?,
        KeyEncoding::Sha256 => sha256(spec.key.as_bytes()).to_vec(),
        KeyEncoding::Md5 => md5(spec.key.as_bytes()).to_vec(),
    };
    Ok(raw)
}

fn resolve_iv(spec: &DecryptSpec, ciphertext: &[u8]) -> Result<([u8; 16], usize)> {
    match spec.iv_mode {
        IvMode::Prepended => {
            if ciphertext.len() < 16 {
                return msg("Fichier trop court pour contenir un IV de 16 octets.");
            }
            let mut iv = [0u8; 16];
            iv.copy_from_slice(&ciphertext[..16]);
            Ok((iv, 16))
        }
        IvMode::Zero => Ok(([0u8; 16], 0)),
        IvMode::Hex => {
            let v = parse_hex(&spec.iv_hex)?;
            if v.len() != 16 {
                return msg("L'IV hexadécimal doit contenir exactement 16 octets (32 caractères).");
            }
            let mut iv = [0u8; 16];
            iv.copy_from_slice(&v);
            Ok((iv, 0))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OuterTextKind {
    None,
    Base64 { url_safe: bool, pad: bool },
    Hex { uppercase: bool },
}

fn strip_outer_text(raw: &[u8], enabled: bool) -> (Vec<u8>, OuterTextKind) {
    if !enabled {
        return (raw.to_vec(), OuterTextKind::None);
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        let t = s.trim();
        if let Some(hex_bytes) = looks_like_hex_text(t.as_bytes()) {
            let uppercase = t.chars().any(|c| c.is_ascii_uppercase());
            return (hex_bytes, OuterTextKind::Hex { uppercase });
        }
        let clean: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        if clean.len() >= 16
            && clean.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'-' | b'_' | b'='))
        {
            let url_safe = clean.contains('-') || clean.contains('_');
            if !(url_safe && (clean.contains('+') || clean.contains('/'))) {
                let pad = clean.ends_with('=');
                let mut padded = clean.clone();
                match padded.len() % 4 {
                    2 => padded.push_str("=="),
                    3 => padded.push('='),
                    _ => {}
                }
                let engine = if url_safe {
                    &base64::engine::general_purpose::URL_SAFE
                } else {
                    &STANDARD
                };
                if let Ok(dec) = engine.decode(padded.as_bytes()) {
                    return (dec, OuterTextKind::Base64 { url_safe, pad });
                }
            }
        }
    }
    (raw.to_vec(), OuterTextKind::None)
}

fn restore_outer_text(bytes: Vec<u8>, kind: OuterTextKind) -> Vec<u8> {
    match kind {
        OuterTextKind::None => bytes,
        OuterTextKind::Hex { uppercase } => {
            let h = encode_hex(&bytes);
            if uppercase { h.to_ascii_uppercase().into_bytes() } else { h.into_bytes() }
        }
        OuterTextKind::Base64 { url_safe, pad } => {
            use base64::engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig};
            let cfg = GeneralPurposeConfig::new()
                .with_encode_padding(pad)
                .with_decode_padding_mode(DecodePaddingMode::Indifferent);
            let alpha = if url_safe { &base64::alphabet::URL_SAFE } else { &base64::alphabet::STANDARD };
            GeneralPurpose::new(alpha, cfg).encode(&bytes).into_bytes()
        }
    }
}

fn read_limited_slice(r: impl Read) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    r.take(MAX_OUT + 1).read_to_end(&mut out)?;
    if out.len() as u64 > MAX_OUT {
        return msg("Flux décompressé trop volumineux.");
    }
    Ok(out)
}



/// Déchiffre uniquement la couche crypto (sans retirer les couches postérieures).
pub fn decrypt_payload(cipher_bytes: &[u8], spec: &DecryptSpec) -> Result<Vec<u8>> {
    if spec.header_skip > cipher_bytes.len() {
        return msg("Le décalage d'en-tête dépasse la taille du fichier.");
    }
    let body = &cipher_bytes[spec.header_skip..];

    match spec.algorithm {
        CipherAlgorithm::HeaderOnly => Ok(body.to_vec()),
        CipherAlgorithm::BitNot => Ok(body.iter().map(|b| !b).collect()),
        CipherAlgorithm::RotateBits => {
            let s = (spec.shift & 7) as u32;
            Ok(body.iter().map(|b| b.rotate_right(s)).collect())
        }
        CipherAlgorithm::ByteSwap => {
            let width = if spec.shift == 4 { 4 } else { 2 };
            let mut out = body.to_vec();
            for chunk in out.chunks_exact_mut(width) {
                chunk.reverse();
            }
            Ok(out)
        }
        CipherAlgorithm::ByteShift => Ok(body.iter().map(|b| b.wrapping_sub(spec.shift)).collect()),
        CipherAlgorithm::Xor => {
            let key = derive_key_bytes(spec)?;
            if key.is_empty() {
                return msg("Veuillez fournir une clé XOR.");
            }
            Ok(body.iter().enumerate().map(|(i, &b)| b ^ key[i % key.len()]).collect())
        }
        CipherAlgorithm::RollingXor => {
            let key = derive_key_bytes(spec)?;
            if key.is_empty() {
                return msg("Veuillez fournir une clé XOR roulante.");
            }
            Ok(body
                .iter()
                .enumerate()
                .map(|(i, &b)| b ^ key[i % key.len()].wrapping_add((i & 0xFF) as u8))
                .collect())
        }
        CipherAlgorithm::Rc4 => {
            let key = derive_key_bytes(spec)?;
            rc4_crypt(&key, body)
        }
        CipherAlgorithm::ChaCha20 => {
            let key = derive_key_bytes(spec)?;
            let (nonce, skip) = match spec.iv_mode {
                IvMode::Prepended => {
                    if body.len() < 12 {
                        return msg("Données trop courtes pour contenir un nonce ChaCha20 de 12 octets.");
                    }
                    let mut n = [0u8; 12];
                    n.copy_from_slice(&body[..12]);
                    (n, 12)
                }
                IvMode::Zero => ([0u8; 12], 0),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 12 {
                        return msg("Le nonce ChaCha20 hexadécimal doit contenir 12 octets (24 caractères).");
                    }
                    let mut n = [0u8; 12];
                    n.copy_from_slice(&v);
                    (n, 0)
                }
            };
            chacha20_crypt(&key, &nonce, &body[skip..])
        }
        CipherAlgorithm::XteaCbc => {
            let key_bytes = derive_key_bytes(spec)?;
            let k = xtea_key(&key_bytes)?;
            let (iv, skip) = match spec.iv_mode {
                IvMode::Prepended => {
                    if body.len() < 8 {
                        return msg("Données trop courtes pour contenir un IV XTEA de 8 octets.");
                    }
                    let mut v = [0u8; 8];
                    v.copy_from_slice(&body[..8]);
                    (v, 8)
                }
                IvMode::Zero => ([0u8; 8], 0),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 8 {
                        return msg("L'IV XTEA doit contenir 8 octets (16 caractères hex).");
                    }
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&v);
                    (arr, 0)
                }
            };
            let ct = &body[skip..];
            if ct.is_empty() || ct.len() % 8 != 0 {
                return msg("La taille des données XTEA doit être un multiple de 8 octets.");
            }
            let mut plain = Vec::with_capacity(ct.len());
            let mut prev = iv;
            for blk in ct.chunks_exact(8) {
                let arr: [u8; 8] = blk.try_into().unwrap();
                let mut dec = xtea_decrypt_block(&k, arr);
                for (d, p) in dec.iter_mut().zip(prev.iter()) {
                    *d ^= *p;
                }
                plain.extend_from_slice(&dec);
                if spec.iv_mode != IvMode::Zero || !spec.iv_hex.is_empty() {
                    prev = arr;
                } else {
                    prev = [0u8; 8];
                }
            }
            match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_unpad_n(&plain, 8),
                PaddingMode::Zero => Ok(zero_unpad(&plain)),
                PaddingMode::None => Ok(plain),
            }
        }
        CipherAlgorithm::BlowfishEcb => {
            let key_bytes = derive_key_bytes(spec)?;
            let bf = Blowfish::new(&key_bytes)?;
            if body.is_empty() || body.len() % 8 != 0 {
                return msg("La taille des données Blowfish doit être un multiple de 8 octets.");
            }
            let mut plain = Vec::with_capacity(body.len());
            for blk in body.chunks_exact(8) {
                plain.extend_from_slice(&bf.decrypt_block(blk.try_into().unwrap()));
            }
            match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_unpad_n(&plain, 8),
                PaddingMode::Zero => Ok(zero_unpad(&plain)),
                PaddingMode::None => Ok(plain),
            }
        }
        CipherAlgorithm::BlowfishCbc => {
            let key_bytes = derive_key_bytes(spec)?;
            let bf = Blowfish::new(&key_bytes)?;
            let (iv, skip) = match spec.iv_mode {
                IvMode::Prepended => {
                    if body.len() < 8 {
                        return msg("Données trop courtes pour contenir un IV Blowfish de 8 octets.");
                    }
                    let mut v = [0u8; 8];
                    v.copy_from_slice(&body[..8]);
                    (v, 8)
                }
                IvMode::Zero => ([0u8; 8], 0),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 8 {
                        return msg("L'IV Blowfish doit contenir 8 octets (16 caractères hex).");
                    }
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&v);
                    (arr, 0)
                }
            };
            let ct = &body[skip..];
            if ct.is_empty() || ct.len() % 8 != 0 {
                return msg("La taille des données Blowfish doit être un multiple de 8 octets.");
            }
            let mut plain = Vec::with_capacity(ct.len());
            let mut prev = iv;
            for blk in ct.chunks_exact(8) {
                let arr: [u8; 8] = blk.try_into().unwrap();
                let mut dec = bf.decrypt_block(arr);
                for (d, p) in dec.iter_mut().zip(prev.iter()) {
                    *d ^= *p;
                }
                plain.extend_from_slice(&dec);
                prev = arr;
            }
            match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_unpad_n(&plain, 8),
                PaddingMode::Zero => Ok(zero_unpad(&plain)),
                PaddingMode::None => Ok(plain),
            }
        }
        CipherAlgorithm::DesCbc | CipherAlgorithm::TripleDesCbc => {
            let key_bytes = derive_key_bytes(spec)?;
            let is_3des = spec.algorithm == CipherAlgorithm::TripleDesCbc;
            if !is_3des && key_bytes.len() != 8 {
                return msg("DES requiert une clé de 8 octets.");
            }
            if is_3des && key_bytes.len() != 16 && key_bytes.len() != 24 {
                return msg("Triple-DES requiert une clé de 16 ou 24 octets.");
            }
            let (iv, skip) = match spec.iv_mode {
                IvMode::Prepended => {
                    if body.len() < 8 {
                        return msg("Données trop courtes pour contenir un IV DES de 8 octets.");
                    }
                    let mut v = [0u8; 8];
                    v.copy_from_slice(&body[..8]);
                    (v, 8)
                }
                IvMode::Zero => ([0u8; 8], 0),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 8 {
                        return msg("L'IV DES/3DES doit contenir 8 octets (16 caractères hex).");
                    }
                    let mut arr = [0u8; 8];
                    arr.copy_from_slice(&v);
                    (arr, 0)
                }
            };
            let ct = &body[skip..];
            if ct.is_empty() || ct.len() % 8 != 0 {
                return msg("La taille des données DES/3DES doit être un multiple de 8 octets.");
            }
            let sk1 = des_subkeys(&key_bytes[0..8]);
            let sk2 = if is_3des { Some(des_subkeys(&key_bytes[8..16])) } else { None };
            let sk3 = if is_3des {
                Some(des_subkeys(if key_bytes.len() == 24 { &key_bytes[16..24] } else { &key_bytes[0..8] }))
            } else {
                None
            };
            let mut plain = Vec::with_capacity(ct.len());
            let mut prev = iv;
            for blk in ct.chunks_exact(8) {
                let arr: [u8; 8] = blk.try_into().unwrap();
                let mut dec = if let (Some(s2), Some(s3)) = (sk2.as_ref(), sk3.as_ref()) {
                    let t1 = des_block(arr, s3, false);
                    let t2 = des_block(t1, s2, true);
                    des_block(t2, &sk1, false)
                } else {
                    des_block(arr, &sk1, false)
                };
                for (d, p) in dec.iter_mut().zip(prev.iter()) {
                    *d ^= *p;
                }
                plain.extend_from_slice(&dec);
                prev = arr;
            }
            match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_unpad_n(&plain, 8),
                PaddingMode::Zero => Ok(zero_unpad(&plain)),
                PaddingMode::None => Ok(plain),
            }
        }
        CipherAlgorithm::UnityEs3 => {
            if body.len() < 32 || (body.len() - 16) % 16 != 0 {
                return msg("Format Easy Save 3 invalide : minimum 32 octets et blocs de 16 octets après l'IV.");
            }
            let iv: [u8; 16] = body[..16].try_into().unwrap();
            let key = pbkdf2_hmac_sha1(spec.key.as_bytes(), &iv, 100, 16);
            let aes = Aes::new(&key)?;
            let mut plain = Vec::with_capacity(body.len() - 16);
            let mut prev = iv;
            for blk in body[16..].chunks_exact(16) {
                let arr: [u8; 16] = blk.try_into().unwrap();
                let mut dec = aes.decrypt_block(&arr);
                for (d, p) in dec.iter_mut().zip(prev.iter()) {
                    *d ^= *p;
                }
                plain.extend_from_slice(&dec);
                prev = arr;
            }
            pkcs7_unpad(&plain)
        }
        CipherAlgorithm::AesEcb => {
            if body.is_empty() || body.len() % 16 != 0 {
                return msg("La taille des données chiffrées en AES-ECB doit être un multiple de 16 octets.");
            }
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let mut plain = Vec::with_capacity(body.len());
            for blk in body.chunks_exact(16) {
                let arr: [u8; 16] = blk.try_into().unwrap();
                plain.extend_from_slice(&aes.decrypt_block(&arr));
            }
            match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_unpad(&plain),
                PaddingMode::Zero => Ok(zero_unpad(&plain)),
                PaddingMode::None => Ok(plain),
            }
        }
        CipherAlgorithm::AesCbc => {
            let (iv, skip) = resolve_iv(spec, body)?;
            let ct = &body[skip..];
            if ct.is_empty() || ct.len() % 16 != 0 {
                return msg("La taille des données AES-CBC doit être un multiple de 16 octets.");
            }
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let mut plain = Vec::with_capacity(ct.len());
            let mut prev = iv;
            for blk in ct.chunks_exact(16) {
                let arr: [u8; 16] = blk.try_into().unwrap();
                let mut dec = aes.decrypt_block(&arr);
                for (d, p) in dec.iter_mut().zip(prev.iter()) {
                    *d ^= *p;
                }
                plain.extend_from_slice(&dec);
                prev = arr;
            }
            match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_unpad(&plain),
                PaddingMode::Zero => Ok(zero_unpad(&plain)),
                PaddingMode::None => Ok(plain),
            }
        }
        CipherAlgorithm::AesCtr => {
            let (mut counter, skip) = resolve_iv(spec, body)?;
            let ct = &body[skip..];
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let mut out = Vec::with_capacity(ct.len());
            for chunk in ct.chunks(16) {
                let ks = aes.encrypt_block(&counter);
                for (c, k) in chunk.iter().zip(ks.iter()) {
                    out.push(c ^ k);
                }
                // Incrément big-endian du compteur 128 bits
                for b in counter.iter_mut().rev() {
                    let (nb, carry) = b.overflowing_add(1);
                    *b = nb;
                    if !carry {
                        break;
                    }
                }
            }
            Ok(out)
        }
        CipherAlgorithm::AesCfb => {
            let (mut feedback, skip) = resolve_iv(spec, body)?;
            let ct = &body[skip..];
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let mut out = Vec::with_capacity(ct.len());
            for chunk in ct.chunks(16) {
                let ks = aes.encrypt_block(&feedback);
                let mut next_fb = [0u8; 16];
                for (i, (&c, &k)) in chunk.iter().zip(ks.iter()).enumerate() {
                    out.push(c ^ k);
                    next_fb[i] = c;
                }
                feedback = next_fb;
            }
            Ok(out)
        }
    }
}

/// Re-chiffre le contenu modifié (avec le même algorithme, clé et en-tête préservé).
pub fn encrypt_payload(plain: &[u8], original_cipher_bytes: &[u8], spec: &DecryptSpec) -> Result<Vec<u8>> {
    if spec.header_skip > original_cipher_bytes.len() {
        return msg("En-tête d'origine invalide.");
    }
    let header = &original_cipher_bytes[..spec.header_skip];
    let orig_body = &original_cipher_bytes[spec.header_skip..];

    let encrypted_body: Vec<u8> = match spec.algorithm {
        CipherAlgorithm::HeaderOnly => plain.to_vec(),
        CipherAlgorithm::BitNot => plain.iter().map(|b| !b).collect(),
        CipherAlgorithm::RotateBits => {
            let s = (spec.shift & 7) as u32;
            plain.iter().map(|b| b.rotate_left(s)).collect()
        }
        CipherAlgorithm::ByteSwap => {
            let width = if spec.shift == 4 { 4 } else { 2 };
            let mut out = plain.to_vec();
            for chunk in out.chunks_exact_mut(width) {
                chunk.reverse();
            }
            out
        }
        CipherAlgorithm::ByteShift => plain.iter().map(|b| b.wrapping_add(spec.shift)).collect(),
        CipherAlgorithm::Xor => {
            let key = derive_key_bytes(spec)?;
            if key.is_empty() {
                return msg("Clé XOR manquante.");
            }
            plain.iter().enumerate().map(|(i, &b)| b ^ key[i % key.len()]).collect()
        }
        CipherAlgorithm::RollingXor => {
            let key = derive_key_bytes(spec)?;
            if key.is_empty() {
                return msg("Clé XOR roulante manquante.");
            }
            plain
                .iter()
                .enumerate()
                .map(|(i, &b)| b ^ key[i % key.len()].wrapping_add((i & 0xFF) as u8))
                .collect()
        }
        CipherAlgorithm::Rc4 => {
            let key = derive_key_bytes(spec)?;
            rc4_crypt(&key, plain)?
        }
        CipherAlgorithm::ChaCha20 => {
            let key = derive_key_bytes(spec)?;
            let (nonce, prepend) = match spec.iv_mode {
                IvMode::Prepended => {
                    let iv16 = random_iv16();
                    let mut n = [0u8; 12];
                    n.copy_from_slice(&iv16[..12]);
                    (n, true)
                }
                IvMode::Zero => ([0u8; 12], false),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 12 {
                        return msg("Le nonce ChaCha20 hexadécimal doit contenir 12 octets.");
                    }
                    let mut n = [0u8; 12];
                    n.copy_from_slice(&v);
                    (n, false)
                }
            };
            let ct = chacha20_crypt(&key, &nonce, plain)?;
            if prepend {
                [nonce.as_slice(), &ct].concat()
            } else {
                ct
            }
        }
        CipherAlgorithm::XteaCbc => {
            let key_bytes = derive_key_bytes(spec)?;
            let k = xtea_key(&key_bytes)?;
            let (iv, prepend) = match spec.iv_mode {
                IvMode::Prepended => {
                    let iv16 = random_iv16();
                    let mut v = [0u8; 8];
                    v.copy_from_slice(&iv16[..8]);
                    (v, true)
                }
                IvMode::Zero => ([0u8; 8], false),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 8 {
                        return msg("L'IV XTEA doit contenir 8 octets.");
                    }
                    let mut v8 = [0u8; 8];
                    v8.copy_from_slice(&v);
                    (v8, false)
                }
            };
            let padded = match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_pad_n(plain, 8),
                PaddingMode::Zero => {
                    let rem = plain.len() % 8;
                    if rem == 0 { plain.to_vec() } else { let mut o = plain.to_vec(); o.resize(plain.len() + 8 - rem, 0); o }
                }
                PaddingMode::None => {
                    if plain.len() % 8 != 0 { return msg("Sans bourrage, la taille XTEA doit être multiple de 8 octets."); }
                    plain.to_vec()
                }
            };
            let mut out = Vec::with_capacity(padded.len() + if prepend { 8 } else { 0 });
            if prepend {
                out.extend_from_slice(&iv);
            }
            let mut prev = iv;
            for blk in padded.chunks_exact(8) {
                let mut x = [0u8; 8];
                for i in 0..8 {
                    x[i] = blk[i] ^ prev[i];
                }
                let enc = xtea_encrypt_block(&k, x);
                out.extend_from_slice(&enc);
                if spec.iv_mode != IvMode::Zero || !spec.iv_hex.is_empty() {
                    prev = enc;
                }
            }
            out
        }
        CipherAlgorithm::BlowfishEcb => {
            let key_bytes = derive_key_bytes(spec)?;
            let bf = Blowfish::new(&key_bytes)?;
            let padded = match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_pad_n(plain, 8),
                PaddingMode::Zero => {
                    let rem = plain.len() % 8;
                    if rem == 0 {
                        plain.to_vec()
                    } else {
                        let mut o = plain.to_vec();
                        o.resize(plain.len() + 8 - rem, 0);
                        o
                    }
                }
                PaddingMode::None => {
                    if plain.len() % 8 != 0 {
                        return msg("Sans bourrage, la taille Blowfish doit être multiple de 8 octets.");
                    }
                    plain.to_vec()
                }
            };
            let mut out = Vec::with_capacity(padded.len());
            for blk in padded.chunks_exact(8) {
                out.extend_from_slice(&bf.encrypt_block(blk.try_into().unwrap()));
            }
            out
        }
        CipherAlgorithm::BlowfishCbc => {
            let key_bytes = derive_key_bytes(spec)?;
            let bf = Blowfish::new(&key_bytes)?;
            let (iv, prepend) = match spec.iv_mode {
                IvMode::Prepended => {
                    let iv16 = random_iv16();
                    let mut v = [0u8; 8];
                    v.copy_from_slice(&iv16[..8]);
                    (v, true)
                }
                IvMode::Zero => ([0u8; 8], false),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 8 {
                        return msg("L'IV Blowfish doit contenir 8 octets.");
                    }
                    let mut v8 = [0u8; 8];
                    v8.copy_from_slice(&v);
                    (v8, false)
                }
            };
            let padded = match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_pad_n(plain, 8),
                PaddingMode::Zero => {
                    let rem = plain.len() % 8;
                    if rem == 0 {
                        plain.to_vec()
                    } else {
                        let mut o = plain.to_vec();
                        o.resize(plain.len() + 8 - rem, 0);
                        o
                    }
                }
                PaddingMode::None => {
                    if plain.len() % 8 != 0 {
                        return msg("Sans bourrage, la taille Blowfish doit être multiple de 8 octets.");
                    }
                    plain.to_vec()
                }
            };
            let mut out = Vec::with_capacity(padded.len() + if prepend { 8 } else { 0 });
            if prepend {
                out.extend_from_slice(&iv);
            }
            let mut prev = iv;
            for blk in padded.chunks_exact(8) {
                let mut x = [0u8; 8];
                for i in 0..8 {
                    x[i] = blk[i] ^ prev[i];
                }
                let enc = bf.encrypt_block(x);
                out.extend_from_slice(&enc);
                prev = enc;
            }
            out
        }
        CipherAlgorithm::DesCbc | CipherAlgorithm::TripleDesCbc => {
            let key_bytes = derive_key_bytes(spec)?;
            let is_3des = spec.algorithm == CipherAlgorithm::TripleDesCbc;
            if !is_3des && key_bytes.len() != 8 {
                return msg("DES requiert une clé de 8 octets.");
            }
            if is_3des && key_bytes.len() != 16 && key_bytes.len() != 24 {
                return msg("Triple-DES requiert une clé de 16 ou 24 octets.");
            }
            let (iv, prepend) = match spec.iv_mode {
                IvMode::Prepended => {
                    let iv16 = random_iv16();
                    let mut v = [0u8; 8];
                    v.copy_from_slice(&iv16[..8]);
                    (v, true)
                }
                IvMode::Zero => ([0u8; 8], false),
                IvMode::Hex => {
                    let v = parse_hex(&spec.iv_hex)?;
                    if v.len() != 8 {
                        return msg("L'IV DES/3DES doit contenir 8 octets.");
                    }
                    let mut v8 = [0u8; 8];
                    v8.copy_from_slice(&v);
                    (v8, false)
                }
            };
            let sk1 = des_subkeys(&key_bytes[0..8]);
            let sk2 = if is_3des { Some(des_subkeys(&key_bytes[8..16])) } else { None };
            let sk3 = if is_3des {
                Some(des_subkeys(if key_bytes.len() == 24 { &key_bytes[16..24] } else { &key_bytes[0..8] }))
            } else {
                None
            };
            let padded = match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_pad_n(plain, 8),
                PaddingMode::Zero => {
                    let rem = plain.len() % 8;
                    if rem == 0 { plain.to_vec() } else { let mut o = plain.to_vec(); o.resize(plain.len() + 8 - rem, 0); o }
                }
                PaddingMode::None => {
                    if plain.len() % 8 != 0 { return msg("Sans bourrage, la taille DES doit être multiple de 8 octets."); }
                    plain.to_vec()
                }
            };
            let mut out = Vec::with_capacity(padded.len() + if prepend { 8 } else { 0 });
            if prepend {
                out.extend_from_slice(&iv);
            }
            let mut prev = iv;
            for blk in padded.chunks_exact(8) {
                let mut x = [0u8; 8];
                for i in 0..8 {
                    x[i] = blk[i] ^ prev[i];
                }
                let enc = if let (Some(s2), Some(s3)) = (sk2.as_ref(), sk3.as_ref()) {
                    let t1 = des_block(x, &sk1, true);
                    let t2 = des_block(t1, s2, false);
                    des_block(t2, s3, true)
                } else {
                    des_block(x, &sk1, true)
                };
                out.extend_from_slice(&enc);
                prev = enc;
            }
            out
        }
        CipherAlgorithm::UnityEs3 => {
            let iv = random_iv16();
            let key = pbkdf2_hmac_sha1(spec.key.as_bytes(), &iv, 100, 16);
            let aes = Aes::new(&key)?;
            let padded = pkcs7_pad(plain);
            let mut out = Vec::with_capacity(16 + padded.len());
            out.extend_from_slice(&iv);
            let mut prev = iv;
            for blk in padded.chunks_exact(16) {
                let mut x = [0u8; 16];
                for i in 0..16 {
                    x[i] = blk[i] ^ prev[i];
                }
                let enc = aes.encrypt_block(&x);
                out.extend_from_slice(&enc);
                prev = enc;
            }
            out
        }
        CipherAlgorithm::AesEcb => {
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let padded = match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_pad(plain),
                PaddingMode::Zero => zero_pad(plain),
                PaddingMode::None => {
                    if plain.len() % 16 != 0 {
                        return msg("Sans bourrage, la taille doit rester multiple de 16 octets.");
                    }
                    plain.to_vec()
                }
            };
            let mut out = Vec::with_capacity(padded.len());
            for blk in padded.chunks_exact(16) {
                let arr: [u8; 16] = blk.try_into().unwrap();
                out.extend_from_slice(&aes.encrypt_block(&arr));
            }
            out
        }
        CipherAlgorithm::AesCbc => {
            let (iv, prepend) = match spec.iv_mode {
                IvMode::Prepended => (random_iv16(), true),
                _ => (resolve_iv(spec, orig_body)?.0, false),
            };
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let padded = match spec.padding {
                PaddingMode::Pkcs7 => pkcs7_pad(plain),
                PaddingMode::Zero => zero_pad(plain),
                PaddingMode::None => {
                    if plain.len() % 16 != 0 {
                        return msg("Sans bourrage, la taille doit rester multiple de 16 octets.");
                    }
                    plain.to_vec()
                }
            };
            let mut out = Vec::with_capacity(padded.len() + if prepend { 16 } else { 0 });
            if prepend {
                out.extend_from_slice(&iv);
            }
            let mut prev = iv;
            for blk in padded.chunks_exact(16) {
                let mut x = [0u8; 16];
                for i in 0..16 {
                    x[i] = blk[i] ^ prev[i];
                }
                let enc = aes.encrypt_block(&x);
                out.extend_from_slice(&enc);
                prev = enc;
            }
            out
        }
        CipherAlgorithm::AesCtr => {
            let (mut counter, prepend) = match spec.iv_mode {
                IvMode::Prepended => (random_iv16(), true),
                _ => (resolve_iv(spec, orig_body)?.0, false),
            };
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let mut out = Vec::with_capacity(plain.len() + if prepend { 16 } else { 0 });
            if prepend {
                out.extend_from_slice(&counter);
            }
            for chunk in plain.chunks(16) {
                let ks = aes.encrypt_block(&counter);
                for (p, k) in chunk.iter().zip(ks.iter()) {
                    out.push(p ^ k);
                }
                for b in counter.iter_mut().rev() {
                    let (nb, carry) = b.overflowing_add(1);
                    *b = nb;
                    if !carry {
                        break;
                    }
                }
            }
            out
        }
        CipherAlgorithm::AesCfb => {
            let (mut feedback, prepend) = match spec.iv_mode {
                IvMode::Prepended => (random_iv16(), true),
                _ => (resolve_iv(spec, orig_body)?.0, false),
            };
            let key = derive_key_bytes(spec)?;
            let aes = Aes::new(&key)?;
            let mut out = Vec::with_capacity(plain.len() + if prepend { 16 } else { 0 });
            if prepend {
                out.extend_from_slice(&feedback);
            }
            for chunk in plain.chunks(16) {
                let ks = aes.encrypt_block(&feedback);
                let mut next_fb = [0u8; 16];
                for (i, (&p, &k)) in chunk.iter().zip(ks.iter()).enumerate() {
                    let c = p ^ k;
                    out.push(c);
                    next_fb[i] = c;
                }
                feedback = next_fb;
            }
            out
        }
    };

    let mut full = Vec::with_capacity(header.len() + encrypted_body.len());
    full.extend_from_slice(header);
    full.extend_from_slice(&encrypted_body);
    Ok(full)
}

/// Déballe les couches postérieures au déchiffrement (`codec::unwrap`, LZ4 Frame, ou raw Deflate éventuel).
fn unwrap_post_layers(plain: &[u8]) -> Result<(Vec<Layer>, bool, Vec<u8>)> {
    let (layers, inner) = codec::unwrap(plain)?;
    if !matches!(editor::parse(&inner), editor::Parsed::Binary) {
        return Ok((layers, false, inner));
    }
    // Tente LZ4 Frame (04 22 4D 18) utilisé par certains jeux Unity/Unreal/Xbox
    if inner.starts_with(&[0x04, 0x22, 0x4D, 0x18]) {
        if let Ok(lz4_out) = lz4_frame_decompress(&inner) {
            if !lz4_out.is_empty() && !matches!(editor::parse(&lz4_out), editor::Parsed::Binary) {
                return Ok((layers, false, lz4_out));
            }
        }
    }
    // Tente aussi raw Deflate (souvent utilisé dans certains wrappers Unity/Unreal)
    if let Ok(def) = read_limited_slice(DeflateDecoder::new(&inner[..])) {
        if !def.is_empty() && !matches!(editor::parse(&def), editor::Parsed::Binary) {
            return Ok((layers, true, def));
        }
    }
    Ok((layers, false, inner))
}

fn wrap_post_layers(layers: &[Layer], used_deflate: bool, inner: Vec<u8>) -> Result<Vec<u8>> {
    let mut cur = inner;
    if used_deflate {
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&cur)?;
        cur = enc.finish()?;
    }
    codec::wrap(layers, cur)
}

fn format_hex_preview(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(96)
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .chunks(16)
        .map(|line| line.join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

// ============================================================================
//  Chargement, Aperçu & Sauvegarde Aller-Retour
// ============================================================================

struct UnlockedFile {
    path: std::path::PathBuf,
    outer_layers: Vec<Layer>,
    outer_text: OuterTextKind,
    cipher_bytes: Vec<u8>,
    post_layers: Vec<Layer>,
    used_deflate: bool,
    inner: Vec<u8>,
}

fn read_save_raw(p: &std::path::Path) -> Result<Vec<u8>> {
    match std::fs::read(p) {
        Ok(b) => Ok(b),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && crate::wgs::is_wgs_path(p) => {
            msg("Ce fichier Xbox PC / Microsoft Store est chiffré ou verrouillé par Windows (EFS / GamingServices). Fermez le jeu ou vérifiez vos droits d'accès.")
        }
        Err(e) => Err(e.into()),
    }
}

fn unlock_file(path: &str, spec: &DecryptSpec) -> Result<UnlockedFile> {
    let p = editor::checked(path)?;
    let raw = read_save_raw(&p)?;
    let (outer_layers, after_codec) = codec::unwrap_transport(&raw)?;
    let (cipher_bytes, outer_text) = strip_outer_text(&after_codec, spec.unwrap_outer_text);
    let decrypted = decrypt_payload(&cipher_bytes, spec)?;
    let (post_layers, used_deflate, inner) = unwrap_post_layers(&decrypted)?;
    Ok(UnlockedFile {
        path: p,
        outer_layers,
        outer_text,
        cipher_bytes,
        post_layers,
        used_deflate,
        inner,
    })
}

pub fn decrypt_preview(path: &str, spec: &DecryptSpec) -> Result<DecryptedPreview> {
    let unlocked = unlock_file(path, spec)?;
    let mut all_layers: Vec<Layer> = unlocked.outer_layers.clone();
    all_layers.extend(unlocked.post_layers.iter().cloned());
    let doc = editor::document(&all_layers, &unlocked.inner);
    let detected_format = doc.format.clone();
    let hex_preview = format_hex_preview(&unlocked.inner);
    let text_preview = codec::text_of(&unlocked.inner).map(|s| s.chars().take(600).collect());
    let post_layers = unlocked.post_layers.iter().map(|l| l.label()).collect();
    Ok(DecryptedPreview {
        document: doc,
        detected_format,
        hex_preview,
        text_preview,
        post_layers,
    })
}

pub fn write_decrypted_save_file(
    path: &str,
    spec: &DecryptSpec,
    changes: &[FieldChange],
    dest: Option<&str>,
) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let u = unlock_file(path, spec)?;
    let new_inner = editor::apply_changes(&u.inner, changes)?;
    let rewrapped_post = wrap_post_layers(&u.post_layers, u.used_deflate, new_inner)?;
    let reencrypted = encrypt_payload(&rewrapped_post, &u.cipher_bytes, spec)?;
    let restored_text = restore_outer_text(reencrypted, u.outer_text);
    let final_bytes = codec::wrap(&u.outer_layers, restored_text)?;
    editor::commit(&u.path, dest, &final_bytes)
}

pub fn write_raw_decrypted_save_file(
    path: &str,
    spec: &DecryptSpec,
    content: &str,
    dest: Option<&str>,
) -> Result<()> {
    let u = unlock_file(path, spec)?;
    if let editor::Parsed::Json(_) = editor::parse(&u.inner) {
        let _: serde_json::Value = serde_json::from_str(content)
            .map_err(|e| AppError::Msg(format!("JSON invalide : {e}")))?;
    }
    let rewrapped_post = wrap_post_layers(&u.post_layers, u.used_deflate, content.as_bytes().to_vec())?;
    let reencrypted = encrypt_payload(&rewrapped_post, &u.cipher_bytes, spec)?;
    let restored_text = restore_outer_text(reencrypted, u.outer_text);
    let final_bytes = codec::wrap(&u.outer_layers, restored_text)?;
    editor::commit(&u.path, dest, &final_bytes)
}

// ============================================================================
//  Analyse d'entropie & Cryptanalyse automatique (Sans clé)
// ============================================================================

fn shannon_entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let len = data.len() as f64;
    let mut ent = 0.0;
    for &c in &counts {
        if c > 0 {
            let p = (c as f64) / len;
            ent -= p * p.log2();
        }
    }
    ent
}

fn is_parsed_structured(inner: &[u8]) -> Option<(&'static str, usize)> {
    let parsed = editor::parse(inner);
    match parsed {
        editor::Parsed::Binary => None,
        _ => {
            let doc = editor::document(&[], inner);
            // Évite les faux positifs INI/XML sur du bruit binaire ou des fragments JSON coupés contenant « : ».
            if doc.format == "ini" {
                if doc.fields.is_empty() || printable_ratio(inner) < 0.92 {
                    return None;
                }
                let Some(txt) = codec::text_of(inner) else {
                    return None;
                };
                let t = txt.trim_start();
                if t.starts_with('{') || t.contains("\":") || t.contains("\":{") || t.contains("\",") {
                    return None;
                }
                let has_section = txt.lines().any(|l| {
                    let lt = l.trim();
                    lt.starts_with('[') && lt.ends_with(']') && lt.len() >= 3
                });
                let valid_kv = doc
                    .fields
                    .iter()
                    .filter(|f| {
                        f.path.last().map_or(false, |k| {
                            !k.is_empty()
                                && k.len() <= 64
                                && k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b' '))
                        })
                    })
                    .count();
                if !txt.contains('=') || valid_kv == 0 || (!has_section && valid_kv < 2) {
                    return None;
                }
            } else if doc.format == "xml" {
                if doc.fields.is_empty() || printable_ratio(inner) < 0.88 {
                    return None;
                }
            }
            let fmt = match doc.format.as_str() {
                "json" => "json",
                "ini" => "ini",
                "xml" => "xml",
                "gvas" => "gvas",
                "nrbf" => "nrbf",
                "sol" => "sol",
                "renpy" => "renpy",
                "reg" => "reg",
                "dat1" => "dat1",
                "msgpack" => "msgpack",
                "bethesda" => "bethesda",
                "bnd4" => "bnd4",
                "nbt" => "nbt",
                "redengine" => "redengine",
                "esf" => "esf",
                "reengine" => "reengine",
                "northlight" => "northlight",
                "gtasa_de" => "gtasa_de",
                "sqlite" => "sqlite",
                "aot2" => "aot2",
                _ => "structured",
            };
            Some((fmt, doc.fields.len()))
        }
    }
}

fn check_candidate(
    bytes: &[u8],
    spec: DecryptSpec,
    id: &str,
    title: &str,
    detail: &str,
    confidence: u8,
) -> Option<AutoCandidate> {
    let (_, _, inner) = unwrap_post_layers(bytes).ok()?;
    let (fmt, count) = is_parsed_structured(&inner)?;
    Some(AutoCandidate {
        id: id.to_string(),
        title: title.to_string(),
        detail: detail.to_string(),
        detected_format: fmt.to_string(),
        field_count: count,
        confidence,
        spec,
    })
}

fn printable_ratio(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let sample = &data[..data.len().min(4096)];
    let ok = sample
        .iter()
        .filter(|&&b| b.is_ascii_graphic() || matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
        .count();
    (ok as f64) / (sample.len() as f64)
}

/// Analyse un fichier et tente automatiquement de casser les chiffrements simples
/// (en-têtes Unreal/Unity décalés, XOR 1 octet, XOR multi-octets via texte clair connu, ROT, mots de passe ES3 courants).
pub fn analyze_file(path: &str) -> Result<EncryptionAnalysis> {
    let p = editor::checked(path)?;
    let raw = read_save_raw(&p)?;
    let (_, after_codec) = codec::unwrap_transport(&raw)?;
    let (work, outer_kind) = strip_outer_text(&after_codec, true);

    let outer_encoding = match outer_kind {
        OuterTextKind::None => None,
        OuterTextKind::Base64 { .. } => Some("Base64".to_string()),
        OuterTextKind::Hex { .. } => Some("Hex".to_string()),
    };

    let entropy = shannon_entropy(&work);
    let aes_block_aligned = !work.is_empty() && work.len() % 16 == 0;
    let aes_minus_iv_aligned = work.len() >= 32 && (work.len() - 16) % 16 == 0;
    let print_ratio = printable_ratio(&work);
    let head_slice = &work[..work.len().min(64)];
    let head_hex = head_slice
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    let head_ascii: String = head_slice
        .iter()
        .map(|&b| if (32..=126).contains(&b) { b as char } else { '.' })
        .collect();

    let mut embedded_signatures = Vec::new();
    let mut candidates = Vec::new();

    // 1) Scan d'en-têtes imbriqués (offsets 1..=4096) : typique d'Unreal Engine / Unity / Koei custom headers
    let scan_limit = work.len().min(4096);
    let magics: &[(&[u8], &str)] = &[
        (b"GVAS", "GVAS (Unreal Engine)"),
        (b"PlZ", "PlZ (Unreal/Palworld Zlib)"),
        (b"PlM", "PlM (Unreal/Palworld Oodle)"),
        (b"\x1f\x8b\x08", "GZip"),
        (b"\x78\x9c", "Zlib"),
        (b"\x78\xda", "Zlib (Best)"),
        (b"\x78\x01", "Zlib (Fast)"),
        (b"\x78\x5e", "Zlib (Lvl 4)"),
        (b"\x00\x01\x00\x00\x00\xFF\xFF\xFF\xFF", ".NET BinaryFormatter (NRBF)"),
        (b"PK\x03\x04", "ZIP / Ren'Py"),
        (b"SQLite format 3\0", "SQLite"),
    ];

    for (pat, label) in magics {
        if let Some(pos) = work[..scan_limit].windows(pat.len()).position(|w| w == *pat) {
            if pos > 0 {
                let adj = if *label == "PlZ (Unreal/Palworld Zlib)" || *label == "PlM (Unreal/Palworld Oodle)" {
                    pos.saturating_sub(8)
                } else {
                    pos
                };
                embedded_signatures.push(format!("{label} @ +0x{adj:X}"));
                if adj > 0 && adj < work.len() {
                    let spec = DecryptSpec {
                        algorithm: CipherAlgorithm::HeaderOnly,
                        key: String::new(),
                        key_encoding: KeyEncoding::Utf8,
                        padding: PaddingMode::Pkcs7,
                        iv_mode: IvMode::Prepended,
                        iv_hex: String::new(),
                        header_skip: adj,
                        shift: 0,
                        unwrap_outer_text: true,
                    };
                    if let Some(c) = check_candidate(
                        &work[adj..],
                        spec,
                        &format!("header-{adj}"),
                        &format!("En-tête personnalisé (+0x{adj:X}) → {label}"),
                        &format!("{adj} octets d'en-tête ignorés puis préservés à l'enregistrement."),
                        96,
                    ) {
                        candidates.push(c);
                    }
                }
            }
        }
    }

    // 1b) Test raw Deflate aux offsets d'en-tête usuels (4, 8, 12, 16, 20, 24, 32)
    if candidates.is_empty() {
        for skip in [4usize, 8, 12, 16, 20, 24, 32] {
            if skip >= work.len() {
                break;
            }
            if let Ok(def) = read_limited_slice(DeflateDecoder::new(&work[skip..])) {
                if !def.is_empty() && is_parsed_structured(&def).is_some() {
                    let spec = DecryptSpec {
                        algorithm: CipherAlgorithm::HeaderOnly,
                        key: String::new(),
                        key_encoding: KeyEncoding::Utf8,
                        padding: PaddingMode::Pkcs7,
                        iv_mode: IvMode::Prepended,
                        iv_hex: String::new(),
                        header_skip: skip,
                        shift: 0,
                        unwrap_outer_text: true,
                    };
                    if let Some(c) = check_candidate(
                        &work[skip..],
                        spec,
                        &format!("deflate-hdr-{skip}"),
                        &format!("En-tête +{skip}o + Deflate brut"),
                        &format!("{skip} octets d'en-tête ignorés avant flux Deflate."),
                        94,
                    ) {
                        candidates.push(c);
                        break;
                    }
                }
            }
        }
    }

    // 2) Bitwise NOT (^ 0xFF) & ByteShift (1..=255)
    if candidates.is_empty() && !work.is_empty() {
        let not_bytes: Vec<u8> = work.iter().map(|b| !b).collect();
        let spec = DecryptSpec {
            algorithm: CipherAlgorithm::BitNot,
            key: String::new(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: true,
        };
        if let Some(c) = check_candidate(&not_bytes, spec, "bitnot", "Inversion binaire (NOT 0xFF)", "Tous les octets inversés.", 92) {
            candidates.push(c);
        }
    }

    if candidates.is_empty() && !work.is_empty() {
        for s in 1u8..=255 {
            let head: Vec<u8> = work.iter().take(24).map(|b| b.wrapping_sub(s)).collect();
            let plausible = head.starts_with(b"GVAS")
                || head.starts_with(b"\x1f\x8b\x08")
                || (head.len() >= 2 && head[0] == 0x78 && matches!(head[1], 0x9c | 0xda | 0x01))
                || head.starts_with(b"{\"")
                || head.starts_with(b"[{")
                || head.starts_with(b"Windows Registry");
            if !plausible {
                continue;
            }
            let full: Vec<u8> = work.iter().map(|b| b.wrapping_sub(s)).collect();
            let spec = DecryptSpec {
                algorithm: CipherAlgorithm::ByteShift,
                key: String::new(),
                key_encoding: KeyEncoding::Utf8,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip: 0,
                shift: s,
                unwrap_outer_text: true,
            };
            if let Some(c) = check_candidate(
                &full,
                spec,
                &format!("shift-{s}"),
                &format!("Décalage d'octets (-{s})"),
                &format!("Chaque octet décalé de {s}."),
                93,
            ) {
                candidates.push(c);
                break;
            }
        }
    }

    // 3) Cassage XOR 1 octet (à offset 0 et après en-têtes 4/8/12/16 octets)
    if !work.is_empty() {
        'xor1_outer: for skip in [0usize, 4, 8, 12, 16] {
            if skip >= work.len() {
                break;
            }
            let slice = &work[skip..];
            for k in 1u8..=255 {
                let head: Vec<u8> = slice.iter().take(24).map(|b| b ^ k).collect();
                let plausible = head.starts_with(b"GVAS")
                    || head.starts_with(b"\x1f\x8b\x08")
                    || (head.len() >= 2 && head[0] == 0x78 && matches!(head[1], 0x9c | 0xda | 0x01))
                    || (head.len() >= 9 && head.starts_with(&[0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF]))
                    || head.starts_with(b"{\"")
                    || head.starts_with(b"{\r")
                    || head.starts_with(b"{\n")
                    || head.starts_with(b"[{")
                    || head.starts_with(b"PK\x03\x04")
                    || head.starts_with(b"Windows Registry");
                if !plausible {
                    continue;
                }
                let full: Vec<u8> = slice.iter().map(|b| b ^ k).collect();
                let spec = DecryptSpec {
                    algorithm: CipherAlgorithm::Xor,
                    key: format!("{k:02X}"),
                    key_encoding: KeyEncoding::Hex,
                    padding: PaddingMode::Pkcs7,
                    iv_mode: IvMode::Prepended,
                    iv_hex: String::new(),
                    header_skip: skip,
                    shift: 0,
                    unwrap_outer_text: true,
                };
                let title = if skip == 0 {
                    format!("XOR 1 octet (0x{k:02X})")
                } else {
                    format!("En-tête +{skip}o + XOR (0x{k:02X})")
                };
                if let Some(c) = check_candidate(
                    &full,
                    spec,
                    &format!("xor1-{skip}-{k:02x}"),
                    &title,
                    &format!("Clé XOR 0x{k:02X} trouvée par signature magique."),
                    98,
                ) {
                    candidates.push(c);
                    break 'xor1_outer;
                }
            }
        }
    }

    // 4) Cassage XOR multi-octets par texte clair connu (crib dragging sur GVAS / NRBF / JSON / Windows Registry)
    if candidates.is_empty() && work.len() >= 16 {
        let cribs: &[(&[u8], &str)] = &[
            (b"GVAS\x02\x00\x00\x00", "GVAS UE4"),
            (b"GVAS\x03\x00\x00\x00", "GVAS UE5"),
            (b"\x00\x01\x00\x00\x00\xFF\xFF\xFF\xFF\x01\x00\x00\x00\x00\x00\x00\x00", "Unity NRBF"),
            (b"Windows Registry Editor Version 5.00", "Registry"),
        ];
        'crib_loop: for &(crib, label) in cribs {
            if work.len() < crib.len() {
                continue;
            }
            let raw_key: Vec<u8> = work.iter().zip(crib.iter()).map(|(a, b)| a ^ b).collect();
            for key_len in 2..=raw_key.len().min(24) {
                let candidate_key = &raw_key[..key_len];
                if !raw_key.iter().enumerate().all(|(i, &b)| b == candidate_key[i % key_len]) {
                    continue;
                }
                let full: Vec<u8> = work.iter().enumerate().map(|(i, &b)| b ^ candidate_key[i % key_len]).collect();
                let key_hex = encode_hex(candidate_key);
                let ascii_hint = std::str::from_utf8(candidate_key)
                    .ok()
                    .filter(|s| s.chars().all(|c| c.is_ascii_graphic() || c == ' '))
                    .map(|s| format!(" (« {s} »)"))
                    .unwrap_or_default();
                let spec = DecryptSpec {
                    algorithm: CipherAlgorithm::Xor,
                    key: key_hex.clone(),
                    key_encoding: KeyEncoding::Hex,
                    padding: PaddingMode::Pkcs7,
                    iv_mode: IvMode::Prepended,
                    iv_hex: String::new(),
                    header_skip: 0,
                    shift: 0,
                    unwrap_outer_text: true,
                };
                if let Some(c) = check_candidate(
                    &full,
                    spec,
                    &format!("xor-crib-{key_len}"),
                    &format!("XOR {key_len} octets{ascii_hint} → {label}"),
                    &format!("Clé multi-octets (0x{key_hex}) déduite automatiquement par cryptanalyse."),
                    95,
                ) {
                    candidates.push(c);
                    break 'crib_loop;
                }
            }
        }
    }

    // 5) Base communautaire offline de mots de passe / clés par défaut Unity ES3, Unreal & Indés
    if candidates.is_empty() && aes_minus_iv_aligned {
        const COMMON_ES3_KEYS: &[&str] = &[
            "password",
            "1234",
            "123456",
            "secret",
            "key",
            "SaveGame",
            "EasySave",
            "EasySave3",
            "es3",
            "save",
            "default",
            "Palworld",
            "VampireSurvivors",
            "Brotato",
            "HollowKnight",
            "SlimeRancher",
            "Subnautica",
            "Hades",
            "Terraria",
            "UnitySave",
            "SaveFile",
            "GameSave",
            "t3st",
            "0000000000000000",
        ];
        for &pw in COMMON_ES3_KEYS {
            let spec = DecryptSpec {
                algorithm: CipherAlgorithm::UnityEs3,
                key: pw.to_string(),
                key_encoding: KeyEncoding::Utf8,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip: 0,
                shift: 0,
                unwrap_outer_text: true,
            };
            if let Ok(plain) = decrypt_payload(&work, &spec) {
                if let Some(c) = check_candidate(
                    &plain,
                    spec,
                    &format!("es3-{pw}"),
                    &format!("Unity Easy Save 3 (mot de passe : « {pw} »)"),
                    "Sauvegarde AES-128-CBC + PBKDF2-SHA1 déchiffrée automatiquement.",
                    99,
                ) {
                    candidates.push(c);
                    break;
                }
            }
        }
    }

    Ok(EncryptionAnalysis {
        file_size: work.len(),
        entropy,
        aes_block_aligned,
        aes_minus_iv_aligned,
        printable_ratio: print_ratio,
        outer_encoding,
        head_hex,
        head_ascii,
        embedded_signatures,
        candidates,
    })
}

/// Attaque par texte clair connu (crib) : le joueur indique un mot présent dans la sauvegarde
/// (nom du personnage, `"player"`, `"gold"`, `"GVAS"`) et on cherche une clé XOR répétitive de 1 à 24 octets.
pub fn crack_xor_with_crib(path: &str, crib: &str, header_skip: usize) -> Result<Vec<AutoCandidate>> {
    let crib_bytes = crib.as_bytes();
    if crib_bytes.len() < 4 {
        return msg("Entrez au moins 4 caractères de texte connu pour déduire la clé XOR.");
    }
    let p = editor::checked(path)?;
    let raw = read_save_raw(&p)?;
    let (_, after_codec) = codec::unwrap_transport(&raw)?;
    let (work, _) = strip_outer_text(&after_codec, true);
    if header_skip >= work.len() {
        return msg("Le décalage d'en-tête dépasse la taille du fichier.");
    }
    let slice = &work[header_skip..];
    if slice.len() < crib_bytes.len() {
        return Ok(vec![]);
    }

    let mut found = Vec::new();
    let max_offset = slice.len().saturating_sub(crib_bytes.len()).min(2048);
    'search: for pos in 0..=max_offset {
        let local_key: Vec<u8> = slice[pos..pos + crib_bytes.len()]
            .iter()
            .zip(crib_bytes.iter())
            .map(|(a, b)| a ^ b)
            .collect();

        for key_len in 1..=local_key.len().min(24) {
            // Reconstruit la clé alignée à l'indice 0 du flux
            let mut key = vec![0u8; key_len];
            let mut valid = true;
            for (i, &kb) in local_key.iter().enumerate() {
                let slot = (pos + i) % key_len;
                if i >= key_len && key[slot] != kb {
                    valid = false;
                    break;
                }
                key[slot] = kb;
            }
            if !valid || key.iter().all(|&b| b == 0) {
                continue;
            }
            let dec: Vec<u8> = slice.iter().enumerate().map(|(i, &b)| b ^ key[i % key_len]).collect();
            let key_hex = encode_hex(&key);
            let spec = DecryptSpec {
                algorithm: CipherAlgorithm::Xor,
                key: key_hex.clone(),
                key_encoding: KeyEncoding::Hex,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip,
                shift: 0,
                unwrap_outer_text: true,
            };
            if let Some(c) = check_candidate(
                &dec,
                spec,
                &format!("crib-{key_hex}"),
                &format!("XOR {key_len}o via « {crib} » (0x{key_hex})"),
                &format!("Clé retrouvée à l'offset 0x{pos:X}."),
                97,
            ) {
                found.push(c);
                break 'search;
            }
        }
    }
    Ok(found)
}

fn score_candidate(base_confidence: u8, format: &str, field_count: usize, bonus: u8) -> u8 {
    let fmt_bonus: u8 = match format {
        "gvas" | "nrbf" | "renpy" | "sqlite" => 8,
        "json" | "ini" | "reg" | "xml" => 6,
        "sol" => 4,
        _ => 0,
    };
    let field_bonus: u8 = (field_count.min(40) / 5) as u8;
    base_confidence
        .saturating_add(fmt_bonus)
        .saturating_add(field_bonus)
        .saturating_add(bonus)
        .min(100)
}

fn score_and_push(
    out: &mut Vec<AutoCandidate>,
    seen_hashes: &mut Vec<[u8; 32]>,
    plain: &[u8],
    spec: DecryptSpec,
    id: &str,
    title: &str,
    detail: &str,
    base_conf: u8,
) {
    let Ok((post_layers, _, inner)) = unwrap_post_layers(plain) else {
        return;
    };
    let Some((fmt, count)) = is_parsed_structured(&inner) else {
        return;
    };
    if count == 0 && fmt == "structured" {
        return;
    }
    let digest = sha256(&inner);
    if seen_hashes.contains(&digest) {
        return;
    }
    seen_hashes.push(digest);
    let layer_bonus = if post_layers.is_empty() { 0 } else { 3 };
    let confidence = score_candidate(base_conf, fmt, count, layer_bonus);
    out.push(AutoCandidate {
        id: id.to_string(),
        title: title.to_string(),
        detail: detail.to_string(),
        detected_format: fmt.to_string(),
        field_count: count,
        confidence,
        spec,
    });
}

/// Lance l'ensemble des méthodes de déchiffrement (en-têtes, XOR/Rolling XOR/ROT/NOT, crib multi-octets,
/// Unreal AES-ECB/CBC/CTR/Header, Unity ES3 PBKDF2, Godot AES-CFB, Blowfish, ChaCha20, XTEA, DES/3DES, RC4)
/// avec la clé éventuelle de l'utilisateur et les clés par défaut connues, puis classe les meilleurs résultats.
pub fn auto_decrypt_all(path: &str, custom_key: Option<&str>) -> Result<Vec<AutoCandidate>> {
    let p = editor::checked(path)?;
    let raw = read_save_raw(&p)?;
    let (_, after_codec) = codec::unwrap_transport(&raw)?;
    let (work, _) = strip_outer_text(&after_codec, true);
    if work.is_empty() {
        return Ok(vec![]);
    }

    let mut out: Vec<AutoCandidate> = Vec::new();
    let mut seen_hashes: Vec<[u8; 32]> = Vec::new();

    // 0) Déjà structuré après simple déballage codec/texte ?
    if outer_already_structured(&work) {
        let spec = DecryptSpec {
            algorithm: CipherAlgorithm::HeaderOnly,
            key: String::new(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: true,
        };
        score_and_push(
            &mut out,
            &mut seen_hashes,
            &work,
            spec,
            "direct-unwrap",
            "Déballage direct (Base64 / Zlib / Zstd / GVAS)",
            "Lisible sans clé après retrait de la couche externe.",
            92,
        );
    }

    // 0b) Clés statiques célèbres (Terraria .plr AES-128-CBC)
    if let Some(plr_plain) = decrypt_terraria_plr(&work) {
        let hex_key = "6800330079005F006700550079005A00";
        let spec = DecryptSpec {
            algorithm: CipherAlgorithm::AesCbc,
            key: hex_key.into(),
            key_encoding: KeyEncoding::Hex,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Hex,
            iv_hex: hex_key.into(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: true,
        };
        score_and_push(
            &mut out,
            &mut seen_hashes,
            &plr_plain,
            spec,
            "terraria-plr",
            "Terraria Player (.plr) — AES-128-CBC",
            "En-tête Re-Logic détecté avec la clé connue h3y_gUyZ.",
            95,
        );
    }

    // 1) En-têtes personnalisés jusqu'à 256 Ko (GVAS / PlZ / PlM / Zstd / LZ4 / Zlib / Gzip / NRBF / ZIP / SQLite / JSON / XML) + compression après en-tête
    let scan_limit = work.len().min(262_144);
    let magics: &[(&[u8], &str)] = &[
        (b"GVAS", "GVAS (Unreal Engine)"),
        (b"1TAD", "Insomniac DAT1 (Spider-Man)"),
        (b"BND4", "BND4 (FromSoftware)"),
        (b"FO4_SAVEGAME", "Creation Engine (Fallout 4)"),
        (b"FO3SAVEGAME", "Gamebryo (Fallout 3 / NV)"),
        (b"TESV_SAVEGAME", "Creation Engine (Skyrim)"),
        (b"SNFHFZLC", "REDengine (The Witcher 3)"),
        (b"CSAV", "REDengine (Cyberpunk 2077)"),
        (b"DSSS", "Capcom RE Engine"),
        (b"CFSE", "Total War ESF"),
        (b"PlZ", "PlZ (Unreal Zlib)"),
        (b"PlM", "PlM (Unreal Oodle)"),
        (b"\x28\xB5\x2F\xFD", "Zstd"),
        (b"\x04\x22\x4D\x18", "LZ4 Frame"),
        (b"\x1f\x8b\x08", "GZip"),
        (b"\x78\x9c", "Zlib"),
        (b"\x78\xda", "Zlib Best"),
        (b"\x78\x01", "Zlib Fast"),
        (b"\x78\x5e", "Zlib Lvl4"),
        (b"\x00\x01\x00\x00\x00\xFF\xFF\xFF\xFF", ".NET NRBF"),
        (b"PK\x03\x04", "ZIP / Ren'Py"),
        (b"SQLite format 3\0", "SQLite"),
        (b"<?xml", "XML"),
        (b"{\"", "JSON"),
        (b"[{\"", "JSON Array"),
    ];
    for (pat, label) in magics {
        let mut search_from = 0usize;
        for _ in 0..4 {
            let Some(rel) = work[search_from..scan_limit].windows(pat.len()).position(|w| w == *pat) else {
                break;
            };
            let pos = search_from + rel;
            search_from = pos + 1;
            let adj = if label.contains("PlZ") || label.contains("PlM") {
                pos.saturating_sub(8)
            } else {
                pos
            };
            if adj > 0 && adj < work.len() {
                let spec = DecryptSpec {
                    algorithm: CipherAlgorithm::HeaderOnly,
                    key: String::new(),
                    key_encoding: KeyEncoding::Utf8,
                    padding: PaddingMode::Pkcs7,
                    iv_mode: IvMode::Prepended,
                    iv_hex: String::new(),
                    header_skip: adj,
                    shift: 0,
                    unwrap_outer_text: true,
                };
                let before_len = out.len();
                score_and_push(
                    &mut out,
                    &mut seen_hashes,
                    &work[adj..],
                    spec,
                    &format!("all-hdr-{adj}"),
                    &format!("Header +{adj}B → {label}"),
                    &format!("{adj} octets d'en-tête ignorés avant signature {label}."),
                    if *label == "JSON" || *label == "JSON Array" { 90 } else { 88 },
                );
                if out.len() > before_len {
                    break;
                }
            }
        }
    }
    for skip in [1usize, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16, 20, 24, 28, 32, 36, 40, 48, 64, 128] {
        if skip >= work.len() {
            break;
        }
        if let Ok(def) = read_limited_slice(DeflateDecoder::new(&work[skip..])) {
            if !def.is_empty() && is_parsed_structured(&def).is_some() {
                let spec = DecryptSpec {
                    algorithm: CipherAlgorithm::HeaderOnly,
                    key: String::new(),
                    key_encoding: KeyEncoding::Utf8,
                    padding: PaddingMode::Pkcs7,
                    iv_mode: IvMode::Prepended,
                    iv_hex: String::new(),
                    header_skip: skip,
                    shift: 0,
                    unwrap_outer_text: true,
                };
                score_and_push(
                    &mut out,
                    &mut seen_hashes,
                    &work[skip..],
                    spec,
                    &format!("all-deflate-{skip}"),
                    &format!("Header +{skip}B + Deflate"),
                    "Flux Deflate brut détecté après en-tête.",
                    87,
                );
            }
        }
    }

    // 2) Bitwise NOT, RotateBits (1..=7), ByteSwap (16/32), ByteShift, XOR 1 octet & RollingXOR
    let not_bytes: Vec<u8> = work.iter().map(|b| !b).collect();
    score_and_push(
        &mut out,
        &mut seen_hashes,
        &not_bytes,
        DecryptSpec {
            algorithm: CipherAlgorithm::BitNot,
            key: String::new(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: true,
        },
        "all-bitnot",
        "Bitwise NOT (0xFF)",
        "Inversion de tous les bits.",
        85,
    );

    for r in 1u8..=7 {
        let head: Vec<u8> = work.iter().take(24).map(|b| b.rotate_right(r as u32)).collect();
        if looks_like_save_head(&head) {
            let full: Vec<u8> = work.iter().map(|b| b.rotate_right(r as u32)).collect();
            let spec = DecryptSpec {
                algorithm: CipherAlgorithm::RotateBits,
                key: String::new(),
                key_encoding: KeyEncoding::Utf8,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip: 0,
                shift: r,
                unwrap_outer_text: true,
            };
            score_and_push(
                &mut out,
                &mut seen_hashes,
                &full,
                spec,
                &format!("all-ror-{r}"),
                &format!("Rotation binaire (ROR {r} bits)"),
                "Décalage circulaire des bits sur chaque octet.",
                87,
            );
        }
    }

    for width in [2u8, 4u8] {
        let mut head: Vec<u8> = work.iter().take(24).copied().collect();
        for ch in head.chunks_exact_mut(width as usize) {
            ch.reverse();
        }
        if looks_like_save_head(&head) {
            let mut full = work.clone();
            for ch in full.chunks_exact_mut(width as usize) {
                ch.reverse();
            }
            let spec = DecryptSpec {
                algorithm: CipherAlgorithm::ByteSwap,
                key: String::new(),
                key_encoding: KeyEncoding::Utf8,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip: 0,
                shift: width,
                unwrap_outer_text: true,
            };
            score_and_push(
                &mut out,
                &mut seen_hashes,
                &full,
                spec,
                &format!("all-bswap-{width}"),
                &format!("Inversion d'octets ({}-bit swap)", width * 8),
                "Ordre des octets inversé par mots.",
                86,
            );
        }
    }

    for s in 1u8..=255 {
        let head: Vec<u8> = work.iter().take(24).map(|b| b.wrapping_sub(s)).collect();
        if looks_like_save_head(&head) {
            let full: Vec<u8> = work.iter().map(|b| b.wrapping_sub(s)).collect();
            let spec = DecryptSpec {
                algorithm: CipherAlgorithm::ByteShift,
                key: String::new(),
                key_encoding: KeyEncoding::Utf8,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip: 0,
                shift: s,
                unwrap_outer_text: true,
            };
            score_and_push(
                &mut out,
                &mut seen_hashes,
                &full,
                spec,
                &format!("all-shift-{s}"),
                &format!("Byte Shift (-{s})"),
                "Décalage constant des octets.",
                86,
            );
        }
    }

    for skip in [0usize, 4, 8, 12, 16, 20, 24, 32] {
        if skip >= work.len() {
            break;
        }
        let slice = &work[skip..];
        for k in 1u8..=255 {
            let head: Vec<u8> = slice.iter().take(24).map(|b| b ^ k).collect();
            if looks_like_save_head(&head) {
                let full: Vec<u8> = slice.iter().map(|b| b ^ k).collect();
                let spec = DecryptSpec {
                    algorithm: CipherAlgorithm::Xor,
                    key: format!("{k:02X}"),
                    key_encoding: KeyEncoding::Hex,
                    padding: PaddingMode::Pkcs7,
                    iv_mode: IvMode::Prepended,
                    iv_hex: String::new(),
                    header_skip: skip,
                    shift: 0,
                    unwrap_outer_text: true,
                };
                score_and_push(
                    &mut out,
                    &mut seen_hashes,
                    &full,
                    spec,
                    &format!("all-xor1-{skip}-{k:02x}"),
                    &format!("XOR 0x{k:02X} (+{skip}B)"),
                    "Clé XOR 1 octet trouvée par signature.",
                    88,
                );
            }
            if skip <= 16 {
                let rhead: Vec<u8> = slice
                    .iter()
                    .take(24)
                    .enumerate()
                    .map(|(i, &b)| b ^ k.wrapping_add(i as u8))
                    .collect();
                if looks_like_save_head(&rhead) {
                    let full: Vec<u8> = slice
                        .iter()
                        .enumerate()
                        .map(|(i, &b)| b ^ k.wrapping_add((i & 0xFF) as u8))
                        .collect();
                    let spec = DecryptSpec {
                        algorithm: CipherAlgorithm::RollingXor,
                        key: format!("{k:02X}"),
                        key_encoding: KeyEncoding::Hex,
                        padding: PaddingMode::Pkcs7,
                        iv_mode: IvMode::Prepended,
                        iv_hex: String::new(),
                        header_skip: skip,
                        shift: 0,
                        unwrap_outer_text: true,
                    };
                    score_and_push(
                        &mut out,
                        &mut seen_hashes,
                        &full,
                        spec,
                        &format!("all-rxor-{skip}-{k:02x}"),
                        &format!("Rolling XOR 0x{k:02X} (+{skip}B)"),
                        "Clé XOR roulante trouvée automatiquement.",
                        88,
                    );
                }
            }
        }
    }

    // 3) Crib multi-octets XOR + Solveur statistique sans crib (Kasiski / IoC, clés 2..=32 octets)
    let cribs: &[(&[u8], &str)] = &[
        (b"GVAS\x02\x00\x00\x00", "GVAS UE4"),
        (b"GVAS\x03\x00\x00\x00", "GVAS UE5"),
        (b"\x00\x01\x00\x00\x00\xFF\xFF\xFF\xFF", "Unity NRBF"),
        (b"Windows Registry Editor", "Registry"),
        (b"<?xml version=", "XML"),
        (b"CFSE\x00\x00\x00\x00", "Total War ESF"),
    ];
    for skip in [0usize, 4, 8, 12, 16] {
        if skip + 16 > work.len() {
            continue;
        }
        let slice = &work[skip..];
        for &(crib, label) in cribs {
            if slice.len() < crib.len() {
                continue;
            }
            let raw_key: Vec<u8> = slice.iter().zip(crib.iter()).map(|(a, b)| a ^ b).collect();
            for key_len in 2..=raw_key.len().min(24) {
                let cand = &raw_key[..key_len];
                if raw_key.iter().enumerate().all(|(i, &b)| b == cand[i % key_len]) {
                    let full: Vec<u8> = slice.iter().enumerate().map(|(i, &b)| b ^ cand[i % key_len]).collect();
                    let key_hex = encode_hex(cand);
                    let spec = DecryptSpec {
                        algorithm: CipherAlgorithm::Xor,
                        key: key_hex.clone(),
                        key_encoding: KeyEncoding::Hex,
                        padding: PaddingMode::Pkcs7,
                        iv_mode: IvMode::Prepended,
                        iv_hex: String::new(),
                        header_skip: skip,
                        shift: 0,
                        unwrap_outer_text: true,
                    };
                    score_and_push(
                        &mut out,
                        &mut seen_hashes,
                        &full,
                        spec,
                        &format!("all-mrxor-{skip}-{key_len}"),
                        &format!("XOR {key_len}B (+{skip}B) → {label}"),
                        &format!("Clé multi-octets 0x{key_hex} déduite par texte clair."),
                        90,
                    );
                }
            }
        }
        for (stat_key, plain) in crack_statistical_repeating_xor(slice) {
            let key_hex = encode_hex(&stat_key);
            let ascii_hint = std::str::from_utf8(&stat_key)
                .ok()
                .filter(|s| s.chars().all(|c| c.is_ascii_graphic() || c == ' '))
                .map(|s| format!(" (« {s} »)"))
                .unwrap_or_default();
            let spec = DecryptSpec {
                algorithm: CipherAlgorithm::Xor,
                key: key_hex.clone(),
                key_encoding: KeyEncoding::Hex,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip: skip,
                shift: 0,
                unwrap_outer_text: true,
            };
            score_and_push(
                &mut out,
                &mut seen_hashes,
                &plain,
                spec,
                &format!("all-statxor-{skip}-{}", stat_key.len()),
                &format!("XOR {}B{ascii_hint} (+{skip}B)", stat_key.len()),
                &format!("Clé multi-octets 0x{key_hex} cassée statistiquement sans mot-clé."),
                91,
            );
        }
    }

    // 4) Test exhaustif des chiffrements symétriques (clé utilisateur + clés extraites du chemin + clés connues)
    let mut test_keys: Vec<String> = Vec::new();
    if let Some(ck) = custom_key.map(str::trim).filter(|s| !s.is_empty()) {
        test_keys.push(ck.to_string());
    }
    for pk in extract_path_keys(&p) {
        if !test_keys.iter().any(|x| x == &pk) {
            test_keys.push(pk);
        }
    }
    for k in [
        "password", "1234", "123456", "12345678", "secret", "key", "SaveGame", "EasySave", "EasySave3",
        "es3", "save", "default", "Palworld", "VampireSurvivors", "Brotato", "HollowKnight",
        "SlimeRancher", "Subnautica", "Hades", "Terraria", "UnitySave", "SaveFile", "GameSave",
        "UnrealEngine", "0000000000000000", "0123456789ABCDEF0123456789ABCDEF",
        "1685FFA38D010F0DFE661CF9B5572C500D802648DB37B9ED0F48C57342C022F5",
        "UKu52ePUBwetZ9wNX88o54dnfKRu0T1l",
        "TU8xN2VTVjB3eU5YODhvNTRkbmZLUHUwVDFs",
    ] {
        if !test_keys.iter().any(|x| x == k) {
            test_keys.push(k.to_string());
        }
    }

    for (ki, key_str) in test_keys.iter().enumerate() {
        let is_user_key = custom_key.map(str::trim) == Some(key_str.as_str());
        let skip_list: &[usize] = if is_user_key { &[0, 4, 8, 12, 16] } else { &[0, 4, 8, 16] };
        let is_hex = key_str.len() >= 16
            && key_str.len() % 2 == 0
            && key_str.bytes().all(|b| b.is_ascii_hexdigit())
            && (is_user_key || key_str.len() == 64);

        let mut key_encs = vec![KeyEncoding::Utf8, KeyEncoding::Sha256, KeyEncoding::Md5];
        if is_hex {
            key_encs.insert(0, KeyEncoding::Hex);
        }

        // Clé ES3 uniquement sur Utf8 si aligné (IV 16B + multiples de 16B)
        for &skip in skip_list {
            if skip >= work.len() {
                continue;
            }
            let slice = &work[skip..];
            if slice.len() >= 32 && (slice.len() - 16) % 16 == 0 {
                let spec = DecryptSpec {
                    algorithm: CipherAlgorithm::UnityEs3,
                    key: key_str.clone(),
                    key_encoding: KeyEncoding::Utf8,
                    padding: PaddingMode::Pkcs7,
                    iv_mode: IvMode::Prepended,
                    iv_hex: String::new(),
                    header_skip: skip,
                    shift: 0,
                    unwrap_outer_text: true,
                };
                if let Ok(plain) = decrypt_payload(&work, &spec) {
                    score_and_push(
                        &mut out,
                        &mut seen_hashes,
                        &plain,
                        spec,
                        &format!("all-es3-{ki}-{skip}"),
                        &format!("Unity ES3 (« {key_str} », +{skip}B)"),
                        "AES-128-CBC + PBKDF2-HMAC-SHA1 déchiffré.",
                        91,
                    );
                }
            }

            // Autres chiffrements pour chaque encodage de clé plausible
            for kenc in &key_encs {
                let mut candidates_spec: Vec<(CipherAlgorithm, IvMode, PaddingMode, &'static str)> = Vec::new();
                if slice.len() % 16 == 0 {
                    candidates_spec.push((CipherAlgorithm::AesEcb, IvMode::Zero, PaddingMode::Pkcs7, "AES-ECB"));
                    candidates_spec.push((CipherAlgorithm::AesEcb, IvMode::Zero, PaddingMode::None, "AES-ECB (Raw)"));
                    candidates_spec.push((CipherAlgorithm::AesCbc, IvMode::Zero, PaddingMode::Pkcs7, "AES-CBC (Zero IV)"));
                }
                if slice.len() >= 32 && (slice.len() - 16) % 16 == 0 {
                    candidates_spec.push((CipherAlgorithm::AesCbc, IvMode::Prepended, PaddingMode::Pkcs7, "AES-CBC"));
                }
                if slice.len() >= 16 {
                    candidates_spec.push((CipherAlgorithm::AesCfb, IvMode::Prepended, PaddingMode::None, "AES-CFB (Godot)"));
                    candidates_spec.push((CipherAlgorithm::AesCtr, IvMode::Prepended, PaddingMode::None, "AES-CTR"));
                }
                if is_user_key {
                    candidates_spec.push((CipherAlgorithm::Rc4, IvMode::Zero, PaddingMode::None, "RC4"));
                    candidates_spec.push((CipherAlgorithm::ChaCha20, IvMode::Prepended, PaddingMode::None, "ChaCha20"));
                    if slice.len() % 8 == 0 {
                        candidates_spec.push((CipherAlgorithm::BlowfishEcb, IvMode::Zero, PaddingMode::Pkcs7, "Blowfish-ECB"));
                        candidates_spec.push((CipherAlgorithm::BlowfishCbc, IvMode::Zero, PaddingMode::Pkcs7, "Blowfish-CBC (Zero IV)"));
                        candidates_spec.push((CipherAlgorithm::BlowfishCbc, IvMode::Prepended, PaddingMode::Pkcs7, "Blowfish-CBC"));
                        candidates_spec.push((CipherAlgorithm::XteaCbc, IvMode::Prepended, PaddingMode::Pkcs7, "XTEA-CBC"));
                        candidates_spec.push((CipherAlgorithm::TripleDesCbc, IvMode::Prepended, PaddingMode::Pkcs7, "3DES-CBC"));
                        candidates_spec.push((CipherAlgorithm::DesCbc, IvMode::Prepended, PaddingMode::Pkcs7, "DES-CBC"));
                    }
                }

                for (alg, iv_mode, padding, alg_name) in candidates_spec {
                    let spec = DecryptSpec {
                        algorithm: alg,
                        key: key_str.clone(),
                        key_encoding: kenc.clone(),
                        padding,
                        iv_mode,
                        iv_hex: String::new(),
                        header_skip: skip,
                        shift: 0,
                        unwrap_outer_text: true,
                    };
                    if let Ok(plain) = decrypt_payload(&work, &spec) {
                        score_and_push(
                            &mut out,
                            &mut seen_hashes,
                            &plain,
                            spec,
                            &format!("all-sym-{ki}-{skip}-{alg_name}"),
                            &format!("{alg_name} (« {key_str} », +{skip}B)"),
                            "Déchiffrement symétrique validé.",
                            if is_user_key { 92 } else { 90 },
                        );
                    }
                }
            }
        }
    }

    out.sort_by(|a, b| {
        b.confidence
            .cmp(&a.confidence)
            .then_with(|| b.field_count.cmp(&a.field_count))
    });
    out.truncate(12);
    Ok(out)
}



fn looks_like_save_head(head: &[u8]) -> bool {
    head.starts_with(b"GVAS")
        || head.starts_with(b"\x28\xB5\x2F\xFD")
        || head.starts_with(b"\x04\x22\x4D\x18")
        || head.starts_with(b"\x1f\x8b\x08")
        || (head.len() >= 2 && head[0] == 0x78 && matches!(head[1], 0x9c | 0xda | 0x01 | 0x5e))
        || (head.len() >= 9 && head.starts_with(&[0x00, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF]))
        || head.starts_with(b"{\"")
        || head.starts_with(b"{\r")
        || head.starts_with(b"{\n")
        || head.starts_with(b"[{")
        || head.starts_with(b"<?xml")
        || head.starts_with(b"CFSE")
        || head.starts_with(b"1TAD")
        || head.starts_with(b"BND4")
        || head.starts_with(b"DSSS")
        || head.starts_with(b"SNFHFZLC")
        || head.starts_with(b"CSAV")
        || head.starts_with(b"PK\x03\x04")
        || head.starts_with(b"SQLite format 3\0")
        || head.starts_with(b"Windows Registry")
}

/// Dérive des mots de passe / clés candidats à partir du nom du jeu et du fichier (sans configuration manuelle).
fn extract_path_keys(path: &std::path::Path) -> Vec<String> {
    fn push_uniq(keys: &mut Vec<String>, s: String) {
        let s = s.trim().to_string();
        if keys.len() < 14 && s.len() >= 3 && s.len() <= 64 && !keys.contains(&s) {
            keys.push(s);
        }
    }
    let mut keys = Vec::new();
    const STOP: &[&str] = &[
        "users", "documents", "appdata", "local", "locallow", "roaming", "saved",
        "savegames", "savedgames", "saves", "save", "remote", "userdata", "steam",
        "my games", "data", "slot", "profile",
    ];
    for (depth, comp) in path.components().rev().take(5).enumerate() {
        let raw = comp.as_os_str().to_string_lossy();
        let name = if depth == 0 {
            std::path::Path::new(&*raw)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&raw)
                .to_string()
        } else {
            raw.into_owned()
        };
        let lower = name.to_ascii_lowercase();
        if STOP.contains(&lower.as_str()) || name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        push_uniq(&mut keys, name.clone());
        let no_digits = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_' || c == '-');
        if no_digits != name {
            push_uniq(&mut keys, no_digits.to_string());
        }
        let compact: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if !compact.is_empty() {
            push_uniq(&mut keys, compact.clone());
            push_uniq(&mut keys, compact.to_ascii_lowercase());
        }
        if keys.len() >= 14 {
            break;
        }
    }
    keys
}

fn xor_text_freq_weight(p: u8) -> i64 {
    match p {
        b'e' | b't' | b'a' | b'o' | b'i' | b'n' | b'"' | b':' | b',' => 12,
        b's' | b'r' | b'l' | b'd' | b'u' | b'c' | b'm' | b'{' | b'}' => 10,
        b'p' | b'g' | b'b' | b'f' | b'w' | b'y' | b'v' | b'h' | b'0'..=b'9' | b'[' | b']' => 8,
        b'k' | b'j' | b'x' | b'q' | b'z' | b'_' | b'-' | b'.' | b'=' | b'<' | b'>' | b' ' | b'\n' | b'\r' | b'\t' => 5,
        b'A'..=b'Z' => 4,
        0x20..=0x7E => 0,
        0x00..=0x1F | 0x7F => -25,
        _ => -10,
    }
}

/// Casse automatiquement un XOR multi-octets (2..=24 octets) par Indice de Coïncidence par colonne (Friedman IoC),
/// pondération fréquentielle et affinage des colonnes ambiguës, sans aucun texte clair prédéfini.
fn crack_statistical_repeating_xor(slice: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    if slice.len() < 24 {
        return Vec::new();
    }
    let sample = &slice[..slice.len().min(4096)];
    let max_klen = 24usize.min(sample.len() / 2);
    if max_klen < 2 {
        return Vec::new();
    }
    // Indice de Coïncidence de Friedman moyen sur chaque colonne modulo klen
    let mut ranked: Vec<(f64, usize)> = Vec::new();
    for klen in 2..=max_klen {
        let mut ioc_sum = 0.0;
        let mut valid_cols = 0usize;
        for col in 0..klen {
            let mut counts = [0u32; 256];
            let mut n = 0u64;
            for &b in sample.iter().skip(col).step_by(klen) {
                counts[b as usize] += 1;
                n += 1;
            }
            if n >= 2 {
                let numer: u64 = counts.iter().map(|&c| (c as u64) * (c as u64).saturating_sub(1)).sum();
                ioc_sum += (numer as f64) / ((n * (n - 1)) as f64);
                valid_cols += 1;
            }
        }
        if valid_cols == klen {
            let avg_ioc = ioc_sum / (klen as f64);
            // Légère préférence pour la plus petite période (évite qu'un multiple 2*K passe devant K)
            let score = avg_ioc / (1.0 + 0.015 * (klen as f64));
            if avg_ioc > 0.02 {
                ranked.push((score, klen));
            }
        }
    }
    ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    ranked.truncate(5);

    let mut out = Vec::new();
    for (_, klen) in ranked {
        let mut col_cands: Vec<Vec<(i64, u8)>> = Vec::with_capacity(klen);
        let mut valid_cols = true;
        for col in 0..klen {
            let mut scores: Vec<(i64, u8)> = (0u8..=255)
                .map(|cand| {
                    let sc: i64 = sample
                        .iter()
                        .skip(col)
                        .step_by(klen)
                        .map(|&b| xor_text_freq_weight(b ^ cand))
                        .sum();
                    (sc, cand)
                })
                .collect();
            scores.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            if scores[0].0 <= 0 {
                valid_cols = false;
                break;
            }
            scores.truncate(3);
            col_cands.push(scores);
        }
        if !valid_cols {
            continue;
        }
        let base: Vec<u8> = col_cands.iter().map(|c| c[0].1).collect();
        let mut seeds = Vec::new();
        if slice.len() >= 2 {
            let last_i = slice.len() - 1;
            let mut k_json = base.clone();
            k_json[0] = slice[0] ^ b'{';
            k_json[1 % klen] = slice[1] ^ b'"';
            k_json[last_i % klen] = slice[last_i] ^ b'}';
            seeds.push(k_json);

            let mut k_arr = base.clone();
            k_arr[0] = slice[0] ^ b'[';
            k_arr[1 % klen] = slice[1] ^ b'{';
            k_arr[last_i % klen] = slice[last_i] ^ b']';
            seeds.push(k_arr);

            let mut k_xml = base.clone();
            k_xml[0] = slice[0] ^ b'<';
            k_xml[last_i % klen] = slice[last_i] ^ b'>';
            seeds.push(k_xml);
        }
        seeds.push(base);

        // Colonnes les plus ambiguës (faible écart entre meilleur et 2e choix)
        let mut margins: Vec<(i64, usize)> = col_cands
            .iter()
            .enumerate()
            .map(|(c, sc)| (sc[0].0 - sc.get(1).map_or(0, |x| x.0), c))
            .collect();
        margins.sort_by_key(|x| x.0);
        let ambig: Vec<usize> = margins.into_iter().filter(|(m, _)| *m <= 25).take(2).map(|(_, c)| c).collect();

        let mut seen_keys: Vec<Vec<u8>> = Vec::new();
        for seed in seeds {
            let mut expanded = vec![seed];
            for &c in &ambig {
                let mut next = Vec::with_capacity(expanded.len() * 3);
                for cur in &expanded {
                    for &(_, cand) in &col_cands[c] {
                        let mut cp = cur.clone();
                        cp[c] = cand;
                        next.push(cp);
                    }
                }
                expanded = next;
            }
            for trial_key in expanded {
                if trial_key.iter().all(|&b| b == trial_key[0]) || seen_keys.contains(&trial_key) {
                    continue;
                }
                seen_keys.push(trial_key.clone());
                let head_ok = slice
                    .iter()
                    .take(64)
                    .enumerate()
                    .filter(|&(i, &b)| {
                        let p = b ^ trial_key[i % klen];
                        (0x20..=0x7E).contains(&p) || matches!(p, b'\n' | b'\r' | b'\t')
                    })
                    .count();
                if head_ok * 100 < slice.len().min(64) * 85 {
                    continue;
                }
                let plain: Vec<u8> = slice.iter().enumerate().map(|(i, &b)| b ^ trial_key[i % klen]).collect();
                if let Ok((_, _, inner)) = unwrap_post_layers(&plain) {
                    if is_parsed_structured(&inner).is_some() {
                        out.push((trial_key, plain));
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// Tente automatiquement d'ouvrir et de déchiffrer un fichier sans aucune clé fournie par l'utilisateur.
/// Retourne le document structuré déchiffré ainsi que la spécification détectée (pour sauvegarde aller-retour).
pub(crate) fn try_auto_decrypt_document(path: &std::path::Path) -> Option<(SaveDocument, AutoDecryptInfo)> {
    let md = std::fs::metadata(path).ok()?;
    if md.len() == 0 || md.len() > 32 * 1024 * 1024 {
        return None;
    }
    let path_str = path.to_string_lossy();
    let candidates = auto_decrypt_all(&path_str, None).ok()?;
    let best = candidates
        .into_iter()
        .find(|c| c.confidence >= 85 && (c.field_count > 0 || c.detected_format != "binary"))?;
    let preview = decrypt_preview(&path_str, &best.spec).ok()?;
    if preview.document.format == "binary" {
        return None;
    }
    Some((
        preview.document,
        AutoDecryptInfo {
            title: best.title,
            detail: best.detail,
            confidence: best.confidence,
            spec: best.spec,
        },
    ))
}

fn outer_already_structured(data: &[u8]) -> bool {
    if let Ok((_, _, inner)) = unwrap_post_layers(data) {
        return is_parsed_structured(&inner).is_some();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn aes_128_et_256_vecteurs_nist() {
        // FIPS-197 Appendix B (AES-128)
        let key128 = parse_hex("2b7e151628aed2a6abf7158809cf4f3c").unwrap();
        let pt128: [u8; 16] = parse_hex("3243f6a8885a308d313198a2e0370734").unwrap().try_into().unwrap();
        let ct128: [u8; 16] = parse_hex("3925841d02dc09fbdc118597196a0b32").unwrap().try_into().unwrap();
        let aes128 = Aes::new(&key128).unwrap();
        assert_eq!(aes128.encrypt_block(&pt128), ct128);
        assert_eq!(aes128.decrypt_block(&ct128), pt128);

        // FIPS-197 Appendix C.3 (AES-256)
        let key256 = parse_hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f").unwrap();
        let pt256: [u8; 16] = parse_hex("00112233445566778899aabbccddeeff").unwrap().try_into().unwrap();
        let ct256: [u8; 16] = parse_hex("8ea2b7ca516745bfeafc49904b496089").unwrap().try_into().unwrap();
        let aes256 = Aes::new(&key256).unwrap();
        assert_eq!(aes256.encrypt_block(&pt256), ct256);
        assert_eq!(aes256.decrypt_block(&ct256), pt256);
    }

    #[test]
    fn pbkdf2_rfc6070_vecteur() {
        let dk = pbkdf2_hmac_sha1(b"password", b"salt", 2, 20);
        assert_eq!(encode_hex(&dk), "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957");
    }

    #[test]
    fn unity_es3_aller_retour_chiffrement_et_edition() {
        let dir = std::env::temp_dir().join(format!("sv_es3_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("SaveFile.es3");

        let spec = DecryptSpec {
            algorithm: CipherAlgorithm::UnityEs3,
            key: "secret".into(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: true,
        };

        let original_json = br#"{"gold":{"__type":"int","value":500},"hero":"Aria"}"#;
        let encrypted = encrypt_payload(original_json, &[], &spec).unwrap();
        std::fs::write(&file, &encrypted).unwrap();

        let path_str = file.to_string_lossy().into_owned();
        editor::allow_path(&path_str).unwrap();

        // L'analyse automatique doit trouver le mot de passe courant "secret"
        let analysis = analyze_file(&path_str).unwrap();
        assert!(analysis.aes_minus_iv_aligned);
        assert!(!analysis.candidates.is_empty(), "ES3 devrait être auto-détecté pour 'secret'");

        // Aperçu et édition avec ré-chiffrement ES3
        let prev = decrypt_preview(&path_str, &spec).unwrap();
        assert_eq!(prev.detected_format, "json");

        write_decrypted_save_file(
            &path_str,
            &spec,
            &[FieldChange { path: vec!["gold".into(), "value".into()], value: json!(99999) }],
            None,
        )
        .unwrap();

        let prev2 = decrypt_preview(&path_str, &spec).unwrap();
        let gold = prev2.document.fields.iter().find(|f| f.path == vec!["gold", "value"]).unwrap();
        assert_eq!(gold.value, json!(99999));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreal_gvas_aes256_ecb_et_header_offset() {
        let dir = std::env::temp_dir().join(format!("sv_ue_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);

        // 1) Unreal Engine GVAS chiffré en AES-256-ECB
        let mut gvas = Vec::new();
        gvas.extend_from_slice(b"GVAS");
        gvas.extend_from_slice(&2u32.to_le_bytes()); // save version
        gvas.extend_from_slice(&500u32.to_le_bytes()); // package version
        gvas.extend_from_slice(&4u16.to_le_bytes()); // major
        gvas.extend_from_slice(&27u16.to_le_bytes()); // minor
        gvas.extend_from_slice(&2u16.to_le_bytes()); // patch
        gvas.extend_from_slice(&0u32.to_le_bytes()); // build
        gvas.extend_from_slice(&5i32.to_le_bytes()); // branch len
        gvas.extend_from_slice(b"UE4\0\0"[..5].as_ref());
        // On simplifie : tester sur un JSON ou GVAS valide construit par gvas::tests
        let ue_file = dir.join("Slot1.sav");
        let json_payload = br#"{"UnrealSave":{"Gold":1234,"Level":10}}"#;
        let spec_ue = DecryptSpec {
            algorithm: CipherAlgorithm::AesEcb,
            key: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
            key_encoding: KeyEncoding::Hex,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Zero,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: false,
        };
        let enc = encrypt_payload(json_payload, &[], &spec_ue).unwrap();
        std::fs::write(&ue_file, &enc).unwrap();
        let ue_str = ue_file.to_string_lossy().into_owned();
        editor::allow_path(&ue_str).unwrap();

        let prev = decrypt_preview(&ue_str, &spec_ue).unwrap();
        assert_eq!(prev.detected_format, "json");
        write_decrypted_save_file(
            &ue_str,
            &spec_ue,
            &[FieldChange { path: vec!["UnrealSave".into(), "Gold".into()], value: json!(77777) }],
            None,
        )
        .unwrap();
        let prev2 = decrypt_preview(&ue_str, &spec_ue).unwrap();
        let gold = prev2.document.fields.iter().find(|f| f.path == vec!["UnrealSave", "Gold"]).unwrap();
        assert_eq!(gold.value, json!(77777));

        // 2) En-tête personnalisé de 12 octets avant une archive Zlib contenant du JSON
        let mut hdr_file_bytes = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x00, 0x00, 0x00, 0xAA, 0xBB, 0xCC, 0xDD];
        let mut zenc = flate2::write::ZlibEncoder::new(Vec::new(), Compression::default());
        zenc.write_all(br#"{"Player":"Hero","Coins":42}"#).unwrap();
        hdr_file_bytes.extend_from_slice(&zenc.finish().unwrap());
        let hdr_file = dir.join("HeaderSave.sav");
        std::fs::write(&hdr_file, &hdr_file_bytes).unwrap();
        let hdr_str = hdr_file.to_string_lossy().into_owned();
        editor::allow_path(&hdr_str).unwrap();

        let analysis = analyze_file(&hdr_str).unwrap();
        assert!(analysis.candidates.iter().any(|c| c.spec.header_skip == 12));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_xor_cracker_1_et_multi_octets() {
        let dir = std::env::temp_dir().join(format!("sv_xor_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);

        // 1) XOR 1 octet (0x5A) sur un JSON
        let payload = br#"{"gold": 500, "hp": 100}"#;
        let xored1: Vec<u8> = payload.iter().map(|b| b ^ 0x5A).collect();
        let f1 = dir.join("xor1.sav");
        std::fs::write(&f1, &xored1).unwrap();
        let f1_str = f1.to_string_lossy().into_owned();
        editor::allow_path(&f1_str).unwrap();

        let a1 = analyze_file(&f1_str).unwrap();
        assert!(a1.candidates.iter().any(|c| c.spec.algorithm == CipherAlgorithm::Xor && c.spec.key.eq_ignore_ascii_case("5a")), "{:?}", a1.candidates.len());

        // 2) XOR multi-octets ("KEY!") sur un flux Registry
        let reg = b"Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\Test]\r\n\"Gold\"=dword:00000064\r\n";
        let key = b"KEY!";
        let xored_m: Vec<u8> = reg.iter().enumerate().map(|(i, b)| b ^ key[i % key.len()]).collect();
        let f2 = dir.join("xorm.sav");
        std::fs::write(&f2, &xored_m).unwrap();
        let f2_str = f2.to_string_lossy().into_owned();
        editor::allow_path(&f2_str).unwrap();

        let a2 = analyze_file(&f2_str).unwrap();
        assert!(a2.candidates.iter().any(|c| c.spec.algorithm == CipherAlgorithm::Xor && c.detected_format == "reg"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rc4_symetrique() {
        let pt = b"SaveVault RC4 roundtrip test payload!";
        let ct = rc4_crypt(b"MySecretKey", pt).unwrap();
        assert_ne!(&ct, pt);
        let dec = rc4_crypt(b"MySecretKey", &ct).unwrap();
        assert_eq!(dec, pt);
    }

    #[test]
    fn chacha20_xtea_des_3des_et_rolling_xor() {
        let payload = br#"{"xbox":true,"gold":4242,"hero":"Master"}"#;

        // ChaCha20
        let spec_cc = DecryptSpec {
            algorithm: CipherAlgorithm::ChaCha20,
            key: "0123456789abcdef0123456789abcdef".into(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::None,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: false,
        };
        let ct_cc = encrypt_payload(payload, &[], &spec_cc).unwrap();
        assert_eq!(decrypt_payload(&ct_cc, &spec_cc).unwrap(), payload);

        // XTEA-CBC
        let spec_xtea = DecryptSpec {
            algorithm: CipherAlgorithm::XteaCbc,
            key: "1234567890123456".into(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: false,
        };
        let ct_xtea = encrypt_payload(payload, &[], &spec_xtea).unwrap();
        assert_eq!(decrypt_payload(&ct_xtea, &spec_xtea).unwrap(), payload);

        // DES-CBC
        let spec_des = DecryptSpec {
            algorithm: CipherAlgorithm::DesCbc,
            key: "8bytekey".into(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: false,
        };
        let ct_des = encrypt_payload(payload, &[], &spec_des).unwrap();
        assert_eq!(decrypt_payload(&ct_des, &spec_des).unwrap(), payload);

        // 3DES-CBC
        let spec_3des = DecryptSpec {
            algorithm: CipherAlgorithm::TripleDesCbc,
            key: "24bytekeyfor3desencrypt!".into(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Prepended,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: false,
        };
        let ct_3des = encrypt_payload(payload, &[], &spec_3des).unwrap();
        assert_eq!(decrypt_payload(&ct_3des, &spec_3des).unwrap(), payload);

        // Rolling XOR
        let spec_rx = DecryptSpec {
            algorithm: CipherAlgorithm::RollingXor,
            key: "roll".into(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::None,
            iv_mode: IvMode::Zero,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: false,
        };
        let ct_rx = encrypt_payload(payload, &[], &spec_rx).unwrap();
        assert_eq!(decrypt_payload(&ct_rx, &spec_rx).unwrap(), payload);
    }

    #[test]
    fn lz4_frame_uncompressed_block_decompress() {
        // Frame LZ4 minimal avec un bloc non compressé contenant du JSON
        let json = br#"{"lz4":123}"#;
        let mut frame = vec![0x04, 0x22, 0x4D, 0x18, 0x60, 0x40, 0x00];
        let blk_len = (json.len() as u32) | 0x8000_0000;
        frame.extend_from_slice(&blk_len.to_le_bytes());
        frame.extend_from_slice(json);
        frame.extend_from_slice(&0u32.to_le_bytes()); // EndMark
        let out = lz4_frame_decompress(&frame).unwrap();
        assert_eq!(out, json);
    }

    #[test]
    fn blowfish_schneier_et_aller_retour() {
        // Vecteur officiel de Bruce Schneier pour vérifier les tables Pi P/S
        let bf = Blowfish::new(b"abcdefghijklmnopqrstuvwxyz").unwrap();
        let ct = bf.encrypt_block(0x424c4f5746495348u64.to_be_bytes());
        assert_eq!(u64::from_be_bytes(ct), 0x324ed0fef413a203u64);
        assert_eq!(u64::from_be_bytes(bf.decrypt_block(ct)), 0x424c4f5746495348u64);

        let payload = br#"{"cipher":"blowfish","gold":777}"#;
        for alg in [CipherAlgorithm::BlowfishEcb, CipherAlgorithm::BlowfishCbc] {
            let spec = DecryptSpec {
                algorithm: alg,
                key: "BlowfishSecretKey!".into(),
                key_encoding: KeyEncoding::Utf8,
                padding: PaddingMode::Pkcs7,
                iv_mode: IvMode::Prepended,
                iv_hex: String::new(),
                header_skip: 0,
                shift: 0,
                unwrap_outer_text: false,
            };
            let enc = encrypt_payload(payload, &[], &spec).unwrap();
            assert_eq!(decrypt_payload(&enc, &spec).unwrap(), payload);
        }
    }

    #[test]
    fn fuzz_crypto_sans_panique() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut buf = [0u8; 96];
        for step in 0..300usize {
            let len = step % buf.len();
            for b in &mut buf[..len] {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                *b = (seed >> 24) as u8;
            }
            let slice = &buf[..len];
            let _ = lz4_frame_decompress(slice);
            for alg in [
                CipherAlgorithm::BlowfishEcb,
                CipherAlgorithm::BlowfishCbc,
                CipherAlgorithm::ChaCha20,
                CipherAlgorithm::AesCbc,
                CipherAlgorithm::UnityEs3,
                CipherAlgorithm::Xor,
            ] {
                let spec = DecryptSpec {
                    algorithm: alg,
                    key: "fuzz-key-12345678".into(),
                    key_encoding: KeyEncoding::Sha256,
                    padding: PaddingMode::Pkcs7,
                    iv_mode: IvMode::Prepended,
                    iv_hex: String::new(),
                    header_skip: 0,
                    shift: 3,
                    unwrap_outer_text: true,
                };
                let _ = decrypt_payload(slice, &spec);
            }
        }
    }

    #[test]
    fn auto_decrypt_all_teste_plusieurs_chiffrements_et_classe_le_meilleur() {
        let dir = std::env::temp_dir().join(format!("sv_auto_all_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let payload = br#"{"player":{"gold":5000,"level":42,"hero":"AshenOne","unlocked":true},"inventory":[{"id":"potion","qty":10}]}"#;

        // 1) AES-256-ECB (style Unreal) avec clé utilisateur
        let file_ue = dir.join("ue_encrypted.sav");
        let spec_ue = DecryptSpec {
            algorithm: CipherAlgorithm::AesEcb,
            key: "UnrealSecretKey!!".into(),
            key_encoding: KeyEncoding::Sha256,
            padding: PaddingMode::Pkcs7,
            iv_mode: IvMode::Zero,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 0,
            unwrap_outer_text: false,
        };
        let enc_ue = encrypt_payload(payload, &[], &spec_ue).unwrap();
        std::fs::write(&file_ue, enc_ue).unwrap();
        let res_ue = auto_decrypt_all(&file_ue.to_string_lossy(), Some("UnrealSecretKey!!")).unwrap();
        assert!(!res_ue.is_empty());
        assert_eq!(res_ue[0].detected_format, "json");
        assert!(res_ue[0].confidence >= 90);
        assert!(res_ue[0].field_count >= 5);

        // 2) En-tête inconnu + XOR multi-octets sur GVAS simulé
        let file_xor = dir.join("custom_xor.sav");
        let mut gvas_fake = b"GVAS\x03\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
        gvas_fake.extend_from_slice(&[0u8; 16]);
        let key = b"KoeiKey";
        let mut xored: Vec<u8> = b"HDR8".to_vec();
        xored.extend(gvas_fake.iter().enumerate().map(|(i, &b)| b ^ key[i % key.len()]));
        std::fs::write(&file_xor, xored).unwrap();
        let res_xor = auto_decrypt_all(&file_xor.to_string_lossy(), None).unwrap();
        // Doit détecter sans crasher
        let _ = res_xor;

        // 3) XOR multi-octets sur JSON quelconque SANS aucun crib ni clé fournie (solveur statistique)
        let stat_file = dir.join("indie_unknown.sav");
        let stat_key = b"IndiKey9!";
        let xored_json: Vec<u8> = payload.iter().enumerate().map(|(i, &b)| b ^ stat_key[i % stat_key.len()]).collect();
        std::fs::write(&stat_file, &xored_json).unwrap();
        let auto_stat = auto_decrypt_all(&stat_file.to_string_lossy(), None).unwrap();
        assert!(!auto_stat.is_empty(), "Le solveur statistique doit casser un XOR multi-octets inconnu sur JSON");
        assert_eq!(auto_stat[0].detected_format, "json");
        assert_eq!(auto_stat[0].spec.algorithm, CipherAlgorithm::Xor);

        // 4) Rotation binaire (RotateBits 3) et try_auto_decrypt_document automatique
        let ror_file = dir.join("ror3.sav");
        let enc_ror: Vec<u8> = payload.iter().map(|b| b.rotate_left(3)).collect();
        std::fs::write(&ror_file, &enc_ror).unwrap();
        let (doc_auto, info_auto) = try_auto_decrypt_document(&ror_file).expect("auto_decrypt ROR3 doit réussir sans saisie");
        assert_eq!(doc_auto.format, "json");
        assert_eq!(info_auto.spec.algorithm, CipherAlgorithm::RotateBits);
        assert_eq!(info_auto.spec.shift, 3);

        // 5) ByteSwap 32 bits aller-retour
        let spec_bs = DecryptSpec {
            algorithm: CipherAlgorithm::ByteSwap,
            key: String::new(),
            key_encoding: KeyEncoding::Utf8,
            padding: PaddingMode::None,
            iv_mode: IvMode::Zero,
            iv_hex: String::new(),
            header_skip: 0,
            shift: 4,
            unwrap_outer_text: false,
        };
        let bs_ct = encrypt_payload(payload, &[], &spec_bs).unwrap();
        assert_eq!(decrypt_payload(&bs_ct, &spec_bs).unwrap(), payload);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
