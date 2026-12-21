// SPDX-License-Identifier: GPL-2.0-or-later
// Derived from Exiv2 0.28.9 FileIo::mmap and FileIo::munmap.
// Copyright (C) 2004-2022 Exiv2 authors.

use super::{FileIo, Operation};
use std::ffi::c_void;
use std::io;
use std::ptr::{self, NonNull};
use std::slice;

const PAGE_READONLY: u32 = 0x02;
const PAGE_READWRITE: u32 = 0x04;
const FILE_MAP_WRITE: u32 = 0x02;
const FILE_MAP_READ: u32 = 0x04;
type Handle = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn CreateFileMappingW(
        file: Handle,
        attributes: *const c_void,
        protection: u32,
        maximum_high: u32,
        maximum_low: u32,
        name: *const u16,
    ) -> Handle;
    fn MapViewOfFile(
        mapping: Handle,
        access: u32,
        offset_high: u32,
        offset_low: u32,
        length: usize,
    ) -> *mut c_void;
    fn UnmapViewOfFile(view: *const c_void) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

pub struct FileMap<'a> {
    file: &'a mut FileIo,
    view: NonNull<u8>,
    length: usize,
    writable: bool,
}

impl<'a> FileMap<'a> {
    pub(super) fn new(file: &'a mut FileIo, length: usize, writable: bool) -> io::Result<Self> {
        if length == 0 || length > isize::MAX as usize {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let handle = file.file()?.os_handle()?;
        let (protection, access) = if writable {
            (PAGE_READWRITE, FILE_MAP_WRITE)
        } else {
            (PAGE_READONLY, FILE_MAP_READ)
        };
        let maximum = length as u64;
        // The stream borrow holds its handle open. There are no optional attributes or name.
        let mapping = unsafe {
            CreateFileMappingW(
                handle,
                ptr::null(),
                protection,
                (maximum >> 32) as u32,
                maximum as u32,
                ptr::null(),
            )
        };
        if mapping.is_null() {
            return Err(io::Error::last_os_error());
        }
        let view = unsafe { MapViewOfFile(mapping, access, 0, 0, length) };
        let result = NonNull::new(view.cast()).ok_or_else(io::Error::last_os_error);
        // The view has its own reference to the mapping and remains usable after close.
        unsafe { CloseHandle(mapping) };
        Ok(Self {
            file,
            view: result?,
            length,
            writable,
        })
    }

    pub fn as_slice(&self) -> &[u8] {
        // Creation maps the complete range, and FileIo::map requires exclusion of external writes.
        unsafe { slice::from_raw_parts(self.view.as_ptr(), self.length) }
    }

    pub fn as_mut_slice(&mut self) -> Option<&mut [u8]> {
        if !self.writable {
            return None;
        }
        // The caller of map excludes outside access and this borrow excludes other view borrows.
        Some(unsafe { slice::from_raw_parts_mut(self.view.as_ptr(), self.length) })
    }
}

impl Drop for FileMap<'_> {
    fn drop(&mut self) {
        // This is the exact address returned by MapViewOfFile and is unmapped once.
        unsafe { UnmapViewOfFile(self.view.as_ptr().cast()) };
        if self.writable {
            let _ = self.file.switch_mode(Operation::Read);
        }
    }
}
