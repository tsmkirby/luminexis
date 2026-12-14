# rawprepare dossier (darktable 5.6.2)

Source is read-only `spikes/s4_dt_build/src/src/iop/rawprepare.c`; shared rawspeed crop helper is `imageio/imageio_rawspeed.h`. Entry and line references were checked in source. Parameter struct sizes are x64 estimates (source map assumptions), not compiler ABI measurements.

## Graph and dispatch

- `commit_params` (rawprepare.c:680) → `_check_gain_maps` (626), `_image_set_rawcrops` (582) → image cache get/release; checks `dt_image_is_rawprepare_supported` and normalization. It stores crop, computes four `sub/div` black-white normalization pairs, raw black/white metadata, and optional embedded DNG gainmaps.
- `process` (322): raw single-channel uint16 CFA; raw single-channel float CFA; or pre-downsampled float interleaved channels. CFA branches use `_BL` (294) for Bayer site and normalize `(sample-sub[id])/div[id]`; then crop filter metadata via `dt_rawspeed_crop_dcraw_filters` and rotate X-Trans 6×6 phase via `_adjust_xtrans_filters` (301). Interleaved path applies channel-wise normalization. Optional gainmap bilinear interpolation follows. Scharr detail mask and processed maximum are published at tail.
- `process_cl` (451): selects 1f uint16, 1f unnormalized float, or 4f kernel, each with/without gainmap (five kernel IDs declared at 84-91). Device kernels normalize/copy and apply gainmap; host metadata/filter adjustment remains coordinated by host path.
- `modify_roi_out/in` (254/272): crop borders using `roundf((left+right or top+bottom)*roi.scale/iscale)`; out origin resets to zero. Distort transform/backtransform (203/228) subtract/add scaled left/top. `output_format` (288) exports raw level metadata. No tile callback.

## Params, layouts, compatibility

Introspection/version 2 (rawprepare.c:38). Params at 46-55, estimated 32 bytes: four int32 crop edges; uint16 black[4], uint16 white; 4-byte flat-field enum (`OFF=0`, embedded gainmap `=1`). Each parameter is runtime initialized from image metadata; numeric range 0..65535. Pipe data at 65-82, estimated 88 bytes: crop 16, sub[4] and div[4] 32, rawprepare black/white 4, apply flag 4, four pointers 32. Global is five kernel IDs. `legacy_params` 122-164 upgrades v1→v2; unsupported versions return failure.

## Numerics, crop phase, and GPU

CPU arithmetic is float; uint16 samples convert before subtract/divide. OpenMP SIMD is used in loops. Crop scaling rounds with `roundf`; CFA phase must use rounded `csx/csy`, including ROI origin. Bayer phase is `(row+roi_out.y+top, col+roi_out.x+left) mod 2`; X-Trans table is shifted by `(crop_y,crop_x) mod 6`. Odd crop offsets therefore change phase; never just crop the pixel plane. Gainmaps use float bilinear interpolation with clamped map coordinates. SIMD/vector division, fused multiply-add, and interpolation evaluation order are compiler/device dependent: compare s4 CPU and OpenCL DLL results before matching Rust/GPU arithmetic. OpenCL chooses distinct kernels and can differ at boundaries/rounding; no claim of bit identity.

## Ranked hazards

1. CFA phase and rounded crop at non-unit scale; filter and X-Trans metadata must match samples.
2. Normalized versus unnormalized input and four-site black levels; `div=white-sub` and zero/invalid ranges.
3. Gainmap coordinate convention, clamping at final map node, per-site selection, and bilinear operation order.
4. ROI origin/tiling and detail-mask side effect; preserve metadata output as well as pixels.
5. CPU SIMD/OpenCL lowering and uint16-to-float conversion.
