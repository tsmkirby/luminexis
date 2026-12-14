# S2, round 4 (Luna): the wheel table precision

Diagnosis (by Opus, measured on the Python reference):
- The histogram is sensitive to the wheel lookup table at the 1e-4 degree level. Shifting ChromaScope's
  `_WHEEL_LUT` by 1e-4 degrees gives L1 1.2e-4; by 1e-3, L1 1.2e-3.
- Rust's remaining L1 of 4.7e-4 therefore points to a Rust `oklab_to_wheel` or table that is off by a few 1e-4
  degrees. The old wheel test (0.01 degrees) could not see that. It is now tightened to 1e-5 degrees in
  tests/oracle.rs line 64; leave it.

Make the Rust wheel mapping match ChromaScope to 1e-5 degrees by reproducing exactly
`chromascope/color/wheel.py::_build`:
- `colorsys.hsv_to_rgb(w/360, 1, 1)` in float64, for w = 0, 0.25, ... 359.75;
- `srgb_decode`: check its dtype; `chromascope/color/__init__.py` `srgb_decode` returns float32, so emulate that
  rounding;
- `@ SRGB_TO_XYZ.T` (float64 matrix from the primaries);
- `xyz_to_oklab`: check its exact dtype path;
- degrees(arctan2) % 360, `np.unwrap`, `np.maximum.accumulate`, plus `arange * 1e-9`;
- `oklab_to_wheel`: `OK0 + (h - OK0) % 360`, then `np.interp` over the extended tables, then % 360.

Then build `_WHEEL_LUT` exactly as `harmony/probe.py` line ~49 does: `oklab_to_wheel(np.arange(0, 360.01, 0.01))`,
`np.unwrap` in radians, then cast to float32.

Get `cargo test --release --offline` fully green WITHOUT loosening anything, and confirm that the fit scores and
rotations then also pass. Update docs/phase0/S2-result.md with the final errors and every bug found.
