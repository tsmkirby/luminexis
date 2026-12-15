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
