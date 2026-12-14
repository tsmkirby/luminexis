# P4-08b — Colour touch revisions (Grok)

Opus reviewed `docs/tasks/P4-08-result.md` and `docs/ui/shots/p4-08-colour-touch.png` against `DEVELOP-UI.md`
principle 7 (innovative AND intuitive). Three changes are required.

1. **Weights: intuitive over basis-exact.**
   - Today one drag moves up to five bands, including **negative lobes** (`Blue +37.7 · Cyan +6.9 · Lavender −4.1 · Green
     −1.8 · Magenta +1.1`), and the scope reads "8 changed". Users see sliders they never targeted moving the wrong way.
   - **New rule:**
     - from the RBF weights, keep only **positive** weights ≥ **0.10**; that is normally the one or two bands the colour
       sits between, three at most;
     - **renormalise** them so that the **sampled pixel's** change equals the gesture, i.e. the colorequal curve value
       at the locked hue moves by `d`. Solve that with the actual basis rather than assuming a sum of weights = 1, and
       document the method.
   - Keep the full-basis weights only as an internal diagnostic. The readout and history show only the kept bands.
   - Add a test: a mid-hue sky pixel moves ≤ 2 bands, all in the drag direction, and the curve at the sampled hue moves
     by `d` within 1e-4.
2. **The neutral gate is too permissive.** The near-neutral silver ball sampled as "blue" with weight 0.94.
   - Set the gate from perception, not from the inspector's neutral cut. Use OKLab chroma (`lx-chroma` has the
     conversion; you may depend on it read-only), starting at about **0.02** and calibrating on the D750 corpus image:
     the silver and grey areas must report "No colour here", while saturated fabric must be editable.
   - Document the threshold with evidence, e.g. a list of probe points and their chroma.
3. **The range highlight is too dark.** Unaffected pixels are nearly black, so the context is lost.
   - Dim them to about **45%** brightness and add a thin outline, or similar, so the affected region still reads clearly.
   - Keep it computed once at axis lock, at full fit size.

Also:
- **Release latency.** Report the colour-touch drag p50/p95 on a **release** build, through `--bench-latency` (add a
  colour-touch row), with `LX_SWAP=all`. The debug-only number does not count.
- Regenerate the screenshots `p4-08-colour-touch.png` and `p4-08-mixer.png` offscreen.

**Build and test yourself:**
- prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`;
- `cargo test -p lx-semantic -p lx-app -- --test-threads=1`;
- `cargo run --release -p lx-app -- --bench-latency`.

**Rules:**
- No git.
- Don't touch `ports/`, `spikes/`, `lx-pipe` or `lx-dtbridge`; `lx-chroma` is read-only.
- No GUI windows. Originals are read-only. Full fit resolution only.

**Deliverable.** Append a `## P4-08b revisions` section to `docs/tasks/P4-08-result.md`.
