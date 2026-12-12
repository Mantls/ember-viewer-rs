//! Minimal BER (ITU-T X.690) encoder / decoder as needed by Ember+.
//!
//! Decoding produces a generic TLV tree ([`Tlv`]) that supports both definite
//! and indefinite length forms. Encoding always produces definite lengths.

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum BerError {
    #[error("unexpected end of data")]
    Eof,
    #[error("invalid length encoding")]
    BadLength,
    #[error("invalid tag encoding")]
    BadTag,
    #[error("invalid value: {0}")]
    BadValue(&'static str),
    #[error("missing field: {0}")]
    Missing(&'static str),
    #[error("unexpected tag {0:?}")]
    UnexpectedTag(Tag),
}

pub type Result<T> = std::result::Result<T, BerError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    Universal = 0,
    Application = 1,
    Context = 2,
    Private = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tag {
    pub class: Class,
    pub number: u32,
}

impl Tag {
    pub const fn universal(number: u32) -> Self {
        Tag {
            class: Class::Universal,
            number,
        }
    }
    pub const fn app(number: u32) -> Self {
        Tag {
            class: Class::Application,
            number,
        }
    }
    pub const fn ctx(number: u32) -> Self {
        Tag {
            class: Class::Context,
            number,
        }
    }
}

pub mod universal {
    pub const BOOLEAN: u32 = 1;
    pub const INTEGER: u32 = 2;
    pub const OCTET_STRING: u32 = 4;
    pub const NULL: u32 = 5;
    pub const REAL: u32 = 9;
    pub const ENUMERATED: u32 = 10;
    pub const UTF8_STRING: u32 = 12;
    pub const RELATIVE_OID: u32 = 13;
    pub const SEQUENCE: u32 = 16;
    pub const SET: u32 = 17;
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Primitive(Vec<u8>),
    Constructed(Vec<Tlv>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tlv {
    pub tag: Tag,
    pub content: Content,
}

// ---------------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------------

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8> {
        let b = *self.data.get(self.pos).ok_or(BerError::Eof)?;
        self.pos += 1;
        Ok(b)
    }
    fn peek2_is_eoc(&self) -> bool {
        self.data.get(self.pos) == Some(&0) && self.data.get(self.pos + 1) == Some(&0)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(BerError::BadLength)?;
        if end > self.data.len() {
            return Err(BerError::Eof);
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    /// Returns (tag, constructed)
    fn read_tag(&mut self) -> Result<(Tag, bool)> {
        let b = self.byte()?;
        let class = match b >> 6 {
            0 => Class::Universal,
            1 => Class::Application,
            2 => Class::Context,
            _ => Class::Private,
        };
        let constructed = b & 0x20 != 0;
        let mut number = (b & 0x1f) as u32;
        if number == 0x1f {
            number = 0;
            loop {
                let b = self.byte()?;
                if number > (u32::MAX >> 7) {
                    return Err(BerError::BadTag);
                }
                number = (number << 7) | (b & 0x7f) as u32;
                if b & 0x80 == 0 {
                    break;
                }
            }
        }
        Ok((Tag { class, number }, constructed))
    }

    /// Returns None for indefinite length.
    fn read_len(&mut self) -> Result<Option<usize>> {
        let b = self.byte()?;
        if b & 0x80 == 0 {
            return Ok(Some(b as usize));
        }
        let n = (b & 0x7f) as usize;
        if n == 0 {
            return Ok(None);
        }
        if n > 8 {
            return Err(BerError::BadLength);
        }
        let mut len: u64 = 0;
        for _ in 0..n {
            len = (len << 8) | self.byte()? as u64;
        }
        usize::try_from(len)
            .map(Some)
            .map_err(|_| BerError::BadLength)
    }

    fn read_tlv(&mut self, depth: usize) -> Result<Tlv> {
        if depth > 256 {
            return Err(BerError::BadValue("nesting too deep"));
        }
        let (tag, constructed) = self.read_tag()?;
        let len = self.read_len()?;
        if !constructed {
            let len = len.ok_or(BerError::BadLength)?;
            return Ok(Tlv {
                tag,
                content: Content::Primitive(self.take(len)?.to_vec()),
            });
        }
        let mut children = Vec::new();
        match len {
            Some(len) => {
                let body = self.take(len)?;
                let mut sub = Reader { data: body, pos: 0 };
                while sub.pos < body.len() {
                    // tolerate trailing EOC padding
                    if sub.peek2_is_eoc() {
                        sub.pos += 2;
                        continue;
                    }
                    children.push(sub.read_tlv(depth + 1)?);
                }
            }
            None => loop {
                if self.peek2_is_eoc() {
                    self.pos += 2;
                    break;
                }
                if self.pos >= self.data.len() {
                    return Err(BerError::Eof);
                }
                children.push(self.read_tlv(depth + 1)?);
            },
        }
        Ok(Tlv {
            tag,
            content: Content::Constructed(children),
        })
    }
}

/// Decode a single TLV from `data`. Returns the TLV and the number of bytes consumed.
pub fn decode(data: &[u8]) -> Result<(Tlv, usize)> {
    let mut r = Reader { data, pos: 0 };
    let tlv = r.read_tlv(0)?;
    Ok((tlv, r.pos))
}

// ---------------------------------------------------------------------------
// TLV accessors
// ---------------------------------------------------------------------------

impl Tlv {
    pub fn children(&self) -> &[Tlv] {
        match &self.content {
            Content::Constructed(c) => c,
            Content::Primitive(_) => &[],
        }
    }

    pub fn bytes(&self) -> Result<&[u8]> {
        match &self.content {
            Content::Primitive(b) => Ok(b),
            Content::Constructed(_) => Err(BerError::BadValue("expected primitive")),
        }
    }

    /// Find a direct child with the given context tag and return its single inner TLV
    /// (explicit tagging).
    pub fn ctx(&self, n: u32) -> Option<&Tlv> {
        self.children()
            .iter()
            .find(|c| c.tag == Tag::ctx(n))
            .and_then(|c| c.children().first())
    }

    /// The single inner TLV of an explicitly tagged wrapper.
    pub fn inner(&self) -> Result<&Tlv> {
        self.children().first().ok_or(BerError::Missing("inner"))
    }

    pub fn as_int(&self) -> Result<i64> {
        decode_int(self.bytes()?)
    }
    pub fn as_i32(&self) -> Result<i32> {
        let v = self.as_int()?;
        i32::try_from(v).map_err(|_| BerError::BadValue("integer out of range"))
    }
    pub fn as_u32(&self) -> Result<u32> {
        let v = self.as_int()?;
        u32::try_from(v).map_err(|_| BerError::BadValue("integer out of range"))
    }
    pub fn as_bool(&self) -> Result<bool> {
        Ok(self.bytes()?.first().copied().unwrap_or(0) != 0)
    }
    pub fn as_real(&self) -> Result<f64> {
        decode_real(self.bytes()?)
    }
    pub fn as_string(&self) -> Result<String> {
        Ok(String::from_utf8_lossy(self.bytes()?).into_owned())
    }
    pub fn as_oid(&self) -> Result<Vec<u32>> {
        decode_relative_oid(self.bytes()?)
    }
}

pub fn decode_int(b: &[u8]) -> Result<i64> {
    if b.is_empty() {
        return Ok(0);
    }
    if b.len() > 8 {
        return Err(BerError::BadValue("integer too long"));
    }
    let mut v: i64 = if b[0] & 0x80 != 0 { -1 } else { 0 };
    for &x in b {
        v = (v << 8) | x as i64;
    }
    Ok(v)
}

pub fn decode_relative_oid(b: &[u8]) -> Result<Vec<u32>> {
    let mut out = Vec::new();
    let mut cur: u64 = 0;
    let mut pending = false;
    for &x in b {
        cur = (cur << 7) | (x & 0x7f) as u64;
        pending = true;
        if cur > u32::MAX as u64 {
            return Err(BerError::BadValue("oid component too large"));
        }
        if x & 0x80 == 0 {
            out.push(cur as u32);
            cur = 0;
            pending = false;
        }
    }
    if pending {
        return Err(BerError::BadValue("truncated oid"));
    }
    Ok(out)
}

pub fn decode_real(b: &[u8]) -> Result<f64> {
    if b.is_empty() {
        return Ok(0.0);
    }
    let first = b[0];
    if first & 0x80 != 0 {
        // binary encoding
        let sign = if first & 0x40 != 0 { -1.0 } else { 1.0 };
        let base: f64 = match (first >> 4) & 0x03 {
            0 => 2.0,
            1 => 8.0,
            2 => 16.0,
            _ => return Err(BerError::BadValue("reserved real base")),
        };
        let scale = ((first >> 2) & 0x03) as i32;
        let (exp_len, mut idx) = match first & 0x03 {
            0 => (1usize, 1usize),
            1 => (2, 1),
            2 => (3, 1),
            _ => (*b.get(1).ok_or(BerError::Eof)? as usize, 2),
        };
        let exp_bytes = b.get(idx..idx + exp_len).ok_or(BerError::Eof)?;
        let exponent = decode_int(exp_bytes)?;
        idx += exp_len;
        let mut mantissa: f64 = 0.0;
        for &x in &b[idx..] {
            mantissa = mantissa * 256.0 + x as f64;
        }
        let v = sign * mantissa * 2f64.powi(scale) * base.powf(exponent as f64);
        Ok(v)
    } else if first & 0x40 != 0 {
        match first {
            0x40 => Ok(f64::INFINITY),
            0x41 => Ok(f64::NEG_INFINITY),
            0x42 => Ok(f64::NAN),
            0x43 => Ok(-0.0),
            _ => Err(BerError::BadValue("unknown special real")),
        }
    } else {
        // decimal (ISO 6093) encoding
        let s = std::str::from_utf8(&b[1..]).map_err(|_| BerError::BadValue("bad decimal real"))?;
        s.trim()
            .replace(',', ".")
            .parse::<f64>()
            .map_err(|_| BerError::BadValue("bad decimal real"))
    }
}

// ---------------------------------------------------------------------------
// Encoding
// ---------------------------------------------------------------------------

impl Tlv {
    pub fn prim(tag: Tag, bytes: Vec<u8>) -> Tlv {
        Tlv {
            tag,
            content: Content::Primitive(bytes),
        }
    }
    pub fn cons(tag: Tag, children: Vec<Tlv>) -> Tlv {
        Tlv {
            tag,
            content: Content::Constructed(children),
        }
    }
    /// Explicit context tag wrapping `inner`.
    pub fn ctx_wrap(n: u32, inner: Tlv) -> Tlv {
        Tlv::cons(Tag::ctx(n), vec![inner])
    }
    pub fn sequence(children: Vec<Tlv>) -> Tlv {
        Tlv::cons(Tag::universal(universal::SEQUENCE), children)
    }
    pub fn set(children: Vec<Tlv>) -> Tlv {
        Tlv::cons(Tag::universal(universal::SET), children)
    }
    pub fn int(v: i64) -> Tlv {
        Tlv::prim(Tag::universal(universal::INTEGER), encode_int(v))
    }
    pub fn boolean(v: bool) -> Tlv {
        Tlv::prim(
            Tag::universal(universal::BOOLEAN),
            vec![if v { 0xff } else { 0 }],
        )
    }
    pub fn utf8(s: &str) -> Tlv {
        Tlv::prim(
            Tag::universal(universal::UTF8_STRING),
            s.as_bytes().to_vec(),
        )
    }
    pub fn octets(b: &[u8]) -> Tlv {
        Tlv::prim(Tag::universal(universal::OCTET_STRING), b.to_vec())
    }
    pub fn null() -> Tlv {
        Tlv::prim(Tag::universal(universal::NULL), vec![])
    }
    pub fn real(v: f64) -> Tlv {
        Tlv::prim(Tag::universal(universal::REAL), encode_real(v))
    }
    pub fn oid(path: &[u32]) -> Tlv {
        Tlv::prim(
            Tag::universal(universal::RELATIVE_OID),
            encode_relative_oid(path),
        )
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    pub fn encode_into(&self, out: &mut Vec<u8>) {
        let constructed = matches!(self.content, Content::Constructed(_));
        write_tag(out, self.tag, constructed);
        match &self.content {
            Content::Primitive(b) => {
                write_len(out, b.len());
                out.extend_from_slice(b);
            }
            Content::Constructed(children) => {
                let mut body = Vec::new();
                for c in children {
                    c.encode_into(&mut body);
                }
                write_len(out, body.len());
                out.extend_from_slice(&body);
            }
        }
    }
}

fn write_tag(out: &mut Vec<u8>, tag: Tag, constructed: bool) {
    let mut first = (tag.class as u8) << 6;
    if constructed {
        first |= 0x20;
    }
    if tag.number < 0x1f {
        out.push(first | tag.number as u8);
    } else {
        out.push(first | 0x1f);
        write_base128(out, tag.number);
    }
}

fn write_base128(out: &mut Vec<u8>, v: u32) {
    let mut tmp = [0u8; 5];
    let mut n = 0;
    let mut v = v;
    loop {
        tmp[n] = (v & 0x7f) as u8;
        n += 1;
        v >>= 7;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(tmp[i] | if i > 0 { 0x80 } else { 0 });
    }
}

fn write_len(out: &mut Vec<u8>, len: usize) {
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let bytes = (len as u64).to_be_bytes();
        let skip = bytes.iter().take_while(|&&b| b == 0).count();
        out.push(0x80 | (8 - skip) as u8);
        out.extend_from_slice(&bytes[skip..]);
    }
}

pub fn encode_int(v: i64) -> Vec<u8> {
    let bytes = v.to_be_bytes();
    let mut start = 0;
    while start < 7 {
        let b = bytes[start];
        let next = bytes[start + 1];
        if (b == 0x00 && next & 0x80 == 0) || (b == 0xff && next & 0x80 != 0) {
            start += 1;
        } else {
            break;
        }
    }
    bytes[start..].to_vec()
}

pub fn encode_relative_oid(path: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    for &c in path {
        write_base128(&mut out, c);
    }
    out
}

pub fn encode_real(v: f64) -> Vec<u8> {
    if v == 0.0 {
        return if v.is_sign_negative() {
            vec![0x43]
        } else {
            vec![]
        };
    }
    if v.is_nan() {
        return vec![0x42];
    }
    if v.is_infinite() {
        return vec![if v > 0.0 { 0x40 } else { 0x41 }];
    }
    let bits = v.to_bits();
    let negative = bits >> 63 != 0;
    let raw_exp = ((bits >> 52) & 0x7ff) as i64;
    let raw_mant = bits & ((1u64 << 52) - 1);
    let (mut mantissa, mut exponent) = if raw_exp == 0 {
        (raw_mant, -1074i64) // subnormal
    } else {
        (raw_mant | (1u64 << 52), raw_exp - 1075)
    };
    // normalise: mantissa odd
    let tz = mantissa.trailing_zeros();
    mantissa >>= tz;
    exponent += tz as i64;

    let exp_bytes = encode_int(exponent);
    let mut out = Vec::with_capacity(12);
    let mut first = 0x80u8;
    if negative {
        first |= 0x40;
    }
    match exp_bytes.len() {
        1 => {}
        2 => first |= 0x01,
        3 => first |= 0x02,
        _ => first |= 0x03,
    }
    out.push(first);
    if exp_bytes.len() > 3 {
        out.push(exp_bytes.len() as u8);
    }
    out.extend_from_slice(&exp_bytes);
    let mb = mantissa.to_be_bytes();
    let skip = mb.iter().take_while(|&&b| b == 0).count();
    out.extend_from_slice(&mb[skip..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int_roundtrip() {
        for v in [
            0i64,
            1,
            -1,
            127,
            128,
            -128,
            -129,
            255,
            256,
            65535,
            i32::MAX as i64,
            i64::MIN,
            i64::MAX,
        ] {
            assert_eq!(decode_int(&encode_int(v)).unwrap(), v, "{v}");
        }
        assert_eq!(encode_int(128), vec![0x00, 0x80]);
        assert_eq!(encode_int(-128), vec![0x80]);
    }

    #[test]
    fn real_roundtrip() {
        for v in [
            1.0,
            -1.0,
            0.5,
            2.5e-7,
            -1234.5678,
            1e-300,
            1e300,
            f64::MIN_POSITIVE,
            5e-324,
            0.1,
        ] {
            assert_eq!(decode_real(&encode_real(v)).unwrap(), v, "{v}");
        }
        assert!(decode_real(&encode_real(f64::NAN)).unwrap().is_nan());
        assert_eq!(
            decode_real(&encode_real(f64::INFINITY)).unwrap(),
            f64::INFINITY
        );
    }

    #[test]
    fn oid_roundtrip() {
        let p = vec![1, 2, 127, 128, 16384, u32::MAX];
        assert_eq!(decode_relative_oid(&encode_relative_oid(&p)).unwrap(), p);
    }

    #[test]
    fn indefinite_length() {
        // [APP 1] constructed, indefinite, containing [0] { INTEGER 5 }, then EOC
        let data = [0x61, 0x80, 0xa0, 0x03, 0x02, 0x01, 0x05, 0x00, 0x00];
        let (tlv, used) = decode(&data).unwrap();
        assert_eq!(used, data.len());
        assert_eq!(tlv.tag, Tag::app(1));
        assert_eq!(tlv.ctx(0).unwrap().as_int().unwrap(), 5);
    }

    #[test]
    fn tlv_roundtrip() {
        let t = Tlv::cons(
            Tag::app(40),
            vec![
                Tlv::ctx_wrap(0, Tlv::utf8(&"x".repeat(300))),
                Tlv::ctx_wrap(1, Tlv::real(2.5)),
            ],
        );
        let enc = t.encode();
        let (d, n) = decode(&enc).unwrap();
        assert_eq!(n, enc.len());
        assert_eq!(d, t);
    }
}
