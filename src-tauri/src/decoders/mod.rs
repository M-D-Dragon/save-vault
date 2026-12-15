//! Décodeurs, déchiffreurs, décompresseurs, conteneurs et correctifs de sommes de contrôle
//! portés depuis `universal-save-editor` pour couvrir plus de 670 jeux PC et consoles.

pub mod aot3_tables;
pub mod common;
pub mod companions;
pub mod console;
pub mod containers;
pub mod containers_extra;
pub mod crypto_games;
pub mod extra_ciphers;
pub mod indie_action;
pub mod koei_tecmo;
pub mod re_engine;
pub mod square_sega_atlus;
pub mod steam_keyed;
pub mod text_wrappers;

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;

use common::{
    deflate_pack, gunzip_strict, gzip_pack, inflate_raw_strict, inflate_strict, inflate_with_rest,
    is_recognisable, looks_zlib, png_find, png_replace, steam_id64, xor_key, zlib_pack,
};

pub use companions::{companion_files, fix_binary_checksums, sumfind};

/// Contexte d'ouverture transmis à chaque passe de déballage.
pub struct PeelContext<'a> {
    pub path: Option<&'a Path>,
    pub ext: String,
    pub password: Option<&'a str>,
    pub zip_entry: Option<&'a str>,
    pub zip_entries: Vec<String>,
    pub hint: Option<String>,
    pub skip_bnd4: bool,
    pub skip_renpy_zip: bool,
}

impl<'a> PeelContext<'a> {
    pub fn new(
        path: Option<&'a Path>,
        password: Option<&'a str>,
        zip_entry: Option<&'a str>,
    ) -> Self {
        let ext = path
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        Self {
            path,
            ext,
            password,
            zip_entry,
            zip_entries: Vec::new(),
            hint: None,
            skip_bnd4: false,
            skip_renpy_zip: false,
        }
    }
}

/// Couche spécifique à un moteur, un chiffrement ou un conteneur issu de `decoders/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameLayer {
    // --- Texte & wrappers simples ---
    RenpyPersistent { signed: bool },
    ZipEntry { archive: Arc<Vec<u8>>, name: String },
    LenJson,
    Shifted,
    CharXor { tail: Vec<u8> },
    JsonByPath { ends_with_newline: bool },
    Base64Lines { width: usize, crlf: bool },
    Base64Values { crlf: bool },
    RpgMzZlib,
    JsEscape,
    XorByte(u8),
    XorKey(String),
    Header { head: Arc<Vec<u8>>, key: &'static str, label: &'static str },
    ClickerHeroes,
    Keyed(crypto_games::KeyedWrap),
    NonFinite,
    LooseJson,
    Antimatter { kind: u8, version: String },
    NestedJson { paths: Vec<String>, pretty: bool },
    CookieClicker { wrap: text_wrappers::CookieWrap, plain: Arc<Vec<u8>> },
    Haxe { original: Arc<Vec<u8>> },

    // --- Chiffrement générique moteurs ---
    Es3 { password: String, iv: Vec<u8> },
    GodotEnc(crypto_games::GodotEnc),
    Terraria,
    HollowKnight,
    FalloutShelter,
    AxiomVerge,

    // --- Compression / conteneurs génériques & spéciaux ---
    Deflate,
    Zstd,
    GzipLax,
    Lz4Frame,
    Snappy,
    Xz,
    Bzip2,
    SizedZlib,
    SaveZlib,
    Evas,
    RemedyCrc { head: [u8; 8] },
    Es2Wrap { version: u32 },
    PngChunk { png: Arc<Vec<u8>>, chunk: [u8; 4] },

    // --- Capcom RE Engine ---
    Mandarin { original: Arc<Vec<u8>>, game: usize, user: u64 },
    Lime { original: Arc<Vec<u8>>, user: u64 },
    Citrus { original: Arc<Vec<u8>>, curve: usize, steam: u64 },
    Autostrong { game: usize },
    DsssPlain,

    // --- Steam ID / utilisateur ---
    Bl4 { user: Vec<u8> },
    Sw5 { account: u32, seed: u32 },
    Sow { user: u32 },
    DoomEternal { steam: u64, nonce: [u8; 12], name: String },
    Kh3 { account: String },

    // --- Square / Sega / Atlus ---
    Ff9,
    Ff13 { head: Arc<Vec<u8>> },
    Ff16 { png: Arc<Vec<u8>>, entry: usize, name: String },
    KhPng { png: Arc<Vec<u8>>, entry: usize, name: String },
    Ffpr { wrapped: square_sega_atlus::ffpr::Wrapped, bom: bool },
    Ffr { head: Arc<Vec<u8>> },
    Ffxv { foot: Arc<Vec<u8>> },
    Forspoken { foot: Arc<Vec<u8>> },
    Dq11 { header: Arc<Vec<u8>> },
    Dqb2 { header: Arc<Vec<u8>> },
    P3rSteam,
    P5r { head: Arc<Vec<u8>> },
    Ao { kai: Option<Arc<Vec<u8>>> },
    Saofb { tail: Arc<Vec<u8>> },
    Rgg(square_sega_atlus::rgg::Wrap),
    Fantasian { original: Arc<Vec<u8>>, record: square_sega_atlus::fantasian::Record },

    // --- Koei Tecmo ---
    Katana { kind: koei_tecmo::katana::Kind, plain: Arc<Vec<u8>> },
    Koei(koei_tecmo::koei::Wrap),
    Aot { first: bool, seed: u16 },
    Aot3 { original: Arc<Vec<u8>> },
    Wo4,
    Stars,
    Sw4ii,
    Dw7xl,

    // --- Indie & Action ---
    Scsc,
    Mgsv { key: &'static str },
    Mcd,
    LegoTt,
    Prey { header: Arc<Vec<u8>> },
    Edf5,
    Re5,
    Xenoverse2 { outer: Arc<Vec<u8>> },
    Mhw,
    Ysf,
    Disgaea { outer: Arc<Vec<u8>> },
    GrimDawn { seed: u32, plan: Arc<Vec<indie_action::grimdawn::Seg>> },
    Torchlight2,
    Payday2 { plain: Arc<Vec<u8>> },
    Bloodstained { tail: Arc<Vec<u8>> },
    Wwz { seed: u8 },
    MadMax { plain: Arc<Vec<u8>> },
    CrossCode { original: Arc<Vec<u8>> },
    GeometryDash { original: Arc<Vec<u8>> },
    DontStarve,
    HyperLightDrifter { head: Arc<Vec<u8>>, json: Arc<Vec<u8>> },
    PotionCraft,
    Wreckfest,
    BugFables { plain: Arc<Vec<u8>> },
    DeadIsland { original: Arc<Vec<u8>> },
    HotlineMiami { original: Arc<Vec<u8>> },
    SplitFiction(Arc<indie_action::splitfiction::Layout>),
    Torchlight(Arc<indie_action::torchlight::Wrap>),
    Chronicon(Arc<indie_action::chronicon::Wrap>),
    Anvil(indie_action::anvil::Wrap),
    Ptde,

    // --- Conteneurs ---
    Bnd4 { archive: Arc<Vec<u8>>, name: String, sum: containers::bnd4::Bnd4Sum, iv: Vec<u8> },
    Region { archive: Arc<Vec<u8>>, index: usize, kind: u8 },
    Astroneer,
    SizePrefixedGvas,
    Satisfactory { info: containers::uepack::SatInfo },
    Civ7 { info: containers::civ7::Info },
    Civ5 { header: Arc<Vec<u8>>, chunked: bool, trailer: Arc<Vec<u8>> },
    Kcd(containers::kcd::Packed),
    Nms { scrambled: bool },
    Stoneshard { salt: String },
    DeadCells { header: Arc<Vec<u8>> },
    MetroPlayer { head: Arc<Vec<u8>> },
    MetroDezp { layout: Arc<containers::metro::Dezp> },
    Supergiant { header: Arc<Vec<u8>> },
    Rdr1,
    Rdr2,
    Pbz(Arc<containers::pbz::Layout>),
    Ds1(Arc<containers::ds1::Wrap>),
    Ds2(Arc<containers::ds2::Wrap>),
    Wasteland3 { original: Arc<Vec<u8>> },
    Tld { wrapped: containers::tld::Wrapped },
    Borderlands { original: Arc<Vec<u8>>, plain: Arc<Vec<u8>> },
    Owlcat { archive: Arc<Vec<u8>> },
    Ddda,
    Sv6(containers::sv6::Packed),
    Sv4(containers::sv4::Packed),
    Underrail(containers::underrail::Packed),
    Ff8Pc(containers::ff8pc::Packed),
    GreedFall(containers::greedfall::Packed),
    Grimrock(containers::grimrock::Packed),
    Ottd(containers::ottd::Packed),

    // --- Conteneurs avancés ---
    JediFo(containers_extra::jedi::Packed),
    Ac8(containers_extra::ac8::Packed),
    Sn2(Arc<containers_extra::sn2::Layout>),
    AtomicHeart(Arc<containers_extra::atomic_heart::Layout>),
    Deathloop(Arc<containers_extra::deathloop::Layout>),
    OblivionRemastered(Arc<containers_extra::oblivion_remastered::Layout>),
    HogwartsDb { head: Arc<Vec<u8>>, size_at: usize, count_at: usize, tail: Arc<Vec<u8>>, block: u64 },
    Ue3Pkg(Arc<containers_extra::ue3pkg::Layout>),
    Bioshock { chunks: Arc<containers_extra::bioshock::Chunks> },
    Rgmh { original: Arc<Vec<u8>>, blocks: Arc<containers_extra::rgmh::Blocks> },
    Cdpr { prefix: Arc<Vec<u8>>, fzlc: usize, sizes: Vec<u32>, footer: Arc<Vec<u8>>, tagged: bool },
    Me1Le { block: u32 },
    Me1Header { header: Arc<Vec<u8>> },
    Xcom { header: Arc<Vec<u8>>, crc_at: usize, xcom2: bool, sizes: Vec<u32>, block: u32 },
    Copeck { pack: Arc<Vec<u8>>, name: String, entry: usize },
    FileBundle { files: Arc<Vec<(String, Vec<u8>)>>, name: String },
    Larian { archive: Arc<Vec<u8>>, file: String },
    PdxSav { original: Arc<Vec<u8>>, zip_at: usize },
    Wukong(extra_ciphers::wukong::Layout),
    Borderlands3(extra_ciphers::borderlands3::Layout),
    Dishonored2,
    Stalker { version: u32 },
    ArkhamCity(extra_ciphers::arkhamcity::Layout),
    Witcher2Dzip(extra_ciphers::witcher2::Layout),
    Veilguard(extra_ciphers::veilguard::Layout),
    Fable(extra_ciphers::fable::Layout),
    SleepingDogs(extra_ciphers::sleeping_dogs::Layout),
    Cobra { ver: [u8; 4], be_len: bool },
    Dxmd(extra_ciphers::dxmd::Layout),

    // --- Consoles & cartes mémoire ---
    Dci { header: Arc<Vec<u8>> },
    Vms { off: usize },
    Saturn { kind: console::saturn::Kind, original: Arc<Vec<u8>>, name: String },
    SaturnImage { kind: console::saturn::Image, image: Arc<Vec<u8>>, save: console::saturn::Save },
    PsSave { kind: console::pssave::Kind, original: Arc<Vec<u8>>, name: String },
    Ps2Card { image: Arc<Vec<u8>>, file: console::memcard::Ps2File },
    Ps1Card { image: Arc<Vec<u8>>, offset: usize, blocks: Vec<usize> },
    Dsv { footer: Arc<Vec<u8>> },
}

impl GameLayer {
    /// Libellé lisible en français affiché dans le bandeau de l'éditeur.
    pub fn label(&self) -> String {
        match self {
            GameLayer::RenpyPersistent { .. } => "Ren'Py persistent".into(),
            GameLayer::ZipEntry { name, .. } => format!("ZIP ({name})"),
            GameLayer::LenJson => "JSON préfixé par longueur .NET".into(),
            GameLayer::Shifted => "Aliens: Fireteam Elite (décalage octets)".into(),
            GameLayer::CharXor { .. } => "The Messenger (XOR caractères)".into(),
            GameLayer::JsonByPath { .. } => "Lignes JSON par chemin".into(),
            GameLayer::Base64Lines { .. } => "Base64 multi-lignes".into(),
            GameLayer::Base64Values { .. } => "Valeurs Base64 par ligne".into(),
            GameLayer::RpgMzZlib => "RPG Maker MZ (zlib)".into(),
            GameLayer::JsEscape => "Échappement JS (TyranoScript)".into(),
            GameLayer::XorByte(k) => format!("XOR octet (0x{k:02X})"),
            GameLayer::XorKey(k) => crypto_games::known_xor_label(k),
            GameLayer::Header { label, .. } => (*label).into(),
            GameLayer::ClickerHeroes => "Clicker Heroes (Deflate + Base64)".into(),
            GameLayer::Keyed(w) => w.label().into(),
            GameLayer::NonFinite => "JSON (NaN/Infinity)".into(),
            GameLayer::LooseJson => "JSON souple (Inscryption)".into(),
            GameLayer::Antimatter { .. } => "Antimatter Dimensions".into(),
            GameLayer::NestedJson { .. } => "JSON imbriqué dans chaînes".into(),
            GameLayer::CookieClicker { .. } => "Cookie Clicker".into(),
            GameLayer::Haxe { .. } => "Sérialisation Haxe".into(),
            GameLayer::Es3 { .. } => "Unity Easy Save 3 (AES-128-CBC)".into(),
            GameLayer::GodotEnc(_) => "Godot chiffré".into(),
            GameLayer::Terraria => "Terraria (.plr AES-CBC)".into(),
            GameLayer::HollowKnight => "Hollow Knight (AES-ECB Base64)".into(),
            GameLayer::FalloutShelter => "Fallout Shelter (AES-CBC)".into(),
            GameLayer::AxiomVerge => "Axiom Verge (AES-128-CBC)".into(),
            GameLayer::Deflate => "Deflate brut".into(),
            GameLayer::Zstd => "Zstandard".into(),
            GameLayer::GzipLax => "Gzip (flux permissif)".into(),
            GameLayer::Lz4Frame => "LZ4 Frame".into(),
            GameLayer::Snappy => "Snappy".into(),
            GameLayer::Xz => "XZ (LZMA2)".into(),
            GameLayer::Bzip2 => "Bzip2".into(),
            GameLayer::SizedZlib => "Zlib avec en-tête de taille".into(),
            GameLayer::SaveZlib => "Bravely Default II (SAVE+zlib)".into(),
            GameLayer::Evas => "Stellar Blade (EVAS+CRC32)".into(),
            GameLayer::RemedyCrc { .. } => "Control / Remedy (CRC-32)".into(),
            GameLayer::Es2Wrap { .. } => "Everspace 2 (zlib)".into(),
            GameLayer::PngChunk { .. } => "Image PNG (chunk sauvegarde)".into(),
            GameLayer::Mandarin { game, .. } => format!(
                "RE Engine Mandarin ({})",
                re_engine::mandarin::GAMES
                    .get(*game)
                    .map_or("Capcom", |g| g.title)
            ),
            GameLayer::Lime { .. } => "RE Engine Lime (Resident Evil 4)".into(),
            GameLayer::Citrus { .. } => "RE Engine Citrus (MH Rise)".into(),
            GameLayer::Autostrong { .. } => "RE Engine Autostrong (Capcom)".into(),
            GameLayer::DsssPlain => "RE Engine DSSS (MurmurHash3)".into(),
            GameLayer::Bl4 { .. } => "Borderlands 4 (AES-256 + zlib)".into(),
            GameLayer::Sw5 { .. } => "Samurai Warriors 5 (AES-128-CBC)".into(),
            GameLayer::Sow { .. } => "Middle-earth: Shadow of War (AES-256-CBC)".into(),
            GameLayer::DoomEternal { .. } => "DOOM Eternal (AES-128-GCM)".into(),
            GameLayer::Kh3 { .. } => "Kingdom Hearts III (AES)".into(),
            GameLayer::Ff9 => "Final Fantasy IX".into(),
            GameLayer::Ff13 { .. } => "Final Fantasy XIII".into(),
            GameLayer::Ff16 { name, .. } => format!("Final Fantasy XVI ({name})"),
            GameLayer::KhPng { name, .. } => format!("Kingdom Hearts HD ({name})"),
            GameLayer::Ffpr { .. } => "Final Fantasy Pixel Remaster".into(),
            GameLayer::Ffr { .. } => "Final Fantasy Resonance (AES-256-ECB)".into(),
            GameLayer::Ffxv { .. } => "Final Fantasy XV".into(),
            GameLayer::Forspoken { .. } => "Forspoken".into(),
            GameLayer::Dq11 { .. } => "Dragon Quest XI S".into(),
            GameLayer::Dqb2 { .. } => "Dragon Quest Builders 2".into(),
            GameLayer::P3rSteam => "Persona 3 Reload (Steam)".into(),
            GameLayer::P5r { .. } => "Persona 5 Royal".into(),
            GameLayer::Ao { kai: None } => "Trails to Azure (Zstd)".into(),
            GameLayer::Ao { kai: Some(_) } => "Trails to Azure KAI (AES)".into(),
            GameLayer::Saofb { .. } => "Sword Art Online: Fatal Bullet".into(),
            GameLayer::Rgg(w) => square_sega_atlus::rgg::games(w).into(),
            GameLayer::Fantasian { record, .. } => format!("FANTASIAN Neo Dimension ({})", record.name),
            GameLayer::Katana { kind, .. } => format!("Koei Tecmo Katana ({})", kind.name()),
            GameLayer::Koei(_) => "Koei Tecmo PC".into(),
            GameLayer::Aot { .. } => "Attack on Titan".into(),
            GameLayer::Aot3 { .. } => "Attack on Titan 3".into(),
            GameLayer::Wo4 => "Warriors Orochi 4".into(),
            GameLayer::Stars => "Warriors All-Stars".into(),
            GameLayer::Sw4ii => "Samurai Warriors 4-II".into(),
            GameLayer::Dw7xl => "Dynasty Warriors 7: XL".into(),
            GameLayer::Scsc => "Euro/American Truck Simulator (ScsC)".into(),
            GameLayer::Mgsv { .. } => "Metal Gear Solid V".into(),
            GameLayer::Mcd => "Minecraft Dungeons (AES-256-ECB)".into(),
            GameLayer::LegoTt => "LEGO TT Games (RC4)".into(),
            GameLayer::Prey { .. } => "Prey (2017)".into(),
            GameLayer::Edf5 => "Earth Defense Force 5".into(),
            GameLayer::Re5 => "Resident Evil 5 (Steam)".into(),
            GameLayer::Xenoverse2 { .. } => "Dragon Ball Xenoverse 2".into(),
            GameLayer::Mhw => "Monster Hunter: World (Blowfish)".into(),
            GameLayer::Ysf => "Ys: The Oath in Felghana".into(),
            GameLayer::Disgaea { .. } => "Disgaea PC".into(),
            GameLayer::GrimDawn { .. } => "Grim Dawn".into(),
            GameLayer::Torchlight2 => "Torchlight II".into(),
            GameLayer::Payday2 { .. } => "PAYDAY 2".into(),
            GameLayer::Bloodstained { .. } => "Bloodstained: RotN".into(),
            GameLayer::Wwz { .. } => "World War Z".into(),
            GameLayer::MadMax { .. } => "Mad Max".into(),
            GameLayer::CrossCode { .. } => "CrossCode".into(),
            GameLayer::GeometryDash { .. } => "Geometry Dash".into(),
            GameLayer::DontStarve => "Don't Starve".into(),
            GameLayer::HyperLightDrifter { .. } => "Hyper Light Drifter".into(),
            GameLayer::PotionCraft => "Potion Craft".into(),
            GameLayer::Wreckfest => "Wreckfest".into(),
            GameLayer::BugFables { .. } => "Bug Fables".into(),
            GameLayer::DeadIsland { .. } => "Dead Island".into(),
            GameLayer::HotlineMiami { .. } => "Hotline Miami".into(),
            GameLayer::SplitFiction(_) => "Split Fiction".into(),
            GameLayer::Torchlight(_) => "Torchlight III".into(),
            GameLayer::Chronicon(_) => "Chronicon".into(),
            GameLayer::Anvil(_) => "Anvil Engine (Ubisoft)".into(),
            GameLayer::Ptde => "Dark Souls: PTDE".into(),
            GameLayer::Bnd4 { name, .. } => format!("FromSoftware BND4 ({name})"),
            GameLayer::Region { index, .. } => format!("Minecraft Region (chunk #{index})"),
            GameLayer::Astroneer => "Astroneer".into(),
            GameLayer::SizePrefixedGvas => "GVAS préfixé par taille".into(),
            GameLayer::Satisfactory { info } => if info.r2 { "Remnant 2" } else { "Satisfactory" }.into(),
            GameLayer::Civ7 { .. } => "Civilization VII".into(),
            GameLayer::Civ5 { .. } => "Civilization V".into(),
            GameLayer::Kcd(_) => "Kingdom Come: Deliverance".into(),
            GameLayer::Nms { .. } => "No Man's Sky".into(),
            GameLayer::Stoneshard { .. } => "Stoneshard".into(),
            GameLayer::DeadCells { .. } => "Dead Cells".into(),
            GameLayer::MetroPlayer { .. } => "Metro (.player)".into(),
            GameLayer::MetroDezp { .. } => "Metro (DEZP)".into(),
            GameLayer::Supergiant { .. } => "Supergiant (Hades / Hades II)".into(),
            GameLayer::Rdr1 => "Red Dead Redemption".into(),
            GameLayer::Rdr2 => "Red Dead Redemption 2".into(),
            GameLayer::Pbz(_) => "Phantom Blade Zero".into(),
            GameLayer::Ds1(_) => "Death Stranding".into(),
            GameLayer::Ds2(_) => "Death Stranding 2".into(),
            GameLayer::Wasteland3 { .. } => "Wasteland 3".into(),
            GameLayer::Tld { .. } => "The Long Dark".into(),
            GameLayer::Borderlands { .. } => "Borderlands 2 / Pre-Sequel".into(),
            GameLayer::Owlcat { .. } => "Owlcat Pathfinder (.zks)".into(),
            GameLayer::Ddda => "Dragon's Dogma: Dark Arisen".into(),
            GameLayer::Sv6(_) => "RollerCoaster Tycoon 2".into(),
            GameLayer::Sv4(_) => "RollerCoaster Tycoon".into(),
            GameLayer::Underrail(_) => "Underrail".into(),
            GameLayer::Ff8Pc(_) => "Final Fantasy VIII PC".into(),
            GameLayer::GreedFall(_) => "GreedFall".into(),
            GameLayer::Grimrock(_) => "Legend of Grimrock".into(),
            GameLayer::Ottd(_) => "OpenTTD".into(),
            GameLayer::JediFo(_) => "Star Wars Jedi: Fallen Order".into(),
            GameLayer::Ac8(_) => "Ace Combat 8".into(),
            GameLayer::Sn2(_) => "Subnautica 2".into(),
            GameLayer::AtomicHeart(_) => "Atomic Heart".into(),
            GameLayer::Deathloop(_) => "Deathloop".into(),
            GameLayer::OblivionRemastered(_) => "Oblivion Remastered".into(),
            GameLayer::HogwartsDb { .. } => "Hogwarts Legacy (SQLite)".into(),
            GameLayer::Ue3Pkg(_) => "Dishonored (UE3)".into(),
            GameLayer::Bioshock { .. } => "BioShock Infinite".into(),
            GameLayer::Rgmh { .. } => "BioShock Remastered".into(),
            GameLayer::Cdpr { tagged, .. } => if *tagged { "Cyberpunk 2077 (LZ4)" } else { "The Witcher 3 (LZ4)" }.into(),
            GameLayer::Me1Le { .. } => "Mass Effect Legendary Edition".into(),
            GameLayer::Me1Header { .. } => "Mass Effect (2008)".into(),
            GameLayer::Xcom { xcom2, .. } => if *xcom2 { "XCOM 2" } else { "XCOM: Enemy Unknown / Within" }.into(),
            GameLayer::Copeck { name, .. } => format!("Cairn COPECK ({name})"),
            GameLayer::FileBundle { name, .. } => format!("Bundle ({name})"),
            GameLayer::Larian { file, .. } => format!("Larian LSPK ({file})"),
            GameLayer::PdxSav { .. } => "Paradox SAV".into(),
            GameLayer::Wukong(_) => "Black Myth: Wukong".into(),
            GameLayer::Borderlands3(l) => {
                if l.profile {
                    "Borderlands 3 / Wonderlands (profil)".into()
                } else {
                    "Borderlands 3 / Wonderlands".into()
                }
            }
            GameLayer::Dishonored2 => "Dishonored 2 (ARKS6)".into(),
            GameLayer::Stalker { .. } => "S.T.A.L.K.E.R. (LZO1X)".into(),
            GameLayer::ArkhamCity(_) => "Batman: Arkham City (.sgd)".into(),
            GameLayer::Witcher2Dzip(_) => "The Witcher 2 (DZIP)".into(),
            GameLayer::Veilguard(_) => "Dragon Age: The Veilguard".into(),
            GameLayer::Fable(_) => "Fable: The Lost Chapters".into(),
            GameLayer::SleepingDogs(_) => "Sleeping Dogs".into(),
            GameLayer::Cobra { .. } => "Frontier Cobra (JWE / Planet)".into(),
            GameLayer::Dxmd(_) => "Deus Ex: Mankind Divided (SGD6)".into(),
            GameLayer::Dci { .. } => "Dreamcast DCI".into(),
            GameLayer::Vms { .. } => "Dreamcast VMS/VMU".into(),
            GameLayer::Saturn { kind, .. } => kind.label().into(),
            GameLayer::SaturnImage { kind, .. } => kind.label().into(),
            GameLayer::PsSave { kind, .. } => kind.label().into(),
            GameLayer::Ps2Card { .. } => "Carte mémoire PS2".into(),
            GameLayer::Ps1Card { .. } => "Carte mémoire PS1".into(),
            GameLayer::Dsv { .. } => "DeSmuME (.dsv)".into(),
        }
    }
}

fn accounts_for_ctx(ctx: &PeelContext<'_>) -> Vec<u64> {
    let path = ctx.path.map(|p| p.to_path_buf()).unwrap_or_default();
    let mut accounts = re_engine::mandarin::accounts_for(&path);
    if let Some(id) = ctx.password.and_then(|p| p.trim().parse::<u64>().ok()) {
        accounts.insert(0, id);
    }
    accounts
}

fn save_like_score(name: &str) -> u8 {
    let n = name.to_lowercase();
    ["session", "save", "player", "profile", "progress", "game"]
        .iter()
        .filter(|k| n.contains(*k))
        .count() as u8
}

fn generic_unzip(data: &[u8], ctx: &mut PeelContext<'_>) -> Option<(GameLayer, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).ok()?;
    let mut names = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).ok()?;
        if f.is_file() {
            names.push(f.name().to_string());
        }
    }
    if names.is_empty() {
        return None;
    }
    let read_entry = |z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        z.by_name(name).ok()?.read_to_end(&mut out).ok()?;
        Some(out)
    };
    if ctx.zip_entry.is_none() && containers_extra::bedrock_db::is_world(&names) {
        if let Some(bytes) = containers_extra::bedrock_db::read_player(data) {
            ctx.zip_entries = vec![containers_extra::bedrock_db::PLAYER.to_string()];
            return Some((
                GameLayer::ZipEntry {
                    archive: Arc::new(data.to_vec()),
                    name: containers_extra::bedrock_db::PLAYER.to_string(),
                },
                bytes,
            ));
        }
    }
    let chosen = match ctx.zip_entry.filter(|n| names.iter().any(|x| x == n)) {
        Some(n) => n.to_string(),
        None => {
            let mut best: Option<(String, (u8, usize))> = None;
            let mut fallback: Option<(String, usize)> = None;
            for n in &names {
                let Some(bytes) = read_entry(&mut zip, n) else { continue };
                let len = bytes.len();
                let editable = if len > 1 << 20 {
                    !bytes[..len.min(4096)].contains(&0)
                } else {
                    is_recognisable(&bytes)
                };
                let score = (save_like_score(n), len);
                if editable && best.as_ref().is_none_or(|b| score > b.1) {
                    best = Some((n.clone(), score));
                }
                if fallback.as_ref().is_none_or(|b| len > b.1) {
                    fallback = Some((n.clone(), len));
                }
            }
            best.map(|b| b.0).or(fallback.map(|f| f.0))?
        }
    };
    let bytes = read_entry(&mut zip, &chosen)?;
    ctx.zip_entries = names;
    Some((
        GameLayer::ZipEntry {
            archive: Arc::new(data.to_vec()),
            name: chosen,
        },
        bytes,
    ))
}

/// Tente de déballer **une** couche jeu/chiffrement/conteneur depuis `data`.
pub fn peel_one(data: &[u8], ctx: &mut PeelContext<'_>) -> Option<(GameLayer, Vec<u8>)> {
    if data.is_empty() {
        return None;
    }

    // --- Conteneurs à signature stricte ---
    if containers::sv6::maybe(data) {
        if let Some((p, inner)) = containers::sv6::open(data) {
            return Some((GameLayer::Sv6(p), inner));
        }
    }
    if ctx.ext == "sv4" && containers::sv4::maybe(data) {
        if let Some((p, inner)) = containers::sv4::open(data) {
            return Some((GameLayer::Sv4(p), inner));
        }
    }
    if containers::underrail::maybe(data) {
        if let Some((p, inner)) = containers::underrail::open(data) {
            return Some((GameLayer::Underrail(p), inner));
        }
    }
    if containers::ff8pc::maybe(data) {
        if let Some((p, inner)) = containers::ff8pc::open(data) {
            return Some((GameLayer::Ff8Pc(p), inner));
        }
    }
    if containers::greedfall::maybe(data) {
        if let Some((p, inner)) = containers::greedfall::open(data) {
            return Some((GameLayer::GreedFall(p), inner));
        }
    }
    if containers::ottd::maybe(data) {
        if let Some((p, inner)) = containers::ottd::open(data) {
            return Some((GameLayer::Ottd(p), inner));
        }
    }
    if containers::kcd::maybe(data) {
        if let Some((p, inner)) = containers::kcd::open(data) {
            return Some((GameLayer::Kcd(p), inner));
        }
    }
    if containers::grimrock::maybe(data) {
        if let Some((p, inner)) = containers::grimrock::open(data) {
            return Some((GameLayer::Grimrock(p), inner));
        }
    }
    if containers_extra::oblivion_remastered::looks(data) {
        match containers_extra::oblivion_remastered::unpack(data) {
            Ok((l, p)) => return Some((GameLayer::OblivionRemastered(Arc::new(l)), p)),
            Err(e) => {
                ctx.hint = Some(e);
                return None;
            }
        }
    }
    if data.starts_with(b"GVAS") {
        if let Some((l, inner)) = extra_ciphers::borderlands3::open(data) {
            return Some((GameLayer::Borderlands3(l), inner));
        }
        if let Some((p, inner)) = containers_extra::ac8::open(data) {
            return Some((GameLayer::Ac8(p), inner));
        }
        if let Some((p, inner)) = containers_extra::jedi::open(data) {
            return Some((GameLayer::JediFo(p), inner));
        }
    }
    if let Some((l, plain)) = extra_ciphers::wukong::open(data) {
        return Some((GameLayer::Wukong(l), plain));
    }
    if let Some((ver, inner)) = extra_ciphers::stalker::open(data) {
        return Some((GameLayer::Stalker { version: ver }, inner));
    }
    if let Some((l, inner)) = extra_ciphers::arkhamcity::open(data) {
        return Some((GameLayer::ArkhamCity(l), inner));
    }
    if let Some((l, inner)) = extra_ciphers::witcher2::open(data) {
        return Some((GameLayer::Witcher2Dzip(l), inner));
    }
    if let Some((l, inner)) = extra_ciphers::veilguard::open(data) {
        return Some((GameLayer::Veilguard(l), inner));
    }
    if let Some((l, inner)) = extra_ciphers::fable::open(data) {
        return Some((GameLayer::Fable(l), inner));
    }
    if let Some((l, inner)) = extra_ciphers::sleeping_dogs::open(data) {
        return Some((GameLayer::SleepingDogs(l), inner));
    }
    if let Some((ver, be_len, inner)) = extra_ciphers::cobra::open(data) {
        return Some((GameLayer::Cobra { ver, be_len }, inner));
    }
    if let Some((l, inner)) = extra_ciphers::dxmd::open(data) {
        return Some((GameLayer::Dxmd(l), inner));
    }
    if let Some(inner) = extra_ciphers::dishonored2::open(data) {
        return Some((GameLayer::Dishonored2, inner));
    }
    if data.starts_with(b"CRY3SDK") {
        if let Some((inner, header)) = indie_action::prey::open(data) {
            return Some((GameLayer::Prey { header: Arc::new(header) }, inner));
        }
    }
    if let Some(plain) = indie_action::edf5::open(data) {
        return Some((GameLayer::Edf5, plain));
    }
    if let Some(plain) = indie_action::re5::open(data) {
        return Some((GameLayer::Re5, plain));
    }
    if let Some(inner) = indie_action::xenoverse2::open(data) {
        return Some((GameLayer::Xenoverse2 { outer: Arc::new(data.to_vec()) }, inner));
    }
    if indie_action::mhw::looks(data) {
        if let Some(plain) = indie_action::mhw::decrypt(data) {
            return Some((GameLayer::Mhw, plain));
        }
    }
    if indie_action::ysf::looks(data) {
        if let Some(plain) = indie_action::ysf::unpack(data) {
            return Some((GameLayer::Ysf, plain));
        }
    }
    if let Some(plain) = indie_action::disgaea::open(data) {
        return Some((GameLayer::Disgaea { outer: Arc::new(data.to_vec()) }, plain));
    }
    if let Some(padded) = indie_action::fromsoft::ptde_pad(data) {
        return Some((GameLayer::Ptde, padded));
    }
    if let Some(plain) = crypto_games::clicker_heroes_open(data) {
        return Some((GameLayer::ClickerHeroes, plain));
    }
    if let Some((head, key, label, plain)) = crypto_games::peel_header(data) {
        return Some((
            GameLayer::Header {
                head: Arc::new(head),
                key,
                label,
            },
            plain,
        ));
    }
    // En-tête 12 octets + zlib (Wandering Sword)
    if data.len() > 14 && data[..4] == [12, 0, 0, 0] && data[12] == 0x78 {
        let raw = u32::from_le_bytes(data[4..8].try_into().unwrap_or([0; 4])) as usize;
        let packed = u32::from_le_bytes(data[8..12].try_into().unwrap_or([0; 4])) as usize;
        if packed == data.len() - 12 && raw > 0 && raw < (1 << 30) {
            let mut out = Vec::with_capacity(raw.min(32 << 20));
            if ZlibDecoder::new(&data[12..]).read_to_end(&mut out).is_ok() && out.len() == raw {
                return Some((GameLayer::SizedZlib, out));
            }
        }
    }
    // Bravely Default II (`SAVE\x01\0\0\0` + len + zlib + GVAS)
    if data.len() > 16 && data.starts_with(b"SAVE\x01\x00\x00\x00") {
        let raw = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
        if raw > 0 && raw < (1 << 30) {
            let mut out = Vec::with_capacity(raw.min(32 << 20));
            if ZlibDecoder::new(&data[12..]).read_to_end(&mut out).is_ok()
                && out.len() == raw
                && out.starts_with(b"GVAS")
            {
                return Some((GameLayer::SaveZlib, out));
            }
        }
    }
    if data.len() == containers::ddda::FILE_SIZE && data.starts_with(&[21, 0, 0, 0]) {
        if let Some(xml) = containers::ddda::open(data) {
            return Some((GameLayer::Ddda, xml));
        }
    }
    // Stellar Blade (`EVAS\x01\0\0\0GVAS` ... + CRC-32)
    if data.len() >= 16 && data.starts_with(b"EVAS\x01\x00\x00\x00GVAS") {
        let body = &data[8..data.len() - 4];
        let mut h = flate2::Crc::new();
        h.update(body);
        if h.sum().to_le_bytes() == data[data.len() - 4..] {
            return Some((GameLayer::Evas, body.to_vec()));
        }
    }
    if data.starts_with(b"SAV") {
        if let Some((orig, zip_at, out)) = containers_extra::pdx_sav::peel(data) {
            return Some((
                GameLayer::PdxSav {
                    original: Arc::new(orig),
                    zip_at,
                },
                out,
            ));
        }
    }
    if data.starts_with(b"PK\x03\x04") {
        if ctx.skip_renpy_zip && crate::renpy::is_renpy(data) {
            return None;
        }
        if let Some(json) = containers::owlcat::open(data) {
            return Some((
                GameLayer::Owlcat {
                    archive: Arc::new(data.to_vec()),
                },
                json,
            ));
        }
        return generic_unzip(data, ctx);
    }
    if containers_extra::larian::looks_lspk(data) {
        if let Some((file, lsf)) = containers_extra::larian::open(data) {
            return Some((
                GameLayer::Larian {
                    archive: Arc::new(data.to_vec()),
                    file,
                },
                lsf,
            ));
        }
    }
    if data.starts_with(b"XLZF\n") {
        if let Some(xml) = containers::wasteland3::open(data) {
            return Some((
                GameLayer::Wasteland3 {
                    original: Arc::new(data.to_vec()),
                },
                xml,
            ));
        }
    }
    if data.starts_with(b"CIV7") {
        if let Some((info, un)) = containers::civ7::open(data) {
            return Some((GameLayer::Civ7 { info }, un));
        }
    }
    if data.len() > 12
        && &data[4..8] == b"GVAS"
        && u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize == data.len() - 4
    {
        return Some((GameLayer::SizePrefixedGvas, data[4..].to_vec()));
    }
    if let Some(body) = containers::uepack::astro_open(data) {
        return Some((GameLayer::Astroneer, body));
    }
    if data.len() > 400 && (ctx.ext == "sav" || ctx.ext == "save") {
        if let Some((info, body)) = containers::uepack::sat_open(data) {
            return Some((GameLayer::Satisfactory { info }, body));
        }
    }
    if data.first() == Some(&0x78) {
        let path_str = ctx.path.map(|p| p.to_string_lossy()).unwrap_or_default();
        if let Some((salt, _ok, json)) = containers::stoneshard::open(data, &path_str) {
            return Some((GameLayer::Stoneshard { salt }, json));
        }
    }
    if let Some((json, scrambled)) = containers::nms::open(data) {
        return Some((GameLayer::Nms { scrambled }, json));
    }
    if let Some(json) = indie_action::mcd::open(data) {
        return Some((GameLayer::Mcd, json));
    }
    if let Some((wrapped, json)) = square_sega_atlus::ffpr::open(data) {
        return Some((
            GameLayer::Ffpr {
                wrapped,
                bom: data.starts_with(b"\xEF\xBB\xBF"),
            },
            json,
        ));
    }
    if let Some((wrapped, json)) = containers::tld::open(data) {
        return Some((GameLayer::Tld { wrapped }, json));
    }
    if let Some((json, tail)) = crypto_games::charxor_open(data) {
        return Some((GameLayer::CharXor { tail }, json));
    }
    if let Some((json, _)) = text_wrappers::lenjson_open(data) {
        return Some((GameLayer::LenJson, json));
    }
    if let Some((ends_with_newline, json)) = text_wrappers::json_by_path_open(data) {
        return Some((GameLayer::JsonByPath { ends_with_newline }, json));
    }
    if let Some(at) = console::memcard::dsv_split(data) {
        return Some((
            GameLayer::Dsv {
                footer: Arc::new(data[at..].to_vec()),
            },
            data[..at].to_vec(),
        ));
    }
    if let Some((_, _, json)) = koei_tecmo::aot3::decrypt(data) {
        return Some((
            GameLayer::Aot3 {
                original: Arc::new(data.to_vec()),
            },
            json,
        ));
    }
    if let Some(plain) = indie_action::ttgames::open(data) {
        return Some((GameLayer::LegoTt, plain));
    }
    if let Some((kind, plain)) = koei_tecmo::katana::open(data) {
        let inner = koei_tecmo::katana::content(kind, &plain);
        return Some((
            GameLayer::Katana {
                kind,
                plain: Arc::new(plain),
            },
            inner,
        ));
    }
    if let Some((first, seed, plain)) = koei_tecmo::aot::unpack(data) {
        return Some((GameLayer::Aot { first, seed }, plain));
    }
    if koei_tecmo::wo4::unpack(data).is_some() {
        if let Some(p) = koei_tecmo::wo4::unpack(data) {
            return Some((GameLayer::Wo4, p));
        }
    }
    if let Some(p) = koei_tecmo::stars::unpack(data) {
        return Some((GameLayer::Stars, p));
    }
    if let Some(p) = koei_tecmo::sw4ii::unpack(data) {
        return Some((GameLayer::Sw4ii, p));
    }
    if let Some(p) = koei_tecmo::dw7xl::unpack(data) {
        return Some((GameLayer::Dw7xl, p));
    }
    if ctx.ext == "dci" {
        if let Some((header, blocks)) = console::dreamcast::dci_open(data) {
            return Some((GameLayer::Dci { header: Arc::new(header) }, blocks));
        }
    }
    if matches!(ctx.ext.as_str(), "vms" | "dci") {
        if let Some(off) = console::dreamcast::vms_header(data) {
            return Some((GameLayer::Vms { off }, console::dreamcast::vms_open(data, off)));
        }
    }
    if let Some((kind, name, inner)) = console::saturn::open(data, &ctx.ext) {
        return Some((
            GameLayer::Saturn {
                kind,
                original: Arc::new(data.to_vec()),
                name,
            },
            inner,
        ));
    }
    if let Some((kind, saves)) = console::saturn::image(data) {
        if !saves.is_empty() {
            let s = ctx
                .zip_entry
                .and_then(|n| saves.iter().find(|s| s.name == n))
                .unwrap_or(&saves[0])
                .clone();
            ctx.zip_entries = saves.iter().map(|s| s.name.clone()).collect();
            let inner = console::saturn::read(data, &s);
            return Some((
                GameLayer::SaturnImage {
                    kind,
                    image: Arc::new(data.to_vec()),
                    save: s,
                },
                inner,
            ));
        }
    }
    if let Some((kind, files)) = console::pssave::open(data, &ctx.ext) {
        let pick = |f: &&console::pssave::Entry| {
            let n = f.name.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
            n != "icon.sys" && !n.ends_with(".ico") && !n.ends_with(".icn")
        };
        let f = ctx
            .zip_entry
            .and_then(|n| files.iter().find(|f| f.name == n))
            .or_else(|| files.iter().filter(pick).max_by_key(|f| f.data.len()))
            .unwrap_or(&files[0])
            .clone();
        if files.len() > 1 {
            ctx.zip_entries = files.iter().map(|f| f.name.clone()).collect();
        }
        return Some((
            GameLayer::PsSave {
                kind,
                original: Arc::new(data.to_vec()),
                name: f.name,
            },
            f.data,
        ));
    }
    if let Some(card) = console::memcard::Ps2Card::open(data) {
        let files = card.files(data).unwrap_or_default();
        if !files.is_empty() {
            let pick = |f: &&console::memcard::Ps2File| {
                let n = f.name.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
                n != "icon.sys" && !n.ends_with(".ico") && !n.ends_with(".icn")
            };
            let f = ctx
                .zip_entry
                .and_then(|n| files.iter().find(|f| f.name == n))
                .or_else(|| files.iter().find(pick))
                .unwrap_or(&files[0])
                .clone();
            ctx.zip_entries = files.iter().map(|f| f.name.clone()).collect();
            if let Some(bytes) = card.read_file(data, &f) {
                return Some((
                    GameLayer::Ps2Card {
                        image: Arc::new(data.to_vec()),
                        file: f,
                    },
                    bytes,
                ));
            }
        }
    }
    if let Some(offset) = console::memcard::ps1_offset(data) {
        let saves = console::memcard::ps1_saves(&data[offset..]);
        if !saves.is_empty() {
            let s = ctx
                .zip_entry
                .and_then(|n| saves.iter().find(|s| s.name == n))
                .unwrap_or(&saves[0])
                .clone();
            ctx.zip_entries = saves.iter().map(|s| s.name.clone()).collect();
            let save = console::memcard::ps1_read(&data[offset..], &s);
            return Some((
                GameLayer::Ps1Card {
                    image: Arc::new(data.to_vec()),
                    offset,
                    blocks: s.blocks,
                },
                save,
            ));
        }
    }
    if data.len() > 33 && (data.len() - 17) % 16 == 0 && data[data.len() - 17] == 0x08 {
        let path_str = ctx.path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let mut extra: Vec<String> = ctx
            .password
            .map(|p| p.trim().to_string())
            .into_iter()
            .collect();
        extra.extend(accounts_for_ctx(ctx).into_iter().map(|n| steam_id64(n).to_string()));
        if let Some((account, plain)) =
            steam_keyed::kh3::open(data, &steam_keyed::kh3::candidates(&path_str, &extra))
        {
            return Some((GameLayer::Kh3 { account }, plain));
        }
    }
    if square_sega_atlus::fantasian::looks(data) {
        if let Some(recs) = square_sega_atlus::fantasian::records(data) {
            let pick = ctx
                .zip_entry
                .and_then(|n| recs.iter().find(|r| r.name == n))
                .or_else(|| recs.iter().find(|r| r.span.1 > r.span.0))
                .or(recs.first());
            if let Some((record, shown)) =
                pick.cloned().and_then(|r| square_sega_atlus::fantasian::open(data, r))
            {
                ctx.zip_entries = recs.iter().map(|r| r.name.clone()).collect();
                return Some((
                    GameLayer::Fantasian {
                        original: Arc::new(data.to_vec()),
                        record,
                    },
                    shown,
                ));
            }
        }
    }
    if containers::deadcells::looks(data) {
        if let Some((header, chunks)) = containers::deadcells::open(data) {
            return Some((
                GameLayer::DeadCells {
                    header: Arc::new(header),
                },
                chunks,
            ));
        }
    }
    if text_wrappers::haxe_looks(data) {
        if let Some(json) = text_wrappers::haxe_open(data) {
            return Some((
                GameLayer::Haxe {
                    original: Arc::new(data.to_vec()),
                },
                json,
            ));
        }
    }
    if let Some(o) = text_wrappers::nested_open(data) {
        return Some((
            GameLayer::NestedJson {
                paths: o.paths,
                pretty: o.pretty,
            },
            o.bytes,
        ));
    }
    if let Some((seed, plain, plan)) = indie_action::grimdawn::decrypt(data) {
        return Some((
            GameLayer::GrimDawn {
                seed,
                plan: Arc::new(plan),
            },
            plain,
        ));
    }
    if let Some(plain) = indie_action::torchlight2::unpack(data) {
        return Some((GameLayer::Torchlight2, plain));
    }
    if let Some((header, state)) = containers::luabins::open(data) {
        return Some((
            GameLayer::Supergiant {
                header: Arc::new(header),
            },
            state,
        ));
    }
    if !ctx.skip_bnd4 && data.starts_with(b"BND4") {
        if let Some(entries) = containers::bnd4::bnd4_entries(data) {
            let chosen = match ctx.zip_entry.and_then(|n| entries.iter().position(|e| e.name == n)) {
                Some(i) => i,
                None => containers::bnd4::bnd4_default(data, &entries)?,
            };
            let (plain, sum, iv) = containers::bnd4::bnd4_open(data, &entries[chosen])?;
            ctx.zip_entries = entries.iter().map(|e| e.name.clone()).collect();
            return Some((
                GameLayer::Bnd4 {
                    archive: Arc::new(data.to_vec()),
                    name: entries[chosen].name.clone(),
                    sum,
                    iv,
                },
                plain,
            ));
        }
    }
    if re_engine::lime::looks(data) {
        if let Some(user) = re_engine::lime::find_user(data, &accounts_for_ctx(ctx)) {
            if let Some(plain) = re_engine::lime::decrypt(data, user) {
                return Some((
                    GameLayer::Lime {
                        original: Arc::new(data.to_vec()),
                        user,
                    },
                    plain,
                ));
            }
        }
    }
    if re_engine::ree::plain_dsss_sealed(data) {
        return Some((GameLayer::DsssPlain, data[..data.len() - 4].to_vec()));
    }
    if re_engine::autostrong::looks(data) {
        if let Some(game) = re_engine::autostrong::find_game(data) {
            if let Some(plain) = re_engine::autostrong::decrypt(data, game) {
                return Some((GameLayer::Autostrong { game }, plain));
            }
        }
    }
    if let Some(name) = ctx
        .path
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| steam_keyed::doometernal::maybe(data, n))
    {
        if let Some((steam, nonce, plain)) =
            steam_keyed::doometernal::find(data, &name, &accounts_for_ctx(ctx))
        {
            return Some((GameLayer::DoomEternal { steam, nonce, name }, plain));
        }
    }
    if steam_keyed::sow::maybe(data) {
        let users = steam_keyed::sow::users(ctx.path, ctx.password);
        if let Some((user, plain)) = steam_keyed::sow::find(data, &users) {
            return Some((GameLayer::Sow { user }, plain));
        }
    }
    if data.len() == steam_keyed::sw5::SIZE {
        let mut ids: Vec<u32> = Vec::new();
        if let Some(dir) = ctx.path.and_then(|p| p.parent()) {
            if let Ok(text) = std::fs::read_to_string(dir.join("steam_autocloud.vdf")) {
                if let Some(n) = text
                    .split('"')
                    .skip_while(|t| !t.eq_ignore_ascii_case("accountid"))
                    .nth(2)
                    .and_then(|t| t.trim().parse::<u32>().ok())
                {
                    ids.push(n);
                }
            }
        }
        for a in accounts_for_ctx(ctx) {
            let low = if a > 76_561_197_960_265_728 {
                a - 76_561_197_960_265_728
            } else {
                a
            };
            if let Ok(n) = u32::try_from(low) {
                if !ids.contains(&n) {
                    ids.push(n);
                }
            }
        }
        if let Some((account, plain)) = steam_keyed::sw5::find(data, &ids) {
            return Some((
                GameLayer::Sw5 {
                    account,
                    seed: steam_keyed::sw5::seed_of(data),
                },
                plain,
            ));
        }
    }
    if ctx.ext == "sav" && data.len() >= 32 && data.len() % 16 == 0 {
        let mut ids: Vec<Vec<u8>> = ctx
            .password
            .and_then(steam_keyed::bl4::typed_id)
            .into_iter()
            .collect();
        if let Some(p) = ctx.password.filter(|p| p.trim().parse::<u64>().is_err()) {
            ids.extend(steam_keyed::bl4::typed_id(&p.to_ascii_lowercase()));
        }
        if let Some(p) = ctx.path {
            ids.extend(steam_keyed::bl4::ids_in_path(p));
        }
        ids.extend(
            accounts_for_ctx(ctx)
                .into_iter()
                .flat_map(|a| [a, steam_id64(a)])
                .map(steam_keyed::bl4::steam_id),
        );
        if let Some((user, plain)) = steam_keyed::bl4::find(data, &ids) {
            return Some((GameLayer::Bl4 { user }, plain));
        }
    }
    if re_engine::citrus::looks(data) {
        if let Some((curve, steam)) = re_engine::citrus::find_key(data, &accounts_for_ctx(ctx)) {
            if let Some(plain) = re_engine::citrus::decrypt(data, curve, steam) {
                return Some((
                    GameLayer::Citrus {
                        original: Arc::new(data.to_vec()),
                        curve,
                        steam,
                    },
                    plain,
                ));
            }
        }
    }
    if re_engine::mandarin::looks(data) {
        let path_buf = ctx.path.map(|p| p.to_path_buf()).unwrap_or_default();
        let accounts = accounts_for_ctx(ctx);
        if let Some((game, user)) =
            re_engine::mandarin::find_key(data, &path_buf.to_string_lossy(), &accounts)
        {
            if let Some(plain) = re_engine::mandarin::decrypt(data, game, user) {
                let index = re_engine::mandarin::GAMES
                    .iter()
                    .position(|g| std::ptr::eq(g, game))?;
                return Some((
                    GameLayer::Mandarin {
                        original: Arc::new(data.to_vec()),
                        game: index,
                        user,
                    },
                    plain,
                ));
            }
        }
    }
    if data.starts_with(b"CIV5") {
        if let Some((header, chunked, trailer, plain)) = containers::civ5::open(data) {
            return Some((
                GameLayer::Civ5 {
                    header: Arc::new(header),
                    chunked,
                    trailer: Arc::new(trailer),
                },
                plain,
            ));
        }
    }
    if let Some((prefix, fzlc, sizes, footer, tagged, plain)) = containers_extra::cdpr::open(data) {
        return Some((
            GameLayer::Cdpr {
                prefix: Arc::new(prefix),
                fzlc,
                sizes,
                footer: Arc::new(footer),
                tagged,
            },
            plain,
        ));
    }
    if data.starts_with(&[0xDE, 0xC0, 0xDE, 0x00]) && data.len() > 20 {
        let u = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap_or([0; 4]));
        if u(12) as usize == data.len() - 16 {
            if let Ok((v, rest)) = inflate_with_rest(&data[16..]) {
                if rest.is_empty() && v.len() == u(8) as usize {
                    return Some((GameLayer::Es2Wrap { version: u(4) }, v));
                }
            }
        }
    }
    if data.starts_with(b"RGMH") {
        if let Some(len) = data
            .get(8..12)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
            .map(|n| n as usize)
        {
            if data.get(len..len + 4) == Some(&b"PK\x03\x04"[..]) {
                return Some((
                    GameLayer::Me1Header {
                        header: Arc::new(data[..len].to_vec()),
                    },
                    data[len..].to_vec(),
                ));
            }
        }
    }
    if let Some((header, crc_at, xcom2, sizes, block, plain)) =
        containers_extra::xcom_me::open_xcom(data)
    {
        return Some((
            GameLayer::Xcom {
                header: Arc::new(header),
                crc_at,
                xcom2,
                sizes,
                block,
            },
            plain,
        ));
    }
    if let Some(inner) = containers::borderlands::unpack(data) {
        return Some((
            GameLayer::Borderlands {
                original: Arc::new(data.to_vec()),
                plain: Arc::new(inner.clone()),
            },
            inner,
        ));
    }
    if let Some((block, plain)) = containers_extra::xcom_me::open_me1le(data) {
        return Some((GameLayer::Me1Le { block }, plain));
    }
    if matches!(ctx.ext.as_str(), "mca" | "mcr" | "mcc") && ctx.zip_entries.is_empty() {
        if let Some(chunks) = containers::region::chunks(data) {
            let (index, _) = ctx
                .zip_entry
                .and_then(|n| chunks.iter().find(|c| c.1 == n))
                .unwrap_or(&chunks[0])
                .clone();
            if let Some((nbt, kind)) = containers::region::open(data, index) {
                ctx.zip_entries = chunks.into_iter().map(|c| c.1).collect();
                return Some((
                    GameLayer::Region {
                        archive: Arc::new(data.to_vec()),
                        index,
                        kind,
                    },
                    nbt,
                ));
            }
        }
    }
    if let Some((key, v)) = indie_action::mgsv::decrypt(data) {
        return Some((GameLayer::Mgsv { key }, v));
    }
    if indie_action::sii::looks_encrypted(data) {
        if let Ok(v) = indie_action::sii::decrypt(data) {
            if v.starts_with(b"SiiN") {
                return Some((GameLayer::Scsc, v));
            }
        }
    }
    if data.starts_with(&[0x1F, 0x8B]) && gunzip_strict(data).is_err() {
        if let Some(v) = containers::heroes3_gunzip_lax(data) {
            return Some((GameLayer::GzipLax, v));
        }
    }
    // Ren'Py persistent : flux zlib suivi de lignes `signature ...`
    if looks_zlib(data) {
        if let Ok((v, rest)) = inflate_with_rest(data) {
            if !rest.is_empty()
                && std::str::from_utf8(rest)
                    .is_ok_and(|t| t.lines().all(|l| l.trim().is_empty() || l.starts_with("signature ")))
            {
                return Some((GameLayer::RenpyPersistent { signed: true }, v));
            }
        }
    }
    if data.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        if let Ok(v) = zstd::decode_all(data) {
            return Some((GameLayer::Zstd, v));
        }
    }
    if data.starts_with(b"\xff\x06\x00\x00sNaPpY") {
        let mut v = Vec::new();
        if snap::read::FrameDecoder::new(data).read_to_end(&mut v).is_ok() {
            return Some((GameLayer::Snappy, v));
        }
    }
    if data.starts_with(&[0x04, 0x22, 0x4D, 0x18]) {
        let mut v = Vec::new();
        if lz4_flex::frame::FrameDecoder::new(data).read_to_end(&mut v).is_ok() {
            return Some((GameLayer::Lz4Frame, v));
        }
    }
    if data.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0x00]) {
        let mut v = Vec::new();
        if lzma_rs::xz_decompress(&mut &data[..], &mut v).is_ok() {
            return Some((GameLayer::Xz, v));
        }
    }
    if data.len() > 10 && data.starts_with(b"BZh") && (b'1'..=b'9').contains(&data[3]) {
        let mut v = Vec::new();
        if bzip2::read::BzDecoder::new(data).read_to_end(&mut v).is_ok() {
            return Some((GameLayer::Bzip2, v));
        }
    }
    if data.len() > 64 {
        if let Some((chunks, p)) = containers_extra::bioshock::unpack(data) {
            return Some((
                GameLayer::Bioshock {
                    chunks: Arc::new(chunks),
                },
                p,
            ));
        }
        if let Some((l, p)) = containers_extra::ue3pkg::unpack(data) {
            return Some((GameLayer::Ue3Pkg(Arc::new(l)), p));
        }
    }
    if data.len() > 16
        && data[..4] == data[4..8]
        && u32::from_le_bytes(data[..4].try_into().unwrap_or([0; 4])) < 64
    {
        let mut h = flate2::Crc::new();
        h.update(&data[12..]);
        if h.sum().to_le_bytes() == data[8..12] {
            return Some((
                GameLayer::RemedyCrc {
                    head: data[..8].try_into().unwrap_or([0; 8]),
                },
                data[12..].to_vec(),
            ));
        }
    }
    if let Some((w, p)) = square_sega_atlus::rgg::decrypt(data) {
        return Some((GameLayer::Rgg(w), p));
    }
    if containers_extra::rgmh::looks(data) {
        if let Some((blocks, p)) = containers_extra::rgmh::unpack(data) {
            return Some((
                GameLayer::Rgmh {
                    original: Arc::new(data.to_vec()),
                    blocks: Arc::new(blocks),
                },
                p,
            ));
        }
    }
    if data.starts_with(b"COPECK") {
        if let Some((all, name, entry, bytes)) =
            containers_extra::copeck::open(data, ctx.zip_entry)
        {
            ctx.zip_entries = all;
            return Some((
                GameLayer::Copeck {
                    pack: Arc::new(data.to_vec()),
                    name,
                    entry,
                },
                bytes,
            ));
        }
    }
    if data.starts_with(b"artm") {
        if let Some((head, p)) = containers::metro::unpack_player(data) {
            return Some((GameLayer::MetroPlayer { head: Arc::new(head) }, p));
        }
    }
    if data.starts_with(b"DEZP") {
        if let Some((layout, p)) = containers::metro::unpack_dezp(data) {
            return Some((GameLayer::MetroDezp { layout: Arc::new(layout) }, p));
        }
    }
    if data.starts_with(b"SVHD") {
        if let Some((head, p)) = square_sega_atlus::ffr::unpack(data) {
            return Some((GameLayer::Ffr { head: Arc::new(head) }, p));
        }
    }
    if data.len() == 300_600 {
        if let Some((head, p)) = square_sega_atlus::ff13::unpack(data) {
            return Some((GameLayer::Ff13 { head: Arc::new(head) }, p));
        }
    }
    if data.starts_with(b"DATA") {
        if let Some((head, p)) = square_sega_atlus::p5r::unpack(data) {
            return Some((GameLayer::P5r { head: Arc::new(head) }, p));
        }
    }
    if containers::ds2::looks(data) {
        if let Some((w, p)) = containers::ds2::unpack(data) {
            return Some((GameLayer::Ds2(Arc::new(w)), p));
        }
    }
    if containers::ds1::looks(data) {
        if let Some((w, p)) = containers::ds1::unpack(data) {
            return Some((GameLayer::Ds1(Arc::new(w)), p));
        }
    }
    if data.len() > 117 && data[data.len() - 1] == 2 {
        if let Some((p, foot)) = square_sega_atlus::ffxv::decrypt(data) {
            return Some((GameLayer::Ffxv { foot: Arc::new(foot) }, p));
        }
        if let Some((p, foot)) = square_sega_atlus::forspoken::decrypt(data) {
            return Some((GameLayer::Forspoken { foot: Arc::new(foot) }, p));
        }
    }
    if let Some((w, p)) = indie_action::chronicon::unpack(data) {
        return Some((GameLayer::Chronicon(Arc::new(w)), p));
    }
    if let Some((w, p)) = indie_action::anvil::open(data) {
        return Some((GameLayer::Anvil(w), p));
    }
    if let Some((w, p)) = indie_action::torchlight::unpack(data) {
        return Some((GameLayer::Torchlight(Arc::new(w)), p));
    }
    if let Some((w, p)) = koei_tecmo::koei::unpack(data) {
        return Some((GameLayer::Koei(w), p));
    }
    if let Some((h, p)) = square_sega_atlus::dq11::unpack(data) {
        return Some((GameLayer::Dq11 { header: Arc::new(h) }, p));
    }
    if let Some((h, p)) = square_sega_atlus::dqb2::unpack(data) {
        return Some((GameLayer::Dqb2 { header: Arc::new(h) }, p));
    }
    if data.len() <= (8 << 20) {
        if let Some((tail, p)) = square_sega_atlus::saofb::unpack(data) {
            return Some((GameLayer::Saofb { tail: Arc::new(tail) }, p));
        }
    }
    if let Some(p) = square_sega_atlus::ao::unzstd(data) {
        return Some((GameLayer::Ao { kai: None }, p));
    }
    if let Some((p, orig)) = square_sega_atlus::ao::uncle(data) {
        return Some((
            GameLayer::Ao {
                kai: Some(Arc::new(orig)),
            },
            p,
        ));
    }
    if data.len() == square_sega_atlus::ff9::FILE_LEN {
        if let Some(p) = square_sega_atlus::ff9::decrypt(data) {
            return Some((GameLayer::Ff9, p));
        }
    }
    if let Some((layout, db)) = containers_extra::hogwarts::open(data) {
        return Some((
            GameLayer::HogwartsDb {
                head: Arc::new(layout.head),
                size_at: layout.size_at,
                count_at: layout.count_at,
                tail: Arc::new(layout.tail),
                block: layout.block,
            },
            db,
        ));
    }
    if containers::rdr::looks_1(data) {
        if let Some(p) = containers::rdr::unpack_1(data) {
            return Some((GameLayer::Rdr1, p));
        }
    }
    if containers::rdr::looks_2(data) {
        if let Some(p) = containers::rdr::unpack_2(data) {
            return Some((GameLayer::Rdr2, p));
        }
    }
    if containers::pbz::looks(data) {
        if let Ok((l, p)) = containers::pbz::unpack(data) {
            return Some((GameLayer::Pbz(Arc::new(l)), p));
        }
    }
    if containers_extra::deathloop::looks(data) {
        if let Ok((l, p)) = containers_extra::deathloop::unpack(data) {
            return Some((GameLayer::Deathloop(Arc::new(l)), p));
        }
    }
    if containers_extra::atomic_heart::looks(data) {
        if let Ok((l, p)) = containers_extra::atomic_heart::unpack(data) {
            return Some((GameLayer::AtomicHeart(Arc::new(l)), p));
        }
    }
    if data.starts_with(b"GSWU") {
        if let Ok((l, p)) = containers_extra::sn2::unpack(data) {
            return Some((GameLayer::Sn2(Arc::new(l)), p));
        }
    }
    if std::str::from_utf8(data).is_err() {
        if let Ok(v) = inflate_raw_strict(data) {
            if ctx.ext == "jkr"
                || indie_action::ninesols_looks(&v)
                || (v.len() > 32 && is_recognisable(&v) && !looks_zlib(&v))
            {
                return Some((GameLayer::Deflate, v));
            }
        }
    }
    if let Some((files, names, chosen, bytes)) =
        containers_extra::filebundle::open(data, ctx.zip_entry)
    {
        ctx.zip_entries = names;
        return Some((
            GameLayer::FileBundle {
                files: Arc::new(files),
                name: chosen,
            },
            bytes,
        ));
    }
    if let Some((info, plain)) = crypto_games::godot_decrypt(data, ctx.password) {
        return Some((GameLayer::GodotEnc(info), plain));
    }
    if let Some(plain) = crypto_games::terraria_decrypt(data) {
        return Some((GameLayer::Terraria, plain));
    }
    if let Some(plain) = crypto_games::hollow_knight_decrypt(data) {
        return Some((GameLayer::HollowKnight, plain));
    }
    if let Some((kind, version, plain)) = text_wrappers::antimatter_open(data) {
        return Some((GameLayer::Antimatter { kind, version }, plain));
    }
    if let Some(plain) = square_sega_atlus::p3r::steam_decrypt(data) {
        return Some((GameLayer::P3rSteam, plain));
    }
    if let Some(name) = ctx
        .path
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
    {
        if let Some((seed, plain)) = indie_action::wwz::open(data, &name) {
            return Some((GameLayer::Wwz { seed }, plain));
        }
    }
    if let Some(json) = indie_action::deadisland::open(data) {
        return Some((
            GameLayer::DeadIsland {
                original: Arc::new(data.to_vec()),
            },
            json,
        ));
    }
    if let Some((plain, json)) = indie_action::madmax::open(data) {
        return Some((
            GameLayer::MadMax {
                plain: Arc::new(plain),
            },
            json,
        ));
    }
    if let Some(json) = indie_action::hotlinemiami::open(data) {
        return Some((
            GameLayer::HotlineMiami {
                original: Arc::new(data.to_vec()),
            },
            json,
        ));
    }
    if let Some((plain, json)) = indie_action::bugfables::open(data) {
        return Some((
            GameLayer::BugFables {
                plain: Arc::new(plain),
            },
            json,
        ));
    }
    if let Some((wrap, plain, json)) = text_wrappers::cookieclicker_open(data) {
        return Some((
            GameLayer::CookieClicker {
                wrap,
                plain: Arc::new(plain),
            },
            json,
        ));
    }
    if let Some(plain) = crypto_games::shifted_open(data) {
        return Some((GameLayer::Shifted, plain));
    }
    if let Some(plain) = text_wrappers::looseson_open(data) {
        return Some((GameLayer::LooseJson, plain));
    }
    if let Some(text) = indie_action::dontstarve::open(data) {
        return Some((GameLayer::DontStarve, text));
    }
    if let Some(text) = indie_action::geometrydash::open(data) {
        return Some((
            GameLayer::GeometryDash {
                original: Arc::new(data.to_vec()),
            },
            text,
        ));
    }
    if let Some(json) = indie_action::crosscode::open(data) {
        return Some((
            GameLayer::CrossCode {
                original: Arc::new(data.to_vec()),
            },
            json,
        ));
    }
    if let Some((head, json)) = indie_action::hld::open(data) {
        return Some((
            GameLayer::HyperLightDrifter {
                head: Arc::new(head),
                json: Arc::new(json.clone()),
            },
            json,
        ));
    }
    if let Some((plain, json)) = indie_action::payday2::open(data) {
        return Some((
            GameLayer::Payday2 {
                plain: Arc::new(plain),
            },
            json,
        ));
    }
    if let Some((plain, tail)) = indie_action::bloodstained::open(data) {
        return Some((
            GameLayer::Bloodstained {
                tail: Arc::new(tail),
            },
            plain,
        ));
    }
    if let Some((json, layout)) = indie_action::splitfiction::open(data) {
        return Some((GameLayer::SplitFiction(Arc::new(layout)), json));
    }
    if let Some(plain) = text_wrappers::nonfinite_open(data) {
        return Some((GameLayer::NonFinite, plain));
    }
    if let Some(plain) = indie_action::potion::open(data) {
        return Some((GameLayer::PotionCraft, plain));
    }
    if let Some(plain) = indie_action::wreckfest::open(data) {
        return Some((GameLayer::Wreckfest, plain));
    }
    if let Some(plain) = crypto_games::fallout_shelter_decrypt(data) {
        return Some((GameLayer::FalloutShelter, plain));
    }
    if let Some(plain) = crypto_games::axiom_verge_decrypt(data) {
        return Some((GameLayer::AxiomVerge, plain));
    }
    if let Some((password, iv, plain)) = crypto_games::peel_es3(data, ctx.password) {
        return Some((GameLayer::Es3 { password, iv }, plain));
    }
    if let Some((w, plain)) = crypto_games::keyed_open(data) {
        return Some((GameLayer::Keyed(w), plain));
    }
    if let Some((k, plain)) = crypto_games::peel_known_xor(data) {
        return Some((GameLayer::XorKey(k), plain));
    }
    if square_sega_atlus::khpng::looks(data) {
        if let Ok((entry, names, plain)) = square_sega_atlus::khpng::unpack(data, ctx.zip_entry) {
            let name = names[entry].clone();
            if names.len() > 1 {
                ctx.zip_entries = names;
            }
            return Some((
                GameLayer::KhPng {
                    png: Arc::new(data.to_vec()),
                    entry,
                    name,
                },
                plain,
            ));
        }
    }
    if square_sega_atlus::ff16::looks(data) {
        if let Ok((entry, names, plain)) = square_sega_atlus::ff16::unpack(data, ctx.zip_entry) {
            let name = names[entry].clone();
            if names.len() > 1 {
                ctx.zip_entries = names;
            }
            return Some((
                GameLayer::Ff16 {
                    png: Arc::new(data.to_vec()),
                    entry,
                    name,
                },
                plain,
            ));
        }
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        if let Some((chunk, body)) = png_find(data, &[*b"gbAs"]) {
            if let Ok(v) = inflate_strict(&body) {
                return Some((
                    GameLayer::PngChunk {
                        png: Arc::new(data.to_vec()),
                        chunk,
                    },
                    v,
                ));
            }
        }
    }
    if let Some((k, plain)) = crypto_games::peel_xor_byte(data) {
        return Some((GameLayer::XorByte(k), plain));
    }

    // --- Wrappers textuels UTF-8 ---
    let text = std::str::from_utf8(data).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') || common::looks_json(data) {
        return None;
    }
    if let Some(v) = text_wrappers::rpgmz_zlib_open(text) {
        return Some((GameLayer::RpgMzZlib, v));
    }
    if let Some((width, crlf, bytes)) = text_wrappers::base64_lines_open(text) {
        if is_recognisable(&bytes) || crypto_games::peel_known_xor(&bytes).is_some() {
            return Some((GameLayer::Base64Lines { width, crlf }, bytes));
        }
    }
    if let Some((crlf, json)) = text_wrappers::base64_values_open(text) {
        return Some((GameLayer::Base64Values { crlf }, json));
    }
    if let Some(plain) = text_wrappers::js_escape_open(trimmed) {
        return Some((GameLayer::JsEscape, plain));
    }

    None
}

/// Ré-emballe une couche `GameLayer`.
pub fn wrap_one(layer: &GameLayer, data: Vec<u8>) -> Result<Vec<u8>, String> {
    let io = |e: std::io::Error| e.to_string();
    Ok(match layer {
        GameLayer::ZipEntry { archive, name } => zip_entry_close(archive, name, &data)?,
        GameLayer::PdxSav { original, zip_at } => {
            containers_extra::pdx_sav::wrap(original, *zip_at, &data)?
        }
        GameLayer::RenpyPersistent { signed } => {
            let mut e = ZlibEncoder::new(Vec::new(), Compression::new(3));
            e.write_all(&data).map_err(io)?;
            let mut out = e.finish().map_err(io)?;
            if *signed {
                let sig = crate::renpy_sign::sign(&data).ok_or_else(|| {
                    "Ce fichier persistent Ren'Py exige une signature locale introuvable (%APPDATA%\\RenPy\\tokens)".to_string()
                })?;
                out.extend_from_slice(sig.as_bytes());
            }
            out
        }
        GameLayer::LenJson => text_wrappers::lenjson_pack(&data),
        GameLayer::CharXor { tail } => crypto_games::charxor_pack(&data, tail)?,
        GameLayer::JsonByPath { ends_with_newline } => {
            text_wrappers::json_by_path_close(&data, *ends_with_newline)?
        }
        GameLayer::Base64Lines { width, crlf } => {
            text_wrappers::base64_lines_close(&data, *width, *crlf)
        }
        GameLayer::Base64Values { crlf } => text_wrappers::base64_values_close(&data, *crlf)?,
        GameLayer::Deflate => deflate_pack(&data)?,
        GameLayer::Zstd => zstd::encode_all(&data[..], 3).map_err(io)?,
        GameLayer::GzipLax => gzip_pack(&data)?,
        GameLayer::Lz4Frame => {
            let mut e = lz4_flex::frame::FrameEncoder::new(Vec::new());
            e.write_all(&data).map_err(io)?;
            e.finish().map_err(|e| e.to_string())?
        }
        GameLayer::Snappy => {
            let mut e = snap::write::FrameEncoder::new(Vec::new());
            e.write_all(&data).map_err(io)?;
            e.into_inner().map_err(|e| e.to_string())?
        }
        GameLayer::Xz => {
            let mut out = Vec::new();
            lzma_rs::xz_compress(&mut &data[..], &mut out).map_err(io)?;
            out
        }
        GameLayer::Bzip2 => {
            let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
            e.write_all(&data).map_err(io)?;
            e.finish().map_err(io)?
        }
        GameLayer::Ac8(p) => containers_extra::ac8::close(p, &data)?,
        GameLayer::Sv6(p) => containers::sv6::close(p, &data)?,
        GameLayer::Sv4(p) => containers::sv4::close(p, &data)?,
        GameLayer::Grimrock(p) => containers::grimrock::close(p, &data)?,
        GameLayer::Ottd(p) => containers::ottd::close(p, &data)?,
        GameLayer::Underrail(p) => containers::underrail::close(p, &data)?,
        GameLayer::Ff8Pc(p) => containers::ff8pc::close(p, &data)?,
        GameLayer::GreedFall(p) => containers::greedfall::close(p, &data)?,
        GameLayer::JediFo(p) => containers_extra::jedi::close(p, &data)?,
        GameLayer::Prey { header } => indie_action::prey::close(header, &data)?,
        GameLayer::Edf5 => indie_action::edf5::close(&data),
        GameLayer::Re5 => indie_action::re5::pack(&data)?,
        GameLayer::Xenoverse2 { outer } => indie_action::xenoverse2::close(outer, &data)?,
        GameLayer::Mhw => indie_action::mhw::encrypt(&data)?,
        GameLayer::Ysf => indie_action::ysf::pack(&data)?,
        GameLayer::Disgaea { outer } => indie_action::disgaea::close(outer, &data)?,
        GameLayer::SizedZlib => {
            let packed = zlib_pack(&data)?;
            let mut out = 12u32.to_le_bytes().to_vec();
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((packed.len() as u32).to_le_bytes());
            out.extend(packed);
            out
        }
        GameLayer::SaveZlib => {
            let packed = zlib_pack(&data)?;
            let mut out = b"SAVE\x01\x00\x00\x00".to_vec();
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(packed);
            out
        }
        GameLayer::Evas => {
            let mut h = flate2::Crc::new();
            h.update(&data);
            let mut out = b"EVAS\x01\x00\x00\x00".to_vec();
            out.extend_from_slice(&data);
            out.extend_from_slice(&h.sum().to_le_bytes());
            out
        }
        GameLayer::Ddda => containers::ddda::pack(&data)?,
        GameLayer::Mgsv { key } => indie_action::mgsv::encrypt(key, &data),
        GameLayer::Scsc => {
            use sha2::Digest;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let h = sha2::Sha256::new()
                .chain_update(now.to_le_bytes())
                .chain_update(&data)
                .finalize();
            let mut iv = [0u8; 16];
            iv.copy_from_slice(&h[..16]);
            indie_action::sii::encrypt(&data, iv)?
        }
        GameLayer::RpgMzZlib => text_wrappers::rpgmz_zlib_pack(&data)?,
        GameLayer::JsEscape => text_wrappers::js_escape_pack(&data)?,
        GameLayer::XorByte(k) => data.iter().map(|b| b ^ k).collect(),
        GameLayer::Ptde => indie_action::fromsoft::ptde_unpad(&data)?,
        GameLayer::ClickerHeroes => crypto_games::clicker_heroes_pack(&data)?,
        GameLayer::Header { head, key, .. } => {
            let mut out = head.to_vec();
            out.extend(if key.is_empty() {
                data
            } else {
                xor_key(&data, key.as_bytes())
            });
            out
        }
        GameLayer::XorKey(k) => xor_key(&data, k.as_bytes()),
        GameLayer::Keyed(w) => crypto_games::keyed_close(w, &data),
        GameLayer::Ff16 { png, entry, .. } => {
            let c = square_sega_atlus::ff16::chunk(png)
                .ok_or("L'image de sauvegarde FFXVI a perdu ses données")?;
            png_replace(
                png,
                &square_sega_atlus::ff16::CHUNK,
                &square_sega_atlus::ff16::repack_chunk(c, *entry, &data)?,
            )?
        }
        GameLayer::KhPng { png, entry, .. } => png_replace(
            png,
            &square_sega_atlus::khpng::CHUNK,
            &square_sega_atlus::khpng::repack(png, *entry, &data)?,
        )?,
        GameLayer::PngChunk { png, chunk } => png_replace(png, chunk, &zlib_pack(&data)?)?,
        GameLayer::FileBundle { files, name } => {
            containers_extra::filebundle::pack(files, name, &data)
        }
        GameLayer::HogwartsDb {
            head,
            size_at,
            count_at,
            tail,
            block,
        } => {
            let layout = containers_extra::hogwarts::Layout {
                head: head.as_ref().clone(),
                size_at: *size_at,
                count_at: *count_at,
                tail: tail.as_ref().clone(),
                block: *block,
            };
            containers_extra::hogwarts::pack(&layout, &data)?
        }
        GameLayer::Ff9 => square_sega_atlus::ff9::encrypt(&data)?,
        GameLayer::Ffxv { foot } => square_sega_atlus::ffxv::encrypt(&data, foot)?,
        GameLayer::Ao { kai: None } => square_sega_atlus::ao::zstd_pack(&data)?,
        GameLayer::Ao { kai: Some(o) } => {
            let mut d = data;
            square_sega_atlus::ao::fix_sums(&mut d);
            square_sega_atlus::ao::cle_pack(&d, o)?
        }
        GameLayer::Forspoken { foot } => square_sega_atlus::forspoken::encrypt(&data, foot)?,
        GameLayer::Dq11 { header } => square_sega_atlus::dq11::pack(&data, header)?,
        GameLayer::Koei(w) => koei_tecmo::koei::pack(w, &data)?,
        GameLayer::Aot { first, seed } => koei_tecmo::aot::pack(*first, *seed, &data)?,
        GameLayer::Wo4 => koei_tecmo::wo4::pack(&data)?,
        GameLayer::Stars => koei_tecmo::stars::pack(&data)?,
        GameLayer::Sw4ii => koei_tecmo::sw4ii::pack(&data)?,
        GameLayer::Dw7xl => koei_tecmo::dw7xl::pack(&data)?,
        GameLayer::Torchlight(w) => indie_action::torchlight::pack(w, &data)?,
        GameLayer::Chronicon(w) => indie_action::chronicon::pack(w, &data),
        GameLayer::Anvil(w) => indie_action::anvil::pack(w, &data)?,
        GameLayer::Dqb2 { header } => square_sega_atlus::dqb2::pack(&data, header)?,
        GameLayer::Saofb { tail } => square_sega_atlus::saofb::pack(&data, tail)?,
        GameLayer::Ds2(w) => containers::ds2::pack(w, &data)?,
        GameLayer::Ds1(w) => containers::ds1::pack(w, &data)?,
        GameLayer::P5r { head } => square_sega_atlus::p5r::pack(head, &data)?,
        GameLayer::Ff13 { head } => square_sega_atlus::ff13::pack(head, &data),
        GameLayer::Ffr { head } => square_sega_atlus::ffr::pack(head, &data),
        GameLayer::MetroPlayer { head } => containers::metro::pack_player(head, &data),
        GameLayer::Bioshock { chunks } => containers_extra::bioshock::pack(chunks, &data)?,
        GameLayer::Ue3Pkg(l) => containers_extra::ue3pkg::pack(l, &data)?,
        GameLayer::Rgg(w) => square_sega_atlus::rgg::encrypt(w, &data),
        GameLayer::RemedyCrc { head } => {
            let mut h = flate2::Crc::new();
            h.update(&data);
            let mut out = head.to_vec();
            out.extend(h.sum().to_le_bytes());
            out.extend(&data);
            out
        }
        GameLayer::Rgmh { original, blocks } => {
            containers_extra::rgmh::pack_from(original, blocks, &data)?
        }
        GameLayer::Copeck { pack, entry, .. } => containers_extra::copeck::put(pack, *entry, &data)?,
        GameLayer::MetroDezp { layout } => containers::metro::pack_dezp(layout, &data)?,
        GameLayer::Sn2(l) => containers_extra::sn2::pack(l, &data)?,
        GameLayer::AtomicHeart(l) => containers_extra::atomic_heart::pack(l, &data)?,
        GameLayer::Deathloop(l) => containers_extra::deathloop::pack(l, &data)?,
        GameLayer::OblivionRemastered(l) => {
            containers_extra::oblivion_remastered::pack(l, &data)?
        }
        GameLayer::Pbz(l) => containers::pbz::pack(l, &data)?,
        GameLayer::Rdr1 => containers::rdr::pack_1(&data)?,
        GameLayer::Rdr2 => containers::rdr::pack_2(&data)?,
        GameLayer::Es3 { password, iv } => crypto_games::es3_encrypt(&data, password, iv)?,
        GameLayer::GodotEnc(info) => crypto_games::godot_encrypt(&data, info)?,
        GameLayer::Terraria => crypto_games::terraria_encrypt(&data),
        GameLayer::Supergiant { header } => containers::luabins::close(header, &data),
        GameLayer::Bnd4 {
            archive,
            name,
            sum,
            iv,
        } => containers::bnd4::bnd4_replace(archive, name, &data, *sum, iv)?,
        GameLayer::Region {
            archive,
            index,
            kind,
        } => containers::region::replace(archive, *index, &data, *kind)?,
        GameLayer::HollowKnight => crypto_games::hollow_knight_encrypt(&data),
        GameLayer::FalloutShelter => crypto_games::fallout_shelter_encrypt(&data),
        GameLayer::AxiomVerge => crypto_games::axiom_verge_encrypt(&data),
        GameLayer::SplitFiction(layout) => indie_action::splitfiction::pack(&data, layout)?,
        GameLayer::PotionCraft => indie_action::potion::pack(&data)?,
        GameLayer::Wreckfest => indie_action::wreckfest::pack(&data)?,
        GameLayer::NonFinite => text_wrappers::nonfinite_pack(&data)?,
        GameLayer::Bloodstained { tail } => indie_action::bloodstained::pack(&data, tail),
        GameLayer::Wwz { seed } => indie_action::wwz::pack(*seed, &data)?,
        GameLayer::Payday2 { plain } => indie_action::payday2::pack(plain, &data)?,
        GameLayer::HyperLightDrifter { head, json } => {
            indie_action::hld::pack(head, json, &data)
        }
        GameLayer::DontStarve => indie_action::dontstarve::pack(&data),
        GameLayer::GeometryDash { original } => {
            indie_action::geometrydash::pack(&data, original)?
        }
        GameLayer::CrossCode { original } => indie_action::crosscode::pack(&data, original)?,
        GameLayer::MadMax { plain } => indie_action::madmax::pack(plain, &data)?,
        GameLayer::Shifted => crypto_games::shifted_pack(&data),
        GameLayer::CookieClicker { wrap, plain } => {
            text_wrappers::cookieclicker_pack(wrap, plain, &data)
        }
        GameLayer::BugFables { plain } => indie_action::bugfables::pack(plain, &data)?,
        GameLayer::HotlineMiami { original } => {
            indie_action::hotlinemiami::pack(original, &data)?
        }
        GameLayer::LooseJson => text_wrappers::looseson_pack(&data),
        GameLayer::DeadIsland { original } => indie_action::deadisland::pack(original, &data)?,
        GameLayer::P3rSteam => square_sega_atlus::p3r::steam_encrypt(&data),
        GameLayer::Antimatter { kind, version } => {
            text_wrappers::antimatter_close(*kind, version, &data)?
        }
        GameLayer::NestedJson { paths, pretty } => {
            text_wrappers::nested_close(&data, paths, *pretty)?
        }
        GameLayer::Mandarin {
            original,
            game,
            user,
        } => {
            let g = re_engine::mandarin::GAMES
                .get(*game)
                .ok_or("Index de jeu Mandarin invalide")?;
            re_engine::mandarin::encrypt(&data, original, g, *user)?
        }
        GameLayer::Lime { original, user } => re_engine::lime::encrypt(&data, original, *user)?,
        GameLayer::Autostrong { game } => re_engine::autostrong::encrypt(&data, *game)?,
        GameLayer::DsssPlain => re_engine::ree::seal_plain(&data)?,
        GameLayer::Bl4 { user } => steam_keyed::bl4::encrypt(&data, user)?,
        GameLayer::Sw5 { account, seed } => steam_keyed::sw5::encrypt(&data, *account, *seed)?,
        GameLayer::Sow { user } => steam_keyed::sow::encrypt(&data, *user),
        GameLayer::DoomEternal { steam, nonce, name } => {
            steam_keyed::doometernal::encrypt(&data, nonce, *steam, name)
        }
        GameLayer::Kcd(p) => containers::kcd::close(p, &data)?,
        GameLayer::Citrus {
            original,
            curve,
            steam,
        } => re_engine::citrus::encrypt(&data, original, *curve, *steam)?,
        GameLayer::Mcd => indie_action::mcd::pack(&data),
        GameLayer::Nms { scrambled } => containers::nms::pack(&data, *scrambled)?,
        GameLayer::Stoneshard { salt } => containers::stoneshard::pack(salt, &data)?,
        GameLayer::Astroneer => containers::uepack::astro_pack(&data),
        GameLayer::SizePrefixedGvas => {
            let mut v = (data.len() as u32).to_le_bytes().to_vec();
            v.extend_from_slice(&data);
            v
        }
        GameLayer::Satisfactory { info } => containers::uepack::sat_pack(info, &data)?,
        GameLayer::Civ7 { info } => containers::civ7::pack(info, &data)?,
        GameLayer::Tld { wrapped } => containers::tld::pack(wrapped, &data)?,
        GameLayer::Ffpr { wrapped, bom } => square_sega_atlus::ffpr::pack(wrapped, *bom, &data)?,
        GameLayer::Haxe { original } => text_wrappers::haxe_save(original, &data)?,
        GameLayer::DeadCells { header } => containers::deadcells::close(header, &data)?,
        GameLayer::Katana { kind, plain } => koei_tecmo::katana::close(*kind, plain, &data)?,
        GameLayer::LegoTt => indie_action::ttgames::close(&data),
        GameLayer::Aot3 { original } => {
            let (tag, size, _) = koei_tecmo::aot3::decrypt(original)
                .ok_or("Conteneur AOT3 original invalide")?;
            koei_tecmo::aot3::encrypt(tag, &data, size)?
        }
        GameLayer::Ps2Card { image, file } => {
            let card = console::memcard::Ps2Card::open(image)
                .ok_or("La carte mémoire PS2 n'est plus lisible")?;
            let mut out = card.write_file(image, file, &data)?;
            if console::dothack::is_slot_file(&file.name) {
                if let Some(c) = console::memcard::Ps2Card::open(&out) {
                    let folder = file.name.rsplit_once('/').map_or("", |x| x.0).to_string();
                    let sys = c
                        .files(&out)
                        .and_then(|fs| {
                            fs.into_iter()
                                .find(|f| console::dothack::is_system_file(&f.name) && f.name.starts_with(&folder))
                        });
                    if let Some(sys) = sys {
                        if let Some(old) = c.read_file(&out, &sys) {
                            if let Some(new) = console::dothack::system_after(&file.name, &old, &data) {
                                if new != old {
                                    out = c.write_file(&out, &sys, &new)?;
                                }
                            }
                        }
                    }
                }
            }
            out
        }
        GameLayer::Dsv { footer } => [&data[..], footer].concat(),
        GameLayer::Kh3 { account } => steam_keyed::kh3::close(account, &data)?,
        GameLayer::Fantasian { original, record } => {
            square_sega_atlus::fantasian::close(original, record, &data)?
        }
        GameLayer::Saturn { kind, original, .. } => {
            console::saturn::save(*kind, original, &data)?
        }
        GameLayer::SaturnImage { image, save, .. } => console::saturn::write(image, save, &data)?,
        GameLayer::PsSave {
            kind,
            original,
            name,
        } => console::pssave::save(*kind, original, name, &data)?,
        GameLayer::Dci { header } => console::dreamcast::dci_close(header, &data)?,
        GameLayer::Vms { off } => console::dreamcast::vms_close(&data, *off)?,
        GameLayer::Ps1Card { image, offset, blocks } => {
            console::memcard::ps1_write(image, *offset, blocks, &data)?
        }
        GameLayer::Cdpr {
            prefix,
            fzlc,
            sizes,
            footer,
            tagged,
        } => containers_extra::cdpr::pack(prefix, *fzlc, sizes, footer, *tagged, &data)?,
        GameLayer::Owlcat { archive } => containers::owlcat::save(archive, &data)?,
        GameLayer::Borderlands { original, plain } => {
            if data == **plain {
                original.to_vec()
            } else {
                containers::borderlands::pack(&data)?
            }
        }
        GameLayer::GrimDawn { seed, plan } => {
            indie_action::grimdawn::encrypt(*seed, plan, &data)?
        }
        GameLayer::Torchlight2 => indie_action::torchlight2::pack(&data),
        GameLayer::Larian { archive, file } => containers_extra::larian::save(archive, file, &data)?,
        GameLayer::Wasteland3 { original } => containers::wasteland3::pack(original, &data)?,
        GameLayer::Es2Wrap { version } => {
            let packed = zlib_pack(&data)?;
            let mut out = vec![0xDE, 0xC0, 0xDE, 0x00];
            out.extend(version.to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((packed.len() as u32).to_le_bytes());
            out.extend(packed);
            out
        }
        GameLayer::Me1Header { header } => [header.as_slice(), &data[..]].concat(),
        GameLayer::Me1Le { block } => containers_extra::xcom_me::pack_me1le(*block, &data)?,
        GameLayer::Xcom {
            header,
            crc_at,
            xcom2,
            sizes,
            block,
        } => containers_extra::xcom_me::pack_xcom(header, *crc_at, *xcom2, sizes, *block, &data)?,
        GameLayer::Civ5 {
            header,
            chunked,
            trailer,
        } => containers::civ5::pack(header, *chunked, trailer, &data)?,
        GameLayer::Wukong(l) => extra_ciphers::wukong::pack(l, &data)?,
        GameLayer::Borderlands3(l) => extra_ciphers::borderlands3::pack(l, &data)?,
        GameLayer::Dishonored2 => extra_ciphers::dishonored2::pack(&data)?,
        GameLayer::Stalker { version } => extra_ciphers::stalker::pack(*version, &data)?,
        GameLayer::ArkhamCity(l) => extra_ciphers::arkhamcity::pack(l, &data)?,
        GameLayer::Witcher2Dzip(l) => extra_ciphers::witcher2::pack(l, &data)?,
        GameLayer::Veilguard(l) => extra_ciphers::veilguard::pack(l, &data)?,
        GameLayer::Fable(l) => extra_ciphers::fable::pack(l, &data)?,
        GameLayer::SleepingDogs(l) => extra_ciphers::sleeping_dogs::pack(l, &data)?,
        GameLayer::Cobra { ver, be_len } => extra_ciphers::cobra::pack(ver, &data, *be_len)?,
        GameLayer::Dxmd(l) => extra_ciphers::dxmd::pack(l, &data)?,
    })
}

fn zip_entry_close(archive: &[u8], name: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    let read = |entry: &str| -> Option<Vec<u8>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(archive)).ok()?;
        let mut out = Vec::new();
        zip.by_name(entry).ok()?.read_to_end(&mut out).ok()?;
        Some(out)
    };
    if read(name).as_deref() == Some(data) {
        return Ok(archive.to_vec());
    }
    if name == containers_extra::bedrock_db::PLAYER {
        return containers_extra::bedrock_db::write_player(archive, data);
    }
    if name == "gamestate" {
        if let Some(meta) = read("meta").and_then(|m| containers_extra::pdx_sav::pdx_meta_named(&m, data)) {
            return containers_extra::pdx_sav::rezip_after(
                Vec::new(),
                archive,
                &[(name, data), ("meta", &meta)],
                false,
            );
        }
    }
    containers_extra::pdx_sav::rezip_after(Vec::new(), archive, &[(name, data)], false)
}

#[cfg(test)]
mod tests;
