# P8-86a — Straighten and perspective

**2026-12-28 · Round 3 · Integrated, CPU Fit Angle and validation gaps remain.** On the D850 at 2880×1620, median Angle took 62.14 ms at Fit and 45.33 ms at 100% on the CPU. Offscreen Vulkan medians were 9.97 and 5.68 ms. These are document render measurements. An unsandboxed acceptance run is still needed.

## Round 3 changes

- The catalogue stores spatial masks in the uncropped, camera-oriented plane. The panel converts positions at input, including object prompts. AI inference runs on the unframed image. Native forms use camera orientation, lens registration and original dimensions for lengths. Render-time copies transform circles, ellipses, paths, brush strokes, radial gradients and linear gradient normals. A nonuniform crop needs the original brush metric. That case, rotated radial shapes and AI maps use sampled coverage. Range masks still read the displayed image. No migration of prior experimental edits.
- Fit overlays and component hover use the same projection as thumbnails and local adjustments. The touch exposure gesture uses a relative vertical displacement, with no photo position to transform. This panel exposes no separate spatial handle model beyond the drawing pointer and overlay.
- In Develop, a transient preview flag distinguishes drag pixels in stage and image caches. At Fit the full camera image uses a scale rounded up to powers of 1.04, capped at unity and 10 MP. Larger requests fall back to the exact plan. The sampler uses separate input and output scales. A committed slider value forces a fresh exact render even when identical to the last live value. Thumbnails and exports omit the flag.
- At unity a containing pre-warp plane can survive a destination change. New requests add two demosaic tiles on each side, clipped to the sensor, with a 12 MP limit on padded requests. Changing the destination invalidates downstream results. Live 100% work keeps a stable size and 32-pixel origin alignment with capture support. It publishes the visible area plus rounding allowance. Pan and Loupe retain their usual margins. The controller and worker now allow eligible warped detail requests through to the existing window renderer.
- GPU replay binds the retained plane directly when no intervening operation needs a writable copy. The retained copy uses exact capacity so oversized scratch is not repeatedly copied. CPU replay recycles warp and stock storage. The shortcut excludes active masks, Presence and several other upstream corrections.
- Straighten with perspective reverses the panel orientation and the current homography at both endpoints. It solves the nearest axis with up to seven slope updates using the committed homography. Solved angles retain sub-tenth precision. Slider input still steps in tenths and the ±45° limit remains.
- At canvas widths of at least 700 logical pixels Crop reserves 304 pixels on the right. Fit requests physical dimensions from that smaller viewport and leaves clearance above and below. Done restores the standard Fit. Smaller canvases keep the overlay. Perspective uses Disclosure, Keep inside photo uses CheckLine, paired actions have equal widths and centred labels, and the sliders support Escape cancellation.
- No new platform-specific dependency, runtime bridge or shared DLL change. All app tests used offscreen platforms.

## Earlier integration

- Geometry uses degrees and signed slider values. Neutral old snapshots default to zero with Keep inside photo on. Copy and sync have five additional independent entries, appended to preserve previous selection indices. The existing geometry comparison, versioning, saved edits, history and edited-thumbnail route consume the expanded edit. Default Paste Previous still excludes geometry.
- Angle is limited to ±45° in tenths. The vertical and horizontal endpoints are ±0.46, shear ±0.20. With shear held at 0.20, testing the two signs of each control at the two angle endpoints over 81 aspect ratios from 1:3 through 3:1 kept all four corner depths positive. The exploratory sweep failed at 0.47. The app uses focal length times the EXIF crop factor when available, otherwise the generic 28 mm model.
- The plan computes output size forward and inverts crop, orientation and ashift to request the input, including interpolation support and demosaic alignment. Fit resizes camera RGB before the bicubic warp. Export requests a full-scale warp before final resize. Flip permutes pixels and crop contributes an offset. When the inverse horizon crosses a destination rectangle, the planner conservatively requests the source at that scale. A requested warped float plane over 4 GiB returns an error to avoid unbounded allocations near the horizon.
- CPU and WGSL use the same committed matrix and mirror taps. The shader corrects reciprocal rounding with an FMA residual, uses the image pool and is prewarmed. It introduces no image readback. Native presentation retains the usual deferred sampling path. Geometry changes invalidate downstream hashes. The regular CPU strip path keeps both the corrected camera image and its transformed result. The GPU reuses the grouped camera plane for matching input ROIs. Full-footprint Bayer Fit keeps the sensor edge stable and can reuse unscaled camera RGB as scale changes.
- Automatic cropping uses the ported simplex fitter with the selected aspect. Manual crops keep their requested centre and size when feasible. The fitter projects the centre onto the valid region and shrinks uniformly only if necessary, after applying any aspect lock. The effective crop is render-only. Opening the panel shows the whole transformed image with the effective crop and grid.
- Picker registration inverts crop, orientation and warp before lens correction. Mask pointer positions return to the original oriented plane. Render-only coverage projects vectors and AI rasters through the warp. Luminance and colour ranges read transformed pixels. Native mask history also has an ashift stage. Light, WB and Mixer Auto use visible samples. The Mixer packs the same valid indices from every proposal after neighbourhood filtering.
- The panel uses the existing slider and history mechanisms. Straighten accepts a single line, chooses the nearer axis and accounts for reflection. Escape cancels. The panel is height-bounded by its contents and repositioned vertically on short canvases.
- No bridge dependency or new OS-specific app dependency was added. Apple Silicon uses the scalar CPU fallback. Metal, NEON and the macOS UI remain unverified.

## Standalone oracle evidence from round 1

Used the 5.6.2 `libashift.dll` with SHA-256 `473e9cbad99ff03626f1429525561d16f65a42bfcca51fc33a548ca328b5cc5b`. The source and build came from the main checkout. No shared runtime was rebuilt. In round 1 all imagery was generated in memory from deterministic patterns. No corpus or original photo was opened, so no original-file hash comparisons were needed. No desktop windows were opened.

From the repository root, using the UCRT64 Python executable and a fresh output directory under the redirected target, then from `ports/lx-op-ashift` for Cargo:

```text
python.exe -B tools/p623_ashift_oracle.py <s4_dt_build> <capture> --corners
python.exe -B tools/p623_ashift_oracle.py <s4_dt_build> <capture> --fit-only
cargo run --offline --release --example warp_oracle -- <capture>
cargo test --offline --release
cargo test --offline --release --lib
cargo clippy --offline --release --all-targets --no-deps
cargo rustc --offline --release --lib -- --emit=asm=<target>/warp.s -C codegen-units=1
```

- DLL results were byte-identical at 1 and 8 workers for 96 render pairs and 7 existing fit traces. Only the crop trace was used for the new Rust fit comparison.
- With `LX_THREADS=1` and `8` in separate processes, the Rust replay passed **96/96 per worker count** before and after SIMD. Enabled flags, committed words and full and required ROIs matched. Inputs included 81×63 landscape, a 0.625-scale offset tile, 63×81 portrait, neutral, invalid crop, individual corrections, specific lens parameters and all sign combinations of 45°, 0.32 vertical and horizontal shifts and 0.15 shear. Those extrema are test candidates, not a shipped slider mapping.

| Comparison | Worst absolute error at both worker counts |
| --- | ---: |
| Forward points | 0.000015258789 px |
| Inverse points | 0.000015258789 px |
| Linear RGBA | 0, zero differing words |
| Clipped mask | 0.000000238419 |
| Largest-area crop edges, 192×144 | 0.000000142 or less |
| Original-aspect crop edges, 192×144 | 0 at fixture precision |

The round 1 library suite passed **7/7 at each worker count**. One new timing benchmark is ignored by default. The tests include a small portrait pixel fixture, bypass and short buffers, AVX2 versus scalar including NaN and signed zero, and mask correspondence. All 16 extremes on 8257×5505, 5505×8257 and 6001×6001 kept positive forward depth and round-tripped 25 points each within 0.01 px. The crop sweep found **0 empty samples in 3,529,797** across 90 crops, two orientations, nine angles and five aspects with fixed nonzero shifts and shear. The strip test compared 17-row outputs with a whole render using the same source buffer. Round 2 adds independent window checks. Rustfmt passed. Clippy reported an existing constant chunk size suggestion in `simplex.rs`.

## Round 2 verification

All Cargo commands used `--offline --release`. App runs used software headless windows or the offscreen shared Vulkan device. No desktop or darktable window was launched.

| Command or test | Result |
| --- | --- |
| `cargo test -p lx-semantic` | 69 passed across five suites, including older snapshots, transfer and engine controls |
| `cargo test --lib` in the ashift port | 8/8 at both 1 and 8 workers, including depth and manual crop checks |
| `cargo test -p lx-pipe --lib ashift_routes -- --nocapture --test-threads=1` | 4/4 with `LX_THREADS=1` and 4/4 with `LX_THREADS=8` |
| `cargo test -p lx-app --no-run` | All test targets built during integration. Final incremental builds covered the library and panel test |
| `cargo test -p lx-app --lib ashift_jpeg` | Generated 385×289 JPEG. All 24 combinations of three angles, four turns and two mirror states passed square crop, nonempty pixels, drawn circle and AI raster registration checks |
| `cargo test -p lx-app --lib ashift_photo -- --ignored --nocapture` | Passed on D750 (5559×3306) and X-T5 (7134×4223). Whole vs CPU window and Loupe 0. Whole vs GPU window ≤ 0.000001371, GPU Loupe ≤ 0.000001729. Both GPU Loupe cases returned a texture |
| `cargo test -p lx-app --test ashift_panel` | 1/1 at both scales. Pointer clicks and line drag, Escape, Perspective, undo, redo, saved linear pixels after reopen and Reset geometry |
| `cargo test -p lx-app --test crop_geometry` | Existing offscreen crop handles, orientation, grid, reopen and PNG export passed. CPU path forced |
| `cargo test -p lx-pipe --lib geometry_orientation_matches_sequential` | 1/1. All camera orientations, mirrors and quarter-turns |

The three existing Auto WB unit tests and both Mixer release tests passed. These regression checks do not independently validate Auto selections with perspective. The initial Loupe harness reused a mosaic between different devices and triggered a validation error. Using one shared device for the cached mosaic and both GPU calls fixed the harness. Neither final photo run logged a GPU fault.

Synthetic inputs cover Bayer, X-Trans and decoded RGB, odd Fit bounds, a changed rotation with a warm cache, independent edge and interior windows, whole render, flip plus crop, lens profile, GPU bands, Lab half-size output converted to working linear RGB, neutral bypass and extreme settings. The largest measured synthetic pipeline difference was 0.0000014901161 linear. CPU windows matched whole-render slices exactly. The independent plugin captures are synthetic. Real RAW checks compare app routes with each other.

The D750 and X-T5 512×384 crops at 100% showed no obvious stair-stepping or seams on circular edges or diagonal roof tiles. This visual check does not quantify sharpness or locate every export band boundary. The panel captures use `LX_PANEL_SHOTS` at 1920×1080 and 1280×720 logical at 1.5×. Both produce 1920×1080 screenshots. The round 2 panel overlapped the right side. Round 3 replaces that layout.

File safety was checked with SHA-256 for D750, D850 and X-T5. The first semantic run used the suite's metadata guards without a fresh SHA-256 beforehand. The post-run D750 hash matched the documented baseline and the repeated suite had matching before/after hashes. The other measured source runs used hash guards. No original or shared bridge was written.

## Earlier speed and memory

In `ports/lx-op-ashift`, `cargo test --test drag -- --ignored --nocapture` exercises just the sampler on reusable synthetic 45 MP buffers. The 32-worker run used 300 samples, the one-worker run used 9 with `LX_ASHIFT_STEPS=9`. The final crop sizes vary with the sample sequence.

| Median ms | Fit Angle | Fit Vertical | 100% Angle | 100% Vertical |
| --- | ---: | ---: | ---: | ---: |
| CPU, 1 worker | 32.70 | 52.31 | 57.12 | 73.70 |
| CPU, 32 workers | 4.42 | 4.63 | 6.90 | 6.85 |

The isolated input and output buffers total 137,635,200 bytes at Fit and 801,705,984 bytes for a 2880×1620 window. These are buffer sizes, not process peaks.

Set `LX_ASHIFT_PHOTO` to the D850 NEF and run `cargo test -p lx-app --lib ashift_drag_benchmark -- --ignored --nocapture`. The benchmark separates CPU and GPU into child processes. Set `LX_ASHIFT_CPU_ONLY` or `LX_ASHIFT_GPU_ONLY` for one backend. It measures the document frame or detail path at 2880×1620, waiting for the device on GPU. It excludes pointer scheduling and desktop presentation. Each median uses 39 timed changes after a warm-up. Open Angle measures the uncropped panel preview. The other edits use Keep inside photo. GPU measurements here are sandbox diagnostics only.

| D850 median ms | Neutral Exposure | Exposure with warp | Angle | Vertical | Open Angle |
| --- | ---: | ---: | ---: | ---: | ---: |
| CPU Fit | 39.71 | 38.74 | 104.17 | 60.74 | 98.96 |
| CPU 100% | 57.44 | 42.12 | 78.66 | 82.93 | 79.43 |
| Vulkan Fit, RTX 4090 | 4.21 | 5.21 | 18.34 | 12.34 | 13.79 |
| Vulkan 100%, RTX 4090 | 29.22 | 7.67 | 27.28 | 26.96 | 27.30 |

The run took 37.69 s. The geometry CPU medians exceed 60 ms. GPU Angle with automatic crop and the 100% medians exceed 16 ms. Exposure was within the incremental budgets in these runs. The neutral and warped cases use different image extents and checkpoint paths, so a lower median does not establish a speedup over main. The benchmark exercises Vertical as the representative perspective control. Horizontal and Shear were not timed separately.

Observed peak working sets from Windows process sampling at 350 ms intervals were 2,289,221,632 bytes for the CPU child and 439,103,488 bytes for the GPU child. The GPU buffer pool reported a peak of 3,145,971,744 bytes. This excludes memory outside the pool and is not total VRAM. The release scratch build was cleaned. The round 2 redirected target was 9,443,590 bytes including the eight screenshots, two contact sheets and two inspection crops under `target/shots`.

**Guide finding.** A one-pixel change in Fit size can invalidate the full sensor demosaic even if the viewport covers the entire sensor. In nine-sample development runs stabilizing the Bayer boundary reduced CPU Fit Angle from 245 to 108 ms. Record the negotiated input size and whether the unscaled checkpoint was reused when benchmarking geometry. The isolated sampler cost alone misses this work.

## Round 3 verification and measurements

All builds used Cargo offline in release mode. From the Rust workspace, build with `cargo test --offline --release -p lx-app --lib --test ashift_panel --test crop_geometry --no-run`. The filtered tests below also run directly through the resulting test executables.

- `cargo test --offline --release -p lx-pipe --lib ashift_routes -- --test-threads=1` passed 4/4 with each of `LX_THREADS=1` and `8`. Coverage includes CPU and GPU routes, neutral and extreme settings, bands, lens and half export.
- `--test crop_geometry` passed 1/1. The initial test caught a lost pointer-down while the new Fit render was pending. Crop now accepts the displayed handles immediately. The original assertions are unchanged.
- `cargo clean --offline` removed the redirected scratch build (6,685 files). Final target size **0 bytes**. The eight captures and two inspection sheets outside the build tree total 8,805,457 bytes.
- `--lib ashift_` passed 3/3 at both 1 and 8 workers. The three opt-in photo/benchmark tests ran separately. The 32 JPEG registration cases cover 24 perspective combinations plus eight rectangular crops across turns and mirrors. Checks sample circle, AI half-plane, brush and linear gradient weights, and compare the picked sensor point with registration of the original point. This last check shares the inverse mapping.
- Straighten passed 128 cases covering both axes, all turns and mirrors, four target angles, two vertical shifts with horizontal shift and shear. Worst residual **0.00095623 degrees**.
- Two generated images exercised Angle-only transfer to a portrait PNG. Full pixels and edited thumbnails matched the direct edit. Re-rendering the baseline reproduced its pixels. Light Auto's compacted sample count matched the visible grid. The test calls the actual JPEG export and publication functions, decodes the file and tests dimensions and colour. It also renders a Rec.2020 print frame and an A4 proof via `render_sheet`. The ordinary saved-edit Print UI has a separate guard restricting this path to AI noise edits.
- `--test ashift_panel` with `LX_PANEL_SHOTS`, `LX_BENCH_W`, `LX_BENCH_H` and `LX_BENCH_SCALE` at 1920x1080 / 1 and 1280x720 / 1.5 passed 3/3 at each scale. All eight neutral, line, Angle and Perspective captures inspected. Both layouts leave a gap at the panel, button row and handles. The CPU pointer test draws a circle on a cropped quarter-turn, resets geometry, undoes and redoes, with pixel checks. The GPU test uses the pointer callback for circle, brush and gradient on a coloured patch before crop, turn, flip, Angle and Vertical. It checks that the frame used the GPU and samples the frame's linear representation. The existing line, Escape, history and reopen checks passed.
- `--lib ashift_photo -- --ignored --nocapture` on the OnePlus One 10-bit portrait DNG (EXIF 6) produced 2625x3842. Whole vs CPU window, 100% and Loupe 0, Vulkan maximum 0.0000014901161 linear, 100% maximum 0.0000013262033. The WB grid used zero sentinels outside the warped photo with Keep inside off. The DNG was selected by reading TIFF orientation tags with SHA-256 guards on 25 candidates. Source runs used hash guards or the panel fixture's hash-checked private copy.
- `--lib ashift_release_difference -- --ignored --nocapture` with `LX_ASHIFT_PHOTO` set to the D850. CPU linear Rec.2020 to Lab D65, every 17th pixel. Angle 4, 5.8, 4 with Vertical 18, and open 5.8 gave mean ΔE2000 of 0.47667, 0.48020, 0.47630 and 0.40577. Worst sampled individual pixel 47.386 in the open frame. The mean passes the requested 0.5 gate. This does not rule out local edge changes. The discarded 1.12 scale spacing gave worst mean 0.50990.

### D850 45 MP, 2880x1620

`--lib ashift_drag_benchmark -- --ignored --nocapture` with `LX_ASHIFT_PHOTO`. Each edit runs at Fit before 100%, using the worker's live canvas and detail camera swap, a centred view with zooming false, default sharpening and 39 timed steps after warm-up. The GPU waits for completion. Open Angle uses the full warped frame at the same render bounds, excluding the physical width of the panel. No UI event queue or desktop paint is timed.

| Median ms | Neutral Exposure | Warped Exposure | Angle | Vertical | Open Angle |
| --- | ---: | ---: | ---: | ---: | ---: |
| CPU Fit | 36.18 | 34.97 | 62.14 | 53.73 | 52.33 |
| CPU 100% | 58.16 | 38.05 | 45.33 | 48.45 | 47.35 |
| Vulkan Fit | 3.77 | 4.31 | 9.97 | 5.40 | 4.55 |
| Vulkan 100% | 8.87 | 5.79 | 5.68 | 6.04 | 5.83 |

Peak sampled working set 2,258,935,808 bytes (largest individual process at 250 ms intervals). Peak GPU pool 2,921,263,360 bytes, excluding non-pool allocations. CPU Fit Angle ranged from 51.09 to 115.92 ms. GPU Fit Angle ranged from 4.37 to 23.30 ms. All GPU medians pass 16 ms in this sandbox. CPU Fit Angle exceeds 60 ms by 2.14 ms. The other CPU geometry medians pass.

A separate `LX_PIPE_STAGE_MS=1 LX_ASHIFT_CPU_ONLY=1` trace measured Fit Angle at 61.83 ms. The stock pipeline took 36.82 ms including 8.53 ms for the warp. The remaining roughly 25 ms includes sharpening, encoding and frame preparation. Fit Vertical and open Angle took 56.78 and 52.62 ms with 7.76 and 6.47 ms in the warp. At unity the 3040x1760 work window publishes 2884x1624. Angle, Vertical and open Angle spent 10.19, 9.85 and 10.06 ms on the sampler, leaving roughly 37-38 ms for the rest of the pipeline and publication. Differences of medians are estimates.

**Proposed guide additions.** Benchmark plain Exposure before activating geometry. Swapping the detail camera alone still took 33.95 ms after all warped Fit cases, despite only one camera render in 40 samples. Preparing plain Fit immediately before plain 100% gave 8.80 ms. Calibration also starts on its own base state. The old order mixed prior allocations into the comparison. Keep both the requested and allocated lengths in buffer traces. After limiting retained camera copies and binding the read-only camera directly, warped GPU Exposure at 100% went from 26.93 to 6.74 ms in development runs. Stabilizing destination size and reusing CPU storage then brought 100% Angle from 81.22 to 45.33 ms CPU and 20.06 to 5.68 ms GPU. These sequential diagnostics are not an alternating matched-build comparison.

## Performance guide §9

- [x] Same limits at 1 and 8 workers for the standalone replay and integrated pipeline cases. The round 1 replay was not recaptured in round 2.
- [x] CPU bicubic interior uses lx-vmath lanes. Eight-lane comparisons include NaN and negative zero.
- [x] Round 1 release assembly had 0 calls to `__mm256_` helpers.
- [ ] The sampler uses caller buffers and the GPU pools images. CPU warp storage is recycled when uniquely owned. Changed sizes and projected rasters can still allocate.
- [x] The sampler parallelizes rows without a serial image pass. See 1- and 32-worker timings above. Auto analysis has separate sample selection work.
- [x] Neutral skips the warp and its image buffers. The synthetic neutral CPU comparison was bit-identical. No comparison against a separately built main executable.
- [x] The neighbourhood sampler plans support and alignment. Independent windows and band interiors were compared with whole frames.
- [ ] Stage hashes include the live preview flag. Changed-angle and drag-to-release tests are in place. Exhaustive presence and local mask checkpoint invalidation remains unverified.
- [ ] Fit, 100%, bands, half, crop and flip were exercised on both sensor types. See the route coverage above for Loupe. The full cross-product of routes and corrections was not exercised.
- [x] f32 WGSL, pooled image buffers, prewarming and native presentation. The warp itself adds no readback.
- [ ] No matched darktable CPU/OpenCL performance comparison or unsandboxed GPU acceptance run. No matched main timing.

## Remaining work and blockers

- CPU Fit Angle still crosses camera scale boundaries. GPU Fit camera preparations were 8/40 Angle, 1/40 Vertical and 8/40 open Angle. Each 100% geometry row added zero after warming the warped Exposure window. A wider Fit scale interval failed the mean colour target. No independent per-shader breakdown or equal-work darktable comparison was run.
- Mask AI model inference requires installed models and consent. The raster test supplies a deterministic map. The complete cross-product of pointer drawing, AI, native local history, lens correction, mixed masks, Fit, Loupe, 100%, export and both engines is unverified. Unreleased edits using earlier coordinates are not migrated.
- Auto testing covers sample selection, not a complete independent solution for every control. Mixer Auto needs a compatible GPU Sigmoid analysis graph. The picker test uses registration rather than an independent sensor target. The before/after and transfer tests exercise rendering and semantic transfer rather than the split-view and batch queue UI. Print proofing does not exercise a physical printer or bypass the saved-edit UI guard.
- No full app suite, independent new oracle capture, matched main run, Metal hardware or unsandboxed GPU sign-off. Profiled noise, lens, AI denoise, masks and Presence may still require larger work areas. No claim of universal drag speed or bit identity against a separate executable.

## Proposed STATUS row

| P8-86a | Straighten and perspective | Integrated, CPU Fit Angle gap | Original-photo mask coordinates, perspective-aware Straighten, unobstructed Crop Fit. D850 Angle 62.1/45.3 ms CPU and 10.0/5.7 ms Vulkan at Fit/100%. GPU acceptance and extended mask workflows remain open. |

## Proposed README text

Open Crop and geometry to turn, flip or straighten a photo. Draw along a horizontal or vertical edge with Straighten, even after adjusting Perspective. Keep inside photo fits the crop within the corrected image. Turn it off to see the empty corners. Masks stay on the same subject as you change the framing.

## Integrator check

* All suites pass, the two timing gates included. 24 exports without geometry identical to the previous build; Exposure drags level with it on GPU and CPU.
* D850 outside the sandbox, median ms in Fit / at 100 %. GPU: Angle 10.5 / 5.9, Vertical 5.2 / 5.8, panel open 4.3 / 5.8, Exposure 4.3 / 5.8. CPU: 60.3 / 46.8, 54.5 / 45.1, 49.8 / 46.0, 34.6 / 37.2.
* Drag against release: means 0.41 to 0.48 ΔE2000.
