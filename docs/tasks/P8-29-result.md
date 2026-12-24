# P8-29 result: vibrance and saturation in RawTherapee and ART

**Done.** Research only; no production code changed, no behaviour changed. RawTherapee 5.13 and ART 1.26.12 were
downloaded, unpacked read-only, read line by line, rendered through their own command-line renderers on the same four
P8-16 scenes, measured with the same code and metrics, and added as rows to every table in
`docs/design/overlap/vibrance-saturation.md`. The recommendation is revised to cover all five shipped engines and the
two designs, and does not change: design B remains the recommendation, and neither RawTherapee nor ART is proposed for
adoption.

Worktree `C:\Dev\LUMINEXIS-vibrance`, branch `p816-vibrance`. Bulky output under `D:\Dev-temp\luminexis\P8-29\`
(downloads, unpacked builds, frames, logs, sheets). Only docs and bench scripts are committed. No git push, no merge,
no history rewrite. Nothing written to `C:\Dev\LUMINEXIS` or `C:\Dev\ChromaScope`. No GUI window opened: every render
is `rawtherapee-cli.exe` or `ART-cli.exe` with `CREATE_NO_WINDOW`, settings and caches redirected out of the owner's
profile. The shared `luminexis/runtime/dtbridge.dll` was not rebuilt or restaged. No dependency was added and no
Windows-only code was written, so there is no macOS seam to note.

**Report:** `docs/design/overlap/vibrance-saturation.md` (revised). **Summary brief:** `docs/design/overlap/SUMMARY.md`.

## The finding

All five shipped engines fail, each differently, and the two new ones add failure modes not seen before.

| Engine | What its vibrance actually is | Lean (portrait) | Skin ΔE | Clip added |
|---|---|---:|---:|---:|
| darktable `colorbalancergb` | a chroma-dependent boost in FilmLight Yrg, exponent 0.6 | 1.18 | 3.31 | 3.37 % |
| GreyCard | `1 + vibrance * room * protect`, `ROOM_CHROMA = 0.3` | 1.23 | 2.54 | 3.44 % |
| **RawTherapee 5.13** | a hue/lightness-tabulated Lab chroma boost **above a hard floor at C = 6** | **0.67** | 1.45 | 5.43 % |
| **ART 1.26.12** | `SGN(x)·|x|^(1 - v/1000)`: a **constant exponent**, never reads chroma | **1.27** | 2.38 | 2.99 % |
| darktable `vibrance` (deprecated) | a rich-colour emphasiser that darkens | 0.92 | 0.19 | 0.58 % |
| **design A** | OKLCh, calibrated chroma reference, ChromaScope skin gate | **1.49** | **0.94** | 0.29 % |
| **design B** | OKLCh, gamut-aware roll-off, OKLCh skin window | **1.48** | 1.09 | **0.00 %** |

Three new, measured facts:

1. **RawTherapee's vibrance has a hole where the palest colours live.** `if (Chprov > 6.f)` (`ipvibrance.cc:226`) gates
   the entire chroma law, so every pixel below Lab chroma 6 passes through untouched - the first chroma bin sits at
   exactly gain 1.000. That is 34.1 % of the portrait, 56.0 % of the muted wood, 86.8 % of the lantern. Above the floor
   the profile is genuinely steep (1.711 → 1.495 on the portrait) and hue-modulated by a hand-built
   lightness × hue table, but a vibrance has to be continuous in chroma and this one is not. It is a *steep step*, not
   a lean.
2. **RawTherapee's Exposure-tab "Saturation" is not a saturation.** `s = intp(sat/100, 1 - (1-s)^4, s)`
   (`improcfun.cc:2739`) is an HSV S curve that boosts pale colours hardest, so its lean is 1.98 on the portrait and
   2.17 on the landscape - the *inverse* of a saturation. Its skin hue drift is 3.58°, the largest of any candidate.
   The RawTherapee pair is therefore separated by ΔE 4.90 (the widest gap in the report) for the wrong reason: both
   controls are wrong in different directions.
3. **ART's vibrance exponent is a constant per slider position** (`ipsaturation.cc:51`), and ART's two saturations -
   `Saturation/Vibrance` and `Colour Correction` in-saturation - are the same operator to **ΔE 0.0016** on the portrait
   (0.00 % of pixels above ΔE 1). ART has one saturation law exposed twice, and a vibrance that barely leans.

Revised gap table (mean ΔE2000 between a family's own vibrance and its own saturation at +60):

| Family | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| darktable color balance RGB | 0.36 | 0.42 | 0.23 | 0.47 |
| GreyCard | 0.74 | 0.51 | 0.38 | 0.80 |
| RawTherapee vibrance vs Exposure saturation | 4.90 | 6.67 | 4.85 | 3.43 |
| RawTherapee vibrance vs Lab chromaticity | 1.61 | 0.93 | 1.47 | 1.53 |
| ART saturation/vibrance | 1.69 | 2.38 | 1.13 | 0.91 |
| design A | 1.57 | 1.05 | 0.49 | 0.43 |
| design B | 1.57 | 1.23 | 0.80 | 0.60 |

Revised clipping table at +60 (newly clipped pixels as a share of the frame):

| Candidate | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| darktable cbrgb vibrance | 3.46 % | 2.15 % | 0.14 % | 5.41 % |
| GreyCard vibrance | 3.44 % | 3.02 % | 0.22 % | 3.52 % |
| RawTherapee vibrance | 5.43 % | 3.82 % | 0.29 % | 6.87 % |
| RawTherapee vibrance, pastels only | 3.58 % | 1.26 % | 0.11 % | 0.02 % |
| RawTherapee Exposure saturation | 6.31 % | 3.86 % | 0.12 % | 4.77 % |
| RawTherapee Lab chromaticity | 5.77 % | 4.33 % | 0.38 % | **8.07 %** |
| ART vibrance | 2.99 % | 2.70 % | 0.21 % | 5.13 % |
| ART saturation (both tools) | 5.78 % | 5.53 % | **0.41 %** | 8.18 % |
| design A vibrance | 0.29 % | 0.08 % | 0.00 % | 0.01 % |
| design B vibrance | **0.00 %** | **0.00 %** | **0.00 %** | **0.00 %** |

## What was done

### 1. Sources

Latest stable release of each, as release tarballs, into the paths the task named, read-only after download:

| Source | Release | Tarball SHA-256 | Local path |
|---|---|---|---|
| RawTherapee | 5.13 (2026-07-26) | `23bdff4b1817e1274c11a94b11d21cac59e9c1b1d209795d3194710ee73e77bf` | `spikes/rawtherapee-5.13/` |
| ART | 1.26.12 (2026-12-12) | `4febeac71573f9d33ac49affec652d6c1359ad71fd1b88992867566fa3b86ca0` | `spikes/art-1.26.12/` |

RawTherapee's published `.sha256` was checked against the download and matches. Both are recorded with URL, version
and hash in `docs/SOURCING.md` and both directories are in `.gitignore` (`spikes/rawtherapee-*/`, `spikes/art-*/`),
confirmed by `git check-ignore`. Both are GPL-3.0-or-later, recorded in `docs/THIRD_PARTY.md` with an explicit note that
nothing is copied from either.

### 2. Source reading, with file:line

**RawTherapee**, `rtengine/ipvibrance.cc` (660 lines) read in full, plus `rtengine/color.cc` (`SkinSat`,
`AllMunsellLch`, `gamutLchonly`, `scalered`, `transitred`), `rtengine/improcfun.cc` (`rgbProc`,
`chromiLuminanceCurve`), `rtengine/procparams.{h,cc}`, `rtengine/params/threshold.h`, `rtgui/tools/vibrance.cc`,
`rtgui/tools/tonecurve.cc`, `rtgui/tools/labcurve.cc`, `rtengine/simpleprocess.cc`, `rtengine/dcrop.cc`.

- **Vibrance** (`ipvibrance.cc:66-658`): Lab, after the tone curve (`simpleprocess.cc:1567`). Two sliders
  (pastel/saturated, ±100, linked by default), a two-handle pastel/saturated threshold (default `0;75`) with a
  transition weighting, an 11-segment piecewise-linear chroma law (`:482-529`), a 4-lightness × 6-hue response table
  (`sathue[5]`, `sathue2[4]`, `:239-475`), the skin factor (`:229-231, 528`), the hard `Chprov > 6` gate (`:226`),
  asymmetric limits `LIM(chmod, -0.93, 2.0)` pastel / `(-0.93, 1.8)` saturated (`:545-552`), the Munsell hue correction
  (`:612-623`), the H = f(H) skin curve (`:134-140, 560-597`), and a `Chprov *= 0.98` gamut loop (`:610-652`).
- **Exposure saturation** (`improcfun.cc:2729-2742`): HSV, `s` curve `1 - (1-s)^4` for positive, flat scale for
  negative, `hsv2rgbdcp` re-encode. Slider -100..100, default 0 (`rtgui/tools/tonecurve.cc:157`).
- **Lab chromaticity** (`improcfun.cc:4357-4358, 4660-4694`): flat `a`/`b` scale by `(chromaticity + 100)/100` with the
  `scalered`/`transitred` red-skin protection. Slider -100..100, default 0 (`rtgui/tools/labcurve.cc:45`).
- **CIECAM chroma** and the other per-tool chroma sliders (`improcfun.cc:1309-1343, 1461-1482`; `iplocallab.cc:17906`
  re-uses the Vibrance tool per spot) are documented in the report and excluded with reasons.

**ART**, `src/engine/ipsaturation.cc` (84 lines) read in full, plus `src/engine/ipcolorcorrection.cc`,
`src/engine/improcfun.cc` (the STAGE_3 step table), `src/engine/color.h` (`rgbLuminance`, `yuv2rgb`),
`src/engine/procparams.{h,cc}`, `src/gui/saturation.cc`, `src/gui/colorcorrection.cc`, `src/utils/ppversion.h`.

- **Saturation/Vibrance** (`ipsaturation.cc:43-81`): linear Rec.2020, luminance-preserving. `saturation = 1 + s/100`;
  `vibrance = 1 - v/1000` used as a **constant exponent** on each channel's deviation from luminance
  (`apply_vibrance`, `:30-39`). Floor clamp at `2^-16` only, no ceiling. Sliders -100..100, default 0, log-scaled
  (`src/gui/saturation.cc:46-54`). Stage `STAGE_3`, step `saturationVibrance`, **before** the tone curve
  (`improcfun.cc:769-793`) - the opposite placement to RawTherapee's.
- **Colour Correction saturation** (`ipcolorcorrection.cc:334, 581-585`): `u,v *= 1 + inSaturation/100` per region, in
  YUV by default measured; five modes; JzAzBz is the parameter default (`procparams.cc:2450`).

### 3. Renders

Both official portable Windows builds, unpacked under `D:\Dev-temp\luminexis\P8-29\`, never installed:
`RawTherapee_5.13_win64_x86_64_release.zip` → `rawtherapee-cli.exe`, and `ART_1.26.12_Win64_portable.7z` →
`ART-cli.exe`. Processing profiles are `.pp3` / `.arp`, written per candidate by `bench/p829_rt_art.py`.

**72 renders**: 8 identity (4 scenes × 2 engines) + 64 candidate renders (4 scenes × 8 candidates × 2 signs).
Every one is 1600 px long edge, 16-bit sRGB TIFF, offscreen, no window.

Candidate set (8 rows, of which 6 are new controls and 2 are diagnostic variants of RawTherapee's vibrance):
`rt-vibrance`, `rt-vibrance-noskin`, `rt-vibrance-pastel`, `rt-saturation`, `rt-labchroma`, `art-vibrance`,
`art-saturation`, `art-cc-saturation`.

Commands:

```
python bench/p829_rt_art.py identity      # 8 identity renders, all rc=0
python bench/p829_rt_art.py render        # 64 candidate renders, all rc=0
python bench/p829_measure.py              # 64 rows, 24 gaps, 32 profiles, 8 identity checks
python bench/p829_measure.py merge        # merged with P8-16: 144 rows, 56 gaps, 76 profiles
python bench/p829_facts.py                # chroma floor, candidate equivalences, identity noise floor
python bench/p829_speed.py                # 36 wall-time rows, median of 5
python bench/p829_sheets.py               # 24 review sheets
python bench/p829_tables.py               # every number in the report, from the JSON
python bench/p829_verify_sources.py       # 4 RAWs + 2 tarballs, all MATCH, exit 0
```

### 4. The identity check that bounds the new numbers

Both engines run their own pipeline even with the operator off, so every new number needed a floor. An untouched
16-bit TIFF through each engine:

| Scene | Engine | max abs | mean ΔE2000 | p95 ΔE2000 | added clipping |
|---|---|---:|---:|---:|---:|
| portrait | RawTherapee | 3.05e-4 | 0.0057 | 0.0171 | 0.0074 % |
| portrait | ART | 3.20e-4 | 0.0058 | 0.0171 | 0.0074 % |
| landscape | RawTherapee | 1.98e-4 | 0.0042 | 0.0136 | 0.0019 % |
| landscape | ART | 1.98e-4 | 0.0047 | 0.0136 | 0.0019 % |
| muted | RawTherapee | 1.83e-4 | 0.0076 | 0.0214 | 0.0000 % |
| muted | ART | 1.83e-4 | 0.0077 | 0.0214 | 0.0000 % |
| saturated | RawTherapee | 3.51e-4 | 0.0038 | 0.0078 | 0.0069 % |
| saturated | ART | 2.14e-4 | 0.0038 | 0.0080 | 0.0048 % |

Mean ΔE 0.006 against operator effects of 0.5-8.7; added clipping ≤ 0.007 % against operator clipping of 0.02-8.18 %.
Two to three orders of magnitude, so no operator number in this task is within reach of the pipeline noise.

Two further equivalences the source predicted and the measurement confirmed:

- ART `Saturation/Vibrance` saturation vs `Colour Correction` in-saturation: **ΔE 0.0016** portrait, 0.0058 landscape,
  0.0004 muted, 0.0086 lantern; 0.00 % of pixels above ΔE 1 on every scene. One operator, two places.
- RawTherapee vibrance with and without skin protection: ΔE 0.76 on the portrait with 26.1 % of pixels above ΔE 1,
  and 0.07-0.10 with 2.4-2.7 % on the other three. The protection acts where skin is and nowhere else, as designed.

## Verification evidence

| Check | Command | Result |
|---|---|---|
| Originals unchanged | `python bench/p829_verify_sources.py` | 4 RAWs MATCH, 2 tarballs MATCH, exit 0 |
| All renders succeeded | `bench/p829_rt_art.py` exit codes | 72/72 `rc=0`, 72/72 TIFFs written |
| Every render moved the picture | max abs difference vs baseline | identity 1.8e-4…3.5e-4; every operator 0.05…0.70 |
| New candidates are distinct | max abs between near-pairs | `rt-vibrance` vs `-noskin` 0.257; `art-saturation` vs `art-cc` 0.084 |
| Measurement JSON | `review/measurements.json` | 64 rows, 24 gaps, 8 identity rows |
| Merged tables | `review/merged.json` | 144 rows, 56 gaps; 76 profiles |
| Sheets | `review/sheets/` | 24 JPEGs, 0.16-0.045 MB each |
| Review copies | `C:\Dev\LUMINEXIS_data\review\vibrance-p816\p829-rawtherapee-art\` | 24 sheets + 3 JSON, 1.0 MB total |

No tolerance was loosened and no test was deleted or skipped. No Rust code was touched, so `cargo --offline` was not
needed; `CARGO_TARGET_DIR` was not used because nothing was built.

## Speed table

Neither Windows release build reports a per-module clock: RawTherapee's `BENCHFUN` expands to a `StopWatch` only under
`-DBENCHMARK` (`rtengine/StopWatch.h:27-32`) and ART inherits the same macro; both release zips are built without it.
So the P8-16 method (read the module's own clock from a debug trace) has no counterpart. Measured instead: whole-process
wall time of a 1600 px 16-bit TIFF round trip, median of 5, operator on against the same engine's identity run
(`bench/p829_speed.py`).

| Operator | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| RawTherapee identity (absolute) | 0.309 s | 0.290 s | 0.273 s | 0.297 s |
| RawTherapee Vibrance | +0.024 s | −0.007 s | +0.011 s | −0.017 s |
| RawTherapee Vibrance, no skin | +0.012 s | +0.008 s | +0.017 s | −0.009 s |
| RawTherapee Exposure saturation | −0.012 s | −0.007 s | −0.009 s | −0.002 s |
| RawTherapee Lab chromaticity | +0.016 s | +0.002 s | −0.002 s | −0.002 s |
| ART identity (absolute) | 0.280 s | 0.241 s | 0.255 s | 0.258 s |
| ART Vibrance | +0.016 s | +0.028 s | +0.023 s | +0.013 s |
| ART Saturation | +0.001 s | +0.009 s | +0.005 s | +0.006 s |
| ART Colour Correction saturation | +0.050 s | +0.050 s | +0.023 s | +0.029 s |

The deltas are 0-50 ms on a 0.24-0.33 s process and several are negative, which is the honest statement that process
start-up, the TIFF read/write and the output ICC transform dominate by an order of magnitude. **These numbers cannot
rank the operators and are not used to.** The one signal above the noise is ART's Colour Correction at +50 ms on two
scenes, which is the mask generator and per-region setup, not the saturation multiply.

## Recommendation (revised, no change in direction)

Design B remains the recommendation. The revised report now argues it against five shipped engines rather than three,
and adds an explicit "not recommended: any RawTherapee or ART operator" section with the measurements behind it. The
one thing worth taking from the new sources is RawTherapee's `Protect skin-tones` table as *evidence* that a Lab
hue-plus-chroma rule can hold skin to ΔE 1.45 - design A already beats it at 0.94 with a single gate, so the
measurement argues the designs are at or beyond the shipped state of the art rather than that anything should be lifted.

## Remaining items

None blocking. Everything the task asked for is done. Two things a follow-up could add, neither needed for the decision:

1. **RawTherapee's vibrance response table is only characterised at one setting.** The report documents its shape at
   +60 with `PSThreshold = 0;75` (the default). The four-lightness × six-hue table has a peak of 1.6 in green and
   blue-purple and a floor of 0.2 in the palest knot, so a sweep at +20/+40/+80 would show whether the *shape* changes
   with amount or only its scale. Blocker: none, ~30 minutes of renders. It does not change the verdict, because the
   `Chprov > 6` floor and the hue/lightness dependence are amount-independent.
2. **RawTherapee's H = f(H) skin curve is not measured.** It is off by default (identity curve) and off in every
   measurement here, so its effect on skin hue is unquantified. Blocker: none, but it would need a non-identity
   `SkinTonesCurve` serialised into the `.pp3`, and the curve's purpose (hold skin hue against the boost) is already
   served better by the designs.

## Housekeeping

- `spikes/rawtherapee-5.13/` 118 MB, `spikes/art-1.26.12/` 89 MB - both gitignored, both read-only after extraction.
- `D:\Dev-temp\luminexis\P8-29\` is 1.37 GB total: the two source tarballs (37 MB, kept so the hashes can be
  re-verified), the two unpacked portable builds (612 MB), 72 frames plus 24 sheets (726 MB), 72 profiles, logs and
  the measurement JSON. The scratch folders from the identity experiments (`iso/`, `dump/`, 176 MB) and the two release
  archives (231 MB, already unpacked into `rt/` and `art/`) were deleted. Nothing under `C:\Dev\LUMINEXIS-vibrance` grew
  by more than the committed docs and scripts.
- No cargo target dir was created for this task; nothing was compiled. `CARGO_TARGET_DIR` under
  `D:\Dev-temp\luminexis\P8-29\target` is absent, i.e. 0 GB of stale build output.
- `%LOCALAPPDATA%\RawTherapee` and `%LOCALAPPDATA%\ART`, created by the first two test renders before the redirect was in
  place, were deleted; every later run wrote to `D:\Dev-temp\luminexis\P8-29\cfg\*` and `cache\*` instead.
- No junction was created. No system-wide install.

## Proposed STATUS row

| Vibrance and saturation | Research complete (P8-16, P8-29) | Five shipped engines measured on four scenes: darktable, GreyCard, RawTherapee 5.13, ART 1.26.12, plus two native OKLCh designs. Recommendation: design B (gamut-aware OKLCh vibrance + flat perceptual saturation). Owner decision pending. |

## Proposed README text

**Vibrance and Saturation.** Five existing implementations were measured before choosing our own: darktable's colour
balance RGB, GreyCard's, RawTherapee's Vibrance tool, and ART's Saturation/Vibrance, each at +60 and −60 on a family
portrait, a landscape, weathered wood and a red paper lantern. None of them separates the two controls correctly. In
darktable the two sliders land within ΔE 0.4 of each other, so a photographer cannot tell them apart. GreyCard's
vibrance is only slightly steeper and its saturation clips. RawTherapee's vibrance ignores every colour below a fixed
chroma, which is a third of a typical portrait, while its Exposure-tab "saturation" boosts pale colours hardest and
shifts skin hue by more than three degrees. ART's vibrance is a fixed power curve that never looks at how saturated the
pixel already is. LUMINEXIS uses its own pair instead: a vibrance that gives pale colours a large boost and rich
colours almost none, recognised in a perceptual colour space and rolled off against the gamut so it adds no clipped
pixels, and a saturation that scales every colour by the same proportion. Both protect skin tones, and the two controls
are measurably distinct where the scene has colour to work with.
