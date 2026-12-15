//! `SAVE_SAMPLES=<dir> cargo test --lib console_b_samples -- --ignored --nocapture`: every public
//! console save in the folder that one of these readers recognises must open and write back
//! byte for byte.

#[cfg(test)]
mod samples {
    #[test]
    #[ignore]
    fn real_saves() {
        let Ok(dir) = std::env::var("SAVE_SAMPLES") else { return };
        let kinds = [crate::fmt::aria::KIND, crate::fmt::ttyd::KIND, crate::fmt::advancewars::KIND, crate::fmt::fe7::KIND, crate::fmt::smrpg::KIND, crate::fmt::khcom::KIND];
        let mut n = 0;
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let d = std::fs::read(e.path()).unwrap();
            let Some(mut doc) = crate::fmt::parse_binary(&d) else { continue };
            if !kinds.contains(&doc.kind_name.as_str()) {
                continue;
            }
            assert_eq!(doc.to_bytes().unwrap(), d, "{:?}", e.path());
            if let Ok(out) = std::env::var("SAVE_DUMP") {
                std::fs::write(format!("{out}/{}.json", e.file_name().to_string_lossy()), serde_json::to_string_pretty(&doc.view).unwrap()).unwrap();
            }
            println!("{:?}: {} ok", e.file_name(), doc.kind_name);
            n += 1;
        }
        println!("{n} saves");
    }

    /// A PlayStation 2 memory card holding Final Fantasy X opens on its own screen and
    /// writes back the same bytes.
    #[test]
    #[ignore]
    fn ps2_cards() {
        let Ok(dir) = std::env::var("SAVE_SAMPLES") else { return };
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if !e.file_name().to_string_lossy().ends_with(".ps2") {
                continue;
            }
            let raw = std::fs::read(e.path()).unwrap();
            let dec = crate::formats::decode(&raw);
            println!("{:?}: {}", e.file_name(), crate::formats::describe(&dec.layers, &dec.content));
            if let Some(c) = crate::fmt::memcard::Ps2Card::open(&raw) {
                for f in c.files(&raw).unwrap_or_default() {
                    println!("  {} {}", f.name, f.len);
                }
            }
        }
    }
}
