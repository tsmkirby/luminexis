# darktable feature survey: what LUMINEXIS should consider adding

**Source:** darktable 5.6.2 (the version LUMINEXIS ports), surveyed against LUMINEXIS `main` on 2026-12-20.

**Scope:** every processing module, and every workflow, interface and platform feature. Library features are covered
in [`LIBRARY-FEATURES.md`](LIBRARY-FEATURES.md), and the matching GreyCard survey, in the same format, is
[`GREYCARD-FEATURES.md`](GREYCARD-FEATURES.md).

**Method:** two independent read-only surveys, one on editing and processing and one on workflow and interface. Both
are reproduced in full below.

## Where darktable and GreyCard overlap

The rule: where both projects implement a feature, the quality and benefits of each are weighed before choosing.
Neither is the default.

**Decided:**

| Feature | Decision |
|---|---|
| Lens correction | darktable's module, on our full lensfun 0.3.4 port |
| Denoise | both: darktable's profiled denoise and AI denoise, as two options |
| Local contrast | darktable's, ported exactly; CPU and GPU already beat darktable's best |
| Soft proof and gamut warning | darktable's, ported exactly, with an interactive GPU preview |
| Masks and local adjustments | Local adjustment layers carrying **GreyCard's masks (including its AI masks) and darktable's drawn, parametric and AI segmentation masks** (darktable's ported exactly, behind an interface redesigned for LUMINEXIS). See `MASKS.md`. |

In the Develop Detail panel, expose **Profiled denoise** and **AI denoise (GreyCard)** as separate choices. Profiled denoise uses the camera and effective ISO to select a noise profile. Y0U0V0 wavelets provide independent luma and chroma controls. Save the chosen method and its settings with the edit history. Place profiled denoise after demosaic and before lens correction and input color conversion. The GreyCard option owns its model lifecycle.

**To weigh:** both projects implement these, and each needs a side-by-side comparison.

| Feature | darktable | GreyCard | Notes for the comparison |
|---|---|---|---|
| Dehaze | `hazeremoval.c` | own dehaze, with a GPU version | quality on the corpus landscapes; halo behaviour |
| Defringe | `defringe.c` | own defringe, reportedly stronger | purple and green fringe tests; damage to real edges |
| Chromatic aberration | `cacorrect.c` (Bayer), `cacorrectrgb.c` | RawTherapee-derived CA correction | raw-stage versus RGB-stage, and X-Trans support |
| Crop, straighten and perspective | `crop.c`, `ashift.c` (rotate and perspective) | own crop and perspective | auto-straighten quality; the touch-driven interface |
| Heal and clone | `retouch.c` (wavelet levels) | own heal and clone, plus AI remove | quality on dust and blemishes; reversibility |
| Colour mixer | `colorequal.c` (ported exactly) | eight-band mixer | interface surface only; the processing is decided |
| Output sharpening and resize | `sharpen.c`, `finalscale.c` (ported exactly) | output sharpening tied to delivery size | interface surface only |
| Styles, Looks and presets | styles | presets and Looks | interface model, since both are data |
| Export | formats, profiles and metadata options | export presets and queue | format coverage versus workflow |

Workflow items that both lists rank highly (copy and paste of settings, virtual copies, snapshots, compare views,
accessibility, translation, background-job visibility) are interface design rather than competing implementations. They
are designed once, for LUMINEXIS.

---

# Part A: editing and processing


**Scope and method.** Read-only survey of darktable 5.6.2 source at `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src` and current LUMINEXIS source/docs at `C:\Dev\LUMINEXIS`. Source paths below are relative to darktable’s `src/` unless prefixed `data/`, `doc/` or `RELEASE_NOTES.md`. LUMINEXIS statuses distinguish pixel-engine ports from product workflows: exact operators do not imply finished UI, masks, batch editing or export. “Missing” means no implementation evidenced in the requested docs/code, not proof that no experimental code exists. Estimates are integration effort (S <1 week; M 1–3; L 4–8; XL >8).

**Status key:** **Have** = implemented product feature; **Ported-exact** = exact darktable operator present, product surface may be incomplete; **Partial** = useful foundation or incomplete parity/workflow; **Planned** = explicitly in project direction; **Missing** = not evidenced.

## 1. Global tone, exposure and rendering

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Exposure and deflicker | Sets scene brightness in EV; optional deflicker evens exposure across a sequence. | `iop/exposure.c` | **Ported-exact** exposure; semantic control and Live editing in `docs/STATUS.md`, `docs/ui/V2-DESIGN.md`; deflicker not ported (`crates/lx-pipe/src/lib.rs`). | High | S–M | **Adapt** — exposure is a tone ribbon zone and direct photo gesture; put sequence deflicker in batch tools. |
| Tone equalizer / zone work | Lifts or darkens scene-linear tonal bands while limiting halos. | `iop/toneequal.c` | **Ported-exact** (native Rust + GPU in `docs/STATUS.md`); local application workflow is not yet present. | High | M | **Adapt** — five broad tone ribbon regions for common edits; keep all bands and guided/EIGF details under Detail/advanced. |
| Highlights recovery | Reconstructs clipped raw colour/detail with selectable reconstruction algorithms. | `iop/highlights.c` | **Partial** — source lists seven exact modes, but remaining modes/GPU cases are open in `docs/PORT-FOCUS.md`; `docs/STATUS.md` says all seven exact, so parity evidence is inconsistent across docs. | High | M | **Port as is** — finish mode and GPU gates first; surface “recover clipped highlights” plus expert method chooser. |
| Shadows and highlights | Separately compresses/lifts shadow and highlight ranges. | `iop/shadhi.c` | **Planned** in `docs/PORT-FOCUS.md`; related toneequal already exact. | Med | M | **Port as is** for edit compatibility; present behind advanced tone controls to avoid duplicate beginner sliders. |
| Sigmoid, AgX, Filmic RGB, Base curve | Maps scene-referred values to display contrast and highlight roll-off using four distinct rendering characters. | `iop/sigmoid.c`, `agx.c`, `filmicrgb.c`, `basecurve.c` | **Ported-exact** according to `docs/STATUS.md` and `docs/SOURCING.md`; Rendering UI is accepted design in `docs/ui/DEVELOP-UI.md`. | High | S (surface) | **Adapt** — four real full-fit comparisons in the Rendering character chooser; advanced parameters remain named/searchable. |
| Deprecated filmic / global tone map / generic tone map | Reads old edit histories while newer mappers are used for new work. | `iop/filmic.c`, `globaltonemap.c`, `tonemap.cc` | **Missing** as ports; explicitly excluded in `docs/SOURCING.md`. | Low | L | **Skip** new UI; support only if old edit/XMP compatibility requires it. Preserve the deprecated label and migration mapping. |
| Levels, RGB levels, RGB curve, tone curve | Adjusts black/white points, channel balance, contrast curve and per-channel tone. | `iop/levels.c`, `rgblevels.c`, `rgbcurve.c`, `tonecurve.c` | **Ported-exact** RGB curve per latest `docs/STATUS.md`; `rgbcurve` closure had earlier residuals in `docs/PORT-FOCUS.md` (document status needs reconciliation). Other operators **Missing**. | High | M–L | **Adapt** — curve editor with photo sampling in Rendering; expose levels as precise endpoints and retain legacy modules for compatibility. |
| Local contrast, bilateral contrast, CLAHE | Increases local separation/detail at different scales. | `iop/bilat.c`, `clahe.c` | **Partial** — local contrast and bilateral CPU exact in `docs/STATUS.md`; GPU twins pending. `clahe.c` is explicitly deprecated in favour of local contrast. | High | M | **Adapt** — a single “Presence” group with restrained presets/preview; keep radius/scale advanced. Skip new CLAHE UI. |
| Relight, zonesystem | Adjusts shadows/midtones using older relighting or zone-system workflows. | `iop/relight.c`, `zonesystem.c` | **Missing**; both source modules identify themselves as deprecated in favour of toneequal. | Low | M | **Skip** standalone controls; preserve legacy interpretation only if edit import requires it. |
| Invert, negative conversion, low light | Inverts scans, profiles film negatives, or lifts very dark scenes. | `iop/invert.c`, `negadoctor.c`, `lowlight.c` | **Missing**. `invert` is deprecated in favour of `negadoctor`; negative conversion is a real distinct use case. | Med | M–L | **Adapt** — negative-scanning workflow with film base picker and preview; do not expose generic inversion as a primary control. |
| Basic adjustments, contrast/lightness, vibrance | Bundles quick legacy tone/colour controls and vividness adjustment. | `iop/basicadj.c`, `colisa.c`, `vibrance.c` | **Partial** semantic tone/colour controls exist (`docs/ui/CONTROLS.md`); legacy operators are not ports. These three source files are deprecated in favour of quick access, colorbalancergb. | High | S | **Adapt** — current named Basic controls already do this better; no duplicate legacy modules. |

## 2. Colour, calibration and looks

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Input and output colour profiles | Converts camera data to working space and encodes export/display output correctly. | `iop/colorin.c`, `iop/colorout.c`, `common/colorspaces.c` | **Ported-exact** matrix/ICC paths, soft proof and gamut check in `docs/STATUS.md`; CPU soft proof is slow and interactive GPU is open. | High | M | **Adapt** — automatic defaults, explain profile choice in Calibration; never put routine profile plumbing on the tone ribbon. |
| White balance / camera calibration | Sets neutral temperature/tint, illuminant and camera colour adaptation. | `iop/temperature.c`, `channelmixerrgb.c` | **Ported-exact** temperature and channelmixerrgb per `docs/STATUS.md`; presets/semantic WB in `crates/lx-semantic/src/wb.rs`. Picker workflow not evidenced. | High | S–M | **Adapt** — tap a neutral on-photo, retain Kelvin/tint entry and camera/as-shot presets. |
| Colour balance RGB | Changes global or tonal hue, chroma, saturation, vibrance and grading. | `iop/colorbalancergb.c` | **Ported-exact** in latest `docs/STATUS.md`; Live wheel uses a separate native OKLab grading operator per `docs/ui/V2-DESIGN.md`. | High | S | **Adapt** — Live wheel and ChromaScope advice for new grading; retain exact module for imported/native darktable edits. |
| Colour equalizer / zones | Moves hue, saturation or brightness by hue band. | `iop/colorequal.c`, `colorzones.c` | `colorequal` **Partial**: status says exact but PORT-FOCUS reports open residual; `colorzones` **Missing**. | High | M | **Adapt** — photo-derived eight-band colour strip is primary; keep full native equalizer settings in precise values. |
| Channel mixer and colour calibration | Mixes channel contributions for calibration, creative colour and monochrome. | `iop/channelmixer.c`, `channelmixerrgb.c` | `channelmixerrgb` **Ported-exact** (`docs/STATUS.md`); old `channelmixer` deprecated in source in favour of colour calibration. | High | M | **Adapt** — calibration values in advanced; use sampled colour strip for monochrome channel weighting. |
| Colour correction, contrast, harmonizer, primaries | Performs legacy colour correction, perceptual contrast, harmony, or primary-based adjustments. | `iop/colorcorrection.c`, `colorcontrast.c`, `colorharmonizer.c`, `primaries.c` | **Missing** as darktable operators; LUMINEXIS has ChromaScope and its own Live wheel (`docs/ui/V2-DESIGN.md`). | Med | L | **Adapt** selectively — colour harmony is already better aligned with ChromaScope; port operators only for edit compatibility or demonstrated unique control. |
| Colour mapping, transfer and reconstruction | Transfers a look from reference colours or reconstructs missing colour information. | `iop/colormapping.c`, `colortransfer.c`, `colorreconstruction.c` | **Missing**. `colortransfer` marked deprecated in source in favour of `colormapping`. | Med | L | **Adapt** colour transfer only as a named, previewable look workflow; skip deprecated transfer module UI. |
| 3D LUT, colourize, split toning, monochrome, velvia | Applies LUT looks, tints, split toning, black-and-white mixing or vividness. | `iop/lut3d.c`, `colorize.c`, `splittoning.c`, `monochrome.c`, `velvia.c` | **Missing** as ports; `docs/SOURCING.md` lists a user LUT loader as a later borrow candidate, subject to licence. | Med–High | M–L | **Adapt** — Looks import with strength, preview, named values and provenance; monochrome via sampled mixer. Do not ship uncleared LUT packs. |
| Color checker / camera matching | Uses chart measurements to calibrate colour or match a camera response. | `iop/colorchecker.c`; calibration data in `data/colorchecker/` | **Missing**. User-supplied DCP/camera match are later options in `docs/SOURCING.md`. | Med | L | **Adapt** — guided chart capture and ChromaScope verification, only after profile provenance is clear. |
| Film emulation | Recreates a film stock response or film-like colour treatment. | No single dedicated module; assembled from `iop/filmicrgb.c`, `colorbalancergb.c`, `grain.c`, LUTs/styles in `data/styles/` | **Planned/partial** — rendering mapper exists; no film stock library or LUT loader evidenced. `docs/ui/DEVELOP-UI.md` proposes Looks. | High | L | **Adapt** — curated, provenance-cleared looks that write editable native values; preview on the actual photo and expose strength. |
| Dither and gamut handling | Reduces banding and handles colours outside output gamut. | `iop/dither.c`; `iop/colorout.c` | **Partial** — colorout gamut check present; no dither port identified in `docs/STATUS.md`. | Med | M | **Port as is** for output pipeline, with visible gamut proof and automatic export dithering where appropriate. |

## 3. Detail, noise, optics and effects

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Capture sharpening | Restores crispness lost in capture/demosaicing. | `iop/sharpen.c` | **Ported-exact** CPU/GPU per `docs/STATUS.md`. | High | S | **Adapt** — place in Detail with a 1:1 photo check and simple strength; preserve exact advanced values. |
| Profiled raw denoise | Reduces sensor noise using camera/ISO calibration. | `iop/denoiseprofile.c` | **Partial** native CPU implementation and WGSL wavelet band kernels. Parity and integration pending. | High | L | **Port as is** — high-ISO everyday value; finish exact module and make ISO-aware preview easy. |
| Raw denoise / NLM / diffuse | Denoises raw data or image detail through spatial/diffusion methods. | `iop/rawdenoise.c`, `nlmeans.c`, `diffuse.c` | **Missing** except roadmap notes for learned denoise; darktable AI path requires `USE_AI` oracle/model setup (`docs/PORT-FOCUS.md`). | High | L–XL | **Port as is** darktable modes; provide explicit quality tiers and local model/licence disclosure for AI. |
| Hot pixels, raw overexposure and overexposure diagnostic | Removes sensor hot pixels, handles raw clipping, or shows clipped output. | `iop/hotpixels.c`, `rawoverexposed.c`, `overexposed.c` | **Missing**; clipping diagnostics are part of accepted UI concept (`docs/ui/V2-DESIGN.md`). | Med | M | **Adapt** — diagnostics as photo overlays; automatic hot-pixel repair with an expert toggle. |
| Lens correction and vignetting | Corrects distortion, shading, TCA and lens-specific geometry. | `iop/lens.cc`; lensfun integration | **Partial/planned** — lensfun 0.3.4 library exact as foundation; darktable lens logic/manual corrections planned (`docs/STATUS.md`, `docs/PORT-FOCUS.md`). | High | L | **Adapt** — detect camera/lens, show source, separate distortion/shading/CA controls, provide manual override. |
| Chromatic aberration and defringe | Removes colour fringes along edges, including purple/green fringing. | `iop/cacorrect.c`, `cacorrectrgb.c`, `defringe.c` | **Missing/planned** CA is in port focus; defringe later option in `docs/SOURCING.md`; source marks `defringe.c` deprecated in favour of chromatic aberration. | Med | M | **Port as is** CA; adapt fringe sampling on-photo if distinct defringe remains useful. |
| Local contrast, haze removal, high/low pass | Enhances local detail, removes atmospheric haze, or applies frequency separation. | `iop/bilat.c`, `hazeremoval.c`, `highpass.c`, `lowpass.c` | Bilateral/local contrast **Partial** (CPU exact, GPU open); haze **Planned**; high/low pass **Missing** (`docs/STATUS.md`, `docs/PORT-FOCUS.md`). | High | M–L | **Adapt** — one clear Presence card, compare at 1:1; keep specialist frequency tools advanced. |
| Grain and bloom / soften / blur | Adds film grain or creates glow, blur and soft-focus effects. | `iop/grain.c`, `bloom.c`, `soften.c`, `blurs.c` | **Missing**. | Med | M–L | **Adapt** grain as a Looks/finishing control with output-size preview; effects remain optional and named. |
| Raw preparation and demosaic | Applies raw crop/black level/white balance preparation and reconstructs sensor colour detail. | `iop/rawprepare.c`, `demosaic.c`; `common/rawprepare.c` | **Partial** — rawprepare exact; RCD and X-Trans modes documented, but `PORT-FOCUS.md` calls X-Trans Markesteijn still unported while `STATUS.md` reports X-Trans exact. Demosaic modes remain a large parity surface. | High | L–XL | **Port as is** — preserve camera-native defaults and expose demosaic quality choice only when photographer needs it. |
| Geometry, crop, rotate, flip, scale | Crops, rotates, mirrors, corrects perspective and resamples image. | `iop/crop.c`, `flip.c`, `rotatepixels.c`, `ashift*.c`, `scalepixels.c`, `finalscale.c`, `enlargecanvas.c`, `clipping.c` | **Partial** — crop/flip/finalscale exact operators; full crop/straighten/perspective UI not evidenced (`docs/STATUS.md`). `clipping.c` deprecated; source directs to crop/orientation/rotate-perspective. | High | M–L | **Adapt** — handles directly on photo, aspect guides and horizon line; two/four-line perspective guides in an inspector. |
| Liquify, retouch, spots, borders, overlays, watermark, censorize | Warps pixels, removes blemishes, adds frames/text/watermarks, or obscures content. | `iop/liquify.c`, `retouch.c`, `spots.c`, `borders.c`, `watermark.c`, `overlay.c`, `censorize.c` | **Missing**. `spots.c` is deprecated in favour of retouch. | Med | L–XL | **Adapt** retouch as reversible local repair layers; treat watermark/export branding separately; skip censorize and deprecated spots UI. |
| Other raw / technical transforms | Handles profile gamma, inversion, gamma, scaling, channel primaries and related pipeline corrections. | `iop/profile_gamma.c`, `gamma.c`, `invert.c`, `primaries.c`, `scalepixels.c` | **Partial** gamma exact (`docs/STATUS.md`); others **Missing**. `invert.c` deprecated in favour of negadoctor. | Low–Med | M | **Port as is** for compatibility/technical pipeline; hide from routine touch-first controls. |
| Atrous wavelets / equalizer | Adjusts contrast, saturation or detail at selected spatial frequencies. | `iop/atrous.c`, `iop/equalizer.c` | **Missing** as a port; `equalizer.c` is explicitly deprecated in favour of contrast equalizer (`toneequal`/local contrast). | Med | L | **Port as is** for native edit compatibility; surface as advanced multi-scale detail only if photographers need a separate control from presence. |
| Graduated ND and tilt/shift geometry | Darkens a region with a graduated transition or corrects perspective/optical geometry. | `iop/graduatednd.c`, `iop/ashift.c`, `ashift_lsd.c`, `ashift_nmsimplex.c` | **Missing**; crop/flip foundation exists but these modules are not in the exact-port inventory (`docs/STATUS.md`). | Med | L | **Adapt** — on-photo gradient handles for ND; guided perspective lines for ashift, with numeric refinement. |
| Canvas expansion and texture overlays | Extends canvas, adds a texture/border or overlays another image. | `iop/enlargecanvas.c`, `iop/borders.c`, `iop/overlay.c` | **Missing**. | Low–Med | M | **Adapt** canvas/border to optional finishing/export tools; skip overlay composition unless multi-image compositing becomes a product goal. |
| Utility/diagnostic modules | Provides technical or test-only processing with no normal photographic intent. | `iop/useless.c`, `iop/overexposed.c`, `iop/rawoverexposed.c` | **Missing** port evidence; overexposure diagnostics are addressed separately above. | Low | S | **Skip** useless/test module; keep clipping diagnostics as an overlay rather than a routine processing control. |

## 4. Masks, blending and local editing

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Drawn masks: brush, path, circle, ellipse, gradient | Limits a module to a hand-drawn or geometric region with feathering. | `develop/masks/`; `develop/mask.c`; `iop/mask_manager.c` | **Planned** — `crates/lx-mask` is a schema foundation; mask steps paused until port closure (`docs/PORT-FOCUS.md`). | High | L | **Adapt** — paint and manipulate handles directly on photo; named mask scope stays visible in inspector. |
| Parametric masks | Selects pixels by luminance, hue, chroma or channel ranges, with feathered thresholds. | `develop/blend.c`, `develop/blend.h` | **Planned/paused** (`docs/PORT-FOCUS.md`); no finished workflow evidenced. | High | L | **Adapt** — offer “make a mask from this colour/tone” from photo sampling; show the selection only on request. |
| Raster masks and mask reuse | Reuses a rasterized mask produced by another module in the pixelpipe. | `develop/blend.c`, `develop/masks/` | **Planned/paused**; no full local-layer workflow evidenced. | Med | L | **Adapt** — masks become shared objects, reusable across local adjustment layers. |
| Details mask / edge-aware selection | Refines mask boundaries to keep fine detail and avoid halos. | `develop/masks/` and blending controls in `develop/blend.c` | **Missing** as product feature; mask engine roadmap is incomplete. | Med | L | **Adapt** — refine brush/AI edges with feather, edge and opacity controls; preview on-photo. |
| AI semantic segmentation | Selects subjects/sky/person/object using a model. | `common/ai/segmentation.c`; `common/ai/` | **Planned but explicitly not porting darktable segmentation**; LUMINEXIS plans local models from GreyCard in `docs/PORT-FOCUS.md`. | High | XL | **Adapt** — local-only, explicit generation, editable/refinable mask, clear model version/licence. |
| Blending modes and opacity | Combines module output with prior image using normal, arithmetic and perceptual blend modes. | `develop/blend.c`, `develop/blend.h` | **Missing** as a user workflow; local adjustment layers selected in `docs/PORT-FOCUS.md`. | High | XL | **Adapt** — lead with local layer opacity and a few photographer terms; put full native blend-mode parity in advanced/import path. |
| Masked local module instances | Applies tone, colour, detail or optics only within mask. | Any blend-capable `iop/*.c`; `develop/blend.c` | **Planned/paused**; semantic controls mark local scope as future in `docs/ui/CONTROLS.md`. | High | XL | **Adapt** — one scoped adjustment layer owns multiple controls instead of duplicating every module panel. |

## 5. Styles, presets and edit reuse

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Module presets | Saves and reapplies a module’s named parameter set. | `iop/*` preset definitions; `common/presets.c`; `data/darktableconfig.xml.in` | **Partial** — WB presets and semantic state exist (`crates/lx-semantic/src/wb.rs`); general preset browser not evidenced. | Med | M | **Adapt** — presets write named values, preview before apply, include module/version/source. |
| Styles | Applies a sequence of module settings as a reusable look. | `libs/styles.c`; `data/styles/*.dtstyle` | **Missing**. | High | M–L | **Adapt** — Looks are transparent edit recipes with strength/preview and per-control disclosure; never silently replace unrelated values. |
| Auto-applied presets | Automatically selects module presets based on camera, lens, ISO or metadata. | `common/presets.c`, `data/darktableconfig.xml.in`, camera preset data | **Partial** — raw/camera defaults are part of pipeline; no configurable auto-preset manager evidenced. | Med | M | **Adapt** — deterministic rules with visible “why this was applied”, per-rule opt-out and no hidden look changes. |
| Edit history, snapshots and versions | Reopens past edits or explores alternate grades without duplicating the RAW. | `develop/`; history stack tables in `common/database.c`; snapshots in darkroom | **Partial/Have** — edit storage and history implemented in `lx-app` (`crates/lx-app/src/edit_storage.rs`, `docs/STATUS.md`); V2 river/branch/snapshot interactions are accepted design, implementation may be incomplete. | High | M | **Adapt** — photo-first Edit River, snapshots as pins and branches retained as in `docs/ui/V2-DESIGN.md`. |
| Copy/paste, duplicate and batch apply | Reuses selected edit values across a set of images. | `libs/copy_history.c`, `libs/styles.c`, `control/jobs/` | **Missing** as complete workflow. | High | M | **Adapt** — choose controls and scope, preview across selection, then apply as named values. |

## 6. Colour management, soft proof and gamut

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Input profile selection | Uses camera matrix/ICC or user profile for reliable source colour. | `iop/colorin.c`, `common/colorspaces.c` | **Ported-exact** matrix and ICC in `docs/STATUS.md`; product profile selection is a separate UI question. | High | M | **Adapt** — automatic camera profile with expert picker and profile provenance. |
| Working profile | Chooses internal RGB space and precision for processing. | `common/colorspaces.c`, `iop/colorin.c`, config in `data/darktableconfig.xml.in` | **Partial** — current linear Rec.2020 path cited in `docs/SOURCING.md`; not an established user selection workflow. | Med | L | **Adapt** — retain safe wide-gamut default; expose only for colour-managed expert workflows. |
| Display profile / monitor management | Shows colour accurately on the current monitor. | `libs/tools/colorpicker.c`, `common/colorspaces.c`, darkroom display profile settings | **Partial** engine path; finished monitor selection/UI not documented in `docs/STATUS.md`. | High | M | **Adapt** — automatic OS display profile, status indicator and diagnostics in stage bar. |
| Soft proof | Previews output on a chosen printer/paper profile. | `iop/colorout.c`, `libs/` colour management tools | **Ported-exact** CPU path; interactive GPU preview remains planned (`docs/STATUS.md`). | High | M | **Adapt** — toggle proof profile beside photo; keep proof warnings and intent controls close to export. |
| Gamut check | Marks colours outside the selected output gamut. | `iop/colorout.c`, `common/colorspaces.c` | **Ported-exact** (`docs/STATUS.md`); UI overlay accepted in `docs/ui/V2-DESIGN.md`. | High | S | **Adapt** — labelled/icon diagnostic toggle with direct sample-to-colour controls. |
| Rendering intent / black point compensation | Controls ICC conversion trade-offs for destination output. | `iop/colorout.c`, `common/colorspaces.c` | **Partial** within exact colourout engine; complete export UI not evidenced. | Med | M | **Port as is** in advanced export settings; explain choices in plain language. |

## 7. Export, print and finishing output

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Export destinations and queue | Writes finished images to folder/storage with reusable destinations and background jobs. | `libs/export.c`; `control/jobs/`; export UI in `views/darkroom.c` and lighttable | **Missing** as complete export product workflow; no export crate identified in requested `luminexis/crates`. | High | L | **Adapt** — a clear delivery panel with destination presets, queue, progress and retry. |
| File formats | Delivers common raster and high-dynamic-range outputs. | `common/imageio.*`; `libs/export.c`; format plug-ins under `imageio/` | **Missing** export writer evidence in requested app code. darktable supports format plugins (e.g. JPEG/PNG/TIFF and optional AVIF/EXR/JPEG XL/WebP depending on build; see `RELEASE_NOTES.md` and `doc/README.md`). | High | L–XL | **Adapt** — JPEG, TIFF and PNG first; add formats only with robust metadata/ICC and explicit bit-depth/alpha support. |
| Export size, quality, bit depth, compression, metadata | Controls dimensions/resampling, compression, colour profile, metadata and filename. | `libs/export.c`, `libs/export_metadata.c`, `iop/finalscale.c`, `doc/man/darktable-cli.pod` | **Partial** — finalscale port exists; no complete export UI/writer shown. | High | M–L | **Adapt** — presets such as web/print/archive, with exact pixel dimensions and metadata/privacy controls. |
| Output sharpening and resize | Resamples and sharpens for target medium/size. | `iop/finalscale.c`, `iop/sharpen.c`, `libs/export.c` | **Partial** — finalscale and sharpen operators exact; target-aware output-sharpen workflow missing. | High | M | **Adapt** — preview at target size; distinguish capture sharpening from delivery sharpening. |
| Watermark and output overlays | Adds a logo, text or border when exporting. | `iop/watermark.c`, `iop/overlay.c`, `iop/borders.c` | **Missing**. | Med | M | **Adapt** — optional export finishing recipe with preview and reusable user assets. |
| Print module | Lays out one/multiple images on paper, chooses printer/media profile, placement and margins. | `libs/print_settings.c`; print view under `views/`; `common/` colour management | **Missing** print workflow in requested app code/docs. | Med | L–XL | **Adapt** only after export/proofing — paper-size layouts and soft proof; keep it a distinct workspace. |
| Export metadata policy | Keeps/removes selected metadata and GPS from deliverables. | `libs/export_metadata.c`, `common/metadata.c` | **Missing** export workflow. | High | M | **Adapt** — visible privacy controls and per-destination defaults. |

## 8. UI and diagnostic features attached to editing

| Feature | Photographer benefit | darktable location | LUMINEXIS status (evidence) | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Photo sampling / colour picker | Reads pixel values and can set WB or inspect colour. | `libs/colorpicker.c`, `libs/colorpicker.h` | **Partial** — photo pointer/touch and ChromaScope surfaces are designed; neutral picker not evidenced as finished. | High | S | **Adapt** — click/drag sample as the direct control entry point; show tone, hue, gamut and mask membership. |
| Clipping and gamut overlays | Finds clipped highlights/shadows or out-of-gamut colour while editing. | `iop/overexposed.c`, `iop/rawoverexposed.c`, `iop/colorout.c`, darkroom controls | **Partial** — clip/gamut indicators accepted in `docs/ui/V2-DESIGN.md`; clipping engines/diagnostic stages differ. | High | S–M | **Adapt** — labelled overlays, icon plus colour, toggled in photo stage bar. |
| Module enable/order and history compatibility | Controls whether operators run and supports existing darktable edit order. | `develop/`, `common/iop_order.c`, `iop/iop_api.h` | **Partial** — LUMINEXIS semantic mapping has fixed pipeline ownership (`docs/ui/CONTROLS.md`); complete arbitrary module stack/history compatibility not evidenced. | Med | XL | **Adapt** — named semantic UI for normal work, full native stack only in compatibility/advanced view. |

## Deprecated module notes

Darktable source explicitly marks these as deprecated: `basicadj` (quick access), `channelmixer` (colour calibration), `clahe` (local contrast), `clipping` (crop/orientation/rotate-perspective), `colisa` (colorbalancergb), `colortransfer` (colormapping), `defringe` (chromatic aberration), `equalizer` (contrast equalizer), `filmic` (filmic rgb), `globaltonemap` (filmic rgb), `invert` (negadoctor), `levels` (RGB levels), `relight` and `zonesystem` (tone equalizer), `spots` (retouch), `tonemap` (local contrast or tone equalizer), and `vibrance` (colorbalancergb). Verify the source-specific deprecation message in each `src/iop/<name>.c`/`.cc`; carry legacy edit compatibility where practical, but do not invest in duplicate primary UI.

## Ranked top 15 “should think about adding”

This ranks photographer impact, parity and fit with LUMINEXIS’s touch-the-photo / Live wheel / ChromaScope design. Exact modules already present are ranked as *product surface or completion work*, not requests to re-port the same algorithm.

1. **Profiled raw denoise** — high-ISO everyday value; finish exact module and make ISO-aware preview easy (`denoiseprofile.c`; PORT-FOCUS).
2. **Crop and straighten** — frequent composition task; direct handles and on-photo horizon line.
3. **Lens correction** — automatic profile detection plus clear correction toggles; lensfun dependency is already evaluated.
4. **Local adjustment layers and shared masks** — unlock local tone, colour, detail, repair; owner-selected architecture is in PORT-FOCUS.
5. **Drawn brush/gradient/radial masks** — common selective edit; show named active scope and editable photo handles.
6. **Parametric tone/colour masks** — create a region from sampled hue or tone, then refine visibly.
7. **Highlights completion** — finish all documented recovery modes and reconcile STATUS/PORT-FOCUS parity claims.
8. **Export workflow and core formats** — JPEG/TIFF/PNG, profiles, sizes, quality, metadata privacy and queue.
9. **AI subject/sky/person/object masks** — useful if local, editable, versioned and provenance-cleared; project explicitly prefers GreyCard models over darktable AI segmentation.
10. **Styles/Looks with explicit strength and named-value disclosure** — reusable creative starting points without hidden state.
11. **Colour equalizer surface** — make exact `colorequal` available through the photo-derived eight-band mixer and precise fallback.
12. **Dehaze and defringe/CA** — useful outdoor/edge corrections; preserve distinctions between atmospheric haze and optical fringing.
13. **Soft proof GPU preview and display profile UI** — bring existing colour-management engine to responsive, understandable print preview.
14. **Retouch/heal/clone** — reversible local layers with source/target handles.
15. **Output sharpening and delivery resizing** — inspect final-size render and keep separate from capture sharpening.

## Darktable features that are weak or LUMINEXIS already does better

- **Many overlapping legacy controls** (basicadj, colisa, vibrance, filmic, globaltonemap, relight, zonesystem, CLAHE and similar) create duplicated routes. LUMINEXIS’s semantic controls and Rendering chooser consolidate common intent while retaining native parity underneath.
- **Module stack as the main interaction model** is precise but parameter-led. The V2 design makes tone and colour distribution visible on photo-derived ribbons and keeps native values in the inspector (`docs/ui/V2-DESIGN.md`).
- **Colour advice is not a core darktable editing surface.** LUMINEXIS pairs ChromaScope relationship fit/advice with the Live wheel; advice previews and only applies on an explicit action (`docs/ui/V2-DESIGN.md`).
- **darktable masks are powerful but module-centric.** LUMINEXIS’s planned shared, named local layers can make scope and ownership easier to follow; this remains planned, not shipped (`docs/PORT-FOCUS.md`).
- **darktable’s export breadth is substantial**, but a first LUMINEXIS workflow can be clearer with explicit web/print/archive recipes, target preview and metadata privacy. This is a product-design opportunity, not an assertion that darktable export is deficient.
- **Existing exact ports are often faster than darktable’s best path** according to `docs/STATUS.md`, but that is engineering evidence, not a reason to omit user-facing controls or compatibility.

## Licence and provenance cautions

- LUMINEXIS’s `docs/SOURCING.md` establishes darktable as the parity source through the display transform and GreyCard only as a separately versioned, attributed borrow where darktable lacks a feature or is weaker. Keep source notices and third-party records in `docs/THIRD_PARTY.md`.
- Before copying darktable implementation code, confirm darktable’s applicable GPL terms, preserve copyright notices and assess whether linking/embedding affects LUMINEXIS distribution. This inventory does not give a legal conclusion.
- ICC profiles, camera profiles, lensfun library **and database**, styles, LUTs, film looks, fonts, AI weights and training data each have their own rights. `docs/PORT-FOCUS.md` specifically calls for lensfun database provenance and model licence review; `docs/SOURCING.md` excludes uncleared FiveK/Adobe data and limits LUT borrowing to cleared CC BY-SA material.
- Do not assume that a profile or look is redistributable because darktable can load it. Prefer user-supplied assets or clearly licensed bundled assets, record origin/version/licence, and preserve attribution/notice obligations.
- Darktable module names and settings can be used as compatibility references; any code/data reuse, algorithm patent implications or model rights require separate review before distribution.

## Evidence index

Primary LUMINEXIS references: `docs/STATUS.md`, `docs/PORT-FOCUS.md`, `docs/SOURCING.md`, `docs/ui/V2-DESIGN.md`, `docs/ui/DEVELOP-UI.md`, `docs/ui/CONTROLS.md`, `luminexis/crates/lx-semantic/src/`, `luminexis/crates/lx-app/src/`, `luminexis/crates/lx-mask/`, `ports/`.
Darktable references: `src/iop/` (module names in tables), `src/develop/blend.c` / `blend.h`, `src/develop/masks/`, `src/common/ai/`, `src/libs/styles.c`, `src/libs/export.c`, `src/libs/export_metadata.c`, `src/libs/print_settings.c`, `src/libs/colorpicker.c`, `src/control/jobs/`, `src/common/colorspaces.c`, `data/styles/`, `data/darktableconfig.xml.in`, `doc/man/darktable-cli.pod`, `doc/README.md`, `RELEASE_NOTES.md`.

---

# Part B: workflow, interface and platform


**Scope:** darktable 5.6.2 workflow, interface and platform features that affect a photographer’s editing workflow. Import/ingest is limited to gaps not covered in `docs/design/LIBRARY-FEATURES.md`. This complements `docs/design/GREYCARD-FEATURES.md`; effort uses its scale: S <1 week; M 1–3 weeks; L 4–8 weeks; XL >8 weeks, as an integration estimate rather than a measured estimate.

**Sources and method:** read-only inspection of darktable `src/libs`, `src/views`, `src/common`, `src/control`, `src/lua`, `data`, `doc`, `dev-doc` and `RELEASE_NOTES.md`, plus LUMINEXIS `README.md`, `docs/STATUS.md`, `docs/ui/V2-DESIGN.md`, `docs/ui/DEVELOP-UI.md`, `docs/ui/CONTROLS.md`, `docs/design/LIBRARY-FEATURES.md`, `docs/SOURCING.md`, `docs/PORT-FOCUS.md` and relevant crate files. Darktable source paths are relative to `spikes/s4_dt_build/src/src/` unless prefixed `data/`, `doc/` or `dev-doc/`. LUMINEXIS paths are relative to `C:\Dev\LUMINEXIS\`.

**Status key:** Have = evidenced in working LUMINEXIS code or README as working today; Ported-exact = darktable processing module port, not a product workflow feature; Partial = only a subset or engine foundation exists; Planned = accepted/design-documented or in project plan; Missing = no implementation or accepted plan found in requested evidence. Design documentation is not treated as implementation evidence. Recommendations consider LUMINEXIS’s app-owned edit store and immutable originals.

## 1. Edit history, snapshots and versions

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Persistent edit history and undo/redo | Revisit earlier edits and recover a grade after restart. | `libs/history.c`, `common/history.c`, `common/database.c` | **Have** — app catalogue history, undo/redo and branches reported working (`README.md` Project status); implementation `lx-library/src/edit_history.rs`, `edit_history.sql`. | High | M | **Adapt** — keep semantic Edit River and catalogue storage. `STATUS.md` notes queued history writes can be lost if the app is killed before flush. |
| History compression / coalescing | Avoid dozens of near-identical slider updates while keeping useful undo points. | `libs/history.c`, `common/history.c` | **Partial** — history works, but compression/coalescing policy is not established (`DEVELOP-UI.md` slice 5; `lx-library/src/edit_history.rs`). | Med | M | **Adapt** — merge continuous pointer motion into one semantic action, preserve explicit commits and branches. |
| Snapshots | Pin and compare a named rendering state. | `libs/snapshots.c`, `views/darkroom.c` | **Planned** — named in `V2-DESIGN.md` and `DEVELOP-UI.md` slice 5; no implementation evidence. | High | M | **Adapt** — pins in the Edit River, app-owned and previewed at full fit resolution. |
| Virtual copies / versions | Keep alternate grades of one original without duplicating its RAW. | `libs/duplicate.c`, `common/image.c`, `common/grouping.c` | **Partial** — edit/history schema exists, but no versions UI; `LIBRARY-FEATURES.md` §1e says versions are not exposed. | High | L | **Adapt** — named branches per immutable original, visible as versions in its deck. |
| Duplicate virgin / reset-to-original version | Start another grade from the untouched source state. | `libs/duplicate.c` (“duplicate virgin”) | **Missing** — no current version action cited. | Med | S–M | **Adapt** — “New version from original” in the version menu, explicitly labelled. |
| History copy and selective paste | Reuse edits on another photo while excluding unsuitable settings. | `libs/copy_history.c` | **Missing** — Library survey identifies copy/paste actions as absent. | High | M | **Adapt** — copy semantic categories (tone, WB, colour, rendering); review before apply. |
| Before/after comparison | Judge whether an edit improved an image. | `views/darkroom.c`, `libs/tools/view_toolbox.c` | **Have** — already-built in `GREYCARD-FEATURES.md`; `V2-DESIGN.md` defines hold-before and split/side-by-side/off. | High | S | **Adapt** — retain split and side-by-side, synchronized zoom, clear before state. |
| Change map / affected area | See where an edit changed pixels and by how much. | `libs/masks.c` overlays; no general ΔE map equivalent | **Planned** — ΔE OKLab overlay described in `V2-DESIGN.md`, key M. | Med | M–L | **Adapt** — diagnostic overlay against original, separate from colour advice. |

## 2. Batch, styles and repeatable edits

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Batch apply / apply history to selection | Apply a grade to multiple photos. | `libs/copy_history.c`, `libs/select.c`, `libs/image.c` | **Missing** — absent from Library actions (`LIBRARY-FEATURES.md` §1f). | High | L | **Adapt** — multi-select and apply semantic edits with progress, cancellation and undo. |
| Selective batch application | Apply only chosen edit families across a shoot. | `libs/copy_history.c` | **Missing** — same Library evidence; no LUMINEXIS implementation cited. | High | M | **Adapt** — category checklist; flag camera-specific mismatches before commit. |
| Styles / saved edit recipes | Save and reuse combinations of processing settings. | `libs/styles.c`, `data/styles/` | **Missing** — no LUMINEXIS recipe store cited; `SOURCING.md` treats Looks as build work. | High | L | **Adapt** — named, inspectable recipes with real-render previews and editable values; ChromaScope advice optional. |
| Auto-apply on import | Apply a chosen starting recipe as photos enter the catalogue. | `libs/import.c`, `libs/styles.c` | **Missing** — import presets/metadata application absent (`LIBRARY-FEATURES.md` §1f). | Med | M | **Adapt** — optional, disabled by default, previewable rule recorded in history; never auto-apply advice. |
| Camera/metadata auto-apply | Choose defaults based on camera, lens or file type. | `libs/import.c`, `libs/styles.c`, `common/image.c` | **Missing** — no rule engine cited. | Med | L | **Adapt** — deterministic user rules, show the matched rule and make result reversible. |
| Rendered recipe preview | Compare a recipe before committing it. | `libs/styles.c`, darkroom preview path | **Planned** — Looks A/B and compare characters specified in `V2-DESIGN.md`; styles not evidenced. | High | M | **Adapt** — full-fit real render; explicit apply writes named, editable values. |

## 3. Compare, culling and review

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Fixed-N culling view | Compare a chosen number of frames simultaneously. | `dtgtk/culling.c`, `views/lighttable.c` | **Partial** — expanded deck shows up to eight adjacent frames; no synchronized fixed 2/4-up (`LIBRARY-FEATURES.md` §1f). | High | M | **Adapt** — 2/4-up synced zoom and pan, full-resolution. |
| Dynamic culling view | Compare a changing set as selection moves. | `dtgtk/culling.c`, `views/lighttable.c` | **Partial** — adjacent-frame deck is a foundation; dynamic mode not established. | Med | M | **Adapt** — selection-driven compare with clear active frame and pin/unpin. |
| Survey / full preview | Inspect one frame large while keeping alternatives nearby. | `dtgtk/culling.c`, `views/lighttable.c` | **Partial** — deck exists; survey layout not cited. | Med | M | **Adapt** — photo primary with compact filmstrip/deck below. |
| Synchronized 1:1 zoom and pan | Check focus or expression across frames at the same location. | `dtgtk/culling.c`, `views/lighttable.c` | **Partial** — real full-resolution zoom/pan and Navigator exist; sync across images is not evidenced (`README.md`, Library survey). | High | M | **Adapt** — sync by default, with linked-state toggle. |
| Focus peaking | Highlight in-focus edges for manual focus and burst review. | `views/darkroom.c`, `libs/tools/view_toolbox.c` | **Missing** — no LUMINEXIS renderer/UI cited. | Med | M | **Adapt** — adjustable diagnostic edge overlay, not colour-only. |
| Focus score / sharpest candidate | Surface likely sharpest burst frame. | No equivalent darktable score identified | **Missing** — Library survey says focus score absent in darktable and LUMINEXIS (`LIBRARY-FEATURES.md` §1a/§1c); not a darktable parity feature. | Med | L | **Adapt** — optional confidence signal, separate from darktable parity and confirmable by photographer. |

## 4. Overlays, pickers and scopes

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Highlight/shadow clipping overlay | Find lost detail at tonal extremes. | `views/darkroom.c`, `libs/tools/view_toolbox.c` | **Have** — clipping overlay already built (`GREYCARD-FEATURES.md`); design footer includes clip toggle. | High | S | **Adapt** — separate labelled highlight/shadow modes with icon plus colour. |
| Gamut warning | Find colours outside selected output gamut. | `libs/tools/view_toolbox.c`, `libs/scopes.c`, `iop/colorout.c` | **Partial** — gamut check and soft-proof foundation in `lx-cms` (`STATUS.md`); interactive GPU proof is in progress (`README.md`); user-facing overlay is designed, not confirmed working. | High | M | **Adapt** — tie warning to output profile and include label/legend. |
| Composition guides / grid | Align horizons and composition while cropping. | `views/darkroom.c`, `libs/tools/view_toolbox.c`, `iop/clipping.c` | **Missing** — crop processing is ported but crop UI/guides not evidenced (`STATUS.md`, `PORT-FOCUS.md`). | Med | M | **Adapt** — on-photo crop handles and optional thirds/diagonal/center guides. |
| Raw overexposure / sensor clipping | Distinguish clipped sensor samples from display clipping. | `iop/highlights.c`, `views/darkroom.c`, `libs/tools/view_toolbox.c` | **Ported-exact** processing — highlight reconstruction modes are exact (`STATUS.md`); separate raw-sample overlay UI not evidenced. | High | M | **Adapt** — separate raw clipping diagnostic from rendered clipping. |
| Colour picker / spot sample | Sample a pixel’s colour for measurement or editing. | `libs/colorpicker.c`, `views/darkroom.c` | **Planned** — pixel inspector specified in `V2-DESIGN.md` / `DEVELOP-UI.md`; shortlist in `GREYCARD-FEATURES.md` marks it future. | High | M | **Adapt** — point on photo to show RGB/OKLab, tone, hue band, gamut/clip and relevant controls. |
| Global/persistent colour sample | Keep a target available while editing. | `libs/colorpicker.c`, picker modes in `views/darkroom.c` | **Missing** — no pinned sample UI cited. | Med | M | **Adapt** — named pins on image with ChromaScope measures; compare neutral/skin points. |
| Histogram scope | Show distribution across tonal range. | `libs/scopes/histogram.c`, `libs/histogram.c` | **Partial** — tone strip/histogram is in README/design; dedicated scope panel not evidenced. | High | M | **Adapt** — compact strip plus optional expanded RGB/luma view. |
| Waveform scope | Show tone by horizontal image position. | `libs/scopes/waveform.c`, `libs/scopes.h` | **Missing** — no LUMINEXIS waveform cited. | Med | M–L | **Adapt** — optional diagnostic linked to photo and active mask. |
| Vectorscope | Show hue/chroma distribution and neutral balance. | `libs/scopes/vectorscope.c`, `.h` | **Partial** — ChromaScope/Live wheel show colour cloud and vectorscope logic; dedicated darktable-style display not evidenced (`lx-chroma/src/wheel.rs`). | High | M | **Adapt** — Live wheel remains primary; add technical scope with optional ChromaScope annotations. |
| Scope channel/scale/clipping controls | Choose luma/RGB view and scope scaling. | `libs/scopes/*.c`, `libs/scopes.h` | **Missing** — no dedicated scope controls cited. | Low–Med | M | **Adapt** — only alongside scopes; simple presets before technical controls. |

## 5. Shortcuts, quick access and workspace

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Keyboard shortcuts | Work quickly without leaving the photo. | `control/control.c`, `control/shortcuts.c`, `libs/tools/`, `views/` | **Partial** — many keys designed, but full coverage/map not evidenced (`V2-DESIGN.md`, `CONTROLS.md`, Library survey). | High | M | **Adapt** — keyboard path for every control, consistent with `DEVELOP-UI.md`. |
| Shortcut editor / remapping | Set keys to personal habits or devices. | `control/shortcuts.c`, shortcut UI | **Missing** — no mapping editor/store cited. | Med | L | **Adapt** — searchable actions, conflict resolution, reset defaults; retain command bar discovery. |
| Quick access panel | Keep frequently used controls in a compact panel. | `libs/modulegroups.c`, `libs/tools/module_toolbox.c` | **Missing** — no quick-access/pinned-control surface cited. | Med | M | **Adapt** — pin semantic controls, not low-level modules; keep scope visible. |
| Module groups / module visibility presets | Switch between processing module sets. | `libs/modulegroups.c`, `.h`, `libs/tools/module_toolbox.c` | **Planned** — intent panels and Advanced fields designed; module groups not implemented. | Low | M | **Skip as is** — use intent panels and searchable Advanced controls; photographers should not manage module inventories. |
| Favourite controls | Reach frequently used controls quickly. | `libs/modulegroups.c`, `libs/tools/module_toolbox.c` | **Partial** — reorderable, remembered panels (`README.md`); per-control favourites not evidenced. | Med | S–M | **Adapt** — pin semantic controls into Quick Access while retaining their home panel. |
| Workspace / panel customisation | Arrange interface around screen and task. | `libs/tools/view_toolbox.c`, `libs/tools/module_toolbox.c`, `views/view.c` | **Partial** — panel reorder/persistence is in README; named per-view workspaces not evidenced. | Med | M | **Adapt** — named cull/edit/colour/print layouts, coherent default and keyboard access. |
| Preferences | Set app and workflow defaults. | `common/conf.c`, `libs/tools/darktable.c`, `gui/preferences.c` | **Partial** — settings controller exists (`lx-app/src/controller/settings.rs`); preference coverage not established. | Med | L | **Adapt** — rendering, storage, input, accessibility settings; keep image controls in editing UI. |
| Command bar / action search | Find and invoke an edit/action by typing. | No direct darktable equivalent | **Have** — deterministic parser `lx-semantic/src/command.rs`; documented in README and V2 design. | High | S | **Adapt** — extend to app actions/settings while retaining direct intent/value grammar. |

## 6. Interoperability, tethering, map and presentation

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| XMP sidecar read/import | Bring ratings, labels, keywords and edits from other software. | `common/image.c`, `common/exif.cc`, `control/crawler.c`, `libs/metadata.c` | **Partial** — read-only ratings/labels/keywords documented; importing edit history not evidenced. | High | M | **Adapt** — retain read-only import; add previewed one-time edit import only where mapping is reliable. |
| XMP sidecar write / round-trip | Share edits and metadata with other editors. | `libs/copy_history.c`, `libs/metadata.c`, `control/crawler.c` | **Missing by product rule** — README/SOURCING prohibit sidecar writes; bridge tests assert no XMP appears (`lx-dtbridge/tests/bridge.rs`). | Med | L | **Skip** — conflicts with no-write-beside-originals policy; consider app-owned edit archive separately. |
| Tethered capture / live view | Shoot from computer and inspect arrivals. | `views/tethering.c`, `libs/camera.c`, `libs/live_view.c`, `libs/session.c` | **Missing** — no tether/camera-control implementation cited. | Med | XL | **Skip for now** — device coverage and UI cost; revisit after core editing/ingest. |
| Map and geotag display | Browse photos by location and inspect geographic context. | `views/map.c`, `libs/map_locations.c`, `libs/location.c`, `libs/geotagging.c` | **Missing** — Library survey places map/GPX later or skip; no implementation. | Low–Med | XL | **Skip for now** — retain EXIF GPS in catalogue for possible future view. |
| GPX track geotagging | Assign locations from route and capture time. | `libs/geotagging.c`, `libs/map_settings.c` | **Missing** — no implementation; later/niche per Library survey. | Low | L | **Skip for now** — establish metadata and time-shift fundamentals first. |
| Slideshow | Present selected photos full-screen. | `views/slideshow.c` | **Missing** — no LUMINEXIS slideshow scope/code cited. | Low | M | **Skip** — presentation utility outside editing core. |
| Print view / print preparation | Lay out and colour-manage images for paper. | `views/print.c`, `libs/print_settings.c` | **Missing** — no print workflow cited. | Low–Med | XL | **Skip for now** — establish export and soft proof first; revisit for print audience. |
| External editor round trip | Open a derivative in another editor and bring result back. | `libs/image.c`, `libs/export.c`, `common/image.c` | **Missing** — no external-editor workflow cited. | Med | L | **Adapt** — launch only explicit exported derivative; import result as a new version, never modify original. |

## 7. Scripting, plugins, accessibility and translation

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Lua scripting API | Automate repetitive tasks and extend workflows. | `lua/`, `lua/lua.c`, `lua/modules/`, `doc/usermanual/lua` | **Missing** — no LUMINEXIS scripting API cited. | Low–Med | XL | **Skip for now** — large API commitment; stabilize edit schema and plugin boundary first. |
| Lua plugins / contributed scripts | Add community workflows and integrations. | `lua/scripts/`, `lua/modules/` | **Missing** — no plugin system cited. | Low | XL | **Skip for now** — needs sandbox, trust and compatibility model. |
| General plugin API | Add third-party modules and integrations. | `libs`, `iop`, `views`, `lua` interfaces | **Missing** — no LUMINEXIS extension API cited; SOURCING says semantic UI and pipeline are built in-house. | Med | XL | **Skip for now** — stabilize operator/data APIs before exposing them. |
| Accessibility: keyboard operation | Use editing features without a mouse. | GTK widgets, `control/shortcuts.c` | **Planned** — design requires keyboard path/numeric entry for every gesture and reduced-motion support (`DEVELOP-UI.md`). | High | M | **Adapt** — make every photo gesture keyboard-equivalent and announce focus/scope. |
| Accessibility: screen reader, contrast, scaling, non-colour cues | Read labels and states with different vision/access needs. | GTK accessibility/theme in `gui/`, `libs/`, `views/` | **Partial** — labels/icons with clipping/gamut, scalable UI and reduced motion designed; screen reader/contrast evidence absent (`DEVELOP-UI.md`). | High | M–L | **Adapt** — define accessible names, announcements, focus order, contrast and scaling in component foundations. |
| Translation / localisation | Use interface in another language and local conventions. | `_()` strings, `po/`, `tools/release/generate-translation.sh`, `RELEASE_NOTES.md` | **Missing** — no LUMINEXIS translation pipeline or translated UI cited. | Med | L | **Adapt** — externalize strings early; support plural/date/number formats and shortcut labels. |

## 8. Performance and platform

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| OpenCL processing acceleration | Process high-resolution images faster on supported GPUs. | `common/opencl.c`, `.h`, `iop/*` kernels | **Partial / superseded path** — LUMINEXIS uses Rust and wgpu GPU twins (`README.md`, `STATUS.md`); gates remain tracked in STATUS/PORT-FOCUS. | High | XL | **Adapt** — retain wgpu backend abstraction and exact CPU reference; no separate OpenCL product surface. |
| GPU selection and fallback | Choose a capable device and recover from GPU failure. | `common/opencl.c`, `common/darktable.c`, preferences | **Partial** — GPU path/fallback architecture exists; user preference and recovery UX not evidenced. | High | M | **Adapt** — automatic safe selection, visible render state, actionable fallback and manual device choice. |
| Tiling / memory-aware processing | Process large photos without keeping all intermediate buffers. | `common/tiling.c`, `.h`, `tools/tiling.py`, `iop/*` | **Partial** — stage graph/caching planned (`SOURCING.md`); native tile scheduler not cited as complete. | High | XL | **Adapt** — use tiles under memory pressure, preserve full-fit quality and test seams/cache interactions. |
| Pipeline and intermediate caching | Avoid recomputing unaffected processing after each edit. | `common/pixelpipe.c`, `common/image_cache.c`, `common/mipmap_cache.c` | **Partial** — darktable bridge exposes cache counters; native `lx-pipe` caching is planned, not confirmed complete (`SOURCING.md`, `lx-dtbridge/examples/bench_preview.rs`). | High | L | **Adapt** — cache by stage dependencies/revision; cancel stale previews and retain full-fit rule. |
| Background jobs / queue | Continue indexing, export and maintenance without blocking edits. | `libs/backgroundjobs.c`, `control/jobs.c`, `control/control.c` | **Partial** — async history saving noted in STATUS; general visible queue not evidenced. | Med | M | **Adapt** — cancellable export/index/cache queue with progress and safe-to-close state. |
| Multi-monitor support | Put photo, controls or scopes on different displays. | `gui/gtk.c`, `views/view.c`, GTK window/layout code | **Missing** — no LUMINEXIS multi-monitor workflow cited. | Low–Med | L | **Skip for now** — prioritize scalable single-window layouts, revisit with user evidence. |
| Second window / detached panels | Keep large photo while scopes/controls sit separately. | `gui/gtk.c`, `views/view.c` | **Missing** — no detached-view implementation or plan. | Low | L | **Skip for now** — extra focus/state/GPU-surface complexity; flexible single-window first. |
| Cache limits and cleanup preferences | Manage disk use and avoid unexpected cache growth. | `common/cache.c`, `common/image_cache.c`, preferences | **Missing** — engine cache paths exist but user-facing policy is not cited. | Med | M | **Adapt** — expose location, size and cleanup; never remove pending edit data. |

## 9. Import / ingest gaps only

`LIBRARY-FEATURES.md` already covers file import, read-only scan, folder selection, copy-and-import, camera import, import metadata/presets, progress and XMP rating/label/keyword reads. The following are gaps not separately assessed there.

| Feature | Photographer benefit | darktable location | LUMINEXIS status and evidence | Value | Effort | Recommendation |
|---|---|---|---|---|---|---|
| Import metadata template beyond tags | Set title, rights, creator or location at ingest. | `libs/import.c`, `libs/metadata.c`, `common/image.c` | **Missing** — metadata editor is absent; no template workflow cited (`LIBRARY-FEATURES.md` §1d/§1f). | Med | M | **Adapt** — catalogue metadata only; reusable templates with preview and batch-safe apply. |
| Explicit ingest session | Name a shoot as images arrive, including tether sessions. | `libs/session.c`, `libs/import.c`, `views/tethering.c` | **Partial** — LUMINEXIS groups day/session by time gap, but no ingest-session entity (`LIBRARY-FEATURES.md` §1e). | Med | M | **Adapt** — name ingest session and connect to Time River grouping. |
| Destination/naming templates | Copy card files into chosen folders using a pattern. | `libs/import.c` | **Missing** — copy/import naming is absent in Library survey; no template UI cited. | Low–Med | M | **Skip for now** — import-in-place is current default; revisit with safe card-copy workflow. |
| Duplicate and RAW/JPEG companion handling at ingest | Avoid duplicates and group companion files. | `libs/import.c`, `common/image.c`, `common/grouping.c` | **Partial** — hash duplicate detection exists; RAW/JPEG pairing absent (`LIBRARY-FEATURES.md` §1e). | High | M | **Adapt** — pair by folder/stem and identity; show grouping before commit, retain both files. |
| Metadata/sidecar conflict review | See changed values before catalogue refresh updates metadata. | `control/crawler.c`, `common/image.c`, `libs/image.c` | **Partial** — changed-file rescan and read-only XMP import exist; conflict review UI not cited. | Med | M | **Adapt** — show old/new values and require choice where catalogue edits conflict. |
| Camera control at ingest | Trigger capture, change camera settings and inspect live view. | `libs/camera.c`, `libs/live_view.c`, `views/tethering.c` | **Missing** — no camera control or tether support documented. | Low–Med | XL | **Skip for now** — covered by tethering’s device-support cost. |

## 10. Deprecated darktable modules and platform notes

- **Deprecated processing modules:** `globaltonemap` and `tonemap` are explicitly excluded by LUMINEXIS `docs/SOURCING.md` (“deprecated … excluded”). Source files remain (`src/iop/globaltonemap.c`, `src/iop/tonemap.c`), so file presence is not evidence they are current defaults. Do not add to workflow priorities.
- AgX, Sigmoid, Filmic rgb and Base curve are **ported-exact** processing modules per `PORT-FOCUS.md`/`STATUS.md`. Their photographer-facing compare-character UI remains a separate **planned** feature (`V2-DESIGN.md`).
- OpenCL is darktable’s GPU route; LUMINEXIS uses wgpu and native CPU/GPU twins (`README.md`, `SOURCING.md`). Treat OpenCL as behavior/performance reference, not a requirement to copy.
- This inventory does not repeat darktable processing-module status. See `docs/STATUS.md` and `docs/PORT-FOCUS.md` for the module census.

## Ranked top 15 “should think about adding”

1. **Selective copy/paste and batch apply** — high leverage across a shoot; category-selective, reviewable and undoable.
2. **Virtual copies / versions** — alternate grades without duplicate RAW files; builds on existing history.
3. **Snapshots in Edit River** — pin and compare state without losing branches.
4. **2/4-up compare with synchronized full-resolution zoom** — improve deck review and technical culling.
5. **Styles / saved recipes with rendered preview** — reusable, inspectable edits rather than opaque filters.
6. **Selective paste from source photo** — choose tone/colour/rendering/crop categories and review before batch commit.
7. **Persistent sampled colour/neutral pins** — build from planned inspector and connect samples to ChromaScope.
8. **Visible GPU/background-job state and cancellation** — explain exports, indexing and fallback behavior.
9. **Output-profile gamut overlay** — complete existing CMS foundation with clear warnings.
10. **Keyboard shortcut editor** — support keyboard-first work beyond fixed key assignments.
11. **Focus peaking** — useful for bursts and manual-focus review, with diagnostic limits made clear.
12. **Waveform scope** — optional positional exposure diagnostic without displacing the photo.
13. **Accessibility foundations** — keyboard parity, screen reader, contrast, scaling and reduced motion.
14. **Translation pipeline** — externalize strings and localize dates/numbers before UI expansion.
15. **Named workspaces and Quick Access pins** — tailor density without exposing darktable module machinery.

## Darktable features that are weak or that LUMINEXIS already does better

- **Module-centric editing and module groups:** darktable exposes each processing operation in its own UI. LUMINEXIS’s intent-based controls map onto exact modules and give a more coherent photographer-facing model; do not reproduce module-management complexity.
- **ChromaScope-guided colour interaction:** darktable has picker and vectorscope tools, but no LUMINEXIS colour-relationship fitting, Live wheel or control-specific ghost advice. Keep advice explainable, preview-only and explicitly applied.
- **Edit safety and presentation:** LUMINEXIS stores edits in its own catalogue and has persistent history/branches; darktable’s sidecar workflow is more interoperable but places edits beside image files. Retain immutable-original policy.
- **GPU direction:** LUMINEXIS tracks native GPU twins and exactness/performance in `STATUS.md`; OpenCL remains useful as a reference without needing a separate user-facing OpenCL surface.
- **Full-resolution interaction:** LUMINEXIS requires fit-resolution preview during edits and variation previews (`DEVELOP-UI.md`); preserve this quality guarantee while improving caching and cancellation.
- **Darktable strengths worth adapting:** selective history copy, snapshots, styles, picker/scopes, culling, metadata, tethering and map workflows are concrete. Adopt photographer tasks rather than GTK panel structure.

## Licence and provenance cautions

- LUMINEXIS is GPL-3.0-or-later and already derives processing work from darktable. Keep required notices and document provenance in `docs/THIRD_PARTY.md` and `docs/SOURCING.md`; check compatibility before redistribution in a differently licensed product.
- Feature descriptions can guide an independent design. Copied implementation code, assets, icons, presets or docs require separate provenance/licence review.
- Darktable styles, camera profiles, user presets and scripts may have distinct authorship/terms; do not bundle without verification.
- Lua scripts/plugins are executable third-party code. Any future system needs a clear trust, licence and sandbox model.
- XMP is an interoperability format, but LUMINEXIS policy is read-only import and no sidecar writes. Define any app-owned edit archive or rendered derivative separately.
- `SOURCING.md` calls out lensfun database notices and user-supplied DCP profiles. Do not assume an algorithm licence grants redistribution rights for associated data. Check LUTs, model weights, fonts, themes, icons and print profiles too.

## Source map

| Area | Main darktable evidence | Main LUMINEXIS evidence |
|---|---|---|
| History, snapshots, versions, batch, styles | `libs/history.c`, `libs/snapshots.c`, `libs/duplicate.c`, `libs/copy_history.c`, `libs/styles.c`, `common/history.c` | `docs/ui/V2-DESIGN.md`, `docs/ui/DEVELOP-UI.md`, `luminexis/crates/lx-library/src/edit_history.rs`, `docs/STATUS.md` |
| Culling, picker, scopes, module groups | `dtgtk/culling.c`, `libs/colorpicker.c`, `libs/scopes/{histogram,waveform,vectorscope}.c`, `libs/modulegroups.c`, `views/darkroom.c` | `docs/design/LIBRARY-FEATURES.md`, `docs/ui/V2-DESIGN.md`, `luminexis/crates/lx-chroma/src/` |
| Interop, ingest, map, tether, print, slideshow | `libs/import.c`, `libs/camera.c`, `libs/geotagging.c`, `libs/location.c`, `libs/metadata.c`, `views/{tethering,map,print,slideshow}.c`, `control/crawler.c` | `README.md`, `docs/design/LIBRARY-FEATURES.md`, `docs/SOURCING.md` |
| Scripts, shortcuts, platform | `lua/`, `control/shortcuts.c`, `control/jobs.c`, `common/{opencl,tiling,pixelpipe,image_cache}.c`, `RELEASE_NOTES.md` | `docs/STATUS.md`, `docs/PORT-FOCUS.md`, `docs/ui/DEVELOP-UI.md`, `luminexis/crates/lx-app/src/controller/settings.rs` |
