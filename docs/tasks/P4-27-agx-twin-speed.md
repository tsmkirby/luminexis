# P4-27: AgX twin speed back under 1 ms at the approved gate (Grok)

**Problem (P4-23).** The AgX twin now meets the approved sigmoid gate (max abs ≤ 1e-5, ΔE×100 ≤ 1.0) by using f64
series for log2, pow and gamma. That made it **31–43 ms at Fit 1600 and 400–577 ms at full resolution**, against
0.055 ms and 0.8 ms before. f64 on consumer GPUs runs at about 1/64 rate. This fails ADR-002 (darktable's OpenCL AgX
is the bar) and makes colour touch slow.

**Goal:** the same gate with margin 0, and **≤ 1 ms full resolution, ≤ 0.1 ms at Fit 1600** on the RTX 4090.

**Directions, in order of preference:**
1. **f32 double-float ("float-float", Dekker/Knuth two-sum and two-prod with explicit FMA)** in place of native f64,
   used only where the gate needs it.
   - A minimax log2/exp2 in float-float, or a range-reduced f32 polynomial with a one-step float-float correction.
2. **Specialise by committed parameters** (known per frame, not per pixel):
   - the fast f32 path where measurement shows it is inside the gate;
   - the precise path only for the parameter ranges that need it (the endpoints, `look_power == 1`).
   - Choose with a uniform or a pipeline variant; not a per-pixel branch on data.
3. A precomputed **1D LUT in f32 with error-bounded interpolation** for the curve, if (1) and (2) cannot meet the gate.
   Prove the bound on every fixture.

**Also, memory (P4-23):** a full-resolution frame holds about 7.6 GB.
- Report the per-stage buffer list.
- Cut it: reuse ping-pong buffers, use f16 where a stage's gate allows (proved), and free colorequal temporaries.
- Target **≤ 2.5 GB** at full resolution without changing any output.

**Rules:**
- No git.
- Don't edit `ports/*`, `lx-app` or any tolerance.
- Run `cargo test -p lx-pipe --test gpu_twin -- --test-threads=1` (all 10) and the `gpu_bench` example.
- Report in `docs/tasks/P4-27-result.md`: the before/after tables (AgX GPU time at Fit and full, memory per image), and
  the gate figures.
