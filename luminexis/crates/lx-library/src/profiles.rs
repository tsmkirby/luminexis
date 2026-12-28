//! Catalogue references for imported camera, lens, and look files.

use super::*;
use lx_profiles::{
    Discovered, ProfileKind, ProfileStatus, ProfileStore, ScanReport, hex_hash, scan_paths,
    scan_roots,
};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct ImportedProfile {
    pub id: i64,
    pub kind: ProfileKind,
    pub hash: [u8; 32],
    pub uuid: Option<String>,
    pub display_name: String,
    pub group: String,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub store_name: String,
    pub status: ProfileStatus,
    pub reason: String,
    pub revision: i64,
}

#[derive(Clone, Debug, Default)]
pub struct ProfileImportReport {
    pub imported: usize,
    pub duplicates: usize,
    pub ready: usize,
    pub missing: usize,
    pub unsupported: usize,
    pub invalid: usize,
    pub entries: Vec<ImportedProfile>,
}

impl Catalogue {
    pub fn profile_store_dir(&self) -> PathBuf {
        self.store.join("profiles")
    }

    pub fn profile_store(&self) -> Result<ProfileStore> {
        Ok(ProfileStore::open(self.profile_store_dir())?)
    }

    pub fn scan_installed_profiles(&self) -> ScanReport {
        scan_roots(&lx_profiles::installed_roots())
    }

    pub fn scan_profile_paths(&self, paths: &[PathBuf]) -> ScanReport {
        scan_paths(paths)
    }

    pub fn import_discovered_profiles(&mut self, report: &ScanReport) -> Result<ProfileImportReport> {
        self.import_discovered_profiles_until(report, || false)
    }

    pub fn import_discovered_profiles_until(&mut self, report: &ScanReport, cancelled: impl Fn() -> bool) -> Result<ProfileImportReport> {
        self.require_writable()?;
        let store = self.profile_store()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_micros() as i64)
            .unwrap_or(0);
        let tx = self.db.transaction()?;
        let mut out = ProfileImportReport::default();
        for entry in &report.entries {
            if cancelled() { break; }
            match entry.status {
                ProfileStatus::Ready => out.ready += 1,
                ProfileStatus::Missing => out.missing += 1,
                ProfileStatus::Unsupported => out.unsupported += 1,
                ProfileStatus::Invalid => out.invalid += 1,
            }
            if entry.hash == [0; 32] {
                continue;
            }
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM imported_profiles WHERE content_hash=?",
                    [entry.hash.as_slice()],
                    |r| r.get(0),
                )
                .optional()?;
            if existing.is_some() {
                out.duplicates += 1;
                continue;
            }
            let kind = entry.kind.unwrap_or(ProfileKind::LookXmp);
            if matches!(
                entry.status,
                ProfileStatus::Ready | ProfileStatus::Missing | ProfileStatus::Unsupported
            ) && entry.kind.is_some()
            {
                store.put(kind, &entry.bytes)?;
            }
            let revision = next_revision(&tx, entry)?;
            let store_name = format!("{}.{}", hex_hash(&entry.hash), kind.as_str());
            tx.execute(
                "INSERT INTO imported_profiles(kind,content_hash,uuid,display_name,group_name,camera,lens,store_name,status,reason,revision,imported_us)
                 VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    kind.as_str(),
                    entry.hash.as_slice(),
                    entry.uuid,
                    entry.display_name,
                    entry.group,
                    entry.camera,
                    entry.lens,
                    store_name,
                    entry.status.as_str(),
                    entry.reason,
                    revision,
                    now
                ],
            )?;
            out.imported += 1;
        }
        tx.commit()?;
        out.entries = self.list_imported_profiles()?;
        Ok(out)
    }

    pub fn list_imported_profiles(&self) -> Result<Vec<ImportedProfile>> {
        let mut stmt = self.db.prepare(
            "SELECT id,kind,content_hash,uuid,display_name,group_name,camera,lens,store_name,status,reason,revision
             FROM imported_profiles ORDER BY kind, display_name, revision",
        )?;
        let rows = stmt.query_map([], |r| {
            let hash: Vec<u8> = r.get(2)?;
            let hash: [u8; 32] = hash.try_into().map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok(ImportedProfile {
                id: r.get(0)?,
                kind: ProfileKind::from_str(&r.get::<_, String>(1)?).unwrap_or(ProfileKind::LookXmp),
                hash,
                uuid: r.get(3)?,
                display_name: r.get(4)?,
                group: r.get(5)?,
                camera: r.get(6)?,
                lens: r.get(7)?,
                store_name: r.get(8)?,
                status: ProfileStatus::from_str(&r.get::<_, String>(9)?)
                    .unwrap_or(ProfileStatus::Invalid),
                reason: r.get(10)?,
                revision: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn imported_profile_bytes(&self, hash: &[u8; 32], kind: ProfileKind) -> Result<Vec<u8>> {
        Ok(self.profile_store()?.read(hash, kind)?)
    }

    /// Ready camera profiles whose camera identity matches this body.
    ///
    /// A profile is listed when its `UniqueCameraModel` matches the file's make and model, which is
    /// the same comparison the renderer uses, so the picker never offers a profile that would be
    /// silently ignored. An entry with no camera identity (a user DCP that names only a model) is
    /// listed too, because the renderer's own match is the final authority.
    pub fn imported_profiles_for_camera(&self, camera: (String, String)) -> Vec<ImportedProfile> {
        let (make, model) = camera;
        let mut out: Vec<_> = self
            .list_imported_profiles()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| {
                item.kind == ProfileKind::CameraDcp && item.status == ProfileStatus::Ready
            })
            .filter(|item| match &item.camera {
                Some(named) if !named.trim().is_empty() => {
                    lx_profiles::camera_matches(&make, &model, named)
                }
                _ => true,
            })
            .collect();
        out.sort_by(|a, b| a.display_name.cmp(&b.display_name).then(a.revision.cmp(&b.revision)));
        out
    }

    /// The newest camera profile of this name for this body. A look names the
    /// profile it is made for this way.
    pub fn camera_profile_named(&self, camera: (String, String), name: &str) -> Option<[u8; 32]> {
        named(&self.imported_profiles_for_camera(camera), name)
    }

    /// The same camera profiles for another body, by name. `None` where that
    /// body has no profile of the name.
    pub fn camera_profiles_for_body(
        &self, camera: (String, String), profiles: &[[u8; 32]],
    ) -> Vec<Option<[u8; 32]>> {
        let all = self.list_imported_profiles().unwrap_or_default();
        let fitting = self.imported_profiles_for_camera(camera);
        profiles.iter().map(|hash| {
            if fitting.iter().any(|p| p.hash == *hash) {
                return Some(*hash);
            }
            let known = all.iter().find(|p| p.hash == *hash)?;
            named(&fitting, &known.display_name)
        }).collect()
    }

    /// Ready lens profiles whose lens identity matches this EXIF lens name.
    pub fn imported_profiles_for_lens(&self, lens: String) -> Vec<ImportedProfile> {
        let mut out: Vec<_> = self
            .list_imported_profiles()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| {
                item.kind == ProfileKind::LensLcp && item.status == ProfileStatus::Ready
            })
            .filter(|item| match &item.lens {
                Some(named) if !named.trim().is_empty() && !lens.trim().is_empty() => {
                    lens_names_match(named, &lens)
                }
                // A profile whose identity the parser could not read is still offered, because
                // the photographer may know it applies.
                _ => lens.trim().is_empty(),
            })
            .collect();
        out.sort_by(|a, b| a.display_name.cmp(&b.display_name).then(a.revision.cmp(&b.revision)));
        out
    }

    /// Ready looks, XMP or `.cube`, in one list.
    pub fn imported_looks(&self) -> Vec<ImportedProfile> {
        let mut out: Vec<_> = self
            .list_imported_profiles()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| {
                matches!(item.kind, ProfileKind::LookXmp | ProfileKind::Cube)
                    && item.status == ProfileStatus::Ready
            })
            .collect();
        out.sort_by(|a, b| {
            a.group
                .cmp(&b.group)
                .then(a.display_name.cmp(&b.display_name))
                .then(a.revision.cmp(&b.revision))
        });
        out
    }
}

/// Lens names may include extra qualifiers.
fn lens_names_match(left: &str, right: &str) -> bool {
    let norm = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect()
    };
    let a = norm(left);
    let b = norm(right);
    !a.is_empty() && !b.is_empty() && (a == b || a.contains(&b) || b.contains(&a))
}

fn next_revision(tx: &rusqlite::Transaction<'_>, entry: &Discovered) -> Result<i64> {
    if let Some(uuid) = &entry.uuid {
        let current: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision),0) FROM imported_profiles WHERE uuid=?",
            [uuid],
            |r| r.get(0),
        )?;
        return Ok(current + 1);
    }
    if let Some(kind) = entry.kind {
        let current: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision),0) FROM imported_profiles WHERE kind=? AND display_name=? AND IFNULL(camera,'')=IFNULL(?, '')",
            params![kind.as_str(), entry.display_name, entry.camera],
            |r| r.get(0),
        )?;
        return Ok(current + 1);
    }
    Ok(1)
}

fn named(profiles: &[ImportedProfile], name: &str) -> Option<[u8; 32]> {
    profiles.iter().filter(|p| p.display_name.eq_ignore_ascii_case(name))
        .max_by_key(|p| (p.revision, p.id)).map(|p| p.hash)
}
