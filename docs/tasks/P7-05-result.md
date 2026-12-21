# P7-05 Native pipeline, part 5

**Partial. Render engine promotion remains gated.**

## What changed

- The Vulkan history graph uses the shipped one-worker opposed highlights
  mask extent and serial sensor-order chroma recurrence. The device gathers
  candidates in parallel and compacts them without changing their order.
  The native reference uses the UCRT cube-root arithmetic for highlights
  and working RGB to Lab. Fit colorout consumes the Lab result directly
  when Shadows and Highlights was the last colour operation.
- CPU and Vulkan Bayer histories can commit lens correction from the
  Lensfun database and embedded correction metadata supplied through
  `lx-camdata`. The lens input ROI propagates back through demosaic and
  highlights. The history-mask graph registers the lens transform before
  exposure. The lens matrix adds a D750 at Fit and full size with the
  Nikon 24–70 mm profile, using explicit distortion, TCA and vignette settings.
- Native export now negotiates the high-quality finalscale ROI, applies
  the maker-note bias at exposure commit and hands final-size Lab to the
  app's shared grade, output sharpening, profile conversion and encoders.
  Export highlights uses an eight-way static partition of the collapsed
  sensor loop with a deterministic merge. Develop retains the one-worker
  reference.
  The offscreen `export_fixture --native` path exercises this code.
  The native history importer now resolves a simple built-in order when
  first-develop preset initialization is pending. Serialized custom and
  multi-instance orders retain their existing selection. This matches
  `common/iop_order.c:1040–1085,1133–1153` and
  `develop/develop.c:2050–2129`. In the D750 export investigation, the
  supplied XMP style had no explicit order and requested first-develop
  initialization. The previous native import ran Sharpen after Sigmoid.
  The shipped reference ran it before Sigmoid.
- Mixer Auto is connected to the editor's Precise Values panel. It queues
  the committed state to a worker-owned native Fit graph, samples before
  Color Equalizer and reuses the P5-30 solver. A live edit, new photo or
  changed harmony selection invalidates pending results. A solution
  changes the edit only on Apply, which uses the protected 100% result.

## Verification

- Part 4's references are the shipped darktable 5.6.2 one-worker packed
  captures. The unchanged first-stage trace matched rawprepare and
  temperature words on both Leica and Z6 II, and the old highlights
  output had maxima of `5.1617622e-5` and `2.026558e-6` at full size.
  Both exceed the existing highlights twin gate of `1e-6`.
- Native CPU matched **40/40** unmasked and **8/8** drawn-mask scenes
  at each of one and eight workers. Vulkan is within the unchanged
  returned-frame ceiling of `1e-5` on **28/40** unmasked and **8/8**
  drawn-mask frames. The Vulkan returned words match between one and
  eight workers on **48/48** frames. D750 passes **10/10** and Canon,
  Leica and Z6 II each pass **6/10**. The remaining cases are mixer and
  AgX at both sizes on the latter three photos. The highest returned
  channel error is `2.3305416e-5` on Leica mixer full.
- The remaining **12/12** cases have bit-exact packed results at the six
  observed source boundaries through toneequal. The first observed
  mismatch is at the `channelmixerrgb` output in all 12, whose
  standalone twin requires exact words on identical inputs. The
  combined colorin-to-working checkpoint already differs on the
  sampled Leica and Z6 II Fit cases by `1.49e-8` and `1.19e-7`.
  This establishes upstream input drift before channel mixing on
  those cases. The first independent kernel error for each case
  still needs identical-input replay. Color Equalizer and Color
  Balance RGB stay under their existing fixture peak absolute ceilings
  in these traces. All six AgX outputs exceed the AgX twin's `1e-5`
  absolute ceiling. All 12 Shadows and Highlights outputs exceed
  its Lab ceiling, with nearly the same peak differences already
  present in the input Lab buffers.

  The table gives peak errors in the packed stage outputs. Mixer and AgX
  share the same prefix through Color Balance RGB. The full traces
  contain **144** stage comparisons across the 12 cases.

| Source and size | Channel mixer, both histories | Color Equalizer, both | Color Balance RGB, both | Sigmoid, mixer history | AgX, AgX history |
| --- | ---: | ---: | ---: | ---: | ---: |
| Canon Fit | 4.94e-8 | 1.03e-5 | 1.76e-5 | 1.44e-5 | 1.31e-5 |
| Canon full | 7.26e-8 | 6.44e-6 | 7.56e-5 | 2.12e-5 | 1.85e-5 |
| Leica Fit | 2.98e-8 | 2.91e-5 | 4.63e-5 | 1.85e-5 | 1.76e-5 |
| Leica full | 1.67e-6 | 1.86e-5 | 2.01e-4 | 2.26e-5 | 1.84e-5 |
| Z6 II Fit | 1.25e-7 | 2.67e-5 | 4.67e-5 | 1.63e-5 | 1.41e-5 |
| Z6 II full | 2.33e-8 | 2.00e-5 | 6.47e-5 | 1.72e-5 | 1.62e-5 |
- The same-input RCD diagnostic returned **zero differing words** on
  Leica and Z6 II, at both Fit's sensor extent and full. The four
  comparisons covered 386,286,816 packed words. With the revised UCRT
  cube root the Leica packed highlights, demosaic and exposure buffers
  were **bit-exact at both sizes**. The initial GPU result had looked
  like an RCD problem because small changes to highlights moved samples
  across RCD's directional branches. The UCRT lowering at RVA
  `0x54ed0` in 10.0.26100.10248 was also checked against the runtime
  on 100,000 seeded finite normals and 10,000 subnormals, with zero
  differing words.
- The lens oracle used the darktable build's installed Lensfun XML in
  an isolated copy of the P7-05 shim runtime. With that data loaded,
  native CPU matched **2/2** packed output buffers and dimensions.
  Vulkan matched **2/2** within `1e-5`. The largest RGB differences
  were `1.2516975e-6` at Fit and `1.6987324e-6` at full size.
  Both native backends are invariant at one and eight workers.
  The same D750 profile plus the drawn exposure circle added another
  **2/2** bit-exact CPU frames and **2/2** Vulkan passes. The largest
  error for that combined history was `1.847744e-6`. The generated
  sidecar and captures are `target/p705/p5-lens-circle.xmp` and
  `target/p705/p5-lens-mask-matrix`.
  The uncorrected oracle digest changed at both sizes when the database
  was supplied. Compare the three captures in
  `target/p705/p5-lens-db-matrix`.
- The history model suite passed **7/7**, including first-develop order
  selection for a legacy built-in order with and without auto presets.
  Highlights unit tests passed **24/24**, Bayer Vulkan tests **8/8**,
  native mask-layer tests **2/2**, and Shadows and Highlights Vulkan
  tests **3/3** with two existing full-Leica ignores. The full-Leica Lab
  test fixture is absent in this worktree. The Mixer Auto unit gates
  passed **2/2**. The new offscreen editor test passed **1/1** with
  production darktable previews at 640 px, the native mixer checkpoint,
  two rapid exposure releases and manual mixer values retained.
- The D750 export reproduced the P6-07 sharpen edit at both full and
  2048 px. The archived generated XMPs were absent. The P6-07 generator's
  default-blend record fails its zlib checksum. The shipped XMP decoder
  treats that record as missing, so the local diagnostic sidecar omitted
  it and kept the original sharpen parameters and auto-preset flags.
  With the eight-way highlights partition, all **5/5** available D750
  references matched decoded RGB exactly (JPEG, PNG8, PNG16, TIFF16
  and TIFF32). All four TIFF outputs, including 2048 px, matched
  across one and eight physical native workers. Before the partition
  change, full TIFF32 differed at
  4,481 samples with a maximum error of `1.1324882507324219e-6`,
  and PNG16 and TIFF16 each differed by one code at 74 samples.
  The archive lacks D750 TIFF8 and 2048 px TIFF32 files. Both were exported
  but remain unqualified. Final results are in
  `target/p705/p5-export-eight/comparison-final.txt`.
- The first two offscreen editor test attempts exited with
  `STATUS_STACK_BUFFER_OVERRUN (0xc0000409)` in the isolated diagnostic
  runtime setup. The successful test used the existing production
  runtime and explicit OpenMP settings. On the first final GPU capture,
  disk exhaustion interrupted three saved Leica frames and six saved
  Z6 II frames. The isolated rerun scored all 20 frames and verified
  their source hashes and worker invariance. A concurrent export build
  also failed while allocating `full.rmeta` under `target/p705/build`.
  Both retries succeeded after removing generated diagnostic buffers.
- Source photos and explicit sidecars were SHA-256 checked before and
  after captures. Export comparison reference files were also hashed
  before and after each available comparison. The shared bridge
  SHA-256 is `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.
  The isolated pinned module reference is
  `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`
  for `libdarktable.dll`.

### Commands

Use `C:/msys64/ucrt64/bin/python.exe -B`, `CARGO_BUILD_JOBS=4` and
`QT_QPA_PLATFORM=offscreen`. Build with `cargo build --offline --locked
--manifest-path luminexis/Cargo.toml --target-dir target/p705/build
-p lx-app --bin lx-app --example export_fixture --example export_compare`.
The dev-profile timing build used `opt-level=3` for the ported stages,
bilateral grid and SHA-256, as in part 4.

- `tools/p705_probe.py APP RUNTIME OUT bench/work/corpus --backend native --workers N --edited-frames --per-photo`.
  Check the four captures with `tools/p705_oracle.py check-frames
  target/p705/oracle/smoke-1 CAPTURES`.
- Repeat with `--backend native-gpu` and `LX_PIPELINE_PROBE_SAVE_FRAMES`,
  then use `tools/p705_oracle.py check-gpu REFERENCE CAPTURE FRAME_DIR
  target/p705/p705_compare_frames.exe`. For drawn masks set
  `LX_PIPELINE_PROBE_XMP=tools/p705_circle_mask.xmp` and compare with
  `target/p705/oracle/part4-mask-oracle-saved`.
- For stage capture set `LX_PIPELINE_PROBE_SAVE_STAGES` on the CPU and
  GPU runs. Set `LX_PIPELINE_PROBE_TRACE_CASES=mixer-fit,mixer-full,agx-fit,agx-full`
  to save only the remaining edited cases while rendering the full matrix.
  The same-input RCD command was
  `tools/p705_oracle.py native-prefix part5-isolate-rcd 8
  bench/work/corpus/leica.dng bench/work/corpus/z62.nef` with
  `LX_P705_ISOLATE_RCD=1`.
- For lens use `LX_PIPELINE_PROBE_XMP=tools/p705_lens.xmp` and point
  `LX_PIPELINE_PROBE_LENS_DB` to the shipped Lensfun version_1
  directory. Capture D750 through the one-worker oracle and both native
  backends, then compare the `lens-fit` and `lens-full` buffers.
- For export use `export_fixture SOURCE SHARPEN_XMP NAME --native`
  and `export_compare NATIVE_FILE REFERENCE_FILE`. Source/XMP
  snapshots and decoded comparisons are under `target/p705`.
- Use `cargo test --offline --locked --manifest-path luminexis/Cargo.toml
  --target-dir target/p705/build -p lx-history --test model` for the
  import-order regression, and `-p lx-app --test mixer_auto_release`
  for the editor release test.

## Speed

Median milliseconds across the four stock photos, Fit bounds 1600 × 1600.
The timing begins after input load and ends before frame hashing. GPU
timings include float upload/readback. These reference rows are from
part 4. Darktable retains the Fit cache on the repeat.

| Path | Workers | First Fit | First full | Repeated Fit | Repeated full |
| --- | ---: | ---: | ---: | ---: | ---: |
| Shipped darktable CPU | 1 | 1,516.469 | 4,780.456 | 19.178 | 4,729.849 |
| Shipped darktable CPU | 8 | 502.985 | 1,319.721 | 17.683 | 1,270.298 |
| Shipped darktable OpenCL | 8 | 482.771 | 674.986 | 16.028 | 655.262 |
| Part 4 native CPU | 8 | 1,535.757 | 5,450.956 | 1,490.572 | 5,574.089 |
| Part 4 native Vulkan | 8 | 318.750 | 592.193 | 299.667 | 478.140 |
| Part 5 native Vulkan | 8 | 506.149 | 697.460 | 406.254 | 612.892 |

Part 5 includes the ordered reference highlights work and the precise
Lab handoffs. The isolated warm-frame probe recorded a first Canon
Fit of 2,051.376 ms with lazy device compilation. Native Vulkan
exceeded the OpenCL median for first Fit, first full and repeated
Fit. It finished repeated full 42.370 ms sooner.

## Remaining gates

- **GPU parity and throughput.** GPU working Rec.2020 differs before
  channelmixerrgb on the sampled Fit cases. Paired Lab and working RGB
  captures with an identical camera input are needed to isolate that
  conversion. The late Sigmoid, AgX and Shadows and Highlights outputs
  also need same-input replay to separate their own error from
  propagated differences. The native graph re-runs its RAW prefix on
  a repeated Fit request, while the OpenCL reference reuses its cache.
- **Lens coverage.** The new matrix covers an explicit calibrated Bayer
  Lensfun profile with and without a drawn exposure mask. Embedded
  correction, additional blend modes and broader ROI/profile inputs
  still need reference captures.
- **Export.** The native render and encoder are connected offscreen.
  Production still uses `dtb_render_export`. The D750 case matches all
  five available encodings with the eight-way partition. Additional
  RAW layouts and output geometry still lack native coverage and the
  full corpus gate remains open. The P6-07 archive is incomplete for
  float and resized TIFF.
- **Mixer Auto.** The editor hookup uses the available Rec.2020/Sigmoid
  replay. Active post-mixer operators outside that replay return an
  explicit unsupported-module error. Native registered replay of those
  tails is required for all the histories the editor can produce.
- **Promotion.** The runtime switch and the full app suite under Native
  are conditional on the preceding gates. Darktable remains the app
  render engine. Promotion is an integrator decision.

## Proposed STATUS row

| P7-05 | Native pipeline, preview and full render | Partial | Native CPU matches 48/48 original smoke frames and four calibrated D750 lens frames. Vulkan meets the returned-frame ceiling on 36/48 original frames and all four added lens frames. Mixer Auto uses the native pre-mixer checkpoint in the editor. Full GPU parity, export corpus parity and runtime promotion remain open. |

## Proposed README text

The offscreen Bayer pipeline probe supports native CPU and Vulkan
rendering, including Lensfun correction with a supplied database. The
native export fixture exercises high-quality size, profile and encoder
handling. Mixer Auto uses a native pre-mixer checkpoint for supported
Rec.2020/Sigmoid edits. Develop and Export use the darktable render
engine by default.
