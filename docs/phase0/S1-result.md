# S1 result: Rust RAW pipeline slice

Status: DONE. Code in `spikes/s1_raw_rs`. Checked 2026-12-13 on Windows 11, RTX 4090 (driver 610.88), 32 rayon threads.

## Stack (pinned)
rawler `=0.8.0` (LGPL-2.1), rayon 1.12.0, wgpu `=31.0.1`, pollster 0.4.0, bytemuck 1.25.2, Rust 1.100.1 (MSVC). Python only for the oracle and the comparison (numpy, tifffile).

## What was built
`cargo run --release -- render <raw> <outprefix> [x y w h]` and `-- bench <npy>`.

| Stage | Source | Status |
|---|---|---|
| Decode DNG and CR3 | rawler 0.8.0 | Both decode first time. CR3 did not fail. |
| rawprepare: black/white | `rawprepare.c` | Per-2x2-site black, one white level (from rawler). |
| White balance | `temperature.c` | As-shot coefficients from rawler, normalised to G=1. |
| Highlights | `highlights.c` "clip" mode (clip=1.0) | Port of **clip** only. darktable's default is "opposed" (not ported). |
| Demosaic | `demosaicing/rcd.c` | **RCD**, whole-image instead of 112 px tiles; same stencils and the same `idx/2` index compression. The outer 10 px use bilinear, where darktable uses PPG. |
| Exposure | `exposure.c` | +0.7 EV, black -0.000244140625, `(x-black)/(2^-ev-black)`, applied in camera space as in darktable. |
| colorin | `colorin.c` matrix path | Camera primaries from the normalised columns of inv(XYZ->CAM), white D65 (0.95045471, 1, 1.08905029), then to linear Rec.2020. Uses the D65 matrix from rawler. |
| Tone map | `sigmoid.c` per-channel, darktable defaults | Contrast 1.5, skew 0, white 100%, black 0.0152%, hue preservation 100%, insets, rotations and purity 0, base primaries = work profile. The `rgb_ratio` mode is not ported. |
| colorout | | Linear Rec.2020, and sRGB via a 3x3, clip, OETF. |
| GPU | WGSL compute shader | Exposure + sigmoid on linear Rec.2020. See below. |

LOC written: `pipeline.rs` 274, `gpu.rs` 157 (about 55 of them WGSL), `main.rs` 112 = **543 Rust**, plus 93 lines of Python harness (`oracle_run.py`, `compare.py`, `bins.py`).
CPU time at full res (5976x3984 Leica): decode 0.25 s, prep + RCD 0.39 s, exposure + colorin + sigmoid 0.09 s. Whole pipeline is about 0.75 s, against 6 s for darktable-cli (which includes process start and a TIFF write).

## Comparison method
Oracle: S3 `oracle.render(..., use_opencl=False)`, darktable 5.6.2, isolated config (workflow = scene-referred / sigmoid). Metric: ΔE_OK = Euclidean distance in OKLab, multiplied by 100 (so a just-noticeable difference is about 2). Both images are clipped to [0,1] and converted to OKLab from linear Rec.2020 (`rec2020_linear` TIFF) or from sRGB (`srgb16` TIFF, mine rounded to 16 bit). "Interior" drops a 16 px border.

The **stock** default render is not comparable stage by stage. darktable's default for a raw file turns on several modules that I did not port. I added a **pinned** XMP (`xmp/*_pinned.xmp`, built by `oracle_run.py`):
- `temperature` = as-shot coefficients, preset AS_SHOT (stock uses "as shot to reference" plus colour calibration);
- `highlights` = clip, clip 1.0 (stock = opposed);
- `channelmixerrgb` (colour calibration) **disabled** (stock: CAT16);
- `exposure` v7 explicit: +0.7 EV, black -0.000244140625, compensate-bias and compensate-hilite flags on, as the stock defaults;
- sigmoid, demosaic (RCD), colorin (standard matrix), colorout, flip, finalscale: darktable's auto-applied defaults, untouched.

For Canon an additional XMP, `canon_r6_pinned_nobias.xmp`, sets the exposure-bias compensation flag off (see below).

## Results (ΔE_OK x100; raw numbers in `compare_results.json`)

| Case | Space | Median | p95 | p99 | Max | Interior max |
|---|---|---|---|---|---|---|
| Leica M10, pinned | Rec.2020 linear | **0.121** | 0.243 | 0.252 | 17.0 | 1.27 |
| Leica M10, pinned | sRGB16 | 0.121 | 0.243 | 0.252 | 15.8 | 1.27 |
| Canon R6, pinned, bias comp off | Rec.2020 linear | **0.130** | 0.236 | 0.253 | 9.0 | 0.57 |
| Canon R6, pinned, bias comp off | sRGB16 | 0.130 | 0.236 | 0.253 | 9.0 | 0.57 |
| Canon R6, pinned (bias comp on, as darktable does) | Rec.2020 linear | 7.25 | 8.18 | 8.19 | 13.2 | 8.19 |
| **Leica M10, stock default** | Rec.2020 linear | 1.084 | 1.743 | 2.823 | 16.6 | 13.6 |
| **Canon R6, stock default** | Rec.2020 linear | 8.975 | 9.864 | 9.899 | 14.5 | 10.0 |

Only 4e-8 of interior pixels exceed ΔE 0.5 on the pinned renders; mean abs error in linear Rec.2020 is 1.9e-3 (Leica) and 9.5e-4 (Canon).

## Explanation of each difference, by stage
1. **Residual floor ~0.12 median, 0.25 p99 (pinned).** Roughly constant across the two cameras, highest in the darkest and the brightest pixels (0.22 to 0.25) and lowest in the midtones (0.08 to 0.12). Mid-tone mean channel ratio mine/darktable is 0.996, 0.998, 1.001. **I could not pin down the cause.** Candidates: darktable's float32 `powf` and `-ffast-math` in sigmoid and RCD, the sigmoid end points (white 1.0, black 1.5e-4), lcms quantised profile matrices, and the slightly different Rec.2020 / D65 constants. Not investigated further. It is far below ΔE ≈ 2, which is the point of visibility.
2. **Border, max 17 (Leica) / 9 (Canon).** The outer 10 px use bilinear in my RCD but PPG in darktable. The interior max drops to 1.3 / 0.6. The remaining interior outliers (4e-8 of pixels) are probably RCD tile-edge or highlight-clip pixels; not traced.
3. **Canon +0.5 EV exposure bias.** darktable's `compensate_exposure_bias` flag is on by default for raw. The Canon file makes darktable apply an extra +0.5 EV (exposure is lowered by the EXIF bias, so the bias is -0.5). rawler reports `ExposureBiasValue = 0/10` for the same file. With the flag off in darktable the render matches mine, to the 0.13 median above. I did not find which tag darktable read (not exiftool-verified). Practical consequence: to reproduce darktable's default brightness for Canon, a real metadata reader (exiv2-grade) is needed. The Leica DNG has bias 0 on both sides.
4. **Stock vs pinned, Leica (median 1.08).** Differences in my pinned set against the stock: colour calibration CAT16 (as-shot to D65 chromatic adaptation done in the working space, not in camera space) and "opposed" highlight reconstruction. Which term dominates was not measured (no render isolates one): mean R/G/B of stock is [0.398 0.318 0.245] against [0.371 0.308 0.236] for pinned. Not ported.
5. **Stock vs pinned, Canon (median 8.98).** Mostly the 0.5 EV bias (pinned with bias on is 7.25), the rest being CAT16 and highlights as above.
6. Not applicable to these fixtures but not tested: X-Trans, 4-colour sensors, sRAW, DNG with embedded opcodes or profiles, the orientation flag (both fixtures are "Normal"), non-D65-only matrices. Camera crop values were taken from rawler for the Leica (4,4,5976x3984) and set by hand for Canon (72,38,5496x3670, matching darktable's output size; rawler's own crop is 5472x3648, its active area 5494x3662). darktable and LibRaw (it uses LibRaw for CR3) disagree with rawler on the Canon active area by a few pixels.

## GPU: exposure + sigmoid compute shader (WGSL, wgpu 31.0.1, Vulkan, no window)
1600x1067 linear Rec.2020 f32 (1.7 M px, 20.5 MB), 200 parameter changes (EV in [-2, 2], changes the uniform `2^ev`), after 2 warm-up runs. Time = `write_buffer` of the uniform + submit + wait for completion.

| Path | p50 | p95 | max |
|---|---|---|---|
| GPU, result resident on GPU | **0.105 ms** | 0.342 ms | 1.40 ms |
| GPU + 20 MB readback and map | 5.77 ms | 6.85 ms | 7.93 ms |
| CPU, rayon (32 threads), same stage | 5.40 ms | 6.07 ms | 7.72 ms |

GPU vs CPU result (10 of the 200 changes checked): **max abs diff 8.3e-7, mean 3.8e-8**.
The numbers say: for a display path the GPU has about 50x headroom; with readback the PCIe copy dominates and the GPU is no faster than a 32-thread CPU. This is the best case: one cheap per-pixel stage, no cross-stage buffer traffic, one fixed GPU. It tells nothing about neighbourhood modules (diffuse, denoise, local contrast).

## Camera support observed
Leica M10 DNG (uncompressed, 1 black value, D65 + A matrices embedded) and Canon EOS R6 CR3 (14-bit, black 512, white 14008 from rawler's camera database although the file's max pixel is 7976, D65 + A matrices) both decode and develop. The Canon white level is irrelevant for this exposure but would clip highlights wrongly at base ISO on a bright scene (not tested). Two cameras only.

## Blockers and risks
- None for decode or GPU. rawler 0.8.0 is an alpha-state API; pin it.
- Metadata gap: rawler's EXIF reading did not give the exposure bias darktable used (Canon).
- darktable's colour-calibration CAT16 and "opposed" highlight reconstruction are the two defaults a user would notice first; neither is ported.
- Reading the tile-compressed `idx/2` arrays of rcd.c correctly took care (a first version that used wrong neighbour offsets would have been silently wrong); the Rust port only works for even image widths.

## Honest distance from darktable parity
- **What the spike shows:** a raw to display chain of 8 stages, 543 lines of Rust, matches darktable CPU output to a median ΔE_OK 0.12 (x100) on two cameras *when darktable is pinned to the same module set*. Rust port of self-contained per-pixel and stencil modules against an oracle works, and the oracle makes errors easy to see.
- **What it does not show:** parity with the stock darktable look. Stock output differs by 1.1 (Leica) to 9 (Canon) because of modules and metadata not ported. Remaining "default pipeline" gaps: colour calibration (CAT16 + illuminant detection), opposed highlights, PPG border (and the other demosaic modes), exposure-bias metadata, lens and CA correction, `colorbalancergb`, denoise, sharpen, the mask/blend engine, orientation/crop/rotate, ICC output profiles beyond sRGB and linear Rec.2020, OpenCL-style tiling for large images. R2 estimated the Phase 1 module set at about 55 kLOC of C; this slice covers perhaps 2 to 3% of that by line count, and the easy part.
- **Verdict:** the port route is feasible module by module with the oracle; the risk is breadth and metadata, not the numerical method. A single day got two cameras to sub-JND agreement on a pinned pipeline; it did not touch the hard modules.

## Reproduce
`oracle_run.py` renders stock and pinned references (about 1 min, writes ~2.5 GB of `.npy` into `ref/`). `cargo build --release`; `render` each fixture (Canon with `72 38 5496 3670`); `compare.py`, `bins.py`. The large `.npy` outputs were deleted after the run to save disk. Fixture SHA256 before and after are identical (Leica 26be5e06..., Canon 4775df76...). ChromaScope untouched, no windows opened, no git.
