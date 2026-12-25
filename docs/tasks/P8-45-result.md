# P8-45. Opus pass over the whole program

Branch `p845-opus-pass`, based on 01f96dd. Finished. The map comes first, then each change with its proof.

Rule of the pass: CPU pictures stay bit-identical, GPU pictures stay inside their present margin, files and catalogue contents stay the same.

## How it was measured

- Example `p844_develop` (the Develop render path, offscreen), 32 threads, Ryzen + NVIDIA on Windows 11, builds alternated run by run, medians. Output hashes compared in every run.
- Every build is started from the same file path. The NVIDIA driver keeps compiled shaders per program path: a byte-identical copy of one program under a second name measured 9.2 ms against 6.2 ms for a Contrast edit. Earlier comparisons made without this were thrown away.
- Another process keeps the GPU out of its idle power state during a comparison.
- Background load was 8 to 20 per cent (other programs of the owner were open, and were left alone). The target was 5 per cent. Medians of alternated runs are given, but an independent tester should repeat them on a quiet machine.

## Map: where each user action spends its time, before and after

Base 01f96dd against this branch. App programs (`lx-app.exe`), offscreen, i9-13900K and
RTX 4090. "CPU" and "GPU" name the Develop engine; the GPU is the app's default.
Medians, or the last runs where a range is given. The Library rows are 69 cached RAWs.

| Action | Engine | Before | After | Where the time goes now |
|---|---|---:|---:|---|
| Open a photo to the first picture, D750 | CPU | 396 ms | 387 ms | RAW decoding and the first full Fit |
| | GPU | 324 ms | 330 ms (noise) | the same |
| Exposure slider to visible | CPU | 28.8 ms | 26.7 to 29.6 ms | presentation, tone stages |
| | GPU | 12.7 ms | 11.9 ms | presentation |
| Mixer slider to visible | CPU | 150 ms | 93 ms | blurs of the Mixer (step 11) |
| | GPU | 26.5 ms | 25.1 ms | the same |
| Colour touch on the photo | CPU | 168 ms | 106 ms | the same |
| | GPU | 27.6 ms | 25.8 ms | the same |
| Variations, all five | CPU | 116 ms | 86 ms | five renders |
| | GPU | 40.4 ms | 39.9 ms | the same |
| Compare, all four tiles | CPU | 102 ms | 90 ms | four renders |
| | GPU | 35.1 ms | 36.8 ms (noise) | the same |
| First zoom to 100%, D850 | CPU | 108 ms | 96 ms | demosaic of the window |
| | GPU | 24 ms | **26.7 ms, slower** | see below |
| Exposure while zoomed, D850 | CPU | 135 ms | 120 ms | full-window render |
| | GPU | 98 ms | 73 ms | the same |
| Loupe, first / pointer move, D850 | CPU | 69 / 52 ms | 60 / 46 ms | window render |
| | GPU | 22.4 / 6.2 ms | 21.2 / 6.2 ms | presentation |
| Export JPEG with file, D750 / D850 | GPU | 938 / 1613 ms | 816 / 1441 ms | RAW decoding, render, JPEG encoder |
| Export render only, D750 / D850 / X-T5 | CPU | 728 / 1339 / 1288 ms | 370 / 676 / 709 ms | demosaic, local stages |
| | GPU | 347 / 566 / 570 ms | 227 / 411 / 417 ms | transfer to the host, demosaic |
| Resized export, D750 / X-T5 at 0.5 | GPU | 44 / 117 ms (wrong) | 161 / 291 ms (right) | full render, then Finalscale on the CPU |
| TIFF 16 bit Deflate, 45 MP | - | 3967 ms | 761 ms | compression |
| Import in place, 69 RAWs | - | 1.71 s | 0.26 s | reading and hashing |
| Folder scan, 69 RAWs | - | 1.42 s | 0.23 s | reading and hashing |
| 56 new thumbnails | - | 3.95 s | 1.50 s | JPEG preview decode and resize |
| Open window at rest | - | 250 timer events/s | 30/s | timer only |

Peak memory of the app benches, before and after:

| Bench | CPU engine | GPU engine |
|---|---:|---:|
| Export D750 | 1114 / 998 MB | 1114 / 1008 MB |
| Export D850 | 1716 / 1599 MB | 1722 / 1608 MB |
| Slider session D750 | 1063 / 1060 MB | 621 / 630 MB |
| All strips and touches D750 | 1132 / 1146 MB | 761 / 798 MB |
| Zoom D850 | 2755 / 2757 MB | 2233 / 2148 MB |
| Loupe D850 | 3432 / 3438 MB | 2257 / 2147 MB |

Processor time follows the wall time, except in exports: the D750 export uses about
0.6 s more processor time (6.2 to 6.8 s) for its shorter wall time.

- **The slower first zoom.** It comes with step 2 (found by building the commits
  between): 24 against 26.7 ms, once per photo. The same change takes 25 ms off
  every edit while zoomed, so it stays.
- The app's exports use the GPU whenever the edit allows it, whatever engine
  Develop uses; the log of each run says `backend=gpu`. A full app export on the CPU
  was not measured, only its render (the row below it).
- Disk: the library writes less (unchanged signatures, step 8). The sizes of the
  caches on disk are unchanged. Disk throughput itself was not measured: the files
  were in the Windows file cache.
- Read and found sound, left alone: start-up, animations (none runs without end),
  JPEG and PNG encoders, histogram and scopes, strips (0.7 s for the whole bench
  before and after), slideshow. Read only, not measured: print, lx-ai, masks with
  many shapes.

## Done

### 1. GPU export: small reusable transfer buffers, bands of one height, no waits inside a band

Before, each export band created a transfer buffer as large as the whole band, freed every plane of the graph for the shorter last band, saved an undo checkpoint nobody reads, and waited for the device after each demosaic group and scaling pass.

GPU, ms, base / now, output hashes identical:

| | D750 24 MP | D850 45 MP | X-T5 40 MP |
|---|---|---|---|
| Export render | 347 / 227 | 566 / 411 | 570 / 417 |
| Fit | 70 / about 61 | 130 / 116 | 163 / 163 |
| 1:1 zoom | not repeated | 17.3 / 16.8 | 23.0 / 22.0 |

n = 5 on the D750, n = 4 on the others. Contrast and Exposure edits are unchanged within noise.

### 2. The sharpen stage reuses its plane

Its old output was destroyed after each frame, so the next allocation waited for the device (about 10 ms per export band in the timeline). It now goes back to the pool. Separate gain on the D750 export is small (234 to 227 ms, inside the spread of the runs). It is kept because it is also simpler.

Proof for 1 and 2: the whole `lx-pipe` suite, all green once the untracked oracle files were staged (152 tests, run in parts: `test-pipe-2` to `test-pipe-5`).

### 3. CPU colour balance: eight pixels at a time, same bits

New small crate `ports/lx-vmath`: AVX2+FMA versions of the Windows C runtime's `powf`, `expf` and `hypotf`. Colour balance spends most of its time in 13 `powf` calls per pixel. The new path (`src/wide.rs`) repeats the scalar code operation by operation. The scalar code stays and is used for the JzAzBz formula, row ends, processors without AVX2 or FMA, other systems, and any Windows whose runtime fails a start-up check. That check uses inputs on which this runtime does not return the correctly rounded value, so another algorithm is noticed.

D750 CPU, ms, before / now, n = 4, hashes identical:

| Export render | Fit | Contrast edit | Saturation edit |
|---|---|---|---|
| 728 / 502 | 127 / 120 | 17.8 / 9.4 | 19.1 / 8.9 |

Proof:
- `expf` and `powf` for each fixed exponent of the ports: all 2^32 inputs compared with the runtime, no difference (`cargo test -- --include-ignored` in `ports/lx-vmath`, 87 s).
- `powf` with random exponents, 8.6 billion pairs, and `hypotf`, 17 billion pairs: no difference.
- `eight_pixels_match_one_by_one`: 48 settings of all controls, 3.1 million pixels including NaN, infinities, denormals and negatives, bit for bit.
- The port's oracle suite with zero tolerance.

### 4. The other CPU colour stages: eight pixels at a time, same bits

Input colour, Lab to working RGB and back, channel mixer, sigmoid (both modes) and output colour (matrix, with and without curves) use the same shared eight-lane type (`lx_vmath::lanes`), each beside its unchanged scalar code. `cbrtf` joined `lx-vmath`, compared on all 2^32 inputs. Camera profiles with a curve, full Bradford and ICC transforms keep the scalar code.

D750 CPU export stages, ms, before / now: mixer 83 / 48, sigmoid 67 / 28, input colour 42 / 27, working to Lab 32 / 27. Export render 503 / 412. Fit unchanged within noise.

Proof: a test `eight_pixels_match_one_by_one` in each port (all modes, random controls, special values), the oracle suites of each port, equal picture hashes.

One detail for later readers: in the mixer the compiler turns `fmaxf(v, 0.0)` into `maxps`, which gives +0 for -0, while the runtime's `fmaxf` keeps -0. The vector code follows what the build does today, and the oracle agrees.

### 5. CPU export: one walk in strips, in place

The export ran up to eight stages one after the other, each writing a fresh full-size picture (389 MB on the D750, 734 MB on the D850). Every stage from exposure up to the first stage that needs neighbouring pixels works on single pixels, so they now run together on strips of 1,024 pixels inside the camera picture. Color Output also works in place when no grade and no output sharpening follow. A caller that observes the stages, a mask, Presence or a blended exposure keeps the old walk.

CPU export render, ms, median, load 4 to 6 %, same picture hashes: D750 412 / 370 (728 before this pass), D850 1339 / 676, X-T5 1288 / 709 (D850 and X-T5 are the baseline against this commit). The walk also needs one full-size picture less at its peak.

Proof: `lx-pipe/tests/export_strips.rs` compares ten edits (as opened, exposure and contrast, each stage off, sharpening, local contrast, crop) at own size and half size, bit for bit, with the observed walk. Full `lx-pipe` suite 151 passed. Full `lx-app` suite with the native engine exit 0.

### 6. An open window at rest wakes the processor 30 times a second, not 250

The window timer that collects finished work ran every 4 ms for as long as the app was open. It now slows to 33 ms after two seconds without input, a worker answer, a pending render, a photo load or a slideshow. Any window event returns it to 4 ms at once.

This is a count of timer events, not a power measurement: no window may be opened in this task, so the effect on battery life is not measured. The tester should check that a long import and a long export still show their progress smoothly with no mouse movement.

### 7. Fault 3 found and fixed: the Vulkan render worker stopped

`initial_advice_respects_selection_changes_during_load` did not run slowly. The
render worker panicked ("one Lab stage is enabled", `gpu/pipe/native_lab.rs`),
so no more answers came and the test waited for its 480 s limit. This happens
when a colour grade is the only reason to enter Lab (Sharpening at zero, no
Shadows/Highlights or Local contrast) and no earlier GPU stage had to run. In
the app that means every later edit of that session got no answer.

- Fix: the time of the Lab exit is booked under Grade when no stage came first.
  Only the timing list changes; the picture is computed as before.
- New test `a_grade_alone_renders_again_on_a_resident_graph` (lx-pipe): panics on
  01f96dd and on commit 5, passes with the fix.
- `advice_startup` on native-vulkan: 480 s timeout before, passes in under 2 s now.
- `color_workspace` on native-vulkan stopped at the same line. Its rerun is
  part of the final suites and passes.

### 8. Library: each file read once, imports in parallel, more thumbnail threads

69 RAW files (1.9 GB, already in the Windows file cache, so these numbers show
work and not disk speed), warm, two runs each:

| Action | Before | After |
|---|---:|---:|
| Import dialog, "add in place" | 1711 / 1713 ms | 253 / 257 ms |
| Folder scan | 1428 / 1414 ms | 228 / 232 ms |
| 56 new grid thumbnails (49 made, 7 without a preview) | 3907 / 3999 ms | 1565 / 1431 ms |
| All photo records, catalogue of 100,000 | 209 ms | 134 ms |

- The scan read each file three times (hash, tags, XMP), the XMP serially. It now
  reads it once and takes all three from those bytes. The import dialog's
  in-place import does the same in parallel blocks.
- A thumbnail reads its photo once instead of up to three times. A second hash
  is made only when another program or renderer opened the file.
- Eight thumbnail threads instead of two (a quarter of the processor, 2 to 8).
  Photos without an embedded preview are still rendered at most two at a time.
- Tiles of edited photos are full RAW renders, so they now come after the quick
  tiles instead of holding them back. Same tiles, other order. Not timed.
- An unchanged colour signature is no longer written to the catalogue.
- Proof: the hash over all catalogue records (f4802d007aa1 scan, b4c5654baa60
  dialog) and over all thumbnail bytes plus signatures (bf33042db3c5) are equal
  before and after. All 100,000 bulk-read photos equal the one-by-one reads.
  Suites: lx-library 37 passed, lx-exiv2 5, app library, import window, edit
  history, slideshow and colour workspace tests on native-vulkan 11 passed.
- Cost: the peak memory of a scan rises from 728 to about 1240 MB in this set,
  because each of the 32 threads holds one whole file. It is released at the end.
- `edit_storage_timings_and_full_state` failed its 20 ms gate twice inside the
  full unit-test run (39 and 60 ms) and reads 7 to 8 ms alone, eight runs of
  eight. The other unit tests run beside it.

### 9. Fault 1 found and fixed: resized GPU exports now match the CPU

This is a correctness fix that costs time. The GPU export scaled the camera
picture right after demosaic, as Develop does for Fit. The CPU export (and
darktable's high-quality export) scales the finished picture after tone mapping.

Largest difference from the CPU in linear Rec.2020, and render time (best of 3):

| Photo, scale | Old error | New error | Old time | New time |
|---|---:|---:|---:|---:|
| D750, 0.5 | 0.146 | 1.4e-6 | 44 ms | 161 ms |
| D750, 0.31 | 0.209 | 6.5e-4 | 32 ms | 184 ms |
| X-T5, 0.5 | 0.053 | 1.2e-6 | 117 ms | 291 ms |
| X-T5, 0.31 | 0.065 | 1.1e-2 (last 6 columns only) | 101 ms | 327 ms |

- The GPU now renders the photo at full size and the CPU port of Finalscale
  resizes it. The old route is removed.
- At uneven scales the CPU develops a few columns fewer, because Finalscale does
  not read them. That leaves the small rest at 0.31. The largest colour
  difference there (Oklab x100: 1.06 and 0.93) is no larger than at own size
  (1.36 and 0.69 to 1.0 over the other sizes).
- New test `gpu_resized_export`: own size, 0.5 and 1.2 within 1e-5; 0.31 within
  1e-3 without the last 8 columns.
- A Finalscale pass on the GPU at full size could win back part of the time. Not done.

### 10. Compressed TIFF exports use every core

The TIFF encoder compressed one strip after the other on one thread. Deflate is
the default for TIFF, so every default TIFF export paid for it. The strips are
separate streams, so they are now compressed in parallel and written in order.

Writing one 45 MP picture (8256 x 5504, D850 metadata), encode and file write:

| Format | Before | After |
|---|---:|---:|
| 8 bit, Deflate | 2938 ms | 360 ms |
| 16 bit, Deflate | 3967 ms | 761 ms |
| 32 bit float, Deflate | 8217 ms | 1644 ms |
| 8 / 16 / 32 bit, LZW | 1265 / 3348 / 6998 ms | 258 / 1102 / 1661 ms |
| Uncompressed | 381 to 1331 ms | same (377 to 1313 ms) |

- Proof: all nine files are byte-identical before and after, once the export time
  and the creation time inside the ICC profile are blanked in both.
- A cancel during a compressed TIFF now takes effect between groups of strips.
- New test `tiff_strips_match_the_serial_encoder`: the strips equal those of the
  TIFF crate's own encoder in all nine formats. 20 export tests passed.

### 11. Mixer on the CPU: twice as fast

A drag in the Mixer, on a colour strip or on the photo with the colour touch
spent most of its frame in the Mixer stage, and most of that in Gaussian blurs.

- The blur walked one column at a time with a large stride. It now runs 64
  columns, or 16 rows gathered into a block, per step (AVX2 where present, the
  same code without it elsewhere).
- Finished buffers of one call are used again. Windows had to map fresh memory
  for each step, which took longer than most of the steps.
- The first and last pixel loops (RGB to UV; corrections, gamut mapping and back
  to RGB) run eight pixels at a time, as steps 2 and 3 do for other stages.
- The gamut table depends only on the profile and is kept instead of rebuilt.

CPU engine, D750 at 1169 x 782, two runs of each program in turn:

| | Before | After |
|---|---:|---:|
| Mixer stage, mean of 152 frames | 122.4 / 118.9 ms | 63.4 / 63.2 ms |
| Mixer slider, input to visible, p50 | 150.7 / 148.9 ms | 91.6 / 95.1 ms |
| 16 colour strips, p50 | 144 to 167 ms | 85 to 105 ms |
| Colour touch, p50 | 166.8 / 169.7 ms | 105.1 / 106.6 ms |

- Proof: the old blur stays as a test reference and gives the same bits over 162
  combinations of size, channels and sigma, with NaN, huge and subnormal values.
  The two pixel loops equal the single-pixel code on 400,003 ordinary, special
  and arbitrary pixels. The port's bit-exact fixtures and its thread test pass.

### 12. Fault 2 (device-loss recovery): not reproduced, not fixed

The one record of it is a single access violation at an unmapped address during
device-loss recovery in the P8-32 app zoom run; ten debugger replays there were
clean. Here `device_loss_paint` ran 15 times on each engine: 30 of 30 runs, 90
tests, passed. No cause was found, so nothing was changed. On this machine a single
access violation is not evidence about the code either way.

## Tried and rejected

- Reading one export band while the next renders, first with a copier thread and then with queued copies. Same pictures, no gain over step 1 (237 against 231 ms), more code and 96 MB of transfer buffers.
- Thin link-time optimisation with one codegen unit: D750 CPU export 376.7 against 368.4 ms, CPU Fit 116.8 against 117.8, GPU export 226.6 against 224.2, GPU Fit 58.4 against 58.0. Same pictures, all within the noise, longer builds. Only the program gets smaller (26.5 to 25.4 MB for the bench program).
- **For the owner:** skipping one Mixer blur. At Fit the brightness correction goes through a blur so narrow (sigma 0.02) that it returns its input to within 1e-26, but it computes in subnormal numbers, which are slow. Skipping it takes the Mixer stage from 65 to 53 ms. All fixtures still passed. The intermediate values do change by up to 1e-26, and I cannot prove that no last bit of a picture ever does, so it is left out.

## Final checks

All on the last code of this branch, Windows, 32 threads.

| Suite | Result |
|---|---|
| `lx-pipe` | 153 passed, 0 failed, 22 ignored |
| `lx-app`, CPU engine (native) | exit 0, 180 passed |
| `lx-app`, GPU engine (native-vulkan) | **exit 101**: one test failed, the storage time gate below; all others passed |
| `lx-library`, `lx-semantic`, `lx-chroma`, `lx-mask` | 118 passed |
| Ports: vmath, input and output colour (with the lcms2 fixtures), colour balance, sigmoid, channel mixer, Mixer, exiv2 | 92 passed |
| X-Trans port with the 483 oracle files | 14 passed |
| `cargo check --workspace --all-targets` | passed |
| Photo corpus, hashes before and after the pass | equal |

The app suites print one deliberate FAILED line, `panic_writes_a_local_crash_report`.
Tests marked ignored were not run.

The failed test is `edit_storage_timings_and_full_state`: reopening a store took 67 ms
(p95) against its limit of 20 ms. It depends on what runs beside it. The unchanged base
01f96dd fails the same way: 76 ms in one of two full unit-test runs, while this branch
passed both runs made in turn with it. Alone it takes 7 to 8 ms. The test and its limit
were not changed. Its cause is not found.

## What remains

- Fault 2 (step 12).
- Resized GPU exports are right but slower than the wrong ones were. Finalscale on
  the GPU at full size could win back part of it.
- The owner's decision on the Mixer blur under "Tried and rejected" (65 to 53 ms).
- Tone Equalizer has a blur with the same column walk as the Mixer had
  (`lx-op-toneequal/src/guided.rs`). Not measured, not changed.
- The first zoom to 100% on the GPU is 2.7 ms slower.
- Folder scans hold more memory while they run (728 to about 1240 MB).

## What an independent tester must check

1. CPU picture hashes against 01f96dd on other photos and edits than the D750, D850
   and X-T5 used here, above all Mixer edits with different smoothing sizes.
2. Resized exports, GPU against CPU, at several sizes.
3. The timings, on a quiet machine: background load here was 4 to 20 per cent.
4. In a real window (none was opened here): the slower idle timer during a long import
   and export without mouse movement, and power use at rest.
5. A folder scan and import from a slow or network disk, uncached. The library
   numbers here are from cached files; eight thumbnail threads and 32 readers on a
   mechanical disk are not measured.
6. A processor without AVX2, Linux and macOS: the scalar code is unchanged and is the
   reference in the tests, but nothing was built or run there.
