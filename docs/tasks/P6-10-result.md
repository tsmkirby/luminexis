# P6-10 · Color workspace

## Implementation

- The **Color** tab opens from Develop, Library, or Export. The Analysis view shows the current edit, a full-size hue/chroma wheel, dominant hue swatches, and six relationship scores in a single row. Selecting a relationship changes the wheel sectors and the solved advice. The existing verified Apply action creates a normal Develop history step.
- Reference compares the current edit with a file path, an ancestor of the current history node, or a frame selected in Series. Both sides show the rendered photo, dominant hue swatches, and fit scores. The differences report chromatic coverage, OKLab chroma, and hue-channel coverage. Comparing preserves the current edit.
- Series reads the Library’s existing Color Constellation OKLab signatures for the capture session, in capture order. Choose an indexed anchor, page through the shoot, compare a member, or return to its Color Constellation. Indexed distance measures differences in mean OKLab, including lightness, and can reflect the scene or lighting.
- The interactive wheel draws to a device-scale texture on the app’s shared wgpu device. The software offscreen path draws at device scale. Both consume the same ordered ChromaScope cloud, samples and fitted sector angles. Reference reuses the existing in-memory render service at full Fit bounds. No new bridge API or dependency is used.

## ChromaScope features left out

- Standalone Overview reports, duplicate vectorscope and hue/chroma diagnostics, and separate cast and skin warning screens overlap Develop instruments or would repeat the same measurements in both workspaces. The existing skin guard still participates in solved advice.
- White-balance trials, export-folder coaching, editor-agnostic recipes, and drag-to-try grading controls belong in Develop, where edits and versions already live.
- Reference moodboards and automated matching are separate ChromaScope Match features. This workspace supports manual matching from side-by-side measurements. It keeps ChromaScope Reference’s comparison-only behavior.
- The imported Library session and its Constellation signatures replace the standalone folder scan, full-series hue river, and downloadable recipe sheet.
- Looks, 3D color space, shareable color cards, and a second command palette are outside the three Color views.

## Verification

The offscreen integration test covers opening the tab at its measured hit target, six fits, palette, advice and Apply, file and history references, stale reference clearing, shoot anchors and paging, and the link back to Constellation. It exercises the app?s shared Vulkan device through offscreen Slint without a native window.

- `cargo test --offline --manifest-path luminexis/Cargo.toml --release -p lx-app -p lx-chroma --no-fail-fast -- --test-threads=1` passed 79 app tests and 14 ChromaScope tests, with zero failures. The 17 app and three ChromaScope tests already marked ignored retained their existing settings. [Final suite log](../../target/p610/color-final-full.log)
- `cargo test --offline --manifest-path luminexis/Cargo.toml --release -p lx-app --test color_workspace -- --test-threads=1 --nocapture` passed the Color interaction test at `LX_THREADS=8` and `LX_THREADS=1` on the RTX 4090. The four final 1920 by 1080 PNGs matched byte for byte between worker settings, including the six score readouts, verified advice, reference deltas, and indexed series rows. [Eight workers](../../target/p610/color-review.log) · [One worker](../../target/p610/color-1.log)
- The runs used `CARGO_BUILD_JOBS=4` with build and temporary directories in `target/p610`. SHA-256 matched for the seven checked corpus inputs, including the D750 staged alias, and both staged runtime DLL paths. The Color test also checked all 180 generated JPEG inputs.
- The Color workspace reuses the existing Rust analyzer and native advice solver. The ChromaScope Python oracle tests ran as part of the suite with their existing thresholds and existing fixture set. No timed command exceeded ten minutes. The new WGSL draws the wheel using the CPU analysis results. Darktable has no equivalent Color workspace for a UI speed or pixel comparison.

Review images are 1920 by 1080 offscreen captures. [Analysis](../../bench/work/colorws-review/01-analysis.png) · [Reference](../../bench/work/colorws-review/02-reference.png) · [Earlier edit](../../bench/work/colorws-review/03-earlier-edit.png) · [Series](../../bench/work/colorws-review/04-series.png)

## Speed

Release build on an RTX 4090 with Vulkan. Each figure is one observed run. Wheel time covers viewport preparation and submission. Reference time runs from selection until both measurements are visible.

| Operation | 1 worker | 8 workers |
|---|---:|---:|
| Cold 560 px wheel, including pipeline creation | 26.05 ms | 34.88 ms |
| Change relationship, resident viewport | 0.19 ms | 0.22 ms |
| D750 wheel submission after its analysis becomes available | 0.31 ms | 0.55 ms |
| Current D750 Color presentation model | 0.17 ms | 0.45 ms |
| File reference, 256 by 170 test source | 84.47 ms | 72.26 ms |
| Earlier edit, 256 by 170 test source | 72.34 ms | 70.00 ms |
| Read 15 indexed shoot signatures and change anchor | 0.102 ms | 0.075 ms |

## Remaining items

- Gallery-wide analysis of rendered edits is limited by the Library index schema, which stores one mean OKLab signature per indexed photo. Selecting a pair runs its full-Fit reference comparison.
- Reference input uses a file path, history picker, or Series selection. The app has no shared image-file picker.
- The comparison uses each image’s own subject and lighting. No mixed-scene grade similarity or automatic match is inferred.

## Proposed STATUS row

| P6-10 | Color workspace | Hue/chroma wheel, six relationship scores and verified advice, reference and edit-history comparisons, and shoot consistency linked to Color Constellation. |

## Proposed README text

Open **Color** to inspect the current edit’s color cloud and palette, compare six color relationships, and review a verified grading suggestion. Compare your edit with a reference photo or an earlier version without changing it. In **Series**, use the Library’s Color Constellation signatures to compare photos from the same shoot and choose a frame as a reference.
