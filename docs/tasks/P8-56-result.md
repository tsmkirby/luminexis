# P8-56 One improvement pass over P8-53, P8-54 and P8-55

Source-only. **Nothing was compiled, tested, run, profiled or measured.** Every effect below is an expectation. The edits were read through for types, borrows and bounds. No WGSL was changed. Nine code commits and this report. Drop 1b before 1a, because 1b builds on it. The others are independent.

## Which exports each change covers

**Correction.** The first version of this report listed sharpened exports as finding 8, a leftover. They are the main case. An unedited photo has sharpening at 40 (`lx_core::SHARPENING_DEFAULTS`), so it leaves the graph as linear Rec.2020 through `export_opened` and `finish_linear_rec2020`. The Lab route of P8-54 and P8-55 runs only with Sharpening at 0. `--bench-export` sends no edit, so it measures the default linear route on the export pipe. P8-54's memory account describes the Lab route, which that bench does not take.

| Change | Default photo (sharpening 40) | Sharpening 0 | Presence, Defringe, extended local masks | Mask overlay |
|---|---|---|---|---|
| P8-54 band memory | Only since 1a | Bayer. X-Trans since 1a | No | Base render, since 1a |
| P8-55 band resize | Only since 1b | Yes | No, CPU resize | No, CPU resize |
| 2, whole-picture resize | Only since 1b | Yes | No, CPU resize | No, CPU resize |
| 1, JPEG encoder | Yes | Yes | Yes | Yes |
| 3, release after a batch | Yes | Yes | Yes | Yes |

Change 3 acts on the export pipe only. A photo open in Develop is exported on Develop's pipe, which is never released. If Develop still holds the identical full-size picture, the export reuses it and resizes on the CPU, as before. Bands are used above 16 MP.

## Ranked findings

| # | Finding | Where | Whose work it follows | Expected effect | State |
|---|---|---|---|---|---|
| 1a | Default exports kept the full-sensor scratch, zeroed the host picture before the first band, and used three band planes that they did not need | `lx-pipe/src/raw_prefix/gpu.rs` `render_export_linear`, `render_bands`; `gpu/pipe/native.rs` `read_export_band`; `gpu/pipe/native_lab.rs` `run_native_lab` | Sol, P8-54 | Allocations avoided on D750: 97 MB of sensor scratch plus the highlights mask, one 105 MB plane while sharpening and two while reading back (244 MB each on D850). How far the peak drops is not known | Done, 4a897c2 |
| 1b | Resized default exports read the full-size picture back and resized it on the CPU | `lx-pipe/src/raw_prefix/gpu/export_resize.rs` `resize_in_bands`, `resize_whole`; `lx-app/src/worker/native.rs` `try_gpu_export_linear` | Sol, P8-55 | At 50% on D750, 97 MB crosses the bus instead of 389 MB, and there is no full-size host picture | Done, a519972 |
| 1 | The JPEG encoder was single-threaded and held packed RGB8 plus three full planes beside the float picture and the coefficients | `ports/lx-jpeg/src/encoder.rs` `encode_rgb_rows`, `prepare_rows`; `lx-app/src/export/encode.rs` JPEG arm | Sol, P8-54 (named, not changed) | 146 MB less on D750 and 274 MB on D850 while encoding. Conversion, downsampling and DCT on all threads. Only the entropy passes stay serial | Done, 193a0a0 |
| 2 | Portrait, cropped, Color Mixer, tone equalizer and Shadows & highlights photos read back a full-size Lab picture and resized it on the CPU | `lx-pipe/src/raw_prefix/gpu/export_resize.rs` `try_render_whole_resized_lab`; `lx-app/src/export/render.rs` `try_gpu_export_lab` | Sol, P8-55 | At half size, a quarter of the pixels cross the bus, with no full-size host Lab or RGB copies (about 780 MB on D750) | Done, 8dcf3e7 |
| 3 | The export pipe keeps the whole render graph while the JPEG is encoded, and for the rest of the session | `lx-pipe/src/gpu/pipe/mod.rs` `release_frame`; `lx-app/src/export/queue.rs`; `lx-app/src/worker.rs` `Req::ReleaseExport` | Sol, P8-54 | Roughly 1 GB or more of device memory back before the last photo of a batch is encoded. Lowers the peak only if the peak is in the encode phase | Done, 5bdfc0a |
| 4 | X-Trans detail windows began at every third tile. The CFA is re-phased to the window, so any tile will do | `lx-pipe/src/raw_prefix/bayer.rs` `camera_rgb_roi` | Astra, P8-53 | On the example Loupe 36 tiles instead of 49 (about a quarter less demosaic). 100% view and pan save up to two tile rows and columns | Done, 622b161 |
| 5 | The X-Trans tile loop reduced sensor coordinates modulo 6 and copied a 32-byte hexagon per pixel, swept four planes per pixel, and branched on noise when averaging | `ports/lx-op-demosaic-xtrans/src/markesteijn.rs` `interpolate`, `render_tiles` | Astra, P8-53 | Some of the 13 ms whole-sensor gap. Also used by the 3-pass and dual modes | Done, bcc10db |
| 6 | Capture sharpening runs on every CPU Exposure frame, and its unsharp mask gathered one value from each RGBA pixel per tap | `ports/lx-op-sharpen/src/lib.rs` `sharpen_row` | Not touched by either | Part of the 18 ms filter time in the 90 ms drag frame of P8-32 round 5 (4.4 MP). It will not close the 227 ms gap alone | Done, e1a7412 |
| 7 | JPEG histogram and bit writing are serial | `ports/lx-jpeg/src/encoder/huffman.rs` `sequential` | Neither | Design below | Proposed |
| 8 | Presence, Defringe and mask exports still resize on the CPU | `lx-app/src/worker/native.rs` `export_opened` | Neither | Design below | Proposed |
| 9 | CPU Fit strips write three checkpoint planes and an output, about 750 MB per 11.7 MP frame | `raw_prefix/stock/strips.rs` `render_default` | Astra, P8-53 | Needs the measurement below | Proposed |
| 10 | Each sharpening tile allocates and zeroes several buffers of about 630 KB | `lx-pipe/src/sharpening.rs` `render_tiles` | Neither | Needs the measurement below | Proposed |

## Why the results should not change

- **1a.** Capture sharpening needs its Lab input, its output and three scalar planes per band. The exit conversion overwrites the working plane anyway, so that plane now holds the Lab input. The final Lab round trip stays, in place and with the same shader functions. `one_shot` is an explicit argument. Develop passes `false` and keeps its buffers and passes. Its only change is that the host picture is allocated after the first band.
- **1b.** The order is unchanged: sharpening at full size, the round trip, then Lanczos3 on linear Rec.2020. The resized output is not converted to Lab. The input extent is the whole picture, as in `finish_linear_rec2020`, not the negotiated extent of the Lab route. The band halos (160 rows, 54 on X-Trans) already cover demosaic and sharpening, because full-size renders publish the same rows. Resize taps must lie inside those rows, or the planner adds overlap.
- **1.** A strip is a whole number of MCU rows, so edge replication happens only in the last strip, as before. The same converter, downsampler and transform run on each strip. Smoothing (quality below 80) reads across strips and keeps the packed path. `prepare_rows` has one `unsafe` `set_len`, reached only if every strip was counted after writing all its blocks. A skipped strip is an error, not uninitialised data.
- **2.** The finished frame goes through the passes that P8-55 uses for bands, as a single band. A plan the GPU does not cover is resized on the CPU from the same render. `try_render_resized_lab` and its fallback assertions are unchanged. `LX_EXPORT_CPU_FINALSCALE=1` still selects the CPU.
- **3.** Pipelines and the caller's sensor upload stay. The Develop pipe is never released. Within a batch nothing is released between photos.
- **4.** Tile origins, tile size and the trailing edge keep their full-frame positions. Only whole tiles before the window are dropped. The app adds a 64-pixel halo for X-Trans, more than the 12 or 17 pixel border plus the sharpening halo.
- **5, 6.** Each pixel keeps its order of operations. In the averaging, a masked +0.0 cannot change a sum that starts at +0.0.

## Bugs and compile errors

None found in P8-53, P8-54 or P8-55, by reading only. Checked: slice lifetimes and the three-row ring in `derivatives`, the scratch pool, `strip_processor`, `take_packed_ping` accounting and the re-created ping, the renamed finalscale parameter in Rust and WGSL, `pack_plan_rows`, and the in-place Lab conversion's bindings and 128-byte layout. The two authors' changes meet only in the export graph and do not conflict.

## Already good, left alone

- `develop_block` in `ports/lx-op-sharpen/src/capture.rs` works on fixed arrays.
- The staging slots in `read_rows` are bounded.
- The green-pair loop in `interpolate` writes planes 2 and 3 in FDC mode, so it was not reordered.
- Per chunk, `read_resized_export_band` packs the horizontal plan again and submits separately. One or two chunks per band make this too small to matter.

## Proposals

**7. Parallel entropy coding.** Pass the `run` callback of `encode_rgb_rows` to `sequential`. Count symbols per group of MCU rows, seeding each group with the last DC values of the previous group, and add the integer histograms. Then code each group into its own unstuffed bit buffer, and join them serially with a bit shift and 0xFF stuffing. The bytes stay the same. Do it if `encode=` in the stage line is still a large part of an export.

**8. Presence, Defringe and masks.** They finish on a full-size host picture. Passing the export pipe to `finish_linear_rec2020` would use the existing `eval_finalscale`, but uploads that picture again. Drawn masks that run inside the GPU graph are already covered by 1a and 1b.

**Also open.** Whole-picture exports (cropped, portrait) still store the camera and prefix checkpoints, which an export does not need. Dropping them slows the next Develop frame when Develop's pipe is used, so measure first.

**9 and 10. Continuous Exposure drag.** The cause of 227 ms per update is still unknown. Run the traced sweep below first.
- If stock strips dominate, compare a build that skips the checkpoint planes during a drag and rebuilds them on release.
- If the sharpening filter dominates, lend each worker one scratch set in `render_tiles`, as P8-53 does for X-Trans tiles.
- If neither does, the time is in repaint and upload at 5760x3240, outside this work.

## To run later

One job at a time, from the worktree root, when the PC is free. Stop on any failure.

```powershell
$p856 = 'D:/Dev-temp/luminexis/P8-56'
New-Item -ItemType Directory -Force -Path $p856 | Out-Null
$env:CARGO_TARGET_DIR = "$p856/target"
$env:LX_DATA = "$p856/lx-data"
$env:LX_THREADS = '32'
$env:OMP_NUM_THREADS = '32'
$env:LX_XTRANS_FIXTURE_ROOT = 'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-xtrans\target'
$photos = (Resolve-Path -LiteralPath @('bench/work/corpus/d750.nef', 'bench/work/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF')).Path
$before = Get-FileHash -LiteralPath $photos
cargo test --offline --locked --release --manifest-path ports/lx-jpeg/Cargo.toml
cargo test --offline --locked --release --manifest-path ports/lx-op-sharpen/Cargo.toml
cargo test --offline --locked --release --manifest-path ports/lx-op-demosaic-xtrans/Cargo.toml
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_resized_export -- --test-threads=1 --nocapture
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test stock_cache --test sharpening_twin --test xtrans_twin -- --test-threads=1
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test p839_xtrans_bands --test gpu_stage_cache -- --test-threads=1
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --lib export -- --test-threads=1
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app
```

New tests: `rows_give_the_same_bytes_as_a_packed_picture`, `a_skipped_strip_is_an_error`, `windows_at_any_tile_step_match_the_full_frame`, `whole_picture_edits_resize_on_the_gpu_like_the_host`, `a_released_frame_renders_again_with_the_same_pixels`. For default sharpening: `one_shot_sharpened_bands_hold_less_and_keep_every_bit`, `sharpened_exports_resize_on_the_gpu_like_the_host`, and `default_photo_resized_export_uses_the_gpu_finalscale`, which fails if a default photo stops using the GPU resize.

```powershell
$lx = "$p856/target/release/lx-app.exe"
$env:LX_PIPE_STAGE_MS = '1'
$env:LX_PIPE_MEMORY = '1'
# Default sharpening, linear route
& $lx --bench-export $photos[0] "$p856/default-original"
$env:LX_BENCH_EXPORT_PERCENT = '50'
& $lx --bench-export $photos[0] "$p856/default-half"
$env:LX_EXPORT_CPU_FINALSCALE = '1'
& $lx --bench-export $photos[0] "$p856/default-half-host"
Remove-Item Env:LX_EXPORT_CPU_FINALSCALE
# Sharpening 0, Lab route
$env:LX_BENCH_EXPORT_SHARPENING = '0'
& $lx --bench-export $photos[0] "$p856/zero-half"
Remove-Item Env:LX_BENCH_EXPORT_PERCENT
& $lx --bench-export $photos[0] "$p856/zero-original"
Remove-Item Env:LX_BENCH_EXPORT_SHARPENING, Env:LX_PIPE_MEMORY
$env:LX_BENCH_W = '3840'; $env:LX_BENCH_H = '2160'; $env:LX_BENCH_SCALE = '1.5'
$env:LX_BENCH_CONTINUOUS = '1'; $env:LX_FIT_TIMELINE = '1'
& $lx --bench-fit-drag $photos[0]
Remove-Item Env:LX_BENCH_CONTINUOUS, Env:LX_FIT_TIMELINE, Env:LX_PIPE_STAGE_MS
Compare-Object $before (Get-FileHash -LiteralPath $photos) -Property Path,Hash
```

- **Routes.** At 50%, default sharpening must log `finalscale=gpu linear` and sharpening 0 `finalscale=gpu`. The sharpening-0 bench decodes the RAW once before the timer starts, so the file is already cached. Compare its times and peaks only with each other.
- **Memory.** Take peak private bytes with the `bench/p844` `process_memory` wrapper in the P8-55 report, before and after each of 193a0a0, 5bdfc0a, 4a897c2 and a519972. Use default sharpening for all four, and sharpening 0 as a separate series. If the peak did not move for the first two, it is in the render phase, not the encoder.
- **Repeat exports.** If `--bench-export` sends one photo per batch, every sample after the first now allocates the graph again. Compare render times with 5bdfc0a reverted, and drop that commit if single exports get slower without a lower peak.
- **X-T5.** Run the Loupe, zoom and pan commands in the P8-53 report at bcc10db and 622b161, and its whole-sensor example at e1a7412 and bcc10db.
- **Portrait and cropped.** Export one of each at 50% with and without `LX_EXPORT_CPU_FINALSCALE=1`. With default sharpening the log says `finalscale=gpu linear`, with sharpening 0 `finalscale=gpu whole`.
