# P1-05 — rgbcurve port, round 2: make it pass against the real oracle (Luna)

The fixtures now exist: `C:\Dev\LUMINEXIS\ports\fixtures\rgbcurve\`.
- **Names:** `<image>__<case>.in.f32` and `.out.f32` (little-endian f32, w×h×4, RGBA, alpha 0), plus `<image>__<case>.json`.
- **Images:** `leica_m10` and `nikon_z6_2`, 512×341.
- **Cases:** r1–r8 and p0–p6 (see `README.md` there for the case meanings and enum values).
- **JSON contents:** every param by darktable name as read back from darktable, including all
  `curve_nodes[ch][i].x|y`, `curve_num_nodes`, `curve_type`, `curve_autoscale`, `compensate_middle_grey` and
  `preserve_colors`, plus the working profile (linear Rec.2020, scene-referred, unbounded).
- **Tap semantics:** documented in `docs/tasks/P1-03-result.md`.

**Work in `C:\Dev\LUMINEXIS\ports\lx-op-rgbcurve\` only:**
1. Make `tests/oracle.rs` decode each case's JSON into `Params` and the work profile (it currently uses defaults),
   then un-ignore it.
2. Implement `compensate_middle_grey`: the profile-aware node conversion in `rgbcurve.c` and
   `src/common/iop_profile.*`, using the linear Rec.2020 work profile, so the matrices and Lab conversion must be
   exact.
3. Make every case pass at max abs 1e-5. Also report the mean abs error per case.
   - Never loosen the tolerance.
   - If a residual remains, find the cause with evidence: float vs double, LUT resolution, extrapolation.
   - Note `docs/tasks/P1-03-result.md`: identity r1 changes values by up to 3e-4 (the LUT and extrapolation path),
     and the port must reproduce that.
4. Update `C:\Dev\LUMINEXIS\docs\tasks\P1-04-rgbcurve-result.md` with real results per case and every bug found.

Rules:
- std only (offline);
- never modify fixtures, darktable sources or anything outside the crate and the result file;
- no git.
