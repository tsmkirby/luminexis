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

### Phase C - WARP continuation (2026-12-19)

Step 1: all normal stage shader modules and compute pipelines are now deferred
until first dispatch. Bind-group layouts and parameter buffers are still created
when the pipe opens. This includes the multi-entry channel mixer and tone
equalizer pipelines. Existing precise SPIR-V compilation is preserved on
adapters advertising its feature. F64-dependent public evaluation, configuration,
and benchmark entry points (including the precise AgX path) report an unsupported
adapter error before dispatch. WARP selection now initializes only DX12 and
explicitly enables instance validation. All commands used LX_QUIET_CRASH=1.

WARP opened successfully: Microsoft Basic Render Driver, Cpu, DX12,
timestamps=true, shader_f64=false, period_ns=100. The bundled wgpu-hal 24.0.4
only advertises SHADER_F64 in its Vulkan adapter implementation; DX12 never
advertises it. The existing rawside_synthetics test reached the rawprepare
call at gpu_twin.rs:973, then failed normally because rawprepare also needs
SHADER_F64. It did not dispatch highlights. The LCh/inpaint fixture gate likewise
opened the pipe, then failed normally at the first mode-1 case with
`highlights: unsupported on this adapter (SHADER_F64)`. No access violation
or GPU fault occurred during these WARP attempts. Neither failure was treated
as a passing parity gate.

Code review: the host HlParams and its WGSL definitions contain 38 four-byte
scalar fields (152 bytes, alignment 4). Both modes' array<f32> storage uses
four-byte elements, scan_state vec4<f32> uses 16-byte stride, CFA has 36 u32
entries in the 256-byte binding. The old opposed stages bind source, destination,
atomic mask, partials, chroma, parameters, and CFA in bindings 0..6 as declared.
The 16 MiB partial binding holds the 32 band headers (8 words each) and gathered
12-word tile flags; gather_fits checks the end of both flag and delta allocations.
The reduce hit scan checks for zero before firstTrailingBit and is capped at 32.
Mask dilation's negative offsets are guarded by a three-cell border. The raw-side
clip evaluator now checks that the linear output sample count fits the input
binding. This audit has not established the cause of the reported NVIDIA access
violation. Full-resolution opposed reductions remain unverified for the 100 ms
submission limit.

The old highlights shader's monolithic entry point was split into independent
clip, mask, dilation, gather, reduce, fold, reconstruction, and clear compute
entry points. This isolates compilation of clip from the opposed f64 and
barrier code, and reduces each opposed pipeline's reachable call graph. The
host still uses the same operation IDs, parameter layout, order and dispatch
geometry. Clip is in a separate f32-only module and can run on WARP; five
synthetic fixture cases plus the active RGBA and shifted mosaic examples from
the existing raw-side suite compare bit-for-bit with the CPU port. Max abs 0,
max ULP 0 for those seven comparisons. All highlights WGSL modules and entry
points pass offline Naga parse, validation and SPIR-V lowering. The real-GPU
compilation and behavior of the split opposed entry points remain unverified.

Final WARP highlights test command: 2 passed (clip and offline lowering),
1 failed (unsupported f64 LCh), 1 ignored (full-resolution timing). Full
lx-pipe release test suite compiles with cargo --offline --no-run. No real GPU
execution, gpu_bench run, git command, CPU arithmetic change, or fixture
modification was made in this continuation. The WARP acceptance gate remains
blocked by the adapter capability. The actual access-violation cause, opposed
parity, mode 1/2 metrics, mode 3/4 implementation, and real-GPU suite acceptance
remain outstanding. A software adapter exposing SHADER_F64 or a separately
validated GPU implementation of the required double-precision arithmetic is
needed to complete the requested pre-hardware gate.

### Phase C - real GPU continuation (2026-12-19)

The real RTX 4090 Vulkan adapter is available. Existing Cargo target lock was inaccessible, so a fresh worktree-local `luminexis/target-p468` was used with `CARGO_TARGET_DIR`. All runs used `LX_QUIET_CRASH=1` and `--offline`.

Crash reproduced in isolated `rawside_synthetics`: rawprepare, temperature, clip, and all three opposed comparisons completed (opposed bit-exact), then STATUS_ACCESS_VIOLATION occurred before the colorin matrix comparison. The real-GPU LCh/inpaint fixture test isolated it to the first inpaint dispatch, after both RGGB LCh cases passed. `RawTwins::new` and `dispatch_highlights_modes` already call `build_stage` with precise=false, so all rawside pipelines use the validated WGSL path; the failing dispatch did not call `precise_shader`. The unchecked NoContraction path was therefore not the cause of this reproduction. The insertion loop in filmic.rs places OpDecorate before the first OpType instruction and decorates the result IDs of OpFAdd, OpFSub and OpFMul.

Fix: replaced inpaint's dynamically indexed immutable ROFF array and local ratio array with the equivalent signed channel-index sum, explicit scalar lane selection, and fixed vec4 ratio-state stores. The 64-site scan bound, pass ordering, CPU arithmetic and fixture tolerances remain unchanged. No access violation after the change. Isolated rawside_synthetics PASS, including all colorin fixture comparisons; full gpu_twin PASS, 16 passed, 1 existing ignored test (73.38 s).

RTX 4090 small gates:
- Clip: 7 comparisons, max abs 0, max ULP 0.
- Opposed: existing three active synthetic comparisons, max abs 0, bit-exact.
- LCh: 4 fixture/active comparisons (Bayer and X-Trans), max abs 0, max ULP 0. Proposed ceiling remains 1e-6 absolute; divisions, sqrt and extended-precision constant conversions are potential rounding sources.
- Inpaint: 4 fixture/active comparisons, max abs 5.9604645e-8, max ULP 1. Proposed ceiling remains 1e-6 absolute; division rounding and directional ratio recurrence are potential error sources.

Expanded offline Naga parse/validation/lowering gate to rawprepare, temperature and colorin, plus optional external `LX_SPIRV_VAL` validation of the emitted words. SPIRV-Tools v2026.4 at `C:/msys64/ucrt64/bin/spirv-val.exe`: all atomic-free modules validate against Vulkan 1.0; the atomic-containing opposed module validates against generic SPIR-V 1.0. Vulkan 1.0 validation of its Naga 24 default output reports VUID-StandaloneSpirv-MemorySemantics-10871 for relaxed OpAtomicLoad with UniformMemory semantics (mask_pixels). This is an outstanding backend validation discrepancy; the actual validated-WGSL opposed kernels passed on hardware. This audit does not certify the unchecked precise SPIR-V path. The highlights integration test passed 3 tests, with its existing full-frame timing test ignored.

Modes 3 and 4 and their timings remain outstanding as of this checkpoint. The full lx-pipe suite is being run.

### Phase C - crash recovery (2026-12-19)

The checkpoint above survives the 21:19 machine crash. On reopening the
worktree, three files were entirely NUL-filled (7574, 3212 and 8308 bytes):
`luminexis/crates/lx-pipe/tests/highlights_modes_twin.rs`,
`luminexis/crates/lx-pipe/examples/highlights_timing/mod.rs`, and
`ports/lx-op-highlights/tests/common/mod.rs`. The existing rawside code and
shader sources retain the scalar inpaint fix and use validated WGSL. The
precise SPIR-V unit test survives in filmic.rs. No new GPU work was submitted
on reopening. The fresh local target `luminexis/target-p468-recovery` encountered
STATUS_ACCESS_VIOLATION in rustc itself while compiling the CPU highlights port
in release mode. A subsequent CPU-only cargo check of the reconstructed fixture
helper and existing tests succeeded. This is a compiler-process failure, not
an observed GPU-driver fault; the previous machine crash still prevents a safe
full-frame timing run until submission safety and the build are re-established.

The restored test sources pass `cargo check --offline -p lx-pipe --tests
--examples`. CPU release retry completed successfully, 33/33 tests including
all fixture and live-probe gates. Offline debug tests `rawside_wgsl_validates_and_lowers`
and `precise_filmic_spirv_validates` each passed with external spirv-val; the
opposed module's generic SPIR-V environment is retained as documented above.
The restored harness still reports the six darktable targets and uses sequential
wall-clock timings. No benchmark run occurred. The original NUL-filled text
could not be recovered verbatim under the no-git and isolated-worktree rules;
fixtures, original test files and the documented gate counts and tolerances
were retained in the reconstruction.

A second issue with full-suite execution is that existing `gpu_twin.rs` and
`filmic_twin.rs` contain absolute paths into the other LUMINEXIS checkout;
`bench/work/corpus` is absent in this worktree. The allowed fixture junction
can supply fixture inputs, but it cannot supply the missing corpus RAW files.

Real-GPU isolated tests on RTX 4090/Vulkan after compiler recovery: clip
7/7 (0 abs, 0 ULP), LCh 4/4 (0 abs, 0 ULP), inpaint 4/4 (5.9604645e-8 abs,
1 ULP) and `rawside_synthetics` PASS (opposed and colorin reported bit-exact).
No access violations in these tests. The 1e-6 existing LCh/inpaint assertions
remain in place. The rawside eval path now also submits and waits between
individual opposed stages. The individual full-frame reduction is still
unbounded by a measured submission duration.

Hybrid mode 3 pilot: the CPU wavelet now accepts an alternate separable
five-tap blur callback. GPU vertical/horizontal kernels implement the exact
CPU summation orders using f64 intermediates rounded to f32 at every
arithmetic site. Each tile is at most 256x32 sites and submitted/waited
independently, with independent bounded operations. CPU interpolation,
feathering, resize, guide/diffuse, normalization, noise and remosaic remain.
All 11 original and 11 active mode-3 cases pass bit-for-bit vs CPU on RTX
4090 (0 abs and 0 ULP, proposed ceiling 0 for this hybrid). The CPU path's
33/33 release gate is still exact.

Hybrid mode 4 pilot: the GPU performs morphological dilation and erosion
using precisely the generated CPU offset rings (maximum 257 offsets),
with 32x16 tiles and fixed bounded loops. CPU border fill, row-major coarse
assignments, flood fill, candidate scoring, recovery and noise are retained.
All 38 original and 38 active cases compare bit-exact (0 abs, 0 ULP,
proposed ceiling 0 for morphology). Both new modules pass the external
Vulkan SPIR-V validation gate. These are working hybrid pipelines; further
GPU implementation of the remaining computationally dominant stages and
full-resolution timing are outstanding.

Expanded hybrid mode 3: the GPU now also evaluates the nine-neighbour
high-frequency least-squares guide and chromaticity diffusion. Arithmetic
uses separately rounded f32 via f64 conversions, preserving the guide's
in-place channel updates. The scalar noise generator, output normalization,
mask feathering, resize, and remosaic stay on CPU. Fixed 128x16 guide tiles;
no shader loop exceeds nine taps. Release GPU gate 22/22 bit-exact (max abs 0,
ULP 0). Potential errors from division, contraction and summation order were
eliminated on the measured inputs; proposed ceiling remains 0.

Expanded hybrid mode 4: added exact 21-sample candidate weight and Gaussian
recovery convolutions (13 symmetric terms and bounded 9x9 border loop) using
CPU-computed Gaussian coefficients and exact rounded arithmetic. Candidate
selection order, coarse writes, opposed keep, flood fill, distance transform,
ring propagation, box mean, and RNG stay on CPU. Tiles at most 64x16 sites
for these scalar passes. Release GPU gate 76/76 bit-exact (max abs 0, ULP 0).
Weight sqrt, division and Gaussian accumulation order are potential numerical
sources; no discrepancies observed, proposed ceiling 0. All four added GPU
modules and the guide module pass Naga and external Vulkan spirv-val. The
previous generic-SPIR-V-only opposed validation caveat still applies.

Timing source correction: the M10 corpus window is already normalized
(range approximately 0.028–1.229), unlike the synthetic active probes.
Removed the erroneous 65535 multiplication in the restored timing harness
and preserved 672x512 two-dimensional phase when tiling. Params and recorded
camera descriptor are applied to the tile. `P4-68-dt-timing.md` confirms best
p50s 3/3/40/1085/426/15 ms (clip/LCh/inpaint/Laplacian/segments/opposed).
The darktable minima are 3/3/37/1067/424/14 ms. No gpu_bench run.

Small 136x118 timing (p50/min, ms, wall with transfers): clip 0.155/0.142,
opposed 0.575/0.486, LCh 0.343/0.333, inpaint 0.933/0.916, Laplacian
103.133/102.370, segmentation 0.114/0.108. Small crop segmentation may
exit early; active segmentation parity is independently tested above.
Full 5976x3984 tiled M10, one warmup + five timed runs, end-to-end:
- LCh p50 259.345 ms, min 253.036 ms (0.012x darktable best p50).
- Inpaint p50 2119.207 ms, min 935.091 ms (0.019x).
- Segmentation p50 3794.021 ms, min 2928.723 ms (0.112x).
The timings include GPU readbacks and serial submission waits. The hybrid
paths also include their CPU work. These measured implementations miss the
speed acceptance targets. Full Laplacian timing is running independently.

Full guided Laplacian pilot p50 36,947.727 ms, min 31,312.092 ms
(0.029x darktable p50 1085 ms). All four selected full timing runs returned
successfully without GPU faults. No full clip/opposed timing. The clip and
opposed darktable reference values are confirmed in `P4-68-dt-timing.md`.
An attempt to edit `highlights_clip.wgsl` for additional dispatch tiling was
rejected by filesystem permissions; the file was not modified. Opposed
full-frame reduction safety remains unresolved, and the full timing harness
explicitly defers it. Other modes remain selectable individually via
`LX_HIGHLIGHTS_TIMING_MODE=0..5`; `LX_HIGHLIGHTS_TIMING_SMALL=1` runs the small
frame and does not report a misleading full-frame speedup. The `gpu_bench
--highlights` entry point uses the same harness and was never executed.

Laplacian device-residency optimization: the complete multiscale wavelet now
retains its two ping-pong low-frequency planes, vertical intermediate,
opacity and accumulator on the GPU. There is one readback per RGB/chroma
wavelet rather than per blur/guide at each scale. The high-frequency shader
subtracts the low plane, performs regression/diffusion, accumulates across
scales in order, and adds/clamps the terminal low plane. The CPU retains
normalization and noise. Blur tiles are 512x64, guide tiles 256x32; each is
submitted and waited separately. Release gate 22/22 remains bit-exact and
completed in 3.68 s (previous gate 16.35 s), external Vulkan SPIR-V validation
PASS. The full-resolution 36.95 s timing above predates this optimization;
no final optimized full-frame timing is claimed.

At the final CPU release gate, rustc itself again terminated with
`0xc0000005 (STATUS_ACCESS_VIOLATION)` while compiling `lx-op-highlights`.
Because this is the second compiler-process AV following the machine crash,
GPU testing stopped immediately. No GPU test in this continuation returned an
access violation. No GPU fault was observed during the reported runs. CPU-only
final debug gate 33/33 (including fixtures, shipped active probes and thread
invariance), final `lx-pipe` debug `--no-run` suite PASS and `cargo check
--tests --examples` PASS. Offline final `highlights_shaders_validate_offline`
and `precise_filmic_spirv_validates` PASS with external validator; the earlier
opposed Vulkan atomic-memory semantics caveat remains. The final harness now
records peak wall-clock submit+wait duration for compute submissions; after
the compiler fault, no further GPU run was made to measure those peaks.
The prior release `rawside_synthetics` isolated PASS after splitting opposed
stages, and the prior checkpoint's 16/16 result are distinct from final suite
acceptance. The full suite has additional absolute paths into the excluded
main checkout, and the local corpus copies are absent. No final 16/16 claim.

Result: numerical gates PASS for all four reconstruction modes on available
fixtures and active probes. Modes 3/4 are hybrid GPU/CPU implementations;
mode 3 GPU compute covers the wavelet core, mode 4 GPU compute covers
morphology, candidate weights and recovery Gaussian. The speed gate is OPEN:
measured implementations were slower than the stated darktable targets, and
post-optimization full Laplacian, clip/opposed timing, peak submission timing
and final real-GPU suite remain outstanding. CPU arithmetic and original
fixture files were preserved; no git commands, prohibited checkout access,
or gpu_bench invocation. CARGO_BUILD_JOBS=8 and LX_THREADS=8 throughout.

### Phase C - speed phase (2026-12-19)

RTX 4090 Vulkan, timestamp period 1 ns. Added optional compute timestamp
profiling that sums the actual compute-pass intervals; the benchmark measures
wall time separately with profiling disabled. A subsequent refinement records
synchronous image-plane upload and readback separately during the profile run.
Initial 136x118 small baseline (GPU compute sum / wall p50, ms): clip 0.002 /
0.227, opposed 0.033 / 0.803, LCh 0.010 / 0.582, inpaint 0.261 / 1.188,
Laplacian 2.382 / 129.315, segmentation 0 / 0.309 (early exit).

Increased bounded dispatch tiles for LCh, inpaint line batches, Laplacian blur
and guide, segmentation morphology and scalar kernels, with no shader arithmetic
changes. All 5 highlights_modes_twin gates pass: clip 7/7 bit-exact, LCh 4/4
bit-exact, inpaint 4/4 max 1 ULP, Laplacian 22/22 bit-exact, segmentation 76/76
bit-exact. Full tiled M10 5976x3984 at clip 0.5, wall p50 / min / compute sum /
peak submit+wait, in ms:

- Clip: 101.941 / 87.025 / 0.358 / 20.587 (target 3).
- LCh: 116.944 / 97.238 / 0.774 / 16.506 (previous wall 259.345, target 3).
- Inpaint: 175.321 / 163.650 / 18.398 / 29.846 (previous wall 2119.207, target 40).
- Segmentation: 713.611 / 622.073 / 23.276 / 23.846 (previous wall 3794.021,
  target 426). Compute sum covers GPU kernels only; CPU path remains substantial.
- Guided Laplacian: 7574.341 / 5224.710 / 1263.117 / 25.770 (previous wall
  36947.727, target 1085). GPU sum alone misses target; host normalization,
  repeated wavelet readbacks and CPU full-resolution stages also remain.
- Opposed: full frame deferred pending bounded gather/reduce validation.

No GPU faults observed in these runs. All builds offline, worktree-local target,
CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1. No CPU arithmetic or tolerances
changed. Source is the tiled captured M10 window, as in the original harness.

Speed checkpoint 2: the Laplacian guide now caches a three-row high-frequency
stencil with a workgroup halo for steps <=16. The whole iteration sequence
reuses the same GPU low-frequency, intermediate, accumulator and opacity
buffers; final-scale normalization is fused into guide accumulation. Only
final RGB noise/normalization uses the unchanged CPU reference, with one
readback/upload for it and a final chroma readback. CPU interpolation, mask
feathering, downsample, upsample and remosaic are still present. All 22
Laplacian comparisons remain bit-exact. Full-frame timing: wall p50 2006.468
ms, min 1854.601 ms; GPU compute 539.524 ms, image upload 9.851 ms, readback
16.530 ms, peak submit+wait 16.770 ms. GPU compute meets 1085 ms; complete
hybrid wall time remains above target, even after transfer costs.

The segmentation opposed keep plane now comes from the existing GPU opposed
path with the same clip magic and forced quality; the CPU port's original
keep implementation remains the fallback for CPU callers. All 76 segmentation
comparisons pass bit-exact. Full-frame wall p50 400.754 ms, min 393.082 ms,
GPU compute 43.843 ms, image upload 32.429 ms, readback 55.973 ms, peak
submit+wait 7.942 ms. This meets the 426 ms target even including transfers on
that run. Serial coarse writes, flood fill, numbering, distance transform,
candidate selection, ring propagation and noise are still CPU-side; a fully
resident segmentation implementation is outstanding. These measured GPU
compute totals for modes 3/4 cover only the migrated stages.

Opposed: bounded gather and ordered reduce chunks transmit the band state
between chunks, with native f32 addition for the pure ordered sum; no
multiplication can contract in this recurrence. The rawside_synthetics gate
passed all three opposed comparisons bit-exact after this change. Medium
1344x1024 timing passed before full resolution. Full-frame p50 84.522 ms,
min 81.725 ms, GPU compute 21.390 ms, upload 11.495 ms, readback 25.136 ms,
peak submit+wait 7.066 ms. GPU per stage: clear 0.229, mask 0.148, dilate
0.328, gather 1.730, reduce 18.131, fold 0.012, reconstruct 0.813 ms. The
15 ms goal remains open because of the serial reduction. The previously
measured LCh/inpaint/clip compute times meet their goals; separate image-plane
transfer instrumentation was added after those timings and their transfer
breakdown has not been rerun. Wall p50s include transfer and host overhead.

STOP: while attempting a further cooperative shared-memory opposed reducer,
release rustc compiling lx-pipe exited 0xc0000005 (STATUS_ACCESS_VIOLATION).
The exact offline build was retried once and rustc exited with the same code.
Per the task's compiler-fault instruction, GPU work stopped. Removed only the
unverified cooperative reducer experiment, restoring the last successfully
compiled and hardware-tested ordered reducer source. No GPU fault was
observed. Final full gpu_twin and filmic_twin reruns, full final offline shader
validation, remaining CPU stages, and final complete speed acceptance are
outstanding; no tolerance changes. The current last-tested checkpoint is
partial, and the prior Opus acceptance counts are not claimed as a new run.

### Phase C — final two modes (2026-12-19)

RTX 4090 Vulkan, same tiled M10 frame (5976x3984, clip 0.5), one warmup and
five wall-clock samples followed by a separately profiled run. All shader
loops added here have fixed bounds; full-frame work was preceded by fixture
and 1344x1024 checks.

Guided Laplacian now uploads the mosaic once and keeps interpolation, clip
flags, feathered opacity, both downsampled planes, all wavelet iterations,
final RGB noise/normalization, upsample and remosaic on the GPU. The vertical
mask recurrence carries its exact running sum between 64-row chunks. The
zero-noise path reproduces the reference's square-root round trip; nonzero
noise uses the reference splitmix/xoshiro integer sequence and bounded
double-precision log/trigonometric expansions before f32 rounding. Native
GPU transcendentals initially differed by one ULP on an active probe; the
double-precision version passes all 22 original comparisons bit-exact,
including noise 0.125. No CPU arithmetic or numerical tolerances changed.
The CPU calculates only the scalar clip/WB/resize/scale parameters and radii.
No intermediate image uploads or readbacks remain.

Larger, bounded 2048x1024 wavelet tiles cut host submissions substantially.
The final nonzero-noise scale uses 512x128 tiles. Latest full-frame timing:
- Noise 0: GPU compute 476.304 ms, end-to-end p50/min 669.889/648.992 ms,
  input upload 29.534 ms, final readback 26.076 ms, peak submit+wait 24.509 ms.
  1.620x faster than darktable's 1085 ms module-only p50 even with transfers.
- Noise 0.125: GPU compute 480.232 ms, end-to-end p50/min 671.618/649.437 ms,
  upload 28.417 ms, readback 26.757 ms, peak submit+wait 25.131 ms.

Opposed reduction now cooperatively prefetches eight tiles' eligible deltas
into shared memory, retaining the exact per-band, per-colour sensor-order
f32 recurrence and ascending band fold. No tree reduction or reassociation.
The three rawside opposed comparisons remained bit-exact. Full-frame p50/min
74.262/72.563 ms, GPU compute 10.757 ms (15 ms target), input upload
11.404 ms, readback 25.839 ms, peak submit+wait 6.734 ms. GPU per stage:
clear 0.238, mask 0.144, dilate 0.341, gather 1.824, reduce 7.355,
fold 0.012, reconstruct 0.843 ms. The reducer is 2.46x faster than
18.131 ms; whole GPU compute is 1.99x faster than 21.390 ms.

The old absolute test fixture/corpus paths targeting the excluded main
checkout were changed to manifest-relative paths. All comparisons and
assertions remain intact. The local filmic fixtures are present; the
untracked RAW corpus copies in bench/work/corpus are absent. Final suite
results follow below.

Compatibility refinement after those runs: release full-resolution RGB and
horizontal-opacity scratch immediately after downsampling. Devices with
insufficient full-plane storage-binding limits retain the previous hybrid
geometry path using the new resident wavelets. The RTX 4090 took the fully
resident path. Final rerun (noise 0): Laplacian GPU 476.584 ms, wall p50/min
687.105/645.960 ms, upload 28.072 ms, readback 26.559 ms, peak 24.300 ms
(1.579x darktable). Opposed GPU 10.731 ms, wall p50/min 73.040/71.612 ms,
upload 11.872 ms, readback 24.914 ms, peak 7.590 ms. Per-stage GPU ms:
clear 0.239, mask 0.144, dilate 0.340, gather 1.801, reduce 7.349,
fold 0.013, reconstruct 0.845. Both speed gates PASS.

The final compatibility refinement's first rustc release build exited
0xc0000005; retry after 30 s succeeded. The CPU highlights standalone release
build also exited 0xc0000005 once and succeeded after its own 30 s retry.
CPU highlights suite PASS 33/33 with LX_THREADS=8. No GPU fault observed.
Optional external C:/msys64/ucrt64/bin/spirv-val.exe rejects the inherited
guide workgroup array decoration (VUID-StandaloneSpirv-None-10684).
Confirmed the identical rejection by running the pre-change target-p468
highlights_modes_twin executable with that validator. Default Naga parsing,
validation and SPIR-V lowering pass, and GPU fixture parity passes.

Final requested lx-pipe release suite (offline, sequential tests,
--no-fail-fast, live.rs excluded): library 22/22, highlights_modes_twin
5/5 (one ignored timing harness), filmic_twin 3/3 (one ignored timing
harness), toneequal_twin 2/2 (one ignored timing harness). GPU twin 7 passed,
9 failed, one ignored timing harness. All nine failures occur at the
existing corpus file assertion for the missing local
bench/work/corpus/d750.nef, after the fixture comparisons; no numerical
assertion failure was reported. Full gpu_twin 16/16 cannot be claimed in
this checkout without the four original RAW corpus copies. The excluded
checkouts were not accessed. Final suite log:
luminexis/target-p468-recovery/p468-final-suite.log.

Both remaining speed targets met on the RTX 4090. All exercised highlights
numerical gates retained, including all 22 guided Laplacian and 76
segmentation comparisons bit-exact and the three opposed synthetic gates
bit-exact. The full regression status remains incomplete solely at the
unavailable RAW corpus checks. No git commands, GUI windows, CPU arithmetic
changes, test deletions or tolerance changes. CARGO_BUILD_JOBS=8,
LX_THREADS=8 and LX_QUIET_CRASH=1 throughout.
