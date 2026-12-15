# ADR-002: Output standard, module evaluation, and efficiency gates (owner direction, 2026-12-14)

Status: accepted (owner). This amends ADR-001, `docs/PORTING.md`, `docs/MIGRATION.md` and `docs/SOURCING.md` where they
differ.

## Direction (owner, verbatim intent)
- **Native and fast.** Everything is native Rust as far as possible, multithreaded where possible, and GPU-accelerated
  wherever possible.
- **Total efficiency** (clarified by the owner, 2026-12-14): the UI **and** the processing, together. The earlier
  "UI > Core > Modules" wording names the layers, not a ranking: no layer is traded for another, and no layer waits
  for another.
- **Module evaluation.** Every darktable and GreyCard module is evaluated independently on:
  1. **image quality**;
  2. **artistic output**;
  3. **UI complexity**.
- **The user experience.** Innovation first. Default to a **Lightroom-like** design where the innovation would make
  editing less intuitive or more complex.
- **Phase gate.** We do not move to the next phase until LUMINEXIS has **matched or beaten darktable's efficiency at
  equal quality**.
- **Output standard.** Our output may diverge from darktable's when the quality is equal and there is an artistic case for
  it: Lightroom, Capture One, RawTherapee and darktable all render differently. The **professional output references**
  are **Lightroom and Capture One (the standard)**, then darktable.

## Amendment (owner, 2026-12-14, later the same day)
**Lightroom and Capture One benchmarking happens after everything is built.** Until then we build and evaluate against
**darktable and GreyCard**:
- darktable is the numerical oracle and the efficiency gate;
- GreyCard is the second reference;
- **every difference between the two, and between either of them and ours, is noted** per module (in that module's
  evaluation row and result file).

The Lightroom exports in `docs/REFERENCES.md` are deferred to that final benchmark. Where this ADR says "Lightroom/Capture
One references" below, read **darktable + GreyCard** for the build phase.

## What changes
1. **darktable parity becomes a baseline, not the destination.**
   - Bit-exact ports stay as the first step. They are the cheapest proof of "equal quality", and their CPU reference
     tests are kept and never loosened.
   - After that, a module may change in two ways:
     - **(a) for speed** (multithreading, SIMD, GPU twins): its output must stay within a perceptual tolerance of the
       CPU reference. The tolerance is set from measurement and recorded per module; **the bit-exact reference test
       remains**;
     - **(b) for artistic reasons:** the change is a deliberate, versioned look, judged against the Lightroom and
       Capture One references and approved by the owner.
2. **The oracle set grows.** darktable stays the numerical oracle. Lightroom and Capture One exports of the corpus become
   the **look and quality references**. Only the owner can produce these, on their own licensed software.
3. **Efficiency is measured against darktable at its best:** OpenCL on, on this machine (i9-13900K, RTX 4090), as well
   as CPU-only. Our bridge currently runs darktable CPU-only, so today's 60 ms is darktable's CPU pipeline, not its
   ceiling.
4. **A module counts as "done" only when** it is native Rust, multithreaded, has a GPU path where the algorithm allows,
   and is at least as fast as darktable's best implementation of it at equal quality.

## Total efficiency: what it covers (all layers at once, none deferred)
| Layer | Area | Targets (all measured; this ADR sets no numbers) |
|---|---|---|
| UI | **UI** | Input → visible frame on a slider/gesture; never block the UI thread; zoom and pan on the GPU without re-rendering; display transform on the GPU (today it is a single-threaded CPU loop in `lx-app/src/display.rs`); cold start → first frame; memory |
| Core | **Core** | Pipeline scheduling and caching; cached prefix (raw → working space computed once per image); memory budget (today's preview cache is about 1.2 GB); tiling; CPU thread use; CPU ↔ GPU transfers |
| Modules | **Modules** | Per-module time at fit and full resolution, CPU multithreaded and GPU, against darktable's OpenCL and CPU times for the same module |

**Proposed core architecture (to confirm after the baseline):** a **split pipe**.
- darktable, via the bridge, computes raw → linear Rec.2020 working space (rawprepare, temperature, highlights,
  demosaic, colorin) **once per image**, and that result is cached.
- A **native Rust/wgpu pipeline** runs every editing module after it, then the display transform, straight into a GPU
  canvas texture. In darktable's pipe order the editing modules are contiguous after colorin, so the split is clean.
- This is where slider efficiency is won: a slider only re-runs GPU stages on a cached working-space image.
- **The RAW side goes native in parallel, not later.** Total efficiency includes opening and switching photos and full
  export, and those are set by the RAW side. The work runs as a **second track alongside the editing pipeline**:
  - decode: upstream `rawler`, gated per format, with darktable's decoder as the fallback;
  - rawprepare, temperature, highlights, demosaic (RCD first) and colorin, ported from darktable, with GreyCard's WGSL
    as the GPU guide (`docs/SOURCING.md`; `docs/tasks/P3-07b-result.md`).

  The bridge then becomes a test-only oracle.

## The module evaluation (each module, darktable and GreyCard independently)
| Axis | How it is judged | By |
|---|---|---|
| Image quality | Artifacts (halos, banding, noise amplification, clipping and gamut handling, hue shifts, detail loss) on the corpus and synthetic charts. Objective metrics where they exist; blind crops otherwise | DeepSeek (renders and metrics), Terra (blind visual scoring with a fixed rubric) |
| Artistic output | Blind A/B against Lightroom and Capture One references at matched intent; character and pleasingness | Terra, with the owner's veto |
| UI complexity | Number of user-facing controls, concepts the user must understand, how directly it maps to a Lightroom-like control, the room for an innovative gesture | Haiku (counts from source), Sol (mapping), Terra |
| Efficiency | CPU multithreaded and GPU time vs darktable's best | DeepSeek (bench), Grok (optimisation) |

For each module the outcome is **source** (darktable port / GreyCard borrow / build), **UI** (innovative / Lightroom-like),
**look** (darktable / our own, with its argument), and **gate status**.

## Correction (Opus, 2026-12-14, from Sol's P4-16 trace)
darktable 5.6.2's real pipe order is:

`rawprepare → temperature → highlights → demosaic → **exposure (2500)** → **colorin (3300)** → **channelmixerrgb (3400)** → … → sigmoid (5900) → colorout`

**Exposure runs on camera RGB, before input colour and white balance.** The earlier assumption, that the editing modules
are contiguous after colorin, was wrong. The `pre:exposure` tap is camera RGB after demosaic.

**The split moves to after demosaic.**
- The cached prefix is rawprepare → temperature → highlights → demosaic, computed once per image (the bridge now, native
  later).
- The GPU suffix starts at **exposure** and includes **colorin (matrix path)** and **channelmixerrgb (CAT/WB)** twins.
- **Gain:** Temp, Tint and WB-preset edits become GPU stages and no longer re-run darktable.
- **New prerequisites for the live GPU path:** colorin (matrix) and channelmixerrgb CPU ports and their twins.

P4-14's kernel measurements are still valid: each twin was compared to its CPU port on the same input. Its full-frame
timings, however, omitted two stages.
