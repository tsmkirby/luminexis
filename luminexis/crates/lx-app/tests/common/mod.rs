//! Keep corpus inputs immutable during offscreen integration tests.
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub struct CopiedRaw {
    original: PathBuf,
    hash: sha2::digest::Output<Sha256>,
    _scratch: tempfile::TempDir,
    path: PathBuf,
}

impl CopiedRaw {
    pub fn new(original: impl AsRef<Path>) -> Self {
        let original = original.as_ref().to_owned();
        let hash = Sha256::digest(std::fs::read(&original).unwrap());
        let parent = lx_app::data_dir();
        std::fs::create_dir_all(&parent).unwrap();
        let scratch = tempfile::tempdir_in(parent).unwrap();
        let path = scratch.path().join(original.file_name().unwrap());
        crate::test_support::io_retry(|| std::fs::copy(&original, &path)).unwrap();
        Self {
            original,
            hash,
            _scratch: scratch,
            path,
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for CopiedRaw {
    fn drop(&mut self) {
        let after = Sha256::digest(std::fs::read(&self.original).unwrap());
        if after != self.hash {
            eprintln!("Original changed: {}", self.original.display());
            if !std::thread::panicking() {
                panic!("Original changed");
            }
        }
    }
}
