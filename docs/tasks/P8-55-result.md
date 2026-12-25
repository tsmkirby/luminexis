# P8-55 · Resized GPU exports

## Queue to encoder and previous copies

`export/queue.rs::run` sends `Req::ExportFrame`, then moves the returned image to `export::publish` → `encode::write`. `NativeDoc::export_opened` selects the normal Lab export or the existing Presence, mask, Defringe and capture-sharpening routes. The normal route is `render_native_export_stages_on` → `try_gpu_export_lab` → `NativeGpuSourceCache::render_lab` → `resize_export_lab` → grade/output sharpening/colorout → encoder.

Let `W×H` be the processed extent, `I×J` finalscale's negotiated input, `U×V` output, and `B` the height of one sensor window. RGBA32F costs 16 bytes per pixel. These are source-derived payload sizes, excluding allocator padding and activity internal to individual photo operators.

- Decode supplies one full RAW sample plane. The cached upload uses `align16(2×sensor_samples)` for U16 or `align16(4×sensor_samples)` for F32. Opposed highlights uses full-sensor GPU scalar planes at four bytes per sample and keeps one recovered scalar plane for subsequent windows. Extracting a sensor band copies `4WB` bytes on the device. There is no full RAW CPU staging pass in the resize tail.
- The band graph uses band-height RGBA planes. Padding for an unaligned width uses `16×align16(W)×B` per padded plane. Identity finalscale packs the native tail into `16WB` bytes unless P8-54's Bayer packed-ping handoff applies. RGB→Lab used another `16WB` conversion plane on each rendered band, overlap included. The unbanded route uses the same formulas with `B=H`, including any full-size geometry and Lab-module scratch its history requires.
- `read_rows` copies the published interiors through at most three staging slots of up to 16 MiB each at photo strides. Over the export it copied `16WH` bytes into mapped staging, then copied the same `16WH` bytes into the host stitch image. Unbanded Lab export performs the same two transfers over the whole frame.
- `resize_export_lab` compacts rows in place when `I<W` (up to `16I(J−1)` bytes), converts `16IJ` bytes of Lab to a new `16IJ` working buffer, then drops Lab. CPU Lanczos3 reads working RGB and writes a separate `16UV` buffer. CPU RGB→Lab reads that buffer and reuses the working allocation for `16UV` output. The original working capacity can remain until encoding.
- CPU colorout uses the output-size allocation in place when grade and output sharpening are off. The other branch allocates `16UV` for colorout plus one `16UV` scratch per enabled grade/sharpen pass. The encoder works on output dimensions, with RGB packing where required (JPEG/RGB8 `3UV`, RGB16 `6UV`, RGB float `12UV`, or per-strip equivalents). Queue handoff moves image ownership. Source file and metadata reads use read-only handles.

At 50%, D750 `6032×4032 → 3016×2016` moves 389,136,384 bytes on each old Lab transfer versus 97,284,096 on each new transfer. X-T5 `7728×5152 → 3864×2576` is 637,034,496 versus 159,258,624 bytes. Those are payload counts, not timings. The source establishes the removed copies and CPU passes. It cannot apportion the reported 117 ms difference among staging waits, host copying, color conversions, interpolation, and changed graph work.

## Changes by piece

1. `lx-pipe/src/gpu/pipe/finalscale.rs` (`pack_plan_rows`, `finalscale_export_rows`, `dispatch_finalscale`) and `gpu/finalscale.wgsl` take a source row offset and a rebased vertical plan. Preview and existing GPU scale callers supply a zero offset.
2. `lx-pipe/src/gpu/pipe/native_lab.rs` (`lab_pipeline`, `convert_export_lab_in_place`), `gpu/native_lab_reference*.wgsl`, `gpu/export_lab_convert.wgsl`, and `gpu/pipe/native.rs` (`read_resized_export_band`) share the existing reference conversion math. A packed resident band is consumed in place. Its Lab boundary and the Lab→working-RGB conversion precede filtering, and working RGB→Lab follows it. The encoder still receives the result of CPU colorout.
3. `lx-pipe/src/raw_prefix/gpu/export_resize.rs` (`try_render_resized_lab`, `assign_rows`) and `raw_prefix/gpu.rs` (band constants) plan the windows and output chunks before rendering. `lx-app/src/export/render.rs::try_gpu_export_lab` selects the route and retains the fallback. `LX_EXPORT_CPU_FINALSCALE=1` selects the previous GPU-render/host-resize path for comparisons.
4. `lx-app/src/headless.rs::run_export_bench` accepts `LX_BENCH_EXPORT_PERCENT` through the normal offscreen queue. `lx-pipe/tests/gpu_resized_export.rs` adds resident-versus-CPU-finalscale and fallback checks. The planner test in `export_resize.rs` checks every tap across both sensor grids.

## Seams and memory

darktable 5.6.2 `src/iop/finalscale.c::modify_roi_in/process/process_cl` uses export ROI resampling in working RGB. `src/common/iop_order.c` places finalscale before colorout in the current RAW order. `src/common/interpolation.c::_prepare_resampling_plan` uses replicated edges and at most `ceil(6/s)` Lanczos3 taps for a downscale `s` (12 at 0.5, 20 at 0.31). The port's plan supplies actual clipped indices and tap weights using the same input extent as the existing CPU export resize. Each result row goes to one window containing the full tap range, after excluding its unsafe margins. Replication happens at the negotiated image edge only.

Bayer starts remain on the 736-row grid with 160 trusted-margin rows; X-Trans stays on the 96-row grid with 54. The planner first tries the existing windows. If a tap range crosses a gap, it tries a smaller step using additional overlap while keeping the same maximum window height. Each stripe horizontally filters only the source rows its vertical taps reference. The two temporary planes together are capped at the size of the old Lab conversion plane for that band and retired after use. The only host image on the new path is `16UV`; only scaled Lab reaches staging. Actual driver and process peaks need measurement.

## Fallbacks

Fit, Long Edge, Short Edge, Percent and Megapixels all use the existing isotropic `Size::dimensions`. Original and unity/clamped requests keep the original route. Upscaling is allowed when requested and uses CPU finalscale, as does a downscale exceeding 256 taps or the band/binding budget. Crop, nonidentity flip/rotation, Fuji diagonal `rotatepixels`, edited rawprepare crop, and histories outside the pointwise sensor-window contract keep the prior route because the window planner does not map their output tap footprints through geometry or neighborhood operations. The special worker routes listed above keep their current finishing policy. CPU-only or traced exports still use the CPU graph. No dependency or platform-specific code was added. Metal execution remains unverified, and the existing standalone export pipe selects Vulkan.

## To run later

Verification now: code and WGSL read through twice, 0 builds, 0 tests, 0 timed runs. No photos opened and no scratch outputs created. The existing `target/` was left alone and its size was not measured under the write-only instruction.

After compilation is authorized, use the normal compiler wrapper. Run commands sequentially, offscreen, with 32 workers. Stop and record any job exceeding 10 minutes and leave the shipped bridge alone. From the worktree root in PowerShell:

```powershell
$p855 = 'D:/Dev-temp/luminexis/P8-55'
$env:CARGO_TARGET_DIR = "$p855/target"
$env:LX_DATA = "$p855/lx-data"
$env:LX_THREADS = '32'
$env:OMP_NUM_THREADS = '32'
$photos = (Resolve-Path -LiteralPath @('bench/work/corpus/d750.nef', 'bench/work/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF')).Path
$before = Get-FileHash -LiteralPath $photos
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib export_band_planner_covers_global_taps_at_every_seam
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_resized_export -- --test-threads=1 --nocapture
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test geometry_twin finalscale -- --test-threads=1
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib sensor_bands_partition
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app
```

Expected counts are 1 planner, 3 resized export tests, 2 geometry finalscale tests, and 2 existing partition tests. `--test-threads=1` serializes test cases while each uses 32 workers. Compare six new resident/CPU-finalscale pairs (two CFAs × three scales, odd output sizes, all rows) at max linear error ≤1e-5. Check the seven fallback/identity selections. Repeat `--test gpu_resized_export resident_bands_match_cpu_finalscale -- --nocapture` with `LX_THREADS=1` and `LX_THREADS=8`, compare per-route bit hashes, then restore 32. Use `WGPU_BACKEND=metal` for the new tests on macOS; the existing RAW upload also requires the adapter's shader-f64 capability.

```powershell
$env:LX_BENCH_EXPORT_PERCENT = '50'
$lx = "$p855/target/release/lx-app.exe"
foreach ($i in 0..5) {
    foreach ($camera in 0..1) {
        $env:LX_EXPORT_CPU_FINALSCALE = '1'
        & $lx --bench-export $photos[$camera] "$p855/host-$camera-$i"
        Remove-Item Env:LX_EXPORT_CPU_FINALSCALE
        & $lx --bench-export $photos[$camera] "$p855/gpu-$camera-$i"
    }
}
Remove-Item Env:LX_BENCH_EXPORT_PERCENT
& $lx --bench-export $photos[0] "$p855/original"
Compare-Object $before (Get-FileHash -LiteralPath $photos) -Property Path,Hash
```

Use sample 0 as warmup. Record median and max `finalscale=host/gpu` render durations and `export_ms`. For peak private commit, peak working set, WDDM dedicated/shared bytes and external wall time, use this offscreen wrapper for both apps. Repeat once with `LX_PIPE_MEMORY=1` and `LX_PIPE_STAGE_MS=1` to capture `pool_peak`, allocator, staging, `host_output`, and encoder splits.

```powershell
$env:LX_BENCH_EXPORT_PERCENT = '50'
$env:P855_COMMAND = ConvertTo-Json -Compress -InputObject @($lx,'--bench-export',$photos[0],"$p855/peak-d750")
@'
import json, os, subprocess, sys, time
sys.path.insert(0, 'bench/p844')
from process_memory import process_peaks
start = time.perf_counter()
with subprocess.Popen(json.loads(os.environ['P855_COMMAND']), creationflags=0x08000000) as child:
    try:
        print(process_peaks(child, monitor_gpu=True))
    except BaseException:
        child.kill()
        raise
    print('wall_ms', (time.perf_counter()-start)*1000)
    sys.exit(child.returncode)
'@ | C:/msys64/ucrt64/bin/python.exe -B -
```

Use the same wrapper with `P855_COMMAND` set to the installed darktable-cli invocation from [P8-54](P8-54-result.md), adding `--width 3016 --height 2016` for D750 or `--width 3864 --height 2576` for X-T5 before `--core`. For the CPU pass use `monitor_gpu=False` and `--disable-opencl`. Compare external wall medians and verify dimensions. Keep logs and hashes on D:, discard expendable renders and report remaining target size. Repeat the source hash comparison after the last run.

| Render case | Supplied render time | P8-55 expectation | Evidence pending |
| --- | ---: | --- | --- |
| D750 50%, former ordering | 44 ms | Historical context | — |
| D750 50%, corrected host finalscale | 161 ms | GPU finalscale is expected to reduce render time | GPU/host medians, error and peaks |
| X-T5 50% | — | GPU finalscale is expected to reduce host traffic and render time | Same measurements plus sensor-band acceptance |
| Original size | — | Timing is expected to stay within run variation | Unchanged route and decoded pixel comparison |

Remaining gates are Vulkan/Metal parity, real queue speed, and peak memory relative to the previous route. All require the deferred build and runs. Geometry-aware banding and upscale memory limits need separate work before those cases can use resident finalscale.

## Proposed STATUS row

| P8-55 | Resized GPU export | Verification pending | Eligible Bayer and X-Trans downscales use resident finalscale before colorout. [Details](tasks/P8-55-result.md) |

## Proposed README text

Eligible Bayer and X-Trans downscaled exports resample on the GPU before colorout and transfer only the output-size image for encoding.

## Integrator's note

Read through, not compiled. The gap is only partly closed: the new route needs an uncropped, unrotated photo whose edits all work on single pixels. Portrait photos (stored with a turn), crops, and edits such as Color Mixer, tone equalizer, Shadows &
highlights and sharpening still resize on the CPU. Those histories already render without sensor bands, so the follow-up is to scale the finished whole picture on the GPU before readback, once this route has passed its tests.
