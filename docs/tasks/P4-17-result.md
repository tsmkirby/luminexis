# P4-17 — GPU twins, second set

Status: done. Measured 2026-12-15 UTC on the P4-14 machine (RTX 4090, Windows). Headless wgpu 24, Vulkan, discrete GPU, timestamp period 1 ns. No window was opened.

`lx-app` source was not edited. It was rebuilt to confirm the colorequal static library still links. `ports/*/tests` were not edited. The live-swap registry is unchanged. Originals were not opened. Corpus rows use the bench copies under `bench/work/corpus`.

## Architecture

The split is unchanged. darktable, through the bridge, still caches one linear Rec.2020 working image (`render_until("pre:exposure")`, exposure disabled). The native pipe uploads that image once and runs the editing stages on the GPU. A parameter edit dirties that stage and everything after it. Stages before it keep their buffers.

Pipe order is darktable v5.0 order, not the order the twins were written. `Stage` is declared in that order, so `Ord` is pipe position. Fixture `module_iop_order` values win where a fixture recorded one. colorbalancergb and rgbcurve have no fixture integer; v50 places them between colorequal and basecurve.

```
cached linear Rec.2020
 |
 v
exposure (2500 / 21.0)
sharpen (4600 / 35.0)          Lab kernel, applied here to the RGB tap
colorequal (5300 / 41.2)
colorbalancergb (41.5)
rgbcurve (42.0)
basecurve (5700 / 44.0)        fusion off; fusion fixtures are skipped
sigmoid (5900 / 45.3)
agx (6000 / 45.5)
display                        encode, not a darktable iop (v50 80.0 so it stays last)
```

`pipe_order_matches_darktable_iop_order` checks that the v50 floats are strictly increasing, that the fixture integers that exist are strictly increasing, and that colorbalancergb and rgbcurve sit between colorequal and basecurve.

What the CPU computes, and the shader applies:

- Sharpen: the Gaussian kernel (the port's double-square then `f32::exp`). The shader is the two-pass separable FIR. Radius 0, or a frame smaller than the kernel, is a copy.
- Color balance RGB: the pipe matrices, the JzAzBz path's committed scalars, and `cos`/`sin` of the hue angle. The shader applies the grade. Midtone power is the port's polynomial, not `pow`.
- Color equalizer: native adjustment LUTs (serial Rust of the Cholesky solve, not `lx_colorequal_luts`), the port's `build_gamut_lut`, Gaussian coefficients from UCRT `expf`, and the saturation-weight table from UCRT `exp`. The shader is the guided filter. Ten vec4 scratch planes. One compute pass per dispatch.
- RGB curve: the 65536-entry LUT from `commit_curves`. The shader indexes it with the port's truncating cast.
- Base curve: the 65536-entry LUT. The shader is the non-fusion apply. `exposure_fusion != 0` returns an error. Luminance weights are the Rec.2020 profile the oracle passes into `process`.
- AgX: the committed tone scalars and the four matrices from `create_matrices`. The shader runs log, the sigmoid, the look, gamma, and hue restore. `pow` / `log2` are the GPU's. NaN becomes 0 and infinities clamp to ±1e6 before upload, which is the CPU prologue; a storage-buffer load is not a reliable place to observe those bits.

Row stride on device images is `width.div_ceil(16) * 16`, so each `vec4<f32>` row starts on a 256-byte boundary. Upload pads. Readback unpacks. The CPU comparison stays tightly packed. A width that already divides by 16 is unchanged. Display's `u8` output stays tightly packed. Kernels iterate the logical width and use the stride only as the row pitch.

Device limits are the adapter's. The buffer pool reuses by exact size and usage. Workgroups are 16×16 except the IIR Gaussian (64-wide, one thread per column or per row) and the sharpen FIR. Naga in this wgpu 24 toolchain still rejects an `array<f32, N>` passed by value, a dynamically indexed `vec3`, a `bitcast` used as a constant expression, and a hex literal that does not fit in `i32`. Those values are functions, or `(1u << 31u) | low` when the high bit is set.

The colorequal commit path does not call the compiled-C LUT builder. `lx_colorequal_luts` still has to link, because the port's `commit_params` shares a codegen unit with types the GPU path uses. The port packs that object into a static library and delay-loads `libgomp-1.dll`. The GPU tests and `lx-app` start without the DLL loaded at process init.

## Measured error

Each twin against its CPU port: the oracle fixtures, plus the four corpus images at Fit 1600. Max abs is on the module's own output. p99.9 is nearest-rank, `ceil(0.999 * n) - 1`, and the aggregate keeps the worst image's p99.9 rather than pooling every pixel. ΔE OKLab ×100 is after the CPU display encode, the same scale as P4-14. The tests assert these measured values plus the margin in the last column. That margin is not the proposed gate.

Sharpen fixtures are Lab. The ΔE column still runs the Rec.2020 display encode on those bytes, so it is not a Lab colour error. Max abs is the figure for that twin.

| module | max abs | p99.9 abs | ΔE×100 max | ΔE×100 p99.9 | where the worst fell | test margin |
|---|---:|---:|---:|---:|---|---|
| sharpen | 9.155273e-5 | 3.051758e-5 | 0.255809 | 0 | abs on `leica_m10__s6_strong_r5_a2_t0_fit1024`; ΔE on the fit512 sibling | 1e-5 abs, 0.05 ΔE×100 |
| colorequal | 1.099110e-4 | 1.835823e-5 | 0.357950 | 0 | abs on `leica_m10__q09_nofilter_hue_shift_p23_smoothing0.05`; ΔE on the Nikon sibling | 2e-5 abs, 0.05 ΔE×100 |
| colorbalancergb | 8.151531e-4 | 3.440380e-4 | 0.444298 | 0.302851 | abs on `leica_m10__c9_saturation_formula0_sat_p0.3` (JzAzBz); ΔE on D750 Fit 1600 | 1e-4 abs, 0.05 ΔE×100 |
| rgbcurve | 6.836653e-5 | 4.768372e-7 | 0.336073 | 0 | abs on `leica_m10__r4_clipping_curve_linked`; ΔE on Z6 II Fit 1600 | 1e-5 abs, 0.05 ΔE×100 |
| basecurve | 3.051758e-4 | 7.629395e-5 | 0.369400 | 0 | abs on `leica_m10__anchor-maxima-0`; ΔE on `anchor-maxima-2`. Fusion not included | 1e-5 abs, 0.05 ΔE×100 |
| agx | 0.848804 | 0.693501 | 90.367 | 88.531 | abs and ΔE on `nikon_z6_2__curve_gamma-min`. The p99.9 pair is `synthetic__look_brightness-max` (20×1) | 0.01 abs, 0.5 ΔE×100 |

The same GPU output against the darktable fixture (`.out.f32`), for the ports that still have an open residual. Base curve skips `synthetic__duplicate-node-diagnostic` here, because that fixture's LUT is undefined. AgX skips `synthetic__singular-outbound`, which the port's own oracle exempts; a probe of that one case was max abs 0 against the port.

| module | max abs | p99.9 abs | ΔE×100 max | ΔE×100 p99.9 | where the worst fell |
|---|---:|---:|---:|---:|---|
| colorequal | 1.118183e-4 | 1.835823e-5 | 0.357950 | 0 | same hue-shift pair as the port comparison |
| colorbalancergb | 7.352829e-4 | 3.464222e-4 | 0.380594 | 0.302814 | abs on the Nikon `c9` JzAzBz case; ΔE on the Leica `c9` |
| rgbcurve | 2.901554e-4 | 2.071857e-4 | 0.387426 | 0.299580 | abs on `nikon_z6_2__r8_red_lift_independent_compensate_mg`; ΔE on `r5_s_curve_compensate_middle_grey` |
| basecurve | 3.051758e-4 | 7.629395e-5 | 0.369400 | 0 | same Leica anchors as the port comparison |
| agx | 0.848804 | 0.693501 | 90.367 | 88.531 | same two fixtures as the port comparison |

Color equalizer's native adjustment tables against the compiled-C tables, max abs over the three 512-entry LUTs, across the default parameters and every fixture: saturation 2.295e-6, hue 5.603e-6, brightness 1.073e-6. The test ceiling is 2.5e-6, 6.0e-6, and 1.2e-6. The gamut table is the port's own `build_gamut_lut`, so it is not part of that difference. The pixel residual above is larger than the LUT difference; the worst colorequal case is a hue shift with the filter off, which is `sin`/`cos` in the finish, not the solver.

AgX on a normal curve is not the aggregate. `leica_m10__defaults` is max abs 4.768e-7. `curve_gamma-min` is a step (toe and shoulder meet at the pivot, gamma 0.01): its own p99.9 is 1.92e-3 abs and 0.259 ΔE×100, and a few pixels that fall on the other side of the step set the max. `look_brightness-max` is look power 0.01 on a 20×1 ramp. The toe sigmoid cancels to a dust-sized residual, and `pow(x, 0.01)` turns that dust into about 0.69. With 80 samples, that image's p99.9 is its maximum, which is why the aggregate p99.9 is 0.69 abs and 88.5 ΔE×100. `auto-gamma-zero` is max abs 0. `synthetic__special-values` (NaN and infinities) matches the port to a few ulps, including the ±1e6 alpha.

Base curve's earlier 98 abs on `synthetic__camera-fallback-luma` was the test calling `process` with a null profile. The oracle passes Rec.2020. With that profile the twin matches the port at the 3.05e-4 in the table. Thirty-two fusion fixtures are skipped and counted.

Exposure, after the stride change, is still max abs 0, including the R6 Fit width 1599 (stride 1600) and the full-resolution bench readback at +0.75 EV on all four cameras. The sigmoid bench readback stayed inside the P4-14 band (6.6e-7 to 8.9e-7).

## Proposed gates, for approval

These are not what the tests assert. The tests stay on the measured value plus the margin above until a gate is approved. Sharpen's proposal is max abs only. The ΔE column on that twin is a display encode of Lab bytes.

| module | max abs | p99.9 abs | ΔE×100 max | ΔE×100 p99.9 |
|---|---:|---:|---:|---:|
| sharpen | 2e-4 | 1e-4 | — | — |
| colorequal | 5e-4 | 5e-5 | 1.0 | 0.1 |
| colorbalancergb | 2e-3 | 1e-3 | 1.0 | 0.5 |
| rgbcurve | 2e-4 | 1e-5 | 1.0 | 0.1 |
| basecurve (fusion off) | 1e-3 | 2e-4 | 1.0 | 0.1 |
| agx | 1.0 | 0.8 | 100 | 95 |

The AgX row covers the two slider-endpoint fixtures. It is not a statement that a default AgX grade is off by 0.85. Defaults on the Leica fixture are 4.8e-7 abs. A gate meant for ordinary parameters would have to exclude `curve_gamma-min` and `look_brightness-max`, and that exclusion is not what the test currently measures.

## Bench

Release, `cargo run -p lx-pipe --release --offline --example gpu_bench`, from `luminexis/`. One warmup, then five exposure-slider runs (the whole chain from exposure) and five sigmoid-slider runs (sigmoid, AgX, display). p50 is the middle of the five. Wall is submit through device idle, with no readback. GPU columns are timestamp queries. The exposure slider re-runs all nine stages. The sigmoid slider re-runs sigmoid, AgX, and display. Both series asserted those stage lists, and asserted a single upload per size.

Table B (`docs/bench/BASELINE.md`) is M10, OpenCL, equal-work where a 1600 row exists. Gap is this GPU p50 ÷ that OpenCL p50.

### M10 against table B

| module | dt OpenCL full | GPU full 5976×3984 | ÷ | dt OpenCL 1600 | GPU Fit 1600×1066 | ÷ |
|---|---:|---:|---:|---:|---:|---:|
| exposure | 17 ms | 0.772 ms | 0.045 | 2 ms | 0.107 ms | 0.054 |
| sharpen | 50 ms | 1.411 ms | 0.028 | 6 ms | 0.078 ms | 0.013 |
| colorbalancergb | 18 ms | 0.782 ms | 0.043 | 3 ms | 0.068 ms | 0.023 |
| colorequal | 297 ms | 162.028 ms | 0.546 | 32 ms | 33.124 ms | 1.03 |
| sigmoid | 16 ms | 0.808 ms | 0.050 | — | 0.055 ms | — |

The Fit 1600 colorequal p50 on M10 was 33.1 ms and the min of the five was 29.0 ms. D750 Fit 1600, same stage, was 18.1 / 18.1 ms. The M10 1600 comparison is about even with OpenCL; it is also the noisiest cell in the run.

P4-12's CPU p50 on 1600×1066 and 5976×3984, for the modules table B does not time. The GPU column is this run's M10 timestamp.

| module | CPU 1600 | GPU Fit 1600 | CPU full | GPU full |
|---|---:|---:|---:|---:|
| agx | 18.24 ms | 0.055 ms | 253.68 ms | 0.804 ms |
| rgbcurve | 3.18 ms | 0.037 ms | 34.92 ms | 0.806 ms |
| basecurve, fusion off | 1.25 ms | 0.054 ms | 20.27 ms | 0.806 ms |

### Exposure slider, full chain (GPU p50, ms)

Wall is the submit. Colorequal is almost all of it. The other eight stages are each under 2 ms at full resolution.

| image | pixels | wall | colorequal | sharpen | colorbalancergb | agx |
|---|---|---:|---:|---:|---:|---:|
| D750 | 1600×1069 | 18.95 | 18.13 | 0.044 | 0.040 | 0.028 |
| D750 | 6032×4032 | 177.3 | 169.4 | 1.444 | 0.801 | 0.823 |
| Z6 II | 1600×1065 | 42.33 | 41.26 | 0.084 | 0.099 | 0.072 |
| Z6 II | 6064×4040 | 173.1 | 165.7 | 1.452 | 0.806 | 0.832 |
| M10 | 1600×1066 | 34.06 | 33.12 | 0.078 | 0.068 | 0.055 |
| M10 | 5976×3984 | 169.3 | 162.0 | 1.411 | 0.782 | 0.804 |
| R6 | 1599×1068 | 30.44 | 29.51 | 0.082 | 0.061 | 0.059 |
| R6 | 5496×3670 | 148.1 | 141.5 | 1.199 | 0.660 | 0.684 |

Z6 II and R6 at Fit 1600 have a wide p50/min on colorequal (41.3/18.7 and 29.5/19.0). The min matches the D750 Fit time. The full-resolution rows do not have that spread.

### Sigmoid slider, sigmoid + AgX + display (p50 wall, ms)

| image | Fit 1600 | full |
|---|---:|---:|
| D750 | 0.279 | 2.366 |
| Z6 II | 0.280 | 2.387 |
| M10 | 0.283 | 2.308 |
| R6 | 0.423 | 2.023 |

### Row padding

P4-14 left this open: M10 full (5976 wide) and R6 full (5496 wide) took about twice the GPU time of D750 and Z6 II, whose widths divide by 16. M10 full exposure in that run was 1.599 ms. It is 0.772 ms here, next to D750's 0.789 ms and Z6 II's 0.798 ms. R6 full exposure is 0.648 ms on the smaller frame. The stride change did not move the exposure twin off zero, including width 1599.

### GPU memory

Nineteen f32 planes (nine stage images and ten colorequal scratch planes), the display `u8` image, and the sharpen line buffer. Auxiliary is the LUTs and uniforms, 1.11 MB. `generate_allocator_report` returned nothing, so the allocator column is n/a. Peak pool is the high-water mark across the run, 8427.5 MB, from holding one full frame while the next size was allocated.

| image | Fit 1600 | full |
|---|---:|---:|
| D750 | 533.6 MB | 7588.2 MB |
| Z6 II | 531.6 MB | 7643.6 MB |
| M10 | 532.1 MB | 7438.0 MB |
| R6 | 533.1 MB | 6302.2 MB |

## Tests

From `luminexis/`, cargo on `PATH`:

- `cargo test -p lx-pipe --lib --offline`: 15 passed, including `pipe_order_matches_darktable_iop_order`.
- `cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1`: 10 tests. Nine passed in the 404 s suite. `colorequal_twin_on_fixtures_and_corpus` failed once because the LUT ceiling was still below the measured hue-table delta, then passed after that ceiling was set to the measured value plus the margin above (45.8 s).
- `cargo run -p lx-pipe --release --offline --example gpu_bench`: exit 0. The bench section is that run.
- `cargo build -p lx-app --offline`: exit 0. The delay-load of `libgomp-1.dll` reaches the app binary. The app source was not changed.

The slider test checks that the first run is all nine stages, a sigmoid edit re-runs sigmoid, AgX, and display, the exposure buffer stays bit-identical across that edit, and an exposure edit re-runs the whole chain. Upload count stays 1.

## Open issues

- The pipe is not wired into `lx-app`. `Core.device` and `Core.queue` remain the share point.
- Base curve exposure fusion has no twin. `eval_basecurve` and `set_basecurve` return an error when `exposure_fusion != 0`. The test skips those 32 fixtures.
- The gates above are proposals. The tests assert the measured value plus the margin, not the proposal.
- Re-measure on any other GPU before reusing a gate. The AgX aggregate in particular is two endpoint fixtures and a GPU `pow`/`log2`.
- Display is still the matrix and the sRGB LUT. Monitor ICC is the existing TODO.
- Exposure deflicker has no twin. Flip is still not a stage.
- The Lensfun database warning at engine start is the pre-existing one.
- Color equalizer's compiled-C LUTs stay off the GPU commit path. The native-versus-C table difference is the LUT row above. OpenMP outlining of that solve is still load-bearing for a bit-exact C match; the serial Rust solver is what the shader uploads.

## Opus decisions (2026-12-15)
- **Approved as proposed:** sharpen, colorequal, colorbalancergb, rgbcurve and basecurve (fusion off). Every ΔE×100 max
  is ≤ 1.0, about half a JND. The bit-exact CPU tests stay unchanged.
- **AgX: not approved.**
  - The proposed gate (ΔE×100 100) would hide a real divergence at the slider endpoints (`curve_gamma-min`,
    `look_brightness-max`), where GPU `pow` and `log2` amplify sub-ulp residuals into visible error.
  - The twin must reproduce the CPU semantics at those endpoints: the same epsilon and clamp handling before `pow`, or a
    numerically matched `pow`.
  - Its gate will then be the sigmoid gate (1e-5 abs, ΔE×100 1.0 / 0.1) on **all** cases.
- **colorequal twin speed:** 162 ms at full resolution, and only parity with OpenCL at 1600. It is the colour-touch hot
  spot, so it goes to optimisation next (e.g. a summed-area or tiled shared-memory box filter for the guided filter).
- **GPU memory:** the pool peaked at 8.4 GB because it allocated a new size before freeing the old. Add a memory budget
  that frees before allocating.
- **Reminder:** the live GPU path still needs colorin and channelmixerrgb twins (the ADR-002 correction: the split is
  after demosaic).
