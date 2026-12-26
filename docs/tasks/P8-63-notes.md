# P8-63 integrator handoff

From `C:\Dev\LUMINEXIS-modbench`, in PowerShell outside the sandbox:

```powershell
$env:P859_HOME_DIR = 'D:\Dev-temp\luminexis\P8-63'
& C:/msys64/ucrt64/bin/python.exe bench/p859/run.py build-gpu-modules
& C:/msys64/ucrt64/bin/python.exe bench/p859/run.py build-jpeg-export
& C:/msys64/ucrt64/bin/python.exe bench/p859/run.py gpu-modules
& C:/msys64/ucrt64/bin/python.exe bench/p859/run.py jpeg-export
```

The build modes use offline release Cargo and the shipped s4 darktable 5.6.2 DLL and plug-ins. GCC uses a private D: temporary directory. The JSON journals and per-row logs are under `P859_HOME_DIR`. Rerun either mode to resume. Use `--retry-blocked` to repeat runtime blocks with the same binaries. A changed binary requires a fresh journal. Use `--cameras d750` and, for JPEG, `--backends cpu` for the first rows.

## GPU modules

- A CPU darktable pipe with the P8-62 edit captures the committed ROI and parameters, input, and CPU output. Each darktable sample checks the same fixture hash. Native reuses the anchor file.
- The oracle calls shipped `process_cl` using the live pipe piece. Both engines upload the input and warm one call before timing CPU submission through one final device finish. Image reads for proof follow the timer. Production parameter uploads are included where the dispatch makes them.
- The runner chooses one repeat count for both engines, with seven alternating pairs. Every accepted interval is at least 20 ms with at most 200 calls. The journal stores the count, per-call times and both errors against the CPU output. Native error above 1e-5 marks review.
- Color Input emits Rec.2020 directly in the native dispatch. Its Lab-to-Rec.2020 conversion is in `luminexis/crates/lx-pipe/src/gpu/colorin.wgsl:186`. Both darktable outputs are converted for proof. There is no separate darktable module to add for that internal conversion.
- Bayer Fit can resize in the demosaic dispatch at `luminexis/crates/lx-pipe/src/gpu/pipe/native.rs:1776`. The X-Trans route can resample inside the demosaic implementation at `native.rs:1695`. There is no separate Fit finalscale row with equivalent work.
- Expect blocks for demosaic fixture replay, Color Output's profile and storage boundary, point stages over full export bands, and half-size finalscale's halo row plan. Sensor rawprepare and temperature run once for the shared recovered sensor, including on export (`native.rs:1599`).
- Cold opposed OpenCL reads partial sums back in shipped `src/iop/hlreconstruct/opposed.c:520`. Native reuses the finished mosaic, so a chroma-only reuse comparison also stays blocked.

## JPEG export

- A different photo warms the same process and output route. Darktable evicts the full mipmap before timing, then measures fresh decode through return from the shipped `dt_imageio_export` call. Native measures queue submission through the finished-file event and uses a fresh document in the worker.
- JPEGs are q95, sRGB, relative colorimetric and explicitly 4:4:4 on both sides. The proof checks sampling markers, dimensions and embedded ICC transforms. The journal records file sizes, metadata payloads and host and GPU peak counters.
- The darktable CPU writer supplies one RGB8 encoder input. Encoding it with the native publisher gives the measured cross-encoder ΔE2000 maximum. Native must stay below 0.5 against that same-encoder reference and below the observed coding maximum plus 0.5 against the actual darktable CPU JPEG. Darktable GPU uses the P8-61 1-in-10,000 departure rule.
- Default sharpening rows are blocked. Develop's Detail blend is a different edit from darktable's demosaic capture sharpening. The off control uses original size once per photo and backend.

Least certain before building are the OpenCL callback in the CPU shadow pipe, JPEG history acceptance by shipped darktable, and the GPU export trace on each driver. Native queue phase splits use host receipt of events. JPEG proof and metadata inspection run outside the timed samples.
