# Remaining Bayer demosaic routes in darktable 5.6.2

Source paths below are relative to the shared read-only checkout at
`C:/Dev/LUMINEXIS/spikes/s4_dt_build/src`. The Bayer stage reads linear camera
CFA (one f32 per site) and writes linear camera RGB (four f32 lanes per pixel).
The caller phases the filter word to the input origin. The existing RCD
dossier covers version-6 params, migration, commit, detail masks and strips.

## Dispatch and numeric paths

- `src/iop/demosaic.c:55–76,1357–1458` defines PPG 0, AMaZE 1, VNG4 2,
  mono passthrough 3, photosite color 4, RCD 5, LMMSE 6 and true mono 7.
  The Bayer dual pairs are RCD + linear VNG (2053) and AMaZE + linear VNG
  (2049). Markesteijn 3-pass dual (3074) belongs to X-Trans and is already
  implemented. AMaZE, AMaZE dual and LMMSE have no darktable OpenCL primary.
- `src/iop/demosaic.c:262–289,641–731,836–902` selects reduced resolution for
  Bayer previews at scales up to and including 0.5 and for thumbnails via
  mip quality. Four-color Bayer, true mono and detail mask requests force
  full demosaic. At full quality the primary switches to VNG4 when either
  dimension is below 16, except for the two generic passthrough modes. Fast
  and preview pipes suppress dual, capture sharpening, green equilibration
  and color smoothing. Reduced resolution bypasses the primary.
- `src/iop/demosaicing/ppg.c:19–222` fills the three-pixel border, optionally
  prefilters green using the version-6 median threshold (default 0, range
  0–1), estimates green along the preferred axis and fills missing colors
  from color differences. The standalone margin is 100000. The existing
  RCD port implements these passes, including shipped GCC expression grouping.
- `src/iop/demosaicing/passthrough.c:20–61` copies the sampled value, preserving
  its sign, to RGB or to the sampled CFA channel only. Both write lane 3 as
  zero. True mono is a separate four-lane buffer copy in `process`.
- `src/iop/demosaicing/vng.c:20–141,171–328` first interpolates four separate
  channels (the second green is remapped to lane 3), then uses the 64 entry
  variable-gradient table when called in full VNG mode. Linear-only dual
  skips the gradient pass. Bayer combines the two green lanes after VNG.
- `src/iop/demosaicing/amaze.cc:129ff` and
  `src/iop/demosaicing/lmmse.c:120ff` are independent primary algorithms.
  `process` passes the processed maximum to AMaZE and the version-6 refine
  choice (default 1, range 0–4) to LMMSE.
- `src/iop/demosaicing/dual.c:25–88` takes high-detail RGB, linear-only
  VNG smoothed twice, and a Scharr detail mask derived from WB-adjusted
  high RGB. Threshold 0 bypasses the blend unless displaying the mask.
  The threshold (default 0.2, range 0–1) maps to
  `0.005f * powf(threshold, 1.1f)`; the sigmoid mask is blurred at sigma 2.
  The mask display writes lane 3. For ordinary output the mask weights the
  high-minus-low difference and lane 3 is zero.

## Reduced-resolution kernels

`src/develop/imageop_math.c:597–734,737–912` are exported from the shipped
`libdarktable.dll`. Both ignore ROI x/y, use the reciprocal output scale as
an f32 footprint, and truncate the source position before calculating the
fraction. Half-size takes a count rounded from half the footprint and aligns
to a red-first 2×2 block. Each block yields red, a sum of the two green
samples and blue. The mono route rounds the whole footprint and uses single
sites. Both accumulate the top-left, left edge, top edge, interior, optional
right edge and optional bottom edge in that order. Clipping near the final
rows or columns changes the divisor. Mono still uses integer division by two
in its truncated divisor. Both floor the sum before normalization and write
zero to lane 3. The CPU dispatcher uses the mono kernel for both
passthrough methods.

OpenCL chooses the mono kernel only for Bayer method 3
(`src/iop/demosaic.c:981–1001`). The kernels are in
`data/kernels/demosaic_ppg.cl:471ff` and
`data/kernels/demosaic_other.cl:65ff`. Full-resolution passthrough kernels
are in `demosaic_other.cl:25–62`.

## Oracle coverage

Compare every output lane against shipped bytes. For reduced resolution use
all Bayer phases, odd dimensions, integer and fractional footprints, signed
samples and right/bottom clipping. Compare the exports with one and eight
OpenMP workers, and compare the Rust output at both worker counts. Use the
shipped PPG and passthrough workers on the same synthetic CFA inputs.
Exercise the native GPU demosaic selector and compare four-lane GPU outputs
against the CPU reference without changing the 1e-5 ceiling.

## Shipped Windows arithmetic and implementation

- `libdarktable.dll` exposes the two CPU zoom functions directly. The rebuilt
  `develop/imageop_math.c.obj` GCC optimized dump identifies the exact shipped
  arithmetic. Mono accumulates four independent lanes in the edge and interior
  loops and reduces them by pairs before the scalar remainder. Half-size uses
  two lanes vertically and four horizontally, beginning at four taps. Its top
  edge always has a scalar remainder. The half-size interior scalar remainder
  adds the two greens individually, beginning at the bottom-left site.
- In the fully covered sampling region, the two bottom corners are combined
  before adding them to the sum. The mono worker multiplies their horizontal
  interpolation by the bottom weight. Half-size weights each corner before
  adding the pair. At DLL addresses `0x1fd74ea77` and `0x1fd74ea9d`, red and
  half-green divide in two lanes while blue multiplies by the reciprocal.
- Bayer VNG shares the ordered gradient terms with X-Trans. It uses an 8×2
  phase table and four channels throughout interpolation. It averages the
  green lanes before the final clip. Both variants use the shipped reciprocal
  for the accepted direction count. The existing X-Trans path clips only
  after interpolation and continues to emit zero in lane 3.
- The dual Bayer route calls the same mask, sigmoid, Gaussian and chroma
  smoothing math used by the X-Trans port, with RCD supplying high-detail
  pixels and four-channel linear VNG providing low detail. The oracle calls
  shipped object workers for RCD, linear VNG, chroma smoothing and final
  blending, plus exported mask and Gaussian code from the shipped library.
- The WGSL twins track the defined CPU output, including zero in the
  passthrough fourth lane and CPU-style preview edge normalization. Darktable's
  OpenCL mono passthrough fills all four lanes. Its preview kernels also
  differ in sampling and treatment of negative sites. Use separate OpenCL
  timing and CPU pixel comparisons.
