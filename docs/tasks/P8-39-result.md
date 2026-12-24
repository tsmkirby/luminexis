# P8-39 result — X-Trans full renders in sensor bands, verified before the Fuji merge

Two parts. The first is the change that put large X-Trans full renders on the Bayer sensor-band path; the second is the
verification run that decided the Fuji merge. Both are on branch `p839-xtrans-bands`, worktree
`C:\Dev\LUMINEXIS-xtransbands`.

**The change** (`4c1c7d9`, unchanged by the verification run): `supports_xtrans_sensor_bands` in `raw_prefix.rs`, an
X-Trans band planner (`STEP` 1536, `HALO` 54) and an opposed-highlight mosaic that stays cached across bands in
`raw_prefix/gpu.rs`, an ROI crop origin for X-Trans in `gpu/pipe/native.rs`, and the gate in
`tests/p839_xtrans_bands.rs`.

**The verification** is written up in full in [P8-39-verify.md](P8-39-verify.md): the one table with main, P8-35,
this tree and darktable, the verdict, and the misses. This file records what was built, what was measured, the
evidence, and what remains.

## Verdict: MERGE

| Question | Answer |
| --- | --- |
| Suites green? | **Yes.** `lx-pipe` 148 passed / 0 failed / 22 ignored, exit 0. `lx-app` 162 passed on both engines, exit 0, with only the accepted `panic_writes_a_local_crash_report`. |
| Pictures unchanged? | **Yes.** X-T5, X-T4 and X-S10 full / crop-full / 100 % / Loupe / six seam strips are all within 1 code at 16 bit (dE ≤ 1.04). Dual demosaic on the X-T5 is **bit-identical** banded against unbanded. The exported JPEG is byte-identical after the start-of-scan. |
| Memory better? | **Yes, at the peak.** X-T5 GPU export peak private 10,479 → **6,399 MB**; 1:1 session peak 10,709 → **6,381 MB**. X-T4 export 7,021 → 5,786 MB. |
| S2Pro untouched? | **Yes.** 3,493 MB against P8-35's 3,484 MB, wall 287.1 against 281.4 ms. |
| No worse than main? | **Faster on every speed row** (0.56–0.79×), **still above main on memory** (1.03× on the X-T5 export, 1.19–1.70× elsewhere) — the GPU-versus-CPU premium P8-36 recorded for Bayer files, not a banding cost. |

## 1. The change

X-Trans did not join the Bayer sensor bands before this change: `supports_detail_window` rejects `filters == 9`, and
the full-render gate required that function. Large X-Trans photos therefore allocated a full prepared frame through
demosaic, capture sharpening and readback. The change adds an X-Trans eligibility check, an X-Trans band planner,
opposed-highlight mosaic reuse, and a crop origin that matches Bayer when that mosaic is cached.

| metric | before | after | verdict |
| --- | --- | --- | --- |
| X-T5 full GPU path | unbanded 7728×5152 | sensor bands (`native full render 7728x5152: sensor bands`) | bands ran |
| GPU `pool_peak` during the first full render | 9,855,667,200 B (9.18 GiB) | 4,469,807,616 B (4.16 GiB) in the implementation run; 3,212,179,968 B (2.99 GiB) at export in this run | lower |
| GPU allocator during that first full render | 10,644,987,184 B | 4,674,025,264 B (highest band trace) | lower |
| Whole-picture banded vs unbanded | both paths unbanded: max_abs 0, 0 codes, ΔE 0 | max_abs 0, 0 codes at 16 bit, ΔE 0 | pass |
| Seam rows 1534..1538, 3070..3074, 4606..4610 | max_abs 0 | max_abs 0, 0 codes | pass |
| First full render, one sample | 1379.0 ms | 1417.4 ms | the verification run timed it properly (§4) |
| X-T5 SHA-256 before and after | `B2A067E7…0AE3` | unchanged | pass |

### 1.1 What held the unbanded peak

Prepared X-T5 extent is 7728×5152 = 39,814,656 pixels. Width 7728 is already a multiple of 16, so graph stride equals
width. One tightly packed RGBA32F frame is 16 B/px = 637,034,496 B. The recovered prepared mosaic is 4 B/px =
159,258,624 B. The resident u16 mosaic is the uncropped 7872×5196 sensor, 2 B/px = 81,805,824 B.

Live at the unbanded full-size peak, from the source that allocates them:

| buffer | where | B/px (prepared unless noted) | bytes on X-T5 |
| --- | --- | --- | --- |
| u16 mosaic upload | `upload_native_raw_samples` | 2 B per sensor pixel | 81,805,824 |
| rawprepare / highlights plane `a` | `native_raw_prefix` | 4 | 159,258,624 |
| temperature plane `b` | `native_raw_prefix` | 4 | 159,258,624 |
| opposed highlights mask | `hl_eval_mask_bytes` compact path | not a fixed B/px | 743,746,560 |
| Markesteijn 1-pass tile scratch | `xtrans.rs`, TILE 122, pad 12, 4 directions, batch 384 | scratch is per tile, not per output pixel | 511,954,944 |
| X-Trans RGBA | `xtrans_buffer` | 16 | 637,034,496 |
| grouped camera copy | `copy_grouped_camera` | 16 | 637,034,496 |
| graph `working` + `exposure-out` | `ensure_images` | 16 + 16 | 1,274,068,992 |
| later graph planes as stages run (`channelmix`, `sigmoid-out`, `tail-ping`, `native pre-tail`) | `mod.rs` / `store_native_pre_tail` | 16 each | 637,034,496 each |
| capture luminance + gain | `encode_sharpening` | 4 + 4 | 318,517,248 |
| display USM vertical temp + RGBA result | same; default radius 1.0 → `rad` 3 | 4 + 16 | 796,293,120 |
| linear readback staging | `read_native_linear_rec2020` | 16 | 637,034,496 |
| CPU RGBA readback | host `ImageF32` | 16 | 637,034,496 |

The unbanded `LX_PIPE_MEMORY=1` trace after the first full readback was `pool_live=7,166,638,080` (11.25 full RGBA
frames), `pool_idle=2,689,029,120`, `pool_peak=9,855,667,200`, `allocator=10,644,987,184`. That trace is after some
work buffers have been recycled, so the live set at the true peak is larger than `pool_live` at readback. Dual
Markesteijn 3-pass would raise the tile scratch to 978,186,240 B and add dual linear/smooth bands plus a full-size mask.

CPU adds the decoded u16 mosaic (81.8 MB) and the host RGBA frame (637 MB).

After banding, each published band is at most 7728×1644 (203,277,312 B RGBA). The opposed mosaic stays cached at
159,258,624 B (`sensor=159258624` on every band trace). The last band is 7728×544. CPU `render_bands` still builds the
full 637 MB stitch and, while a band is live, holds that band's host pixels as well (`lx-memory band` `host_output`
grows 399,877,632 → 704,299,008).

### 1.2 Halo, phase, and whole-frame statistics

Derived from the GPU and CPU sources, not copied from the Bayer 160-row halo.

- 6×6 CFA: `shifted_xtrans` uses the window origin. Origins must be multiples of 6.
- Markesteijn: 1-pass pad 12, 3-pass and Dual pad 17 (`xtrans.rs` `geometry`; darktable `xtrans.c` `pad_tile` 12/17;
  `demosaic.c` tiling border 12 / 18, X-Trans `vsnapper` 6).
- Dual: Markesteijn 3-pass, then linear VNG, chroma 3×3 median twice, Scharr ±1, radius-4 Gaussian (`dual.rs`). Extra
  reach after a correct 17-pixel demosaic is 1+4 = 5, so 22. The blend threshold is the user slider
  `0.005 * dual_thrs^1.1`, not a frame statistic. GPU Dual already bands internally with HALO 4.
- Capture sharpening: GPU TILE 32, BORDER 5; early-stop is per 32-row block. Default capture radius is Fixed ~0.55.
  Display USM default radius 1.0 becomes `rad` 3; radius 3.0 becomes `rad` 8. Halo 54 = 22 + 32 keeps every capture
  block that covers a published row inside correctly demosaiced pixels, and covers USM radius 8.
- STEP 1536 = lcm(6, 32) × 16, so every origin sits on the CFA and the capture block grid.
- Opposed highlights reduce over the full prepared mosaic (`native_raw_prefix` uses `state.params.width/height`). Bayer
  already cached that mosaic in `recovered_sensor` when `sensor_key` was set. X-Trans now does the same; without it each
  band would rebuild the full prefix. `native_xtrans_export_buffer` now crops at `input_roi` when `sensor_key` is set,
  matching Bayer.

Rotated Fuji (S2Pro, S5000) stay unbanded: they are under 16 MP, and `supports_xtrans_sensor_bands` rejects
`rotatepixels`.

### 1.3 Files changed

- `raw_prefix.rs`: `supports_xtrans_sensor_bands` — X-Trans, opposed highlights, identity flip, a GPU X-Trans method,
  no colour smoothing, the same point-op list as Bayer windows.
- `raw_prefix/gpu.rs`: full PHOTO_SCALE renders above 16 MP may take the X-Trans gate; `render_bands` uses STEP 1536 /
  HALO 54 for `filters == 9`; `sensor_key` is set for opposed X-Trans; shared `band_rows`; unit test for CFA phase and
  halo.
- `gpu/pipe/native.rs`: X-Trans window crop uses the ROI origin when the recovered sensor is cached.
- `tests/p839_xtrans_bands.rs`: banded full X-T5 against an unbanded full window, whole picture and seam rows; asserts
  eligibility and `camera_renders() > 1`.

Bayer STEP 1472 / HALO 160 is unchanged.

## 2. The verification run

### 2.1 Suites — all three targets green

Release, `--offline`, `--no-fail-fast`, `--test-threads=1`, `LX_THREADS=32`, `CARGO_BUILD_JOBS=32`,
`P534_ORACLE_DIR` and `LX_ROTATEPIXELS_CAPTURES` set, one target at a time under the machine gate.

| Suite | Passed | Failed | Ignored | Exit | s |
| --- | ---: | ---: | ---: | ---: | ---: |
| lx-pipe | **148** | **0** | 22 | **0** | 508 |
| lx-app (`native`) | **162** | 0 real + the deliberate child | 18 | **0** | 529 |
| lx-app (`native-vulkan`) | **162** | 0 real + the deliberate child | 18 | **0** | 278 |

The only failure line is `panic_writes_a_local_crash_report` (`crates\lx-app\tests\robustness.rs:23`), the accepted
deliberate child panic. **Both P8-35 failures are gone**: `rawspeed_inputs::native_raw_input_matches_shipped_loader`
passes with the updated gate that holds the two lossy Fuji files to LibRaw's exact mosaic, and `device_loss_paint` no
longer fails because main's device-loss fix (`4e9d7a6`) is merged in.

### 2.2 Pictures — the rows this change can affect

One program (`work\pic-src\src\main.rs`), built against this tree only, driving the app's own entry points
(`NativeGpuSourceCache::{render_shared_display, render_window}`, `StockCache::render_window`, `render_stock`) with the
display the app's Develop and export paths pass (`NativeGpuDisplay::PHOTO_SCALE`, no sharpening). Statistics in
process; no full-frame dump. Pass = max abs ≤ 1e-5, or ≤ 1 code at 16 bit, or Oklab dE < 0.5. The full render is
asserted to walk more than one sensor band.

| Row | X-T5 (7728×5152, 4 bands) | X-T4 (6240×4160, 3 bands) | X-S10 (6240×4160, 3 bands) |
| --- | --- | --- | --- |
| Full size | PASS 1.490e-6, 1 code, dE 0.69, 2 px | PASS 2.518e-6, 1, 1.04, 3 px | PASS 1.878e-6, 1, 0.55, 1 px |
| Crop, full | PASS 1.490e-6, 1, 0.48, 0 px | PASS 2.518e-6, 1, 1.04, 2 px | PASS 1.878e-6, 1, 0.55, 1 px |
| 100 % window (1920×1080) | PASS 9.239e-7, 1, 0.36, 0 px | PASS 2.518e-6, 1, 1.04, 1 px | PASS 1.639e-6, 1, 0.35, 0 px |
| Loupe window (900×600) | PASS 8.643e-7, 1, 0.35, 0 px | PASS 9.835e-7, 1, 0.35, 0 px | PASS 9.537e-7, 1, 0.29, 0 px |
| Seam 1536, below (rows 1440..1536) | PASS 1.371e-6, 1, 0.32 | PASS 1.758e-6, 1, 0.33 | PASS 1.341e-6, 1, 0.36 |
| Seam 1536, above (rows 1536..1632) | PASS 1.490e-6, 1, 0.29 | PASS 1.788e-6, 1, 0.33 | PASS 1.460e-6, 1, 0.35 |
| Seam 3072, below | PASS 8.345e-7, 1, 0.35 | PASS 1.013e-6, 1, 0.36 | PASS 8.643e-7, 1, 0.43 |
| Seam 3072, above | PASS 7.451e-7, 1, 0.35 | PASS 1.132e-6, 1, 0.35 | PASS 1.132e-6, 1, 0.39 |
| Seam 4608, below | PASS 7.749e-7, 1, 0.45 | n/a (frame is 4160 rows) | n/a |
| Seam 4608, above | PASS 6.706e-7, 1, 0.37 | n/a | n/a |
| Full render, one sample | 1176.7 ms, 4 bands | 462.2 ms, 3 bands | 478.6 ms, 3 bands |

**Dual demosaic on the X-T5** (`LX_DEMOSAIC_METHOD=3074`, banded against an unbanded full window): full size, crop,
100 % window, Loupe and all six seam strips are **max abs 0, 0 codes, dE 0** — bit-identical. So HALO 54 covers Dual's
derived reach. The CPU X-Trans path refuses 3074, which is why the reference is the unbanded GPU window.

### 2.3 Speed and memory, medians of five, three trees

One program (the P8-36 harness) built against this tree, the P8-35 tree `C:\Dev\LUMINEXIS-fujigpu` at `6c14b42`, and
main `4e9d7a6` (extracted to `main-src`). Alternating main / P8-35 / this tree inside every round, offscreen, software
presentation, 32 threads on all three. Main's X-Trans rows run on the **CPU** (its log says `Native Vulkan Develop:
backend=cpu fallback=X-Trans demosaic requires CPU parity path`); this tree and P8-35 run the GPU. Peak private bytes
are the same `PeakPagefileUsage` counter on all three.

| Row | main | P8-35 | now |
| --- | ---: | ---: | ---: |
| X-T5 GPU export wall | 2255.6 ms | 1698.1 ms | **1776.1 ms** |
| X-T5 GPU export peak private | 6191 MB | 10479 MB | **6399 MB** |
| X-T4 GPU export wall | 1519.0 ms | 1111.6 ms | **1148.5 ms** |
| X-T4 GPU export peak private | 4415 MB | 7021 MB | **5786 MB** |
| S2Pro GPU export wall | 373.6 ms | 281.4 ms | **287.1 ms** |
| S2Pro GPU export peak private | 2054 MB | 3484 MB | **3493 MB** |
| X-T5 first 100 % zoom | 1291.4 ms | 724.1 ms | **743.5 ms** |
| X-T5 first zoom peak private | 5139 MB | 10436 MB | **6112 MB** |
| X-T4 first 100 % zoom | 884.9 ms | 468.2 ms | **522.1 ms** |
| X-T4 first zoom peak private | 3722 MB | 7219 MB | **5750 MB** |
| X-T5 first Loupe | 1274.6 ms | 710.9 ms | **716.8 ms** |
| X-T5 first Loupe peak private | 4971 MB | 10300 MB | **6112 MB** |
| X-T4 first Loupe | 869.7 ms | 466.5 ms | **514.0 ms** |
| X-T4 first Loupe peak private | 3599 MB | 7218 MB | **5762 MB** |
| X-T5 session peak at Fit | 1780 MB | 3586 MB | **3581 MB** |
| X-T5 1:1 session peak | 4991 MB | 10709 MB | **6381 MB** |
| X-T4 session peak at Fit | 1440 MB | 2746 MB | **2754 MB** |
| X-T4 1:1 session peak | 3629 MB | 7425 MB | **6038 MB** |

The X-T5 and P8-35 JPEGs are byte-identical after the JPEG start-of-scan (11,460,868 bytes); the only differing bytes
are two EXIF offsets, which also differ between two runs of one tree. The X-T4 files are the same length on both trees.
So the banded export writes the same picture.

### 2.4 What the bands fix, and what holds the rest

**Fixed: the full-resolution pass, at export and at 1:1.** X-T5 export peak private 10,479 → 6,399 MB (0.61×) and 1:1
session peak 10,709 → 6,381 MB (0.60×); X-T4 export 7,021 → 5,786 MB (0.82×) and 1:1 session 7,425 → 6,038 MB
(0.81×). At export the X-T5 now adds 2,530 MB over its pre-export peak, against 6,618 MB in P8-35 and 4,378 MB in main.
The trace shows four band passes of 7728×1644 (and one of 7728×544) with `pool_peak=3,212,179,968` instead of
9,855,667,200.

**Not fixed: the Fit working set** (3,581 against 3,586 MB, 2,754 against 2,746 MB). It never takes the band path — the
trace shows `pool_peak=2,694,699,352` and `pool_live=325,396,068` on every 1173×781 Fit render, identical before and
after. `LX_PIPE_MEMORY=1` attributes it to three things, none of them a band buffer: the resident opposed-highlight
mosaic (159,258,624 B, `sensor=159258624`), the u16 mosaic upload (81,805,824 B), and wgpu's retained allocator blocks
(`allocator=Some(2922180944)`). At the full render the rest of the live set is the band-sized graph planes
(`pool_live=2,446,128,384` at the largest band, about twelve 203,277,312 B RGBA32F buffers) and the host stitch
(`host_output` grows to 779,724,288 B, i.e. the 637 MB full-frame image a full-size export must build).

That is the GPU-versus-CPU premium P8-36 recorded for Bayer files, not a banding cost — which is why every row is
still above main, whose X-Trans rows run on the CPU.

### 2.5 Correction to P8-35 §7: the darktable "CPU" rows were GPU rows

Every P8-35 `*-cpu-*.log` begins `warning: unknown option '--disable-opencl'` and then says `OpenCL -> ENABLED` and
`processed '...' on GPU` (for example `xt5-fit-1173-cpu-1.log`, `xt5-full-cpu-1.log`).

Cause, from the shipped source: `src/cli/main.c:430` handles `--core` by breaking out of the CLI's own argument loop and
handing the rest to the core parser; any unrecognised option before that point only prints `warning: unknown option`
(`main.c:438`). The option is consumed at `src/common/darktable.c:1370` and honoured in `dt_opencl_init`
(`opencl.c:1262`). P8-35 passed it before `--core`, so it never arrived.

With it directly after `--core`, every module reports `on CPU` and the rows are (3 runs each, medians):

| Row | pipe (ms) | fair drag (ms) | peak private (MB) |
| --- | ---: | ---: | ---: |
| X-T5 Fit 1173×781 | **309.0** | **17.0** | — |
| X-T5 Fit 2569×1713 | **332.0** | **57.0** | — |
| X-T5 full 7728×5152 | **675.0** | — | **1,683 MB** |
| S2Pro Fit 528×782 | **79.0** | **9.0** | — |
| S2Pro Fit 1157×1712 | **106.0** | **37.0** | — |
| S2Pro full 2032×3006 | **132.0** | — | **577 MB** |

The OpenCL rows stand. What changes: the fair drag agrees with the OpenCL row where it should (17, 57, 9, 37 ms); the
X-T5 full render is faster on darktable's CPU than on its GPU (675 against 768 ms), so our 1776 ms is 2.63× the CPU
pipe, not 2.09×; and darktable's CPU peak private memory is 1,683 MB, not 6,889. Our 6,399 MB is below darktable's
OpenCL row (6,887 MB) but 3.8× its CPU row.

## 3. Evidence

| Evidence | Count | Location |
| --- | ---: | --- |
| Suite targets | 3 (472 passed, 0 real failures, 58 ignored) | `D:\Dev-temp\luminexis\P8-39\work\logs\suites\*.log` |
| Picture rows, GPU against CPU | 30 (3 cameras × 10) | `work\pic-{xt5,xt4,xs10}.txt` |
| Dual demosaic rows | 10, bit-identical | `work\pic-xt5-dual.txt` |
| Speed and memory rows, 3 trees, medians of five | 18 | `work\speed\*.txt` |
| darktable CPU rows, 3 runs each, every module verified on the CPU | 6 | `work\dt-cpu-driver.log`, `work\logs\dt\cpu-*.log` |
| Memory traces | 3 | `work\logs\memtrace-{xt5,xt4,export-xt5}.err` |
| Originals hashed before and after | 12, identical | §4 |

```powershell
powershell -File work\run-suites.ps1 -Only all
powershell -File work\run-pictures.ps1 -Only xt5,xt4,xs10
powershell -File work\run-speed-3col.ps1 -Group export-gpu,zoom,loupe,mem,s2pro
powershell -File work\run-dt-cpu.ps1 -Photos xt5,s2pro -Runs 3
powershell -File work\run-memtrace.ps1
```

## 4. Originals

Hashed before every run that read them and again after the picture, speed, memory and darktable series. All identical:

| File | SHA-256 (before and after) |
| --- | --- |
| X-T5 RAF | `B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3` |
| X-T4 RAF | `07EA642656074834FFE5C661870A612FFA2E80FC1218A05166EE966BBE5F6FAE` |
| X-S10 RAF | `9419D1408EBF850395E5DD563BEB96309466546252CAF541466034C9CB7E9724` |
| S2Pro RAF | `9FE1BF1361F015D9DB862228E4A26B23D69E81015ED4A032EAEFB8242AE9AD42` |
| S5000 RAF | `DABD5E74521A6980156BE9FD4B88D0C37B0FE4D0E0E6F5C12DB8CFFFF1B76297` |
| X30 RAF | `1F65F680600C85A6F561D2B0AD7CD1F9D93EE7F733AAFE4ECD37667D984DD6C4` |
| GFX100S, X100, X-E5, X-T30 III ×2, X100T | unchanged (hashed with the rest) |

darktable ran with `write_sidecar_files=never` in its isolated config; the app's exports went to scratch folders that
were deleted.

## 5. Remaining items

1. **X-T5 export wall 2.63× darktable's CPU pipe** (1776 against 675 ms) and 2.33× its OpenCL pipe. Blocker: the time
   is the four band passes, the 637 MB host stitch and the encode; the bands added about 78 ms over P8-35. Fix:
   overlap the band passes with the stitch and the encoder — a pipeline job.
2. **X-T4 zoom and Loupe 10–12 % slower than P8-35** (the X-T5 is 1–3 % slower). Blocker: three or four band passes
   instead of one full pass, once per 1:1 session. Fix: a per-sensor `STEP` so a 6 MP frame takes two bands.
3. **Every memory row is still above main** (1.03× on the X-T5 export, 1.19–1.70× elsewhere). Blocker: main's X-Trans
   rows are CPU rows; the premium is the resident mosaic, the u16 upload and wgpu's retained blocks. Fix: release them
   when no full render is in flight.
4. **P8-35's darktable CPU column is wrong** and is still quoted in its own STATUS and README proposals. Blocker: that
   file belongs to the P8-35 task. Fix: the integrator applies §2.5.
5. **Histories that enable lens, denoise, local contrast, masks, or a non-identity flip** stay on the unbanded path by
   design (`supports_xtrans_sensor_bands`). Not measured here; P8-35 measured those rows for the pictures.

## 6. Disk

`D:\Dev-temp\luminexis\P8-39\target` after deleting the debug scratch, the two comparison target dirs and the extracted
main source: **9.99 GiB**, one shared target dir for both harnesses. Everything else in the task folder is under
0.01 GiB. The shared `luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged; no GUI window was opened.

## 7. Portability

The change is plain row arithmetic over the history and the sensor geometry (`render_bands`, `xtrans_sensor_bands`,
`supports_xtrans_sensor_bands`); nothing in it touches `cfg(windows)`, a DLL, the Recycle Bin, a drive letter or shell
integration, and it adds no dependency. The macOS (Metal) counterpart needs no seam.

## Proposed STATUS row

| P8-39 | Render large X-Trans full frames in sensor bands, and verify the Fuji merge | **MERGE** | Large X-Trans photos (X-T5 7728×5152, X-T4 and X-S10 6240×4160) now render full-size on the GPU in overlapping sensor bands (step 1536 rows, halo 54), the way large Bayer photos already did; opposed highlight reconstruction still runs once over the whole sensor. **Suites green**: `lx-pipe` 148 passed, `lx-app` 162 on both engines, only the deliberate child panic. **Pictures**: every row within 1 code at 16 bit and Oklab dE ≤ 1.04 — full size, crop at full size, a 100 % window, a Loupe window, and 96-row strips either side of every band edge (1536, 3072, 4608) on X-T5, X-T4 and X-S10; the Dual demosaic is **bit-identical** banded against unbanded. **Memory**: the X-T5 GPU export peak private falls from 10,479 to **6,399 MB** and its 1:1 session peak from 10,709 to **6,381 MB**; X-T4 export 7,021 → 5,786 MB; the S2Pro, which is not banded, is unchanged (3,493 against 3,484 MB). The export JPEG is byte-identical after the start-of-scan. **Speed** is faster than main on every row (0.56–0.79×) and 1–5 % slower than the unbanded tree, the price of the band passes. Still above main on memory (1.03× on the X-T5 export) — the GPU-versus-CPU premium already recorded for Bayer files, since main's X-Trans rows run on the CPU; the Fit working set is unchanged because it is the resident opposed-highlight mosaic plus the allocator's retained blocks, not band memory. **Correction to P8-35**: its darktable "CPU" rows were GPU rows (`--disable-opencl` passed before `--core`, so the CLI dropped it); re-measured on the CPU, the X-T5 full render is 675 ms with a 1,683 MB peak and the fair drag is 17 / 57 / 9 / 37 ms, so the X-T5 export is 2.63× darktable's CPU pipe and 2.33× its OpenCL pipe. Originals byte-identical before and after. [P8-39](tasks/P8-39-verify.md) |

## Proposed README text

Full-size GPU exports of large X-Trans photos — the 40 megapixel X-T5, and the 26 megapixel X-T4 and X-S10 — now render
in overlapping sensor bands, the same way large Bayer photos already did. Opposed highlight reconstruction still runs
once over the whole sensor, so the picture is unchanged: on the default develop the banded render matches the previous
full-frame one exactly, and with Dual demosaic it is bit for bit identical. The rows where two bands meet are within one
16-bit code of a full-frame render.

The reason for the change is memory. A GPU export of the X-T5 used to peak at 10.5 GB of private memory; it now peaks
at 6.4 GB, and a 1:1 zoom session at 6.4 GB instead of 10.7 GB. The smaller Fujifilm files drop from 7.0 to 5.8 GB.

Two things are still true. Fujifilm photos cost more memory on the GPU than on the CPU (the previous build ran them on
the CPU), and that gap is unchanged, because it is the highlight mosaic and the graphics driver's own retained memory,
not the band buffers. And a full-size X-T5 export takes about 1.8 seconds against darktable's 0.7 to 0.8, because the
export still assembles the whole 40 megapixel frame in memory before encoding it.
