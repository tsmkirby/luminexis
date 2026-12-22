//! Helpers compiled only into test binaries.
#![allow(dead_code)]

use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// A deadline for stalled work, independent of performance assertions.
pub const COMPLETION: Duration = Duration::from_secs(480);

pub fn scratch(prefix: &str) -> tempfile::TempDir {
    let root = std::env::var_os("LX_TEST_SCRATCH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("CARGO_TARGET_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| {
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .ancestors()
                        .nth(2)
                        .expect("crate lives two levels below the workspace")
                        .join("target")
                })
                .join("test-tmp")
        });
    // Recycle Bin APIs reject paths with `..` components. Normalize the
    // overrides without introducing canonicalize's verbatim prefix.
    #[cfg(windows)]
    let root = std::path::absolute(root).expect("resolve test scratch root");
    std::fs::create_dir_all(&root).expect("create test scratch root");
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(root)
        .expect("create test scratch")
}

/// Slint, darktable, and environment variables are process-wide. Re-enter the
/// exact test in a new process so each case owns all three.
pub fn run_isolated() -> bool {
    run_isolated_with(|_| {})
}

pub fn run_isolated_with(configure: impl FnOnce(&mut Command)) -> bool {
    let thread = std::thread::current();
    let test = thread.name().expect("libtest supplies a test name");
    if std::env::var("LX_ISOLATED_TEST_CASE").as_deref() == Ok(test) {
        return false;
    }
    let temp = scratch("case-");
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", test, "--include-ignored", "--nocapture"])
        .env("LX_ISOLATED_TEST_CASE", test)
        .env("LX_DATA", temp.path())
        .env("LX_LIBRARY_STORE", temp.path().join("library"));
    configure(&mut command);
    let output = command.output().expect("start isolated test");
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success()
        || !stdout
            .lines()
            .any(|line| line.starts_with("test result: ok. 1 passed;"))
    {
        panic!(
            "{test} in {} exited {}\n{stdout}",
            temp.keep().display(),
            output.status
        );
    }
    print!("{stdout}");
    true
}

/// Retry only Windows sharing and lock violations. Other I/O and encoder
/// failures are returned immediately.
pub fn retry_sharing<T, E>(
    mut operation: impl FnMut() -> Result<T, E>,
    is_sharing: impl Fn(&E) -> bool,
) -> Result<T, E> {
    for delay in [10, 20, 40, 80, 160, 320] {
        match operation() {
            Err(error) if is_sharing(&error) => std::thread::sleep(Duration::from_millis(delay)),
            result => return result,
        }
    }
    operation()
}

pub fn sharing_violation(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))
}

pub fn io_retry<T>(operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    retry_sharing(operation, sharing_violation)
}

/// Keeps the stress runner's CPU and GPU jobs out of a timed sample window.
/// A normal Cargo run has no stress runner and measures with the current load.
pub struct Measurement {
    request: Option<std::path::PathBuf>,
}

impl Measurement {
    pub fn begin(name: &str) -> Self {
        let Some(dir) = std::env::var_os("LX_TEST_LOAD_CONTROL") else {
            return Self { request: None };
        };
        let dir = std::path::PathBuf::from(dir);
        let token = format!("{name}-{}", std::process::id());
        let request = dir.join(format!("{token}.request"));
        io_retry(|| std::fs::write(&request, name)).expect("request a quiet measurement window");
        let guard = Self {
            request: Some(request),
        };
        let ready = dir.join(format!("{token}.ready"));
        let start = std::time::Instant::now();
        while !ready.is_file() {
            assert!(
                start.elapsed() < COMPLETION,
                "{name}: machine did not become idle for the speed gate"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        guard
    }
}

impl Drop for Measurement {
    fn drop(&mut self) {
        if let Some(request) = &self.request {
            let _ = io_retry(|| std::fs::remove_file(request));
        }
    }
}
