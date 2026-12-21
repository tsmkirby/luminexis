// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 basicio.cpp and basicio.hpp.
// Copyright (C) 2004-2022 Exiv2 authors.

use std::borrow::Cow;
use std::fs;
use std::io::{self, SeekFrom};
use std::path::{Path, PathBuf};

mod stdio;
use stdio::Stream;
#[cfg(windows)]
mod file_map;
#[cfg(windows)]
pub use file_map::FileMap;

#[derive(Debug, Clone, Copy)]
#[repr(i32)]
pub enum Position {
    Beginning = 0,
    Current = 1,
    End = 2,
}

pub trait BasicIo {
    fn open(&mut self) -> io::Result<()>;
    fn close(&mut self) -> io::Result<()>;
    fn is_open(&self) -> bool;
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize>;
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize>;
    fn seek_offset(&mut self, offset: i64, position: Position) -> io::Result<()>;
    fn tell(&mut self) -> io::Result<u64>;
    fn size(&self) -> io::Result<u64>;
    fn eof(&self) -> bool;
    fn error(&self) -> bool;
    fn path(&self) -> &Path;

    fn seek(&mut self, position: SeekFrom) -> io::Result<()> {
        let (offset, base) = match position {
            SeekFrom::Start(offset) => (
                i64::try_from(offset).map_err(|_| io::ErrorKind::InvalidInput)?,
                Position::Beginning,
            ),
            SeekFrom::Current(offset) => (offset, Position::Current),
            SeekFrom::End(offset) => (offset, Position::End),
        };
        self.seek_offset(offset, base)
    }

    fn read_buffer(&mut self, count: usize) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(count).map_err(io::Error::other)?;
        bytes.resize(count, 0);
        let count = self.read(&mut bytes)?;
        bytes.truncate(count);
        Ok(bytes)
    }

    fn read_exact(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        if self.read(bytes)? != bytes.len() || self.error() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }

    fn get_byte(&mut self) -> io::Result<Option<u8>> {
        let mut byte = [0];
        Ok((self.read(&mut byte)? == 1).then_some(byte[0]))
    }

    fn put_byte(&mut self, byte: u8) -> io::Result<()> {
        if self.write(&[byte])? != 1 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }

    fn write_from(&mut self, source: &mut dyn BasicIo) -> io::Result<u64> {
        let mut total = 0;
        if source.is_open() {
            let mut buffer = [0; 4096];
            loop {
                let read = source.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                let written = self.write(&buffer[..read])?;
                total += written as u64;
                if read != written {
                    source.seek(SeekFrom::Current(written as i64 - read as i64))?;
                    break;
                }
            }
        }
        Ok(total)
    }

    fn populate_fake_data(&mut self) {}
}

/// Close an open stream when leaving a metadata operation.
pub struct IoCloser<'a, T: BasicIo + ?Sized> {
    stream: &'a mut T,
}

impl<'a, T: BasicIo + ?Sized> IoCloser<'a, T> {
    pub fn new(stream: &'a mut T) -> Self {
        Self { stream }
    }

    pub fn stream(&mut self) -> &mut T {
        self.stream
    }

    pub fn close(&mut self) -> io::Result<()> {
        if self.stream.is_open() {
            self.stream.close()?;
        }
        Ok(())
    }
}

impl<T: BasicIo + ?Sized> Drop for IoCloser<'_, T> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[derive(Debug, Default)]
pub struct MemIo<'a> {
    bytes: Cow<'a, [u8]>,
    position: usize,
    eof: bool,
}

impl<'a> MemIo<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_slice(bytes: &'a [u8]) -> Self {
        Self {
            bytes: Cow::Borrowed(bytes),
            ..Self::new()
        }
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        self.bytes.to_mut()
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.bytes.into_owned()
    }

    pub fn transfer_mem(&mut self, source: &mut Self) {
        self.bytes = std::mem::take(&mut source.bytes);
        self.position = 0;
        source.position = 0;
    }

    pub fn transfer_from(&mut self, source: &mut dyn BasicIo) -> io::Result<()> {
        source.open()?;
        self.position = 0;
        let copied = self.write_from(source);
        let closed = source.close();
        copied.and(closed)
    }
}

impl BasicIo for MemIo<'_> {
    fn open(&mut self) -> io::Result<()> {
        self.position = 0;
        self.eof = false;
        Ok(())
    }

    fn close(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn is_open(&self) -> bool {
        true
    }

    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let available = &self.bytes[self.position..];
        let count = available.len().min(bytes.len());
        bytes[..count].copy_from_slice(&available[..count]);
        self.position += count;
        self.eof |= count < bytes.len();
        Ok(count)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let end = self
            .position
            .checked_add(bytes.len())
            .ok_or(io::ErrorKind::InvalidInput)?;
        if let Cow::Borrowed(source) = self.bytes {
            let mut owned = Vec::new();
            owned
                .try_reserve_exact(source.len().max(end))
                .map_err(io::Error::other)?;
            owned.extend_from_slice(source);
            self.bytes = Cow::Owned(owned);
        }
        let owned = self.bytes.to_mut();
        if end > owned.len() {
            owned
                .try_reserve(end - owned.len())
                .map_err(io::Error::other)?;
            owned.resize(end, 0);
        }
        owned[self.position..end].copy_from_slice(bytes);
        self.position = end;
        Ok(bytes.len())
    }

    fn seek_offset(&mut self, offset: i64, position: Position) -> io::Result<()> {
        let end = self.bytes.len() as i128;
        let base = match position {
            Position::Beginning => 0,
            Position::Current => self.position as i128,
            Position::End => end,
        };
        let next = base + i128::from(offset);
        if next < 0 || next > end {
            self.eof |= next > end;
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.position = next as usize;
        self.eof = false;
        Ok(())
    }

    fn tell(&mut self) -> io::Result<u64> {
        Ok(self.position as u64)
    }

    fn size(&self) -> io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }

    fn eof(&self) -> bool {
        self.eof
    }

    fn error(&self) -> bool {
        false
    }

    fn path(&self) -> &Path {
        Path::new("MemIo")
    }
}

#[derive(Debug, Clone, Copy)]
pub enum FileMode {
    Read,
    ReadWrite,
    Write,
    WriteRead,
    Append,
    AppendRead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operation {
    Read,
    Write,
    Seek,
}

#[derive(Debug)]
pub struct FileIo {
    path: PathBuf,
    file: Option<Stream>,
    mode: FileMode,
    operation: Operation,
}

impl FileIo {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            file: None,
            mode: FileMode::Read,
            operation: Operation::Seek,
        }
    }

    pub fn set_path(&mut self, path: impl Into<PathBuf>) -> io::Result<()> {
        self.close()?;
        self.path = path.into();
        Ok(())
    }

    pub fn open_mode(&mut self, mode: FileMode) -> io::Result<()> {
        self.close()?;
        self.mode = mode;
        self.operation = Operation::Seek;
        let mode = match mode {
            FileMode::Read => "rb",
            FileMode::ReadWrite => "r+b",
            FileMode::Write => "wb",
            FileMode::WriteRead => "w+b",
            FileMode::Append => "ab",
            FileMode::AppendRead => "a+b",
        };
        self.file = Some(Stream::open(&self.path, mode)?);
        Ok(())
    }

    fn file(&mut self) -> io::Result<&mut Stream> {
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("file is closed"))
    }

    fn switch_mode(&mut self, operation: Operation) -> io::Result<()> {
        let previous = self.operation;
        if previous == operation {
            return Ok(());
        }
        self.operation = operation;
        let reopen = match operation {
            Operation::Write => matches!(self.mode, FileMode::Read),
            Operation::Read => matches!(self.mode, FileMode::Write | FileMode::Append),
            Operation::Seek => false,
        };
        if reopen {
            let offset = self.tell()?;
            self.open_mode(FileMode::ReadWrite)?;
            self.seek(SeekFrom::Start(offset))?;
        } else if previous != Operation::Seek {
            // Exiv2 synchronizes the CRT stream with fseek(0, SEEK_CUR),
            // which also clears its EOF flag.
            let _ = self.file()?.seek(0, Position::Current);
        }
        Ok(())
    }

    pub fn transfer_from(&mut self, source: &mut dyn BasicIo) -> io::Result<()> {
        let previous_mode = self.is_open().then_some(self.mode);
        source.open()?;
        let copied = self
            .open_mode(FileMode::WriteRead)
            .and_then(|()| self.write_from(source));
        let source_error = source.error();
        let target_error = self.error();
        let closed = source.close();
        let restored = self.restore_mode(previous_mode);
        copied.and(closed).and(restored)?;
        if source_error || target_error {
            return Err(io::Error::other("file transfer failed"));
        }
        Ok(())
    }

    /// Replace this file with another file and consume the source path on success.
    pub fn transfer_file(&mut self, source: &mut FileIo) -> io::Result<()> {
        if self.path == source.path
            || fs::canonicalize(&source.path).is_ok_and(|source| {
                fs::canonicalize(&self.path).is_ok_and(|destination| destination == source)
            })
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let previous_mode = self.is_open().then_some(self.mode);
        source.close()?;
        self.open_mode(FileMode::AppendRead)?;
        self.close()?;
        let permissions = fs::metadata(&self.path)?.permissions();
        let replaced = fs::rename(&source.path, &self.path)
            .and_then(|()| fs::set_permissions(&self.path, permissions));
        let restored = self.restore_mode(previous_mode);
        replaced.and(restored)
    }

    fn restore_mode(&mut self, previous_mode: Option<FileMode>) -> io::Result<()> {
        match previous_mode {
            Some(mode) => self.open_mode(mode),
            None => self.close(),
        }
    }

    /// Map the open stream's current contents. Dropping the view unmaps it.
    ///
    /// # Safety
    /// The caller must prevent concurrent changes to the mapped file's length
    /// and contents while the view is alive. With a writable view, the caller
    /// must also prevent any other mapping from accessing these bytes.
    #[cfg(windows)]
    pub unsafe fn map(&mut self, writable: bool) -> io::Result<FileMap<'_>> {
        let length = usize::try_from(self.size()?).map_err(|_| io::ErrorKind::InvalidInput)?;
        if writable {
            self.switch_mode(Operation::Write)?;
        }
        FileMap::new(self, length, writable)
    }
}

impl BasicIo for FileIo {
    fn open(&mut self) -> io::Result<()> {
        self.open_mode(FileMode::Read)
    }

    fn close(&mut self) -> io::Result<()> {
        self.file.take().map_or(Ok(()), Stream::close)
    }

    fn is_open(&self) -> bool {
        self.file.is_some()
    }

    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.switch_mode(Operation::Read)?;
        Ok(self.file()?.read(bytes))
    }

    fn read_buffer(&mut self, count: usize) -> io::Result<Vec<u8>> {
        if count as u64 > self.size()? {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(count).map_err(io::Error::other)?;
        bytes.resize(count, 0);
        let read = self.read(&mut bytes)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        bytes.truncate(read);
        Ok(bytes)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.switch_mode(Operation::Write)?;
        Ok(self.file()?.write(bytes))
    }

    fn get_byte(&mut self) -> io::Result<Option<u8>> {
        self.switch_mode(Operation::Read)?;
        Ok(self.file()?.get_byte())
    }

    fn put_byte(&mut self, byte: u8) -> io::Result<()> {
        self.switch_mode(Operation::Write)?;
        self.file()?.put_byte(byte)
    }

    fn seek_offset(&mut self, offset: i64, position: Position) -> io::Result<()> {
        self.switch_mode(Operation::Seek)?;
        self.file()?.seek(offset, position)
    }

    fn tell(&mut self) -> io::Result<u64> {
        self.file()?.tell()
    }

    fn size(&self) -> io::Result<u64> {
        if let Some(file) = self
            .file
            .as_ref()
            .filter(|_| !matches!(self.mode, FileMode::Read))
        {
            file.flush();
        }
        fs::metadata(&self.path).map(|metadata| metadata.len())
    }

    fn eof(&self) -> bool {
        self.file.as_ref().is_some_and(Stream::eof)
    }

    fn error(&self) -> bool {
        self.file.as_ref().is_some_and(Stream::error)
    }

    fn path(&self) -> &Path {
        &self.path
    }
}
