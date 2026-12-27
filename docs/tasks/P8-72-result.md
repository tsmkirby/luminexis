# P8-72 CPU zoom edits

## D850 Exposure drag

The machine sped up during the job. The first P8-71 plain 100% step took 80.5 ms. The last took 39.9. The table uses only the last adjacent pair, P8-71/new/lx-app.exe then the new release. Each cell gives median ms and the individual range for eight steps. One pair is diagnostic. Overlapping ranges count as level.

| Edit | Fit | 1.2x Fit | 2x Fit | 100% |
|---|---:|---:|---:|---:|
| Plain before | 16.7 (16–19) | 20.6 (19–39) | 36.0 (32–50) | 39.9 (39–50) |
| Plain after | 18.4 (16–20) | 20.7 (18–23) | 36.3 (35–43) | 40.3 (38–45) |
| Mixer before | 40.6 (39–43) | 52.8 (51–109) | 185.6 (147–213) | 154.5 (121–167) |
| Mixer after | 34.6 (34–36) | 53.7 (52–61) | 147.8 (145–163) | 119.9 (116–121) |
| Clarity before | 30.9 (29–32) | 34.3 (30–61) | 73.9 (66–125) | 536.4 (519–551) |
| Clarity after | 29.5 (29–31) | 33.7 (30–39) | 69.9 (64–83) | 259.1 (253–264) |
| All Presence before | 37.3 (34–40) | 45.8 (39–81) | 103.5 (93–219) | 1063.7 (1048–1084) |
| All Presence after | 37.3 (35–40) | 41.5 (40–72) | 99.7 (95–187) | 786.1 (771–792) |

Offscreen lx-app.exe --bench-zoom-drag with the D850 from bench/p844/zoom_drag.sh. Same 1920x1080 canvas at scale 1, LX_THREADS=32, LX_GPU=off, LX_PIPELINE=native-cpu, LX_ZOOM_EDITS="plain mixer clarity presence", LX_PIPE_STAGE_MS=1. Fresh settings and catalogue under the task directory for each run. Peak working set across the four edits rose from 5.52 to 5.78 GB. Source SHA-256 checks matched.

Fit was 1174x782, 1.2x was 1408x938 and 2x was 2348x1563. At 100% the Mixer processed 2160x1316. Clarity reduced 8288x5520 and reconstructed 1944x1118 including the 48-pixel sharpening margin and 32-pixel block phase. The stage and downstream conversions now report that smaller extent.

## Mixer

Exposure changes the pixels entering the Mixer. Both the chromaticity guide and the corrections depend on them. Only a band slider drag can keep the old guide. At these zooms neither guided pass downsamples. UV and the hue correction are blurred in place. Reusing unblurred values would change the picture.

The two-channel and four-channel planes now share a column schedule and a row schedule. They keep separate lane arithmetic. The second channel groups the two input terms before subtracting the feedback sum. A partial column block now uses smaller lane groups directly. Both regressions overwrite the four products with their slopes. The solve reads saturation from the correction pair and subtracts the products of means as it goes. This removes the extracted saturation plane and separate subtraction passes.

The controller used to send a Fit render to the same worker before the next detail picture about every 250 ms. At 100% the trace shows alternating runs with and without a 1174x782 Fit taking 55–59 ms. At 1.2x, 1408x938 has 44% more pixels than Fit. The Mixer alone rose from 36 to 53 ms. With the extra Fit, a step could take 156 ms. This session did not reproduce a twofold increase in the median at 1.2x. CPU instruments now refresh on release, a view change or a 300 ms pause after the detail picture is ready, and about once a second during a drag (integrator). The GPU cadence is unchanged.

Temporary timers in the original Mixer during the slower session, median ms of the last eight calls at each size. The solve includes the associated subtraction and target preparation. The remainder includes HSB, lookup, Scharr and applying both fits. Medians need not add up.

| Mixer work | 2348x1563 | 2160x1316 |
|---|---:|---:|
| Input conversion | 3.8 | 3.0 |
| Vertical recurrences | 36.3 | 27.5 |
| Horizontal recurrences | 26.3 | 19.4 |
| Products | 8.8 | 6.7 |
| Guide covariance subtraction | 2.6 | 2.0 |
| Both solves | 16.7 | 12.5 |
| Output conversion | 22.0 | 16.8 |
| Remainder | 31.3 | 25.2 |
| Whole stage | 147.9 | 112.7 |

## Clarity and Texture

The local Laplacian keeps its whole input, original padding, level count and six gamma pyramids. Each expansion rectangle follows the parent samples required by the next finer rectangle. The finest remaps still use the full row's vector cutoff. Only the requested Lab window is assembled, blended against the matching whole-image coordinates and converted for display. The cache drops the finished picture on a pan and lends up to two full working planes to the next step. General masks and unsupported stage orders keep the old route.

Texture runs before Sigmoid and Clarity. In the baseline trace it took about 660 ms at 8288x5520. The warm steps already reused Dehaze. A 510-pixel Texture border around the display cannot supply the whole Clarity reduction. Cropping there would give the pyramid different input.

## Full-size CPU exports

A temporary lx-app test called Document::export_opened with default settings. It wrote each float's bits to DefaultHasher with write_u32. Clarity was +30 and Blue Lum was -20. All enabled those two plus Texture and Dehaze at +30. All nine hashes matched before and after at 32 workers.

| Source | Clarity | Mixer | All |
|---|---|---|---|
| D750 6032x4032 | 8de339f8d71d6ee5 | 52e098a270eaf910 | 0b20db541bd836f4 |
| D850 8288x5520 | d75b3dc7299d598f | 9686e783a57b9ea1 | c4e2b8e7b9165d74 |
| X-T5 7728x5152 | 3174383ea8935084 | b348278dfcc2229e | 391fe9c3b5fb634e |

## Checks

Cargo used --offline --release throughout. No bridge build, GUI, dependency or tolerance change.

- cargo test --manifest-path ports/lx-op-colorequal/Cargo.toml passed 11 tests at each of LX_THREADS=1, 8 and 32. The direct comparisons cover paired versus separate scans, lane tails, NaN, negative zero and full processing.
- cargo test --manifest-path ports/lx-op-bilat/Cargo.toml --test thread_invariance passed at each count. The test compares 15 odd-sized windows to one serial picture. The local worktree lacks target/oracle. The unchanged tests/oracle.rs was compiled with rustc --test against the new release library and the existing capture directory in the main checkout. All 34 cases matched at each count. Fixture hashes were unchanged.
- cargo rustc --lib -p PACKAGE -- --emit=asm=FILE -C codegen-units=1 with the corresponding manifests gave zero matches for call.*__mm256_ in lx-op-colorequal, lx-op-bilat and lx-pipe.
- The CPU app checks compare each published row at the centre and four corners on the D750 and X-T5. They cover Clarity, Mixer, Texture, Dehaze and all three Presence edits. The new Fit test compares 20 warm and cold pairs as Exposure, Contrast, Clarity, Texture, Dehaze and Tint change with Mixer active.

## Storage timing

The lock covered the storage test but missed native route replay, bridge renders, GPU export, mask compositing and several multi-size encoder tests. They now take the existing turn before starting work, including before launching a child. Small tests still run concurrently. Lock acquisition precedes the measured section. The 20 ms gate and thread count are unchanged.

Three consecutive cargo test --offline --release -p lx-app --lib -- --show-output runs each passed 115 tests with zero failures and six existing ignores. Reopen p95 was 7.9392, 6.9625 and 7.318 ms. Total times were 233.00, 214.62 and 215.18 seconds. The storage test was never run alone or retried. The suite includes offscreen GPU and bridge checks. The lock trades suite time for an uncontended measurement.

These runs verified the scheduling change before the final renderer adjustments. An initial Clarity guard scanned entries beyond colorout. It kept the full frame and passed every pixel test. The stage trace caught it. The guard now stops where the CPU renderer returns. The app test also checks the stored picture dimensions. The paired Mixer schedule now queues the two sets of blocks independently. Grouping three blocks in each job gave only 37 jobs at Fit and took 46.2 ms per step against 40.2 for the baseline.

## Performance guide section 9

- [x] New code checked against captures and full exports as described above. Kernel checks include 1, 8 and 32 workers. No tolerance change.
- [x] Existing AVX2 and portable recurrences retained. Separate and paired planes compared by bits, including NaN and negative zero. No new transcendental implementation.
- [x] Zero calls to __mm256_ in all three assembly files.
- [ ] Mixer scratch and two pre-Clarity buffers reused. The reduction pyramids and uniform mask still allocate. GPU unchanged.
- [ ] Parallel row and column jobs. Serial recurrence order within a lane. No single-worker whole-app benchmark.
- [x] Neutral controls still emit no instance.
- [x] Existing strip walk, complete recursive scans and expansion support tested at centre and corners.
- [x] Existing parameter hashes retained. Changing the expansion window invalidates stock. Warm and cold changes compared.
- [ ] Fit, scaled zoom, 100% and full exports covered. No dedicated resize, rotation, crop, Loupe or band matrix for these combinations.
- [x] Existing GPU twins and prewarm paths unchanged. No transfer, shader, platform API or dependency added.
- [ ] No equal-work darktable timing. The CPU driver lacks colorequal, atrous and the Laplacian path. GPU timing and graphics memory remain with integration.

## Proposed guide addition

Test both pixel values and the stored output size when moving a crop into a stage. A full reconstruction followed by a crop passed all the pixel checks. An 8288x5520 stage line exposed the fallback.

## Remaining work

- Mixer at 2x misses 120 ms by 27.8 ms. The stage itself took 105.5 then 100.8 ms. At 100% it took 81.3 then 76.6 ms. Most of the step saving comes from scheduling. The upper zoom results varied across runs. Exact vertical and horizontal feedback still needs the preceding samples. No evidence rules out a faster kernel.
- All Presence exceeds Clarity by 527 ms. Full Texture took 495 ms alone in the final run. It precedes the global reduction and breaks the fused walk. The separate Sigmoid took 76 ms plus two colour conversions around it. The next target is the full Texture kernel. The trace explains the current miss and does not establish a lower bound.
- No seven-pair comparison or Metal measurement. Run the integration suites on the final renderer. The final focused run passed all four CPU tests after tightening the sharpening margin. All nine exports matched again after the Mixer scheduling change. The last margin change affects preview only.

The release build passed. A repeat lx-pipe assembly emission crashed in rustc with 0xc0000005. A fresh emission succeeded with zero calls. The one Cargo target holds 3,565,213,023 bytes. Temporary probe code, assembly and catalogues were removed. During cleanup PowerShell Remove-Item reported access denied on D:\Dev-temp\luminexis\P8-72\tmp\Intel. That directory remains outside target.

## Proposed STATUS row

P8-72 | CPU D850 Exposure at 100% with Clarity 536 to 259 ms, Mixer 155 to 120 ms, all Presence 1064 to 786 ms. All nine full export hashes matched. Mixer at 2x and combined Presence remain above target.

## Proposed README text

At 100% zoom, CPU Develop reconstructs global Clarity only for the visible area and its sharpening margin. During continuous zoomed edits, the next picture takes priority. The instruments refresh when you pause or release the slider.

## Integrator additions

- The first version stopped the instruments for the whole length of a CPU drag. They now refresh about once a second. A new test,
  `long_zoom_drag_keeps_instruments_live_on_the_cpu`, covers it.
- Removed a debug line per render and repaired comments whose special characters were damaged.

One Exposure step, D850, ms, CPU / GPU, on a computer at normal speed. CPU: this version, two
runs (Texture, Dehaze and the mask one run). GPU: from P8-70, this round does not touch the GPU.

| D850 | Fit | 1.2x Fit | 2x Fit | 100 % |
|---|---:|---:|---:|---:|
| No other edit | 19 / 5 | 20 / 5 | 37 / 7 | 41 / 8 |
| Mixer edit | 36 / 19 | 52 / 19 | 148 / 41 | 116 / 53 |
| Clarity | 30 / 7 | 33 / 7 | 68 / 9 | 253 / 177 |
| Texture | 31 / 6 | 31 / 5 | 76 / 10 | 146 / 18 |
| Dehaze | 22 / 5 | 25 / 5 | 47 / 7 | 40 / 6 |
| Clarity, Texture and Dehaze | 39 / 8 | 42 / 7 | 102 / 12 | 805 / 293 |
| Radial mask | 35 / 29 | 36 / 20 | 79 / 44 | 44 / 18 |

Old and new version in turn, two runs each, at 100 %: Mixer 155 → 116, Clarity 526 → 253, all three 1,052 → 805. At 2x Fit: Mixer 188 → 148.
Dragging Dehaze itself: 42 / 49 / 112 / 160.

All nine full-size export hashes were computed again with the final code and match. Suites: lx-pipe 173, lx-library 40, lx-app 214 passed, none failed
(the crash-report test prints one deliberate FAILED line). `edit_storage_timings_and_full_state` passed in the full run.
