//! Little-endian readers and writers for message fields.

/// The buffer given to [`crate::Message::encode`] is too small.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodeError {
    /// The bytes the message needs.
    pub needed: usize,
}

impl core::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "message needs {} bytes", self.needed)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for EncodeError {}

/// Counts or writes bytes: with no buffer it only counts, so one function both sizes and
/// encodes a message.
pub(crate) struct Writer<'a> {
    buf: Option<&'a mut [u8]>,
    pos: usize,
}

impl<'a> Writer<'a> {
    pub fn counting() -> Self {
        Self { buf: None, pos: 0 }
    }

    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf: Some(buf), pos: 0 }
    }

    pub fn len(&self) -> usize {
        self.pos
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        if let Some(buf) = self.buf.as_deref_mut() {
            buf[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
        }
        self.pos += bytes.len();
    }

    pub fn u8(&mut self, v: u8) {
        self.bytes(&[v]);
    }
    pub fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn i64(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }
    pub fn bool(&mut self, v: bool) {
        self.u8(v as u8);
    }
    /// A byte string: its length as u32, then the bytes.
    pub fn blob(&mut self, v: &[u8]) {
        self.u32(v.len() as u32);
        self.bytes(v);
    }
    pub fn str(&mut self, v: &str) {
        self.blob(v.as_bytes());
    }
}

/// Why a message could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The message ends before a field.
    Truncated,
    /// A string is not UTF-8.
    BadUtf8,
    /// A field has a value no version of the protocol defines.
    BadValue,
    /// The message kind is unknown (from a newer minor version): skip it.
    UnknownKind(u16),
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Truncated => f.write_str("message is truncated"),
            Self::BadUtf8 => f.write_str("message string is not UTF-8"),
            Self::BadValue => f.write_str("message field has an undefined value"),
            Self::UnknownKind(k) => write!(f, "unknown message kind {k:#06x}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for DecodeError {}

pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError::Truncated)?;
        let out = self.buf.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        Ok(self.bytes(N)?.try_into().unwrap())
    }

    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }
    pub fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    pub fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    pub fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    pub fn i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_le_bytes(self.array()?))
    }
    pub fn bool(&mut self) -> Result<bool, DecodeError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError::BadValue),
        }
    }
    pub fn blob(&mut self) -> Result<&'a [u8], DecodeError> {
        let len = self.u32()? as usize;
        self.bytes(len)
    }
    pub fn str(&mut self) -> Result<&'a str, DecodeError> {
        core::str::from_utf8(self.blob()?).map_err(|_| DecodeError::BadUtf8)
    }
}
