// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed io/Buffer.h, ByteStream.h, Endianness.h and FileReader.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017 Axel Waggershauser and Roman Lebedev

use std::io::Read;
use std::path::Path;

use crate::{Error, ErrorKind, Result};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Endianness {
    #[default]
    Little,
    Big,
    Unknown,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Buffer<'a>(&'a [u8]);

impl<'a> Buffer<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        u32::try_from(data.len()).map_err(|_| Error::io("Buffer is too large"))?;
        Ok(Self(data))
    }

    pub fn bytes(self) -> &'a [u8] {
        self.0
    }

    pub fn len(self) -> u32 {
        self.0.len() as u32
    }

    pub fn is_empty(self) -> bool {
        self.0.is_empty()
    }

    pub fn is_valid(self, offset: u32, size: u32) -> bool {
        u64::from(offset) + u64::from(size) <= u64::from(self.len())
    }

    pub fn subview(self, offset: u32, size: u32) -> Result<Self> {
        if !self.is_valid(offset, size) {
            return Err(Error::io("Buffer overflow: image file may be truncated"));
        }
        Ok(Self(&self.0[offset as usize..(offset + size) as usize]))
    }

    pub fn tail(self, offset: u32) -> Result<Self> {
        self.subview(offset, self.len().saturating_sub(offset))
    }
}

pub trait EndianValue: Sized {
    const SIZE: u32;
    fn from_ordered_bytes(bytes: &[u8], order: Endianness) -> Result<Self>;
}

macro_rules! endian_values {
    ($($ty:ty),+) => {$(
        impl EndianValue for $ty {
            const SIZE: u32 = std::mem::size_of::<Self>() as u32;

            fn from_ordered_bytes(bytes: &[u8], order: Endianness) -> Result<Self> {
                let bytes = bytes.try_into().map_err(|_| Error::io("Wrong scalar width"))?;
                match order {
                    Endianness::Little => Ok(Self::from_le_bytes(bytes)),
                    Endianness::Big => Ok(Self::from_be_bytes(bytes)),
                    Endianness::Unknown => Err(Error::io("Unknown byte order")),
                }
            }
        }
    )+};
}

endian_values!(u8, i8, u16, i16, u32, i32, u64, i64, f32, f64);

#[derive(Debug, Default, Clone, Copy)]
pub struct DataBuffer<'a> {
    pub buffer: Buffer<'a>,
    pub order: Endianness,
}

impl<'a> DataBuffer<'a> {
    pub fn get<T: EndianValue>(self, offset: u32, index: u32) -> Result<T> {
        let offset = index
            .checked_mul(T::SIZE)
            .and_then(|index| offset.checked_add(index))
            .ok_or_else(|| Error::io("Integer overflow when calculating stream offset"))?;
        T::from_ordered_bytes(self.buffer.subview(offset, T::SIZE)?.bytes(), self.order)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ByteStream<'a> {
    data: DataBuffer<'a>,
    position: u32,
}

impl<'a> ByteStream<'a> {
    pub const fn new(buffer: Buffer<'a>, order: Endianness) -> Self {
        Self {
            data: DataBuffer { buffer, order },
            position: 0,
        }
    }

    pub fn buffer(self) -> Buffer<'a> {
        self.data.buffer
    }

    pub fn byte_order(self) -> Endianness {
        self.data.order
    }

    pub fn set_byte_order(&mut self, order: Endianness) -> Endianness {
        std::mem::replace(&mut self.data.order, order)
    }

    pub fn position(self) -> u32 {
        self.position
    }

    pub fn remaining(self) -> u32 {
        self.buffer().len() - self.position
    }

    pub fn set_position(&mut self, position: u32) -> Result<()> {
        if !self.buffer().is_valid(position, 0) {
            return Err(Error::io("Out of bounds access in ByteStream"));
        }
        self.position = position;
        Ok(())
    }

    pub fn substream(self, offset: u32, size: u32) -> Result<Self> {
        Ok(Self::new(
            self.buffer().subview(offset, size)?,
            self.byte_order(),
        ))
    }

    pub fn tail_stream(self, offset: u32) -> Result<Self> {
        Ok(Self::new(self.buffer().tail(offset)?, self.byte_order()))
    }

    pub fn peek_stream(self, size: u32) -> Result<Self> {
        self.substream(self.position, size)
    }

    pub fn get_stream(&mut self, size: u32) -> Result<Self> {
        let stream = self.peek_stream(size)?;
        self.position += size;
        Ok(stream)
    }

    pub fn peek_bytes(self, size: u32) -> Result<&'a [u8]> {
        Ok(self.peek_stream(size)?.buffer().bytes())
    }

    pub fn remaining_bytes(self) -> &'a [u8] {
        &self.buffer().bytes()[self.position as usize..]
    }

    pub fn get_bytes(&mut self, size: u32) -> Result<&'a [u8]> {
        Ok(self.get_stream(size)?.buffer().bytes())
    }

    pub fn skip(&mut self, size: u32) -> Result<()> {
        let end = self
            .position
            .checked_add(size)
            .ok_or_else(|| Error::io("Out of bounds access in ByteStream"))?;
        self.set_position(end)
    }

    pub fn peek<T: EndianValue>(self, index: u32) -> Result<T> {
        self.data.get(self.position, index)
    }

    pub fn get<T: EndianValue>(&mut self) -> Result<T> {
        let value = self.peek(0)?;
        self.position += T::SIZE;
        Ok(value)
    }

    pub fn get_vec<T: EndianValue>(&mut self, count: u32) -> Result<Vec<T>> {
        let size = count
            .checked_mul(T::SIZE)
            .ok_or_else(|| Error::io("Integer overflow when calculating stream length"))?;
        let mut stream = self.get_stream(size)?;
        (0..count).map(|_| stream.get()).collect()
    }

    pub fn has_pattern_at(self, pattern: &[u8], relative_position: u32) -> bool {
        self.remaining_bytes()
            .get(relative_position as usize..)
            .is_some_and(|tail| tail.starts_with(pattern))
    }

    pub fn skip_prefix(&mut self, prefix: &[u8]) -> bool {
        if !self.has_pattern_at(prefix, 0) {
            return false;
        }
        self.position += prefix.len() as u32;
        true
    }

    pub fn peek_c_string(self) -> Result<&'a [u8]> {
        let tail = self.remaining_bytes();
        let end = tail
            .iter()
            .position(|&byte| byte == 0)
            .ok_or_else(|| Error::io("String is not null-terminated"))?;
        Ok(&tail[..end])
    }

    pub fn get_c_string(&mut self) -> Result<&'a [u8]> {
        let value = self.peek_c_string()?;
        self.position += value.len() as u32 + 1;
        Ok(value)
    }
}

pub fn read_file(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN);
    }
    let file = options.open(path).map_err(file_error)?;
    let size = file.metadata().map_err(file_error)?.len();
    if size == 0 {
        return Err(Error::new(ErrorKind::FileIo, "File is 0 bytes."));
    }
    if size > u64::from(u32::MAX) {
        return Err(Error::new(ErrorKind::FileIo, "File is too big."));
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size as usize).map_err(file_error)?;
    file.take(size)
        .read_to_end(&mut bytes)
        .map_err(file_error)?;
    if bytes.len() as u64 != size {
        return Err(Error::new(
            ErrorKind::FileIo,
            "Could not read file, reached end-of-file",
        ));
    }
    Ok(bytes)
}

pub fn write_file(path: impl AsRef<Path>, data: Buffer<'_>, size: u32) -> Result<()> {
    let data = data.subview(0, size.min(data.len()))?;
    std::fs::write(path, data.bytes()).map_err(file_error)
}

fn file_error(error: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::FileIo, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peeks_and_substreams_do_not_advance_the_parent() {
        let buffer = Buffer::new(&[0x12, 0x34, 0x56, 0x78]).unwrap();
        let mut stream = ByteStream::new(buffer, Endianness::Big);
        assert_eq!(stream.peek::<u16>(1).unwrap(), 0x5678);
        let mut sub = stream.get_stream(2).unwrap();
        assert_eq!(sub.set_byte_order(Endianness::Little), Endianness::Big);
        assert_eq!(sub.get::<u16>().unwrap(), 0x3412);
        assert_eq!(stream.get::<u16>().unwrap(), 0x5678);
        assert_eq!(stream.position(), 4);
        assert_eq!(stream.get::<u8>().unwrap_err().kind, ErrorKind::Io);
        assert_eq!(stream.position(), 4);
        assert!(stream.peek::<u32>(u32::MAX).is_err());
    }

    #[test]
    fn strings_keep_non_utf8_bytes_and_require_termination() {
        let buffer = Buffer::new(b"tag\0\xff\0tail").unwrap();
        let mut stream = ByteStream::new(buffer, Endianness::Little);
        assert!(stream.skip_prefix(b"tag\0"));
        assert_eq!(stream.get_c_string().unwrap(), &[0xff]);
        assert!(stream.get_c_string().is_err());
        assert_eq!(stream.remaining_bytes(), b"tail");
    }
}
