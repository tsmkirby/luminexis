//! One resolver per open photo. Cache failures too, so a drag cannot repeat I/O or warnings.
use lx_library::Catalogue;
use lx_pipe::raw_input::RawSource;
use lx_profiles::{CameraProfile, ProfileKind, ProfileStore};
use std::{path::PathBuf, sync::Arc};

/// The profiles of an edit, for the key of any picture kept behind them. An
/// import can change what Automatic resolves to.
#[derive(Clone, PartialEq)]
pub(crate) struct Chosen {
    structure: f64,
    calibration: lx_semantic::Calibration,
    retouch: lx_semantic::retouch::Retouch,
    effects: lx_semantic::effects::Values,
    noise: lx_semantic::Noise,
    camera: Option<([u8; 32], bool)>,
    look: Option<lx_semantic::LookEdit>,
    lens: Option<[u8; 32]>,
    options: lx_semantic::LensOptions,
    library: u64,
}

impl Chosen {
    pub fn new(state: &lx_semantic::SemanticState) -> Self {
        Self {
            retouch: state.retouch().clone(),
            effects: state.effects(),
            structure: state.get(lx_semantic::ControlId::Structure),
            calibration: state.calibration(),
            noise: state.noise(),
            camera: state.camera_profile.map(|hash| (hash, state.camera_profile_curve)),
            look: state.look,
            lens: state.lens_profile,
            options: state.lens_options,
            library: if state.lens_options.automatic {
                LIBRARY_GENERATION.load(std::sync::atomic::Ordering::Relaxed)
            } else {
                0
            },
        }
    }
}

#[derive(Default)]
pub(super) struct Resolver {
    look_requested: Option<([u8; 32], bool, Option<[u8; 32]>)>,
    look: Option<Arc<lx_profiles::PreparedLook>>,
    base: Option<([u8; 32], Arc<CameraProfile>)>,
    automatic: Option<(u64, Option<[u8; 32]>)>,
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
        let noise = state.noise();
        history.structure = state.get(lx_semantic::ControlId::Structure) as f32 / 100.;
        [history.structure_gain, history.structure_input] = super::structure_exposure(state);
        history.retouch.clone_from(state.retouch());
        history.effects = state.effects();
        history.calibration = state.calibration().active();
        history.profiled_noise = (source.metadata.raw && noise.mode == lx_semantic::NoiseMode::Profiled
            && (noise.luminance != 0 || noise.color != 0)).then_some([noise.luminance, noise.color]);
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
                prepared_look(h, cube, || read_profile(h, kind).ok())
            });
            let base = requested
                .and_then(|(_, _, base)| base)
                .filter(|_| self.look.is_some());
            self.base = match base {
                Some(hash) => load(source, hash)
                    .inspect_err(|e| {
                        eprintln!("[lx-app] Camera profile of the look unavailable: {e}")
                    })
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
        let lens_hash = if o.automatic {
            let generation = LIBRARY_GENERATION.load(std::sync::atomic::Ordering::Relaxed);
            self.resolve_automatic(generation, || automatic_lens_profile(source))
        } else {
            state.lens_profile
        };
        let lens = lens_hash.map(|h| (h, o.manual && !o.automatic));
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

    fn resolve_automatic(
        &mut self,
        generation: u64,
        read: impl FnOnce() -> Option<[u8; 32]>,
    ) -> Option<[u8; 32]> {
        if self
            .automatic
            .as_ref()
            .is_none_or(|(g, _)| *g != generation)
        {
            self.automatic = Some((generation, read()));
        }
        self.automatic.and_then(|(_, hash)| hash)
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

/// Parsed look data is immutable by content hash and shared by the picker and renderers.
pub(crate) fn prepared_look(
    hash: [u8; 32],
    cube: bool,
    read: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<Arc<lx_profiles::PreparedLook>> {
    type Looks =
        std::collections::HashMap<([u8; 32], bool), Option<Arc<lx_profiles::PreparedLook>>>;
    static CACHE: std::sync::Mutex<Option<(u64, Looks)>> = std::sync::Mutex::new(None);
    let generation = LIBRARY_GENERATION.load(std::sync::atomic::Ordering::Relaxed);
    let mut cache = CACHE.lock().unwrap();
    if cache.as_ref().is_none_or(|(g, _)| *g != generation) {
        *cache = Some((generation, Looks::new()));
    }
    cache
        .as_mut()
        .unwrap()
        .1
        .entry((hash, cube))
        .or_insert_with(|| {
            let bytes = read()?;
            if lx_profiles::look_hash(&bytes) != hash {
                return None;
            }
            lx_profiles::PreparedLook::parse(&bytes, cube)
                .ok()
                .map(Arc::new)
        })
        .clone()
}

/// The export bench names a look file outside the library. Only there the
/// profile comes straight from the installed ones.
fn bench_base(
    source: &RawSource,
    look: &lx_profiles::PreparedLook,
) -> Option<([u8; 32], Arc<CameraProfile>)> {
    let m = &source.metadata;
    let name = look.base.as_deref().filter(|_| !m.ldr && !m.four_bayer)?;
    std::env::var("LX_BENCH_EXPORT_EDIT")
        .ok()
        .filter(|edit| edit.starts_with("look="))?;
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

pub(crate) fn compatible_lens(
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

#[cfg(test)]
static AUTOMATIC_CATALOGUE_OPENS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub(crate) static LIBRARY_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Parse lens profiles on all cores and keep what identifies them.
fn read_lenses<T: Sync>(
    from: &[T],
    read: impl Fn(&T) -> Option<(lx_library::ImportedProfile, Vec<u8>)> + Sync,
) -> Vec<(lx_library::ImportedProfile, lx_profiles::LensProfile)> {
    if from.is_empty() {
        return Vec::new();
    }
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
    let one = |item: &T| {
        let (row, bytes) = read(item)?;
        let mut profile = lx_profiles::parse_lcp(&bytes).ok()?;
        profile.samples.truncate(1);
        profile.samples.shrink_to_fit();
        Some((row, profile))
    };
    let one = &one;
    std::thread::scope(|scope| {
        let jobs: Vec<_> = from
            .chunks(from.len().div_ceil(workers))
            .map(|part| scope.spawn(move || part.iter().filter_map(one).collect::<Vec<_>>()))
            .collect();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_default()).collect()
    })
}

const LENS_LINE: &str = "1";

fn lens_to_line(hash: &[u8; 32], p: &lx_profiles::LensProfile) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r', '\x1f'], " ");
    let names: Vec<_> = p.alternate_names.iter().map(|n| clean(n)).collect();
    let fields = [
        LENS_LINE.to_owned(),
        lx_profiles::hex_hash(hash),
        clean(&p.make),
        clean(&p.camera_model),
        clean(&p.unique_camera_model),
        clean(&p.lens),
        clean(&p.pretty_lens),
        clean(&p.name),
        names.join("\x1f"),
        p.sensor_format_factor.to_string(),
        format!("{}{}{}", p.raw_profile as u8, p.fisheye as u8, !p.samples.is_empty() as u8),
    ];
    fields.join("\t") + "\n"
}

/// The identity only: such a profile cannot correct a picture.
fn lens_from_line(line: &str) -> Option<([u8; 32], lx_profiles::LensProfile)> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() != 11 || f[0] != LENS_LINE || f[1].len() != 64 || f[10].len() != 3 || !f[10].is_ascii() {
        return None;
    }
    let mut hash = [0; 32];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(f[1].get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    let flag = |i: usize| &f[10][i..=i] == "1";
    Some((hash, lx_profiles::LensProfile {
        make: f[2].into(),
        camera_model: f[3].into(),
        unique_camera_model: f[4].into(),
        lens: f[5].into(),
        pretty_lens: f[6].into(),
        name: f[7].into(),
        alternate_names: f[8].split('\x1f').filter(|n| !n.is_empty()).map(Into::into).collect(),
        lens_id: None,
        alternate_ids: Vec::new(),
        uuid: None,
        sensor_format_factor: f[9].parse().ok()?,
        raw_profile: flag(0),
        fisheye: flag(1),
        samples: if flag(2) { vec![Default::default()] } else { Vec::new() },
    }))
}

type LensIndex = Arc<Vec<(lx_library::ImportedProfile, lx_profiles::LensProfile)>>;

/// What identifies each lens profile of the library, read once per import and
/// shared by all photos. The calibration itself is dropped: a full Adobe
/// installation holds thousands of these files.
fn lens_index(cat: &Catalogue) -> LensIndex {
    static INDEX: std::sync::Mutex<Option<(PathBuf, u64, LensIndex)>> = std::sync::Mutex::new(None);
    let root = cat.profile_store_dir();
    let mut index = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let generation = LIBRARY_GENERATION.load(std::sync::atomic::Ordering::Acquire);
    if let Some((at, g, entries)) = &*index {
        if *g == generation && *at == root {
            return entries.clone();
        }
    }
    let rows: Vec<_> = cat
        .list_imported_profiles()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| {
            row.kind == ProfileKind::LensLcp && row.status == lx_profiles::ProfileStatus::Ready
        })
        .collect();
    // The identity of a file never changes, so it is kept by content hash and
    // only newly imported profiles are read.
    let file = root.join("lens-index.txt");
    let known: std::collections::HashMap<[u8; 32], lx_profiles::LensProfile> =
        std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter_map(lens_from_line)
            .collect();
    let (mut entries, fresh): (Vec<_>, Vec<_>) = rows
        .into_iter()
        .map(|row| {
            let profile = known.get(&row.hash).cloned();
            (row, profile)
        })
        .partition(|(_, profile)| profile.is_some());
    let mut entries: Vec<_> = entries.drain(..).filter_map(|(row, p)| Some((row, p?))).collect();
    if !fresh.is_empty() {
        if let Ok(store) = cat.profile_store() {
            entries.extend(read_lenses(&fresh, |(row, _)| {
                let bytes = store.read(&row.hash, row.kind).ok()?;
                (lx_profiles::hash_bytes(&bytes) == row.hash).then_some((row.clone(), bytes))
            }));
            let lines: String = entries.iter().map(|(row, p)| lens_to_line(&row.hash, p)).collect();
            let part = root.join("lens-index.part");
            if std::fs::write(&part, lines).is_ok() {
                let _ = std::fs::rename(&part, &file);
            }
        }
    }
    let entries = Arc::new(entries);
    *index = Some((root, generation, entries.clone()));
    entries
}

pub(crate) fn lens_candidates(
    cat: &Catalogue,
    metadata: &lx_history::ImageMetadata,
    format: f32,
    manual: bool,
) -> Vec<(lx_library::ImportedProfile, lx_profiles::LensProfile)> {
    if !metadata.raw
        || metadata.ldr
        || !metadata.focal_length.is_finite()
        || metadata.focal_length <= 0.
    {
        return Vec::new();
    }
    let mut candidates: Vec<_> = lens_index(cat)
        .iter()
        .filter(|(_, profile)| compatible_lens(metadata, format, profile, manual))
        .cloned()
        .collect();
    candidates.sort_by(|(a, left), (b, right)| {
        let distance =
            |p: &lx_profiles::LensProfile| (p.sensor_format_factor - f64::from(format)).abs();
        let body_match = |p: &lx_profiles::LensProfile| {
            (!p.camera_model.is_empty() || !p.unique_camera_model.is_empty())
                && p.calibrated_on(&metadata.model)
        };
        body_match(right)
            .cmp(&body_match(left))
            .then_with(|| distance(left).total_cmp(&distance(right)))
            .then_with(|| b.revision.cmp(&a.revision))
            .then_with(|| a.hash.cmp(&b.hash))
    });
    candidates
}

fn automatic_lens_profile(source: &RawSource) -> Option<[u8; 32]> {
    if !source.metadata.raw || source.metadata.ldr || source.metadata.lens.is_empty() {
        return None;
    }
    let root = match std::env::var_os("LX_LIBRARY_STORE") {
        Some(root) => PathBuf::from(root),
        None if std::env::var_os("LX_DATA").is_some() => {
            crate::default_paths().config.join("library")
        }
        None => match crate::portable_root() {
            Some(root) => root.join("data/library"),
            None => Catalogue::default_store().ok()?,
        },
    };
    #[cfg(test)]
    AUTOMATIC_CATALOGUE_OPENS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let cat = Catalogue::open(&root).ok()?;
    lens_candidates(&cat, &source.metadata, source.format_factor(), false)
        .first()
        .map(|(row, _)| row.hash)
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
fn automatic_lens_resolution_caches_matches_and_failures_per_generation() {
    let mut resolver = Resolver::default();
    assert_eq!(resolver.resolve_automatic(1, || None), None);
    for _ in 0..100 {
        assert_eq!(
            resolver.resolve_automatic(1, || panic!("catalogue reopened")),
            None
        );
    }
    assert_eq!(
        resolver.resolve_automatic(2, || Some([3; 32])),
        Some([3; 32])
    );
    for _ in 0..100 {
        assert_eq!(
            resolver.resolve_automatic(2, || panic!("catalogue reopened")),
            Some([3; 32])
        );
    }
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
fn automatic_lens_prefers_body_then_format_and_rejects_rendered_profiles() {
    let scratch = crate::test_support::scratch("lens-ranking-");
    let mut cat = Catalogue::open(scratch.path()).unwrap();
    let mut scan = lx_profiles::ScanReport::default();
    for (name, body, format, raw, maker) in [
        ("Exact body", "A", 1.7, true, "Test"),
        ("Closest format", "B", 1.5, true, "Test"),
        ("Other format", "C", 2.0, true, "Test"),
        ("JPEG", "A", 1.5, false, "Test"),
        ("Other maker", "A", 1.5, true, "Other"),
    ] {
        let xml = format!(
            r#"<root Lens="Synthetic 50" Make="{maker}" Model="{body}" ProfileName="{name}" SensorFormatFactor="{format}" CameraRawProfile="{raw}" FocalLength="50"><PerspectiveModel RadialDistortParam1="-0.15"/></root>"#
        );
        scan.entries.push(lx_profiles::classify_bytes(
            std::path::Path::new("synthetic.lcp"),
            xml.into_bytes(),
        ));
    }
    cat.import_discovered_profiles(&scan).unwrap();
    let mut m = lx_history::ImageMetadata {
        raw: true,
        lens: "Synthetic 50".into(),
        make: "Test".into(),
        model: "A".into(),
        focal_length: 50.,
        ..Default::default()
    };
    let candidates = lens_candidates(&cat, &m, 1.5, false);
    assert_eq!(candidates.len(), 3);
    assert_eq!(candidates[0].0.display_name, "Exact body");
    m.model = "D".into();
    assert_eq!(
        lens_candidates(&cat, &m, 1.5, false)[0].0.display_name,
        "Closest format"
    );
    m.lens.clear();
    assert!(lens_candidates(&cat, &m, 1.5, false).is_empty());
    assert!(!lens_candidates(&cat, &m, 1.5, true).is_empty());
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

/// Not part of the suites: the lens profiles installed on this computer, read in place.
#[test]
#[ignore]
fn installed_lens_profiles_index() {
    let mut paths = Vec::new();
    let mut folders = lx_profiles::installed_roots();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lcp")) {
                paths.push(path);
            }
        }
    }
    let read = |path: &PathBuf| {
        let bytes = std::fs::read(path).ok()?;
        let row = lx_library::ImportedProfile {
            id: 0, kind: ProfileKind::LensLcp, hash: lx_profiles::hash_bytes(&bytes), uuid: None,
            display_name: String::new(), group: String::new(), camera: None, lens: None,
            store_name: String::new(), status: lx_profiles::ProfileStatus::Ready,
            reason: String::new(), revision: 1,
        };
        Some((row, bytes))
    };
    let mut lenses = Vec::new();
    for pass in 0..3 {
        let t = std::time::Instant::now();
        lenses = read_lenses(&paths, read);
        eprintln!("pass {pass}: {} of {} files in {:?}", lenses.len(), paths.len(), t.elapsed());
    }
    let t = std::time::Instant::now();
    let lines: String = lenses.iter().map(|(row, p)| lens_to_line(&row.hash, p)).collect();
    let back: Vec<_> = lines.lines().map(|l| lens_from_line(l).unwrap()).collect();
    eprintln!("index of {} KB written and read in {:?}", lines.len() / 1024, t.elapsed());
    for (make, model, lens, format) in [
        ("NIKON CORPORATION", "NIKON Z 6_2", "NIKKOR Z 24-70mm f/4 S", 1.0_f32),
        ("Canon", "Canon EOS R5", "RF24-105mm F4 L IS USM", 1.),
        ("SONY", "ILCE-7RM4", "FE 85mm F1.8", 1.),
        ("FUJIFILM", "X-T5", "XF35mmF1.4 R", 1.5),
    ] {
        let m = lx_history::ImageMetadata {
            raw: true, make: make.into(), model: model.into(), lens: lens.into(), focal_length: 50.,
            ..Default::default()
        };
        let t = std::time::Instant::now();
        let count = |manual| lenses.iter().filter(|(_, p)| compatible_lens(&m, format, p, manual)).count();
        let (auto, manual) = (count(false), count(true));
        let again = |manual| back.iter().filter(|(_, p)| compatible_lens(&m, format, p, manual)).count();
        assert_eq!((auto, manual), (again(false), again(true)));
        eprintln!("{lens}: {auto} automatic, {manual} manual in {:?}", t.elapsed());
    }
}
