//! Décodeurs Koei Tecmo / Team Ninja :
//! - Katana Engine (`katana`) : Nioh 1/2/3, Wo Long: Fallen Dynasty, Fatal Frame II Remake,
//!   Stranger of Paradise: Final Fantasy Origin
//! - LCG / Stream (`koei`) : Dynasty Warriors 8 XL, Pirate Warriors 3/4, Persona 5 Strikers
//! - Attack on Titan 1 & 2 (`aot`), Attack on Titan 3 (`aot3`)
//! - Warriors Orochi 4 / Ultimate (`wo4`), Warriors All-Stars (`stars`), Samurai Warriors 4-II (`sw4ii`)

// ------------------------------------------------------------------ Katana Engine (Nioh, Wo Long, FF2, SoP)
pub mod katana {
    use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
    use base64::Engine;
    use std::sync::OnceLock;

    const SBOX: &str = "HC8DU6MBSdqmzeCKGacE1AYa2kkI4vaynuEiSc57fl6gCSpjr0nOcHs8I4D6F0fyYmJsWRDMKZy1RljHRBPnONWvJ4PU1aCe43Y7hQTZ1phgZtR4U+rKDo1WU0Ti772pmxAKoROT8EMLfDmKR9/TxQ40MaauWrjn5jFDwKoP4IISTNHfi6WscMU9G46TF015Ts5jxDMOFFfw2Blbm2Fx8iszfv0sC7YjILnUkRmUBKQwE4rx0AXsXqxK1NalF3/55fYAKdeTLV4s8YGjt2M5V8Izhy2oPwLMCGd0YNjw2mdAZIdVu3/yEMkDFLWAZsuR9h95WIi8lcIGX+kJMu2bhQ==";
    const HEADER_KEY1: &str = "NTEfzfhSTqJ5zFGSS1hI/g==";
    const HEADER_KEY2: &str = "DoyVzWMp9sJT7Po01bR/Xg==";
    const HEADER_STATE1: &str = "G9/dVyfLzoc66sKe4FspJQ==";
    const HEADER_STATE2: &str = "/UxAoo7OGYt3AbwMFLdXvQ==";
    const DATA_KEY0: &str = "VFtevf14Q1V8fXxydMdEkQ==";
    const DATA_STATE0: &str = "Vwd4cd/s6OSHYsd+afkEXQ==";
    const WL_IV: &str = "u0CECl+cfUDBjpAo++5Rjw==";
    const WL_E0: &str = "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";
    const WL_D0: &str = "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";
    const WL_E1: &str = "UMTjOub+TYrdP+abcohmx3ol95XwaAlza442rqzovtz8tGw5DNxlSmdSU+TLuu04+6uYaPd3/SKQJa7GW59D/kCSQ3q35b5YJ8AQnnxfU2CQgoyHJ2cy3wCnIkF8+HEhbZLNBEr1/9tKUt2aNqqsu4eXYdXNYp4OhzBDlLGa7y+SX9mKXz1HhNgNBBBpl+s/56ZReLibFvxglhLsCQH509ctp4ErOzw5xymqWRTQq1A=";
    const WL_D1: &str = "1y2ngSs7PDnHKapZFNCrUCl0T3plgUJv+NqasGJd1suXpftXTPUNFZ1b2N+ah0x7ZVfQRttQ9kLRrtXKB9yUpJSEWH6+ByYECv4jiNZyQW4fYzFUKoN+erT5BYzcjGLmylIEdzXgTy6eenv2aHVnaob9vmX/sktZq5o02PYPHJzu00RkeU/1PFQof4FdlShEc6OEaZecsVgtZ4q9Cb1XxVDE4zrm/k2K3T/mm3KIZsc=";
    const WL_C: &str = "810MZdvnQKKZE6sJA39HX4KEyulhUPTGw22xuVNUrMT/q3esR76Rn5X2+FllTqVaTyLL9AlKCpns4x3+52cWsiRwBOBRghtdheKWV86G1ZSTvzrAsbWkyES8zNdrfi6IfSsDF0npaQC0XBnqIPLK7pecbDI0qI+dcQboOwx8vbBy84tiJXscutEm9wV/P5KAjl9QTMZY4bahdd7H8YHNI9vcJ91Vatr8QqanowGz0O12+ku3Dbh05m6gjThz0y8weIctUm85hD1AVCELFTNW5EHB8MJG+8/v2cR6udZgEWY2ihq7mir9N8UUmDWiEIxtwwLJ+YNDra6vBw4pD5BT2JsTPtRNY1vrHvUfnuVFMRJkaCypPAjfedIoiV6qYUgY";
    const SOP_KEY: &str = "CpBtJ2lVBrWMGiKdxHH0VA==";
    const SOP_IV: &str = "qBvSUQRCr6JPWzcVDDvPig==";

    fn b64(s: &str) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(s).unwrap_or_default()
    }

    struct Tables {
        sbox: Vec<u8>,
        hk1: Vec<u8>,
        hk2: Vec<u8>,
        hs1: Vec<u8>,
        hs2: Vec<u8>,
        dk0: Vec<u8>,
        ds0: Vec<u8>,
        wl_iv: Vec<u8>,
        e0: Vec<u8>,
        d0: Vec<u8>,
        e1: Vec<u8>,
        d1: Vec<u8>,
        c: Vec<u8>,
    }

    fn t() -> &'static Tables {
        static T: OnceLock<Tables> = OnceLock::new();
        T.get_or_init(|| Tables {
            sbox: b64(SBOX),
            hk1: b64(HEADER_KEY1),
            hk2: b64(HEADER_KEY2),
            hs1: b64(HEADER_STATE1),
            hs2: b64(HEADER_STATE2),
            dk0: b64(DATA_KEY0),
            ds0: b64(DATA_STATE0),
            wl_iv: b64(WL_IV),
            e0: b64(WL_E0),
            d0: b64(WL_D0),
            e1: b64(WL_E1),
            d1: b64(WL_D1),
            c: b64(WL_C),
        })
    }

    fn expand(key: &[u8], sbox: &[u8]) -> [u32; 44] {
        const RCON: [u32; 11] = [
            0,
            0x0100_0000,
            0x0200_0000,
            0x0400_0000,
            0x0800_0000,
            0x1000_0000,
            0x2000_0000,
            0x4000_0000,
            0x8000_0000,
            0x1B00_0000,
            0x3600_0000,
        ];
        let mut w = [0u32; 44];
        for i in 0..4 {
            w[i] = u32::from_be_bytes([key[i * 4], key[i * 4 + 1], key[i * 4 + 2], key[i * 4 + 3]]);
        }
        for i in 4..44 {
            let mut temp = w[i - 1];
            if i & 3 == 0 {
                temp = temp.rotate_left(8);
                let b = temp.to_be_bytes();
                temp = u32::from_be_bytes([
                    sbox[b[0] as usize],
                    sbox[b[1] as usize],
                    sbox[b[2] as usize],
                    sbox[b[3] as usize],
                ]) ^ RCON[i >> 2];
            }
            w[i] = w[i - 4] ^ temp;
        }
        w
    }

    fn xtime(x: u8) -> u8 {
        (x << 1) ^ if x & 0x80 != 0 { 0x1B } else { 0 }
    }

    fn encrypt_block(s: &mut [u8; 16], rk: &[u32; 44], sbox: &[u8]) {
        let add = |s: &mut [u8; 16], round: usize| {
            for i in 0..4 {
                let w = rk[round * 4 + i].to_be_bytes();
                for j in 0..4 {
                    s[i * 4 + j] ^= w[j];
                }
            }
        };
        add(s, 0);
        for round in 1..=10 {
            for b in s.iter_mut() {
                *b = sbox[*b as usize];
            }
            let tmp = *s;
            for c in 0..4 {
                for r in 0..4 {
                    s[c * 4 + r] = tmp[((c + r) % 4) * 4 + r];
                }
            }
            if round < 10 {
                for c in 0..4 {
                    let (a0, a1, a2, a3) = (s[c * 4], s[c * 4 + 1], s[c * 4 + 2], s[c * 4 + 3]);
                    s[c * 4] = a2 ^ a3 ^ a1 ^ xtime(a0 ^ a1);
                    s[c * 4 + 1] = a0 ^ a3 ^ a2 ^ xtime(a1 ^ a2);
                    s[c * 4 + 2] = a0 ^ a1 ^ a3 ^ xtime(a2 ^ a3);
                    s[c * 4 + 3] = a2 ^ a0 ^ a1 ^ xtime(a3 ^ a0);
                }
            }
            add(s, round);
        }
    }

    fn ctr(data: &mut [u8], counter: &[u8], rk: &[u32; 44], sbox: &[u8]) {
        let mut n = u32::from_be_bytes([counter[12], counter[13], counter[14], counter[15]]);
        for chunk in data.chunks_mut(16) {
            let mut block = [0u8; 16];
            block[..12].copy_from_slice(&counter[..12]);
            block[12..].copy_from_slice(&n.to_be_bytes());
            encrypt_block(&mut block, rk, sbox);
            chunk.iter_mut().zip(block).for_each(|(d, k)| *d ^= k);
            n = n.wrapping_add(1);
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Nioh,
        Nioh3,
        WoLong,
        FatalFrame2,
        StrangerOfParadise,
    }

    impl Kind {
        pub fn name(self) -> &'static str {
            match self {
                Kind::Nioh => "Nioh / Nioh 2",
                Kind::Nioh3 => "Nioh 3",
                Kind::WoLong => "Wo Long: Fallen Dynasty",
                Kind::FatalFrame2 => "Fatal Frame II Remake",
                Kind::StrangerOfParadise => "Stranger of Paradise",
            }
        }
        fn header(self) -> usize {
            match self {
                Kind::Nioh => 0x148,
                Kind::Nioh3 => 0x158,
                _ => 0x100,
            }
        }
        fn key_offsets(self) -> [usize; 4] {
            if self == Kind::Nioh3 {
                [0x49, 0x59, 0x69, 0x79]
            } else {
                [0x40, 0x50, 0x60, 0x70]
            }
        }
        fn json_at(self) -> usize {
            if self == Kind::FatalFrame2 { 0x110 } else { 0x108 }
        }
        fn sums(self) -> (usize, usize) {
            if self == Kind::FatalFrame2 { (0x50, 0x70) } else { (0x3C, 0x5C) }
        }
    }

    fn header_crypt(h: &mut [u8]) {
        let t = t();
        ctr(h, &t.hs1, &expand(&t.hk1, &t.sbox), &t.sbox);
        ctr(h, &t.hs2, &expand(&t.hk2, &t.sbox), &t.sbox);
    }

    fn nioh_decrypt(kind: Kind, plain: &mut [u8]) {
        let t = t();
        let (h, data) = plain.split_at_mut(kind.header());
        let [k1, s1, k2, s2] = kind.key_offsets();
        let rk0 = expand(&t.dk0, &t.sbox);
        ctr(&mut h[k1..k1 + 16], &t.ds0, &rk0, &t.sbox);
        ctr(&mut h[s1..s1 + 16], &t.ds0, &rk0, &t.sbox);
        let rk1 = expand(&h[k1..k1 + 16], &t.sbox);
        let state1 = h[s1..s1 + 16].to_vec();
        ctr(&mut h[k2..k2 + 16], &state1, &rk1, &t.sbox);
        ctr(&mut h[s2..s2 + 16], &state1, &rk1, &t.sbox);
        let rk2 = expand(&h[k2..k2 + 16], &t.sbox);
        ctr(data, &h[s2..s2 + 16], &rk2, &t.sbox);
        ctr(data, &state1, &rk1, &t.sbox);
    }

    fn nioh_encrypt(kind: Kind, plain: &mut [u8]) {
        let t = t();
        let (h, data) = plain.split_at_mut(kind.header());
        let [k1, s1, k2, s2] = kind.key_offsets();
        let rk1 = expand(&h[k1..k1 + 16], &t.sbox);
        let rk2 = expand(&h[k2..k2 + 16], &t.sbox);
        let state1 = h[s1..s1 + 16].to_vec();
        ctr(data, &h[s2..s2 + 16], &rk2, &t.sbox);
        ctr(data, &state1, &rk1, &t.sbox);
        ctr(&mut h[k2..k2 + 16], &state1, &rk1, &t.sbox);
        ctr(&mut h[s2..s2 + 16], &state1, &rk1, &t.sbox);
        let rk0 = expand(&t.dk0, &t.sbox);
        ctr(&mut h[k1..k1 + 16], &t.ds0, &rk0, &t.sbox);
        ctr(&mut h[s1..s1 + 16], &t.ds0, &rk0, &t.sbox);
        header_crypt(h);
    }

    const SEQ: [usize; 7] = [1, 2, 3, 0, 1, 2, 3];
    fn rd(tbl: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([tbl[off], tbl[off + 1], tbl[off + 2], tbl[off + 3]])
    }
    fn byte_at(x: u32, n: u32) -> usize {
        ((x >> (8 * n)) & 0xFF) as usize
    }

    fn wl_decrypt(data: &mut [u8]) {
        let t = t();
        let (d0, d1) = (&t.d0[..], &t.d1[..]);
        let u = |base: usize, k: usize| rd(d0, base + 4 * k);
        let mut c: [u32; 4] = std::array::from_fn(|i| rd(&t.wl_iv, 4 * i));
        for blk in data.chunks_exact_mut(16) {
            let orig: [u32; 4] = std::array::from_fn(|i| rd(blk, 4 * i));
            let mut a: [u32; 4] = std::array::from_fn(|i| orig[i] ^ rd(d1, 4 * i));
            let mut bb = [0u32; 4];
            for i in 0..4 {
                bb[i] = rd(d1, 4 * (4 + i))
                    ^ u(1, 2 * byte_at(a[SEQ[i + 2]], 1))
                    ^ u(2, 2 * byte_at(a[SEQ[i + 1]], 2))
                    ^ u(3, 2 * byte_at(a[SEQ[i]], 3))
                    ^ u(4, 2 * byte_at(a[SEQ[i + 3]], 0));
            }
            for i in 0..4 {
                for j in 0..4 {
                    a[j] = rd(d1, 32 + 4 * (i * 8 + SEQ[j + 3]))
                        ^ u(1, 2 * byte_at(bb[SEQ[j + 2]], 2))
                        ^ u(2, 2 * byte_at(bb[SEQ[j + 1]], 1))
                        ^ u(3, 2 * byte_at(bb[SEQ[j]], 0))
                        ^ u(4, 2 * byte_at(bb[SEQ[j + 3]], 3));
                }
                for j in 0..4 {
                    bb[j] = rd(d1, 32 + 4 * (i * 8 + SEQ[j + 3] + 4))
                        ^ u(1, 2 * byte_at(a[SEQ[j + 2]], 2))
                        ^ u(2, 2 * byte_at(a[SEQ[j + 1]], 1))
                        ^ u(3, 2 * byte_at(a[SEQ[j]], 0))
                        ^ u(4, 2 * byte_at(a[SEQ[j + 3]], 3));
                }
            }
            for i in 0..4 {
                let bytes = [
                    d0[8 * byte_at(bb[SEQ[i + 3]], 3)],
                    d0[8 * byte_at(bb[SEQ[i + 2]], 2)],
                    d0[8 * byte_at(bb[SEQ[i + 1]], 1)],
                    d0[8 * byte_at(bb[SEQ[i]], 0)],
                ];
                a[i] = u32::from_le_bytes(bytes) ^ rd(d1, 160 + 4 * i) ^ c[i];
            }
            c = orig;
            for i in 0..4 {
                blk[4 * i..4 * i + 4].copy_from_slice(&a[i].to_le_bytes());
            }
        }
    }

    fn wl_encrypt(data: &mut [u8]) {
        let t = t();
        let (e0, e1) = (&t.e0[..], &t.e1[..]);
        let u = |base: usize, k: usize| rd(e0, base + 4 * k);
        let mut c: [u32; 4] = std::array::from_fn(|i| rd(&t.wl_iv, 4 * i));
        for blk in data.chunks_exact_mut(16) {
            let mut a: [u32; 4] = std::array::from_fn(|i| rd(blk, 4 * i) ^ c[i] ^ rd(e1, 4 * i));
            let mut bb = [0u32; 4];
            for i in 0..4 {
                bb[i] = rd(e1, 4 * (4 + i))
                    ^ u(1, 2 * byte_at(a[SEQ[i]], 1))
                    ^ u(2, 2 * byte_at(a[SEQ[i + 1]], 2))
                    ^ u(3, 2 * byte_at(a[SEQ[i + 2]], 3))
                    ^ u(4, 2 * byte_at(a[SEQ[i + 3]], 0));
            }
            for i in 0..4 {
                for j in 0..4 {
                    a[j] = rd(e1, 32 + 4 * (i * 8 + SEQ[j]))
                        ^ u(1, 2 * byte_at(bb[SEQ[j + 1]], 2))
                        ^ u(2, 2 * byte_at(bb[SEQ[j + 2]], 1))
                        ^ u(3, 2 * byte_at(bb[SEQ[j + 3]], 0))
                        ^ u(4, 2 * byte_at(bb[SEQ[j]], 3));
                }
                for j in 0..4 {
                    bb[j] = rd(e1, 32 + 4 * (i * 8 + SEQ[j + 3] + 4))
                        ^ u(1, 2 * byte_at(a[SEQ[j + 3]], 2))
                        ^ u(2, 2 * byte_at(a[SEQ[j]], 1))
                        ^ u(3, 2 * byte_at(a[SEQ[j + 1]], 0))
                        ^ u(4, 2 * byte_at(a[SEQ[j + 2]], 3));
                }
            }
            for i in 0..4 {
                let bytes = [
                    e0[1 + 8 * byte_at(bb[SEQ[i + 3]], 3)],
                    e0[1 + 8 * byte_at(bb[SEQ[i]], 2)],
                    e0[1 + 8 * byte_at(bb[SEQ[i + 1]], 1)],
                    e0[1 + 8 * byte_at(bb[SEQ[i + 2]], 0)],
                ];
                c[i] = u32::from_le_bytes(bytes) ^ rd(e1, 160 + 4 * i);
                blk[4 * i..4 * i + 4].copy_from_slice(&c[i].to_le_bytes());
            }
        }
    }

    fn wl_sum(out: &mut [u8], data: &[u8]) {
        let tc = &t().c;
        let add = |out: &mut [u8], p: usize, x: u8| {
            let v = x as u32 + out[p] as u32 + ((out[p + 1] as u32) << 8);
            out[p] = v as u8;
            out[p + 1] = (v >> 8) as u8;
        };
        for (i, &x) in data.iter().enumerate() {
            add(out, 0, x);
            add(out, 2 * ((i >> 2) & 1) + 2, x);
            add(out, 2 * (i & 3) + 6, x);
        }
        for i in 0..31 {
            out[i + 1] = out[i + 1].wrapping_add((2 * i as u8).wrapping_add(out[i]));
        }
        for i in 0..32 {
            out[i] = tc[32 + out[i] as usize].wrapping_add(tc[i]);
        }
    }

    fn wl_sums(kind: Kind, plain: &mut [u8]) {
        let (ds, hs) = kind.sums();
        let (h, data) = plain.split_at_mut(0x100);
        h[ds..ds + 32].fill(0);
        wl_sum(&mut h[ds..ds + 32], data);
        h[hs..hs + 32].fill(0);
        let mut s = [0u8; 32];
        wl_sum(&mut s, h);
        h[hs..hs + 32].copy_from_slice(&s);
    }

    fn header_sum_ok(kind: Kind, plain: &[u8]) -> bool {
        let (_, hs) = kind.sums();
        let mut h = plain[..0x100].to_vec();
        h[hs..hs + 32].fill(0);
        let mut s = [0u8; 32];
        wl_sum(&mut s, &h);
        s[..] == plain[hs..hs + 32]
    }

    fn sop_key() -> ([u8; 16], [u8; 16]) {
        let (k, iv) = (b64(SOP_KEY), b64(SOP_IV));
        (k.try_into().unwrap_or([0; 16]), iv.try_into().unwrap_or([0; 16]))
    }

    fn magic(d: &[u8]) -> bool {
        [&b"NIOHUSR"[..], b"NIOHSYS", b"RNNUSR", b"RNNSYS", b"WLNUSR", b"WLNSYS"]
            .iter()
            .any(|m| d.starts_with(m))
    }

    pub fn open(d: &[u8]) -> Option<(Kind, Vec<u8>)> {
        if d.len() < 0x200 {
            return None;
        }
        if d.starts_with(b"WLNUSR") || d.starts_with(b"WLNSYS") {
            if d[8..16] == d[0x100..0x108] {
                return None;
            }
            let mut plain = d.to_vec();
            wl_decrypt(&mut plain[0x100..]);
            if plain[8..16] != plain[0x100..0x108] {
                return None;
            }
            let kind = match (plain[0x108] == b'{', plain[0x110] == b'{') {
                (true, false) => Kind::WoLong,
                (false, true) => Kind::FatalFrame2,
                _ => [Kind::WoLong, Kind::FatalFrame2]
                    .into_iter()
                    .find(|&k| header_sum_ok(k, &plain))?,
            };
            return Some((kind, plain));
        }
        if magic(d) {
            return None;
        }
        let mut h = d[..0x158].to_vec();
        header_crypt(&mut h);
        let kind = if h.starts_with(b"NIOHUSR") || h.starts_with(b"NIOHSYS") {
            Some(Kind::Nioh)
        } else if h.starts_with(b"RNNUSR") || h.starts_with(b"RNNSYS") {
            Some(Kind::Nioh3)
        } else {
            None
        };
        if let Some(kind) = kind {
            let mut plain = d.to_vec();
            header_crypt(&mut plain[..kind.header()]);
            nioh_decrypt(kind, &mut plain);
            return Some((kind, plain));
        }
        if d.len() % 16 == 0 {
            let (k, iv) = sop_key();
            let mut first = d[..16].to_vec();
            cbc::Decryptor::<aes::Aes128>::new(&k.into(), &iv.into())
                .decrypt_padded_mut::<NoPadding>(&mut first)
                .ok()?;
            if first.starts_with(b"RNNUSR") || first.starts_with(b"RNNSYS") {
                let mut plain = d.to_vec();
                cbc::Decryptor::<aes::Aes128>::new(&k.into(), &iv.into())
                    .decrypt_padded_mut::<NoPadding>(&mut plain)
                    .ok()?;
                return Some((Kind::StrangerOfParadise, plain));
            }
        }
        None
    }

    pub fn content(kind: Kind, plain: &[u8]) -> Vec<u8> {
        match kind {
            Kind::WoLong | Kind::FatalFrame2 => {
                let d = &plain[kind.json_at()..];
                let mut it = serde_json::Deserializer::from_slice(d).into_iter::<serde_json::Value>();
                if let Some(Ok(_)) = it.next() {
                    return d[..it.byte_offset()].to_vec();
                }
                let end = match d.iter().position(|&x| x == 0) {
                    Some(z) if z > 0 && d[z - 1] == b'}' => z,
                    _ => d.iter().rposition(|&x| x == b'}').map_or(0, |p| p + 1),
                };
                d[..end].to_vec()
            }
            _ => plain[kind.header()..].to_vec(),
        }
    }

    pub fn close(kind: Kind, plain: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
        let mut p = plain.to_vec();
        match kind {
            Kind::WoLong | Kind::FatalFrame2 => {
                let room = &mut p[kind.json_at()..];
                if data.len() > room.len() {
                    return Err(format!(
                        "Les données éditées dépassent de {} octets la capacité Katana",
                        data.len() - room.len()
                    ));
                }
                room.fill(0);
                room[..data.len()].copy_from_slice(data);
                wl_sums(kind, &mut p);
                wl_encrypt(&mut p[0x100..]);
            }
            Kind::Nioh | Kind::Nioh3 => {
                if data.len() != p.len() - kind.header() {
                    return Err("La taille de la sauvegarde Nioh ne peut pas changer".into());
                }
                p[kind.header()..].copy_from_slice(data);
                nioh_encrypt(kind, &mut p);
            }
            Kind::StrangerOfParadise => {
                if data.len() != p.len() - 0x100 {
                    return Err("La taille de la sauvegarde SoP ne peut pas changer".into());
                }
                p[0x100..].copy_from_slice(data);
                let (k, iv) = sop_key();
                let n = p.len();
                cbc::Encryptor::<aes::Aes128>::new(&k.into(), &iv.into())
                    .encrypt_padded_mut::<NoPadding>(&mut p, n)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(p)
    }
}

// ------------------------------------------------------------------ Koei (DW8XL, PW3, PW4, P5S)
pub mod koei {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Game {
        Dw8xl,
        Pw3,
        Pw4,
        P5s,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Wrap {
        pub game: Game,
        pub seed: u32,
    }

    const DW8_SIZE: usize = 0xb7f49;
    const PW3_SIZE: usize = 0x135d04;
    const PW4_SIZE: usize = 0x27161C;
    const P5S_SIZE: usize = 0x55DEA0;
    const DW8_INNER: u32 = 0x1310_0200;
    const P5S_MASK: u32 = (1 << 24) - 1;
    const P5S_MUL: u32 = 0x41C6_4E6D;
    const PW4_PROFILE: (usize, usize) = (0x6B3C, 0x106DC);
    const PW4_COINS: (usize, usize) = (0xB8908, 0x19480);

    fn word_sum(d: &[u8]) -> u16 {
        let mut s = 0u32;
        for c in d.chunks(2) {
            s = s.wrapping_add(c[0] as u32);
            if c.len() > 1 {
                s = s.wrapping_add((c[1] as u32) << 8);
            }
        }
        s as u16
    }

    fn step(s: u32) -> u32 {
        s.wrapping_mul(0x5b1a_7851).wrapping_add(0xce4e)
    }

    fn word_cipher(d: &[u8], mut seed: u32, steps: usize) -> Vec<u8> {
        let mut out = d.to_vec();
        for c in out.chunks_exact_mut(4) {
            for _ in 0..steps {
                seed = step(seed);
            }
            let v = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) ^ seed;
            c.copy_from_slice(&v.to_le_bytes());
        }
        out
    }

    fn byte_cipher(d: &[u8], mut seed: u32) -> Vec<u8> {
        d.iter()
            .map(|b| {
                seed = seed.wrapping_mul(0x41c6_4e6d).wrapping_add(0x3039);
                b ^ ((seed >> 16) & 0xff) as u8
            })
            .collect()
    }

    fn byte_sum(d: &[u8]) -> u8 {
        d.iter().fold(0u8, |a, b| a.wrapping_add(*b))
    }

    fn mix(s: u32) -> u32 {
        step(step(step(s)))
    }

    fn p5s_xor(d: &[u8], mut s: u32) -> Vec<u8> {
        d.iter()
            .map(|b| {
                s = P5S_MUL.wrapping_mul(s).wrapping_add(12345) & P5S_MASK;
                b ^ ((s >> 16) & 0xff) as u8
            })
            .collect()
    }

    fn p5s_state(raw: &[u8]) -> Option<u32> {
        let known = [0x00u8, 0x20, 0x01, 0x20];
        let masks: Vec<u32> = (0..4).map(|i| (raw[i] ^ known[i]) as u32).collect();
        let mut inv = 1u32;
        for _ in 0..5 {
            inv = inv.wrapping_mul(2u32.wrapping_sub(P5S_MUL.wrapping_mul(inv)));
        }
        inv &= P5S_MASK;
        let mut found = None;
        for low in 0..(1u32 << 16) {
            let first = (masks[0] << 16) | low;
            let mut t = first;
            if masks[1..].iter().all(|m| {
                t = P5S_MUL.wrapping_mul(t).wrapping_add(12345) & P5S_MASK;
                (t >> 16) & 0xff == *m
            }) {
                let start = first.wrapping_sub(12345).wrapping_mul(inv) & P5S_MASK;
                if found.replace(start).is_some() {
                    return None;
                }
            }
        }
        found
    }

    fn u32_at(d: &[u8], at: usize) -> u32 {
        d.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn pw4_sum(d: &[u8], (head, size): (usize, usize)) -> u32 {
        d[head + 0x80..head + size]
            .iter()
            .fold(0u32, |a, b| a.wrapping_add(*b as u32))
            & 0x7fff_ffff
    }

    fn pw4_block_ok(d: &[u8], (head, size): (usize, usize)) -> bool {
        d.len() >= head + size && u32_at(d, head + 4) as usize == size && u32_at(d, head) == pw4_sum(d, (head, size))
    }

    fn pw4_fix(d: &mut [u8]) {
        for blk in [PW4_PROFILE, PW4_COINS] {
            if d.len() >= blk.0 + blk.1 {
                let c = pw4_sum(d, blk);
                d[blk.0..blk.0 + 4].copy_from_slice(&c.to_le_bytes());
            }
        }
    }

    fn p5s_fix(d: &mut [u8]) {
        let n = d.len();
        if n > 4 {
            d[n - 4] = byte_sum(&d[..n - 4]);
        }
    }

    pub fn unpack(raw: &[u8]) -> Option<(Wrap, Vec<u8>)> {
        let head = |len: usize| -> Option<(u16, u32)> {
            (raw.len() == len).then(|| {
                (
                    u16::from_le_bytes([raw[0], raw[1]]),
                    u16::from_le_bytes([raw[2], raw[3]]) as u32,
                )
            })
        };
        match raw.len() {
            PW3_SIZE => {
                let (ck, seed) = head(PW3_SIZE)?;
                let p = word_cipher(&raw[4..], seed, 3);
                (word_sum(&p) == ck && p.starts_with(b"ONE PIECE: PIRATE WARRIORS 3\0"))
                    .then_some((Wrap { game: Game::Pw3, seed }, p))
            }
            DW8_SIZE => {
                let (ck, seed) = head(DW8_SIZE)?;
                let inner = word_cipher(&raw[4..DW8_SIZE - 1], seed, 3);
                if word_sum(&inner) != ck {
                    return None;
                }
                let p = byte_cipher(&inner, DW8_INNER);
                let tail = raw[DW8_SIZE - 1] ^ (mix(seed) & 0xff) as u8;
                (byte_sum(&p) == tail
                    && (p.starts_with(&[0xf0, 0x02, 0x10, 0x13, 0x09]) || p.starts_with(&[0xf0, 0x27, 0x02, 0x19, 0x09])))
                    .then_some((Wrap { game: Game::Dw8xl, seed }, p))
            }
            PW4_SIZE => {
                let (ck, seed) = head(PW4_SIZE)?;
                let p = word_cipher(&raw[4..], seed, 1);
                (word_sum(&p) == ck && pw4_block_ok(&p, PW4_PROFILE) && pw4_block_ok(&p, PW4_COINS))
                    .then_some((Wrap { game: Game::Pw4, seed }, p))
            }
            P5S_SIZE => {
                let state = p5s_state(raw)?;
                let n = raw.len();
                let mut p = p5s_xor(&raw[..n - 4], state);
                p.extend_from_slice(&raw[n - 4..]);
                (p[n - 4] == byte_sum(&p[..n - 4])
                    && p.starts_with(&[0x00, 0x20, 0x01, 0x20])
                    && p[n - 3..] == [0, 0, 0])
                    .then_some((
                        Wrap {
                            game: Game::P5s,
                            seed: state,
                        },
                        p,
                    ))
            }
            _ => None,
        }
    }

    pub fn pack(w: &Wrap, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut p = plain.to_vec();
        Ok(match w.game {
            Game::Pw3 => {
                let mut out = word_sum(&p).to_le_bytes().to_vec();
                out.extend_from_slice(&(w.seed as u16).to_le_bytes());
                out.extend(word_cipher(&p, w.seed, 3));
                out
            }
            Game::Dw8xl => {
                let inner = byte_cipher(&p, DW8_INNER);
                let mut out = word_sum(&inner).to_le_bytes().to_vec();
                out.extend_from_slice(&(w.seed as u16).to_le_bytes());
                out.extend(word_cipher(&inner, w.seed, 3));
                out.push(byte_sum(&p) ^ (mix(w.seed) & 0xff) as u8);
                out
            }
            Game::Pw4 => {
                pw4_fix(&mut p);
                let mut out = word_sum(&p).to_le_bytes().to_vec();
                out.extend_from_slice(&(w.seed as u16).to_le_bytes());
                out.extend(word_cipher(&p, w.seed, 1));
                out
            }
            Game::P5s => {
                p5s_fix(&mut p);
                let n = p.len();
                let mut out = p5s_xor(&p[..n - 4], w.seed);
                out.extend_from_slice(&p[n - 4..]);
                out
            }
        })
    }
}

// ------------------------------------------------------------------ Attack on Titan 1 & 2
pub mod aot {
    const SIZE1: usize = 0x000B_BE20;
    const SIZE2: usize = 0x0038_461C;
    const P: usize = 4;

    fn w16(d: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([d[at], d[at + 1]])
    }
    fn w32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
    }
    fn stream(body: &mut [u8], seed: u32, advances: usize) {
        let mut st = seed;
        for c in body.chunks_exact_mut(4) {
            for _ in 0..advances {
                st = st.wrapping_mul(0x5B1A_7851).wrapping_add(0xCE4E);
            }
            let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) ^ st;
            c.copy_from_slice(&w.to_le_bytes());
        }
    }
    fn word_sum(body: &[u8]) -> u16 {
        body.chunks_exact(2)
            .fold(0u16, |a, c| a.wrapping_add(u16::from_le_bytes([c[0], c[1]])))
    }
    fn advances(len: usize) -> Option<usize> {
        match len {
            SIZE1 => Some(3),
            SIZE2 => Some(1),
            _ => None,
        }
    }
    fn figures_agree(p: &[u8], first: bool) -> bool {
        let text: String = if first {
            p[P + 0x200..P + 0x240]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .filter_map(|u| char::from_u32(u32::from(u)))
                .collect()
        } else {
            p[P..P + 0x40]
                .iter()
                .take_while(|&&b| b != 0)
                .map(|&b| b as char)
                .collect()
        };
        if !text.chars().all(|c| c.is_ascii_digit() || c == ' ') {
            return false;
        }
        let mut nums: Vec<u32> = text.split_whitespace().filter_map(|t| t.parse().ok()).collect();
        if first && nums.len() == 7 {
            nums.remove(0);
        }
        nums.len() >= 5 && nums.iter().take(5).enumerate().all(|(i, &n)| w32(p, P + 0x604 + 4 * i) == n)
    }

    pub fn unpack(d: &[u8]) -> Option<(bool, u16, Vec<u8>)> {
        let adv = advances(d.len())?;
        let mut p = d[P..].to_vec();
        let seed = w16(d, 2);
        stream(&mut p, u32::from(seed), adv);
        let first = d.len() == SIZE1;
        let mut full = d[..P].to_vec();
        full.extend_from_slice(&p);
        (word_sum(&p) == w16(d, 0) && figures_agree(&full, first)).then_some((first, seed, p))
    }

    pub fn pack(first: bool, seed: u16, plain_body: &[u8]) -> Result<Vec<u8>, String> {
        let adv = if first { 3 } else { 1 };
        let expected = if first { SIZE1 - P } else { SIZE2 - P };
        if plain_body.len() != expected {
            return Err("La taille de la sauvegarde AOT ne peut pas changer".into());
        }
        let ck = word_sum(plain_body);
        let mut out = Vec::with_capacity(P + plain_body.len());
        out.extend_from_slice(&ck.to_le_bytes());
        out.extend_from_slice(&seed.to_le_bytes());
        out.extend_from_slice(plain_body);
        stream(&mut out[P..], u32::from(seed), adv);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Attack on Titan 3 (A.O.T. 3)
pub mod aot3 {
    use crate::decoders::aot3_tables::{IV, TAIL};
    use aes::cipher::generic_array::GenericArray;
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use aes::Aes256;

    const KEY: [u8; 32] = [
        0xf2, 0xd7, 0xe4, 0xcf, 0x17, 0xe3, 0x27, 0xde, 0x9f, 0x15, 0xe0, 0xc5, 0x54, 0x0f, 0xe7, 0xad,
        0x26, 0x4a, 0x66, 0x49, 0xcc, 0xae, 0xdc, 0xbe, 0xa7, 0x2b, 0x03, 0x67, 0x23, 0x6b, 0xa8, 0xaf,
    ];
    const TAGS: [&[u8; 4]; 23] = [
        b"SISU", b"KYOU", b"CHUU", b"KURI", b"HIBI", b"MOTI", b"HEKI", b"PURE", b"SEBU", b"UNEI", b"TUUJ", b"MORI",
        b"HEIG", b"ISEK", b"SIGA", b"TORO", b"YAMA", b"SITI", b"MSBI", b"DOTE", b"MONO", b"IYOU", b"YUZA",
    ];

    fn cipher() -> Aes256 {
        Aes256::new(GenericArray::from_slice(&KEY))
    }

    fn tail_decrypt(input: &[u8], prev: &[u8]) -> Vec<u8> {
        let mut c = prev[0] as usize;
        let mut out = Vec::with_capacity(input.len());
        for (j, b) in input.iter().enumerate() {
            out.push(b ^ TAIL[c % 19][j] ^ prev[j]);
            c = *b as usize;
        }
        out
    }

    fn tail_encrypt(input: &[u8], prev: &[u8]) -> Vec<u8> {
        let mut c = prev[0] as usize;
        let mut out = Vec::with_capacity(input.len());
        for (j, b) in input.iter().enumerate() {
            let o = b ^ prev[j] ^ TAIL[c % 19][j];
            out.push(o);
            c = o as usize;
        }
        out
    }

    pub fn tag_index(d: &[u8]) -> Option<usize> {
        if d.len() < 12 || d[4..8] != 2u32.to_le_bytes() {
            return None;
        }
        TAGS.iter().position(|t| d[..4] == t[..])
    }

    pub fn decrypt(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
        let idx = tag_index(d)?;
        let len_bytes = tail_decrypt(&d[8..12], &IV[idx]);
        let len = u32::from_le_bytes(len_bytes.try_into().ok()?) as usize;
        let end = len.checked_add(12)?;
        if len < 2 || end > d.len() {
            return None;
        }
        let body = &d[12..end];
        let iv = IV[(len + 1) & 0xff];
        let n = len / 16;
        let aes = cipher();
        let mut out = Vec::with_capacity(len);
        let mut prev = iv;
        for i in 0..n {
            let mut block = GenericArray::clone_from_slice(&body[i * 16..i * 16 + 16]);
            aes.decrypt_block(&mut block);
            for (b, p) in block.iter().zip(prev.iter()) {
                out.push(b ^ p);
            }
            prev.copy_from_slice(&body[i * 16..i * 16 + 16]);
        }
        out.extend(tail_decrypt(&body[n * 16..], &prev));
        Some((idx, d.len(), out))
    }

    pub fn encrypt(tag: usize, plain: &[u8], size: usize) -> Result<Vec<u8>, String> {
        let len = plain.len();
        if len.checked_add(12).is_none_or(|n| n > size) {
            return Err("Les données dépassent la taille du conteneur AOT3".into());
        }
        let aes = cipher();
        let mut prev = IV[(len + 1) & 0xff];
        let n = len / 16;
        let mut body = Vec::with_capacity(len);
        for i in 0..n {
            let mut block = [0u8; 16];
            for j in 0..16 {
                block[j] = plain[i * 16 + j] ^ prev[j];
            }
            let mut g = GenericArray::from(block);
            aes.encrypt_block(&mut g);
            prev.copy_from_slice(&g);
            body.extend_from_slice(&g);
        }
        body.extend(tail_encrypt(&plain[n * 16..], &prev));
        let mut out = Vec::with_capacity(size);
        out.extend_from_slice(TAGS[tag]);
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend(tail_encrypt(&(len as u32).to_le_bytes(), &IV[tag]));
        out.extend_from_slice(&body);
        out.resize(size, 0);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Warriors Orochi 4
pub mod wo4 {
    use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};

    const SIZE: usize = 927_576;
    const SYS: usize = 0x6E734;
    const MARK: &[u8; 16] = b"FingerPrint01234";

    fn key_iv(block: u32, seed: u32) -> ([u8; 16], [u8; 16]) {
        let mut x = f64::from(block + 1) * 0.5 * 0.5;
        for _ in 0..10 {
            x = (3.66 * x) * (1.0 - x);
        }
        let mut s = (x.to_bits() & 0xFFFF_FFFF) as u32;
        let mut key = [0u8; 16];
        for k in &mut key {
            s = s.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
            *k = (s >> 24) as u8;
        }
        let mut t = seed;
        let mut iv = [0u8; 16];
        for v in &mut iv {
            t = t.wrapping_mul(0x015A_4E35).wrapping_add(1);
            *v = (t >> 16) as u8;
        }
        (key, iv)
    }

    fn le32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
    }

    fn blocks() -> [(u32, usize, usize); 2] {
        [(1, 0, SYS), (0, SYS, SIZE)]
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() != SIZE {
            return None;
        }
        let mut p = d.to_vec();
        for (idx, a, b) in blocks() {
            let seed = le32(d, b - 4);
            let (k, iv) = key_iv(idx, seed);
            cbc::Decryptor::<aes::Aes128>::new(&k.into(), &iv.into())
                .decrypt_padded_mut::<NoPadding>(&mut p[a..b - 4])
                .ok()?;
            if &p[b - 20..b - 4] != MARK {
                return None;
            }
        }
        (matches!(le32(&p, 0), 20_180_720 | 20_191_201 | 20_200_101) && le32(&p, 4) == 0 && le32(&p, 8) == 0)
            .then_some(p)
    }

    pub fn pack(p: &[u8]) -> Result<Vec<u8>, String> {
        if p.len() != SIZE {
            return Err("La taille de la sauvegarde WO4 ne peut pas changer".into());
        }
        let mut out = p.to_vec();
        for (idx, a, b) in blocks() {
            let seed = le32(&out, b - 4);
            let (k, iv) = key_iv(idx, seed);
            let n = b - 4 - a;
            cbc::Encryptor::<aes::Aes128>::new(&k.into(), &iv.into())
                .encrypt_padded_mut::<NoPadding>(&mut out[a..b - 4], n)
                .map_err(|e| e.to_string())?;
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Warriors All-Stars
pub mod stars {
    use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};

    const SB: usize = 0x79B84;
    const LB: usize = 0x78E64;
    const SIZE: usize = SB + 9 * LB;
    const MARK: &[u8; 16] = b"FingerPrint01234";
    const REV: u32 = 0x1703_02F4;
    const SEEDS: [u32; 10] = [
        0x27C6_BAFB, 0xB3C7_CC4C, 0x8999_30C6, 0x7242_DA7E, 0x7731_8BB8, 0x9223_B091, 0x7E03_1D1B, 0x3743_9CE5,
        0xFF8F_999F, 0x3A21_1944,
    ];

    fn lcg16(seed: u32, mul: u32, inc: u32, shift: u32) -> [u8; 16] {
        let mut s = seed;
        let mut out = [0u8; 16];
        for b in &mut out {
            s = s.wrapping_mul(mul).wrapping_add(inc);
            *b = (s >> shift) as u8;
        }
        out
    }

    fn blocks() -> Vec<(usize, usize, usize)> {
        let mut v = vec![(9, 0, SB)];
        v.extend((0..9).map(|i| (i, SB + i * LB, SB + (i + 1) * LB)));
        v
    }

    fn le32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() != SIZE {
            return None;
        }
        let mut p = d.to_vec();
        for (k, a, b) in blocks() {
            let key = lcg16(SEEDS[k], 0x343FD, 0x269EC3, 24);
            let iv = lcg16(le32(d, b - 4), 0x015A_4E35, 1, 16);
            cbc::Decryptor::<aes::Aes128>::new(&key.into(), &iv.into())
                .decrypt_padded_mut::<NoPadding>(&mut p[a..b - 4])
                .ok()?;
            if &p[b - 20..b - 4] != MARK {
                return None;
            }
        }
        (le32(&p, 0) == REV).then_some(p)
    }

    pub fn pack(p: &[u8]) -> Result<Vec<u8>, String> {
        if p.len() != SIZE {
            return Err("La taille de la sauvegarde Warriors All-Stars ne peut pas changer".into());
        }
        let mut out = p.to_vec();
        for (k, a, b) in blocks() {
            let key = lcg16(SEEDS[k], 0x343FD, 0x269EC3, 24);
            let iv = lcg16(le32(&out, b - 4), 0x015A_4E35, 1, 16);
            let n = b - 4 - a;
            cbc::Encryptor::<aes::Aes128>::new(&key.into(), &iv.into())
                .encrypt_padded_mut::<NoPadding>(&mut out[a..b - 4], n)
                .map_err(|e| e.to_string())?;
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ Samurai Warriors 4-II
pub mod sw4ii {
    const SIZE: usize = 0xC8210;
    const CK: usize = 0x20C;
    const P: usize = 0x210;
    const SECTION_AT: [usize; 4] = [0x4, 0xA8, 0x104E, 0x5D86E];

    fn w16(d: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([d[at], d[at + 1]])
    }
    fn w32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
    }
    fn xor_stream(payload: &mut [u8], seed: u32) {
        let mut st = seed;
        for c in payload.chunks_exact_mut(4) {
            for _ in 0..3 {
                st = st.wrapping_mul(0x5B1A_7851).wrapping_add(0xCE4E);
            }
            let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) ^ st;
            c.copy_from_slice(&w.to_le_bytes());
        }
    }
    fn word_sum(p: &[u8]) -> u16 {
        p.chunks_exact(2)
            .fold(0u16, |a, c| a.wrapping_add(u16::from_le_bytes([c[0], c[1]])))
    }
    fn sections(pl: &[u8]) -> [u32; 4] {
        let bs = |a: usize, b: usize| pl[a..b].iter().fold(0u32, |s, &x| s.wrapping_add(u32::from(x)));
        let (a, b, c, d, e, f) = (
            bs(0x8, 0xA8),
            bs(0xAC, 0xA0C),
            bs(0xA0C, 0x104E),
            bs(0x1052, 0xCC36),
            bs(0xCC36, 0xD92E),
            bs(0xD92E, 0x5D86E),
        );
        let c1 = (d.wrapping_add(a).wrapping_mul(b).wrapping_add(e)) & 0x7FFF_FFFF;
        let c2 = (d.wrapping_add(f).wrapping_add(b).wrapping_mul(a)) & 0x7FFF_FFFF;
        let c3 = a.wrapping_add(b).wrapping_add(c).wrapping_add(d) & 0x7FFF_FFFF;
        let c4 = c1.wrapping_add(c2).wrapping_add(c3) & 0x7FFF_FFFF;
        [c1, c2, c3, c4]
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() != SIZE {
            return None;
        }
        let mut p = d.to_vec();
        let seed = u32::from(w16(d, CK + 2));
        xor_stream(&mut p[P..], seed);
        if word_sum(&p[P..]) != w16(d, CK) {
            return None;
        }
        let s = sections(&p[P..]);
        if SECTION_AT.iter().zip(s).any(|(&at, v)| w32(&p, P + at) != v) {
            return None;
        }
        (w32(&p, P) != 0 || w32(&p, P + 0x1052) != 0).then_some(p)
    }

    pub fn pack(p: &[u8]) -> Result<Vec<u8>, String> {
        if p.len() != SIZE {
            return Err("La taille de la sauvegarde SW4-II ne peut pas changer".into());
        }
        let mut out = p.to_vec();
        let s = sections(&out[P..]);
        for (&at, v) in SECTION_AT.iter().zip(s) {
            out[P + at..P + at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let ck = word_sum(&out[P..]);
        out[CK..CK + 2].copy_from_slice(&ck.to_le_bytes());
        let seed = u32::from(w16(&out, CK + 2));
        xor_stream(&mut out[P..], seed);
        Ok(out)
    }
}

// ------------------------------------------------------------------ Dynasty Warriors 7: Xtreme Legends Definitive Edition
pub mod dw7xl {
    const SIZE: usize = 0x72D23;
    const P: usize = 4;
    const MAGIC: [u8; 4] = [0x00, 0x02, 0x08, 0x11];

    fn w16(d: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([d[at], d[at + 1]])
    }

    fn stream(payload: &mut [u8], seed: u32) {
        let end = payload.len() - payload.len() % 4;
        let mut st = seed;
        for c in payload[..end].chunks_exact_mut(4) {
            for _ in 0..2 {
                st = st.wrapping_mul(0x5B1A_7851).wrapping_add(0xCE4E);
            }
            let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) ^ st;
            c.copy_from_slice(&w.to_le_bytes());
        }
        let mut t = seed & 0xFF;
        for b in &mut payload[end..] {
            t = (t.wrapping_mul(0x51).wrapping_add(0x4E)).wrapping_mul(0x51).wrapping_add(0x4E) & 0xFF;
            *b ^= t as u8;
        }
    }

    fn word_sum(p: &[u8]) -> u16 {
        p[..p.len() - 1]
            .chunks_exact(2)
            .fold(0u16, |a, c| a.wrapping_add(u16::from_le_bytes([c[0], c[1]])))
    }

    pub fn unpack(d: &[u8]) -> Option<Vec<u8>> {
        if d.len() != SIZE {
            return None;
        }
        let mut p = d.to_vec();
        stream(&mut p[P..], u32::from(w16(d, 2)));
        (word_sum(&p[P..]) == w16(d, 0) && p[P..P + 4] == MAGIC).then_some(p)
    }

    pub fn pack(p: &[u8]) -> Result<Vec<u8>, String> {
        if p.len() != SIZE {
            return Err("La taille de la sauvegarde Dynasty Warriors 7: XL ne peut pas changer".into());
        }
        let mut out = p.to_vec();
        let ck = word_sum(&out[P..]);
        out[..2].copy_from_slice(&ck.to_le_bytes());
        let seed = u32::from(w16(&out, 2));
        stream(&mut out[P..], seed);
        Ok(out)
    }
}
