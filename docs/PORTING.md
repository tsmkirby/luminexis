# How we port a darktable or ChromaScope module to Rust (owner direction, 2026-12-13)

**The source is the specification.** READMEs, docs, fixture notes and summaries are not: in the rgbcurve port, all three
bugs came from trusting them instead of the code. Every module goes through three gated steps.

## 1. Read: the source dossier (`docs/ports/<module>.md`, written before any Rust)
Trace from `commit_params()`, `process()` and anything they reach (`src/common/*`, `src/develop/*`, `gui/draw.h`
helpers used by processing). Record, with file:line references:
- **Call graph.** Every function on the processing path, with its LOC, and which are pure maths and which touch
  pipeline state.
- **Data.** The params struct (field, type, default, `$DEFAULT`/`$MIN`/`$MAX` from the introspection comments), the
  version and `legacy_params`, and the data struct built by `commit_params`.
- **Enums and constants.** Values copied from the defining header, never from docs. Magic numbers, LUT sizes and
  resolutions (e.g. `0x10000` vs `0xffff`), clamps.
- **Numerics.**
  - float vs double for each expression;
  - the order of operations where it matters (sums, matrix products);
  - integer truncation and rounding (`(int)`, `+0.5`, `CLAMP`);
  - nearest vs interpolated lookups.
- **Environment.**
  - the colour space in and out (`input_colorspace` / `output_colorspace`);
  - the work-profile data used: matrices come from the LCMS-built ICC profile, Bradford D50, s15.16, so derive them
    exactly;
  - TRCs;
  - ROI/scale dependence (preview vs export);
  - tiling;
  - the blend interaction.
- **Hazards.** Non-determinism, OpenCL-only paths, NaN/Inf handling, caches inside `piece->data`.
- **Oracle plan.** The fixture cases needed to cover every branch, and the expected sensitivity (e.g. one LUT quantum)
  that sets the tolerance.

The dossier is reviewed (by Opus) before porting starts.

## 2. Port faithfully (`ports/lx-op-<module>`)
- Translate the dossier one function at a time, keeping the C precision and operation order. No "improvements".
- Differential tests against the fixtures for every case. Each tolerance is justified in the dossier by measured oracle
  sensitivity; never loosened to pass.
- Done = every case passes. Residuals that can't be removed are explained with evidence and accepted by Opus.

## 3. Optimise for Rust (only after parity)
- Follow [`PERFORMANCE.md`](PERFORMANCE.md) and put its checklist, filled in, in the module's result file.
- Idiomatic structure (no globals, explicit data), `lx-par` over rows, SIMD with `lx-vmath`, precomputed LUTs.
- A WGSL twin for interactive stages, tested against the CPU reference (the S1 pattern).
- The parity tests must stay green after every change. Benchmark before and after (`criterion`), and record the gains
  in the module's result file.
- Changing numerics for speed (e.g. f64 → f32, or interpolating where darktable rounds) is a deliberate, documented
  deviation with its measured visual impact, decided by Opus and the owner, never silent.

## Roles
- **Dossiers:** Sol or Opus (reading the source needs care, not speed); the other one reviews.
- **Faithful port:** Luna or Grok, against the dossier.
- **Optimisation:** Grok.
- **Review and tolerance decisions:** Opus, with Sol as independent numerics verifier.
- **Source inventories and call-site maps:** Haiku.

## The shipped object is the oracle (Opus, 2026-12-15)
- **Gate references:** when a module is built with `-ffast-math` (or is vectorised), its gates compare against the
  **shipped** darktable build: fixture captures, or a C reference compiled with the exact shipped command, proven
  byte-identical where possible. A strict-IEEE rebuild of the source is never a gate reference.
- **Transcribing the lowering is allowed** (precedents: colorin `mat3inv`, channelmixerrgb, RCD) when it is recovered
  from evidence (disassembly, `-fdump-tree-optimized` GIMPLE, ablation of flags) and verified lane for lane. Guessing a
  lowering without that evidence is not allowed.

## Hardware-defined instructions (Opus, 2026-12-15, from RCD P4-43)
Where darktable's shipped build uses an approximate instruction (`rcpps`/`rsqrtps`), its output depends on the CPU's
own lookup table.
- Intel and AMD tables differ, so **darktable's own output differs between vendors**.
- Ports reproduce the oracle machine's table as a constant (`ports/lx-op-demosaic-rcd/src/rcp_table.rs`, proven over
  every input). LUMINEXIS is therefore deterministic on every CPU and equals darktable-on-Intel (i9-13900K).
- Record each such site in the port's dossier.
