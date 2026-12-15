# P4-34 result: oracle fixtures for flip, crop, gamma, finalscale, colorout

Status: done, **every planned case captured** (36 plan cases, 1108 JSONs). No git, no GUI; edits only in
`tools/module_oracle/` (`c/dtbridge.{c,h}`, new `src/bin/p434.rs`), writes only under
`ports/fixtures/{flip,crop,gamma,finalscale,colorout}/` (git-ignored). Originals unchanged:
`p434` hashes the Z 6 II NEF and the Leica DNG before and after **every** run and prints
`originals unchanged: true` — `nikon_z6_2 1b67d158…621030` (P4-15's), `leica_m10 26be5e06…325f95e`, both equal
before and after the final clean capture, both OpenCL passes and all 36 `verify` re-captures.

**Harness.** New `src/bin/p434.rs`: `clean|capture|opencl|det|verify|validate|fields|interpolator|one` plus
`parsecheck`. Bridge additions (`dtb_p434_*`): one scratch pipe+piece per call driven by a `dtb_p434_t` (pipe type,
late scaling, display flags, focus, ROI, cache seeding, export ICC override, stored orientation and processed
dimensions), for ROI negotiation (`modify_roi_in/out`), `commit_params` + `output_format`, `process_plain` **and**
`process_cl` (own device lock, no hidden fallback), `distort_mask`, `distort_transform`/`backtransform`,
`tiling_callback`, colorout's piece layout and resolved ICC bytes, `legacy_params` through the framework's own
version chain with `self->dev` present or NULL, develop.c's history-row decisions, `dt_image_t.usercrop`, conf
get/set, the global display/proof/mode slots, the resolved interpolator, introspection fields, and two synthetic
ICC writers (matrix-shaper with per-channel TRC kind; Lab-PCS BToA-only CLUT).

**One process per case**, deadline 600 s (900 s OpenCL), as P4-22: `dt_init` is a singleton and these modules keep
file-static and pipe-global state. A case's own axes are then a cross product inside that process, one fixture per
probe.

| module | plan cases | JSONs | of which `__opencl` | files | size |
|---|---:|---:|---:|---:|---:|
| flip | 6 | 158 | 57 | 622 | 2.00 MB |
| crop | 6 | 12 | 0 | 30 | 1.38 MB |
| gamma | 6 | 55 | 0 | 157 | 0.83 MB |
| finalscale | 9 | 608 | 54 | 1943 | 98.60 MB |
| colorout | 9 | 275 | 0 | 863 | 55.47 MB |
| **total** | **36** | **1108** | **111** | **3615** | **158.29 MB** |

**Not captured: 78 probe rows, all finalscale, none a plan case.** (1) 42 rows — the plan's `faults` axis
(`horizontal`/`vertical plan allocation failure`): injecting a failure inside `_prepare_resampling_plan` would mean
replacing darktable's allocator; the no-fault geometry is captured for each value/scale and the fault rows say so.
(2) 28 rows — halo windows at overlap 16 whose expanded input leaves the frame; recorded with that reason rather
than clamped into a different rectangle. (3) 8 rows — upscale 1.25 on the device path: the module declines
(`DT_OPENCL_PROCESS_CL`, finalscale.c:145–153), which is the documented rejection, recorded per interpolator.
flip, crop, gamma and colorout have **no** not-captured rows.

**Directives now driven that `plan.rs` could not express.** Callback traces: flip's forward/inverse ROI (288 rows,
scales 0.5/0.73/1/1.5 against three origins × three extents) and its point maps (320 rows, counts 0/1/500/501
crossing the parallel threshold, specials one per call). Legacy blobs: flip v1→v2 with the complete composition
table — the plan's 11 user transforms against each stored raw orientation 0–7 and stored −1, once with the live
module (99 rows, all reproducing the source's own `merge_two_orientations` bit for bit) and once with `self->dev`
NULL as the preset path (99 rows), plus 11 no-image rows; 209 v1 rows in all. Plus the framework's row repair (16
rows: a disabled v1 row is replaced by the defaults and enabled, a disabled v2 row stays disabled —
`flip_repair_fired` vs `always_on_rule_fired` separate the two causes); crop v1→v2→v3 as a two-step chain (1080 rows;
a v1 blob reports `steps: 2`, a v2 blob `1`, a v3/unknown direct probe `return 1`). Gamma's byte output: 19 value
rows with distinct RGB and alpha, byte 3 prefilled 0xA5 and **preserved in every row**, plus the half-step lattice —
the nearest f32 to `(n+0.5)/255` and its two neighbours for n=0..254, 765 rows. Descriptive sweeps: crop's aligner
reductions are reproduced in the fixture beside the measured geometry; colorout's 8 TRC-sentinel combinations run on
synthetic ICC files whose bytes are saved, and its built-ins now save the **full** 3×65536-entry shaper LUT bits (48
of the 96 matrix-path fixtures carry a 786,432-byte `lut.f32`).

**Findings recorded.** (1) flip is a permutation on the ROI it is handed, not on the frame: 21/40 CPU tiles and
20/40 CL tiles are bitwise equal to the same rectangle of the full-frame output — every tile whose derived `roi_in`
equals the frame extent, and only those. That is the source behaviour the `TILING_FULL_ROI` flag exists for; no
tolerance asserted. (2) finalscale seams: 8/164 halo runs bitwise-equal, worst |Δ| 1.3729e-1 — the tap phase is
computed from the output origin and the input origin does not enter it, so a window that is not frame-aligned
filters different samples. (3) finalscale OpenCL vs CPU: 12/40 cases bit-identical, worst |Δ| 5.96e-7, mean ~1e-7 —
the CL vertical pass is a power-of-two local reduction, so its summation order differs; device, flags and
`delta_vs_cpu` sit in each row. (4) gamma's input-cache invalidation tracks the display flags exactly: 24/27 dispatch
rows invalidate a seeded cacheline, and the three that do not are the `none` flag set. (5) crop's focused BASIC
commit forces `[0,0,1,1]` and aspect 0 while copying both ratio fields — 25 focus rows, **0** with a nonzero aspect,
which is the dossier's claim measured. (6) colorout's `usercrop`, `LUT` and intent-publish paths agree with the
dossiers: `reload_defaults` maps `[top,left,bottom,right]` to `cx=usercrop[1]…ch=usercrop[2]`, and an export
override changes the output profile info while a PREVIEW pipe ignores it (36 metadata rows, one axis each).

**Determinism.** `det`: 5 cases per module, each twice from cold processes — 25/25 byte-identical and equal to the
fixture on disk. `verify`: all 36 cases twice, 72 cold captures, **0 differ**, including the legacy migrations and
the OpenCL halves re-captured in the `opencl` pass. Every JSON re-parses, carries no duplicate object keys, and its
buffer sizes match the geometry its own descriptors record: **0 problems** across 1108 files.

**Commands** (`tools/module_oracle`; bridge via MSYS2 as P4-04, then `cargo build --release --bin p434`):
`p434 clean` → `capture` → `opencl flip` → `opencl finalscale` → `det` → `verify` → `validate`; logs
`work/p434_<module>_<case>.{log,err}`, reports `work/p434_{capture,opencl,det,verify,validate}_*.txt`. Not covered:
masks/blending, multi-instance, tiled pipe phase from a real scheduler (tiles are the module's own rectangles),
colorout's `thread-tiles-and-lane-three` serial-vs-threaded split (both are the same partition in one process), and
the `$profile` RAW state P4-22 defined (all five modules here run in an RGB or Lab pipe).
