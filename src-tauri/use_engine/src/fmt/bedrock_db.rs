//! Minecraft Bedrock Edition worlds exported as `.mcworld` (a zip of the world folder): the
//! world's LevelDB database (`db/`) holds the local player under the key `~local_player`, as
//! little-endian NBT. The database is loaded into memory (Mojang's tables compress blocks with
//! zlib, id 2, or raw deflate, id 4), the player is read or written there, and the database's
//! files replace the old `db/` set in a new archive, which is read back before it is used.

use rusty_leveldb::env::Env;
use rusty_leveldb::{Compressor, CompressorList, MemEnv, Options, Status, StatusCode, DB};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::rc::Rc;

/// The archive entry the player is shown under (it is not a file of the archive).
pub const PLAYER: &str = "db/~local_player";
const KEY: &[u8] = b"~local_player";
/// Biggest archive, and biggest database once unpacked, opened this way (the database is
/// copied into memory).
const MAX: usize = 512 << 20;

fn fail(e: std::io::Error) -> Status {
    Status::new(StatusCode::CompressionError, &e.to_string())
}

struct Zlib;
impl Compressor for Zlib {
    fn encode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
        e.write_all(&b).map_err(fail)?;
        e.finish().map_err(fail)
    }
    fn decode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut o = vec![];
        flate2::read::ZlibDecoder::new(&b[..]).read_to_end(&mut o).map_err(fail)?;
        Ok(o)
    }
}

struct Deflate;
impl Compressor for Deflate {
    fn encode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        e.write_all(&b).map_err(fail)?;
        e.finish().map_err(fail)
    }
    fn decode(&self, b: Vec<u8>) -> rusty_leveldb::Result<Vec<u8>> {
        let mut o = vec![];
        flate2::read::DeflateDecoder::new(&b[..]).read_to_end(&mut o).map_err(fail)?;
        Ok(o)
    }
}

/// A world archive: it has `level.dat` and a database.
pub fn is_world(names: &[String]) -> bool {
    names.iter().any(|n| n == "level.dat") && names.iter().any(|n| n == "db/CURRENT")
}

/// The database of `archive`, opened in memory, and the memory it lives in.
fn open(archive: &[u8]) -> Result<(DB, Rc<Box<dyn Env>>), String> {
    if archive.len() > MAX {
        return Err("the world is too big to open".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|e| e.to_string())?;
    let env: Rc<Box<dyn Env>> = Rc::new(Box::new(MemEnv::new()));
    env.mkdir(Path::new("db")).map_err(|e| e.to_string())?;
    let mut total = 0usize;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().to_string();
        let Some(rest) = name.strip_prefix("db/") else { continue };
        if rest.is_empty() || rest.contains('/') || rest == "LOCK" || !f.is_file() {
            continue;
        }
        let room = MAX.saturating_sub(total);
        if f.size() as usize > room {
            return Err("the world's database is too big to open".into());
        }
        let mut b = vec![];
        (&mut f).take(room as u64 + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
        total += b.len();
        if total > MAX {
            return Err("the world's database is too big to open".into());
        }
        let mut w = env.open_writable_file(Path::new(&name)).map_err(|e| e.to_string())?;
        w.write_all(&b).map_err(|e| e.to_string())?;
    }
    let mut list = CompressorList::new();
    list.set_with_id(0, rusty_leveldb::compressor::NoneCompressor);
    list.set_with_id(2, Zlib);
    list.set_with_id(4, Deflate);
    let mut opt = Options::default();
    opt.env = env.clone();
    opt.compressor_list = Rc::new(list);
    // New tables are written the way the game writes them.
    opt.compressor = 4;
    opt.create_if_missing = false;
    opt.reuse_logs = false;
    Ok((DB::open("db", opt).map_err(|e| e.to_string())?, env))
}

/// The local player's NBT in a world archive. (The database library can panic on a damaged
/// database: that reads as no player.)
pub fn read_player(archive: &[u8]) -> Option<Vec<u8>> {
    std::panic::catch_unwind(|| read_player_inner(archive)).ok().flatten()
}

fn read_player_inner(archive: &[u8]) -> Option<Vec<u8>> {
    let (mut db, _) = open(archive).ok()?;
    db.get(KEY).map(|b| b.to_vec())
}

/// The world archive with the local player replaced by `player`: every entry outside `db/` is
/// copied as it was and the database's files after the write replace the old ones. The new
/// archive is read back and must hold `player`. (A panic in the database library is an error:
/// nothing is written.)
pub fn write_player(archive: &[u8], player: &[u8]) -> Result<Vec<u8>, String> {
    std::panic::catch_unwind(|| write_player_inner(archive, player)).unwrap_or_else(|_| Err("the world's database couldn't be read".into()))
}

fn write_player_inner(archive: &[u8], player: &[u8]) -> Result<Vec<u8>, String> {
    if read_player(archive).as_deref() == Some(player) {
        return Ok(archive.to_vec());
    }
    let (mut db, env) = open(archive)?;
    if db.get(KEY).is_none() {
        return Err("the world has no local player".into());
    }
    db.put(KEY, player).map_err(|e| e.to_string())?;
    db.flush().map_err(|e| e.to_string())?;
    db.close().map_err(|e| e.to_string())?;
    let mut files = vec![];
    let mut children = env.children(Path::new("db")).map_err(|e| e.to_string())?;
    children.sort();
    for c in children {
        let name = c.to_string_lossy().replace('\\', "/");
        if name == "LOCK" || name.is_empty() {
            continue;
        }
        let p = Path::new("db").join(&c);
        let mut b = vec![];
        env.open_sequential_file(&p).map_err(|e| e.to_string())?.read_to_end(&mut b).map_err(|e| e.to_string())?;
        files.push((format!("db/{name}"), b));
    }
    use zip::write::SimpleFileOptions;
    let err = |e: zip::result::ZipError| e.to_string();
    let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut src = zip::ZipArchive::new(Cursor::new(archive)).map_err(err)?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut placed = false;
    for i in 0..src.len() {
        let f = src.by_index_raw(i).map_err(err)?;
        let entry = f.name().to_string();
        match entry.strip_prefix("db/") {
            // The old database files go; LOCK and the folder entry stay.
            Some(rest) if !rest.is_empty() && rest != "LOCK" && !rest.contains('/') => {
                drop(f);
                if !placed {
                    for (n, b) in &files {
                        out.start_file(n.as_str(), deflated).map_err(err)?;
                        out.write_all(b).map_err(|e| e.to_string())?;
                    }
                    placed = true;
                }
            }
            _ => out.raw_copy_file(f).map_err(err)?,
        }
    }
    let new = out.finish().map_err(err)?.into_inner();
    if read_player(&new).as_deref() != Some(player) {
        return Err("the edited world didn't read back as expected; nothing was written".into());
    }
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world archive made here: level.dat, a database holding the player and one other key,
    /// and a file outside `db/`.
    fn world(player: &[u8]) -> Vec<u8> {
        let env: Rc<Box<dyn Env>> = Rc::new(Box::new(MemEnv::new()));
        let mut opt = Options::default();
        opt.env = env.clone();
        let mut db = DB::open("db", opt).unwrap();
        db.put(KEY, player).unwrap();
        db.put(b"chunk", &[7; 300]).unwrap();
        db.flush().unwrap();
        db.close().unwrap();
        use zip::write::SimpleFileOptions;
        let o = SimpleFileOptions::default();
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        z.start_file("level.dat", o).unwrap();
        z.write_all(b"level").unwrap();
        z.start_file("world_icon.jpeg", o).unwrap();
        z.write_all(b"icon").unwrap();
        for c in env.children(Path::new("db")).unwrap() {
            let mut b = vec![];
            env.open_sequential_file(&Path::new("db").join(&c)).unwrap().read_to_end(&mut b).unwrap();
            z.start_file(format!("db/{}", c.to_string_lossy()), o).unwrap();
            z.write_all(&b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn entry(archive: &[u8], name: &str) -> Option<Vec<u8>> {
        let mut z = zip::ZipArchive::new(Cursor::new(archive)).ok()?;
        let mut out = vec![];
        z.by_name(name).ok()?.read_to_end(&mut out).ok()?;
        Some(out)
    }

    #[test]
    fn the_player_is_read_and_written_in_the_database() {
        let a = world(b"old player");
        let names: Vec<String> = zip::ZipArchive::new(Cursor::new(&a)).unwrap().file_names().map(str::to_string).collect();
        assert!(is_world(&names));
        assert_eq!(read_player(&a).as_deref(), Some(&b"old player"[..]));
        // Unchanged: the same archive.
        assert_eq!(write_player(&a, b"old player").unwrap(), a);
        let b = write_player(&a, b"new player, longer").unwrap();
        assert_eq!(read_player(&b).as_deref(), Some(&b"new player, longer"[..]));
        // Files outside the database are kept, and the other keys too.
        assert_eq!(entry(&b, "level.dat").as_deref(), Some(&b"level"[..]));
        assert_eq!(entry(&b, "world_icon.jpeg").as_deref(), Some(&b"icon"[..]));
        let (mut db, _) = open(&b).unwrap();
        assert_eq!(db.get(b"chunk").as_deref(), Some(&[7u8; 300][..]));
        // Written twice, it still reads.
        let c = write_player(&b, b"third").unwrap();
        assert_eq!(read_player(&c).as_deref(), Some(&b"third"[..]));
    }

    #[test]
    fn a_world_without_a_player_or_a_damaged_one_is_refused() {
        assert!(read_player(b"not a zip").is_none());
        assert!(write_player(b"not a zip", b"x").is_err());
        let a = world(b"p");
        let mut cut = a.clone();
        cut.truncate(a.len() / 2);
        assert!(read_player(&cut).is_none());
        assert!(write_player(&cut, b"x").is_err());
    }

    /// Every key and value of a world's database.
    fn all(archive: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
        use rusty_leveldb::LdbIterator;
        let (mut db, _) = open(archive).unwrap();
        let mut it = db.new_iter().unwrap();
        let mut out = vec![];
        while it.advance() {
            if let Some((k, v)) = it.current() {
                out.push((k.to_vec(), v.to_vec()));
            }
        }
        out
    }

    /// Research aid: SAVE_EDITOR_MCWORLD = `.mcworld` files separated by `|`. The player is
    /// written back changed; every other key must keep its value.
    #[test]
    #[ignore]
    fn real_files() {
        for path in std::env::var("SAVE_EDITOR_MCWORLD").unwrap().split('|').filter(|s| !s.is_empty()) {
            let a = std::fs::read(path).unwrap();
            let p = read_player(&a).expect(path);
            assert_eq!(write_player(&a, &p).unwrap(), a);
            let mut q = p.clone();
            q.extend_from_slice(&[0; 3]);
            let b = write_player(&a, &q).unwrap();
            let (x, y) = (all(&a), all(&b));
            assert_eq!(x.len(), y.len(), "{path}");
            for ((k1, v1), (k2, v2)) in x.iter().zip(&y) {
                assert_eq!(k1, k2);
                if k1 != KEY {
                    assert!(v1 == v2, "{path}: {:?} changed", String::from_utf8_lossy(k1));
                }
            }
            println!("{path}: {} keys, player {} bytes, archive {} -> {} bytes", x.len(), p.len(), a.len(), b.len());
        }
    }
}
