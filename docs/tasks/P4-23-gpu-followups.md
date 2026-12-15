# P4-23 — GPU follow-ups: AgX endpoints, colorequal speed, memory budget (Grok)

Read the "Opus decisions" section at the end of `docs/tasks/P4-17-result.md`.

1. **The AgX twin at the slider endpoints.**
   - `nikon_z6_2__curve_gamma-min` and `synthetic__look_brightness-max` diverge (up to ΔE×100 about 90) because GPU
     `pow`/`log2` amplify sub-ulp residuals.
   - Reproduce the CPU port's semantics exactly at those points: the epsilon and clamp order before `pow`, the toe/shoulder
     step handling, and a numerically matched `pow` (e.g. `exp2(y*log2(x))` with the CPU's operation order, or the
     reference's own guard).
   - **Target:** every AgX fixture within the sigmoid gate (1e-5 abs, ΔE×100 ≤ 1.0 max, ≤ 0.1 p99.9). No exclusions.
2. **colorequal twin speed.**
   - Today it is 162 ms at full resolution (darktable OpenCL: 297 ms), and 33 ms at Fit 1600 (OpenCL: 32 ms). It is the
     colour-touch hot spot.
   - Optimise the guided filter: summed-area tables, or a tiled shared-memory box/IIR; fewer dispatches; fused passes;
     the 16-byte stride already in place.
   - **Target:** ≤ 5 ms at Fit 1600 and ≤ 40 ms at full resolution on the 4090, inside the approved colorequal gate.
   - Report the colour-touch frame cost on the GPU path.
3. **GPU memory budget.** The pool peaked at 8.4 GB when it allocated a new size before freeing the old one.
   - Free before allocating.
   - Add a configurable budget with eviction of idle buffers.
   - Report the steady-state and peak memory for Fit 1600 and full resolution.

Build and test yourself; prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

**Rules:**
- No git.
- Don't touch `lx-app` (Sol is working there) or `ports/*/tests`.
- Gates are never loosened.

**Deliverable.** `docs/tasks/P4-23-result.md`.
