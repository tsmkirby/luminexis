# darktable 5.6.2 exposure source dossier

Source: `spikes/s4_dt_build/src/src/iop/exposure.c` (1356 LOC), all paths below relative to `spikes/s4_dt_build/src/src/` unless noted. Module introspection version **7** (`exposure.c:46`). Dossier only; no Rust.

## Riskiest porting hazards (10 lines)

1. The pixel kernel is trivial (`out = (in - black) * scale`, all f32). Almost all of the risk is in what feeds `black` and `scale`.
2. `scale` is computed in DOUBLE then narrowed: `d->scale = 1.0 / (white - d->black)` (`exposure.c:508`), `white = exp2f(-exposure)` (f32). Use `1.0f64 / (white as f64 - black as f64)`-equivalent promotion rules, then cast to f32. `1.0f / x` gives different last bits.
3. Effective exposure is NOT the `exposure` param. `commit_params` (`:605-643`) subtracts EXIF `ExposureBiasValue` (if `compensate_exposure_bias`) and ADDS `exif_highlight_preservation` (if `compensate_hilite_pres`). Both flags default TRUE for the first instance in scene-referred raw, and the second defaults TRUE for any first instance, so a "default" render silently shifts by makernote-derived EV (Canon 0.5, Nikon Z9 ActiveDLighting 0.33, per `docs/CORPUS.md`).
4. Defaults are context-dependent: `reload_defaults` (`:346-370`) gives exposure +0.7, black -0.000244140625 (= -2^-12, exact in f32) only if raw/S-raw AND config `plugins/darkroom/workflow` is a scene-referred value AND `multi_priority == 0`. A fresh `darktable-cli` config dir changes this. Always pin the workflow conf and use explicit XMP params in fixtures.
5. Makernote tags come from exiv2 (`common/exif.cc:1146-1280`); rawler does not expose them (CORPUS.md). The Rust port needs its own table of tag to EV, copied from the switch statements (Canon 0.50/0.33/0.66, Fuji 1/2, Nikon HLG 2, Nikon ActiveDLighting 0.33...1.33, Olympus, Pentax 1.0). Unlisted cases fall to 0.
6. No guard on `white - black <= 0` (black up to +1 with exposure >= 0): scale becomes inf or negative. Output is then inf/NaN or sign-flipped; `process` does not clamp.
7. The CPU loop runs over `ch * npixels` with `ch = piece->colors` (normally 4), so the ALPHA/4th float is also transformed `(a - black) * scale`. OpenCL kernel leaves `.w` untouched (`data/kernels/basic.cl:240-250`). Port must decide per path; the CPU path is the oracle.
8. Side effect on pipe state: `piece->pipe->dsc.processed_maximum[0..2] *= d->scale` on every process call (`:560-561`). Downstream modules read it. Must be reproduced in any pipeline harness.
9. `process`/`process_cl` call `_process_common_setup` per run, so deflicker (histogram on raw `uint16` data, GUI-cached or recomputed) is evaluated at process time, not commit time. Deflicker needs rawprepare black/white from `pipe->dsc.rawprepare`; recommend out-of-scope for phase 1 (mode manual only) and fixture-gate it separately.
10. The processing is OpenMP `DT_OMP_FOR_SIMD`; a pure elementwise f32 op, so it is deterministic, but a compiler may contract `(in-black)*scale` to FMA. Check the s4 build flags before setting a tolerance (see oracle plan).

## 1. Call graph (processing path) with LOC

| Function | Lines (LOC) | Pure / state | Notes |
|---|---|---|---|
| `commit_params()` | `exposure.c:605-643` (39) | touches `self->dev->image_storage`, `self->gui_data` | Builds `d->params` and `d->deflicker`. |
| `_get_exposure_bias()` | `:569-582` (14) | reads image cache copy | `exif_exposure_bias`, clamp +-5. |
| `_get_highlight_bias()` | `:584-603` (20) | reads image cache copy | `exif_highlight_preservation`, clamp [-1, 4]. |
| `process()` | `:541-566` (26) | pipeline state (`processed_maximum`) | CPU kernel, line `:559`. |
| `process_cl()` | `:512-539` (28) | OpenCL only | `data/kernels/basic.cl:240-250` kernel `exposure`. |
| `_process_common_setup()` | `:468-510` (43) | GUI/pipe state when deflicker | computes `d->black`, `d->scale`. |
| `_compute_correction()` | `:430-465` (36) | pure given histogram | deflicker only. |
| `_raw_to_ev()` | `:415-428` (14) | pure, DOUBLE | deflicker only. |
| `_deflicker_prepare_histogram()` | `:374-411` (38) | mipmap cache, `dt_histogram_helper` (`common/histogram.c`, NOT traced here) | deflicker, `g == NULL` (CLI) path. |
| `reload_defaults()` | `:346-370` (25) | reads conf + image flags | per-image defaults. |
| `init_presets()` | `:310-344` (35) | registers "magic lantern defaults" and auto-applied "scene-referred default" (NULL params => `reload_defaults`, FOR_RAW, autoapply TRUE, blend `DEVELOP_BLEND_CS_RGB_SCENE`) | |
| `legacy_params()` | `:157-307` (151) | pure | below. |
| `dt_iop_is_first_instance()` | `develop/imageop.c:3831-3846` | pure over module list | |
| `dt_image_is_rawprepare_supported()` | `common/image.c:259-262` | `flags & (RAW|S_RAW)` | |
| `dt_is_scene_referred()` | `common/utility.c:1223-1228` | conf string compare | "scene-referred (filmic)" / "(sigmoid)" / "(AgX)". |
| `_check_highlight_preservation()` | `common/exif.cc:1146-1280` (~135) | exiv2 | source of `exif_highlight_preservation`, called at `:1300`. |
| exposure bias read | `common/exif.cc:1428-1434` | exiv2 | `Exif.Photo.ExposureBiasValue` or `Exif.Image.ExposureBiasValue`, `pos->toFloat()`. |

Macros (`exposure.c:44-45`):
```c
#define exposure2white(x) exp2f(-(x))
#define white2exposure(x) -dt_log2f(fmaxf(1e-20f, x))
```
(`white2exposure` is GUI-only. `dt_log2f` = `log2f` on glibc else `logf(f)/logf(2.0f)`, `common/math.h:365`.)

### commit_params order of operations (`:605-643`)
```c
d->params.black = p->black; d->params.exposure = p->exposure; (percentile, target copied)
if(p->compensate_exposure_bias) d->params.exposure -= _get_exposure_bias(self);
if(p->compensate_hilite_pres)   d->params.exposure += _get_highlight_bias(self);
d->deflicker = 0;
if(p->mode == EXPOSURE_MODE_DEFLICKER && dt_image_is_raw(&image_storage)
   && image_storage.buf_dsc.channels == 1 && image_storage.buf_dsc.datatype == TYPE_UINT16) d->deflicker = 1;
```
Everything is f32. Bias first, then highlight (order matters only for rounding).

`_get_exposure_bias` (`:569-585`): `bias = 0; if(dev && image_storage.exif_exposure_bias) bias = ...; if(bias != DT_EXIF_TAG_UNINITIALIZED) return CLAMP(bias,-5,5); else return 0;` `DT_EXIF_TAG_UNINITIALIZED = (-FLT_MAX)` (`common/image.h:132`); image init sets `exif_exposure_bias = DT_EXIF_TAG_UNINITIALIZED` (`common/image.c:2221`, `common/image_cache.c:131`). Note the first `if` is truthy for `-FLT_MAX`, then the second check returns 0. A real bias of exactly 0 is also 0. Net: missing tag => 0.

`_get_highlight_bias` (`:587-603`): only `exif_highlight_preservation > 0.0f` is accepted; CLAMP(bias, -1, 4). Negative values (not currently produced) are discarded because of the `> 0` test.

### process (CPU), `exposure.c:541-566`
```c
_process_common_setup(self, piece);
const int ch = piece->colors;
const float black = d->black; const float scale = d->scale;
const size_t npixels = (size_t)roi_out->width * roi_out->height;
DT_OMP_FOR_SIMD(aligned(in, out : 64))
for(size_t k = 0; k < ch * npixels; k++) out[k] = (in[k] - black) * scale;
for(int k = 0; k < 3; k++) piece->pipe->dsc.processed_maximum[k] *= d->scale;
```
`_process_common_setup` end (`:~496-508`): `d->black = d->params.black; float exposure = d->params.exposure; if(d->deflicker){...exposure = correction...}; const float white = exposure2white(exposure); d->scale = 1.0 / (white - d->black);` The `1.0` is a double literal; `white - d->black` is f32; the division is done in double and rounded to f32 on store.

## 2. Data

### Params (`exposure.c:60-68`), version 7, `sizeof` = 28 bytes (7 x 4; `gboolean` = int, enum = int)
| Field | Type | Default | Min | Max | Notes |
|---|---|---|---|---|---|
| `mode` | `dt_iop_exposure_mode_t` (int) | `EXPOSURE_MODE_MANUAL` | | | `EXPOSURE_MODE_MANUAL=0`, `EXPOSURE_MODE_DEFLICKER=1` (`:48-52`) |
| `black` | float | 0.0 | -1.0 | 1.0 | introspection default; overridden by `reload_defaults` |
| `exposure` | float | 0.0 | -18.0 | 18.0 | EV |
| `deflicker_percentile` | float | 50.0 | 0.0 | 100.0 | |
| `deflicker_target_level` | float | -4.0 | -18.0 | 18.0 | |
| `compensate_exposure_bias` | gboolean | FALSE | | | `reload_defaults` TRUE for scene-referred raw first instance |
| `compensate_hilite_pres` | gboolean | TRUE | | | `reload_defaults` = `dt_iop_is_first_instance` |

`reload_defaults` (`:346-370`):
- `scene_raw = dt_image_is_rawprepare_supported(image) && dt_is_scene_referred()`.
- if `scene_raw && multi_priority == 0`: `mono = dt_image_is_monochrome(...)`; `exposure = mono ? 0.0f : 0.7f`; `black = mono ? 0.0f : -0.000244140625f`; `compensate_exposure_bias = TRUE`.
- else exposure 0, black 0, compensate_exposure_bias FALSE.
- always `mode = MANUAL`, `compensate_hilite_pres = dt_iop_is_first_instance(dev->iop, self)`.

### Data struct (`:104-109`)
```c
typedef struct dt_iop_exposure_data_t { dt_iop_exposure_params_t params; int deflicker; float black; float scale; } ...
```
`piece->data` is `calloc`'d in `init_pipe` (`:645-650`), freed in `cleanup_pipe`. `params.compensate_*` are NOT copied into `d->params` (only black, exposure, percentile, target). No caches other than `black`/`scale`, which are recomputed every `process`.

### legacy_params (`:157-307`), versions 2..6 to 7
- v2 (`black, exposure, gain`) -> v6: mode MANUAL, black, exposure copied, `compensate_exposure_bias = FALSE`, percentile 50, target -4. `gain` dropped.
- v3 (`black, exposure, gboolean deflicker, percentile, target`) -> v6: `mode = deflicker ? DEFLICKER : MANUAL`, `compensate_exposure_bias = FALSE`.
- v4 (adds `deflicker_histogram_source` enum) -> v6: source dropped, bias FALSE ("this does change output").
- v5 -> v6: copy, bias FALSE.
- v6 -> v7: copy, `compensate_hilite_pres = FALSE` ("module did not compensate h.p. before version 7").
- Chain: legacy conversion is applied one step at a time by the framework (new_version 6 then 7). Old XMP therefore never gets highlight compensation.

## 3. Enums and constants (from the defining code)
- `EXPOSURE_MODE_MANUAL = 0`, `EXPOSURE_MODE_DEFLICKER = 1`. `DT_SPOT_MODE_CORRECT = 0`, `DT_SPOT_MODE_MEASURE = 1` (GUI only).
- `DEFLICKER_BINS_COUNT = UINT16_MAX + 1 = 65536` (`:64`).
- `EXPOSURE_CORRECTION_UNDEFINED = (-FLT_MAX)` (`:117`).
- `DT_EXIF_TAG_UNINITIALIZED = (-FLT_MAX)` (`common/image.h:132`).
- Clamps: exposure bias [-5, 5]; highlight bias [-1, 4] and strictly positive input only.
- Highlight-preservation table `_check_highlight_preservation` (`common/exif.cc:1146-1280`), first matching tag wins, in this order:
  - `Exif.Canon.LightingOpt`: `toLong(2)`: 0 -> 0.50, 1 -> 0.33, 2 -> 0.66, other -> 0 (3 = off).
  - else `Exif.CanonLiOp.AutoLightingOptimizer` (CR3): `toLong(0)`: same mapping.
  - else `Exif.Fujifilm.DevelopmentDynamicRange` or `Exif.Fujifilm.AutoDynamicRange`: 200 -> 1.0, 400 -> 2.0.
  - else `Exif.Nikon3.ColorSpace == 4` -> 2.0 (HLG).
  - else `Exif.Nikon3.ActiveDLighting`: 3 -> 0.33, 5 -> 0.66, 7 -> 1.00, 8 -> 1.10, 9 -> 1.20, 10 -> 1.30, 11 -> 1.33; 0, 1, 65535, other -> 0.
  - else `Exif.OlympusCs.Gradation` / `Exif.OlympusRd2.Gradation`: `state4 = count>3 ? toLong(3) : 0`; `state4 == 1` -> 0.33; else `(s1,s2,s3) == (-1,-1,1)` -> 0.66.
  - else `Exif.Pentax.DynamicRangeExpansion`: first data byte (v0.28) or first char (v0.27) == 1 -> 1.0.
  - Sony1/Sony2 DRO: tag recognised, no value assigned (TODO). Initial value 0.0f (`:1150`).
  - Note the `else if` chain: a Canon image with `LightingOpt` present never falls through to later tags even if state is 3 (off => 0).
  - Called only from `dt_exif_img_check_additional_tags` (`common/exif.cc:1300`), when the file is opened with exiv2; so values come from the file's makernotes at import/load time.

## 4. Numerics
| Expression | Precision / notes |
|---|---|
| `exposure -= bias; exposure += hl` | f32, sequential |
| `white = exp2f(-exposure)` | f32 `exp2f` (libm). 1 ulp libm differences possible between platforms |
| `scale = 1.0 / (white - black)` | `white - black` f32; division in f64; narrowed to f32 on store |
| `out = (in - black) * scale` | f32 subtract then f32 multiply; no clamp; Inf/NaN propagate; alpha slot also processed on CPU |
| deflicker: `thr = CLAMP(pixels * percentile / 100.0, 0, pixels)` | f64 (`(double)` casts) |
| deflicker: cumulative `n += histogram[i]`, first `i` with `(double)n >= thr` | `size_t` n; i is the raw uint16 code value (bin index = code) |
| `_raw_to_ev`: `raw_max = white - black` (uint32), `raw_val = MAX((int64)raw - (int64)black, 1)`, `ev = -log2(raw_max) + log2(raw_val)` | f64, `log2` double |
| correction = `deflicker_target_level - ev` | f64 result stored into f32 `*correction` (narrowing) |

No LUTs; no interpolation; no integer rounding on the pixel path.

## 5. Environment
- `default_colorspace` = `IOP_CS_RGB` (`:146-151`); description: in/out "linear, RGB, scene-referred". Pipeline position (`common/iop_order.c`, `v50_order` at `:298`, exposure entry 21.0, colorin 28.0): for raw images exposure runs AFTER demosaic and BEFORE `colorin`, i.e. on camera-RGB (white-balanced, input-profile-independent) data, not in the work profile. (JPEG order `v50_jpg_order` at `:540` differs.) The module does NOT use any work-profile matrix or TRC: it is a per-channel affine map, so it is independent of the Rec.2020 work profile derivation (matrix_in Y row [0.279037, 0.675339, 0.045609] is irrelevant here, but exposure preserves chromaticity only because black is subtracted equally from all channels).
- `flags` = `IOP_FLAGS_ALLOW_TILING | IOP_FLAGS_SUPPORTS_BLENDING` (`:141-145`). Pure pointwise op: tiling has no effect on results (no overlap). Blend: supports mask blending; fixtures should keep blend off (`DEVELOP_BLEND_CS_RGB_SCENE` is only the preset's colourspace).
- ROI / scale: result is independent of `roi`, `scale`, preview vs export, except `d->scale`-driven `processed_maximum` which is global. Deflicker histogram is of the full raw buffer regardless of ROI.
- Pixel format: 4 floats/pixel (`piece->colors`); process takes `roi_out` size; input/output same size.
- Deflicker needs `pipe->dsc.rawprepare.raw_black_level` and `raw_white_point` (single scalar black), and `image.crop_x/y/right/bottom` (FIXME in source: "get those from rawprepare IOP somehow").

## 6. Hazards (extended)
- NaN/Inf: none handled; `log2` of `raw_val >= 1` and `raw_max` is safe unless `white <= black` raw (uint32 underflow if white < black).
- Caches in `piece->data`: `black`, `scale` recalculated on each `process`; `deflicker` flag from commit. With GUI attached, `g->deflicker_histogram` (stale cache) is used instead of recomputing; CLI path uses `_deflicker_prepare_histogram` (reads `DT_MIPMAP_FULL`, requires raw uint16 1-channel; if not, histogram NULL -> `_compute_correction` returns UNDEFINED = -FLT_MAX -> `exposure = -FLT_MAX` -> `exp2f(FLT_MAX)` = inf -> scale = 0).
- Because `exposure` is overwritten by `_compute_correction` (not added), deflicker ignores user `exposure` and the two compensations are only added to `d->params.exposure`, which deflicker also ignores. Compensations have NO effect in deflicker mode.
- OpenCL-only path: `process_cl` enqueues `exposure` kernel with `(black, scale)` and does not touch alpha. The CPU branch writes alpha. Fixtures must compare on RGB only or use the CPU path.
- Auto-apply: the "scene-referred default" preset (`:~330-340`) is auto-applied on raw images when the workflow is scene-referred; its params are `reload_defaults` values, so a plain `darktable-cli` run on a raw produces the +0.7 EV / -2^-12 black / bias compensation / highlight compensation whether or not the fixture XMP lists exposure. Include `exposure` explicitly in fixture XMP.
- Highlight compensation depends on the first-instance test, so a second exposure instance has `compensate_hilite_pres = FALSE` by default.

## 7. Oracle plan
Fixtures (all with blend off, mode MANUAL unless noted; capture the exposure module's in/out buffers if a debug harness can be built, otherwise export linear float):
1. Identity: exposure 0, black 0, both compensation flags FALSE, on a gradient/ramp covering negative, 0, 1, >1 values (HDR float TIFF in, via raw DNG or synthetic linear-RGB input).
2. Exposure only: +/-0.33, +/-1, +/-5, +/-18.
3. Black only: +/-0.000244140625, +/-0.1, +/-0.9 with exposure 0; and a case with `black` approaching `white` (white 2^-exposure) to confirm sign/Inf behaviour.
4. Default scene-referred raw fixture (exposure +0.7, black -2^-12) with both compensations TRUE, on each corpus raw that carries makernote EV: Canon (LightingOpt, expect +0.5), Nikon Z9 (ActiveDLighting, expect +0.33), plus images with no tag (expect 0) and an image with a non-zero `ExposureBiasValue` (to cover `exposure -= bias`; combined with highlight to pin the order).
5. Each makernote switch branch needs an EXIF-injected fixture (or a unit test on the Rust tag parser against recorded `exif_highlight_preservation` dumps from darktable): Canon (3 states + off), Fuji DR 100/200/400, Nikon HLG, Nikon ADL 0/1/3/5/7/8/9/10/11/65535, Olympus 3 cases, Pentax on/off. Oracle value = the `exif_highlight_preservation` float read from the darktable image cache (log or `--conf`/lua), not the EV in the pixels.
6. Legacy params: XMP with exposure v2..v6 blobs to verify the chain (defaults and `compensate_hilite_pres = FALSE` for old versions).
7. Multi-instance: second instance shows `compensate_hilite_pres = FALSE` default.
8. Deflicker (optional, later): percentile 0/50/100, target -4, with a RAW fixture; compare the `exposure` value in the log.
9. Pipeline state: assert `processed_maximum` scaling per channel after the module.

Tolerances (set from measured sensitivity):
- Element-wise: output relative error is bounded by ~2 f32 ulps (subtract + multiply) plus 0.5 ulp of f32 narrowing of `scale` and 1 ulp of `exp2f`. A scalar-level difference of 1 ulp in `scale` gives rel. error 6e-8 of every pixel, i.e. at 16-bit export (1/65535 = 1.5e-5) that is below one code. If compared at module level, use `|d| <= 4 ulp(|ref|)` for non-FMA builds; if the dt build contracts to FMA, a 1-ulp difference near zero crossing `in ~ black` is possible, so use abs tolerance 1e-7 near that crossing.
- End-to-end (darktable-cli 16-bit TIFF): 1 code (1.5e-5 normalized) plus downstream module sensitivity; 8-bit: 1/255.
- Effective exposure is the quantity to oracle first: compare `exposure_effective` to f32 equality (expected exact, since only f32 adds).

## Sol review (2026-12-14)

**Verdict: approve with corrections.**

1. **Use the reciprocal precision of the oracle you are matching.** C first computes `white - black` in f32, then promotes that rounded denominator for the f64 division by `1.0`, then narrows on store. Widening both operands before subtraction changes the source expression. The checked-in s4 object actually calls `exp2f`, then executes `subss; divss; movss` at offsets `0x967–0x96f` in the object text for `_process_common_setup`. The CPU loop uses separate `subps; mulps` (and scalar tails). There is no multiply-add in the written pixel expression, so an FMA-specific tolerance at the black crossing has no basis. The generated Release rule uses `-O3 -ffast-math -fno-finite-math-only -fopenmp -mtune=generic`, with no module-specific `-march` or FMA option. See `iop/exposure.c:44,474–508,558–565`, `spikes/s4_dt_build/build/build.ninja:10352–10356`, `spikes/s4_dt_build/build/lib/darktable/plugins/CMakeFiles/exposure.dir/introspection_exposure.c.obj` (`objdump -dr -M intel`).
2. **Preserve the actual data and commit order.** Version 7 is at line 47 and the 28-byte params are at 66–75. On s4 the internal block is 40 bytes, with `deflicker`, `black` and `scale` at byte offsets 28, 32 and 36. Commit copies four floats, subtracts EXIF bias, adds highlight compensation, clears `deflicker`, stores the effective manual EV for GUI use, then tests raw/one-channel/uint16 eligibility. The internal `params.mode` and both internal compensation fields are untouched. Legacy v2/v3/v4/v5/v6 blobs are 12/20/24/20/24 bytes, respectively. The v4 histogram enum is thumbnail = 0 and source file = 1. The framework re-enters the converter for intermediate versions, and v6 retains its bias flag while v7 initializes the highlight flag to false. See `iop/exposure.c:47–75,104–110,157–308,605–650` and `develop/imageop.c:1364–1406`.
3. **Honor first-tag precedence and distinguish the default predicates.** A present Nikon ColorSpace tag preempts ActiveDLighting even if ColorSpace is something other than 4. Fuji manual DR similarly takes priority over auto DR, and Olympus Cs over Rd2. Pentax's older Exiv2 path compares the first character to ASCII `'1'`. Import reads Photo exposure bias before Image exposure bias. Both bias getters use `self->dev->image_storage`. At reload time the +0.7 EV and −2⁻¹² black apply to non-monochrome scene-referred RAW/S_RAW with `multi_priority == 0`. Monochrome gets zero for both while still enabling exposure bias. Highlight compensation instead uses the first matching module in the supplied list, with a true fallback for no match. The preset is conditional on the scene workflow and uses the RAW format filter. See `common/exif.cc:1146–1300,1429–1434`, `iop/exposure.c:326–372,569–602`, `common/image.c:170–181,259–262`, `common/utility.c:1223–1228`, and `develop/imageop.c:3831–3847`.
4. **Deflicker sees the cropped full raw buffer and replaces the manual EV.** `DT_MIPMAP_FULL` supplies the pixels and the histogram honors all four image crop margins. The RAW worker advances one uint16 sample per bin, with `MIN(code, bins_count - 1)`, and computes the pixel count from the cropped dimensions. Percentile zero selects bin zero immediately, including when its count is zero. Percentile 100 on a valid histogram stops at the last populated bin. If the scan never reaches its threshold, `raw` remains zero. Equal raw white and black give `log2(0)`; a lower raw white wraps the uint32 subtraction. The scalar raw black is the rounded f32 mean of the four rawprepare black levels. On a missing histogram the sentinel causes an infinite `white` and zero scale for finite black. See `iop/exposure.c:374–508`, `common/histogram.c:53–69,165–224`, and `iop/rawprepare.c:297–298,720–724`.
5. **Preserve the unbounded output and pipeline state.** At EV 0 and black 1 the denominator is zero. Samples on the black crossing yield NaN, and samples on either side yield infinities. Black above white gives a negative scale. The GLib ordered `CLAMP` lets a NaN EXIF exposure bias through at source level, while the highlight getter's positive test discards NaN and nonpositive values. The CPU loop uses output dimensions and transforms every stored channel. OpenCL uses input dimensions, checks work-item bounds and writes the input alpha unchanged. Device math options are selected by `opencl_fast`, which enables `-cl-fast-relaxed-math` when active (`common/opencl.c:957,1040–1046`, `common/opencl.h:75–76`). CPU updates `processed_maximum[0..2]` after writing pixels, and successful OpenCL enqueue updates it too. The tiler restores the saved maximum before each tile and copies back its aggregate. The default raw order is after demosaic and before colorin, while the JPEG order places exposure after colorin. Equal black subtraction changes channel ratios in general. See `iop/exposure.c:507–565,569–601`, `data/kernels/basic.cl:240–250`, `develop/tiling.c:713–801`, and `common/iop_order.c:307,327,337,552,570`.

### Missing fixture cases

The 42 JSONs cover 21 manual cases on two inputs. e16–e21 exercise injected bias and highlight values, both clamps, the negative-highlight rejection and flag-off controls. Both inputs report zero for uninjected metadata. e09/e10 approach a small positive denominator, and e10's sampled Nikon buffer's constant alpha changes on every pixel. The injection cases cover effective EV handling independently of makernote parsing.

- Add a synthetic ramp at exact zero and both neighboring denominator signs, with pixels at, below and above black, signed zeros, NaN and infinities, nonconstant alpha, and an asserted before/after `processed_maximum` including tiled processing. Add the missing −18 EV and black −1 endpoint.
- Add cropped uint16 RAW deflicker at percentiles 0, 50 and 100, including empty bin zero, values below black, the manual fallback on ineligible input, and the missing-histogram fallback. Exercise the GUI-cache path if it enters port scope.
- Add history blobs v2–v6, actual makernote parser cases including Nikon with ColorSpace ≠4 plus ADL, the unset EXIF sentinel, and default selection across color RAW, monochrome RAW, non-RAW and a second instance.
