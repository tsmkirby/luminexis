# Sharpening

The stage takes a nonempty, row-major RGBA-layout Lab image with finite samples. `L*` uses the 0–100 scale, with headroom allowed on the colour output. The stage preserves `a*`, `b*` and the fourth lane. `scale` is the positive ratio of processing pixels to full-resolution pixels. A cropped view can render the full stage and crop its output to show the same pixels as a 100% Loupe.

## Controls

- **Amount** spans 0–150 and defaults to 0. Let `a = Amount / 100`. An Amount of 0 returns the input bits for the colour output, for every other control setting.
- **Radius** spans 0.5–3.0 full-resolution pixels and defaults to 1.0. Darktable receives this radius directly. Its support follows `min(12, ceil(2.5 × Radius × scale))` and its Gaussian standard deviation is `Radius × scale`. GreyCard receives the fixed radius `Radius × scale`, clamped to its native 0.4–2.0 pixel range, and chooses its native kernel support.
- **Detail** spans 0–100 and defaults to 0. Let `d = Detail / 100`. The stage linearly interpolates the two luminance endpoints, with direct selection at 0 and 100 to preserve endpoint bits. The mix is continuous in Detail for fixed inputs, Radius and Amount. Fine-detail contrast can decrease when the selected capture radius gives a weaker response than USM at that spatial frequency. Radius calibration and perceived detail across real photos need a 100% Loupe evaluation.
- **Masking** spans 0–100 and defaults to 0. Let `m = Masking / 100`. At zero the application weight is one throughout the image. Positive values raise the Scharr response required to keep sharpening.

Finite controls are clamped to these ranges. Nonfinite control values use the corresponding defaults.

## Luminance endpoints

Let `L` be input `L*`.

1. `U` is the existing darktable 5.6.2 CPU USM `L*` with amount `a`, the supplied Radius and scale, and the shipped default threshold `0.5` in Lab units. It leaves its support-width border alone and retains the shipped kernel and reduction order.
2. For capture sharpening, set `f = (L + 16) / 116`. Convert to `Y = f³` for `L > 8`, otherwise `Y = (f − 16/116) / 7.787`. Run GreyCard capture sharpening on neutral, linear Rec.2020 `(Y,Y,Y)` with the fixed radius above, ten Richardson–Lucy iterations, native block early stop, no guide, fixed contrast zero and an infinite clipping level. Capture uses the native pedestal, tile edges and per-block stopping rule. The stage has no sensor clipping metadata. Convert the resulting Rec.2020 RGB to `L*` using GreyCard's luminance weights and `l_star`, yielding `R`. The high endpoint `C` is `L + a × (R − L)`, selecting `R` directly for Amount 100.
3. Select `U` at Detail 0, `C` at Detail 100, and `V = U + d × (C − U)` in between. Apply the edge mask as `L + M × (V − L)`, selecting `L` or `V` directly when the mask is zero or one. With Masking 0 and nonzero Amount, Detail 0 reproduces the USM luminance exactly. Detail 100 and Amount 100 select the capture result after the prescribed colour-space adaptation.

## Edge mask and preview outputs

For Masking above zero, the caller may supply a precomputed Scharr magnitude plane (clamped to 0–1 and registered to the Lab frame). Otherwise the stage runs the darktable-derived Scharr stencil on `sqrt(max(Y,0))`, with the stencil centre clamped to the interior. Frames with fewer than three samples in either dimension use zero gradient. The response is `clamp(hypot(gx,gy)/16, 0, 1)`.

Use darktable's positive threshold remap `t = 0.005 × m²` and its detail sigmoid `1 / (1 + fast_exp(16 − 16 × response / max(t,1e−7)))`, then apply the sigma-two single-channel darktable blur already used by the X-Trans port. For continuity from Masking zero, fade from white toward that plane with weight `min(4 × m,1)`. The resulting application weight is `M`. The Lab fallback sees the stage-local image. Darktable normally builds its Scharr plane in demosaic coordinates and distorts it before use.

Each Alt output is a Lab image at processing resolution with neutral chroma and the fourth input lane preserved. Preview luminance is expressed in Lab units.

- **Amount** displays the final sharpened `L*`, clamped to 0–100.
- **Radius** displays `min(100, 4 × M × abs(U − L))`. The USM branch visualizes the spatial support selected by Radius, even at Detail 100.
- **Detail** displays `min(100, 4 × abs(Lout − L))`, using the blended, masked result.
- **Masking** displays `100 × M`.

`lx_pipe::sharpening::Sharpening::render` evaluates the CPU stage. `GpuPipe::eval_sharpening` evaluates the same stage offscreen, with GPU iterative deconvolution and USM and host-side Lab conversions, mask and composition. Both take the preview selection explicitly. The stage can be evaluated on layer inputs and composited by the caller. Interactive slider wiring, layer scheduling and the Loupe consumer belong to the editor integration.
