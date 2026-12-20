# P6-02: the Library, L2: the Slint UI on `lx-library` (owner request, 2026-12-19)

**Builds on:** P6-01 (`lx-library`, commit `cc91509` on branch `library`). Read `docs/tasks/P6-01-result.md`: the API,
thresholds and what L2 needs.

**Design source:**
- README §4 "The Library: a place, not a grid";
- `prototypes/library-space.html` (the target look and behaviour);
- `docs/library-ideation-terra.txt`;
- the Develop v2 shell's visual language (`luminexis/crates/lx-app/ui/shell.slint`: Card/Chevron/Disclosure components,
  tokens).

The owner wants every UI decision to be both innovative and intuitive. Match the prototype.

## Scope (`lx-app`, Slint)

1. **Library mode in the app shell**, switchable with Develop (keyboard shortcut plus a header control). Opening a
   photo goes to Develop, and returning keeps the position.
2. **Time River** (the default view):
   - days and sessions as tributaries left to right;
   - rating and flag set the vertical position;
   - scrub and drag;
   - zoom with level-of-detail clusters.
3. **Burst decks:** stacked; expand for side-by-side comparison. The same decks appear in Develop's filmstrip if a
   filmstrip exists (otherwise note it).
4. **Culling, keyboard-first:**
   - rate 0–5, pick, reject, colour labels;
   - next and previous, next-unrated;
   - undo and redo;
   - the decision-funnel filter bar;
   - a grid/list view one key away.

   Use the P6-01 culling model. Do not reimplement it.
5. **Colour Constellation:** photos placed by their stored OKLab signature (from P6-01), with hover and selection. A
   basic version is fine; similarity search is out of scope.
6. **Import:** pick a folder (headless-testable path injection for tests), show progress and cancel, reference files in
   place, and write no sidecars.
7. **Scale and accessibility:**
   - only visible thumbnails are requested (P6-01 visible-first API);
   - interactive at 50k (synthetic catalogue);
   - reduced motion;
   - non-colour status cues;
   - accessible labels.

## Acceptance

- Headless tests for the view-model logic (navigation, filtering, culling keys, mode switching).
- Offscreen screenshots of the Time River, an expanded burst deck, culling with the filter bar, the grid and the Colour
  Constellation, using a synthetic or copied-corpus catalogue. **No GUI windows on the owner's screens:** offscreen
  rendering only, as the existing screenshot tests do. Save them to `docs/readme/` as `library-*.png` and compare them
  side by side with the prototype in the result.
- Existing `lx-app` tests pass. Originals are hashed before and after.

## Rules

- No git.
- `cargo --offline`.
- Keep `CARGO_BUILD_JOBS=8` and `LX_THREADS=8`.
- No GPU twin work. If the app's GPU preview path runs in tests, keep it as is.
- Python at `C:/msys64/ucrt64/bin/python.exe`.
- Report in `docs/tasks/P6-02-result.md`, written as you go.

## Owner decision, 2026-12-19 (ADR-003): this governs the views

- **Our own wgpu code renders** the Time River, the Colour Constellation and burst-deck comparison: instanced
  thumbnails, level of detail and our display encode.
- **Slint shows the result** as a GPU texture and owns the chrome (panels, controls, filter bar, input, focus,
  accessibility).
- **Do not build these views from thousands of Slint elements.**
- **Check texture sharing first:** wgpu texture sharing with Slint at our pinned wgpu version, without forking Slint.
  Report frame time at 50k items.
- **GPU safety:** bounded shader loops, short submissions, small tests first, stop on any fault.

## P6-02b: Opus review of 60a835b (2026-12-19). This governs the next run.

**Works:**
- mode switching;
- the funnel and filter bar;
- the inspector;
- culling keys;
- import with cancel;
- decks feeding the Develop roll;
- tests (32 lx-app, 8 lx-library).

**Must change:**
1. **ADR-003 violation.** The Time River is a Slint `for` repeater of Rectangles (`ui/shell.slint` ~632). Re-implement
   the Time River, the Colour Constellation and burst-deck comparison as **our own wgpu renderer**: instanced
   thumbnail quads from a GPU thumbnail atlas, LOD clusters when zoomed out, and visible-first atlas streaming from
   P6-01's thumbnail cache. Present the result inside Slint as a GPU texture.
   - Slint 1.19.1 is cached; check its wgpu interop (Slint's `unstable-wgpu-*` image import, or a renderer
     notifier/underlay) against the workspace's wgpu 24 without forking Slint.
   - If the versions are incompatible, report precisely and propose the smallest documented option.
   - Slint keeps the chrome, input routing and accessibility labels (an accessible list mirror of the visible items).
2. **Prototype fidelity** (`docs/readme/library-comparison.png`, left is the prototype):
   - a dense river showing many shoots at once, with depth;
   - decks as fanned stacks with offset copies;
   - rating lifts and rejects sink, along a ground line;
   - the time strip as per-photo coloured ticks, not a gradient;
   - styled key chips in the keyboard map;
   - the prototype's typography and spacing.

   Match the prototype unless the README's orthographic default conflicts; say which you chose and why.
3. **Speed is the owner's number-one goal:**
   - measure GPU frame time for the wgpu views at 50k items (offscreen render-to-texture with timestamps, no window);
   - measure end-to-end input to texture;
   - keep the UI thread free;
   - targets: frame time at most 8 ms (120 Hz) at 50k, and scrub and zoom without hitches.

**Rules unchanged:**
- no windows;
- offscreen screenshots, regenerated afterwards for the side-by-side;
- GPU safety: bounded loops, short submissions, small before large, stop on a fault.
