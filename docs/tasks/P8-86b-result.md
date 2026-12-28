# P8-86b · Perspective guides and automatic correction

## Delivered

- Native Rust port of ashift’s unenhanced preview detector, line classification, guide construction, outlier selection and nmsfit. The detector uses safe per-call storage. The reciprocal in the binomial tail is computed directly. Vertical and horizontal selection share one local UCRT sequence seeded with 0x623. No global random state, bridge call or platform API.
- The detector and optimizer run on the document worker. Auto level changes Angle only. Auto fits the supported axes and leaves shear alone. Both reject unreliable fits without committing an edit. An absolute 12° limit, 45 slider units on automatic shifts, at least two thirds of each direction’s weight within 1.5° of its target and a 60% minimum on both rectangle fraction and inverse-projected source area are additional product guards. Manual controls keep part 1’s ranges.
- The CPU preview uses the document baseline and current lens settings, before the user warp, flips and crop, bounded by 1440 × 1440. It uses a temporary StockCache sharing the sensor input. Only selected lines and their dimensions and lens key survive for the current photo. User grading and exposure are excluded. The white-point estimate uses the 99th percentile sampled every eighth pixel with gain capped at 64. Gamma and a separable five-tap blur prepare the preview. The blur is separate from the oracle path. Without it the staircase of a noisy 2.862° test edge yielded 2.438°.
- Endpoints are normalized f32 pairs in the original post-lens plane. The overlay inverts orientation and the current full-resolution homography. Saved guides include their original axis. Verticals and Horizontals accept additional lines, Four lines classifies by nearest displayed axis. Dragging an endpoint requests live fits with a release commit. Right-click, Delete, Clear, Escape, undo, reset and reload are wired. Guide-only changes enter history but do not change the frame comparison. Perspective guides is appended to the sync chooser and excluded from Paste Previous.
- The app reuses part 1’s CPU and GPU warp. There is no new Windows-only dependency. Metal remains untested. Credits are in the port and the About dialog’s third-party notices. The LSD code has an AGPL-3.0-or-later notice, in addition to darktable’s GPL and Michael F. Hutt’s simplex permission notice. Review distribution obligations before shipping.

## Verification

All Cargo commands used `--offline`. Only offscreen windows were used. The shared runtime was untouched.

- `tools/p623_ashift_oracle.py <s4_dt_build> <target>/fit --fit-only` with UCRT64 Python produced seven identical 1/8-worker captures. Shipped libashift.dll SHA-256 `473e9cbad99ff03626f1429525561d16f65a42bfcca51fc33a548ca328b5cc5b`. The runner builds a separate oracle executable and isolates GCC temporary files.
- In `ports/lx-op-ashift`, `cargo run --offline --release --example fit_oracle -- <target>/fit` at LX_THREADS 1 and 8. All 400 records matched in order, endpoints, lengths, widths, weights, coefficients and classification/selection. Horizon 109 (0 vertical, 33 horizontal selected), architecture 150 (53, 35), ambiguous 136 (32, 27), blank 0, guided 4 and insufficient 1. All 30 accepted/refused outcomes and correction bit patterns matched on both captured and native lines. Maximum correction difference 0. The shipped Gaussian reciprocals and two-lane region moments matter because integer rectangle boundaries change the significance test.
- `cargo test --offline --release --lib --test structure` passed 8 + 3 at each of 1 and 8 workers. Known ±3.2° buildings with two shifts, both aspect directions, remaining line error below 0.1°. Noisy portrait and landscape level below 0.1°. Blank and degenerate inputs covered. The existing crop test covers the seventh fixture.
- `cargo test --offline -p lx-semantic` passed 49 + 2 + 3 + 3 + 12 including row isolation. The first semantic bridge tests guarded D750 size and modification time only. I did not take a separate SHA-256 before that initial invocation. The engine control tests include hashes. The subsequent search and panel tests used SHA-256 guards. The current D750 digest also matches the pre-existing corpus manifest.
- In `luminexis`, `cargo test --offline --release -p lx-app --test ashift_panel -- --test-threads=1` with LX_PANEL_SHOTS, LX_BENCH_W/H/SCALE at 1920×1080/1 and 1280×720/1.5, LX_THREADS 8 and 1 respectively, RUST_MIN_STACK=33554432. The default debug worker stack overflowed on the first attempt. Five tests passed per scale. The two workstation probes were run separately with `--ignored`. No visible OS windows. At 150% the Fit menu overlapped Done in the first capture. It now hides while Crop is open. The precision overlay uses the inverse transform at original resolution, with no integer endpoint rounding. There is no separate magnifier.
- Both automatic buttons and all three guide modes received actual Slint pointer events. The checks cover endpoint motion, undo, Delete, right-click on the segment, Clear, a subsequent turn, Escape, switching files, reopen and blank refusal. Clear and turn in this check use callbacks. The dark synthetic portrait uses levels 3 and 25 with a manual crop and all four turns in both mirror states. Level leaves all other fields alone and stays within 0.1°. The 901×601 grid gave 2.867° Level and 2.865° Auto versus 2.862°.
- The offscreen test executable ran `--ignored corpus_structure --nocapture` and `--ignored gpu_structure --nocapture` at 32 workers. LX_STRUCTURE_INPUT points to a manifest with index, SHA-256 and source path. LX_STRUCTURE_45MP selects the D850. CopiedRaw hashes the original around every run and the application opens only the copy. Search used embedded previews from 42 files with before/after hashes and a final recheck. One of the 21 selected files, Nikon Z 8 8-bit NEF (82df041542b8), failed before analysis with RawDecoder ByteStream out of bounds. No claim of support for that file.

## Visual review

The local shots/real folder contains 20 before/after sheets, each with a 1000 px wide rendering per side, three overview sheets, verified.txt and the final measurements. I reviewed every pair in the overviews. The right side is Auto after resetting Level. **In this first version only 2 of 20 opened photos changed with Auto** (see the last section). Level changed 3. The corpus probe checks the execution path and records refusals. Its passing exit status does not certify photographic coverage.

| Sheet and SHA-256 prefix | Visual finding |
| --- | --- |
| 20 Leica SL2 d00f05468793 | Brickwork and window uprights are slightly straighter. Modest crop, no obvious bend. |
| 30 X-S10 9419d1408ebf | Chart top and grid improve slightly, with no obvious stretching. |
| 6 Z 9 99d0fe24a38f | Plaza buildings still converge. Refused despite strong architectural features. |
| 10 X-T5 b2a067e7fda1 | Sloping solar panel grid unchanged. Multiple roof planes make a single correction ambiguous. |
| 11 EOS 50D 278f80205ffa | Patio siding and posts unchanged. A potential improvement was missed. |
| 12 EOS 5D III bca87871cd91 | Angled mirror and counter unchanged. The previous fit pulled the left edge sideways. |
| 17 iPhone 6s Plus 845fee4f09c8 | Backlit apartment blocks remain tilted. No additional distortion. |
| 28 X100 1f4aea4fa43d | Rock formation unchanged. The earlier automatic shift of −61.19 visibly stretched the landscape. |
| 29 X-E5 ff94e2e0d90b | Tower still converges. The previous fit cut off the top. The tighter limits preserve the roof. |
| 40 D2X 4d4b89f85bdf and 41 D4S c8256566c01e | Courtyard and chimney unchanged. Neither got straighter. No new bending. |
| 1, 2, 4, 7, 8, 19, 31, 33, 34 | Woodland, field, deck, hills, lawn, fence, rocks, small chart and mountain unchanged under Auto. Level alone chose −0.916° on the deck scene, which has a long railing. |

The 1.5° RMS guard and the final two-thirds consensus rule both accepted the same two files. Further tuning needs a labelled set of usable building axes and a breakdown of support, fit and area refusals. I stopped tuning after that bounded comparison.

## Speed

Release, 32 workers, 1920×1080 offscreen. Milliseconds from tool invocation or pointer move through worker completion and repaint. CPU ran Level first, GPU ran Auto first. The other command reused selected lines after Reset. D850 field and trees had no accepted correction, so those times measure refusal. The rows are single runs unless otherwise stated. No equal-work comparison with darktable is implied.

| Action | CPU | Vulkan diagnostic | Target |
| --- | ---: | ---: | ---: |
| D850 Auto level, 1126×750 | 241.99 | 583.19 | <300 |
| D850 Auto, 1126×750 | 149.99 | 304.87 | <300 |
| D850 first guide move, 1150×750 | 73.30 | 56.53 | <60 / <16 |
| D850 9 moves, median (min–max), up to 1174×750 | 30.75 (27.80–73.30) | 7.01 (5.03–56.53) | <60 / <16 |
| 20 photos Level median (range) | 258.26 (105.71–538.10) | unmeasured | <300 |
| 20 photos cached Auto median (range) | 122.80 (4.15–276.07) | unmeasured | <300 |
| SL2 accepted Level / cached Auto | 538.10 / 206.09 | unmeasured | <300 |

The first motion misses both budgets. All eight subsequent steps met them. Cold analysis and the Vulkan second action still miss. A process sample during the survey showed peak working set at least 2,176,270,336 bytes. Complete peak and device-memory traces were not recorded.

The debug build was cleaned before the release build. Final `cargo clean --offline` removed the builds but reported Access is denied on `target\tmp\Intel`. Cleanup stopped there. Final readable target size 63,402 bytes. Retained shots and evidence 61,016,024 bytes outside target. No command reached ten minutes.

## Performance guide §9

- [x] Oracle and port tests green at 1 and 8 workers. No tolerance changes. The additional preview blur is outside the exact detector.
- [ ] No new lx-vmath kernel. Scalar f64 Gaussian and region arithmetic preserve the ordering of the shipped detector. The existing eight-lane bicubic test passes. No new NaN/negative-zero lane test.
- [x] `cargo rustc --offline --release --lib -- --emit=asm=<target>/ashift.s -C codegen-units=1` in the port. Zero calls matching `call.*__mm256_`.
- [x] No full-image scratch per guide step. Cold analysis allocates small-preview planes and bins once per lens key. No image planes remain in the analysis cache.
- [ ] Parallel preview rows with lx-par. Histogram ordering, region growth and RANSAC are serial. No isolated 1 versus 32 timing for each stage.
- [x] No analysis for neutral rendering or while the panel is closed. A stale request is dropped before publication. In-flight LSD can finish its CPU work.
- [ ] Analysis operates on a whole small preview. The ordered connected regions cannot be split into independent tiles. No new strip operation.
- [x] Solved values use part 1’s existing stage keys. Guides do not affect the frame directly. Detection is local to one Document and keyed by lens options and lens profile. No direct lens profile invalidation test.
- [ ] Bayer and X-Trans Fit, crop and orientation exercised. No new Loupe, 100%, masked, band export or resized export parity run. The render path is unchanged.
- [x] Both presentation engines use the same CPU analysis and the existing pooled prewarmed warp. No GPU readback added. No independent shader for analysis.
- [ ] No equal-work darktable timing or device-memory comparison. The pinned oracle exercises fixture fits, not an interactive preview at the measured canvas size. Sandbox GPU figures are diagnostic.

## Open verification and recommendations

- Cold analysis and the first live frame need separate profiling. The isolated preview can repeat the full sensor reduction. The timings include worker queueing, render and repaint and cannot assign the gap to a single kernel.
- No explicit installed lens-profile pair, true underexposure bracket or camera-calibrated subpixel pointer reference was available in the fixtures used. The dark PNG and unedited RAW survey are partial evidence. Test the same physical lines with correction enabled and disabled. Coordinates are pre-ashift, not an inverse mapping through a changed optical profile.
- The app’s restrained policy can reject buildings with multiple vanishing directions. This is an accuracy and coverage tradeoff. Keep a mix of foliage, rocks and multi-plane architecture in the acceptance set.
- No macOS/Metal, interactive GPU comparison outside the sandbox, 32-worker oracle capture from darktable, exhaustive route suite or live cancellation stress test. GPU timing needs an unsandboxed repeat. No guide fit on a separate magnified canvas was implemented.
- Proposed guide addition: measure cold analysis, a second command sharing the selected lines, the first drag step and steady motion separately. A single median obscures a visible first movement delay.

## After review: a new acceptance rule

The engine above is unchanged. The rule that decides which correction Auto may use was replaced, because it asked uprights and level lines to
agree together. A building seen from an angle has two level directions, so nearly every building was refused.

- Auto tries both directions, then uprights alone, then level alone, and takes the first whose lines end up straight: at least 72 % of the
  selected line length within 1.5°. On 41 camera files buildings and interiors reach 0.75 to 1.0, trees, still lifes and machines at most 0.67.
- Auto level takes the roll solved together with the converging uprights, then the level lines.
- A single horizon is found from collinear pieces (45 % of the frame, one piece of at least 20 %). darktable's selection drops a direction
  with one or two lines.
- Result: 12 of 41 corrected, each looked at, none bent. Not corrected although a person might: a block against the sun (few lines), a scene of
  sloping roofs, a courtyard with rough walls, a hotel bathroom.
- The size used for all geometry sums was the sensor area. On diagonal Fujifilm sensors the picture is larger. Fixed for guides, Keep
  inside and masks, tested on two such files.
- Lines are looked for when the Crop panel opens and the app is idle. The 100 % view is not prepared while the panel is open.

Speed outside the sandbox, 0.7 s after opening the panel, press to picture: CPU 0.18 to 0.31 s, 0.45 at 47 MP. GPU 0.07 to 0.32 s, 0.43 at
47 MP. Guide drag GPU 5 to 7 ms (first step 43 to 78), CPU 27 to 31 (first 73). Still open: the first step, and the 47 MP file.
