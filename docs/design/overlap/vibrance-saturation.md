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

**Third edition (P8-30).** The owner asked what the measurements were being judged *against*: "I'm not sure what
information you are judging against for Vibrance. Please research how Lightroom vibrance works and then compare the
test results against that." That was the right question. The first two editions judged every candidate by metrics this
report defined itself, and one of them - "lean" - turns out to be measuring a proxy that Lightroom's own behaviour does
not satisfy. There is now a **[Lightroom reference](#lightroom-reference)** section built from public sources and an
independent measured table of Camera Raw 18.7's response, a **[re-scoring](#re-scoring-every-candidate-against-the-model)**
of all nineteen candidates against it, and a **[revised recommendation](#revised-recommendation)**. Three findings
supersede text below:

- **Saturation is a solved problem.** ART's Saturation *is* Lightroom's Saturation (dE 0.02 on four photographs), and
  the measured operator is three lines. The designs' flat OKLCh scale is a different operator and further from the
  reference (dE 0.68).
- **The "lean 1.4 or more" rule was wrong.** Lightroom's own Vibrance has a lean of 0.99 on the portrait - flatter than
  darktable's 1.18. Its distinguishing properties are a *value* term and a skin window, not a pale-versus-rich slope.
- **The designs are not the closest at negative Vibrance.** design B is the closest at +60 and fourth of eight at -60,
  because its lean is 6.9x where Lightroom's is 1.3x.

The text below is kept as written, with the measurements it reports still valid as measurements of the shipped engines;
where a conclusion is superseded, the third-edition section says so and gives the number.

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

## Lightroom reference

The earlier editions of this report judged every candidate by metrics this report defined itself: lean, gap, skin
movement, added clipping. None of them is Lightroom. The owner's question (2026-12-22) is the right one: *what is the
target?* This section establishes it from public sources, turns it into something measurable, and then re-scores every
candidate against it.

The short answer is that the earlier report's central metric, "lean", was measuring a proxy and could not rank a
candidate against Lightroom at all. Measured against the real law, **Lightroom's own Vibrance has a lean of 0.99 on the
portrait - flatter than darktable's 1.18** - because Lightroom's gain is a function of HSV saturation *and value* in
linear ProPhoto, not of OKLCh chroma in the encoded picture. The properties that actually distinguish Lightroom's
Vibrance from its Saturation are the value term and the skin window, not a pale-versus-rich slope.

### What the public sources say

Three tiers of evidence, each with its own confidence.

**Adobe's own documentation (high confidence, no numbers).** Both help pages carry the same sentence: Vibrance
"adjusts the saturation so that clipping is minimized as colors approach full saturation. This setting changes the
saturation of all lower-saturated colors with less effect on the higher-saturated colors. Vibrance also prevents skin
tones from becoming oversaturated." Saturation "adjusts the saturation of all image colors equally from -100
(monochrome) to +100 (double the saturation)". ([Camera Raw help][acr-help], [Lightroom Classic help][lrc-help].) That
gives the shape of both controls, the two endpoints of Saturation, the default of 0 and the -100..+100 range. It gives
no curve.

**Adobe's own people (high confidence on intent, no numbers).** Julieanne Kost (Adobe): Saturation "makes absolute
adjustments that affects all colors equally"; Vibrance "is relative... increases the relative amount of saturation while
trying to avoid pushing saturated colors to full saturation... The Vibrance slider is also biased: it adjusts orange,
red, and yellow values less than other colors." ([jkost.com][kost].) Eric Chan (Camera Raw's principal scientist)
describes the same design problem from the inside - "what do we do with... saturated colors that are really pop and true
to life view, but may not be representable on an average consumer display" ([Adobe blog][chan]) - and confirms that
PV2012 was a full revision of the tone and colour controls, iterated "close to a dozen" times ([Adobe blog][chan]).
This is why the skin bias is on *orange, red and yellow*: it is a hue window around skin, not a skin detector.

**Independent measurements (high confidence, with numbers).** Three, and they agree:

- **rawmakase**, an MIT-licensed open-source RAW editor, probed Camera Raw 18.7 with synthetic linear, filmic, ACR3 and
  `ProfileLookTable` DNGs and published both the stage order and a directly measured lookup table
  ([docs/color-mixer.md][rawmakase-doc], [PR #1329][rawmakase-pr]). This is the source this report's model is built on.
- **McNamee** (Society of Photographers, 2023) put a Macbeth ColorChecker through Lightroom and measured the Lab chroma
  change per patch at Vibrance and Saturation -20 and -40 ([thesocieties.net][mcnamee]). Used below as an independent
  check on the model.
- **Meyer** (2009) made the original scatter plots of saturation-in against saturation-out for Photoshop's Vibrance,
  which show the same shape: a fan that is steeper for pale colour and flattens at the top ([photo-mark.com][meyer]).

### The measured law

rawmakase's probing establishes the pipeline position, and that position is the single most important fact in this
section:

| Control | Colour space | Stage |
|---|---|---|
| Saturation | **linear ProPhoto RGB**, D50 | after the scene tone stage, **before** `ProfileLookTable` and `ProfileToneCurve` |
| Vibrance | **linear ProPhoto HSV** | between `ProfileLookTable` and `ProfileToneCurve`, **before** the tone curve |

So both controls act on **scene-referred linear ProPhoto**, and Vibrance is a *hue-preserving rescale of HSV saturation
and value*. It cannot rotate a hue in its own space; any hue movement a photographer sees is either gamut clipping or
the perceptual space they measure in.

**Saturation** is Adobe's own analytic form, and it reproduces Camera Raw 18.7 to 0.000014-0.000018 MAE on a 384-patch
linear ProPhoto DNG across -50, +50 and +100 ([docs/color-mixer.md][rawmakase-doc]):

```c
out[c] = max(0, Y + clamp((1 + s) * (p[c] - Y), -lim_c, +lim_c))
p      = max(pro, 0)                          // linear ProPhoto
Y      = p . PRO_LUMA                          // PRO_LUMA = [0.2880402, 0.7118741, 0.0000857]
lim_c  = max(1, max(p)) * (1 - PRO_LUMA[c])
```

It is uniform in **chroma** by construction - every colour's distance from ProPhoto luminance is scaled by the same
`1 + s` - and it hits both documented endpoints exactly: at -100 every channel becomes Y, which is monochrome; at +100
every channel's distance from Y doubles. The per-channel clamp is the "clipping minimized" part: it bounds each channel
at the pixel's own luminance rather than letting a saturated colour run past the rail.

It is *not* exactly uniform in perceptual hue, and the report should say so rather than claim it. Measured on a
synthetic in-gamut ramp at L=0.55, chroma 0.03, the OKLCh chroma gain at +60 runs 1.54 to 1.69 across the hue circle
(lowest at 270 degrees, highest at 90), a spread of about 10 %, because ProPhoto luminance itself varies with hue - a
saturated blue's Y is far below a saturated green's - so a scale that preserves Y does not preserve perceptual chroma.
Near the gamut ceiling the spread widens to 1.13-1.45 as the per-channel clamp starts to bind unevenly. On the four
scenes the measured spread is narrower (portrait 1.48-1.66), because a real photograph's chroma sits well below the
ceiling.

**Vibrance** is not analytic in the public record, so the model uses the measured table. It is a 36 x 12 x 11 grid of
linear `[s'/s, v'/v]` factors on (HSV hue, HSV saturation, HSV value) of linear ProPhoto, at the eight slider knots
-100/-75/-50/-25/+25/+50/+75/+100, measured from a 16-bit lossless linear-profile DNG chart at 10-degree hue steps
(`raw_vibrance.bin`, 152,064 bytes of u16 at 1/8000, MIT). rawmakase reports 0.044-0.161 mean dE00 against Camera Raw
18.7 on an independent 384-patch probe, and 0.0003 agreement in `log2(S)` between the RAW and rendered-file paths.

`bench/p830_lightroom.py` implements both, and `bench/p830_fetch.py` fetches and hash-checks the table.

The whole third edition reproduces in eight commands, in order:

```
python bench/p830_fetch.py            # the measured table, hash-checked (or --check to verify)
python bench/p830_render.py           # the reference on the four baselines, plus its response curves
python bench/p830_score.py            # every candidate against the reference (about 11 minutes)
python bench/p830_floor.py            # the reference's own spread inside a cell (the error floor)
python bench/p830_analysis.py         # per-sign ranking, profiles in the law's own variable (about 6 minutes)
python bench/p830_validate.py         # the model against McNamee's ColorChecker numbers
python bench/p830_saturation_check.py # the model against ART's independently written saturation
python bench/p830_print.py            # every table in this section, from the recorded JSON
```

Supporting scripts: `p830_pairs.py` (the vibrance-versus-saturation gaps), `p830_variables.py` (the OKLCh-versus-HSV
mismatch), `p830_negative.py` and `p830_placement.py` (the two robustness checks), `p830_robust.py` (the placement
re-ranking), `p830_sheets.py` (the review sheets). Every number in this section is written to
`D:\Dev-temp\luminexis\P8-30\review\*.json` by those scripts and printed from there by `p830_print.py` and
`p830_tables.py`, so the tables can be regenerated without re-running the measurements.

### The curves, as measured

Chroma factor `s'/s` that Camera Raw's Vibrance gives, at hue 60 degrees (off skin) and value 0.16:

| Slider | S=0.06 | 0.12 | 0.20 | 0.32 | 0.45 | 0.58 | 0.70 | 0.82 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| +25 | 1.200 | 1.188 | 1.170 | 1.145 | 1.117 | 1.089 | 1.063 | 1.038 |
| +50 | 1.496 | 1.462 | 1.411 | 1.338 | 1.265 | 1.195 | 1.135 | 1.079 |
| **+60** | **1.679** | **1.623** | **1.546** | **1.441** | **1.339** | **1.246** | **1.168** | **1.096** |
| +75 | 1.996 | 1.899 | 1.775 | 1.611 | 1.457 | 1.325 | 1.218 | 1.123 |
| +100 | 2.991 | 2.710 | 2.392 | 2.023 | 1.720 | 1.486 | 1.313 | 1.171 |
| -25 | 0.711 | 0.719 | 0.731 | 0.752 | 0.779 | 0.810 | 0.843 | 0.878 |
| -50 | 0.451 | 0.466 | 0.490 | 0.529 | 0.580 | 0.638 | 0.698 | 0.764 |
| **-60** | **0.359** | **0.377** | **0.404** | **0.450** | **0.508** | **0.576** | **0.645** | **0.721** |
| -100 | 0.025 | 0.050 | 0.089 | 0.158 | 0.244 | 0.343 | 0.446 | 0.559 |

Read four things off it:

- **The positive direction leans on saturation, but not to a fixed slope.** At +60 the factor falls from 1.68 to 1.10
  across the range - a 1.53x lean in this variable. It is *not* linear in `1 - S`: the curve sags below the straight
  line from end to end, by up to 0.041 (at S = 0.45 the measured value is 1.339 against a line's 1.380). So it is
  gently concave - it holds the boost slightly *longer* in the middle of the range than a linear taper would, which is
  the opposite of the "rises steeply from pale and then flattens" shape a simple `1 - S` term gives.
- **The negative direction leans the *other* way.** At -60 the palest colour loses 64 % of its chroma and the richest
  only 28 %. Lightroom's negative Vibrance takes the pale colours down hardest and leaves the saturated ones standing.
  That is the mirror of the positive law, and it is not what most candidates do.
- **There is no hard floor.** The palest measured cell still moves: 1.68 at S=0.06, and the grid's S=0.02 and 0.06
  cells both move. RawTherapee's vibrance, by contrast, does nothing at all below Lab C = 6.
- **The gain falls monotonically in saturation at every value**, so the two axes do not interact to produce a
  saturation peak. What makes the profile binned by saturation look non-monotone on a real frame is the *value* axis:
  a pale-looking pixel in a dark part of the picture gets a different gain from a pale-looking pixel in a bright one.

The value dependence at hue 60, +60 - the term that makes Lightroom's Vibrance what it is:

| S \ V | 0.004 | 0.015 | 0.04 | 0.08 | 0.16 | 0.30 | 0.50 | 0.75 | 0.95 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 0.06 | 1.119 | 1.244 | 1.669 | **1.790** | 1.679 | 1.518 | 1.335 | 1.153 | 1.034 |
| 0.20 | 1.060 | 1.199 | 1.520 | **1.610** | 1.546 | 1.442 | 1.319 | 1.183 | 1.072 |
| 0.45 | 1.033 | 1.129 | 1.310 | **1.361** | 1.339 | 1.301 | 1.251 | 1.196 | 1.148 |
| 0.82 | 1.016 | 1.039 | 1.085 | **1.098** | 1.096 | 1.093 | 1.089 | 1.085 | 1.081 |

The boost peaks at a value around 0.08 (a dark but not black colour) and falls away towards both black and white. A
pale *highlight* gets almost nothing at +60 (1.034 at V=0.95, S=0.06), and neither does a pale shadow (1.119 at
V=0.004). The peak is at V ≈ 0.08 at every saturation tested, so the value term is separable from the saturation term
to a good approximation - which is what makes it implementable. It is why the profile binned by saturation alone on a
real frame is not monotone, and why it is not a lean in the earlier report's sense: the bin mixes pixels of very
different value.

The hue window, at skin's own saturation and value (S=0.20, V=0.30), as a share of the plateau gain:

| Hue (ProPhoto HSV) | +60 | share of plateau | -60 |
|---|---:|---:|---:|
| 0 deg | 1.119 | 26.7 % | 0.403 |
| 20 deg | 1.117 | 26.3 % | 0.398 |
| 30 deg | 1.116 | 26.1 % | 0.399 |
| 35 deg | 1.228 | 40.9 % | 0.399 |
| 40 deg | 1.286 | 64.1 % | 0.400 |
| 45 deg | 1.368 | 79.2 % | 0.400 |
| **50 deg** | 1.444 | **99.5 %** | 0.399 |
| 60-300 deg | ~1.446 | 100 % | ~0.400 |
| 310 deg | 1.366 | 82.0 % | 0.400 |
| 330 deg | 1.244 | 54.6 % | 0.399 |
| 350 deg | 1.154 | 34.5 % | 0.399 |

Three properties, all measurable and all cited above:

- **The protected band is ProPhoto HSV hue 0 to about 35 degrees**, where the boost falls to 26 % of the plateau - a
  reduction of about 74 %. It ramps back to full between 35 and 50 degrees, and on the other side between 310 and
  350 degrees. That is the "orange, red and yellow" bias Adobe's people describe, expressed as a number.
- **The protection is strong and it is a floor, not a taper to nothing.** Skin gets a quarter of the boost, never zero.
- **The strength is stable across slider positions**, which is what makes it a window rather than a curve: at +25 the
  skin line gets 13.8 % of the plateau, at +60 26.7 %, at +100 36.1 %. The *share* grows with the slider, so the
  absolute gain on skin grows more slowly than the gain everywhere else - which is the practical effect a photographer
  sees as "Vibrance protects skin".
- **There is no protection in the negative direction at all.** At -60 the loss is 99-100 % of the plateau at *every*
  hue, at every (S, V) pair tested - 99.5 % at hue 0 against 100 % at hue 60, and the tiny excesses over 100 % are the
  table's quantisation. Lightroom's Vibrance protects skin when adding colour and treats it like any other colour when
  removing it. That is a real asymmetry, it is measurable, and no candidate in this report has it.

Mapping the band into perceptual hue is not a single number, because the offset between ProPhoto HSV hue and OKLCh hue
depends on the pixel's lightness and chroma. Measured on mid-chroma patches at L=0.55, OKLCh hue 35 sits at ProPhoto HSV
20.9 and OKLCh 55 at ProPhoto 31.9, i.e. an offset of about 14-23 degrees through the orange region; so **the protected
band is roughly OKLCh hue 20-60 degrees for a mid-tone colour, not 0-35**. Real skin in the portrait sits at OKLCh hue
median 31.2 (p5 6.7, p95 73.5) but at ProPhoto HSV hue median 3.8 (p5 0.7, p95 56.3) - a much larger offset, because skin
is dark (median ProPhoto value 0.044) and the two spaces diverge at low lightness. Measured on the portrait's skin
pixels: **89.8 % fall inside the protected band (ProPhoto HSV 0-35) but only 58.8 % fall inside OKLCh 0-35**. That is why
Lightroom's skin gain on the portrait is 1.149 against 1.334 off skin - a modest 14 % reduction rather than the 74 % the
band's floor alone would give, because a good part of the frame's skin sits in the ramp and beyond it.

### The reference model, stated for measurement

`bench/p830_lightroom.py` is the model. For each control and sign:

| Property | Expected | Confidence |
|---|---|---|
| **Vibrance gain vs input saturation** | monotone decreasing, convex, ~1.53x lean at +60; inverted (pale loses most) at -60 | **high** - measured table |
| **Vibrance gain vs input value** | peaks near V=0.08, falls to ~1.03 at V=0.95 and ~1.12 at V=0.004 | **high** - measured table |
| **Vibrance skin band** | full to ProPhoto HSV 35 deg, 26 % of the plateau on the skin line, full again by 50 deg; ~OKLCh 20-60 deg for a mid-tone | **high** - measured table |
| **Vibrance negative direction** | mirror of the positive saturation law; **no** skin protection | **high** - measured table |
| **Vibrance clipping** | bounded because a saturated colour gains little; still adds 2.98 % (portrait) and 0.58 % (landscape) | **high** - measured on the four scenes |
| **Vibrance hue shift** | none in its own space; 0.4-2.5 deg median in OKLCh on these scenes, all of it from the sRGB clip | **high** - measured; see below |
| **Saturation gain vs chroma and hue** | flat in chroma until the clamp binds; **not** exactly flat in perceptual hue - a 10 % spread across the hue circle in gamut, wider near the ceiling | **high** - analytic and validated |
| **Saturation colour space** | linear ProPhoto, about ProPhoto luminance, per-channel clamp | **high** - analytic, 1.4e-5 MAE |
| **Saturation endpoints** | -100 = ProPhoto luminance monochrome; +100 = double the chroma | **high** - documented and reproduced |
| **Saturation clipping** | adds 5.77 % (portrait) and 5.52 % (landscape) - *more* than Vibrance, not less | **high** - measured |
| **Default and range** | 0; -100..+100; both controls, no other steps | **high** - documented |
| **Process versions** | PV2012 (ACR 7 / LR 4) revised tone and colour; PV2015, 2016 revised other stages; the Vibrance/Saturation law itself is unchanged from PV2012 to the current PV6 | **medium** - Adobe documents which PV changed what, but not that these two sliders were untouched; no measured comparison of PV2012 against PV6 Vibrance was found |

Two honest caveats on the model, both stated in the code and carried into every table below:

1. **Placement.** Camera Raw runs Vibrance before its tone curve on scene-referred values. The four baselines here are
   post-tone-curve, display-encoded pictures, so the model applies the measured law to the encoded picture (decode to
   linear sRGB, Bradford to D50, linear ProPhoto, the operator, back). That is a placement difference, not a law
   difference. `lr-vibrance-oklch` in the tables is the sensitivity check - the same measured law keyed on the encoded
   picture's own HSV and applied to OKLCh chroma - and the ranking is compared under both.
2. **The value term is irreducible for a value-blind candidate.** `bench/p830_floor.py` measures how much the
   reference itself varies *inside* one chroma x hue cell (its own p95/p5 spread). On the portrait that is 0.269 log2
   (1.21x) for Vibrance at +60 and 0.152 for Saturation; on the landscape 0.343 for Vibrance. No candidate with no
   value term can do better than that, so every table quotes the excess over the floor as well as the raw error.

### Validation of the model against two independent measurements

**Against McNamee's ColorChecker.** Applying the model to the chart's own sRGB values and taking the Lab chroma change
reproduces the published statistics without any tuning (`bench/p830_validate.py`):

| Adjustment | Published average | Model average | Published max | Model max |
|---|---:|---:|---:|---:|
| Vibrance -20 | -7.33 | -6.61 | -16.19 | -13.85 |
| Saturation -20 | -7.85 | -7.42 | -29.89 | -25.34 |
| Vibrance -40 | -13.35 | -11.88 | -28.36 | -24.25 |
| Saturation -40 | -15.05 | -13.97 | -49.82 | -42.64 |

The model is uniformly ~10 % gentler than the published numbers, and the shortfall is concentrated in the most
saturated patches - which is what a *later* Camera Raw and a different set of chart values would produce. What matters
is that the ordering is right: the model reproduces the published fact that Saturation hits a rich patch about twice as
hard as Vibrance (-42.6 against -24.3 at -40), and that the patches Vibrance desaturates hardest are the yellows and
oranges (-24.3 yellow, -22.2 orange-yellow, -21.6 orange), exactly as McNamee reports.

**Against a shipped engine.** ART's Saturation is a luminance-preserving scale of each channel's deviation from
luminance in linear Rec.2020 (`ipsaturation.cc:77-79`). Camera Raw's measured Saturation is a chroma scale about
ProPhoto luminance with a per-channel clamp. The two are the same operator wherever the clamp does not bind, so ART's
saturation is an independent implementation of the model's saturation half. Measured (`bench/p830_saturation_check.py`),
on the four scenes:

| Scene | dE mean, all pixels | dE mean, pixels off both rails | dE max, off both rails |
|---|---:|---:|---:|
| portrait | 0.0169 | 0.0145 | 0.078 |
| landscape | 0.0242 | 0.0099 | 0.074 |
| muted | 0.0146 | 0.0141 | 0.081 |
| saturated | 0.0386 | 0.0154 | 0.052 |

That is at the noise floor of a 16-bit round trip: a shipped GPL engine and the model agree to dE 0.01-0.02 on real
photographs. It is strong evidence the saturation half of the model is not an artefact of its own construction. It also
means, unavoidably, that **ART's Saturation applies the same law as Lightroom's** - a result the earlier report could
not see because it had no reference to compare against.

One limit on that claim, stated because it is easy to over-read: both were applied to the same encoded baseline here, so
the measurement establishes that they are the *same operator*, not that ART places it where Camera Raw does. ART runs it
in its stage 3, before its tone curve (`improcfun.cc:769-793`); Camera Raw runs it before `ProfileToneCurve`. Both are
pre-curve, which is consistent, but this task did not verify that the two curves are applied to equivalent values.

### What this changes about the earlier report

The earlier report's "lean" metric binned chroma gain by OKLCh chroma of the encoded picture and treated the pale/rich
ratio as the decisive number. Measured against the actual law, that metric has two problems.

**The variable is not the one Lightroom reads.** `bench/p830_variables.py` bins the four scenes by OKLCh chroma and
reports the median ProPhoto HSV saturation in each bin. On the portrait the palest OKLCh bin (0.01-0.02) has a median
ProPhoto saturation of **0.204** and the richest (0.12+) has **0.734** - the correlation between the two variables is
only 0.14-0.56 depending on scene. A bin in one is not a bin in the other, so a "lean" measured in OKLCh chroma cannot
be compared to a law keyed on HSV saturation.

**The reference's own lean is not what the metric expects.** Measured (`bench/p830_tables.py refsum`), Lightroom's
Vibrance at +60 has a lean of **0.99 on the portrait, 1.11 on the landscape, 0.96 on the muted scene and 1.62 on the
lantern** - i.e. flatter than darktable's 1.18 on three of four scenes, and flatter than GreyCard's 1.23, and flatter
than the designs' 1.48-1.49. The earlier report's rule "a control that is really a vibrance has a steep one (lean 1.4 or
more)" would have rejected Lightroom's own Vibrance. The earlier report's ordering was therefore not a ranking against
Lightroom; it was a ranking against a hypothesis about Lightroom that the measurement contradicts.

Its Saturation, meanwhile, has a lean of 1.19 on the portrait - *not* flat - because the per-channel clamp compresses
the richest colours. The earlier report's expectation that Saturation is exactly flat held for GreyCard (1.600 in every
bin) but not for Lightroom.

**What survives.** The earlier report's *diagnosis* stands: darktable's vibrance exponent is not calibrated against the
chroma the module sees, and its saturation is close enough in shape that the two sliders land within dE 0.36 of each
other, against Lightroom's own 2.16. The owner's complaint is real and the cause is unchanged. What changes is which
candidate is closest to the target, and what the target actually is.
## Re-scoring every candidate against the model

Every candidate from the earlier editions is re-scored against the reference on the same four scenes, at +60 and -60,
with the same renders (`bench/p830_score.py`, `bench/p830_analysis.py`). The metric is the one the reference supplies:
**the chroma gain each candidate gives, against the chroma gain the reference gives, per pixel, pooled into a
6-chroma x 12-hue grid weighted by pixel share, and expressed as an RMS in log2.** A value of 0.10 means the candidate's
gain is typically a factor of 1.07 away from Lightroom's (2^0.10); 0.44 means a factor of 1.36.

The error is split into the part the candidate is responsible for and the part it cannot fix: the reference varies
inside a cell because of its value term, so the **excess** is `sqrt(max(err^2 - floor^2, 0))`, with the floor from
`bench/p830_floor.py`. Both are quoted, because the raw number is what a photographer sees and the excess is what the
design can address.

### Vibrance, +60

| Candidate | gain error (log2) | as a factor | excess | dE from Lightroom (portrait) |
|---|---:|---:|---:|---:|
| **design B vibrance** | **0.126** | 1.09 | 0.029 | 1.27 |
| GreyCard vibrance | 0.166 | 1.12 | 0.000 | 1.61 |
| darktable color balance RGB vibrance | 0.173 | 1.13 | 0.034 | 1.74 |
| design A vibrance | 0.183 | 1.13 | 0.065 | 1.24 |
| darktable velvia | 0.227 | 1.17 | 0.081 | 1.96 |
| ART vibrance | 0.295 | 1.23 | 0.135 | 1.63 |
| RawTherapee vibrance, pastels only | 0.300 | 1.23 | 0.126 | 1.50 |
| RawTherapee vibrance | 0.308 | 1.24 | 0.127 | 1.61 |
| RawTherapee vibrance, no skin protection | 0.318 | 1.25 | 0.147 | 2.30 |
| darktable vibrance (deprecated) | 0.440 | 1.36 | 0.348 | 1.80 |

### Vibrance, -60

| Candidate | gain error (log2) | as a factor | excess |
|---|---:|---:|---:|
| **GreyCard vibrance** | **0.376** | 1.30 | 0.363 |
| darktable color balance RGB vibrance | 0.394 | 1.31 | 0.383 |
| design A vibrance | 0.509 | 1.42 | 0.500 |
| design B vibrance | 0.660 | 1.58 | 0.653 |
| RawTherapee vibrance, no skin protection | 0.960 | 1.94 | 0.954 |
| RawTherapee vibrance | 0.963 | 1.95 | 0.958 |
| RawTherapee vibrance, pastels only | 0.986 | 1.98 | 0.980 |
| ART vibrance | 1.017 | 2.02 | 1.012 |

The two signs give a different order, and that is the point of separating them. **The designs win at +60 and lose at
-60.** The cause is the magnitude of their lean, not its sign. Measured as the loss `1 - gain` binned by ProPhoto HSV
saturation, on the portrait:

| | S=0.06 | 0.12 | 0.20 | 0.32 | 0.45 | 0.58 | 0.70 | 0.82 | pale/rich |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Lightroom** | 0.65 | 0.64 | 0.64 | 0.61 | 0.58 | 0.56 | 0.54 | 0.51 | **1.28** |
| design A | 0.53 | 0.50 | 0.48 | 0.41 | 0.35 | 0.29 | 0.32 | 0.24 | 2.22 |
| design B | 0.51 | 0.50 | 0.44 | 0.36 | 0.26 | 0.11 | 0.08 | 0.07 | **6.91** |
| GreyCard | 0.57 | 0.56 | 0.54 | 0.50 | 0.47 | 0.44 | 0.44 | 0.41 | 1.40 |
| darktable cbrgb | 0.55 | 0.53 | 0.52 | 0.49 | 0.47 | 0.44 | 0.40 | 0.34 | 1.60 |
| ART | 0.20 | 0.23 | 0.23 | 0.16 | 0.16 | 0.16 | 0.20 | 0.16 | 1.27 |
| RawTherapee | 0.00 | 0.19 | 0.28 | 0.62 | 0.68 | 0.69 | 0.62 | 0.47 | **-0.00** |

Lightroom at -60 takes 65 % of the palest colour's chroma and 51 % of the richest - a *mild* lean of 1.28. design B
takes 51 % of the palest and **7 % of the richest**: the right sign, but a lean of 6.91, five times too steep. It barely
touches a saturated colour where Lightroom halves it. design A is at 2.22, GreyCard at 1.40 and darktable at 1.60 - all
closer, and GreyCard's 1.40 is the closest of any candidate to the reference's 1.28.

ART's negative vibrance is the opposite failure: it loses only 0.16-0.23 everywhere, so it under-reaches by a factor of
three and its error is the largest in the table (1.017). RawTherapee's is the only genuinely inverted one - zero at the
pale end (its C = 6 floor) rising to 0.69 at the rich end, a lean of 0.00, the exact inverse of Lightroom.

So the earlier report's claim that the designs "get the lean right" holds only in the positive direction, and only in
sign: their magnitude is 3-5x the reference's at negative amounts.

### Saturation, +60

| Candidate | gain error (log2) | as a factor | excess | dE from Lightroom (portrait) |
|---|---:|---:|---:|---:|
| **ART saturation** | **0.003** | 1.00 | 0.000 | 0.02 |
| ART colour-correction saturation | 0.004 | 1.00 | 0.000 | 0.02 |
| RawTherapee Lab chromaticity | 0.057 | 1.04 | 0.000 | 0.51 |
| GreyCard saturation | 0.060 | 1.04 | 0.010 | 0.65 |
| design A saturation | 0.093 | 1.07 | 0.049 | 0.68 |
| design B saturation | 0.093 | 1.07 | 0.049 | 0.68 |
| darktable colour equalizer saturation | 0.109 | 1.08 | 0.040 | 0.72 |
| darktable color balance RGB saturation | 0.124 | 1.09 | 0.057 | 0.79 |
| RawTherapee Exposure saturation | 0.462 | 1.38 | 0.446 | 3.79 |

### Saturation, -60

| Candidate | gain error (log2) | as a factor | excess |
|---|---:|---:|---:|
| **ART saturation** | **0.004** | 1.00 | 0.000 |
| ART colour-correction saturation | 0.004 | 1.00 | 0.000 |
| RawTherapee Lab chromaticity | 0.069 | 1.05 | 0.034 |
| design A / design B / GreyCard saturation | 0.076 | 1.05 | 0.043 |
| darktable colour equalizer saturation | 0.219 | 1.16 | 0.209 |
| RawTherapee Exposure saturation | 0.245 | 1.18 | 0.234 |
| darktable color balance RGB saturation | 0.248 | 1.19 | 0.239 |

**ART's saturation is Lightroom's saturation.** It agrees to dE 0.02 on the portrait and 0.04 on the lantern, to
dE 0.010-0.015 off the rails, and it is first at both signs. The earlier report recorded this operator as merely
"a plain luminance-preserving scale" and moved on; measured against a reference, it is the only saturation in the report
that is not an approximation of Lightroom's. That is a significant correction to the earlier edition's conclusions.

The three flat chroma scales (design A, design B, GreyCard) sit at 0.093/0.076 - a factor of 1.07/1.05 - and their error
is entirely the clamp: they scale a saturated colour past the sRGB ceiling where Lightroom stops at ProPhoto luminance.
Their excess is 0.049 at +60, against ART's 0.000.

darktable's `colorbalancergb` saturation and `colorequal` sit at 0.124 and 0.109 because their soft clip is gentler than
Lightroom's clamp in the middle of the range and they under-reach by about 6 %.

RawTherapee's Exposure-tab saturation is last by a wide margin (0.462, dE 3.79) for the reason the earlier report gave:
it is an HSV S curve, not a chroma scale.

### Skin behaviour, against the reference

Gain given to ChromaScope-gated skin pixels, divided by the gain the reference gives them, on the portrait:

| Candidate | +60 | -60 | Reference +60 | Reference -60 |
|---|---:|---:|---:|---:|
| ART saturation / colour-correction | 1.00 | 1.00 | 1.576 | 0.407 |
| RawTherapee Lab chroma | 1.00 | 0.99 | 1.576 | 0.407 |
| GreyCard saturation | 1.01 | 0.98 | 1.576 | 0.407 |
| design A / design B saturation | 1.02 | 0.98 | 1.576 | 0.407 |
| darktable color balance RGB saturation | 0.93 | 1.16 | 1.576 | 0.407 |
| GreyCard vibrance | 1.18 | 1.71 | 1.149 | 0.380 |
| darktable color balance RGB vibrance | 1.27 | 1.32 | 1.149 | 0.380 |
| darktable velvia | 1.38 | - | 1.149 | - |
| design A vibrance | 0.98 | 2.30 | 1.149 | 0.380 |
| design B vibrance | 1.00 | 2.25 | 1.149 | 0.380 |
| RawTherapee vibrance | 1.02 | 2.17 | 1.149 | 0.380 |
| RawTherapee vibrance, no skin protection | 1.39 | 1.80 | 1.149 | 0.380 |
| ART vibrance | 1.15 | 1.99 | 1.149 | 0.380 |

Three things the earlier report could not see:

- **The target for skin is 1.149, not 1.0.** Lightroom's Vibrance does move skin - by 15 % at +60 - it just moves it
  less than it moves everything else (1.334 off skin). A design that holds skin to 1.0 is *over*-protecting by this
  measure, and design A (0.98) and design B (1.00) both do.
- **GreyCard's vibrance is the closest to the reference on skin** (1.18 against 1.149) - closer than the designs. Its
  `protect` term halves the boost within 45 degrees of Oklab hue 55, which lands in the right place.
- **No candidate has Lightroom's negative-direction asymmetry.** Every vibrance in the report either protects skin in
  both directions or neither. The reference protects at +60 (1.149 against 1.334 off skin) and does not at -60 (0.380
  against 0.366). The designs, GreyCard and darktable all protect at -60 too, which is why their skin ratio there is
  1.7-2.3 instead of 1.0.

### Clipping, against the reference

Newly clipped pixels at +60, share of frame. The reference's own figure is the target:

| Candidate | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| **Lightroom vibrance (reference)** | **2.98 %** | **0.58 %** | **0.00 %** | **4.48 %** |
| **Lightroom saturation (reference)** | **5.77 %** | **5.52 %** | **0.41 %** | **8.18 %** |
| design B vibrance | 0.00 % | 0.00 % | 0.00 % | 0.00 % |
| design A vibrance | 0.29 % | 0.08 % | 0.00 % | 0.01 % |
| GreyCard vibrance | 3.44 % | 3.02 % | 0.22 % | 3.52 % |
| darktable color balance RGB vibrance | 3.46 % | 2.15 % | 0.14 % | 5.41 % |
| ART vibrance | 2.99 % | 2.70 % | 0.21 % | 5.13 % |
| RawTherapee vibrance | 5.43 % | 3.82 % | 0.29 % | 6.87 % |
| design B saturation | 0.17 % | 0.02 % | 0.00 % | 0.00 % |
| GreyCard saturation | 4.60 % | 3.76 % | 0.27 % | 0.49 % |
| ART saturation | 5.78 % | 5.53 % | 0.41 % | 8.18 % |

This inverts one of the earlier report's headline claims. **Lightroom's own Saturation clips 5.77 % of the portrait**,
and its Vibrance clips 2.98 % - not the near-zero the report's design goal assumed. The designs' 0.00-0.17 % is *less*
clipping than Lightroom, i.e. they are not matching the reference's clipping behaviour; they are suppressing it. Adobe's
own words are "clipping is minimized", not "clipping is eliminated", and the measurement agrees: 3 % of a portrait at
+60.

So clipping should be scored as a distance too, not as a race to zero. ART's saturation is the only candidate whose
clipping matches Lightroom's (5.78 % against 5.77 %) because it is the same operator; the designs' near-zero clipping is
a real behavioural difference, visible as their flat rather than compressed rich colours.

### Hue shift, against the reference

Median |OKLCh hue change| at +60, degrees:

| | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| **Lightroom vibrance** | **0.43** | **1.75** | **0.48** | **0.97** |
| **Lightroom saturation** | **1.53** | **2.29** | **0.98** | **1.16** |
| design B vibrance | 0.00 | 0.00 | 0.00 | 0.00 |
| design A vibrance | 0.03 | 0.02 | 0.01 | 0.01 |
| GreyCard vibrance | 0.01 | 0.02 | 0.01 | 0.00 |
| darktable color balance RGB vibrance | 1.18 | 1.94 | 1.10 | 0.76 |
| RawTherapee vibrance | 0.08 | 0.06 | 0.04 | 0.02 |
| ART vibrance | 0.40 | 0.59 | 0.44 | 0.49 |
| darktable color balance RGB saturation | 0.93 | 1.60 | 0.94 | 0.62 |
| ART saturation | 1.57 | 2.29 | 0.99 | 1.16 |
| RawTherapee Exposure saturation | 3.58 | 3.42 | 1.63 | 1.44 |

The earlier report expected "no hue shift" and scored every candidate against zero. The reference does not deliver zero:
its Vibrance moves OKLCh hue by 0.43 degrees (portrait) to 1.75 degrees (landscape), and its Saturation by 0.98-2.29
degrees. Both are *entirely* a consequence of the sRGB clip - the operator preserves hue exactly in its own space
(verified: 0.00 degrees on in-gamut patches across the hue circle, `bench/p830_lightroom.py`), and separating the
unclipped pixels on the four scenes reduces the drift by less than 0.1 degree on the portrait but by more than a degree
on the lantern (0.97 to 0.45 for vibrance, 1.16 to 0.16 for saturation, where only 46-63 % of chromatic pixels stay off
the rails).

So the correct expectation is **"hue preserved in the working space, with 0.4-2.5 degrees of apparent drift in OKLCh
from the output clip"**, not zero. Against that: design B (0.00) and RawTherapee's vibrance (0.02-0.08) and GreyCard
(0.00-0.02) are all *below* the reference, which is not a virtue - it means they clip less, and the drift the reference
shows is the price of its compression. ART's saturation matches the reference's hue drift to 0.01-0.04 degrees at every
scene, again because it is the same operator.

### Ranked by closeness to Lightroom

One ordering, from the two per-sign tables and the dE agreement, taking the control each candidate is:

| Rank | Control | Candidate | Why |
|---:|---|---|---|
| 1 | Saturation | **ART Saturation** | dE 0.02 from the model; identical law (luminance-relative scale), identical clipping, identical hue drift |
| 2 | Vibrance | **design B** | lowest gain error at +60 (0.126, excess 0.029); correct continuous lean; clips less than the reference |
| 3 | Vibrance | **GreyCard** | second at +60 (0.166, excess 0.000 - at the floor) and best at -60 (0.376); closest skin behaviour |
| 4 | Vibrance | **darktable color balance RGB** | 0.173 at +60, 0.394 at -60; the incumbent, and mid-pack against a real target |
| 5 | Vibrance | **design A** | 0.183 at +60 but 0.509 at -60; the HSV skin gate costs it on warm scenes |
| 6 | Saturation | **RawTherapee Lab chromaticity** | 0.057, dE 0.51 - a flat scale with a narrow red guard, close but not the clamp |
| 7 | Vibrance | **darktable velvia** | 0.227 at +60, no negative direction, a film look rather than a control |
| 8 | Vibrance | **ART vibrance** | 0.295 at +60, 1.017 at -60 - a constant exponent cannot be either law |
| 9 | Vibrance | **RawTherapee vibrance** | 0.308 at +60, 0.963 at -60; the C = 6 floor and the hand-tuned table |
| 10 | Saturation | **RawTherapee Exposure saturation** | 0.462; an HSV S curve, not a chroma scale |

### How robust is that order?

Two checks, both recorded.

**Against where the law is applied** (`bench/p830_robust.py`). Re-scoring the six vibrance candidates against the
`lr-vibrance-oklch` variant - the same measured law keyed on the encoded picture's own HSV and applied to OKLCh chroma
- gives: design B (0.159) < design A (0.179) < ART (0.201) < darktable cbrgb (0.241) < GreyCard (0.255) < RawTherapee
(0.425). The top two are unchanged and the bottom is unchanged; the middle three reshuffle by 0.04-0.05. So **the
placement does not decide the winner, but it does decide places 3-5**, and the report says so rather than claiming a
precision it does not have.

**Against the scenes.** The +60 order is stable on the portrait, the landscape and the lantern, and collapses on the
muted scene, where there is almost no chroma for any vibrance to act on: the reference's own gain there is 1.10-1.54,
and every candidate's error falls below 0.2. That is a property of the scene, not of the controls.

**Against the value term.** No candidate has one. The floor is 0.27-0.34 log2 for Vibrance at +60 on the two colour
scenes and 0.11-0.20 on the other two, so a candidate cannot reach zero however well designed. design B's 0.126 on the
portrait is *below* the floor there, which means its own error partly cancels the reference's value variation rather
than tracking it - a caution against reading the ranking as more than it is.

## Owner decision (2026-12-23)

The owner approved **Option 1 for both controls**: the luminance-relative Saturation law, and the Vibrance design with its
three corrections (negative amounts, skin window, brightness term). The owner added: "we don't need to replicate
Lightroom". Lightroom's published behaviour is a guide to how the controls should feel, not a parity gate, so no
Lightroom exports are needed. The build job is P8-33.

## Revised recommendation

The earlier report's three options were ranked against metrics of its own choosing. Re-ranked against the Lightroom
reference, the recommendation changes in three places and holds in one.

**What holds.** darktable's pair is still the defect the owner reported. Its two sliders are dE 0.36 apart on the
portrait against Lightroom's own 2.16, and its vibrance is 0.173 (a factor of 1.13) from the reference's gain - the
closest of the *shipped* vibrance controls after GreyCard. The owner's complaint was accurate.

**What changes, and matters most: Saturation is a solved problem and Vibrance is not.** ART's saturation *is*
Lightroom's saturation - dE 0.02, identical clipping, identical hue drift, first at both signs. There is nothing to
design: a luminance-relative scale of the channel deviation in a linear wide-gamut space, with a clamp, is the whole
operator, and it is 3 lines. The earlier report treated this operator as unremarkable and proposed a flat OKLCh scale
instead, which is a *different* operator (dE 0.68 from the reference, 0.049 excess) for no gain. **Adopt the
luminance-relative form for Saturation.**

**What changes second: the designs' lean is 3-5x too steep in both directions, and inverted in kind at negative
amounts.** At +60 design B is the closest vibrance in the report (0.126, excess 0.029). At -60 it is fourth of eight
(0.660), and the cause is measurable: Lightroom's negative law takes 65 % of the palest colour's chroma and 51 % of the
richest (a lean of 1.28), while design B takes 51 % of the palest and 7 % of the richest (a lean of 6.91). The designs'
`room = 1 - chroma/REF` term is a good shape at positive amounts and far too aggressive at negative ones, because it
multiplies the *gain* rather than the *change*. The fix is to make the room term scale the magnitude of the change, so
that at -60 the palest colour still loses most but the richest loses 51 % rather than 7 %. GreyCard's weaker lean (1.40)
is already closer to the reference than either design's. This is a small, well-defined piece of design work, and it is
the single highest-value change to the designs.

**What changes third: the reference's own behaviour is not what the designs aimed at.** Lightroom clips 3 % of the
portrait with Vibrance and 5.8 % with Saturation; it moves skin by 15 % at +60 and by none at -60; and it varies its
gain with the pixel's *value*, which no candidate does. The designs were tuned to "no clipping" and "skin at 1.0", both
of which are stricter than the reference. If the goal is to match Lightroom, they should be relaxed towards it.

### Option 1 (recommended): a matched pair - Lightroom's law, not Lightroom's table

Two controls with one law each:

- **Saturation**: a luminance-relative chroma scale in linear ProPhoto about ProPhoto luminance, with the per-channel
  clamp, i.e. the measured operator. This is what ART already ships, and it matches the reference to dE 0.02. Cheap,
  exact, no table, and it fixes the two things the earlier designs got wrong (their flat scale clips nothing where
  Lightroom clips 5.8 %, and their OKLCh form needs a gamut table the Lightroom form does not).
- **Vibrance**: the same continuous chroma law the designs already have, with three corrections: (a) the negative
  direction's lean brought from 6.9x down to the reference's ~1.3x, so pale colour still loses most but rich colour
  loses about half rather than almost nothing; (b) the skin window re-tuned to the measured band - full to ProPhoto HSV
  35 degrees, a floor of ~0.27 of the boost on the skin line, full again by 50 degrees, and **no protection at negative
  amounts**; (c) a value term, since the reference's gain peaks near HSV value 0.08 and falls to ~1.03 at the top of the
  range. The value term is the one piece with no precedent in any candidate here, and it is the largest single error
  source left in the designs' profile.

The honest estimate of what that buys: on the portrait, design B is at 0.126 with a floor of 0.269; the three
corrections above address the parts of that which are the design's fault (the excess is 0.029, so most of the remaining
error is the value term and the reference's own variation). The realistic target is ~0.08-0.10 at +60 and ~0.15-0.20 at
-60, against the incumbent's 0.173 and 0.394. It will not be zero, and the report should not promise that it will.

The cost is the same as before: it is not a darktable port, so it needs its own quality evidence, and it changes the
look of every existing edit that uses these two sliders.

### Option 2: ART's pair, adopted as-is

ART's Saturation is already the reference (dE 0.02). Its Vibrance is not: 0.295 at +60 and 1.017 at -60, because its
exponent is a constant that never reads the pixel. So adopting "ART's pair" means adopting its saturation and
**not** its vibrance - which is the same as Option 1's first half plus the incumbent's vibrance. That is a legitimate
fallback: it fixes the saturation slider completely and leaves the vibrance where it is, with a small, well-understood
gap (0.173 from the reference at +60, 0.394 at -60).

This is the lowest-risk route if the owner wants a shipped GPL operator rather than a new design, and it is worth
recording that **ART's saturation is the one thing in this report that needs no further work**: it is Lightroom's
operator, it is 3 lines, and it is GPL-3.0-or-later.

### Option 3: GreyCard's vibrance with its calibration fixed

GreyCard's vibrance is 0.166 at +60 - at the floor, i.e. as close as a value-blind control can get - and 0.376 at -60,
the best of any vibrance. Its skin behaviour (1.18 against the reference's 1.149) is the closest of any candidate. Its
defect is still `ROOM_CHROMA = 0.3` (`greycard-edit/src/color.rs:8-11`), three times what a photograph reaches, and a
saturation with no clamp.

Fixing those two - `ROOM_CHROMA` to the measured range and the saturation to the luminance-relative form - gives
roughly Option 1's numbers while carrying GreyCard's `protect` term, which is measurably the right shape. It is the
lowest-effort route to a *matched* pair and the one that needs the least new evidence, because GreyCard's operator is
already in the product.

### Not recommended: RawTherapee's vibrance, ART's vibrance, darktable's vibrance

- **RawTherapee's vibrance** is 0.308 at +60 and 0.963 at -60. Its floor at Lab C = 6 (`ipvibrance.cc:226`) means it
  does nothing to 34 % of the portrait and 56 % of the muted wood, which is a hole where a vibrance is supposed to
  work; above the floor its hand-tuned hue/lightness table (`ipvibrance.cc:239-475`) is a Munsell approximation, not a
  calibrated law. The earlier report's advice to study `SkinSat` stands, and its measurement is now expressible against
  a reference: RawTherapee's vibrance with skin protection on gives skin 1.02 of the reference's gain, against 1.39
  with it off - i.e. its protection is close to the reference's *floor* (0.27 of the plateau) rather than its *level*
  (1.149 overall). It is still the second-best skin rule in the report, after GreyCard's.
- **ART's vibrance** is the worst at -60 (1.017, a factor of 2.02) and mid-pack at +60. `1 - vibrance/1000` is a
  constant per slider position (`ipsaturation.cc:51`) and a constant cannot be a law.
- **darktable's deprecated `vibrance`** remains inverted (0.440 at +60, and it is the only candidate whose error is
  larger than the reference's own variation at both signs) and remains deprecated by darktable itself.

### What the owner should decide

Three questions, in the order they matter:

1. **Is Lightroom the target, or is "a good vibrance" the target?** This report assumes the former, because the owner
   asked for it. If the latter, the earlier report's designs stand - but then the metric should not be "closeness to
   Lightroom", and this report's tables are the wrong scorecard.
2. **Saturation first?** It is a solved problem, it is 3 lines, and adopting it is a strict improvement with no design
   risk. Vibrance needs the three corrections above and is a real piece of work. Splitting them is the productive order.
3. **The history/version question is unchanged** and is now sharper: if Saturation changes to Lightroom's law, every
   existing edit's saturation slider moves. The options are the same as before - keep the old behaviour for imported
   darktable history and use the new law for new edits, or accept the visual change once.

## Renders

P8-16's sheets are in `D:\Dev-temp\luminexis\P8-16\review\sheets\`, P8-29's in
`D:\Dev-temp\luminexis\P8-29\review\sheets\`, P8-30's in `D:\Dev-temp\luminexis\P8-30\review\sheets\`; all are copied
to `C:\Dev\LUMINEXIS_data\review\vibrance-p816\` (P8-29's into `p829-rawtherapee-art/`, P8-30's into
`p830-lightroom/`):

| Sheet | What it shows |
|---|---|
| `<scene>-plus.jpg` | baseline and all eleven P8-16 candidates at +60, full frame |
| `<scene>-minus.jpg` | the same at -60 |
| `<scene>-crop-plus.jpg` | a 100 % centre crop at +60, where skin, foliage and paint detail sit |
| `<scene>-vibrance-vs-saturation.jpg` | each engine's vibrance beside its own saturation, the owner's complaint |
| `<scene>-plus-p829.jpg` | baseline, the eight RawTherapee/ART controls, and the four P8-16 reference pairs at +60 |
| `<scene>-crop-plus-p829.jpg` | the same at 100 %, four tiles across |
| `<scene>-rt-art-vibrance-vs-saturation-plus.jpg` | RawTherapee's and ART's vibrance beside their own saturations |
| `<scene>-lr-plus.jpg` | **P8-30**: baseline, Lightroom Vibrance +60 and Saturation +60, then the closest candidates beside their own saturations |
| `<scene>-lr-crop-plus.jpg` | **P8-30**: the same at 100 % |
| `lightroom-response.jpg` | **P8-30**: the reference's own response ladder on a synthetic 24-hue x 6-chroma x 3-lightness chart, at six slider positions per control |

The P8-30 sheets' Lightroom rows are the **reference model**, not Lightroom output: the measured Camera Raw 18.7 law
from `bench/p830_lightroom.py` applied to the identical darktable baseline TIFFs every candidate was rendered from. That
is what makes them comparable - the reference and the candidates see the same pixels. It is not a Lightroom render, and
the "Ground truth" subsection below asks the owner for the exports that would let the model be checked against real
Lightroom output.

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

## Ground truth: a request for the owner

**Lightroom Classic 16.0.1 is installed on this machine** (`C:\Program Files\Adobe\Adobe Lightroom Classic`, with
Camera Raw 19.0 under `C:\Program Files\Common Files\Adobe\Plug-Ins\CC\File Formats\Camera Raw.8bi`). It was **not run
and not automated**: this task's rules forbid opening a GUI window on the owner's desktop, and Lightroom has no
supported command-line renderer, so there is no headless path to a render.

Everything above therefore rests on a *measured model* of Camera Raw's law, not on Lightroom's own output on these four
photographs. The model is validated against one published ColorChecker study and against a shipped engine's
independently-written saturation, which is strong evidence but not the same as the real thing. To close that gap, one
short manual export would settle it.

**What to export.** The four source RAWs, from `C:\Dev\LUMINEXIS_data\corpus\`:

| Scene | File |
|---|---|
| portrait | `rawspeed/samsung-phaseone/Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ` |
| landscape | `rawspeed/samsung-phaseone/Samsung_-_NX1_-_14bit_(3_2).srw` |
| muted | `rawspeed/dng/Ricoh_-_GR_-_12bit_(4_3).DNG` |
| saturated | `rawspeed/sony/Sony_-_ZV-E10M2_-_12bit_(4_3).ARW` |

Nine renders per photograph, all from the *same* import with every other slider at its default and the process version
at the current one:

1. Vibrance **0**, Saturation **0** (the baseline);
2. Vibrance **+60**, Saturation 0;
3. Vibrance **-60**, Saturation 0;
4. Saturation **+60**, Vibrance 0;
5. Saturation **-60**, Vibrance 0;
6. Vibrance **+100**, Saturation 0;
7. Saturation **+100**, Vibrance 0;
8. Vibrance **-100**, Saturation 0;
9. Saturation **-100**, Vibrance 0.

**Export settings.** 16-bit TIFF, **ProPhoto RGB** (or Rec. 2020 if ProPhoto is not offered), no output sharpening, no
resize, Adobe RGB/Lightroom output sharpening off, and **no camera or lens profile correction** - the four baselines
here are darktable's defaults, so the closest comparison comes from leaving Lightroom's defaults alone as well. Name
them `<scene>-<control>-<amount>.tif`, e.g. `portrait-vibrance-plus60.tif`.

**Where to put them.** Anywhere writable; `D:\Dev-temp\luminexis\P8-30\review\lightroom-truth\` is the natural place and
is already gitignored.

**What that buys.** With those 36 files, `bench/p830_validate.py` can be extended from one ColorChecker study to four
real photographs and nine slider positions: the model's predicted ProPhoto values can be compared to Lightroom's own,
pixel by pixel, and the ranking in this report either confirmed or corrected. Without them, the report's confidence is
"high on the law, medium on the last 10 %", and the tables say so.

## Sources

[acr-help]: https://helpx.adobe.com/camera-raw/desktop/using/make-color-tonal-adjustments-camera.html
[lrc-help]: https://helpx.adobe.com/lightroom-classic/desktop/process-and-develop-photos/image-tone-color.html
[kost]: https://jkost.com/blog/2024/08/changing-white-balance-vibrance-and-saturation-in-lightroom-classic.html
[chan]: https://blog.adobe.com/en/publish/2013/07/12/principal-scientist-and-mad-man-eric-chan-discusses-his-role-in-improving-photoshop
[rawmakase-doc]: https://github.com/pch/rawmakase/blob/main/docs/color-mixer.md
[rawmakase-pr]: https://github.com/pch/rawmakase/pull/1329
[mcnamee]: https://thesocieties.net/blog/2023/09/07/what-do-vibrance-and-saturation-really-do-a-colour-analysis/
[meyer]: https://www.photo-mark.com/notes/analyzing-photoshop-vibrance-and-saturation/

| Source | Used for | Confidence |
|---|---|---|
| [Camera Raw help, "Clarity, Vibrance, and Saturation"][acr-help] and [Lightroom Classic help, "Set overall color saturation"][lrc-help] | the shape of both controls, the -100/+100 endpoints, the default 0 | high (Adobe's own documentation) |
| [Julieanne Kost, Adobe][kost] | Saturation is "absolute", Vibrance "relative"; the orange/red/yellow bias; the default and range | high (Adobe's own people) |
| [Eric Chan, Adobe][chan] | that PV2012 revised the tone and colour controls together, over many iterations; the design problem behind saturated colours | high on intent, no numbers |
| [rawmakase, `docs/color-mixer.md`][rawmakase-doc] | the pipeline position of both controls in Camera Raw 18.7; the analytic Saturation form and its 1.4e-5 MAE; the measured Vibrance grid and its 0.044-0.161 dE00 | **high** - direct measurement, MIT-licensed, reproducible |
| [rawmakase PR #1329][rawmakase-pr] | the 36 x 12 x 11 grid's axes and knots; the interpolation rule; the RAW/rendered agreement | high |
| [`raw_vibrance.bin`](https://github.com/pch/rawmakase/blob/main/crates/rawmakase-engine/src/develop/raw_vibrance.bin) | **the vibrance law itself**, as used by `bench/p830_lightroom.py` | high; SHA-256 `c5cbe0b7...168804`, fetched and checked by `bench/p830_fetch.py` |
| [McNamee, Society of Photographers, 2023][mcnamee] | independent ColorChecker measurement of Vibrance and Saturation at -20 and -40; the yellow/orange bias | medium-high (a careful third-party measurement; a different Camera Raw version from 18.7) |
| [Meyer, 2009][meyer] | the original saturation-in/saturation-out scatter plots: the fan shape and the top-end flattening | medium (qualitative; Photoshop CS4) |
| [Adobe, "Process versions in Camera Raw"](https://helpx.adobe.com/camera-raw/desktop/get-started/overview-and-setup/process-versions.html) | which process version changed which controls; that PV2012 is ACR 7 / Lightroom 4 | high on the version history; **medium** on the claim that the Vibrance/Saturation law is unchanged from PV2012 to PV6 - Adobe does not say so and no measured PV2012-vs-PV6 comparison was found |
| Sbaraglia, *Reverse Engineering Adobe Photoshop Vibrance* (Zenodo, 2026) | a third independent attempt at a response-surface model of the same operator, in HSL | noted, not used: the paper and its data could not be fetched (Zenodo returns 403 to this tool), so nothing in this report depends on it |

Not used, deliberately: no Adobe code, binaries, profiles or assets were read, decompiled or redistributed. The
`raw_vibrance.bin` table is a third party's *measurements of a product's output*, published under MIT, and is treated
as measurement data rather than as Adobe material. Lightroom itself was located on the machine and not run.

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
| rawmakase `raw_vibrance.bin` and `LICENSE` | MIT | fetched by `bench/p830_fetch.py` into `bench/work/p830/` (gitignored), SHA-256 `c5cbe0b7...168804`; used as measurement data, not shipped |
| ChromaScope | GPL-3.0-or-later | `C:\Dev\ChromaScope\pyproject.toml:10`, read only |
| corpus RAW files | CC0-1.0 | per-file SHA-256 verified in each folder's `manifest.json` |
| BabelColor CC24 patch values | published reference data | a colour chart's sRGB values in `bench/p830_validate.py`, used to check the model; not Adobe data |

Design A's skin gate is ChromaScope's rule, and design B's is a new OKLCh window; both are described in
`bench/p816_design.py`, which is committed with the task. Any adopted operator must be recorded in
`docs/THIRD_PARTY.md`.

Neither RawTherapee nor ART is proposed for adoption as a *source*, so nothing is copied from either into LUMINEXIS.
Both are read here as GPL-3.0-or-later sources under the same rule as darktable: the C/C++ is the specification, and a
port would be written against it with attribution. Their build artefacts (the two portable Windows zips, unpacked under
`D:\Dev-temp\luminexis\P8-29\`) are used only as oracles and are not shipped or committed. Their download URLs, versions
and SHA-256 are in `docs/SOURCING.md`; both source trees are in `.gitignore`.

The third edition does recommend adopting one operator's *law*: ART's Saturation, because measurement shows it is the
same operator as Camera Raw's (dE 0.02). That is a three-line formula - a luminance-relative scale of the channel
deviation in a linear wide-gamut space - and the earlier edition had already recorded it as "two multiplies". Whether it
is written against ART's source with attribution, or derived from the measured Camera Raw form (which is independently
published under MIT in `bench/p830_lightroom.py`), is a licence question for the integrator: the Camera Raw form is the
simpler route, because it is already written down here and carries no GPL obligation. If ART's source is used instead,
the attribution belongs in `docs/THIRD_PARTY.md` under the same rule as darktable.

`rawmakase` is MIT, and only its *measured data* and its published description of Camera Raw's behaviour are used. No
rawmakase code is copied into LUMINEXIS; `bench/p830_lightroom.py` is a fresh implementation of the published formula
and the published interpolation rule, written for this report.
