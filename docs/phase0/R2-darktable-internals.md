# R2 - darktable internals for LUMINEXIS Phase 0

Pinned for this report: **release-5.6.2** (published 2026-10-04, target `master`), annotated tag object `908607e556359a4167a63515a3ee7a8393ba7284` (tag object, not dereferenced to the commit; resolve with `git rev-parse release-5.6.2^{commit}` at S4). Looked at 2026-12-13; `master` had pushes the same day, so master is ahead of the tag.
Method: GitHub API / raw files at tag `release-5.6.2` plus darktable docs, read via web fetch. Nothing was cloned.

Evidence caveats (read first):
- **LOC are estimates**: GitHub gives bytes, not lines. LOC = bytes / 35 (typical for darktable C, includes comments and GUI code). Treat as +/-20%.
- Per-file licence headers were sampled (not audited across the tree). Licences of `noiseprofiles.json` and `wb_presets.json` could not be confirmed (no header). Build time could not be sourced.
- Code-structure details for exposure, sigmoid and lens come from fetched-source summaries, not a manual read.

## 1. Release, licence, size

| Item | Finding | Source |
|---|---|---|
| Latest stable | release-5.6.2 (2026-10-04); fixes: Windows focus/Alt+Tab, OpenCL fixes (highlights, filmic, Intel drivers), camera adds | https://github.com/darktable-org/darktable/releases/tag/release-5.6.2 |
| Repo licence | GPL-3.0 (LICENSE = GPLv3 text, 29 June 2007); sampled source headers say "GPL v3 or (at your option) any later version" | https://github.com/darktable-org/darktable/blob/release-5.6.2/LICENSE |
| Per-file exceptions found | `src/iop/ashift_lsd.c`: embedded LSD code is **AGPL v3 or later** (rest of file GPL3+). `src/iop/Permutohedral.h`: BSD-3 (ImageStack, A. Adams). RawSpeed (submodule): LGPL-2.1. LibRaw (submodule): LGPL-2.1 / CDDL (upstream dual; not re-verified). OpenCL headers: Khronos. libxcf, whereami, LuaAutoC are separate third-party code. `rawspeed/data/cameras.xml`: **CC-BY-SA 3.0**. | https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/iop/ashift_lsd.c ; .../src/iop/Permutohedral.h ; https://github.com/darktable-org/rawspeed ; https://raw.githubusercontent.com/darktable-org/rawspeed/develop/data/cameras.xml |
| Size | GitHub reports ~1.39 GB (history included); 13.6k stars; created 2012 | https://api.github.com/repos/darktable-org/darktable |
| Language bytes | C 23.2 MB, Lua 1.3 MB, C++ 0.86 MB, CMake 0.26 MB, Python 0.23 MB, Shell 0.21 MB, CSS, JS, others small. OpenCL `.cl` files are not broken out (counted under C or unlisted). So ~96% of listed code is C. | https://api.github.com/repos/darktable-org/darktable/languages |

Implication: LUMINEXIS is GPL, so GPL-3 code and LGPL libs are compatible; AGPL LSD would impose network-use source obligations (avoid or drop `ashift_lsd`, i.e. automatic perspective detection). CC-BY-SA data (cameras.xml, lensfun DB) needs attribution/share-alike handling for the data itself.

## 2. Pixelpipe architecture

**IOP structure** (example: `exposure.c`, source https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/iop/exposure.c):
- One `.c` file per module; params struct annotated with `$MIN/$MAX/$DEFAULT` comments, introspected via `DT_MODULE_INTROSPECTION(version, struct)`.
- Versioning: `legacy_params(self, old_params, old_version, &new_params, &size, &new_version)` upgrades step by step (exposure: v2..v7).
- Processing hooks: `commit_params` (params -> `piece->data`), `process(self, piece, in, out, roi_in, roi_out)` (CPU, OpenMP/SIMD), optional `process_cl(...)` (OpenCL, kernels in `data/kernels/*.cl`), optional `tiling_callback`, `modify_roi_in/out`, `distort_transform/backtransform` (geometry), `distort_mask`.
- GUI is separate in the same file (`gui_init`, `gui_update`, `gui_changed`; Bauhaus widgets). `process` reads only `piece->data`. Mixed in one file, so a pure-processing extract needs file surgery, though the separation is clean in intent.

**Tied to GTK/GUI**: all of `src/gui`, `src/bauhaus`, `src/dtgtk`, the GUI half of every IOP, presets UI, accelerators. `lib_darktable` is built SHARED but links GTK3 PUBLIC and `find_package(GTK3 3.24.15 REQUIRED)`; no headers, no pkg-config, no `install(EXPORT)` installed (only the .so/.dll). (https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/CMakeLists.txt)

**Pure processing** (portable in principle): per-module `process`/`process_cl`, `common/` colour (`iop_profile`, matrices, `colorspaces`), `develop/pixelpipe*.c`, blend (`blendop.cl` is 61 KB; `basic.cl` 112 KB shared kernels), masks, interpolation, OpenCL runtime. These still depend on global `darktable` state, DB, image cache and config; there is no isolated engine API.

**Default module order**: `src/common/iop_order.c` has tables legacy, v3.0 RAW/JPEG, v5.0 RAW/JPEG (default v5.0: v3.0 with `finalscale` before `colorout`). v5.0 RAW order:
rawprepare, invert, temperature, rasterfile, highlights, cacorrect, hotpixels, rawdenoise, demosaic, denoiseprofile, bilateral, rotatepixels, scalepixels, lens, cacorrectrgb, hazeremoval, ashift, flip, enlargecanvas, overlay, clipping, liquify, spots, retouch, **exposure**, mask_manager, tonemap, toneequal, crop, graduatednd, profile_gamma, equalizer, **colorin**, channelmixerrgb, diffuse, censorize, negadoctor, blurs, primaries, nlmeans, colorchecker, defringe, atrous, lowpass, highpass, sharpen, colortransfer, colormapping, channelmixer, basicadj, colorharmonizer, colorbalance, colorequal, colorbalancergb, rgbcurve, rgblevels, basecurve, filmic, sigmoid, agx, filmicrgb, lut3d, colisa, tonecurve, levels, shadhi, zonesystem, globaltonemap, relight, bilat, colorcorrection, colorcontrast, velvia, vibrance, colorzones, bloom, colorize, lowlight, monochrome, grain, soften, splittoning, vignette, colorreconstruct, finalscale, **colorout**, clahe, overexposed, rawoverexposed, dither, borders, watermark, gamma.
(https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/common/iop_order.c). Note `agx` is a newer module (in 5.6) alongside sigmoid and filmicrgb; `colorharmonizer` and `colorequal` are present.

**Library use options**

| Route | Supported? | Evidence |
|---|---|---|
| libdarktable | Not a supported SDK: shared lib exists but links GTK, no headers/ABI installed, global singleton `darktable`. | CMakeLists above; LUMINEXIS README 3.1 agrees |
| darktable-cli | Supported, headless (console build), documented. | https://docs.darktable.org/usermanual/development/en/special-topics/program-invocation/darktable-cli/ |
| Lua API | Supported scripting inside the app (`--luacmd`, luarc); embedded interpreter, `lua-scripts` submodule. I could not fetch the API page (404), so whether it can write IOP params is **unverified**; assume no direct param-struct access. | https://docs.darktable.org/lua/stable/lua.api.manual/darktable/ (not read) |

## 3. Phase 1 panel -> IOP inventory

Source: https://api.github.com/repos/darktable-org/darktable/contents/src/iop?ref=release-5.6.2 and `data/kernels?ref=release-5.6.2` (bytes). "OpenCL" = kernel file(s) in `data/kernels` (bytes). Difficulty: S = self-contained math, M = needs colour-pipeline helpers, H = heavy (stateful/ROI/external data).

| Panel | IOP files (LOC est.) | OpenCL | External deps | Difficulty / notes |
|---|---|---|---|---|
| Profile / WB | `temperature.c` (2170), `rawprepare.c` (940), `colorin.c` (2190), `channelmixerrgb.c` = colour calibration (4940), `colorout.c` (900) | `channelmixer.cl` 22 KB (shared), `basic.cl` | LittleCMS (colorin/out ICC), exiv2 metadata, `wb_presets.json`, camera matrices from rawspeed `cameras.xml` / `colorin` embedded | temperature: S (3 multipliers + CCT->chromaticity). rawprepare: S. colorin/colorout: M (ICC, profile list, gamut clip, working-profile plumbing). colour calibration: **H** (CAT16/Bradford/XYZ/LMS/Bradford variants, illuminant detection, GUI-coupled solver, `iop_profile` coupling) |
| Basic | `exposure.c` (1290), `toneequal.c` (3400), tone mapper (below), `colorbalancergb.c` (2470) | `basic.cl`, `colorbalancergb` kernels in `basic.cl` | Guided filter / `gaussian.cl` for toneequal | exposure: S. toneequal: M-H (multi-scale guided-filter mask, histogram GUI) |
| Rendering | `sigmoid.c` (1210), `agx.c` (3350), `filmicrgb.c` (5830, plus `filmic.c` legacy 1750) | `sigmoid.cl` 12 KB, `agx.cl` 10 KB, `filmic.cl` 53 KB | matrices, custom primaries helper | sigmoid: **S-M** (log-logistic curve, two modes, ~15 params, matrices). agx: M. filmicrgb: **H** (spline, reconstruction, many modes). |
| Presence | `atrous.c` contrast equalizer (1840), `diffuse.c` diffuse/sharpen (2160), `bilat.c` local contrast (470) + `bilateral.cc` (370), `hazeremoval.c` (1010) | `atrous.cl` 3.5 KB, `diffuse.cl` 12 KB, `bilateral.cl` 11 KB, `locallaplacian.cl` 10 KB, `hazeremoval.cl` 5.5 KB, `guided_filter.cl` 13 KB | none | atrous: M (a-trous wavelets). diffuse: **H** (PDE, many params, iteration, ROI padding). hazeremoval: M. bilat: S-M |
| Colour | `colorbalancergb.c` (saturation/chroma/vibrance), `vibrance.c` (185, legacy), `velvia.c` | `basic.cl` | none | colorbalancergb: M (Ych / dt UCS 22 maths, masks of tonal ranges) |
| Tone curve | `rgbcurve.c` (2110), `tonecurve.c` (2290) | `rgbcurve.cl` 2.3 KB | spline code in `common/curve_tools`, `rgb_norms.h` | M (monotone cubic splines, per-channel/norm modes, Lab vs RGB) |
| Colour mixer | `colorequal.c` (3380), `colorzones.c` (3040) | `colorequal.cl` 22 KB | guided filter for smoothing | colorequal: M-H (dt UCS hue/sat/bright curves, optional guided-filter mask). colorzones: M |
| Colour grading | `colorbalancergb.c`, legacy `colorbalance.c` (2180) | `basic.cl` | none | M |
| Detail | `sharpen.c` (450), `diffuse.c`, `denoiseprofile.c` (4250), `nlmeans.c` (470), `rawdenoise.c` (1020), `atrous.c` | `sharpen.cl` 4.4 KB, `denoiseprofile.cl` 17 KB, `nlmeans.cl` 7.5 KB, `dwt.cl` | `noiseprofiles.json` (1.8 MB, camera/ISO fits), Exif for ISO | sharpen: S. denoiseprofile: **H** (VST, NLM and wavelet variants, per-camera profile interpolation, GUI curves). |
| Optics | `lens.cc` (4490), `cacorrect.c` (1560), `cacorrectrgb.c` (885), `defringe.c` (450) | none for lens in kernel list as separate .cl (lens kernels are in `extended.cl` 36 KB); `cacorrectrgb` uses `gaussian.cl` | **lensfun** (rejects lensfun >= 0.3.95 per source guard; LGPL3, DB CC-BY-SA), embedded-metadata correction for Sony/Fuji/DNG/Olympus | lens: **H** (database, distort/backtransform for masks, interpolation, tiling). cacorrect (RAW CA): M |
| Geometry | `crop.c` (1860), `flip.c` (540), `clipping.c` (3390), `ashift.c` (5900) + `ashift_lsd.c` (2270, AGPL) + `nmsimplex` (310), `rotatepixels`, `scalepixels`, `finalscale` | `extended.cl` has warp kernels | `interpolation.c` (Lanczos/bicubic) | crop/flip: S. clipping/ashift: **H** (ROI chain, distort transform for masks, solver; LSD AGPL) |
| Effects | `grain.c` (530), `vignette.c` (1010), `graduatednd.c` | `noise_generator.h` | none | S |
| Raw front end | `demosaic.c` (2080) + `demosaicing/` (rcd 820, ppg 245, vng 570, amaze 1630, xtrans 3440, lmmse, basics 650), `highlights.c` (1500) + `hlreconstruct/` (6 files, ~3750), `hotpixels` (470), `invert`, `denoiseprofile` | `demosaic_rcd.cl` 15 KB, `ppg` 24 KB, `markesteijn` 31 KB, `vng` 11 KB | rawspeed/LibRaw buffers | RCD/PPG: M; X-Trans/Markesteijn: H; highlight "opposed"/"laplacian": M-H |

**Total LOC, minimal Phase 1 module set** (estimate, IOP `.c` only): rawprepare, temperature, highlights(+opposed), demosaic(+RCD, PPG, basics), colorin, channelmixerrgb, exposure, toneequal, sigmoid, colorbalancergb, rgbcurve, colorequal, atrous, diffuse, sharpen, denoiseprofile, lens, crop, flip, ashift (without LSD), grain, vignette, colorout, gamma, finalscale = **about 55k LOC of C** (~35% GUI-coupled code inside those files). Adding filmicrgb and agx: +9k. Excluded and unmeasured: pipeline/blend/masks/iop_profile/interpolation/OpenCL runtime/ICC glue (likely a further tens of kLOC) and ~150 KB of module-specific kernels. Fork route (A) keeps all of it; port routes must rebuild the excluded infrastructure.

## 4. RAW decoding and data

| Topic | Finding |
|---|---|
| Decoders | **RawSpeed** (C++, LGPL-2.1, submodule `src/external/rawspeed`, branch develop) is primary; **LibRaw** (submodule, or system >= 0.21.0 via `USE_LIBRAW`/`DONT_USE_INTERNAL_LIBRAW`) is fallback and always handles **CR3** and X3F (source `imageio_rawspeed.cc` skips `cr3`, `imageio_libraw.c`). RawSpeed is "not a separate library" per its README, so it is embedded. |
| Camera support | `rawspeed/data/cameras.xml` (CC-BY-SA 3.0, ~740k chars; black/white levels, CFA, crops, aliases, colour matrices), loaded from `<datadir>/rawspeed/cameras.xml`. |
| Noise profiles | `data/noiseprofiles.json` (1.8 MB, per camera/ISO, contributed by users with "contributed by" comments); **licence not stated in file**, covered by repo GPL-3 by default; unconfirmed. |
| WB presets | `data/wb_presets.json` (4.6 MB, Canon etc. per model); no licence header; same caveat. |
| Base curves | Not data files: presets for `basecurve.c` (86 KB) are compiled into the module source (GPL). |
| Lens DB | lensfun (external dependency, DB CC-BY-SA per old Debian copyright; verify current). |

Sources: https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/src/imageio/imageio_rawspeed.cc ; .../imageio_libraw.c ; https://api.github.com/repos/darktable-org/darktable/contents/data?ref=release-5.6.2

## 5. darktable-cli as oracle

Docs: https://docs.darktable.org/usermanual/development/en/special-topics/program-invocation/darktable-cli/ and .../darktable/ (core options).

| Need | Mechanism |
|---|---|
| Render with XMP | `darktable-cli in.raw edit.xmp out.tif`; with no XMP argument it looks for the input's sidecar; `--library` reads history from a DB instead; `--style NAME [--style-overwrite]` (needs `--core --configdir`) |
| Isolation | `--core --library :memory: --configdir <dir> --cachedir <dir> --tmpdir <dir>`; `--apply-custom-presets 0` (allows concurrent instances; disables `--style`) |
| Disable OpenCL | `--core --disable-opencl` |
| Threads | `--core -t <n>` (only `-t` is documented) |
| Settings per run | `--core --conf key=value` (not persisted), e.g. `plugins/imageio/format/tiff/bpp=16`, `.../tiff/compress=0` |
| Size / sampling | `--width/--height`, `--hq`, `--upscale`; for oracle use full size |
| Output ICC | `--icc-type`, `--icc-file`, `--icc-intent`, `--pq-peak` (values via `--help icc-type`); formats incl. TIFF 8/16/32, EXR 16/32, PFM, JXL |
| Reproducible module params | Params are binary structs serialised into XMP history (per-module version, hex or gz+base64, plus `blendop_params`, `multi_priority`, `iop_order`). **Not documented in the pages I read**; best approach: create the edit in the GUI/Lua, copy the XMP, pin darktable version, never hand-edit blobs. A parameter-struct writer (from introspection output) would be needed for sweeps. Unverified detail: exact XMP encoding. |
| Non-determinism | Docs have no determinism section. Known: OpenCL vs CPU differ slightly (manual asks users to report "significant differences"; darktable-tests tracks CPU-vs-GPU pixel counts) (https://discuss.pixls.us/t/cpu-vs-gpu-report-large-deviations/34890); OpenCL falls back to CPU on runtime error; export depends on saved export-module config in GUI mode; thread-count float reduction order, `hq` resampling and the DB-over-XMP precedence once imported (https://docs.darktable.org/usermanual/development/en/overview/sidecar-files/sidecar/) are further variance sources. Noise-generator modules (grain, dither) use seeded noise in source, but repeatability needs measuring in S3. |

Recommended S3 recipe: `darktable-cli X.dng X.xmp out.tif --out-ext tif --core --disable-opencl -t 1 --library :memory: --configdir <tmp> --cachedir <tmp> --conf plugins/imageio/format/tiff/bpp=32` then run twice and diff.

## 6. Builds and platforms

| Topic | Finding |
|---|---|
| Windows (official) | MSYS2 UCRT64 (or CLANG64 / CLANGARM64): `pacman` ~40 libs (gtk3, exiv2, lensfun, libraw, lua54, openexr, sqlite3 ...), `git submodule update`, `./build.sh --build-generator Ninja` or CMake+Ninja; NSIS installer `cmake --build build --target package` (x64 only). https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/packaging/windows/README.md |
| Compilers | Clang 15+, GCC 12+, MinGW-w64 10+, XCode 15.2+; CMake 3.18; GTK 3.24.15; required also GLib, SQLite, curl, libpng, Exiv2, potrace, pugixml, Lensfun, libjpeg, LibTIFF, LCMS2; optional OpenMP, OpenCL, Lua 5.4, gphoto2, heif, jxl, webp, ONNX Runtime 1.18 (AI features). https://raw.githubusercontent.com/darktable-org/darktable/release-5.6.2/README.md |
| Build time | **Not found**; only forum remarks that it is slow. Measure in S4. |
| Known Windows blockers | Printing unsupported on Windows; Lua scripts fail when run from MSYS terminal (use the installed build); installer is machine-optimised unless `-DBINARY_PACKAGE_BUILD=ON`; no NSIS on Arm; libgphoto2 env/Zadig quirks. Forum threads report occasional MSYS2 build breaks after package updates. |
| macOS | Supported on Apple Silicon macOS 14+ and Intel macOS 15+; Homebrew/MacPorts build docs. Apple deprecated OpenCL but it still runs on Apple Silicon (M1 Max via OpenCL 1.2; community reports for macOS 26.5). A Metal PR and an experimental Slang/Metal path exist (M4 Pro full export 179 ms vs 297 ms OpenCL), not in a release. No official OpenCL removal timeline found. https://discuss.pixls.us/t/dt-acceleration-with-macos-26-5/57906 ; https://discuss.pixls.us/t/testers-wanted-experimental-slang-gpu-path-for-darktable-metal-vulkan/61583 |

## 7. Feasibility verdicts

| Option | Verdict | Evidence / risk |
|---|---|---|
| **A** Fork, redesigned GTK views | **Feasible; best fidelity and lowest engine risk; highest UI-toolkit constraint.** Windows build is the official path (MSYS2); engine, RAW, masks, history, ICC, export come free; module GUIs are inside IOP files so a semantic layer must drive params via history/introspection. Risks: GTK3 styling limits, merge burden (5.6 adds agx, colorharmonizer, AI/ONNX code), AGPL LSD must be dropped if not wanted, large dependency set. |
| **B** Extract pixelpipe as library | **High risk / not recommended now.** `lib_darktable` is GTK-linked, exports no headers or stable ABI, relies on a global `darktable` singleton, DB, image/mipmap caches and `dt_conf`; IOP files interleave GUI and processing. Extraction means large patching and permanent rebase cost. A narrow variant (headless engine process driven by history) is cheaper but is effectively C. |
| **C** darktable-cli / XMP behind Python/Qt | **Feasible as prototype and as oracle; not interactive.** Per-render process spawn, full pipeline, no live preview or partial ROI; good for S3 baselines and batch export. Parameter authoring needs XMP blob writing. Lua is the likelier automation path but unverified here. |
| **D/E** Rust port using darktable as oracle | **Feasible module by module; scope decides.** Self-contained, good early ports: exposure, temperature/WB multipliers, rawprepare, sigmoid (and agx), rgbcurve/tonecurve, colorbalancergb (needs dt UCS 22 maths), sharpen, grain, vignette, crop/flip, colorout/colorin matrix paths, RCD/PPG demosaic. Medium: toneequal, colorequal, atrous, bilat, hazeremoval, highlights "opposed". **Hard:** filmicrgb (spline + reconstruction + many modes), color calibration `channelmixerrgb` (CAT/illuminant/solver), `diffuse or sharpen` (iterative PDE), `denoiseprofile` (VST + per-camera `noiseprofiles.json` + NLM/wavelet), `lens` (lensfun + embedded metadata + mask distort), `ashift`, X-Trans demosaic, full blend/mask engine, retouch/liquify. Oracle caveat: bit-exact match to OpenCL is unrealistic; use per-module tolerance vs CPU path with OpenCL off. GPL permits porting code; keep provenance. Minimal Phase 1 set is ~55k LOC of C plus unmeasured infrastructure; a Rust port of the easy+medium subset is a large multi-month effort before parity. |

Suggested next evidence (not done here): resolve tag to commit; clone and count real LOC per module with `cloc`; time the MSYS2 build (S4); check Lua API for IOP parameter access; confirm licences of `noiseprofiles.json`/`wb_presets.json` with upstream.
