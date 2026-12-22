# P7-09 result: Fit slider-drag cache

## Done

Native Fit capture sharpening is on by default, so every Native Fit frame takes the sharpened route. That route previously rebuilt the CPU stock prefix from RAW on every later-stage edit, because `ungraded()` called the uncached `render_stock`. The RAW, demosaic and stock checkpoints are now keyed only on the modules that affect each level, following darktable pixelpipe cache semantics: a change to module N invalidates N and the stages after it.

- RAW checkpoint: `rawprepare` and `temperature`.
- Camera RGB checkpoint: those modules plus `highlights`, `demosaic`, `lens`, `crop`, `flip`, `rotatepixels`, and the Fit size.
- Stock checkpoint: the full history and Fit size.

`Document.ungraded` and the mask stock path use `render_stock_cached`. Export, uncached `render_stock`, and colour-out observers stay on the uncached pipe. Cached D750 Fit output is bit-identical to the uncached pipe.

The mapped GPU upload stays resident when the mapped checkpoint is unchanged. Capture-sharpening amount is downstream of that checkpoint, so a sharpening drag keeps the upload. Exposure, contrast, saturation and the Highlights tone-equalizer band change the ungraded Rec.2020 source, so those drags re-upload once per frame and reuse RAW and demosaic.

`--bench-fit-drag` measures 20 input-to-visible samples for exposure, contrast, saturation, Highlights and sharpening amount. `fit_drag_cache` counts RAW, demosaic, prefix renders and uploads across a 30-step exposure drag.

No Windows-only code or dependency was added.

## Verification

Commands ran from `C:\Dev\LUMINEXIS-fitcache` with `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-09\target`, `CARGO_BUILD_JOBS=3`, `CARGO_INCREMENTAL=0`, `LX_THREADS=6` and `QT_QPA_PLATFORM=offscreen`. Cargo was offline. The D750 is `bench/work/corpus/d750.nef`.

The first `lx-pipe` suite stopped on missing ignored highlights `*.active.in.f32` probes. Those 68 files were regenerated with the existing `replay.py --active` transform (the first `width * height` float32 samples multiplied by 65535). Presence, rotatepixels and RAW-loader tests also needed local oracle artifacts that this worktree did not have: `P534_ORACLE_DIR`, `LX_ROTATEPIXELS_CAPTURES`, and the existing `dll_dump_stream` / `libraw_dll_dump_stream` executables. Those files were copied into ignored task or worktree target paths. No test was skipped, deleted or relaxed.

```powershell
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

- `lx-pipe`: **117 passed**, 0 failed, 22 ignored, 25 targets. `stock_cache_matches_uncached_and_survives_exposure` passed. Highlights, rotatepixels, Presence OpenCL and both RAW-loader gates passed.
- `lx-app`: **98 passed**, **1 failed**, 17 ignored, 39 binaries. `exposure_drag_keeps_prefix_and_uploads_at_the_minimum` passed: 30 exposure steps left RAW and demosaic counts unchanged, and prefix renders and uploads each rose by one per step. Ten sharpening steps kept prefix renders and uploads resident. Contrast did not rebuild RAW or demosaic.
- The remaining `lx-app` failure is `presence_global_local_and_export`: after a Presence commit the frame reports `gpu=true`, and the P5-34 assertion requires `!gpu`. The same assertion failed with this branch's HEAD `native.rs`. This task did not change Presence routing or that test.

D750 SHA-256 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665` matched before and after. All 87 corpus RAW hashes matched. The shared `dtbridge.dll` SHA-256 remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d` and was not rebuilt.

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

- **Presence Fit GPU flag.** `presence_global_local_and_export` fails because Presence with default capture sharpening takes the hybrid GPU suffix. Blocker: Presence routing is outside this cache change, and the same assertion already fails on HEAD `native.rs`. The test was left unchanged.
- **Colour-touch mixer drag.** `--bench-latency` colour-touch remains about 645 ms p50 after the cache. Blocker: that path is Colorequal, which was not in the required control list.
- **Darktable input-to-visible drag endpoint.** The audit still has no matched darktable input-to-visible clock. Blocker: the 199 ms figure is pipeline time only.
- **Mapped re-upload on later-stage edits.** Exposure and the other later controls still re-upload once per frame because they change the mapped Rec.2020 checkpoint. Blocker: that upload is required for a correct mapped source; RAW and demosaic are reused.

## Disk

The redirected `D:\Dev-temp\luminexis\P7-09\target` is **6.57 GiB** after deleting suite scratch. Suite logs and measurement logs are beside that directory.

## Proposed STATUS row

| P7-09 | Fit slider-drag cache | Native Fit drag | RAW, demosaic and stock checkpoints survive later-stage edits. D750 Native Vulkan Fit at 1169×782: exposure 101.0 ms p50 / 111.8 ms p95, contrast 167.3 / 186.7, saturation 173.6 / 176.0, Highlights 114.8 / 132.9, sharpening amount 26.3 / 33.3, against darktable 199 ms OpenCL / 757 ms CPU at the same edge. Cached stock output is bit-identical to the uncached pipe. A 30-step exposure drag keeps RAW and demosaic counts fixed and adds one prefix render and one upload per step. [P7-09](tasks/P7-09-result.md) |

## Proposed README text

Develop Fit slider drags reuse the RAW and demosaic work when a later control changes. On the D750 at the Fit view, exposure, contrast, saturation, Highlights and sharpening amount now update at or faster than darktable's OpenCL pipeline time for the same size. Capture sharpening still runs on the resident GPU path.
