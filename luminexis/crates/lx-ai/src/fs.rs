use std::{io, path::Path};

pub fn sync_file(file: &std::fs::File, path: &Path, all: bool) -> io::Result<()> {
    let full = if all {
        file.sync_all()
    } else {
        file.sync_data()
    };
    sync_or_plain(full, path, || plain_sync(file))
}

/// What a full flush gave, with `plain` tried in its place when the
/// flush was refused as unsupported; the decision [`sync_file`] makes,
/// apart so a test can hand it any result. The first fallback in a
/// process is logged with `path`, so the volume can be found.
pub fn sync_or_plain(
    full: io::Result<()>,
    path: &Path,
    plain: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    match full {
        Err(e) if sync_is_unsupported(&e) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                log::debug!(
                    "{}: no full flush on this volume ({e}); a plain one instead",
                    path.display()
                )
            });
            plain()
        }
        other => other,
    }
}

/// The plain flush, for after the full one was refused. On Apple's
/// systems `fsync`, which on a volume that has no flush at all is
/// refused in turn and then skipped, as before; elsewhere std's flush
/// was already the plain one, and a volume that refused it has none.
pub fn plain_sync(file: &std::fs::File) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    {
        use std::os::fd::AsRawFd;
        loop {
            // SAFETY: the descriptor is `file`'s, open for the call.
            if unsafe { libc::fsync(file.as_raw_fd()) } == 0 {
                return Ok(());
            }
            let e = io::Error::last_os_error();
            // Interrupted by a signal: tried again, as std's flush is.
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return if sync_is_unsupported(&e) {
                Ok(())
            } else {
                Err(e)
            };
        }
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = file;
        Ok(())
    }
}

/// Whether a flush failed because the volume or the file cannot be
/// flushed that way, rather than because the data did not land:
/// `Unsupported`, or on unix `ENOTSUP`, `ENOTTY`, or `EINVAL`.
pub fn sync_is_unsupported(e: &io::Error) -> bool {
    let unsupported = e.kind() == io::ErrorKind::Unsupported;
    #[cfg(unix)]
    let unsupported = unsupported
        || matches!(
            e.raw_os_error(),
            Some(code) if code == libc::ENOTSUP || code == libc::ENOTTY || code == libc::EINVAL
        );
    unsupported
}

