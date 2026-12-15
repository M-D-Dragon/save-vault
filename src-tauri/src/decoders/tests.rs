//! Tests unitaires des décodeurs, déchiffreurs, conteneurs, cartes console, sommes de contrôle
//! et fichiers compagnons intégrés dans `decoders/`.

use super::*;
use crate::codec::{unwrap_with_opts, wrap, Layer};
use crate::decoders::common::{crc32, gzip_pack, zlib_pack};
use std::path::Path;

fn roundtrip_codec(raw: &[u8], path: Option<&Path>, password: Option<&str>) -> Vec<u8> {
    let (layers, inner) =
        unwrap_with_opts(raw, path, password, None).expect("unwrap_with_opts devrait réussir");
    assert!(
        layers.iter().any(|l| matches!(l, Layer::Game(_))),
        "au moins une couche Layer::Game attendue, reçu: {layers:?}"
    );
    wrap(&layers, inner).expect("wrap devrait réussir")
}

#[test]
fn aller_retour_chiffrements_indie_et_json() {
    let json = br#"{"gold":500,"hp":100,"hero":"Aria"}"#;

    // Terraria
    let mut ter_plain = vec![0u8; 32];
    ter_plain[4..11].copy_from_slice(b"relogic");
    ter_plain[11] = 3;
    let enc_terraria = crypto_games::terraria_encrypt(&ter_plain);
    assert_eq!(crypto_games::terraria_decrypt(&enc_terraria).unwrap(), ter_plain);
    let rt = roundtrip_codec(&enc_terraria, None, None);
    assert_eq!(crypto_games::terraria_decrypt(&rt).unwrap(), ter_plain);

    // Fallout Shelter
    let enc_fs = crypto_games::fallout_shelter_encrypt(json);
    assert_eq!(crypto_games::fallout_shelter_decrypt(&enc_fs).unwrap(), json);

    // Axiom Verge (XML)
    let xml = br#"<?xml version="1.0"?><THSaveData><score>42</score></THSaveData>"#;
    let enc_av = crypto_games::axiom_verge_encrypt(xml);
    assert_eq!(crypto_games::axiom_verge_decrypt(&enc_av).unwrap(), xml);
    let rt_av = roundtrip_codec(&enc_av, None, None);
    assert_eq!(crypto_games::axiom_verge_decrypt(&rt_av).unwrap(), xml);

    // Shifted / JSON wrappers (LooseJson, NonFinite)
    let shifted = crypto_games::shifted_pack(json);
    let rt_shifted = roundtrip_codec(&shifted, None, None);
    assert_eq!(crypto_games::shifted_open(&rt_shifted).unwrap(), json);

    let non_finite = br#"{"val":Infinity,"neg":-Infinity,"nan":NaN,"ok":7}"#;
    let opened = text_wrappers::nonfinite_open(non_finite).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&opened).unwrap();
    assert_eq!(v["ok"], 7);
    let packed_nf = text_wrappers::nonfinite_pack(&opened).unwrap();
    let s_nf = std::str::from_utf8(&packed_nf).unwrap();
    assert!(s_nf.contains("Infinity"));
    assert!(s_nf.contains("NaN"));

    // Known XOR (CloverPit / Slay the Spire / Idle Slayer) & Keyed (Dave the Diver / Megabonk)
    let xored_dave = crypto_games::keyed_close(&crypto_games::KeyedWrap::DaveTheDiver, br#"{"money":99}"#);
    assert!(crypto_games::keyed_close(&crypto_games::KeyedWrap::DaveTheDiver, br#"{"money":99}"#) == xored_dave);
    let rt_dave = roundtrip_codec(&xored_dave, None, None);
    assert_eq!(rt_dave, xored_dave);

    // Clicker Heroes
    let ch = crypto_games::clicker_heroes_pack(json).unwrap();
    let rt_ch = roundtrip_codec(&ch, None, None);
    assert_eq!(crypto_games::clicker_heroes_open(&rt_ch).unwrap(), json);
}

#[test]
fn aller_retour_chiffrements_steam_et_re_engine() {
    let payload = br#"{"player":{"gold":9999,"level":50}}"#;
    let steam64: u64 = 76_561_198_012_345_678;

    // Borderlands 4 (AES-256-ECB + zlib + Adler-32 + taille)
    let id = steam_keyed::bl4::steam_id(steam64);
    let bl4_enc = steam_keyed::bl4::encrypt(payload, &id).unwrap();
    let (_, bl4_dec) = steam_keyed::bl4::find(&bl4_enc, &[id.clone()]).unwrap();
    assert_eq!(bl4_dec, payload);
    let path = Path::new(r"C:\Saves\76561198012345678\slot1.sav");
    let rt_bl4 = roundtrip_codec(&bl4_enc, Some(path), None);
    let (_, bl4_dec2) = steam_keyed::bl4::find(&rt_bl4, &[id]).unwrap();
    assert_eq!(bl4_dec2, payload);

    // Middle-earth: Shadow of War (SOM3)
    let sow_payload = br#"SAVE{"player":{"gold":9999,"level":50}}"#;
    let sow_user: u32 = 123_456_789;
    let sow_enc = steam_keyed::sow::encrypt(sow_payload, sow_user);
    let (_, sow_dec) = steam_keyed::sow::find(&sow_enc, &[sow_user]).unwrap();
    assert_eq!(sow_dec, sow_payload);

    // DOOM Eternal (AES-128-GCM)
    let nonce = [0x11u8; 12];
    let doom_enc = steam_keyed::doometernal::encrypt(payload, &nonce, steam64, "game.details");
    let (_, _, doom_dec) =
        steam_keyed::doometernal::find(&doom_enc, "game.details", &[steam64]).unwrap();
    assert_eq!(doom_dec, payload);

    // RE Engine plain DSSS + seal_plain + Autostrong (game 0)
    let mut dsss = vec![0u8; 12 + 24];
    dsss[..12].copy_from_slice(b"DSSS\x02\0\0\0\0\0\0\0");
    dsss[12 + 4..12 + 8].copy_from_slice(&1u32.to_le_bytes());
    dsss[12 + 16..12 + 20].copy_from_slice(&0i32.to_le_bytes());
    let sealed = re_engine::ree::seal_plain(&dsss).unwrap();
    assert!(re_engine::ree::plain_dsss_sealed(&sealed));
    let rt_dsss = roundtrip_codec(&sealed, None, None);
    assert_eq!(rt_dsss, sealed);

    // RE Engine Autostrong (DMC5/RE2/RE3/RE7/Village)
    let mut re_plain = Vec::new();
    re_plain.extend_from_slice(b"DSSS\x02\0\0\0\x03\0\0\0\x03\0\0\0");
    re_plain.extend_from_slice(b"DSSSDSSS");
    re_plain.extend_from_slice(&steam64.to_le_bytes());
    re_plain.extend_from_slice(payload);
    while re_plain.len() % 8 != 0 {
        re_plain.push(0);
    }
    let auto = re_engine::autostrong::encrypt(&re_plain, 0).unwrap();
    let game = re_engine::autostrong::find_game(&auto).unwrap();
    assert_eq!(re_engine::autostrong::decrypt(&auto, game).unwrap(), re_plain);
}

#[test]
fn aller_retour_extra_ciphers_wukong_bl3_stalker_dh2_witcher2_veilguard_fable_dogs_cobra_dxmd() {
    // 1. Borderlands 3 GVAS + rolling XOR
    let mut bl3 = b"GVAS".to_vec();
    bl3.extend_from_slice(&2u32.to_le_bytes()); // version
    bl3.extend_from_slice(&[0u8; 14]); // package + engine
    let build = b"OAK-1\0";
    bl3.extend_from_slice(&(build.len() as i32).to_le_bytes());
    bl3.extend_from_slice(build);
    bl3.extend_from_slice(&0u32.to_le_bytes()); // flags
    bl3.extend_from_slice(&0u32.to_le_bytes()); // custom count
    let kind = b"OakSaveGame\0";
    bl3.extend_from_slice(&(kind.len() as i32).to_le_bytes());
    bl3.extend_from_slice(kind);
    let inner_pb = b"\x08\x2a\x10\x64extra_bl3_proto_data_1234567890abcdef";
    let mut enc_pb = inner_pb.to_vec();
    // Chiffrer avec PREFIX / XOR via open+pack synthétique : on construit un Layout et pack
    let bl3_layout = extra_ciphers::borderlands3::Layout {
        head: std::sync::Arc::new(bl3.clone()),
        profile: false,
    };
    let full_bl3 = extra_ciphers::borderlands3::pack(&bl3_layout, inner_pb).unwrap();
    let (_, dec_pb) = extra_ciphers::borderlands3::open(&full_bl3).unwrap();
    assert_eq!(dec_pb, inner_pb);
    let rt_bl3 = roundtrip_codec(&full_bl3, None, None);
    assert_eq!(rt_bl3, full_bl3);
    let _ = &mut enc_pb;

    // 2. Dishonored 2 (ARKS6 + LZ + Arithmetic Coder + MD5 word-XOR)
    let mut arks = Vec::new();
    let body_dh = b"ARKS6\x01\x02\x03\x04Dishonored2TestPayload_0000111122223333";
    arks.extend_from_slice(&(body_dh.len() as u32).to_le_bytes());
    arks.extend_from_slice(body_dh);
    let packed_dh2 = extra_ciphers::dishonored2::pack(&arks).unwrap();
    assert_eq!(extra_ciphers::dishonored2::open(&packed_dh2).unwrap(), arks);
    let rt_dh2 = roundtrip_codec(&packed_dh2, None, None);
    assert_eq!(extra_ciphers::dishonored2::open(&rt_dh2).unwrap(), arks);

    // 3. S.T.A.L.K.E.R. (LZO1X)
    let mut xray = Vec::new();
    let chunk0 = b"ALifeData0123456789_repeated_pattern_repeated_pattern";
    xray.extend_from_slice(&0u32.to_le_bytes());
    xray.extend_from_slice(&(chunk0.len() as u32).to_le_bytes());
    xray.extend_from_slice(chunk0);
    let packed_stalker = extra_ciphers::stalker::pack(6, &xray).unwrap();
    let (ver, dec_stalker) = extra_ciphers::stalker::open(&packed_stalker).unwrap();
    assert_eq!(ver, 6);
    assert_eq!(dec_stalker, xray);
    let rt_stalker = roundtrip_codec(&packed_stalker, None, None);
    assert_eq!(extra_ciphers::stalker::open(&rt_stalker).unwrap().1, xray);

    // 4. Sleeping Dogs (TC01)
    let sd_key: [u8; 32] = [
        0x37, 0x0c, 0x43, 0xb9, 0x91, 0xc9, 0x8c, 0x6c, 0xe5, 0x6f, 0x9d, 0x69, 0xb4, 0xc7, 0x20, 0xd0,
        0x81, 0xae, 0x0d, 0x93, 0xe9, 0xb5, 0x65, 0x6e, 0xb2, 0xf2, 0x11, 0x7c, 0x74, 0xe8, 0x36, 0xd8,
    ];
    let sd_plain = vec![0x42u8; 0x100];
    let sd_total = 0x34 + sd_plain.len() + 4;
    let filetime: u64 = 0x1234_5678_9abc_def0;
    let bits = filetime.count_ones() as usize;
    let mut sd_enc = vec![0u8; 0x34];
    sd_enc[..8].copy_from_slice(b"TC01\x01\x00\x06\x00");
    sd_enc[8..16].copy_from_slice(&filetime.to_le_bytes());
    sd_enc[0x30..0x34].copy_from_slice(&(sd_total as u32).to_le_bytes());
    let mut sd_sum_acc = 0u8;
    for (i, &p) in sd_plain.iter().enumerate() {
        let k = sd_key[(bits + i) & 31]
            .wrapping_add(sd_key[sd_sum_acc as usize & 31])
            .wrapping_add(i as u8);
        sd_enc.push(p ^ k);
        sd_sum_acc = sd_sum_acc.wrapping_add(p);
    }
    let mut sd_crc = 0xffff_ffffu32;
    for &b in &sd_plain {
        sd_crc ^= (b as u32) << 24;
        for _ in 0..8 {
            sd_crc = if sd_crc & 0x8000_0000 != 0 {
                (sd_crc << 1) ^ 0x04c1_1db7
            } else {
                sd_crc << 1
            };
        }
    }
    sd_enc.extend_from_slice(&sd_crc.to_le_bytes());
    assert_eq!(extra_ciphers::sleeping_dogs::open(&sd_enc).unwrap().1, sd_plain);
    let rt_sd = roundtrip_codec(&sd_enc, None, None);
    assert_eq!(rt_sd, sd_enc);

    // 5. Frontier Cobra (JWE / Planet Zoo / Coaster)
    let cobra_body = br#"{"island":"Isla Nublar","money":5000000}"#;
    let cobra_raw = extra_ciphers::cobra::pack(&[0, 0, 0, 1], cobra_body, false).unwrap();
    let (_, _, dec_cobra) = extra_ciphers::cobra::open(&cobra_raw).unwrap();
    assert_eq!(dec_cobra, cobra_body);
    let rt_cobra = roundtrip_codec(&cobra_raw, None, None);
    assert_eq!(rt_cobra, cobra_raw);

    // 6. Deus Ex: Mankind Divided (SGD6)
    let dxmd_inner = b"DXMD_STATE_PAYLOAD_TEST_1234567890";
    let z_dxmd = zlib_pack(dxmd_inner).unwrap();
    let table_len = 12 + 24 * 5;
    let mut dxmd_raw = Vec::new();
    dxmd_raw.extend_from_slice(b"SGD6\x01\x00");
    dxmd_raw.extend_from_slice(&5u16.to_le_bytes());
    dxmd_raw.extend_from_slice(&((table_len + z_dxmd.len() - 12) as u32).to_le_bytes());
    for k in 0..5u64 {
        let (off, sz) = if k == 4 {
            (table_len as u64, z_dxmd.len() as u64)
        } else {
            (table_len as u64, 0u64)
        };
        dxmd_raw.extend_from_slice(&k.to_le_bytes());
        dxmd_raw.extend_from_slice(&off.to_le_bytes());
        dxmd_raw.extend_from_slice(&sz.to_le_bytes());
    }
    dxmd_raw.extend_from_slice(&z_dxmd);
    dxmd_raw.extend_from_slice(b"TAIL_TYPE_TABLE");
    let (_, dec_dxmd) = extra_ciphers::dxmd::open(&dxmd_raw).unwrap();
    assert_eq!(dec_dxmd, dxmd_inner);
    let rt_dxmd = roundtrip_codec(&dxmd_raw, None, None);
    assert_eq!(extra_ciphers::dxmd::open(&rt_dxmd).unwrap().1, dxmd_inner);

    // 7. Fable: The Lost Chapters (FableSave!)
    let mut fable_raw = b"FableSave!\x00\x00".to_vec();
    let c0 = zlib_pack(b"HDR").unwrap();
    let c1_plain = b"SAVED_ENTITIES_TEST_HERO_STATS_GOLD";
    let c1 = zlib_pack(c1_plain).unwrap();
    let end = 32 + c0.len() + c1.len();
    for n in [end, 3, c1_plain.len(), c0.len()] {
        fable_raw.extend_from_slice(&(n as u32).to_le_bytes());
    }
    fable_raw.extend_from_slice(&c0);
    fable_raw.extend_from_slice(&(c1.len() as u32).to_le_bytes());
    fable_raw.extend_from_slice(&c1);
    let sig = {
        let mut c = 0u32;
        for &b in &fable_raw {
            let mut x = (c ^ b as u32) & 0xFF;
            for _ in 0..8 {
                x = if x & 1 != 0 { (x >> 1) ^ 0xEDB8_8320 } else { x >> 1 };
            }
            c = (c >> 8) ^ x;
        }
        c
    };
    fable_raw.extend_from_slice(&sig.to_le_bytes());
    fable_raw.resize(0x4B000, 0);
    assert_eq!(extra_ciphers::fable::open(&fable_raw).unwrap().1, c1_plain);
    let rt_fable = roundtrip_codec(&fable_raw, None, None);
    assert_eq!(extra_ciphers::fable::open(&rt_fable).unwrap().1, c1_plain);

    // 8. Dragon Age: The Veilguard (<!--DAS)
    let vg_meta = gzip_pack(b"META").unwrap();
    let vg_plain = b"VEILGUARD_DATA_STREAM";
    let vg_data = gzip_pack(vg_plain).unwrap();
    let vg_crc = {
        let mut c = 0xA018_471Fu32;
        for &b in &vg_data {
            c ^= b as u32;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
        }
        c
    };
    let mut vg_raw = b"<!--DASC".to_vec();
    vg_raw.extend_from_slice(&2u32.to_le_bytes());
    vg_raw.extend_from_slice(&vg_crc.to_le_bytes());
    vg_raw.extend_from_slice(&(vg_plain.len() as u64).to_le_bytes());
    vg_raw.extend_from_slice(&(vg_data.len() as u64).to_le_bytes());
    vg_raw.extend_from_slice(&4u64.to_le_bytes());
    vg_raw.extend_from_slice(&(vg_meta.len() as u64).to_le_bytes());
    vg_raw.extend_from_slice(&0u64.to_le_bytes());
    vg_raw.extend_from_slice(&vg_meta);
    vg_raw.extend_from_slice(&vg_data);
    assert_eq!(extra_ciphers::veilguard::open(&vg_raw).unwrap().1, vg_plain);
    let rt_vg = roundtrip_codec(&vg_raw, None, None);
    assert_eq!(extra_ciphers::veilguard::open(&rt_vg).unwrap().1, vg_plain);

    // 9. Black Myth: Wukong
    use md5::Digest as _;
    let wk_body = b"\x08\x63\x10\x01wukong_proto_test_body_repeating";
    let wk_key = [0x7Bu8, 0x5C, 0xDA, 0x91, 0x3E, 0xFC, 0xDA, 0x37];
    let wk_xored: Vec<u8> = wk_body
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ wk_key[i & 7])
        .collect();
    let mut wk_md5 = md5::Md5::new();
    wk_md5.update(&wk_xored);
    wk_md5.update(b"lhx2tkh6lj1wj8jmrgs3k1xb2brusehx");
    let wk_sum: String = wk_md5.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let mut wk_enc = vec![0x0a, 34, 0x0a, 32];
    wk_enc.extend_from_slice(wk_sum.as_bytes());
    wk_enc.push(0x12);
    wk_enc.push(wk_xored.len() as u8);
    wk_enc.extend_from_slice(&wk_xored);
    assert_eq!(extra_ciphers::wukong::open(&wk_enc).unwrap().1, wk_body);
    let rt_wk = roundtrip_codec(&wk_enc, None, None);
    assert_eq!(rt_wk, wk_enc);

    // 10. The Witcher 2 (DZIP / LZF)
    let w2_layout = extra_ciphers::witcher2::Layout {
        head_32: {
            let mut h = [0u8; 32];
            h[..4].copy_from_slice(b"DZIP");
            h[4..8].copy_from_slice(&2u32.to_le_bytes());
            h[8..12].copy_from_slice(&1u32.to_le_bytes());
            h[24..32].copy_from_slice(&7u64.to_le_bytes());
            h
        },
        name: std::sync::Arc::new(b"\x08\x00save.sav".to_vec()),
        time: [1u8; 8],
    };
    let w2_inner = b"SAVY_WITCHER2_PROPERTY_TEST_PAYLOAD_REPEAT_REPEAT_REPEAT";
    let w2_raw = extra_ciphers::witcher2::pack(&w2_layout, w2_inner).unwrap();
    assert_eq!(extra_ciphers::witcher2::open(&w2_raw).unwrap().1, w2_inner);
    let rt_w2 = roundtrip_codec(&w2_raw, None, None);
    assert_eq!(extra_ciphers::witcher2::open(&rt_w2).unwrap().1, w2_inner);
}

#[test]
fn aller_retour_koei_square_console_et_sommes_de_controle() {
    // Square Enix / Bandai / SEGA (RGG + Persona 3 Reload)
    let inner = br#"{"money":50000,"chapter":3,"padding_for_min_size":"0123456789"}"#;
    let rgg_enc = square_sega_atlus::rgg::encrypt(
        &square_sega_atlus::rgg::Wrap {
            key: 0,
            check: square_sega_atlus::rgg::Check::Crc32,
            trailer: None,
        },
        inner,
    );
    let (_, rgg_dec) = square_sega_atlus::rgg::decrypt(&rgg_enc).unwrap();
    assert_eq!(rgg_dec, inner);
    let rt_rgg = roundtrip_codec(&rgg_enc, None, None);
    assert_eq!(rt_rgg, rgg_enc);

    let p3r_plain = b"GVAS\x02\x00\x00\x00persona3reload_test_body";
    let p3r_enc = square_sega_atlus::p3r::steam_encrypt(p3r_plain);
    assert_eq!(
        square_sega_atlus::p3r::steam_decrypt(&p3r_enc).unwrap(),
        p3r_plain
    );

    // Koei Tecmo: Warriors Orochi 4 & DW7XL
    let mut wo4_p = vec![0u8; 927_576];
    wo4_p[..4].copy_from_slice(&20_180_720u32.to_le_bytes());
    wo4_p[0x6E734 - 20..0x6E734 - 4].copy_from_slice(b"FingerPrint01234");
    wo4_p[927_576 - 20..927_576 - 4].copy_from_slice(b"FingerPrint01234");
    let wo4_enc = koei_tecmo::wo4::pack(&wo4_p).unwrap();
    assert_eq!(koei_tecmo::wo4::unpack(&wo4_enc).unwrap(), wo4_p);

    let mut dw7_p = vec![0u8; 0x72D23];
    dw7_p[4..8].copy_from_slice(&[0x00, 0x02, 0x08, 0x11]);
    let dw7 = koei_tecmo::dw7xl::pack(&dw7_p).unwrap();
    let dw7_unpacked = koei_tecmo::dw7xl::unpack(&dw7).unwrap();
    assert_eq!(&dw7_unpacked[4..], &dw7_p[4..]);

    // Checksum générique (sumfind)
    let mut buf = vec![0u8; 4 + 64];
    for (i, b) in buf[4..].iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(17);
    }
    let c = crc32(&buf[4..]);
    buf[..4].copy_from_slice(&c.to_le_bytes());
    let mut other = buf.clone();
    other[20] ^= 0x55;
    let c2 = crc32(&other[4..]);
    other[..4].copy_from_slice(&c2.to_le_bytes());
    let found = sumfind::find(&buf, &[other]);
    assert!(
        found.iter().any(|s| s.algo == sumfind::Algo::Crc32 && s.at == 0),
        "sumfind doit détecter le CRC-32 en tête"
    );

    // Fix binaire : GTA San Andreas PC (`GTASAsf*.b`, 202 752 octets)
    let mut gta_pc = vec![0u8; 202_752];
    gta_pc[0..5].copy_from_slice(b"BLOCK");
    let sum: u32 = gta_pc[..202_748].iter().map(|&b| u32::from(b)).sum();
    gta_pc[202_748..].copy_from_slice(&sum.to_le_bytes());
    let mut gta_edited = gta_pc.clone();
    gta_edited[100] = 0x77;
    assert_eq!(
        fix_binary_checksums(&gta_pc, &mut gta_edited),
        Some("GTA: San Andreas")
    );
    let expected_sum: u32 = gta_edited[..202_748].iter().map(|&b| u32::from(b)).sum();
    assert_eq!(&gta_edited[202_748..], &expected_sum.to_le_bytes());

    // Fix binaire : Ghost of Tsushima PC
    let mut got = vec![0u8; 0x200];
    got[0..4].copy_from_slice(&334u32.to_le_bytes());
    got[4..8].copy_from_slice(&0x200u32.to_le_bytes());
    got[12..16].copy_from_slice(&50u32.to_le_bytes());
    got[0x40] = 0x10;
    let got_sum = |d: &[u8]| -> u32 {
        d[16..0x200]
            .iter()
            .fold(0u32, |s, &b| s.wrapping_add(u32::from(b)))
            .wrapping_add(0x200)
            .wrapping_add(334)
            .wrapping_add(50)
    };
    let gs0 = got_sum(&got);
    got[8..12].copy_from_slice(&gs0.to_le_bytes());
    let mut got_edited = got.clone();
    got_edited[0x40] = 0x55;
    assert_eq!(fix_binary_checksums(&got, &mut got_edited), Some("Ghost of Tsushima"));
    let gs1 = got_sum(&got_edited);
    assert_eq!(&got_edited[8..12], &gs1.to_le_bytes());

    // Companion Stardew Valley : `SaveGameInfo`
    let dir = std::env::temp_dir().join("sv_test_companions_stardew");
    let _ = std::fs::remove_dir_all(&dir);
    let farm_dir = dir.join("TestFarm_123");
    std::fs::create_dir_all(&farm_dir).unwrap();
    let main_path = farm_dir.join("TestFarm_123");
    let info_path = farm_dir.join("SaveGameInfo");
    std::fs::write(
        &main_path,
        "<SaveGame><player><name>Alex</name><money>99999</money></player></SaveGame>",
    )
    .unwrap();
    std::fs::write(
        &info_path,
        "<Farmer><name>Alex</name><money>500</money></Farmer>",
    )
    .unwrap();
    let comps = companion_files(&main_path, std::fs::read(&main_path).unwrap().as_slice());
    assert_eq!(comps.len(), 1);
    let updated = String::from_utf8(comps[0].1.clone()).unwrap();
    assert!(updated.contains("<money>99999</money>"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apollo_ps_database_chargee() {
    let entries = crate::apollo::db::all();
    assert!(entries.len() >= 1000, "base Apollo attendue (>= 1000 patchs), reçu {}", entries.len());
}
