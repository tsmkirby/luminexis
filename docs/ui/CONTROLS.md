# Semantic controls: Basic, White Balance, Rendering and Color Mixer (mapping version 3)

Crate: `luminexis/crates/lx-semantic` (registry data in `src/lib.rs`, WB in `src/wb.rs`, parser in `src/command.rs`).
Source: darktable 5.6.2, `spikes/s4_dt_build/src/src/` (read-only). Native modules are the project default mapper chain:
workflow default is `scene-referred (sigmoid)` (`data/darktableconfig.xml.in:3898-3909`).
All numbers below are product-specific, uncalibrated starting points. They are not equivalent to any other editor's sliders,
and "EV" appears only where a native field is physically in EV (exposure, tone equalizer bands).

## Rules
- UI writes canonical `SemanticState` (value per control + WB preset + as-shot/auto chromaticity). `compose()` is a pure
  function of that state and always emits every owned native field in a fixed order. No deltas are ever accumulated.
- Neutral leaves loaded values untouched. Reset restores the captured native value for fields that have been edited.
  Source defaults serve as the fallback before capture.
- A native field written by two controls must be declared `SumClamped` with additive (`Lin`) transfers; all others are
  `Exclusive`. A test fails otherwise. The only shared fields are `toneequal.deep_blacks` (Shadows + Blacks) and
  `toneequal.whites` (Highlights + Whites).
- Rendering owns mapper parameters under `rendering.<mapper>.<param>`. Basic owns its existing fields in the table below.
- Mapping version 3 adds the Color Mixer. Basic and Rendering transfers are unchanged from version 2.
  Version 2 recorded the change to Basic Contrast and character switching.

## Controls

### Copying and syncing photos

- **Copy Settings** (Ctrl+Shift+C) saves the active photo’s committed settings in the app clipboard. Choose the groups in the dialog, then use **Paste Settings** (Ctrl+Shift+V) on a photo or selection. **Paste Previous** (Ctrl+Alt+V) uses the previous photo in the current workspace and the default groups.
- **Sync Settings** (Ctrl+Shift+S) uses the active photo as the source and applies the checked groups to the rest of the selection. In Develop, Ctrl-click filmstrip photos to add or remove targets and Shift-click to select a range. Library supports its existing select-all and range commands. **Auto Sync** applies changes from subsequent committed edits in the enabled groups. Other values on the target photos are kept. Enable or disable it from the Develop menu or command bar.
- Light contains exposure, highlights, shadows, whites and blacks. Tone / Presence contains contrast, vibrance and saturation. Colour includes white balance, mixer and grading. Detail and Optics currently transfer capture sharpening and defringe respectively. Rendering character includes the map and its controls. Masks / Local layers replaces the layer stack when selected and starts unchecked. Effects and Crop and geometry are disabled until those settings have an editable catalogue representation.
- Exposure is absolute. The source’s final exposure uses the source’s baseline and slider value, regardless of the target’s prior exposure or capture compensation. White balance is absolute as well. Fixed presets keep the same illuminant. As Shot and Auto carry the source illuminant and its Temp/Tint values. The target’s own camera white balance is retained for Reset or choosing a preset again.
- **Reset Settings** restores each selected photo’s own original catalogue edit state. Each transfer or reset adds one history step per changed photo. Undo or redo the batch as a single operation in the current session. The individual histories, including the transferred settings, are saved in the catalogue and used by export.
- In Develop, **View → Show / Hide Navigator** (Ctrl+Alt+N) overrides the current visibility. **Show Navigator** includes Fit view, **Hide Navigator** keeps it hidden when zoomed, and **Navigator Auto** shows it only beyond Fit. The app remembers the choice.

| ID | Label | Display range | Neutral | Units | Step / fine / strip | Scope |
|---|---|---|---|---|---|---|
| `basic.temp` | Temp | -100..100 | 0 | mired shift, + = warmer image | 1 / 0.1 / 10 | global |
| `basic.tint` | Tint | -50..50 | 0 | duv x1000, + = magenta image | 1 / 0.1 / 5 | global |
| `basic.exposure` | Exposure | -5..5 | 0 | EV (physical) | 0.05 / 0.01 / 0.5 | global + local |
| `basic.contrast` | Contrast | -100..100 | 0 | slider | 1 / 0.1 / 20 | global |
| `basic.highlights` | Highlights | -100..100 | 0 | slider | 1 / 0.1 / 25 | global + local |
| `basic.shadows` | Shadows | -100..100 | 0 | slider | 1 / 0.1 / 25 | global + local |
| `basic.whites` | Whites | -100..100 | 0 | slider | 1 / 0.1 / 25 | global + local |
| `basic.blacks` | Blacks | -100..100 | 0 | slider | 1 / 0.1 / 25 | global + local |
| `basic.vibrance` | Vibrance | -100..100 | 0 | slider | 1 / 0.1 / 25 | global + local |
| `basic.saturation` | Saturation | -100..100 | 0 | slider | 1 / 0.1 / 25 | global + local |

Local scope means the same semantic control later maps to a masked instance of the same module (multi-instance with
blend mask). Local instances are not implemented in this slice; the tone equalizer is itself mask-based internally.

## Bindings and transfer functions

| Control | Native module.field (dossier / source reference) | Transfer (semantic v to native) | Ownership | Interacts with |
|---|---|---|---|---|
| Exposure | `exposure.exposure` (`exposure.c`, dossier `exposure.md` params table; default +0.7 scene-referred raw) | native = 0.7 + v | Exclusive | Contrast, Highlights, Whites |
| Contrast | `colorbalancergb.contrast` (`colorbalancergb.c:99-100`, default 0, range -1..1) | native = clamp(loaded + v/200, -1, 1), so -0.5..0.5 at the default, with exact loaded neutral | Exclusive | Exposure, Highlights, Shadows |
| Highlights | `toneequal.midtones` (-3 EV), `.highlights` (-2 EV), `.whites` (-1 EV) | += v * (0.15, 0.75, 0.35)/100 EV | whites: SumClamped(+Whites); others Exclusive | Whites, Exposure, Contrast |
| Whites | `toneequal.whites` (-1 EV), `.speculars` (0 EV) | += v * (0.65, 1.00)/100 EV | whites: SumClamped(+Highlights); speculars Exclusive | Highlights, Exposure |
| Shadows | `toneequal.shadows` (-4 EV), `.blacks` (-5 EV), `.deep_blacks` (-6 EV) | += v * (0.75, 0.40, 0.10)/100 EV | deep_blacks: SumClamped(+Blacks) | Blacks, Contrast |
| Blacks | `toneequal.deep_blacks` (-6), `.ultra_deep_blacks` (-7), `.noise` (-8) | += v * (0.40, 0.80, 0.50)/100 EV | deep_blacks: SumClamped(+Shadows) | Shadows |
| Vibrance | `colorbalancergb.vibrance` (`colorbalancergb.c` params v4, -1..1, default 0) | native = v/100 | Exclusive | Saturation |
| Saturation | `colorbalancergb.saturation_global` (-1..1, default 0) | native = v/100 | Exclusive | Vibrance |
| Temp, Tint, preset | `channelmixerrgb.illuminant, .x, .y, .temperature, .illum_fluo, .illum_led` | see White balance | Exclusive, composed by one WB function | each other, As Shot baseline |

SumClamped fields add the module default (0) to the summed contributions and clamp to the native range (tone equalizer
-2..2 EV). Tone equalizer band centres are -8..0 EV at `toneequal.c:154-155`. Field names, not the GUI descriptions, are used
(the descriptions are shifted: field `shadows` is described "mid-tones"); the bridge matches field names first via `get_f`.

### Why these modules
- **Exposure to exposure**: the only module that is a physical EV scale on scene-linear data, upstream of tone mapping.
- **Contrast to Color Balance RGB**. Its native power function uses exponent `1 + contrast` and pivots around the
  loaded `grey_fulcrum`, which defaults to 0.1845 (`colorbalancergb.c:99-100,761,1106-1107`). The linear transfer
  is monotonic and keeps the exponent in 0.5..1.5 at the source default. The scene-referred pipe runs this adjustment
  upstream of all four mappers (`common/iop_order.c:371-379`), so the same Basic control works with every character.
- **Highlights/Shadows/Whites/Blacks to tone equalizer**: bands are EV-addressed, scene-referred, smooth, with guided/EIGF mask
  refinement against halos. The alternative (sigmoid white/black target, exposure black) either changes the mapper's display
  targets or moves the raw black level, which is a different operation than a tonal band, and would collide with Exposure.
  Caveat: Blacks drives the -8..-6 EV bands, so positive Blacks also lifts noise.
- **Vibrance/Saturation to color balance rgb**: it has distinct vibrance and saturation controls in a perceptual space
  (`colorbalancergb.c`); this slice uses only the two global fields so the Color Grading panel keeps the wheels.
- **Temp/Tint to color calibration (channelmixerrgb), not white balance (temperature)**: in the scene-referred workflow the
  white balance module is set to camera reference (`temperature.c:1177`, preset 4 in the probe on a Nikon NEF) and the
  chromatic adaptation is done in color calibration (`channelmixerrgb.c:3862-3906`, CAT16), so writing multipliers into
  `temperature` would double-correct. Also, camera multipliers need the camera matrix, which a std-only crate does not have.

## White balance

In Light, As Shot switches between the camera white at zero offsets and the last setting put aside on this photo
during the session. Auto estimates the light. The preset button opens the full camera and illuminant menu and shows the chosen name. Up and
Down move the highlight, Return chooses it and Escape closes the list. Left and Right step presets and camera tuning.

Press W or choose Tools > Pick a Neutral Color to sample a neutral area of a Bayer or X-Trans RAW. The grid shows
display RGB. The measurement averages black-corrected camera samples from the corresponding area, undoing the
photo geometry. Shift-click keeps the picker active. Escape or W ends it. Space-drag pans and the wheel zooms.
Shift+W still toggles Masks. Picking takes over from inspection, touch or hand mode. Switching to another photo tool
ends the pick. Picked stores the measured illuminant as custom xy with zero offsets. Transfer keeps that light
on the destination, and Temp and Tint shift it from that base.

Preset list (label, native): As Shot (`illuminant` 10 CAMERA), Auto (CAMERA, or CUSTOM x,y when an estimate is supplied),
A (1), D50 (0 PIPE), D55/D65/D75 (2 D with `temperature` 5500/6504/7500), E (3), F2/F7/F11 (4 F with `illum_fluo` 1/6/10),
LED B5 (5 with `illum_led` 4). Enum values: `common/illuminants.h:28-36,45-67`. Chromaticities: `illuminants.h:86-116, 245-312`.

- Plain preset (Temp = Tint = 0): writes the selector (and `temperature`/`illum_*` where used) only; x, y stay as loaded.
- Temp or Tint non-zero: the baseline xy of the preset (As Shot uses `SemanticState::as_shot_xy`, which the caller reads
  from `channelmixerrgb.x/.y` once after load) is shifted in CIE 1960 uv, along the Planckian locus tangent for Temp
  (mired, + = warmer image = illuminant assumed bluer) and along the normal for Tint (+ = magenta image = illuminant
  assumed greener). Result is written as `illuminant` 7 (CUSTOM) with x, y. Locus data from `illuminants.h:138-177`.
- Auto: darktable's detect modes need the GUI/AI path (`channelmixerrgb.c`, `DT_ILLUMINANT_DETECT_*` behind
  `AI_ACTIVATED`), so Auto consumes an `auto_xy` estimate computed by the caller; without one it equals As Shot.
- Neutral does NOT write the loaded as-shot values: the loaded default on the test NEF is `illuminant` 6 (BB) with
  `temperature` 4833.9 and x,y 0.3502, 0.3550 (reload_defaults picks BB/D when the camera white is close to the locus,
  `channelmixerrgb.c:3901-3903`). Neutral writes `illuminant` 10 (CAMERA), which resolves the same chromaticity at commit
  (`:3115-3116`), within the approximation error of the BB/D curve fit.

## Reset semantics
- Reset of a control sets its value to neutral; the composed fields return to module defaults. Reset of Temp/Tint leaves the
  preset; `reset_wb` clears Temp, Tint and the preset; `reset_all` clears everything.
- Setting a value equal to the current one does not bump `version`.

## Test fixture ideas (implemented in `crates/lx-semantic/tests`)
- Neutral identity vs defaults (unit + on loaded RAW), ownership check, idempotence and history independence, endpoint and
  monotonic sweep, shared-field sum/clamp, WB presets and sign checks, reset, parser table, +1 EV mean-luminance ratio on a RAW.
- Done in P2-03 (tests/engine_controls.rs). Still to do: tone equalizer response ramps on a grey step wedge, color balance rgb
  vibrance/saturation on a synthetic chart, WB shift vs a darktable-cli render with matching xy.

## Command bar grammar
`<control> <n>`: signed number (`+20`, `-5`) is relative, unsigned (`20`) or `=n` / `to n` is absolute. `warmer|cooler [n]`
(Temp mired), `brighter|darker [n]` (Exposure EV, default 0.3), `more|less <control>` (one strip step), `reset [control|wb|all]`,
preset names (`d65`, `tungsten`, `as shot`, `wb f7`, ...), anything else is `Search(text)`. No fuzzy matching, no model.

## Opus decisions (2026-12-13)
1. **Bridge** — needs `Engine::add_module(id, module)` to append a module to history with its defaults. That is task P2-03.
2. **Shared tone-equalizer bands, sum-and-clamp** — accepted as a declared composition. The band weights are provisional
   until calibrated against renders (sweep plus the tone-equalizer dossier).
3. **Contrast → `sigmoid.middle_grey_contrast`** was the mapping in version 1. P4-06 supersedes it with
   `colorbalancergb.contrast` in version 2.
4. **Exposure baseline** — **changed.** Do not hard-code 0.7. Read `exposure.exposure` from the engine after load and
   store it as `baseline.exposure` (as with `as_shot_xy`). Semantic 0 EV = the loaded value. This covers non-raw images
   and other workflows.
5. **Temp/Tint → `channelmixerrgb` (CAT16)** — accepted (avoids a double white-balance correction in scene-referred).
6. **Neutral white balance** — **changed.** At Temp = Tint = 0 with preset As Shot, compose **no writes** to
   `channelmixerrgb`, so the loaded fields stay exactly as they are. Rule for every control: neutral = untouched
   loaded state, not a re-derived equivalent.
7. **Auto white balance** — accepted for now. Auto will later be computed in Rust from the render (a deterministic
   estimator, tested), never from the GUI.
8. **Parser** — accepted.
9. **Local scope** — deferred to the masks slice.

## P2-03 implementation notes (2026-12-13)
- `Engine::add_module(id, "toneequal")` exists (`dtb_add_module` in the shim): darktable's own `dt_dev_add_history_item_ext` with
  the module's default params, enabled. Pipe position is darktable's `iop_order` (toneequal 24.0 after exposure, colorbalancergb
  41.5 before sigmoid 45.3), not append order. Idempotent. Added modules are default-param but NOT identity: toneequal at all-zero
  bands shifts the render by up to 6.7e-3 (mean 1.2e-4), colorbalancergb by mean 5e-7, max 2.9e-2 on the most saturated pixels.
  So neutral = the module is **disabled** (render bit-identical to load, measured), not "added with defaults".
- `SemanticState::baseline` holds loaded values (`capture_baseline(|m, f| engine.get_param(..).ok())` once after load); exposure
  is `baseline.exposure` (0.7 on the test NEF, read as 0.699999988 f32).
- `compose()` writes only fields owned by a non-neutral control (neutral = empty, including channelmixerrgb).
  `compose_restoring(&mut applied)` also emits the baseline for fields written earlier that are neutral again; the caller enables
  `required_modules()` and disables added modules that are neutral. `compose_all()` = every field (tests, tools).

## P4-06 rendering parameters

`lx-semantic/src/rendering.rs` records native fields, hard ranges, defaults, displayed units and stepping.
Sources are `iop/agx.c:98-155,1817-1915,1982-2072,2199-2232,2361-2371`,
`iop/sigmoid.c:39-73,887-975`, `iop/filmicrgb.c:100-198,3151-3176,4338-4560`,
`iop/basecurve.c:54-72,489-530,2077-2120` and `bauhaus/bauhaus.c:3241-3273`.
The scene-referred default is Sigmoid. The worker uses native enable flags to select one mapper, leaving every
mapper's parameter values available when disabled. It captures the actual loaded defaults after preparing the modules,
including Filmic's image-dependent defaults. Base curve's curve arrays stay in darktable's native parameter block.

## Color Mixer (mapping version 3)

24 controls, `mixer.<band>.{hue,sat,lum}`, over darktable `colorequal`. Bands, in node order: red, orange,
yellow, green, cyan, blue, lavender, magenta. Only these controls write `colorequal`. `hue_shift` is read into the
baseline and never written; it moves the nodes and therefore the weights below.

| Channel | Semantic range | Neutral | Step / fine / strip | Native field | Transfer |
|---|---|---|---|---|---|
| Hue | −100..100 (% of the way to the neighbouring node) | 0 | 1 / 0.1 / 10 | `hue_<band>` (−180..180, default 0) | native = clamp(loaded + 0.45·v, −180, 180) degrees |
| Saturation | −100..100 | 0 | 1 / 0.1 / 25 | `sat_<band>` (0..2, default 1) | native = clamp(loaded + v/100, 0, 2) |
| Luminance | −100..100 | 0 | 1 / 0.1 / 25 | `bright_<band>` (0..2, default 1) | native = clamp(loaded + v/100, 0, 2) |

Hue is a fraction of the angular distance to the neighbouring colorequal node (`NODE_SPACING_DEG` = 45°, from
`_get_hue_node` at `k * 360/8 + hue_shift + 20`): +100 moves the band's node all the way to the next node (red +100
reaches orange's position), −100 all the way to the previous one (red −100 reaches magenta's). This replaces the earlier
±degrees mapping. End-to-end calibration against the Live wheel is still to do.

Colour strip (direct manipulation): drag a band's dot ↕ for luminance and ↔ for hue (direction locks after 5 px;
±100 per band spacing), Shift+drag for saturation, mouse wheel over a band for saturation (±5 per notch, Alt ±1),
Alt = fine, double-click = reset. The dot sits at its hue shift (dashed tether to home) and height of its luminance,
filled with the band's resulting colour, with a saturation ring. Keyboard on a focused band: ↑/↓ = luminance,
Ctrl+↑/↓ (or ←/→) = hue, Shift+↑/↓ = saturation; Alt = fine; Delete resets the band's luminance. There are no S/H/L
mode buttons; "Precise values" keeps numeric entry.

Semantic 0 composes no write, so the loaded render stays bit-identical. A non-zero mixer value makes `required_modules`
include `colorequal`. The worker adds and enables the module then, and disables it again when the edit returns to
neutral, the same pattern as the tone equalizer (the module is not an identity merely by being present).

The diagnostic basis is `colorequal`'s periodic radial basis, not a hand-made tent. Node `k` sits at
`deg2rad(k * 360/8 + hue_shift + 20)` (`_get_hue_node`, `colorequal.c:1642-1646`, `ANGLE_SHIFT` at 437-441).
Smoothing is `M_PI` for saturation, brightness, and the hue LUT at the default `smoothing_hue` of 1
(`commit_params`, `colorequal.c:1805-1822`). The kernel is the one in `_periodic_RBF_interpolate`
(`colorequal.c:1654-1707`): `m = ceil(3 * sqrt(smoothing))` cosine terms, `coeff(l) = exp(−l² / smoothing)`,
`kernel = exp(Σ coeff · cos(l · |hue − node|))`. `band_weights` is `A⁻¹ φ(hue)` with `A_ij = kernel(node_i, node_j)`.
At a node that vector is 1 on that band and 0 elsewhere, and the eight weights sum to about 1 (measured
0.9985..1.0000 around the circle). A midpoint is not 0.5/0.5: it is about 0.598 on each neighbour, then −0.127,
+0.036, −0.007. Up to four bands exceed 0.05. That full vector is diagnostic only.

A drag, a key nudge, and `sky` do not apply it. They keep positive weights ≥ 0.10, at most the three strongest.
The survivors are scaled by `α = 1 / Σ kept b_i²`, where `b` is the full basis at the sampled hue, so
`Σ b_i · w_i = 1`. Adding `w_i · d` to node `i` therefore moves the colorequal curve at that hue by `d`. The
scale is that basis dot product. It is not a renormalisation that forces the kept weights to sum to 1: at a
midpoint the two kept basis weights sum to about 1.20, `α` is about 1.40, and each gesture weight is about 0.84.
The negative lobes stay put, so the readout, the mixer dots, and the history step name only the kept bands.

Hue is darktable UCS 22 `atan2(V, U)` (`colorspaces_inline_conversions.h`, `dt_UCS_LUV_to_JCH`, 1314-1321), the angle
the LUT is built for (`colorequal.c:1685-1692`). The sample is the displayed linear Rec.2020 float: `input_matrix =
XYZ_D50_to_D65_CAT16 × Rec.2020 matrix_in` (`colorequal.c:1005`, CAT16 at `chromatic_adaptation.h:375-378`). White is
the module default `exp2(white_level)` with `white_level` 1, so Y = 2. This is the display-referred preview, not the
scene-linear buffer the module sees inside the pipe.

The neutral gate is OKLab chroma of that same preview (`lx_chroma::colour::linear_rec2020_to_oklab`, chroma
`hypot(a, b)`), threshold 0.05. It is not the inspector's UCS neutral cut. 0.02 was the starting point; on the
Nikon D750 fit render the ball centre is 0.021 and the strongest cyan/blue pixel is 0.039, so 0.02 still edits
that metal as cyan/blue, while the saturated cloth is 0.087–0.105 and the brass is 0.215. 0.05 sits in that gap.
Pixels under the threshold do not edit. The probe table is in `docs/tasks/P4-08-result.md` (P4-08b).

`sky` in the command bar (`sky hue +5`) splits a relative delta across the inspector probe's kept bands with these
gesture weights. With no coloured probe it falls back to cyan 0.5 and blue 0.5. An absolute `sky` sets every kept
band to that value and leaves the others. `aqua` is cyan and `purple` is lavender. `sat 500` and `less saturation`
stay Basic Saturation.

## Live wheel calibration

The cloud uses the sampled encoded sRGB Fit pixels shown on the canvas. Red is at the top and hue
increases clockwise on ChromaScope's standard wheel. Plotted radius is OKLab chroma.

The Live S/M/H handles write versioned native lx-grade parameters after the selected tone mapper.
The grade adds the handle vector on ChromaScope's wheel plane and inverts through lx-chroma into OKLab; full radius adds 0.035 wheel-plane chroma
before the tonal weights, endpoint protection and gamut compression. Luminance is an additive OKLab
L adjustment, weighted and faded in the same way. Smooth shadow and highlight pivots are 35 and 70 CIE L*, with a half-width of 3 L*; midtone weight is their complement.
Imported darktable colorbalancergb edits retain their independent native parameters.
P5-14 validation and empirical limitations are recorded in [P5-14-result.md](../tasks/P5-14-result.md).

Harmony advice tests bounded variants of each ranked oracle action through the normal full-Fit render path. The
search refits the chosen relationship independently on each candidate. Auto pins its baseline best relationship for
that comparison. Hue and selective saturation use the Color Mixer, with uniform, single-band and unequal band profiles.
Missing-node accents and tints add native S/M/H vectors in the wheel plane. The worker checks the reference grey ramp and the
photo's sampled neutral and colour-based skin candidates. The card displays only a qualifying result and reuses its
encoded frame on hover. Apply commits the same semantic values to history.

## Calibration data (P2-03, Nikon D750 NEF, Fit 1200, linear Rec.2020)
Mean EV change of luma over a region chosen by baseline scene luminance (tap `pre:channelmixerrgb`, EV from 1.0). `scene` = the
module gain at that tap, `display` = after sigmoid. Provisional weights unchanged; "design" = binding gains at +100.

| control | region (EV) | px | -100 scene | -50 scene | +50 scene | +100 scene | +100 display | design at +100 |
|---|---|---|---|---|---|---|---|---|
| Highlights | -2.5..-1.5 | 16407 | -0.604 | -0.305 | +0.291 | +0.589 | +0.602 | 0.75 EV (highlights band) |
| Shadows | -5..-3 | 274189 | -0.398 | -0.210 | +0.221 | +0.462 | +0.648 | 0.75 EV (shadows band) |
| Whites | -1.5..0 | 8940 | -0.801 | -0.390 | +0.408 | +0.801 | +0.436 | 0.65 (whites) / 1.0 (speculars) |
| Blacks | -8.5..-5.5 | 483522 | -0.155 | -0.076 | +0.080 | +0.155 | +0.192 | 0.8 / 0.4 / 0.5 (three bands) |

Reading: Highlights realises about 79% of its main band weight, Shadows about 62%, Whites sits between its two band weights, Blacks only
19-39% (the EIGF mask smooths the darkest pixels and the region mixes three bands). Display effect exceeds scene effect for
Shadows/Blacks (steep sigmoid toe) and falls short for Whites (shoulder compression, 0.44 vs 0.80). Positive and negative effects
are symmetric to within about 10%.

Chroma proxy (mean of max-min of cube-rooted channels, baseline 0.0939), relative change at -100/-50/+50/+100:
Vibrance -0.82/-0.28/+0.27/+0.70, Saturation -0.94/-0.42/+0.41/+0.83. Saturation is about 1.5x Vibrance at |50| on this image
(vibrance favours low-chroma pixels). Both strictly monotonic. One image only: order-of-magnitude calibration.

## Presence

In Develop's Light card after Blacks, Texture, Clarity, and Dehaze each run from
-100 to +100 with a default of 0. The controls use the Light slider gestures
and are also available in a mask layer's Presence group. A value of 0 adds no
history instance. For the formulas below, s is the clamped slider value converted to f32 and
divided by 100 in f32.

- **Texture** uses contrast equalizer (`atrous`) with six uniformly spaced
  knots. The L curve is 0.5 + 0.20 × s × [0, 0.65, 1, 0, 0, 0] in
  coarse-to-fine knot order. Sharpness and chroma anchors are 0.5, both noise
  threshold curves are zero, and Mix is 1. The native Lab L-channel blend keeps
  chroma from the input. The three finest curve anchors are neutral.
- **Clarity** uses local contrast (`bilat`) in local-Laplacian mode. Detail is
  0.75 × s, the midtone range is 0.35, and shadow and highlight controls are
  0.5.
- **Dehaze** uses haze removal (`hazeremoval`) with a strength of 0.80 × s,
  distance 0.50, adaptive radii enabled, and compatibility mode disabled.
