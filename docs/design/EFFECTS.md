# Effects panel proposal

Place **Effects** in the Develop adjustment stack after **Detail** and before **Optics**. The current stack is Light, Colour, Rendering, Detail and Optics (`luminexis/crates/lx-app/src/controller/settings.rs`). Keep Texture, Clarity and Dehaze with Presence after Tone, per the existing owner decision. Crop and geometry determine the artistic vignette frame. Lens shading correction belongs with the lens profile in Optics.

Show three groups in panel order: **Post-Crop Vignetting**, **Grain**, **Glow**. Each group opens at its Amount and exposes the corresponding nested controls. Show Highlights only when the vignette darkens and a priority style is selected. Keep per-style Glow settings when the style is switched. Defaults and ranges below are a proposed LUMINEXIS contract in slider units; the Adobe help specifies behavior and names. [Camera Raw Effects](https://helpx.adobe.com/camera-raw/desktop/edit-and-enhance-images/tone-and-color/vignette-grain-effects-camera-raw.html), [Lightroom Adjust effects](https://helpx.adobe.com/lightroom/web/edit-photos/apply-effects/adjust-effects.html)

## Post-Crop Vignetting

| Control | Proposed range / reset | Darktable mapping | GreyCard mapping |
|---|---|---|---|
| Style | Highlight Priority / Color Priority / Paint Overlay; Highlight Priority | Use vignette geometry for all. New highlight-selective composite, RGB gain with hue-safe lightening, or display-linear black/white interpolation, respectively. | Scene gain plus a highlight selector, Display gain with hue/gamut validation, or normalized geometry plus explicit black/white interpolation. |
| Amount | -100 to +100 / 0 | `brightness`; prefer a bounded EV-to-gain lookup in the gain styles, and alpha in Paint Overlay. | Signed EV with calibrated corner gain for priority styles, normalized opacity for paint. |
| Midpoint | 0–100 / 50 | `scale` normalized to contour and crop. | `midpoint = UI / 100` normalized to the active corner distance. |
| Roundness | -100 to +100 / 0 | Aspect ratio interpolation via `whratio` and contour exponent via `shape`; preserve corner calibration. | `roundness = UI / 100` as a starting point; tune the negative half for an oval. |
| Feather | 0–100 / 50 | Normalize `falloff_scale` to the active contour. | `feather = UI / 100`, retaining smoothstep. |
| Highlights | 0–100 / 0 | Add a smooth highlight-release function in the priority composites. | Same release control, evaluated in the corresponding Scene/Display composite. |

Anchor the vignette to the cropped image center. Keep it global; a user can place a separate radial mask for off-center local shaping.

## Grain

| Control | Proposed range / reset | Darktable mapping | GreyCard mapping |
|---|---|---|---|
| Amount | 0–100 / 0 | Strength with bypass at zero. | Native 0–1 from UI / 100. |
| Size | 0–100 / 25 | Initial logarithmic mapping over the stored 20–6400 coarseness interval (divide by 213.2); tune endpoints with output-size sweeps. | Initial logarithmic pitch from 0.1 to 2.0 thousandths of frame width, calibrated to match visible particle size. |
| Roughness | 0–100 / 50 | New texture-spectrum/irregularity control, with native octave mix at reset; retain native Midtones Bias in compatibility parameters. | `roughness = UI / 100`; use cubic crystals as the initial product default. |

Optional masked Grain can share global Size and Roughness. The local Amount is a signed -100 to +100 adjustment of the same field. Validate the result at native zoom, Fit and small export, and use an explicit footprint policy for undersampled particles.

## Glow

| Control | Proposed range / reset | Darktable mapping | GreyCard mapping |
|---|---|---|---|
| Style | Diffusion / Bloom / Halation; Diffusion | Soften / Bloom / new independent tinted-scatter operator. | Select exactly one of the three operators. |
| Amount | 0–100 / 0 | Soften Mix. Bloom Strength with a separate host mix if the source threshold must stay fixed. Halation contribution gain. | Set Diffusion to `0.5 × UI / 100`, Bloom and Halation to `UI / 100`. |
| Range | 0–100 / 50, high values widen tonal eligibility | Invert Bloom Threshold. Add source gating for Soften or its composite and for new Halation. | Bloom and Halation use an inverse mapping across +2 to -4 EV, with reset tuned near 0 EV. Diffusion requires a threshold/gate extension whose default allows the entire frame to contribute. |
| Spread | 0–100 / 50 | Map to Size, with scale and halo tuned by style. New Halation needs its own radius. | Map to fractional pre-crop long-edge radius, 0.001–0.02 for Bloom/Halation and 0.005–0.08 for Diffusion. Tune each reset to its native radius. |
| Warmth | -100 to +100 / 0 | Tint the separated contribution for Bloom/Soften. Drive the new Halation tint along a yellow-to-red curve. | Add cool/warm tint to Bloom and Diffusion scatter. Map Halation to a yellow-to-red arc centered at the native 39° Oklab hue. |

Proposed mask control: a 0–100 Glow Amount per layer. Cache one spread model per pre-Glow frame and global Style/Range/Spread/Warmth settings. Evaluate at the registered layer coordinates. For overlapping masks, combine coverage-weighted amounts and cap at the style's maximum; then composite once. Reuse the same model when global Amount is zero and a mask requests Glow. Check neighboring pixels outside crop and mask tiles when computing light spread.

## Render order and verification

Run scene Glow upstream of the display transform, then the selected vignette's crop-relative geometry and style composite at its declared scene or display boundary. Grain is a final-look operation with an explicit export sampling policy. UI order can stay independent of pipeline order. Keep image, masks and effect buffers resident during editing where the backend supports it. Use the shipped DT binaries for compatibility fixtures and GreyCard source for its faithful reference. Apply the numeric and performance gates in [PORTING](../PORTING.md) after owner selection. The reports and panel are decision material. [Vignette](overlap/vignette.md), [Grain](overlap/grain.md), [Glow](overlap/glow.md)
