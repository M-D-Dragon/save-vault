//! Décodeurs et parseurs Capcom RE Engine complets :
//! - Autostrong (RE2, RE3, RE7, RE Village, Devil May Cry 5)
//! - Lime (Resident Evil 4 Remake)
//! - Citrus (Monster Hunter Rise)
//! - Mandarin (Onimusha, Dragon's Dogma 2, MHWilds, Pragmata, RE Requiem, DRDR, Kunitsu-Gami, MHS3)
//! - Plain DSSS + flux `ree` (`via.reflection.TypeKind`).

pub mod autostrong;
pub mod citrus;
pub mod lime;
pub mod mandarin;
pub mod ree;
mod ree_names;
mod ree_names_more;
