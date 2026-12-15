# P5-03v — verification of Sol's v2 Develop shell

Verifier only, no source edits. cargo/rustc 1.100.1, PowerShell, cwd `luminexis`. Every exe needs `runtime\darktable\bin`
on PATH (`libgomp-1.dll` import; `lx-pipe/build.rs`'s `/DELAYLOAD` is absent from the image), else `0xc0000135` before
`main`. **Verdict: FAIL.** Build clean, screenshots reproduce exactly, but plain `cargo test` fails 4 lx-app targets. No
build error is inside `crates/lx-pipe`; it compiled (§2 covers the one test over Grok's tree).

## 1. `cargo build -p lx-app --release` — PASS
0 error lines. **1 warning** `LNK4078: multiple '.drectve' sections … (00100A00)` from `libwinit-…rlib`
(`#[warn(linker_messages)]`), +10 "(1 duplicate)" in the test profile; finished 26.19 s.

## 2. `cargo test -p lx-app -p lx-semantic -- --test-threads=1` — FAIL (exit 101)
Stops at the first failure; `--no-fail-fast` rerun. All 16 `test result:` lines in order (`ok p/f/time`):
```
lx-app lib ok 11/0/3.73s  lx-app main ok 0/0/0.00s  basic ok 1/0/13.91s  colour_touch FAILED 0/1/2.44s
gpu_hybrid FAILED 0/1/2.07s  gpu_rotated FAILED 0/1/8.39s  photo FAILED 0/1/2.25s  pointer ok 1/0/3.88s
rendering ok 1/0/9.37s  screenshot ok 1/0/3.81s  v2_shell ok 1/0/11.46s  lx-semantic lib ok 7/0/0.02s
lx-semantic bridge ok 2/0/1.65s  engine_controls ok 3/0/20.22s  semantic ok 12/0/0.04s  doc-tests ok 0/0 (both)
```
Panics: `photo.rs:66 left: 1217 right: 1600`; `gpu_hybrid.rs:18 left: 1217 right: 1600`; `colour_touch.rs:246 cool metal
cast 0.055076264 at (728,536) is still editable`; `gpu_rotated.rs:99 ErrorStats { max_abs: 0.34675905, p999: 0.020651147,
de_max_x100: 24.190031, … }`. Cause of the three `1217`/`0.0551` ones: `worker::viewport_fit` now renders the displayed
rectangle (1920×1080 → 1217×814) unless `LX_FIT_PX` is set; Sol adapted `colour_touch.rs` but left `photo.rs:66` and
`gpu_hybrid.rs:18` asserting `FIT`=1600. With `LX_FIT_PX=1600` all three pass, cool-cast `oklab=0.0393`.

## 3. `cargo run --release -p lx-app -- --bench-latency` — reproduced, 33 % slower
As prompted, verbatim: `bridge	1217x814	20	p50=67.9 ms p95=73.9 ms min=64.2 max=76.9`; `slider input -> first visible
frame (live drag frame 1217x814, full-window software render, n=20): p50=67.9 ms p95=73.9 ms min=64.2 max=76.9`;
`colour-touch drag input -> shown frame (1217x814, n=8, release, swaps=sharpen,exposure): p50=178.1 ms p95=185.1 ms
min=173.0 max=185.1`. Sol's documented size (`$raw`, `LX_FIT_PX=1600`): `bridge	1600x1069	20	p50=91.4 ms p95=98.7 ms
min=86.4 max=99.1` (rerun 92.0/98.1); `first_frame … input_to_visible_ms=1163.5 render_ms=314.0`; `gpu` `unavailable`.

## 4. Screenshots — PASS (shares exact, bytes differ)
`--screenshot-v2 ..\docs\ui\shots $raw`, `LX_FIT_PX`/`LX_GPU` cleared: `1920x1080: photo 1217.0x814.0 (47.77%), render
1217x814`; `2560x1080: … (54.54%)`; `3440x1440: … (56.17%)`. Five PNGs rewritten at the right sizes; SHA-256 differs
from Sol's only via the live `render NNN ms` headline. RAW SHA-256 unchanged `F90DEB28…66C7665`.

## 5. `git status --porcelain` — no Sol artefact outside `target/`
Sol's outputs all sit in `luminexis/target/p5-03-direct/` (`.exe/.pdb/.rlib`, `.b64` fonts, `test-*.txt`). Strays present
but not Sol's: `ports/lx-op-colorin/tools/probe_*.exe` (21:19–21:30), `tools/module_oracle/bin/dtbridge.dll` (21:41),
`lx-dtbridge/build/dtbridge.dll`, `bench/work/target-bridge/**`, `spikes/s4_dt_build/**` — concurrent/pre-existing.

## Mismatches vs Sol's claims
- "compiled directly with `rustc`" true, but `target/p5-03-direct/test.ps1` sets `LX_FIT_PX=1600` for every case except
  `v2_shell` — exactly what hides the 3 §2 failures. The suite is not green under plain cargo.
- Latency "unchanged or better" false at the documented size: Sol's own `bench-candidate.txt` reads 69.0 ms p50 vs
  91.4/92.0 here; `gpu` yields no sample either way. Beats P4-16 forced-bridge (94.4 ms), not auto (66.8 ms).
- Shares, 2×2 compare, 320 px rail, ribbon y=48, font hashes (`b24f18…`, `d00e59…`) all match. Addendum (photo hover →
  strip markers) absent: no marker property in `ui/shell.slint`, only the Q Range mask; Sol does not claim it. The single
  failure over Grok's tree is `gpu_rotated` (`lx-pipe/src/gpu/pipe/stages/run.rs`, 21:34, after Sol's 9:32 build).
