# P8-83a | Noise, round 2

2026-12-28. CPU drag and plain 100% pool targets met here. GPU 100% drag, Clarity memory and CPU export remain open. GPU timings need an outside-sandbox run.

## D850 performance

2880 x 1620 offscreen, 8288 x 5520 processed, release build, RTX 4090 Vulkan. One timed sequence in ms. Off / on is the same edit with Noise disabled / Profiled. Each engine ran in its own process. The benchmark took 14.76 s excluding compilation.

| Step | CPU | GPU in sandbox | Target CPU / GPU |
|---|---:|---:|---|
| Fit Luminance / Color | 44.9 / 45.9 | 8.0 / 7.0 | 100 / 12 |
| 100% Luminance / Color | 63.7 / 64.1 | 45.8 / 18.3 | 150 / 16 |
| Fit Exposure off / on | 42.9 / 39.2 | 11.0 / 4.0 | keep |
| 100% Exposure off / on | 62.8 / 52.8 | 18.8 / 13.3 | at most +5% |
| Fit Clarity off / on | 75.0 / 75.6 | 4.6 / 4.8 | |
| 100% Clarity off / on | 292.5 / 295.8 | 52.4 / 51.2 | |
| First Fit Profiled | 284 | 665 | |
| First 100% Profiled | 1159 | 958 | |
| Of which whole-image statistics | 870 | 864 on CPU | once per input |
| Export off / on | 800 / 1506 | 673 / 662 | |
| Export added | 705.6 | -11.1 | 700 / 200 |

The export pair used warm statistics. The negative GPU delta is within run variability and cannot establish the actual overhead. The CPU export filter took 537 ms including 36 ms forward and 59-85 ms for each of seven fused band passes. The remaining 169 ms is the difference outside that timer, including pipeline and buffer work. Cold CPU statistics spent 753 ms in the wavelet routine, including about 242 ms in ordered reductions. Clarity above is 20 to 25. Entering Clarity at 100% took 409 / 1054 ms CPU and 245 / 288 ms GPU.

GPU pool peaks in decimal GB, measured separately for Off and Profiled. Plain Fit went from 1.193 to 1.989 and plain 100% from 2.298 to 2.782 (+0.484). With Clarity at 100% the pool reached 4.211 / 5.490 (+1.279). Clarity keeps the global pyramid and requires the full camera path. Export shared that high-water mark. These are pool counts, excluding driver allocations and unpooled resources. A full RGBA checkpoint alone is 731,996,160 bytes.

## Implementation

* Develop has a closed Noise card, ID 8. A missing ID is inserted after Detail in the saved order. The header shows mode, amounts, change count and Reset. The two controls use ParamRow with live edits, cancel, typed input and accessible actions. Non-RAW sources show the RAW requirement. Camera text is resolved on load. There is no polling, separate analysis job or histogram for Noise.
* The sparse semantic edit stores the mode and both amounts. Off preserves amounts. Reset returns to Off at 50/50. Noise has an appended transfer bit and row. Undo labels and edit equality include Noise. Only the amounts travel to another camera.
* Off and Profiled labels are centred. The global override uses the existing profile resolver. Local Denoise retains its original operator. No new dependency, bridge call or Windows API.
* At unity, the decoded source holds one set of whole-image band sums under the camera input, ISO/profile and transform settings. The two amount curves are excluded. Fit has its own scaled camera cache. The radius is the sum of two taps at each doubling step, 2 x (2^bands - 1), or 254 pixels at seven bands. Demosaic alignment and downstream margins are additional. Panning changes the window and reuses the statistics.
* The retained CPU path uses padded channel rows, AVX2 and lx-vmath with scalar fallback. A row-wise f64 reduction moved a synthetic pixel by 2.6166439e-5. Each channel therefore keeps the oracle f32 order, with parallel channels. Cold unity statistics still use a full host camera and two padded host planes. They are released after reduction. This avoids full sensor GPU storage for statistics but leaves cold CPU tiling unfinished.
* The CPU saves the inner pyramid up to 768 MiB per view, 96 bytes per inner pixel at seven levels. It is cleared on invalidation or spare-frame release after idle. Before compact retention the zoom filter alone took 185-187 ms per edit. Replay takes 14.5-15.1 ms. Fit replay takes about 7 ms. CPU export streams 256-row strips through 512-row rings with cached thresholds.
* The old GPU Exposure restart used a full sensor plane. Plain detail now crops after filtering and keeps a regional restart. Camera runs stayed at four throughout Profiled Exposure and both Noise edits at 100%. Each Noise change still runs the regional wavelet passes. The GPU reuses the disposable input as accumulator and one pooled scratch plane. Seven extra RGBA levels at the measured roughly 10 MP expanded window would exceed 1 GB alone. No GPU pyramid was retained. The first change grew the pool from 2.469 to 2.661 GB, the second to 2.782 GB. This profile does not separate device execution from allocation and submission delays. Eligible unmasked unity exports use sensor bands with overlap.

## Mapping and visual checks

The starting point is Params::for_image with the shipped profile resolver, ISO and highlight preservation. Mode is manual wavelets, colour space Y0U0V0. All seven Y0 anchors receive Luminance/100 and all seven U0V0 anchors receive Color/100. The port samples these flat curves, then multiplies each band's variance term by 32 times the squared sample. At 50 the multiplier is 8. At 100 it is nearly 32. At 0 the corresponding soft threshold is zero. Both zero bypass the operator. Independence refers to transformed wavelet channels. The inverse variance-stabilising transform and downstream colour processing do not guarantee invariant display RGB or Lab components.

Sony DSLR-A200 ISO 800, Fit bounds 961 by 641, linear RGBA RMS change against 50/50

| Luminance | Color | RMS |
|---:|---:|---:|
| 0 | 50 | 0.000490279 |
| 100 | 50 | 0.000778931 |
| 50 | 0 | 0.00369810 |
| 50 | 100 | 0.000001897 |
| 50 | 50 | 0 |

The effect can saturate. Color 50 and 100 gave identical Fit pixels on D750 ISO 100, X100T ISO 400 and Z 5 ISO 400. This does not demonstrate a clearly stronger 100 on every photo. The panel and restart tests use the Sony, on which both endpoints change pixels.

Earlier 100% crops showed fewer coloured speckles on the A200 print, smoother X100T cloud with rock edges preserved and intact Z 5 panel outlines. The new inventory used the native reader and source.metadata across both corpus directories, including CR3. Of 165 inputs, 159 decoded and six failed. The highest reported ISO was 1600 on an EOS D30. None reached 3200, so there are no qualifying before/after crops. Source hashes were checked around the runs.

## Verification

Commands run in luminexis. All app tests ran offscreen.

* `cargo test --offline --release --manifest-path ../ports/lx-op-denoiseprofile/Cargo.toml` passed six tests. The expanded preview test passed separately at 1, 8 and 32 workers in 0.73 / 0.17 / 0.12 s including reference and replay. Scalar and SIMD streaming, cached synthesis and an interior crop matched the serial port.
* `cargo test --offline --release -p lx-app --lib noise_ -- --nocapture --test-threads=1` passed all three regular tests. The X100T detail test also passed separately. Sony and Fuji 100% and Loupe versus whole had max error zero. Coverage includes local plus global Denoise, crop and quarter-turn, histogram, restore and restart.
* `cargo test --offline --release -p lx-app --test noise_panel -- --test-threads=1 --nocapture` passed 3/3. Auto, Clarity, Mixer, Tone Curve and a mask each matched a fresh reopen exactly at Profiled, changed and Off (15 comparisons). GPU Loupe and before/after also passed through the panel.
* `cargo test --offline --release -p lx-pipe --features ai-denoise --test noise_panel -- --nocapture --test-threads=1` passed three regular tests. The CPU test at 1 and 8 workers gave 12 identical digests and zero error against fresh output. Both bodies passed 101 values per axis. Ten GPU Fit comparisons reached 1.580e-6 linear. Two full exports and four pan windows reached 1.610e-6. Maximum one 16-bit code. The opt-in noise_iso_inventory passed separately.
* Set LX_NOISE_PHOTO to the D850 NEF and run `cargo test --offline --release -p lx-app --lib noise_drag_benchmark -- --ignored --nocapture`. One benchmark passed. It reports phase pool peaks, camera counts, cold statistics and CPU band timings.

## Performance guide section 9

1. Serial port and cached parity passed at 1 and 8 with unchanged bounds. The shipped DLL comparison was not repeated in this round.
2. AVX2 eight-wide and lx-vmath, scalar reference, NaN and negative zero included.
3. Release cargo rustc with --emit=asm and one codegen unit showed zero calls to __mm256_.
4. Partial. Warm CPU reuse and GPU pool reuse work. Cold host planes, zero-initialized rings, cold Fit buffers and growth on GPU drags remain.
5. Three independent ordered sums limit cold parallelism. Worker timings above cover the kernel test, not a full one-worker D850 run.
6. Off and both zero bypass filtering.
7. Neighbourhood halo and full band comparisons passed across seams.
8. Effective parameter bytes participate in stage keys. Amount, reset and checkpoint changes passed. Camera metadata is fixed per decoded source.
9. Bayer and X-Trans Fit, detail, Loupe and unity bands covered. Crop and rotation covered on Sony. Resized export and all geometry combinations remain unverified because the band comparator exercises unity only.
10. GPU f32, prewarm, pooled hot scratch and resident display. Export and test comparisons read pixels back. Metal remains untested on this Windows host.
11. Outside-sandbox GPU and same-work darktable timings and memory remain unverified. Sandbox timings cannot close that gate. The table and profiles above identify the remaining misses.

## Proposed PERFORMANCE.md additions

Check a more accurate reduction against the serial reference before changing summation order. In this wavelet the f64 experiment exceeded the linear bound. Measure camera runs and pool peaks per phase. Global Clarity hid a 0.484 GB plain zoom increment behind a much higher peak. Isolate benchmark engines in separate processes so export uses the requested backend.

## Repeated at integration

RTX 4090 outside the sandbox, D850, 100 %, ten steps after two warm-up steps, median (worst): Luminance 23.3 ms (24.3), Color 19.8 (23.8), Exposure with
Noise on 7.9 (9.0). CPU: 65.6 (71.4), 65.1 (66.8), 46.4 (49.6). Export added nothing measurable on the GPU and 668 ms on the CPU.
Before this round the single steps took 440 ms on the GPU and 2,920 ms on the CPU.

Suites: lx-pipe 210 passed, the small crates 190, the port 6, lx-app 265. In lx-app the reopen-time gate failed once under suite load (34.9 ms, limit 20)
and took 7.3 to 8.2 ms in six runs alone. The copy test had no Noise edit to copy; it has one now and passes. 24 exports without Noise are
identical to `main`, and Exposure drags without Noise are level with `main` on both engines.
