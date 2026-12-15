# P4-16 — GPU preview integration

**Status: partial.** `lx-app` has a worker-owned GPU route, a Fit prefix cache, bridge fallback, and path instrumentation. The pinned darktable runtime cannot supply the requested working-space prefix. The app rejects that split and renders through the existing bridge preview. Live RAW GPU slider parity, path switching to and from GPU, and the GPU app latency gate remain open.

## What the runtime returns

The installed `dtbridge.dll` trace for the D750 at Fit 1600 shows this processing order:

```text
rawprepare → temperature → highlights → demosaic
→ exposure (2500, camera RGB)
→ colorin (3300, camera RGB to Lab)
→ channelmixerrgb (3400, linear Rec.2020)
→ sigmoid (5900) → colorout (8600)
```

With exposure disabled, `pre:exposure` stops at demosaic. P4-14's test fed that same tap to both twins, which established CPU/GPU kernel parity for common input. This trace establishes where the tap actually sits in the live bridge pipe. A tap at `pre:sigmoid` can include white balance and supply oriented working pixels with exposure disabled. Applying exposure to those pixels moves the black offset and gain past color input and color calibration, and changes the processed-maximum metadata those modules see. The app does not make that change.

The D750, Z6 II, M10 and R6 bench copies all rendered in landscape at their default orientation. Setting the D750 copy's darktable `flip.orientation` to `5` produced `1069×1600` on the bridge and both taps, versus `1600×1069` by default. The rotation was already present in the requested tap. The app compares the tap with the effective Fit geometry at the mapper boundary and accepts an identity or exact darktable flip permutation. This also handles an EXIF-derived orientation without applying a second rotation.

## App behavior

- The worker keys the prefix by image, Fit size, white-balance controls and preset, and orientation. Load and WB changes take the requested tap with exposure disabled and restore the bridge state before previewing. The controller shows its existing load/render state while the worker does this. For an incompatible split, the worker remembers the failed qualification for the image.
- The eligibility check uses the semantic state's required modules and the currently enabled history. Contrast, Vibrance, Saturation, the tone controls, Mixer, other characters, and enabled unsupported modules use the bridge. The GPU route also requires a qualified Rec.2020 prefix and usable exposure parameters. Where darktable applies exposure-bias or highlight-preservation compensation, the existing bridge API exposes raw parameters and the app falls back.
- A qualified GPU frame runs the dirty suffix and takes one RGBA8 image readback into Slint. For the linear inspector, the app evaluates the CPU ports for the selected pixel. Full-frame masks materialize the CPU result on the worker on demand. Bridge frames retain their existing float data. `LX_GPU=off` skips tap and GPU work for a bridge-only benchmark.
- Initial, live, committed, stale, and alternative frames log their path. The benchmark prints actual paths, sample counts, full Fit dimensions, first-frame timings, GPU buffer memory, and RGBA8 readback bytes.

## Verification

The modified app and P4-16 tests were built with `rustc`, using the local release dependency artifacts and generated Slint bindings. Cargo was not run. All 11 library tests and both P4-16 integration tests passed. The offscreen app test checks exposure edits, Contrast and reset, Temp and preset re-taps, undo/redo, bridge output stability, and the source hash. A routing unit test covers eligibility changes. All eight darktable flip permutations have a coordinate test. The rotated test runs in its own executable because GLib's darktable type registration survives shutdown and prevents a second initialization in the same test process.

The rotated D750 GPU test uses the bridge's `pre:sigmoid` working buffer with exposure and sigmoid disabled. On the RTX 4090 using Vulkan at `1069×1600`, the four suffix runs used a single upload:

- Exposure at 0, +0.25, +0.50, and +0.75 EV matched the CPU port bit for bit.
- Sigmoid vs the CPU port peaked at `7.749e-7` max abs and `1.342e-7` p99.9 abs. Its worst displayed ΔE×100 was `0.830629`, with p99.9 zero. These pass the approved sigmoid gates.
- GPU display vs CPU display on the same GPU sigmoid buffers differed by at most one code, with p99.9 zero. Worst ΔE×100 was `0.277779`, with p99.9 zero. These pass the approved display gates.
- GPU canvas vs the rotated bridge frame at disabled exposure differed by at most one code, with p99.9 zero. Worst ΔE×100 was `0.830629`, with p99.9 zero. This fails the `0.5` display gate when applied directly to the whole bridge-to-canvas comparison. The router preserves that gate.

Before and after SHA-256 checks agreed for all eight Nikon originals and all four bench copies. The D750 bench copy and original both hashed to `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. The trace and orientation probes used separate copies. No GUI window was opened. The initial inspection command included a read-only `git status` before the task's no-git rule was read. No further Git commands were run.

## Latency and memory

The pinned runtime cannot produce a qualified GPU app frame, so the GPU row has zero live samples. P4-14's standalone GPU timings omit the app readback and presentation and cannot substitute for that row.

D750, `1600×1069` Fit, optimized build, 20 exposure steps per run. Slider times include Slint's full-window offscreen software paint. First-frame time runs from the load request through the first paint. Peak working set is for the full benchmark process, including the darktable cache and the variation, comparison, and colour-touch measurements.

- **Automatic routing, actual path bridge.** Slider p50/p95 `66.8 / 99.7 ms`. First frame `941.3 ms`, of which the worker's first render took `545.7 ms`. Peak working set `1,546,354,688 bytes`.
- **Forced bridge (`LX_GPU=off`).** Slider p50/p95 `94.4 / 101.4 ms`. First frame `657.1 ms`, of which the worker's first render took `230.6 ms`. Peak working set `1,532,604,416 bytes`.
- **GPU.** Neither run allocated GPU preview buffers or read back any pixels. A qualified GPU frame of this size would require an `88,940,800-byte` image pool plus auxiliary buffers and a `6,841,600-byte` RGBA8 readback.

Both sets of slider samples came from the bridge. The two single-run distributions do not establish a steady-state speed difference. The automatic run incurred the prefix tap and qualification at load and logged one tap and zero uploads.

## Commands for DeepSeek

Run in PowerShell from the workspace directory as shown. These commands use the benchmark copy for RAW input, write into `target`, and use Slint's offscreen backend.

```powershell
Set-Location C:\Dev\LUMINEXIS\luminexis
$env:LX_RUNTIME = (Resolve-Path .\runtime\darktable).Path
$env:LX_FIT_PX = '1600'
$env:LX_DATA = Join-Path (Get-Location) 'target\p4-16-verify'
$raw = (Resolve-Path ..\bench\work\corpus\d750.nef).Path
Remove-Item Env:LX_GPU, Env:LX_P416_RAW, Env:LX_P416_KEEP_ORIENTATION -ErrorAction SilentlyContinue
$before = (Get-FileHash -LiteralPath $raw -Algorithm SHA256).Hash

cargo test -p lx-app --release --offline --locked --lib -- --nocapture --test-threads=1
cargo test -p lx-app --release --offline --locked --test gpu_hybrid -- --nocapture --test-threads=1
cargo test -p lx-app --release --offline --locked --test gpu_rotated -- --nocapture --test-threads=1

$env:LX_DATA = Join-Path (Get-Location) 'target\p4-16-bench-auto'
cargo run -p lx-app --release --offline --locked -- --bench-latency $raw
$env:LX_GPU = 'off'
$env:LX_DATA = Join-Path (Get-Location) 'target\p4-16-bench-bridge'
cargo run -p lx-app --release --offline --locked -- --bench-latency $raw
Remove-Item Env:LX_GPU

$after = (Get-FileHash -LiteralPath $raw -Algorithm SHA256).Hash
if ($after -ne $before) { throw 'Original RAW changed' }
```

## API work needed

- **`lx-dtbridge`** should expose the ordered enabled pieces, effective ROI/orientation and working profile, plus the committed exposure values including image compensation and deflicker status. A structured tap should identify the exact processing/color-space boundary and return that metadata with the buffer. The current pipeline order also needs color input and color calibration in the native graph after exposure, or a separately approved and measured pipeline order change. A different tap label alone cannot resolve the order.
- **`lx-pipe` and Slint** need a constructor that accepts the presentation renderer's shared wgpu device and queue, plus a display output texture or a GPU buffer-to-texture path usable by Slint. The renderer and graph need compatible wgpu versions, texture format and usage, resource lifetime through presentation, and queue ordering. One packed readback carrying a small linear analysis payload could preserve GPU-derived inspector values while the copied-image backend remains in use.
