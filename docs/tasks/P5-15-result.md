# P5-15 result — inspector panel order

## Implementation

- The five intent cards (Light, Colour, Rendering, Detail, Optics) retain stable identities and their original control bindings. The Live wheel remains the introductory instrument above the card stack, as specified in the V2 anatomy.
- Each header has a six-dot grip, a focus outline, and Alt+Up/Down reordering. This includes the currently unavailable Detail and Optics modules. The header accessibility label includes the name, rank, count, disclosure state, and keyboard shortcut. A polite accessibility live region announces the new position and reset.
- The pointer drag uses a 5 px threshold, a floating header with the proposed position, an accent insertion line and destination gap, and 160 ms ease-out movement of neighboring cards. The original hit-test geometry remains stable during the animation. Edge scrolling allows access to offscreen cards; Escape cancels. Reduced-motion disables the transitions.
- The inspector retains its fixed width and independent scroll area. Neither the photo layout nor semantic state is involved in drag or order changes. Control commands reveal the appropriate card at its new position.
- The existing Touch sample settings directory also holds `panels` (per-user LOCALAPPDATA/LUMINEXIS on Windows, or the existing LX_DATA config location). It stores stable names in display order with each disclosure flag, written by the existing temporary-file/rename pattern. Unavailable/unknown names and duplicate entries are discarded on load; missing/new names are appended in default relative order with their default disclosure state.
- Settings → Reset panel order restores Light, Colour, Rendering, Detail, Optics and preserves each card's disclosure state. This reset is persisted.
- A new intent card should register its name/default disclosure state in PanelSettings and its corresponding stable ID, geometry, and Card bindings in the inspector. Settings from earlier app versions retain their recognized order through that registration.

## Verification

All runs used cargo offline, CARGO_BUILD_JOBS=8, LX_THREADS=8, LX_QUIET_CRASH=1, and the single worktree-local luminexis/target directory. The panel test RAW input was copied from bench/work/corpus/d750.nef into isolated scratch storage within the target. The fixture hash was checked by the existing CopiedRaw helper. No OS window was created.

- `cargo check --offline -p lx-app` passed.
- `cargo test --offline -p lx-app --lib controller::settings -- --nocapture` passed both the existing Touch sample test and new migration/round-trip test, including missing/removed/duplicate cards, moves and reset. `cargo test --offline -p lx-app --lib -- --test-threads=1` passed 26 tests (3 existing ignored, 0 failures).
- `cargo test --offline -p lx-app --test panels -- --nocapture` passed. LX_PANEL_GPU=1 also enabled the separate offscreen wgpu measurement process; LX_PANEL_SCREENSHOTS pointed to docs/readme.
- The integration test drove actual pointer and keyboard events through Slint. It verified Escape cancellation, provisional rank while dragging, committed order, both keyboard directions, reordering the unavailable Optics header, accessibility announcement text, and reset.
- Three separate processes verified fresh defaults, the customized order with Light and Colour collapsed and Rendering expanded after restart, and default order with those disclosure flags preserved after a second restart.
- The photo rectangle was exactly equal during all 20 drag input/repaint samples. Semantic state and the entire rendered RGBA buffer were equal before and after reorder. The test then rendered a different exposure and returned to the original exposure; the fresh output was bit-identical to the original full Fit display buffer (1217×814).
- Keyboard accessibility metadata and announcement text are tested headless. Native screen-reader delivery is pending the optional Slint AccessKit backend. The existing Cargo configuration disables Slint default features, so the new lx-app `accessibility` feature enables Slint accessibility explicitly. `cargo check --offline -p lx-app --features accessibility` stopped because `accesskit v0.25.2` is absent from the offline cache. The default offline build still passes; it cannot deliver the live region to an OS screen reader. Once the locked dependencies are cached, build with `cargo build --offline -p lx-app --features accessibility` and verify with the screen reader. No network access was attempted.

## Drag responsiveness

1920×1080, full-window offscreen presentation, development build, real D750 image loaded. Timing runs include pointer dispatch, Slint animation update, painting and (for wgpu) GPU completion wait.

| Renderer | Samples | Median | p95 | Max |
| --- | ---: | ---: | ---: | ---: |
| wgpu / RTX 4090 (Vulkan), preceding run | 60 | 7.74 ms | 13.00 ms | 14.32 ms |
| wgpu / RTX 4090 (Vulkan), final run | 60 | 14.26 ms | 16.49 ms | 18.27 ms |
| Software renderer, final run | 20 | 78.34 ms | 87.60 ms | 90.25 ms |

The production presentation renderer meets a 60 Hz frame budget at p95 in both runs. The unoptimized software screenshot fallback is appreciably slower. These are offscreen measurements rather than OS compositor/input-latency measurements.

## Screenshots

- [Default order](../readme/panels-default.png) — all five intent cards collapsed for visibility; the test independently asserts normal launch defaults (Light/Colour open).
- [Mid-drag](../readme/panels-drag.png) — Light moving to position 3, neighboring cards already displaced, accent insertion line and gap visible.
- [After restart](../readme/panels-restarted.png) — Colour, Rendering, Light, Detail, Optics; Rendering restored expanded.

The offscreen screenshots were visually reviewed. The existing Lensfun database warning and Filmic unused-function warning appeared during verification.
