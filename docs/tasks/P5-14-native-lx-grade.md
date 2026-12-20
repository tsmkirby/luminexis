# P5-14: native `lx-grade`, after the tone mapper, fitted to ChromaScope (owner decision, 2026-12-19)

This supersedes the P5-13 "Amended design".

**Why the fork is dropped.** The colorbalancergb fork, recalibrated (P5-13, commits `a663049` and `244854a` on this
branch), reached 18/360 ramp misses but **995/2,400 photo misses**. A fixed correction profile cannot undo
colorbalancergb's colour model on real images. The owner chose a native operator.

## Design

- **Placement: after the tone mapper** (AgX / Sigmoid / Filmic rgb / Base curve), in the display-referred range, before
  the output colour transform and display encode.
  - That is the image ChromaScope analyses, so a handle's direction is the measured direction by construction.
  - There is no tone-mapper hue shift after it.
  - Values are in display range, where OKLab is well behaved.
- **Space:** OKLab, computed from the pipeline's linear working RGB (Rec.2020) at that point.
  - Handle hue θ on ChromaScope's wheel maps to the OKLab hue angle through `lx-chroma`'s wheel mapping, the same
    function ChromaScope uses to measure.
- **Zones:** shadows, midtones and highlights weights on OKLab L, as a **partition of unity** (they sum to 1 at every
  L), with smooth, documented crossovers.
  - Pivots are advanced parameters.
  - Leakage is known by construction; report it.
- **Handles:** each zone's handle (θ, r) adds a chroma offset `r·k·(cos θ', sin θ')` to (a, b), weighted by the zone
  mask.
  - k is documented, so a full radius equals a stated OKLab chroma.
  - Optional per-zone luminance (lift/gamma/gain-like) where the existing UI binds it.
- **Neutral protection:** chroma offsets fade near L = 0 and L = 1.
- **Gamut:** soft compression into the output/display gamut. Reuse GreyCard's OKLab gamut compression if it is already
  lifted; otherwise a documented chroma-reducing compression at constant L and hue.
- **Identity:** with all handles at zero it is a bit-exact pass-through.
- **Versioning:** `lx-grade` v1 parameters are stored in the edit, separate from colorbalancergb, which stays exact and
  untouched for darktable edits.
- **Advice:** ChromaScope can now predict a move's effect analytically. The P5-04 render verification remains as the
  check.

## Gates

Reuse the P5-13 holdout tooling and data (`docs/tasks/P5-13-calibration/`, `tools/chroma_oracle/wheel_response.py`).

- **Direction:** within ±5° on the grey ramp and ±10° on photos, on held-out directions, measured on the display output
  as ChromaScope measures it.
- **Radius:** magnitude rises monotonically with radius.
- **Leakage:** reported per zone, within a bound you propose that matches the partition design.
- **GPU twin** (WGSL in `lx-pipe`): **max abs ≤ 1e-5** against the CPU reference (owner, 2026-12-19), with the error
  source stated. Speed at Fit and full resolution against colorbalancergb's 18 ms OpenCL.
- **Identity:** bit-exact.
- **Pipeline:** the stage runs after the tone mapper in `lx-pipe`'s GPU pipe and in the CPU/bridge render path. Say how
  the bridge path applies it.

## Wiring (in this job if time allows; otherwise list what remains)

- The Live wheel handles and the advice tint path write `lx-grade`.
- Update `docs/ui/CONTROLS.md` and `docs/ui/V2-DESIGN.md`.
- Regenerate screenshots offscreen.

## Code

- Replace the forked colour maths in `luminexis/crates/lx-grade` with the native operator. The fork stays in git
  history.
- Keep the exact `ports/lx-op-colorbalancergb` and its twin untouched.

## Rules

- No git.
- `cargo --offline`.
- Headless only.
- RAW originals hashed before and after, never written.
- Never loosen or delete tests (other than replacing the fork's own tests with the native operator's).
- Python at `C:/msys64/ucrt64/bin/python.exe`.
- **GPU safety:** bounded loops, short submissions, small inputs first, stop on a fault.
- Report in `docs/tasks/P5-14-result.md`, written as you go.
