# P6-26 Mask groups, thumbnails and shortcuts

## Implemented

- Develop opens and closes Masks with Shift+W, View → Masks, the command bar, or the Masks pill. The pill shows Shift+W. Esc cancels drawing, then clears the active scope, then returns to global adjustments.
- Top-level New mask (Shift+M) and New group (Shift+G) have distinct icons. Add mask to this group (Shift+A) appears inside the selected group, with a hint about inherited adjustments. Components appear as indented rows beneath the selected mask.
- Move to group supports both masks and groups, including a move back to the top level. It excludes self-parenting and descendant targets. Ungroup reparents children. Catalogue storage keeps stable mask IDs and parent IDs. Create, move, adjust and ungroup each use one history action. Undo, redo and saved edit reload use the same hierarchy.
- Each group combines enabled child coverage by darktable ROI union. A group adjustment runs once on its union, including overlapping members. A child applies its own adjustments within its coverage after the corresponding ancestor operations. Supported drawn histories use nested darktable forms and duplicate native module instances in Fit and Export. Groups outside that mapping use the existing working-image compositor for exposure and sharpening. The shared-device exposure compositor schedules the same tree order.
- The thumbnail worker samples the photo and combined Fit mask planes, reusing rendered planes when available. It composites up to 64 × 64 pixels per row with a shared-device WGSL pass. Software offscreen uses the same samples. Hover uses the corresponding full Fit coverage and shows it on the photo.

## Verification

The offscreen captures are `group-union.png` and `group-add-mask.png` in `D:\Dev-temp\luminexis\P6-26\review\`.

- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe --no-fail-fast -- --test-threads=1 --nocapture` ran with `CARGO_BUILD_JOBS=4`, `LX_THREADS=8`, an OpenMP thread limit of 8 and offscreen presentation. `lx-app` passed **98 tests** with **17 existing ignores** across 38 targets. `lx-pipe` passed **116 tests** with **22 existing ignores** across 24 targets. Both read-only mask tests passed, including `drawn_layer_adjustments_render_and_reopen`.
- `cargo test --offline --locked --manifest-path ports/lx-blend/Cargo.toml --no-fail-fast -- --test-threads=1 --nocapture` passed **2 tests**, with no failures or ignores.
- After the thumbnail-cache, form-name and control-test refinements, `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --lib --test mask_groups --no-fail-fast -- --test-threads=1 --nocapture group` passed **4 tests at each of 1 and 8 workers**. The Fit and full frame digests were identical between worker counts.
- On that same final tree, `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --test masks_panel --test masks_fit_gpu --no-fail-fast -- --test-threads=1 --nocapture` passed **2 tests** at eight workers.
- The before and after SHA-256 manifests matched for **191 distinct corpus and runtime paths**. This includes the staged bridge and the staged and S4 copies of `libdarktable.dll`.
- The app-generated three-level exposure history replayed on the staged darktable 5.6.2 DLL. The CPU comparison covered **921,600 float lanes** at Fit and **8,856,576 lanes** at full size. The first child of each native group initializes the destination, following darktable's group creation in `src/libs/masks.c`. Earlier trials using union for the first child produced non-repeatable darktable Fit frames.
- The private S4 probe at `D:\Dev-temp\luminexis\P6-26\group-opencl.py` replayed the generated XMP with eight workers. The staged and S4 core DLL SHA-256 values matched (`ca14aa1f…ea456`). The shipped CPU and native probe hashes also matched at 1600 × 900 Fit and full size. The native command-line probe needed an 8 MiB stack reserve on this debug build, set with `editbin /STACK:8388608` on a private executable copy. The OpenCL run recorded 86 successful events on the RTX 4090.
- The shared-device exposure twin compared **245,760 float lanes** across four membership states on the RTX 4090. The maximum absolute error was **1.7881393e-7** against the CPU compositor, within the existing `1e-5` bound.
- The offscreen tests exercise scope and creation shortcuts, menu and command-bar dispatch, three-level nesting, moves, rendering inside and outside the masks, catalogue history, PNG export and both thumbnail presenters.
- Removed the private oracle build and runtime copy, diagnostic executable, test scratch and transient caches. The final redirected `D:\Dev-temp\luminexis\P6-26\target\` is **8.28 GiB**. The existing workspace `target\` is **0.63 GiB**. Test and timing logs are in `D:\Dev-temp\luminexis\P6-26\`.

## Speed

Measurements use the existing debug test profile and shared Windows machine.

| Panasonic LX7 grouped exposure | darktable CPU, 1 worker | Native CPU, 1 worker | darktable CPU, 8-worker limit | Native CPU, 8 workers |
| --- | ---: | ---: | ---: | ---: |
| Fit at 640 × 360 | 180.47 ms | 7,052.44 ms | 75.41 ms | 1,093.93 ms |
| Full at 1984 × 1116 | 710.25 ms | 6,145.21 ms | 355.05 ms | 1,382.67 ms |

These are single render samples from the bit-comparison test. Native grouped replay missed the speed target even against the CPU baseline. The native path rebuilds the RAW prefix for each grouped render.

| Private S4 probe, eight workers | darktable CPU | darktable OpenCL, RTX 4090 | Native CPU |
| --- | ---: | ---: | ---: |
| Fit at 1600 × 900 | 174.85 ms | 136.46 ms | 1,975.59 ms |
| Full at 1984 × 1116 | 406.66 ms | 300.33 ms | 1,651.91 ms |

The OpenCL rows are speed references. CPU parity uses the shipped CPU path.

The 280 × 176 software UI fixture took **60.50 ms** from a settled frame through one grouped exposure edit at eight workers. The 840 × 500 shared-GPU fixture took **433.97 ms** from mask inversion through a captured frame with updated thumbnails. The latter includes the Develop render, overlays, instrument refresh, Slint repaint and final readback.

## Remaining and blockers

- **General darktable replay.** GreyCard and AI raster sources, multi-add/intersect component algebra, Refine edge and coordinate registration through crop, lens and sensor rotation still need a representation and stage registration in the native history path. The current fallback compositor retains coverage and exposure/sharpening for those cases. Extended adjustments still require supported native coverage.
- **Native grouped GPU stages.** The grouped working-image exposure twin has GPU coverage. The native per-instance history path still uses CPU Fit for grouped drawn histories, and extended adjustments and sharpening have no grouped GPU qualification.
- **Copy/paste.** P6-19's edit clipboard and Masks/local layers selector are absent on this branch. The hierarchy is fully contained in the existing `SemanticState::mask_layers` snapshot, including stable parent and reuse IDs. The P6-19 category needs to pass that vector as a unit and verify cross-photo paste when its workflow lands.
- **Metal.** Thumbnails and the exposure twin use wgpu and add no platform dependency. The Windows run qualifies Vulkan. A Metal build and device run remain pending.

## Proposed STATUS row

P6-26 · Mask groups, thumbnails and shortcuts · Partial. Develop supports nested groups, inherited and own adjustments, move and ungroup, history and export, live thumbnails, and Shift+W. Supported drawn masks compile to darktable group forms and masked instances. General darktable replay, grouped native GPU rendering and P6-19 clipboard verification remain open.

## Proposed README text

Press Shift+W in Develop to open Masks. Put masks into nested groups to share adjustments across their combined coverage. Each mask can also have its own adjustments. Use Move to group to change inheritance, and hover a row to see its coverage on the photo. Group membership and adjustments are saved in the catalogue and used for export.
