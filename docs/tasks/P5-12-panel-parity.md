# P5-12: Develop panel visual parity with the accepted prototype (Sonnet)

**Owner:** the real app's modules look completely different from the prototype. They are much less refined, with no
expand/collapse guidance (the chevron arrow, etc.).

**Reference.** `prototypes/develop-v2.html` is the accepted design (`docs/ui/V2-DESIGN.md`, status accepted). A
rendered reference, with the right column visible, is `docs/ui/shots/prototype-reference-1920x1300.png`. The app now
is `docs/ui/shots/p5-11-strip-edits.png`. Read the prototype's CSS (`.card`, `.chips8`, slider, disclosure,
`summary`, the count badge and the tokens) and its card-building JS to match it exactly.

**Match in `lx-app` (Slint, offscreen-verified):**
- **Cards** (Live wheel, Light, Colour, Rendering, Detail, Optics; whatever the prototype shows):
  - the prototype's card chrome: background, radius, border, padding and spacing;
  - a header row with a **chevron that rotates on expand/collapse**, the title, a one-line summary of what changed
    ("As shot · no changes", "Exposure +0.35 · Highlights −25 …") and the changed-count badge;
  - the header is clickable, with a keyboard toggle;
  - collapsed cards show only the header and summary;
  - an animated height and chevron transition (respect reduced motion if the app has a setting).
- **Sliders:** the prototype's track and thumb styling, gradient tracks for Temp and Tint, the value box style, and
  the reset affordance (double-click). The row height and typography follow the tokens.
- **"Precise values" and "Grading values" disclosures:** the same chevron disclosure pattern.
- **Typography and colour tokens** from the prototype's `:root` (map them into `ui/tokens.slint`).
- **Default state:** match the prototype's (Light and Colour open; the others collapsed with summaries).

**Out of scope:**
- don't change behaviour or bindings;
- don't touch the Harmony row's content (P5-09 will);
- no other layout changes beyond the right column, unless they are needed for parity.

**Verify:**
```
cd C:/Dev/LUMINEXIS/luminexis; export LX_RUNTIME="$(pwd)/runtime/darktable" PATH="$(pwd)/runtime/darktable/bin:$PATH"
cargo test --release --offline -p lx-app -p lx-semantic -- --test-threads=1
cargo run --release --offline -p lx-app -- --screenshot-v2 ../docs/ui/shots "C:/Dev/LUMINEXIS_data/corpus/nikon/Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF"
```
- Add `p5-12-panel-collapsed.png`: some cards collapsed, showing the summaries and chevrons.
- **Compare** your screenshots with the reference image by viewing both, and iterate until the right column visibly
  matches.

**Rules:**
- No git.
- Never open a GUI window.
- All tests pass; don't loosen any.
- Touch only `lx-app` (`ui/*.slint`, plus the controller only where a summary string or collapse state needs data).

**Report** in `docs/tasks/P5-12-result.md`: the changes, the tests and the screenshots, plus any prototype element you
could not reproduce in Slint, and why.
