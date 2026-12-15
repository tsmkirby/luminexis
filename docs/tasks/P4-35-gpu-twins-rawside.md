# P4-35: GPU twins for rawprepare, temperature, highlights (opposed / linear / clip) and colorin (Grok)

All four CPU ports are exact: `ports/lx-op-{rawprepare,temperature,highlights,colorin}`. Build their WGSL twins in
`lx-pipe/src/gpu`, following the existing twin pattern (stage graph in darktable iop order, `eval_*` + `set_*`,
untouched stages copy until set; see P4-24).

**Gates** (propose any exception with evidence in the result; never loosen silently):
- **rawprepare, temperature:** bit-exact. Integer/f32 multiplies with no transcendental functions.
- **highlights clip:** bit-exact.
- **highlights opposed and linear opposed:** bit-exact where achievable, else max abs ≤ 1e-6 with p99.9 reported. The
  chrominance reduction must use the port's fixed partition and order.
- **colorin matrix paths:** max abs ≤ 1e-6 on fixtures (the LUT/shaper path may need f64 as AgX did; choose pipelines
  per frame from the committed parameters, as P4-27 did).

**CFA:** CFA sites must come from **global** coordinates (the lesson from lx-par).

**Timing:** for each twin, report GPU p50 at Fit 1600 and at full resolution on the 4 corpus cameras, against
darktable's best in `docs/bench/BASELINE.md`. Note that rawprepare, temperature and highlights run before demosaic on
the CFA mosaic.

**Rules:**
- No git.
- Don't edit `ports/*`, `lx-app` or any tolerance.
- Add tests to `lx-pipe/tests/gpu_twin.rs`; all existing twins must still pass.

**Report** in `docs/tasks/P4-35-result.md`.
