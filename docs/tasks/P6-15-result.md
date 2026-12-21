# P6-15 Masks panel

## Implemented

- Develop has a Masks panel and a layer scope in the stage and inspector headers. Layers support exposure, sharpening, enable, invert, opacity, refine edge, and duplication by reference to the earlier layer’s combined weights. The Defringe control and persisted value are behind the off-by-default `local-defringe` feature.
- Components include GreyCard brush, linear and radial gradients, darktable path, circle and ellipse, luminance and colour ranges, darktable RGB parametric and details masks, and GreyCard subject, background, sky, people, object and depth. The panel supports Add, Subtract, Intersect, component inversion, drawn feathering, range limits, and combined, selected-component and hover overlays.
- The controller records layer edits in the branch-preserving catalogue history, including one history entry for a brush drag. Analytic shapes remain analytic. AI results retain the full rendered photo dimensions and are stored in the catalogue. A duplicate reads the earlier layer’s coverage in render order.
- Fit, the full-resolution Loupe source, edited thumbnails, and export apply local adjustments using the existing exposure, sharpening and blend engines. The current app checkpoint is linear Rec.2020 after global Develop. Exposure and sharpening share a coverage plane and blend after each operation. The original global route still serves images without active local adjustments.
- The AI sheet uses the registry’s model-specific licence and provenance. The download action submits the accepted notice to `lx-ai::Store::install_model` for verification and storage. Inference runs on the CPU, locally. `LX_MASK_MODELS` selects a read-only, verified store for offscreen tests. The upstream [Depth Anything 3 model card](https://huggingface.co/depth-anything/DA3METRIC-LARGE) confirms Apache-2.0.

## Verification

- `cargo test --offline -p lx-app --test masks_panel -- --nocapture` passed the initial offscreen end-to-end case. It checked all six drawn tools, the four non-AI range/detail components, combination modes, layer and component inversion, hover and combined overlays, raster reuse, scoped touch exposure, undo/redo, catalogue state and masked PNG export, including source hash and absence of a sidecar.
- `cargo test --offline -p lx-app --test masks_panel --test masks_ai --no-fail-fast -- --nocapture` passed both tests after coverage caching. The panel case also edited a range and exercised sharpening. The model test declined the first-use sheets for BiRefNet, EoMT, SAM 2.1, SAM 3 and DA3 in an empty cache, then ran the already-installed BiRefNet on synthetic input and checked the full 384×256 raster. Neither process downloaded weights.
- The first `cargo test --offline -p lx-app --no-fail-fast` finished with 82 passing tests, 1 failure, and 17 pre-existing ignores. The final-tree rerun finished with **83 passing tests, 1 failure, and 17 pre-existing ignores**. The only failure was `edit_storage::tests::edit_storage_timings_and_full_state`. Its 500-step catalogue reopen p95 measured 28.8781 ms and 33.2062 ms against the 20 ms assertion. Isolated debug reruns measured 36.1739 ms and 23.4084 ms. The functional assertions completed before the timing assertion on each run.
- `LX_THREADS=1` and `LX_THREADS=8`, each with `cargo test --offline -p lx-pipe --test native_mask_layers -- --nocapture`, both passed 2 tests. Each run compared 56,007 exact RGB samples in the history/raster chain. The native circle/upload comparison had a maximum absolute error of `1.7881393e-7` across 13,780 samples on the RTX 4090. These are the existing native graph tests.
- `cargo run --offline -p lx-ai --no-default-features --example verify_models -- C:/Dev/LUMINEXIS_data/models ../target/p615/model-records` verified 12 models and 17 files (2,953,385,231 bytes) in 53.119 s. The staged Microsoft ONNX Runtime 1.28.0 DLL was detected. Model installation was not exercised against the network.
- The first build hit MSVC `LNK1318` on `luminexis/target/debug/build/lx-app/632119744390aeb8/out/sharpening_panel-632119744390aeb8.pdb` and a subsequent `LNK1180` on the masks test executable when the volume was nearly full. Removing PDBs created by these builds inside the workspace and passing `_LINK_=/DEBUG:NONE` allowed the offscreen tests to link. All Cargo commands used `CARGO_BUILD_JOBS=4`.
- Offscreen captures are `bench/work/masks-panel-review/mask-components.png` and `bench/work/masks-panel-review/masked-exposure.png`.
- SHA-256 manifests for the 264 files in the two workspace corpus directories and `C:/Dev/LUMINEXIS_data/corpus` matched before and after the suites. Logs and manifests are in the ignored `target/p615/` directory.

## Fit frame times

Software offscreen presentation at 1920×1080, a 1251×782 Fit frame from a synthetic 1280×800 PNG, debug build, measured from dispatch through a settled render and software repaint. Five samples per interaction. The p95 column is the nearest-rank result, which is the maximum with five samples.

| Interaction | Build | Median ms | p95 ms |
| --- | --- | ---: | ---: |
| Local exposure drag | Before coverage caching | 4590.84 | 4804.29 |
| Brush painting | Before coverage caching | 2654.18 | 4178.06 |
| Local exposure drag | Cached coverage | 593.79 | 1203.45 |
| Brush painting | Cached coverage and bounded brush | 469.48 | 484.14 |
| Local exposure drag | Repeat during suite execution | 769.43 | 1027.61 |
| Brush painting | Repeat during suite execution | 1042.13 | 1169.30 |

The measured p95 exceeds the 150 ms Fit target for both interactions.

## Remaining work

- `GpuPipe::set_native_exposure_layers` requires a native RAW source at the exposure checkpoint. Develop’s hybrid route uses suffix and mapped image uploads. It needs P7-05’s public native Develop/export stage APIs to place arbitrary local module instances at their proper checkpoints. The transitional compositor does not establish darktable bit parity, GPU twin parity, one/eight-worker parity, or parity with darktable OpenCL speed.
- Full Basic, Mixer, white balance, Curve, Live-wheel grading, denoise and local contrast still need per-instance native parameters and UI scope routing. Scoped photo touch currently changes exposure. The existing global tone and colour strips are disabled in a layer to avoid changing Global by accident.
- Defringe needs the owner’s engine choice and an implemented native stage. The feature flag exposes the control for development and stores its value.
- GreyCard sky uses the EoMT prior and has no SAM fallback UI here. Object masking accepts a positive click. People masks use the whole-person prompt. Multi-prompt object selection, person-part selectors, landscape classes and darktable AI segmentation still need tool-specific UI and, for darktable segmentation, a callable engine.
- AI rasters currently serialize with the edit snapshot. A content-addressed catalogue raster store would avoid repeating large raster payloads across snapshots. The CPU compositor and full-resolution Loupe upload require a GPU-resident native route to qualify the live timing and transfer targets.
- Subject inference has offscreen UI coverage. The other shipped inference routes need representative photo fixtures and per-model runs. The existing offscreen Loupe suite covers global edits. A masked 100% pixel comparison and live timing still need a dedicated fixture.
- The catalogue reopen timing gate still fails on this debug build, including in isolation. The current measurements do not isolate the cause of the timing difference from the earlier P6-05 measurements.

## Part 2

### Implemented

- The shared-device Fit preview retains its linear Rec.2020 input, mask buffers and per-layer exposure outputs on the GPU. Exposure drags reuse coverage and resume compositing at the first changed exposure layer. An unrefined trailing additive brush keeps a GPU weight plane and updates the bounding rectangle of each new segment. Undo or a non-append edit rebuilds that brush plane. The selected brush overlay and photo are submitted as GPU textures. Instrument measurement resumes after the gesture.
- The Fit accelerator uses the Part 1 local-adjustment checkpoint. Refined masks and other nonincremental coverage use the existing CPU evaluator when coverage changes. Software presentation, local sharpening combinations, Loupe and export retain the existing compositor.
- Develop reopens histories by verifying the catalogue rows in one SQLite snapshot and decoding bounded batches against the root on the existing worker pool. The catalogue preserves branch recovery, redo choices and cursor validation. The schema, checksums, edit format and 20 ms limit are unchanged. The decoder validates UTF-8 once for each stored JSON snapshot.

### Fit performance

Timing starts at input dispatch and ends after a settled frame and offscreen presentation. Both tests use a 1920 × 1080 window, a synthetic 1280 × 800 PNG and a 1251 × 782 Fit frame. The shared-device test uses Vulkan on an RTX 4090 and waits for GPU presentation to finish. The two presenters have different repaint costs. Medians use the middle sample for five runs and the upper middle sample for 20. p95 uses nearest rank.

| Presenter and build | Interaction | Samples | Median ms | p95 ms |
| --- | --- | ---: | ---: | ---: |
| Software, Part 1 binary rerun | Exposure | 5 | 624.74 | 674.09 |
| Software, Part 1 binary rerun | Brush | 5 | 613.88 | 740.52 |
| Software, Part 2 app suite | Exposure | 5 | 312.80 | 503.73 |
| Software, Part 2 app suite | Brush | 5 | 239.24 | 714.28 |
| Shared GPU, Part 2 app suite | Exposure | 20 | 21.48 | 36.85 |
| Shared GPU, Part 2 app suite | Brush | 20 | 14.77 | 20.22 |
| Shared GPU, isolated repeat 1 | Exposure | 20 | 12.62 | 16.15 |
| Shared GPU, isolated repeat 1 | Brush | 20 | 10.36 | 11.92 |
| Shared GPU, isolated repeat 2 | Exposure | 20 | 11.88 | 15.88 |
| Shared GPU, isolated repeat 2 | Brush | 20 | 10.44 | 12.50 |

The Part 1 software trace spent about 143–432 ms in the worker on steady exposure changes. Instrument measurement took 230–323 ms on its worker. In the Part 2 software trace, representative brush frames spent 32–38 ms in the mask compositor, 62–73 ms in display encoding and hashing, and 31–39 ms in the UI overlay. Software presentation still exceeds 150 ms.

The shared-GPU test warms two exposure layers and uses a reused, refined mask as the base of the second layer. The 20 exposure moves and 20 appended brush segments each re-ran only the second exposure layer, uploaded zero image or coverage bytes, and performed zero readback. The brush sends segment parameters and rasterizes their bounding rectangle, about 12,400 of 978,282 pixels per sampled move. Warm worker submission took about 1 ms. Cold CPU mask preparation and upload took 210 ms for the input plus first mask (19,565,640 bytes), and 281 ms when preparing the next reused mask (3,913,128 bytes). Cold setup and GPU presentation completion are separate from the worker submission measurement.

### Catalogue reopen

The Part 1 binary failed six back-to-back isolated runs at 21.26–22.57 ms p95, below the 33.21 ms p95 in the earlier full suite. The gate writes 501 snapshots with no mask layers. The codec omits the empty mask field, and Part 1 added no edit-store table or index. The serial profile read 361,399 bytes, with roughly 10–19 ms in JSON decode, 3–5 ms in row read and verification, and 0.5–0.8 ms in history assembly. These measurements show timing variability and a serial decode bottleneck. They do not quantify the small decoder dispatch difference introduced by adding the optional mask field.

Bounded parallel decoding brought the full-suite reopen to **7.07 ms p95**. Six isolated reruns measured **5.40, 5.51, 5.49, 6.35, 5.87 and 6.44 ms p95**. All six passed the existing **20 ms** limit.

### Verification

- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --test-threads=1 --nocapture` exited **0** with **86 passed, 0 failed and 17 existing ignores** across 33 Cargo targets, including doc tests. The suite includes the software Masks panel, AI first-use and inference, restart, export, masked Fit GPU transfer checks and the catalogue timing gate.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-library --test edit_history -- --test-threads=1 --nocapture` passed **5/5**. It exercises branch recovery across a decode batch boundary, including a payload with a valid row checksum whose state cannot be decoded.
- The app unit executable ran `--exact edit_storage::tests::edit_storage_timings_and_full_state --nocapture` six times after the suite, with **6/6** passes. The app's `masks_fit_gpu` integration executable ran two more times with `--nocapture`, with **2/2** passes. Both used `LX_THREADS=8`.
- With `LX_THREADS=1` and `LX_THREADS=8`, the app unit executable ran `--exact worker::mask_fit::tests::appended_and_rewound_strokes_match_the_fit_cpu_compositor --nocapture` and passed **1/1** at each setting. It compared **349,460** float lanes against the CPU compositor with a maximum absolute error of **6.56e-7** at each setting. With the same worker settings, the existing `native_mask_layers` executable ran `--test-threads=1 --nocapture` and passed **2/2** at each setting. It compared **56,007 exact RGB samples** for the stored form and raster reuse chain and **13,780** samples with a maximum absolute error of **1.79e-7** for GPU circle coverage through exposure.
- Before and after the full app suite, SHA-256 matched on all **264** files in the two worktree corpus directories and the external corpus. Synthetic tests checked their generated source images independently. The staged bridge SHA-256 remained `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.
- All Cargo commands used `CARGO_BUILD_JOBS=4` and offline mode. The successful suite used `CARGO_PROFILE_DEV_DEBUG=0`, `_LINK_=/DEBUG:NONE`, `QT_QPA_PLATFORM=offscreen`, `LX_THREADS=8` and an `LX_DATA` directory under `target/p615/`. The first build ran out of disk space while producing the generated Slint file and the `lx-libraw` archive. Retrying after space became available succeeded. Logs and manifests are under `target/p615/`.

### Remaining

- **Basic beyond exposure, Mixer and local white balance.** The public native GpuPipe mask API in this checkout accepts exposure instances at the post-flip RAW checkpoint. It needs P7-05's per-instance mask bindings for the Basic stages, Mixer and the native local WB checkpoint before Develop can attach each layer's coverage there.
- **Curve and Live-wheel grading.** Their existing global GPU stages need per-instance parameters and mask bindings before a layer can share its mask with either stage.
- **Local denoise and local contrast.** These need public masked native instances with the input ROI and stage-specific mask registration. The app does not expose these controls in a layer yet.
- **General live masking.** The accelerated path covers exposure and a trailing unrefined additive brush. Refining a changing brush, changing other mask components or an earlier brush consumed by raster reuse can still require CPU coverage work. Local sharpening combinations, the software presenter, masked Loupe and export need a resident native checkpoint to meet the same transfer and frame-time goals. Cold initialization also exceeds 150 ms on the measured fixture.
- **Oracle and OpenCL qualification.** The preview compositor runs after global Develop in linear Rec.2020. It needs the native stage route and a matching shipped darktable 5.6.2 fixture before the full layer chain can be compared bitwise or timed against darktable's OpenCL route. The synthetic GPU twin and existing native exposure tests cover their respective checkpoints.

## Proposed STATUS row

P6-15 · Masks panel · Partial. Develop supports local exposure and sharpening, drawn and AI masks, range masks, overlays, raster reuse and history. Shared-GPU Fit supports live exposure and brush painting. The 500-edit catalogue reopen meets the 20 ms gate. The remaining local adjustments and native mask integration are open.

## Proposed README text

Develop’s Masks panel applies exposure and sharpening to selected areas of a photo. Build a mask from drawn shapes, tonal and colour ranges, details, or local AI selections. Combine components and inspect their coverage on the photo. Shared-GPU Fit previews update as you drag exposure or paint a brush stroke. Layer edits are saved with the photo’s catalogue history.
