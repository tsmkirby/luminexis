# Sharpening

The stage takes a nonempty, row-major RGBA-layout Lab image with finite samples. `L*` uses the 0-100 scale. The colour output retains headroom, `a*`, `b*` and the fourth lane. Processing scale is the ratio of processing pixels to full-resolution pixels. A 100% Loupe can crop the full stage output to show the same pixels as the corresponding full render.

## Controls

- **Amount** spans 0-150 and defaults to **40** (owner decision, 2026-12-21: a low Lightroom-like default). Write `a = Amount / 100`. Amount 0 is bitwise identity on the Lab colour output.
- **Radius** spans 0.5-3.0 full-resolution pixels and defaults to 1.0. Darktable USM receives it directly. Its support is `min(12, ceil(2.5 * Radius * scale))` and its Gaussian standard deviation is `Radius * scale`. The Detail contribution uses a separate narrow PSF.
- **Detail** spans 0-100 and defaults to 25. Write `d = Detail / 100`. It increases the contribution of the shortest supported luminance detail. Detail 0 selects the USM base.
- **Masking** spans 0-100 and defaults to 55. Write `m = Masking / 100`. It controls where both contributions apply. A zero setting applies sharpening everywhere.

Finite controls are clamped. Nonfinite controls use the corresponding defaults. Amount 45 with the other controls at their defaults is a starting point from the four-photo review. The maximum Amount and Radius settings allow stronger changes on selected subjects.

## Luminance composition

Let `L` be input `L*`. The base `U` is the darktable 5.6.2 USM with amount `a`, the user Radius, the processing scale and the shipped threshold of 0.5 Lab units. The native CPU port and GPU twin retain the support-width border and reduction order.

The previous mix was `U + d * (C - U)`, where `C` was a standalone capture-sharpened endpoint. Its derivative was set by the difference between the branches. At Radius 1 the capture endpoint had less adjacent contrast on the one-pixel checkerboard than USM, so any mix reaching that endpoint had to reduce its contrast.

The current Detail contribution uses the input high-pass `F = L - mean(left, right, top, bottom)` with clamped neighbours. Calculate it as the mean of four centre-minus-neighbour differences to give flat frames exactly zero. The deconvolution determines a bounded gain:

1. Set `f = (L + 16)/116`. Convert to `Y = f^3` above `L = 8`, otherwise use `Y = (f - 16/116)/7.787`. Apply the GreyCard neutral Rec.2020 luminance sum to `(Y,Y,Y)`, floor at zero and add the GreyCard pedestal to get `S`.
2. Use GreyCard's separable Richardson-Lucy update on `S` with a full-weight blend. This stage configures two iterations, `sigma = clamp(0.55 * scale, 0.4, 0.59)` (three taps), 32 x 32 stop blocks and a five-pixel halo. Two iterations have a four-pixel dependency radius. The original floor can stop a block after iteration one. The independent GreyCard oracle path retains its original settings, tile sizing and RGB rescaling.
3. With settled estimate `E`, compute `G = 0.25 + min(2 * abs(E/S - 1), 0.75)`. Use `V = U + (a * d) * F * G` and `Lout = L + M * (V - L)`, where `M` is the edge weight. Select `V` or `L` directly at mask weights one and zero.

For fixed Amount, Radius and Masking, the Detail slope is `a * M * F * G`. Its projection onto the input fine-detail band `F` is nonnegative at every pixel since `a * M * G * F^2 >= 0`. Bright and dark checkerboard pixels move apart, and a flat neighbourhood receives no Detail adjustment. The guarantee concerns this signed fine-detail band before output clipping, with ties permitted by floating-point precision. Its scale is independent of the wide USM Radius. With Masking 0, Detail 0 reproduces USM exactly. Positive Masking applies the same edge weighting to USM and Detail.

## Edge mask and previews

A caller may supply a registered Scharr magnitude plane, clamped to 0-1. Otherwise the stage evaluates the darktable-derived Scharr stencil on `sqrt(max(Y,0))`, clamping the centre to the interior. Frames narrower or shorter than three pixels use zero gradient. The response is `clamp(sqrt(gx^2 + gy^2)/16, 0, 1)`. The Lab fallback uses single-precision arithmetic and rounded GPU square roots.

For positive Masking use the darktable threshold remap `t = 0.005 * m^2`, the sigmoid `1 / (1 + fast_exp(16 - 16 * response / max(t,1e-7)))` and the sigma-two darktable blur port. Fade from white toward this weight by `min(4 * m,1)` to obtain `M`. The fallback sees the stage-local Lab image. Darktable normally generates its Scharr plane in demosaic coordinates and registers it to the stage.

The Alt outputs are neutral Lab at processing resolution, with the fourth input lane preserved:

- **Amount** displays `Lout` clamped to 0-100.
- **Radius** displays `min(100, 4 * M * abs(U - L))`, using the USM support at every Detail setting.
- **Detail** displays `min(100, 4 * abs(Lout - L))`.
- **Masking** displays `100 * M`.

`Sharpening::render` evaluates the CPU stage. `GpuPipe::set_sharpening` schedules it on resident Lab frames and at the native RAW graph's display-referred Lab boundary before final scaling. The latter encloses sharpening in GPU Rec.2020/Lab conversions. Input, mask, USM, deconvolution and composition stay in device buffers. Vulkan keeps the capture tile planes in workgroup memory. DX12 uses bounded batches of device storage-backed tile planes and explicit rounding for FXC. The Alt selection also produces a device buffer. `GpuPipe::eval_sharpening` provides an offscreen host upload and final readback around the same kernels and accepts a registered plane. The RAW graph uses the stage-local mask until it can supply a registered plane through the geometry path.
