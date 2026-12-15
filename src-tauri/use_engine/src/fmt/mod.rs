//! Structured save formats. Each module turns bytes into an editable `TreeDoc`.

pub mod bedrock_db;
pub mod bethesda;
pub mod borderlands;
pub mod bl_serial;
pub mod bl3_cosmetics;
pub mod bl3_gear;
pub mod borderlands3;
pub mod sii;
pub mod totalwar;
pub mod mgsv;
pub mod bsonf;
pub mod civ6;
pub mod containers;
pub mod d2s;
pub mod d2_items;
pub mod d2i;
pub mod grimdawn;
pub mod pssave;
pub mod dreamcast;
pub mod saturn;
pub mod keyed;
pub mod ksp;
pub mod adf;
pub mod forest;
pub mod forest_items;
pub mod mechanicus;
pub mod planet_crafter;
pub mod prison;
pub mod dq11;
pub mod koei;
pub mod chronicon;
pub mod dqb2;
pub mod gothic;
pub mod saofb;
pub mod torchlight;
pub mod xenoverse1;
pub mod ys8;
pub mod tld;
pub mod nfsmw;
pub mod nfsu2;
pub mod es2;
pub mod re5;
pub mod anno;
pub mod fable;
pub mod slime;
pub mod slime_items;
pub mod hzd;
pub mod hzd_items;
pub mod sleeping_dogs;
pub mod dxmd;
pub mod dishonored1;
pub mod dishonored2;
pub mod ghost_tsushima;
pub mod anvil;
pub mod gk;
pub mod civ7;
pub mod uepack;
pub mod stoneshard;
pub mod mcd;
pub mod nms;
pub mod charxor;
pub mod lenjson;
pub mod nonfinite;
pub mod bloodstained;
pub mod dmc1;
pub mod borderlands1;
pub mod evil_within;
pub mod genzero;
pub mod genzero_names;
pub mod nier_replicant;
pub mod potion;
pub mod wreckfest;
pub mod deadisland;
pub mod dontstarve;
pub mod geometrydash;
pub mod crosscode;
pub mod rainworld;
pub mod madden;
pub mod madmax;
pub mod bugfables;
pub mod cookieclicker;
pub mod hotlinemiami;
pub mod looseson;
pub mod shifted;
pub mod ddda;
pub mod ftl;
pub mod hld;
pub mod payday2;
pub mod wwz;
pub mod ffpr;
pub mod fantasian;
pub mod kh3;
mod kh3_tables;
pub mod prey;
pub mod rf4s;
pub mod sky1st;
pub mod titanquest;
pub mod torchlight2;
pub mod dragonage;
pub mod gff4;
pub mod greedfall;
pub mod infinity;
pub mod darkest;
mod dos2_names;
pub mod larian;
pub mod larian_add;
pub mod bg3_add;
pub mod lsf;
pub mod lsmf;
pub mod osiris;
pub mod bg3_flags;
pub mod lspk;
pub mod lzari;
pub mod crypto;
pub mod gears_tactics;
pub mod midnight_suns;
pub mod splitfiction;
pub mod es3;
pub mod fromsoft;
pub mod sekiro_inv;
pub mod er_inv;
pub mod ds3_inv;

/// Names of every good a FromSoftware game's item lists know (for tests).
#[cfg(test)]
pub fn known_goods(game: &str) -> std::collections::HashSet<&'static str> {
    let t: &[(u32, &str)] = match game {
        "Elden Ring" => er_items::GOODS,
        "Dark Souls III" => ds3_items::GOODS,
        "Dark Souls II" => ds2_items::GOODS,
        "Dark Souls" => ds1_items::GOODS,
        _ => &[],
    };
    t.iter().map(|g| g.1).collect()
}
pub mod ds2_inv;
pub mod ds1_inv;
mod ds2_items;
mod ds1_items;
mod ds3_flags;
mod ds3_items;
mod er_equip;
mod er_flags;
pub mod slot_copy;
pub mod autostrong;
pub mod citrus;
pub mod lime;
pub mod mandarin;
pub mod regfile;
pub mod sol;
pub mod haxe;
pub mod deadcells;
pub mod memcard;
pub mod sumfind;
pub mod template;
pub mod katana;
pub mod ttgames;
pub mod pdx;
pub mod pdxbin;
mod rimworld;
mod oni;
pub mod oni_map;
pub mod owlcat;
pub(crate) mod ree;
mod ree_names;
mod ree_names_more;
pub(crate) mod er_items;
mod sekiro_items;
pub mod gvas;
pub mod gvas_pal;
pub mod satisfactory;
pub mod gff;
pub mod kotor;
pub mod nwn;
pub mod half_life;
pub mod octopath;
pub mod octopath_items;
pub mod godot;
pub mod goldensun;
pub mod c2ar;
pub mod ini;
pub mod antimatter;
pub mod nested;
pub mod lua;
pub mod moai;
pub mod hades_data;
pub mod luabins;
pub mod essentials;
pub mod marshal;
pub mod msgpack;
pub mod nightreign;
pub mod ninesols;
pub mod odin;
pub mod mhw;
pub mod sdtd;
pub mod pbz;
pub mod veilguard;
pub mod tunic;
pub mod xenonauts;
pub mod khcom;
pub mod fe7;
pub mod advancewars;
pub mod aria;
pub mod ttyd;
pub mod smrpg;
mod console_b_samples;
pub mod warband;
pub mod ac8;
pub mod morrowind;
pub mod oblivion;
pub mod oblivion_remastered;
pub mod heroes3;
pub mod moo2;
pub mod openxcom;
pub mod sv6;
pub mod xcomdat;
pub mod bsinfinite;
pub mod ue3pkg;
pub mod cbor;
pub mod nbt;
pub mod nrbf;
pub mod fields;
pub mod masseffect;
pub mod me1;
pub mod me1le;
pub mod fallout12;
pub mod fos;
pub mod deusex;
pub mod xcom2;
pub mod sn2;
pub mod ff16;
pub mod atomic_heart;
pub mod deathloop;
pub mod rdr;
mod rdr2_names;
mod rdr2_compendium;
pub mod xcom_eu;
pub mod ff7;
pub mod ff7_tables;
pub mod ff7r;
mod ff7r_items;
pub mod ff9;
pub mod ff9_tables;
pub mod sgd;
pub mod dl1;
pub mod witcher3;
pub mod cyberpunk;
pub mod redpkg;
mod cyberpunk_names;
pub mod kenshi;
pub mod p3r;
pub mod p4g;
mod p4g_tables;
pub mod ao;
pub mod p3p;
mod p3p_tables;
pub mod ffx2;
pub mod ffx2_tables;
pub mod dead_rising;
pub mod ff13;
pub mod ff13_tables;
pub mod ffr;
pub mod p5r;
mod p5r_items;
mod p5r_tables;
pub mod astlibra;
pub mod jwe;
pub mod sv4;
pub mod cave_story;
pub mod ori;
pub mod lego_tss;
pub mod lego_classic;
pub mod retro;
pub mod ps1;
pub mod sotn;
pub mod ff8;
pub mod ff8pc;
pub mod fft;
pub mod re1;
pub mod thps;
pub mod silenthill;
pub mod tekken;
pub mod dmcps2;
pub mod kagero;
pub mod dothack;
pub mod dq8;
pub mod bouncer;
pub mod doa2;
pub mod dbz;
pub mod smt3;
pub mod grandia1;
pub mod pwaat;
pub mod chronocross;
pub mod grandia2;
pub mod ctr;
pub mod rayman;
pub mod gt1;

pub mod kh1;
pub mod khpng;
pub mod crash;
pub mod kh2;
pub mod sm64;
pub mod botw;
pub mod totk;
pub mod minishcap;
pub mod mldt;
pub mod nintendo;
pub mod xc3;
pub mod mk64;
pub mod fzerox;
pub mod mpk;
pub mod goemon;
pub mod gex64;
pub mod gcsave;
pub mod sunshine;
pub mod luigi;
pub mod galaxy;
pub mod melee;
pub mod twilight;
pub mod windwaker;
pub mod goldeneye;
pub mod banjokazooie;
pub mod banjotooie;
pub mod donkeykong64;
pub mod majora;
pub mod papermario;
pub mod zelda64;
pub mod smash64;
pub mod n64data;
pub mod rare;
pub mod supermetroid;
pub mod ff6snes;
pub mod chronotrigger;
pub mod secretofmana;
pub mod mysticquest;
pub mod oracle;
pub mod zelda_lttp;
pub mod alphaprotocol;
pub mod isaac;
pub mod wukong;
pub mod ysf;
pub mod gust;
pub mod ryza;
pub mod disgaea;
pub mod xenoverse2;
pub mod neptunia;
pub mod wo4;
pub mod ninokuni;
pub mod bayonetta;
pub mod bloodborne;
pub mod edf5;
pub mod nioh2;
mod nioh2_items;
pub mod nioh3;
mod nioh3_items;
pub mod legendofmana;
pub mod mafia3;
pub mod farcry4;
pub mod lzo1x;
pub mod stalker;
pub mod civ4;
pub mod factorio;
pub mod falcom_cs;
pub mod sw4ii;
pub mod aot;
pub mod aot3;
mod aot3_tables;
pub mod dw7xl;
pub mod wo3u;
pub mod sw5;
pub mod sow;
pub mod stars;
pub mod wo1;
pub mod sw2;
pub mod dw4h;
pub mod falcom;
mod falcom_tables;
pub mod obsidian;
pub mod pillars;
pub mod roadhog;
pub mod saltsanc;
pub mod wasteland2;
pub mod sonic_mania;
pub mod metro;
pub mod bioshock;
pub mod rgmh;
pub mod grimrock;
pub mod ottd;
pub mod underrail;
pub mod rl1;
pub mod lotd;
pub mod cairn;
pub mod rgg;
pub mod yakuza0;
pub mod kiwami;
pub mod yakuza_old;
pub mod ishin;
pub mod ffxv;
pub mod forspoken;
pub mod nier;
pub mod dbpf;
pub mod pvz;
pub mod gta3;
pub mod gtasa;
pub mod gta4;
pub mod arkhamcity;
pub mod deadspace2;
pub mod bloodlines;
pub mod witcher2;
pub mod doometernal;
pub mod kcd;
pub mod justcause2;
pub mod tov;
pub mod sa2chao;
pub mod jedi;
pub mod sr3;
pub mod sr4;
pub mod wd2;
pub mod tos;
pub mod sims1;
pub mod sims2;
pub mod sims4;
pub mod sims3;
pub mod ds2;
pub mod ds1;
pub mod mea;
pub mod gow;
pub mod plistf;
pub mod pokemon12;
pub mod pkm;
pub mod pkm_3ds;
pub mod pkm_nds;
pub mod pkm_switch;
pub mod pokemon3;
#[cfg(not(target_arch = "wasm32"))]
pub mod sqlite;
#[cfg(not(target_arch = "wasm32"))]
pub mod gdt;
pub mod starbound;
pub mod terraria;
pub mod terraria_world;
pub mod tomlf;
pub mod undertale;
pub mod vampire;
pub mod valheim;
pub mod wasteland3;
pub mod xml;
#[cfg(not(target_arch = "wasm32"))]
pub mod zomboid;
#[cfg(not(target_arch = "wasm32"))]
pub mod vintagestory;
pub mod necesse;
pub mod bloodmoney;
pub mod kcd1;
pub mod kcd2;
mod kcd2_items;
#[cfg(not(target_arch = "wasm32"))]
pub mod f1manager;
pub mod yaml;
pub mod bl4;
pub mod bl4_serial;
pub mod x4;

use crate::tree::TreeDoc;

/// Binary formats with a recognisable signature (checked before text detection).
pub fn parse_binary(d: &[u8]) -> Option<TreeDoc> {
    if warband::looks(d) {
        if let Ok(t) = warband::parse(d) {
            return Some(t);
        }
    }
    if xenonauts::looks(d) {
        if let Ok(t) = xenonauts::parse(d) {
            return Some(t);
        }
    }
    if madden::looks(d) {
        if let Ok(t) = madden::parse(d) {
            return Some(t);
        }
    }
    if rainworld::looks(d) {
        if let Ok(t) = rainworld::parse(d) {
            return Some(t);
        }
    }
    if odin::looks(d) {
        if let Ok(t) = odin::parse(d) {
            return Some(t);
        }
    }
    if sdtd::looks(d) {
        if let Ok(t) = sdtd::parse(d) {
            return Some(t);
        }
    }
    if mhw::looks(d) {
        if let Ok(t) = mhw::parse(d) {
            return Some(t);
        }
    }
    if veilguard::looks(d) {
        if let Ok(t) = veilguard::parse(d) {
            return Some(t);
        }
    }
    if nightreign::looks(d) {
        if let Ok(t) = nightreign::parse(d) {
            return Some(t);
        }
    }
    if witcher2::looks(d) {
        if let Ok(t) = witcher2::parse(d) {
            return Some(t);
        }
    }
    if bloodlines::looks(d) {
        if let Ok(t) = bloodlines::parse(d) {
            return Some(t);
        }
    }
    if lotd::looks(d) {
        if let Ok(t) = lotd::parse(d) {
            return Some(t);
        }
    }
    if justcause2::looks(d) {
        if let Ok(t) = justcause2::parse(d) {
            return Some(t);
        }
    }
    if deadspace2::looks(d) {
        if let Ok(t) = deadspace2::parse(d) {
            return Some(t);
        }
    }
    if kh2::looks(d) {
        if let Ok(t) = kh2::parse(d) {
            return Some(t);
        }
    }
    if kh1::looks(d) {
        if let Ok(t) = kh1::parse(d) {
            return Some(t);
        }
    }
    if gt1::looks(d) {
        if let Ok(t) = gt1::parse(d) {
            return Some(t);
        }
    }
    if rayman::looks(d) {
        if let Ok(t) = rayman::parse(d) {
            return Some(t);
        }
    }
    if ctr::looks(d) {
        if let Ok(t) = ctr::parse(d) {
            return Some(t);
        }
    }
    if grandia2::looks(d) {
        if let Ok(t) = grandia2::parse(d) {
            return Some(t);
        }
    }
    if chronocross::looks(d) {
        if let Ok(t) = chronocross::parse(d) {
            return Some(t);
        }
    }
    if bouncer::looks(d) {
        if let Ok(t) = bouncer::parse(d) {
            return Some(t);
        }
    }
    if doa2::looks(d) {
        if let Ok(t) = doa2::parse(d) {
            return Some(t);
        }
    }
    if dbz::looks(d) {
        if let Ok(t) = dbz::parse(d) {
            return Some(t);
        }
    }
    if smt3::looks(d) {
        if let Ok(t) = smt3::parse(d) {
            return Some(t);
        }
    }
    if pwaat::looks(d) {
        if let Ok(t) = pwaat::parse(d) {
            return Some(t);
        }
    }
    if grandia1::looks(d) {
        if let Ok(t) = grandia1::parse(d) {
            return Some(t);
        }
    }
    if dq8::looks(d) {
        if let Ok(t) = dq8::parse(d) {
            return Some(t);
        }
    }
    if dothack::looks(d) {
        if let Ok(t) = dothack::parse(d) {
            return Some(t);
        }
    }
    if kagero::looks(d) {
        if let Ok(t) = kagero::parse(d) {
            return Some(t);
        }
    }
    if dmcps2::looks(d) {
        if let Ok(t) = dmcps2::parse(d) {
            return Some(t);
        }
    }
    if tekken::looks(d) {
        if let Ok(t) = tekken::parse(d) {
            return Some(t);
        }
    }
    if silenthill::looks(d) {
        if let Ok(t) = silenthill::parse(d) {
            return Some(t);
        }
    }
    if thps::looks(d) {
        if let Ok(t) = thps::parse(d) {
            return Some(t);
        }
    }
    if crash::looks(d) {
        if let Ok(t) = crash::parse(d) {
            return Some(t);
        }
    }
    if re1::looks(d) {
        if let Ok(t) = re1::parse(d) {
            return Some(t);
        }
    }
    if fft::looks(d) {
        if let Ok(t) = fft::parse(d) {
            return Some(t);
        }
    }
    if ff8::looks(d) {
        if let Ok(t) = ff8::parse(d) {
            return Some(t);
        }
    }
    if sotn::looks(d) {
        if let Ok(t) = sotn::parse(d) {
            return Some(t);
        }
    }
    if let Some(t) = civ7::parse(d) {
        return Some(t);
    }
    if let Some(t) = nfsmw::parse(d) {
        return Some(t);
    }
    if let Some(t) = nfsu2::parse(d) {
        return Some(t);
    }
    if slime::looks(d) {
        if let Some(t) = slime::parse(d) {
            return Some(t);
        }
    }
    if dxmd::looks(d) {
        if let Some(t) = dxmd::parse(d) {
            return Some(t);
        }
    }
    if rdr::looks_1(d) {
        if let Some(t) = rdr::parse_1(d) {
            return Some(t);
        }
    }
    if rdr::looks_2(d) {
        if let Some(t) = rdr::parse_2(d) {
            return Some(t);
        }
    }
    if anvil::looks(d) {
        if let Some(t) = anvil::parse(d) {
            return Some(t);
        }
    }
    if dishonored2::looks(d) {
        if let Some(t) = dishonored2::parse(d) {
            return Some(t);
        }
    }
    if ghost_tsushima::looks(d) {
        if let Some(t) = ghost_tsushima::parse(d) {
            return Some(t);
        }
    }
    if sleeping_dogs::looks(d) {
        if let Some(t) = sleeping_dogs::parse(d) {
            return Some(t);
        }
    }
    if hzd::looks(d) {
        if let Some(t) = hzd::parse(d) {
            return Some(t);
        }
    }
    if fable::looks(d) {
        if let Some(t) = fable::parse(d) {
            return Some(t);
        }
    }
    if anno::looks(d) {
        if let Some(t) = anno::parse(d) {
            return Some(t);
        }
    }
    if re5::looks(d) {
        if let Some(t) = re5::parse(d) {
            return Some(t);
        }
    }
    if es2::looks(d) {
        if let Some(t) = es2::parse(d) {
            return Some(t);
        }
    }
    // Checksummed JSON: before the plain JSON reader gets it.
    if vampire::looks(d) {
        if let Ok(t) = vampire::parse(d) {
            return Some(t);
        }
    }
    if kcd1::looks(d) {
        if let Ok(t) = kcd1::parse(d) {
            return Some(t);
        }
    }
    if kcd2::looks(d) {
        if let Ok(t) = kcd2::parse(d) {
            return Some(t);
        }
    }
    if lua::looks_dst_player(d) {
        if let Ok(t) = lua::parse_dst_player(d) {
            return Some(t);
        }
    }
    if bloodmoney::looks(d) {
        if let Ok(t) = bloodmoney::parse(d) {
            return Some(t);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if f1manager::looks(d) {
        if let Ok(t) = f1manager::parse(d) {
            return Some(t);
        }
    }
    if d.starts_with(b"SQLite format 3\0") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if zomboid::looks(d) {
                if let Ok(t) = zomboid::parse(d) {
                    return Some(t);
                }
            }
            if gdt::looks(d) {
                if let Ok(t) = gdt::parse(d) {
                    return Some(t);
                }
            }
            if vintagestory::looks(d) {
                if let Ok(t) = vintagestory::parse(d) {
                    return Some(t);
                }
            }
            return sqlite::parse(d).ok();
        }
        // The browser version has no SQLite: the file opens as hex.
        #[cfg(target_arch = "wasm32")]
        return None;
    }
    if starbound::looks(d) {
        if let Ok(t) = starbound::parse(d) {
            return Some(t);
        }
    }
    if d.starts_with(b"bplist") {
        return plistf::parse(d).ok();
    }
    if let Some(t) = parse_aurora(d, None) {
        return Some(t);
    }
    if pdxbin::looks(d) {
        if let Ok(t) = pdxbin::parse(d) {
            return Some(t);
        }
    }
    if pokemon12::looks(d) {
        if let Ok(t) = pokemon12::parse(d) {
            return Some(t);
        }
    }
    if pkm_3ds::looks(d) {
        if let Ok(t) = pkm_3ds::parse(d) {
            return Some(t);
        }
    }
    if pkm_switch::looks(d) {
        if let Ok(t) = pkm_switch::parse(d) {
            return Some(t);
        }
    }
    if pkm_nds::looks(d) {
        if let Ok(t) = pkm_nds::parse(d) {
            return Some(t);
        }
    }
    if pokemon3::looks(d) {
        if let Ok(t) = pokemon3::parse(d) {
            return Some(t);
        }
    }
    if goldensun::looks(d) {
        if let Ok(t) = goldensun::parse(d) {
            return Some(t);
        }
    }
    if bethesda::looks(d) {
        if let Ok(t) = bethesda::parse(d) {
            return Some(t);
        }
    }
    if gow::looks_2018(d) {
        if let Ok(t) = gow::parse_2018(d) {
            return Some(t);
        }
    }
    if gow::looks_ragnarok(d) {
        if let Ok(t) = gow::parse_ragnarok(d) {
            return Some(t);
        }
    }
    if mea::looks(d) {
        if let Ok(t) = mea::parse(d) {
            return Some(t);
        }
    }
    if ds2::looks_data(d) {
        if let Ok(t) = ds2::parse(d) {
            return Some(t);
        }
    }
    if ds1::looks_data(d) {
        if let Ok(t) = ds1::parse(d) {
            return Some(t);
        }
    }
    if ffxv::looks(d) {
        if let Ok(t) = ffxv::parse(d) {
            return Some(t);
        }
    }
    if kiwami::looks(d) {
        if let Ok(t) = kiwami::parse(d) {
            return Some(t);
        }
    }
    if ishin::looks(d) {
        if let Ok(t) = ishin::parse(d) {
            return Some(t);
        }
    }
    if yakuza_old::looks(d) {
        if let Ok(t) = yakuza_old::parse(d) {
            return Some(t);
        }
    }
    if yakuza0::looks(d) {
        if let Ok(t) = yakuza0::parse(d) {
            return Some(t);
        }
    }
    if metro::looks(d) {
        if let Ok(t) = metro::parse(d) {
            return Some(t);
        }
    }
    if morrowind::looks(d) {
        if let Ok(t) = morrowind::parse(d) {
            return Some(t);
        }
    }
    if oblivion::looks(d) {
        if let Ok(t) = oblivion::parse(d) {
            return Some(t);
        }
    }
    if sv6::looks(d) {
        if let Ok(t) = sv6::parse(d) {
            return Some(t);
        }
    }
    if sv4::looks(d) {
        if let Ok(t) = sv4::parse(d) {
            return Some(t);
        }
    }
    if d.starts_with(b"OTTN") && ottd::looks(d) {
        if let Ok(t) = ottd::parse(d) {
            return Some(t);
        }
    }
    if grimrock::looks(d) {
        if let Ok(t) = grimrock::parse(d) {
            return Some(t);
        }
    }
    if smrpg::looks(d) {
        if let Ok(t) = smrpg::parse(d) {
            return Some(t);
        }
    }
    if ttyd::looks(d) {
        if let Ok(t) = ttyd::parse(d) {
            return Some(t);
        }
    }
    if aria::looks(d) {
        if let Ok(t) = aria::parse(d) {
            return Some(t);
        }
    }
    if advancewars::looks(d) {
        if let Ok(t) = advancewars::parse(d) {
            return Some(t);
        }
    }
    if fe7::looks(d) {
        if let Ok(t) = fe7::parse(d) {
            return Some(t);
        }
    }
    if khcom::looks(d) {
        if let Ok(t) = khcom::parse(d) {
            return Some(t);
        }
    }
    if supermetroid::looks(d) {
        if let Ok(t) = supermetroid::parse(d) {
            return Some(t);
        }
    }
    if oracle::looks(d) {
        if let Ok(t) = oracle::parse(d) {
            return Some(t);
        }
    }
    if mysticquest::looks(d) {
        if let Ok(t) = mysticquest::parse(d) {
            return Some(t);
        }
    }
    if secretofmana::looks(d) {
        if let Ok(t) = secretofmana::parse(d) {
            return Some(t);
        }
    }
    if chronotrigger::looks(d) {
        if let Ok(t) = chronotrigger::parse(d) {
            return Some(t);
        }
    }
    if ff6snes::looks(d) {
        if let Ok(t) = ff6snes::parse(d) {
            return Some(t);
        }
    }
    if zelda_lttp::looks(d) {
        if let Ok(t) = zelda_lttp::parse(d) {
            return Some(t);
        }
    }
    if nintendo::ki_looks(d) {
        if let Ok(t) = nintendo::parse_ki(d) {
            return Some(t);
        }
    }
    if nintendo::tkc_looks(d) {
        if let Ok(t) = nintendo::parse_tkc(d) {
            return Some(t);
        }
    }
    if nintendo::mk7_looks(d) {
        if let Ok(t) = nintendo::parse_mk7(d) {
            return Some(t);
        }
    }
    if nintendo::skc_looks(d) {
        if let Ok(t) = nintendo::parse_skc(d) {
            return Some(t);
        }
    }
    if nintendo::smash_looks(d) {
        if let Ok(t) = nintendo::parse_smash(d) {
            return Some(t);
        }
    }
    if c2ar::looks(d) {
        if let Ok(t) = c2ar::parse(d) {
            return Some(t);
        }
    }
    if minishcap::looks(d) {
        if let Ok(t) = minishcap::parse(d) {
            return Some(t);
        }
    }
    if totk::looks(d) {
        if let Ok(t) = totk::parse(d) {
            return Some(t);
        }
    }
    if botw::looks(d) {
        if let Ok(t) = botw::parse(d) {
            return Some(t);
        }
    }
    if mldt::looks(d) {
        if let Ok(t) = mldt::parse(d) {
            return Some(t);
        }
    }
    if xc3::looks(d) {
        if let Ok(t) = xc3::parse(d) {
            return Some(t);
        }
    }
    if sm64::looks(d) {
        if let Ok(t) = sm64::parse(d) {
            return Some(t);
        }
    }
    if sw4ii::looks(d) {
        if let Ok(t) = sw4ii::parse(d) {
            return Some(t);
        }
    }
    if aot::looks(d) {
        if let Ok(t) = aot::parse(d) {
            return Some(t);
        }
    }
    if dw7xl::looks(d) {
        if let Ok(t) = dw7xl::parse(d) {
            return Some(t);
        }
    }
    if wo3u::looks(d) {
        if let Ok(t) = wo3u::parse(d) {
            return Some(t);
        }
    }
    if sw5::looks(d) {
        if let Ok(t) = sw5::parse(d) {
            return Some(t);
        }
    }
    if stars::looks(d) {
        if let Ok(t) = stars::parse(d) {
            return Some(t);
        }
    }
    if wo1::looks(d) {
        if let Ok(t) = wo1::parse(d) {
            return Some(t);
        }
    }
    if sw2::looks(d) {
        if let Ok(t) = sw2::parse(d) {
            return Some(t);
        }
    }
    if dw4h::looks(d) {
        if let Ok(t) = dw4h::parse(d) {
            return Some(t);
        }
    }
    if wo4::looks(d) {
        if let Ok(t) = wo4::parse(d) {
            return Some(t);
        }
    }
    if factorio::looks(d) {
        if let Ok(t) = factorio::parse(d) {
            return Some(t);
        }
    }
    if civ4::looks(d) {
        if let Ok(t) = civ4::parse(d) {
            return Some(t);
        }
    }
    if stalker::looks(d) {
        if let Ok(t) = stalker::parse(d) {
            return Some(t);
        }
    }
    if legendofmana::looks(d) {
        if let Ok(t) = legendofmana::parse(d) {
            return Some(t);
        }
    }
    if mafia3::looks(d) {
        if let Ok(t) = mafia3::parse(d) {
            return Some(t);
        }
    }
    if farcry4::looks(d) {
        if let Ok(t) = farcry4::parse(d) {
            return Some(t);
        }
    }
    if nioh2::looks(d) {
        if let Ok(t) = nioh2::parse(d) {
            return Some(t);
        }
    }
    if nioh3::looks(d) {
        if let Ok(t) = nioh3::parse(d) {
            return Some(t);
        }
    }
    if bayonetta::looks(d) {
        if let Ok(t) = bayonetta::parse(d) {
            return Some(t);
        }
    }
    if edf5::looks(d) {
        if let Ok(t) = edf5::parse(d) {
            return Some(t);
        }
    }
    if bloodborne::looks(d) {
        if let Ok(t) = bloodborne::parse(d) {
            return Some(t);
        }
    }
    if ninokuni::looks(d) {
        if let Ok(t) = ninokuni::parse(d) {
            return Some(t);
        }
    }
    if falcom_cs::looks_cs4(d) {
        if let Ok(t) = falcom_cs::parse_cs4(d) {
            return Some(t);
        }
    }
    if falcom_cs::looks_cs3(d) {
        if let Ok(t) = falcom_cs::parse_cs3(d) {
            return Some(t);
        }
    }
    if falcom::looks_sky3(d) {
        if let Ok(t) = falcom::parse_sky3(d) {
            return Some(t);
        }
    }
    if falcom::looks_cs1(d) {
        if let Ok(t) = falcom::parse_cs1(d) {
            return Some(t);
        }
    }
    if heroes3::looks(d) {
        if let Ok(t) = heroes3::parse(d) {
            return Some(t);
        }
    }
    if moo2::looks(d) {
        if let Ok(t) = moo2::parse(d) {
            return Some(t);
        }
    }
    if gust::looks(d) {
        if let Ok(t) = gust::parse(d) {
            return Some(t);
        }
    }
    if ryza::looks(d) {
        if let Ok(t) = ryza::parse(d) {
            return Some(t);
        }
    }
    if disgaea::looks(d) {
        if let Ok(t) = disgaea::parse(d) {
            return Some(t);
        }
    }
    if neptunia::looks(d) {
        if let Ok(t) = neptunia::parse(d) {
            return Some(t);
        }
    }
    if xenoverse2::looks(d) {
        if let Ok(t) = xenoverse2::parse(d) {
            return Some(t);
        }
    }
    if ysf::looks(d) {
        if let Ok(t) = ysf::parse(d) {
            return Some(t);
        }
    }
    if galaxy::looks(d) {
        if let Ok(t) = galaxy::parse(d) {
            return Some(t);
        }
    }
    if melee::looks(d) {
        if let Ok(t) = melee::parse(d) {
            return Some(t);
        }
    }
    if twilight::looks(d) {
        if let Ok(t) = twilight::parse(d) {
            return Some(t);
        }
    }
    if windwaker::looks(d) {
        if let Ok(t) = windwaker::parse(d) {
            return Some(t);
        }
    }
    if luigi::looks(d) {
        if let Ok(t) = luigi::parse(d) {
            return Some(t);
        }
    }
    if sunshine::looks(d) {
        if let Ok(t) = sunshine::parse(d) {
            return Some(t);
        }
    }
    if mk64::looks(d) {
        if let Ok(t) = mk64::parse(d) {
            return Some(t);
        }
    }
    if goldeneye::looks(d) {
        if let Ok(t) = goldeneye::parse(d) {
            return Some(t);
        }
    }
    if banjokazooie::looks(d) {
        if let Ok(t) = banjokazooie::parse(d) {
            return Some(t);
        }
    }
    if donkeykong64::looks(d) {
        if let Ok(t) = donkeykong64::parse(d) {
            return Some(t);
        }
    }
    if banjotooie::looks(d) {
        if let Ok(t) = banjotooie::parse(d) {
            return Some(t);
        }
    }
    if papermario::looks(d) {
        if let Ok(t) = papermario::parse(d) {
            return Some(t);
        }
    }
    if majora::looks(d) {
        if let Ok(t) = majora::parse(d) {
            return Some(t);
        }
    }
    if zelda64::looks(d) {
        if let Ok(t) = zelda64::parse(d) {
            return Some(t);
        }
    }
    if smash64::looks(d) {
        if let Ok(t) = smash64::parse(d) {
            return Some(t);
        }
    }
    if fzerox::looks(d) {
        if let Ok(t) = fzerox::parse(d) {
            return Some(t);
        }
    }
    if goemon::looks1(d) {
        if let Ok(t) = goemon::parse1(d) {
            return Some(t);
        }
    }
    if goemon::looks2(d) {
        if let Ok(t) = goemon::parse2(d) {
            return Some(t);
        }
    }
    if gex64::looks(d) {
        if let Ok(t) = gex64::parse(d) {
            return Some(t);
        }
    }
    if alphaprotocol::looks(d) {
        if let Ok(t) = alphaprotocol::parse(d) {
            return Some(t);
        }
    }
    if wukong::looks(d) {
        if let Ok(t) = wukong::parse(d) {
            return Some(t);
        }
    }
    if isaac::looks(d) {
        if let Ok(t) = isaac::parse(d) {
            return Some(t);
        }
    }
    if saltsanc::looks(d) {
        if let Ok(t) = saltsanc::parse(d) {
            return Some(t);
        }
    }
    if lego_tss::looks(d) {
        if let Ok(t) = lego_tss::parse(d) {
            return Some(t);
        }
    }
    if lego_classic::looks(d) {
        if let Ok(t) = lego_classic::parse(d) {
            return Some(t);
        }
    }
    if borderlands1::looks(d) {
        if let Ok(t) = borderlands1::parse(d) {
            return Some(t);
        }
    }
    if evil_within::looks(d) {
        if let Ok(t) = evil_within::parse(d) {
            return Some(t);
        }
    }
    if wreckfest::looks(d) {
        if let Ok(t) = wreckfest::parse(d) {
            return Some(t);
        }
    }
    if genzero::looks(d) {
        if let Ok(t) = genzero::parse(d) {
            return Some(t);
        }
    }
    if nier_replicant::looks(d) {
        if let Ok(t) = nier_replicant::parse(d) {
            return Some(t);
        }
    }
    if dmc1::looks(d) {
        if let Ok(t) = dmc1::parse(d) {
            return Some(t);
        }
    }
    if ys8::looks(d) {
        if let Ok(t) = ys8::parse(d) {
            return Some(t);
        }
    }
    if gothic::looks(d) {
        if let Ok(t) = gothic::parse(d) {
            return Some(t);
        }
    }
    if saofb::looks(d) {
        if let Ok(t) = saofb::parse(d) {
            return Some(t);
        }
    }
    if chronicon::looks(d) {
        if let Ok(t) = chronicon::parse(d) {
            return Some(t);
        }
    }
    if ftl::looks(d) {
        if let Ok(t) = ftl::parse(d) {
            return Some(t);
        }
    }
    if sow::looks(d) {
        if let Ok(t) = sow::parse(d) {
            return Some(t);
        }
    }
    if xenoverse1::looks(d) {
        if let Ok(t) = xenoverse1::parse(d) {
            return Some(t);
        }
    }
    if dq11::looks(d) {
        if let Ok(t) = dq11::parse(d) {
            return Some(t);
        }
    }
    if koei::looks(d) {
        if let Ok(t) = koei::parse(d) {
            return Some(t);
        }
    }
    if ori::looks(d) {
        if let Ok(t) = ori::parse(d) {
            return Some(t);
        }
    }
    if forest::looks(d) {
        if let Ok(t) = forest::parse(d) {
            return Some(t);
        }
    }
    if adf::looks(d) {
        if let Ok(t) = adf::parse(d) {
            return Some(t);
        }
    }
    if jwe::looks(d) {
        if let Ok(t) = jwe::parse(d) {
            return Some(t);
        }
    }
    if astlibra::looks(d) {
        if let Ok(t) = astlibra::parse(d) {
            return Some(t);
        }
    }
    if cave_story::looks(d) {
        if let Ok(t) = cave_story::parse(d) {
            return Some(t);
        }
    }
    if sonic_mania::looks(d) {
        if let Ok(t) = sonic_mania::parse(d) {
            return Some(t);
        }
    }
    if ff13::looks(d) {
        if let Ok(t) = ff13::parse(d) {
            return Some(t);
        }
    }
    if p5r::looks(d) {
        if let Ok(t) = p5r::parse(d) {
            return Some(t);
        }
    }
    if dead_rising::looks_dr1(d) {
        if let Ok(t) = dead_rising::parse_dr1(d) {
            return Some(t);
        }
    }
    if dead_rising::looks_dr2(d) {
        if let Ok(t) = dead_rising::parse_dr2(d) {
            return Some(t);
        }
    }
    if dead_rising::looks_otr(d) {
        if let Ok(t) = dead_rising::parse_otr(d) {
            return Some(t);
        }
    }
    if ffx2::looks_ffx(d) {
        if let Ok(t) = ffx2::parse_ffx(d) {
            return Some(t);
        }
    }
    if ffx2::looks(d) {
        if let Ok(t) = ffx2::parse(d) {
            return Some(t);
        }
    }
    if let Ok(t) = bsinfinite::parse(d) {
        return Some(t);
    }
    if let Ok(t) = dishonored1::parse(d) {
        return Some(t);
    }
    if sky1st::looks(d) {
        if let Ok(t) = sky1st::parse(d) {
            return Some(t);
        }
    }
    if rf4s::looks(d) {
        if let Ok(t) = rf4s::parse(d) {
            return Some(t);
        }
    }
    if kh3::looks(d) {
        if let Ok(t) = kh3::parse(d) {
            return Some(t);
        }
    }
    if p4g::looks(d) {
        if let Ok(t) = p4g::parse(d) {
            return Some(t);
        }
    }
    if forspoken::looks(d) {
        if let Ok(t) = forspoken::parse(d) {
            return Some(t);
        }
    }
    if ao::looks(d) {
        if let Ok(t) = ao::parse(d) {
            return Some(t);
        }
    }
    if p3p::looks(d) {
        if let Ok(t) = p3p::parse(d) {
            return Some(t);
        }
    }
    if kenshi::looks(d) {
        if let Ok(t) = kenshi::parse(d) {
            return Some(t);
        }
    }
    if kenshi::looks_platoon(d) {
        if let Ok(t) = kenshi::parse_platoon(d) {
            return Some(t);
        }
    }
    if witcher3::looks(d) {
        if let Ok(t) = witcher3::parse(d) {
            return Some(t);
        }
    }
    if dl1::looks(d) {
        if let Ok(t) = dl1::parse(d) {
            return Some(t);
        }
    }
    if sgd::looks(d) {
        if let Ok(t) = sgd::parse(d) {
            return Some(t);
        }
    }
    if ff9::looks(d) {
        if let Ok(t) = ff9::parse(d) {
            return Some(t);
        }
    }
    if ff7r::looks(d) {
        if let Ok(t) = ff7r::parse(d) {
            return Some(t);
        }
    }
    if ff7::looks(d) {
        if let Ok(t) = ff7::parse(d) {
            return Some(t);
        }
    }
    if grimdawn::looks(d) {
        if let Ok(t) = grimdawn::parse(d) {
            return Some(t);
        }
    }
    if titanquest::looks(d) {
        if let Ok(t) = titanquest::parse(d) {
            return Some(t);
        }
    }
    if torchlight2::looks(d) {
        if let Ok(t) = torchlight2::parse(d) {
            return Some(t);
        }
    }
    if ff16::looks_save(d) {
        if let Ok(t) = ff16::parse_save(d) {
            return Some(t);
        }
    }
    if nier::looks(d) {
        if let Ok(t) = nier::parse(d) {
            return Some(t);
        }
    }
    if jedi::looks(d) {
        if let Ok(t) = jedi::parse(d) {
            return Some(t);
        }
    }
    if wd2::looks(d) {
        if let Ok(t) = wd2::parse(d) {
            return Some(t);
        }
    }
    if sr4::looks(d) {
        if let Ok(t) = sr4::parse(d) {
            return Some(t);
        }
    }
    if sr3::looks(d) {
        if let Ok(t) = sr3::parse(d) {
            return Some(t);
        }
    }
    if sa2chao::looks(d) {
        if let Ok(t) = sa2chao::parse(d) {
            return Some(t);
        }
    }
    if tov::looks(d) {
        if let Ok(t) = tov::parse(d) {
            return Some(t);
        }
    }
    if arkhamcity::looks(d) {
        if let Ok(t) = arkhamcity::parse(d) {
            return Some(t);
        }
    }
    if gtasa::looks(d) {
        if let Ok(t) = gtasa::parse(d) {
            return Some(t);
        }
    }
    if gta4::looks(d) {
        if let Ok(t) = gta4::parse(d) {
            return Some(t);
        }
    }
    if gta3::looks(d) {
        if let Ok(t) = gta3::parse(d) {
            return Some(t);
        }
    }
    if tos::looks(d) {
        if let Ok(t) = tos::parse(d) {
            return Some(t);
        }
    }
    if pvz::looks(d) {
        if let Ok(t) = pvz::parse(d) {
            return Some(t);
        }
    }
    if sims4::looks(d) {
        if let Ok(t) = sims4::parse(d) {
            return Some(t);
        }
    }
    if sims3::looks(d) {
        if let Ok(t) = sims3::parse(d) {
            return Some(t);
        }
    }
    if sims2::looks(d) {
        if let Ok(t) = sims2::parse(d) {
            return Some(t);
        }
    }
    if sims1::looks(d) {
        if let Ok(t) = sims1::parse(d) {
            return Some(t);
        }
    }
    if fos::looks(d) {
        if let Ok(t) = fos::parse(d) {
            return Some(t);
        }
    }
    if fallout12::looks(d) {
        if let Ok(t) = fallout12::parse(d) {
            return Some(t);
        }
    }
    if deusex::looks(d) {
        if let Ok(t) = deusex::parse(d) {
            return Some(t);
        }
    }
    if half_life::looks(d) {
        if let Ok(t) = half_life::parse(d) {
            return Some(t);
        }
    }
    if d2s::looks(d) {
        if let Ok(t) = d2s::parse(d) {
            return Some(t);
        }
    }
    if d2i::looks(d) {
        if let Ok(t) = d2i::parse(d) {
            return Some(t);
        }
    }
    if infinity::looks(d) {
        if let Ok(t) = infinity::parse(d) {
            return Some(t);
        }
    }
    if dragonage::looks(d) {
        if let Ok(t) = dragonage::parse(d) {
            return Some(t);
        }
    }
    if greedfall::looks(d) {
        if let Ok(t) = greedfall::parse(d) {
            return Some(t);
        }
    }
    if civ6::looks(d) {
        if let Ok(t) = civ6::parse(d) {
            return Some(t);
        }
    }
    if atomic_heart::stream_looks(d) {
        if let Ok(t) = atomic_heart::parse(d) {
            return Some(t);
        }
    }
    if sn2::looks(d) {
        if let Ok(t) = sn2::parse(d) {
            return Some(t);
        }
    }
    if xcom2::looks(d) {
        if let Ok(t) = xcom2::parse(d) {
            return Some(t);
        }
    }
    if xcom_eu::looks(d) {
        if let Ok(t) = xcom_eu::parse(d) {
            return Some(t);
        }
    }
    if me1::looks(d) {
        if let Ok(t) = me1::parse(d) {
            return Some(t);
        }
    }
    if me1le::looks(d) {
        if let Ok(t) = me1le::parse(d) {
            return Some(t);
        }
    }
    if masseffect::looks(d) {
        if let Ok(t) = masseffect::parse(d) {
            return Some(t);
        }
    }
    if fromsoft::detect(d).is_some() {
        if let Ok(t) = fromsoft::parse(d) {
            return Some(t);
        }
    }
    if cairn::looks(d) {
        if let Ok(t) = cairn::parse(d) {
            return Some(t);
        }
    }
    if terraria::looks(d) {
        if let Ok(t) = terraria::parse(d) {
            return Some(t);
        }
    }
    if terraria_world::looks(d) {
        if let Ok(t) = terraria_world::parse(d) {
            return Some(t);
        }
    }
    if oni::looks(d) {
        if let Ok(t) = oni::parse(d) {
            return Some(t);
        }
    }
    if wasteland3::looks(d) {
        if let Ok(t) = wasteland3::parse(d) {
            return Some(t);
        }
    }
    if valheim::looks(d) {
        if let Ok(t) = valheim::parse(d) {
            return Some(t);
        }
    }
    if rimworld::looks(d) {
        if let Ok(t) = rimworld::parse(d) {
            return Some(t);
        }
    }
    if pdx::looks(d) {
        if let Ok(t) = pdx::parse(d) {
            return Some(t);
        }
    }
    if borderlands::looks(d) {
        if let Ok(t) = borderlands::parse(d) {
            return Some(t);
        }
    }
    if mgsv::looks(d) {
        if let Ok(t) = mgsv::parse(d) {
            return Some(t);
        }
    }
    if totalwar::looks(d) {
        if let Ok(t) = totalwar::parse(d) {
            return Some(t);
        }
    }
    if borderlands3::looks(d) {
        if let Ok(t) = borderlands3::parse(d) {
            return Some(t);
        }
    }
    if darkest::looks(d) {
        if let Ok(t) = darkest::parse(d) {
            return Some(t);
        }
    }
    if octopath::looks(d) {
        if let Ok(t) = octopath::parse(d) {
            return Some(t);
        }
    }
    if p3r::looks(d) {
        if let Ok(t) = p3r::parse(d) {
            return Some(t);
        }
    }
    if midnight_suns::looks(d) {
        if let Ok(t) = midnight_suns::parse(d) {
            return Some(t);
        }
    }
    if gears_tactics::looks(d) {
        if let Ok(t) = gears_tactics::parse(d) {
            return Some(t);
        }
    }
    if d.starts_with(b"GVAS") {
        let mut t = gvas::parse(d).ok()?;
        if ttgames::is_lego(&t.view) {
            t.kind_name = ttgames::KIND.into();
        } else if t.view.pointer("/Player/currentMoney").is_some() && t.view.pointer("/unitParameterList").is_some() && t.view.pointer("/visionList").is_some() {
            t.kind_name = ffr::KIND.into();
        }
        return Some(t);
    }
    if autostrong::is_plain(d) {
        if let Ok(t) = ree::parse_at(d, 0x20) {
            return Some(t);
        }
    }
    if ree::is_plain_dsss(d) {
        if let Ok(t) = ree::parse_at(d, ree::PLAIN_DSSS_HEADER) {
            return Some(t);
        }
    }
    if ree::looks(d) {
        if let Ok(t) = ree::parse(d) {
            return Some(t);
        }
    }
    if d.starts_with(&[4, 8]) {
        if let Ok(t) = marshal::parse(d) {
            return Some(t);
        }
    }
    if pillars::looks(d) {
        if let Ok(t) = pillars::parse(d) {
            return Some(t);
        }
    }
    if nrbf::looks(d) {
        if let Ok(t) = nrbf::parse(d) {
            return Some(t);
        }
    }
    if let Ok(t) = nbt::parse(d) {
        return Some(t);
    }
    if bsonf::looks(d) {
        if let Ok(t) = bsonf::parse(d) {
            return Some(t);
        }
    }
    None
}

/// BioWare Aurora saves (KOTOR 1 and 2, Neverwinter Nights). `path` finds the files kept
/// beside a save (KOTOR's savenfo.res names the module the player is in).
pub fn parse_aurora(d: &[u8], path: Option<&std::path::Path>) -> Option<TreeDoc> {
    if kotor::looks(d) {
        return kotor::parse(d, path).ok();
    }
    if nwn::looks(d) {
        return nwn::parse(d, path).ok();
    }
    if xcomdat::looks(d, path) {
        return xcomdat::parse(d).ok();
    }
    None
}

/// Binary formats without a signature: only tried on data that isn't text, and each
/// one must decode the whole input exactly.
pub fn parse_binary_late(d: &[u8]) -> Option<TreeDoc> {
    if d.len() > 2 && (1..=16).contains(&d[0]) && b"T-01NS".contains(&d[1]) {
        if let Ok(t) = luabins::parse(d) {
            return Some(t);
        }
    }
    if ninesols::looks(d) {
        if let Ok(t) = ninesols::parse(d) {
            return Some(t);
        }
    }
    godot::parse(d).ok().or_else(|| msgpack::parse(d).ok()).or_else(|| cbor::parse(d).ok())
}

/// Text formats. Ambiguous ones (YAML, TOML) are only trusted by file extension.
pub fn parse_text(text: &str, ext: &str) -> Option<TreeDoc> {
    if openxcom::looks(text) {
        if let Ok(doc) = openxcom::parse(text) {
            return Some(doc);
        }
    }
    if roadhog::looks(text.as_bytes()) {
        if let Ok(doc) = roadhog::parse(text.as_bytes()) {
            return Some(doc);
        }
    }
    if necesse::looks(text.as_bytes()) {
        if let Ok(doc) = necesse::parse(text.as_bytes()) {
            return Some(doc);
        }
    }
    if obsidian::looks(text) {
        if let Ok(doc) = obsidian::parse(text) {
            return Some(doc);
        }
    }
    if let Some(doc) = undertale::parse(text) {
        return Some(doc);
    }
    if let Some(doc) = es3::parse(text) {
        return Some(doc);
    }
    if tunic::looks(text) {
        if let Ok(doc) = tunic::parse(text) {
            return Some(doc);
        }
    }
    if sii::looks(text) {
        if let Ok(doc) = sii::parse(text) {
            return Some(doc);
        }
    }
    let t = text.trim_start();
    if mechanicus::looks(text) {
        if let Ok(doc) = mechanicus::parse(text) {
            return Some(doc);
        }
    }
    if planet_crafter::looks(text) {
        if let Ok(doc) = planet_crafter::parse(text) {
            return Some(doc);
        }
    }
    if prison::looks(text) {
        if let Ok(doc) = prison::parse(text) {
            return Some(doc);
        }
    }
    if ksp::looks(text) {
        if let Ok(doc) = ksp::parse(text) {
            return Some(doc);
        }
    }
    if moai::looks(t) {
        if let Ok(doc) = moai::parse(text) {
            return Some(doc);
        }
    }
    if lua::looks_dst_session(t) {
        if let Ok(doc) = lua::parse_dst_session(text) {
            return Some(doc);
        }
    }
    if lua::looks(t) {
        if let Ok(doc) = lua::parse(text) {
            return Some(doc);
        }
    }
    if t.starts_with("<save><version>") {
        if let Ok(doc) = wasteland2::parse(text) {
            return Some(doc);
        }
    }
    if t.starts_with("<?xml") && t.get(..400).is_some_and(|h| h.contains("type=\"sSave::saveDataAllDA\"")) {
        return xml::parse_named(text, "Dragon's Dogma: Dark Arisen save").ok();
    }
    if t.starts_with("<SaveGame>") && t.get(..300).is_some_and(|h| h.contains("type=\"cLuxSaveGame_SaveData\"")) {
        return xml::parse_named(text, "Amnesia save").ok();
    }
    if t.starts_with('<') {
        if geometrydash::looks(t) {
            if let Ok(doc) = geometrydash::parse(text) {
                return Some(doc);
            }
        }
        if t.contains("<plist") {
            if let Ok(doc) = plistf::parse(text.as_bytes()) {
                return Some(doc);
            }
        }
        return match xml::parse(text) {
            Ok(doc) => Some(doc),
            // A late-game X4 save too big for the tree: its credits alone.
            Err(e) if e == xml::TOO_BIG && x4::looks(text) => {
                let doc = x4::parse(text).ok()?;
                let _ = crate::progress::take_too_big();
                Some(doc)
            }
            Err(_) => None,
        };
    }
    if bl4::looks(t) {
        if let Ok(doc) = bl4::parse(text) {
            return Some(doc);
        }
    }
    match ext {
        "yaml" | "yml" => return yaml::parse(text).ok(),
        "toml" => return tomlf::parse(text).ok(),
        _ => {}
    }
    ini::parse(text, ext).ok()
}

/// Windows-1252 byte to character (older Paradox and Bethesda text).
pub(crate) fn bethesda_cp1252(b: u8) -> char {
    bethesda::cp1252(b)
}

/// Text in the player's Windows code page: UTF-8, Windows-1251 for Cyrillic, else Windows-1252.
pub(crate) fn bethesda_legacy_text(b: &[u8]) -> String {
    bethesda::legacy_text(b)
}

/// Character to Windows-1252 byte, if it has one.
pub(crate) fn bethesda_cp1252_encode(c: char) -> Option<u8> {
    if (c as u32) < 0x80 || (0xA0..=0xFF).contains(&(c as u32)) {
        return Some(c as u32 as u8);
    }
    (0x80..=0x9Fu8).find(|&b| bethesda::cp1252(b) == c)
}

/// CRC-32/BZIP2 (MSB-first, polynomial 0x04C11DB7), as XCOM uses.
pub(crate) fn crc32_bzip2(d: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = (i as u32) << 24;
            for _ in 0..8 {
                c = if c & 0x8000_0000 != 0 { (c << 1) ^ 0x04C1_1DB7 } else { c << 1 };
            }
            *e = c;
        }
        t
    });
    !d.iter().fold(0xFFFF_FFFFu32, |c, &b| (c << 8) ^ t[((c >> 24) as u8 ^ b) as usize])
}

/// CRC-32 with the 0xEDB88320 polynomial, from register `c` and without any inversion: what
/// the bit-by-bit loops `c ^= byte; 8 × c = (c >> 1) ^ (0xEDB88320 & -(c & 1))` give, worked a
/// byte at a time from a table.
pub(crate) fn crc32_raw(mut c: u32, d: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    for &b in d {
        c = (c >> 8) ^ TABLE[((c ^ u32::from(b)) & 0xFF) as usize];
    }
    c
}

/// Where `needle` first appears in `hay`: `hay.windows(needle.len()).position(|w| w == needle)`,
/// skipping eight positions at a time where the needle's first two bytes can't start.
pub(crate) fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let n = needle.len();
    assert!(n > 0, "window size must be non-zero");
    let last = hay.len().checked_sub(n)?;
    let first = needle[0];
    let second = needle.get(1).copied();
    // A lane of `x` that is zero gets its top bit set here (other lanes may too, but no zero
    // lane is missed).
    let zeros = |x: u64| x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080;
    let word = |at: usize| hay.get(at..at + 8).map(|w| u64::from_le_bytes(w.try_into().unwrap()));
    let mut i = 0;
    while i <= last {
        let a = word(i).map(|w| zeros(w ^ u64::from_ne_bytes([first; 8])));
        let b = match second {
            Some(s) => word(i + 1).map(|w| zeros(w ^ u64::from_ne_bytes([s; 8]))),
            None => Some(u64::MAX),
        };
        if let (Some(a), Some(b)) = (a, b) {
            if a & b == 0 {
                i += 8;
                continue;
            }
        }
        let end = (i + 8).min(last + 1);
        if let Some(j) = (i..end).find(|&j| hay[j] == first && &hay[j..j + n] == needle) {
            return Some(j);
        }
        i = end;
    }
    None
}

#[cfg(test)]
mod crc_tests {
    #[test]
    fn find_bytes_matches_windows() {
        let hay: Vec<u8> = (0..3000u32).map(|i| b"abcab\0zabq"[(i.wrapping_mul(2_654_435_761) >> 20) as usize % 10]).collect();
        for needle in [&b"a"[..], b"ab", b"abc", b"zab\0", b"cabab", b"abcabc", b"\0\0\0", b"q", b"bz", b"qq", b"x"] {
            for from in [0, 1, 7, 8, 9, 2990, 2995, 2999, 3000] {
                let h = &hay[from..];
                assert_eq!(super::find_bytes(h, needle), h.windows(needle.len()).position(|w| w == needle), "{needle:?} from {from}");
            }
        }
        assert_eq!(super::find_bytes(b"xxxxxxxxxxxxxxxxxxxxxxxxxxxab", b"ab"), Some(27));
    }

    #[test]
    fn crc32_raw_matches_the_bitwise_loop() {
        let d: Vec<u8> = (0..5000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        for start in [0u32, 0x1F_3FFC, 0xFFFF_FFFF] {
            let mut c = start;
            for &b in &d {
                c ^= u32::from(b);
                for _ in 0..8 {
                    c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
                }
            }
            assert_eq!(super::crc32_raw(start, &d), c);
        }
        let mut z = flate2::Crc::new();
        z.update(&d);
        assert_eq!(!super::crc32_raw(!0, &d), z.sum());
    }
}
