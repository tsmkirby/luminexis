# P8-53 CPU detail and continuous exposure

Source-only handoff to Sol. Zero builds, tests, profiles, measurements or photo reads. Three new tests written. All gains are expectations. No candidate has yet passed the keep-or-drop gate. No generated outputs or scratch builds created. The existing target directory size was not measured under the owner's restriction.

## Timing gate

The first two columns are supplied medians in ms on the i9-13900K with 32 threads, except for the last row.

| Work | darktable 5.6.2 | Initial LUMINEXIS | After |
|---|---:|---:|---|
| X-T5 Loupe | 15 | 23 | pending |
| X-T5 first 100% | 46 | 48 | pending |
| X-T5 pan | 45 | 47 | pending |
| X-T5 whole sensor, one pass | 138 | 151 | pending |
| D750 continuous exposure, 5760×3240, paints/s | — | 4.4 | pending |

## Findings and independently removable pieces

Reference files were read under C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/iop. This checkout's lib.rs sets TS to 122. The one-pass step is 98 and the three-pass step is 88. The brief's 96/72 grid does not apply here.

1. **Derivative rows.** In ports/lx-op-demosaic-xtrans/src/markesteijn.rs, lanes and derivatives replace the full YPbPr tile and its second traversal in render_tiles. See demosaicing/xtrans.c lines 395–439. Three planar rows hold the horizontal, vertical and both diagonal neighbourhoods. The main derivative loop has contiguous inputs and no pair-tail branch. Expect less scratch traffic and better opportunities for vectorization. Compiler output and the fraction of the 13 ms gap attributable to this loop are unknown. No target features added.
2. **Trailing tiles.** In render_tiles, set skip to zero to isolate this change. The linear border replaces RGB for every trailing tile with at most 12 output columns or rows. Tile averaging never touches alpha. Restrict only output origins and leave mrow, mcol, CFA phase, halo and linear_border unchanged. This applies to one pass only.
3. **Parallel work.** In render_tiles, restore tiles to 16 to isolate scheduling. For one pass, aim for two jobs per worker on small windows, capped at the original 16 tiles per job. The full 7872×5196 fixture keeps that cap. Piece 2 removes its final two-row strip, leaving 81×53 tile origins. In raw_prefix/bayer.rs the X-Trans window is aligned to three steps at the start and rounded up plus a border at the end. For the p844_develop Loupe at (512,512), 384 square, the 32-pixel context requests [480,928) on each axis. If passed unchanged to alignment this becomes [294,992), or 698 square. Previously 8×8 tiles in **8 jobs**, including 15 tiles covered by the border. Now 7×7 in **49 jobs** at 32 threads. Expect better occupancy. The 100% and pan cases also have short tile rows. Actual negotiated extents and time shares need the trace. Padding and linear interpolation remain possible contributors. No change to highlights, padding or the Bayer sensor cache.
4. **Scratch reuse.** In render_tiles, remove the pool pop/push and allocate the tuple directly to isolate reuse. lx_par groups jobs into callbacks. Previously each callback allocated its own vectors. A render-local free list now lends one set per concurrent callback, like the per-thread workspace in xtrans.c lines 64–126. No lock spans pixel work. Each tile resets RGB and green bounds and overwrites the derivative and score regions it reads. Expect fewer allocations on repeated batches. Check lock cost and peak memory. The optional LX_PIPE_STAGE_MS line separates tile work including scheduling and cleanup from border wall time.
5. **Fit strip setup.** ports/lx-op-sigmoid/src/lib.rs process, process_prepared and strip_processor, plus luminexis/crates/lx-pipe/src/raw_prefix/stock/strips.rs render_default and render_balance. Sigmoid.c line 725 prepares primaries outside the pixel loop. Previously each 1,024-pixel strip rebuilt three matrices in per-channel mode. At 4178×2793 this is 11,396 setups per frame instead of one. Expect a saving only on the per-channel path. The ratio path already skipped matrices. The same scalar and wide kernels and cache checkpoints remain. No Mixer edits. The dominant stage and remaining constraint on paint rate require wall and worker timings.
6. **Measurement support.** luminexis/crates/lx-app/src/headless.rs continuous_exposure and run_fit_drag_bench add an opt-in ten-second offscreen sweep. The normal bench waits after each edit. The sweep schedules 1,250 inputs, catches up delayed ticks after painting, counts completed live repaints within ten seconds and commits the last value. Repeat with this same harness on the baseline because event coalescing and paint boundaries can differ from P8-32 R4. The X-Trans example bench main and tests oracle::check_digests and oracle_pixels::load accept LX_XTRANS_FIXTURE_ROOT for read-only reuse of the existing oracle and mosaic. Default paths, digests, counts and tolerances are unchanged.

### Memory and correctness

One-pass vector payload per active scratch set falls from 92×14,884 bytes to 80×14,884 bytes plus 4,392 stack bytes for the ring. At 32 concurrent sets this is about 36.5 MiB instead of 41.8 MiB. On the example Loupe, increasing concurrency from eight to 32 could add about 26 MiB at peak. Extra job descriptors hold one mutable slice per job row, 16 bytes per slice on 64-bit. No persistent pool. The prepared sigmoid matrices occupy 192 bytes per walk. No new dependency, platform API or bridge call.

Two manual source reviews covered slice lifetimes, the three-row wrap, offsets ±1 and ±TS±1, odd widths, partial jobs and the final strip. Bit identity remains unverified. planar_rows_match_scalar_gcc_orders checks both pads and all four directions against scalar expressions, including the GCC two-lane epilogue. trailing_border_tiles_match_complete_grid compares all four lanes including seeded alpha on four boundary sizes. prepared_strips_match_whole_frame covers both modes over 2,051 pixels. Existing oracle and thread tests remain required.

## To run later

Run from the worktree root after the owner enables builds. Use one foreground workload at a time with a 590-second watchdog per invocation. Retry the specified random compiler exceptions. Stop on an unredirectable access denial. Use the same target for all variants. No GCC or bridge build is needed. Use a fresh shell with stage tracing initially off.

```powershell
$env:LX_THREADS = '32'
$env:OMP_NUM_THREADS = '32'
$env:RAYON_NUM_THREADS = '32'
$env:CARGO_BUILD_JOBS = '32'
$env:LX_TEST_RENDER_ENGINE = 'native'
$env:LX_TEST_FORBID_DTBRIDGE = '1'
$env:LX_XTRANS_FIXTURE_ROOT = 'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-xtrans\target'
$target = 'D:\Dev-temp\luminexis\P8-53\target'
$env:CARGO_TARGET_DIR = $target
$work = "$target\comparison"
New-Item -ItemType Directory -Force -Path $work
$corpus = 'C:\Dev\LUMINEXIS_data\corpus'
$xt = "$corpus\fujifilm\Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF"
$d750 = "$corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF"
$d850 = "$corpus\nikon\Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF"
function Invoke-PhotoCheck([string]$Photo, [scriptblock]$Workload) {
    $before = (Get-FileHash -LiteralPath $Photo -Algorithm SHA256).Hash
    try {
        & $Workload
        if ($LASTEXITCODE -ne 0) { throw "Exit $LASTEXITCODE" }
    } finally {
        if ((Get-FileHash -LiteralPath $Photo -Algorithm SHA256).Hash -ne $before) { throw "Changed $Photo" }
    }
}
cargo test --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-op-sigmoid/Cargo.toml
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example p844_develop
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --bin lx-app
Invoke-PhotoCheck "$env:LX_XTRANS_FIXTURE_ROOT\bench\xt5.f32" {
    cargo run --offline --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml --example bench -- 1
}
$pipe = "$target\release\examples\p844_develop.exe"
$app = "$target\release\lx-app.exe"
function Invoke-MatchedCase([string]$Raw, [string]$Metric, [int]$Repeats) {
    Invoke-PhotoCheck $Raw { & $pipe plan $Raw $work cpu $Metric 1169 782 }
    foreach ($iteration in 1..$Repeats) {
        Invoke-PhotoCheck $Raw { & $pipe sample $Raw $work cpu $Metric 1169 782 }
        Get-FileHash -Path "$work\lx-*.f32" -Algorithm SHA256
        Remove-Item -Path "$work\lx-*.f32"
    }
}
$env:LX_PIPE_STAGE_MS = '1'
Invoke-MatchedCase $xt loupe 1
Invoke-MatchedCase $xt zoom 1
Invoke-MatchedCase $xt pan 1
$env:LX_BENCH_W = '3840'
$env:LX_BENCH_H = '2160'
$env:LX_BENCH_SCALE = '1.5'
$env:LX_BENCH_CONTINUOUS = '1'
$env:LX_FIT_TIMELINE = '1'
Invoke-PhotoCheck $d750 { & $app --bench-fit-drag $d750 }
Remove-Item Env:LX_PIPE_STAGE_MS, Env:LX_FIT_TIMELINE
foreach ($raw in $xt,$d750,$d850) {
    foreach ($metric in 'fit','zoom','pan','loupe','exposure') {
        Invoke-MatchedCase $raw $metric 5
    }
}
foreach ($raw in $d750,$d850) {
    foreach ($repeat in 1..5) { Invoke-PhotoCheck $raw { & $app --bench-fit-drag $raw } }
}
Remove-Item Env:LX_BENCH_CONTINUOUS
$env:LX_BENCH_W = '1920'
$env:LX_BENCH_H = '1080'
$env:LX_BENCH_SCALE = '1'
foreach ($raw in $xt,$d750,$d850) {
    foreach ($flag in '--bench-zoom','--bench-loupe','--bench-fit-drag') {
        Invoke-PhotoCheck $raw { & $app $flag $raw }
    }
}
Get-ChildItem -LiteralPath $target -File -Recurse | Measure-Object -Property Length -Sum
```

Record test counts, zero differing bits against the pinned fixtures and baseline hashes, and the existing one/eight-worker invariance check. Report perceptual-only differences under the owner rule without further investigation. For matched work use P844_TIME in ns divided by 1e6, step 0 for Fit, 1 for zoom and Loupe, 2 for pan and steps 1–3 for exposure. Check P844_CONTEXT for the requested region and the Markesteijn line for actual input dimensions, jobs, buffers and border time. Keep app presentation results separate from matched pipe results. The whole-sensor example prints five samples and their median.

Compare fit-strip worker_ms by stage separately from wall time, including presentation and release latency. Record paints/s, p50, maximum gap and release_ms with tracing off. Compare the same harness on main with measurement support only and each candidate separately. Drop any candidate without a repeatable gain or with a regression on a guard row. None classified yet. The outstanding blockers are the build and workload embargo for correctness, memory and all timing decisions, and the absence of a measured stage breakdown for ranking causes.

## Proposed STATUS row

| P8-53 | CPU X-Trans detail and Fit exposure | Verification pending | Rolling derivative rows, window scheduling, reusable scratch and per-frame sigmoid setup. CPU timing and parity gates remain open. |

## Proposed README text

The offscreen CPU Fit benchmark supports a ten-second continuous Exposure sweep with `LX_BENCH_CONTINUOUS=1` and `--bench-fit-drag`. It reports visible updates per second, gaps between paints and release latency.

## Integrator's note

Read through, not compiled. `run_points` (exports) now uses `strip_processor` too. Piece 5 saves little: about 11,000 small matrix setups shared by 32 threads, against roughly 227 ms per paint. The slow drags at 5760×3240 must therefore be profiled before that gap can be called addressed.
When this meets P8-33, `render_balance` must keep `chroma.apply(rgb)` between `process` and `map_tone`.
