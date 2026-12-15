# P4-19 — colorin matrix path

**Status: matrix path bit-exact.** `ports/lx-op-colorin` is a native Rust port of darktable 5.6.2 colorin's matrix kernels (fast path, proper/nonlinear LUT, blue mapping, gamut clip). Commit colourants are derived in Rust. The lcms2 pixel fallback (`process_lcms2_*`) is not ported.

`cargo test --release -- --test-threads=1 --nocapture` from `ports/lx-op-colorin` passed: 4 gate-1 tests, 9 pixel/timing tests.

## Gate 1 — commit matrices

Colourants are bit-exact with the fixtures for the Nikon Z 9 standard matrix (LibRaw / cameras.xml integers ÷ 10000), the Leica M10 embedded D65 matrix (DNG ColorMatrix2 ÷ 4096), the synthetic extreme matrix, and the built-in sRGB and linear Rec.709 colourants (shared `c00 = 0x3edf4039`).

The derivation that matches both those fixtures and `dt_colorspaces_create_xyzimatrix_profile` in the installed `libdarktable.dll` is:

- `mat3inv` as the DLL emits it: scalar `mulss`/`subss`/`addss`, no FMA, determinant `(t21 + t31) + A11*c11`, reciprocal a float `divss` of `1.0`. The C source writes `1.0 / (double)det`; `-ffast-math` compiled that to a float divide.
- Chromaticity `(im[k] + im[3+k]) + im[6+k]`.
- Bradford adaptation to D50 in f64, then a float cast of the unquantized doubles. In-memory `cmsReadTag` of a just-created profile is not s15.16-quantized; quantizing made the match worse.

**Native Rust, not the lcms2 crate.** The same Bradford port matches the DLL and the Nikon, Leica, and synthetic fixtures, so the crate was not linked. Per-pixel loops are native Rust and call UCRT `cbrtf`, `pow`, `powf`, `logf`, `exp2f`, `fminf`, `fmaxf`.

**Canon EOS R6 residual (derivation only).** Calling the installed export on the LibRaw R6 integers does not reproduce the captured `cmatrix`. Four elements differ:

| element | fixture | installed DLL (what the port returns) |
|---|---|---|
| `[0][2]` | `0x3db99480` | `0x3db99482` |
| `[1][0]` | `0x3e853d4f` | `0x3e853d4d` |
| `[1][1]` | `0x3f760969` | `0x3f76096a` |
| `[2][0]` | `0x3c05ec15` | `0x3c05ebfd` |

A separate gcc `-O3 -ffast-math` rebuild of only the chromaticity loop reproduces the fixture and breaks Nikon. The port follows the installed DLL. The Canon pixel test overwrites `cmatrix` with the committed fixture matrix, so the kernel is checked against the matrix colorin stored. Those pixels are bit-exact. No LibRaw table entry (598 matrices) produces the fixture through the real export.

`camera_to_lab()` is the 3×3 of `cmatrix`. `camera_to_working()` is `mat3SSEinv(work colourants) * cmatrix`.

## Gate 2 — pixels

Tolerance 0 on every captured matrix-path case that has a commit payload:

- Nikon Z 9 fast path (exposure + late correction)
- Leica M10 embedded-matrix fast path (exposure + late correction)
- Canon R6 blue mapping, committed fixture matrix (exposure, no late correction)
- Leica M10 sRGB blue-mapping thresholds (exposure, LUT, blue mapping)
- Synthetic fast path, blue mapping, Lab copy, legacy Lab copy, linear Rec.709 fallback, sRGB proper, and the normalize modes

`leica_m10__matrixless-lcms2-fallback` has `cmatrix[0][0] = 0x7fc00000` and takes `process_lcms2_*`. Not ported. `process` returns `false` and leaves the output untouched. `nikon_z_8__nikon-z8-he-status` has no commit hex.

**The corpus offset is exposure, applied before colorin.** Real-image `.in.f32` files are the demosaic output. Exposure sits between demosaic and colorin: `exposure = 0.7`, `black = -2^-12`, `scale = 1 / (exp2f(-0.7) - black)`, `colorin_in = (captured - black) * scale`. Synthetic fixtures (`in_margin = 0`, no window) are already colorin input. Fast path and proper then multiply by the late correction `(float)(D65_double / as_shot_double)`. Blue mapping ignores that correction. Nikon's float cast of D65 matches the fixture's output temperature bits. Leica fast-path pixels are bit-exact with this model, which is what pins it.

Other places the DLL does not follow the C source left-to-right, all matched rather than loosened:

- Lab D50 reciprocals and the linear-branch `1/116` are the constants in `libcolorin.dll` `.rdata` (`0x3f84c0a6`, `0x3f9b2b9b`, `0x3c0d3dcb`), not a runtime `divss`.
- Fast and proper kernels add `(G·col1 + R·col0) + B·col2`. Blue mapping with no gamut clip adds `(B·col2 + G·col1) + R·col0`. The clip into normalize space adds `R·col0 + (B·col2 + G·col1)`, then the Lab matrix uses the fast order.
- Blue-mapping gain is the folded constant `0.22` (`0x3e6147ae`) times `(YY+YY)`, not a separate `* 0.11` after dividing by `0.5`.
- The sRGB shaper is lcms2 2.20 `cmsEvalToneCurveFloat`: f64 `pow`, then cast to f32. The LUT abscissa is `k * (1/65535)`, the `-ffast-math` rewrite of `k / (LUT_SAMPLES - 1)`.

Threading is `lx_par::par_bands_mut` with group 4 and a 1024-group floor, the same pattern as the AgX port. Pixel tests passed with the default pool.

## Timing

Table B (`docs/bench/BASELINE.md`) records darktable colorin on the full-resolution M10 (5976×3984): OpenCL 18/18 ms, CPU 40/35 ms, best 18 ms.

This port, release, fast path, that pixel count, a uniform buffer rather than the M10 image, scalar UCRT `cbrtf`:

| threads | ms |
|---|---:|
| 1 (`LX_THREADS=1`) | 922.3 |
| pool (`LX_THREADS=0`) | 54.7 |

One release run. The pool is about 3.0× the OpenCL best and 1.4× the CPU p50. The kernel is the scalar Lab conversion, not darktable's SSE Lab kernel.

## Open items

- `process_lcms2_*` (matrix-less profiles, including the Leica matrixless fixture).
- Canon standard-matrix derivation: four elements differ between the captured commit and the installed DLL. The port matches the DLL. Pixels use the committed matrix.
- Nikon Z 8 fixture has no commit payload, so it was not an oracle.
- A SIMD Lab kernel would be the timing gap above. It is not required for the bit-exact gate.
