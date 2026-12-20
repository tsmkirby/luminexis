# P5-19 Develop Loupe

## Implementation notes

- Read the complete Loupe section and ADR-003. The existing shared wgpu 30 device and offscreen GPU Slint renderer are available.
- The darktable bridge's persistent preview API accepts fit sizes only. A true full-resolution request must use its export pipe. The loupe will retain a full-resolution display texture and sample it directly on the shared device; pointer movement must never request a photo render or read pixels back.
- Baseline release check started offline in the worktree's own target directory.

## First release measurements (RTX 4090, Vulkan, 8 threads)

A real offscreen Slint frame was rendered to a GPU texture and waited to completion after each synthetic pointer event. 60 moves, no screenshot readback in timed samples. First Z includes the full bridge export and GPU upload.

- Leica M10 (5976×3984): first Z 1075.36 ms; move min/p50/p95/max 1.89/2.66/4.07/5.49 ms.
- Sony ILCE-7RM5 (9568×6376, 61 MP): first Z 3184.92 ms; move min/p50/p95/max 1.88/2.27/3.21/5.69 ms.
- Source hashes before/after matched: Leica 26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E; Sony 92D962578ABE59F686AE57016E87D5F81E03F17404BD1959AA9628BD5A52CA91. All engine work used copies in target.
- Inspected all three initial offscreen screenshots. The circle, ring and crosshair rendered correctly. Refined constrained placement so the configured diameter is preserved when the available stage can fit a circle clear of the pointer, and reserved the narrow stage controls above the photo.
- The offline release test binaries built successfully. Full suite and refined screenshots pending.

## Final implementation and verification

- Slint handles hold Z, Shift+Z latch with repeat suppression, Ctrl+Z Undo, pointer tracking during dragging, and 150 ms opacity animation (disabled with reduced motion). Settings persists 320, 480, 640 or 800 physical pixels, with 640 the default. Loupe does not consume scroll events. This branch's Develop canvas has a fit-only layout and lacks a photo wheel zoom handler.
- The GPU fragment shader uses integer textureLoad coordinates, one source pixel per output pixel. It draws the circular antialiased boundary, hairline, inner highlight, shadow and contrast-adaptive centre marker. Slint draws the 100% badge and loading state. The optional clipping overlay follows the canvas clipping toggle.
- Placement reserves shadow space and the narrow-layout stage controls, chooses the diagonal with room, applies 8 px hysteresis, and clamps to the stage. In a genuinely constrained stage the circle shrinks enough to keep the pointer clear.
- The worker uses RenderSize::Full for the bridge export, including current semantic adjustments and the grading stage. It encodes the linear CPU export into an immutable GPU texture in short row-chunk submissions. The baseline and latest edited source are retained separately. Pointer updates sample the resident texture and present via the shared Slint wgpu 30 device with no CPU readback. The pinned runtime rejects the early GPU preview split, so cold or newly edited full sources still incur bridge export and upload latency; a loading state is presented until the matching full frame arrives.
- Full release suite: `cargo test --offline --release -p lx-app -- --test-threads=1`, CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1. **48 passed, 0 failed, 10 pre-existing ignored** (including ignored audit/benchmark tests). New tests verify key handling and touch dragging, UI bounds, four corners/four edges, constrained geometry, settings persistence, exact known-pattern GPU texels, live edits and cached before/current toggles.
- Final offscreen images inspected: [middle](../readme/loupe-middle.png), [right](../readme/loupe-right.png), [corner](../readme/loupe-corner.png). All three show the 640 px circle inside the stage. Near the photo edge, the empty area outside the source image is dark, with no invented pixels.
- No GUI windows, no git commands, one worktree target directory. The read-only corpus and runtime junctions were used for reads only.

## Final release timing

RTX 4090, Vulkan, 1920x1080 offscreen Slint frame, reduced motion enabled. 60 synthetic moves, each followed by actual GPU rendering of the Slint frame and completion wait. The M10 final source texture logged 5976x3984.

- **M10 final:** first Z 625.88 ms; cached reopen 1.44 ms; pointer min/p50/p95/max 1.24/1.35/1.67/2.41 ms.
- **61 MP Sony initial release:** first Z 3184.92 ms; pointer min/p50/p95/max 1.88/2.27/3.21/5.69 ms. This was measured before the final 640 px constrained-placement refinement.
- **61 MP final rerun:** the application reported `Access is denied. (os error 5)` after bridge startup, with no path in the error. LX_DATA was under `luminexis/target/loupe-bench-sony`. Stopped the worktree's own lx-app process (PID 4196) and did not retry. The final M10 and full suite had already passed. No GPU fault was reported.

The initial Sony and final M10 pointer timings are well within a 16.67 ms display frame. The cold first-open times reflect the bridge's full export availability. A final-build 61 MP timing remains unverified due to the access-denied stop.
