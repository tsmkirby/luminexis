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
## Sol review (2026-12-14)

**Verdict: approve with corrections.**

1. **Keep three distinct coordinate calculations.** Sensor reads and published CFA use `roundf(crop × roi_in.scale / iscale)`. Bayer shifts the original packed filters and X-Trans rebuilds each entry from the original table modulo six. CPU black/map ID uses output ROI plus the **unscaled** left/top in `_BL`. CL receives the scaled crop and uses that for ID as well as sensor position. At unit scale they agree. At fractional scale, a rounded parity change can alter the black level or map even with identical published CFA. See `rawprepare.c:195–201,301–320,335–380,468–539,551–560` and `data/kernels/basic.cl:33–152`.
2. **Preserve the gain-map contract and both interpolators.** COMMIT requires exactly four compatible maps, each covering an entire sensor phase with pitch two, one plane, a distinct origin phase and matching geometry. The CPU normalizes the scaled-crop sensor coordinate by full input dimensions, uses reciprocal spacing, clamps the continuous grid coordinate to [0,size], truncates the base index with an upper index cap and linearly combines x then y before multiplying the normalized mosaic. At the high clamped edge both indices can be equal while the fraction is nonzero. CL samples the selected image with unnormalized +0.5 coordinates and linear edge-clamped sampling. See `rawprepare.c:404–440,521–540,626–675,726–729` and `basic.cl:53–91,115–153`, `data/kernels/common.h:25`.
3. **Verify the actual branch and the written precision.** CPU normalize is f32 subtract/divide, with no divisor guard and no output clamp. The s4 installed `librawprepare.dll` has packed `subps/divps` and scalar `subss/divss`. In the matching object, gain-map `process._omp_fn.3` has scalar `mulss/addss` and no FMA. CL chooses `rawprepare_1f_gainmap` for UINT16 mosaic and `rawprepare_1f_unnormalized_gainmap` for float mosaic with accepted maps. Other committed branches use the plain variants or `rawprepare_4f`. The kernel choices are verified in host source and the CPU lowering in the DLL/object. Device instruction and enqueue-runtime captures remain pending because the existing bridge starts with `--disable-opencl`. See `rawprepare.c:335–440,468–503,690–729,779–790`, s4 `build/build.ninja:9736–9741`, and `tools/module_oracle/c/dtbridge.c:114`.
4. **Leica is the negative map control.** Reading the actual `spikes/s3_oracle/fixtures/leica_m10.dng` TIFF IFDs gives CFARepeatPatternDim 2×2 and CFAPattern 0,1,1,2 (RGGB), also recorded by the decoder in `docs/tasks/P1-02-result.md:23`. The root and all three SubIFDs have no OpcodeList2 (51009). Darktable looks for it in Exif.SubImage1 and Exif.Image, so embedded flat field on this file cannot furnish the four maps. See `common/exif.cc:940–951`, `common/dng_opcode.c:60–107` and `rawprepare.c:626–659`.

### Missing fixture cases

- Use the Leica for map absence and independent synthetic Bayer for positive map tests. Give four accepted maps distinct values and identical geometry, exercise UINT16/float, fractional ROI parity, and compare accepted/rejected tags. Add a standalone X-Trans odd-crop phase ramp and a negative divisor probe. Save actual module taps and descriptor changes with both downstream colour boundaries.
