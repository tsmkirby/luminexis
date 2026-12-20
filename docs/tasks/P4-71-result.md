# P4-71 GPU twins

## Scope and device

Worktree `C:\Dev\LUMINEXIS-twins`, branch supplied by the owner. RTX 4090, wgpu 30 Vulkan, 1 ns timestamp period. The CPU ports, fixture junctions, corpus originals and runtime were left unchanged. The release build used `cargo --offline`, `CARGO_BUILD_JOBS=8`, `LX_THREADS=8`, `LX_QUIET_CRASH=1`, one target directory and no git or GUI. No GPU fault or access-denied build path occurred. One transient rustc `STATUS_ILLEGAL_INSTRUCTION` during compilation recovered on retry.

The stage times below are device timestamp spans, excluding uploads, readback, plan construction and pipeline compilation. Full-size timing uses actual decoded corpus mosaics and the CPU RCD RGBA planes, one warmup plus the median of three. The 256x192 stage timing ran first. The independent RCD gates also report single-dispatch-batch-sum timings. Opus will time darktable for the four other modules; `gpu_bench` was built but not run.

## Flip

`geometry.wgsl` uses integer loads/stores, reflects within the supplied local rectangle, then handles swapped extents. It preserves every payload bit, including signed zero and NaN.

- Gate: 40 orientation RGBA planes, 40 mask planes and 56 local tile RGBA planes. **136/136, max abs 0, max ULP 0.** Proposed ceiling **bit equality**.
- GPU time, orientation 5: M10 **0.890–0.891 ms**, Sony **2.283–2.507 ms**.
- Native order: after demosaic and before exposure (fixture order 1800). The actual output geometry and padded stride follow the orientation.

## Crop

The geometry kernel reuses the bit-preserving integer copy, with equal-extent origin suppression and explicit zero-fill for unavailable pixels. CPU ROI/commit arithmetic is reused by callers.

- Gate: all three copy branches, one-lane masks and three local tile planes. **9/9, max abs 0, max ULP 0.** Proposed ceiling **bit equality**.
- GPU time, crop keeping 75% of each axis: M10 **0.485 ms**, Sony **1.182–1.342 ms**.
- Native order: after toneequal and before colorin, as in the v50 census. Native mode changes graph checkpoint dimensions at this point.

## Gamma

`gamma.wgsl` performs the shipped `255*x` multiplication, f32 round adjustment `0x3effffff`, clamp and BGR packing. The nonfinite mask-alpha case is explicit because WGSL compilation can fold `NaN*0` away. Overlay branches implement the CPU's false-colour transforms, luminance mix and encoded-space yellow composite. The normal GPU path preserves byte 3, and `eval_gamma_into` handles caller-owned byte 3 and shape/format guards. Guard copies take the same local contiguous byte semantics as the CPU port.

- Normal: **784/784 pixels**, including the 765 half-step probes, zero differing bytes.
- Overlay: **2,073 pixels**, zero differing bytes in all channel selectors, mask modes and hue sweeps.
- Format and shape: **36 captures**, zero differing bytes, plus varying byte-3 canaries and a shape-mismatch no-write probe.
- Proposed normal/guard ceiling **0 codes**. Proposed overlay ceiling **1 code** for uncaptured values due to native GPU transcendental functions versus UCRT; captured rows are asserted at 0. Byte 3 is exact. Byte units are integer codes rather than floating ULP.
- GPU time, normal encode: M10 **0.533–0.541 ms**, Sony **1.300–1.309 ms**.
- Native gamma is after finalscale and colorout. The existing LUMINEXIS matrix plus 4096-step sRGB display LUT is split into a float checkpoint and gamma quantization. The presentation path packs RGBA explicitly for the shared Slint texture; the standalone gamma fixture path is BGR.

## Finalscale

`finalscale.wgsl` consumes the exact CPU axis plans, including replicate-border indices and normalized weights for bilinear, bicubic, Lanczos2 and Lanczos3. Separate horizontal and vertical accumulations preserve the CPU's tap ordering and the mask's four-lane horizontal reduction. Explicit denormal flushing and SSE-compatible NaN propagation close the six initial Lanczos3 nonfinite probe differences. Unity uses the bit-preserving geometry copy. Tiny scales with long tap vectors split into row submissions (bounded to 131,072 taps per output coordinate); the additional 0.01-scale case covers all four kernels.

- Gate: **545 planes, 8,578,932 lanes, max abs 0, max ULP 0** on all four kernels, including special values and masks. Proposed ceiling **bit equality** on both precise and WGSL paths. The long-vector gate also passes.
- Half-size export GPU median ranges over two corpus runs (M10 / Sony), ms:
  - Bilinear: **0.964–0.975 / 4.752–4.756**
  - Bicubic: **1.866–2.153 / 4.105–4.519**
  - Lanczos2: **1.866–2.368 / 4.517–6.496**
  - Lanczos3: **3.785–13.885 / 20.095–35.796**
- Native order: after the mapper/grade and before colorout. Timings vary with the device load (the first synthetic-size run had much lower Lanczos3 times, 3.041 / 7.019 ms). Both corpus runs are included in the ranges above.

## RCD Bayer demosaic

`rcd.wgsl` uses the CPU's 112x112 tile layout, 92-pixel stride, 10-pixel interior halo, 9-pixel outer margin and PPG border. Thirty-two independent tiles per submission run six bounded passes over separate scratch planes. The CPU SSE reciprocal table is included as 8,192 little-endian bytes and checked against the CPU source. An explicit timestamp for the batch's first and last compute passes enforces a 100 ms per-batch limit. The precise SPIR-V path uses NoContraction; the regular WGSL path uses per-invocation atomic round trips to preserve CPU rounding points without f64.

The initial real Sony test found a PPG border tie mismatch (max abs 7.56e-4); a fused-residual correction of each GPU quotient reproduces the CPU's rounded division and closes it. The small gates were rerun before full resolution. Both the precise and WGSL-only f32 paths now pass:

- Four explicit small shapes: 7x7, 23x23, 113x117 and 224x231, all exactly equal.
- **53 full-resolution Bayer captured-input cases**, including nine real-camera corpus windows, exact on every lane. Local tile phase and the nine full-frame origin phases are compared to `rcd_demosaic` / `rcd_demosaic_at` respectively. These are gates of the RCD kernel itself; optional demosaic history submodules (green equilibration, smoothing and color smoothing) and non-Bayer methods are outside this kernel gate.
- Full-size real M10 (5976x3984) and Sony (9568x6376) decoded mosaics: **max abs 0, max ULP 0**, all RGBA lanes, on native SPIR-V and WGSL-only f32 devices. Proposed ceiling **bit equality**. The test uses LibRaw 0.22.3 to unpack the original read-only files and a centered even crop to the darktable baseline dimensions, normalizing by LibRaw black/white and folding the second green ID into the Bayer green. Both the CPU and GPU receive the same normalized float plane (no independent decoder parity claim).
- Full-size RCD timestamp medians from two corpus timing runs: M10 **11.870–14.059 ms**, Sony **15.117–32.427 ms**. Independent exact-gate timings after the fallback rounding changes: precise M10 **6.943 ms**, Sony **15.446 ms**; WGSL-only f32 M10 **6.715 ms**, Sony **14.685 ms**. M10 median is **3.06–3.62x faster** than darktable's best 43 ms CPU baseline; both native exact-gate single measurements are faster still. Darktable Sony best is not available here.
- Native order: immediately after highlights (fixture order 900), then flip. No CPU image transfers in the native path.

## Native graph and bench integration

`GpuPipe::upload_native_raw` accepts the rawprepare call and CPU-committed rawprepare, temperature and highlights settings. `upload_native_bayer` also accepts a mosaic already at post-highlights. `set_native_options` changes orientation, crop, output scale/kernel and gamma. Repeated dirty edits replay from the original device buffer, including rawprepare/temperature/highlights when uploaded as RAW. The graph uses the existing colour stages with their existing setters and produces an RGBA texture through `display_texture()` (or the legacy readback API when explicitly requested). The legacy `Stage::ALL` RGBA suffix remains compatible with its existing callers and tests; `Stage::NATIVE_ALL` records the extended iop order. Native edit replay is currently full-prefix rather than suffix-minimal. The existing app bridge path has not been switched to this entry point. A caller supplies the camera colour profile via the existing setters, and the native tail uses the existing LUMINEXIS display LUT, not a new ICC output-profile implementation.

The native integration gate compares crop/flip/RCD/exposure and finalscale against the CPU ports around the existing GPU sigmoid, verifies the final RGBA bytes and scaled texture dimensions, and verifies a second edit changes output with a single source upload. Another gate uploads RAW, exercises rawprepare/temperature/highlights and a temperature edit, and asserts one upload. The fully GPU highlights modes are supported by the native RAW entry point; the existing hybrid segmentation/guided Laplacian control paths are explicitly declined for that entry point. Changes to rawprepare geometry require a new RAW call because the caller owns the negotiated ROI. The full Bayer RCD path does not implement X-Trans, four-colour Bayer, scaled preview, or demosaic optional history operations. Those were outside the requested full-resolution Bayer kernel.

`gpu_bench.rs` now includes per-stage lines for the five twins, all four finalscale kernels, and the Sony corpus path. The standalone timing test uses the actual raw corpus planes when the conversion files exist; `gpu_bench` uses the actual bridge RGBA and a same-size deterministic RCD mosaic, consistent with earlier raw-side timing conventions. The example was compiled only.

## Reproduction

From the workspace root, generate the ignored target-directory corpus intermediates using the local MSYS2 LibRaw installation. Read-only originals stay in place.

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
cargo --offline test -p lx-pipe --release --test geometry_twin -- --nocapture --test-threads=1
cargo --offline test -p lx-pipe --release --test geometry_twin rcd_real_full_resolution_gate -- --ignored --nocapture --test-threads=1
cargo --offline test -p lx-pipe --release --test geometry_twin full_resolution_twin_timing -- --ignored --nocapture --test-threads=1
$env:LX_P471_WGSL = 'f32'
cargo --offline test -p lx-pipe --release --test geometry_twin rcd_small -- --nocapture
cargo --offline test -p lx-pipe --release --test geometry_twin rcd_full_resolution -- --nocapture
cargo --offline test -p lx-pipe --release --test geometry_twin rcd_real_full_resolution_gate -- --ignored --nocapture --test-threads=1
```

`LX_P471_WGSL=1` requests Vulkan with ordinary WGSL compilation and f64 when available; `f32` omits both optional features. The normal default exercises the production precise path. The existing rawprepare shader requires f64, so the RAW prefix test uses default or WGSL-with-f64 devices. 

## Final verification

- New `geometry_twin` test binary: 12 passed, 2 intentionally ignored full-size probes on the default run. All 12 also passed with `LX_P471_WGSL=1`. Both full-size probes were explicitly run and passed. The RCD full-size numerical gate also passed with `LX_P471_WGSL=f32` (neither passthrough nor f64).
- Existing `gpu::plan` tests: 4 passed including the new native order assertion. Existing slider replay, raw-side synthetic and display texture tests passed. All lx-pipe test binaries and `gpu_bench` compiled offline; tests that call the darktable bridge were not executed in this sandbox. The grade graph's existing ignored safety/latency tests remained ignored.
- The new code is opt-in at the `GpuPipe` API. The proposed GPU gates, darktable times for flip/crop/gamma/finalscale and app adoption await owner/Opus review. The legacy display path remains available for app callers.