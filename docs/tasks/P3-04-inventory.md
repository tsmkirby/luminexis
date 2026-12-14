# P3-04 inventory: darktable pipe, Phase 1 panel modules, helpers, ChromaScope analysis

Status: done (read-only; repo intelligence by Haiku). No builds, no app run, no git. Sources: darktable 5.6.2 C under
`spikes/s4_dt_build/src/src`, `tools/module_oracle/work/tapnotes.txt`, `docs/tasks/P1-08-result.md`,
`spikes/s6_dt_bridge/work/manifest.json`, `docs/MIGRATION.md`, `docs/PHASE1-PLAN.md`, `docs/phase0/S2-result.md`,
ChromaScope source and tests. LOC = `wc -l` of the `.c` file. "cl" = a `process_cl(` definition is present in that
file. "intr" = direct SSE/AVX intrinsics in that file.

## 1. Default scene-referred pipe (what our bridge actually runs)

Confirmed by the oracle run history (`tapnotes.txt`, both corpus raws, workflow `scene-referred (sigmoid)` in
`tools/module_oracle/dtcfg/darktablerc:281`) and the S6 bridge manifest (same 11 ops).
`finalscale` is inserted by the pipe itself (`develop/pixelpipe_hb.c:3529`); it is not in the history list, so whether it
runs in every render is unverified here.

| op | file | LOC | cl | intr | Rust status |
|---|---|---:|:-:|:-:|---|
| rawprepare | iop/rawprepare.c | 945 | y | n | none |
| demosaic | iop/demosaic.c + iop/demosaicing/*.c | 1845 + 5961 | y | n | none (rawler eval P1-02; MIGRATION: last) |
| colorin | iop/colorin.c | 2090 | y | layout only (sse.h) | none |
| colorout | iop/colorout.c | 882 | y | layout only (sse.h) | none (display encode is Rust in lx-app) |
| gamma | iop/gamma.c | 345 | n | n | none |
| temperature | iop/temperature.c | 2250 | y | n | none (Phase 1 "easy") |
| highlights | iop/highlights.c | 1355 | y | n | none |
| channelmixerrgb | iop/channelmixerrgb.c | 4775 | y | layout only (sse.h) | none |
| exposure | iop/exposure.c | 1356 | y | n | dossier `docs/ports/exposure.md`; port P3-02 not started |
| flip | iop/flip.c | 631 | y | n | none |
| sigmoid | iop/sigmoid.c | 982 | y | layout only (sse.h) | dossier `docs/ports/sigmoid.md`; fixtures in `ports/fixtures/sigmoid` |
| finalscale (pipe-inserted) | iop/finalscale.c | 229 | y | n | none |

Notes:
- "layout only" means the file calls `pack_3xSSE_to_3x3` / `transpose_3xSSE` (and `mat3SSEinv`) from `common/sse.h`. The
  helper header itself has 28 intrinsic lines. The module source has no intrinsics of its own.
- Default-enable logic (source): rawprepare `default_enabled` for raw files only (`rawprepare.c:773`); highlights is
  conditional (`highlights.c:1195`); temperature is raw-only (`temperature.c:1184`); colorin is always on (`colorin.c:1688`).
- No pipe module has an SSE/AVX-intrinsic kernel of its own. No `process_sse2` / `process_avx` entry points were found.
- Modules with no `process_cl` (CPU only): gamma only among the pipe ops.

## 2. Phase 1 panel-map modules not in the default pipe

Panel map from `docs/PHASE1-PLAN.md`. "Vibrance" is served by colorbalancergb in the panel map, so `vibrance.c` (206 LOC)
is not a separate port unless the panel changes.

| op | file | LOC | cl | intr | Rust status |
|---|---|---:|:-:|:-:|---|
| colorbalancergb | iop/colorbalancergb.c | 2089 | y | n | port `ports/lx-op-colorbalancergb`, 16/18 within ~2e-5; JzAzBz path 7e-4 open |
| colorequal | iop/colorequal.c | 3168 | y | n | dossier `docs/ports/colorequal.md`; fixtures present |
| rgbcurve | iop/rgbcurve.c | 1953 | y | n | port `ports/lx-op-rgbcurve`; residual open (MIGRATION) |
| sharpen | iop/sharpen.c | 436 | y | n | bit-exact port `ports/lx-op-sharpen` (36/36); live swap P3-01 |
| toneequal | iop/toneequal.c | 3445 | n | n (comment only) | none |
| bilat (local contrast) | iop/bilat.c | 502 | y | n | none (needs `common/bilateral.c`, locallaplacian) |
| hazeremoval | iop/hazeremoval.c | 979 | y | n | none |
| denoiseprofile | iop/denoiseprofile.c | 3798 | y | via nlmeans_core.c (7 intr lines) | none |
| lens (lensfun) | iop/lens.cc | 4702 | y | n | none (C++; lensfun dependency) |
| cacorrect | iop/cacorrect.c | 1325 | n | n | none (default_enabled conditional, not in history) |
| crop | iop/crop.c | 1964 | y | n | none |
| grain | iop/grain.c | 558 | n | n | none |
| vignette | iop/vignette.c | 1105 | y | n | none |

## 3. Shared C helpers (port prerequisites)

| helper | LOC | intr lines | OpenCL refs | Used by (panel + pipe) |
|---|---:|---:|---:|---|
| common/colorspaces_inline_conversions.h | 1461 | 48 | 0 | gamma, demosaic, temperature, colorin, colorout, rgbcurve, colorequal, basecurve |
| common/colorspaces.c | 2657 | n/a | n/a | colorin, colorout, demosaic (via colorspaces.h) |
| common/iop_profile.c (+ .h, 494) | 1858 | n/a | n/a | colorin, colorout, channelmixerrgb, rgbcurve |
| common/colormatrices.c | 351 | n/a | n/a | colorin (camera matrices) |
| common/chromatic_adaptation.h | 529 | n/a | n/a | channelmixerrgb, colorbalancergb, colorequal |
| common/gamut_mapping.h | 189 | n/a | n/a | colorbalancergb |
| common/sse.h | 131 | 28 | 0 | colorin, colorout, channelmixerrgb, sigmoid (packed 3x3 layout) |
| common/math.h | 818 | 9 | 0 | many (demosaic, crop, grain, vignette, rawprepare) |
| common/gaussian.c (+ .h, 143) | 1133 | 0 | 43 | demosaic, colorequal, cacorrect; GPU kernels |
| common/bilateral.c (+ .h, 77) | 494 | 0 | in bilateralcl.c | bilat (GPU kernels in bilateralcl.c) |
| common/fast_guided_filter.h | 349 | 0 | 0 | highlights, toneequal |
| common/guided_filter.c | see tree | - | - | hazeremoval |
| common/box_filters.cc | 722 | 0 | 0 | highlights, hazeremoval |
| common/interpolation.c | 1577 | 0 | 27 | demosaic, crop, colorequal, toneequal |
| common/eigf.h | 309 | 0 | 0 | toneequal, colorequal |
| common/luminance_mask.h | 288 | 0 | 0 | toneequal |
| common/nlmeans_core.c | 809 | 7 | 0 | denoiseprofile |
| common/eaw.h | 62 | 0 | 0 | denoiseprofile |
| develop/imageop_math.h | 224 | 0 | 0 | almost every iop |
| develop/imageop.h | 701 | 0 | 0 | the iop interface (every module) |
| common/rgb_norms.h | 78 | 0 | 0 | rgbcurve, basecurve |

Port prerequisites (ordered by how many modules hit them): `imageop.h` / `imageop_math.h` (the iop contract and
tiling), `colorspaces_inline_conversions.h` + `colorspaces.c` + `iop_profile.c` (colour and ICC: needed by colorin,
colorout, channelmixerrgb, rgbcurve, colorbalancergb), `sse.h` (matrix layout), `gaussian.c` / `bilateral.c` /
`box_filters.cc` / `fast_guided_filter.h` (the local-filter family for highlights, toneequal, hazeremoval, bilat).

## 4. ChromaScope analysis to port to Rust (`lx-chroma`)

Scope: `chromascope/{color,analysis,harmony,advisor,reference}`. Excluded: `ui`, `ingest`, and also `looks`, `match`,
`people` (outside the requested scope; `tests/test_looks.py`, `test_match.py`, `test_people.py` cover them).

| file | LOC | main public functions | external deps | tests |
|---|---:|---|---|---|
| color/__init__.py | 195 | bradford_cat, rgb_to_xyz_matrix, srgb_encode/decode, xyz_to_oklab, oklab_to_xyz, xyz_to_cielab, lab_to_lch, delta_e_ok, circular_mean_deg, ToneCurve | numpy | test_verification_color, test_whitebalance |
| color/wheel.py | 90 | oklab_to_wheel, wheel_to_oklab, wheel_name, ang_diff | numpy, colorsys | test_moves, test_harmony, test_verification_harmony |
| color/whitebalance.py | 234 | planck_xy, cct_duv_to_xy, xy_to_cct_duv, wb_matrix, apply_wb, estimate_neutral, neutral_support | numpy | test_whitebalance, test_wb_harmony |
| color/icc.py | 161 | parse_icc, MatrixShaperProfile, builtin_srgb | numpy, struct (hand-rolled ICC parser) | test_verification_color |
| analysis/engine.py | 124 | analyze, Cancelled | numpy, concurrent.futures, threading | test_analysis, test_ui_smoke |
| analysis/color.py | 83 | compute, cast_direction | numpy | test_analysis |
| analysis/hues.py | 46 | hue_channel, hue_channel_index | numpy, colorsys | test_analysis, test_reference |
| analysis/palette.py | 101 | compute_palette, palette_relations | numpy | test_analysis |
| analysis/regions.py | 55 | region_stats, sample_pixel | numpy | test_analysis |
| analysis/scopes.py | 57 | compute | numpy | test_analysis |
| analysis/skin.py | 93 | compute, candidate_hue_span | numpy | test_skin, test_verification_harmony |
| analysis/tone.py | 60 | compute | numpy, scipy.ndimage | test_analysis |
| harmony/__init__.py | 486 | analyze_harmony, fit_relationships, fit_at, analysis_from_arrays, tonal_place, overlaps_skin_wheel | numpy, scipy.ndimage, math | test_harmony, test_verification_harmony |
| harmony/probe.py | 467 | ColourProbe, measured_weights, evaluate, suggest_wb | numpy, concurrent.futures | test_harmony, test_people, test_skin |
| harmony/explore.py | 727 | fit_landscape, region_summary, colour_cloud, colour_regions | numpy | test_explore, test_ui_innovation |
| harmony/maps.py | 335 | hue_map, sample_pixel, arc_mask, off_share | numpy, concurrent.futures | test_maps_series |
| harmony/moves.py | 237 | hue_moves, simulate_hue_move, is_hue_move | numpy | test_moves, test_looks |
| harmony/series.py | 240 | series_report, series_river, analyse_item | numpy, os (uses ingest.loader) | test_maps_series |
| advisor/__init__.py | 85 | advise | numpy | test_harmony, test_wb_harmony |
| advisor/harmony_rules.py | 328 | harmony_recommendations | numpy, scipy.ndimage | test_verification_harmony |
| advisor/skin_rules.py | 144 | skin_recommendations | numpy | test_verification_harmony |
| advisor/wb_rules.py | 112 | white_balance_recommendation, is_as_shot | none | test_wb_harmony, test_ui_innovation |
| advisor/card.py | 124 | card_data | none (os) | test_moves, test_maps_series |
| advisor/assessment.py | 76 | describe | none | (indirect) |
| advisor/export.py | 43 | to_markdown | none | test_harmony |
| advisor/rules.py | 33 | lstar_to_y, ev_between, oklab_hue_to_editor_hue | numpy, colorsys | test_verification_color |
| reference/__init__.py | 136 | compare, content_similarity | numpy, scipy.optimize (linear_sum_assignment, lazy import) | test_reference |
| **Total in scope** | **4877** | | | |

Notes: `harmony/series.py` depends on `ingest.loader` (out of scope); the port needs a seam there.

### Existing Rust spike: `spikes/s2_chroma_rs` (exists)

Crate `chroma_core`, std only. Files: `src/colour.rs` (83), `wheel.rs` (105), `histogram.rs` (82), `harmony.rs` (64),
`lut.rs` (86), `lib.rs` (5), total about 425 lines (S2-result). Oracle fixtures in `fixtures/` exported from ChromaScope
by `export_oracle.py`; tests in `tests/oracle.rs`.
Status per `docs/phase0/S2-result.md` (not re-run here, unverified now): sRGB/XYZ/OKLab 1e-5 pass; six relationship fits
pass (score diff 0.00031, rotation exact); LUT apply pass (1/255). **Open:** wheel table 1.07e-4 deg against 1e-5 deg, and
histogram L1 2.0e-5 against 1e-6. The spike attributes both to float32 evaluation order near the blue fold, and the
tolerances were not loosened. Python timing was not measured.
Not in the spike: `advisor`, `reference`, the `analysis` engine (tone, scopes, palette, regions, skin), `whitebalance`,
`icc`, `series`, `moves`, `explore`.

## 5. Suggested easy → hard order (suggestion, from size and complexity only)

Label: suggestion, not a plan. Sizes are LOC of the `.c` file.

| # | item | reasoning |
|---|---|---|
| 1 | ChromaScope `color/wheel.py` + `analysis/hues.py` + `advisor/rules.py` | ~170 LOC of pure maths; already partly in s2 spike |
| 2 | darktable `gamma` (345, CPU only) | trivial display-side pipe stage, no OpenCL |
| 3 | darktable `flip` (631) | geometry, no numeric kernel; checks the iop contract |
| 4 | ChromaScope `color/whitebalance.py`, `advisor/wb_rules.py`, `reference/` | 234 + 112 + 136 LOC; numeric but self-contained |
| 5 | darktable `temperature` (2250) | easy per Phase 1 plan; WB presets and matrices |
| 6 | darktable `exposure` (1356) | dossier and 21-case fixtures already exist (`ports/fixtures/exposure`) |
| 7 | darktable `sigmoid` (982) | dossier and 56-case commit sweep exist; more params than exposure |
| 8 | ChromaScope `analysis/*` (engine, scopes, palette, regions, tone, skin) and `harmony/__init__.py` | about 1,100 LOC; needs the colour core from steps 1 and 4 |
| 9 | darktable `sharpen` finish, `rgbcurve` residual, `colorbalancergb` JzAzBz | already ported; closes open residuals before new work |
| 10 | `harmony/probe.py`, `maps.py`, `moves.py`, `series.py`, `explore.py`, `advisor/harmony_rules.py` | about 2,500 LOC of higher-level harmony and advice; depend on everything above |
| 11 | darktable `colorin` (2090), `colorout` (882), `iop_profile.c` (1858) | ICC matrix/TRC; big surface, but a Rust ICC path (lcms2 per plan) may replace it |
| 12 | darktable `colorequal` (3168) | dossier and fixtures exist; LUT-heavy, several helpers |
| 13 | darktable `highlights` (1355), `hazeremoval` (979), `bilat` (502) | need the box, guided and bilateral helpers (section 3) |
| 14 | darktable `crop` (1964), `vignette` (1105), `grain` (558) | mostly geometry and per-pixel maths; grain is CPU-only and small |
| 15 | darktable `channelmixerrgb` (4775) | largest pipe op; colour-calibration matrices and adaptation |
| 16 | darktable `toneequal` (3445), `denoiseprofile` (3798) | large, depend on guided filter, eigf, nlmeans and noise profiles |
| 17 | darktable `cacorrect` (1325), `lens.cc` (4702) | optics; lens needs lensfun (C++); cacorrect is off by default in our pipe |
| 18 | darktable `rawprepare` (945), `demosaic` (7806 with demosaicing/) | last, per MIGRATION (keep rawler parity gate) |

## 6. Unverified

- Whether `finalscale` runs in every render (pipe-inserted at source level; not in the oracle history).
- Current `s2_chroma_rs` test status (last recorded in `docs/phase0/S2-result.md`; not re-run).
- Panel-map modules not measured for OpenCL kernels beyond the `process_cl(` definition check.
- SIMD classification is by grep of intrinsics and `*SSE` names only; no assembly review.
