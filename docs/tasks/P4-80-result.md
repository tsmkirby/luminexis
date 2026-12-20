# P4-80 X-Trans GPU and native pipeline

## Done

- Added lazy GPU Markesteijn 1-pass, Markesteijn 3-pass and VNG pipelines. Vulkan passthrough uses the existing NoContraction SPIR-V path. WGSL pins rounding at direction-sensitive arithmetic and stores the two-lane Markesteijn derivative epilogue's YPbPr neighbors before summing them. A fused division residual corrects the one-ULP disagreement initially seen on linear borders and final normalization.
- Markesteijn uses bounded batches of 122-pixel tiles. A shape- and phase-keyed table preserves darktable's green-bound pairing, including the signed remainder at the top edge. The 5×5 homogeneity window sums horizontally and vertically. VNG reconstructs each 16×16 block from linear sites with a two-pixel halo. The dispatcher stops after a completed batch clocks 100 ms or more. A GPU failure disables the bridge hook for that engine.
- The resident `lx-pipe` graph accepts the cropped X-Trans CFA through the RAW highlights context or the post-highlights upload. It keeps the mosaic resident across method edits and defaults to Markesteijn 1-pass. The version-6 module method IDs are 1024 for VNG, 1025 for Markesteijn 1-pass and 1026 for Markesteijn 3-pass.
- Develop uses the same kernels at the bridge's demosaic checkpoint. The shim dispatches from the decoded piece's 6×6 CFA and the committed `demosaic.demosaicing_method`, so module parameters and XMP histories flow through the existing darktable path. The shim preserves the surrounding pixelpipe, detail-mask handling and scaling. Unsupported histories and small ROIs keep their original darktable behavior. An older staged DLL uses stock demosaic.
- Built a replacement dtbridge DLL into `target/p480-runtime/bin` using the pinned S4 headers already used by `build_shim.sh`. The local overlay uses copied binary dependencies and links to the read-only module and data trees. The standard runtime can pick up the hook when it is next rebuilt and staged. `target/p480-build-shim.sh` records the local build invocation.
- Captured `docs/readme/xtrans-develop.png` at 1920×1080 in offscreen Slint. The file is ignored under the binary-data rule. The native GPU and stock runs of Develop both produced frame hash `4e8c728ec1c3162a` at 1221×814. The capture log confirms the native Markesteijn call on 7728×5152 CFA input.

## Measured

- The 36 translated CFA fixtures matched in all 204,108 lanes per phase and mode, including the tile seams and borders. The full 7872×5196 decoded X-T5 matched in all 163,611,648 lanes per mode. Both the precise Vulkan path and the WGSL-only f32 Vulkan device returned **zero bit differences**.
- Stock darktable comparison used the same runtime, RAW processing and module settings, with the X-Trans hook toggled. The 7728×5152 full Markesteijn 1-pass render matched in all 159,258,624 lanes. At Fit 1600×1066, Markesteijn 1-pass and VNG each matched all 6,822,400 lanes. Markesteijn 3-pass differed in 506 lanes, with max absolute error 0.000348061 and RMS error 0.000000283 in linear Rec.2020 RGBA.
- A separate 3-pass check on the app's actual post-highlights input found zero GPU/CPU port differences. Using the CPU port in the app reproduced the same 506 stock-render differences and the same maximum error. The residual belongs to the existing CPU-port versus stock result on this input.
- Full X-T5 release GPU medians on the RTX 4090 Vulkan device, device timestamps over five runs after warmup: Markesteijn 1-pass **93.776 ms**, Markesteijn 3-pass **350.311 ms**, VNG **7.589 ms**. A repeat gave 93.897 ms, 351.048 ms and 7.586 ms respectively.
- Before parallel green-bound lookup, separable homogeneity sums and the revised batch size, the same benchmark measured 761.427 ms for 1-pass and 1461.974 ms for 3-pass.
- Both full release suites, `lx-pipe` and `lx-app`, passed. The initial debug `lx-app` suite finished with one failure in the existing edit-storage timing gate (25.387 ms reopen p95 against 20 ms). The isolated rerun measured 27.133 ms on the pre-change executable and 21.319 ms on the changed executable. No test or threshold was changed.
- The initial debug `lx-pipe` pass was stopped after it exceeded ten minutes. Its unit, Filmic and geometry tests had passed when it reached the longer existing GPU fixtures.
- Original RAF SHA-256 matched before and after all runs (`b2a067e7fda16338f15c2532caa12b238b2415dc1c75a96a6d24d3445cfd0ae3`). The original staged DLL hashes also matched on both checks.

Run the release GPU benchmark from the worktree root. `--xtrans` accepts an optional RAW path. It uploads once per mode and reports the median of five timestamped runs after warmup.

```powershell
$env:CARGO_BUILD_JOBS = '8'
$env:LX_THREADS = '8'
$env:LX_QUIET_CRASH = '1'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example gpu_bench -- --xtrans
```

To reproduce the full-frame gate on the WGSL-only device, set `LX_P480_WGSL=1` before running `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test xtrans_twin xtrans_full_xt5 -- --ignored --nocapture`. Clear it to select the precise path. To reproduce the app comparison and screenshot, set `LX_RUNTIME` to the local runtime overlay, `LX_DATA` to a fresh ignored directory and `LX_XTRANS_TRACE=1`. Run `cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-app --example xtrans_develop -- <RAF> --compare`, use `--full` for the full default render, or pass `docs/readme/xtrans-develop.png` as the output argument.

## Open

- The CPU-port versus stock 3-pass residual remains open. The GPU twin reproduces the current CPU port on both the isolated RAW and the actual app mosaic.
- The external darktable CLI runs are prepared in the ignored `bench/work/p480-xtrans` directory. `run-darktable.ps1` copies the RAW and runs all three version-6 XMPs with OpenCL on and off, once for warmup and five more times for timing. The script and XMP method IDs were validated without launching the CLI.
