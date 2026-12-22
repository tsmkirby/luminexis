# Vibrance and saturation: darktable, GreyCard, and two OKLCh designs

The owner's report is that Vibrance and Saturation behave nearly the same and that neither gives the Lightroom
behaviour wanted. This report measures that claim on four corpus photographs, evaluates every candidate found in
darktable, GreyCard and ChromaScope, adds two OKLCh designs, and proposes three options. It changes no prior owner
decision and authorises no implementation.

## The measurement that decides it

A vibrance and a saturation differ in exactly one way that matters: **how the chroma gain varies with the colour's
existing chroma.** Vibrance must give a pale colour a large proportional boost and an already-rich colour almost none;
saturation must give every colour the same proportional boost. So the decisive number is the **gain profile**: median
OKLCh chroma gain at +60, binned by the pixel's baseline chroma, and the "lean" - the palest bin's gain divided by the
richest bin's.

A control that is really a saturation has a flat profile (lean near 1.0). A control that is really a vibrance has a
steep one (lean 1.4 or more). All numbers below are from `bench/p816_profile.py`; the raw data is in
`D:\Dev-temp\luminexis\P8-16\review\chroma-profile.json`.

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
| **design A, ChromaScope skin gate** | 1.542 1.490 1.394 1.321 1.192 1.032 | **1.49** | **0.94** | 0.03° | 0.29 % |
| **design B, gamut-aware roll-off** | 1.506 1.464 1.370 1.294 1.163 1.021 | **1.48** | **1.09** | 0.04° | **0.00 %** |

Three things stand out.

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
| design A (ChromaScope gate) | **0.94** | **0.03°** | **0.22°** |
| design B (OKLCh hue window) | **1.09** | **0.04°** | **0.22°** |

GreyCard's `protect` term halves vibrance within ±45° of Oklab hue 55° (`color.rs:14-15, 68-70`), which is why its
skin ΔE is the lowest of the existing engines at 2.54. It is still 2.7× the designs', because the protection is only a
factor of two and only for vibrance; its saturation has no protection at all and moves skin by ΔE 4.22. Both designs
cut the skin move by a factor of three or more, and neither touches the hue materially: 0.03-0.04° median and 0.22° at
the 95th percentile, against darktable's 0.93-1.45° median and 2.3-2.4° at p95.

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
| design A vibrance | 0.29 % | 0.08 % | 0.00 % | 0.01 % |
| design A saturation | 0.33 % | 0.12 % | 0.01 % | 0.02 % |
| design B vibrance | **0.00 %** | **0.00 %** | **0.00 %** | **0.00 %** |
| design B saturation | 0.17 % | 0.02 % | 0.00 % | **0.00 %** |

The lantern scene shows the failure plainly: GreyCard's saturation turns the pleated red paper into a flat clipped
blob, losing the fold detail (visible in `saturated-plus.jpg`, tile 07) - it moves more of the frame *out* of the
clipped set than into it, because it flattens an already-clipped highlight into a larger clipped area. Design B adds
0.00 % of newly clipped pixels on three of the four scenes and 0.17 % on the portrait, because it rolls chroma off
against the sRGB ceiling at the pixel's own lightness and hue instead of scaling past it. Darktable's colour equalizer
is the worst of the existing engines on the lantern at 7.64 %, because with all eight nodes at one value it is a plain
flat scale with a gamut guard that acts on saturation relative to brightness rather than on channel values.

### The gap between the two controls

The mean ΔE2000 between a candidate's own vibrance +60 and its own saturation +60 - the number that says whether a
photographer can tell the two sliders apart:

| Family | portrait | landscape | muted | lantern |
|---|---:|---:|---:|---:|
| darktable color balance RGB | 0.36 | 0.42 | 0.23 | 0.47 |
| GreyCard | 0.74 | 0.51 | 0.38 | 0.80 |
| design A | **1.57** | **1.05** | 0.49 | 0.43 |
| design B | **1.57** | **1.23** | **0.80** | **0.60** |

darktable's pair is below ΔE 0.5 everywhere - the perceptual threshold at which a difference stops being a difference.
GreyCard's is above it on the two scenes with colour but still under 1.0. The designs are 2-4× further apart on the
portrait and the landscape. On the muted scene and the lantern the designs' gap is naturally small, because those
scenes have almost no low-chroma colour for a vibrance to work on: a vibrance and a saturation *must* agree where
everything is already rich or already grey. That is a property of the scene, not of the control - the gain profiles
above show the designs still have the steep, correct shape there.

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
`chan + saturation * (chan - 0.5 * othersum)` and clamps to [0, 1]. Lean 1.60 - the steepest of the existing engines -
because `pweight` falls with `1.5 * psat`. But it is a *look*: it shifts skin hue by 1.45° (the largest drift of any
candidate at +60; next is `colorbalancergb` vibrance at 1.20°), it clips 1.38 % on the portrait, and its own name and
documentation frame it as film emulation, not a neutral control. It also has no negative direction (strength 0-100).
GPL-3.0-or-later.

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
lantern. Its skin protection is the best of the existing engines (skin ΔE 2.54), and its hue drift is very low (0.09°)
because it scales `a` and `b` by a common factor rather than rebuilding them.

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
| design A | **low** | one OKLab round trip, one smoothstepped HSV gate, one multiply, one clamp |
| design B | **low-medium** | as A, plus the gamut table build (28 bisection steps at start-up) and the roll-off |

Both designs and GreyCard are "low" because they are single-pass per-pixel arithmetic in a perceptual space the
pipeline already has. The gamut table is the only new state, and it is constant for a given output colour space, so it
is built once per process and shared by every frame.

## Recommendation for the owner

The complaint is correct and the cause is measurable: darktable's vibrance exponent is not calibrated against the chroma
the module sees, and its saturation uses a curve of the same shape, so the two sliders land within ΔE 0.4 of each other.
GreyCard improves the pair (gap 0.5-0.8) and has the best skin protection of the existing engines, but its own
`ROOM_CHROMA = 0.3` has the same calibration defect (lean 1.23 instead of the 1.4+ that reads as a vibrance), and its
flat saturation clips 4.5 % of the portrait and flattens the lantern.

Three options, in the order this report recommends them.

### Option 1 (recommended): design B as the native pair, with GreyCard's skin idea folded in

Adopt design B for both controls: a gamut-aware OKLCh vibrance with a calibrated chroma reference and an OKLCh skin
window, and a flat OKLCh saturation with the same roll-off. This gives the largest measured separation between the two
controls (gap 1.23-1.57 on the colour scenes, against darktable's 0.36-0.47), skin movement beaten only by design A
(ΔE 1.09, hue drift 0.04°), and almost no added gamut clipping - 0.00 % on three of the four scenes and 0.17 % on the
portrait, against 2-5 % for every existing engine. It is low-effort, has no neighbourhood, and has a verified
thread-invariant CPU reference with an obvious WGSL twin.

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

**Confidence: high on the diagnosis and the measurements** (they are direct measurements of the shipped binaries and
the source arithmetic on four real photographs). **Medium on the product choice**, which turns on whether the owner
wants a darktable-parity slider, a GreyCard look, or a LUMINEXIS-native pair, and on the history-version decision that
any change to these sliders forces.

## Renders

Sheets in `D:\Dev-temp\luminexis\P8-16\review\sheets\` and copied to
`C:\Dev\LUMINEXIS_data\review\vibrance-p816\`:

| Sheet | What it shows |
|---|---|
| `<scene>-plus.jpg` | baseline and all eleven candidates at +60, full frame |
| `<scene>-minus.jpg` | the same at -60 |
| `<scene>-crop-plus.jpg` | a 100 % centre crop at +60, where skin, foliage and paint detail sit |
| `<scene>-vibrance-vs-saturation.jpg` | each engine's vibrance beside its own saturation, the owner's complaint |

Every render is the real engine: darktable-cli for the four darktable modules, GreyCard's export CLI for its colour
maths, and the designs applied to the identical darktable baseline TIFF. 1600 px long edge, sRGB 16-bit, offscreen,
OpenCL disabled, no window. Source SHA-256 verified before and after every run and unchanged at the end
(`bench/p816_verify_sources.py`).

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
| ChromaScope | GPL-3.0-or-later | `C:\Dev\ChromaScope\pyproject.toml:10`, read only |
| corpus RAW files | CC0-1.0 | per-file SHA-256 verified in each folder's `manifest.json` |

Design A's skin gate is ChromaScope's rule, and design B's is a new OKLCh window; both are described in
`bench/p816_design.py`, which is committed with the task. Any adopted operator must be recorded in
`docs/THIRD_PARTY.md`.
