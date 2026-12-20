# P5-18 — Live wheel restoration

## Design inventory (source inspection before changes)

| Requirement and source | Before (source inspection) | After |
|---|---|---|
| Photo-derived normalized hue/chroma cloud; red at top, clockwise (V2-DESIGN.md:35,136–139; CONTROLS.md:210–220; P5-04-wheel-calibration.md; P5-05-slint-v2-stage2.md:29; P5-05-result.md; README.md:119–122,187; prototype develop-v2.html:605–624) | Cloud wired, P5-16 normalized radius retained | Pass on eight corpus photos; cloud sample counts recorded |
| White dominant hue and amber target sectors; Auto and six selectable relationships with fit percentages (V2-DESIGN.md:82–89; P5-09-harmony-in-rust.md; P5-09-result.md:18; prototype:630–646; README.md:180) | UI wired | Pass: all seven chips, white dominant marker and amber sectors present |
| Amber S/M/H ghosts at exact target positions (V2-DESIGN.md:139; prototype:615–624; P5-09-result.md:18) | Only when verified advice changes grading; mixer-only proposals leave handles unchanged | Pass: three exact destination handles for every verified move, including unchanged destinations for Mixer advice |
| Hover/focus preview and explicit click/Enter apply, undo, no auto-apply (V2-DESIGN.md:35,39,89,139; DEVELOP-UI.md:17,87–88; prototype:654–656; P5-04-result.md:64; README.md:180) | Hover and click wired; keyboard focus does not trigger preview | Pass: real pointer, Tab focus and focus exit, explicit apply, matching preview/apply pixels and undo |
| Keyboard reachable S/M/H, arrow nudging, numeric equivalents in Grading (V2-DESIGN.md:35,39; DEVELOP-UI.md:87; prototype:625–629) | Slint focus scopes and numeric fields wired | Pass: normal drag, arrow nudge and numeric grading value regressions |
| Verified full-Fit score rises at least 0.5 percentage points, protection of grey ramp and sampled skin, cancellation of obsolete work (CONTROLS.md:222–228; P5-04-result.md:64–79,131; P5-04b-wheel-analytic.md; P5-09-result.md; README.md:180) | Bounded full render search, percentage-point floor correct; possible lengthy multi-candidate search | Pass fit/protection/actual-GPU verification; latency target remains open on expensive bridge searches |
| Selective hue/saturation routes to Mixer; missing-node accents/tints route to native lx-grade (P5-09b-advice-routing.md; P5-13-live-wheel-grading-operator.md:35–40; P5-13-result.md; P5-14-native-lx-grade.md:52,75–91; P5-14-result.md (calibration, resident GPU gates); CONTROLS.md:216–228; README.md:171–180) | Routing and wheel-plane vector addition wired; legacy calibration superseded | Pass: corpus Mixer-only and native grade examples; oracle and GPU texture regression |

## Reproduction

The corpus audits use the software offscreen renderer. The separate GPU verification uses an offscreen texture. Corpus inputs are copied to a temporary workspace directory and originals hashed before and after. Build uses one `luminexis/target`, offline, CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1.

### Baseline and first corrected run (normal software Fit, `LX_GPU=off`)

The pre-fix harness ran all four local corpus RAWs through a disposable copy (`CopiedRaw`, SHA-256 checked on drop). All four measured clouds and seven fit chips. The baseline resolved every request, with the D750 and Leica pinned searches often taking several seconds and producing no qualifying recommendation. The D750 Auto score was 99.810%, so its absence of advice was expected. The Z 6 II Auto score was 87.289% and all original candidates failed the protection gates. The score is already in percent (0–100) and the half-point floor is correct.

| Photo | Baseline Auto load-to-resolution | Baseline qualifying selection | First corrected run |
|---|---:|---|---|
| D750 | 653 ms | None across seven selections | Square, 36.539% → 37.379%, native shadow/midtone ghost targets |
| Z 6 II | 1,105 ms | Square, 44.623% → 45.447% after 4.25 s pinned search | Auto, 87.289% → 88.600%, gentler selective hue adjustment |
| Leica M10 | 618 ms | None across seven selections | No qualifying proposal in this run |
| Canon | 286 ms | Complementary, 47.265% → 48.202% after 3.39 s | Complementary, 47.265% → 48.151% |

The first corrected run reached three actual winners, with matching preview and Apply pixel buffers and exact ghost/handle positions. Its long unsuccessful selections motivated further work on the candidate order and avoiding redundant native writes. Logs `luminexis/target/p518-baseline.log`, `p518-fixed.log` preserve the per-selection traces and protection evidence. Pre-fix screenshots are in the baseline audit directory; before, hover and after screenshots for qualifying photos are under `docs/readme/wheel-advice-*.png`.

### Changes under verification

- Keep the original ChromaScope ranked action, refit the chosen relationship through the same oracle rotation/tie rule on the actual candidate pixels, and return as soon as a candidate clears the unchanged 0.5 percentage-point, skin, sampled neutral, ramp and Accent range gates. Try reduced strengths and report them as gentler adjustments. This addresses real candidates that the original minimum strength overshot; it does not lower any acceptance threshold.
- Refit only the chosen relationship for candidate verification. Avoid redundant module enable/parameter writes on the worker, and avoid discarding verified advice on a semantic no-op. Track eligibility separately from instrument refreshes so comparisons and temporary views cannot strand the card or apply stale edits.
- For zero-copy frames, rerender the baseline on the worker with actual GPU display encoding before scoring candidates; leave the ordinary canvas presentation path zero-copy. Surface verification errors separately from a successful search yielding no recommendation.
- Ghosts now show all three exact destination handles, including unchanged destinations for Mixer edits. Strengthen the amber sectors and ghost outlines. The advice card previews on either pointer hover or keyboard focus, with explicit Apply only.
- Existing V2 integration assertions now require all three ghosts, sectors and dominant marker; exercise real hover, focus traversal, instrument refresh, preview/Apply pixel identity and exact fit gain. The explicit corpus audit adds per-photo timestamps, screenshots, and original hash checking.

GPU safety: explicit tiny `grade_tiny_gpu_gate` passed on RTX 4090 Vulkan, identity error 0, active max abs 3.5762787e-7, longest wait 355.9 µs. The ordinary app/chroma suites are running sequentially after that gate.

### Local skin correction and zero-copy verification

The optional portrait test reproduced P5-16's known face drift after the initial changes: selection 3 worsened the independently measured face median deviation from 1.8821° to 1.9434°. A global colour-candidate median can hide a local patch among other warm objects. The app now measures overlapping 1/8-frame areas with dense baseline skin-colour candidates already on the skin line, freezes their candidate masks, and applies the same non-worsening hue and saturation criteria as the global check. The original portrait test passes unchanged (1.8821°, no qualifying actions). A separate synthetic unit test demonstrates that a locally worsening patch is rejected even when the global median improves. This is intentionally conservative for skin-coloured objects because there is no face detector. In the local-corpus rerun, Z 6 II advice was withheld after this additional protection; the earlier 87.289% → 88.600% improvement is intermediate evidence only.

The explicit shared-device `live_wheel_gpu_advice_verification` test uses a synthetic colour chart, activates a native grade, asserts GPU frame path and zero ordinary frame readback, then reads the actual immutable canvas texture only in the test. It verifies the render baseline and applied image directly, with cached preview bytes identical to Apply and the fit increasing from 85.486% to 86.626%. The GPU route and tiny gate passed without device faults. No application presentation readbacks were added to ordinary frames.

The search now has a quick ranked pass before refining promising profiles. Refinement uses observed positive fit and photo-protection evidence instead of exhaustively refining a uniformly failed action. The screen's advice detail explains a near-perfect fit or absence of a verified protected move. Plot-only instrument refreshes share the immutable frame's encoded pixels, fit report and wheel image as well as the cached strip histograms, so the refresh cannot create a new advice baseline.

### Additional corpus (GPU enabled, software offscreen canvas)

Read-only RAWs copied from `C:\Dev\LUMINEXIS_data\corpus\nikon`; all original hashes matched. The D850 shows a blue sky/green field, Z 5 a motorcycle among autumn leaves, Z 9 a yellow sculpture against blue sky. The explicit test audited all selections until it found a verified move or exhausted the relationships.

- D780: 4,377 cloud points, Auto 96% resolved in 2.339 s; no verified move.
- D850: 6,461 cloud points, Auto 69% resolved in 4.942 s; Square 51.947% → 52.452%, native highlight tint, pinned verification 1.686 s, hover handoff 0.434 ms.
- Z 5: 4,594 cloud points, Auto 81% resolved in 8.741 s; Square 52.382% → 53.294%, native tint.
- Z 9: 2,879 cloud points, Auto 95% resolved in 5.906 s; Complementary 90.278% → 91.212%, selective Mixer shift, pinned verification 0.823 s, hover handoff 0.223 ms.

The extra corpus log is `luminexis/target/p518-colour-corpus.log`. These timings precede the final refinement pruning and instrument cache. The final run below records the latest source.

## Final measurement and regression results

The final GPU-enabled Fit audit (`luminexis/target/p518-final-colour.log`) used the same 1920×1080 headless window as the app integration tests. D750 was 1217×814, Z 5 and Z 9 were 1219×814. All verified pixels matched Apply pixel for pixel. All three ghosts matched the actual S/M/H handles after Apply. On Mixer proposals these destinations deliberately coincide with the existing handles, as the edit changes named Mixer values.

| Photo | Photo ready | Auto resolved | First verified advice since load (audit cycles chips) | Successful chip verification | Actual fit | Hover presented |
|---|---:|---:|---:|---:|---|---:|
| D750 | 901 ms | 944 ms (100% fit, none) | 12.333 s | Square 541 ms | 36.539% → 37.379% | 3.64 ms |
| Z 5 | 835 ms | 3.433 s (81% fit, none) | 10.148 s | Square 450 ms | 52.382% → 53.294% | 3.40 ms |
| Z 9 | 1.283 s | 2.829 s (95% fit, none) | 3.544 s | Complementary 710 ms | 90.278% → 91.212% | 3.49 ms |

Cloud counts respectively 6,954, 4,594 and 2,879. All seven scores, selected sectors and dominant markers were present. The actual before/after score gain was 0.840, 0.912 and 0.934 percentage points. Hover handoff was 0.157–0.266 ms (including dispatch), with software repaint under 4 ms. Native grade Apply rendered in 3.7–3.8 ms on the warm mapped GPU route. Z 9's selective Mixer Apply went through the bridge (427 ms in this run). On the D750 and Z 5, selecting Square before loading gives a direct load-to-presented-advice measurement of 1.926 s (cold GPU initialization) and 1.345 s (warm engine), respectively. These are from `p518-pinned-timing.log`, with image-ready times 880 ms / 784 ms. The Z 5 post-load verification and presentation were 561 ms. All three qualifying selections verified within 1 s at this Fit after the photo was already loaded. The full load-to-advice target **is not met** in these direct measurements, and Auto or unsuccessful pinned candidate searches can still take several seconds on the bridge. They run outside the UI thread. The owner-reported indefinite state did not reproduce in any corpus audit. The final timings distinguish actual RAW loading from the remaining search cost, and the audit deliberately tries all relationships until a qualifying edit is found.

SHA-256 before and after (both explicit final per-photo log and copy guard) matched:

- D750 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`
- Z 5 `9870248c45532080c2459f3b52cdcc4a07bc8846ad50cbb81c7c1c6dc5e36d91`
- Z 9 `99d0fe24a38f0f7623aeab21440d266a5ac09f9665cf5283f590337e84323c38`

### Screenshots

The final README assets show the uncommitted baseline with amber targets, the hover preview, and the applied state. Three distinct corpus photos, with named S/M/H grade changes on D750 (shadows) and Z 5 (highlights), and selective Mixer hue on Z 9:

- D750 [before](../readme/wheel-advice-d750-before.png), [hover](../readme/wheel-advice-d750-preview.png), [after](../readme/wheel-advice-d750-after.png)
- Z 5 [before](../readme/wheel-advice-z5-before.png), [hover](../readme/wheel-advice-z5-preview.png), [after](../readme/wheel-advice-z5-after.png)
- Z 9 [before](../readme/wheel-advice-z9-before.png), [hover](../readme/wheel-advice-z9-preview.png), [after](../readme/wheel-advice-z9-after.png)

The pre-fix Z 6 II and Canon screenshots remain in `luminexis/target/p518-baseline`. Baseline/final logs show the change in advice availability and ghost counts. The screenshots in `docs/readme` are from the final code, and before/after denote before and after explicit Apply.

### Commands and test gates

From the worktree root, use PowerShell:

```powershell
$env:CARGO_BUILD_JOBS='8'
$env:LX_THREADS='8'
$env:LX_QUIET_CRASH='1'
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app -p lx-chroma --no-fail-fast -- --test-threads=1
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --test v2_shell live_wheel_advice_audit -- --ignored --nocapture --test-threads=1
```

Set `LX_WHEEL_ADVICE_RAW_LIST` to a semicolon-separated list of absolute corpus paths to select alternative RAWs, `LX_WHEEL_ADVICE_SHOTS` to an existing workspace output directory for PNGs, and `LX_WHEEL_ADVICE_INITIAL_SELECTION` to 0 (Auto) or 1–6 to measure a preselected relationship. The default audit uses four local read-only corpus RAWs. `LX_GPU=off` selects the CPU bridge comparison. `LX_DATA` can direct temporary copies, config and caches to a workspace-owned directory under the single target.

Final normal release suite (`p518-verified-suite.log`) passed all 42 app tests plus the panel child-process phases, and all 6 ChromaScope tests. The 10 app ignores include the two new explicitly invoked audits, and the two existing ChromaScope archive fixture ignores remain unchanged. The explicit GPU baseline/actual texture advice test, portrait skin test and corpus audits also passed. No tests were deleted or numerical acceptance thresholds weakened. The first strengthened keyboard test exposed timing of programmatic focus reset, and the test now actually tabs away and repaints before checking restoration. The real pointer click, Tab preview/exit, grade arrow nudge, instrument refresh, seven synthetic relationship examples, actual render fit gain, Apply pixel identity, exact ghost positions and undo all passed.

GPU safety was established with the tiny Vulkan numerical gate before executing Fit tests. No GPU faults, OS GUI windows, git commands or access-denied diagnostics occurred. All testing used `luminexis/target`, with original photo files and runtime/fixture junctions read-only. The existing filmic `rcpss_pos` unused-function warning remains.

The final screenshot rerun (`p518-final-shots.log`) additionally waits for the new advice search to resolve after Apply. D750 and Z 5 receive a subsequent independently verified tint proposal. Z 9 resolves to “No further grading recommended” with the protection explanation. No final screenshot contains a transient Verifying state. The same applied gains were measured again. Hover plus actual software repaint was 3.14–3.37 ms in this rerun. The three output series under `docs/readme` were visually inspected, including the full preview label and the updated fit on the advice card.
