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
