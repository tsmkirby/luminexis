# Control surface: what GreyCard exposes where it uses darktable's modules

**Task:** P8-28. **Owner direction (2026-12-22):** *"If we start revealing darktable's controls then we just turn into
darktable. We might want to see what GreyCard exposes where they use darktable modules."*

**Question this answers.** Our ported darktable operators are exact and `docs/PARITY.md` lists every darktable control our
panels do not expose. Before deciding what to reveal, this compares with the third option: an editor that ports darktable
code and then chooses a *much smaller* surface. Per module: darktable's full control list, GreyCard's surface, ours today,
and a recommendation.

**Method.** Read-only source survey of three trees, no production code:

| Side | Source | What was extracted |
|---|---|---|
| darktable 5.6.2 | `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\src\iop\*.c,cc` | every `dt_iop_*_params_t` field with its `$DESCRIPTION/$MIN/$MAX/$DEFAULT/$VALUES` and its line, every `dt_bauhaus_*_from_params` widget and its line, every `dt_ui_notebook_page`, every `dt_gui_presets_add_generic` preset (427 fields over 38 modules) |
| GreyCard 0.14.1 | `C:\Dev\LUMINEXIS\spikes\s5_greycard\src\crates` | every widget instance in every `.slint` panel (447 over 81 components; 110 in the Develop tab's 18 sections, of which 90 carry a value) with its label, range, default, step, options and enablement; every edit-struct field in `greycard-edit`; every port header in `greycard-core`/`greycard-render`/`greycard-gpu` |
| LUMINEXIS (branch `p828-greycard-surface`) | `luminexis/crates/lx-semantic`, `lx-app/ui`, `lx-app/src/controller`, `docs/PARITY.md`, `docs/ui/CONTROLS.md` | the 13 scalar specs, 24 mixer ids, 4 sharpening controls, 6 defringe controls, 4 rendering parameter tables, and the five panel cards that render them |

The extractors are `extract_dt_controls.py`, `extract_dt_gui.py`, `extract_dt_pages.py` and `extract_controls.py` under
`D:\Dev-temp\luminexis\P8-28\`, with their JSON and text dumps beside them.

**Screenshots.** GreyCard's panels were drawn offscreen by a harness that links only `greycard-slint` (no editor code) on
Slint's software renderer, so **no window is created** — the same backend GreyCard's own tests use
(`crates/greycard-ui/src/testing.rs:97-114`). The hue circles and the parametric curve, which the real panel rasterizes in
Rust (`crates/greycard-ui/src/panel/color.rs:573-617`, `crates/greycard-ui/src/panel/curve.rs:390-721`), are reproduced
from GreyCard's own constants in the harness, so the shots are the panel as a photographer sees it. Values are a new raw
edit's defaults, except the Noise pair, which shows both the untouched state and the Profiled mode with its single
Strength. 14 images in `C:\Dev\LUMINEXIS_data\review\control-surface-p828\`:

`greycard-look.png`, `greycard-wb.png`, `greycard-light.png`, `greycard-color.png`, `greycard-curves.png`,
`greycard-grading.png`, `greycard-noise.png`, `greycard-noise-profiled.png`, `greycard-lens.png`, `greycard-detail.png`,
`greycard-demosaic.png`, `greycard-geometry.png`, `greycard-vignette.png`, `greycard-grain.png`.

---

## Owner decision (2026-12-23)

The recommendations in this report are approved, with three changes:

- **Sharpening (2.14): no change.** The panel stays as it is: no Auto switches and no capture/output split.
- **Tone mappers (2.20): two folds.** All four characters stay. **Basic** shows the key controls of the active character.
  **Advanced** holds all of its controls. P8-23 (branch p823-characters) already built the full set; it is regrouped into
  the two folds and then merged.
- **Colour Calibration (2.2) is NOT hidden.** The panel stays, as LUMINEXIS_README.md section 6 specifies: primary hue and
  saturation, and channel mixing, kept separate from camera characterisation, with clear reset behaviour. It is not
  darktable's seven-page module.

Several items this report treats as additions were in the original spec from the start (LUMINEXIS_README.md section 6 and
Phase 1) and are overdue, so they come first. Build order, after the speed work (P8-32) and the new Vibrance and
Saturation (P8-33):

**Spec items missing from Develop**
1. Tone Curve: parametric, point and per-channel curves (docs/design/TONE-CURVE.md; the engine is done, the panel is not).
2. White balance: eyedropper, As Shot and Auto in one row, presets in one menu.
3. Noise panel.
4. Lens panel.
5. Colour Calibration panel.
6. Straighten and perspective (resumes the paused ashift port), Auto level.
7. Vignette (without a Saturation slider) and grain.

**Approved additions**
8. Auto: one button like Lightroom's, not a Tone-only Auto. It mirrors Lightroom's behaviour: in one undo step it
   sets Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance and Saturation, from the cropped photo, by
   deterministic rules (no AI). It does **not** change white balance; Auto white balance is a separate choice in the WB menu.
   Shift + double-click sets a single slider. It is built right after P8-33. There is **no Midtones slider**.
9. Tone mappers: the Basic and Advanced folds.
10. Structure; the colour-wheel gestures; Radius and Threshold for Defringe.
11. Camera profile list.
12. Hot pixels: Off, Normal, Aggressive.

**Control budget (owner, 2026-12-23).** Develop shows at most about **100** controls, not counting what is folded under
Advanced. For comparison: LUMINEXIS has 75 today, GreyCard 90, Lightroom Classic about 95 sliders, and darktable about 500
(about 263 in the 28 modules we have ported). To stay within it:

- One panel is open by default: Light, with about 13 controls. The others start collapsed and remember their state.
- At most about 6 controls are visible per panel. The rest go under an Advanced fold. (The colour mixer's bands are the
  exception; the colour strip stands in for them.)
- One control that does the job beats several technical ones.
- **Cut:** the demosaic method menu (the method stays automatic) and the vignette Saturation slider. The two lens
  fine-tuning sliders stay, folded.

## 1. The answer in one page

GreyCard ports darktable's *algorithms* and then throws away almost all of their *controls*. It is not a middle ground
between us and darktable; on the operator level it is **smaller than we are**, and it buys that by rewriting the
algorithms (its tone section is not `toneequal`'s, its local contrast is not `atrous`/`bilat`, its mixer is not
`colorequal`'s surface) rather than by hiding parameters.

| | darktable 5.6.2 | GreyCard 0.14.1 | LUMINEXIS today |
|---|---:|---:|---:|
| Parameters in the params structs of the modules we port | **427** over 38 modules | — | — |
| Value-bearing widgets in the Develop tab (sliders, toggles, choices, swatches, curves, fields) | — | **90** (plus 20 action buttons, 18 sections) | **75** over 5 cards: Light 12 (1 preset row + 8 tone/WB rows + 3 Presence), Colour 34 (2 sliders + 8 band swatches + 24 numeric fields — the same 24 values as the colour strip), Rendering 18 (4 character pills + 14 parameter rows), Detail 4, Optics 7. Plus 12 in the Live wheel (Amount, Blending, Balance and 9 handle fields) |
| Rendering characters' parameters exposed | **90** params-struct fields across AgX (36), Sigmoid (14), Filmic (32), Base curve (8), of which 83 are real controls once Base curve's three native curve arrays are excluded | **1 switch** (per channel ↔ AgX); 0 of AgX's, Filmic's or Base curve's | **14** (Sigmoid's only, `lx-semantic/src/rendering.rs:92-115`); 0 of AgX's 36, Filmic's 29, Base curve's 4 |
| White balance | 5 mode buttons + finetune + Temp + Tint + per-camera preset list + R/G/B/coefficient fold | As shot toggle, Auto, Neutral picker, Temp, Tint, 6 fixed presets | Preset row (12 illuminants), Temp, Tint. No picker, no per-camera list |
| Tone | `toneequal` 18 fields on 3 pages + `exposure` 7 + `colorbalancergb.contrast` | 7 sliders + Auto: Exposure, Contrast, Highlights, Midtones, Shadows, Whites, Blacks | 6: Exposure, Contrast, Highlights, Shadows, Whites, Blacks (four of them `toneequal` band groups with fixed weights). **No Midtones, no Auto** |
| Colour calibration (channel mixer) | 14 fields, 7 pages, 10 presets | **nothing** | illuminant/x/y/temperature only (written by WB) |
| Colour balance RGB | 33 fields, 3 pages, 4 presets | 3 wheels × (hue, strength) + Balance = 7 values; no per-range chroma/saturation/brilliance, no fall-off | contrast/vibrance/saturation_global (3) + native OKLab Grade (9 handle values, Blending, Balance) |
| Colour equalizer (mixer) | 32 fields, 4 presets | 8 bands × 3 axes + swatches + picker | 24 (8 × 3) + colour strip + touch + Auto |
| Denoise | 14 fields, 6 profile pages, 1 preset | 3 modes, 1 strength, 2 blend sliders | **nothing in Develop** |
| Demosaic | 12 fields incl. capture-sharpen group | method menu + hot-pixel row | method fixed to the camera default |
| Lens | 26 fields | lens picker + 3 fault rows + defringe | **nothing in Develop** |

**The three shapes, in one line each.**

- **darktable** exposes the module. Every field of every operator is a widget, grouped into notebook pages, with a preset
  list per module. The user is expected to know what a "gamut compression" or a "toe power" is.
- **GreyCard** exposes the *photograph's* intent and rewrites the operator to fit: one Light section whose Midtones is a
  region-placed shift, not `toneequal`'s `shadows`; one Detail section whose Texture/Clarity/Structure are three bands of
  its own guided filter, not `atrous` + `bilat`; one Noise section that offers "Off / Profiled / Learned" and *one*
  slider for the profiled one. Its **advanced controls are whole features**, not parameters: Auto radius, Auto threshold,
  Advanced options for defringe's hue windows, a Show mask toggle.
- **We** expose a Lightroom-shaped surface (Light / Colour / Rendering / Detail / Optics) driven by a semantic layer, with
  more of the operator's real parameters reachable than GreyCard has, and far fewer than darktable.

**What GreyCard deliberately does not expose at all** (this is the load-bearing list for the owner's decision):

| darktable module | Fields GreyCard never shows |
|---|---|
| `agx` | all 36 (look lift/slope/brightness/saturation, black/white relative exposure, pivot, toe/shoulder powers, gamma, base primaries, every inset/rotation/outset). It fixes the formation at Blender's *Punchy*: `crates/greycard-render/src/agx.rs:642-652` |
| `filmicrgb` | all 32, and the character itself (no Filmic in GreyCard) |
| `basecurve` | all 8, and the character itself |
| `sigmoid` | all 14, and the character itself (GreyCard's AgX is not `sigmoid`) |
| `toneequal` | the 9 bands as bands, smoothing diameter, edges refinement, mask quantization, mask contrast/exposure compensation, luminance estimator, filter diffusion, all 13 presets |
| `channelmixerrgb` | all 14 fields and all 10 presets (no channel mixer, no CAT chooser, no gamut compression) |
| `colorbalancergb` | fall-off weights, white fulcrum, per-range chroma/saturation/brilliance, hue shift, saturation formula, all 4 presets |
| `colorequal` | saturation threshold, hue curve, contrast, white level, both radii, guided filter, node placement, all 4 presets |
| `rgbcurve` | the curve *module*; GreyCard's own curves are a different implementation with its own maths (`docs/design/TONE-CURVE.md` borrows it) |
| `denoiseprofile` | 13 of 14 fields, all 6 profile pages, the preset |
| `demosaic` | edge threshold, colour smoothing, LMMSE refine, dual threshold, and darktable's whole capture-sharpen group |
| `lens` | method, corrections bitmask, reverse mode, target geometry, focal/aperture/distance, TCA override, all five fine-tune sliders, the manual vignette (strength/radius/steepness) |
| `highlights` | all 12: GreyCard's reconstruction has **no control at all** (`docs/guide/develop.md:967-974`) |
| `shadhi` | all 12 (GreyCard has no shadows/highlights module) |
| `atrous`/`bilat` | all 7 + 16 presets |
| `vignette` | centre x/y, saturation, aspect ratio/shape, dithering — GreyCard's is its own operator |
| `grain` | channel, mid-tones bias — GreyCard's is its own operator |

---

## 2. Per-module tables

Legend for the LUMINEXIS column: **✓** exposed, **~** partly (a fixed or derived value), **—** not exposed.
GreyCard citations are `file:line` under `C:\Dev\LUMINEXIS\spikes\s5_greycard\src\crates`; darktable citations are
`src/iop/<module>.c:line` under `C:\Dev\LUMINEXIS\spikes\s4_dt_build\`.

### 2.1 White balance — `temperature` + `channelmixerrgb`'s illuminant half

| Control | darktable 5.6.2 | GreyCard | LUMINEXIS today |
|---|---|---|---|
| Setting / preset list | combobox with 5 modes: *as shot*, *from image area*, *user modified*, *camera reference*, *as shot to reference* (`temperature.c:1667-1674`), then **the camera's own preset list from `wb_presets.json`** (304 entries with fine tuning) | `Auto` button + a 6-item menu off its chevron: Daylight 5500/+0.003, Cloudy 6500/+0.003, Shade 7500/+0.003, Tungsten 2850/0, Fluorescent 3800/+0.007, Flash 5500/0 (`panel/color.slint:154-195`, table at `greycard-ui/src/panel/color.rs:1053-1060`) | ✓ Preset row, 12 illuminants (As Shot, Auto, A, D50/D55/D65/D75, E, F2/F7/F11, LED B5) — `lx-semantic/src/wb.rs:26-38`, `ui/app.slint:1719` |
| As shot | one of the 5 modes | ✓ a **toggle** in the section's first row, so it can be switched off and back on without losing the hand-set white (`panel/color.slint:204-215`) | ~ via the preset row's "As Shot" |
| Temperature | ✓ 1901–25000 K (`temperature.c:50,2152`) | ✓ 2000–12000 K, step 50, default 5500, gradient-tinted track (`panel/color.slint:227-249`); on a non-raw it becomes a **mired offset** ±450 with no Kelvin shown | ✓ Temp, −100..100 mired shift (`lx-semantic/src/lib.rs:156-159`), composed into `channelmixerrgb` x/y |
| Tint | ✓ 0.135–2.326 (`temperature.c:53-54`) | ✓ −0.05..+0.05, step 0.001, green→magenta track (`panel/color.slint:251-269`); on a non-raw, a duv offset ±0.1 | ✓ Tint, −50..50 duv×1000 |
| Fine tune | ✓ separate "finetune" slider, ±9 mired (`temperature.c:2133-2137`) | — (folded into Temperature's mired step) | — |
| Neutral picker | *from image area* mode | ✓ a **worded dropper button** in the As-shot row (`panel/color.slint:196-202`), plus a second one under a mask's sliders (`:276-283`) | — |
| Auto | — | ✓ reads the light from the picture's edges, so a large sky does not throw it off (`docs/guide/develop.md:213-216`) | ~ preset `Auto` (no edge-weighted estimate of its own) |
| Channel coefficients | ✓ R/G/B/various sliders, folded under "channel coefficients" (`temperature.c:2173-2191`) | — | — |
| Illuminant / CAT / gamut | ✓ in `channelmixerrgb` (see 2.2) | — | ~ illuminant + x/y + temperature written by the WB group |

**GreyCard's presentation.** One section, four rows: As shot + Auto + Neutral on one line, then Temperature, then Tint.
The presets are a menu off Auto's chevron, so they cost no row and no width; the section "does not show which preset you
chose — after it, the sliders are yours to move" (`docs/guide/develop.md:234-237`). Tracks are colour-graded so the
direction of the edit is legible before the number is read (`panel/color.slint:229-232, 253-256`).

**Recommendation: adopt GreyCard's surface, keep our preset breadth.** Concretely: (a) make As shot a real toggle that
returns the camera white, because that is the one thing a photographer asks for and neither darktable's mode list nor our
preset row makes cheap; (b) put Auto and a Neutral dropper in the As-shot row, with the preset list on Auto's chevron
exactly as GreyCard does — it removes our preset row from the card and gains the picker in the same height; (c) keep our
12 illuminants *inside* that menu, and add the per-camera list from `wb_presets.json` (already in `lx-camdata`) as a
second group in it, which is strictly more than GreyCard offers and costs no extra surface; (d) adopt the colour-graded
Temp/Tint tracks. Do **not** add darktable's fine-tune slider or coefficient fold — GreyCard's absence of both is the
correct call for our audience.

### 2.2 Colour calibration / channel mixer — `channelmixerrgb`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Adaptation (CAT) | ✓ `adaptation`, 5 choices (Bradford, CAT16, non-linear Bradford, XYZ, none) (`channelmixerrgb.c:104, 4460`) | — | — |
| Illuminant | ✓ 11-value combobox + F source + LED source (`:101-103, 4493-4497`) | — | ~ written by the WB group only |
| Temperature / hue / chroma of the illuminant | ✓ temperature slider with a soft 3000–7000 range, plus x as "hue °" and y as "chroma %" (`:4499-4519`) | — | ~ temperature, x, y written by the WB group |
| Channel mixer | ✓ 5 notebook pages (R, G, B, colourfulness, brightness, gray), 3 input sliders each with a normalize toggle, 14 presets incl. 6 monochrome film emulations (`:4621-4657`) | — | — |
| Gamut compression / clip | ✓ `gamut` 0–12 soft-max 4, `clip` toggle (`:4522-4524`) | — | — |
| Area mapping / colour-checker calibration | ✓ a whole collapsible: correction/measure mode, target LCh, chart type, optimize-for, patch scale (`:4525-4712`) | — | — |

**GreyCard's presentation.** Nothing. It uses `channelmixerrgb` for white balance internally and exposes no part of it.
Its monochrome conversion is a separate BLACK & WHITE section (2.5) with 6 film filters and 8 band weights — a
deliberately *photographic* re-derivation of what darktable does with a channel-mixer preset.

**Recommendation: keep ours (i.e. expose nothing here) and treat the monochrome surface as the only thing worth
building.** This is the clearest case where GreyCard's choice is right: darktable's 7 pages exist for colour-checker
profiling and camera calibration, which is a workflow, not a slider a photographer reaches for mid-edit. If the owner
wants the monochrome presets' *look*, build them as named, visible values in the Black & White section (2.5), not as a
matrix page.

### 2.3 Colour balance RGB and grading — `colorbalancergb`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Grading wheels | ✓ S/M/H × (luminance, chroma, hue) = 9 fields (`colorbalancergb.c:63-71`) | ✓ three **hue circles with a vector marker**, one enlarged on demand, Hue/Strength/Balance sliders for the chosen wheel, Ctrl-click on the photo to pick a hue (`panel/color.slint:727-911`, `greycard-edit/src/grading.rs:19-40`) | ✓ native OKLab Grade: 3 handles on the Live wheel, Blending/Balance, and 9 numeric fields (`ui/shell.slint:569-589`; `docs/ui/V2-DESIGN.md:259-264`) |
| Global wheel | ✓ `global_Y/C/H` (`:72-74`) | ~ via TINT (2.6) | — |
| Fall-off weights | ✓ shadows/highlights weight 0–3 (`:75-77`) | — (fixed quadratic blend, `grading.rs:101-105`) | — |
| Per-range chroma | ✓ `chroma_shadows/midtones/highlights/global` (`:78-81`) | ~ the wheel's Strength is chroma per range | ~ via the wheel's radius |
| Per-range saturation | ✓ 4 fields (`:82-85`) | — | ✓ Saturation is global |
| Per-range brilliance | ✓ 4 fields (`:89-92`) | — | — |
| Hue shift | ✓ `hue_angle` ±180 (`:86`) | — | — |
| Contrast / vibrance | ✓ `contrast`, `vibrance`, `grey_fulcrum` (`:98-100`) | ✓ Contrast in LIGHT (0.5–2), Vibrance in COLOR (±100%) | ✓ Contrast, Vibrance, Saturation (`lx-semantic/src/lib.rs:155-190`) |
| Saturation formula | ✓ 3-value combobox (`:103`) | — | — |
| Presets | ✓ 4 "basic colorfulness" presets | — | — |

**GreyCard's presentation.** Three circles in a row with their names under them; the chosen one is ringed in the accent
and its name takes the accent colour; a click on a name **enlarges** that wheel above the row for finer control
(`panel/color.slint:763-861`). Shift during a drag locks the hue, Ctrl locks the strength, and the wheel draws a line or a
circle showing what is held (`docs/guide/develop.md:459-465`). Ctrl-click on the photo sets the wheel's hue from the
colour there. Each change is a named history step ("Color grading shadows 40°").

**Recommendation: keep ours; adopt two of GreyCard's gestures.** Our Live wheel already does the part GreyCard cannot
(the photo's own hue cloud, harmony targets, native OKLab vector semantics) and is the differentiator named in
`V2-DESIGN.md`. What GreyCard has that we should take: (a) **enlarge the wheel under the pointer's hand** instead of a
separate expert view — it is one click, it is Lightroom-legible, and it removes the need for a "large wheel" mode; (b)
**hold-to-constrain** (Shift = hue only, Ctrl = strength only) with the line/circle guide, because that is the gesture
that makes a wheel feel precise without a numeric field. Do not adopt fall-off weights, per-range brilliance or the
saturation formula: those are the parameters that turn a wheel into a darktable module.

### 2.4 Tone — `exposure` + `toneequal` + `colorbalancergb.contrast`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Exposure | ✓ ±18 EV, black level −1..1, deflicker mode with percentile/target, compensate-bias and compensate-highlight-preservation toggles (`exposure.c:1196-1254`) | ✓ Exposure −5..+5 EV, step 0.05, in the section's first row (`panel/edit.slint:60-70`) | ✓ Exposure −5..5 EV (`lx-semantic/src/lib.rs:161-163`) |
| Contrast | ✓ `colorbalancergb.contrast` −1..1 | ✓ Contrast 0.5–2.0, **logarithmic** slider, 1 = neutral (`panel/edit.slint:71-82`) | ✓ Contrast −100..100 (native ±0.5) |
| Highlights | ✓ `toneequal.highlights` (−2 EV band) | ✓ −2..+2 EV, region-placed by the frame's own span (`panel/edit.slint:83-93`) | ✓ −100..100 → three `toneequal` bands with fixed weights (`lx-semantic/src/lib.rs:131-135`) |
| Midtones | ✓ `toneequal.midtones` (−3 EV band, labelled "dark highlights" in darktable) | ✓ −2..+2 EV, a **bell** half a stop under the highlights' foot, fading 1.75 stops either side (`docs/guide/develop.md:337-346`) | — (no Midtones control; the band exists in `toneequal` and is written by Highlights) |
| Shadows | ✓ `toneequal.shadows` (−4 EV band) | ✓ −2..+2 EV (`panel/edit.slint:105-115`) | ✓ −100..100 → 3 bands |
| Whites | ✓ `toneequal.whites` (−1 EV) + `speculars` (0 EV) | ✓ −2..+2 EV, a white point pivoted at the frame's foot (`docs/guide/develop.md:348-354`) | ✓ −100..100 → 2 bands |
| Blacks | ✓ `toneequal.deep_blacks`/`ultra_deep_blacks`/`noise` | ✓ **−30%..+30%**, a black-point move, not a band (`panel/edit.slint:142-152`) | ✓ −100..100 → 3 bands |
| 9 bands individually | ✓ all nine: noise, ultra_deep_blacks, deep_blacks, blacks, shadows, midtones, highlights, whites, speculars, ±2 EV each (`toneequal.c:171-179`) | — (five named sliders over its own guide plane) | — (four of our six sliders write the nine bands; Exposure and Contrast do not) |
| Mask controls | ✓ smoothing diameter 0.01–100, edges refinement 0.01–10000, mask quantization 0–2, mask contrast compensation ±16, mask exposure compensation ±16, luminance estimator (3), filter diffusion 1–20, preserve details (3) (`toneequal.c:180-188`) | — | — |
| Auto | — | ✓ an **Auto** button in the section header (costs no row) that sets Exposure, Highlights, Shadows, Whites and Blacks from the frame's histogram, one history step, idempotent (`greycard-edit/src/auto.rs:1-40`, `panel/edit.slint:55-58`) | — |
| Presets | ✓ 13 (`toneequal.c`) | — | — |
| Highlight fill | — (that is `highlights`, 2.9) | ✓ an on/off switch for the learned highlight fill, shown in LIGHT because that is where the bright end is rescued (`panel/edit.slint:116-123`) | — |

**GreyCard's presentation.** Seven sliders in one section, Exposure first, then Contrast, then the three regional sliders,
a hairline, then Whites and Blacks. The regional three are placed by the *frame's own* range, so the same slider value
means the same thing on a night frame and a noon frame — which is what makes "Midtones" honest without a mask. Auto is a
header action, not a row (`panel/edit.slint:47-58`).

**Recommendation: a specific hybrid, and it is the single biggest visible win available.** Adopt GreyCard's **Auto as a
header action** (one click, one history step, previewable by hover if we want our own innovation on it) and its
**Midtones** slider as a sixth tone control, because we currently have no midtone control at all and the band is already
in `toneequal` (`lx-semantic/src/lib.rs:131-135` only routes Highlights into it). Keep our numeric model (5 sliders →
9 bands) — it is what keeps `toneequal` parity. Do **not** expose the mask controls: they are the parameters that make
darktable's tone equalizer unapproachable, and GreyCard's absence of them is a deliberate, correct choice.

### 2.5 Colour, mixer, black and white — `colorequal` + `channelmixerrgb` (mono)

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Vibrance / Saturation | ✓ `colorbalancergb.vibrance`, `saturation_global` | ✓ ±100% each, with a **spectrum-tinted track** from grey through the eight bands (`panel/color.slint:316-345`) | ✓ ±100% each (`ui/app.slint:1748-1749`) |
| 8 hue bands | ✓ `colorequal`: 8 × (hue ±180, saturation 0..2, brightness 0..2) = 24 fields (`colorequal.c:117-179`) | ✓ 8 swatches + Hue ±30°, Saturation ±100%, Luminance ±1 EV for the chosen band (`panel/color.slint:383-436`) | ✓ colour strip drag (↕ luminance, ↔ hue, wheel/Shift saturation), photo drag, and 24 precise-value fields (`ui/app.slint:1750-1832`; `lx-semantic/src/mixer.rs:17-217`) |
| Band picker | — | ✓ a dropper: click a colour in the picture to choose its swatch; drag up/down for saturation, sideways for hue (`docs/guide/develop.md:432-437`) | ~ our colour touch does this on the photo |
| Analysis parameters | ✓ saturation threshold 0–0.3, hue curve 0.05–2, contrast ±1, white level −2..16, hue analysis radius 1–10, effect radius 1–128, guided filter toggle, node placement ±23 (`colorequal.c:102-109, 179`) | — | — |
| Presets | ✓ Kodachrome 64, Portra 400, bleach bypass, teal & orange | — | ~ Auto (band solve from the photo) |
| Black & white | ✓ `monochrome` module: 4 fields + 4 filter presets; or `channelmixerrgb` mono presets | ✓ its own section: Filter menu (None/Red/Orange/Yellow/Green/Blue), 8 band swatches, **Weight** −1..+1 EV and **Strength** 0..3× (`panel/color.slint:498-567`, `greycard-edit/src/bw.rs:157-236`) | — |
| Mono interaction | — | the mixer **dims and holds its values** while B&W is on, and comes back when it is off (`panel/color.slint:367-381`) | — |

**GreyCard's presentation.** Swatches, not eight rows of three fields: one band chosen at a time, three sliders under it,
a Pick and a Reset. The Weight reading is **the weight times the strength**, so a number typed over it goes back through
the strength — "at 3.00× a weight of −1 is −3 EV, and a reading of −1 EV there would be a lie about the picture"
(`panel/color.slint:533-544`). That is the kind of honesty our "changed" dots should also carry.

**Recommendation: keep ours, adopt the two-stage Weight/Strength for a monochrome surface when we build one.** Our
surface is already the strongest of the three (the colour strip is a photo-derived control; GreyCard's swatch list is a
list). What GreyCard has that we do not is a *monochrome* surface at all, and its Weight × Strength split is a better
idea than darktable's matrix: it lets a filter keep its shape and change only its depth. If monochrome is built, build it
that way — a Filter menu plus per-band weight, one scalar strength — and never as `channelmixerrgb`'s pages.

### 2.6 Grading and tint — `colorbalancergb` global + `colorequal`'s hue shift

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Global tint | ~ `colorbalancergb.global_C/H` | ✓ its own TINT section: a **ring** whose angle is the hue and whose distance is the amount, Hue and Amount sliders, a swatch of what mid grey becomes (`panel/color.slint:915-1060`, `greycard-edit/src/tint.rs:66-110`) | — |
| Zone blend / balance | ✓ per-range weights (`shadows_weight`, `highlights_weight`, `:75-77`) | ✓ Balance −1..+1 moving the split between shadows and highlights (`panel/color.slint:889-901`, `grading.rs:101-105`) | ✓ Blending 0–100 and Balance −100..100 on the Live wheel's "Grading values" (`ui/shell.slint:571-573`; `V2-DESIGN.md:259-264`) |
| Amount on advice | — | — | ✓ Amount 0–200% on each advice card, with the best-fit marker (`ui/shell.slint:561-567`; `V2-DESIGN.md:250-257`) |

**Recommendation: keep ours.** We have Balance; the standalone global tint is a GreyCard *feature*, not a darktable
control, and `EFFECTS.md`/`V2-DESIGN.md` already treat the grading wheels as the home for a global cast. Nothing to adopt
except, optionally, the "swatch of what mid grey becomes" as the wheel's readout — a cheap, intuitive confirmation.

### 2.7 Curves — `rgbcurve` / `tonecurve`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Curve editor | ✓ 3 banks of nodes per channel, 3 curve types (Catmull-Rom, monotone Hermite, cubic spline) (`rgbcurve.c:58-67`) | ✓ its own **Parametric / Point** segmented control, a 6-channel row (RGB, R, G, B, R/G, B/Y), In/Out numeric fields for the selected point, and four region sliders with **draggable splits** (`panel/curve.slint:44-168`) | — (not in the Develop panel; `docs/PARITY.md` records it as a behaviour gap) |
| Parametric region curve | ~ `tonecurve` has no parametric model; that is `toneequal`'s bands | ✓ Highlights / Lights / Darks / Shadows ±100 with three movable splits, defaults 0.25/0.5/0.75 (`greycard-edit/src/curve.rs:131-157`) | — |
| Colour curves | ~ `tonecurve`'s L/a/b pages | ✓ R/G and B/Y curves against lightness, tinted grounds, "a colour-vs-luminance curve" (`curve.rs:53-70`, `docs/guide/develop.md:415-420`) | — |
| Preserve colours / middle grey | ✓ `preserve_colors` 7 norms, `compensate_middle_grey` (`rgbcurve.c:68-70`) | — | — |
| Presets | ✓ 10 + 10 | — | — |
| Picker | — | ✓ a dropper that adds a point at the tone clicked (`panel/curve.slint:170-178`) | — |

**GreyCard's presentation.** One widget that is both a graph and a slider set; the mode switch changes what the graph
means rather than what module runs. The histogram behind the curve is *the picture as that curve takes it in*, so it holds
still while you drag (`docs/guide/develop.md:390-392`) — a detail we should copy, because a histogram that moves under a
drag is unreadable.

**Recommendation: build ours from GreyCard's model, per the decision already taken.** `docs/design/TONE-CURVE.md` already
decides: borrow GreyCard's parametric model and monotone point-curve maths, build our own Slint widget. This survey
confirms that decision and adds one point: GreyCard's **R/G and B/Y colour curves** are a Lightroom-legible surface for
what darktable only offers as `tonecurve`'s Lab pages, so the Lightroom-familiar choice is GreyCard's four-channel row
plus two colour curves, not darktable's L/a/b notebook.

### 2.8 Detail: local contrast — `atrous` + `bilat`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Octaves / mix curve | ✓ `atrous` 2 fields + 16 presets (`atrous.c:76-79`) | — | ~ Texture maps onto `atrous` with six fixed knots (`lx-semantic/src/presence.rs:44-58`) |
| Sigma range / spatial / detail / midtone | ✓ `bilat` 5 fields + 2 presets (`bilat.c:51-55`) | — | ~ Clarity maps onto `bilat` local-Laplacian with fixed detail 0.75×s, midtone 0.35 (`presence.rs:59-65`) |
| Texture | — | ✓ ±100, "fine detail: skin, fabric, foliage" (`panel/edit.slint:437-449`) | ✓ ±100 |
| Clarity | — | ✓ ±100, mid-tone weighted (`:450-462`) | ✓ ±100 |
| Structure | — | ✓ ±100, a **third, wider band** (a twelfth of the long edge) with a tanh knee so it "never reads as the crunch of an HDR tone map" (`greycard-core/src/develop/local_contrast.rs:39-48`) | — |
| Mask guides | ✓ the module's own blend masks | — | ✓ our masks + Presence per layer (`lx-app/src/masks/adjustments.rs:11`) |

**Recommendation: keep ours; add Structure.** Texture and Clarity already match GreyCard's surface and Lightroom's names.
Structure is the one GreyCard control with no darktable equivalent and a real photographic job (a quiet separation of broad
tones); it is also the cheapest of the three to add on top of the guided-filter bands we already have. Do not adopt
`atrous`'s octave/mix-curve surface.

### 2.9 Shadows/highlights — `shadhi`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Shadows / highlights | ✓ ±100 each, plus radius 0.1–500, white point ±10, compress 0–100, shadow and highlight colour adjustment 0–100, soften-with 3 modes (`shadhi.c:68-79`) | — (its Shadows/Highlights sliders write its own region-placed shifts, not `shadhi`) | ~ Shadows/Highlights sliders write `toneequal` bands; `shadhi` is ported but unexposed (`docs/PARITY.md`) |

**Recommendation: keep ours, expose nothing.** This is a deprecated-looking module whose two sliders we already answer
better through `toneequal`. GreyCard has no surface for it either. Recorded so the gap list is honest: the `shadhi` port
stays an oracle/compatibility operator only.

### 2.10 Dehaze — `hazeremoval`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Strength | ✓ −1..1, default 0.2 | ✓ Dehaze −100..+100 (negative adds haze) (`panel/edit.slint:476-487`) | ✓ −100..+100 → strength 0.8×s (`presence.rs:66-76`) |
| Distance | ✓ 0..1, default 0.2 | — (fixed at 0.5 in its own model) | ~ fixed at 0.5 |
| Compatibility mode / adaptive | ✓ 2 toggles | — | ~ fixed (off / on) |
| Presets | — | — | — |

**Recommendation: keep ours.** Owner already decided darktable's algorithm, one Presence slider
(`docs/design/overlap/SUMMARY.md`). GreyCard's single Amount confirms the shape; its fixed distance confirms that exposing
`distance` would be a darktable-ism.

### 2.11 Defringe — `defringe`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Radius | ✓ 0.5–20, default 4.0 (`defringe.c:45`) | ✓ 0.5–5 px, default 2, "in the sensor's pixels, so it means the same on a High Res Shot" (`panel/lens.slint:528-537`) | **—** (the operator runs with `DEFAULT_RADIUS 2.0`, `ports/lx-gc-defringe/src/defringe.rs:56`) |
| Threshold | ✓ 0.5–128, default 20 (`defringe.c:46`) | ✓ 0..100, default 13 (`:539-547`) | **—** (runs with `DEFAULT_THRESHOLD 13.0`) |
| Operation mode | ✓ 3-value combobox (`defringe.c:47`) | — (two explicit hue windows instead) | ✓ via the two windows |
| Hue windows | — | ✓ under **Advanced options**: Purple centre 310°/width 120°/amount 100%, Green 130°/120°/100%, each ±, plus a **Pick hue** dropper that centres the nearer window on the clicked fringe (`panel/lens.slint:512-675`) | ✓ Purple/Green amount, hue, hue range (`lx-semantic/src/defringe.rs:5-58`), plus a "Sample fringe hue" picker (`ui/app.slint:1970-1974`) |
| Default state | module off | Off; **On** = both windows at 100%, so switching it on corrects something | ~ both windows default to amount **0** (`lx-semantic/src/defringe.rs:51-57`), and the card has no switch, so the picker and six rows are live while nothing is corrected |

**GreyCard's presentation.** A mode row (Off / On) that reveals two sliders, with the colour windows behind a fold and a
dropper (`panel/lens.slint:512-675`). `docs/guide/develop.md:662-681` frames it as a *different lens fault* from lateral CA,
in the same LENS section but visually separate.

**Recommendation: ours is already GreyCard's surface — finish it, do not change it.** This is the one place we adopted
GreyCard first (owner, 2026-12-21). Two corrections fall out of this survey: (a) add **Radius** and **Threshold** to our
Optics rows — we ship the operator with `DEFAULT_RADIUS 2.0` / `DEFAULT_THRESHOLD 13.0` (`ports/lx-gc-defringe/src/defringe.rs:56-61`)
and expose neither, which is why our panel is six rows where GreyCard's is two sliders plus a fold; (b) make **On mean
100%**, as GreyCard's does, so switching the section on corrects something instead of nothing.

### 2.12 Noise — `denoiseprofile`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Mode | ✓ 4 algorithms (non-local means, wavelets, etc.) as separate modules/modes | ✓ **Off / Profiled / Learned** segmented control (`panel/edit.slint:268-289`) | — |
| Strength | ✓ `strength` (per-algorithm, in profile units) | ✓ **one** slider, 0.1–3.0, default 1.0 (`:300-313`; `greycard-edit/src/sections.rs:408,434-435`) | — in Develop. A mask has Denoise Strength 0–500 (`masks/adjustments.rs:114`) |
| Patch size, neighbourhood, scattering, central-pixel weight, overshooting, shadows, bias | ✓ 7 sliders (`denoiseprofile.c:3586-3701`) | — | — |
| Profile pages | ✓ 6 notebook pages (all, R, G, B, Y0, U0V0) of per-channel noise profiles (`denoiseprofile.c:3603-3612`) | ~ from the camera/ISO (`docs/guide/develop.md:545-548` sets Luma from ISO) | ~ from `lx-camdata`'s profile |
| Learned denoise | — | ✓ a second tier row (fast / balanced / best) and **Luma**/**Chroma** blend sliders, so "color noise can go while the grain stays" (`panel/edit.slint:318-357`) | ~ `lx-app/src/ai_denoise.rs` exists; no Develop control |
| Compatibility toggles | ✓ 5 ("whitebalance-adaptive transform", "fix various bugs", "upgrade profiled transform", "compensate highlight preservation") | — | — |
| Preset | ✓ "wavelets: chroma only" | — | — |

**GreyCard's presentation.** The mode row is the section: only the chosen denoiser's controls exist, and only two of them
ever. The profiled denoiser is a **single Strength** (`control-surface-p828/greycard-noise-profiled.png`); the learned one
is a tier plus two blend sliders. Nothing about algorithms, nothing about Anscombe transforms.

**Recommendation: adopt GreyCard's surface wholesale when the Noise panel is built.** It is the best surface in the whole
survey: three modes, one slider for the ported operator, a tier plus two blends for the learned one, and a hint line that
says why a tier is unavailable rather than a disabled widget with no reason. It also settles our open question in
`docs/PARITY.md` ("denoiseprofile: ported and bit-exact; no Develop panel entry") — the answer is one Strength slider, not
13 fields.

### 2.13 Demosaic — `demosaic`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Method | ✓ combobox (RCD, PPG, VNG4, AMaZE, LMMSE, mono, passthrough) (`demosaic.c:148`) | ✓ a segmented menu, 6 choices per sensor kind, including **mimizan** and **mimizan-bilinear** for X-Trans (`panel/edit.slint:1400-1408`, `docs/guide/develop.md:757-822`) | — fixed to the camera default |
| Match greens | ✓ combobox (`demosaic.c:145`) | — | — |
| Edge threshold | ✓ 0..1 (`:146`) | — | — |
| Colour smoothing | ✓ combobox (`:147`) | — | — |
| LMMSE refine | ✓ combobox (`:149`) | — | — |
| Dual threshold | ✓ 0..1, default 0.2 (`:150`) | — (its dual methods have no threshold control) | — |
| Capture sharpen | ✓ a whole fold: enable, iterations 1–25, radius 0–1.5, contrast sensitivity 0–1, corner boost 0–1.5, sharp centre 0–1 (`:151-156, 1782-1820`) | — **as a separate SHARPEN section with Auto radius / Auto threshold** (2.14) | ✓ Detail card's four controls |
| Hot pixels | ✓ its own module: strength, threshold, mark-fixed, detect-by-3-neighbours (`hotpixels.c:37-38`) | ✓ a row: Off / Normal / Aggressive, with a per-choice tooltip and a reason when the frame has no repair to set (`panel/edit.slint:1412-1443`) | — |

**GreyCard's presentation.** Two rows: the method as a menu, hot pixels as a three-way row. Everything else is decided by
the file (a method made for the other sensor kind is "left off an X-Trans frame and the status line says so",
`docs/guide/develop.md:817-821`). Capture sharpening is moved out of the demosaic module and into the SHARPEN section,
where a photographer looks for it.

**Recommendation: adopt GreyCard's two rows and nothing else.** Method as a menu is a real capability (a photographer with
a noisy frame wants VNG4), and hot pixels as Off/Normal/Aggressive is exactly the right granularity for a repair nobody
wants to tune. Do **not** expose edge threshold, colour smoothing, LMMSE refine or dual threshold: they are per-algorithm
implementation knobs. Our capture sharpening already sits in Detail, as GreyCard's does, so that move is already made.

### 2.14 Sharpening — `sharpen` (USM) and GreyCard's capture/output sharpen

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| USM radius / amount / threshold | ✓ radius 0–99 (default 2), amount 0–2 (0.5), threshold 0–100 (0.5) (`sharpen.c:45-47`) | — (a deconvolution, not a USM) | ~ built in: Amount 0–150 (default 40), Radius 0.5–3 (1.0), Detail 0–100 (25), Masking 0–100 (55) (`docs/design/SHARPENING.md`) |
| Capture sharpen | ✓ inside `demosaic` | ✓ **Auto radius** (measures the right radius from the picture) with Radius 0.4–2 when off, **Iterations** 5–50 (10), **Auto threshold** with Threshold 0–200% when off, **Show mask** (`panel/edit.slint:581-643`) | ✓ Alt-preview per control, no Show-mask |
| Output sharpen | — | ✓ its own section: Amount 0–200%, Radius 0.5–3, Threshold 0–10%, Show mask; radius "in pixels of the picture made, so an export made smaller is sharpened at the same radius" (`panel/edit.slint:664-707`) | — |
| Mask-local sharpen | ✓ blend masks | ✓ a mask's Detail gets a Sharpen ±100 share and an Output sharpen −100..+200 share with its own Radius/Threshold (`panel/edit.slint:489-558`) | ~ a mask has Sharpening Amount only |

**GreyCard's presentation.** Two sections that say what they are for: SHARPEN "restores the crispness lost in the camera",
OUTPUT SHARPEN "crisps edges as they will be seen". Both carry **Auto** switches, which is the pattern that makes a
sharpening panel usable: the measured value is shown in the field ("auto 0.72") and the slider is dimmed.

**Recommendation: keep ours; adopt the Auto switches and the two-section split.** Our four-control Detail stage is
already the owner's decision and is more capable than either. What is missing: (a) **Auto radius** and **Auto threshold**
as switches whose measured value shows in the field — we measure the PSF already for the Detail contribution, so this is a
readout, not new maths; (b) **separating capture sharpening from output sharpening** by intent, which our Export already
does implicitly and the panel does not say.

### 2.15 Lens — `lens` (+ `cacorrect`, `cacorrectrgb`)

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Method | ✓ combobox: lensfun / embedded metadata (`lens.cc:4540`) | ✓ implicitly: "lensfun or an Adobe profile" named under the lens (`docs/guide/develop.md:570-576`) | ~ native pipeline has lensfun, no panel |
| Corrections | ✓ a bitmask combobox (`lens.cc:4549`) | ✓ a **Profile** toggle turning all three off at once, each keeping its own choice (`panel/lens.slint:372-379`) | — |
| Camera / lens picker | ✓ two search buttons, focal/aperture/distance comboboxes (`lens.cc:4390-4428`) | ✓ a collapsible head showing the lens and its source, a **Maker** filter, a **Find a lens** field with a live match list, and the lens list (`panel/lens.slint:150-360`) | — |
| Distortion | ✓ implied by the bitmask + `scale` | ✓ a mode row **Auto / Manual**, with the amount labelled **Extra** in Auto and **Amount** in Manual (`panel/lens.slint:415-436`) | — |
| Scale | ✓ `scale` 0.1–2.0 with an auto-scale quad (`lens.cc:4457-4461`) | ✓ **Scale to fit** toggle, then Scale 50–200% (`panel/lens.slint:438-456`) | — |
| Vignetting | ✓ in the bitmask; manual v_strength/radius/steepness in a fold (`lens.cc:4572-4598`) | ✓ a mode row **Off / Auto**, no amount (the file's own shading counts as Auto) (`panel/lens.slint:455-471`) | ~ native pipeline, no panel |
| Chromatic aberration | ✓ bitmask + TCA override with red/blue 0.99–1.01 (`lens.cc:4468-4479`) | ✓ a mode row **Auto / Manual**; the two sliders are **Extra red / Extra blue** in Auto, **Red / cyan / Blue / yellow** in Manual, in ‰ (`panel/lens.slint:472-506`) | — |
| Fine tune | ✓ 5 sliders in a fold: distortion, vignetting, TCA red, TCA blue, image scale (`lens.cc:4497-4533`) | — | — |
| Target geometry / reverse | ✓ 2 comboboxes | — | — |
| Presets | — | — | — |

**GreyCard's presentation.** The section *is* the diagnosis: the lens's name and its source at the top, then one mode row
per fault with the reasons Auto cannot be picked on hover ("Not in the lens profile", "No lens profile"), then only the
controls that act. Each fault keeps its setting across a switch to Auto and back, and a double-click zeroes it.

**Recommendation: adopt GreyCard's surface as the design for the Lens panel, with two additions from darktable.** The
per-fault mode row (Off/Auto/Manual with a hover reason) is the single best pattern in the survey for a module whose data
may be missing, and it is exactly what our missing lens panel needs. Add: (a) the **fine-tune** values, folded, for the
photographer whose profile is slightly wrong — but as two sliders (distortion, vignetting), not five; (b) **target
geometry** only if we ever ship a fisheye. Do not adopt the method/reverse comboboxes or the focal/aperture/distance
fields: GreyCard's answer — the file names the lens, and if it does not, you pick one — is the intuitive one.

### 2.16 Vignette and grain — `vignette`, `grain`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Vignette amount | ✓ `brightness` −1..1 | ✓ Amount −5..+5 EV (`panel/edit.slint:730-740`) | — |
| Midpoint / feather / roundness | ✓ `scale` 0–200, `falloff_scale` 0–200, `shape` 0–5, `whratio`, `autoratio` (`vignette.c:1043-1054`) | ✓ Midpoint 0–100%, Feather 0–100%, Roundness ±100 (`panel/edit.slint:741-777`) | — |
| Style | — | ✓ **Natural** (scene, before the display curve, "a bright sky at the edge rolls through the curve and stays bright") / **Overlay** (after, "the sky darkens with everything else") (`panel/edit.slint:790-801`) | — |
| Centre | ✓ x/y sliders | ✓ **Pick center** on the photo (`panel/edit.slint:803-812`) | — |
| Saturation / dithering | ✓ 2 fields | — | — |
| Grain amount / size / roughness | ✓ `strength` 0–100 (25), `scale`, `midtones_bias` 0–100 (100), `channel` (`grain.c:64-70`) | ✓ Amount 0–200%, Size 0.1–2‰ of the frame's width, **Roughness** 0–100 (50 = "the grain as it was before the slider"), Cubic/Tabular (`panel/edit.slint:851-902`) | — |

**Recommendation: adopt GreyCard's surface; both are already the `EFFECTS.md` proposal's shape.** The owner decided
GreyCard for vignette, grain and glow (2026-12-21), and this survey confirms the surface: four sliders and a style for the
vignette, three and a kind for the grain, one picker each. The one thing to add from darktable is **Saturation** on the
vignette, because desaturating the corners is a real look and costs one row.

### 2.17 Geometry — `crop`, `flip`, `ashift`, `rotatepixels`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Crop | ✓ 4 edges + ratio n/d (`crop.c`) | ✓ direct handles on the photo, aspect list, custom ratio field, guides menu, "Past the edge" toggle, Draw (`panel/crop.slint:107-301`) | ✓ handles on the photo, aspect list (Free/Original/1:1/4:5/3:2/16:9/Custom), lock, custom ratio (`ui/geometry.slint:12-56`) |
| Rotate | ✓ `flip` 1 field + 7 presets | ✓ Level button, Auto level, quarter turns, flips, Angle ±45° (`panel/crop.slint:354-417`) | ✓ Rotate L/R, Flip H/V |
| Perspective | ✓ `ashift` 17 fields (rotation, lens shift v/h, shear, focal, crop factor, lens dependence, aspect, model, auto-crop, 4 crop edges) | ✓ Auto, then **Verticals / Horizontals / Four lines** guide buttons, and Vertical/Horizontal/Stretch/Shear sliders (`panel/crop.slint:465-630`) | — |

**Recommendation: adopt GreyCard's perspective row, keep our crop.** Our crop already matches. Level/Auto level and the
guided perspective row are the two visible gaps, and GreyCard's answer — draw one, two or four lines and let it solve — is
the intuitive one. Do not expose `ashift`'s 17 fields.

### 2.18 Highlights reconstruction — `highlights`

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Method | ✓ 7-value combobox (`highlights.c:107`) | — (no control at all: "Where one or two color channels clipped, greycard rebuilds them from the channels that did not" — `docs/guide/develop.md:967-974`) | ~ all 7 modes ported; method not exposed |
| Strength / clip / noise level / iterations / scales / candidating / combine / rebuild / flat colour | ✓ 9 more fields (`highlights.c:110-121, 1283-1337`) | — (only a learned **Highlight fill** on/off switch, `panel/edit.slint:116-123`) | ~ clip + mode-specific fields exist in the operator, unexposed |

**Recommendation: keep ours as it is — one method, automatic.** GreyCard's decision (no control) is defensible and matches
how the module behaves in practice; darktable's 10 fields are for diagnosing a broken reconstruction. If we expose
anything, expose the **method** only (our `opposed` default plus `clip`), because a frame with an LED stage light
occasionally wants a different mode. The learned highlight fill's on/off switch is worth copying as a pattern for our own
AI features: one switch, no parameters, a hint when it does not apply.

### 2.19 Colour input and camera profile — `colorin` + GreyCard's CAMERA PROFILE

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Profile type / file / intent | ✓ type (matrix/ICC/built-in), ICC file, intent, gamut clipping, blue mapping, working profile (`colorin.c`) | ✓ a **list** of profiles grouped by camera, "this camera" tagged, "Show all cameras" toggle, a **Profile tone curve** switch that appears only when the profile carries one, and a warning when a profile is for another camera (`panel/assets.slint:8-187`) | ~ matrix path + ICC LUT in the pipeline; no panel |

**Recommendation: adopt GreyCard's camera-profile list when the panel is built.** It is the only surface in the survey
that makes a DCP list usable: grouped by body, the open frame's camera first, and the profile's own tone curve as a switch
rather than a hidden behaviour. Keep darktable's `colorin` unexposed — working-profile and intent are export decisions in
our design, not Develop ones.

### 2.20 Tone mappers — `agx`, `sigmoid`, `filmicrgb`, `basecurve`

This is the module family the owner's question is really about: four display transforms, 90 params-struct fields between
them, and three different answers from the three editors.

| Control | darktable | GreyCard | LUMINEXIS |
|---|---|---|---|
| Which mapper | ✓ all four as modules; the pipeline uses whichever is in the history | ✓ **one switch**: "Display curve: Per channel / AgX" in LIGHT (`panel/edit.slint:167-177`, `greycard-edit/src/sections.rs:20-40`). No Filmic, no Base curve, no Sigmoid | ✓ four "characters" as pills in the Rendering card (`ui/app.slint:1845-1851`), `lx-semantic/src/rendering.rs:14-43` |
| AgX look | ✓ lift, slope, brightness, saturation, preserve hue (`agx.c:100-104`) | — (fixed at Blender's *Punchy*; a `blender_punchy_soft` variant exists only in code, `greycard-render/src/agx.rs:461-505`) | ~ in the table (`rendering.rs:134-141`) |
| AgX dynamic range | ✓ black/white relative EV, dynamic range scaling (`agx.c:107-109`) | — | ~ in the table |
| AgX curve | ✓ pivot x/y, contrast, toe/shoulder start, toe/shoulder power, gamma, auto-gamma, target black/white (`agx.c:114-132`) | — | ~ in the table |
| AgX primaries | ✓ base primaries, disable adjustments, 6 insets, 6 rotations, 2 master ratios, 6 outsets, 6 unrotations, reverse all (`agx.c:135-154`) | — | ~ in the table, behind a "Primaries" fold |
| AgX presets | ✓ 7 (`blender-like\|base`, `blender-like\|punchy`, `scene-referred default`, `sigmoid-like\|default`, `sigmoid-like\|smooth`, `smooth`, `unmodified base primaries`) | — | — |
| Sigmoid | ✓ 14 fields, 3 collapsible sections, 5 presets (`sigmoid.c:892-968`) | — | ✓ all 14 as 4 rows + 8 primaries + 2 display-luminance rows (`ui/app.slint:1860-1901`, `rendering.rs:92-115`) |
| Filmic rgb | ✓ 32 fields on 5 pages, 1 preset (`filmicrgb.c:169-198, 4367-4553`) | — | ~ 29 in the table (`rendering.rs:176-206`); panel shows "Full controls coming" (`ui/app.slint:1860-1863`) |
| Base curve | ✓ 8 fields: 3 banks of nodes/type, exposure fusion, stops, bias, preserve colours (`basecurve.c:55-72`) | — | ~ 4 in the table (`rendering.rs:120-131`); curve arrays deliberately opaque (`rendering.rs:118`) |
| Mapper presets | ✓ 7 + 5 + 1 + 1 | — | — |
| Compare mappers | — | ~ via the Display curve switch (two, not four) | ✓ "Compare characters (Shift+R)" with four real renders (`ui/app.slint:1852-1854`) |

**GreyCard's presentation.** One segmented control in LIGHT, two options, no parameters at all. Its AgX is not a
configurable transform; it is a *look* the user can adopt, and everything about the formation (inset, rotation, outset,
sigmoid powers, Punchy grade) is compiled in. The documentation explains the choice in photographic terms only: "AgX takes
bright, saturated colors to white more gradually and keeps their hue. Neon, stage lights and deep blue skies often look
more natural" (`docs/guide/develop.md:369-372`).

**Recommendation: keep ours, and expose the tables behind a fold — the middle path.** This is the strongest confirmation
in the survey of the owner's instinct: an editor that ports darktable's AgX and then exposes 0 of its 36 parameters is
still a credible editor, because the *choice* of mapper is the photographically meaningful decision and the parameters are
not. But GreyCard's answer goes too far for us in one respect: it offers two mappers where we have four exact ports, and
it can offer no character comparison. Ours should be: the four character pills (already built), Compare characters
(already built), and the active character's parameters behind *Advanced* with 4–6 visible and the rest folded — Sigmoid
already works this way and is the template. Do **not** copy GreyCard's "one switch" for the mapper choice, and do **not**
expose the presets (they are looks; our Looks shelf is the right home for a named, visible set of values).

---

## 3. Cross-cutting patterns worth copying

These are surface decisions, not module decisions, and each is cheap:

1. **A section switch that means "as if this were not here", with the values kept and dimmed**
   (`kit/section.slint:50-56, 68-69` in GreyCard's `Section`). We have the enable/disable semantics in the semantic layer
   but not as a visible per-card switch.
2. **A header action for the one automated thing the section can do** — GreyCard's Auto in LIGHT's header takes no row
   (`panel/edit.slint:55-58`). This is a direct answer to "how do we add Auto without a row of clutter".
3. **Auto switches instead of Auto buttons**: the measured value shows in the field ("auto 0.72") and the slider dims
   (`panel/edit.slint:597-601`). Better than a button, because the result is visible.
4. **A mode row per fault, with the reason a mode cannot be picked on hover** (`panel/lens.slint:11-56, 380-395`). This
   is the pattern our Optics card should use for every "Auto" we ship.
5. **Advanced options as a fold, not a page** (`panel/lens.slint:550-675`). Darktable uses notebook pages; GreyCard uses
   one fold inside the section. A fold keeps the module in one visual place, which is why GreyCard's LENS fits the panel's
   334 px default width (`theme.slint:97`) and darktable's is a notebook.
6. **Direction is shown before the number**: colour-graded slider tracks for Temp/Tint (`panel/color.slint:229-232,
   253-256`) and the global Colour sliders (`:294-309`).
7. **The reading tells the truth**: a Weight at 3× strength reads −3 EV, not −1 (`panel/color.slint:533-544`).
8. **A hint line instead of a dead control** when a section cannot act ("learned: not on this graphics card",
   `panel/edit.slint:225-228`).

## 4. Recommendations, ranked

Ordered by visible value per unit of work, and consistent with the UI principle in `docs/ui/DEVELOP-UI.md:24-26`
(innovative *and* intuitive, Lightroom-familiar, not a darktable clone).

| # | Decision | Module(s) | Recommendation | Why |
|---|---|---|---|---|
| 1 | **Noise panel** | `denoiseprofile` | **Adopt GreyCard's surface exactly**: Off/Profiled/Learned, one Strength 0.1–3 for profiled, tier + Luma/Chroma for learned | Closes the largest "ported but unreachable" gap in `docs/PARITY.md` with the smallest possible surface; 13 fields would be a darktable clone |
| 2 | **Rendering parameters for the other three characters** | `agx`, `filmicrgb`, `basecurve` | **Keep ours — expose the tables we already have** (`lx-semantic/src/rendering.rs:134-206`), with GreyCard's fold discipline: 4–6 sliders visible, the rest behind *Advanced* | GreyCard exposes **none**; darktable exposes 90. We already have the tables; the panel is the work, not the decision. This is the audit's cheapest visible win and GreyCard's absence confirms that hiding most of them is right |
| 3 | **Auto for tone** | `toneequal` + `exposure` | **Adopt GreyCard's** Auto as a Light-card header action, one history step, idempotent | One click, no row; it is the most-requested Lightroom behaviour we lack |
| 4 | **Midtones** | `toneequal` | **Adopt GreyCard's** sixth tone slider (its Midtones), routed to `toneequal.midtones` | We have no midtone control at all; the band already exists in the ported operator |
| 5 | **White balance** | `temperature` | **Adopt GreyCard's row** (As shot toggle, Auto + preset menu, Neutral dropper, graded tracks), keep our 12 illuminants and add the per-camera list inside the menu | GreyCard's is the only one of the three that makes the picker and the camera's own white reachable in four rows |
| 6 | **Lens panel** | `lens` | **Adopt GreyCard's per-fault mode rows**, plus two fine-tune sliders | The hover-reason pattern is the best answer to "the profile has no vignetting data" |
| 7 | **Defringe completion** | `defringe` | **Finish ours**: add Radius and Threshold rows; make On = 100% | Our panel is GreyCard's surface with two of its four controls missing |
| 8 | **Demosaic rows** | `demosaic` | **Adopt**: method menu + hot pixels Off/Normal/Aggressive | Two rows for a real capability; everything else stays automatic |
| 9 | **Structure** | `atrous`/`bilat` (ours) | **Adopt GreyCard's** third local-contrast band | One slider, a distinct photographic job, no darktable equivalent to reconcile |
| 10 | **Sharpening Auto** | `sharpen`/capture | **Adopt** Auto radius and Auto threshold as switches with the measured value in the field | Readout of maths we already do |
| 11 | **Grading wheel gestures** | `colorbalancergb` | **Adopt** enlarge-on-click and hold-to-constrain with the line/circle guide; keep our Live wheel | Removes a mode and adds precision without a numeric field |
| 12 | **Curves** | `rgbcurve` | **Keep the `TONE-CURVE.md` decision** (GreyCard maths, our widget); prefer GreyCard's 4-channel + R/G + B/Y row over darktable's L/a/b pages | Already decided; this survey confirms it |
| 13 | **Colour calibration** | `channelmixerrgb` | **Expose nothing.** If a monochrome surface is wanted, build GreyCard's Weight × Strength | The clearest case where GreyCard's omission is right |
| 14 | **`shadhi`, `highlights` internals, `ashift` fields, `atrous`/`bilat` parameters, `colorequal` analysis, `lens` fine-tune beyond two sliders, `toneequal` mask controls** | — | **Expose nothing** | Every one of these is a parameter that turns a control into a module; GreyCard exposes none of them either |

**What GreyCard gets wrong, so we do not copy it.** Its As-shot, Auto and picker are the right *shape* but the presets are
camera-independent ("They are the same light on every camera", `docs/guide/develop.md:226-228`), which throws away the one
thing a raw knows. Its Noise section has no reason line for *why* the learned tier is missing beyond a card message. Its
Defringe has no radius control surfaced outside the section, so a frame with a wide fringe cannot be tuned. Its capture
sharpen has no Show-mask equivalent on our Alt-preview. And it has no equivalent of our Live wheel, colour strip or
ChromaScope advice, which remain the reason a photographer would choose us over either.

---

## 5. Owner decisions this asks for

1. **Confirm "not a darktable clone" for the rendering characters.** GreyCard exposes 1 switch where darktable exposes 90
   parameters and we expose 14. The recommendation is to expose our existing tables behind a fold, not to keep them dark
   and not to flatten them into a switch.
2. **Approve GreyCard's Noise surface** as the shape of the Noise panel (three modes, one strength, tier + two blends).
3. **Approve adding Midtones** as a sixth tone slider (a new visible control, so it is a product decision).
4. **Approve the Lens panel's per-fault mode rows** as our pattern for any "Auto" that can be unavailable.

## 6. What could not be measured

- **Rendered equivalence of the surfaces.** This is a source survey. Whether GreyCard's Midtones at +1 EV looks like our
  Highlights at +40 was not measured; it would need paired renders on the corpus, and the operators are not the same
  maths, so a match is not expected.
- **GreyCard's panels at a photographer's real window size and DPI.** The shots are 340 px logical width at 100 % (the
  panel's own default is 334 px, `theme.slint:97`) on the software renderer. GreyCard's live window at 150 % DPI would
  show the same layout with different raster sizes; nothing in the survey depends on that.
- **GreyCard's runtime behaviour** (what a control actually does to a photo). Everything above is read from source and
  documentation; no GreyCard render was made for this task. The P5-28 renders remain the only behavioural evidence
  (`docs/tasks/P5-28-result.md`).
- **darktable's own defaults as a photographer sees them.** The `$DEFAULT` values in the tables are the params-struct
  defaults; a stock history may set others (recorded per module in `docs/PARITY.md`).
- **The widget counts are static.** They are counted from source, so a control built in a loop counts once (our 24 mixer
  fields, GreyCard's 8 swatches) and a control inside an `if` counts whether or not it is currently shown. The figures are
  comparable across the three editors because the same rule is applied to each.

## 7. How this was verified

```powershell
# darktable's params, widgets, pages and presets, from the 5.6.2 checkout
C:/msys64/ucrt64/bin/python.exe extract_dt_controls.py   # 42 modules -> dt-controls.json/.txt
C:/msys64/ucrt64/bin/python.exe extract_dt_gui.py        # 38 modules -> dt-gui-lines.json/.txt
C:/msys64/ucrt64/bin/python.exe extract_dt_pages.py      # notebook pages -> dt-pages.json

# GreyCard's slint widgets and the fair counts
C:/msys64/ucrt64/bin/python.exe extract_controls.py      # 81 components, 447 widgets -> greycard-controls.json/.txt
C:/msys64/ucrt64/bin/python.exe counts.py                # per-module totals
C:/msys64/ucrt64/bin/python.exe fair_counts.py           # 90 value controls in the Develop tab

# the offscreen panel shots (no window; software renderer)
cd D:\Dev-temp\luminexis\P8-28\snap
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-28\target'; $env:CARGO_BUILD_JOBS='3'
cargo build --offline --release
D:\Dev-temp\luminexis\P8-28\target\release\gc-snap.exe D:\Dev-temp\luminexis\P8-28\shots
```

| Check | Result |
|---|---|
| darktable modules read | 42 params structs (the 38 in the survey plus `colisa`, `levels`, `clipping`, `velvia`), **427 fields** over the 38, 104 presets, 32 notebook pages |
| GreyCard components read | 81, **447 widgets** (269 value-bearing, 174 actions), 110 widgets in the Develop tab's 18 sections |
| GreyCard edit-struct fields read | 12 files in `greycard-edit` (light, tone, white balance, mixer, grading, tint, bw, colour, curves, vignette, grain, lens, noise, detail, sharpen, output sharpen) |
| Panel shots rendered | **14/14**, 340 px wide, no window created, 0.34 MB total |
| Source trees modified | none (darktable and GreyCard are read-only from this project; only `C:\Dev\LUMINEXIS_data\review\control-surface-p828\` and this doc were written) |
| Application code changed | none |
| Tests / tolerances touched | none |
