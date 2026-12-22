# P6-26 Mask groups, thumbnails and shortcuts

## Part 3

### Texture and Dehaze replay

- The first Texture difference occurred in the unblended Lab output. Both implementations received identical four-channel input at the first atrous instance on the 480 × 270 Fit ROI. The inherited-only instance differed in 22,616 lightness samples before the blend. The group and leaf had the same parameter bytes as their respective ungrouped Presence edits, including the Texture curve and mix. The test now asserts this for each Presence control and instance.
- The shipped `get_scales.isra.0` in `introspection_atrous.c.obj` computes the reciprocal of `logf` with `divss` and then multiplies by ln(2) with `mulss`. The port divided ln(2) directly by `logf`. The intermediate rounding changes four of the twelve lightness gains for the two curves at this scale. Restoring the shipped order matches every gain and all 2,592,000 unblended lanes across five captured atrous invocations.
- Darktable renders the drawn group on the module output ROI. The circle feather uses its scale-dependent raster grid in `circle.c`. The separate module feather radius is zero in these histories. The second Texture instance received bit-identical blend alpha from the first in the failing capture. In `pixelpipe_hb.c`, optional module tiling runs before the full-ROI blend. Atrous supplies the overlap in `tiling_callback`, and the wavelet kernel clamps image edges. The captured Fit replay used the whole ROI and matched before blend with the original padding and mask code.
- Darktable's Dehaze dark channel uses local minima, and the two candidate passes write to fixed halves of the statistics buffer. Its `_ambient_light` uses an OpenMP float sum for the selected RGB pixels. With eight darktable workers, the isolated Dehaze case differed from native in 31,585 lanes. At one worker it matched. The native port already uses a fixed scan order for quantile selection and the RGB sum. The strict test now starts the shipped CPU oracle in an isolated process with OpenMP limited to one worker while retaining the requested `LX_THREADS` for the native render.

### Verification

- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --lib grouped_presence_inherited_and_own_replays_in_darktable -- --test-threads=1 --nocapture` passed at each of `LX_THREADS=1` and `LX_THREADS=8`. Each run compared five 518,400-lane frames and found zero differing bit patterns. The inherited-only digest was `3de96985624cfadc90983a4ca1e01a013c77c0b7199900c6a9e18f3a971c58c0`. The inherited-plus-own digest was `6bcc132a48cb4b609ba387b9d7690e3e237f88f99f5d2788ee09dd95e181e5af`. Both digests matched across worker counts. The Texture, Clarity and Dehaze comparisons each had zero mismatches.
- `cargo test --offline --locked --manifest-path ports/lx-blend/Cargo.toml --no-fail-fast -- --test-threads=1 --nocapture` passed two tests. The same command with the Atrous and Haze Removal manifests passed one and two tests respectively, using the P5-34 shipped CPU captures.
- The Vulkan Presence twin compared 135,896 lanes with the shipped OpenCL captures. All 20,732 Atrous lanes matched exactly. The largest Haze Removal error was `5.9604645e-8` against the existing `1e-5` bound.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe --no-fail-fast -- --test-threads=1 --nocapture` exited successfully with three build jobs, six render workers and offscreen presentation. `lx-app` passed 105 tests with 17 existing ignores across 40 targets. `lx-pipe` passed 117 tests with 22 existing ignores across 25 targets. This run included the ungrouped Presence UI and export tests. The test logs are under `D:/Dev-temp/luminexis/P6-26/`.
- Before and after SHA-256 manifests agreed for all 191 corpus and runtime files, including the shared bridge and both copies of the shipped darktable core. The manifest SHA-256 was `7A5A9CA9A9637778C4C836872DBF86D6D644461EFA86374F3A0A83281EB0CEB0`. The installed and staged Atrous plugin SHA-256 values also matched.
- Removed private oracle builds, stage captures, review artifacts and stale test scratch. The redirected target finished at 15,175,601,346 bytes (14.13 GiB). The pre-existing worktree target was 671,818,431 bytes (0.63 GiB).

### Speed and remaining work

The grouped exposure speed table in Part 2 records the shipped CPU and OpenCL baselines and the native Vulkan timings. Grouped Presence uses the native CPU history path. A grouped Presence comparison against OpenCL needs per-instance GPU scheduling at the Presence module checkpoints. The existing OpenCL twin covers individual modules.

The six-worker RTX 4090 regression run measured 27.42 ms for the first grouped 1600 × 900 frame with a warm Bayer checkpoint and 49.55 ms median across five exposure edits through readback. Across seven frames and 40,320,000 lanes, the maximum CPU/GPU difference was `3.1590462e-6`.

Windows qualification uses the shipped darktable DLL. The Rust fix uses the existing portable path and adds no platform API or dependency. macOS and Metal qualification need a Mac build and device run. Grouped clipboard verification remains with the P6-19 integration.

## Part 2

### Implementation

- Resolved both source conflicts in the working tree. The native renderer uses the edit applier and builds temporary render history. It walks the mask tree in parent-first order, omits disabled and empty coverage, and adds Texture, Clarity and Dehaze instances for each adjusted group or leaf. An ancestor instance uses the group union and a leaf instance uses that leaf's coverage. Both persist through the existing edit state and render through the same native history path.
- Develop's native Vulkan renderer schedules supported grouped exposure in the Bayer graph at the exposure checkpoint. The device rasterizes circle, ellipse and path forms and combines their nested coverage with union, subtraction, inversion and opacity. It then blends exposure instances in history order. Develop compiles the mask pipelines during startup and retains coverage and camera RGB at the current Fit registration so exposure drags can reuse both. Mask decoding and shape geometry preparation run on the host, with coverage and pixel operations on the device.
- Develop exposes the native Vulkan renderer through `LX_PIPELINE=native-vulkan`. Bridge is the default renderer. The offscreen harness uses `LX_TEST_RENDER_ENGINE=native-vulkan` for the same worker route.
- P6-19 copy/paste integration is deferred. The source resolutions are available for the integrator to record when finishing the merge.

### Verification

- The full run used `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app -p lx-pipe --no-fail-fast -- --test-threads=1 --nocapture` with four build jobs and six render workers. `lx-app` reported 104 passed, one failed, and 17 existing ignores across 40 targets. The sole failure was the new grouped Presence oracle. The existing Presence and edit-sync integration tests passed. `lx-pipe` reported 117 passed and 22 existing ignores across 25 targets, including a pass for the shipped OpenCL Presence twins. The full run preceded the startup warmup and camera checkpoint seeding. After those changes, `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --lib --test mask_groups --no-fail-fast -- group --test-threads=1 --nocapture` reported six passes and the same strict Presence failure.
- The three-level exposure history remains bit-exact against the shipped darktable DLL at 640 × 360 Fit and 1984 × 1116 full size at one and eight workers. The comparison covers 921,600 and 8,856,576 lanes per run.
- The final integrated Vulkan comparison covered 40,320,000 lanes across seven 1600 × 900 frames on the RTX 4090. This included six exposure values and an inverted group with an ellipse and a subtract path. The worst absolute error was `3.1590462e-6`, within the existing `1e-5` bound. One mosaic upload covered the baseline and all seven edited frames. The offscreen Develop test also asserted GPU rendering on the committed Fit and all five drag frames.
- Ran `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --lib grouped_presence_inherited_and_own_replays_in_darktable -- --test-threads=1 --nocapture` separately at one and eight workers. The strict replay exercised inherited-only and inherited-plus-own histories and isolated each operator on the same 518,400-lane Fit grid. Clarity matched bit for bit at both worker counts. Texture differed in 3,694 lanes at each count. Dehaze matched at one worker and differed in 31,585 lanes at eight. The combined native hashes were identical at one and eight workers. The shipped oracle's combined hashes changed with its worker count.
- `cargo test --offline --locked --manifest-path ports/lx-blend/Cargo.toml --no-fail-fast -- --test-threads=1 --nocapture` passed both tests.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --test native_mask_layers --test color_mask_blend_twin --test presence_twin --no-fail-fast -- --test-threads=1 --nocapture` passed all four tests after the Vulkan warmup changes. The shipped OpenCL fixtures were provided through `P534_ORACLE_DIR` from the P5-34 oracle directory.
- The before and after SHA-256 manifests matched across 191 corpus and runtime files, including the shared bridge and both copies of the shipped darktable core. The manifest SHA-256 is `7A5A9CA9A9637778C4C836872DBF86D6D644461EFA86374F3A0A83281EB0CEB0`.

### Speed

All samples use the Panasonic LX7 at 1600 × 900, with a six-worker limit on the shared Windows machine. The direct Vulkan graph and both darktable rows use the same three-level, three-instance history. The offscreen Develop row uses a two-level group with one exposure instance.

| Renderer and timing boundary | First grouped Fit | Exposure drag median |
| --- | ---: | ---: |
| Shipped darktable CPU, preview render and live history edits | 105.56 ms | 187.68 ms |
| Shipped darktable OpenCL, RTX 4090, preview render and live history edits | 174.25 ms | 116.11 ms |
| Native Vulkan graph through linear output readback, with stock Bayer checkpoint warm | 20.63 ms | 36.09 ms |
| Native Vulkan Develop worker, including RGBA8 encoding | 99.52 ms | 84.50 ms |
| Develop offscreen callback through repaint | 1,190.91 ms | 164.64 ms |

The darktable rows use seven changed exposure values in an open preview. The native graph and Develop worker drag medians each use five changed values. The native route is faster at the render boundary on this fixture. Develop presentation also includes controller updates, instrument work and repaint.

The benchmark used the private adapter under `D:/Dev-temp/luminexis/P6-26/target/grouped-speed/`. The pinned core SHA-256 was `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The RTX 4090 handled all 344 OpenCL events successfully. The timing logs are `part2-oracle-cpu.log`, `part2-oracle-opencl.log` and `part2-final-group-6b.log` under the task scratch root.

### Remaining and blockers

- **Bit-exact grouped Presence, resolved in Part 3.** The largest residuals in Part 2 at one worker were `7.748604e-7` for inherited and `1.072884e-6` for stacked. At eight workers they were `2.689660e-6` and `3.837049e-6`.
- **GPU coverage scope.** The integrated graph qualifies drawn exposure on supported Bayer histories. Grouped Presence, local sharpening and other extended adjustments still need per-instance GPU scheduling at their module checkpoints. Capture sharpening, live grading, lens/rotation/crop registration and raster or refined groups still need integrated graph support. The current route retains the native CPU renderer for those cases.
- **Metal.** The new coverage and cache use wgpu and add no Windows-only dependency or API. The shipped oracle and Vulkan measurements used Windows. The macOS build and Metal device qualification remain pending.
- **Scratch cleanup.** The command policy rejected recursive PowerShell `Remove-Item`, including the literal path `D:/Dev-temp/luminexis/P6-26/target/grouped-speed`. The private benchmark runtime and stale `opencl-oracle`, `test-tmp` and `artifacts` directories remain. The final redirected target contains 15,570,024,356 bytes (14.50 GiB). The existing worktree target contains 671,818,431 bytes (0.63 GiB).

## Part 1

### Implemented

- Develop opens and closes Masks with Shift+W, View → Masks, the command bar, or the Masks pill. The pill shows Shift+W. Esc cancels drawing, then clears the active scope, then returns to global adjustments.
- Top-level New mask (Shift+M) and New group (Shift+G) have distinct icons. Add mask to this group (Shift+A) appears inside the selected group, with a hint about inherited adjustments. Components appear as indented rows beneath the selected mask.
- Move to group supports both masks and groups, including a move back to the top level. It excludes self-parenting and descendant targets. Ungroup reparents children. Catalogue storage keeps stable mask IDs and parent IDs. Create, move, adjust and ungroup each use one history action. Undo, redo and saved edit reload use the same hierarchy.
- Each group combines enabled child coverage by darktable ROI union. A group adjustment runs once on its union, including overlapping members. A child applies its own adjustments within its coverage after the corresponding ancestor operations. Supported drawn histories use nested darktable forms and duplicate native module instances in Fit and Export. Groups outside that mapping use the existing working-image compositor for exposure and sharpening. The shared-device exposure compositor schedules the same tree order.
- The thumbnail worker samples the photo and combined Fit mask planes, reusing rendered planes when available. It composites up to 64 × 64 pixels per row with a shared-device WGSL pass. Software offscreen uses the same samples. Hover uses the corresponding full Fit coverage and shows it on the photo.

### Verification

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

### Speed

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

### Remaining and blockers

- **General darktable replay.** GreyCard and AI raster sources, multi-add/intersect component algebra, Refine edge and coordinate registration through crop, lens and sensor rotation still need a representation and stage registration in the native history path. The current fallback compositor retains coverage and exposure/sharpening for those cases. Extended adjustments still require supported native coverage.
- **Native grouped GPU stages.** The grouped working-image exposure twin has GPU coverage. The native per-instance history path still uses CPU Fit for grouped drawn histories, and extended adjustments and sharpening have no grouped GPU qualification.
- **Copy/paste.** P6-19's edit clipboard and Masks/local layers selector are absent on this branch. The hierarchy is fully contained in the existing `SemanticState::mask_layers` snapshot, including stable parent and reuse IDs. The P6-19 category needs to pass that vector as a unit and verify cross-photo paste when its workflow lands.
- **Metal.** Thumbnails and the exposure twin use wgpu and add no platform dependency. The Windows run qualifies Vulkan. A Metal build and device run remain pending.

## Proposed STATUS row

P6-26 · Mask groups, thumbnails and shortcuts · Partial. Develop supports nested groups, inherited and own adjustments including Presence, move and ungroup, history and export, live thumbnails, and Shift+W. Grouped Texture, Clarity and Dehaze match the shipped single-worker darktable reference bit for bit at one and eight native workers. Native Vulkan renders grouped drawn exposure on supported Bayer histories. Broader GPU coverage and grouped clipboard verification remain open.

## Proposed README text

Press Shift+W in Develop to open Masks. Put masks into nested groups to share adjustments, including Texture, Clarity and Dehaze, across their combined coverage. Each mask can also have its own adjustments. Use Move to group to change inheritance, and hover a row to see its coverage on the photo. Group membership and adjustments are saved in the catalogue and used for export.
