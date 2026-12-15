# P5-07: GreyCard masks inventory

Research only. No builds, no git, no network. Source: `spikes/s5_greycard/src` (GreyCard v0.14.1 per `docs/phase0/S5-greycard.md`).
Paths below are relative to `spikes/s5_greycard/src/crates/` unless shown otherwise. Line numbers are from the files as read.
LOC is `wc -l` (includes inline `#[cfg(test)]` modules). "Unverified" marks anything I did not confirm in source or did not check against an external source.

## 0. Summary of what exists

- Shape kinds (13 incl. Unknown): Linear, Radial, Brush (paint + cut), Subject, Background, Sky, Landscape, Object (SAM 2.1), Part (SAM 3, 15 phrases), Luminance window, Colour window, Depth window (AI depth map), Unknown.
- Components join with Add / Subtract / Intersect, each can be inverted and switched off. Up to 16 adjustments per picture (`MAX_MASKS`).
- Each adjustment carries a full `Look` (light, curves, colour mixer, colour, grading, tint, local white balance, detail, grain) and an opacity.
- Blending is a weighted sum of parameters inside one finish pass, not per-layer compositing.
- Masks are evaluated analytically per pixel (CPU in export, WGSL in the viewport). Brushes and learned shapes are rasters at 2048 px width.
- No mask-in-mask, no feather slider on linear masks (feather is per shape), no mask groups.
- AI runs through ONNX Runtime 1.28.0 loaded at run time (`ort` =2.0.0-rc.13, `load-dynamic`), models downloaded on first use after a sheet with Download / Not now.
- Licence caveats exist in the model set (SAM 3 SAM License, RAIL++-M on RORem, research-only data behind SAM 2.1 accepted by GreyCard under a stated caveat). See section 4.

## 1. Mask types

| Type (UI label) | Shape variant | Implementation | Evaluation | Model | Notes |
|---|---|---|---|---|---|
| Linear | `Shape::Linear{from,to}` | `greycard-edit/src/mask.rs:167-172`, `Shape::at` 1222-1263 | analytic | none | Smoothstep ease, no separate feather field |
| Radial | `Shape::Radial{center,radius,angle,feather}` | mask.rs:176-184, `at` 1222-1263 | analytic | none | Feather = outer fraction of radii |
| Brush (Add / Subtract / Erase) | `Shape::Brush{strokes}` + `Stroke{points,radius,feather,flow,op}` | `greycard-edit/src/brush.rs` 78-131 (Op, Stroke), 185-300 (Raster, `update` 291), 447-478 (`at`, `cut_at`) | raster, 8-bit | none | Paint-on-mask brush (Add, not inverted) takes `acc + p(1-acc) - c*acc` (mask.rs 1306-1343) |
| Subject | `Shape::Subject{}` | mask.rs:188; `greycard-engine/src/ai/models.rs:226` (-> `SUBJECT`); `greycard-ai/src/subject.rs` | raster | BiRefNet lite | Whole-person edge via `sam3::find` (models.rs:301) |
| Background | `Shape::Background{}` | mask.rs:196; same model as Subject, one minus its matte | raster | BiRefNet lite | Shares a run with Subject |
| Sky | `Shape::Sky{picks}` | mask.rs:201-212; `greycard-ai/src/sky.rs`, `matte.rs`; `engine/src/ai/mattes.rs` | raster | EoMT-S prior; SAM 2.1 fallback (`models.rs:383-391`) | Gate: no sky -> nothing. Colour-line matte on CPU (`matte.rs`) |
| Landscape | `Shape::Landscape{group}` (Water, Foliage, Mountain, Building, Other) | mask.rs:214, 611-676; `greycard-ai/src/landscape.rs` | raster | EoMT-S labels (same as Sky) | No picks |
| Object | `Shape::Object{picks,boxes}` | mask.rs:217-228; `greycard-ai/src/sam.rs`; `models.rs:226` | raster | SAM 2.1 Hiera-S | Click / box prompts |
| People part | `Shape::Part{phrase,route,person}` | mask.rs:230-239, PARTS table 728-746 (15 entries), `route_of` in `engine/src/ai/parts.rs:323`; `greycard-ai/src/sam3.rs` (4119 LOC) | raster | SAM 3 | Routes: Whole, Eye, Mouth, Other. Person re-found per frame by signature |
| Luminance window | `Shape::Luminance{low,high,low_feather,high_feather}` | mask.rs:241-251; `Sample` 292-300; `window` 478-500 | analytic on Oklab L | none | Needs picture sample (`render/finish.rs` `sample` 627) |
| Colour window | `Shape::Color{hue,width,hue_feather,chroma,chroma_feather}` | mask.rs:252-271, `color_at` 331 | analytic on Oklch | none | Greys excluded below chroma floor |
| Depth window | `Shape::Depth{near,far,near_feather,far_feather}` | mask.rs:272-282, `of_depth` 401 | analytic over depth map | Depth Anything 3 Metric Large | Map is per-frame; without it the shape is nothing |
| Unknown | `Shape::Unknown` (serde other) | mask.rs:283 | none | none | Forward-compat, dropped on write |

Modes and combination: `Mode{Add,Subtract,Intersect}` mask.rs 761-768; `Component{shape,mode,invert,enabled}` 799-820; `Mask{components,invert,refine}` 838-851; composition `Mask::at_cut` mask.rs 1306-1343.
Mask-level: whole-mask invert (`Mask.invert`), Refine edge (`Mask.refine`, 0..1), Adjustment opacity (`edit.rs` 243-275, `strength` 284).
Geometry helpers: `Turned` 34-120 (picture rotation), handle drag `dragged` 997, `dragged_free` 1083, `dragged_held` 1109, `ANGLE_STEP` 148 (15 degrees).
Mask-in-mask: none (grep for nested/parent/sub-mask in edit, ui, slint returned nothing).
Duplicate and copy: `Edit::duplicate_mask` `edit.rs:597`; UI `on_mask_duplicated` `greycard-ui/src/panel/mask.rs:2390`, `on_mask_copied` 2441.

LOC (wc -l): `greycard-edit/src/mask.rs` 3104 (about 1000 before its test modules); `brush.rs` 956 (about 375 before tests).

## 2. Data model

| Item | Where | Fact |
|---|---|---|
| Edit | `greycard-edit/src/edit.rs:18` | `version` (schema), `process` (render process, `edit.rs` ~22-27), `adjustments: Vec<Adjustment>` (101), global look fields |
| Adjustment | edit.rs:243-275 | `id: u64`, `name`, `enabled`, `mask: Mask`, `look: Look`, `opacity` (default 1, omitted when whole) |
| Look | edit.rs:167-190 | `light`, `curves`, `mixer`, `color` (alias colour), `grading`, `tint`, `white_balance: LocalWhite`, `detail: Detail`, `grain: LocalGrain` |
| Local white balance | `greycard-edit/src/white.rs` 28-81 | `LocalWhite::{Absolute{temperature,tint}, Relative{mired,tint}, Kept, KeptRelative, Off}`. Global look ignores it (edit.rs 180-183 comment) |
| Colour mixer in a mask | `greycard-edit/src/mixer.rs` 89 (`Mixer`), inside `Look.mixer` | Yes: per-band hue/sat/lum, blended per mask |
| Other per-mask look parts | `Detail` (texture, clarity, structure, dehaze), `LocalGrain` (grain.rs) | Carried by `Look`; global look uses edit's own |
| Learned raster files | `engine/src/ai/rasters.rs:209` | PNG per (hash, size, component), name `{h:016x}-{print:016x}.png` |
| Base identity | `engine/src/mask_base.rs` 32-62 | `Size{Full,Reduced}`, `Print{hash,size}`; `base_edit` 150 |
| Sidecar | `greycard-edit/src/sidecar.rs` 629-721 | JSON in `.gcd`. `Placement::Beside` (default, `IMG.CR3.gcd` beside original, 635) or `Placement::Folder` (`.greycard/` folder, 638). Folder constant `SIDECAR_FOLDER` = ".greycard" (703) |
| XMP | `greycard-edit-io/src/xmp.rs` (3757 lines), `greycard-edit/src/xmp.rs` 78 | Interop writer; placement not checked (unverified) |
| History | `greycard-edit/src/line.rs` 1667 | `HISTORY` = 50 states kept; `TOMBSTONES` = 500 (1540) |
| Max masks | edit.rs 278 | `MAX_MASKS` = 16 |

Versioning:
- Schema `VERSION = 10` (`greycard-edit/src/lib.rs`, "The schema version this build writes").
- Render `PROCESS = 8` (lib.rs; per-version notes 2..8 at lib.rs ~117-150). Render process is stamped into an edit and re-keys caches.
- Migrations: `greycard-edit/src/migration.rs` `migrate` 161-268. Version 8 step `one_brush_row` (270) rewrites brush rows. Version 4 step waits on frame (`frame_pending`).
- Shape-level: unknown shapes/groups load as `Unknown`/`Other` and round-trip (mask.rs tests ~2122-2176). Mask `refine` and adjustment `opacity` are skipped when default, so older sidecars read unchanged (mask.rs 846-851, edit.rs 262-266).
- Test coverage of the data model: `mask.rs` tests from 1402 (about 40 tests: window feathers, round-trip, join modes, learned/part/landscape/depth round-trips); `brush.rs` tests from 544.

## 3. Rendering

### 3a. CPU (export / reduced develop)

| Step | Where | Fact |
|---|---|---|
| Raster of brush | `greycard-render/src/finish.rs:642-662` `rasterize`, `greycard-edit/src/brush.rs:54-73` `raster_width` | Brush painted at 2048 texels wide (`RASTER_WIDTH`, brush.rs:23); wide 4096 for skies (`WIDE_RASTER_WIDTH` 32; `MOST_SIDE` 45 = 8192) |
| Refine edge | `greycard-render/src/refine.rs` (430 lines), `refined()` 185 | Shapes composed onto the 2048 grid, guided filter (`greycard_core::develop::refine_edge`) against picture; read in place of shapes |
| Local struct | finish.rs:487-506 | `baked`, `mask`, `enabled`, `opacity`, `rasters`, `refined`, `depth` |
| Per-pixel weight | `Local::weight_sampled` finish.rs:577-592 | `refined` raster if present, else `Mask::at_cut` with bilinear raster sampling |
| Finish loop | finish.rs:2796-2815 | Per pixel: `w = local.weight_sampled(u,v,s) * local.opacity`; locals with `w>0` collected |
| Blend | finish.rs:1034-1102 (`finish_pixel_display`), curves ~1150-1160 | Parameters are weighted-summed (exposure, tone, mixer bands, saturation, vibrance, tint vector); curve shifts are lerped by w. One finish call per pixel |
| White balance per local | finish.rs:1234 `white_at`, 1256 `rebalanced` | Local white applied after the masks' weights were read |
| Range sample | finish.rs:627 `sample` | Oklab L, a, b from picture before look |
| Cap | finish.rs:664 `MAX_LOCALS` = 16 | Shader loop bound |
| Grain / detail | finish.rs:2535 `masks_act_on_grain`, `detail::amounts` | Mask weights summed for grain Amount and detail |

Mask evaluation is not cached per pixel. The raster and refined-raster caches are the only memoised weight data.

### 3b. GPU (viewport)

| Step | Where | Fact |
|---|---|---|
| Shader mask evaluation | `greycard-viewport/src/viewport.wgsl` `mask_at` 1567-1595 | Loops shapes; kind 6 = paint+cut brush; mode bits in `flags & 3` |
| Shape kinds encoding | viewport.wgsl header ~333-345 | kind 0 linear, 1 radial, 2 brush, 3 pending, 4 luminance, 5 colour, 6 paint+cut, 7 depth |
| Shape eval | viewport.wgsl `shape_at` 1449 | Analytic for geometric and range kinds; raster for brush |
| Weights array | viewport.wgsl ~631 `weights: array<f32,16>` | Per-pixel array passed to `curve`, `shade`, `locals_curved`, `scope_weight` |
| Blend | viewport.wgsl ~674, 914-928 | Same parameter-weighted sum as CPU (comment: "as `white_at` in `finish.rs`") |
| Show mask overlay | viewport.wgsl ~1091-1092 | Red where mask acts; `show_mask` uniform (draw.rs 43-46) |
| Raster layers | `greycard-viewport/src/render/locals.rs` ~263, 356-366, 611 | R8Unorm texture array; narrow (2048) and wide (4096) arrays; layer count capped by device (`max_texture_array_layers`, 632) |
| Depth layers | locals.rs 68, 381-415 | Depth map in two 8-bit layers (high, low bytes) |
| Range picture | `greycard-viewport/src/render/inputs.rs` 349-360 | Picture uploaded only while a range mask reads it. Comment: 360 MB at 45 MP |
| Local struct on GPU | locals.rs `LocalGpu` ~30-70 | Exposure, tone, mixer, colour, sharpen share, tint vector, shape range |

`greycard-gpu/src/*.wgsl` has no mask shader. Its WGSL files cover demosaic, denoise, sharpen, dehaze, local contrast, lens, etc. Mask GPU code lives in `greycard-viewport` only.

Resolution: masks are defined in picture-width units, so they are resolution independent. Rasters are fixed 2048 (or 4096) wide regardless of picture size (`brush.rs` 17-30; refine.rs header). AI models run on a 2048 preview (`engine/src/ai/mod.rs:76` `PREVIEW` = 2048).

Caching: `engine/src/ai/rasters.rs` keeps learned rasters in memory and as PNG on disk, keyed by (stamp of base, print hash, size). `greycard-engine/src/mask_base.rs` defines what a base is "known by". `greycard-viewport` keeps GPU layers in `CachedLayer` (locals.rs ~570-660).

## 4. AI

### 4a. Models (registry: `greycard-ai/src/registry.rs`; runtime model code in `greycard-ai/src/*.rs`)

| Model | Task (mask) | Rust file | Licence (name) | Licence text in repo | Source host (per registry) | Size (bytes, from registry) |
|---|---|---|---|---|---|---|
| BiRefNet lite fp16 (onnx-community export), `SUBJECT` registry.rs:128 | Subject, Background | `subject.rs` | MIT | inline text registry.rs ~148-170 | huggingface.co (jessolmstead/onnx-community pinned revision) | 114,538,221 |
| BiRefNet lite, GreyCard WebGPU rewrite, `SUBJECT_WEBGPU` :181 | same, on WebGPU | `subject.rs` | MIT | same | huggingface.co/jessolmstead/BiRefNet_lite-ONNX-webgpu | 113,778,088 |
| SAM 2.1 Hiera-small (ONNX), `SAM` :206 | Object (clicks/boxes); Sky fallback | `sam.rs` | Apache-2.0 | none bundled; URL only (registry.rs ~216) | huggingface.co/onnx-community/sam2.1-hiera-small-ONNX | 184,115,050 (4 files: 467,440 + 162,476,288 + 213,114 + 20,958,208) |
| EoMT-S COCO panoptic 640, `SKY` :328 | Sky prior, Landscape labels | `sky.rs`, `landscape.rs` | MIT | inline text ~337-350 | huggingface.co/jessolmstead/greycard-sky | 96,025,182 |
| SAM 3 image encoder + decoder + phrase table, `SAM3` :259 | People parts | `sam3.rs` | "SAM License" (Meta, custom) | `sam_license.txt` (61 lines), prefixed by Meta copyright (registry.rs 249-252) | huggingface.co/jessolmstead/greycard-sam3 | 1,039,142,186 (908,762,234 + 129,854,990 + 524,962) |
| Depth Anything 3 Metric Large (ONNX fp32), `DEPTH` :377 | Depth shape | `depth.rs` | Apache-2.0 | `da3_license.txt` (201 lines), copyright line prefixed (registry.rs ~351-357) | huggingface.co/jessolmstead/greycard-depth | 1,337,142,875 (fp32); fp16 variant 668,991,570 at registry.rs:762 |
| LaMa big-lama (fill), `FILL` :410 | Fill / remove (not a mask type) | `fill.rs` | Apache-2.0 | `lama_license.txt` (201 lines) | huggingface.co/jessolmstead/greycard-lama | 209,024,270 |
| RORem-mixed (SDXL inpaint), `REMOVE` :449, `REMOVE_FAST` :536 | Generative remove (not a mask type) | `remove.rs` | CreativeML Open RAIL++-M | `rorem_license.txt` (77 lines) | huggingface.co/jessolmstead/greycard-rorem | several files; total not summed (unverified) |
| Denoisers (v15, v19, v20, X-Trans) | Denoise (not a mask) | `denoise.rs` | GPL-3.0-or-later (greycard's own) | none (licence in registry 596-600) | github/huggingface jessolmstead | 4.9 MB to 20.3 MB (fp32 variants) |
| hl-1 highlight-fill weights | Highlight fill (not a mask) | `highlight/mod.rs:67-75` | GPL-3.0-or-later (greycard's own, per code comment) | none | compiled in via `include_bytes!` | 232,272 (file on disk, `ls`) |

Notes:
- hl-1 is not a mask model. It is a highlight-fill network compiled into the binary. Its provenance is a code-comment assertion ("trained only on the author's own photographs"; `highlight/mod.rs` 1-16). The phase-0 summary says provenance is "not stated in the notices; confirm before any reuse" (`docs/phase0/S5-greycard.md:15`, and LUMINEXIS's own `docs/phase0/S5-greycard.md:80`). Independent verification: not done (unverified).
- DA3 licence Apache-2.0 is per GreyCard's registry text. The HF model card was not checked (no network). Unverified.
- SAM 2.1 training data (SA-1B, research only): GreyCard's own note accepts this under a stated caveat (see 4c).

### 4b. ONNX Runtime integration

| Item | Where | Fact |
|---|---|---|
| Crate | `greycard-ai/Cargo.toml` | `ort = "=2.0.0-rc.13"`, features `std, tracing, api-27, half, load-dynamic`; defaults off |
| Dylib | `greycard-ai/src/runtime/dylib.rs` 1-30 | Shared library loaded at first model use. Library shipped is built from pyke's prebuilt x86-64-v3 archive (`scripts/ort-dylib.sh`, `ort-dylib` crate). CPUID check before load (`dylib.rs` 447-455, `__cpuid`) |
| Env overrides | dylib.rs 18-26, runtime.rs ~1028 | `GREYCARD_ORT_DYLIB` names a library; `ORT_DYLIB_PATH` deliberately ignored; `GREYCARD_MODELS_CPU` forces CPU for timing |
| Fallback runtime | `registry.rs` ~973-1059 | `microsoft.ml.onnxruntime.1.28.0.nupkg` (NuGet, 139,145,017 bytes, MIT); Microsoft CPU-only library fetched when processor cannot run GreyCard's build |
| Init | `greycard-ai/src/runtime.rs` 1247 `init`, 1324 `open`, 1423 `open_fixed` | Session creation with `AddExternalInitializersFromFilesInMemory` (runtime.rs ~1889-1893) |
| Providers | runtime.rs 60-82 `enum Provider { Cuda, CoreMl, WebGpu, Cpu }` | Tried in that order; `available()` 116 |
| CoreML | runtime.rs 251 `coreml` | macOS only, feature-gated |
| WebGPU | runtime.rs 461-624 (probes); build.rs (`webgpu_ep`) | Dawn-based WebGPU EP; not on Intel Mac or ARM64 Linux |

Unsafe usage in the AI runtime (`greycard-ai/src/runtime.rs`):
- 617-619 `libc::malloc_trim`; 1199-1210 `libc::fflush` + `libc::_exit`.
- 709-796 `wgpu::hal` `as_hal` on Vulkan and Dx12 adapters, Windows `GetDesc1` (731).
- 1893 `from_raw_parts` over `'static` model bytes; 1938 `memmap2::Mmap::map` of a model file (SAFETY comment: store replaces files by rename).
- `dylib.rs` 447-455 `__cpuid` (`#[allow(unused_unsafe)]`).
- No `unsafe_code` forbid found in `greycard-ai/src/lib.rs` or the workspace (`Cargo.toml` 42-44 lints only list rust/clippy keys without it).

### 4c. Licence and exclusion decisions (from GreyCard's own notes)

- `docs/notes/170-ai-masks-the-model-search-and-a-sky-trial-on-41.md` lines 11-23: GreyCard's rule was "no non-commercial terms on the weights or on the training data", but it accepted SAM 2.1 (SA-1B research data) and BiRefNet (ImageNet-pretrained backbone) under a reading it labels "the user's call to confirm". Treat as an open decision, not a settled one.
- Same note lines 25-33: excluded models include CelebAMask-HQ-trained parsers, LaPa, LIP, ATR, DeepFashion2, ModaNet, FaceSynthetics, NVIDIA SegFormer lineage, Sapiens2. Kept: EasyPortrait face parser (attribution licence, not used by SAM 3 path).
- `docs/notes/034-...md` line 76: RMBG-2.0 avoided (non-commercial retrain of BiRefNet).
- `docs/notes/405-the-remove-engine.md` line 72 and `registry.rs:1330` test: RORem's RAIL++-M carries two training sets under non-commercial or academic terms (MuLAn CC BY-NC-SA 4.0, DIV2K). GreyCard ships the weights anyway with the notice.
- No model in the registry is itself a non-commercial licence, except the RORem training-set caveat above. Non-commercial weights are not in the registry (grep for NC/non-commercial in `src/` found only notes and the RORem test).

### 4d. First-use and licence prompt

- Models are not bundled. `greycard-ai/src/store.rs` fetches with ureq, resumes partial files, checks SHA-256, and writes a `LICENSE.txt` beside the model (store.rs 1-5; `ModelSheet` 1-30 of `greycard-slint/ui/panel/model-sheet.slint`).
- Sheet: "Download" / "Not now" (model-sheet.slint 1-26, `fetch-yes`/`fetch-no`). Its text shows the licence name (`assets.rs:100-103`).
- Offer path: `greycard-ui/src/panel/assets.rs` `offer_model` 114-126, `offered` 130+, `offer_edge` 358. Offers are suppressed when another sheet is open; a declined model is not offered again in the session.
- Settings: "offer to fetch every model" choice (`greycard-ui/src/settings.rs` 169); notes say "Now" or "As needed" (`docs/notes/034` ~line 245).
- Network: only model and runtime downloads (`store.rs` 886-898 agent). No upload path found for masks (grep of mask/ai code for upload/post returned nothing; unverified in full).

## 5. UI

### 5a. Slint (`greycard-slint/ui/panel/mask.slint`, 1264 lines)

| Area | Lines | Content |
|---|---|---|
| AdjustmentsList | 18-290 | Adjustment rows, New mask, Duplicate / Copy / Copy masks / Paste mask (menu, 125-137), Remove (269), toggles |
| AdjustmentsSection | 291-~1260 | Properties 292-383; Name 414, Show mask 430, Invert 435, Refine edge 442, Opacity 458, Shapes 473 |
| Shape controls | 569-720 | Invert this shape (610), Remove this shape (677), retry on failed mask (569, 594) |
| Feather / Low/High / Near/Far | 758-882 | Per-kind sliders |
| Sample / Hue / Width / Chroma | 910-985 | Colour and range controls; hue circle property (316) |
| Brush controls | 1010-1060 | Size, Feather, Flow, Brush op: Add / Subtract / Erase (1049-1052) |
| Add-shape menu | 1061-1260 | "Add a shape", modes Add/Subtract/Intersect (1089), kinds Linear, Radial, Paint/Brush, Subject, Background, Sky, Landscape, Object, People (with 15-part submenu, 1204-1237), Luminance, Colour, Depth |
| Callbacks | 348-383 | `add-shape(kind, mode)`, `add-part`, `find-landscape`, `add-landscape`, `delete-shape-at`, `shape-toggled`, `invert-shape-toggled`, `component-changed`, `renamed`, `view-changed`, `retry-shape` |

Overlay is drawn in the viewport, not in mask.slint. The viewport shader paints red where the shown mask acts (viewport.wgsl ~1091).

### 5b. Rust panel (`greycard-ui/src/panel/mask.rs`, 2991 lines; `parts.rs` 1510; `parts_all.rs` 1106)

| Interaction | Function | Line |
|---|---|---|
| Show current shape on picture | `show_shape` | 71 |
| Chosen shape from UI | `chosen_shape` | 162 |
| Placing a shape (drag state) | `Placing` struct, `on_view_step` | 174, 220 |
| Brush stroke from pointer | `stroke_from` | 294 |
| New mask | `on_new_mask` | 1962 |
| Add shape | `on_add_shape` | 2009 |
| Place press / drag / release | `on_place_pressed` 2472, `on_place_dragged` 2598, `on_place_released` 2713 | |
| Handle grab / drag | `on_mask_grabbed` 2871, `on_mask_dragged` 2900 | |
| Hit-test body | `on_mask_body_at` 2958 | |
| Toggle shape / invert / delete | 2211, 2264, 2176 | |
| Duplicate / copy masks | 2390, 2441 | |
| Overlay bake for viewport | `bake_locals` 722, `bake_drawn` 835, `refine_locals` 999 | |
| Learned mask requests and retries | `ask_for` 1422, `ask_again` 1267, `MASK_TRIES` = 3 (1175) | |
| People part offers and multi-frame person | `parts.rs`, `parts_all.rs` | |

Brush controls in the UI map to `Stroke{radius, feather, flow, op}` (brush.rs 120-131). Brush size is in picture-width units (`MIN_STEP` 1704 = 1/2048).

## 6. Coupling and lift-out difficulty

Dependency edges (from Cargo.toml): `greycard-core` is the root. `greycard-edit` depends only on core. `greycard-render` depends on core and edit. `greycard-viewport` depends on core, edit, gpu, render. `greycard-engine` depends on nearly everything including ai, gpu, render, library, match. `greycard-ai` depends on core and `ort` only (no edit dependency). `greycard-ui` depends on all, plus Slint.

| Piece | Files (LOC) | Depends on | Lift difficulty | Notes |
|---|---|---|---|---|
| Shape/Mask/Component schema | edit/mask.rs (3104) | serde, `brush::Stroke`, `meta::newer_loose` | Medium | Pure data + maths; `Shape::Luminance/Color/Depth` need a `Sample` type. Replace serde helper |
| Brush raster | edit/brush.rs (956) | `mask::Turned`, `mask::Pos` | Easy-medium | Pure CPU; 8/16-bit rasters |
| Edit/Adjustment/Look | edit/edit.rs, look.rs, white.rs, mixer.rs | Whole edit schema, `Light`, `Curves`, `Grading`, `Detail`, `LocalGrain`, `retouch`, `camera`, `geometry`... | Hard | Schema pulls in most of greycard-edit |
| Mask composition | mask.rs `at_cut` 1306-1343 | Shape variants | Easy | Pure function, portable as-is |
| Per-pixel blend | render/finish.rs (8472) | `Baked`, `Look` LUT, `WhiteShift`, `Light`, `Source`, `Guide`, display curve, AgX, gamut | Very hard | Mask blend is interleaved with the whole finish; do not lift piecemeal |
| Refine edge | render/refine.rs (430) | `greycard_core::develop::refine_edge`, `Mask` | Medium | Guided filter is in core |
| WGSL mask twin | viewport/viewport.wgsl (`mask_at` 1567; file 3352) | Viewport uniform layout, shape/local buffers | Hard | Tied to the viewport's packing (`LocalGpu`, `ShapeGpu`) |
| Viewport layers | viewport/render/locals.rs (1062), inputs.rs (637) | greycard-gpu (wgpu), viewport draw pipeline | Hard | Uses wgpu directly |
| AI model registry | ai/registry.rs (1502) | greycard-ai types only | Easy-medium | Model table is data; licence text via include_str! |
| AI store | ai/store.rs (3531) | ureq, sha2, registry | Medium | Self-contained downloader |
| AI runtime | ai/runtime.rs (2844), runtime/dylib.rs (963) | ort, libc, memmap2, wgpu hal (unsafe), Windows API | Hard | Most unsafe code is here; dylib loading is platform-specific |
| AI per-model code | ai/subject.rs (260), sky.rs (1821), landscape.rs (822), sam.rs (322), sam3.rs (4119), depth.rs (789), matte.rs (1582) | ort, greycard-core image types | Medium each | Each has CPU reference and tests |
| Engine mask glue | engine/ai/mod.rs (735), mattes.rs (579), parts.rs (927), models.rs (627), rasters.rs (1240), worker/masks.rs (660), mask_base.rs (557) | greycard-engine stages, worker, Edit, FrameKept | Very hard | Ties AI scheduling to GreyCard's worker/preview model |
| Mask UI | greycard-ui/src/panel/mask.rs (2991), parts.rs (1510), parts_all.rs (1106), assets.rs (2723) | Slint State, App, worker | Very hard | Slint-generated types; the offers live in a 2700-line assets panel |
| Mask Slint | greycard-slint/ui/panel/mask.slint (1264) | greycard-slint kit, theme | Medium | Visual only; theme tokens and kit widgets |

Unsafe summary (for LUMINEXIS review, not a judgement): runtime.rs has raw libc exit/flush, wgpu HAL access, a `'static` slice from model bytes, a memory map, and Windows adapter queries. dylib.rs has `__cpuid`. `greycard-viewport` and `greycard-gpu` mask paths: no unsafe found in the grep of the mask files listed.

## 7. Gaps against LUMINEXIS needs

| LUMINEXIS need (SOURCING.md lines 129-150) | GreyCard state | Gap |
|---|---|---|
| Local adjustment layers over a native wgpu pipeline | Locals are parameter-blended inside one finish pass (finish.rs 1077-1102; viewport.wgsl ~674). No per-layer images. Viewport is WGSL in a GreyCard-specific pipeline | Architectural mismatch. LUMINEXIS wants its own versioned stages. GreyCard's blend is a design choice that would need its own parity check. Its mask weights are not stored as textures |
| Per-pixel weight maps on the GPU | GPU evaluates shapes analytically per fragment (`mask_at`), with raster textures only for brush and learned shapes | Need to decide whether to keep analytic evaluation or bake weight textures. GreyCard does not cache a full weight map |
| Each mask carries its own semantic adjustments | Each adjustment carries a full slider-level `Look` (light, curves, mixer, colour, grading, tint, white balance, detail, grain) | No semantic controls. LUMINEXIS's semantic layer would replace or wrap `Look` |
| Mask types needed: subjects, objects, skies, people, parts | All present (section 1) | Coverage is good |
| Masks drive a scope system (shared semantic ownership) | Masks are per adjustment, scope is not a concept here | LUMINEXIS's masks-and-scope system is its own design |
| No sidecars beside originals | Default `Placement::Beside` writes `IMG.CR3.gcd` beside the original (sidecar.rs 629-640); `Folder` option exists (`.greycard/`); XMP writer exists | Must not lift the sidecar layer; keep the store-backed edit model (SOURCING.md "never beside originals") |
| Edit store and versioning in app store | JSON sidecar with `VERSION` and `PROCESS`, 50-state history | Different model; LUMINEXIS keeps its own |
| Model licences checked, recorded in THIRD_PARTY.md | Licence names and texts are in registry and `*_license.txt` | SAM 3's SAM License is custom (not OSI). RAIL++-M on RORem. Research-only data behind SAM 2.1 and BiRefNet (accepted by GreyCard under a caveat, note 170). Owner decision needed (SOURCING lines 135-139 say non-commercial weights excluded) |
| Non-commercial weights excluded | None in the registry; RORem training sets include CC BY-NC-SA data (unverified whether that matters for weights) | Needs owner call on RORem if Remove is in scope (it is not a mask type) |
| ONNX Runtime via `ort` dylib | Same crate family (`ort` =2.0.0-rc.13, `load-dynamic`); ORT 1.28.0 | Compatible approach. GreyCard's dylib build and CPUID gating are GreyCard-specific |
| hl-1.bin provenance before reuse | Code comment asserts own photos; phase-0 summary says not stated in notices | Not verified. Not needed for masks |
| Privacy: local only, network only for model fetch | Confirmed for store/fetch paths; no mask upload path found | Verify end to end before claiming (unverified) |
| UI: innovative and intuitive (owner memory) | Mask panel is dense (shape kinds, modes, invert, opacity, refine per mask) | Judgement, not a fact; for LUMINEXIS design review |

## 8. Unverified items

1. Total download size for RORem (several files, not summed).
2. DA3 Metric Large and SAM 2.1 licence statements on the hosting sites (no network).
3. SAM 2.1 training-data terms (SA-1B). Only GreyCard's note 170 is cited.
4. hl-1.bin provenance (code comment only).
5. Whether GreyCard's mask render-gate fixtures (`greycard-engine/tests/render-gate/edits/mask-*.json`, 13 files, with kept PNGs) still pass. Not run (no builds).
6. Exact placement logic for XMP beside originals (`greycard-edit-io/src/xmp.rs`, 3757 lines, not read in full).
7. Whether any mask path performs network calls beyond model fetches. Only grep-level checks done.
8. LOC figures are `wc -l` (include tests). Production-only counts are roughly 30-60% of these for most files.
