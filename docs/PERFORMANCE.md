# Performance guide

Read this before you write or optimise any module. It collects what the speed work on the pipeline taught us, so that
the next module starts with it. Correctness comes first ([`PORTING.md`](PORTING.md), gates 1 and 2); this guide is gate 3.

**How to use it.** Follow the rules while you write. Go through the checklist (section 9) before you hand in, and put the
filled-in checklist in your result file. If a rule does not fit your module, say why and show the measurement.

**How to change it.** When you find a new gain, or a rule that is wrong, propose the text in your result file. The
integrator adds it here. Only measured findings become rules.

Sources are in brackets: the report in `docs/tasks/` and who found it (Opus, Sol, Astra, or the integrator, "Int").
Times are from an i9-13900K (32 threads, AVX2, no AVX-512) and an RTX 4090. Expect other ratios on other machines.

## 1. The ten rules that matter most

1. **Measure first, and find the real cause.** The slow "demosaic" was 23 ms of demosaic inside a 183 ms stage. The rest was fresh memory and a downscale.
2. **Never allocate a large buffer per frame, tile or band.** Reuse it. This holds on the CPU and on the GPU.
3. **Leave nothing serial** before, between or after the parallel loops: no gather, reduction, last row, or encoder.
4. **Do not do work that changes nothing:** untouched rows, neutral stages, blurs too narrow to matter, tables that only depend on the profile.
5. **Fuse stages.** Run point operations together in strips and neighbourhood operations in cache-sized tiles, instead of one full picture per stage.
6. **Vectorise by hand with `lx-vmath`,** eight pixels at a time, and check that the compiled kernel contains no calls to intrinsics.
7. **Do not use f64 in a shader just to round correctly.** Use f32 with `precise_shader`.
8. **Keep pictures on the GPU.** Resize and convert there, and read back only the finished, smallest result.
9. **Restart from the last stage that is still valid,** and render only the region that is visible.
10. **Prove that both sides did the same work** before you compare a time with darktable's.

## 2. CPU kernels

| Rule | Why, with evidence |
|---|---|
| Use `lx_vmath::lanes` (`F`, `load`, `store`, `groups`, `apply`) next to the unchanged scalar code. The scalar code stays: it is the reference in the tests and handles row ends and processors without AVX2. | Colour balance, mixer, sigmoid and the colour conversions with the same bits. D750 CPU export render 728 → 412 ms. [P8-45 Opus] |
| Take `powf`, `expf`, `cbrtf` and `hypotf` from `lx-vmath`. They return exactly what the Windows runtime returns. Never use approximations. | `cbrt` 5.03 → 0.35 ns and `powf` 5.55 → 2.39 ns per value. Checked over all 2^32 inputs for `cbrt`, `exp` and the fixed exponents. [P8-43, P8-45 Opus] |
| In an AVX2 kernel, do not use `array::map`, `array::from_fn`, function pointers, or a closure in more than one place. Write it out with `each3!`, or use an `#[inline(always)]` function. | These can compile as separate functions **without** AVX2, and then every operator is a call. Color Output at 24 MP on one thread: 535 → 38 ms. [P8-59 Int] |
| Check the assembly of every new kernel (command in section 8). The number of calls to `__mm256_` must be 0. | The trap above is invisible in the source and in the tests. [P8-59 Int, P8-62 Sol] |
| Compiler flags are no substitute. | AVX2 and FMA flags alone gained nothing: the loops were scalar and called the C library. Thin LTO with one codegen unit gained nothing either. [P8-43, P8-45 Opus] |
| Copy the minimum and maximum that the **compiled** reference uses. `if a > b`, `fmaxf` and `maxps` differ for NaN and for −0. | `lanes` offers both `max` and `fmax`. [P8-45 Opus] |
| Move everything constant out of the loop: matrices, primaries, table setup, coordinate reductions, per-pixel copies of small arrays. | Sigmoid built three matrices per 1,024-pixel strip, 11,396 times a frame. X-Trans copied a 32-byte hexagon per pixel. [P8-53 Astra, P8-56 Opus] |
| Keep the inputs of an inner loop contiguous: separate planes and rolling rows instead of picking one value out of each RGBA pixel. | X-Trans derivative rows, sharpening mask. [P8-53 Astra, P8-56 Opus] |
| Never walk a picture down one column at a time. Process a block of 16 to 64 columns per step. | Mixer blur rewritten; Mixer stage 119 → 63 ms together with buffer reuse and the vector kernels. [P8-45 Opus] |
| Test a block against the threshold before you do per-pixel work in it. | Highlights checks 16 values at once and skips the rest of the pixel work: D750 export 24.0 → 14.8 ms together with the parallel mask. [P8-62 Int] |
| Watch for subnormal numbers. They are many times slower. | Mixer blur with a radius of 0.02 px: 65 → 53 ms when skipped. The skip (up to 0.05 px) changes values below 1e-13 and was approved by the owner. [P8-45 Opus, P8-48 Int] |

## 3. Memory and caches on the CPU

| Rule | Why, with evidence |
|---|---|
| Cut parallel work into more pieces than there are threads, and give a repeated filter its own scratch planes. | Guided filter of a refined mask, 3.4 MP: 69 → 26 ms with the same bits (256-pixel strips made only 10 jobs). [P8-76] |
| Reuse large planes. A fresh `vec!` costs a page fault for every 4 KB, often more than the arithmetic. | RCD demosaic into fresh memory 60 ms, into a reused plane 23 ms (24 MP); 109 and 41 ms (45 MP). [P8-43 Opus] |
| Lend scratch to tiles from a free list per render, one set per worker. Do not allocate or zero it per tile. | X-Trans tiles, sharpening tiles. [P8-53 Astra, P8-57 Opus] |
| Keep a module's working memory for the length of a drag, not only within one call. Check that a reused buffer is not zero-filled when it grows back. | The Mixer alone, drag step: 22 → 10.4 ms with the same arithmetic. With 8 threads it was as fast as with 32, the sign of a memory limit. [P8-64 Int] |
| Split a module into the part the dragged control changes and the part it does not, and keep the second. | Mixer drag step 43 → 22 ms. [P8-64 Opus] |
| Let frames take turns. The window still shows the old one, so two are enough. Give the memory back when the user stops. | `lx-app/src/worker/recycle.rs`. With the reused sharpening planes and fewer checkpoints: exposure drag at 5760×3240 298 → 245 ms. [P8-57 Opus] |
| Run point stages together in strips of 1,024 pixels, in place where possible. | Each stage used to write its own full picture (389 MB at 24 MP). Export render 412 → 370 ms and one plane less memory. [P8-45 Opus] |
| Run neighbourhood stages in tiles of about 256×128 with a halo, all steps of the module inside the tile. | Sharpening at 11.7 MP, together with the vector `cbrt`: 75.8 → 41.6 ms, same hash. Larger tiles leave the L2 cache. [P8-43 Opus] |
| In a separable filter, keep the horizontal sums of the rows still in use (a small ring per worker). | A Lanczos3 downscale computed each sum about six times. [P8-43 Opus] |
| Pass pictures as `Arc` and do not clone on a cache hit. | [P5-34, P8-31] |
| Use `lx_vmath::stream_copy` only for results above 64 MB that nobody reads right away, and only if it measures faster. | It brought Color Output level with darktable. It did nothing for exposure and was taken out again. [P8-59, P8-62 Int] |
| Do not build a format you do not need. | A JPEG export built a float picture of 389 MB for a file that needs 73 MB of RGB8. [P8-57 Opus] |

## 4. Threads

| Rule | Why, with evidence |
|---|---|
| Use `lx-par` for everything, with all threads. No own thread teams, no limits. | A second team competes with the first. Inside a tile loop, wrap nested kernels in `lx_par::within_tile`. [P8-32] |
| Give the last, incomplete row of tiles to the same parallel call. | X-Trans Markesteijn: 196 → 159 ms (1-pass), 532 → 430 ms (3-pass). [P8-43 Opus] |
| Let the workers write into their own part of the result. No list that one thread collects afterwards. | Highlights gathered 8 million flags on one thread. [P8-62 Int] |
| Choose the number of jobs for small pictures too. A 100% view has few tiles. | A Loupe made 8 jobs for 32 threads. [P8-53 Astra] |
| Keep the order of floating-point sums fixed, so the result does not depend on the number of threads. Test with 1 and 8 workers. | |
| Compression and encoding are part of the action. Work in independent strips, or count first and then write each part at its known position. | TIFF Deflate 3,967 → 761 ms (45 MP, 16 bit) with identical files. JPEG rows and Huffman coding in parallel. [P8-45, P8-56, P8-57 Opus] |
| In a decoder, find the largest independent unit. | CR3 bodies with one tile only scaled once each wavelet subband was its own job. [P7-16] |
| Read a file once and take everything from those bytes. | Folder scan 1.42 → 0.23 s, import 1.71 → 0.26 s (69 RAWs). The price is memory: one whole file per thread. A shared budget of 768 MB (`ReadBudget`) costs no time, 256 MB costs 44 %. [P8-45 Opus, P8-64 Int] |

## 5. Caches, regions and scheduling

- **A filter that needs numbers from the whole photo can still work on the visible region.** Compute those numbers once per photo, keep them,
  and filter only the region plus its reach. First check that they do not depend on the sliders. Profiled denoise at 100 % on 45 MP: GPU 440 → 20 ms and
  5 GB less graphics memory; CPU, together with AVX2 and a kept decomposition, 2,920 → 65 ms. [P8-83a]
- **For an amount that blends two pictures, keep both reduced pictures and blend after the resampler**, if that is linear. AI denoise at 45 MP:
  Fit 149 → 61 ms on the CPU. Keep both on the graphics card and blend there: 100 % 51 → 9 ms. [P8-84]
- **Give the old checkpoint's buffer back before the next blend.** While the cache still held it, reuse never happened: 68 → 51 ms. [P8-84]
- **Check a different summation order against the reference first.** Summing the same terms per row in f64 is more accurate and still moved a
  pixel by 2.6e-5, because the reference loses small terms. [P8-83a]
- **For a filter whose output size changes with every step, keep one input picture at a fixed scale** slightly above the needed one and
  sample straight to the wanted size while dragging; render exactly on release. Angle in Fit at 45 MP: CPU 103 → 60 ms, GPU 18 → 11. [P8-86a]
- **Reuse an input picture when it contains the area needed,** not only when it is equal, and ask for a margin of two demosaic tiles
  during a drag. Angle at 100 %: CPU 79 → 47 ms, GPU 27 → 6. [P8-86a]
- **Give each stage a hash** of everything that affects its result: parameters, blend, profile, size, region, and earlier
  stages. An edit then restarts at the first stage that changed. When you add a control, add it to the hash and write a test
  that changes it. A missing entry shows an old picture. [P8-21]
  There are several stores: `MappedKey` and `mask_base` in the app as well as the pipeline's own. Changing a profile went unseen in Fit
  because one of them was forgotten. Test through the panel, and compare pixels, not only the saved edit. [P8-10e]
- **Keep the sharpened 100 % picture in front of a point-by-point stage** and apply that stage only to the published area.
  A Tone Curve drag on the CPU went from 57 to 7 ms without a new buffer. [P8-81a]
- **A small analysis render must not push the visible picture out of its cache.** Give it a short-lived cache that shares only the sensor
  data. On a 45 MP photo the return to Fit took 182 ms without that and 17 ms with it. [P8-80]
  If the same analysis runs after every edit, keep its small stages between runs and drop only the sensor data: 230 → 14 ms. Do not run
  it at all while the panel that shows it is closed. [P8-81b]
- **Store a checkpoint only where a later edit restarts,** and not where storing costs as much as computing again. The Lab
  plane before the Mixer was dropped for exposure drags. [P8-57 Opus]
- **Cache what depends only on the photo or the profile:** gamut tables, highlight chrominance, colour tables.
  X-T5 100% view on the CPU 48 → 25 ms and Loupe 23 → 8 ms, together with reused scratch and the tighter window. [P8-45, P8-56, P8-59]
- **Render the visible region plus the reach of the filters** for 100% view and Loupe, never the whole photo. Compute the halo from
  the filters and test the seams. Bayer regions start on an even phase; X-Trans full renders use origins on multiples of 96
  and a halo of 54. [P8-32, P8-39]
- **Follow darktable's rounding of regions exactly.** One pixel more or less is a different picture and an unfair comparison. [P8-51]
- **Never start a full-frame prefetch that cannot be cancelled.** It blocks the render the user is waiting for. [P8-43 Opus]
- **Keep only the newest request** while the user drags. Do statistics, scopes and thumbnails when idle, and quick jobs before slow ones. [P8-31, P8-45]
- **An idle window must be idle:** no fast timers. Ours fired 250 times a second at rest, now 30. [P8-45 Opus]

## 6. GPU

| Rule | Why, with evidence |
|---|---|
| For exact rounding use f32 with `filmic::precise_shader` (NoContraction), and correct the division and square root with one `fma` step. | Channel mixer at 45 MP: 51.1 → 1.55 ms, bit-identical on 181 million values. [P8-43 Opus] |
| Keep f64 for what f32 cannot do, such as general powers that need the bits. Do not emulate it with pairs of f32. | Emulation in Color Balance took 1,215 ms, f64 took 19 ms. [P7-17] |
| Take every buffer from the pool. Nothing is created or destroyed per frame. | A new buffer costs about 27 ms per GB. [P8-43 Opus] |
| Borrow an idle larger buffer (`Pool::take_at_least`) for scratch whose old contents do not matter. Never read what you did not write. | First Fit of the D850 uses 0.7 GB less (2.9 → 2.2 GB) and is 15 ms faster. [P8-60 Int] |
| Return scratch to the pool as soon as its last use is submitted. Release idle sensor-sized scratch before the stage pictures are made. | First Fit on the X-T5 needs 2.4 GB, darktable 5.1. It costs up to 14 ms once. [P8-61 Int] |
| But keep what the next frame needs. | The sharpening plane was destroyed after each frame and made again. [P8-45 Opus] |
| Share planes between stages that are never alive together, and make none for stages that are off. | About 9 to 7 planes per export band. [P8-54 Sol, P8-57 Opus] |
| Hand an intermediate picture back to the pool once its last reader is encoded, also in Develop. Keep only the checkpoints an edit resumes from. | D750 first Fit at 4K 1.8 → 1.0 GB, same time. [P8-65 Int] |
| Let a request take an idle plane that is slightly larger, and give buffers back by their own size. | Row padding made planes 0.03 % too small to reuse: the first Exposure edits took 29.7 instead of 24.5 ms. [P8-65 Int] |
| Size scratch by what can happen, not by the simplest index. Lists that exclude each other can share one block. | Highlights scratch D850 856 → 490 MB, D750 first Fit 60 → 53 ms. [P8-63 Int] |
| Render large photos in bands of one height, with halo. Reuse the same buffers for each band and make the last one the same height. | D750 export render 347 → 227 ms, together with small transfer buffers and no waits. X-Trans bands are identical to an unbanded render. [P8-39, P8-45 Opus] |
| Use one encoder and few submissions. Do not wait inside a frame. No timestamps in normal use, only for profiling. | [P8-43, P8-45 Opus] |
| Keep a single submission well below 100 ms on slow hardware. Split long filters. | Windows resets a device that does not answer. [P8-58 Opus] |
| Do not count the wait of a shader's first submission as GPU time. | The driver may finish compiling there: 107 ms of waiting for 0.04 ms of work. [P8-67] |
| Key the camera checkpoint on what comes before it, not on the whole edit. | Clarity kept its demosaic only while Exposure stood still: 219 ms per step at Fit, now 34. Compare the sum of the stage lines with the whole render to find such a miss. [P8-68] |
| Keep a spatial module inside the resident GPU graph. One stage on the host costs two transfers and the CPU stages around it. | Clarity at 100 % on 45 MP: 1,268 → 314 ms, at 2x Fit 104 → 8. Measure the memory of each control alone: Dehaze grew while the combination halved. [P8-69] |
| Keep the result of a slow module that runs before the dragged one, and let it take the place of the input it no longer needs. | Dehaze runs before Exposure: 645 → 6 ms per step at 100 %, no extra plane. [P8-70] |
| In a recursive blur along rows, read the same pixel of several rows directly instead of packing the rows into strips first. | One-channel blur of 2348x1563: 6.58 → 2.34 ms, same bits. Reusing the strip buffers alone did not help. [P8-71] |
| For a sliding box mean, keep the horizontal means in a ring of rows and add whole rows for the vertical pass. No transposes. Run tiles in parallel, not the passes inside a tile. | Dehaze kernel at 2349x1563: 566 → 146 ms, same bits. [P8-71] |
| When a crop moves into a stage, test the size of the stored result as well as its pixels. | A whole render that is cropped afterwards passes every pixel test. The stage log showed 8288x5520. [P8-72] |
| On the CPU, let the instruments refresh rarely during a zoomed drag (once a second), but never stop them. | Their Fit render took 55 to 59 ms out of every second step. [P8-72] |
| For a filter that reads five rows far apart (a dilated wavelet), hand out the rows grouped by their remainder modulo the step, so that neighbouring jobs share four of the five rows. Add up the detail in the same pass as the blur, and let each row carry its replicated edges for the next scale. | Texture, four channels, D750 full size: 2,560 → 352 ms, same bits; darktable 530. [P8-74] |
| If a blend keeps only lightness, compute only lightness. | Texture on the CPU, D850 at 100 %: 2,096 → 264 ms per step. [P8-70, P8-71] |
| When you crop after a whole-picture stage, keep the block phase of the next stage (32 pixels for sharpening). | A larger halo alone did not give the same pixels. [P8-70] |
| Keep separate checkpoints for Fit and for the zoomed view. | With one set, each view throws away the other's demosaic on every step. [P8-67] |
| Show the GPU texture directly. No readback for Fit, zoom or Loupe. | A readback costs 10 ms per region and 47 to 99 ms at 11.7 to 24 MP. [P8-43 Opus] |
| If you must read back, do the last resize and conversion first, use a few small staging buffers, and write into memory that is already in use. | At 50% the export moves 97 instead of 389 MB: 917 → 846 ms (D750), 1,334 → 1,140 ms (D850). [P8-55 Sol, P8-56 Opus] |
| If the wall time of a GPU stage is far above its device time, look for buffers that are created again. Run once with a much larger pool before you touch a shader. | Clarity at 100 %, D850: 11 ms on the device, 206 ms per step. The frame needed a little more than the 3 GB pool. With room: 46 ms. [P8-76] |
| Two picture sizes that take turns need room for both. Drop the longest unused buffers first, not the largest. | The Fit render for the instruments threw away the planes of the zoomed view. All three Presence controls: about 165 → 98 ms. [P8-76] |
| When a picture does not fit in graphics memory, remember that for each kind of picture (Fit, zoomed view, export), and keep the pipe. | Fit and the zoomed view take turns in a drag. With one entry, each clears the other's and the failure repeats every step. [P8-75] |
| Blend masks on the device. Look at old fallbacks again when the kernels they waited for exist. | A masked Exposure copied the 45 MP picture to the CPU and back: 989 of 1,430 ms. With kernels we already had: 445. [P8-77] |
| What a reused checkpoint keeps, the next history must clear. Test masked, plain and masked again on one pipe. | Masks of the last history stayed on the reused mosaic. [P8-77] |
| Do not upload a finished host picture just to run one step on the GPU. | Upload and GPU resize 143 to 309 ms, host resize 43 to 60 ms. Reverted. [P8-58 Opus] |
| Avoid passes that only copy. | |
| Add each new pipeline to the prewarm list in `gpu/pipe/rcd.rs`. | Otherwise the first use of the control waits for the shader compiler. |
| When one plane does not fit a buffer, work in bands on the tile grid of the demosaic and sample them with the resize plan of the whole picture. Put the size check in the stage that needs the plane, not at the door. | 151 MP: every GPU route was refused by one early check. Bands give the same bits as the whole plane. [P8-78] |
| Take size limits from the device, not from a constant. Return an error and let the CPU take over when a picture does not fit. | A fixed 8,192 px sent large photos to the CPU without need. The real limit is one plane per binding, about 134 MP. [P8-58 Opus] |

## 7. Tried, and not worth trying again without a new reason

- Compiler AVX2 flags alone, thin LTO, smaller RCD batches for the fast and slow cores.
- Dropping the Mixer and sigmoid checkpoints during drags (103.6 against 104.4 ms, measured before the vector kernels).
- A second thread or queued copies to read one export band while the next renders (237 against 231 ms).
- Streaming stores for exposure. Writing the 8-bit picture inside the sharpening tiles (43.8 against 41.6 ms).
- A 64-bit bit buffer in the CR3 decoder. Panasonic V4 decoding in 16 KB blocks.
- Workgroups along the rows for the Exposure shader (0.041 → 0.038 ms, darktable 0.031 ms).
- Half-float working buffers (precision). `MAPPABLE_PRIMARY_BUFFERS` (slow on discrete cards).
- Reduced or stretched previews. The owner does not want them.

## 8. Measuring

1. **Same work.** Compare the regions, parameters, input and output of both programs, and only then the time. Use `bench/p859/run.py`:
   `whole` for user actions, `cpu-modules` for modules alone. Without that proof, publish no comparison.
2. **Same picture.** At most 1e-5 linear, one 16-bit code, or a colour difference below 0.5. Where darktable's OpenCL picture differs from
   its own CPU picture, judge ours by the CPU picture (`--cpu-reference`). [P8-61]
   Compare pictures before JPEG encoding. One 16-bit code can flip a quantized coefficient and change a whole block. [P8-63]
3. **Same program name.** NVIDIA keeps compiled shaders per program file. A renamed copy compiles them again and looks 1.5 to 3 times slower.
   Put the two builds in folders `a/` and `b/` under one file name. We fell for this twice. [P8-45, P8-61]
4. **Alternate** the two builds, at least seven pairs, and report median and range. If the ranges overlap, the result is "level".
5. **No GPU timing inside an agent sandbox.** It showed 152 ms for a render that takes 57. The integrator runs GPU rows outside. [P8-59]
6. **One heavy job at a time,** and not while the owner uses the PC.
7. **Measure the app's own path:** the default engine, the real window size, default sharpening on. A module can be fast alone and
   slow in its place. An export with sharpening takes another route than one without. [P8-56]
8. **Take the stage apart** before you name a cause: allocation, page faults, waiting, arithmetic, copying. `LX_PIPE_STAGE_MS=1` prints the CPU stage times,
   `LX_PIPE_MEMORY=1` every GPU pool allocation.
   Time a GPU module through the call the app uses. Highlights went out in many submissions in the test and in one in the app: 3.7 against 3.0 ms. [P8-77]
   Check that a comparison reads two files of the same kind. We compared Lab with RGB once and saw a difference that was not there. [P8-77]
9. **Memory counts.** Report peak process memory and peak graphics memory next to the time.
10. **Drag at every zoom, with other edits active.** Fit, 1.2x, 2x and 100 %, each plain, with a Mixer edit, a mask and Clarity
    (`bench/p844/zoom_drag.sh`). Fit took 5 ms while 100 % with a Mixer edit took 1,177. Record the rendered size at each stop. [P8-67]
    The test computer switches between two speeds by itself: the same program gave 60 ms and then 130. Alternate old and new, look at every
    single value, and repeat with more pairs when they fall into two groups. [P8-33]
11. **A fresh settings folder for every run.** A saved edit from the run before changed the "plain" rows. [P8-67]
12. **Test noisy frames of camera size, through every route.** Small smooth test pictures hide sampling faults. Use Fit at uneven sizes, a 100 %
    region, the Loupe, `StockCache::render_window` over the whole frame, strips, GPU bands, and full and half export. [P8-10b]
    The fine grain of the RCD demosaic depends on where its window starts: odd or even, and which 92-pixel tile. Align the window to the tiles.
    Fit sizes must include odd widths and heights, at 1 and at 8 workers. For RGBA pixels use `par_bands_mut` with the channel count. The chunk
    size of `zip_chunks_mut` counts floats, and can cut a pixel in half. [P8-10d]
13. **Write down what did not help,** with its numbers, and take the code out again.

Assembly check for a kernel crate:

```sh
cargo rustc --offline --release --lib -p <crate> -- --emit=asm=<D:/…/kernel.s> -C codegen-units=1
grep -cE 'call.*__mm256_' <D:/…/kernel.s>     # must print 0
```
- **Benchmark the plain case first and take the app's own route,** its separate camera for the 100 % view included. A benchmark that ran plain
  Exposure after the geometry cases showed 29 ms where the app needs 7 to 9. [P8-86a]
- Do the analysis behind a button when its panel opens and the app is idle, with its own cancel token, so the press only solves and draws.
  Queue it with the advice searches. Auto perspective on an X-Trans 40 MP file, GPU: 427 → 72 ms. [P8-86b]
- Do not prepare the 100 % view while a panel forces the whole photo on screen. It held the worker for about 0.3 s exactly when Auto was
  pressed. [P8-86b]
- **Measure other sliders with the new effect switched on.** Glow Amount took 6 ms at 100 %, but Exposure with Glow on rendered the whole photo
  again at every step and needed 5.5 GB. A picture of 2048 px for the spread: 3 GB and 25 ms. [P8-88]
- A last pass such as grain must work on whatever GPU frame comes out. Returning to the CPU for "special" cases (masks, Clarity, full
  quality) hides behind a fast benchmark of the plain case. [P8-88]
- **A short drag after a pause measures the clock of the graphics card.** Eight steps after 1.5 s idle gave 10 to 14 ms, with every stage exactly
  twice as slow, also stages the change does not touch. In a drag of 250 steps it is 3.9 ms after the first 20 steps, level with before. Use at
  least 100 steps and print every tenth. [P8-89]
- **An early return for a cache hit must still run the stages behind it.** A hit on the fringe correction returned before Dehaze, so Dehaze
  disappeared on the second view. Test every new cached stage with the next stage switched on, and look at the second picture, not the first. [P8-89]
- **Averaging grids start at the photo's corner,** also in a cropped photo. Starting them at the crop changed 40 % of the pixels visibly. [P8-89]
- **Compare graphics devices by object, never with `==`.** wgpu compares numbers that repeat between instances, so a sensor buffer of one device
  was used on another and the export came out black. [P8-89]
- **A comparison with "the CPU" must say so.** An export called without a GPU opens one of its own. Set `LX_GPU=off`. [P8-89]
- When a kernel compares a pixel with its own average, first measure how far the CPU moves if its input changes by one rounding step.
  The GPU cannot agree more closely than that. [P8-89]
- **Fit bounds turn with the photo.** The GPU fitted an upright photo before turning it and rendered up to 2.25 times the pixels shown. A test that
  only compares pictures of equal size skips this without a word: compare the sizes too. [P8-90]
- **A turn that reverses an axis starts at the far edge of the rounded size.** That edge can be one pixel beyond the picture. Leaving it out moved
  the GPU picture by one pixel at some window sizes only. Test all eight orientations at several sizes. [P8-90]
- **Grain goes on once, last.** The CPU picture handed to Defringe already had grain, and the GPU route added it again. A helper that hands out an
  intermediate picture must stop before the last stage. [P8-90]
- **Copied settings reach every kind of file.** A sensor correction copied to a file without a sensor mosaic made the CPU render fail. Run new raw
  stages over the list of camera files, not over three photos. [P8-90]
- **Measure a slider at Fit and at 100 %, on both devices, before calling it done.** AgX takes 4 ms at Fit and 289 at 100 %, because its 100 % view
  renders the whole photo. [P8-90]
- **Time the preparation on the CPU apart from the GPU work.** Filmic at Fit took 220 ms on the GPU and 74 on the CPU. 156 ms of it was a lookup
  table rebuilt for every step because its start moved by a few float codes. Round the stored range outwards, keep the shader's limits exact and
  reuse the table: 9 ms. [P8-92]
- **Point operations need only the window.** AgX, plain Filmic and plain Base curve were missing from the list of stages a 100 % window accepts, so
  each step rendered the whole photo: 289 to 498 ms, now 7. Check that list when a stage gets sliders. [P8-92]
- **Keep what a slider does not change.** Defringe measured the whole photo again for a change of amount. With its input, its blurs and its average
  kept, a step takes 27 to 33 ms instead of 1,500. [P8-92]
- **A window of a cropped photo sharpens at the scale of the whole photo.** Assuming scale 1 gave a visible difference (0.94) although all sizes
  agreed. [P8-92]
- **Test windows of a crop at its corners, after an uncropped view, and with every sensor correction.** The middle of a crop hides a wrong tile grid,
  and a fresh document hides a wrongly reused sensor picture. [P8-92]
- **A guide made from the whole photo needs one slot per view.** With one slot, Fit and 100 % threw out each other's guide at every switch. Two slots
  keep both. [P8-91]
- **Time the sliders around a new stage, not only its own.** Structure's own drag was fast while Exposure took 343 ms, because its guide was built after
  Exposure. Moving the gain behind the guide gives 9 ms. Then check every stage in between: Blacks and Whites depend on exposure too. [P8-91]
- **A stage that cuts the picture must pass on where the part lies.** Dehaze filters the whole photo and hands on the visible part. Structure, Vignette and
  Glow took that part for the top left corner. Ask of each new stage: does it need its place in the photo, and who tells it? [P8-91]
- **Test pairs of edits, not only each edit alone and all together.** "All" switched the shortcut off that was wrong with two edits. [P8-91]
- **Keep finished work per scale, and test a zoomed drag with the new edit present.** A zoomed drag refreshes Fit four times a second. Repairs had one
  slot, so Fit and 100 % threw out each other's 50 repairs: every slider took 380 ms at 100 %, while the engine alone measured 12. With two slots it
  takes 11. The same mistake as in P8-91: run `repair_pointer_bench` or a copy of it, through the complete window, for each new stage. [P8-93]
- **A scaled tile must use the sampling positions of the whole picture.** Resampling a repair's own rectangle from its own corner shifts it by part of a
  pixel. [P8-93]
- **Trace what a repair reads backwards.** A source can lie outside the window and inside an earlier repair. Collect the needed areas from the last
  repair to the first, then compute only those. [P8-93]
- **Test moving and deleting an edit on views that are already open,** against a freshly opened photo. Stale pictures only show there. [P8-93]
- **Draw a long outline as one path.** One element per line piece was rebuilt at each mouse move. Thin out the recorded points too: a tenth of the
  brush radius is enough. [P8-93]
- **Keep a large model loaded between uses, and time the second use.** AI Remove took 14 s per spot, of which 3 were the AI. The rest was
  reading the 5.5 GB file again to check it, and loading it. Checking once per run and keeping it on the card for 45 s, if 12 GB are free,
  makes the second spot 3.1 s. Ask the card for its free memory; the total says nothing about other programs. [P8-94]
- **Show progress for anything over a second.** Downloads and AI steps report through one callback that the panel reads. [P8-94]
- **Count pixels, not window size, before calling something slow.** The panels keep their size, so a window of 9 times the area renders 14 times the
  pixels in Fit. [P8-95]
- **Large scratch that is dropped after each step costs more than its allocation.** The Mixer freed 1.2 GB per step above 8 MP: 356,000 page faults
  and 56 ms for the release alone. Limit kept results and kept scratch separately, and release scratch after the drag. [P8-95]
- **Two Lab stages with point operations between them:** convert and run those in strips in one pass if nothing needs the RGB picture in between.
  Clarity, Texture and Dehaze at 100 % went from 535 to 438 ms. [P8-95]
- **Look at idle memory first.** With Clarity 1.8 GB of the pool was in use and 4.8 idle: every zoom stop has its own buffer sizes. The pool now
  remembers what the last frames of each view used and drops the rest. Fit and the zoomed view are remembered apart, or they evict each other. [P8-96]
- **A borrowed larger buffer is fine for scratch** if the shader takes the size from its parameters and not from `arrayLength`. Use `pooled_at_least`,
  and recycle it at its own size. [P8-96]
- **Fill reused buffers with NaN in a test run** (`--features gpu-memory-test`, `LX_TEST_POOL_NAN=1`). `LX_TEST_CARD_GIB` simulates smaller cards;
  `bench/p896/memory.py` runs both photos through every zoom stop. The first Fit refresh of a zoomed drag can come as late as step 37: judge new
  buffers over the last 50 of 100 steps. [P8-96]
- **Measure every filter with a crop and with a quarter turn as well.** Each filter was fast alone and each crop was fast alone. Together they took up to
  140 times as long, because several conditions sent the whole photo through. `LX_ZOOM_EDITS` takes combinations such as `crop+clarity`. [P8-97]
- **A window in front of a turn is cut in the camera's axes, one behind it in the photo's.** Dehaze runs before the turn: its tiles and its final cut
  use the turned-back rectangle, Structure, grain and vignette the displayed one. [P8-97]
- **Correct the lens before you cut a window.** A cut taken first has lost the pixels that the correction reads. Test every window route with a lens
  profile, without a crop too. [P8-97]
- **A cancelled render must return its buffers too.** A plane that is dropped instead of recycled stays in the pool's count. After ten edits the pool
  evicted everything it could have reused. `superseded_renders_return_every_plane` cancels at every check point and compares the count. [P8-98]
- **Time a long series of edits and a fresh process.** If they differ, look for a leak before you blame the edit. [P8-98]
- **Print the size of the picture a window test compared.** A test passes just as well when the route quietly rendered the whole photo. [P8-98]
- **A selection has to be exact on both sides.** Dehaze took its light from a quick-select that can miss the rank, the GPU from the exact one. A turned
  photo showed it. Use `select_nth_unstable_by`, and keep the shipped selection for the reference render only. [P8-98]
- **Count the samples a reverse scan really needs.** The blur's workgroup held its warm-up samples as well. Streaming those and writing the result
  straight from the reverse scan cut workgroup memory from 32 to 16 KiB and the Mixer on 45 MP from 181 to 121 ms of GPU time. [P8-99]
- **Let a point pass write the products the next pass would compute.** It saves reading the picture again, 1.1 GB per frame in the Mixer. [P8-99]
- **A filter that reads the whole photo rarely needs all of it exactly.** Far from the view, Clarity only reads coarse averages. Running the Mixer
  at full size near the view and at a quarter of the size beyond it took a 45 MP step from 211 to 88 ms. Add the *change* of the small picture to the
  full one. Scaling by the ratio instead gave visible errors. Use such a picture only during a drag, mark it, and render the exact one afterwards. [P8-100]
- **`par_bands_mut` leaves out an incomplete last group.** Use the row or the pixel as the group, never a fixed block such as 4,096. [P8-100]
- **A new GPU test adds load to the tests that run beside it.** The 100 ms batch limit then fails in the others. Run heavy GPU checks one after another. [P8-100]
- **Filters before the perspective step need the input of the complete crop, the warp only the visible part.** Keep the filtered camera picture and
  sample just the window from it. That took a straightened 45 MP photo with Dehaze from 1,231 to 7 ms. [P8-101]
- **A wide filter carries a different border far inwards.** Noise reaches 254 pixels. An area cut from a larger demosaic does not equal the same area
  demosaiced on its own, so start from the input the whole render uses. Test corners right after an uncropped view. [P8-101]
- **Compare the same cache state in cancellation checks.** Two identical Dehaze requests keep less than two different ones. [P8-101]
- **When a local filter needs one number from the whole photo, measure it on the card.** Render everything there, read back the sums of small
  tiles and the visible part, and correct that on the CPU. Defringe with Dehaze at 100 % went from 1,342 to 60 ms. Sampling 10 of 46 MP was
  still off by up to 2 %. Fringes are rare and sit together, so samples miss them. [P8-102]
- **Name the engine in an offscreen test.** Without `LX_TEST_RENDER_ENGINE=native-vulkan` the headless app renders on the CPU, and a test of a GPU
  route then checks something else. [P8-102]
- **Count what goes into a GPU pass, too.** A mask step reported zero bytes read back and still uploaded 208 MB each time. Keeping only the mask's
  coverage on the card took it from 134 to 17 ms in a 5760x3240 window. [P8-103]
- **Do not let the instruments use the picture's worker.** A full Fit for the histogram beside a zoomed drag made single steps four times as
  long. A small real render in its own document fixed that, and it must stay alive between drags, or each one starts cold. [P8-103]
- **Never repeat slider values in a refresh test.** Thirty values in a cycle lined up with the refresh interval, and half the updates drew the
  same histogram. Give each run an empty data folder as well: a saved edit made one photo twelve times slower. [P8-103]
- **A recursive blur forgets where it started.** With a sigma of 1 pixel, starting 16 samples early leaves an error of 4e-12. A chain of such blurs
  can run in tiles with the same bits as scans over the whole picture. The Mixer went from 947 to 705 ms per step in a 5760x3240 window and no
  longer needs gigabytes of planes. Measure the overlap: at small tile sizes it is the next limit. [P8-104]
- **Hand a second render the camera data that already exists, and check that its size can use it.** Sharing the data alone saved nothing, because
  the resampler only accepted it for warped photos. [P8-104]
- **Stream rows through a chain of filters instead of overlapping tiles.** Column strips 192 pixels wide, every plane a ring of 8-row bands,
  downward recursions running on and upward ones restarting 20 sigma ahead: the Mixer alone at 25 MP went from 544 (tiles) to 170 ms. Keep the
  planes of one worker near half its second-level cache. 256 pixels instead of 192 took 220 ms. [P8-105]
- **Flat areas are the hard case for a restarted recursion.** Over equal values it can settle on either of two neighbouring floats. Detect them
  and use the older route there. [P8-105]
- **One logarithm serves x^y and x^-y**, and it is half the work of a power. [P8-105]
- **A whole-photo statistic does not need a whole photo in memory.** Run the finished stages in strips, keep the sum and the visible part. Defringe
  on a cropped 45 MP photo went from 1,034 to 279 ms per step, with the bits of the full render. [P8-106]
- **Work prepared in advance can push out what the next step needs.** A full picture rendered for a possible Loupe cost one later step a second.
  [P8-106]

## 9. Checklist for each new module

Copy this into the result file and answer each line with a number, "yes", or a reason.

- [ ] Parity suite green before and after the optimisation, same tolerances, 1 and 8 workers.
- [ ] CPU kernel on `lx-vmath` lanes, with a test that eight pixels match one by one, NaN and −0 included.
- [ ] Assembly check: 0 calls to `__mm256_`.
- [ ] No large allocation per frame, tile or band, CPU and GPU.
- [ ] No serial part over the whole picture. Time with 1 and with 32 threads.
- [ ] Neutral settings skip the module completely.
- [ ] Point operation: joins the strip walk. Neighbourhood operation: tiled, halo computed and seams tested.
- [ ] Parameters are part of the stage hash, with a test that a change shows. State outside the module values, such as a profile, must
      also be in the keys of the presence and local-mask previews (`CheckpointKey`). [P8-10b]
- [ ] Works for Fit, 100% region, Loupe, export in bands, resized export, crop and rotation, on Bayer and X-Trans.
- [ ] GPU twin wired into the app, f32 unless proven necessary, buffers from the pool, pipeline prewarmed, no readback.
- [ ] CPU, GPU and memory compared with darktable on the same work (the integrator runs the GPU rows). Every gap listed, with its cause if known.
