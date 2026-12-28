# Colour looks

RawTherapee contributors, GPL-3.0-or-later, [5.13 rtengine/dcp.cc](https://github.com/RawTherapee/RawTherapee/blob/5.13/rtengine/dcp.cc#L1520)
lines 1520-1552 clip the HSV input, apply hsdApply in ProPhoto, clamp
saturation and value, wrap hue and then call tone_curve.Apply. This is a
DCP path. dnglab contributors, rawler 0.8.0 (LGPL-2.1) src/tags.rs lines 589, 604-605,
615 identify DNG curve and look tags without specifying XMP rendering.
GreyCard contributors (GPL v3), greycard-core/src/lut.rs lines 493-539
clamp domain coordinates and order the fractions for tetrahedral sampling.
Line 603 caps strength at one. No donor code or profile data copied.

An Adobe employee settles the place of the tables: the look table of an
enhanced profile runs immediately after the look table of its DCP, the RGB
table close to the end ([Adobe community, 2018](https://community.adobe.com/t5/camera-raw-discussions/look-table/m-p/9833203)).
The DCP look table runs after exposure and before any tone curve
([ProfileLookTableData](https://awaresystems.be/imaging/tiff/tifftags/profilelooktabledata.html)).
So the HSV table is part of the camera stage (`camera_look.rs`), also when no
DCP is chosen, and Amount blends it there in linear ProPhoto. Only photos
without a camera stage run it on the finished picture. The first version ran
it after the tone curve, which picked the wrong brightness row.

None of these settles the relative order of an XMP RGB table and PV2012
curves or extrapolation above one. Local choices follow. After the selected
tone mapper or DCP curve, process the RGB lattice in its declared
primaries and encoding, then the composite and channel curves
and grayscale. Use the existing RgbTableSpace mapping in lx-profiles/src/look.rs
and payload fields from bigtable.rs lines 273-302. Adobe blue changes fastest,
cube red changes fastest. For cube use encoded sRGB. Clamp lookup coordinates
to endpoints. Blend as input + amount * (result - input), up to two,
clipping display output after extrapolation. Equal channels follow the
diagonal of a neutral lattice. Bypass at zero before selecting a base DCP.
No equivalent shipped darktable operation for XMP. Compare synthetic
tetrahedra, knots and extrapolation with f64, including domain edges.

## Colour and sampling choices

GreyCard greycard-core/src/lut.rs lines 127-145 select the table primaries.
Lines 597-608 describe the table's encoded blend. Lines 1071-1083 use
working linear RGB for the enclosing look. Here the cube and RGBTableAmount
blend in the table encoding. The enclosing XMP amount blends in linear
Rec.2020. An active base DCP is selected discretely. At zero the original
DCP and curve return. A missing base does not prevent use of the look.

The inherited DNG mapping for primaries 0 through 4 is sRGB, Adobe RGB,
ProPhoto, Display P3 and Rec.2020. Gamma 0 through 4 means linear, sRGB,
1.8, 2.2 and Rec.2020. These enum assignments come from the existing parser.
The three renderers do not independently verify Adobe's proprietary XMP
interpretation. The old matrix for ProPhoto compressed its primaries into
Rec.2020. Recomputed all four matrices from the W3C CSS Working Group's
[CSS Color 4 sample conversions](https://www.w3.org/TR/css-color-4/#color-conversion-code)
lines 3842-3849, 3883-3890, 3944-3951, 3993-4004, 4062-4067 and 4092-4098
(W3C Software and Document License). Multiply XYZ to Rec.2020 by the
source RGB to XYZ transform, adapting ProPhoto D50 to D65 by Bradford.
Inverse matrices are prepared once. See also RawTherapee 5.13
[iccmatrices.h lines 150-194](https://github.com/RawTherapee/RawTherapee/blob/5.13/rtengine/iccmatrices.h#L150)
for the D50 route.

PV2012 is piecewise linear in encoded sRGB. A 4081-node composite plus
channel table includes each integer knot. GrayMixer scales encoded luma by
a saturation-weighted linear interpolation of the eight colour sliders.
These are local approximations. Tetrahedral sampling sorts fractions stably
in RGB order. Accumulate three weighted differences in that order.
The CPU uses eight f32 lanes and a scalar tail. A resident WGSL dispatch
uses the same header, table layout and operation order. The pointwise
BaseCurve path interpolates adjacent bins only with a look, since truncation
amplified CPU/GPU differences. Exposure fusion retains the original lookup.
