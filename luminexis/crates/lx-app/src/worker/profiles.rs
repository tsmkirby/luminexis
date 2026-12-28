//! One resolver per open photo. Cache failures too, so a drag cannot repeat I/O or warnings.
use lx_pipe::raw_input::RawSource;
use lx_profiles::{CameraProfile, ProfileKind, ProfileStore};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub(super) struct Resolver {
    look_requested: Option<([u8; 32], bool, Option<[u8; 32]>)>,
    look: Option<Arc<lx_profiles::PreparedLook>>,
    base: Option<([u8; 32], Arc<CameraProfile>)>,
    lens_requested: Option<([u8; 32], bool)>,
    lens: Option<([u8; 32], Arc<lx_profiles::LensProfile>)>,
    requested: Option<[u8; 32]>,
    resolved: Option<([u8; 32], Arc<CameraProfile>)>,
}

impl Resolver {
    pub(super) fn attach(
        &mut self,
        source: &RawSource,
        history: &mut lx_history::History,
        state: &lx_semantic::SemanticState,
    ) {
        self.resolve(state.camera_profile, |h| load(source, h));
        history.camera_profile = self.resolved.clone();
        history.camera_profile_curve = state.camera_profile_curve;
        let requested = state.look.map(|l| (l.hash, l.cube, l.base));
        if self.look_requested != requested {
            self.look_requested = requested;
            self.look = requested.and_then(|(h, cube, _)| {
                let kind = if cube {
                    ProfileKind::Cube
                } else {
                    ProfileKind::LookXmp
                };
                match read_profile(h, kind)
                    .and_then(|b| Ok(lx_profiles::PreparedLook::parse(&b, cube)?))
                {
                    Ok(l) => Some(Arc::new(l)),
                    Err(e) => {
                        eprintln!("[lx-app] Look unavailable: {e}");
                        None
                    }
                }
            });
            let base = requested.and_then(|(_, _, base)| base).filter(|_| self.look.is_some());
            self.base = match base {
                Some(hash) => load(source, hash)
                    .inspect_err(|e| eprintln!("[lx-app] Camera profile of the look unavailable: {e}"))
                    .ok()
                    .map(|profile| (hash, Arc::new(profile))),
                None => self.look.as_ref().and_then(|look| bench_base(source, look)),
            };
        }
        history.look = state.look.zip(self.look.as_ref()).and_then(|(edit, l)| {
            let amount = l.amount(edit.amount);
            if amount == 0. {
                return None;
            }
            if self.base.is_some() {
                history.camera_profile = self.base.clone();
                history.camera_profile_curve =
                    state.camera_profile.is_none() || state.camera_profile_curve;
            }
            Some((edit.hash, l.clone(), amount))
        });
        let o = state.lens_options;
        history.lens_flags = [o.distortion, o.fringing, o.vignetting, o.manual];
        let lens = state.lens_profile.map(|h| (h, o.manual));
        if self.lens_requested != lens {
            self.lens_requested = lens;
            self.lens = lens.and_then(|(h, manual)| match load_lens(source, h, manual) {
                Ok(p) => Some((h, Arc::new(p))),
                Err(e) => {
                    eprintln!("[lx-app] Lens profile unavailable: {e}");
                    None
                }
            });
        }
        history.lens_profile = self
            .lens
            .clone()
            .filter(|_| o.distortion || o.fringing || o.vignetting);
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

/// The export bench names a look file outside the library. Only there the
/// profile comes straight from the installed ones.
fn bench_base(source: &RawSource, look: &lx_profiles::PreparedLook) -> Option<([u8; 32], Arc<CameraProfile>)> {
    let m = &source.metadata;
    let name = look.base.as_deref().filter(|_| !m.ldr && !m.four_bayer)?;
    std::env::var("LX_BENCH_EXPORT_EDIT").ok().filter(|edit| edit.starts_with("look="))?;
    lx_profiles::installed_base(&m.make, &m.model, name)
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

fn load_lens(
    source: &RawSource,
    hash: [u8; 32],
    manual: bool,
) -> Result<lx_profiles::LensProfile, ProfileError> {
    let bytes = read_profile(hash, ProfileKind::LensLcp)?;
    let profile = lx_profiles::parse_lcp(&bytes)?;
    if !compatible_lens(&source.metadata, source.format_factor(), &profile, manual) {
        return Err(format!(
            "incompatible lens \"{}\", body or profile type",
            source.metadata.lens
        )
        .into());
    }
    Ok(profile)
}

fn compatible_lens(
    m: &lx_history::ImageMetadata,
    format: f32,
    profile: &lx_profiles::LensProfile,
    manual: bool,
) -> bool {
    let maker = |text: &str| {
        let name = text.trim().to_ascii_lowercase();
        name.trim_end_matches(" corporation")
            .trim_end_matches(" inc.")
            .to_owned()
    };
    let same_make =
        m.make.is_empty() || profile.make.is_empty() || maker(&profile.make) == maker(&m.make);
    m.raw
        && !m.ldr
        && profile.rectilinear_raw()
        && !profile.samples.is_empty()
        && (manual || lx_profiles::lens_matches(profile, &m.lens))
        && m.focal_length > 0.
        && m.focal_length.is_finite()
        && (manual || same_make)
        && (profile.calibrated_on(&m.model) || format > 0.)
}

fn read_profile(hash: [u8; 32], kind: ProfileKind) -> Result<Vec<u8>, ProfileError> {
    let bench = std::env::var("LX_BENCH_EXPORT_EDIT").ok();
    let bytes = if let Some(path) = bench.as_deref().and_then(|s| match kind {
        ProfileKind::LookXmp | ProfileKind::Cube => s
            .strip_prefix("look=")
            .map(|v| lx_profiles::bench_look(v).0),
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
    let actual = if matches!(kind, ProfileKind::LookXmp | ProfileKind::Cube) {
        lx_profiles::look_hash(&bytes)
    } else {
        lx_profiles::hash_bytes(&bytes)
    };
    if actual != hash {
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
    assert!(!compatible_lens(&m, 0., &profile, false));
    assert!(compatible_lens(&m, 1.5, &profile, false));
    m.make = "Other".into();
    assert!(!compatible_lens(&m, 1.5, &profile, false));
    m.make = "Test".into();
    m.lens = "Synthetic 50 II".into();
    assert!(compatible_lens(&m, 1.5, &profile, true));
    m.focal_length = 0.;
    assert!(!compatible_lens(&m, 1.5, &profile, true));
    m.focal_length = 50.;
    assert!(!compatible_lens(&m, 1.5, &profile, false));
}

#[test]
fn look_profile_override_is_reversible() {
    let image = lx_core::ImageF32::new(16, 16, 4, vec![0.; 1024]).unwrap();
    let source = RawSource::from_ldr_raster(image, 1, None).unwrap();
    let mut history = source.history(Default::default()).unwrap();
    let camera = Arc::new(CameraProfile {
        unique_camera_model: "Test".into(),
        name: "Test".into(),
        uuid: None,
        copyright: None,
        illuminant1: 21,
        illuminant2: None,
        color_matrix1: [1., 0., 0., 0., 1., 0., 0., 0., 1.],
        color_matrix2: None,
        calibration1: None,
        calibration2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        huesat: None,
        look: None,
        tone_curve: None,
        baseline_exposure_offset: 0.,
    });
    // Inject already matched profiles. This tests attachment without an installed camera.
    let xml = br#"<x xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look" crs:SupportsAmount="True" crs:ToneCurvePV2012="0,0 128,115 255,255"/>"#;
    let hash = lx_profiles::look_hash(xml);
    let mut resolver = Resolver {
        requested: Some([1; 32]),
        resolved: Some(([1; 32], camera.clone())),
        look_requested: Some((hash, false, Some([2; 32]))),
        look: Some(Arc::new(
            lx_profiles::PreparedLook::parse(xml, false).unwrap(),
        )),
        base: Some(([2; 32], camera)),
        ..Default::default()
    };
    let mut state = lx_semantic::SemanticState::default();
    state.camera_profile = Some([1; 32]);
    state.camera_profile_curve = false;
    for (percent, expected) in [(Some(100.), 2), (Some(0.), 1), (Some(200.), 2), (None, 1)] {
        state.look = percent.map(|v| lx_semantic::LookEdit {
            hash,
            cube: false,
            amount: Some(v),
            base: Some([2; 32]),
        });
        resolver.attach(&source, &mut history, &state);
        assert_eq!(history.camera_profile.as_ref().unwrap().0, [expected; 32]);
        assert_eq!(history.look.is_some(), expected == 2);
        assert!(!history.camera_profile_curve);
    }
}
