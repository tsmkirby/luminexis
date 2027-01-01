//! Every step that runs before the colour-in checkpoint must be part of its
//! cache key. When one is missing, a second edit of that step serves the first
//! edit's picture: Dehaze +100 was shown again at -100 (P8-34 item 5e).
//!
//! Each case renders edit A and then edit B through **one** `StockCache` and
//! compares the second render with a fresh, uncached render of B. Any step that
//! is absent from `through_crop` returns A's pixels and fails here.

use lx_core::ImageF32;
use lx_history::{DefaultOverrides, History, Instance, LoadOptions, ModuleDefaults, modules};
use lx_pipe::raw_input::{self, RawSource};
use lx_pipe::raw_prefix::{render_develop, render_stock, render_stock_cached, StockCache};
use sha2::{Digest, Sha256};
use std::path::Path;

const NIKON: &str = concat!(env!("CARGO_MANIFEST_DIR"), r"\..\..\..\bench\work\corpus\d750.nef");
const Z62: &str = concat!(env!("CARGO_MANIFEST_DIR"), r"\..\..\..\bench\work\corpus\z62.nef");

/// Fit bounds for the comparisons. Small enough to keep profiled denoise
/// affordable, large enough that every stage has real work.
const FIT: Option<[u32; 2]> = Some([1024, 1024]);

/// A short digest of the packed pixels. An `assert_eq!` on the vectors would
/// print megabytes on failure.
fn digest(image: &ImageF32) -> String {
    let mut hasher = Sha256::new();
    for value in &image.data {
        hasher.update(value.to_bits().to_le_bytes());
    }
    format!("{}({}x{})", hex(&hasher.finalize()), image.w, image.h)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn file_hash(path: &Path) -> String {
    hex(&Sha256::digest(std::fs::read(path).unwrap()))
}

fn source(path: &str) -> RawSource {
    raw_input::open(Path::new(path), 1).expect("open corpus RAW")
}

/// A history that carries exactly the parameters the caller names. The shipped
/// auto-apply presets are off so that every module's state comes from the
/// override, not from a seeded row.
fn history(source: &RawSource, overrides: DefaultOverrides) -> History {
    source
        .history(LoadOptions {
            include_shipped_presets: false,
            overrides,
            ..Default::default()
        })
        .expect("history")
}

fn base_history(source: &RawSource) -> History {
    history(source, DefaultOverrides::new())
}

/// Build the override record for one module from its shipped default bytes.
fn with_params(history: &History, operation: &str, params: Vec<u8>) -> DefaultOverrides {
    let id = Instance::base(operation);
    let defaults = history.defaults(&id).expect("defaults");
    assert_eq!(
        params.len(),
        modules()[operation].params_size(),
        "{operation} parameter size"
    );
    let mut overrides = DefaultOverrides::new();
    overrides.insert(
        id,
        (
            modules()[operation].version,
            ModuleDefaults {
                params,
                blend: defaults.blend,
                enabled: true,
                hide_enable_button: false,
            },
        ),
    );
    overrides
}

fn patch_f32(params: &mut [u8], offset: usize, value: f32) {
    params[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn patch_i32(params: &mut [u8], offset: usize, value: i32) {
    params[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn patch_u32(params: &mut [u8], offset: usize, value: u32) {
    params[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// One edit of one pre-colour step: two parameter blobs that differ, both
/// enabled, both changing the picture.
struct Step {
    operation: &'static str,
    first: Vec<u8>,
    second: Vec<u8>,
}

fn steps(history: &History) -> Vec<Step> {
    let mut steps = Vec::new();
    let default = |operation: &str| history.defaults(&Instance::base(operation)).unwrap().params;

    // Exposure: the module's own control, both directions.
    let mut first = default("exposure");
    let mut second = first.clone();
    patch_f32(&mut first, 8, 1.0);
    patch_f32(&mut second, 8, -1.0);
    steps.push(Step { operation: "exposure", first, second });

    // Tone equalizer: midtones up, then down.
    let mut first = default("toneequal");
    let mut second = first.clone();
    patch_f32(&mut first, 16, 1.5);
    patch_f32(&mut second, 16, -1.5);
    steps.push(Step { operation: "toneequal", first, second });

    // Profiled denoise: two strengths, both active.
    let mut first = default("denoiseprofile");
    let mut second = first.clone();
    patch_f32(&mut first, 4, 2.0); // nbhood
    patch_f32(&mut first, 8, 1.0); // strength
    patch_f32(&mut second, 4, 2.0);
    patch_f32(&mut second, 8, 0.25);
    steps.push(Step { operation: "denoiseprofile", first, second });

    // Dehaze: the strength that produced the reported +100 / -100 duplicate.
    let mut first = default("hazeremoval");
    let mut second = first.clone();
    patch_f32(&mut first, 0, 0.8);
    patch_f32(&mut first, 4, 0.5);
    patch_f32(&mut second, 0, -0.8);
    patch_f32(&mut second, 4, 0.5);
    steps.push(Step { operation: "hazeremoval", first, second });

    // Flip: a half turn against a clockwise quarter turn.
    let mut first = default("flip");
    let mut second = first.clone();
    patch_i32(&mut first, 0, lx_op_flip::orientation::ROTATE_180_DEG);
    patch_i32(&mut second, 0, lx_op_flip::orientation::ROTATE_CW_90_DEG);
    steps.push(Step { operation: "flip", first, second });

    // Crop: two boxes of different size.
    let mut first = default("crop");
    let mut second = first.clone();
    for (params, [left, top, right, bottom]) in [
        (&mut first, [0.05, 0.05, 0.95, 0.95]),
        (&mut second, [0.10, 0.10, 0.90, 0.90]),
    ] {
        patch_f32(params, 0, left);
        patch_f32(params, 4, top);
        patch_f32(params, 8, right);
        patch_f32(params, 12, bottom);
    }
    steps.push(Step { operation: "crop", first, second });

    // Diagonal-sensor rotation: one origin, two angles.
    let mut first = default("rotatepixels");
    let mut second = first.clone();
    for (params, angle) in [(&mut first, -45.0), (&mut second, -30.0)] {
        patch_u32(params, 0, 0);
        patch_u32(params, 4, 100);
        patch_f32(params, 8, angle);
    }
    steps.push(Step { operation: "rotatepixels", first, second });

    // Lens: full correction against the manual vignette alone. `has_been_set`
    // must be 1, otherwise the module rebuilds the parameters from the photo's
    // calibration and ignores both edits. The two differ by about a thousand
    // lanes at Fit, which is enough to prove the cache key.
    let mut first = default("lens");
    let mut second = first.clone();
    patch_i32(&mut first, 4, 7);
    patch_i32(&mut second, 4, 2);
    patch_i32(&mut first, 332, 1);
    patch_i32(&mut second, 332, 1);
    steps.push(Step { operation: "lens", first, second });

    steps
}

fn check(
    source: &RawSource,
    operation: &str,
    first: &History,
    second: &History,
    fit: Option<[u32; 2]>,
) {
    let a = render_develop(source, first, fit).unwrap_or_else(|error| panic!("{operation} A: {error}"));
    let b = render_develop(source, second, fit).unwrap_or_else(|error| panic!("{operation} B: {error}"));
    // Develop is the shipped picture bit for bit. Only Dehaze takes its light
    // from the exact percentiles, which the shipped selection can miss. The
    // app test `exact_dehaze_light_is_not_visible` bounds that difference.
    if operation != "hazeremoval" {
        for (develop, history) in [(&a, first), (&b, second)] {
            let shipped = render_stock(source, history, fit).unwrap();
            assert_eq!(digest(develop), digest(&shipped), "{operation}: Develop differs from the shipped render");
        }
    }
    assert!(
        digest(&a) != digest(&b),
        "{operation}: the two edits render the same picture, so the case proves nothing"
    );
    let mut cache = StockCache::default();
    let cached_a = render_stock_cached(&mut cache, source, first, fit)
        .unwrap_or_else(|error| panic!("{operation} A cached: {error}"));
    assert_eq!(
        digest(&a),
        digest(&cached_a),
        "{operation}: the first cached render differs from the uncached one"
    );
    let cached_b = render_stock_cached(&mut cache, source, second, fit)
        .unwrap_or_else(|error| panic!("{operation} B cached: {error}"));
    assert_eq!(
        digest(&b),
        digest(&cached_b),
        "{operation} is missing from the colour-in cache key: the second edit reused the first picture"
    );

    // The reverse order must be just as clean.
    let mut cache = StockCache::default();
    let cached_b = render_stock_cached(&mut cache, source, second, fit)
        .unwrap_or_else(|error| panic!("{operation} B cached first: {error}"));
    assert_eq!(digest(&b), digest(&cached_b), "{operation}: first render differs");
    let cached_a = render_stock_cached(&mut cache, source, first, fit)
        .unwrap_or_else(|error| panic!("{operation} A cached second: {error}"));
    assert_eq!(
        digest(&a),
        digest(&cached_a),
        "{operation}: stale picture on the way back"
    );
}

#[test]
fn every_pre_colour_step_invalidates_the_cached_picture() {
    let path = Path::new(NIKON);
    let before = file_hash(path);
    let source = source(NIKON);
    let base = base_history(&source);
    let mut checked = Vec::new();
    for step in steps(&base) {
        // The D750 carries no calibration data for this lens; the next test
        // runs that case on a photo the database matches.
        if step.operation == "lens" {
            continue;
        }
        let first = history(&source, with_params(&base, step.operation, step.first.clone()));
        let second = history(&source, with_params(&base, step.operation, step.second.clone()));
        check(&source, step.operation, &first, &second, FIT);
        checked.push(step.operation);
    }
    assert_eq!(
        checked,
        [
            "exposure",
            "toneequal",
            "denoiseprofile",
            "hazeremoval",
            "flip",
            "crop",
            "rotatepixels",
        ]
    );
    assert_eq!(before, file_hash(path), "source RAW changed");
}

/// The lens stage needs calibration data from the source, so it runs on a photo
/// whose camera and lens the fixture database matches.
#[test]
fn lens_edit_invalidates_the_cached_picture() {
    let path = Path::new(Z62);
    let before = file_hash(path);
    let mut source = source(Z62);
    source
        .load_lens(path, std::sync::Arc::new(lens_database()))
        .expect("lens data");
    assert!(
        source.metadata.lens_match.is_some(),
        "the fixture database must match the lens"
    );
    let base = base_history(&source);
    let step = steps(&base)
        .into_iter()
        .find(|step| step.operation == "lens")
        .expect("lens step");
    let first = history(&source, with_params(&base, "lens", step.first));
    let second = history(&source, with_params(&base, "lens", step.second));
    check(&source, "lens", &first, &second, FIT);
    assert_eq!(before, file_hash(path), "source RAW changed");
}

fn lens_database() -> lx_lensfun::Database {
    let mut database = lx_lensfun::Database::default();
    database
        .load_data(
            r#"<lensdatabase version="1">
      <mount><name>Nikon Z</name></mount>
      <camera><maker>NIKON CORPORATION</maker><model>NIKON Z 6_2</model><mount>Nikon Z</mount><cropfactor>1</cropfactor></camera>
      <lens><maker>Nikon</maker><model>NIKKOR Z 24-200mm f/4-6.3 VR</model><mount>Nikon Z</mount><cropfactor>1</cropfactor>
        <calibration>
          <distortion model="ptlens" focal="70" a="0.02" b="-0.03" c="0.01"/>
          <tca model="linear" focal="70" kr="1.004" kb="0.996"/>
          <vignetting model="pa" focal="70" aperture="6" distance="1000" k1="-0.2" k2="0.02" k3="-0.01"/>
        </calibration>
      </lens>
    </lensdatabase>"#,
        )
        .expect("lens database fixture");
    database
}
