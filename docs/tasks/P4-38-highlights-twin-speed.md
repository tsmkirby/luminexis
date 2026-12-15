# P4-38: highlights opposed twin speed + colorin sRGB shaper (Grok, after P4-36)

**From P4-35:** the highlights opposed twin is bit-exact but takes **252 ms at full resolution on the M10, 28× darktable's
OpenCL (9 ms)**. The fixed-partition chrominance reduction is serial.
- **Target:** ≤ 9 ms full, still bit-exact against the CPU port.
- **How:** a parallel tree reduction whose partition and summation order reproduce the port's fixed partition exactly
  (per-partition partials in f64 or the port's own order, then the same final combine), plus the mask and dilation
  passes in parallel.

**Colorin's unbounded sRGB shaper (x ≥ 1)** misses by about 1 ulp of `powf`, which becomes 6.1e-5 after Lab's ×500.
Reproduce UCRT `powf` (as was done for `cbrtf`) or choose the precise pipeline per frame.
- **Target:** the 1e-6 gate on the LUT fixture.

**Rules:**
- No git.
- Don't edit `ports/*`, `lx-app` or any tolerance.
- The whole `gpu_twin` suite must pass.
- Append to `docs/tasks/P4-35-result.md`.
