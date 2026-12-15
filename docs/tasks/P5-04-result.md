# P5-04 result

The display oracle and render-verified advice passed. The manual-handle direction and monotonicity gates
remain open. The tolerance proposals are pending Opus approval.

## Proposed gates for Opus

- Vectorscope parity uses the same encoded display frame and sample stride as the application. Compare wheel angles at the requested absolute tolerance of 1e-5°, chroma at the existing cloud tolerance of 1e-6 and sample membership exactly.
- Handle direction uses the spec's ±5° grey-ramp and ±10° photo bounds. Measure the direction of the mean paired change in wheel-plane coordinates by baseline tonal zone. Require nondecreasing magnitude for increasing handle radius and report the other two zones' responses.
- A displayed action must increase the chosen relationship's refitted score by at least 0.005 on the 0–1 scale. Auto uses the relationship selected on the baseline frame and refits that same relationship after each trial. The half-point floor rejects changes that are small relative to the card's percentage readout.
- Propose a maximum CIE 1976 ΔE of 2.0 over grey-ramp patches and over sampled near-neutral photo pixels. For photos with measured skin, retain the baseline skin candidates and use the ChromaScope skin-line check to reject trials that worsen their classification or absolute deviation.
- Preview and Apply must produce identical Fit pixels. All floors and bounds are pending Opus approval. The proposed implementation uses the existing ChromaScope analysis and shipped darktable bridge.

## Source references and measurement

- `colorbalancergb.c:63–74,551–583,699–747,1144–1167` defines the hard grading ranges, overlapping tonal masks and the distinct offset, slope and power behaviours. The sweep must measure the final display transform as well as grading.
- ChromaScope `chromascope/analysis/skin.py:18–95` and `chromascope/advisor/harmony_rules.py:173–318` define the skin selection, hue move intervals, saturation reductions and missing-node advice ranges. The baseline mask keeps trials from escaping the skin check by moving affected pixels out of its candidate range.
- `lx-chroma/src/analysis.rs:179–225` defines point membership and chroma, with a CIE L* split at 35 and 70. The sweep uses those baseline cuts and computes paired wheel-plane differences even below the cloud's chromatic cutoff.

## Vectorscope oracle

The same stride of the gamut-clipped encoded sRGB Fit frame feeds the cloud, fit and skin analysis. Chroma is the
radius and all overlays use red at the top, clockwise. Against ChromaScope Python at 384-pixel Fit, the D750,
D780, D850 and 216 synthetic RGB patches had identical membership. Their 19,198 chromatic samples matched
within 5.2e-13° and 5.0e-13 chroma, limited by the decimal capture. The neutral ramp had zero chromatic
samples in both implementations. `tools/chroma_oracle/wheel_display.py` enforces the proposed bounds.

## Native sweep and holdout

The bridge rendered all 360 native settings on the grey ramp and each of seven decodable Nikon RAWs.
[Sweep data](P5-04-wheel-sweep.csv) records the three measured displacement vectors and sample counts per setting.
The Z 8 sample stopped in RawSpeed with a byte-stream bounds error before rendering. All eight RAW SHA-256
digests matched before and after each sweep. The sweep was headless at 384-pixel Fit using the bridge's
loaded rendering character. Licence provenance is in [THIRD_PARTY.md](../THIRD_PARTY.md).

Version 1 in `lx-semantic/src/wheel_map_v1.rs` uses the ramp's paired displacement vectors, triangulated in
native H/C above C=0.1. All 360 stored vectors match the native sweep CSV. Sol's numerical review identified
hue bias near neutral. The first ring now uses radial scaling, which preserves the interpolated hue while
scaling magnitude. The inverse uses each ray's connected response from neutral and resolves ambiguities in
ascending native chroma cell order. Radius is normalized to the ray's reachable edge. The native state still stores H/C
at the original hard limits. The calibrated edge can select native C below 1.0. In some hues a move to native
C=1.0 reduces the magnitude or rotates the display response abruptly.

The inverse's interpolated response passes the round-trip test for all three zones at 3° spacing and the five
specified radii. A separate bridge sweep used wheel directions 7.5°, 22.5°, …, 352.5° and the same radii. On
the ramp, **106 of 360** directions miss ±5° and **5 of 72** hue/zone series decrease between adjacent radii.
The worst direction miss is 145.22°. On the photos **703 of 2,400** measurable directions miss ±10°, with
worst error 179.49°. There are 57 decreasing series among 480 measurable hue/zone series. The D850 baseline
has no sampled highlights above L*=70. These are failed display-response gates. The inverse predicts its
interpolation accurately and still misses when run through the actual pipe. The strict checker
`tools/chroma_oracle/wheel_response.py` exits unsuccessfully on these measurements.

Maximum grey-ramp displacement by measured zone (S/M/H) is **0.2061 / 0.2279 / 0.0618** for the S handle,
**0.2511 / 0.2889 / 0.2452** for M, and **0.1042 / 0.2763 / 0.3155** for H. These are maxima over the
native grid in OKLab chroma units. The overlapping darktable tonal masks make leakage material.

## Verified recommendations

The worker checks the oracle's ranked actions in order, renders at the viewport's Fit dimensions, tries
the ends and midpoint of the conservative amount range, and refines near the best viable trial. It tries
uniform, single-band and unequal profiles when Mixer bands overlap. It refits the same relationship at a
free rotation after every trial. Auto uses the baseline's winning relationship for that comparison. The
first action to clear the half-point margin and the protection gates becomes the card. Switches and edits
cancel obsolete work. Hover uses the verified Fit frame and its wheel cloud. Apply writes the exact same
semantic edit as one history step.

The worker compares all pixels of a fresh bridge grey ramp at baseline and candidate grading/Mixer values.
It also checks sampled photo neutrals and keeps the original skin candidates fixed. Skin is measured using the
existing colour-based ChromaScope check, which can include warm objects. It does not run the optional people
detector. The oracle's Accent route uses S/M/H and additionally checks that mean encoded saturation in the
baseline target sector rises within the oracle's 10–25% range.

At 640-pixel Fit across the seven decodable corpus photos, the Z 6 II Complementary action moved the score
from **54.826% to 55.428%**. The D750 Split-complementary action was withheld. Every shown action in the
corpus test cleared the margin and the applied frame matched the preview pixel for pixel. Undo restored the
prior semantic state. The offscreen known-answer charts also check this path for all six relationships plus Auto.
Auto selected Analogous on its chart and improved from 85.486% to 89.179%. The optional Eileen Collins portrait
check independently sampled the face at a baseline deviation of 1.88° from the skin line. All seven selections
withheld advice on this portrait. The check establishes the fallback on a real portrait, while the synthetic skin
regression exercises rejection when an edit moves a baseline candidate outside the skin-colour gate.

## Blind review

LUMINEXIS generated anonymized [crop pairs](p5-04-crops) from the test renders. Terra received the relationship
labels and judged the images before seeing the [side key](p5-04-crops/review-key.txt). It preferred the edited
Complementary and Triadic charts on both criteria, tied the Analogous and Split-complementary charts, and preferred
the baseline Tetradic and Square charts. Terra tied the Auto/Analogous pair as well. It judged the Z 6 II sides
equivalent on both criteria, with low confidence because the change was subtle. The chart judgments measure
synthetic palettes. The photo crop did not establish a
visible preference. I ran the sweeps and generated the crop pairs with the local bridge and offscreen tests because
there was no DeepSeek runner available.

## Reproduction

The final offline release suite passed 63 tests across `lx-app`, `lx-chroma` and `lx-semantic`. The explicit
corpus and portrait runs also passed. The D750 integration covered the existing V2 interaction path and the
six synthetic relationship charts plus Auto with a single bridge instance. Corpus captures, portrait checks
and both sweeps were offscreen. Final verification matched all eight RAWs against their corpus manifest hashes.

From the repository root in PowerShell:

```powershell
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app -p lx-chroma -p lx-semantic -- --test-threads=1
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --lib calibration_sweep -- --ignored --nocapture
$env:LX_CALIBRATION_INVERSE = '1'
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --lib calibration_sweep -- --ignored --nocapture
Remove-Item Env:LX_CALIBRATION_INVERSE
$env:LX_FIT_PX = '640'
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --test v2_shell corpus_harmony -- --ignored --nocapture
Remove-Item Env:LX_FIT_PX
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --test v2_shell portrait_harmony -- --ignored --nocapture
```

The native sweep writes the checked-in sweep CSV. The holdout and display captures live in the app data directory,
which defaults to `luminexis/target/lx-app`. Run the ignored integration cases individually because the bridge has
process-global state. Set `LX_HARMONY_CROPS` to the directory for regenerating crop pairs.

The display comparison used the Codex Python 3.12.14 runtime and NumPy from
`C:/Dev/ChromaScope/.venv/Lib/site-packages`. The original venv launcher references an unavailable interpreter.

```powershell
$oraclePython = Join-Path $env:USERPROFILE '.cache/codex-runtimes/codex-primary-runtime/dependencies/python/python.exe'
$env:PYTHONPATH = 'C:/Dev/ChromaScope/.venv/Lib/site-packages'
& $oraclePython -B tools/chroma_oracle/wheel_display.py luminexis/target/lx-app/wheel-calibration
& $oraclePython -B tools/chroma_oracle/wheel_response.py luminexis/target/lx-app/wheel-calibration/inverse.csv
```

## Opus decisions (2026-12-15)
- **Approved:**
  - vectorscope parity (wheel 1e-5°, chroma 1e-6, membership exact);
  - the advice floor (+0.005 refitted score);
  - neutral protection ΔE76 ≤ 2.0;
  - the skin-line protection;
  - preview == apply pixel for pixel.
- **Kept, not relaxed:** the handle direction gates ±5° (grey ramp) and ±10° (photos), with monotonic magnitude. v1 fails
  them (106/360 and 703/2,400, worst 145° and 179°). **P5-04b** follows, with a different method rather than a denser
  table:
  1. **Analytic hue map first.** colorbalancergb's hue is defined in darktable's own UCS (`colorbalancergb.c`, the
     darktable UCS 22 / JzAzBz conversions it uses). ChromaScope's wheel hue is OKLab-based. Convert between the two
     analytically per tonal zone, at the zone's representative lightness, and use the measured sweep only to correct
     the residual and the gain.
  2. **Leakage-aware solve.** The S/M/H masks overlap (for example, the S handle moves midtones 0.23 vs shadows 0.21).
     Solve the three native handles jointly so the *measured* displacement in each zone matches the three wheel
     handles, using the measured 3×3 response (Jacobian) per hue.
  3. **Measure at a denser grid only where the residual needs it**, and run the holdout again.
- The Z 8 RawSpeed failure is noted. The high-efficiency NEFs are already out of scope.

## P5-04b

The wheel work starts with the source hue transform, then fits measured residuals and solves the three zone responses jointly. The original holdout and protection gates apply.

### Source dossier

`colorbalancergb.c:48–50,1129–1167` defines native H as a conventional angle offset by −30° in Filmlight Ych. The grading RGB offset from neutral enters the shadow and highlight slopes and the midtone power at `colorbalancergb.c:729–751`. The opacity masks are evaluated before grading at lines 551–577 and 689–702. `common/colorspaces_inline_conversions.h:978–1011,1072–1086,1122–1132,1189–1197` supplies the source Ych → Yrg → LMS → D65 XYZ conversion. JzAzBz (lines 766–849) and UCS 22 (lines 851–907) are downstream gamut and saturation paths. The bridge residual includes those paths and the display transform. The analytic conversion uses representative CIE L* values of 20, 52.5 and 82.5 for the three baseline zones.


### Measurements and refinement

The first joint solve summed each handle's mean zone response. Its ramp holdout missed the direction bound in 268 of 360 settings. Summing in the display wheel plane with regularization reduced the worst ramp error, but most directions still missed. The current model instead sums measured opponent displacements in OKLab at 24 baseline lightness bins, then converts the resulting colors to wheel-plane coordinates. It estimates a six-variable Jacobian in three-by-three two-dimensional blocks. A photo's loaded Fit frame supplies the baseline color and luminance distribution. The grey ramp supplies the displacements.

The native refinement selected 175 hue intervals using a midpoint curvature estimate. The captures are offset 43% into their intervals. Large small-radius errors also motivated a single additional native chroma ring at C=0.035 on the original hue grid. There are 607 native samples. The held-out wheel sweep uses 24 different output angles and the original five radii. The direction and monotonicity checker includes every clamped position.


### Held-out bridge result

The ±5° grey-ramp and ±10° photo gates remain open. The solver improved the direction miss count relative to v1 and reduced the worst angular error on the ramp. Photo monotonicity regressed from 57 to 67 decreasing series.

- Grey ramp at 384-pixel Fit — **92/360** directions outside the bound, **3/72** decreasing series, worst error **44.78°**.
- Seven decodable RAWs at 384-pixel Fit — **454/2,400** measurable directions outside the bound, **67/480** decreasing series, worst error **174.93°**.
- D850 had no baseline samples above L*=70. The Z 8 failed in RawSpeed before rendering, with the same byte-stream bounds error as P5-04.

The checker compares each direction miss with the original native sweep. It found a single-handle direction witness within the relevant angular bound for 59 of the 92 ramp misses and 428 of the 454 photo misses. A witness establishes the direction at a sampled native setting. It does not establish that setting's requested radius or leakage. The remaining cases lack a witness on the sampled grid. That grid does not prove physical unreachability across all three native handles. The UI marks a reduced radius as clamped when the joint fit reaches a native C=1 bound. The combined 45°/180°/135° full-radius regression exercises that condition. None of the single-handle holdout settings triggered it, and all direction misses remain in the failure count.

### Measured leakage

Each tuple gives the maximum displacement magnitude in measured S/M/H, in OKLab chroma units, over all held-out settings for the indicated handle. Off-diagonal values are leakage. The maxima may come from different settings. A dash indicates an empty zone.

- Ramp — S handle (0.066013, 0.038175, 0.043838), M (0.067540, 0.114443, 0.038087), H (0.065063, 0.110075, 0.091422).
- D750 — S (0.091781, 0.076595, 0.063710), M (0.105429, 0.110520, 0.029046), H (0.072314, 0.070132, 0.075466).
- D780 — S (0.070931, 0.032723, 0.018085), M (0.127032, 0.131680, 0.132657), H (0.074744, 0.035732, 0.085421).
- D850 — S (0.058386, 0.020465, —), M (0.084067, 0.076628, —), H (0.086996, 0.176551, —).
- Z 5 — S (0.059562, 0.020028, 0.021107), M (0.083774, 0.112303, 0.054458), H (0.067762, 0.060206, 0.107253).
- Z 6 II — S (0.097823, 0.079687, 0.034087), M (0.099015, 0.109217, 0.056744), H (0.103408, 0.120043, 0.074135).
- Z 9 — S (0.102492, 0.079848, 0.074587), M (0.084164, 0.132298, 0.106751), H (0.064968, 0.099195, 0.082311).
- Z f — S (0.114658, 0.147302, 0.048567), M (0.119248, 0.136282, 0.053931), H (0.056149, 0.050239, 0.091315).

The fit targets 0.06 OKLab chroma units at a full wheel radius, weights edited zones at 1.0 and neutral zones at 0.1, and regularizes native chroma at 0.0004. The fixed target and weights are implementation choices. The measured leakage shows that the current color-and-tone model cannot fully compensate for simultaneous grading in the real pixel pipe.

### Approved gates and reproduction

All 63 tests in the existing offline release suite passed. The new combined-handle bound regression passed in the semantic library. The separate corpus and portrait advice tests passed at their prior settings. Advice retains its render-verified tint proposals and continues to check refitted score, neutrals, skin and pixel-identical Preview and Apply. Vectorscope parity matched all 19,198 chromatic samples with exact membership, maximum angle error 5.12e-13° and maximum chroma error 5.00e-13. All eight RAW SHA-256 values matched before and after the sweeps and against the corpus manifest. All runs were headless.

The analytic transform in `lx-semantic/src/wheel_map.rs` uses the GPL-3.0-or-later darktable source registered in [THIRD_PARTY.md](../THIRD_PARTY.md). The binary profile contains LUMINEXIS measurements of the generated ramp and no photo data. Its SHA-256 is `e7fb8c59a33be13d8c25b94737f399e31b76db5fe1ca84987c9d5ff4a36b0982`.

From the repository root in PowerShell, using the Python runtime shown in P5-04:

```powershell
$fitData = Join-Path (Resolve-Path luminexis/target) 'lx-app-wheel-profile-near-neutral'
New-Item -ItemType Directory -Force $fitData | Out-Null
$plan = Join-Path $fitData 'plan.csv'
& $oraclePython -B tools/chroma_oracle/wheel_fit.py --near-neutral docs/tasks/P5-04-wheel-sweep.csv $plan
$env:LX_DATA = $fitData
$env:LX_CALIBRATION_PROFILE = '1'
$env:LX_CALIBRATION_REFINE = $plan
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --lib calibration_sweep -- --ignored --nocapture
Remove-Item Env:LX_CALIBRATION_PROFILE, Env:LX_CALIBRATION_REFINE
& $oraclePython -B tools/chroma_oracle/wheel_fit.py --profile "$fitData/wheel-calibration/tone-response.csv" luminexis/crates/lx-semantic/src/wheel_profile.bin

$env:LX_DATA = Join-Path (Resolve-Path luminexis/target) 'lx-app-wheel-holdout'
$env:LX_CALIBRATION_INVERSE = '1'
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --lib calibration_sweep -- --ignored --nocapture
Remove-Item Env:LX_CALIBRATION_INVERSE
& $oraclePython -B tools/chroma_oracle/wheel_response.py --native docs/tasks/P5-04-wheel-sweep.csv "$env:LX_DATA/wheel-calibration/inverse.csv"
& $oraclePython -B tools/chroma_oracle/wheel_display.py "$env:LX_DATA/wheel-calibration"
Remove-Item Env:LX_DATA
```

The bridge test records the capture and RAW hashes. The separate response checker exits 1 for the failed direction and monotonicity gates. P5-04b writes regenerated native captures under the app data directory and uses the checked-in P5-04 sweep as the refinement input.

