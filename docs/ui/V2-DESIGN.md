# Develop V2: Field

## Decision

Round 1 is **rejected: too conventional**. Its three variants retained the same rails around the image, and the recommendation made the safest choice. The static wheel, proxy colour touch and filter-based preview did not prove the central idea.

Field puts the photograph and two data-bearing ribbons in one workspace. The ribbons are not alternative names for a toolbar: their shapes come from the photograph, and touching either a pixel or the corresponding region edits the same named value. The right side remains an immediately recognisable, precise home for values. The image is never tinted by the surrounding chrome; black, 18% grey and white surrounds are user choices.

## Why change the current editor

1. A stack of equal-weight forms makes intent hard to scan.
2. The image, its histogram and the controls that change it are separated.
3. Colour distribution is hidden until the user knows which band to open.
4. The wheel is too small to communicate the photograph's colour relationships.
5. Changed values are difficult to locate across collapsed panels.
6. Comparison reads as a separate utility rather than a decision in context.
7. History does not show visual moments or alternative paths.
8. The inspector competes with the photograph instead of explaining the point under the pointer.
9. Too much persistent chrome reduces the working image.
10. The existing prototype's approximations make it hard to judge whether direct manipulation is useful.

## Anatomy

At 1920×1080 the header is 56 px, the inspector 336 px, and the flexible work area occupies the remainder. The stage has a 40 px status/diagnostic bar, flexible fit image, and 120 px ribbon deck. The 96 px river and 92 px filmstrip follow below. At 2560×1440 keep the same fixed chrome and give the extra space to the image and ribbons. At 1440×900 use a 304 px inspector and 16 px work-area insets. The inspector and river scroll independently; the image fits its available rectangle without covering its status label. F retracts inspector, river and filmstrip to leave the photo, diagnostic bar and ribbons. Scope stays visible in the stage bar. Below the minimum, use a deliberate compact layout, not overlapping panels.

The inspector begins with Global/mask scope and a large Live wheel. Five collapsible intent cards follow: Light, Colour, Rendering, Detail and Optics. Each summary names the changed values and count; expansion reveals familiar named controls. Looks and snapshots are accessible without owning a permanent left rail. Panel order is presentation only; semantic state and the engine determine processing order.

## The linked surfaces

- **Tone field:** a live luminance histogram spans the width below the photograph. Five labelled regions map to Blacks, Shadows, Exposure, Highlights and Whites. Hover shows an actual affected-pixel mask. Drag vertically; the matching panel value moves. End markers identify clipping and the diagnostic uses an icon as well as colour. Each region is focusable, arrow-adjustable and resettable; the panel supplies numeric entry.
- **Colour field:** a continuous spectrum carries the photo's hue density, with eight named handles. Vertical drag changes saturation; Ctrl changes hue and Alt luminance. A photo sample locks its hue and weights the neighbouring bands, so a colour between two centres moves both. Near-neutral samples are rejected. The Mixer presents all eight bands in H/S/L with numeric entry. Photo selection should also mark the sampled position on the ribbon.
- **Context lens:** on touch, a small anchored palette names the locked zone or bands and their values. Vertical motion changes tone, horizontal motion changes colour; Ctrl/Alt select the colour dimension. The mask describes the affected pixels. I opens an inspector; the production lens includes EV, clip/gamut and mask membership, and a route to relevant controls.
- **Character carousel:** four large fit-rendered AgX, Sigmoid, Filmic and Base curve choices occupy a temporary shelf at the photograph, not a permanent tiny list. Hover/focus previews a wipe against the current render; click or Enter applies the named mapper state. Advanced exposes mapper parameters; Basic values stay independent.
- **Edit river:** thumbnail moments, snapshot pins and labelled branches share a time axis. Hover or scrub previews a state on the main image. Selecting a past moment and editing makes a branch without destroying the future. [ and ] traverse history; S pins. The active scope and selected state remain explicit.
- **Live wheel:** a photo-derived hue/chroma cloud sits under S/M/H grading handles. Ghost harmony targets are amber and are advice, never automatic edits. Handles are keyboard reachable, with numeric equivalents in Grading. Advice previews on focus and requires an explicit apply.

## Interaction contract

Every gesture has a discoverable keyboard path, numeric entry, undo and double-click reset. T then arrows adjusts the sampled tone; C then arrows adjusts colour (Ctrl hue, Alt luminance, Shift ×10). The inspector probe moves by arrows. Ribbons are individually focusable and use arrows with the same modifiers. V on a control shows five exact-value real fit renders; arrows select, Enter applies and Escape cancels. Wheel handles use Tab and arrows; advice previews before Enter applies. Ctrl+K searches controls and accepts deterministic edits such as `shadows +20`. Y cycles comparison modes; holding backslash shows before. Clip, gamut and change-map diagnostics have labelled icons. Looks preview without changing values and apply as named values. Masks show their active scope. All of these are product requirements; the result file distinguishes the prototype's coverage.

## Visual specification

Use a 4/8 px grid, 2–3 neutral surface steps (#171717, #1d1d1d, #292929), #383838 hairlines and #ececea text. One cool accent (#a7c6e8) identifies focus and changed values; amber (#dfb468) is reserved for advice. Semantic diagnostic colours have an accompanying icon and label. Inter or a comparable system sans uses tabular figures: 10 px uppercase metadata, 11 px supporting text, 13 px controls, 15 px lens values. Radii are 4 px controls, 8 px overlays. Small overlays may use a restrained shadow; never blur the canvas. Use consistent original 1.5 px rounded-stroke SVG icons on a 16 px grid. Animate disclosure and overlays 120–180 ms ease-out, never the image; respect reduced motion.

Controls need idle, hover, keyboard focus, pressed, changed, disabled and advice states. Sliders fill from their neutral mark, display a value pill and changed dot, and accept direct numbers. Advice is a ghost mark with a reason and explicit apply. Focus is conveyed by an outline, not colour alone. Active selection and diagnostics also have text or shape.

## Rendering and Slint boundary

The production UI writes canonical semantic state; the engine owns pixel operations and mapper parameters. Fit previews, including drag, comparison, variation and history, must be full fit resolution, cancellable and revision-tagged. Cache and GPU processing, not reduced-resolution frames, meet the p95 ≤150 ms target. Slint 1.19 rectangles, clipping, text, paths, gradients and short transitions cover the shell. The histogram, hue density, wheel cloud, photo overlays and image presentation need custom rendering/engine integration. No continuous animation or full-screen blur belongs on the photo path.

## Owner review 1 of the Opus prototype (2026-12-14) and the decisions taken
- **Compare characters** is a **canvas-filling 2×2 grid** of real renders. Click applies; clicking Compare, Shift+R or Esc
  again closes with **no change**. There are no hover previews and no bottom sheet: the full-size grid makes them
  redundant.
- **The tone and colour strips** are compacted into **one row, side by side** (50 px tall). The deck is shorter.
- **The Mixer (evaluated).** The colour strip is the **primary Mixer surface**: it shows where the photo's colours are,
  is direct to manipulate, and mirrors colour touch.
  - The right panel therefore drops the 24-slider H/S/L stack and keeps only an **8-chip summary**, plus a collapsed
    **"Precise values"** disclosure: 24 numeric fields for keyboard and typed entry, as the Lightroom-like fallback
    (principle 7).
  - Numeric and command-bar access (`blue sat -20`) stay complete.
- **Modifiers:**
  - plain drag = **saturation**;
  - **Ctrl = hue**;
  - **Shift = luminance** (was Alt);
  - **Alt = fine** (×0.25), matching Alt-for-fine on the sliders.

  This applies to on-photo colour touch and to the colour strip.
- **No range masking while editing.** Tone-touch and colour-touch drags show only the lens readout, never a dimming mask,
  so the edit can be judged on the real photo. The affected-range view is **opt-in** through a **Range** toggle (Q), and
  only when hovering a strip, never during a drag.
- **For the Slint app:** apply the same changes to P4-08's colour touch (Shift/Alt swap, no drag mask) in the v2 rebuild.
- **The edit river is a real river** (owner: "the edit river is supposed to be where the strips are"):
  - **Placement:** a full-width band directly under the photo, beneath the compact tone and colour strips.
  - **Shape:** time flows left to right along a winding channel. Each edit is a node; the path up to the current state
    is lit; snapshots are amber pins.
  - **Branches:** returning to an earlier point and editing forks the old path into a dashed side channel. It is kept,
    never lost, and clicking it switches the branches.
  - **Scrubbing** anywhere along the river previews that state on the photo, with a floating thumbnail; click returns
    to it.
  - The photo roll sits at the river's right end.
- **Skin line in the Live wheel** (owner, 2026-12-25): a thin radial line in the interface's blue accent colour at 32 degrees, a guide for white balance. It is the
  video vectorscope's 123 degree skin line moved to this wheel (`lx_chroma::wheel::SKIN_LINE`), the same line the skin check
  measures against. It never moves, takes no drags and has no label (owner).
- **Harmony advice in the Live wheel** (owner: the preview was not visible, and the relationships could not be chosen):
  - **Relationship chips:** **Auto** (best fit) plus ChromaScope's six relationships: complementary, analogous,
    split-complementary, triadic, tetradic and square.
  - **Fit score per chip:** the share of the photo's colour near the relationship's hues, penalised for target hues
    that hold no colour.
  - **The wheel** marks the dominant hue (white) and the targets (amber sectors).
  - **The suggestion** grades highlights and midtones toward the first target and shadows toward the last, visible
    enough to judge. It previews on hover and applies only on click, writing named grading values (advice is never an
    edit).
  - The prototype's fit and move are heuristics. In the app they come from `lx-chroma` (the ChromaScope port), which
    is bit-identical to the Python oracle.
- **Resolution check and a wide layout** (owner on an ultrawide, 2026-12-14). Photo share of the window, measured
  headless:

  | Window | Before | After |
  |---|---|---|
  | 2560×1080 | 31% (1076×719) | 49% (1360×909) |
  | 3440×1440 | 38% (1614×1079) | 52% (1899×1269) |
  | 5120×1440 | 25% (1614×1079) | 35% (1899×1269) |
  | 1920×1080 | 41% | unchanged |
  | 1440×900 | 38% | unchanged |

  - **Above an aspect of 1.9 (and ≥ 2200 px):**
    - the tone and colour strips and the edit river move into a left column;
    - **the river runs top to bottom**;
    - the stage pills move into the top bar;
    - the photo gets the full stage height.
  - A 3:2 photo on 32:9 is height-bound by nature, so the remaining side margins are not wasted chrome.
  - In the Slint app the same rule applies: aspect-driven placement of the instruments and river.

## Status: accepted as the current iteration (owner, 2026-12-14)
`prototypes/develop-v2.html` (published as "LUMINEXIS Develop", version 5) is the reference for the Slint rebuild.

P5-14 owner decision (2026-12-19) supersedes the colorbalancergb wheel calibration. Live S/M/H
handles write native lx-grade v1 in display-linear Rec.2020 after the selected mapper and before
display encoding. Each pixel is mapped to ChromaScope's wheel plane, shifted by the handle vector and mapped back through lx-chroma into OKLab; full radius represents a 0.035
wheel-plane chroma offset before tonal weighting and protection. Darktable colorbalancergb parameters
remain separate for imported edits. Advice tint moves use the same native vectors and retain
the full-Fit render verification against relationship fit and neutral/skin checks.
See [P5-14 result](../tasks/P5-14-result.md) for the measured gates.
- **Hovering the photo highlights the strips** (owner, 2026-12-14):
  - **Tone strip:** moving over the canvas lights the zone the pixel belongs to, with a white marker at the pixel's
    exact EV.
  - **Colour strip:** it lights the pixel's dominant band, with a marker at its hue. Near-neutral pixels show no colour
    marker.
  - **While dragging:** during a tone-touch or colour-touch drag the markers track the **pressed pixel** as its value
    changes, so the strip shows the edit live.
  - No mask is drawn on the photo.
- **Colour strip axis:** each of the eight bands gets an **equal-width section**, so the dots are evenly spaced (owner).
  Hue is interpolated piecewise between band centres. The strip starts halfway between magenta and red, so no band is
  split across the ends; this also fixed the missing magenta dot under a peak near 350°.
- **Wide layout:** the left column is **344 px**, the same as the right column (owner).
- **Wide layout, the stage buttons** (Before/after, Clipping, Inspect, Characters, Range, Surround) sit in the top bar
  **centred over the canvas column** and keep their natural width, never wrapping (owner).
- **Wheel geometry is one convention** (owner found a mismatch). The cloud, the target sectors and the S/M/H handles
  all use the standard wheel: hue 0° (red) at the top, increasing clockwise. The handles previously used a different
  convention, so the advice's effect and the handle positions disagreed.
  - The amber ghost handles (S, M, H) mark **exactly** where the advice will put each handle, and hovering the advice
    moves the real handles onto them.
  - **For the app (P5-04):** the same single convention applies, and the calibration test asserts that the ghost
    positions equal the post-apply handle positions, which equal the measured shift direction.
- **Touch sample setting** (owner, 2026-12-15): Settings › "Touch sample" offers **Pixel, 3×3 (default, owner), 5×5 or 10×10**. It
  applies to tone touch, colour touch, the strip hover markers and the inspector, and is persisted per user.
  - **Tone:** the average of **linear** luminance over the patch, converted to EV, picks the zone.
  - **Colour:** each chromatic pixel (OKLab chroma > 0.05) contributes its band weights, weighted by a chroma gate;
    the sums are normalised.
    - The bands therefore move **in the ratio of the colours actually under the pointer**: a 70% blue / 30% aqua
      patch moves Blue and Aqua about 70:30.
    - Bands under 10% are dropped and the rest are renormalised.
    - Below 30% chromatic coverage, the readout says "No colour here".
  - The lens readout lists the band mix and the sample size, e.g. "Blue 72% Aqua 28% · 5×5 avg".
- **Tone strip on an even-zone axis** (owner, 2026-12-15):
  - Like the colour strip, each of the five tone zones (Blacks, Shadows, Exposure, Highlights, Whites) takes an equal
    fifth of the strip. EV is linear inside each zone.
  - One mapping (`photo::ev_position` in lx-app; `evU`/`uEv` in the prototype) drives the histogram bins, the zone
    edges, the hover marker and the probe.
  - The narrow Exposure and Highlights zones are no longer slivers, and full labels fit.
- **Colour strip direct manipulation** (owner, 2026-12-15; prototyped in `prototypes/develop-v2.html`):
  - **Drag a band's dot:**
    - **up/down = luminance;**
    - **left/right = hue, moving toward the neighbouring band in that direction.** ±100 means all the way to the
      neighbour: red +100 becomes orange, red −100 becomes magenta.
    - The direction locks after 5 px.
  - **Mouse wheel over a band, or Shift+drag in any direction = saturation.** Alt = fine. Double-click = reset.
  - **The dot shows the band's total change:**
    - its x is the hue shift, with a dashed tether back to its home position;
    - its y is the luminance;
    - its fill is the band's resulting colour (hue, saturation and luminance applied);
    - saturation is a **ring** around the dot, filled 0–100% of a turn: clockwise and bright for +, counter-clockwise
      and grey for −.
  - The readout ("H+20 S+35 L−10") shows on hover or drag.
  - The **S/H/L mode buttons are removed**; direct manipulation covers all three, and "Precise values" keeps numeric
    entry.
  - **The Colour panel's eight band blocks** show the same resulting colour and deltas.
  - **Hue model change:** a band's hue shift is now a fraction of the angular distance to its neighbour, not a fixed
    ±60°. The real app's mapping to darktable (`lx-semantic` mixer → colorequal hue) must follow, calibrated like the
    wheel.
  - **App build:** queued after priority 1 (P5-09/P5-04), as one item, under the serial rule.
  - **Photo gestures stay as they are** (owner, 2026-12-15):
    - on the photo, drag ↕ = tone and drag ↔ = saturation, with Ctrl = hue, Shift = luminance and Shift ↕ = curve;
    - the reason: when editing the photo directly, tone is the most frequent adjustment and saturation the next;
    - the strip's mapping (↕ luminance, ↔ hue, wheel saturation) suits manipulating a band's position, so the two
      deliberately differ.
- **Colour strip refinements** (owner, 2026-12-15):
  - the saturation ring shows **only while saturation is being adjusted**; at rest, the dot's fill alone shows the
    total hue, luminance and saturation change;
  - **the Colour panel's band blocks carry no values.** They are larger swatches of the same dots, with the **same
    controls** (↕ luminance, ↔ hue, one block width = 100, wheel or Shift saturation, Alt fine, double-click reset),
    and show the ring only while adjusting saturation;
  - **numbers are never permanent.** Hovering a strip dot or a panel block shows that band's values
    ("H+20 S+35 L−10"), as does an active drag or wheel. Absolute values are under "Precise values" (owner: keep the
    hover values).

## Owner requirement (2026-12-20): the right-side modules are reorderable, and the order persists. A MUST.

- **Reordering:** the user can reorder the inspector's modules (the intent cards Light, Colour, Rendering, Detail,
  Optics, and any later module card) however they like.
  - **By mouse:** a drag handle on each card header, with a clear insertion indicator and smooth animated movement.
  - **By keyboard:** with the card header focused, move up or down (for example Alt+↑/↓), announced to screen readers.
- **Persistence:** the chosen order **persists** across sessions and restarts, per user, in the app's own settings
  store, never beside photos. It is restored exactly on launch. A "Reset panel order" action restores the default.
  Collapsed or expanded state also persists per card.
- **Presentation only:** reordering changes only the display. Processing order is darktable's fixed pipeline order and
  is never affected (see "Panel order is presentation only" above).
- **Feel:** dragging must feel instant (premium UX). Never reflow the photo canvas while dragging.
- **Live wheel exception (owner, 2026-12-20):** the Live wheel card stays fixed at the top of the inspector as its anchor. Only the module cards below it reorder.

## Loupe (2026-12-20): a major Develop feature

A large magnifier showing the photo at **100%** (one image pixel per physical screen pixel, HiDPI aware) wherever the
pointer is, for judging noise, sharpening and fine detail without leaving the fitted view.

- **Keys:**
  - **Hold Z** to show the loupe while held.
  - **Shift+Z** toggles it on and off (latched).
  - Ctrl+Z stays Undo.
- **Shape and size:** a **circular** loupe, **640 px in diameter** by default.
  - The size is set in **Settings**, not by the mouse wheel. The mouse wheel over the photo remains the canvas zoom.
- **Content:**
  - It is the real full-resolution render of the current edit, never an upscaled or reduced preview.
  - It follows the pointer with no visible lag (target: one display frame), and keeps tracking at the photo edges.
  - It updates live while editing, sampled from the GPU-resident full-resolution frame (ADR-003, no CPU copy).
- **Presentation (graphically refined):**
  - A perfect circle with an anti-aliased edge: a thin neutral ring (1–1.5 px, matching the UI's hairline colour)
    with a faint inner highlight.
  - A soft, restrained drop shadow, so it reads as a lens floating over the photo. The canvas itself is never
    blurred.
  - A minimal centre marker at the examined pixel (a small, subtle crosshair or dot that adapts to the image), and
    the zoom shown as a small "100%" label on the ring.
  - A 120–180 ms fade in and out, and none with reduced motion.
  - **Position:** it sits just **diagonally off the pointer**, by default below and to the right, with a small gap.
    It never covers the pointer, and it shows the region centred on the pointer's pixel.
  - **Bounds:** it **never overlaps the surrounding UI**: the left and right columns, the top bar, or the bottom
    strips and river.
    - It stays inside the photo stage area.
    - As the pointer nears a boundary and the loupe would clip, it **flips** to the diagonal quadrant that has room
      (below-left, above-right or above-left).
    - The flip is smooth and immediate, without jitter at the threshold (small hysteresis).
    - If no quadrant fits fully, it takes the one with the most room and is clamped inside the stage.
  - It shows on the photo only, and hides when the pointer leaves the canvas.
  - Reduced motion is respected.
- **Interplay:**
  - It works with touch gestures. Holding Z while dragging keeps the loupe visible.
  - It shows the before view when the before toggle is active.
  - The clipping overlay is optional inside it.

## Grading strength (2026-12-20): Amount on advice, plus Blending and Balance

1. **Amount on colour advice** (Lightroom's preset "Amount"):
   - each advice card has an **Amount** slider from **0–200%**, where 100% is the verified suggestion;
   - it scales the suggested handle moves, and the amber ghost handles follow the Amount live;
   - the photo previews live, and the fit figure updates from the **real render** at that Amount (for example
     "Square 36.5% → 41.2% at 160%");
   - a small **best-fit marker** on the slider shows the Amount that gives the highest measured fit, and clicking it
     jumps there;
   - applying is still explicit, and the resulting edit stays adjustable with the handles.
   - **No quick preset buttons** (Subtle/Moderate/Strong): rejected.
2. **Blending and Balance** on the grade (Lightroom's Color Grading names and behaviour), under the Live wheel's
   "Grading values":
   - **Blending (0–100):** the overlap between the shadow, midtone and highlight zones (low means crisp separation,
     high means smooth transitions). It maps onto `lx-grade`'s zone crossover widths, keeping the partition of unity.
   - **Balance (−100…+100):** shifts the split between shadows and highlights. It maps onto `lx-grade`'s zone pivots.
   - The defaults reproduce the current `lx-grade` exactly (identity unchanged).

## Canvas zoom and pan (2026-12-20)

- **Zoom:**
  - The **mouse wheel over the photo** zooms **smoothly toward the pointer**: the point under the cursor stays under
    the cursor.
  - The range runs from **Fit** to **1600%**, with gentle snaps at Fit, 100% and 200%.
  - A **trackpad pinch** zooms the same way.
  - The current zoom shows in a small readout (for example "100%"). Clicking it offers Fit, Fill, 100% and 200%.
- **Keys:**
  - **Ctrl+0** fits the photo.
  - **Ctrl+1** goes to 100%.
  - **Ctrl+= / Ctrl+-** zoom in or out by steps.
  - **Z stays the Loupe** (hold) and Shift+Z its toggle, so zoom has no single-letter key.
- **Pan:** plain drag on the photo stays **touch editing**, so panning uses:
  - the **Hand tool** (owner, 2026-12-25): **H**, the Hand button above the photo or Tools > Hand. While it is on, a drag moves the
    photo and never edits it, and the pointer shows a hand. H, Esc or choosing Inspect or drawing a mask leaves it;
  - **Space + drag** (the hand; the cursor changes while Space is held);
  - **trackpad two-finger scroll**. A precision-touchpad scroll (pixel deltas or phased input) pans, while a notched
    mouse wheel zooms;
  - a **Navigator mini-map**: a small overview of the whole photo, shown while zoomed beyond Fit. The visible area is
    a draggable rectangle, and clicking elsewhere on the map jumps there. It sits inside the stage and never covers
    the side panels or the strips. It hides at Fit.
- **Rendering:**
  - Every zoom level shows the **real render at that scale**, never an upscaled Fit image.
  - At and above 100% the view comes from the GPU-resident full-resolution frame (ADR-003, no CPU copy). Between Fit
    and 100% it is resampled from it with high quality.
  - While waiting for the full-resolution render, nothing fakes detail; the real render appears as soon as it is
    ready.
  - Zooming and panning must feel instant: one display frame per wheel step or pointer move.
- **Interplay:**
  - Touch editing, hover markers, the Loupe (still 100% of the image pixel under the pointer), before/after, clipping
    and the Range overlay all work at any zoom.
  - Zoom and position persist per photo within a session.
  - Reduced motion is respected (no animated zoom).

## Solved colour advice (2026-12-20)

The advice is solved, not searched.

1. **The ideal per relationship** comes from the image alone. Take ChromaScope's best-rotated template, then move each
   colour to the nearest sector of that template; colours already inside stay put (colour harmonisation, Cohen-Or et
   al. 2006). The result is a target, plus the ideal fit it would reach.
2. **Solving for the grade.** The solver finds the grade that gets closest to that target: the shadows, midtones and
   highlights handles together with **Balance and Blending**, all solved jointly as one "ideal" grade.
   - Offsets are close to linear around the current edit, so they are a weighted least-squares solve.
   - Balance and Blending change the zone weights non-linearly and are solved by an outer search or a Newton step.
   - The optimal result (100%) is constrained by **skin protection only** (owner, 2026-12-20) and the sanity limits.
     **Neutrals are not protected**: grading with the wheels tints greys by definition, and a neutral limit forced the
     "optimal" grade to no change at all.
3. **Verification:** the result is verified on the real render, with one or two refinement steps if needed.
4. **What the card shows:** the ideal fit, the fit the grade can reach, and the current fit.
5. **Amount** (owner, 2026-12-20):
   - **0-100%** scales from no change to the **optimal** grade: the best fit that keeps skin protected.
   - **100-200%** continues past those protections towards the **unconstrained best fit**. At 200% the solve ignores
     skin protection too and keeps only the sanity limits. Every step past 100% must raise the ChromaScope fit
     (optimise and check the score itself, not only the distance to the target).
   - Past 100%, the slider and card make it visible that skin is no longer protected, for example with a
     subtle marker at 100% and a short note. They do not block it.

6. **Recompute on upstream edits** (owner, 2026-12-20):
   - White balance strongly affects the grade's result. When a white-balance edit is **released**, the Live wheel
     recomputes everything: the analysis image, the ideal targets, the solved grades, the Amount sweep and the
     best-fit marker.
   - The same applies to any edit upstream of the grade: exposure, tone, Rendering character, the mixer and the
     colour strip.
   - It recomputes on release, not on every drag frame. During a drag the previous options stay visible and are
     marked as out of date.
   - With GPU-batched analysis the recompute should take well under 100 ms.

**Known limitation, accepted:**
- Wheel grading shifts colour by brightness zone, not by hue, so the grade alone may not reach the ideal.
- **Planned extension:** an **"Auto" in the colour mixer and colour strip**, driven by the relationship selected in the
  Live wheel, using the same solver with per-hue-band controls.

## Sharpening, Lightroom-style (owner MUST, 2026-12-20)

Sharpening gets Lightroom's four controls and previews, built on exact ports underneath.

| Control | Behaviour | Underneath |
|---|---|---|
| **Amount** | strength, luminance only | darktable `sharpen` amount, ported exactly |
| **Radius** | size of the edge detail sharpened | darktable `sharpen` radius, ported exactly |
| **Detail** | low suppresses halos; high brings out fine texture (deconvolution-like) | **a blend of two engines:** darktable's halo-suppressed unsharp mask at low Detail, moving towards **deconvolution capture sharpening** (GreyCard's RawTherapee-derived RL deconvolution) at high Detail |
| **Masking** (0-100) | 0 sharpens everything; higher values limit sharpening to edges and protect smooth areas (skin, sky) | darktable's **details mask** (edge mask with threshold) from `blend.c`, ported exactly with the masks work |

**The Detail blend:**
- It is a continuous, documented mix. It must have no visible step anywhere along the slider, and it must be monotonic in
  perceived fine detail.
- At its extremes it reproduces each engine exactly: pure darktable USM at the low end, pure capture sharpening at the
  high end.
- The mix law (linear, or weighted by frequency band) is chosen by measurement on the corpus, at 100% in the Loupe.

**Previews (as in Lightroom):**
- Holding **Alt** while dragging a slider shows a greyscale preview:
  - **Amount** shows the luminance being sharpened;
  - **Radius** and **Detail** show the edges and detail affected;
  - **Masking** shows white where sharpening applies and black where it's blocked.
- The previews show on the photo and inside the **Loupe at 100%**.

**Other rules:**
- **Local use:** sharpening and its Masking slider are available inside local adjustment layers ("sharpen only the
  subject").
- **Speed:** every slider updates live at Fit and in the Loupe, with GPU versions for every engine. Each engine is first
  ported exactly and checked against its source (darktable for sharpen and the details mask, GreyCard and RawTherapee
  for capture sharpening).

## Workspaces and the system menu (owner direction, 2026-12-20; details to confirm)

**Top-bar workspaces** (today Library and Develop work; "Colour" and "Export" are inert placeholders):
- **Library, Develop:** as built.
- **Colour workspace (ChromaScope):** the former "Colour" placeholder becomes a full-screen colour workspace built on
  ChromaScope. It brings over the ChromaScope features that make sense inside an editor:
  - large analysis wheel, palette and the six relationships compared;
  - colour comparison and matching against a reference image or an earlier version;
  - series consistency across a shoot, linked to the Library's Color Constellation.

  ChromaScope features that don't fit an editor are dropped. The tab is named **"Color"** (owner, 2026-12-20).
- **Export:** a real export workflow (formats, profiles, size, sharpening for output, metadata, presets and a queue).
  This is the priority gap.
- **Also planned, after Lightroom** (owner, 2026-12-20):
  - **Print:** colour-managed, building on our soft proofing (darktable has a print view).
  - **Map:** GPS and geotagging (darktable has a map view).
  - **Slideshow.**
  - **Book** and **Web** are **skipped**.

**A real system menu bar:** File, Edit, Library, Develop, Photo, Settings, Tools, View, Window, Help.
- Menus are context-aware, so Library and Develop show their own items.
- Every menu command is also reachable from the command bar (Ctrl+K) and has a keyboard shortcut where one exists.
- The menus use Slint's menu bar (native on each platform where Slint supports it).
- The workspace tabs stay as the primary navigation.

## Map workspace: a globe that flattens as you zoom in (owner decision, 2026-12-20)

> **Revised (owner, 2026-12-21):** the Map will be a port of **darktable's map view core** (and the osm-gps-map
> library), with a LUMINEXIS UI/UX update on top. Very low priority, to be added later. The design below is the
> interim implementation.

**The view:**
- **World and country scale:** a 3D globe you spin and zoom, showing your photos as glowing clusters. It gives an
  at-a-glance view of everywhere you've photographed.
- **Region and street scale:** the globe **morphs smoothly into a normal flat map** (Web Mercator), where browsing and
  geotagging are precise and familiar. This is the globe-to-flat transition used by Apple Maps and Mapbox's globe mode.

It is rendered as our own wgpu viewport inside Slint (ADR-003), like the photo canvas and the Library viewport.

**What it does:**
- **Clusters and pins:** clusters split as you zoom. Selecting a cluster or pin selects those photos, and it ties into
  the Library's filters, the Time River and the Color Constellation (a map selection becomes a location filter chip).
- **Geotagging:**
  - drag photos onto the map;
  - assign a place by search, or by matching a GPS track (GPX) by time;
  - edit or remove locations.

  GPS is stored in the **catalogue only**, never written into originals or sidecars. Export's metadata switches decide
  whether it leaves the app.
- **Speed:** smooth at thousands of photos (clustering on the GPU or in an index), with no stutter during the morph.

**Map data:**
- **Globe and country scale** work **offline** from public-domain data (Natural Earth), so the Map opens instantly
  without a network.
- **Street-level detail** needs online map tiles from a provider whose terms allow this kind of app use. It is
  **opt-in and disclosed** (like the AI model downloads), with the provider configurable. OpenStreetMap's own tile
  servers are not used, under their usage policy.

**Build order:**
1. The flat map's core: pins and clusters, geotagging, and Library and filter links.
2. The globe as the zoomed-out layer, with the morph.
