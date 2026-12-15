# P4-23 — GPU follow-ups: AgX endpoints, colorequal speed, memory budget

Status: AgX is inside the sigmoid gate. Fit 1600 colorequal is inside 5 ms. Full-resolution colorequal is faster than P4-17 and still above 40 ms. The pool no longer holds two frame sizes at once.

Measured on the P4-14 machine (RTX 4090, Windows). Headless wgpu 24, Vulkan, discrete GPU, timestamp period 1 ns, `shader_f64` available. No window was opened.

`lx-app` was not edited. `ports/*/tests` were not edited. The AgX port was not edited. Originals were not opened. Corpus rows use the bench copies under `bench/work/corpus`.

## AgX

The sigmoid gate is what the tests assert, against the CPU port and against the darktable fixture, with margin 0:

| | max abs | p99.9 abs | ΔE×100 max | ΔE×100 p99.9 |
|---|---:|---:|---:|---:|
| gate | 1e-5 | 1e-5 | 1.0 | 0.1 |
| measured aggregate | 5.781651e-6 | 3.814697e-6 | 0.4465 | 0 |

The worst absolute error is `leica_m10__curve_gamma-max`. The worst ΔE×100 is `nikon_z6_2__curve_pivot_x-max`. The same two figures are the worst against darktable. `synthetic__singular-outbound` stays out of the aggregate: the port's own oracle exempts it, because the outbound matrix is undefined there.

The endpoints that failed P4-17:

| fixture | max abs | p99.9 abs |
|---|---:|---:|
| `synthetic__look_brightness-max` | 1.788e-7 | 1.788e-7 |
| `leica_m10__curve_gamma-min` | 4.768e-7 | 1.192e-7 |
| `nikon_z6_2__curve_gamma-min` | 8.345e-7 | 1.192e-7 |
| `leica_m10__both-curve-fallbacks` | 7.749e-7 | 1.192e-7 |

`synthetic__look_slope-max` is 3.815e-6 and `synthetic__look_saturation-max` is 1.401e-6. Both are inside the gate. Defaults on the Leica fixture are a few ulps.

What the shader does, matching the CPU port's operation order:

- Sanitise (NaN to 0, clamp to ±1e6), then the pipe-to-base matrix when the profiles differ, gamut compression, and the base-to-rendering matrix.
- Log2 is an f64 series divided by ln 2, narrowed to f32. The GPU's `log2`/`exp2` f64 builtins crash this Vulkan driver while the shader is created, so they are not called.
- The toe and shoulder use the port's branch order. The scaled sigmoid keeps a pinned Dekker product for the exact f32 cancellation at `look_brightness` 100: that product is the negation of the toe offset, and the f32 sum is 0. Every other positive sample uses `exp(y * ln x)` in f64. A negative `u` stays on the Dekker path, because the series returns 0 for a non-positive base.
- `look_power == 1` (brightness 1) does not call `pow`. UCRT `powf(v, 1)` is `v`. A Dekker pow of exponent 1 is not, and a slope or saturation of 10 turns that into the 1e-5 miss.
- Gamma is the f64 series. The shoulder and toe fallbacks are the same series. The linear curve segment is an f32 multiply plus an f64 add, which is the CPU's unfused `slope * x + intercept`.
- Hue restore and the three matrix multiplies are unfused. Each product is an f64 multiply of two f32 values, rounded back, and each sum is an f64 add rounded back. An f32 add in this shader is contracted into a multiply-add; the f64 round-trip is the IEEE operation the CPU's `mulss`/`addps` do.
- One workgroup atomic per lane is not enough. The three matrix rows are independent, and the driver interleaves their stores into one slot. Each row has its own column of the workgroup array.

Gamut compression uses the port's parenthesisation, including the opponent subtractions and the luminance ratio. A contracted subtraction there was one ulp high on every channel. Slope 10 and gamma 2.2 turn that ulp into an absolute error past 1e-5 on the look-slope fixture.

## Colorequal

The guided filter is still the port's Young–van Vliet IIR, with the same UCRT coefficients and the same warmup (`max(8, ceil(16 * sigma) + 4)`). The recurrence is unchanged. A chunk is 16 samples. A workgroup of 32 consecutive lines loads that chunk, plus its warmup, into shared memory when the span fits in 64 rows, then each thread runs the serial filter from the tile. A longer span uses the global-memory loop. Inactive channels are copied through. The measured colorequal ceilings were not loosened, and `colorequal_twin_on_fixtures_and_corpus` passed after this schedule.

Release `gpu_bench`, one warmup then five runs, GPU timestamp p50. The colour-touch series is a saturation edit, so the frame is colorequal through display.

| image | Fit 1600 colorequal | full colorequal | Fit 1600 colour-touch wall | full colour-touch wall |
|---|---:|---:|---:|---:|
| D750 | 4.082 ms | 62.782 ms | 36.017 ms | 500.798 ms |
| Z6 II | 4.065 ms | 63.037 ms | 47.211 ms | 645.007 ms |
| Leica M10 | 4.314 ms | 60.932 ms | 45.434 ms | 579.934 ms |
| Canon R6 | 4.084 ms | 51.510 ms | 39.541 ms | 455.241 ms |

P4-17 was 33 ms at Fit 1600 on the M10 and 162 ms at full resolution. Fit 1600 is inside the 5 ms target on every camera. Full resolution is about 2.6× faster than 162 ms and is still above the 40 ms target. The exposure-slider series is within a few tenths of a millisecond of the colour-touch colorequal times, except the Canon Fit cell (4.413 ms) and the D750 full cell (62.723 ms).

The colour-touch frame is no longer the guided filter. AgX is. GPU p50 on the colour-touch series:

| image | Fit 1600 AgX | full AgX |
|---|---:|---:|
| D750 | 31.364 ms | 432.641 ms |
| Z6 II | 42.645 ms | 577.252 ms |
| Leica M10 | 39.822 ms | 514.548 ms |
| Canon R6 | 34.799 ms | 399.957 ms |

P4-17 AgX was 0.055 ms at Fit 1600 and 0.804 ms at full resolution, with the GPU's `pow` and `log2`. The matched series is the cost of the sigmoid gate.

## Memory

The pool destroys idle buffers of any other size, and polls the device, before it creates the new size. A budget (`GpuPipe::set_memory_budget`) evicts idle buffers, largest first, when the next allocation would pass it. The bench sets 8 GB. `reset_memory_peak` runs after the upload and before the timed frames, so the figures below are that size, not the transition into it.

Steady bytes are buffers the pipe is holding. On this run steady, resident, and peak are the same number: one working set, no second copy waiting to be freed.

| image | Fit 1600 | full |
|---|---:|---:|
| D750 | 533.6 MB | 7588.2 MB |
| Z6 II | 531.6 MB | 7643.6 MB |
| Leica M10 | 532.1 MB | 7438.0 MB |
| Canon R6 | 533.1 MB | 6302.2 MB |

Auxiliary (LUTs and uniforms) is 1.11 MB. `generate_allocator_report` still returns nothing. P4-17 peaked at 8427.5 MB because the pool allocated the next size while the previous size was still alive. A full D750 frame is now 7588 MB, under the 8 GB budget.

## Tests

- `cargo test -p lx-pipe --lib --offline`: 20 passed.
- `cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1`: 10 passed in 349 s, including AgX on the sigmoid gate. The Gaussian schedule landed after that suite. `colorequal_twin_on_fixtures_and_corpus` was run again on the final schedule and passed (44 s). The other twins do not dispatch it.
- `cargo run -p lx-pipe --release --offline --example gpu_bench`: the tables above. Exposure readback is still bit-exact. Sigmoid readback max abs is 6.6e-7 to 8.9e-7.

## Open

- Full-resolution colorequal is 51.5–63.0 ms. The 40 ms target is not met. Fit 1600 is inside 5 ms. A coarser blur was not substituted: anything past the measured ceilings fails the twin even if it is inside the approved 5e-4 gate.
- AgX at a matched `pow` is the colour-touch frame. Fit 1600 is 31–43 ms and full resolution is 400–577 ms, against well under a millisecond in P4-17.
- The live GPU path still needs colorin and channelmixerrgb. The pipe is not wired into `lx-app`.
