# P7-18 result: Export, Loupe and first load on the GPU graph

## Done

Full-resolution Native Export now tries the same GPU history eligibility as Develop. Eligible histories render Lab on the resident Vulkan graph, then finish at the existing export colour-out. Ineligible histories, `LX_GPU=off`, Presence, masks and defringe stay on the Native CPU export path and log `Native Export: backend=cpu fallback={reason}`. Capture-sharpened export reuses the Develop GPU pipe when the photo is already open.

Native history unsharp mask now runs in Lab, matching the CPU export path. GPU Develop `d750-sharpen` at Fit is max abs `9.54e-7` / 1 code / ΔE 0.0106, against P7-15's `3.24e-2` / 2124 codes.

JPEG, PNG and TIFF packing is parallel. PNG uses fast compression. Warm D750 PNG16 encode is 528 ms, against P8-04's 1226 ms.

Loupe keeps a resident full-resolution GPU graph. Background prefetch waits 180 ms after Fit settles so live Fit drag stays ahead of the 6032×4032 graph. First load starts RAW decode on a worker thread and joins GPU setup in parallel.

`--bench-latency` timed out after the exposure series because the bench pressed plain `r`. That key now toggles geometry. Compare is Shift+R. The engine was already settled (`issued=30 shown=30`). `--bench-fit-drag` completed without a Ready timeout.

Alt sharpening preview is a Develop overlay. Export strips it and writes the image.

No Windows-only dependency was added. Shared `dtbridge.dll` was not rebuilt.

## Verification

Commands ran from `C:\Dev\LUMINEXIS-exportgpu` with `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-18\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`, `QT_QPA_PLATFORM=offscreen`, cargo `--offline`, and `P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`. Measure logs are under `D:\Dev-temp\luminexis\P7-18\measure\`.

```powershell
$env:LX_TEST_RENDER_ENGINE = 'native-vulkan'
$env:LX_PIPELINE_PROBE_GPU_TIMINGS = '1'
# export_fixture D750 + native.xmp, GPU and LX_GPU=off
lx-app --bench-loupe
lx-app --bench-fit-drag
lx-app --bench-latency

cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1
$env:LX_TEST_RENDER_ENGINE = 'native'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_route_parity -- --nocapture --test-threads=1
```

GPU opt-in checks used `LX_TEST_RENDER_ENGINE=native-vulkan`:

```powershell
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test fit_drag_cache -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test rendering -- --exact rendering_characters_at_full_fit --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test sharpening_panel -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test loupe_gpu -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test strength -- --test-threads=1
```

- `lx-pipe`: **121 passed**, 0 failed, 22 ignored, 27 targets. `gpu_route_parity` passed. RawSpeed: 77 exact, 10 both rejected, 0 differences across 87 inputs.
- `lx-app` Native: **121 passed**, 0 failed, 18 ignored, 44 targets. The robustness child panic is the isolated crash-report case; the parent target passed.
- GPU opt-in: `fit_drag_cache`, `rendering_characters_at_full_fit`, `sharpening_panel`, `loupe_gpu` and D850 `strength` passed. Sharpening Fit p95 was 146.64 ms against the 150 ms gate.

Export GPU versus Native CPU, D750 6032×4032 PNG16, perceptual rule max abs ≤ 1e-5 linear, or ≤ 1 code at 16-bit, or ΔE2000 < 0.5:

| History | Sampled max code | mean code | ΔE2000 max | over 0.5 |
| --- | ---: | ---: | ---: | ---: |
| sharpen XMP | 1 | 0.001 | 0.0320 | 0 |
| sharpen disabled | 1 | 0.001 | 0.0320 | 0 |

Lab float versus Native CPU export Lab: sharpen max abs `1.788e-4`, mean `3.87e-6`; nosharp max abs `1.490e-4`. The 16-bit PNG and ΔE2000 figures are inside the perceptual rule.

`gpu_route_parity` versus Native CPU, same perceptual rule:

| History | Extent | max abs | 16-bit codes | ΔE |
| --- | --- | ---: | ---: | ---: |
| d750-default | 1169×781 | 9.54e-7 | 1 | 0.0106 |
| d750-sharpen USM | 1169×781 | 9.54e-7 | 1 | 0.0106 |
| d750-capture-sharpen | 1169×781 | 1.19e-6 | 1 | 0.0106 |
| d750-crop full | 5428×3628 | 8.09e-2 | 5301 | 0.0456 |
| xt5-default | 1169×779 | 5.68e-3 | 372 | 0.0289 |
| s2pro-rotatepixels | 528×782 | 2.15e-1 | 14105 | 0.4240 |

Original SHA-256 values matched before and after:

- D750 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` (corpus and worktree copies)
- X-T5 `B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3`
- FinePix S2Pro `9FE1BF1361F015D9DB862228E4A26B23D69E81015ED4A032EAEFB8242AE9AD42`
- D850 `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2`

The shared `dtbridge.dll` SHA-256 remained `64027131A7195C32577FBD98E676FA54F66A4C0ED915A15A40016F47354C5B4D`.

## Speed

D750 6032×4032, warm pipeline cache, RTX 4090 Vulkan. P8-04 Native CPU export and darktable 5.6.2 OpenCL figures are the before/reference rows.

| Path | Before (P8-04) | After GPU | darktable OpenCL |
| --- | ---: | ---: | --- |
| Export Lab/render | 1345 ms CPU | 365 ms GPU Lab; 699 ms import+render | pipeline ~349–352 ms |
| JPEG render+encode | 1610 ms | 859 ms | pipeline 349 ms; to file 2018 ms |
| TIFF16 render+encode | 1777 ms | 1236 ms | pipeline 352 ms; to file 3813 ms |
| PNG16 encode / total | 1226 / 2480 ms | 528 / 1227 ms | pipeline 349 ms; to file 7418 ms |
| TIFF32 render+encode | 2074 ms | 1821 ms | pipeline 351 ms; to file 7348 ms |
| 2048 TIFF32 | 1374 ms | 287 ms | CPU wall 1693–1798 ms |
| CPU fallback `LX_GPU=off` JPEG | — | render 1414 ms; encode 175 ms | — |

JPEG, PNG8 and PNG16 GPU render+encode are faster than darktable OpenCL to-file times. They remain above the ~350 ms OpenCL pipeline-only figure. Lab readback on the warm sharpen export is 147 ms of the 365 ms GPU Lab time.

Loupe D750, `--bench-loupe`, native-vulkan:

| Measure | Before this task | After |
| --- | ---: | ---: |
| first load / first render | 190 / 96 ms | 184 / 92 ms |
| first load decode / GPU wait | — | 91.6 / 27.0 ms |
| background full frame ready | 1.269 s (CORE-AUDIT 2.778 s) | 1.035 s |
| full graph run + colour-out/readback | — | 210.3 + 149.9 ms |
| first Z | 3.39 ms | 3.76 ms |
| cached reopen | 1.28 ms | 1.82 ms |
| pointer p50 | 1.65 ms | 2.30 ms |

darktable OpenCL full pipeline is 290–303 ms. Immediate prefetch reached 440 ms and pushed sharpening Fit p95 to 788 ms, so the 180 ms idle gate stays.

First Fit, darktable OpenCL pipeline at the 1169 edge is 106–199 ms. App totals include decode, upload and paint.

| Bench | First load / first render |
| --- | ---: |
| P7-15 `--bench-fit-drag` | 515 / 135 ms |
| P7-18 `--bench-loupe` native-vulkan | 184 / 92 ms |
| P7-18 `--bench-fit-drag` | 425 / 93 ms |
| P7-18 `--bench-latency` | 411 / 94 ms; first visible 427 ms |

`--bench-fit-drag` after: exposure p50 52.7 ms, contrast 53.7, saturation 52.8, highlights 53.8, sharpen-amount 50.9. `--bench-latency` completed: live drag p50 52.1 ms; variation first tile 52.8 / all five 223.9; compare first tile 51.6 / all four 184.4.

## Remaining

- **Loupe background full frame 1.035 s versus darktable OpenCL 290–303 ms.** Warm full-resolution graph plus colour-out/readback is already ~360 ms. The 180 ms idle gate and the wait for Fit settle add the rest. Blocker: full-resolution colour-out/readback is ~150 ms, and prefetch cannot start during live Fit drag without missing the 150 ms sharpening Fit p95 gate.
- **Export GPU Lab 365 ms versus darktable OpenCL pipeline ~350 ms; JPEG render+encode 859 ms.** Blocker: Lab readback is 147 ms on the warm sharpen export. Encode is faster than P8-04, and JPEG/PNG totals beat darktable OpenCL to-file times.
- **TIFF32 encode 1122 ms.** Blocker: float TIFF write remains the largest remaining encode cost after parallel packing.
- **`--bench-fit-drag` first load 425 ms versus `--bench-loupe` 184 ms.** Blocker: `--bench-fit-drag` uses the software Headless path; decode and GPU wait were both ~329 ms on that run. The GpuHeadless Loupe path overlaps decode with GPU setup.
- **Masks, defringe and Presence export stay on Native CPU.** Blocker: those histories are outside the GPU export eligibility used here; the fallback reason is logged.
- **`export_compare` bit-exact GPU versus CPU.** The example still requires identical bits. GPU versus CPU PNG16 is 1 code and ΔE 0.032, which is a perceptual pass. This task did not loosen that example.

## Disk

Export renders, Lab probe, highlights `*.active.in.f32` dumps, the p704 copy, darktable header scratch, RawSpeed probe binaries, `tmp-gcc` and `target/test-tmp` were deleted. `D:\Dev-temp\luminexis\P7-18\target` finished at **8,347,194,754 bytes (7.77 GiB)**.

## Proposed STATUS row

| P7-18 | Export, Loupe and first load on the GPU graph | Done, with recorded speed gaps | Full-resolution Native Export now uses the Develop GPU graph when the history is eligible, with a logged CPU fallback. D750 JPEG render+encode is 859 ms against 1610 ms before. PNG16 encode is 528 ms against 1226 ms. GPU versus CPU export stays inside 1 code at 16-bit and ΔE 0.032. First Loupe Fit is 184 / 92 ms. Background full-frame Loupe is 1.035 s against darktable OpenCL 290–303 ms. `--bench-latency` no longer times out after the exposure series. [P7-18](tasks/P7-18-result.md) |

## Proposed README text

Export can keep an eligible photo on the GPU for the same Native Vulkan history Develop already runs, then write JPEG, PNG or TIFF. A D750 full-resolution JPEG export finishes in under a second on an RTX 4090. When a history needs masks, defringe or Presence, Export continues on the Native CPU renderer and records the reason. Opening a photo overlaps RAW decode with GPU setup, and Loupe prepares the full-resolution frame in the background after Fit settles.
