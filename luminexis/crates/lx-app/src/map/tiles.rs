use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileAddress {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
}

/// A configured provider supplies its own tiles and required attribution.
/// A caller must obtain the user's consent before passing coordinates.
/// The OpenStreetMap project's own tile servers are excluded.
pub trait TileProvider {
    fn name(&self) -> &str;
    fn attribution(&self) -> &str;
    fn tile(&self, address: TileAddress) -> lx_library::Result<Vec<u8>>;
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct TileSettings {
    pub opted_in: bool,
}

impl TileSettings {
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(self, path: &Path) -> lx_library::Result<()> {
        let parent = path
            .parent()
            .ok_or("Map settings need a parent directory")?;
        std::fs::create_dir_all(parent)?;
        use std::io::Write;
        let mut pending = tempfile::NamedTempFile::new_in(parent)?;
        pending.write_all(&serde_json::to_vec(&self)?)?;
        pending.persist(path)?;
        Ok(())
    }
}
