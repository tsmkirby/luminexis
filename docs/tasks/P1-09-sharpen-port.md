# P1-09 — `sharpen`, step 2 of 3: faithful port (Luna)

Read `docs/PORTING.md`, then `docs/ports/sharpen.md` including the **Opus review** section at the end, which overrides the
earlier text. Port darktable's CPU `sharpen` (`spikes/s4_dt_build/src/src/iop/sharpen.c`, read-only) into a new std-only crate
`ports/lx-op-sharpen`, following the layout of `ports/lx-op-rgbcurve`.

API: `Params { radius, amount, threshold }` (defaults 2.0 / 0.5 / 0.5), `commit(&Params) -> Data`, and
`process(&Data, input: &[f32] /*RGBA-layout Lab, 4ch*/, width, height, roi_scale: f32, iscale: f32, out: &mut [f32])`.

Requirements:
- Keep the C precision and order exactly: the f32 kernel and accumulators in ascending order, the double sigma2 narrowed to f32, `MAXR = 12`, vertical then horizontal passes, the unchanged `rad` border, the identity cases, and the strict `>` threshold gate.
- Leave the alpha of output interior pixels as whatever is in `out`. Copy borders whole.
- Unit tests:
  - identity cases (radius 0; image smaller than `2*rad+1`);
  - amount 0 gives L unchanged;
  - threshold 100 suppresses all detail;
  - the gate boundary (`absdiff == threshold` → no change);
  - a width not divisible by 4;
  - the radius-99 clamp.
- `tests/oracle.rs`: the same format as the rgbcurve oracle test, reading `ports/fixtures/sharpen/<image>__<case>.{in.f32,out.f32,json}` when that folder exists, otherwise skipping with a message. Compare channels 0–2. Report max/mean per case, collect all failures and assert at the end. Set the tolerance constant to 1e-5 for now; Opus decides it from measured sensitivity. The json gives params, width, height and the scale fields. Read the keys defensively, and record the names you expect in the README.
- `cargo test --release --offline` must pass the unit tests.

Write `docs/tasks/P1-09-sharpen-result.md` with the C-to-Rust function map (file:line) and the test output. Std only. Offline.
Do not touch other crates, the fixtures, `luminexis/` or `spikes/`. No git.
