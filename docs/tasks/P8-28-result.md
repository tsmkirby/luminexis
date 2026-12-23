# P8-28 result: what GreyCard exposes where it uses darktable modules

**Task:** research and documentation only, no production code. **Branch:** `p828-greycard-surface`.
**Deliverable:** [`docs/design/overlap/control-surface.md`](../../design/overlap/control-surface.md), plus 14 offscreen
panel shots in `C:\Dev\LUMINEXIS_data\review\control-surface-p828\`.

## Done

- Surveyed GreyCard's source for **every place it uses, ports or reimplements a darktable module or algorithm**, and
  recorded it against darktable's own control list and ours. 19 module sections, each with a darktable / GreyCard /
  LUMINEXIS table and a per-module recommendation.
- The ported-or-reimplemented darktable code, from the port headers in GreyCard's crates:

  | GreyCard file | Ported from | Exposed controls |
  |---|---|---|
  | `greycard-core/src/develop/denoise.rs` (`:4-7`) | `denoiseprofile.c` + `common/eaw.c` | 1 Strength (profiled) |
  | `greycard-core/src/develop/nlm.rs` (`:3-11`) | `common/nlmeans_core.c` | — (inside the learned/profiled tiers) |
  | `greycard-core/src/develop/highlights.rs` (`:3-7`) | `hlreconstruct/opposed.c` | **none** |
  | `greycard-core/src/develop/segments.rs` (`:4-8`) | `hlreconstruct/segbased.c`, `segmentation.c` | **none** |
  | `greycard-core/src/develop/hotpixels.rs` (`:6-9`) | `hotpixels.c` | Off / Normal / Aggressive |
  | `greycard-core/src/develop/dehaze.rs` (`:14-29`) | `hazeremoval.c` (departs) | 1 Dehaze amount |
  | `greycard-core/src/develop/mimizan.rs` (`:38-41`) | darktable's Mimizan port (PR 23454) | method menu |
  | `greycard-core/src/develop/ca_xtrans.rs` (`:9-16`) | notes darktable's `cacorrect`/`cacorrectrgb` | CA mode row |
  | `greycard-render/src/agx.rs` (`:13-40`) | `agx.c` (+ OpenColorIO grading-tone, BSD-3) | **none** (fixed at Blender Punchy) |
  | `greycard-gpu/src/local_contrast.rs`, `dehaze.rs`, `denoise.rs` | GreyCard's own GPU twins | see Detail/Dehaze/Noise |

  And the RawTherapee/RCD lineage it uses *instead of* darktable for demosaic, capture sharpen and defringe
  (`greycard-core/src/develop/amaze.rs`, `rcd.rs`, `xtrans.rs`, `vng4.rs`, `dual.rs`, `ca.rs`, `sharpen.rs`,
  `defringe.rs`), recorded per module because those are the modules where GreyCard's surface and darktable's differ most.
- Extracted, from source and with line numbers: **427 darktable params-struct fields** over 38 modules, **104 presets**,
  **32 notebook pages**, every `dt_bauhaus_*_from_params` widget; and **447 GreyCard Slint widgets** over 81 components,
  of which **90 value-bearing controls** make up its whole Develop tab.
- Rendered GreyCard's Develop panels offscreen (Slint software renderer, **no window**) as 14 PNGs, including the two
  states of the Noise section and the hue circles and parametric curve reproduced from GreyCard's own raster code.
- Wrote the ranked recommendation list (14 decisions) and the four owner decisions the survey asks for.

## The finding

GreyCard ports darktable's algorithms and then reveals **less** than we do: 90 value-bearing controls in its whole Develop
tab against our 75 in five cards plus 12 on the Live wheel, **0 of darktable's 90 tone-mapper parameters** against our 14,
no colour calibration, no lens fine-tune, no denoise parameters beyond one Strength, and no highlight-reconstruction
control at all. It buys that by **rewriting** the operators (its own region-placed tone shifts, its own three-band local
contrast, its own mixer and vignette and grain) rather than by hiding parameters of the ported ones.

That is the useful answer to the owner's question: exposing a darktable operator's full control set is not the only
alternative to exposing one slider. GreyCard's middle path is *a different algorithm with a photographic surface*, and
where we have already chosen darktable's exact operator for parity we should take GreyCard's **surface decisions** (Auto as
a header action, a mode row per fault with a hover reason, Auto switches whose measured value shows in the field, a fold
instead of a notebook page, direction shown in the track) without taking its algorithm rewrites.

## Verification evidence

```powershell
# darktable 5.6.2, from C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\src\iop
C:/msys64/ucrt64/bin/python.exe extract_dt_controls.py   # 42 modules; 427 fields over the 38 surveyed; 104 presets
C:/msys64/ucrt64/bin/python.exe extract_dt_gui.py        # 38 modules; every widget with its line
C:/msys64/ucrt64/bin/python.exe extract_dt_pages.py      # 32 notebook pages and their fields

# GreyCard 0.14.1, from C:\Dev\LUMINEXIS\spikes\s5_greycard\src\crates
C:/msys64/ucrt64/bin/python.exe extract_controls.py      # 81 components, 447 widgets
C:/msys64/ucrt64/bin/python.exe counts.py                # per-module / per-section totals
C:/msys64/ucrt64/bin/python.exe fair_counts.py           # 90 value controls + 20 actions in the Develop tab

# the panel shots: a harness linking only greycard-slint, on Slint's software renderer, no window
cd D:\Dev-temp\luminexis\P8-28\snap
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-28\target'; $env:CARGO_BUILD_JOBS='3'
cargo build --offline --release
D:\Dev-temp\luminexis\P8-28\target\release\gc-snap.exe D:\Dev-temp\luminexis\P8-28\shots
```

| Check | Result |
|---|---|
| darktable control inventory | 42 params structs read; **427 fields** over the 38 modules in the survey; 104 presets; 32 pages |
| GreyCard control inventory | **81 components, 447 widgets**; Develop tab **110 widgets, 90 of them value-bearing**, over 18 sections |
| GreyCard port headers read | 10 darktable-lineage files + 9 RawTherapee/RCD-lineage files, cited by `file:line` in the report |
| Panel shots | **14/14** rendered offscreen, 340 px wide, 0.34 MB total, **no window created** |
| Line citations spot-checked | 40 `file:line` references re-read at the cited line and corrected where off by a few lines |
| Source trees modified | **none**: darktable and GreyCard are read-only from this project |
| Application code changed | **none** (no `lx-*` crate, no `.slint` in the repo, no test) |
| Tests, tolerances, skips | **none** touched; no test was run or needed |
| Originals | **no photo was read**, so no hash gate applies; the only source files read are text |
| Bridge | **not touched**; `luminexis/runtime/dtbridge.dll` not rebuilt or restaged |
| Disk | all generated output under `D:\Dev-temp\luminexis\P8-28\`; `target/` is 1.1 GB; 0.34 MB of shots in the review folder |

## Speed table

No render or edit was timed, so there is no speed claim to make. The one timing recorded is the harness's cost:

| Operation | Time |
|---|---:|
| Draw and write all 14 panel PNGs (release, software renderer, 340 px wide) | 0.09 s |

## Remaining items, each with a concrete blocker

1. **No rendered comparison of the surfaces.** Whether GreyCard's Midtones at +1 EV looks like our Highlights at +40 was
   not measured. *Blocker:* the operators are different maths (GreyCard's region-placed shift against `toneequal`'s nine
   bands), so a match is not expected and the comparison would need a decision about what "equivalent" means first.
2. **GreyCard's runtime behaviour.** Nothing here was run against a photo. *Blocker:* the only GreyCard behavioural
   evidence remains P5-28's two renders; a full behavioural survey would need its CLI's `develop` path extended to the
   sections it does not expose there (crop, retouch, mask, grading).
3. **The Lens, Noise and Monochrome surfaces are recommendations, not code.** *Blocker:* they are product decisions
   (report §5); the lens panel also needs `lx-lensfun`'s panel-side data plumbed into `lx-semantic`, which is a separate
   task.
4. **darktable's stock-history defaults** were not re-derived for every module; the tables use the params-struct defaults.
   *Blocker:* needs a stock render per module to read back the auto-applied values, which `docs/PARITY.md` already
   records where it matters.

## Proposed STATUS row

| Item | Status |
|---|---|
| Control surface vs GreyCard (P8-28) | Research complete. Per-module comparison of darktable 5.6.2 (427 params fields), GreyCard 0.14.1 (90 value-bearing Develop controls) and ours (75 + 12 on the Live wheel), with 14 offscreen panel shots. GreyCard exposes less than we do and rewrites the operators to fit; the report names 12 surfaces to adopt (Noise as three modes and one Strength, Auto as a header action, Midtones, a per-fault lens mode row, defringe Radius/Threshold, demosaic method and hot pixels, Structure, sharpening Auto, grading wheel gestures) and 7 to leave unexposed. See `docs/design/overlap/control-surface.md`. |

## Proposed README text

**How many controls, compared.** LUMINEXIS's Develop panel gives you 75 controls across five cards, plus the Live wheel's
twelve. That is deliberately close to a smaller editor's count — GreyCard's whole Develop tab carries 90 — and far from
darktable's 427 parameters. The difference is what the controls are attached to: our sliders drive exact ports of
darktable's operators, so the picture matches darktable's to the eye, while the names and groupings follow the panel a
Lightroom user already knows. Where darktable exposes an operator's internals we keep them out of the way behind an
Advanced fold rather than on the surface; where an editor that ports the same code found a better surface — one Strength
slider for denoise instead of thirteen, an Auto that sets the five tone sliders from the picture, a lens row that says why
a correction is unavailable — that is the shape we take. `docs/design/overlap/control-surface.md` compares all three,
module by module.
