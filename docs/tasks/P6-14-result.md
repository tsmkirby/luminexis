# P6-14 Develop sharpening

Develop’s reorderable Detail card now includes Amount, Radius, Detail and Masking with live drag, numeric entry, keyboard adjustment and double-click reset. The card reports the adjusted controls. The default values are 0, 1 px, 25 and 55, shared by the editor and engine in `lx_core::PENDING_REVIEW_SHARPENING_DEFAULTS` pending owner review.

The canonical values travel with each edit snapshot and restore through undo, redo, history selection and reopening the catalogue. Older edits receive the shared defaults. The render snapshot carries the temporary Alt selection. Alt shows luminance, Radius response, Detail response or edge coverage on both the photograph and the 100% Loupe, using the last photograph position when the pointer moves onto the slider. The existing Alt-tap rule still owns system-menu activation.

The GPU replays the merged P4-95 sharpening stage on cached, display-linear Rec.2020 pixels. Fit uses the ratio of fitted pixels to full-resolution pixels. The Loupe renders at scale 1 and samples a resident display texture. Export uses the same capture sharpening controls at scale 1 before grading, resizing, profile conversion and optional output sharpening. The upstream Develop and Export renders still come through their existing app routes. Panel order affects presentation.

## Verification

- All Cargo runs used `--offline --release` and `CARGO_BUILD_JOBS=4`. UI tests used the existing offscreen harnesses.
- `LX_THREADS=8 cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --nocapture`. The final full run passed 82 tests with 17 pre-existing ignored tests. The sharpening integration test covered four sliders, the four distinct Fit and Loupe previews, Alt during a pointer grab, one history node per drag, undo and redo, reopening the saved catalogue, and export ignoring the preview selection. Six corpus SHA-256 hashes matched before and after. An earlier full run hit an intermittent Library rating-undo assertion in the menu test. That test passed in the final run.
- `cargo test --offline --release --target-dir target/p614-oracle --manifest-path ports/lx-op-sharpen/Cargo.toml -- --nocapture` at `LX_THREADS=1` and `8`. Nine tests passed at each worker count. All 36 cases from the shipped darktable 5.6.2 fixture set reported maximum ULP zero. The GreyCard checksum and worker-invariance test passed. All 108 oracle fixture SHA-256 hashes matched before and after.
- `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test sharpening_twin -- --nocapture` at `LX_THREADS=1` and `8`. Six tests passed at each worker count. All 60 Lab CPU/GPU comparisons at each count had maximum error zero. The registered mask hash and original `1e-5` tolerance passed.
- `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib mapped_sharpening_matches_rec2020_cpu_export_stage -- --nocapture` at `LX_THREADS=1` and `8`. One test passed at each worker count. The mapped RGB output and four previews matched the CPU stage at Fit and full scale, with maximum absolute error `1.66893e-6` over ten comparisons at each count.
- `LX_SHARPEN_REVIEW=bench/work/sharpen-panel-review` enables eight 1920 × 1080 Leica M10 captures in the ignored review directory. For each slider there is a colour frame and a corresponding Alt frame with the 100% Loupe visible.

## Speed

Measurements use the Leica M10 corpus image, 1173 × 782 at Fit and 5976 × 3984 in the Loupe, with an RTX 4090 on Vulkan.

| Offscreen interaction | Samples | Input to completed presentation |
|---|---:|---:|
| Warm Fit Amount drag | 20 | 2.50 ms min, 3.17 ms median, 5.40 ms p95, 5.54 ms max |
| First Fit Amount adjustment | 1 | 1006.94 ms to first frame |
| Amount Alt, Fit and Loupe | 1 | 43.60 ms |
| Radius Alt, Fit and Loupe | 1 | 25.77 ms |
| Detail Alt, Fit and Loupe | 1 | 60.82 ms |
| Masking Alt, Fit and Loupe | 1 | 20.08 ms |

The warm Fit frames reused a single upstream upload. The app recorded zero display readback bytes on the shared GPU path.

`LX_THREADS=8 cargo run --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example sharpening_bench` measured resident stage medians on a synthetic 5976 × 3984 Lab frame. The shipped module medians are the Leica measurements from [P4-95](P4-95-result.md). The resident measurements exclude upstream rendering, transfers and UI presentation.

| Sharpening stage | Median |
|---|---:|
| Shipped darktable USM, CPU at eight workers | 233 ms |
| Shipped darktable USM, OpenCL on RTX 4090 | 57 ms |
| Resident native USM, Vulkan on RTX 4090 | 1.43 ms |
| Resident four-control stage, Detail 0 and Masking 0 | 3.15 ms |
| Resident four-control stage, Detail 50 and Masking 65 | 4.94 ms |
| Resident four-control stage, Detail 100 and Masking 0 | 4.34 ms |

## Remaining

- Local sharpening awaits the masks panel and layer compositor. The reusable `lx_semantic::sharpening::Values` group is the integration point for per-layer storage and the layer’s own edge weighting.
- First-use Fit latency depends on a full-resolution frame establishing the processing scale and on warming the GPU pipelines. The Fit checkpoint exposes the fitted dimensions. Until the Develop prefix can supply the full output dimensions up front, an unprepared image needs a full-resolution render on first use. This exceeds the 150 ms target on the measured Leica image.
- The active Develop graph consumes the sharpening engine’s stage-local Scharr response. A geometry-registered Scharr plane needs an upstream source and transport through crop and orientation.

## Proposed STATUS row

| P6-14 | Develop capture sharpening | Amount, Radius, Detail and Masking in the Detail card, with GPU Fit and 100% Loupe previews, catalogue history and export. Local layers await the masks panel. |

## Proposed README text

Develop’s Detail card offers Amount, Radius, Detail and Masking for capture sharpening. Hold Alt while dragging to see the luminance, edge detail or mask on the photograph. Toggle the 100% Loupe with Shift+Z to see the same preview at pixel scale. Sharpening is saved with the edit, supports undo and redo, and carries through to export.
