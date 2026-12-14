# P4-01 efficiency baseline — darktable at its best vs LUMINEXIS today

Measured 2026-12-14, 17:50–18:25 local. Machine: i9-13900K (24C/32T), RTX 4090 24 GB + UHD 770, 64 GB RAM,
Windows 11 26200. darktable-cli 5.6.2 (official install), OpenCL on the 4090. LUMINEXIS at `main` + the uncommitted
P4-11 colorequal work tree. Nothing was optimised. Corpus: Nikon D750 NEF, Nikon Z6 II NEF, Leica M10 DNG, Canon R6
CR3, copied to `bench/work/corpus/`; every run used its own copy under an isolated `--configdir/--cachedir`,
`--library :memory:`, 32-bit float linear Rec.2020 TIFF, `write_sidecar_files=never`.
Statistics: 1 warmup + 5 timed runs, nearest-rank p50 and min. **Interference:** another agent's `colorequal-time`
timing run and `cargo`/`rustc` invocations (P4-11) were active 18:08:36–18:14:30, overlapping the `mod1600*` module
sweeps and the second bridge pass; recorded by `bench/loadmon.py` (total CPU p50 14 %, p90 30 %, max 86 %). Run-to-run
spread stayed inside the p50/min gap shown below, so no row was discarded.

## Table A — whole pipeline (ms, darktable's own pipeline time; wall in brackets)

darktable-cli has no persistent cache: every run decodes and re-runs the pipe from `rawprepare`.
`--hq true` with `--width/--height` runs every module at **full** resolution and downsamples at `finalscale`;
`--hq false` downsamples **before** the modules — the same work shape as the bridge's `RenderSize::Fit`.

| raw | size | darktable | pipe p50 | pipe min | wall p50 | CPU total | gap vs dt-best |
|---|---|---|---:|---:|---:|---:|---:|
| D750 | full | OpenCL on | 272 | 267 | 6406 | 0.20 s | 1.00 |
| D750 | full | OpenCL off | 325 | 320 | 6269 | 7.31 s | 1.19 |
| D750 | full | **LUMINEXIS bridge `render`** | **458** | **442** | — | — | **1.68** |
| D750 | 1600 | OpenCL on, early | 101 | 101 | 1888 | 0.09 s | 1.00 |
| D750 | 1600 | OpenCL on, finalscale | 176 | 174 | 1948 | 0.16 s | 1.74 |
| D750 | 1600 | OpenCL off, early | 137 | 130 | 1595 | 1.66 s | 1.36 |
| D750 | 1600 | **LUMINEXIS bridge `Fit(1600)`** | **170** | **164** | — | — | **1.69** |
| Z6 II | full | OpenCL on | 285 | 283 | 6741 | 0.22 s | 1.00 |
| Z6 II | full | OpenCL off | 351 | 350 | 6476 | 7.88 s | 1.23 |
| Z6 II | full | **bridge** | **483** | **466** | — | — | **1.70** |
| Z6 II | 1600 | OpenCL on, early | 107 | 106 | 1928 | 0.08 s | 1.00 |
| Z6 II | 1600 | OpenCL off, early | 156 | 154 | 1673 | 1.72 s | 1.46 |
| Z6 II | 1600 | **bridge** | **182** | **173** | — | — | **1.70** |
| M10 | full | OpenCL on | 274 | 271 | 6202 | 0.25 s | 1.00 |
| M10 | full | OpenCL off | 344 | 337 | 6156 | 7.56 s | 1.26 |
| M10 | full | **bridge** | **476** | **457** | — | — | **1.74** |
| M10 | 1600 | OpenCL on, early | 104 | 104 | 1895 | 0.09 s | 1.00 |
| M10 | 1600 | OpenCL off, early | 155 | 151 | 1652 | 1.86 s | 1.49 |
| M10 | 1600 | **bridge** | **185** | **180** | — | — | **1.78** |
| R6 | full | OpenCL on | 229 | 226 | 5087 | 0.20 s | 1.00 |
| R6 | full | OpenCL off | 268 | 266 | 4737 | 6.77 s | 1.17 |
| R6 | full | **bridge** | **389** | **375** | — | — | **1.70** |
| R6 | 1600 | OpenCL on, early | 90 | 90 | 1889 | 0.06 s | 1.00 |
| R6 | 1600 | OpenCL off, early | 118 | 116 | 1572 | 1.20 s | 1.31 |
| R6 | 1600 | **bridge** | **146** | **138** | — | — | **1.63** |

Wall time is dominated by the 32-bit TIFF write, not the pipe: for M10 full-res that is 5.56 s of the 6.20 s, and
darktable's process startup is 0.26 s with OpenCL on (1.43 s to the first module) against 0.15 s with it off.
GPU use confirmed per run from `-d opencl`: all 40 OpenCL runs report `PREFERENCE=YES is AVAILABLE and ENABLED`,
NVIDIA `28/28`…`92/92` events successful, Intel 770 `NOT utilized`; all 41 CPU runs report
`opencl disabled due to explicit user request`, `NOT AVAILABLE AND NOT ENABLED`, zero `on GPU` lines.
**Bridge overhead, not darktable's:** the bridge's full-res 458 ms is 1.4× darktable-cli's own CPU pipe (325 ms) for
the same work; `Engine::render` copies the 380 MB float buffer twice per call (`dtb_render` into `state.buf`, then
`to_vec()`), and the pipe is rebuilt per call. The cached preview path below is the honest interactive number.

| cached preview (1600) | p50 | min | gap vs dt-cli 1600 early OCL (n/m, see note) |
|---|---:|---:|---:|
| D750 `preview_render` after an exposure change | 39.5 | 37.0 | 0.39 |
| Z6 II `preview_render` after an exposure change | 40.1 | 37.6 | 0.40 |
| M10 `preview_render` after an exposure change | 42.4 | 38.3 | 0.42 |
| R6 `preview_render` after an exposure change | 40.8 | 37.8 | 0.40 |

Note: darktable-cli keeps no preview cache, so it cannot time "the same edit twice". Its nearest measured figure is the
whole 1600 early pipe (101 ms, D750). A real darktable develop pipe would only re-run the modules after the edited one;
that is **not measurable headless** and is the one gap figure here that is optimistic for us.

## Table B — per module, full resolution (M10 5976×3984, ms; darktable from `-d perf`, our kernel single-threaded)

| module | dt OpenCL on p50/min | dt OpenCL off p50/min | dt best | our Rust kernel p50/min | gap (ours ÷ dt best) |
|---|---:|---:|---:|---:|---:|
| exposure | 17 / 17 | 16 / 15 | 16 | 29.25 / 28.97 | 1.83 |
| sharpen | 50 / 48 | 58 / 56 | 50 | 232.21 / 229.45 | 4.64 |
| colorbalancergb | 18 / 18 | 355 / 351 | 18 | 6717.8 / 6673.9 | **373** |
| colorequal | 297 / 295 | 1607 / 1593 | 297 | no port yet (P4-11) | n/m |
| sigmoid | 16 / 16 | 70 / 69 | 16 | no port timed | n/m |
| colorin | 18 / 18 | 40 / 35 | 18 | no port | n/m |
| demosaic | 51 / 51 | 43 / 42 | **43 (CPU)** | no port | n/m |
| highlights | 9 / 9 | 35 / 32 | 9 | no port | n/m |
| channelmixerrgb | 35 / 34 | 72 / 70 | 35 | no port | n/m |

At 1600 with equal work (darktable `--hq false`, our kernel on 1600×1066): exposure 2/2 OCL, 1/1 CPU vs
**1.69/1.64** ours; sharpen 6/6 OCL, 5/4 CPU vs **15.82/15.67**; colorbalancergb 3/3 OCL, 26/25 CPU vs
**475.8/472.2**; colorequal 32/32 OCL, 186/174 CPU. darktable's demosaic is *faster on CPU than on OpenCL* — the
"darktable at its best" column is not always the GPU one.

**Why every module gap is a threading gap, not a kernel gap.** darktable's CPU figures carry its own CPU totals:

| module | dt CPU wall | dt CPU total | threads implied | our kernel (1 thread) | ours ÷ dt *per thread* |
|---|---:|---:|---:|---:|---:|
| exposure | 16 ms | 0.38 s | 24 | 29.3 ms | 0.08 (12.7× better) |
| sharpen | 58 ms | 1.56 s | 27 | 232 ms | 0.15 (6.6× better) |
| colorbalancergb | 355 ms | 9.58 s | 27 | 6718 ms | 0.70 (1.43× better) |

darktable's 5.6.2 CPU pipe is OpenMP across the whole machine (full-res pipeline: 325 ms wall, 7.31 s CPU = 22.5×);
our ports are single-threaded scalar. Our kernels are 1.4–12.7× *better per core* and lose only because they use one.
That is the cheapest gate win available. The colour-touch path is the exception in shape: `colorequal` costs 1.6 s of
CPU at full res and 186 ms at 1600 on dt's CPU pipe, which is why a colour-touch step still takes 206 ms (table C).

## Table C — UI, input → visible frame (lx-app release, offscreen, 1920×1080 software render, D750, n=20 or as noted)

3 runs of `--bench-latency` each; p50 of the run p50s, worst run's p50, best run's min.

| metric | `LX_SWAP=all` (<- exposure; sharpen, exposure live) | `LX_SWAP=off` | gap vs best dt reference |
|---|---|---|---|
| slider live drag → first frame | 61.9 / 59.6 (worst 73.0) | 59.7 / 57.0 | 0.61 vs dt-cli 1600 early OCL (101 ms) |
| slider release → committed frame | 62.0 / 59.6 | 59.7 / 57.0 | 0.61 (same reference) |
| variation strip, first tile | 39.6 / 38.6 | 39.9 / 39.4 | n/m — darktable has no such view |
| variation strip, all five tiles | 171.2 / 169.5 | 171.3 / 170.1 | n/m |
| compare characters, first tile | 42.3 / 41.0 | 41.7 / 40.1 | n/m |
| compare characters, all four | 143.8 / 141.3 | 142.6 / 140.8 | n/m |
| colour touch, one drag step | 206.6 / 197.0 | 209.7 / 202.4 | 1.14 vs colorequal alone on dt CPU (186 ms) |
| cold start → first frame | 630 ms app-reported (polled 648–672 ms) | 620 ms | 0.43 vs dt-cli 1.43 s to its first module |
| peak working set | 1465.9 MB | 1465.5 MB | 0.97 vs dt-cli full-res OCL (1517 MB); 3.56 vs dt 1600 OCL (412 MB) |

Of the 61.9 ms slider frame, the engine's own `render_ms` is 55 ms and the full-window software render adds ~5 ms.
The live-swap path is **slower** than stock, exactly as designed for parity-first: the `lx-pipe` live test measures
stock 167.2 ms vs swapped 183.0 ms per 1600 export (D750, p50 of 5) and 186.3 vs 207.1 ms (M10) — the Rust ops add
~10 % while removing nothing yet. Cold start splits as engine init 322 ms + load and first render 304 ms, of which the
first render is ~207 ms and the rest is decode. darktable-cli's peak working set: 1517 MB (full, OCL on), 1707 MB
(full, OCL off), 412 / 937 MB (1600 hq on/off), 412 / 716 MB (1600 early on/off).

## Exact commands

```
python bench/make_xmp.py                     # XMPs for sharpen / colorequal / colorbalancergb
python bench/dt_bench.py whole               # table A: 4 raws x {full,1600 hq} x {ocl,cpu}
python bench/dt_bench.py whole1600early      # table A: 1600 with --hq false (equal work to Fit)
python bench/dt_bench.py modules             # table B: default + 3 XMP pipes at full res, ocl on/off
python bench/dt_bench.py modules1600early    # table B: the same at 1600, --hq false
python bench/dt_mem.py full|1600|1600e on|off  # darktable peak working set
cargo run -p lx-dtbridge --release --example bench_preview -- <raw>   # as shipped; cross-check of the preview path
bench/work/target-bridge/release/bridge-bench.exe render|preview|init <raw>   # table A/C, uses Engine directly
powershell -File bench/lx_bench.ps1 -Mode bench -Swap all|off -Runs 3       # table C, --bench-latency + peak WS
powershell -File bench/lx_bench.ps1 -Mode cold  -Swap all|off -Runs 5       # table C, cold start + peak WS
cargo run --release --example bench -- 5976 3984   # in ports/lx-op-{exposure,sharpen,colorbalancergb}
cargo test -p lx-pipe --release --test live -- --nocapture --test-threads=1  # stock vs swapped export timing
python bench/loadmon.py bench/work/logs/load-all.jsonl 2400 5   # interference record
```

The darktable invocation is `dt_bench.run_once`: `darktable-cli <copy> <out>.tif [--width N --height N] --icc-type
LIN_REC2020 --icc-intent RELATIVE_COLORIMETRIC --hq true|false --apply-custom-presets false --core --configdir
bench/work/cfg --cachedir bench/work/cache --library :memory: --conf write_sidecar_files=never --conf
plugins/imageio/format/tiff/bpp=32 --conf .../compress=0 --conf opencl=TRUE|FALSE [-d perf -d opencl]
[--disable-opencl]`, with the XMP copied beside the copy as `<name>.xmp`.

## Original hashes (SHA-256, before → after: identical; no sidecar appeared)

`F90DEB28…C7665` D750 NEF · `1B67D158…21030` Z6 II NEF · `26BE5E06…25F95E` Leica M10 DNG · `4775DF76…07E8` Canon R6
CR3 (full digests in `bench/work/logs/originals-{before,after}.txt`).

## Not measured, and why

- **darktable's interactive UI** (its own input→frame, its cached-preview edit cost, its memory with a develop open):
  no headless path; `--bench-latency` has no darktable twin. Our UI rows are therefore compared against the best
  *measurable* darktable figure and marked n/m where there is none.
- **Our `Engine::render` wall including decode/write** was not attempted: the bridge never writes a file, so only pipe
  time is comparable. Wall for darktable above includes a 32-bit float TIFF encode that LUMINEXIS does not do yet.
- **GPU paths in LUMINEXIS:** none exist yet, so every "our kernel" number is CPU single-threaded.
- **`lx-op-sigmoid` and `lx-chroma` kernels:** excluded by the task rules (other agents); `sigmoid`/`colorin`/
  `demosaic`/`highlights`/`channelmixerrgb` rows are darktable-only.
- **`bench_preview.rs` was not extended:** the rules forbid edits outside `ports/*/examples/bench.rs`, so
  `bench/bridge_bench/` drives the same `Engine` API instead. `bench_preview` was run unmodified as a cross-check and
  agrees (36.4 ms p50 at 1600, 19.0 ms at 800).
- **colorequal rows** describe stock darktable only; the P4-11 port was still being timed by another agent.
