# P8-84 · AI denoise in Noise

2026-12-28 · Round 2 · Partial

## Photographer workflow

Off, Profiled and AI retain separate amounts. Fast, Balanced and Best use the existing Bayer or X-Trans models. The default Luminance rises from 35% at ISO 200 to 100% at ISO 3200. Unknown ISO and Color start at 100%. History, presets and Noise transfer carry the settings. The card shows the tier and amounts, download size, local-processing notice, licence name and a fold for the terms. The original licence bytes are used for consent. Progress follows completed tiles. A processor duration comes only from the current run.

A manual tier remains pending until it succeeds. Develop export snapshots the current semantic edit when queued, including the previously committed tier or Off. A later commit cannot change that snapshot. Batch export reads each catalogue cursor after the storage fence. The edit is never silently downgraded on an output cache miss.

## Execution and memory

- Develop resolves only in memory. The first frame on open and any replay with a missing pair show the other edits. The controller checks the photo and tier, runs a background disk lookup, then requests consent if needed. Completion invalidates Fit and detail even when the edit values are identical. Declining or cancelling suppresses repeated prompts for that tier until the selection changes.
- One open source shares up to two completed pairs. A second is retained when available RAM exceeds another pair plus 512 MiB. A short handoff mutex protects only references. Output jobs pin their own pair. No shared inference lock remains. Concurrent misses can compute independently and use unique temporary names.
- AI export, edited thumbnails and slideshow run off the render worker. Queue, thumbnail batch and slideshow cancellation reach the tile callback. Library preview errors are reported. Print uses a linear Rec.2020 export for active AI edits on the print thread. A sheet is still a single output.
- Both full-size halves use packed RGB f32, 24 bytes/pixel versus 28 previously. At 45 MP that is 1.08 GB versus 1.26 GB before reduced planes and scratch. The network sees recovered highlights. No network or blend mathematics changed.
- The v3 disk entry is the network RGB plane at 12 bytes/pixel plus 64 bytes. The key includes model files, provider preference, precision and tile overrides, CFA, size, gains and fixed-chunk digests of both input taps. Reading and verification overlap demosaic. Writes run after inference on a separate thread. Cache Off bypasses reads and writes. The default cap is 10 decimal GB.
- The native GPU camera stage keeps separate Fit and detail inputs keyed by pair digest, region, scale and filter. A pan replaces the detail region. The prewarmed f32 shader reads both planes and writes the camera input without readback. Regions above 10 MP or the binding limit retain the single uploaded host blend. Source changes, spare-frame release and reclamation release resident planes. Small discrete cards below 8 GiB request spare reclamation before a Develop job.
- CPU processing uses lx-par row bands, lx-vmath AVX2/FMA groups of eight, and scalar tails. A stale camera checkpoint lends its allocation to the next blend when uniquely owned. No new dependencies or Windows-only APIs. No bridge changes.

## Timings and memory

D850, 45 MP, 2880 × 1620. Release offscreen app path, 32 workers, default sharpening. CPU render medians in ms from seven steps after two warm-ups. The network ran with the supplied WebGPU runtime. The GPU drag figures below come only from the integrator's pre-change run.

| Route | Exposure Off | Exposure AI | Luminance | Color |
|---|---:|---:|---:|---:|
| CPU Fit, round 1 | 40.7 | 43.0 | 61.1 | 58.6 |
| CPU Fit, round 2 | 42.0 | 40.3 | 51.3 | 50.8 |
| CPU 100%, round 1 | 58.9 | 49.6 | 61.2 | 59.4 |
| CPU 100%, round 2 | 60.6 | 48.1 | 54.8 | 52.7 |
| GPU Fit, before resident blend | 6.9 | 6.9 | 17.7 | 18.0 |
| GPU 100%, before resident blend | 9.4 | 9.4 | 51.3 | 51.6 |

Final CPU Luminance / Color ranges were 50.0–51.9 / 49.9–53.4 ms at Fit and 53.5–57.2 / 50.8–56.6 ms at 100%. The CPU benchmark completed in 26.89 s including all three networks. Observed peak process working set was 3.64 GB. The integrator measured 5.6 GB total card usage before round 2. No new GPU timing or VRAM claim from the sandbox. Recheck with LX_NOISE_GPU_ONLY=1 and ai_noise_drag_benchmark outside it. The previous external cold totals were 6.5 / 8.0 / 10.3 s for Fast / Balanced / Best.

LX_NOISE_PROFILE=1 splits preparation, key, recovery plus demosaic and packing, model load, network, independent write, reduction and first Fit. First Fit includes reduction. These are CPU-side measurements in ms. The asynchronous write overlaps subsequent work.

| D850 | Prepare | Key | Recovery + RGB | Read + verify | Reduction | Write | First Fit render |
|---|---:|---:|---:|---:|---:|---:|---:|
| Fast | 45.8 | 8.3 | 159.5 | — | 181.8 | 1518 | 261.0 |
| Balanced | 43.1 | 8.2 | 180.1 | — | 173.4 | 1452 | 278.2 |
| Best | 42.4 | 8.4 | 176.8 | — | 182.0 | 1469 | 288.2 |
| Disk | 39.7 | 8.7 | 168.8 | 238.6 | 179.6 | — | included in total |

Disk to Fit was **543.2 ms** excluding file decode, versus 878 ms in round 1 on the CPU path. The benchmark waits for outstanding writes before starting the disk test. The fresh and disk Fit buffers compared equal. The 500 ms target remains open. Reading and verifying about 540 MB and reducing the pair dominate. The standalone key pass measured under 9 ms. The decode exposes a process-local identity, so the persistent key still hashes content, in parallel.

**Proposed performance guide addition.** Remove the stale camera checkpoint before asking to reuse its plane. Keeping an Arc in the checkpoint until after the new blend prevented reuse. Two successive D850 runs measured 67.7 → 51.3 ms for Fit Luminance and 76.2 → 54.8 ms at 100%. These are single-run medians, pending an alternating comparison.

## Verification

Commands ran from luminexis with offline Cargo, isolated settings, read-only registered models, ONNX Runtime 1.28.0 WebGPU and offscreen rendering. Source hashes matched before and after. No live download, desktop window, bridge build or model modification. The temporary assembly and failed-test scratch were removed. The redirected target directory finished at 3,812,950,876 bytes including the release build and eight small panel captures.

- `cargo test --offline --release -p lx-app --lib --test noise_panel --no-run` built both test programs. The final library additions also built with `cargo test --offline --release -p lx-app --lib --no-run`. The following filters ran directly on the release binaries with `--include-ignored --nocapture --test-threads=1` or `--ignored` for individual offline cases.
- `ai_denoise` passed 3 tests. Integrity, truncation, eviction, defaults, a 4 GiB policy check, tile selection, injected provider failure and cancellation were covered.
- `noise_panel ai_noise` passed 3 tests. The Sony test counted zero new network runs for white balance, Exposure, undo, redo, returning to the retained tier and disk reopen. Fast after Balanced added one. Damaged entries were rebuilt. The Vulkan test initially caught a stale Loupe after reopen. It passed after invalidating the detail token and images. Consent refusal passed with an empty store. Inspected the licence, running, finished and unavailable captures at 100% and 150%. The balanced licence prompt shows 9.0 MB and the header shows 68 / 100 for this photo.
- `ai_noise_transfer_runs` passed 1 test. With disk disabled, semantic Noise paste to Sony and sync to Fuji each sent a miss with zero render-worker runs and needed one background preparation each. This exercises the transfer operation and worker message directly, outside the catalogue selection UI.
- `ai_noise_pending_export` passed 1 offscreen test. While Fast was pending, the Develop export source still held Balanced. Its 511 × 337 bounded export matched the earlier Balanced export exactly. `ai_noise_missing_output` passed 1 test. An empty store produced a model-not-installed error with zero network runs and the subsequent plain export succeeded.
- `cargo test --offline --release -p lx-pipe --lib ai_ -- --nocapture` passed 3 tests each with LX_THREADS=1 and 8. SIMD versus scalar included NaN and signed zero. Odd Fit reduction versus full blend max 4.172325e-7. Vulkan versus CPU max 0 across 30 cases per run including odd Fit, detail pan, strip, whole and five amount combinations. The test checks that changing the amounts retains the same buffers.
- `ai_noise_detail_matches_whole` passed 4 runs, Sony DSLR-A200 and Fuji X100T each at 1 and 8 workers. Original-size CPU export, 750 × 564 detail and Loupe (968 × 728 Sony, 859 × 647 Fuji) all had max error 0 against the whole view.
- `ai_noise_route_matrix` passed 4 runs on the same cameras and worker counts. Odd 957 × 639 Fit bounds, amount change and return, then GPU half export against full host render plus resize. Plain, rotated crop, local contrast mask and Texture passed. Maximum error 7.1525574e-7 Sony and 4.4703484e-7 Fuji, at most one 16-bit code.
- `ai_noise_drag_benchmark` passed on D850 with CPU rendering and separately with LX_NOISE_GPU_ONLY=1. The latter checked texture delivery, with timing reserved for the external run.
- `cargo rustc --offline --release --lib -p lx-pipe -- --emit=asm=<target>/ai.s -C codegen-units=1` produced both lane kernels. Zero matches for `call.*__mm256_`.

## Performance guide section 9

1. Partial. Prior CPU references and current 1/8-worker route tests pass at the original limits. Full project suite not run.
2. Yes. Eight-lane lx-vmath kernels tested against scalar RGB and RGBA including NaN and −0.
3. Yes. Zero intrinsic calls in the assembly check.
4. Partial. Stable regions reuse device inputs and CPU camera storage. Panning still allocates host packing buffers and fresh inference owns full-frame intermediates.
5. Partial. Hash chunks, reductions, packing and blend are parallel. A file reader overlaps demosaic. Model validation still scans floats serially. 1/8 correctness and 32-worker timings only.
6. Yes. Off and both amounts zero skip AI.
7. The blend is a separate camera checkpoint in row bands. The model keeps its original tiled margins. Detail and strip tests pass.
8. Yes for the camera key. Pair and amounts affect the demosaic hash. Return-to-state tests include masks and Presence.
9. Partial. Bayer and X-Trans Fit, detail, Loupe, strips, full and half export, rotation and crop passed. Forced band boundaries and a verified active lens correction remain open.
10. Yes for supported regions. Prewarmed f32, pooled inputs and output, no blend readback outside tests.
11. No corresponding learned demosaic in darktable. No equal-work ratio claimed. External GPU speed and current card peak still required.

## Remaining checks and limits

- The 16 ms GPU target and Exposure regression check require the integrator's unrestricted run. Metal and actual low-VRAM behavior require other hardware. The simulated 4 GiB test covers the app release decision and lx-ai selector separately. It does not emulate an adapter or run an actual failing GPU session. Retry injection covers the app retry function.
- F32 stays on disk and device. Half precision has no real-photo parity evidence yet. A binary16 step near 1 is about 0.00098, too large to assume the linear tolerance. The 543 ms cache hit misses the 500 ms goal. Further work should measure parallel file ranges and reduced-plane preparation. The current path overlaps a single file read with demosaic.
- The route tests lack a registered matching lens fixture and forced export band plan. No automated full catalogue batch, print, slideshow or concurrent multi-client stress run. Print still aborts a combined sheet on the first failed frame. Removing the global lock avoids a foreign job owning it, but independent jobs can compete for GPU memory and a one-tile latency bound was not measured.
- Offline runs did not exercise a live download or transfer cancellation. The separate mask prompt in masks.slint still wraps the raw licence note and was left unchanged.

## Repeated and corrected at integration

- The network first received the mosaic before highlight recovery and blown metal turned pink. It now gets the recovered mosaic: mean chromaticity
  shift in the busiest blown window of the D750 0.033 → 0.0013, test `ai_noise_blown_areas`.
- Reopening a photo before its entry was on disk ran the network again. The pair now comes from the writer. A photo change during the model load no
  longer starts a run. The panel test passes on Nikon D750, Fujifilm X-T5 and Sony A200 with WebGPU.
- RTX 4090 outside the sandbox, D850, 2880 x 1620, median (range) ms: Fit Exposure without AI 8.0 (6.9 to 10.3), with AI 9.9 (9.7 to 10.4), Luminance
  9.7, Color 9.6. At 100 % 8.8, 8.8, 9.3, 9.3. First Fit 4.3 s Fast, 6.2 Balanced, 8.5 Best, of which the network 3.1, 5.4 and 7.7. Disk to Fit 0.56 s.
  Whole card in use at the peak, all programs together: 5.6 GB. The pipe's own pool: 2.22 GB, 1.81 without AI.
- Two tests with wall clock limits (edit reopen, live grading tile) fail beside the new noise tests and pass alone, 5 of 5. They run alone, limits unchanged.
- 24 exports without Noise identical to `main`, Exposure drags without Noise level with `main`.
