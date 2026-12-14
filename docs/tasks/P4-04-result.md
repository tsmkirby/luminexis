# P4-04 result: AgX / Filmic rgb / Base curve oracle fixtures

Status: done. No git, no GUI window. Originals unchanged (Leica `26be5e06…325f95e`, Z 6_2 `1b67d158…621030`, verified
before and after every run; `work/p404_hashes_*.txt`). Edited only `tools/module_oracle/`; wrote only under
`ports/fixtures/{agx,filmicrgb,basecurve}/` (git-ignored, `.gitignore:14`).

**Harness.** New `src/bin/plan.rs` drives both paths; `c/dtbridge.{c,h}` gained `dtb_process_direct` (one module's CPU
`process()` on a caller buffer, with a real pipe's profiles, ROI scale and `iscale`), `dtb_module_info` (introspection
`params_version` = the dossier's history version) and a multi-module `dtb_hook_process`. Params go in by introspection
field name, bools as 0/1, basecurve as `basecurve[ch][node].x|y`. Image cases reuse the p108 machinery unchanged
(`pre:<op>` taps, Fit 512, `dtb_commit_dump`, both images). Synthetic cases build the dossier's `$pixels` /
`$image` ramp|highlights|pyramid buffer and honour `$roi`/`$width`/`$height`/`$clippedCount`/`$outputProfile`/
`$workProfile`/`$pipe`, recording ROI scale, iscale, origin and full-buffer size in the JSON. CPU only in both paths.
- **One tonemapper per capture:** basecurve 44, sigmoid 45.3, agx 45.5, filmicrgb 46, and the default history has sigmoid
  on — so every capture disables the other three (`sibling_tone_mappers` in each JSON). Without it agx and filmicrgb got
  display-referred input instead of the scene-linear data their dossiers specify.
- **Direct path proven equal to the pipe** (`plan selftest`, 18 cases): pipe render vs `process()` on that same buffer at
  the reported scale/iscale → RGB bit-identical, max|d| 0e0, one `process()` call per render.
- **filmicrgb lane 3 is undefined** (dossier §GPU and compiler evidence: no final alpha copy; measured: two renders differ
  by ~1e-10 in lane 3, lanes 0..2 bit-identical). Zeroed and flagged as `alpha_lane`; compare RGB only.
- basecurve: LUT as `<case>.lut.f32`; `commit_data_hex` = `d[8..16]|d[262160..262192]` (first member is a heap pointer).

| module | planned | covered | Fit 512 | synthetic | full-res | JSONs | files | size | version |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| agx | 117 | 84 | 62 | 53 | 0 | 115 | 345 | 347 MB | 7 = dossier |
| filmicrgb | 163 | 139 | 112 | 83 | 2 | 197 | 591 | 2199 MB | 6 = dossier |
| basecurve | 113 | 58 | 28 | 44 | 2 | 74 | 296 | 1768 MB | 6 = dossier |

Full-resolution (`fit: 0`, native 5976×3984 / 6064×4040, both images, rendered twice): filmicrgb
`enable_highlight_reconstruction-1`, basecurve `norm-1-fusion-1`.

**Not captured** (names in `work/p404_*_agx_filmicrgb_basecurve.txt`): `$legacy` 23 and `$historyVersion` 3 (need
`legacy_params` on a packed old blob); `$preset` 14 and `$compareRegisteredPreset`+`$presetMetadata` 32 (basecurve's whole
preset/camera table — preset DB); `$picker`/`$picked` 16, `$effectiveExposureEV` 3, `$edit` 2 (GUI pickers and
`gui_changed` renormalisation); `$reloadCamera` 8 (`reload_defaults` with injected EXIF); `$exportConfig` 3 (agx
export-profile primaries); `$showMask` 3, `$tiling` 2, `$maskArgument` 1 (GUI mask view, scheduler, fast pipe); basecurve
`diagnostic-node-count-0/1` (commit reads `basecurve[0][nodes-1]`, undefined below 2 nodes); basecurve
`small-fusion-{6x9,1x1,1x19,19x1}` (darktable itself faults in the fusion border loops — isolated process, exit
`0xC0000005`, no fixture; the dossier predicts this class; `small-fusion-7x7` and `fusion-tile-odd` do capture). Those
plus `special-values*`, `duplicate-node-diagnostic` and agx `singular-outbound` ran each in its own process, status in
`work/p404_isolated_status.txt`.

**Clamping** (requested → committed, identical on both images): agx `curve_pivot_x` max `1` → `0.9999989867210388`;
`curve_toe_power` and `curve_shoulder_power` min `0` → `0.009999999776482582` (floor .01). Nothing else clamped or
rejected: params read back equal requested in all 382 plan-case fixtures (`plan validate`; the 4 full-res ones are
size-checked by `plan full`). Exempt as commit-derived rather than clamped: agx `curve_gamma` under `auto_gamma`, the
primaries when `disable_primaries_adjustments`/`completely_reverse_primaries` rewrites them, filmicrgb `contrast`
(old-spline floor) and `white_point_source` (observable only as `dynamic_range`; `d->white_source`/`max_grad` never written).

**Determinism.** `plan det`: 5 cases per module (3 Fit-512 + 2 synthetic) × 2 images = 10 rows each, 30 total — every
repeat bit-identical and bit-identical to the bytes already on disk. `plan verify` re-rendered all 377 image/synthetic
fixtures: all IDENTICAL. Not repeated by design: the 4 full-resolution fixtures (doubled inside `plan full` instead) and
the 12 isolated-process cases, of which 5 wrote a fixture and 7 wrote none (undefined output).

**Total size on disk: 4.31 GB, 1232 files.**

Command (PowerShell, from `tools/module_oracle`; `build.sh` via `C:\msys64\usr\bin\bash.exe -lc` with `/ucrt64/bin` on
PATH): `cargo build --release --bin plan`, then `plan.exe image` → `synthetic` → `isolated` → `full filmicrgb basecurve` →
`selftest` → `det` → `verify` → `validate` (each takes `[module …] [--case NAME]`; logs in `work/logs/`). Not covered at
all: OpenCL, masks/blending, tiling phase, multi-instance, and the picker/preset/legacy paths above.
