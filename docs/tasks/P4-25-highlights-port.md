# P4-25 — highlights: faithful Rust port, opposed mode first (DeepSeek, medium; escalate to Grok on a structural mismatch)

**Read:**
- `docs/ports/highlights.md`, **including the Sol review**:
  - opposed depends on whole-image chroma estimates and cached clip state;
  - INPAINT and SEGMENTS are CPU-only;
- `docs/ports/highlights-fixtures.json`;
- `docs/tasks/P4-15-result.md`: the fixture format (mosaic windows, `in_margin`, `valid_interior`, `processed_maximum`);
- the templates `ports/lx-op-rawprepare` (mosaic windows, global-coordinate CFA sites, thread invariance) and
  `ports/lx-op-agx`;
- the source: `spikes/s4_dt_build/src/src/iop/highlights.c` and `iop/hlreconstruct/*.c`, read-only.

## Do
- Create `ports/lx-op-highlights`, in this order:
  1. **opposed** (the default);
  2. **clip**;
  3. segmentation, laplacian and inpaint/LCH if time allows.
- Gate 1 is commit data; gate 2 is pixels within the captured window. The tolerance is 0. Document undefined cases.
- Multithread with `ports/lx-par`, using global coordinates for every CFA or site decision (the P4-20b lesson). Add a
  `thread_invariance` test.
- Run `cargo test --release -- --nocapture` with `LX_THREADS` unset and with `LX_THREADS=1`. Prepend
  `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.
- After two honest attempts at a structural mismatch, stop and write it up.

**Rules:**
- No git. Touch only `ports/lx-op-highlights/` and `docs/tasks/P4-25-result.md`.
- Write and reply only in English. Do not ask for confirmation; you are authorised; implement now.
