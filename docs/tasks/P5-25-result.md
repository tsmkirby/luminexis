# P5-25 Canvas Navigator

## Done

- The Navigator defaults to 188 logical pixels wide, up from 152. Settings offers widths of 152, 188, 224 and 260 pixels and saves the selection alongside the Loupe settings. The Navigator fits within the photo stage and fades over 150 ms, with immediate changes under reduced motion.
- A bright outline with a dark edge marks the visible image area. The miniature is dimmed outside that area. When either side falls below 14 logical pixels, an 18-pixel crosshair marks the viewport centre. In both modes the indicator can be dragged from its current position and clicking elsewhere jumps to that point.
- The zoom readout sits in the Navigator footer while zoomed beyond Fit. At Fit, the stage button still opens the same Fit, Fill, 100% and 200% menu.
- Inspected all five final offscreen captures. The Navigator outline is readable on both photos, the crosshair is clear at 400%, and the frame and shadow stay inside the stage. [Leica M10 at 100%](../readme/navigator-100.png), [Leica M10 at 400%](../readme/navigator-400.png), [Nikon D750 at 100%](../readme/navigator-dark.png).
- The 640-pixel Loupe was captured at Fit on the same two photos. [Leica M10](../readme/loupe-light.png), [Nikon D750](../readme/loupe-dark.png).

## Measured

The release benchmark used the Leica M10 at 5976 × 3984 and rendered complete 1920 × 1080 offscreen Slint frames on the RTX 4090 over Vulkan. Each group ran 60 events against a resident full-resolution source. The timer included input dispatch and GPU completion, with reduced motion enabled. Screenshot readback ran outside the timed samples.

Times are min / median / p95 / max in milliseconds, before → after.

- Wheel near 100% — 1.4 / 2.4 / 2.9 / 3.3 → 1.3 / 1.4 / 1.8 / 2.4.
- Wheel near Fit — 1.4 / 2.2 / 3.0 / 5.0 → 1.3 / 1.4 / 1.8 / 2.4.
- Space-drag pan at 200% — 1.5 / 2.5 / 3.3 / 4.0 → 1.2 / 1.4 / 2.4 / 3.1.

Every measured wheel or pan step fit within one 16.67 ms frame before and after. The separate first 100% presentation, including the wait for full-resolution export and upload, was 1383 ms before and 1341 ms after. On the D750, the final build's slowest resident wheel or pan sample was 2.5 ms. Benchmark logs are `luminexis/target/p525-before.log`, `p525-after.log` and `p525-dark-zoom.log`.

The release `lx-app` suite passed with **59 passed, 0 failed, 14 pre-existing ignored**, excluding subprocess phases. The command was `cargo test --offline --release -p lx-app -- --test-threads=1` with `CARGO_BUILD_JOBS=8`, `LX_THREADS=8` and `LX_QUIET_CRASH=1`. The tests cover both sides of the marker threshold, jump mapping, rectangle and crosshair drag offsets, pan clamping, the actual zoom menu, and Navigator settings defaults and round-trips. The final log is `luminexis/target/p525-final-suite.log`.

The engine opened staged copies of both RAWs. The source SHA-256 hashes matched before and after. All builds, tests, and captures ran in this worktree without GUI windows, git commands, new junctions, access-denied errors or ten-minute timeouts.

## Open

The D750 Loupe crosshair is clear over the dark centre. The thin ring remains visible, with lower contrast along the dark right edge. The Loupe rendering was left as shipped. Timing covers GPU-completed offscreen presentation at a 60 Hz frame budget. Physical input devices and display scanout were outside this offscreen run.
