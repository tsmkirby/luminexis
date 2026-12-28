# P8-81b — Tone Curve panel

2026-12-28 · Windows · native Develop · offscreen only

## Delivered

- The closed Tone Curve card follows Light. Its stable ID is 7. Settings retain the previous seven IDs, add the missing card after Light, and preserve an explicit new order on restart. Reset in the header clears the entire curve edit.
- Parametric has four standard rows, a shaded range between the engine evaluations at −100 and +100 for the hovered region, vertical dragging and three adjustable splits. Double-click a handle to reset all splits.
- Point has RGB, Red, Green, Blue, R/G and B/Y. The latter two have tinted backgrounds. Dots show active curves. Choose handling or reset from the options menu. Numeric In and Out use 0 to 255. Page Up and Page Down select a point, Insert adds one, arrows move it, Shift increases the step, and Delete removes an interior point. Alt gives finer dragging. The graph and points expose value labels to accessibility clients.
- Edits use SemanticState::set_tone_curve, the existing sync_slider path for live frames and commit_current for history. The Rust graph uses lx_grade::curve at physical pixel resolution. Slint binds the raster to edit/view, hover region, size, scale and histogram revision. The photo marker is separate. No new timer.
- Document::tone_curve_histogram returns the linear picture alongside the bins. The worker uses the existing idle advice queue behind renders. A revision token rejects superseded requests before rendering and before delivery. The input is requested only while the card is open, and its small stages stay cached between edits. The input key covers the loaded photo, profiles::Chosen including automatic lens generation, and same_edit with the user curve and live grade cleared. The analysis uses its own stock cache with a shared sensor prefix. There is no synchronous analysis in the UI.
- When the card is closed or its input is not ready, a Shift drag reads the displayed tone and looks it up through the curve. Otherwise photo sampling uses encoded Rec.2020 luminance for Parametric and RGB, the corresponding component for individual channels and Oklab lightness for the two colour curves. In normal photo mode Shift locks after 6 pixels. Vertical targets the pressed region or point, using RGB for R/G and B/Y. Horizontal keeps colour luminance. The forced touch modes, masks, inspector and Ctrl retain their existing routes.
- No engine mathematics, GPU kernels, bridge, dependencies, platform code, README or STATUS changes.

## Verification

All commands ran from the Cargo workspace or lx-app with the prefix `cargo test --offline --release -p lx-app`. Each isolated case used scratch settings and catalogue storage. The RAW fixtures check source hashes around use. No source change was reported.

| Arguments after the prefix | Result |
| --- | --- |
| `--lib -- panel_settings_migrate_and_round_trip tone_curve_auto tone_curve_marker_reads_input --nocapture --test-threads=1` | 3 passed each at default, LX_THREADS=1 and LX_THREADS=8. D750 321×214 input max absolute error 0, 16-bit code difference 0, all bins equal. |
| `--test curve_panel -- --nocapture --test-threads=1` | 2 passed, Headless and GpuHeadless. Real pointer and key events, 1920×1080, 1169×782 Fit. |
| `--no-fail-fast --test panels --test edit_sync --test profiles_panel --test colour_touch --test sharpening_panel -- --test-threads=1` | 9 passed and one incorrect expected order on restart. Corrected the expected swap of Detail and Rendering. Copy covered each group. Sync checked the curve on 20 destinations. |
| `LX_PANEL_GPU=1`, `--test panels --test curve_panel -- --nocapture --test-threads=1` | 3 passed including reorder, restart, reset and GPU reorder. |
| `--no-fail-fast --test photo --test loupe --test masks_panel -- --test-threads=1` | 3 passed. |

18 distinct tests passed across the final runs. The curve tests check the software frame hash and a 200×140 interior crop of the presented shared-device image. The resident GPU frame hash alone returned zero for both pictures. Tests cover region drag, Escape, slider cancellation, splits and reset, point creation and move, end movement, arrow nudge, typed Out, Delete, double-click, right-click, channel switching, R/G, handling, Auto, reset, open/close, Shift in both directions, RGB fallback, marker and undo. A release resumes hover at its new position. The test checks the pressed tone during the drag and revisits that pixel afterwards.

Reviewed all ten crops at 100% and 150% for closed, hovered Parametric, five-point RGB, Red and R/G. Adjusted header count clearance, tab alignment and spacing. The capture scrolls the expanded card into view and changes both physical dimensions and scale. Later test additions exercised more gestures without changing production code.

After integration all suites ran again: pipeline 207 passed, smaller crates 188 passed, app 258 passed. The one failure is the test
that crashes on purpose to check the crash report. 24 exports are identical to the version before. Exposure drags are level with it on
the graphics card (Fit 4.9 ms, was 4.7; 100 % 6.6, was 6.7) and on the CPU (18.2, was 18.7; 34.9, was 34.9).

## Speed

Last isolated release run, 40 real pointer moves in Lights at 100%, 290×290 graph. Wall time includes event dispatch, semantic update, live render request and explicit Rust graph rasterization to account for lazy evaluation. It excludes full-window paint, worker completion and GPU execution.

| Offscreen host | Min ms | Median ms | p95 ms | Max ms |
| --- | ---: | ---: | ---: | ---: |
| Headless | 0.1050 | 0.1601 | 0.3047 | 0.3636 |
| GpuHeadless | 0.1065 | 0.1685 | 0.2347 | 0.2485 |

Both isolated runs stayed below 0.5 ms. An earlier software run during another build reached 0.5612 ms maximum, with 0.2495 ms median. This is a panel measurement, not a GPU speed comparison.

## Performance guide section 9

- [x] Same histogram and retained input as the reference at 1 and 8 workers. No tolerance changes. No image kernel optimization in this task.
- [ ] CPU lanes and special values are outside this change. All photo mathematics use the existing engine.
- [ ] No new vector kernel to check in assembly.
- [x] No full photo allocation per drag. The stored 512×512 maximum RGBA float input needs at most 4 MiB plus 3 KiB for bins. The graph allocates a small RGBA raster per redraw.
- [x] No serial pass over the full photo. The worker bins a small Fit. Single and default worker correctness runs are above. No separate kernel timing.
- [x] Neutral processing remains the engine bypass. A closed card requests nothing.
- [ ] No new strip or neighbourhood operation. Existing Grade processing is unchanged.
- [x] Input key described above. Tests check that curve changes retain the histogram revision and upstream Auto followed by undo refreshes it.
- [ ] Fit, Loupe interaction, masks and export regressions passed. The full zoom, rotation, crop, band and Bayer/X-Trans matrix was not repeated for this UI-only change.
- [x] Shared-device app path exercised. Existing Grade shader and pool unchanged. No added GPU readback for the panel. Screenshot comparisons read back only in tests.
- [ ] No equivalent shipped darktable panel operation. Peak process and graphics memory were not instrumented. No device timing or equal-work darktable comparison claimed.

## Remaining checks and limits

- The headless platform does not run a screen reader. Accessibility labels and actions are present, but spoken output and the whole Tab sequence need a desktop accessibility pass. The no-window rule precluded that check.
- This host is Windows. Metal and macOS keyboard behaviour need a Mac. No new Windows dependency.
- An in-flight stale render may finish before the next request is served. Its result is discarded.
- The dedicated speed sample covers a region drag at Fit. Point-drag timing, other zoom levels, peak memory and the complete workspace suite remain unmeasured in this bounded panel run.
- Guide proposal for UI measurements: include the lazily evaluated raster in pointer cost and verify a presented crop on shared devices. An unchanged zero frame hash cannot establish pixel equality.

## Changes at integration

- The background picture took about 230 ms after every edit on a 45 MP photo, also with the card closed. Its small stages are now kept
  between edits (14 ms), and a closed card asks for nothing.
- The histogram behind R/G and B/Y counts lightness, the axis these curves use. It counted the three channels before.
- Tab labels are centred.
