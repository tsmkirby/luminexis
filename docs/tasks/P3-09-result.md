# P3-09 result

`lx-chroma` implements the D65 colour core, standard wheel, and hue/chroma measurement of a linear Rec.2020 preview. The crate uses std and serde. It computes its wheel in Rust, and Python is required only to regenerate differential test fixtures.

## API

- `analyse_rgb(&[[f32; 3]])` and `analyse_rgba(&[[f32; 4]])` return `Result<Analysis, AnalysisError>`. Supply row-major linear Rec.2020. The RGBA entry point ignores alpha. For the app's validated flat RGBA buffer, use `image.data.as_chunks::<4>()` and pass the pixel slice without copying. Negative and above-white channels pass through the colour transforms. Non-finite colour reports the flat pixel index. Empty input yields zero distributions and an absent circular mean.
- `analysis::analyse_xyz` accepts an iterator of linear D65 XYZ triples. This also lets the differential tests measure the colour core independently of the preview matrix.
- `Analysis` includes 72 chroma-weighted OKLab hue bins, 64 chroma count bins, 360 exact wheel weight and count bins, and 360 normalized probe bins with the oracle lookup and blue-fold correction. The weighted cloud has one point per chromatic preview pixel in input order. Each point exposes the source index, wheel hue, OKLab lightness, chroma and weight. Cloud and wheel weights use the same `C >= 0.03` gate. Channel distributions, circular statistics, tonal colouration, neutral cast, and the out-of-sRGB fraction are also available.
- `colour` exposes signed sRGB transfer, linear sRGB/Rec.2020 ↔ XYZ, XYZ ↔ OKLab, Rec.2020 ↔ OKLab, XYZ → CIELab with a caller-specified white, Y → L*, OKLab → OKLCh, and weighted circular mean. Wheel functions are also available at crate root. `rules` exposes three numerical colour verification helpers.

Rec.2020 uses the BT.2020 xy primaries normalized with ChromaScope's `rgb_to_xyz_matrix` convention and rounded D65 XYZ. This is the explicit preview boundary since ChromaScope ingests into XYZ.

## Python mapping

- `color.rgb_to_xyz_matrix` → `colour::rgb_to_xyz_matrix`. The derived sRGB matrices are exposed through `linear_srgb_to_xyz` and `xyz_to_linear_srgb`. The preview path uses `linear_rec2020_to_xyz` and `xyz_to_linear_rec2020`.
- `color.srgb_decode`, `srgb_encode`, `xyz_to_oklab`, `oklab_to_xyz`, `lab_to_lch`, `xyz_to_cielab`, `y_to_lstar`, and `circular_mean_deg` → the same names in `colour`. Undefined circular hue is represented by `None`. Python's `_lab_f` → the private `colour::lab_f`.
- `color.wheel._build` → `wheel::Wheel::build`. `wheel_to_oklab`, `oklab_to_wheel`, `wheel_name`, and `ang_diff` retain their names.
- `analysis.hues._anchor_hue` and the midpoint boundaries → `colour::anchor_srgb_to_oklab` and `analysis::CHANNEL_BOUNDARIES`. `hue_channel_index` and `hue_channel` retain their names in `analysis`.
- `analysis.color.compute` → colour metrics and `Tint` fields returned by `analysis::analyse_xyz`. `analysis.color.cast_direction` → `analysis::cast_direction`.
- The hue, chroma, and wheel outputs of `analysis.scopes.compute` → corresponding histogram fields in `Analysis`. The cloud exposes the same per-pixel wheel samples with chroma weight, before binning.
- `harmony.probe._interpolate_wheel`, `_chromatic_bins`, and `_finish_histogram` → `wheel::probe_wheel` and probe binning and normalization within `analysis::analyse_xyz`. The crate works on the supplied preview size.
- `advisor.rules.lstar_to_y` and `ev_between` retain their names. `oklab_hue_to_editor_hue` → `rules::oklab_hue_to_hsv`, with explicit lightness and chroma. These are numerical helpers.

The live cloud uses every chromatic pixel in the preview and preserves its input index. ChromaScope's harmony-exploration cloud has a separate seeded sampling policy and annotates points with harmony-node assignments. Slice 1 uses the scope's chroma weights and leaves selection of a display sample to the caller.

## Numerical residuals

S2 reported `1.07e-4°` wheel drift and approximately `2.0e-5` astronaut probe-histogram L1. The NumPy wheel decodes HSV samples after conversion to float32, then multiplies by the float64 sRGB matrix. The spike decoded in float64 before rounding, used unfused OKLab dot products, and used a degrees factor rounded from the float64 ratio. The port uses float32 transfer, fused accumulation for the image matrix path, the NumPy float32 degree/radian constants, and float32 unwrap followed by the float64 monotone ramp and periodic interpolation. The hue-channel anchors use the unfused single-vector matrix order. [NumPy degree conversion](https://raw.githubusercontent.com/numpy/numpy/main/numpy/_core/src/npymath/npy_math_internal.h.src) · [NumPy matrix dispatch](https://raw.githubusercontent.com/numpy/numpy/main/numpy/_core/src/umath/matmul.c.src)

A PowerShell/.NET arithmetic probe using the Windows UCRT float32 math functions reproduced the archived S2 results as stored. It matched both OKLab axes and the OKLCh angle on all 10,010 archived colour vectors. All 360 wheel-forward samples and 10,010 wheel-inverse samples matched at the archive's float32 storage precision. Probe histogram L1 was `1.8354013e-8` for astronaut, `2.27345053e-8` for synthetic random, and `1.92177578e-8` for synthetic bands. Using float64 wheel transfer in the same probe reproduced the old forward residual of `1.068115234375e-4°`.

The sandbox run did not execute Python or Cargo. The new full-precision wheel and preview test residuals remain to be measured on the host. The tests retain the `1e-5°` wheel mapping and `1e-6` normalized histogram L1 targets. They also print cloud wheel-angle residuals end to end. The cloud test measures hue in OKLab to account for the inversion of the nearly flat blue segment, while the wheel test exercises the fold with full-precision oracle inputs.

## DeepSeek commands

Run in PowerShell. The exporter reads every image through ChromaScope ingest with an 80-pixel maximum edge on the photographic cases. It uses the bundled astronaut image and two Nikon files in the local corpus, checks source hashes before and after ingest, and writes the generated JSON only under the crate's `tests/fixtures`. The generated fixtures include ramps, patches, gray, a blue-fold sweep, a seeded random preview, the three ingested previews, and dedicated core/wheel cases.

```powershell
Set-Location C:\Dev\LUMINEXIS
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
& 'C:\Dev\ChromaScope\.venv\Scripts\python.exe' -B .\tools\chroma_oracle\export.py --oracle-root 'C:\Dev\ChromaScope' --corpus-root 'C:\Dev\LUMINEXIS_data\corpus'
if ($LASTEXITCODE -ne 0) { throw 'Oracle export failed' }

cargo test --manifest-path .\luminexis\Cargo.toml --locked --release -p lx-chroma -- --nocapture
$previewExit = $LASTEXITCODE

$env:LX_CHROMA_S2_FIXTURES = (Resolve-Path .\spikes\s2_chroma_rs\fixtures).Path
cargo test --manifest-path .\luminexis\Cargo.toml --locked --release -p lx-chroma --test oracle archived_s2 -- --ignored --nocapture
$s2Exit = $LASTEXITCODE
if ($previewExit -ne 0 -or $s2Exit -ne 0) { throw 'lx-chroma differential checks failed' }
```

## Expected risks

- Bin boundaries are discrete. Another libm, BLAS dispatch or NumPy version can change a float32 hue by one ulp, and the fold can magnify it on the standard wheel. The full-precision wheel tests isolate interpolation, and the preview tests print both Rec.2020 and XYZ histogram residuals to locate upstream differences.
- The supplied RGB space, preview scale, and orientation determine the measurements. The RAW fixture path exercises ChromaScope/LibRaw ingest and then re-encodes its XYZ into linear Rec.2020. Different LibRaw versions can change those generated inputs.
- Analysis retains the whole chromatic cloud and sorts chroma values for quantiles. CPU time and memory therefore grow with preview size. The app can supply the preview resolution it intends to display.
