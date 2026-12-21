# Post-crop vignette

## Source and algorithm

darktable 5.6.2's `src/iop/vignette.c` (v4) copies its parameters in `commit_params`. `process` locates the center in the module's input frame, transforms it into ROI coordinates, and measures a superellipse using powers of the horizontal and vertical distances. Falloff is linear between the inner and outer boundaries with dithering off. With dithering enabled, it uses a cosine ramp and TEA/TPDF noise in the transition. Negative brightness multiplies RGB by `1 + weight * brightness`; positive brightness adds a neutral offset. Saturation moves each channel relative to the RGB channel mean. Optional clamping occurs both before and after saturation. `process_cl` and `data/kernels/extended.cl::vignette` implement the corresponding device path. The current module order places crop upstream and final scale downstream (`src/common/iop_order.c`). Film-era lens shading correction is a separate operation.

GreyCard's `greycard-edit/src/vignette.rs::Vignette::at` evaluates a smoothstep over normalized cropped-frame coordinates. Positive roundness compensates for aspect toward a circle; negative roundness makes the curve more rectangular. The default center moves with the crop and can be edited. The Scene placement applies a gain in stops before the display curve. Display placement uses `Vignette::shown`: darkening multiplies display-linear RGB by a gain, and lightening uses a per-channel rational curve with black and white fixed. `greycard-render/src/export.rs` evaluates the frame coordinates at output pixel centers. `greycard-viewport/src/viewport.wgsl::vignette_at` and `vignette_shown` are the viewport twins.

## Controls and UX

Adobe defines three styles, signed Amount, Midpoint, Roundness, Feather, and Highlights. Highlights is available for darkening in the two priority styles. Color Priority protects hue, Highlight Priority protects bright contrast, and Paint Overlay composites toward black or white. These are behavioral targets for a LUMINEXIS implementation. [Adobe Camera Raw Effects](https://helpx.adobe.com/camera-raw/desktop/edit-and-enhance-images/tone-and-color/vignette-grain-effects-camera-raw.html)

| Control | darktable candidate | GreyCard candidate |
|---|---|---|
| Highlight Priority | Use its geometry with a new exposure/shoulder or luma-selective composite. The upstream brightness and saturation operations offer no highlight selector. | Scene placement is a starting approximation because bright values can stay on the display curve's shoulder. Add a dedicated highlight-weight function for independent control. |
| Color Priority | Negative brightness at zero saturation change preserves linear RGB ratios with clipping disabled. Positive additive brightness changes saturation, so supply a hue-aware positive composite. | Display darkening preserves RGB ratios. For positive amounts, validate the channel-wise roll-off against saturated colors and add a luminance-based gain or hue-preserving gamut handling if needed. |
| Paint Overlay | Reuse the weight, then interpolate display color to black or white. Negative multiplication is already a blend to black with zero saturation, no dither and a normalized weight. Positive addition needs a white-blend branch. | Reuse `Vignette::at`; replace `shown` with an explicit black/white blend for this style. The positive roll-off keeps black fixed and therefore differs visibly from white paint. |
| Amount | Map to `brightness` (-1 to 1). In the multiplier case, convert a chosen corner EV with `exp2(EV)-1`. Disable default desaturation for a neutral comparison. | Map to signed `amount` in stops, with a calibrated corner gain and zero as bypass. |
| Midpoint | Map to `scale` (0 to 200), normalized to the chosen shape's corner distance. | Map to `midpoint` (0 to 1). At extreme shape/aspect settings, account for the change in normalized corner distance. |
| Roundness | Set `whratio`/auto ratio for ellipse-to-circle and `shape` for the contour exponent. A lookup or analytic mapping can keep the radius comparable as aspect changes. | `roundness` (-1 to 1) is close to the UI target. Calibrate the negative side against Adobe's more oval behavior before exposing GreyCard's rounded-rectangle endpoint. |
| Feather | Map to `falloff_scale` (0 to 200); exact DT enforces a minimum falloff. Select a desired ramp for the product styles. | Map to `feather` (0 to 1), the smoothstep span. |
| Highlights | Add luminance- or shoulder-weighted attenuation of darkening. Calibrate the two priority curves separately. | Use the same new highlight selector on the appropriate Scene or Display branch. Existing placement alone offers no adjustable protection. |

## Quality strengths and failure cases

The DT curve gives a precise inner boundary and native dithering for smooth skies or 8-bit output. A low feather can draw a ring, the default negative saturation can gray out corners, and positive addition can lift blacks and clip sky when bounded. Display darkening in GreyCard is smoother through the transition and positive roll-off retains white and near-white gradation. Scene darkening can make clipped-looking skies respond too little. Strong darkening over smooth sky can reveal quantization in either implementation. Aspect sweeps matter because contour shape and perceived midpoint interact at wide crops.

## Render evidence

On the Sony skyline crop, both implementations darken the new outer sky and preserve the center. At the strong setting, GreyCard concentrates the visible transition closer to the corners and DT spreads it farther into the sky at the tested midpoints. The centered still life makes the color-preserving darkening easy to inspect against the neutral backdrop. The sweep covers Display-style darkening. Adobe-like positive and highlight-protection behavior remain to be tuned. [Sheets, settings and timings](../../tasks/P5-35-result.md)

## Speed and GPU

Both are single-pass per-pixel operators with no neighborhood reads. DT uses several powers per pixel, and its dither state and branch make the oracle more involved than the arithmetic suggests. GreyCard can fuse the normalized weight and composite into the display shader. Compute constants per frame, keep transforms consistent between CPU and GPU, and handle integer-output dither at a deliberate boundary. See the task result for end-to-end CPU timings.

## Port effort and LUMINEXIS fit

An exact DT port is low-to-medium effort. Preserve ROI offsets, the dither transition, CPU/OpenCL RNG behavior, and gamut/clamp semantics. Test crop, tile phase, dither on/off, work-profile conversion and 1/8-thread invariance against the shipped operator. A faithful GreyCard geometry and two placements are low effort, with moderate additional work to specify and validate the Adobe-like style composites. Use a crop-relative creative global stage and keep lens correction in Optics. Local shape darkening belongs in radial mask layers; the panel vignette should follow the frame directly.

## Recommendation for the owner

**Prefer GreyCard geometry**, with explicit Highlight Priority, Color Priority and Paint Overlay composites specified as product behavior. Keep a neutral Scene/Display prototype for calibration before naming a style. Alternative: preserve exact DT as a compatibility operator, and reuse its ROI-aware geometry behind a new product composite if dither or darktable history fidelity takes priority. **Confidence: medium-high on geometry and fit, medium on style quality.**
