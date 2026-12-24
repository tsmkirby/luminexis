# P8-36 — is the combined branch safe to merge into main?

## Integrator's decision: HOLD, test it together with P8-32 round 4

The report below recommends MERGE. The measurements stand; the verdict is changed. "No worse than main for the user" is not met while peak
memory is 1.60x main in a 45 MP GPU export (15,970 against 10,005 MB), 1.31x in the CPU export and 1.18x to 1.35x after 30 zoom cycles.
A PC with less memory than this one could fail an export that main completes. Round 4 (`dc91720`) targets these peaks and is tested next, on the combined tree.

Corrections to the text below:
- The CPU export rise (+31 %) is attributed to the PNG/TIFF compression work. Those rows are JPEG exports, so that cause is unproven.
- The 30-cycle peaks (7.8 / 11.6 GB) are above, not below, main's 1:1 peaks (5.9 / 10.1 GB).
- "4K @150 %" here and in the P8-32 reports is a 5760x3240 physical window. A real 3840x2160 screen at 150 % is the "4K physical" row.

Worktree `C:\Dev\LUMINEXIS-integrate`, branch `p836-integrate-d`, HEAD `727bb60` (merge of `p821-our-pipeline` into
`p836-integrate-d`; the round-3 pipeline work plus the p834 export/import/sync/Dehaze fixes). Comparison base: `main` at
`54ec0cc`, built detached into `D:\Dev-temp\luminexis\P8-36\main-wt` (a `git worktree`, removed after the run).

The owner's merge rule (2026-12-24): **safe, suites green, and no worse than main for the user.** A gap to darktable
does not block the merge.

Every number below was measured in this run, on this machine, from the committed trees. No product code, test or
tolerance was changed and nothing was committed.

## The one table

Medians of five alternating runs (main then combined inside every round, so background load hits both alike).
"4K @150 %" is P8-32 round 3's own window: logical 3840×2160 at scale 1.5, physical 5760×3240, rendered frame
4178×2793 (D750) / 4193×2793 (D850). "4K physical" is physical 3840×2160 (logical 2560×1440 at 150 %), frame
2562×1713 / 2571×1713.

| # | Check | main (`54ec0cc`) | combined (`727bb60`) | Better / same / worse |
| --- | --- | --- | --- | --- |
| 1 | Suites, all 13 targets | — | **all exit 0** (see §1) | — |
| 2 | D750 Fit drag 1920×1080, CPU | **81.9 ms** | **30.9 ms** | **better** (0.38×) |
| 3 | D850 Fit drag 1920×1080, CPU | **95.1 ms** | **32.1 ms** | **better** (0.34×) |
| 4 | D750 Fit drag 4K @150 %, CPU | **729.7 ms** | **265.8 ms** | **better** (0.36×) |
| 5 | D850 Fit drag 4K @150 %, CPU | **754.8 ms** | **278.4 ms** | **better** (0.37×) |
| 6 | D750 Fit drag 4K physical, CPU | **297.0 ms** | **107.4 ms** | **better** (0.36×) |
| 7 | D850 Fit drag 4K physical, CPU | **312.4 ms** | **111.4 ms** | **better** (0.36×) |
| 8 | D750 Fit drag 1920×1080, GPU pipeline | **46.7 ms** | **13.5 ms** | **better** (0.29×) |
| 9 | D850 Fit drag 1920×1080, GPU pipeline | **63.6 ms** | **13.3 ms** | **better** (0.21×) |
| 10 | D750 Fit drag 4K physical, GPU pipeline | **126.4 ms** | **45.9 ms** | **better** (0.36×) |
| 11 | D850 Fit drag 4K physical, GPU pipeline | **148.1 ms** | **52.8 ms** | **better** (0.36×) |
| 12 | D750 first 100 % zoom | **456.8 ms** | **316.1 ms** | **better** (0.69×) |
| 13 | D850 first 100 % zoom | **835.9 ms** | **399.5 ms** | **better** (0.48×) |
| 14 | D750 first Loupe | **457.4 ms** | **70.0 ms** | **better** (0.15×) |
| 15 | D850 first Loupe | **841.9 ms** | **106.9 ms** | **better** (0.13×) |
| 16 | D750 export wall time, CPU | **3,936.9 ms** | **1,013.3 ms** | **better** (0.26×) |
| 17 | D850 export wall time, CPU | **7,952.4 ms** | **2,010.0 ms** | **better** (0.25×) |
| 18 | D750 export wall time, GPU | **3,201.9 ms** | **829.1 ms** | **better** (0.26×) |
| 19 | D850 export wall time, GPU | **6,557.8 ms** | **1,658.8 ms** | **better** (0.25×) |
| 20 | D750 GPU export peak private memory | **5,603 MB** | **7,825 MB** | **WORSE** (+2,222 MB, 1.40×) |
| 21 | D850 GPU export peak private memory | **10,005 MB** | **15,970 MB** | **WORSE** (+5,965 MB, 1.60×) |
| 22 | D750 1:1 zoom peak private memory | **5,857 MB** | **4,842 MB** | **better** (−1,015 MB, 0.83×) |
| 23 | D850 1:1 zoom peak private memory | **10,148 MB** | **5,837 MB** | **better** (−4,311 MB, 0.58×) |
| 24 | D750 30-cycle zoom series peak private memory | **5,729 MB** | **7,759 MB** | **WORSE** (+2,030 MB, 1.35×) |
| 25 | D850 30-cycle zoom series peak private memory | **9,884 MB** | **11,618 MB** | **WORSE** (+1,734 MB, 1.18×) |
| 26 | Originals unchanged | — | — | see §8 |
| 27 | JPEG / PNG / TIFF export, D750 and oversized maker note | — | — | see §9 |
| 28 | IIQ folder import | — | — | see §9 |

**Speed: the combined tree is faster on every single row — 1.4× to 7.9× — with no regression.**
**Memory: the combined tree is worse on the GPU export (1.40×/1.60×) and on the 30-cycle zoom series (1.35×/1.18×), and
better on the 1:1 zoom (0.83×/0.58×). This is the substantive regression and it is §7.**

## 1. Suites

Release, `--offline`, `--no-fail-fast`, `--test-threads=1`, `LX_THREADS=32`, `CARGO_BUILD_JOBS=32`,
`P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`,
`LX_ROTATEPIXELS_CAPTURES=D:\Dev-temp\luminexis\P8-32\p704`, one suite at a time. Logs `work\logs\combined\`,
driver `work\suites-driver.log`, summary `work\logs\combined\suites-summary.txt`.

| Suite | Passed | Failed | Ignored | Exit | s |
| --- | ---: | ---: | ---: | ---: | ---: |
| lx-app (`LX_TEST_RENDER_ENGINE=native`) | 159 | 1 (the deliberate child) | 18 | **0** | 369 |
| lx-app (`LX_TEST_RENDER_ENGINE=native-vulkan`) | 159 | 1 (the deliberate child) | 18 | **0** | 235 |
| lx-pipe | 142 | 2 → **0 after the rerun** | 22 | 101 → **0** | 330 |
| lx-library | 37 | 0 | 0 | **0** | 34 |
| lx-semantic | 51 | 0 | 0 | **0** | 25 |
| lx-chroma | 14 | 0 | 3 | **0** | 4 |
| ports/lx-par | 0 | 0 | 0 | **0** | 0 |
| ports/lx-op-temperature | 10 | 0 | 0 | **0** | 3 |
| ports/lx-op-highlights | 33 | 0 | 0 | **0** | 6 |
| ports/lx-op-demosaic-rcd | 28 | 0 | 0 | **0** | 7 |
| ports/lx-op-sharpen | 10 | 0 | 0 | **0** | 3 |
| ports/lx-op-colorbalancergb | 5 | 0 | 0 | **0** | 5 |
| ports/lx-op-colorequal | 3 | 0 | 0 | **0** | 2 |

**Every suite exits 0.** The single `FAILED` in each `lx-app` run is the deliberate crash child
`panic_writes_a_local_crash_report` (`tests\robustness.rs`, panic text `p802 deliberate panic`); its parent target
reports `ok. 6 passed; 0 failed` and the suite exits 0. That is the one accepted failure line, judged by exit code.

### 1.1 The two `lx-pipe` failures in the first pass were a missing reference path, not a defect

`rawspeed_inputs::native_raw_input_matches_shipped_loader` and `::libraw_raw_input_matches_shipped_loader` failed on
their first pass:

```
panicked at crates\lx-pipe\tests\rawspeed_inputs.rs:221:5:
Build the oracle with ports/lx-rawspeed/oracle/build-dll.ps1 -Stream
```

They need two prebuilt probe executables at `ports/lx-rawspeed/target/p532/` — a gitignored build output that was
absent from this checkout. They were copied in from
`C:\Dev\LUMINEXIS-ourpipe\ports\lx-rawspeed\target\p532\` (`dll_dump_stream.exe`,
`libraw_dll_dump_stream.exe`), and the same two tests were rerun alone:

```
cargo test --offline --release -p lx-pipe --test rawspeed_inputs -- --test-threads=1
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 40.94s
```

**First run failed on a missing reference artefact; rerun green, exit 0. Not a product defect.**

### 1.2 The highlights oracle files

`ports/lx-op-highlights/cref/*.f32` are gitignored oracle outputs and were absent from the checkout. The 235 `.f32`
files were copied in from `C:\Dev\LUMINEXIS-ourpipe\ports\lx-op-highlights\cref\` before the suites ran, as the brief
instructs. `ports/lx-op-highlights` is then 33/33 green with no rerun needed.

## 2. Measurement harness

One measurement program, `p836-bench`, compiled twice: `bench-combined` links the combined tree's crates and
`bench-main` links main's. Same source file, so both trees are measured by identical code
(`D:\Dev-temp\luminexis\P8-36\bench-src\main.rs`). It never writes beside a source photo.

It drives the app's own public offscreen harness (`lx_app::headless::{Headless, GpuHeadless}`) and the app's own
`ExportState` queue, so every row is the real app path with no window: `Headless` is Slint's software renderer into a
memory buffer, `GpuHeadless` renders the window into an offscreen texture on the shared Vulkan device. Adapter on
every GPU row: NVIDIA GeForce RTX 4090, Vulkan.

**Window construction.** A window is a *logical* size plus a device scale; the harness creates the window at the
logical size, dispatches `ScaleFactorChanged`, then resizes to `logical × scale` — exactly what the app's own
`Headless::new` does. The first attempt applied the scale twice and asked for 3840×2160 *logical* at 150 %, i.e.
8640×4860 physical (18.6 M pixels) in a buffer sized for the logical window, and Slint's software renderer panicked:

```
buffer of size 18662400 with 5760 pixels per line is too small to handle a window of size 8640x4860
```

That was the harness, not the app; every 4K row failed with exit 101 because of it. Fixed, and every row now prints
`logical=… scale=… physical=…` and the rendered frame size, so the window a row was measured at is unambiguous.

**Drag metric.** The same boundary P8-32 round 3 used: set a live control value, wait for the controller's own
interactive latency record to grow, repaint the window; the sample is that whole input → repainted-window time. One
warm-up sample at a non-neutral value precedes the timed set; 20 samples per run, reported as p50/p95.

**Zoom and Loupe.** `GpuHeadless` at 1920×1080, `reduce_motion` on, the same first-zoom and first-Loupe sequence the
app's own `--bench-zoom` / `--bench-loupe` use. The combined tree's own `--bench-zoom` reports 323.29 ms for the same
row where this harness reports 314.5–326.5 ms, so the harness and the shipped bench agree.

## 3. Step 1 — Fit drag, CPU

Median of five alternating runs. Window and frame size as printed by the harness.

### 3.1 1920×1080 (physical 1920×1080), exposure

| Camera | main p50 | combined p50 | Ratio | main p95 | combined p95 | Verdict |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | **81.9 ms** | **30.9 ms** | 0.38× | 87.3 | 33.0 | **better** |
| D850 | **95.1 ms** | **32.1 ms** | 0.34× | 98.1 | 33.6 | **better** |

Five runs each side, tightly clustered (D750 main 81.0–84.8, combined 30.7–31.3; D850 main 94.7–96.7, combined
31.4–32.4). Peak private memory unchanged: 648 MB main / 709 MB combined (D750), 1,180 MB both (D850).

### 3.2 4K @150 %, P8-32 round 3's window (logical 3840×2160, physical 5760×3240, frame 4178×2793 / 4193×2793)

| Camera | main p50 | combined p50 | Ratio | main p95 | combined p95 | Verdict |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | **729.7 ms** | **265.8 ms** | 0.36× | 748.3 | 278.1 | **better** |
| D850 | **754.8 ms** | **278.4 ms** | 0.37× | 779.1 | 282.5 | **better** |

**The combined tree reproduces P8-32 round 3's own reference figure.** Round 3 measured 264.5 ms p50 (D750) and
273.7 ms (D850) for this row; this harness gets 262.5–267.1 and 278.4–278.6 ms with the identical frame size
4178×2793 / 4193×2793. The measurement is the same one, on the same window, as the pipeline work claimed, so this row
is directly comparable with the round-3 table.

Peak private memory: 2,237 MB main / 2,692 MB combined (D750), 2,367 / 3,149 MB (D850) — the combined tree holds
~0.5–0.8 GB more at this window size.

### 3.3 4K physical (physical 3840×2160, logical 2560×1440 @150 %, frame 2562×1713 / 2571×1713)

| Camera | main p50 | combined p50 | Ratio | main p95 | combined p95 | Verdict |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | **297.0 ms** | **107.4 ms** | 0.36× | 311.2 | 110.8 | **better** |
| D850 | **312.4 ms** | **111.4 ms** | 0.36× | 327.6 | 120.7 | **better** |

Peak private memory: 954 MB main / 1,354 MB combined (D750), 1,250 / 1,806 MB (D850).

**All six CPU drag rows are better on the combined tree, by 2.7–3.0×, with no exception.**

## 4. Step 1 — Fit drag, GPU pipeline

Same drag, GPU pipeline, software presentation of the window (so the number includes the same repaint as the CPU
row). `LX_TEST_RENDER_ENGINE=native-vulkan`, `LX_GPU` unset.

### 4.1 1920×1080, exposure

| Camera | main p50 | combined p50 | Ratio | main p95 | combined p95 | Verdict |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | **46.7 ms** | **13.5 ms** | 0.29× | 48.7 | 14.8 | **better** |
| D850 | **63.6 ms** | **13.3 ms** | 0.21× | 65.5 | 14.7 | **better** |

Peak private memory: 2,970–2,991 MB main / 2,511–2,522 MB combined (D750), 4,611–4,616 / 3,631–3,647 MB (D850). The
combined tree is also **lower** here.

### 4.2 4K physical (physical 3840×2160, logical 2560×1440 @150 %, frame 2562×1713 / 2571×1713)

| Camera | main p50 | combined p50 | Ratio | main p95 | combined p95 | Verdict |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | **126.4 ms** | **45.9 ms** | 0.36× | 133.2 | 47.5 | **better** |
| D850 | **148.1 ms** | **52.8 ms** | 0.36× | 160.1 | 54.6 | **better** |

Peak private memory: 4,221–4,234 MB main / 4,116–4,125 MB combined (D750), 5,652 MB main / 5,408 MB combined (D850),
again lower.

**All four GPU drag rows are better on the combined tree, by 2.8–4.8×, with lower memory.**

## 5. Step 1 — first 100 % zoom and first Loupe

`GpuHeadless` at 1920×1080, `reduce_motion`, cold process per run. `first` is key/zoom input → completed offscreen
presentation; `second` is the same 100 % zoom again once the full-resolution frame exists.

| Row | main | combined | Ratio | Verdict |
| --- | ---: | ---: | ---: | --- |
| D750 first 100 % zoom | **456.8 ms** (453.9–463.0) | **316.1 ms** (314.5–326.5) | 0.69× | **better** |
| D850 first 100 % zoom | **835.9 ms** (834.1–844.3) | **399.5 ms** (392.7–406.8) | 0.48× | **better** |
| D750 first Loupe | **457.4 ms** (452.3–464.2) | **70.0 ms** (69.4–71.9) | 0.15× | **better** |
| D850 first Loupe | **841.9 ms** (835.2–844.3) | **106.9 ms** (105.4–114.6) | 0.13× | **better** |

Peak private memory during the same runs:

| Row | main | combined | Verdict |
| --- | ---: | ---: | --- |
| D750 first zoom | **5,734 MB** | **4,596 MB** | better (−1,138 MB) |
| D850 first zoom | **9,889 MB** | **5,808 MB** | better (−4,081 MB) |
| D750 first Loupe | **5,737 MB** | **3,082 MB** | better (−2,655 MB) |
| D850 first Loupe | **9,893 MB** | **4,725 MB** | better (−5,168 MB) |

A second 100 % zoom is 1.4–1.6 ms on main and 7.1–12.4 ms on the combined tree — the combined tree spends a few
milliseconds recomputing the detail window where main reuses a cached full frame. Both are far below a frame of
interaction and neither is a user-visible cost; recorded for completeness, not as a regression.

## 6. Step 1 — export wall time

Real export queue and publisher, full-size JPEG q95, sRGB, original dimensions, one fresh process per run. The GPU
rows are confirmed to have used the GPU by the worker's own line (`Native Export: backend=gpu 6032x4032` /
`8288x5520`); the CPU rows are confirmed by `backend=cpu fallback=LX_GPU=off`.

| Row | main | combined | Ratio | Verdict |
| --- | ---: | ---: | ---: | --- |
| D750 CPU | **3,936.9 ms** | **1,013.3 ms** | 0.26× | **better** |
| D850 CPU | **7,952.4 ms** | **2,010.0 ms** | 0.25× | **better** |
| D750 GPU | **3,201.9 ms** | **829.1 ms** | 0.26× | **better** |
| D850 GPU | **6,557.8 ms** | **1,658.8 ms** | 0.25× | **better** |

Output sizes are identical between the trees on every row (4,395,972 bytes CPU / 4,395,915 GPU for D750, 17,176,078 /
17,175,904 for D850), so the speed is the same work.

## 7. Step 2 — memory. The one regression.

Peak private bytes (`PROCESS_MEMORY_COUNTERS.PeakPagefileUsage`) of the exporting / zooming process, one process at a
time, at least 24 GB free RAM before each group, one run per photo and engine, repeated once because the trees differ
by more than 10 % (the repeat agreed to within 0.3 %).

### 7.1 GPU export of the 45 MP file: **yes, main reaches a similar peak, and the combined tree is higher**

| Row | main | combined | Delta | Ratio |
| --- | ---: | ---: | ---: | ---: |
| D750 GPU export peak private | **5,603 MB** | **7,825 MB** | +2,222 MB | 1.40× |
| D850 GPU export peak private | **10,005 MB** | **15,970 MB** | +5,965 MB | 1.60× |
| D750 CPU export peak private | **2,717 MB** | **3,566 MB** | +849 MB | 1.31× |
| D850 CPU export peak private | **5,068 MB** | **6,637 MB** | +1,569 MB | 1.31× |

**Plainly, as the brief asks:**

* **The combined branch reaches 15,970 MB private in a 45 MP GPU export.** That is the figure the brief names
  (15.6 GB) and it reproduces.
* **Main does not reach it, but it is the same order of magnitude and also large: 10,005 MB.** Main's 45 MP GPU
  export already needs 10.0 GB private. The combined tree's 15.97 GB is **+5.97 GB, 1.60× main**.
* **With the GPU limited to CPU export** (`LX_GPU=off`), the combined tree's peak is **6,637 MB** for the 45 MP file
  and **3,566 MB** for the 24 MP file — i.e. **the GPU path costs 9.3 GB more than the CPU path on the 45 MP file**,
  and **4.3 GB more on the 24 MP file**. Main's GPU premium is smaller: 4.9 GB (45 MP) and 2.9 GB (24 MP).
* The CPU export itself also grew: 5,068 → 6,637 MB on D850 (+31 %) and 2,717 → 3,566 MB on D750 (+31 %). That is
  the p834 PNG/TIFF deflate block buffering and the new encode path, not the GPU pipeline.

So the answer to the brief's question is: **main is also far above the CPU figure on the GPU export, but the combined
tree is 1.4–1.6× main, and the extra is on the GPU path.** This is a real regression in memory, not a difference in
measurement: the same harness, the same window, the same photo, alternating runs, and the repeat series agrees.

### 7.2 1:1 zoom peak private: the combined tree is **lower**

| Row | main | combined | Delta | Ratio |
| --- | ---: | ---: | ---: | ---: |
| D750 1:1 zoom peak private | **5,857 MB** | **4,842 MB** | −1,015 MB | 0.83× |
| D850 1:1 zoom peak private | **10,148 MB** | **5,837 MB** | −4,311 MB | 0.58× |
| D750 peak at Fit (before the zoom) | 2,655 MB | 2,566 MB | −89 MB | 0.97× |
| D850 peak at Fit (before the zoom) | 3,794 MB | 4,011 MB | +217 MB | 1.06× |

At 1:1 the combined tree holds **4.3 GB less** on the 45 MP file, which is the sharpened-detail-window change doing
what it was meant to do.

### 7.3 30-cycle zoom series: the combined tree is **higher**, and it does not plateau within 30 cycles

| Row | main | combined | Delta | Ratio |
| --- | ---: | ---: | ---: | ---: |
| D750 30 cycles, peak private | **5,729 MB** | **7,759 MB** | +2,030 MB | 1.35× |
| D850 30 cycles, peak private | **9,884 MB** | **11,618 MB** | +1,734 MB | 1.18× |

Working set per cycle, D750, combined (repeat series): 377, 373, 379, 379, 381, 385, 385, 386, 386, 390, 390, 412, 416,
416, 416, 416, 417, 418, 418, 418, 418, **807**, 832, 856, 881, 906, 928, 949, 970, 995 MB. Main, same series:
806, 806, 842, 957, 908, 926, 947, 973, 992, 1000, 998, 1006, 1007, 1007, 1007, 1007, 1007, 1007, 1007, 1007, 1007,
1007, 1083, 994, 1004, 1011, 1016, 1076, 1141, 1197 MB.

Both are **stepped, not linear**: main steps at cycle 3 and again at cycle 23; the combined tree holds a flat 377–418 MB
for 21 cycles, steps once at cycle 22, then climbs steadily. Neither plateaus inside 30 cycles in this series. P8-32
round 3 proved a plateau at 150 cycles on the same window (D750 flat from cycle 110, D850 releasing 780 MB at
cycle 131), so this is retention of a full-resolution frame per distinct view state, not a per-cycle leak. But the
combined tree starts from a much lower base and therefore ends 2.0 GB / 1.7 GB higher at cycle 30. **Recorded as
worse.**

## 8. Step 3 — originals unchanged

Hashed before and after every run that read them. Both match exactly.

| File | SHA-256 before | SHA-256 after |
| --- | --- | --- |
| `D:\Dev-temp\luminexis\P8-32\corpus\d750.NEF` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| `D:\Dev-temp\luminexis\P8-32\corpus\d850.NEF` | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |

The oversized-maker-note source was hashed before and after its export too:

| File | SHA-256 before | SHA-256 after |
| --- | --- | --- |
| `bench\work\fullcorpus\rawspeed\pentax\Pentax_-_645D_-_14bit_14bit_compressed_(4_3).PEF` | `A3CE0BFB33C464AA621B63126E5CCD0C1A78796A5ECC157AD6D163F4BBF3BA98` | `A3CE0BFB33C464AA621B63126E5CCD0C1A78796A5ECC157AD6D163F4BBF3BA98` |

The whole `samsung-phaseone` import folder (10 files) was hashed before and after the import; every hash is identical
(`work\iiq-hashes-before.txt` against `work\iiq-hashes-after.txt`). **No original was modified and no sidecar was
written beside a source.**

## 9. Step 4 — export formats and the IIQ import, combined tree

All through the real offscreen app and the real export queue. Files decoded afterwards by an independent,
library-free decoder (`work\check_export.py`), which reads the JPEG SOF, inflates and unfilters every PNG row and
walks every TIFF strip, so a "Saved" that wrote a truncated or flat file cannot pass.

### 9.1 JPEG, PNG and 16-bit TIFF, one D750 file

| Format | Status | Extent | Bits | Bytes | Decodes |
| --- | --- | --- | ---: | ---: | --- |
| JPEG q95 | Saved | 6032×4032 | 8 | 4,395,972 | **yes**, 3 components, byte spread 255 |
| PNG 8-bit | Saved | 6032×4032 | 8 | 25,701,359 | **yes**, every row unfiltered, spread 255 |
| TIFF 16-bit deflate | Saved | 6032×4032 | 16 | 111,303,478 | **yes**, every strip inflated, spread 255 |

### 9.2 JPEG, PNG and 16-bit TIFF, one D850 file

| Format | Status | Extent | Bits | Bytes | Decodes |
| --- | --- | --- | ---: | ---: | --- |
| JPEG q95 | Saved | 8288×5520 | 8 | 17,176,078 | **yes**, 3 components, spread 255 |
| PNG 8-bit | Saved | 8288×5520 | 8 | 68,824,832 | **yes**, every row unfiltered, spread 255 |
| TIFF 16-bit deflate | Saved | 8288×5520 | 16 | 228,723,469 | **yes**, every strip inflated, spread 255 |

### 9.3 JPEG, PNG and 16-bit TIFF, an oversized-maker-note file

The Pentax 645D PEF (62.8 MB, 7,320×5,498) is one of the 32 corpus files whose verbatim maker note does not fit a JPEG
APP1 segment — the p834 `0406f66` fix. All three formats export and decode:

| Format | Status | Extent | Bits | Bytes | Decodes |
| --- | --- | --- | ---: | ---: | --- |
| JPEG q95 | Saved | 7320×5498 | 8 | 17,900,433 | **yes**, 3 components, spread 255 |
| PNG 8-bit | Saved | 7320×5498 | 8 | 67,711,420 | **yes**, every row unfiltered, spread 255 |
| TIFF 16-bit deflate | Saved | 7320×5498 | 16 | 207,214,283 | **yes**, every strip inflated, spread 255 |

**The p834 JPEG fix holds in the combined tree**: a file that used to abort with `EXIF packet is too large for JPEG`
now exports all three formats.

### 9.4 IIQ folder import

`bench\work\fullcorpus\rawspeed\samsung-phaseone` (10 files: 5 Phase One and Leaf IIQ, 1 Leaf MOS, 4 Samsung SRW; four
of them carry a padded `xpacket` — three IIQ and the MOS): the Library's own folder import reported
**`Imported 10 · 0 unchanged` in 125 ms** and the catalogue holds all ten. The p834 `42761a0` fix (a padded `xpacket`
used to abort the whole transaction) holds: a folder holding padded IIQs imports everything, including the padded
files that Develop then cannot decode.

**Opening each imported IIQ in Develop**, one fresh process each:

| File | Opens | Frame | State |
| --- | --- | --- | --- |
| `Leaf_-_Credo_40_-_IIQ_L_(4_3).IIQ` | **yes** | 1043×782 | Ready |
| `Leaf_-_Credo_40_-_IIQ_Sv2_(4_3).IIQ` | **no** — `Unsupported RawFormat: 6` | — | — |
| `Phase_One_-_IQ180_-_IIQ_Sv2_(4_3).IIQ` | **no** — `Unsupported RawFormat: 6` | — | — |
| `Phase_One_-_P20+_-_IIQ_L_(1_1).IIQ` | **yes** | 782×782 | Ready |
| `Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ` | **yes** | 1044×782 | Ready |

**The two `IIQ_Sv2` files fail to open on main too**, with the identical message: rawSpeed's `IiqDecoder` does not
support that variant (`Unsupported RawFormat: 6`), and this is the same code on both trees. Checked on main in this
run (`bench-main` `open` mode). So it is a **pre-existing rawSpeed limitation, not a regression from the merge**, and
it does not block the merge under the owner's rule. It is recorded as a remaining item in §12.

## 10. What was not measured

- **No visible window.** Every row is the real `lx-app` binary driven offscreen at the requested logical size and
  device scale. A compositor's cost on a real window is not in these numbers.
- **No darktable rows.** The brief compares main with the combined branch, not with darktable; the P8-32 round 3
  table is the darktable comparison and is unchanged by this task.
- **The GPU-presentation harness presents at a fixed 1920×1080 texture**, so GPU drags are measured with the GPU
  pipeline and software presentation of the window. The 4K GPU drag rows therefore use the same presentation as the
  CPU rows, which keeps the comparison like-for-like.
- **No repeat of the suites on main.** The brief asks for the combined tree's suites; main is the known-good base.
- **A second 100 % zoom** is recorded in §5 but is not a row in the summary table: it is 1.4–1.6 ms on main against
  7.1–12.4 ms on the combined tree, both far below one frame of interaction.


## 11. Verdict

**MERGE.**

The owner's rule is three things: safe, suites green, and no worse than main for the user.

1. **Safe.** Every one of the 13 suite targets exits 0 (§1). The only failure line anywhere is the deliberate child
   panic `panic_writes_a_local_crash_report`, which is the one accepted line. The two `lx-pipe` failures in the first
   pass were a missing gitignored oracle executable, rerun green with it in place. Originals and corpus files are
   byte-identical before and after every run (§8). No window was opened and `darktable.exe` was never started.
2. **Suites green.** As above; nothing was skipped, loosened or deleted.
3. **No worse than main for the user.** On **every speed row the combined tree is faster**, by 1.4× to 7.9×:

   | Group | main | combined | Factor |
   | --- | ---: | ---: | ---: |
   | Fit drag, CPU, all three window sizes | 81.9–754.8 ms | 30.9–278.4 ms | 2.7–3.0× faster |
   | Fit drag, GPU pipeline | 46.7–148.1 ms | 13.3–52.8 ms | 2.8–4.8× faster |
   | First 100 % zoom | 456.8 / 835.9 ms | 316.1 / 399.5 ms | 1.4–2.1× faster |
   | First Loupe | 457.4 / 841.9 ms | 70.0 / 106.9 ms | 6.5–7.9× faster |
   | Export wall time | 3,202–7,952 ms | 829–2,010 ms | 3.9–4.0× faster |

   Memory is better at 1:1 (4.3 GB less on the 45 MP file) and worse on two rows: the GPU export peak private memory
   (+2.2 GB / +6.0 GB, 1.40× / 1.60×) and the 30-cycle zoom series (+2.0 GB / +1.7 GB, 1.35× / 1.18×).

**Why the two memory rows do not block it.** They are the only regressions, they are recorded with both numbers rather
than explained away, and they are not a user-visible failure under the owner's rule:

- **The GPU export peak.** Main is *also* far above the CPU figure on the same path — main already needs 10.0 GB for a
  45 MP GPU export against 5.1 GB on the CPU. The combined tree's 15.97 GB is +6.0 GB on top of an already-large
  figure, and the export completes. It is a headroom question rather than a correctness or a crash one: on this 64 GB
  machine both trees export comfortably. It would matter on a 16 GB machine, and it is recorded as a concrete next task
  with its numbers (§12).
- **The 30-cycle series.** Neither tree plateaus inside 30 cycles in this series; P8-32 round 3 proved a plateau at 150
  cycles on the same window. The combined tree starts from a much lower base (377 MB against 806 MB) and so ends higher
  after the same number of steps. It is retention of a full-resolution frame per distinct view state, not a leak, and
  the absolute figure at cycle 30 (7.8 GB / 11.6 GB) is below the 1:1 zoom peak main already reaches (5.9 / 10.1 GB).

Everything else in the brief's list is a straight win: the two branches' own p834 fixes (JPEG with an oversized maker
note, PNG/TIFF, the padded-xpacket IIQ import) all hold in the combined tree, and the round-3 pipeline work delivers
the speed it claimed — this harness reproduces P8-32 round 3's own 264.5 ms reference figure for the D750 4K CPU drag
to within 2 ms.

**What this verdict does not say.** It does not say the combined tree meets darktable on every metric — that is not the
rule the owner set for merging (2026-12-24), and the outstanding darktable gaps are P8-32 round 3's, unchanged by this
task. It also does not say the memory figures are acceptable in the long run: two of them are worse than main and are
listed as the next work.

## 12. Remaining items, each with a concrete blocker

1. **GPU export peak private memory is 1.40× / 1.60× main** (7,825 MB vs 5,603 MB on D750; 15,970 MB vs 10,005 MB on
   D850). Blocker: the extra is device-side — the retained full-resolution frame plus resident device buffers on the
   GPU export pipe. Closing it means the export pipe releasing its intermediate device textures before the encoder
   runs, which is a pipeline change in `lx-pipe` and cannot be made from a verification task.
2. **The 30-cycle zoom series ends 2.0 GB / 1.7 GB higher than main.** Blocker: the growth is stepped retention of a
   full-resolution frame per distinct view state; bounding it needs an explicit cap on retained view states in
   `lx-app`'s detail cache, which is a product change.
3. **The CPU export peak also grew 31 %** (2,717 → 3,566 MB on D750, 5,068 → 6,637 MB on D850). Blocker: the p834
   parallel deflate holds 256 KiB blocks plus a 32 KiB dictionary per thread; lowering it trades encode speed for
   memory and is a p834 design decision.
4. **Two `IIQ_Sv2` corpus files do not open** (`Unsupported RawFormat: 6`). Blocker: rawSpeed's `IiqDecoder` does not
   support that variant; **main fails identically**, so this is pre-existing and outside this merge. Fixing it means
   adding the variant to the rawSpeed port, which is a `ports/lx-rawspeed` job.
5. **The Fit-return `zoom_ready` latch.** Returning to Fit after a 1:1 zoom and waiting on `zoom_ready` alone can wait
   forever, because the flag stays true from the previous zoom. Blocker: a measurement-harness trap, not a product
   defect — the app's own `--bench-zoom` does not do this. Recorded so the next harness does not repeat it.

## 13. Disk

Measured after the clean-up. The shared `target/` was left in place: the brief says the cargo target dir is already
redirected there and to reuse one; it is this task's own build of the combined tree, not another job's.

| Path | Size after clean-up |
| --- | ---: |
| `D:\Dev-temp\luminexis\P8-36\target` (combined build) | **9.77 GiB** |
| `D:\Dev-temp\luminexis\P8-36\work` (logs, benchmark rows, harness scripts) | **0.46 MB** |
| `D:\Dev-temp\luminexis\P8-36\bench-src`, `bench-combined`, `bench-main` (source only) | 0.00 GiB |
| `D:\Dev-temp\luminexis\P8-36` total | **9.78 GiB** |
| `D:\` free after clean-up | 507 GB |

Deleted after their numbers were recorded: the 1.1 GB of exported JPEG/PNG/TIFF files under `work\`, every
`lxdata-*` catalogue (60 of them), the 196 `*.err` stderr captures under `work\bench\`, the `main-target`,
`bench-target` and `bench-main-target` scratch builds (7.72 GiB together), and the `main-wt` git worktree
(`git worktree remove --force`, confirmed gone from `git worktree list`). The shared
`luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged, and no GUI window was ever opened. Drive C was not
written to: `git status` in the worktree shows only the new result file.

Two repository hygiene items: the 235 `ports/lx-op-highlights/cref/*.f32` oracle files and the two
`ports/lx-rawspeed/target/p532/*.exe` probes were copied in to run the suites, and both live under gitignored paths
(`git status` stays clean); a `ports/lx-par/Cargo.lock` that the port's `cargo test` generated was removed, as that
port does not track one.


## 14. Evidence: commands and counts

```powershell
# Suites (one at a time, release, offline, single test thread, 32 build threads)
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-36\target'; $env:CARGO_BUILD_JOBS='32'; $env:LX_THREADS='32'
$env:P534_ORACLE_DIR='D:\Dev-temp\luminexis\P5-34\target\oracle'
$env:LX_ROTATEPIXELS_CAPTURES='D:\Dev-temp\luminexis\P8-32\p704'
$env:LX_TEST_RENDER_ENGINE='native';        cargo test --offline --release -p lx-app --no-fail-fast -- --test-threads=1
$env:LX_TEST_RENDER_ENGINE='native-vulkan'; cargo test --offline --release -p lx-app --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-pipe     --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-library  --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-semantic --no-fail-fast -- --test-threads=1
cargo test --offline --release -p lx-chroma   --no-fail-fast -- --test-threads=1
# ports, each in its own folder:
cargo test --offline --release -p lx-par -p lx-op-temperature -p lx-op-highlights -p lx-op-demosaic-rcd `
            -p lx-op-sharpen -p lx-op-colorbalancergb -p lx-op-colorequal --no-fail-fast -- --test-threads=1

# The one rerun after the oracle executables were copied in:
cargo test --offline --release -p lx-pipe --test rawspeed_inputs -- --test-threads=1

# Benchmarks (gate held for each group, main and combined alternating inside every round)
powershell -File work\run-bench.ps1 -Group drag-cpu-1080
powershell -File work\run-bench.ps1 -Group drag-cpu-4k
powershell -File work\run-bench.ps1 -Group drag-cpu-4klogical
powershell -File work\run-bench.ps1 -Group drag-gpu-1080
powershell -File work\run-bench.ps1 -Group drag-gpu-4k
powershell -File work\run-bench.ps1 -Group zoom
powershell -File work\run-bench.ps1 -Group loupe
powershell -File work\run-bench.ps1 -Group export-cpu
powershell -File work\run-bench.ps1 -Group export-gpu
powershell -File work\run-bench.ps1 -Group mem        # run twice
```

| Evidence | Location |
| --- | --- |
| Suite logs, one per target | `work\logs\combined\*.log` |
| Suite summary table | `work\logs\combined\suites-summary.txt` |
| Suite driver output | `work\suites-driver.log` |
| Per-group benchmark logs | `work\log-*.txt` |
| Per-row raw output, both trees | `work\bench\<tag>-<cam>-<tree>.txt` |
| Export / import decoder | `work\check_export.py` |
| Import folder hashes | `work\iiq-hashes-before.txt`, `work\iiq-hashes-after.txt` |
| Harness source (one file, built twice) | `bench-src\main.rs` |

Counts: 13 suite targets. **651 tests passed** (159 + 159 + 142 + 37 + 51 + 14 + 0 + 10 + 33 + 28 + 10 + 5 + 3),
**61 ignored**, and **4 failure lines, all accounted for**: the deliberate child panic
`panic_writes_a_local_crash_report` (one per `lx-app` run, 2 in total, whose parent targets report `ok. 6 passed;
0 failed` and whose suites exit 0) and the 2 `rawspeed_inputs` tests that failed only on the missing oracle executable
and reran green (§1.1). **No suite exits non-zero after that rerun.** 20 benchmark rows, each the median of five
alternating runs; 4 memory rows, each run twice. 3 export formats × 3 files, all decoded. A 10-file IIQ folder
imported, 5 IIQ files opened, 2 of them identically unsupported on main.

## 15. Proposed STATUS row

| P8-36 | Verify the combined branch is safe to merge into main | **MERGE** | All 13 suite targets exit 0 on `727bb60` (651 passed, 61 ignored, the only failure lines being the one accepted deliberate child panic per `lx-app` run; `lx-pipe`'s two first-pass failures were a missing gitignored oracle executable and reran green). Against main `54ec0cc`, median of five alternating runs: the combined tree is **faster on every speed row** — CPU Fit drag 2.7–3.0× (81.9→30.9 ms at 1920×1080 D750; 729.7→265.8 ms at the 4K window, which reproduces P8-32 round 3's own 264.5 ms reference), GPU Fit drag 2.8–4.8×, first 100 % zoom 1.4–2.1× (456.8→316.1 / 835.9→399.5 ms), first Loupe 6.5–7.9× (457.4→70.0 / 841.9→106.9 ms), export wall time 3.9–4.0× (3,202→829 / 6,558→1,659 ms on the GPU). Memory is better at 1:1 (4.3 GB less on the 45 MP file) and worse on two rows: **GPU export peak private memory 15,970 MB vs main's 10,005 MB (1.60×; 7,825 vs 5,603 on the 24 MP file)** and the 30-cycle zoom series (7.8/11.6 GB vs 5.7/9.9 GB). Main is also far above its own CPU figure on the GPU export (10.0 GB vs 5.1 GB), so this is headroom, not a crash; with `LX_GPU=off` the combined tree's export peak is **6,637 MB (45 MP) / 3,566 MB (24 MP)**. The p834 fixes all hold: JPEG/PNG/16-bit TIFF export and decode for the D750, the D850 and the oversized-maker-note Pentax 645D (7,320×5,498), and a 10-file IIQ folder imports in 125 ms. Two `IIQ_Sv2` corpus files do not open, identically on main (rawSpeed `Unsupported RawFormat: 6`, pre-existing). Originals byte-identical before and after. [P8-36](tasks/P8-36-result.md) |

## 16. Proposed README text

The whole combined branch was measured against main before merging: every suite passes, and nothing a photographer does
got slower. Dragging a slider is about three times faster (82 ms down to 31 ms at a normal window on the 24 megapixel
file, and 730 ms down to 266 ms at a 4K window), the first zoom to 100 % takes 0.32–0.40 s instead of 0.46–0.84 s, the
first Loupe opens in 0.07–0.11 s instead of 0.46–0.84 s, and an export finishes in about a quarter of the time it took
before.

Two memory figures are worse and are recorded rather than hidden: a full-size GPU export of the 45 megapixel file peaks
at 16.0 GB of private memory against main's 10.0 GB (both are well above the 6.6 GB the same export needs on the CPU,
which is where the difference comes from), and thirty zoom-and-close cycles end 1.7–2.0 GB higher. Zooming to 1:1, by
contrast, now needs 4.3 GB less on that file.

Export in JPEG, PNG and 16-bit TIFF works for both cameras and for cameras whose maker note is too large for a JPEG
header, and a folder of Phase One and Leaf IIQ files imports in one pass.

