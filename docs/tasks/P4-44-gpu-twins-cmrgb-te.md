# P4-44: GPU twins for channelmixerrgb and toneequal; a realistic highlights benchmark (Grok)

**Twins.** The CPU ports are now bit-exact: `ports/lx-op-channelmixerrgb` (P4-36) and `ports/lx-op-toneequal` (P4-28).
Build their WGSL twins in `lx-pipe/src/gpu`, in darktable iop order (channelmixerrgb 3400 after colorin; toneequal
before it, at its iop-order position). Follow the patterns:
- per-frame pipeline choice from the committed parameters;
- f64 or emulated transcendentals only where a gate needs them;
- untouched stages copy until set.

**Gates:**
- channelmixerrgb: bit-exact if achievable (mostly mul/add, with the P4-36 association), else max abs ≤ 1e-6;
- toneequal: the guided filter as in colorequal's twin (measured ceilings), and the LUT apply bit-exact.

**Timing targets** (full resolution, M10, against darktable's OpenCL in `BASELINE.md`): channelmixerrgb ≤ 35 ms, ideally
≤ 5 ms; toneequal ≤ darktable's figure.

**Highlights benchmark.** P4-38 timed opposed on an empty mask (every tile cold), which is the best case.
- Benchmark it on the **real** corpus mosaics with clipping (M10, Z6 II; also a synthetic frame with 25% clipped
  sites).
- Report p50 at Fit and at full resolution.
- If the serial hot-tile sum dominates, parallelise it while keeping the port's summation order (per-band partials in
  fixed order).

**Also:** the channelmixerrgb `examples/bench.rs` prints "gap vs dt best" from the single-thread time. Report the pooled
ratio in your result; don't edit `ports/*`.

**Rules:**
- No git.
- Don't edit `ports/*`, `lx-app` or any tolerance.
- The full `gpu_twin` suite must pass.

**Report** in `docs/tasks/P4-44-result.md`.
