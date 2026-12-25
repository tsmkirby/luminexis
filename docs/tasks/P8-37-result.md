# P8-37 result: remaining CPU-only render routes

Worktree `C:\Dev\LUMINEXIS-exportgpu`, branch `p837-export-gpu`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-37\target` and `--offline`. Rendering was offscreen. The shared `dtbridge.dll` was not rebuilt. No Windows-only dependency was added. `docs/STATUS.md` and `README.md` were not edited.

## Develop GPU map (before writing twins)

| Case | Develop already on GPU? | Where |
|---|---|---|
| Presence (Texture, Clarity, Dehaze) | Yes for Fit and full. 100% zoom and Loupe use the full frame because `detail_region_eligible` is false. | Fit: `lx-app/src/worker/native.rs:248-252`, `:307-311`. Full/Loupe: `native.rs:458-459` → `presence_photo` `:690-717` → `native_gpu.rs:68-77` → `PresencePreview::render` `lx-pipe/src/raw_prefix/stock.rs:163-173`. Twins: `gpu/pipe/presence.rs:274` `develop_atrous`, `:423` `develop_clarity`, `:476` `develop_hazeremoval`. |
| Defringe | Hybrid. Develop rendered the picture, then applied defringe. The GPU graph checkpoint is within 1e-5 of CPU, but defringe's threshold is discontinuous near 2e-7. | `DefringeGpu` `lx-pipe/src/gpu/pipe/defringe.rs:7`. Current Develop path: `native.rs:909-921` CPU stock checkpoint, then GPU defringe. |
| Local mask adjustments other than exposure | No. `require_unblended` rejected blended non-exposure stages. | `raw_prefix.rs:672-675`, `raw_prefix/gpu.rs:890`. `needs_extended` `masks/native.rs:15-23`. |
| Lens + drawn masks | Unmasked lens can run on the GPU graph when `lens` is enabled. Drawn GPU masks refuse lens. Native registration refuses lens. | GPU lens: `raw_prefix/gpu.rs:838-846`. Grouped masks: `gpu.rs:1010`. Registration: `masks/native.rs:267-272`. CPU masks already carry lens geometry: `stock.rs` `MaskGeometry::Lens`, GPU exposure history `gpu/pipe/native.rs:1065-1066`. |
| Planned crop with RCD | Yes for unmasked crop. Overlay exposure masks composite after the cropped GPU frame. | Crop enable: `worker/geometry.rs:16-38`. GPU crop: `raw_prefix/gpu.rs:716-723`. Overlay export: `native.rs:1070-1096`. |
| Planned crop without RCD | GPU graph refuses. App cannot choose demosaic. | `gpu.rs:722-723`. Bayer default method 5 = RCD: `lx-history/src/defaults.rs:401-411`, `ports/lx-op-demosaic-rcd/src/lib.rs:73`. |
| Filmic + another tone mapper | GPU graph refuses. App enables one character. | `gpu.rs:851-852`. `worker.rs:613-621`. UI: `ui/app.slint:658`. |
| Non-exposure `priority != 0` | GPU graph refuses. App creates those instances for local/grouped masks. | `gpu.rs:884-888`. Local instances: `masks/native.rs:95-103`. |
| Four-colour Bayer | GPU graph refuses. Camera CFA, not a control. | `gpu.rs:655-656`. `raw_input/source.rs:168-178`. |
| Other working profiles | GPU graph requires linear Rec.2020. Default `colorin` working type is 4. App has no working-profile control. | `gpu.rs:711-712`. Registry `lx-history/data/registry.tsv:56` (`type_work` at byte 528 = 4). |

100% zoom and Loupe for Presence, defringe, local masks and crop go through `develop_full` because `detail_region_eligible` (`worker.rs:78-83`) is false and Loupe drops the detail window (`worker.rs:1253-1259`).

## Causes

Export still left Presence, defringe and local non-exposure masks on the CPU after P8-27. The GPU graph configures only base instances and rejects blends on non-exposure stages. Local contrast, white balance and the rest of `adjustments.local` therefore missed `render_shared_drawn_display`.

Defringe cannot take the GPU-graph picture: a 1.79e-6 base difference flipped 94 fringe decisions (max abs 4.28e-3, 280 codes, ΔE2000 2.12). The fringe twin itself matches CPU within 4.8e-7 on the same input.

Lens correction is not an app control. `open_source` (`native.rs:1140-1145`) never calls `load_lens`. Only `pipeline_probe.rs:49-69` loads a lens database. Registry default for `lens` is disabled (`registry.tsv:91`, enabled field 0). History seed skips a disabled `lens` with no override (`lx-history/src/lib.rs:259-266`). Develop has no lens panel.

The app can crop and can apply local mask adjustments together. Native registration previously refused crop (`masks/native.rs`), so that combination failed instead of rendering.

## Changes

1. **Presence and Defringe export** (`3536e40`). Export reuses the Develop Presence GPU path. Defringe export and Develop take a CPU stock checkpoint, then `DefringeGpu`. CPU fallback remains when the GPU path is missing or `LX_GPU=off`.

2. **Local mask adjustments** (`031434d`). `PresencePreview::render_gpu_twins` walks the same CPU stock history and CPU blends, and substitutes existing GPU twins on supported stages, including the base instance. Develop Fit, full, 100% zoom, Loupe and export route `needs_extended` through that walk. Camera prefix stages stay on the CPU, as on the Presence Develop path. Local denoise stays on the CPU (`denoiseprofile` has a graph kernel, no host `eval_*` twin). Failure falls back to CPU.

3. **Lens + drawn masks.** Left unchanged. The app cannot enable lens correction. Mask points would have to go through `MaskGeometry::Lens` if that control is added later.

4. **Item 4 leftovers the app cannot reach.** Left unchanged, with the source lines in the table above. Reachable crop with the camera-default RCD demosaic already uses the GPU graph. Crop plus local masks now register through the crop (`4a5720b`): displayed points map through the crop edges, then orientation and rawprepare. Grouped exposure with crop stays on the overlay route (`can_register` still refuses crop) because grouped GPU coverage still registers only through rawprepare.

## Memory

Renders above 16 MP on the unmasked GPU graph use sensor bands (`raw_prefix/gpu.rs:370-374`, halo 160 at `:1075`). Presence Texture, Clarity and Dehaze use a full-frame spatial or global statistic, so they stay on the full-frame Presence walk and do not band. Defringe radius is about 2 pixels and runs on the assembled frame after a full-frame CPU checkpoint. The local-mask GPU-twin walk is full-frame, matching CPU stock, so band seams are the CPU picture's seams. Crop disables `supports_detail_window` (`raw_prefix.rs:684-707`), so a cropped full render is also full-frame. 45 MP private memory was not measured here.

## What the tests showed

D750 `bench/work/corpus/d750.nef`, hashed before and after. Release, one process, GPU export against `LX_GPU=off`. Gate `bench`. Original hash unchanged.

```
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --lib presence_and_defringe_gpu_export_match_cpu_picture_and_band_seams -- --nocapture --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --lib local_mask_adjustments_gpu_export_match_cpu_picture_and_band_seams -- --nocapture --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --lib cropped_local_mask_gpu_export_matches_cpu_picture -- --nocapture --test-threads=1
```

| Case | Size | max abs | max 16-bit code | seam abs | ΔE2000 |
|---|---|---|---|---|---|
| Texture | 6032×4032 | 0 | 0 | 0 | 0 |
| Clarity | 6032×4032 | 0 | 0 | 0 | 0 |
| Dehaze | 6032×4032 | 0 | 0 | 0 | 0 |
| Defringe | 6032×4032 | 4.77e-7 | 1 | 5.96e-8 | 0.5447 |
| Local contrast | 6032×4032 | 1.67e-6 | 1 | 1.31e-6 | 1.0260 |
| Local white balance | 6032×4032 | 1.61e-6 | 1 | 8.34e-7 | 1.2007 |
| Crop + local contrast | 4584×3225 | 1.73e-6 | 1 | — | 1.0664 |

Each case meets 1e-5 linear or 1 code at 16 bit. ΔE2000 is recorded and left; the linear and 16-bit gates already pass. Logs showed `Native Export: backend=gpu` (Presence/local) or `backend=gpu defringe`. Also: `cargo check --offline -p lx-pipe -p lx-app --tests`.

## Unproven

- Speed against darktable on the real export and Develop paths.
- Private memory of a 45 MP export against the 8.0 GB cap.
- Develop Fit / 100% / Loupe pictures were not separately hashed; they share the same `presence_photo` / `local_photo` / defringe checkpoint as export.
- Local denoise, mixer, curve, grading, shadows/highlights and sharpening on a mask share the twin walk; only local contrast and local white balance were exported in the targeted test.
- Lens + masks, non-RCD crop, stacked tone mappers, four-colour Bayer and other working profiles remain unreachable from app controls.
- macOS/Metal was not built.

## What the tester must measure

On the real Native path, offscreen, originals hashed:

1. Full-size export of the D750 with Texture, Clarity, Dehaze, Defringe, a local contrast mask, a local white-balance mask, and crop plus a local mask. GPU vs `LX_GPU=off`, and wall time against darktable 5.6.2.
2. The same edits in Develop Fit, 100% zoom and Loupe.
3. 45 MP export private memory with `LX_PIPE_MEMORY=1`. Cap 8.0 GB. Check band rows on unmasked GPU exports.
4. GPU vs CPU: max abs ≤ 1e-5 or 1 code at 16 bit.
5. `LX_GPU=off` and a forced GPU failure still export on the CPU.

`D:\Dev-temp\luminexis\P8-37\target` is 4.66 GB. No other scratch folders were kept.

## Remaining items

- Lens correction with drawn masks. Blocker: the app never loads lens calibration or enables `lens`.
- Local denoise on the GPU twin walk. Blocker: no host `eval` twin; the graph kernel is not reused here.
- Grouped exposure masks with crop on the grouped GPU graph. Blocker: `try_set_grouped_exposures` registers only `RawPrepare`. Overlay after the cropped GPU frame remains the route.
- Speed and 45 MP memory. Blocker: this job was not allowed to run benchmark series or memory captures.

## Proposed STATUS row

| P8-37 | Remaining CPU-only render routes | Done, with recorded leftovers | Presence and Defringe export reuse the Develop GPU twins. Local mask adjustments walk the CPU stock history with GPU twins and keep CPU blends. Crop plus local masks register through the crop. D750 GPU vs CPU: Presence exact, defringe 4.77e-7, local contrast 1.67e-6, local WB 1.61e-6, crop+local 1.73e-6, all within 1 code at 16 bit. Lens correction is not an app control. Speed and 45 MP memory remain for the tester. [P8-37](tasks/P8-37-result.md) |

## Proposed README text

Texture, Clarity, Dehaze, Defringe and local mask adjustments now render on the graphics card for export and Develop. The CPU renderer remains the fallback when the graphics card is missing or the GPU path cannot take the edit. Cropped photos with a local mask stay on the GPU path and match the CPU picture.
