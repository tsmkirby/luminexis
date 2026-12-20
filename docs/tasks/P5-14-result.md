# P5-14 result

**Latest continuation (blue-fold hardware verification and resident latency):** All 44 measurable leakage ratios pass; 8-bit ramp 27/360 direction misses, float diagnostic 0/360, photos 1/2,400. Blue-fold correction passes tiny, Fit (1.6093254e-6) and full (1.9073486e-6), below the unchanged 1e-5 ceiling. Resident graph optimization and timing breakdown are recorded at the end. App zero-copy presentation remains outstanding.

## Historical additive-OKLab implementation (before the wheel-plane decision)

The native operator, GPU graph stage, CPU bridge integration, Live wheel and advice wiring are implemented. The radius and identity gates pass. The held-out direction and display leakage gates fail, and GPU Fit parity failed before the endpoint repair. Full-resolution GPU testing is suspended. P5-13 evidence was read before changes. The native operator now uses the lx-chroma wheel conversion and its D65 XYZ/OKLab matrices combined with Rec.2020 primaries. A full handle radius is 0.035 OKLab chroma. The smoothstep crossovers are 0.43 and 0.77 OKLab L with half width 0.035; the complement is the midtone mask. Neutral fade smoothly rises from 0 to 0.15 and falls from 0.85 to 1.0. Adjacent masks share a crossover (each is 0.5 at its pivot); the two outer masks never overlap. Gamut compression uses a fixed 20-iteration sRGB ray boundary search and a rational soft knee at 90% of the boundary with constant L and hue. GreyCard's implementation was not found lifted in the crates.

The native GPU graph places the grade after Filmic/AgX and before display encoding. It uses row-band submissions of at most 16,384 logical pixels for typical frame widths and waits per submission. A grade edit replays the final mapper because its output is transient. The bridge taps colorout, whose immediate input is D50 Lab (docs/ports/colorout.md, docs/ports/gamma.md). It reconstructs linear Rec.2020 with the pinned working profile, applies grade, converts back to Lab, and lets the original colorout continue. Identity bypasses every conversion.

Existing debug and release target paths failed with access denied. A fresh workspace-owned target under luminexis/target/p514 passed the isolated offline grade check. Workspace check subsequently passed. No RAWs have been opened by this run yet. No GPU commands have been submitted. The exact port and twin files are untouched.
## Verification

- Fresh-target offline workspace check passed. Native CPU partition and bit-pattern identity tests passed. Naga initially rejected the identifier `smooth` as reserved; it was renamed and offline shader validation passed.
- RTX 4090 Vulkan tiny GPU gate passed: identity max abs 0, 4.736 us GPU, longest wait 1.0665 ms; active max abs 9.536743e-7, 6.944 us GPU, longest wait 0.6442 ms.
- Fit 1600x1066 of the existing pre-Filmic fixture failed: max abs 0.7712734 at lane 6451286. Input [1.095742, 1.0508406, 0.22822404, 0], CPU blue 0.22822404, GPU blue 0.9994974. Summed GPU stage 0.71536 ms, isolated wall 325.828 ms, longest wait 3.48 ms. There was no device fault or TDR. The numerical fault suspends all subsequent GPU submissions including the full-resolution test. The old 18 ms OpenCL comparator is full resolution; a direct speed ratio is unavailable.
- The near-white Fit mismatch is consistent with the former falling fade calculation (1 minus smoothstep) rounding to zero on CPU while GPU rounding can leave a tiny nonzero fade and trigger the full gamut compression. The source has been changed to compute the falling fade directly as smoothstep on 1-L and weight compression by the endpoint fade, preventing the large endpoint discontinuity. This means colors outside sRGB near the endpoints can still reach the final display clamp. This change is unverified on GPU because further submissions are suspended.
- The newly rendered 384 Fit ramp (360 settings) completed through colorout with the endpoint correction. The unchanged P5-13 checker (ramp-only, 0.25 leakage bound) reports 29/360 direction misses, worst 27.12 degrees, 0/72 decreasing series. Peak S/M/H response by handle: S (0.031566, 0.000442, 0), M (0.000882, 0.034795, 0.004294), H (0, 0, 0.028939). Off-zone ratios S->M 1.40%, S->H 0; M->S 2.53%, M->H 12.34%; H->S/H->M 0. Original and independently staged copies matched prior to the sweep; original after-ramp hash comparison had no differences.
- The original checker computes displacements in the plotted wheel plane, W(a,b) = C(cos(wheel(h)), sin(wheel(h))). W is nonlinear, so W(p+d)-W(p) generally differs in direction from W(d) for colored p even if the grade adds a perfectly constant OKLab offset d. This explains why the native operator's mathematical direction guarantee alone cannot establish the P5-13 checker gate. The live sweep now also supports writing a separate diagnostic CSV (mean OKLab displacement measured from the same encoded pixels and mapped to the wheel once). The original capture and checker are retained with their original gates.
- Live drag, reset, precise numeric edits and keyboard nudges now set the independent versioned grade state. Advice combines tint vectors analytically in OKLab and retains the existing render verification. The UI uses the CPU bridge for active grade until the GPU parity gate is satisfied. CONTROLS.md and V2-DESIGN.md were updated. Offscreen UI verification subsequently passed.
### Diagnostic counterexample to the wheel-plane direction premise

Using the existing lx-chroma wheel fixture's 0.25-degree knots, take OKLab L=0.55 and a baseline with wheel hue 180 degrees and C=0.05. Its a,b are (-0.04834152,-0.01277095). Apply a full-radius 90-degree handle, or d=(-0.02516257,+0.02432786). The resulting a,b are (-0.07350409,+0.01155691). Both colors and even the target's 1/0.9 gamut-knee probe are inside linear sRGB (baseline RGB 0.075105/0.198085/0.196034; target 0.049503/0.214965/0.149100; knee probe 0.037051/0.220209/0.147207). No gamut compression, mask mixing, tone shift or quantization is involved. Mapping the displacement alone back through the wheel gives 90 degrees, whereas subtracting the two individually warped wheel points gives 145.47 degrees, a 55.47-degree miss. This is a property of the existing measurement and specified additive model. The same displacement applied to a baseline at wheel hue 30 degrees gives a plotted chord of 85.32 degrees. A fixed handle direction cannot make both examples pass the legacy chord criterion by construction.

The failed Fit lane has L approximately 0.9999990177 using the shared matrix literals and double arithmetic; the old high-end smoothstep rounds to 1 in f32, while the direct complementary fade is approximately 1.29e-10. This supports the endpoint-rounding diagnosis. The source-level CPU/WGSL numerical repair still requires a fresh GPU gate under owner-authorized resumption.

## Complete held-out corpus (CPU bridge)

The unchanged P5-13 checker ran on all 8,640 rows from a fresh 540.78-second capture, Fit 384. Seven photos plus ramp rendered. Z8 reproduced the existing RawSpeed ByteStream failure, and D850 had no baseline CIE L* highlight-zone samples. The checker exits 1. Original and staged SHA-256 hashes match before and after all eight specimens, including Z8. The durable CSV is [P5-14-calibration/holdout.csv](P5-14-calibration/holdout.csv), SHA-256 D311EEA0CE161C7E01AEF1B6A4D9E3D11C1F0EB8D0DFB3D9F12FF6C894105C2F.

Photo direction: **1,054/2,400** misses above 10 degrees (worst 52.00 degrees). Ramp 29/360 above 5 degrees; all measurable radius series monotonic (0/72 ramp, 0/480 photos). Two of 44 measurable leakage ratios exceed 25%, both M->H. The 25% bound is retained for the inherited empirical peak-ratio gate. In the operator's OKLab L partition, the adjacent weight at a crossover is at most one half on the other side of that pivot, and zero past the crossover's 0.035 half-width. The inherited sample bands are CIE L* and the measured ratio of mean displacements is not a direct mask weight, so this construction does not bound that ratio to 25%.

Per-image direction misses, worst error, peak displacement triples S/M/H by each handle, then off-zone ratios relative to the on-zone peak.

- ramp: 29/360, worst 27.12 degrees. S (0.031566, 0.000442, 0.000000), M (0.000882, 0.034795, 0.004294), H (0.000000, 0.000000, 0.028939). S->M 0.013988, S->H 0.000000, M->S 0.025335, M->H 0.123403, H->S 0.000000, H->M 0.000000.
- D750: 146/360, worst 39.92 degrees. S (0.037833, 0.000290, 0.000000), M (0.000208, 0.034733, 0.006306), H (0.000000, 0.000007, 0.022537). S->M 0.007678, S->H 0.000000, M->S 0.005979, M->H 0.181569, H->S 0.000000, H->M 0.000307.
- D780: 172/360, worst 36.90 degrees. S (0.048154, 0.000908, 0.000000), M (0.004305, 0.059164, 0.031757), H (0.000000, 0.000003, 0.025969). S->M 0.018860, S->H 0.000000, M->S 0.072759, M->H 0.536757, H->S 0.000000, H->M 0.000110.
- D850: 140/240, worst 44.49 degrees. S (0.051676, 0.000045, empty), M (0.000105, 0.062134, empty), H (0.000000, 0.000000, empty). S->M 0.000867, M->S 0.001689, H undefined.
- Z 5: 141/360, worst 52.00 degrees. S (0.044496, 0.000513, 0.000000), M (0.001355, 0.036593, 0.008060), H (0.000000, 0.000005, 0.025864). S->M 0.011526, S->H 0.000000, M->S 0.037029, M->H 0.220266, H->S 0.000000, H->M 0.000189.
- Z 6 2: 140/360, worst 41.86 degrees. S (0.032735, 0.000556, 0.000000), M (0.004854, 0.036535, 0.004945), H (0.000000, 0.000005, 0.023328). S->M 0.016976, S->H 0.000000, M->S 0.132857, M->H 0.135355, H->S 0.000000, H->M 0.000206.
- Z 9: 139/360, worst 50.23 degrees. S (0.039406, 0.000473, 0.000000), M (0.001383, 0.037570, 0.010793), H (0.000000, 0.000007, 0.022868). S->M 0.012003, S->H 0.000000, M->S 0.036807, M->H 0.287275, H->S 0.000000, H->M 0.000289.
- Z f: 176/360, worst 51.11 degrees. S (0.046615, 0.000485, 0.000000), M (0.001622, 0.052867, 0.002641), H (0.000000, 0.000003, 0.033820). S->M 0.010396, S->H 0.000000, M->S 0.030683, M->H 0.049959, H->S 0.000000, H->M 0.000075.
## Supplementary mapped OKLab displacement

A second 63.97-second CPU sweep on the ramp and D750 captured both metrics after the bridge was refactored to process bands without a full-frame RGB scratch allocation. Every one of the 2,160 legacy rows matched the corresponding earlier holdout row exactly, so the refactor preserves the measured output. In the diagnostic that maps the mean OKLab displacement rather than the chord of mapped points, the ramp still misses 29/360 (worst 22.87 degrees), and D750 misses 15/360 (worst 31.64 degrees), substantially fewer than its 146 legacy chord misses. Both have 0/72 decreasing series, and all measurable leakage ratios pass 0.25. This remains a diagnostic and does not change the original gate. The encoded samples and wide hue-to-wheel derivative, especially in the compressed green/blue regions, limit the ramp direction measurement at small radii. Gamut compression can also change a displacement direction for chromatic inputs.

Diagnostic capture: [P5-14-calibration/ramp-d750-oklab-delta.csv](P5-14-calibration/ramp-d750-oklab-delta.csv), SHA-256 5C096CD1C6ABF334C7153CE537A5D3DF117C82ED8446A1A39633447D0E1723EF. The D750 diagnostic staged copy passed its internal before/after hash.

## CPU regression

Release offline app library 21 passed (1 existing ignored), grade 5 passed, semantic 13 passed. The native tests cover bit-exact signed-zero/NaN identity, the partition, the actual full-radius OKLab vector and monotonic radius on interior gray, the gamut knee, and the failed GPU lane's endpoint continuity on CPU. The added semantic regression confirms native wheel edits retain imported/explicit darktable grade parameters through reset. A future tiny persistent GPU graph gate is available in lx-pipe/tests/grade_graph.rs; it is ignored until the isolated GPU gate can resume. No other GPU dispatch has occurred since the failed Fit probe.


## Final verification and artifacts

The final source passed offline Naga shader validation and all three CPU GPU-plan tests. All release workspace tests compiled with cargo test --offline --release --workspace --no-run. ChromaScope oracle/harmony integration tests passed (6, with 2 existing archived-fixture tests ignored). Semantic tests passed (13 unit, 12 pure integration, 5 real-engine integration). The first attempt at the real-engine semantic tests could not copy a RAW into the existing protected test cache; their test-only configuration now honors CARGO_TARGET_DIR, allowing the same tests and assertions to run in the fresh target. All five passed on retry. The pre-existing filmic rcpss_pos unused-function warning remains.

The existing offscreen v2_shell normal-render-path test passed twice with LX_GPU=off, verifying manual Live drag, numeric luminance, reset, history/roll restoration, advice preview/cancel/apply and undo. The D750 Square advice selected a native shadow tint, with score 36.539 -> 37.721. All seven tested synthetic relationship cases produced qualifying improvements. The D750 screenshot pass took 26 seconds and both PNGs were visually inspected:

- [Native Live grade](../ui/shots/p5-14-native-grade.png), shadow handle at 90 degrees and full radius.
- [Native tint advice preview](../ui/shots/p5-14-advice-preview.png), D750 Square improvement with ghost S/M/H handles.

Both UI design documents describe the new binding. The old forked color and math modules have been removed from lx-grade; the P5-13 fitted coefficient artifact and fitter are retained solely as historical reproduction tooling and have no active compile or rendering path. The exact colorbalancergb port and its WGSL twin were untouched. The native parameter variant remains independent of the imported darktable grading fields.

After the last test, SHA-256 hashes of all eight original RAWs and all eight staged holdout copies matched their initial values. No XMP sidecars were present beside the original corpus. The independent comparisons are recorded in target/p514/original-{before,final-after}.csv and staged-{before,final-after}.csv. All work was headless, cargo was offline and CARGO_BUILD_JOBS=8 and LX_THREADS=8 were retained. No git commands were used and the runtime and fixture junctions were read-only.

## Remaining gates

- Direction and empirical leakage remain failed on the original P5-13 measurement. The mathematical counterexample establishes a discrepancy between the specified additive OKLab model and the legacy warped-wheel chord. The supplementary ramp/D750 diagnostic maps the mean OKLab displacement and still has 29 ramp and 15 D750 direction misses. In the diagnostic, 14 of the ramp misses are at r=0.1 and 6 at r=0.25. The native grade is therefore provisional pending a decision on the direction metric and the remaining sampled deviations. The existing checker was retained unchanged.
- Repeat the isolated GPU tiny gate followed by Fit only when the owner resumes GPU testing. The 0.7712734 initial Fit maximum is retained. The endpoint correction is tested on CPU and validated offline; the actual hardware discrepancy after the change is unmeasured. The new persistent graph GPU gate must also pass before enabling the active-grade GPU route in the app. Full-resolution parity and timing against the 18 ms OpenCL full-resolution baseline remain unmeasured.
- The gamut operator uses a 20-step boundary search at constant L and hue. With boundary scale s, the knee is 0.9s, span is 0.1s, and above the knee the scale is knee + span*(1-knee)/(span+1-knee). The grade and compression both fade at L endpoints, so wide-gamut source values can still reach the final display clamp near those endpoints.

## Owner decision continuation: wheel-plane grade (2026-12-19)

The CPU operator now maps each chromatic point through lx-chroma's wheel, adds the weighted handle vector in the wheel plane, and inverts to OKLab at the original L (plus any explicit luminance adjustment). The existing endpoint fade, compression, masks, v1 state and bit-exact identity bypass remain. Advice combines wheel vectors directly and still uses render verification. Release CPU tests pass (6/6), including the existing full-radius/radius monotonicity test with the expected inverse of the wheel sum and its original 3e-6 tolerances, and a colored-pixel regression for the owner's counterexample. The blue-fold envelope has sub-f32 knot spacing; inversion to encoded RGB can lose its plotted angle. The fresh full holdout is running on the staged corpus after confirming all original and staged RAW hashes against the preceding run.

The GPU shader uses the exact wheel's 1,440 float32 knot bases uploaded from lx-chroma, with the same 1e-9-degree per-index ramp reconstructed separately to retain the blue-fold ordering in the bounded 11-step binary search. The inverse interpolates adjacent knots directly. Both existing 16,384-pixel isolated tiles and the row-band graph submission limit remain in place. Offline shader validation and hardware gates are pending completion of the CPU capture to avoid overlapping heavy tasks.

Intermediate completed samples: ramp 30/360 direction misses (worst 21.96 degrees); D750 0/360 (5.90 degrees); D780 0/360 (2.88 degrees). The complete unchanged checker will be run once the capture has closed.

The ramp misses are concentrated at small radii: 19 at 0.1, seven at 0.25, four at 0.5 and none at 0.75 or 1.0. They cluster around the steep green/blue sectors (112.5 and 217.5 degrees account for six each), consistent with 8-bit display quantization and wheel warping amplifying small hue errors. The grade operates on the unquantized wheel point before the gamut and output transforms; the measured display chord can still differ after those steps.

### Fresh held-out capture

Completed in 525.39 seconds (8,640 rows, seven photos plus ramp; Z8 failed to render as in the earlier capture). All eight original and eight staged RAW SHA-256 hashes matched before and after. [Wheel-plane capture](P5-14-calibration/wheel-plane-holdout.csv), SHA-256 F991A4D5B2A51995199E61B730FB10FEDA9956C27C3593991EFBDDAD6F1D9665. The unchanged checker exits 1 at the existing 5-degree ramp, 10-degree photo and 0.25 leakage gates.

Photo direction improved from 1,054/2,400 misses to 1/2,400 (D850, worst 10.57 degrees). Ramp 30/360 misses (worst 21.96 degrees). No decreasing radius series in the ramp (0/72) or photos (0/480). D850 still has no highlight-zone samples. Two of 44 measured leakage ratios exceed 0.25: D780 M->H 0.475311 and Z9 M->H 0.314699. The established OKLab mask crossovers and CIE L* sample-band mismatch account for residual cross-zone influence; gamut compression can additionally change the plotted chord. The original 0.25 empirical bound is retained.

Per-image results (direction misses, worst degrees, peak S/M/H responses by handle and each measurable leakage ratio):
    ramp: 30/360 outside ±5°, worst 21.96°, 0/72 nonmonotonic, empty zones [], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.031566 / 0.000442 / 0.000000
        M leakage ratio 0.013988
        H leakage ratio 0.000000
      M handle max response in S/M/H: 0.000882 / 0.034823 / 0.004294
        S leakage ratio 0.025314
        H leakage ratio 0.123303
      H handle max response in S/M/H: 0.000000 / 0.000000 / 0.028939
        S leakage ratio 0.000000
        M leakage ratio 0.000000
    Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2): 0/360 outside ±10°, worst 5.90°, 0/72 nonmonotonic, empty zones [], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.034171 / 0.000323 / 0.000000
        M leakage ratio 0.009463
        H leakage ratio 0.000000
      M handle max response in S/M/H: 0.000191 / 0.034819 / 0.006332
        S leakage ratio 0.005472
        H leakage ratio 0.181862
      H handle max response in S/M/H: 0.000000 / 0.000007 / 0.022598
        S leakage ratio 0.000000
        M leakage ratio 0.000307
    Nikon_-_D780_-_14bit_14bit_compressed_(Lossless)_(3x2): 0/360 outside ±10°, worst 2.88°, 0/72 nonmonotonic, empty zones [], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.032544 / 0.000529 / 0.000000
        M leakage ratio 0.016268
        H leakage ratio 0.000000
      M handle max response in S/M/H: 0.002441 / 0.034524 / 0.016409
        S leakage ratio 0.070713
        H leakage ratio 0.475311
      H handle max response in S/M/H: 0.000000 / 0.000003 / 0.018175
        S leakage ratio 0.000000
        M leakage ratio 0.000159
    Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2): 1/240 outside ±10°, worst 10.57°, 0/48 nonmonotonic, empty zones [2], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.034905 / 0.000045 / 0.000000
        M leakage ratio 0.001291
      M handle max response in S/M/H: 0.000102 / 0.038281 / 0.000000
        S leakage ratio 0.002665
      H handle max response in S/M/H: 0.000000 / 0.000000 / 0.000000
        leakage ratio undefined (empty or zero on-zone response)
    Nikon_-_Z_5_-_14bit_14bit_compressed_(Lossless)_(3x2): 0/360 outside ±10°, worst 3.67°, 0/72 nonmonotonic, empty zones [], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.033684 / 0.000359 / 0.000000
        M leakage ratio 0.010651
        H leakage ratio 0.000000
      M handle max response in S/M/H: 0.001058 / 0.034648 / 0.008205
        S leakage ratio 0.030531
        H leakage ratio 0.236805
      H handle max response in S/M/H: 0.000000 / 0.000005 / 0.025334
        S leakage ratio 0.000000
        M leakage ratio 0.000195
    Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2): 0/360 outside ±10°, worst 6.02°, 0/72 nonmonotonic, empty zones [], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.030129 / 0.000539 / 0.000000
        M leakage ratio 0.017904
        H leakage ratio 0.000000
      M handle max response in S/M/H: 0.004662 / 0.034490 / 0.004604
        S leakage ratio 0.135163
        H leakage ratio 0.133495
      H handle max response in S/M/H: 0.000000 / 0.000005 / 0.022357
        S leakage ratio 0.000000
        M leakage ratio 0.000222
    Nikon_-_Z_9_-_8bit_8bit_compressed_(3x2): 0/360 outside ±10°, worst 8.83°, 0/72 nonmonotonic, empty zones [], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.034011 / 0.000424 / 0.000000
        M leakage ratio 0.012457
        H leakage ratio 0.000000
      M handle max response in S/M/H: 0.000977 / 0.034802 / 0.010952
        S leakage ratio 0.028061
        H leakage ratio 0.314699
      H handle max response in S/M/H: 0.000000 / 0.000004 / 0.023025
        S leakage ratio 0.000000
        M leakage ratio 0.000165
    Nikon_-_Z_f_-_14bit_14bit_compressed_(3x2): 0/360 outside ±10°, worst 6.02°, 0/72 nonmonotonic, empty zones [], 0 clamped (0 direction misses)
      S handle max response in S/M/H: 0.033398 / 0.000501 / 0.000000
        M leakage ratio 0.014988
        H leakage ratio 0.000000
      M handle max response in S/M/H: 0.001645 / 0.034523 / 0.002311
        S leakage ratio 0.047655
        H leakage ratio 0.066938
      H handle max response in S/M/H: 0.000000 / 0.000003 / 0.032879
        S leakage ratio 0.000000
        M leakage ratio 0.000080

### GPU resumption

Offline Naga shader validation passed. RTX 4090 Vulkan tiny gate passed: identity max abs 0, stage 2.4 us, longest wait 397.6 us; active max abs 7.1525574e-7, stage 4.16 us, longest wait 145.2 us. Fit gate follows.

Fit 1600x1066 **failed** at max abs 1.2278557e-5 (ceiling 1e-5), lane 3823694. Worst input [0.29235008, 0.30087394, 0.2873432, 0], CPU blue 0.33770037, GPU blue 0.33771265. Summed GPU stage 1.231328 ms, isolated wall 67.2623 ms, longest submission wait 710.4 us. No device fault or TDR occurred; the numerical gate failure ends GPU submissions under the owner's safety instruction. The former near-white 0.7712734 error does not recur on this Fit fixture: the maximum over all lanes is now 1.2278557e-5. The endpoint lane itself was not separately logged, so its exact error is unknown. Full-resolution timing and the persistent graph test were not reached. The Fit stage is below the recorded 18 ms full-resolution OpenCL duration, but resolutions differ and no same-size speed ratio is established. The active-grade app route remains CPU bridge. Offscreen screenshots from the previous implementation have not been regenerated in this continuation.

The remaining GPU discrepancy is consistent with f32 matrix/cube-root/trigonometric rounding amplified by the nonlinear hue mapping when the incoming chroma is small. This is a hypothesis based on the worst pixel and shader arithmetic; the individual operation causing the maximum was not isolated because further GPU submissions stopped at the failed gate. No test thresholds were changed.

The worst Fit pixel has approximately OKLab L=0.667109, a=-0.005195, b=0.003972, C=0.006539, hue 142.598 degrees using the shared matrix literals in double arithmetic. It is near neutral, where small rounding changes in a and b are amplified by hue extraction and the wheel interpolation. This supports the suspected residual source but does not prove which GPU operation dominates.

## Continuation: CIE lightness, float ramp and precision (2026-12-19)

The operator now computes the mask coordinate from D65 Rec.2020 relative luminance (Y = 0.2627002 R + 0.6779981 G + 0.0593017 B), using its cube root. In the crossover region this is exactly (L* + 16)/116; the CIE L* pivots are 35 and 70 with a 3 L* half-width. Both CPU and GPU use the same partition of unity and the existing OKLab endpoint fade. The checker is unchanged. The completed CPU bridge capture is reported below.

GPU precision changes: the shader uses explicit ordered multiply/add matrix products and the existing validated SPIR-V NoContraction builder, with the ordinary WGSL fallback. CPU and GPU apply a compensated Newton correction to the cube-root approximation, using explicit fused multiply-add to calculate the residual. CPU tests 6/6 and offline WGSL validation pass.

- Tiny RTX 4090 Vulkan: identity exact, 5.248 us GPU; active 3.5762787e-7, 12.832 us GPU, longest wait 224.6 us.
- Fit 1600x1066: **PASS**, maximum 1.5497208e-6 at lane 6041794, GPU sum 1.414176 ms, isolated end-to-end wall 81.7082 ms, longest submit wait 0.722 ms.
- Full 5976x3984: **FAIL**, maximum 3.6385655e-4 at lane 70504506, GPU sum 8.878656 ms, isolated end-to-end wall 493.8015 ms, longest submit wait 0.4452 ms. Input [0.30757135, 0.3254801, 0.39838764, 0], CPU blue 0.45256674, GPU blue 0.4522029. No device fault or TDR; GPU submissions stop at this numerical gate. Persistent graph and active-grade routing remain unverified. The 8.879 ms stage is about 2.03 times faster than the recorded 18 ms full-resolution colorbalancergb OpenCL stage, but the isolated end-to-end result includes per-tile transfer, wait, readback, and pipeline creation and is substantially larger. No comparable OpenCL wall measurement is available.

The residual reduction at Fit is consistent with eliminating matrix contraction and cube-root approximation differences, with both changes applied together, so their individual contribution is not established. The new full-resolution worst pixel has double-precision OKLab hue 264.2143618 degrees and chroma 0.025599, just above the blue fold. The wheel knots at 231.5 to 240.0 degrees occupy only 3.4e-8 OKLab hue degrees, while the surrounding slope is also steep. This makes f32 hue extraction and inverse interpolation near the fold a particularly sensitive remaining source. It is not proof of the exact GPU operation involved.

### Ramp display precision diagnostic

The same Fit 384 bridge renders were measured both through the unchanged 8-bit display LUT and through float linear sRGB after the same Rec.2020-to-sRGB matrix and display clamp. The float RGB is equivalent to a continuous encoded sRGB round trip without the 4096-step LUT or byte quantization. Each capture uses the same spatial samples and CIE L* band rules. No checker or gate was modified.

- [8-bit ramp](P5-14-calibration/cie-ramp-8bit.csv): 27/360 direction misses, worst 20.95 degrees, 0/72 nonmonotonic; six leakage ratios pass.
- [Float ramp](P5-14-calibration/cie-ramp-float.csv): **PASS**, 0/360 direction misses, worst 1.77 degrees, 0/72 nonmonotonic; six leakage ratios pass (S->M 0.020308, S->H 0, M->S 0.008043, M->H 0.020657, H->S 0, H->M 0.021586).

The float diagnostic passes and supports display quantization as the cause of the small-radius ramp failures. The unchanged 8-bit gate still fails; its disposition is the owner's decision.

Additional offline diagnosis after the full-resolution numerical gate: lx-chroma's forward hue uses 180 divided by f32 PI, giving 57.2957763671875; the shader had used 57.295780181884766 (rounded mathematical 180/pi). This is a concrete arithmetic mismatch. With ordered f32 matrix operations and correctly rounded cube roots, the full-resolution failing pixel has estimated hue 264.21417236328125 on the CPU. Adjacent representable hues 264.214141845703125 and 264.21417236328125 map to wheel 231.49747 and 240.50013 degrees, respectively. A one-ULP disagreement at this fold can cause a nine-degree wheel displacement error. The forward shader multiplier has been corrected to the exact lx-chroma multiplier. This follow-up shader correction has not been hardware tested because submissions stopped at the failed full gate.

The added CIE crossover regression (32/35/38 and 67/70/73 L*) and all six existing native tests pass. Offline WGSL validation passes after the multiplier correction. A two-pixel probe reproducing both earlier worst pixels at the unchanged 1e-5 ceiling is a suitable bounded resumption; the attempted edit of the existing GPU test file was denied by the filesystem, so the test was not added.

Offline reproduction isolates the full-resolution residual to the forward hue crossing the blue fold: with the failing pixel's f32 Lab and the same midtone tint, evaluate the two adjacent representable hues. At 264.214141845703125 degrees (wheel 231.49747143), the target chroma is 0.04298484585 and predicted output blue is 0.45220283236. At 264.21417236328125 degrees (wheel 240.50013474), the target chroma is 0.04309884195 and predicted output blue is 0.45256675187. These reproduce the GPU and CPU observed blues within 7e-8 and 1.2e-8, respectively. The inverse hue in both cases is in the flat fold; the discrepancy arises from different wheel-plane chroma after adding the tint. This confirms the full-resolution failure mechanism and distinguishes it from gamut search error. The forward degree-scale correction addresses one known source of a one-ULP hue mismatch; the GPU atan2 and matrix/cube-root rounding still need hardware verification.

For the earlier Fit worst pixel, an offline f32 ordered-matrix/cube-root reconstruction gives CPU blue 0.337700447 (observed 0.33770037). Perturbing the three rounded LMS roots by (-1, +1, +1) ULP changes the input hue from 142.5966034 to 142.5985107 degrees and the wheel from 121.8166346 to 121.8572718 degrees, predicting blue 0.337712896 (observed GPU 0.33771265). This establishes that one-ULP root differences can account for the old Fit residual to within 2.5e-7; the exact root perturbations on the old GPU shader were not captured. The compensated root and explicit matrix ordering together eliminate this large Fit residual in the measured fixture.

### Complete held-out capture with CIE masks

The headless CPU bridge sweep completed in 554.31 seconds, 8,640 rows (seven photos plus ramp; Z8 produced no capture). All eight original RAW and eight staged copy hashes match before and after. [CIE-mask holdout](P5-14-calibration/cie-holdout.csv), SHA-256 11DE8E281D46AAB79BEC20F9905F7017F8C27CC694951F3BFDB50AAF604CC83C. The unchanged checker returns 1 for direction: 27/360 ramp misses (20.95 degrees worst) and 1/2,400 photo misses (D850, 10.57 degrees worst). All 552 measurable radius series are monotonic. **All 44 measurable leakage ratios are <= 0.25**, maximum D780 M->H 0.092880. Z9 M->H is 0.054925. D850 has no highlight samples.

All 44 ratios, in order S->M, S->H, M->S, M->H, H->S, H->M (undefined where no band exists):

- ramp: 0.021435, 0.000000, 0.008921, 0.021474, 0.000000, 0.023518.
- D750: 0.022984, 0.000000, 0.001256, 0.047846, 0.000000, 0.004979.
- D780: 0.022013, 0.000000, 0.030276, 0.092880, 0.000000, 0.006222.
- D850: 0.002219, undefined, 0.000799, undefined, undefined, undefined.
- Z 5: 0.015965, 0.000000, 0.012438, 0.046231, 0.000000, 0.011244.
- Z 6 2: 0.032194, 0.000000, 0.051891, 0.023221, 0.000000, 0.006208.
- Z 9: 0.021928, 0.000000, 0.009554, 0.054925, 0.000000, 0.004675.
- Z f: 0.022188, 0.000000, 0.019500, 0.008881, 0.000000, 0.005678.

The capture was run with LX_GPU=off, CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1, and cargo offline. No git commands were used. Existing runtime and fixture junctions in the grade workspace were used for read-only runtime/fixture access; all outputs and caches are under the grade workspace. Exact colorbalancergb code and the checker are unchanged.

Final offline release regression: lx-grade 7 passed; lx-app 21 passed, 1 existing ignored; lx-semantic 13 passed; WGSL Naga validation passed. All 16 RAW hashes still match after the regression run. The final shader differs from the measured Fit/full shader by the forward-degree multiplier correction alone. No further GPU submissions occurred after the full-resolution numerical failure.

## Continuation: blue-fold hardware gate and resident latency

Fresh offline release build under target/p514-continue (previous target lock denied). RTX 4090 Vulkan tiny passed: identity exact, 5.12 us GPU; active 3.5762787e-7, 13.216 us GPU, longest wait 0.9722 ms. Fit follows. Ramp gates remain 27/360 8-bit and 0/360 float; photos 1/2400, leakage 44/44.

Fit 1600x1066 PASS: max abs 1.6093254e-6 at lane 5612862, GPU 1.403328 ms, isolated wall 75.2854 ms, longest wait 0.7725 ms. Full follows.

Full 5976x3984 PASS: max abs 1.9073486e-6 at lane 79839170, GPU 9.946624 ms, isolated wall 501.3867 ms, longest wait 0.5353 ms. Blue-fold multiplier fix clears the unchanged 1e-5 gate at all resolutions.

Persistent tiny graph gate passed, including reset and one upload. Instrumented isolated probe (LX_GRADE_GPU_PROFILE=1) reproduced parity at tiny, Fit and full. Fit wall 71.781 ms: setup 33.492, upload preparation 3.087, CPU encode 2.427, submit/wait 12.591 (includes GPU 0.539), timestamp map 0.478, readback/copy 19.504 ms. Full wall 416.027 ms: setup 35.323, upload preparation 32.210, CPU encode 27.119, submit/wait 120.107 (includes GPU 6.894), timestamp map 5.698, readback/copy 194.063 ms. These are host elapsed categories; actual transfer execution overlaps submission and readback waits. GPU stage timing varies with run.

Resident graph baseline (synthetic input, five wheel changes, one image upload, no pixel readback during timed edits): Fit ready 10.534-12.773 ms, median 11.112 ms; grade GPU 0.453-0.476 ms. Full ready 168.290-332.894 ms, median 176.638 ms; grade GPU 8.434-8.660 ms. Retained the tail ping while Live grade is active, expanded bounded submissions to at most 131,072 pixels (eight prior tiles; 100 ms safety limit retained), and removed duplicate device waits before timestamp maps. rustc crashed twice (illegal instruction, stack buffer overrun); second retry succeeded. Tiny persistent display/reset gate passed. Repeated resident benchmark: Fit ready 1.555-3.086 ms, median 1.609 ms; grade GPU 0.111-0.114 ms, total GPU 0.135-0.153 ms. Full ready 16.813-25.881 ms, median 17.668 ms; grade GPU 1.660-1.664 ms, total GPU 2.950-2.995 ms. These are set_grade-to-GPU-display-buffer-ready timings, with timestamp readbacks only. They are not app presentation timings. The app currently uses Slint CPU SharedPixelBuffer frames and the GPU core creates its own headless device; zero-copy image presentation requires a renderer/device-sharing path.

Resident correctness test now checks the last frame against CPU display encoding at the pre-existing per-byte tolerance of one, outside the measured edits. Passed tiny, Fit and full. Cached the grade bind group along with the tail allocation, restricted mapper/display parameter uploads to their own parameters (no unrelated sharpening/color LUT uploads). Tiny original graph gate and resident correctness still pass at all three sizes. Final five-edit run: Fit 1.403-3.299 ms ready, median 1.487 ms, grade GPU 0.110-0.114 ms; full 18.603-32.440 ms ready, median 19.847 ms, grade GPU 1.675-1.677 ms. Run-to-run variation is visible, especially first edits. Active grade holds the tail ping (one padded RGBA32F plane) until grade reset. The graph still replays the final mapper, and uses short blocking waits for bounded submissions and timestamp measurements. It does not perform per-edit image upload/readback. Slint 1.19.1's available GPU image interop is wgpu 29/30; the pipeline is wgpu 24 and the current application's offscreen backend is software. Sharing textures requires a compatible device/rendering integration, plus a GPU-backed Frame representation and qualification of the native grade route. A separate headless app baseline is being built to measure the current Live-wheel callback through software presentation.

Headless app baseline on a staged D750 RAW (LX_GPU=off), actual Live-wheel drag callback to software full-window repaint: 1217x814 preview, five frame-ready times 289.747/288.923/282.200/299.789/300.276 ms, median 289.747 ms; presented in 299.128/296.307/291.870/308.833/308.270 ms, median 299.128 ms. Staged RAW SHA-256 remained identical. The bridge route dominates the actual current experience. Resident graph timing cannot stand in for that presentation test. GPU device/renderer sharing is necessary to meet the owner's zero-copy presentation requirement.

Experiment: bounded eight in-flight 131,072-pixel submissions, with one timestamp read per group. Tiny, Fit, full parity passed. Fit median 3.724 ms, grade GPU 0.302-0.306 ms; full median 23.248 ms, grade GPU 2.639-2.671 ms. GPU mapper/display timings also rose during this run, so a causal slowdown from the batching itself is not established. Submission overhead remained significant; evaluating a larger still-bounded single-band dispatch next.

Final graph submission strategy: single short bands of up to 524,288 pixels (32 former tiles), one synchronization per band, the unchanged 100 ms safety guard. Isolated numeric gates continue to use the original 16,384-pixel tiles. Tiny graph/reset and synthetic resident display parity passed at tiny, Fit and full. Fit median 1.337 ms (1.090-4.605), grade GPU 0.124-0.129 ms. Full median 14.235 ms (12.939-25.553), grade GPU 1.316-1.334 ms. Against the original synthetic resident graph medians, this is roughly 8.3x faster at Fit and 12.4x at full. The first full edit still takes 25.6 ms. A comparable resident run with the existing filmic input fixture follows.

524,288-pixel band strategy on the representative Leica pre-Filmic fixture (one upload, five shadow hue edits): tiny, Fit and full display parity passed. Fit ready 1.454-8.473 ms, median 3.716 ms, grade GPU 0.286-0.307 ms. Full ready 10.688-19.209 ms, median 17.223 ms, grade GPU 1.213-1.919 ms. Testing a final 1,048,576-pixel upper bound, still with the same 100 ms guard and tiny-before-large sequence.

Retained final 1,048,576-pixel graph band cap after tiny original persistent graph and tiny/Fit/full fixture-resident parity all passed. Fit ready 0.843-4.895 ms, median 0.909 ms; grade GPU 0.176-0.192 ms, median 0.180 ms; total GPU 0.214-0.286 ms. Full ready 7.271-19.321 ms, median 11.489 ms; grade GPU 1.261-1.303 ms, median 1.271 ms; total GPU 2.539-3.448 ms. The fixture-resident drag changes one shadow handle at radius 0.5, whereas the isolated parity measurement applies three active handles. Measured graph timing includes CPU command encoding and synchronization until the GPU display buffer is ready. No image transfer or pixel readback is in the timed interval (there is a timestamp readback); final 8-bit parity is checked separately at the unchanged one-byte tolerance. Full resolution still has variability (first edit 19.3 ms).

Remaining app gate: no shared GPU texture reaches the Slint frame today, so the 16 ms actual input-to-present target is unverified and the current software/bridge baseline fails it. The next integration needs the same compatible wgpu device for processing and rendering (existing pipe wgpu 24, Slint WGPU image interop 29/30), GPU texture-backed Frame delivery from the qualified native grade route, and offscreen GPU presentation timing through the real wheel callback. The CPU SharedPixelBuffer presentation path continues to read/encode CPU pixels. No active wheel GPU route was enabled with per-frame pixel readback. No tests or numerical thresholds were weakened, exact colorbalancergb sources and shader untouched, RAW original never written, and all GPU probes were headless and ordered tiny/Fit/full with bounded dispatches. Ramp original 27/360 and float 0/360, photo 1/2400, leakage 44/44 gates retained.

Final headless app bridge baseline with explicit Fit overrides (same staged D750, five actual Live-wheel callbacks, hash checks passed). 1600x1069: frame ready median 341.485 ms, software presentation median 350.786 ms (332.862-354.412). Full 6016x4021: frame ready median 2.173833 s, software presentation median 2.180366 s (2.129813-2.412601). This is the existing app's CPU route with LX_GPU=off, so it quantifies the current bottleneck independently of the resident GPU measurements. Offline release regressions: lx-grade 7/7, GPU plan 3/3, Naga shader validation passed. All current GPU graph and CPU display verification probes passed, with no device faults. No git commands were used.

## App integration continuation (2026-12-19)

Active Live grade now enters the resident `GpuPipe` and its existing display encoder. The existing exposure/sigmoid split is qualified at grade identity using its original display gate. For histories that cannot use this split (including the pinned D750 in `gpu_hybrid.rs`), the bridge renders the upstream image once into its existing float linear Rec.2020 output format. The app uploads it at the post-sigmoid checkpoint and runs the same native GPU grade and display suffix. The cached checkpoint is keyed by Fit geometry, mapper, upstream native parameters and required modules. Live grade changes alone reuse the upload and skip the bridge history/tap calls. The bridge preview uses early downscaling and disables finalscale, so the checkpoint has the displayed geometry. Actual RAW integration parity through colorout remains to be verified. Inspectors, instruments and masks evaluate the active grade lazily from the corresponding linear checkpoint. Identity frames preserve the existing preview routing; active-grade CPU processing is retained for no adapter or explicit `LX_GPU=off`. A GPU runtime error stops subsequent GPU submissions.

RGBA8 readback now copies directly into the Slint `SharedPixelBuffer`, with a reusable MAP_READ staging allocation for the current frame size. This removes the intermediate full-frame RGBA8 vector and repeated staging allocations. The GPU frame fingerprint uses the standard byte-slice hasher. The offscreen benchmark repaints the existing window buffer without exporting a second RGB screenshot. There is no wgpu or Slint dependency upgrade. `FrameInfo` records graph wall time, summed GPU timestamps, native grade timestamp, readback plus pixel-buffer creation, hash and worker render time; the controller records Slint image handoff and UI handling. The existing `live_wheel_presentation_baseline` benchmark logs these fields and, with `LX_GRADE_BENCH_GPU=1`, requires the actual GPU path and stable upload count after warm-up.

On the RTX 4090 Vulkan adapter, the new mapped-checkpoint regression passed at 8x8, 1600x1069, and 6016x4021 with one upload, grade identity/active/reset and the unchanged per-byte display tolerance of one. The existing tiny persistent grade graph also passed. The synthetic mapped-checkpoint timing isolates GPU graph plus RGBA8 readback, without the app worker queue or Slint. At Fit the two active radii took 3.861/1.616 ms graph ready and 1.529/1.879 ms direct readback with cached staging. At full they took 15.123/7.177 ms graph ready and 23.244/25.761 ms readback. The earlier non-reused staging readings were 6.268/7.552 ms at Fit and 32.390/32.894 ms full. Run-to-run GPU timing varies, so these paired runs are observational. Full-resolution first checkpoint upload/identity dispatch took 114.411 ms before its 29.423 ms readback. No device faults occurred.

The offscreen RAW callback measurement and the full fixture-backed suites are blocked by the owner's checkout exclusions. `luminexis/runtime/darktable` and `ports/fixtures` point to `C:\Dev\LUMINEXIS`; several existing pipe tests also use that checkout directly. Those paths were not followed. The Leica RAW path in `lx-pipe/tests/live.rs` does not exist, while the Nikon D750 staged corpus file is available locally. A separate runtime and permitted fixture tree are needed for the remaining actual RAW app callback and suite runs. No original RAW was read or written in this continuation.

Offline release compile of both complete test suites succeeded. Independently runnable tests passed: lx-app library 22 (one existing ignored, one runtime-dependent filtered), lx-pipe library 21, filmic synthetic integration 2, GPU twin synthetic integration 7, and the explicit grade graph gates described above. The app settings test initially failed because the existing default target data directory denied writes; with `LX_DATA` set to the new workspace-owned target test directory it passed unchanged. Runtime/fixture-dependent integration tests, including `live.rs`, were not executed. All cargo commands were offline, GPU tests were headless and sequential with tiny before Fit/full, and the requested environment limits were retained. No git commands or tolerance changes.

The deferred shared-device/zero-copy Slint work would remove the 6.84 MB Fit or 96.76 MB full RGBA8 transfer per frame, its GPU-to-host synchronization, staging allocation and CPU pixel-buffer copy. It would also allow GPU-backed image delivery instead of the current CPU image handoff and software canvas repaint. The measured cached-stage readback above is the directly attributable remaining transfer cost; the actual input-to-present latency still requires the permitted runtime and a real Live-wheel callback run.

### Fixture-free Slint presentation and final optimization

The new `mapped_gpu_software_presentation` headless app test drives the actual `Hybrid::render_mapped` frame construction and an actual Slint canvas image setter and software repaint with synthetic linear Rec.2020 input. It deliberately performs no engine load and therefore measures the resident grade request through the offscreen canvas without the controller callback, worker queue, polling, or controller instrument refresh. Tiny, Fit and full all completed without GPU faults. The first run (one cold plus five warm hue changes) gave warm median presentation 11.117 ms Fit and 73.123 ms full. Full fingerprint time was 16.256 ms median; readback plus prefilled pixel buffer was 39.213 ms median.

The final path constructs the `SharedPixelBuffer` directly from the mapped bytes with `clone_from_slice` (no zero-filled intermediate buffer) and computes a fixed-block fingerprint using the existing `lx-par` pool, honoring `LX_THREADS`. The fingerprint is independent of pool width. Final five warm synthetic edits (first cold presentation excluded):

- Fit 1600x1069: total median **8.190 ms**, range 7.457–11.364; graph ready 2.166 ms median, total GPU timestamp 0.960 ms, grade timestamp 0.186 ms, readback and pixel buffer 2.058 ms, fingerprint 1.001 ms, image setter 1.2 us, software whole-window repaint 3.217 ms.
- Full 6016x4021: total median **40.141 ms**, range 39.617–43.986; graph ready 5.699 ms median, total GPU timestamp 2.243 ms, grade timestamp 0.913 ms, readback and pixel buffer 25.118 ms, fingerprint 2.390 ms, image setter 3.0 us, software whole-window repaint 7.749 ms.
- Cold synthetic first frame: 36.039 ms Fit, 245.806 ms full, with GPU upload completion and first software paint included. GPU timing varied substantially across runs, including a slow final full mapped-checkpoint gate (54.934–71.067 ms graph ready for active radii) that still passed parity. The above component medians are calculated independently and do not sum exactly to the total median.

The directly measured full-resolution readback and CPU pixel-buffer handoff (25.118 ms median) account for roughly 63% of the final synthetic presentation median. A shared GPU texture would also avoid the 2.390 ms per-frame CPU fingerprint scan if its consumer uses a GPU-compatible revision/content identity, and remove the need for software canvas painting of the photograph. GPU processing and UI work would still be required. The real wheel-callback input-to-present measurement and RAW app verification remain blocked as described above. The final complete test-suite compile succeeded, mapped display parity reran successfully at tiny/Fit/full, the offscreen synthetic presentation test passed at all three sizes, and the app library rerun passed 22 (two ignored, one runtime-dependent filtered). No GPU fault, test tolerance change, or forbidden checkout access.
