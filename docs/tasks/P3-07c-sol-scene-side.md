# P3-07c — Sol: GreyCard scene/display-side pipeline and infrastructure evaluation

Read `docs/tasks/P3-07-greycard-sourcing.md` first. Its context, criteria, categories and rules apply.

**Scope.** Everything after the working-space conversion, plus the infrastructure.

**Pipeline:**
- Warp and Lens (`greycard-lens`, lensfun);
- Defringe;
- masks and Retouch (only the pipeline side, not the AI models);
- LocalContrast;
- Dehaze (from darktable hazeremoval);
- Sharpen and capture sharpening (RawTherapee);
- **Finish** (`greycard-render/src/finish.rs` and `finish/`, `greycard-viewport` `viewport.wgsl`): exposure, contrast, tone
  shifts, tone equalizer, colour mixer, grading, look tables, output sharpen;
- AgX (`render/agx.rs`, compare it with darktable `src/iop/agx.c`);
- the default per-channel display curve;
- gamut and output (lcms2, soft proof, OKLab gamut);
- export resampling (lanczos, reduce).

**Infrastructure:**
- the GPU plumbing and the CPU-reference/WGSL-twin test pattern (`greycard-gpu/src/plumbing.rs`, `memory.rs`,
  `transfer.rs`);
- the kept-points cache (`core/src/kept.rs`, engine walk);
- viewport scopes;
- `greycard-match` (camera colour match);
- `greycard-edit-io` (Lightroom/XMP import);
- the library index.

**For each piece:**
1. **Find the darktable counterpart** (`spikes/s4_dt_build/src/src/iop/*.c`, 5.6.2, read-only) and the LUMINEXIS
   equivalent:
   - our controls map to darktable exposure, sigmoid, toneequal, colorbalancergb, colorequal, rgbcurve, sharpen and
     channelmixerrgb (see `docs/ui/CONTROLS.md`);
   - ports already exist in `ports/`.
   List the concrete departures with file:line.
2. **Rate** each criterion from P3-07 (fidelity, quality, engineering, licence, strategy) as high/med/low with one line
   of evidence each.
3. **Recommend** PORT-DT / BORROW-GC / REFERENCE-GC / BUILD, with the reason, the lift-out cost (person-days, an
   estimate) and the validation needed.

**Answer specifically:**
- **The Finish stage.** GreyCard's finish is its own design, not darktable's. Our semantic layer currently drives darktable
  sigmoid, toneequal, colorbalancergb and colorequal. Should our tone/colour core stay darktable-parity (PORT-DT), or is
  any GreyCard finish operation better enough to adopt? Judge on image quality, not convenience. Where we should BUILD
  something new (e.g. tone touch / zone-based tone, a ChromaScope-driven grading core in OKLab), say so and why.
- **Which GreyCard infrastructure patterns** should we copy into `lx-pipe` (stage list, kept points, GPU twins, layering
  test)?
- **The dividing line.** Where should the "darktable parity" zone end and "our own" begin on the scene/display side?

**Output.** `docs/tasks/P3-07c-result.md`:
- a summary table first: piece | GreyCard file | origin | departures | recommendation | cost;
- then the evidence.

Keep it under about 400 lines.
