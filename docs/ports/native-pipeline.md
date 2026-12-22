# P7-05 Native pipeline

The reference is the shipped darktable 5.6.2 build under `spikes/s4_dt_build`. Each
phase extends an opt-in native route. Bridge remains the default until the gates
below pass. Keep the bridge runtime available during WP5.

## A. Import, lifecycle and settings

- [x] Add `lx-app --pipeline-probe` as the first offscreen entry point for
  `LX_PIPELINE=bridge|native` (bridge by default). The native probe starts
  without an Engine. Both backends run the same app semantic baseline and
  edit applier. The production worker keeps the bridge route during this phase.
- [x] Add the read-only RAW handoff `lx_pipe::raw_input::open`. The input
  record joins packed samples with standard EXIF, sensor geometry, camera
  identity, WB and camera matrices, then seeds `lx-history::History`.
- [ ] Replace worker startup `dtb_init` and shutdown `dtb_shutdown` with a worker-owned
  native session. Initialize native resources on demand and drop them on the worker
  thread. The selected native route must surface native errors.
- [ ] Replace `dtb_load` in Develop open, edited thumbnails, harmony, calibration,
  Library fallback thumbnails and Export with a read-only source record. Decode RAW
  through `lx-pipe::raw_input` (RawSpeed and LibRaw), and use native raster readers
  for other inputs. Feed decoder metadata, EXIF, profiles and lens information
  into `lx-camdata` and `lx-history`. Match full-buffer availability as well as
  import status. The pinned loader can import X3F history with no full buffer.
- [ ] Replace `dtb_history` and `dtb_get_param` in the semantic baseline and hybrid
  admission checks with active rows and numeric field reads from `lx-history`.
  Start each new document with its own default state, including the camera CAT,
  initial mixer bands, tone mapper and orientation. Replace `dtb_add_module`,
  `dtb_set_enabled` and `dtb_set_param` with the corresponding history operations.
  Preserve latest-enabled-row selection, disabled-row fallback, add-on-demand
  defaults, undo cursor and restoration of zero-state edits.

## B. Develop and analysis

- [x] Expose an on-demand pre-`colorequal` snapshot from the native graph.
  `GpuPipe::capture_native_pre_mixer` reads the working-profile pixels
  between the sharpen handoff and the mixer dispatch. It retains the ROI
  scale before finalscale. The Mixer Auto release API can consume this
  checkpoint for a committed Rec.2020/Sigmoid graph.
- [x] Add an offscreen CPU source path for Bayer `rawprepare`, `temperature`,
  and inpaint opposed. Commit from effective history and retain the
  post-crop CFA. The strict opposed path uses the shipped mask bounds,
  serial chroma reduction and UCRT cube root.
- [ ] Qualify the Bayer camera-RGB checkpoint at Fit and full. The
  diagnostic uses the export pipe's full RCD followed by early resampling
  for Fit. All four stock Fit captures match packed RGBA. The three-pixel
  full-frame border retains allocation contents in lane 4. Packed full-frame
  comparisons remain required.
- [ ] Replace `dtb_preview_open` / `dtb_preview_render` in the worker and hybrid
  source/fallback with native Fit and full render. Resolve effective instances
  from active history and execute by `lx-history::IopOrder`, including base
  instances, priorities and disabled rows. Commit versioned blobs into the
  typed operations using per-image metadata, profile, scale and pipe state.
  Compare committed values and stage outputs before optimizing.
- [ ] Propagate full geometry forward and request ROIs backward from final
  dimensions, preserving origins, halo, interpolation, Bayer/X-Trans phase,
  marginal sensor crop, diagonal sensors, lens distortion and oriented crop.
  Bridge `prev_build` and `dtb_preview_render` use an export-type pipe,
  linear Rec.2020 relative colorimetric, no gamma and finalscale disabled.
  Fit computes the minimum of the two bounds ratios and 1 in double, floors
  each dimension and passes the scale as float. Match early resampling and
  demosaic quality selection. Full-size `dtb_render_filter` uses high quality.
- [ ] Replace `dtb_render_filter` through `render_until(pre:exposure/pre:sigmoid)`
  and temporary hybrid `dtb_set_enabled` mutations with typed native checkpoints
  carrying dimensions, colour space and profile. Preserve advice and harmony
  sampling (including ungraded variants) and calibration input geometry.
  Feed Mixer Auto's P5-30 release request from the native pre-`colorequal`
  checkpoint, with the same document revision, current pre-mixer edits and
  manual overrides. Keep stale-result rejection.
- [ ] Replace startup and live-grade `dtb_swap_process`, `dtb_swap_xtrans` and
  `dtb_unswap_process` with direct module execution and an explicit grade at
  the matching colour boundary. Carry camera/embedded ICC through colorin,
  the working profile between nodes and linear Rec.2020 through colorout.
  Keep display/proof transforms separate from the linear analysis output.
- [ ] Key caches by source generation, upstream committed instances and
  parameters, ROI, quality, profiles/intent, checkpoint and scale. Reuse only
  unchanged prefixes. Invalidate affected suffixes on edits, module adds/toggles,
  mapper, view size, profile changes and document switches. Verify cached
  results against cold recomputation, including undo and rapid revision changes.

## C. Thumbnails and Export

- [ ] Replace Library's `dtb_render` fallback with a native bounded render.
  Keep embedded preview precedence for ordinary thumbnails and route edited
  thumbnails through the same semantic state as Develop. Match the conversion
  from linear Rec.2020 to encoded sRGB and existing cache identity.
- [ ] Replace `dtb_render_export` with high-quality processing, the existing
  size/upscale rules, finalscale before colorout, and the application's export
  profile conversions and encoders. Replace `dtb_export_highlight_bias` with
  native Pentax/Ricoh and Fujifilm maker-note compatibility before exposure
  commit. Keep the override export-local. `export_exif.cc` checks the first
  formatted Pentax byte and ignores Fujifilm AutoDynamicRange in the absence
  of DevelopmentDynamicRange for the pinned Exiv2 reference behavior.
- [x] Read those maker-note overrides into the native RAW source as
  export-local metadata. The Pentax AOC and Fujifilm namespaces are
  identified by their TIFF maker-note headers.
- [x] Route default X-Trans single-pass Markesteijn through the native
  high-quality export checkpoint on an unscaled, origin-aligned mosaic ROI.
  Use the CFA phased by rawprepare and keep finalscale after the color stages.
  The X-T5 produces all seven export files.

## Per-phase acceptance

- The first-phase diagnostic is `tools/p705_probe.py`. It captures exact
  field words and chronological rows for stock, tone, mixer, AgX and reset.
  Its optional frame modes record Fit/full hashes and render times for
  both backends. The native CPU route covers the Bayer smoke matrix through
  linear Rec.2020 colorout, with 40 packed unmasked and eight packed
  drawn-mask frames matching at one and eight workers. The GPU route is
  available for offscreen comparison. Its returned-frame tolerance and the
  full corpus remain qualification gates.
- Compare CPU float words and dimensions against the pinned reference for
  stock history and a fixed edit matrix across `bench/work/corpus`, the RawSpeed
  corpus and the LibRaw corpus. Keep a per-file row even when decoding fails.
  Compare matching no-buffer outcomes separately from frame matches.
- Cover both Fit and full, including aspect and quality boundaries, orientation
  and crop, profile changes, exposure, tone and colour controls, individual
  mixer controls, mapper switches, resets, and upstream edit followed by Mixer
  Auto. Compare stage outputs and ROIs for failures. Run both routes at one and
  eight workers and check thread invariance. For GPU twins use bit-exactness or
  the established `1e-5` limit without relaxing existing module tests.
- Compare the encoded export corpus with
  `C:/Dev/LUMINEXIS_data/export-oracle-p607` using the existing export gate and
  its format-specific baseline. Time both routes at Fit and full, cold and
  warm, with paired workloads. Include darktable's best OpenCL path and report
  timing boundaries, reference worker settings and cache hits.
- Hash originals before and after every corpus read, use isolated offscreen
  config/cache, and put outputs under ignored paths. Use the shipped DLL and
  objects directly. Extra probes build separately from the shared runtime.

## Single-thread CPU frame reference

Use the shipped 5.6.2 library with `OMP_NUM_THREADS=1`, `OMP_THREAD_LIMIT=1`,
`OMP_DYNAMIC=FALSE` and darktable's explicit `--threads 1`. Both native
worker counts compare to this reference. The thread limit alone leaves
`darktable.num_openmp_threads` at the processor count because `dt_init` fills
it independently. Code such as the bilateral grid reads that darktable count
directly. This explains why the earlier environment-only comparison identified
30 changes while the explicit one-versus-eight run identified 36.

`tools/p705_oracle.py` builds an offscreen diagnostic shim against the shipped
library and copies runtime files into `target/p705/oracle`. It records the
actual darktable count, OpenMP maximum and OpenMP limit for each input. The
one-worker reference frames are packed little-endian float32 RGBA in
`target/p705/oracle/smoke-1`. Each file's `frames.json` records the source,
edit, geometry, BLAKE3 of the returned frame and SHA-256 of the saved sample
bytes. There are 20 Fit and 20 full frames. The additional stock corpus run
records Fit and full digests for 95 renderable inputs and 11 pairs of
no-buffer errors.

### Attribution for the 40 smoke frames

Each entry covers both Fit and full unless a size is specified.

- `canon.cr3` stock and reset match at both worker counts. Tone, mixer and
  AgX differ in `shadhi`.
- `d750.nef` stock and reset differ in `highlights`. Tone, mixer and AgX
  differ in `highlights` and `shadhi`.
- `leica.dng` stock and reset differ in `highlights`. Tone at both sizes and
  full mixer and AgX differ in `highlights` and `shadhi`. Fit mixer and AgX
  also inherit a difference from `colorequal`. AgX Fit reuses the preceding
  mixer prefix.
- `z62.nef` stock and reset differ in `highlights`. Tone, mixer and AgX
  differ in `highlights` and `shadhi`.

The CPU stage traces compare packed input and output words at identical ROIs.
The one-worker trace reproduced all 40 uninstrumented frame digests. At eight
workers, scoping the highlights process to one worker restored the 12 differing
stock and reset frames. Also scoping `shadhi` restored 22 of the 24 edited
frames. Leica mixer Fit still differed at the `colorequal` output with an
identical input. Serializing its process alone left the two Leica Fit
differences. Serializing its parameter commit as well restored both. These
trials call the original shipped functions and leave the overall eight-worker
run intact.

- Highlights uses mode 5, inpaint opposed. The first divergent buffer has
  identical temperature output on all three affected sources. The floating
  chroma sums in `iop/hlreconstruct/opposed.c:318–335` fold OpenMP partial sums.
  Segmentation mode 4 also invokes the opposed pass before segmentation
  (`iop/highlights.c:964–975`).
- Shadows and highlights uses its default bilateral filter. Its grid splat
  groups accumulation by worker slice and merges those slices
  (`iop/shadhi.c:370–397`, `common/bilateral.c:173–277`).
- Color Equalizer commits a working-profile gamut LUT. The LUT builder
  accumulates float arrays in an OpenMP reduction
  (`iop/colorequal.c:1824–1846`,
  `common/darktable_ucs_22_helpers.h:18–110`).

All four smoke photos use Bayer RCD. For the remaining branches, carry the
module fixtures into the pipeline gate. X-Trans FDC reads aliased scratch
at tile-row boundaries. Denoiseprofile wavelets combine squared-detail
sums in worker order. AMaZE carries written scratch lanes between tiles
in the canonical serial schedule. Path and brush masks have initial
one-worker full-area and ROI captures. See [X-Trans](demosaic-xtrans.md),
[denoiseprofile](denoiseprofile.md), [AMaZE](../tasks/P4-93-result.md)
and [blend masks](blend-masks.md).

### Bayer demosaic, resampling and exposure

- `iop/demosaicing/rcd.c:125` calls PPG before the RCD tiles.
  `iop/demosaicing/ppg.c:28–55` assigns only RGB on the outer three-pixel
  ring. PPG initializes its inner pixels' fourth lane at lines 128–133,
  and the RCD interior store at `rcd.c:376–380` writes +0 in lane 4.
  `iop/demosaic.c:762` uses the caller's output for direct processing.
  The aligned storage allocated in `develop/pixelpipe_cache.c:323–340`
  has no initialization contract.
- Seeding the shipped demosaic destination's fourth lane with word
  `3eaaaaab` preserved the seed at all 235,620 ring positions across the
  four full stock frames and overwrote it everywhere else. Unseeded
  traces of all 20 full smoke frames showed nonzero words confined to
  that ring. Fit used a separate allocated intermediate, then
  `demosaic.c:898–902` called the RGBA ROI resampler. All four observed
  stock Fit destinations had zero fourth-lane words. Those zeros were
  observed under the canonical CPU run.
- `iop/exposure.c:551–562` reads and writes all four lanes. Seeding the
  ring changed the packed full exposure hashes on all four stock photos.
  The packed colorin output and every later stock module output were
  identical to the unseeded traces. The stock matrix-path colorin is a
  boundary for this residual, including after the exposure operation.
  RGB hashes are supplementary diagnostics. The packed gate still
  exposes the upstream full-frame mismatch.
- Replaying the shipped RCD on the unscaled Fit extent isolated the
  Canon and Leica RGB differences to the resampler. The installed
  `_prepare_resampling_plan.part.0.constprop.0` downscale loop in
  `libdarktable.dll` uses a reciprocal multiply to locate the first tap,
  and computes the tap count from `((width + xout) - xin * scale) * inv_scale`.
  The tap phase itself is `xin * scale - xout`. For Canon Fit column 1003
  this yields 19 taps starting at column 3436. The direct divisions
  in the prior Rust port selected 20 starting at column 3435.
- Canon CR3's CMT3 MakerNote contains the Auto Lighting Optimizer at
  `0x4018[2]`. `common/exif.cc:1146–1177` maps the Standard state to
  +0.50 EV. Committing the Canon exposure with this import bias
  reproduces the shipped 1.2 EV and scale word `4012f373`.

### Edited Bayer RGB and mask handoffs

The CPU Develop probe resolves enabled instances in history order up to
colorout. Tone equalizer runs after exposure in camera RGB.
`develop/pixelpipe_hb.c:365?377,524?531` assigns the original sensor extent
to `piece->iwidth/iheight`, before rawprepare crops the margins.
`iop/toneequal.c:1178?1193` uses that extent and the requested ROI scale
to compute the filter radius. The single-thread entry uses one virtual
OpenMP chunk for the shipped packed operations and scalar tail. Rust still
distributes independent bands across its worker pool. The standalone
toneequal fixtures retain their captured 32-chunk partition.

`common/iop_order.c:558?650` and the executed smoke traces place colorin,
channelmixerrgb, colorequal, colorbalancergb, the selected mapper, and
shadhi in that order. Stage color-space requirements determine where the
pipe converts between Lab and working linear Rec.2020. The high-quality
full path converts shadhi's Lab output back to working RGB for finalscale,
even at unity, and converts that RGB to Lab again for colorout. Fit
skips finalscale and passes the existing Lab directly to colorout.
Color equalizer uses the serial gamut accumulation from
`common/darktable_ucs_22_helpers.h:57?110` for the one-thread reference.
The operator and GPU fixture APIs retain the existing 32-chunk commit.

Stored exposure masks use the original sensor dimensions for normalized
form coordinates (`develop/masks/circle.c:1170?1190`).
`iop/rawprepare.c:203?250` translates those points by the left and top
crop before exposure masks rasterize at the output ROI scale. The same
translation is registered in the CPU and GPU history mask paths. GPU history
mask producers start at exposure. The CPU path also registers upstream blend
stages, including profiled denoise in the raw order.

### Visibility of the unwritten demosaic lane

On the supported unmasked camera matrix path, exposure operates on each
lane independently (`iop/exposure.c:551?562`). Tone equalizer derives its
gain from RGB only (`common/luminance_mask.h:37?291`) and broadcasts the
gain to the four lanes (`iop/toneequal.c:778?801`). The camera matrix path
forms XYZ from the first three input lanes
(`iop/colorin.c:822?849`,
`common/colorspaces_inline_conversions.h:121?129,592?609`).
It discards the incoming fourth lane when writing packed Lab. Fit
resampling also applies identical tap weights independently to each
lane. The native allocation initializes the unwritten ring to +0 before
full RCD or Fit resampling.

The separate S4 shim seeded demosaic output with the finite pattern
`3eaaaaab`. All 20 paired full exposure outputs and all 12 paired full
toneequal outputs changed in the packed trace. Packed colorin and
colorout matched in all 20 full pairs. The seeded returned buffers and
dimensions matched all 40 canonical frames. The drawn-exposure seed replay
also matched all eight unseeded returned frames. Packed demosaic and
exposure stage comparisons remain
distinct from the packed returned-frame gate.

## D. Promotion and WP6

- [x] P7-06 recorded 48/48 Vulkan cases at both one and eight workers at
  `1e-5`, including Color Equalizer, AgX and Color Balance RGB. The peak
  was `6.765127e-6`, the GPU hashes were worker invariant, and the CPU matched
  the oracle's packed frames. See [P7-06 qualification](../tasks/P7-06-result.md).
- [ ] Replay the archived P6-07 export gates on the integrated build at their
  existing per-format thresholds, including sizes, profiles, metadata and the
  pinned loader's rejects. Parts 7 and 8 recorded 315 and 53 passing encoded
  pairs. Part 10 includes application Export coverage. The integrated archive,
  HDR, raster ICC and remaining geometry cases are open.
- [x] The stock Native Vulkan probe beat darktable 5.6.2 OpenCL in the quiet
  disk-hit comparison and against the archived same-machine empty-cache
  reference. The Fit render-entry medians were 225.909 ms seeded and 331.738 ms
  empty. Startup and full-first also cleared their respective references.
  Stock packed hashes and worker invariance held. Repeat the cold comparison
  when the full Vulkan graph is wired into Develop. See [Part 10 timings](../tasks/P7-05-result.md).
- [x] Both offscreen `lx-app` configurations passed their applicable tests
  across the complete runs and focused reruns. The Bridge split test passed
  under Bridge. Native startup and Export passed with the Bridge runtime
  unavailable. See [Part 10 verification](../tasks/P7-05-result.md).
- [ ] Switch the default after the promotion gates pass. The selectable path in
  the offscreen app uses the CPU reference for the core Develop graph and shares
  GPU presentation where qualified. Wire the full Native Vulkan graph into
  Develop and re-audit the original Bridge and export call sites before
  promotion. Bridge is the current default.
- [ ] WP6 removes the bridge selection, process-swap adapters, runtime staging
  and production dependencies from app, pipe, semantic, library, grade and
  chroma as applicable. Move remaining developer examples and API utilities to
  native or oracle code. `dtb_apply_xmp`, `dtb_preview_stats`,
  `dtb_preview_close` and `dtb_preview_source_size` have no audited production
  callers. Verify the production dependency tree and rerun the app and
  corpus suites with the bridge absent from production.

## Phase A source notes

- `imageio/imageio_rawspeed.cc:207–365` supplies mode-specific camera identity,
  white balance, the standard matrix, sensor geometry, and CFA/HDR flags.
  `imageio_rawspeed.cc:496–524` uses four-channel floats for non-CFA input
  and flags the one-channel case as monochrome. `imageio/imageio_libraw.c:440–493`
  supplies the corresponding CR3 Bayer fields. The packed input adapters
  retain these layouts.
- Pinned RawSpeed `RafDecoder.cpp:284–293,343–347` derives the white point
  from the file's bits per sample and permits only a positive XML override.
  The GFX100S fixture has a 14-bit white point of 16383 and a zero XML
  placeholder. Preserving the file value makes its full-resolution native
  rawprepare and colorout match the shipped packed buffers.
- The exposure commit needs EXIF import data in addition to the active
  exposure history row. `common/exif.cc:1179–1186` maps Fujifilm manual
  DR200 and DR400 to +1 and +2 EV of highlight preservation. Lines
  1430–1434 read the signed exposure bias. For the DMC-LX7 RW2, the
  TIFF parser retains the EXIF directory pointer after failing to attach
  the whole directory. Reading the bias entry at that pointer recovers
  the original signed rational `-66/100`.
- `common/exif.cc:1340–1479` resolves EXIF identity and exposure fields.
  `common/image.h:532–554` maps EXIF orientation to flip bits.
  `common/exif.cc:2039–2269` defines the separate DNG embedded matrix.
  The first native import slice reads TIFF/RAF EXIF and CR3 metadata, and
  reuses the camera-data matrix and flip ports. Maker-note defaults, GainMap
  metadata, embedded profiles and rejects with fallback history need more
  import coverage.
- `lx_history::History::active_rows` supplies chronology, and
  `History::get_param`, `add_module`, `set_enabled` and `set_param` back the
  offscreen semantic applier. Incidental reset behavior stays shared with the
  bridge. The CPU render uses `History::order` and `effective` to connect
  those rows to the graph's typed commit interfaces.

## Part 8 source checks

Darktable assigns a duplicate the next multi-priority and initially inserts it before
the highest-priority predecessor (`common/iop_order.c:2416–2444`). Its interactive
duplicate then moves the new instance immediately after the selected source
(`develop/develop.c:3539–3621`). The Masks panel creates copies from the base
operation. A temperature instance cannot be duplicated or blended
(`iop/temperature.c:260–263`). Use Color Calibration (`channelmixerrgb`) for
local WB. Exposure, Tone Equalizer, Color Equalizer, Color Balance RGB, RGB Curve,
profiled denoise and local contrast support blending in their module flags.

The CPU pipe processes each module before applying its blend and carries the
resulting blend color space to the next stage (`develop/pixelpipe_hb.c:1566–1629`).
Mask transforms use the ordered upstream geometry. Packed Fit and full outputs
must match the explicitly single-threaded shipped pipe at native worker counts
one and eight.

### Public per-instance mask API

`lx_history::History::add_masked_instance` appends an enabled instance and returns
its `Instance` key, which contains the operation and multi-priority. The stage
goes immediately after the base. Adding a second extra instance places it between
the base and the first extra. Chronological history remains in edit order. The
creation row owns the mask snapshot and participates in cursor undo and redo.

Pass current-version module bytes to commit a fully configured instance in one
history row. Pass `None` to use the additional instance's per-image defaults.
`set_instance_param` appends a numeric edit by instance key and retains the mask.
`blend_params` returns the effective blend configuration for that key and
`BlendParams::to_bytes` encodes the version-14 record. Supply a drawn form group
ID in `BlendParams::form_id`. The relevant `StoredForm` entries can already be
active or be supplied with the creation call. Form IDs belong to the image
history. A raster reference names an enabled upstream instance, and its order
is checked before adding the consumer.

```rust
use lx_history::{BlendParams, History, Instance, StoredForm};

fn add_local_exposure(
    history: &mut History,
    group_id: i32,
    forms: &[StoredForm],
) -> lx_history::Result<Instance> {
    let mut blend = history.blend_params(&Instance::base("exposure"))?;
    blend.mask_mode = BlendParams::UNIFORM | BlendParams::DRAWN;
    blend.form_id = group_id;
    blend.opacity = 70.0;

    let id = history.add_masked_instance("exposure", "Subject".into(), None, &blend, forms)?;
    history.set_instance_param(&id, "exposure", 1.25)?;
    Ok(id)
}
```

The same history feeds `lx_pipe::raw_prefix::render_stock` for CPU Fit and full
frames. One mask transport spans camera RGB and working-color stages so a
consumer can resolve an earlier instance by key. Exposure and Tone Equalizer
blend before Color Input. Color Equalizer, Color Calibration, RGB Curve and
Color Balance RGB blend afterward. Profiled denoise uses camera RGB in the raw
order. Local contrast uses Lab and explicitly selects the one-worker bilateral
partition when running that mode. GPU history scheduling currently exposes the
existing exposure-instance path. Detail coverage requires a distinct upstream
detail plane.

Profiled denoise multiplies strength by the ROI scale before multiplying by
the Y0U0V0 compensation factor, as lowered in the shipped
`libdenoiseprofile.dll` at `0x278b78e89–0x278b78e92`. The order affects Fit
even when the full-size stage matches. Both native worker counts match the
shipped unblended Fit buffer after this correction.

`lx-history/tests/model.rs` checks instance placement, atomic rejection of
an invalid form reference, parameter isolation, serialization and undo. Run the
packed-frame gate with the private S4 diagnostic runtime and a smoke RAW:

```powershell
C:/msys64/ucrt64/bin/python.exe -B tools/p705_mask_instances.py target/p705/build/debug/lx-app.exe target/p705/oracle/runtime-part4 bench/work/corpus/canon.cr3
```

The gate stores generated histories and digests in
`target/p705/mask-instance-oracle` and uses `--threads 1` for darktable. Native
counts of one and eight must produce identical RGBA words and dimensions.

### Linear RAW and sensor geometry in Export

The filterless sRAW loader packs four float lanes
(`imageio/imageio_rawspeed.cc:496–608`). Highlights uses the linear opposed
branch and requests the downstream rectangle at sensor scale
(`iop/highlights.c:356–388,884–907`). The native camera-RGB handoff keeps that
rectangle through highlights and omits Bayer demosaic for that buffer type.
`iop/temperature.c:1447–1487` falls back to matrix-derived daylight
coefficients when the as-shot WB is missing.

The full-resolution CPU path propagates the diagonal sensor's extent forward
and requests an input ROI backward through Rotate Pixels and Flip.
Rotate Pixels uses the ordinary interpolation preference
(`iop/rotatepixels.c:191–308`, `common/interpolation.c:686–711`).
Flip swaps extents when the transpose bit is set and permutes the packed lanes
before Color Input. The export size callback uses the processed extent.
When TIFF IFD1 carries CFA data, its orientation overrides IFD0
(`common/exif.cc:1737–1750`), as on the Sinar STI sample.
For a resized Sinar Export, Finalscale asks Flip for 4992 × 6665 pixels.
Flip reads that rectangle starting at sensor row 3. Before demosaic,
`develop/pixelpipe_hb.c:1318–1334` shifts both the packed filter word and
the X-Trans table by the raw piece's input origin. Highlights has already
recovered from the full mosaic and retains its original CFA phase.

### CPU Develop admission

Darktable's export-type Develop pipe uses full demosaic at Fit scale
(`iop/demosaic.c:273–290`). `modify_roi_in` divides the requested ROI by
its scale before processing (`:508–521`). `process` dispatches the committed
demosaic method in that sensor rectangle, then resizes the result with the
ordinary interpolation preference (`:839–900`, `develop/imageop_math.c:186–193`).
This applies to Bayer and X-Trans. The X-Trans port requires at least 24 pixels
per axis for its interpolation modes. Native still rejects demosaic capture
sharpening and color smoothing on X-Trans.

Filterless linear RAW has a separate early resampling point. Opposed
Highlights divides the Fit ROI by its scale (`iop/highlights.c:356–381`),
performs recovery over the resulting sensor rectangle, and resamples the
four-lane result (`:884–902`). The reference comparison must include both
the full extent and a Fit request where flooring changes the shorter edge.
The linear chrominance accumulation uses static row partitions
(`iop/hlreconstruct/opposed.c:165–179`). The shipped Windows
`libhighlights.dll` calls UCRT `cbrtf` and adds the input to the running
sum before subtracting the reconstructed reference
(`_process_linear_opposed._omp_fn.2`, addresses `0x342662e80` and
`0x342662ec5`). Native Develop uses one reference partition and Native
Export uses eight, independently of the Native execution worker count.

### Vulkan first-render probes

Set `LX_PIPELINE_PROBE_PREWARM=1` with `LX_PIPELINE=native-gpu` to compile
the stock Bayer pipelines while the first source imports. The Vulkan pipe
loads and saves driver pipeline data under `LX_DATA/cache/native-vulkan-pipelines`
when the adapter exposes wgpu PipelineCache. Its envelope checks the executable,
adapter and driver, size, and checksum. The backend also validates the cache
payload. Set `LX_PIPELINE_PROBE_NO_CACHE=1` to collect a process baseline
without the disk cache. The source session retains a read-only GPU mosaic
across Fit, full and edits. Raw Prepare reads packed integer samples and
expands them before subtracting black and normalizing.

Use `LX_PIPELINE_PROBE_FRAMES=full-first` to time full resolution with a fresh
pipe and `warm` to time Fit and full in one session.
`LX_PIPELINE_PROBE_GPU_TIMINGS=1` records first decode, device and cache
setup, shader module and compute pipeline creation, upload staging, stage
times and Color Output plus readback. `LX_PIPELINE_PROBE_STAGE_TIMINGS=1`
enables synchronized timing of each Highlights pass for diagnosis. The first-frame startup measurement
ends before hashing. The per-frame TSV timing starts at render entry.

### Offscreen app readiness

Set `LX_TEST_RENDER_ENGINE=native` for the software and GPU offscreen app
harnesses. The worker loads and edits the native CPU history for Develop and
routes its thumbnail, export and slideshow requests through the native
source. Advanced drawn-mask adjustments use the public per-instance history
and the same Native CPU reference with either engine selected. The existing
mask compositor handles brush, range and AI previews for its supported
adjustments. Frame diagnostics report the source engine and GPU composition
independently. Mixer Auto pre-warms its native GPU kernels in the background at worker
startup or on image open. The standalone Bayer GPU probe qualifies the
full GPU graph. Settings > Advanced displays the locked Render engine
selector while the promotion checks are pending.

The shipped JPEG loader fills four normalized float lanes
(`imageio/imageio_jpeg.c:758–801`). The raster import carries those source
samples, orientation and ICC to history. `imageio/imageio.c:910–938`
normalizes JPEG with a float reciprocal and multiply. The PNG and TIFF
loaders also multiply by a precomputed reciprocal for 8- and 16-bit
integer samples (`imageio/imageio_png.c:224–251`,
`imageio/imageio_tiff.c:98–148`). The shipped WebP loader's OpenMP body at
`0x1fd8671c0` likewise uses `mulss` at `0x1fd86724c`, despite the division
spelling in `imageio/imageio_webp.c:153`. The Native source normalizes
integer RGB in the same operation order and starts the spare lane at zero.
The V50 JPEG order
(`common/iop_order.c:539–573`) puts Color Input before Flip, Exposure and
Tone Equalizer. The CPU base-buffer resize in `develop/pixelpipe_hb.c:1979–1981`
uses the ordinary interpolation preference through
`develop/imageop_math.c:153–178`. Keep the Color Input Lab result through an
idle prelude, including Flip when its committed orientation is the identity.
Active RGB stages request the working-profile conversion. Full rendering
also requests RGB at Finalscale, while Fit disables that stage. Avoiding the
extra Fit conversion made five synthetic JPEG, PNG, TIFF and WebP cases
bit-exact at both sizes. Orientation, embedded profiles and higher bit
depths still need a wider raster oracle matrix.
