# Third-party licences

LUMINEXIS is GPL-3.0-or-later. Everything reused is recorded here.

| Component | Where | Licence | Notes |
|---|---|---|---|
| darktable 5.6.2, commit `20891f6c6fa7be995e5bf9dff9d1ee5062051773` | Staged at `luminexis/runtime/darktable/` (git-ignored; not committed) | GPL-3.0-or-later | Built in the read-only tree `spikes/s4_dt_build`. The runtime holds `libdarktable.dll`, `lib/darktable` modules, `share/darktable` data, and `LICENSE` / `AUTHORS` from that install. |
| darktable 5.6.2 camera and profile data | `luminexis/crates/lx-camdata`, `ports/lx-op-denoiseprofile/data/noiseprofiles.json` | GPL-3.0-or-later | Pinned WB and noise JSON, EXIF illuminant/adaptation and measured profile tables, LibRaw-facing aliases, resolution logic, and the test-only capture harness. The WB data credits Udi Fuchs and other UFRaw/darktable contributors. |
| LibRaw 0.22.0 camera coefficient and Canon ID tables | `luminexis/crates/lx-camdata/src/tables.rs` | LGPL-2.1-only OR CDDL-1.0 | From the LibRaw source in the pinned darktable build. Attribution and extraction script accompany the plain-text tables. Licence texts are in `ports/lx-libraw`. EOS R6 Mark III and PowerShot V1 rows are from later LibRaw `src/tables/colordata.cpp` and `internal/libraw_cameraids.h` (same licence). |
| darktable hotpixels algorithm, 5.6.2 | `ports/lx-op-hotpixels`, `luminexis/crates/lx-pipe/src/gpu/hotpixels.wgsl` | GPL-3.0-or-later | Rust and WGSL translations of `src/iop/hotpixels.c`. |
| darktable cacorrect and cacorrectrgb algorithms, 5.6.2 | `ports/lx-op-cacorrect`, `luminexis/crates/lx-pipe/src/gpu/fringes.wgsl` | GPL-3.0-or-later | Rust and WGSL translations of `src/iop/cacorrect.c` (Emil Martinec, RawTherapee) and `src/iop/cacorrectrgb.c`. |
| darktable toneequal, channelmixerrgb and opposed highlights algorithms | `luminexis/crates/lx-pipe/src/gpu/{toneequal,channelmixerrgb,highlights}.wgsl` | GPL-3.0-or-later | WGSL translations through the in-repo CPU ports. The source mapping is recorded in `docs/ports/toneequal.md`, `docs/ports/channelmixerrgb.md` and `docs/tasks/P4-44-result.md`. |
| MSYS2 UCRT64 runtime DLLs | Same runtime directory, `bin/` | The MinGW-w64 / MSYS2 package each DLL came from (GPL, LGPL, and permissive; see the MSYS2 package metadata) | Resolved with `ldd` from `dtbridge.dll`, `libdarktable.dll`, and the darktable modules. Listed in `luminexis/runtime/darktable/dll-manifest.txt` and `docs/tasks/P1-01-result.md`. Not committed. |
| Little CMS 2.20 (`lcms2-sys` 4.2.0) | `luminexis/crates/lx-cms` | MIT | Bundled upstream source built statically; sole native ICC wrapper. P4-69 oracle captures also use the existing shipped darktable runtime DLL. |
| lensfun 0.3.4 (library, ported to Rust) | `ports/lx-lensfun` | LGPL-3.0-or-later | A Rust port of the lensfun library as darktable 5.6.2 ships it (MSYS2 `mingw-w64-ucrt-x86_64-lensfun` 0.3.4-8). Attribution kept in the source; licence texts in the crate. Verified against the shipped `liblensfun.dll`, which is not linked into LUMINEXIS. |
| lensfun lens database | darktable's `share/lensfun/version_1` (used by tests; not yet bundled) | CC BY-SA 3.0 | Calibration data. If bundled or downloaded later, it keeps its licence and attribution. |
| LibRaw 0.22.0 as bundled with darktable 5.6.2 | `ports/lx-libraw` | LGPL-2.1-only OR CDDL-1.0 | Rust translations retain LibRaw LLC attribution. The crate carries `COPYRIGHT`, `LICENSE.LGPL` and `LICENSE.CDDL`. The bundled `libraw.a` and `libraw_r.a` are linked into test executables. ColorData SubVer 65/66 offsets and the EOS R6 Mark III / PowerShot V1 calibrations follow later LibRaw `src/metadata/canon.cpp` and `src/tables/colordata.cpp` (same licence). |
| X3F tools (Roland Karlsson), bundled in LibRaw | `ports/lx-libraw/src/decoders/x3f` | BSD-3-Clause | Rust translation of LibRaw's bundled X3F decoder; the crate carries `LICENSE.X3F`. |
| `dtbridge` C shim | `luminexis/crates/lx-dtbridge/c/` | GPL-3.0-or-later | Original LUMINEXIS code (from spike S6). It is not a copy of darktable sources. The build reads darktable's internal headers from `spikes/s4_dt_build` and does not write there. |
| Instrument Sans, regular variable font | `luminexis/crates/lx-app/ui/fonts/InstrumentSans.ttf` and `InstrumentSans-OFL.txt` | SIL Open Font License 1.1 | Unmodified [Google Fonts distribution](https://github.com/google/fonts/tree/main/ofl/instrumentsans), font SHA-256 `b24f1812584816958afcf22e22d08e44318c5e51651e25d2438efdde389b33b1`. |
| Geist Mono, regular variable font | `luminexis/crates/lx-app/ui/fonts/GeistMono.ttf` and `GeistMono-OFL.txt` | SIL Open Font License 1.1 | Unmodified [Google Fonts distribution](https://github.com/google/fonts/tree/main/ofl/geistmono), font SHA-256 `d00e590b8eb3a59acc329b2d044fd143ae935090b7da33199ebee27cc7de8196`. |
| GreyCard mask geometry, brush schema, and composition maths | `luminexis/crates/lx-mask/` | GPL-3.0-or-later | Lifted from `spikes/s5_greycard/src/crates/greycard-edit/src/mask.rs` and `brush.rs`; CPU reference implementation. GreyCard Edit/Look types, AI inference, UI, GPU code, and sidecars are excluded. |
| GreyCard capture sharpening, v0.14.1 (`4fe2c50b310b6c896c76380f814ad97fb576f827`) | `ports/lx-op-sharpen/src/capture.rs`, `luminexis/crates/lx-pipe/src/gpu/capture_sharpen.wgsl` | GPL-3.0-or-later | From [GreyCard](https://github.com/jessolmstead/greycard) `greycard-core/src/develop/{sharpen,dual,sum}.rs`. GreyCard credits RawTherapee's capture sharpening and detail blend, copyright 2019 Ingo Weyrich. The WGSL kernel follows the ported tiled CPU reference. |
| GreyCard defringe, v0.14.1 | `ports/lx-gc-defringe` | GPL-3.0-or-later | From [GreyCard](https://github.com/jessolmstead/greycard), `greycard-core/src/develop/{defringe,dual,sum}.rs` and `greycard-core/src/color.rs`. GreyCard credits RawTherapee's `PF_correct_RT`, copyright 2008–2010 Emil Martinec, with optimizations by Ingo Weyrich in 2013 and 2018. |
| GreyCard Auto white-balance estimate (`auto_neutral`) | `luminexis/crates/lx-semantic/src/auto_wb.rs` | GPL-3.0-or-later | Exact port of GreyCard `greycard-core/src/color.rs` `auto_neutral` and its helpers. Grey-edge illuminant estimate with an as-shot prior. |
| GreyCard Light Auto idea | `luminexis/crates/lx-app/src/light_auto.rs` | GPL-3.0-or-later | The restrained, deterministic Light Auto idea is taken from GreyCard `greycard-edit/src/auto.rs`. GreyCard aims through its own display curve, so none of its slider numbers are used; LUMINEXIS measures its own pipeline. |
| GreyCard vignette, grain and glow, v0.14.1 | `ports/lx-gc-effects`, `luminexis/crates/lx-pipe/src/gpu/{glow,grain,vignette}.wgsl` | GPL-3.0-or-later | From [GreyCard](https://github.com/jessolmstead/greycard) `greycard-edit/src/{vignette,grain}.rs` and `greycard-core/src/develop/effects.rs`. |
| `winresource` 0.1.34 | `luminexis/crates/lx-app/build.rs` (Windows build only) | MIT | Embeds the Windows `.exe` icon and version resource. Not used on macOS, which supplies the bundle icon from the approved artwork. |
| Slint FemtoVG renderer 1.19.1, patched copy | `luminexis/vendor/i-slint-renderer-femtovg` | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | Unmodified licence files kept. Local change: catch a lost-device panic in the wgpu draw and skip that frame. Carried forward by re-applying the same wrap on a newer Slint renderer crate. |

ChromaScope's FiveK-derived Retoucher looks are research-only and are not shipped.

## Local AI engines and model downloads

`lx-ai` ports GreyCard 0.14.1's Rust AI engines and the GreyCard Core masking
and RAW noise routines under GPL-3.0-or-later. Source paths are listed in
[the AI port dossier](ports/ai-engines.md). `ort` and `ort-sys` 2.0.0-rc.13
(MIT OR Apache-2.0) use `load-dynamic` and API 27. The dependency does
not link or download an ONNX Runtime library at build time.

GreyCard's Windows x64 WebGPU runtime uses the Pyke ONNX Runtime 1.28.0
archive pinned by `ort-sys` 2.0.0-rc.13. Its Windows runtime files carry
the following licences.

- `onnxruntime.dll` is built from the archive's static library. ONNX
  Runtime is MIT and includes Microsoft's third-party notices.
  [ONNX Runtime licence](https://github.com/microsoft/onnxruntime/blob/v1.28.0/LICENSE)
  and [third-party notices](https://github.com/microsoft/onnxruntime/blob/v1.28.0/ThirdPartyNotices.txt).
- `webgpu_dawn.dll` is Dawn and Tint, copyright The Dawn & Tint Authors,
  under BSD-3-Clause, with separate notices for bundled dependencies.
  [Dawn licence](https://dawn.googlesource.com/dawn/+/refs/heads/main/LICENSE).
- `dxcompiler.dll` is Microsoft's DirectX Shader Compiler, under the
  University of Illinois/NCSA Open Source License with LLVM and other
  third-party notices. `dxil.dll` is Microsoft's DXIL validator and
  carries the Microsoft Software License Terms supplied with the DXC
  binary release. Dawn loads these DLLs for Direct3D 12 shader compilation
  and validation. [DXC licence](https://github.com/microsoft/DirectXShaderCompiler/blob/main/LICENSE.TXT)
  and [DXC binary releases](https://github.com/microsoft/DirectXShaderCompiler/releases).

Optional CUDA is tried first when enabled. The Windows default tries
WebGPU and then CPU. The Microsoft 1.28.0 CPU-only packages (MIT plus
accompanying third-party notices) provide
the fallback for Windows x64 processors missing the required instructions
and Windows ARM64. A runtime supplied explicitly via `LUMINEXIS_ORT_DYLIB`
uses its own licences and provider availability. ONNX Runtime telemetry
is disabled.

Model files are never bundled. The store displays the model's terms before
a first-use download, verifies its SHA-256, and retains the licence notice
beside the weight files. Inference runs locally.

- **BiRefNet lite** (MIT), original and GreyCard WebGPU ONNX rewrite. The
  backbone was pretrained on ImageNet.
- **EoMT-S COCO Panoptic 640** (MIT), with a DINOv2 backbone (Apache-2.0).
- **SAM 2.1 Hiera Small** (Apache-2.0). Meta released the weights and owns
  the research-only SA-1B training data.
- **SAM 3** (Meta SAM License). GreyCard supplies the exported encoder,
  decoder and preset embeddings. The download sheet includes the full
  custom licence.
- **Depth Anything 3 Metric Large** (Apache-2.0 in the GreyCard registry
  and accompanying licence text, upstream model revision `4010e39`).
  The [upstream model card](https://huggingface.co/depth-anything/DA3METRIC-LARGE)
  also lists Apache-2.0.
- **Big-LaMa** (Apache-2.0), GreyCard's dynamic ONNX export.
- **RORem and RORem Fast** (CreativeML Open RAIL++-M). The same use-based
  restrictions apply to both, with the licence displayed at download.
  GreyCard records non-commercial training sources for the fine-tuned model.
  The fast variant uses a distilled LCM LoRA and shares base assets, with
  a separate licence notice.
- **GreyCard Bayer denoise** Fast v19, Balanced v15 and Best v20
  (GPL-3.0-or-later), including the platform-specific Core ML fp16 variants.
- **GreyCard X-Trans denoise** Fast, Balanced and Best (GPL-3.0-or-later),
  adapted from the corresponding Bayer tiers.

## ChromaScope (owner's own project)
`lx-chroma` ports ChromaScope's analysis, harmony fitting and advice (C:\Dev\ChromaScope, Python). The owner confirmed
on 2026-12-15 that ChromaScope is licensed under **GPL-3.0-or-later**, the same licence as LUMINEXIS, so the ported
code is distributed under GPL-3.0-or-later.

P5-04 uses CC0-1.0 Nikon corpus images listed in `C:\Dev\LUMINEXIS_data\corpus\nikon\manifest.json`
for numeric sweeps and review crops. The source RAWs remain outside this repository. The grey ramp and the
synthetic colour charts are generated by LUMINEXIS.
The optional portrait check reads ChromaScope's existing `tests/data/astronaut.png`, a public-domain NASA portrait
of Eileen Collins supplied via scikit-image 0.19.3 according to the fixture's README. The image is used read-only.

- darktable 5.6.2 rgbcurve and curve_tools (GPL-3.0-or-later): arithmetic transcribed into ports/lx-op-rgbcurve/src/lib.rs; generated reference TU ports/lx-op-rgbcurve/cref/trace_rgbcurve.c and trace_tu.c are derived from the corresponding darktable source/introspection TU by cref/build.py. Rebuilt objects, GIMPLE and trace DLLs are derived from the same GPL source for oracle validation.
- darktable 5.6.2 colorequal, its UCS helpers, choleski.h and gaussian.c (GPL-3.0-or-later): shipped compiler arithmetic transcribed into `ports/lx-op-colorequal/src/{lib,lut,ucs,filter,gauss,crt}.rs`. The prior extracted adjustment LUT C and its associated headers are archived in `ports/lx-op-colorequal/cref/gcc/`. `cref/build.py` generates trace_colorequal.c and trace_tu.c from darktable's colorequal and introspection sources and rebuilds GPL objects and GIMPLE for test-only oracle validation.
- darktable 5.6.2 filmicrgb (GPL-3.0-or-later), generated reference TU trace_filmicrgb.c and trace_tu.c and compiler output in ports/lx-op-filmicrgb/cref are test-only derivatives of the shipped darktable source. The reciprocal estimate table is reused from the GPL LUMINEXIS RCD port (P4-43, hardware-extracted Intel table).
- Filmic GPU pointwise shader (`luminexis/crates/lx-pipe/src/gpu/filmic.wgsl`), GPL-3.0-or-later derivative of darktable 5.6.2 Filmic and the LUMINEXIS CPU port. The CPU port's P4-43 Intel reciprocal table is reused by the GPU upload.
- Filmic reconstruction shader (`luminexis/crates/lx-pipe/src/gpu/filmic_recon.wgsl`), GPL-3.0-or-later derivative of darktable 5.6.2 `data/kernels/filmic.cl` and CPU filmicrgb. The reconstruction math lookup is generated from the CPU port's UCRT calls at runtime; no external profile or image assets are bundled.
- Naga 24.0.0 (MIT OR Apache-2.0), already a transitive wgpu dependency, is used directly by the Filmic GPU pipeline to validate WGSL and emit bounds-checked SPIR-V with explicit NoContraction decorations. No Naga source files are copied.
- zlib-rs 0.6.9 (**Zlib** licence), used directly through `flate2`'s `zlib-rs` feature for the PNG writer and the compressed TIFF writer. Its licence is the zlib licence, which is GPL-3 compatible: it permits use in a GPL program and imposes no further condition on the combined work. The reason for choosing it over `flate2`'s default `miniz_oxide` backend is that only the zlib-compatible backends implement `Compress::set_dictionary`, which the parallel PNG block splitter needs to prime each block with the bytes before it. No zlib-rs source files are copied; it is used as a library.
- Base curve GPU fusion shader (`luminexis/crates/lx-pipe/src/gpu/basecurve_fusion.wgsl` and fusion entry in `basecurve.wgsl`), GPL-3.0-or-later derivative of darktable 5.6.2 `data/kernels/basecurve.cl` and the CPU basecurve port.

The P4-67 toneequal GPU twin reuses `ports/lx-op-filmicrgb/src/rcp_table.rs` and `rsqrt_table.rs` (repository GPL-3.0-or-later, Intel hardware estimate tables measured and verified by the existing ports). It imports the table implementations and uploads the estimates to the shader without duplicating the source files.

- P4-68 LCh and inpaint GPU shader (`luminexis/crates/lx-pipe/src/gpu/highlights_modes.wgsl`), GPL-3.0-or-later derivative of darktable 5.6.2 highlights reconstruction C and the in-repo CPU port; LCh structural comparison uses `data/kernels/basic.cl`.
P4-62 Step 6 generates temporary copies of darktable's colorbalancergb.c and introspection_colorbalancergb.c under ports/lx-op-colorbalancergb/cref using build.py. These are from the pinned s4 darktable build (GPL-3.0-or-later), with trace-only additions. Generated objects, DLLs, and source copies are local research artifacts. The original LUMINEXIS driver and scripts are GPL-3.0-or-later.

- **RAW decoder corpus (2026-12-20), CC0-1.0 from raw.pixls.us:** 88 files (about 1.9 GB) across ten format families
  (Nikon, Sony/Minolta, Fujifilm, Canon CR2/CRW, DNG, Panasonic/Leica, Olympus/OM, Pentax, Samsung/Phase One/Leaf,
  Hasselblad/Kodak/Epson/Sinar), for the rawspeed port. They are stored outside the repo, read-only, and SHA-256
  verified against the site's published checksums. Manifests are in
  `C:\Dev\LUMINEXIS_data\corpus
awspeed\<family>\manifest.json`.
- **LibRaw extra corpus (2026-12-21), CC0-1.0 from raw.pixls.us:** 47 files (about 855 MB) for LibRaw's remaining
  branches: Sony SRF/SR2/ARQ, Phase One IIQ, Sigma X3F, more Canon CR3, Fujifilm SuperCCD, older Nikon and Kodak. Stored
  outside the repo, read-only, SHA-256 verified; manifests in `C:\Dev\LUMINEXIS_data\corpus\libraw-extra\<group>\manifest.json`.
- **High-resolution corpus (2026-12-20), CC0-1.0 from raw.pixls.us** (stored outside the repo, read-only, SHA-256
  verified against the site's published checksums). Manifests are in `C:\Dev\LUMINEXIS_data\corpus\<maker>\manifest.json`:
  - Sony ILCE-7RM5 (61.2 MP, 14-bit compressed ARW);
  - Fujifilm X-T5 (40.9 MP X-Trans, 14-bit compressed RAF);
  - Fujifilm GFX100S (103.4 MP, 14-bit lossless compressed RAF);
  - Hasselblad X2D 100C (105.3 MP, 16-bit 3FR).

  All four decode in darktable 5.6.2.

- libjpeg-turbo 3.2.1 (IJG and Modified BSD terms for the ported modules), with MSYS2 3.2.1-1 compatibility patches. Rust translations in ports/lx-jpeg retain attribution and upstream license files. The IJG-derived code is based in part on the work of the Independent JPEG Group.

- Exiv2 0.28.9 (GPL-2.0-or-later), from the unpatched MSYS2 UCRT64 source baseline. The Rust translations in `ports/lx-exiv2` retain the Exiv2 attribution and GPL terms. The shipped `libexiv2-28.dll` serves as the verification oracle for this port.
- The Exiv2 source distribution embeds the Adobe XMP Toolkit (`xmpsdk`, BSD-3-Clause). Its pinned parser and serializer define the XMP packet compatibility target. The native XMP translation is pending.

- P7-01 `lx-history` derives settings, ordering, XMP import and parameter migrations from darktable 5.6.2 (GPL-3.0-or-later). Its text data includes operation order tables from `common/iop_order.c`, settings ABI and presets captured from the shipped Windows build, Base Curve patterns from `iop/basecurve.c`, and fallback white balance values from `data/wb_presets.json`. Profiled denoise reuses the native port's pinned `noiseprofiles.json`. The isolated oracle executable and photo captures are local verification artifacts.
- **Made with Natural Earth.** The offline Map uses public-domain Natural Earth 1:110m, 1:50m and 1:10m land, coastlines, administrative boundaries and populated places. [Natural Earth](https://www.naturalearthdata.com/)

### Presence operator sources

The Rust crates `ports/lx-op-atrous` and `ports/lx-op-hazeremoval` translate
darktable 5.6.2's contrast equalizer and haze removal (GPL-3.0-or-later).
The corresponding WGSL in `luminexis/crates/lx-pipe/src/gpu` follows the
installed OpenCL modules. Source files and numerical differences between the
CPU and OpenCL algorithms are listed in [the Atrous dossier](ports/atrous.md)
and [the haze removal dossier](ports/hazeremoval.md).

## Research-only reference sources (P8-29)

RawTherapee 5.13 and ART 1.26.12 (both GPL-3.0-or-later) were read as specifications and run as oracles for the
vibrance/saturation comparison in [docs/design/overlap/vibrance-saturation.md](design/overlap/vibrance-saturation.md).
Neither is adopted, so **no code, data or asset from either is copied into LUMINEXIS**; the citations are file:line
references for a decision, not a port. Both source trees live in `spikes/` and are gitignored; the portable Windows
builds used as render oracles are not committed and are not shipped. Release URLs, versions and SHA-256 are recorded in
[SOURCING.md](SOURCING.md#read-only-reference-sources-fetched-for-research-not-shipped).

If either is ever adopted, the same rule as darktable applies: the source is the specification, the port is written
against it with attribution here, and the oracle is the shipped binary.

### Measured reference data (P8-30)

The third edition of [vibrance-saturation.md](design/overlap/vibrance-saturation.md) scores every candidate against a
model of Adobe Camera Raw 18.7's Vibrance and Saturation. The model's Vibrance half rests on a table of measurements
published by the MIT-licensed [rawmakase](https://github.com/pch/rawmakase) project: a 36 x 12 x 11 grid of linear
saturation and value factors on HSV of linear ProPhoto, taken from Camera Raw 18.7 renders of a synthetic DNG chart.

| Source | Licence | Note |
|---|---|---|
| rawmakase `raw_vibrance.bin` | MIT | Measurement data about a commercial product's output, not Adobe code, assets or profiles. Not shipped; fetched into `bench/work/p830/` (gitignored) and hash-checked by `bench/p830_fetch.py`. |
| rawmakase `docs/color-mixer.md` and PR #1329 | MIT | The published description of Camera Raw's stage order, the analytic Saturation formula and the table's axes. Read as documentation; no rawmakase code is copied. `bench/p830_lightroom.py` is a fresh implementation of the published formula. |
| BabelColor CC24 sRGB patch values | published reference data | A colour chart's own values, in `bench/p830_validate.py`, used to check the model against McNamee's 2023 ColorChecker measurement. Not Adobe data. |

Nothing here is adopted into the product. If the recommended Saturation operator is implemented, the simplest route is
the measured Camera Raw form already written down in `bench/p830_lightroom.py`, which carries no GPL obligation; if
ART's source is used instead, ART's GPL-3.0-or-later attribution applies under the rule above.

## Camera profile render curve

Only the six default render points are bundled. The negative exposure ramp is not used.

Adapted from GreyCard (Jess Olmstead, GPL-3), greycard-core/src/tone_curve.rs.
Natural cubic spline and ToneCurve::default_render points.
This product includes DNG technology under license by Adobe.

The spline is the natural cubic spline through the points: one cubic
between each pair, the whole twice continuously differentiable, its
second derivative zero at both ends. The curve's second derivatives
at the points come from the tridiagonal system that continuity
gives, solved by elimination down the diagonal and substitution back
up (the natural cubic spline as Burden and Faires, *Numerical
Analysis*, set it out). Before the first point and past the last the
curve holds the end point's value.

A file's own render with a negative `BaselineExposure` puts that
exposure in its curve rather than before it
([`ToneCurve::after_negative_exposure`]): a ramp that keeps white at
one, ported from rawler's `ToneCurve::negative_exposure`
(`dng/profile_render/tone_curve.rs` in dnglab's rawler, LGPL-2.1,
copyright 2026 Daniel Vogelbacher), which follows the DNG SDK's
exposure tone (Adobe).

A file's own render whose file carries no curve takes
[`ToneCurve::default_render`]: the points of rawler's
`DEFAULT_RENDER_POINTS` (the same file, LGPL-2.1, copyright 2026
Daniel Vogelbacher), the curve rawler's reference render takes in
the same place.



## RawTherapee lens profiles

The LCP reader and lens mapping adapt [RawTherapee 5.13 rtengine/lcp.cc](https://github.com/RawTherapee/RawTherapee/blob/5.13/rtengine/lcp.cc),
Copyright (c) 2012 Oliver Duis, GPL-3.0-or-later. No Adobe profiles are distributed.

## GreyCard tone curves

The parametric regions, split and point helpers, Fritsch-Carlson spline and
Oklab colour adjustments in `lx-grade/src/curve.rs` adapt GreyCard's
`greycard-edit/src/curve.rs` by the GreyCard contributors (GPL-3.0-or-later).
LUMINEXIS changes the channel order, encoding, table resolution and end
behaviour and adds colour handling, fixed-capacity anchors and GPU processing.

## Perspective correction

Darktable 5.6.2 ashift.c, inspired by Marcus Hebel's ShiftN.

  This file is part of darktable,
  Copyright (C) 2016-2026 darktable developers.

  darktable is free software: you can redistribute it and/or modify
  it under the terms of the GNU General Public License as published by
  the Free Software Foundation, either version 3 of the License, or
  (at your option) any later version.

  darktable is distributed in the hope that it will be useful,
  but WITHOUT ANY WARRANTY; without even the implied warranty of
  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
  GNU General Public License for more details.

  You should have received a copy of the GNU General Public License
  along with darktable.  If not, see <http://www.gnu.org/licenses/>.

### Line Segment Detector

  This file is part of darktable,
  Copyright (C) 2016-2025 darktable developers.

  darktable is free software: you can redistribute it and/or modify
  it under the terms of the GNU General Public License as published by
  the Free Software Foundation, either version 3 of the License, or
  (at your option) any later version.

  darktable is distributed in the hope that it will be useful,
  but WITHOUT ANY WARRANTY; without even the implied warranty of
  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
  GNU General Public License for more details.

  You should have received a copy of the GNU General Public License
  along with darktable.  If not, see <http://www.gnu.org/licenses/>.

  LSD - Line Segment Detector on digital images

  This code is part of the following publication and was subject
  to peer review:

    "LSD: a Line Segment Detector" by Rafael Grompone von Gioi,
    Jeremie Jakubowicz, Jean-Michel Morel, and Gregory Randall,
    Image Processing On Line, 2012. DOI:10.5201/ipol.2012.gjmr-lsd
    http://dx.doi.org/10.5201/ipol.2012.gjmr-lsd

  Copyright (c) 2007-2011 rafael grompone von gioi <grompone@gmail.com>

  This program is free software: you can redistribute it and/or modify
  it under the terms of the GNU Affero General Public License as
  published by the Free Software Foundation, either version 3 of the
  License, or (at your option) any later version.

  This program is distributed in the hope that it will be useful,
  but WITHOUT ANY WARRANTY; without even the implied warranty of
  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
  GNU Affero General Public License for more details.

  You should have received a copy of the GNU Affero General Public License
  along with this program. If not, see <http://www.gnu.org/licenses/>.

### Nelder-Mead

Nelder–Mead from darktable's ashift_nmsimplex.c.

Copyright (C) 2016–2020 darktable developers (GPL-3.0-or-later).

Original implementation copyright (c) 1997-2011 Michael F. Hutt.
Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NON-INFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS
BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN
ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.

- AMD win-libm (MIT), https://github.com/amd/win-libm, the published source of the Windows runtime's single-precision maths. `ports/lx-vmath` computes `pow`, `exp`, `atan2`, `sin` and `cos` on vectors with the same results, and its tables and series constants correspond to the runtime's. Notice:

MIT License

Copyright (c) 2002-2019 Advanced Micro Devices, Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this Software and associated documentaon files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
