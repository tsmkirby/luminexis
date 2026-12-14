# P3-07a: GreyCard inventory (factual)

Source: `C:\Dev\LUMINEXIS\spikes\s5_greycard\src` (read-only). Paths below are relative to `crates\` unless shown otherwise.
Method: static reading of the Stage enum, `docs\architecture.md` §2, `wc -l`, `grep -c "#[test]"`, grep for provenance headers and `unsafe`. No build, no git. Nothing was run.
LOC = `wc -l`, including inline tests unless marked "non-test". Test counts = `#[test]` occurrences, not run.
Items marked **(unverified)** were not checked against code.

---

## 1. Pipeline stages, in order

Stage enum: `greycard-engine\src\stages.rs:531-619` (23 variants). Stage list built by `stages()` at `stages.rs:1164-1466`. Order below follows the step table in `docs\architecture.md` §2 (the enum's order differs; **exact runtime order unverified**). CPU dispatch: `greycard-engine\src\walk.rs:2693` (`cpu_op`); device dispatch: `walk.rs:3121` (`device_run`).

Column "CPU" = CPU reference. "WGSL" = shader in `greycard-gpu\src` unless noted.

| # | Stage (variant) | What it does | Implementing files (crate, LOC) | CPU | WGSL | Provenance header (file:line) | Tests (inline / external) |
|---|---|---|---|---|---|---|---|
| 1 | Prepare | Levels, crop, DNG mosaic opcodes, hot pixels, noise measure, WB gains, highlight reconstruction | core `develop\mod.rs` (prepare_with :581; 3816), `gain_map.rs` 261, `bad_pixels.rs` 374, `hotpixels.rs` 1160, `highlights.rs` 567, `noise.rs` 2155; core `opcodes.rs` 1242 | y | n | `highlights.rs:3` "Ported from darktable's `src/iop/hlreconstruct/opposed.c`"; `hotpixels.rs:6-7` darktable `hotpixels.c` rule; `opcodes.rs:20` "includes DNG technology under license by Adobe" | mod 49 (+`timing` mod); gain_map 3; bad_pixels 8; hotpixels 13; highlights 6; noise 30; opcodes 11 |
| 2 | Ca (+ CaFit, CaApply) | Lateral chromatic aberration on the mosaic | core `develop\ca.rs` 2241; `ca_xtrans.rs` 1190; gpu `ca.rs` 1007, `ca_xtrans.rs` 739 | y | `ca.wgsl` 515, `ca_xtrans.wgsl` 408 | `ca.rs:3` "Ported from RawTherapee's `rtengine/CA_correct_RT.cc`"; `ca_xtrans.rs:21` "Built on RawTherapee's `rtengine/CA_correct_RT.cc`" | core ca 11, ca_xtrans 12; gpu `ca.rs` 3, `ca_xtrans.rs` 4; `gpu\tests\ca.rs` 11, `ca_xtrans.rs` 5 |
| 3 | Demosaic | Mosaic to camera RGB. Methods: RCD, AMaZE, VNG4, dual, X-Trans (Markesteijn) | core `develop\rcd.rs` 489, `amaze.rs` 1435, `vng4.rs` 745, `dual.rs` 868, `xtrans.rs` 1270 (+ `xtrans_golden.rs` 83, test-only); dispatch `develop\mod.rs` demosaic_prepared :926 | y | Bayer: gpu `demosaic.rs` 925 + `demosaic.wgsl` 113, `rcd.wgsl` 304, `vng4.wgsl` 172, `dual.wgsl` 127; AMaZE: gpu `amaze.rs` 720 + `amaze.wgsl` 1080; X-Trans: gpu `xtrans.rs` 540 + `xtrans.wgsl` 557 **(unverified: `architecture.md` §2 says X-Trans stays on CPU; the shader exists)** | `rcd.rs:3` "Ported from Luis Sanz Rodríguez's reference implementation, release 2.3"; `amaze.rs:3` "Ported from RawTherapee's `rtengine/amaze_demosaic_RT.cc`"; `vng4.rs:3` "Ported from RawTherapee's `rtengine/vng4_demosaic_RT.cc`"; `dual.rs:4` "Ported from RawTherapee's `rtengine/dual_demosaic_RT.cc`"; `xtrans.rs:3` "Ported from RawTherapee's `rtengine/xtrans_demosaic.cc`" | rcd 6; amaze 10; vng4 6; dual 9; xtrans 9; gpu `demosaic.rs` 5, `amaze.rs` 3, `xtrans.rs` 4; `gpu\tests\` demosaic 12, amaze 8, xtrans 5 |
| 4 | Bin | Mosaic binned by its cell, in place of demosaic (reduced develop) | core `develop\reduced.rs` 481 | y | n | none found **(unverified)** | 9 |
| 5 | Learned | Learned denoiser: network replaces demosaic and profiled denoise | greycard-ai `denoise.rs` 2666 (ONNX Runtime via `ort`; `runtime.rs`); walk `walk.rs:2824` | n/a (ONNX) | n | `greycard-ai\src\denoise.rs:1-3` "greycard's own network" | denoise 24 (ai crate) |
| 6 | Denoise | Profiled denoise: edge-aware wavelets plus non-local means | core `develop\denoise.rs` 2225, `nlm.rs` 1346; gpu `denoise.rs` 1141 | y | `denoise.wgsl` 429 | `denoise.rs:4-5` "Ported from darktable's `src/iop/denoiseprofile.c` and `src/common/eaw.c` (copyright 2012-2024 darktable developers"; `nlm.rs:3-4` "Ported from darktable's `src/common/nlmeans_core.c`"; gpu `denoise.rs:2-4` same | denoise 15; nlm 8; gpu 6; `gpu\tests\denoise.rs` 11 |
| 7 | HighlightFill | Learned highlight fill (version `hl-1`), Bayer raw only; fields kept and re-applied | core `develop\highlight_fill\` 20 files (~6.7k LOC incl. tests; `camera.rs` 535, `net.rs` 645, `synthesis.rs` 959, `analysis.rs` 388, `regions.rs` 410); weights greycard-ai `highlight\mod.rs`; engine `highlight_fill.rs` 330 | y (core) | n | `highlight_fill\mod.rs:1-3` "CPU reference of `scripts/highlight-fill-oracle/oracle.py`"; weights: `greycard-ai\src\highlight\mod.rs` licence paragraph (header lines 1-12): "greycard's own, GPL-3.0-or-later... trained only on the author's own photographs" | tests.rs 10; fill_tests 16; reach_tests 8; `camera\tests.rs` 18; `net\tests.rs` 13; in-file 2-3 |
| 8 | HighlightStandIn | Window-only stand-in: last fill fields through this walk's white balance, while WB or denoise strength moves | engine `highlight_fill.rs` 330; core `camera.rs` 535 | y (shared with 7) | n | none (see 7) | engine highlight_fill 0; core camera tests 18 |
| 9 | Warp | DNG's own lens warps on camera geometry (resample) | core `develop\warp.rs` 418 | y | n | none found **(unverified)** | 9 |
| 10 | IntoWorking | Matrix to linear Rec.2020, camera profile's map and look table, orientation | core `develop\mod.rs` finish :968; `develop\profile.rs` 598; core `dcp.rs` 1900; core `color.rs` 1334 | y | n | `dcp.rs:24-26` "follow the DNG 1.7.1.0 specification. RawTherapee's `rtengine/dcp.cc` (GPL-3.0-or-later...) was read alongside it" | profile 15; dcp 19; color 18 |
| 11 | Blend | Learned pair blended by strength (luma, chroma) | engine `walk.rs:3617` (`blend`) | y | n | none | walk.rs 47 (engine, all stages) |
| 12 | White (+ `Tap` WB matrix) | Picture input white balance as a matrix on linear data | render `finish.rs:2389` (struct White); engine `walk.rs:3575` (`white_matrix`); edit `white.rs` 1396 | y | n **(unverified: viewport shader may carry its own)** | none | finish.rs 88 (all of finish) |
| 13 | Orient | Turn | core `develop\mod.rs` orient :1734 | y | n | none | n/a |
| 14 | Reduce | Whole-factor reduction of a picture input | render `reduce.rs` 156; render `lanczos.rs` 242 | y | n (viewport `render\reduce.rs` 232 is separate) | `lanczos.rs:4` "Ported from the image crate's `imageops::resize`" | reduce 2; lanczos 2 |
| 15 | Lens | Distortion, vignetting, TCA from lens database match | core `develop\lens.rs` 949; engine `lens.rs` 1649; greycard-lens (5826 LOC total) | y | `lens.wgsl` 310 (gpu `lens.rs` 352) | `core\develop\lens.rs:5-6` "The models are the ones the lensfun database publishes its calibrations in"; greycard-lens `lib.rs:1` "lensfun database (lensfun.github.io, CC BY-SA" | core 10; gpu 2 + `gpu\tests\lens.rs` 5; lens crate 57 total |
| 16 | Defringe | Purple and green fringe removal | core `develop\defringe.rs` 1297 | y | `defringe.wgsl` 319 (gpu `defringe.rs` 802) | `defringe.rs:5` "A port of RawTherapee's `PF_correct_RT` in `rtengine/PF_correct_RT.cc`"; `defringe.wgsl:2` same | core 18; gpu 3; `gpu\tests\defringe.rs` 14 |
| 17 | Retouch | Clone, heal, fill (fills from ai) | core `develop\retouch.rs` 574; edit `retouch.rs` 1994 | y | n | none found **(unverified)** | core 8 |
| 18 | LocalContrast | Detail section: texture, clarity, structure (log-luminance bands) | core `develop\local_contrast.rs` 1922; gpu `local_contrast.rs` 2396 | y | `local_contrast.wgsl` 471, `_box` 105, `_fused_box` 88, `_fused_moments` 103 | none found **(unverified)** | core 26; gpu 10 (+9 `cfg(test)`); `gpu\tests\local_contrast.rs` 14 |
| 19 | Dehaze | Haze removal (transmission fit on reduced copy; apply on full size) | core `develop\dehaze.rs` 1439; gpu `dehaze.rs` 571 | y | `dehaze.wgsl` 204, `dehaze_sums.wgsl` 56 | `dehaze.rs:14` "After darktable's haze removal module, `src/iop/hazeremoval.c`" | core 12; gpu 2; `gpu\tests\dehaze.rs` 6 |
| 20 | Sharpen | Capture sharpen (deconvolution at global radius; delta kept for masks) | core `develop\sharpen.rs` 2450; gpu `sharpen.rs` 2529 | y | `sharpen_apply.wgsl` 139, `_iterate` 209, `_planes` 384, `_tiles` 354 | `sharpen.rs:6` "A port of RawTherapee's capture sharpening: `CaptureDeconvSharpening`" | core 23; gpu 12; `gpu\tests\sharpen.rs` 24 |
| 21 | Finish (+ taps) | Tone, colour, look, masks' adjustments, output sharpen, output space; viewport and export | render `finish.rs` 8472 (non-test ~3010); engine `finish.rs` 458; viewport `viewport.wgsl` 3352 (see §2) | y (render) | y (viewport `viewport.wgsl`, `osharp.wgsl` 103) | `agx.rs:13-15` "Ported from darktable's AgX module, `src/iop/agx.c`"; `viewport.wgsl:11-18` same AgX and darktable GPL note | finish 88 inline; agx 8; `greycard-viewport\src\render\tests.rs` 109 (11238 LOC) |

Taps (non-step reads), for completeness:

| Tap | Implementation | LOC | Tests |
|---|---|---|---|
| Guide (tone equalizer plane) | render `finish.rs:721-946` (`Guide`, `guide_plane` :812, `GuideCells`) | ~225 | in finish 88 |
| Planes (mask detail bands) | render `detail.rs` | 2051 | 20 |
| MaskPicture (refined-mask edge picture) | render `refine.rs` | 430 | 5 |
| SharpenGuide | engine `walk.rs` | (in 6396) | in walk 47 |
| Masks (learned masks) | ai via engine `worker\masks.rs` | (unverified) | 0 |

Engine totals: `walk.rs` 6396 LOC (47 inline tests); `stages.rs` 3531 (32 tests; `stages()` ~300 LOC).

---

## 2. Finish stage breakdown

Main file: `crates\greycard-render\src\finish.rs` (8472 LOC; non-test ~3010 lines, `mod tests` from :3010 to :8220 (~5.2k LOC), `shipped_presets` :8221, `depth_tests` :8376, `bw_tests` :8471 → `finish\bw_tests.rs` 286, 4 tests). Function line ranges are from `grep` of top-level items; LOC is approximate (range size).

| Operation | Functions / types (file:line) | Approx. LOC | Notes |
|---|---|---|---|
| Baked look (inputs to finish) | `Baked` :28, `Source` :101, `Baseline` :121, `Local` :487 | ~600 | Global and per-mask looks |
| Exposure | `sample()` :627 (gain = 2^exposure) | 15 | Light section; `greycard_edit::Light` (`sections.rs:93`) |
| Highlights / midtones / whites / blacks / contrast | `highlights_span` :1901, `highlights_weight` :2025, `midtones_weight` :2082, `whites_pivot` :2132, `white_point` :2172, `shape`/`shape_at`/`shape_rolled` :2214-2303, `whites_roll` :2304, `black_point` :2348; contrast read at :1080-1130 | ~330 | `greycard_edit::Tone` (`sections.rs:160`) |
| Tone equalizer (guide) | `Guide` :721, `guide_plane` :812, `GuideCells` :837-946, `plane_range` :947 | ~225 | Read by viewport shader (`draw.rs:87`) |
| Display tone (curve, AgX) | `aces` :2471, `tone` :2484, `tone_at` :2491, `encode` (sRGB OETF) :2503, `decode` :2511; `profile_tone.rs` 363; `agx.rs` 1152 | ~200 + 1500 | AgX: `agx.rs` default "Punchy" look |
| Colour mixer (Oklab hue/sat/lum) | `Picked`/`pick` :1320-1407, `nearest_band` :1408, `oklab` :1414, `oklab_to_srgb` :1434, `mix` :1447, `mix_with` :1473-1530; edit `mixer.rs` (Mixer, 89) | ~210 | Only when `oklab_pass_acts` :1531 |
| Colour grading (wheels) | `shade` :1787, `shade_by` :1838, `shade_full` :1849; grading baked via `curves.bake_with(&look.grading)` (`finish.rs:338`, :4130); edit `grading.rs` | ~120 | Comment at :1467 names "the grading wheels" |
| Black and white, tint | `BlackWhite` (edit `bw.rs` 226), `Tint` (edit `tint.rs` 66); used inside `mix_with` | (within mixer) | |
| Local colour and detail sampling | `local_ab` :1557, `local_ab_at` :1567, `Reference` :1577, `pixel_lab` :1619, `wide_lab` :1651, `box_ab` :1706-1785 | ~230 | Reach-based box averages |
| Look tables | `CurveLut` (edit `curve.rs` 27), `LookLut` (edit `look.rs` 89), `Baked.curves` | (shared) | 3D LUT file reader is core `lut.rs` 1648 (non-pipeline, §3) |
| Per-pixel drivers | `finish_pixel` :971, `finish_pixel_with` :1012, `finish_pixel_display` :1034, `finish_pixel_output` :1197 | ~265 | Display vs output stages |
| White balance (finish side) | `White` :2389-2470, `white_at` :1234, `rebalanced` :1256 | ~240 | |
| Gamut, out space | `gamut_params` :1280, `rail_weights` :1290; `gamut.rs` 699 (Params, Op, `roll_at`, `bound_at`, `op_for`) | ~110 + 699 | gamut tests: `gamut\tests.rs` 1363 LOC, 24 tests |
| Output sharpen | render `output_sharpen.rs` 1438 (Params :57, `make` :122; 19 tests); viewport `osharp.wgsl` 103, `render\osharp.rs` 492 | 1438 | Display-referred luminance |
| Grain | `grain_drawn` :2551, `grain_share` :2562, `grain_scaled` :2575; edit `grain.rs` (Grain 63) | ~70 | |
| Border and watermark (file only) | render `border.rs` 315 (4 tests), `watermark.rs` 940 (8 tests; text via ab_glyph/fontique) | 1255 | After `Finish::Cpu` in export |
| Driver (parallel bands) | `finish_with` :2610, `finish_reaching` :2635, `finish_encoded` :2673, `finish_in_bands` :2712-2978, `not_previewed` :2979 | ~370 | rayon |
| Viewport twin | `greycard-viewport\src\viewport.wgsl` 3352 (AgX shadows, tone, mixer, output); `render\tests.rs` 109 tests | 3352 | Shader held to CPU by tests (`architecture.md` §2) |

---

## 3. Non-pipeline crates and modules (potentially useful to a RAW editor)

LOC = `wc -l` over the files listed. Coupling: `use crate::`/`greycard_*` in the file(s) (multi-line `use` may be missed; **partially unverified**).

| Area | Files (LOC) | Key public items | External crates | Coupling notes |
|---|---|---|---|---|
| Raw decode | core `decode\mod.rs` 1065; `rawler_backend.rs` 7087 (72 tests); `style.rs` 6184 (87 tests); `focus.rs` 1069 (+ `focus\*.rs`); `sparse.rs` 701; `pef.rs` 551 | `trait Decoder`, `decode_path`, `preview_path`, `RawlerDecoder`, `CameraStyle`, `Maker` | rawler (workspace) | Uses core `raw.rs` (RawFrame, Rect, Orientation), `error.rs`. No edit/render dependency |
| DNG write | core `dng.rs` 1094 (13 tests) | `write_linear_dng`, `write_cfa_dng`, `LinearDngOptions`, `CfaMosaic` | tiff, image | Calls core `develop` (demosaic, develop) |
| DNG opcodes | core `opcodes.rs` 1242 (11) | `GainMap`, `Warp`, `BadPixels`, `Remap`, `Curve` | none | Used by Prepare (stage 1) |
| Gain table | core `gain_table.rs` 562 (8); `develop\gain_table.rs` 309 (5) | `GainTableMap::map_bytes`, `PlacedGainTable::apply` | none | Develop side uses core `image`, `raw` |
| Camera profiles | core `dcp.rs` 1900 (19); `color.rs` 1334 (18); `profile_folder.rs` 222 (0) | `DcpCalibration`, `HueSatMaps`, `Profile`, `profile_from_frame`, `Bounds`, `walk` | none | `color.rs` uses core `dcp`, `raw::Calibration` |
| EXIF / XMP | core `exif.rs` 2548 (32) | `Provenance`, `Rights`, `statement`, `keywords`, `rights_xmp` | none beyond core | Uses decode `RawMetadata` |
| Colour / 3D LUT | core `lut.rs` 1648 (25) | `Lut3d`, `Encoding`, `Primaries`, `declared` (.cube) | none | Uses core `color` (CAT, WORKING_SPACE) |
| Output naming | core `output.rs` 189 (0) | `OnExists`, `free_name`, `numbered` | none | None |
| Kept file reads (core) | core `kept.rs` 272 (2) | `Kept`, `names_in`, `bytes_kept`, `watch_reads_under`, `reads_of` | std only | Stores file reads per thread. **Not** the stage kept points (those are engine `walk.rs` `Kept`, ~:1000-1400) |
| Export (file) | render `export.rs` 4656 (42); `export\file_profile.rs` 581 (0) | `Format`, `Space`, `Output`, `file_key`, `FileProfile`, `Refused` | lcms2, image, image-webp | `export.rs` uses render `finish`, `border`, `watermark`, greycard_edit. `file_profile.rs` uses core `color` only |
| Gamut | render `gamut.rs` 699 (0; tests in `gamut\tests.rs` 24) | `Params`, `Op`, `op_for` | none | Uses core `color` (LAB_TO_LMS, Matrix) |
| Resampling | render `geometry.rs` 910 (11); `lanczos.rs` 242 (2); `reduce.rs` 156 (2) | `sample_cubic`, `apply`, `resize`, `reduce`, `reduce_halves` | rayon, image | `geometry.rs` uses core `image`, greycard_edit `geometry` |
| Viewport display | viewport `display.rs` 667 (12); `display\reencode.rs` 340 | `Lut3d`, `Proof`, `MonitorProfile` | lcms2, half | Uses core `color`, render `export::FileProfile` |
| Viewport scopes and peaking | `scope.rs` 596 (9); `scope.wgsl` 67; `peaking.rs` 299 (6); `peaking.wgsl` 199; `render\scopes.rs` 799 | `Scope` (level, wheel_cell, chroma, bins), `peaking::map` | wgpu via gpu | Uses core `sharpness` (peaking); gpu |
| Viewport draw | `render\draw.rs` 1667; `render\mod.rs` 886; `render\locals.rs` 1062; `render\inputs.rs` 637; `render\lend.rs` 386 | (draw pass; tests `render\tests.rs` 11238 LOC, 109 tests) | wgpu, pollster | Uses gpu, core, edit |
| Lens database | greycard-lens 5826 LOC total: `lcp.rs` 1851 (16 tests); `lib.rs` 989 (11); `db.rs` 604 (2); `store.rs`; `roxmltree`, ureq, bzip2, tar | `Profile`, `Lookup`, `Pick`, `Camera`, `LensType`, `Lcp`, `Model` | roxmltree, ureq, bzip2, tar, dirs | Uses core `develop::lens`, `raw::{Shot, RawFrame}`. Data is lensfun (CC BY-SA, `lib.rs:1`) and Adobe `.lcp` |
| Camera colour match | greycard-match 3611 LOC, 10 files (`register.rs`, `pairs.rs`, `fit.rs`, `color.rs`, `cube.rs`, `grey.rs`, `mono.rs`, `radial.rs`, `exposure.rs`), 52 tests | `register`, `pairs`, `fit` modules | rayon | Uses only core `color`, `lut` (no edit dependency). Runner lives in engine `camera_match\` |
| Edit I/O (Lightroom, RawTherapee, XMP) | greycard-edit-io 18498 LOC, 13 files, 215 tests: `lightroom.rs`, `lightroom\` (`beside`, `crop`, `transform`), `lightroom_catalog.rs` + dir, `lightroom_exports.rs`, `rawtherapee.rs`, `pp3.rs`, `xmp.rs`, `preset.rs`, `profiles.rs`, `looks.rs`, `stores.rs`, `on_disk.rs`, `key.rs` | `Stores`, preset mapping, `key` (blake3 develop key) | roxmltree, dirs, blake3, rawcolor | **Strong coupling**: greycard_edit (Edit, Look, Mixer, etc.) and greycard_core |
| Library (SQLite index) | greycard-library 43347 LOC, 25 files, 406 tests (`lib.rs` 3677) | `Error`, `lens_database`, index and filters | rusqlite (bundled), blake3, notify, dunce, flate2, image, serde_json; rawler (tests) | Uses core `decode::Probe`, `raw::{Mosaic, Shot}`, greycard_edit (Edit, baseline, meta), edit-io |
| GPU plumbing | gpu `plumbing.rs` 233 (0); `memory.rs` 246 (2); `transfer.rs` 414 (2); `lib.rs` 1130 (2) | `Context`, `Error`, `declined_for_room`, `Shortage` | wgpu, bytemuck, pollster, rayon | Uses core `WorkingImage`, `raw::CfaPattern`. Core has no code dependency on gpu |

Crate-level coupling: `greycard-core` has no `greycard-*` Cargo dependency (`Cargo.toml`); its only code-level greycard references are doc comments (`gain_table.rs:25`, `raw.rs:764`, `reach_tests.rs:246`). `greycard-render` uses `greycard_edit` in 20 of 28 files.

---

## 4. `unsafe` per crate

Counted as `unsafe` on non-comment lines (`grep -v` of `//`). Raw `grep -c` includes comments and is higher in some files.

| Crate | Non-comment lines | Where |
|---|---|---|
| greycard-core | 97 | `picture\libheif.rs` 57 (libloading FFI); `picture\imageio.rs` 30 (CoreGraphics/ImageIO, macOS); `picture\libheif_ffi.rs` 8; `decode\buffers.rs:624` (`set_len`); `fs.rs:171` (`fsync`) |
| greycard-engine | 9 | `worker\highlight_rounds.rs:1348-1375`: `unsafe impl GlobalAlloc` counting allocator **(unverified: whether `cfg(test)` only)** |
| greycard-edit | 1 | `sidecar.rs:1880` **(unverified: context not read)** |
| greycard-ai | 20 | `runtime.rs` 12, `runtime\dylib.rs` 4, `ram.rs` 4 |
| greycard-ui | 93 | `instance\pipe.rs` 30, `layer_space.rs` 9, others (UI and OS calls) |
| greycard-gpu | 0 | |
| greycard-render | 0 | |
| greycard-viewport | 0 | |
| greycard-lens | 0 | |
| greycard-match | 0 | |
| greycard-edit-io | 0 | |
| greycard-library | 0 | |
| greycard-cli, -slint, -bench | 0 | |

---

## 5. Blobs and data in pipeline crates

| Path | Size / count | Used by | Provenance stated |
|---|---|---|---|
| `greycard-ai\src\highlight\hl-1.bin` | 232,272 B | `highlight\mod.rs:73, 96` (`include_bytes!`) | Header licence paragraph: greycard's own weights, GPL-3.0-or-later, "trained only on the author's own photographs" (`mod.rs` header) |
| `greycard-ai\src\highlight\hl-1-fill\{depth_tie_f2_5,lamp}\*.bin`, `hl-1-lamp_f3\*.bin`, `manifest.txt` | 10 small `.bin` (~0.1-30 KB) | Test/oracle fixtures **(unverified: not `include_bytes`d in src)** | `manifest.txt` lists dtype and shape per file |
| `greycard-core\tests\fixtures\highlight_fill\**\*.bin` | many (not counted) | Test fixtures for the fill | Per-directory `manifest.txt` |
| `greycard-core\src\develop\xtrans_golden.rs` | 83 LOC | `xtrans.rs:1201` `include!`, inside `mod tests` (:952) | `xtrans_golden.rs:1` "Generated by RawTherapee's `xtrans_interpolate`" (test-only) |
| `greycard-render\tests\fixtures\agx-oracle.txt` | 1 file | `agx.rs:709` (test) | `agx.rs:32` refers to `tools/agx-oracle.py` (not in src) |
| `greycard-core\tests\fixtures\focus_point\seed-cr3-two-in-focus` | 1 file | `decode\focus\fixtures.rs:460` (`include_bytes!`, test) | Outside `src`, under `fuzz\corpus` |
| WGSL shaders in gpu (`*.wgsl`) | 22 files, ~6.5k LOC | `include_str!` in gpu `*.rs` (e.g. `amaze.rs:144`, `ca.rs:165`, `denoise.rs:322`) | Headers cite RawTherapee/darktable (see §1) |
| WGSL in viewport | `viewport.wgsl` 3352, `peaking.wgsl` 199, `osharp.wgsl` 103, `scope.wgsl` 67 | viewport | `viewport.wgsl:11-18` AgX (darktable GPL) and OpenColorIO BSD-3 notice in `agx.rs:42-72` (`Shadows` port) |
| Model licence texts | `greycard-ai\src\{sam,lama,rorem,da3}_license.txt` | Shipped as text; models **not** bundled (`registry.rs:1-3`: "Nothing here is bundled") | Per-model licence |
| lensfun database | not in source | Fetched at runtime (`greycard-lens\src\store.rs:18-19`) | CC BY-SA (`lens\lib.rs:1`) |

Non-blob notes: `greycard-ai\src\sam3.rs:30` "Ported from Pillow's `src/libImaging/Resample.c`" (ai crate, not in the pipeline). Licence of Pillow: **unverified**. `agx.rs:74-79`: Eary Chow's repository has no licence and is stated as not a source of any code.

---

## 6. Licence flags relevant to porting (from headers)

- RawTherapee-derived (GPL-3.0-or-later per headers): `ca`, `ca_xtrans`, `amaze`, `vng4`, `dual`, `xtrans`, `defringe`, `sharpen`, and the `dcp` reading note. Each has a GPU twin.
- darktable-derived (GPL-3.0-or-later): `highlights`, `hotpixels`, `denoise`, `nlm`, `segments`, `dehaze`, `agx` (plus OpenColorIO BSD-3 notice at `agx.rs:45-72`).
- Luis Sanz Rodríguez's RCD (`rcd.rs:3-6`), GPL-3.0-or-later.
- Adobe DNG licence notices: `dng.rs:14`, `opcodes.rs:20`, `gain_table.rs:18`, `tone_curve.rs:8`.
- lensfun data (CC BY-SA) and Adobe `.lcp` handling (`greycard-lens\src\lib.rs:1, 8`).
- Stages with **no provenance header found** (unverified): Bin/`reduced.rs`, Warp, Retouch, LocalContrast, `bad_pixels.rs`, `gain_map.rs`, `profile.rs`.

---

## 7. Unverified items (summary)

- X-Trans GPU path: whether `xtrans.wgsl` is dispatched (§1 row 3) versus `architecture.md` §2 ("X-Trans stays on the CPU").
- Exact runtime order of stages (§1 uses `architecture.md` §2 order; `stages()` order not traced).
- Finish LOC by function is from line ranges, not measured per function.
- Test counts are `#[test]` greps only. Nothing was run; `cfg(test)` gating not checked for every file.
- `sidecar.rs:1880` and `highlight_rounds.rs:1348` `unsafe` contexts not read.
- Whether the `wc -l` figures include generated files (`xtrans_golden.rs`) is noted above; other generated files not checked.
