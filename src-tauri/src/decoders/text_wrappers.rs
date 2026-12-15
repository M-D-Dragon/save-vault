//! Enveloppes texte et formats sérialisés : RPG Maker MZ zlib-as-text, TyranoScript JS escape,
//! JSON préfixé par longueur .NET (`lenjson`), JSON par chemin (`json_by_path`), lignes Base64
//! (`Base64Lines` / `Base64Values`), JSON imbriqué dans des chaînes (`nested`), JSON Unity
//! non-fini (`NaN`/`Infinity`), JSON lâche Inscryption (`looseson`), Antimatter Dimensions,
//! Cookie Clicker et sérialisation Haxe (OpenFL / HaxeFlixel `.sol`).

use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{
    bufread::{GzDecoder, ZlibDecoder},
    write::{GzEncoder, ZlibEncoder},
    Compression,
};
use serde_json::{json, Map, Number, Value};
use std::io::{Read, Write};

use super::common::{
    find_bytes, inflate_strict, is_recognisable, looks_json, looks_zlib, not_json_start, parse_json, pointer_escape,
};

pub fn is_base64_charset(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

// ------------------------------------------------------------------ RPG Maker MZ (zlib-as-text)

pub fn rpgmz_zlib_open(text: &str) -> Option<Vec<u8>> {
    if text.starts_with('x') && text.chars().all(|c| (c as u32) < 256) {
        let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
        if looks_zlib(&bytes) {
            if let Ok(v) = inflate_strict(&bytes) {
                return Some(v);
            }
        }
    }
    None
}

pub fn rpgmz_zlib_pack(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::new(1));
    z.write_all(data).map_err(|e| e.to_string())?;
    let zipped = z.finish().map_err(|e| e.to_string())?;
    Ok(zipped.iter().map(|&b| b as char).collect::<String>().into_bytes())
}

// ------------------------------------------------------------------ TyranoScript / JavaScript escape()

pub fn js_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "@*_+-./".contains(c) {
            out.push(c);
        } else if (c as u32) < 256 {
            out.push_str(&format!("%{:02X}", c as u32));
        } else {
            let mut buf = [0u16; 2];
            for u in c.encode_utf16(&mut buf) {
                out.push_str(&format!("%u{:04X}", u));
            }
        }
    }
    out
}

pub fn js_unescape(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut units: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if b.get(i + 1) == Some(&b'u') {
                units.push(u16::from_str_radix(s.get(i + 2..i + 6)?, 16).ok()?);
                i += 6;
            } else {
                units.push(u16::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
                i += 3;
            }
        } else {
            units.push(b[i] as u16);
            i += 1;
        }
    }
    String::from_utf16(&units).ok()
}

pub fn js_escape_open(trimmed: &str) -> Option<Vec<u8>> {
    if trimmed.contains('%') && !trimmed.contains(char::is_whitespace) {
        if let Some(plain) = js_unescape(trimmed) {
            if parse_json(plain.trim()).is_some() && js_escape(&plain) == trimmed {
                return Some(plain.into_bytes());
            }
        }
    }
    None
}

pub fn js_escape_pack(data: &[u8]) -> Result<Vec<u8>, String> {
    let s = std::str::from_utf8(data).map_err(|_| "La couche JS escape attend du texte UTF-8".to_string())?;
    Ok(js_escape(s).into_bytes())
}

// ------------------------------------------------------------------ lenjson (.NET BinaryWriter 7-bit length)

pub fn lenjson_open(data: &[u8]) -> Option<(Vec<u8>, usize)> {
    let (mut n, mut shift, mut i) = (0usize, 0u32, 0usize);
    loop {
        let b = *data.get(i)?;
        i += 1;
        n |= ((b & 0x7f) as usize).checked_shl(shift)?;
        if b < 0x80 {
            break;
        }
        shift += 7;
        if i >= 5 {
            return None;
        }
    }
    if i == 1 || n == 0 || data.len() != i + n || data.get(i) != Some(&b'{') {
        return None;
    }
    let body = &data[i..];
    serde_json::from_slice::<Value>(body).ok()?;
    Some((body.to_vec(), i))
}

pub fn lenjson_pack(json: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(json.len() + 5);
    let mut n = json.len();
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
    out.extend_from_slice(json);
    out
}

// ------------------------------------------------------------------ json_by_path (Godot JSON lines)

pub fn json_by_path_open(data: &[u8]) -> Option<(bool, Vec<u8>)> {
    if data.len() < 20 || data.len() > (64 << 20) || data[0] != b'{' || !data.contains(&b'\n') {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    let ends_with_newline = text.ends_with('\n');
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut out = Map::new();
    let mut lines = 0;
    for line in body.split('\n') {
        let Value::Object(mut o) = serde_json::from_str::<Value>(line).ok()? else {
            return None;
        };
        let Some(Value::String(path)) = o.remove("path") else {
            return None;
        };
        if out.insert(path, Value::Object(o)).is_some() {
            return None;
        }
        lines += 1;
    }
    if lines < 3 {
        return None;
    }
    let json = serde_json::to_vec_pretty(&Value::Object(out)).ok()?;
    let closed = json_by_path_close(&json, ends_with_newline).ok()?;
    (closed == data).then_some((ends_with_newline, json))
}

pub fn json_by_path_close(json: &[u8], ends_with_newline: bool) -> Result<Vec<u8>, String> {
    let Value::Object(top) = serde_json::from_slice::<Value>(json).map_err(|e| format!("JSON invalide : {e}"))? else {
        return Err("Une sauvegarde JSON par ligne doit être un objet".into());
    };
    let mut lines = vec![];
    for (path, node) in top {
        let Value::Object(mut o) = node else {
            return Err(format!("{path} doit rester un objet"));
        };
        o.insert("path".to_string(), Value::String(path));
        let mut entries: Vec<(String, Value)> = o.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let sorted: Map<String, Value> = entries.into_iter().collect();
        lines.push(serde_json::to_string(&Value::Object(sorted)).map_err(|e| e.to_string())?);
    }
    let mut out = lines.join("\n");
    if ends_with_newline {
        out.push('\n');
    }
    Ok(out.into_bytes())
}

// ------------------------------------------------------------------ Base64Lines & Base64Values

pub fn base64_lines_open(text: &str) -> Option<(usize, bool, Vec<u8>)> {
    let crlf = text.contains("\r\n");
    let sep = if crlf { "\r\n" } else { "\n" };
    match text.trim_end().split_once(sep) {
        Some((first, _)) if first.len() >= 16 && is_base64_charset(first) => {}
        _ => return None,
    }
    let lines: Vec<&str> = text.trim_end().split(sep).collect();
    if lines.len() < 2 {
        return None;
    }
    let width = lines[0].len();
    let uniform = width >= 16
        && lines[..lines.len() - 1].iter().all(|l| l.len() == width)
        && lines.last().is_some_and(|l| !l.is_empty() && l.len() <= width)
        && lines.iter().all(|l| is_base64_charset(l));
    if !uniform || text.trim_end() != text.trim_end_matches(['\r', '\n']) {
        return None;
    }
    let joined: String = lines.concat();
    let bytes = STANDARD.decode(&joined).ok()?;
    let closed = base64_lines_close(&bytes, width, crlf);
    (is_recognisable(&bytes) && closed.as_slice() == text.trim_end().as_bytes()).then_some((width, crlf, bytes))
}

pub fn base64_lines_close(data: &[u8], width: usize, crlf: bool) -> Vec<u8> {
    let b64 = STANDARD.encode(data);
    let nl = if crlf { "\r\n" } else { "\n" };
    b64.as_bytes()
        .chunks(width.max(1))
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(nl)
        .into_bytes()
}

pub fn base64_values_open(text: &str) -> Option<(bool, Vec<u8>)> {
    if text.len() > (8 << 20) || text.len() < 200 {
        return None;
    }
    let crlf = text.contains("\r\n");
    let nl = if crlf { "\r\n" } else { "\n" };
    let body = text.strip_suffix(nl)?;
    let mut out = vec![];
    for line in body.split(nl) {
        if line.is_empty() || line.len() > 64 || !is_base64_charset(line) {
            return None;
        }
        let raw = STANDARD.decode(line).ok()?;
        let t = std::str::from_utf8(&raw).ok()?;
        if t.is_empty() || !t.chars().all(|c| (' '..='~').contains(&c)) {
            return None;
        }
        out.push(match t.parse::<i64>() {
            Ok(n) if n.to_string() == t => Value::from(n),
            _ => Value::String(t.to_string()),
        });
    }
    let json = serde_json::to_vec(&Value::Array(out)).ok()?;
    (base64_values_close(&json, crlf).ok()?.as_slice() == text.as_bytes()).then_some((crlf, json))
}

pub fn base64_values_close(json: &[u8], crlf: bool) -> Result<Vec<u8>, String> {
    let Value::Array(a) = serde_json::from_slice::<Value>(json).map_err(|e| format!("JSON invalide : {e}"))? else {
        return Err("La sauvegarde Base64 par lignes doit être une liste".into());
    };
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut out = String::new();
    for v in &a {
        let t = match v {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            Value::Bool(b) => i32::from(*b).to_string(),
            _ => return Err("Chaque ligne contient uniquement un nombre ou du texte".into()),
        };
        out.push_str(&STANDARD.encode(t));
        out.push_str(nl);
    }
    Ok(out.into_bytes())
}

// ------------------------------------------------------------------ Nested JSON strings

pub struct NestedOpened {
    pub paths: Vec<String>,
    pub pretty: bool,
    pub bytes: Vec<u8>,
}

fn inner_json(s: &str) -> Option<Value> {
    let t = s.trim();
    let ok = (t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']'));
    if !ok || t.len() < 3 {
        return None;
    }
    match serde_json::from_str::<Value>(t).ok()? {
        v @ (Value::Object(_) | Value::Array(_)) => Some(v),
        _ => None,
    }
}

fn walk_nested(v: &mut Value, ptr: &str, paths: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    match v {
        Value::String(s) => {
            if let Some(mut inner) = inner_json(s) {
                paths.push(ptr.to_string());
                walk_nested(&mut inner, ptr, paths, depth + 1);
                *v = inner;
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter_mut().enumerate() {
                walk_nested(x, &format!("{ptr}/{i}"), paths, depth);
            }
        }
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                walk_nested(x, &format!("{ptr}/{}", pointer_escape(k)), paths, depth);
            }
        }
        _ => {}
    }
}

fn has_quoted_json(data: &[u8]) -> bool {
    let mut from = 1;
    while let Some(p) = data.get(from..).and_then(|d| find_bytes(d, b"\\\"")) {
        if matches!(data[from + p - 1], b'{' | b'[') {
            return true;
        }
        from += p + 1;
    }
    false
}

pub fn nested_open(data: &[u8]) -> Option<NestedOpened> {
    if data.len() > (64 << 20) || not_json_start(data) || !has_quoted_json(data) {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    let t = text.trim_start();
    if !(t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    let mut v: Value = serde_json::from_str(t).ok()?;
    let mut paths = vec![];
    walk_nested(&mut v, "", &mut paths, 0);
    if paths.is_empty() {
        return None;
    }
    let pretty = t.lines().nth(1).is_some_and(|l| l.starts_with([' ', '\t']));
    let bytes = if pretty { serde_json::to_vec_pretty(&v).ok()? } else { serde_json::to_vec(&v).ok()? };
    Some(NestedOpened { paths, pretty, bytes })
}

pub fn nested_close(data: &[u8], paths: &[String], pretty: bool) -> Result<Vec<u8>, String> {
    let mut v: Value = serde_json::from_slice(data).map_err(|e| format!("JSON invalide : {e}"))?;
    for p in paths.iter().rev() {
        let Some(slot) = v.pointer_mut(p) else { continue };
        if matches!(slot, Value::Object(_) | Value::Array(_)) {
            let text = serde_json::to_string(slot).map_err(|e| e.to_string())?;
            *slot = Value::String(text);
        }
    }
    if pretty { serde_json::to_vec_pretty(&v) } else { serde_json::to_vec(&v) }.map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ Unity non-finite JSON (Infinity / -Infinity / NaN)

const INF: &str = "\"\\u0001Infinity\"";
const NINF: &str = "\"\\u0001-Infinity\"";
const NAN_MARKER: &str = "\"\\u0001NaN\"";

pub fn nonfinite_open(data: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(data).ok()?;
    let t = text.trim_start();
    if !(t.starts_with('{') || t.starts_with('[')) || !(text.contains("Infinity") || text.contains("NaN")) {
        return None;
    }
    if serde_json::from_str::<Value>(text).is_ok() {
        return None;
    }
    let (mut out, mut in_str, mut esc) = (String::with_capacity(text.len() + 64), false, false);
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if in_str {
            out.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if c == '"' {
            in_str = true;
        } else if let Some(r) = rest.strip_prefix("-Infinity") {
            out.push_str(NINF);
            rest = r;
            continue;
        } else if let Some(r) = rest.strip_prefix("Infinity") {
            out.push_str(INF);
            rest = r;
            continue;
        } else if let Some(r) = rest.strip_prefix("NaN") {
            out.push_str(NAN_MARKER);
            rest = r;
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    serde_json::from_str::<Value>(&out).ok()?;
    Some(out.into_bytes())
}

pub fn nonfinite_pack(data: &[u8]) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(data).map_err(|e| e.to_string())?;
    Ok(text
        .replace(NINF, "-Infinity")
        .replace(INF, "Infinity")
        .replace(NAN_MARKER, "NaN")
        .into_bytes())
}

// ------------------------------------------------------------------ Inscryption loose JSON

const BARE_KEY: &str = "\"$bare";

fn reads_as_json(t: &str, trimmed_is_json: bool) -> bool {
    let json_space = |s: &str| s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'));
    let start = t.len() - t.trim_start().len();
    let end = t.trim_end().len();
    json_space(&t[..start]) && json_space(&t[end..]) && trimmed_is_json
}

pub fn looseson_open(data: &[u8]) -> Option<Vec<u8>> {
    let t = std::str::from_utf8(data).ok()?;
    if !t.trim_start().starts_with('{') || reads_as_json(t, looks_json(t.trim().as_bytes())) {
        return None;
    }
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len() + 1024);
    let mut stack: Vec<u8> = Vec::new();
    let mut want_key = false;
    let mut n = 0usize;
    let mut i = 0;
    let mut last = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                want_key = false;
            }
            b'{' => {
                stack.push(b'{');
                want_key = true;
            }
            b'[' => {
                stack.push(b'[');
                want_key = false;
            }
            b'}' | b']' => {
                stack.pop();
                want_key = false;
            }
            b',' => want_key = stack.last() == Some(&b'{'),
            b':' => want_key = false,
            c if c.is_ascii_whitespace() => {}
            _ => {
                if c == b'$' && !want_key {
                    let mut j = i;
                    while j < b.len() && !matches!(b[j], b',' | b'}' | b']' | b'\r' | b'\n' | b' ') {
                        j += 1;
                    }
                    out.push_str(&t[last..i]);
                    out.push('"');
                    out.push_str(&t[i..j]);
                    out.push('"');
                    n += 1;
                    last = j;
                    i = j;
                    continue;
                }
                if want_key {
                    let mut j = i;
                    while j < b.len() && !matches!(b[j], b',' | b'}' | b'\r' | b'\n') {
                        j += 1;
                    }
                    out.push_str(&t[last..i]);
                    out.push_str(&format!("{BARE_KEY}{n}\": "));
                    n += 1;
                    last = i;
                    i = j;
                    want_key = false;
                    continue;
                }
            }
        }
        i += 1;
    }
    if n == 0 {
        return None;
    }
    out.push_str(&t[last..]);
    serde_json::from_str::<Value>(&out).ok()?;
    Some(out.into_bytes())
}

fn unquote_refs(t: &str) -> String {
    const R: &str = "\"$iref:";
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(p) = rest.find(R) {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        let end = after.find('"').unwrap_or(after.len());
        let body = &after[..end];
        if body.len() > 6 && body[6..].bytes().all(|c| c.is_ascii_digit()) && end < after.len() {
            out.push_str(body);
            rest = &after[end + 1..];
        } else {
            out.push('"');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

pub fn looseson_pack(plain: &[u8]) -> Vec<u8> {
    let t = String::from_utf8_lossy(plain);
    let mut out = String::with_capacity(t.len());
    let mut rest: &str = &t;
    while let Some(p) = rest.find(BARE_KEY) {
        out.push_str(&rest[..p]);
        let after = &rest[p + BARE_KEY.len()..];
        let digits = after.bytes().take_while(|c| c.is_ascii_digit()).count();
        let tail = &after[digits..];
        if tail.starts_with("\": ") {
            rest = &tail[3..];
        } else if tail.starts_with("\":") {
            rest = &tail[2..];
        } else {
            out.push_str(BARE_KEY);
            rest = after;
        }
    }
    out.push_str(rest);
    unquote_refs(&out).into_bytes()
}

// ------------------------------------------------------------------ Antimatter Dimensions

const AD_PREFIXES: [&str; 3] = [
    "AntimatterDimensionsSavefileFormat",
    "AntimatterDimensionsAndroidSaveFormat",
    "AntimatterDimensionsAppleSaveFormat",
];
const AD_END: &str = "EndOfSavefile";
const AD_LIMIT: u64 = 256 * 1024 * 1024;

pub fn antimatter_open(data: &[u8]) -> Option<(u8, String, Vec<u8>)> {
    let text = std::str::from_utf8(data).ok()?.trim();
    let kind = AD_PREFIXES.iter().position(|p| text.starts_with(p))?;
    let rest = &text[AD_PREFIXES[kind].len()..];
    let version = rest.get(..3)?;
    if !version.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let body = rest[3..].strip_suffix(AD_END).unwrap_or(&rest[3..]);
    let b64 = body.replace("0b", "+").replace("0c", "/").replace("0a", "0");
    let raw = STANDARD
        .decode(format!("{b64}{}", "=".repeat((4 - b64.len() % 4) % 4)))
        .ok()?;
    let mut out = Vec::new();
    let ok = if kind == 0 {
        ZlibDecoder::new(&raw[..]).take(AD_LIMIT).read_to_end(&mut out)
    } else {
        GzDecoder::new(&raw[..]).take(AD_LIMIT).read_to_end(&mut out)
    };
    ok.ok()?;
    Some((kind as u8, version.to_string(), out))
}

pub fn antimatter_close(kind: u8, version: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
    let e = |err: std::io::Error| err.to_string();
    let raw = if kind == 0 {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(plain).map_err(e)?;
        z.finish().map_err(e)?
    } else {
        let mut z = GzEncoder::new(Vec::new(), Compression::default());
        z.write_all(plain).map_err(e)?;
        z.finish().map_err(e)?
    };
    let b64 = STANDARD
        .encode(raw)
        .trim_end_matches('=')
        .replace('0', "0a")
        .replace('+', "0b")
        .replace('/', "0c");
    let prefix = AD_PREFIXES
        .get(kind as usize)
        .ok_or_else(|| "Plateforme Antimatter Dimensions inconnue".to_string())?;
    let end = if kind != 0 || version == "AAB" { AD_END } else { "" };
    Ok(format!("{prefix}{version}{b64}{end}").into_bytes())
}

// ------------------------------------------------------------------ Cookie Clicker

const CC_BUILDINGS: [&str; 20] = [
    "Cursor",
    "Grandma",
    "Farm",
    "Mine",
    "Factory",
    "Bank",
    "Temple",
    "Wizard tower",
    "Shipment",
    "Alchemy lab",
    "Portal",
    "Time machine",
    "Antimatter condenser",
    "Prism",
    "Chancemaker",
    "Fractal engine",
    "Javascript console",
    "Idleverse",
    "Cortex baker",
    "You",
];

const CC_STATS: [(&str, usize); 9] = [
    ("cookies", 0),
    ("cookiesEarned", 1),
    ("cookieClicks", 2),
    ("goldenClicks", 3),
    ("handmadeCookies", 4),
    ("cookiesBeforeAscending", 8),
    ("ascensions", 14),
    ("wrinklersPopped", 17),
    ("santaLevel", 18),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CookieWrap {
    pub escaped_padding: bool,
    pub end: String,
}

fn cc_num(tok: &str) -> Value {
    match tok.trim().parse::<f64>() {
        Ok(f) if f.is_finite() => {
            if f.fract() == 0.0 && f.abs() < 9e15 {
                json!(f as i64)
            } else {
                json!(f)
            }
        }
        _ => Value::Null,
    }
}

fn cc_js_number(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e21 {
        return format!("{}", f as i128);
    }
    let s = format!("{:e}", f);
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

fn cc_patch(tok: &str, new: Option<f64>) -> String {
    match (new, tok.trim().parse::<f64>()) {
        (Some(n), Ok(old)) if n != old => cc_js_number(n),
        (Some(n), Err(_)) if n.is_finite() => cc_js_number(n),
        _ => tok.to_string(),
    }
}

pub fn cookieclicker_open(data: &[u8]) -> Option<(CookieWrap, Vec<u8>, Vec<u8>)> {
    let text = std::str::from_utf8(data).ok()?.trim();
    if text.len() < 40 || text.contains(char::is_whitespace) {
        return None;
    }
    let (body, end) = if let Some(b) = text.strip_suffix("%21END%21") {
        (b, "%21END%21")
    } else if let Some(b) = text.strip_suffix("!END!") {
        (b, "!END!")
    } else {
        (text, "")
    };
    let escaped_padding = body.contains("%3D");
    let body = body.replace("%3D", "=");
    let plain = STANDARD.decode(body.as_bytes()).ok()?;
    let s = String::from_utf8_lossy(&plain);
    let parts: Vec<&str> = s.split('|').collect();
    if parts.len() < 6 || !parts[0].starts_with("2.") || !parts[0][2..].bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let stats: Vec<&str> = parts[4].split(';').collect();
    let mut o = Map::new();
    o.insert("version".into(), json!(parts[0]));
    for (k, i) in CC_STATS {
        o.insert(k.into(), stats.get(i).map(|t| cc_num(t)).unwrap_or(Value::Null));
    }
    let mut b = Map::new();
    for (name, e) in CC_BUILDINGS.iter().zip(parts[5].split(';')) {
        let t: Vec<&str> = e.split(',').collect();
        if t.len() < 4 {
            continue;
        }
        b.insert(
            name.to_string(),
            json!({ "owned": cc_num(t[0]), "bought": cc_num(t[1]), "level": cc_num(t[3]) }),
        );
    }
    o.insert("buildings".into(), Value::Object(b));
    let js = serde_json::to_vec_pretty(&json!({ "Cookie Clicker": Value::Object(o) })).ok()?;
    Some((
        CookieWrap {
            escaped_padding,
            end: end.to_string(),
        },
        plain,
        js,
    ))
}

fn cc_rewrap(wrap: &CookieWrap, plain: &[u8]) -> Vec<u8> {
    let mut b = STANDARD.encode(plain);
    if wrap.escaped_padding {
        b = b.replace('=', "%3D");
    }
    b.push_str(&wrap.end);
    b.into_bytes()
}

pub fn cookieclicker_pack(wrap: &CookieWrap, plain: &[u8], json_bytes: &[u8]) -> Vec<u8> {
    let s = String::from_utf8_lossy(plain).to_string();
    let Ok(v) = serde_json::from_slice::<Value>(json_bytes) else {
        return cc_rewrap(wrap, plain);
    };
    let Some(o) = v.get("Cookie Clicker") else {
        return cc_rewrap(wrap, plain);
    };
    let mut parts: Vec<String> = s.split('|').map(|x| x.to_string()).collect();
    if parts.len() < 6 {
        return cc_rewrap(wrap, plain);
    }
    let mut stats: Vec<String> = parts[4].split(';').map(|x| x.to_string()).collect();
    for (k, i) in CC_STATS {
        if let (Some(n), Some(t)) = (o.get(k).and_then(|x| x.as_f64()), stats.get_mut(i)) {
            *t = cc_patch(t, Some(n));
        }
    }
    if let (Ok(c), Ok(e)) = (stats[0].parse::<f64>(), stats[1].parse::<f64>()) {
        if c > e {
            stats[1] = stats[0].clone();
        }
    }
    parts[4] = stats.join(";");
    let mut ents: Vec<String> = parts[5].split(';').map(|x| x.to_string()).collect();
    for (name, e) in CC_BUILDINGS.iter().zip(ents.iter_mut()) {
        let Some(b) = o.get("buildings").and_then(|b| b.get(*name)) else { continue };
        let mut t: Vec<String> = e.split(',').map(|x| x.to_string()).collect();
        if t.len() < 4 {
            continue;
        }
        t[0] = cc_patch(&t[0], b.get("owned").and_then(|x| x.as_f64()));
        t[1] = cc_patch(&t[1], b.get("bought").and_then(|x| x.as_f64()));
        t[3] = cc_patch(&t[3], b.get("level").and_then(|x| x.as_f64()));
        if let (Ok(a), Ok(bt)) = (t[0].parse::<f64>(), t[1].parse::<f64>()) {
            if bt < a {
                t[1] = t[0].clone();
            }
        }
        if t.len() > 6 {
            if let (Ok(a), Ok(h)) = (t[0].parse::<f64>(), t[6].parse::<f64>()) {
                if h < a {
                    t[6] = t[0].clone();
                }
            }
        }
        *e = t.join(",");
    }
    parts[5] = ents.join(";");
    cc_rewrap(wrap, parts.join("|").as_bytes())
}

// ------------------------------------------------------------------ Haxe serialization (OpenFL / HaxeFlixel .sol)

#[derive(Clone, Debug, PartialEq)]
enum HaxeNode {
    Null,
    True,
    False,
    Zero,
    Int(i64),
    Float(String),
    Str {
        text: String,
        raw: Option<String>,
        was_ref: Option<usize>,
    },
    Object {
        class: Option<Box<HaxeNode>>,
        fields: Vec<(HaxeNode, HaxeNode)>,
    },
    Array(Vec<HaxeItem>),
    List(Vec<HaxeNode>),
    StrMap(Vec<(HaxeNode, HaxeNode)>),
    IntMap(Vec<(i64, HaxeNode)>),
    ObjMap(Vec<(HaxeNode, HaxeNode)>),
    Enum {
        name: Box<HaxeNode>,
        ctor: HaxeEnumCtor,
        args: Vec<HaxeNode>,
    },
    Custom {
        class: Box<HaxeNode>,
        values: Vec<HaxeNode>,
    },
    Exception(Box<HaxeNode>),
    Opaque {
        tag: u8,
        text: String,
        inner: Option<Box<HaxeNode>>,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum HaxeEnumCtor {
    Name(Box<HaxeNode>),
    Index(i64),
}

#[derive(Clone, Debug, PartialEq)]
enum HaxeItem {
    Value(HaxeNode),
    Nulls(usize),
}

struct HaxeReader<'a> {
    s: &'a [u8],
    at: usize,
    strings: Vec<String>,
}

fn haxe_url_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn haxe_url_encode(s: &str) -> String {
    let mut out = String::new();
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&c) {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

impl HaxeReader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }
    fn next(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }
    fn eat(&mut self, c: u8) -> Option<()> {
        (self.next()? == c).then_some(())
    }
    fn take_while(&mut self, f: impl Fn(u8) -> bool) -> &str {
        let start = self.at;
        while self.peek().is_some_and(&f) {
            self.at += 1;
        }
        std::str::from_utf8(&self.s[start..self.at]).unwrap_or("")
    }
    fn int(&mut self) -> Option<i64> {
        let neg = self.peek() == Some(b'-');
        if neg {
            self.at += 1;
        }
        let d = self.take_while(|c| c.is_ascii_digit());
        if d.is_empty() || d.len() > 18 {
            return None;
        }
        let n: i64 = d.parse().ok()?;
        Some(if neg { -n } else { n })
    }
    fn count(&mut self) -> Option<usize> {
        usize::try_from(self.int()?).ok()
    }
    fn float_text(&mut self) -> Option<String> {
        let t = self
            .take_while(|c| c.is_ascii_digit() || b"+-.eE".contains(&c))
            .to_string();
        t.parse::<f64>().ok()?;
        Some(t)
    }
    fn string(&mut self) -> Option<HaxeNode> {
        match self.next()? {
            b'y' => {
                let n = self.count()?;
                self.eat(b':')?;
                let raw = std::str::from_utf8(self.s.get(self.at..self.at + n)?).ok()?.to_string();
                self.at += n;
                let text = haxe_url_decode(&raw)?;
                self.strings.push(text.clone());
                Some(HaxeNode::Str {
                    text,
                    raw: Some(raw),
                    was_ref: None,
                })
            }
            b'R' => {
                let k = self.count()?;
                Some(HaxeNode::Str {
                    text: self.strings.get(k)?.clone(),
                    raw: None,
                    was_ref: Some(k),
                })
            }
            _ => None,
        }
    }
    fn pairs(&mut self, end: u8, key_is_string: bool, d: usize) -> Option<Vec<(HaxeNode, HaxeNode)>> {
        let mut v = vec![];
        while self.peek()? != end {
            let k = if key_is_string { self.string()? } else { self.value(d)? };
            v.push((k, self.value(d)?));
        }
        self.at += 1;
        Some(v)
    }
    fn value(&mut self, depth: usize) -> Option<HaxeNode> {
        if depth > 200 {
            return None;
        }
        let d = depth + 1;
        let tag = self.peek()?;
        if tag == b'y' || tag == b'R' {
            return self.string();
        }
        self.at += 1;
        Some(match tag {
            b'n' => HaxeNode::Null,
            b't' => HaxeNode::True,
            b'f' => HaxeNode::False,
            b'z' => HaxeNode::Zero,
            b'i' => HaxeNode::Int(self.int()?),
            b'd' => HaxeNode::Float(self.float_text()?),
            b'k' | b'm' | b'p' => HaxeNode::Float((tag as char).to_string()),
            b'o' => HaxeNode::Object {
                class: None,
                fields: self.pairs(b'g', true, d)?,
            },
            b'c' => {
                let class = Box::new(self.string()?);
                HaxeNode::Object {
                    class: Some(class),
                    fields: self.pairs(b'g', true, d)?,
                }
            }
            b'a' => {
                let mut items = vec![];
                loop {
                    match self.peek()? {
                        b'h' => {
                            self.at += 1;
                            break;
                        }
                        b'u' => {
                            self.at += 1;
                            items.push(HaxeItem::Nulls(self.count()?));
                        }
                        _ => items.push(HaxeItem::Value(self.value(d)?)),
                    }
                }
                HaxeNode::Array(items)
            }
            b'l' => HaxeNode::List(self.until_depth(b'h', d)?),
            b'b' => HaxeNode::StrMap(self.pairs(b'h', true, d)?),
            b'q' => {
                let mut v = vec![];
                while self.peek()? != b'h' {
                    self.eat(b':')?;
                    let k = self.int()?;
                    v.push((k, self.value(d)?));
                }
                self.at += 1;
                HaxeNode::IntMap(v)
            }
            b'M' => HaxeNode::ObjMap(self.pairs(b'h', false, d)?),
            b'w' | b'j' => {
                let name = Box::new(self.string()?);
                let ctor = if tag == b'w' {
                    HaxeEnumCtor::Name(Box::new(self.string()?))
                } else {
                    self.eat(b':')?;
                    HaxeEnumCtor::Index(self.int()?)
                };
                self.eat(b':')?;
                let n = self.count()?;
                let args = (0..n).map(|_| self.value(d)).collect::<Option<Vec<_>>>()?;
                HaxeNode::Enum { name, ctor, args }
            }
            b'C' => {
                let class = Box::new(self.string()?);
                HaxeNode::Custom {
                    class,
                    values: self.until_depth(b'g', d)?,
                }
            }
            b'x' => HaxeNode::Exception(Box::new(self.value(d)?)),
            b'r' => HaxeNode::Opaque {
                tag,
                text: self.count()?.to_string(),
                inner: None,
            },
            b'v' => {
                let s = &self.s[self.at..];
                let text = if s.len() >= 19 && s[..4].iter().all(u8::is_ascii_digit) && s[4] == b'-' {
                    let t = std::str::from_utf8(&s[..19]).ok()?.to_string();
                    self.at += 19;
                    t
                } else {
                    self.float_text()?
                };
                HaxeNode::Opaque { tag, text, inner: None }
            }
            b's' => {
                let n = self.count()?;
                self.eat(b':')?;
                let b = self.s.get(self.at..self.at + n)?;
                if !b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'%' || *c == b':') {
                    return None;
                }
                self.at += n;
                HaxeNode::Opaque {
                    tag,
                    text: format!("{n}:{}", std::str::from_utf8(b).ok()?),
                    inner: None,
                }
            }
            b'A' | b'B' => HaxeNode::Opaque {
                tag,
                text: String::new(),
                inner: Some(Box::new(self.string()?)),
            },
            _ => return None,
        })
    }
    fn until_depth(&mut self, end: u8, d: usize) -> Option<Vec<HaxeNode>> {
        let mut v = vec![];
        while self.peek()? != end {
            v.push(self.value(d)?);
        }
        self.at += 1;
        Some(v)
    }
}

struct HaxeWriter {
    out: String,
    strings: Vec<String>,
}

impl HaxeWriter {
    fn string(&mut self, text: &str, raw: &Option<String>, was_ref: Option<usize>) {
        if let Some(k) = was_ref {
            if self.strings.get(k).map(String::as_str) == Some(text) {
                self.out.push_str(&format!("R{k}"));
                return;
            }
            if let Some(i) = self.strings.iter().position(|s| s == text) {
                self.out.push_str(&format!("R{i}"));
                return;
            }
        }
        let enc = match raw {
            Some(r) if haxe_url_decode(r).as_deref() == Some(text) => r.clone(),
            _ => haxe_url_encode(text),
        };
        self.out.push_str(&format!("y{}:{enc}", enc.len()));
        self.strings.push(text.to_string());
    }
    fn node(&mut self, n: &HaxeNode) {
        match n {
            HaxeNode::Null => self.out.push('n'),
            HaxeNode::True => self.out.push('t'),
            HaxeNode::False => self.out.push('f'),
            HaxeNode::Zero => self.out.push('z'),
            HaxeNode::Int(i) => self.out.push_str(&format!("i{i}")),
            HaxeNode::Float(t) if t.len() == 1 && "kmp".contains(t.as_str()) => self.out.push_str(t),
            HaxeNode::Float(t) => self.out.push_str(&format!("d{t}")),
            HaxeNode::Str { text, raw, was_ref } => self.string(text, raw, *was_ref),
            HaxeNode::Object { class, fields } => {
                match class {
                    Some(c) => {
                        self.out.push('c');
                        self.node(c);
                    }
                    None => self.out.push('o'),
                }
                for (k, v) in fields {
                    self.node(k);
                    self.node(v);
                }
                self.out.push('g');
            }
            HaxeNode::Array(items) => {
                self.out.push('a');
                for i in items {
                    match i {
                        HaxeItem::Value(v) => self.node(v),
                        HaxeItem::Nulls(n) => self.out.push_str(&format!("u{n}")),
                    }
                }
                self.out.push('h');
            }
            HaxeNode::List(v) => {
                self.out.push('l');
                v.iter().for_each(|x| self.node(x));
                self.out.push('h');
            }
            HaxeNode::StrMap(v) | HaxeNode::ObjMap(v) => {
                self.out.push(if matches!(n, HaxeNode::StrMap(_)) { 'b' } else { 'M' });
                for (k, x) in v {
                    self.node(k);
                    self.node(x);
                }
                self.out.push('h');
            }
            HaxeNode::IntMap(v) => {
                self.out.push('q');
                for (k, x) in v {
                    self.out.push_str(&format!(":{k}"));
                    self.node(x);
                }
                self.out.push('h');
            }
            HaxeNode::Enum { name, ctor, args } => {
                match ctor {
                    HaxeEnumCtor::Name(c) => {
                        self.out.push('w');
                        self.node(name);
                        self.node(c);
                    }
                    HaxeEnumCtor::Index(i) => {
                        self.out.push('j');
                        self.node(name);
                        self.out.push_str(&format!(":{i}"));
                    }
                }
                self.out.push_str(&format!(":{}", args.len()));
                args.iter().for_each(|a| self.node(a));
            }
            HaxeNode::Custom { class, values } => {
                self.out.push('C');
                self.node(class);
                values.iter().for_each(|x| self.node(x));
                self.out.push('g');
            }
            HaxeNode::Exception(v) => {
                self.out.push('x');
                self.node(v);
            }
            HaxeNode::Opaque { tag, text, inner } => {
                self.out.push(*tag as char);
                self.out.push_str(text);
                if let Some(i) = inner {
                    self.node(i);
                }
            }
        }
    }
}

fn haxe_parse(d: &[u8]) -> Option<HaxeNode> {
    let mut r = HaxeReader {
        s: d,
        at: 0,
        strings: vec![],
    };
    let n = r.value(0)?;
    (r.at == d.len()).then_some(n)
}

fn haxe_write(n: &HaxeNode) -> String {
    let mut w = HaxeWriter {
        out: String::new(),
        strings: vec![],
    };
    w.node(n);
    w.out
}

pub fn haxe_looks(d: &[u8]) -> bool {
    d.len() > 3 && b"ocbqMal".contains(&d[0]) && d.is_ascii() && haxe_parse(d).is_some()
}

fn haxe_key_text(k: &HaxeNode) -> String {
    match k {
        HaxeNode::Str { text, .. } => text.clone(),
        other => haxe_placeholder(other),
    }
}

fn haxe_placeholder(n: &HaxeNode) -> String {
    match n {
        HaxeNode::Opaque { tag: b'v', text, .. } => format!("\u{2039}date {text}\u{203A}"),
        HaxeNode::Opaque { tag: b's', text, .. } => {
            format!("\u{2039}{} bytes\u{203A}", text.split(':').nth(1).map_or(0, |b| b.len() * 3 / 4))
        }
        HaxeNode::Opaque { tag: b'r', text, .. } => format!("\u{2039}same as object #{text}\u{203A}"),
        HaxeNode::Opaque { inner: Some(i), .. } => format!("\u{2039}type {}\u{203A}", haxe_key_text(i)),
        HaxeNode::Enum {
            ctor: HaxeEnumCtor::Name(c),
            args,
            ..
        } if args.is_empty() => haxe_key_text(c),
        HaxeNode::Enum {
            ctor: HaxeEnumCtor::Index(i),
            args,
            ..
        } if args.is_empty() => format!("\u{2039}enum #{i}\u{203A}"),
        _ => "\u{2039}kept as it is\u{203A}".into(),
    }
}

fn haxe_float_json(t: &str) -> Value {
    match t {
        "k" => Value::String("NaN".into()),
        "m" => Value::String("-Infinity".into()),
        "p" => Value::String("Infinity".into()),
        _ => t
            .parse::<Number>()
            .map(Value::Number)
            .unwrap_or_else(|_| Value::String(t.into())),
    }
}

fn haxe_pairs_json(v: &[(HaxeNode, HaxeNode)]) -> Value {
    Value::Object(v.iter().map(|(k, x)| (haxe_key_text(k), haxe_to_json(x))).collect())
}

fn haxe_to_json(n: &HaxeNode) -> Value {
    match n {
        HaxeNode::Null => Value::Null,
        HaxeNode::True => Value::Bool(true),
        HaxeNode::False => Value::Bool(false),
        HaxeNode::Zero => Value::from(0),
        HaxeNode::Int(i) => Value::from(*i),
        HaxeNode::Float(t) => haxe_float_json(t),
        HaxeNode::Str { text, .. } => Value::String(text.clone()),
        HaxeNode::Object { fields, .. } => haxe_pairs_json(fields),
        HaxeNode::StrMap(v) => haxe_pairs_json(v),
        HaxeNode::IntMap(v) => Value::Object(v.iter().map(|(k, x)| (k.to_string(), haxe_to_json(x))).collect()),
        HaxeNode::ObjMap(v) => Value::Array(v.iter().map(|(k, x)| Value::Array(vec![haxe_to_json(k), haxe_to_json(x)])).collect()),
        HaxeNode::Array(items) => Value::Array(
            items
                .iter()
                .flat_map(|i| match i {
                    HaxeItem::Value(v) => vec![haxe_to_json(v)],
                    HaxeItem::Nulls(n) => vec![Value::Null; *n],
                })
                .collect(),
        ),
        HaxeNode::List(v) | HaxeNode::Custom { values: v, .. } => Value::Array(v.iter().map(haxe_to_json).collect()),
        HaxeNode::Enum { ctor, args, .. } if !args.is_empty() => {
            let name = match ctor {
                HaxeEnumCtor::Name(c) => haxe_key_text(c),
                HaxeEnumCtor::Index(i) => format!("#{i}"),
            };
            let mut m = Map::new();
            m.insert(name, Value::Array(args.iter().map(haxe_to_json).collect()));
            Value::Object(m)
        }
        HaxeNode::Exception(v) => haxe_to_json(v),
        other => Value::String(haxe_placeholder(other)),
    }
}

fn haxe_number(j: &Value, path: &str) -> Result<f64, String> {
    match j.as_str() {
        Some("NaN") => Ok(f64::NAN),
        Some("Infinity") => Ok(f64::INFINITY),
        Some("-Infinity") => Ok(f64::NEG_INFINITY),
        _ => j.as_f64().ok_or_else(|| format!("{path} doit être un nombre")),
    }
}

fn haxe_float_token(f: f64) -> String {
    if f.is_nan() {
        "k".into()
    } else if f.is_infinite() {
        if f > 0.0 { "p" } else { "m" }.into()
    } else {
        format!("{f}")
    }
}

fn haxe_whole(j: &Value) -> Option<i64> {
    j.as_i64()
        .or_else(|| j.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9.0e15).map(|f| f as i64))
}

fn haxe_set_number(n: &mut HaxeNode, j: &Value, path: &str) -> Result<(), String> {
    let old = haxe_to_json(n);
    if &old == j {
        return Ok(());
    }
    let f = haxe_number(j, path)?;
    if matches!(n, HaxeNode::Float(_)) {
        if old.as_f64() == Some(f) {
            return Ok(());
        }
        *n = HaxeNode::Float(haxe_float_token(f));
        return Ok(());
    }
    *n = match haxe_whole(j).and_then(|i| i32::try_from(i).ok()) {
        Some(0) => HaxeNode::Zero,
        Some(i) => HaxeNode::Int(i.into()),
        None => HaxeNode::Float(haxe_float_token(f)),
    };
    Ok(())
}

fn haxe_apply_pairs(v: &mut [(HaxeNode, HaxeNode)], j: &Value, path: &str) -> Result<(), String> {
    let m = j.as_object().ok_or_else(|| format!("{path} doit rester un objet"))?;
    for (k, x) in v {
        let name = haxe_key_text(k);
        if let Some(n) = m.get(&name) {
            haxe_apply(x, n, &format!("{path}/{name}"))?;
        }
    }
    Ok(())
}

fn haxe_list<'a>(j: &'a Value, path: &str) -> Result<&'a Vec<Value>, String> {
    j.as_array().ok_or_else(|| format!("{path} doit rester une liste"))
}

fn haxe_apply_list(v: &mut [HaxeNode], j: &Value, path: &str) -> Result<(), String> {
    for (i, (x, n)) in v.iter_mut().zip(haxe_list(j, path)?).enumerate() {
        haxe_apply(x, n, &format!("{path}/{i}"))?;
    }
    Ok(())
}

fn haxe_apply(n: &mut HaxeNode, j: &Value, path: &str) -> Result<(), String> {
    match n {
        HaxeNode::Zero | HaxeNode::Int(_) | HaxeNode::Float(_) => haxe_set_number(n, j, path)?,
        HaxeNode::True | HaxeNode::False => {
            *n = if j.as_bool().ok_or_else(|| format!("{path} doit être vrai ou faux"))? {
                HaxeNode::True
            } else {
                HaxeNode::False
            }
        }
        HaxeNode::Str { text, .. } => {
            *text = j.as_str().ok_or_else(|| format!("{path} doit être du texte"))?.to_string()
        }
        HaxeNode::Object { fields, .. } | HaxeNode::StrMap(fields) => haxe_apply_pairs(fields, j, path)?,
        HaxeNode::IntMap(v) => {
            let m = j.as_object().ok_or_else(|| format!("{path} doit rester un objet"))?;
            for (k, x) in v {
                if let Some(n) = m.get(&k.to_string()) {
                    haxe_apply(x, n, &format!("{path}/{k}"))?;
                }
            }
        }
        HaxeNode::ObjMap(v) => {
            for ((_, x), n) in v.iter_mut().zip(haxe_list(j, path)?) {
                if let Some(p) = n.as_array().filter(|p| p.len() == 2) {
                    haxe_apply(x, &p[1], path)?;
                }
            }
        }
        HaxeNode::Array(items) => {
            let l = haxe_list(j, path)?;
            let mut at = 0;
            for it in items {
                match it {
                    HaxeItem::Value(v) => {
                        if let Some(n) = l.get(at) {
                            haxe_apply(v, n, &format!("{path}/{at}"))?;
                        }
                        at += 1;
                    }
                    HaxeItem::Nulls(c) => {
                        if l.iter().skip(at).take(*c).any(|x| !x.is_null()) {
                            return Err(format!("{path} : une entrée vide ne peut pas recevoir de valeur"));
                        }
                        at += *c;
                    }
                }
            }
        }
        HaxeNode::List(v) | HaxeNode::Custom { values: v, .. } => haxe_apply_list(v, j, path)?,
        HaxeNode::Enum { args, .. } if !args.is_empty() => {
            let m = j
                .as_object()
                .filter(|m| m.len() == 1)
                .ok_or_else(|| format!("{path} doit rester intact"))?;
            haxe_apply_list(args, m.values().next().unwrap_or(&Value::Null), path)?;
        }
        HaxeNode::Exception(v) => haxe_apply(v, j, path)?,
        HaxeNode::Null => {
            if !j.is_null() {
                return Err(format!("{path} est null et ne peut pas recevoir de valeur"));
            }
        }
        other => {
            if j.as_str() != Some(&haxe_placeholder(other)) {
                return Err(format!("{path} n'est pas modifiable"));
            }
        }
    }
    Ok(())
}

pub fn haxe_open(d: &[u8]) -> Option<Vec<u8>> {
    if !haxe_looks(d) {
        return None;
    }
    let n = haxe_parse(d)?;
    if haxe_write(&n).as_bytes() != d {
        return None;
    }
    serde_json::to_vec_pretty(&haxe_to_json(&n)).ok()
}

pub fn haxe_save(original: &[u8], json: &[u8]) -> Result<Vec<u8>, String> {
    let mut n = haxe_parse(original).ok_or_else(|| "La sauvegarde Haxe originale n'est plus lisible".to_string())?;
    let j: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    haxe_apply(&mut n, &j, "")?;
    Ok(haxe_write(&n).into_bytes())
}
