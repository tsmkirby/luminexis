//! Defringe while another slider moves at 100 %. The frame corrects the
//! visible part with a mean deviation measured on the CPU or device.
use super::*;
use lx_chroma::colour::{D65, linear_rec2020_to_xyz, xyz_to_cielab};
use lx_semantic::defringe::Control;

struct Exact {
    state: SemanticState,
    plain: Arc<ImageF32>,
    detection: Option<lx_pipe::defringe::Detection>,
    options: lx_pipe::defringe::DefringeOptions,
    grain_seed: u32,
}

impl Exact {
    /// The CPU reference: the whole photo of a freshly opened document.
    fn new(path: &std::path::Path, state: &SemanticState) -> Self {
        // Grain comes last, after Defringe.
        let mut plain = crate::masks::without_defringe(state);
        plain.set_effects(lx_semantic::effects::Values { grain_amount: 0., ..state.effects() });
        let plain = Document::open(path).unwrap().full(&plain).unwrap().linear();
        let source = open_source(path).unwrap();
        let [l, t, r, b] = source.input.crop;
        let whole = (source.input.width - l - r, source.input.height - t - b);
        let size = (plain.w, plain.h);
        let scale = if state.geometry().warped() { 1. } else {
            lx_pipe::raw_prefix::NativeGpuDisplay::photo_scale(size, whole)
        };
        let mut options = crate::masks::fringe_options(state, scale);
        options.radius = state.defringe().get(Control::Radius);
        options.threshold = state.defringe().get(Control::Threshold);
        let detection = lx_pipe::defringe::detect::<4>(&plain.data, size.0 as usize, size.1 as usize, &options);
        Self { state: state.clone(), plain, detection, options, grain_seed: source.grain_seed() }
    }

    fn part(&self, [x, y, w, h]: [usize; 4]) -> Vec<f32> {
        let mut data: Vec<f32> = (y..y + h).flat_map(|row| {
            let at = (row * self.plain.w as usize + x) * 4;
            self.plain.data[at..at + w * 4].iter().copied()
        }).collect();
        if let Some(d) = &self.detection { d.correct(&mut data, [x, y, w, h], &self.options); }
        if self.state.effects().grain_amount > 0. {
            lx_semantic::effects::grain::Plan::new(self.state.effects(), self.grain_seed,
                [self.plain.w, self.plain.h], [x as u32, y as u32]).preview(&mut data, w, &mut Default::default());
        }
        data
    }
}

/// Pixels over 0.5 and over 2, unrounded ΔE2000.
fn visible(a: &[f32], b: &[f32]) -> [usize; 2] {
    let lab = |p: &[f32]| xyz_to_cielab(linear_rec2020_to_xyz([p[0], p[1], p[2]]), D65);
    let mut counts = [0; 2];
    for (p, q) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        if p == q { continue; }
        let de = crate::worker::p837_export_gpu::delta_e_2000(lab(p), lab(q));
        assert!(de.is_finite());
        counts[0] += usize::from(de > 0.5);
        counts[1] += usize::from(de > 2.);
    }
    counts
}

/// Measure whether a starting-frame ratio can substitute for capture sharpening.
#[test]
#[ignore = "offscreen sharpening accuracy experiment with LX_CA_PHOTO"]
fn fringe_sharpening_accuracy() {
    use lx_pipe::defringe::{Detection, mean_deviation};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let base = Document::open(&path).unwrap().baseline.clone();
    let mut ratio = None;
    for ev in [0., -1., 1.] {
        let mut state = base.clone();
        state.enable_defringe(true);
        state.set(ControlId::Exposure, base.get(ControlId::Exposure) + ev);
        let exact = Exact::new(&path, &state);
        let (w, h) = (exact.plain.w as usize, exact.plain.h as usize);
        let reference = exact.detection.as_ref().unwrap().mean();
        let measure = |im: &ImageF32| mean_deviation::<4>(&im.data, w, h, exact.options.sigma());
        let full = measure(&exact.plain);
        let mut plain = crate::masks::without_defringe(&state);
        plain.set_sharpening(lx_semantic::sharpening::Control::Amount, 0.);
        let raw = measure(&Document::open(&path).unwrap().full(&plain).unwrap().linear());
        let adjusted = raw * *ratio.get_or_insert(reference / raw);
        let (cw, ch) = (1920.min(w), 1080.min(h));
        let (x, y) = ((w - cw) / 2, (h - ch) / 2);
        let expected = exact.part([x, y, cw, ch]);
        let margin = Detection::halo(&exact.options).min(x).min(y);
        let cut = |m: usize| -> Vec<f32> {
            (y-m..y+ch+m).flat_map(|row| {
                let start = (row*w+x-m)*4;
                exact.plain.data[start..start+(cw+2*m)*4].iter().copied()
            }).collect()
        };
        let input = cut(margin);
        for (name, mean) in [("full", full), ("raw", raw), ("adjusted", adjusted)] {
            let mut d = Detection::default();
            assert!(d.detect_window::<4>(&input, cw+2*margin, ch+2*margin, &exact.options, mean));
            let mut out = cut(0);
            d.correct(&mut out, [margin, margin, cw, ch], &exact.options);
            let counts = visible(&expected, &out);
            let error = 100. * (mean as f64 / reference as f64 - 1.).abs();
            eprintln!("probe {ev} {name} M={mean:e} error={error:.6}% {counts:?}");
            if name == "full" { assert!(error <= 0.1 && counts[0] <= 200); }
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

/// Each step is an edit far from the start, so the whole range is measured.
/// LX_CA_CASE adds other edits, as in `near_mixer_drags`.
#[test]
#[ignore = "offscreen camera matrix with LX_CA_PHOTO, LX_CA_CASE names the other edits"]
fn defringe_drags() {
    use ControlId::*;
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let case = std::env::var("LX_CA_CASE").unwrap_or_default();
    let is = |name: &str| case.split(' ').any(|c| c == name);
    let mut gpu = (std::env::var("LX_TEST_RENDER_ENGINE").as_deref() != Ok("native-cpu"))
        .then(|| native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap());
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let mut doc = Document::open(&path).unwrap();
    let mut base = doc.baseline.clone();
    base.enable_defringe(true);
    set_case(&mut base, &case);
    let mut geometry = base.geometry();
    if is("crop") { geometry.crop = [0.07, 0.11, 0.93, 0.88]; }
    if is("turn") { geometry.quarter_turns = 1; }
    base.set_geometry(geometry);
    let mut cases = vec![(Exposure, 0f64)];
    cases.extend([-3., -2., -1., -0.5, 0.5, 1., 2., 3.].map(|ev| (Exposure, ev)));
    for id in [Highlights, Shadows, Contrast, Saturation, Vibrance, Temp, Tint, Dehaze] {
        let end = if id == Tint { 50. } else { 100. };
        cases.extend([(id, -end), (id, end)]);
    }
    if is("short") { cases.retain(|&(id, v)| id == Exposure && v.abs() <= 1. || (id, v) == (Shadows, -100.)); }
    let view = |live, center| DetailView { scale: 1., stage: [1920., 1080.], center, loupe: None, zooming: false, live };
    let (corner, middle) = ([0.98, 0.97], [0.5; 2]);
    let (mut frames, mut estimates) = (0, 0);
    for (n, (id, step)) in cases.into_iter().enumerate() {
        let mut state = base.clone();
        if id == Exposure { state.set(id, base.get(id) + step); } else { state.set(id, step); }
        let exact = Exact::new(&path, &state);
        for center in [middle, corner] {
            let (photo, region, _) = doc.develop_view(&mut hybrid, gpu.as_mut(), &state, view(true, center), &lut).unwrap();
            let image = photo.linear();
            let region = region.expect("a visible region");
            frames += 1;
            estimates += usize::from(region.estimated);
            let size = [exact.plain.w, exact.plain.h];
            assert_eq!(region.extent, size);
            let [x, y] = [0, 1].map(|i| (region.norm[i] * size[i] as f32).round() as usize);
            let rect = [x, y, image.w as usize, image.h as usize];
            let [half, two] = visible(&exact.part(rect), &image.data);
            let mean = exact.detection.as_ref().map_or(0., |d| d.mean());
            let error = 100. * (f64::from(doc.fringe_window.detection.mean()) / f64::from(mean) - 1.).abs();
            eprintln!("live [{case}] {id:?} {step} {} estimated={} {mean:e} {error:.5} {half} {two}",
                if center == middle { "middle" } else { "corner" }, region.estimated);
            let near = id == Exposure && step.abs() <= 1.;
            // At no saturation the mean is rounding noise, and so is the picture's colour.
            assert!(error <= if near { 0.1 } else { 0.5 } || mean < 1e-9, "{id:?} {step}: mean off by {error} %");
            assert!(half <= if near { 200 } else { 1000 }, "{id:?} {step}: {half} pixels");
        }
        // Released: the bits of a photo that was opened with this edit.
        if n % 6 == 2 {
            let released = |doc: &mut Document, hybrid: &mut Hybrid, gpu: &mut Option<native_gpu::PreparedGpu>| {
                let (photo, region, _) = doc.develop_view(hybrid, gpu.as_mut(), &state, view(false, middle), &lut).unwrap();
                assert!(region.is_none_or(|r| !r.estimated));
                photo.linear()
            };
            let after = released(&mut doc, &mut hybrid, &mut gpu);
            let mut fresh = Document::open(&path).unwrap();
            let expected = released(&mut fresh, &mut hybrid, &mut gpu);
            assert_eq!((after.w, after.h), (expected.w, expected.h));
            assert!(after.data.iter().zip(&expected.data).all(|(a, b)| a.to_bits() == b.to_bits()), "{id:?} {step} released");
        }
        assert!(crate::controller::same_edit(&exact.state, &state));
    }
    eprintln!("[{case}] {estimates} of {frames} frames estimated");
    assert_eq!(estimates, frames);
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

/// An open view follows every change that moves the picture or its area.
/// LX_PICK_LENS and LX_PICK_CAMERA name profiles, LX_LIBRARY_STORE their store,
/// and LX_CA_NEXT a photo that is opened after the first on the same device.
#[test]
#[ignore = "offscreen camera matrix with LX_CA_PHOTO"]
fn defringe_drags_follow_changed_views() {
    let mut gpu = (std::env::var("LX_TEST_RENDER_ENGINE").as_deref() != Ok("native-cpu"))
        .then(|| native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap());
    let mut hybrid = Hybrid::new();
    for photo in ["LX_CA_PHOTO", "LX_CA_NEXT"].into_iter().filter_map(std::env::var_os) {
        let path = std::path::Path::new(&photo);
        let digest = lx_library::hash_file(path).unwrap();
        follow_changed_views(path, &mut gpu, &mut hybrid);
        assert_eq!(digest, lx_library::hash_file(path).unwrap());
    }
}

fn follow_changed_views(path: &std::path::Path, gpu: &mut Option<native_gpu::PreparedGpu>, hybrid: &mut Hybrid) {
    use lx_semantic::retouch::{Method, Patch, Retouch};
    fn repair(s: &mut SemanticState, x: f32, method: Method) {
        let patch = Patch {
            id: 1, points: vec![[x, 0.36]], radius: 0.07, source: Some([-0.25, 0.05]), method, ..Default::default()
        };
        s.set_retouch(Retouch { enabled: true, patches: vec![patch] });
    }
    let lut = EncodeLut::new();
    let mut doc = Document::open(path).unwrap();
    let mut state = doc.baseline.clone();
    state.enable_defringe(true);
    let view = |live| DetailView { scale: 1., stage: [1280., 800.], center: [0.45, 0.55], loupe: None, zooming: false, live };
    type Change = fn(&mut SemanticState);
    let mut changes: Vec<(&str, Change)> = vec![
        ("start", |_| ()),
        ("exposure", |s| s.set(ControlId::Exposure, 1.2)),
        ("crop", |s| { let mut g = s.geometry(); g.crop = [0.1, 0.05, 0.9, 0.85]; s.set_geometry(g); }),
        ("turn", |s| { let mut g = s.geometry(); g.quarter_turns = 1; s.set_geometry(g); }),
        ("radius", |s| s.set_defringe(Control::Radius, 3.5)),
        ("threshold", |s| s.set_defringe(Control::Threshold, 5.)),
        ("dehaze", |s| s.set(ControlId::Dehaze, 45.)),
        ("noise", |s| set_case(s, "noise")),
        ("lens", |s| s.set_lens_options(lx_semantic::LensOptions { manual: true, ..s.lens_options })),
        ("straight", |s| set_case(s, "straight")),
        ("mixer", |s| set_case(s, "mixer")),
        ("repair", |s| repair(s, 0.45, Method::Clone)),
        ("moved repair", |s| repair(s, 0.5, Method::Heal)),
        ("plain again", |s| { s.set(ControlId::Dehaze, 0.); s.set_geometry(Default::default()); }),
    ];
    if std::env::var_os("LX_PICK_LENS").is_some() { changes.push(("lens profile", |s| set_case(s, "lens"))); }
    if std::env::var_os("LX_PICK_CAMERA").is_some() {
        changes.push(("camera profile", |s| {
            let bytes = std::fs::read(std::env::var_os("LX_PICK_CAMERA").unwrap()).unwrap();
            let root = std::path::PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
            lx_profiles::ProfileStore::open(root.join("profiles")).unwrap()
                .put(lx_profiles::ProfileKind::CameraDcp, &bytes).unwrap();
            s.set_camera_profile(Some(lx_profiles::hash_bytes(&bytes)));
        }));
    }
    let mut estimates = 0;
    // Changes accumulate. From Noise onward the CPU must stay exact.
    let expected = if gpu.is_some() { changes.len() * 2 } else {
        2 * changes.iter().position(|(name, _)| *name == "noise").unwrap()
    };
    let mut expect_live = true;
    for (name, change) in changes {
        if gpu.is_none() && name == "noise" { expect_live = false; }
        change(&mut state);
        let exact = Exact::new(path, &state);
        // A release between two drags leaves its exact picture behind.
        for live in [true, false, true] {
            let mut next = state.clone();
            if !live { next.set(ControlId::Exposure, 0.3); }
            let (photo, region, _) = doc.develop_view(hybrid, gpu.as_mut(), &next, view(live), &lut).unwrap();
            if !live { assert!(region.is_none_or(|r| !r.estimated), "{name}"); continue; }
            let region = region.unwrap_or_else(|| panic!("{name}: a visible region"));
            assert_eq!(region.estimated, expect_live, "{name}");
            estimates += usize::from(region.estimated);
            let image = photo.linear();
            let size = [exact.plain.w, exact.plain.h];
            assert_eq!(region.extent, size, "{name}");
            let [x, y] = [0, 1].map(|i| (region.norm[i] * size[i] as f32).round() as usize);
            let [half, two] = visible(&exact.part([x, y, image.w as usize, image.h as usize]), &image.data);
            eprintln!("{name}: estimated={} {half} {two}", region.estimated);
            assert!(half <= 200, "{name}: {half} pixels");
        }
    }
    assert_eq!(estimates, expected);
}
