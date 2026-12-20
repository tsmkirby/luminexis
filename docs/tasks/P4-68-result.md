# P4-68 Phase B — highlights

## LCh — in progress

Source dossier: highlights.c:814–1009 dispatch, 887 clip magic, 958–965 LCh selection, 1002–1008 processed maximum; hlreconstruct/lch.c:33–139 Bayer 2x2 reconstruction, 141–260 X-Trans ring clipping and 3x3 neighbourhood maximum/mean. Both use ROI-relative CFA. Borders clamp and unclipped sites copy. The C long-double constants require checking shipped arithmetic before Rust implementation. The segmentation helper is included directly in the highlights TU (highlights.c:319–324); distance_transform.c is a separate TU.

Inventory: the local fixture directory currently contains 78 JSON files, including 68 synthetic pixel cases according to the existing test. The spec's larger mode counts will be checked against the actual files before acceptance.
 
Shipped-TU proof (cref/build.py): highlights .text 108480 bytes, SHA-256 7c4db9111e69de16e86ff3260203700134833e856304655e56ec1612e34aeca8; distance_transform .text 1984 bytes, SHA-256 f8225cd0685b2492e222a17c017af6f41353ee3a1f5299b73b00b7ad45cbbe31. Both byte-identical to shipped objects. The replay driver required an empty raster-user and piece-raster hash table (imageop.c:3604–3651). After setup, replay.py 1 passed both 136x118 LCh fixtures, 32096 lanes, zero differences.

Lowering: highlights.gimple:7100–7220 and 8378–8478 show left-associated L sum, reciprocal multiplications for /3 and /6, f32 numerator/denominator and scalar square root; highlights.asm:23bc–255b shows x87 extended-precision multiplication for chroma and the inverse red/green transform, scalar divss/sqrtss, no hardware estimate. No reductions across pixels. The source and generated reference follow GPL-3.0-or-later.

LCh Rust gate: LX_THREADS=1 and unset, cargo test --offline --release --manifest-path ports/lx-op-highlights/Cargo.toml -- --test-threads=1 each exit 0, 30/30 tests passed. LCh now cannot fall through the inert-copy check. The available captures are copy-only; they do not independently verify active reconstruction. Rust uses f64 for the source's extended-precision sites, so rare x87 rounding cases remain unverified. LCh fixture gate PASS; active-path parity remains to be established.

## Inpaint colour — in progress

Source: highlights.c:911–955 computes per-channel clip thresholds and orders row forward/reverse, then column forward/reverse passes. inpaint.c:19–49 X-Trans interpolation helper, 51–191 X-Trans ratios and diagonal green-block handling, 193–290 Bayer ratio scan. Each scan's state is independent, but inter-pass addition order is significant. Standalone replay.py 2: 2/2 available fixtures (32096 lanes) exact.

Inpaint lowering: highlights.gimple:17750–18330 and 24347–24706 show scalar divisions, ratio * 3 followed by addition and multiplication by 0.25; all four scans use the same operation ordering. No cross-line reduction. Rust gate LX_THREADS=1 and unset, each 30/30, exit 0. Inpaint now cannot fall through the inert-copy check. As with LCh the captured inputs are inert; active-path validation remains outstanding.

## Segmentation — in progress

The available local fixture directory has 38 segmentation JSON files and 11 Laplacian JSON files, versus 114 and 33 in the task text. No fixture files were modified.

Segmentation standalone replay.py 4: 38/38 existing fixtures, 2,321,914 lanes, zero differences. Most importantly, the LCh/inpaint fixture maxima are 1.8310827726963907e-5, against clip thresholds 1 / 0.987. The purported clipped stripe data were captured after an apparent extra raw normalization. These fixtures cannot validate active reconstruction. For segmentation, segbased.c:449–755 calls the opposed keep path, constructs coarse colour planes, then skips recovery at anyclipped < 20; active candidate selection, flood fill, and recovery will require live-clipped probes. No undefined cases have been excluded.

Supplemental live-path gates for the first two modes: replay.py 1 --active and replay.py 2 --active multiply the captured plane by 65535 and save the resulting diagnostic inputs and shipped-TU outputs under cref. The RGGB/X-Trans LCh probes change 32/34 lanes; RGGB/X-Trans inpaint probes change 225/225. All four compare bit-for-bit via active_lch_and_inpaint_replay_is_bit_identical. Both complete Rust suites with the added test pass 31/31, LX_THREADS=1 and unset. Original fixtures remain untouched. This establishes active parity on the available stripe data.

Additional shipped-TU proof for the segmentation recovery dependencies, using the same compile-command rebuild and section comparisons: gaussian.c 30688 bytes SHA-256 c14c20ff09f6b1bef9fa63269c886ea2acc5868a616fdfa223d1e18dfe39f891; box_filters.cc 26048 bytes SHA-256 88976f9e2558790c7234d177d06d2a2919582bb434aa5001304058c695dffd84. Both identical. The first supplemental segmentation replay (RGGB mode_4) changes 196 lanes. Segmentation recovery remains in progress.

Segmentation candidate stage implemented in segments.rs, segmentation.rs and generated morphology.rs (the exact dilation rings from source). Trace build trace_segments.py, with LX_CREF_MODE=trace replay.py 4 --active RGGB mode_4, confirms 1277 clipped coarse values, an all-clipped region, recovery disabled, segment counts 6/8/6; traced and uninstrumented output byte identical. The original probe has 0 clipped coarse values. The active strength_0p8 probe has recovery enabled, segment counts 6/3/4 and max_distance 7, but the traced recovery output differs from the uninstrumented output. Repeated uninstrumented output hashes are stable (SHA-256 1edb4aaf045af86e2ca1dfee59acfff699ab6d40cbe8a2b5071298a1ccf97aab). Do not use the trace output as an oracle for recovery until resolved.

Candidate gate: all 32 supplemental variants with recovery disabled (recovery=0 or strength=0) compare at tolerance zero. Initially 9 RGGB candidate variants each differed in 720 lanes. Replacing the existing port's f64 cube-root helper with Rust f32::cbrt at the segmentation sites (shipped GIMPLE explicitly calls cbrtf, e.g. 28539 and 29566) eliminated all differences. GIMPLE 10381–10551 gives reassociated 21-sample mean and packed variance, 29640–29652 gives reconstruction cube. This is an observed active candidate gate, not a recovery gate. Of 38 scaled samples two X-Trans variants have no output changes even after normalization, and are still compared. Recovery variants remain unported and the SEGMENTS inert-copy guard has not been removed.

### Recovery gate PASS (serial shipped oracle)

The trace discrepancy is explained by concurrent candidate-stage writes: segbased.c:589-609 assigns plane[color][o] from multiple raw sites mapping to the same coarse cell. The shipped output has multiple observed hashes under 32 threads. With OMP_NUM_THREADS=1 the uninstrumented RGGB strength_0p8 output is BD27EFE4095183C6BCBEDA1AC5AC69BC2FF9F05C495E2FE58CDDFC5D0D563B97, exactly matching the source trace. Replay now verifies tracing against the matching thread-count oracle, not a different thread count. An independent driver import-table hook captures Gaussian and box-filter inputs/outputs without changing the shipped-identical highlights code; hooked serial output is byte-identical to unhooked serial output. Rust uses deterministic row-major last-writer semantics. Recovery-enabled comparisons use the serial shipped TU .active.1.out.f32; recovery-disabled comparisons retain the existing .active.out.f32 files. No tolerance changed and all 38 probes are compared. Parallel C recovery is not a deterministic oracle.

Recovery arithmetic: highlights.asm:48e4-4901 distributes the ring expression into mean * powf(distance,-attenuation) + mean, despite the earlier GIMPLE form. box_filters.asm:440-674 gives packed initial horizontal sums, scalar divisions at window edges, and new-minus-old bulk updates; 740-1095 gives packed and scalar vertical paths. The existing toneequal multi-channel box mean was inappropriate for these single-channel calls; local boxfilter.rs transcribes this lowering. On RGGB strength_0p8 all traced planes match: luminance input/output, distance, initial gradient, both rings and both box passes, recovered plane and final gradient. All 38 active variants pass, including two inert scaled X-Trans candidates. Correction to previous inventory: 18 recovery-disabled variants (16 RGGB and 2 X-Trans), 20 enabled.

Full Rust gate: LX_THREADS=1 and unset, cargo test --offline --release --manifest-path ports/lx-op-highlights/Cargo.toml -- --test-threads=1, both exit 0 (32/32 tests). SEGMENTS removed from inert-copy guard; original synthetic fixtures still checked at tolerance zero. Active probe outputs retained separately from original captures.

## Guided Laplacian - PASS

Source dossier: highlights.c:981-987 supplies processed-maximum-scaled channel clips; laplacian.c:43-177 bilinear Bayer interpolation and clip flags, 179-200 opacity remosaic, 202-377 local guide regression, 379-511 chromaticity heat diffusion, 513-584 wavelet scale loop, 586-685 allocation, white balance, mask feathering, downsample and repeated RGB/chroma passes. common/bspline.h:41-52 equivalent radius, 68-105 sparse scalar product, 109-208 separable B-spline decomposition with negative clipping and high-frequency subtraction. common/fast_guided_filter.h:94-153 bilinear resize, develop/noise_generator.h:31-65 and 196-230 deterministic per-site Poisson noise. The already proven highlights TU includes these inline helpers; the linked box_filters TU was independently proven identical in the segmentation gate.

Standalone replay initially failed before computation in imagebuf.c:113: the headless module descriptor lacked flags callbacks required by imageop.c:1167-1185 and 1287-1309. driver.c now populates the real shipped module and shared-object flags/name/gui_init pointers; gui_init is never called and gui_data stays null. Unmodified TU replay mode 3: 11/11 original fixtures exact (672133 lanes); all 11 supplemental active probes change 10479 of 61103 lanes each. OMP_NUM_THREADS=1 and 32 active replay outputs identical for all 11 probes.

Lowering: highlights.gimple:22830-23052 gives distinct vertical/horizontal five-tap sum orders. 18795-18900 gives reciprocal-times-dimension coordinate scale. 15915-16040 gives mean and variance sums before multiplying by 1/9; 16100-16260 gives guide-channel covariance and in-place regression. 15170-15205 and 23680-23730 give reciprocal normalization of RGB ratios; using independent divisions caused thousands of one-ULP errors. 53200-53395 eliminates intermediate square roots and uses the packed four-term radius sum plus a grouped prior-scale sum, with the recursive three-step helper at 32790-32922 (assembly c690-c7b6). Preserving these roundings eliminated the remaining accumulated differences at 30 iterations and large scales. Source trace for iterations_1 was gated against the uninstrumented output before comparison: interpolation, blurred mask, both downsampled planes and all RGB low-frequency planes were identical during debugging. After reciprocal normalization, the final reconstructed and upsampled planes were exact for that probe. The final radius lowering is taken from the shipped code, not the instrumented compiler's radius expression.

Rust implementation: laplacian.rs, using the existing four-channel box mean for feathering (not the distinct scalar segmentation helper). All 11 active Laplacian cases compare at tolerance zero, including 1/2/30 iterations, scales 0/6/11, noise 0/0.125, solid colour 0/1. All 68 original synthetic windows now invoke the actual port and compare every lane bit-for-bit. No reconstruction mode can enter an inert-copy fallback. Active gates assert case counts (4 LCh/inpaint, 38 segmentation, 11 Laplacian), with the original window/corpus checks retained. Full final Rust gate LX_THREADS=1 and unset, cargo test --offline --release --manifest-path ports/lx-op-highlights/Cargo.toml -- --test-threads=1: each exit 0, 33/33 tests. No original fixtures or numerical tolerances were changed. Original fixture inventory is smaller than the task text; acceptance is for all available local cases, not a claim about absent captures. Phase B reconstruction-mode gates PASS; Phase C threading optimization/GPU/timing not undertaken. Unrelated NotPorted mask/linear-resampling paths remain outside the requested modes.

## Phase C - threading (Luna)

Independent output-row passes now use `lx-par` bands in LCh (Bayer and X-Trans), Laplacian
interpolation/resize/blur/wavelet/output, segmentation morphology and recovery initialization,
distance-transform columns and rows, single-channel box filtering, and fast Gaussian blur.
Inpaint colour uses `lx_par::par_map_index` to run independent rows or columns with each line's
state and output values local; it commits line results between the existing ordered passes.
`lx-par` gained only this additive helper; existing helper APIs and all Phase B arithmetic are
unchanged. Segmentation's coarse candidate plane assignments remain row-major serial (the
source's last-writer behavior); flood fill and segment numbering remain serial. Candidate
evaluation bands independent segment records while preserving each segment's row-major search;
recovery ring/noise state remains serial.

`tests/thread_invariance.rs` now compares f32 bit patterns for all 68 available synthetic
windows and all 53 active `.active.in.f32` probe inputs (LCh/inpaint, segmentation, Laplacian)
with pooled and `LX_THREADS=1` runs. Existing synthetic mosaic, clip, opposed, linear and CFA
checks remain. Full `cargo test --offline --release --manifest-path
ports/lx-op-highlights/Cargo.toml -- --test-threads=1` passes both with `LX_THREADS=1` and unset.
All original tolerance-zero fixture and active oracle checks pass.

Added `ports/lx-op-highlights/examples/bench.rs`: 6000x4000 input tiled from the Canon R6
corpus fixture and scaled by 65535 as in `cref/replay.py --active`, one warmup and five timed
runs per mode/thread setting. Local p50/min seconds:

| Mode | Pooled p50 / min | `LX_THREADS=1` p50 / min |
| --- | ---: | ---: |
| Clip | 0.005 / 0.005 | 0.065 / 0.056 |
| Opposed | 0.106 / 0.104 | 2.257 / 1.798 |
| LCh | 0.018 / 0.017 | 0.316 / 0.236 |
| Inpaint | 0.348 / 0.288 | 1.471 / 1.248 |
| Segments | 0.502 / 0.472 | 2.402 / 2.349 |
| Guided Laplacian | 5.981 / 5.894 | 23.292 / 21.251 |

GPU twins and darktable comparative timing remain separate Phase C work; no GPU implementation
or darktable speed claim is made here.

## Phase C - GPU twins (Sol)

### Safety audit and stop condition (2026-12-19)

The interrupted work had one shader entry point for LCh and inpaint, dynamic
vector indexing (the existing sigmoid shader documents a Naga/toolchain crash
with dynamic vec3 indexing), variable-length per-line scans, and a single
submission containing the horizontal and vertical dispatches. The existing
opposed shader also contained a bitmask-dependent while loop and two open-ended
loops terminated by image coordinates. This audit identifies hazards, but does
not establish the cause of the prior NVIDIA reset.

Changes before the first GPU attempt: the LCh dynamic vector accesses were
replaced by scalar channel selection and bounded array indexing; the X-Trans
CFA is checked before dispatch. Inpaint uses a fixed 64-site scan chunk and
persistent per-line state with independent ordered forward/backward passes.
The host submits and waits for each 256-line scan chunk or 256x32 LCh pixel tile.
The input/output and scan-state storage binding sizes and mosaic geometry are
checked. The opposed bitmask loop is capped at 32 hits and the coordinate loops
are explicit for loops. Large opposed reductions remain dependent on image size
and still require a separate safety redesign before full-resolution testing.
No full-resolution submission was made and the proposed 100 ms per-submission
limit is not yet measured.

Offline Naga WGSL parsing, validation and SPIR-V lowering pass. The first
small GPU test (LCh/inpaint synthetic and active fixtures) was attempted once:
RTX 4090, Vulkan, timestamp and f64 support advertised, followed by process
exit 0xc0000005 (STATUS_ACCESS_VIOLATION) during GpuPipe::new(), **before**
the test printed "pipe ready" or dispatched a highlights fixture. At 20:34:49
local time the System event log's newest nvlddmkm 13/153 events remained
20:17:17 (the previously reported fault). There was no new such event observed.
No subsequent GPU command or retry was run. LX_QUIET_CRASH=1 was set for all Cargo
commands. In response to the initialization crash, the new LCh/inpaint pipeline
creation was made lazy and separated into individual entry points so that they
do not compile eagerly when other modes open the pipe. This change is only
offline-validated and the initialization failure is unresolved.

### Mode 1 - LCh

Work in progress: bounded per-pixel reconstruction, Bayer 2x2 and X-Trans
neighborhoods. Structural reference in the local 5.6.2 tree is
data/kernels/basic.cl:516-599 and 600 onward (there is no highlights.cl in
this checkout). Numeric source is ports/lx-op-highlights/src/lch.rs, preserving
its f32 sums and extended-precision-derived f64 chroma constants. Fixed loop
bounds and edge checks are present. The gate still compares the two synthetic
fixtures and two active inputs against the CPU port, retaining the stopped
run's absolute 1e-6 assertion and reporting ordered ULP distances.
Max abs / ULP: unmeasured. Provisional proposed absolute ceiling 1e-6, subject
to Opus review and measured parity; likely rounding sources are division, sqrt
and f64-to-f32 conversion. Speed target 3 ms, unmeasured.

### Mode 2 - inpaint colour

Work in progress: fixed 64-site scan chunks with four ordered directional
passes and one state vector per line. The recurrence is preserved across
chunk boundaries (inpaint.rs / hlreconstruct/inpaint.c:19-290), with separate
Bayer and X-Trans ratios. The two fixture and two active inputs are covered by
the existing gate, with its absolute 1e-6 assertion unchanged. Max abs / ULP:
unmeasured. Provisional proposed absolute ceiling 1e-6, subject to Opus review
and measured parity; likely rounding sources are divisions and compounded
ratio updates. Speed target 40 ms, unmeasured. The conservative dispatch
granularity will impose submission overhead; optimization must await safety
and parity.

### Mode 3 - guided Laplacian

GPU implementation and fixture/probe gate remain outstanding. CPU reference
laplacian.rs and the Phase B dossier describe interpolation, masks, downsample,
wavelet passes, noise, and remosaic. The GPU design must submit bounded spatial
tiles for each separate wavelet scale/pass/iteration and wait before dependent
work. No numerical ceiling is proposed without a GPU implementation and
measurements. Speed target 1085 ms, unmeasured.

### Mode 4 - segmentation

GPU implementation and fixture/probe gate remain outstanding. Retain the
row-major coarse cell writes and serial flood fill/segment numbering on the
CPU for a future hybrid implementation. This preserves the serial shipped
oracle's last writer and numbering order; GPU candidate/recovery operations
still need implementing and gating. No numerical ceiling is proposed without
implementation and measurements. Speed target 426 ms, unmeasured.

### Timing and verification

Added an ignored darktable-free timing harness and an explicit gpu_bench
--highlights entry point. It uses the scaled captured M10 window tiled at
5976x3984 (not an actual complete raw-plane capture), clip 0.5, 30 iterations,
scales 6, and segmentation recovery 1 / strength 0.5. It reports all six modes,
requires successful small comparisons before any full-resolution timing, and
reports end-to-end wall time including transfer and submission overhead. It
does not establish darktable module-only timing parity. Neither the harness nor
gpu_bench was run. Targets for existing clip and opposed are 3 and 15 ms;
neither was confirmed. The full lx-pipe test suite was compiled with --no-run;
running it would submit additional GPU work after a fault, so execution was
stopped as requested. CPU arithmetic and original fixtures were untouched.
The full GPU acceptance gate remains open.
