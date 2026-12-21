# P4-96 masks engine, part 5

Part 5 adds bit-exact full-area and ROI path and brush rasterization from sampled outlines, four resident GPU operations, and shared-mask exposure instances in the live native RAW graph. Normalized path and brush sampling, general mask history wiring, the rest of the GPU operators, and bit-identical corpus frames remain open.

## Delivered

- `lx-blend` rasterizes a sampled path with full-area scan conversion, ROI clipping, border skip markers and feathering. Its brush rasterizer consumes transformed center and border pairs with per-sample hardness and density. Both preserve the shipped single-worker update order.
- `lx-pipe` provides resident Scene RGB Normal blending, Lab parametric masks, identity-transform circle ROI masks, and mask tone refinement. They use single-channel storage for mask planes. The Lab hue path preserves signed axes and handles subnormal channel pairs.
- `GpuPipe::set_native_exposure_layers` installs ordered exposure instances after global exposure at the post-flip, pre-crop checkpoint. Each layer shares one combined coverage plane across its instances. It can upload a registered caller-provided plane or generate an identity circle on the device. Each instance applies its own opacity. The graph checks scale and dimensions at render time, and replacing the RAW source clears the layer bindings.

## Verification

The oracle was the shipped darktable 5.6.2 build at `C:/Dev/LUMINEXIS/spikes/s4_dt_build`. The installed `libdarktable.dll` SHA-256 was `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The separate capture executable and generated data are under `target/p496/part5`. GCC used `target/p496/part5/gcc-tmp` through command-local environment variables. Verification used synthetic mosaics and fixture planes. Source photos and corpus files stayed unread. All GPU runs were offscreen. No command exceeded ten minutes.

- **Stroke rasterization.** Both Rust worker settings matched the shipped one-worker captures on all 8 full-area and 56 ROI cases per shape. Path matched 439,808 full-area and 2,740,336 ROI samples. Brush matched 307,980 full-area and 2,740,336 ROI samples. Regenerated one-worker raster files and the path outline file reproduced the Part 4 bytes. The brush sampler capture includes 88,492 center/control pairs, 88,492 border pairs and 88,492 payload pairs. Its one- and eight-worker captures shared SHA-256 `b90fe929621d90cf4592984e58c1de8e25142ce514508fb3176e204178349326`. As established in Part 4, the shipped eight-worker raster output is scheduling-dependent. The Rust gates for both worker settings use the one-worker raster files.
- **CPU regression.** Two unit tests passed. At each worker count, RAW matched 10,752 blend, 336 mask and 21 display cases. Scene RGB matched 16,918 blend cases. Lab and display RGB matched 5,654 blend cases each. Each of the three spaces matched 726 profile-free previews. Six profile-backed preview configurations each matched 726 cases. Seven RGB mask-profile configurations each matched 1,672 cases. Lab parametric masks matched 1,232 cases. Circle, ellipse and gradient each matched 20 full-area and 140 ROI cases. Groups matched 36 full-area and 146 ROI cases. Registration matched 96 point coordinates and 20,727 raster samples, and refinement matched 84 cases and 531,783 samples. Prepared ranges matched 129 cases and 12,384 coefficients.
- **Live native render.** One offscreen integration test processed a 65 × 53 synthetic Bayer mosaic. The test applied two exposure instances with one shared circle plane at 100% and 50% opacity, then checked display invalidation and replay. All 5,892 zero-coverage and 735 full-coverage RGB comparisons were bit-exact against the analytical reference. All 3,708 feathered RGB comparisons met `1e-5`. Generating the circle on the GPU yielded a maximum difference of `1.7881393e-7` over 13,780 pre-mixer RGBA samples against the uploaded CPU circle. The graph rejected a scale mismatch, and clearing the layers restored the original display bytes without uploading the mosaic again.

### Offscreen GPU parity

RTX 4090 Vulkan. The reference for these four operations is the shipped CPU fixture. Results repeated against both saved worker captures.

| Operation | Cases | Samples | Bit-exact samples | Maximum absolute error |
|---|---:|---:|---:|---:|
| Scene RGB Normal, forward and reverse | 88 | 600,032 | 556,084 | 4.7683716e-7 |
| Lab parametric mask | 1,232 | 2,100,112 | 2,039,385 | 5.364418e-7 |
| Identity-transform circle ROI | 35 | 1,712,710 | 1,624,979 | 1.1622906e-6 |
| Mask tone | 28 | 177,261 | 159,849 | 2.3841858e-7 |

The existing RAW regression also passed against the saved shipped OpenCL captures. Each layout covered 512 blend cases. Maximum absolute errors were `2.3841858e-7` for RAW1, `1.7881393e-7` for aligned RAW1 and `2.3841858e-7` for RAW4. All 15,756 mask samples were exact. The fused aligned check covered four cases and 10,608 samples within `1.1920929e-7`.

### Reproduce

Run from the worktree root in PowerShell. The cross-operation regressions reuse the saved Part 1–4 synthetic fixtures. For the exact DLL identified above, `nm` reports `_brush_get_pts_border` at `0x1fd759e30` and `objdump -p` reports an image base of `0x1fd5c0000`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$plugins = "$dt/install/lib/darktable/plugins"
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
$p4 = 'target/p496/part4'
$p5 = 'target/p496/part5'
& C:/msys64/ucrt64/bin/python.exe ports/lx-blend/oracle/build.py $dt $p5 drawn
foreach ($mode in 'path','brush','path-outline') {
  & "$p5/capture-drawn.exe" 1 "$p5/$mode-1.bin" $mode "$plugins/libflip.dll"
}

$env:CARGO_TARGET_DIR = "$PWD/target/p496/rust"
cargo test --offline --release --manifest-path ports/lx-blend/Cargo.toml
cargo build --offline --release --manifest-path ports/lx-blend/Cargo.toml --examples
$cpu = "$env:CARGO_TARGET_DIR/release/examples"
$env:CARGO_TARGET_DIR = "$PWD/target/p496/pipe"
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example color_mask_oracle --example raw_blend_oracle --example mask_registration_oracle
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test native_mask_layers -- --nocapture
$pipe = "$env:CARGO_TARGET_DIR/release/examples"

foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  & "$p5/capture-drawn.exe" $w "$p5/brush-payload-$w.bin" brush-payload "$plugins/libflip.dll" 0x199e30
  & "$cpu/stroke_oracle.exe" "$p5/path-outline-1.bin" "$p5/path-1.bin"
  & "$cpu/stroke_oracle.exe" "$p5/brush-payload-$w.bin" "$p5/brush-1.bin"
  & "$pipe/color_mask_oracle.exe" "target/p496/part3/circle-$w.bin" "target/p496/lab-masks-$w.bin" "target/p496/color-0-$w.bin" "$p4/refinement-post-$w.bin"
  & "$pipe/mask_registration_oracle.exe" "$p4/registration-lens-$w.bin"
  & "$cpu/refinement_oracle.exe" "$p4/refinement-post-$w.bin"
  foreach ($mode in 'circle','ellipse','gradient','group','group-full') {
    & "$cpu/drawn_oracle.exe" "target/p496/part3/$mode-$w.bin"
  }
  & "$cpu/raw_oracle.exe" "target/p496/raw-$w.bin"
  & "$cpu/color_oracle.exe" "target/p496/lab-masks-$w.bin"
  foreach ($space in 0,1,2) { & "$cpu/color_oracle.exe" "target/p496/color-$space-$w.bin" }
  Get-ChildItem target/p496/part3 -Filter "*-$w.bin" |
    Where-Object Name -Match '^(rgb-mask|preview)-' |
    ForEach-Object { & "$cpu/color_oracle.exe" $_.FullName }
}
& "$cpu/ranges_oracle.exe" 'target/p496/ranges.bin'
foreach ($layout in 'raw1','raw1-aligned','raw4') {
  & "$pipe/raw_blend_oracle.exe" "target/p496/$layout-cl.bin"
}
```

## Speed

2048 × 1536, i9-13900K and RTX 4090, five warm-ups and 21 timed iterations per round. GPU timings include submission through completion on resident buffers. Darktable uses the CPU producer for drawn shapes in its OpenCL blend pipeline. The circle benchmark covers the identity-transform producer alone. RAW uses an inverted mask at 73.759% opacity and one Normal blend per submission. Ranges span three round medians.

| Operation | Path | Median ms |
|---|---|---:|
| Circle ROI | Shipped CPU, 1 worker | 4.895 |
| Circle ROI | Shipped CPU, 8 workers | 1.947 |
| Circle ROI | Rust CPU, 1 worker | 7.664 |
| Circle ROI | Rust CPU, 8 workers | 1.994 |
| Circle ROI | Vulkan WGSL | 0.090 (0.084–0.103) |
| RAW mask and Normal | Shipped OpenCL | 0.069 (0.061–0.081) |
| RAW mask and Normal | Vulkan fused WGSL with reused binding | 0.060 (0.060–0.070) |

The resident circle was faster than the best shipped circle producer in these runs. Fused RAW was faster than shipped OpenCL in two of three matched rounds. CPU circle speed remains behind the shipped CPU at each worker count in this run.

```powershell
foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  & "$p5/capture-drawn.exe" $w unused bench-circle
  & "$cpu/drawn_oracle.exe" bench-circle
}
foreach ($round in 1..3) {
  & 'target/p496/capture-raw.exe' opencl "$p5/raw-bench.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache' bench
  & "$pipe/raw_blend_oracle.exe" "$p5/raw-bench.bin" bench-fused
  & "$pipe/color_mask_oracle.exe" bench-circle
}
```

## Remaining

- **Path and brush from stored forms.** The Rust rasterizers start at sampled geometry. Normalized knots still need the native adaptive Bézier subdivision, border construction, path self-intersection skip generation, and brush cap and stamp sampling. The captured coordinate and payload pairs provide the exact stage comparator.
- **GPU operator coverage.** The remaining blend selectors and RGB profile-backed parametric masks need WGSL channel math and shipped OpenCL fixtures. Ellipse, gradient, path and brush need device producers, and transformed circles need registered inverse point traversal. Guided feather, Gaussian blur and details need resident kernels and fixtures for the intermediate planes. Measured speed comparisons for those stages and the complete chains remain open.
- **General live graph and corpus frames.** Exposure layers accept existing coverage planes and identity circles. The native graph still needs history-to-layer compilation and per-instance blend settings across modules, including live input/output parametric evaluation, drawn and parametric combination, details publication, and transport through geometry and tile overlap. Bit-identical corpus validation requires those paths plus edited single-worker histories and matched native preview and export runs. No corpus frame comparisons were run.
- **Legacy data and review.** Blend and form migrations still need shipped conversion fixtures. The independent numerical review in [PORTING.md](../PORTING.md) remains open. The source trace is indexed in [blend-masks.md](../ports/blend-masks.md).

## Proposed STATUS row

| P4-96 | Masks engine | CPU path and brush rasterization from sampled outlines matches the single-worker darktable 5.6.2 reference. WGSL Scene RGB Normal, Lab parametric masks, identity circle ROI and mask tone meet the 1e-5 gate. The native RAW graph supports shared-mask exposure instances. Stored-form stroke sampling, additional GPU operators, general history integration and bit-identical corpus frames remain open. |

## Proposed README text

The native masks engine supports CPU blending, parametric ranges, drawn shapes, mask groups, raster reuse and refinement. Sampled path and brush outlines can be rasterized at full size or over a tile. The native RAW exposure stage can apply several exposure instances with one shared mask. Circle masks, Lab parametric masks, scene RGB Normal blending, and mask contrast and brightness have GPU implementations.

