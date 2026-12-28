# Display tone curve v1

GreyCard greycard-edit/src/curve.rs:112-247 builds six f32 nodes from four
amounts and three splits, interpolating offsets with smoothstep. Lines 437-508
sort points, derive secants, limit tangent pairs and evaluate cubic Hermite.
Lines 338-395 and 519-530 bake RGB and Oklab shifts (range 0.4) with linear
lookup. These functions are pure, independent of ROI and scale. The user
stage changes composition order to master first, uses display-linear Rec.2020
with a square-root axis, 8193 samples instead of 256, and extends the ends.
The imported rgbcurve is independent. Its Max norm is defined at
ports/lx-op-rgbcurve/src/lib.rs:345. No darktable equivalent of this stage.
