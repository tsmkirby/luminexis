# P8-43: performance audit of our pipe, with darktable 5.6.2 beside it

Tree read: `C:\Dev\LUMINEXIS-ourpipe` f8ed6f4 (round 5). darktable: `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\src`. No product file was changed.

**P** = `luminexis/crates/lx-pipe/src`, **A** = `luminexis/crates/lx-app/src`, **O** = `ports`, **DT** = darktable `src`.

Every figure carries one mark:

- **MEASURED**: my benches (`D:\Dev-temp\luminexis\P8-43`: `gpu.log`, `cpu-sse2.log`, `cpu-avx2.log`, `cpu-two.log`), or an existing log that is named.
- **DERIVED**: follows from source plus a measured unit cost. Not run in the product.
- **GUESS**: neither.

Corrections to the brief:

- The CPU is an **Intel i9-13900K** (8 P-cores + 16 E-cores, 32 threads, no AVX-512, 36 MB shared L3), not a Ryzen. There are no CCDs to plan around. Fast and slow cores are the thing to plan around.
- darktable's Windows build is SSE2 (`__DT_CLONE_TARGETS__` is off on _WIN32, DT common/darktable.h:148). It has no AVX advantage to copy.
- The darktable ratios are withdrawn (P8-44). Nothing here is ranked on them. darktable's "zoom region" 102/164 ms was a Fit-size render (DT imageio/imageio.c:1027).

**Is the pipeline fundamentally flawed, or is the testing?** Both contributed, and neither means a redesign. The tests compared unlike work. In our pipe I found two large GPU costs that have nothing to do with picture maths: a module computed in f64, and gigabytes of graphics memory allocated afresh per render. On the CPU, the hot pixel loops run one value at a time through C library calls.

---

## A. The ten changes, in the order I would do them

| # | Change | Side | Expected gain | Basis |
|---|---|---|---|---|
| 1 | Channel mixer: f32 with NoContraction and corrected div/sqrt instead of f64 (C1) | GPU | 51.1 → 1.55 ms at 45 MP, 14.1 → 0.40 at 11.7 MP, 2.97 → 0.07 at 2.5 MP. **Bit-identical on 181,764,096 lanes** | MEASURED, stand-alone copy of our shader |
| 2 | Stop allocating large GPU buffers per frame and per size change (C2) | GPU | about 27 ms per GB allocated: ≈10–15 ms per drag frame at 11.7 MP, ≈40 ms per zoom region, ≈300 ms on an unbanded 45 MP render | unit cost MEASURED, totals DERIVED |
| 3 | First zoom: one region request, no full frame ahead of it, visible rectangle first (C3) | both | GPU 463/706 ms → about 40–60 ms | DERIVED; first Loupe through the same region code is 37/44 ms MEASURED (r4) |
| 4 | Keep zoom and Loupe on the GPU: no float readback, no CPU encode, no re-upload (C4) | GPU | 10 ms per region, 47–99 ms per 11.7–24 MP | readback MEASURED |
| 5 | Vector `cbrt` with UCRT's exact arithmetic (C5) | CPU | colorin + rgb→Lab are 43 of 128 ns/px in the point chain; the sharpening entry has three more cbrt per pixel | **bit-identical over every positive normal f32**, MEASURED |
| 6 | Sharpening in fused 256×128 tiles (C6) | CPU | 75.8 → 41.6 ms at 11.7 MP, bit-identical | MEASURED |
| 7 | Vector `powf` with UCRT's exact arithmetic, SoA sigmoid / mixer / colour balance (C7) | CPU | see `powf` 5.55 → 2.39 ns per value | see C7 |
| 8 | X-Trans detail region on GPU and CPU (C8) | both | X-T5 first zoom 743 → roughly a quarter of the render work | DERIVED |
| 9 | Remove GPU waits: production timestamps, RCD every 8 batches, highlights every step, display hash (C9) | GPU | a few ms per drag, 10–25 ms per full demosaic | DERIVED |
| 10 | Reuse host pages for full-size planes (C10); X-Trans last tile row in the pool (C11) | CPU | RCD 60 → 23 ms (24 MP), 109 → 41 (45 MP); Markesteijn 196 → 159 and 532 → 430 ms | MEASURED |

Items 1, 2, 5 and 6 are independent, low risk, and leave the picture bit-identical. Do them first and measure before touching anything structural.

---

## B. Counts

### B1. Our unit costs (MEASURED)

| Item | Cost |
|---|---|
| Point chain, one thread, per pixel | exposure 1.2, colorin 22.5, Lab→RGB 1.7, mixer 40.0, sigmoid 39.0, RGB→Lab 20.7, colorout 3.4 = **128 ns** |
| colorbalancergb, one thread, per pixel | **263 ns** (twice the rest of the chain together) |
| Point chain, 32 threads, 11.7 MP | 103.6 ms (1,500 ms of core time) |
| Same source built with AVX2+FMA+BMI2 flags | 103.9 ms: **no gain**, because the loops are scalar and call libm |
| Sharpening, 11.7 MP | 75.8 ms |
| Display encode / FNV hash, 11.7 MP | 4.8 / 1.7 ms |
| RCD alone, warm output | 23 ms (24 MP), 41 ms (45 MP) |
| RCD alone, fresh output buffer | 60 ms, 109 ms |
| 178 MiB plane, fill fresh and free / fill warm | 10.4 / 4.4 ms |
| GPU: 8 × 178 MB buffers, create and first use / reuse / drop | 38.5 / 0.1 / 10 ms |
| GPU readback 24 MP: copy+map / single-thread `to_vec` / 16-thread copy into warm memory | RGBA32F 36 / 53 / 12.6; RGBA16 20 / 27 / 6.8; RGBA8 9.5 / 12.6 / 3.3 ms |

### B2. One slider step at Fit, Bayer (DERIVED from source)

"px" is Fit pixels. RGBA f32 = 16 B.

| | Ours CPU, exposure | Ours CPU, contrast | darktable CPU (export pipe) | Ours GPU, exposure |
|---|---|---|---|---|
| Resumes from | camera RGB | mixer checkpoint | its cache line, if hit | grouped camera image |
| Passes over the picture | 1 fused strip pass + about 8 in sharpening + encode + hash | same, shorter chain | 1 per module + 1 per colour-space conversion | 1 dispatch per stage |
| Fork/joins | 1 + about 8 + 2 | same | about 8 | – |
| RGB↔Lab conversions | 4 (colorin/Lab→RGB, RGB→Lab/colorout, RGB→Lab→RGB in sharpening) | 2 | 2 | 2 |
| Bytes stored per px | 64 (3 checkpoints + output) + about 60 in sharpening + 4 | 48 + 60 + 4 | 16 per module | about 12 × 16, plus about 32 fresh in sharpening |
| Fresh large allocations per step | Lab, USM, luma, response, mask, linear output, display buffer | same | cache lines reused | 5 sharpening buffers, linear snapshot, texture |
| Copy-only passes | 0 | 0 | 0 | about 5–8 (C12) |
| Submits / waits | – | – | – | sharpening + tail + hash; 2–4 waits |
| Hash calls over the history | about 20–30 | same | about 1 per module | 3 |
| UI hand-off | 1 ms poll in the harness, repaint of the window | same | not in the CLI figure | texture hand-over |

Other steps:

- **Colour band**: resumes at colorequal. Its neighbourhood part (Scharr, guided filter, finish) recomputes. 98–112 ms CPU, 20–22 ms GPU at 1169×782 (P8-24 result, MEASURED there).
- **Sharpening**: resumes at stock output; only the sharpening passes run. CPU is right here. The GPU also restores the frame by a copy.
- **Mask** (non-exposure, P8-37 path): walks the CPU stock history with host GPU twins, so every supported stage uploads and reads back. That is the next thing to replace after the list in A.

### B3. Cold and large cases

| Case | Ours | darktable |
|---|---|---|
| First Fit GPU, D850 | run 122 ms, of which GPU stages sum to about 21 ms (log `after-f8`, MEASURED). The other 100 ms is not computation | full demosaic, then downscale, same as ours |
| Full frame GPU, D850, unbanded | run 416 ms, stages about 107 (mixer 61.7), readback 197 ms (same log) | tiles only when memory requires it |
| Region GPU, D750 | run 58 ms, stages about 15 (mixer 8), readback 9.7 (same log) | requests the ROI and grows it after a pan |
| RCD GPU, 24 / 45 MP | 91 / 169 batches × 6 steps = 546 / 1,014 dispatches, 12 / 22 blocking waits | one queue, finish at the end |
| X-Trans zoom | whole photo, always | ROI |
| Loupe | region (GPU, Bayer), else whole photo | none |
| Export | bands above 16 MP; linear float back to host; host colour transform and encode | whole frame, module by module; 8-bit gamma on CPU |

---

## C. Findings

### C1. GPU channel mixer runs every operation in f64: MEASURED, do this first

**Where:** `P/gpu/pipe/cmte.rs:42-73` (`cm_wgsl`) replaces `hmul/hadd/hsub/hdiv/hsqrt` of `P/gpu/channelmixerrgb.wgsl:309-313` with `f32(f64(a) op f64(b))`. The pipeline goes through plain `create_shader_module` (`cmte.rs` about 455-515); only `toneequal` takes the NoContraction route.

**Why it was written so:** without NoContraction the driver may fuse multiply and add, which changes bits. The bench confirms it: plain f32 differs in 65 % of lanes, by at most 3.1e-6.

**Why it is slow:** the RTX 4090 runs f64 at 1/64 of the f32 rate ([Tom's Hardware, citing NVIDIA's whitepaper](https://www.tomshardware.com/news/nvidia-reveals-secrets-of-ada-lovelace-gpus)). wgpu's own `SHADER_F64` documentation warns of 16–64×.

**Replace with:**

```wgsl
fn hmul(a: f32, b: f32) -> f32 { return a * b; }
fn hadd(a: f32, b: f32) -> f32 { return a + b; }
fn hsub(a: f32, b: f32) -> f32 { return a - b; }
fn hdiv(a: f32, b: f32) -> f32 {
    let q = a / b; let inv = 1.0 / b;
    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38
        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {
        return fma(fma(-q, b, a), inv, q);
    }
    return q;
}
fn hsqrt(x: f32) -> f32 {
    if (!(x > 0.0)) { return x; }
    let y = sqrt(x);
    return fma(fma(-y, y, x), 0.5 / y, y);
}
```

compiled through `filmic::precise_shader` (`P/gpu/pipe/filmic.rs:385-505`), exactly as `rcd.wgsl` and `capture_sharpen.wgsl` already are. The Vulkan specification requires 32-bit OpFAdd/OpFSub/OpFMul to be correctly rounded; OpFDiv may be off by 2.5 ULP, hence the residual step ([SPIR-V environment appendix](https://docs.vulkan.org/spec/latest/appendices/spirvenv.html)). `fma` is only specified as "inherited from multiply then add", so the div/sqrt correction is proven on this NVIDIA driver, not by the specification.

| Size | f64 today | f32 NoContraction | Lanes that differ |
|---|---|---|---|
| 1920×1280 | 2.97 ms | 0.067 ms | 0 of 9,830,400 |
| 4178×2793 | 14.14 ms | 0.396 ms | 0 of 46,676,616 |
| 8256×5504 | 51.10 ms | 1.545 ms | 0 of 181,764,096 |

The bench used the default path (CAT16, version 2, clip, gamut 1) on noise input.

- **Affects:** every GPU drag above the mixer (at 5760×3240 it is about a third of the frame), zoom regions, full renders, export.
- **Keep:** the f64 `exp_cw/ln_cw` for gamut exponents other than 1.
- **Metal and adapters without SHADER_F64:** they take `ieee_pin` through workgroup atomics plus double-float code. Not measured. Look for a precise-math compile option there before relying on that path.
- **Same pattern to check next:** `cmte.rs:76-103` (toneequal div/sqrt/log2), `filmic.rs:375-379`, `P/gpu/pipe/stages.rs:28` (`sqrt_cpu`), `ucs_math.wgsl` (colour balance, colorequal), `agx_f64.wgsl`. Single divisions and roots can use the forms above. f64 table code for powf must stay unless proven equal.
- **Proof:** the existing mixer twin tests, plus a bitwise old-against-new test over the default, grey, Bradford, XYZ and RGB kinds. **Risk** low. **Effort** hours.

### C2. Fresh GPU memory per frame and per size change: unit cost MEASURED, totals DERIVED

Creating 8 × 178 MB buffers and touching each once costs 38.5 ms, against 0.1 ms for reuse; dropping them costs another 10 ms. That is about 27 ms per GB. The figure includes wgpu's zero fill on first use.

**Per frame (11.7 MP):**

- `P/gpu/pipe/capture_sharpen.rs:181-425` creates USM output (16 B/px, though compose reads only L), vertical, luminance, gain and response (4 B/px each) with `device.create_buffer`, outside the pool. That is 375 MB, so about 10 ms plus about 2.5 ms to free.
- `snapshot_linear` (`native.rs:496`) keeps a new 16 B/px buffer per shown frame, and `display_texture` (`mod.rs:997`) a new texture. About 6 ms more.

**Per size change:** `ensure_images` (`mod.rs:1265-1284`) destroys all images and calls `drop_idle`. The pool matches exact byte sizes only.

**The totals fit existing logs:**

| Case | Planes × size | Predicted | Run minus GPU stages in the log |
|---|---|---|---|
| D850 full, unbanded | about 15 × 732 MB = 11 GB | 297 ms | 416 − 107 = 309 ms |
| D750 region | about 15 × 94 MB = 1.4 GB | 38 ms | 58 − 15 = 43 ms |

The agreement supports the explanation; it does not prove it. Confirm with one trace that times `ensure_images` and first use.

**Change:**

1. Take the sharpening scratch from the pool, and store USM as one float per pixel (375 → 234 MB).
2. Replace exact-size matching with size classes: hand out any idle buffer that is large enough and bind only the range needed. Every shader already takes width, height and stride from its parameters. Check the ones that use `arrayLength`.
3. Keep Fit and detail as two slots of the same arena instead of destroying one for the other. That also keeps the Fit prefix alive, so zooming out does not demosaic again.
4. Ring of 3 snapshot buffers and textures, reused when their `Arc` count drops to one.
5. Reserve and touch the arena in the background after start-up.

Output is unchanged provided no shader relies on zero-initialised contents. **That is the one real risk:** run the suites once with a debug mode that fills recycled buffers with NaN. **Effort** 1–2 days.

wgpu's `MemoryHints` will not solve it: they set the block sizes for sub-allocated resources, and resources that do not fit typically get a dedicated block ([documentation](https://docs.rs/wgpu/30.0.2/wgpu/enum.MemoryHints.html)).

### C3. First 100 % zoom and panning: see section F

### C4. Zoom and Loupe go GPU → CPU → GPU: readback MEASURED

**Where:** `A/worker.rs:1298-1350` → `develop_view` (`A/worker/native.rs:473`) → `render_detail` (`P/raw_prefix/gpu.rs:237`) reads linear RGBA32F to the host; `A/loupe.rs:71` encodes it on the CPU in 64-row chunks, each with `write_texture` and an empty submit. The pipe already runs on the GUI's device.

**Change:** encode with the existing `display.wgsl` into a texture, and keep the linear pixels behind a lazy snapshot, as Fit does with `snapshot_native_for_display` (`native.rs:489`).

- **Saves:** 9.7 ms on a 24 MP camera's region, 99 ms + encode on a full 24 MP frame, 197 ms at 45 MP (logs).
- **Same output:** Fit already uses this encoder. Compare RGBA8 bytes old against new, including the 4096-entry table's rounding.
- **Risk** low to medium (consumers that expect `photo.linear()`). **Effort** a day.

Where a host copy is truly needed (export), copy the mapped range in parallel into reused memory: 53 → 12.6 ms for 24 MP float, MEASURED. Round 5's `read_native_rows` does the parallel copy; `read_native_linear_rec2020` (`native.rs:559`) and the snapshot closure still use `to_vec`.

### C5. `cbrtf` called per value: MEASURED bit-identical replacement

**Where:** `O/lx-op-colorin/src/lib.rs` `xyz_to_lab` (colorin and `linear_rgb_to_lab`), and `P/sharpening.rs` `render_rows` (`v.cbrt()`). Nine library calls per pixel per exposure step (three in colorin, three after sigmoid, three in sharpening), and each one blocks vectorisation of its loop.

UCRT's `cbrtf` is a short sequence of f32 add, multiply and divide with integer exponent handling, already written out in `P/gpu/ucrt_math.wgsl:261`. As a branch-free Rust loop over `[f32; 8]` it equals UCRT **for every positive normal f32** (exhaustive test, 0 differences). The Lab branch only uses it above 216/24389, so zeros, denormals and negatives never reach it.

Cost per value, MEASURED: UCRT 5.03 ns, vector form 0.73 ns in plain SSE2, 0.35 ns with AVX2. No new CPU requirement is needed for most of the gain.

The Rust function is `cbrt_v` in `D:\Dev-temp\luminexis\P8-43\src\luminexis\bench\src\bin\two.rs`. On Linux and macOS today's output comes from their own `cbrtf`; one shared implementation makes the platforms agree with Windows, which changes bits there. **Risk** low. **Effort** hours.

### C6. Fused sharpening tiles: MEASURED

**Where:** `P/sharpening.rs` `render_rows`, `render`, `mask`, `scharr_response`, `compose`; `O/lx-op-sharpen/src/lib.rs:37`; `smooth_detail_mask` in `O/lx-op-demosaic-xtrans/src/dual.rs:248`. About eight full-picture passes with full-size buffers between them.

**Change:** one parallel loop over 256×128 tiles with an 8-pixel halo and per-worker scratch: RGB→Lab, mask, USM, capture, compose, Lab→RGB.

| 11.7 MP | p50 | Output |
|---|---|---|
| today | 75.8 ms | hash 244902ae6a4065cc |
| 128×64 tiles | 50.3 | same |
| 256×64 | 46.4 | same |
| **256×128** | **41.6** | same |
| 512×128 | 54.9 | same (tile leaves the L2 cache) |

This includes the vector cbrt, so it is the combined gain of C5 and C6 here. The version that writes only RGBA8 inside the tile takes 43.8 ms and replaces today's 75.8 + 4.8 for sharpening plus encode, with identical bytes. During a drag nobody needs the linear plane; `PhotoFrame` can fill it lazily.

**What keeps it bit-identical (the bench encodes all four):**

- Tile origins are multiples of 32, the capture early-stop block.
- The left edge including halo is a multiple of 4, because USM sums the last `width % 4` columns in a different order (`end_bulk`).
- Real image borders stay real borders.
- Workers call the kernels serially. Add a "run serially" guard to `lx-par` so a kernel called inside a worker does not fork again.

**Still open:** USM reads and writes RGBA although only L changes. An L-only version should gain more (not measured). **Risk** low. **Effort** 1–2 days.

### C7. `powf`, mixer, sigmoid and colour balance are scalar

Compiler flags do not help (B1). `fmaxf`/`fminf` are library calls too (`crt::max/min` in the ports).

UCRT's `powf` on this machine is a table method in f64, already written out in `P/gpu/ucrt_pow_f64.wgsl`. A Rust port matched UCRT on **256,000,000 of 256,000,000** samples (x from 2^-23 to about 32, five exponents), MEASURED.

An AVX2+FMA version, four values at a time, then matched UCRT on **29,360,128 of 29,360,128** samples spread over all of [0, ∞) and seven exponents, at **2.39 ns** per value against 5.55, MEASURED. Lanes outside the table range fall back to the library call.

@@MIX@@

**Trap, MEASURED:** a plain `if a > b {a} else {b}` is not `fmaxf`. For (+0, −0) UCRT returns the first argument and the plain form the second, and for two NaNs the payload differs. Test signed zeros, or write the comparison so that equality returns the first argument.

**Change:**

1. A small `lx-math` crate with vector `cbrt` and `powf` in AVX2+FMA, chosen at run time, falling back to today's calls. The powf port needs FMA to match. What UCRT does on CPUs without FMA was not checked, so keep the library call there.
2. Rewrite sigmoid's per-channel path and the mixer over eight pixels at a time. Keep every expression's order.
3. Then colour balance: 263 ns/px, the largest single CPU cost of contrast and saturation drags. It also needs `exp`, `atan2`, `sin`, `cos` and `hypot`; port those to UCRT's exact arithmetic only if a bit test passes, otherwise leave them scalar inside the vector loop.

Also in the mixer: `convert_any_xyz_to_lms` transposes a constant matrix for each pixel, and `powf(x, 1.0)` runs per pixel at the default gamut setting (`O/lx-op-channelmixerrgb/src/lib.rs:986-1003, 1298`). Hoist the first, skip the second.

**Proof:** bit test against today's kernels over noise, negatives, zero, infinities and NaN. **Risk** medium (NaN and signed zero in max/min). **Effort** mixer and sigmoid 2 days, colour balance 2–4 days.

### C8. X-Trans has no detail region: DERIVED

`P/raw_prefix.rs:674-700` rejects `filters == 9`, so an X-Trans zoom or first Loupe renders all 40 MP (X-T5 743 / 717 ms today). `supports_xtrans_sensor_bands` (`:705`) and P8-39 already prove that cut-out X-Trans renders are identical: origins on multiples of 96, halo 54, opposed-highlight mosaic cached.

**Change:** allow X-Trans in `supports_detail_window` and use a 96 grid with a 54+ halo in `detail_rects` (`A/worker/native.rs:910`). A 1920×1080 view needs about 6–9 of 40 MP.

Four more conditions force a full frame and deserve the same review: portrait orientation (`A/worker.rs:1332`), crop, tone equaliser, and any mask or presence (`detail_region_eligible`, `A/worker.rs:74`). Portrait is the most common; only the rectangle mapping is missing. **Proof:** P8-39's seam test at five positions. **Risk** medium. **Effort** 1–2 days for X-Trans, half a day for portrait.

### C9. Blocking waits: DERIVED

| Where | Now | Should be |
|---|---|---|
| `mod.rs:871-905` + `read_timestamps:1592` | maps timestamps and waits after every submission, also in production | only when a timing switch is set |
| `rcd.rs:6-7, 286-345` | waits every 8 batches; 6 compute passes per batch, each with its own bind group and uniform write | submit all, wait once at the end. Keep the cap of about 100 ms per submission for slow GPUs, but poll without blocking |
| `rawside.rs:938-952` | submit and wait per highlights step | one encoder |
| `native.rs:826` | copy + submit + device wait | use the queued variant at `:842` |
| display hash | submit, full wait, 8 bytes back per frame | read it a frame later, or key the frame by its revision; nothing on screen needs it first |

I did not measure the waits separately. Expect a few milliseconds per drag frame and 10–25 ms per full demosaic. **Risk:** device-loss handling (P8-40) relies on where errors surface; keep an error check per frame.

### C10. Host page faults: MEASURED

RCD into a fresh `vec![0.0; …]` takes 60 / 109 ms; into a warm buffer 23 / 41 ms. `bayer.rs` allocates it fresh for every open, zoom and export, and drops it right after the downscale.

**Change:** a small pool for full-size planes (camera RGB, resize output, sharpening output), kept for the open photo and released after some idle seconds. RCD writes every pixel except lane 4 of the outer 3-pixel ring; clear that ring explicitly.

**This explains the brief's "RCD 183/335 ms".** RCD into fresh memory 60 / 109 ms + Lanczos downscale 102 / 199 ms (C16) + freeing the plane 9 / 18 ms = **171 / 326 ms**, all MEASURED separately. The demosaic arithmetic is about an eighth of the stage. Do not spend more time on the RCD kernel or its scheduling. **Cost:** holds 388 / 732 MB longer; free it under memory pressure.

### C11. X-Trans CPU: the last tile row runs on one thread

`O/lx-op-demosaic-xtrans/src/markesteijn.rs`, end of `markesteijn()`: complete tile rows go to the pool, then `render_band(complete, tail)` runs alone while 31 threads idle.

| X-T5 size, 7752×5178, kernel alone | today | last row in the pool | Output |
|---|---|---|---|
| Markesteijn 1-pass | 196 ms | **159 ms** | same hash |
| Markesteijn 3-pass | 532 ms | **430 ms** | same hash |

MEASURED. `XT_TAIL` in my copy of the port (`D:\Dev-temp\luminexis\P8-43\src\ports\lx-op-demosaic-xtrans`) shows the change. Each tile row also allocates its scratch afresh; reuse it per worker (gain not measured).

**Change:** hand all rows, including the last, to the same parallel call. Identical output, a few lines.

### C16. The Fit downscale is the largest single cost of opening a photo on the CPU

`resample_rgba` (`O/lx-op-finalscale/src/interp.rs:590-637`) takes **102 ms from 24 MP and 180–200 ms from 45 MP, whatever the output size** (MEASURED for 1169, 2512 and 4178 wide).

**Why:** for every output pixel it recomputes the horizontal sum of every input row under the filter. Neighbouring output rows share those input rows, so each horizontal sum is computed about six times with Lanczos3. darktable's loop has the same shape (DT common/interpolation.c:1060-1122), so this goes beyond it. The `flush` helper also branches after every multiply and every add.

**Change:** keep the horizontal sums of the rows still in use in a small ring per worker, and write `flush` without a branch. The horizontal sum depends only on the input row and output column, and the vertical sum runs in the same order, so every operation and its order stay the same.

@@RING@@

The code is `cached()` in `D:\Dev-temp\luminexis\P8-43\src\luminexis\bench\src\bin\three.rs`. **Affects** first Fit, every window resize that misses the camera cache, and resized export. **Risk** low. **Effort** hours. Apply the same to `resample_mask`.

### C12. GPU copy-only passes: DERIVED

`bypass_pair`/`encode_copy` (`mod.rs:1547-1600`) copies the frame for Sharpen, ColorBalance, RgbCurve, BaseCurve and Agx when they are off. `copy_grouped_camera` (`native.rs:1287`), `store/restore_native_prefix` (`:1212-1286`), `store/restore_native_pre_tail` (`:1302-1330`) and finalscale at scale 1 copy as well. Logs show about 0.4 ms each at 11.7 MP and 1.55 ms at 45 MP.

**Change:** pass the buffer on (swap handles) instead of copying. Saves 2–3 ms at 11.7 MP, 8–12 ms at 45 MP, and one or two 16 B/px planes. After C1, fusing exposure, colorin, mixer, sigmoid and Lab into one shader would save perhaps another 1–1.5 ms at 11.7 MP; do it last. **Risk** medium (aliasing: two stages must not own the same buffer).

### C13. First-use compilation: DERIVED

Sharpening pipelines (`capture_sharpen.rs`, `get_or_init` on first use) and native colorout/gamma are missing from `start_native_prewarm` (`rcd.rs:52`). About 10 ms on first Fit, more without a driver cache. naga parses WGSL even when the pipeline cache hits (1–5 ms per shader). Add them to the prewarm; consider shipping SPIR-V built at compile time for Vulkan.

### C14. History hashing: DERIVED, unmeasured

`P/raw_prefix/hash.rs:44-68` formats the whole order list and forms with `{:?}` and copies every module's state; about 20–30 calls per CPU frame through `stage_hash` (`cache.rs:310`). Compute each instance's hash once when history changes, and fold prefixes in one walk. My estimate is 1–3 ms per frame (GUESS). Put a timer around it first.

### C15. GPU memory held at Fit: DERIVED

RGBA32F everywhere: 16 B/px where 12 would hold the data. The opposed-highlight mask is 744 MB on the X-T5. After C2 and C12, the largest remaining step is to run Bayer Fit in the same bands as export: demosaic a band, downscale it, drop it. That removes the full-size RGBA plane (732 MB at 45 MP) from Fit. Half floats are **not** safe for linear data (11 significant bits against a 1e-5 limit).

---

## D. Considered and rejected

| Idea | Why not |
|---|---|
| Skip storing the three CPU checkpoints during drags | MEASURED: 103.6 ms with, 104.4 without. The chain is limited by arithmetic. This was my own favourite and it is wrong. Revisit after C5–C7 |
| Building with AVX2 flags alone | MEASURED: no change anywhere |
| Finer RCD batches for the hybrid cores | MEASURED: 22–24 ms for 1, 2, 4 and 8 batches per worker |
| Non-temporal stores | Stores are not the limit yet |
| Dropping the Lab round trips | Changes bits (within the 1e-5 ceiling, not measured). With a vector cbrt little is left to win |
| rgba16float working buffers | Precision, see C15 |
| `MAPPABLE_PRIMARY_BUFFERS` | wgpu documents a severe slowdown on discrete GPUs |
| Approximate pow/exp/log | Ruled out by the task, and C5/C7 show exact versions vectorise |
| Reduced or stretched previews | Ruled out, except the owner's fallback in section F |
| Full-resolution prefetch as the answer to first zoom | It occupies the only GPU worker for 300–500 ms and is discarded by the next edit |

## E. Counterproductive work to undo

1. **f64 as the way to get exact rounding** in WGSL. Right results, wrong tool on Vulkan (C1).
2. **The speculative full frame** after 180 ms idle (`A/controller/loupe.rs:255-290`). Replace it with a speculative *region* under the pointer.
3. **Static, equal RCD batches** (rounds 3 and 4): harmless, no gain. Leave them.
4. **Destroying the pool on each size change** (added to limit memory). It moves the cost into every zoom. Use the arena in C2 with a budget.
5. **Timestamps with a wait in production** (C9).

---

## F. First 100 % zoom, and panning beyond the rendered area

### Where the time goes today

**Round 3 → 4 regression, D850 395 → 706 ms, D750 311 → 463 ms** (same harness both times).

What is certain:

- The render of a region is not the cost. In round 4, the first **Loupe** on a freshly opened photo, through the same region code, took **37 ms (D750) and 44 ms (D850)** from key press to painted frame. Its window is smaller (640 px).
- A zoomed exposure edit took 141 / 152 ms in round 4, including settling.
- A full GPU render took 280 / 505 ms in round 4.
- In an older build whose first zoom waited for the full frame, the D850 log splits 631 ms into 416 ms run + 197 ms readback.

**Likely cause (DERIVED, not proven):** 706 ≈ 505 + 152 and 463 ≈ 280 + 141 plus painting. That is one full-frame render that could not be cancelled, followed by the region. Round 3 started the full frame as soon as Fit appeared, so part of it was already done when the zoom came; round 4 starts it 180 ms later (`git diff a7cefd20 dc91720e -- controller/loupe.rs`). One D750 run of 267 ms, against 452–471 for the others, fits a run in which the full frame had not started. The second candidate is two region renders, because the first request used the photo's centre before the pointer anchor was known; round 5 addresses that one (`loupe.rs`, `initial_extent`).

**Decisive test, one minute:** run `--bench-zoom` with `LX_ADVICE_PROFILE=1`. The worker prints `Loupe <token> <W>x<H> render …, upload …` per request, and `detail visible= work= published=` per region. One full-size line before the region proves the first cause; two region lines prove the second. I did not run it: the app writes its data next to the read-only tree.

### Budget for a region, GPU, Bayer, 1920×1080 view

| Step | Today | Reachable | How |
|---|---|---|---|
| Wait for speculative work | 0–500 ms | 0–5 | no full-frame prefetch; check for cancellation between bands |
| Allocation | about 40 | 0 | C2 |
| GPU stages | about 15 (mixer 8) | about 7 | C1 |
| Waits between stages | in "run" | 1–2 | C9 |
| Readback, encode, upload | about 12 | about 0.5 | C4 |
| Hand-off and paint | 2–6 | 2–6 | – |
| **Total** | **about 70–80 without the wait** | **about 15–20 ms** | DERIVED |

- **3840×2160 view:** the published area today is the view plus 25 % on every side, 2.25 × the visible pixels (`detail_rects`). Render the visible rectangle first and the margin as a second, equally real render. Estimate 20–30 ms.
- **CPU, 1920×1080 view:** about 9 MP including margin and grid. At today's unit costs, point chain about 80 ms, sharpening about 58, RCD about 9 warm, plus highlights: about 160 ms plus hand-off. With C5–C7 and visible-first, about 50–70 ms. At 3840×2160, about 120–180 ms.
- **X-Trans GPU:** no region today. With C8, about 40–60 ms (GUESS until its demosaic is timed for a region).
- **X-Trans CPU:** the demosaic dominates; see C11.

**Is there a floor the user would notice?** On the GPU, no: 15–30 ms is one or two display frames. On the CPU at 1920×1080 it is borderline. **On the CPU at 4K, and with X-Trans on the CPU, yes:** more than 100 ms remains visible.

**What must be true:** the mosaic after highlights stays on the device (it does since round 4), the arena is allocated before the gesture, exactly one request is sent with the right anchor, and the worker is not inside uncancellable work.

### Hiding the rest with real renders

- **Render under the pointer ahead of time.** When Fit is idle, render the 1:1 region at the pointer, in the background and cancellable. It is the picture the zoom will show, so the zoom appears at once if the pointer has not moved outside it.
- **Pan:** a pan outside the region renders a whole new window today. Keep the window and render only the newly exposed strip, on the 736 grid with halo; the pixels are identical by the same argument as the export bands. Render ahead in the direction of movement. Inside the region, a pan is a repaint: 1.3–1.4 ms p50, MEASURED (r4; the harness ran it at 200 %, see P8-44).

### The fallback, if the owner chooses it

darktable paints the last preview stretched, then the old full buffer over it, until the new render arrives (DT views/view.c about 1969–2015). We could do it with:

- **Frame to show:** the current Fit texture. It is on the GPU, belongs to the same edit, and is already on screen. For a pan, draw the old region texture over it.
- **Drawing:** `render_zoom` (`A/loupe.rs`, `zoom.wgsl`) already takes a texture and a target rectangle; give it the Fit texture with the photo's rectangle.
- **Hand-over:** `zoom-ready` stays false until the region with matching state and view arrives, then swap in one frame. Sampling, clipping warnings, histogram and export must never read the stretched frame.
- **Visible effect:** a blurred picture that snaps to sharp. Effort about a day.

This does not make the real render faster, and after C1–C4 it should not be needed on the GPU.

---

## G. Where darktable does less, or more, for the same picture

The coordinator's points hold, with one correction and some additions.

**GUI only. These must not enter any comparison with the CLI figures:**

- The preview pipe works from a 1440×900 image, or **1920×1200** when `highres_preview_mip` is set (DT common/mipmap_cache.c:733-745). "At most 1440×900" is only the default.
- The preview pipe replaces demosaic by half-size (Bayer) or third-size (X-Trans) averaging below scale 0.5 / 0.667 (DT iop/demosaic.c:273-289).
- While a new view renders, the old picture is stretched (views/view.c about 1969–2015).
- In preview or fast mode: no dual demosaic, capture sharpening, green equilibration or colour smoothing (demosaic.c:653-735); fewer denoise scales (denoiseprofile.c:1643); filters skipped in colorequal.c:992, filmicrgb.c:2066, highlights.c:836, diffuse.c:1347, cacorrect.c:260.
- **Fast mode also applies to the main picture** while crop, clipping or perspective has focus (develop/pixelpipe_hb.c:1782-1792).

**Export pipe with `--hq false`** (the mode of all earlier figures):

- It is a **full-quality demosaic** at sensor size. No half-size shortcut.
- It scales down right after demosaic, so later modules run at output size. `--hq true` runs them at full size (imageio.c:1335-1384). Our Fit also scales down there, so this part is like for like.

**In the CLI runs darktable does less:** no sharpening, no Colour Balance RGB in the default history, no window paint, no worker hand-off, no frame hash.

**It does more:** one full buffer per module, no fused strips, separate colour-space passes, and all RAW steps on every run.

### For Sol: other places where the two sides differ

- The "demosaic" stage: see C10. It holds a full-plane allocation and a downscale, so it is not a demosaic figure.
- `A/headless.rs:273-285`: our timed wait polls with a 1 ms sleep; darktable's timer has no equivalent.
- `A/headless.rs:423`: "zoomed exposure" ends when the controller has *settled*, not when the picture is ready.
- `A/headless.rs:426-447`: the first Loupe renders a 640 px window and the first zoom a whole stage. Do not compare them as one row.
- Demosaic rows: `P/raw_prefix/stock.rs:455` reports demosaic after the downscale and page faults; darktable also reports its resample inside demosaic. I did not check how its buffers are allocated at that point.

---

## H. Where our code is already as good or better

- **RCD:** 23 / 41 ms warm for 24 / 45 MP. The kernel and its scheduling need no more work.
- **Strip fusion** on the CPU: one pass where darktable makes one per module and conversion.
- **GPU point stages** other than the mixer: 0.4 ms at 11.7 MP each.
- **Checkpoint choice** on the CPU: an edit resumes at the right stage in every case I traced; P8-24 closed the colorequal gap.
- **Sensor bands** for export, proven identical at the seams.

## I. Below 1 %, one list

Sigmoid and mixer matrices rebuilt per strip; parameters and bind groups recreated per Lab band; a new `SharedPixelBuffer` per CPU frame; the byte-wise FNV hash (1.7 ms at 11.7 MP); 1 ms polling in the harness; RCD bind groups and uniforms per batch; `rounded_sqrt` recomputed for eight neighbours in `local_mask`.

## J. Not checked

- No end-to-end run of the app. All product totals are DERIVED.
- **Round 5 zoom, Loupe and export times.** `P8-32-result-r5.md` had tables for memory and drags only when I read it (17:45), yet its §2.4 already states "no worse than main" for zoom, Loupe, export and continuous drag. I found no figures behind that part.
- **GPU drag at 3840×2160 is 52 ms in round 5** (4.2 MP shown). C1 and C2 together account for perhaps 15 ms of it. I cannot place the rest from source; take a stage timeline before and after C1/C2.
- C1 on AMD, Intel, Metal and DX12.
- The first-zoom cause (the test is in F).
- The separate cost of GPU waits (C9) and of history hashing (C14).
- X-Trans GPU shaders, colorequal and tone equaliser on the CPU, and lens: read only in part, no findings claimed.
- The internals of UCRT `powf` on a CPU without FMA.
