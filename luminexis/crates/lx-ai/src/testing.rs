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
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/p531-test-data")
}
