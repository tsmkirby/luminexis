# P5-13 result

Implementation and verification are in progress. The 2026-12-15 owner amendment governs the design, and the 2026-12-19 owner decision establishes the 1e-5 GPU ceiling. The fresh holdout is complete. Radius monotonicity passes; ramp and photo direction, photo leakage, and Fit GPU parity remain open. Full-resolution GPU testing is suspended at the Fit numerical gate.

## Source dossier

- The pinned darktable `src/iop/colorbalancergb.c:48–50,1129–1167` commits wheel hue and chroma in Filmlight Ych, with a conventional −30° offset. Global grading is an offset, shadows and highlights are slopes, and midtones are reciprocal channel powers. The Y-only midtone power is independent.
- `colorbalancergb.c:551–577,689–702,729–761` computes the masks from scene Y, blends slopes, evaluates signed powers and returns to Yrg for the separate luminance and contrast operations. The stock midtone mask is used for saturation, chroma and brilliance. The stock midtone channel power itself is global.
- `colorbalancergb.c:766–907` applies the JzAzBz or darktable UCS 22 saturation and gamut path. `docs/ports/colorbalancergb.md` records the helper calls, work-profile matrices, numeric ordering, LUTs and GPU differences used by the existing port and twin.
- The P5-04b native holdout showed 92/360 ramp misses, 454/2,400 photo misses and large cross-zone displacement. The amendment calls for changing the wheel hue and gain calibration and restricting the grading slopes and power to their tonal zones. The stock saturation masks remain the reference for the existing saturation, chroma and brilliance controls.

The interrupted run left an investigation log. There was no `lx-grade` crate or P5-13 result file in the workspace at the start of this run.

## Resumed worktree
The restored WIP was based on an older port. The CPU colour and math helpers and the stock pixel/commit path have now been re-forked from the current P4-62 port in this worktree. Stock parity is checked separately from the Live zero-handle bypass. The original stock port is untouched. The restored profile is a provisional fit to the native ramp 0.1-chroma ring, pending measurements in the new operator.

### Lever evidence from the native training ring
The existing P5-04 CSV contains 24 ramp directions per zone at native C=0.1. Inverting the measured wheel-plane angle against native H-30 degrees gives the following training diagnostics. These are deliberately labelled training evidence, not new Live holdout results.

- Hue only: stock wheel direction RMS error S/M/H = 26.49/21.74/26.48 degrees (max 50.47/46.84/48.32). The restored six-harmonic inverse correction reduces the native-angle fit RMS to 2.67/1.94/2.55 degrees (max 5.36/5.50/5.10). The inverse residual measures the native setting predicted by the analysis fit, not a newly rendered output.
- Chroma gain: on that same ring, measured response ranges S 0.01488-0.03244, M 0.09039-0.13070, H 0.03159-0.07934 OKLab units. Inverse log-gain fit targets 0.035 at full radius under linearized response; applying it to the recorded training slopes yields S 0.03266-0.03851, M 0.03393-0.03647, H 0.03086-0.04315. A fresh nonlinear sweep is required.
- Masks: native C=0.1 peak displacement for S handle by S/M/H is (0.03244, 0.01972, 0.00071), M (0.10979, 0.13070, 0.05834), H (0.00764, 0.06075, 0.07934). The restored narrow scene-Y crossovers are provisionally 0.37/0.67 in Y^0.41012 with half-width 0.035. Shadow and highlight are disjoint and midtone is their complement. Proposed display leakage gate: each off-zone maximum no more than 25% of the handle's peak on-zone magnitude on that same image (report empty zones separately). Scene-space masks themselves sum to one within one f32 epsilon; that test passed. Display leakage is still unmeasured for Live.

### Verification so far
- Offline workspace cargo check passed after restoring the incomplete GPU stage initializer. The Live shader is now a separate fork; the pre-existing WIP extensions to the stock shader parameter layout were removed. Live GPU eval packs its own parameters and LUT and submits tiles of at most 16,384 pixels, waiting after each one.
- CPU stock-fork synthetic regression passed bit-for-bit versus the current exact port for default and edited parameters, both saturation formulas (2,048 RGBA pixels per case). The Live zero-handle bypass passed including signed zero, negative values and a NaN payload. Existing 11 semantic unit tests passed.
- The git-ignored pinned runtime and internal darktable build/install are absent in this worktree. No RAWs have been read. A separate staged runtime is required for the real-pipe sweep and existing bridge/app integration tests. The other agent's worktree is off limits.

- WGSL parsed and validated with Naga without opening a device; the only shader loop has a fixed four-iteration bound. The explicit GPU probe used 64 pixels, NVIDIA RTX 4090 Vulkan. Identity maximum absolute error 0, active-grade max absolute error 2.682209e-6 (FAIL, tolerance 1e-6). The tiny probe completed normally; the numerical assertion failed. Following the owner's stop-on-fault safety instruction, no larger submissions or subsequent GPU tests were attempted. Fit/full speed is unmeasured and cannot yet be compared with the 18 ms OpenCL baseline.

### Resumption instructions and current status
The dependency-free profile fitter reproduces profile_v1.in exactly from the checked-in CSV with the required MSYS2 Python. The headless sweep now independently selects cumulative calibration steps (stock, hue, gain, v1) and can select the training grid (0/15/.../345 degrees); omitting the training flag uses the existing held-out 7.5/22.5/.../352.5 degrees and five radii. Use separate LX_DATA directories for each capture. The stock-measurement handles regression matches the exact port's native parameter commit/output bit-for-bit. The v1 profile remains provisional until rerendered and refined.

From this worktree root, once an independent pinned runtime with the ContinueWithOutput bridge support is staged:

    $env:LX_QUIET_CRASH = '1'
    $env:CARGO_TARGET_DIR = "$PWD\luminexis\target"
    $env:LX_RUNTIME = "$PWD\luminexis\runtime\darktable"
    $env:LX_CALIBRATION_LIVE = '1'
    $env:LX_CALIBRATION_RAMP_ONLY = '1'
    $env:LX_CALIBRATION_TRAINING = '1'
    foreach ($step in 'stock','hue','gain','v1') {
        $env:LX_CALIBRATION_STEP = $step
        $env:LX_DATA = "$PWD\luminexis\target\grade-training-$step"
        cargo test --offline --manifest-path luminexis/Cargo.toml --release -p lx-app --lib calibration_sweep -- --ignored --nocapture
    }
    Remove-Item Env:LX_CALIBRATION_RAMP_ONLY, Env:LX_CALIBRATION_TRAINING
    $env:LX_CALIBRATION_STEP = 'v1'
    $env:LX_DATA = "$PWD\luminexis\target\grade-holdout"
    cargo test --offline --manifest-path luminexis/Cargo.toml --release -p lx-app --lib calibration_sweep -- --ignored --nocapture
    & C:/msys64/ucrt64/bin/python.exe tools/chroma_oracle/wheel_response.py --leakage-bound 0.25 "$env:LX_DATA/wheel-calibration/live.csv"

Recheck RAW SHA-256 before and after the corpus run, including if the render aborts. The direction/monotonicity checker and leakage gate must be applied to all measurable held-out samples. The supplied training profile needs refitting against the narrower masks because stock-ring response is only an initial estimate.

The offline workspace check and all-workspace test compilation passed. Runtime-independent results: four grade unit tests (three also ran in both LX_THREADS modes before adding the stock-handle test), twelve semantic unit tests, twelve semantic integration tests, twenty app unit tests, six chroma tests, and offline shader validation. Existing ignored tests were left intact. Runtime-dependent bridge/app/corpus tests remain unrun, and subsequent GPU tests are suspended after the failed tiny gate. No test tolerance was changed.

The restored WIP had already routed the UI and advice to Live grading. The native wheel solve and original independent native advice tint route are active again, with separate versioned Live state reserved for the measurement tap. The UI's native wheel uses the available baseline display context. The later wiring task must switch Live handles and advice to the verified lx-grade profile, insert the stage in the persistent GPU graph after stock colorbalancergb and before the tone mapper, preserve imported native grades, verify rendered advice refits and Preview/Apply/Undo, then update CONTROLS.md, V2-DESIGN.md and screenshots. The GPU numerical gate, real-pipe direction, monotonicity, leakage and performance gates are open.

- The profile artifact now contains the crossover defaults alongside the hue and gain coefficients. The existing holdout checker accepts an opt-in `--leakage-bound 0.25` argument without changing the prior direction/monotonicity checks. A synthetic capture with exact directions and monotonic radius but 30% leakage passed the legacy checker and failed the new bound as intended. The final workspace test compilation succeeded again. No git commands, GUI windows, or RAW reads were used.

## Continuation (2026-12-19)

The owner-approved GPU ceiling is now 1e-5 maximum absolute error. The earlier 2.682209e-6 active-grade probe is inside this ceiling; the discrepancy originates in GPU rounding of pow and colour-space conversions in the inherited colorbalancergb maths. A fresh probe is still required before larger dispatches. The pinned runtime and fixtures are now available as read-only junctions. Fresh headless release training measurements have been started using the provisional v1 profile and the original Nikon corpus location; the training/holdout results below will be based on newly rendered output.

### Fresh ramp training and calibration

All four cumulative training sweeps completed through the bridge at Fit 384 with 360 settings and 1,080 zone rows each. Each checked the eight Nikon RAW SHA-256 values before and after. Captures are in `luminexis/target/grade-training-{stock,hue,gain,v1}/wheel-calibration/live.csv`. The following numbers are direction misses above 5 degrees on the 120 training settings per zone, followed by the full-radius response magnitude range in OKLab units.

- Stock: S 102, M 108, H 101. Full-radius ranges S 0.000015–0.135187, M 0.000035–0.286993, H 0.000067–0.278503. Decreasing series S/M/H 11/24/13.
- Hue only: S 60, M 80, H 62. Full-radius ranges S 0.000015–0.173366, M 0.000035–0.286826, H 0.000067–0.283041. Decreasing series 11/24/12.
- Hue and gain: S 31, M 41, H 20. Full-radius ranges S 0.028814–0.040981, M 0.035802–0.047460, H 0.031980–0.037296. All series monotonic.
- Provisional v1 (also applying partition masks): S 32, M 42, H 18. Full-radius ranges S 0.035281–0.047352, M 0.033851–0.045091, H 0.027560–0.031815. All series monotonic. Peaks S handle (0.047352, 0.000052, 0), M (0.004928, 0.045091, 0.000032), H (0, 0.004671, 0.031815). The original gain-only peaks were S (0.040981, 0.025445, 0.000871), M (0.040154, 0.047460, 0.015295), H (0.005431, 0.036840, 0.037296).

The first direct wheel-angle refit reduced training misses from 92 to 65 but worsened angular peaks, especially near the highly compressed green and blue sectors of ChromaScope's wheel. The next fits therefore use the existing `lx_chroma::wheel::wheel_to_oklab` conversion, with the inverse measured native angle and log-gain correction modeled in OKLab hue with six Fourier harmonics and quadratic radius dependence. This adds radius dependence because the slope/power response is nonlinear even within the narrower masks. The target remains 0.035 at full radius. No photo or held-out direction was used in these fits. The dependency-free fitter reads the existing wheel-map fixture to do the same conversion during fitting; each fit used 120 ramp samples per zone. The first analytic fit had 32/360 training misses, the second 25/360. Second analytic training full-radius ranges S 0.034749–0.035982, M 0.034636–0.035535, H 0.034586–0.035597, all series monotonic. The 0.37/0.67 pivots and 0.035 half width are retained on the evidence of the ramp leakage bound.

Reproduce the second analytic coefficients using `fit_profile.py --live` with the provisional v1 training CSV and `luminexis/target/profile-native.in`, then rerun training and apply the same fitter to `grade-training-analytic1/wheel-calibration/live.csv` using `profile-analytic1.in`. The latter artifact is the first analytic fit preserved in target. The result is `profile_v1.in`.

### Held-out ramp (second analytic profile)

18/360 misses (worst 15.79 degrees), 0/72 nonmonotonic series, no clamping or empty zones. Direction gate remains open. S handle peak S/M/H = (0.036406, 0.000041, 0), leakage ratios 0.001136/0; M (0.004001, 0.035264, 0.000032), ratios 0.113459/0.000920; H (0, 0.005578, 0.036536), ratios 0/0.152678. Every measurable ramp leakage ratio passes 0.25. Original photo RAWs have been hashed and copied into the workspace for the holdout; the independent after-hash will run even if the render fails.

### GPU safety probe and Fit gate (second analytic profile)

The separate Live shader passed offline Naga validation. Its only shader loop retains the fixed four-iteration bound. The tiled evaluator now uses 128×128 pixels for each complete tile (16,384 maximum), waits for each dispatch and readback, and records GPU timestamps and the longest submission wait. It rejects a timestamped tile of 100 ms or more. No change was made to the exact stock module or twin.

- RTX 4090, Vulkan, timestamps enabled, real hardware. 8×8 zero-handle probe: exactly 0 max abs, 9.088 µs GPU, longest submission wait 7.008 ms. Active 120°/240°/30° handles, all r=0.5: max abs 2.0861626e-6, 10.976 µs GPU, 0.848 ms longest wait. PASS under the owner-approved 1e-5 ceiling.
- Fit 1600×1066 nearest-sampled from the read-only 5976×3984 Leica M10 Rec.2020 pre-Filmic fixture: max abs **1.4483929e-5**, FAIL. Worst lane 6231601, RGBA input (0.98828757, 0.9837985, 0.35056093, 0), CPU 0.9837985, GPU 0.983784. Summed GPU stage 1.112256 ms (16.2× faster than the 18 ms OpenCL full-resolution reference, with different resolution); total isolated eval including transfers, waits and setup 204.0512 ms; longest dispatch submission wait 11.9317 ms. No device fault or TDR occurred.
- The CPU fork uses the P4-62 rounding/association transcription (e.g. LMS normalization uses a reciprocal followed by multiply, and Yrg blue is `1 - (r + g)`); the inherited shader conversions use direct division, `1 - r - g`, and GPU pow/rounding. Near the neutral-protection fade endpoint these differences can be amplified when tiny grading changes enter the perceptual/gamut round trip. The exact worst-lane intermediate divergence has not been isolated; the recorded error exceeds the owner ceiling and is retained as a failing gate.
- Following the stop-on-fault instruction, no full-resolution or subsequent GPU runs were attempted after the failed numerical Fit gate. Full-resolution timing and parity remain open. GPU logs: `luminexis/target/grade-gpu-{validation,tiny,fit}.log`.

A CPU-only regression isolated the worst Fit input at scene Y=0.9999845: `smoothstep(0.7, 1.0, Y)` rounds to exactly 1.0 in the f32 CPU implementation, making the chroma fade exactly zero and returning the input bit-for-bit. The GPU's recorded output differs despite the near-white protection. This identifies an amplified endpoint-rounding sensitivity in addition to the routine pow/conversion residuals. The GPU intermediate values cannot be inspected without a new GPU submission, so the exact GPU arithmetic causing the branch divergence remains unverified. The regression `bright_pixel_at_neutral_fade_rounds_to_identity` passes on CPU and captures this case for the next twin repair.

### CPU regression checks

The offline release suites passed: app 21 tests (including the previously blocked real-bridge mapper-chain test), grade 4, semantic 12 unit and 12 pure integration tests, 5 real-engine semantic integration tests, and chroma 6 integration tests. The two previously ignored chroma tests and the ignored calibration sweep were retained. All five grade tests including the new CPU-only near-white regression passed in both LX_THREADS modes. Workspace release `cargo check --offline` passed. The 2-step analytic profile regeneration produced the same SHA-256 as the in-use generated artifact, `DB5885D903FAE388D2AA4E15B162815B512C8ED3A7CC25033C5CCBEA04258E35`.

The durable training evidence is copied to `docs/tasks/P5-13-calibration/training-*.csv`. To reproduce the exact current coefficient bytes without the temporary seed artifact, generate a native seed from `docs/tasks/P5-04-wheel-sweep.csv` with `fit_profile.py`, then refit successively from `training-v1.csv` and `training-analytic1.csv` with `--live` and the preceding profile as the fourth argument. Both stages reproduce the saved artifacts byte-for-byte. The fitter rejects any angle/radius grid other than the 24 unshifted training directions and five radii.

The photo response is substantially image-dependent at fixed wheel settings. For example, shadows hue 37.5° at radius 1 yielded signed direction errors +27.51° on D750 and −30.63° on D850 (58.14° spread). A common additive correction of the measured angle cannot put both of these responses inside ±10°. This is evidence that neutral-ramp hue calibration alone is insufficient for the photo gate. The observations apply to the sampled settings; other colorbalancergb parameterizations remain untested. The calibrated profile remains a measured candidate pending this design issue and the GPU gate.

### Complete held-out corpus (second analytic profile)

Fresh real-pipe holdout completed in 586.14 s. `docs/tasks/P5-13-calibration/holdout.csv` contains 8,640 rows (SHA-256 `0564C34BCF7C32EE114D83BF63D085B5E0A83F37099EB6E81EB77123EBFB6D33`). The original checker was run at the unchanged direction limits and `--leakage-bound 0.25`. Its exit status is 1. The bridge capture itself passed. Seven RAWs rendered; Z8 reproduced the existing RawSpeed ByteStream out-of-bounds error on the staged copy. D850 has no baseline highlight-zone samples; the H-handle leakage ratio on D850 is therefore undefined, with an absolute midtone peak of 0.000006.

- Ramp direction: 18/360 outside ±5° (worst 15.79°); 0/72 decreasing radius series. Twelve of the 18 misses occur at r=0.1, where the measured response is approximately 0.0035 OKLab units and the compressed wheel sectors and 8-bit display sampling make the angle sensitive to small chromatic changes.
- Photos direction: **995/2,400 outside ±10°** (worst 54.60°), **0/480 decreasing radius series**. Compared with P5-04b, the maximum error and number of decreasing series improved, while the photo direction misses increased from 454 to 995. The photo direction gate remains failed. No handle settings were marked clamped.
- D750: 136/360, worst 39.96°; D780: 165/360, 34.73°; D850: 125/240, 40.17°; Z5: 145/360, 54.60°; Z6 II: 115/360, 37.92°; Z9: 137/360, 53.16°; Z f: 172/360, 46.89°. All measurable series are monotonic on each photo.

Per-image maximum wheel-plane displacement in S/M/H (OKLab chroma units) for each of the three handles, then off-zone ratios relative to the same handle's on-zone peak:

- Ramp: S (0.036406, 0.000041, 0), M (0.004001, 0.035264, 0.000032), H (0, 0.005578, 0.036536). S→M 0.001136, S→H 0; M→S 0.113459, M→H 0.000920; H→S 0, H→M 0.152678.
- D750: S (0.042149, 0.000015, 0), M (0.000703, 0.039289, 0.000097), H (0, 0.001756, 0.034184). S→M 0.000361, S→H 0; M→S 0.017894, M→H 0.002459; H→S 0, H→M 0.051372.
- D780: S (0.058962, 0.000014, 0), M (0.017553, 0.063652, 0.000126), H (0, 0.002784, 0.078349). S→M 0.000243, S→H 0; M→S **0.275760**, M→H 0.001977; H→S 0, H→M 0.035528.
- D850: S (0.063915, 0, —), M (0.001242, 0.058573, —), H (0, 0.000006, —). S→M 0; M→S 0.021213; H ratios undefined, H zone empty.
- Z5: S (0.054776, 0.000016, 0), M (0.007166, 0.038660, 0.000023), H (0, 0.003470, 0.056807). S→M 0.000283, S→H 0; M→S 0.185357, M→H 0.000599; H→S 0, H→M 0.061076.
- Z6 II: S (0.046124, 0.000009, 0), M (0.017134, 0.044153, 0.000032), H (0, 0.001144, 0.027847). S→M 0.000195, S→H 0; M→S **0.388058**, M→H 0.000733; H→S 0, H→M 0.041100.
- Z9: S (0.048788, 0.000025, 0), M (0.005756, 0.042754, 0.000081), H (0, 0.001422, 0.061358). S→M 0.000502, S→H 0; M→S 0.134630, M→H 0.001885; H→S 0, H→M 0.023172.
- Z f: S (0.066601, 0.000010, 0), M (0.007530, 0.071410, 0.000014), H (0, 0.001280, 0.049532). S→M 0.000144, S→H 0; M→S 0.105444, M→H 0.000192; H→S 0, H→M 0.025832.

44 measurable off-zone ratios were checked across the ramp and photos. Two exceed the proposed 25% bound, both M→S (D780 27.58%, Z6 II 38.81%). Peak photo S→M leakage was 0.0502%, H→M 6.11%, M→H 0.2459%, and S→H/H→S zero. The scene-space partition passes its construction tests and the narrower masks sharply reduce empirical leakage; the full display leakage gate remains failed on the two specimens. The measured photo-dependent direction and leakage failures leave the current profile provisional.

Original and copied RAW hashes matched before and after the fresh holdout, including Z8. Independent original hashes were compared in `luminexis/target/grade-original-raw-{before,after}.csv`. No RAW or fixture originals were modified. Advice and UI wiring remain deferred. No git commands or interactive UI were used. GPU full resolution remains suspended after the Fit numerical fault.

Final offline release workspace test compilation passed (`cargo test --offline --manifest-path luminexis/Cargo.toml --release --workspace --no-run`, exit 0). All five grade unit tests passed in both thread modes. Device-dependent tests beyond the explicitly gated Live tiny and Fit runs remain suspended. The holdout checker failed its existing direction and leakage gates as documented above.
