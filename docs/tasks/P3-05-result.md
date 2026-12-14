## Deviations, ranked by user impact

1. **History is not visible.** The Edit River is an empty placeholder despite six changed controls. Users cannot see or revisit the edit path. History is scheduled for slice 5, but the current build falls short of the “nothing hidden” principle.
2. **The current scope is visible but not selectable.** The right header says “Global” without the specified mask selector; the left Masks region also contains only Global. Mask interaction is scheduled for slice 6.
3. **The canvas footer lacks Inspector**, the entry point for a central slice 3 interaction. Before/After, Clip, Gamut and Change map show text states but lack the specified icons.
4. **The command bar is undiscoverable when closed.** There is no visible Ctrl+K affordance in the top bar. When open, `shadows +20` sits above `Shadows +40` without explaining whether +20 is an increment, a target, or a preview. The screenshot alone does not establish what execution does.
5. **Several defined elements remain placeholders or are absent:** the Live Wheel, Looks, Snapshots, Edit River, filmstrip, rating and flags. These belong to later slices; their absence should not be mistaken for evidence that the implemented controls are broken.
6. **The surround appears medium grey**, substantially lighter than the specified default 18% grey. The screenshot does not establish whether the selectable black and white surrounds exist.
7. **The displayed last render time is 232 ms.** That is above the 150 ms p95 budget for input-to-visible-frame latency, but one displayed sample cannot establish p95 or whether it measures the same interval.

## Hierarchy, density and alignment

- **Photo and surround:** The bright, wide grey surround competes with a dark image, particularly in the top and bottom bands. Use a consistent 12 px inset and a darker default surround.
- **Right panel:** The empty wheel consumes roughly 200 px of vertical space while useful Basic controls are compressed below it. Its “LIVE WHEEL” label is barely legible; an inactive placeholder should not dominate the panel.
- **Basic rows:** Labels, tracks and numeric fields form useful columns, but the labels and zero values are dim. Changed dots are small and easy to miss. The section’s “6 changed” count is also low contrast.
- **White-balance menu:** The menu overlays the whole Basic panel, is much wider than its trigger, and gives no visible selected-state mark. Long technical names are hard to scan in one uninterrupted list.
- **Command bar:** The input is visually dominant, but its result line is tiny and ambiguous. The bar has no visible instruction for applying or dismissing the result.
- **Footer and river:** Diagnostic buttons are small and low contrast; the shortcut hint is nearly invisible. The large empty history slot presents a feature-shaped blank instead of useful status.
- **Top bar:** The filename is prominent, but the render timing and zoom are faint and separated from their meaning. There is no visible command shortcut.

## Fix before slice 3

- Define neutral tokens: `chrome #262626`, `panel #303030`, `canvas-surround #2e2e2e` as an initial 18% grey target, `text #dedede`, `muted #a8a8a8`, and one cool focus accent. Reserve amber for advice. Verify contrast at actual size and make the surround selectable.
- Keep **28 px control rows**; use 12–13 px labels and 13 px tabular values. Align labels, tracks and values consistently; increase changed dots to 6 px and retain the panel count.
- Reduce the inactive wheel area to a compact, labelled placeholder until it works. Give the recovered space to the photo or controls.
- Add a visible **“Command  Ctrl+K”** affordance. In results, state the operation explicitly, for example **“Shadows: +40 → +60”** if input is relative, or **“Set Shadows to +20”** if absolute. Show **Enter to apply · Esc to close**.
- Make the white-balance menu match the trigger width where practical, mark the current selection with a check, and use a visible keyboard focus row. Keep long names readable without clipping.
- Add an **Inspector** footer toggle with icon, label and explicit on/off state. Replace the empty river placeholder with a concise **“History coming soon”** state until history is implemented.
- Record input-to-visible-frame latency separately from render duration and inspect p95 at full fit resolution before adding more interactive previews.

## Slice 3 interactions

- **Tone touch:** Make `T` and the footer entry discoverable. On press, lock the sampled zone and show a nearby, non-obscuring readout such as **“Shadows +40”**. During drag, show the affected area; on release, retain the precise value in its panel. Support arrows, Shift for larger steps, numeric entry, undo and reset.
- **Pixel inspector:** `I` enables a movable probe; arrows move it by one pixel, with a larger Shift step. Show tone zone, hue band, clipping/gamut and mask membership in a compact loupe. Clicking opens the relevant 2–4 controls with exact values and a clear close action; inspection itself makes no edit.
- **Variation strip:** `V` on a focused control opens five clearly labelled values centred on the current value. Arrow keys select, Enter applies and Escape cancels. Show the step size and pending/rendering state; cancel stale renders. Every variant must use a real render at full fit resolution.