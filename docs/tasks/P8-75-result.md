# P8-75 GPU recovery and resized exports

## Recovery

An uncaught wgpu error used to set the same flag as device loss.
The worker now discards the failed result, clears idle buffers, pipes,
checkpoints and mask thumbnails, then retries once on the same device.
After two memory failures it uses the CPU for that picture size.
Changing the size or loading a photo allows another GPU attempt.
The key uses requested bounds, detail scale and stage, or export path
and size settings. A second non-memory error disables GPU work on that
worker. Device loss also switches painting to software.

Buffer checks use native wgpu scopes in guarded jobs. Pool hits do not
open scopes. Failed allocations unwind to the job boundary before binding.
The separate export pipe cannot reopen during CPU replay. Deferred pixel
readers have their own guard because each reader can run only once.
The window skips a failed GPU draw. A failed paint probe retries once
before software paint. Library cards retry with a fresh atlas.

## Exports

Global Texture, Clarity and Dehaze now use the plain linear export graph
for resize. It already supports whole pictures and sensor bands. At 50%
on D750 the linear RGBA output falls from 389,136,384 to 97,284,096 bytes
by dimensions. There is no second resize.

Defringe produces chroma on the GPU. The CPU detects fringes, reconstructs
RGB and blends masked corrections. Extended local edits use ordered replay
and finish on the host. Neither leaves a finished GPU picture to resize.
Native drawn adjustments and the final GPU overlay composite already use
GPU resize, including an overlay after Defringe. Presence with host masks,
geometry or Defringe keeps the previous composition order. A held host
picture, enlargement or unsupported scale plan also keeps host resize.
Output profile conversion, output sharpening and encoding stay on the CPU.
No CPU kernel, shader, tolerance or bridge changed.

## Checks

Windows, RTX 4090, Vulkan, offscreen. From the repository root in PowerShell

```powershell
$env:LX_P875_THREE_CAMERAS = '1'
$env:LX_RUNTIME = (Resolve-Path luminexis/runtime/darktable).Path
cargo check --offline --manifest-path luminexis/Cargo.toml -p lx-app --tests
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --lib -- original_presence_export_fingerprint resized_presence_matches_host_linear_and_png16 recovery_tests --nocapture --test-threads=1
```

Check passed. Four tests passed. Recovery alone passed again after the
probe change. The final library startup guard and checkpoint cleanup were
compile checked. The test injects failure at the RAW upload, detail and
export geometry parameters, mask thumbnail input and a buffer allocated
in the offscreen paint notifier. Fit and detail were finite and non-flat.
Export used GPU resize. Two thumbnail failures selected CPU, within one
code of GPU. The next Fit hash matched. A real invalid buffer retried.
After device destruction two Fit sizes rendered on CPU.

D750 at 50%, 3016 x 2016, each control at +30. The reference used
`LX_EXPORT_CPU_FINALSCALE=1`. PNG16 files were written and decoded in
linear Rec.2020.

| Edit | Max linear difference | Max PNG16 codes |
|---|---:|---:|
| Texture | 0 | 0 |
| Clarity | 0 | 0 |
| Dehaze | 0 | 0 |

Original-size exported float sample hashes, all three controls at +30.
The baseline was taken after recovery and before the resize change.
The ICC creation time is excluded.

| Camera | Size | Before resize change | After |
|---|---|---|---|
| D750 | 6032 x 4032 | ef11fb6d4dbda6e4 | ef11fb6d4dbda6e4 |
| D850 | 8288 x 5520 | d4cf3f75d2aeb64e | d4cf3f75d2aeb64e |
| X-T5 | 7728 x 5152 | 968dd0879e058831 | 968dd0879e058831 |

Source SHA-256 matched before and after every photo run.

```text
D750 F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665
D850 0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2
X-T5 B2A067E7FDA16338F15C2532CAA12B238B2415DC1C75A96A6D24D3445CFD0AE3
```

UTF-8 checked. Task target cleaned from 12,612,452,073 bytes to 0.

## Speed and commands for the integrator

| Offscreen action | Before ms | After ms |
|---|---|---|
| 50% JPEG 95, Texture / Clarity / Dehaze separately | pending | pending |
| 50% JPEG 95, Defringe / local Exposure separately | pending | pending |
| Exposure drag, Fit / 1.2x / 2x / 100% | pending | pending |

Use the pre-task release with only the `headless.rs` benchmark edit
selector in `a/lx-app.exe` and the new release in `b/lx-app.exe`.
Keep the same executable name. The old unmodified harness ignores edits.
Run outside the sandbox, one camera at a time. The script checks the
export route, alternates seven pairs with fresh data, prints medians and
ranges, hashes each input and removes temporary output. It uses
`--bench-export` and `--bench-zoom-drag` at 1920 x 1080, scale 1 and
32 threads. Frame rows cover plain, Mixer, Clarity and mask. The script
was syntax checked only.

```powershell
$root = 'D:/Dev-temp/luminexis/P8-75'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$gate = 'D:/Dev-temp/luminexis/bench_gate.py'
$env:LX_RUNTIME = (Resolve-Path luminexis/runtime/darktable).Path
foreach ($camera in 'd750','d850','xt5') {
    & $py $gate bench P8-75
    if ($LASTEXITCODE) { throw 'Benchmark gate busy' }
    try {
        & $py bench/p875/compare.py $camera | Tee-Object "$root/$camera.txt"
        if ($LASTEXITCODE) { throw 'Benchmark failed' }
    } finally { & $py $gate done P8-75 }
}
```

## Remaining checks

- Frame cost, export speed, peak process and graphics memory and equal-work
  darktable timings require an outside-sandbox run. No speed claim yet.
- Full suites, including device_loss_paint, and 1/8 worker parity remain
  with the integrator. The focused runs used the default worker count.
- Physical exhaustion and a failure inside FemtoVG's own staging belt
  were not forced. The paint test uses a notifier allocation. Third-party
  internals use the draw guard instead of the app buffer wrapper.
  On a second library frame failure the old frame stays visible.
- Metal needs the macOS build. The code uses wgpu and the existing patched
  Slint renderer. No new platform API or Windows dependency.

## PERFORMANCE.md section 9

- [ ] Four focused tests passed. Full 1/8 parity pending.
- [x] No CPU arithmetic change or new SIMD kernel.
- [x] No new AVX2 assembly to inspect.
- [x] No new large steady-state allocation. Failed graphs are rebuilt.
- [x] No new serial image pass. No new CPU kernel to time at 1/32.
- [x] Original size skips resize.
- [x] Existing point, halo and band logic unchanged.
- [x] No new edit parameter or stage hash input.
- [ ] Fit, 100%, thumbnails, painting and export exercised. Loupe, crop,
  rotation and the full Bayer and X-Trans view matrix await the suites.
- [x] Existing pooled GPU finalscale. Only the resized linear output is
  downloaded on the supported route. No new pipeline to prewarm.
- [ ] Same-work timing and peak memory comparison pending.

No measured correction to the performance guide.

## Proposed STATUS row

P8-75 | GPU memory recovery and resized global Presence exports. Four
focused tests passed. Original hashes matched on three cameras. D750
50% PNG16 differences were zero. Frame and export timings pending.

## Proposed README text

If graphics memory runs short, LUMINEXIS frees cached pictures and tries
again. A picture that still does not fit can render on the CPU. Smaller
exports with global Texture, Clarity or Dehaze can resize on the graphics
card before the picture is copied back.

## Integrator additions (Opus)

**Change.** Recovery remembered one picture that did not fit. In a zoomed drag the Fit view and the zoomed view take turns, so each
would have cleared the other's entry and run out of memory again at every step. It now remembers one picture of each kind and keeps
the healthy pipe aside meanwhile, so its shaders are not built again. The unit test and the injected-failure test cover this.

**Pixels.** JPEG exports before and after are identical in every pixel: D750, D850 and X-T5, each with Texture, Clarity and Dehaze,
at full size and at 50 %.

**Time.** Outside the sandbox, seven alternating pairs, median ms from RAW file to JPEG at 50 %:

| Edit | Before | After |
|---|---:|---:|
| Texture, D850 | 876 | 729 |
| Clarity, D850 | 937 | 829 |
| Dehaze, D850 | 1,187 | 1,074 |
| Texture, X-T5 | 852 | 712 |
| Defringe, D850 | 1,854 | 1,843 |
| Local exposure mask, D850 | 1,261 | 1,254 |

**Drags, GPU, D850.** No edit, Mixer, Clarity and a mask at four zoom levels: no slowdown outside the spread of the runs. The Mixer
at 100 % was timed again with eight pairs: 43.4 before, 44.1 after (ranges 40.9 to 48.8 and 41.3 to 49.5).

**Suites.** lx-pipe 175, lx-library 40, lx-app 218 passed. The one FAILED line is the deliberate panic inside the crash report test.

**Not tested.** Really filling the card's memory, and Metal. Peak graphics memory was not compared.
