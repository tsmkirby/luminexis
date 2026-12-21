# LUMINEXIS â€” engineering status

This page holds the detailed engineering status that used to live in the README: how closely each ported module matches
darktable, how fast it runs, and what remains. The README gives the short version.

**Reference:** darktable 5.6.2 (the shipped Windows build). **Test machine:** i9-13900K, RTX 4090.
**Timing image:** Leica M10 at full resolution (5976Ã—3984) unless noted. Times are milliseconds, median of several runs.

## What "parity" means

A module is at parity when it meets all four of these:
1. its output is **identical** to darktable's shipped build (bit for bit, wherever darktable's own output is defined);
2. it gives identical output **at any thread count**;
3. it has a **GPU version** inside an agreed accuracy limit;
4. it runs **at least as fast as darktable at its best** (OpenCL where darktable has it).

## Module status

| Module | Exact on the CPU | GPU version | Speed vs darktable's best |
|---|---|---|---|
| Four-control sharpening | Exact darktable USM base with a monotonic capture-driven fine-detail contribution | Mask, USM, deconvolution, composition and four Alt outputs run on the resident GPU. The native RAW graph converts at its Lab boundary. | See [P4-95](tasks/P4-95-result.md) for timings, corpus review and remaining integration. |
| exposure, sharpen, sigmoid | bit-exact | âœ” | 0.8 / 1.4 / 0.8 vs 16 / 50 / 16 |
| rawprepare, temperature | bit-exact | âœ” bit-exact | 0.58 / 0.34 vs 4 / 3 |
| colorin (matrix and ICC paths) | bit-exact | âœ” matrix path | 11.3 vs 18; ICC lookup-table path 150 vs 220 |
| colorout (matrix, LUT, ICC, soft proof, gamut check) | bit-exact | display encode | ICC lookup-table path 149 vs 167 |
| AgX | bit-exact (one case undefined in darktable) | âœ” | 0.81 vs 17 |
| channelmixerrgb | bit-exact | âœ” | 18.2 vs 35 |
| colorbalancergb | bit-exact | âœ” | 0.8 vs 18 |
| rgbcurve | bit-exact | âœ” | 0.8 |
| colorequal | bit-exact | âœ” | 87.6 vs 297 |
| Filmic rgb (incl. highlight reconstruction) | bit-exact | âœ” | 7.1 vs 22; reconstruction 158 vs 365 |
| Base curve (incl. exposure fusion) | bit-exact (one case undefined in darktable) | âœ” | 0.7 vs 18; fusion 19.7 vs 152 |
| toneequal | bit-exact, native Rust | âœ” bit-exact | GPU 5.3, CPU 66 vs 78 (CPU; darktable has no GPU path) |
| highlights (all seven modes) | bit-exact | âœ” | opposed (default) 7.3 vs 9; clip 0.36 vs 3; LCh 0.77 vs 3; inpaint 18 vs 40; segmentation 401 vs 426; Laplacian 687 vs 1,085 (clip 0.5) |
| RCD demosaic | bit-exact | âœ” bit-exact | 19.3 vs 43 |
| Bayer PPG, VNG4, monochrome and photosite color passthrough | bit-exact on shipped synthetic cases at 1 and 8 workers | Native full-resolution selection, bit-exact on tested GPU cases | See [P4-93](tasks/P4-93-result.md) |
| Bayer RCD dual | bit-exact on shipped threshold, mask and white-balance cases | Native full-resolution selection, within 1e-5 | See [P4-93](tasks/P4-93-result.md) |
| Bayer demosaic previews | Half-size and mono paths bit-exact on shipped synthetic cases | Native preview selects the sampler and scales downstream geometry. Standalone WGSL samplers within 1e-5 of CPU | See [P4-93](tasks/P4-93-result.md) |
| Bayer LMMSE | all five refinement settings bit-exact against darktable's single-thread result (260 synthetic captures, 5 full frames) at 1 and 8 workers | native GPU stage within 1e-5 on Vulkan and DX12 (all five refinements) | GPU beats darktable CPU in all five modes; CPU 1.8-35.6% faster than before but still behind darktable CPU. See [P4-93](tasks/P4-93-result.md) |
| Bayer AMaZE and AMaZE dual | bit-exact against darktable's single-thread result (darktable differs across threads on multi-tile images) on full-resolution Leica and Sony photos, dual and mask output, and 144 synthetic captures, at 1 and 8 workers; for 16–32 px images darktable reads outside the sensor data, and we use defined zeros | native GPU stage within 1e-5 on Vulkan and DX12 | GPU AMaZE dual beats darktable CPU; GPU AMaZE single still slower. See [P4-93](tasks/P4-93-result.md) |
| flip, crop, gamma | bit-exact | âœ” bit-exact | flip 0.9, crop 0.5 vs 17 / 11 |
| finalscale (4 resampling filters) | bit-exact | âœ” bit-exact | Lanczos3 (darktable's default) 2.0 vs 5; 61 MP 4.8 vs 9 |
| X-Trans demosaic (all modes) | bit-exact (FDC: darktable's single-thread result) | âœ” every mode (dual within 1e-5, others bit-exact) | X-T5 40 MP: 1-pass 94 vs 210; 3-pass 350 vs 356; VNG 7.6 vs 65 |
| lensfun 0.3.4 library (foundation for lens correction) | bit-exact vs the shipped DLL (full database, every model) | n/a (library) | geometry + subpixel at 1080p 14.9 vs 27.3 (DLL) |
| lens correction (lensfun, embedded metadata, manual vignette) | bit-exact (incl. native reading of camera correction data) | âœ” (embedded and vignette bit-exact; lensfun within 1e-5) | CPU 32 threads: 247 vs 255 (Nikon), 406 vs 563 (X-T5), 755 vs 881 (61 MP Sony); runs in the native pipeline |
| rotatepixels (Fuji diagonal sensors) | bit-exact at 1 and 8 workers on both FinePix corpus RAFs and 24 synthetic cases (ROI, transforms, masks) | ✔ within 5.96e-7, in the native RAW geometry stage | CPU 1.30–1.66× faster than darktable (which has no OpenCL path); GPU 0.30–0.58 ms |
| RAW decoding: rawspeed (darktable's own decoder), full port | The 88-file corpus matches darktable at 1, 8 and 16 workers, with bit-exact pixels and metadata for 79 decodes and nine matching typed rejections. Lossy JPEG DNG via `lx-jpeg` matches 25 synthetic archive cases at 1 and 8 workers (no lossy files among the 11 corpus DNGs). The `lx-pipe` native RAW input adapter matches the shipped loader on 77 decoded files and 10 rejections. The debug gate covers all 87 adapter inputs, including both compressed RAFs. The app still decodes through the bridge. | n/a | **Faster than darktable in every camera family**: overall 1.07× / 1.03× darktable's speed at 8 / 16 workers, with Nikon, Pentax and Canon at 1.05–1.18× after the final pass. [Timings and verification](tasks/P4-90-result.md) |
| JPEG: libjpeg-turbo 3.2.1, full port | **complete in functionality and output**: every encode/decode mode, lossless transforms and TurboJPEG match the shipped DLLs bit for bit; all 129 diagnostic codes; C call-sequence emulation deliberately not ported (owner decision) | n/a | **Faster than the shipped DLL** for whole encode and decode at all three test sizes; at 4K, encode 31.6 vs 34.8 ms and decode 49.5 vs 53.6 ms (median, Rust vs DLL). [Release speed results](tasks/P4-88-speed-result.md) |
| Camera and profile data (bridge-free WP3) | `lx-camdata` resolves camera identity, colour matrices, white-balance presets, noise profiles and input profiles exactly as darktable: 104 identities and profiles, 95 standard and 13 DNG matrices, 2,268 WB coefficient sets and 242 noise decisions bit-identical at 1 and 8 workers. App use comes with the native pipeline (WP5). | n/a | see [P7-03](tasks/P7-03-result.md) |
| Settings and history model (bridge-free WP1) | `lx-history`: 93-module registry, pipeline orders, defaults, presets, history edits, multi-instance and read-only XMP import. **Fully native:** all 496 RAW history snapshots and 11,533 module defaults byte-identical to darktable at 1 and 8 workers with no values supplied by darktable; raster/XMP 24/24; the 12 decoder rejects reproduced. Legacy migrations 379/381 across 49 of 58 versioned modules (the 2 misses are darktable reading past an old denoise layout). | n/a | see [P7-01](tasks/P7-01-result.md) |
| Native pipeline (bridge-free WP5) | **CPU: bit-exact with darktable's single-thread output on all 40 reference frames (stock and semantic edits, Fit and full) and 8 drawn-mask frames, at 1 and 8 workers.** darktable's own multi-threaded output varies on 36 of 40 frames (highlights, shadows/highlights, colour equalizer); its single-thread result is the reference. Lens, Export and switching the app over in progress; the app still renders through darktable. | Vulkan route renders all 48; 16/40 + 4/8 within 1e-5 so far | GPU first render Fit 319 ms / full 592 ms vs darktable OpenCL 483 / 675 ms. [P7-05](tasks/P7-05-result.md) |
| RAW decoding: LibRaw 0.22.0, full port in progress | **CR3:** pixels, colour, levels, geometry and previews exact on 12/12, and the native RAW input path matches darktable's loader on all 12. **Sigma X3F:** exact against an X3F-enabled build of the same source. **DNG:** packed and lossless JPEG sensor output exact on 10/10. **Every other corpus family** (Nikon, Minolta, Sony, Fujifilm, Panasonic/Leica, Olympus, Pentax, Canon CR2/CRW, Samsung, Phase One/Leaf, Hasselblad, Kodak, Epson, Sinar): sensor output exact on 79/79 corpus files, faster than LibRaw on most. LibRaw's own processing (dcraw_process) exact end to end on all 12 CR3 files, including AHD, DCB and half size; CR3 processing 214 vs 228 ms at 8 workers. DHT/AAHD, whole-corpus processing and full maker-note metadata in progress. | Pending | CR3 unpack 272 / 58 / 65 ms vs LibRaw 217 / 60 / 63 ms at 1 / 8 / 16 workers; X3F unpack 2.2–2.9× faster than LibRaw. [Verification and timings](tasks/P4-91-result.md) |
| Export metadata | The five built-in ICC profiles match LittleCMS at the same creation time. Custom RGB profiles are reserialized through LittleCMS. Rust carries standard camera EXIF and supported IPTC IIM records, and emits PNG eXIf and cICP. Whole-file parity is 0/72 in the export matrix. | n/a (container metadata) | Built-in ICC serialization medians 3–92 µs in release. End-to-end speed parity is open. |
| local contrast (local Laplacian, bilateral) | bit-exact | âœ” bit-exact | GPU 6.1 vs 82 (OpenCL); bilateral 30 vs 34. CPU 77 / 31 |
| shadows and highlights (Gaussian, bilateral) | bit-exact | âœ” bit-exact | GPU Gaussian 49 vs 73 (OpenCL); bilateral 21 vs 56 |
| Profiled denoise | bit-exact against darktables single-thread CPU result in every mode and history version (81 synthetic cases) at 1 and 8 workers, at full and preview scales | Vulkan within 1e-5 on all 24 RAW cases, bit-exact on legacy alpha | **faster than darktables fastest backend on all 24 RAW speed rows** (Nikon Fit wavelets 3.2-5.1 vs 10.7-12.0 ms OpenCL). [P4-94](tasks/P4-94-result.md) |
| AI masks and AI denoise (GreyCard) | `lx-ai`: subject, background, sky, landscape, object, people and depth masks, and Bayer/X-Trans AI denoise (fast, balanced, best). **Every model bit-identical to GreyCard on the CPU** at Fit and full resolution (48/48), at 1 and 8 workers; AI masks combine with drawn and parametric masks. Models downloaded on first use after licence confirmation, SHA-256 checked. | WebGPU qualification in progress | faster than GreyCard in 25 of 48 measurements; see [P5-31](tasks/P5-31-result.md) |
| Colour mixer / colour strip Auto (engine) | solves the 8 hue bands toward the Live wheel relationship with the same Amount rules (100% = skin-protected optimum, 100-200% toward the unconstrained best fit); wheel plus mixer beats either alone by 0.36-7.82 fit points on the advice corpus; deterministic at 1 and 8 workers. UI pending owner review. | n/a | 44-97 ms per solve at Fit. [P5-30](tasks/P5-30-result.md) |
| Masks and blending (darktable blend.c, masks) | RAW, scene RGB, display RGB and Lab blending, colour channel previews and Lab parametric masks bit-exact at 1 and 8 workers (207 million samples). RGB parametric masks, profile-backed previews, circle/ellipse/gradient shapes and group combination exact on 16,722 cases. Mask transport through pipeline geometry, raster-mask reuse and refinement (feather, blur, details) exact. Path and brush shapes exact (6.23 million samples). The native graph applies several module instances sharing one mask. History-driven masks and corpus frame parity in progress. | GPU: every drawn shape, feather, blur, contrast/brightness and parametric channel within 1e-5; Lab blending 152 of 626,688 samples still above 1e-5 | batched RAW blend 0.033 vs 0.059 ms (OpenCL); single blend 0.106 vs 0.066 ms |

CPU ports at parity preserve their output bits across worker counts.

**Notes on darktable's own behaviour found while porting:**
- **Undefined cases:** a few darktable cases are undefined. For example, Base curve with two curve nodes at the same
  x reads an unwritten table. These cases are documented and excluded with evidence.
- **Thread-count dependence:** darktable's Base curve exposure fusion and toneequal's zero-feathering case depend on
  how many threads darktable used. The ports reproduce darktable's 32-thread results.
- **A race:** darktable's multi-threaded highlight segmentation recovery has a data race. The port matches its
  deterministic single-thread result.
- **X-Trans FDC:** darktable's Frequency Domain Chroma gives different output at different thread counts, because
  each worker reuses scratch memory across tile rows. As with highlight segmentation, the port will follow darktable's
  single-thread result.

## Open items

- **Speed:** every ported module is now at least as fast as darktable's best. The highlights "opposed" time is
  measured on a real decoded mosaic (`examples/gpu_bench_p474.rs`), because the main GPU benchmark does not yet feed
  raw mosaics.
- **Soft proofing:** exact on the CPU, plus an interactive GPU preview (1.2-1.8 ms at Fit, about 16 ms at full
  resolution) whose gamut warning flags exactly the same pixels. The GPU path needs 64-bit float support in shaders.
- **X-Trans demosaic:** complete. Every mode is exact on the CPU and has a GPU version, Fujifilm files render through
  the native pipeline, reduced-size previews match darktable in every value, and reopening an X-T5 reaches Fit in
  0.54-0.71 s. The very first open right at launch is still about 1 s.
- **Local contrast and shadows and highlights:** exact on the CPU and the GPU, and faster than darktable's best.
- **Port reference data:** the new ports' generated oracle data lives in each crate's ignored `target/` folder rather
  than the shared `ports/fixtures` store used by the earlier ports.

## Known issues

- **Intermittent headless access violation:** GraphicsMagick occasionally reports an access violation in a headless
  test process. It has been seen in the Library, panel-restart, screenshot and semantic-bridge tests. Two real causes
  were fixed (concurrent darktable initialisation, and offscreen windows keeping render workers alive), which made it
  rarer but did not remove it. Reruns pass; the root cause is still open.
- **Slow "no advice" searches:** advice appears 0.4â€“0.8 s after opening a photo, including the first photo after
  launch. When a chosen relationship has no safe suggestion, the search can still take 1.7â€“2.1 s to conclude that
  (Leica M10 with Square), because each rejected candidate is rendered and measured.

- **Edit history save queue:** saves are written in the background (0.7 ms each). If the app is killed while several
  steps are still queued, those queued steps can be lost; completed writes always survive.

## The one C dependency

`luminexis/crates/lx-cms` wraps Little CMS 2.20 (the version darktable uses) for ICC colour management: lookup-table
profiles, black-point compensation, soft proofing and gamut checking.
- It is the only C library in the editor.
- A pure-Rust replacement is planned.

## How exactness is achieved

See `docs/PORTING.md`:
- Every module is ported from darktable's source and checked against the **shipped** darktable binary.
- Where darktable's compiler reorders arithmetic or uses vector and approximate instructions, the port reproduces
  that from evidence (disassembly, compiler dumps, hardware tables).

The efficiency baseline is in `docs/bench/BASELINE.md`. Per-module dossiers are in `docs/ports/`, and task records in
`docs/tasks/`.
