# P4-14 — Native GPU editing pipeline, v0

Status: done. Measured 2026-12-14 on the baseline machine (i9-13900K, RTX 4090, Windows). Headless wgpu 24.0.5, Vulkan, discrete GPU, timestamp period 1 ns. No window was opened.

`lx-app`, `spikes/`, and `ports/*/tests` were not modified. The live-swap registry (`sharpen`, `exposure`) is unchanged. The only port edit is `rendering_matrices` on `lx-op-sigmoid`, which returns the matrices `process` already builds; `process` itself is unchanged. GreyCard's GPU plumbing was read as a reference and was not copied. Originals were not opened. The corpus rows use the bench copies under `bench/work/corpus`.

## Architecture

darktable, through the bridge, still produces the working image once. The native pipe uploads that image once and runs the editing stages on the GPU. A slider dirties the edited stage and everything after it. Stages before it keep their buffers.

```
RAW
 |
 v
darktable prefix, once per image
 rawprepare, temperature, highlights, demosaic,
 colorin, channelmixerrgb (WB)
 |
 v
cached linear Rec.2020
 render_until("pre:exposure"), exposure disabled
 |
 v
upload once
 |
 +-- exposure (iop 2500) --+-- sigmoid (iop 5900) --+-- display
 |                          |                        |
 dirty from here            dirty from here          dirty from here
 when exposure changes      when sigmoid changes     (after the pixelpipe)
```

Display is linear Rec.2020 to sRGB8: the matrix and the 4096-step TRC from `lx-app/src/display.rs`, copied into `lx-pipe` so the pipe crate does not depend on the app. Alpha is 255. The matrix is uploaded so the f32 bits match the CPU literals.

What the CPU computes, and the shader only applies:

- Exposure: `black_scale` (the f64 reciprocal) is uploaded. The shader is `(x - black) * scale` on all four lanes.
- Sigmoid: `commit_params` and `rendering_matrices` are uploaded. The shader runs the per-pixel film curve, desaturate, preserve-hue, and rgb-ratio path. `pow` is the GPU's pow.
- Display: the 4097-entry LUT is uploaded. The shader indexes it the same way as the CPU (`clamp(l, 0, 1) * 4096 + 0.5`).

The graph lives in `luminexis/crates/lx-pipe/src/gpu/`. `Core.device` and `Core.queue` are public for a later Slint share. This task does not create a surface. The buffer pool reuses by exact size and usage and drops idle buffers on a resize, so a slider does not allocate. Device limits are the adapter's, which is what lets a full-frame storage buffer exceed the 128 MB WebGPU default. Workgroups are 16×16, one pixel per thread.

The tap is the existing export filter, not `preview_render`. `pre:exposure` still runs exposure when that module is enabled, so the tests and the bench call `set_enabled(id, "exposure", false)` first. The D750 history stack on this runtime is rawprepare, demosaic, colorin, colorout, gamma, temperature, highlights, channelmixerrgb, exposure, flip, sigmoid. That list is history order. The filter disables modules after exposure, and with exposure disabled the op itself does not run.

## Measured error

Each twin against its CPU reference: the oracle fixtures, plus the four corpus images at `RenderSize::Fit(1600, 1600)`. Max abs is on the module's own output (f32 lanes, or 8-bit codes for display). p99.9 is nearest-rank, `ceil(0.999 * n) - 1`. ΔE OKLab ×100 is the Euclidean OKLab distance after the display transform, times 100, the same scale as `docs/SOURCING.md`. For exposure and sigmoid, both images are encoded with the CPU LUT before that distance, so a residual smaller than one code value scores 0. The tests log every case and assert the aggregate plus the margin in the last column. That margin is not the proposed gate.

| module | max abs | p99.9 abs | ΔE×100 max | ΔE×100 p99.9 | where the worst fell | test margin |
|---|---:|---:|---:|---:|---|---|
| exposure | 0 | 0 | 0 | 0 | every fixture, the synthetic pair, and all four corpus taps, at +1 EV | 0 |
| sigmoid | 3.337860e-6 | 1.430511e-6 | 0.6242591 | 0 | abs on `leica_m10__g06_white1600_black0`; ΔE on D750 Fit 1600, defaults | 5e-7 abs, 0.05 ΔE×100 |
| display | 1 code | 0 | 0.2942272 | 0 | abs on the Nikon exposure fixtures (one code); ΔE on Z6 II Fit 1600 | 0 codes, 0.05 ΔE×100 |

Exposure is bit-exact on this Vulkan device, including the release graph at full resolution (max abs 0 on all four raws, Fit and Full, at +0.75 EV). The sigmoid residual is the GPU `pow` against the port's UCRT `powf`. On the fixtures and the corpus, 99.9% of pixels do not change an 8-bit code. The display's one code is a LUT-boundary rounding; p99.9 of the code error is 0.

The release graph, chained (working image, then exposure, then sigmoid), at contrast 2.5 after +0.75 EV, max abs of sigmoid against the CPU chain:

| image | Fit 1600 | full |
|---|---:|---:|
| D750 | 6.557e-7 | 8.345e-7 |
| Z6 II | 7.153e-7 | 8.941e-7 |
| M10 | 7.749e-7 | 8.941e-7 |
| R6 | 7.153e-7 | 8.941e-7 |

That is inside the fixture band. Full-res ΔE was not computed (the Fit 1600 figure is the tolerance measurement).

## Proposed gates, for approval

These are not what the tests assert. The tests stay on the measured value plus the small margin above until a gate is approved.

| module | max abs | p99.9 abs | ΔE×100 max | ΔE×100 p99.9 |
|---|---:|---:|---:|---:|
| exposure | 0 | 0 | 0 | 0 |
| sigmoid | 1e-5 | 5e-6 | 1.0 | 0.1 |
| display | 1 code | 0 | 0.5 | 0.1 |

Exposure's proposal is the measurement. A non-zero allowance on this device would hide a kernel change. Another GPU should be remeasured before that zero moves.

On the ×100 scale, `docs/SOURCING.md` treats a mid-tone median of 0.05–0.14 as a fraction of a dE. Sigmoid's worst pixel is 0.62 and its p99.9 is 0. The proposed 1.0 / 0.1 sits above the measurement and still under that reading of the scale. Display's proposal allows the one measured code and a little room on the worst pixel's ΔE.

## Bench

Release, `cargo run -p lx-pipe --release --example gpu_bench`, from `luminexis/`. One warmup frame, then 5 timed runs. p50 is the middle of the 5 (nearest-rank). Wall is submit through device idle and includes no image readback. GPU columns are timestamp queries. The exposure slider steps +0.55, +0.60, +0.65, +0.70, +0.75 EV and re-runs exposure, sigmoid, and display. The sigmoid slider steps contrast 1.7, 1.9, 2.1, 2.3, 2.5 and re-runs sigmoid and display. Both series asserted those stage lists, and asserted a single upload per size.

The first `run` after `write_buffer` is listed separately. At full resolution that first wall is about 45–50 ms, because the upload's copy finishes inside it. The steady slider does not upload again.

### Exposure slider, all three stages (p50/min, ms)

| image | pixels | wall | GPU sum | exposure | sigmoid | display | first frame wall |
|---|---|---:|---:|---:|---:|---:|---:|
| D750 | 1600×1069 | 0.177 / 0.160 | 0.087 / 0.084 | 0.050 / 0.048 | 0.025 / 0.025 | 0.011 / 0.011 | 1.944 |
| D750 | 6032×4032 | 2.277 / 2.268 | 2.156 / 2.148 | 0.788 / 0.780 | 0.826 / 0.825 | 0.543 / 0.543 | 45.634 |
| Z6 II | 1600×1065 | 0.178 / 0.162 | 0.087 / 0.086 | 0.050 / 0.049 | 0.026 / 0.026 | 0.012 / 0.011 | 1.590 |
| Z6 II | 6064×4040 | 2.281 / 2.257 | 2.171 / 2.170 | 0.794 / 0.793 | 0.832 / 0.830 | 0.546 / 0.545 | 47.140 |
| M10 | 1600×1066 | 0.277 / 0.267 | 0.168 / 0.167 | 0.102 / 0.102 | 0.047 / 0.046 | 0.018 / 0.018 | 1.961 |
| M10 | 5976×3984 | 4.659 / 4.488 | 4.375 / 4.362 | 1.599 / 1.584 | 1.668 / 1.665 | 1.108 / 1.107 | 48.624 |
| R6 | 1599×1068 | 0.262 / 0.259 | 0.178 / 0.176 | 0.107 / 0.106 | 0.051 / 0.048 | 0.020 / 0.019 | 1.926 |
| R6 | 5496×3670 | 3.921 / 3.806 | 3.708 / 3.681 | 1.339 / 1.318 | 1.416 / 1.413 | 0.950 / 0.950 | 43.236 |

An earlier run of the same example, before the chained max-abs check was pointed at the exposure output, agreed on the full-res stage times within 0.02 ms. Fit 1600 wall on M10 moved from 0.170 ms to 0.277 ms between those runs. The full-res numbers are the stable ones.

### Sigmoid slider, sigmoid + display only (p50/min, ms)

| image | pixels | wall | GPU sum | sigmoid | display |
|---|---|---:|---:|---:|---:|
| D750 | 1600×1069 | 0.098 / 0.093 | 0.029 / 0.028 | 0.020 / 0.019 | 0.009 / 0.009 |
| D750 | 6032×4032 | 1.413 / 1.409 | 1.332 / 1.332 | 0.789 / 0.789 | 0.543 / 0.542 |
| Z6 II | 1600×1065 | 0.097 / 0.095 | 0.034 / 0.033 | 0.024 / 0.023 | 0.010 / 0.010 |
| Z6 II | 6064×4040 | 1.462 / 1.416 | 1.344 / 1.343 | 0.797 / 0.795 | 0.547 / 0.546 |
| M10 | 1600×1066 | 0.132 / 0.123 | 0.050 / 0.050 | 0.035 / 0.035 | 0.015 / 0.015 |
| M10 | 5976×3984 | 2.811 / 2.803 | 2.704 / 2.703 | 1.597 / 1.596 | 1.107 / 1.106 |
| R6 | 1599×1068 | 0.121 / 0.120 | 0.053 / 0.052 | 0.037 / 0.036 | 0.016 / 0.016 |
| R6 | 5496×3670 | 2.387 / 2.378 | 2.293 / 2.290 | 1.342 / 1.340 | 0.951 / 0.950 |

The exposure buffer is not rewritten on this path. The integration test checks that those bytes stay identical across a sigmoid edit.

### Against darktable OpenCL and the 62 ms frame

Table B (`docs/bench/BASELINE.md`) is M10 full resolution, 5976×3984, which is the size this tap returned. darktable OpenCL module time against this pipe's GPU timestamp. Gap is ours ÷ darktable. P4-12's multithreaded CPU time is there so the three clocks sit on one row.

| module | dt OpenCL p50 | P4-12 CPU p50 | this GPU p50 | GPU ÷ OpenCL |
|---|---:|---:|---:|---:|
| exposure | 17 ms | 15.81 ms | 1.599 ms | 0.094 |
| sigmoid | 16 ms | 73.04 ms | 1.668 ms | 0.104 |

The three-stage M10 full frame, including display, waits 4.66 ms wall. That is under either OpenCL module on its own.

At 1600, table B's exposure OpenCL time is 2 ms (equal-work early scale, 1600×1066). D750 Fit 1600 exposure here is 0.050 ms. Sigmoid has no OpenCL row at 1600 in the baseline. P4-12's CPU sigmoid at 1600×1066 is 4.83 ms. The GPU sigmoid timestamp on D750 Fit 1600 is 0.025 ms.

The app slider frame in table C is 61.9 ms p50 on the D750 (engine `render_ms` about 55 ms, plus the software window blit). The steady GPU slider on that camera at Fit 1600 is 0.177 ms wall. Those two clocks are different work. 61.9 ms is the whole CPU pipe. 0.177 ms is exposure, sigmoid, and the display encode on an image that is already in GPU memory. The prefix that produces that image ran once, at 163 ms for the D750 Fit tap and 173 ms for the D750 full tap, and is not repeated on the slider. colorbalancergb, colorequal, sharpen, and AgX are not in the 0.177 ms.

### GPU memory

Bytes of the four image buffers (working, exposure, sigmoid, display). Auxiliary (LUT, uniforms, timestamp queries) is 0.02 MB. `generate_allocator_report` returned nothing on this Vulkan device, so there is no driver total beside the pool's count. Peak is the process high-water mark, the Z6 II full frame.

| image | Fit 1600 | full |
|---|---:|---:|
| D750 | 88.9 MB | 1264.7 MB |
| Z6 II | 88.6 MB | 1273.9 MB |
| M10 | 88.7 MB | 1238.0 MB |
| R6 | 88.8 MB | 1048.9 MB |

The full-res upload of the working image, measured around `write_buffer` and not including the GPU finishing the copy, was 44–63 ms. The Fit 1600 upload was 2.3 ms when it was the first size, and about 10 ms when it followed a full-res frame and the pool dropped those buffers.

## Tests

From `luminexis/`, cargo on `PATH`:

- `cargo test -p lx-pipe --lib --offline`: 13 passed (plan, LUT, sigmoid uniform layout, and the existing swap tests).
- `cargo test -p lx-pipe --test gpu_twin --offline -- --nocapture --test-threads=1`: 4 passed, 93.60 s. Aggregates matched the table above on the nose.
- `cargo run -p lx-pipe --release --offline --example gpu_bench`: exit 0. The numbers in the bench section are that run.

The graph test checks the upload count stays at 1, a repeat run with the same params dispatches nothing, a sigmoid edit leaves the exposure buffer bit-identical, and an exposure edit re-runs all three stages.

## Open issues

- The pipe is not wired into `lx-app`. `Core.device` and `Core.queue` are the share point for a later Slint femtovg-wgpu shell.
- The stage list is exposure, sigmoid, display. Sharpen (iop 4600), colorbalancergb, colorequal (iop 5300), and AgX are the next twins. A new variant has to sit between `Exposure` and `Sigmoid` in `Stage`, which is ordered by pipe position.
- Display is the matrix and the sRGB LUT. Monitor ICC is the TODO already written on `lx-app/src/display.rs`.
- The sigmoid gate above is a proposal. The bit-exact CPU tests stay as they are.
- Exposure deflicker has no twin. `set_exposure` rejects it, and the CPU swap still falls back to darktable for that piece.
- Flip is in the default history and is not a stage. The cached image is whatever `pre:exposure` returns with exposure off. Orientation that darktable applies outside that tap has to be decided when the canvas is connected.
- At full resolution, M10 (5976 wide) and R6 (5496 wide) took about twice the GPU time of D750 and Z6 II, whose widths divide by 16. The two Fit 1600 runs did not show a stable version of that gap. Row padding would change the packed layout the CPU reference uses, so it is left for later.
- naga in this wgpu 24 toolchain rejects an `array<f32, N>` passed by value, a dynamically indexed `vec3`, and the identifier `target`. The sigmoid shader is written around those limits. The next twins need to stay inside them.
- The Lensfun database warning at engine start is the pre-existing one from `runtime/darktable/share/lensfun`.

## Opus approval (2026-12-14)
The proposed GPU-twin gates are **approved** as stated:

| module | gate |
|---|---|
| exposure | 0 |
| sigmoid | max abs 1e-5, p99.9 5e-6, ΔE×100 max 1.0, p99.9 0.1 |
| display | 1 code, ΔE×100 max 0.5, p99.9 0.1 |

ΔE×100 of 1.0 on OKLab is about half a just-noticeable difference. The bit-exact CPU reference tests remain unchanged
(ADR-002). Re-measure on any other GPU vendor before reusing these gates.
