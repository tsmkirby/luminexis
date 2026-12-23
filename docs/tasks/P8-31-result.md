# P8-31 result

GreyCard’s pipeline was inspected and compared with LUMINEXIS’s own Develop path. Adoptable scheduling lessons were applied on the CPU first, then on the GPU, without changing darktable-ported module maths and without reducing Fit during a drag. Default-size CPU Fit now beats darktable 5.6.2 CPU. Large high-DPI CPU Fit still loses. GPU Fit is faster than the P8-31 start, including 3840×2160 at 150% DPI.

Worktree `C:\Dev\LUMINEXIS-ourpipe`, branch `p821-our-pipeline`, HEAD of the measured code `729245b`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-31\target`, `--offline`, `CARGO_BUILD_JOBS=2` after the resume, and `LX_THREADS=8` for benches and suites. Rendering and benches were offscreen. The shared `dtbridge.dll` was not rebuilt. No Windows-only code or dependency was added. `docs/PARITY.md` and `docs/tasks/P8-19-result.md` were not in this worktree; governing context was `docs/tasks/P8-21-result.md`, `docs/PRIORITIES.md`, `docs/PORTING.md`, `AGENTS.md` and `docs/BRIDGE-FREE.md`.

The machine crashed (bugcheck 0x50, 2026-12-22 23:44) during this task. Work in progress was already committed. After the crash, corrupt PDBs caused `LNK1285`; 201 PDBs under the P8-31 target (1.59 GB) were deleted and the suites then compiled. A later release rebuild of the `lx-app` library crashed in `rustc` (`0xc0000005`, `0xc0000409`, `0x80000003`). Unbuilt cache edits were reverted. The measured release binary is `D:\Dev-temp\luminexis\P8-31\target\release\lx-app.exe`, 69,452,288 bytes, 2026-12-22 23:35:33. That binary was not rebuilt after the suite. A remasure of that exe on 2026-12-23 confirmed the AFTER matrix within a few milliseconds on the deciding rows.

Host rules required offscreen work, so 2560×1440 and 3840×2160 sizes used `LX_BENCH_W` / `LX_BENCH_H` / `LX_BENCH_SCALE`. No OS window was opened. CPU Fit used `--bench-fit-drag` with `LX_GPU=off`. GPU Fit used `--bench-fit-drag-gpu` (resident present, `readback=0`). `--bench-strips` checked tone-plot size after a 2× scale change; it did not time a tone-strip pointer drag.

## What changed

**GreyCard dossier.** `docs/design/greycard-pipeline.md` records graph order, Keep checkpoints, walk resume, Fit/zoom/Loupe, rayon row partitioning, Arc sharing, GPU residency, input coalescing and idle background work, with GreyCard file:line evidence.

**CPU later-stage resume.** A later edit resumes from the last matching CPU checkpoint and shares the cached frame through `Arc` instead of cloning camera RGB and replaying exposure (`stock.rs:283-302`, `414-418`; `cache.rs:13-18`, `80-91`). Channel mixer and Lab conversion write into caller-owned buffers (`color.rs:143-153`, `215-221`). Colour-balance RGB and RGB curve gained `process_into` wrappers that call the same per-pixel maths (`ports/lx-op-colorbalancergb/src/lib.rs:480-494`; `ports/lx-op-rgbcurve/src/lib.rs:405-413`). Display encode is row-parallel (`display.rs:48-59`). Instruments wait until the drag settles (`controller.rs:1422-1427`).

**GPU later-stage resume.** On a prefix hit with a ready suffix and pre-tail checkpoint, the graph restores the pre-tail buffer and replays from ColorEqual (`native.rs:807-831`, `1150-1177`). Grouped mask drags touch Exposure so a layer change cannot reuse a stale prefix (`native_masks/grouped.rs:144-148`).

**Already present, kept.** Queued renders coalesce to the newest revision (`worker.rs:2`, `815-821`). Fit stays canvas-sized; every drag frame is full Fit size (`worker.rs:58-59`). After load, Loupe can prefetch the full frame while Fit is idle (`worker.rs:1011`; `controller/loupe.rs:246-252`).

**Not adopted.** GreyCard’s look-in-shader (`viewport.wgsl:62-72`), Held reduced Detail drags (`held.rs:1-18`), and full-sensor Fit develop. Those would change darktable-ported output or break the owner Fit rule.

## Speed

Times are input-to-visible median and p95 from the real `lx-app` binary. Darktable 5.6.2 CPU figures are `darktable-cli --disable-opencl` `pixel pipeline processing`, median of runs 2–4, at the same Fit pixel size. GreyCard figures are `greycard develop --preview` of the full frame, not Fit. Darktable OpenCL Fit export times from P8-21 remain 122 ms D750 and 189 ms D850.

GreyCard preview median: D750 3225.9 ms, D850 6050.6 ms (`measure/before/greycard.txt`).

Darktable CPU Fit pipe (`measure/before/darktable-sizes.txt`):

| Fit size | D750 | D850 |
| --- | ---: | ---: |
| 1708×1142 / 1714×1142 (2560×1440 @ 100%) | 170.3 ms | 280.7 ms |
| 2562×1713 / 2571×1713 (2560×1440 @ 150%) | 211.3 ms | 308.3 ms |
| 2785×1862 / 2795×1861 (3840×2160 @ 100%) | 207.7 ms | 324.0 ms |
| 4178×2793 / 4193×2793 (3840×2160 @ 150%) | 326.3 ms | 422.7 ms |

P8-21 recorded darktable CPU Fit at the default darkroom size as 322 ms D750 and 547 ms D850.

### BEFORE, default Fit 1920×1080 offscreen

CPU `LX_GPU=off`, exposure p50 / p95:

| | D750 | D850 |
| --- | ---: | ---: |
| ours | 128.9 / 143.2 | 128.0 / 140.9 |
| contrast | 150.6 / 158.8 | 184.5 / 197.3 |
| saturation | 142.1 / 149.4 | 170.5 / 179.5 |
| highlights | 93.3 / 103.4 | 115.7 / 121.3 |
| sharpen | 57.3 / 62.8 | 62.3 / 68.2 |

GPU resident present, exposure p50 / p95: D750 16.7 / 31.8; D850 13.4 / 16.3. Software Headless GPU D750 exposure was 27.6 / 40.0.

CPU zoom D750 timed out at 180 s. GPU zoom D750 and D850 timed out at 180 s (`Core::from_device` recreation). CPU D850 zoom log was empty. CPU D750 Loupe log was not saved. CPU D850 first Loupe 6097.52 ms. GPU first Loupe D750 508.46 ms, D850 1011.98 ms.

CPU latency D750 p50 108.6; colour-touch p50 620.0. D850 latency p50 131.2; colour-touch p50 621.2. GPU software latency D750 p50 27.1; colour-touch p95 632.3. D850 GPU latency p50 24.3; colour-touch p95 856.3.

Export CPU D750 6006 ms, D850 12800 ms. GPU D750 6358 ms, D850 12059 ms.

### BEFORE, large CPU Fit, exposure / contrast p50

| Window | D750 | D850 | darktable D750 / D850 |
| --- | --- | --- | --- |
| 2560×1440 @ 100% | 229.2 / 310.3 | 254.3 / 336.3 | 170.3 / 280.7 |
| 2560×1440 @ 150% | 505.7 / 667.0 | 491.0 / 696.9 | 211.3 / 308.3 |
| 3840×2160 @ 100% | 620.6 / 845.2 | 593.8 / 837.3 | 207.7 / 324.0 |
| 3840×2160 @ 150% | 1366.0 / 2110.3 | 1370.7 / 1879.1 | 326.3 / 422.7 |

### BEFORE, large GPU resident present, exposure p50 / p95

| Window | D750 | D850 |
| --- | --- | --- |
| 2560×1440 @ 100% | 40.3 / 62.0 | 35.6 / 49.7 |
| 2560×1440 @ 150% | 72.8 / 98.0 | 60.8 / 80.8 |
| 3840×2160 @ 100% | 106.3 / 124.9 | 62.1 / 89.7 |
| 3840×2160 @ 150% | 238.5 / 285.7 | 225.4 / 248.1 |

### AFTER, default Fit

CPU `LX_GPU=off`:

| Control | D750 p50 / p95 | D850 p50 / p95 |
| --- | --- | --- |
| exposure | 98.0 / 102.3 | 105.7 / 106.8 |
| contrast | 119.7 / 123.5 | 125.5 / 128.6 |
| saturation | 118.3 / 120.2 | 124.6 / 138.7 |
| highlights | 80.3 / 82.1 | 86.2 / 87.6 |
| sharpen | 51.3 / 53.3 | 49.9 / 51.2 |

Remeasure of the 23:35 exe, D750 CPU default exposure 97.0 / 101.6.

GPU resident present:

| Control | D750 p50 / p95 | D850 p50 / p95 |
| --- | --- | --- |
| exposure | 19.5 / 23.3 | 15.1 / 23.0 |
| contrast | 17.3 / 23.1 | 14.9 / 22.5 |
| saturation | 20.6 / 23.3 | 16.7 / 20.8 |
| highlights | 14.5 / 22.8 | 12.8 / 16.6 |
| sharpen | 15.3 / 21.3 | 13.1 / 14.7 |

Remeasure D750 GPU default exposure 14.9 / 23.1.

Default-size CPU Fit beats darktable CPU (322 ms D750, 547 ms D850 from P8-21; 170.3 / 280.7 ms at the larger 2560×100% Fit size). Default-size GPU Fit beats darktable OpenCL Fit export.

### AFTER, large CPU Fit, exposure / contrast p50

| Window | D750 | D850 | vs darktable exposure |
| --- | --- | --- | --- |
| 2560×1440 @ 100% | 170.5 / 215.2 | 179.7 / 221.9 | D750 matches 170.3; D850 beats 280.7 |
| 2560×1440 @ 150% | 359.0 / 470.7 | 383.1 / 482.2 | both lose (211.3 / 308.3) |
| 3840×2160 @ 100% | 427.0 / 556.5 | 429.7 / 557.2 | both lose (207.7 / 324.0) |
| 3840×2160 @ 150% | 945.5 / 1224.2 | 957.9 / 1238.0 | both lose (326.3 / 422.7) |

Remeasure 3840×150% CPU exposure: D750 934.4 / 968.1; D850 951.8 / 990.2.

CPU path does **not** match or beat darktable CPU on every row. Default Fit and D850 2560×100% exposure do. Larger windows do not.

### AFTER, large GPU resident present, exposure p50 / p95

| Window | D750 | D850 |
| --- | --- | --- |
| 2560×1440 @ 100% | 32.8 / 51.1 | 26.0 / 32.5 |
| 2560×1440 @ 150% | 78.6 / 85.5 | 75.3 / 81.3 |
| 3840×2160 @ 100% | 92.4 / 100.4 | 83.4 / 96.8 |
| 3840×2160 @ 150% | 174.6 / 190.2 | 164.1 / 177.8 |

Remeasure 3840×150% GPU exposure: D750 175.3 / 193.0; D850 155.4 / 170.0. 3840×150% still misses p95 ≤ 150 ms. Other large GPU rows meet that gate.

### AFTER, zoom, Loupe, latency, strips, Export

| | D750 CPU | D850 CPU | D750 GPU | D850 GPU |
| --- | --- | --- | --- | --- |
| first 100% | 422.98 ms | 824.49 ms | 667.57 ms | 1190.94 ms |
| zoomed exposure | 745.86 ms | 1049.75 ms | 140.87 ms | 223.14 ms |
| first Loupe | 1688.14 ms | 3698.44 ms | 354.28 ms | 659.68 ms |
| cached Loupe reopen | 4.39 ms | 4.83 ms | 4.92 ms | 4.16 ms |
| latency p50 | 93.6 ms | 105.6 ms | 27.3 ms | 25.2 ms |
| colour-touch p50 / p95 | 540.9 / 563.7 | 531.8 / 535.1 | 20.0 / 497.7 | 20.0 / 809.5 |
| Export | 6034 ms | 12681 ms | 6036 ms | 11726 ms |

`--bench-strips` still reports Fit 1169×782 / 1174×782 and 2× plots 1362×72, 1362×60.

Logs: `D:\Dev-temp\luminexis\P8-31\measure\before\`, `measure\after7\`, remasure `measure\after8\`.

## Per stage, BEFORE vs AFTER

D750 CPU Fit 4178×2793, `LX_PIPE_STAGE_MS`, `LX_THREADS=8`.

| Stage | BEFORE | AFTER | Notes |
| --- | --- | --- | --- |
| exposure drag, first interactive `render_ms` | 1180.1 ms | 760.8 ms | later-stage resume skips camera and colour-in replay |
| channelmixerrgb on exposure drag | ~165–187 ms | ~109–114 ms | still runs; mixer is after exposure |
| sigmoid | ~93–101 ms | ~92–96 ms | maths unchanged |
| colorout | ~41–57 ms | ~52–59 ms | still clones when the cache holds the Arc |
| contrast drag colorbalancergb | ~531–589 ms | ~571–631 ms | maths unchanged; still the largest CPU stage |
| untimed gap, stage sum vs `render_ms` | present | ~394 ms on a quiet first sample | encode, hash, stock clone, raw-prefix clone |

Lines of code at HEAD: `stock.rs` 1146, `cache.rs` 210, `color.rs` 228, `native.rs` 1443, `controller.rs` 1450, `display.rs` 87, `worker.rs` 1253, `lx-op-colorbalancergb` 544, `lx-op-rgbcurve` 504. P8-31 commits from `b5c8d42`: 22 files, 960 insertions, 236 deletions.

Thread utilisation: one process-wide rayon pool (`ports/lx-par/src/lib.rs:1-13`, `89-109`). Benches used `LX_THREADS=8` on a 32-logical-CPU host, so the pipe used 8 of 32 logical CPUs by the measurement setting. Kernels partition by 1024-pixel bands. A separate hardware utilisation counter was not recorded. Darktable size benches did not set `OMP_NUM_THREADS`.

## Adopted lessons

1. **Resume from the last matching later-stage checkpoint.** GreyCard `walk.rs:1072-1108`, `stages.rs:1035-1057`. Ours: CPU `stock.rs:283-302`, `414-418`; GPU `native.rs:816-831`, `827-830`.
2. **Do not clone a cached frame on every hit.** GreyCard `walk.rs:144-168` (`Working(Arc<WorkingImage>)`). Ours: `cache.rs:13-18`; `stock.rs:418` `Arc::clone`. Camera RGB was already `Arc`. Raw prefix pixels are still `Vec<f32>` (`raw_prefix.rs:64`) and `cached_raw` still clones (`cache.rs:54-60`).
3. **Keep GPU pictures resident and present them.** GreyCard `lib.rs:476-483`, `walk.rs:167-168`. Ours: `--bench-fit-drag-gpu` reports `readback=0` `gpu=true`.
4. **Hold background work until idle.** GreyCard `reduced.rs:93-96`. Ours: instruments wait until settled (`controller.rs:1422-1427`).
5. **Persistent pool and row partitioning.** GreyCard `rcd.rs:92-102`. Ours: `lx-par` `par_bands_mut`; colour-balance `lib.rs:459-465`; display `display.rs:50`.
6. **Prefetch the full frame while Fit is idle.** GreyCard `prefetch.rs:1-18`. Ours: `worker.rs:1011`, `controller/loupe.rs:246-252`. First zoom still waits on a full-resolution graph.
7. **Coalesce queued input to the newest render.** GreyCard `worker/mod.rs:963-964`. Ours: `worker.rs:2`, `815-821`. An in-flight render still runs to completion.

Beyond GreyCard: `process_into` so suffix stages reuse buffers; parallel display encode; GPU pre-tail restore so ColorBalanceRgb / RgbCurve ping-pong does not replay from colour-in; grouped mask Exposure touch.

## Ranked efficiency drops still open

1. **CPU large-window Fit vs darktable.** Contrast at 4178×2793 spends ~590–630 ms in colour-balance RGB at 8 threads, plus ~390 ms outside the stage timers. Darktable CPU pipe at that size is 326.3 ms.
2. **GPU 3840×2160 @ 150% Fit** ~165–190 ms p50, p95 above 150 ms.
3. **Colour-touch p95** 498 ms D750 GPU, 810 ms D850 GPU; CPU ~530–560 ms.
4. **Software Headless readback** on `--bench-latency` (`rgba8_readback_bytes` ~14.6 MB). Resident present does not read back.
5. **First zoom and first Loupe** still wait on a full-resolution frame. CPU D750 first 100% 423 ms, Loupe 1688 ms; D850 824 ms and 3698 ms.
6. **Export** still ~6.0 s D750 and ~11.7–12.7 s D850.

## Ranked unimplemented ideas

1. Store `RawPrefix.pixels` as `Arc<Vec<f32>>` and return `Arc` from `cached_raw`, so a camera-cache hit does not clone the mosaic (`cache.rs:54-60`, `raw_prefix.rs:64`). A patch was written, then reverted because `rustc` crashed before a binary existed.
2. Avoid `Arc::try_unwrap` clones at colour-out and `store_stock` (`stock.rs:857`, `877`) and the `cached_stock` clone (`cache.rs:41-51`).
3. Borrow history in `ungraded` instead of `into_owned` (`worker/native.rs:56-59`). A borrow-only change failed E0502 and was reverted.
4. Give way an in-flight render when a newer revision arrives (GreyCard `supersede.rs:1-12`). Ours coalesces the queue only.
5. Time and shrink the ~390 ms gap after CPU stages: encode, FNV hash, stock clone, raw-prefix clone.
6. Colour-balance RGB remains ~0.6 s at 4178×2793. Module maths stay unchanged; a faster schedule would need a parity-preserving kernel layout, not a look change.
7. Banded GPU upload/readback like GreyCard `transfer.rs:1-12` on paths that still read back.
8. SIMD-friendly layouts. GreyCard itself has no `std::simd`; this would be beyond GreyCard and needs a parity budget.
9. Drop software Headless readback once `PhotoFrame` can present a resident texture.
10. Make first zoom use a prefetched full frame without waiting on a cold graph. Prefetch exists; the zoom bench still times the first full-resolution wait.

## Parity

Darktable-ported module maths were not changed. `process_into` calls the same `render_pixels` path. Suites below include the existing frame oracles, GPU twins and Export references. P8-21 recorded GPU vs CPU Fit max abs `1.58e-6` (contrast) and `1.55e-6` (exposure), both inside max abs ≤ 1e-5. No new full-frame dump was kept.

## Verification

```
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-31\target'
$env:CARGO_BUILD_JOBS='2'
$env:LX_THREADS='8'
$env:P534_ORACLE_DIR='D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_TEST_RENDER_ENGINE='native-vulkan'
# LX_BENCH_* and LX_PIPE_STAGE_MS cleared

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1
# 127 passed, 0 failed, 22 ignored  (suites/lx-pipe.log)

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
# 133 passed, 18 ignored. Nested robustness child `panic_writes_a_local_crash_report` prints FAILED because the test panics on purpose; the parent robustness target is 6 passed. Suite exit 0. (suites/lx-app-rerun.log)

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-library --tests --lib --no-fail-fast -- --test-threads=1
# 35 passed, 0 failed  (suites/lx-library-rerun.log)

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-semantic --tests --lib --no-fail-fast -- --test-threads=1
# 38 passed, 0 failed  (suites/lx-semantic.log)
```

lx-pipe and lx-semantic logs are the clean runs from 2026-12-23 after `LX_BENCH_*` was cleared. lx-app and lx-library were rerun on this resume after PDB deletion.

Original SHA-256 values matched after the remasure:

| File | SHA-256 |
| --- | --- |
| D750 NEF | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| D850 NEF | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |

## Remaining items

- **CPU Fit does not beat darktable 5.6.2 CPU on every row.** Default Fit does. D750 2560×100% exposure matches 170.3 ms. Larger windows lose, worst D750 3840×150% exposure 945.5 ms vs 326.3 ms. Blocker: colour-balance RGB ~590–630 ms at 8 threads with maths frozen, plus ~390 ms untimed post-stage work. A raw-prefix Arc share was blocked by `rustc` crashes (`0xc0000005` / `0xc0000409` / `0x80000003`) on this PC.
- **GPU 3840×2160 @ 150% Fit p95 exceeds 150 ms.** D750 remasure exposure p95 193.0 ms. Blocker: later GPU stages and present at ~4178×2793.
- **Colour-touch p95 remains hundreds of milliseconds.** Blocker: one slow sample still appears on the GPU latency bench; not isolated further in this run.
- **Software Headless still readbacks.** Blocker: `PhotoFrame` on that path still needs a CPU buffer.
- **First zoom, first Loupe and CPU zoomed edits are not yet fast.** Blocker: those paths wait for a full-resolution frame.
- **Export is still seconds.** Blocker: full-resolution graph plus JPEG encode; this task did not change Export maths.
- **Tone-strip pointer drag was not timed.** `--bench-strips` only checked plot size.
- **Real OS windows were not opened.** Host rule requires offscreen work.
- **Release `lx-app.exe` was not rebuilt after the suite.** Blocker: `rustc` access violation / stack overrun while compiling the `lx-app` library. Suites themselves compiled and passed on HEAD.
- **BEFORE CPU D750 Loupe and BEFORE CPU D850 zoom logs are missing or empty.** AFTER numbers are recorded.

## Disk

`D:\Dev-temp\luminexis\P8-31\target` is **6.20 GiB** (6,653,868,265 bytes) after deleting `debug`, `test-tmp`, `presence-cpu-ref` and `tmp`. Export JPEG dumps, copied corpus NEFs, darktable scratch and empty oracle/gc folders were deleted. Measure logs, suite logs and hashes remain. The P8-31 folder total is 6.20 GiB.

## Proposed STATUS row

| P8-31 | Learn from GreyCard, fix our pipeline | Partial | Later Fit edits resume from a shared CPU/GPU checkpoint. Default CPU Fit exposure is 98 ms D750 and 106 ms D850, faster than darktable 5.6.2 CPU. GPU default Fit present is 15–20 ms. CPU large high-DPI Fit still loses to darktable (D750 3840×150% exposure 946 ms vs 326 ms). GPU 3840×150% p95 is still above 150 ms. Suites: lx-pipe 127, lx-app 133, lx-library 35, lx-semantic 38. [P8-31](tasks/P8-31-result.md) |

## Proposed README text

Develop now resumes a Fit edit from the last matching pipeline checkpoint and shares that picture instead of rebuilding from the RAW. A default-size CPU Fit drag is faster than darktable 5.6.2 CPU, and a GPU Fit drag stays well under a tenth of a second. Very large high-DPI windows on the CPU path are still slower than darktable. The first zoom and first Loupe still wait for a full-resolution frame; after that, pan and wheel stay immediate.
