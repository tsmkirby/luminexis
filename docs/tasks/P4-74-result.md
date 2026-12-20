# P4-74 GPU speed fixes

## Baseline

Prior main measurements (GPU timestamps): Lanczos3 at half scale 36.9 ms Sony / 5.2 ms M10, gamma 22.0 / 1.1 ms, and opposed M10 14.786 ms (5.25% clipped). Darktable scaled export used a 2048-pixel long edge, so the new harness measures both scales. Targets are 9 / 5 ms finalscale and 9 ms opposed M10. Geometry baseline suite passed 12 tests (2 ignored).

Raw SHA256 before: Leica `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`, Sony `92d962578abe59f686ae57016e87d5f81e03f17404bd1959aa9628bd5a52ca91`. Existing read-only LibRaw converter generated normalized mosaics in the sole target directory. No darktable or git command run.

## Investigation and changes

- The main benchmark used 0.5 scale (12 Lanczos3 taps), while darktable's 2048 bounding box requires 18 taps on M10 and 28 on Sony. CPU axis plans already share index/weight pairs across every row/column. The old RGBA shader repeated each tap's address and weight loads four times, one scalar channel at a time. The new vector accumulator shares address and weight calculation, retains separate rounded multiplies and adds in CPU tap order, flushes subnormal results, and explicitly handles SSE NaN/Inf priority. Mask arithmetic remains on its existing scalar path. Both geometry finalscale tests passed, including all four bit-exact kernels and long tap vectors.
- Repeated standalone evaluations re-uploaded and read back a full image; the pool also evicted buffers of every other size on misses. This churn produced large (up to 36 ms) swings even within identical GPU dispatches. Multi-sized scratch reuse retains buffers within the configured cap and evicts them on graph resize. New resident benchmark methods upload once, run the existing device buffer paths repeatedly, and do no image readback. `gpu_bench` retains its half-scale lines and adds 2048-pixel output lines. A real standalone `gpu_bench_p474` harness uses LibRaw normalized CFA mosaics and CPU RCD RGBA, with 1 warmup and 5 timed samples. Adapter RTX 4090 Vulkan, timestamp period 1 ns.
- Gamma's standalone original dispatch took 0.533 ms M10 and 1.306 ms Sony, so no workgroup-count or storage binding fallback is present on this device (the original 16x16 grid for Sony was only 598x399). The original main benchmark's 22 ms figure is consistent with resource pressure from repeated uploads/allocations; the precise cause of driver migration was not instrumented. Gamma now uses a 32x8 workgroup for contiguous rows and shares the multi-size scratch reuse and resident timing path.
- Opposed reduction profiling revealed a benchmark bug: the extra bounded pass left the reduce uniform at the last 512-tile chunk, so the 0.308 ms prior standalone reduce figure timed only that chunk. The whole baseline M10 pipeline was 13.992–14.346 ms; independently timestamped bounded passes: clear 0.239, mask 0.148, dilation 0.335, gather 1.496, reduce 11.058, fold 0.012, reconstruction 1.111 ms. A new parallel compaction stage packs each 1024-site block's candidate deltas by color and sensor order. Reduction reads dense lists and skips empty blocks, adds every candidate individually in the original order, and folds unchanged. The existing gathered fallback remains for scratch that exceeds limits. Corrected full reduction p50 4.040 ms; bounded pass profile clear 0.238, mask 0.147, dilation 0.332, gather 1.522, compact 0.060, reduce 4.152, fold 0.012, reconstruction 1.110 ms. Full in-pipe p50 7.396 ms (prior measured 13.992 ms, darktable 9 ms).

## Measurements so far (ms, device p50)

Raw-demosaiced standalone original eval baseline (half-scale / 2048 / gamma): M10 Lanczos3 3.791 / 2.977 / 0.533; Sony 6.895 / 9.335 / 1.306. Repeated evaluations exhibited additional sporadic 12–36 ms samples. After vectorization and resident measurement, M10 0.923 / 1.036 / 0.499; Sony 2.321 / 2.083 / 1.274 (gamma before 32x8 change). Sony 2048 Lanczos3 horizontal 1.737 ms, vertical 0.343 ms, 28 maximum taps. Final gamma and gate results are recorded below.

## Final device timestamp results

A second A/B used the same resident harness, pool, raw-derived RGBA, and scale for both scalar baseline and vector candidate. Only the RGBA finalscale shader was switched back to the original scalar implementation for the baseline, then restored. This isolates the per-tap computation improvement from the repeated-upload/readback benchmark effect.

| Kernel | M10 0.5 scalar ? vector | Sony 0.5 scalar ? vector | M10 2048 scalar ? vector | Sony 2048 scalar ? vector |
|---|---:|---:|---:|---:|
| Bilinear | 0.907 ? 0.898 | 2.299 ? 2.293 | 0.742 ? 0.724 | 1.871 ? 1.598 |
| Bicubic | 1.269 ? 0.901 | 3.622 ? 2.297 | 1.211 ? 0.736 | 3.920 ? 1.657 |
| Lanczos2 | 1.272 ? 0.900 | 3.407 ? 2.317 | 1.209 ? 0.736 | 3.927 ? 1.656 |
| Lanczos3 | 1.923 ? 0.920 | 4.884 ? 2.321 | 1.925 ? 0.852 | 6.364 ? 2.111 |

The Sony 2048 Lanczos3 scalar pass times were approximately 5.62 ms horizontal and 0.73 ms vertical. Vectorized times were 1.76 and 0.35 ms. The horizontal intermediate has 13,058,048 RGBA pixels; the vertical output has 2,793,472. The horizontal pass accounts for most computation and source traffic. The tap planes are already only O((ow+oh)*taps) and shared among rows or columns; multiplying them by the orthogonal dimension would increase traffic. Both passes retain CPU tap order and exact special-value handling. The scalar-to-vector A/B captures the shared address/weight loads and precise arithmetic cost together. No separate relaxed-precision timing was used.

| Stage | Prior main | Fresh original standalone eval | Final resident | darktable GPU target |
|---|---:|---:|---:|---:|
| M10 Lanczos3 2048 | 5.2 (half scale) | 2.977 | 0.852 | 5 |
| Sony Lanczos3 2048 | 36.9 (half scale) | 9.335 | 2.111 | 9 |
| M10 opposed at clip 1.0 | 14.786 | 13.992 | 7.294 | 9 |
| M10 gamma | 1.1 | 0.533 | 0.499 | not run |
| Sony gamma | 22.0 | 1.306 | 1.273 | not run |

Gamma processes 2.55 times as many pixels on Sony and the final device time scales 2.55x. The 976 MB Sony input fits the selected storage binding limit, and both original and revised dispatch dimensions fit the device's workgroup-count limits; the original implementation returns an error if the standalone storage limit is exceeded, with no CPU fallback. The 32x8 shape coalesces a full warp along a row. The timing path eliminates repeated large source writes, output readbacks and mixed-size scratch churn. The prior 22 ms sample was not reproduced in the standalone harness and the main bridge benchmark was not run, so the exact cause of that main-run spike remains unconfirmed. The native gamma path already consumes a resident colorout buffer and uses the same revised dispatch and scratch pool.

M10 opposed final independent profile: clear 0.238 ms, mask 0.147, dilation 0.333, gather 1.498, compaction 0.061, ordered reduction 3.964, fold 0.013, reconstruction 1.112. Full reduction re-timing p50 3.849 ms. The compact scratch reserves up to 1024 candidates per color per block and only activates when both mask storage and partials capacity permit it. It adds about 286 MB on M10. The fallback retains its original smaller workgroup scratch and ordered reduction. The entire real M10 CPU/GPU opposed comparison returned **zero bit mismatches** at 23,808,384 sites, including all 1,248,775 clipped sites.

## Reproduction

From `C:\Dev\LUMINEXIS-speed`, using the sole `luminexis/target` directory:

```powershell
$env:Path = 'C:\msys64\ucrt64\bin;' + $env:Path
$env:CARGO_BUILD_JOBS = '8'
$env:LX_THREADS = '8'
$env:LX_QUIET_CRASH = '1'
& C:/msys64/ucrt64/bin/gcc.exe -O2 luminexis/crates/lx-pipe/examples/p471_raw_dump.c -lraw -o luminexis/target/p471_raw.exe
$sony = Get-ChildItem C:/Dev/LUMINEXIS_data/corpus/sony -Filter '*.ARW' | Select-Object -First 1
& ./luminexis/target/p471_raw.exe $sony.FullName luminexis/target/p471_sony.f32 9568 6376
& ./luminexis/target/p471_raw.exe (Resolve-Path bench/work/corpus/leica.dng) luminexis/target/p471_leica.f32 5976 3984
Set-Location luminexis
$env:LX_P474_PROFILE = '1'
cargo run --offline --release -p lx-pipe --example gpu_bench_p474 -- target/p471_leica.f32
cargo run --offline --release -p lx-pipe --example gpu_bench_p474 -- target/p471_sony.f32
Remove-Item Env:LX_P474_PROFILE
cargo build --offline --release -p lx-pipe --example gpu_bench --example gpu_bench_p474
cargo test --offline --release -p lx-pipe -- --test-threads=1
```

`gpu_bench` was compiled successfully but never executed. The existing geometry and highlights gates were retained; the compact shader entry was added to the offline validation list. No CPU port arithmetic changed. No git commands, GUI windows, or GPU faults occurred. The source raw SHA256 hashes were rechecked and exactly matched the initial hashes. During implementation, a Rust compiler `STATUS_ACCESS_VIOLATION` occurred on experimental changes to the `GpuPipe` type/helper methods; those designs were abandoned and normal offline builds succeeded. No build path reported `Access is denied`.

## Final gate

`cargo test --offline --release -p lx-pipe -- --test-threads=1` completed successfully against the final sources. **66 passed, 0 failed, 11 ignored** (existing explicit timing/safety probes).

Library 25/25, filmic 3/3, geometry 12/12, gpu_twin 16/16, grade WGSL 1/1, highlights modes 5/5 including all active probes and compact offline validation, live 2/2, toneequal 2/2. Both original hashes were checked again after the suite and matched.
