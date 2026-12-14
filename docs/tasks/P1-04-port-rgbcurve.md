# P1-04 — Port darktable `rgbcurve` to Rust (Luna)

Port the CPU `process()` path of darktable 5.6.2's `src/iop/rgbcurve.c`, plus everything it calls for processing (not
the GUI), from `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\` (read-only), into a standalone std-only Rust crate,
`C:\Dev\LUMINEXIS\ports\lx-op-rgbcurve\`. No external crates: the build is offline.

1. **Params.** `Params` mirrors `dt_iop_rgbcurve_params_t`: the same field names, types, defaults, node arrays, curve
   types and the preserve-colors mode, and the module version. `Params::default()` must equal darktable's defaults.
   Port `commit_params` faithfully, including the curve LUT construction (`src/common/curve_tools.c`: cubic spline,
   centripetal, monotone Hermite) and the unbounded extrapolation (`dt_iop_eval_exp` / `dt_iop_estimate_exp`).
2. **Process.** `process(input: &[f32] /* RGBA */, w, h, &Params, &WorkProfile) -> Vec<f32>`, including the
   preserve-colors luminance modes and the work-profile luminance, with the same maths and float choices as the C code.
3. **Shape:** pure per-pixel functions (rayon-ready), no global state.
4. **Tests.** `tests/oracle.rs` reads fixtures from `C:\Dev\LUMINEXIS\ports\fixtures\rgbcurve\`.
   - **Format** (see `docs/tasks/P1-03-module-oracle.md`): `<case>.in.f32` and `<case>.out.f32` (little-endian f32,
     w×h×4) plus `<case>.json` (w, h, params by darktable field name, working profile).
   - **If the fixtures don't exist yet,** write the harness anyway and mark the tests `#[ignore]` with a clear message.
   - **Tolerance:** start strict, max abs 1e-5. Never loosen it; if a residual remains, explain its cause with
     evidence.
5. **Report.** Write `C:\Dev\LUMINEXIS\docs\tasks\P1-04-rgbcurve-result.md`: the C functions ported (names, LOC), the
   Rust LOC, test status and max error per case, every discrepancy and its cause, and what is not ported.

Rules:
- work only in `ports/lx-op-rgbcurve` and the result file;
- never modify darktable sources, ChromaScope or fixtures;
- no git.
