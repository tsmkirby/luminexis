# P4-01 — Efficiency baseline: darktable at its best vs LUMINEXIS today (DeepSeek, measure only)

**Why.** `docs/adr/ADR-002-quality-efficiency-gates.md`: no phase moves on until LUMINEXIS matches or beats darktable's
efficiency at equal quality. This task measures the baseline. **Do not optimise anything.**

**Environment:**
- PowerShell. For cargo, prepend `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"`.
- Machine: i9-13900K, RTX 4090.
- Never open GUI windows.
- Originals are read-only: work on copies in `bench/work/` (create it; git-ignore it); hash the originals before and
  after.

**Tools:**
- **darktable-cli 5.6.2**, the official install. Its path is `DT_CLI` in `spikes/s3_oracle/oracle.py`. Use an
  isolated `--configdir` and `--cachedir` under `bench/work/`, `--core --library :memory:`, and copies of the RAWs.
  Read `oracle.py` for the exact invocation pattern.
- **LUMINEXIS:**
  - the bridge (`lx-dtbridge`, darktable CPU inside);
  - `lx-app --bench-latency`;
  - `lx-pipe` live tests;
  - `luminexis/crates/lx-dtbridge/examples/bench_preview.rs`.

**Corpus:** Nikon D750, Nikon Z6 II, Leica M10 DNG and Canon R6 CR3 (paths in `docs/CORPUS.md`,
`docs/phase0/S5-greycard.md`).

## Measurements
Take 5 runs after 1 warmup and report p50 and min for each.

1. **darktable whole-pipe, with default scene-referred processing** (no XMP edits):
   - export at full resolution and at a 1600 px long edge (`--width 1600 --height 1600`), 32-bit float TIFF;
   - with OpenCL **on** (`--conf opencl=TRUE`) and **off** (`--conf opencl=FALSE`). Confirm from the `-d opencl` output
     that the GPU was actually used.
   - Add `-d perf` and parse the **per-module times** (e.g. `[dev_pixelpipe] took X secs ... processed 'module'`).
   - Report the wall time, and the pipeline time excluding process start and file write if the log separates them.
2. **darktable per-module times** for the modules that matter: exposure and sharpen (enable sharpen through an XMP; see
   `make_xmp` in `oracle.py` and the sharpen params in `ports/fixtures/sharpen/*.json`), sigmoid, colorin, demosaic,
   highlights, channelmixerrgb. Give each with OpenCL on and off, at full resolution.
3. **LUMINEXIS today:**
   - bridge whole pipe: `Engine::render` at full resolution and Fit 1600, and `preview_render` (cached) after an
     exposure change; use or extend `bench_preview.rs`;
   - `lx-app --bench-latency` (UI input → visible frame) with `LX_SWAP=off` and `LX_SWAP=all` (if P3-10 has landed;
     check `docs/tasks/P3-10-result.md`; otherwise only off);
   - **Rust module kernels standalone at full resolution:** time `lx-op-sharpen` and `lx-op-exposure` `process` on a
     full-resolution float buffer (the fixture inputs are small, so synthesise one at 6032×4032×4 or tile a fixture).
     Write a tiny `examples/bench.rs` in each port crate; that is the only code you add to `ports/`;
   - **process memory:** the peak working set of `lx-app --bench-latency` (PowerShell `Get-Process` sampling, or the
     `PeakWorkingSet64` of the finished process);
   - **app cold start:** process start → first frame shown, if `lx-app --screenshot` logs it; otherwise note that it is
     not measurable yet.

## Output
`docs/bench/BASELINE.md` (create the folder), at most 120 lines:
- the machine and date;
- table A: whole pipe (darktable OpenCL on / off vs LUMINEXIS bridge, at full and 1600);
- table B: per module (darktable OpenCL on / off vs our Rust kernel);
- table C: UI (input → frame, cold start, memory);
- a "gap" column (LUMINEXIS ÷ darktable-best) on every row;
- the exact commands used, the original hashes before and after, and anything that could not be measured and why.

Put the raw logs in `bench/work/logs/` (git-ignored).

**Rules:**
- No git.
- Do not edit source outside `ports/*/examples/bench.rs` and the new `bench/` and `docs/bench/` folders.
- Don't touch `lx-chroma` or `ports/lx-op-sigmoid` (other agents are working there).
