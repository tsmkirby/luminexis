# P8-76 | Masks and Clarity at 100%

## Mask work

AI and depth maps use full-image coordinates and nearest sampling. Paths use the original polygon rasterizer once on a cache miss. The cache holds the finished window. A pan outside that window rasterizes the path again. Local sharpening runs in layer order after each layer's Exposure. Each sharpening layer adds 32 pixels of support. The origin rounds down to a capture block before adding the RAW margin. Only the inner rectangle is published.

Fit and detail keep separate coverage. A guide change drops luminosity, colour, refined, detail, parametric and reused masks and dependent groups. The CPU can retain fixed siblings. GPU Fit retains fixed trees at the same size and reruns the blend from the new input. Masked GPU detail still reads the region back for the CPU overlay. Export, instrument polling and preview scale are unchanged.

GreyCard idea 7 gets the mathematical radius right. The first four box means run in parallel in the dependency graph. The two coefficient means add one more radius. Thus r = max(1, round(0.02 × min(full width, full height) × refine)), and support is 2r on each axis. At full strength the D850 needs 220 pixels. The shipped f32 box means subtract two prefixes. Starting the sum inside a row or column loses the original rounding. The exact implementation starts at (0,0) and stops after the far margin. It can therefore still process the whole photo at bottom right. A strictly bounded window would need different sums or the missing prefix state for the new guide. A refined child of a group still takes the old route. The existing grouped fallback test is unchanged.

## CPU diagnosis

One offscreen 1920×1080 run per camera, 32 threads, median of eight Exposure steps in ms. The control has the new edit selector and the old renderer. P8-75 treats unknown mask names as plain. These are diagnostic numbers only. rustc crashed with 0xc0000005 during optimized builds, so the control uses opt-level 0 for lx-app and release kernels. The first run exhausted the worker stack. The successful runs used RUST_MIN_STACK=33554432. No GPU timings were taken here.

| Camera | Mask | Fit before | 100% before | Exposure through color output before | 100% after | Mask stage after |
|---|---|---:|---:|---:|---:|---:|
| D750 | AI | 46.7 | 445.1 | 58.1 | 130 | 1.19 |
| D750 | Path | 45.4 | 502.9 | 58.8 | 131.4 | 1.32 |
| D750 | Local sharpening | 49.1 | 815.0 | 59.5 | 195.3 | 54.1 |
| D750 | Refine | 73.7 | 1236.1 | 55.4 | 689.8 | 288.91 |
| D850 | AI | 41.3 | 1261.9 | 106.4 | 115 | 1.2 |
| D850 | Path | 47.6 | 1340.3 | 103.1 | 115.6 | 1.32 |
| D850 | Local sharpening | 51.2 | 1500.9 | 104.7 | 173.5 | 53.17 |
| D850 | Refine | 72.8 | 2172.3 | 106.1 | 1075.9 | 450.47 |

After the mask part, rustc failed on the optimized pipeline as well. The after columns use opt-level 0 for both lx-app and lx-pipe. These different builds cannot establish a speed ratio. The mask stage excludes base rendering and the final publication copy. The new Fit medians in table order were 57.5, 55.6, 83.2, 100.0, 62.7, 55.7, 80.9 and 87.7 ms.

Both runs used `$env:LX_PIPE_STAGE_MS='1'` and `& ./bench/p876/zoom.ps1 $exe $tag cpu "ai path local-sharpen refine"`. The D850 published 1840×999 and processed 1840×999 for AI and path, 1952×1088 for sharpening and 5312×3392 for Refine. D750 processed 1840×999, 1920×1088 and 4128×2624 respectively.

The old stage log shows 6032×4032 and 8288×5520 on every step. It does not separate coverage, sharpening, transfer and presentation. The AI case uses a deterministic 1024×768 finished map. It measures sampling and blending only.

## Clarity

Exposure precedes Lab. A new Exposure can change every lightness and all six nonlinear remaps. The current exact graph evaluates at least 6 × width × height remap values before reduction. That is 145,926,144 on D750 and 274,498,560 on D850. The original pyramid already holds normalized L. The new window shader reads that f32 plane for all six remaps, saving six stride-four Lab walks and six normalizations. It does not reuse a previous Exposure's pyramid. Small reconstruction sums share one submission up to four million points. Batched passes skip an unused bind group. The full and export routes keep their original remap. No half precision or new platform dependency.

The P8-70 GPU reference was 57 ms on D750 and 177 ms on D850 for Clarity alone. The current device split and wall-time change require the integrator's run. No claim about the bottleneck yet.

## Offscreen GPU commands

Run in PowerShell from the worktree root, outside the sandbox. Use the same executable name for both builds. The script makes fresh settings, checks the source hashes and writes out.log and err.log under the task folder. Run the trace separately. The timing probe waits for each band and disables batching. Wall time there includes the wait and query readback. Compare its device sum to the unprofiled drag before attributing a delay to the driver or CPU.

```powershell
$d = 'D:/Dev-temp/luminexis/P8-76'
$env:CARGO_TARGET_DIR = "$d/target"
$old = 'D:/Dev-temp/luminexis/P8-75/new/lx-app.exe'
$new = "$d/target/release/lx-app.exe"
cargo build --manifest-path luminexis/Cargo.toml --offline --release -p lx-app
if ($LASTEXITCODE) { throw 'Release build failed' }
$env:LX_ZOOM_DRAG = 'exposure'
$env:LX_PIPELINE_PROBE_GPU_TIMINGS = $env:LX_PIPELINE_PROBE_STAGE_TIMINGS = $null
$env:LX_PIPE_STAGE_MS = $env:LX_PIPE_MEMORY = $null
foreach ($i in 1..7) {
    & ./bench/p876/zoom.ps1 $old "old-$i" gpu "clarity presence"
    & ./bench/p876/zoom.ps1 $new "new-$i" gpu "clarity presence"
    & ./bench/p876/zoom.ps1 $new "masks-$i" gpu "ai path local-sharpen refine"
}
$env:LX_PIPELINE_PROBE_GPU_TIMINGS = '1'
$env:LX_PIPE_STAGE_MS = '1'
& ./bench/p876/zoom.ps1 $new trace gpu "clarity presence"
Select-String -Path "$d/trace-gpu-*/err.log" -Pattern 'clarity pass='
$env:LX_PIPELINE_PROBE_GPU_TIMINGS = $null
& ./bench/p876/zoom.ps1 $new stages gpu "ai path local-sharpen refine"
Select-String -Path "$d/stages-gpu-*/err.log" -Pattern 'mask window'
```

The old executable cannot measure the new mask cases. For paired release mask runs, build the old renderer with just the headless.rs and controller.rs selector changes. Do not compare the diagnostic control to a release build.

## Verification

Commands from luminexis in PowerShell. All photo runs checked SHA-256 before and after. The D750 and X-T5 fixtures matched. The diagnostic runs used RUST_MIN_STACK=33554432. Release rustc also exited with 0xc000001d on lx-pipe with one codegen unit. The final diagnostic builds set opt-level 0 on both lx-pipe and lx-app. Other crates use their release profiles.

```powershell
$env:RUST_MIN_STACK = '33554432'
$env:LX_THREADS = '8'
cargo --config 'profile.release.package.lx-app.opt-level=0' test --offline --release -p lx-app --lib -- guided_prefix_and_fixed_cache exposure_windows_match_full_masks
# Run the mask test binary from that build
& "$env:CARGO_TARGET_DIR/release/build/lx-app/83875b3f64d50a53/out/lx_app-83875b3f64d50a53.exe" zoom_mask_windows_cpu zoom_mask_windows_gpu --nocapture
cargo --config 'profile.release.package.lx-pipe.opt-level=0' --config 'profile.release.package.lx-app.opt-level=0' test --offline --release -p lx-app --lib -- guided_prefix_and_fixed_cache exposure_windows_match_full_masks resident_presence_full_and_window --nocapture
$env:LX_THREADS = '1'
cargo --config 'profile.release.package.lx-pipe.opt-level=0' --config 'profile.release.package.lx-app.opt-level=0' test --offline --release -p lx-app --lib -- fit_mask_reuses_weights guided_prefix_and_fixed_cache exposure_windows_match_full_masks appended_and_rewound_strokes grouped_exposure_matches_cpu --nocapture
```

- Mask part at eight workers passed 2/2 synthetic and 2/2 real-photo tests. Eighty comparisons covered both engines, Bayer and X-Trans, four masks, centre and four corners. Each window followed a different Exposure and was compared with a whole render. CPU bits matched. GPU maximum linear error was zero.
- Clarity part at eight workers passed 3/3. Published rows matched exactly, including the cold centre. Full Clarity versus replay reached 2.15e-6 and 2.33e-6 linear. All three Presence controls reached 2.465e-5 and 1.002e-5 linear, with Delta E 2000 of 0.00422 and 0.00246. The Clarity pool peaked at 3.06 and 4.23 GB.

- One worker passed 5/5. GPU Fit reused AI and path weights, uploaded fresh refined weights and recomputed the blend. Brush maximum error was 6.56e-7 and grouped Exposure was 1.79e-7.
- The diagnostic app built with both package overrides above and `build --offline --release -p lx-app`. The default optimized build remains unverified after repeated compiler failures. No access denial or ten-minute timeout. UTF-8 comparison against the sibling source found no non-ASCII additions in Rust or WGSL.
- The changed mask code is in lx-app. Both `C:/msys64/ucrt64/bin/objdump.exe -r` and `-t` on the diagnostic liblx_app-7cab0b619cff1dea.rlib found zero references or symbols matching `__mm256_`. Both found sample_raster, apply_strips and apply_window. A separate full disassembly with `-dr` timed out at 180 seconds. Target size was 4,242,679,679 bytes. One Cargo target, no scratch targets.

## Performance guide section 9

- [ ] Focused tests at 1 and 8 workers above. Full before and after suites belong to integration. No tolerance changed.
- [ ] Existing exposure, blend and sharpening math. AI changes integer coordinates only. No new lane kernel or NaN test.
- [ ] Zero intrinsic symbols and relocations in the diagnostic mask library. Optimized assembly verification is blocked by rustc.
- [ ] Pooled GPU planes, reused window weights and sharpening output. Path misses still allocate a full scalar plane. The guide and its prefix scratch still allocate each step.
- [ ] CPU mask strips run in parallel. The original guided prefix and publication copy still have serial work. Only 32-thread diagnostic drags timed.
- [x] Neutral masks skip the overlay. Neutral Clarity uses the existing bypass.
- [x] Strip blend, sharpening margin, full-size radius and seam tests above.
- [x] Mask geometry, extent, origin, guide dependence and layer identity checked. Fit tests change guide and group members.
- [ ] Fit and 100% covered. Loupe, geometry fallback, resized and banded export need the integration suite. No export selector changed.
- [ ] Clarity uses prewarmed wgpu f32 and pooled planes. Mask detail still has a regional readback. Metal needs the macOS build.
- [ ] No equal-work darktable comparison or GPU timing in this sandbox. The release build, memory peaks and seven pairs remain with integration.

Proposed guide addition — check whether a finite box filter subtracts floating-point prefixes before cropping. Two radii describe mathematical support. They do not specify the starting state of a rounded sum. No new speed rule from the diagnostic builds.

## Proposed STATUS row

P8-76 | At 100%, AI, path and local sharpening masks render a window. Refine edge trims the right and bottom while keeping exact prefix sums. All 80 mask window comparisons matched the whole picture. GPU Clarity reuses normalized lightness within each frame. Release timings pending.

## Proposed README text

At 100%, Develop can reuse AI and path masks while you adjust Exposure. Local sharpening includes the surrounding pixels it needs. Refine edge follows the changing picture.

## Integrator additions (Opus)

**Refined masks use a true window.** The version above started its running sums at the top left of the photo to keep the last bits, so
it could still render nearly all of it. They now start at the window's own margin (two radii). Largest difference from the whole
photo: 3.8e-6 linear, at eight positions on the D750 and X-T5. The limit is 1e-5. Other masks still match exactly.
The guided filter keeps its bits and takes 26 instead of 69 ms (3.4 MP). A drawn shape is kept while Exposure moves.

**Clarity.** The shader changes above gave no measurable gain (185.7 and 186.2 ms). The trace showed 11 ms of device time in a step of
186. The frame needed slightly more than the 3 GB pool, so the largest buffers were dropped and created at every step. The Fit render
for the instruments also threw away the planes of the zoomed view. Now the pool may hold half of a discrete card, from 3 to 8 GB,
keeps both sizes for 16 frames, and drops the longest unused buffers first. After running out of memory it goes back to 3 GB.

**Time.** Outside the sandbox, old and new alternating, median ms per Exposure step at 100 % (range):

| Edit | Before | After |
|---|---:|---:|
| Clarity, D850, GPU | 206 (200-209) | 46 (43-47) |
| Clarity, Texture and Dehaze, D850, GPU | 282 (275-300) | 80 (80-82) |
| Clarity, Texture and Dehaze, D750, GPU | 64 (55-64) | 44 (44-44) |
| Refined mask, D850, GPU | 1,937 (1,429-1,988) | 79 (78-79) |
| Refined mask, D850, CPU | 1,808 (1,791-1,827) | 80 (80-86) |
| AI mask, D850, GPU / CPU | 825 / 1,074 | 22 / 38 |
| Path mask, D850, GPU / CPU | 1,043 / 1,219 | 22 / 37 |
| Local sharpening, D850, GPU / CPU | 1,326 / 1,343 | 47 / 53 |

No edit, Mixer and Fit: unchanged within the spread; a refined mask at Fit went from 50 to 31 ms.

**Memory.** Peak graphics memory of the app during the D850 Clarity and Presence drags: 5.3 GB before, 9.0 after, on a 24 GB card.
Smaller cards keep a smaller pool and are slower: 80 ms for Clarity with 4 GB, 172 with 3 GB, simulated on this PC.

**Pixels.** JPEG exports before and after are identical in every pixel: three cameras, full size and 50 %, with Texture, Clarity,
Dehaze and a local Exposure mask. **Suites:** lx-pipe 176, lx-library 40, lx-app 222 passed. The one FAILED line is the deliberate
panic inside the crash report test. **Not tested:** cards with less memory, DirectX 12 (it keeps the 3 GB limit) and Metal.
