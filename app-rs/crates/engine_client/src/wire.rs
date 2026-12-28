//! Wire format of the engine's IPC (VS Code `vs/base/parts/ipc`), see
//! docs/rewrite/ENGINE-PROTOCOL.md §2. Port of tests/engine/wire.mjs (layers 1+2).

use serde_json::Value;

/// A decoded/encodable IPC value. `Json` covers the Object tag (objects, null,
/// booleans, floats, numbers outside i32).
#[derive(Clone, Debug, PartialEq)]
pub enum Wire {
    Undefined,
    String(String),
    Buffer(Vec<u8>),
    Array(Vec<Wire>),
    Json(Value),
    Int(i32),
}

pub mod tag {
    pub const UNDEFINED: u8 = 0;
    pub const STRING: u8 = 1;
    pub const BUFFER: u8 = 2;
    pub const VS_BUFFER: u8 = 3;
    pub const ARRAY: u8 = 4;
    pub const OBJECT: u8 = 5;
    pub const INT: u8 = 6;
}

pub const HEADER_LENGTH: usize = 13;
pub const FRAME_REGULAR: u8 = 1;

impl Wire {
    /// Encode a JSON value exactly like the engine's JS serializer would.
    pub fn from_json(v: &Value) -> Wire {
        match v {
            Value::String(s) => Wire::String(s.clone()),
            Value::Array(a) => Wire::Array(a.iter().map(Wire::from_json).collect()),
            Value::Number(n) => match n.as_i64() {
                Some(i) if i >= i32::MIN as i64 && i <= i32::MAX as i64 => Wire::Int(i as i32),
                _ => Wire::Json(v.clone()),
            },
            _ => Wire::Json(v.clone()),
        }
    }

    /// Lossy view as JSON: Undefined → null, Buffer → array of byte numbers.
    pub fn into_json(self) -> Value {
        match self {
            Wire::Undefined => Value::Null,
            Wire::String(s) => Value::String(s),
            Wire::Buffer(b) => Value::Array(b.into_iter().map(Value::from).collect()),
            Wire::Array(a) => Value::Array(a.into_iter().map(Wire::into_json).collect()),
            Wire::Json(v) => v,
            Wire::Int(i) => Value::from(i),
        }
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Wire::Undefined => out.push(tag::UNDEFINED),
            Wire::String(s) => {
                out.push(tag::STRING);
                write_vql(s.len() as u32, out);
                out.extend_from_slice(s.as_bytes());
            }
            Wire::Buffer(b) => {
                out.push(tag::BUFFER);
                write_vql(b.len() as u32, out);
                out.extend_from_slice(b);
            }
            Wire::Array(a) => {
                out.push(tag::ARRAY);
                write_vql(a.len() as u32, out);
                for el in a {
                    el.encode(out);
                }
            }
            Wire::Json(v) => {
                let s = serde_json::to_string(v).expect("json");
                out.push(tag::OBJECT);
                write_vql(s.len() as u32, out);
                out.extend_from_slice(s.as_bytes());
            }
            Wire::Int(i) => {
                out.push(tag::INT);
                write_vql(*i as u32, out);
            }
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode(&mut out);
        out
    }

    pub fn decode(buf: &[u8], pos: &mut usize) -> Result<Wire, DecodeError> {
        let t = *buf.get(*pos).ok_or(DecodeError("value past end of buffer"))?;
        *pos += 1;
        Ok(match t {
            tag::UNDEFINED => Wire::Undefined,
            tag::STRING => Wire::String(String::from_utf8(take(buf, pos)?.to_vec()).map_err(|_| DecodeError("invalid utf-8"))?),
            tag::BUFFER | tag::VS_BUFFER => Wire::Buffer(take(buf, pos)?.to_vec()),
            tag::ARRAY => {
                let n = read_vql(buf, pos)?;
                let mut a = Vec::with_capacity(n.min(1024) as usize);
                for _ in 0..n {
                    a.push(Wire::decode(buf, pos)?);
                }
                Wire::Array(a)
            }
            tag::OBJECT => Wire::Json(serde_json::from_slice(take(buf, pos)?).map_err(|_| DecodeError("invalid json"))?),
            tag::INT => Wire::Int(read_vql(buf, pos)? as i32),
            _ => return Err(DecodeError("unknown data type")),
        })
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Wire::Int(i) => Some(*i as i64),
            Wire::Json(v) => v.as_i64(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError(pub &'static str);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for DecodeError {}

fn take<'a>(buf: &'a [u8], pos: &mut usize) -> Result<&'a [u8], DecodeError> {
    let n = read_vql(buf, pos)? as usize;
    let end = pos.checked_add(n).ok_or(DecodeError("length overflow"))?;
    let s = buf.get(*pos..end).ok_or(DecodeError("value past end of buffer"))?;
    *pos = end;
    Ok(s)
}

/// 7 bits per byte, least significant group first, high bit = more.
pub fn write_vql(mut v: u32, out: &mut Vec<u8>) {
    if v == 0 {
        out.push(0);
        return;
    }
    while v != 0 {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v > 0 {
            b |= 0x80;
        }
        out.push(b);
    }
}

pub fn read_vql(buf: &[u8], pos: &mut usize) -> Result<u32, DecodeError> {
    let mut value: u32 = 0;
    let mut shift = 0u32;
    loop {
        let b = *buf.get(*pos).ok_or(DecodeError("VQL past end of buffer"))?;
        *pos += 1;
        if shift < 32 {
            value |= ((b & 0x7f) as u32) << shift;
        }
        if b & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
    }
}

/// One IPC message body = header value then body value.
pub fn encode_message(header: &Wire, body: &Wire) -> Vec<u8> {
    let mut out = Vec::new();
    header.encode(&mut out);
    body.encode(&mut out);
    out
}

/// Wrap a payload in a Regular frame: [type u8][id u32be=0][ack u32be=0][len u32be] + body.
pub fn frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LENGTH + payload.len());
    out.push(FRAME_REGULAR);
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// Incremental frame reader: feed bytes, take complete Regular frame bodies.
#[derive(Default)]
pub struct FrameReader {
    buf: Vec<u8>,
}

impl FrameReader {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Bytes held that don't make a complete frame yet (after `next_frame` returned None).
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }

    /// Next complete frame body of type Regular (others are skipped).
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        loop {
            if self.buf.len() < HEADER_LENGTH {
                return None;
            }
            let len = u32::from_be_bytes(self.buf[9..13].try_into().unwrap()) as usize;
            if self.buf.len() < HEADER_LENGTH + len {
                return None;
            }
            let kind = self.buf[0];
            let body = self.buf[HEADER_LENGTH..HEADER_LENGTH + len].to_vec();
            self.buf.drain(..HEADER_LENGTH + len);
            if kind == FRAME_REGULAR {
                return Some(body);
            }
        }
    }
}

/// Decode a frame body into (header, body). The handshake frame has no body value.
pub fn decode_message(body: &[u8]) -> Result<(Wire, Wire), DecodeError> {
    let mut pos = 0;
    let header = Wire::decode(body, &mut pos)?;
    let data = if pos < body.len() { Wire::decode(body, &mut pos)? } else { Wire::Undefined };
    Ok((header, data))
}

pub fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn from_hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}
