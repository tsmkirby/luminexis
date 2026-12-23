# Vibrance and saturation: darktable, GreyCard, RawTherapee, ART, and two OKLCh designs

The owner's report is that Vibrance and Saturation behave nearly the same and that neither gives the Lightroom
behaviour wanted. This report measures that claim on four corpus photographs, evaluates every candidate found in
darktable, GreyCard, RawTherapee and ART plus ChromaScope, adds two OKLCh designs, and proposes three options. It
changes no prior owner decision and authorises no implementation.

The first edition (P8-16) covered darktable, GreyCard and the designs. This edition adds RawTherapee 5.13 and ART
1.26.12 (owner, 2026-12-22: "we need to examine what RawTherapee and ART use for Saturation and Vibrance first"),
rendered through their own command-line renderers on the same four scenes and measured with the same code. Their rows
appear in every table. The headline finding does not change, and the two new engines add a third shape of failure
worth recording: RawTherapee's vibrance is the steepest of any shipped control, but it is steep in the *wrong
variable*, and ART's vibrance is the weakest of any shipped control, because its exponent is a constant that has
almost nothing to do with the colour's chroma.

## The measurement that decides it

A vibrance and a saturation differ in exactly one way that matters: **how the chroma gain varies with the colour's
existing chroma.** Vibrance must give a pale colour a large proportional boost and an already-rich colour almost none;
saturation must give every colour the same proportional boost. So the decisive number is the **gain profile**: median
OKLCh chroma gain at +60, binned by the pixel's baseline chroma, and the "lean" - the palest bin's gain divided by the
richest bin's.

A control that is really a saturation has a flat profile (lean near 1.0). A control that is really a vibrance has a
steep one (lean 1.4 or more). All numbers below are from `bench/p816_profile.py` and `bench/p829_measure.py`; the raw
data is in `D:\Dev-temp\luminexis\P8-16\review\chroma-profile.json` and
`D:\Dev-temp\luminexis\P8-29\review\chroma-profile.json`, merged into one file by `bench/p829_measure.py merge`.

### The owner's complaint, quantified

On the portrait, darktable's two sliders at +60:

| | palest bin | | | | richest bin | lean |
|---|---:|---:|---:|---:|---:|---:|---:|
| color balance RGB **vibrance** +0.6 | 1.539 | 1.525 | 1.478 | 1.445 | 1.358 | 1.304 | **1.18** |
| color balance RGB **saturation** +0.6 | 1.479 | 1.478 | 1.434 | 1.413 | 1.358 | 1.274 | **1.16** |

The two profiles are the same curve to within a few hundredths. The mean ΔE2000 **between the two sliders' own
outputs** on the portrait is **0.36**, with only 1.5 % of pixels above ΔE 2. That is the owner's report, in numbers: the
controls are not distinguishable.

The cause is visible in the source. darktable's vibrance term is

```c
const float vibrance = d->vibrance * (1.0f - powf(Ych[1], fabsf(d->vibrance)));
const float chroma_factor = MAX(1.f + chroma_boost + vibrance, 0.f);
```

`spikes/s4_dt_build/src/src/iop/colorbalancergb.c:712-714`. With vibrance at 0.6 the exponent is 0.6, and `Ych[1]` is a
FilmLight Yrg chroma whose useful range in a real picture is roughly 0 to 0.5. So `powf(c, 0.6)` runs from 0 to about
0.66: the weight `1 - powf(c, 0.6)` falls only from 1.0 to 0.34 across the whole range. The control does lean toward
pale colours, but so weakly that a photographer cannot see it, and it has no skin term at all. The saturation slider
(`colorbalancergb.c:869-878`) then multiplies chroma by `a` inside a soft clip - the same shape of curve - which is why
the two land on top of each other.

darktable's own tooltip admits the vibrance is meant to be a low-chroma boost ("increase colorfulness mostly on
low-chroma colors", `colorbalancergb.c:1794`), but the exponent is not calibrated against the chroma the module
actually sees. That is the defect.

### Every candidate, ranked by lean

Portrait, +60, off-skin pixels only (a skin rule is a hue rule; mixing it into a chroma bin lets the bin's hue mix
decide the number). Off-skin is the honest view of the chroma law:

| Candidate | gain profile, pale → rich | lean | skin ΔE | hue drift | clip added |
|---|---|---:|---:|---:|---:|
| darktable vibrance (deprecated, Lab) | 1.012 1.023 1.044 1.060 1.076 1.102 | **0.92** | 0.19 | 0.01° | 0.58 % |
| darktable color balance RGB vibrance | 1.539 1.525 1.478 1.445 1.358 1.304 | 1.18 | 3.31 | 1.20° | 3.37 % |
| darktable color balance RGB saturation | 1.479 1.478 1.434 1.413 1.358 1.274 | 1.16 | 3.33 | 0.93° | 3.60 % |
| darktable colour equalizer, saturation | 1.480 1.478 1.435 1.414 1.353 1.309 | 1.13 | 3.33 | 0.93° | 3.69 % |
| darktable velvia | 1.703 1.651 1.488 1.368 1.169 1.062 | 1.60 | 3.88 | 1.45° | 1.38 % |
| GreyCard vibrance | 1.571 1.546 1.497 1.460 1.384 1.274 | 1.23 | 2.54 | 0.09° | 3.44 % |
| GreyCard saturation | 1.600 1.600 1.600 1.600 1.558 1.312 | 1.22 | 4.22 | 0.13° | 4.60 % |
| RawTherapee vibrance | 1.000 1.711 1.771 1.731 1.596 1.495 | **0.67** | 1.45 | 0.08° | 5.43 % |
| RawTherapee vibrance, protect skin tones off | 1.000 1.713 1.771 1.731 1.596 1.495 | 0.67 | 4.30 | 0.25° | 5.51 % |
| RawTherapee vibrance, pastels only (unlinked) | 1.000 1.707 1.769 1.713 1.333 1.075 | 0.93 | 1.45 | 0.08° | 3.58 % |
| RawTherapee Exposure-tab saturation | 2.383 2.257 1.916 1.696 1.372 1.203 | 1.98 | 6.85 | 3.58° | 6.31 % |
| RawTherapee Lab chromaticity | 1.605 1.610 1.631 1.618 1.538 1.450 | 1.11 | 4.10 | 0.24° | 5.77 % |
| ART vibrance | 1.372 1.274 1.148 1.125 1.092 1.077 | 1.27 | 2.38 | 0.40° | 2.99 % |
| ART saturation | 1.581 1.570 1.529 1.492 1.408 1.329 | 1.19 | 4.06 | 1.65° | 5.78 % |
| ART colour-correction saturation | 1.581 1.570 1.529 1.492 1.408 1.329 | 1.19 | 4.06 | 1.65° | 5.78 % |
| **design A, ChromaScope skin gate** | 1.542 1.490 1.394 1.321 1.192 1.032 | **1.49** | **0.94** | 0.03° | 0.29 % |
| **design B, gamut-aware roll-off** | 1.506 1.464 1.370 1.294 1.163 1.021 | **1.48** | **1.09** | 0.04° | **0.00 %** |

Six things stand out.

- **GreyCard's vibrance is not much better than darktable's.** Its lean is 1.23, and its profile is essentially flat
  across the first four bins (1.571, 1.546, 1.497, 1.460) before falling. `greycard-edit/src/color.rs:65` measures
  room as `1 - chroma / 0.3`, and `ROOM_CHROMA = 0.3` is documented as "Oklab chroma of the sRGB primaries ... 0.3
  stands in for about as saturated as the gamut gets" (`color.rs:8-11`). Real photographs, after a tone curve, never
  reach chroma 0.3: the portrait's 99th percentile is 0.112 and its maximum 0.141. So `room` never falls below about
  0.53 and the control cannot express its own intent. The same mis-calibration as darktable's, arrived at differently.
- **GreyCard's saturation is a pure flat scale** (1.600 in every bin, exactly `1 + 0.6`), which is correct for a
  saturation - and it therefore makes the GreyCard pair *more* distinct than the darktable pair. But it clips: it adds
  4.60 % of newly clipped pixels on the portrait, and on the lantern it *flattens* an already-clipped highlight
  (3.52 % clipped before, 0.49 % after) so the fold detail is gone. Flat scaling of a saturated colour pushes channels
  out of gamut.
- **darktable's deprecated `vibrance` module is inverted.** Its lean is 0.92 - it boosts *rich* colours more than pale
  ones - because `ss = 1 + amount * sw` with `sw` rising in chroma (`vibrance.c:118-120`). It is not a vibrance at all;
  it is a saturated-colour emphasiser that also darkens them (`ls = 1 - amount * sw * 0.25`). That is what its own
  description says ("saturate and reduce the lightness of the most saturated pixels", `vibrance.c:93-95`), and it is
  why it must not be used as a vibrance.
- **RawTherapee's vibrance has the strongest chroma law above its floor of any shipped control, but its measured lean is
  *below* 1.0 - 0.67 on the portrait, 0.54 on the lantern - because it does nothing at all to the palest colour.** The
  first bin sits at exactly 1.000, and the source says why: `if (Chprov > 6.f)` (`ipvibrance.cc:226`) gates the whole
  chroma law, and `Chprov` is Lab chroma in the 0-180 scale, so everything below C = 6 is passed through untouched.
  That is 34.1 % of the portrait and 56.0 % of the muted wood. Above the floor it is genuinely steep and hue-modulated
  (1.711 → 1.495 on the portrait, 1.781 → 1.618 on the muted wood), steeper than darktable's 1.539 → 1.304 - but it
  cannot give a near-neutral colour the boost a vibrance exists for, and it never moves a grey at all. It is a *steep
  step*, not a lean: a vibrance has to be a continuous function of chroma, and this one has a hole where the palest
  colours live. Darktable's velvia (lean 1.60) remains the steepest *continuous* shipped profile.
- **RawTherapee's Exposure-tab saturation is not a saturation.** Its lean is 1.98 on the portrait and 2.17 on the
  landscape: it boosts pale colours *more* than rich ones, because it is an HSV S curve
  (`s = intp(sat/100, 1 - (1-s)^4, s)`, `improcfun.cc:2739`) whose `(1-s)^4` term vanishes as s rises. Its skin hue
  drift of 3.58° is the largest of any candidate here, and it adds 6.31 % of clipping on the portrait. So the
  RawTherapee pair is separated by a wide margin (ΔE 4.90 on the portrait, the widest gap in this report) for the wrong
  reason: the "saturation" is a strong low-saturation booster and the "vibrance" is a high-saturation booster.
- **ART's vibrance is the weakest shipped control** - lean 1.27 on the portrait, 1.07 on the muted wood - and the cause
  is one line: `const float vibrance = 1.f - params->saturation.vibrance / 1000.f` (`ipsaturation.cc:51`). The exponent
  is a *constant* per slider position (0.94 at +60), not a function of the pixel's chroma. The only thing that makes it
  lean at all is `apply_vibrance`'s `powf(|x|, vib)` on the per-channel deviation from luminance
  (`ipsaturation.cc:30-39`), and a power slightly below 1 on a small deviation is close to a flat scale. Its saturation
  is a plain luminance-preserving scale (`ipsaturation.cc:77-79`), and measured against its own vibrance the pair is
  ΔE 1.69 apart on the portrait but only 0.91 on the lantern.
- **ART's two saturations are the same operator.** `Saturation/Vibrance`'s saturation slider and `Colour Correction`'s
  in-saturation agree to **ΔE 0.0016** on the portrait (p95 0.0023, 0.00 % of pixels above ΔE 1), which confirms the
  source reading: `Colour Correction` scales YUV u,v (`ipcolorcorrection.cc:581-585`) and `Saturation/Vibrance` scales
  the luminance-relative RGB deviation (`ipsaturation.cc:77-79`), and for a single global amount in the working space
  the two are the same transform. It is one operator exposed twice, not two designs.

### Skin

The portrait is a family snapshot: three women and a baby, 30.2 % of pixels inside ChromaScope's skin gate at mean HSV
S 0.27 after the pipeline. At +60 the candidates do this to those pixels:

| Candidate | skin ΔE2000 | skin hue drift (median) | skin hue drift (p95) |
|---|---:|---:|---:|
| darktable color balance RGB vibrance | 3.31 | 1.20° | 2.37° |
| darktable color balance RGB saturation | 3.33 | 0.93° | 2.31° |
| darktable colour equalizer saturation | 3.33 | 0.93° | 2.30° |
| darktable velvia | 3.88 | 1.45° | 2.42° |
| GreyCard vibrance | 2.54 | 0.09° | 0.58° |
| GreyCard saturation | 4.22 | 0.13° | 0.96° |
| RawTherapee vibrance | 1.45 | 0.08° | 0.32° |
| RawTherapee vibrance, protect skin tones off | 4.30 | 0.25° | 0.66° |
| RawTherapee Exposure-tab saturation | 6.85 | 3.58° | 5.16° |
| RawTherapee Lab chromaticity | 4.10 | 0.24° | 0.64° |
| ART vibrance | 2.38 | 0.40° | 1.58° |
| ART saturation (both tools) | 4.06 | 1.65° | 3.59° |
| design A (ChromaScope gate) | **0.94** | **0.03°** | **0.22°** |
| design B (OKLCh hue window) | **1.09** | **0.04°** | **0.22°** |

GreyCard's `protect` term halves vibrance within ±45° of Oklab hue 55° (`color.rs:14-15, 68-70`), which is why its
skin ΔE is the lowest of the existing engines at 2.54. It is still 2.7× the designs', because the protection is only a
factor of two and only for vibrance; its saturation has no protection at all and moves skin by ΔE 4.22. Both designs
cut the skin move by a factor of three or more, and neither touches the hue materially: 0.03-0.04° median and 0.22° at
the 95th percentile, against darktable's 0.93-1.45° median and 2.3-2.4° at p95.

RawTherapee's `Protect skin-tones` is the second-best skin rule measured here and the most effective switch of any
engine: with it on, skin moves ΔE 1.45 and its hue 0.08°; with it off, ΔE 4.30 and 0.25°. It is `Color::SkinSat`
(`color.cc:3283-3357`), a two-dimensional lookup in **Lab** hue (in radians) and chroma with a lightness-dependent
table: `satreduc` is set to 0.3 on the skin line, 0.4 in a wider window and 0.6 in a wider one still, and the value
multiplies `chmod` (`ipvibrance.cc:229-231, 528`). Off the skin lines it is 1.0, i.e. no effect. Two caveats: it is a
*multiplicative* reduction of the boost rather than a floor on the result, so it does not stop the control from
acting on skin, only weakens it by 40-70 %; and it is a hard table, so the transition from 0.3 to 0.4 to 0.6 is
discontinuous in hue and lightness. Its hue drift is nevertheless the lowest of any shipped engine (0.08°) because,
like GreyCard and the designs, RawTherapee scales chroma rather than rebuilding a and b.

ART has no skin rule at all. `ipsaturation.cc` contains no hue test, so the whole frame including skin is scaled by
the same luminance-preserving amount; its 2.38 on vibrance is simply the small size of its boost, not protection, which
is why its saturation - the same operator with a bigger amount - moves skin by 4.06 and its hue by 1.65°.

### Gamut clipping

Newly clipped pixels (clipped in the candidate but not in the baseline), as a share of the frame, at +60:

| Candidate | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| color balance RGB vibrance | 3.46 % | 2.15 % | 0.14 % | 5.41 % |
| color balance RGB saturation | 3.71 % | 2.48 % | 0.18 % | 7.71 % |
| darktable velvia | 1.38 % | 0.57 % | 0.02 % | 0.03 % |
| colour equalizer saturation | 3.69 % | 2.49 % | 0.18 % | 7.64 % |
| GreyCard vibrance | 3.44 % | 3.02 % | 0.22 % | 3.52 % |
| GreyCard saturation | **4.60 %** | **3.76 %** | **0.27 %** | 0.49 % |
| RawTherapee vibrance | 5.43 % | 3.82 % | 0.29 % | 6.87 % |
| RawTherapee vibrance, pastels only | 3.58 % | 1.26 % | 0.11 % | 0.02 % |
| RawTherapee Exposure-tab saturation | 6.31 % | 3.86 % | 0.12 % | 4.77 % |
| RawTherapee Lab chromaticity | 5.77 % | 4.33 % | 0.38 % | **8.07 %** |
| ART vibrance | 2.99 % | 2.70 % | 0.21 % | 5.13 % |
| ART saturation (both tools) | 5.78 % | 5.53 % | **0.41 %** | 8.18 % |
| design A vibrance | 0.29 % | 0.08 % | 0.00 % | 0.01 % |
| design A saturation | 0.33 % | 0.12 % | 0.01 % | 0.02 % |
| design B vibrance | **0.00 %** | **0.00 %** | **0.00 %** | **0.00 %** |
| design B saturation | 0.17 % | 0.02 % | 0.00 % | **0.00 %** |

The lantern scene shows the failure plainly: GreyCard's saturation turns the pleated red paper into a flat clipped
blob, losing the fold detail (visible in `saturated-plus.jpg`, tile 07) - it moves more of the frame *out* of the
clipped set than into it, because it flattens an already-clipped highlight into a larger clipped area. Design B adds
0.00 % of newly clipped pixels on three of the four scenes and 0.17 % on the portrait, because it rolls chroma off
against the sRGB ceiling at the pixel's own lightness and hue instead of scaling past it. Darktable's colour equalizer
is the worst of the *darktable* engines on the lantern at 7.64 %, because with all eight nodes at one value it is a
plain flat scale with a gamut guard that acts on saturation relative to brightness rather than on channel values.

The two new engines clip more than any previous candidate. RawTherapee's vibrance adds 5.43 % on the portrait and
6.87 % on the lantern, and its Exposure-tab saturation 6.31 % on the portrait. Both do carry a gamut guard: the
vibrance loops `Chprov *= 0.98` until the pixel's linear sRGB is non-negative (`ipvibrance.cc:610-652`), and the
Exposure saturation works in HSV, where saturation cannot leave [0, 1]. Neither guard helps, for the same reason
GreyCard's does not: they bound the *chroma* the operator sets, not the *channels* the result lands on. RawTherapee's
vibrance guard only refuses negative channels, so a pixel whose red channel reaches 1.0 is left clipped; and HSV
saturation cannot clip by construction but the HSV round trip re-encodes the hue, which is why it has the largest hue
drift of any candidate. RawTherapee's pastel-only variant adds only 0.02 % on the lantern, because at 60 on the pastel
slider with the saturated slider at zero the high-chroma paper is untouched.

ART's clipping is also high (5.78 % portrait, 8.18 % lantern) and for the simplest reason: `max(l + saturation * rl,
noise)` (`ipsaturation.cc:77-79`) clamps only the floor. There is no ceiling at all.

### The gap between the two controls

The mean ΔE2000 between a candidate's own vibrance +60 and its own saturation +60 - the number that says whether a
photographer can tell the two sliders apart:

| Family | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| darktable color balance RGB | 0.36 | 0.42 | 0.23 | 0.47 |
| GreyCard | 0.74 | 0.51 | 0.38 | 0.80 |
| RawTherapee vibrance vs Exposure saturation | **4.90** | **6.67** | **4.85** | **3.43** |
| RawTherapee vibrance vs Lab chromaticity | 1.61 | 0.93 | 1.47 | 1.53 |
| ART saturation/vibrance | 1.69 | 2.38 | 1.13 | 0.91 |
| design A | **1.57** | **1.05** | 0.49 | 0.43 |
| design B | **1.57** | **1.23** | **0.80** | **0.60** |

darktable's pair is below ΔE 0.5 everywhere - the perceptual threshold at which a difference stops being a difference.
GreyCard's is above it on the two scenes with colour but still under 1.0. The designs are 2-4× further apart on the
portrait and the landscape. On the muted scene and the lantern the designs' gap is naturally small, because those
scenes have almost no low-chroma colour for a vibrance to work on: a vibrance and a saturation *must* agree where
everything is already rich or already grey. That is a property of the scene, not of the control - the gain profiles
above show the designs still have the steep, correct shape there.

RawTherapee's gap is by far the widest in the report - ΔE 4.90 on the portrait against the designs' 1.57 - and that is
not a recommendation. The two controls are far apart because they are far apart in *kind*: the vibrance is a chroma
boost above a hard floor of C = 6 that ignores everything paler, and the "saturation" is an HSV S curve that boosts
pale colour hardest and rotates hue by 3.58°. Two controls can be distinguishable and both still be wrong. ART's gap
sits at the designs' level on the portrait and the landscape (1.69, 2.38) and falls to 0.91 on the lantern, where its
vibrance has almost no headroom to act on.

The `Lab chromaticity` row is the fairer comparison for RawTherapee, because it is the same *shape* of operator as the
vibrance (a chroma scale in Lab) rather than a hue-rotating HSV curve. Against that, the pair is 1.61/0.93/1.47/1.53 -
again at the designs' level, and with a flat profile (lean 1.11) rather than a steep one, so it is the vibrance that is
doing the leaning, not the chroma control.

## What each candidate does

### darktable `colorbalancergb` vibrance

`spikes/s4_dt_build/src/src/iop/colorbalancergb.c:98` (parameter), `:712-714` (math). Works in FilmLight Yrg
chroma, multiplies by `1 + vibrance * (1 - Y^|vibrance|) + chroma_boost`, then gamut-checks at constant hue and Y before
the colour-balance stages. No skin term. Lean 1.18, gap from its own saturation 0.36. GPL-3.0-or-later.

### darktable `colorbalancergb` saturation

`:82` (parameter), `:869-878` (math). Two implementations, JzAzBz (2021) and darktable UCS (2022); the UCS path projects
chroma onto a saturation eigenvector in HCB and soft-clips it against a gamut LUT
(`:882-895`). The soft clip does contain a gamut guard, which is why it clips less than GreyCard's flat scale - but the
guard acts on saturation *relative to brightness*, not on the channel values, so it still adds 3.71 % on the portrait.
No skin term. Lean 1.16. GPL-3.0-or-later.

### darktable `vibrance` (deprecated)

`src/iop/vibrance.c:37-39` (parameter), `:117-125` (math). Works in Lab. `sw = sqrt(a² + b²) / 256`; `ss = 1 + amount *
sw` multiplies a and b, `ls = 1 - amount * sw * 0.25` multiplies L. So it boosts *saturated* pixels and darkens them:
lean 0.92. Module flags include `IOP_FLAGS_DEPRECATED` (`:73-75`) and its own message points users at the
colorbalancergb slider (`:57-59`). GPL-3.0-or-later. Not usable as a vibrance; keep only for history compatibility.

### darktable `velvia`

`src/iop/velvia.c:41-45` (parameters), `:167-196` (math). Scene-referred RGB, not perceptual: it computes a
saturation-like `psat` from max/min and mid-point in the *encoded* RGB values, weights by mid-tone bias, then applies
`chan + saturation * (chan - 0.5 * othersum)` and clamps to [0, 1]. Lean 1.60 - the steepest *continuous* profile of any
shipped engine, because `pweight` falls with `1.5 * psat`. But it is a *look*: it shifts skin hue by 1.45° (against
1.20° for `colorbalancergb` vibrance, and the 3.58° of RawTherapee's HSV saturation), it clips 1.38 % on the portrait,
and its own name and documentation frame it as film emulation, not a neutral control. It also has no negative direction
(strength 0-100). GPL-3.0-or-later.

### darktable colour equalizer, saturation

`src/iop/colorequal.c:114-124` (eight per-hue parameters), `:1113` (the `SAT_EFFECT = 2.0` gain), `:1799-1807` (the
periodic RBF hue LUT). A hue-selective saturation: eight nodes (red, orange, yellow, green, cyan, blue, lavender,
magenta) interpolated around the hue circle, applied in darktable UCS HSB with a gamut map. With all eight nodes at one
value it becomes a global saturation, which is how it is measured here. Lean 1.13, gap 0.24-0.47: essentially the same
as the colorbalancergb saturation, as expected - both scale chroma in a perceptual space. Its value is the *hue
selectivity*, not a distinct global behaviour. GPL-3.0-or-later.

### darktable colour zones

`src/iop/colorzones.c:58-82` (parameters: `channel` selects by lightness, chroma or hue; three curves; a `strength`
mix), `:515-517` (apply). An eight-band hue curve editor with separate lightness, chroma and hue curves. It *can* build
a vibrance - a chroma curve that acts only on the low-chroma part of the axis - but only by hand, band by band, and the
chroma axis is normalised to `C / (128 * sqrt(2))` in Lab (`:437`), which is not the perceptual range a photographer
sees. It is a professional curve tool, not a candidate for a two-slider Basic panel. GPL-3.0-or-later.

### GreyCard vibrance and saturation

`spikes/s5_greycard/src/crates/greycard-edit/src/color.rs:62-73` (the whole operator), mirrored bit-for-bit in
`crates/greycard-viewport/src/viewport.wgsl:2416-2427`. Saturation is `(1 + saturation)` on Oklab chroma, flat and
correct. Vibrance is `(1 + vibrance * room * protect)` where `room = 1 - chroma / 0.3` and `protect` halves the effect
within ±45° of Oklab hue 55°. It runs in the same Oklab pass as the colour mixer, after the tone curve, on the encoded
picture. GPL-3.0-or-later.

Its two weaknesses are measured above: `ROOM_CHROMA = 0.3` is three times the chroma a real photograph reaches, so the
lean is only 1.23; and the flat saturation has no gamut guard, so it clips 4.60 % on the portrait and flattens the
lantern. Its skin protection is the best of the *darktable-and-GreyCard* engines (skin ΔE 2.54), and its hue drift is
very low (0.09°) because it scales `a` and `b` by a common factor rather than rebuilding them.

### RawTherapee Vibrance

`spikes/rawtherapee-5.13/rtengine/ipvibrance.cc` (the whole operator), `rtengine/procparams.h:403-417` (parameters),
`rtgui/tools/vibrance.cc` (the panel), `rtengine/color.cc:3283-3357` (`SkinSat`).

**Colour space.** Lab, after the tone curve and the Lab curve tool (`simpleprocess.cc:1567` runs `ipf.vibrance` on the
Lab image; `dcrop.cc:1373` in the editor path). `Chprov` is Lab chroma in the 0-180 scale
(`sqrt(a² + b²) / 327.68`, `ipvibrance.cc:201`), and `HH` is Lab hue in radians (`xatan2f(b, a)`, `:199`). Nothing here
is perceptual-uniform: Lab chroma at fixed hue is roughly linear in saturation, so a scale is a scale, but the
lightness of the boost varies with hue because the response table is keyed on `LL` and `HH`.

**The curve maths.** Two sliders, *Pastel tones* and *Saturated tones*, each -100..+100 (`rtgui/tools/vibrance.cc:45-51`).
They are linked by default (`PastSatTog`, `procparams.cc:1529`), so the panel writes one value to both. A double threshold
(`PSThreshold`, default `0;75`) splits the chroma axis into a pastel region below `limitpastelsatur`, a saturated region
above it, and four interpolated knots on each side (`p00 = 0.07`, `p0..p2`, `s0..s2`, `ipvibrance.cc:101-131`). For a
pixel the code picks a linear segment `chmod = pa * saturation + pb` (`:482-529`) from a hue- and lightness-dependent
table of per-knot gains (`sathue[0..4]`, `sathue2[0..3]`, `:239-475`), multiplies it by the skin factor, then applies

```c
if (saturation <= limitpastelsatur) { chmod = LIM(chmod, -0.93f, 2.f);  Chprov *= 1.0f + chmod; }
else                                { chmod = LIM(chmod, -0.93f, 1.8f); Chprov *= 1.0f + chmod; }
Chprov = max(Chprov, 6.f);
```

(`ipvibrance.cc:545-554`). So the pastel side can reach ×3.0 and the saturated side ×2.8, and both can reach ×0.07. The
whole block is inside `if (Chprov > 6.f)` (`:226`), which is the hard floor measured above.

**The response table** is the distinctive part and it is not documented in the manual. For four lightness bands
(`LL < 20`, `< 50`, `< 80`, else) and five hue regions (`HH < -1.5`, `< -0.7`, `< 0`, `<= 1.4`, `<= 2.1`, else) it sets
a monotone decreasing gain per knot, from a peak of 1.6 (green at `LL < 20`, blue-purple at `LL < 20`, green at
`LL 50-80`, green-yellow at `LL >= 80`) down to 0.2 (`sathue[4]`, the palest knot at `LL >= 80`). The comment above it
states the intent: "I try to take into account: Munsell response (human vision) and Gamut..(less response for red)"
(`:240-241`). This is a hand-built approximation of Munsell chroma scaling, tuned by eye over years, and it is why the
profile is not monotone in the bin sense - the hue mix inside each chroma bin decides the gain.

**Skin protection.** `Protect skin-tones` (default *off* in `VibranceParams`, `procparams.cc:1527`, but on in the panel
checkbox, `rtgui/tools/vibrance.cc:60-61`) calls `Color::SkinSat(LL, HH, CC, satreduc)` (`ipvibrance.cc:229-231`), which
sets `satreduc` to 1.0, 0.6, 0.4 or 0.3 from a seven-band lightness × hue × chroma table (`color.cc:3283-3357`), and
`chmod *= satreduc` (`ipvibrance.cc:528`). For skin (`satreduc != 1`) the per-hue table is bypassed and all knots are set
to 1.0 (`:234-237`), so on protected skin the control is a plain chroma scale at 30 % of the nominal amount.

**Avoid colour shift.** `AvoidColorShift` (default on, `procparams.cc:1528`) applies the Munsell Lch correction inside the
gamut loop (`ipvibrance.cc:612-623`, `Color::AllMunsellLch`), which is what keeps the hue drift at 0.08° - the lowest of
any shipped engine.

**Gamut handling.** A `do/while` that reduces `Chprov *= 0.98` while any linear sRGB channel is negative, and (when
highlight reconstruction is off) while max > 1 and min <= 1 (`ipvibrance.cc:610-652`). There is no soft roll-off and no
ceiling at the pixel's own lightness, which is why it still adds 5.43 % of clipping on the portrait.

**The skin-tones curve.** A separate diagonal curve, `H = f(H)` over Lab hue from -0.05 to 1.60 rad
(`ipvibrance.cc:134-140`), blended 50/50 with the original hue (`xx = 0.5`, `:136, 565-567`) and only for `Chprov < 60`
with a 20-unit chroma transition (`:567-577`). It is a hue *remapping* for skin, not a chroma protection: its purpose is
to stop a saturated skin tone from drifting towards orange when the boost rises. It is off by default (the curve is
`DCT_Linear`), so it does not enter the measurements above.

**Controls exposed.** Vibrance: *Pastel tones* (-100..+100, default 0), *Saturated tones* (-100..+100, default 0, disabled
while linked), *Pastel/saturated tones threshold* (two handles, default 0 and 75, plus a transition weighting -100..+100),
*Protect skin-tones* (on), *Avoid color shift* (on), *Link pastel and saturated tones* (on), and the *Skin-tones* H = f(H)
curve. GPL-3.0-or-later.

### RawTherapee Exposure-tab Saturation

`rtengine/improcfun.cc:2729-2742` (the operator), `rtengine/procparams.h:102` (the parameter),
`rtgui/tools/tonecurve.cc:157` (the slider).

It runs in the RGB stage of the Exposure tool, before the Lab conversion, in HSV:

```c
Color::rgb2hsvtc(r, g, b, h, s, v);            // color.h:430-452, v in [0,1], s = del_Max / var_Max
if (sat > 0) s = max(0.f, intp(satby100, 1.f - SQR(SQR(1.f - min(s, 1.0f))), s));
else         s *= 1.f + satby100;
Color::hsv2rgbdcp(h * 6.f, s, v, r, g, b);
```

with `satby100 = sat / 100.f` and `intp(a, b, c) = a * (b - c) + c` (`rt_math.h:115-122`). Positive amounts therefore
blend S towards `1 - (1 - S)^4`, a curve that is 1.0 at S = 1 and rises steeply from 0, so a pale colour moves most and
a rich one least - the *inverse* of a vibrance, and the reason its lean is 1.98. Negative amounts are a plain scale.
Range -100..+100, default 0, step 1. The HSV round trip is the source of its 3.58° skin hue drift: HSV hue is not
perceptually uniform, and re-encoding through it moves the hue even when only S changes. GPL-3.0-or-later.

### RawTherapee Lab chromaticity

`rtengine/improcfun.cc:4357-4358` (`chromapro = (chromaticity + 100) / 100`), `:4660-4694` (the skinned scale),
`rtgui/tools/labcurve.cc:45` (the slider).

This is RawTherapee's Lab-tab saturation: `atmp *= factorsatc; btmp *= factorsatc` with `factorsatc = chromapro *
factnoise` (`:4672-4693`), i.e. a flat scale of a and b by `1 + amount/100`, from -100 (×0, greyscale) to +100 (×2). It
is a plain chroma scale, lean 1.11, and it carries a red/skin protection of its own: `Color::scalered`
(`color.cc:2659-2678`) and `Color::transitred` (`:2680-2695`) reduce the factor from 1.0 to `100/100.1 = 0.999` inside a
narrow red hue window (`HH` in 0.15-1.3 rad) and below a lightness-dependent `dred` (40-55 chroma), with a transition
band. That protection is why its skin ΔE is 4.10 rather than 6.85. It is worth including because it is the closest thing
RawTherapee has to a neutral saturation, and because it makes the vibrance-versus-chroma-control comparison fair (the
Exposure-tab saturation is an HSV curve, not a chroma scale). GPL-3.0-or-later.

### RawTherapee Lab/CIECAM chroma, and the other chroma controls

RawTherapee exposes chroma in several more places, none of which is a better vibrance candidate:

- **Luminance Curve tab:** *Chromaticity* (measured above), plus the `a`/`b`/`cc`/`ch`/`lh`/`hh`/`lc`/`cl` curves, which are
  hue-selective chroma editors (`improcfun.cc:4196-4700`). A professional curve tool, like darktable's colour zones.
- **CIECAM02 (`Color appearance` tab):** `C-Chroma`, `S-Chroma`, `M-Chroma` and a colorfulness curve
  (`improcfun.cc:1309-1343`, `:1461-1482`) in the CAM02-UCS space, which *is* perceptual. It is a full appearance model
  with its own adaptation and surround, applied per image; it is not a two-slider Basic-panel control and it re-renders
  the whole picture, so it is not comparable here.
- **Wavelet, Retinex, Soft Light, Dehaze, Local Contrast, Colour Toning, Selective Editing (`locallab`)**: each carries a
  saturation or chroma slider of its own. `locallab` re-uses the Vibrance tool verbatim per spot
  (`iplocallab.cc:17906`), which is the only one of these that is a vibrance at all.

### ART Saturation/Vibrance

`spikes/art-1.26.12/src/engine/ipsaturation.cc` (the whole operator, 84 lines), `src/engine/procparams.h:521-530`
(parameters), `src/gui/saturation.cc` (the panel).

The complete maths:

```c
const float saturation = 1.f + params->saturation.saturation / 100.f;
const float vibrance   = 1.f - params->saturation.vibrance / 1000.f;
float l = Color::rgbLuminance(r, g, b, ws);          // ws[1][*]: the working-space Y row
float rl = r - l, gl = g - l, bl = b - l;
if (vib) { rl = apply_vibrance(rl, vibrance); ... }   // SGN(x) * powf(|x|/65535, vib) * 65535
r = max(l + saturation * rl, noise); ...
```

(`ipsaturation.cc:50-80`). The working space is Rec.2020 **linear** (`procparams.cc:2309`, the same default as
RawTherapee), the stage is `STAGE_3`, step `saturationVibrance`, which sits **before** the tone curve in ART's pipeline
order (`improcfun.cc:769-793`) - the opposite of where RawTherapee puts its vibrance, and the reason the two engines'
numbers are not directly comparable scene-for-scene. `noise = 2^-16` is the floor clamp.

**The vibrance is an exponent on the channel deviation, not on chroma.** `apply_vibrance` raises `|x|/65535` to the power
`vib = 1 - v/1000` and restores the sign. At +60 that is 0.94; at +100 it is 0.9; at -100 it is 1.1. It is a *constant*
per slider position: the code never reads the pixel's chroma, saturation or hue to choose it. The only chroma-dependence
is the incidental one that `x^0.94 > x` for `x < 1` by more in absolute terms where `x` is small, which is a weak lean
(1.27 measured) and not a calibrated law. There is no skin term, no hue term, and no gamut term.

**The saturation is a luminance-preserving scale** of the same deviation (`ipsaturation.cc:77-79`), so it preserves
luminance exactly by construction and is identical in shape to `Colour Correction`'s YUV scale - measured at ΔE 0.0016
between them, which is the noise floor.

**Controls exposed.** *Saturation* (-100..+100, default 0, step 1, log-scaled around 0 for finer control near neutral,
`src/gui/saturation.cc:46-54`), *Vibrance* (-100..+100, default 0, step 1, log-scaled). Both in the `Saturation/Vibrance`
tool (`data/languages/default:1410-1413`), disabled by default. GPL-3.0-or-later.

### ART Colour Correction saturation

`src/engine/ipcolorcorrection.cc:334` (`rs = 1 + inSaturation / 100`), `:581-585` (`u *= rs; v *= rs`),
`:547-551` (`outsaturation`), `src/engine/procparams.h:1295-1332` (the region), `src/gui/colorcorrection.cc:658-669`
(the sliders).

A masked, per-region colour-grading tool with five modes (YUV, RGB, HSL, JzAzBz, LUT). Its *Input* and *Output*
saturation sliders (-100..+100, default 0, `data/languages/default:1471-1472`) scale YUV u,v inside the region, before
and after the slope/offset/power stage. With one region, YUV mode and no other change, it reduces to the same global
scale as `Saturation/Vibrance`'s saturation slider - measured above at ΔE 0.0016 - but it carries a spatial mask, which
is a different feature, not a different control. The default mode is JzAzBz (`procparams.cc:2450`), so a sidecar that
does not name the mode gets a perceptual space, not YUV.

It is included for completeness: it is the other place ART exposes a saturation, and its equality with the simpler
slider is worth recording, because it means ART has *one* saturation law in two places rather than two designs.
GPL-3.0-or-later.

### ChromaScope

`C:\Dev\ChromaScope` has **no vibrance or saturation operator**. It is an analysis and advice tool: it measures
(`chromascope/analysis/skin.py`, `chromascope/looks/measure.py`), matches (`chromascope/match/transform.py`, a
colour-only 17³ LUT), and advises in words (`chromascope/looks/advice.py:139-229`, which recommends per-hue saturation
changes as text for the user to make in another program). The hue/saturation language is ChromaScope's **wheel** hue
(`chromascope/color/wheel.py:1-20`), a perceptual remapping of the RGB colour wheel, not a processing operator.

What ChromaScope *does* contribute is the skin rule. Its skin-candidate gate
(`chromascope/analysis/skin.py:55-56`) is: HSV hue in [0°, 50°] ∪ [345°, 360°), S in [0.10, 0.75], V in [0.20, 0.98].
That is a tested, documented definition of "this pixel is probably skin" already in use in the product, and design A
adopts it verbatim. GPL-3.0-or-later (`pyproject.toml:10`).

### Design A: OKLCh, ChromaScope skin gate

New. Works in OKLCh on the encoded picture, which is where GreyCard's operator sits and where the photographer judges
the result. Vibrance is `chroma * (1 + amount * room * weight)` with

- `room = clamp(1 - chroma / 0.15, 0, 1)` - the chroma reference **calibrated on what the pipeline actually
  produces** (these four frames top out at 0.14), not on the sRGB primaries;
- `weight` from ChromaScope's skin gate, softened at the edges with smoothsteps, falling to 0.25 on the skin line;
- chroma clamped to the sRGB ceiling.

Saturation is a flat `chroma * (1 + amount)` with the same clamp. Lean 1.49, skin ΔE 0.94, skin hue drift 0.03°, added
clipping 0.33 % or less everywhere, gap from its own saturation 1.05-1.57 on the colour scenes.

Its weakness is the gate itself: ChromaScope's window is broad (hue up to 50°, saturation down to 0.10), so on warm
scenes it protects a large share of the frame. Measured mean weight and the share of pixels held below 0.5:

| Scene | design A (HSV gate) | design B (OKLCh window) |
|---|---:|---:|
| portrait | 0.736 / 34.2 % | 0.754 / 29.2 % |
| landscape | 0.979 / 2.5 % | 0.975 / 2.8 % |
| muted (warm wood) | 0.955 / 4.4 % | **0.791 / 24.9 %** |
| lantern (red paper) | 0.883 / 11.5 % | **0.721 / 34.4 %** |

On the portrait the two gates agree closely (34 % vs 29 % of pixels protected), which is the case that matters for
skin. On the warm *non-skin* scenes they diverge sharply: design B's OKLCh hue window (±62° around 55°) sits right on
weathered wood and red paper, so it protects a quarter to a third of those frames, while design A's HSV gate does not
because it also requires a mid saturation. So the trade is the opposite of what a hue-only rule would suggest: the
narrower-looking OKLCh window is the *broader* protector on warm scenes. Both still reach lean 1.09-1.10 on the muted
scene and 1.09 on the lantern, because those scenes have little low-chroma colour for a vibrance to work on - the limit
is the scene, not the gate.

### Design B: OKLCh, gamut-aware roll-off

New. The same vibrance law and the same calibrated chroma reference, but

- skin is recognised in **OKLCh hue** with a window that is full to 18° and tapers to nothing at 62°, which is
  independent of saturation and lightness;
- `room` also refuses headroom the gamut does not have: `min(1 - chroma/0.15, 1 - chroma/ceiling)`;
- the target chroma is **rolled off** against the ceiling (linear to 85 % of it, then asymptotic) rather than clamped.

Lean 1.48, skin ΔE 1.09, skin hue drift 0.04°, added clipping 0.00 % on three scenes and 0.17 % on the portrait, gap
0.60-1.57. Its saturated-scene profile is the cleanest of any candidate (1.506, 1.464, 1.370, 1.294, 1.163, 1.021:
monotone all the way down). Its cost is the over-protection of warm non-skin scenes in the table above, which a
narrower window or a saturation floor would fix at the price of some real skin.

## Speed and GPU-friendliness

darktable's per-module cost, measured from its own `-d pipe` trace at native resolution (the P40+ portrait is
3660 × 2740 = 10.0 MP; the lantern is 6244 × 4168 = 26.0 MP), `bench/p816_speed.py`:

| Module | portrait (10 MP) | lantern (26 MP) |
|---|---:|---:|
| `colorbalancergb` | 170-188 ms | 442-508 ms |
| `colorequal` | 157 ms | 370 ms |
| `vibrance` (deprecated) | 12.5 ms | 40.5 ms |
| `velvia` | 8.0 ms | 26.6 ms |

Each is the darktable pipeline clock's gap across that module, taken from the two renders that use it (vibrance and
saturation for `colorbalancergb`), so the range is run-to-run variance on a shared host.

`colorbalancergb` is by far the most expensive of the four because it carries the whole colour-grading module: three
colour-balance stages, a tone-curve stage and two matrix round trips through CIE 2006 LMS on top of the chroma work.
The chroma part alone is a small share of that. `vibrance` and `velvia` are a handful of multiplies per pixel and cost
almost nothing - they are cheap because they are simple, not because they are good.

### RawTherapee and ART: wall time, because there is no module clock

Neither Windows release build reports a per-module time. RawTherapee's `BENCHFUN` is `StopWatch StopFun(__func__);`
only when compiled with `BENCHMARK` (`rtengine/StopWatch.h:27-32`), and ART inherits the same macro; the release zips
are built without it. So the P8-16 method - read the module's own clock out of a debug trace - has no counterpart here.
What is measurable is the whole-process wall time of a 1600 px 16-bit TIFF round trip with the operator on against the
same round trip with it off, median of five, offscreen (`bench/p829_speed.py`):

| Operator | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| RawTherapee identity | 0.309 s | 0.290 s | 0.273 s | 0.297 s |
| RawTherapee Vibrance | +0.024 s | -0.007 s | +0.011 s | -0.017 s |
| RawTherapee Exposure saturation | -0.012 s | -0.007 s | -0.009 s | -0.002 s |
| RawTherapee Lab chromaticity | +0.016 s | +0.002 s | -0.002 s | -0.002 s |
| ART identity | 0.280 s | 0.241 s | 0.255 s | 0.258 s |
| ART Vibrance | +0.016 s | +0.028 s | +0.023 s | +0.013 s |
| ART Saturation | +0.001 s | +0.009 s | +0.005 s | +0.006 s |
| ART Colour Correction saturation | +0.050 s | +0.050 s | +0.023 s | +0.029 s |

**Read this as "below the noise floor", not as a ranking.** The differences are 0-50 ms on a 0.24-0.33 s process, and
several are *negative*, which is the honest statement that process start-up, the TIFF read and write, and the output ICC
transform dominate by an order of magnitude. The one signal that does emerge is that ART's Colour Correction costs about
50 ms more than its plain Saturation slider on two scenes: that tool carries a mask generator, a per-region setup pass
and (in JzAzBz or LUT mode) a colour-space round trip, and it is the only operator here that costs anything measurable.
Both engines' simple vibrance and saturation operators are, like darktable's `vibrance` and `velvia`, a handful of
arithmetic operations per pixel.

The two designs are pure per-pixel functions: decode, one matrix to OKLab, a cube root, a hue atan2, a chroma scale, a
gamut-table lookup, the inverse. **No neighbourhood, no reduction, no iteration** - so a WGSL twin is a straight-line
translation with no cross-thread state, which is the ideal GPU case. A GPU twin can be held bit-exact against the CPU
reference to within the usual 1e-5 in linear float, because the only transcendental functions are the cube root, the
atan2 and the exponential in the roll-off, all of which WGSL provides.

Measured cost of the Python reference (`bench/p816_speed.py`), which is numpy float64 in one thread and therefore an
upper bound of no interest for performance - it is reported only to show the work is arithmetic and not iteration:

| | per megapixel |
|---|---:|
| design A | 537 ms/MP |
| design B | 440 ms/MP |

The gamut table is 65 × 361 floats (367 KiB), built once in 57-71 ms by 28 bisection steps, and uploaded to the GPU as a
small texture or storage buffer. For comparison, `colorbalancergb` costs 170-188 ms for the 10 MP portrait on the CPU,
i.e. 17-19 ms/MP, so a native Rust port of a design should be expected to land well below that on the CPU and lower
still on the GPU - but that is an inference from the operation count, not a measurement, and the first implementation
must be measured.

**Thread invariance** is verified: splitting a frame into 2 or 8 bands gives bit-identical output for both designs
(`bench/p816_speed.py`, max abs difference 0.000e+00). That is expected for a per-pixel operator, and it is checked
because the gamut lookup's indices must not depend on iteration order - they do not.

## Port effort

| Candidate | Effort | Why |
|---|---|---|
| darktable `colorbalancergb` vibrance/saturation | none (already ported) | `ports/lx-op-colorbalancergb` is the shipped port and its tests pass; this report is about behaviour, not parity |
| darktable `vibrance` | low, not recommended | 12 lines of Lab arithmetic, but the operator is deprecated, inverted, and darktable itself redirects users away from it |
| darktable `velvia` | low | 30 lines; but it is a film look with a hue shift and no negative direction |
| darktable `colorequal` saturation | medium | 4096-entry periodic RBF hue LUT, guided filter, darktable UCS gamut LUT; a hue-selective tool, not a global control |
| darktable `colorzones` | medium-high | 20-node spline curves on three channels, 65536-entry LUTs, band arithmetic; a curve editor |
| GreyCard vibrance/saturation | **low** | `color.rs` is 40 lines with four unit tests; the WGSL twin already exists at `viewport.wgsl:2416-2427` and matches it |
| RawTherapee Vibrance | **medium-high, not recommended** | `ipvibrance.cc` is 660 lines and most of it is the hand-tuned `sathue`/`sathue2` response table (four lightness bands × six hue regions × seven knots) plus `Color::SkinSat`'s seven-band table and the Munsell `AllMunsellLch` correction. It is a faithful port of an operator whose chroma law is a hard floor at C = 6 and whose gains were tuned by eye. Only the `AvoidColorShift` Munsell correction is worth borrowing |
| RawTherapee `SkinSat` | **low** | 75 lines of table lookup in Lab hue/chroma/lightness, no state, no neighbourhood. The best skin rule of any shipped engine in this report (ΔE 1.45 with it, 4.30 without) - but see the note below on why it is not adopted as-is |
| RawTherapee Exposure saturation | **low** | 14 lines of HSV arithmetic; but it is an S curve, not a saturation (lean 1.98, hue drift 3.58°) |
| RawTherapee Lab chromaticity | low | `factorsatc` multiply plus the `scalered`/`transitred` red protection; a flat scale with a narrow red window |
| ART Saturation/Vibrance | **low** | 84 lines total, 50 of them the loop. But it is 6 lines of maths and a `powf`; porting it faithfully means porting a vibrance that barely leans (1.27) |
| ART Colour Correction saturation | low for the slider, medium for the tool | the saturation itself is two multiplies; the tool around it is five modes, masks and a LUT path |
| design A | **low** | one OKLab round trip, one smoothstepped HSV gate, one multiply, one clamp |
| design B | **low-medium** | as A, plus the gamut table build (28 bisection steps at start-up) and the roll-off |

Both designs, GreyCard, ART's pair and RawTherapee's `SkinSat` are "low" because they are single-pass per-pixel
arithmetic in a perceptual space the pipeline already has. The gamut table is the only new state, and it is constant for
a given output colour space, so it is built once per process and shared by every frame.

**RawTherapee's Vibrance is the only candidate here whose port would be large.** It is not the arithmetic - the
per-pixel work is a segment lookup and a multiply - it is the four-dimensional table (lightness × hue × seven knots ×
two slider halves) and the Munsell correction that keeps its hue drift low. A faithful port is a week of transcription
and oracle work for an operator this report does not recommend. The one piece worth studying is `SkinSat`: not as code
to lift (its hard 0.3/0.4/0.6 steps are exactly the discontinuity a modern rule should avoid) but as a measurement
target - it shows that a table keyed on Lab hue *and chroma* *and* lightness can hold skin to ΔE 1.45, and design B's
1.09 with a single hue window says the extra dimensions are not where the benefit comes from.

## Recommendation for the owner

The complaint is correct and the cause is measurable: darktable's vibrance exponent is not calibrated against the chroma
the module sees, and its saturation uses a curve of the same shape, so the two sliders land within ΔE 0.4 of each other.

**All five shipped engines fail, each in its own way, and none is worth adopting as-is:**

| Engine | What its vibrance actually is | Why it is not the answer |
|---|---|---|
| darktable `colorbalancergb` | a weak chroma-dependent boost in FilmLight Yrg | the exponent is 0.6 while the chroma it reads rarely exceeds 0.5, so lean is only 1.18 and it has no skin term at all |
| GreyCard | a chroma-dependent boost with a hue protection | `ROOM_CHROMA = 0.3` is three times what a photograph reaches, so lean is 1.23; its saturation has no gamut guard and flattens the lantern |
| RawTherapee | a steep hue- and lightness-tabulated chroma boost above a hard floor | the floor at Lab C = 6 means it does nothing to 34 % of the portrait and 56 % of the muted wood, so lean is 0.67 - below a saturation; it also clips 5-7 % |
| ART | an exponent on the channel deviation, constant per slider position | the exponent never reads the pixel, so the lean is incidental (1.27) and there is no skin, hue or gamut term |
| darktable `vibrance` (deprecated) | a rich-colour emphasiser that darkens | lean 0.92: inverted, and darktable itself redirects users away from it |

Three options, in the order this report recommends them.

### Option 1 (recommended): design B as the native pair, with GreyCard's skin idea folded in

Adopt design B for both controls: a gamut-aware OKLCh vibrance with a calibrated chroma reference and an OKLCh skin
window, and a flat OKLCh saturation with the same roll-off. This gives the largest measured separation between the two
controls among the *candidates that separate them correctly* (gap 1.23-1.57 on the colour scenes, against darktable's
0.36-0.47 and ART's 0.91-2.38), skin movement beaten only by design A (ΔE 1.09, hue drift 0.04°), and almost no added
gamut clipping - 0.00 % on three of the four scenes and 0.17 % on the portrait, against 2.99-8.18 % for every shipped
engine. It is low-effort, has no neighbourhood, and has a verified thread-invariant CPU reference with an obvious WGSL
twin.

RawTherapee's pair is further apart (ΔE 4.90 on the portrait) but that is not a reason to prefer it: the separation
comes from one control doing nothing below C = 6 and the other being an HSV S curve that rotates hue by 3.58°, so the
photographer can tell them apart because both are wrong in different directions.

One thing to fix before shipping: design B's OKLCh skin window is broad on warm objects (25 % of the muted wood, 34 % of
the red lantern), where design A's HSV gate protects far less. Narrowing the window, or adding the saturation floor
that skin always has, would fix it - at the risk of protecting less real skin. That tuning is the first thing the
implementation should do, and the harness in this task measures it directly.

The cost is that it is not a darktable port, so it is not covered by the parity gate and needs its own quality evidence -
which this report provides for four scenes at one setting each. It also changes the look of every existing edit that
uses these two sliders, so it needs a history/version decision: either keep the old behaviour for imported darktable
history and use the new pair for new edits, or accept the visual change once.

### Option 2: design A, if the product wants one skin definition shared with ChromaScope

Design A measures almost as well (gap 1.05-1.57, skin ΔE 0.94 - the lowest of any candidate, 0.33 % clipping) and has
a real architectural attraction: its skin rule is *ChromaScope's* skin rule, so the Develop sliders and the Colour
analysis would agree on what counts as skin. It is also the more conservative of the two on warm non-skin scenes, where
design B's OKLCh window protects a quarter to a third of the frame (muted wood, red paper) and design A's HSV gate
does not. Choose this if agreeing with ChromaScope's skin definition and leaving warm objects alone matter more than
the last 0.15 of lean.

### Option 3: GreyCard's pair, with its two calibration defects fixed

The lowest-risk route if the owner wants a look already in a shipped GPL engine: take GreyCard's `Color::scale`, change
`ROOM_CHROMA` from 0.3 to the measured range (0.15), and add the gamut roll-off to its saturation. That preserves
GreyCard's `protect` term and its mixer integration while fixing the flatness and the clipping. It reaches lean ~1.45
and zero clipping by the same arithmetic as the designs, at the cost of carrying GreyCard's Oklab pass rather than
LUMINEXIS's own, and of a chroma reference that is still a single constant for all pictures rather than a per-pixel
gamut ceiling.

### Not recommended: any RawTherapee or ART operator

Neither is proposed as a source, and the reason is the same in both cases: the control does not measure the variable a
vibrance is supposed to measure. RawTherapee reads the right variable (Lab chroma) but gates it at a floor and then
applies a hand-tuned hue/lightness table; ART reads the wrong variable entirely (the per-channel deviation from
luminance, raised to a constant power). Neither has a gamut guard that acts on the output channels, and neither is
close to the designs on clipping: the best RawTherapee result on the portrait is 3.58 % (pastel-only) against design
B's 0.00 %, and ART's is 2.99 %.

There is one thing worth taking from RawTherapee: its `Protect skin-tones` table is the strongest skin protection of any
shipped engine (ΔE 1.45 with it, 4.30 without, hue drift 0.08°), and it is the evidence that a Lab hue-plus-chroma rule
is a sound basis. Design A's gate is a different rule that reaches ΔE 0.94, so the measurement does not argue for
lifting the table - it argues that the designs' skin handling is at or beyond the state of the shipped art.

**Confidence: high on the diagnosis and the measurements** (they are direct measurements of the shipped binaries and
the source arithmetic on four real photographs). **Medium on the product choice**, which turns on whether the owner
wants a darktable-parity slider, a GreyCard look, a RawTherapee/ART-compatible slider, or a LUMINEXIS-native pair, and
on the history-version decision that any change to these sliders forces.

## Renders

P8-16's sheets are in `D:\Dev-temp\luminexis\P8-16\review\sheets\`, this task's in
`D:\Dev-temp\luminexis\P8-29\review\sheets\`; both are copied to `C:\Dev\LUMINEXIS_data\review\vibrance-p816\`
(this task's into the `p829-rawtherapee-art` subfolder):

| Sheet | What it shows |
|---|---|
| `<scene>-plus.jpg` | baseline and all eleven P8-16 candidates at +60, full frame |
| `<scene>-minus.jpg` | the same at -60 |
| `<scene>-crop-plus.jpg` | a 100 % centre crop at +60, where skin, foliage and paint detail sit |
| `<scene>-vibrance-vs-saturation.jpg` | each engine's vibrance beside its own saturation, the owner's complaint |
| `<scene>-plus-p829.jpg` | baseline, the eight RawTherapee/ART controls, and the four P8-16 reference pairs at +60 |
| `<scene>-crop-plus-p829.jpg` | the same at 100 %, four tiles across |
| `<scene>-rt-art-vibrance-vs-saturation-plus.jpg` | RawTherapee's and ART's vibrance beside their own saturations |

Every render is the real engine: darktable-cli for the four darktable modules, GreyCard's export CLI for its colour
maths, `rawtherapee-cli.exe` 5.13 for RawTherapee's four controls, `ART-cli.exe` 1.26.12 for ART's three, and the
designs applied to the identical darktable baseline TIFF. 1600 px long edge, sRGB 16-bit, offscreen, OpenCL disabled,
no window. Source SHA-256 verified before and after every run and unchanged at the end
(`bench/p816_verify_sources.py`, `bench/p829_verify_sources.py`).

### The identity check that bounds every new number

Both new engines run their own pipeline even when the operator is off, so a raw difference against the baseline would
mix the engine with the control. Measured, an untouched 16-bit TIFF through each:

| Scene | Engine | max abs difference | mean ΔE2000 | p95 ΔE2000 | added clipping |
|---|---|---:|---:|---:|---:|
| portrait | RawTherapee | 3.05e-4 | 0.0057 | 0.0171 | 0.0074 % |
| portrait | ART | 3.20e-4 | 0.0058 | 0.0171 | 0.0074 % |
| landscape | RawTherapee | 1.98e-4 | 0.0042 | 0.0136 | 0.0019 % |
| landscape | ART | 1.98e-4 | 0.0047 | 0.0136 | 0.0019 % |
| muted | RawTherapee | 1.83e-4 | 0.0076 | 0.0214 | 0.0000 % |
| muted | ART | 1.83e-4 | 0.0077 | 0.0214 | 0.0000 % |
| saturated | RawTherapee | 3.51e-4 | 0.0038 | 0.0078 | 0.0069 % |
| saturated | ART | 2.14e-4 | 0.0038 | 0.0080 | 0.0048 % |

That is the 8-bit-to-16-bit round trip of the input TIFF and the output ICC transform, nothing more: a mean ΔE of
0.006 against operator effects of 0.5-8.7, and an added clipping of at most 0.007 % against operator clipping of
0.02-8.18 %. Every difference quoted in this report is two to three orders of magnitude above this floor.

### How the two new engines were run

Both are the official portable Windows builds, unpacked under `D:\Dev-temp\luminexis\P8-29\` and never installed:

| Engine | Build | Renderer | Version |
|---|---|---|---|
| RawTherapee | `RawTherapee_5.13_win64_x86_64_release.zip` | `rawtherapee-cli.exe` | 5.13 |
| ART | `ART_1.26.12_Win64_portable.7z` | `ART-cli.exe` | 1.26.12 |

Each render is the four P8-16 baseline TIFFs fed through the CLI with a one-section profile: `.pp3` for RawTherapee
(`[Vibrance]` or `[Exposure]` or `[Luminance Curve]`) and `.arp` for ART (`[Saturation]` or `[ColorCorrection]`), written
by `bench/p829_rt_art.py`. Settings and caches are redirected out of the owner's profile with `RT_SETTINGS`/`RT_CACHE`
and `ART_SETTINGS`/`ART_CACHE` (`rtgui/options.cc:2889, 2938`; `src/gui/options.cc:2773, 2829`), so nothing is written to
`%LOCALAPPDATA%`. Every run is offscreen, no window, `creationflags = CREATE_NO_WINDOW`, output 16-bit TIFF.

Two details matter for reproducibility:

- **RawTherapee's `PastSatTog` default links the two vibrance sliders** (`procparams.cc:1529`), so a profile that sets
  only `Pastels` gets that value copied into `Saturated` by the panel but *not* by the CLI. The measured `rt-vibrance`
  sets both explicitly, which is what the panel produces when a user moves the linked slider. The separate
  `rt-vibrance-pastel` row sets `PastSatTog=false` with `Pastels=60, Saturated=0`, which is the "pastel tones only"
  control the tool's own label promises.
- **`ProtectSkins` defaults to false in the parameter struct but true in the panel checkbox**
  (`procparams.cc:1527` vs `rtgui/tools/vibrance.cc:60-61`). The measured `rt-vibrance` sets it true (the panel's
  default), and `rt-vibrance-noskin` sets it false to isolate what the protection does.

ART's `Saturation/Vibrance` tool is off by default (`procparams.cc:1494`), so the identity render and the operator
renders differ by exactly that tool being enabled. ART's `Colour Correction` defaults to JzAzBz mode
(`procparams.cc:2450`), so the measured `art-cc-saturation` profile names `Mode_1=YUV` explicitly - otherwise the
comparison would be against a perceptual space, not against ART's plain saturation.

## The four scenes

Chosen by measured statistics over the corpus, not by eye (`bench/p816_scout.py`, `p816_scout2.py`, `p816_scout3.py`,
`p816_chroma_probe.py`, `p816_skin_probe.py`):

| Scene | File | Why |
|---|---|---|
| portrait | `Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ` | three women and a baby; 30.2 % skin-candidate share at mean S 0.27 after the pipeline |
| landscape | `Samsung_-_NX1_-_14bit_(3_2).srw` | 68.9 % blue sky over an evergreen treeline, with a saturated green track and red cars |
| muted | `Ricoh_-_GR_-_12bit_(4_3).DNG` | chipped white paint on weathered wood; every pixel below OKLCh chroma 0.05 |
| saturated | `Sony_-_ZV-E10M2_-_12bit_(4_3).ARW` | a vivid red pleated paper lantern; 10.1 % of pixels above chroma 0.12, max 0.221 |

All four are CC0-1.0 from raw.pixls.us, in `C:\Dev\LUMINEXIS_data\corpus\`. One trap worth recording: the corpus frame
with the highest skin-gate share (Canon EOS R6, 64.2 %) is **terracotta clay figurines**, not a person. The gate is a
colour rule, so a portrait scene had to be confirmed by eye as well as by the gate - which is why the P40+ family
snapshot was chosen over the statistically higher clay.

## Licences

| Source | Licence | Note |
|---|---|---|
| darktable 5.6.2 | GPL-3.0-or-later | `spikes/s4_dt_build/src/LICENSE` |
| GreyCard 0.14.1 | GPL-3.0-or-later | `spikes/s5_greycard/src/LICENSE` |
| RawTherapee 5.13 | GPL-3.0-or-later | `spikes/rawtherapee-5.13/LICENSE` |
| ART 1.26.12 | GPL-3.0-or-later | `spikes/art-1.26.12/LICENSE.txt` |
| ChromaScope | GPL-3.0-or-later | `C:\Dev\ChromaScope\pyproject.toml:10`, read only |
| corpus RAW files | CC0-1.0 | per-file SHA-256 verified in each folder's `manifest.json` |

Design A's skin gate is ChromaScope's rule, and design B's is a new OKLCh window; both are described in
`bench/p816_design.py`, which is committed with the task. Any adopted operator must be recorded in
`docs/THIRD_PARTY.md`.

Neither RawTherapee nor ART is proposed for adoption, so nothing is copied from either into LUMINEXIS. Both are read
here as GPL-3.0-or-later sources under the same rule as darktable: the C/C++ is the specification, and a port would be
written against it with attribution. Their build artefacts (the two portable Windows zips, unpacked under
`D:\Dev-temp\luminexis\P8-29\`) are used only as oracles and are not shipped or committed. Their download URLs, versions
and SHA-256 are in `docs/SOURCING.md`; both source trees are in `.gitignore`.
