# Darktable 5.6.2 shadhi source dossier

Paths are relative to `spikes/s4_dt_build/src/src`. Kernel paths are relative to `spikes/s4_dt_build/src`. The module processes four-lane Lab with no work ICC/TRC or geometry callbacks. The pipe handles blending separately. [`iop/shadhi.c:120–145,335–351,585–622`]

## History and committed data

All fields are four bytes. v5 offsets 0,4,...,44 hold order enum, radius f32, shadows, whitepoint, highlights, reserved2, compress, shadows_ccorrect, highlights_ccorrect, flags u32, low_approximation f32, and algorithm enum. Defaults in that order are 0,100,50,0,−50,0,50,100,50,127,1e−6,1. Explicit min/max are .1..500 radius, ±100 strength, ±10 whitepoint, 0..100 compression/corrections. Reserved2 and low approximation have generic float bounds, and flags generic unsigned bounds. Order ZERO=0, ONE=1, TWO=2; algorithm GAUSSIAN=0, BILATERAL=1. Flags are shadow L/a/b bits 1/2/4, highlight L/a/b 8/16/32, Gaussian mask 64, bilateral mask 128. Though the latter's source comment says unimplemented, it is consumed by the post-blur mask calculation. It leaves the bilateral helper itself unchanged. [`iop/shadhi.c:43–80,365–398,428–486`, `common/gaussian.h:24–30`, s4 `build/lib/darktable/plugins/introspection_shadhi.c`]

V1 (28 B) ends at compress and has reserved1 in whitepoint's slot; v2 (36 B) adds corrections; v3 (40 B) adds flags; v4 (44 B) names whitepoint and adds low_approximation. Every migration copies order/reserved2/compress, preserves the whitepoint slot, and stores (float)fabs((double)old radius), selecting bilateral only if old radius <0 (both signed zeros select Gaussian). V1 halves shadows and multiplies highlights by −.5f, sets corrections 100/0. V2–4 copy strengths and corrections. Flags are zero for v1/v2 and copied for v3/v4; low_approximation=.01f for v1–3 and copied for v4. Each returns status 0, v5/48 bytes. Other versions reject through the callback. [`iop/shadhi.c:147–312`]

`init_pipe` zero-allocates 44 bytes, and `commit_params` (23 lines) copies the fields except reserved2, swapping highlights ahead of whitepoint in piece order. Radius is stored raw and clamped in process/tiling. Exact bilateral mode can disable CL readiness when the device avoids atomics. Process dispatches nonzero modes to the bilateral blur, but an unknown algorithm matches neither unbound-mask predicate and receives Gaussian estimates in the tiling callback. Global CL kernel lifecycle is separate. [`iop/shadhi.c:94–112,353–398,585–673`]

## CPU process, blur selection and coefficients

`process` (156 lines) checks four channels via `dt_iop_have_required_input_format`, which copies the common channels of the input ROI on mismatch before returning false. It uses output dimensions for CPU pixels and blur, but input scale for sigma. Compute `radius=fmaxf(.1f,radius_param)`, `sigma=radius*roi_in.scale/iscale`, strengths `2.f*fmin(fmax(−1.0,slider/100.f),1.f)`, whitepoint `fmax(1.f−p/100.f,.01f)`, and compress `fmin(fmax(0,p/100.f),.99f)`. Slider divisions and whitepoint subtraction are f32 before promotion into double fmin/fmax. Corrections are `(clamp(p/100.f,0,1)−.5f)*sign(s)+.5f` with double libm and intermediate arithmetic, s=shadows and s=−highlights. CPU sign(x) tests x<0 and returns +1 for either zero. Unbound mask is (algorithm==1 and flags&128) or (algorithm==0 and flags&64). [`iop/shadhi.c:315–368`, `develop/imageop.c:3950–3974`]

- **Gaussian.** Initialize (w,h,4,Labmax,Labmin,sigma,order) and run `dt_gaussian_blur_4c`, then free. Bounded inputs clamp lane-wise to [0,100], [−128,128] twice and [0,1]. Unbound Gaussian uses ±FLT_MAX for all lanes, still via CLAMPF. Init copies bounds and allocates a full-size aligned scratch. A failed init returns from CPU process before mixing, leaving output untouched. The blur is recursive for every radius, independent of the separate 9×9 helper. [`iop/shadhi.c:370–385`, `common/gaussian.c:90–125,157–196,353–511`, `common/math.h:80`]
- **Bilateral.** Initialize the shared grid from [bilat.md](bilat.md) with requested sigma_s=sigma, sigma_r=100 and slice detail=−1, then splat → X/Y/Z blur → slice → free. The range resolution clamps to 4, effective R=25. Slice copies lanes a/b/3 and floors base L at zero even with flag 128. Only blended L enters the tonal mask. Init failure returns before writing output. [`iop/shadhi.c:386–398,413–419`, `common/bilateral.c:41–75,398–438`]

`_compute_gauss_params` (60 lines) computes every coefficient in f32. Set `alpha=1.695f/sigma`, `e=expf(−alpha)`, `e2=expf(−2.f*alpha)`, `b1=−2.f*e`, `b2=e2`. Preserve separate expf calls. The order branches are as follows. [`common/gaussian.c:29–88`]

- ZERO and default: `k=(1−e)*(1−e)/(1+2*alpha*e−e2)`. a0=k, a1=k*(alpha−1)*e, a2=k*(alpha+1)*e, a3=−k*e2.
- ONE: a0=(1−e)*(1−e), a1=0, a2=−a0, a3=0.
- TWO: `k=−(e2−1)/(2*alpha*e)`; `kn=−2*(−1+3*e−3*e*e+e*e*e)`, then `kn /= 3*e+1+3*e*e+e*e*e`. a0=kn, a1=−kn*(1+k*alpha)*e, a2=kn*(1−k*alpha)*e, a3=−kn*e2. Tiny sigma can underflow e, yielding zero denominator in this branch.

For each order, `coefp=(a0+a1)/(1+b1+b2)`, `coefn=(a2+a3)/(1+b1+b2)`. `dt_gaussian_blur_4c` (150 lines) runs vertical columns then horizontal rows, independent across lines, four lanes per pixel. For each forward line seed xp=clamped first sample, yp=yb=xp*coefp. For each clamped current xc compute `yc=(a0*xc)+(a1*xp)−(b1*yp)−(b2*yb)`, emit, then xp=xc, yb=yp, yp=yc. Reverse seeds xn=xa=clamped last sample and yn=ya=xn*coefn. Compute `yc=(a2*xn)+(a3*xa)−(b1*yn)−(b2*ya)`, then xa=xn,xn=xc,ya=yn,yn=yc, and add yc to the forward output. The horizontal pass reads and clamps the completed vertical buffer; recurrence outputs themselves are stored without a final clamp. End conditions reinitialize per supplied ROI. [`common/gaussian.c:86–88,353–502`]

## Lab compression and overlay

1. Let a be the source Lab normalized by divisions [100.f,128.f,128.f], and m=[(100.f−blurred_L)/100.f,0,0] from the in-place desaturated, inverted blur. For both a.L and m.L, divide by whitepoint only when the component is >0. Everything in the mixing loop is f32. `_Lab_scale`, `_Lab_rescale` and `sign` are pure helpers (6,6,4 lines). [`iop/shadhi.c:315–333,400–422`]
2. Run highlights first, then shadows, using the same m. Highlight transform `clamp(1−m.L/(1−compress),0,1)`; shadow transform `clamp(m.L/(1−compress)−compress/(1−compress),0,1)`. Preserve the two shadow divisions. Each pass starts with remaining=strength², loops while remaining>0, uses chunk=min(remaining,1), subtracts 1, and sets opacity=chunk*transform. With clamped strength there are at most four iterations. Transform zero does not bypass the iteration, and strength zero bypasses all per-pass clamps. [`iop/shadhi.c:424–472`]
3. In either loop, la is current a.L, clamped to [0,1] unless **highlight L bit 8** is set. This applies even in the shadow loop. Compute `lb=(m.L−.5f)*sign(s)*sign(1.f−la)+.5f` with s=−highlights or +shadows, and clamp lb to [0,1] unless unbound_mask. References are `copysignf(abs(la)>low ? 1.f/abs(la) : 1.f/low, la)` and the same expression for (1.f−la). Equality uses the floor; the source makes no validation of zero/negative low. Then `overlay = la>.5f ? 1.f − (1.f−2.f*(la−.5f))*(1.f−lb) : 2.f*la*lb`; a.L=la*(1−opacity)+overlay*opacity, clamped using the current pass's L flag. [`iop/shadhi.c:428–445,460–478`]
4. Compute chroma factor `a.L*lref*(1−hc)+(1−a.L)*href*hc` for highlights and `a.L*lref*sc+(1−a.L)*href*(1−sc)` for shadows from the updated L. For each chroma component c use `a[c]*(1−opacity)+(a[c]+m[c])*factor*opacity` and clamp to [−1,1] unless the corresponding pass/a-or-b flag is set. CPU shadows b uses min_A, numerically −1 like min_B. Rescale L by 100.f and a/b by 128.f. CPU writes only those lanes in the mixer: lane 3 is the recursive blur result for Gaussian and input lane 3 for bilateral. [`iop/shadhi.c:447–490`]

## Device path and tiling

The CL host uses input dimensions and the same controls, then dispatches to the same bilateral helpers or recursive Gaussian CL. Gaussian computes the coefficients on host and uses two column passes and transposes (four-lane kernels for normal Lab). A duplicate of blurred output becomes the mix input, kernel `shadows_highlights_mix` writes output, and errors release intermediates. Kernel whitepoint is applied in Lab units before division; transform uses `.01f*m.x`, and `overlay` normalizes/rescales separately in each pass. CL sign(0)=0, and shadow input/output clamps both use shadow bits. CL explicitly restores the unblurred input lane 3 for both algorithms. [`iop/shadhi.c:496–583,659–672`, `common/gaussian.c:806–880,884–979`, `data/kernels/gaussian.cl:28–48,105–162,481–574`]

Tiling uses align=1, overhead=0, overlap=ceilf(4*sigma) (before bilateral grid adjustment). Each factor is 2+max(1,estimated scratch bytes/base); maxbuf=max(1,single buffer/base). Gaussian CPU scratch equals base, CL factor uses two scratch images padded by BLOCKSIZE=64 in each dimension; CL-enabled single-buffer estimate also pads. Bilateral estimates use shared grid sizes. Tiled Gaussian re-seeds IIR state at tile boundaries, so finite halo controls error but cannot remove the theoretical infinite tail. Bilateral crop changes local grid phase and may change effective sigma. CPU per-pixel arithmetic and Gaussian independent lines have no cross-pixel reduction order; bilateral thread count affects splat reduction. [`iop/shadhi.c:585–622`, `common/gaussian.c:25–27,127–154`, `common/bilateral.c:86–136,173–290`, `develop/tiling.c:653–806`]

Use `shadhi-fixtures.json` for the capture plan. Pin shipped CPU and thread count, capture coefficients and each pass before attributing a residual to the mixer. Capture final lane 3 separately from blend/display. The source resolves CPU/CL flag, sign and lane behavior; exact fast-math lowering, exceptional divisions and device/tile residuals remain capture work. No tolerance was measured or changed. [s4 `build/compile_commands.json`, `common/bilateral.c:19–25`]

## Phase 1 implementation and lowering evidence (2026-12-20)

The existing source dossier above was checked against the darktable C sources. The Rust baseline
and the shipped-object gate are in ports/lx-op-shadhi. The actual v5 introspection default
is BILATERAL (1); Gaussian is 0. The parameter history decoder accepts v1-v5 little-endian
blocks of their exact layout. The CPU committed data matches the 44-byte field order.

The oracle driver links the read-only original introspection_shadhi.c.obj, gaussian.c.obj and
bilateral.c.obj. It sets one OpenMP thread/slice and MXCSR 0x9fc0, uses aligned input and output,
and provides the allocation and input-format entry points required by the CPU path.
Unreachable GUI/CL calls abort if reached. All binaries, generated stubs, GIMPLE and captures
are written to the crate target/cref directory. No compilation takes place in spikes.

The optimized GIMPLE was regenerated using each exact command in the original build's
compile_commands.json, changing only the output path and adding -fdump-tree-optimized.
The extracted .text of every reconstruction exactly matched the shipped object:

- Gaussian SHA256 c14c20ff09f6b1bef9fa63269c886ea2acc5868a616fdfa223d1e18dfe39f891.
- Bilateral SHA256 8e763c584eb4a65965afd04b4a0a4653ca867ede0800dca81c587b4abac6e4f5.
- Shadhi SHA256 d4e3678cf927b235aef3958a82f62b70af4dfc1c418a65a717533beffea03968.

Reproducible with cref/lowering.py. Key lowerings recovered:

- gaussian.gimple:2413-2555, _compute_gauss_params: order-zero denominator
  (2*alpha*ema - ema2)+1; regroup a1/a2 products; order-two numerator and denominator
  use ema cubed and three_ema times (1 +/- ema). The boundary denominator is b1+(b2+1).
- gaussian.gimple:3130-3237 and 3560-3600, dt_gaussian_blur_4c workers:
  recurrence is (a0*xc-b1*yp)+(a1*xp-b2*yb), with the analogous reverse pair.
- introspection_shadhi.gimple:2350-2528, process: percentages multiply by .01f.
  process._omp_fn.0:454-582 and 1818-1837: normalize L by multiplication, multiply
  positive L by reciprocal whitepoint, use reciprocal of compress-1 and
  shadows transform (compress-mask)*reciprocal. Bounded input-L branches use mask
  or 1-mask directly (1190-1306); chroma factor multiplies reference and correction
  first, and chroma update multiplies opacity and chroma first (763-783,1434-1451).
- bilateral.gimple:198-202,330-453: splat complement is (1-coordinate)+integer,
  form Y contributions with 100 first, multiply by reciprocal of sigma_s squared,
  then multiply by X weights. slice:877-968: nested trilinear interpolation along
  X then Y then Z. blur_line:1504-1634: asymmetric grouping at endpoints:
  center+(near+far) at the outer samples, (center+far)+near one sample in, and
  (center+near)+far inside. Z derivative uses the source grouping.

The initial 140 synthetic comparisons had 112 failures, then 85 after Gaussian
lowering, 33 after the mixer grouping, six after bilateral grouping, and zero
after the bounded-mask branch lowering. Expanded release gate: 436 exact cases,
all four lanes, zero tolerance. Both normal and FTZ/DAZ oracle modes passed the
initial finite fixtures. The current oracle uses FTZ/DAZ. Cases cover flat, ramp,
edge, deterministic noise, signed/out-of-range L, 1x1, 1x9 and 9x1 Gaussian,
odd and larger sizes, all three Gaussian orders, both algorithms, radius/ROI and
iscale variations, both strengths' signs, zero strengths, compression, colour
controls, whitepoint, low approximation, all 64 low-six-bit flag combinations
and mask flags. Two real photo crops use the existing Leica 512-fit pre-sharpen
Lab capture and a full-resolution pre-shadhi Lab tap from bench/work/corpus/leica.dng.

Threading uses lx-par for independent Gaussian columns and rows (scratch is
column-major), pixel mixing and bilateral slicing. The grid splat and blur stay
serial, preserving the canonical single-slice reference order regardless of
worker count. Thread-invariance gate compares one and six workers for both
algorithms and all orders. Darktable's bilateral results at other slice counts
can differ because its splat sums are regrouped; this is an explicit oracle
choice requiring owner acceptance before claiming complete darktable parity.

Remaining corner cases: very narrow bilateral grids (where source blur_line
assumes four samples, even if an adjusted axis has only two or three), invalid
scale/radius, nonfinite/denormal inputs and the very-small-sigma order-two
denominator. Rust currently uses safe zero-boundary filtering for short grid
lines; isolated shipped captures are necessary to decide their valid domain.
The history test verifies field values and layouts against source and links
the shipped legacy_params callback for bytewise migration comparison.
Tiling callbacks and blend integration are outside this standalone process API.


### Final gate extension

612 shipped-process cases now pass at zero bit difference, including radius 0.01 (clamped
to 0.1), radius 0.1, radius 500, preview scale 0.125, scale 2, and order 3 fallback.
Five cases for order 1/radius 0.1 initially differed in seven subnormal lane-3 values
each (maximum absolute difference 2e-44). The shipped oracle uses FTZ/DAZ.
The Rust process and worker bands use scoped MXCSR FTZ/DAZ on x86/x86_64, restoring
the caller's prior mode on exit. All expanded gates pass; exact subnormal behavior on
non-x86 is unverified. Sixteen shipped legacy_params captures also match all 48
migrated bytes and status, size and version. Remaining exceptional case scope is
recorded in the result file.
