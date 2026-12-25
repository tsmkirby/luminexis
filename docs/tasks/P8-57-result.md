# P8-57 Second improvement pass: the gaps still open

Source-only. **Nothing was compiled, tested, run, profiled or measured.** Every effect below is an expectation, computed from the source or from older measurements that are named. Eleven code commits and this report, on `p857-opus-open-gaps`. MB are decimal. No WGSL was changed.

## 1. The slow CPU Exposure drag

### What the 4.4 updates/s figure is

It comes from P8-32 **round 4** (median gap 234 ms), when one update took 265 ms from input to paint. Round 5 brought that to 218 ms, and round 6 added the AVX2 mixer, sigmoid and balance kernels, the vector cube root and tiled sharpening. The continuous sweep was not measured again after round 4. At round-5 code about 5.4 updates/s is expected, and more at round 6. **So the first step is to measure it again, not to trust 227 ms.**

### Is the cost proportional to pixels?

Yes. Round-5 medians on the D750 are 25.0 ms (1080p), 43.6 (1440p), 89.0 (4K, 4.4 MP) and 217.6 (5760x3240, 11.7 MP): about 19.4 ms per megapixel plus 4 ms. There is no sign of a single stall. The 4.4 MP frame (89.8 ms) was stock pipeline 40.7, sharpening 27.1, display encoding 1.8, hash 0.7, and 19.5 for the rest: software repaint, polling and freeing memory.

### One update

`control_live` -> `Req::Render` (one per tick, the worker keeps the newest) -> `Document::canvas` -> `native_sharpened_fit` -> `strips::render_default` with Exposure inside the walk -> `Edit::develop` -> display encoding and hash -> `Msg::Frame` -> Slint repaints the whole 18.7 MP window in software. The demosaiced camera picture is cached and nothing before Exposure is repeated. Worker and painter overlap, so the worker sets the rate.

### Bytes per frame at 11.7 MP (one RGBA float plane = 187 MB)

| Item | Before | After | Needed by the drag |
|---|---|---|---|
| Read camera plane | 187 | 187 | Yes |
| Write colorin (Lab) checkpoint | 187 | 0 | No |
| Write mixer and sigmoid checkpoints | 373 | 373 | No, only by a later edit |
| Write stock output | 187, fresh pages | 187, reused | Yes |
| Sharpening tile planes | about 470-650, allocated and zeroed per tile | one set per thread | Only as cache-sized scratch |
| Write sharpened picture | 187, fresh pages | 187, reused | Yes |
| Write display pixels | 47, fresh, filled by one thread first | 47, reused | Yes |
| Fresh (page-faulted) in total | about 420 plus tile planes | near 0 after two frames | No |

Page faults cost about 37 ms per 389 MB here (P8-43 C10), and freeing about 9 ms.

### What was changed

| Finding | Where | Expected at 11.7 MP | Commit |
|---|---|---|---|
| Every sharpening tile allocated and zeroed its planes | `lx-pipe/src/sharpening.rs` `render_tiles`, `Scratch` | up to 30 ms, the least certain | e883557 |
| Exposure drags wrote a Lab plane that costs as much to keep as to recompute | `raw_prefix/stock/strips.rs` `render_default` | 5-8 ms | eb90b01 |
| Contrast and Saturation left the strip walk | same | Drags with either set stay on the fast walk | eb90b01 |
| Stock output, sharpened picture and display pixels were fresh each frame | `lx-app/src/worker/recycle.rs` | 45-60 ms | 48e4699 |

Recycled memory (up to two spare frames) is freed one second after the last request. A frame that anyone still reads is never reused. The picture during a drag is the picture after release. Other edits still find the mixer and sigmoid checkpoints. White balance and other edits before the mixer restart from the camera plane.

### Proposed, needs a measurement

- **Drop the mixer and sigmoid checkpoints during a live drag** and rebuild them when idle. P8-43 measured no gain, but before the arithmetic got faster. Run command A with both `checkpoint(!transient)` lines set to `false`. If the median falls by more than 8 ms, build it. Otherwise close it.
- **Write 8-bit display pixels inside the sharpening tiles** and make the float picture only when asked for. P8-43 C6 measured no gain (43.8 against 41.6 ms). Reopen only if `encode` in the stage lines exceeds 8 ms.

## 2. Peak memory of a default original-size JPEG

Full sensor 6032x4032 (D750) and 8288x5520 (D850). Graph planes are the size of a band: 105 MB on D750, 244 before and 146 after on D850. "Before" is the code after P8-56.

| Phase | Alive | D750 before / after | D850 before / after |
|---|---|---|---|
| Decode, upload | File bytes, decoder image, host mosaic (49 / 92) | small | small |
| First sensor prefix | Host mosaic, GPU mosaic, upload staging, two sensor planes (97 / 183 each), highlights mask (65-454 / 122-856) | 500-800, same | 800-1540, same |
| **Band N (peak)** | Mosaics, recovered sensor, about 9.25 then 7.25 planes, staging 50, partials 67, host picture | **1660-1700 / 1100-1200** | **3400-3600 / 1700** |
| Readback, conversion | As band N. The rows are now converted from mapped memory | in band N | in band N |
| Encoding | Host picture, coefficients (146 / 274), stream. Graph released | below band N | below band N |
| File write | Stream | small | small |

The host picture was float (389 / 732) and is now RGB8 (73 / 137). The account covers what the source allocates. Another 1 GB or more of driver, pipeline and process memory is not visible in it.

**Expected peak, if device memory counts as private bytes: D750 3.3 -> about 2.8 GB, D850 5.2 -> about 3.4 GB.** The 3.3 and 5.2 GB predate P8-54 and P8-56, so part of the drop may already have been there. darktable: 2.7 and 4.4. The D750 may still be slightly above it.

| Finding | Where | Commit |
|---|---|---|
| Sharpening took a new plane, and the camera plane stayed alive under the tail | `gpu/pipe/mod.rs` `recycle_images_plane`, `gpu/pipe/native_lab.rs` | 4206413 |
| D850 bands were 1840 rows high. Now 7 of 1104, for 5% more rendered rows | `raw_prefix/gpu.rs` `export_sensor_bands` | 6fe0eb4 |
| A full float picture was built for a file that needs 8 bits | `raw_prefix/gpu.rs` `render_export_rows`, `export/render.rs` `Rgb8Rows` | f2d87ac |

Left: the host mosaic stays for the CPU fallback (49 / 92 MB), staging stays allocated (50 MB), and the D850 prefix with a dense highlights mask (up to 1540 MB) is now close behind the band phase.

## 3. Resized exports

- **Mask overlays: done (4ae229b).** The composite ends on the GPU, so it is resized there before the readback. The base picture is still read back and uploaded once, because mask coverage needs host pixels.
- **Texture, Clarity, Dehaze: not added.** The GPU twins end in a host Lab picture, and default sharpening then runs on the CPU.
- **Defringe and extended local masks: not added.** The last step writes the host picture.
- **Would an upload pay?** It moves 389 MB (D750) or 732 MB (D850), as much as the readback, to replace the CPU scaler. The 161 ms in P8-55 is a whole render with host resize, not the scaler alone, so it does not answer this. Time `lx_op_finalscale::process` in `finish_linear_rec2020` at 50%. If it takes more than 100 ms on D750, try the upload. The better fix is to sharpen on the GPU after these steps and resize there.

## 4. The rest of P8-56

- **Parallel JPEG entropy coding: done (db70518).** Symbols are counted per group of rows. The counts give each group its exact starting bit, so the groups are coded in parallel and joined with at most one shared byte per seam. Used only for optimised tables without restart markers and from 8192 MCUs, through `encode_rgb_rows`.
- **Whole-picture checkpoints: done (f73f0af).** Cropped, rotated and Color Mixer exports on the export pipe keep no camera, prefix or pre-tail plane: up to 3 x 389 MB on D750. Bands give up the same buffers.
- **Export that reuses Develop's held picture and resizes on the CPU: open.** A GPU resize needs an upload or a new render. Decide with the measurement in section 3.

## Which routes each change covers

| Change | Default photo | Sharpening 0 | Presence, Defringe, local masks | Overlay |
|---|---|---|---|---|
| Tile scratch, frame reuse (Develop, CPU) | Yes | Stock output only | No | No |
| No colorin plane (Develop, CPU) | Yes | Yes | No | Base |
| Fewer band planes | Yes | Camera plane only | No | Base |
| Lower bands | Yes, Bayer | Yes, Bayer | No | Base |
| RGB8 rows | JPEG, original size, over 16 MP, no output sharpening | No | No | No |
| GPU overlay resize | - | - | No | Yes |
| Parallel entropy coding | Yes | Yes | Yes | Yes |
| No whole-picture checkpoints | If cropped, rotated or mixed | Same | No | Base |

## Bugs

- **Fixed, bd7523f.** A whole-picture resized export consumes the finished frame. If the same picture was exported again on a pipe that kept its keys, the clean plan returned early and the export failed with "no native frame". From P8-56 finding 2. `whole_picture_edits_resize_on_the_gpu_like_the_host` repeats exports on one pipe and may have hit it.
- **Hardened, eb90b01.** `stock.rs` could store pixels resumed from a later stage as the colorin result.
- The P8-56 drag command lacks `LX_GPU=off`, so the GPU could sharpen in it.
- No compile errors were found in P8-53 to P8-56 by reading.

## To run later

One job at a time, when the PC is free. This worktree has no `bench/work`, so the tests need it. Never delete the worktree while a junction to it exists. Start with A: it shows where the time goes, and needs only the app.

```powershell
$p857 = 'D:/Dev-temp/luminexis/P8-57'
New-Item -ItemType Directory -Force -Path $p857 | Out-Null
$env:CARGO_TARGET_DIR = "$p857/target"; $env:LX_DATA = "$p857/lx-data"
$env:LX_THREADS = '32'; $env:OMP_NUM_THREADS = '32'
$corpus = 'C:/Dev/LUMINEXIS/bench/work/corpus'
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app
# A. Continuous Exposure drag, about 10 s of sweep
$env:LX_GPU = 'off'; $env:LX_BENCH_W = '3840'; $env:LX_BENCH_H = '2160'; $env:LX_BENCH_SCALE = '1.5'
$env:LX_BENCH_CONTINUOUS = '1'; $env:LX_FIT_TIMELINE = '1'; $env:LX_PIPE_STAGE_MS = '1'
& "$p857/target/release/lx-app.exe" --bench-fit-drag "$corpus/d750.nef"
Remove-Item Env:LX_GPU, Env:LX_BENCH_CONTINUOUS, Env:LX_FIT_TIMELINE
# B. Tests, crate by crate
cargo test --offline --locked --release --manifest-path ports/lx-jpeg/Cargo.toml
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib -- --test-threads=1
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test stock_cache --test gpu_resized_export --test sharpening_twin -- --test-threads=1 --nocapture
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --lib -- --test-threads=1
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --test cpu_drag_memory -- --test-threads=1 --nocapture
# C. Export
$env:LX_PIPE_MEMORY = '1'
& "$p857/target/release/lx-app.exe" --bench-export "$corpus/d750.nef" "$p857/d750"
```

- **A.** In each `fit-worker` line compare `gap_ms`, `work_ms` and `faults`. Run it at 9ad3910 too, where `faults` is missing. After the first frames `faults` should be a few thousand, not over 100000. If it stays high, 48e4699 or e883557 does not work as intended. If `gap_ms` is well above `work_ms`, the painter sets the rate and worker savings do not show.
- **C.** Repeat with the D850 file behind the 5.2 GB figure. Take peaks with the `bench/p844` `process_memory` wrapper from the P8-55 report, at 9ad3910 and at the tip. The log must say `backend=gpu rgb8`. If the D850 render gets more than 5% slower, weigh 6fe0eb4 against its memory.
- **JPEG.** Compare file hashes and `encode=` before and after db70518.
- **Originals.** Compare the hashes of the RAW files before and after.

Proposed README/STATUS text, after measurement only: "CPU Exposure drags reuse frame memory. Default JPEG exports are converted band by band."
