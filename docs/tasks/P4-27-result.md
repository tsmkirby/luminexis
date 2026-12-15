# P4-27 — AgX under 1 ms, frame under 2.5 GB

Status: the sigmoid gate still holds with margin 0. AgX is under 0.1 ms at Fit 1600 and under 1 ms at full resolution on every corpus camera. The full-resolution pool peak is 2366.2 MB (Z6 II), under 2.5 GB.

Measured on the P4-14 machine (RTX 4090, Windows). Headless wgpu, Vulkan, discrete GPU, timestamp period 1 ns. No window was opened.

`ports/*` was not edited. `lx-app` was not edited. No tolerance was changed. Originals were not opened. Corpus rows use the bench copies under `bench/work/corpus`.

## AgX

Direction 2 from the task. Two pipelines, chosen once per frame from the committed parameters, not from pixel values. A LUT was not required.

- Ordinary parameters use `agx_fast.wgsl`: the GPU's f32 `log2` and `pow`, with the identities the CPU port has (`look_power == 1` is the value itself, gamma 1 and exponent 0/1 likewise). No f64, no workgroup atomics.
- The P4-23 f64 series shader stays the precise pipeline. It is selected when the curve needs a convex toe or a concave shoulder, when gamma is below 1 or above 3, when the absolute look slope or saturation is above 2, or when a tuned look has power below 0.5 or above 2. Defaults, and the bench, stay on the fast pipeline.

The sigmoid gate is what `agx_twin_on_fixtures_and_corpus` asserts, against the CPU port and against darktable, with margin 0:

| | max abs | p99.9 abs | ΔE×100 max | ΔE×100 p99.9 |
|---|---:|---:|---:|---:|
| gate | 1e-5 | 1e-5 | 1.0 | 0.1 |
| measured aggregate | 5.781651e-6 | 3.814697e-6 | 0.5553 | 0 |
| vs darktable | 5.781651e-6 | 3.814697e-6 | 0.5316 | 0 |

The worst absolute error is still `leica_m10__curve_gamma-max`, on the precise pipeline, the same sample as P4-23. The worst ΔE×100 is the fast pipeline on corpus `d750` (0.5553). Against darktable the worst ΔE×100 is `nikon_z6_2__curve_contrast_around_pivot-max` (0.5316). P4-23's worst ΔE×100 was 0.4465. `synthetic__singular-outbound` stays out of the aggregate.

Release `gpu_bench`, one warmup then five runs, GPU timestamp p50. The colour-touch series is the one P4-23 tabulated. The sigmoid-slider series matches it to a few microseconds.

| image | Fit 1600 AgX, P4-23 | Fit 1600 AgX | full AgX, P4-23 | full AgX |
|---|---:|---:|---:|---:|
| D750 | 31.364 ms | 0.030 ms | 432.641 ms | 0.827 ms |
| Z6 II | 42.645 ms | 0.033 ms | 577.252 ms | 0.835 ms |
| Leica M10 | 39.822 ms | 0.032 ms | 514.548 ms | 0.809 ms |
| Canon R6 | 34.799 ms | 0.030 ms | 399.957 ms | 0.688 ms |

P4-17's native `pow`/`log2` path was 0.055 ms at Fit 1600 and 0.804 ms at full resolution, and it missed the gate (max abs about 0.85). This fast path is the same class of f32 math on the parameters that measured inside the gate, and the series path on the ones that did not.

## Memory

`reset_memory_peak` still runs after the upload and before the timed frames. The bench budget is still 8 GB. Figures are pool bytes / 1e6.

| image | Fit 1600 peak, P4-23 | Fit 1600 peak | full peak, P4-23 | full peak |
|---|---:|---:|---:|---:|
| D750 | 533.6 MB | 168.0 MB | 7588.2 MB | 2349.1 MB |
| Z6 II | 531.6 MB | 167.4 MB | 7643.6 MB | 2366.2 MB |
| Leica M10 | 532.1 MB | 167.5 MB | 7438.0 MB | 2302.8 MB |
| Canon R6 | 533.1 MB | 167.8 MB | 6302.2 MB | 1952.2 MB |

Steady and resident match the image column. After reclaim they are the checkpoints only:

| image | Fit 1600 steady | full steady |
|---|---:|---:|
| D750 | 116.3 MB | 1653.8 MB |
| Z6 II | 115.9 MB | 1665.9 MB |
| Leica M10 | 116.0 MB | 1621.0 MB |
| Canon R6 | 116.2 MB | 1373.5 MB |

Auxiliary (LUTs, uniforms, one Gauss parameter slot per band) is 1.28 MB. `generate_allocator_report` still returns nothing.

What is alive, by stage. Every f32 plane is RGBA with the row stride. Display is tightly packed u8.

- **Steady, after `run` returns:** working image, exposure, basecurve, sigmoid, display. Sharpen, colorbalancergb, rgbcurve, AgX and the colorequal planes are not kept.
- **Sharpen:** working image, exposure (its input), a second f32 destination, and a one-channel temp. The destination is then swapped into the exposure buffer and the exposure-bit copy is destroyed. The one-channel temp is destroyed before colorequal allocates.
- **Colorequal (this is the peak):** the exposure buffer (sharpened image, then the stage output) plus five f32 planes (`uv`, `pack`, `corr`, `cov`, `coeff`). The solve writes `a` over `cov` and `b` over `coeff`, and those are blurred in place. The Gaussian temp is one band of 128 rows (wider only when the warmup exceeds 128). A hold of `warmup` rows keeps the previous band's original samples so the next band's IIR matches the full-frame recurrence. The working image is not on the device during this submit; a CPU copy is uploaded again before exposure is restored. That restore is not added to the exposure timestamp.
- **Tail:** exposure, a ping, basecurve, sigmoid, display. colorbalancergb reads exposure and writes the ping; rgbcurve reads the ping and writes exposure; basecurve reads exposure; sigmoid reads basecurve; AgX reads sigmoid and writes the ping; display reads the ping. The ping is destroyed before `run` returns. An edit of colorbalancergb, rgbcurve or basecurve replays colorequal first. A colorequal edit replays sharpen first. Neither replay is added to the reported stage list.

Exposure readback is still bit-exact (max abs 0). Sigmoid readback max abs is 6.557e-7 to 8.941e-7, the same range as P4-23.

The banded blur costs dispatches. Fit 1600 colorequal p50 is 6.9–7.6 ms (P4-23 was 4.1–4.3 ms). Full resolution is 59.8–70.7 ms (P4-23 was 51.5–63.0 ms). The recurrence, the coefficients and the warmup are unchanged, and `colorequal_twin_on_fixtures_and_corpus` passed on the same ceilings.

## Tests

- `cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1`: 10 passed in 343 s.
- `cargo run -p lx-pipe --release --offline --example gpu_bench`: the tables above.
