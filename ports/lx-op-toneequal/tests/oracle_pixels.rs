//! Gate 2 for `lx-op-toneequal`: pixels, tolerance 0.
//!
//! # What the fixtures are
//!
//! Every capture is a direct `process()` call on a scratch pipe, so `roi_in == roi_out` (the
//! `input_desc` and `output_desc` in each JSON are the same size) and `self->dev->gui_attached` is
//! false, which takes the headless branch: a local luminance buffer, no cache, no mask display.
//! That is exactly what [`lx_op_toneequal::process`] implements.
//!
//! # The three things that make this comparable at all
//!
//! 1. **The radius comes from `modify_roi_in`, not from `commit_params`.** `commit_params` leaves
//!    it zero; the pipe stores the value `modify_roi_in` derives from `blending`, the piece's
//!    larger dimension and the ROI scale (`TE:1178-1193`). The captured piece carries the
//!    post-`modify_roi_in` radius, so the test sets it the same way from the case's own
//!    `full_buffer_wh` and `roi_scale`. P4-22 had to add that call to the harness for the same
//!    reason ("so the piece dumped is the one `process()` saw").
//! 2. **All five `details` values are live.** NONE, AVG_GUIDED, GUIDED, AVG_EIGF and EIGF each
//!    have captures, and `radius-and-iteration-extremes` exercises 20 iterations with
//!    `quantization 2`. Nothing is skipped.
//! 3. **An invalid estimator is a rejected input.** `none-and-luminance-estimators_method*` covers
//!    all seven; the JSON also has no case with `method` outside 0..6, which the port reports as
//!    `NotPorted` rather than evaluating.
//!
//! # Non-finite values
//!
//! `bad-feathering-zero` is a malformed-history hazard: `feathering = 0` makes `1/p` infinite, and
//! the source hands that to the filter as a regularisation term. P4-22 measured that the module
//! returns finite output rather than hanging, so the fixture exists. The test compares bit
//! patterns, so an `inf` or a `NaN` must land in the same lane with the same sign, not merely
//! "both non-finite".

mod common;

use common::*;
use lx_op_toneequal::{commit_params, modify_roi_in, process, Roi};

/// The committed piece for a capture, with the radius the pipe would have stored.
///
/// `full_buffer_wh` is the frame the capture's pipe used; `legacy-v1` is the migration probe and
/// does not record it, so the input's own dimensions stand in — which reproduces the radius its
/// captured piece carries (5 for a 257x4 buffer at `blending 5`).
fn piece(v: &lx_op_toneequal::Params, case: &serde_json::Value) -> lx_op_toneequal::Data {
    let mut d = commit_params(v);
    let (fw, fh) = match case["full_buffer_wh"].as_array() {
        Some(a) => (a[0].as_i64().unwrap(), a[1].as_i64().unwrap()),
        None => (width(case) as i64, height(case) as i64),
    };
    let scale = roi_scale(case);
    modify_roi_in(&mut d, (fw, fh), &Roi::new(0, 0, fw, fh, scale));
    d
}

/// Counts how a set of lanes differs: exact, ULP-bounded, or a bit-pattern change of a non-finite
/// value (which has no meaningful ULP distance).
#[derive(Default)]
struct Tally {
    exact: usize,
    ulp_le_1: usize,
    ulp_le_8: usize,
    ulp_gt_8: usize,
    nonfinite_mismatch: usize,
    max_ulp: i64,
    max_abs: f32,
    worst: Option<(usize, usize)>,
    first: Vec<String>,
}

impl Tally {
    fn add(&mut self, k: usize, c: usize, got: f32, want: f32) {
        if got.to_bits() == want.to_bits() {
            self.exact += 1;
            return;
        }
        if !got.is_finite() || !want.is_finite() {
            self.nonfinite_mismatch += 1;
            if self.first.len() < 6 {
                self.first.push(format!(
                    "pixel {k} channel {c}: actual={} expected={}",
                    bits(got),
                    bits(want)
                ));
            }
            return;
        }
        let u = ulp_delta(got, want).abs();
        let a = (got - want).abs();
        if u <= 1 {
            self.ulp_le_1 += 1;
        } else if u <= 8 {
            self.ulp_le_8 += 1;
        } else {
            self.ulp_gt_8 += 1;
        }
        if u > self.max_ulp || (u == self.max_ulp && a > self.max_abs) {
            self.max_ulp = u;
            self.max_abs = a;
            self.worst = Some((k, c));
        }
        if self.first.len() < 6 {
            self.first.push(format!(
                "pixel {k} channel {c}: actual={} expected={} ({u} ULP, |d|={a:.3e})",
                bits(got),
                bits(want)
            ));
        }
    }

    fn total(&self) -> usize {
        self.exact + self.ulp_le_1 + self.ulp_le_8 + self.ulp_gt_8 + self.nonfinite_mismatch
    }
}

#[test]
fn gate2_pixels_are_bit_exact() {
    let mut failures: Vec<String> = Vec::new();
    let mut rows = 0usize;
    let mut lanes = 0usize;
    let mut report = String::new();

    for path in fixture_files() {
        let v = load(&path);
        let name = stem(&path);
        let in_path = path.with_extension("in.f32");
        let out_path = path.with_extension("out.f32");
        if !in_path.exists() || !out_path.exists() {
            continue;
        }
        let (w, h) = (width(&v), height(&v));
        let npixels = w * h;
        let input = f32s(&in_path);
        let want = f32s(&out_path);
        assert_eq!(input.len(), npixels * 4, "{name}: input is RGBA");
        assert_eq!(want.len(), npixels * 4, "{name}: output is RGBA");

        let p = params_of(&v);
        let d = piece(&p, &v);
        let roi = roi(&v);
        let mut got = vec![0.0f32; npixels * 4];
        match process(&d, &input, &mut got, &roi) {
            Ok(()) => {}
            Err(e) => {
                failures.push(format!("{name}: process failed: {e}"));
                continue;
            }
        }

        let mut tally = Tally::default();
        for k in 0..npixels {
            for c in 0..4 {
                tally.add(k, c, got[k * 4 + c], want[k * 4 + c]);
            }
        }
        lanes += npixels * 4;
        rows += 1;

        // The oracle's own classification, for the residual report.
        let nonfinite = want.iter().filter(|x| !x.is_finite()).count();
        let zeros = want.iter().filter(|x| **x == 0.0).count();
        report.push_str(&format!(
            "  {name}: {}x{h} details {} method {} iterations {} radius {} | exact {} ulp<=1 {} \
             ulp<=8 {} ulp>8 {} nonfinite-mismatch {} | max {} ULP, |d| {:.3e}{}\n",
            w,
            d.details,
            d.method,
            d.iterations,
            d.radius,
            tally.exact,
            tally.ulp_le_1,
            tally.ulp_le_8,
            tally.ulp_gt_8,
            tally.nonfinite_mismatch,
            tally.max_ulp,
            tally.max_abs,
            match tally.worst {
                Some((k, c)) => format!(" at pixel {k} channel {c}"),
                None => String::new(),
            }
        ));
        report.push_str(&format!(
            "      oracle holds {nonfinite} non-finite and {zeros} zero lanes of {}\n",
            npixels * 4
        ));

        if tally.nonfinite_mismatch > 0 || tally.ulp_gt_8 > 0 || tally.ulp_le_8 > 0 || tally.ulp_le_1 > 0 {
            failures.push(format!("{name}:\n  {}", tally.first.join("\n  ")));
        }
        assert_eq!(
            tally.total(),
            npixels * 4,
            "{name}: the tally did not cover every lane"
        );
    }

    assert_eq!(rows, 22, "gate 2 fixture set changed");
    println!("gate 2: {rows} captures, {lanes} RGBA lanes, tolerance 0");
    print!("{report}");
    assert!(failures.is_empty(), "pixel mismatches:\n{}", failures.join("\n"));
}

#[test]
fn the_tile_capture_is_the_full_frame_rectangle() {
    // `roi-tile-seam` stores the whole 129x65 frame plus the 32x16 rectangle at (33, 19) cut from
    // it. Verifying the crop against the oracle's own full-frame output is what makes the
    // rectangle's coordinates trustworthy for a caller that wants to compare a tile.
    let path = fixture_files().into_iter().find(|p| stem(p) == "roi-tile-seam").expect("roi-tile-seam");
    let v = load(&path);
    let (w, h) = (width(&v), height(&v));
    let frame = f32s(&path.with_extension("out.f32"));
    let tile = f32s(&path.with_extension("out.tile.f32"));
    let t = &v["tile"];
    let (tx, ty) = (t["x"].as_u64().unwrap() as usize, t["y"].as_u64().unwrap() as usize);
    // The capture spells the rectangle `w`/`h` (`plan.rs`'s `$tile` shape).
    let (tw, th) = (t["w"].as_u64().unwrap() as usize, t["h"].as_u64().unwrap() as usize);
    assert_eq!(tile.len(), tw * th * 4, "tile length");
    for j in 0..th {
        for i in 0..tw {
            for c in 0..4 {
                let src = frame[((ty + j) * w + (tx + i)) * 4 + c];
                let dst = tile[(j * tw + i) * 4 + c];
                assert_eq!(
                    src.to_bits(),
                    dst.to_bits(),
                    "tile ({i},{j}) channel {c} is not the frame at ({},{})",
                    tx + i,
                    ty + j
                );
            }
        }
    }
    // And the port reproduces the frame the tile was cut from.
    let p = params_of(&v);
    let d = piece(&p, &v);
    let input = f32s(&path.with_extension("in.f32"));
    let mut got = vec![0.0f32; w * h * 4];
    process(&d, &input, &mut got, &roi(&v)).expect("process");
    let differing = frame.iter().zip(&got).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
    assert_eq!(differing, 0, "{differing} of {} frame lanes differ", frame.len());

    // The halo runs in `seam_runs` are *not* reproducible: the capture stored only the full-frame
    // input, and each halo run was handed a different window (whose pixels were never saved), so
    // its input cannot be reconstructed. Their measured deltas against this frame are the
    // oracle's, and the port has nothing to compare them with.
    let runs = v["seam_runs"].as_array().expect("seam_runs");
    assert_eq!(runs.len(), 12, "12 halo runs recorded");
    let bitwise = runs.iter().filter(|r| r["rgb_bitwise_equal"].as_bool().unwrap_or(false)).count();
    assert_eq!(bitwise, 0, "the capture recorded no bitwise-equal halo run");
    println!(
        "tile: the 32x16 rectangle at (33,19) is bit exact inside the {w}x{h} frame, and the \
         port reproduces that frame; {} halo runs recorded, {bitwise} bitwise equal",
        runs.len()
    );
}

#[test]
fn the_seam_hazard_is_structural_not_a_port_defect() {
    // `modify_roi_in` derives the radius from the piece's *own* dimensions, so a window and the
    // full frame filter at different radii even with an unbounded halo. This test states that
    // from the geometry alone, so the record in the result file has a check behind it.
    let mut d = lx_op_toneequal::Data::zeroed();
    d.blending = 0.1; // `roi-tile-seam`'s `blending 10` is committed as 0.1
    let full = Roi::new(0, 0, 129, 65, 1.0);
    modify_roi_in(&mut d, (129, 65), &full);
    let full_radius = d.radius;
    modify_roi_in(&mut d, (48, 32), &full);
    assert_ne!(
        full_radius, d.radius,
        "a 48x32 window must filter at a different radius than the 129x65 frame"
    );
    // With `blending = 0.1` the formula is `(0.1 * max_dim * scale - 1) / 2`, truncated.
    assert_eq!(full_radius, ((0.1f32 * 129.0 - 1.0) / 2.0) as i32);
    println!(
        "seam: full frame radius {full_radius}, a 48x32 window radius {} — the same pixel cannot \
         match, which is what the capture measured",
        d.radius
    );
}
