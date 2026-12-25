# P8-58 Closing the four open gaps

## Measured afterwards (2026-12-25)

This replaces every "not compiled or tested" note below and in P8-53 to P8-57.

- It compiled without changes. Five new tests failed because of their own setup (crop not added to the history, a wrong Color Equalizer field) and pass after ec2537c. No tolerance changed.
- The `lx-pipe` and `lx-app` suites and the `lx-jpeg`, `lx-libraw`, X-Trans, sharpen and sigmoid suites pass. Not run: three `highlights_modes_twin` tests, whose captures are missing on this computer, and `map_workspace`, which needs its own feature.
- `rawspeed_inputs`: 77 exact, 2 lossy Fuji and 2 IIQ Sv2 exact to LibRaw, 6 rejected by both, 0 differences.
- **Gaps 1 and 2 were dropped** (both commits reverted). Upload and GPU resize took 143-309 ms, the host finalscale 43-60 ms.
- Export, median of three after a first run, `main` against this branch: D750 1450 / 1129 ms and 3.88 / 2.32 GB, D850 2425 / 1718 ms and 5.98 / 3.29 GB, X-T5 1289 / 912 ms and 6.01 / 3.98 GB. D750 and D850 pictures are identical.
- 50% export with the GPU / host resize of P8-56: D750 846 / 917 ms, D850 1140 / 1334 ms.
- CPU drag 5760x3240, D750, p50 of 20, two runs each, `main` / branch in ms: Exposure 298-305 / 245-246, Contrast 387-389 / 339-341, Saturation 382-389 / 329-333, Highlights 252-257 / 210-213, Sharpening 173-174 / 133-134.
- Continuous sweep: 4.5 updates a second. The guess in P8-57 that the old 4.4 was stale was wrong. Page faults fell to a few thousand per frame; what is left is arithmetic.

Source-only. **Nothing was compiled, tested, run or measured.** The checks were made by reading. Six code commits and this report, on `p858-opus-close-gaps`. Sizes are decimal. Effects are expectations.

| Gap | State | Commit |
|---|---|---|
| 1. Resized exports with Presence, Defringe or extended local masks | Resize on the GPU, after an upload | c0fd2f8 (needs 3f331ac) |
| 2. Exports of a picture that Develop holds | Resize on the GPU, after an upload | 3f331ac |
| 3. Shadows & Highlights above 8,192 px | Works up to 134 MP | 5bc9dca |
| 3. Clarity above 8,192 px | Works up to 134 MP | aa5861e |
| 3. Texture and Dehaze above 8,192 px | Works up to 134 MP | ea18a65 |
| 4. Two IIQ Sv2 files | Routed through the LibRaw port | bd2317c |

Each commit can be dropped on its own, except that c0fd2f8 uses `resize_host_linear` from 3f331ac.

## 1. Exports whose last step runs on the CPU

The last step really is on the host. Presence and extended local masks walk the CPU stock pipeline, where only single stages visit the GPU, and default sharpening follows on the CPU. Defringe computes its chroma on the GPU but writes the picture on the host. There is no finished device buffer to keep.

So the finished picture is uploaded and resized there (`Document::finish_full_size` in `lx-app/src/worker/native.rs`). It goes up in overlapping bands of at most 256 MB, and only the small result comes back. The taps are planned over the whole picture, so a band seam changes nothing. This also covers exports whose render fell back to the CPU.

The host finalscale still runs for enlargements, reductions below about 2.3% (over 256 taps), `LX_GPU=off`, `LX_EXPORT_CPU_FINALSCALE`, and any GPU error.

**Not proven to be faster.** The upload is 389 MB on D750 and 732 MB on D850. The number that decides is `finalscale=gpu upload ... in` in the log against `lx_op_finalscale::process` at 50%. If the upload is not faster on D750, drop c0fd2f8.

**Not done:** sharpening these pictures on the GPU before the resize. It would use the same upload and also replace the CPU sharpening, so it is the next step if the upload pays.

## 2. A picture that Develop holds

`render_export_linear` returned the held picture at full size. It now resizes it with the same banded upload. Develop's frame, caches, plan keys and held picture are not touched. A plan that does not fit, or an error, still returns the held picture for the host resize.

The upload was chosen because a held picture over 16 MP was rendered in sensor bands, so no whole frame is left on the device, and rendering again costs more than uploading.

## 3. Pictures above 8,192 px

The limit was a constant in three places, not a device limit. All these filters use storage buffers with 32-bit indices. The real limit is one RGBA float plane in one binding: 2^31-1 bytes, or **134.2 MP**, on Vulkan and DX12. The rest of the GPU pipeline has the same limit. Larger pictures still use the CPU, so a **150 MP picture (2.42 GB per plane) does not run on the GPU**.

| Peak device memory of one filter | 45 MP | 60 MP | 100 MP | 150 MP |
|---|---|---|---|---|
| Shadows & Highlights, Gaussian | 2.2 GB | 2.9 | 4.9 | CPU |
| Texture | 2.9 | 3.9 | 6.5 | CPU |
| Clarity, Local Laplacian | 3.0 | 3.8 | 7.1 | CPU |
| Dehaze | 2.3 | 3.0 | 5.0 | CPU |

These figures are computed from the buffer sizes. They leave out the rest of the graph, upload staging, and the input that Clarity and Dehaze each keep for the next edit (16 bytes per pixel each). Presence also needs one host-visible readback of 16 bytes per pixel. A device with too little memory reports an error and the CPU takes over, as before.

- **Shadows & Highlights.** Only the constant changed. Its work was already split into short submissions.
- **Clarity.** The seven-layer route would need 12 GB at 100 MP, and its first buffer passes 2 GB at about 76 MP. Above 8,192 px one remapped pyramid is built at a time. The two products a pixel needs are kept and added in the old order, so the arithmetic is the same.
- **Texture.** Above 8,192 px each band is added to the output at once, so one detail plane serves all bands. There is no wavelet cache at that size: a strength change filters again.
- **Dehaze.** It was already tiled. Above 8,192 px each row of tiles is its own submission, to stay clear of the driver's time limit.

No picture is processed in separate tiles that were not there before, so no new seams are possible. Pictures up to 8,192 px keep their route. Clarity's shader functions were split up for reuse, with the same operations.

**Left:** `upload_proof_input` in `soft_proof.rs` still has the constant. Only its test and benchmark use it. The OpenCL-order Dehaze twin (`eval_hazeremoval`, tests only) still ends at about 33 MP, because it binds four planes at once.

## 4. IIQ Sv2

The row decoder already existed in `ports/lx-libraw` but the app did not call it. RawSpeed keeps the camera, crop and matrix, and LibRaw's decoder and sensor correction (black, quadrant curves, flat field, defects) supply the mosaic.

- Black is 0 after the correction. White is `cameras.xml` white x 4 minus black, which is LibRaw's `0xfffc - black`.
- This deliberately leaves out two LibRaw quirks: a maximum of 65535, and 0x3fff for Leaf.
- **Unknown:** whether that white level looks right. Compare the Credo 40 Sv2 file with the Credo 40 IIQ L file next to it: same sensor, size, black and corrections.
- darktable does not open these files, so there is no darktable picture to compare with. The comparison tools that list them as rejected describe darktable and were left alone.

## Tests written, not run

| Test | Checks |
|---|---|
| `shadhi_twin::long_sides_match_the_cpu` | Both algorithms, up to 11,648 px in each direction |
| `local_contrast_twin::long_sides_match_the_cpu` | Clarity's one-pyramid route and the bilateral grid |
| `presence_twin::develop_presence_matches_the_cpu_on_long_sides` | Texture and Dehaze. Needs no captures |
| `gpu_resized_export::a_held_picture_resizes_on_the_gpu_without_a_render` | Pixels, no new render, Develop's Fit and held picture unchanged |
| `gpu_resized_export::a_large_host_picture_resizes_in_bands` | 60 MP and a tall 47 MP picture against the host |
| `export_resize::host_band_planner_covers_large_pictures` | Bands and taps up to 151 MP, no GPU |
| `p837_export_gpu::edits_finished_on_the_cpu_resize_on_the_gpu` | Texture, Clarity, Dehaze, Defringe and local contrast at 50% and 31% |
| `rawspeed_inputs::iiq_sv2_files_open_with_their_sensor_correction` | The two real files, with hashes before and after |
| `lx-libraw` unit tests | A row with values worked out by hand, a synthetic Sv2 file, damaged files |

## Least certain

1. The new shader entry points `remap_terms`, `sum_plane` and `sum_lab`, also through the DX12 and SPIR-V precision passes.
2. The IIQ white level.
3. Whether the 1e-5 gates hold on the long synthetic pictures. Same arithmetic, but never tried at this length.
4. Whether the upload in gap 1 is faster than the host resize.

## Run first

One job at a time, when the PC is free. This worktree has no `bench/work`, so the tests need it. Never delete the worktree while a junction to it exists.

```powershell
$p858 = 'D:/Dev-temp/luminexis/P8-58'
New-Item -ItemType Directory -Force -Path $p858 | Out-Null
$env:CARGO_TARGET_DIR = "$p858/target"; $env:LX_DATA = "$p858/lx-data"
$env:LX_THREADS = '32'; $env:OMP_NUM_THREADS = '32'
$m = 'luminexis/Cargo.toml'
# 1. Does it build
cargo build --offline --locked --release --manifest-path $m -p lx-app
# 2. IIQ decoder
cargo test --offline --locked --release --manifest-path ports/lx-libraw/Cargo.toml
cargo test --offline --locked --release --manifest-path $m -p lx-pipe --test rawspeed_inputs iiq_sv2 -- --test-threads=1 --nocapture
# 3. Long pictures, then the old sizes
cargo test --offline --locked --release --manifest-path $m -p lx-pipe --test shadhi_twin --test local_contrast_twin -- --test-threads=1 --nocapture
cargo test --offline --locked --release --manifest-path $m -p lx-pipe --test presence_twin long_sides -- --test-threads=1 --nocapture
# 4. Resizing
cargo test --offline --locked --release --manifest-path $m -p lx-pipe --lib band_planner -- --test-threads=1
cargo test --offline --locked --release --manifest-path $m -p lx-pipe --test gpu_resized_export -- --test-threads=1 --nocapture
cargo test --offline --locked --release --manifest-path $m -p lx-app --lib p837_export_gpu -- --test-threads=1 --nocapture
# 5. Everything else
cargo test --offline --locked --release --manifest-path $m -p lx-pipe -- --test-threads=1
cargo test --offline --locked --release --manifest-path $m -p lx-app --lib -- --test-threads=1
```

The other two `presence_twin` tests need `P534_ORACLE_DIR`. After step 4, compare the `finalscale=gpu upload` times in the `p837_export_gpu` output with the host finalscale. Then open both IIQ files in the app and compare the Credo 40 pair by eye.
