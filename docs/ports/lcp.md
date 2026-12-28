# Rectilinear LCP

RawTherapee 5.13 rtengine/lcp.cc (GPL-3.0-or-later) reads sample properties
at 668-705. calcParams (249-531) brackets each correction independently,
using log focal length and distance, linear APEX and 80/20 or 50/50
weights for a mixed bracket. prepareParams (107-145) supplies missing
focal lengths. correctDistortion and correctCA (1011-1112) use double
normalised coordinates and tangential Y then X. Green carries base
distortion. processVignetteLine (1124-1160) approximates reciprocal
falloff. Here use the reciprocal directly and scale calibration offsets
and focal lengths by the body crop ratio. Apply gains before resampling
linear camera RGB, before flip. Use the same green mapping for masks,
full-frame coordinates for tiles, and synthetic grids and flat fields
as the oracle. Darktable 5.6.2 has no Adobe LCP method.
