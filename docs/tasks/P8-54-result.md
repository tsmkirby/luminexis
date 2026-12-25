# P8-54 · Bayer GPU export memory

Source-only pass on the `p837-export-gpu` starting tree. The reported private-memory comparison is D750 3.3 vs 2.7 GB and D850 5.2 vs 4.4 GB (LUMINEXIS vs darktable 5.6.2). Those are supplied baselines. No new private-memory samples, timings, parity values or hashes were collected. No build, test, benchmark, executable or GUI was launched. No task scratch or `target/` output was created (0 MB generated).

## Memory account before the edits

This is the cold offscreen queue path (`headless::run_export_bench` → `worker::Document::export` → `render_native_export` → `NativeGpuSourceCache::render_lab` → `render_bands`), original-size JPEG q95, unrotated default Bayer history with RCD and opposed highlights. Figures are decimal MB and describe allocation payloads. `N = W × H` uses the full sensor dimensions from `P1-02-result.md` and the zero crops for these Nikon entries in `ports/lx-rawspeed/data/cameras.xml`. `S` is width rounded up to 16 pixels and `B` is the band height selected by `band_rows`; here `S = W`. Confirm the actual input dimensions and route in `LX_PIPE_MEMORY` for each run.

| Geometry | D750 | D850 |
| --- | ---: | ---: |
| Full sensor | 6032 × 4032 | 8288 × 5520 |
| Selected band | 6032 × 1088, five bands | 8288 × 1840, four bands |
| Full RGBA32F `16N` | 389.1 MB | 732.0 MB |
| Packed band `P = 16WB`, padded band `A = 16SB` | 105.0 MB each | 244.0 MB each |

### From decode through the first opposed-highlights pass

| Allocation | Formula | D750 MB | D850 MB | Lifetime and source |
| --- | --- | ---: | ---: | --- |
| Compressed NEF bytes | File length | Unknown | Unknown | `raw_input/source.rs::open` reads the file and owns the bytes until import returns. Neither these bytes nor the decoder are retained by `RawSource`. EXIF can read source metadata separately during encoding. |
| Decoder image and decoder work | Decoder pitch × raw height, typically at least `2N`, plus decoder-specific scratch | ≥48.6 + scratch | ≥91.5 + scratch | `raw_input.rs::decode_rawspeed` owns the decoder and its image while collecting metadata and constructing `RawInput`. This ends before GPU upload. |
| Host Bayer samples | `2N` | 48.6 | 91.5 | `RawInput::from_image` supplies tightly packed `MosaicU16`. The cold export document drops this after render and before the queue encodes. An opened Develop document retains it for edits and CPU fallback. |
| Packed GPU `native RAW source` | `align16(2N)` | 48.6 | 91.5 | `upload_native_raw_samples` allocates, uploads and transfers pool accounting to the source cache. `NativeInput` also holds a handle. Transfer is outside the pool budget. Last handle drops on source replacement or pipe teardown. Queue upload staging can temporarily add the same payload. |
| GPU `native rawprepare`, then recovered sensor | `align16(4N)` | 97.3 | 183.0 | `native_raw_prefix` writes rawprepare into `a` and later writes highlights back into it. `native_camera_input` stores `a` as `recovered_sensor` and subsequent bands borrow it. `set_sensor_key` retires it to the pool when the source or relevant history changes. |
| GPU `native temperature` | `align16(4N)` | 97.3 | 183.0 | `native_raw_prefix` writes `b`, consumed by highlights. Previously recycled to the exact-size idle pool before returning `a`. |
| GPU `native highlights mask` | See below | 65.0 / 162.3 / 454.5 | 122.2 / 305.2 / 856.1 | `native_raw_prefix` lends it to `dispatch_highlights`, whose last pass reconstructs `a`. Previously recycled immediately after submission, leaving the lease idle. |
| Host stitch image | `16N` | 389.1 | 732.0 | `render_bands` originally allocated before the first band was prepared. Readback copies only interiors into it. It moves through Lab-to-output-profile conversion into the queue and stays through encoding. Fresh zero-page commitment and resident page timing are allocator/OS dependent. |

Mask sizes are base, gathered, then compact. In `rawside.rs::hl_eval_mask_bytes`, `M = round_up(W / 3, 8) × round_up(H / 3, 8)` with integer divisions. Base is `align16(24M)`. Gathered is `align16(base + 4N)`. Compact adds `32 × 3 × ceil(ceil(ceil(H / 32) × W / 128) / 8) × 4096`. Device binding limits and the partials fit check choose between them. This is allocation size, including reserved space, independent of how much the reference-order shader touches. The recovered sensor, source and temperature are distinct allocations.

### During the band graph and interior readback

| Buffer or vector | Formula | D750 MB | D850 MB | Lifetime and source |
| --- | --- | ---: | ---: | --- |
| `geometry-dst` RCD mosaic window | `4WB` | 26.3 | 61.0 | `native_bayer_export_buffer` crops from `recovered_sensor` and recycles the window after RCD. For these 1:1, phase-aligned extents the input and output windows have the same size. |
| `rcd rgba` / `working` | `P` / `A` | 105.0 | 244.0 | RCD output moves into `Images.source` as `working` for packed identity orientation. `ensure_images` also creates an initial `working` lease on first size setup; `replace_graph_source` recycles that lease or the preceding band's source. Only count distinct allocations. A padded or flipped input needs a separate oriented `geometry-dst`. |
| `rcd scratch` and reciprocal table | `32 × 112² × 9 × 4` plus 8192 bytes | 14.5 | 14.5 | `rcd_buffer` recycles the batch workspace after dispatch. The reciprocal buffer is per call and its GPU lifetime follows submitted work. |
| `exposure-out` | `A` | 105.0 | 244.0 | `ensure_images`; can exchange leases with `sharpen-out`. Released on image resize or pipe teardown. |
| `colorin-out` | `A` | 105.0 | 244.0 | `prepare_raw_graph` allocates it for active Color Input. Recycled by `release_colorin` on graph or size change. Native Bayer runs rawprepare and highlights through `native_raw_prefix`, so the RGBA raw-prefix pair and RGBA highlights mask are not extra Bayer band planes. |
| `channelmixerrgb-out` if active | `A` | 105.0 | 244.0 | `prepare_cmte` → `alloc_cm_out`, retained in `Images` until released or resized. |
| `sharpen-out` stage copy | `A` | 105.0 | 244.0 | `prepare_history_sharpen` creates a stage destination even for a bypass where the graph schedules it. `fold_sharpen_into_exposure` recycles the old exposure lease, which can be reused later in the band. Capture sharpen and the extra classic-sharpen Lab/line workspaces do not belong to this Lab detail-window graph. |
| `basecurve-out`, `sigmoid-out`, `tail-ping` | `3A` | 315.0 | 732.0 | `alloc_tail` keeps all three stage destinations, including bypasses. Owned by `Images` through readback on the original path. Released on resize or pipe teardown. |
| `display-out` | `4WB` | 26.3 | 61.0 | `alloc_tail` creates the compatibility buffer even though native linear output skips display. Released with `Images`. No native display texture or native display readback on this path. |
| `geometry-dst` from finalscale | `P` | 105.0 | 244.0 | `run_native_inner` uses the identity geometry shader to copy packed `tail-ping` into `native_scaled`. This slot is recycled by native source replacement, or when another scaled result replaces it. |
| `export band Lab` | `P` | 105.0 | 244.0 | `read_native_band` converts scaled RGB to Lab on the GPU, maps only requested rows and recycles the Lab plane on return. |
| Mapped row staging | `3 × (16 << 20)` | 50.3 | 50.3 | `read_rows` keeps three slots for these interiors (fewer for short reads). Mapped views borrow the slots, with no second CPU float picture. Staging is outside the pool and kept in `linear_readback` until reclaimed or the pipe drops. |
| Persistent GPU storage, small transient uploads, and GPU query staging | `GpuMemory::auxiliary_bytes` plus lazily created resources and per-dispatch parameters | ≥67.1 + auxiliary | ≥67.1 + auxiliary | The fixed `highlights-partials` buffer alone is 64 MiB. `RawSide::new`, `GpuPipe::with_core`, `Twins` and `Cmte` own the Color Input LUT, gain/CFA/chroma/dummy buffers, stage LUTs and parameter buffers; timestamp data use two 272-byte buffers if enabled. The initial LUT host vector drops after pipe initialization. Bind groups can hold leases through their commands. The warm worker can also have a separately prewarmed pipe. |
| Host plan/metadata vectors | `16 × number_of_bands` bytes for the band vector (80/64 bytes); other sizes depend on entries and assets | <0.001 for band vector | <0.001 for band vector | `render_bands` drops the list on return. History controls, report/timing vectors, highlight steps, stage parameters, profiles and readback queue entries are released at their call boundaries or with the document/pipe. Nikon default history has no enabled geometry masks or spatial follow-on module in the supported Lab band graph. |

These are leases and are not additive highs. The pool matches by byte size and usage, so e.g. an old `working` plane can serve a later destination. `transient_frame` already disables camera, prefix and pre-tail checkpoints. `Pool::recycle` makes a buffer idle and does not free it unless the budget requires eviction. The 3 GiB (`3221.2 MB`) budget evicts only idle buffers and excludes the source-cache upload, row staging, auxiliary resources and other devices. Small bands on a large sensor can leave a full-size highlights mask and temperature buffer idle for the entire band loop. Later texture/memory activity from a loaded Develop document is a separate case and cannot be inferred from this cold job.

### After readback and while encoding

| Allocation | Formula | D750 MB | D850 MB | Lifetime and source |
| --- | --- | ---: | ---: | --- |
| RGBA float image | `16N` | 389.1 | 732.0 | `resize_export_lab` returns the input at original size. With identity Grade and no output sharpening, `render_native_export_stages_on` converts in place and moves the image through the queue. `publish` and `encode::write` borrow it. Queue can still use it for add-to-library. |
| Native encoder packed RGB8 | `3N` | 73.0 | 137.2 | `pack_rgb8` allocates it and `encode_rgb` borrows it. It lives through the JPEG arm. |
| JPEG q95 auto 4:4:4 Y, Cb and Cr byte planes | `3N` | 73.0 | 137.2 | `ports/lx-jpeg/src/encoder.rs::prepare_packed` creates three planes through `Converter::planes`; they overlap the coefficient allocations and drop before entropy coding. |
| JPEG q95 4:4:4 quantized DCT coefficients | `3 × ceil(W / 8) × ceil(H / 8) × 64 × 2` | 145.9 | 274.5 | `samples::blocks` prepares one vector per component. They remain for optimized Huffman and output scan and drop with the encoder. Small sample blocks, transform state, component descriptors and Huffman tables accompany them. |
| JPEG stream, EXIF/XMP/ICC/IPTC and file buffering | Stream capacity depends on photo and Vec growth; writer starts with the standard buffer; markers/tables depend on metadata | Unknown | Unknown | `Stream` grows during entropy coding, and `encode::write` keeps the result through file write. `Exif::from_source`, metadata serialization and ICC profile construction hold source-dependent packets. Temporary publication uses a file, followed by sync and no-clobber persist. |
| GPU resources carried into encode | Last held band leases, recovered mosaic, raw input handle, idle pool, row staging and auxiliaries above | Phase-dependent | Phase-dependent | The thread-local export pipe survives the render and the queue encodes on another thread. Host source lifetime ends on the cold path, but the wgpu resources already counted above can overlap encoder memory. |

The default encode has one full float picture. Optional resize overlaps source and destination (`16N + 16N_out`) during scale. Optional Grade/output sharpen can allocate a new `16N_out` colorout destination and a `16N_out` intermediate for each active operation, plus the sharpen implementation's scratch. PNG can overlap `3N_out` or `6N_out` packed bytes with filtered rows and deflate buffers. TIFF can retain packed strips or whole packed RGB (`3/6/12 × N_out`, depending on depth and compression). These are different workloads and were not used to justify the Bayer Lab changes. P837's special linear, local/Presence, Defringe and fallback paths were left outside the change.

### Why the sum cannot predict private commit

The CPU decoder, first full-sensor GPU prefix, last band/readback and JPEG preparation have different live sets. Vulkan/wgpu allocation granularity, freed blocks retained by suballocators, queue upload staging lifetime, driver and shader caches, additional app/worker state and thread/heap commitment are unknown. Dedicated and shared GPU bytes cannot be added to Windows process private commit as though they were the same counter. The source cannot identify which phase set the supplied high-water mark or how much released device payload was charged to private commit.

### darktable 5.6.2 source comparison

Read the shipped build's source checkout under `C:/Dev/LUMINEXIS/spikes/s4_dt_build/src`. `src/develop/pixelpipe_hb.c::dt_dev_pixelpipe_init_export` creates an export pixelpipe with zero initial cache entries. The recursive pipe obtains intermediates through the cache, releases OpenCL input/output objects around handoff or fallback, and cleans the export cache at teardown. Zero initial entries do not imply zero footprint. `src/iop/demosaic.c::process_cl` conditionally allocates the green-equilibrated `4N` image (97.3/183.0 MB), full `16N` intermediate if not direct, and `4WT`/`16WT` tile planes if tiled, where `T` depends on the device and processing parameters. Dual mode can add two `16WT` planes. It releases these at the end of the module or on error. `src/iop/highlights.c::process_cl` dispatches opposed reconstruction through its own auxiliaries. The actual OpenCL cache, reduction scratch, tile choice and private commit for these runs remain unknown.

`src/imageio/imageio.c` keeps the pixelpipe output for `format->write_image`. The q95 JPEG path can read the pipe's 8-bit packed four-channel output (`4N`: 97.3/183.0 MB). `src/imageio/format/jpeg.c::write_image` packs only `3W` bytes (0.018/0.025 MB) into libjpeg scanline input and frees the row after writing. Libjpeg's internal optimized-encoder allocations, OpenCL and driver caches remain separate. This is a concrete host-lifetime difference from LUMINEXIS, whose q95 JPEG path retains floats, a packed RGB frame and codec preparation buffers together.

## Independent changes

| Piece | Before → after, named allocation | D750 MB | D850 MB | Wall time before → after |
| --- | --- | ---: | ---: | --- |
| 1. Retire full-sensor scratch after the last highlights use | Immediately after the prefix, temperature and mask become dropped leases instead of pool idle. Peak during the prefix still includes both. | 162.3–551.8 → 0 | 305.2–1039.1 → 0 | Unmeasured. Expect one possible earlier pool wait on the next new allocation and no extra shader work. Repeated cold sources may allocate the mask again instead of reusing it. |
| 2. Allocate stitch image at first readback | Full host output during first GPU band preparation and dispatch moves to the readback boundary. | 389.1 → 0 at prefix | 732.0 → 0 at prefix | Unmeasured. Expect unchanged allocation count and copy work. Zero initialization occurs later. |
| 3. Move the packed ping into `native_scaled` | For identity finalscale on tightly packed RGB bands, remove the geometry copy destination. Padded/scaled bands follow the same geometry path as before. | 105.0 → 0 | 244.0 → 0 | Unmeasured. Expect to save one identity dispatch and its device copy per eligible band. A previously idle exact-size lease could have serviced the copy, so the pool peak delta can be smaller than one plane. |

1. `lx-pipe/src/raw_prefix/gpu.rs::render_bands`, `gpu/pipe/mod.rs::GpuPipe`, `gpu/pipe/native.rs::run_sensor_band`, `gpu/pipe/rawside.rs::native_raw_prefix`. The scoped Bayer Lab band flag is cleared on successful and failed runs. The queued work retains its GPU references, and the pool's existing poll-on-drop mechanism handles the next new allocation. The recovered sensor remains eligible for reuse. Drop this piece independently by reverting the `retire_scratch` branches in `native_raw_prefix`.
2. `lx-pipe/src/raw_prefix/gpu.rs::render_bands`. Delay just the Bayer Lab stitch allocation. Keep the original total length and the original interior ranges. The band-height limit is a single `MAX_BAYER_BAND_ROWS = 1856` constant in `sensor_bands`, with the existing grid, halo and value. Drop this piece by restoring the eager output allocation.
3. `lx-pipe/src/gpu/pipe/native.rs::run_native_inner`. Move ownership from `Images.ping` and invalidate its bind groups and suffix readiness. The packed identity geometry shader copies `u32` words with no arithmetic. The existing Lab conversion and row readback still execute. Drop this piece by reverting the `take_packed_ping` branch and suffix assignment. The shared band flag can go away only if both pieces 1 and 3 are dropped.

Added `bayer_lab_band_reclaims_scratch_and_matches_the_copy_path_bit_for_bit` in `raw_prefix/gpu.rs`. It compares three overlapping Nikon windows between the ordinary transient graph and the memory path, covering packed and padded rows and a second packed band after source reuse. It checks fewer pool bytes on the first band and exact float bits for all sampled rows. Reviewed all Rust edits twice from source for type inference, ownership, cancellation/error propagation, and extents. No new OS-specific code or dependencies. Develop, unbanded export and the P837-specific render paths keep their existing policy.

## To run later

Use the pinned x64 Windows build and all 32 workers. Restore the normal compiler settings only after the owner authorizes building. Run one command/job at a time with timeout 590 seconds for measurements. Put all scratch, isolated comparison binaries and exports under the P8-54 root on D:. Use the integrator's already staged baseline binaries for main and the P837 parent, or build those checkouts sequentially with the same options/target location and save only their `lx-app.exe` in separate subdirectories. Never rebuild the shared bridge. Prehash originals before the commands that read them and repeat the hashes afterward.

From the workspace root in PowerShell, with the normal wrapper restored:

```powershell
$p854 = 'D:/Dev-temp/luminexis/P8-54'
$env:CARGO_TARGET_DIR = "$p854/target"
$env:LX_THREADS = '32'
$env:OMP_NUM_THREADS = '32'
$env:LX_DATA = "$p854/lx-data"
$photos = Get-ChildItem -LiteralPath 'C:/Dev/LUMINEXIS_data/corpus/nikon' -File |
    Where-Object { $_.Name -in @('Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF', 'Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF') }
$guard = @($photos.FullName) + @((Resolve-Path -LiteralPath @(
    'bench/work/corpus/d750.nef',
    'bench/work/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF'
)).Path)
Get-FileHash -LiteralPath $guard | Export-Csv "$p854/sources-before.csv" -NoTypeInformation
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --example export_compare
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib bayer_lab_band_reclaims_scratch_and_matches_the_copy_path_bit_for_bit
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib sensor_bands_partition
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_resized_export
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --lib p837_export_gpu
```

Expected selected counts are 1 exact-bit regression, 2 band partition tests, 1 resized export test and 3 P837 tests. Hash any additional corpus files those suites use before and after running them. If passing these targeted checks, run the normal full suites for `lx-pipe` and `lx-app` under the same offline/release options. Retain existing assertions. Repeat the exact-bit regression with `LX_THREADS=1` and `LX_THREADS=8` as dedicated invariance checks, then restore 32 for measurement. Repeat the Vulkan result under the normal Metal build/fixture flow when available.

For identical private-byte accounting on both programs, use the existing Windows helper `bench/p844/process_memory.py::process_peaks`. The recipe below calls it in fresh child processes, times both from launch through exit and uses the actual offscreen queue entrypoint. Run one warmup and five fresh processes per photo and backend with identical launch conditions. Confirm `backend=gpu` and band usage on the native jobs, OpenCL is enabled and the GPU completes the relevant process on the darktable job, and output dimensions match. A fallback or dimension mismatch invalidates the timing comparison. Use darktable's original size, sRGB perceptual, q95 auto JPEG, 300 dpi and metadata enabled. Do not use `--disable-opencl` on the OpenCL reference. A second darktable run with `--disable-opencl` immediately after `--core` checks which backend is fastest.

```powershell
$env:P854_ROOT = $p854
$env:P854_RAW = ($photos | Where-Object Name -like '*D750*').FullName
$env:P854_LX = "$p854/target/release/lx-app.exe"
$env:P854_LABEL = 'patch-d750-01'
@'
import os, pathlib, subprocess, sys, time
sys.path.insert(0, 'bench/p844')
from process_memory import process_peaks
root = pathlib.Path(os.environ['P854_ROOT'])
raw = os.environ['P854_RAW']
label = os.environ['P854_LABEL']
out = root / label
out.mkdir()
dt = pathlib.Path('C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe')
if label.startswith('dt-'):
    command = [str(dt), raw, str(out / 'photo.jpg'), '--hq', 'true',
               '--icc-type', 'SRGB', '--icc-intent', 'PERCEPTUAL', '--core']
    if label.startswith('dt-cpu-'):
        command += ['--disable-opencl']
    command += ['--configdir', str(root / 'dt-config'), '--cachedir', str(root / 'dt-cache'),
                '--library', ':memory:', '--conf', 'write_sidecar_files=never',
                '--conf', 'plugins/imageio/format/jpeg/quality=95',
                '--conf', 'plugins/imageio/format/jpeg/subsample=0',
                '--conf', 'metadata/resolution=300']
    if os.environ.get('LX_PIPE_MEMORY'):
        command += ['-d', 'opencl']
else:
    command = [os.environ['P854_LX'], '--bench-export', raw, str(out)]
with (out / 'run.log').open('wb') as log:
    start = time.perf_counter()
    with subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
                          creationflags=0x08000000) as child:
        try:
            peaks = process_peaks(child, monitor_gpu=False)
        except BaseException:
            child.kill()
            raise
        wall_ms = (time.perf_counter() - start) * 1000
        if child.returncode:
            raise SystemExit(child.returncode)
print(label, f'wall_ms={wall_ms:.2f}', peaks)
'@ | C:/msys64/ucrt64/bin/python.exe -
```

Switch `P854_RAW`, `P854_LX` and `P854_LABEL` for each iteration. Use `dt-opencl-*` and `dt-cpu-*` for darktable. For traced diagnostic repeats set `LX_PIPE_MEMORY=1` and `LX_PIPE_STAGE_MS=1` and inspect `pool_live`, `pool_idle`, `pool_peak`, `allocator`, `readback`, `host_output`, native `export_ms` and JPEG pack/encode/write times. Leave both trace flags unset for timed rows. Use the same `peak_private_commit / 1_000_000` report for both programs, record median and maximum, and keep wall milliseconds and peak working set separate. Device or driver attribution needs separate WDDM/allocator samples. The previously supplied peaks would require about 600 MB and 800 MB reductions if their accounting and configuration match this run.

Use `Get-FileHash -Algorithm SHA256 -LiteralPath <main-jpeg>,<parent-jpeg>,<patch-jpeg>` for the file hashes. The encoder can write time-dependent ICC metadata, so check byte identity of the decoded pictures too with `& "$p854/target/release/examples/export_compare.exe" <main-jpeg> <patch-jpeg>` and repeat against the parent JPEG. Expect zero differing samples for both camera rows, including all seam rows. Record full hashes, sample counts and maximum absolute error. Repeat the native measurement with each independent piece omitted to get MB and ms for that piece. Then run `Get-FileHash -LiteralPath $guard | Export-Csv "$p854/sources-after.csv" -NoTypeInformation` and `Compare-Object (Import-Csv "$p854/sources-before.csv") (Import-Csv "$p854/sources-after.csv") -Property Path,Hash`. Keep logs and hashes, discard the expendable renders and scratch, and record the remaining target size.

| Camera | Given before private | Given darktable private / target | Patch private | Main / parent / patch / darktable wall ms | Main / parent / patch hashes |
| --- | ---: | ---: | ---: | --- | --- |
| D750 | 3.3 GB | 2.7 GB | Pending | Pending | Pending |
| D850 | 5.2 GB | 4.4 GB | Pending | Pending | Pending |

Accept wall time at most `1.03 × main` and at most the fastest matching darktable row. Develop timing still requires the usual real-app offscreen gate. The blockers for claiming either camera meets the target are the owner's no-run instruction and the absence of benchmark numbers from the modified tree. If the gap remains and the traced peak is during encoding, first revisit ownership of the float image across `pack_rgb8` and the no-clobber publication retry. If it is during band processing and remains after these lifetime edits, try `MAX_BAYER_BAND_ROWS` alone and report chosen height, count, rendered rows, seam hashes and the time cost. The maximum has not been changed here.

## Proposed STATUS row

| P8-54 | Lower memory use for Bayer GPU export | Verification pending | Retire full-sensor highlights scratch before band processing, allocate the host stitch image at readback, and reuse the packed band output for identity finalscale. [Details](tasks/P8-54-result.md) |

## Proposed README text

Large Bayer exports process overlapping sensor bands. The GPU releases full-sensor highlight scratch after reconstruction, and packed bands can pass directly to the Lab conversion and readback.
