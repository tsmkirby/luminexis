# P5-24 Solved colour advice

The solver lives in `lx-chroma::solve`. It uses the standard-wheel template and best rotation from ChromaScope. The ideal moves each chromatic sample and each wheel bin to its nearest sector boundary, keeping chroma constant. The ideal score still includes ChromaScope's node-coverage term. A photo with no weight assigned to a sector can therefore have an ideal below 100%.

The native wheels add Cartesian offsets in the standard-wheel plane. The model uses the v1 fade, D65 luminance mask, and both crossover widths and pivots. It solves for the grade in that plane and exports the target in OKLab a/b. Offset derivatives are the zone weights multiplied by the fade. Blending and Balance use central differences, with one-sided differences at the control limits.

The inner solve uses a chroma-weighted quadratic with three basis columns per colour component and a native radius bound for each wheel. The outer solve updates Blending and Balance by bounded pattern minimization on a deterministic 768-sample subset, then solves the offsets at the chosen shape using all the chromatic samples. The protected solve also uses a local trust region, a linearized skin direction, and retraction against the quantized protection gates. The unconstrained solve uses the control ranges and radius bounds. Both minimize wheel-plane target distance.

A registered Fit frame enables the existing fixed global and overlapping local skin masks. The screen uses the original neutral samples and the grey ramp with the CIE76 ΔE limit of 2. The solver predicts the v1 CPU grade and 8-bit display encoding independently. Verification can check the proposed grade through the real operator and shorten the step if needed. A separate Gauss–Newton proposal uses the real fit plus the registered OKLab observations. The fit by itself has no information about the direction of the per-sample error.

## Amount

From 0% through 100%, Amount linearly interpolates all eight native controls from the current grade to the protected grade. From 100% through 200%, it evaluates linearly interpolated controls at 16 equal intervals. It keeps a key when its predicted ChromaScope score is at least the previous retained score and at most the final score. Between keys it holds the preceding grade. The final key is the unconstrained grade. The construction proves that every slider position, including between the tested knots, is nondecreasing whenever the endpoints are ordered. The UI can read the skin and neutral violation flags on each retained grade.

ChromaScope's binning and sector coverage make its score distinct from target distance. If the unconstrained grade scores below the protected one, no map with these exact endpoints can be nondecreasing. The API reports the conflict and still exposes the two solved grades and their scores.

## Done

The public API covers ideal targets, wheel-plane and pre-gamut OKLab sensitivities, both grades, Amount, registered protection, and a damped refinement proposal. The inner least-squares system accepts arbitrary basis rows. S/M/H and the crossover search are the current native control set.

Predicted fit refits the chroma-weighted wheel after the modeled wheel displacement. Registered Fit input anchors the baseline to the encoded display. The independently applied fit is measured from the actual float32 `lx-grade::process` output after display encoding. Gamut compression and 8-bit hue binning can separate the two scores.

The offline release suites passed 12 lx-chroma tests and 8 lx-grade tests. The two existing archived ChromaScope tests stayed ignored. The explicit headless corpus audit runs separately.

```powershell
$env:CARGO_BUILD_JOBS='8'
$env:LX_THREADS='8'
$env:LX_QUIET_CRASH='1'
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-chroma -p lx-grade
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-chroma --test solve fit_corpus -- --ignored --nocapture --test-threads=1
```

## Measured

The headless Fit audit uses the staged CPU bridge on six disposable Nikon RAW copies. Both the solved and searched grades use the registered photo and developed 256×64 grey ramp. The comparison replays the current native-tint and Mixer recommendation order, strengths, and acceptance gates on the same CPU Fit input. Timings are the median of five warm solves for both grades across all six relationships, including the predicted protection measurements and excluding Fit preparation, Amount construction and real-render verification. The originals' SHA-256 hashes matched before and after.

All 36 protected endpoints passed the CPU gates. The largest protected photo-neutral ΔE was 1.977 and the largest protected ramp ΔE was 1.269. The protected render increased fit in 16 pairs. The unconstrained render scored higher than the protected render in 30 pairs. Exact verification retried 0 protected proposals.

Scores are percentages. The 100% and 200% fit columns show predicted/applied. Each deviation tuple is applied photo-neutral ΔE, ramp ΔE, skin hue worsening in degrees, and absolute median HSV saturation change. A dash in Searched means the legacy CPU search offered no move. An asterisk marks a predicted Amount endpoint conflict.

### D750

1217x814 Fit, 3.66 ms preparation, 7.10 ms for both solves across all six relationships.

```text
Relationship          Current   Ideal        100% fit        200% fit Searched  100% deviation                 200% deviation
Complementary          46.624  50.888   46.661/46.666   46.904/46.893        —  1.9096, 1.1835, 0.0000, 0.0002  14.6786, 13.5472, 1.9964, 0.0000
Analogous              99.810 100.000   99.814/99.816   99.816/99.817        —  1.3825, 0.8100, 0.0000, 0.0005  1.4178, 0.8182, 0.0145, 0.0005
Split complementary    65.661  66.797   65.666/65.664   65.666/65.664        —  1.4763, 0.8597, 0.0000, 0.0013  1.4763, 0.8597, 0.0000, 0.0013
Triadic                31.142  35.227   31.220/31.169   31.323/31.328        —  1.9771, 1.2691, 0.0000, 0.0005  14.5220, 13.6622, 1.5848, 0.0000
Tetradic               49.192  50.097   49.195/49.199   49.195/49.199        —  1.4178, 0.8597, 0.0000, 0.0013  1.4178, 0.8597, 0.0000, 0.0013
Square                 36.539  50.097   36.539/36.539   42.043/41.889   37.379  0.0000, 0.0000, 0.0000, 0.0000  7.1726, 4.0043, 1.1536, 0.0492
```

### D780

1219x812 Fit, 7.68 ms preparation, 37.39 ms for both solves across all six relationships.

```text
Relationship          Current   Ideal        100% fit        200% fit Searched  100% deviation                 200% deviation
Complementary          41.666  59.730   41.666/41.666   42.724/42.743        —  0.0000, 0.0000, 0.0000, 0.0000  4.5874, 2.1079, 6.4626, 0.0158
Analogous              96.561 100.000   96.561/96.561   96.885/96.869        —  0.0000, 0.0000, 0.0000, 0.0000  1.9221, 0.8535, 1.8118, 0.0102
Split complementary    63.325  72.753   63.325/63.325   63.447/63.439        —  0.0000, 0.0000, 0.0000, 0.0000  1.6385, 1.0304, 0.4900, 0.0113
Triadic                32.417  54.461   32.417/32.417   32.972/33.049        —  0.0000, 0.0000, 0.0000, 0.0000  4.5874, 2.0879, 6.4626, 0.0090
Tetradic               50.654  59.403   50.654/50.654   50.553/50.671        —  0.0000, 0.0000, 0.0000, 0.0000  1.3246, 0.7197, 0.4900, 0.0073 *
Square                 43.361  57.879   43.361/43.361   45.489/45.547        —  0.0000, 0.0000, 0.0000, 0.0000  4.1161, 2.4768, 12.5606, 0.0457
```

### D850

1219x811 Fit, 5.37 ms preparation, 8.92 ms for both solves across all six relationships.

```text
Relationship          Current   Ideal        100% fit        200% fit Searched  100% deviation                 200% deviation
Complementary          68.998 100.000   70.938/71.114   92.539/92.550   74.615  1.7976, 0.9635, 0.0000, 0.0096  10.1110, 5.1879, 0.0000, 0.0299
Analogous              58.358 100.000   59.104/58.978   90.018/90.003   59.249  1.5067, 0.8121, 0.0000, 0.0021  20.7834, 13.8008, 12.6480, 0.0686
Split complementary    61.288  72.666   61.464/61.586   63.095/63.117   61.844  1.3415, 0.7511, 0.0000, 0.0072  2.9692, 1.3013, 0.0000, 0.0131
Triadic                61.760  66.911   62.287/62.353   62.231/62.294        —  1.8531, 0.9961, 0.0000, 0.0022  1.8353, 0.9635, 0.6001, 0.0005 *
Tetradic               69.413  75.108   69.777/69.916   69.777/69.916        —  1.8531, 1.0395, 0.0000, 0.0005  1.8531, 1.0395, 0.0000, 0.0005
Square                 52.484  75.099   50.950/50.761   46.807/46.456   53.851  1.8531, 0.9635, 0.0000, 0.0058  4.8939, 2.5399, 0.0000, 0.0049 *
```

### Z 5

1219x813 Fit, 4.77 ms preparation, 11.49 ms for both solves across all six relationships.

```text
Relationship          Current   Ideal        100% fit        200% fit Searched  100% deviation                 200% deviation
Complementary          78.543 100.000   79.420/79.375   90.522/90.072        —  1.8274, 0.9635, 0.0000, 0.0012  9.3834, 5.0946, 0.0000, 0.0097
Analogous              81.071 100.000   81.071/81.071   88.009/88.119   84.120  0.0000, 0.0000, 0.0000, 0.0000  9.1156, 4.3353, 5.9706, 0.0204
Split complementary    62.318 100.000   62.857/62.493   66.405/66.880        —  1.8386, 0.9842, 0.0000, 0.0040  2.9320, 1.5882, 0.0000, 0.0071
Triadic                52.876  71.320   52.876/52.876   61.354/61.362        —  0.0000, 0.0000, 0.0000, 0.0000  12.2094, 6.9273, 18.5759, 0.0588
Tetradic               70.814  79.285   70.974/71.034   71.291/71.361        —  1.5479, 0.8597, 0.0000, 0.0009  3.4280, 1.8393, 0.0000, 0.0021
Square                 51.638  77.196   51.761/51.536   52.691/51.755   52.209  1.8323, 0.9635, 0.0000, 0.0009  5.4578, 2.8041, 0.0000, 0.0065
```

### Z 6 II

1219x812 Fit, 9.31 ms preparation, 44.88 ms for both solves across all six relationships.

```text
Relationship          Current   Ideal        100% fit        200% fit Searched  100% deviation                 200% deviation
Complementary          49.139 100.000   49.139/49.139   50.630/49.216        —  0.0000, 0.0000, 0.0000, 0.0000  6.5391, 4.1587, 3.5432, 0.0133
Analogous              88.901 100.000   88.901/88.901   94.535/94.721        —  0.0000, 0.0000, 0.0000, 0.0000  14.4942, 12.4397, 1.2759, 0.0641
Split complementary    63.590 100.000   63.590/63.590   69.196/67.014        —  0.0000, 0.0000, 0.0000, 0.0000  6.5613, 4.0129, 2.5781, 0.0096
Triadic                52.666  73.141   52.666/52.666   54.537/54.019        —  0.0000, 0.0000, 0.0000, 0.0000  4.4508, 2.1623, 4.0624, 0.0139
Tetradic               64.901  79.686   64.901/64.901   64.577/64.363        —  0.0000, 0.0000, 0.0000, 0.0000  1.7059, 0.9842, 2.0389, 0.0058 *
Square                 42.276  79.762   42.276/42.276   50.372/50.721        —  0.0000, 0.0000, 0.0000, 0.0000  7.8786, 4.7563, 14.0295, 0.0750
```

### Z 9

1219x813 Fit, 4.71 ms preparation, 23.76 ms for both solves across all six relationships.

```text
Relationship          Current   Ideal        100% fit        200% fit Searched  100% deviation                 200% deviation
Complementary          90.572 100.000   90.572/90.572   90.656/90.675   91.373  0.0000, 0.0000, 0.0000, 0.0000  1.8075, 1.0955, 0.3715, 0.0119
Analogous              19.464 100.000   20.957/21.346   83.376/80.461        —  1.3494, 0.8121, 0.0000, 0.0066  13.8642, 12.3595, 67.1639, 0.1845
Split complementary    95.880 100.000   95.931/96.059   95.933/96.078        —  1.7520, 0.8121, 0.0000, 0.0021  1.7520, 0.9842, 0.4789, 0.0034
Triadic                54.903 100.000   55.167/55.218   59.534/59.661        —  1.9515, 0.8121, 0.0000, 0.0043  11.7050, 6.8336, 16.8085, 0.0209
Tetradic               79.326  87.919   79.326/79.326   81.876/81.759        —  0.0000, 0.0000, 0.0000, 0.0000  9.8239, 7.3776, 3.0576, 0.0062
Square                 47.644  66.352   47.644/47.644   47.904/47.810        —  0.0000, 0.0000, 0.0000, 0.0000  2.8445, 1.4112, 3.0576, 0.0095
```

The audit checked 1,001 Amount positions on each of the 32 ordered pairs. Their predicted fits were nondecreasing through 200%. The native comparison reproduced the D750 Square result from P5-18 at 36.539% → 37.379%.

Raw output is in `luminexis/target/p524-developed-ramp.log`. The staged darktable runtime reported a missing Lensfun database. The CPU Fit renders and the audit completed.

## Open

- The same-objective endpoints are incompatible with monotone predicted Amount on D780 Tetradic (50.654% → 50.553%), D850 Triadic (62.287% → 62.231%), D850 Square (50.950% → 46.807%), Z 6 II Tetradic (64.901% → 64.577%). The solver preserves both endpoints and returns an explicit conflict. The D850 Square applied scores also fall from the protected endpoint to the unconstrained endpoint, so prediction error alone cannot explain the conflict.
- The full registered-screen solve exceeds the few-millisecond target on this corpus. Exact screening, including overlapping local skin regions, runs inside the reported solve timing.
- The protected endpoint can converge to the current grade under the strict fixed-mask gates. D750 Square is one example. Its unconstrained applied score reached 41.889%, with photo-neutral ΔE 7.173 and skin hue worsening 1.154°.
- App integration is a later task. The endpoint conflict needs a product choice between retaining target-distance endpoints and requiring a globally monotone ChromaScope score.
