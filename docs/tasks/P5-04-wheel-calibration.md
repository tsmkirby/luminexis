# P5-04 — Calibrate the Live wheel end to end (owner requirement, 2026-12-14)

The Live wheel is a **vectorscope**, a **recommender** and a **control** at the same time. All three must be
calibrated against measurement.

## 1. The vectorscope is accurate
- The hue/chroma cloud is computed by `lx-chroma` (bit-identical to the ChromaScope Python oracle) from the **real
  rendered frame**: display-referred, in the same space ChromaScope analyses.
- **Test:** for three corpus photos plus synthetic patches, the wheel's sample positions equal the ChromaScope analysis
  of the same frame, within lx-chroma's existing tolerances (wheel 1e-5°).

## 2. The handles do what they show (closed loop through darktable)
- The handles drive colorbalancergb `{shadows,midtones,highlights}_{H,C}` at full range (V2-DESIGN). colorbalancergb's
  hue lives in its own perceptual space; our wheel uses ChromaScope's standard wheel (red 0°, yellow 60°, …). The two
  must be reconciled by **measurement**.
- **Sweep:**
  - for each of S, M and H: darktable hue 0..345° in 15° steps × chroma {0.1, 0.25, 0.5, 0.75, 1.0};
  - render through the bridge (darktable colorbalancergb) a **grey ramp** and the corpus photos;
  - measure, per tonal zone, the mean hue-angle shift and chroma shift on **our wheel** (`lx-chroma` on the render).
- **Build `wheel_map`,** a versioned table recorded in `CONTROLS.md` and stored with the semantic layer: wheel position
  (hue, radius) ↔ darktable (H, C) per region, inverted, so a handle placed at wheel hue h and radius r produces a
  measured shift at h with magnitude r.
- **Gate:**
  - the measured direction is within **±5°** of the handle's hue on the grey ramp (±10° on photos);
  - the magnitude is monotonic in the handle radius;
  - the tonal leakage between S, M and H is reported.
  - The tolerances are proposals for Opus approval.

## 3. The recommendations help
For each relationship (complementary, analogous, split-complementary, triadic, tetradic, square) plus Auto:
- Applying the suggested move through the semantic layer (named grading values) must **raise** that relationship's fit
  (lx-chroma's fit) on the real render.
- **Neutrals stay neutral** (grey ramp ΔE within a stated bound), and **skin** stays within ChromaScope's skin check
  when the photo has people.
- Moves stay within ChromaScope's **conservative ranges**. Advice is colour only: never exposure, contrast or WB
  (ChromaScope `CLAUDE.md` rules).
- **Each relationship gets a test photo with a known answer** (synthetic or chosen from the corpus).
- **Blind visual check:** DeepSeek prepares before/after crop sheets, and Terra scores whether each move moves the photo
  toward the named relationship and looks good.

## Roles
- **Sol** specifies the method and the `wheel_map` form, and reviews the numerics.
- **DeepSeek** runs the sweeps, measurements and crop sheets.
- **Terra** does the blind scoring.
- **Opus** approves the tolerances.

**Prerequisites:** colorbalancergb grading bindings in `lx-semantic` (from P5-03), and `lx-chroma` relationship fitting
exposed (it may need an `lx-chroma` slice-2 port of `harmony/`).

**Status:** queued behind the current wave.
