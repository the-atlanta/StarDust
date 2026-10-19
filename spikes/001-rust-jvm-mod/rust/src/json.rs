//! Hand-rolled JSON: value model, serializer and recursive-descent parser.
//! No external crates. Numbers are kept as raw literal strings so a
//! parse/serialize round-trip is byte-identical on both ports.
//!
//! Supported grammar: objects, arrays, strings (with escapes), numbers,
//! booleans, null. Only ASCII is ever produced by the writer.

use crate::entity::Entity;
use crate::queries::NearHit;
use crate::registry::Registry;
use crate::vec3::round_half_up;

#[derive(Clone)]
pub enum Value {
    Obj(Vec<(String, Value)>),
    Arr(Vec<Value>),
    Str(String),
    /// Number preserved as a raw literal (integer or fixed-point text).
    Num(String),
    Bool(bool),
    Null,
}

impl Value {
    pub fn serialize(&self) -> String {
        let mut sb = String::with_capacity(256);
        self.write_to(&mut sb);
        sb
    }

    pub fn write_to(&self, sb: &mut String) {
        match self {
            Value::Obj(pairs) => {
                sb.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        sb.push(',');
                    }
                    write_escaped(sb, k);
                    sb.push(':');
                    v.write_to(sb);
                }
                sb.push('}');
            }
            Value::Arr(items) => {
                sb.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        sb.push(',');
                    }
                    v.write_to(sb);
                }
                sb.push(']');
            }
            Value::Str(s) => write_escaped(sb, s),
            Value::Num(raw) => sb.push_str(raw),
            Value::Bool(b) => sb.push_str(if *b { "true" } else { "false" }),
            Value::Null => sb.push_str("null"),
        }
    }

    pub fn as_obj(&self) -> &Vec<(String, Value)> {
        match self {
            Value::Obj(p) => p,
            _ => panic!("not an object"),
        }
    }

    pub fn as_arr(&self) -> &Vec<Value> {
        match self {
            Value::Arr(a) => a,
            _ => panic!("not an array"),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

pub fn num_of_long(v: i64) -> Value {
    Value::Num(v.to_string())
}

/// Fixed-point with exactly 6 decimals from a scaled long.
pub fn num_of_scaled(scaled: i64) -> Value {
    Value::Num(format_scaled(scaled))
}

/// Format a value scaled by 1e6 with exactly 6 fractional digits.
pub fn format_scaled(scaled: i64) -> String {
    let neg = scaled < 0;
    let a = if neg { -scaled } else { scaled };
    let ip = a / 1_000_000i64;
    let fp = a % 1_000_000i64;
    let frac = fp.to_string();
    let mut sb = String::with_capacity(24);
    if neg {
        sb.push('-');
    }
    sb.push_str(&ip.to_string());
    sb.push('.');
    for _ in frac.len()..6 {
        sb.push('0');
    }
    sb.push_str(&frac);
    sb
}

/// Escape a string into the buffer, including surrounding quotes.
pub fn write_escaped(sb: &mut String, s: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    sb.push('"');
    for &b in s.as_bytes() {
        match b {
            b'"' => sb.push_str("\\\""),
            b'\\' => sb.push_str("\\\\"),
            b'\n' => sb.push_str("\\n"),
            b'\t' => sb.push_str("\\t"),
            b'\r' => sb.push_str("\\r"),
            _ => {
                if b < 0x20 {
                    sb.push_str("\\u00");
                    sb.push(HEX[((b >> 4) & 0xf) as usize] as char);
                    sb.push(HEX[(b & 0xf) as usize] as char);
                } else {
                    sb.push(b as char);
                }
            }
        }
    }
    sb.push('"');
}

// ----------------------------------------------------------- parser

#[derive(Debug)]
pub struct ParseError {
    pub msg: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.msg)
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Cursor<'a> {
    fn new(s: &'a str) -> Self {
        Cursor {
            bytes: s.as_bytes(),
            i: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.i < self.bytes.len() {
            match self.bytes[self.i] {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Result<u8, ParseError> {
        if self.i >= self.bytes.len() {
            return Err(ParseError {
                msg: format!("unexpected end at {}", self.i),
            });
        }
        Ok(self.bytes[self.i])
    }

    fn next(&mut self) -> Result<u8, ParseError> {
        let c = self.peek()?;
        self.i += 1;
        Ok(c)
    }

    fn expect(&mut self, c: u8) -> Result<(), ParseError> {
        let got = self.next()?;
        if got != c {
            return Err(ParseError {
                msg: format!(
                    "expected '{}' got '{}' at {}",
                    c as char, got as char,
                    self.i - 1
                ),
            });
        }
        Ok(())
    }
}

pub fn parse(text: &str) -> Result<Value, ParseError> {
    let mut c = Cursor::new(text);
    c.skip_ws();
    let v = parse_value(&mut c)?;
    c.skip_ws();
    if c.i != text.len() {
        return Err(ParseError {
            msg: format!("trailing data at {}", c.i),
        });
    }
    Ok(v)
}

fn parse_value(c: &mut Cursor) -> Result<Value, ParseError> {
    c.skip_ws();
    let ch = c.peek()?;
    match ch {
        b'{' => parse_obj(c),
        b'[' => parse_arr(c),
        b'"' => Ok(Value::Str(parse_string(c)?)),
        b't' => {
            expect_literal(c, "true")?;
            Ok(Value::Bool(true))
        }
        b'f' => {
            expect_literal(c, "false")?;
            Ok(Value::Bool(false))
        }
        b'n' => {
            expect_literal(c, "null")?;
            Ok(Value::Null)
        }
        _ => parse_number(c),
    }
}

fn expect_literal(c: &mut Cursor, lit: &str) -> Result<(), ParseError> {
    for &b in lit.as_bytes() {
        c.expect(b)?;
    }
    Ok(())
}

fn parse_obj(c: &mut Cursor) -> Result<Value, ParseError> {
    let mut pairs: Vec<(String, Value)> = Vec::new();
    c.expect(b'{')?;
    c.skip_ws();
    if c.peek()? == b'}' {
        c.next()?;
        return Ok(Value::Obj(pairs));
    }
    loop {
        c.skip_ws();
        let key = parse_string(c)?;
        c.skip_ws();
        c.expect(b':')?;
        let v = parse_value(c)?;
        pairs.push((key, v));
        c.skip_ws();
        let sep = c.next()?;
        if sep == b'}' {
            break;
        }
        if sep != b',' {
            return Err(ParseError {
                msg: format!("expected ',' or '}}' at {}", c.i - 1),
            });
        }
    }
    Ok(Value::Obj(pairs))
}

fn parse_arr(c: &mut Cursor) -> Result<Value, ParseError> {
    let mut items: Vec<Value> = Vec::new();
    c.expect(b'[')?;
    c.skip_ws();
    if c.peek()? == b']' {
        c.next()?;
        return Ok(Value::Arr(items));
    }
    loop {
        let v = parse_value(c)?;
        items.push(v);
        c.skip_ws();
        let sep = c.next()?;
        if sep == b']' {
            break;
        }
        if sep != b',' {
            return Err(ParseError {
                msg: format!("expected ',' or ']' at {}", c.i - 1),
            });
        }
    }
    Ok(Value::Arr(items))
}

fn parse_string(c: &mut Cursor) -> Result<String, ParseError> {
    c.expect(b'"')?;
    let mut sb = String::with_capacity(32);
    loop {
        let ch = c.next()?;
        if ch == b'"' {
            break;
        }
        if ch == b'\\' {
            let esc = c.next()?;
            match esc {
                b'"' => sb.push('"'),
                b'\\' => sb.push('\\'),
                b'/' => sb.push('/'),
                b'b' => sb.push('\u{0008}'),
                b'f' => sb.push('\u{000C}'),
                b'n' => sb.push('\n'),
                b'r' => sb.push('\r'),
                b't' => sb.push('\t'),
                b'u' => {
                    let mut code: u32 = 0;
                    for _ in 0..4 {
                        let hd = c.next()?;
                        code = code * 16 + hex_val(hd)?;
                    }
                    sb.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                _ => {
                    return Err(ParseError {
                        msg: format!("bad escape \\{}", esc as char),
                    })
                }
            }
        } else {
            sb.push(ch as char);
        }
    }
    Ok(sb)
}

fn hex_val(c: u8) -> Result<u32, ParseError> {
    match c {
        b'0'..=b'9' => Ok((c - b'0') as u32),
        b'a'..=b'f' => Ok((c - b'a' + 10) as u32),
        b'A'..=b'F' => Ok((c - b'A' + 10) as u32),
        _ => Err(ParseError {
            msg: format!("bad hex digit {}", c as char),
        }),
    }
}

fn parse_number(c: &mut Cursor) -> Result<Value, ParseError> {
    let start = c.i;
    if c.peek()? == b'-' {
        c.next()?;
    }
    while c.i < c.bytes.len() {
        match c.bytes[c.i] {
            b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-' => c.i += 1,
            _ => break,
        }
    }
    if c.i == start {
        return Err(ParseError {
            msg: format!("bad number at {}", start),
        });
    }
    Ok(Value::Num(
        std::str::from_utf8(&c.bytes[start..c.i]).unwrap().to_string(),
    ))
}

// --------------------------------------------------- workload helpers

/// Serialize an entity to a JSON object (fixed-point coordinates).
pub fn entity_to_json(e: &Entity) -> Value {
    let mut pairs: Vec<(String, Value)> = Vec::new();
    pairs.push(("id".to_string(), num_of_long(e.id as i64)));
    pairs.push(("name".to_string(), Value::Str(e.name.clone())));
    pairs.push(("hp".to_string(), num_of_long(e.hp as i64)));
    pairs.push(("act".to_string(), Value::Bool(e.active)));
    pairs.push((
        "pos".to_string(),
        Value::Arr(vec![
            num_of_scaled(e.scaled_x()),
            num_of_scaled(e.scaled_y()),
            num_of_scaled(e.scaled_z()),
        ]),
    ));
    pairs.push((
        "vel".to_string(),
        Value::Arr(vec![
            num_of_scaled(round_half_up(e.vel.x * 1_000_000.0)),
            num_of_scaled(round_half_up(e.vel.y * 1_000_000.0)),
            num_of_scaled(round_half_up(e.vel.z * 1_000_000.0)),
        ]),
    ));
    pairs.push((
        "tags".to_string(),
        Value::Arr(e.tags.iter().map(|t| Value::Str(t.clone())).collect()),
    ));
    Value::Obj(pairs)
}

/// Serialize the nearest-neighbour result set for a tick.
pub fn near_to_json(tick: u64, hub_id: i64, near: &[NearHit]) -> String {
    let mut arr: Vec<Value> = Vec::new();
    for h in near {
        let mut he: Vec<(String, Value)> = Vec::new();
        he.push(("id".to_string(), num_of_long(h.entity.id as i64)));
        he.push(("name".to_string(), Value::Str(h.entity.name.clone())));
        he.push(("hp".to_string(), num_of_long(h.entity.hp as i64)));
        he.push((
            "dsq".to_string(),
            num_of_scaled(round_half_up(h.dist_sq * 1_000_000.0)),
        ));
        arr.push(Value::Obj(he));
    }
    Value::Obj(vec![
        ("tick".to_string(), num_of_long(tick as i64)),
        ("hub".to_string(), num_of_long(hub_id)),
        ("count".to_string(), num_of_long(near.len() as i64)),
        ("near".to_string(), Value::Arr(arr)),
    ])
    .serialize()
}

/// Serialize the entire registry (sorted by id) for snapshotting.
pub fn registry_to_json(reg: &Registry) -> String {
    let mut arr: Vec<Value> = Vec::new();
    for id in reg.sorted_ids() {
        if let Some(e) = reg.get(id) {
            arr.push(entity_to_json(e));
        }
    }
    Value::Obj(vec![
        ("version".to_string(), num_of_long(1)),
        ("count".to_string(), num_of_long(reg.size() as i64)),
        ("entities".to_string(), Value::Arr(arr)),
    ])
    .serialize()
}

/// Count entity objects inside a parsed snapshot document.
pub fn count_entities_in_snapshot(v: &Value) -> usize {
    match v.get("entities") {
        Some(Value::Arr(items)) => items.len(),
        _ => 0,
    }
}
