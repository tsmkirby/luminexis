# P8-74 — CPU Texture

Four-channel Texture beat shipped darktable 5.6.2 at Fit and full size on all three cameras. All six CPU export hashes matched. The D850 still misses both drag targets.

## Module times

Median ms [min, max] for seven alternating pairs at 32 workers. The stock P8-73 driver calls `process` and includes fresh scratch in the clock. Each comparison used the same captured input, parameters, scale and region. Max and RMS error were zero in linear Rec.2020. This replay excludes unused alpha. The scalar and captured fixture tests below compare all four lanes by bits. Peak working set is process-wide MiB for LUMINEXIS / darktable, including capture or comparison.

| Camera and region | LUMINEXIS | darktable | Peak MiB |
|---|---:|---:|---:|
| D750 Fit 1169×781 | 14.99 [13.32, 15.86] | 20.46 [17.95, 22.53] | 103 / 806 |
| D850 Fit 1169×778 | 12.49 [11.42, 13.73] | 16.99 [15.62, 18.60] | 103 / 1418 |
| X-T5 Fit 1169×779 | 12.50 [11.67, 13.26] | 18.34 [16.58, 20.46] | 103 / 1269 |
| D750 full 6032×4032 | 351.63 [346.01, 363.54] | 530.32 [505.45, 548.43] | 2604 / 1997 |
| D850 full 8288×5520 | 659.17 [647.74, 671.51] | 947.10 [920.49, 978.11] | 4893 / 3674 |
| X-T5 full 7728×5152 | 569.22 [553.98, 576.02] | 830.44 [801.26, 846.92] | 4259 / 3210 |

An earlier D750 probe retained scratch between warm and timed calls. Fit took 11.54 [10.86, 12.10] against 21.77 [19.61, 23.71]. Full took 302.10 [294.09, 320.19] against 539.20 [521.86, 540.49]. The driver change was removed. The allocation-inclusive D750 runs preceded the final optional preview blend. The four-channel arithmetic stayed the same.

Peak memory was higher for native full-size runs. The comparison retains the capture and builds linear RGB copies outside the clock. These process peaks cannot isolate kernel memory.

The original P8-73 D750 medians were 69.94 ms at Fit and 2560.34 ms full. Those are historical figures. The comparisons in the table use the same session.

Each scale now decomposes and accumulates detail in one parallel loop. The last scale adds the residue directly. Rows in the same phase of the wavelet step run together so four of five source rows can stay in cache. Each coarse row includes the replicated edges for the next scale. AVX2 handles two Lab pixels or eight lightness values at a time. The portable loop also handles tails. Tap and band order are unchanged.

The stock cache lends the coarse planes across calls. Lightness uses a separate single-channel sum until the final write. A forward, uniform Lab L blend in a global preview can write the blended pixels and mask alpha there too. Exports with that blend use the lightness kernel and still publish the usual mask. Other blend spaces and modes keep the four-channel path.

## D850 Exposure drag

One adjacent pair with the P8-72 baseline, eight steps per cell. Median ms before → after. These are diagnostic app times. Peak working set was 5.69 → 5.87 GB. Same offscreen 1920×1080 canvas, scale 1, sharpening on, fresh data and catalogue for each run. The three smaller views rendered 1174×782, 1408×938 and 2348×1563. At 100% the Mixer used 2160×1316 and Texture alone used 2976×2224. The combined edit ran Texture at 8288×5520 and reconstructed Clarity at 1944×1118.

| Edit | Fit | 1.2× Fit | 2× Fit | 100% |
|---|---:|---:|---:|---:|
| Texture | 29.8 → 26.0 | 33.0 → 28.8 | 77.1 → 64.8 | 139.3 → 106.2 |
| Clarity, Texture and Dehaze | 38.3 → 36.4 | 41.0 → 41.1 | 103.0 → 88.6 | 796.6 → 527.0 |
| Mixer | 42.0 → 38.5 | 59.8 → 55.4 | 152.1 → 151.6 | 118.3 → 119.3 |

The combined 100% range fell from 757–807 to 494–541 ms. In the last eight full-frame calls Texture fell from 489.74 to 220.77 ms. An intermediate build with a separate uniform blend took 288.32 ms in Texture and 592.6 ms per step. The final trace interleaves Fit work with full-frame Texture and records 11 instrument updates across the run. Scheduling was unchanged.

## Remaining work

- Combined Presence misses 450 ms by 77 ms. Texture feeds the entire Clarity pyramid through Sigmoid. Cropping before that reduction changes its input. Sigmoid took 75.32 ms and its two conversions about 33.5 ms each. Clarity took 126.34 ms. A next experiment is a strip walk through both conversions and Sigmoid when no intermediate result is needed.
- Mixer at 2× misses 120 ms by 31.6 ms. The step ranges overlap at 145–199 and 146–186 ms. The stage took 98.05 → 99.39 ms. Exposure changes the guide. Both recursive directions need the preceding state in each lane. This profile does not establish a lower bound on exact computation.
- GPU time, GPU memory and the full integration suites remain with integration. The CPU comparison does not establish a win over OpenCL. No Metal measurement. Only the Vulkan SPIR-V writer changed. No new platform API, dependency or bridge use. Non-AVX2 machines use the scalar kernel.

A temporary release probe timed `process_in` on synthetic RGB at 2348×1563 and scale 2348/8288 with filtering on. Medians of the last eight of ten calls were 101.27 ms total, 27.45 prefilter, 46.60 guide, 10.71 HSB and Scharr preparation, 9.99 output, 2.93 input and 2.75 for the two single-channel blurs. Inside the two filters the five paired vertical scans took 29.43 ms and the horizontal scans 20.22 ms. Changing the column block from 64 to 32 gave 98.58 ms total and 27.19 ms vertical. The small gain in one synthetic run did not justify changing the Mixer CPU code. The probe used the stock 1.5 and 1.0 radii, Blue brightness 0.8 and a repeating ramp. It is separate from the app trace.

## Full-size export hashes

A temporary lx-app test ran `Document::export_opened` with default settings at 32 workers. Each float went to `DefaultHasher::write_u32` as bits. Texture was +30. The combined edit added Clarity and Dehaze at +30 and Blue Lum at −20. Each cell gives the same hash before and after. Final Texture stage times in these single runs were 119 / 119 ms on D750, 241 / 221 ms on D850 and 190 / 211 ms on X-T5 for Texture / combined. These include the blend.

| Source | Texture | Combined |
|---|---|---|
| D750 6032×4032 | f045299ab5eb5dac | 0b20db541bd836f4 |
| D850 8288×5520 | e84edae641d6eb01 | c4e2b8e7b9165d74 |
| X-T5 7728×5152 | 5760523175291dac | 391fe9c3b5fb634e |

## Checks

- `cargo test --offline --release --manifest-path ports/lx-op-atrous/Cargo.toml` with LX_THREADS 1, 8 and 32. Two tests before and three after at each count. The shipped curves, Fit and tiny fixtures compare all bits with both worker references. The old scalar walk remains a test reference. No tolerance changed.
- `cargo test --offline --release -p lx-pipe --lib -- uniform_texture_matches_lab_blend mixer_spirv_omits_workgroup_clear` passed both tests. The built test binary passed both again at 1, 8 and 32 workers. Nine blend cases cover three sizes and three weights. The shader test checks the emitted Gaussian vertical and horizontal kernels and Mixer front for the initialization barrier.
- The Mixer rounding atomics and optional IEEE helper store before loading their own lane. Each live Gaussian invocation fills its own tile column from begin through start before either scan. Inactive lanes return. The line fallback never reads the tile. Other shader sources retain Naga defaults.
- `cargo rustc --offline --release --manifest-path ports/lx-op-atrous/Cargo.toml --lib -- --emit=asm=kernel.s -C codegen-units=1` gave zero matches for `call.*__mm256_`. The offline release lx-app build passed.
- Set `P859_HOME_DIR=D:/Dev-temp/luminexis/P8-74`. Ran `C:/msys64/ucrt64/bin/python.exe -B bench/p873/run.py build-cpu`, then `cpu --module atrous --camera CAMERA --route ROUTE` for the six rows above, 42 pairs. The offscreen runs used the zoom_drag.sh arguments directly with task-local output paths, `--bench-zoom-drag`, `LX_GPU=off LX_PIPELINE=native-cpu LX_THREADS=32 LX_PIPE_STAGE_MS=1 LX_ZOOM_EDITS="mixer texture presence"`. Photo and fixture hash checks passed. The source diff added no damaged UTF-8 characters. No GUI, runtime rebuild or test relaxation.
- Final task target size 3,380,937,098 bytes. Temporary probes and catalogues removed.

## Performance guide section 9

- [x] Focused parity before and after at 1, 8 and 32 workers, unchanged tolerances.
- [x] lx-vmath lanes and scalar checks include NaN, −0, odd widths, tiny frames and all eight scales.
- [x] Zero calls to `__mm256_` in the Texture assembly.
- [ ] Drag scratch reused. Standalone calls and uncached exports allocate planes. A small list of row references is built per band. GPU buffers unchanged.
- [x] No serial pixel pass. Synthetic 1169×781 warm medians at 1 / 32 workers were 81.67 / 10.77 ms for four channels and 20.71 / 3.13 ms for L. Both output checksums agreed across 1, 8 and 32.
- [x] Neutral controls still emit no instance.
- [x] Full rows with replicated halos. Scalar comparison includes boundaries and tails.
- [ ] Existing stage hashes unchanged. No new parameter or cache key. No dedicated hash invalidation test this round.
- [ ] Fit, scaled zoom, 100% and full Bayer and X-Trans exports covered. No dedicated Loupe, band, resize, crop or rotation matrix.
- [x] Existing GPU twins, pool and prewarm retained. No new readback or precision change.
- [ ] Matched CPU times and process peaks above. GPU comparison pending outside the sandbox.

## Proposed performance guide addition

For a dilated five-row filter, group output rows by their remainder modulo the step. Adjacent jobs then share four input rows. Combine this with accumulating detail during decomposition. Together with vectorization and padding, D750 full Texture went from 2560 ms in P8-73 to 352 ms. Report fresh and retained scratch timings separately.

## Proposed STATUS row

P8-74 | Four-channel CPU Texture beats darktable 5.6.2 at Fit and full size on D750, D850 and X-T5. Six export hashes match. D850 combined Presence at 100% improved from 797 to 527 ms. Mixer at 2× Fit remains at 152 ms.

## Proposed README text

CPU Texture now processes lightness alone when the Lab blend keeps the original colour. On the D850, a 100% Exposure step with Clarity, Texture and Dehaze took 527 ms, down from 797 ms.

## Integrator additions

Repeated outside the sandbox, seven pairs each: Texture D850 Fit 12.1 [11.5, 13.0] against 18.9 [17.5, 20.8] ms, full size 648 [631, 669] against 947
[927, 966]. No difference in the picture.

One Exposure step, D850, P8-72 and this version in turn, two runs each on the CPU, ms: Texture at 100 % 138 → 101, at 2x Fit 76 → 64. Clarity, Texture
and Dehaze at 100 % 782 → 524, at 2x Fit 104 → 88. The Mixer is level.

GPU, three runs each: Mixer at Fit 20.1 → 18.8, at 2x Fit 40.3 → 36.6. At 100 % the ranges overlap (48 to 53 → 43 to 50). Clarity is level.

All nine full-size export hashes (Texture, Mixer, all four edits on three cameras) computed again with the final code match. Suites: lx-pipe 175, lx-library 40,
lx-app 214 passed (the crash-report test prints one deliberate FAILED line).
The export check crashed once (0xc0000005) before it passed. Its log was not kept, so the crashed program is not known; compiler crashes with this code are
common on this computer. Afterwards the module tests passed 25 of 25 runs and drags with Texture ran on all three cameras.
