# P4-96 masks engine, part 6

Stored path and brush forms now sample and rasterize in Rust. Current-version mask histories drive ordered exposure instances in the native RAW graph, including drawn and parametric composition and raster reuse. The GPU coverage adds Scene RGB blend selectors, matrix-backed RGB parametric masks, and a resident Gaussian mask pass. Corpus final-frame parity and the remaining graph and GPU coverage are open.

## Stored forms and history

- `lx-blend` samples closed path geometry from stored Bézier controls, winding, and side-specific borders. It removes feather self-intersections, emits skip and end markers, and uses the existing full-area and ROI rasterizers. Brush sampling traverses both sides of the stored stroke, fills caps and joins, and interpolates the stored pressure-adjusted radius, hardness and density. Both samplers take the registered point transform before rasterization.
- `lx-history` reads version 4/5 XMP `masks_history` entries and restores the current complete form snapshot from the active history cursor. It resolves the version-14 blend record against each module instance's effective operation state. The stage adapter supports v6 circle, ellipse, gradient, path, brush and group forms and all four CPU blend spaces. Raster references use operation, multi-instance priority and raster ID. Consumers reuse a registered producer plane and apply their own opacity and inversion.
- `GpuPipe::set_native_exposure_history` uses the effective base exposure and additional instances in pipe order at the native post-flip exposure checkpoint. The image is read back once for the CPU exposure and blend sequence and uploaded once before downstream stages. The existing callers that supply resident exposure layers retain that entry point. Current support is manual exposure at this checkpoint, with RGB masks, exposure raster producers, and a supplied camera matrix for active Scene RGB ranges. App history routing across other module checkpoints remains open.

## Verification

The reference was the shipped darktable 5.6.2 build at `C:/Dev/LUMINEXIS/spikes/s4_dt_build`. Its `install/bin/libdarktable.dll` SHA-256 was `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The oracle executables and outputs are under the ignored `target/p496/part6` directory. The test inputs were synthetic mosaics, sidecars assembled in memory, and synthetic oracle captures. Corpus photos and sidecars stayed unread. All GPU checks ran offscreen on the RTX 4090. The shared bridge DLL stayed untouched.

| Gate | Cases per worker setting | Exact samples or records |
|---|---:|---:|
| Stored path sampler, two forms and four transforms | 8 | 79,992 paired center/border records, including 20 skip/end markers |
| Stored path raster | 8 full area, 56 ROI | 439,808 full-area and 2,740,336 ROI samples |
| Stored brush sampler, two forms and four transforms | 8 | 88,396 center/border/payload records |
| Stored brush raster | 8 full area, 56 ROI | 307,980 full-area and 2,740,336 ROI samples |
| Active sidecar on native exposure graph | 1 combined producer and 2 raster consumers | 56,007 RGB samples against direct CPU composition |

The Rust stroke runs at one and eight workers use the shipped single-worker raster references. Shipped stroke raster writes can be scheduling-dependent. The native sidecar case checks cursor selection, the v6 circle group combined with a processed-output channel, two consumers sharing its raster plane, per-consumer opacity and inversion, and a cursor change to a snapshot that also contains path and brush forms. Clearing the history restores the baseline display bytes.

Two `lx-blend` unit tests passed. Six history model tests and both native mask integration tests passed at each worker count. At each count, the existing CPU fixtures passed 10,752 RAW blend, 336 RAW mask, 21 RAW display, 16,918 Scene RGB blend, and 5,654 blend cases each for Lab and display RGB. They also passed 1,232 Lab parametric cases, seven RGB profile configurations at 1,672 cases each, 726 preview cases per profile configuration, 20 full-area and 140 ROI cases each for circle, ellipse and gradient, 36 full-area and 146 ROI group cases, 96 registered point coordinates, 20,727 transported raster samples, 84 refinement cases, and 12,384 range coefficients. The existing GPU RAW fixtures passed 512 blends per layout and 15,756 exact mask samples. The original GPU Lab, Normal, circle and tone gates passed at both worker settings. No command reached the ten-minute timeout.

### GPU gates

| Operation | Reference | Cases | Samples | Maximum absolute error |
|---|---|---:|---:|---:|
| Scene RGB blend selector byte, reverse, mask alpha and three EVs | Shipped OpenCL | 3,072 | 1,880,064 | 9.536743e-7 |
| Display RGB parametric, no profile, linear matrix and nonlinear LUT matrix | Shipped CPU | 5,016 | 8,550,456 | 2.0861626e-6 |
| Scene RGB parametric, no profile, linear matrix and nonlinear LUT matrix | Shipped CPU | 5,016 | 8,550,456 | 6.046146e-6 |
| Gaussian mask blur and resident blur-to-tone chain | Shipped CPU | 8 | 50,646 | 3.5762787e-7 |
| Gaussian mask blur, six ROI/sigma pairs | Shipped OpenCL | 6 | 31,577 | 7.1525574e-7 |
| Gaussian mask blur, 2048 × 1536 at sigma 2.375 | Shipped OpenCL | 1 | 3,145,728 | 1.4901161e-7 |

The Scene RGB selector gate covers all 256 mode-byte values. Its fixtures use finite SDR/HDR colors and add small signed operands to exercise the division floors without swamping the absolute-error threshold. The Scene perceptual mask channels require f64 shader arithmetic for the qualified PQ and nonlinear LUT rounding. The shipped CPU references use the separately captured Part 1–5 inputs. Matrix-less ICC Scene masks remain on the CPU operator.

### Reproduce

Run from the masks worktree. The stroke comparison tools take the stored knots and reference outlines from the first input and the single-worker raster references from the second. GCC inherits `TMP`, `TEMP`, and `TMPDIR` from `build.py` only for the compiler subprocess.

```powershell
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$p3 = 'target/p496/part3'
$p4 = 'target/p496/part4'
$p5 = 'target/p496/part5'
$p6 = 'target/p496/part6'
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
$env:CARGO_BUILD_JOBS = '4'
& C:/msys64/ucrt64/bin/python.exe ports/lx-blend/oracle/build.py $dt $p6 gaussian_mask scene_cl drawn
& "$p6/capture-scene_cl.exe" "$p6/scene-cl.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache'

$env:CARGO_TARGET_DIR = "$PWD/target/p496/rust"
cargo test --offline --release --manifest-path ports/lx-blend/Cargo.toml
cargo build --offline --release --manifest-path ports/lx-blend/Cargo.toml --examples
$cpu = "$env:CARGO_TARGET_DIR/release/examples"
$env:CARGO_TARGET_DIR = "$PWD/target/p496/pipe"
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example color_mask_oracle --example raw_blend_oracle --example mask_registration_oracle
$pipe = "$env:CARGO_TARGET_DIR/release/examples"
foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  & "$p6/capture-gaussian_mask.exe" $w "$p6/gauss-$w.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache' capture
  cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-history -p lx-pipe --test model --test native_mask_layers -- --nocapture
  & "$cpu/path_stored_oracle.exe" "$p5/path-outline-1.bin" "$p5/path-1.bin"
  & "$cpu/brush_stored_oracle.exe" "$p5/brush-payload-$w.bin" "$p5/brush-1.bin"
  & "$pipe/color_mask_oracle.exe" "$p3/circle-$w.bin" "target/p496/lab-masks-$w.bin" "target/p496/color-0-$w.bin" "$p4/refinement-post-$w.bin" "$p6/gauss-$w.bin" "$p6/scene-cl.bin"
  foreach ($space in 0,1) {
    foreach ($profile in 0,1,2) { & "$pipe/color_mask_oracle.exe" "$p3/rgb-mask-$space-$profile-$w.bin" }
  }
  & "$pipe/mask_registration_oracle.exe" "$p4/registration-lens-$w.bin"
  & "$cpu/refinement_oracle.exe" "$p4/refinement-post-$w.bin"
  foreach ($mode in 'circle','ellipse','gradient','group','group-full') { & "$cpu/drawn_oracle.exe" "$p3/$mode-$w.bin" }
  & "$cpu/raw_oracle.exe" "target/p496/raw-$w.bin"
  & "$cpu/color_oracle.exe" "target/p496/lab-masks-$w.bin"
  foreach ($space in 0,1,2) { & "$cpu/color_oracle.exe" "target/p496/color-$space-$w.bin" }
  Get-ChildItem $p3 -Filter "*-$w.bin" | Where-Object Name -Match '^(rgb-mask|preview)-' |
    ForEach-Object { & "$cpu/color_oracle.exe" $_.FullName }
}
& "$cpu/ranges_oracle.exe" 'target/p496/ranges.bin'
foreach ($layout in 'raw1','raw1-aligned','raw4') { & "$pipe/raw_blend_oracle.exe" "target/p496/$layout-cl.bin" }
```

To recreate the stroke references, run `capture-drawn.exe 1 <capture> path-outline <libflip.dll>` for the outline and use the `path` and `brush` modes with one worker for the two raster files. For this exact DLL, `capture-drawn.exe <workers> <capture> brush-payload <libflip.dll> 0x199e30` captures the brush coordinates and payload. The flip module is `$dt/install/lib/darktable/plugins/libflip.dll`.

## Speed

Gaussian mask blur at 2048 × 1536, sigma 2.375, i9-13900K and RTX 4090, five warm-ups and 21 timed repetitions per run. GPU elapsed time is submission through completion on resident buffers. Shipped CPU/GPU Gaussian workspaces are reused. Native GPU scratch is reused and dispatch setup is included. Rust CPU uses the public blur operator, including its scratch allocation.

| Implementation | 1-worker run, median ms | 8-worker runs, range of medians in ms |
|---|---:|---:|
| Shipped CPU | 60.643 | 8.869–10.933 |
| Rust CPU | 64.352 | 9.936–10.330 |
| Shipped OpenCL | 1.102 | 1.088–1.098 |
| Vulkan WGSL | 1.002 | 1.013–1.015 |

The 16-invocation scan workgroup reduced the WGSL median from 1.271–1.307 ms with the original 64-invocation layout. The tuned worst median was 6.7% below the fastest shipped OpenCL median and retained the same parity on 3,145,728 samples per run. These measurements cover Gaussian alone. The other new GPU operators and the live history graph have no matched throughput numbers.

```powershell
foreach ($w in 1,8,8,8) {
  $env:LX_THREADS = "$w"
  & "$p6/capture-gaussian_mask.exe" $w "$p6/gauss-bench-$w.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache' bench
  & "$pipe/color_mask_oracle.exe" bench-gauss "$p6/gauss-bench-$w.bin"
}
```

## Remaining

- **Corpus final frames.** Zero edited corpus frame pairs were compared. P7-05's native corpus probe currently emits history snapshots and has no native Fit/full frame or Export comparison endpoint. The GPU graph still needs whole-history graph commits and matched native color/profile/ROI and output policies before several edited corpus photos can be gated against single-thread darktable at both Rust worker settings. See [P7-05](P7-05-result.md).
- **History outside the exposure checkpoint.** The shared CPU stage adapter requires each module to call it after processing, with correct stage ROIs, profiles, and geometry. Native callers for the remaining module stages, temporal cache invalidation at those stages, live detail producer transport, and work-profile gray selection in the live exposure path are missing. Exposure at legacy/custom positions outside the existing checkpoint, automatic deflicker and cross-operation live raster sources also require scheduler or upstream support.
- **Older histories and stroke domains.** Blend records before v14 and form versions before v6 still need oracle-tested migrations. Stored path and brush parity is limited to the captured valid knot cases. Degenerate point counts, additional sharp-corner cases and clone-source placement need separate captures.
- **GPU coverage.** Review and qualify the remaining Lab and display RGB blend operators, matrix-less ICC masks, transformed circle and additional drawn producers, guided feather and detail stages. The existing masks still need a general GPU per-instance history scheduler. Scene perceptual evaluation depends on f64 device support. No tolerances were increased.
- **Port review and speed.** Independent numerical review per [PORTING.md](../PORTING.md) remains open. Rust CPU Gaussian latency trails the fastest shipped CPU measurement. Matching benchmarks for the stored strokes, selectors, and complete edited render require additional capture and timing coverage.

## Proposed STATUS row

| P4-96 | Masks engine | Stored path and brush forms match darktable 5.6.2 sampler and raster fixtures. Current mask histories drive native exposure instances with shared raster references. Scene RGB selectors, profiled RGB parametric masks and Gaussian blur meet the GPU parity gates for the tested domains. Corpus frames, general graph integration and remaining GPU coverage are open. |

## Proposed README text

The native masks engine renders stored circles, ellipses, gradients, Bézier paths, brushes and groups. At the native exposure stage, imported mask histories can combine drawn forms with input and output channel ranges and share a raster mask across exposure instances. GPU operators include Scene RGB blend modes, Lab and matrix-backed RGB parametric masks, identity-transform circles, Gaussian blur, and mask contrast and brightness.
