# P5-12 result: Develop panel parity

## Changes (all in `luminexis/crates/lx-app`)
- `ui/shell.slint`: new `Card` (prototype `.card`: 12px radius, bg2, 1px line border; 56px header with chevron, 13.5px
  title, one-line mono summary, changed-count badge; header is clickable and toggles with Enter/Space, focus ring;
  body height animates 160ms with the prototype easing), `Chevron` and `Disclosure` (same chevron pattern for
  "Grading values", "Precise values", "Advanced", "Primaries", "Display luminance"). `IntentHeader` removed. Live wheel card radius 12.
- `ui/widgets.slint`: slider track 2px, 14px #f2f2f2 thumb with shadow (grows on hover/drag), 1px zero tick, accent fill,
  Temp (blue to amber) and Tint (green to magenta) gradient tracks (`gradient` property); 84/58px label/value columns,
  10px gap; value box 24px bg1 radius 6, transparent border until focus; changed-dot moved into the card padding.
  Double-click reset is unchanged.
- `ui/app.slint`: Light, Colour, Rendering, Detail, Optics built from `Card`; white-balance row restyled as the
  prototype select (plus the existing prev/next buttons); Colour card gets the Mixer note and a 32px band strip;
  Light and Colour default open, Rendering/Detail/Optics collapsed with summaries; `light-open`/`colour-open` are in-out.
  Reduced motion (`reduce-motion`) zeroes all new transitions.
- `ui/icons/chevron.svg`, `chevron-down.svg`: chevron glyphs.
- `src/headless.rs`: adds the `p5-12-panel-collapsed.png` and `p5-12-panel-all-collapsed.png` screenshots.
- `tests/pointer.rs`: the per-pixel constant follows the new slider travel (`width - 14px`, the prototype thumb size);
  tolerances unchanged.

## Tests
`cargo test --release --offline -p lx-app -p lx-semantic -- --test-threads=1`: all pass.

## Screenshots (docs/ui/shots)
`p5-12-panel-collapsed.png` (Light and Rendering collapsed, Colour open), `p5-12-panel-all-collapsed.png`,
and the regenerated `p5-11-*`, `p5-05-*` etc. (open Light/Colour visible in `p5-11-strip-edits.png`).

## Not reproduced exactly
- The chevron "rotation" is a 160ms cross-fade between a right and a down glyph: `transform-rotation` did not render
  in the software renderer, and `Path` has no rotation.
- Value-box hover border (TextInput exposes no hover state).
- Band strip is 32px, not the prototype's 26px chips, so the saturation ring and drag surface stay usable.
- The Detail/Optics cards are dimmed (`opacity .55`) as disabled placeholders, as in the prototype's `.off`.
- Live wheel / harmony chips content untouched (P5-09).
