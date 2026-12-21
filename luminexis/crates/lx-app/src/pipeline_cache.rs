//! Persistent, best-effort Vulkan pipeline cache owned by the application.
use lx_pipe::gpu::Core;
use slint::wgpu_30::wgpu;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"LX-WGPU-CACHE-1";
const LIMIT: usize = 32 * 1024 * 1024;

pub(crate) struct Cache {
    path: PathBuf,
    key: [u8; 32],
    pub gpu: wgpu::PipelineCache,
}

impl Cache {
    pub fn open(core: &Core) -> Option<Self> {
        Self::open_at(core, crate::data_dir().join("wgpu-pipeline-cache-v1"))
    }

    pub fn open_at(core: &Core, path: PathBuf) -> Option<Self> {
        if core.info.backend != wgpu::Backend::Vulkan
            || !core.device.features().contains(wgpu::Features::PIPELINE_CACHE)
        {
            return None;
        }
        Self::open_for_build(core, path, Self::build_key()?)
    }

    pub fn build_key() -> Option<[u8; 32]> {
        let mut key = blake3::Hasher::new();
        key.update(MAGIC);
        // Use the executable itself, so a new app build invalidates old blobs
        // even if Cargo's package version has not changed.
        let mut executable = File::open(std::env::current_exe().ok()?).ok()?;
        let mut chunk = [0; 65536];
        loop {
            let length = executable.read(&mut chunk).ok()?;
            if length == 0 { break; }
            key.update(&chunk[..length]);
        }
        Some(*key.finalize().as_bytes())
    }

    pub fn open_for_build(core: &Core, path: PathBuf, build_key: [u8; 32]) -> Option<Self> {
        if core.info.backend != wgpu::Backend::Vulkan
            || !core.device.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return None;
        }
        let mut key = blake3::Hasher::new();
        key.update(&build_key);
        key.update(format!("{:?}", core.info).as_bytes());
        let key = *key.finalize().as_bytes();
        let data = read(&path, &key);
        if std::env::var_os("LX_ADVICE_PROFILE").is_some()
            || std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some()
        {
            eprintln!("pipeline cache {} {}", path.display(), if data.is_some() { "hit" } else { "miss" });
        }
        // SAFETY: only bytes previously returned by this app's get_data are
        // accepted, with a matching build/adapter and a verified checksum.
        // wgpu additionally validates the backend cache header and can fall back.
        let gpu = unsafe { core.device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
            label: Some("LUMINEXIS pipeline cache"), data: data.as_deref(), fallback: true,
        }) };
        Some(Self { path, key, gpu })
    }

    pub fn save(&self) {
        let Some(data) = self.gpu.get_data() else { return };
        if data.len() > LIMIT { return; }
        let Some(parent) = self.path.parent() else { return };
        if fs::create_dir_all(parent).is_err() { return; }
        let temporary = self.path.with_extension(format!("{}.tmp", std::process::id()));
        let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(&temporary) else { return };
        let written = file.write_all(MAGIC)
            .and_then(|_| file.write_all(&self.key))
            .and_then(|_| file.write_all(blake3::hash(&data).as_bytes()))
            .and_then(|_| file.write_all(&data))
            .and_then(|_| file.sync_all());
        drop(file);
        if written.is_ok() && fs::rename(&temporary, &self.path).is_ok() { return; }
        let _ = fs::remove_file(temporary);
    }
}

fn read(path: &Path, key: &[u8; 32]) -> Option<Vec<u8>> {
    let header = MAGIC.len() + 64;
    let mut bytes = Vec::new();
    File::open(path).ok()?.take((header + LIMIT + 1) as u64).read_to_end(&mut bytes).ok()?;
    if bytes.len() <= header || bytes.len() > header + LIMIT
        || !bytes.starts_with(MAGIC) || &bytes[MAGIC.len()..MAGIC.len()+32] != key {
        return None;
    }
    let data = &bytes[header..];
    if blake3::hash(data).as_bytes() != &bytes[MAGIC.len()+32..header] { return None; }
    Some(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_corrupt_and_mismatched_cache_are_ignored() {
        let dir = crate::test_support::scratch("pipeline-cache-");
        let path = dir.path().join("cache");
        let key = [7; 32];
        assert!(read(&path, &key).is_none());
        let data = b"test fixture for the disk envelope";
        let mut bytes = MAGIC.to_vec();
        bytes.extend(key);
        bytes.extend(blake3::hash(data).as_bytes());
        bytes.extend(data);
        fs::write(&path, &bytes).unwrap();
        assert_eq!(read(&path, &key).unwrap(), data);
        assert!(read(&path, &[8; 32]).is_none());
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert!(read(&path, &key).is_none());
        fs::write(&path, b"truncated").unwrap();
        assert!(read(&path, &key).is_none());
    }
}
