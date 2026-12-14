# P1-01 — Cargo workspace and `lx-dtbridge` crate (Grok 4.7 High-Fast)

Read: `CLAUDE.md`, `docs/adr/ADR-001-foundation.md`, `docs/PHASE1-PLAN.md`, `docs/phase0/S6-result.md`, and the S6 code in
`spikes/s6_dt_bridge`.

## Deliver
1. **Workspace.** Create a Cargo workspace at `luminexis/` (repo root) with crates `lx-core` (minimal: image buffer type
   `ImageF32 { w, h, channels, data: Vec<f32> }`, error type) and `lx-dtbridge`. Other planned crates come later.
2. **`lx-dtbridge`.** Productionise the S6 shim and wrapper:
   - **C shim:** move `c/dtbridge.{h,c}` into `luminexis/crates/lx-dtbridge/c/`. Add a build script, `build_shim.sh`,
     that builds it with MSYS2 UCRT64 against the pinned darktable build in
     `spikes/s4_dt_build/install` (read-only; commit `20891f6`).
   - **Runtime staging:** `stage_runtime.ps1` (or `.sh`) copies `dtbridge.dll`, libdarktable, the required MSYS2
     UCRT64 DLLs (resolve them with `ldd` or `ntldd`, and list them in a manifest), darktable's `lib/darktable`
     modules and `share/darktable` data into `luminexis/runtime/darktable/`. That directory is the only place the app
     loads from; it is git-ignored. Record its total size.
   - **Safe Rust API:**
     - `Engine::start(runtime_dir, config_dir, cache_dir) -> Engine`: a dedicated engine thread owns the darktable
       singleton, and calls are sent over a channel, so `Engine` is `Send + Sync` and callers never touch the
       non-thread-safe C API;
     - `load(path) -> ImageId`, `apply_xmp`, `set_param(module, field, f64)`, `get_param`, `set_enabled`, `history()`;
     - `render(id, RenderSize::{Full, Fit(w, h)}) -> ImageF32` (linear Rec.2020 RGBA);
     - `render_until(id, "pre:<op>")` for pipe taps.
   - **Errors:** proper error types; never panic across FFI; `SetErrorMode` as in S6.
   - **Safety:** the engine always works on a copy of the input file inside its cache dir and never writes beside the
     original. Assert that in a test by hashing the fixture before and after.
3. **Tests** (`cargo test -p lx-dtbridge`, run against the staged runtime):
   - bit-identical against the darktable-cli oracle (`spikes/s3_oracle/oracle.py`) for the stock render of
     `leica_m10.dng` and one Nikon NEF from `C:\Dev\LUMINEXIS_data\corpus\nikon`;
   - `set_param` exposure round-trip;
   - a pipe-tap test (`pre:exposure` × 2 == exposure +1 EV with compensations off, as in S6);
   - concurrent calls from 4 threads serialise correctly;
   - fixture hashes unchanged.
4. **Bench:** example `bench_slider`, which records init time, the first render, and p50/p95 of 50 exposure
   re-renders at `Fit(1600, 1600)`.
5. **Write `docs/tasks/P1-01-result.md`:** build steps, runtime size, DLL list, test results, bench numbers and risks.

Rules:
- never modify `spikes/s4_dt_build`, `C:\Dev\ChromaScope` or the corpus;
- never open windows;
- no git commands;
- never loosen a comparison.

Phase 0 fixtures: the `leica_m10.dng` and `canon_r6.cr3` paths from `docs/phase0/SPIKES.md`.
