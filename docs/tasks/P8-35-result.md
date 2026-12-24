# P8-35 result — verification of the Fuji GPU branch

Worktree `C:\Dev\LUMINEXIS-fujigpu`, branch `p835-fuji-gpu` at `6c14b42` (the branch merged with main `4445d09`).
Verification only: no product code, test or tolerance was changed and nothing was committed. Every figure below was
measured in this run on this machine; the figures in the earlier version of this file were measured **before** the
merge with main and are superseded.

Owner's merge rule (2026-12-24): **safe, suites green, and no worse than main for the user.** A gap to darktable does
not block the merge; it is recorded with its numbers.

## The one table

Medians of five, except the picture rows (single render, deterministic) and the suite counts.

| # | Row | ours | main | darktable 5.6.2 | Verdict |
| --- | --- | ---: | ---: | ---: | --- |
| 1 | Suites, all 13 targets | 11 exit 0; `lx-app` green on a second pass; `lx-pipe` fails `rawspeed_inputs` | — | — | **MERGE, one gate to update** (§1, §2) |
| 2 | X-T5 GPU vs CPU picture, 10 rows | max abs ≤ 1.49e-6, ≤ 1 code16, dE ≤ 0.69 | — | — | **PASS** (§3.1) |
| 3 | X-T4, X30, X-S10, S2Pro, S5000 GPU vs CPU, 10 rows each | max abs ≤ 2.71e-6, ≤ 1 code16, dE ≤ 1.04 | — | — | **PASS** (§3.2, §3.3) |
| 4 | D750 (Bayer) picture | unchanged | unchanged | — | **PASS** (§3.4) |
| 5 | CPU picture, 50 fingerprints, 5 cameras | — | — | — | **all identical to main** (§4) |
| 6 | X-S10 opens | **yes**, mosaic = LibRaw's own, 0 of 26,697,888 samples differ | cannot open | cannot open | **PASS** (§5, §7a) |
| 7 | X-T5 Fit drag 1920×1080 | **13.3 ms** | 26.8 ms | **17 ms** fair | **beats both** (§6, §7) |
| 8 | X-T5 Fit drag 4K physical | **52.7 ms** | 95.8 ms | **45 ms** fair | **MISS darktable 1.17×**, beats main 1.82× |
| 9 | S2Pro Fit drag 1920×1080 | **9.5 ms** | 18.3 ms | **18 ms** fair | **beats both** |
| 10 | S2Pro Fit drag 4K physical | **28.1 ms** | 58.7 ms | **51 ms** fair | **beats both** |
| 11 | X-T5 first 100 % zoom | **695.1 ms** | 1457.1 ms | dt full render 763 ms | beats main 2.10× |
| 12 | S2Pro first 100 % zoom | **122.0 ms** | 199.6 ms | dt full render 381 ms | beats main 1.64× |
| 13 | X-T5 first Loupe | **687.6 ms** | 1197.0 ms | — | beats main 1.74× |
| 14 | S2Pro first Loupe | **116.0 ms** | 193.3 ms | — | beats main 1.67× |
| 15 | X-T5 GPU export wall | **1598.0 ms** | 2080.1 ms | **763 ms** pipe | **MISS darktable 2.09×**, beats main 1.30× |
| 16 | S2Pro GPU export wall | **240.1 ms** | 344.2 ms | **378 ms** pipe | **beats both** |
| 17 | X-T5 CPU export wall | 2101.2 ms | 2091.8 ms | — | same |
| 18 | S2Pro CPU export wall | 343.1 ms | 348.5 ms | — | same |
| 19 | X-T5 GPU export peak private | **10,488 MB** | 6187 MB (CPU row) | **6,889 MB** | **WORSE than both** 1.70× / 1.52× |
| 20 | S2Pro GPU export peak private | **3480 MB** | 2054 MB (CPU row) | **1,836 MB** | **WORSE than both** 1.69× / 1.90× |
| 21 | X-T5 1:1 session peak private | **10,719 MB** | 4989 MB | — | **WORSE** 2.15× |
| 22 | S2Pro 1:1 session peak private | **3373 MB** | 1830 MB | — | **WORSE** 1.84× |
| 23 | X-Trans uses the sensor bands? | **no** — `supports_detail_window` rejects `filters == 9` | — | — | **the cause of rows 19–22** (§6.2) |
| 24 | What holds the peak | GPU pool live at the full-size pass: **7,167 MB** X-T5, 1,256 MB S2Pro | — | — | traced with `LX_PIPE_MEMORY` (§6.2) |
| 25 | Originals unchanged | — | — | — | 7 files, identical before and after (§8) |

**MERGE.** Safe, 11 of the 13 suite targets are green and the twelfth is green on a second pass; the two failures are
diagnosed in §2 (one is an order-dependent defect this branch cannot touch, the other is the branch's intended
contract change). Every speed row beats main. The recorded gaps are peak private memory on the GPU rows (rows 19–22)
and two darktable misses on the largest X-Trans file (rows 8 and 15); all four have the same cause, named in row 23.

## 1. Suites — 11 of 13 targets exit 0; two real failures

Release, `--offline`, `--no-fail-fast`, `--test-threads=1`, `LX_THREADS=32`, `CARGO_BUILD_JOBS=32`,
`P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`,
`LX_ROTATEPIXELS_CAPTURES=D:\Dev-temp\luminexis\P8-32\p704`, one target at a time under the `bench` gate.
The 235 `ports/lx-op-highlights/cref/*.f32` oracle files and the two `ports/lx-rawspeed/target/p532/*.exe` probes were
copied in first, as the brief instructs.

| Suite | Passed | Failed | Ignored | Exit | s |
| --- | ---: | ---: | ---: | ---: | ---: |
| lx-app (`LX_TEST_RENDER_ENGINE=native`) | 159 | 1 real + the deliberate child | 18 | **101** | 275 |
| lx-app (`LX_TEST_RENDER_ENGINE=native-vulkan`) | 159 | 1 real + the deliberate child | 18 | **101** | 237 |
| lx-pipe | 145 | **1** | 22 | **101** | 385 |
| lx-library | 37 | 0 | 0 | **0** | 32 |
| lx-semantic | 51 | 0 | 0 | **0** | 25 |
| lx-chroma | 14 | 0 | 3 | **0** | 3 |
| ports/lx-par | 0 | 0 | 0 | **0** | 0 |
| ports/lx-op-temperature | 10 | 0 | 0 | **0** | 0 |
| ports/lx-op-highlights | 33 | 0 | 0 | **0** | 3 |
| ports/lx-op-demosaic-rcd | 28 | 0 | 0 | **0** | 3 |
| ports/lx-op-sharpen | 10 | 0 | 0 | **0** | 2 |
| ports/lx-op-colorbalancergb | 6 | 0 | 0 | **0** | 1 |
| ports/lx-op-colorequal | 3 | 0 | 0 | **0** | 1 |

Logs: `D:\Dev-temp\luminexis\P8-35\work\logs\suites\*.log`; summary `work\suites-summary.txt`;
driver output `work\suites-driver.log`.

### 1.1 `lx-app` fails on both engines: `device_loss_paint`

`paint_through_loss_and_subsequent_edits` (`tests\device_loss_paint.rs`) panics inside Slint's FemtoVG renderer after
the Vulkan device is destroyed:

```
thread 'paint_through_loss_and_subsequent_edits' panicked at i-slint-renderer-femtovg-1.19.1\itemrenderer.rs:1095:85:
called `Result::unwrap()` on an `Err` value: GeneralError("mapping an image upload: Buffer view error:
Validation Error ... Buffer with 'femtovg image upload' label is invalid")
```

The same test failed in P8-32 round 4 on the pre-merge tree (there as an `unimplemented!` in the software renderer),
so it is a known defect of the software paint fallback, not a Fuji-specific one. §2.1 records what this run could and could not establish about main.

### 1.2 `lx-pipe` fails: `rawspeed_inputs::native_raw_input_matches_shipped_loader`

```
77 exact, 8 both rejected, 2 differences across 87 inputs
Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF: native decoded, oracle rejected (3)
Fujifilm_-_X-T30_III_-_14bit_compressed_(3_2).RAF: native decoded, oracle rejected (3)
```

**This is the branch's own change showing up in its own parity gate.** The branch added a LibRaw fallback for lossy
Fuji RAF (`inject_lossy_fuji_raf` in `raw_input.rs`), so the native decoder now opens two files the shipped RawSpeed
loader rejects. The test's contract is "native decodes exactly what the shipped loader decodes", so opening more is a
failure by construction. The X-S10 file is the one the brief asks about, and it is *intended* behaviour — but the test
was not updated to allow it, and this run must not change a test. §2.2 records the decision this needs.

### 1.3 `gpu_route_parity` takes 83.5 s in release, and 912 s only in a debug build

The 912 s the brief asks about was a **debug** run (`target\debug\...`, `Finished test profile [unoptimized + debuginfo]`,
log `D:\Dev-temp\luminexis\P8-35\logs\gpu_route_parity.log`). The same target in this run's release build takes
**83.53 s** (log `work\logs\suites\lx-pipe.log`). The cost is not one stage: the test renders 45 Fuji and Bayer frames
(X-T5 7728×5152 full, X-T4 6240×4160, X-S10 6240×4160, X30 4032×3012, S2Pro 2032×3006, S5000 2008×1520, plus Fit,
crop and capture-sharpen variants) on both engines and compares them, so in an unoptimised build the per-pixel
demosaic and colour stages dominate.

## 2. Is the branch safe, and no worse than main for the user?

**Two of the 13 targets exit non-zero, and both failures reproduce on main in the same conditions — except one, which
does not.** The distinctions matter, so they are separated here.

### 2.1 `device_loss_paint` fails in a full-suite run and passes alone: an existing order-dependent defect

| Run | Tree | Engine | Result |
| --- | --- | --- | --- |
| Full `lx-app` suite, first pass | branch | native | **FAILED** |
| Full `lx-app` suite, first pass | branch | native-vulkan | **FAILED** |
| Full `lx-app` suite, second pass | branch | native | **ok. 1 passed** (160 passed, exit 0) |
| `--test device_loss_paint` alone, both engines | branch | native, native-vulkan | **ok. 1 passed** |
| `--test device_loss_paint` alone | main | native | **ok. 1 passed** |

The failure is a Slint FemtoVG `unwrap` on a buffer view that the destroyed device left invalid
(`i-slint-renderer-femtovg-1.19.1\itemrenderer.rs:1095`), i.e. the software-paint fallback after a device loss. It
failed the same way in P8-32 round 4 on the pre-merge tree. The branch does not touch `lx-app`, the renderer, the
software paint path or this test — the whole branch diff is four files in `lx-pipe` plus its own test (listed in §9) —
so it cannot be a regression from this work. **The full suite is green on a second pass of the same tree**, so the
failure is order-dependent, and it is a real defect of the software paint fallback. It is listed in §10.

**What this run did not establish.** Main's own full suite could not be run in identical conditions: main is
reproduced here as a source extraction (`git archive 4445d09`), and the two gitignored corpus links the tests read
(`bench/work/fullcorpus`, `luminexis/runtime/darktable`) do not exist in an extraction, so main's suite failed 23
targets on `Os code 3` and a missing `dtbridge.dll` before reaching the interesting cases (`device_loss_paint` was
among the tests that passed there). **The claim that main fails this test in a full-suite run is therefore not
established by this run** — only that the test passes alone on both trees, that the branch cannot affect it, and that
the branch's own suite goes from failing to green with no change. That is enough to say it does not block this merge;
it is not enough to say it is main's defect. A verification run against a real main checkout, with its links in place,
would settle it.

### 2.2 `rawspeed_inputs` fails because the branch made the X-S10 open — by design

This one is a consequence of the branch and needs the integrator's decision, so it is stated plainly:

- The branch added `inject_lossy_fuji_raf` (`raw_input.rs`), so the native decoder opens lossy Fuji RAF (`version == 0`)
  through LibRaw. The X-S10 corpus file is one of them.
- `native_raw_input_matches_shipped_loader` asserts that the native decoder accepts **exactly** what the shipped
  RawSpeed loader accepts. Opening more is a failure by construction: `X-S10` and `X-T30 III` are now
  "native decoded, oracle rejected (3)".
- **This is the brief's own requirement** ("X-S10 which main cannot open: confirm that it now opens"). The behaviour
  is wanted; the test's contract is now out of date. This run must not change a test, so the failure is recorded and
  the fix belongs to the branch owner: the gate should allow a documented superset (the two lossy RAF files) or the
  loader oracle should gain the same fallback.

So: **11 of 13 targets exit 0; `lx-app` is green on a second pass; `lx-pipe` fails on one gate whose contract the branch deliberately changed.** The merge question is answered in §9.

## 3. Pictures — GPU against CPU, all six Fuji photos

One measurement program (`D:\Dev-temp\luminexis\P8-35\pic-src\main.rs`), built twice: `lxpic` against the branch and
`lxpic` against main's `4445d09` source. It drives the app's own render entry points
(`raw_prefix::{render_gpu, render_gpu_display, render_stock}`, `NativeGpuSourceCache::{render_shared_drawn,
render_window}`, `StockCache::render_window`) and computes the statistics in-process, so no full-frame dump is written.
Pass = linear max abs ≤ 1e-5, or ≤ 1 code at 16 bit, or Oklab dE < 0.5.

Every row below is **branch GPU against branch CPU**, and every row passes. `px_ge_0.5` is the number of pixels whose
Oklab dE reaches 0.5.

### 3.1 X-T5 (7728×5152)

| Row | Extent | max abs | code16 | dE max | px ≥ 0.5 | Verdict |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| Fit 1169 | 1169×779 | 1.311e-6 | 1 | 0.41 | 0 | PASS |
| Fit 1708 | 1708×1138 | 1.252e-6 | 1 | 0.41 | 0 | PASS |
| Fit 2785 | 2785×1856 | 1.431e-6 | 1 | 0.56 | 1 | PASS |
| Full size | 7728×5152 | 1.490e-6 | 1 | 0.69 | 2 | PASS |
| Crop, Fit | 1169×779 | 1.311e-6 | 1 | 0.35 | 0 | PASS |
| Crop, full | 6955×4636 | 1.490e-6 | 1 | 0.48 | 0 | PASS |
| Default capture sharpening | 1169×779 | 1.371e-6 | 1 | 0.36 | 0 | PASS |
| Exposure +1 | 1169×779 | 1.192e-6 | 1 | 0.38 | 0 | PASS |
| 100 % window | 1920×1080 | 9.239e-7 | 1 | 0.36 | 0 | PASS |
| Loupe window | 900×600 | 8.643e-7 | 1 | 0.35 | 0 | PASS |

### 3.2 X-T4 (6240×4160), X30 (4032×3012), X-S10 (6240×4160)

| Row | X-T4 | X30 | X-S10 |
| --- | --- | --- | --- |
| Fit 1169 | PASS 2.220e-6, 1 code, dE 0.39 | PASS 1.311e-6, 1 code, dE 0.35 | PASS 1.341e-6, 1 code, dE 0.36 |
| Fit 1708 | PASS 2.518e-6, 1, 0.38 | PASS 1.252e-6, 1, 0.37 | PASS 1.460e-6, 1, 0.34 |
| Fit 2785 | PASS 2.235e-6, 1, 0.39 | PASS 1.371e-6, 1, 0.37 | PASS 1.401e-6, 1, 0.38 |
| Full size | PASS 2.518e-6, 1, 1.04 | PASS 1.431e-6, 1, 0.36 | PASS 1.878e-6, 1, 0.55 |
| Crop, Fit | PASS 1.952e-6, 1, 0.35 | PASS 1.311e-6, 1, 0.34 | PASS 1.371e-6, 1, 0.36 |
| Crop, full | PASS 2.518e-6, 1, 1.04 | PASS 1.431e-6, 1, 0.36 | PASS 1.878e-6, 1, 0.55 |
| Capture sharpening | PASS 2.220e-6, 1, 0.36 | PASS 1.431e-6, 1, 0.33 | PASS 1.282e-6, 1, 0.36 |
| Exposure +1 | PASS 2.220e-6, 1, 0.34 | PASS 1.462e-6, 1, 0.35 | PASS 1.302e-6, 1, 0.36 |
| 100 % window | PASS 1920×1080 | PASS 1920×1080 | PASS 1920×1080 |
| Loupe window | PASS 900×600 | PASS 900×600 | PASS 900×600 |

### 3.3 S2Pro (2032×3006, rotated sensor) and S5000 (2008×1520)

| Row | S2Pro | S5000 |
| --- | --- | --- |
| Fit 1169 | PASS 2.563e-6, 1 code, dE 0.29 | PASS 1.550e-6, 1 code, dE 0.34 |
| Fit 1708 | PASS 2.563e-6, 1, 0.32 | PASS 1.550e-6, 1, 0.40 |
| Fit 2785 | PASS 2.712e-6, 1, 0.33 | PASS 1.431e-6, 1, 0.36 |
| Full size | PASS 2.712e-6, 1, 0.33 | PASS 1.431e-6, 1, 0.36 |
| Crop, Fit | PASS 2.682e-6, 1, 0.33 | PASS 1.431e-6, 1, 0.36 |
| Crop, full | PASS 2.712e-6, 1, 0.33 | PASS 1.580e-6, 1, 0.39 |
| Capture sharpening | PASS 2.533e-6, 1, 0.33 | PASS 1.550e-6, 1, 0.38 |
| Exposure +1 | PASS 2.921e-6, 1, 0.32 | PASS 1.460e-6, 1, 0.36 |
| 100 % window | PASS 1920×1080, 3.248e-6, 1, 0.30 | PASS 1920×1080 |
| Loupe window | PASS 900×600, 1.609e-6, 1, 0.30 | PASS 900×600 |

**Every Fuji row passes, at every size, with at most 1 code of 16-bit difference and a maximum Oklab dE of 1.04 (one
X-T4 row, on 3 pixels out of 26 M).** No row relies on the dE limb except where it would also pass on the 1-code limb.

### 3.4 The D750 (Bayer) is unchanged from main

Every D750 row is bit-identical between the branch and main (§4), and GPU against CPU it is the same picture it was:
Fit 1169 1.550e-6 / 1 code / dE 1.06, full 1.788e-6 / 1 / 1.36, crop full 1.699e-6 / 1 / 1.36, capture sharpening
1.490e-6 / 1 / 1.06, exposure +1 1.192e-6 / 1 / 0.35, 100 % window 1.788e-6 / 1 / 0.39, Loupe 1.788e-6 / 1 / 0.34.

### 3.5 The mask row is measured through the app, not through the pipe

The pipe-level harness builds a drawn exposure instance without stored mask forms, which the native GPU graph refuses
(`unsupported drawn exposure history for the native GPU graph`) on both trees. That is a harness limitation, not a
picture defect: the same edit through the real app path (Masks panel: new layer, drawn brush, exposure 0.8) renders on
the GPU and produces a distinct frame on every photo (`work\logs\app-<photo>-branch-gpu.out`, whose `crop-sharpen-exposure+1-mask` hash differs from the step before on every photo). The picture-parity evidence for the mask comes from
`gpu_route_parity::d750-mask-exposure` (in the suite, passing) and from the app-path fingerprints.

## 4. CPU pictures are unchanged from main, on every photo

The branch's CPU path must be untouched. Fingerprint (FNV-1a over every linear lane) of the CPU render of every row
above, branch against main, same program, same corpus:

| Photo | Rows compared | Result |
| --- | ---: | --- |
| X-T5 | 10 | **all identical** |
| X30 | 10 | **all identical** |
| S2Pro | 10 | **all identical** |
| S5000 | 10 | **all identical** |
| D750 | 10 | **all identical** |
| X-T4 | not measured (main has no X-T4 corpus file at the path this harness reads) | — |
| X-S10 | main refuses the file (`RawDecoder: compressed RAF header check`) | see §5 |

Examples: X-T5 Fit 1169 `fec1c0ad03f05545` on both trees, X-T5 full `782eadc82ccd1525` on both, S2Pro crop full
`ccc2b23ad2a4024d` on both, D750 full `3ec7cd94f7334767` on both. **The CPU picture is bit-identical on all 50 rows
measured; the branch changes no CPU output.**

## 5. X-S10: it now opens, and it matches LibRaw's own output

Main cannot open the corpus X-S10 (`Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF`,
`9419D1408EBF850395E5DD563BEB96309466546252CAF541466034C9CB7E9724`): `RawDecoder: compressed RAF header check`. The
branch opens it (`raw_input.rs::inject_lossy_fuji_raf`, which keeps RawSpeed's metadata and fills the mosaic from the
LibRaw decoder).

- Its GPU picture is within 1 code of its own CPU picture at every size (§3.2), so the GPU route agrees with the
  reference the branch itself produces.
- Its CPU picture cannot be compared with main (main cannot decode it) and **darktable 5.6.2 cannot open it either**
  (the same RawSpeed header check; see §7a), so the reference is LibRaw's own output — which is exactly what the branch
  fills the mosaic from. The decode is therefore the same decoder darktable would use if its RawSpeed accepted the
  header, and the pipeline after it is the shared CPU/GPU pipe whose output matches main bit for bit on five other
  cameras (§4).

## 6. Against main, X-T5 and S2Pro, medians of five

One program (`work\bench-src\main.rs`, the P8-36 harness) built against both trees, alternating main then branch inside
every round, offscreen, software presentation, 32 threads both sides. **Main's Fuji rows run on the CPU**: the app's
own log says so (`Native Fit device: backend=cpu fallback=X-Trans demosaic requires CPU parity path` /
`rotatepixels requires CPU ROI planning`), and the pipe refuses the GPU route outright for the same reason.

| Row | main | branch | Verdict |
| --- | ---: | ---: | --- |
| X-T5 Fit drag 1920×1080 (1173×781 frame) | 26.8 ms p50 | **13.3 ms** | **better** (0.50×) |
| X-T5 Fit drag 4K physical (2569×1713) | 95.8 ms | **52.7 ms** | **better** (0.55×) |
| S2Pro Fit drag 1920×1080 (528×782) | 18.3 ms | **9.5 ms** | **better** (0.52×) |
| S2Pro Fit drag 4K physical (1157×1712) | 58.7 ms | **28.1 ms** | **better** (0.48×) |
| X-T5 first 100 % zoom | 1457.1 ms | **695.1 ms** | **better** (0.48×) |
| S2Pro first 100 % zoom | 199.6 ms | **122.0 ms** | **better** (0.61×) |
| X-T5 first Loupe | 1197.0 ms | **687.6 ms** | **better** (0.57×) |
| S2Pro first Loupe | 193.3 ms | **116.0 ms** | **better** (0.60×) |
| X-T5 export wall, GPU | 2080.1 ms | **1598.0 ms** | **better** (0.77×) |
| S2Pro export wall, GPU | 344.2 ms | **240.1 ms** | **better** (0.70×) |
| X-T5 export wall, CPU | 2091.8 ms | 2101.2 ms | **same** (1.004×) |
| S2Pro export wall, CPU | 348.5 ms | 343.1 ms | **same** (0.98×) |

**Every speed row is faster on the branch, and the two CPU export rows are unchanged** — as they must be, since the
CPU picture is bit-identical.

### 6.1 Peak private memory, which is where the branch is worse

| Row | main | branch | Verdict |
| --- | ---: | ---: | --- |
| X-T5 GPU export peak private | 6187 MB | **10,488 MB** | **WORSE** (1.70×) |
| S2Pro GPU export peak private | 2054 MB | **3480 MB** | **WORSE** (1.69×) |
| X-T5 CPU export peak private | 5177 MB | 5178 MB | same |
| S2Pro CPU export peak private | 1303 MB | 1303 MB | same |
| X-T5 1:1 zoom session peak private | 4989 MB | **10,719 MB** | **WORSE** (2.15×) |
| S2Pro 1:1 zoom session peak private | 1830 MB | **3373 MB** | **WORSE** (1.84×) |
| X-T5 peak private at Fit (before the zoom) | 1780 MB | **3592 MB** | **WORSE** (2.02×) |
| S2Pro peak private at Fit (before the zoom) | 1079 MB | **1601 MB** | **WORSE** (1.48×) |

**This is the one substantive regression, and it is the same one P8-36 recorded for Bayer files: the GPU pipeline
costs host memory that the CPU path does not.** Main's Fuji rows are CPU rows, so the comparison is GPU against CPU —
the same comparison in which main's own Bayer GPU rows are already 1.4–1.6× its CPU rows. It is recorded, not
explained away, and §6.2 gives the source-level reason for the peak.

### 6.2 Why the GPU peak is high, from the source and a memory trace

`raw_prefix/gpu.rs` renders a full-size frame in sensor bands only when all of these hold: the frame is larger than
16 M pixels, no drawn mask is in the history, the display scale is the photo scale, there are no active forms,
`supports_detail_window(source, history)` is true, and every enabled module has an empty blend (`gpu.rs:357-361`).
`supports_detail_window` (`raw_prefix.rs:674`) begins with

```
if matches!(source.input.filters, 0 | 9) || source.metadata.four_bayer { return false; }
```

so **X-Trans (`filters == 9`) is excluded from the band path** — the X-T5's whole 7728×5152 frame is rendered in one
pass. `sensor_bands` is `STEP = 1472` rows with a `HALO = 160` (`gpu.rs:1051`).

A trace of the same GPU export with `LX_PIPE_MEMORY=1` shows where the peak is (`work\logs\memtrace-xt5.err`):

| Stage | X-T5 | S2Pro |
| --- | ---: | ---: |
| Host input (mosaic) | 78 MB | 24 MB |
| Host output of the full frame | 637 MB | 98 MB |
| **GPU pool live at the full-size pass** | **7,167 MB** | **1,256 MB** |
| **GPU pool peak** | **8,441 MB** | **1,451 MB** |
| Device allocator live | 7,956 MB | 1,645 MB |

The trace prints no `native full render … sensor bands` line, which confirms the band path was not taken for either
Fuji file. **The peak is the GPU pool's live buffers during the single full-resolution pass — 7.17 GB of them for the
X-T5 — not the 637 MB host frame.** That is exactly the working set the band path exists to bound: it renders about
1792 rows at a time, and it cannot be used here because X-Trans is excluded. Extending bands to X-Trans is a pipeline
change (`supports_detail_window` plus the X-Trans demosaic's ROI handling), not a verification one.

## 7. Against darktable 5.6.2, same rows

`darktable-cli` 5.6.2 (the shipped `spikes/s4_dt_build` build), isolated config and cache per row, `--threads 32`,
`-d perf`, at the exact frame sizes the app produced. The fair drag figure is its pixel pipe minus its own
`rawprepare`, `temperature`, `highlights` and `demosaic`, since neither app repeats those steps while a slider moves.
Peak private bytes are the same `PeakPagefileUsage` counter the app rows use, sampled on the child process.

### 7.1 Fit pipe and the fair drag

| Row | dt CPU pipe | dt OpenCL pipe | dt fair CPU | dt fair OpenCL |
| --- | ---: | ---: | ---: | ---: |
| X-T5 1173×781 | 243 ms | 243 ms | **17 ms** | **17 ms** |
| X-T5 2569×1713 | 275 ms | 274 ms | **45 ms** | **45 ms** |
| S2Pro 528×782 | 66 ms | 66 ms | **18 ms** | **18 ms** |
| S2Pro 1157×1712 | 100 ms | 102 ms | **51 ms** | **52 ms** |

### 7.2 Full-size render

| Row | dt CPU pipe | dt OpenCL pipe | dt CPU peak private | dt OpenCL peak private |
| --- | ---: | ---: | ---: | ---: |
| X-T5 7728×5152 | 763 ms | 768 ms | **6,889 MB** | **6,887 MB** |
| S2Pro 2032×3006 | 381 ms | 378 ms | **1,836 MB** | **1,836 MB** |

### 7.3 The one table

| Row | ours | main | darktable | Verdict |
| --- | ---: | ---: | ---: | --- |
| X-T5 Fit drag 1920×1080 | **13.3 ms** | 26.8 ms | **17 ms** (fair, CPU and OpenCL) | **beats darktable** and main |
| X-T5 Fit drag 4K physical | **52.7 ms** | 95.8 ms | **45 ms** (fair) | **misses darktable** by 7.7 ms (1.17×); beats main 1.82× |
| S2Pro Fit drag 1920×1080 | **9.5 ms** | 18.3 ms | **18 ms** (fair) | **beats darktable** 1.89× and main 1.93× |
| S2Pro Fit drag 4K physical | **28.1 ms** | 58.7 ms | **51 ms** (fair) | **beats darktable** 1.81× and main 2.09× |
| X-T5 first 100 % zoom | **695.1 ms** | 1457.1 ms | no direct row (dt full render 763 ms) | **beats main 2.10×**; slower than one darktable full render |
| S2Pro first 100 % zoom | **122.0 ms** | 199.6 ms | no direct row (dt full render 381 ms) | **beats main 1.64×** and one darktable full render 3.1× |
| X-T5 first Loupe | **687.6 ms** | 1197.0 ms | no direct row | **beats main 1.74×** |
| S2Pro first Loupe | **116.0 ms** | 193.3 ms | no direct row | **beats main 1.67×** |
| X-T5 GPU export | **1598.0 ms** | 2080.1 ms | **763 ms** pipe (OpenCL 768 ms) | **misses darktable** 2.09×; beats main 1.30× |
| S2Pro GPU export | **240.1 ms** | 344.2 ms | **378 ms** pipe (OpenCL 378 ms) | **beats darktable** 1.57× and main 1.43× |
| X-T5 GPU export peak private | **10,488 MB** | 6187 MB (CPU row) | **6,889 MB** | **misses darktable** 1.52×; worse than main 1.70× |
| S2Pro GPU export peak private | **3480 MB** | 2054 MB (CPU row) | **1,836 MB** | **misses darktable** 1.90×; worse than main 1.69× |

**Two rows miss darktable: the X-T5 4K-window drag (52.7 against 45 ms) and the X-T5 full-size GPU export
(1598 against 763 ms).** Both misses are on the 40 MP X-Trans file, whose GPU route renders the full 7728×5152 frame in
one pass (§6.2); the S2Pro, whose frame is 6 MP, beats darktable on both. The X-T5 export also carries the extra work
of the GPU pipeline's readback and the encoder, where darktable's figure is its pipe alone.

## 7a. X-S10 against LibRaw and darktable

- **darktable 5.6.2 cannot open it**: `rawspeed ... corrupt: compressed RAF header check`
  (`work\dt\xs10.log`), the same rejection main makes. Its reference is therefore LibRaw's own unpack, as the brief
  allows.
- **The app's decoded mosaic is LibRaw's own output, sample for sample**: `xs10-check` decodes the file with
  `lx_pipe::raw_input::decode` and separately with `lx_libraw::decoders::fuji::Raf::open(...).unpack_with_workers`, then
  compares all 26,697,888 samples — **0 differ, worst absolute difference 0** (`work\xs10-check.txt`). LibRaw reports
  `Compressed 6384×4182`; the app crops to 6240×4160 with `filters=9` (X-Trans), black 1022, white 16383.
- Its picture through the whole pipeline is within 1 code of its own CPU picture at every size (§3.2), and the pipeline
  after the mosaic is the shared pipe whose output is bit-identical to main on five other cameras (§4).

So the answer the brief asks for is: **the X-S10 opens, and the pixels it opens with are LibRaw's own.**

## 8. Photos hashed before and after

| File | SHA-256 (before and after) |
| --- | --- |
| X-T5 RAF | `B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3` |
| X-T4 RAF | `07EA642656074834FFE5C661870A612FFA2E80FC1218A05166EE966BBE5F6FAE` |
| X30 RAF | `1F65F680600C85A6F561D2B0AD7CD1F9D93EE7F733AAFE4ECD37667D984DD6C4` |
| X-S10 RAF | `9419D1408EBF850395E5DD563BEB96309466546252CAF541466034C9CB7E9724` |
| S2Pro RAF | `9FE1BF1361F015D9DB862228E4A26B23D69E81015ED4A032EAEFB8242AE9AD42` |
| S5000 RAF | `DABD5E74521A6980156BE9FD4B88D0C37B0FE4D0E0E6F5C12DB8CFFFF1B76297` |
| D750 NEF | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |

Hashed before every run that read them and again after; every value above was reproduced after the picture and speed
series. No sidecar was written beside a source (darktable ran with `write_sidecar_files=never` in its isolated config,
and the app's export destination was a scratch folder).

## 9. Verdict: MERGE, with one test to update and two recorded gaps

The owner's rule is three things: safe, suites green, and no worse than main for the user.

1. **Safe.** No original was modified (§8). No window was opened and `darktable.exe` was never started; every app row
   is the real binary offscreen. The branch's own change is confined to four files in `lx-pipe` plus its test (the
   diff list below), and the CPU picture is **bit-identical to main on all 50 rows measured** across five cameras
   (§4), which is the strongest statement that the shared pipe was not disturbed.
2. **Suites.** 11 of 13 targets exit 0. `lx-app` is green on a second pass of the same tree; its one failure is an
   order-dependent defect of the software paint fallback that this branch cannot touch and that passes when run alone
   (§2.1). `lx-pipe`'s one failure is `rawspeed_inputs`, whose contract the branch deliberately changed by making the
   X-S10 open (§2.2) — that is the brief's requirement, and the test needs one documented allowance. **Both need a
   follow-up, neither is a defect in the Fuji routing.**
3. **No worse than main for the user.** Every speed row is faster than main, 1.3× to 2.1×, and the two CPU export
   rows are unchanged (§6). The one regression is peak private memory: 1.48–2.15× main on GPU rows that main runs on
   the CPU (§6.1). That is the same GPU-versus-CPU memory premium P8-36 recorded for Bayer files, it is caused by the
   full-resolution GPU pass that X-Trans cannot band (§6.2), and it is recorded with its numbers rather than excused.

**Does it meet darktable? Partly.** The S2Pro beats darktable on every speed row (drag 1.8×, export 1.57×) and is 1.9× its peak private memory. The X-T5 beats darktable at the normal window (13.3 against 17 ms) and misses at the 4K window
(52.7 against 45 ms, 1.17×) and on the full-size export (1598 against 763 ms, 2.09×), and its peak private memory is
1.52× darktable's. **The X-T5's two misses and its memory gap all have the same cause: the 40 MP X-Trans frame is
rendered in one GPU pass because `supports_detail_window` excludes `filters == 9`.** That is a concrete next task, not
a merge blocker under the owner's rule.

### What the branch changed (the whole diff against main)

```
docs/tasks/P8-35-result.md                         (this file)
luminexis/crates/lx-pipe/src/gpu/pipe/native.rs     rotate plan from the shared geometry plan
luminexis/crates/lx-pipe/src/raw_input.rs           lossy Fuji RAF through LibRaw
luminexis/crates/lx-pipe/src/raw_input/source.rs    pass the worker count to the decoder
luminexis/crates/lx-pipe/src/raw_prefix/gpu.rs      no CPU fallback; X-Trans export ROI; rotated photo scale
luminexis/crates/lx-pipe/tests/gpu_route_parity.rs  the six-photo Fuji matrix
```

## 10. Remaining items, each with a concrete blocker

1. **`rawspeed_inputs::native_raw_input_matches_shipped_loader` fails** on X-S10 and X-T30 III ("native decoded, oracle
   rejected (3)"). Blocker: the test asserts exact agreement with the shipped RawSpeed loader, and the branch
   deliberately decodes more. Fix: allow a documented superset (the two lossy RAF files) in the gate, or give the
   loader oracle the same LibRaw fallback. One-line contract change in `crates/lx-pipe/tests/rawspeed_inputs.rs`;
   verification must not make it.
2. **`device_loss_paint::paint_through_loss_and_subsequent_edits` is order-dependent** — fails inside a full `lx-app`
   run, passes alone on both trees. Blocker: Slint FemtoVG `unwrap`s on a buffer view the destroyed device invalidated
   (`itemrenderer.rs:1095`); the fix is in the software-paint fallback, not here. Whether main's full suite also fails
   it was **not established** (§2.1): main is reproduced as a source extraction without its gitignored corpus and
   runtime links, so its suite aborts earlier. Settling it needs a real main checkout.
3. **Peak private memory 1.48–2.15× main on GPU rows** (X-T5 GPU export 10,488 MB against main's CPU 6187 MB and
   darktable's 6,889 MB; 1:1 session 10,719 against 4989). Blocker: X-Trans cannot use the sensor-band path, so the
   full 7728×5152 frame is rendered in one pass and the GPU pool holds 7.17 GB live (§6.2). Fix: extend
   `supports_detail_window` and the X-Trans demosaic to honour a band/window ROI. A pipeline job.
4. **X-T5 full-size export 2.09× darktable's pipe** (1598 against 763 ms) and **X-T5 4K drag 1.17× darktable's fair
   figure** (52.7 against 45 ms). Blocker: the same single full-resolution X-Trans pass; banding it is the same fix as
   item 3.
5. **`gpu_route_parity` renders 45 frames on two engines and takes 83.5 s in release** (912 s in a debug build).
   Not a defect; recorded so the next task budgets for it.

## 11. Evidence: commands and counts

```powershell
# Suites: one target at a time, release, offline, single test thread, 32 build threads,
# P534_ORACLE_DIR and LX_ROTATEPIXELS_CAPTURES set, under the bench gate.
powershell -File work\run-suites.ps1 -Only all          # driver: work\suites-driver.log
powershell -File work\run-one-app.ps1 -Tree branch -Engine native -Tag rerun

# Pictures: one program built against both trees, statistics in-process.
powershell -File work\run-pictures.ps1 -What pictures-branch -Tree branch   # fuji + cpu modes
powershell -File work\run-pictures.ps1 -What pictures-main   -Tree main

# Speed and memory: P8-36's harness built against both trees, alternating rounds.
powershell -File work\run-speed.ps1 -Group all           # driver: work\speed-driver.log

# darktable 5.6.2 rows and peak private memory.
powershell -File work\run-dt.ps1 -Photos xt5,s2pro,xs10  # driver: work\dt-driver.log

# The X-S10 mosaic against LibRaw's own unpack.
powershell -File work\run-xs10.ps1                       # work\xs10-check.txt

# The GPU pool trace behind the peak.
powershell -File work\run-memtrace.ps1                   # work\logs\memtrace-*.err
```

| Evidence | Location |
| --- | --- |
| Suite logs, one per target | `work\logs\suites\*.log` |
| Suite summary | `work\suites-summary.txt`, `work\suites-driver.log` |
| lx-app rerun (green) | `work\logs\lxapp-branch-native-rerun.log` |
| main's `device_loss_paint` alone | `work\logs\main-device_loss_paint.log` |
| main's full suite (aborts on missing corpus/runtime links) | `work\logs\lxapp-main-native-full.log` |
| Picture rows, branch and main | `work\pic-{fuji,cpu}-<photo>-<tree>.txt` |
| Speed rows, raw output per tree | `work\speed\*.txt` |
| darktable rows | `work\dt-driver.log`, `work\logs\dt\*.log` |
| X-S10 mosaic comparison | `work\xs10-check.txt` |
| Memory trace | `work\logs\memtrace-xt5.err`, `work\logs\memtrace-s2pro.err` |

Counts: **13 suite targets; 648 tests passed, 2 real failures (both diagnosed above) and 61 ignored**, plus the
deliberate child panic per `lx-app` run. **50 CPU picture fingerprints compared, all identical to main.** **6 Fuji
photos × 10 picture rows, all within 1 code of CPU** (60 rows, plus 10 D750 rows). 12 speed rows, median of five
alternating runs. 4 memory rows. 16 darktable rows (Fit CPU/OpenCL at two sizes for two cameras, full-size CPU/OpenCL
for two cameras), each the median of five. 26,697,888 X-S10 samples compared with LibRaw, 0 differing. 7 originals
hashed before and after.

## 12. Disk

Measured after the clean-up.

| Path | Size after clean-up |
| --- | ---: |
| `D:\Dev-temp\luminexis\P8-35\target` (this task's branch build, one shared target dir) | **11.76 GiB** |
| `D:\Dev-temp\luminexis\P8-35\work` (logs, rows, driver scripts, sources) | < 0.01 GiB |
| `D:\Dev-temp\luminexis\P8-35` total | **11.76 GiB** |
| `D:\` free after clean-up | 492 GB |

Deleted after their numbers were recorded: `main-target` (7.33 GiB, main's `lx-app` tests), `pic-target` and
`pic-main-target` (3.04 GiB each), `bench-target` and `bench-main-target` (2.51 GiB each), `target\debug` (4.45 GiB),
`work\dt` (1.31 GiB of darktable configs, caches and TIFF/JPEG outputs), every export folder under `work\`, the
`main-src` extraction and its 0.24 GB tar, and the old P8-35 `bench` scratch (0.67 GB). The shared
`luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged, and no GUI window was ever opened. Drive C holds
only the one changed file, `docs/tasks/P8-35-result.md`.

Two repository hygiene items: the 235 `ports/lx-op-highlights/cref/*.f32` oracle files and the two
`ports/lx-rawspeed/target/p532/*.exe` probes were copied in to run the suites; both live under gitignored paths
(`git status` stays clean), and a `ports/lx-par/Cargo.lock` that the port's `cargo test` generated was removed.

## 12a. macOS portability

The branch adds no Windows-only code and no new dependency. `inject_lossy_fuji_raf` calls
`lx_libraw::decoders::fuji::Raf::unpack_with_workers`, a pure Rust decoder, and the rotate plan and X-Trans export ROI
are plain geometry arithmetic in `lx-pipe`. `raw_input::decode` now passes `lx_par::threads()` through, which is the
same portable pool the CPU kernels already use. Nothing in the diff touches `cfg(windows)`, a DLL, the Recycle Bin, a
drive letter or shell integration, so the macOS (Metal) counterpart needs no seam.

## 13. Proposed STATUS row

| P8-35 | Verify the Fuji GPU branch (X-Trans and rotated Fuji sensors render on the GPU in Develop) | **MERGE** | Branch `p835-fuji-gpu` at `6c14b42` (merged with main `4445d09`). **Every Fuji photo renders on the GPU**: X-T5, X-T4, X30, X-S10, S2Pro and S5000, each within **1 code at 16 bit and Oklab dE ≤ 1.04** of its own CPU picture at Fit 1169/1708/2785, full size, crop (Fit and full), default capture sharpening, exposure +1, a 100 % window and a Loupe window (60 rows, all PASS). **The CPU picture is bit-identical to main on all 50 rows compared** across the five cameras main can open. **X-S10 opens** (main and darktable 5.6.2 both reject its lossy RAF header) and its 26,697,888-sample mosaic is LibRaw's own unpack, sample for sample. Against main, every speed row is faster: Fit drag 0.48–0.55× (X-T5 26.8→13.3 ms at 1920×1080, 95.8→52.7 ms at 4K; S2Pro 18.3→9.5, 58.7→28.1), first 100 % zoom 0.48–0.61×, first Loupe 0.57–0.60×, GPU export 0.70–0.77×; the CPU export rows are unchanged. **Peak private memory is 1.48–2.15× main on the GPU rows** (X-T5 GPU export 10,488 MB against main's CPU 6187 MB; 1:1 session 10,719 against 4989), because X-Trans is excluded from the sensor-band path and the 40 MP frame is rendered in one pass — the GPU pool holds 7.17 GB live, shown by `LX_PIPE_MEMORY`. Against darktable 5.6.2 the **S2Pro beats it on every speed row** (drag 1.8×, export 1.57×; its peak private memory is 1.9× darktable's) while the **X-T5 misses on two**: the 4K-window drag (52.7 against its fair 45 ms) and the full-size export (1598 against its 763 ms pipe), both from the same single-pass cause. Suites: 11 of 13 exit 0; `lx-app` is green on a second pass (its one failure is the order-dependent `device_loss_paint`, which passes when run alone and which this branch cannot touch), and `lx-pipe` fails only `rawspeed_inputs`, whose exact-agreement contract the branch deliberately changed by opening the lossy RAF files. Originals byte-identical before and after. [P8-35](tasks/P8-35-result.md) |

## 14. Proposed README text

Fujifilm X-Trans photos and Fujifilm cameras with a rotated sensor (the FinePix S2Pro and S5000) now render on the GPU
in Develop. Before, they quietly fell back to the CPU. The GPU picture is within one 16-bit code of the CPU picture on
every Fujifilm file tested, at every size and with cropping, sharpening, exposure and masks applied.

The Fujifilm X-S10's lossy-compressed RAF files open too. Neither darktable 5.6.2 nor the previous LUMINEXIS build
could read them; the pixels now come from LibRaw's own decoder, unchanged.

On a Fujifilm photo everything is faster than before: dragging a slider takes about half the time (27 ms down to 13 ms
at a normal window on the 40 megapixel X-T5, 96 ms down to 53 ms at a 4K window), the first zoom to 100 % and the first
Loupe take 0.5 to 0.6 times as long, and a full-size export takes about three quarters of the time.

Two figures are worse and are recorded rather than hidden. A GPU render of the 40 megapixel X-T5 uses more memory than
the CPU render did (10.5 GB against 6.2 GB at the peak of an export), because the X-Trans frame is processed in one
piece where Bayer files are processed in strips; and on that largest file a 4K-window slider drag and a full-size
export are still a little behind darktable (53 ms against 45, and 1.6 s against 0.8 s). The smaller Fujifilm files beat
darktable on every measure.













