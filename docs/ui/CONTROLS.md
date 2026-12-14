# Semantic controls: Basic, White Balance and Rendering (mapping version 2)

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
- Mapping version 2 records the change to Basic Contrast and supports switching characters within the same version.

## Controls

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
