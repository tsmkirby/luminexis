# ADR-001 — Foundation for LUMINEXIS

**Status:** **approved by the owner, 2026-12-13.** **Date:** 2026-12-13. **Evidence:** `docs/phase0/R1`, `R2`, `S1`–`S5`
and `S6`.

## Decision (proposed)
**Option E, a Rust core built by oracle-driven porting.**
- The core is ported from darktable (the image pipeline) and ChromaScope (the colour intelligence).
- It is re-engineered into a Lightroom-style panel workflow.
- GreyCard is used as a GPL code source and layout reference (G3), not a fork.
- darktable and ChromaScope remain the test oracles throughout.

**Day-one engine — the "strangler" hybrid (S6 proved it):**
- The Rust app runs darktable's full pipeline in-process through `dtbridge.dll`, a small GPL C shim over libdarktable.
  It is bit-identical to darktable and renders 24 MP in 0.5–1.1 s, so Phase 1 is a complete editor from day one.
- Modules then move to Rust one at a time, swapped in at their place in the pipe (an S6 pipe tap is bit-exact). Each
  switches over only after passing its differential test.
- Interactive stages are ported to GPU first: S1 shows 0.1 ms per preview update, against about 0.2 s for darktable on
  the CPU at 1600 px.
- The bridge is retired when the Rust pipeline covers the editor's defaults.

## Evidence summary
| Question | Measured answer |
|---|---|
| Can a Rust port match darktable numerically? | **Yes.** S1 ports RCD demosaic, the camera matrix, exposure and sigmoid. Against darktable with the same modules: ΔE_OK×100 median 0.12–0.13, p99 0.25 on Leica and Canon. Invisible (JND ≈ 2). |
| Can a Rust port match ChromaScope? | **Yes.** In S2, colour, LUT and all six fits match (worst fit score diff 0.00031). Two strict checks are still failing and documented (float32 order near the blue fold). |
| Does the method catch real bugs? | **Yes.** In S2 the oracle exposed 6 porting bugs that careful translation missed; S1 exposed hidden metadata behaviour (darktable's +0.5 EV exposure bias). |
| Can Rust drive darktable in-process? | **Yes** (S6). Bit-identical on 6 renders. Init 0.45 s; full render 0.5–1.1 s; parameter set 0.6 ms; 1600 px re-render p95 0.18–0.24 s (CPU, no OpenCL). Pinned to darktable commit `20891f6`; one instance per process; not thread-safe. |
| Is darktable a reliable oracle? | **Yes** (S3). Renders are bit-exact and repeatable; CPU is the reference; 24 MP takes 5–7 s. |
| Performance headroom | S1: a full 24 MP CPU render in 0.75 s (darktable 6 s). The GPU exposure + sigmoid stage re-renders a 1600 px preview in 0.1 ms (p95 0.34 ms). |
| How big is the port? | R2/S4 measured darktable 5.6.2: the Phase 1 module set is 49k LOC including GUI code (processing roughly 25–35k, estimated), plus `src/develop` at 40k and 13k of OpenCL kernels. S1 covered roughly 2–3%, the easy part. |
| Is there a head start? | **GreyCard** (S5): GPL-3.0, Rust, Slint and WGSL, 455k LOC, CPU references with tested GPU twins. Reusing its ported modules (each still checked against darktable) saves an estimated 8–14 person-weeks. Forking is not recommended: single maintainer, its own look, sidecars beside originals, 455k LOC we don't need. |
| Rust ecosystem | R1: rawler (decode; CR3 works in S1), wgpu, lcms2 and ort are viable. Missing: modern demosaic, denoise, highlight reconstruction and CAM16; these must be ported. UI: Slint (GPL option; GreyCard proves it) or egui. |

## Options considered
| Option | Verdict |
|---|---|
| A: darktable fork (C/GTK) | Feasible, best fidelity day one. Rejected as the primary path: GTK limits the Lightroom-style UX, there is a constant merge burden, and the team stack is not C/GTK. |
| B: darktable as a library | S4/S6 proved it, bit-identical. **Adopted as the transitional day-one engine (bridge)**, not the long-term architecture. |
| C: CLI/XMP prototype | Oracle only; not interactive. |
| D: pure Rust without an oracle | Rejected: S2 shows ports without oracles carry hidden bugs. |
| **E: oracle-driven Rust port** | **Chosen.** |
| F: RapidRAW | AGPL, Tauri webview (weak colour-managed display), not scene-referred. Reference only. |
| G: GreyCard | G3 (code source and reference) adopted; G1 fork rejected; G2 opportunistic. |

## Consequences
- Every module lands with a differential test, a tolerance set from measured oracle sensitivity (the S2 lesson), and a
  provenance entry in THIRD_PARTY.md.
- UI: Slint (GPL), unless the Phase 1 canvas spike shows a blocker; egui is the fallback.
- Risks:
  - **Breadth:** about 30 modules, of which the hard ones are denoise, lens, filmic, colour calibration and masks.
  - **rawler:** alpha API (pin it) and the metadata gaps found in S1.
  - **Single maintainer** of GreyCard-derived code.
  - **Agent availability:** Grok stalls.
- **Bridge risks:** the ABI is tied to the darktable commit (upgrades mean a rebuild plus an oracle diff); the MSYS2/MinGW toolchain sits beside MSVC Rust (loaded dynamically); a GTK/glib DLL footprint; 0.2 s CPU previews until stages move to the GPU.
- Next: Phase 1 plan (module order, panel map, crate layout, test corpus of licensed RAWs).
