# LUMINEXIS — engineering status

This page holds the detailed engineering status that used to live in the README: how closely each ported module matches
darktable, how fast it runs, and what remains. The README gives the short version.

**Reference:** darktable 5.6.2 (the shipped Windows build). **Test machine:** i9-13900K, RTX 4090.
**Timing image:** Leica M10 at full resolution (5976×3984) unless noted. Times are milliseconds, median of several runs.

## What "parity" means

A module is at parity when it meets all four of these:
1. its output is **identical** to darktable's shipped build (bit for bit, wherever darktable's own output is defined);
2. it gives identical output **at any thread count**;
3. it has a **GPU version** inside an agreed accuracy limit;
4. it runs **at least as fast as darktable at its best** (OpenCL where darktable has it).

## Module status

The speeds in this table are earlier single-module timings. They have not been repeated with the matched method (P8-44) used in the Develop section below.

| Module | Exact on the CPU | GPU version | Speed vs darktable's best |
|---|---|---|---|
| Four-control sharpening | Exact darktable USM base with a monotonic capture-driven fine-detail contribution | Mask, USM, deconvolution, composition and four Alt outputs run on the resident GPU. The native RAW graph converts at its Lab boundary. | See [P4-95](tasks/P4-95-result.md) for timings, corpus review and remaining integration. |
| exposure, sharpen, sigmoid | bit-exact | ✔ | 0.8 / 1.4 / 0.8 vs 16 / 50 / 16 |
| rawprepare, temperature | bit-exact | ✔ bit-exact | 0.58 / 0.34 vs 4 / 3 |
| colorin (matrix and ICC paths) | bit-exact | ✔ matrix path | 11.3 vs 18; ICC lookup-table path 150 vs 220 |
| colorout (matrix, LUT, ICC, soft proof, gamut check) | bit-exact | display encode | ICC lookup-table path 149 vs 167 |
| AgX | bit-exact (one case undefined in darktable) | ✔ | 0.81 vs 17 |
| channelmixerrgb | bit-exact | ✔ | 18.2 vs 35 |
| colorbalancergb | bit-exact | ✔ | 0.8 vs 18 |
| Vibrance and Saturation (our own, not a darktable port) | nothing to match; replaces the two sliders inside Color Balance, whose port stays bit-exact | ✔ within 1e-5 | 2 MP view on the processor: 1.0–1.5 ms. Drags take as long as with darktable's formulas. See [P8-33](tasks/P8-33-result.md) |
| rgbcurve | bit-exact | ✔ | 0.8 |
| colorequal | bit-exact | ✔ | 87.6 vs 297 |
| Filmic rgb (incl. highlight reconstruction) | bit-exact | ✔ | 7.1 vs 22; reconstruction 158 vs 365 |
| Base curve (incl. exposure fusion) | bit-exact (one case undefined in darktable) | ✔ | 0.7 vs 18; fusion 19.7 vs 152 |
| toneequal | bit-exact, native Rust | ✔ bit-exact | GPU 5.3, CPU 66 vs 78 (CPU; darktable has no GPU path) |
| highlights (all seven modes) | bit-exact | ✔ | opposed (default) 7.3 vs 9; clip 0.36 vs 3; LCh 0.77 vs 3; inpaint 18 vs 40; segmentation 401 vs 426; Laplacian 687 vs 1,085 (clip 0.5) |
| RCD demosaic | bit-exact | ✔ bit-exact | 19.3 vs 43 |
| Bayer PPG, VNG4, monochrome and photosite color passthrough | bit-exact on shipped synthetic cases at 1 and 8 workers | Native full-resolution selection, bit-exact on tested GPU cases | See [P4-93](tasks/P4-93-result.md) |
| Bayer RCD dual | bit-exact on shipped threshold, mask and white-balance cases | Native full-resolution selection, within 1e-5 | See [P4-93](tasks/P4-93-result.md) |
| Bayer demosaic previews | Half-size and mono paths bit-exact on shipped synthetic cases | Native preview selects the sampler and scales downstream geometry. Standalone WGSL samplers within 1e-5 of CPU | See [P4-93](tasks/P4-93-result.md) |
| Bayer LMMSE | all five refinement settings bit-exact against darktable's single-thread result (260 synthetic captures, 5 full frames) at 1 and 8 workers | native GPU stage within 1e-5 on Vulkan and DX12 (all five refinements) | GPU beats darktable CPU in all five modes; CPU 1.8-35.6% faster than before but still behind darktable CPU. See [P4-93](tasks/P4-93-result.md) |
| Bayer AMaZE and AMaZE dual | bit-exact against darktable's single-thread result (darktable differs across threads on multi-tile images) on full-resolution Leica and Sony photos, dual and mask output, and 144 synthetic captures, at 1 and 8 workers; for 16–32 px images darktable reads outside the sensor data, and we use defined zeros | native GPU stage within 1e-5 on Vulkan and DX12 | GPU AMaZE dual beats darktable CPU; GPU AMaZE single still slower. See [P4-93](tasks/P4-93-result.md) |
| flip, crop, gamma | bit-exact | ✔ bit-exact | flip 0.9, crop 0.5 vs 17 / 11 |
| finalscale (4 resampling filters) | bit-exact | ✔ bit-exact | Lanczos3 (darktable's default) 2.0 vs 5; 61 MP 4.8 vs 9 |
| X-Trans demosaic (all modes) | bit-exact (FDC: darktable's single-thread result) | ✔ every mode (dual within 1e-5, others bit-exact) | X-T5 40 MP: 1-pass 94 vs 210; 3-pass 350 vs 356; VNG 7.6 vs 65 |
| lensfun 0.3.4 library (foundation for lens correction) | bit-exact vs the shipped DLL (full database, every model) | n/a (library) | geometry + subpixel at 1080p 14.9 vs 27.3 (DLL) |
| lens correction (lensfun, embedded metadata, manual vignette) | bit-exact (incl. native reading of camera correction data) | ✔ (embedded and vignette bit-exact; lensfun within 1e-5) | CPU 32 threads: 247 vs 255 (Nikon), 406 vs 563 (X-T5), 755 vs 881 (61 MP Sony); runs in the native pipeline |
| Colour looks (P8-10d): XMP looks and `.cube` LUTs | No darktable counterpart. CPU and GPU within 1 code at 16 bit on 3 cameras and a JPEG with nine looks. Of 619 installed looks 481 work fully, 41 in part, 97 are refused (85 name a table that is not installed) | ✔ | Exposure drag, Canon R5: no measurable cost on the GPU, 1 to 13 ms more on the CPU. Closeness to Lightroom not measured |
| Tone Curve (P8-81a engine, P8-81b panel): parametric, RGB, Red, Green, Blue and two color curves | No darktable counterpart at this place in the pipeline. CPU and GPU within 1 code at 16 bit on Nikon and Fujifilm photos, Fit, 100 %, Loupe and export | ✔ | Curve drag at 2880×1620: GPU 4.1 ms in Fit (Exposure 4.0) and 7.2 at 100 % (8.1); CPU 31 (41) and 6.6 (50). An active curve adds about 1 ms to other drags on the GPU and 2 to 3 ms on the CPU. The panel adds about 0.2 ms per drag step; its histogram takes 14 ms after an edit on a 45 MP photo and nothing while the card is closed. Open: screen reader not tested |
| Straighten and perspective, part 1 (P8-86a) | darktable's `ashift`: 96 of 96 synthetic cases identical to its library, automatic crop included. Whole photo, 100 % window, Loupe and export bands agree within 1.5e-6 on Bayer, X-Trans and portrait files. While dragging in Fit the warp samples a slightly larger picture; the exact one replaces it on release (mean difference below 0.5 ΔE). Spatial masks are stored on the uncropped photo; before, cropping after drawing moved them. Not tested: live AI mask runs on a turned photo, every mix of masks, lens and perspective. | ✔ | 45 MP at 2880×1620, dragging Angle: GPU 11 ms in Fit and 6 at 100 %; CPU 60 and 47. Exposure on a turned photo as fast as without. Neutral: 24 exports identical and drags level with before. Graphics memory pool up to 2.9 GB |
| Straighten and perspective, part 2 (P8-86b) | Line detector, line selection and fit identical to darktable's library: 400 of 400 lines, 30 of 30 fits, 1 and 8 workers. Which corrections Auto accepts is our own rule, checked by eye on 41 camera files: 12 corrected (all buildings except a glass-front block against the sun, a roof scene and a courtyard), the rest left alone. Not tested: a real lens-profile pair, Metal. | ✔ | Auto from press to picture: CPU 0.18 to 0.31 s (47 MP: 0.45), GPU 0.07 to 0.32 s (47 MP: 0.43), target 0.3. Dragging a guide: GPU 5 to 7 ms, CPU 30 ms; the first step is slower (GPU 43 to 78 ms, CPU 73). |
| AI Heal and AI Remove (P8-94) | GreyCard's LaMa and RORem repairs: same network code, window, gain, seed, level matching and grain, checked by reading both sources side by side. Real models run on the D850, D750 and X100T and judged by eye. Finished repairs compared with a freshly opened photo under 14 combinations of other edits, GPU and CPU: colour difference below 0.5. No darktable counterpart. Not tested: a live download, cards below 24 GB, Metal. | ✔ | RTX 4090: AI Heal 1.6 s for the first repair, 0.1 to 0.25 s after that. AI Remove 14 to 21 s for the first, then 3.1 s for a small spot and 9.8 s for a large one. Reopened photos load finished repairs in under 0.5 s without the AI. Highest graphics memory in use on the whole card 10.5 GB. **Gaps:** loading the large model takes 10 s; a small spot after a large one loads it again; Cancel takes effect only after the current repair |
| Heal and Clone (P8-93) | GreyCard's repairs and source search: 42 of 42 cases identical, 1 and 8 workers. Placing, moving, re-sourcing and deleting repairs compared with a freshly opened photo at Fit and 100 %, GPU and CPU, on the D850 with 14 combinations of other edits, X100T and a phone; all edits at once on D850, X100T and Leica M10: colour difference below 0.5 everywhere. No darktable counterpart used. Not tested: Metal, rotated sensors. | ✔ | 45 MP at 2880×1620 with 50 repairs, GPU ms until the picture changes, complete window: moving a repair 34 in Fit, 16 at 100 %; Exposure 26 and 11. CPU: level with an unrepaired photo in Fit, up to 6 ms more at 100 %. **Gaps:** the first picture with 50 repairs takes 0.1 s more in Fit and 0.3 s at 100 %; a new spot appears after 0.07 s in Fit and up to 0.6 s at 100 % |
| Structure, enlarged grading wheels (P8-91) | GreyCard's Structure: 12 of 12 pictures identical, 1 and 8 workers. Fit, 100 %, Loupe and exports compared on the GPU and the CPU on Leica M10, D850, X100T and two phones, alone and with every other edit: colour difference below 0.5 everywhere. Global only, not in masks. Not tested: Metal, photos above 134 MP. | ✔ | 45 MP at 2880×1620, GPU / CPU ms per step, Fit: Structure 4 / 56, Exposure with it 4 / 55. 100 %: 9 / 91 and 9 / 91. **Gaps:** with Structure on, CPU Exposure costs 17 ms more in Fit and 34 at 100 %, CPU Clarity 240 ms more at 100 % (524), Dehaze takes 425 ms per step at 100 % on the GPU; exports render whole |
| Tone mapper controls, Defringe Radius/Threshold, Hot pixels, Fujifilm automatic dynamic range (P8-90) | Hot pixels: every value identical to darktable's library (20 comparisons, Bayer and X-Trans), GPU = CPU bit for bit. Fit, 100 %, Loupe and exports of all new controls compared on the GPU and the CPU on Leica M10, D850 and X100T, alone and with every other edit: colour difference at most 0.5, except Defringe and Filmic reconstruction, where about 1 pixel in 100,000 lands on the other side of a threshold, as on the CPU after one rounding step. Turned photos render at the right size and place at Fit. Not tested: Metal, AI denoise together with Hot pixels. | ✔ | 45 MP at 2880×1620 after [P8-92](tasks/P8-92-result.md), GPU / CPU ms per step, Fit: AgX 4 / 72, Sigmoid 3 / 39, Filmic 9 / 74, Base curve with fusion 6 / 449, Defringe 30 to 44 / 17, Hot pixels 20 / 219. 100 %: AgX 7 / 87, Sigmoid 6 / 55, Filmic 7 / 87, Base curve 7 / 39 and with fusion 23 / 1,639, Defringe 27 to 94 on both. Still slow at 100 %: Filmic highlight reconstruction 282 / 740 |
| Chromatic aberration (P8-89): switch for Bayer RAW, Remaining fringes for every photo | darktable's `cacorrect` at its defaults: every value identical to its library (4 sensor layouts, 947×719 and 8257×5505, 1, 8 and 32 workers). `cacorrectrgb`: within 5.5e-6 over 3 modes and refinement. Fit, 100 %, Loupe and exports on the GPU and the CPU compared on Leica M10, D850 and X100T with crop, turn, straighten, perspective, a mask, Clarity, Dehaze, Texture, Mixer, Noise and Effects, and on D850 and R5 with a lens profile. Single pixels (below 0.05 %, 0.15 % in one lens case) land on the other side of a threshold, as they do on the CPU when its input moves by one rounding step; with Dehaze that can tint the picture by up to 5e-4. Not tested: Metal, imported radii above 10, AI denoise together with Remaining fringes. | ✔ | 45 MP at 2880×1620. Dragging Remaining fringes: GPU 2 to 4 ms in Fit and 9 at 100 %, CPU 42 and 69 (target 60). Other sliders with both on as fast as without; Clarity at 100 % on the GPU 59 ms instead of 53. darktable has no GPU version of either. Kernels against darktable's library, 45 MP, 32 workers: fringes 841 ms against 617 at radius 5, faster in the other modes measured. **Gaps:** the switch takes 0.30 s on the GPU (the sensor step runs on the CPU, once per photo) and 0.30 to 0.41 on the CPU; the cold fringe kernel at radius 5; graphics memory with both on +1.2 GB in Fit and +1.5 at 100 % |
| Effects: vignette, grain, glow (P8-88) | GreyCard's shapes, crystals and light spread: 418,827 values identical, 1 and 8 workers. Fit, 100 %, Loupe, bands and exports agree within 4e-6, with a mask, Clarity, a camera profile and a look. The glow at 100 % and in exports is measured on a picture of 2048 px, so Bloom around very small lights is slightly weaker than from the full picture (below 0.004 linear). darktable's own effects not timed on equal work. Not tested: real night photos, Print and slideshow pictures with effects, Metal. | ✔ | 45 MP at 2880×1620, extra time on an Exposure drag, Fit / 100 %: GPU grain 0.2 / 0.5 ms, vignette 0 to 5 / 0.2, glow 4 / 16; CPU grain 6 / 8, vignette 2 / 2, glow 33 / 89. **Gaps:** glow with Clarity at 100 % (GPU 198 ms) or the Mixer (102), glow on the CPU at 100 %, 1.1 GB more graphics memory for glow at 100 %, first grain step on the CPU 76 to 112 ms |
| Colour Calibration panel (P8-85) | darktable's `primaries.c` with white fixed at D65: 648 values over 27 settings bit-identical to darktable-cli. Greys do not move at any primary setting. Channel mixer in the same matrix. Bayer, X-Trans and JPEG. Not tested separately: TIFF; GPU against CPU in every combination of crop, mask and export | ✔ | 45 MP at 2880×1620, slider drag: GPU 4 ms in Fit and 8 at 100 %; CPU 40 and 57; as fast as Exposure in the same state. Neutral: 24 exports identical and drags level with before |
| AI denoise in the Noise panel (P8-84) | GreyCard's networks and blend. View, Loupe and export identical on Bayer and X-Trans; CPU and GPU within 1 code at 16 bit; blown areas keep their colour. Not tested: a live download, a real card below 8 GB, a full batch, print or slideshow run | ✔ | 45 MP, RTX 4090: first run Fast 4.3 s, Balanced 6.2, Best 8.5 (CPU 24, 45, 82). AI sliders GPU 9 to 10 ms in Fit and at 100 %, CPU 51 to 55. Other sliders as without AI. Reopening from disk 0.56 s (target 0.5). 24 bytes of memory per pixel for each kept result |
| Noise panel (P8-83a) | Luminance and Color at 50 are darktable's own default for wavelets in Y0U0V0. The visible region equals the whole picture; Bayer and X-Trans; CPU and GPU within 1 code at 16 bit. Not seen on a photo above ISO 1600: the test set has none | ✔ | 45 MP at 2880×1620, slider drag: GPU 8 ms in Fit, 20 to 23 at 100 % (target 16); CPU 46 and 65. Other sliders as fast as with Noise off. First view at 100 % takes about 0.9 s longer, once per photo. Export +0.67 s on the CPU, no measurable cost on the GPU. Graphics memory +0.5 GB, with Clarity +1.3 GB (target 1) |
| White balance row and eyedropper (P8-82) | No darktable counterpart. Clicked areas come out grey: OKLab chroma of the clicked spot 0.0008 to 0.0019 in the middle (target 0.004) over 25 places each on five set-ups with crop, turn, mirror, camera profiles and lens correction. Open: JPEG, reduced-size RAW, four-color and diagonal sensors | same stage as any white balance | Click to stored setting 0.7 ms, hovering 0.06 ms per move |
| Auto button in Light (P8-80) | No darktable counterpart. Same numbers at 1, 8 and 32 workers and on the graphics card. 36 photos: exposure between -0.45 and +1.40, no clipping growth over 0.02 % of pixels. Not tested on a real night photo or a human portrait: the test set has none | – (measures on the CPU for both) | First press on a 45 MP photo about 0.38 s (target 0.30), then about 0.04 s |
| Profile and Lens panels (P8-10e) | No darktable counterpart. Tested with invented profiles only. Fixed with it: Fit without a shared graphics device ignored a changed profile | ✔ | Picker opens in under 1 ms with 6,000 profiles. Lens lookup among 3,652 installed profiles about 10 ms from the index, 0.7 to 2 s when it is first built. Open: arrow keys in the lens chooser, the file dialog on macOS |
| Imported camera and lens profiles (P8-10a/b/c) | No darktable counterpart. CPU and GPU agree within 1 code at 16 bit on 4 cameras (camera profile and curve) and 14 lens photos | ✔ | Exposure drag, Canon R5, with camera and lens profile: GPU 4.8 to 9.2 ms, CPU 16 to 35 ms, CPU within about 3 ms of no profile. Open: 50D (no lens name in the file) and M10-R (name spelt differently) need a manual lens choice; fisheye lens profiles unsupported. Older gap found here: reduced-size Canon RAWs (sRAW, mRAW) have no GPU route and need 290 to 370 ms per step at 100 % |
| rotatepixels (Fuji diagonal sensors) | bit-exact at 1 and 8 workers on both FinePix corpus RAFs and 24 synthetic cases (ROI, transforms, masks) | ✔ within 5.96e-7, in the native RAW geometry stage | CPU 1.30–1.66× faster than darktable (which has no OpenCL path); GPU 0.30–0.58 ms |
| RAW decoding: rawspeed (darktable's own decoder), full port | The 88-file corpus matches darktable at 1, 8 and 16 workers, with bit-exact pixels and metadata for 79 decodes and nine matching typed rejections. Lossy JPEG DNG via `lx-jpeg` matches 25 synthetic archive cases at 1 and 8 workers (no lossy files among the 11 corpus DNGs). The `lx-pipe` native RAW input adapter matches the shipped loader on 77 decoded files and 10 rejections. The debug gate covers all 87 adapter inputs, including both compressed RAFs. The app decodes natively. | n/a | **Faster than darktable in every camera family**: overall 1.07× / 1.03× darktable's speed at 8 / 16 workers, with Nikon, Pentax and Canon at 1.05–1.18× after the final pass. [Timings and verification](tasks/P4-90-result.md) |
| JPEG: libjpeg-turbo 3.2.1, full port | **complete in functionality and output**: every encode/decode mode, lossless transforms and TurboJPEG match the shipped DLLs bit for bit; all 129 diagnostic codes; C call-sequence emulation deliberately not ported (owner decision) | n/a | **Faster than the shipped DLL** for whole encode and decode at all three test sizes; at 4K, encode 31.6 vs 34.8 ms and decode 49.5 vs 53.6 ms (median, Rust vs DLL). [Release speed results](tasks/P4-88-speed-result.md) |
| Camera and profile data (bridge-free WP3) | `lx-camdata` resolves camera identity, colour matrices, white-balance presets, noise profiles and input profiles exactly as darktable: 104 identities and profiles, 95 standard and 13 DNG matrices, 2,268 WB coefficient sets and 242 noise decisions bit-identical at 1 and 8 workers. App use comes with the native pipeline (WP5). | n/a | see [P7-03](tasks/P7-03-result.md) |
| Settings and history model (bridge-free WP1) | `lx-history`: 93-module registry, pipeline orders, defaults, presets, history edits, multi-instance and read-only XMP import. **Fully native:** all 496 RAW history snapshots and 11,533 module defaults byte-identical to darktable at 1 and 8 workers with no values supplied by darktable; raster/XMP 24/24; the 12 decoder rejects reproduced. Legacy migrations 379/381 across 49 of 58 versioned modules (the 2 misses are darktable reading past an old denoise layout). | n/a | see [P7-01](tasks/P7-01-result.md) |
| Native pipeline (bridge-free WP5) | **CPU: bit-exact with darktable's single-thread output on all 48 reference frames** (stock, semantic edits, drawn masks; Fit and full) at 1 and 8 workers, plus lens-corrected frames. Native export audit: 100 sources, 314 of 315 paired comparisons exact (23 sources still fail before export). Mixer Auto recomputes on release. The app renders natively; darktable is used only by tests. | Vulkan 41/48 within 1e-5 (all masked frames; AgX fixed); colour equalizer and Color Balance RGB edits remain | **GPU repeated Fit 5.6 ms vs darktable OpenCL 23.7 ms**; first render Fit 319 / full 592 ms vs 483 / 675 ms. [P7-05](tasks/P7-05-result.md) |
| RAW decoding: LibRaw 0.22.0, full port in progress | **CR3:** pixels, colour, levels, geometry and previews exact on 12/12, and the native RAW input path matches darktable's loader on all 12. **Sigma X3F:** exact against an X3F-enabled build of the same source. **DNG:** packed and lossless JPEG sensor output exact on 10/10. **Every other corpus family** (Nikon, Minolta, Sony, Fujifilm, Panasonic/Leica, Olympus, Pentax, Canon CR2/CRW, Samsung, Phase One/Leaf, Hasselblad, Kodak, Epson, Sinar): sensor output exact on 79/79 corpus files, faster than LibRaw on most. LibRaw's own processing (dcraw_process) **exact on all 112 processable corpus files plus 47 extra legacy and medium-format files** in sRGB, camera-space AHD and half size, at 1 and 8 workers; CR3 processing faster than LibRaw. Remaining: some maker-note metadata, decoder variants and API branches. | Pending | CR3 unpack 272 / 58 / 65 ms vs LibRaw 217 / 60 / 63 ms at 1 / 8 / 16 workers; X3F unpack 2.2–2.9× faster than LibRaw. [Verification and timings](tasks/P4-91-result.md) |
| Export metadata | The five built-in ICC profiles match LittleCMS at the same creation time. Custom RGB profiles are reserialized through LittleCMS. Rust carries standard camera EXIF and supported IPTC IIM records, and emits PNG eXIf and cICP. Whole-file parity is 0/72 in the export matrix. | n/a (container metadata) | Built-in ICC serialization medians 3–92 µs in release. End-to-end speed parity is open. |
| local contrast (local Laplacian, bilateral) | bit-exact | ✔ bit-exact | GPU 6.1 vs 82 (OpenCL); bilateral 30 vs 34. CPU 77 / 31 |
| shadows and highlights (Gaussian, bilateral) | bit-exact | ✔ bit-exact | GPU Gaussian 49 vs 73 (OpenCL); bilateral 21 vs 56 |
| Profiled denoise | bit-exact against darktables single-thread CPU result in every mode and history version (81 synthetic cases) at 1 and 8 workers, at full and preview scales | Vulkan within 1e-5 on all 24 RAW cases, bit-exact on legacy alpha | **faster than darktables fastest backend on all 24 RAW speed rows** (Nikon Fit wavelets 3.2-5.1 vs 10.7-12.0 ms OpenCL). [P4-94](tasks/P4-94-result.md) |
| AI masks and AI denoise (GreyCard) | `lx-ai`: subject, background, sky, landscape, object, people and depth masks, and Bayer/X-Trans AI denoise (fast, balanced, best). **Every model bit-identical to GreyCard on the CPU** at Fit and full resolution (48/48), at 1 and 8 workers; AI masks combine with drawn and parametric masks. Models downloaded on first use after licence confirmation, SHA-256 checked. | WebGPU qualification in progress | faster than GreyCard in 25 of 48 measurements; see [P5-31](tasks/P5-31-result.md) |
| Colour mixer / colour strip Auto (engine) | solves the 8 hue bands toward the Live wheel relationship with the same Amount rules (100% = skin-protected optimum, 100-200% toward the unconstrained best fit); wheel plus mixer beats either alone by 0.36-7.82 fit points on the advice corpus; deterministic at 1 and 8 workers. UI pending owner review. | n/a | 44-97 ms per solve at Fit. [P5-30](tasks/P5-30-result.md) |
| Masks and blending (darktable blend.c, masks) | every blend mode and colourspace, parametric masks, every drawn shape (circle, ellipse, gradient, path, brush, from darktable's stored form), groups, transport through the pipeline geometry, raster reuse and refinement: bit-exact at 1 and 8 workers; masks loaded from history drive native module instances | ✔ every selector, channel, shape and refinement within 1e-5; Lab blending bit-exact with OpenCL | GPU time equal to OpenCL; end-to-end single blend 0.22 vs 0.19 ms |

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

## Develop: speed and memory against darktable (26 December 2026)

**Matched render times** (P8-59, 26 December), darktable 5.6.2 → LUMINEXIS, milliseconds, median of seven runs in turn, 32 threads, i9-13900K and
RTX 4090. Both programs do the same work on the same settings, and each row first proves that the pictures agree. The time is the render,
without painting the window or writing a file. darktable's GPU column is OpenCL, ours Vulkan. LUMINEXIS is faster in all 102 rows.

1080p window:

| | D750 CPU | D750 GPU | D850 CPU | D850 GPU | X-T5 CPU | X-T5 GPU |
|---|---:|---:|---:|---:|---:|---:|
| First Fit | 169 → 105 | 104 → 46 | 269 → 154 | 171 → 101 | 320 → 275 | 248 → 137 |
| Exposure | 35 → 8.4 | 23 → 6.2 | 36 → 8.7 | 22 → 6.2 | 35 → 8.9 | 22 → 6.2 |
| Contrast | 28 → 6.3 | 17 → 5.7 | 28 → 6.6 | 16 → 6.1 | 28 → 7.1 | 16 → 6.0 |
| Saturation | 28 → 6.3 | 17 → 6.2 | 28 → 6.6 | 16 → 5.9 | 29 → 7.1 | 16 → 5.6 |
| Highlights | 12 → 4.2 | 101 → 6.4 | 12 → 4.2 | 162 → 6.1 | 12 → 4.7 | 242 → 6.2 |
| First 100 % view | 43 → 12 | 45 → 14 | 43 → 12 | 60 → 19 | 47 → 22 | 59 → 20 |
| Pan at 100 % | 43 → 12 | 45 → 9.3 | 42 → 12 | 60 → 8.8 | 49 → 21 | 59 → 18 |
| Loupe | 14 → 3.6 | 35 → 8.1 | 15 → 4.1 | 51 → 11 | 15 → 7.0 | 49 → 14 |
| Full-size export, no file | 837 → 287 | 301 → 197 | 1565 → 515 | 546 → 379 | 1445 → 548 | 571 → 381 |

4K window:

| | D750 CPU | D750 GPU | D850 CPU | D850 GPU | X-T5 CPU | X-T5 GPU |
|---|---:|---:|---:|---:|---:|---:|
| First Fit | 302 → 136 | 142 → 89 | 381 → 185 | 210 → 145 | 444 → 305 | 290 → 173 |
| Exposure | 174 → 39 | 83 → 25 | 176 → 41 | 82 → 25 | 176 → 41 | 81 → 23 |
| Contrast | 142 → 31 | 65 → 24 | 142 → 33 | 65 → 24 | 142 → 34 | 64 → 23 |
| Saturation | 141 → 32 | 64 → 24 | 143 → 34 | 64 → 24 | 143 → 33 | 63 → 24 |
| Highlights | 53 → 21 | 151 → 29 | 52 → 21 | 213 → 27 | 52 → 21 | 296 → 27 |
| First 100 % view | 145 → 41 | 76 → 37 | 146 → 42 | 90 → 41 | 155 → 66 | 98 → 67 |
| Pan at 100 % | 147 → 41 | 73 → 28 | 142 → 44 | 91 → 27 | 152 → 67 | 97 → 41 |
| Loupe | 22 → 4.5 | 34 → 11 | 22 → 4.4 | 51 → 13 | 23 → 7.4 | 48 → 19 |

In 22 GPU rows (all full-size exports, the X-T5 100 % views, pan and Loupe, and the D750 and X-T5 at 4K) darktable's OpenCL picture differs
from darktable's own CPU picture in up to 0.9 of 10,000 pixels. There both are judged against that CPU picture: ours stays within a colour
difference of 0.006 ([P8-61](tasks/P8-61-result.md)).
CPU peak memory is below darktable's for first Fit and export on all three cameras. Default modules measured alone on the CPU
([P8-59](tasks/P8-59-result.md), [P8-62](tasks/P8-62-result.md)): rawprepare, highlight reconstruction (export 17 → 15 ms on the D750, 18 → 10 ms
on the X-T5), colorin, channel mixer, colour balance, sigmoid, finalscale and Bayer demosaic are faster. White balance is faster on the D750 and
level on the X-T5. Colorout, X-Trans demosaic and full-size exposure (15.0 → 15.6 ms) are about level. GPU modules are not measured alone yet.

**With the Mixer on** ([P8-64](tasks/P8-64-result.md)), D750, same method, darktable → LUMINEXIS in ms. The two GPU rows at 4K are judged against
darktable's CPU picture. In the app a CPU Mixer step takes 32 ms to the painted frame (64 before).

| | 1080p CPU | 1080p GPU | 4K CPU | 4K GPU |
|---|---:|---:|---:|---:|
| Mixer drag | 125 → 25 | 116 → 20 | 579 → 121 | 207 → 65 |
| Exposure drag | 132 → 50 | 116 → 20 | 599 → 244 | 209 → 66 |

A folder scan or in-place import of 69 RAW files (2.6 GB) peaks at 0.8 GB of memory instead of 1.4, in the same time (0.23 s).

**From the RAW file to the finished JPEG** ([P8-63](tasks/P8-63-result.md)), original size, quality 95, sharpening off, darktable → LUMINEXIS in ms:

| | CPU | GPU |
|---|---:|---:|
| D750 (24 MP) | 744 → 288 | 624 → 286 |
| D850 (45 MP) | 1,471 → 546 | 1,271 → 577 |
| X-T5 (40 MP) | 1,353 → 559 | 1,210 → 549 |

**In the app, from input to the painted frame**, offscreen at 1920x1080, ms, median of five fresh runs (P8-67):

| | D750 CPU | D750 GPU | D850 CPU | D850 GPU | X-T5 CPU | X-T5 GPU |
|---|---:|---:|---:|---:|---:|---:|
| Open a photo | 223 | 314 | 345 | 368 | 425 | 415 |
| Exposure drag | 16 | 12 | 16 | 12 | 16 | 11 |
| Mixer drag | 32 | 23 | 32 | 23 | 31 | 23 |
| First 100 % zoom | 72 | 16 | 201 | 22 | 176 | 19 |
| Loupe | 41 | 8 | 181 | 14 | 159 | 15 |
| JPEG export with file, default sharpening | 613 | 627 | 1,132 | 1,005 | 1,054 | 930 |

**Slider drags while zoomed in** (P8-67 to P8-76). Below 100 % the photo is rendered at the size it is shown; at 100 % only the visible area and its
filter margin are. During a drag the zoomed picture comes first; the instruments and the Navigator
follow about four times a second from a real 512-pixel render of the same edit, and from the exact Fit on release.
One Exposure step in the app at 1920x1080, median of eight, ms, CPU / GPU:

| D850 | Fit | 1.2x Fit | 2x Fit | 100 % |
|---|---:|---:|---:|---:|
| No other edit | 19 / 5 | 20 / 5 | 37 / 7 | 41 / 8 |
| Mixer edit | 38 / 19 | 54 / 18 | 146 / 37 | 118 / 48 |
| Clarity | 30 / 7 | 33 / 7 | 68 / 9 | 253 / 46 |
| Texture | 27 / 6 | 27 / 5 | 64 / 10 | 101 / 18 |
| Dehaze | 22 / 5 | 25 / 5 | 47 / 7 | 40 / 6 |
| Clarity, Texture and Dehaze | 34 / 8 | 36 / 7 | 82 / 12 | 438 / 80 |
| Radial mask | 26 / 15 | 25 / 14 | 51 / 29 | 38 / 16 |
| AI mask | 23 / 15 | – | – | 38 / 22 |
| Path mask | 23 / 14 | – | – | 37 / 22 |
| Mask with local sharpening | 29 / 37 | – | – | 53 / 47 |
| Refined mask | 32 / 31 | – | – | 80 / 79 |

[P8-76](tasks/P8-76-result.md), old and new in the same run: at 100 % on the GPU Clarity went from 206 to 46 ms, all three Presence controls from 282 to 80,
an AI mask from 825 to 22, a path from 1,043 to 22, local sharpening from 1,326 to 47 and a refined mask from 1,937 to 79. On the CPU
the masks took 1,074 to 1,808 ms. Clarity had to drop and create its largest buffers at every step, because the frame needed slightly
more than the fixed 3 GB of pooled graphics memory. The limit is now half of a discrete card, from 3 to 8 GB.

Before P8-71 and P8-72 the CPU took 1,086 ms with Texture and 5,565 with Dehaze at 100 %, before P8-72 526 with Clarity and 1,052 with all three.
Dragging Dehaze itself on the CPU takes 42 / 49 / 112 / 160 ms.

Dragging Dehaze itself takes 10 / 10 / 23 / 40 ms on the GPU, dragging Clarity 6 / 5 / 8 / 36. These two are from before P8-76. Global Texture, Clarity and Dehaze now stay on the graphics card from RAW to display and
export (P8-69). Before the three rounds, 100 % took 87 / 58 ms without other edits, 3,021 / 1,177 with a Mixer edit, 1,293 / 2,031 with Clarity and 1,114 / 677 with a
mask. On the GPU at 100 % the D750 takes 24 ms
with Clarity and 44 with all three; the X-T5 took 216 with Clarity before P8-76. Not compared with darktable. Reports:
[P8-67](tasks/P8-67-result.md), [P8-68](tasks/P8-68-result.md), [P8-69](tasks/P8-69-result.md),
[P8-70](tasks/P8-70-result.md), [P8-71](tasks/P8-71-result.md),
[P8-72](tasks/P8-72-result.md),
[P8-74](tasks/P8-74-result.md).

Also: 45 MP 16-bit Deflate TIFF 4.0 → 0.8 s, import of 69 cached RAWs 1.7 → 0.3 s, 56 thumbnails 3.9 → 1.3 s. 2,336 CPU pictures from eight
cameras are bit-identical to the version before. Reports: [P8-44](tasks/P8-44-result.md), [P8-45](tasks/P8-45-result.md),
[independent test](tasks/P8-45-verify.md), [earlier rounds](tasks/P8-32-result-r4.md).

Losing the graphics card while it still has work queued could crash the next window repaint. The loss is now seen before every
repaint and the window switches to CPU painting. The new test fails without the fix; with it, it passed 10 of 10 runs on each engine.

A failure in the middle of a repaint or of a background job (zoom, mask, Texture, export) is now survived too (P8-40): the lost frame is
dropped, the job runs again on the CPU and later edits still render and save. The Slint renderer is a patched copy (`luminexis/vendor`).
Not proven: a real window on a real driver reset, Linux and macOS, and a loss that lands inside the export upload itself.

Copy Settings, Sync Settings and Auto Sync list 21 settings one by one and open with nothing ticked (P8-41). Paste Previous has no window
and is unchanged: it copies everything except masks and crop.

White balance Auto estimates the light from the photo (P8-42, GreyCard's method, bit-identical on six cameras). Before, it did nothing.
The estimate is stored with the edit and made once, when Auto is chosen or first arrives by copying. A nearly black photo, or one without a
reliable reading, stays at As Shot and the status line says so. Not tested: Auto Sync onto several photos, and printing (Print does not
render edits yet).

Unexplained: the masked GPU drag test (`masks_fit_gpu`) ended once with an access violation on 24 December, then passed 20 of 20 repeats. The
test computer has crashed with processor-type errors, but a rare fault of our own is not ruled out.

Fujifilm X-Trans and rotated Fuji sensors render on the GPU in Develop and export (P8-35, P8-39). Pictures are within 1 code at 16 bit of
the CPU's on six cameras; drags, first zoom, Loupe and export take 0.5 to 0.8 of the time they took. Large X-Trans photos render in bands,
which cut the X-T5 export peak from 10.5 to 6.4 GB. Lossy compressed RAF files (X-S10, X-T30 III) now open.

Resized GPU exports now follow the CPU's order (resize after tone mapping), which is right but slower: 44 → 161 ms at half size on the D750.
At some sizes up to 485 pixels along the border still differ from the CPU's (colour difference up to 2.3): the CPU, like darktable, stops
reading a few pixels before the edge, while the GPU develops the whole photo. Edits could stop answering on the GPU when a colour grade was the
only Lab step; fixed, with a test.

At some window sizes Fit read one sensor column too many, because a size was rounded differently from darktable's program; the outer
edge then differed slightly (D750 in a 4K window, X-T5 in a 1440p window). Fixed on the CPU and GPU (P8-51); the final resize step had the
same rounding and is corrected too. D750, D850 and X-T5 now match darktable's CPU picture at 1080p, 1440p, 4K and 4K at 150 %. At 4K and
above, and for the X-T5 at 1440p, darktable's own OpenCL picture differs from its CPU picture in 1 to 490 pixels; ours follows the CPU.

Exports, large photos and CPU drags (P8-37, P8-53 to P8-58), `main` before → now on the same computer, default edit, file written:

| | Export time | Peak private memory |
|---|---:|---:|
| D750, 24 MP | 1450 → 1129 ms | 3.9 → 2.3 GB |
| D850, 45 MP | 2425 → 1718 ms | 6.0 → 3.3 GB |
| X-T5, 40 MP | 1289 → 912 ms | 6.0 → 4.0 GB |

The decoded D750 and D850 pictures are identical in every pixel. darktable's peaks, measured earlier, are 2.7 GB (D750) and 4.4 GB (D850).
CPU drags of five sliders take 11 to 23 % less time in 2560x1440 and 5760x3240 windows; GPU drags are unchanged. Half-size exports resize on the
GPU before the picture is read back, since [P8-75](tasks/P8-75-result.md) also after Texture, Clarity and Dehaze (D850 at 50 %: 876 → 729, 937 → 829
and 1,187 → 1,074 ms). When graphics memory runs out, the app frees it and tries once more; if that fails, only that picture is rendered on the
CPU. This is tested with injected failures, not by filling the card. After Defringe and some local adjustments the picture still ends on the
CPU, and uploading it again took 143 to 309 ms against 43 to 60 ms for the CPU resize. Shadows & Highlights, Texture, Clarity and Dehaze now run
on the GPU above 8,192 pixels a side. Two Phase One and Leaf IIQ "Sv2" files open; their brightness has not been compared by eye yet.

**Modules alone, equal work** ([P8-73](tasks/P8-73-result.md)): the module function against darktable 5.6.2's own library, same input, size and settings, seven
alternating pairs, 32 threads, median ms, LUMINEXIS / darktable. The CPU pictures are identical or within 1e-5, the GPU pictures within 0.001 ΔE.

| Module | CPU, Fit (D750 / D850 / X-T5) | CPU, D750 full size | GPU, D750 |
|---|---|---:|---:|
| Mixer | 21 / 96, 19 / 98, 21 / 99 | 971 / 1,688 | Fit 9.5 / 22.2 |
| Clarity | 6 / 31, 5 / 30, 6 / 31 | 78 / 234 | Fit 0.9 / 6.9 |
| Dehaze | 20 / 25, 24 / 23, 23 / 22 (level) | 568 / 1,244 | Fit 7.6 / 21.4, full 168 / 238 (D850 325 / 403) |
| Texture ([P8-74](tasks/P8-74-result.md)) | 15 / 20, 12 / 17, 13 / 18 | 352 / 530 (D850 659 / 947, X-T5 569 / 830) | Fit 0.9 / 6.5, full 18 / 144 (D850 34 / 275) |
| Highlights | – | – | full 2.0 / 3.0 (D850 3.0 / 3.3, X-T5 2.6 / 3.1) |
| Demosaic | – | – | full 8 / 64 (D850 16 / 111, X-T5 46 / 190) |
| Shadows & Highlights | 3.8 / 18.4 | 88 / 255 | – |
| AgX | 18 / 34 | 481 / 919 | – |
| Filmic | 13 / 32 | 325 / 840 | – |
| Base curve | 0.7 / 1.0 (level) | 23 / 22 (level) | – |
| RGB curve | 0.5 / 2.1 | 24 / 23 (level) | – |
| Tone equalizer | 4.2 / 3.7 (level) | 66 / 71 (level) | – |
| Sharpen (darktable's) | 0.4 / 0.4 (level) | 22 / 21 (level) | – |
| Output profile | – | – | full size 1.2 / 1.6 |
| Final resize to 50 % | – | – | 1.7 / 2.1 (level) |

From Highlights on, the rows and the GPU times of Texture and Dehaze are from [P8-77](tasks/P8-77-result.md); one CPU Fit figure means the D750. "Level" means the
ranges of the seven runs overlap. Full-size masked exports of the D850 with one local Exposure: radial mask CPU 1,332 / 2,873, GPU 445 / 647;
luminosity mask CPU 1,381 / 2,857, GPU 440 / 614.

**Portrait and cropped photos at 100 %** ([P8-92](tasks/P8-92-result.md)) render only the visible part, as landscape photos do: D850 Exposure 7 ms on the GPU, 58 on the CPU.

**Cropped and upright photos with Clarity, Texture, Dehaze, Noise or a mask** ([P8-97](tasks/P8-97-result.md)). One Exposure step on the D850 at 100 %, GPU, in ms (uncropped / cropped / upright, before in brackets): Clarity 43 / 33 (827) / 45 (1,243), Texture 16 / 15 (877) / 14, Dehaze 6 / 6 (766) / 6 (1,126), Noise 7 / 9 (427) / 9 (285), radial mask 16 / 15 (580) / 14 (873). In Fit 5 to 14 (16 to 36). CPU at 100 %, uncropped / cropped: Clarity 248 / 285 (640), Texture 95 / 110 (617), Dehaze 35 / 32 (1,305), Noise 28 / 30 (1,373), mask 39 / 32 (599).

**Combined edits** ([P8-98](tasks/P8-98-result.md)). One Exposure step on the uncropped D850 in ms, before in brackets, each edit in a fresh process or the same long session. GPU at 100 %: mask with Clarity 53 (709), with Dehaze 15 (1,001), with Texture 28 (219), with all three 94 (1,082), Clarity with AgX 46 (68). In Fit 10 to 14 with a mask (22 to 30). CPU: mask with Clarity at 100 % 247 (1,543), with Dehaze 36 (1,980). Cropped photo with Dehaze 20 in Fit (52) and 32 at 2x Fit (103), upright 13 (33) and 43 (143). Renders cancelled by a newer edit now hand their graphics buffers back. Before, the app counted them as used and slowed down over a long session (Clarity, Texture and Dehaze from 83 to 208 after ten repeats). Dehaze on the CPU takes its light from the exact percentiles, as the GPU does. darktable's own selection can miss them by a few ranks. Over the slider's range the difference stays below 0.08 on seven photos (visible from 0.5). One turned photo with a mask reached 0.68 in five pixels. The reference render keeps darktable's selection bit for bit.

**Mixer without a graphics card** ([P8-104](tasks/P8-104-result.md), [P8-105](tasks/P8-105-result.md)). The Mixer now walks the photo in narrow strips that stay in the processor's cache. One Exposure step with a Mixer edit on the D850 in ms at Fit, 1.2x, 2x and 100 %, before the two jobs in brackets. 1920x1080: 30 (40), 38 (60), 77 (166), 71 (127). 5760x3240: 221 (609), 323 (836), 393 (947), 442 (1,094). Targets: 30, 40, 85, 75 and 250, 350, 400, 450. Clarity with the Mixer at 100 %: 338 (507), in the large window 811 (2,080). Against the original full walk, 77 of 78 comparisons on photos from five cameras have the same bits, and no test differs by more than 5.4e-7. Reference renders keep the full walk. Open:
- On the GPU the Mixer takes 15, 17, 29 and 34 at 1920x1080 and 67, 89, 105 and 121 in the large window. The targets were 12, 13, 24 and 27, and 45, 60, 70 and 80.
- Large areas of one colour, such as a clipped sky, run at the speed of the earlier tiles: 413 instead of 170 ms for the Mixer alone when half the picture is flat.
- The strips need AVX2 and the maths of the Windows runtime. Other systems use the slower tiles.
- Mixer, Noise and Dehaze together on a D750 photo that is cropped and turned upside down: the GPU differs from the CPU in 14 pixels of a view, peak colour difference 2.8. This was there before.

**Large windows** ([P8-103](tasks/P8-103-result.md)). One Exposure step on the D850 in a 5760x3240 window on the GPU, median (95th percentile) in ms at Fit, 1.2x, 2x and 100 %. With a radial mask 17 (22), 23 (39), 25 (27), 29 (31); before 134 (137), 448 (466), 236 (248), 272 (275). Without a mask 17, 22, 25, 29 as before, but even now: the 95th percentile at 100 % is 31 instead of 123. At 1920x1080 a radial mask takes 5, 5, 7, 8 instead of 14, 16, 32, 20. Masks that do not depend on the picture's colours (radial, linear, brush, AI) are now blended on the card when they only change Exposure. Open:
- At 1.2x Fit, the first zoom in these runs, the 95th percentile is still 1.4 to 2 times the median in the large window. At 1920x1080 on the GPU it is about 12 with a median of 5. Without a card it is back to 24 to 31 with a median of 21, because the small render for the instruments now starts from the camera data the app already has ([P8-104](tasks/P8-104-result.md)).
- The second small render and the kept masks raise peak memory from 4.5 to 6.1 GB with a radial mask in the large window.
- Colour, tone and detail selections, refined edges and masks with other adjustments keep their earlier routes.

**Defringe at 100 %** ([P8-102](tasks/P8-102-result.md)). One Exposure step on the D850 in ms, before in brackets. GPU: 64 (675), with Dehaze 60 (1,342), cropped with Dehaze 47 (1,326). While a slider moves, the card measures the average colour variation of the whole photo and only the visible part is corrected: at most 44 pixels of a 1920x1080 view above 0.5 colour difference, in 16 test runs on six cameras. After release the picture is exact. Open:
- CPU ([P8-106](tasks/P8-106-result.md)): 397 (563), with Dehaze 401 (456), cropped with Dehaze 279 (1,034), with the Mixer 783 (949). Targets: 180, 200, 200 and 300. While a slider moves, the whole photo runs through the processor's cache in strips, and only the visible part and one average are kept. None of the 170 estimated frames checked on five cameras had a visibly different pixel. Most of the time now goes into sharpening. Clarity, Texture, Noise, AgX, Blacks and Whites, straightened photos, masks and repairs still render the whole photo for each step. On a cropped photo without a graphics card, the first use of the Loupe with Defringe may take longer, because the full picture is no longer prepared in advance.
- Defringe with masks, in the Loupe and above 50 MP keeps the old speed.
- The exact picture with Defringe and Dehaze (or Clarity and Texture) differs between the GPU and the CPU in up to 219 pixels of a view, peak colour difference 11.7. This was there before.
- The repair test with Defringe and Dehaze stops at its own route check, and the zoomed Mixer drag test fails when a prepared whole photo is shown first. Both were there before.

**Straightened photos and tone range masks at 100 %** ([P8-101](tasks/P8-101-result.md)). One Exposure step on the D850 in ms, before in brackets. GPU: straightened with Dehaze 7 (1,231), with Noise 5 (532), with a radial mask 15 (739), tone range mask 25 (685), with Clarity 60 (753). CPU: 31 (1,745), 28 (1,346), 28 (1,071), 45 (1,137), 256 (1,581). Nothing is estimated.

**Clarity with the Mixer at 100 %** ([P8-100](tasks/P8-100-result.md)). One Exposure step on the D850 in ms, before in brackets. GPU: 88 (211, target 95), cropped 74 (157, target 80), with Texture, Dehaze and Noise 112 (297, target 140). CPU: 484 (1,870, target 500). While a slider moves, the Mixer runs at full size around the view and on a quarter-size picture beyond it. Only Clarity's coarse levels read that part. The largest difference found in the view is a colour difference of 0.36, with every Mixer slider at its limit. The picture after the drag is exact. Open:
- Releasing the slider costs one exact render, about 0.2 s, or 1.9 s without a graphics card. The last picture stays on screen until then.
- Photos up to 16.8 megapixels keep the exact Mixer on the GPU during the drag.

**Mixer with other edits** ([P8-99](tasks/P8-99-result.md)). One Exposure step on the D850 at 100 % in ms, before in brackets, fresh process per edit. GPU: Mixer 36 (43), with a radial mask 47 (56). CPU: Texture with Dehaze 105 (1,886). Open:
- GPU, Mixer with a mask: 27 at 1.2x Fit (target 25), 54 at 2x Fit (target 45).
- On the CPU, Clarity with the Mixer keeps up to 4.4 GB of working memory for the exact picture.

**Open gaps.** The four that came before any new module are closed (P8-76 to P8-78). These are worked on alongside the modules (owner, 2026-12-26):
- Modules alone: Exposure on the GPU is 0.01 ms behind. On the GPU 10 of 45.7 million pixels differ visibly from darktable's OpenCL, which differs from its own CPU picture there; ours does not.
- Masked Exposure from an imported edit still goes through the CPU when the photo is cropped, turned or lens corrected, or when the mask is feathered or blurred.
- JPEG exports with sharpening on are not compared: our Detail sharpening and darktable's capture sharpening are different edits.
- **Drags on the CPU** ([P8-95](tasks/P8-95-result.md)). D850, current Mixer figures are under P8-105 above. In a 5760x3240 window a radial mask takes about 167 ms in Fit. Plain Exposure and a radial mask stay within about 1.25 times the median there once zoomed in ([P8-103](tasks/P8-103-result.md)). Clarity, Texture and Dehaze together at 100 % met their target (438, target 450).
- **Graphics memory** ([P8-96](tasks/P8-96-result.md)). Extra memory on the card during drags from Fit to 100 %, D850 / D750 in GB: without edits 3.1 / 2.8 (5.4 / 5.2 before), Mixer 3.9 / 4.0 (7.2 / 6.9), Dehaze 5.8 / 3.7 (8.5 / 6.3), Clarity 6.2 / 4.6 (10.2 / 9.1), Clarity, Texture and Dehaze 6.4 / 6.0 (10.5 / 9.0). Smaller cards were simulated on this PC, not tested: 6, 8 and 12 GB run at the same speed as 24 once a drag has started. With 4 GB, Clarity at 100 % on a 40 to 45 MP photo does not fit and the CPU takes over, 0.3 to 0.5 s per step. Dehaze at 100 % takes about 1 ms more per step than before (5.6 to 6.7). A single full render still needs more than before P8-69 (24 MP: Dehaze 2.0 GB, Clarity 3.2). A refined mask inside a group still renders the whole photo.
- A continuous CPU drag in a 5760x3240 window: one Exposure step on the D850 takes 116 ms (darktable 522), Contrast 96 (417). Ahead, but not smooth yet: with sharpening about 4.5 updates a second. On the GPU the 45 MP file shows 17 to 18.
- Above about 134 MP (2 GB per plane) views, 100 % regions and exports run on the GPU in bands ([P8-78](tasks/P8-78-result.md)): 151 MP at 50 % 0.9 s, CPU 1.8; with a Mixer edit 3.4 against 8.8. Tested with a tiled D850 file, not with a real one. Clarity and Dehaze at 100 % and at full size, the blend of local adjustments in exports, and turned or lens corrected full-size pictures still use the CPU there.

**Reduced previews in darktable.** The matched rows above contain none of darktable's reduced previews. Older figures came from darktable-cli's export pipe, which demosaics at full quality and then resizes.
They contain no lower-quality previews. The darktable application does use them:
- A second, small preview render (at most 1440x900, or 1920x1200 with `highres_preview_mip`) replaces the demosaic with a half-size
  (Bayer) or third-size (X-Trans) shortcut when small enough, and simplifies profiled denoise. It feeds the navigator, scopes and pickers.
- After a zoom or a pan beyond the rendered area, the main view shows that preview, stretched, until the real render is ready
  (`dt_view_paint_surface`). During a slider drag it keeps the previous full-quality picture instead.
- While a crop or perspective module is in use, several modules skip steps in both renders (`IOP_FLAGS_ALLOW_FAST_PIPE`).

So a zoom can feel instant in darktable before it is finished. We compare finished renders, and LUMINEXIS never shows a stretched one.

## Open items

- **Speed:** every ported module measured so far is at least as fast as darktable's best. Open gaps lists what has not been compared yet. The highlights "opposed" time is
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
- **Slow "no advice" searches:** advice appears 0.4–0.8 s after opening a photo, including the first photo after
  launch. When a chosen relationship has no safe suggestion, the search can still take 1.7–2.1 s to conclude that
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
