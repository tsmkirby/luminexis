# P5-23 — GPU-batched colour advice

## Baseline and setup

The existing search tries native grade and selective Mixer edits in ranked order. Native grade follows the rendering character at the colorout boundary. Mixer hue and saturation write `colorequal` values. `channelmixerrgb` is an upstream white balance and colour calibration stage. The existing mapped checkpoint already includes `colorequal` and can only feed grade trials. Mixer trials need an earlier working-space checkpoint and the intervening rendering stages.

The current Amount sweep measures 0–200% in 25-point steps, then measures other user-selected positions on demand. Existing protection checks cover sampled neutrals, global and local skin, a separate grey ramp, and the Accent saturation range.

P5-22 measured 150–180 ms per bridge candidate on Leica M10 Square. Its warm no-suggestion runs took 1377 and 1411 ms after Fit after the startup changes, compared with 1821 and 1791 ms in that task's baseline. P5-20 measured D750 Square advice in 166–173 ms after warm Fit, with a best sampled Amount of 200%. These are historical measurements and use different completion criteria from the requested advice-plus-sweep measurement.

The permitted corpus junction contains four originals. SHA-256 before work:

- D750 `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`
- Z 6 II `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030`
- Leica M10 `26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E`
- Canon `4775DF76433B1E5844BC7A42B95D93EFC8438C0A4CD9681E120E23FE3E3007E8`

The X-T5, Sony 61 MP and Hasselblad inputs are absent from the permitted corpus. The build uses the single worktree target and a staged D750 copy. The host reports an RTX 4090.

## Unmodified release measurements

The offscreen P5-22 audit was rerun from an unmodified release executable. Times are milliseconds after completed Fit presentation, to completed advice presentation, across an immediate open and two warm loads. It does not wait for the Amount sweep.

| Photo | Pinned relationship | First | Warm 1 | Warm 2 |
| --- | --- | ---: | ---: | ---: |
| D750 | Square | 84 | 90 | 88 |
| Z 6 II | Square | 2032 | 2074 | 2123 |
| Leica M10 | Square | 1448 | 1484 | 1487 |
| Canon | Complementary | 817 | 851 | 835 |
| X-T5 | — | — | — | — |
| Sony 61 MP | — | — | — | — |
| Hasselblad | — | — | — | — |

The raw timings are in the worktree target's `p523-baseline-*.log` files.

## GPU evaluator and audit

The bounded box filter computes fractional pixel area weights and leaves the result in a row-aligned GPU buffer. The evaluator accepts an already-mapped checkpoint for grade trials or a working Rec.2020 checkpoint for Mixer trials. The Mixer path reuses the `colorequal`, sigmoid, grade and display shaders. It changes the two advice LUTs between trials, reusing the guided-filter workspace. A submission contains up to 12 candidates. The GPU accumulates the 360 chroma-weighted hue bins and counts and computes all six fit scores. It reads back 2,904 bytes per candidate. The Mixer passes share scratch, so their execution has dependencies within a submission.

The audit captures the real Fit input to sigmoid with a read-only callback. For these default RAW histories, `colorequal` is disabled and the sigmoid checkpoint follows the stages before the Mixer. For an already enabled Mixer or intervening modules, the app needs an explicit pre-Mixer capture and the applicable suffix. The audit uses the existing full-Fit search to enumerate the trials it actually reaches. It also performs an independent small-image search through the original protection checks and compares its action, exact target, and best Amount. It logs discrepancies above 0.05 percentage points against the actual Fit render.

The RTX 4090 Vulkan tiny grade gate measured an identity error of zero and a maximum active error of 3.5762787e-7. The explicit tiny analysis gate passed the fractional 3×2 to 2×1 box result, exact hue-bin counts on the fixture, and the six fit scores against ChromaScope within 0.01 percentage points.

The 1920×1080 [offscreen capture](../readme/advice-gpu.png) shows the existing advice card at a confirmed 150% preview with a 200% best-fit marker. The file is ignored so it remains in this worktree as requested.

## Done

- Implemented the GPU checkpoint filter, bounded candidate submissions, native-stage replay, and GPU hue/chroma and fit reductions in `lx-pipe`.
- Added an offline shader test, an explicit tiny GPU numerical test, and a corpus audit with an independent CPU small-image oracle for ranking, selection, and the existing skin, neutral, ramp and Accent protections.
- Captured the requested offscreen screenshot. The UI continued to use its verified Fit path during the capture.

## Measured

RTX 4090 Vulkan release. The pinned relationship matches the baseline profile for each photo. The below fit scores are percentages. Each small-size cell contains the GPU baseline fit and the maximum absolute candidate-fit error in percentage points. Rank compares all candidates reached by the full-Fit search. The full-size CPU sigmoid replay agreed with the actual Fit score within 0.00006 percentage points on every available photo. The GPU and independent CPU small-image baseline scores agreed within 0.0011 points, so the larger changes from Fit are present in the small-image input.

| Photo and relationship | Fit | 128 px fit / max error | 256 px fit / max error | 384 px fit / max error | 512 px fit / max error | Rank matches at |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 Square | 36.539 | 38.802 / 2.263 | 36.684 / 0.180 | 39.046 / 2.547 | 37.332 / 0.943 | all four sizes |
| Z 6 II Square | 44.623 | 24.132 / 27.025 | 23.974 / 26.827 | 23.614 / 26.099 | 26.077 / 20.732 | none |
| Leica M10 Square | 25.497 | 25.181 / 10.950 | 25.443 / 6.191 | 25.126 / 5.141 | 25.550 / 2.953 | none |
| Canon Complementary | 47.265 | 47.364 / 0.112 | 47.314 / 0.060 | 47.347 / 0.120 | 47.319 / 0.169 | 128, 256, 384 |

The independent small-image search produced the following outcomes. “Different edit” means the action text matched while the written target differed. The best Amount is for each search's own winner. Holding the full-Fit winner fixed, the GPU sweep also picked 200% for D750 and Canon at all four sizes.

| Photo | Full Fit advice / best Amount | 128 px | 256 px | 384 px | 512 px |
| --- | --- | --- | --- | --- | --- |
| D750 | Tint shadows toward green / 200% | Different edit / 200% | Different edit / 200% | Different edit / 200% | Different edit / 200% |
| Z 6 II | No advice | No advice | No advice | No advice | No advice |
| Leica M10 | No advice | No advice | No advice | No advice | No advice |
| Canon | Shift red toward orange / 200% | Shift orange up the wheel / 200% | Different edit / 200% | No advice | Different edit / 200% |

The strict corpus gate returned an empty set of eligible sizes. This was observed on the four supplied RAWs at their normal Fit dimensions. The audit log records the strict assertion failure and the confirmation differences for real rendered Amounts.

The following wall-clock timings come from the sizing audit. The full-Fit column includes the legacy search and nine Amount renders when there is a winner. The GPU columns include the box filter, GPU replay and measurement of the candidates reached by that legacy search, and the sweep of its chosen target. They exclude independent advice selection and protection, photo presentation and a confirming render. Initialization of the exact Mixer stages can occur inside the first Mixer measurement. These timings are diagnostic and do not establish end-to-end app latency.

| Photo | Full Fit search + sweep (ms) | 128 px GPU (ms) | 256 px GPU (ms) | 384 px GPU (ms) | 512 px GPU (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| D750 | 654 | 25 | 8 | 9 | 9 |
| Z 6 II | 2581 | 270 | 124 | 113 | 170 |
| Leica M10 | 1884 | 55 | 79 | 80 | 118 |
| Canon | 2448 | 59 | 97 | 98 | 142 |
| X-T5 | — | — | — | — | — |
| Sony 61 MP | — | — | — | — | — |
| Hasselblad | — | — | — | — | — |

The final offline release suites passed for `lx-app`, `lx-chroma`, `lx-grade` and `lx-pipe` with 158 passes including subprocess reports and 34 ignores. The explicit strict corpus gate failed separately with `LX_REQUIRE_ADVICE_PARITY=1`. No test tolerances were loosened. Recreated 15 missing ignored synthetic highlights inputs with the existing replay transformation. One overlapping rebuild returned `LNK1104` from `link.exe` while the suite held `luminexis/target/release/build/lx-pipe/3086964b7bf1c4a4/out/gpu_twin-3086964b7bf1c4a4.exe` open. A sequential rebuild and suite rerun completed. There were no GPU device faults, ten-minute timeouts or GUI windows.

From the worktree root, with the stipulated environment variables and `LX_DATA` under the single `luminexis/target`, the relevant commands are:

```powershell
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app -p lx-chroma -p lx-grade -p lx-pipe --no-fail-fast -- --test-threads=1
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-pipe --test grade_twin grade_tiny_gpu_gate -- --ignored --nocapture --test-threads=1
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-pipe --lib analysis_tiny_gpu_gate -- --ignored --nocapture --test-threads=1
$env:LX_REQUIRE_ADVICE_PARITY='1'
cargo test --manifest-path luminexis/Cargo.toml --offline --release -p lx-app --lib advice_analysis_corpus_sizes -- --ignored --nocapture --test-threads=1
```

The four original SHA-256 values still matched after testing. Tests imported working copies. The retained logs are `luminexis/target/p523-corpus-final.log` and `luminexis/target/p523-suites-final.log`.

## Open

The production switch remains gated on reproducing the existing advice and best Amount. The app still uses full-Fit verification for selection and display. The evaluator needs a production pre-Mixer checkpoint and cache, GPU protection checks, parallel Mixer scratch, and a real-render confirmation handoff before end-to-end timing can be measured. None of the four requested sizes met the choice-parity gate. The X-T5, Sony 61 MP and Hasselblad corpus files were unavailable in this worktree.
