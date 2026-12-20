# P5-13: the LUMINEXIS Live wheel grading operator (Sol, medium effort)

> **Owner amendment (2026-12-15), which supersedes the operator design below: use colorbalancergb as the base,
> then recalibrate it to our measurements.** See "Amended design" at the end; it replaces the "operator" section.

**Owner decision (2026-12-15).** The Live wheel drives **our own OKLab grading operator** (planned in
`docs/SOURCING.md` Tier 4 as "a ChromaScope-driven OKLab grading core as a versioned native operator").
- **Why:** colorbalancergb cannot do what the wheel shows. P5-04b proved its S/M/H masks overlap too much: the
  held-out misses were 92/360 on the ramp and 454/2,400 on photos.
- **colorbalancergb stays fully supported** for darktable-exact edits: in Rendering/Advanced, in history import, and
  with the parity port and GPU twin. The wheel no longer writes to it.

**The operator: `lx-grade`, a new crate, CPU reference plus a WGSL twin in `lx-pipe`.**
- **Placement:** scene-referred, at colorbalancergb's pipeline position (before the tone mapper), operating in OKLab
  computed from the pipeline's linear working RGB (Rec.2020).
- **Zones:** shadows, midtones and highlights weights from OKLab L, as a **partition of unity** (they sum to 1 at every
  L), with smooth, documented crossovers. Expose the crossover pivots as advanced parameters; the defaults are chosen so
  leakage is small and *known by construction*.
- **Handles:** each zone's handle (wheel hue θ, radius r) adds a chroma offset `r·k·(cos θ', sin θ')` to (a, b),
  weighted by that zone's mask. θ' is ChromaScope's wheel hue converted to OKLab's hue angle (the `lx-chroma` wheel
  mapping), so **the direction is exact by construction**. k is calibrated so a full radius equals a documented OKLab
  chroma.
  - Add optional per-zone luminance (lift/gamma/gain-like), as the prototype's grade does, if the existing UI binds it.
  - Neutral protection: chroma offsets fade in near L = 0 and L = 1, so pure black and white stay neutral.
  - Clamp to the working gamut softly. Reuse GreyCard's OKLab gamut compression only if it is already lifted.
- **Versioning:** `lx-grade` v1 parameters are stored in the edit, separate from colorbalancergb's.
  - With all handles at zero, the operator is an identity (bit-exact pass-through), so darktable parity is unaffected.

**Gates** (reuse the P5-04 holdout tooling, rendering through our pipe):
- **Direction:** the measured display response matches the handle hue within **±5° on the grey ramp and ±10° on
  photos**, and the magnitude rises monotonically with radius.
- **Leakage:** reported per zone; it must match the partition-of-unity design within a tolerance you propose.
- **GPU twin:** max abs ≤ 1e-6 against the CPU reference. Speed at Fit and full resolution reported against
  colorbalancergb's OpenCL time (18 ms).
- **Advice:** the render-verified advice from P5-04 keeps working, with its tint/accent actions now routed to
  `lx-grade` and still verified to raise the fit.
- **Identity:** zero parameters give bit-identical output.

**Wiring:** the Live wheel handles and the advice tint path write `lx-grade` instead of colorbalancergb. Update
`docs/ui/CONTROLS.md` and `docs/ui/V2-DESIGN.md` (the wheel row), and regenerate the screenshots.

**Rules:**
- No git.
- `cargo --offline`.
- Headless only.
- RAW hashes unchanged.
- All existing tests pass.
- Touch `lx-grade` (new), `lx-pipe` (gpu stage), `lx-semantic`, `lx-app` and the docs named above.

**Report** in `docs/tasks/P5-13-result.md`, written first and updated as you go.

## Amended design (owner, 2026-12-15): colorbalancergb-based, recalibrated
`lx-grade` v1 **is darktable's colorbalancergb grading maths**, starting from our port `ports/lx-op-colorbalancergb`:
- its Filmlight Ych / JzAzBz pipeline, the S/M/H masks and the slope/offset/power structure;
- forked into a versioned LUMINEXIS operator;
- then **recalibrated to our measurements** (P5-04/P5-04b sweeps and the holdout tooling) so the wheel's handles do what
  they show.

**The recalibration levers** (change only what the measurements require, and record each with its evidence):
1. **Hue convention:** the source offsets native H by −30° in Filmlight Ych (`colorbalancergb.c:48-50,1129-1167`).
   Replace it with a per-zone hue correction derived from the measured response, so a handle at wheel hue θ moves the
   display response at θ.
2. **Chroma gain per zone and per hue:** a measured gain curve, so the response magnitude is uniform around the wheel
   and monotonic in radius.
3. **Tonal masks:** reshape the S/M/H opacity masks (the mask evaluation at `colorbalancergb.c:729-751` and nearby)
   toward a partition of unity with narrower crossovers, so the leakage measured in P5-04b (for example, the S handle
   moving midtones as much as shadows) falls under a bound you propose.
   - Keep colorbalancergb's other behaviour (saturation, vibrance, contrast, preserve-luminance) unchanged.
4. **Fit the calibration as a small parametric model,** not a giant table: for example, a Fourier series in hue per
   zone for the hue correction and the gain, plus the mask crossover parameters. Store it as a versioned profile.

**Unchanged from the spec above:** the gates (±5° grey ramp, ±10° photos on held-out directions, monotonic radius,
reported leakage), identity at zero, the CPU reference plus WGSL twin (≤ 1e-6), advice routing and verification, the
wiring and screenshots, and the rules.
- The stock colorbalancergb module and its exact parity port stay untouched and supported.
- `lx-grade` is a separate stage, so a darktable-imported colorbalancergb edit still renders exactly.

**Owner decision (2026-12-19): GPU twin ceiling 1e-5 max abs** (as Filmic/AgX), replacing the 1e-6 written for the
earlier OKLab design; the colorbalancergb maths needs pow and colour-space conversions that the GPU rounds differently.
The error source must be stated in the result.
