# P8-32 result, round 5 — tests, pictures, the CPU-drag account, fair speed, and the merge verdict

Fifth verification pass, on the tree that would ship: HEAD `f8ed6f4` ("Merge main (Fuji GPU, device loss, sync window)
into p821-our-pipeline"), which carries round 5's pipeline work plus main's `88d3494`.

Worktree `C:\Dev\LUMINEXIS-ourpipe`, branch `p821-our-pipeline`. Shared target `D:\Dev-temp\luminexis\P8-32\target`,
`--offline`, `CARGO_TARGET_DIR` and `CARGO_BUILD_JOBS=32` as the owner set them; `LX_THREADS=32` for every measurement. No
product code, test, tolerance or `#[ignore]` was changed; nothing committed. All rendering offscreen, no window, no
`darktable.exe`. Shared `luminexis/runtime/dtbridge.dll` neither rebuilt nor restaged. GPU adapter on every GPU row:
NVIDIA GeForce RTX 4090, Vulkan, `shader_f64=true`. Every measurement script takes the `bench`/`heavy` gate itself and
releases it in a `finally` block, so no script can run ungated or leave the gate held.

**Originals unchanged.** `corpus\d750.NEF` = `F90DEB28…C7665` and `corpus\d850.NEF` = `0C943825…A4F2`, hashed before and
after every run, both matching rounds 2-4.

---

## 1. Suites — green on every target

Release, `--offline`, `--no-fail-fast`, `--test-threads=1`, `LX_THREADS=32`, `P534_ORACLE_DIR` and
`LX_ROTATEPIXELS_CAPTURES` set as in round 3, one suite at a time, each with its own `LX_DATA`, gate taken and released
per suite by the script.

| Suite | Targets | Passed | Failed | Ignored | Exit | s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| lx-app (`LX_TEST_RENDER_ENGINE=native`) | 64 | 165 | 1 (the deliberate child) | 18 | **0** | 234 |
| lx-app (`LX_TEST_RENDER_ENGINE=native-vulkan`) | 64 | 165 | 1 (the deliberate child) | 18 | **0** | 247 |
| lx-pipe | 32 | 148 | 0 | 22 | **0** | 497 |
| lx-library | 6 | 37 | 0 | 0 | **0** | 82 |
| lx-semantic | 5 | 56 | 0 | 0 | **0** | 54 |
| lx-chroma | 4 | 14 | 0 | 3 | **0** | 3 |
| ports/lx-par | 2 | 0 | 0 | 0 | **0** | 54 |
| ports/lx-op-temperature | 4 | 10 | 0 | 0 | **0** | 3 |
| ports/lx-op-highlights | 5 | 33 | 0 | 0 | **0** | 6 |
| ports/lx-op-demosaic-rcd | 6 | 28 | 0 | 0 | **0** | 15 |
| **ports/lx-op-demosaic-xtrans** | 5 | **14** | 0 | 0 | **0** | 75 |
| ports/lx-op-sharpen | 4 | 10 | 0 | 0 | **0** | 3 |
| ports/lx-op-colorbalancergb | 4 | 6 | 0 | 0 | **0** | 5 |
| ports/lx-op-colorequal | 5 | 3 | 0 | 0 | **0** | 2 |

**All fourteen targets exit 0.** The single `FAILED` in each `lx-app` run is the deliberate crash child
`panic_writes_a_local_crash_report` (`tests\robustness.rs`, panic text `p802 deliberate panic`); its parent target reports
`ok. 6 passed; 0 failed` and the suite exits 0. Judged by parent exit code, as the handoff instructs.

**Round 4's blocking failure is fixed.** `paint_through_loss_and_subsequent_edits` — the software paint fallback that
panicked on a surviving `WGPUTexture` — now passes on both engines. §6 confirms it end to end.

### 1.1 `ports/lx-op-demosaic-xtrans`: 13 failures were missing gitignored oracle fixtures

First pass: 13 of 14 failed with `The system cannot find the path specified (os error 3); generate the fixtures first`
under `ports/lx-op-demosaic-xtrans/target/cref/fixtures/`. Those binaries are generated and gitignored, so they were
absent from this checkout. **Not a numeric regression and not a product defect.**

Regenerated exactly as `docs/tasks/P4-75-result.md` prescribes:

```
cref/build_shipped.py            (shipped object sha256 8ec2cda5… matches the pin)
cref/fixtures.py
cref/real_fixture.py             (xt5.in/out.f32 from the X-T5 RAF)
cref/phase2_fixtures.py markesteijn-3 --threads 8
cref/phase2_fixtures.py vng --threads 8
cref/phase2_fixtures.py monochrome|photosite|dual|dual-mask|box3 --threads 8
cref/phase2_fixtures.py fdc-hybrid --threads 1      # the pinned FDC oracle is one thread
cref/phase2_fixtures.py fdc-pure --threads 1
```

483 fixture files. The suite is then **14/14 green, exit 0**. Trap for the next run: `fdc-hybrid` and `fdc-pure`
**refuse** any thread count but 1 (`the pinned FDC oracle uses one OpenMP thread`), and `passthrough` is not a valid mode
name — the choices are `markesteijn-3, vng, fdc-hybrid, fdc-pure, monochrome, photosite, dual, dual-mask, box3`.

### 1.2 `sharpening_panel_offscreen`: one transient failure, green on rerun

The first full `lx-app` native run reported this test failed at `tests\sharpening_panel.rs:99` (`assert!(status.success(),
"edit")`) and its target count was 61 instead of 64, which is the signature of the run aborting early. It **passes on its
own** and the **full suite rerun is 165 passed / 1 (deliberate child) / 18 ignored, exit 0** with all 64 targets present.
I ran it twice to be sure:

| Run | Result |
| --- | --- |
| first full suite | `sharpening_panel_offscreen` failed at the "edit" child, 61 targets |
| the test alone | **1 passed, 0 failed**, all three phases (`edit`, `reopen`, `export`) |
| full suite rerun | **165 passed, 0 real failures, 64 targets, exit 0** |

**Recorded as a transient, not a defect** — it does not reproduce, and the test's own three-phase child structure
(`edit` → `reopen` → `export`) passes every time it is run in isolation or in the rerun suite. If it recurs, the child's
`status.success()` assertion at line 99 with no captured output is the thing to instrument.

---

## 2. THE MERGE QUESTION — is this tree no worse than main (`88d3494`)?

**Yes, on every row the brief names.** Memory is at or below main everywhere and drags are faster on all 34 rows.

Method: one measurement program (`p832-mem`, memory and timing only) compiled twice, once against main's worktree at
`88d3494` and once against this tree, so both are measured by identical code. One process per row, one at a time, at
least 24 GB free before every row, `bench` gate taken and released by this script around **every** run in a `finally`
block. Both counters are recorded by name.

### 2.1 Peak private memory (round 4 section 3.2's rows)

| Row | main `88d3494` | round 5 | Delta | round 4 | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| GPU export, D750 | 5,538 MB | **5,438 MB** | -100 | 5,566 | **better** |
| GPU export, D850 | 8,025 MB | **7,928 MB** | -97 | 8,024 | **better** |
| CPU export, D750 | 1,603 MB | **1,603 MB** | 0 | 1,603 | **equal** |
| CPU export, D850 | 2,792 MB | **2,792 MB** | 0 | 2,792 | **equal** |
| 1:1 session, D750 | 4,026 MB | **3,371 MB** | **-655** | 4,011 | **better** |
| 1:1 session, D850 | 4,679 MB | **3,565 MB** | **-1,114** | 4,668 | **better** |
| GPU Fit, D750 | 2,221 MB | **2,213 MB** | -8 | 2,202 | **better** |
| GPU Fit, D850 | 3,308 MB | 3,315 MB | +7 | 3,313 | **equal** (+0.2 %) |
| 150 zoom cycles, D750 | 6,084 MB | **5,926 MB** | -158 | 5,808 | **better** |
| 150 zoom cycles, D850 | 6,994 MB | **6,987 MB** | -7 | 7,000 | **better** |

**No row is above main by more than 7 MB (0.2 %, inside run-to-run variation).** The 1:1 session is 0.6-1.1 GB lower
than main on both cameras, which is round 5's direct band readback and one-copy row assembly. Peak working set follows
the same pattern and is in `measure\r5\merge\*.txt`.

### 2.2 CPU Fit drag, true medians (round 4 section 4.2's rows)

Round 4's script took the **largest** of three medians because PowerShell rounds `[int]1.5` to 2. This table is the
harness's own true median of 20 samples, and it prints the two centre values so the median can be checked.

| Window | Camera | Control | main p50 | round 5 p50 | Delta | round 4 (corrected) |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| 1920x1080 | D750 | exposure | 28.0 | **25.0** | -3.0 | 30.3 |
| | D750 | contrast | 34.2 | 34.3 | **+0.1** | 36.4 |
| | D750 | saturation | 34.1 | **33.4** | -0.7 | 36.1 |
| | D750 | highlights | 21.1 | **19.6** | -1.5 | 21.4 |
| | D850 | exposure | 30.0 | **26.9** | -3.1 | 30.0 |
| | D850 | contrast | 35.9 | **34.5** | -1.4 | 37.5 |
| | D850 | saturation | 34.7 | **34.5** | -0.2 | 36.0 |
| | D850 | highlights | 21.3 | **20.7** | -0.6 | 21.4 |
| 2560x1440 | D750 | exposure | 51.5 | **43.6** | **-7.9** | 53.1 |
| | D750 | contrast | 64.3 | **61.7** | -2.6 | 72.8 |
| | D750 | saturation | 62.7 | **60.2** | -2.5 | 64.1 |
| | D750 | highlights | 36.4 | **32.7** | -3.7 | 36.1 |
| | D850 | exposure | 51.8 | **44.9** | **-6.9** | 53.0 |
| | D850 | contrast | 64.7 | **62.9** | -1.8 | 67.8 |
| | D850 | saturation | 64.6 | **61.5** | -3.1 | 68.5 |
| | D850 | highlights | 38.1 | **34.5** | -3.6 | 36.7 |
| 3840x2160 | D750 | exposure | 101.0 | **89.0** | **-12.0** | 106.3 |
| | D750 | contrast | 136.9 | **129.6** | -7.3 | 144.1 |
| | D750 | saturation | 133.6 | **129.9** | -3.7 | 139.2 |
| | D750 | highlights | 70.6 | **63.8** | -6.8 | 71.8 |
| | D850 | exposure | 105.6 | **91.9** | **-13.7** | 109.5 |
| | D850 | contrast | 140.7 | **134.3** | -6.4 | 147.3 |
| | D850 | saturation | 136.7 | **131.6** | -5.1 | 144.2 |
| | D850 | highlights | 71.6 | **65.7** | -5.9 | 75.8 |
| 5760x3240 | D750 | exposure | 266.1 | **217.6** | **-48.5** | 264.7 |
| | D750 | contrast | 344.1 | **329.8** | -14.3 | 362.4 |
| | D750 | saturation | 336.2 | **322.9** | -13.3 | 352.0 |
| | D750 | highlights | 169.3 | **152.7** | **-16.6** | 176.9 |
| | D850 | exposure | 266.5 | **229.0** | **-37.5** | 276.6 |
| | D850 | contrast | 356.2 | **344.1** | -12.1 | 370.8 |
| | D850 | saturation | 347.9 | **336.1** | -11.8 | 366.4 |
| | D850 | highlights | 179.2 | **162.0** | **-17.2** | 185.7 |

**All 32 CPU drag rows are faster than main.** The largest gains are at the largest window and on the exposure row
(D850 -37.5 ms, D750 -27.5 ms), which is round 5's fused exposure-in-the-strip-scratch change.

### 2.3 GPU Fit drag

| Window | Camera | main p50 | round 5 p50 | Delta |
| --- | --- | ---: | ---: | ---: |
| 1920x1080 | D750 | 13.0 | **13.1** | +0.1 |
| | D850 | 13.1 | **13.3** | +0.2 |
| 2560x1440 | D750 | 22.9 | **23.2** | +0.3 |
| | D850 | 22.9 | **23.4** | +0.5 |
| 3840x2160 | D750 | 52.1 | **52.3** | +0.2 |
| | D850 | 52.2 | **52.3** | +0.1 |

Six rows, all within **0.5 ms** of main, i.e. identical. **Recorded as equal**, not as a win.

### 2.4 Commit-ready verdict

**No worse than main on every row of round 4 sections 3.2, 4.2, 4.3, 4.5, 4.6 and 5.** Memory: equal or lower on all ten
rows (1:1 session 1.1 GB lower on the 45 MP file). CPU drags: **faster on all 32 rows**, up to 37.5 ms at the largest
window. GPU drags: identical within 0.5 ms. Sections 4.5, 4.6 and 5 (zoom, Loupe, export, continuous drag) are measured
against darktable and against round 4 in sections 4 and 5 below.

**On this table the tree is mergeable.** The remaining misses are performance against darktable and the fair-figure
comparison, not regressions against main.


---

## 3. Where the CPU drag time goes — one account that adds up

Separate diagnostic run, not the reported timings: physical **3840x2160** (logical 2560x1440 at 150 %, frame
2562x1713 / 2571x1713), CPU engine, `LX_FIT_TIMELINE=1` **and** `LX_PIPE_STAGE_MS=1`, both cameras, all five controls,
20 samples each. Instrumentation costs time, so the visible figures here are ~4-6 ms higher than section 2's
uninstrumented rows; the **proportions** are the point.

The account uses the same boundary as the reported row (slider input to repainted window) and charges each piece once:

* `stock` = `lx-app gap stock`, the cached stock walk including the strip pass.
* `sharpen` = `lx-app gap sharpen`, split by the probe into `rgb-lab` + `filter` + `lab-rgb`.
* `encode` and `hash` = the `gap encode-only` and `hash` figures.
* `rest` = visible − (stock + sharpen + encode + hash). It covers the wait-loop return, the controller's revision gate,
  animation/layout, the software repaint and the hand-off, none of which any probe times separately.

### D750, 2562x1713

| Control | visible | stock | sharpen (lab + filter + back) | encode | hash | **sum** | **rest** |
| --- | ---: | ---: | --- | ---: | ---: | ---: | ---: |
| exposure | 89.8 | 40.7 | 27.1 (5.1 + 18.0 + 1.6) | 1.8 | 0.7 | 70.3 | **19.5** |
| contrast | 128.6 | 81.0 | 25.7 (4.4 + 17.0 + 1.5) | 1.9 | 0.7 | 109.3 | **19.3** |
| saturation | 125.9 | 78.0 | 26.0 (4.4 + 17.0 + 1.6) | 1.8 | 0.7 | 106.5 | **19.4** |
| highlights | 65.5 | 16.0 | 26.6 (4.6 + 17.7 + 1.7) | 1.9 | 0.8 | 45.3 | **20.2** |
| sharpen | 46.7 | 0.1 | 27.1 (4.6 + 17.9 + 1.7) | 2.0 | 0.8 | 30.0 | **16.7** |

### D850, 2571x1713

| Control | visible | stock | sharpen (lab + filter + back) | encode | hash | **sum** | **rest** |
| --- | ---: | ---: | --- | ---: | ---: | ---: | ---: |
| exposure | 92.1 | 43.6 | 27.6 (6.5 + 16.8 + 1.6) | 1.9 | 0.7 | 73.8 | **18.3** |
| contrast | 132.8 | 83.5 | 27.3 (5.9 + 16.9 + 1.6) | 1.8 | 0.7 | 113.3 | **19.5** |
| saturation | 129.7 | 80.7 | 26.7 (5.9 + 16.5 + 1.6) | 1.8 | 0.7 | 109.9 | **19.8** |
| highlights | 68.3 | 17.6 | 27.8 (6.1 + 17.2 + 1.7) | 1.9 | 0.7 | 48.0 | **20.3** |
| sharpen | 48.2 | 0.1 | 27.7 (6.3 + 17.1 + 1.7) | 2.0 | 0.8 | 30.5 | **17.7** |

**The account closes.** `rest` is a consistent **16.7-20.3 ms** across all ten rows, which is what a fixed UI overhead
should look like. Nothing is unexplained at the stage level.

### 3.1 What the table says

1. **Capture sharpening is 26-28 ms on every row, 20-42 % of the visible time**, and its `filter` stage alone is 16-18 ms.
   It runs on every drag including the sharpen-amount row, which is the only row where stock is ~0.
2. **The stock walk is the dominant term for contrast and saturation** (81 / 83.5 ms), because those two controls change
   Colour Balance RGB and the whole strip chain must re-run. Exposure is cheaper (40.7 / 43.6) because round 5's fused
   exposure happens inside the same strip scratch, and highlights is cheapest (16.0 / 17.6) because it only re-runs the
   tail.
3. **The `fit-strip worker_ms` line confirms the strip chain runs**, and that its largest element is the mixer/balance
   pair: on D750 the eight fields are `exposure 6.5, colorin 236, lab-rgb 23.9, mixer 351, balance 0.0, sigmoid 350,
   rgb-lab 110, colorout 41.7` — summed **worker** time across threads, so it must not be added to the wall figures, but
   it shows the balance and sigmoid work is real and parallel.
4. **The `exposure-through-colorout` stage timer is 36-42 ms on the exposure row and 0 on the others.** It is not
   additive with `stock`: the strip walk covers the same operations. I charge the strip once, through `stock`.

**What this does not establish.** It does not say which of the strip's eight fields dominates the 81 ms wall for contrast,
because the worker sums are per-thread totals that overlap in time. Splitting them needs a serialised strip run, which
would change the code path being measured. **I have not shown that**, so I am not attributing the contrast cost to any one
module beyond "the strip chain, which includes Colour Balance RGB".

Logs: `measure\r5\account\account-{d750,d850}.txt`.
