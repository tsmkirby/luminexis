# P4-19b — colorin matrix path: resolve the two blockers and finish the port (Grok, escalated)

DeepSeek attempted `docs/tasks/P4-19-colorin-port.md` (read it; the same requirements and rules apply) and stopped on
two structural blockers. The end of its log, `docs/tasks/P4-19-deepseek.log`, has the details.
1. **Gate 1 (`commit_params`).**
   - The committed colourant matrices come from lcms2 (`cmsCreateRGBProfile`, `cmsAdaptToIllumination`, its own D50/D65
     constants and rounding).
   - Deriving them from `adobe_XYZ_to_CAM` → primaries → D65 RGB→XYZ → Bradford to D50 lands within 1e-6..1e-5 but is
     not bit-exact. The s15f16 quantisation variant is worse.
   - **Pin down lcms2's exact path:** the lcms2 version bundled in the s4 runtime, and its source if it's available in the
     build tree, or its disassembly.
   - Using the `lcms2` Rust crate (bindings to the same C library) for `commit_params` is acceptable **only if** native
     Rust cannot reach bit-exactness. Record which approach you used and why. The per-pixel matrix loops must be native
     Rust.
2. **Gate 2 on the corpus cases** (`nikon_z_9`, `leica_m10`, `canon_r6`). The module behaves as if its input were
   `(captured + 2⁻¹²)·corr`. Find where that offset comes from, for example:
   - the capture tap position, or a `processed_maximum` / `dt_iop_buffer_dsc` effect;
   - a black-level or rawprepare residue;
   - a clip or normalisation step at the start of colorin's `process`.

   Use the fixture JSONs (`docs/tasks/P4-15-result.md` describes the descriptor fields). The synthetic cases already
   pass in DeepSeek's draft.

**Deliver:**
- `ports/lx-op-colorin`, bit-exact on every captured matrix-path case, or with a proven, documented undefined residual;
- the `camera_to_lab` / `camera_to_working` matrices API;
- lx-par threading;
- `docs/tasks/P4-19-result.md`.

**Rules:** as P4-19. No git. Don't touch `lx-pipe` or `lx-app` (P4-17 is running there).
