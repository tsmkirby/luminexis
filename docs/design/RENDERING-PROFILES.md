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

## Open questions (decide when the work starts)
- **Per camera, or per camera family?** Inheritance: generic → maker → model.
- **Coordinated controls.** Should a profile expose an "amount" slider (blend towards neutral), like Lightroom's profile
  amount, or coordinated sub-controls?
- **Authoring.** How profiles are made: a built-in authoring tool (fit from reference renders or colour charts)?
- **Interaction with masks.** Is a profile global only?
