//! Bounded proto3 wire subset adapted from BotArk muse-native/protobuf.ts (MIT).
//! No recursive decoding, no unchecked offset arithmetic, no group fields.
use crate::{Error, Result};
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_FIELDS: usize = 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed32(&'a [u8]),
    Fixed64(&'a [u8]),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field<'a> {
    pub number: u32,
    pub wire: Wire<'a>,
}
#[derive(Default)]
pub struct Writer {
    parts: Vec<u8>,
}
fn valid_field(number: u32) -> bool {
    number > 0 && number < (1 << 29)
}
fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 128 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
impl Writer {
    pub fn new() -> Self {
        Self::default()
    }
    fn key(&mut self, number: u32, wire: u8) -> Result<()> {
        if !valid_field(number) {
            return Err(Error::Protocol);
        }
        write_varint(&mut self.parts, (u64::from(number) << 3) | u64::from(wire));
        Ok(())
    }
    pub fn uint(&mut self, number: u32, value: u64) -> Result<&mut Self> {
        if self.parts.len() > MAX_BYTES - 15 {
            return Err(Error::Limit);
        }
        self.key(number, 0)?;
        write_varint(&mut self.parts, value);
        Ok(self)
    }
    pub fn bytes(&mut self, number: u32, value: &[u8]) -> Result<&mut Self> {
        if self
            .parts
            .len()
            .checked_add(value.len())
            .and_then(|n| n.checked_add(15))
            .is_none_or(|n| n > MAX_BYTES)
        {
            return Err(Error::Limit);
        }
        self.key(number, 2)?;
        write_varint(&mut self.parts, value.len() as u64);
        self.parts.extend_from_slice(value);
        Ok(self)
    }
    pub fn string(&mut self, number: u32, value: &str) -> Result<&mut Self> {
        self.bytes(number, value.as_bytes())
    }
    pub fn finish(self) -> Vec<u8> {
        self.parts
    }
}
fn read_varint(input: &[u8], pos: &mut usize) -> Result<u64> {
    let mut value = 0;
    for shift in 0..10 {
        let b = *input.get(*pos).ok_or(Error::Protocol)?;
        *pos += 1;
        if shift == 9 && b > 1 {
            return Err(Error::Protocol);
        }
        value |= u64::from(b & 0x7f) << (shift * 7);
        if b & 0x80 == 0 {
            // The pinned encoder emits canonical varints. Reject alternate
            // encodings rather than allowing ambiguous record identities.
            if shift > 0 && b == 0 {
                return Err(Error::Protocol);
            }
            return Ok(value);
        }
    }
    Err(Error::Protocol)
}
fn take<'a>(input: &'a [u8], pos: &mut usize, len: usize) -> Result<&'a [u8]> {
    let end = pos.checked_add(len).ok_or(Error::Limit)?;
    let bytes = input.get(*pos..end).ok_or(Error::Protocol)?;
    *pos = end;
    Ok(bytes)
}
pub fn decode(input: &[u8]) -> Result<Vec<Field<'_>>> {
    if input.len() > MAX_BYTES {
        return Err(Error::Limit);
    }
    let mut pos = 0;
    let mut out = vec![];
    while pos < input.len() {
        if out.len() >= MAX_FIELDS {
            return Err(Error::Limit);
        }
        let key = read_varint(input, &mut pos)?;
        let number = u32::try_from(key >> 3).map_err(|_| Error::Protocol)?;
        if !valid_field(number) {
            return Err(Error::Protocol);
        }
        let wire = match key & 7 {
            0 => Wire::Varint(read_varint(input, &mut pos)?),
            1 => Wire::Fixed64(take(input, &mut pos, 8)?),
            2 => {
                let len =
                    usize::try_from(read_varint(input, &mut pos)?).map_err(|_| Error::Limit)?;
                Wire::Bytes(take(input, &mut pos, len)?)
            }
            5 => Wire::Fixed32(take(input, &mut pos, 4)?),
            _ => return Err(Error::Protocol),
        };
        out.push(Field { number, wire });
    }
    Ok(out)
}
pub fn unique<'a>(fields: &[Field<'a>], number: u32) -> Result<Option<Wire<'a>>> {
    let mut matches = fields.iter().filter(|f| f.number == number);
    let first = matches.next().map(|f| f.wire);
    if matches.next().is_some() {
        return Err(Error::Protocol);
    }
    Ok(first)
}
pub fn uint(fields: &[Field<'_>], number: u32) -> Result<Option<u64>> {
    match unique(fields, number)? {
        Some(Wire::Varint(n)) => Ok(Some(n)),
        None => Ok(None),
        _ => Err(Error::Protocol),
    }
}
pub fn bytes<'a>(fields: &[Field<'a>], number: u32) -> Result<Option<&'a [u8]>> {
    match unique(fields, number)? {
        Some(Wire::Bytes(v)) => Ok(Some(v)),
        None => Ok(None),
        _ => Err(Error::Protocol),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_varint_and_utf8_vector() {
        let mut w = Writer::new();
        w.uint(1, 150)
            .unwrap()
            .string(2, "é")
            .unwrap()
            .uint(3, u64::MAX)
            .unwrap();
        let expected = [
            8, 150, 1, 18, 2, 195, 169, 24, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1,
        ];
        assert_eq!(w.finish(), expected);
        let d = decode(&expected).unwrap();
        assert_eq!(uint(&d, 1).unwrap(), Some(150));
        assert_eq!(bytes(&d, 2).unwrap(), Some("é".as_bytes()));
        assert_eq!(uint(&d, 3).unwrap(), Some(u64::MAX));
    }
    #[test]
    fn rejects_truncation_overflow_and_duplicate_critical_fields() {
        for raw in [
            &[0][..],
            &[8, 128][..],
            &[8, 128, 0][..],
            &[18, 9, 1][..],
            &[9, 1, 2][..],
            &[13, 1][..],
            &[11][..],
            &[8, 255, 255, 255, 255, 255, 255, 255, 255, 255, 2][..],
        ] {
            assert!(decode(raw).is_err(), "{raw:?}");
        }
        let d = decode(&[8, 1, 8, 2]).unwrap();
        assert!(uint(&d, 1).is_err());
    }
}
