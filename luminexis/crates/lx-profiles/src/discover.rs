//! Recursive discovery of locally installed and user-selected profile files.

use crate::dcp::parse_dcp;
use crate::lcp::parse_lcp;
use crate::look::{parse_cube, parse_look};
use crate::roots::profile_subdirs;
use crate::{MAX_FILE_BYTES, ProfileKind, ProfileStatus, hash_bytes};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct Discovered {
    pub path: PathBuf,
    pub kind: Option<ProfileKind>,
    pub status: ProfileStatus,
    pub reason: String,
    pub display_name: String,
    pub group: String,
    pub uuid: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub hash: [u8; 32],
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct ScanReport {
    pub entries: Vec<Discovered>,
}

impl ScanReport {
    pub fn ready(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.status == ProfileStatus::Ready)
            .count()
    }
}

pub fn scan_roots(roots: &[PathBuf]) -> ScanReport {
    let mut paths = Vec::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        let mut found_subdir = false;
        for name in profile_subdirs() {
            let dir = root.join(name);
            if dir.is_dir() {
                found_subdir = true;
                paths.push(dir);
            }
        }
        if !found_subdir {
            paths.push(root.clone());
        }
    }
    scan_paths(&paths)
}

pub fn scan_paths(paths: &[PathBuf]) -> ScanReport {
    let mut files = Vec::new();
    for path in paths {
        if path.is_file() {
            files.push(path.clone());
            continue;
        }
        if !path.is_dir() {
            continue;
        }
        for entry in WalkDir::new(path).follow_links(false).into_iter().flatten() {
            if entry.file_type().is_file() {
                files.push(entry.path().to_path_buf());
            }
        }
    }
    files.sort();
    files.dedup();
    let mut report = ScanReport::default();
    let mut seen_hash = HashSet::new();
    for path in files {
        if !is_profile_candidate(&path) {
            continue;
        }
        match classify_path(&path) {
            Ok(item) => {
                if !seen_hash.insert(item.hash) {
                    continue;
                }
                report.entries.push(item);
            }
            Err(error) => report.entries.push(Discovered {
                path,
                kind: None,
                status: ProfileStatus::Invalid,
                reason: error,
                display_name: String::new(),
                group: String::new(),
                uuid: None,
                camera: None,
                lens: None,
                hash: [0; 32],
                bytes: Vec::new(),
            }),
        }
    }
    resolve_dependencies(&mut report);
    report
}

pub fn classify_path(path: &Path) -> Result<Discovered, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_FILE_BYTES {
        return Err("file exceeds the size bound".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    Ok(classify_bytes(path, bytes))
}

pub fn classify_bytes(path: &Path, bytes: Vec<u8>) -> Discovered {
    let hash = hash_bytes(&bytes);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let group = group_from_path(path);
    match ext.as_str() {
        "dcp" => match parse_dcp(&bytes) {
            Ok(profile) => Discovered {
                path: path.to_path_buf(),
                kind: Some(ProfileKind::CameraDcp),
                status: ProfileStatus::Ready,
                reason: String::new(),
                display_name: profile.name,
                group,
                uuid: profile.uuid,
                camera: Some(profile.unique_camera_model),
                lens: None,
                hash,
                bytes,
            },
            Err(error) => invalid(path, Some(ProfileKind::CameraDcp), hash, bytes, error.to_string()),
        },
        "lcp" => match parse_lcp(&bytes) {
            Ok(profile) => {
                let (status, reason) = if profile.fisheye {
                    (
                        ProfileStatus::Unsupported,
                        "fisheye optical models are not in the first-build subset".into(),
                    )
                } else if !profile.raw_profile {
                    (
                        ProfileStatus::Unsupported,
                        "rendered-image lens profiles are not in the first-build subset".into(),
                    )
                } else if profile.samples.is_empty() {
                    (
                        ProfileStatus::Unsupported,
                        "lens profile has no supported rectilinear model".into(),
                    )
                } else {
                    (ProfileStatus::Ready, String::new())
                };
                Discovered {
                    path: path.to_path_buf(),
                    kind: Some(ProfileKind::LensLcp),
                    status,
                    reason,
                    display_name: profile.name,
                    group,
                    uuid: profile.uuid,
                    camera: Some(profile.unique_camera_model).filter(|s| !s.is_empty()),
                    lens: Some(profile.pretty_lens),
                    hash,
                    bytes,
                }
            }
            Err(error) => invalid(path, Some(ProfileKind::LensLcp), hash, bytes, error.to_string()),
        },
        "xmp" => match parse_look(&bytes) {
            Ok(look) => {
                let (status, reason) = if look.adaptive {
                    (
                        ProfileStatus::Unsupported,
                        "adaptive looks need tables this build does not apply".into(),
                    )
                } else if !look.unresolved_tables.is_empty() {
                    (
                        ProfileStatus::Missing,
                        format!(
                            "look names table {} but does not carry it",
                            look.unresolved_tables.join(", ")
                        ),
                    )
                } else {
                    (ProfileStatus::Ready, String::new())
                };
                Discovered {
                    path: path.to_path_buf(),
                    kind: Some(ProfileKind::LookXmp),
                    status,
                    reason,
                    display_name: look.name,
                    group: if look.group.is_empty() { group } else { look.group },
                    uuid: look.uuid,
                    camera: look.camera_profile.clone(),
                    lens: None,
                    hash,
                    bytes,
                }
            }
            Err(crate::look::LookError::NotALook) => Discovered {
                path: path.to_path_buf(),
                kind: None,
                status: ProfileStatus::Unsupported,
                reason: "XMP is not a Camera Raw look".into(),
                display_name: path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("XMP")
                    .to_string(),
                group,
                uuid: None,
                camera: None,
                lens: None,
                hash,
                bytes,
            },
            Err(error) => invalid(path, Some(ProfileKind::LookXmp), hash, bytes, error.to_string()),
        },
        "cube" => match parse_cube(&bytes) {
            Ok(cube) => Discovered {
                path: path.to_path_buf(),
                kind: Some(ProfileKind::Cube),
                status: ProfileStatus::Ready,
                reason: String::new(),
                display_name: cube.title,
                group,
                uuid: None,
                camera: None,
                lens: None,
                hash,
                bytes,
            },
            Err(error) => invalid(path, Some(ProfileKind::Cube), hash, bytes, error.to_string()),
        },
        _ => Discovered {
            path: path.to_path_buf(),
            kind: None,
            status: ProfileStatus::Unsupported,
            reason: "unrecognised profile file type".into(),
            display_name: path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string(),
            group,
            uuid: None,
            camera: None,
            lens: None,
            hash,
            bytes,
        },
    }
}

fn invalid(
    path: &Path,
    kind: Option<ProfileKind>,
    hash: [u8; 32],
    bytes: Vec<u8>,
    reason: String,
) -> Discovered {
    Discovered {
        path: path.to_path_buf(),
        kind,
        status: ProfileStatus::Invalid,
        reason,
        display_name: path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("profile")
            .to_string(),
        group: group_from_path(path),
        uuid: None,
        camera: None,
        lens: None,
        hash,
        bytes,
    }
}

fn is_profile_candidate(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "dcp" | "lcp" | "xmp" | "cube"
            )
        })
        .unwrap_or(false)
}

fn group_from_path(path: &Path) -> String {
    path.parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("Profiles")
        .to_string()
}

fn resolve_dependencies(report: &mut ScanReport) {
    let mut cameras: HashMap<String, Vec<String>> = HashMap::new();
    for entry in &report.entries {
        if entry.kind == Some(ProfileKind::CameraDcp) && entry.status == ProfileStatus::Ready {
            if let Some(camera) = &entry.camera {
                cameras
                    .entry(camera.to_ascii_lowercase())
                    .or_default()
                    .push(entry.display_name.clone());
            }
        }
    }
    let bases: Vec<(String, Option<String>)> = report
        .entries
        .iter()
        .filter(|entry| {
            entry.kind == Some(ProfileKind::CameraDcp) && entry.status == ProfileStatus::Ready
        })
        .map(|entry| (entry.display_name.clone(), entry.uuid.clone()))
        .collect();
    for entry in &mut report.entries {
        if entry.kind != Some(ProfileKind::LookXmp) || entry.status != ProfileStatus::Ready {
            continue;
        }
        if let Ok(look) = parse_look(&entry.bytes) {
            if let Some(base) = look.camera_profile {
                let found = bases.iter().any(|(name, uuid)| {
                    name.eq_ignore_ascii_case(&base)
                        || uuid
                            .as_ref()
                            .is_some_and(|uuid| uuid.eq_ignore_ascii_case(&base))
                });
                if !found
                    && !base.is_empty()
                    && !base.eq_ignore_ascii_case("Adobe Standard")
                    && !base.eq_ignore_ascii_case("Embedded")
                {
                    entry.status = ProfileStatus::Missing;
                    entry.reason = format!("look needs camera profile {base}");
                }
            }
        }
    }
    let _ = cameras;
}
