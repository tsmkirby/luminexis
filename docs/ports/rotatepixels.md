# Darktable 5.6.2 rotatepixels

Sources below are relative to the pinned s4 source tree. The oracle is the installed `lib/darktable/plugins/librotatepixels.dll` and its imported `bin/libdarktable.dll`.

## State and placement

`src/iop/rotatepixels.c:38–48,310–352` defines v1 params as two unsigned 32-bit rotation origins and one f32 degree angle, with no custom legacy callback or introspection bounds. `reload_defaults` writes (0, image.fuji_rotation_pos, -45) and enables only a nonzero origin. `commit_params` copies the origin, derives the four-element matrix via `deg2radf` and f32 sine/cosine, and clears a previously enabled piece if both origins are zero. It never explicitly reenables a piece. `imageio_rawspeed.cc:314–315` fills rotation and pixel aspect metadata. Pixel aspect is a separate field used by `src/iop/scalepixels.c`, with no input to rotatepixels. The scene-referred order places rotatepixels before lens and flip (`src/common/iop_order.c:308–320`). It operates in RGB with tiling, full ROI negotiation, one instance, hidden UI and unsafe history copy flags.

## Call paths and precision

- `transform` and `backtransform` (100–128) use the explicit two-multiply/one-add matrix helper (`src/common/math.h:252–258`), f32 scaled origins and f32 point pairs. The forward map subtracts the origin before multiplication. The inverse negates the off-diagonal coefficients, multiplies, then adds the origin. Both point callbacks (130–174) use `piece.buf_in.scale / piece.iscale` and parallelize above 100 pairs.
- `modify_roi_out` (191–231) copies origin and scale, computes two diagonal lengths from input width and scaled ry, subtracts scaled kernel half-width, truncates to integer, clears the low bit and floors at zero. `modify_roi_in` (233–273) uses `get_corner` and `adjust_aabb` (51–62) to inverse-map four exclusive rectangle corners with `roi_out.scale / iscale` and take component minima and maxima. It expands by the scaled kernel radius. Source bounds come from `piece.buf_in` dimensions multiplied by ROI scale. It truncates each assignment before the next and applies floor/ceil bounds afterward.
- `distort_mask` (176–187) fills the output with +0 and never reads the input mask. `process` (273–308) walks independent rows and samples four packed float channels. For each pixel, it inverse-maps a global output coordinate using `roi_in.scale / iscale` and subtracts the supplied input origin afterward.
- `dt_interpolation_new` (`src/common/interpolation.c:686–750`) resolves the export pixel interpolator, whose fresh config selects Lanczos3 and whose factory fallback is bilinear. `dt_interpolation_compute_pixel4c` (582–678) constructs horizontal and vertical kernels via `_compute_upsampling_kernel` (414–436) and the selected tap generator (161–374). The tap phase uses floor while the sampling base uses truncation. The kernel sums horizontally first, then vertically, and multiplies by a combined reciprocal norm. Its edge branch reflects each index once and its out-of-image branch fills all channels with zero. One reflection presupposes sufficient source extent for the filter. Matrix and tap arithmetic are f32. The shipped compile uses `-O3 -ffast-math -fno-finite-math-only -mtune=generic`. The finalscale port provides the existing translation of this build's tap generation and reduction.
- The module supplies no blend or OpenCL callback. The darktable OpenCL pixelpipe runs this stage on the CPU.

## Shipped arithmetic

`oracle/build.py --dump-lowering` uses the s4 compile command to emit GCC's optimized GIMPLE into the workspace. The installed DLL remains the parity reference. The dump and disassembly explain these binary-sensitive groupings.

- `commit_params` uses the rounded f32 degree factor `0x3c8efa36` and calls `sincosf`, which delegates to the pinned build's f32 sine and cosine.
- The point and input-ROI inverse maps evaluate `(x*m0 + rx) - y*m1` and `(ry - x*m2) + y*m3`, where `rx` and `ry` are already scaled. In the raster loop GCC instead evaluates `(x*m0 - y*m1) + (rx - roi_in.x)` and `(ry - roi_in.y) + (y*m3 - x*m2)`.
- The output-ROI square roots take `(d*d)*2`. The input-ROI extent uses `high + (radius - truncated_origin)` before taking the source bound.
- The CPU port uses the finalscale tap generator and a cache for exactly representable Lanczos phases. It generates all other phases directly. Both paths preserve the same tap and accumulation order. A supplied ROI too narrow for darktable's single reflection is clamped after reflection in Rust and WGSL to keep reads in bounds. Such ROIs have no defined darktable raster result.

The native graph inserts rotatepixels after demosaic and optional profiled denoise, before lens and flip. It negotiates full-resolution geometry before scaling the requested output for preview. `RawInput::rotatepixels_defaults` derives the initial history state and `GpuPipe::set_native_rotatepixels` applies committed state to the uploaded mosaic. WGSL preserves separate rounding of raster coordinate products with the existing precise Vulkan path and uses workgroup atomics to preserve those products on WGSL-only backends.

## Oracle gate

The offscreen capture executable calls the shipped callbacks at one and eight OpenMP workers. The CPU gate compares defaults, commit data, ROI structs, both point maps, masks and raster lanes. Cases cover full and tiled ROIs, fractional scale, alternate input scale, rotated and zero centers, edge samples and all four interpolation preferences. The WGSL gate uses the same raster captures with a maximum absolute error of 1e-5.

The FinePix S2Pro and S5000 corpus cases use full-resolution RGB from the default-history pixelpipe with stages after rotatepixels disabled. The script hashes each read-only RAF before and after capture. Test and benchmark commands are in the task result. [P7-04b verification](../tasks/P7-04b-result.md)
