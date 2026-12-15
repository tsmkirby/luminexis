# LUMINEXIS

LUMINEXIS is a GPL-3.0 RAW photo editor written in Rust. It aims to be native, multithreaded and GPU-accelerated.

- **Image science:** darktable's image science is ported to Rust module by module. Each port is checked against darktable
  running live through a bridge, then swapped into the real pipeline.
- **Colour intelligence:** ChromaScope's colour intelligence, in Rust.
- **Interface:** its own Develop UI, "touch the photo, see before you set". Every UI decision must be **both innovative
  and intuitive**; where an idea is not intuitive, the UI falls back to the Lightroom-like convention.

**Status:** early development, December 2026. darktable 5.6.2 runs live through `lx-dtbridge` as both the engine and the
numerical oracle, while modules move to native Rust. The goal (ADR-002) is to **match or beat darktable's efficiency at
its best (OpenCL on) at equal quality** before moving to each next phase.

## What works today
- **Develop app** (`lx-app`, Slint), rendering real RAWs through darktable at **full fit resolution** (never a
  reduced-resolution preview). It has:
  - **the Basic panel:** Temp, Tint, Exposure, Contrast, Highlights, Shadows, Whites, Blacks, Vibrance, Saturation;
    white-balance presets;
  - **editing:** undo/redo, a before view, and the **Ctrl+K command bar**;
  - **on-photo editing:**
    - the **pixel inspector**;
    - **tone touch** (vertical drag edits the tone zone under the pointer);
    - **colour touch** (horizontal drag = saturation, Ctrl = hue, Alt = luminance, moving the Color Mixer bands of the
      colour under the pointer, as with a targeted-adjustment tool);
  - **the variation strip:** five real renders at −2…+2 steps;
  - **Rendering characters:** darktable's AgX, Sigmoid, Filmic rgb and Base curve, compared side by side as real renders.
  - Offscreen screenshots are in `docs/ui/shots/`.
- **Live swaps** (`lx-pipe`): Rust modules replace darktable's inside its own pixelpipe, with output **bit-identical** to
  stock. Exposure and sharpen are live today.
- **The native GPU editing pipeline** (`lx-pipe/src/gpu`, wgpu): darktable produces the demosaiced image **once per
  photo** (the split is after demosaic; ADR-002 correction). The GPU runs the editing stages from the edited stage onwards, with exposure, sigmoid and display twins.
  - **Full resolution (M10):** a frame takes **4.7 ms**, while darktable's OpenCL needs 16–17 ms per module.
  - **At 1600 px:** a slider step costs **0.18 ms**.
  - **Accuracy gates (approved):** exposure 0; sigmoid ΔE×100 ≤ 1.0; display one 8-bit code.

## Module port status

| Module | Rust port vs darktable 5.6.2 |
|---|---|
| exposure, sharpen, sigmoid | **bit-exact** |
| AgX | **bit-exact**; one case is undefined in darktable itself |
| ChromaScope core (`lx-chroma`) | **bit-identical** to the Python oracle |
| Base curve | commit data exact; 55/74 pixel cases exact (exposure-fusion residual ≤ 2.4e-7, open) |
| colorbalancergb, rgbcurve | close (~1e-5); residuals open |
| colorequal | commit data exact through a test-only C reference; pixel residual open |
| Filmic rgb | commit data bit-exact 197/197; pixels 13/197 exact (median residual 1.8e-6, max 0.5); escalated |
| toneequal, channelmixerrgb | dossiers and fixture plans drafted (Luna); review pending |
| rawprepare, temperature | **bit-exact** (23/23 + 29/29; 21/21 + 30/30), identical serial and threaded |
| colorin (matrix paths) | **bit-exact** native Rust; the lcms2 fallback is not ported; one Canon matrix-derivation residual is documented |
| RAW side: highlights, RCD demosaic | dossiers reviewed; oracle fixtures captured; highlights port in progress |

The ported kernels are multithreaded (`ports/lx-par`) without changing a single output bit.

**Efficiency vs darktable's best, M10 full resolution** (`docs/bench/BASELINE.md`, `docs/tasks/P4-12-result.md`):

| Module | Ours | darktable's best |
|---|---|---|
| exposure | 15.8 ms | 16 ms |
| sharpen | 23.9 ms | 50 ms |
| sigmoid | 73 ms | 16 ms (OpenCL) |
| colorbalancergb | 434 ms | 18 ms (OpenCL) |
| exposure, **GPU twin** | **0.8 ms** | 17 ms (OpenCL) |
| sigmoid, **GPU twin** | **0.8 ms** | 16 ms (OpenCL) |
| sharpen, **GPU twin** | **1.4 ms** | 50 ms (OpenCL) |
| colorbalancergb, **GPU twin** | **0.8 ms** | 18 ms (OpenCL) |
| colorequal, **GPU twin** | 162 ms | 297 ms (OpenCL); optimisation next |

## In progress
- **The Develop UI v2 rebuild in Slint** (stage 1: layout, chrome and wiring) to the accepted prototype
  `prototypes/develop-v2.html`.
- **GPU twins:**
  - sharpen, colorbalancergb, colorequal, rgbcurve and Base curve are done; their gates are approved;
  - the AgX twin must be fixed at the slider endpoints;
  - the colorequal twin needs optimising;
  - colorin and channelmixerrgb twins are next.
- **colorin is done** (bit-exact). The live GPU path now needs a colorin twin and a channelmixerrgb port and twin.
- **RAW side:** rawprepare and temperature are done (bit-exact); highlights and RCD demosaic ports are next.
- **toneequal and channelmixerrgb:** dossiers reviewed; fixture capture.
- **Filmic rgb:** pixel parity escalated to Grok.
- **Queued, Live wheel calibration** (`docs/tasks/P5-04-wheel-calibration.md`): an accurate vectorscope, a measured
  handle-to-darktable map, and recommendations proven to improve the relationship fit.
## Where to start reading
- `LUMINEXIS_README.md`: the product specification.
- `docs/ui/DEVELOP-UI.md`: the Develop UI definition and its principles.
- `docs/ui/CONTROLS.md`: how every control maps to native parameters.
- `docs/adr/`:
  - ADR-001: foundation;
  - ADR-002: total efficiency, the output standard, and the per-module evaluation.
- `docs/SOURCING.md`: what is ported from darktable, borrowed from GreyCard, or built here.
- `docs/MIGRATION.md`: the Rust migration status board, and how the agents are routed.
- `docs/PORTING.md`: the porting method (source dossier → faithful port → optimisation).
- `docs/ports/`: the per-module source dossiers and fixture plans; `raw-side-plan.md` for decode and camera data.
- `docs/design/RENDERING-PROFILES.md`: planned rendering profiles, for after the ports.
- `docs/bench/BASELINE.md`: the efficiency baseline against darktable.
- `docs/THIRD_PARTY.md`: third-party code and its licences.

## Layout
- `luminexis/`: the Cargo workspace:
  - `lx-app`: the Slint UI;
  - `lx-semantic`: controls mapped to native parameters, plus the command parser;
  - `lx-dtbridge`: the darktable bridge;
  - `lx-pipe`: live swaps, and the native GPU editing pipeline (`src/gpu`);
  - `lx-chroma`: ChromaScope analysis;
  - `lx-core`.
- `ports/`: the Rust ports of darktable modules, with their oracle tests (the fixtures are not included), and `lx-par`
  (threading).
- `tools/`: the oracle capture (`module_oracle`) and comparison tools.
- `bench/`: the efficiency benchmark harness.
- `prototypes/`: HTML UI prototypes (Develop, Library Space).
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
