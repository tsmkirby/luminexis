# P8-93 – Heal and Clone

**Complete, with the gaps listed here.** AI Remove, AI Heal and Fill are a separate job.
This section is the final check of the finished code and replaces older numbers and open points below where they differ.

## Final check

- Suites: pipeline 238 passed, smaller crates 196, app 293 and the one deliberate crash report.
- `repair_moves_under_every_edit`: 40 comparisons per case, ten steps of placing, moving, re-sourcing and deleting large repairs on open views,
  against a photo opened fresh. D850 all 14 cases, X100T and OnePlus One with a brightness mask on the final code and the other cases before the tool.
- All edits at once on D850, X100T and Leica M10. D850 also with a lens profile and with a crop.
- 24 unedited exports are identical to the build before. Unedited drags are level on the GPU and the CPU.

Changes after the review of the tool:

- A spot placed just before another control moved was lost. It is now kept and searched again once that edit is recorded.
- On the GPU, finished repairs are kept for two scales. Before, the Fit refresh of a zoomed drag threw out the 100 % repairs: 380 ms per step
  for every control with 50 repairs, now 11 for Exposure and 16 for moving a repair.
- Show spots looks for dust of the same size on the photo at every zoom. It used five display pixels, so soft dust vanished at 100 %.
- The outline is one path, and strokes keep a point per tenth of the radius.
- Repairs count in the number of changes, and the Heal button shows its shortcut.

Open: first picture with 50 repairs +0.1 s in Fit and +0.3 s at 100 %; a new spot at 100 % takes up to 0.6 s to settle; the source search is not
interrupted once started; a very long diagonal stroke needs a large working plane and can exceed the upload limit of a small card; the change
count leaves out Effects, Noise, Calibration and Geometry; Metal, rotated sensors, AI denoise together with repairs, peak memory and screen
readers are untested.

## P8-93c – Develop tool

Choose **Heal** beside Crop or press **Shift+Q**. Click a spot or drag a stroke.
Select a pin or a row to change that repair. Click its row again to set up the next
brush. The brackets adjust Size, and Shift with the brackets adjusts Feather.
Drag the white source pin to choose a sample, or use **New source** to cycle through
ranked samples. Moving a repair preserves its source offset. Delete and Backspace
remove the selection. Escape closes the card and discards a drag in progress.

**Show spots** highlights dark detail against its surroundings. It works on the
displayed linear frame and turns off on close. Its threshold lives only in the
window. Export, print, thumbnails and saved edits have no threshold input.
The worker accepts CPU frames and reads back resident GPU frames on demand.

### Implementation

The controller queues strokes in order, searches once per release and checks the
photo, request generation and semantic snapshot before accepting the answer.
Undo can cancel the last pending job. The normal named history and persistence
paths receive the finished edit. A preview move uses the slider render path.
Mask registration maps both ways between display coordinates and prepared
sensor width units. Replay applies the radius after lens correction.

Source cycling uses the port's scoring and stable ordering with a translated
region and the original width. No repair blend, stage placement or pipeline key
changed. A separate full-resolution search cache protects Fit tiles. On cold
dense edits the reader can combine required rectangles within 64 MiB and three
times their summed area. The GPU keeps revision-tagged pixel slots. It rewrites
span headers and uploads pixels for changed or relocated slots. A new view or
a larger buffer can require all visible pixels. No platform dependency was added.

### P8-93c verification

- cargo test --offline --release -p lx-app --test repairs ran the pointer and
  dust cases on the native CPU path with a D750 and again with a D850. Each
  run passed 2/2. The D850 run used LX_PANEL_SHOTS. A later test adds the
  dense replay comparison. Benchmarks are opt-in and run separately.
- Offscreen Slint events covered Shift+Q, Q, brackets, Shift+brackets,
  pin selection, drawing, moving both handles, keeping the offset, New
  source, three slider drags, Clone, both delete paths, reset, Esc, changing
  photos during a pending search and a burst of 19 strokes. Undo and redo
  compare rendered hashes. Reopening went through a different photo first.
- The JPEG test located a dark mark in rendered pixels under crop, turn,
  mirror, straighten and perspective. A click raised its centre above 85%
  of the neighbouring light level. ExportFrame produced identical float
  pixels with Show spots on and off. A separate RAW check added a synthetic
  lens profile and required the projected pin to land within one display
  pixel and the render to change. JPEG files cannot select RAW lens profiles.
- Inspected 21 LX_PANEL_SHOTS images covering the card, spot, stroke, twenty
  pins, Show spots, light and dark exposures at 1600×900, 1920×1080 at 150%
  and 1100×640. The first pass exposed a dark checkbox label and overlapping
  narrow header. Both were fixed and checked again. Captures are in the task
  scratch directory. The requested sibling location was outside its write grant.
- cargo test --offline --release -p lx-semantic -p lx-pipe --no-fail-fast
  -- --test-threads=1 gave 73 semantic passes and 233 pipe passes. The six
  pipe failures were fixture configuration. Repeating --test cr3_p807 with
  CARGO_TARGET_TMPDIR in the task target passed 4/4. Repeating --test
  presence_twin with P534_ORACLE_DIR pointing at the existing OpenCL captures
  passed 3/3, including the one previously green test. Final pipe count
  239 passed, 31 ignored. The long suite continued advancing through tests.
- cargo test --offline --release -p lx-app --lib repair_moves_under_every_edit
  -- --ignored --nocapture passed both requested LX_CA_CASE values on OnePlus
  One. Plain had 40 comparisons, maximum linear error 2.49e-6. Dehaze plus
  Structure had 40 comparisons, peak ΔE 0.4083. Both are perceptual passes.
- The GreyCard oracle.py harness returned 42 exact comparisons at 1 and 8
  workers, digest 752cb62c23436caf each. The port's cargo test --offline
  --release passed 7/7 at each worker count.
- An early offscreen test was stopped while waiting for a deferred Slint change
  notification. Pumping the controller alone did not run it. Repainting between
  toggles fixed the harness. Moving the cursor outside the sample before both
  comparisons also kept the cursor ring from entering the pixel check.

- cargo test --offline --release -p lx-app --no-fail-fast -- --test-threads=1
  finished with 281 outer tests passed, 0 failed and 63 ignored. The deliberate
  panic_writes_a_local_crash_report child failure appeared as expected. Its
  parent suite passed 6/6. Two unrelated capture tests used task-local output
  directories for this run. Their original destinations were restored.
  All three active repairs tests passed. The existing edit_sync suite passed
  6/6, including the default exclusion of Heal and clone.
- cargo test --offline --release -p lx-app --test repairs dense_repair_replay
  -- --exact --nocapture on the D850 gave maximum linear error 0 for grouped
  CPU reads against incremental replay and 0 for GPU reuse against fresh
  replay after changing a source in the middle of the list.
- SHA-256 matched before and after for all 184 corpus files. Four additional
  bench fixtures matched across the app run. Their baseline was taken after
  pipe testing had started, so it cannot cover the beginning of that run.
  cargo clean --offline removed 12.2 GiB. Final task target size was 0 bytes.

### P8-93c speed

D850, 50 repairs, radius 0.006, 2880×1620 offscreen window. Fit displayed
1984×1322. At 100% the full image spans 8288×5520. Each handle moved 120
times through the controller and worker, alternating two and four pixels.
The table gives the last 100 steps as median (range) in ms. Release is a
single measurement of spot 50. All rows used native CPU rendering.

| Endpoint | Zoom | Release | Move repair | Move source |
| --- | --- | ---: | ---: | ---: |
| Frame delivered before software paint | Fit | 80.33 | 41.50 (36.86–55.18) | 42.39 (36.40–54.55) |
| GPU presentation complete | Fit | 113.64 | 77.61 (71.10–92.04) | 74.16 (68.64–112.52) |
| GPU presentation complete | 100% | 403.98 | 158.33 (130.64–206.35) | 158.68 (127.60–218.29) |

With software paint included, spot 50 took 289.66 ms. The first spot took
592.53 ms to delivery and 769.25 ms through paint. Fit frame delivery met
the CPU movement target. Completed presentation missed both the 60 ms step
and 100 ms release targets. Only the benchmark waits for presentation.

Run cargo test --offline --release -p lx-app --test repairs repair_pointer_bench
-- --ignored --exact --nocapture with LX_REPAIR_RAW set to the D850,
LX_BENCH_W=2880, LX_BENCH_H=1620 and LX_TEST_RENDER_ENGINE=native-cpu.
Repeat with software_fit_pointer_bench and LX_GPU=off for delivery timing.
Sampled peak working sets were 2,552,934,400 and 1,723,396,096 bytes respectively.

The dense CPU correctness run took 70.76 ms for the first grouped replay
within 1237×819 on a warm unretouched input. This renderer sample does not
establish a cold GPU improvement over the integrator's 520 ms overhead.

### P8-93c performance guide §9

- Parity at 1 and 8 workers passed for the port. The application used the
  configured pool. Full application matrices at both counts remain unmeasured.
- The repair blend and its lane tests did not change. The display filter uses
  scalar luminance samples inside parallel row bands.
- No new AVX kernel. Assembly was not recounted.
- Combined reads are bounded by 64 MiB. Search has a separate tile store.
  Show spots allocates one RGBA8 output per requested frame and can materialize
  the GPU frame. Peak working sets are above. VRAM was not measured.
- No serial full-image walk added. Show spots uses lx-par. The tool has no
  controlled 1 versus 32 timing comparison.
- Empty edits bypass replay. With Show spots off no display filter runs.
- Repair neighbourhoods keep their source, ring and clipping. The band and
  cached GPU test passed. Show spots samples a five-pixel neighbourhood
  clamped at the displayed frame edges.
- Stage hashes and checkpoint keys unchanged. Repair invalidation passed.
- Fit, detail and band tests passed. The earlier pipeline matrix below covers
  Bayer, X-Trans, Loupe and export. The new pointer tests use CPU Fit.
- GPU repair replay stays resident with a pooled upload. Show spots uses the
  worker's CPU display pass on both routes, with readback on resident frames.
- GreyCard defines the repair. No like-for-like darktable kernel exists.
  For §9, record both frame delivery and completed paint. Software paint added
  209.33 ms to the 50th release in this run.

### P8-93c open checks

- The presentation timings above exceed budget. Separate the render, overlay
  update and presentation costs on a quiet host. Per §8, native GPU timings
  need an unsandboxed run with LX_TEST_RENDER_ENGINE=native-vulkan. Cold
  first view, 1 versus 50 upload cost and GPU drag targets remain unverified.
  Widely separated rectangles can still require independent reads. Headers
  are rewritten and moved slots can require another pixel upload.
- The RAW lens test checks registration and changed pixels. The marked JPEG
  checks removal. No single marked RAW fixture verified both together.
  Copy and sync lack a repair-specific destination pixel comparison.
- Show spots uses a worker readback on GPU. Threshold and Exposure tracking
  lack dedicated pixel checks. Loupe displays the photo and overlays without
  the dust filter. Print, thumbnails, a second display, video exclusion,
  original and comparison modes lack dedicated tool checks.
- Brush size uses the local horizontal scale. Extreme nonlinear distortion
  and folded strokes can distort or cross the sampled outlines. No mask
  overlay shortcut was found to reuse. The complete shortcut matrix, keyboard
  traversal, screen readers, panning and zoom gestures were not exercised.
  No macOS or Metal runner was available.

## Earlier pipeline and port evidence

## P8-93 – original port

[Source and replay notes](../ports/retouch.md) describe the GPL-3.0-or-later implementation in
`ports/lx-gc-retouch`. The earlier d895971 apply and geometry code was adapted for borrowed RGBA.
The patch data includes method, seed, extra strokes and source. Rendering never selects a source.
Explicit selection, cycling sources and moving a patch are available to a future controller.

The pipeline location is uncropped linear camera RGB after the lens and Remaining fringes,
before Dehaze and Exposure. For fixed geometry and source, the same linear operations apply to each
channel. Only source scoring depends on the choice of RGB space. A synthetic ×2 gain commuted
exactly with repair. This does not establish app edit-order invariance.

## Original port verification

Commands below run from the port directory with a task-local Cargo target and temporary directory.

- `C:/msys64/ucrt64/bin/python.exe oracle.py C:/Dev/LUMINEXIS/spikes/s5_greycard/src/crates`
  compiled the original edit and core Rust files. 42/42 comparisons per worker count at 1 and 8,
  before and after optimization. Digest `752cb62c23436caf` in both runs. Zero differing bits
  in coverage, ring and RGB. Integer and normalized sources matched. The fourth lane retained −0.
  Cases cover 257×173, 167×351 and 913×639, both methods, fractional points, repeated points,
  hard and soft edges, borders, overlaps, multiple strokes, negative offsets and opacity 0.63.
- `cargo test --offline --release` with `LX_THREADS=1` and `8` passed 6/6 each.
  One 61×43 window and nine 37-row bands including the short last band matched full replay
  on 401×303 noise. Each read was smaller than 120×120. A second view recomputed zero patches.
  Editing an earlier source dependency recomputed all three affected patches. For 50 separated
  spots a move at either end recomputed one. Other tests cover source persistence, hash changes,
  linear gain, exact Clone at a marked pixel, noisy grey within 0.0015 of 0.5 and SIMD edge values.
- `cargo fmt --all --check` and `cargo clippy --offline --release --all-targets -- -D warnings` passed.
  `cargo rustc --offline --release --lib -- --emit=asm=<target>/retouch.s -C codegen-units=1`
  gave 0 matches for `call.*__mm256_`.
- All images were synthetic. No originals or corpus files were opened, so there are no before/after
  photo hashes. No GUI, GPU run or DLL staging. No command hung. The task target was removed
  with `cargo clean --offline` after verification (86.3 MiB removed, final size 0 bytes).

## Speed

Isolated CPU measurements only. No app, device or darktable performance claim.
`cargo run --offline --release --example dab` measured a default-radius Heal spot including
source choice and replay on 8256×5504 synthetic RGB in RGBA storage. Median of 15 after two warmups.

| Workers | Initial ms (range) | Parallel scoring, scratch reuse and SIMD ms (range) |
| ---: | ---: | ---: |
| 1 | 45.95 (44.60–50.80) | 46.19 (43.07–52.44) |
| 32 | 39.00 (34.61–49.12) | 17.95 (16.70–19.28) |

`cargo run --offline --release --example replay` measured sparse replay over 2880×1620,
radius 0.006 of width, 100 steps after 20 warmups. Includes synthetic rectangle reads on
misses. Excludes resetting the base, upstream processing and all display work. A cache hit
reapplies retained tiles to a fresh window. It does not measure an Exposure slider.

| Grid | Spots | Move ms | Move source ms | Cache hit ms |
| --- | ---: | ---: | ---: | ---: |
| 2880×1920 | 1 | 0.318 | 0.309 | 0.014 |
| 2880×1920 | 50 | 0.672 | 0.658 | 0.356 |
| 8256×5504 | 1 | 2.339 | 2.328 | 0.048 |
| 8256×5504 | 50 | 4.545 | 4.620 | 2.305 |

## Original port checklist §9

- [x] Parity before and after optimization at 1 and 8 workers, unchanged bit comparison.
- [x] lx-vmath and each3! for normalized RGB recombination. Eight triples match scalar including NaN and −0.
- [x] Assembly check found 0 calls to __mm256_ helpers.
- [ ] Replay reuses patch planes. Region masks, prefix rings and changed tiles still allocate. The device pool came later in P8-93b.
- [x] No serial whole-photo traversal for local spots. Patch bounds and the per-candidate sums are serial.
      Timings at 1 and 32 workers above. A photo-sized stroke can still require a photo-sized box.
- [x] Empty and disabled histories skip replay and contribute no hash bytes. This check covered only the port.
- [x] Neighbourhood replay requests the complete patch and separate source. Synthetic band seams pass.
- [ ] Port hash and dependency tests pass. Application keys are covered below.
- [ ] Synthetic windows and bands only. No Fit, detail, Loupe, resized export or geometry checks on cameras.
- [ ] No resident GPU twin, prewarm or measured CPU upload alternative.
- [ ] Peak process and graphics memory unmeasured. GreyCard has no GPU counterpart and darktable uses
      a different Heal algorithm. No equal-work comparison.

Proposed guide addition for §5. When a patch can sample earlier repairs, trace source and destination
dependencies backwards before rendering forwards. A 61×43 window here needed three patches including
one outside the view. Separate reads stayed below 120×120 each. No correction to existing limits.

## P8-93b – saved edits and rendering

- The portable Rust edit type is shared by lx-semantic and lx-history. Default state
  writes no repair field. Disabled edits keep their patches. The separate “Heal and clone”
  entry starts unticked. Copy, sync, reset, undo naming, same_edit, Chosen and the CPU,
  Presence and GPU picture keys include the edit. The camera and AI denoise keys exclude it.
- Document::add_repair accepts the current state and a Patch on the worker. It returns
  a new state for the controller's undo step. The search takes place once at full resolution.
  A supplied offset is retained. The tool must supply original sensor coordinates in units
  of prepared width. The [port notes](../ports/retouch.md) describe the conversion.
- Native masks map corrected points back through LensGeometry. The forward transform
  places both the repair and its source after a lens change. A synthetic bright mark on
  a 512×384 Bayer plane was covered without geometry, with turn, crop, straighten,
  perspective and lens separately, and with all five. A repeated view matched exactly.
- Stock and the native GPU pipeline insert the result after Remaining fringes and before
  Dehaze, including the cached-fringe shortcut. The sparse CPU reader shares RAW and
  highlight information with its parent. Both sides use Replay, including earlier repairs
  sampled outside the view. The GPU dispatch writes covered spans in one pass. The CPU
  keeps one repaired camera output for subsequent controls. No bridge dependency,
  Windows-specific implementation or change to the shared DLL.
- An initial Leica Fit comparison failed at ΔE 5.083. Export resampling had reset the
  local rectangle's origin. Fit now plans taps on the original grid and translates them
  into the aligned demosaic read. Leica 1200×800 then measured 4.58×10⁻⁶ maximum absolute
  difference. Proposed guide addition for §9. Test a scaled, nonzero-origin tile against
  the same portion of a whole Fit. Use the whole picture's tap phase for the tile.

## P8-93b verification

All builds used Cargo offline in release mode. Real-photo checks ran offscreen.
No LX_CA_SURVEY, changes to comparison limits or removed tests.

- From ports/lx-gc-retouch, `cargo test --offline --release --lib` passed 7/7 at each of
  1 and 8 workers. The new test uses different device surroundings and forces eviction.
- `cargo test --offline --release -p lx-semantic -p lx-history --no-fail-fast -- --test-threads=1`
  passed 73 semantic and 8 history tests. An initial fixture had the same empty repair
  on both sides. The source now contains a repair for the existing per-setting test.
- `repair_source_window --ignored --nocapture` passed 5/5. Each 100% CPU window matched
  the whole image exactly after an Exposure edit. Applying Exposure before or after the
  repair produced the same edit. Single source searches on a warm document, radius 0.006,
  included the full-resolution rectangle read. Leica 21.06 ms, D850 9.78 ms, X100T 5.05 ms,
  OnePlus One 9.23 ms and SM-G950U 7.49 ms. These are single samples, not medians.
- `repair_spanning_bands_and_cached_gpu` compared the trusted interiors of the actual
  Bayer export and X-Trans band plans to a whole image with the Clone source outside
  the destination band. Both source positions passed. CPU exact, GPU maximum 1.20×10⁻⁶.
- `LX_ADDITION=retouch LX_CA_CASE=plain additions_camera_routes --ignored --nocapture`
  passed 110 comparisons, 22 per camera. Two Fit sizes, two detail locations, Loupe,
  original, 50% and 2048-pixel exports, repeated. Peak ΔE above the linear threshold
  was 0.00939 on Leica, 0.00492 on D850, 0 on X100T, 0.00268 on OnePlus One and 0
  on SM-G950U. The fixture includes a corner, overlapping strokes, a remote source,
  a long stroke, Clone and a stroke at the nominal detail edge.

- The same harness passed another 354 comparisons on OnePlus One, including the second
  view of every case. Dehaze, Clarity, Structure, Texture, Mixer, Effects, Noise,
  Remaining fringes, a radial mask, crop, turn with mirror, straighten, perspective and
  a synthetic LCP each ran separately and then together. Peak ΔE was 0.01131 with
  lens correction. Dehaze alone peaked at 0.00912. With everything active, the existing
  cropped Dehaze restriction sent resident previews through CPU fallback. The requested
  device and host outputs agreed there, but those previews do not prove GPU execution.
  The combined export logged GPU Presence. No other camera ran the pairwise matrix.

- `cargo test --offline --release -p lx-app -p lx-pipe --tests --no-fail-fast -- --test-threads=1`
  gave 275 app passes and 3 failures, 232 pipe passes and 7 failures initially.
  After targeted reruns the totals were 278 app and 239 pipe passes, with 60 and
  31 existing ignores respectively. Counted each outer test once. The deliberate
  panic_writes_a_local_crash_report child failed as expected and robustness passed 6/6.
  The broad run began before final compaction. The optimized pipe unit tests passed
  112/112 active cases. The complete integration suite was not rebuilt a second time.
- edit_sync passed 6/6 after adding a repair to the per-setting fixture and checking
  the unticked default. p842_auto_wb_shots and workspace_tabs passed 1/1 each after
  temporarily redirecting their hardcoded screenshot outputs into task scratch.
  Both test files were restored. cr3_p807 passed 4/4 using CARGO_TARGET_TMPDIR.
  presence_twin passed 3/3 using P534_ORACLE_DIR with the existing OpenCL captures.
  gpu_route_parity initially exceeded the 100 ms X30 crop batch limit. It passed
  in isolation in 141.65 s with the same limit.
- SHA-256 matched for the 9 initial entries (Leica listed twice), 94 named corpus
  files inventoried before integration tests, and 20 CR3 paths before the scratch
  rerun. These manifests overlap. They do not establish independent before hashes
  for every incidental earlier unit-test read.
- Task target reached 12,953,969,130 bytes. Cargo declined whole-target cleaning
  because CACHEDIR.TAG was absent. The sandbox blocked recursive target deletion.
  `cargo clean --offline --release` removed 11.9 GiB. Removing generated pixel
  dumps and captures left 8,433,441 bytes of logs, manifests and test state.

## D850 drag measurements

`additions_drag_benchmark --ignored --nocapture` with LX_CA_STEPS=101,
LX_THREADS=32, native CPU, 2880×1620. Values are median ms over 100 steps
after the first frame. The second implementation stores covered runs and restores
the previous dirty pixels when it owns the output. The second Fit column uses a
separate run after CR3 finished. The baseline varied enough to prevent attributing
the change in total frame time to the optimization.

| Control | Repairs | Initial Fit | Initial 100% | Final Fit | Final 100% |
| --- | ---: | ---: | ---: | ---: | ---: |
| Exposure | 0 | 42.35 | 65.07 | 69.87 | 115.87 |
| ExposureRepairs | 1 | 42.37 | 63.76 | 67.77 | 114.87 |
| ExposureRepairs | 50 | 41.40 | 62.70 | 65.34 | 114.73 |
| MoveRepair | 1 | 44.30 | 71.86 | 68.69 | 118.18 |
| MoveRepair | 50 | 46.35 | 75.18 | 68.10 | 121.58 |
| MoveSource | 1 | 44.09 | 73.31 | 68.64 | 118.98 |
| MoveSource | 50 | 43.75 | 75.08 | 68.71 | 120.77 |

Exposure with 50 repairs stayed within the +5 ms CPU allowance. The final run
missed the 60 ms movement target at both scales. Even Exposure without repairs
exceeded 60 ms at both scales. Initial Fit met the target. Maximum process working
set sampled in the initial series was 1,501,249,536 bytes. GPU Fit <12 ms, detail
<16 ms and Exposure overhead ≤3 ms await the integrator's offscreen benchmark.

## Performance guide §9 for P8-93b

- [x] Port tests at 1 and 8 workers passed before and after compaction. The historical
  42-case oracle was not rerun. The camera matrix preceded the final storage change.
  The band and geometry tests exercised the optimized code.
- [x] The existing lx-vmath kernel retains the eight-pixel scalar comparison including
  NaN and −0. New code copies contiguous runs and does no new blend arithmetic.
- [ ] The original kernel had zero __mm256_ calls. No new application assembly count.
- [ ] Replay retains 64 MiB of tiles and 64 MiB of input rectangles per store after
  trimming. Scratch, RAW checkpoints, upload and the CPU output are additional.
  A changed GPU edit repacks all visible spans. A shared CPU plane can force a copy.
- [ ] No new serial full-image pass for ordinary spots. The initial CPU copy uses
  parallel bands. Large strokes can span the image. Only the port has 1 vs 32 timings.
- [x] Empty edits skip the reader, replay and dispatch. No repair field or repair hash
  bytes for default edits. Device startup includes the extra pipeline.
- [x] Neighbourhood reads include the ring and separate source. Bayer and X-Trans
  seams covered, including a source in another band and a move on a warm cache.
- [x] repair_invalidates_output_but_not_demosaic checks the output hash, stored source
  and disabled edit. Checkpoints include the repair and upstream lens information.
- [x] Fit, 100%, Loupe and both export scales covered on Bayer and X-Trans.
  Geometry combinations covered on OnePlus One and synthetic Bayer.
- [x] The resident f32 overlay uses a pooled upload, startup pipeline creation and
  one compute dispatch without readback. CPU Replay supplies the device pixels.
- [ ] No equal-work darktable timing. Its Heal kernel differs from GreyCard.
  GPU timing and VRAM measurements remain with the integrator.

## Remaining limits

- The source timings start with a loaded document after Fit. A cold prefix may prepare
  the whole RAW mosaic and profiled Noise may need whole-image statistics. The GPU
  reader has its own CPU prefix. No cold latency bound was established.
- No repaired rotated-sensor fixture, Metal run, actual AI denoise inference or AI mask
  input comparison. AI reuse follows the unchanged inference key. The radial mask test
  does not establish colour and brightness mask guide accuracy independently.
- A long diagonal stroke can allocate a large rectangular scratch plane. A packed
  upload over the device storage binding limit returns an error. Stress testing
  such strokes and measuring peak device memory remain open.
- The pair matrix uses one camera and a synthetic lens profile. The cropped Dehaze
  path still requires the whole camera picture and can fall back to the CPU.
