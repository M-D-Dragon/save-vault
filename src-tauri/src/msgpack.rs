//! Décodeur et encodeur MessagePack en Rust pur (converti vers/depuis `serde_json::Value`).
//! Courant sur les jeux Unity, Godot et certains moteurs indépendants (`.msgpack`).

use crate::error::{msg, Result};
use serde_json::{Map, Number, Value};

const MAX_DEPTH: usize = 48;

pub fn is_msgpack(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    // Exige une Map racine MessagePack contenant au moins une clé texte ASCII lisible (évite les faux positifs binaires).
    let first = bytes[0];
    let is_root_map = (0x81..=0x8F).contains(&first) || first == 0xDE || first == 0xDF;
    if !is_root_map {
        return false;
    }
    let Some(Value::Object(map)) = parse_msgpack(bytes) else {
        return false;
    };
    !map.is_empty() && map.keys().any(|k| !k.is_empty() && k.chars().all(|c| !c.is_control()))
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn slice(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }

    fn u16_be(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.slice(2)?.try_into().ok()?))
    }

    fn u32_be(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.slice(4)?.try_into().ok()?))
    }

    fn u64_be(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.slice(8)?.try_into().ok()?))
    }

    fn read_str(&mut self, len: usize) -> Option<String> {
        let b = self.slice(len)?;
        std::str::from_utf8(b).ok().map(str::to_string)
    }

    fn read_value(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        let b = self.byte()?;
        match b {
            0x00..=0x7F => Some(Value::from(b)),
            0x80..=0x8F => self.read_map((b & 0x0F) as usize, depth + 1),
            0x90..=0x9F => self.read_array((b & 0x0F) as usize, depth + 1),
            0xA0..=0xBF => Some(Value::String(self.read_str((b & 0x1F) as usize)?)),
            0xC0 => Some(Value::Null),
            0xC2 => Some(Value::Bool(false)),
            0xC3 => Some(Value::Bool(true)),
            0xC4 => {
                let len = self.byte()? as usize;
                let data = self.slice(len)?;
                Some(Value::String(format!("0x{}", data.iter().map(|x| format!("{x:02X}")).collect::<String>())))
            }
            0xC5 => {
                let len = self.u16_be()? as usize;
                let data = self.slice(len)?;
                Some(Value::String(format!("<bin:{}>", data.len())))
            }
            0xCA => {
                let bits = self.u32_be()?;
                let f = f32::from_bits(bits) as f64;
                Some(Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null))
            }
            0xCB => {
                let bits = self.u64_be()?;
                let f = f64::from_bits(bits);
                Some(Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null))
            }
            0xCC => Some(Value::from(self.byte()?)),
            0xCD => Some(Value::from(self.u16_be()?)),
            0xCE => Some(Value::from(self.u32_be()?)),
            0xCF => Some(Value::from(self.u64_be()?)),
            0xD0 => Some(Value::from(self.byte()? as i8)),
            0xD1 => Some(Value::from(self.u16_be()? as i16)),
            0xD2 => Some(Value::from(self.u32_be()? as i32)),
            0xD3 => Some(Value::from(self.u64_be()? as i64)),
            0xD9 => {
                let len = self.byte()? as usize;
                Some(Value::String(self.read_str(len)?))
            }
            0xDA => {
                let len = self.u16_be()? as usize;
                Some(Value::String(self.read_str(len)?))
            }
            0xDB => {
                let len = self.u32_be()? as usize;
                if len > 4 * 1024 * 1024 {
                    return None;
                }
                Some(Value::String(self.read_str(len)?))
            }
            0xDC => {
                let n = self.u16_be()? as usize;
                self.read_array(n, depth + 1)
            }
            0xDD => {
                let n = self.u32_be()? as usize;
                if n > 100_000 {
                    return None;
                }
                self.read_array(n, depth + 1)
            }
            0xDE => {
                let n = self.u16_be()? as usize;
                self.read_map(n, depth + 1)
            }
            0xDF => {
                let n = self.u32_be()? as usize;
                if n > 100_000 {
                    return None;
                }
                self.read_map(n, depth + 1)
            }
            0xE0..=0xFF => Some(Value::from(b as i8)),
            _ => None,
        }
    }

    fn read_array(&mut self, n: usize, depth: usize) -> Option<Value> {
        if n > 100_000 {
            return None;
        }
        let mut out = Vec::with_capacity(n.min(256));
        for _ in 0..n {
            out.push(self.read_value(depth)?);
        }
        Some(Value::Array(out))
    }

    fn read_map(&mut self, n: usize, depth: usize) -> Option<Value> {
        if n > 100_000 {
            return None;
        }
        let mut out = Map::new();
        for _ in 0..n {
            let k = match self.read_value(depth)? {
                Value::String(s) => s,
                Value::Number(num) => num.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return None,
            };
            let v = self.read_value(depth)?;
            out.insert(k, v);
        }
        Some(Value::Object(out))
    }
}

pub fn parse_msgpack(bytes: &[u8]) -> Option<Value> {
    let mut r = Reader { buf: bytes, pos: 0 };
    let v = r.read_value(0)?;
    (r.pos == bytes.len()).then_some(v)
}

fn write_str(s: &str, out: &mut Vec<u8>) {
    let b = s.as_bytes();
    if b.len() <= 31 {
        out.push(0xA0 | (b.len() as u8));
    } else if b.len() <= u8::MAX as usize {
        out.push(0xD9);
        out.push(b.len() as u8);
    } else if b.len() <= u16::MAX as usize {
        out.push(0xDA);
        out.extend_from_slice(&(b.len() as u16).to_be_bytes());
    } else {
        out.push(0xDB);
        out.extend_from_slice(&(b.len() as u32).to_be_bytes());
    }
    out.extend_from_slice(b);
}

pub fn encode_msgpack(v: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    write_value(v, &mut out)?;
    Ok(out)
}

fn write_value(v: &Value, out: &mut Vec<u8>) -> Result<()> {
    match v {
        Value::Null => out.push(0xC0),
        Value::Bool(b) => out.push(if *b { 0xC3 } else { 0xC2 }),
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                if u <= 0x7F {
                    out.push(u as u8);
                } else if u <= u8::MAX as u64 {
                    out.extend_from_slice(&[0xCC, u as u8]);
                } else if u <= u16::MAX as u64 {
                    out.push(0xCD);
                    out.extend_from_slice(&(u as u16).to_be_bytes());
                } else if u <= u32::MAX as u64 {
                    out.push(0xCE);
                    out.extend_from_slice(&(u as u32).to_be_bytes());
                } else {
                    out.push(0xCF);
                    out.extend_from_slice(&u.to_be_bytes());
                }
            } else if let Some(i) = n.as_i64() {
                if (-32..0).contains(&i) {
                    out.push(i as i8 as u8);
                } else if i >= i8::MIN as i64 && i <= i8::MAX as i64 {
                    out.extend_from_slice(&[0xD0, i as i8 as u8]);
                } else if i >= i16::MIN as i64 && i <= i16::MAX as i64 {
                    out.push(0xD1);
                    out.extend_from_slice(&(i as i16).to_be_bytes());
                } else if i >= i32::MIN as i64 && i <= i32::MAX as i64 {
                    out.push(0xD2);
                    out.extend_from_slice(&(i as i32).to_be_bytes());
                } else {
                    out.push(0xD3);
                    out.extend_from_slice(&i.to_be_bytes());
                }
            } else if let Some(f) = n.as_f64() {
                out.push(0xCB);
                out.extend_from_slice(&f.to_be_bytes());
            } else {
                return msg("Nombre MessagePack invalide.");
            }
        }
        Value::String(s) => write_str(s, out),
        Value::Array(arr) => {
            if arr.len() <= 15 {
                out.push(0x90 | (arr.len() as u8));
            } else if arr.len() <= u16::MAX as usize {
                out.push(0xDC);
                out.extend_from_slice(&(arr.len() as u16).to_be_bytes());
            } else {
                out.push(0xDD);
                out.extend_from_slice(&(arr.len() as u32).to_be_bytes());
            }
            for item in arr {
                write_value(item, out)?;
            }
        }
        Value::Object(map) => {
            if map.len() <= 15 {
                out.push(0x80 | (map.len() as u8));
            } else if map.len() <= u16::MAX as usize {
                out.push(0xDE);
                out.extend_from_slice(&(map.len() as u16).to_be_bytes());
            } else {
                out.push(0xDF);
                out.extend_from_slice(&(map.len() as u32).to_be_bytes());
            }
            for (k, val) in map {
                write_str(k, out);
                write_value(val, out)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn msgpack_aller_retour() {
        let original = json!({
            "player": "Peter",
            "gold": 12500,
            "hardcore": true,
            "hp": 99.5,
            "items": ["web", "suit"]
        });
        let encoded = encode_msgpack(&original).unwrap();
        assert!(is_msgpack(&encoded));
        let decoded = parse_msgpack(&encoded).unwrap();
        assert_eq!(decoded, original);
    }
}
