//! Black Myth: Wukong saves (`ArchiveSaveFile.<n>.sav`): a protobuf whose field 1 is a plain
//! header holding a checksum and whose field 2 is the XOR-encrypted (8-byte repeating key)
//! protobuf body. The checksum is the lower-case hex MD5 of the encrypted body followed by a
//! fixed salt, checked when the game loads the save. Only the numbers the screen shows are
//! rewritten; every other field is carried over byte for byte.
//!
//! Key, salt and field numbers follow the MIT-licensed WukongMM project's format notes.

use crate::tree::{Backend, TreeDoc};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const KIND: &str = "Black Myth: Wukong save";
const KEY: [u8; 8] = [0x7B, 0x5C, 0xDA, 0x91, 0x3E, 0xFC, 0xDA, 0x37];
const SALT: &[u8] = b"lhx2tkh6lj1wj8jmrgs3k1xb2brusehx";

fn xor(d: &mut [u8]) {
    for (i, b) in d.iter_mut().enumerate() {
        *b ^= KEY[i & 7];
    }
}

fn md5hex(enc: &[u8]) -> String {
    let mut h = Md5::new();
    h.update(enc);
    h.update(SALT);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn read_varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let (mut x, mut s) = (0u64, 0);
    loop {
        let c = *b.get(*i)?;
        *i += 1;
        if s >= 64 {
            return None;
        }
        x |= ((c & 0x7F) as u64) << s;
        s += 7;
        if c < 0x80 {
            return Some(x);
        }
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let c = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(c);
            return;
        }
        out.push(c | 0x80);
    }
}

/// One field: number, wire type, and the byte range of its payload (for length-delimited the
/// bytes after the length) and of the whole field.
#[derive(Clone, Debug)]
struct F {
    num: u32,
    wire: u8,
    start: usize,
    pay: (usize, usize),
    end: usize,
}

fn fields(b: &[u8]) -> Option<Vec<F>> {
    let mut out = vec![];
    walk(b, |f| out.push(f))?;
    Some(out)
}

/// Reads every field of `b` in turn; `None` when it doesn't read to its end.
fn walk(b: &[u8], mut each: impl FnMut(F)) -> Option<()> {
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let k = read_varint(b, &mut i)?;
        let (num, wire) = ((k >> 3) as u32, (k & 7) as u8);
        let pay = match wire {
            0 => {
                let s = i;
                read_varint(b, &mut i)?;
                (s, i)
            }
            1 | 5 => {
                let s = i;
                i = i.checked_add(if wire == 1 { 8 } else { 4 })?;
                (s, i)
            }
            2 => {
                let l = usize::try_from(read_varint(b, &mut i)?).ok()?;
                let s = i;
                i = i.checked_add(l)?;
                (s, i)
            }
            _ => return None,
        };
        if i > b.len() {
            return None;
        }
        each(F { num, wire, start, pay, end: i });
    }
    Some(())
}

#[derive(Clone, Copy, Debug)]
struct Step {
    field: u32,
    nth: usize,
}

fn nth_field(b: &[u8], s: Step) -> Option<F> {
    fields(b)?.into_iter().filter(|f| f.num == s.field).nth(s.nth)
}

fn st(f: u32, n: usize) -> Step {
    Step { field: f, nth: n }
}

/// Rewrite the message at `path` inside `b` with `f`, resizing the length prefixes on the way.
fn modify(b: &[u8], path: &[Step], f: &dyn Fn(&[u8]) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let Some((first, rest)) = path.split_first() else { return f(b) };
    let fl = nth_field(b, *first)?;
    if fl.wire != 2 {
        return None;
    }
    let inner = modify(&b[fl.pay.0..fl.pay.1], rest, f)?;
    let mut out = b[..fl.start].to_vec();
    put_varint(&mut out, ((fl.num as u64) << 3) | 2);
    put_varint(&mut out, inner.len() as u64);
    out.extend(&inner);
    out.extend(&b[fl.end..]);
    Some(out)
}

/// Replace (or add) a varint / float leaf `last` of the message at `path`.
fn set(b: &[u8], path: &[Step], last: u32, wire: u8, payload: &[u8]) -> Option<Vec<u8>> {
    modify(b, path, &|m| {
        let found = fields(m)?.into_iter().find(|f| f.num == last && f.wire == wire);
        let mut out;
        match found {
            Some(f) => {
                out = m[..f.pay.0].to_vec();
                out.extend(payload);
                out.extend(&m[f.pay.1..]);
            }
            None => {
                out = m.to_vec();
                put_varint(&mut out, ((last as u64) << 3) | wire as u64);
                out.extend(payload);
            }
        }
        Some(out)
    })
}

fn msg_at<'a>(b: &'a [u8], path: &[Step]) -> Option<&'a [u8]> {
    let mut cur = b;
    for s in path {
        let f = nth_field(cur, *s)?;
        if f.wire != 2 {
            return None;
        }
        cur = &cur[f.pay.0..f.pay.1];
    }
    Some(cur)
}

fn get_varint(b: &[u8], path: &[Step], last: u32) -> Option<u64> {
    let cur = msg_at(b, path)?;
    match fields(cur)?.into_iter().find(|f| f.num == last && f.wire == 0) {
        Some(f) => {
            let mut i = f.pay.0;
            read_varint(cur, &mut i)
        }
        None => Some(0),
    }
}

/// The varint fields of a small record (`{1: id, 2: count, …}`) by number.
fn record(m: &[u8]) -> Option<HashMap<u32, u64>> {
    let mut out = HashMap::new();
    for f in fields(m)? {
        if f.wire == 0 {
            let mut i = f.pay.0;
            out.entry(f.num).or_insert(read_varint(m, &mut i)?);
        }
    }
    Some(out)
}

#[derive(Clone, Debug)]
enum Leaf {
    /// A number at `path` + `last`.
    Value { path: Vec<Step>, last: u32, float: bool },
    /// Ticking a missing entry of an owned-things list in the bag: adds `{1: id, serial: n}` as
    /// another `list` field, where `n` is the bag counter `counter` plus one (the counter moves on).
    Add { list: u32, id: u64, serial: u32, counter: u32 },
}

/// The owned-things lists of the bag (`.1.1.2`): spirits in field 7 (serial in 2, counter 6.2),
/// and curios, gourds and vessels among the equipment of field 3 (serial in 4, counter 6.1).
/// Names come from the MIT-licensed black-myth-wukong-achievement-tracker (game table ids).
struct Owned {
    key: &'static str,
    list: u32,
    serial: u32,
    counter: u32,
    range: std::ops::RangeInclusive<u64>,
    names: &'static [(&'static str, &'static str)],
}

const OWNED: [Owned; 4] = [
    Owned { key: "Spirits", list: 7, serial: 2, counter: 2, range: 8000..=8999, names: SPIRITS },
    Owned { key: "Curios", list: 3, serial: 4, counter: 1, range: 16000..=16999, names: CURIOS },
    Owned { key: "Gourds", list: 3, serial: 4, counter: 1, range: 18000..=18999, names: GOURDS },
    Owned { key: "Vessels", list: 3, serial: 4, counter: 1, range: 19000..=19999, names: VESSELS },
];

pub const SPIRITS: &[(&str, &str)] = &[("8011", "Guangmou"), ("8012", "Baw-Li-Guhh-Lang"), ("8013", "Wandering Wight"), ("8014", "Rat Governor"), ("8015", "Gore-Eye Daoist"), ("8017", "Tiger's Acolyte"), ("8020", "Non-Void"), ("8022", "Apramana Bat"), ("8024", "Non-Pure"), ("8025", "Non-White"), ("8026", "Non-Able"), ("8027", "Commander Beetle"), ("8028", "Puppet Tick"), ("8029", "Verdant Glow"), ("8030", "Scorpion Prince"), ("8031", "Centipede Guai"), ("8032", "Top Takes Bottom, Bottom Takes Top"), ("8033", "Father of Stones"), ("8034", "Earth Rakshasa"), ("8035", "Turtle Treasure"), ("8036", "Flint Chief"), ("8037", "Flint Vanguard"), ("8038", "Elder Armourworm"), ("8039", "Mother of Flamlings"), ("8040", "Old Ginseng Guai"), ("8041", "Fungiwoman"), ("8042", "Fungiman"), ("8061", "Wolf Assassin"), ("8062", "Mad Tiger"), ("8063", "Second Rat Prince"), ("8064", "Rat Imperial Guard"), ("8065", "Spearbone"), ("8066", "Civet Sergeant"), ("8067", "Swift Bat"), ("8068", "Poisestone"), ("8069", "Rat Archer"), ("8070", "Earth Wolf"), ("8071", "Falcon Hermit"), ("8072", "Red-Haired Yaksha"), ("8073", "Blade Monk"), ("8074", "Clay Vajra"), ("8075", "Enslaved Yaksha"), ("8076", "Mountain Patroller"), ("8077", "Crow Diviner"), ("8078", "Beetle Captain"), ("8079", "Dragonfly Guai"), ("8081", "Puppet Spider"), ("8083", "Snake Sheriff"), ("8084", "Snake Herbalist"), ("8085", "Lantern Holder"), ("8086", "Charface"), ("8087", "Bull Governor"), ("8088", "Cloudy Mist, Misty Cloud"), ("8092", "Nine-Capped Lingzhi Guai")];

pub const CURIOS: &[(&str, &str)] = &[("16001", "Fine China Tea Bowl"), ("16002", "Cat Eye Beads"), ("16003", "Agate Jar"), ("16004", "Tiger Tally"), ("16005", "Tridacna Pendant"), ("16006", "Goldflora Hairpin"), ("16007", "Glazed Reliquary"), ("16009", "Thunderstone"), ("16010", "Frostsprout Twig"), ("16011", "Snow Fox Brush"), ("16012", "Maitreya's Orb"), ("16013", "Golden Carp"), ("16014", "Jade Moon Rabbit"), ("16015", "Tablet of the Three Supreme"), ("16016", "Preservation Orb"), ("16017", "Gold Sun Crow"), ("16018", "Cuo Jin-Yin Belt Hook"), ("16019", "Gold Button"), ("16020", "Flame Orb"), ("16021", "Daoist's Basket of Fire and Water"), ("16022", "Waterward Orb"), ("16023", "Amber Prayer Beads"), ("16024", "Celestial Registry Tablet"), ("16025", "Tiger Tendon Belt"), ("16026", "Celestial Birthstone Fragment"), ("16027", "Mani Bead"), ("16028", "Boshan Censer"), ("16029", "Back Scratcher"), ("16030", "Auspicious Lantern"), ("16031", "Gold Spikeplate"), ("16032", "Beast Buddha"), ("16033", "Bronze Buddha Pendant"), ("16034", "Thunderflame Seal"), ("16035", "Virtuous Bamboo Engraving"), ("16036", "Spine in the Sack"), ("16037", "White Seashell Waist Chain")];

pub const GOURDS: &[(&str, &str)] = &[("18007", "Xiang River Goddess Gourd"), ("18009", "Trailblazer's Scarlet Gourd"), ("18011", "Qing-Tian Gourd"), ("18012", "Plaguebane Gourd"), ("18013", "Stained Jade Gourd"), ("18014", "Immortal Blessing Gourd"), ("18015", "Multi-Glazed Gourd"), ("18016", "Jade Lotus Gourd"), ("18017", "Fiery Gourd")];

pub const VESSELS: &[(&str, &str)] = &[("19001", "Fireproof Mantle"), ("19002", "Wind Tamer"), ("19004", "Weaver's Needle"), ("19005", "Plantain Fan")];

/// Item names of the bag (`.1.1.2.2`) by game table id. Herbs, materials and most pills follow
/// the English names WukongMM (MIT) shows for those ids; soaks follow the achievement tracker
/// (MIT); formulas carry the name of the pill they make.
pub const ITEMS: &[(&str, &str)] = &[
    ("1107", "Formula: Body-Fleeting Powder"), ("1110", "Formula: Septenary Heartfire Pill"), ("1111", "Formula: Life-Saving Pill"), ("1113", "Formula: Ascension Powder"), ("1115", "Formula: Soul Remigration Pill"), ("1118", "Formula: Essence Decoction"), ("1121", "Formula: Tonifying Decoction"), ("1130", "Formula: Longevity Decoction"), ("1134", "Formula: Fortifying Medicament"), ("1136", "Formula: Mirage Pill"), ("1142", "Formula: Loong Aura Amplification Pellets"), ("1144", "Formula: Evil Repelling Medicament"), ("1166", "Formula: Enhanced Ginseng Pellets"), ("1168", "Formula: Enhanced Tiger Subduing Pellets"),
    ("2205", "Antimiasma Powder"), ("2206", "Shock-Quelling Powder"), ("2207", "Body-Fleeting Powder"), ("2208", "Body-Cooling Powder"), ("2210", "Septenary Heartfire Pill"), ("2211", "Life-Saving Pill"), ("2213", "Ascension Powder"), ("2215", "Soul Remigration Pill"), ("2218", "Essence Decoction"), ("2221", "Tonifying Decoction"), ("2227", "Tiger Subduing Pellets"), ("2230", "Longevity Decoction"), ("2234", "Fortifying Medicament"), ("2236", "Mirage Pill"), ("2245", "Loong Aura Amplification Pellets"), ("2247", "Evil Repelling Medicament"), ("2251", "Enhanced Ginseng Pellets"), ("2253", "Enhanced Tiger Subduing Pellets"),
    ("2301", "Guanyin's Willow Leaf"), ("2302", "Flower Primes"), ("2303", "Turtle Tear"), ("2304", "Stranded Loong's Whisker"), ("2305", "Mount Lingtai Seedlings"), ("2306", "Breath of Fire"), ("2307", "Celestial Lotus Seeds"), ("2308", "Undying Vine"), ("2309", "Tiger Relic"), ("2310", "Laurel Buds"), ("2311", "Sweet Ice"), ("2312", "Thunderbolt Horn"), ("2313", "Deathstinger"), ("2314", "Purple-Veined Peach Pit"), ("2315", "Bee Mountain Stone"), ("2316", "Iron Pellet"), ("2317", "Slumbering Beetle Husk"), ("2318", "Copper Pill"), ("2319", "Goji Shoots"), ("2320", "Fruit of Dao"), ("2321", "Flame Mediator"), ("2322", "Double-Combed Rooster Blood"), ("2323", "Gall Gem"), ("2324", "Graceful Orchid"), ("2325", "Tender Jade Lotus"), ("2326", "Steel Ginseng"), ("2327", "Goat Skull"),
    ("3003", "Mind Core"), ("3201", "Licorice"), ("3202", "Aged Ginseng"), ("3203", "Fragrant Jade Flower"), ("3204", "Purple Lingzhi"), ("3205", "Fire Bellflower"), ("3206", "Gentian"), ("3207", "Tree Pearl"), ("3208", "Celestial Pear"), ("3211", "Millennium Ginseng"), ("3212", "Monkey-Head Fungus"), ("3214", "Nine-Capped Lingzhi"), ("3216", "Jade Lotus"), ("3217", "Snake-Head Mushroom"), ("3218", "Fire Date"),
    ("3301", "Tadpole"), ("3309", "Blood of the Iron Bull"), ("3901", "Jade Fang"), ("3902", "Flame Ebongold"), ("3950", "Yarn"), ("3951", "Silk"), ("3958", "Stone Spirit"), ("3959", "Yaoguai Core"),
    ("6002", "Nine-Capped Lingzhi Seed"), ("6004", "Fragrant Jade Flower Seed"),
];

/// Crafting and alchemy materials whose carry limit WukongMM's game-table export shows as 999.
pub const MATERIALS_999: &[&str] = &["3201", "3202", "3203", "3204", "3206", "3214", "3216", "3217", "3301", "3309", "3950", "3951", "3958", "3959"];

#[derive(Clone, Debug)]
struct WukongBackend {
    raw: Vec<u8>,
    leaves: Vec<Leaf>,
}

/// Split a file into (header message bytes, encrypted body).
fn split(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    // Only the first header and body fields are kept: other data can read as millions of fields.
    let (mut h, mut b) = (None, None);
    walk(d, |x| {
        if x.num == 1 && x.wire == 2 && h.is_none() {
            h = Some(x.pay);
        }
        if x.num == 2 && x.wire == 2 && b.is_none() {
            b = Some(x.pay);
        }
    })?;
    let (h, b) = (h?, b?);
    Some((d[h.0..h.1].to_vec(), d[b.0..b.1].to_vec()))
}

fn join(header: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    put_varint(&mut out, (1 << 3) | 2);
    put_varint(&mut out, header.len() as u64);
    out.extend(header);
    put_varint(&mut out, (2 << 3) | 2);
    put_varint(&mut out, body.len() as u64);
    out.extend(body);
    out
}

const BAG: [Step; 3] = [Step { field: 1, nth: 0 }, Step { field: 1, nth: 0 }, Step { field: 2, nth: 0 }];

/// Add `{1: id, serial: counter + 1}` to the bag's `list` and move the bag counter on.
fn add_owned(body: &[u8], list: u32, id: u64, serial: u32, counter: u32) -> Option<Vec<u8>> {
    let mut cpath = BAG.to_vec();
    cpath.push(st(6, 0));
    msg_at(body, &cpath)?;
    let n = get_varint(body, &cpath, counter)? + 1;
    let mut p = vec![];
    put_varint(&mut p, n);
    let body = set(body, &cpath, counter, 0, &p)?;
    modify(&body, &BAG, &|bag| {
        let mut entry = vec![];
        put_varint(&mut entry, 1 << 3);
        put_varint(&mut entry, id);
        put_varint(&mut entry, (serial as u64) << 3);
        put_varint(&mut entry, n);
        let mut field = vec![];
        put_varint(&mut field, ((list as u64) << 3) | 2);
        put_varint(&mut field, entry.len() as u64);
        field.extend(&entry);
        // Right after the list's last entry (or at the end when the list is empty).
        let at = fields(bag)?.into_iter().filter(|f| f.num == list).last().map_or(bag.len(), |f| f.end);
        let mut out = bag[..at].to_vec();
        out.extend(&field);
        out.extend(&bag[at..]);
        Some(out)
    })
}

impl Backend for WukongBackend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        if changes.is_empty() {
            return Ok(self.raw.clone());
        }
        let (header, enc) = split(&self.raw).ok_or("not a Black Myth: Wukong save")?;
        let mut body = enc;
        xor(&mut body);
        for (id, v) in changes {
            body = match &self.leaves[*id] {
                Leaf::Value { path, last, float } => {
                    let (wire, payload) = if *float {
                        (5u8, (v.as_f64().ok_or("a number is needed")? as f32).to_le_bytes().to_vec())
                    } else {
                        let n = v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)).ok_or("a whole number of 0 or more is needed")?;
                        let mut p = vec![];
                        put_varint(&mut p, n);
                        (0u8, p)
                    };
                    set(&body, path, *last, wire, &payload)
                }
                Leaf::Add { list, id, serial, counter } => {
                    if v.as_bool() != Some(true) {
                        continue;
                    }
                    add_owned(&body, *list, *id, *serial, *counter)
                }
            }
            .ok_or("the save's layout is not what this editor expects")?;
        }
        xor(&mut body);
        let sum = md5hex(&body);
        // The checksum is field 1 of the header (32 characters, same length either way).
        let hf = fields(&header).ok_or("bad header")?;
        let c = hf.iter().find(|f| f.num == 1 && f.wire == 2).ok_or("the header has no checksum")?;
        let mut h = header.clone();
        h[c.pay.0..c.pay.1].copy_from_slice(sum.as_bytes());
        Ok(join(&h, &body))
    }

    fn check(&self, leaf: usize, v: &Value) -> Result<(), String> {
        if let Leaf::Add { .. } = self.leaves[leaf] {
            return if v.as_bool().is_some() { Ok(()) } else { Err("Tick or untick it".into()) };
        }
        if v.as_f64().is_some_and(|f| f < 0.0) {
            return Err("This value can't be negative".into());
        }
        // The game keeps counts as 32-bit numbers.
        if v.as_f64().is_some_and(|f| f > i32::MAX as f64) {
            return Err(format!("At most {}", i32::MAX));
        }
        Ok(())
    }

    fn reshapes(&self, leaf: usize) -> bool {
        matches!(self.leaves[leaf], Leaf::Add { .. })
    }

    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

/// Does the file carry a header whose checksum matches its body?
pub fn looks(d: &[u8]) -> bool {
    let Some((h, enc)) = split(d) else { return false };
    let Some(hf) = fields(&h) else { return false };
    let Some(c) = hf.iter().find(|f| f.num == 1 && f.wire == 2) else { return false };
    &h[c.pay.0..c.pay.1] == md5hex(&enc).as_bytes()
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    let (_, enc) = split(d).ok_or("not a Black Myth: Wukong save")?;
    let mut body = enc;
    xor(&mut body);
    let role = [st(1, 0), st(1, 0)];
    let at = |extra: &[Step]| -> Vec<Step> { role.iter().chain(extra).copied().collect() };
    // Role base (1), bag (2), actor (3) inside the role data.
    let base = at(&[st(1, 0)]);
    let level = get_varint(&body, &base, 4).filter(|_| nth_field(&body, st(1, 0)).is_some()).ok_or("this file holds no character")?;
    let bag = BAG.to_vec();
    let bagf = msg_at(&body, &bag).ok_or("no inventory in this file")?.to_vec();
    let bag_fields = fields(&bagf).ok_or("bad inventory")?;
    // The money entry of type 1 (the game's only currency).
    let money_idx = bag_fields
        .iter()
        .filter(|f| f.num == 1)
        .position(|f| {
            let inner = &bagf[f.pay.0..f.pay.1];
            fields(inner).is_some_and(|ff| ff.iter().any(|x| x.num == 1 && x.wire == 0 && inner[x.pay.0] == 1))
        })
        .ok_or("no Will entry")?;
    let mut will_path = bag.clone();
    will_path.push(st(1, money_idx));
    let prog = at(&[st(3, 0), st(2, 0)]);
    let mut leaves = vec![];
    let mut editable = HashMap::new();
    let mut view = serde_json::Map::new();
    let mut add = |ptr: String, leaf: Leaf, editable_map: &mut HashMap<String, usize>| {
        editable_map.insert(ptr, leaves.len());
        leaves.push(leaf);
    };
    let mut plain = |name: &str, path: Vec<Step>, last: u32, val: Value, float: bool, view: &mut serde_json::Map<String, Value>, ed: &mut HashMap<String, usize>| {
        add(format!("/{name}"), Leaf::Value { path, last, float }, ed);
        view.insert(name.to_string(), val);
    };
    plain("Level", base.clone(), 4, json!(level), false, &mut view, &mut editable);
    plain("Will", will_path.clone(), 2, json!(get_varint(&body, &will_path, 2).unwrap_or(0)), false, &mut view, &mut editable);
    plain("Experience (this level)", prog.clone(), 1, json!(get_varint(&body, &prog, 1).unwrap_or(0)), false, &mut view, &mut editable);
    plain("Sparks", prog.clone(), 2, json!(get_varint(&body, &prog, 2).unwrap_or(0)), false, &mut view, &mut editable);
    plain("Experience (total)", prog.clone(), 7, json!(get_varint(&body, &prog, 7).unwrap_or(0)), false, &mut view, &mut editable);
    // Total play time (seconds): a float in 1.2.1.1 (field 2).
    let tp = [st(1, 0), st(2, 0), st(1, 0), st(1, 0)];
    if let Some(cur) = msg_at(&body, &tp) {
        if let Some(f) = fields(cur).and_then(|ff| ff.into_iter().find(|f| f.num == 2 && f.wire == 5)) {
            let v = f32::from_le_bytes(cur[f.pay.0..f.pay.1].try_into().unwrap());
            plain("Play time (seconds)", tp.to_vec(), 2, json!(v as f64), true, &mut view, &mut editable);
        }
    }
    // The bag's items (field 2: {1: id, 2: count, 3: reserve refilled at shrines}), by id.
    let mut items: Vec<(u64, usize, u64)> = vec![];
    let mut owned: HashMap<u64, ()> = HashMap::new();
    // Numbered over every field 2, as `nth_field` counts them.
    for (n2, f) in bag_fields.iter().filter(|f| f.num == 2).enumerate() {
        if f.wire != 2 {
            continue;
        }
        let Some(r) = record(&bagf[f.pay.0..f.pay.1]) else { continue };
        if let Some(&id) = r.get(&1) {
            if !items.iter().any(|(i, _, _)| *i == id) {
                items.push((id, n2, r.get(&2).copied().unwrap_or(0)));
            }
        }
    }
    for f in bag_fields.iter().filter(|f| (f.num == 3 || f.num == 7) && f.wire == 2) {
        if let Some(id) = record(&bagf[f.pay.0..f.pay.1]).and_then(|r| r.get(&1).copied()) {
            owned.insert(id, ());
        }
    }
    items.sort_by_key(|(id, _, _)| *id);
    let mut inv = serde_json::Map::new();
    for (id, n2, count) in items {
        let mut path = bag.clone();
        path.push(st(2, n2));
        add(format!("/Items/{id}/Count"), Leaf::Value { path, last: 2, float: false }, &mut editable);
        inv.insert(id.to_string(), json!({ "Count": count }));
    }
    view.insert("Items".into(), Value::Object(inv));
    // Spirits, curios, gourds and vessels: owned ones read-only, missing named ones can be ticked.
    let has_counters = bag_fields.iter().any(|f| f.num == 6 && f.wire == 2);
    for o in &OWNED {
        let mut ids: Vec<u64> = owned.keys().copied().filter(|i| o.range.contains(i)).collect();
        ids.extend(o.names.iter().filter_map(|(i, _)| i.parse::<u64>().ok()));
        ids.sort_unstable();
        ids.dedup();
        let mut m = serde_json::Map::new();
        for id in ids {
            // A spirit's 85xx id is a later form of its 80xx one: that spirit is not offered again.
            let have = owned.contains_key(&id) || (o.list == 7 && owned.contains_key(&(id + 500)));
            if !have && has_counters {
                add(format!("/{}/{id}/Owned", o.key), Leaf::Add { list: o.list, id, serial: o.serial, counter: o.counter }, &mut editable);
            }
            if have || has_counters {
                m.insert(id.to_string(), json!({ "Owned": have }));
            }
        }
        view.insert(o.key.into(), Value::Object(m));
    }
    Ok(TreeDoc::new(Value::Object(view), editable, KIND, Box::new(WukongBackend { raw: d.to_vec(), leaves })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        // money entry, base, progress, built by hand
        let mut money = vec![];
        put_varint(&mut money, 1 << 3);
        put_varint(&mut money, 1);
        put_varint(&mut money, 2 << 3);
        put_varint(&mut money, 300);
        let mut bag = vec![];
        put_varint(&mut bag, (1 << 3) | 2);
        put_varint(&mut bag, money.len() as u64);
        bag.extend(&money);
        let mut base = vec![];
        put_varint(&mut base, 4 << 3);
        put_varint(&mut base, 92);
        let mut prog = vec![];
        put_varint(&mut prog, 1 << 3);
        put_varint(&mut prog, 4695);
        let mut actor = vec![];
        put_varint(&mut actor, (2 << 3) | 2);
        put_varint(&mut actor, prog.len() as u64);
        actor.extend(&prog);
        let mut cs = vec![];
        for (n, m) in [(1u64, &base), (2, &bag), (3, &actor)] {
            put_varint(&mut cs, (n << 3) | 2);
            put_varint(&mut cs, m.len() as u64);
            cs.extend(m.iter());
        }
        let mut role = vec![];
        put_varint(&mut role, (1 << 3) | 2);
        put_varint(&mut role, cs.len() as u64);
        role.extend(&cs);
        let mut data = vec![];
        put_varint(&mut data, (1 << 3) | 2);
        put_varint(&mut data, role.len() as u64);
        data.extend(&role);
        xor(&mut data);
        let mut header = vec![];
        put_varint(&mut header, (1 << 3) | 2);
        put_varint(&mut header, 32);
        header.extend(md5hex(&data).as_bytes());
        join(&header, &data)
    }

    #[test]
    fn edit_resizes_and_resigns() {
        let raw = sample();
        assert!(looks(&raw));
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        assert_eq!(doc.view.pointer("/Level").unwrap(), 92);
        assert_eq!(doc.view.pointer("/Will").unwrap(), 300);
        doc.set("/Will", Value::from(99_999_999u64)).unwrap();
        doc.set("/Sparks", Value::from(5)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out), "the checksum is written again");
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Will").unwrap(), 99_999_999u64);
        assert_eq!(again.view.pointer("/Sparks").unwrap(), 5);
        assert_eq!(again.view.pointer("/Level").unwrap(), 92);
    }

    /// A bag with one item, one curio, one spirit and the two serial counters.
    fn sample_with_bag() -> Vec<u8> {
        let rec = |pairs: &[(u64, u64)]| {
            let mut m = vec![];
            for (k, v) in pairs {
                put_varint(&mut m, k << 3);
                put_varint(&mut m, *v);
            }
            m
        };
        let msg = |out: &mut Vec<u8>, n: u64, m: &[u8]| {
            put_varint(out, (n << 3) | 2);
            put_varint(out, m.len() as u64);
            out.extend(m);
        };
        let mut bag = vec![];
        msg(&mut bag, 1, &rec(&[(1, 1), (2, 300)]));
        msg(&mut bag, 2, &rec(&[(1, 3201), (2, 47)]));
        msg(&mut bag, 2, &rec(&[(1, 2227), (2, 9), (3, 8)]));
        msg(&mut bag, 3, &rec(&[(1, 16002), (4, 1)]));
        msg(&mut bag, 6, &rec(&[(1, 1), (2, 1)]));
        msg(&mut bag, 7, &rec(&[(1, 8012), (2, 1)]));
        let mut cs = vec![];
        msg(&mut cs, 1, &rec(&[(4, 10)]));
        msg(&mut cs, 2, &bag);
        let mut actor = vec![];
        msg(&mut actor, 2, &rec(&[(1, 5), (2, 1), (7, 400)]));
        msg(&mut cs, 3, &actor);
        let mut role = vec![];
        msg(&mut role, 1, &cs);
        let mut data = vec![];
        msg(&mut data, 1, &role);
        xor(&mut data);
        let mut header = vec![];
        put_varint(&mut header, (1 << 3) | 2);
        put_varint(&mut header, 32);
        header.extend(md5hex(&data).as_bytes());
        join(&header, &data)
    }

    #[test]
    fn items_and_owned_lists() {
        let raw = sample_with_bag();
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        assert_eq!(doc.view.pointer("/Items/3201/Count").unwrap(), 47);
        assert_eq!(doc.view.pointer("/Curios/16002/Owned").unwrap(), true);
        assert!(!doc.editable.contains_key("/Curios/16002/Owned"), "an owned curio can't be taken away");
        assert_eq!(doc.view.pointer("/Spirits/8011/Owned").unwrap(), false);
        doc.set("/Items/3201/Count", Value::from(999)).unwrap();
        doc.set("/Spirits/8011/Owned", Value::from(true)).unwrap();
        doc.set("/Curios/16001/Owned", Value::from(true)).unwrap();
        doc.set("/Gourds/18007/Owned", Value::from(true)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out));
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Items/3201/Count").unwrap(), 999);
        assert_eq!(again.view.pointer("/Items/2227/Count").unwrap(), 9);
        for p in ["/Spirits/8011/Owned", "/Spirits/8012/Owned", "/Curios/16001/Owned", "/Curios/16002/Owned", "/Gourds/18007/Owned"] {
            assert_eq!(again.view.pointer(p).unwrap(), true, "{p}");
        }
        assert_eq!(again.view.pointer("/Will").unwrap(), 300);
        // The new entries take the next serials and the counters move on.
        let (_, enc) = split(&out).unwrap();
        let mut body = enc;
        xor(&mut body);
        let bag = msg_at(&body, &BAG).unwrap();
        let mut c = BAG.to_vec();
        c.push(st(6, 0));
        assert_eq!(get_varint(&body, &c, 1), Some(3), "a curio and a gourd were added");
        assert_eq!(get_varint(&body, &c, 2), Some(2), "a spirit was added");
        let ids: Vec<u64> = fields(bag).unwrap().iter().filter(|f| f.num == 3).map(|f| record(&bag[f.pay.0..f.pay.1]).unwrap()[&1]).collect();
        assert_eq!(ids, [16002, 16001, 18007]);
    }

    /// A real save, if WUKONG_SAVE points at one: no-change round trip, then counts, a spirit and a curio.
    #[test]
    #[ignore]
    fn real_save() {
        let raw = std::fs::read(std::env::var("WUKONG_SAVE").expect("WUKONG_SAVE")).unwrap();
        assert!(looks(&raw));
        let mut doc = parse(&raw).unwrap();
        assert_eq!(doc.to_bytes().unwrap(), raw);
        println!("{}", doc.view);
        doc.set("/Will", Value::from(9_999_999u64)).unwrap();
        let missing: Vec<String> = doc.editable.keys().filter(|k| k.ends_with("/Owned")).cloned().collect();
        for k in &missing {
            doc.set(k, Value::from(true)).unwrap();
        }
        doc.set("/Items/3201/Count", Value::from(999)).unwrap();
        let out = doc.to_bytes().unwrap();
        assert!(looks(&out));
        let again = parse(&out).unwrap();
        assert_eq!(again.view.pointer("/Will").unwrap(), 9_999_999u64);
        assert_eq!(again.view.pointer("/Items/3201/Count").unwrap(), 999);
        for k in &missing {
            assert_eq!(again.view.pointer(k).unwrap(), true, "{k}");
        }
        println!("added {}", missing.len());
    }
}
