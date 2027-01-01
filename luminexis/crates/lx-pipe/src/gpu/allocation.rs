//! Native wgpu scopes are thread local. A failed allocation must leave the
//! graph before any binding, including mapped-at-creation uploads.
use std::cell::Cell;
use wgpu::{Buffer, BufferDescriptor, Device, ErrorFilter, util::BufferInitDescriptor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Memory,
    Other,
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static ERROR: Cell<Option<Failure>> = const { Cell::new(None) };
    static INJECT: Cell<usize> = const { Cell::new(0) };
}

/// Fail the nth actual allocation on this thread, excluding pool hits.
#[doc(hidden)]
pub fn inject_oom(n: usize) {
    INJECT.set(n);
}

pub fn active() -> bool {
    ACTIVE.get()
}

pub fn report(error: &wgpu::Error) {
    if ACTIVE.get() && ERROR.get().is_none() {
        ERROR.set(Some(match error {
            wgpu::Error::OutOfMemory { .. } => Failure::Memory,
            _ => Failure::Other,
        }));
    }
}

/// An error callback may also arrive without unwinding. Discard that result.
pub fn attempt<T>(work: impl FnOnce() -> T) -> std::thread::Result<Result<T, Failure>> {
    let previous = ACTIVE.replace(true);
    let outer = ERROR.take();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    ACTIVE.set(previous);
    match ERROR.replace(outer) {
        Some(error) => Ok(Err(error)),
        None => result.map(Ok),
    }
}

pub(super) fn stop(reason: Failure, label: Option<&str>) -> ! {
    eprintln!("GPU buffer {label:?} failed: {reason:?}");
    ERROR.set(Some(reason));
    std::panic::resume_unwind(Box::new(reason))
}

pub trait CheckedBuffer {
    fn checked_buffer(&self, desc: &BufferDescriptor<'_>) -> Buffer;
    fn checked_buffer_init(&self, desc: &BufferInitDescriptor<'_>) -> Buffer;
}

impl CheckedBuffer for Device {
    fn checked_buffer(&self, desc: &BufferDescriptor<'_>) -> Buffer {
        if !ACTIVE.get() {
            return self.create_buffer(desc);
        }
        if INJECT.get() != 0 {
            INJECT.set(INJECT.get() - 1);
            if INJECT.get() == 0 {
                stop(Failure::Memory, desc.label);
            }
        }
        let oom = self.push_error_scope(ErrorFilter::OutOfMemory);
        let internal = self.push_error_scope(ErrorFilter::Internal);
        let invalid = self.push_error_scope(ErrorFilter::Validation);
        let buffer = self.create_buffer(desc);
        // Native pop returns the synchronous create result, no queue wait.
        let error = pollster::block_on(invalid.pop()).or(pollster::block_on(internal.pop()));
        if pollster::block_on(oom.pop()).is_some() {
            stop(Failure::Memory, desc.label);
        }
        if let Some(error) = error {
            eprintln!("{error}");
            stop(Failure::Other, desc.label);
        }
        if let Some(reason) = ERROR.get() {
            stop(reason, desc.label);
        }
        buffer
    }

    fn checked_buffer_init(&self, desc: &BufferInitDescriptor<'_>) -> Buffer {
        if !ACTIVE.get() {
            return wgpu::util::DeviceExt::create_buffer_init(self, desc);
        }
        let len = desc.contents.len();
        let buffer = self.checked_buffer(&BufferDescriptor {
            label: desc.label,
            size: (len as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: desc.usage,
            mapped_at_creation: len != 0,
        });
        if len != 0 {
            buffer
                .get_mapped_range_mut(..)
                .unwrap_or_else(|error| {
                    eprintln!("GPU upload mapping failed: {error}");
                    stop(ERROR.get().unwrap_or(Failure::Other), desc.label)
                })
                .slice(..len)
                .copy_from_slice(desc.contents);
            buffer.unmap();
        }
        buffer
    }
}

pub(super) fn poll_failed() {
    if ACTIVE.get() && ERROR.get().is_none() {
        ERROR.set(Some(Failure::Other));
    }
}
