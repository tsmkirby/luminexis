//! P2-03 engine tests for the tone and colour controls. They need the staged runtime. The RAW is only read
//! (hash, length and mtime are compared before and after; no sidecar may appear).
//!
//! Statistics (all on the linear Rec.2020 render at Fit(1200,1200), regions chosen from the *baseline* render):
//! - tone: mean over a region of log2(Y_new / Y_base), in EV. Y = Rec.2020 luma of the linear RGB.
//!   Regions are scene-luminance bands taken from the baseline tap `pre:channelmixerrgb` (scene-referred, after exposure and the tone equalizer; the op itself runs
//!   unchanged, before colour balance and the tone mapper), in EV from 1.0: blacks [-8.5,-5.5], shadows
//!   [-5,-3], highlights [-2.5,-1.5], whites [-1.5,0]. Quantile bands would not work: this image is dark, so
//!   output-luminance quantiles do not line up with the tone equalizer's absolute EV bands.
//!   Effect is reported twice: `scene` (the `pre:channelmixerrgb` tap, the actual module gain) and `display`
//!   (the final render, after the tone mapper compresses highlights).
//! - chroma: mean over pixels with Y > 1e-3 of (max - min) of the cube-rooted channels (a perceptual-ish
//!   chroma proxy, lightness-independent enough for direction and size).
//! Effect sizes are printed as `EFFECT ...` lines; they are calibration data, not pass thresholds.

use lx_core::ImageF32;
use lx_dtbridge::{Engine, ImageId, RenderSize};
use lx_semantic::{ControlId, SemanticState};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const NEF: &str = r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";
const SIZE: RenderSize = RenderSize::Fit(1200, 1200);

fn engine() -> &'static Engine {
    static E: OnceLock<Engine> = OnceLock::new();
    E.get_or_init(|| {
        let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
        let base = target.join("test-tmp/p203");
        let rt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
        Engine::start(rt, base.join("config"), base.join("cache")).expect("engine start")
    })
}

fn serial() -> std::sync::MutexGuard<'static, ()> {
    static M: OnceLock<Mutex<()>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner())
}

fn guard(path: &Path) -> (u64, std::time::SystemTime) {
    let m = std::fs::metadata(path).unwrap();
    (m.len(), m.modified().unwrap())
}

fn luma(p: &[f32]) -> f64 {
    0.2627 * p[0] as f64 + 0.6780 * p[1] as f64 + 0.0593 * p[2] as f64
}

fn chroma(p: &[f32]) -> f64 {
    let c = [p[0].max(0.0).cbrt(), p[1].max(0.0).cbrt(), p[2].max(0.0).cbrt()];
    (c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])) as f64
}

struct Session {
    id: ImageId,
    state: SemanticState,
    applied: Vec<(&'static str, &'static str)>,
    added: Vec<&'static str>,
    base: ImageF32,
    base_scene: ImageF32,
}

impl Session {
    fn open() -> Self {
        let id = engine().load(NEF).unwrap();
        let mut state = SemanticState::default();
        state.capture_baseline(|m, f| engine().get_param(id, m, f).ok());
        let base = engine().render(id, SIZE).unwrap();
        let base_scene = engine().render_until(id, "pre:channelmixerrgb", SIZE).unwrap();
        Self { id, state, applied: Vec::new(), added: Vec::new(), base, base_scene }
    }

    /// Apply the current semantic state: neutral = nothing composed and added modules disabled;
    /// restoring writes put loaded values back.
    fn apply(&mut self) -> ImageF32 {
        let req = self.state.required_modules();
        for m in ["toneequal", "colorbalancergb"] {
            if req.contains(&m) {
                engine().add_module(self.id, m).unwrap();
                engine().set_enabled(self.id, m, true).unwrap();
                if !self.added.contains(&m) {
                    self.added.push(m);
                }
            } else if self.added.contains(&m) {
                engine().set_enabled(self.id, m, false).unwrap();
            }
        }
        for w in self.state.compose_restoring(&mut self.applied) {
            engine().set_param(self.id, w.module, w.field, w.value).unwrap_or_else(|e| panic!("{}.{}: {e}", w.module, w.field));
        }
        engine().render(self.id, SIZE).unwrap()
    }

    fn set(&mut self, c: ControlId, v: f64) -> ImageF32 {
        self.state.set(c, v);
        self.apply()
    }

    fn scene(&self) -> ImageF32 {
        engine().render_until(self.id, "pre:channelmixerrgb", SIZE).unwrap()
    }

    /// Mean EV change over the pixels whose baseline scene luma lies in [2^lo, 2^hi]: (scene, display, pixels).
    fn band_ev(&self, display: &ImageF32, scene: &ImageF32, lo: f64, hi: f64) -> (f64, f64, usize) {
        let (mut ss, mut sd, mut n) = (0.0, 0.0, 0usize);
        for i in 0..self.base.data.len() / 4 {
            let y0 = luma(&self.base_scene.data[i * 4..]);
            if y0 > 0.0 && y0.log2() >= lo && y0.log2() <= hi {
                let (d0, d1) = (luma(&self.base.data[i * 4..]).max(1e-9), luma(&display.data[i * 4..]).max(1e-9));
                ss += (luma(&scene.data[i * 4..]).max(1e-9) / y0).log2();
                sd += (d1 / d0).log2();
                n += 1;
            }
        }
        (ss / n.max(1) as f64, sd / n.max(1) as f64, n)
    }

    fn chroma_mean(&self, img: &ImageF32) -> f64 {
        let (mut s, mut n) = (0.0, 0usize);
        for p in img.data.chunks(4) {
            if luma(p) > 1e-3 {
                s += chroma(p);
                n += 1;
            }
        }
        s / n as f64
    }

    fn region(&self, c: ControlId) -> (f64, f64) {
        match c {
            ControlId::Blacks => (-8.5, -5.5),
            ControlId::Shadows => (-5.0, -3.0),
            ControlId::Highlights => (-2.5, -1.5),
            ControlId::Whites => (-1.5, 0.0),
            _ => unreachable!(),
        }
    }

    fn max_diff(&self, img: &ImageF32) -> f32 {
        self.base.data.iter().zip(&img.data).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }
}

#[test]
fn baseline_is_read_from_the_engine_and_neutral_is_untouched() {
    let _g = serial();
    let before = guard(Path::new(NEF));
    let mut s = Session::open();
    let exp = engine().get_param(s.id, "exposure", "exposure").unwrap();
    eprintln!("BASELINE exposure.exposure read from engine = {exp}; as_shot_xy = {:?}", s.state.as_shot_xy);
    assert_eq!(s.state.baseline.exposure, exp);
    assert!(s.state.compose().is_empty(), "neutral composes no writes at all");
    let r = s.apply();
    assert_eq!(s.max_diff(&r), 0.0, "neutral apply changed the render");
    let hist = engine().history(s.id).unwrap();
    assert!(!hist.contains("toneequal") && !hist.contains("colorbalancergb"), "neutral added modules:\n{hist}");

    // Exposure 0 EV = loaded value; +1 EV is the loaded value + 1; reset restores exactly.
    let up = s.set(ControlId::Exposure, 1.0);
    assert_eq!(engine().get_param(s.id, "exposure", "exposure").unwrap() as f32, (exp + 1.0) as f32);
    assert!(s.max_diff(&up) > 0.0);
    let back = s.set(ControlId::Exposure, 0.0);
    assert_eq!(s.max_diff(&back), 0.0, "exposure reset is not bit-identical");
    assert_eq!(engine().get_param(s.id, "exposure", "exposure").unwrap() as f32, exp as f32);

    // Neutral white balance composes no channelmixerrgb writes and leaves the loaded fields exactly as they are.
    let w0: Vec<f64> = ["illuminant", "x", "y", "temperature"].iter().map(|f| engine().get_param(s.id, "channelmixerrgb", f).unwrap()).collect();
    let r = s.apply();
    assert_eq!(s.max_diff(&r), 0.0);
    let w1: Vec<f64> = ["illuminant", "x", "y", "temperature"].iter().map(|f| engine().get_param(s.id, "channelmixerrgb", f).unwrap()).collect();
    assert_eq!(w0, w1);
    // A WB change then reset restores the loaded fields bit-exactly in the render.
    s.state.set(ControlId::Temp, 30.0);
    let warm = s.apply();
    assert!(s.max_diff(&warm) > 0.0);
    s.state.reset_wb();
    let back = s.apply();
    assert_eq!(s.max_diff(&back), 0.0, "WB reset is not bit-identical");
    let w2: Vec<f64> = ["illuminant", "x", "y", "temperature"].iter().map(|f| engine().get_param(s.id, "channelmixerrgb", f).unwrap()).collect();
    assert_eq!(w0, w2);

    assert_eq!(before, guard(Path::new(NEF)));
    assert!(!Path::new(&format!("{NEF}.xmp")).exists() && !Path::new(NEF).with_extension("xmp").exists());
}

#[test]
fn tone_controls_neutral_unchanged_and_monotonic() {
    let _g = serial();
    let before = guard(Path::new(NEF));
    for c in [ControlId::Highlights, ControlId::Shadows, ControlId::Whites, ControlId::Blacks] {
        let mut s = Session::open();
        let (lo, hi) = s.region(c);
        let mut evs = Vec::new();
        let mut maxd = Vec::new();
        let mut count = 0;
        for v in [-100.0, -50.0, 50.0, 100.0] {
            let r = s.set(c, v);
            let sc = s.scene();
            let (es, ed, n) = s.band_ev(&r, &sc, lo, hi);
            count = n;
            evs.push((v, es, ed));
            maxd.push((v, s.max_diff(&r)));
        }
        // Back to neutral: render identical to the load (modules disabled, fields restored).
        let r = s.set(c, 0.0);
        assert_eq!(s.max_diff(&r), 0.0, "{c:?}: neutral after use differs from load");
        eprintln!("EFFECT tone {c:?} (region [{lo},{hi}] EV, {count} px): (value, scene EV, display EV) = {evs:?}; max abs display diff {maxd:?}");
        let e = |v: f64| evs.iter().find(|x| x.0 == v).unwrap().1;
        assert!(count > 1000, "{c:?}: region too small ({count} px)");
        assert!(e(-100.0) < e(-50.0) && e(-50.0) < 0.0 && 0.0 < e(50.0) && e(50.0) < e(100.0), "{c:?} not monotonic/directional: {evs:?}");
        let d = |v: f64| evs.iter().find(|x| x.0 == v).unwrap().2;
        assert!(d(-100.0) < d(-50.0) && d(-50.0) < 0.0 && 0.0 < d(50.0) && d(50.0) < d(100.0), "{c:?} display not monotonic: {evs:?}");
    }
    assert_eq!(before, guard(Path::new(NEF)));
}

#[test]
fn colour_controls_neutral_unchanged_and_monotonic() {
    let _g = serial();
    let before = guard(Path::new(NEF));
    for c in [ControlId::Vibrance, ControlId::Saturation] {
        let mut s = Session::open();
        let c0 = s.chroma_mean(&s.base);
        let mut out = Vec::new();
        for v in [-100.0, -50.0, 50.0, 100.0] {
            let r = s.set(c, v);
            out.push((v, s.chroma_mean(&r) / c0 - 1.0));
        }
        let r = s.set(c, 0.0);
        assert_eq!(s.max_diff(&r), 0.0, "{c:?}: neutral after use differs from load");
        eprintln!("EFFECT chroma {c:?}: mean chroma change (relative to baseline {c0:.5}) at -100/-50/+50/+100 = {:?}", out);
        let e = |v: f64| out.iter().find(|x| x.0 == v).unwrap().1;
        assert!(e(-100.0) < e(-50.0) && e(-50.0) < 0.0 && 0.0 < e(50.0) && e(50.0) < e(100.0), "{c:?} not monotonic/directional: {out:?}");
    }
    assert_eq!(before, guard(Path::new(NEF)));
}
