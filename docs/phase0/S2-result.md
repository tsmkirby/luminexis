# S2 — ChromaScope core slice in Rust

## Status

The offline release suite is not yet fully green. The wheel builder now decodes the float64 HSV samples in float64 and rounds the decoded result to float32 before multiplying by the float64 sRGB matrix, as ChromaScope does. This reduced the astronaut histogram L1 from `4.681249e-4` to `1.955834e-5`, but the remaining wheel interpolation discrepancy still affects histogram bins. No tolerances or oracle fixtures were changed.

## Differential results

| Check | Tolerance | Latest observed result |
|---|---:|---:|
| sRGB decode, XYZ, OKLab | max abs `1e-5` | Pass |
| Wheel forward mapping | max abs `1e-5°` | Fail: `1.0681152e-4°` |
| Wheel round trip | max abs `0.01°` | Not reached by the failing assertion |
| Histogram L1 | `1e-6` | Fail: astronaut `1.955833815e-5`; earlier failure on synthetic random was `3.567239705e-4` |
| Fit score / rotation | `0.05` / `0.5°` | Not confirmed: histogram assertion stops the integration test first |
| LUT apply | max abs `1/255` | Pass |

The latest `cargo test --release --offline` run had two passing and two failing integration tests. The wheel test failed at the forward mapping assertion; the histogram/fit test failed on astronaut before checking fit scores and rotations.

## Bugs found and reference evidence

- **XYZ matrix constants:** the original Rust constants were the commonly quoted sRGB matrix. ChromaScope derives its matrix from rounded xy primaries and D65; replacing the constants with that derivation made the colour-transform oracle pass.
- **Wheel HSV input precision:** ChromaScope calls `colorsys.hsv_to_rgb(w / 360, 1, 1)` in float64. Its `srgb_decode` returns float32, after which multiplication by `SRGB_TO_XYZ.T` occurs in float64 and `xyz_to_oklab` casts XYZ to float32. The initial Rust builder decoded already-rounded float32 RGB. It now keeps HSV/RGB and decoding in float64, rounds the decoded channels to float32, and performs the matrix product in float64. The histogram discrepancy improved substantially, but still exceeds tolerance.
- **Wheel table precision:** ChromaScope unwraps the float32 hue array, takes its cumulative maximum, adds the `1e-9` ramp, and uses periodic `np.interp`. The Rust forward mapping still differs by `1.0681e-4°` against the tightened `1e-5°` bound. The round-trip assertion was not reached; exact parity of the generated table/interpolation remains unresolved.
- **Histogram lookup:** ChromaScope builds `_WHEEL_LUT` by mapping `np.arange(0, 360.01, 0.01)`, unwrapping in radians, and casting to float32. The Rust histogram mirrors the 0.01° float32 lookup and blue-fold exact-map window. The remaining astronaut L1 is `1.9558e-5`, and the synthetic-random case previously measured `3.5672e-4`; both exceed `1e-6`.
- **LUT layout and interpolation:** reference storage is a `[R,G,B,3]` NumPy cube. Rust uses the same axis order and now includes the reference's gamut handling, chroma reduction, restored OKLab L, and identity path. LUT oracle passes at `1/255`.
- **Fit parity:** fit score and rotation tolerances remain unchanged (`0.05` and `0.5°`), but the current test fails on histogram validation first, so their final parity has not been established.

## Port size

The Rust source is currently 278 lines across `src/colour.rs`, `wheel.rs`, `histogram.rs`, `harmony.rs`, `lut.rs`, and `lib.rs`. Python timing remains unmeasured because no Python launcher or installed Python runtime is available in this environment.

## Verified outcome (Opus, 2026-12-13, after four Luna rounds)

| Check | Tolerance | Result |
|---|---:|---|
| sRGB / XYZ / OKLab | 1e-5 | **pass** |
| LUT apply, 2 looks × 2 strengths | 1/255 | **pass** |
| Six relationship fits, 3 images (`fits_match_oracle_independently`) | score 0.05, rotation 0.5° | **pass**: worst score diff 0.00031, rotation exact |
| Wheel table | 1e-5° (tightened by Opus from 0.01°) | fail: 1.07e-4° |
| Histogram L1 | 1e-6 | fail: 2.0e-5 (was 4.7e-4) |

**Diagnosis.** I measured the Python reference itself:
- a 1-ulp float32 nudge of a/b gives histogram L1 9.7e-5;
- a 1e-4° shift of the wheel table gives L1 1.2e-4.

So the residuals are float32 evaluation-order detail near the blue fold, where the wheel table is nearly flat (NumPy's
f32 matmul order and the degrees conversion). They are not logic errors. Bit-exact reproduction would require
emulating NumPy's float32 kernel order. The strict checks are left failing and documented, not loosened.

**Bugs the oracle caught that a careful translation missed:**
1. sRGB matrix constants;
2. wheel table construction;
3. missing out-of-gamut chroma bisection in the LUT;
4. missing identity fast path;
5. float32 vs float64 precision in the LUT kernel;
6. wheel precision too coarse for the histogram (found by tightening the wheel tolerance).

**Lessons for the method:**
- A differential test is only as good as its tolerance.
- Tolerances must come from measuring the oracle's own sensitivity, not from intuition.
- The port is about 425 lines of Rust for this slice.
