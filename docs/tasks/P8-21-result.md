# P8-21 result

Build D keeps LUMINEXIS’s own pipeline (`lx-pipe` native graph and `raw_prefix`, plus the `lx-app` worker, hybrid and `native_gpu` routing) and makes later-stage edits reuse upstream work the way darktable’s pixelpipe cache does. Darktable’s pixelpipe was not ported.

Worktree `C:\Dev\LUMINEXIS-ourpipe`, branch `p821-our-pipeline`, from `2787822`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-21\target`, `--offline`, `CARGO_BUILD_JOBS=4` and `LX_THREADS=8`. Rendering and benches were offscreen. The shared `dtbridge.dll` was not rebuilt. No Windows-only code or dependency was added.

Host rules required offscreen work, so the 2560×1440 and 3840×2160 sizes were measured with `LX_BENCH_W` / `LX_BENCH_H` / `LX_BENCH_SCALE` on the Headless and GpuHeadless paths. No OS window was opened. Fit-drag samples used the live control path (`control_live` / sharpening live), which is the same input-to-visible boundary as `--bench-latency`. Colour-touch used real offscreen pointer events. `--bench-strips` checked tone-plot size after a 2× scale change; it did not time a tone-strip pointer drag.

## What changed

**Per-stage cache.** `raw_prefix/hash.rs` builds darktable-style piece and cache hashes (operation, instance, params, blend, plus Fit/ROI). CPU `StockCache` stores colour-in and later enabled stages and resumes from the last matching checkpoint. The GPU graph keeps camera RGB and a pre-colour-in prefix, keyed by those hashes, and skips mosaic reinstall when the camera hash matches. A contrast or exposure edit no longer rebuilds camera RGB.

**Resident Fit.** On a shared GPU device the canvas presents the resident display texture (`ensure_native_display`). Lab Fit frames are converted to linear RGB before colour-out. Software Headless still readbacks linear Rec.2020 for `PhotoFrame`. CPU fallback remains (`LX_PIPELINE=native-cpu` or `LX_GPU=off`). Pointer moves already coalesce to the newest revision in the worker.

**Fit, Zoom, Loupe.** Fit renders at the canvas pixel size. Zoom and Loupe can render the visible region from full-resolution pixels when a full frame is not ready, then keep the full frame so pan, wheel, before/after and split stay cheap. Navigator and sampling stay on the full photo size.

## Speed

Times are input-to-pixels-on-screen median and p95 from the real `lx-app` binary, default Native GPU engine unless noted. Darktable 5.6.2 numbers are `darktable-cli` `pixel pipeline processing` from `-d perf`, median of runs 2–6 after warmup. OpenCL used the available OpenCL device; CPU used `--disable-opencl`. Those darktable figures are export-pipe times, not darkroom pointer-to-screen times.

### darktable 5.6.2

| Path | D750 Fit | D750 full | D850 Fit |
| --- | ---: | ---: | ---: |
| OpenCL | 122 ms | 365 ms | 189 ms |
| CPU | 322 ms | 1077 ms | 547 ms |

### Fit drags, default 1920×1080 offscreen window

Before, GPU D750 Fit 1169×782 (`measure/before/d750-gpu-fit-drag.txt`): exposure p50 79.3 / p95 141.1; contrast 78.7 / 85.0; saturation 78.1 / 81.9; highlights 76.3 / 81.0; sharpen 77.4 / 80.3.

Before, GPU D850 Fit 1174×782 (transcript of the same `--bench-fit-drag` run): exposure 94.0 / 99.4; contrast 102.3 / 107.5; saturation 101.6 / 105.3; highlights 99.4 / 103.8; sharpen 95.1 / 100.1.

Before, CPU D750 Fit: exposure 147.0 / 154.3; contrast 206.8 / 213.3; saturation 207.7 / 216.1; highlights 153.7 / 164.0; sharpen 89.1 / 94.7. A before CPU D850 Fit log was not saved.

After, software Headless GPU (linear readback still present):

| Control | D750 p50 / p95 | D850 p50 / p95 |
| --- | --- | --- |
| exposure | 29.2 / 32.0 | 23.3 / 25.0 |
| contrast | 29.5 / 32.3 | 26.9 / 31.5 |
| saturation | 29.8 / 33.6 | 25.9 / 28.4 |
| highlights | 31.5 / 38.7 | 25.3 / 30.0 |
| sharpen | 27.0 / 35.7 | 27.0 / 32.3 |

After, resident GpuHeadless present (`readback=0`):

| Control | D750 p50 / p95 | D850 p50 / p95 |
| --- | --- | --- |
| exposure | 17.4 / 23.8 | 19.9 / 22.1 |
| contrast | 17.6 / 21.2 | 18.4 / 21.4 |
| saturation | 19.0 / 23.1 | 19.6 / 26.9 |
| highlights | 19.7 / 23.5 | 16.0 / 18.1 |
| sharpen | 16.1 / 19.1 | 14.7 / 18.2 |

After, CPU fallback D750: exposure 119.1 / 128.9; contrast 158.9 / 196.6; saturation 163.9 / 204.6; highlights 116.3 / 129.3; sharpen 63.4 / 79.6. D850 CPU: exposure 158.2 / 194.3; contrast 171.6 / 206.1; saturation 168.3 / 196.8; highlights 113.3 / 119.9; sharpen 55.2 / 58.3. CPU is faster than darktable CPU Fit (322 ms D750, 547 ms D850). Contrast and saturation p95 still exceed 150 ms.

Default-size GPU Fit drags meet p95 ≤ 150 ms. They also beat darktable OpenCL Fit export times.

### Large windows, resident present

| Window | D750 exposure p50 / p95 | D850 exposure p50 / p95 | p95 ≤ 150 |
| --- | --- | --- | --- |
| 2560×1440 @ 100% | 42.6 / 54.1 | 25.7 / 32.3 | yes |
| 2560×1440 @ 150% | 66.5 / 76.5 | 73.3 / 90.0 | D850 saturation p95 166.5 misses |
| 3840×2160 @ 100% | 90.9 / 110.4 | 88.5 / 125.6 | yes |
| 3840×2160 @ 150% | 214.5 / 229.1 | 177.5 / 220.1 | no; D750 highlights p95 272.8, D850 contrast p95 344.0 |

Software Headless D750 at 2560×1440 @ 100% stayed under 150 ms (exposure p95 54.1). At 3840×2160 @ 150% it did not (exposure p95 472.0) because that path readbacks the Fit frame.

`--bench-latency` D750 GPU software path: live drag p50 28.9 / p95 35.3. Colour-touch p50 32.0 / p95 626.1 (one slow sample of eight).

### Zoom and Loupe

| | Before | After |
| --- | --- | --- |
| D750 first 100% | 683.33 ms (full 6032×4032) | 1231.08 ms (full 6032×4032) |
| D850 first 100% | 1229.57 ms (full 8288×5520) | 2154.14 ms (full 8288×5520) |
| D750 zoomed exposure | not separately timed | 627.50 ms |
| D850 zoomed exposure | not separately timed | 1117.25 ms |
| D750 wheel / pan p95 after cache | 3.7 / 3.5 ms | 3.9 / 3.7 ms |
| D750 first Z | 4.80 ms (prefetch already ready) | 480.54 ms |
| D850 first Z | 6.49 ms (prefetch already ready) | 866.99 ms |
| D750 cached Loupe reopen | 2.51 ms | 3.32 ms |
| D850 cached Loupe reopen | 2.37 ms | 1.31 ms |

After the full frame is cached, wheel and pan stay a few milliseconds. First zoom, first Loupe and a zoomed exposure still wait on a full-resolution graph run. The after first-Z times are slower than before because the bench now waits for a full-resolution frame.

## Parity

`gpu_stage_cache` D750 Fit, cached GPU vs CPU:

- contrast: max abs `1.58e-6`, ΔE `0.0034`
- exposure: max abs `1.55e-6`, ΔE `0.0033`

Both are inside the perceptual gate (max abs ≤ 1e-5 or ΔE2000 < 0.5). Existing frame oracles and Export references ran in the suites below.

## Verification

```
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-21\target'
$env:CARGO_BUILD_JOBS='4'
$env:LX_THREADS='8'
$env:P534_ORACLE_DIR='D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES='D:\Dev-temp\luminexis\P8-21\p704'
$env:LX_TEST_RENDER_ENGINE='native-vulkan'

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1
# 127 passed, 0 failed, 22 ignored

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
# 133 passed, 18 ignored. robustness `panic_writes_a_local_crash_report` prints a deliberate child panic; the parent target continues and the suite log ends with zoom ok.

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-library --tests --lib --no-fail-fast -- --test-threads=1
# 35 passed, 0 failed

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-semantic --tests --lib --no-fail-fast -- --test-threads=1
# 38 passed, 0 failed

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_stage_cache -- --nocapture --test-threads=1
# 1 passed; printed the max_abs / ΔE numbers above
```

Logs: `D:\Dev-temp\luminexis\P8-21\suites\`. After benches: `D:\Dev-temp\luminexis\P8-21\measure\after-final\`.

Original SHA-256 values matched before, during and after every run that read the corpus:

| File | SHA-256 |
| --- | --- |
| D750 NEF | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| D850 NEF | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |

## Remaining items

- **3840×2160 at 150% DPI Fit drags miss p95 ≤ 150 ms.** Resident present D750 exposure p95 229.1 ms; D850 contrast p95 344.0 ms. Blocker: Fit at about 4178×2793 still spends too long in later GPU stages and present.
- **2560×1440 at 150% D850 saturation p95 166.5 ms.** Same large-Fit cost, one control over the gate.
- **First zoom, first Loupe and zoomed edits are not yet fast.** D750 first 100% 1231 ms, zoomed exposure 628 ms; D850 2154 ms and 1117 ms. Blocker: `zoom_ready` waits for a full-resolution frame so pan and navigator stay correct.
- **CPU contrast and saturation p95 exceed 150 ms.** They still beat darktable CPU Fit. Blocker: later CPU stages after the colour-in checkpoint.
- **Software Headless still readbacks linear Rec.2020.** Resident present reports `readback=0`. Blocker: `PhotoFrame` on the software path still needs a CPU buffer.
- **Colour-touch p95 626 ms.** One slow sample in `--bench-latency`. Blocker: not isolated in this run.
- **Tone-strip pointer drag was not timed.** `--bench-strips` only checked plot size. Blocker: no dedicated tone-strip latency bench in this run.
- **Real OS windows were not opened.** Blocker: host rule requires offscreen work.
- **Before CPU D850 Fit was not saved.** After CPU D850 is recorded above.

## Disk

`D:\Dev-temp\luminexis\P8-21\target` is **12.58 GiB** (15,370 files) after deleting `test-tmp` and `presence-cpu-ref`. Darktable TIFF dumps (318 MiB), OpenCL kernel caches, copied corpus NEFs in the darktable scratch folder, and `tmp` were deleted. Suite logs, bench logs and hashes remain. The P8-21 folder total is 13.21 GiB, mostly the cargo target plus the 640 MiB `p704` fixture set.

## Proposed STATUS row

| P8-21 | Our pipeline, pixelpipe-style cache | Partial | Native Fit drags reuse upstream GPU and CPU work. Default-size GPU Fit p95 is 19–39 ms and beats darktable 5.6.2 OpenCL Fit export (122 ms D750, 189 ms D850). Resident present is 18–27 ms p95 at 1920×1080. CPU Fit is faster than darktable CPU. 3840×2160 at 150% DPI, first zoom and zoomed edits still miss the 150 ms / fast-zoom targets. Suites: lx-pipe 127, lx-app 133, lx-library 35, lx-semantic 38. [P8-21](tasks/P8-21-result.md) |

## Proposed README text

Develop now keeps earlier pipeline results when you move a later control, so Fit slider drags redraw from the changed stage instead of from the RAW. On the GPU, a default-size Fit drag stays well under a tenth of a second. Zoom and Loupe still build a full-resolution frame the first time; after that, pan and wheel stay immediate. Very large high-DPI windows, the first zoom, and a zoomed edit are still slower than the interactive target.
