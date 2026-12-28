# P8-82 — White balance row and neutral picker

Partial verification, 2026-12-28. Native Develop only. No bridge, new dependency, shader, platform API or desktop window.

## Behaviour

- Light keeps its 36 logical pixel row and both gradients. As Shot remembers a white setting by active photo path in memory. Auto starts the existing estimate. A separate button opens the camera and fixed presets and shows the chosen name, which elides. The keyboard menu has Up/Down, Return and Escape plus Left/Right stepping through tunings and presets.
- The drawn dropper, W and Tools > Pick a Neutral Color (also the command bar) enter a one-shot tool. Shift keeps it active. Space-drag and wheel stay in the stage handler. Entering takes over from hand or photo modes. Leaving Light, switching modes or entering an incompatible view dismisses it. Shift+W remains Masks. The inspector and touch handlers do not receive picker presses.
- Hover reads 25 displayed locations from PhotoFrame, using the published detail rectangle when zoomed, converts linear Rec.2020 to display sRGB and shows centre percentages. No new render or background task. A first GPU float access can still materialize a deferred frame.
- A weak reference to the open worker source permits a synchronous measurement with no decode. The same history setup and mask Registration as the native path undo crop, flip, lens warp and raw margins. Fit centres the measurement on the same pixel as the grid. The two transformed display axes give the approximate five-physical-pixel box. Minimum dimensions are 4 by 4 for Bayer and 6 by 6 for X-Trans, with at least four samples of each colour. Linear/JPEG, four-colour, monochrome, diagonal sensors and missing camera matrices have a disabled action and a reason.
- Bayer averages adjacent sampling phases with a separable [1,2,1]/4 filter on the box weights. This adds one site of support at each edge. The effective sample count is (sum w)^2 / sum(w^2). Black is subtracted per CFA site as for Auto. Reject any sample at 99.5% of usable white or higher to leave headroom for saturation. Reject any channel mean within eight codes of black (using white minus global black for that threshold). Reject a mean below ten sample standard errors, using the observed per-channel variance. This is an empirical noise guard, sensitive to texture too. It is not a calibrated ISO noise model. A failed measurement leaves the edit alone and allows another click.
- Picked(x,y) uses Auto's camera inverse and Bradford conversion without Auto's plausible-light bounds. It writes custom illuminant 7 and both coordinates, with offsets reset, then uses the existing uv shift. The enum payload travels in stored edits, transfer and sync, same_edit and MappedKey. The normal composed fields feed the existing CPU/GPU stages. No new cached picture.

## Verification

All cargo commands ran offline in luminexis with task-local temporary storage. Integration tests use isolated settings and a copied RAW with before/after SHA-256 verification. No desktop app was launched.

- `cargo test --offline --release -p lx-semantic --lib picked_light` passed 1 test. Running the resulting library test executable without a filter passed all 46. The new case checks copy, incremental sync, storage round trip and slider return to the picked white.
- `cargo test --offline --release -p lx-app --lib --test p882_white --no-run` built both targets. Running the library binary with `auto_wb::tests` passed 3/3, including a synthetic grey patch on coloured surroundings, eight orientation values with crop, saturated and black mosaics, and a noisy channel sample.
- `cargo test --offline --release -p lx-app --test p882_white white_row -- --nocapture` and direct runs of the same test executable with LX_GPU=off, LX_PICK_RAW and LX_BENCH_W/H/SCALE. Five configurations passed. Each opens a second process after flushing the catalogue and compares the restored render hash. Also checks physical button hits, W twice, Escape, Shift-click, grid size, hand and inspector transitions, camera preset then pick, history length, exact undo/redo frame hashes, As Shot twice with both offsets, crop drag, turn and mirror then pick.
- `cargo test --offline --release -p lx-app --test p882_white shared_white -- --nocapture` with LX_TEST_RENDER_ENGINE=native-vulkan and a direct run at 1340x860. Two configurations passed, including shared-device 100% click and redraw. Native Export reported GPU on the RTX 4090. The 100% test follows the subject at photo centre, since stage centre can land on a different, noisy patch.
- Twelve PNG crops with LX_PANEL_SHOTS set, all inspected individually at 100% and 150%. As Shot, Auto, High Temp. Mercury-Vapor Fluorescent, Picked, menu, corner. Corrected menu translation, centred focus stripe, missing check glyph, grid visibility and capture bounds. Captured before the final sampling-only adjustments. Row width 300 logical pixels. No separate narrower sidebar sweep.

## Speed and pixels

One release click including pointer dispatch, state commit and render scheduling, excluding completion. Hover is the mean of 100 warm pointer moves. Chroma is OKLab C of averaged linear Rec.2020 RGB. ExportFrame uses the full-resolution native export in linear Rec.2020. The export square covers the same scene area as the five Fit pixels across, rounded at the leading edge. Both values must be below 0.004. No timing comparison with darktable is implied.

| Camera and window | Hover ms | Click ms | Fit C | Export C | Central 5x5 export pixels C |
|---|---:|---:|---:|---:|---:|
| D750 CPU 1340x860 | 0.056 | 0.598 | 0.001452 | 0.002513 | 0.002129 |
| D750 CPU 1340x860 at 150% | 0.089 | 0.882 | 0.000614 | 0.001626 | 0.003192 |
| D750 CPU 1920x1080 | 0.107 | 1.193 | 0.001345 | 0.002004 | 0.001139 |
| D850 CPU 1340x860 | 0.111 | 1.036 | 0.002016 | 0.000333 | 0.014490 |
| X-T5 CPU 1340x860 | 0.058 | 0.605 | 0.000770 | 0.000624 | 0.002698 |
| D750 Vulkan 1340x860 | — | — | 0.001452 | 0.002513 | 0.002129 |
| D750 Vulkan 1920x1080 | — | — | 0.001345 | 0.002004 | 0.001139 |

The D850 central five export pixels alone exceed the target. This is a different, much smaller region than the roughly 49x49 sites measured at Fit. There is no guarantee that individual colours inside a textured patch are grey. CPU/GPU D750 patch chroma differed by less than 0.0000001. This is a chroma comparison, not a maximum linear pixel error.

Proposed guide addition — compare the same scene footprint and align pixel centres when measuring a picker across sizes. On the D750 at 1920x1080 the uncentred box gave Fit C 0.004111. Pixel centring plus averaging Bayer phases brought it to 0.001345 and full export to 0.002004. No change to the guide's parity ceilings.

## Performance guide §9

- [ ] 1/8 worker parity suite not run. The new measurement is a synchronous fixed-order loop and does not query thread count. The existing render ran at default concurrency.
- [x] No new full-frame CPU kernel. A scalar CFA walk accumulates three channel statistics for one click, with finite input checks. No eight-lane implementation or NaN/-0 SIMD test applies.
- [x] Assembly check not applicable. No SIMD intrinsics added.
- [x] No large allocation per frame, tile or band in measurement. Hover builds a 25-colour model. Existing deferred GPU float access is a separate first-hover risk.
- [x] No serial pass over a photo. 1/32 scaling of the small serial box does not apply.
- [x] Picker off does no sampling. The existing As Shot no-write path is unchanged.
- [x] No render strip, neighbourhood kernel or new tile boundary. Bayer measurement reads one extra site on each available edge for phase averaging.
- [x] xy is inside the preset used by edit comparison and the mapped key. Output changes, undo/redo and restart are tested with image hashes. No independent audit of all mask and presence checkpoint combinations.
- [ ] Route matrix incomplete. Fit, transformed picks, full export and a shared 100% click covered. See gaps below.
- [x] No new GPU stage to prewarm. The existing custom white stage runs on CPU and GPU. The click reads host mosaic data only.
- [ ] No equal-work darktable time or peak process/graphics memory comparison. This interaction has no matching darktable command for the full gesture. No GPU timing claimed from the sandbox.

## Remaining checks and limits

- Registration reuses the native mask transform, including LensGeometry. A real off-axis fixture with a known patch and verified active LCP or embedded distortion was not established. Rotated/cropped picks check successful editing, not a colorimetric reference for those poses.
- The shared zoom test verifies a 100% click and completed redraw. The separate unshared harness does not provide the shared zoom texture. No neutral-patch assertion at 100%, Loupe pixel test, resized export, band-seam comparison or whole-frame export/view equality. Fit and full export have different dimensions and reconstruction. The checks above measure the same patch in both.
- Clipped, dark and noisy rejection are exercised on synthetic inputs. No real black or clipped pointer fixture with a known noise floor. No four-colour/monochrome fixture run. No real multi-photo Library sync pixel run. Transfer and auto-sync are covered at the semantic and native-write boundary.
- No exhaustive conflict matrix for before/after, split, Masks, Loupe, pan and wheel. The tests exercise inspector, hand and crop transitions. No full application suite, matched pre/post WB slider drag benchmark, Metal build, darktable DLL differential or OpenCL comparison. This adds no darktable port.
- Only warm hover is timed. The existing PhotoFrame::rgb can trigger a first float download or materialization. Lens/profile history is resolved synchronously on click. A cold profile store can cost additional time. The session switch is keyed by file path, so a renamed photo has a separate memory.

## Changes at integration

- Auto and the preset menu are two buttons. With one split button, pressing "Daylight" applied Auto.
- The reasons for a disabled eyedropper are full sentences.
- New ignored test `picks_come_out_grey`: 25 picks across a real photo with crop, quarter turn and mirror. Each edit is rendered and the
  clicked 5x5 pixels measured. The picture 25 pixels beside the click is three to twelve times further from grey, so a wrong mapping would show.

| Photo | Extra | Median chroma | Worst | Slowest pick |
|---|---|---:|---:|---:|
| D750 | | 0.0015 | 0.0036 | 0.2 ms |
| D750 | camera profile | 0.0012 | 0.0031 | 1.0 ms |
| X-T5 | camera profile | 0.0008 | 0.0099 | 0.8 ms |
| EOS R5 | lens profile | 0.0015 | 0.0082 | 2.4 ms |
| EOS RP | lens profile | 0.0019 | 0.0257 | 1.7 ms |

  The highest values are few and probably come from sharp edges, where the sensor area and the drawn pixels do not cover exactly the same detail;
  this was not examined further. On the RP one of 25 places was refused.

After integration all suites ran: pipeline 207 passed, smaller crates 189, app 261. The one failure is the test that crashes on purpose.
24 exports are identical to the version before.
