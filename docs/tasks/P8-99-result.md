# P8-99 - Mixer and Presence

**Partial.** CPU Texture with Dehaze meets 150 ms. The exact GPU Mixer is faster. Other speed targets and two masked repair route checks remain open.

## Before optimisation

Offscreen D850, 8288x5520, 1920x1080, Exposure drag, 32 workers. Temporary probes used a timestamp pair on each compute pass of the app submission and elapsed wall time around CPU loops. Last whole frame of four steps, diagnostic only. GPU scratch is UV, pack, corrections, covariance and coefficients, each RGBA32F (732 MB), plus 128 temporary rows and up to 20 saved rows. HSB replaces input RGBA32F. Neither guide reduces resolution at these settings. No half precision.

| GPU operation | ms | Logical bytes read / written per pixel |
|---|---:|---|
| Front | 2.61 | 16 / 32 |
| Saturation V + H + hold | 6.30 + 5.55 + .19 | 112 / 32 |
| Pre covariance | 1.54 | 8 / 16 |
| UV | 4.87 + 4.91 + .17 | 96 / 32 |
| Covariance | 4.87 + 4.69 + .17 | 96 / 32 |
| Solve | 3.11 | 24 / 32 |
| A | 5.10 + 5.08 + .17 | 96 / 32 |
| B | 4.87 + 4.90 + .17 | 96 / 32 |
| Pre apply | 4.06 | 36 / 16 |
| HSB and Scharr | 12.99 | 48 / 32 |
| Gradient | 5.31 + 5.55 + .19 | 112 / 32 |
| Guide covariance and products | 3.12 | 16 / 32 |
| UV | 4.43 + 4.29 + .15 | 80 / 32 |
| Covariance | 5.85 + 4.33 + .15 | 80 / 32 |
| Corrections | 4.65 + 4.51 + .15 | 80 / 32 |
| Brightness | 3.99 + 3.87 + .13 | 64 / 32 |
| Products | 4.46 + 5.32 + .15 | 80 / 32 |
| Solve | 4.60 | 48 / 32 |
| A | 4.99 + 4.28 + .15 | 80 / 32 |
| B | 4.42 + 4.29 + .15 | 80 / 32 |
| Guide apply | 4.61 | 52 / 16 |
| Finish | 16.20 | 28 / 16 |

Total 180.62 ms, 1,712 ordered dispatches, one compute pass apiece. Nine 16x16 point passes and 13 blurs each with 44 vertical, 43 hold and 44 horizontal dispatches. Pass boundaries order storage dependencies. No explicit workgroup barriers. Each lane owns a 16-site chunk. Blur counts include both axes with 20, 16, 12 or 8 warm samples on each side, ignoring edge truncation. Add 16 bytes each way per held site (43 x warm rows). Point counts exclude tables, uniforms and unused components. These are algorithmic accesses, not measured DRAM transactions.

CPU uses f32 scalar saturation, lightness/gradient and brightness, pairs for UV, corrections and B, quads for moments, products, A and RGBA. Parallel phases join between dependent passes. Each axis reads source twice, writes forward, reads it and writes the sum. That costs 12 / 8 bytes per scalar per axis plus endpoints, or 144 / 96 per paired two-axis scan.

| CPU phase | ms | Bytes read / written per site |
|---|---:|---|
| Front | 38.90 | 12 / 16 |
| Saturation | 70.59 | 24 / 16 |
| Pre moments, pair, solve, pair | 31.42, 234.83, 41.21, 192.10 | 8 / 16, 144 / 96, 24 / 24, 144 / 96 |
| Pre apply and overhead | 34.50 | 36 / 8 |
| HSB, gradient blur | 143.07, 31.08 | 48 / 32, 24 / 16 |
| Guide moments, products, pair, subtract | 28.83, 37.90, 190.21, 29.21 | 8 / 16, 16 / 16, 144 / 96, 24 / 16 |
| Narrow clamp, pair, solve, pair | 5.81, 190.36, 63.27, 187.44 | 4 / 4, 144 / 96, 48 / 24, 144 / 96 |
| Guide apply and overhead | 50.49 | 40 / 8 |
| Finish | 117.83 | 24 / 12 |

Mixer total 1921.85 ms including about 202 ms outside those intervals. The 25 MP scratch cutoff discards about 4.39 GB every step. Leading strips already run. Sigmoid and conversion cost 44.40 and 36.08 ms, Clarity reconstructs only 1944x1118 in 128.80 ms. Texture with Dehaze instead falls through to develop_full because the CPU haze selector excludes plain Texture. Texture alone in that graph costs 191.25 ms and even Color Output runs over 45 MP.

## Changes

The Gaussian workgroup now stores only 16 central inputs and 16 forward results per lane. Its tile shrank from 32 to 16 KiB. Warmup values stream directly to the recurrence and the reverse scan writes the result immediately. The previous dynamically indexed private array and final copy loop are gone. The same chunk, warmup, coefficient order and wide-radius fallback remain. The timed intermediate Mixer fell from 180.62 to 120.73 ms. For example saturation V/H fell from 6.30/5.55 to 2.46/3.25 ms. HSB and finish still took 13.28 and 15.88 ms. These are individual sandbox samples.

Front now writes the prefilter moments, and HSB writes guide moments and cross products, when each filter uses the native grid. This removes two dispatches and 24 bytes per pixel of input reads, about 1.10 GB per D850 frame. Reduced grids still interpolate first. No new planes, device limits, dependencies or platform-specific code. The five large resident planes remain the same size. Neither a smaller allocation for user-selected reduced grids nor a compact UV representation was implemented.

On CPU, the Clarity detail cache can retain Mixer scratch through 46 MP (about 4.42 GB at the limit). The ordinary cutoff stays 25 MP and the result cutoff stays 8 MP. The retained memory is a cost on small machines. The cache releases it with other recycled planes. Sigmoid and the RGB-to-Lab conversion now share the existing 1024-pixel walk with unique input and plain global tone settings. The measured combined pass took 53.98 ms. Warm Mixer calls still took 1592-1647 ms. The five paired blurs alone move about 54.9 GB logically per step before any point work. The 500 ms target remains open.

Texture with Dehaze now takes the same cut without a crop as with one. A 510-pixel Texture halo plus 48 pixels for sharpening, aligned to 32 and at least 1024 on each available axis, changes the warm Texture input from 8288x5520 to 2966x2140. Texture takes 29.72 ms in that window. Clarity still requires the whole input. The reference render, export selectors and Dehaze light calculation were left alone.

## Coarse levels

Rejected reducing the RGB input before Mixer. A separate CPU probe used 1024x1024 alternating 4x4 blue and orange patches, Blue luminance -100, a separable [1,4,6,4,1]/16 reduction with replicated edges and scale-correct Mixer radii. Compared reducing the full Mixer output with running Mixer on each reduced input. Peak absolute linear RGB differences by level were as follows.

| Level | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Error | .831116 | .344602 | .913051 | .394266 | .327400 | .327400 | .327400 | .327400 |

This is an upstream counterexample, not a final Clarity image comparison or a measurement of the remapped Lab pyramid. No approximate pyramid was integrated. Drag and settled views use the same calculation at every level.

## Numerical checks

A 2x3 image exposed a pre-existing difference. Without a 3x3 stencil the CPU leaves lightness in the gradient plane. The GPU used zero, giving 5.1351557 against 5.1421337 in one channel. It now preserves lightness too. This explicitly changes that degenerate filtered GPU case. No proof of identical GPU exports for inputs narrower or shorter than three pixels.

The new Vulkan test exercises each of 8 bands, 3 channels and both endpoints at 1x1, 2x3 and 39x131, including a partial workgroup, a second blur band, black, saturated primaries and blown areas. After the tiny-image fix the strict linear-only probe encountered 52.983265 versus 52.98322. The new test applies the owner's linear-or-16-bit rule and checks alpha bits separately. Peak absolute float difference 9.918213e-5, peak clamped 16-bit difference one code. Existing tests and ceilings unchanged.

## Offscreen drag results

Release lx-app.exe --bench-zoom-drag on the D850. LX_ZOOM_DRAG=exposure, LX_BENCH_W=1920, LX_BENCH_H=1080, scale 1. LX_TEST_RENDER_ENGINE=native-vulkan or LX_GPU=off and LX_PIPELINE=native-cpu. Fresh process, data and library per edit. Medians in ms, in order Fit / 1.2x Fit / 2x Fit / 100%. The before column is the supplied external baseline. The sandbox column is diagnostic, not a paired claim. Ordinary Fit sizes 1174x782, 1408x938 and 2348x1563. Cropped Fit 1311x782. Peak working set in decimal GB where recorded.

| Exposure with | External before | Sandbox after | Steps per stop | Peak GB |
|---|---|---|---:|---:|
| GPU plain | - | 5.5 / 5.5 / 8.2 / 7.1 | 11 | 1.66 |
| GPU Mixer | 17 / 20 / 37 / 44 | 16.5 / 18.3 / 30.7 / 35.4 | 25 | 2.18 |
| GPU Mixer + radial | 23 / 28 / 58 / 56 | 22.3 / 27.6 / 53.9 / 49.2 | 25 | 2.39 |
| GPU Clarity + Mixer | 18 / 21 / 38 / 280 | 17.6 / 19.6 / 32.1 / 211.6 | 101 | 4.11 |
| GPU crop + Clarity + Mixer | 18 / 19 / 30 / 202 | 20.0 / 16.7 / 24.4 / 162.0 | 11 | 2.25 |
| GPU trio + Noise + Mixer | 19 / 20 / 45 / 356 | 20.8 / 24.2 / 38.9 / 295.1 | 11 | 4.65 |
| CPU Mixer | 39 / 52 / 148 / 115 | 42.1 / 52.2 / 154.5 / 118.0 | 11 | 4.17 |
| CPU Clarity + Mixer | - / - / - / 2190 | 51.6 / 65.2 / 175.7 / 1904.6 | 6 | - |
| CPU Texture + Dehaze | 23 / 28 / 60 / 1862 | 23.0 / 28.0 / 63.0 / 103.4 | 9 | - |

CPU combined rows had stage tracing enabled. Corresponding local before medians with temporary probes and four steps were 2189.4 and 1890.9 at unity. The GPU Clarity + Mixer run used LX_PIPE_MEMORY=1. Peak allocated pool 6,442,163,296 bytes, zero pool creations over steps 51 through 100 at **each** stop. No claim about total card usage or other long combinations. The app benchmark binary predates the sub-three-pixel gradient fix, which these sizes never select.

Only Texture + Dehaze meets its requested unity target. The exact whole Mixer still costs more by itself than the Clarity combination budget in the GPU probe. Clarity also reads the complete upstream Texture in the trio. At 2x Fit on CPU the traced 106.93 ms Mixer includes 51.13 ms in five paired scans, 11.58 ms HSB and 10.95 ms finish. The existing scratch already fits and is reused there. No standalone CPU arithmetic speedup. The radial path still reads scaled linear data for host composition. The extra measured cost over Mixer is 9.3 and 23.2 ms at 1.2x and 2x. This includes presentation and cannot be attributed entirely to blending. Single-edit regressions are not ruled out by cross-environment numbers.

## Paired GPU check

Seven alternating pairs with the same executable name in separate folders, Clarity + Mixer, 7 steps per zoom including the discarded first step. Memory logging enabled. The older binary contained temporary query instrumentation, disabled for this run. The short runs include cold clocks and cannot replace an external long drag. Values are medians of run medians [min, max] in ms.

| Zoom | Before | After |
|---|---:|---:|
| Fit | 22.4 [21.8, 23.1] | 20.8 [16.6, 22.5] |
| 1.2x | 22.8 [21.4, 25.4] | 22.8 [21.3, 24.1] |
| 2x | 44.6 [43.4, 45.1] | 39.9 [38.4, 40.8] |
| 100% | 299.3 [279.1, 305.9] | 220.6 [213.5, 235.9] |

First two rows level by the overlap rule. Peak pool identical in all 14 processes at 6,442,163,296 bytes. Median process peak 2.90 GB [2.74, 2.98] before and 2.88 GB [2.78, 3.20] after. This comparison covers only the combined GPU edit.

## Verification and open checks

- From luminexis, cargo build --offline --release -p lx-app. Before and after the tile change and after fusion, cargo test --offline --release -p lx-pipe --test gpu_twin colorequal passed 2/2 each time before adding the extreme probe. The strip equivalence test passed both input spaces. No timing probes remain in source.
- cargo test --offline --release -p lx-pipe -- --test-threads=1 passed 114 library and 9 initial integration tests. cr3_p807 hit an unwritable default scratch directory. Its executable passed 4/4 with CARGO_TARGET_TMPDIR redirected. All subsequent integration binaries ran with cargo test --offline --release -p lx-pipe --no-fail-fast and individual --test arguments, 113 passed, 2 missing OpenCL captures. With P534_ORACLE_DIR set to existing captures presence_twin passed 3/3 including the two missing checks. **242 distinct passed, 31 marked ignored**, zero doc tests. Counts use harness summaries. Two successes had interleaved output. Cancellation now tests Mixer as well, 11 additional checks, 46 total.
- cargo test --offline --release -p lx-app --lib --features gpu-memory-test --no-run then the resulting executable with --test-threads=1. 163 passed, 48 marked ignored, three failures looking for dtbridge.dll one directory too high. All three passed with LX_RUNTIME pointing to runtime/darktable, **166 distinct passed**. No DLL build or staging. App test peak 7.49 GB for the initial run.
- cargo test --offline --release --manifest-path ../ports/lx-op-colorequal/Cargo.toml passed 13/13 each at LX_THREADS=1, 8 and 32. Includes shipped captures, thread invariance, separate versus paired scans and scalar versus vector enter and finish, including all slider endpoints. No changed reference arithmetic.

Offscreen camera executable with --ignored --nocapture --test-threads=1, LX_TEST_POOL_NAN=1, LX_TEST_RENDER_ENGINE=native-vulkan, LX_CA_PHOTO, LX_CA_CASE, LX_ADDITION=sigmoid. Lens rows use LX_PICK_LENS with the Nikon D3 24-70 mm f/2.8E ED VR RAW LCP. No survey mode. Peak DE is the harness value for pixels above 1e-5 linear.

| Test | Photo and case | Comparisons | Peak DE |
|---|---|---:|---:|
| additions_camera_routes | D850 clarity mixer lens | 22 | 0 |
| additions_camera_routes | EXIF-turned OnePlus One clarity mixer | 22 | .00255 |
| additions_camera_routes | X100T texture dehaze | 22 | .00076 |
| additions_camera_routes | X100T mixer radial lens | 22 | 0 |
| additions_camera_routes | X100T clarity texture dehaze noise mixer lens | 22 | .00542 |
| crop_moves_under_every_edit | OnePlus One clarity mixer | 96 | 0 |
| crop_moves_under_every_edit | X100T mixer radial lens | 96 | 0 |
| crop_moves_under_every_edit | X100T texture dehaze lens | 96 | 0 |
| repair_moves_under_every_edit | D750 texture dehaze lens | 52 | .00427 |
| repair_moves_under_every_edit | X100T clarity mixer lens | 52 | 0 |

**Two extra repair runs failed** at worker/ca_tests.rs:913 before pixel comparison, OnePlus One mixer radial and X100T mixer radial lens. The test presets the expected GPU flag to true except for range. At step zero without any repairs the composited frame reports false. The route assertion remains intact. Radial repair movement is unverified. There were 502 comparisons in the ten passing invocations. No full permutation of cameras, all edits and profiles. No independent pre/post export byte matrix or Metal run.

The harness checked D850 SHA-256 around each bench process and each selected source around every camera invocation. Both bench corpus trees (188 files) matched before and after suite runs. Later wrappers included Mixer fixtures and Presence captures. External CR3 tests have their own hash checks on successful completion. The first interrupted CR3 cases did not reach their final assertions. No original was written.

## Performance guide section 9

- [ ] Original GPU Mixer pair green before and after. Port 13/13 at 1, 8 and 32 workers after. Full before/after suites at both worker counts not run. Two additional repair route failures above.
- [x] Existing lx-vmath lanes and scalar tails. Random special values including NaN and signed zero in the existing vector test, plus bitwise endpoint coverage.
- [x] cargo rustc --offline --release --lib on lx-op-colorequal with --emit=asm and -C codegen-units=1, zero calls matching call.*__mm256_.
- [ ] Scratch retained up to stated limits. No new pooled planes. Steady GPU check passed for Clarity + Mixer only. No proof of zero CPU allocations.
- [ ] No added serial image walk. 32-worker drag measurements only. Single-worker port tests were functional.
- [x] Neutral bypass and filter-disabled selection retained.
- [x] Point work in 1024-pixel strips. Window halo and seams exercised. Recursive Mixer scans still cover the full Clarity input.
- [x] No new result cache. Moment selection derives from existing radius, scale and filter keys. Fresh-view, crop, repair and Exposure changes tested with limitations above.
- [ ] Fit, detail, Loupe, crop, turns, full and resized exports sampled on Bayer and X-Trans. Band tests passed. Matrix incomplete.
- [x] Existing prewarmed pipelines, pooled storage, f32 recurrence and unchanged precise math helpers. No new readback. Radial still uses host composition.
- [ ] No new matched darktable timing comparison. External GPU sign-off, single-edit pairs, small-card simulation, Mac and byte-for-byte export matrix remain with integration.

Count the samples a reverse scan actually needs. For a 16-site recursive chunk, storing central inputs and forward outputs together cut workgroup storage from 32 to 16 KiB and a whole Mixer sample from 180.62 to 120.73 ms. No correction to the numerical limits.

No compiler crash or hung process. cargo clean --offline removed 5.2 GiB. Final task target size 0 bytes.

## Integration checks

The timings above come from a sandbox. The figures in STATUS are medians of three rounds (GPU) or two (CPU) outside it, old and new version in turn, fresh process per edit.

- **The two failed repair runs were a wrong expectation in the test.** Plain drawn masks without Clarity, Texture, Dehaze or Structure are composited on the host, as before this task. The test now expects that route and still fails if it changes. Mixer with a radial mask passes on the D850, X100T and OnePlus One, 52 comparisons each.
- 47 camera runs on five cameras pass: repairs, crops, turns, lens profiles, straightening, tone mappers, Defringe, highlight reconstruction, Effects, and four with NaN in reused buffers.
- Suites: engine 241, smaller parts 196, app 300 plus the one deliberate crash test, both timing gates. 24 of 24 exports identical to the version before.
- Single edits on the CPU and drags without further edits are level with the version before.
