# LUMINEXIS

LUMINEXIS is a GPL-3.0 RAW photo editor written in Rust. Its premise is simple: **darktable's image processing is
proven; its interface is not where most photographers want to live.** LUMINEXIS keeps darktable's processing exactly
(ported to native, multithreaded, GPU-accelerated Rust and checked against darktable bit for bit) and puts a new,
innovative and intuitive experience on top of it.

**Status:** early development, December 2026. darktable 5.6.2 runs live through `lx-dtbridge` as both the engine and the
numerical oracle while its modules move to native Rust and the GPU. Today's priority (owner) is to close every open
issue on the modules already ported before porting new ones, and to bring every darktable module up to spec before
adding features. See "Engine status" and `docs/PORT-FOCUS.md`.

## Application design

### 1. Proven processing, kept exact
- **darktable is the reference, not an inspiration.** Every module is ported from darktable 5.6.2's source and gated
  against the **shipped darktable build**, at tolerance 0 wherever the arithmetic is defined: committed parameters,
  coordinate maps and every pixel lane.
  - Where darktable's compiler reorders maths or uses vector and approximate instructions, the port reproduces that
    exactly, from evidence (disassembly, compiler dumps, proven tables), never by guesswork (`docs/PORTING.md`).
- **Then it is made faster.** Each exact CPU port is multithreaded without changing a bit. It then gets a GPU twin
  inside an approved accuracy gate, and the target is darktable's best (OpenCL) speed or better (ADR-002, "total
  efficiency": UI and processing together).
- **What darktable lacks is borrowed or built**, never mixed into the parity path (`docs/SOURCING.md`):
  - **from GreyCard:** masks and AI masks, AI denoise, DNG opcodes and DCP, gamut compression, camera matching;
  - **built here:** ChromaScope colour intelligence, the edit store, the library.
  - Each addition is an explicit, versioned option. With it off, output still matches darktable.

### 2. An interface that hides the machinery, not the power
darktable exposes about 90 modules with their own vocabularies. LUMINEXIS exposes **intent**:
- **Semantic controls:** Lightroom-familiar controls (Temp, Tint, Exposure, Highlights, Shadows, Whites, Blacks,
  Vibrance, the Color Mixer, tone curves, grading) map to darktable's modules underneath (`lx-semantic`,
  `docs/ui/CONTROLS.md`). The user never has to know that "Shadows" is a tone-equalizer band.
- **Rendering characters:** darktable's tone mappers (AgX, Sigmoid, Filmic rgb, Base curve) are presented as looks to
  compare side by side as real renders, not as parameter sheets.
- **The design rule:** every UI decision must be **both innovative and intuitive**. Where an idea would cost
  intuitiveness, the UI falls back to the Lightroom convention.

**Develop.** The first image is the accepted v2 design, an interactive prototype (`prototypes/develop-v2.html`); the
other two are the real app (`lx-app`, Slint, rendering through darktable). Sample photo: Nikon D750, CC0.

![Develop: the v2 design prototype, with the Live wheel, colour-relationship advice, and the tone and colour strips](docs/readme/develop-prototype.png)

| Real app: edits shown on both strips (at rest) | Real app: adjusting Blue's saturation (ring) |
|---|---|
| ![Tone edits on the tone strip; colour edits shown by the dots' positions and colours and by the panel swatches](docs/readme/app-v3-strip-edits.png) | ![Saturation ring on the strip dot and the panel swatch while adjusting, with the hover readout](docs/readme/app-v3-sat-adjust.png) |

| Real app: colour touch (Red saturation) | Real app: tone touch (Shadows) |
|---|---|
| ![Colour touch in progress on the photo](docs/readme/app-v3-colour-touch.png) | ![Tone touch in progress on the photo](docs/readme/app-v3-tone-touch.png) |

| Real app: collapsible cards (chevron, summary of changes, change count) |
|---|
| ![Light and Rendering collapsed to their summaries, Colour open with its swatches](docs/readme/app-v3-panels-collapsed.png) |

The colour strip is manipulated directly: drag a band's dot up or down for luminance, left or right to move its hue
toward the neighbouring colour, and use the wheel or Shift for saturation. A ring shows only while saturation is being
adjusted. Each dot, and its larger swatch in the Colour panel (same controls), is filled with the band's resulting
colour. Values show on hover, and absolute numbers are under Precise values.

### 3. Touch the photo, see before you set
Editing happens on the image as much as on sliders:
- tone touch, colour touch and Shift for the curve (see the gesture table below);
- hover markers that show where a pixel sits on the tone and colour strips;
- a variation strip of real renders around the current value;
- a Live wheel that grades shadows, midtones and highlights, and suggests colour relationships from ChromaScope's
  analysis;
- an edit river of the whole history, with pins and branches;
- a command bar ("shadows +20").

**Every preview is a real, full-resolution render: never a reduced-resolution proxy.**

### 4. The Library: a place, not a grid (engine and first UI built)
The Library is built here, not ported. darktable's lighttable is a grid; LUMINEXIS treats the catalogue as a space you
move through. Prototype: `prototypes/library-space.html`; ideation: `docs/library-ideation-terra.txt`.
- **Time River (default):** shoots flow left to right as a timeline that you scrub and drag. Days and sessions form
  tributaries, and rating and flags give the vertical position, so a whole trip reads at a glance.
- **Burst decks:** bursts and brackets stack as decks that expand instantly for side-by-side comparison. The same decks
  appear in Develop's filmstrip.
- **Fast culling, keyboard-first:** cull 2,000 shots without the mouse (rate, flag and reject with single keys). A
  decision funnel filters every view. A searchable grid/list is always one key away, so speed never depends on the
  spatial view.
- **Colour Constellation (discovery):** the catalogue arranged by each photo's OKLab colour signature, extending
  ChromaScope's point cloud. It finds harmonious sets, outliers and series by colour rather than by filename.
- **Similarity (opt-in, local AI):** "more like this" from on-device embeddings; never uploaded.
- **Built to scale:**
  - 50k photos with GPU instancing, cached thumbnails, level-of-detail clusters when zoomed out, and only what is
    visible rendered;
  - reduced-motion and an orthographic default (no forced camera travel);
  - screen-reader labels and non-colour status cues.
- **Originals are never touched:** import never moves files by default; edits, versions and snapshots live in the app's
  own store, never as sidecars beside the originals.

![Library Space prototype: the Time River with burst decks, keyboard map and photo details](docs/readme/library-time-river.png)

*Library Space prototype (`prototypes/library-space.html`, generated sample library, no real photos). Shown: the Time
River view. It also offers Colour constellation, Decision lanes and Grid views.*

**Built (2026-12-19):**
- **`lx-library` engine (P6-01):**
  - SQLite catalogue with migrations;
  - read-only import with move detection by content hash;
  - embedded-preview thumbnails cached in the app's own store;
  - day / session / burst / bracket grouping;
  - the keyboard culling model with undo;
  - OKLab colour signatures.
  - At 50,000 photos a filter takes 25–51 ms and next-unrated takes microseconds.
- **Library UI (P6-02):**
  - Library/Develop modes (F2);
  - the Time River, burst decks, decision funnel, Grid and Colour Constellation;
  - folder import with cancel.
  - The river is drawn by our own wgpu renderer (ADR-003) and shown in Slint.
  - **Speed:** input to presented frame at 50,000 photos is **4.1 ms** (wgpu 30, zero copy).
  - **Next:** closer fidelity to the prototype.

![LUMINEXIS Library: the Time River in the app](docs/readme/library-river.png)

### 5. Colour intelligence (ChromaScope)
ChromaScope's analysis is ported to Rust (`lx-chroma`; it matches the Python oracle exactly on discrete outputs and within f64 tolerances such as 1e-5° on the wheel for continuous ones). It feeds:
- the vectorscope cloud in the Live wheel;
- the six colour relationships (complementary, analogous, split-complementary, triadic, tetradic, square), with
  advice that previews on hover;
- the colour strip;
- later, Colour Constellation and series consistency.

### 6. Later, by design
- **Masks** from GreyCard, as local adjustment layers (`docs/design/MASKS.md`).
- **The Lightroom-style tone curve** on darktable's rgb curve engine (`docs/design/TONE-CURVE.md`).
- **Rendering profiles:** generic → maker → model, with JPEG matching (`docs/design/RENDERING-PROFILES.md`).

All of these wait until the ports are up to spec.

## The Develop UI (v2, accepted design)
The accepted interactive prototype is `prototypes/develop-v2.html`, and the design record is `docs/ui/V2-DESIGN.md`.

**Layout:**
- the photo stage with a selectable surround (18% grey by default);
- a calm right column: the **Live wheel** plus Light, Colour, Rendering, Detail and Optics cards, each summarising what
  changed;
- a compact **tone strip** (live histogram, five equal-width draggable zones on an even-zone EV axis) and **colour strip** (the photo's hue density, eight
  evenly spaced band dots: ↕ luminance, ↔ hue toward the neighbour, wheel saturation), side by side;
- a full-width **edit river** (scrubbable history with pins and branches);
- on ultrawide screens (aspect > 1.9), the strips and a **vertical** river move to a left column the same width as the
  right one, and the stage buttons sit centred over the canvas in the top bar.

**Touching the photo:**

| Gesture on the photo | Effect |
|---|---|
| Drag ↕ | **tone touch**: the Basic zone (Blacks…Whites) under the pointer |
| Shift + drag ↕ | **tone curve**: the region or point at that tone (planned, `docs/design/TONE-CURVE.md`) |
| Drag ↔ | **colour touch**: saturation of the bands that make up that colour |
| Ctrl + drag ↔ | colour touch: hue |
| Shift + drag ↔ | colour touch: luminance |
| Alt + any drag | fine adjustment |

- **Feedback:** a readout appears at the pointer. **No mask is drawn while editing**; the Range toggle (Q) shows the
  affected range on strip hover only.
- **Hover markers:** hovering the photo marks the pixel's tone and colour on the strips.
- **Touch sample** (Settings): Pixel, **3×3 (default)**, 5×5 or 10×10.
  - Tone uses averaged linear brightness.
  - Colour moves the bands **in the ratio of the colours under the pointer**.

**Also:**
- **Compare characters:** a canvas-filling 2×2 grid of real renders (AgX, Sigmoid, Filmic rgb, Base curve).
- **The variation strip:** five real renders at −2…+2 steps.
- **The inspector:** a magnifier readout of the pixel.
- **Before/after:** a split view (Y), or hold `\`.
- **Clipping view.**
- **The Ctrl+K command bar.**
- **Live wheel:**
  - the photo's hue cloud, verified against ChromaScope;
  - S/M/H grading handles drive **`lx-grade`**, LUMINEXIS's own grade (P5-14):
    - it runs after the tone mapper and grades on ChromaScope's wheel itself, so a handle moves colours exactly where
      it points;
    - held-out direction gates: photos 1/2,400 misses, grey ramp 0/360;
    - zone leakage 44/44 within bound;
    - GPU twin within 1.9e-6;
    - handle to presented frame on a real RAW **3.9 ms at Fit, 12.9 ms at full resolution** (wgpu 30, zero copy);
  - ChromaScope's six colour relationships with fit %, and advice that is **render-verified to raise the fit**, shown as
    before → after, previewed on hover and applied on click.

**In the Slint app** (`lx-app`): the v2 shell, stage 2 (P5-05, verified by DeepSeek P5-05v):
- **Tone and Colour strips (P5-16):**
  - 1,024-bin histograms measured over every pixel and drawn at native resolution with anti-aliased edges (11 ms at
    Fit, off the UI thread);
  - the Live wheel's hue cloud uses ChromaScope's normalised chroma scale again (a regression had packed it under the
    S/M/H handles).
- **Reorderable inspector (P5-15, owner requirement):**
  - drag any module card (Light, Colour, Rendering, Detail, Optics) by its handle, or press Alt+↑/↓;
  - the order and the collapsed state persist across restarts;
  - the Live wheel stays pinned at the top;
  - reordering is presentation only, and the render stays bit-identical;
  - dragging takes 1.2–2.8 ms p95 per frame.

  ![Inspector cards reordered by the user, kept after a restart](docs/readme/panels-restarted.png)
- **Added:** hover markers on the strips; Touch sample (3×3 default) in Settings; 344 px side columns; centred stage
  controls on wide screens; and the camera title.
- **Photo area:** 48% of a 1920×1080 window, 56% at 3440×1440.
- **Slider latency:** 47 ms p50 at viewport Fit.
- **Tests:** all pass, including the rotated-frame GPU parity test (fixed in P4-24).
- **Next:** faster colour touch (143 ms), colour-relationship fitting in `lx-chroma`, and value and label polish.

## Engine status
- **Live swaps** (`lx-pipe`): Rust exposure and sharpen run inside darktable's own pixelpipe, **bit-identical** to stock.
- **The native GPU editing pipeline** (`lx-pipe/src/gpu`, wgpu 30; one GPU device shared with the Slint UI, so frames reach the screen with no CPU copy, ADR-003): twins with approved accuracy gates for rawprepare,
  temperature, highlights (clip, opposed), colorin, exposure, toneequal, colorbalancergb, colorequal, rgbcurve, sharpen,
  sigmoid, AgX, Filmic rgb (with highlight reconstruction), Base curve (with exposure fusion) and the display encode.
  - **Split point:** darktable's demosaiced image is cached once per photo.
  - **Live GPU frames in the app** still need the channelmixerrgb twin (colorin's and toneequal's are done). The GPU path
    starts after demosaic because darktable runs exposure before colorin and white balance (the ADR-002 correction).
    Until those twins land, the app renders through the bridge.

## Module port status

| Module | Rust port vs darktable 5.6.2 |
|---|---|
| exposure, sharpen, sigmoid, rawprepare, temperature, colorin (matrix paths) | **bit-exact** |
| AgX | **bit-exact**; one case is undefined in darktable itself |
| ChromaScope core (`lx-chroma`) | matches the Python oracle: exact on discrete outputs, 1e-5° wheel / 1e-6 histogram tolerance on continuous ones |
| Base curve | **parity**: bit-exact on the CPU (all 73 defined pixel cases, 74/74 alpha, both thread modes; one case undefined in darktable itself); GPU twin incl. exposure fusion passes its gate at 0.69 ms full resolution vs darktable's 18 ms OpenCL, fusion 19.7 vs 152 ms (P4-66) |
| Filmic rgb | **parity**: bit-exact on the CPU (197/197 commit and pixels, both thread modes, highlight reconstruction threaded); GPU twin incl. reconstruction passes its 1e-5 gate at 7.1 ms full resolution vs darktable's 22 ms OpenCL, 158 vs 365 ms with reconstruction (P4-65; fast path on Vulkan) |
| colorbalancergb | **parity**: bit-exact on the CPU (21/21 snapshots, 18/18 pixel fixtures, both thread modes); GPU twin passes its gate at 0.81 ms full resolution vs darktable's 18 ms OpenCL (P4-62) |
| rgbcurve | **parity**: bit-exact on the CPU (30/30 LUT snapshots, 26/26 pixel cases, both thread modes); GPU twin passes its gate at 0.83 ms full / 0.03 ms Fit; CPU 26 ms pooled (P4-63) |
| colorequal | **parity**: bit-exact on the CPU (18/18 commit, 18/18 pixels, both thread modes), native Rust (no C); GPU twin passes its gate (8 ms Fit, 70–83 ms full vs darktable's 297 ms OpenCL) (P4-64) |
| highlights | **parity**: every reconstruction mode (clip, opposed, linear, LCh, inpaint colour, segmentation, guided Laplacian) bit-exact on the CPU in both thread modes; GPU twins bit-exact (inpaint ≤ 1 ULP) and faster than darktable's best at full resolution: LCh 0.77 vs 3 ms, inpaint 18 vs 40, segmentation 401 vs 426, Laplacian 687 vs 1,085, opposed 10.7 vs 15 (P4-68). The shipped fixtures for the new modes never clip, so they are validated on clipped probes through the byte-identical shipped code; darktable's multi-threaded segmentation recovery races, so it is gated against its single-thread output |
| channelmixerrgb | **bit-exact** (41/41 commits, 17,488/17,488 lanes, both thread modes; the shipped SSE association transcribed, Grok P4-36); 79 ms threaded vs dt CPU 72 / OpenCL 35, GPU twin next |
| toneequal | **bit-exact, native Rust** (P4-67: the commit solve, guided filters and Gaussian transcribed from the shipped lowering; no darktable C or libgomp linked): 22/22 commits (80,001 LUT entries) and 22/22 pixel captures, both thread modes; **parity**: GPU twin bit-identical to the CPU port on all 22 fixtures, 5.3 ms full resolution vs darktable's best 78 ms (darktable has no OpenCL toneequal); the CPU path is also faster than darktable's CPU (66 ms EIGF / 70 ms guided vs 78 / 74 ms); one zero-feathering case depends on thread-team width (NaN reduction order, documented) |
| finalscale | **bit-exact** (every CPU case, all four resampling kernels, both thread modes; DeepSeek P4-41) |
| colorout (matrix/LUT) | **bit-exact** on every captured CPU case, both pixel paths (capture-bridge alignment bug fixed, P4-45); lcms2 fallback bit-exact on the P4-69 ICC gate |
| flip, crop, gamma | **bit-exact** (DeepSeek P4-40; 88 tests, every gate at tolerance 0, both thread modes) |
| RCD demosaic | **bit-exact and faster than darktable**: all stage planes and capture lanes at tolerance 0, both thread modes; SSE tile kernel reproduces the shipped vector lanes; **38.5 ms** vs darktable's best 43 ms (Sol P4-58) |

All ported kernels are multithreaded (`ports/lx-par`) without changing a single output bit.

`luminexis/crates/lx-cms` is the single sanctioned C colour-management dependency. It builds
Little CMS 2.20 through lcms2-sys 4.2.0; the colourin and colourout ICC paths use its safe
packed-float API, including black-point compensation, proofing and gamut checks. The P4-69
fixture gate checks both thread modes against the shipped darktable module callbacks.

**Efficiency vs darktable's best, M10 full resolution, ms** (`docs/bench/BASELINE.md`, P4-12, P4-17, P4-62–67;
darktable's per-module times are verified to have actually run, by pixel diffs):

| Module | Ours, CPU threaded | Ours, GPU twin | darktable's best |
|---|---:|---:|---:|
| exposure | 15.8 | **0.8** | 16 |
| sharpen | 23.9 | **1.4** | 50 (OpenCL) |
| sigmoid | 73 | **0.8** | 16 (OpenCL) |
| colorbalancergb | 382 | **0.8** | 18 (OpenCL) |
| rgbcurve | 26 | **0.8** | — |
| colorequal | — | **8 at Fit 1600; 70–83 full** | 297 (OpenCL) |
| Filmic rgb | 177 | **7.1** | 22 (OpenCL) |
| Filmic rgb, highlight reconstruction | 2,320 | **158** | 365 (OpenCL) |
| Base curve | 18 | **0.7** | 18 (OpenCL) |
| Base curve, exposure fusion | 2,900 | **19.7** | 152 (OpenCL) |
| toneequal (EIGF) | **66** | **5.3** | 78 (CPU; no OpenCL path) |
| RCD demosaic | **38.5** | — | 43 (CPU) |
| AgX | — | **0.03 at Fit 1600, 0.83 full** (gate met) | — |
| colorin | (see `docs/tasks/P4-19-result.md`) | **11.7** (bit-exact) | 18 (OpenCL) |
| rawprepare / temperature | — | **0.57 / 0.33** (bit-exact) | — |
| highlights (clip 0.5, M10) | — | **0.36** clip / **10.7** opposed / **0.77** LCh / **18** inpaint / **401** segments / **687** Laplacian | 3 / 15 / 3 / 40 / 426 / 1,085 |

## In progress
**Rule (owner):** every already-ported module reaches parity before anything new. Parity means exact against the
shipped darktable, identical across threads, a GPU twin inside its gate, and at least darktable's best speed. Work runs
one module at a time (`docs/PORT-FOCUS.md`).

**Audit of every port's own tests (2026-12-15):** colorbalancergb, rgbcurve, colorequal, Filmic rgb and Base curve
failed; all other ports passed. A second audit (2026-12-19) found toneequal linked darktable's C. **All six are fixed
and at parity (2026-12-19).** P4-68 found that highlights' LCh/inpaint/segmentation/Laplacian fixtures never clip, so
those modes had been untested.

**Parity order:**
1. ~~colorbalancergb~~ **done (2026-12-19);**
2. ~~rgbcurve~~ **done (2026-12-19);**
3. ~~colorequal~~ **done (2026-12-19);**
4. ~~Filmic rgb~~ **done (2026-12-19): GPU 7.1 ms vs darktable 22 ms, with reconstruction 158 vs 365 ms;**
5. ~~Base curve~~ **done (2026-12-19);**
6. ~~toneequal as native Rust~~ **done (2026-12-19): GPU 5.3 ms vs darktable 78 ms;**
7. ~~highlights' remaining modes~~ **done (2026-12-19): all modes exact, GPU twins faster than darktable;**
8. ~~colorin/colorout ICC paths~~ **done (2026-12-20):** lcms2 2.20 behind the single wrapper crate `lx-cms` (the one sanctioned C dependency): LUT profiles, black-point compensation, soft proofing and gamut checking, 155 fixtures bit-exact in both thread modes, and faster than darktable (M10 LUT in 150 vs 220 ms, out 149 vs 167 ms; 61 MP 375 vs 504, 367 vs 398 ms). A full native port is a later task;
9. **missing GPU twins and speed gates (now):** done: bit-exact GPU twins for flip, crop, gamma, finalscale (4 kernels) and RCD demosaic (19 ms vs darktable's 43 ms), so an edit can stay on the GPU from RAW to screen. Open: finalscale Lanczos3 at 61 MP (37 ms vs 9 ms), highlights opposed at the default threshold (14.8 vs 9 ms), a GPU path for interactive soft proofing, and X-Trans demosaic for Fujifilm.

**Paused until then:**
- the rest of ChromaScope;
- all new modules (shadhi, bilat, atrous, denoiseprofile, lens, AI denoise; dossiers are ready).

**Agent availability:** Cursor (Grok, DeepSeek) returns 2026-12-22. Until then Codex (Sol at medium effort for
investigations and GPU twins, Luna at high for threading) and Claude (Opus for review and commits, Haiku for darktable
timing runs) carry the work.

**Decided, waiting for the ports:**
- **Masks** from GreyCard (`lx-mask` has the shapes; `docs/design/MASKS.md`);
- the **tone curve** (`docs/design/TONE-CURVE.md`);
- **rendering profiles** (`docs/design/RENDERING-PROFILES.md`).

## Where to start reading
- `LUMINEXIS_README.md`: the product specification.
- `docs/ui/DEVELOP-UI.md` and `docs/ui/V2-DESIGN.md`: the Develop UI definition and the accepted v2 design.
- `docs/ui/CONTROLS.md`: how every control maps to native parameters.
- `docs/adr/`:
  - ADR-001: foundation;
  - ADR-002: total efficiency, the output standard, the module evaluation, and the corrected split point.
- `docs/SOURCING.md`: what is ported from darktable, borrowed from GreyCard, or built here.
- `docs/MIGRATION.md`: the Rust migration status board and how the agents are routed.
- `docs/PORTING.md`: the porting method (source dossier → faithful port → optimisation).
- `docs/ports/`: the per-module source dossiers and fixture plans; `raw-side-plan.md` for decode and camera data.
- `docs/design/`: tone curve and rendering profiles.
- `docs/bench/BASELINE.md`: the efficiency baseline against darktable.
- `docs/THIRD_PARTY.md`: third-party code, fonts and their licences.

## Layout
- `luminexis/`: the Cargo workspace:
  - `lx-app`: the Slint UI;
  - `lx-semantic`: controls mapped to native parameters, plus the command parser;
  - `lx-dtbridge`: the darktable bridge;
  - `lx-pipe`: live swaps, and the native GPU editing pipeline (`src/gpu`);
  - `lx-chroma`: ChromaScope analysis;
  - `lx-mask`: mask shapes and composition, lifted from GreyCard (CPU reference);
  - `lx-core`.
- `ports/`: the Rust ports of darktable modules, with their oracle tests (the fixtures are not included), and `lx-par`
  (threading).
- `tools/`: the oracle capture (`module_oracle`) and comparison tools.
- `bench/`: the efficiency benchmark harness.
- `prototypes/`: HTML UI prototypes (Develop v2, Library Space).
- `spikes/`: the Phase 0 investigations.

**Not in this repository:**
- the test RAW corpus;
- the oracle fixtures;
- the darktable source and build tree;
- the bundled runtime;
- any rendered images of the corpus.

See `docs/CORPUS.md` for the corpus.

## Licence
GPL-3.0-or-later. See `LICENSE` and `docs/THIRD_PARTY.md`.
