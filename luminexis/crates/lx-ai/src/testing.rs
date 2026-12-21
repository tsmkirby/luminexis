use std::{io, path::Path, thread, time};

pub fn remove_dir_retry(dir: &Path) {
    let start = time::Instant::now();
    loop {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => return,
            Err(e) if e.kind() == io::ErrorKind::NotFound || thread::panicking() => return,
            Err(_) if start.elapsed() < time::Duration::from_secs(20) => {
                thread::sleep(time::Duration::from_millis(50));
            }
            Err(e) => panic!("{} could not be removed: {e}", dir.display()),
        }
    }
}

pub fn temp_dir() -> std::path::PathBuf {
    target_dir().join("p531-test-data")
}

pub fn target_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .filter(|dir| !dir.is_empty())
        .and_then(|dir| std::path::absolute(dir).ok())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"))
}
