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
  `process` passes the minimum processed channel maximum to AMaZE. LMMSE
  receives the maximum and the version-6 refine choice (default 1, range 0–4).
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

## AMaZE and LMMSE worker evidence

`cref/bayer_lowering.py` replays the shipped CMake compilation commands with
GCC 16.2.0. It compares the `.text` and `.rdata` sections byte for byte against
both shipped objects before using the associated optimized dumps. The dumps
and disassembly are written under the crate's ignored target directory.
`cref/bayer_preview.py --advanced` invokes the shipped workers directly and
captures primary AMaZE, its dual blend and mask, and every LMMSE refine value.

- **AMaZE** (`amaze.cc:129–1339`) uses 160×160 tiles at 128-pixel steps.
  The worker allocates 1,448,767 bytes once and aligns to 64 bytes.
  In the verified GCC dump, relative to the aligned base, green starts at
  byte 0, CFA at 1,281,920, Nyquist flags at 1,384,448 and the Nyquist texture
  test at 1,397,376. The red/blue green-difference planes alias the alternative
  vertical difference plane at 615,168. The secondary Nyquist flags alias the
  squared color-difference plane at 820,224. Tile entry clears the main
  Nyquist flag range (`amaze.cc:272`). The texture branch clears the
  secondary flags later (`amaze.cc:760`).
- **AMaZE arithmetic** (`amaze.cc:33–88,394–1332`). The border fill precedes
  cardinal gradients and color differences, Nyquist refinement, diagonal
  interpolation, and output. The scale-by-two helpers manipulate binary32
  exponent bits and preserve signed zero. The shipped object uses scalar
  `divss` and a packed `divps` site, with no reciprocal approximation or FMA
  instruction in the worker. `_clampnan` bounds infinities, replaces NaN with
  the midpoint and returns ordinary finite samples directly. The primary
  writes RGB and leaves lane 3 to its caller. The top corner fill at
  `amaze.cc:345–376` reaches source coordinate 32 even though the module's
  small-image fallback in `demosaic.c:672–674` only switches below 16.
  The native dispatcher serves dimensions 16 and above with the flat-index
  rule below. `cref/amaze_prefix.py`
  pins the shipped AMaZE object and captures CFA, green, squared gradients
  and both directional weights at worker offset `0xca9`, after the gradient
  pass and before the color-difference pass. It reads the original allocation
  pointer from stack slot `0x230` and rounds it up to 64 bytes as the worker
  does. The probe compares the lanes defined by each pass in the current tile.
  Both scalar and packed gradients use
  `(abs(next2 - center) + abs(next1 - previous1)) + (abs(center - previous2) + eps)`.
- **AMaZE directional and Nyquist scratch** (`amaze.cc:408–633,693–777,887–1050`).
  The shipped worker associates the CFA subtraction with the first weighted
  contribution in the adaptive cardinal path. The Hamilton–Adams fallback
  subtracts the CFA after combining both contributions. The saturation
  pass uses already updated neighbors on its left and above. Some halo cells
  carry data from later passes of a previous tile through the scratch aliases.
  The native traversal retains the diagonal estimates in the vertical difference
  plane and the two final chroma differences in the alternative vertical plane.
  The saturation gate compares the inherited cells before it compares the
  pass's written rectangle. All stage inputs come from Rust. The diagonal
  passes use one half-resolution slot per horizontal CFA pair, with absolute
  gradients from the red or blue site and squared differences from green.
  The preferred diagonal-weight pass reads weights that it has already
  updated on the preceding row. Nyquist scoring uses GCC's pairwise tap sums
  and interleaves the color-difference and CFA-gradient terms. The fixed
  16-site border fills can wrap into the next scratch row. The lower fill can
  also spill beyond the CFA and green planes and their 128-byte padding.
  For the 289 × 257 probe this writes into the primary Nyquist plane on
  tiles beginning at row 112. Twenty-five score-negative sites retain raw
  bytes from that spill, which also contribute to the majority filter. The
  131 × 135 fixture covers the right-edge row wrap as well.
- **AMaZE reconstruction** (`amaze.cc:637–688,779–883,1052–1332`).
  The cardinal variance stage chooses between two directional weights. The
  Nyquist area and curvature stages use the byte view of the squared-difference
  plane, including when the tile does not clear secondary flags. Green is
  interpolated at red and blue sites, refined in Nyquist regions and optionally
  corrected from diagonal red plus blue. The chroma pass splits the differences
  by CFA color and estimates the missing chroma with four diagonal taps.
  GCC reduces its four weighted terms as `(SE + NW) + (SW + NE)`. The NE
  estimate's vertical tap is SE of the center. At green sites the shipped
  output combines the two vertical products and the two horizontal products
  separately. The divisor's grouping differs with the row's Bayer phase.
  The CPU dispatcher emits zero in lane 3 before the existing dual blend
  or mask display. It supplies the processed minimum to the primary.
- **Directional scratch probes.** The pinned worker instruction offsets are
  `0x1264` for adaptive cardinal differences, `0x19ee` for bounded differences,
  `0x23a3` for the secondary Nyquist mask, `0x2a04` for diagonal gradients
  and retained Nyquist scores and primary flags, `0x3291` for diagonal
  interpolation, and `0x3443` for combined red plus blue. The additional probes
  use `0x1dcd` for cardinal weights, `0x2a04` for Nyquist-refined green
  and its difference plane, and `0x519b` for final green and chroma. The test checks
  their written regions across 13 tiles, all four Bayer phases and three
  clipping points. The Bayer dispatcher tests also cover the AMaZE primary,
  dual blend and dual mask using the advanced Bayer capture set.
- **LMMSE** (`lmmse.c:79–112,120–571`) first calls PPG with margin 4.
  Each worker allocates and clears six 136×136 f32 planes once. Tiles step
  by 112, with 128 interior samples before trimming their overlap. Gamma
  conversion uses two 65,536-entry tables built in f64 and stored as f32.
  GCC folds `j / 65535.0` to multiplication by an f64 reciprocal, then
  applies the input and output `log` and `exp` formulas. The f32 lookup uses
  a truncated index and linear interpolation. The worker calculates two
  directional color differences, their low-pass values and variance-weighted
  estimates, then reconstructs RGB and applies the chosen correction.
  Values 0 through 4 run 0, 1, 3, 3 and 3 median passes and 0, 0, 0, 1 and 2
  iterative refinements, respectively. In the shipped lowering of the
  horizontal nine-tap mean (the `mu_783` expression in the matched dump),
  GCC uses `(p9 + (p5 + p6)) + ((p7 + (p1 + p2)) + (p8 + (p3 + p4)))`
  before multiplying by the rounded f32 reciprocal of nine. GCC emits
  different associations for the four-site, two-site and scalar tails of the
  directional, bilinear and refinement loops. The refinement weights use
  `rcpps` followed by `2r - (d * r) * r` in the worker at offsets including
  `0x206b1` in the translation unit. The scalar-site path still packs
  directions for the weights, with `divss` for the final division. Rust uses
  the same Intel reciprocal table as RCD. The SSE path packs contiguous
  low-pass sites and four same-phase estimator sites. The refinement can
  use hardware reciprocal seeds after the existing all-bin check agrees
  with the Intel table. LMMSE takes the processed maximum
  across the three RGB channels, with a minimum of 1.0 in the dispatcher.
  AMaZE takes the processed minimum.
- **Worker-count sensitivity.** The 33×35 and 119×95 signed mosaics agree
  at 1 and 8 workers in all phases and modes. All 64 captures at 289×257
  differ between worker counts across signed and nonnegative inputs. AMaZE includes cases with differences on
  rows 127 and 255, immediately before its 128-pixel tile steps. LMMSE
  differs with refinement disabled as well as enabled. Across the expanded
  capture set, 30 of 144 AMaZE-family results and 60 of 260 LMMSE results
  differ between one and eight workers. Both implementations
  reuse their per-thread work planes across tiles.
- **Parity reference (owner, 2026-12-22).** AMaZE/LMMSE reference =
  darktable 5.6.2 at 32 OpenMP threads, static schedule. See
  [ADR-004](../adr/ADR-004-amaze-lmmse-32-thread-reference.md). Native CPU
  and GPU emulate 32 virtual workers with the libgomp static partition of
  the collapsed tile index, including the measured default `simd:static`
  split. Each virtual worker zeroes its scratch once and walks its block
  in order. The real pool width does not change the output. For LMMSE,
  preserve the one-time zero initialization and the leftover planes inside
  each virtual worker. For example, the full-tile CFA write starts at
  scratch coordinate (4, 4), but the reconstruction later reads around
  that rectangle, where untouched scratch values can persist.

## Native GPU preview selection

For regular Bayer, `demosaic.c:262–289,915–1010,1197` uses reduced demosaic
at preview scales through 0.5 unless a detail mask requires full demosaic.
With OpenCL it chooses the mono sampler only for monochrome passthrough,
so photosite color uses half-size. Native `lx-pipe` applies these selection
rules when supplied a Bayer preview scale. For full demosaic it suppresses
dual in preview and resamples before lens and geometry. The preview geometry
uses the same scale for lens calibration and for transforming the
full-resolution crop rectangle. The standalone sampling API keeps the CPU
mode-selection contract for direct pixel comparisons.

## Small AMaZE mosaics

`amaze.cc:294–387` indexes the CFA as `row * width + column`. The corner
fills reach coordinate 32 and the far reflection can use coordinate −1 at
size 16. A reflected column can address a neighboring row of the same CFA.
The worker has no check against the allocated mosaic extent, and the Bayer
dispatcher supplies an ROI pointer without requiring initialized padding at
either end (`demosaic.c:645–650,766–798,873–877`). Reads outside the CFA can
therefore depend on allocator padding or adjacent data.

`cref/amaze_small.py` gives the SHA-256-pinned shipped worker an aligned
pointer into controlled backing and varies the padding on both sides. At
one worker, 963 of 1,292 size and phase pairs change when only that backing
changes. All zero-backed outputs match a repeat at one worker. The native
CPU and GPU preserve a flat source index in `[0, width * height)` even when
the mirrored column crosses a row. They return positive zero for all other
indexes, including when the caller's allocation has usable storage beyond
the ROI. The CPU test pins the zero-backed one-worker digests. Dimensions
below 16 use the VNG4 fallback.

## Native advanced GPU Bayer methods

AMaZE (1), AMaZE dual (2049) and LMMSE (6) are available in the native Bayer
stage. Full preview suppresses the AMaZE dual blend. The RAW stage supplies
the processed RGB minimum to AMaZE and the maximum to LMMSE. LMMSE shares
the CPU gamma LUTs and uses the Intel reciprocal seed table for iterative
refinement. Its PPG edge step uses margin 4 and the shipped row-dependent
association. The shader uses the same ordered arithmetic for each packed
and scalar loop tail as the CPU port.

Both methods initialize scratch once and reuse it in canonical tile order,
including across queue submissions. The GPU allocates 443,904 bytes of LMMSE
scratch or 2,406,420 bytes of AMaZE scratch independent of the frame size.
AMaZE saturation processes horizontal
recurrences by row and vertical recurrences by column. Its preferred-weight
passes synchronize adjacent rows before using their updated weights. The
byte views of the Nyquist planes retain the corner spill and squared-difference
alias. The GPU applies the existing Bayer dual blend and mask to the AMaZE
primary on device. The shared Scharr shader corrects the luma square root
using a fused residual and the midpoint to the adjacent binary32 value.
On the Leica mosaic at zero threshold, the uncorrected square root changed a
mask lane by 5.38e-5. The corrected mask matches the CPU bits on that frame.
