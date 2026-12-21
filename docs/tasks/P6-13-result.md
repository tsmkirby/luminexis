# P6-13 Slideshow workspace

## Implementation

- Slideshow opens from Develop, Library, or the Window menu. Play Slideshow in the Window menu starts with the Library selection, or the filtered collection when the selection is empty. The setup view offers either source, Library order or shuffle, a 1–60 second hold, three backdrop colours, and optional captions.
- Full-screen playback hides the cursor. Space pauses or resumes, Left and Right step and pause, and Escape restores the originating workspace. Captions use the file name, catalogue rating, and XMP sidecar title when present.
- The saved history cursor is rendered through the existing Export path at screen size in sRGB. Playback maintains a bounded texture cache on the shared wgpu queue. A 450 ms shader transition blends the two aspect-fitted slides and their backdrop in linear light. Playback submits GPU frames directly for presentation. The current slide stays visible if the next full-resolution render is late.
- Skips cancel lower-priority prefetch and discard stale results. The newest requested slide takes priority over neighbours. Leaving or resizing cancels outstanding work and releases the old-sized cache.

## darktable reference

In the pinned darktable 5.6.2 source, `src/views/slideshow.c:193` renders the slide via the image export path, `src/views/slideshow.c:271` waits for ready slots, and `src/views/slideshow.c:283` prioritizes the current and forward slots. Entry and exit at lines 431 and 516 manage display dimensions and cursor state. Lines 670–749 define play, pause, manual stepping and keyboard shortcuts. The existing app export path supplies slide pixels. The new feature does not change the export numerical pipeline.

LUMINEXIS starts automatic playback when the user chooses Play, begins at the first item in its ordering, and holds the current frame if a full-size successor is still pending. Darktable uses a reduced mipmap while waiting in the path at line 587. Its Cairo presentation has no cross-fade for comparison to the new shader.

## Verification

- The offscreen workflow checks reverse selection order against Library order, the shuffled collection, a saved wheel-luminance edit, caption metadata, keyboard control and the mocked hold duration. It samples the midpoint against a CPU linear-light calculation at the 8-bit presentation boundary. The separate prefetch test verifies cancellation, target priority and rejection of an obsolete reply.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --test-threads=1` passed **81 tests** across 29 top-level targets with 17 existing ignores. SHA-256 matched before and after for all 267 checked paths, including both paths to the existing runtime DLL. [Suite log](../../target/p613/full-suite.log) · [Before](../../target/p613/full-before.json) · [After](../../target/p613/full-after.json)
- The final `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app -p lx-library --no-fail-fast -- --test-threads=1` passed **81 app and 23 Library tests**, with zero failures and 17 existing app ignores. SHA-256 again matched on all 267 paths. Builds used `CARGO_BUILD_JOBS=4` and workspace-local build and temporary directories. All UI checks were offscreen. No command reached the ten-minute hang threshold. [Final suite log](../../target/p613/final-suite.log) · [Before](../../target/p613/final-before.json) · [After](../../target/p613/final-after.json)
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --test slideshow_workspace -- --test-threads=1 --nocapture` passed at both `LX_THREADS=OMP_NUM_THREADS=1` and `8`. All four 1920 × 1080 PNGs matched byte for byte across worker counts. Both runs checked the synthetic source JPEGs and XMP sidecar before and after rendering. [One worker](../../target/p613/review-1.log) · [Eight workers](../../target/p613/review-8.log) · [PNG hashes](../../target/p613/review-hashes.json)
- Review captures at 1920 × 1080 are [setup](../../bench/work/slideshow-review/setup.png), [first slide](../../bench/work/slideshow-review/slide.png), [midway through the cross-fade](../../bench/work/slideshow-review/crossfade.png), and [saved edit](../../bench/work/slideshow-review/edited.png).

## Speed

| Workload | Median | p95 | p99 | Max |
| --- | ---: | ---: | ---: | ---: |
| 1920 × 1080 offscreen cross-fade, one worker | 1.486 ms | 2.978 ms | 4.574 ms | 6.296 ms |
| 1920 × 1080 offscreen cross-fade, eight workers | 1.394 ms | 2.611 ms | 3.756 ms | 5.522 ms |

Each unoptimized test run timed 145 changed frames across five fades on the RTX 4090 with Vulkan. The timing includes slideshow GPU submission, Slint composition and the offscreen GPU completion wait. Screenshot capture runs separately. A 60 fps frame has a 16.67 ms budget.

## Remaining

- A darktable OpenCL speed comparison requires an equivalent transition workload. The reference slideshow has no cross-fade.
- The shader comparison covers the 8-bit presentation output. A separate float-level `1e-5` gate would require an unquantized comparison target.
- A render already inside the existing synchronous pixelpipe cannot be interrupted. Its result is discarded after cancellation and the requested slide starts when the engine becomes available.
- Embedded titles require a catalogue metadata source. This implementation reads titles from XMP sidecars. A manually constructed JPEG exposure edit also failed in the existing saved-edit renderer because its JPEG history did not contain an exposure module. The JPEG test uses the supported saved wheel grade.
- Native window and pointer behaviour require an interactive window test. The checks for this task use offscreen surfaces.
- Video export is a proposal for a separate deliverable.

## Proposed STATUS row

| P6-13 | Slideshow workspace | Implemented | Full-screen Library selection or collection playback with saved edits, shuffle, adjustable timing, captions, and GPU cross-fades. |

## Proposed README text

Play a Library selection or filtered collection full screen from the Slideshow tab. Choose Library order or shuffle, set the time per slide, and select a backdrop and optional caption. Slideshow uses your saved edits at screen resolution and fades between photos. Space pauses or resumes, Left and Right change slides, and Esc returns to your workspace.
