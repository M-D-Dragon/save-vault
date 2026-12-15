//! Borderlands 4 item serials (`@Ug…`): what kind of gear an item is and its level, and the same
//! serial at another level.
//!
//! A serial is `@U` and a Base85 text (its own alphabet) of bytes whose bits are mirrored; the
//! bits are a 7-bit magic `0010000` and a stream of tokens, read most significant bit first:
//! `00` separator, `01` soft separator, `100` VarInt (4-bit groups, each with a "more" bit),
//! `110` VarBit (5-bit length, then that many bits), `101` part, `111` text. Each group or
//! value is stored with its bits reversed. The header before the first separator holds four
//! values: the gear kind, two more, and the level. The stream ends with a separator and fewer
//! than 8 zero bits.
//!
//! Layout and kind names from the bl4 project by monokrome (BSD-2-Clause).

/// The highest character and gear level since game version 1.10 (September 2026).
pub const MAX_LEVEL: i64 = 70;

const ALPHABET: &[u8; 85] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!#$%&()*+-;<=>?@^_`{/}~";

/// Gear kinds by the first header value (the game's category ids).
const KINDS: &[(u64, &str)] = &[
    (2, "Daedalus Pistol"),
    (3, "Jakobs Pistol"),
    (4, "Order Pistol"),
    (5, "Tediore Pistol"),
    (6, "Torgue Pistol"),
    (7, "Ripper Shotgun"),
    (8, "Daedalus Shotgun"),
    (9, "Jakobs Shotgun"),
    (10, "Maliwan Shotgun"),
    (11, "Tediore Shotgun"),
    (12, "Torgue Shotgun"),
    (13, "Daedalus Assault Rifle"),
    (14, "Tediore Assault Rifle"),
    (15, "Order Assault Rifle"),
    (16, "Vladof Sniper Rifle"),
    (17, "Torgue Assault Rifle"),
    (18, "Vladof Assault Rifle"),
    (19, "Ripper SMG"),
    (20, "Daedalus SMG"),
    (21, "Maliwan SMG"),
    (22, "Vladof SMG"),
    (23, "Ripper Sniper Rifle"),
    (24, "Jakobs Sniper Rifle"),
    (25, "Maliwan Sniper Rifle"),
    (26, "Order Sniper Rifle"),
    (27, "Jakobs Assault Rifle"),
    (243, "Repair Kit"),
    (245, "Grenade Gadget"),
    (246, "Shield"),
    (247, "Enhancement"),
    (248, "Energy Shield"),
    (253, "Shield Booster Pickup"),
    (254, "Class Mod Dark Siren"),
    (255, "Class Mod Paladin"),
    (256, "Class Mod Exo Soldier"),
    (259, "Class Mod Gravitar"),
    (261, "Torgue Repair Kit"),
    (263, "Maliwan Grenade Gadget"),
    (264, "Hyperion Enhancement"),
    (265, "Jakobs Repair Kit"),
    (266, "Maliwan Repair Kit"),
    (267, "Jakobs Grenade Gadget"),
    (268, "Jakobs Enhancement"),
    (269, "Vladof Repair Kit"),
    (270, "Daedalus Grenade Gadget"),
    (271, "Maliwan Enhancement"),
    (272, "Order Grenade Gadget"),
    (273, "Torgue Heavy Weapon"),
    (274, "Ripper Repair Kit"),
    (275, "Ripper Heavy Weapon"),
    (277, "Daedalus Repair Kit"),
    (278, "Ripper Grenade Gadget"),
    (279, "Maliwan Shield"),
    (280, "Terminal Gadget Barrier"),
    (281, "Order Enhancement"),
    (282, "Vladof Heavy Weapon"),
    (283, "Vladof Shield"),
    (284, "Atlas Enhancement"),
    (285, "Order Repair Kit"),
    (286, "CoV Enhancement"),
    (287, "Tediore Shield"),
    (288, "Turret Gadget"),
    (289, "Maliwan Heavy Weapon"),
    (290, "Tediore Repair Kit"),
    (291, "Vladof Grenade Gadget"),
    (292, "Tediore Enhancement"),
    (293, "Order Shield"),
    (294, "Terminal Gadget"),
    (295, "Terminal Gadget Combat"),
    (296, "Ripper Enhancement"),
    (297, "Terminal Gadget Healing"),
    (298, "Torgue Grenade Gadget"),
    (299, "Daedalus Enhancement"),
    (300, "Ripper Shield"),
    (301, "Hover Drive"),
    (303, "Torgue Enhancement"),
    (305, "Ripper Terminal Barrier"),
    (306, "Jakobs Shield"),
    (307, "Daedalus Terminal Combat"),
    (309, "Jakobs Terminal Combat"),
    (310, "Vladof Enhancement"),
    (311, "Tediore Grenade Gadget"),
    (312, "Daedalus Shield"),
    (318, "Maliwan Hover Drive"),
    (319, "Maliwan Terminal Healing"),
    (321, "Torgue Shield"),
    (322, "Order Terminal Healing"),
    (323, "Vladof Turret Gadget"),
    (325, "Tediore Terminal Barrier"),
    (326, "Order Turret Gadget"),
    (327, "Torgue Terminal Combat"),
    (328, "Vladof Terminal Barrier"),
    (334, "Jakobs Hover Drive"),
    (335, "Ripper Turret Gadget"),
    (341, "Torgue Hover Drive"),
    (347, "Tediore Hover Drive"),
    (353, "Ripper Hover Drive"),
    (359, "Vladof Hover Drive"),
    (360, "Daedalus Turret Gadget"),
    (366, "Daedalus Hover Drive"),
    (372, "Order Hover Drive"),
    (373, "Jakobs Turret Gadget"),
    (374, "Maliwan Turret Gadget"),
    (377, "Tediore Turret Gadget"),
    (378, "Torgue Turret Gadget"),
    (402, "Class Mod Corpohacker"),
    (404, "Class Mod Robodealer"),
    (507, "Pickup Cos Shieldbooster"),
];

fn b85_decode(s: &str) -> Option<Vec<u8>> {
    let mut look = [255u8; 256];
    for (i, c) in ALPHABET.iter().enumerate() {
        look[*c as usize] = i as u8;
    }
    let mut out = Vec::new();
    for chunk in s.as_bytes().chunks(5) {
        if chunk.len() == 1 {
            return None;
        }
        let mut v: u64 = 0;
        for c in chunk {
            let d = look[*c as usize];
            if d == 255 {
                return None;
            }
            v = v * 85 + d as u64;
        }
        for _ in chunk.len()..5 {
            v = v * 85 + 84;
        }
        if v > u32::MAX as u64 && chunk.len() == 5 {
            return None;
        }
        let n = if chunk.len() == 5 { 4 } else { chunk.len() - 1 };
        for k in 0..n {
            out.push((v >> (24 - 8 * k)) as u8);
        }
    }
    Some(out)
}

fn b85_encode(b: &[u8]) -> String {
    let mut s = String::new();
    for chunk in b.chunks(4) {
        let mut v: u64 = 0;
        for x in chunk {
            v = (v << 8) | *x as u64;
        }
        v <<= 8 * (4 - chunk.len());
        let mut cs = [0u8; 5];
        for k in (0..5).rev() {
            cs[k] = ALPHABET[(v % 85) as usize];
            v /= 85;
        }
        let n = if chunk.len() == 4 { 5 } else { chunk.len() + 1 };
        s.extend(cs[..n].iter().map(|c| *c as char));
    }
    s
}

fn rev(v: u64, w: usize) -> u64 {
    (0..w).fold(0, |r, i| if v >> i & 1 == 1 { r | 1 << (w - 1 - i) } else { r })
}

struct Reader<'a> {
    bits: &'a [bool],
    pos: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<u64> {
        let s = self.bits.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(s.iter().fold(0, |v, b| v << 1 | *b as u64))
    }
    fn varint(&mut self) -> Option<u64> {
        let mut v = 0;
        for k in 0..4 {
            v |= rev(self.take(4)?, 4) << (4 * k);
            if self.take(1)? == 0 {
                break;
            }
        }
        Some(v)
    }
    fn varbit(&mut self) -> Option<u64> {
        let n = rev(self.take(5)?, 5) as usize;
        if n == 0 {
            return Some(0);
        }
        Some(rev(self.take(n)?, n))
    }
    /// A part's values: none, one VarInt, or a list ending at `00`.
    fn part(&mut self) -> Option<()> {
        if self.varint()? > 1000 {
            return None;
        }
        if self.take(1)? == 1 {
            self.varint()?;
            self.take(3)?;
            return Some(());
        }
        if self.take(2)? != 0b01 {
            return Some(());
        }
        loop {
            let at = self.pos;
            let Some(p) = self.take(2) else { break };
            if p == 0 {
                break;
            }
            match p << 1 | self.take(1)? {
                0b100 => {
                    self.varint()?;
                }
                0b110 => {
                    self.varbit()?;
                }
                _ => {
                    self.pos = at;
                    break;
                }
            }
        }
        Some(())
    }
    fn text(&mut self) -> Option<()> {
        let n = self.varint()? as usize;
        if n > 128 {
            return None;
        }
        self.take(7 * n).map(|_| ())
    }
}

/// One serial, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Gear {
    /// The gear kind (category id).
    pub kind: u64,
    pub level: u64,
    bits: Vec<bool>,
    /// Where the level value sits (after its prefix), and whether it is a VarBit.
    level_at: (usize, usize, bool),
}

/// Reads a serial; `None` unless the whole stream reads cleanly up to its last separator.
pub fn decode(serial: &str) -> Option<Gear> {
    let body = serial.strip_prefix("@Ug").map(|_| &serial[2..])?;
    let bytes = b85_decode(body)?;
    if bytes.len() < 4 || b85_encode(&bytes) != body {
        return None;
    }
    let bits: Vec<bool> = bytes.iter().flat_map(|b| (0..8).rev().map(move |i| b.reverse_bits() >> i & 1 == 1)).collect();
    let mut r = Reader { bits: &bits, pos: 0 };
    if r.take(7)? != 0b0010000 {
        return None;
    }
    let mut header: Vec<(u64, (usize, usize, bool))> = vec![];
    let mut in_header = true;
    for _ in 0..200 {
        let p = r.take(2)?;
        if p == 0 {
            in_header = false;
            let left = bits.len() - r.pos;
            if left < 8 {
                // The end: only zero bits may follow.
                if bits[r.pos..].iter().any(|b| *b) {
                    return None;
                }
                // Gear whose header starts with a VarBit (shields, grenades, kits) keeps its
                // level in the last VarInt of the header; weapons in the fourth value.
                let (kind, (_, _, varbit_first)) = *header.first()?;
                let (level, level_at) = if varbit_first { *header.iter().rev().find(|h| !h.1 .2)? } else { *header.get(3)? };
                if header.len() < 4 {
                    return None;
                }
                return Some(Gear { kind, level, level_at, bits: bits[..r.pos].to_vec() });
            }
            continue;
        }
        if p == 1 {
            continue;
        }
        match p << 1 | r.take(1)? {
            0b100 => {
                let s = r.pos;
                let v = r.varint()?;
                if in_header {
                    header.push((v, (s, r.pos, false)));
                }
            }
            0b110 => {
                let s = r.pos;
                let v = r.varbit()?;
                if in_header {
                    header.push((v, (s, r.pos, true)));
                }
            }
            0b101 => r.part()?,
            _ => r.text()?,
        }
    }
    None
}

fn put_varint(out: &mut Vec<bool>, mut v: u64) {
    loop {
        let nib = rev(v & 15, 4);
        out.extend((0..4).rev().map(|i| nib >> i & 1 == 1));
        v >>= 4;
        out.push(v != 0);
        if v == 0 {
            break;
        }
    }
}

fn put_varbit(out: &mut Vec<bool>, v: u64) {
    let n = 64 - v.leading_zeros() as usize;
    let len = rev(n as u64, 5);
    out.extend((0..5).rev().map(|i| len >> i & 1 == 1));
    let val = rev(v, n);
    out.extend((0..n).rev().map(|i| val >> i & 1 == 1));
}

impl Gear {
    /// The serial these bits make.
    pub fn serial(&self) -> String {
        let bytes: Vec<u8> = self.bits.chunks(8).map(|c| (0..8).fold(0u8, |b, i| b << 1 | c.get(i).copied().unwrap_or(false) as u8).reverse_bits()).collect();
        format!("@U{}", b85_encode(&bytes))
    }

    /// The same item at another level (everything else kept bit for bit).
    pub fn with_level(&self, level: u64) -> Option<Gear> {
        if !(1..=MAX_LEVEL as u64).contains(&level) {
            return None;
        }
        let (s, e, varbit) = self.level_at;
        let mut bits = self.bits[..s].to_vec();
        if varbit {
            put_varbit(&mut bits, level);
        } else {
            put_varint(&mut bits, level);
        }
        bits.extend_from_slice(&self.bits[e..]);
        let g = decode(&Gear { bits, ..self.clone() }.serial())?;
        (g.level == level && g.kind == self.kind).then_some(g)
    }

    /// The kind's name ("Jakobs Pistol", "Maliwan Shield"), or its number.
    pub fn kind_name(&self) -> String {
        KINDS.iter().find(|(k, _)| *k == self.kind).map_or_else(|| format!("Item {}", self.kind), |(_, n)| n.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: &[(&str, u64, u64)] = &[
        ("@UgbV{rFoOv5^?*X73bm+5okMjh59$`G90C", 3, 3),
        ("@Uge9B?m/zGIX66PZs#5Kv(IHS/3jh", 312, 4),
        ("@UgdhV<FoXybw}L{W3bm+2J*ppS3@Q$47AhQSCjt", 8, 4),
        ("@Ugr$Q9m/zGIhDHZ1>QL*W;USm+", 263, 4),
    ];

    #[test]
    fn serials_read_and_round_trip() {
        for (s, kind, level) in SAMPLES {
            let g = decode(s).unwrap_or_else(|| panic!("{s}"));
            assert_eq!((g.kind, g.level), (*kind, *level), "{s}");
            assert_eq!(g.serial(), *s);
            assert_eq!(g.with_level(*level).unwrap().serial(), *s, "same level, same serial");
        }
        assert_eq!(decode(SAMPLES[0].0).unwrap().kind_name(), "Jakobs Pistol");
        assert_eq!(decode(SAMPLES[1].0).unwrap().kind_name(), "Daedalus Shield");
    }

    #[test]
    fn level_changes_keep_the_rest() {
        for (s, kind, _) in SAMPLES {
            let g = decode(s).unwrap();
            for lv in [1, 9, 15, 16, 50, 70] {
                let n = g.with_level(lv).unwrap_or_else(|| panic!("{s} {lv}"));
                assert_eq!((n.kind, n.level), (*kind, lv));
                let back = decode(&n.serial()).unwrap().with_level(g.level).unwrap();
                assert_eq!(back.serial(), *s, "{s} to {lv} and back");
            }
            assert!(g.with_level(0).is_none());
            assert!(g.with_level(71).is_none());
        }
    }

    #[test]
    fn bad_serials_are_refused() {
        for s in ["", "@Ug", "BL3(AwAAAA)", "@Ugr$Q9m/zGIhDHZ1>QL*W;USm", "@Ugr$Q9m/zGIhDHZ1>QL*W;USm+~~", "@Ug\u{e9}abc"] {
            assert!(decode(s).is_none(), "{s}");
        }
    }
}
