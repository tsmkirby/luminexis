//! App-owned copies of imported profile files, named by content hash.

use crate::{ProfileKind, hash_bytes, hex_hash};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct StoredProfile {
    pub hash: [u8; 32],
    pub path: PathBuf,
    pub kind: ProfileKind,
}

pub struct ProfileStore {
    root: PathBuf,
}

impl ProfileStore {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path_for(&self, hash: &[u8; 32], kind: ProfileKind) -> PathBuf {
        self.root
            .join(format!("{}.{}", hex_hash(hash), kind.as_str()))
    }

    pub fn contains(&self, hash: &[u8; 32], kind: ProfileKind) -> bool {
        self.path_for(hash, kind).is_file()
    }

    /// Copy bytes into the store. Existing identical files are left unchanged.
    pub fn put(&self, kind: ProfileKind, bytes: &[u8]) -> io::Result<StoredProfile> {
        let hash = match kind { ProfileKind::LookXmp | ProfileKind::Cube => crate::look_hash(bytes), _ => hash_bytes(bytes) };
        let path = self.path_for(&hash, kind);
        if !path.exists() {
            let tmp = path.with_extension("tmp");
            fs::write(&tmp, bytes)?;
            fs::rename(&tmp, &path)?;
        }
        Ok(StoredProfile { hash, path, kind })
    }

    pub fn read(&self, hash: &[u8; 32], kind: ProfileKind) -> io::Result<Vec<u8>> {
        fs::read(self.path_for(hash, kind))
    }
}
