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

## Part 2 — Library rating undo

The four-star rating could fail while the Library thumbnail worker saved a colour signature. The culling transaction read the previous rating before acquiring SQLite's writer lock. In WAL mode, a thumbnail commit in that interval invalidated the reader's snapshot, so SQLite rejected the rating write. Undo then reversed the last successful change, from zero to five stars. The catalogue and culling history are scoped to each fixture. The failing write occurred between two connections to that fixture's catalogue.

`Culler::execute_batch` now starts an immediate transaction so SQLite can apply the catalogue's existing busy timeout while acquiring the writer lock, before reading the decision that Undo must restore. The app's menu test now asserts that four stars were applied before it checks that Undo restores five stars.

- The pre-fix menu executable failed at the original Undo assertion in 4 of 15 isolated process runs. The failed catalogues had returned to zero stars. With the new four-star assertion and the original app code, the fourth isolated run reported `database is locked` before Undo. A two-connection SQLite reproduction returned `SQLITE_BUSY_SNAPSHOT` (517) when the thumbnail write committed between the decision read and rating write. An immediate transaction acquired the writer slot before the read and applied the rating.
- The redirected pre-fix full serial suite passed 82 tests across 30 Cargo targets, with 17 existing ignored tests. All seven source hashes matched.
- The default Cargo target returned `Access is denied` at `C:\Dev\LUMINEXIS-sharpenui\luminexis\target\release\.cargo-build-lock`. Cargo was redirected to `target/p614-part2/build`. The test binaries ran offscreen with `CARGO_BUILD_JOBS=4` and `LX_THREADS=8`.

### Part 2 verification

```powershell
cargo test --offline --release --manifest-path luminexis/Cargo.toml --target-dir target/p614-part2/build --no-fail-fast -p lx-app -- --test-threads=1
```

Three consecutive post-fix runs exited successfully. Each used a fresh `LX_DATA` under `target/p614-part2` and reported 82 passed, 0 failed and 17 pre-existing ignored tests across 30 Cargo targets. The menu regression passed in all three runs. Seven source SHA-256 hashes matched before and after each run. Logs and hash manifests are in `target/p614-part2/fixed-1*`, `fixed-2*` and `fixed-3*`. No command hit the hang limit.

### Part 2 speed

The full-suite sharpening integration test repeated the offscreen Leica M10 measurements on the RTX 4090. Times are in milliseconds. Warm Fit statistics use 20 drags per run, with one timing per run for each other interaction. The resident engine and darktable comparison is in the Part 1 speed table above.

| Offscreen interaction | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| First Fit Amount adjustment | 850.34 | 918.01 | 898.68 |
| Warm Fit Amount drag, median / p95 | 3.32 / 5.04 | 4.44 / 5.41 | 4.62 / 6.34 |
| Amount Alt, Fit and Loupe | 43.23 | 42.37 | 131.62 |
| Radius Alt, Fit and Loupe | 43.54 | 44.71 | 53.25 |
| Detail Alt, Fit and Loupe | 61.49 | 59.39 | 51.63 |
| Masking Alt, Fit and Loupe | 13.03 | 20.93 | 30.29 |

The three-run serial suite gate is complete. Local masks, first-use Fit latency and the geometry-registered Scharr plane remain blocked by the dependencies listed above.

## Proposed STATUS row

| P6-14 | Develop capture sharpening | Amount, Radius, Detail and Masking in the Detail card, with GPU Fit and 100% Loupe previews, catalogue history and export. Library rating changes remain undoable during thumbnail generation. Local layers await the masks panel. |

## Proposed README text

Develop’s Detail card offers Amount, Radius, Detail and Masking for capture sharpening. Hold Alt while dragging to see the luminance, edge detail or mask on the photograph. Toggle the 100% Loupe with Shift+Z to see the same preview at pixel scale. Sharpening is saved with the edit, supports undo and redo, and carries through to export.
