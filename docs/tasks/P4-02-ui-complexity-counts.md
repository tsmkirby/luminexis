# P4-02 UI-complexity counts: darktable modules vs GreyCard panels

Status: done (read-only repo intelligence, Haiku, 2026-12-14). Input to ADR-002 "UI complexity" axis. Facts only; no
judgement of innovation or Lightroom-likeness beyond the mapping column. No builds, no git, no edits to source.

## Method and caveats

- **dt sources:** `spikes/s4_dt_build/src/src/iop/<name>.c` (lens is `lens.cc`). Counts are `gui_init` bodies (awk,
  `^void gui_init(` to `^}`) cross-checked against file-wide grep. Widgets created inside helper functions called from
  `gui_init` are counted (agx, colorequal, channelmixerrgb). Macro-generated widgets are expanded by hand
  (channelmixerrgb `NOTEBOOK_PAGE`, colorequal `GROUP_SLIDERS`), so those rows are **manual, unverified by compiler**.
- **Column definitions:** S = sliders (`dt_bauhaus_slider_*`), C = comboboxes, T = toggles plus GTK check buttons (chk),
  P = colour pickers (`dt_color_picker_new`; attached to a slider, so **not** added to total), tabs = user-facing
  notebook pages or mode stacks, graph = custom curve or drawing-area widget (Y/N). **total = S + C + T + chk.**
- **Params fields:** awk count of declaration lines in `typedef struct dt_iop_<name>_params_t`. Heuristic: a line with
  two names or a nested struct is undercounted. Treat as +/-2.
- **GreyCard counts:** grep of `Slider`, `ComboBox`, `Toggle`, `Segmented`, `CurveEditor`, `PanelButton` per `.slint`,
  then the named controls enumerated by line. Import lines removed. Expect +/-1 per section. Conditional controls
  (local vs global mode) are noted, not summed.
- **LR column:** general knowledge of Lightroom Classic Develop panels, not checked against the app. Marked
  "(general knowledge)" where no clean equivalent exists.

## Table

Abbreviations: GC = GreyCard; `edit.slint` = `spikes/s5_greycard/src/crates/greycard-slint/ui/panel/edit.slint`.

| module | dt controls total (S/C/T/P/tabs/graph) | dt params fields | GC panel + controls | LR equivalent (general knowledge) |
|---|---|---:|---|---|
| exposure | 8 (5/1/2/1/2 mode stack/Y) | 7 | Light: Exposure (S); Auto (button). No deflicker or black point. | Basic: Exposure |
| sigmoid | 10 (8/2/0/0/0/N), 2 collapsible | 14 | Light: display-curve Segmented ("Per channel" / "AgX"), Contrast, Highlights, Midtones, Shadows, Whites, Blacks | none direct; Basic Contrast/Highlights/Whites/Blacks nearest |
| filmicrgb | 28 (19/6/3/4/5/Y) | 29 | Light: display-curve Segmented only (no filmic-specific knobs) | none direct |
| agx | 36 (32/1/3/5/2 fixed + 1 conditional/Y), 3 collapsible | 36 | Light: "AgX" option of display-curve Segmented only; no AgX parameter sliders | none direct |
| toneequal | 18 (16/2/0/0/3/Y) | 18 | Light: Highlights, Midtones, Shadows (coarse, no zone equalizer) | Basic Highlights/Shadows/Whites/Blacks; Masking luminance range |
| colorbalancergb | 34 (33/1/0/6/3/Y); 2 colour buttons not counted | 33 | Grading: 3 wheels (Shadows, Midtones, Highlights) + Hue, Strength, Balance (3 S). Color: Vibrance, Saturation (2 S) | Color Grading (Shadows/Midtones/Highlights/Global, Blending, Balance); Color Vibrance/Saturation |
| colorequal | 32 (31/0/1/2/4/Y), 1 collapsible | 32 | Mixer: 8-band Swatches + Hue, Saturation, Luminance (3 S), Pick, Reset | Color Mixer (Hue/Saturation/Luminance x 8 colours) |
| rgbcurve | 4 (0/3/1/2/3/Y) | 5 | Curves: channel Segmented + CurveEditor (Point mode) + 4 parametric S (Highlights, Lights, Darks, Shadows) | Tone Curve (Point/Parametric, per channel) |
| rgblevels | 2 (0/2/0/1/3/Y) | 3 | None. No panel (grep of `ui/` for "Levels" empty); engine only in `greycard-edit/src/levels.rs` | none (Tone Curve Point per channel nearest) |
| channelmixerrgb | 38 (25/5/7/1/7/Y), 2 collapsible, 1 chk | 14 | WhiteBalance: Temperature, Tint (2 S), As shot or Follow global (T), Auto, Neutral, illuminant menu | Calibration (Shadows tint; Red/Green/Blue primary Hue and Saturation) + White Balance Temp/Tint |
| temperature | 8 (7/1/0/1/0/N), 1 collapsible | 5 | WhiteBalance: Temperature, Tint (2 S), As shot (T), Auto, Neutral | White Balance Temp/Tint |
| highlights | 10 (7/3/0/0/0/N) | 12 | Light: Highlights (S). Highlight fill (T) sits in Light but is owned by Demosaic (edit.slint:109) | Basic Highlights; Highlight Recovery |
| sharpen | 3 (3/0/0/0/0/N) | 3 | SharpenSection: Radius, Iterations, Threshold (3 S), Auto radius, Auto threshold, Show mask (3 T). Detail: Sharpen (S, local only) | Detail: Sharpening Amount/Radius/Detail/Masking |
| diffuse | 15 (15/0/0/0/0/N), 5 unlabelled sections, no collapse | 15 | Detail: Texture, Structure (S); Clarity (S) approximately | Presence Texture (nearest) |
| bilat | 7 (6/1/0/0/0/N) | 5 | Detail: Clarity (S) | Presence Clarity |
| hazeremoval | 2 (2/0/0/0/0/N) | 4 | Detail: Dehaze (S) | Presence Dehaze |
| denoiseprofile | 15 (8/3/4/0/6/Y) | 16 | NoiseSection: Luma, Chroma, Strength (3 S), Denoise (T), 2 Segmented, 2 buttons | Detail: Noise Reduction (Luminance, Color, Detail, Contrast) |
| lens | 20 (11/7/1/0/3 method stack/N; chk 1), 2 collapsible | 26 | LensSection: Maker and Lens ComboBox, about 12 to 13 S, 6 T (Profile, Distortion, Chromatic aberration, Vignetting, Auto scale, Defringe) | Lens Corrections: Profile, Remove CA, Manual Distortion/Vignetting/CA, Defringe |
| cacorrect | 2 (0/1/1/0/2 stack/N) | 2 | LensSection: Chromatic aberration (T, lens.slint:270) | Lens: Remove Chromatic Aberration |
| crop | 5 (4/1/0/0/0/N), 1 collapsible | 6 | CropSection: Aspect and Guides ComboBox (2), Portrait and Past the edge (2 T), Custom aspect text, Draw and Done buttons | Crop: Aspect, Angle, Overlay |
| flip | 0 (no widget in gui_init; presets menu and reset label only) | 1 | RotateSection: Flip and Flip vertical buttons (crop.slint:332-347) | Transform flip (general knowledge; placement not verified) |
| ashift | 10 (8/2/0/0/0/N), 1 collapsible; buttons not counted | 17 | Rotate: Angle (S), Level, Auto level, Rotate L/R, Flip, buttons. Perspective: Vertical, Horizontal, Stretch, Shear (4 S), Verticals, Horizontals, Reset all | Transform Upright: Auto, Level, Vertical, Horizontal, Rotate, Aspect, Scale, X and Y Offset |
| grain | 3 (3/0/0/0/0/N) | 4 | GrainSection: Amount, Size, Roughness (3 S global; Amount alone when local) (edit.slint:758-846) | Effects Grain: Amount, Size, Roughness |
| vignette | 10 (8/1/1/0/0/N), 1 section | 10 | VignetteSection: Amount, Midpoint, Feather, Roundness (4 S) (edit.slint:667-756) | Effects Post-Crop Vignetting (Amount, Midpoint, Roundness, Feather, Highlights) |
| colorzones | 5 (1/3/0/2/3/Y), chk 1 | 7 | None direct. Nearest: MixerSection (per-band H/S/L) or CurvesSection | none direct (Color Mixer nearest) |
| velvia | 2 (2/0/0/0/0/N) | 2 | ColorSection: Saturation (S). Partial | Presence Vibrance/Saturation (nearest) |
| vibrance | 1 (1/0/0/0/0/N) | 1 | ColorSection: Vibrance (S) (color.slint:267) | Presence Vibrance |

## Notes (file:line evidence for surprises)

1. **Plain gui_init counts undercount agx.** `agx.c:2449-2483` `gui_init` only creates three notebook pages and calls
   helpers. Sliders live in `_create_basic_curve_controls_box` (agx.c:1817-1868), `_add_look_sliders` (1893-1913),
   `_create_advanced_box` (1982-2023), `_add_exposure_box` (2040-2072), `_setup_purity_slider`/`_setup_hue_slider` (2199,
   2224) called 12 times from `_create_primaries_page` (2300-2409). Total 32 S (5 + 5 + 5 + 3 + 12 + 2 primaries).
   Three collapsible sections (agx.c:1935, 1949, 1971). The curve tab is conditional on a config key (agx.c:2469).
   The graph is `_agx_draw_curve` (agx.c:1416, connected 1956).
2. **channelmixerrgb is the largest control surface of the set.** `NOTEBOOK_PAGE` macro (channelmixerrgb.c:4621-4640)
   emits per page 3 sliders and 1 toggle (`normalize_*`). It is invoked six times (4645-4655): R, G, B, colorfulness,
   brightness, gray. A literal grep of gui_init shows about 11 S, which misses the expansion. Expanded: 2 CAT sliders
   (temperature, gamut), 2 illuminant xy sliders (illum_x, illum_y at 4505, 4512), 3 spot-mapping sliders (4585, 4592,
   4600), 18 page sliders = **25 S**; 4 CAT combos plus version combo = **5 C**; clip plus 6 normalize = **7 T**.
   Seven notebook pages, two collapsible sections (4528, 4666), one check button (4556).
3. **colorequal's 24 per-hue sliders are macro-generated.** `GROUP_SLIDERS` (colorequal.c:3025-3030, invoked for hue,
   saturation and brightness at 3030, 3048, 3066). Sliders at 3032-3082 are 8 per group. Plus options tab (2886).
   Totals as in the table: 31 S includes hue_shift, white_level, and five more outside the groups.
4. **denoiseprofile has six user tabs across two notebooks** (denoiseprofile.c:3600-3612: all/R/G/B, Y0/U0V0), plus a
   transition-curve graph (3617) and a curve area (3630).
5. **Not user tabs:** highlights.c:1347-1348 (`notapplicable`/`default`) and temperature.c:2214-2215
   (`enabled`/`disabled`) are state-driven stacks. Excluded from tabs.
6. **flip has no user control in gui_init.** flip.c:596-603 creates a reset label only. Orientation is via the presets
   menu (flip.c:448-473). GC gives flip two buttons (crop.slint:332-347). Mark the dt "0" as a real count.
7. **Basic/advanced split exists only in toneequal.** Tabs "simple" (toneequal.c:3237), "advanced" (3278), "masking"
   (3343). Other modules use collapsible sections (sigmoid.c:913, 956; exposure.c:1264; ashift.c:5977; crop.c:1408;
   temperature.c:2173; lens.cc:4497, 4572; channelmixerrgb.c:4528, 4666; colorequal options; agx 3).
8. **GC's sharpen is more complex than dt's.** dt sharpen gui_init is 16 lines with 3 sliders (sharpen.c:412). GC
   SharpenSection (edit.slint:515-602) has 3 S + 3 T, and Detail adds a local-only Sharpen slider (edit.slint:442).
   Output sharpen adds 3 S + 1 T (604-666). This is the one place GC exposes more controls than the darktable module.
9. **GC merges tone-mapping choice into one Segmented.** edit.slint:167-181 `options: ["Per channel", "AgX"]`. No
   filmic or sigmoid knobs. The engine enum has a `norm` alias (greycard-edit/src/sections.rs:19-27). So the GC tone-map
   has two options, dt has three modules (sigmoid, filmic, agx) with about 60 combined sliders/combos.
10. **GC has no rgblevels panel.** `greycard-slint/ui/panel/*.slint` has no Levels component. `greycard-edit/src/levels.rs:27`
    defines `Level`, engine only. Mark as a GC gap, not a parity claim.
11. **GC crop panel bundles three dt modules.** crop.slint holds CropSection (8), RotateSection (267) and
    PerspectiveSection (400). Those map to dt crop, flip and ashift. Combined GC count about 15 S/C/T + about 25 buttons.
12. **GC mask panel repeats adjustments per mask.** mask.slint:291 `AdjustmentsSection` has about 20 `EditSlider`
    (Refine edge, Opacity, Low/High/Near/Far with fades, Hue, Width, Chroma, brush size/feather/opacity). Outside the
    module scope but it is the largest slider count in the GC panels (grep 20). Relevant to the complexity axis if the
    per-mask UI is compared.

## Unverified

- dt counts are awk over source, not compiled. Macro expansions (channelmixerrgb, colorequal) are manual.
- colorbalancergb colour wheels: no custom wheel widget found in gui_init (grep for `wheel` empty). Only the masks
  drawing area (colorbalancergb.c:1970) and two `gtk_color_button` (2032, 2037) are non-slider widgets. Unverified
  whether the 4-ways page has any custom drawn control.
- ashift and flip button counts excluded from totals.
- Params fields are heuristic (+/-2).
- GC "about 12 to 13" lens sliders: enumerated 12 (lens.slint:286-480), grep gives 13.
- GC Tint section (color.slint:866-1008): tint-enabled property may be a toggle; not confirmed.
- All LR equivalents are general knowledge, not checked against Lightroom Classic.
