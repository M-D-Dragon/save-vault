//! Atelier Ryza (2019) and Atelier Ryza 2 (2020), Steam: `GameDataNN\data.dat` and
//! `AutoSave\data.dat`. A 256-byte header (a preview of the slot for the load menu) and an
//! encrypted body: a bit shuffle of the last 2 KiB, a keyed 16-bit stream, a second keyed byte
//! stream, then a zero-code and a byte-palette compression of the same tagged node tree the
//! older Atelier games keep plain. The cipher, the two checksums and both compressions follow the
//! Sophie 2 save editor by Tartarshia (MIT) as the Universal Koei Tecmo Save Editor by Sanrenan
//! (MIT) adapted them for Ryza; the code here is written for this editor.
//!
//! Only Cole is edited: it is the first of the three words of the `money` node, and the same
//! number is kept in the header preview, which is updated with it.

use super::fields::{Builder, Checksum, Kind};
use crate::tree::TreeDoc;
use std::sync::OnceLock;

pub const RYZA: &str = "Atelier Ryza save";
pub const RYZA2: &str = "Atelier Ryza 2 save";

const HEADER: usize = 0x100;
const MULT: u32 = 0x3B9A_73C9;
/// Where the header preview keeps Cole (little-endian), as seen on public saves of both games.
const PREVIEW_COLE: usize = 64;

fn rand(state: &mut u32) -> u32 {
    *state = MULT.wrapping_mul(*state).wrapping_add(0x2F09);
    (*state >> 16) & 0x7FFF
}

/// The order of the bits of the last 2048 bytes (16384 bits), the same on every save.
fn permutation(bits: usize) -> Vec<usize> {
    static P: OnceLock<Vec<usize>> = OnceLock::new();
    if bits == 0x4000 {
        if let Some(p) = P.get() {
            return p.clone();
        }
    }
    let mut pool: Vec<usize> = (0..bits).collect();
    let mut out = Vec::with_capacity(bits);
    let mut st = 0x3745Du32;
    while !pool.is_empty() {
        let v = rand(&mut st) as usize;
        out.push(pool.remove(v % pool.len()));
    }
    if bits == 0x4000 {
        let _ = P.set(out.clone());
    }
    out
}

fn shuffle_bits(d: &mut [u8]) {
    let size = d.len().min(0x800);
    let start = d.len() - size;
    let p = permutation(size * 8);
    for pair in p.chunks_exact(2) {
        let (l, r) = (start + pair[0] / 8, start + pair[1] / 8);
        let (lb, rb) = (pair[0] % 8, pair[1] % 8);
        if (d[l] >> lb) & 1 != (d[r] >> rb) & 1 {
            d[l] ^= 1 << lb;
            d[r] ^= 1 << rb;
        }
    }
}

fn crypt_stream(d: &mut [u8], size: usize, mult: u32) {
    let mut pos = 0usize;
    let mut cycle = 0usize;
    let mut seeds = [0x9F73u32, 0xAEE3, 0x394D];
    let lens = [7usize, 13, 23];
    while pos < size {
        for i in 0..3 {
            let mut st = seeds[i];
            for _ in 0..cycle + lens[i] {
                if pos >= size {
                    break;
                }
                st = mult.wrapping_mul(st).wrapping_add(0x2F09);
                d[pos] ^= (st >> 16) as u8;
                pos += 1;
            }
            seeds[i] = st;
            if pos >= size {
                break;
            }
        }
        cycle += 1;
    }
}

const MAX_DECODED: usize = 8 << 20;

fn decode_zero_code(d: &[u8]) -> Option<Vec<u8>> {
    let out_size = u32::from_be_bytes(d.get(..4)?.try_into().ok()?) as usize;
    if out_size > MAX_DECODED + 261 {
        return None;
    }
    let src = &d[4..];
    // The bit position, counted from the first bit (most significant first).
    let mut pos = 0usize;
    let bit_at = |p: usize| -> Option<u32> { Some(u32::from((*src.get(p / 8)? >> (7 - p % 8)) & 1)) };
    let mut out = Vec::with_capacity(out_size);
    while out.len() < out_size {
        let first = bit_at(pos)?;
        pos += 1;
        if first == 1 {
            out.push(0);
            continue;
        }
        let mut zeros = 1;
        while zeros < 8 && bit_at(pos)? == 0 {
            pos += 1;
            zeros += 1;
        }
        if zeros == 8 {
            out.push(0xFF);
            continue;
        }
        let mut v = 0u32;
        for _ in 0..=zeros {
            v = (v << 1) | bit_at(pos)?;
            pos += 1;
        }
        out.push((v.wrapping_sub(1) & 0xFF) as u8);
    }
    Some(out)
}

fn encode_zero_code(d: &[u8]) -> Vec<u8> {
    let mut out = (d.len() as u32).to_be_bytes().to_vec();
    let (mut pending, mut count) = (0u64, 0u32);
    for &b in d {
        let adj = u64::from(b.wrapping_add(1));
        let width = if adj == 0 { 8 } else { 2 * (64 - adj.leading_zeros()) - 1 };
        pending = (pending << width) | adj;
        count += width;
        while count >= 8 {
            count -= 8;
            out.push((pending >> count) as u8);
            pending &= (1u64 << count) - 1;
        }
    }
    if count > 0 {
        out.push(((pending << (8 - count)) | ((1u64 << (8 - count)) - 1)) as u8);
    }
    out
}

fn decode_palette(d: &[u8]) -> Option<Vec<u8>> {
    let count = if *d.first()? == 0 { 256 } else { d[0] as usize };
    let table = d.get(1..1 + count)?;
    let size = u32::from_be_bytes(d.get(1 + count..5 + count)?.try_into().ok()?) as usize;
    if size == 0 || size > MAX_DECODED || d.len() != 5 + count + size {
        return None;
    }
    d[5 + count..].iter().map(|&i| table.get(i as usize).copied()).collect()
}

fn encode_palette(d: &[u8]) -> Option<Vec<u8>> {
    if d.is_empty() || d.len() > MAX_DECODED {
        return None;
    }
    let mut counts = [0usize; 256];
    for &b in d {
        counts[b as usize] += 1;
    }
    let mut table: Vec<u8> = (0..=255u8).filter(|&v| counts[v as usize] > 0).collect();
    table.sort_by_key(|&v| (std::cmp::Reverse(counts[v as usize]), std::cmp::Reverse(v)));
    let mut idx = [0u8; 256];
    for (i, &v) in table.iter().enumerate() {
        idx[v as usize] = i as u8;
    }
    let mut out = vec![table.len() as u8];
    out.extend(&table);
    out.extend((d.len() as u32).to_be_bytes());
    out.extend(d.iter().map(|&b| idx[b as usize]));
    Some(out)
}

/// What the envelope keeps besides the payload.
struct Env {
    payload: Vec<u8>,
    seed: u32,
    footer: [u8; 3],
    /// Bytes of the body that hold the data (the rest of the file is zero padding).
    padded: usize,
}

fn decode_body(raw: &[u8]) -> Option<Env> {
    let end = raw.iter().rposition(|&b| b != 0).map_or(0, |p| p + 1);
    let padded = (end + 15) & !15;
    if padded < 16 || padded > raw.len() || raw.len() > 16 << 20 {
        return None;
    }
    let mut d = raw[..padded].to_vec();
    shuffle_bits(&mut d);
    let mut st = 0xD5C1u32;
    for c in d.chunks_exact_mut(2) {
        let mut v = u16::from_be_bytes([c[0], c[1]]);
        let r1 = rand(&mut st);
        if r1 % 3506 >= 1753 {
            v ^= rand(&mut st) as u16;
        }
        c.copy_from_slice(&v.wrapping_sub(r1 as u16).to_be_bytes());
    }
    let psize = padded - 16;
    if d[psize] != 0xFF {
        return None;
    }
    let seed = u32::from_be_bytes([d[padded - 4], d[padded - 3], d[padded - 2], d[padded - 1]]);
    crypt_stream(&mut d, psize, seed.wrapping_add(MULT));
    let (mut x, mut s) = (0u32, 0u32);
    for c in d[..psize].chunks_exact(4) {
        let v = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        x ^= v;
        s = s.wrapping_add(v);
    }
    let be = |at: usize| u32::from_be_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]);
    if x != be(padded - 12) || s != be(padded - 8) {
        return None;
    }
    let payload = decode_palette(&decode_zero_code(&d[..psize])?)?;
    Some(Env { payload, seed, footer: [d[psize + 1], d[psize + 2], d[psize + 3]], padded })
}

fn encode_body(payload: &[u8], seed: u32, footer: [u8; 3]) -> Option<Vec<u8>> {
    let comp = encode_zero_code(&encode_palette(payload)?);
    let psize = (comp.len() + 15) & !15;
    let total = psize + 16;
    let mut d = vec![0u8; total];
    d[..comp.len()].copy_from_slice(&comp);
    let (mut x, mut s) = (0u32, 0u32);
    for c in d[..psize].chunks_exact(4) {
        let v = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        x ^= v;
        s = s.wrapping_add(v);
    }
    crypt_stream(&mut d, psize, seed.wrapping_add(MULT));
    d[psize] = 0xFF;
    d[psize + 1..psize + 4].copy_from_slice(&footer);
    d[total - 12..total - 8].copy_from_slice(&x.to_be_bytes());
    d[total - 8..total - 4].copy_from_slice(&s.to_be_bytes());
    d[total - 4..].copy_from_slice(&seed.to_be_bytes());
    let mut st = 0xD5C1u32;
    for c in d.chunks_exact_mut(2) {
        let mut v = u16::from_be_bytes([c[0], c[1]]);
        let r1 = rand(&mut st);
        v = v.wrapping_add(r1 as u16);
        if r1 % 3506 >= 1753 {
            v ^= rand(&mut st) as u16;
        }
        c.copy_from_slice(&v.to_be_bytes());
    }
    shuffle_bits(&mut d);
    Some(d)
}

fn le32(d: &[u8], at: usize) -> usize {
    d.get(at..at + 4).map_or(usize::MAX, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// The root nodes of the tagged tree: (name, start, end).
fn roots(p: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    if p.get(..4)? != [0x01, 0x33, 0x79, 0xC9] {
        return None;
    }
    let (mut out, mut cur) = (vec![], 32usize);
    while cur + 8 < p.len() {
        let sz = le32(p, cur);
        if sz < 8 || sz > p.len() - cur {
            break;
        }
        let z = p[cur + 4..(cur + sz).min(cur + 4 + 80)].iter().position(|&b| b == 0)? + cur + 4;
        let name = std::str::from_utf8(&p[cur + 4..z]).ok()?;
        if name.is_empty() || !name.bytes().all(|b| (32..127).contains(&b)) {
            return None;
        }
        out.push((name.to_string(), cur, cur + sz));
        cur += sz;
    }
    (out.len() >= 10).then_some(out)
}

/// The game, and where Cole is in the payload.
fn locate(p: &[u8], revision: u32) -> Option<(&'static str, usize)> {
    let r = roots(p)?;
    let has = |n: &str| r.iter().any(|x| x.0 == n);
    let name = match revision {
        0 if has("FieldMix") && !has("AlchemyTree") && !has("ruin") => RYZA,
        1 if has("AlchemyTree") && has("ruin") => RYZA2,
        _ => return None,
    };
    if !(has("item") && has("party") && has("quest")) {
        return None;
    }
    let (_, ms, me) = r.iter().find(|x| x.0 == "money")?;
    // The inner `money` node: size 22 = 4 (size) + 6 (name) + three big-endian words.
    let inner = ms + 10;
    if me - ms != 32 || le32(p, inner) != 22 || p.get(inner + 4..inner + 10)? != b"money\0" {
        return None;
    }
    Some((name, inner + 10))
}

fn open(d: &[u8]) -> Option<(Env, &'static str, usize)> {
    if d.len() <= HEADER + 16 || d[0] != 1 || d[1..40].iter().any(|&b| b != 0) || d[40..44] != [1, 0, 0, 0] || d[45..48] != [0, 0, 0] {
        return None;
    }
    let env = decode_body(&d[HEADER..])?;
    let (name, cole) = locate(&env.payload, u32::from(d[44]))?;
    Some((env, name, cole))
}

pub fn looks(d: &[u8]) -> bool {
    open(d).is_some()
}

/// Encodes the edited payload and keeps the header, the seed and any padding after the body; the
/// preview Cole in the header follows the edit. Empty when the result does not read back.
fn put(outer: &[u8], inner: &[u8]) -> Vec<u8> {
    let Some((env, _, cole)) = open(outer) else { return vec![] };
    if inner == env.payload {
        return outer.to_vec();
    }
    let Some(body) = encode_body(inner, env.seed, env.footer) else { return vec![] };
    let mut out = outer[..HEADER].to_vec();
    let (old, new) = (&env.payload[cole..cole + 4], &inner[cole..cole + 4]);
    let old_le = u32::from_be_bytes([old[0], old[1], old[2], old[3]]).to_le_bytes();
    if out[PREVIEW_COLE..PREVIEW_COLE + 4] == old_le {
        let n = u32::from_be_bytes([new[0], new[1], new[2], new[3]]).to_le_bytes();
        out[PREVIEW_COLE..PREVIEW_COLE + 4].copy_from_slice(&n);
    }
    out.extend(&body);
    out.extend(&outer[HEADER + env.padded..]);
    match decode_body(&body) {
        Some(back) if back.payload == inner => out,
        _ => vec![],
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (env, name, cole) = open(d).ok_or("not an Atelier Ryza save")?;
    let mut b = Builder::new(&env.payload);
    b.big_endian = true;
    b.info(&["Save", "Game"], if name == RYZA { "Atelier Ryza" } else { "Atelier Ryza 2" });
    b.ranged(&["Resources", "Cole"], cole, Kind::U32, 0, 99_999_999);
    b.inside(d, put);
    Ok(b.finish(name, Checksum::None).with_note(crate::i18n::tx("Close the game first. The packed save is opened and packed again for you; item qualities and recipes are not touched.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, body: &[u8]) -> Vec<u8> {
        let mut v = ((4 + name.len() + 1 + body.len()) as u32).to_le_bytes().to_vec();
        v.extend(name.as_bytes());
        v.push(0);
        v.extend(body);
        v
    }

    fn payload(ryza2: bool, cole: u32) -> Vec<u8> {
        let mut p = vec![0x01, 0x33, 0x79, 0xC9];
        p.extend([0u8; 28]);
        let mut money = vec![];
        for w in [cole, 0, 41] {
            money.extend(w.to_be_bytes());
        }
        let mut names = vec!["info", "PlayGo", "dlc", "event", "knowledge"];
        let mut body: Vec<(String, Vec<u8>)> = names.drain(..).map(|n| (n.to_string(), vec![7u8; 9])).collect();
        body.push(("money".into(), node("money", &money)));
        for n in ["party", "item", "quest", "shop", "system"] {
            body.push((n.into(), (0..300u32).flat_map(|i| (i % 5).to_be_bytes()).collect()));
        }
        if ryza2 {
            body.push(("AlchemyTree".into(), vec![0, 1]));
            body.push(("ruin".into(), vec![0, 2]));
        } else {
            body.push(("FieldMix".into(), vec![0, 3]));
        }
        for (n, b) in body {
            p.extend(node(&n, &b));
        }
        p
    }

    fn file(ryza2: bool, cole: u32, seed: u32) -> Vec<u8> {
        let mut h = vec![0u8; HEADER];
        h[0] = 1;
        h[40] = 1;
        h[44] = u8::from(ryza2);
        h[PREVIEW_COLE..PREVIEW_COLE + 4].copy_from_slice(&cole.to_le_bytes());
        h[100] = 0x5A;
        h.extend(encode_body(&payload(ryza2, cole), seed, [0, 0, 0]).unwrap());
        h
    }

    #[test]
    fn codec_round_trips() {
        for n in [1usize, 2, 3, 17, 300, 5000] {
            let data: Vec<u8> = (0..n).map(|i| if i % 7 == 0 { 0 } else { (i * 31 % 251) as u8 }).collect();
            let z = encode_zero_code(&data);
            assert_eq!(decode_zero_code(&z).unwrap(), data);
            let pal = encode_palette(&data).unwrap();
            assert_eq!(decode_palette(&pal).unwrap(), data);
        }
        let mut full = vec![0xFFu8, 0, 1, 2, 254, 255];
        full.extend((0..=255u8).cycle().take(1000));
        assert_eq!(decode_zero_code(&encode_zero_code(&full)).unwrap(), full);
    }

    #[test]
    fn opens_unchanged_and_edits_cole() {
        for (r2, name) in [(false, RYZA), (true, RYZA2)] {
            let f = file(r2, 76_709, 0x1234_5678);
            assert!(looks(&f));
            let mut doc = parse(&f).unwrap();
            assert_eq!(doc.kind_name, name);
            assert_eq!(doc.view.pointer("/Resources/Cole").unwrap(), 76_709);
            assert_eq!(doc.to_bytes().unwrap(), f);
            doc.set("/Resources/Cole", serde_json::Value::from(99_000_000)).unwrap();
            assert!(doc.set("/Resources/Cole", serde_json::Value::from(100_000_000)).is_err());
            let out = doc.to_bytes().unwrap();
            assert_ne!(out, f);
            assert_eq!(out[100], 0x5A);
            assert_eq!(&out[PREVIEW_COLE..PREVIEW_COLE + 4], &99_000_000u32.to_le_bytes());
            let again = parse(&out).unwrap();
            assert_eq!(again.view.pointer("/Resources/Cole").unwrap(), 99_000_000);
            let (e0, e1) = (open(&f).unwrap().0, open(&out).unwrap().0);
            assert_eq!(e0.seed, e1.seed);
            // Only the three Cole bytes that changed differ in the payload.
            let diff = e0.payload.iter().zip(&e1.payload).filter(|(a, b)| a != b).count();
            assert!(diff <= 4 && e0.payload.len() == e1.payload.len());
        }
    }

    #[test]
    fn other_files_are_not_taken() {
        assert!(!looks(&[0u8; 600]));
        let mut f = file(false, 5, 9);
        let n = f.len();
        f[n - 20] ^= 1;
        assert!(!looks(&f));
        let mut g = file(false, 5, 9);
        g[44] = 4;
        assert!(!looks(&g));
        assert!(!looks(b"{\"a\": 1}"));
    }
}
