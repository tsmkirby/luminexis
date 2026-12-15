# P5-10: ChromaScope inventory for the lx-chroma port

**Status:** inventory only. No code, builds, git or network. ChromaScope was read, not modified.
**Snapshot:** `C:\dev\ChromaScope` on `master` (head `c356449`). lx-chroma has `analysis.rs`, `colour.rs`, `rules.rs`,
`wheel.rs`; `harmony.rs` and `advice.rs` (P5-09) are not present yet.
**Counts:** 24,123 LOC in `chromascope/`. Non-UI 8,438 LOC in 46 files. UI 15,685 LOC in 35 non-empty files
(`ui/` 24 files, 10,446 LOC; `ui/workspaces/` 11 files, 5,239 LOC) plus 2 empty `__init__.py`.

## Findings that change the plan

1. **Slice 1's oracle is not bit-identical.** `crates/lx-chroma/tests/oracle.rs` uses tolerances (1e-12 to 2e-2 on
   floats, 1e-6 on histograms and metrics, 0.002 degrees on hue) and exact `assert_eq!` only on discrete outputs (channel
   names, cast direction, cloud index). P5-09 asks for "bit-identical f64, as slice 1 is". That is stricter than slice 1.
   This plan uses exact for discrete outputs and f64 tolerance for continuous ones (section 4).
2. **Hidden P5-09 dependency.** `harmony/__init__.py` imports `CB_SCALE = 0.564` and `CR_SCALE = 0.713` from
   `analysis/skin.py` (line 13), and `SKIN_LINE` is derived from them at import (line 45). P5-09 must port those two
   constants, or it is blocked. The skin measurement itself (`analysis/skin.py: compute`) is not needed for P5-09.
3. **White-balance advice conflicts with a ChromaScope hard rule.** CLAUDE.md says advice is "never ... white-balance
   advice". ADR-10's list (exposure, contrast, light, clipping, noise, detail) does not name white balance.
   `advisor/wb_rules.py` and `harmony/probe.py: suggest_wb` implement it anyway. The Develop request asks for it. The
   owner must decide before the WB slice is ported.
4. **Tooling already exists.** The oracle export is `C:/Dev/LUMINEXIS/tools/chroma_oracle/export.py` (path seen, contents not
   read). `C:/dev/ChromaScope/tools/build_looks.py` builds the look library.

## 1. Module inventory

### 1a. Non-UI modules (`chromascope/`)

Status key: **Done** = ported and in an lx-chroma pub fn. **Partial** = part of a Rust output. **No** = not ported.

| Module | LOC | Purpose | lx-chroma | P5-09 |
|---|---:|---|---|---|
| `harmony/__init__.py` | 486 | Relationship fit (rotation search, templates), clusters, skin check, `analyze_harmony` | No | **Yes** |
| `harmony/explore.py` | 727 | Fit landscape, brushing, colour cloud, colour regions (k-means, RNG) | No | No |
| `harmony/maps.py` | 335 | Per-pixel hue map, arc masks, single-pixel readout | No | No |
| `harmony/moves.py` | 237 | Hue-move preview: shift measured on photo, gamut-fitted chroma | No | No |
| `harmony/probe.py` | 467 | Fast XYZ probe, re-measured under WB; `evaluate`, `suggest_wb` | No (`analyse_xyz` is a probable partial origin, unverified) | No |
| `harmony/series.py` | 240 | Per-photo relationship and series consistency (decodes via ingest) | No | No |
| `advisor/__init__.py` | 85 | `advise()` orchestrator | No | No |
| `advisor/harmony_rules.py` | 328 | Relationship moves: outside groups, missing nodes, ranges, priorities | No | **Yes** |
| `advisor/skin_rules.py` | 144 | Skin-check recommendations | No | No (needs P5-09 skin data) |
| `advisor/wb_rules.py` | 112 | White-balance recommendation (temperature, tint) | No | No (see finding 3) |
| `advisor/rules.py` | 33 | `lstar_to_y`, `ev_between`, `oklab_to_editor_hue` | Done (`rules.rs`, name differs for the last) | No |
| `advisor/assessment.py` | 76 | Plain-language colour read | No | No |
| `advisor/card.py` | 124 | Colour-card plain data (UI draws it) | No | No |
| `advisor/export.py` | 43 | Markdown export | No | No (not for Develop) |
| `analysis/__init__.py` | 5 | Re-exports | n/a | n/a |
| `analysis/engine.py` | 124 | Orchestration: tone, scopes, colour, palette | Partial (colour and scopes only) | No |
| `analysis/color.py` | 83 | Hue and chroma stats, tint, neutral cast | Done (`analyse_rgb`, `cast_direction`, `CHROMATIC_C`) | No |
| `analysis/hues.py` | 46 | Eight colour bands as OKLCh sectors | Done (`CHANNELS`, `hue_channel_index`, `hue_channel`) | No |
| `analysis/scopes.py` | 57 | Hue, chroma, wheel binning (waveform/parade) | Partial (histograms; no waveform) | No |
| `analysis/palette.py` | 101 | k-means palette in OKLab (`default_rng`, seed 0) | No | No |
| `analysis/regions.py` | 55 | Single-pixel and region statistics | No | No |
| `analysis/skin.py` | 93 | Skin-candidate measurement (display rendering) | No | Constants only (`CB_SCALE`, `CR_SCALE`) |
| `analysis/tone.py` | 60 | Tonal metrics from L* (`gaussian_filter`) | No | No |
| `color/__init__.py` | 195 | D65, matrices, sRGB, OKLab, CIE Lab, display, delta E, circular mean | Done (per function, section 1b) | Used |
| `color/wheel.py` | 90 | Standard wheel <-> OKLab hue | Done (`wheel.rs`) | Used |
| `color/whitebalance.py` | 234 | Planckian, CCT/Duv, Bradford, neutral estimate, `apply_wb` | No | No (blocked by finding 3) |
| `color/icc.py` | 161 | ICC matrix/TRC parser | No | No (ingest, not to port) |
| `reference/__init__.py` | 136 | Reference and iteration colour comparison (`linear_sum_assignment`) | No | No |
| `looks/__init__.py` | 224 | Library loader (`looks.npz` / `looks.json`), `look_lut`, `match_looks` | No | No |
| `looks/cube.py` | 508 | 17^3 LUT, Hald resample, trilinear apply (`map_coordinates`) | No | No |
| `looks/_np_kernels.py` | 131 | NumPy fallback for the compiled kernels | No (rayon instead) | No |
| `looks/measure.py` | 156 | Photo fingerprint and look moves | No | No |
| `looks/advice.py` | 327 | Look moves to advice text | No | No |
| `looks/types.py` | 38 | Records | No | No |
| `match/__init__.py` | 20 | Exports | n/a | n/a |
| `match/transform.py` | 490 | Reference/moodboard match: LUT estimate, advice | No | No |
| `match/protect.py` | 111 | Protected-colour LUT | No | No |
| `match/alternatives.py` | 116 | Alternative colour directions | No | No |
| `match/progress.py` | 186 | Coach: pair export, SSIM, distribution | No | No |
| `match/series.py` | 81 | Series consistency, recipe sheet | No | No |
| `match/types.py` | 93 | Records | No | No |
| `people/__init__.py` | 283 | Opt-in local face, skin and body detection (ADR-13) | No | No |
| `ingest/__init__.py` | 4 | Exports | n/a | n/a |
| `ingest/loader.py` | 422 | Decode (Pillow, tifffile, rawpy), orientation, clipping stats | No (Python-specific) | No |
| `models.py` | 270 | Typed contracts | Partial (Rust structs in lx-chroma) | Used |
| `__main__.py` | 99 | Qt entry point | UI, not to port | No |
| `__init__.py` | 2 | Package marker | n/a | n/a |

### 1b. Non-UI modules: UI-only (not to port)

| Group | Files | LOC | Note |
|---|---:|---:|---|
| `ui/*.py` (top level) | 24 | 10,446 | PySide6 widgets, controllers, jobs, GPU (`gpu.py`, OpenGL via Qt), viewer, command palette, card render, theme |
| `ui/workspaces/*.py` | 11 | 5,239 | PySide6 workspaces (Analyse, Harmony, Looks, Match, Series, Space, Reference, ...) |

Some `ui/` files hold analysis-adjacent glue (`ui/explore.py`, `looks_jobs.py`, `match_jobs.py`, `wbpreview.py`). The
CLAUDE.md layout rule says UI holds no algorithms, so the algorithms sit in the modules above.

### 1c. lx-chroma public functions and their Python origins

| lx-chroma pub item | Python origin | Status |
|---|---|---|
| `analysis::CHROMATIC_C` | `analysis/color.py` `CHROMATIC_C = 0.03` | Done |
| `analysis::CHANNELS`, `hue_channel_index`, `hue_channel` | `analysis/hues.py` | Done |
| `analysis::cast_direction` | `analysis/color.py` `cast_direction` | Done |
| `analysis::analyse_rgb`, `analyse_rgba` | `analysis/engine.py` + `color.py` + `scopes.py` (colour subset); `harmony/probe.py` histograms for `probe_weights` (unverified) | Done (partial engine) |
| `analysis::analyse_xyz` | Probable `harmony/probe.py` path (unverified) | Done (origin unverified) |
| `analysis::AnalysisError`, `Analysis`, `CloudPoint`, `ChannelStats`, `Tint` | Rust-side; fields mirror `AnalysisResult` (`models.py`) | Done |
| `colour::D65`, `CIE_E`, `CIE_K` | `color/__init__.py` `D65`, `_CIE_E`, `_CIE_K` | Done |
| `colour::rgb_to_xyz_matrix` | `color/__init__.py` `rgb_to_xyz_matrix` | Done |
| `colour::srgb_decode`, `srgb_encode` | `color/__init__.py` `srgb_decode`, `srgb_encode` | Done |
| `colour::linear_srgb_to_xyz`, `xyz_to_linear_srgb` | `SRGB_TO_XYZ`, `XYZ_TO_SRGB` (matrices, not functions) | Done |
| `colour::linear_rec2020_to_xyz`, `xyz_to_linear_rec2020`, `linear_rec2020_to_oklab`, `oklab_to_linear_rec2020` | No ChromaScope origin (LUMINEXIS pipeline) | Done (not from Python) |
| `colour::xyz_to_oklab`, `oklab_to_xyz` | `color/__init__.py` | Done |
| `colour::lab_to_lch`, `xyz_to_cielab`, `y_to_lstar` | `color/__init__.py` | Done |
| `colour::circular_mean_deg` | `color/__init__.py` `circular_mean_deg` | Done |
| `colour` helpers `anchor_srgb_to_oklab`, `chroma`, `hue_deg` (private) | Probable `color/`, `wheel.py` (unverified) | Done |
| `rules::lstar_to_y`, `ev_between` | `advisor/rules.py` | Done |
| `rules::oklab_hue_to_hsv` | `advisor/rules.py` `oklab_hue_to_editor_hue` (name differs; behaviour match unverified) | Done |
| `wheel::oklab_to_wheel`, `wheel_to_oklab`, `wheel_name`, `ang_diff` | `color/wheel.py` | Done |
| `wheel::probe_wheel`, `saturated_srgb` (private) | `color/wheel.py` (probable) | Done |

Not yet ported, in `color/`: `bradford_cat`, `parametric_curve`, `delta_e_ok`, `xyz_to_display_srgb`, all of `whitebalance.py`.

## 2. Develop UI use of unported features

Sources: `docs/ui/V2-DESIGN.md` (Live wheel, colour strip, harmony advice, calibration) and `docs/ui/DEVELOP-UI.md`
(signature interactions 1 to 9, Looks panel, edit river, command bar). "Develop" = the LUMINEXIS Develop surface.

| Develop feature (source) | ChromaScope module(s) | State | Decision |
|---|---|---|---|
| Live wheel: photo cloud (V2 "Live wheel", P5-04) | `analysis` cloud (`analyse_rgb.cloud`), `harmony/probe.py` | Cloud done; probe not ported | Port (slice B). Calibration stays in P5-04 |
| Live wheel: relationship chips, fit % (V2 "Harmony advice") | `harmony/__init__.py`, `advisor/harmony_rules.py` | P5-09 | Port (P5-09) |
| Live wheel: ghost targets, "snap" preview (DEVELOP 5, 6) | `harmony/moves.py`, `advisor/harmony_rules.py` | Not ported | Port (slice B) |
| Colour strip: eight bands, marker at hue (V2 "Colour strip") | `analysis/hues.py` | Done | Use lx-chroma now |
| Colour strip readout "Blue 72% Aqua 28%" (V2 "Touch sample") | `harmony/maps.py` band weights (unverified) | Not ported | Port (slice B) |
| Pixel and region probe, 3x3 touch sample | `analysis/regions.py`, `harmony/maps.py: sample_pixel` | Not ported | Port (slice B) |
| Skin check (V2, DEVELOP) | `harmony/__init__.py: _skin`, `analysis/skin.py`, `advisor/skin_rules.py` | P5-09 for verdict; measurement not ported | Port measurement (slice A) |
| Skin: detect people (opt-in, ADR-13) | `people/__init__.py` | Not ported | Defer (slice E, owner decision) |
| White-balance advice (requested; not named in V2 or DEVELOP) | `color/whitebalance.py`, `advisor/wb_rules.py`, `harmony/probe.py: suggest_wb` | Not ported | Blocked by finding 3 |
| Hue moves, Hue Orbit drawing (DEVELOP ghost advice) | `harmony/moves.py` (numbers); `ui/hue_move.py` (drawing, not to port) | Not ported | Port numbers (slice B) |
| Series consistency (not in V2 or DEVELOP; LUMINEXIS batch is separate) | `harmony/series.py`, `match/series.py` | Not ported | Port maths (slice C); ingest and sheet not to port |
| Looks A/B panel, look browser (DEVELOP "Looks") | `looks/*` (library, `cube.py`, `measure.py`, `advice.py`) | Not ported | Port (slice D) |
| Match: reference, moodboard, protect, alternatives, coach | `match/*` | Not ported | Only if Develop adds match (unverified; DEVELOP does not name it) |
| Reference comparison | `reference/__init__.py` | Not ported | Port (slice C), only if needed |
| Palette (k-means) | `analysis/palette.py` (used by reference, regions) | Not ported | Port (slice C) |
| Tone field, tone zones (V2) | `analysis/tone.py` | Not ported | Verify: ADR-10 removed the Tone workspace; check LUMINEXIS's own tone path before porting |
| Waveform, parade scopes | `analysis/scopes.py` (waveform part) | Not ported | Not named by V2 or DEVELOP; verify |
| Colour Space 3D cloud, Harmony wheel, Looks browser, command palette, card, Markdown export | `ui/*`, `advisor/card.py`, `advisor/export.py` | UI-only | Not to port |
| Decode and ICC (`ingest/loader.py`, `color/icc.py`), `wbpreview.py`, `gpu.py` | Pillow, tifffile, rawpy, OpenGL via Qt | Python-specific | Not to port (LUMINEXIS owns decode and GPU; confirm) |

## 3. Dependencies

### 3a. numpy and scipy functions needing a Rust equivalent

| Function | Used by | Rust equivalent | Oracle notes |
|---|---|---|---|
| `scipy.ndimage.gaussian_filter1d` (sigma 4.0 degrees, `mode="wrap"`, truncate 4.0) | `harmony/__init__.py` (`_clusters`), `advisor/harmony_rules.py`, `harmony/series.py`, `match/transform.py` | Hand-written kernel with the same radius and normalisation; the `rustfft` or `ndarray` path is unnecessary | Tolerance. Bit-identical only if scipy's summation order is matched (unverified) |
| `scipy.ndimage.gaussian_filter` (sigma 1.5 and others, `mode="reflect"`) | `analysis/tone.py`, `match/progress.py` (SSIM) | 2-D separable Gaussian, reflect edges | Tolerance |
| `scipy.ndimage.zoom` (`order=1`, `grid_mode=True`) | `match/progress.py` (`_resize`) | Bilinear resampling | Tolerance |
| `scipy.ndimage.map_coordinates` (`order=1`, `mode="nearest"`) | `looks/cube.py` (LUT trilinear apply) | Trilinear sampling | Tolerance at f32 (1e-6) |
| `scipy.optimize.linear_sum_assignment` | `reference/__init__.py` (`_match_palettes`) | Hungarian: `pathfinding` crate or hand-written (crate availability unverified offline) | Assignment exact (except ties); cost tolerance |
| `numpy.random.default_rng` (PCG64, `integers`, `random`, `choice(p=)`) | `analysis/palette.py` (`_kmeans`), `harmony/explore.py` (`_systematic`, `_stratify`, `_weighted_index`, `_kmeans`) | Exact replica needs numpy's SeedSequence and PCG64 plus `Generator` algorithms. `rand_pcg` alone is not enough (unverified) | Exact only with a replica; otherwise assert on cluster quality, not on centres |
| `np.linalg.inv` (`XYZ_TO_SRGB`) | `color/__init__.py` | Constant in `colour.rs` already | Done |
| `np.cbrt`, `np.arctan2`, `np.clip`, `np.percentile`-type quantiles (`_linear_quantile`) | `color`, `harmony/probe.py`, `analysis/*` | `f64::cbrt`, `atan2`; quantile needs numpy's linear interpolation rule | Tolerance |
| `ThreadPoolExecutor` (`analysis/engine.py`, `tone.py`, `harmony/probe.py`, `maps.py`, `moves.py`, `looks/_np_kernels.py`) | Parallelism | rayon | Not an oracle concern |
| `numba` (optional, `looks/cube.py`) | Speed-up only | Not needed | Not an oracle concern |

### 3b. Model and data files

| Artifact | Size | Used by | Licence (per module docstring) | Port note |
|---|---:|---|---|---|
| `people/models/face_detection_yunet_2023mar.onnx` | 0.23 MB | `people` faces (OpenCV `FaceDetectorYN`) | MIT (OpenCV Zoo, per docstring) | Needs an ONNX runtime (unverified) |
| `people/models/human_segmentation_pphumanseg_2023mar.onnx` | 6.16 MB | `people` body mask (`cv2.dnn`) | Not stated in code; verify in `THIRD_PARTY.md` | Needs an ONNX runtime (unverified) |
| `people/models/selfie_multiclass_256x256.tflite` | 16.37 MB | `people` skin classes 2 and 3 (LiteRT) | Apache-2.0 (per docstring) | Needs a TFLite runtime (unverified) |
| `looks/data/looks.npz`, `looks.json` | ~12 MB dir incl. `.pyc` | 505 looks, 17^3 LUTs (`looks/__init__.py`) | Owner's data (not checked) | Read `npz` in Rust (unverified crate); bytes must match exactly |
| `harmony` / `looks` / `people` runtime deps | — | `cv2` (YuNet, dnn, `connectedComponents`, resize), `LiteRT` | — | Opt-in per ADR-13: disclosed, local, never uploads |

## 4. Proposed port order

Slice 1 is done. P5-09 is slice 2 and in progress. Slices 3 to 6 follow. Oracle strategy: **E** = exact on discrete
outputs (text, indices, booleans, bins), **T64** = f64 tolerance (1e-9 to 1e-12 unless noted), **T32** = f32 tolerance
(1e-6, the slice-1 histogram gate). Bit-identity is only a goal where the arithmetic is matched, and must be tested before
it is claimed.

| Slice | Modules | Oracle | Depends on | Notes |
|---|---|---|---|---|
| **2. P5-09** (in progress) | `harmony/__init__.py` (fit, clusters, skin verdict, `analyze_harmony`) + `advisor/harmony_rules.py` + `analysis/skin.py` constants | Discrete E (rotations, cluster bounds, order, priorities, advice text); scores and angles T64 | Slice 1 | Revise the "bit-identical" gate (finding 1). Port `CB_SCALE`, `CR_SCALE` (finding 2) |
| **3. Skin and WB** | `analysis/skin.py: compute`, `analysis/tone.py` (only if needed), `color/whitebalance.py`, `advisor/wb_rules.py`, `advisor/skin_rules.py`, `harmony/probe.py: suggest_wb` | Skin measurement T32; WB maths T64 (CCT/Duv, Bradford); advice text E | Slice 2 | WB advice is blocked until the owner resolves finding 3 |
| **4. Live wheel data** | `harmony/probe.py` (probe, `evaluate`), `harmony/maps.py`, `harmony/moves.py`, `harmony/explore.py` (cloud, landscape, regions) | Maps and arc masks E; probe histograms T32; moves gamut fit T64; explore clusters T32 on quality, E on counts if the RNG is replicated | Slices 2, 3 | Calibration of the wheel map stays in P5-04. Explore's k-means needs the RNG decision (section 3a) |
| **5. Series, palette, reference** | `harmony/series.py` (maths only, ingest excluded), `match/series.py` (numbers only), `analysis/palette.py`, `reference/__init__.py` | Hungarian assignment E (cost T64); palette E if the RNG is replicated, else cluster-quality T32; similarity T32 | Slices 2, 4 | Batch sheet (Markdown) and ingest stay in Python |
| **6. Looks and match** | `looks/*` (cube, measure, advice, `_np_kernels` replaced by rayon), `match/transform.py`, `match/protect.py`, `match/alternatives.py`, `match/progress.py` | Library bytes E; LUT apply T32 (trilinear); measure and advice text E; transform T32; SSIM and resize T32 | Slices 2, 5 | `looks.npz` reader to be chosen (unverified crate). Match is needed only if Develop adds it |
| **Deferred: people** | `people/__init__.py` | No numeric oracle; mask agreement on a labelled set (threshold to be agreed) | Owner decision (ADR-13), runtime choice | Keep opt-in, disclosed, local. The manual skin brush must stay available |

## 5. Unverified items

- Exact Python origin for `analyse_xyz`, `probe_weights`, `oklab_hue_to_hsv` (name differs), and the private `colour`/`wheel` helpers.
- Whether scipy's `gaussian_filter1d` can be matched bit for bit (summation order), and whether numpy's `default_rng` can be replicated exactly.
- Offline availability of Rust crates for a Hungarian solver, `.npz` reading, and ONNX/TFLite runtimes under `cargo --offline`.
- Licence of `human_segmentation_pphumanseg_2023mar.onnx` (not in the code; check `THIRD_PARTY.md`).
- Whether LUMINEXIS already has tone analysis, a waveform scope, ICC handling, and GPU rendering that would make the related ChromaScope modules redundant.
- Whether Develop will include Match, Reference, Series or Waveform (none is named in `V2-DESIGN.md` or `DEVELOP-UI.md`).
- Whether `lx-app` shows "Relationship fitting unavailable" at the stated line (`shell.slint:191`); not checked.
- Line counts come from `wc -l` on the working tree at the snapshot above. Counts were not re-checked after any later change.
