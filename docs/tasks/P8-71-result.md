# P8-71 CPU Presence and Mixer

## What changed

Global CPU Presence already had a camera cache at Fit and scaled zoom. The strip walk excluded Texture and Dehaze. Uniform blends took the general path, and every Exposure step ran Dehaze again. At 100% Dehaze also fell back to the whole picture. A zoomed drag can still refresh Fit for the instruments. The trace shows a separate 1174x782 render interleaved with 2348x1563 steps. It does not run on every step.

Global edits now use the 1024-pixel strip walk through the last leading point stage. The normal blends stay in place. Fit and detail keep separate cameras. A changing Dehaze strength keeps camera RGB and the ambient estimate. The second render with the same setting replaces camera RGB with the whole blended result. The key covers order, forms, camera settings, crop, Fit bounds and Dehaze params and blend. Source changes clear it. After promotion the next strength change can need one new camera render.

At 100% an eligible Dehaze drag computes ambient light on the whole picture. It processes an aligned subset of 512-pixel tiles with 32 pixels of guided overlap and 12 for the two extrema. After promotion Exposure reads only the supported window. Combined filters, masks and geometry can still require a whole picture or ordered replay.

The guide now schedules tiles together. Each worker borrows two moment arrays and a row ring. Horizontal means enter the ring in scan order. Vertical sums advance across contiguous rows with eight AVX2 lanes, preserving the separate scalar edge rule. This eliminates both transposes. The original selection and transition extrema are unchanged.

Texture uses two padded lightness planes for the uniform Lab L blend. The 25 taps keep the original order, weight conversion and edge replication. The original four-channel kernel handles general blends. The existing eight-level support is 510 pixels. Only the cold Bayer demosaic needs the larger tile alignment.

Mixer reads the same pixel in independent rows directly during both Gaussian scans. It no longer packs and unpacks two temporary strips per horizontal job. A partial group runs the original recurrence one row at a time. There is no new platform dependency. The AVX2 paths have portable fallbacks.

## Measurements

D850, 1920x1080, CPU, median milliseconds per painted step. One diagnostic run per build, eight steps per zoom. Ranges in parentheses are individual step ranges. No seven-pair app comparison. The P8-70 build was D:/Dev-temp/luminexis/P8-70/b/lx-app.exe. The older supplied Dehaze row was measured separately. The local plain baseline was slower than the supplied 18/23/37/43.

| Exposure with | Fit | 1.2x Fit | 2x Fit | 100% |
|---|---:|---:|---:|---:|
| Plain P8-70 local | 25.5 | 32.7 | 68.3 | 81.8 |
| Plain now | 26.4 | 32.6 | 71.6 | 78.1 |
| Dehaze supplied | 125 | 280 | 542 | 5565 |
| Dehaze now | 32.8 (27-34) | 34.2 (30-95) | 69.0 (63-181) | 60.4 (57-82) |
| Texture P8-70 local | 171.6 | 387.4 | 877.3 | 2098.7 |
| Texture now | 41.7 (41-52) | 51.3 (48-92) | 160.4 (120-192) | 257.0 (244-272) |
| Mixer P8-70 local | 85.9 | 182.2 | 339.7 | 287.5 |
| Mixer now | 66.2 (61-69) | 146.2 (87-166) | 295.4 (284-319) | 254.6 (200-280) |
| Drag Dehaze itself | 55.8 (53-61) | 76.7 (73-131) | 201.7 (148-221) | 243.9 (197-256) |

Ran lx-app.exe --bench-zoom-drag with the p844 CPU settings directly because the script fixes its output directory to P8-67. Each run used fresh LX_DATA and LX_LIBRARY_STORE under P8-71, LX_THREADS=32, LX_GPU=off, LX_PIPELINE=native-cpu, LX_BENCH_W=1920, LX_BENCH_H=1080, LX_BENCH_SCALE=1, LX_ADVICE_PROFILE=1 and LX_PIPE_STAGE_MS=1. The final runs used LX_ZOOM_EDITS="plain mixer texture dehaze" and LX_ZOOM_EDITS=dehaze with LX_ZOOM_DRAG=dehaze. The first run also included Clarity (45/54/150/893) and all Presence (54/69/204/1684), before the final crop and Mixer changes.

The first three views rendered 1174x782, 1408x938 and 2348x1563. At 100% they published 1840x999. The final Dehaze point walk processed 2,324,640 pixels, Texture 2976x2224 and Mixer 2160x1316. Sampled peak working set was at least 3.51 GB on the final Exposure run and 5.54 GB on the first combined run. The export test reached at least 7.70 GB. Graphics memory was not measured.

In the local P8-70 trace one 2x Texture step spent 626 ms in atrous out of 682 ms in stock. A Fit refresh just before it took another 154 ms. There was no unexplained camera-sized gap. The final 2x Texture stage median was 46.9 ms. Mixer alone was 179.3 to 155.9 ms at 2x and 139.2 to 128.3 ms at 100% (last eight matching stage lines).

The module probes used synthetic floats and release builds. These are diagnostics. No equal-work darktable speed comparison is available. The CPU driver in bench/p859 supports channelmixerrgb, a different module from the colour panel's colorequal. It has no driver for colorequal, atrous or hazeremoval.

- On 2349x1563, the old Dehaze probe took 488 ms. Minimum RGB took 9 ms, the dark-channel box 8 ms, copy and selection 28 ms, both transition boxes 11 ms and the guide 402 ms. A subsequent old/new pair took 566/146 ms with zero differing bits. A separate 1/8/32-worker probe measured 373/132/122 ms for the new kernel. Each matched the original bit for bit.
- On 2348x1563 the one-channel Gaussian spent about 1.2 ms in the vertical pass and 5 ms in the horizontal pass. A scratch pool and fixed channel count alone took 7.0 ms versus 6.8 ms and were dropped. Direct row access gave the following warm medians in seven alternating pairs at sigma 0.5. Each pair compared the complete output. All matched.

| Channels | Old ms, range | New ms, range |
|---|---|---|
| 1 | 6.58 (6.05-7.90) | 2.34 (1.90-2.71) |
| 2 | 8.57 (8.11-9.92) | 4.15 (3.71-4.39) |
| 4 | 11.12 (10.23-12.06) | 7.79 (7.32-8.00) |

## Verification

From luminexis with LX_GPU=off and LX_PIPELINE=native-cpu, all Cargo commands used --offline --release. No GUI, no oracle rebuild and no tolerance changes.

- cargo test -p lx-app --lib -- cpu_haze p871_hashes mixer_window_cpu cpu_clarity_publishes --nocapture --test-threads=1 passed 5/5 at 32 workers. The temporary export probe was removed afterwards. All 12 hashes below matched the unmodified build. The full-size comparison preceded a change that keeps the guided row ring at its largest size.
- Twenty warm/cold Fit pairs matched after strength, Exposure, Contrast, Tint and disable changes. Thirty published windows matched the corresponding full rows exactly at the centre and all four corners, three controls on both D750 and X-T5. The existing CPU Mixer window test passed. An earlier eight-worker run of cpu_haze passed 2/2 before the guided and lightness changes. The first cold test caught a crop cleared on source binding. The fix preserves that rectangle.
- cargo test --manifest-path ../ports/lx-op-<module>/Cargo.toml at LX_THREADS=1, 8 and 32 passed 3 Dehaze, 2 Texture and 10 Mixer tests per count, 45 passes. Includes shipped captures, Mixer thread invariance and the new scalar comparisons. P534_ORACLE_DIR pointed at the existing P5-34 captures. Fixture and source hashes were unchanged. The full suites remain with integration.
- cargo rustc --lib --manifest-path <manifest> -- --emit=asm=<path> -C codegen-units=1 followed by a search for call.*__mm256_ gave zero for hazeremoval, atrous, colorequal and lx-pipe.
- cargo build -p lx-app passed. Temporary probe sources, binaries, assembly, settings and catalogues were removed. The single Cargo target on D holds 4,163,299,655 bytes.

A temporary lx-app test used Document::export_opened with default settings and hashed every f32 bit pattern using DefaultHasher::write_u32. Dehaze and Texture were +30, Mixer Blue Lum was -20. The final column enabled all three. No image dumps were kept.

| Camera | Dehaze | Texture | Mixer | Together |
|---|---|---|---|---|
| D750 6032x4032 | 3c3868072db4454b | f045299ab5eb5dac | 52e098a270eaf910 | f1c4122b484f71cd |
| D850 8288x5520 | e7ca9ed3c7acb142 | e84edae641d6eb01 | 9686e783a57b9ea1 | 15ed1c292c35b7f8 |
| X-T5 7728x5152 | 230ae6e43c13a5dd | 5760523175291dac | b348278dfcc2229e | 77c65e08d382b961 |

## PERFORMANCE.md section 9

- [ ] Module checks at 1, 8 and 32 passed. Full app export hashes at 32 only. Full before/after suites pending.
- [x] lx-vmath lanes for Dehaze and Texture with scalar comparisons including NaN and negative zero. Mixer keeps the existing AVX2 recurrence and scalar lane tests.
- [x] Assembly counts above.
- [ ] Texture scratch reused. No horizontal Mixer strip allocation. Dehaze reuses tile scratch within one invocation. Full transition planes, first-use scratch and crops still allocate.
- [ ] Tile jobs and strip walks use lx-par. Ambient selection and ordered accumulation still have serial work. No single-worker real-app speed comparison.
- [x] Neutral controls emit no Presence instance.
- [x] Strips and supported windows tested as above. Unsupported combinations keep full processing.
- [x] Parameter and upstream changes tested against a cold document.
- [ ] Fit, scaled zoom, 100% and full export covered. No separate Loupe, export-band, resize, crop or rotation matrix.
- [x] Existing GPU twins unchanged. No new transfers, shaders or device code.
- [ ] No equal-work module drivers. Process memory sampled during the run. Graphics memory and GPU timings remain with integration.

## Remaining work

- Mixer misses 120 ms above Fit. At 2x and 100% the filter alone exceeds the whole budget. Exposure invalidates the guide. The vertical recurrence, product planes and regression still run on each edit. Tiling the recursive blur would need an exact boundary state.
- Texture misses 150 ms at 2x by 10.4 ms in this run. The wavelet, later colour conversions, sharpening and periodic Fit refresh all remain. Combined Presence at 100% still needs the global Clarity pyramid.
- The ambient selection keeps the original partition and accumulation order. The vertical extrema still scan a small neighbourhood. The timing above made the guide the first priority. Replacing the remaining scans needs separate edge, tie and NaN checks. The guide pool lasts one invocation and full promotion remains a cold cost.
- No seven-pair app timing, full suite, GPU or Metal run. No module driver for an equal-work darktable CPU timing. The integrator runs the full suites.

## Proposed guide addition

Measure the row gather and scatter separately from a recursive blur. On the 2348x1563 one-channel Gaussian, walking independent rows directly cut the whole blur from 6.58 to 2.34 ms. Pooling the packed strips alone did not help.

## Proposed STATUS row

P8-71 | CPU Dehaze checkpoint and tile window, lightness-only Texture and direct Mixer row scans. D850 Exposure at 100% measured 60 ms with Dehaze, 257 ms with Texture and 255 ms with Mixer. All 12 CPU export hashes matched. Mixer remains above target.

## Proposed README text

Develop reuses CPU Dehaze when you adjust Exposure. At 100%, supported previews process the visible area with the surrounding pixels needed by the filters. Texture computes only lightness for the global Lab blend.

## Integrator additions

One Exposure step, ms, both versions in one session on the CPU, median of eight per run. Before: two runs (Dehaze one). After: three runs (Dehaze two,
all three controls one). The computer ran at about half the speed of the P8-70 session, with the old version too, so the P8-70 table does not compare.

| D850, CPU, before → after P8-71 | Fit | 1.2x Fit | 2x Fit | 100 % |
|---|---:|---:|---:|---:|
| No other edit | 26 → 25 | 32 → 32 | 71 → 69 | 80 → 80 |
| Mixer edit | 81 → 66 | 177 → 146 | 337 → 297 | 283 → 251 |
| Clarity | 45 → 43 | 53 → 51 | 129 → 142 | 866 → 856 |
| Texture | 160 → 41 | 377 → 50 | 841 → 155 | 2,096 → 264 |
| Dehaze | 142 → 28 | 335 → 33 | 641 → 78 | 6,980 → 64 |
| Clarity, Texture and Dehaze | – → 52 | – → 66 | – → 212 | – → 1,624 |

Dragging Dehaze itself: 55 / 77 / 199 / 237.

The 12 full-size export hashes were computed again with the final code. All match the table above.

Suites: lx-pipe 173, lx-library 40, lx-app 209 passed, one failed: `edit_storage_timings_and_full_state`, reopening an edit in 54 ms, limit 20.
`main` has the same failure, so this round did not cause it: in the full lx-app library run `main` measured 99 and 197 ms, this version 54 and 39. Alone,
in 12 alternating runs each, both passed every time (12 to 18 and 12 to 14 ms). An earlier set of five runs alone had one miss at 25 ms. The test probably
measures the load of other tests that run beside it. The limit is unchanged and the test is to be shielded in P8-72.
