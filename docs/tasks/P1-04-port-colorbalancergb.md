# P1-04 — Port darktable `colorbalancergb` to Rust (Luna)

Port the CPU `process()` path of darktable 5.6.2's `src/iop/colorbalancergb.c`, plus everything it calls for
processing (not the GUI), from `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\` (read-only), into a standalone std-only Rust
crate, `C:\Dev\LUMINEXIS\ports\lx-op-colorbalancergb\`. No external crates: the build is offline.

1. **Params.** `Params` mirrors `dt_iop_colorbalancergb_params_t`: the same field names, types and defaults, and the
   module version. `Params::default()` must equal darktable's defaults. Port `commit_params` (params → precomputed
   data) faithfully.
2. **Process.** `process(input: &[f32] /* RGBA */, w, h, &Params, &WorkProfile) -> Vec<f32>`, in the same colour spaces
   and with the same maths as the C code, including the helpers from `src/common/*` (colour space conversions such as
   JzAzBz and the darktable UCS, matrices, gamut mapping, the chroma helpers used). Keep the C float/double choices.
3. **Shape:** pure per-pixel functions (rayon-ready), no global state.
4. **Tests.** `tests/oracle.rs` reads fixtures from `C:\Dev\LUMINEXIS\ports\fixtures\colorbalancergb\`.
   - **Format** (see `docs/tasks/P1-03-module-oracle.md`): `<case>.in.f32` and `<case>.out.f32` (little-endian f32,
     w×h×4) plus `<case>.json` (w, h, params by darktable field name, working profile).
   - **If the fixtures don't exist yet,** write the harness anyway and mark the tests `#[ignore]` with a clear message.
   - **Tolerance:** start strict, max abs 1e-5 on the output. Never loosen it; if a residual remains, explain its
     cause with evidence.
5. **Report.** Write `C:\Dev\LUMINEXIS\docs\tasks\P1-04-colorbalancergb-result.md`: the C functions ported (names,
   LOC), the Rust LOC, test status and max error per case, every discrepancy and its cause, and what is not ported
   (OpenCL, GUI).

Rules:
- work only in `ports/lx-op-colorbalancergb` and the result file;
- never modify darktable sources, ChromaScope or fixtures;
- no git.
