//! A bounds-checked LZO1X decompressor, written for this editor from the published description of
//! the LZO1X stream (instruction bytes 0-15 literal runs or short matches depending on the state,
//! 16-31 far matches and the end marker, 32-63 medium matches, 64-255 near matches; the low two
//! bits of the last distance byte give 0-3 trailing literals).
//!
//! It never writes past `size` bytes, never reads past the input, refuses a match that reaches
//! before the start of the output, and returns `None` instead of panicking on any bad stream.

/// Unpacks `src` into exactly `size` bytes, or `None` when the stream is damaged, too short, too
/// long, or does not end with the end marker right after the last byte.
pub fn decompress(src: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(size.min(1 << 28));
    let mut ip = 0usize;
    // How many literals the previous instruction copied: 0, 1-3, or 4 for "four or more".
    let mut state: usize;

    let byte = |ip: &mut usize| -> Option<usize> {
        let b = *src.get(*ip)?;
        *ip += 1;
        Some(b as usize)
    };
    // A long length: each zero byte adds 255, then `base` and the next byte.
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
        if n > size - out.len() {
            return None;
        }
        let s = src.get(*ip..ip.checked_add(n)?)?;
        out.extend_from_slice(s);
        *ip += n;
        Some(())
    };
    let copy = |out: &mut Vec<u8>, dist: usize, n: usize| -> Option<()> {
        if dist == 0 || dist > out.len() || n > size - out.len() {
            return None;
        }
        let from = out.len() - dist;
        // Byte by byte: a match may overlap the bytes it is producing.
        for i in 0..n {
            let b = out[from + i];
            out.push(b);
        }
        Some(())
    };

    // A first byte above 17 is a literal run of (byte - 17).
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
                // The end marker: the output must be complete and the input used up.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut v = vec![];
        for i in 0..200_000u32 {
            v.extend_from_slice(match i % 7 {
                0 => b"actor\0",
                1 => &[0, 0, 0, 0],
                _ => b"wpn_ak74",
            });
            v.push((i.wrapping_mul(2_654_435_761) >> 24) as u8);
            if i % 1000 == 0 {
                v.extend(std::iter::repeat(0u8).take(70_000));
            }
        }
        v
    }

    #[test]
    fn unpacks_what_lzokay_packs() {
        for d in [sample(), vec![7u8], b"abc".to_vec(), vec![0u8; 100_000], (0..=255u8).cycle().take(5000).collect()] {
            let p = lzokay_native::compress(&d).unwrap();
            assert_eq!(decompress(&p, d.len()).as_deref(), Some(&d[..]));
            // A wrong size is refused, never padded or cut.
            assert!(decompress(&p, d.len() + 1).is_none());
            if !d.is_empty() {
                assert!(decompress(&p, d.len() - 1).is_none());
            }
        }
    }

    #[test]
    fn a_zero_run_bomb_stops_at_the_size() {
        // A literal run whose length is a long run of zero bytes (each worth 255).
        let mut bomb = vec![0u8];
        bomb.extend(std::iter::repeat(0u8).take(1 << 20));
        bomb.push(1);
        assert!(decompress(&bomb, 1000).is_none());
        // A match repeating one byte far beyond the size.
        let mut m = vec![18u8, b'x', 32];
        m.extend(std::iter::repeat(0u8).take(10_000));
        m.extend([1, 0, 0, 0x11, 0, 0]);
        assert!(decompress(&m, 64).is_none());
    }

    #[test]
    fn a_distance_before_the_start_is_refused() {
        // One literal, then a near match 9 bytes back.
        assert!(decompress(&[18, b'x', 0x40 | (0 << 2), 1, 0x11, 0, 0], 10).is_none());
        // A far match.
        assert!(decompress(&[18, b'x', 0x11, 0x04, 0x00, 0x11, 0, 0], 10).is_none());
    }

    #[test]
    fn a_cut_or_unterminated_stream_is_refused() {
        let d = sample();
        let p = lzokay_native::compress(&d).unwrap();
        for cut in [1, 2, 3, p.len() / 2] {
            assert!(decompress(&p[..p.len() - cut], d.len()).is_none());
        }
        assert!(decompress(&[], 0).is_none());
        let mut extra = p.clone();
        extra.push(0);
        assert!(decompress(&extra, d.len()).is_none());
    }
}
