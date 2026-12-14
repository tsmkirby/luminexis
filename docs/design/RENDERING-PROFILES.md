# Rendering profiles (owner vision, 2026-12-14) — planned after all modules are ported

**Definition (owner).** A **rendering profile** is a coordinated configuration that defines:
1. **Camera characterization:** input matrix/LUT, dual-illuminant behaviour, a learned camera look (`greycard-match`
   approach), or a user-supplied DCP;
2. **Tone-response curve:** the scene-to-display mapper and its parameters (AgX / Sigmoid / Filmic / Base curve), plus
   any base contrast;
3. **Chromatic transformations:** chromatic adaptation, primaries rotation/inset, hue-specific shifts, and grading
   defaults;
4. **Highlight saturation behaviour:** how chroma rolls off towards white (mapper "preserve chrominance" or hue modes,
   highlight desaturation);
5. **Gamut mapping:** how out-of-gamut colour is compressed for the display and export target (for example OKLab
   destination-aware compression);
6. **Default spatial-frequency response:** capture sharpening, local-contrast and texture defaults.

These are designed **together**, as one look. Today they are independent module settings that only happen to coexist.

## Relationship to what exists
- **Rendering characters** (`docs/ui/DEVELOP-UI.md`) are the **tone-response component** of a profile. A future profile
  picker can grow out of Compare characters (real full-fit renders, hover to preview, click to apply).
- **Camera looks** learned from manufacturer JPEGs (`docs/REFERENCES.md` §3) become profiles' camera-characterization
  components.
- Lightroom profiles and Capture One "base characteristics" are the reference for the idea, and for the final
  benchmark (ADR-002). We take no Adobe or Phase One data.

## Architecture rules to keep NOW, so profiles slot in later without rework
1. **The baseline is a layer.** The semantic layer's "neutral = loaded state" already lets a baseline sit under the user's
   Basic edits.
   - A profile will **replace the baseline**, never write the user's values.
   - Keep compose purely a function of (baseline, semantic state).
   - Never bake user edits into native defaults.
2. **Ownership stays explicit.** Each profile component owns named native fields (CONTROLS.md ownership policy). A profile
   may not write a field a Basic, Mixer or Rendering control owns, except as that control's baseline.
3. **Versioning.** Mappings are already versioned (CONTROLS.md mapping versions).
   - Profiles get a version and a content hash.
   - An edit records the profile ID and version it was made with, so an old edit renders identically after a profile
     update.
4. **The pipeline order is fixed by the engine.** A profile sets parameters, never the stage order (DEVELOP-UI
   principle 2).
5. **Every component must be a ported, native module before profiles ship.** Profiles are gated on the efficiency and
   quality gates (ADR-002) for every stage they touch.

## Owner decisions (2026-12-14)
- **Inheritance:** generic → manufacturer → model. A model profile overrides only what differs from its manufacturer's
  profile, which in turn overrides the generic one.
- **Controls:** one **Amount** slider (blend from neutral to the full profile), expandable into **several coordinated
  controls** for advanced users. This stands unless something more innovative and original, and still intuitive, comes
  up (DEVELOP-UI principle 7).
- **Scope:** global only. Masks never take a profile.

## Still open
- **Authoring.** How profiles are made is undecided, and so are the alternatives. Options to evaluate when the work
  starts:
  - a fit from manufacturer JPEGs (camera look);
  - a fit from colour charts;
  - a fit from reference renders;
  - hand-authored coordinated parameters;
  - deriving them from existing edits;
  - a combination of these.

## Authoring notes (2026-12-14)
- **Confirmed (owner):** at least one profile is **learned from the embedded JPEG** (manufacturer look; `greycard-match`
  approach).
- **Candidate: reference-fitted profiles (black-box fit to the output of Lightroom and Capture One).**
  - **Never** extract, decompile or ship their profile files (DCP/ICC/curves) or code: that is copyright, and the
    licences forbid reverse engineering.
  - **Instead:**
    - feed inputs we made: synthetic linear DNG charts, densely sampling camera RGB across exposures and tagged with each
      camera's make/model/matrices, plus corpus RAWs and edge/sine targets;
    - the owner exports the renders on their licensed software;
    - we fit **our own profile parameters** (camera matrix, tone curve, chromatic shifts, highlight saturation, gamut,
      spatial-frequency defaults), with an optional small residual LUT;
    - the result plugs into Amount, the expanded controls and the inheritance.
  - **Guardrails:**
    - only inputs we created;
    - no trademark names in profile names, and no "identical to X" claims;
    - check the vendors' current licence terms about using exported output;
    - legal review before fitted profiles ship in a public release.
  - **Practical:**
    - Capture One needs a licence (the owner has Lightroom only);
    - chart renders are needed per camera model;
    - verify early that the vendor applies its camera-specific profile to a synthetic DNG.

## Owner direction, round 2 (2026-12-14): the product set and brand-agnostic looks
**Do not replicate every camera model's profiles.** Cover the major brands. **The implementation is brand-agnostic:** a
"Fuji-style" profile can be loaded on a Nikon.

**Two layers (Opus, reconciling this with the inheritance decision):**
1. **Camera characterization** is technical, per camera and automatic, and the user never chooses it. It maps each
   camera's raw colour to a common camera-neutral starting point, using the camera matrices, DNG data and our own
   calibration. **The generic → manufacturer → model inheritance applies here.**
2. **The look** is portable and brand-agnostic: tone, chromatic, highlight, gamut and spatial-frequency defaults, defined
   on the camera-neutral starting point. Any look runs on any camera.

**Planned set:**
- **LUMINEXIS default profiles,** proprietary. They are designed from a **measured comparison** of:
  - Adobe's defaults: Adobe Color, Neutral, Portrait, Landscape, Vivid, Standard;
  - Capture One's defaults: its standard rendering and its base-characteristic curves, such as Film Standard, Film Extra
    Shadow, Film High Contrast and Linear Response.

  They take the best behaviour of each, judged per component: tone, skin, saturation roll-off, highlights, gamut,
  sharpening.
- **Two replicas with generic names:** an Adobe Color-like profile and a Capture One default-like profile.
- **Brand-style looks** for the major brands, usable on any camera.
- **A few creative profiles.**
- **JPEG matching = GreyCard's camera match in a separate Look slot** (owner decision, 2026-12-14, final; it supersedes
  the starting-values solver idea, which the owner judged too inaccurate). It replaces Adobe's "Camera Matching"
  profiles.
  - **The layers (owner, 2026-12-14):** **Profile** (its own Amount) → **Look slot** (the JPEG-match `.cube`, its own
    **Amount**) → **the user's slider edits**. The Look slot is not the profile slot. The sliders start from the matched
    look and edit it.
  - **The physical order that delivers this:**
    - **Plan:** fit the `.cube` display-referred, as GreyCard does. Then lift it to **scene-referred** by conjugating it
      with the active tone mapper, `T⁻¹ ∘ cube ∘ T` (plus Amount). Place it right after the profile's camera
      characterization and **before** the user-edit modules. User exposure, tone and colour edits then genuinely apply on
      top of the look.
    - **Gate:** with every user slider at neutral, the lifted look must reproduce the display-referred fit within a
      measured tolerance.
    - **Risk:** inverting the mapper near white or clipping.
    - **Fallback, if the gate fails:** keep the look display-referred, after tone. The perceived layering stays the same
      (the sliders still start from the matched look), but the edits are then physically upstream of it. Measurement
      decides.
  - **What is fitted:** `greycard-match` (borrowed with attribution, tier 2) fits the **difference between our selected
    profile's render and the embedded JPEG**: a matrix, curves and a 33³ residual lattice, written as a `.cube`. The fit
    pipeline is GreyCard's: `register`, `pairs` (block means, dropping textured and clipped blocks), per-frame `exposure`,
    `fit`, the `grey` check, `cube`, and `radial` (vignetting kept out).
  - **The fit is made against the profile render with every user slider at neutral,** so user edits are never baked
    into the `.cube`.
  - **It is re-fitted when the profile changes,** and cached per (image, camera, profile ID and version).
  - **Amount** blends identity → the full `.cube`, the same convention as the profile Amount.
  - **Pipeline:** the Look slot is a stage in `lx-pipe`. It is scene-referred before the user edits under the plan, or
    after tone under the fallback; see above. LUT loading and application borrow GreyCard's `core/lut.rs` (tier 2), with a GPU twin.
  - darktable-chart is a reference only.

**Naming.**
- Brand and film-stock names (Fujifilm, Classic Chrome, Provia, Velvia, Adobe Color, Capture One, …) are trademarks.
- Profiles get our own generic names. Decide the naming scheme when the work starts.

**The comparison data** comes from the black-box reference rig above: synthetic chart DNGs, corpus RAWs and edge
targets, rendered by the owner through each Adobe default, and through Capture One on a trial licence. It runs when
profile work begins, after porting.
