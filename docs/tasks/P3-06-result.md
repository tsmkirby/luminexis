# P3-06 result — Develop photo interactions

## What shipped

- **Inspector** opens with `I` or the footer toggle. The loupe reports Rec.2020 linear luminance in EV relative to 0.18, the hue band, per-channel clipping, and Global mask membership. Arrow keys move the probe by one render pixel, or ten with Shift. Clicking opens two to four live Basic rows with the same typed entry, Alt-fine drag, and double-click reset as the main panel. Moving or opening the inspector leaves the edit unchanged.
- **Tone Touch** opens with `T` or the footer toggle. A vertical drag locks the press pixel’s zone, highlights matching pixels from the press frame, and shows the live control value beside the pointer. Release records one edit. Up and Down adjust the probe’s zone in registry steps, with Shift multiplying the step by ten. Undo and reset use the Basic controls’ history path.
- **Variation strip** opens with `V` on a focused Basic control. Five tiles show exact values at offsets of −2 through +2 registry steps, clamped to the control range. Scroll changes the displayed step. Left and Right select, Enter or a tile click applies, and Esc dismisses. Each tile displays its own rendering or error state.
- **Terra review fixes** include the top-bar Command affordance, explicit relative and absolute command previews, the Enter/Esc hint, a compact WB menu with a check and a keyboard focus row, 6 px change dots, and muted panel text at `#a8a8a8`. The Live Wheel and history placeholders are compact, the surround cycles through black, `#777777` grey and white with grey as the default, and the top bar labels latency as `input → frame`.
- **Release reuse** compares semantic values, WB state, and the loaded baseline while ignoring the version counter. A matching displayed frame becomes the committed frame immediately. A matching in-flight frame can finish normally, and superseded revisions cannot overwrite the displayed state.

The inspector and affected-area mask share one zone classifier. It uses the tone equalizer’s luminance regions from `CONTROLS.md`, with the black boundary at −5.5 EV relative to 1.0, the shadow boundary at −3 EV, and the white boundary at −1.5 EV. The Exposure-to-Highlights boundary is halfway in EV between 0.18 and the native −2 EV highlights centre. The readout expresses all sampled EV values relative to mid-grey.

## Strip presentation and memory

The strip shows five side-by-side native-pixel crops around the last probe position, or frame centre before a probe is placed. The worker renders the complete 1600×1069 fit frame for each tile in sequence through the existing cached preview pipe. The display crops the five full frames to the tile viewport. Scrolling, changing the control, or closing the strip invalidates the previous generation. The worker checks the revision between tiles and the controller checks it before showing a result.

The live edit and original Before view share one float buffer at load and retain at most one steady-state float frame each after editing, about 26 MiB per frame at this fit size. The strip retains display pixels and hashes only. The worker drops each variant’s float frame after encoding.

## Offscreen evidence

- [Inspector loupe](../ui/shots/p3-06-inspector.png)
- [Tone Touch with the Shadows overlay and +40 readout](../ui/shots/p3-06-tonetouch.png)
- [Five Shadows variations](../ui/shots/p3-06-variation.png)
- [Basic panel and chrome after the review fixes](../ui/shots/p3-06-basic.png)

`cargo test -p lx-app -p lx-semantic` passed. The new test compares known-pixel readouts to the float data, checks one- and ten-pixel probe steps, and drags Shadows and Whites to +40. It also checks release reuse, undo/reset, wheel and control changes in the strip, Esc preserving state and history, and bit-identical render hashes for the tile, the applied variation, and a direct commit of the same value. It verifies all five tile sources are full fit size and checks the NEF’s SHA-256 before and after the run. All UI tests and screenshots ran offscreen.

## Latency

Measured with `cargo run --release -p lx-app -- --bench-latency` on the Nikon D750 corpus NEF, with an i9-13900K, the CPU darktable preview pipe, and a 1920×1080 offscreen software window. Drag and strip times include painting the offscreen window. Release was timed once the matching full-fit frame was already displayed.

- Drag input to first visible frame, 20 samples — **61.2 ms p50, 65.9 ms p95**.
- Release to committed visible frame at an unchanged value, 20 samples — **0.0 ms p50, 0.0 ms p95** at the benchmark’s 0.1 ms reporting precision.
- Strip open to first visible tile, five samples — **38.6 ms p50, 39.0 ms p95**.
- Strip open to all five visible tiles, five samples — **163.0 ms p50, 225.0 ms p95**.

## Open issues

- The bridge’s preview render call is synchronous. A superseded strip generation stops between tiles and its in-flight result is discarded when the call returns. Immediate in-flight cancellation would require a bridge API change.
- The staged darktable runtime reports a missing Lensfun database during startup. The tests and benchmark completed with the staged runtime.
