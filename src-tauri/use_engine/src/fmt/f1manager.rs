//! F1 Manager career saves (`*.sav` in `SaveGames`): an Unreal save (`GVAS`) whose last part is
//! the game's database. After the Unreal properties come the marker `None None`, four unknown
//! bytes, the size of the compressed data, the sizes of the main database and of its two
//! backups, and one zlib stream holding the three SQLite files one after another.
//!
//! The container follows the MIT-licensed F1-Manager-2022-SaveFile-Repacker by xAranaktu. The
//! database is read as SQLite; the money of the player's team is changed with an SQL update on
//! the main database, which is then packed again. The two backups are left as they are.
//! Checked on an F1 Manager 22 save.

use super::sqlite::Temp;
use crate::tree::{int_in, Backend, TreeDoc};
use flate2::{bufread::ZlibDecoder, write::ZlibEncoder, Compression};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};

pub const KIND: &str = "F1 Manager save";
const MARKER: &[u8] = b"\x00\x05\x00\x00\x00None\x00\x05\x00\x00\x00None\x00";
const MAX_UNPACKED: usize = 512 << 20;
const MAX_BALANCE: i128 = 2_000_000_000;

struct Parts {
    /// Everything before the compressed-size field.
    head: usize,
    sizes: [usize; 3],
    db: Vec<u8>,
}

fn u32_at(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn split(d: &[u8]) -> Option<Parts> {
    if !d.starts_with(b"GVAS") {
        return None;
    }
    let at = d.windows(MARKER.len()).position(|w| w == MARKER)?;
    let head = at + MARKER.len() + 4;
    let zlen = u32_at(d, head)?;
    let sizes = [u32_at(d, head + 4)?, u32_at(d, head + 8)?, u32_at(d, head + 12)?];
    let stream = d.get(head + 16..)?;
    if stream.len() != zlen || stream.first() != Some(&0x78) {
        return None;
    }
    let total = sizes.iter().try_fold(0usize, |a, s| a.checked_add(*s))?;
    if total > MAX_UNPACKED {
        return None;
    }
    let mut db = Vec::new();
    ZlibDecoder::new(stream).take(total as u64 + 1).read_to_end(&mut db).ok()?;
    (db.len() == total && sizes[0] > 100 && db.starts_with(b"SQLite format 3\0")).then_some(Parts { head, sizes, db })
}

pub fn looks(d: &[u8]) -> bool {
    d.starts_with(b"GVAS") && d[..d.len().min(4000)].windows(23).any(|w| w == b"RaceGame.CareerSaveGame")
}

#[derive(Clone, Debug)]
struct F1Backend {
    raw: Vec<u8>,
    head: usize,
    sizes: [usize; 3],
    db: Vec<u8>,
    team: i64,
}

impl Backend for F1Backend {
    fn write(&self, _view: &Value, changes: &[(usize, Value)]) -> Result<Vec<u8>, String> {
        let Some((_, v)) = changes.first() else { return Ok(self.raw.clone()) };
        let balance = int_in(v, 0, MAX_BALANCE, "Money")? as i64;
        let main = &self.db[..self.sizes[0]];
        let tmp = Temp::new(main)?;
        {
            let conn = Connection::open(&tmp.0).map_err(|e| e.to_string())?;
            let n = conn.execute("UPDATE Finance_TeamBalance SET Balance = ?1 WHERE TeamID = ?2", rusqlite::params![balance, self.team]).map_err(|e| e.to_string())?;
            if n != 1 {
                return Err("The team's money was not found in the save".into());
            }
        }
        let new_main = std::fs::read(&tmp.0).map_err(|e| e.to_string())?;
        let mut all = new_main.clone();
        all.extend(&self.db[self.sizes[0]..]);
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(&all).map_err(|e| e.to_string())?;
        let packed = z.finish().map_err(|e| e.to_string())?;
        let mut out = self.raw[..self.head].to_vec();
        for n in [packed.len(), new_main.len(), self.sizes[1], self.sizes[2]] {
            out.extend(u32::try_from(n).map_err(|_| "The save is too large".to_string())?.to_le_bytes());
        }
        out.extend(packed);
        Ok(out)
    }
    fn check(&self, _leaf: usize, v: &Value) -> Result<(), String> {
        int_in(v, 0, MAX_BALANCE, "Money").map(|_| ())
    }
    fn clone_box(&self) -> Box<dyn Backend> {
        Box::new(self.clone())
    }
}

pub fn parse(d: &[u8]) -> Result<TreeDoc, String> {
    build(d).ok_or_else(|| "not an F1 Manager save this editor can read".to_string())
}

fn build(d: &[u8]) -> Option<TreeDoc> {
    let p = split(d)?;
    let main = &p.db[..p.sizes[0]];
    let tmp = Temp::new(main).ok()?;
    let conn = Connection::open_with_flags(&tmp.0, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let (first, last, team): (String, String, i64) = conn.query_row("SELECT FirstName, LastName, TeamID FROM Player LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok()?;
    let balance: i64 = conn.query_row("SELECT Balance FROM Finance_TeamBalance WHERE TeamID = ?1", [team], |r| r.get(0)).ok()?;
    let name: String = conn.query_row("SELECT TeamName FROM Teams WHERE TeamID = ?1", [team], |r| r.get(0)).unwrap_or_default();
    let (day, season): (i64, i64) = conn.query_row("SELECT Day, CurrentSeason FROM Player_State LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).ok()?;
    drop(conn);
    let view = json!({"Career": {"Manager": format!("{first} {last}").trim(), "Team": name, "Season": season, "Day": day, "Money": balance}});
    let mut editable = HashMap::new();
    editable.insert("/Career/Money".to_string(), 0);
    Some(TreeDoc::new(view, editable, KIND, Box::new(F1Backend { raw: d.to_vec(), head: p.head, sizes: p.sizes, db: p.db, team })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save built like the game's: a few Unreal properties, the marker and the packed databases.
    pub fn made(balance: i64) -> Vec<u8> {
        let p = std::env::temp_dir().join(format!("f1_test_{}_{balance}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&p);
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(
                "CREATE TABLE Player (FirstName TEXT, LastName TEXT, TeamID INTEGER, UniqueSeed INTEGER);
                 CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);
                 CREATE TABLE Teams (TeamID INTEGER, TeamName TEXT);
                 CREATE TABLE Finance_TeamBalance (TeamID INTEGER, Balance INTEGER);
                 INSERT INTO Player VALUES ('Test', 'Player', 2, 5);
                 INSERT INTO Player_State VALUES (100, 2023);
                 INSERT INTO Teams VALUES (1, 'Alpha'), (2, 'Beta');
                 INSERT INTO Finance_TeamBalance VALUES (1, 111), (2, 0);",
            )
            .unwrap();
            c.execute("UPDATE Finance_TeamBalance SET Balance = ?1 WHERE TeamID = 2", [balance]).unwrap();
        }
        let main = std::fs::read(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        let backup = main.clone();
        let mut all = main.clone();
        all.extend(&backup);
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(&all).unwrap();
        let packed = z.finish().unwrap();
        let mut d = b"GVAS\x02\0\0\0/Script/RaceGame.CareerSaveGame\0".to_vec();
        d.extend(MARKER);
        d.extend([0u8; 4]);
        d.extend((packed.len() as u32).to_le_bytes());
        for n in [main.len(), backup.len(), 0] {
            d.extend((n as u32).to_le_bytes());
        }
        d.extend(packed);
        d
    }

    #[test]
    fn reads_and_keeps_the_file_when_nothing_changes() {
        let d = made(14_000_000);
        assert!(looks(&d));
        let t = parse(&d).unwrap();
        assert_eq!(t.view.pointer("/Career/Money").unwrap(), 14_000_000);
        assert_eq!(t.view.pointer("/Career/Team").unwrap(), "Beta");
        assert_eq!(t.view.pointer("/Career/Season").unwrap(), 2023);
        assert_eq!(t.to_bytes().unwrap(), d);
    }

    #[test]
    fn money_is_written_and_the_backup_stays() {
        let d = made(5);
        let mut t = parse(&d).unwrap();
        t.set("/Career/Money", json!(99_000_000)).unwrap();
        assert!(t.set("/Career/Money", json!(-1)).is_err());
        let out = t.to_bytes().unwrap();
        let back = parse(&out).unwrap();
        assert_eq!(back.view.pointer("/Career/Money").unwrap(), 99_000_000);
        let (a, b) = (split(&d).unwrap(), split(&out).unwrap());
        assert_eq!(a.db[a.sizes[0]..], b.db[b.sizes[0]..], "the backup database is untouched");
    }

    #[test]
    fn a_zlib_bomb_is_refused() {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
        z.write_all(&vec![0u8; 8 << 20]).unwrap();
        let packed = z.finish().unwrap();
        let mut d = b"GVAS\x02\0\0\0/Script/RaceGame.CareerSaveGame\0".to_vec();
        d.extend(MARKER);
        d.extend([0u8; 4]);
        d.extend((packed.len() as u32).to_le_bytes());
        for n in [1000u32, 0, 0] {
            d.extend(n.to_le_bytes());
        }
        d.extend(&packed);
        assert!(split(&d).is_none());
        let n = d.len() - packed.len() - 12;
        d[n..n + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(split(&d).is_none());
    }

    #[test]
    fn rejects_other_files() {
        assert!(!looks(b"GVAS\0\0\0\0"));
        assert!(parse(b"GVAS\0\0\0\0").is_err());
    }

    /// A real save: `F1_SAVE=path cargo test --release --lib f1manager_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn f1manager_real() {
        let d = std::fs::read(std::env::var("F1_SAVE").unwrap()).unwrap();
        assert!(looks(&d));
        let mut t = parse(&d).unwrap();
        println!("{}", serde_json::to_string_pretty(&t.view).unwrap());
        assert_eq!(t.to_bytes().unwrap(), d);
        t.set("/Career/Money", json!(123_456_789)).unwrap();
        let out = t.to_bytes().unwrap();
        assert_eq!(parse(&out).unwrap().view.pointer("/Career/Money").unwrap(), 123_456_789);
        let (a, b) = (split(&d).unwrap(), split(&out).unwrap());
        assert_eq!(a.db[a.sizes[0]..], b.db[b.sizes[0]..]);
    }
}
