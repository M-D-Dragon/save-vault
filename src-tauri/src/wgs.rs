//! Analyseur de conteneurs Xbox PC / Microsoft Store (`SystemAppData/wgs`).
//!
//! Les jeux Xbox Game Pass / Microsoft Store stockent leurs sauvegardes dans :
//! `%LOCALAPPDATA%\Packages\<PackageFamilyName>\SystemAppData\wgs\<xuid>\<container_uuid>\`
//! Chaque dossier contient un fichier index `container.<N>` qui associe le nom interne du fichier
//! de sauvegarde (ex. `SaveGame.sav`, `Profile.json`) au nom de fichier UUID à 32 caractères hexadécimaux
//! présent sur le disque. Ce module lit ces index (sans jamais contourner le chiffrement système EFS)
//! pour afficher les vrais noms de fichiers dans l'éditeur et détecter les conteneurs Xbox.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Formate un GUID Microsoft (16 octets little-endian sur les 3 premiers champs) en 32 hex majuscules.
fn format_ms_guid(b: &[u8]) -> String {
    if b.len() < 16 {
        return String::new();
    }
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{d1:08X}{d2:04X}{d3:04X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn read_utf16le_fixed(bytes: &[u8]) -> String {
    let mut u16s = Vec::with_capacity(bytes.len() / 2);
    for c in bytes.chunks_exact(2) {
        let u = u16::from_le_bytes([c[0], c[1]]);
        if u == 0 {
            break;
        }
        u16s.push(u);
    }
    String::from_utf16_lossy(&u16s).trim().to_string()
}

/// Vérifie si un nom de fichier est un blob UUID Xbox WGS (32 caractères hexadécimaux, sans extension).
pub fn is_wgs_blob_name(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Vérifie si un chemin appartient à une arborescence Xbox WGS.
pub fn is_wgs_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_lowercase();
    lower.contains("\\wgs\\") || lower.contains("/wgs/") || lower.ends_with("\\wgs") || lower.ends_with("/wgs")
}

/// Lit un fichier `container.<N>` et renvoie une liste `(nom_interne, guid1_hex, guid2_hex)`.
pub fn parse_container_file(bytes: &[u8]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    if bytes.len() < 8 {
        return out;
    }
    let _version = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    // Garde-fou sur le nombre d'entrées
    let max_entries = (bytes.len() - 8) / 160;
    let safe_count = count.min(max_entries).min(2000);

    for i in 0..safe_count {
        let off = 8 + i * 160;
        let rec = &bytes[off..off + 160];
        let name = read_utf16le_fixed(&rec[..128]);
        let g1 = format_ms_guid(&rec[128..144]);
        let g2 = format_ms_guid(&rec[144..160]);
        if !name.is_empty() {
            out.push((name, g1, g2));
        }
    }
    out
}

/// Lit les fichiers `container.*` dans un dossier WGS (ou ses sous-dossiers)
/// et retourne la correspondance `chemin_complet_blob -> nom_lisible`.
pub fn index_wgs_blobs(root: &Path) -> HashMap<PathBuf, String> {
    let mut map = HashMap::new();
    if !root.is_dir() {
        return map;
    }

    let mut dirs_to_scan = vec![root.to_path_buf()];
    // Descend jusqu'à 3 niveaux pour couvrir <xuid>/<container_uuid>/container.N
    for _ in 0..3 {
        let mut next = Vec::new();
        for d in &dirs_to_scan {
            let Ok(rd) = fs::read_dir(d) else { continue };
            for entry in rd.filter_map(|e| e.ok()) {
                let p = entry.path();
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    next.push(p);
                } else {
                    let fname = entry.file_name().to_string_lossy().to_lowercase();
                    if fname.starts_with("container.") {
                        if let Ok(bytes) = fs::read(&p) {
                            let entries = parse_container_file(&bytes);
                            let parent = p.parent().unwrap_or(d);
                            for (blob_name, g1, g2) in entries {
                                for candidate_hex in [&g2, &g1] {
                                    if candidate_hex.is_empty() {
                                        continue;
                                    }
                                    let blob_path = parent.join(candidate_hex);
                                    if blob_path.is_file() {
                                        map.entry(blob_path).or_insert_with(|| blob_name.clone());
                                        break;
                                    }
                                    let lower_path = parent.join(candidate_hex.to_ascii_lowercase());
                                    if lower_path.is_file() {
                                        map.entry(lower_path).or_insert_with(|| blob_name.clone());
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if next.is_empty() {
            break;
        }
        dirs_to_scan = next;
    }
    map
}

/// Extrait un nom lisible depuis un PackageFamilyName Windows Store (ex: `Pocketpair.Palworld_ad4psfrxyesvt` -> `Palworld`).
pub fn friendly_package_name(pfn: &str) -> String {
    let without_hash = pfn.split('_').next().unwrap_or(pfn);
    let game_part = without_hash.rsplit('.').next().unwrap_or(without_hash);
    // Insère un espace avant chaque majuscule précédée d'une minuscule (CamelCase -> Camel Case)
    let mut out = String::with_capacity(game_part.len() + 4);
    let mut prev_lower = false;
    for ch in game_part.chars() {
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase();
        out.push(ch);
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        pfn.to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_wgs_container_index_et_noms() {
        let mut data = Vec::new();
        data.extend_from_slice(&4u32.to_le_bytes()); // version
        data.extend_from_slice(&1u32.to_le_bytes()); // 1 blob

        // Nom UTF-16LE sur 128 octets : "SaveData.sav"
        let mut name_buf = [0u8; 128];
        for (i, u) in "SaveData.sav".encode_utf16().enumerate() {
            let b = u.to_le_bytes();
            name_buf[i * 2] = b[0];
            name_buf[i * 2 + 1] = b[1];
        }
        data.extend_from_slice(&name_buf);

        // guid1 (16 octets) + guid2 (16 octets)
        let guid1 = [0x11u8; 16];
        let guid2 = [0x22u8; 16];
        data.extend_from_slice(&guid1);
        data.extend_from_slice(&guid2);

        let parsed = parse_container_file(&data);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, "SaveData.sav");
        assert_eq!(parsed[0].1.len(), 32);
        assert_eq!(parsed[0].2.len(), 32);
        assert!(is_wgs_blob_name(&parsed[0].2));
    }

    #[test]
    fn package_family_name_lisible() {
        assert_eq!(friendly_package_name("Pocketpair.Palworld_ad4psfrxyesvt"), "Palworld");
        assert_eq!(friendly_package_name("CoffeeStainStudios.DeepRockGalactic_1234"), "Deep Rock Galactic");
    }
}
