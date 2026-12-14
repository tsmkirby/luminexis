# S2, round 3 (Luna): close the last two failures

Status: colour and wheel pass. Two remain (run `cargo test --release --offline`):
1. **Histogram L1 4.7e-4.** In C:\Dev\ChromaScope\chromascope\harmony\probe.py (read-only), port exactly:
   - `_interpolate_wheel` (lines ~108-129), including the 0.01° float32 lookup table;
   - the blue-fold special case (`BLUE_ENVELOPE_OKLAB` from color/wheel.py line ~54, and `_FOLD_WINDOW = 0.03`),
     where hues within the window use the exact `oklab_to_wheel` instead of the table;
   - `_wheel_hues`, `_chromatic_bins` and `_finish_histogram`;
   - also how `ColourProbe` downsamples (`_downsample`) and computes OKLab (`_oklab`: float32 `xyz @ _M1T`, cbrt,
     `@ _M2T`).
2. **LUT apply max 0.0047 against 1/255 = 0.0039.** ChromaScope's apply kernel (chromascope/looks/cube.py,
   `_compile_kernels` → apply_flat, to_ok, from_ok, in_gamut) works in float64 with these matrices:
   - `_LIN_TO_LMS = OK_M1 @ SRGB_TO_XYZ` (float64);
   - `_LMS_TO_OK = OK_M2`;
   - `_OK_TO_LMS = inv(OK_M2)`;
   - `_LMS_TO_LIN = XYZ_TO_SRGB @ inv(OK_M1)`.

   It also uses a sign-preserving cbrt, clips the sRGB input to 0..1 before decoding, uses a 16-step chroma bisection
   with gamut tolerance 1e-7, and encodes with clipping. Match these in f64, using the same LUT index clamp:
   x >= 16 → r0 = 15, t = 1.

NEVER loosen a tolerance or touch the fixtures or the exporter. When everything passes, update
C:\Dev\LUMINEXIS\docs\phase0\S2-result.md: final errors, all bugs found and their causes, and the final LOC.
