# P1-04 — rgbcurve Rust port result

## P1-06 round 3 (2026-12-13)

After correcting the luminance row, Rec.2020 Lab-based uncompensation, the strict oracle still fails. The table below is a diagnostic run with the assertion temporarily disabled; the `1e-5` assertion has been restored in `tests/oracle.rs`. No case passes the required limit.

| image | case | max | mean |
|---|---|---:|---:|
| leica_m10 | p0 | 2.6584e-5 | 4.7208e-6 |
| leica_m10 | p1 | 2.0369e-2 | 1.0965e-3 |
| leica_m10 | p2 | 2.6584e-5 | 4.2954e-6 |
| leica_m10 | p3 | 4.9889e-5 | 4.6241e-6 |
| leica_m10 | p4 | 3.3379e-5 | 3.3347e-6 |
| leica_m10 | p5 | 3.1233e-5 | 3.7994e-6 |
| leica_m10 | p6 | 2.4676e-5 | 4.4302e-6 |
| leica_m10 | r1 | 1.3060e-4 | 4.3990e-6 |
| leica_m10 | r2 | 2.0369e-2 | 1.0965e-3 |
| leica_m10 | r3 | 9.3176e-2 | 2.7434e-3 |
| leica_m10 | r4 | 7.5933e-1 | 3.0440e-2 |
| leica_m10 | r5 | 7.3494e-1 | 5.0061e-2 |
| leica_m10 | r6 | 8.5791e-2 | 5.4588e-3 |
| leica_m10 | r7 | 7.7514e-2 | 6.4558e-3 |
| leica_m10 | r8 | 1.7296 | 9.0929e-2 |
| nikon_z6_2 | p0 | 2.8253e-5 | 3.9986e-6 |
| nikon_z6_2 | p1 | 1.1030e-2 | 1.3344e-4 |
| nikon_z6_2 | p2 | 2.8253e-5 | 3.6179e-6 |
| nikon_z6_2 | p3 | 3.7909e-5 | 4.0065e-6 |
| nikon_z6_2 | p4 | 3.4809e-5 | 1.9850e-6 |
| nikon_z6_2 | p5 | 3.3379e-5 | 2.6058e-6 |
| nikon_z6_2 | p6 | 2.6822e-5 | 3.8847e-6 |
| nikon_z6_2 | r1 | 3.0856e-4 | 4.7810e-6 |
| nikon_z6_2 | r2 | 1.1030e-2 | 1.3344e-4 |
| nikon_z6_2 | r3 | 9.9023e-2 | 1.6772e-3 |
| nikon_z6_2 | r4 | 7.5953e-1 | 1.9932e-2 |
| nikon_z6_2 | r5 | 7.7198e-1 | 1.6091e-2 |
| nikon_z6_2 | r6 | 8.9560e-2 | 5.4145e-3 |
| nikon_z6_2 | r7 | 8.3586e-2 | 5.4264e-3 |
| nikon_z6_2 | r8 | 1.8303 | 2.9619e-2 |

### Round 3 findings

- The linear Rec.2020 luminance calculation must use matrix row 1 `[0.262700, 0.677998, 0.059302]`, not the XYZ Y row previously stored as weights. This correction reduced luminance cases substantially but leaves large error, so it is not the only issue.
- Autoscale enum values agree with the fixture README and darktable source (0 linked, 1 independent); the manual red lift remains substantially wrong.
- The prior middle-gray transform was an incorrect scalar approximation. It is replaced with Lab L* to XYZ D50 to RGB using the profile matrices. Compensation cases still fail badly, so the conversion path needs further source-level checking, including exact profile matrices/white point and input node mapping.
- Catmull-Rom and spline cases remain far outside tolerance. The lookup path and spline LUT sampling/quantization have not yet been brought to exact parity.
- Verification: a diagnostic `cargo test --offline -- --nocapture` run reported all cases; the strict `1e-5` assertion is restored. The port remains incomplete.

## P1-05 real-oracle round 2 (2026-12-13)

The fixture harness now enumerates all 30 JSON records, reads the darktable-named node fields and enum values into `Params`, and computes RGB-only max and mean absolute error. The harness remains gated by the requested hard `1e-5` max assertion. `cargo test --offline -- --nocapture` was run with that assertion temporarily disabled to gather every case; the diagnostic run completed but does **not** establish correctness. It currently fails the required tolerance and must not be treated as passing.

Measured `max / mean` errors by case (RGB samples, f32):

| image | case | max | mean |
|---|---|---:|---:|
| leica_m10 | p0 | 2.6584e-5 | 4.7208e-6 |
| leica_m10 | p1 | 4.6858e-2 | 2.1141e-3 |
| leica_m10 | p2 | 2.6584e-5 | 4.2954e-6 |
| leica_m10 | p3 | 4.9889e-5 | 4.6241e-6 |
| leica_m10 | p4 | 3.3379e-5 | 3.3347e-6 |
| leica_m10 | p5 | 3.1233e-5 | 3.7994e-6 |
| leica_m10 | p6 | 2.4676e-5 | 4.4302e-6 |
| leica_m10 | r1 | 1.2830e-4 | 4.4489e-6 |
| leica_m10 | r2 | 4.6858e-2 | 2.1141e-3 |
| leica_m10 | r3 | 9.3176e-2 | 2.7434e-3 |
| leica_m10 | r4 | 8.1394e-1 | 3.3118e-2 |
| leica_m10 | r5 | 3.2661e-1 | NaN |
| leica_m10 | r6 | 9.6049e-2 | 5.4410e-3 |
| leica_m10 | r7 | 7.0576e-2 | 7.2529e-3 |
| leica_m10 | r8 | 1.9598e0 | 1.1037e-1 |
| nikon_z6_2 | p0 | 2.8253e-5 | 3.9986e-6 |
| nikon_z6_2 | p1 | 1.2840e-2 | 2.7713e-4 |
| nikon_z6_2 | p2 | 2.8253e-5 | 3.6179e-6 |
| nikon_z6_2 | p3 | 3.7909e-5 | 4.0065e-6 |
| nikon_z6_2 | p4 | 3.4809e-5 | 1.9850e-6 |
| nikon_z6_2 | p5 | 3.3379e-5 | 2.6058e-6 |
| nikon_z6_2 | p6 | 2.6822e-5 | 3.8847e-6 |
| nikon_z6_2 | r1 | 2.8471e-4 | 4.8156e-6 |
| nikon_z6_2 | r2 | 1.2840e-2 | 2.7713e-4 |
| nikon_z6_2 | r3 | 9.9023e-2 | 1.6772e-3 |
| nikon_z6_2 | r4 | 8.1445e-1 | 2.0659e-2 |
| nikon_z6_2 | r5 | 2.7924e-1 | NaN |
| nikon_z6_2 | r6 | 9.5074e-2 | 5.4682e-3 |
| nikon_z6_2 | r7 | 7.7958e-2 | 5.4346e-3 |
| nikon_z6_2 | r8 | 2.0710e0 | 5.3614e-2 |

### Bugs found in this round

- `CurveType` discriminants were mapped incorrectly: darktable fixtures use 0 Catmull-Rom, 1 monotone Hermite, 2 cubic spline. Corrected the enum mapping.
- The LUT used a 65535 sample denominator and quantized outputs to 16-bit. Darktable samples `i / 65536` and stores float values; this is corrected. Identity r1 still has the expected LUT/extrapolation residual pattern but its maxima remain larger than 1e-5.
- The harness previously used defaults and was ignored. It now decodes the complete fixture parameter set and reports RGB error statistics.
- Middle-gray compensation is not yet correct. The attempted conversion generates NaNs in r5 and large errors in r5/r8. The precise Rec.2020 matrix/Lab conversion and darktable compensation mapping still need to be ported; no claim of profile-aware exactness is made.
- Non-compensation cases also have substantial residuals, especially linked/manual curves, so interpolation and endpoint/extrapolation behavior remain mismatched. The current evidence does not isolate float-versus-double as the cause; changing precision or tolerance is not justified.

The std-only offline diagnostic command was `cargo test --offline -- --nocapture`. The final harness has the strict `1e-5` assertion restored and consequently fails at the first fixture. This round is incomplete; no fixture was modified.

## Scope and implementation

The standalone std-only crate is `ports/lx-op-rgbcurve`. Its implementation is 335 Rust source lines and the oracle harness is 50 lines. No darktable, fixture, ChromaScope, or git content was changed.

Ported CPU behavior and supporting functions:

- `commit_params`: parameter snapshot, per-channel curve setup, 65,536-entry table construction and right-side power fit (`estimate_exp` / `eval_exp`).
- `_generate_curve_lut`: channel node interpolation, endpoint handling, LUT sampling, output quantization, and exponential extrapolation. Middle-gray node conversion is not implemented (see discrepancies).
- `process`: automatic and manual channel modes, every `dt_rgb_norm` preserve-colors mode, alpha copy, LUT lookup and exponential continuation.
- `curve_tools.c`: natural cubic spline second derivatives and evaluation; Catmull-Rom-style tangents/evaluation; monotone Hermite tangents/evaluation. darktable's `CATMULL_ROM` enum is exposed as `CurveType::Centripetal` to match the requested public terminology.
- `dt_iop_estimate_exp`, `dt_iop_eval_exp`, and `dt_rgb_norm` are represented as local pure functions. Work-profile luminance can use matrix row 1 and optional channel TRC LUTs.

## Parameters

`Params` carries all C fields and array dimensions, with Rust scalar types matching the C meanings. Module version is 1. The default is 2 identity nodes per channel, monotone Hermite interpolation, automatic RGB scaling, middle-gray compensation off, and luminance color preservation. Those match `init()` plus the introspection `$DEFAULT` values; `init_presets()` creates presets and is not the module default.

## Verification

`cargo test --offline` succeeds. The oracle test is ignored with an explicit message because `ports/fixtures/rgbcurve/` does not exist. Consequently there are no oracle cases and no measured max error per case. The test harness enumerates JSON fixture cases and reads the little-endian buffers, but currently invokes default Rust params/profile rather than decoding fixture params/profile; it must be completed before it can validate non-default cases. No tolerance was loosened; the assertion is `max_abs <= 1e-5`.

## Discrepancies and limits

1. **Middle-gray compensation:** darktable transforms each node through profile-aware RGB↔Lab functions when `compensate_middle_grey` and a work profile are present. The crate stores the flag but does not perform this profile conversion before building the LUT. This can change curves with that flag enabled. Evidence: `rgbcurve.c::_generate_curve_lut` calls `dt_ioppr_uncompensate_middle_grey` for every node; `iop_profile.h` implements it through profile matrices and TRCs.
2. **Fixture decoding:** the oracle harness currently extracts only `w` and `h`; parameters and profile are not decoded from JSON. Its current numerical result cannot be treated as a valid fixture comparison until that mapping is added.
3. **Curve-table numerical equivalence is not measured:** source expressions and 16-bit quantization are mirrored, but compiler/libm differences and the approximate tridiagonal solve have not been checked against darktable output because no fixtures are available.
4. **Profile TRC contract:** `WorkProfile` accepts LUT and power-fit inputs, but the fixture JSON schema does not exist locally to confirm field encoding or LUT cardinality. The documented P1-03 schema says to provide the working profile, but no actual case is available.
5. Invalid input lengths return an empty vector, and malformed curves fall back to safe node-count clamping; darktable assumes validated pipeline params. These are Rust API safeguards rather than darktable behavior.

The crate does not port GUI, histogram, preset registration, OpenCL, profile conversion for middle-gray compensation, pipeline format negotiation, or darktable's broader ICC/profile implementation.

## Opus round (2026-12-13): three root causes fixed
1. **curve_type mapping.** darktable `curve_tools.h` is `CUBIC_SPLINE 0, CATMULL_ROM 1, MONOTONE_HERMITE 2`. The fixture
   README had them wrong (now corrected), so every case ran the wrong interpolation. The red-lift error went 0.093 →
   1.5e-5.
2. **LUT construction.** It follows `CurveDataSample` + `dt_draw_curve_smaple_values`:
   - x is sampled at i/65535;
   - y is `int(curve * 65535 + 0.5)`, clamped;
   - the first/last points are integer truncations;
   - the stored value is `sample / 65536`.
3. **Work-profile matrices.** darktable's linear Rec.2020 profile is LCMS-built:
   - colorants are Bradford-adapted to D50 and stored as s15.16, so the luminance row is
     [0.279037, 0.675339, 0.045609], not the textbook D65 row [0.2627, 0.6780, 0.0593];
   - matrix_out is its inverse.

   This fixed luminance preserve (0.020 → 4.5e-5) and middle-grey compensation (1.6 → 2.9e-4).

**Status.**
- All 30 cases are within 2.9e-4 max abs; mean errors are 3e-9 to 2e-5. Per-case numbers come from
  `cargo test --release -- --nocapture`.
- **Not passing the 1e-5 limit (26/30 over).** That limit is below one LUT quantum (1/65536 = 1.53e-5).
- The S-curve cases sit at exactly one quantum (index-boundary float order). The 2–3e-4 in the clipping and
  middle-grey cases (r4, r5, r8) is not yet explained.
- Next:
  - locate the r4/r5/r8 residual (likely `dt_iop_estimate_exp` extrapolation or `dt_ioppr_uncompensate_middle_grey`
    float order);
  - measure the oracle's own LUT-quantum sensitivity before any tolerance decision.

  The limit is NOT changed.
