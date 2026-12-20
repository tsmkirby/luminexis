# P4-76 Local contrast source dossier (darktable 5.6.2)

Source root: C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src. CPU module only.

## Parameters and pipeline

iop/bilat.c:40–67 defines version 3, mode 0 bilateral grid, mode 1 local Laplacian (default).
Data is the identical parameter struct, copied verbatim by commit_params (293–309).
Fields: mode enum, sigma_r f32 [0,100] default .5 (highlights in Laplacian), sigma_s f32 [0,100] default .5 (shadows), detail f32 [-1,4] default .25, midtone f32 [.001,1] default .5.
GUI narrows Laplacian shadow/highlight range to [0,2]; bilateral spatial minimum 3 default 50, range minimum 1 default 20 (429–end). Legacy v1 contains three floats r,s,detail and migrates to bilateral; v2 adds mode before the floats; both set midtone .2 (110–173).
Lab display-referred in/out (81–108), four floats per pixel, no profile or TRC. Supports blending in enclosing pipeline. Laplacian writes L,a,b only; caller's fourth lane remains untouched. Bilateral copies all four lanes then updates L. Allocation failure copies input (except initial Laplacian padding allocation is unchecked).
Process (329–366): scale=max(iscale/roi.scale,1); bilateral uses sigma_s/scale, sigma_r unchanged. Laplacian uses the original parameter values and NULL boundary pointer in both preview and full paths. No preview cache in this module. Laplacian disables tiling in commit; bilateral permits tiles, overlap ceil(4*sigma_s) (247–291). ROI x/y unused.

## Local Laplacian call graph

common/locallaplacian.h:58–70 wrapper calls local_laplacian_internal. common/locallaplacian.c:
- 371–587 internal (217 lines), allocation, orchestration, reconstruct, L output. Level count min(30,floor(log2(min(w,h)))); support 1 << (levels-1). Six gamma centers (k+.5)/6. Input pyramid and six remapped pyramids; final coarse original and fine reconstruction with interpolation.
- 35–40 dl (6 lines), integer ceil-halving.
- 216–297 ll_pad_input (82 lines), L * .01f and edge replication, via pad_by_replication (112–124, 13 lines). Boundary modes 1/2 are unreachable through bilat process.
- 313–343 curve_scalar (31 lines), piecewise linear/quadratic midtone with clarity*C*fast_exp. All f32. common/math.h:418–433 fast_exp constructs float bits from truncation of 0x3f800000 + x*(0x402df854-0x3f800000), lower clamp zero.
- 345–369 apply_curve (25 lines), per-row curve and replicate padding.
- 163–212 gauss_reduce (50 lines), separable 1 4 6 4 1 stencil, paired output columns and separate last column (different association), /256 f32. Calls _convolve_14641_vert (139–160, 22 lines), ll_fill_boundary1 (87–96, 10 lines), fence.
- 126–137 gauss_expand (12 lines), ll_expand_gaussian (46–84, 39 lines), ll_fill_boundary2 (99–110, 12 lines). Four parity cases; even-even sum in f32 then double scaling 4./256.; mixed parity f32 sums then f64 products/add; odd-odd float .25. Bounds depend on width/height parity.
- 300–311 ll_laplacian (12 lines) subtract expanded coarse from fine; clamp coordinates to expansion interior. Reconstruction interpolates adjacent gamma Laplacians, clamps a to [0,1], adds to expanded output.
- 589–617 memory estimates, pipeline only.
- Hazard: width or height <=1 returns without writing. min dimension 2 or 3 gives last_level=0 and source accesses padded[-1]; undefined behaviour, must probe separately. No valid bit oracle for undefined memory access. Fourth lane must be preinitialized identically in captures.

## Bilateral call graph

common/bilateral.c has GCC fast-math and contraction pragma (18–27).
- 41–84 grid_size (44 lines): sigma_s floor .5, roundf dimensions clamp 4..3000 spatial and 4..50 range, range fixed 100. Recompute effective sigmas, reciprocals, ceil dimension +1.
- 173–199 init (27 lines) allocates zeroed grid partitioned into dt_get_num_threads() slices. Each slice height ceil(height/n), grid rows ceil(size_y/n)+2.
- 202–290 splat (89 lines), image_to_relgrid (158–171, 14 lines): clamped coordinates, truncate, cap base at size-2, fractional weights; eight weighted accumulations, contribution 100/sigma_s². Each slice accumulates in order then merged sequentially. **Changing logical slice count changes floating association**, so the six-thread oracle needs fixed logical partition independent of executor threads.
- 381–395 blur (15 lines): blur_line (335–378, 44 lines) on x then y, weights 6/16,4/16,1/16 and zero beyond edges. blur_line_z (293–332, 40 lines), derivative weights 4/16,2/16. In-place sliding original samples.
- 398–439 slice (42 lines), image_to_grid (138–156, 19 lines): trilinear lookup, norm=-detail*sigma_r*.04f, Lout=max(0,L+norm*sum); copy pixel first.
- 480–486 free (7 lines). Memory estimates 86–136 only tiling; slice_to_output unused by bilat.
- CLAMPS in common/darktable.h:285 uses ordered > then <. Zero sigma_r conversion from infinity to int is platform/compiler-specific; probe rather than assume. NaN/Inf not guaranteed under fast-math.

## Oracle plan

Use existing shipped introspection_bilat.c.obj, locallaplacian.c.obj and bilateral.c.obj. Capture preinitialized destination, bitwise compare all defined lanes. Flat, gradients, step edges, seeded noise, negative and above-range L, varied sigma/detail, odd/even dimensions, tiny probes, scale below/above unity, photo Lab crop. Inspect shipped disassembly for GCC reassociation and approximate operations. Exact comparisons only. Fixed logical bilateral partition of six needs an explicit oracle comparison at differing OpenMP counts before deciding executor policy.

Dossier is initial source reading; independent review and shipped lowering verification pending.

## Shipped lowering and exactness (phase 1)

The executable harness links the unmodified shipped module object and both common CPU objects along with the original darktable import library. The two common header wrappers are defined in both Laplacian and module objects; the linker permits those duplicate definitions in object order. The called process and local_laplacian_internal implementations are the shipped objects. C reference output is written as binary stdout with the output initialized to -123 in every lane.

cref/lowering.py replays the shipped commands into target/oracle only and proves byte equality of .text for each rebuilt CPU helper. The corresponding GIMPLE and original disassembly are generated in the same ignored directory.

Recovered lowering:
- locallaplacian.gimple gauss_reduce._omp_fn.0 ~7850–7950: vertical duplicate center additions become multiplication by two, horizontal pairs and odd tail sum in different trees.
- gauss_expand._omp_fn.0 ~8280–8365 and local_laplacian_internal._omp_fn.1 ~8940–9189: parity-specific grouped corner/edge sums; mixed parity retains double arithmetic.
- apply_curve._omp_fn.0 ~480–500, ~790–890 and ~1550–1690: reciprocal of sigma, factored shadow Bézier, separate four-lane vs scalar-tail highlight product association, fast exp folded into (1/(sigma*sigma))*17101950 followed by signed difference product, add 1065353216, truncate and clamp. 
- local_laplacian_internal ~11306–11310: gamma centers are products of the rounded 1/6 reciprocal, including gamma[2] and gamma[3] which differ from direct division. Reconstruction ~9200 adds first weighted Laplacian to output before adding second.
- bilateral.gimple dt_bilateral_splat._omp_fn.0 ~200, ~350–450: reciprocal of squared spatial sigma, hoisted y contribution, complement (1-coordinate)+base, then multiply x and z weights.
- blur_line ~1330–1640: regrouped first/last and second/penultimate row terms; interior keeps center+near then far.
- dt_bilateral_slice._omp_fn.0 ~910–960: separable trilinear evaluation, same coordinate complement lowering; norm range*(detail*-0.04) ~3735.
- grid_size ~2640–2705: lroundf and clamped integer resolutions. Zero range capture matches grid range resolution four.

All 34 generated cases pass bitwise in release. Cases include both modes on a 129x97 Leica crop demosaiced by LibRaw with linear sRGB output and converted to Lab D50; this is a shared module input, not a darktable pipeline dump. Three min-dimension-one Laplacian cases preserve destination exactly as shipped. min dimension 2 or 3 remains undefined upstream and receives an explicit safe input-copy fallback in Rust. The source also assumes bilateral grid dimensions at least four for its blur stencils; a 32x16 bilateral edge fixture with one logical thread aborted with Windows heap corruption (0xc0000374) in a diagnostic run; six-thread capture passes. Extremely narrow bilateral grids require further boundary audit. Nonfinite input/invalid parameter semantics and OOM parity are unverified.

The shipped bilateral gradient at 17x19 differs at 9 lanes with one vs six logical OpenMP slices; 31x33 Laplacian noise and Leica crop are invariant in this probe. The crate freezes SIX logical splat slices to preserve the six-thread oracle, independently of lx-par executor count. Parallel reduction/expansion/remapping/reconstruction writes disjoint rows, and splat writes disjoint slice buffers before deterministic merge. All 34 gates pass in fresh processes with LX_THREADS 1 through 6. A 521x197 synthetic test checks serial and six-worker equality in both modes.
