# LUMINEXIS Develop UI: definition (v0.1, 2026-12-13)

Status: proposed by Opus, for owner review. Prototype: `prototypes/develop-ui.html`. Inputs: LUMINEXIS_README §2, §6 and §7;
Terra's ideation (`develop-ideation-terra.txt`); the Library Space prototype (time river).

## Concept: "Touch the photo, see before you set"
The photograph is the main control surface. Every pixel can tell you what it is (tone zone, hue band, clipping, gamut,
mask) and which controls move it. You can adjust it right there, or see the alternatives side by side before choosing.
The panels stay the precise, predictable home of every value. ChromaScope's colour intelligence appears **inside** the
controls it concerns, never as a separate verdict.

### Principles
1. **Point before you parameterise.** If a place or a colour is easier to point at than a slider is to find, point.
2. **One intent, one home.** The panel order follows photographic intent (Basic → Calibration). The engine chooses
   pixelpipe order. Moving or collapsing panels never reorders processing.
3. **See before you set.** Any control can show its neighbouring values as real renders (the variation strip).
4. **Advice is a ghost, never an edit.** A suggestion is a marker on the control it concerns. It previews on hover or
   focus, applies only on an explicit action, and always lands as named, editable values.
5. **Precision is one key away.** Every gesture has a keyboard path, numeric entry, undo, and a double-click reset.
   Nothing is gesture-only.
6. **Nothing hidden.** The active scope (Global or a mask's name), the changed controls and the history are always
   visible. There is no invisible stacking: a look or a preset writes named values.

7. **Innovative AND intuitive, or it doesn't ship** (owner, 2026-12-14). Every UI decision must be both. An innovation
   that makes editing less intuitive is replaced by the Lightroom-like convention. A conventional control with no
   innovative angle is a missed opportunity, so look for one first.

## Rendering characters (owner decision, 2026-12-14; Terra P4-05)
darktable's four scene-to-display mappers (AgX, Sigmoid, Filmic rgb, Base curve) are fully supported and presented as
**characters**:
- **Rendering panel.** It is collapsed by default, under Basic, and shows the active character and a **Compare
  characters** action.
- **Compare characters** shows four real full fit-resolution renders of the current photo:
  - hover or focus previews one;
  - click applies it, writing named, editable mapper values.
- **Rendering › Advanced** holds every parameter of the active mapper, grouped and searchable, and reachable by keyboard
  and the command bar.
- **Ownership.** The Basic controls and the mapper parameters never write each other's values. Basic composes at fixed
  stages around the mapper, and switching character keeps the Basic values. Contrast therefore is not a mapper parameter.
- **Later:** a range-map overlay (the photo's histogram with dark/mid/highlight handles) as an expert view inside
  Advanced, not as the entry point.

## Layout (1920×1080, Develop)
```
┌ top bar: [Library][Develop][Colour][Export]   file · ★ · flags      ⌘K command   zoom   GPU ● ┐
├ left 248px ┬──────────────── canvas ───────────────────────────────┬ right 340px ─────────────┤
│ LOOKS       │                                                     │ SCOPE: Global ▾ (masks)  │
│  (A/B on    │       photo (GPU, colour-managed)                    │ ┌ LIVE WHEEL ───────────┐│
│  hover)     │       overlays: pixel inspector, tone touch,         │ │ photo's hue cloud,     ││
│ SNAPSHOTS   │       affected-area, clipping, gamut, change map,    │ │ grading handles S/M/H, ││
│ MASKS       │       mask overlay, variation strip                  │ │ harmony ghost targets  ││
│  Global     │                                                     │ └────────────────────────┘│
│  + Subject  │                                                     │ Basic          ● changed  │
│  + Sky      │                                                     │ Tone · Curves · Mixer ·   │
│  + Brush    │                                                     │ Grading · Detail · Lens · │
│             ├─ canvas footer: Before/After ▾  Clip ▲▼  Gamut ◇  Change map  Inspector ─┤ Rendering · Calibration │
│             ├─ EDIT RIVER: history as a time-scrubbable strip, snapshots as pins ──────┤ (accordion, multi-open)│
└─────────────┴─ FILMSTRIP (collapsible; bursts as decks, same as the Library) ──────────┴──────────────────────────┘
```
- **Top bar:**
  - workspaces;
  - identity and rating of the current photo;
  - the command bar (Ctrl+K);
  - zoom;
  - the render/GPU state.
- **Left column:**
  - **Looks:** film stocks and generic looks. Hovering a look shows the A/B divider on the canvas.
  - **Snapshots.**
  - **Masks:** named masks; selecting one sets the scope.
- **Right column:**
  - a **scope header** that always shows what the controls edit (Global, or a mask's name in its colour);
  - the **Live wheel**;
  - the intent panels.
  - A dot marks each changed control, and each panel's header shows a count of changed controls.
- **Canvas footer:** comparison and diagnostic toggles. Each toggle shows its state as an icon plus a label, never colour
  only.
- **Edit river:** history as a horizontal strip. Scrub it to preview past states. Snapshots are pins on the strip. A new
  edit after scrubbing back creates a labelled branch; nothing is lost.

## Signature interactions
| # | Name | Gesture → effect | Keyboard | Guard |
|---|---|---|---|---|
| 1 | **Pixel inspector** | Hover: a loupe shows the tone zone (EV from mid-grey), hue band, clip/gamut state and mask membership. Click: a mini-panel opens at the cursor with the 2–4 controls that move this pixel. | `I` toggles; arrows move the probe | Read-only until you touch a control |
| 2 | **Tone touch** (Shift + vertical drag edits the **tone curve** instead; see `docs/design/TONE-CURVE.md`) | Vertical drag on the photo adjusts the tone zone under the press point (Blacks / Shadows / Exposure / Highlights / Whites). An affected-area overlay shows while dragging. | `T`, then ↑/↓ (Shift ×10) | Locks the zone at press; shows its name and value |
| 3 | **Colour touch** (owner, 2026-12-14) | Press on the photo and drag **left/right**: **Saturation** of the colour under the press point. **Ctrl**+drag left/right: **Hue**. **Shift**+drag left/right: **Luminance**, Alt = fine (owner, 2026-12-14) (Color Mixer). The sampled colour is locked at press, and **every band that affects it moves in proportion**, as in Lightroom's HSL Targeted Adjustment tool (a sky between blue and aqua moves both). A plain drag locks its axis on the first movement: vertical is tone touch, horizontal is colour touch. A readout shows each band moved ("Blue sat −12 · Cyan sat −5"), and **no range mask is drawn while dragging** (owner: masks made the edit hard to judge); the range view is an opt-in Range toggle (Q) for strip hover. | `C`, then ←/→ (Ctrl = hue, Shift = luminance, Alt fine) on the inspector probe | Near-neutral pixels say "no colour here" instead of editing; offers "make this a mask" when the colour is too broad |
| 4 | **Variation strip** | Press `V` on any control. The canvas shows 5 real renders at −2…+2 steps (step size per control). Click one to set it. Scroll changes the step. | `V`, ←/→, Enter | Every variant renders at full fit resolution (no reduced-size previews); exact values are shown |
| 5 | **Live wheel** | The photo's own hue/chroma cloud on the standard wheel. Drag the S/M/H handles to edit Color Grading. The harmony relationship shows as ghost targets; "snap" previews moving hues toward them. | Tab between handles; arrows; Enter applies | Snap = preview; apply writes named Mixer/Grading values |
| 6 | **Ghost advice** | A ChromaScope suggestion is an amber tick on the track of the relevant slider, with its reason on hover. Hover or focus previews it; click applies. | `A` cycles advice; Enter applies | Never auto-applies. "No further grading recommended" is a valid state |
| 7 | **Edit river** | Scrub history; pin snapshots; branch. | `[` / `]` step; `S` snapshot | Shows the preview/restored state clearly |
| 8 | **Change map** | An overlay of where and how much the edit changed the photo (ΔE OKLab vs original). | `M` | Diagnostic only |
| 9 | **Command bar** | Ctrl+K, then type an intent: `shadows +20`, `warmer`, `exposure 0.3`, `grading`. A deterministic parser maps it to a control and value, or jumps to the control. | Ctrl+K | No AI required; unknown text searches control names |
| 10 | **Focus drag** | While any value is dragged, the chrome dims and only the photo and a large value readout remain. | — | Respects reduced motion |

Standard on every control:
- typing a number sets it;
- double-click resets it;
- the scroll wheel adjusts it only when it has focus;
- Alt+drag gives fine steps.

Before/after modes:
- `\` holds the before view;
- `Y` cycles split divider / side by side / off.

## Disclosure
- **Default:** Basic open with plain names. Advanced fields sit behind "More" inside each panel. One piece of advice is
  visible at a time.
- **Pro:** the same UI, remembering which panels are open. Every control is reachable from the keyboard and the command
  bar. Hints can be hidden. There is no separate mode.

## Visual language
- **Colour-neutral chrome.** The chrome is neutral grey; the photo is never judged against tinted UI.
  - The canvas surround is selectable: black, 18% grey (default) or white.
  - Accents: one cool focus colour, and amber reserved for advice.
  - Semantic colours for clipping and gamut are always paired with an icon.
- **Type.** Inter-like UI sans with tabular figures for values. Labels are quiet; values and scope are prominent.
- **Density.** Compact rows (28 px), with a scalable UI.
- **Motion.** Edits respond immediately and are never animated. Overlays fade in under 120 ms and are interruptible.
  Reduced motion is respected.

## Engineering rules
- The UI holds no pixel algorithms. Controls write **semantic state** (`lx-semantic`), which maps to native params. The
  engine renders. ChromaScope analysis reads renders.
- Previews are cancellable, tagged with a revision ID, and drop stale results. The latency budget is p95 ≤ 150 ms from
  slider input to a visible frame at fit size; it is instrumented from day one.
- **Real renders at display resolution (owner rule, revised 2026-12-22).** Every frame — during a drag, in the variation
  strip, on Looks hover, while scrubbing the edit river — is a true render at the resolution it is displayed at: the Fit
  view at the canvas's real pixel size, zoom and the Loupe from the full-resolution image (visible region). Never render
  smaller and upscale, never show a lower-quality proxy. The earlier "always process the full-resolution image for every
  view" rule was dropped by the owner because CPU-only machines cannot process 40+ MP photos interactively (darktable's
  own CPU pipe needs ~0.8 s for 24 MP). Speed comes from the engine (darktable's pixelpipe cache, GPU).
- Automated work never opens windows on the owner's desktop. UI verification renders offscreen to PNG.

## Build slices (each one shippable)
1. **Shell:** Slint window, tokens, layout regions, canvas fed by `lx-dtbridge`, Basic → Exposure bound for real, numeric
   entry, reset, undo/redo, before/after, latency log.
2. **Semantic layer:** a control registry (ID, range, neutral, units, bindings, ownership) for Basic and White Balance;
   composition from canonical state.
3. **Inspector, tone touch and the variation strip.**
4. **Live wheel and Color Grading handles; ghost advice from ChromaScope analysis.**
5. **Edit river, snapshots, change map, command bar.**
6. **Masks scope, the Looks A/B panel, filmstrip/library integration.**
