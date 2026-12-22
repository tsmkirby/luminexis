# P7-09 result: Fit slider-drag cache

## Done

Native Fit capture sharpening is on by default, so every Native Fit frame takes the sharpened route. That route previously rebuilt the CPU stock prefix from RAW on every later-stage edit, because `ungraded()` called the uncached `render_stock`. The RAW, demosaic and stock checkpoints are now keyed only on the modules that affect each level, following darktable pixelpipe cache semantics: a change to module N invalidates N and the stages after it.

- RAW checkpoint: `rawprepare` and `temperature`.
- Camera RGB checkpoint: those modules plus `highlights`, `demosaic`, `lens`, `crop`, `flip`, `rotatepixels`, and the Fit size.
- Stock checkpoint: the full history and Fit size.

`Document.ungraded` and the mask stock path use `render_stock_cached`. Export, uncached `render_stock`, and colour-out observers stay on the uncached pipe. Cached D750 Fit output is bit-identical to the uncached pipe.

The mapped GPU upload stays resident when the mapped checkpoint is unchanged. Capture-sharpening amount is downstream of that checkpoint, so a sharpening drag keeps the upload. Exposure, contrast, saturation and the Highlights tone-equalizer band change the ungraded Rec.2020 source, so those drags re-upload once per frame and reuse RAW and demosaic.

`--bench-fit-drag` measures 20 input-to-visible samples for exposure, contrast, saturation, Highlights and sharpening amount. `fit_drag_cache` counts RAW, demosaic, prefix renders and uploads across a 30-step exposure drag.

Part 2 settled `presence_global_local_and_export`. On Native, default capture sharpening sends global Presence through `hybrid.native_sharpened_fit`, and `finish_gpu_frame` reports `gpu=true`. Presence itself stays on the CPU stock path: `ungraded` applies Atrous, Local Laplacian and Haze Removal, then the GPU or CPU sharpening suffix runs. Drawn native masks stay on the CPU compositor (`gpu=false`). Bridge Presence uses the Native CPU document path, which is why the same test passed on main with the default Bridge harness.

The GPU-route linear frames are correct. For Texture, Clarity and Dehaze at −100 and +100, and for each control at 60 inside the drawn mask, Native GPU `last_float` matched forced-CPU Native bit-exactly. CPU sharpening of the dumped Presence stocks also matched those live frames bit-exactly, and the Vulkan sharpening twin reported `max_abs=0` on every stock. Each global Presence change re-uploaded the mapped source, and every Presence frame differed from the neutral Fit frame, so the cache did not skip or double-apply Presence. Display hashes still differ between GPU and CPU presentation of the same linear image; that difference is the display encode, not Presence.

The P5-34 route-only `assert!(!gpu)` checks were replaced with a stronger pair: the Native path, the actual GPU or CPU route for that engine and mask state, and bit-exact equality of `last_float` with a forced-CPU Native reference of the same state. No routing or cache production change was required. No Windows-only code or dependency was added.

## Verification

Commands ran from `C:\Dev\LUMINEXIS-fitcache` with `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-09\target`, `CARGO_BUILD_JOBS=3`, `CARGO_INCREMENTAL=0`, `LX_THREADS=6` and `QT_QPA_PLATFORM=offscreen`. Cargo was offline. The D750 is `bench/work/corpus/d750.nef`. The Native app suite set `LX_TEST_RENDER_ENGINE=native`, matching the harness that failed the old Presence assertion. `presence_twin` used `P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`. Rotatepixels used captures copied into `D:\Dev-temp\luminexis\P7-09\p704`. The RAW-loader tests used the existing `dll_dump_stream` and `libraw_dll_dump_stream` executables under `ports/lx-rawspeed/target/p532`.

Main comparison: `tests/presence.rs` matched main. `src/worker/native.rs` differs by the Fit stock cache, stamp cache, LDR open and error propagation. Main was not merged.

```powershell
$env:P534_ORACLE_DIR = 'D:\Dev-temp\luminexis\P5-34\target\oracle'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test presence_twin -- --nocapture --test-threads=1
cargo test --offline --release --manifest-path ports/lx-op-atrous/Cargo.toml -- --test-threads=1
cargo test --offline --release --manifest-path ports/lx-op-hazeremoval/Cargo.toml -- --test-threads=1
$env:LX_TEST_RENDER_ENGINE = 'native'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test presence -- --test-threads=1
Remove-Item Env:LX_TEST_RENDER_ENGINE
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test presence -- --test-threads=1
$env:LX_ROTATEPIXELS_CAPTURES = 'D:\Dev-temp\luminexis\P7-09\p704'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1
$env:LX_TEST_RENDER_ENGINE = 'native'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

- Presence OpenCL twin: atrous `max abs 0`; haze `5.9604645e-8`. Atrous `shipped_cpu` passed. Haze Removal `shipped_cpu` and `history_versions` passed.
- Strengthened Presence test: Native **2 passed** in 91.76 s, including the forced-CPU child; Bridge **2 passed** in 70.82 s.
- `lx-pipe`: **117 passed**, 0 failed, 22 ignored, 25 targets. `presence_twins_against_shipped_opencl`, `stock_cache_matches_uncached_and_survives_exposure`, rotatepixels and both RAW-loader gates passed. The first part-2 pipe suite stopped when the shipped RAW-loader oracle exited `0xc0000005` on a Minolta batch (`Magick: caught exception 0xC0000005`). An isolated rerun reported **77 exact, 10 both rejected, 0 differences across 87 inputs**, and the full suite then passed.
- `lx-app` Native: **99 passed**, 0 failed, 17 ignored, 39 binaries. `presence_global_local_and_export` and `presence_on_native_raster` passed. `exposure_drag_keeps_prefix_and_uploads_at_the_minimum` remained green from part 1: 30 exposure steps left RAW and demosaic counts unchanged, and prefix renders and uploads each rose by one per step.

D750 SHA-256 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` matched before and after, including the original under `C:\Dev\LUMINEXIS_data`. All 87 corpus RAW hashes matched. The shared `dtbridge.dll` SHA-256 remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d` and was not rebuilt.

Logs: `D:\Dev-temp\luminexis\P7-09\lx-pipe-suite-part2-final.log`, `D:\Dev-temp\luminexis\P7-09\lx-app-suite-part2.log`.

## Speed

D750 Native Vulkan Fit, 1169×782, offscreen software paint. Darktable 5.6.2 at the same 1169 edge is 199 ms OpenCL / 757 ms CPU pipeline time from the P7-08 audit. The app figures are input-to-visible.

`--bench-latency` exposure drag, 20 frames:

| | p50 | p95 | uploads through rev 30 |
| --- | ---: | ---: | ---: |
| Before | 737.0 ms | 811.4 ms | 31 |
| After | 134.6 ms | 141.0 ms | 31 |

`--bench-fit-drag`, 20 frames per control:

| Control | Before p50 / p95 | After p50 / p95 | After vs 199 ms OpenCL |
| --- | ---: | ---: | --- |
| Exposure | 643.6 / 792.5 ms | 101.0 / 111.8 ms | at or better |
| Contrast | 737.3 / 942.8 ms | 167.3 / 186.7 ms | at or better |
| Saturation | 671.9 / 698.4 ms | 173.6 / 176.0 ms | at or better |
| Highlights | 630.8 / 668.9 ms | 114.8 / 132.9 ms | at or better |
| Sharpening amount | 18.2 / 20.0 ms | 26.3 / 33.3 ms | at or better |

After the cache, exposure uploads and prefix renders were 22 after 20 steps plus the opening frame. Sharpening uploads stayed at 89. Logs: `D:\Dev-temp\luminexis\P7-09\measure\`.

## Remaining

- **Colour-touch mixer drag.** `--bench-latency` colour-touch remains about 645 ms p50 after the cache. Blocker: that path is Colorequal, which was not in the required control list.
- **Darktable input-to-visible drag endpoint.** The audit still has no matched darktable input-to-visible clock. Blocker: the 199 ms figure is pipeline time only.
- **Mapped re-upload on later-stage edits.** Exposure, Presence and the other later controls still re-upload once per frame because they change the mapped Rec.2020 checkpoint. Blocker: that upload is required for a correct mapped source; RAW and demosaic are reused.
- **Presence Fit CPU prefix.** Global Presence still rebuilds the CPU Presence stock before the GPU sharpening suffix. Blocker: Atrous, Local Laplacian and Haze Removal are not on the Native Fit GPU graph.

## Disk

The redirected `D:\Dev-temp\luminexis\P7-09\target` is **6.69 GiB** after deleting suite scratch, Presence probe dumps and copied rotatepixels captures. Suite logs and measurement logs are beside that directory.

## Proposed STATUS row

| P7-09 | Fit slider-drag cache | Native Fit drag | RAW, demosaic and stock checkpoints survive later-stage edits. D750 Native Vulkan Fit at 1169×782: exposure 101.0 ms p50 / 111.8 ms p95, contrast 167.3 / 186.7, saturation 173.6 / 176.0, Highlights 114.8 / 132.9, sharpening amount 26.3 / 33.3, against darktable 199 ms OpenCL / 757 ms CPU at the same edge. Cached stock output is bit-identical to the uncached pipe. A 30-step exposure drag keeps RAW and demosaic counts fixed and adds one prefix render and one upload per step. Native Presence Fit frames match the forced-CPU linear reference bit-exactly; global Presence uses the GPU capture-sharpening suffix, and drawn Presence masks stay on the CPU compositor. [P7-09](tasks/P7-09-result.md) |

## Proposed README text

Develop Fit slider drags reuse the RAW and demosaic work when a later control changes. On the D750 at the Fit view, exposure, contrast, saturation, Highlights and sharpening amount now update at or faster than darktable's OpenCL pipeline time for the same size. Capture sharpening still runs on the resident GPU path. Texture, Clarity and Dehaze keep the same linear Fit image on that GPU path as on the Native CPU renderer.
