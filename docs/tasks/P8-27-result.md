# P8-27 result: masked export on the GPU

Worktree `C:\Dev\LUMINEXIS-maskexport`, branch `p827-mask-export`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-27\target` and `--offline`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt. No Windows-only dependency was added.

## Causes: what still sent an export to the CPU

These are the conditions in today's source, masked or not.

| Condition | File:line | Closed here? |
|---|---|---|
| Presence active | `lx-app/src/worker/native.rs:490-492` | No. Presence still stays on the CPU export path. |
| `LX_GPU=off` | `native.rs:494-496`, `export/render.rs:198-199` | No. Intentional CPU fallback. |
| Overlay masks (`!uses_mask_history` and `masks::active`) rendered the unmasked GPU frame, then composited on the CPU | `native.rs:769-782` (before this change) | Yes. Overlay composite now runs on the GPU. |
| Native mask history (grouped drawn, or any local adjustment) skipped the drawn GPU graph and used the Lab export path with `gpu_masks=false` | `native.rs:797-804` then `gpu.rs:988-996` (`set_native_exposure_history`, CPU mask blend after a GPU readback) | Yes for grouped drawn exposure. Extended local adjustments still fail the GPU graph (below). |
| Defringe | `native.rs:789-790` | No. |
| History has no GPU twin | `raw_prefix/gpu.rs:51-58`, `export/render.rs:201-206` | No. |
| `LX_EXPORT_TRACE_STAGES` | `export/render.rs:195-196` | No. |
| X-Trans (`filters == 9`) | `raw_prefix/gpu.rs:608-609` | No. Camera type. |
| `rotatepixels` enabled (straighten) | `raw_prefix/gpu.rs:611-612` | No. |
| Not a Bayer or X-Trans mosaic, or four-colour Bayer | `raw_prefix/gpu.rs:640-643` | No. Camera type. |
| Bayer source stages disabled | `raw_prefix/gpu.rs:649-661` | No. |
| Working profile is not linear Rec.2020 | `raw_prefix/gpu.rs:698-699` | No. Profiles. |
| Planned crop without RCD | `raw_prefix/gpu.rs:709-710` | No. Crop. |
| Filmic together with another tone mapper | `raw_prefix/gpu.rs:830-831` | No. |
| Non-exposure instance with `priority != 0` | `raw_prefix/gpu.rs:863-867` | No. Blend / duplicate instances. |
| Blend on a non-exposure stage | `raw_prefix/gpu.rs:869`, `raw_prefix.rs:662-669` | No, except exposure blends on the drawn GPU path. |
| Lens plus drawn GPU masks | `raw_prefix/gpu.rs:1010` | No. Lens. Native mask registration also refuses lens, rotatepixels and crop (`masks/native.rs:258-264`). |
| Drawn exposure history the grouped GPU path cannot take | `raw_prefix/gpu.rs:1010-1013`, `gpu/pipe/native_masks/grouped.rs:153-169` | Partially. Circle, ellipse, path, groups, invert and opacity stay on the GPU. Parametric, raster and non-normal blend modes still return false. |
| GPU init or device failure, or shared-device check | `native.rs:525-539`, `native.rs:762` | No. CPU fallback remains. |
| Scaled export size | `export/render.rs:177-186` | Unmasked Lab export already accepts a Fit size. Masked export still renders Original linear Rec.2020, then `finish_linear_rec2020` scales, matching the previous CPU masked finish. |
| Full renders above 16 MP with masks skipped sensor bands | `raw_prefix/gpu.rs:357` (`!gpu_masks`) | Yes, when `supports_detail_window` is true. |

`uses_mask_history` (`native.rs:740-749`) is true for grouped drawn exposure/sharpening (`masks/native.rs:27-42`) or any local adjustment (`masks/native.rs:15-23`). A simple circle, gradient, range or AI mask with only exposure stays on the overlay route.

## Changes

1. **Overlay masks on GPU export.** After the unmasked linear GPU frame, `masks/gpu_export.rs` rebuilds the same CPU coverage as `apply_cached` (drawn, gradient, shape, colour and tone range, AI raster, brush, add/subtract/intersect, invert, opacity, feather, refine) and blends exposure on the export pipe. Local sharpening still uses the CPU compositor so the picture stays the CPU overlay result. Failure falls back to that CPU compositor, then to a full CPU render.

2. **Native mask history on GPU export.** `export_opened` now calls `try_gpu_export_linear` for mask history, which uses `render_shared_drawn_display`. Grouped circle/ellipse/path exposure therefore uses the same GPU coverage and blend as Develop.

3. **Sensor bands for masked graphs.** Full renders above 16 MP may band when `gpu_masks` is set. Each band keeps the sensor origin on the drawn-mask ROI (`gpu.rs` prepare path) and `render_window` passes `gpu_masks` through. Halo remains 160 rows. Overlay masks band the unmasked frame first, then composite the assembled picture, so mask feather does not depend on the band halo.

CPU fallback is unchanged when the graphics card is missing or the GPU path returns an error.

## What the test showed

Command, release, one process, D750 `bench/work/corpus/d750.nef` hashed before and after:

```
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --lib masked_gpu_export_matches_cpu_picture_and_band_seams -- --nocapture --test-threads=1
```

The isolated child logged `Native Export: backend=gpu` (and `backend=gpu masks` on the overlay cases). `LX_GPU=off` was the CPU oracle.

| Case | Size | max abs | max 16-bit code | seam rows 1472/2944/4416 |
|---|---|---|---|---|
| Circle + exposure | 6032×4032 | 2.92e-6 | 1 | 1.79e-6 |
| Linear gradient + exposure | 6032×4032 | 1.61e-6 | 1 | 1.01e-6 |
| Parametric range + exposure | 6032×4032 | 2.26e-6 | 1 | 1.49e-6 |
| Grouped circle, ellipse, subtract path | 6032×4032 | 1.79e-6 | 1 | 1.13e-6 |

All four cases are within 1e-5 linear and 1 code at 16 bit. Original hash unchanged. `lx-pipe` unit test `raw_prefix::gpu::sensor_bands_partition_every_row_with_phase_and_halo` passed.

Also: `cargo check --offline -p lx-pipe -p lx-app --tests`.

## Unproven

- Speed against darktable for the same masked edit. This run did not time export.
- Private memory of a masked 45 MP export against the 8.0 GB cap.
- AI rasters, brush, colour range, intersect and refine were not separate cases in the targeted test. They share the overlay coverage path that the circle, gradient and parametric cases exercised.
- Extended local adjustments on a mask (contrast, local WB, and the rest of `adjustments.local`) still take native history. The GPU graph still rejects blends on non-exposure stages (`require_unblended`).
- Banded grouped masks on a camera whose history fails `supports_detail_window` (non-identity flip, crop, lens, straighten, X-Trans) still render the full frame.
- macOS/Metal was not built. The new compositor uses wgpu only.

## What the tester must measure

On the real Native export path, offscreen, originals hashed:

1. Full-size JPEG of the D750 with a mask and an exposure edit, GPU vs `LX_GPU=off`, and against darktable 5.6.2 for the same masked edit. Record wall time. Unmasked GPU export was 1.3 s (24 MP) and 2.2 s (45 MP); the old masked CPU export was 6.2 s against darktable 2.1 s.
2. The same for gradient, colour/tone range, AI, grouped, and add/subtract/intersect with feather.
3. Masked 45 MP export private memory, with `LX_PIPE_MEMORY=1` to confirm sensor bands. Cap 8.0 GB. Check band rows for seams.
4. GPU vs CPU picture on those cases: max abs ≤ 1e-5 or 1 code at 16 bit.
5. `LX_GPU=off` and a forced GPU failure still export on the CPU.

## Remaining items

- Extended local mask adjustments on the GPU. Blocker: `require_unblended` rejects blended non-exposure stages.
- Defringe, Presence, straighten, lens, X-Trans and four-colour exports. Blocker: existing CPU-only routes listed above.
- Speed and 45 MP memory. Blocker: this job was not allowed to run benchmark series or memory captures.

## Proposed STATUS row

| P8-27 | Masked export on the GPU | Done, with recorded leftovers | Overlay masks (drawn, gradient, range, AI, brush, groups) composite on the GPU after the unmasked export frame. Grouped drawn exposure uses the Develop GPU mask graph. Full renders above 16 MP may use sensor bands. D750 GPU vs CPU: max abs 2.92e-6, 1 code at 16 bit. Speed, 45 MP memory, and local non-exposure mask adjustments remain for the tester and the next task. [P8-27](tasks/P8-27-result.md) |

## Proposed README text

Masked exports now follow the Develop GPU path. A mask with an exposure edit renders on the graphics card, including drawn shapes, gradients, range masks, AI masks and groups. The CPU renderer remains the fallback when the graphics card is missing or the GPU path cannot take the edit.
