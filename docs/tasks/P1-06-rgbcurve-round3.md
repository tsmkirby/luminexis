# P1-06 — rgbcurve, round 3 (Luna): fix by evidence

Diagnosis from round 2's per-case table (`docs/tasks/P1-04-rgbcurve-result.md`), by Opus:

1. **Luminance norm.** p0 (preserve none) is close (max 2.7e-5), but p1 (luminance) and r2 (the same S-curve in the
   default luminance mode) are off by 0.047.
   - So the curve is nearly right and the **preserve-colors luminance path is wrong**.
   - Port `dt_rgb_norm` exactly (`src/common/rgb_norms.h`) and `dt_ioppr_get_rgb_matrix_luminance`
     (`src/common/iop_profile.h`) for the linear Rec.2020 work profile. Check whether the profile is marked nonlinear
     (it isn't), and which matrix row darktable uses for Y.
   - Also check the ratio application in `process`: how `ratio = lut(norm) / norm` handles norm ≤ 0, and
     clamping/min.
2. **Manual per-channel mode** (`curve_autoscale` = manual RGB): r3 (red-only lift) is off by 0.09.
   - Check the per-channel branch: each channel uses its own curve, and the green and blue curves are identity.
   - Check the autoscale enum values against `README.md` in the fixtures folder.
3. **Curve types:** r6 (Catmull-Rom) and r7 (cubic spline) are off by 0.07–0.1. Compare `curve_tools.c`
   `CurveDataSample` and `interpolate_set` / `interpolate_val` exactly, including how darktable builds the 0x10000 LUT
   (`dt_iop_rgbcurve_params` → `curve_data`, `res = 0x10000`), x scaling, and clamping at the ends.
4. **The 2.5e-5 residual everywhere, including the identity at 1.3e-4.** That is the LUT lookup path.
   - darktable uses `extrapolate_lut()` / `lookup_unbounded()` (`src/develop/imageop_math.h` or similar) with a LUT
     of 0x10000 entries and linear interpolation between entries; values ≥ 1 use the `unbounded_coeffs` exponential
     fit.
   - Port those helpers exactly, including the index scaling `(LUT_SIZE − 1) * v` and the float32 interpolation.
5. **compensate_middle_grey** (r5 NaN, r8): port `dt_ioppr_compensate_middle_grey` / `dt_ioppr_uncompensate_middle_grey`
   exactly (`src/common/iop_profile.c`) for the linear Rec.2020 profile. Guard the NaN source and find which value
   becomes NaN.

Work only in `ports/lx-op-rgbcurve`. Never loosen the 1e-5 limit. Update `docs/tasks/P1-04-rgbcurve-result.md` with the
per-case table after the fixes and the bugs found. Std only, offline, no git, never modify the fixtures or darktable.
