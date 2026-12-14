# R1 - Rust ecosystem for a GPL RAW editor (options D/E)

Checked: 2026-12-13 (versions and dates from the crates.io API and GitHub pages fetched that day).
Items marked **[K]** come from general knowledge and were not verified this session. Items marked **[?]** are open questions that need a spike (S1) or a closer read of the source.

Licensing note used throughout: LUMINEXIS is GPL (assume GPL-3.0-or-later). Compatible with GPLv3: MIT, BSD, Apache-2.0 (Apache-2.0 is incompatible with GPLv2-only), LGPL-2.1 (via the LGPL section-3 conversion to GPL, or LGPL-2.1-or-later), LGPL-3.0, GPL-3.0. AGPL-3.0 code can be used if the combined work is distributed under GPLv3 plus AGPL section 13 terms. This is a legal point and needs the owner's confirmation. Dual "AGPL OR commercial" crates are usable under their AGPL option only.

## 1. RAW decoding

| Candidate | What it does | SPDX (crates.io) | Latest / date | Activity | Windows | Fit for GPL |
|---|---|---|---|---|---|---|
| **rawler** (dnglab) | Pure-Rust RAW parser/decoder, DNG reader/writer, camera DB, EXIF/makernotes. Has a `RawDevelop` render path and `linearize` / `dng_opcodes` examples, but no named demosaic algorithm was found [?] | LGPL-2.1 | 0.8.0, 2026-08-30 (0.7.2 2026-02-26, 0.7.1 2025-10-03, 0.7.0 2025-06-07) | Very active: repo pushed 2026-12-13, 2,224 commits, 732 stars, 80 open issues | Pure Rust, builds on Windows. Upstream README calls the Windows binary "untested". RapidRAW ships it on Windows | Yes. LGPL-2.1 linkable into GPLv3 |
| **rawloader** | Older decoder by the same author (pedrocr). Returns raw data, black/white levels, WB multipliers, colour matrix, CFA pattern. No demosaic, no pipeline | LGPL-2.1 | 0.37.2, 2026-08-15 | Maintenance mode, still releasing | Pure Rust | Yes. Superseded by rawler in practice |
| **imagepipe** | Pipeline on top of rawloader (demosaic, colour, output). The README names no algorithms. Likely basic bilinear [?] | LGPL-3.0-only | 0.5.1, 2026-08-15 | Low: 277 commits, 56 stars | Pure Rust | Yes for GPLv3 only. Too basic as a pipeline |
| **rsraw / rsraw-sys** | Safe wrapper over LibRaw. Demosaic, WB, colour correction, metadata including lens, thumbnails. Claims 400+ cameras | MIT (wrapper). LibRaw itself is LGPL-2.1 or CDDL-1.0 [K] | 0.1.1, 2026-03-21 | Early: 22 commits, 21 stars, one release | Claims Windows (MSVC) | Yes, but needs a C++ build and vendored LibRaw |
| libraw-sys / libraw-rs / libraw-rs-sys | Old FFI bindings | MIT (libraw-sys) | libraw-sys 0.1.1 (2015); libraw-rs-sys 0.0.4 (2021) | Dead | n/a | Avoid |
| libraw_rs_vendor | Vendored LibRaw 0.21.1 | not checked | 1.0.0, 2023-08-08 | Stale | n/a | Avoid |
| **rawkit** (Graphite) | ARW only, extract Bayer + metadata, simple process to RGB | not stated on page | 0.1.0, 2024-11-03 | Stale | n/a | Not usable |
| **zenraw** (imazen) | RAW/DNG decode with zenpixels. Uses rawloader/rawler. Demosaic MHC and bilinear, X-Trans only through rawler. Roadmap says RCD is planned | AGPL-3.0-only OR LicenseRef-Imazen-Commercial | 0.3.0, 2026-12-09 | Active, new (created 2026-03) | [?] | AGPL option only. Immature |
| **irradiance** | "Pure-Rust, permissive RAW reader and developer" | MIT OR Apache-2.0 | 0.3.1, 2026-12-11 (created 2026-10-29) | Brand new, 342 downloads | [?] | Licence OK, maturity unproven |
| filmcraft-dng, rust-motion-dng | Clean-room DNG/CinemaDNG decoders | not checked | 0.9.0 / 1.1.0 | New | [?] | DNG only |

Camera coverage for rawler: `SUPPORTED_CAMERAS.md` lists about 870 entries. Every entry shows "Yes" and the file has no legend or support tiers. Fujifilm, Canon (CR2, CR3 including craw/raw/sRaw/crm), Sony, Nikon (12/14/16 bit), Panasonic, Olympus and Leica DNG are all present. Format list from README: CR3, CR2, CRW, NEF, NRW, ARW, ARQ, SRF, SR2, RAF, RW2, ORF, IIQ, DNG, and others. The README does not say "X-Trans" (an independent survey does: rawler "includes X-Trans support"). Treat X-Trans decode as plausible but needs S1 verification on real files. Camera colour matrices appear in `analyze` output and in `camera_profile.rs`. WB coefficients, lens metadata (`lens.rs`) and EXIF/makernote parsing exist in rawler [partly verified: file names only]. The CR3 status has its own document in the repo. The README says "alpha state" and the API is not SemVer-stable, so pin exact versions.

Take-away: **rawler is the only serious pure-Rust choice**. It is actively maintained, covers the main vendors and is LGPL. LibRaw through rsraw is the fallback for cameras rawler lacks, but it adds C++ and a very young wrapper. RapidRAW depends on rawler and states that unsupported cameras must be added upstream first.

## 2. Demosaic, lens correction, denoise

| Item | Candidate | Licence | Version/date | Notes |
|---|---|---|---|---|
| Bayer demosaic (basic) | `bayer` | MIT/Apache | 0.1.5, 2017-07-22 | Bilinear/nearest only. Dead |
| Bayer + X-Trans | **`demosaic`** (naorunaoru) | MIT OR Apache-2.0 | 0.3.0, 2026-02-18 (3 releases in a week) | Pure Rust, no_std, CPU. Bilinear, MHC, PPG, VNG, AHD (Bayer); Markesteijn 1-pass and 3-pass, DHT (X-Trans); Quad Bayer. Author says "not blazingly fast". 2,147 downloads. No benchmarks, no differential test against darktable [?] |
| AMaZE | none found | | | AMaZE in C++ is GPL-3 (RawTherapee). Would need a port, which GPL permits |
| RCD | none found | | | zenraw's roadmap says to port from darktable's `rcd.c` or the MIT LuisSR repo. Planned only |
| LMMSE | none found | | | |
| Lens correction | **`lensfun`** (vdavid/lensfun-rs), pure-Rust port | LGPL-3.0-or-later; bundled lens DB is CC-BY-SA 3.0 | 0.7.0, 2026-04-19 | Beta. Distortion (ptlens/poly3/poly5), TCA, vignetting, projections, perspective. Author reports 1,640 test cases and max difference 4.9e-4 px against C lensfun (author's claim, not verified). 22 commits, 4 stars. Scalar only. Windows untested. Also `rust-motion-lensdb` 1.1.0 (2026-11-23). RapidRAW uses the C Lensfun [per its README] |
| Denoise | none found | | | Nothing for raw denoise (profiled non-local means, wavelets) in crates searched. Must be written, or ported from darktable (GPL) |
| Highlight reconstruction, CA, defringe, etc. | none found | | | Written from scratch |

## 3. Colour management

| Crate | What | SPDX | Version/date | Notes |
|---|---|---|---|---|
| **lcms2** (kornelski) | Wrapper for Little CMS 2 (C library, MIT [K]) | MIT | 6.3.0, 2026-11-18, 9.0M downloads | Mature and complete (ICC v2/v4, LUTs, intents, black point compensation, soft proofing). The C library is vendored through lcms2-sys [K]. Fine on Windows. Best match to darktable's own use of lcms2 |
| **moxcms** | Pure-Rust CMS | BSD-3-Clause OR Apache-2.0 | 0.9.3, 2026-12-11, 167M downloads | Very active, widely used (it is an `image`-ecosystem dependency [K]). Supports CMYK and Lab conversions and display-class profiles. Whether it has f32 LUT transforms, v4 parametric curves and exact lcms2 parity is not confirmed [?] |
| qcms | Mozilla's lightweight CMS | MIT | 0.3.0, 2024-01-09 | Display-oriented, limited. Not enough for a pro editor |
| **palette** | Colour types and conversions including Oklab, Lab, Lch, Okhsl [K] | MIT OR Apache-2.0 | 0.7.7 (crate updated 2026-08-02) | Typed colour spaces. Good for tests. Per-pixel pipelines will want hand-written WGSL/SIMD |
| CAM16 | `hct-cam16` 0.1.0 (2025-12-31), `salience` 0.1.1, `mcu-*` crates | not checked | small/new | CAM16 is a few hundred lines. Plan to write it, or port the ChromaScope Python (the oracle) |
| OKLab | `palette`, `oklab` crates [K] | | | Trivial to implement. Matches the existing S2 spike |

Take-away: ICC handling is covered (lcms2 for correctness, moxcms as a pure-Rust alternative). Scene-referred colour maths (matrices, OKLab, gamut mapping, filmic/sigmoid) is small and must be written regardless.

## 4. GPU compute, display, CPU SIMD

| Item | Facts |
|---|---|
| **wgpu** 31.0.1, 2026-12-05, MIT OR Apache-2.0, 62M downloads (27M recent). Very active (gfx-rs/wgpu) | Backends Vulkan, DX12, Metal, GL, WebGPU [K]. WGSL compute shaders, storage textures and buffers, workgroup memory, f16 shader feature where the adapter supports it [K]. `Rgba32Float` as a write-only compute storage texture works. A third-party crate (sdf2mesh) does this. Filtering 32-bit float textures needs the `float32-filterable` feature, and not all GPUs have it (Chrome WebGPU notes). Rgba16Float is the usual choice for preview, with f32 buffers for accuracy [K] |
| Performance | Not benchmarked this session. Plan: S1 measures p95 latency. Known issues to test [K]: shader compile stalls on first use (pipeline cache), DX12 driver differences, no unified memory control, large-image tiling because of max texture 2D size and buffer binding limits (typically 8192/16384 px and 128 MiB-2 GiB), readback cost for export |
| Precedent | RapidRAW (AGPL, Tauri) and CalibRaw (wgpu + WGSL compute) both use wgpu for the whole image pipeline. RapidRAW has a "direct WGPU renderer" bypassing the webview. This shows feasibility but not parity with darktable's OpenCL modules |
| CPU | `rayon` for threading (MIT/Apache [K]). `std::simd` is still nightly-only [K]. On stable use `wide`, `pulp` or `std::arch` intrinsics. The CPU fallback and export path need SIMD, since GPU-less machines and headless CLI export must work |

Display: wgpu surfaces give sRGB or linear swapchain formats. Rgba16Float swapchain, HDR and monitor-profile transforms must be done manually in a final shader. RapidRAW does this on its direct-GPU path ("monitor profile detection, HDR preview"). Per its README the path is experimental on Linux.

## 5. UI toolkits (Windows + macOS pro editor)

| Toolkit | Version/date | SPDX | Strengths | Gaps for a pro editor |
|---|---|---|---|---|
| **egui** (+eframe, egui-wgpu) | 0.38.0, 2026-12-01 | MIT OR Apache-2.0 | 32.8k stars. Immediate mode. `egui_wgpu::CallbackTrait` lets you render a custom wgpu pass inside egui, so a GPU canvas is easy. AccessKit enabled by default in eframe, with native APIs on Windows and macOS. Callbacks receive physical-pixel size, so high-DPI is manual | README warns that releases break the API, text editing/IME is limited, the look is non-native, and large layouts can be CPU-heavy. Fast for prototypes (S1), weaker for a polished multi-panel app. A canvas callback is invisible to screen readers |
| **iced** | 0.14.0 | MIT | Elm-style, wgpu renderer, custom shader widget | Accessibility is not in mainline (only in a fork on an AccessKit branch). Fewer stock widgets, API churn |
| **Slint** | 1.19.1, 2026-11-24 | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | Declarative, native-feeling, good tooling. GPL-3.0 option is free and fits LUMINEXIS | Needs wgpu texture import for the canvas [? not verified]. Accessibility and IME on Windows [?]. A future relicense to non-GPL means picking the royalty-free option (with attribution) or buying a licence |
| **Tauri** | 2.13.1 stable (3.0.0-alpha.7 exists) | Apache-2.0 OR MIT | Rust backend + web UI. RapidRAW is proof (11.5k stars, v1.7.3 on 2026-12-08) | A webview cannot guarantee colour-managed wide-gamut display. Microsoft docs say ICC apps default to the sRGB gamut unless using the compatibility helper. A custom GPU canvas needs a native overlay window or the "direct WGPU renderer" workaround, which RapidRAW calls experimental on Linux. WebView2 per-monitor profile control is poor [? general evidence only] |
| **cxx-qt** (KDAB) | 0.10.0, 2026-08-24 | MIT OR Apache-2.0 | Qt 6 + QML from Rust. Windows is in CI. Mature widgets, native accessibility, IME, high-DPI, proper multi-monitor, colour-profile support in Qt on Windows/macOS [K]. Qt itself is LGPL-3 or GPL-3 [K], fine for GPL | README says "early development, API changes frequently". Custom GPU canvas needs QRhi or a QQuickFramebufferObject with interop to wgpu (not documented in the README fetched) [?]. Heavy build toolchain (Qt SDK, C++, MSVC) |
| **gtk-rs** | not fetched | MIT (bindings), GTK is LGPL [K] | darktable's own toolkit | Windows packaging via MSYS2 is painful [K]. High-DPI and a11y are weaker on Windows. Not recommended |

Cheap checks that remain: Slint wgpu interop and accessibility on Windows, cxx-qt plus wgpu surface embedding. Both belong in S1.

## 6. Image IO / export / metadata

| Crate | Purpose | SPDX | Version/date | Notes |
|---|---|---|---|---|
| image | General codecs | MIT OR Apache-2.0 | 0.25.10, 2026-03-10 | 8/16-bit and f32 buffers. Good for tests and simple IO. ICC handling is thin [K] |
| tiff | TIFF read/write | MIT | 0.11.3, 2026-02-10 | 16-bit RGB writing works [K]. Embedding an ICC profile means writing tag 34675 yourself [K, unverified]. Also bigtiff, multi-page |
| zune-jpeg / `jpeg-encoder` / mozjpeg-sys | JPEG decode / encode | zune: MIT OR Apache-2.0 OR Zlib (checked, 0.5.16-rc3) | | `jpeg-encoder` and `mozjpeg` not checked. Choose with ICC APP2 embedding in mind. Test needed |
| **kamadak-exif** | EXIF read (no write) | BSD-2-Clause | 0.6.2, 2026-11-05 | Read-only |
| **little_exif** | EXIF read/write | MIT OR Apache-2.0 | 0.6.23, 2026-01-13 | Writes EXIF into JPEG/PNG/TIFF etc. |
| **xmp_toolkit** | Rust bindings for Adobe's C++ XMP Toolkit | MIT OR Apache-2.0 | 1.12.1 (crate 2026-12-07) | Complete XMP. C++ dependency (Adobe XMP SDK is BSD-3 [K]). Needs MSVC. Fine for sidecar-compatible XMP |
| rawler | Also writes DNG (LJPEG-92, lossy JPEG, JXL via libjxl 0.11+ at runtime) | LGPL-2.1 | 0.8.0 | Useful for DNG export |

Gap: no mature high-level "write 16-bit TIFF/JPEG/AVIF/JXL with ICC + EXIF + XMP" library that mirrors darktable's export. Assemble from the pieces above and test round trips with exiftool.

## 7. ML inference for masks

| Crate | SPDX | Version/date | Windows GPU | Notes |
|---|---|---|---|---|
| **ort** (ONNX Runtime, pyke) | MIT OR Apache-2.0 | 2.0.0-rc.15, 2026-10-19 (still a release candidate; wraps ORT 1.31). 30.8M downloads | Execution providers: DirectML (any DX12 GPU, but Microsoft says it is in sustained engineering and development moved to WinML), CUDA, TensorRT, CoreML on macOS [K], CPU fallback. Prebuilt binaries carry only some EPs. The pyke docs say others need a source build (older 1.x docs; recheck for 2.x) | De facto choice. RapidRAW uses ONNX Runtime for local subject/sky/depth/face-part masks with CPU fallback. Risk: RC status and the DirectML to WinML shift |
| tract-onnx | MIT OR Apache-2.0 | 0.23.11, 2026-11-27 | CPU only | Pure Rust. Slower, op coverage limited (SAM-class models are hard) [K] |
| candle (core) | MIT OR Apache-2.0 | 0.11.1, 2026-10-31 | CUDA, Metal. No DirectML [K] | Good for running transformers directly in Rust. No Windows non-NVIDIA GPU path |

Models (SAM/SAM2, sky segmentation, depth) are separate from the runtime. Their weight licences must be checked individually (SAM is Apache-2.0 [K]). Do this in a later research item.

## 8. Existing Rust projects to learn from

| Project | Licence | Architecture | Lessons |
|---|---|---|---|
| **RapidRAW** (CyberTimon) | AGPL-3.0 | Tauri + React/TS UI, Rust backend, rawler decode, custom WGSL shader pipeline on wgpu, ONNX Runtime AI masks, Lensfun, Rec.2020 working space, sRGB/P3/AdobeRGB/ProPhoto/Rec.2020 export. 11.5k stars, 3,423 commits, release v1.7.3 on 2026-12-08, Windows 10+ and macOS 13+ | Closest thing to a Rust darktable-style product. It is a Lightroom-style editor, not scene-referred modular. 412 open issues. A reviewer says less polished than darktable. A GPL project can read and port from it (AGPL to GPLv3 combination caveat) |
| **dnglab / rawler** | LGPL-2.1 | CLI + library. Decoders and DNG writer, TOML camera DB, regression suite downloading about 100 GiB of samples | The right foundation for ingest, and the sample corpus method is worth copying |
| CalibRaw | not checked | wgpu + WGSL compute, LibRaw + rawler | Maturity unknown |
| Graphite (rawkit) | Apache-2.0 [K] | Node-graph editor, stalled RAW support | Shows the effort of building decoders alone |
| zenraw / irradiance | see section 1 | New pure-Rust RAW developers | Evidence that the community is just starting on scene-referred RAW development |
| darktable itself | GPL-3.0 | C, OpenCL, module pipeline | The oracle (R2) |

## Recommended Rust stack for options D/E

- **Decode**: rawler (pin exact version, vendor it if the API breaks). Optional rsraw (LibRaw) behind a feature flag as a fallback for unsupported cameras.
- **Demosaic**: port darktable's RCD and PPG (GPL ports are fine, differential test against darktable-cli); take Markesteijn from the `demosaic` crate after validating it, or port darktable's. AMaZE later if parity demands it.
- **Pipeline**: own scene-referred module graph in Rust. Colour maths (camera matrix, working space Rec.2020 linear, OKLab, filmic/sigmoid, colour balance) written from scratch against the oracles, as WGSL compute for preview with a Rust CPU path (rayon + `wide`/`pulp`) for export and tests.
- **Lens**: `lensfun` (pure-Rust port, LGPL-3.0-or-later; DB is CC-BY-SA 3.0) validated against the C library, or bind the C Lensfun as RapidRAW does.
- **Colour management**: lcms2 for ICC and soft proof. moxcms is the candidate to drop the C dependency later. `palette` in tests only.
- **GPU**: wgpu. Rgba16Float for preview, f32 where accuracy needs it, tiling for large images.
- **UI**: decide at the gate with an S1 canvas test. Ranking on present evidence: (1) **egui** for fastest spike and an owned wgpu canvas, accepting weaker polish; (2) **Slint** (GPL-3.0 option) if wgpu texture import works; (3) **cxx-qt** if native widgets, accessibility and colour-managed display matter most and the C++/Qt build cost is acceptable; Tauri last for display colour reasons.
- **IO/metadata**: image + tiff (own ICC embedding), rawler DNG writer, little_exif, xmp_toolkit for XMP sidecars, jpeg encoder with ICC APP2 (test).
- **ML**: ort with DirectML/CUDA EPs on Windows, CoreML on macOS, CPU fallback. Models downloaded on opt-in.

## Top 5 risks (with evidence)

1. **No modern demosaic in Rust, no denoise.** Searches found no RCD, AMaZE or LMMSE crate. zenraw's own ecosystem survey lists "modern demosaicing such as RCD and AMaZE", "SIMD-accelerated pipeline" and lens correction as gaps. `demosaic` 0.3.0 is a one-week-old crate with 2k downloads and no benchmarks. Mitigation: port from darktable with differential tests (already the method).
2. **rawler API instability and X-Trans/CR3 coverage unverified.** The README says "alpha state" and "not yet stable", with no SemVer. The camera list has no support tiers. 80 open issues. Mitigation: pin, vendor, test the fixture corpus in S1, keep LibRaw fallback.
3. **UI toolkit trade-off with no clear winner for a colour-managed GPU canvas.** egui warns of API churn and non-native feel. iced has no mainline accessibility. cxx-qt says "early development, API changes frequently" and has no documented wgpu/QRhi interop. Tauri/WebView2 inherits the ICC-to-sRGB-gamut default on Windows and RapidRAW's own direct renderer is experimental on Linux. Mitigation: S1 must render the same canvas in two toolkits.
4. **GPU pipeline performance and portability are unproven.** wgpu is healthy (v31, 27M recent downloads) but this session has no latency data. Known constraints: float32 filtering is optional, texture size limits, driver variance on DX12, first-use shader compile. RapidRAW shows it can work but has 412 open issues. Mitigation: S1 latency measurement on named hardware, CPU reference path for every module.
5. **Dependency and licence/maintenance fragility.** ort is still a release candidate (2.0.0-rc.15) and DirectML is in sustained engineering. Several newer crates are single-maintainer and weeks old (irradiance, demosaic, zenraw, `lensfun` 22 commits). zenraw is AGPL-or-commercial. The lensfun DB is CC-BY-SA 3.0, which needs attribution and share-alike handling in the installer and docs. LGPL-2.1-only crates (rawler, rawloader) are compatible with GPLv3 only through the LGPL-to-GPL conversion clause. Get the owner's or a lawyer's read on that before shipping. Mitigation: vendor and pin, record SPDX in an ADR.

## Honest assessment: darktable-class pipeline in Rust today

Present and usable: RAW container decode for most vendors (rawler), DNG write, ICC engine (lcms2/moxcms), GPU runtime (wgpu), local-mask ML runtime (ort), EXIF/XMP IO, a lens-correction port, a CPU demosaic crate with X-Trans, and one shipping GPU RAW editor (RapidRAW) proving the architecture is feasible.

Must be written (my estimate, not measured): the scene-referred module pipeline and its parametrised history/XMP model, all tone and colour modules (exposure, filmic/sigmoid, colour balance rgb, tone equaliser, channel mixer, masks and blending), RCD/AMaZE/LMMSE demosaic, highlight reconstruction, raw/profiled denoise, chromatic aberration, GPU kernels and CPU fallbacks for every module, tiling and a pipeline cache, display colour management, and export with ICC/EXIF/XMP. Using darktable's module list from R2 as the denominator, I expect only about 10 to 20 percent of the pipeline's algorithmic surface to exist as Rust crates (decode, ICC, lens math, basic demosaic); the other 80 to 90 percent is port-or-write. This number is a judgement and should be replaced by the R2 module inventory with LOC counts.

## Sources

- crates.io API, checked 2026-12-13: https://crates.io/api/v1/crates/{rawler, rawloader, rsraw, libraw-sys, imagepipe, lcms2, moxcms, qcms, wgpu, ort, tract-onnx, candle-core, egui, iced, slint, cxx-qt, tauri, image, tiff, kamadak-exif, little_exif, xmp_toolkit, lensfun, palette, zune-jpeg, demosaic, irradiance, zenraw}; searches https://crates.io/api/v1/crates?q=demosaic, ?q=cam16, ?q=lensfun, ?q=libraw
- https://github.com/dnglab/dnglab ; https://raw.githubusercontent.com/dnglab/dnglab/main/SUPPORTED_CAMERAS.md ; https://raw.githubusercontent.com/dnglab/dnglab/main/rawler/README.md ; https://github.com/dnglab/dnglab/tree/main/rawler/src ; https://api.github.com/repos/dnglab/dnglab
- https://github.com/pedrocr/imagepipe ; https://github.com/hexilee/rsraw ; https://docs.rs/crate/rawkit/latest
- https://docs.rs/crate/zenraw/0.1.2/source/docs/rust-ecosystem.md ; https://github.com/imazen/zenraw
- https://docs.rs/crate/demosaic/0.3.0/source/README.md ; https://github.com/naorunaoru/demosaic
- https://github.com/vdavid/lensfun-rs
- https://github.com/CyberTimon/RapidRAW ; https://api.github.com/repos/CyberTimon/RapidRAW/releases/latest
- https://github.com/emilk/egui ; https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html
- https://github.com/iced-rs/iced/releases/tag/0.14.0 ; https://hexdocs.pm/plushie/accessibility.html (iced a11y fork)
- https://raw.githubusercontent.com/slint-ui/slint/HEAD/LICENSE.md
- https://github.com/KDAB/cxx-qt ; https://github.com/awxkee/moxcms
- https://learn.microsoft.com/en-us/windows/win32/wcs/advanced-color-icc-profiles ; https://onnxruntime.ai/docs/execution-providers/DirectML-ExecutionProvider.html
- https://developer.chrome.com/blog/new-in-webgpu-119 (float32-filterable)
