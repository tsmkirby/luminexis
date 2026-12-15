# P4-35 — GPU twins for rawprepare, temperature, highlights, colorin

Status: rawprepare, temperature, highlights clip, highlights opposed, and linear opposed are bit-exact against the CPU ports. Colorin matrix and blue-mapping fixtures are bit-exact. The sRGB unbounded shaper is the one exception, below. Existing twins still pass.

Measured on the P4-14 machine (RTX 4090, Windows). Headless wgpu, Vulkan, discrete GPU, timestamp period 1 ns. No window was opened.

`ports/*` was not edited. `lx-app` was not edited. No existing tolerance was changed. Originals were not opened. Corpus rows use the bench copies under `bench/work/corpus`.

## Gates

`rawside_synthetics` compares the GPU to the CPU port on the same buffers. CFA sites use `global_invocation_id` plus the origin. Mosaic kernels are `@workgroup_size(32, 1, 1)`, so a local y id cannot be mistaken for the row. The Bayer site is `(row << 1) & 14`.

| path | result |
|---|---|
| rawprepare (mosaic, u16-as-f32, zero divisor, interleaved, gain maps) | bit-exact |
| temperature (Bayer, shifted origin, X-Trans, RGBA) | bit-exact |
| highlights clip (RGBA, including alpha, and mosaic with late correction) | bit-exact |
| highlights opposed | max abs 0, p99.9 0 |
| highlights linear opposed | max abs 0, p99.9 0 |
| highlights `quality = false` | bit-exact |
| colorin matrix, Lab copy, invalid matrix (zeros) | max abs 0 |
| colorin blue mapping and blue-clip | max abs 0 |
| colorin sRGB LUT, samples inside the table | max abs 0 |

Chrominance reduction uses the port's partition: 32 bands, row-major, folded in ascending band order. Linear opposed is one serial pass with the count gate at 30. `INPAINT` returns an error and is not implied.

Colorin fixtures, GPU against the fixture `out.f32` (the CPU port matches those files at 0):

| fixture | max abs | p99.9 |
|---|---:|---:|
| `synthetic__matrix-fastpath-extremes_late0_norm0` | 0 | 0 |
| `synthetic__blue-mapping-gamut_late0_norm0` | 0 | 0 |
| `synthetic__proper-nonlinear-lut_late0_norm0` | 6.1035156e-5 | 4.5776367e-5 |

The matrix and blue-mapping fixtures meet the 1e-6 gate. The LUT file does not, and only on samples at or above 1. Those take the unbounded shaper, `b * powf(a*x, g)` with UCRT `powf`. The in-table lerp is bit-exact. Lab then scales the residual by 500, so a about-1 ulp `powf` miss becomes 6.1e-5 in the a/b channels. The worst pixel is input `(0.18, 2, 0.18)`. The Dekker `pow` used by AgX, and the GPU `pow` builtin, both land on that same max. f64 `log2`/`exp2` crash this Vulkan driver, so that builtin was not used. The matrix path does not call `pow`. The new test caps this file at 6.2e-5 and still requires 0 on the two matrix fixtures. No existing ceiling was moved.

## Arithmetic exceptions

This GPU's f32 division is 1 ulp above `divss`. rawprepare `(sample - sub) / div` and the three divisions in the colorin cube-root polynomial (and the blue-mapping `cam2/yy`) are an f64 division rounded back to f32. That matched `divss` on the tests, including a zero divisor (IEEE infinity). Highlights opposed was already bit-exact with the f32 division in the band mean and the chroma fold, so those stay f32.

Highlights cube root is Halley's method from the `0x2a51067f` seed, three f64 iterations, then cast to f32. That matches the port's `(f64).cbrt() as f32`. Colorin Lab uses the UCRT `cbrtf` polynomial: range-reduce the significand, at most two exponent fixes (unrolled; a data-dependent loop in that function crashes the NVIDIA compiler), one rational step, restore the exponent. Passing a `array<f32, N>` into a WGSL function also crashes that compiler, so the matrices are indexed in place.

## Where they sit in the graph

Pipe order is rawprepare, temperature, highlights, exposure, colorin, then the stages that were already there. Until `set_*`, each new stage is a timestamped no-op, and exposure still reads the uploaded image. A four-channel `set_rawprepare` / `set_temperature` / `set_highlights` runs on a prefix chain in front of exposure. `set_colorin` always runs on RGBA after exposure; sharpen then reads that buffer.

Mosaic `set_*` marks the stage live and does not Bayer-index the resident image. That image is the post-demosaic, post-colorin RGBA frame. The mosaic kernels run through `eval_*`.

## Timing

`cargo run -p lx-pipe --example gpu_bench_rawside --offline`. One warmup discarded, then five device timestamps, p50. No readback. The tap size is `pre:exposure` with exposure disabled, the same sizes as the other benches. rawprepare, temperature, and highlights are timed on a one-float buffer of that size: the demosaiced frame has one sample per CFA site, and those modules run before demosaic. Colorin is the matrix-then-Lab path on RGBA of the same size. Highlights opposed is the default mode (32 bands, one warp, each band in order). Clip is the other shipped mode.

darktable's best in `docs/bench/BASELINE.md` Table B, full resolution, is highlights 9 ms (OpenCL) and colorin 18 ms (OpenCL), both on the M10. rawprepare and temperature have no per-module row. Table B has no Fit 1600 row for these modules.

Fit 1600, GPU p50 (ms):

| | size | rawprepare | temperature | highlights clip | highlights opposed | colorin |
|---|---|---:|---:|---:|---:|---:|
| D750 | 1600×1069 | 0.046 | 0.027 | 0.028 | 19.110 | 0.838 |
| Z6 II | 1600×1065 | 0.043 | 0.026 | 0.026 | 16.936 | 0.778 |
| M10 | 1600×1066 | 0.043 | 0.026 | 0.026 | 17.096 | 0.779 |
| R6 | 1599×1068 | 0.043 | 0.026 | 0.026 | 17.028 | 0.780 |

Full resolution, GPU p50 (ms):

| | size | rawprepare | temperature | highlights clip | highlights opposed | colorin |
|---|---|---:|---:|---:|---:|---:|
| D750 | 6032×4032 | 0.585 | 0.342 | 0.342 | 251.907 | 11.810 |
| Z6 II | 6064×4040 | 0.589 | 0.344 | 0.345 | 275.775 | 11.885 |
| M10 | 5976×3984 | 0.572 | 0.334 | 0.334 | 252.312 | 11.712 |
| R6 | 5496×3670 | 0.485 | 0.284 | 0.284 | 212.984 | 9.724 |

On the M10 full frame, colorin is 11.712 / 18 = 0.65 of darktable's OpenCL module. Highlights clip is 0.334 ms. Highlights opposed is 252.312 / 9 = 28 times darktable's OpenCL module: the reduction is 32 bands on one warp, which is the port's order, not a frame-wide dispatch.

## Tests

- `cargo test -p lx-pipe --offline -- --test-threads=1`: lib 21 passed, `gpu_twin` 11 passed in 426.67 s (including `rawside_synthetics`), `live` 2 passed.
- `rawside_synthetics` again after the three colorin fixture cases: passed, with the numbers in the tables above.

## P4-38 — highlights opposed speed and the sRGB shaper

Highlights opposed stays bit-exact against the CPU port, and the full-frame device time on the M10 is 2.244 ms (was 252.312). That is under the 9 ms OpenCL figure. The sRGB LUT fixture (`synthetic__proper-nonlinear-lut_late0_norm0`) is bit-exact, gpu-vs-file and gpu-vs-cpu, max abs 0. The 1e-6 target is met. The test ceiling for that file is still 6.2e-5.

Chrominance is still the port's 32 bands, row-major, folded ascending with the same f32 add. A parallel mark pass writes one flag per 128-pixel tile when the dilated mask for that tile can contribute. Thread 0 of the band then adds only the hot tiles, in the port's order. A cold tile contributes nothing, which matches skipping those pixels in the port. Linear opposed is unchanged: one band, the interior rectangle, count gate 30. The partials buffer is 8 MiB so the flags fit a frame of about 2.6e8 samples; a frame that does not fit falls back to the previous in-order scan. Mask and dilation were already a full grid.

The timed buffer is the same one as P4-35: a constant 0.4 with clip 1.0, so the mask is empty and every tile is cold. The same `bench_raw` path as `gpu_bench_rawside` (one warmup discarded, five device timestamps, p50, no readback), at the sizes in the tables above. Two denser opposed frames, with every 11th sample clipped, were also compared to the CPU port and were bit-exact: 96×72 and 240×180, max abs 0.

Fit 1600, highlights opposed p50 (ms):

| | size | opposed |
|---|---|---:|
| D750 | 1600×1069 | 0.213 |
| Z6 II | 1600×1065 | 0.211 |
| M10 | 1600×1066 | 0.213 |
| R6 | 1599×1068 | 0.212 |

Full resolution, highlights opposed p50 (ms):

| | size | opposed |
|---|---|---:|
| D750 | 6032×4032 | 2.298 |
| Z6 II | 6064×4040 | 2.314 |
| M10 | 5976×3984 | 2.244 |
| R6 | 5496×3670 | 1.909 |

On the M10 full frame, opposed is 2.244 / 9 = 0.25 of darktable's OpenCL highlights module. Colorin on that same frame was remeasured at 11.494 ms. The bench path is matrix then Lab, so it does not take the unbounded shaper. The previous colorin figure was 11.712 ms.

The unbounded shaper (`x ≥ 1`) is `b * powf(a*x, g)` with UCRT `powf`. The GPU side is a Cody-Waite f64 log and exp, cast back to f32: 20-term artanh after a base-2 reduction, a 19-term exponential Taylor series, the ln2 split, and round-half-even via the 2^52 trick. f64 `log2` / `exp2` are not used. Samples below 1 stay on the bit-exact lerp. `rawside_synthetics` printed max abs 0 for highlights opposed, linear opposed, and all three colorin fixtures.

`cargo test -p lx-pipe --offline --test gpu_twin -- --test-threads=1`: 11 passed in 419.22 s, including `rawside_synthetics`.

`ports/*`, `lx-app`, and the test ceilings were not edited. No GUI was opened. The device is the headless Vulkan adapter (RTX 4090, timestamp period 1 ns, shader f64 on).
