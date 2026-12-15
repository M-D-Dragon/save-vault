//! Super Smash Bros. Melee save fields (from the template of RyudoSynbios/game-tools-collection, MIT).

use super::F;
use crate::fmt::fields::Kind;

pub const SAVE: &[F] = &[
    F { path: &["General", "Coins (stored as tenths: 10 per coin)"], at: 0x200, kind: Kind::U32, shift: 0, width: 32, be: true, max: 99990, opts: &[] },
    F { path: &["Unlocked challengers", "Luigi"], at: 0x21, kind: Kind::U8, shift: 1, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Jigglypuff"], at: 0x21, kind: Kind::U8, shift: 4, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Mewtwo"], at: 0x21, kind: Kind::U8, shift: 3, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Marth"], at: 0x21, kind: Kind::U8, shift: 2, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Mr. Game & Watch"], at: 0x21, kind: Kind::U8, shift: 0, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Dr. Mario"], at: 0x21, kind: Kind::U8, shift: 7, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Ganondorf"], at: 0x20, kind: Kind::U8, shift: 2, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Falco"], at: 0x21, kind: Kind::U8, shift: 5, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Young Link"], at: 0x21, kind: Kind::U8, shift: 6, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Pichu"], at: 0x20, kind: Kind::U8, shift: 1, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked challengers", "Roy"], at: 0x20, kind: Kind::U8, shift: 0, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Flat Zone"], at: 0x23, kind: Kind::U8, shift: 5, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Brinstar Depths"], at: 0x23, kind: Kind::U8, shift: 0, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Fourside"], at: 0x23, kind: Kind::U8, shift: 3, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Big Blue"], at: 0x23, kind: Kind::U8, shift: 2, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Poké Floats"], at: 0x23, kind: Kind::U8, shift: 1, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Mushroom Kingdom II"], at: 0x23, kind: Kind::U8, shift: 4, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Battlefield"], at: 0x23, kind: Kind::U8, shift: 6, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Final Destination"], at: 0x23, kind: Kind::U8, shift: 7, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Dream Land N64"], at: 0x22, kind: Kind::U8, shift: 0, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Yoshi's Island N64"], at: 0x22, kind: Kind::U8, shift: 1, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked stages", "Kongo Jungle N64"], at: 0x22, kind: Kind::U8, shift: 2, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked modes", "All-Star"], at: 0x24, kind: Kind::U8, shift: 2, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked modes", "Score Display"], at: 0x24, kind: Kind::U8, shift: 0, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked modes", "Random Stage"], at: 0x24, kind: Kind::U8, shift: 1, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
    F { path: &["Unlocked modes", "Sound Test"], at: 0x24, kind: Kind::U8, shift: 3, width: 1, be: false, max: -1, opts: &[("Locked", 0), ("Unlocked", 1)] },
];
