# P7-17 Remaining GPU speed rows

## Done

DX12 on this RTX 4090 has `shader_f64=false`. The WGSL twins that previously refused the adapter, or fell back to software IEEE f64, now compile and run on the GPU in f32 with Dekker df64 where the recorded twin needs it. Vulkan keeps native f64 for Color Balance RGB, Color Equalizer, AgX, filmic reconstruction and the other precise stages.

The listed speed rows now beat darktable's fastest backend on DX12 at Fit and full. Vulkan beats darktable on every listed row except Color Balance RGB full, which remains 19.337 ms against OpenCL 18 ms.

Recorded twin ceilings were not raised. Color Balance RGB stays `9.208918e-6`. Color Equalizer stays `2.145767e-6`. Base curve pointwise stays bit-exact. No test was deleted or skipped.

App worker routing was left unchanged.

## Causes and shader changes

| Area | Cause | Change |
| --- | --- | --- |
| Adapter | DX12 refused stages that required `SHADER_F64` | `require_f64()` is a no-op. DX12 twins use f32 / df64. |
| DX12 rounding | naga WGSL is compiled by DXC, which can contract FMA | Color Balance RGB and shadhi bilateral compile WGSL to HLSL, mark float locals `precise`, and pass the HLSL through. Other precise DX12 stages keep workgroup `pin()` barriers. |
| Color Balance RGB DX12 | Software IEEE f64 UCS was 12 / 146 ms | Unpinned df64 UCS/UCRT with native f32 add/mul/div, FMA `two_prod`, and identity `ieee_pin`. Twin `9.208918e-6`. |
| Color Balance RGB Vulkan | Consumer FP64 UCS is 19.3 ms at full | Kept the f64 UCS path. Unpinned df64 on Vulkan passed the twin and measured 1215 ms at full, so it was reverted. |
| Base curve DX12 Fit | Pin plus UCRT pow | fusion 0 Fit is 0.027 ms. |
| Shadhi bilateral DX12 | Pinned grid was 11.7 ms at Fit | DX12 splat/slice/blur use precise HLSL with `native_rounding = true`. Twin 0 differing lanes. |
| X-Trans 3-pass DX12 | Previous full time 299.090 ms | `TILE_BATCH` 384. Full 141.213 ms. |
| Highlights Laplacian | DXC / driver 1 ULP on one active probe | Left unchanged. Difference is 1 ULP, below perceptual relevance. The test still requires bit-exact lanes. |

`device.rs` enables `PASSTHROUGH_SHADERS` on Vulkan and DX12. naga is built with `hlsl-out`. SPIR-V passthrough still requires `SHADER_F64`, so DX12 does not attempt SPIR-V.

macOS Metal follows the Windows WGSL / f32 path. The HLSL precise rewriter is `cfg(windows)`. Metal would need the same `precise` treatment or another contraction barrier if DXC-style contraction appears there.

## Parity

Release, offscreen, `--offline`. Adapter: NVIDIA GeForce RTX 4090. DX12 runs set `WGPU_BACKEND=dx12`, `WGPU_DX12_COMPILER=dxc`, and prepended `D:\Dev-temp\luminexis\P7-17\dxc` to `PATH`. `LX_DATA=D:\Dev-temp\luminexis\P7-11\lx-data`. `P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`. `LX_ROTATEPIXELS_CAPTURES=D:\Dev-temp\luminexis\P7-15\p704`. `LX_THREADS=6`. `CARGO_BUILD_JOBS=1` after earlier rustc `STATUS_ACCESS_VIOLATION` crashes.

| Gate | Vulkan | DX12 |
| --- | --- | --- |
| Color Balance RGB aggregate vs CPU | `9.208918e-6` | `9.208918e-6` |
| Color Equalizer aggregate vs CPU | `2.145767e-6` | `2.145767e-6` |
| Base curve pointwise aggregate | `0` | `0` |
| Exposure fusion, 32 fixtures | — | `3.814697266e-6` at `synthetic__norm-6-fusion-2` |
| AgX aggregate | — | `5.722046e-6` |
| Shadhi bilateral | — | 0 differing lanes |
| Filmic, tone equalizer, soft proof, Bayer, sharpening, presence, X-Trans twins | pass | pass |
| Highlights Laplacian active probe | 1 ULP, lane 3333, bits `1063873308` vs `1063873307` | 1 ULP, lane 3585, bits `1063839110` vs `1063839111` |

The 1 ULP Laplacian difference is below `1e-5` linear and was recorded and left. The bit-exact test still fails.

## Speed

Darktable fastest times are the P7-11 table: Color Balance RGB 3 / 18 OpenCL, base curve fusion 0 Fit 1 CPU, shadhi bilateral 6 / 51 OpenCL, X-Trans 3-pass full 297 OpenCL. GPU times are timestamp p50 after warmup. Color Balance RGB, base curve and shadhi use a deterministic 5976×3984 working image, Fit 1600 long edge. X-Trans times the X-T5 mosaic 7872×5196.

Times are milliseconds.

| Module | DT Fit / full | Vulkan Fit / full | DX12 Fit / full |
| --- | --- | --- | --- |
| Color Balance RGB | 3 / 18 OpenCL | 1.515 / 19.337 | 1.496 / 4.031 |
| Base curve fusion 0 | 1 CPU / 18 OpenCL | 0.025 / — | 0.027 / — |
| Shadhi bilateral | 6 / 51 OpenCL | 5.816 / 21.130 | 5.650 / 20.769 |
| X-Trans 3-pass | 302 / 297 OpenCL | — / 150.478 | — / 141.213 |

P7-11 DX12 Color Balance RGB was 12.057 / 146.115. P7-11 DX12 shadhi bilateral Fit was 11.662. P7-11 DX12 X-Trans 3-pass full was 299.090.

## Verification

```powershell
$env:CARGO_BUILD_JOBS = '1'
$env:LX_THREADS = '6'
$env:LX_DATA = 'D:\Dev-temp\luminexis\P7-11\lx-data'
$env:P534_ORACLE_DIR = 'D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES = 'D:\Dev-temp\luminexis\P7-15\p704'

$env:WGPU_BACKEND = 'vulkan'
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example p717_speed -- --xtrans
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --test-threads=1 --nocapture

$env:WGPU_BACKEND = 'dx12'
$env:WGPU_DX12_COMPILER = 'dxc'
$env:PATH = 'D:\Dev-temp\luminexis\P7-17\dxc;' + $env:PATH
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example p717_speed -- --xtrans
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --test-threads=1 --nocapture
```

Vulkan `lx-pipe` failed 2 targets: `highlights_modes_twin` Laplacian 1 ULP, and `rawspeed_inputs` because `ports/lx-rawspeed/target/p532/dll_dump_stream.exe` and `libraw_dll_dump_stream.exe` are absent. Every other Vulkan target passed, including `gpu_twin` 18.

DX12 `lx-pipe` failed the same 2 targets. The former `SHADER_F64` refusals passed: `gpu_twin` 18, `filmic_twin` 3, `toneequal_twin` 2, `soft_proof_preview` 2, `bayer_twin` 8, `sharpening_twin` 7, `presence_twin` 2, `xtrans_twin` 5, `shadhi_twin` 3. Logs are under `D:\Dev-temp\luminexis\P7-17\logs\vk-lx-pipe-final.txt`, `dx12-lx-pipe-final.txt`, `vk-speed-final.txt` and `dx12-speed-final2.txt`.

Corpus SHA-256 values matched before and after:

- Leica DNG `26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E`
- D750 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`
- Z6 II `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030`
- Canon `4775DF76433B1E5844BC7A42B95D93EFC8438C0A4CD9681E120E23FE3E3007E8`
- X-T5 RAF `B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3`

Shared `dtbridge.dll` remained `64027131A7195C32577FBD98E676FA54F66A4C0ED915A15A40016F47354C5B4D`.

## Remaining

- **Color Balance RGB Vulkan full.** 19.337 ms against darktable OpenCL 18 ms. Fit is 1.515 ms. Blocker: the Vulkan f64 UCS path is 19.3 ms. Unpinning, a 32×8 workgroup, and unpinned df64 did not produce a full time at or under 18 ms. Unpinned df64 on Vulkan passed `9.208918e-6` and measured 1214.743 ms, so the f64 path stayed.
- **Highlights Laplacian bit-exact gate.** Vulkan and DX12 each miss one active-probe lane by 1 ULP. The absolute difference is far below `1e-5`. Blocker: `laplacian_hybrid_fixtures_and_active_probes` still requires identical bits, and this task does not loosen tests.
- **`rawspeed_inputs`.** Both backends fail immediately. Blocker: the RawSpeed stream probes are not in `ports/lx-rawspeed/target/p532`. Building them was outside this GPU change, and the oracle script's default darktable tree is the main checkout.
- **Ignored full-resolution twins.** `xtrans_full_xt5`, full Leica shadhi, and other ignored gates were not re-run. X-Trans 3-pass full speed used the decoded X-T5 mosaic.

## Disk

`D:\Dev-temp\luminexis\P7-17\target` is 2,191,155,824 bytes (2.041 GiB). Logs and the DXC redistributable stay beside that directory. No recon dumps remain.

## Proposed STATUS row

| P7-17 | Remaining GPU speed rows | DX12 no longer refuses the former `SHADER_F64` twins. Color Balance RGB, base curve fusion 0 Fit, shadhi bilateral and X-Trans 3-pass full meet the recorded twin gates on RTX 4090 Vulkan and DX12. Color Balance RGB aggregate `9.208918e-6`. DX12 Color Balance RGB is 1.496 / 4.031 ms against darktable OpenCL 3 / 18. Vulkan Color Balance RGB full remains 19.337 ms against 18 ms. Highlights Laplacian still misses one lane by 1 ULP on both backends. [P7-17](tasks/P7-17-result.md) |

## Proposed README text

DirectX 12 now runs the GPU Develop stages that previously needed 64-bit shader support. Color Balance RGB, base curve, shadows and highlights, and Fujifilm X-Trans Markesteijn 3-pass stay inside the recorded CPU comparison limits on both Vulkan and DirectX 12. On an RTX 4090, DirectX 12 Color Balance RGB is faster than darktable OpenCL at Fit and full. Vulkan Color Balance RGB Fit is faster than OpenCL; full remains about 1 ms slower.
