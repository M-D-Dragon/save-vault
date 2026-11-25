//! Éditeur SQLite visuel (`.sqlite`, `.db`, `.sqlite3`) :
//! exploration des tables, filtrage de lignes et mise à jour atomique de cellules.

use crate::editor;
use crate::error::{msg, AppError, Result};
use rusqlite::{types::Value as SqlValue, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::Path;

pub fn is_sqlite(bytes: &[u8]) -> bool {
    bytes.starts_with(b"SQLite format 3\0")
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SqliteColumn {
    pub name: String,
    pub col_type: String,
    pub pk: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SqliteTableInfo {
    pub name: String,
    pub row_count: usize,
    pub columns: Vec<SqliteColumn>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SqliteRow {
    pub rowid: i64,
    pub values: Vec<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqliteTablePage {
    pub table: String,
    pub columns: Vec<SqliteColumn>,
    pub rows: Vec<SqliteRow>,
    pub total_rows: usize,
    pub page: usize,
    pub page_size: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqliteCellEdit {
    pub table: String,
    pub rowid: i64,
    pub column: String,
    pub value: Value,
}

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

fn map_sql_err(e: rusqlite::Error) -> AppError {
    AppError::Msg(format!("Erreur SQLite : {e}"))
}

fn open_ro(path: &Path) -> Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(map_sql_err)
}

fn verify_table_exists(conn: &Connection, table: &str) -> Result<()> {
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1 AND name NOT LIKE 'sqlite_%')",
            [table],
            |r| r.get(0),
        )
        .map_err(map_sql_err)?;
    if !exists {
        return msg(format!("Table SQLite introuvable : {table}"));
    }
    Ok(())
}

fn load_columns(conn: &Connection, table: &str) -> Result<Vec<SqliteColumn>> {
    let q = format!("PRAGMA table_info({})", quote_ident(table));
    let mut stmt = conn.prepare(&q).map_err(map_sql_err)?;
    let cols = stmt
        .query_map([], |row| {
            Ok(SqliteColumn {
                name: row.get::<_, String>(1)?,
                col_type: row.get::<_, String>(2).unwrap_or_default(),
                pk: row.get::<_, i64>(5).unwrap_or(0) > 0,
            })
        })
        .map_err(map_sql_err)?
        .filter_map(|r| r.ok())
        .collect();
    Ok(cols)
}

fn sql_to_json(val: SqlValue) -> Value {
    match val {
        SqlValue::Null => Value::Null,
        SqlValue::Integer(i) => Value::Number(i.into()),
        SqlValue::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        SqlValue::Text(s) => Value::String(s),
        SqlValue::Blob(b) => Value::String(format!("<BLOB:{} bytes>", b.len())),
    }
}

pub fn list_tables(path: &str) -> Result<Vec<SqliteTableInfo>> {
    let p = editor::checked(path)?;
    let conn = open_ro(&p)?;
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .map_err(map_sql_err)?;
    let names: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .map_err(map_sql_err)?
        .filter_map(|r| r.ok())
        .collect();

    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let columns = load_columns(&conn, &name)?;
        let q = format!("SELECT COUNT(*) FROM {}", quote_ident(&name));
        let count: i64 = conn.query_row(&q, [], |r| r.get(0)).unwrap_or(0);
        out.push(SqliteTableInfo {
            name,
            row_count: count.max(0) as usize,
            columns,
        });
    }
    Ok(out)
}

pub fn read_table(
    path: &str,
    table: &str,
    search: Option<&str>,
    page: usize,
    page_size: usize,
) -> Result<SqliteTablePage> {
    let p = editor::checked(path)?;
    let conn = open_ro(&p)?;
    verify_table_exists(&conn, table)?;
    let columns = load_columns(&conn, table)?;
    let safe_size = page_size.clamp(10, 100);
    let offset = page * safe_size;

    let col_select = if columns.is_empty() {
        "rowid".to_string()
    } else {
        let list = columns
            .iter()
            .map(|c| quote_ident(&c.name))
            .collect::<Vec<_>>()
            .join(", ");
        format!("rowid, {list}")
    };

    let q_ident = quote_ident(table);
    let search_clean = search.map(str::trim).filter(|s| !s.is_empty());

    let (where_clause, param_val) = if let Some(s) = search_clean {
        if columns.is_empty() {
            (String::new(), None)
        } else {
            let conds = columns
                .iter()
                .map(|c| format!("CAST({} AS TEXT) LIKE ?1", quote_ident(&c.name)))
                .collect::<Vec<_>>()
                .join(" OR ");
            (format!(" WHERE ({conds})"), Some(format!("%{s}%")))
        }
    } else {
        (String::new(), None)
    };

    let count_sql = format!("SELECT COUNT(*) FROM {q_ident}{where_clause}");
    let total_rows: i64 = if let Some(ref pv) = param_val {
        conn.query_row(&count_sql, [pv], |r| r.get(0)).unwrap_or(0)
    } else {
        conn.query_row(&count_sql, [], |r| r.get(0)).unwrap_or(0)
    };

    let data_sql = format!(
        "SELECT {col_select} FROM {q_ident}{where_clause} ORDER BY rowid LIMIT {safe_size} OFFSET {offset}"
    );
    let mut stmt = conn.prepare(&data_sql).map_err(map_sql_err)?;
    let col_count = columns.len();
    let mapper = |row: &rusqlite::Row<'_>| -> rusqlite::Result<SqliteRow> {
        let rowid: i64 = row.get(0)?;
        let mut values = Vec::with_capacity(col_count);
        for idx in 0..col_count {
            let v: SqlValue = row.get(idx + 1)?;
            values.push(sql_to_json(v));
        }
        Ok(SqliteRow { rowid, values })
    };

    let rows: Vec<SqliteRow> = if let Some(ref pv) = param_val {
        stmt.query_map([pv], mapper)
            .map_err(map_sql_err)?
            .filter_map(|r| r.ok())
            .collect()
    } else {
        stmt.query_map([], mapper)
            .map_err(map_sql_err)?
            .filter_map(|r| r.ok())
            .collect()
    };

    Ok(SqliteTablePage {
        table: table.to_string(),
        columns,
        rows,
        total_rows: total_rows.max(0) as usize,
        page,
        page_size: safe_size,
    })
}

fn json_to_sql(val: &Value, col_type: &str) -> Result<SqlValue> {
    let ct = col_type.to_ascii_uppercase();
    match val {
        Value::Null => Ok(SqlValue::Null),
        Value::Bool(b) => Ok(SqlValue::Integer(if *b { 1 } else { 0 })),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if ct.contains("REAL") || ct.contains("FLOAT") || ct.contains("DOUBLE") {
                    Ok(SqlValue::Real(i as f64))
                } else {
                    Ok(SqlValue::Integer(i))
                }
            } else if let Some(f) = n.as_f64() {
                if ct.contains("INT") && f.fract() != 0.0 {
                    return msg("Cette colonne attend un nombre entier.");
                }
                Ok(SqlValue::Real(f))
            } else {
                msg("Nombre invalide.")
            }
        }
        Value::String(s) => {
            if ct.contains("INT") {
                if let Ok(i) = s.trim().parse::<i64>() {
                    return Ok(SqlValue::Integer(i));
                }
                return msg(format!("Valeur entière invalide pour cette colonne : {s}"));
            }
            if ct.contains("REAL") || ct.contains("FLOAT") || ct.contains("DOUBLE") {
                if let Ok(f) = s.trim().parse::<f64>() {
                    return Ok(SqlValue::Real(f));
                }
                return msg(format!("Valeur décimale invalide pour cette colonne : {s}"));
            }
            Ok(SqlValue::Text(s.clone()))
        }
        _ => msg("Type de cellule non supporté."),
    }
}

/// Applique une série de modifications dans une copie temporaire via transaction atomique puis commit via `editor::commit`.
pub fn apply_edits(path: &str, edits: &[SqliteCellEdit], dest: Option<&str>) -> Result<usize> {
    if edits.is_empty() {
        return Ok(0);
    }
    let p = editor::checked(path)?;
    let parent = p
        .parent()
        .ok_or_else(|| AppError::Msg("Chemin SQLite invalide.".into()))?;
    let fname = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "db".into());
    let tmp = parent.join(format!("{fname}.savevault_tmp"));

    if tmp.exists() {
        let _ = fs::remove_file(&tmp);
    }
    fs::copy(&p, &tmp)?;

    let res = (|| -> Result<usize> {
        let mut conn = Connection::open(&tmp).map_err(map_sql_err)?;
        let tx = conn.transaction().map_err(map_sql_err)?;
        let mut count = 0usize;
        for ed in edits {
            verify_table_exists(&tx, &ed.table)?;
            let cols = load_columns(&tx, &ed.table)?;
            let col = cols
                .iter()
                .find(|c| c.name == ed.column)
                .ok_or_else(|| AppError::Msg(format!("Colonne introuvable : {}", ed.column)))?;
            let sql_val = json_to_sql(&ed.value, &col.col_type)?;
            let q = format!(
                "UPDATE {} SET {} = ?1 WHERE rowid = ?2",
                quote_ident(&ed.table),
                quote_ident(&ed.column)
            );
            let updated = tx.execute(&q, rusqlite::params![sql_val, ed.rowid]).map_err(map_sql_err)?;
            count += updated;
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(count)
    })();

    match res {
        Ok(n) => {
            let bytes = fs::read(&tmp)?;
            let _ = fs::remove_file(&tmp);
            editor::commit(&p, dest, &bytes)?;
            Ok(n)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_lecture_et_edition_transactionnelle() {
        let dir = std::env::temp_dir().join(format!("sv_sqlite_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("save.sqlite");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute("CREATE TABLE player (name TEXT, gold INTEGER, hp REAL)", []).unwrap();
            conn.execute("INSERT INTO player VALUES ('Aria', 100, 85.5)", []).unwrap();
        }
        let path_str = db_path.to_string_lossy().into_owned();
        let tables = list_tables(&path_str).unwrap();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].name, "player");
        assert_eq!(tables[0].row_count, 1);

        let page = read_table(&path_str, "player", Some("Aria"), 0, 50).unwrap();
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].values[1], Value::Number(100.into()));

        let edits = vec![SqliteCellEdit {
            table: "player".into(),
            rowid: page.rows[0].rowid,
            column: "gold".into(),
            value: Value::Number(99999.into()),
        }];
        let modified = apply_edits(&path_str, &edits, None).unwrap();
        assert_eq!(modified, 1);

        let after = read_table(&path_str, "player", None, 0, 50).unwrap();
        assert_eq!(after.rows[0].values[1], Value::Number(99999.into()));

        let _ = fs::remove_dir_all(&dir);
    }
}
