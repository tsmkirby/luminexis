# P4-31 module census: darktable 5.6.2 image operations

Owner direction (2026-12-15): port every darktable module before new features (`docs/PORT-FOCUS.md`). Facts-only census (Haiku).

## Method and sources
- **Source tree:** `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\src` (the `release-5.6.2` tag, confirmed with `git describe`). `docs/MIGRATION.md` names no path; this checkout was found by search.
- **Module set:** every `src/iop/*.c` and `*.cc` file (96). Excluded as helpers, not modules: `ashift_lsd.c`, `ashift_nmsimplex.c`. 94 rows remain.
- **Op name:** the file basename (darktable's op id). Human name from `name()`.
- **Flags:** `DEPRECATED` and `HIDDEN` in each module's `flags()` body.
- **Default-enabled:** from `default_enabled` in `reload_defaults`, plus `dt_gui_presets_update_autoapply` with `scene-referred default`. Not executed. The default workflow was not confirmed (`plugins/darkroom/workflow`; `darktableconfig.xml` not found), so workflow-gated entries are unverified at runtime.
- **Pipeline position:** index in `v50_order` (`src/common/iop_order.c`, `DT_IOP_ORDER_VERSION 5`, RAW list). Exposure at 24 and colorin at 32 match the ADR-002 correction.
- **OpenCL:** `process_cl` present, plus the `.cl` file that defines the kernel names passed to `dt_opencl_create_kernel`. "kernel file not matched" means a kernel exists but its file was not resolved by name, so check the source.
- **LUMINEXIS status:** `docs/PORT-FOCUS.md` board only. "none" means not on the board. It does not mean unported.
- **Tiers:** P0 = default-on scene-referred pipeline; P1 = commonly used; P2 = niche or utility; X = deprecated flag (skip). P1/P2 are proposals by judgement. Unverified.
- **Licence:** darktable's own code is GPL-3.0-or-later (per the file headers). Per-file exceptions are in `docs/phase0/R2-darktable-internals.md`.

## Default-on scene-referred set (source-derived)
- **Always on:** colorin, colorout, gamma (hidden), finalscale (hidden), flip, plus overexposed and rawoverexposed (hidden display overlays).
- **Raw files:** rawprepare, temperature, highlights, demosaic.
- **Scene-referred autoapply:** exposure, channelmixerrgb.
- **One of three by workflow:** filmicrgb, sigmoid, AgX.

## The census table
| # | file | module (name()) | LOC | flags | default-enabled, scene-referred (source-derived, not run) | pipe pos (v5.0 RAW) | OpenCL (kernel file) | LUMINEXIS status | tier |
|---|---|---|---:|---|---|---:|---|---|---|
| 1 | rawprepare.c | raw black/white point | 945 | - | conditional (raw, not normalised) | 0 | yes (kernel file not matched) | exact | P0 |
| 2 | invert.c | invert | 507 | deprecated | no (not set; imageop default FALSE) | 1 | yes (kernel file not matched) | none | X |
| 3 | temperature.c | white balance | 2250 | - | conditional (raw) | 2 | yes (kernel file not matched) | exact | P0 |
| 4 | rasterfile.c | external raster masks | 783 | - | no | 3 | yes (kernel file not matched) | none | P2 |
| 5 | highlights.c | highlight reconstruction | 1355 | - | conditional (raw, rawprepare supported) | 4 | yes (kernel file not matched) | partial (opposed/linear/clip exact) | P0 |
| 6 | cacorrect.c | raw chromatic aberrations (name not parsed) | 1325 | - | conditional: FALSE / FALSE | 5 | no | none | P2 |
| 7 | hotpixels.c | hot pixels | 478 | - | no (not set; imageop default FALSE) | 6 | no | none | P1 |
| 8 | rawdenoise.c | raw denoise | 945 | - | no | 7 | no | none | P1 |
| 9 | demosaic.c | demosaic | 1845 | - | conditional (raw / mono sraw) | 8 | yes (capture.cl,demosaic_other.cl,demosaic_ppg.cl,demosaic_rcd.cl) | fixtures (RCD only, P4-30) | P0 |
| 10 | denoiseprofile.c | denoise (profiled) | 3798 | - | no (not set; imageop default FALSE) | 9 | yes (kernel file not matched) | none | P1 |
| 11 | bilateral.cc | surface blur | 393 | - | no (not set; imageop default FALSE) | 10 | no | none | P2 |
| 12 | rotatepixels.c | rotate pixels | 358 | hidden | conditional: rx or ry nonzero | 11 | no | none | P2 |
| 13 | scalepixels.c | scale pixels | 287 | - | no (not set; imageop default FALSE) | 12 | no | none | P2 |
| 14 | lens.cc | lens correction | 4702 | - | no (not set; imageop default FALSE) | 13 | yes (kernel file not matched) | none | P1 |
| 15 | cacorrectrgb.c | chromatic aberrations | 755 | - | no (not set; imageop default FALSE) | 14 | no | none | P1 |
| 16 | hazeremoval.c | haze removal | 979 | - | no (not set; imageop default FALSE) | 15 | yes (kernel file not matched) | none | P1 |
| 17 | ashift.c | rotate and perspective | 6191 | - | no | 16 | yes (kernel file not matched) | none | P1 |
| 18 | flip.c | orientation | 631 | - | yes (unconditional); 'auto' preset autoapply | 17 | yes (basic.cl) | none | P0 |
| 19 | enlargecanvas.c | enlarge canvas | 449 | - | no (not set; imageop default FALSE) | 18 | no | none | P2 |
| 20 | overlay.c | composite | 1188 | - | no (not set; imageop default FALSE) | 19 | yes (kernel file not matched) | none | P2 |
| 21 | clipping.c | crop and rotate | 3343 | deprecated | no (not set; imageop default FALSE) | 20 | yes (basic.cl) | none | X |
| 22 | liquify.c | liquify | 3773 | - | no (not set; imageop default FALSE) | 21 | yes (kernel file not matched) | none | P1 |
| 23 | spots.c | spot removal | 902 | deprecated | no | 22 | no | none | X |
| 24 | retouch.c | retouch | 4730 | - | no (not set; imageop default FALSE) | 23 | yes (kernel file not matched) | none | P1 |
| 25 | exposure.c | exposure | 1356 | - | autoapply 'scene-referred default' (raw, scene-referred workflow) | 24 | yes (kernel file not matched) | exact | P0 |
| 26 | mask_manager.c | mask manager | 130 | hidden | no (not set; imageop default FALSE) | 25 | yes (kernel file not matched) | none | P2 |
| 27 | tonemap.cc | tone mapping | 239 | deprecated | no (not set; imageop default FALSE) | 26 | no | none | X |
| 28 | toneequal.c | tone equalizer | 3445 | - | no (not set; imageop default FALSE) | 27 | no | fixtures | P1 |
| 29 | crop.c | crop | 1964 | - | no (not set; imageop default FALSE) | 28 | yes (kernel file not matched) | none | P1 |
| 30 | graduatednd.c | graduated density | 1086 | - | no (not set; imageop default FALSE) | 29 | yes (extended.cl) | none | P1 |
| 31 | profile_gamma.c | unbreak input profile | 660 | - | no (not set; imageop default FALSE) | 30 | yes (kernel file not matched) | none | P2 |
| 32 | equalizer.c | legacy equalizer | 245 | deprecated | no | 31 | no | none | X |
| 33 | colorin.c | input color profile | 2090 | - | yes (unconditional) | 32 | yes (kernel file not matched) | exact (matrix) | P0 |
| 34 | channelmixerrgb.c | color calibration | 4775 | - | autoapply 'scene-referred default' (matrix, scene-referred workflow) | 33 | yes (kernel file not matched) | fixtures | P0 |
| 35 | diffuse.c | diffuse or sharpen | 1916 | - | no (not set; imageop default FALSE) | 34 | yes (kernel file not matched) | none | P1 |
| 36 | censorize.c | censorize | 434 | - | no (not set; imageop default FALSE) | 35 | yes (kernel file not matched) | none | P1 |
| 37 | negadoctor.c | negadoctor | 1078 | - | no (not set; imageop default FALSE) | 36 | yes (kernel file not matched) | none | P1 |
| 38 | blurs.c | blurs | 1032 | - | no (not set; imageop default FALSE) | 37 | yes (kernel file not matched) | none | P1 |
| 39 | primaries.c | rgb primaries | 432 | - | no (not set; imageop default FALSE) | 38 | yes (kernel file not matched) | none | P1 |
| 40 | nlmeans.c | astrophoto denoise | 460 | - | no (not set; imageop default FALSE) | 39 | yes (kernel file not matched) | none | P1 |
| 41 | colorchecker.c | color look up table | 1638 | - | no | 40 | yes (kernel file not matched) | none | P1 |
| 42 | defringe.c | defringe | 429 | - | no (not set; imageop default FALSE) | 42 | no | none | P1 |
| 43 | atrous.c | contrast equalizer | 1817 | - | no (not set; imageop default FALSE) | 43 | yes (atrous.cl) | none | P1 |
| 44 | lowpass.c | lowpass | 589 | - | no (not set; imageop default FALSE) | 44 | yes (kernel file not matched) | none | P2 |
| 45 | highpass.c | highpass | 365 | - | no (not set; imageop default FALSE) | 45 | yes (kernel file not matched) | none | P2 |
| 46 | sharpen.c | sharpen | 436 | - | no (not set; imageop default FALSE) | 46 | yes (kernel file not matched) | exact | P1 |
| 47 | colortransfer.c | color transfer | 415 | deprecated | no (not set; imageop default FALSE) | 47 | no | none | X |
| 48 | colormapping.c | color mapping | 1051 | - | no (not set; imageop default FALSE) | 48 | yes (kernel file not matched) | none | P1 |
| 49 | channelmixer.c | channel mixer | 761 | deprecated | no (not set; imageop default FALSE) | 49 | yes (extended.cl) | none | X |
| 50 | basicadj.c | basic adjustments | 1548 | deprecated | no (not set; imageop default FALSE) | 50 | yes (kernel file not matched) | none | X |
| 51 | colorharmonizer.c | color harmonizer | 1673 | - | no (not set; imageop default FALSE) | 51 | yes (kernel file not matched) | none | P1 |
| 52 | colorbalance.c | color balance | 2026 | - | no (not set; imageop default FALSE) | 52 | yes (kernel file not matched) | none | P2 |
| 53 | colorequal.c | color equalizer | 3168 | - | no (not set; imageop default FALSE) | 53 | yes (colorequal.cl) | partial (commit exact, pixel residual) | P1 |
| 54 | colorbalancergb.c | color balance rgb | 2089 | - | no (not set; imageop default FALSE) | 54 | yes (kernel file not matched) | partial (~1e-5) | P1 |
| 55 | rgbcurve.c | rgb curve | 1953 | - | no (not set; imageop default FALSE) | 55 | yes (kernel file not matched) | partial (~1e-5) | P1 |
| 56 | rgblevels.c | rgb levels | 1540 | - | no (not set; imageop default FALSE) | 56 | yes (kernel file not matched) | none | P1 |
| 57 | basecurve.c | base curve | 2151 | - | no (display-referred autoapply only) | 57 | yes (kernel file not matched) | partial (55/74) | P1 |
| 58 | filmic.c | filmic | 1672 | deprecated | no | 58 | yes (kernel file not matched) | none | X |
| 59 | sigmoid.c | sigmoid | 982 | - | autoapply 'scene-referred default' when workflow=sigmoid | 59 | yes (kernel file not matched) | exact | P0 |
| 60 | agx.c | AgX | 2844 | - | autoapply 'scene-referred default' when workflow=AgX | 60 | yes (agx.cl) | exact (slow, gate not met) | P0 |
| 61 | filmicrgb.c | filmic rgb | 4757 | - | autoapply 'scene-referred default' when workflow=filmic (default_enabled FALSE) | 61 | yes (kernel file not matched) | partial (28/197) | P0 |
| 62 | lut3d.c | LUT 3D | 1807 | - | no (not set; imageop default FALSE) | 62 | yes (kernel file not matched) | none | P1 |
| 63 | colisa.c | contrast brightness saturation | 285 | deprecated | no (not set; imageop default FALSE) | 63 | yes (kernel file not matched) | none | X |
| 64 | tonecurve.c | tone curve | 1970 | - | no (not set; imageop default FALSE) | 64 | yes (kernel file not matched) | none | P1 |
| 65 | levels.c | levels | 999 | deprecated | no (not set; imageop default FALSE) | 65 | yes (kernel file not matched) | none | X |
| 66 | shadhi.c | shadows and highlights | 705 | - | no (not set; imageop default FALSE) | 66 | yes (kernel file not matched) | none | P1 |
| 67 | zonesystem.c | zone system | 816 | deprecated | no (not set; imageop default FALSE) | 67 | yes (kernel file not matched) | none | X |
| 68 | globaltonemap.c | global tonemap | 658 | deprecated | no (not set; imageop default FALSE) | 68 | yes (extended.cl) | none | X |
| 69 | relight.c | fill light | 273 | deprecated | no (not set; imageop default FALSE) | 69 | yes (extended.cl) | none | X |
| 70 | bilat.c | local contrast | 502 | - | no (not set; imageop default FALSE) | 70 | yes (kernel file not matched) | none | P1 |
| 71 | colorcorrection.c | color correction | 509 | - | no (not set; imageop default FALSE) | 71 | yes (basic.cl) | none | P1 |
| 72 | colorcontrast.c | color contrast | 327 | - | no (not set; imageop default FALSE) | 72 | yes (extended.cl) | none | P1 |
| 73 | velvia.c | velvia | 292 | - | no (not set; imageop default FALSE) | 73 | yes (extended.cl) | none | P1 |
| 74 | vibrance.c | vibrance | 206 | deprecated | no (not set; imageop default FALSE) | 74 | yes (extended.cl) | none | X |
| 75 | colorzones.c | color zones | 2965 | - | no | 75 | yes (kernel file not matched) | none | P1 |
| 76 | bloom.c | bloom | 399 | - | no (not set; imageop default FALSE) | 76 | yes (kernel file not matched) | none | P1 |
| 77 | colorize.c | colorize | 377 | - | no (not set; imageop default FALSE) | 77 | yes (extended.cl) | none | P1 |
| 78 | lowlight.c | lowlight vision | 832 | - | no (not set; imageop default FALSE) | 78 | yes (kernel file not matched) | none | P1 |
| 79 | monochrome.c | monochrome | 603 | - | no (not set; imageop default FALSE) | 79 | yes (kernel file not matched) | none | P1 |
| 80 | grain.c | grain | 558 | - | no (not set; imageop default FALSE) | 80 | no | none | P1 |
| 81 | soften.c | soften | 393 | - | no (not set; imageop default FALSE) | 81 | yes (kernel file not matched) | none | P1 |
| 82 | splittoning.c | split-toning | 536 | - | no (not set; imageop default FALSE) | 82 | yes (kernel file not matched) | none | P1 |
| 83 | vignette.c | vignetting | 1105 | - | no (not set; imageop default FALSE) | 83 | yes (extended.cl) | none | P1 |
| 84 | colorreconstruction.c | color reconstruction | 1266 | - | no (not set; imageop default FALSE) | 84 | yes (kernel file not matched) | none | P1 |
| 85 | finalscale.c | scale into final size | 229 | hidden | yes (unconditional, hidden) | 85 | yes (kernel file not matched) | none | P0 |
| 86 | colorout.c | output color profile | 882 | - | yes (unconditional) | 86 | yes (kernel file not matched) | none | P0 |
| 87 | clahe.c | old local contrast | 341 | deprecated | no | 87 | no | none | X |
| 88 | overexposed.c | overexposed | 432 | hidden | yes (unconditional, hidden) | 88 | yes (kernel file not matched) | none | P2 |
| 89 | rawoverexposed.c | raw overexposed | 444 | hidden | yes (unconditional, hidden) | 89 | yes (kernel file not matched) | none | P2 |
| 90 | dither.c | dither or posterize | 749 | - | no (not set; imageop default FALSE) | 90 | no | none | P2 |
| 91 | borders.c | framing | 1042 | - | no (not set; imageop default FALSE) | 91 | yes (kernel file not matched) | none | P2 |
| 92 | watermark.c | watermark | 1562 | - | no (not set; imageop default FALSE) | 92 | no | none | P2 |
| 93 | gamma.c | display encoding | 345 | hidden | yes (unconditional, hidden) | 93 | no | none | P0 |
| 94 | useless.c | silly example (template, not a user module) | 729 | - | conditional: FALSE / TRUE | not in v5.0 list | no | none | X |

Counts: P0 14, P1 46, P2 17, X 17 (deprecated flag). `useless.c` is darktable's template module, not a user module, and is tiered X. `neutral` has no file (it is a pseudo-entry in the order list).

## AI / learned denoise (in scope per owner, 2026-12-15)
darktable 5.6.2 **does** contain AI denoise. Found under:
- `src/common/ai/restore.c|.h`, `restore_common.h`: generic AI restore environment, model lifecycle and tiling.
- `src/common/ai/restore_rgb.c|.h`: RGB denoise plus upscale, with a DWT-filtered detail pass. Model: "denoise" (e.g. NIND UNet per `restore.h` comments).
- `src/common/ai/restore_raw_bayer.c|.h`: raw denoise for Bayer. Model: RawNIND UtNet2 on pre-demosaic CFA data.
- `src/common/ai/restore_raw_linear.c|.h`: raw denoise for linear (X-Trans and the like). Model: RawNIND (dedicated X-Trans model variant mentioned in `restore.c`).
- `src/ai/backend.h`, `backend_common.c`, `backend_onnx.c`: the backend. Runtime is **ONNX Runtime** (`cmake/modules/FindONNXRuntime.cmake`, optional build, `USE_AI`; `tools/ai/install-ort-*.{sh,ps1}`).
- `src/libs/neural_restore.c`: the UI panel (before/after, draggable divider).
- `src/gui/preferences_ai.c`: model list with `license` and `training data license` fields, read from each downloaded model's manifest.
- `src/common/ai/segmentation.c|.h`: AI segmentation (used for masks, not denoise).
- Tests: `src/tests/unittests/ai/test_ai_backend.c`, `models/test-multiply*` (toy models).

**Model licences:** not stated in the source tree. The licence is per downloaded model package (`card->license`, `card->training_data_license`) and is not in the 5.6.2 tree. **Unverified.** To check, read the RawNIND and NIND model package manifests, or the preferences_ai model cards at runtime.

**Non-AI denoise, for contrast:** `denoiseprofile.c` (profiled wavelet/NLM), `nlmeans.c` (astrophoto), `rawdenoise.c` (wavelet, raw). `rawdenoise.c` is not AI, and its default-enabled is FALSE.

## Next 10 modules to dossier and port (excluding the board)
Ordering: default-on pipeline gaps first, then small self-contained modules, then the larger ones that need dossiers.
1. **flip** (P0, S): default-on orientation, needed by every edit, trivial geometry.
2. **colorout** (P0, M): default-on output colour transform. Without it there is no display output. Not on the board, though colorin is.
3. **gamma** (P0 hidden, S): display encoding, default-on. Pairs with colorout.
4. **finalscale** (P0 hidden, S-M): default-on output resize, needed for export parity.
5. **crop** (P1, S): geometry, used in most edits, self-contained.
6. **shadhi** (P1, S-M): shadows and highlights, a common tone move with a small parameter set.
7. **bilat** (P1, S-M): local contrast, common, and on the R2 presence list.
8. **atrous** (P1, M): contrast equaliser, common, a-trous wavelets.
9. **denoiseprofile** (P1, H): the most-used detail module. Needs a dossier, and it touches the AI-denoise decision above.
10. **lens** (P1, H): lensfun-backed correction. Needs a dossier for the lensfun dependency first.

Reasoning is one line each and the ordering is a proposal. Items 2 and 9 are the ones the owner should confirm first.

## Unverified items
- Default workflow setting (filmic, sigmoid or AgX) and the runtime default-enabled set.
- Per-file DEPRECATED and HIDDEN flags are read from `flags()`, not by loading darktable.
- Tiers P1 and P2 are proposals.
- AI denoise model licences (not in the tree).
- OpenCL kernel-file mapping for entries marked "kernel file not matched".
