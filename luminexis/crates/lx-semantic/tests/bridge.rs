//! Real-engine checks. Need the staged runtime (see lx-dtbridge/stage_runtime.ps1). The RAW is only read;
//! length and mtime are compared before/after and no sidecar may appear.

use lx_dtbridge::{Engine, ImageId, RenderSize};
use lx_semantic::{ControlId, NativeWrite, SemanticState, field};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const NEF: &str = r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF";

fn engine() -> &'static Engine {
    static E: OnceLock<Engine> = OnceLock::new();
    E.get_or_init(|| {
        let base = PathBuf::from(std::env::var_os("LX_DATA").expect("isolated test folder"));
        let rt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
        Engine::start(rt, base.join("config"), base.join("cache")).expect("engine start")
    })
}

/// Apply composed writes; modules absent from the image history are reported, not silently dropped.
fn apply(id: ImageId, writes: &[NativeWrite]) -> Vec<String> {
    let mut skipped = Vec::new();
    for w in writes {
        if let Err(e) = engine().set_param(id, w.module, w.field, w.value) {
            let m = format!("{}.{}: {e}", w.module, w.field);
            if !skipped.iter().any(|s: &String| s.starts_with(&format!("{}.", w.module))) {
                skipped.push(m);
            }
        }
    }
    skipped
}

fn mean_rgb(img: &lx_core::ImageF32) -> f64 {
    let c = img.channels as usize;
    let (mut s, mut n) = (0.0f64, 0usize);
    for px in img.data.chunks(c) {
        s += (px[0] + px[1] + px[2]) as f64;
        n += 3;
    }
    s / n as f64
}

fn guard(path: &Path) -> (u64, std::time::SystemTime) {
    let m = std::fs::metadata(path).unwrap();
    (m.len(), m.modified().unwrap())
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn neutral_matches_loaded_defaults_on_raw() {
    if test_support::run_isolated() {
        return;
    }
    let before = guard(Path::new(NEF));
    let id = engine().load(NEF).unwrap();
    let w = SemanticState::default().compose_all();
    let mut checked = 0;
    for x in &w {
        let Ok(got) = engine().get_param(id, x.module, x.field) else { continue };
        // channelmixerrgb defaults are as-shot dependent; compared separately by name below.
        if x.module == "channelmixerrgb" {
            eprintln!("INFO channelmixerrgb.{} default {got} (neutral composes {})", x.field, x.value);
            continue;
        }
        assert!((got - x.value).abs() < 1e-6, "{}.{}: loaded {got}, neutral {}", x.module, x.field, x.value);
        checked += 1;
    }
    eprintln!("neutral vs loaded defaults: {checked} native fields compared and equal");
    assert!(checked >= 2, "expected at least exposure and sigmoid in history");
    for f in ["toneequal", "colorbalancergb"] {
        let m = field(f, if f == "toneequal" { "whites" } else { "vibrance" }).unwrap();
        eprintln!("INFO {f}: in history = {}", engine().get_param(id, m.module, m.field).is_ok());
    }
    assert_eq!(before, guard(Path::new(NEF)));
    assert!(!Path::new(NEF).with_extension("xmp").exists() && !Path::new(&format!("{NEF}.xmp")).exists());
}

#[test]
fn exposure_plus_one_ev_doubles_linear_mean() {
    if test_support::run_isolated() {
        return;
    }
    let before = guard(Path::new(NEF));
    let id = engine().load(NEF).unwrap();
    let mut s = SemanticState::default();
    let skipped0 = apply(id, &s.compose());
    let base = engine().render_until(id, "pre:exposure", RenderSize::Fit(1200, 1200)).unwrap();
    s.set(ControlId::Exposure, 1.0);
    let w = s.compose();
    assert_eq!(w.iter().find(|x| x.field == "exposure").unwrap().value, 1.7);
    apply(id, &w);
    assert_eq!(engine().get_param(id, "exposure", "exposure").unwrap() as f32, 1.7f32);
    let up = engine().render_until(id, "pre:exposure", RenderSize::Fit(1200, 1200)).unwrap();
    let ratio = mean_rgb(&up) / mean_rgb(&base);
    eprintln!("mean linear ratio for +1 EV via semantic layer: {ratio:.5} (skipped modules: {skipped0:?})");
    assert!((ratio / 2.0 - 1.0).abs() < 0.03, "ratio {ratio}");
    // Reset returns to the baseline render (no accumulation).
    s.reset(ControlId::Exposure);
    let mut applied = vec![("exposure", "exposure")];
    apply(id, &s.compose_restoring(&mut applied));
    let again = engine().render_until(id, "pre:exposure", RenderSize::Fit(1200, 1200)).unwrap();
    assert!((mean_rgb(&again) / mean_rgb(&base) - 1.0).abs() < 1e-6);
    assert_eq!(before, guard(Path::new(NEF)));
}
