//! One resolver per open photo. Cache failures too, so a drag cannot repeat I/O or warnings.
use lx_pipe::raw_input::RawSource;
use lx_profiles::{CameraProfile, ProfileKind, ProfileStore};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub(super) struct Resolver {
    lens_requested: Option<[u8; 32]>,
    lens: Option<([u8; 32], Arc<lx_profiles::LensProfile>)>,
    requested: Option<[u8; 32]>,
    resolved: Option<([u8; 32], Arc<CameraProfile>)>,
}

impl Resolver {
    pub(super) fn attach(
        &mut self,
        source: &RawSource,
        history: &mut lx_history::History,
        hash: Option<[u8; 32]>,
        lens: Option<[u8; 32]>,
    ) {
        self.resolve(hash, |h| load(source, h));
        history.camera_profile = self.resolved.clone();
        if self.lens_requested != lens {
            self.lens_requested = lens;
            self.lens = lens.and_then(|h| match load_lens(source, h) {
                Ok(p) => Some((h, Arc::new(p))),
                Err(e) => {
                    eprintln!("[lx-app] Lens profile unavailable: {e}");
                    None
                }
            });
        }
        history.lens_profile = self.lens.clone();
    }

    fn resolve(&mut self, hash: Option<[u8; 32]>, read: impl FnOnce([u8; 32]) -> ProfileResult) {
        if hash != self.requested {
            self.requested = hash;
            self.resolved = hash.and_then(|h| match read(h) {
                Ok(p) => Some((h, Arc::new(p))),
                Err(e) => {
                    eprintln!("[lx-app] Camera profile unavailable, using default colour: {e}");
                    None
                }
            });
        }
    }
}

type ProfileResult = Result<CameraProfile, Box<dyn std::error::Error + Send + Sync>>;

fn load(source: &RawSource, hash: [u8; 32]) -> ProfileResult {
    let bytes = read_profile(hash, ProfileKind::CameraDcp)?;
    let profile = lx_profiles::parse_dcp(&bytes)?;
    let m = &source.metadata;
    if m.ldr
        || m.four_bayer
        || !lx_profiles::camera_matches(&m.make, &m.model, &profile.unique_camera_model)
    {
        return Err("incompatible camera".into());
    }
    Ok(profile)
}

type ProfileError = Box<dyn std::error::Error + Send + Sync>;

fn load_lens(source: &RawSource, hash: [u8; 32]) -> Result<lx_profiles::LensProfile, ProfileError> {
    let bytes = read_profile(hash, ProfileKind::LensLcp)?;
    let profile = lx_profiles::parse_lcp(&bytes)?;
    if !compatible_lens(&source.metadata, source.format_factor(), &profile) {
        return Err(format!("incompatible lens \"{}\", body or profile type", source.metadata.lens).into());
    }
    Ok(profile)
}

fn compatible_lens(m: &lx_history::ImageMetadata, format: f32, profile: &lx_profiles::LensProfile) -> bool {
    let maker = |text: &str| {
        let name = text.trim().to_ascii_lowercase();
        name.trim_end_matches(" corporation")
            .trim_end_matches(" inc.")
            .to_owned()
    };
    let same_make =
        m.make.is_empty() || profile.make.is_empty() || maker(&profile.make) == maker(&m.make);
    !m.ldr
        && profile.rectilinear_raw()
        && !profile.samples.is_empty()
        && lx_profiles::lens_matches(profile, &m.lens)
        && m.focal_length > 0.
        && m.focal_length.is_finite()
        && same_make
        && (profile.calibrated_on(&m.model) || format > 0.)
}

fn read_profile(hash: [u8; 32], kind: ProfileKind) -> Result<Vec<u8>, ProfileError> {
    let bench = std::env::var("LX_BENCH_EXPORT_EDIT").ok();
    let bytes = if let Some(path) = bench.as_deref().and_then(|s| match kind {
        ProfileKind::LensLcp => s.strip_prefix("lens-profile="),
        _ => s
            .strip_prefix("profile=")
            .or_else(|| s.strip_prefix("profile-curve=")),
    }) {
        std::fs::read(path)?
    } else {
        let root = match std::env::var_os("LX_LIBRARY_STORE") {
            Some(root) => PathBuf::from(root),
            None if std::env::var_os("LX_DATA").is_some() => {
                crate::default_paths().config.join("library")
            }
            None => match crate::portable_root() {
                Some(root) => root.join("data/library"),
                None => lx_library::Catalogue::default_store()?,
            },
        };
        ProfileStore::open(root.join("profiles"))?.read(&hash, kind)?
    };
    if lx_profiles::hash_bytes(&bytes) != hash {
        return Err("content hash mismatch".into());
    }
    Ok(bytes)
}

#[test]
fn camera_profile_failure_is_cached_until_selection_changes() {
    let mut resolver = Resolver::default();
    resolver.resolve(Some([1; 32]), |_| Err("missing file".into()));
    resolver.resolve(Some([1; 32]), |_| panic!("retried during drag"));
    assert!(resolver.resolved.is_none());
    resolver.resolve(Some([2; 32]), |_| Err("incompatible camera".into()));
    resolver.resolve(Some([2; 32]), |_| panic!("retried wrong body"));
    resolver.resolve(None, |_| panic!("opened store without a selection"));
    assert!(resolver.requested.is_none() && resolver.resolved.is_none());
}

#[test]
fn lens_profile_compatibility() {
    let profile = lx_profiles::parse_lcp(
        br#"<root Lens="Synthetic 50" Make="Test Corporation" Model="A" FocalLength="50">
        <PerspectiveModel RadialDistortParam1="-0.15"/></root>"#,
    )
    .unwrap();
    let mut m = lx_history::ImageMetadata {
        raw: true,
        lens: "Synthetic 50".into(),
        make: "Test".into(),
        model: "B".into(),
        focal_length: 50.,
        ..Default::default()
    };
    assert!(!compatible_lens(&m, 0., &profile));
    assert!(compatible_lens(&m, 1.5, &profile));
    m.make = "Other".into();
    assert!(!compatible_lens(&m, 1.5, &profile));
    m.make = "Test".into();
    m.lens = "Synthetic 50 II".into();
    assert!(!compatible_lens(&m, 1.5, &profile));
}
