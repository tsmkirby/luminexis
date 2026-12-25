# P8-47 result — regenerate `ports/fixtures`

Status: complete except where noted in §5. Written as each set finished, as the task requires.

Working folder `D:\Dev-temp\luminexis\P8-47` (logs, its own `target`, the scratch output folder).
Own `CARGO_TARGET_DIR` for every cargo run; `LX_THREADS=32`; the heavy gate was taken before the first build
(`bench_gate.py heavy P8-47` → `go`) and released at the end.

## 1. The target list

`ports/fixtures` was emptied. Every consumer was enumerated rather than guessed:

| consumer | what it reads |
|---|---|
| `ports/*/tests/*.rs` (44 files, 25 crates) | `../fixtures/<module>` for colorbalancergb, rgbcurve, exposure, sharpen, sigmoid, colorequal, colorin, colorout, crop, flip, gamma, finalscale, toneequal, channelmixerrgb, rawprepare, temperature, highlights, demosaic, basecurve, filmicrgb, agx, shadhi |
| `luminexis/crates/lx-pipe/tests/*.rs` | `../../../ports/fixtures/{filmicrgb,flip,crop,gamma,finalscale,demosaic,colorin,colorout}` |
| `ports/lx-op-colorbalancergb/tests/oracle.rs` | `../fixtures/colorbalancergb/p462` |
| `ports/lx-op-rgbcurve/tests/oracle.rs` | `../fixtures/rgbcurve/p463` |
| `ports/lx-op-shadhi/tests/oracle.rs` | `../fixtures/sharpen/leica_m10__s1_defaults_fit512.in.f32` |
| `lx-pipe/tests/{grade_graph,grade_twin,soft_proof_preview}.rs`, `examples/lab_timing` | `filmicrgb/leica_m10__enable_highlight_reconstruction-1_full.in.f32`, `colorout/p434-proof-narrow.icc` |
| `ports/*/cref/*.py`, `ports/*/examples/*.rs` | same module folders (replay/bench tools) |
| `bench/p469_icc/{audit,parity}.rs` | `bench/p469_icc/lcms2-fixtures` (outside `ports/fixtures`, never lost) |

Plus `ports/fixtures/work_profile_rec2020.json`, whose bit patterns four port crates quote, and the two
handwritten `README.md` files P4-52 cites by line (`colorbalancergb/README.md:3-13`,
`rgbcurve/README.md:3-17`).

## 2. Generators, and the two edits they needed

Every generator still existed and was rebuilt from source into `D:\Dev-temp\luminexis\P8-47\target\module_oracle`
(`cargo build --release --offline`), not reused from `tools/module_oracle/target`. Two input paths pointed at
things today's accident removed; both were repointed at the **same bytes** with the SHA-256 asserted, which is
the precedent P4-15 set for `plan.rs`:

1. `src/main.rs` and `src/bin/p108.rs` had `LEICA` at
   `%TEMP%\claude\ff88…\scratchpad\raw_dl\leica_m10.dng`, which no longer exists. Repointed to
   `spikes\s3_oracle\fixtures\leica_m10.dng` — the same file P4-15 already verified as `26be5e06…325f95e`,
   and every run prints that hash before and after.
2. `src/bin/rawplan.rs` read `C:\Dev\LUMINEXIS_data\corpus\nikon\manifest.json` for the `camera` field that
   maps a plan case's camera label to a corpus image. Today's corpus recovery rebuilt that one manifest
   without `camera`/`mode`/`mb` (its SHA-256 `9fb4de45…` no longer matches the recovery record's
   `0eebbd90…`; all 22 other manifests still match). Rather than edit corpus data, `rawplan` now honours
   `P415_MANIFEST` and otherwise falls back to the corpus path unchanged, so the recorded command still runs
   as written. The list handed in (`P8-47/manifest-nikon.json`) is the corpus list with `camera`, `mode` and
   `mb` restored from the file names and sizes.

No test, tolerance, expected hash or product code was touched.

## 3. Sets, as rebuilt

All 24 module folders plus `work_profile_rec2020.json` are back. **7562 files, 6,495,878,490 bytes (6.50 GB)**
in `ports/fixtures`.

| set | generator / command | files | bytes | report says | verdict |
|---|---|---:|---:|---|---|
| colorbalancergb + rgbcurve (P1-03) | `module_oracle` | 144 case files + 2 READMEs | 268,303,562 (255.9 MiB) | 147 files, 256 MB | **pass** on the 144 captured files and the byte total; READMEs reconstructed (§5) || work profile + exposure/sharpen/sigmoid/colorequal (P1-08) | `p108 profile`; `p108 exposure sharpen sigmoid colorequal`; `p108 sharpen_scale` | 126 / 108 / 109 / 72 | 234,708,577 / 750,212,576 / 190,776,232 / 90,233,975 | 21×2, 18×2, 18×2 + sweep, 9×2 with LUTs; ~1.4 GB | **pass, exact** |
| agx + filmicrgb + basecurve (P4-04) | `plan image` → `synthetic` → `isolated` → `full filmicrgb basecurve` → `selftest` → `det` → `verify` → `validate` | 345 / 591 / 296 = **1232** | **4,313,815,176** | 1232 files, 4.31 GB | **pass, exact** |
| rawprepare/temperature/highlights/demosaic/colorin (P4-15) | `rawplan image` → `synthetic` → `reload` → `det` → `verify` → `validate` | 109 / 124 / 250 / 199 / 82 = **764** | 50,944,409 / 72,051,235 / 116,678,586 / 124,130,068 / 64,502,121 = **408.46 MiB** | 764 files, 408.5 MB | **pass, exact** — per module 48.58 / 68.71 / 111.27 / 118.38 / 61.51 MiB against 48.6 / 68.7 / 111.3 / 118.4 / 61.5 |
| toneequal + channelmixerrgb (P4-22) | `p422 clean` → `capture` → `opencl` → `det` → `verify` → `validate` | 90 / 149 = **239** | 23,338,542 / 438,758 | 239 files, 22.68 MB | **pass, exact** |
| flip/crop/gamma/finalscale/colorout (P4-34, colorout re-captured by P4-45) | `p434 clean` → `capture` → `opencl flip` → `opencl finalscale` → `det` → `verify` → `validate` | 622 / 30 / 157 / 1943 / 863 = **3615** | 2,102,130 / 1,449,478 / 872,056 / 103,393,402 / **58,192,043** | 3615 files, 158.29 MB; P4-45: colorout 863 files, 58,192,043 B | **pass, exact** |
| shadhi + bilat + atrous (P4-48) | `p448 clean` → `capture` → `opencl` → `det` → `verify` → `validate` | 540 / 238 / 112 = **890** | 3,429,433 / 3,197,436 / 1,390,081 | 6/6, 7/8, 6/6 cases | **pass**; the same one case is not captured as before (§5) |
| colorbalancergb/p462 (P4-62) | `p462` | 21 cases, 107 files | | 21/21 | **pass** |
| rgbcurve/p463 (P4-63) | `p463 --threads 1` | 30 cases, 153 files | | 30/30 | **pass** |
| `bench/p469_icc/lcms2-fixtures` | `bench/p469_icc/capture_lcms2.py` | 166 files (155 cases) | | 155 cases | **pass** (outside `ports/fixtures`; regenerated, not lost) |

### P1-03 — the 144 captured files, and the 2 that were never generated

48 cases (9 colorbalancergb × 2 images, 15 rgbcurve × 2 images) → 144 files, **268,303,562 bytes = 255.9 MiB**,
which is the report's "147 files, 256 MB" once the three extra files are accounted for: the 144 captures, plus
`work_profile_rec2020.json` (added later, by P1-08), plus the two handwritten `README.md` files that P1-03's own
text mentions. The captures reproduce: every case's tap, size (512×341), working profile enum (4 = linear
Rec.2020) and repeat residual (exactly 0) match the report, and both ports' tests pass against them. The two
READMEs are reconstructions — see §5.

### P1-08 — proven byte-for-byte against the report's own table

`p108` rewrote `work/p108_stats_exposure_sharpen_sigmoid_colorequal.md`; all **132/132** rows of the P1-08
sensitivity table are character-identical to the rows this run printed (0 rows missing, 0 extra). That is a
bit-level match of every case's max/mean/repeat/alpha residual, not just a file count. The `sharpen_scale`
addendum then added `roi_scale`/`iscale`/`process_*` to all 36 sharpen JSONs and **asserted the `.out` bytes
were unchanged**; all 8 rows of the report's §5 table match to the last digit (`leica 128` 0.02141901 … `nikon
2048` 0.33773088), and every case reports `process()` called exactly once.

### P4-04 — exact file count, byte total, and its own proofs

- **1232 files, 4,313,815,176 bytes** — both identical to the report's "1232 files, 4.31 GB"; per module
  345 / 591 / 296 identical.
- `plan verify`: **377/377 IDENTICAL**, 0 differ. `plan det`: **30/30** bit-identical and equal to disk.
- `plan validate`: agx 115, filmicrgb 195, basecurve 72 — **0 problems**.
- `counts` and `notcaptured` lines are identical to the recorded ones (84/117 v7, 139/163 v6, 58/113 v6).
- `plan selftest` exit 0.

### P4-15 — exact counts and its own verify

- 109 / 124 / 250 / 199 / 82 = **764** files, matching the report.
- `rawplan verify`: **216/216 IDENTICAL**, 0 differ — the same 216 the report names.
- `rawplan det`: **25/25** identical, 0 differ. `rawplan validate`: 31/46/78/61/20, **0 problems**.
- The Z8 high-efficiency decode gap reproduces as recorded, so the five `probe: decode_status` fixtures have
  the recorded shape.

### P4-22 — exact counts, bytes and reports

toneequal 90 files / 23,338,542 B, channelmixerrgb 149 / 438,758. `p422 det` rows are identical to the
recorded report, `validate` is identical, `verify` reports **0 FAILED**, and OpenCL availability matches the
recorded CPU-only environment (0/16 and 1/30 captured).

### P4-34 — exact file count, and colorout byte-identical to P4-45

**3615 files**, and `colorout` is **863 files / 58,192,043 bytes** — the exact figure P4-45 recorded after its
re-capture. `p434 validate` output is identical to the recorded report line for line; `det` and `verify` both
report **0 FAILED**.

### P4-48 — same cases, same non-capture, same determinism

`capture` reproduces the recorded report verbatim, including the retry notes and
`notcaptured bilat/tile-and-scale: no fixture written after 3 attempts (exit 101)`. `det` and `verify` both
report **0 FAILED**, and every `byte-identical (N files …)` row matches the recorded `det` report exactly.

## 4a. The `lx-pipe` suite (task step 4)

`cargo test --release --offline -p lx-pipe --no-fail-fast -- --test-threads=1`, from `luminexis/`, with
`P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`,
`LX_ROTATEPIXELS_CAPTURES=D:\Dev-temp\luminexis\P8-32\p704`, `LX_THREADS=32` and its own
`CARGO_TARGET_DIR`.

**All 33 test targets ran: 148 passed, 0 failed, 22 ignored** (the ignored ones are the existing
benchmark/timing harnesses and `rcd_real_full_resolution_gate`, which needs a read-only corpus conversion).

Two things to name plainly, because neither is a fixture problem:

- `gpu_resized_export::resized_gpu_exports_match_the_cpu` failed the first time with
  `X-Trans GPU batch exceeded 100 ms`. That is a 100 ms GPU watchdog inside `lx-pipe`'s own X-Trans batch
  (`src/gpu/pipe/xtrans.rs:941`), tripped because this run overlapped my checksum and backup jobs. Re-run
  alone on an idle machine it passes (`resized export … x1.2: 782 ms, max_abs=1.550e-6`, `1 passed`), and
  every numeric assertion inside it held on both runs.
- `wb_presets` crashed with `STATUS_ACCESS_VIOLATION` (0xC0000005) on its last test,
  `the_gpu_route_carries_a_camera_preset`, after its six CPU tests had passed. Re-run alone: **7/7 passed**.
  This is the random driver crash the task warned about; nothing was changed.

## 4. Port tests — the real proof

`cargo test --release --offline` in each crate, `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-47\target\ports`,
`LX_THREADS=32`, `P534_ORACLE_DIR` set for the three P5-34 consumers. Exit codes:

| crate | exit | note |
|---|---:|---|
| lx-op-colorbalancergb | 0 | 4 test binaries ok |
| lx-op-rgbcurve | 0 | first attempt failed only because `p463` was still capturing; rerun after it finished |
| lx-op-exposure | 0 | |
| lx-op-sharpen | 0 | first attempt failed on the missing `roi_scale`; the `p108 sharpen_scale` step is part of P1-08 §5 and was then run |
| lx-op-sigmoid | 0 | |
| lx-op-colorequal | 0 | |
| lx-op-colorin | 0 | |
| lx-op-colorout | 0 | |
| lx-op-crop | 0 | |
| lx-op-flip | 0 | |
| lx-op-gamma | 0 | |
| lx-op-finalscale | 0 | |
| lx-op-toneequal | 0 | |
| lx-op-channelmixerrgb | 0 | |
| lx-op-rawprepare | 0 | |
| lx-op-temperature | 0 | |
| lx-op-highlights | 0 | |
| lx-op-demosaic-rcd | 0 | |
| lx-op-demosaic-xtrans | 0 | |
| lx-op-basecurve | 0 | |
| lx-op-filmicrgb | 0 | gate 1 + gate 2 + thread invariance |
| lx-op-agx | 0 | |
| lx-op-shadhi | 0 | |
| lx-op-bilat | 0 | |
| lx-op-atrous | 0 | needs `P534_ORACLE_DIR`; 1 passed |
| lx-op-hazeremoval | 0 | `P534_ORACLE_DIR` |
| lx-op-denoiseprofile | 0 | |
| lx-op-rotatepixels | 0 | `LX_ROTATEPIXELS_CAPTURES` |
| lx-lensfun (via lx-op-lens) | 0 | 2 pre-existing ignored tests |

No test was skipped for a missing fixture. The only "skip"/"missing" matches in any log are the names of two
ordinary tests (`a_missing_profile_falls_back_to_the_built_in_srgb`,
`the_v2_repair_is_skipped_when_the_geometry_is_unsafe`). Every gate that counts its cases reported a non-zero
count.

## 5. Files that could not be rebuilt, or cannot be proven equal

1. **`ports/fixtures/colorbalancergb/README.md` and `ports/fixtures/rgbcurve/README.md`.** These were
   handwritten in P1-03 ("READMEs in each module folder list the enums"), not written by any generator, and
   `ports/fixtures` is git-ignored, so no byte copy survives anywhere on this machine or in any of the 59
   sibling worktrees (all of them `ports/fixtures` are junctions to this one). I rewrote both from the
   dossiers (`docs/ports/colorbalancergb.md`, `docs/ports/rgbcurve.md`), the fixture JSONs and
   `spikes/s4_dt_build/src/src/common/curve_tools.h`, and checked every enum value I state against the
   fixtures themselves (`curve_type` 0/1/2, `curve_autoscale` 0/1, `preserve_colors` 0–6) and the source
   (`CUBIC_SPLINE 0, CATMULL_ROM 1, MONOTONE_HERMITE 2`). **They are reconstructions: their wording is not
   provably the original text.** P4-52 cites them by line range, and the rebuilt files are longer than 17
   lines, so that citation's line numbers no longer land where they did.
2. **`bilat/tile-and-scale`** is not captured, exactly as the recorded P4-48 run did not capture it (`no
   fixture written after 3 attempts (exit 101)`). Its `validate` still counts 8/8 plan cases represented
   because the plan's other probes for that case write JSON; the pixel fixture is absent, as before.
3. **OpenCL halves.** This machine has no OpenCL device, so the OpenCL cases are recorded as unavailable by
   the generators themselves — the same result the recorded reports show (`p422 opencl`: 0/16 and 1/30). They
   are not CPU captures in disguise: each says so in its own `capture.txt`/`device.txt`.
4. **The corpus manifest.** `C:\Dev\LUMINEXIS_data\corpus\nikon\manifest.json` is still missing its
   `camera`/`mode`/`mb` fields (a corpus-recovery regression, outside this task's remit to write). The
   generator override in §2 covers it; nothing in `ports/fixtures` depends on the corpus file at test time.

## 6. `SHA256SUMS`, the docs copy and the backup

See §7 for the numbers.

## 7. Provenance artefacts

- `ports/fixtures/SHA256SUMS` — 7562 lines, one per file, `sha256sum` format, relative paths,
  `LC_ALL=C` order. It verifies clean from inside `ports/fixtures` (`sha256sum -c --quiet`, exit 0).
  Its own SHA-256 is `a77f3249a9e248c62aff61032dc0824d39ca55c04acc8845b4e689c2bfd0da3c`.
- `docs/tasks/P8-47-fixtures.sha256` — a byte-identical copy of that list (`cmp` clean).
- `D:\LUMINEXIS-backup\ports-fixtures` — the finished folder, copied with `robocopy /E`. 7563 files (the
  7562 payload files plus `SHA256SUMS`), 6,495,878,490 bytes: the same byte total as the source. The copy's
  own `sha256sum -c` of the same `SHA256SUMS` exits 0, and an independent `sha256sum` pass over the copy
  produces a list identical to the source's for all 7562 payload files (the only line it adds is
  `SHA256SUMS` hashing itself, which the source list cannot contain), so every backed-up file is
  bit-identical to the one it came from.
- Logs for every stage are in `D:\Dev-temp\luminexis\P8-47\logs`, test output in
  `D:\Dev-temp\luminexis\P8-47\tests`.
