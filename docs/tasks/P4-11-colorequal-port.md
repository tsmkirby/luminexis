# P4-11 — colorequal: faithful Rust port (Grok)

**Why now.** Colour touch drives darktable's `colorequal`, the Color Mixer. A colour-touch drag costs **209 ms p50**
input → frame (P4-08b, release), over the 150 ms budget, and colorequal's CPU path is the likely cost. ADR-002 (total
efficiency) requires a native Rust port first, then multithreading and a GPU twin.

**Read:**
- `docs/PORTING.md`
- `docs/ports/colorequal.md`, **including the Sol review (2026-12-14)**:
  - the non-resized guided filter aliases full-resolution buffers;
  - it feeds already-blurred UV into the final blend;
  - it blurs the hue-correction lane.
  The review asks for those intermediates to be captured.
- `spikes/s4_dt_build/src/src/iop/colorequal.c` and its helpers (guided filter, UCS/JCH conversions, chromatic
  adaptation), read-only
- the s4 DLL `spikes/s4_dt_build/install/lib/darktable/plugins/libcolorequal.dll`, for compiler lowering
- `docs/tasks/P3-08b-result.md` (sigmoid) and `docs/tasks/P4-09-result.md` (AgX): what made those bit-exact (UCRT libm,
  `expf` lowering, association order, `static` pointer identity)
- `ports/lx-op-agx` as the template

**Fixtures:** `ports/fixtures/colorequal/` (from P1-08). If the guided-filter aliasing paths are not covered, extend the
capture with `tools/module_oracle` `plan.rs` (see `docs/tasks/P4-04-result.md`) and add the cases Sol's review lists.

## Requirements
1. A faithful CPU port in `ports/lx-op-colorequal`: params, `commit_params` (LUT builds, the periodic RBF), and `process`
   (the guided-filter path, including its aliasing behaviour).
2. Gate 1: commit data bit-exact. Gate 2: pixels bit-exact on channels 0–2. The tolerance is 0; never loosen it.
   Document any undefined-output case the way AgX did.
3. **Timing:** stock darktable `colorequal` time vs the Rust port, single-threaded, at Fit 1600 and at full resolution
   (informational).
4. Build and test it yourself: in PowerShell, prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.

**Rules:**
- No git.
- Touch only `ports/lx-op-colorequal/`, `tools/module_oracle/` (fixture capture only) and the result file.
- Fixtures and `spikes/` are read-only.

**Deliverable.** `docs/tasks/P4-11-result.md`: the gates, the root causes with references, the timing, and open items.
