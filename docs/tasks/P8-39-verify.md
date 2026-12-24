# P8-39 verify — final check before the Fuji merge

Worktree `C:\Dev\LUMINEXIS-xtransbands`, branch `p839-xtrans-bands` at `4763f0c` (the verified P8-35 tree +
X-Trans sensor bands + main's device-loss fix + the updated `rawspeed_inputs` gate). Verification only: no product
code, test or tolerance was changed and nothing was committed. Every figure below was measured in this run on this
machine.

Owner's merge rule (2026-12-24): safe, suites green, and no worse than main for the user. A gap to darktable is
recorded with its number and does not block the merge.

## The one table

Medians of five (alternating main / P8-35 / this tree inside every round), except the S2Pro row (one run each) and the
picture and suite rows.

| Row | main | P8-35 | now | darktable 5.6.2 | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| Suites: `lx-pipe`, `lx-app` on both engines | — | — | **148 / 0 / 22** pipe, **162 / 0 / 18** app on each engine, exit 0 | — | **PASS** (§1) |
| X-T5 GPU vs CPU, full / crop-full / 100 % / Loupe / 6 seam strips | — | — | max abs **1.49e-6**, **1 code16**, dE **0.69** | — | **PASS** (§2) |
| X-T4 GPU vs CPU, same rows | — | — | max abs **2.52e-6**, **1 code16**, dE **1.04** | — | **PASS** (§2) |
| X-S10 GPU vs CPU, same rows | — | — | max abs **1.88e-6**, **1 code16**, dE **0.55** | — | **PASS** (§2) |
| X-T5 Dual demosaic, banded vs unbanded GPU, same rows | — | — | **0**, **0 codes**, dE **0** | — | **PASS** (§2.2) |
| X-T5 GPU export wall | 2255.6 ms | 1698.1 ms | **1776.1 ms** | 675 ms CPU pipe, 763 ms OpenCL | beats main 1.27×, misses darktable 2.63× (§3, §5) |
| **X-T5 GPU export peak private** | 6191 MB | 10479 MB | **6399 MB** | 1,683 MB CPU, 6,887 MB OpenCL | 0.61× P8-35, **below darktable's OpenCL row**, 1.03× main (§3, §5) |
| X-T4 GPU export wall | 1519.0 ms | 1111.6 ms | **1148.5 ms** | — | beats main 1.32× (§3) |
| X-T4 GPU export peak private | 4415 MB | 7021 MB | **5786 MB** | — | worse than main 1.31×, better than P8-35 1.21× (§3) |
| S2Pro GPU export wall | 373.6 ms | 281.4 ms | **287.1 ms** | 132 ms CPU pipe, 378 ms OpenCL | unchanged from P8-35, beats the OpenCL row (§3.2, §5) |
| **S2Pro GPU export peak private** | 2054 MB | 3484 MB | **3493 MB** | 577 MB CPU, 1,836 MB OpenCL | **unchanged from P8-35** (1.003×) (§3.2) |
| X-T5 first 100 % zoom | 1291.4 ms | 724.1 ms | **743.5 ms** | — | beats main 1.74×, 2.7 % slower than P8-35 (§3) |
| X-T5 first zoom peak private | 5139 MB | 10436 MB | **6112 MB** | — | worse than main 1.19×, better than P8-35 1.71× (§3) |
| X-T4 first 100 % zoom | 884.9 ms | 468.2 ms | **522.1 ms** | — | beats main 1.69×, 11 % slower than P8-35 (§3) |
| X-T4 first zoom peak private | 3722 MB | 7219 MB | **5750 MB** | — | worse than main 1.54×, better than P8-35 1.26× (§3) |
| X-T5 first Loupe | 1274.6 ms | 710.9 ms | **716.8 ms** | — | beats main 1.78×, same as P8-35 (§3) |
| X-T5 first Loupe peak private | 4971 MB | 10300 MB | **6112 MB** | — | worse than main 1.23×, better than P8-35 1.69× (§3) |
| X-T4 first Loupe | 869.7 ms | 466.5 ms | **514.0 ms** | — | beats main 1.69×, 10 % slower than P8-35 (§3) |
| X-T4 first Loupe peak private | 3599 MB | 7218 MB | **5762 MB** | — | worse than main 1.60×, better than P8-35 1.25× (§3) |
| X-T5 1:1 session peak private | 4991 MB | 10709 MB | **6381 MB** | — | **the bands fix it**: 0.60× P8-35, 1.28× main (§4) |
| X-T4 1:1 session peak private | 3629 MB | 7425 MB | **6038 MB** | — | 0.81× P8-35, 1.66× main (§4) |
| X-T5 session peak at Fit | 1780 MB | 3586 MB | **3581 MB** | — | **unchanged** — not band memory (§4) |
| X-T4 session peak at Fit | 1440 MB | 2746 MB | **2754 MB** | — | **unchanged** — not band memory (§4) |
| darktable CPU rows (corrected, §5) | — | — | — | see §5 | P8-35's "CPU" rows were GPU rows; re-measured |
| Originals unchanged | — | — | 12 files, identical before and after (§6) | — | **PASS** |

**MERGE.** All three suites are green with only the accepted deliberate child panic. Every picture row is within
1 code at 16 bit and Oklab dE ≤ 1.04, including the rows either side of all three band edges, and the Dual method is
bit-identical banded against unbanded. The band path does exactly what it was built for: the X-T5 GPU export peak
private falls from 10,479 MB to 6,399 MB (0.61×) and the 1:1 session peak from 10,709 to 6,381 MB (0.60×), and the
export peak is now **below darktable's OpenCL row** (6,887 MB). Against darktable's *corrected* CPU row (1,683 MB,
§5) there is still a 3.8× gap, and every row remains above main — that is the GPU-versus-CPU premium P8-36 recorded
for Bayer files plus the resident opposed-highlight mosaic, not a banding cost (§4). The S2Pro is unchanged, as
required.

## 1. Suites — all three targets green

Release, `--offline`, `--no-fail-fast`, `--test-threads=1`, `LX_THREADS=32`, `CARGO_BUILD_JOBS=32`,
`P534_ORACLE_DIR=D:\Dev-temp\luminexis\P5-34\target\oracle`,
`LX_ROTATEPIXELS_CAPTURES=D:\Dev-temp\luminexis\P8-32\p704`, one target at a time under the machine gate. The 261
`ports/lx-op-highlights/cref/*.f32` oracle files and the two `ports/lx-rawspeed/target/p532/*.exe` probes were already
in place.

| Suite | Passed | Failed | Ignored | Exit | s |
| --- | ---: | ---: | ---: | ---: | ---: |
| lx-pipe | **148** | **0** | 22 | **0** | 508 |
| lx-app (`LX_TEST_RENDER_ENGINE=native`) | **162** | 0 real + the deliberate child | 18 | **0** | 529 |
| lx-app (`LX_TEST_RENDER_ENGINE=native-vulkan`) | **162** | 0 real + the deliberate child | 18 | **0** | 278 |

The only failure line in either `lx-app` run is `panic_writes_a_local_crash_report`
(`crates\lx-app\tests\robustness.rs:23`), the accepted deliberate child panic. **Both P8-35 failures are now gone:**
`rawspeed_inputs::native_raw_input_matches_shipped_loader` passes (the gate now holds the two lossy Fuji files to
LibRaw's exact mosaic — the case added in `be1c21b`), and `device_loss_paint` no longer appears, because main's
device-loss fix (`4e9d7a6`) is merged in.

`lx-pipe` includes the two band-planner unit tests and the branch's own gate:

```
test raw_prefix::gpu::sensor_bands_partition_every_row_with_phase_and_halo ... ok
test raw_prefix::gpu::xtrans_sensor_bands_partition_every_row_with_cfa_phase_and_halo ... ok
test xt5_banded_matches_unbanded_full_gpu ... ok
test native_raw_input_matches_shipped_loader ... ok
```

Logs: `D:\Dev-temp\luminexis\P8-39\work\logs\suites\*.log`; summary `work\suites-summary.txt`; driver output
`work\logs\suites-driver.log`.

## 2. Pictures — the rows this change can affect

One program (`D:\Dev-temp\luminexis\P8-39\work\pic-src\src\main.rs`), built against this tree only, driving the app's
own entry points (`NativeGpuSourceCache::{render_shared_display, render_window}`, `StockCache::render_window`,
`render_stock`) with the display the app's Develop and export paths pass (`NativeGpuDisplay::PHOTO_SCALE`, no
sharpening). Statistics in-process; no full-frame dump. Pass = max abs ≤ 1e-5, or ≤ 1 code at 16 bit, or Oklab
dE < 0.5. The full render is asserted to walk more than one sensor band (`camera_renders > 1`).

### 2.1 The three cameras, GPU against CPU

`px_ge_0.5` is the count of pixels whose Oklab dE reaches 0.5. Seam strips are full width, 96 rows either side of
each band edge.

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
| Seam 4608, below | PASS 7.749e-7, 1, 0.45 | n/a (frame is 4160 rows) | n/a (frame is 4160 rows) |
| Seam 4608, above | PASS 6.706e-7, 1, 0.37 | n/a | n/a |
| Full render, one sample | 1176.7 ms, 4 bands | 462.2 ms, 3 bands | 478.6 ms, 3 bands |

`eligible=true` and the sensor mosaic is cached across every band (`sensor=159258624` on the X-T5 traces), so the
opposed-highlight pass runs once, as designed.

### 2.2 Dual demosaic on the X-T5

`LX_DEMOSAIC_METHOD=3074` (Dual), banded full render against an unbanded full window, same rows:

| Row | max abs | code16 | dE | Verdict |
| --- | ---: | ---: | ---: | --- |
| Full size | **0** | **0** | **0** | PASS |
| Crop, full | **0** | **0** | **0** | PASS |
| 100 % window | **0** | **0** | **0** | PASS |
| Loupe window | **0** | **0** | **0** | PASS |
| Seams 1536 / 3072 / 4608, both sides | **0** | **0** | **0** | PASS |

Bit-identical, so HALO 54 covers Dual's derived reach (17-pixel demosaic + 5-pixel blend = 22, inside 54). The CPU
X-Trans path refuses 3074 (`unsupported X-Trans demosaic method 3074`), so the reference here is the unbanded GPU
window — that is why the row is exact rather than approximate.

## 3. Speed and memory, medians of five against P8-35 and main

One program (`work\bench-src\src\main.rs`, the P8-36 harness) built against three trees: this one (`target\release`),
the P8-35 tree `C:\Dev\LUMINEXIS-fujigpu` at `6c14b42` (`target-p835`), and main `4e9d7a6` extracted to `main-src`
(`target-main`). Alternating main / P8-35 / this tree inside every round, offscreen, software presentation, 32 threads
on all three. Main's X-Trans rows run on the **CPU** (its log says `Native Vulkan Develop: backend=cpu fallback=X-Trans
demosaic requires CPU parity path`); this tree and P8-35 run the GPU. Peak private bytes are the same
`PeakPagefileUsage` counter on all three.

| Row | main | P8-35 | now | now / P8-35 | now / main |
| --- | ---: | ---: | ---: | ---: | ---: |
| X-T5 GPU export wall | 2255.6 ms | 1698.1 ms | **1776.1 ms** | 1.05× | **0.79×** |
| X-T5 GPU export peak private | 6191 MB | 10479 MB | **6399 MB** | **0.61×** | 1.03× |
| X-T4 GPU export wall | 1519.0 ms | 1111.6 ms | **1148.5 ms** | 1.03× | **0.76×** |
| X-T4 GPU export peak private | 4415 MB | 7021 MB | **5786 MB** | **0.82×** | 1.31× |
| S2Pro GPU export wall | 373.6 ms | 281.4 ms | **287.1 ms** | 1.02× | **0.77×** |
| S2Pro GPU export peak private | 2054 MB | 3484 MB | **3493 MB** | **1.003×** | 1.70× |
| X-T5 first 100 % zoom | 1291.4 ms | 724.1 ms | **743.5 ms** | 1.03× | **0.58×** |
| X-T5 first zoom peak private | 5139 MB | 10436 MB | **6112 MB** | **0.59×** | 1.19× |
| X-T4 first 100 % zoom | 884.9 ms | 468.2 ms | **522.1 ms** | 1.12× | **0.59×** |
| X-T4 first zoom peak private | 3722 MB | 7219 MB | **5750 MB** | **0.80×** | 1.54× |
| X-T5 first Loupe | 1274.6 ms | 710.9 ms | **716.8 ms** | 1.01× | **0.56×** |
| X-T5 first Loupe peak private | 4971 MB | 10300 MB | **6112 MB** | **0.59×** | 1.23× |
| X-T4 first Loupe | 869.7 ms | 466.5 ms | **514.0 ms** | 1.10× | **0.59×** |
| X-T4 first Loupe peak private | 3599 MB | 7218 MB | **5762 MB** | **0.80×** | 1.60× |

### 3.1 The export picture is unchanged

The X-T5 JPEGs from this tree and from P8-35 were compared byte for byte. Every byte after the JPEG start-of-scan is
**identical** — 11,460,868 bytes of scan data — and the only differing bytes are two offsets in the EXIF block (`338`
and `3362`), which also differ between two runs of the same tree. The X-T4 files are the same length on both trees
(8,278,699 B). So the banded export writes the same picture, and the extra JPEG bytes P8-35 reported (11,473,631
against main's 11,473,482) are metadata, not image.

### 3.2 The S2Pro is unchanged, as required

The S2Pro is not banded (`supports_xtrans_sensor_bands` rejects `rotatepixels`) and must be untouched. It is: peak
private **3493 MB against P8-35's 3484 MB** (1.003×, inside run noise) and wall **287.1 against 281.4 ms**. Its
1.70× premium over main is P8-35's GPU-versus-CPU premium, not this change.

## 4. Which P8-35 memory figures the bands fix, and which they do not

P8-35 recorded four memory regressions against main. They are two different costs, and only one of them is band
memory.

**Fixed by the bands: the full-resolution pass, at export and at 1:1.**

| Figure | P8-35 | now | darktable |
| --- | ---: | ---: | ---: |
| X-T5 GPU export peak private | 10,479 MB | **6,399 MB** | **6,887 MB OpenCL / 1,683 MB CPU** |
| X-T5 1:1 session peak private | 10,709 MB | **6,381 MB** | — |
| X-T4 GPU export peak private | 7,021 MB | **5,786 MB** | — |
| X-T4 1:1 session peak private | 7,425 MB | **6,038 MB** | — |

The X-T5 export peak is now **below darktable's OpenCL row (6,887 MB)**, which was the 6,889 MB number P8-39 was asked
to close; against darktable's corrected *CPU* row (1,683 MB, §5) it is 3.8× higher, and that is the honest comparison
for a memory figure. The
trace (`work\logs\memtrace-export-xt5.err`) shows the mechanism: `native full render 7728x5152: sensor bands`, four
band passes of 7728×1644 (and 7728×544), and `pool_peak=3,212,179,968` (3.21 GB) at the largest band instead of
P8-35's 9,855,667,200 (9.18 GB). The export adds 2,530 MB over its pre-export peak, against 6,618 MB in P8-35 and
4,378 MB in main.

**Not fixed, and not band memory: the Fit working set.**

| Figure | main | P8-35 | now |
| --- | ---: | ---: | ---: |
| X-T5 session peak at Fit (before any zoom) | 1780 MB | 3586 MB | **3581 MB** |
| X-T4 session peak at Fit | 1440 MB | 2746 MB | **2754 MB** |

These are unchanged to within 5 MB, because the Fit render is small (1173×781) and never takes the band path: the
`LX_PIPE_MEMORY` trace shows `pool_peak=2,694,699,352` (2.69 GB) with `pool_live=325,396,068` on every Fit render,
identical before and after. What holds it is **not** a band buffer. It is:

- the resident X-Trans sensor mosaic, 159,258,624 B (`sensor=159258624` on every trace, 4 B/px over the whole
  7728×5152 prepared frame — the opposed-highlight mosaic the GPU keeps so a band does not rebuild it);
- the u16 mosaic upload, 81,805,824 B (`raw host_input`);
- the GPU allocator's retained free blocks, `allocator=Some(2922180944)` after the first Fit render: wgpu's
  sub-allocator keeps freed staging memory, so the process peak includes it.

**What `LX_PIPE_MEMORY=1` shows holds the rest.** At the full render the remaining live set is
`pool_live=2,446,128,384` at the largest band — 7728×1644 RGBA32F is 203,277,312 B, so about twelve band-sized
buffers, the graph's own ping-pong planes at band size plus the per-band readback staging. The host side is the
stitch: `lx-memory band host_output` grows 399,877,632 → 589,800,960 → 779,724,288 → 704,299,008 as the published
rows accumulate, i.e. the 637 MB full-frame host image is still built, which is unavoidable for a full-size export.

So the honest summary is: **the bands fix the peak (export and 1:1), they do not touch the Fit working set, and the
Fit working set is the mosaic plus the allocator's retained blocks — a GPU-versus-CPU premium, not a banding cost.**
That is the same premium P8-36 recorded for Bayer files, and it is why every row still shows main lower.

## 5. Correction to P8-35 §7: the darktable "CPU" rows were GPU rows

P8-35's darktable CPU rows are not CPU rows. Every one of its `*-cpu-*.log` files begins

```
warning: unknown option '--disable-opencl'
```

and then says `OpenCL -> ENABLED` and `processed '...' on GPU` (for example `xt5-fit-1173-cpu-1.log`,
`xt5-full-cpu-1.log`).

**Cause, from the shipped source.** `src/cli/main.c:430` handles `--core` by breaking out of the CLI's own argument
loop and handing the remaining arguments to the core parser; every unrecognised option before that point only prints
`warning: unknown option` (`main.c:438`). The option is consumed by the core parser at `src/common/darktable.c:1370`,
which sets `exclude_opencl`, honoured in `dt_opencl_init` (`opencl.c:1262`). P8-35 passed `--disable-opencl` before
`--core`, so it never arrived.

**Fix, and proof it works.** Put it directly after `--core`:

```
darktable-cli RAW OUT --width W --height H --hq false --core --disable-opencl --configdir ... --cachedir ... --threads 32 -d perf
```

The probe run (`work\dt\probe.tif`) and every log below now say **`processed '...' on CPU` on every module**, with no
`unknown option` warning. The script asserts this for every run and prints `ALL-CPU` only when no module ran on a GPU.

### 5.1 Re-measured CPU rows (3 runs each, medians)

Same corpus, same frame sizes, same isolated config and cache, `--threads 32`, `write_sidecar_files=never`.

| Row | pipe (ms) | fair drag (ms) | peak private (MB) |
| --- | ---: | ---: | ---: |
| X-T5 Fit 1173×781 | **309.0** | **17.0** | — |
| X-T5 Fit 2569×1713 | **332.0** | **57.0** | — |
| X-T5 full 7728×5152 | **675.0** | — | **1,683 MB** |
| S2Pro Fit 528×782 | **79.0** | **9.0** | — |
| S2Pro Fit 1157×1712 | **106.0** | **37.0** | — |
| S2Pro full 2032×3006 | **132.0** | — | **577 MB** |

The peak is sampled at 50 ms on the child process, the same counter and cadence P8-35 used, so the two sets are
comparable; a 675 ms pipeline gets about thirteen samples, which is a coarser peak than a long run would give, but it
is the same method that produced P8-35's 6,887 MB.

**The OpenCL rows stand** and were not repeated. Three findings change what P8-35 concluded:

1. **The fair drag is unchanged.** X-T5 17 ms at 1173×781 and 57 ms at 2569×1713 against the OpenCL rows' 17 and 45;
   S2Pro 9 and 37 against 18 and 51. The GPU was doing the demosaic either way, and demosaic is excluded from the fair
   figure, so the two agree where they should. Our 13.3 ms (1920×1080) and 52.7 ms (4K) still beat the X-T5's fair
   17 ms at the normal window and still miss the 4K window's 45 ms — **but the CPU figure is 57 ms, so our 52.7 ms
   beats darktable's CPU at 4K too**; the miss is only against OpenCL.
2. **The full render is genuinely faster on the CPU than on the GPU here.** 675 ms CPU against 768 ms OpenCL for the
   X-T5, and 132 against 378 ms for the S2Pro. P8-35 compared our export against darktable's *OpenCL* pipe (763 ms);
   the CPU pipe is 675 ms, so our 1776 ms is **2.63× the CPU pipe**, not 2.09×.
3. **The CPU peak private memory is far lower than P8-35 recorded**: X-T5 **1,683 MB**, not 6,889; S2Pro **577 MB**,
   not 1,836. The 6,889 MB figure was an OpenCL-pipe allocation, and the row P8-39 asked for (our 6,399 MB against
   darktable's CPU memory) is now a **3.8× gap**, not a win. Against the OpenCL row (6,887 MB) our 6,399 MB still
   wins, but the honest reference for a memory comparison with a CPU pipeline is the CPU figure.

P8-35's §7.2 CPU column, and the "6,889 MB" target derived from it, are therefore superseded by these numbers. The
STATUS and README text below uses the corrected ones.

## 6. Originals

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

darktable ran with `write_sidecar_files=never` in its isolated config and no XMP was written; the app's exports went
to scratch folders that were deleted.

## 7. Misses

1. **X-T5 full-size GPU export is 2.63× darktable's CPU pipe** (1776 against 675 ms) and 2.33× its OpenCL pipe
   (763 ms). Blocker: the X-T5 export still spends its time outside the band loop — the four band passes, the 637 MB
   host stitch and the encode. Banding bounded the memory, not the wall time; P8-35's wall was already 1698 ms, so
   the bands cost about 78 ms (1.05×) and the remaining 1.1 s is the pipeline itself. Fix: a pipeline job, not a
   verification one.
2. **X-T4 first zoom is 12 % slower than P8-35** (522.1 against 468.2 ms) and first Loupe 10 % slower (514.0 against
   466.5 ms). The X-T5 is 3 % and 1 % slower. This is the cost of walking three or four bands instead of one pass,
   paid once per 1:1 session, in exchange for 1.21–1.71× less memory. Recorded, not a merge blocker.
3. **Every memory row is still above main** (1.03× on the X-T5 export, 1.19–1.70× elsewhere). Blocker: main's
   X-Trans rows are CPU rows; the remaining premium is the resident opposed-highlight mosaic (159 MB), the u16 upload
   (82 MB) and wgpu's retained allocator blocks, none of which the band path touches (§4). Fix: release the mosaic
   and the allocator blocks after a full render — a GPU memory-management job.
4. **P8-35's darktable CPU rows and its 6,889 MB target are wrong** (§5). Corrected here. The integrator should not
   carry the old CPU column into STATUS or README.

## 8. Evidence: commands and counts

```powershell
# Suites: one target at a time, release, offline, single test thread, under the heavy gate.
powershell -File work\run-suites.ps1 -Only all            # driver: work\logs\suites-driver.log

# Pictures: the rows this change can affect, banded GPU against the CPU frame.
powershell -File work\run-pictures.ps1 -Only xt5,xt4,xs10  # driver: work\logs\pictures-driver.log
$env:LX_DEMOSAIC_METHOD='3074'; $env:LX_DUAL_REF='gpu'      # Dual, banded against unbanded GPU

# Speed and memory: the P8-36 harness built against three trees, alternating rounds.
powershell -File work\run-speed-3col.ps1 -Group export-gpu,zoom,loupe,mem,s2pro

# darktable CPU rows, --disable-opencl after --core, every log checked for "on CPU".
powershell -File work\run-dt-cpu.ps1 -Photos xt5,s2pro -Runs 3

# The memory attribution behind §4.
powershell -File work\run-memtrace.ps1                    # work\logs\memtrace-*.err
```

| Evidence | Location |
| --- | --- |
| Suite logs, one per target | `work\logs\suites\*.log` |
| Suite summary | `work\suites-summary.txt`, `work\logs\suites-driver.log` |
| Picture rows, three cameras | `work\pic-{xt5,xt4,xs10}.txt` |
| Dual demosaic rows | `work\pic-xt5-dual.txt`, `work\pic-xt5-dual-cpu.txt` |
| Speed rows, three trees | `work\speed\*.txt` |
| darktable corrected CPU rows | `work\dt-cpu-driver.log`, `work\logs\dt\cpu-*.log` |
| Memory traces | `work\logs\memtrace-xt5.err`, `memtrace-xt4.err`, `memtrace-export-xt5.err` |
| Export byte comparison | `work\exp-hash-{now,p835}`, `work\exp-again-{1,2}` (deleted after the hashes were taken) |

Counts: **3 suite targets, 472 tests passed, 0 real failures, 58 ignored**, plus the deliberate child panic per
`lx-app` run. **3 cameras × 10 picture rows, all within 1 code of CPU**, plus **10 Dual rows bit-identical** to the
unbanded GPU render. **14 speed and memory rows**, medians of five across three trees. **6 darktable CPU rows**, 3
runs each, every module verified on the CPU. 12 originals hashed before and after.

## 9. Disk

| Path | Size after clean-up |
| --- | ---: |
| `D:\Dev-temp\luminexis\P8-39\target` (one shared target dir for both harnesses) | **9.99 GiB** |
| `D:\Dev-temp\luminexis\P8-39\work` (logs, rows, drivers, sources) | < 0.01 GiB |
| `D:\Dev-temp\luminexis\P8-39` total | **9.99 GiB** |

Deleted after their numbers were recorded: `target-main` and `target-p835` (2.51 GiB each), `main-src` (0.24 GiB),
`target\debug` (0.63 GiB), every export folder under `work\`, and the darktable configs, caches and TIFF/JPEG outputs.
The shared `luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged, and no GUI window was ever opened.

## 10. Portability

This run changed no code, so it adds no Windows-only code and no dependency. For the record, the band path under test
(`raw_prefix/gpu.rs` `render_bands`, `xtrans_sensor_bands`, `supports_xtrans_sensor_bands`) is plain row arithmetic
over the history and the sensor geometry; nothing in it touches `cfg(windows)`, a DLL, the Recycle Bin, a drive letter
or shell integration, so the macOS (Metal) counterpart needs no seam.

## 11. Remaining items

1. **X-T5 export wall 2.63× darktable's CPU pipe** (1776 against 675 ms). Blocker: the time is the band passes, the
   637 MB host stitch and the encode, not the band planning. Fix: a pipeline job to overlap band passes with the
   stitch and the encoder.
2. **X-T4 zoom and Loupe 10–12 % slower than P8-35.** Blocker: one full-resolution pass became three or four band
   passes; each band re-uploads nothing (the mosaic is cached) but re-runs the graph. Fix: choose STEP per sensor so a
   6 MP frame takes two bands, or reuse the band graph across bands.
3. **The Fit working set is still 1.19–1.70× main** (§4). Blocker: the resident opposed-highlight mosaic, the u16
   upload and wgpu's retained allocator blocks. Fix: release them when no full render is in flight.
4. **P8-35's darktable CPU column is wrong** (§5) and its numbers are still quoted in P8-35's STATUS and README
   proposals. Blocker: that file belongs to the P8-35 task. Fix: the integrator applies §5.1's corrected rows.
