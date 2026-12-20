# Markesteijn 1-pass CPU dossier (darktable 5.6.2)

Paths relative to `spikes/s4_dt_build/src/src`.

## Scope and dispatch

`iop/demosaic.c:52–76,1357–1458` defines method 1025, the X-Trans single-pass method. See the RCD dossier for shared version-6 parameters, commit and pipeline dispatch. `demosaic.c:849–855` calls `xtrans_markesteijn_interpolate(out,in,width,height,xtrans,1,9)` on the full CPU path. Optional stages, strip scheduling and preview dispatch are outside this kernel port. Input is linear camera CFA, output four f32 camera RGB lanes, lane 3 untouched by Markesteijn. `vng.c:20–141` overwrites the 12-pixel border by linear interpolation and clips negative lanes. No full VNG pass is needed.

## Source sequence and constants

- `common/darktable.h:276–278`: tile 122; `xtrans.c:59–100`: four RGB candidates, hex offsets keyed by 3x3 phase, locate solitary green. `develop/imageop_math.h:196–205`: CFA lookup modulo 6, with 600 added for negative offsets.
- `xtrans.c:102–181`: tile pad 12, stride 98; mirrored sample or 3x3 same-color average beyond image. Clip input at zero. Copy tile to four candidates. Scratch is per-thread, `122*122*19*4` bytes before alignment.
- `xtrans.c:189–241`: paired red/blue green bounds from six neighbors. The loop mutates row and col for vertical pairs, using signed C remainder.
- `xtrans.c:245–265`: four directional green estimates, constants 0.6796875, 0.1796875, 0.87109375, 0.13, 0.359375, 0.640625, 0.12890625 (f32). Clamp to green bounds; XOR candidate index for solitary-green row.
- `xtrans.c:294–353`: six directional red/blue estimates around solitary greens; direction score is sum of two squared differences for each of two colors. Inset 6.
- `xtrans.c:355–396`: interpolate opposite color at red/blue sites, then red and blue in 2x2 green blocks. Preserve directional tie comparison and in-place traversal. Insets 6 and 8.
- `xtrans.c:409–446`: BT.2020 YPbPr (coefficients 0.2627, 0.6780, 0.0593, 0.56433, 0.67815), squared second differences in each candidate direction, insets 8 and 9.
- `xtrans.c:448–507`: threshold eight times minimum derivative, 3x3 count and rolling 5x5 sum; accept candidates at least max minus max/8, average and floor at zero. Interior starts at inset 12. No second candidate set in single pass.
- `vng.c:30–133`: outermost one-pixel edge uses unweighted available neighbors, subsequent ring uses 3x3 same-color weights 2 on cardinal and 1 on diagonal. Interior remains Markesteijn. All arithmetic f32 except integer offsets/counts, and initial `fmax` promotion.

## Oracle and hazards

Use zero-tolerance four-lane comparison against shipped object. Source arithmetic can reassociate in GCC release, so inspect outlined worker lowering and border worker if residuals occur. Multiple tile phases arise because stride 98 is not divisible by six; keep global coordinates. Test phase offsets, flat, gradient, edge, clipped and tile seams. Start with dimensions >= 24 to avoid ambiguous narrow-image border skip behavior. Shipped symbol census shows the outer function is inlined; the outlined tile worker and linear border function survive. Need recover exact context from process disassembly before invoking worker.

## Measured lowering (phase 1)

The shipped tile worker is at object text `0xd330`; the parent is inlined into `process`. The OpenMP argument struct is reconstructed by following writes at `process+0x1910` onward (see driver). `_vng_lininterpolate` remains callable. The scratch is zeroed in the harness as in RCD's shipped reference; repeated synthetic outputs agree. The actual pixel arithmetic executes unchanged shipped bytes. The input matrix and hex setup are native C source-order transcription.

Existing GCC optimized dump `ports/lx-op-demosaic-rcd/cref/probe/tu.optimized`, function `xtrans_markesteijn_interpolate._omp_fn.0`, establishes the arithmetic changes: `g_542`, `_1184`, `_1185` for the 2x2 green blocks, `_1203` for the symmetric branch, `_2232` etc. for solitary-green color sums, `vect_y_409.3861_802` and `vect_y_1031.3890_546` for vector Y conversion (B+G then R), and `_3158`/`_3143` for opposite-color interpolation (subtract the sum of neighboring greens). The final averaging uses `divss` followed by three `mulss` at `0x104bc–0x104cf`. The initial scalar transcription had 2889 mismatching lanes; after these measured lowering corrections, all 80328 lanes of the five synthetic fixtures match in debug and release. No hardware reciprocal approximation instruction was found in the outlined worker.

Phase 1 gate extended to all 36 translated CFA phases, edge/clipped/flat fixtures, larger tile seams and a 128x128 X-T5 CFA crop: 43 fixtures, 579076 four-channel lanes exact. The Rust kernel now uses `lx-par` across disjoint full tile-row bands, with a serial partial tail and serial border pass; one versus eight worker outputs are bit identical for a 419x567 frame. Detailed commands, hashes, limitations and first-mismatch progression are in `docs/tasks/P4-75-result.md`.

## Phase 2 Markesteijn 3-pass CPU path

- `demosaic.c:68–74,848–855,1375–1402` selects method 1026 and supplies three passes and X-Trans filter code 9. It uses the same version-6 parameters, phased CFA, linear camera RGB and CPU strip dispatch as method 1025.
- `xtrans.c:62–126` sets eight directions, 35 floats of scratch per tile pixel, 17 pixels of padding and an 88-pixel stride. `xtrans.c:267–295` preserves the first four RGB candidates at the end of pass 0 and performs in-place green recalculation on the copied candidates in passes 1 and 2, six pixels in from the tile edges. The shipped GCC dump (`val_1526`, `val_1577`, `val_1628`) shows the sum `(G_far - 2*C_near) + ((2*G_near + 3*C_center) - C_far)`, multiplied by the rounded f32 reciprocal of 3 before the green clamp.
- `xtrans.c:297–393` uses inset 5 for solitary greens and opposite chroma, and inset 4 for green blocks. Green blocks visit four candidates from the active set and use all eight hex offsets. `xtrans.c:395–476` restores the base of the candidate array, repeats the derivatives across eight directions and uses insets 13, 14 and 15 for YPbPr, derivatives and homogeneity respectively.
- `xtrans.c:478–512` computes the acceptance threshold across all eight scores before quenching the lower score of each corresponding pair. Ties keep both scores. The shared linear border pass uses width 17.
- The oracle invokes the existing outlined worker with `passes=3`, `ndir=8` and `pad=17`, then calls the shipped linear border function. Compare all four lanes at zero tolerance on the Phase 1 inputs before enabling parallel bands.
- The two-lane derivative epilogue (`vect__1283.3829`, `vect__1281.3816`, `vect__2380.3843`, `vect__2382.3845` in the GCC dump) groups each pair of neighbors before subtraction, then adds squared Pr and Pb before Y. The four-lane body and scalar remainder subtract neighbors in succession and sum Y, Pb and Pr in that order. A shipped scratch inspection showed identical RGB candidates and derivative differences in the last two derivative columns of a full tile. Matching that epilogue removed all 58 output mismatches.

## Phase 2 mode inventory

`demosaic.c:68–74,1399–1402` exposes X-Trans VNG (1024), Markesteijn 1-pass (1025), Markesteijn 3-pass (1026), monochrome passthrough (1027), frequency domain chroma (1028), photosite color debug passthrough (1029) and Markesteijn 3-pass dual (3074). Both X-Trans passthrough IDs are mapped to the corresponding common CPU paths. For dual mode, `dual.c:30–88` blends the high-detail Markesteijn 3-pass result with VNG linear-only (`TRUE`), followed by two color-smoothing passes on that low-detail result. The mask uses Scharr detail, a threshold blend and Gaussian blur.

## Phase 2 X-Trans VNG CPU path

- `demosaic.c:848–855` calls `vng_interpolate` for method 1024 with filters 9 and `only_vng_linear=FALSE`. Version-6 params and linear camera CFA/RGBA match the other X-Trans modes. The dedicated path has no method-specific numeric parameter. Its X-Trans grid has 36 phases and three colors without Bayer green mixing (`vng.c:171–199`).
- `vng.c:20–131,199–203` first applies the shared linear interpolation to every pixel. It uses unweighted neighbors on the outermost edge, including the sampled value when a color is absent there, and cardinal weight 2, diagonal weight 1 elsewhere. It clips negative values. Dual uses this stage and the final clip only.
- `vng.c:151–169,215–251` precalculates phase-specific neighbors and terms from 64 ordered entries. Each compares two same-color photosites, excludes diagonals of the prescribed size and contributes to the directions selected by its mask. Each candidate direction has an optional distance-two sample of the center color.
- `vng.c:253–316` evaluates the terms on the linear result, accumulates gradients in table order, and accepts directions no greater than min plus half max. With zero max it copies the linear estimate. Else it interpolates missing colors from the sampled center plus the scaled difference between direction sums. Float operations are f32. Shipped worker `vng_interpolate._omp_fn.0` uses one `divss` at object offset `0x2cb45` for `1.0f / num` and multiplies each color difference by that reciprocal (GIMPLE `reciptmp_199`). The two-pixel outer ring remains linear. The C ring delays writes until the original linear rows are no longer needed, equivalent to immutable linear rows with a two-row halo on each band.
- `vng.c:318–328` clips the final result. The shipped gradient branch only initializes RGB in its scratch ring. The oracle clears ring storage and RGBA output so comparison of lane 3 is defined. Globalize and call `vng_interpolate` from the same shipped object with X-Trans filters and aligned scratch.

## Phase 2 frequency domain chroma CPU path

- `demosaic.c:848–851` passes the raw CFA strip, phased X-Trans pattern and EXIF ISO to `xtrans.c:518–1624`. The shipped build uses 122-pixel tiles (`common/darktable.h:280–282`) with 13-pixel padding and 96-pixel stride (`xtrans.c:1100–1135)). The default crossover is 1600 (`data/darktableconfig.xml.in:2642–2646`). ISO above the crossover selects pure FDC. At or below it, the hybrid branch compares FDC and directional chroma.
- `xtrans.c:1168–1386` builds four RGB candidates in stages derived from Markesteijn, with two FDC differences. The input is copied or mirrored without preclipping negative samples, and the remaining two green-block directions receive the mean of the first two red/blue estimates. `xtrans.c:1397–1468` computes directional derivatives and homogeneity. Each tile cell in the output region gets a 5×5 homogeneity sum.
- `xtrans.c:1470–1540` weights chroma by accepted directions, applies four 13×13 complex convolutions with reverse coefficient indexing, then modulates by the 6×6 FDC phase and multiplies each row of the 3×8 inverse matrix. Coefficients come from `xtrans.c:539–1062`. Calculations use float complex and f32. The final tile loop (`xtrans.c:1543–1619`) preserves directional luma, filters FDC chroma with the five-sample cross median, applies the ISO-dependent blend, converts to RGB and floors channels at zero.
- The inlined parent's call at object offsets `0x310c1–0x31180` supplies the worker at `0x4400` with 1,369,344 aligned scratch bytes per OpenMP worker, source-derived phase offsets and the two ISO weights. The driver globalizes and invokes that worker. FDC writes its own image borders.
- `xtrans.c:1137–1154,1452–1479,1592–1599` makes the chroma cross median depend on scratch reuse. The chroma loop reads homogeneity sums beyond their initialized output rows and columns. These bytes alias prior scratch contents. In a diagnostic-only shipped-object run, clearing only the aliased homogeneity-sum region before the first tile of the second row band changed all 165 discrepant pure-FDC lanes on the X-T5 crop and made the one-worker result identical to the eight-worker result.
