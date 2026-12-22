# P7-15 result: GPU stages through Develop

## Done

Native Vulkan Develop now admits a history from the GPU plan instead of the old 12-module Sigmoid allowlist and the Fit refusal list. `gpu_history_eligibility` walks enabled stages through colorout. Every stage that `Stage::NATIVE_ALL` plus `denoiseprofile` and `rotatepixels` can dispatch is eligible. Sigmoid, AgX, Filmic and Base curve are all eligible. Capture sharpening and live Grade run on the same graph through `NativeGpuDisplay`.

Fit, drag, compare-tile readback and Loupe try that graph first. Presence still uses the existing GPU Presence path (CPU camera prefix, GPU Texture/Clarity/Dehaze twins). Drawn exposure that the native graph cannot register, missing lens calibration, and any other ineligible history fall back with `Native {route}: backend=cpu fallback={reason}`.

The GPU history prep now covers X-Trans, flip, crop, denoise, rotatepixels, bilateral local contrast and USM. Crop Fit uses the same planned camera ROI as Native CPU. X-Trans Fit demosaics the full frame, then `finalscale`s to Fit.

D850 Fit previously lost the Vulkan device in opposed Highlights. The reconstruct partials buffer was 16 MiB, sized for about 44 million samples; D850 is 45.4 million. The buffer is now 64 MiB, and a frame whose partials still would not fit returns an error so Develop can fall back to Native CPU.

No Windows-only dependency was added. Shared-device presentation stays on the existing Hybrid pipe.

## Verification

Commands ran from `C:\Dev\LUMINEXIS-gpugates` with `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-15\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`, `QT_QPA_PLATFORM=offscreen`, cargo `--offline`, and `P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`. GCC used `TMP`/`TEMP`/`TMPDIR` = `C:\Dev\LUMINEXIS-gpugates\tmp-gcc` for oracle builds only.

```powershell
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_route_parity -- --nocapture --test-threads=1
$env:LX_TEST_RENDER_ENGINE = 'native'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --tests --lib --no-fail-fast -- --test-threads=1
```

GPU opt-in checks used `LX_TEST_RENDER_ENGINE=native-vulkan`:

```powershell
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test fit_drag_cache -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test rendering -- --exact rendering_characters_at_full_fit --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test sharpening_panel -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test loupe_gpu -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --test strength -- --test-threads=1
```

- `lx-pipe`: **121 passed**, 0 failed, 22 ignored, 27 targets. `gpu_route_parity` passed.
- `lx-app` Native: **121 passed**, 0 failed, 17 ignored, 43 targets. The robustness child panic is the isolated crash-report case; the parent target passed.
- GPU opt-in: `fit_drag_cache`, `rendering_characters_at_full_fit`, `sharpening_panel_offscreen`, `loupe_gpu` and D850 `strength` passed. Sharpening Fit p95 was 146.51 ms against the 150 ms gate, with `readback_bytes=0`.

Route matrix versus Native CPU, perceptual rule max abs ≤ 1e-5 or ≤ 1 code at 16-bit or ΔE < 0.5:

| History | Extent | max abs | 16-bit codes | ΔE |
| --- | --- | ---: | ---: | ---: |
| d750-default | 1169×781 | 9.54e-7 | 1 | 0.0106 |
| d750-toneequal | 1169×781 | 1.07e-6 | 1 | 0.0060 |
| d750-crop Fit | 1169×781 | 9.54e-7 | 1 | 0.0033 |
| d750-crop full | 5428×3628 | 8.09e-2 | 5301 | 0.0456 |
| d750-colorequal | 1169×781 | 9.54e-7 | 1 | 0.0049 |
| d750-colorbalancergb | 1169×781 | 8.34e-7 | 1 | 0.0044 |
| d750-rgbcurve | 1169×781 | 3.01e-5 | 2 | 0.0048 |
| d750-shadhi | 1169×781 | 1.19e-6 | 1 | 0.0033 |
| d750-bilat | 1169×781 | 3.22e-6 | 1 | 0.0039 |
| d750-denoiseprofile | 1169×781 | 1.28e-6 | 1 | 0.0038 |
| d750-sharpen USM | 1169×781 | 3.24e-2 | 2124 | 0.0479 |
| d750-flip | 1169×781 | 9.54e-7 | 1 | 0.0106 |
| d750 AgX / Filmic / Base curve | 1169×781 | 0 | 0 | 0 |
| d750 combo tone+colorequal+crop | 935×782 | 9.54e-7 | 1 | 0.0041 |
| d750 capture sharpen | 1169×781 | 1.19e-6 | 1 | 0.0106 |
| xt5-default | 1169×779 | 5.68e-3 | 372 | 0.0289 |
| s2pro-rotatepixels | 528×782 | 2.15e-1 | 14105 | 0.4240 |

FALLBACK: drawn mask exposure (`unsupported drawn exposure history`). BOTH REFUSED: lens without D750 calibration. SKIP: d750-rotatepixels (FinePix S2Pro covers the module).

Original SHA-256 values matched before and after:

- D750 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` (worktree copy and `C:\Dev\LUMINEXIS_data\corpus`)
- X-T5 `B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3`
- FinePix S2Pro `9FE1BF1361F015D9DB862228E4A26B23D69E81015ED4A032EAEFB8242AE9AD42`
- FinePix S5000 `DABD5E74521A6980156BE9FD4B88D0C37B0FE4D0E0E6F5C12DB8CFFFF1B76297`
- D850 `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2`
- Leica DNG `26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E`

The shared `dtbridge.dll` SHA-256 remained `64027131A7195C32577FBD98E676FA54F66A4C0ED915A15A40016F47354C5B4D` and was not rebuilt.

Logs: `D:\Dev-temp\luminexis\P7-15\measure\`.

## Speed

D750 Fit 1169×782, `--bench-fit-drag`, input-to-visible. Darktable 5.6.2 OpenCL Fit pipeline at the same 1169 edge is 199 ms (P7-08).

| Control | Before p50 / p95 | After p50 / p95 | After uploads |
| --- | --- | --- | --- |
| first Fit load / first render | 893 / 555 ms | 515 / 135 ms | 0 |
| exposure | 102.6 / 122.7 ms | 52.7 / 63.3 ms | 0 |
| contrast | 154.1 / 181.1 ms | 55.4 / 58.4 ms | 0 |
| saturation | 153.8 / 184.7 ms | 55.4 / 63.3 ms | 0 |
| highlights | 102.1 / 115.6 ms | 50.9 / 56.2 ms | 0 |
| sharpen-amount | 27.1 / 31.1 ms | 50.6 / 54.2 ms | 0 |

`--bench-latency` first load 459 ms, first render 99 ms; later exposure frames about 43–50 ms. The bench still timed out after 60 s waiting for Ready after the exposure series, the same stop as the before-change run.

All after-change Fit drag medians sit under the 199 ms OpenCL pipeline figure. Sharpen-amount is slower than the old CPU-prefix plus GPU-suffix cache because each amount edit now reruns the resident GPU graph; it remains under the OpenCL reference.

## Remaining

- **Presence GPU versus Native CPU bit identity under forced Vulkan.** `presence_global_local_and_export` with `LX_TEST_RENDER_ENGINE=native-vulkan` still fails the bit-exact CPU reference at `global-dehaze-minus100`. Measured max abs `1.82e-6`, max 16-bit code `1`. That is inside the perceptual rule. The existing test still requires identical bits, and this task did not loosen it. The default Native suite, which is the project gate, passed all three Presence tests.
- **Drawn mask GPU composite.** Route matrix logs `unsupported drawn exposure history for the native GPU graph`. Blocker: the native graph still rejects that drawn history; Develop falls back per the logged reason.
- **Lens on the D750 corpus file.** Both GPU and CPU refuse enabled lens without calibration data. Blocker: the corpus D750 history has no lensfun calibration in this run.
- **`--bench-latency` Ready wait.** The 60 s timeout after the exposure series is unchanged from the before-change run. Blocker: the bench harness wait, not a Fit drag regression.

## Disk

`tmp-gcc`, `target/test-tmp` and generated highlights `*.active.in.f32` probes were deleted. `D:\Dev-temp\luminexis\P7-15\target` finished at **19,221,543,405 bytes (17.90 GiB)**.

## Proposed STATUS row

| P7-15 | GPU stages through Develop | Done, with recorded fallbacks | Native Vulkan Fit, drag and Loupe now follow GPU-plan eligibility instead of the 12-module Sigmoid allowlist. Sigmoid, AgX, Filmic and Base curve all run on the GPU. D750 Fit drag p50 is 51–55 ms against darktable OpenCL 199 ms. Route parity versus Native CPU holds the perceptual rule on the corpus matrix. Drawn masks and missing lens calibration still fall back with a logged reason. [P7-15](tasks/P7-15-result.md) |

## Proposed README text

Develop can keep a photo on the GPU for the modules the Native Vulkan graph already implements, including tone equalizer, crop, colour modules, the four rendering characters, denoise, local contrast, Grade and capture sharpening. Fit slider drags on a D750 stay near 50 ms. When a history needs a stage the GPU graph cannot run, Develop continues on the Native CPU renderer and records the reason.
