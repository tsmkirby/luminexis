# P4-72 GPU-twin speed check — result

## Scope and status

The requested task note `docs/tasks/P4-72-gpu-twin-speed.md` is absent in this checkout. I read P4-70 and the Speed notes in P4-68. No darktable process was run.

`gpu_bench.rs` now prints `off` when every sample for a reported stage is at the timestamp floor (<= 1.5 us), instead of presenting the no-op as a GPU timing. It also emits an explicit `highlights off` line for the pre-exposure GPU suffix. Existing dispatched stage numbers and line format remain unchanged. No twin arithmetic was changed.

The full raw-side benchmark request is **not complete**. `lx-dtbridge::Engine::render_until` only returns an RGBA render tap; it has no API for the camera mosaic before rawprepare. The GPU pipe's rawprepare/temperature/highlights paths are timestamped no-ops when configured for mosaic data on its resident RGBA graph. `pre:exposure` is already past rawprepare, temperature, highlights, demosaic, colorin and channelmixerrgb in darktable. Reusing that tap as a mosaic would misrepresent the input and semantics, and configuring the RGBA paths would not measure the requested real raw chain. Thus no new real raw-side stage timings are claimed here.

## Highlights opposed comparison

The existing P4-70 numbers use different input data:

- `gpu_bench_rawside`: **4.557 ms p50** on a synthetic full-resolution mosaic filled with 0.4. At clip 1.0, the effective opposed threshold is 0.987, so this input has **0% clipped sites**.
- `gpu_bench_p444`: **14.786 ms p50** on the real M10 full-resolution mosaic (5976x3984), with **1,248,775 clipped sites (5.25%)** at darktable's default `clip=1.0` / opposed mode.

The synthetic input has no hot sites, while the M10 input activates opposed candidate and reconstruction work; this accounts for the material workload difference. Both measurements are device-time measurements, not host wall time. The rawside harness timestamps its standalone highlights dispatch on the synthetic source. P444 reports the full opposed pipeline timestamp on the caller-provided M10 mosaic and separately retimes the reduce pass (0.308 ms p50); the 14.786 ms total already includes the pipeline's internal passes. For comparison with darktable, use **14.786 ms**: it is the in-pipe full-resolution M10 result at clip 1.0. This is the prior P4-70 measurement, not a fresh run in this checkout.

## Gate

Command, run with `CARGO_BUILD_JOBS=8`, `LX_THREADS=8`, and `LX_QUIET_CRASH=1`:

```text
cargo test -p lx-pipe --release --offline -- --test-threads=1
```

The library passed 24/24, filmic passed 3/3 (one ignored timing test), and `gpu_twin` passed 16/16 (one ignored timing test). `highlights_modes_twin` failed three fixture tests because the binary `.in.f32` inputs are missing under the read-only `ports/fixtures/highlights` junction; two other tests passed and one timing test was ignored. The failure occurred when reading those absent files, before the corresponding comparisons. No fixture was created or modified. No GPU fault occurred. The full requested command therefore does not pass in this checkout.

The result is partial: no raw-side arithmetic or tolerance changed, no GUI was opened, and no git command was run. A real raw-side measurement requires a mosaic tap/decoder path that the current bridge does not expose. Opus/Haiku should run darktable separately as instructed.
