# Chromatic aberration: darktable and GreyCard

## Source and algorithm

darktable has two materially different corrections. `cacorrect.c` operates on raw mosaic data: it estimates channel displacement from color-edge evidence, fits local polynomial shifts by tiles, and resamples the CFA image with guards against excessive color shifts. It is a raw-stage operation before demosaic. `cacorrectrgb.c` operates after demosaic: `get_manifolds`, `normalize_manifolds`, `apply_correction`, `reduce_artifacts` and `reduce_chromatic_aberrations` detect and reduce RGB edge fringes. See `spikes/s4_dt_build/src/src/iop/cacorrect.c` and `cacorrectrgb.c`, particularly `process` and `commit_params`.

GreyCard's `greycard-core/src/develop/ca.rs` and `greycard-gpu/src/ca.rs` implement RawTherapee's `CA_correct_RT.cc`: interpolate green at red/blue CFA sites, form tile-wise quadratic-fit sums, use `fit_votes` for CPU coefficient fitting, then `apply_ca` resampling and `avoid_color_shift` guards. GreyCard runs this against raw mosaic data. It is not algorithmically equivalent to darktable's RGB `cacorrectrgb`, and its RawTherapee lineage must not be represented as darktable parity.

## Controls and UX

darktable raw `cacorrect` exposes iterations (once through five, default twice) and an avoid-color-shift toggle. `cacorrectrgb` exposes guide channel (default green), radius (default 5), strength (default 0.5), standard/darken-only/brighten-only mode, and refine-manifolds for very large CA. GreyCard's raw options are iteration count (default two) and avoid-color-shift (default on); its broader lens UI also offers manual radial red/blue CA offsets, which are a separate model-based correction. Global is the natural scope for lens CA. Local use is appropriate for RGB residual correction but generally not for raw mosaic realignment: applying it only to a painted region risks an abrupt channel-registration seam. A feathered LUMINEXIS layer could scope the post-demosaic correction.

## Quality strengths and failure cases

darktable's dual path covers sensor-level lateral displacement and residual RGB fringes. Raw-stage correction preserves the distinction between CFA samples, but tile-fit estimates can be unstable where there are few suitable edges or strong colored detail; a false shift can soften single-pixel detail. RGB correction can reduce demosaic color halos but can desaturate legitimate colored edges or create small bright/dark seams at abrupt boundaries.

GreyCard's fitted raw CA is parallelized and has explicit per-tile voting/variance gates and per-pixel overshoot/color-shift guards. It can fail when the scene has little edge evidence, repeated colored detail confuses votes, or a tile includes mixed displacement. It may overcorrect a camera/lens combination whose residual CA is mostly already corrected by the camera pipeline. Current source comments call out decision changes at vote variance gates and per-pixel guards from last-bit rounding.

## P5-36 real-photo comparison

Screened 165 RAW files from the two local corpora. LibRaw produced 153 screening thumbnails and could not render 12 files. The Leica M10 with 35 mm Summicron and Nikon D70s at 35 mm show lateral fringing on a roof against sky and on sailboat rigging. The Fujifilm X100T fixed 23 mm lens supplies an X-Trans ridge against sky with a small baseline residual. The Nikon D2H ColorChecker tests intentional colour boundaries. A Leica SL2 with 75 mm TTArtisan supplies an additional full-frame render set. All source hashes matched. No external RAWs were needed.

For each photo, darktable 5.6.2 rendered a baseline, Bayer raw CA, post-demosaic RGB CA and both stages. GreyCard rendered its own baseline with `--no-ca` and its default measured raw CA. Compare each correction with its own baseline because the two engines differ in demosaic, highlight handling, exposure, colour rendering and sometimes active-area crop. Full frames, 100% and nearest-neighbour 200% crops, timings and measurements are under `D:/Dev-temp/luminexis/P5-36/review/`.

The edge metric is the span between the outermost R/G/B 50% crossings along the edge normal, in native output pixels. It averages 32 profiles along each short edge, normalizes each channel to its flank values and uses bilinear samples at quarter-pixel intervals. The CSV retains signed R−G and B−G offsets. It rejects profiles with less than eight code values of contrast in any channel or without a unique rising midpoint crossing. Small differences can depend on scene texture, clipping and the rendering pipeline.

| Sampled edge | darktable baseline | Raw | RGB | Both | GreyCard baseline | GreyCard raw |
|---|---:|---:|---:|---:|---:|---:|
| M10 left roof | 0.52 | 0.25 | 0.04 | 0.01 | 0.50 | 0.20 |
| M10 right roof | 0.72 | 0.31 | 0.48 | 0.34 | 1.11 | 0.33 |
| D70s mast | 0.85 | 0.54 | 0.15 | 0.14 | 0.80 | 1.11 |
| D70s thin spar | 0.15 | Rejected | 0.03 | 0.22 | 0.20 | Rejected |
| X100T left ridge | 0.19 | 0.19 | 0.17 | 0.17 | 0.25 | 0.58 |

### Failure cases and interaction

- **Over-correction.** On the D70s mast, GreyCard reduced the blue displacement but increased the red residual from −0.31 to −1.11 px. On the M10 right roof it moved the red crossing from −0.83 to +0.22 px while improving the overall span. Darktable combined worsened the thin D70s spar span relative to the baseline and RGB-only render. The raw-only spar profiles failed the measurement gate. Darktable's raw avoid-colour-shift switch made little difference to the three accepted Bayer edges where it was tested.
- **Intentional colour edges.** On the D2H chart, the 95th-percentile change in `(R−G, B−G)` relative to each engine’s baseline was 17.0 code values at the salmon patch boundary for darktable raw, 18.1 for RGB, 29.1 for both and 12.0 for GreyCard raw. In the patch interior it was 1.0, 3.0, 3.0 and 1.4. The RGB-only and combined crops also show smoother colour texture. On the D70s, RGB strength 4 visibly desaturates the warm mast.
- **X-Trans.** Darktable raw correction requires Bayer RGB. On the X100T its render matched the baseline pixel for pixel, and the combined render matched RGB-only. The current GreyCard snapshot also has a distinct `ca_xtrans.rs` path. The CLI logged an order-4 fit from 1,214 tiles with maximum modeled shifts of 1.13 px red and 1.47 px blue. The ridge is a low-residual control, so the fit magnitude alone does not demonstrate a visible gain.
- **Lensfun TCA.** Darktable orders raw CA before demosaic and profile correction, and RGB CA after lens correction. Two darktable CLI attempts at a TCA-only history left decoded output pixels unchanged. The native LUMINEXIS lens operator verified the X100T calibration with only TCA active on rendered frames. The ridge span went from 0.19 to 0.16 px on the darktable baseline and from 0.25 to 0.20 px on the GreyCard baseline. Forced TCA over GreyCard raw shifted the span from 0.58 to 0.55 px, still worse than profile TCA by itself. TCA applied after the darktable RGB export raised the span from 0.17 to 0.22 px. That render tests the reverse of darktable’s native stage order. GreyCard's CLI suppressed profile TCA when it had a measured raw fit and retained distortion and vignetting, as specified by `greycard-edit/src/lens.rs::over_measured_ca`. Prefer a suitable profile's TCA or measured raw CA for alignment, with optional RGB cleanup after lens correction.
- **GreyCard defringe.** GreyCard defringe alone reduced its D70s mast span from 0.80 to 0.19 px. Its raw-plus-defringe mast profile failed the midpoint gate. Applying the existing LUMINEXIS GreyCard defringe port to darktable exports reduced the mast span from 0.14 to 0.09 px after both CA stages, while leaving the thin spar near 0.21 px. This latter test used full-frame sRGB exports converted to linear Rec.2020 for the operator and back. Defringe can reduce local chroma and affect the crossing metric without reconstructing mosaic registration.

## Speed and GPU-friendliness

The shipped darktable 5.6.2 CA modules expose CPU processing paths and define no `process_cl` entry points. Their standalone raw and RGB runs took 0.441 s and 1.113 s respectively on the 23.8 MP Leica M10. The GreyCard GPU path uses CPU tile voting between GPU measurement and resampling, and its source estimates an 812 MiB working set at 45 MP. The GreyCard CLI captures record whole-develop wall time and fit diagnostics. See [P5-36 result](../../tasks/P5-36-result.md) for timings and parity scope.

## Port effort and LUMINEXIS fit

An exact darktable port must cover both operations, CFA/channel order, tile fitting, resampling and correction guards. Validate each operator against the shipped darktable 5.6.2 object, then check 1/8-worker determinism and GPU output and throughput under `docs/PORTING.md`. Production remains bridge-free.

## Recommendation for the owner

**Choose darktable CA**, with raw `cacorrect` for Bayer and `cacorrectrgb` as a separately enabled post-demosaic control. Both engines reduced the Leica roof fringes. Darktable's RGB option cleaned the D70s rigging where GreyCard raw increased the measured mast residual, and it ran on the X-Trans file. The separate stages let users avoid stacking raw correction with profile TCA or applying RGB cleanup to intentional colour detail. The choice preserves darktable history compatibility. Keep the selected GreyCard defringe as a separate downstream control.

**Confidence is high** on stage and history compatibility and **medium** on comparative image quality across lenses. The crop set is small and the two render pipelines differ.
