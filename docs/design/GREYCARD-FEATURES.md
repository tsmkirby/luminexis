# GreyCard feature survey: what LUMINEXIS should consider adding

**Source:** GreyCard `master` at `d6410ca` (2026-12-20), surveyed against LUMINEXIS `main` on the same day.

**Scope:** every editing, processing, workflow and interface feature. Library features are covered separately in
[`LIBRARY-FEATURES.md`](LIBRARY-FEATURES.md).

**Method:** two independent read-only surveys, one on editing and processing and one on workflow and interface. Both
are reproduced in full below.

## Shortlist (curated)

The two ranked lists, merged. Features LUMINEXIS already has are marked, and the rest are ordered by value to a
photographer and fit with the touch-the-photo, Live wheel and ChromaScope design.

**Already built (no action):**
- the full-resolution Loupe, and zoom and pan with a Navigator;
- before/after (Y) and the clipping overlay (J);
- the command bar (Ctrl+K);
- read-only XMP import of ratings, labels and keywords.

**Foundations (unlock many other features):**
1. **Saved edit history:** a persistent Edit River with undo, redo and recovery, stored in the app's own catalogue.
   This is already the top gap.
2. **Snapshots and virtual versions:** alternate grades of one photo, without duplicating the RAW.
3. **Copy and paste settings, and batch apply:** selective, across a shoot.
4. **Local adjustment layers:** the base for masks, healing and local edits.

**Editing features:**

5. **AI masks:** subject, sky, person and object, editable, from GreyCard (planned in `MASKS.md`).
6. **White-balance picker and direct tone and colour touch:** a natural extension of touch editing.
7. **Eight-band colour mixer surface:** fits the colour strip and ChromaScope directly.
8. **Profiled denoise** (darktable parity), then **AI denoise** (with a model-licence gate).
9. **Lens correction:** needs the lensfun decision.
10. **Crop and straighten:** touch-driven.
11. **Dehaze and defringe.**
12. **Heal and clone:** as reversible local layers.

**Workflow features:**

13. **Presets and Looks:** with explicit values and a real-render preview.
14. **Export presets and a cancellable export queue.**
15. **Pixel inspector:** pointing at a pixel shows its values on the Live wheel and the strips.
16. **Diagnostics overlays:** labelled clipping, gamut and change maps, readable without relying on colour alone.
17. **Accessibility and translation foundations:** designed into the controls now.
18. **Installer, updates, local logs and onboarding:** part of the release plan.

**Licence cautions** (detailed in both surveys):
- AI model weights must have clear licences.
- GreyCard's compiled-in highlight-fill weights have no stated provenance.
- No Adobe DCP data or decompiled Adobe material may be shipped. Users may load their own profiles.

---

# Part A: editing and processing


**Scope.** GreyCard feature descriptions come from its current README, user guides and Rust/Slint modules. Design notes are cited as implementation/history evidence, not proof that every idea remains current. LUMINEXIS statuses separate engine support from a complete product workflow. Effort is a rough estimate for LUMINEXIS integration (S < 1 week; M 1–3; L 4–8; XL > 8), not a measured estimate.

**Status key:** **Have** = current LUMINEXIS code or accepted design; **Partial** = useful engine subset exists or UI/workflow is incomplete; **Planned** = explicitly planned; **Missing** = not evidenced in the requested docs/code.

## Global light, tone and colour

| Feature | Photographer benefit | GreyCard location | LUMINEXIS status | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Exposure | Brightens/darkens the whole image in EV. | `greycard-edit`, `greycard-engine`; guide `docs/guide/develop.md`; notes 019, 085 | **Have** — bit-exact CPU and GPU port ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | exposure | High | S | **Adapt** — keep precise EV entry and add photo/tone-ribbon touch with live GPU updates. |
| Contrast, highlights, midtones, shadows, whites, blacks | Shapes broad tonal regions and controls endpoints while preserving texture. | Develop guide, “Light”; `greycard-edit/src/levels.rs`; notes 019, 085, 098, 105, 144 | **Partial** — highlights and toneequal are ported; GreyCard’s exact named slider UI is not the LUMINEXIS UI ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md), [SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | tone equalizer, exposure, levels, highlights | High | M | **Adapt** — map the five-region tone ribbon to Blacks/Shadows/Exposure/Highlights/Whites; retain contrast and midtones as precise controls. |
| Auto tone | Uses the image histogram to set exposure, highlights, shadows, whites and blacks in one edit. | Guide “Light”; `greycard-edit/src/auto.rs` | **Missing** — no LUMINEXIS auto-tone workflow evidenced. | exposure/levels auto | Med | M | **Adapt** — preview suggested values and require explicit apply. |
| White balance and neutral picker | Sets temperature/tint, camera WB, auto WB, presets or a sampled neutral. | Guide “White balance”; `greycard-edit/src/white.rs`; notes 010, 055, 095 | **Partial** — temperature/input-colour ports exist, but picker and complete camera-aware controls are not evidenced ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | temperature, color calibration | High | M | **Adapt** — tap a neutral on the photo; use wheel/ring for tint and retain Kelvin/numeric entry. |
| Vibrance and saturation | Changes overall intensity, with vibrance protecting already rich colours and skin more than saturation. | Guide “Color”; edit state; note 060 | **Partial** — fields exist in the colour-balance port; complete controls are not established by STATUS. | colorbalancergb | High | S–M | **Adapt** — retain both named values and let ChromaScope offer optional, explainable advice. |
| Parametric and point curves | Adjusts tonal ranges or builds free RGB/channel curves and colour-vs-luminance curves. | Guide “Curves”; `greycard-slint/ui/widgets/curve-editor.slint`; `greycard-edit/src/curve.rs`; notes 022, 025, 101 | **Partial** — rgbcurve port exists; full curve UI not evidenced ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | rgbcurve, tone curve | High | M | **Adapt** — place advanced curves in Rendering; support photo sampling and full-resolution previews. |
| Colour mixer (8 hue bands, H/S/L) | Changes hue, saturation and luminance for a selected or sampled colour. | Guide “Color mixer”; edit colour state; notes 023, 063, 296 | **Partial** — colorequal and channelmixerrgb ports exist ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | colorbalancergb, color calibration | High | M | **Adapt** — use our photo-derived colour strip as the main surface; keep typed H/S/L as precise fallback ([V2-DESIGN.md](C:/Dev/LUMINEXIS/docs/ui/V2-DESIGN.md)). |
| Black and white / filters | Converts to monochrome and weights colour contributions or applies coloured-filter behaviour. | Guide “Black and white”; `greycard-edit/src/bw.rs`; note 077 | **Partial** — channel-mixer foundation exists; finished monochrome UI is not evidenced. | channelmixerrgb, monochrome | High | M | **Adapt** — use sampled colour strip to set tonal contribution; expose reversible named filter settings. |
| Three-way grading and global tint | Colours shadows, midtones and highlights independently, or tints the full image. | Guide “Color grading” / “Tint”; `greycard-edit/src/grading.rs`, `tint.rs`; notes 026, 083 | **Partial** — native S/M/H grading is accepted and in code; standalone global tint is not evidenced ([V2-DESIGN.md](C:/Dev/LUMINEXIS/docs/ui/V2-DESIGN.md)). | colorbalancergb | High | M | **Adapt** — keep our ChromaScope-driven OKLab wheel and native vector semantics; add global tint only for a distinct need. |
| Looks, LUTs and strength | Applies a camera look, film look or user LUT with blend strength. | Guide “Look”; `greycard-edit-io/src/looks.rs`, `profiles.rs`; notes 078, 127, 235 | **Planned** — user LUT loader is a Tier 2 option, not current parity core ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | lut 3D, lut 1D | High | L | **Adapt** — import user-owned/licensed looks, preview on the photo and record provenance; never bundle Adobe data. |

## Detail, noise and optical corrections

| Feature | Photographer benefit | GreyCard location | LUMINEXIS status | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Profiled raw denoise | Reduces sensor noise using camera/ISO noise profiles. | Guide “Noise”; engine denoise; `greycard-gpu/tests/denoise.rs`; notes 034, 070, 691, 820 | **Planned** — darktable profiled denoise is in port scope ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | denoiseprofile | High | L | **Adopt as is** — optional raw-stage control with darktable oracle parity. |
| Learned raw denoise | Sensor-specific networks reduce noise; fast/balanced/best tiers mix luma and chroma and can replace demosaic. | `greycard-engine/src/ai`, `greycard-ai`; guide “Noise”; notes 034, 037, 067, 070, 731, 820, 857 | **Planned** — plan includes darktable and GreyCard learned denoisers; model provenance/licence gate applies ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | No direct built-in equivalent | High | XL | **Adapt** — opt-in versioned quality mode; local model download; parity output unchanged when off. |
| Learned highlight fill/reconstruction | Reconstructs clipped highlight detail from surrounding image cues when sensor values are lost. | `greycard-engine/src/ai`; design note 719 (“a learned highlight fill: the design”); highlight reconstruction is also covered in `greycard-engine` | **Planned** — darktable highlight reconstruction is in the parity plan; learned fill is only a later quality-mode possibility and `hl-1.bin` provenance must be established ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md), [SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | highlights (multiple reconstruction modes) | High | L–XL | **Adapt** — first deliver darktable-parity reconstruction; evaluate a learned mode separately, opt-in and provenance-cleared. |
| Texture, clarity, structure and dehaze | Changes fine detail, midtone contrast, broad separation or haze. | Guide “Detail”; GPU tests `local_contrast.rs`, `dehaze.rs`; notes 103, 104, 259, 850 | **Partial** — dehaze has a planned port; GreyCard’s local contrast differs from darktable ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md), [SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | local contrast/bilateral, haze removal | High | L | **Adapt** — port dehaze against darktable; evaluate optional clarity/texture for halos and noise before adoption. |
| Capture sharpening | Restores capture/demosaic crispness with strength/radius/threshold and guide. | Guide “Sharpen”; `greycard-gpu/tests/sharpen.rs`; notes 021, 047, 118, 745, 780, 811 | **Have** — exact CPU and GPU port ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | sharpen | High | S | **Adapt** — preserve parity operator; connect guide to photo inspection and Detail panel. |
| Lens profiles | Corrects distortion, vignetting and CA from lens/camera metadata, with manual overrides. | Guide “Lens”; `greycard-lens/src`; `greycard-edit/src/lens.rs`; notes 039, 723, 725, 852, 959 | **Planned** — lensfun is in the geometry/optics plan ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | lens, cacorrect | High | L | **Adapt** — detect lens, show profile source, expose corrections independently and allow explicit manual values. |
| Manual chromatic aberration correction | Shifts red/cyan and blue/yellow fringes independently. | Lens guide; notes 045, 126, 821, 925 | **Planned** — CA is in port scope ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | cacorrect | Med | M | **Adopt as is** — diagnostic fallback beside automatic correction. |
| Defringe | Removes purple/green fringes near high-contrast edges with hue/radius/threshold controls. | Lens guide; engine/GPU defringe; notes 074, 121, 819 | **Planned** — GreyCard option because its defringe is considered stronger than darktable’s ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | raw chromatic aberrations / defringe | Med | M | **Adapt** — let photographer sample the fringe on-photo; keep distinct from CA and verify against oracle. |
| Hot-pixel repair | Replaces sensor defects before detail processing. | Engine raw development; notes 229, 924 | **Planned** — raw-stage scope ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | hot pixels | Med | S–M | **Adopt as is** — safe default, with switch and before/after inspection. |
| Output sharpening and resize | Resizes for delivery and sharpens to the selected output dimensions. | Core/export path; notes 043, 046, 728, 730, 736 | **Planned** — Tier 2 borrow candidate ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | sharpen/export resize | High | M | **Adapt** — preview at target size; separate capture sharpening from output sharpening. |

## Geometry, crop and retouch

| Feature | Photographer benefit | GreyCard location | LUMINEXIS status | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Crop, ratios and composition guides | Frames image to free/custom/common ratios with overlays. | `greycard-edit/src/geometry.rs`; Slint crop handle; guide crop-and-retouch; notes 024, 794, 807 | **Partial** — rawprepare crop foundation is ported, but full product crop UI is not evidenced ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | crop | High | M | **Adapt** — handles directly on the image; ratio/reset in inspector; preserve original and store edit non-destructively. |
| Straighten, rotate and mirror | Levels horizons, turns by quarter turns and mirrors. | Crop guide; `greycard-edit/src/geometry.rs`; notes 024, 031 | **Partial** — flip/crop stage exists; auto-level UI is not evidenced ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | rotate pixels, flip, crop | High | M | **Adapt** — draw level line on photo and pair with precise angle entry. |
| Perspective, shear and stretch | Corrects converging lines and aspect distortion using guides or values. | Crop guide “Perspective”; notes 049, 075, 803, 966 | **Missing** — no implementation cited in LUMINEXIS requested docs/code. | rotate and perspective | Med | L | **Adapt** — use on-photo two-line/four-line guides with crop feedback. |
| Heal and clone | Blends nearby texture or copies a selected source to remove dust/blemishes. | `greycard-edit/src/brush.rs`; crop-and-retouch guide; notes 036, 847 | **Planned** — GreyCard retouch is reference-only; LUMINEXIS local-layer architecture is in PORT-FOCUS. | retouch | High | L | **Adapt** — paint and move source on-photo; each repair is a reversible local layer. |
| Patch fill and learned generative remove | Paints an object area; patch copies nearby content and learned fill synthesizes missing pixels. | `greycard-edit/src/brush.rs`, engine AI; guide “Fill”; notes 034, 036, 102, 719, 729, 826, 871, 916 | **Planned** — no current fill implementation evidenced; local layers/AI architecture planned ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | retouch (patch-based) | Med | XL | **Adapt** — begin with patch repair; later add licensed on-device fill with editable strokes and undo. |

## Masks and local adjustments

GreyCard masks support brush, linear/radial and gradient shapes; AI sky, landscape, subject, object and people/parts selections; local WB, tone, colour and detail; and mask-scoped parade, waveform and vectorscope. Locations: `greycard-ui/src/panel/mask.rs`, `greycard-edit/src/brush.rs`, `greycard-engine/src/ai`, `greycard-slint/ui/panel/mask.slint`; guide `docs/guide/masks.md`; notes 027–030, 058, 081, 116, 170, 175, 252–263, 283, 302, 422.

| Feature | Photographer benefit | LUMINEXIS status | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Brush, linear and radial masks | Defines feathered local areas with editable handles. | **Planned** — GreyCard masking model chosen ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | drawn/parametric masks | High | L | **Adapt** — paint on photo; shared mask weight map drives local layers; scope remains visible. |
| AI subject, sky, object, person/parts masks | Selects semantic regions for selective editing. | **Planned** — subject/object/sky/people, local-only models ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | segmentation masks | High | XL | **Adapt** — explicit generation, visible/refinable mask, local execution, no upload. |
| Local WB, tone, colour and detail | Applies independent adjustments within the selected region. | **Planned** — local adjustment layers are chosen architecture ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)). | blend masks with modules | High | XL | **Adapt** — semantic local layers rather than per-module blendops; preserve global parity. |
| Mask-scoped scopes | Measures only masked pixels in waveform, RGB parade or vectorscope. | **Planned** — GreyCard scopes are a borrow candidate; LUMINEXIS mask/scope workflow is planned ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | scopes plus mask | Med | L | **Adapt** — link active mask to ChromaScope/scopes and keep photo primary. |
| Grain and output sharpen in mask | Adds/removes grain or sharpens only a selected region. | **Missing** — not in current evidence. | blend masks | Low–Med | L | **Skip for first pass** — establish local tone, colour and detail first. |

## Colour management, profiles and display

| Feature | Photographer benefit | GreyCard location | LUMINEXIS status | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Input colour and working space | Converts sensor colour into an editing space while retaining headroom. | Core/engine; notes 006, 017, 084 | **Have** — camera matrix/ICC paths ported; linear Rec.2020 working path ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md), [SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | input color profile | High | — | **Adopt as is** — preserve pipeline and expose diagnostics rather than a casual look control. |
| DCP camera profiles and camera matching | Uses DCP matrices/look tables or learns a camera JPEG look from representative raws. | `greycard-edit-io/src/profiles.rs`; `docs/guide/camera-match.md`; notes 078, 122, 143, 240 | **Planned** — Tier 2 options ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)); no Adobe DCPs to ship. | input color profile / color calibration | High | L–XL | **Adapt** — user-supplied profiles only; camera match is an optional look with held-out validation and ChromaScope checks. |
| User looks, LUTs and presets | Reuses a named colour treatment across photos. | `greycard-edit-io/src/looks.rs`, `preset.rs`; notes 052, 127, 766, 885 | **Planned** — LUT loader is a borrow candidate ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | LUT modules, styles | Med–High | L | **Adapt** — user-authored/imported tables; audit bundled data; store in app’s versioned edit system. |
| Display transform / curve | Maps working values to screen; GreyCard offers per-channel and AgX. | Guide “Display curve”; `greycard-viewport/src/display.rs`; notes 226, 230, 231, 235 | **Partial** — darktable AgX, Sigmoid, Filmic RGB and Base Curve ports exist; custom Rendering UI planned ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | AgX, sigmoid, filmic rgb, basecurve | High | — | **Skip GreyCard’s curve as default** — retain darktable parity; consider its temporary comparison shelf as a UI idea. |
| Monitor ICC | Uses display profile for accurate screen colour. | `greycard-viewport/src/display.rs`; notes 059, 968 | **Partial** — ICC paths exist, but finished monitor-profile workflow is unconfirmed. | display color profile | High | M | **Adapt** — automatic OS profile with clear status, not a distracting manual picker. |
| Soft proof and gamut warning | Previews a target output/printer profile and marks out-of-gamut colours. | `greycard-viewport/src/display.rs`; note 042 | **Partial** — exact CPU path; interactive GPU preview planned ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | softproof, gamut check | High for print | L | **Adapt** — proof toggle with target profile; view-only, never baked into edit values. |
| Print workflow | Sends proofed image/layout to printer. | No dedicated print workflow evidenced in GreyCard README/guide. | **Missing** — no workflow evidenced in requested LUMINEXIS docs/code. | print | Med | XL | **Skip for now** — profiled exports are the prerequisite; printer layout is a separate surface. |

## Effects and merges

| Feature | Photographer benefit | GreyCard location | LUMINEXIS status | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Vignette | Darkens/lightens frame edges with centre, midpoint, feather and roundness. | `greycard-edit/src/vignette.rs`; Effects guide; notes 032, 142, 721, 933 | **Missing** — not evidenced in requested LUMINEXIS scope. | vignette | Med | M | **Adapt** — optional effect; touch to set centre, precise values in inspector. |
| Film grain | Adds size/roughness-controlled grain that follows crop and export scale. | `greycard-edit/src/grain.rs`; notes 033, 069, 752, 899 | **Missing** — not evidenced in requested LUMINEXIS scope. | grain | Med | M | **Adapt** — preview at 1:1 and output scale; reversible Rendering/effect operator. |
| Bloom, halation, diffusion and depth lens blur | Adds glow, film-edge colour, mist or depth-aware defocus. | `greycard-edit/src/effects.rs`, `lens_blur.rs`; notes 873–877, 894 | **Missing** — no equivalent evidenced. | partial bloom/effects; no exact equivalent for all | Low–Med | XL | **Skip initially** — lower priority than colour, masks, optics and retouch. |
| HDR merge | Aligns exposure brackets into a linear DNG that can be edited like a raw. | `greycard-core/src/merge`, `greycard-cli/src/merge.rs`; merge guide; notes 071, 898 | **Missing** — outside current editing core. | hdrmerge | High | XL | **Adapt** — future merge should create a traceable immutable asset and enter parity pipeline. |
| Panorama merge | Aligns overlapping frames and blends seams into a panorama. | `greycard-core/src/merge/pano.rs`, `features.rs`, `seam.rs`; note 071 | **Missing** — not evidenced in current plan/code. | no direct core equivalent | Med | XL | **Skip for current scope** — substantial image-assembly workflow. |
| Focus stack | Aligns focus brackets and selects sharp regions. | Core merge; notes 125, 709, 739, 910 | **Missing** — not evidenced in current plan/code. | no direct equivalent | Med | XL | **Skip for current scope** — niche workflow and substantial validation burden. |

## Export formats and options

| Feature | Photographer benefit | GreyCard location | LUMINEXIS status | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| JPEG, PNG, TIFF, WebP and linear DNG | Writes common delivery formats and high-bit-depth/intermediate outputs. | `greycard-cli/src/export.rs`, engine; export guide; notes 012, 020, 236, 751, 825 | **Partial** — output colour management is ported, complete format workflow not evidenced ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | export | High | L | **Adapt** — prioritize JPEG/TIFF/PNG, bit depth, profile and dimensions. |
| Resize and output sharpening | Scales for delivery and sharpens to output dimensions. | Core/export; notes 043, 046, 728, 730 | **Planned** — Tier 2 borrow candidate ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)). | export resize/sharpen | High | M | **Adapt** — show final pixel dimensions and preview sharpening at that size. |
| Profile, bit depth, quality and metadata | Selects output colour space, precision, compression and metadata policy. | `greycard-ui/src/panel/export_menu.rs`; engine export; notes 017, 040, 051, 652 | **Partial** — ICC output exists, complete export-sheet UI not evidenced ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md)). | export | High | M | **Adapt** — clear sRGB/wide-gamut choice, embedded profile, metadata and author/copyright controls. |
| Batch, presets, naming, overwrite and queue | Applies one export setup to many images predictably. | `greycard-ui/src/panel/export_menu.rs`, `export_queue.rs`; notes 020, 043, 068, 262, 301, 308, 945 | **Missing** — full LUMINEXIS queue not evidenced. | export | High | L | **Adapt** — integrate with edit river/app store; keep originals immutable and avoid source-adjacent edit sidecars. |
| Print layout/printer output | Places images on paper with printer-specific settings. | No dedicated print module identified in current GreyCard guide/source survey. | **Missing** | print | Med | XL | **Skip for now** — embedded-profile exports are the essential deliverable. |

## Ranked top 15 to think about adding

Rank reflects LUMINEXIS product value and parity goals, not GreyCard code size.

1. **AI subject/sky/object/person masks** — broad selective-edit value; local, editable masks fit PORT-FOCUS.
2. **Local adjustment layers** — foundation for masks; keep global parity modules distinct.
3. **White-balance picker and direct tone/colour touch** — high-frequency edits that make “touch the photo” concrete.
4. **Eight-band colour mixer surface** — direct fit with the colour strip and ChromaScope.
5. **Profiled raw denoise** — useful across high-ISO workflows and a darktable parity target.
6. **Learned raw denoise** — image-quality upside; gate on model provenance and licence.
7. **Lens profile correction** — automates routine distortion, vignetting and CA work.
8. **Auto tone with preview/apply** — useful starting point while retaining photographer control.
9. **Crop and straighten** — essential finishing controls and naturally touch-driven.
10. **Dehaze and measured local contrast/texture** — common landscape/detail needs; do not claim GreyCard local contrast is parity.
11. **Defringe** — compact quality fix; sourcing assessment says GreyCard’s implementation is stronger than darktable’s.
12. **Heal/clone** — practical retouching as reversible local layers.
13. **DCP profiles and camera-match looks** — useful only with licensed/user-provided data and held-out validation.
14. **Soft proof and gamut warning** — valuable for output; interactive GPU preview remains a gap.
15. **Output resize and sharpening** — ties detail to final delivery dimensions.

HDR/panorama/focus merge, perspective, generative fill, film effects and printing are useful but larger adjacent workflows or lower priority than these core additions.

## GreyCard features that are weak or that LUMINEXIS already does better

- **Default finish is not our target.** GreyCard defaults to a per-channel curve and opens about 0.8 EV brighter than the compared darktable default. LUMINEXIS has darktable AgX, Sigmoid, Filmic RGB and Base Curve ports; keep them as parity reference ([STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md), [SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)).
- **GreyCard CPU processing is not a parity source.** The LUMINEXIS investigation records camera-dependent brightness/colour departures. Reuse only as a versioned option/reference and verify against darktable ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)).
- **Camera match is a starting look, not a universal profile.** It needs representative frames and camera JPEG settings. Keep optional and report held-out error (GreyCard `docs/guide/camera-match.md`).
- **AI models carry separate distribution obligations.** GreyCard downloads weights on request; LUMINEXIS PORT-FOCUS requires individual licence checks, no non-commercial weights, local processing and provenance for blobs.
- **GreyCard sidecars conflict with LUMINEXIS storage rules.** GreyCard writes edits beside originals by default; LUMINEXIS requires immutable originals and app-managed edits ([PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)).
- **Interactive soft proof is incomplete on GPU.** The exact CPU operation is useful, but STATUS calls the GPU preview planned.
- **Its masks are a strong idea, not a pipeline/UI to copy wholesale.** LUMINEXIS chose shared semantic masks/local layers rather than darktable per-module blendops, with the photo and ChromaScope as primary surfaces ([V2-DESIGN.md](C:/Dev/LUMINEXIS/docs/ui/V2-DESIGN.md), [PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md)).
- **ChromaScope/Live wheel is our differentiator.** GreyCard has ordinary grading wheels and mask scopes; LUMINEXIS has photo-derived wheel, native OKLab vector grading and explicit harmony advice ([V2-DESIGN.md](C:/Dev/LUMINEXIS/docs/ui/V2-DESIGN.md)).

## Licence and provenance cautions

1. GreyCard states **GPL-3.0-or-later** in its README. Any copied code needs compatibility review, copyright/header attribution and an entry in `docs/THIRD_PARTY.md`; useful code is not automatically cleared.
2. LUMINEXIS’s rule is darktable as source/oracle for parity modules. GreyCard CPU code is not a parity substitute; its WGSL may be studied as a GPU reference, with attribution when copied ([SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md)).
3. **Never ship Adobe DCP data or decompiled Adobe material.** DCP support must use user-supplied or independently licensed files. The same caution applies to LCP: support photographers’ own installed profiles only where their licence permits; do not bundle or redistribute.
4. GreyCard models have distinct licences/provenance. PORT-FOCUS names BiRefNet (MIT), SAM, DA3, LaMa and RoRem for individual review; prompt before download, exclude non-commercial weights, and check exact weight file/source/version/terms.
5. The sourcing plan flags `hl-1.bin` highlight-fill weights for provenance confirmation. Do not copy or redistribute until resolved.
6. Review dependencies and datasets independently. GreyCard’s GPL status does not grant rights to camera JPEGs, profiles, weights, presets or test images shipped alongside source.

## Source map

- GreyCard feature descriptions: `docs/guide/develop.md`, `masks.md`, `crop-and-retouch.md`, `export.md`, `camera-match.md`, README.
- GreyCard implementation landmarks: `crates/greycard-edit`, `greycard-engine`, `greycard-core`, `greycard-ai`, `greycard-lens`, `greycard-viewport`, `greycard-edit-io`, `greycard-ui`, `greycard-slint/ui/panel`.
- LUMINEXIS comparison: [STATUS.md](C:/Dev/LUMINEXIS/docs/STATUS.md), [V2-DESIGN.md](C:/Dev/LUMINEXIS/docs/ui/V2-DESIGN.md), [SOURCING.md](C:/Dev/LUMINEXIS/docs/SOURCING.md), [PORT-FOCUS.md](C:/Dev/LUMINEXIS/docs/PORT-FOCUS.md), [S5-greycard.md](C:/Dev/LUMINEXIS/docs/phase0/S5-greycard.md).

---

# Part B: workflow, interface and platform


Scope: GreyCard source tree at the supplied master revision (2026-12-20), compared with LUMINEXIS on the same date. This is a source and documentation inventory, not a runtime verification. “Have” means implemented in LUMINEXIS code; “partial” means a limited implementation exists; “planned” means an explicit design/roadmap requirement exists but is not implemented; “missing” means no implementation or committed requirement was found in the named sources. GreyCard guide chapters describe user-visible behavior; notes are linked by their § numbers in `docs/notes.md`. GreyCard paths below are relative to `C:\Dev\LUMINEXIS\spikes\s5_greycard\src`.

LUMINEXIS evidence comes from `C:\Dev\LUMINEXIS\docs\ui\DEVELOP-UI.md`, `V2-DESIGN.md`, `CONTROLS.md`, `STATUS.md`, `SOURCING.md`, `PORT-FOCUS.md`, and `luminexis/crates`. The Library inventory deliberately excludes the extensive library filtering, culling and organization survey in `docs/design/LIBRARY-FEATURES.md`; import/ingest items below are limited to workflow/platform gaps not covered there.

## 1. Edit history, undo, snapshots and versions

| Feature | What it does for the photographer | GreyCard location | LUMINEXIS status and evidence | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Per-frame edit history and undo/redo | Records each meaningful edit so an operation can be stepped back or forward. | `crates/greycard-edit`; `crates/greycard-edit-io`; UI `crates/greycard-slint/ui/panel/history.slint`; guide `docs/guide/presets-and-history.md`; §53, §627, §631. | **Partial** — semantic edit state and live edit plumbing exist (`lx-semantic`, `lx-app/src/edit.rs`, `lx-dtbridge`), but there is no durable, user-facing history list/undo stack in supplied app code. `DEVELOP-UI.md` lists undo as a requirement. | Global undo stack (`common/undo.c`), history stack per image (`develop/develop.c`). | High | L | **Adapt** — make each touch, advice application and batch paste one named, inspectable step in the Edit River. Keep edits in the app store, not beside originals (`SOURCING.md`). |
| Edit River with preview and branch preservation | Scrubs prior states on the photo; editing from an older state creates a branch instead of erasing later work. | `crates/greycard-slint/ui/panel/history.slint`; `docs/guide/presets-and-history.md`; §53, §631. | **Planned** — explicit in `DEVELOP-UI.md` and `V2-DESIGN.md` §Edit river; docs distinguish requirements from prototype coverage. | History stack plus undo/redo; no directly equivalent visual branch river. | High | L | **Adapt** — preserve branches with thumbnails and scrub previews; show active scope and exact named values. |
| Snapshots/pins | Saves a named checkpoint of the current look without changing the source. | `ui/panel/history.slint`; `docs/guide/presets-and-history.md`; §53, §290, §305. | **Planned** — `DEVELOP-UI.md` has snapshots in the left pane/Edit River; `V2-DESIGN.md` specifies amber pins. No persistent snapshots UI/store found in current `lx-app`. | Duplicate/duplicate virgin and history states can preserve alternatives, but no same pin-on-river behavior. | High | M | **Adapt** — snapshot semantic state in the app store and preview it on the photo; restore explicitly and keep the original immutable. |
| Virtual copies/versions | Keeps distinct edits of one source frame, each separately named and exportable. | `crates/greycard-edit`, `greycard-library`; guide `docs/guide/presets-and-history.md`; §309, §312, §313, §317, §319, §320. | **Partial** — `lx-library` schema has `edits` pointers, but no versions UI/workflow; `LIBRARY-FEATURES.md` records versions as partial. | Duplicate image (`libs/duplicate.c`), duplicate virgin. | High | L | **Adapt** — create app-store virtual versions with clear names, independent histories and quick A/B access; do not mirror `.gcd` sidecars. |
| Compare versions/frames | Shows alternatives together at matched zoom so a photographer can judge detail and look. | `crates/greycard-ui` compare code; `crates/greycard-viewport`; `docs/guide/culling.md`; §320, §457. | **Partial** — Library deck/expanded compare is limited; `LIBRARY-FEATURES.md` says up to eight adjacent frames. Develop “Compare characters” is planned in `DEVELOP-UI.md`/`V2-DESIGN.md`. | Culling view (`views/culling.c`) with fixed/dynamic comparison. | High | M | **Adapt** — use synchronized real-render comparisons with Live wheel/ChromaScope context and direct “apply this” choice. |
| Before/after | Temporarily compares the current render to the unedited or prior state. | `crates/greycard-ui`; `crates/greycard-viewport`; `docs/guide/develop.md`; §64 and later compare notes. | **Planned** — V2 specifies hold-backslash and Y cycling; no completed photo compare feature is claimed by current app status. | `\\` before/after in darkroom; split compare. | High | S | **Adapt** — make held before view immediate, retain synchronized zoom and never stall touch feedback. |
| Copy/paste and sync settings | Copies selected develop values to other frames, with control over what transfers. | `crates/greycard-edit`; `crates/greycard-ui`; `docs/guide/presets-and-history.md` (“Several frames at once”); §162. | **Missing** — `LIBRARY-FEATURES.md` says copy/paste edit history is absent; no current edit batch action. | Copy/paste history, selective copy (`libs/copy_history.c`); apply style. | High | M | **Adapt** — selective “copy values” near the Live wheel; show destination scope and preserve per-frame identity settings by default. |
| Batch processing | Applies one action to a selection and handles long work as visible jobs. | `crates/greycard-ui`; `docs/guide/presets-and-history.md`; export queue in `docs/guide/export.md`; §498, §157. | **Partial** — GreyCard describes batch presets, but LUMINEXIS multi-select is only planned Library work; no export queue in current app. | Batch copy/paste, styles, export queue. | High | L | **Adapt** — start with selected-frame preset/value application and cancellable render/export queue; report per-frame failures and keep edits versioned. |

## 2. Presets and edit reuse

| Feature | What it does for the photographer | GreyCard location | LUMINEXIS status and evidence | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Selective develop presets | Applies chosen sections or controls while leaving unrelated settings intact. | `crates/greycard-edit`; `crates/greycard-ui`; `docs/guide/presets-and-history.md`; `presets/`; §52, §162. | **Planned** — no preset manager in current `lx-app`; looks and named values are design concepts in `DEVELOP-UI.md`, `V2-DESIGN.md`. | Styles/presets (`libs/styles.c`), module presets. | High | M | **Adapt** — presets write visible named semantic values and preview as real renders; let users choose which tone/colour/optics values transfer. |
| Preset manager: save, rename, replace, delete, restore | Organizes user looks and shipped presets without hiding their actual values. | `crates/greycard-ui`; `crates/greycard-edit`; `docs/guide/presets-and-history.md`; §330. | **Planned** — Looks/presets appear in design, not current `lx-app` implementation. | Preset/style management in darkroom modules. | Med | M | **Adapt** — keep a compact Looks shelf and show explicit controls it sets; no opaque effect stack. |
| Preset preview, favorites and groups | Previews looks without committing and keeps common ones close. | `docs/guide/presets-and-history.md`; `docs/notes.md` §327, §575; `crates/greycard-ui`. | **Planned** — V2 requires hover/focus preview and explicit apply for looks/advice; favorites/groups are absent in LUMINEXIS sources. | Module-level presets/favorites; no same unified photo preview. | Med | M | **Adapt** — preview on the real photo at full fit resolution with ChromaScope context; keep organization lightweight. |
| Export presets and queue | Reuses output settings and queues multiple exports. | `crates/greycard-ui`; `docs/guide/export.md`; §157. | **Missing** — no export UI/queue in current app. | Export jobs and presets (`libs/export.c`). | High | L | **Adapt** — user-chosen destination only; show cancellable jobs with retry and preserve profile/licence rules. |

## 3. Viewport and photo inspection

| Feature | What it does for the photographer | GreyCard location | LUMINEXIS status and evidence | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Zoom, pan, fit/fill and pointer-centred zoom | Inspects detail and navigates large images without losing the subject. | `crates/greycard-viewport`; `crates/greycard-ui`; `docs/guide/develop.md`; §28, §64, §402. | **Partial** — `lx-app/src/zoom.wgsl`, `controller/loupe.rs`, `tests/zoom.rs` cover foundations; full V2 smooth pointer zoom/pan and persistence are in `V2-DESIGN.md` (“Canvas zoom and pan”). | Darkroom zoom controls and navigator. | High | M | **Adapt** — wheel/pinch zoom toward pointer, keep 1:1 handy and retain photo position while working. |
| Loupe | Shows a full-resolution region under pointer to judge focus and fine texture. | `crates/greycard-viewport`; `crates/greycard-ui`; `docs/guide/develop.md`; §169, §542. | **Partial** — `lx-app/src/loupe.rs`, `loupe.wgsl`, `tests/loupe*.rs` exist. Circular 640 px, hold-Z/toggle and full-resolution GPU-resident behavior are specified in `V2-DESIGN.md` (Loupe). | Darkroom navigation zoom/loupe. | High | M | **Adapt** — preserve 100% pixel sampling and touch support; connect to inspector and clipping state. |
| Navigator mini-map | Shows whole frame and current viewport; dragging the box pans. | `crates/greycard-viewport`; UI navigator panel; `docs/guide/presets-and-history.md`; §44, §54, §588. | **Planned** — V2 specifies a mini-map while zoomed beyond Fit; no navigator widget found in current `lx-app`. | Darkroom navigation panel. | Med | M | **Adapt** — use a restrained temporary mini-map; keep photo dominant and viewport box draggable. |
| Clipping warning overlays | Reveals pixels at black/white limits while editing. | `crates/greycard-viewport/src/render`; `docs/guide/develop.md`; §41, §392. | **Planned** — clipping is a labelled stage/diagnostic in V2, not yet evidenced as shipped in `lx-app`. | Highlight/shadow clipping indicators in darkroom. | High | S | **Adapt** — pair colour with labels/icons and allow overlay with loupe/before-after; do not tint photo during normal touch edits. |
| Focus peaking | Highlights sharp edges to help assess focus in a loupe or cull. | `crates/greycard-viewport/src/render/peaking.rs`, `peaking.wgsl`; §542. | **Missing** — no current implementation or explicit LUMINEXIS design requirement found. | Focus peaking in culling/preview. | Med | M | **Adapt** — optional inspection overlay, disabled during colour-touch gestures; use as a focus aid, not a render adjustment. |
| Guides and on-photo overlays | Shows crop, leveling/perspective and diagnostic guides over the image. | `crates/greycard-ui`; `crates/greycard-viewport`; `docs/guide/develop.md`; §75, §550. | **Partial** — touch, pixel inspector, tone/colour strips and diagnostics are planned in `DEVELOP-UI.md`; current `lx-app` has photo/loupe and colour-touch foundations. | Crop/straighten overlays and guides in darkroom. | High | M | **Adapt** — overlays should be actionable: a sampled pixel exposes its tone zone/hue and relevant control; diagnostic marks are labelled. |
| Scopes and colour analysis | Reads tonal and colour distribution for exposure and grading decisions. | `crates/greycard-viewport/src/scope.rs`, `scope.wgsl`; `docs/guide/scopes-and-color.md`; §147, §388. | **Partial** — ChromaScope analysis exists in `lx-chroma`; Live wheel/vectorscope work is documented, but not the complete scope set (`PORT-FOCUS.md`). | Histogram, waveform, vectorscope (`libs/histogram.c`, scopes). | High | M | **Adapt** — make Live wheel and ChromaScope’s photo-derived hue/chroma view primary; add conventional scopes only where they answer a distinct question. |

## 4. Keyboard, customization and preferences

| Feature | What it does for the photographer | GreyCard location | LUMINEXIS status and evidence | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Keyboard shortcuts and rebinding | Makes frequent editing and culling actions fast and discoverable. | `crates/greycard-ui/src/keys.rs`; `crates/greycard-slint/ui/panel/keys-sheet.slint`; `docs/guide/settings.md`; §183, §550. | **Partial** — `lx-app` handles current interactions; `DEVELOP-UI.md` and `CONTROLS.md` define broad keyboard paths, but no complete shortcut registry/rebinding UI is evidenced. | Configurable shortcuts (`key.accel`, `shortcuts.c`). | High | M | **Adapt** — every touch operation gets keyboard/numeric access; preserve photo-first shortcuts and avoid collision with Ctrl+Z and command search. |
| Command palette / command bar | Finds controls and runs deterministic edits without panel hunting. | GreyCard has key/action sheet, no comparable command palette; `crates/greycard-ui/src/keys.rs`. | **Planned** — Ctrl+K control search and deterministic commands are explicit in `DEVELOP-UI.md`, `V2-DESIGN.md`, and parser `lx-semantic/src/command.rs`; full UI integration not shown complete. | No close equivalent; shortcuts and module search are separate. | High | M | **Adapt** — command surface for values, tools and inspection; parsed commands write canonical semantic state and named history. |
| Panel order, collapse and workspace layout | Fits panels to a screen and preferred task. | `crates/greycard-slint/ui/panel`; `docs/guide/settings.md`; §48, §155, §178, §449. | **Partial** — V2 specifies collapsible intent cards and persisted panel order/reset, with keyboard and screen-reader reorder; some panels exist in `lx-app/ui`, but a full workspace system is not evidenced. | Module panel ordering and collapsing in darkroom. | Med | M | **Adapt** — default to photographic intent order; allow rearrangement/collapse as presentation only, never changing processing order. |
| Themes, canvas surround and contrast | Makes UI comfortable while preserving accurate image judgement. | `crates/greycard-slint` theme tokens; `docs/guide/settings.md`; §404. | **Planned** — V2 defines neutral surfaces, focus/advice accents, and black/18% grey/white surround; no complete settings/theme implementation found. | Dark/light UI themes and darkroom background colour. | Med | M | **Adapt** — prioritize neutral chrome and selectable black/grey/white surround; pair semantic colours with icons/text. |
| Preferences/settings | Controls interface, rendering, storage, cache and accessibility behavior. | `crates/greycard-ui/src/settings.rs`; Settings UI; `docs/guide/settings.md`; §449. | **Partial** — app settings/controllers exist for current controls; V2 names sample size and panel-order persistence. Full preferences sheet not evidenced. | Preferences (`preferences.c`). | Med | M | **Adapt** — persistent user-level choices belong in preferences; photo-specific state belongs in app edit storage. |
| Multi-monitor | Places image and panels on separate displays or remembers window placement. | `docs/guide/settings.md` documents saved window geometry and missing-monitor fallback; no detachable secondary panel documented. | **Partial** — wide layout and responsive ultrawide behavior in `V2-DESIGN.md`; no multi-window/monitor support found. | Separate darkroom second window / dual-display modes. | Low | L | **Adapt** — first use wide screens well; add detachable scopes/panels only if workflow evidence supports it. |

## 5. Interoperability, metadata and ingest gaps

| Feature | What it does for the photographer | GreyCard location | LUMINEXIS status and evidence | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Sidecar edit storage and conflict safety | Keeps edits separate from raw pixels and handles external edits or failed saves. | `crates/greycard-edit-io`; `docs/guide/library.md` (“Where your edits live”); §120, §153, §161, §207, §220, §223, §233, §640. | **Planned** — LUMINEXIS policy says originals immutable, app-owned edit store, no sidecars beside originals (`SOURCING.md`); app persistence incomplete. | XMP sidecars (`common/imageio.c`, `common/metadata.c`). | High | L | **Adapt** — use transactional app-owned storage with recovery/conflict reporting; do not adopt `.gcd`-beside-raw default. |
| XMP metadata read/write compatibility | Carries ratings, labels and keywords to other cataloguing applications. | `crates/greycard-edit-io`; `crates/greycard-library/src/xmp*`; `docs/guide/library.md`; §124, §535, §593. | **Partial** — `lx-library/src/xmp.rs` exists for metadata reading; writing is forbidden by LUMINEXIS sourcing policy, broader round-trip compatibility not evidenced. | XMP read/write and metadata synchronization. | High | M | **Adapt** — read XMP/IPTC on import/rescan; keep app-owned edits canonical and never write adjacent sidecars; export metadata explicitly. |
| Lightroom Classic catalog and XMP develop import | Moves existing ratings, metadata and compatible edits into the new editor. | `crates/greycard-edit-io`; `docs/guide/import.md`; §79, §329, §337, §370, §535. | **Planned** — `SOURCING.md` names Lightroom/XMP import as migration; no importer exists in `lx-*` code. | No catalog importer; darktable reads XMP develop settings and metadata. | Med | L | **Adapt** — report exact, approximate and unsupported fields; preserve originals and never depend on Adobe assets/services. |
| RawTherapee/ART profile import | Reuses existing `.pp3` or `.arp` edit as a starting point. | `crates/greycard-edit-io`; `docs/guide/library.md`; `fuzz/corpus/pp3`; related notes. | **Missing** — not identified in LUMINEXIS sourcing or code; migration work is around Lightroom/XMP, not these formats. | No direct profile importer; darktable can read XMP but not this workflow. | Low | L | **Skip** — prioritize interoperable XMP and app-owned edits; importing these profiles is costly and approximate. |
| DNG export and generated interchange files | Produces a rendered/linear DNG for downstream software. | `crates/greycard-render`, `greycard-edit-io`; `docs/guide/export.md`; §12, §523. | **Missing** — no export feature in current app. `SOURCING.md` treats DNG opcode/warp reading separately from export. | DNG export via image export. | Med | L | **Adapt** — consider after ordinary export; distinguish rendered DNG from original RAW and document embedded profile/provenance. |
| IPTC/XMP title, caption, creator, rights and keywords editing | Adds searchable descriptions and delivery metadata. | `crates/greycard-ui` metadata panel; `crates/greycard-library`; `docs/guide/library.md`; §124, §350. | **Missing** — no metadata/keyword editor in current UI. `lx-library/src/metadata.rs` and `xmp.rs` are foundations only. | Metadata editor and tagging (`libs/metadata.c`, `libs/tagging.c`). | High | M | **Adapt** — edit in catalogue/app store, show mixed values for multi-select and keep source metadata read-only until explicit export. |
| Keyword vocabulary/autocomplete | Reuses consistent names and reduces typing. | `crates/greycard-ui/src/panel/words.rs`; `docs/guide/library.md`; §350. | **Missing** — no keyword UI; `lx-library` tag table is unused per `LIBRARY-FEATURES.md`. | Hierarchical tags and autocomplete (`libs/tagging.c`). | Med | M | **Adapt** — type-ahead against catalogue with portable hierarchical paths. |
| Capture-time correction | Fixes camera clock offsets for consistent sequences and metadata. | `crates/greycard-ui/src/panel/time_shift.rs`; `docs/guide/library.md`; §355. | **Missing** — no implementation/design identified. | Date/time shift and geotagging tools. | Med | M | **Adapt** — store reversible per-frame/camera offset and use it in grouping and export. |
| Tethering and card ingest | Imports as a camera captures or copies card files into a managed destination. | No GreyCard tethering feature found in guide/crates; darktable supports tethering. | **Missing** — deferred/skip in `LIBRARY-FEATURES.md`; LUMINEXIS policy centers read-only in-place scans. | Camera import and tethering (`libs/import.c`, `views/tethering.c`). | Low | XL | **Skip for now** — large device-specific workflow outside read-only library and editing focus. |

## 6. Extensibility, access and localization

| Feature | What it does for the photographer | GreyCard location | LUMINEXIS status and evidence | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Plugins and scripting API | Lets third parties add tools, automate work or connect a studio workflow. | GreyCard has CLI (`crates/greycard-cli`) and scripting utilities, but no user plugin API documented in `docs/guide`; no stable plugin host found. | **Missing** — no plugin or scripting API found; current scope prioritizes port parity (`PORT-FOCUS.md`). | Lua scripting and Lua-based modules (`lua/`, `docs/lua_api`). | Low | XL | **Skip** — defer until edit schema/API stability and security model are established; a documented CLI may serve batch needs first. |
| Accessibility | Makes controls operable with keyboard, screen reader, contrast and motion preferences. | Slint accessible labels/focus in `crates/greycard-slint`; translation docs mention screen-reader strings; `docs/guide/settings.md`; §48. | **Partial** — V2 requirements include keyboard reachability, focus outline beyond colour, icons+labels and reduced motion; `DEVELOP-UI.md` defines keyboard paths; broad screen-reader implementation/audit not found. | GTK accessibility, keyboard controls, UI scaling/contrast preferences. | High | M | **Adapt** — semantic names/values, predictable focus, keyboard equivalent and no colour-only diagnostics for each wheel/touch control. |
| Translation/localization | Presents interface in photographer’s preferred language. | `translations/*.po`, `translations/greycard.pot`, `docs/translating.md`, `crates/greycard-i18n-probe`; catalogs include de, es, fr, it, ja, ko, nl, pl, pt_BR, zh_CN, zh_TW. | **Missing** — no translation catalogs or localization layer found in `lx-app` sources. | gettext UI translation (`po/`). | Med | L | **Adapt** — localize interface and accessibility names together; maintain a glossary for colour-science terms. |

## 7. Packaging, updates, help and performance

| Feature | What it does for the photographer | GreyCard location | LUMINEXIS status and evidence | darktable equivalent | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|---|
| Installer and platform packaging | Installs assets, file associations and an uninstall path cleanly. | `packaging/windows/`, `packaging/linux/`, `packaging/dmg/`, `scripts/package.sh`, `docs/building.md`; §110, §619. | **Missing** — no production installer found in supplied LUMINEXIS docs/code. Windows-first direction is in `AGENTS.md`. | Windows/macOS/Linux packages, installers and portable builds. | High | L | **Adapt** — Windows-first signed installer; file association opt-in and uninstall leaves user edits alone. |
| Update check | Tells users a release exists without silently changing the app. | `crates/greycard-version`; `docs/guide/settings.md` (“Updates”); §186. GreyCard checks at most daily and opens release page; it does not auto-install. | **Missing** — no update checker found. | Release/update guidance and package-manager updates. | Med | M | **Adapt** — opt-out check after release infrastructure exists; show version/notes and leave install action to user/system. |
| Crash reporting and logs | Helps diagnose failures and recover work. | Settings guide documents rotating local logs; `docs/release-checks.md`; no automatic crash upload described. | **Partial** — `STATUS.md` records intermittent GraphicsMagick crashes in headless tests, a dependency issue, not a user-facing reporter. No telemetry/upload found. | Local logs and crash backtraces. | Med | M | **Adapt** — start with local privacy-conscious diagnostics and recovery; never upload paths/images by default. |
| Onboarding/help | Helps users learn concepts, shortcuts and first steps. | `docs/user-guide.md`, `docs/guide/*.md`, `docs/notes.md`; §533 says Help opens docs in desktop browser. | **Missing** — no onboarding or in-app help found in current LUMINEXIS UI. | Manual, tooltips, module help. | Med | M | **Adapt** — teach photo-first gestures in context; short walkthrough and searchable key reference. |
| Thumbnail and preview caches | Makes repeat browsing responsive and can support offline culling. | `crates/greycard-library`; `crates/greycard-ui`; `docs/guide/library.md` and settings; §163, §210, §495. | **Partial** — `lx-library/src/thumbnails.rs` exists and UI has background worker/render path; no-reduced-preview rule and full-fit cache/GPU design are in `DEVELOP-UI.md`/`V2-DESIGN.md`. Offline previews/configurable cache not evidenced. | mipmap cache and thumbnails (`common/mipmap_cache.c`). | High | L | **Adapt** — cache full-fit preview intermediates for instant real renders; keep originals untouched and cache safely rebuildable. |
| Background jobs and progress | Keeps scans, previews and exports from blocking photo interaction. | GreyCard background worker/queues in `crates/greycard-ui`; `docs/guide/settings.md`, `library.md`, `export.md`; §215, §498. | **Partial** — `lx-app/src/worker.rs` and hybrid worker exist; async rendering/scanning present. No general visible jobs queue found. | Job queue and background pipeline. | High | M | **Adapt** — jobs cancellable, revision-tagged and stale-result-safe; show progress when useful. |
| GPU/caching performance | Makes photo feedback immediate at full useful resolution. | `crates/greycard-viewport`, `greycard-gpu`; `docs/guide/settings.md`; §392, §495. | **Partial** — substantial CPU/GPU parity work (`STATUS.md`, `lx-pipe`), GPU preview and loupe foundations. V2 p95 ≤150 ms is a design target, not a proven overall UI result. | OpenCL pipeline and mipmap cache. | High | L | **Adapt** — use persistent GPU/cached renders instead of downsampled previews; retain parity requirements. |
| Multi-resolution / nearby preview scheduling | Prepares likely next frames so culling does not wait on raw decode. | GreyCard local previews/background scheduling in `crates/greycard-library`; `docs/guide/library.md`; §210, §215, §495. | **Planned** — previews/caching are explicit; adjacent-frame prefetch not evidenced complete. | mipmap/cache scheduling. | High | L | **Adapt** — prioritize selected frame, adjacent strip frames and current zoom region; cancel stale requests on navigation. |

## Ranked top 15 “should think about adding”

Ranking weighs photographer value, strategic fit with the touch-the-photo/Live wheel/ChromaScope design and prerequisites. Several entries are already planned; they still merit product attention because they are central gaps.

1. **Persistent Edit River with undo/redo and non-destructive branching** — gives every on-photo gesture a safe, inspectable path.
2. **Before/after and synchronized compare** — essential for judging a colour or tone change at the same detail scale.
3. **Snapshots and virtual versions** — retain alternate grades without duplicating or changing the raw.
4. **Selective copy/paste and batch application** — makes a good Live wheel or ChromaScope-led edit reusable across a shoot.
5. **Selective, previewable presets/Looks** — explicit values, real render preview and no opaque effects stack.
6. **Full-resolution loupe plus responsive zoom/pan** — needed to verify edits and focus without losing context.
7. **Pixel inspector linked to Live wheel and tone/colour strips** — point at a pixel, understand what it is, then change its relevant controls.
8. **Labelled clipping, gamut and change-map overlays** — diagnostics should be visible and understandable without colour alone.
9. **Cancellable background rendering, preview cache and visible jobs** — makes full-resolution feedback practical while keeping the interface responsive.
10. **Command palette and complete keyboard path** — makes advanced controls discoverable and preserves precision.
11. **App-owned transactional edit storage with recovery** — protects edits while honoring immutable originals and avoiding adjacent sidecars.
12. **Read-only XMP/IPTC import plus metadata/keyword editing in catalogue** — supports migration and delivery metadata without sidecar writes.
13. **Export presets and cancellable export queue** — completes edit-to-delivery workflow.
14. **Accessibility and localization foundations** — semantic focus/announcements, reduced motion and translated terms should be designed into controls now.
15. **Windows installer, release/update path, local logs and onboarding** — makes the technical editor usable and supportable.

## GreyCard features that are weak, absent, or already better handled by LUMINEXIS

- **GreyCard does not document a plugin API.** It has a CLI and scripts, but no stable third-party extension contract was found. Do not count that as a feature to port.
- **GreyCard has no comparable ChromaScope-driven Live wheel or pixel-to-control model.** LUMINEXIS V2 connects the photo, tone/colour ribbons, pixel inspector and Live wheel; that is more distinctive and should lead the interface.
- **GreyCard uses conventional panels and preset/history lists.** LUMINEXIS already has a stronger design direction: photo-first touch, visible named values, ghost advice, full-fit comparisons and keyboard/numeric paths.
- **GreyCard writes `.gcd` sidecars beside raws by default and can optionally write XMP.** This conflicts with LUMINEXIS’s app-owned edit store and no-sidecars-beside-originals rule (`SOURCING.md`). Reuse interaction ideas, not this storage policy.
- **GreyCard versions and collections depend on its sidecar/index model.** LUMINEXIS should keep version lineage in its own catalogue/store, with content identity for moves.
- **GreyCard’s local 2048 px previews are useful for offline culling but are not LUMINEXIS editing truth.** LUMINEXIS forbids reduced-resolution interaction previews; caching/GPU work should meet its p95 target (`DEVELOP-UI.md`, `V2-DESIGN.md`).
- **GreyCard’s catalog import has mappings that can be approximate.** Any migration report must distinguish exact, approximate and unsupported fields and not imply lossless conversion.
- **GreyCard’s scope is broad around sidecars, camera/profile migration, AI models and installers.** LUMINEXIS should avoid costly peripheral features until darktable parity and Live wheel priorities are satisfied (`PORT-FOCUS.md`).

## Licence and provenance cautions

- GreyCard source is GPL-3.0-or-later (`LICENSE`). UI ideas and implementation details still need provenance review before code reuse; record every borrowed file/dependency in LUMINEXIS `docs/THIRD_PARTY.md` as required by `AGENTS.md` and `SOURCING.md`.
- **Never ship Adobe DCP data, Adobe profiles, Adobe algorithms, decompiled Adobe material or copied proprietary Adobe assets.** Lightroom migration may use user-supplied files and documented formats, but must be independently implemented and must not embed Adobe material. This is a LUMINEXIS hard rule (`AGENTS.md`, `SOURCING.md`).
- GreyCard notes/source mention model weights and learned models. Check exact model, weight, training-data and redistribution licences before reuse or bundling. LUMINEXIS `SOURCING.md` requires first-use download after a licence prompt unless shipping is permitted; `PORT-FOCUS.md` names GreyCard denoiser weights as reference/borrow candidates, not blanket permission.
- Do not reuse GreyCard FiveK-derived “Retoucher” looks: LUMINEXIS project instructions mark them research-only. Audit presets, ICC/LUT/model/data files for provenance; numeric parameters can still encode a restricted look.
- GreyCard bundles third-party runtimes and libraries with their own notices; `packaging/notices/` shows dependency-level obligations matter. Review exact versions and distribution terms instead of copying binaries/models wholesale.
- LUMINEXIS uses darktable as a behavioral/numerical oracle, not as permission to copy unlicensed data. Track separate provenance for ported source, test fixtures, generated profiles, fonts, icons and datasets in `SOURCING.md`/`docs/THIRD_PARTY.md`.
