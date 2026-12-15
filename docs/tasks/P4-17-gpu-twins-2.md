# P4-17 — The next GPU twins (Grok)

Extend `lx-pipe/src/gpu` (P4-14) with WGSL twins, each against its CPU reference port, in **pipe order**:
- **sharpen** (iop 4600, Lab, separable blur);
- **colorbalancergb**;
- **colorequal** (including the guided filter; this is the colour-touch hot spot, 297 ms on darktable OpenCL at full
  resolution);
- **rgbcurve**;
- **AgX**;
- **Base curve**, without fusion first, then exposure fusion if time allows.

**For each twin:**
- **Tolerance.** Measure it as P4-14 did (max abs, p99.9, ΔE×100 after display, on the fixtures plus the corpus at
  Fit 1600), and **propose a gate**. Tests assert the measured value plus a small margin until Opus approves.
- **References.**
  - Where the CPU port has an open residual against darktable (colorbalancergb, rgbcurve, colorequal, basecurve fusion),
    measure the twin against the **port**, and also report the twin against the **darktable fixture**.
  - colorequal's CPU commit uses a compiled-C reference. The twin's commit path must be native Rust (the P4-11 decision),
    and you report its LUT difference.
- **The naga limits** noted in P4-14: no `array<f32,N>` by value, no dynamically indexed `vec3`, no identifier `target`.
- **Bench:** each twin against darktable OpenCL (BASELINE table B) at full resolution and Fit 1600.

**Also:**
- the row-padding question from P4-14 (widths not divisible by 16 run about 2× slower). Fix it if it is cheap, without
  changing results;
- a **stage-order test** against darktable's iop order.

Build and test yourself; prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

**Rules:**
- No git.
- Don't touch `lx-app` (Sol is working there) or `ports/*/tests`.
- No GUI.

**Deliverable.** `docs/tasks/P4-17-result.md`.
