# Chromatic aberration: darktable and GreyCard

## Source and algorithm

darktable has two materially different corrections. `cacorrect.c` operates on raw mosaic data: it estimates channel displacement from color-edge evidence, fits local polynomial shifts by tiles, and resamples the CFA image with guards against excessive color shifts. It is a raw-stage operation before demosaic. `cacorrectrgb.c` operates after demosaic: `get_manifolds`, `normalize_manifolds`, `apply_correction`, `reduce_artifacts` and `reduce_chromatic_aberrations` detect and reduce RGB edge fringes. See `spikes/s4_dt_build/src/src/iop/cacorrect.c` and `cacorrectrgb.c`, particularly `process` and `commit_params`.

GreyCard's `greycard-core/src/develop/ca.rs` and `greycard-gpu/src/ca.rs` implement RawTherapee's `CA_correct_RT.cc`: interpolate green at red/blue CFA sites, form tile-wise quadratic-fit sums, use `fit_votes` for CPU coefficient fitting, then `apply_ca` resampling and `avoid_color_shift` guards. GreyCard runs this against raw mosaic data. It is not algorithmically equivalent to darktable's RGB `cacorrectrgb`, and its RawTherapee lineage must not be represented as darktable parity.

## Controls and UX

darktable raw `cacorrect` exposes iterations (once through five, default twice) and an avoid-color-shift toggle. `cacorrectrgb` exposes guide channel (default green), radius (default 5), strength (default 0.5), standard/darken-only/brighten-only mode, and refine-manifolds for very large CA. GreyCard's raw options are iteration count (default two) and avoid-color-shift (default on); its broader lens UI also offers manual radial red/blue CA offsets, which are a separate model-based correction. Global is the natural scope for lens CA. Local use is appropriate for RGB residual correction but generally not for raw mosaic realignment: applying it only to a painted region risks an abrupt channel-registration seam. A feathered LUMINEXIS layer could scope the post-demosaic correction.

## Quality strengths and failure cases

darktable's dual path covers sensor-level lateral displacement and residual RGB fringes. Raw-stage correction preserves the distinction between CFA samples, but tile-fit estimates can be unstable where there are few suitable edges or strong colored detail; a false shift can soften single-pixel detail. RGB correction can reduce demosaic color halos but can desaturate legitimate colored edges or create small bright/dark seams at abrupt boundaries.

GreyCard's fitted raw CA is parallelized and has explicit per-tile voting/variance gates and per-pixel overshoot/color-shift guards. It can fail when the scene has little edge evidence, repeated colored detail confuses votes, or a tile includes mixed displacement. It may overcorrect a camera/lens combination whose residual CA is mostly already corrected by the camera pipeline. Current source comments call out decision changes at vote variance gates and per-pixel guards from last-bit rounding.

No matched RAW crops were made. Compare a high-contrast edge near the frame corner, fine colored fabric, and low-texture regions, separately at raw stage and post-demosaic.

## Headless render status (P5-28 continuation)

No CA comparison is claimed. The available D750 fixture is a small-component scene, not a documented corner-edge CA target. GreyCard's `develop` CLI exposes manual radial red/blue lens offsets, while darktable separates raw `cacorrect` from post-demosaic `cacorrectrgb`; those controls do not define a matched pair. A useful next run needs a representative corner-edge source and separate raw-stage and RGB-residual comparisons. No CA timing is recorded.

## Speed and GPU-friendliness

The inspected darktable 5.6.2 `cacorrect.c` and `cacorrectrgb.c` expose CPU processing paths; neither source defines `process_cl`, so do not assume these two modules accelerate through OpenCL. GreyCard's raw path is GPU-heavy and data-parallel, with CPU tile voting between GPU measure and resample; its source estimates 812 MiB working set at 45 MP. That is a large memory footprint, despite good throughput potential. Exact per-module head-to-head timings are unavailable. The algorithm must be placed at the correct pipeline stage; benchmarking a post-demosaic-only port against raw CA would be misleading.

## Port effort and LUMINEXIS fit

Exact darktable port effort is high because both operations, CFA/channel order, tile fitting, resampling, correction guards and CPU/OpenCL bit behavior must be covered. GreyCard faithful port effort is medium/high if only its raw RT algorithm is selected, including significant memory and numerical work. LUMINEXIS needs darktable's two distinct operators for bit-exact compatibility, regardless of whether an optional GreyCard-style raw-CA mode is also offered. Do not bind production to the darktable bridge.

## Recommendation for the owner

**Recommend darktable for the canonical CA implementation**, preserving raw `cacorrect` and post-demosaic `cacorrectrgb` as separate operations. GreyCard's RawTherapee-derived raw method is an optional comparison candidate, not a replacement for darktable parity. The split provides a correct stage-specific control model and supports the project's darktable oracle requirement. Alternative: adopt GreyCard's raw correction as a non-parity optional mode if benchmarked corner crops show better correction with less detail loss and its memory cost is acceptable.

**Confidence: high** on stage distinction and parity fit; **medium** on comparative visual quality (not rendered here).
