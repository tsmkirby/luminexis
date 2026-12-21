// SPDX-License-Identifier: GPL-2.0-or-later

//! An owned C stream. FileIo relies on the runtime's buffering and EOF state.

use super::Position;
use std::ffi::{c_int, c_void};
use std::io;
use std::path::Path;
use std::ptr::NonNull;

type File = c_void;

#[cfg_attr(windows, link(name = "ucrt"))]
extern "C" {
    #[cfg(windows)]
    fn _wfopen(path: *const u16, mode: *const u16) -> *mut File;
    #[cfg(unix)]
    fn fopen(path: *const std::ffi::c_char, mode: *const std::ffi::c_char) -> *mut File;
    #[cfg(windows)]
    fn _errno() -> *const c_int;
    #[cfg(windows)]
    fn _fileno(file: *mut File) -> c_int;
    #[cfg(windows)]
    fn _get_osfhandle(fd: c_int) -> isize;

    #[cfg_attr(windows, link_name = "_fseeki64")]
    #[cfg_attr(all(unix, target_pointer_width = "32"), link_name = "fseeko64")]
    fn fseeko(file: *mut File, offset: i64, origin: c_int) -> c_int;
    #[cfg_attr(windows, link_name = "_ftelli64")]
    #[cfg_attr(all(unix, target_pointer_width = "32"), link_name = "ftello64")]
    fn ftello(file: *mut File) -> i64;

    fn fread(buffer: *mut u8, size: usize, count: usize, file: *mut File) -> usize;
    fn fwrite(buffer: *const u8, size: usize, count: usize, file: *mut File) -> usize;
    fn fgetc(file: *mut File) -> c_int;
    fn fputc(byte: c_int, file: *mut File) -> c_int;
    fn feof(file: *mut File) -> c_int;
    fn ferror(file: *mut File) -> c_int;
    fn fflush(file: *mut File) -> c_int;
    fn fclose(file: *mut File) -> c_int;
}

#[derive(Debug)]
pub(super) struct Stream(NonNull<File>);

// The handle has one owner and moving it between threads cannot race with an operation.
unsafe impl Send for Stream {}

impl Stream {
    pub(super) fn open(path: &Path, mode: &str) -> io::Result<Self> {
        #[cfg(windows)]
        let raw = {
            use std::os::windows::ffi::OsStrExt;
            let mut path: Vec<_> = path.as_os_str().encode_wide().collect();
            if path.contains(&0) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            path.push(0);
            let mode: Vec<_> = mode.encode_utf16().chain([0]).collect();
            // Both buffers are terminated and live through this call.
            unsafe { _wfopen(path.as_ptr(), mode.as_ptr()) }
        };
        #[cfg(unix)]
        let raw = {
            use std::ffi::CString;
            use std::os::unix::ffi::OsStrExt;
            let path = CString::new(path.as_os_str().as_bytes())?;
            let mode = CString::new(mode)?;
            // Both buffers are terminated and live through this call.
            unsafe { fopen(path.as_ptr(), mode.as_ptr()) }
        };
        NonNull::new(raw).map(Self).ok_or_else(stream_error)
    }

    // Each call uses the still-owned FILE pointer. The slice length bounds the
    // C operation, and the stream keeps no slice pointer after the call.
    pub(super) fn read(&mut self, bytes: &mut [u8]) -> usize {
        unsafe { fread(bytes.as_mut_ptr(), 1, bytes.len(), self.0.as_ptr()) }
    }

    pub(super) fn write(&mut self, bytes: &[u8]) -> usize {
        unsafe { fwrite(bytes.as_ptr(), 1, bytes.len(), self.0.as_ptr()) }
    }

    pub(super) fn get_byte(&mut self) -> Option<u8> {
        u8::try_from(unsafe { fgetc(self.0.as_ptr()) }).ok()
    }

    pub(super) fn put_byte(&mut self, byte: u8) -> io::Result<()> {
        if unsafe { fputc(c_int::from(byte), self.0.as_ptr()) } < 0 {
            return Err(stream_error());
        }
        Ok(())
    }

    pub(super) fn seek(&mut self, offset: i64, origin: Position) -> io::Result<()> {
        check(unsafe { fseeko(self.0.as_ptr(), offset, origin as c_int) })
    }

    pub(super) fn tell(&mut self) -> io::Result<u64> {
        u64::try_from(unsafe { ftello(self.0.as_ptr()) }).map_err(|_| stream_error())
    }

    pub(super) fn eof(&self) -> bool {
        unsafe { feof(self.0.as_ptr()) != 0 }
    }

    pub(super) fn error(&self) -> bool {
        unsafe { ferror(self.0.as_ptr()) != 0 }
    }

    pub(super) fn flush(&self) {
        unsafe { fflush(self.0.as_ptr()) };
    }

    #[cfg(windows)]
    pub(super) fn os_handle(&self) -> io::Result<*mut c_void> {
        // The returned handle remains owned by the C stream.
        let handle = unsafe { _get_osfhandle(_fileno(self.0.as_ptr())) };
        if handle == -1 {
            return Err(stream_error());
        }
        Ok(handle as *mut c_void)
    }

    pub(super) fn close(self) -> io::Result<()> {
        let file = self.0;
        std::mem::forget(self);
        check(unsafe { fclose(file.as_ptr()) })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { fclose(self.0.as_ptr()) };
    }
}

fn check(status: c_int) -> io::Result<()> {
    if status != 0 {
        return Err(stream_error());
    }
    Ok(())
}

fn stream_error() -> io::Error {
    #[cfg(windows)]
    {
        // UCRT exposes errno in the calling thread. Its values differ from Win32 errors.
        let errno = unsafe { *_errno() };
        let kind = match errno {
            2 => io::ErrorKind::NotFound,
            13 => io::ErrorKind::PermissionDenied,
            17 => io::ErrorKind::AlreadyExists,
            22 => io::ErrorKind::InvalidInput,
            _ => io::ErrorKind::Other,
        };
        io::Error::new(kind, format!("UCRT stream error (errno {errno})"))
    }
    #[cfg(unix)]
    io::Error::last_os_error()
}
