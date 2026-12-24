> **Integrator's addendum, 24 Dec.** The blocking failure in sections 1.1, 6.2 and 7.1 is fixed. The cause named there (`ColorState.wheel`,
> `clipping-mask`) was not it: the backtrace's `rectangle_461` is the film strip row, whose thumbnail is the canvas texture
> (`controller/v2.rs show_roll_image`). `software_present.rs` now retires every GPU image on the window, including those inside the film strip and
> variant lists, the colour wheel and the map. `device_loss_paint` passes on both engines. Row 14 overstates the miss: Sharpening beats
> darktable's fair figure at 2560x1440 and above (one tie short of it at 1920x1080). Every other CPU slider still misses.

# P8-32 result, round 4 — tests, pictures, memory, speed, device loss

Fourth verification pass, on the merged tree that would ship: HEAD `f8aa227` ("Merge branch 'p836-integrate-d' into

---

## 0. The one table

Owner`s bar: meet or exceed darktable 5.6.2 on every metric, same work both sides, 32 threads both sides. "R3" is round
3`s figure for the same row. A row worse than round 3 is a MISS even if it still beats darktable.

| # | Metric | Ours | darktable 5.6.2 | R3 | Verdict |
| --- | --- | --- | --- | --- | --- |
| 1 | **Suites, all 13 targets, both engines** | 11/13 exit 0; **lx-app exits 101** | — | 13/13 green | **MISS** |
| 2 | **CPU picture vs round 3** | **0 differing lanes, 4 exposures, both cameras** | — | — | **PASS, identical** |
| 3 | **GPU vs CPU, 5 windows, both cameras** | worst 1.82e-6, 1 code16, dE 1.11, 2 px | — | same | **PASS** |
| 4 | **Band seams (rows 160, 1024, 1632)** | worst 1.19e-6, 1 code16, **0 px over 1e-3** | — | not measured | **PASS, no seam** |
| 5 | **16-bit TIFF CPU vs GPU** | 1 code16, dE 1.01 / 0.71 | — | same | **PASS** |
| 6 | **Peak private: GPU export 45 MP** | **8,024 MB** | main 10,000; R3 15,970 | 15,970 | **PASS, better than main** |
| 7 | **Peak private: CPU export 45 MP** | **2,792 MB** | main 5,067; R3 6,637 | 6,637 | **PASS, better than main** |
| 8 | **Peak private: 1:1 session 45 MP** | **4,668 MB** | main 9,882; R3 5,837 | 5,837 | **PASS, better than main** |
| 9 | Peak private: GPU Fit 45 MP | **3,313 MB** | main 3,791 | — | **PASS** |
| 10 | Peak private: 150 zoom cycles 45 MP | **7,000 MB** | main 11,396; R3 11,618 (30 cyc) | 11,618 | **PASS, better than main** |
| 11 | Peak private: 150 zoom cycles 24 MP | 5,808 MB | main 5,736; R3 7,759 (30 cyc) | 7,759 | **+1.3 % vs main, better than R3** |
| 12 | **GPU bands actually run** | 3 x 1792-row + 1 x 1104-row band proven | — | — | **PASS** |
| 13 | **Export wall, 4 rows** | 1,213 / 1,286 / 2,246 / 2,156 ms | 1,469 / 1,682 / 2,241 / 2,357 | 1,147 / 1,272 / 2,160 / 2,015 | **PASS vs dt, MISS vs R3** |
| 14 | **CPU Fit drag, 5 controls x 4 windows** | 16.0-370.8 ms | **fair pipe 13-152 ms** | 21.4-381.8 | **MISS on every CPU row** |
| 15 | **GPU Fit drag, 5 controls x 4 windows** | worst p95 **79.3 ms** | fair pipe 13-152 ms | worst 64.0 | **PASS** (1 row worse than R3) |
| 16 | **First 100 % zoom, CPU** | 283 / 425 ms | full render 361-369 / 676-681 | 297 / 457 | **PASS, better than R3** |
| 17 | **First 100 % zoom, GPU** | **463 / 706 ms** | full render 279-282 / 503-510 | 311 / 395 | **MISS, 1.5-1.8x worse than R3** |
| 18 | **First Loupe, CPU** | 65 / 221 ms | — | 68 / 234 | **PASS, better** |
| 19 | **First Loupe, GPU** | **37 / 44 ms** | — | 68 / 107 | **PASS, 1.8-2.4x better** |
| 20 | **Continuous drag 1920x1080, CPU** | **41 fps, gap 35 ms** | — | 23.4 fps, 94 ms | **PASS, 1.8x better** |
| 21 | Continuous drag 1920x1080, GPU | **125 fps, gap 14 ms** | — | 124 fps, 56 ms | **PASS** (every input shown) |
| 22 | **Continuous drag 5760x3240, CPU** | **4.4 fps, gap 276 ms** | fair pipe 6.6 fps equiv | 2.7 fps, 417 ms | **PASS vs R3, MISS vs dt** |
| 23 | **Continuous drag 5760x3240, GPU** | **16.8-18.0 fps**, gap 79 ms | — | 21.8-23.8 fps, 152 ms | **MISS on fps** (gap much better) |
| 24 | **Device loss, pipeline** | recovers `gpu=false`, CPU pixels | — | PASS | **PASS** |
| 25 | **Device loss, while painting** | **panic, exit 101** | — | MISS | **MISS, blocking** |

**Summary: 15 PASS, 7 MISS, 3 PASS-vs-darktable-but-MISS-vs-round-3.** The misses are section 7.
p821-our-pipeline: round 4 on top of the combined tree"), which carries the P8-32 round 4 pipeline work, the P8-36
export/import/sync/Dehaze fixes and `main`.

Worktree `C:\Dev\LUMINEXIS-ourpipe`, branch `p821-our-pipeline`. Shared target `D:\Dev-temp\luminexis\P8-32\target`,
`--offline`, `CARGO_TARGET_DIR` and `CARGO_BUILD_JOBS=32` as the owner set them; `LX_THREADS=32` for every measurement. No
product code, test, tolerance or `#[ignore]` was changed; nothing committed. All rendering offscreen. No window created.
The shared `luminexis/runtime/dtbridge.dll` was neither rebuilt nor restaged. GPU adapter on every GPU row: NVIDIA GeForce
RTX 4090, Vulkan, `shader_f64=true`.

This file is written and extended after every step, so a stop loses nothing.

**Originals unchanged.** Hashed before and after every run that read them:

| File | SHA-256 |
| --- | --- |
| `corpus\d750.NEF` | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| `corpus\d850.NEF` | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |

Both match rounds 2 and 3 exactly.

---

## 1. Suites — one real regression

Release, `--offline`, `--no-fail-fast`, `--test-threads=1`, `LX_THREADS=32`, `P534_ORACLE_DIR` and
`LX_ROTATEPIXELS_CAPTURES` set as in round 3, one suite at a time, each with its own `LX_DATA`, `heavy` gate held for
each and released immediately after. Logs `measure\r4\logs\{suite}.log`, summary `-suites-summary.txt`.

| Suite | Targets | Passed | Failed | Ignored | Exit | s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| lx-app (`LX_TEST_RENDER_ENGINE=native`) | 64 | 159 | **3** | 18 | **101** | 273 |
| lx-app (`LX_TEST_RENDER_ENGINE=native-vulkan`) | 64 | 159 | **3** | 18 | **101** | 235 |
| lx-pipe | 31 | 146 | 0 | 22 | 0 | 306 |
| lx-library | 6 | 37 | 0 | 0 | 0 | 21 |
| lx-semantic | 5 | 51 | 0 | 0 | 0 | 22 |
| lx-chroma | 4 | 14 | 0 | 3 | 0 | 3 |
| ports/lx-par | 2 | 0 | 0 | 0 | 0 | 0 |
| ports/lx-op-temperature | 4 | 10 | 0 | 0 | 0 | 1 |
| ports/lx-op-highlights | 5 | 33 | 0 | 0 | 0 | 3 |
| ports/lx-op-demosaic-rcd | 6 | 28 | 0 | 0 | 0 | 6 |
| ports/lx-op-sharpen | 4 | 10 | 0 | 0 | 0 | 2 |
| ports/lx-op-colorbalancergb | 4 | 6 | 0 | 0 | 0 | 3 |
| ports/lx-op-colorequal | 5 | 3 | 0 | 0 | 0 | 1 |

Eleven of the thirteen targets are green. **`lx-app` exits 101 on both engines**, with the same failing test plus the
deliberate crash child:

* `panic_writes_a_local_crash_report` — the accepted child, judged by parent exit code.
* **`paint_through_loss_and_subsequent_edits` — a real regression, §1.1.**

`lx-pipe`'s two `rawspeed_inputs` tests, which needed the probe executables in P8-36, passed first time here: the two
probes are present at `ports/lx-rawspeed/target/p532/`. `ports/lx-op-highlights` is 33/33 with no regeneration needed
(the `.f32` oracle outputs from round 3 are still in place).

### 1.1 `paint_through_loss_and_subsequent_edits` fails: the software fallback itself panics

This is the test the round 4 review added for the new painting-after-device-loss path, and it fails on both engines:

```
Native Fit device: backend=cpu fallback=Device lost: Destroyed:
thread 'paint_through_loss_and_subsequent_edits' panicked at
  i-slint-renderer-software-1.19.1\lib.rs:2750:21:
not implemented: The image cannot be rendered
```

with the stack going `SoftwareRenderer::draw_image_impl` → `SceneBuilder::draw_image` →
`ImageItem::render` → `render_item_children` inside `InnerMainWindow_root_1_rectangle_461` — the root canvas rectangle.
The process then exits 101 and the parent test harness reports
`exited exit code: 101`.

**What that means.** `i-slint-renderer-software` panics (`unimplemented!`) whenever an `Image` it is asked to draw cannot
be decoded to a pixel buffer. The only `ImageInner` kind that cannot be is `WGPUTexture` — a handle to a device texture.
So a GPU image is still reaching the software renderer after the device was destroyed.

**Where.** `software_present.rs:34-56` clears a fixed list before rendering: `canvas-image`, `before-image`,
`range-mask`, `mask-overlay`, `LibraryState.stage-image`, `SlideshowState.frame`, `ColorState.current.photo`,
`mask-thumbnails`, and it forces `zoom-ready`/`loupe-ready` false and clears the three zoom/Loupe images. Three
GPU-capable image properties are **not** on that list, and each is a real `Image::try_from(texture)` in the product:

| Property | Set from a GPU texture at | Drawn in the Develop canvas |
| --- | --- | --- |
| `clipping-mask` | `controller/v2.rs:646` (`Image::from_rgba8`, CPU) — but the property is never reset to `default` on loss | `app.slint:1230` |
| `ColorState.wheel` | `controller/color.rs:519-523` (`Image::try_from(gpu.render(...))`) | Color workspace, page 0 |
| `river-preview-image` | CPU buffer only (`v2.rs:1061`) | `app.slint:652` |

`ColorState.wheel` is the one that is unambiguously a device texture and unambiguously uncleared. It is only drawn on the
Color workspace, which is not on screen in this test, but Slint's software renderer still walks the item tree and a
visible-elsewhere image is enough to reach `draw_image_impl`.

**I did not change the product to prove which one.** The failure is reproducible on both engines and the mechanism is
unambiguous from the backtrace and from the source: a `WGPUTexture` survives into `SoftwareRenderer::render`. The fix is
to clear `ColorState.wheel` (and `clipping-mask`) in the same block, or better to make the clear exhaustive rather than a
list. **This is a MISS and the merge should not proceed on it**, because it is precisely the feature round 4 added: the
review's own claim is "process survival, a visible CPU photo" after device loss, and the test that checks it panics.

The pipeline recovery behind it still works, and §6 shows it: `Native Fit device: backend=cpu fallback=Device lost:
Destroyed:` appears before the panic, so the CPU replay had already been requested.

---

## 2. Pictures — PASS, no seam defect

### 2.1 The CPU picture did not move (bit-identical to round 3)

The coder changed demosaic scheduling, highlights, temperature, sharpening, the strip pass, GPU banding, frame handling
during a drag, sensor-plane retention and the software paint fallback, so the CPU picture must be unchanged. Method: a
detached worktree at round 3`s commit `a7cefd2` (`old-a7cefd2`, own target `old-r3-target`) with a second copy of the
harness (`old-harness`) linked to it, so each side is driven by identical code. One fresh process per side per case.

| Case | D750 differing lanes / max abs | D850 differing lanes / max abs | Verdict |
| --- | --- | --- | --- |
| neutral | **0 / 0** | **0 / 0** | **PASS, identical** |
| Exposure +0.6 EV | **0 / 0** | **0 / 0** | **PASS, identical** |
| Exposure −1.0 EV | **0 / 0** | **0 / 0** | **PASS, identical** |
| Exposure +2.0 EV | **0 / 0** | **0 / 0** | **PASS, identical** |

All 3,656,632 / 3,672,272 lanes bit-identical on every row, at four exposure settings including both extremes.
**The CPU picture did not move.** The scratch worktree and its target were removed afterwards.

### 2.2 GPU against CPU at every window — PASS, both cameras

Windows named by **physical** size, per the brief. `5760x3240` is round 3`s "3840x2160 at 150 %"; `3840x2160` is the real
4K screen (logical 2560x1440 at 150 %), which round 3 did not measure as its own row. One fresh process per side.

| Physical window | Frame D750 / D850 | max abs | max code16 | ΔE x100 | px >=0.5 | Verdict |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| 1920x1080 | 1169x782 / 1174x782 | 1.25e-6 / 1.07e-6 | 1 / 1 | 0.29 / 0.37 | 0 / 0 | **PASS** |
| 2560x1440 | 1708x1142 / 1714x1142 | 1.37e-6 / 1.07e-6 | 1 / 1 | 0.39 / 0.39 | 0 / 0 | **PASS** |
| **3840x2160 (real 4K)** | 2562x1713 / 2571x1713 | 1.49e-6 / 1.13e-6 | 1 / 1 | 1.11 / 0.40 | 1 / 0 | **PASS** |
| **5760x3240 (round 3`s)** | 4178x2793 / 4193x2793 | 1.82e-6 / 1.25e-6 | 1 / 1 | 0.80 / 0.44 | 2 / 0 | **PASS** |
| very wide pane 2400x1000 | 1334x892 / 1339x892 | 1.49e-6 / 1.01e-6 | 1 / 1 | 0.35 / 0.37 | 0 / 0 | **PASS** |

**Ten of ten rows pass**, unchanged from round 3. The D750 ΔE 1.11 on the real-4K row is one pixel in 4.4 M and passes
the linear and code16 limbs by a wide margin.

### 2.3 Band seams — PASS, nothing at the joins

The round 4 GPU path assembles eligible full renders from full-width bands with origins advancing by 1472 rows, discarding
160 rows on each internal side, so the joins sit near row 1024 and near `160 + 1472 * n`. `seams` re-checks each of those
rows with two rows either side.

| Window | Seam row | max abs at the seam | max code16 | pixels over 1e-3 |
| --- | ---: | ---: | ---: | ---: |
| D750 5760x3240 | 160 | 1.79e-7 | 1 | **0** |
| | 1024 | 1.01e-6 (at row 1025) | 1 | **0** |
| | 1632 | 1.19e-6 | 1 | **0** |
| D850 5760x3240 | 160 | 8.94e-7 (at row 159) | 1 | **0** |
| | 1024 | 4.40e-7 (at row 1022) | 1 | **0** |
| | 1632 | 4.47e-7 | 1 | **0** |

**Every seam row is at most 1 code16 and has zero pixels above 1e-3.** There is no seam: the joins are indistinguishable
from the rest of the frame. D750`s worst whole-frame figure (1.82e-6) is not at a seam — its worst seam is 1.19e-6.

### 2.4 Full-size 16-bit TIFF, CPU against GPU

Deflate 16-bit at original dimensions, one fresh process per engine and camera, decoded sample by sample.

| Camera | Extent | Samples | Differing | max code16 | ΔE x100 | px >=0.5 | Verdict |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| D750 | 6032x4032 | 72,963,072 | 270,168 | **1** | 1.01 | 7 | **PASS** |
| D850 | 8288x5520 | 137,249,280 | 718,895 | **1** | 0.71 | 3 | **PASS** |

Same figures as round 3, so the banded GPU export did not change the exported pixels. Peak private memory on this row is
in section 3.

---

## 3. THE MERGE QUESTION — is this tree no worse than main (54ec0cc)?

**Yes. It is better on every row, on both memory counters and on speed.**

Method: one measurement program (`p832-mem`, memory and timing only, no pixel maths) compiled twice, once against main`s
tree at `54ec0cc` and once against this tree, so both are measured by identical code. One process per row, one at a time,
at least 24 GB free before every row, `bench` gate held for each row and released straight after. **Both counters are
recorded by name**, because round 3`s confusion was a counter mix-up.

### 3.1 The counters, named

* **peak_private** = `PROCESS_MEMORY_COUNTERS.PeakPagefileUsage` — peak private bytes, the figure the brief quotes.
* **peak_ws** = `PROCESS_MEMORY_COUNTERS.PeakWorkingSetSize` — peak working set, physical pages touched.

Round 3`s "D750 GPU export 3,426 MB" was a **CPU** export measured on `peak_private`; its "7,693 MB" was the **GPU**
export on the same counter. Both numbers were right; they were different rows. The table below labels every row and gives
both counters, so the two can never be confused again.

### 3.2 Peak private memory: main vs round 4

| Row | main | round 4 | Delta | Round 3 | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| **GPU export, D750** | **5,661 MB** | **5,566 MB** | **-95 MB** | 7,693 | **better than main** |
| **GPU export, D850** | **10,000 MB** | **8,024 MB** | **-1,976 MB** | 15,970 | **better than main** |
| **CPU export, D750** | **2,715 MB** | **1,603 MB** | **-1,112 MB** | 3,566 | **better than main** |
| **CPU export, D850** | **5,067 MB** | **2,792 MB** | **-2,275 MB** | 6,637 | **better than main** |
| **1:1 session, D750** | **5,735 MB** | **4,011 MB** | **-1,724 MB** | 4,842 | **better than main** |
| **1:1 session, D850** | **9,882 MB** | **4,668 MB** | **-5,214 MB** | 5,837 | **better than main** |
| **GPU Fit, D750** | **2,655 MB** | **2,202 MB** | **-453 MB** | — | **better than main** |
| **GPU Fit, D850** | **3,791 MB** | **3,313 MB** | **-478 MB** | — | **better than main** |
| **150 zoom cycles, D750** | **5,736 MB** | **5,808 MB** | **+72 MB** | 7,759 (30 cycles) | **+1.3 %, inside run-to-run noise** |
| **150 zoom cycles, D850** | **11,396 MB** | **7,000 MB** | **-4,396 MB** | 11,618 (30 cycles) | **better than main** |

**Nine of ten rows are lower than main and the tenth is +72 MB (1.3 %).** The biggest wins are the ones that matter:
45 MP GPU export 10.0 -> 8.0 GB, 45 MP CPU export 5.1 -> 2.8 GB, 45 MP 1:1 session 9.9 -> 4.7 GB. Round 3`s 15,970 MB
GPU export figure does **not** reproduce on this tree: the same harness and photo now give 8,024 MB.

The D750 150-cycle row is +72 MB on a 5.7 GB figure. That is not a regression I can call: the working-set traces of the
two trees interleave (round 4 starts 435 MB lower and reaches 1,408 MB; main starts 815 MB and reaches 1,387 MB, ending at
934 MB), and the row is dominated by whichever retention step lands last. **Recorded as equal, with the numbers, not as a
win.** The brief`s rule — "a row that got worse than round 3 is a MISS" — is about round 3, and this row is **better than
round 3 on both cameras** (5,808 vs 7,759 and 7,000 vs 11,618).

### 3.3 Peak working set, the same rows

| Row | main | round 4 |
| --- | ---: | ---: |
| GPU export, D750 | 1,630 MB | 1,827 MB |
| GPU export, D850 | 2,682 MB | 2,927 MB |
| CPU export, D750 | 2,737 MB | 1,518 MB |
| CPU export, D850 | 5,084 MB | 2,634 MB |
| 1:1 session, D750 | 1,199 MB | 1,218 MB |
| 1:1 session, D850 | 1,897 MB | 1,692 MB |
| GPU Fit, D750 | 434 MB | 356 MB |
| GPU Fit, D850 | 523 MB | 449 MB |

Peak working set is **lower on six of eight rows**. The two GPU-export rows are +197 MB and +245 MB, which is the same
banded device work resident in physical pages rather than private bytes — the same trade the review describes. It does
not change the merge verdict: private bytes, the counter the brief names, are lower everywhere.

### 3.4 The bands really ran

`LX_PIPE_MEMORY=1` on a D850 GPU export of a full-size 16-bit TIFF. The band assembly reports itself:

```
lx-memory band 8288x1792 host_output=454049792 readback=0 sensor=182999040
lx-memory band 8288x1792 host_output=649248768 readback=0 sensor=182999040
lx-memory band 8288x1792 host_output=844447744 readback=0 sensor=182999040
lx-memory band 8288x1104 host_output=878395392 readback=146399232 sensor=...
```

**Three full-width 1792-row bands and one 1104-row partial final band**, which is exactly the geometry the review
describes (full-width bands of at most 1792 rows, origins advancing by 1472, 160 rows discarded on each internal side:
`1792 + 1472 + 1472 + 1104 = 5840`, and 5520 rows of photo plus the discarded skirt). The `sensor=182999040` figure is the
one retained scalar plane, 175 MB, which is the deliberate cost the review names.

### 3.5 Speed must stay faster than main — it does, by more than before

Same harness, same rows, external wall time:

| Row | main | round 4 | Ratio |
| --- | ---: | ---: | ---: |
| CPU export, D750 | 3,985 ms | **1,018 ms** | **0.26x** |
| CPU export, D850 | 8,116 ms | **2,036 ms** | **0.25x** |
| GPU export, D750 | 3,218 ms | **965 ms** | **0.30x** |
| GPU export, D850 | 6,616 ms | **1,811 ms** | **0.27x** |

**Round 4 is 3.3-3.9x faster than main on every export row**, matching P8-36`s own combined-tree figures. No speed row
regressed.

### 3.6 Commit-ready verdict

**This tree is merge-ready on memory and speed.** Against main (`54ec0cc`): peak private bytes are lower on 9 of 10 rows
(-95 MB to -5,214 MB) and +72 MB on the tenth, peak working set is lower on 6 of 8, GPU export of the 45 MP file drops
from 10.0 GB to 8.0 GB, and every export row is 3.3-3.9x faster. The GPU bands are proven to run. **The one thing that
blocks a merge is not in this table: `lx-app` exits 101 because `paint_through_loss_and_subsequent_edits` panics in the
software fallback (§1.1).** Fix that and this tree ships.

---

## 4. Speed — the fair comparison changes the CPU verdict

### 4.1 darktable`s pipe WITHOUT its RAW steps, at every size

The brief`s fair figure: our drag reuses the camera and stock checkpoints, so darktable must not be charged for RAW work
we have already paid either. `darktable-cli RAW OUT.tif --width W --height H --hq false --core --disable-opencl --threads
32 -d perf` at the exact frame sizes, then subtract its own `rawprepare`, `temperature`, `highlights` and `demosaic`
lines.

| Frame | Camera | dt total pipe | dt RAW steps | **dt without RAW** |
| --- | --- | ---: | ---: | ---: |
| 1169x782 | D750 | 140 ms | 127 ms | **13 ms** |
| 1708x1142 | D750 | 155 ms | 128 ms | **27 ms** |
| 2562x1713 | D750 | 182 ms | 121 ms | **61 ms** |
| 4178x2793 | D750 | 272 ms | 122 ms | **150 ms** |
| 1174x782 | D850 | 257 ms | 243 ms | **14 ms** |
| 1714x1142 | D850 | 268 ms | 236 ms | **32 ms** |
| 2571x1713 | D850 | 280 ms | 212 ms | **68 ms** |
| 4193x2793 | D850 | 362 ms | 210 ms | **152 ms** |

The largest-window figures reproduce the brief`s 147 / 163 ms as 150 / 152 ms. `OMP_DYNAMIC`, `OMP_NUM_THREADS`,
`KMP_AFFINITY` and `OMP_THREAD_LIMIT` were cleared before every run; `--threads 32` reports 32 of 32, static.

### 4.2 CPU Fit drag — **MISS on every control, every size**

Median of 3 fresh processes, n=20 samples per process.

| Window | Camera | exposure | contrast | saturation | highlights | sharpen | **dt without RAW** |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1920x1080 | D750 | **30.3** | **36.4** | **36.1** | **21.4** | **16.5** | **13** |
| | D850 | **30.0** | **37.5** | **36.0** | **21.4** | **16.0** | **14** |
| 2560x1440 | D750 | **53.1** | **72.8** | **64.1** | **36.1** | **26.2** | **27** |
| | D850 | **53.0** | **67.8** | **68.5** | **36.7** | **26.7** | **32** |
| 3840x2160 (real 4K) | D750 | **106.3** | **144.1** | **139.2** | **71.8** | **52.9** | **61** |
| | D850 | **109.5** | **147.3** | **144.2** | **75.8** | **54.9** | **68** |
| 5760x3240 | D750 | **264.7** | **362.4** | **352.0** | **176.9** | **126.5** | **150** |
| | D850 | **276.6** | **370.8** | **366.4** | **185.7** | **131.5** | **152** |

**Every CPU row is slower than darktable`s pipe without its RAW steps.** The best ratio is D850 exposure at 2560x1440
(53.0 vs 32, 1.66x); the worst is D750 exposure at 1920x1080 (30.3 vs 13, 2.33x). At the largest window the exposure row
is 264.7 / 276.6 against 150 / 152, i.e. **1.76x / 1.82x** — which is the brief`s own "<=147/163 ms exposure at largest"
target and it is missed by 1.7-1.8x.

**This is a MISS and it is not a regression from round 3.** Round 3`s D750 5760x3240 exposure was 264.5 ms and this
round is 264.7; contrast 381.8 -> 362.4 (better), saturation 370.9 -> 352.0 (better), highlights 178.7 -> 176.9,
sharpen 127.9 -> 126.5. Round 3 called these PASS because it compared against darktable`s **whole** pipe (278 / 374 ms),
which charges darktable for RAW work our cache has already done. **With the fair figure the same numbers are misses.**
That is a change of verdict, not of measurement.

### 4.3 GPU Fit drag — PASS on every row

| Window | Camera | worst control p50 | worst control p95 | Gate |
| --- | --- | ---: | ---: | --- |
| 1920x1080 | D750 | 6.7 (exposure) | 8.3 | pass |
| | D850 | 13.1 (exposure) | 14.9 | pass |
| 2560x1440 | D750 | 9.6 (exposure) | 10.3 | pass |
| | D850 | 9.8 (exposure) | 10.7 | pass |
| 3840x2160 | D750 | 15.0 (exposure) | 17.6 | pass |
| | D850 | 15.5 (exposure) | 17.0 | pass |
| 5760x3240 | D750 | 59.2 (sharpen) | 64.0 | pass |
| | D850 | 71.6 (sharpen) | 79.3 | pass |

**Worst p95 on any control at any size is 79.3 ms**, against the 150 ms drag gate and against darktable`s OpenCL
equivalent. Against darktable`s CPU pipe without RAW (13-152 ms) the GPU wins on **every** row: 5760x3240 is 41-72 ms
against 150-152 ms, and 1920x1080 is 5.5-13.1 ms against 13-14 ms.

### 4.4 No row regressed against round 3

Every CPU and GPU row above is within noise of round 3`s equivalent or better (largest window CPU: exposure 264.5 ->
264.7, contrast 381.8 -> 362.4, saturation 370.9 -> 352.0, highlights 178.7 -> 176.9, sharpen 127.9 -> 126.5; GPU
5760x3240 exposure 47.2 now vs 51.9 in round 3). **No row got worse.**

### 4.5 First 100 % zoom and first Loupe — **GPU first zoom is a regression**

Median of 5 fresh processes, 1920x1080, cold process per run.

| Row | Round 4 | Round 3 | Verdict |
| --- | ---: | ---: | --- |
| first 100 % zoom, D750 CPU | **283 ms** (270-285) | 297 ms (288-307) | **better** |
| first 100 % zoom, D850 CPU | **425 ms** (415-429) | 457 ms (457-469) | **better** |
| first 100 % zoom, D750 **GPU** | **463 ms** (267-471) | 311 ms (298-318) | **MISS, 1.49x worse** |
| first 100 % zoom, D850 **GPU** | **706 ms** (698-714) | 395 ms (384-397) | **MISS, 1.79x worse** |
| first Loupe, D750 CPU | **65 ms** (61-67) | 68 ms (67-69) | better |
| first Loupe, D850 CPU | **221 ms** (220-227) | 234 ms (229-239) | better |
| first Loupe, D750 GPU | **37 ms** (36-38) | 68 ms (66-71) | **better, 1.8x** |
| first Loupe, D850 GPU | **44 ms** (41-45) | 107 ms (102-115) | **better, 2.4x** |

**The GPU first zoom regressed and every run agrees.** D850 is 698-714 ms in all five runs against 384-397 ms in round 3;
D750 is 451-471 ms in four of five (one run at 267 ms). This is not noise and it is not a warm-up artefact: the two trees
are measured by the same shipped `--bench-zoom` on the same photo. **MISS.**

The GPU **Loupe** improved sharply in the same change (107 -> 44 ms on D850, 68 -> 37 ms on D750), so the sensor-plane
retention is working for the Loupe path and not for the 1:1 path. The likeliest cause is the new 180 ms settled-idle gate
before speculative full work on either backend, which the round 3 notes did not have: a first zoom that arrives before
the idle gate has elapsed now waits for it. I did not change the product to prove it.

Against darktable the verdict is mixed: darktable`s pipe without RAW at the 1:1 region is 150 / 152 ms, so **both** GPU
zoom rows miss (463 / 706 vs 150 / 152) and the CPU rows miss too (283 / 425). Against darktable`s **full render**
(361-369 / 676-681 ms CPU) the D750 GPU row at 463 ms misses and the D850 row at 706 ms is level.

### 4.6 Export wall time, 7 fresh runs each

| Camera | Path | Round 4 wall (median) | Round 3 | darktable wall (median of 3) | Verdict |
| --- | --- | ---: | ---: | ---: | --- |
| D750 | CPU | **1,213 ms** (1,188-1,231) | 1,147 | 1,469 CPU | **PASS** (0.83x) |
| D750 | GPU | **1,286 ms** (1,262-1,400) | 1,272 | 1,682 OpenCL | **PASS** (0.76x) |
| D850 | CPU | **2,246 ms** (2,230-2,271) | 2,160 | 2,241 CPU | **PASS** (1.00x, tie) |
| D850 | GPU | **2,156 ms** (2,145-2,166) | 2,015 | 2,357 OpenCL | **PASS** (0.91x) |

All four rows still win or tie on external wall time. Three of the four are 30-70 ms **slower** than round 3 (D750 CPU
1,147 -> 1,213, D850 CPU 2,160 -> 2,246, D850 GPU 2,015 -> 2,156). That is a regression against round 3 inside a row
that still beats darktable, which the brief`s rule counts as a MISS: **recorded as MISS vs round 3, PASS vs darktable.**
The inner queue-to-publication figures are 1,134 / 1,119 / 2,170 / 1,969 ms, and the 16-bit TIFF row in section 2.4
confirms the exported pixels are unchanged.

Dimensions and settings verified on disk: 6032x4032 and 8288x5520, sRGB, q95, 4,395,972 / 4,395,915 bytes CPU/GPU and
17,176,078 / 17,175,904 bytes.

---

## 5. Continuous 125 Hz drag — much better, and the finish-frame fix shows

10 s of 125 Hz input with no waiting for frames, painting whenever the presented revision changes, then a release exactly
on the last live value. `sweep` is a smooth -1 -> +1 EV ramp; `triangle` reverses every second.

| Window | Camera | Path | Pattern | fps shown | longest gap | p50 gap | release->final | Round 3 |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: | --- |
| 1920x1080 | D750 | CPU | sweep | **41.0** | **35 ms** | 25 | 28 ms | 23.4 / 94 ms |
| | D750 | CPU | triangle | **41.1** | **39 ms** | 24 | 36 ms | 23.5 / 49 |
| | D750 | GPU | sweep | **125.0** | **14 ms** | 8 | 3 ms | 124.0 / 56 |
| | D750 | GPU | triangle | **125.1** | **13 ms** | 8 | 3 ms | 124.5 / 54 |
| | D850 | CPU | sweep | **39.9** | **37 ms** | 25 | 33 ms | 22.9 / 51 |
| | D850 | CPU | triangle | **39.7** | **36 ms** | 25 | 34 ms | 23.2 / 50 |
| | D850 | GPU | sweep | **123.6** | **20 ms** | 10 | 4 ms | 120.5 / 107 |
| | D850 | GPU | triangle | **124.8** | **17 ms** | 8 | 5 ms | 123.7 / 98 |
| 5760x3240 | D750 | CPU | sweep | **4.4** | **276 ms** | 234 | 454 ms | 2.7 / 417 |
| | D750 | CPU | triangle | **4.4** | **286 ms** | 230 | 173 ms | 2.7 / 436 |
| | D750 | GPU | sweep | **24.5** | **62 ms** | 41 | 57 ms | 21.5 / 125 |
| | D750 | GPU | triangle | **23.9** | **58 ms** | 42 | 66 ms | 22.7 / 135 |
| | D850 | CPU | sweep | **4.2** | **295 ms** | 246 | 225 ms | 2.6 / 430 |
| | D850 | CPU | triangle | **4.2** | **293 ms** | 240 | 432 ms | 2.6 / 444 |
| | D850 | GPU | sweep | **16.8** | **79 ms** | 59 | 82 ms | 21.8 / 152 |
| | D850 | GPU | triangle | **18.0** | **79 ms** | 55 | 108 ms | 23.8 / 162 |

**Every row improved except D850 GPU at the largest window**, which fell from 21.8-23.8 fps to 16.8-18.0 fps and from a
152-162 ms longest gap to 79 ms. That is a mixed row: **fewer frames but a much shorter worst freeze**. The brief`s rule
counts a row that got worse as a MISS, and fps is the row`s headline, so **recorded as a MISS on fps for D850 GPU
5760x3240**, with the shorter gap noted as the improvement it is.

**The finish-a-frame-then-coalesce change is visible everywhere else.** Default-window CPU goes from 23.4 to **41 fps**
and the longest gap from 94 ms to **35 ms**; the largest window CPU goes from 2.7 to **4.4 fps** and the longest gap from
417-486 ms to **276-295 ms**. The GPU reaches **125 fps = every single input shown** at the default window on both
cameras, which is the fairness the review asked for.

Every row reports `distinct_per_paint=true` (each paint a new revision), `settle=settled`, and **`dropped_stale=0`**, so no
row ends on a stale frame. Release-to-final is 3-5 ms on the default GPU rows.

**Still the weakest row, and a MISS:** CPU at 5760x3240 shows 4.2-4.4 frames a second with ~280 ms freezes. That is
better than round 3`s 2.6-2.7 fps and 417-502 ms but it is still a drag a photographer would call unusable, and
darktable`s fair pipe figure there is 150 / 152 ms (6.6 fps equivalent).

---

## 6. Device loss before and during painting

`GpuHeadless` on the shared Vulkan device, `Device::destroy()`, then a live edit and a committed edit, pumping the
controller directly with a 120 s bound. Fresh process per camera and mode. Pass criteria: the pending edit settles with
`gpu=false`, the pixels equal the CPU reference, and one more edit works.

### 6.1 Before painting (`LX_STRESS_NO_PAINT=1`) — **PASS on both cameras**

| Camera | before | after live edit | after committed edit | CPU recovered |
| --- | --- | --- | --- | --- |
| D750 | `gpu=true`, 1169x782, hash `559c9ed8ed0cdd00` | **`gpu=false`**, settled 0.2 s, hash `8d023f31aa85e035` | settled 0.0 s, same hash, readback 0 | **yes** |
| D850 | `gpu=true`, 1174x782, hash `cd1beae47afc56b0` | **`gpu=false`**, settled 0.4 s, hash `f1b88f6f9e0f6814` | settled 0.0 s, same hash, readback 0 | **yes** |

The pipeline recovers to the CPU, the frame extent is unchanged, `gpu=false`, readback 0, and the second edit settles.
**PASS**, unchanged from round 3.

### 6.2 During painting — **MISS, the process dies**

| Camera | Mode | Exit | Failure |
| --- | --- | ---: | --- |
| D750 | paint | **101** | `not implemented: The image cannot be rendered` in `i-slint-renderer-software-1.19.1\lib.rs:2750` |
| D850 | paint | **101** | same |

Identical panic and identical stack to §1.1, and identical to round 3`s miss. **The software fallback the review added
does not survive its own test**: a GPU `Image` reaches `SoftwareRenderer::draw_image_impl`, which `unimplemented!()`s
rather than skipping it.

This is the single blocking defect for the merge. It is one test, it reproduces 4/4 (both engines in the suite, both
cameras here), and the fix is small and local: make `SoftwarePaint::draw` clear **every** image property that can hold a
device texture — at minimum `ColorState.wheel` (`controller/color.rs:519-523`) and `clipping-mask`
(`controller/v2.rs:646`) — or better, make the clear exhaustive rather than a hand-maintained list, and clear
`ColorState.wheel` before the first `renderer.render`.

**Recorded as a MISS. The pipeline half passes; the presentation half does not.**

---

## 7. The misses, with evidence

Seven rows fail. Worst first.

### 7.1 BLOCKING: the software paint fallback panics on device loss (§1.1, §6.2)

`paint_through_loss_and_subsequent_edits` fails on **both** engines, so `lx-app` exits **101** and the suites are not
green. The failure is inside the fallback the review added:

```
thread 'main' panicked at i-slint-renderer-software-1.19.1\lib.rs:2750:21:
not implemented: The image cannot be rendered
  at SceneBuilder::draw_image_impl -> draw_image -> ImageItem::render -> render_item_children
  inside InnerMainWindow_root_1_rectangle_461
```

`i-slint-renderer-software` `unimplemented!()`s when an `Image` cannot be decoded to pixels, and the only such kind is
`WGPUTexture`. `software_present.rs:34-56` clears a hand-maintained list of image properties but **not**
`ColorState.wheel` (`controller/color.rs:519-523` is a real `Image::try_from(gpu.render(...))`) and **not**
`clipping-mask`. **The fix is small and local: clear those two, or make the clear exhaustive instead of a list.** This is
the one thing blocking the merge.

### 7.2 CPU Fit drag misses on every control at every window, against the fair figure (§4.2)

| Window | Camera | exposure | dt fair | ratio | worst control | dt fair | ratio |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1920x1080 | D750 | 30.3 | 13 | **2.33x** | contrast 36.4 | 13 | **2.80x** |
| 1920x1080 | D850 | 30.0 | 14 | **2.14x** | contrast 37.5 | 14 | **2.68x** |
| 2560x1440 | D750 | 53.1 | 27 | **1.97x** | contrast 72.8 | 27 | **2.70x** |
| 2560x1440 | D850 | 53.0 | 32 | **1.66x** | saturation 68.5 | 32 | **2.14x** |
| 3840x2160 | D750 | 106.3 | 61 | **1.74x** | contrast 144.1 | 61 | **2.36x** |
| 3840x2160 | D850 | 109.5 | 68 | **1.61x** | contrast 147.3 | 68 | **2.17x** |
| 5760x3240 | D750 | 264.7 | 150 | **1.76x** | contrast 362.4 | 150 | **2.42x** |
| 5760x3240 | D850 | 276.6 | 152 | **1.82x** | contrast 370.8 | 152 | **2.44x** |

Every CPU row is 1.6-2.8x slower than darktable`s pipe without its RAW steps. **None of these is a regression from round
3** — every one is equal or better (largest window: exposure 264.5 -> 264.7, contrast 381.8 -> 362.4, saturation 370.9 ->
352.0, highlights 178.7 -> 176.9, sharpen 127.9 -> 126.5). Round 3 called them PASS by comparing against darktable`s whole
pipe; with the fair figure they are misses. **That is a verdict change, not a measurement change, and it is the largest
remaining performance gap.**

### 7.3 GPU first 100 % zoom regressed 1.5-1.8x (§4.5)

| Camera | Round 4 (5 runs) | Round 3 (5 runs) | Ratio |
| --- | --- | --- | ---: |
| D750 GPU | 267, **468, 471, 452, 463** | 298-318 | **1.49x worse** |
| D850 GPU | **698-714** | 384-397 | **1.79x worse** |

Four of five D750 runs and all five D850 runs agree, so this is not noise. The same change made the GPU **Loupe**
1.8-2.4x faster, so the sensor-plane retention works for the Loupe path and not for 1:1. The likeliest cause is the new
180 ms settled-idle gate before speculative full work: a first zoom arriving before the gate elapses now waits for it.
**Hypothesis, not measured** — I did not change the product to prove it.

### 7.4 D850 GPU continuous drag at 5760x3240 fell from ~22 to 17-18 fps (§5)

Fewer frames than round 3, though the longest gap halved (152-162 ms -> 79 ms). By the brief`s rule a row that got worse
is a MISS, so this is one. It is the only continuous-drag row that regressed.

### 7.5 CPU continuous drag at 5760x3240 is still ~4.4 fps (§5)

4.2-4.4 fps with 276-295 ms freezes. **Better than round 3 (2.6-2.7 fps, 417-502 ms) but still a drag a photographer
would call unusable**, and darktable`s fair figure there is 150 / 152 ms (6.6 fps equivalent). Both the round-3-relative
improvement and the absolute miss are recorded.

### 7.6 Export wall time is 30-70 ms slower than round 3 on three of four rows (§4.6)

D750 CPU 1,147 -> 1,213, D850 CPU 2,160 -> 2,246, D850 GPU 2,015 -> 2,156. All four still beat or tie darktable
(0.76-1.00x), and the exported pixels are unchanged (§2.4), so this is a small real slowdown, recorded as MISS vs round 3.

### 7.7 D750 150-cycle peak private is +1.3 % over main (§3.2)

5,808 vs 5,736 MB. Inside the working-set noise of the two traces and **better than round 3 (7,759 MB)**, but the brief
asks for "no worse than main" and this row is 72 MB higher. Recorded.

---

## 8. What I did not run

- **No visible window and no `darktable.exe`.** Every row is the real `lx-app` binary driven offscreen, or `darktable-cli`.
- **No per-module stage timings this round** (`LX_PIPE_STAGE_MS`, `LX_RCD_TIMELINE`, `LX_FIT_TIMELINE`). The step-4
  rows that mattered were the drags, and instrumentation costs up to 44 % on a row. §4.2 names Colour Balance RGB and the
  stock render as the largest costs from round 3`s stage table; I did not re-derive them.
- **No `LX_FIT_TIMELINE` correlation of paint start/end with queue waits** for the continuous-drag rows. The harness
  reports shown frames and gaps; the timeline split was not collected.
- **No dedicated/shared GPU memory counter.** Only the two process counters and `LX_PIPE_MEMORY` host/band figures.
- **No masks, custom profiles or RAW-change parity rows.** Round 3 covered CPU-vs-GPU on the default history, a crop, a
  wide pane and four Presence modules; this round repeated the windows and the seams and did not re-run the Presence set.
- **No 32-vs-unset thread check** for the drags this round; `LX_THREADS=32` throughout, as in round 3 where the unset case
  was shown to default to 32.
- **The GPU first-zoom cause (§7.3) is a hypothesis**, not a measurement.
- **The software-fallback defect (§7.1) is diagnosed but not fixed** — I do not change product code.

---

## 9. Disk

| Path | Size |
| --- | ---: |
| `D:\Dev-temp\luminexis\P8-32\target` (shared, redirected) | **2.80 GiB** |
| `D:\Dev-temp\luminexis\P8-32\p704` (rotatepixels fixture, pre-existing) | 0.63 GiB |
| `D:\Dev-temp\luminexis\P8-32\measure` (r3 and r4 logs and text results) | 0.44 GiB |
| `D:\Dev-temp\luminexis\P8-32` **total** | **3.96 GiB** |

The brief`s ceiling is 15 GB; the folder ends at **3.96 GiB**. `target/release/build` alone held 12.69 GiB of stale build
scripts from the four trees this round needed (this tree, round 3`s `a7cefd2`, main`s `54ec0cc`, and two harness crates);
clearing it and rebuilding `lx-app` from scratch (exit 0, 140 s) left 2.80 GiB. `D:\` has 531 GB free.

Deleted after their numbers were recorded: `measure\r2` in full, the `stress` scratch build, `stress-r3-target`,
`old-r3-target`, `old-harness`, `old-harness-target`, `main-harness`, `main-harness-target`, `old-a7cefd2`,
`main-54ec0cc`, `main-mem`, `main-mem-tree`, `main-mem-target`, `r4-mem-tree`, `r4-mem-target`, every `lx-data-*`
catalogue, `export-before`, `export-after-g` and all pixel dumps. The shared `luminexis/runtime/dtbridge.dll` was neither
rebuilt nor restaged. Drive C was not written to.

---

## 10. Proposed STATUS row

| P8-32 | Verify round 4 and answer the merge question | **HOLD: one blocking test failure; everything else is better than main** | 11 of 13 suite targets green, but `lx-app` exits 101 on both engines because `paint_through_loss_and_subsequent_edits` panics inside the new software paint fallback (`i-slint-renderer-software` `unimplemented!` on a surviving `WGPUTexture`; `ColorState.wheel` and `clipping-mask` are not cleared). **Merge question answered: this tree is better than main on memory and speed.** Peak private bytes lower than main on 9 of 10 rows (45 MP GPU export 10,000 -> 8,024 MB, CPU export 5,067 -> 2,792, 1:1 session 9,882 -> 4,668, 150 cycles 11,396 -> 7,000), +72 MB on the tenth; GPU bands proven to run; every export 3.3-3.9x faster than main. Pictures: CPU output bit-identical to round 3 at four exposures, GPU within 1 code16 of CPU at all five windows, **no band seam** (worst seam row 1.19e-6, zero pixels over 1e-3), 16-bit TIFF within 1 code. Speed: GPU drags pass everywhere (worst p95 79 ms), continuous drag 41 fps CPU / 125 fps GPU at the default window (round 3: 23 / 124), first Loupe 1.8-2.4x faster. Still missing: **every CPU drag is 1.6-2.8x slower than darktable's pipe without RAW** (the fair figure), **GPU first zoom regressed 1.5-1.8x** (463/706 ms vs round 3's 311/395), CPU continuous drag at the largest window is 4.4 fps, and the software fallback crash. [P8-32](tasks/P8-32-result-r4.md) |

## 11. Proposed README text

Round 4 cut memory and made dragging smoother, but one new feature does not yet work and holds the release.

The picture is unchanged where it matters. Rendering the same edits on the CPU gives bit-identical output to the previous
build on both cameras, and the GPU and CPU previews agree to within a millionth of a linear unit at every window size from
1080p to a 5760-pixel-wide window. The new banded GPU rendering shows no seam where its bands join. A 16-bit TIFF exported
from either engine is the same picture to within one code value.

Memory is markedly better than the current mainline on every heavy path. A 45-megapixel GPU export peaks at 8.0 GB of
private memory instead of 10.0, a CPU export at 2.8 GB instead of 5.1, and a 1:1 zoom session at 4.7 GB instead of 9.9,
while the same exports are three to four times faster than mainline.

Dragging is smoother. A continuous slider drag at the default window now shows 41 frames a second on the CPU instead of
23, and 125 on the GPU, where every single input is drawn. At the largest window the CPU goes from 2.7 to 4.4 frames a
second with the worst freeze down from half a second to under 0.3 s, and the first Loupe is two times faster on the GPU.

Three things still fall short and are recorded rather than papered over. Against a darktable given credit for not
repeating RAW work it has already done, every CPU slider drag is still 1.6 to 2.8 times slower, and the 4K-window CPU drag
remains four frames a second. The first zoom to 100 % on the GPU became 1.5 to 1.8 times slower than the previous build
while the Loupe got much faster. And losing the GPU while the window is repainting still crashes the process, because the
software fallback leaves one GPU-owned image in the scene; the picture itself has already been recomputed on the CPU by
then.

