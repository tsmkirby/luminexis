# Port focus (owner, 2026-12-15)
**Resources go to getting every darktable module ported and up to spec before any new feature.**

**Up to spec** means:
- bit-exact (or a proven undefined residual) against darktable 5.6.2 fixtures;
- identical serial and threaded;
- a GPU twin inside its approved gate;
- at or better than darktable's best (OpenCL) time (ADR-002).

**Paused** until the board below is green:
- masks steps 2–4 (`lx-mask` schema stays as committed);
- UI stage 3;
- the AI runner;
- rendering profiles;
- Live wheel calibration.

Small owner-requested UI fixes are the exception.

## Board
| Module | Port | Threaded | GPU twin | Speed vs dt best (M10 full) | Next |
|---|---|---|---|---|---|
| exposure, sharpen, sigmoid | exact | ✔ | ✔ | ✔ 0.8 / 1.4 / 0.8 vs 16 / 50 / 16 ms | **parity** |
| rawprepare, temperature | exact | ✔ | ✔ (bit-exact) | ✔ 0.58 / 0.34 vs 4 / 3 ms | **parity** (bench them in gpu_bench) |
| colorin | exact (matrix + lcms2 LUT path via lx-cms) | ✔ | ✔ matrix (bit-exact) | ✔ 11.3 vs 18 ms; LUT 150 vs 220 ms | **parity** |
| colorout | exact (matrix + lcms2 LUT/proof/gamut via lx-cms) | ✔ | display encode twin | ✔ LUT 149 vs 167 ms | **parity**; GPU path for interactive soft proof (~390 ms CPU) |
| AgX | exact | ✔ | ✔ | ✔ 0.81 vs 17 ms | **parity** |
| channelmixerrgb | exact | ✔ | ✔ | ✔ 18.2 vs 35 ms | **parity** (engage in gpu_bench) |
| colorbalancergb, rgbcurve, colorequal | exact | ✔ | ✔ | ✔ (colorequal 87.6 vs 297 ms) | **parity** |
| Filmic rgb, Base curve, toneequal | exact | ✔ | ✔ | ✔ | **parity** |
| highlights (all modes) | exact | ✔ | ✔ | ✔ at clip 0.5; ❓ opposed at default threshold (4.6 vs 14.8 ms in two benches; dt 9 ms) | re-measure opposed like-for-like |
| RCD demosaic | exact | ✔ | ✔ bit-exact | ✔ GPU 19.3 ms (M10), 17.7 (61 MP) vs 43 ms | **parity** |
| flip, crop, gamma, finalscale | exact | ✔ | ✔ bit-exact | ✔ flip 0.9, crop 0.5 vs 17 / 11 ms; finalscale Lanczos3 61 MP 36.9 vs 9 ms ✘; gamma 61 MP 22 ms outlier | finalscale L3 speed |
| X-Trans demosaic (Markesteijn) | not ported | — | — | — | needed for the Fujifilm X-T5 corpus file |

## AI denoise: in port scope (owner, 2026-12-15)
- **darktable:** its learned denoise path, if 5.6.2 has one (P4-31 identifies the file, model and runtime). Port it
  faithfully against the oracle, like any other module.
- **GreyCard:** its own denoisers (v15, v19, v20, X-Trans; GPL-3.0-or-later weights, `greycard-ai/src/denoise.rs`,
  4.9–20.3 MB). These were REFERENCE-GC and are now BORROW-GC, run through the same `ort` runtime as the mask models.
- Both are offered as explicit, versioned denoise options alongside denoiseprofile, with their quality measured.
- The same model rules as masks apply: downloaded on first use, licence shown, local only.

## Order from the census (P4-31, Opus decision)
1. **Default-on gaps:** flip, colorout, gamma, finalscale. Then crop. Dossiers: P4-32 (Luna).
2. shadhi, bilat (local contrast), atrous.
3. **denoiseprofile and lens:** Sol dossiers. denoiseprofile is ported faithfully *and* AI denoise is added; they are
   separate options, not either/or.
4. **darktable AI denoise** (`src/common/ai/restore*.c`, `src/ai/backend_onnx.c`, NIND/RawNIND models).
   - **Blocker:** our oracle build has `USE_AI=OFF`. It needs a darktable rebuild with ONNX Runtime and the models
     before fixtures can be captured.
   - Check the model package licences (manifest `license` / `training_data_license`) at that point.
5. darktable's AI segmentation (`src/common/ai/segmentation.c`) is noted. Masks come from GreyCard (owner), so it is
   not ported.
6. Then the remaining P1 modules in census order. P2 modules last. Deprecated modules (X) are skipped.

## Lens dependency (Sol P4-49, Opus)
Lensfun stays a separately replaceable **LGPL-3.0 DLL** (pinned 0.3.4), called rather than ported.
- darktable's own lens.cc logic, embedded-metadata corrections, manual vignette and the interpolators are ported
  natively.
- Before release, verify the provenance and licence of the lensfun **database** (XML) and ship its notices.

## Close before new modules (owner, 2026-12-15)
**No new module ports start until every module already ported has no open issue.** The running P4-48 capture
(shadhi, bilat, atrous) may finish, but its ports, and the denoiseprofile and lens captures, wait.

| Module | Open issue | Task |
|---|---|---|
| Filmic rgb | pixels 28/197, max 2.6e-3 | P4-54 (Grok) |
| colorequal | pixel residual; GPU full resolution 52–63 ms vs a 40 ms target | P4-54 (Grok) |
| colorbalancergb, rgbcurve | early P1 ports, ~1e-5, no dossier or full fixture set | P4-52 (Sol dossiers), then capture and exact ports |
| Base curve | 55/74, exposure-fusion residual | P4-53 (DeepSeek) |
| highlights | segmentation, guided laplacian, inpaint and LCh not ported; GPU twin on clipped images | P4-55 (DeepSeek); P4-44 (Grok) |
| colorin, colorout | lcms2 fallback / proofing not ported; colorin Canon R6 matrix residual (4 elements) | P4-56 (Sol plan), then port |
| RCD | ~~81 ms vs 43 ms~~ **38.5 ms, exact (closed)**; no GPU twin yet | P4-51 GPU part |
| channelmixerrgb, toneequal | GPU twins | P4-44 (Grok) |
| flip, crop, gamma, finalscale, colorout, Filmic | GPU twins | after P4-54 |
| **Harmony advice (lx-app)** | "Relationship fitting unavailable": ChromaScope fitting/advice not ported to `lx-chroma` | P5-09 (Sol) |
| sigmoid, colorbalancergb (CPU) | 73 ms vs 16 / 434 ms vs 18 (the GPU twins meet the bar; CPU fallback speed) | after the exact ports |

## Priority 1 (owner, 2026-12-15): the Live wheel and the ChromaScope port
These come **before** the closure board above. In order:
1. **P5-09:** ChromaScope harmony fitting and advice in `lx-chroma`, wired into the app. **Done:** chips with fit %,
   advice and pinning; the oracle passes on 23 cases. **P5-09b:** route Apply and preview to the right control (hue/saturation
   advice → Mixer, tints → grading). It currently grades the whole photo.
2. **P5-04 / P5-13:** the Live wheel. The vectorscope and verified advice are done (P5-04). The handles fail on
   colorbalancergb's overlapping masks (P5-04b), so the **owner chose our own OKLab grading operator** (`lx-grade`,
   P5-13) for the wheel; colorbalancergb stays for darktable-exact edits. Previously: the Live wheel calibrated end to end: an accurate vectorscope, a measured `wheel_map` to darktable
   colorbalancergb at full range, and recommendations proven to raise the fit.
3. **P5-10:** the rest of ChromaScope's analysis and advice in `lx-chroma` (scope set by a Haiku inventory).

Closure work resumes as Codex capacity allows. The GPU twins (P4-44) wait behind P5-09 and P5-04.

## One module at a time (owner, 2026-12-15)
After priority 1 (P5-09, P5-04, P5-10), work runs **serially: one module until it reaches parity**, then the next.
- **Parity** means it is exact against the shipped darktable, identical across thread modes, has a GPU twin inside
  its gate, and is at least darktable's best speed.
- **Why:** parallel work risks running out of usage with several modules half-finished.
- Only one agent works on the module at a time. Opus verifies each step and commits before the next starts.
- **Order:** the closure board, then new modules in census order.

## Correction (owner, 2026-12-15): existing modules first, everything else waits
The owner's instruction is that **every already-ported module reaches parity before anything new**. Opus had placed the
Live wheel and ChromaScope work ahead of that and reported colorbalancergb as "close" when it failed its own gate. That
was wrong.

**Paused:** `lx-grade` (P5-13; its work stays in the tree, uncommitted), the rest of ChromaScope (P5-10), and new
modules.

**Audit of every port's own tests (Opus, 2026-12-15):**
- **Failing:** colorbalancergb, rgbcurve, colorequal (pixels), filmicrgb (pixels), basecurve (pixels).
- **Passing:** agx, channelmixerrgb, colorin, colorout, crop, demosaic-rcd, exposure, finalscale, flip, gamma,
  highlights (implemented modes), rawprepare, sharpen, sigmoid, temperature, toneequal.

**Parity order, one at a time** (toneequal native Rust added after Base curve, 2026-12-19):
1. colorbalancergb (P4-62);
2. rgbcurve;
3. colorequal;
4. filmicrgb;
5. basecurve;
6. highlights' remaining modes;
7. colorin and colorout lcms2 fallbacks;
8. the missing GPU twins and speed gates for every ported module.

**Shelved:** the P5-13 `lx-grade` WIP is in `git stash@{0}` ("P5-13 lx-grade WIP (paused …)"), so the workspace builds
for the parity work. Restore it with `git stash pop` when parity is done.

**colorbalancergb reached parity on 2026-12-19:** CPU bit-exact in both thread modes, GPU twin 0.81 ms full. The CPU
fallback is 382 ms pooled (a speed item for later). Next: **rgbcurve**.

**rgbcurve reached parity on 2026-12-19.** Next: **colorequal**.

**Audit (Opus, 2026-12-19): C compiled into the shipping build.** `ports/lx-op-toneequal` reaches its bit-exact gates
by compiling darktable's own C (`src/gcc/kernels.c`, `solve_like.c`, linked by `build.rs`) for the commit solve and
the guided-filter kernels. It is **not a native Rust port**, so it is added to the parity order. No other port links C
(colorequal's C moved to `cref/` in P4-64).

**colorequal reached parity on 2026-12-19** (GPU 70–83 ms full, slower than the P4-23 figure on the current
pipeline but still beating darktable's 297 ms; a speed item for later). Next: **Filmic rgb**.

**Filmic rgb CPU bit-exact on 2026-12-19 (P4-65 Phase B, Sol at medium).** Gate 1 and Gate 2 197/197 at tolerance 0
in both `LX_THREADS` modes (206,051,442 RGB lanes, zero differing bits); shipped TU rebuild `.text` byte-identical.
`process` still runs serially, so real thread invariance, the GPU twin and timing are Phase C (Luna at high).

**Filmic rgb reached parity on 2026-12-19.** CPU bit-exact 197/197 and thread-invariant (reconstruction banded,
2.32 s pooled); GPU twin incl. reconstruction 197/197 within 1e-5; GPU full res M10 7.1 ms / 158 ms with
reconstruction vs darktable OpenCL 22 / 365 ms (D750 17.3/164, Z6 II 16.4/165, R6 11.9/134). The fast path needs
Vulkan SPIR-V passthrough (NoContraction); other backends fall back to the f64-rounded WGSL (correct, ~58 ms). Memory:
~370 MB reconstruction tables, a later trim. Next: **Base curve**.

**Base curve CPU bit-exact on 2026-12-19 (P4-66 Phase B, Sol at medium).** Shipped TU `.text` byte-identical. The
residual was darktable's own OpenMP schedule: the first scalar tail pixel of each of the 32 static partitions uses a
right-associated `r²+(g²+b²)`; the port reproduces the 32-way reference partition regardless of `LX_THREADS`.
**darktable's own Base-curve fusion output therefore depends on its thread count** (1/2/4/8/16 threads differ from the
32-thread captures). The duplicate-node fixture's RGB is undefined in darktable (CurveDataSample fails, the caller reads
the unwritten table); its alpha and defined fields stay checked.

**Base curve reached parity on 2026-12-19 (P4-66).** CPU bit-exact on all defined data and thread-invariant; GPU twin
now covers exposure fusion (32 fixtures within a fusion-only 2e-5 absolute ceiling, error source: native pow and the
quantised feature exponent propagating through the pyramids; alpha exact). GPU full res M10 fusion 19.7 ms vs
darktable OpenCL 152 ms (D750 20.0, Z6 II 20.1, R6 16.7). Next: **toneequal as native Rust**.

**toneequal native Rust on 2026-12-19 (P4-67 Phase B, Sol at medium).** Every C function (commit solve, guided-filter
chain, Gaussian) transcribed from the shipped lowering; shipped toneequal and gaussian TUs rebuild byte-identical; all
11 tests pass in both thread modes (22 commit pieces/LUTs exact, 2,030,200 RGBA lanes at tolerance 0). The C moved
to `cref/gcc` (test-only); `build.rs` and the libgomp import/delay-load links in lx-pipe and lx-app are gone, and no
release binary references libgomp. Next for toneequal: GPU twin and darktable timing.
toneequal speed (P4-67 dt timing, verified by pixel diffs): darktable has no OpenCL toneequal; best is CPU 78 ms EIGF /
74 ms guided at M10 full res. LUMINEXIS CPU pooled: 462 / 401 ms (guided/gauss passes not fully banded). Needs the
GPU twin (≤ 78 ms) and CPU banding.

**toneequal reached parity on 2026-12-19 (P4-67).** Native Rust, CPU bit-exact and thread-invariant; GPU twin
bit-identical to the CPU port on all 22 fixtures (2,030,200 lanes, 0 ULP); GPU full res M10 5.3 ms EIGF / 5.6 ms
guided vs darktable's best 78 / 74 ms (CPU; no OpenCL path). Later speed item: CPU 462 ms (guided/gauss passes not
fully banded). Next: **highlights' remaining modes**.

**toneequal CPU speed (2026-12-19, Sol at medium, in parallel with P4-68):** full res M10 pooled 66 ms EIGF / 70 ms
guided / 72 ms averaged guided (was 462 / 401) vs darktable CPU 78 / 74 ms; parallel resampling, banded blend, blocked
transposes, fewer allocations; 11/11 both thread modes; GPU twin still 0 ULP vs CPU.

**highlights: all modes ported bit-exact (2026-12-19, P4-68 Phase B, Sol at medium).** LCh, inpaint colour,
segmentation and guided Laplacian; shipped highlights, distance_transform, gaussian and box_filters TUs rebuilt
byte-identical. The shipped fixtures for these modes are inert (inputs below clip), so active probes (scaled into
clip) are replayed through the shipped TU as the oracle. darktable's 32-thread segmentation recovery is a data race
(segbased.c:589-609, several raw sites write one coarse cell; output hashes vary run to run); the port matches its
deterministic single-thread output. 33/33 tests in both thread modes. Next: Phase C (threading, GPU twins, timing).
highlights darktable timing (P4-68, M10 full res, clip 0.5 so every mode works, verified by pixel diffs), best per mode:
clip 3 ms (OpenCL), LCh 3 (OpenCL), inpaint colour 40 (CPU), guided Laplacian 1085 (OpenCL on, ran on CPU),
segmentation 426 (CPU), inpaint opposed 15 (OpenCL).
highlights threading (P4-68 C, Luna high): all modes banded where safe (inpaint scans ordered per line, segmentation
coarse writes and flood fill serial); invariance over 68 synthetic windows + 53 active probes, both thread modes. CPU
pooled on a fully clipped 6000x4000 input: clip 5 ms, LCh 18, opposed 106, inpaint 348, segments 502, Laplacian 5981.

**highlights reached parity on 2026-12-19 (P4-68).** All modes bit-exact on the CPU and thread-invariant; GPU twins
for LCh, inpaint colour, guided Laplacian and segmentation (bit-exact; inpaint 1 ULP; proposed 1e-6 ceilings approved),
faster than darktable's best at M10 full res with clip 0.5: clip 0.36 / opposed 10.7 / LCh 0.77 / inpaint 18.4 /
segmentation 401 / Laplacian 687 ms (darktable 3 / 15 / 3 / 40 / 426 / 1,085). GPU stages create pipelines lazily;
`LX_GPU_ADAPTER=warp` can open the pipe for shader checks. Next: **colorin/colorout lcms2 fallbacks**.
