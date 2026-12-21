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

## Proposed STATUS row

P6-15 · Masks panel · Partial. Develop layers, drawn and AI components, range masks, overlays, raster reuse, history, exposure and sharpening are in the app. Native stage integration and live timing qualification remain open.

## Proposed README text

Develop’s Masks panel applies exposure and sharpening to selected areas of a photo. Build a mask from drawn shapes, tonal and colour ranges, details, or local AI selections, then combine components and inspect their coverage on the photo. Layer edits are saved with the photo’s catalogue history.
