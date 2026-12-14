# darktable 5.6.2 Base curve source dossier

Sources are relative to `spikes/s4_dt_build/src`. C paths omit the leading `src/`. LOC is the inclusive source span. Base curve is four-channel RGB, scene-linear input to display-linear output (`iop/basecurve.c:366–393)). The legacy order places it at 23 before colorin, modern raw order at 44 after colorin (`common/iop_order.c:110,255,374`). Its flags allow blending and tiling. The display-RGB blend preset can act outside the operator. Work profile lookup uses the module list and colorin parameters, rather than the live pipe pointer (`common/iop_profile.c:828–870`). For luminance, use the in-memory ICC Y row and optional TRC or the camera fallback when the lookup returns NULL.

## Params layout and migrations

History v6 is 520 bytes (s4 DWARF), alignment 4, little-endian. In all array layouts the node is two f32 values x,y and arrays are row-major. v6 fields, in order:

| Byte | Field | Type and range | Default |
|---:|---|---|---|
| 0 | `basecurve` | 3 × 20 × (f32 x,y), each coordinate 0–1 | Zero storage, init sets row 0 node 1 to (1,1) |
| 480 | `basecurve_nodes` | i32[3], 0–20 introspection | [0,0,0] introspection, [2,0,0] after init |
| 492 | `basecurve_type` | i32[3], 0–2 | [2,2,2] introspection |
| 504 | `exposure_fusion` | i32, 0 off, 1 two exposures, 2 three exposures | 0 |
| 508 | `exposure_stops` | f32, .01–4 | 1 |
| 512 | `exposure_bias` | f32, −1 to 1 | 1 |
| 516 | `preserve_colors` | enum32, 0–6 | 1 |

Source 48–73, 1483–1489, 2101–2107. Only curve row 0 affects processing. `common/curve_tools.h:27–29` defines cubic spline 0, Catmull-Rom 1, monotone Hermite 2. `common/rgb_norms.h:22–70` defines NONE 0, luminance 1, max 2, mean 3, sum 4, Euclidean 5, and signed power 6. Some defaults loaded from presets use type 0 for the primary curve and zeroes for unused slots.

`legacy_params` (75–231, 157 LOC) returns directly to v6, or returns 1 for other versions.

| Old version | Packed layout | Conversion |
|---|---|---|
| 1, 52 bytes (95–128) | f32 x[6] @0, f32 y[6] @24, i32 tonecurve_preset @48 | Ignore preset selector, zip all 6 node pairs into row 0, count 6, type cubic, reserved counts both 3 and types both Hermite. Set fusion 0, stops and bias 1, preserve 0. |
| 2, 504 bytes (129–153) | v6 prefix through type[] | Copy prefix, fusion 0, stops and bias 1, preserve 0. |
| 3, 512 bytes (154–179) | v6 prefix through stops | Copy, repair stops to 1 iff fusion and stops both zero, bias 1, preserve 0. |
| 4, 512 bytes (180–205) | Same layout as v3 | Copy with stops unchanged, bias 1, preserve 0. |
| 5, 516 bytes (206–229) | v6 prefix through bias | Copy, preserve 0. |

Per-piece data (327–338) is 262192 bytes on s4. A curve pointer plus cached i32 type/count precede 65536 f32 LUT elements, three f32 power-fit coefficients, i32 fusion, float stops/bias, i32 norm and tail alignment. Init allocates the piece (1444–1451), cleanup destroys the curve and piece (1453–1462). Commit rebuilds the curve object when active type/count change and overwrites anchors otherwise.

## Processing call graph

| Caller / helper | Source span (LOC) | Role |
|---|---|---|
| `commit_params` → curve new/destroy/add/set/calc/sample | basecurve.c:1398–1442 (45), gui/draw.h:356–372 (17), 374–378 (5), 380–387 (8), 389–408 (20), 410–421 (12), 483–490 (8) | Cache and sample curve row 0 |
| `CurveDataSample` → `interpolate_set/val` → cubic or Hermite | common/curve_tools.c:664–737 (74), 501–504 (4), 506–509 (4), 376–379 (4), 245–370 (126), 95–132 (38), 393–452 (60), 467–499 (33), 524–558 (35), 616–653 (38) | Natural cubic solve, monotone or Catmull-Rom tangent construction and cubic evaluation |
| `dt_iop_estimate_exp` / `dt_iop_eval_exp` | develop/imageop_math.h:98–128 (31), 133–136 (4) | f32 power fit and extrapolation |
| `process` → `process_lut` / `process_fusion` → `apply_legacy_curve` / `apply_curve` | basecurve.c:1382–1396 (15), 1356–1379 (24), 1184–1354 (171), 988–1012 (25), 1015–1047 (33) | Dispatch, profile and pixel math |
| `apply_curve` → `dt_rgb_norm` → matrix luma / input TRC / camera coefficients | common/rgb_norms.h:33–70 (38), common/iop_profile.h:315–338 (24), 295–309 (15), 269–280 (12), 284–288 (5), common/colorspaces_inline_conversions.h:806–809 (4) | Pure norm with profile data |
| Fusion → exposure multiplier, features / fast exp, Gaussian reduce, expand, blur | basecurve.c:565–569 (5), 1049–1074 (26), 1147–1182 (36), 1124–1141 (18), 1076–1122 (47), common/math.h:418–431 (14) | Spatial fusion and f32 weights |
| Fusion → aligned allocation, fill, copy ROI on pyramid allocation failure | basecurve.c:1197–1225,1345–1354, common/imagebuf.c:188–249 | Scratch and pipe interaction |
| `tiling_callback`, generic ROI | basecurve.c:962–985 (24), develop/imageop.c:86–92 (7) | Scheduler |
| `process_cl` → LUT / fusion → blur/expand/reduce | basecurve.c:946–958 (13), 891–944 (54), 663–889 (227), 573–597 (25), 600–619 (20), 622–661 (40) | GPU scratch/dispatch |
| `reload_defaults` → `_check_camera` → `_match`, `init_presets` → `set_presets` | basecurve.c:489–532 (44), 458–487 (30), 435–456 (22), 534–563 (30), 395–433 (39) | Image metadata and preset DB |

## LUT and numerics

CurveDataSample evaluates a float-valued spline. The shared Catmull-Rom/Hermite evaluator forms dx, dx² and dx³ in f32, evaluates the four basis expressions using unsuffixed double literals, narrows each basis value to f32, then accumulates the f32 terms. Natural spline uses zero endpoint second derivatives, an f32 tridiagonal solve and two-node handling. Catmull-Rom uses neighbor secants at the endpoints and the centered two-neighbor secant inside. Both Hermite evaluators choose the first interval whose upper knot is strictly above the input, falling back to the final interval. Monotone Hermite starts with adjacent secants, uses half the sum inside, zeroes both tangents for intervals with absolute slope below 2×FLT_MIN, and limits normalized tangent pairs whose squared length exceeds 9. Both Hermite types use the same segment evaluator. Keep knot order and equality handling. Sample x is `i * float(1.0/65535.f)`. Outside first/last **truncated** node indices, use the likewise truncated endpoint codes. Interior uses f32 ordinate × 65535 then adds double 0.5, casts to int, clamps and stores u16. Convert to f32 with divisor 65536. For example, a sample code of 65535 becomes 0.9999847412109375. Invalid or duplicate node x can fail interpolation and commit ignores the sample return. Counts zero or one are unsafe for the complete commit because the extrapolator reads the last anchor or sampling fails. Keep such checks isolated.

Extrapolation uses the last node x `xm`, four abscissas (.7,.8,.9,1)×xm and four LUT fetches indexed by truncating x×65536 and clamping to [0,65535]. With x0,y0 the last pair, average `logf(y/y0)/logf(x/x0)` for the preceding samples whose ratios are both positive. Use g=1 if no valid sample. Coeffs are (1/x0,y0,g). Runtime evaluates `y0*powf(x/x0,g)` as a multiply by the stored reciprocal. The switch is x < 1, independent of xm. Lookup is nearest by truncation, with no interpolation.

For norm 0, map each RGB channel after multiplying by exposure and floor output to zero. The other norms first compute `lum=mul*norm(RGB)`, and use multiplier `mul*curve(lum)/lum` only for strictly positive lum, otherwise multiplier 1. Output RGB floors to zero and CPU preserves alpha bits. Luminance uses profile matrix Y or (0.2225045,0.7168786,0.0606169). Max, mean, sum and Euclidean operate on the signed input as written. Power is signed sum of cubes over sum of squares without a denominator epsilon. All-zero power computes 0/0 at the norm and the positive branch fails. Preserve discontinuities at lum=0 and x=1, including a profile with an active TRC and HDR values that leave its LUT domain.

## Exposure fusion and ROI

Fusion generates N+1 renditions for N=1 or 2, with f32 gain `powf(2, stops*e + stops*N*(bias-1)/2)`, e=0..N. Bias −1 puts EVs below the input, +1 above it, 0 centers them. First map each exposure through the selected norm and LUT. Set lane 3 to `(.1 + .1*(max-min)/max(1e-4,max)) * (.2 + dt_fast_expf(-v²/.25))`, where v is maximum channel deviation from .54. The fast exp uses integer bit synthesis from `0x3f800000 + x*(0x402df854-0x3f800000)` with truncation and floor to bit zero. Initial reduce/expand gives a Laplacian, multiplying the finest weight by `.1+sqrt(dr²+dg²+db²)`. Reduce weighted RGBA into the Gaussian pyramid, taking even samples after separable horizontal then vertical [1,4,6,4,1]/16. Expand inserts 4× the coarse samples at even-even sites and zero elsewhere, then blurs. The near edge uses absolute coordinate (−1→1), far edge the written asymmetric reflection (w→w−1). At the coarse base accumulate weight×Gaussian RGB, finer levels weight×(fine−expanded coarse), accumulating weights in the fourth lane. After all exposures normalize RGB only when weight >1e-8, then expand and add coarse to fine. Clamp final RGB low and restore original alpha.

Use input ROI width/height and generic identity ROI mapping. Fusion tiling advertises overlap `min(width,ceil(256*roi.scale/iscale))`, alignment 1, factor 6.666, maxbuf 1 and overhead 0. LUT-only is factor 2 and overlap 0. Pyramid cap is eight levels, with dimensions rounded upward on halving. Stop when next step > advertised radius or next width/height <4. The unconditional first reduction still targets `col[1]`. With only one allocated level it is NULL on CPU and an invalid destination on OpenCL. CPU border loops also assume adequate dimensions. Probe these cases separately from normal images. Tiled inputs change the decimation phase when tile origin shifts by odd values, and can change available depth, so compare actual scheduler tile interiors and crop seams. Initial pyramid allocation failures copy ROI, but temporary blur allocation lacks a matching fallback. Reduce's temporary allocation failure uses the unblurred input.

## OpenCL and s4 object

`data/kernels/basecurve.cl:32–312` implements the LUT and fusion stages. The 256×256 image represents the same 65536 bins with `(i&255,i>>8)` nearest addressing (`data/kernels/color_conversion.h:77–91`). It adds a coefficient-0-negative/NaN bypass and uses `dtcl_pow`. The GPU Euclidean norm evaluates `dtcl_pow(sumSquares,.5f)` rather than CPU `sqrtf` (`data/kernels/rgb_norms.h:29–63`). Its feature exp uses `convert_int` in `data/kernels/common.h:193–205`. Both pointwise GPU kernels clamp all four lanes with fmax, while the CPU copies alpha. GPU reconstruct adds expanded weight as well as RGB, but the final kernel replaces alpha with source alpha. GPU blur computes both edge expressions in every work item and samples clamp-to-edge for any residual out-of-range coordinates, while CPU loops partition the borders. Program registration is at `iop/basecurve.c:1491–1511`. The host uses two scratch images and copies stages to avoid the corresponding in-place dataflow, plus packs the ICC data and TRCs through `common/iop_profile.c:1408–1463` (56 LOC) and frees them at 1465–1484 (20 LOC). Log device and compile math mode.

The rule for `introspection_basecurve.c.obj` in s4 `build/build.ninja:10924–10929` uses `-O3 -ffast-math -fno-finite-math-only -fopenmp -mtune=generic`. Disassembly of the object under `build/lib/darktable/plugins/CMakeFiles/basecurve.dir` shows the base-2 constant power lowered to `exp2f` in `process_fusion`, scalar `logf` in commit, scalar `powf` for extrapolation, and packed `mulps/addps/divps/sqrtps` across the object. No hardware FMA or vector libm relocation was observed. The feature exp is integer/float bit arithmetic. The separate `build/bin/CMakeFiles/lib_darktable.dir/common/curve_tools.c.obj` contains packed SSE and both f64 conversion/addition and truncating float-to-int instructions.

## Camera presets

Stock entries are at 264–325. `set_presets` prefixes the generic entries with `BUILTIN_PREFIX`; camera-specific registrations use the literal camera name. The fixture JSON carries numeric knots for each of the 14 camera-specific entries and 18 generic entries, including cubic spline. All camera entries use Hermite and luminance. Registration normalizes zeroed fusion defaults to stops/bias=1, adds raw/maker/model/ISO filters and sets individual autoapply false. The display-referred workflow separately registers an autoapplied raw default. Default resolution on the primary instance checks the optional per-camera table before maker fallbacks. Each scan goes backward down to index 1, excluding index 0 (D750 in the camera table and cubic spline in the general table). EXIF maker/model and canonical maker/alias are independent pairs. The reload matcher replaces percent with `*` and underscore with `.` before a case-insensitive, anchored GLib regex. Preserve those exact semantics, including empty and malformed patterns. SQL preset filters and reload matches are separate paths. Secondary instances take cubic-spline preset row 0 with fusion off. These presets are source numeric curves, independent of any external camera profile.

## Fixture capture contract

Use the matching Windows s4 binary and its packed, row-major, four-lane float32 module inputs and outputs. Commit once per resolved case. Every JSON object is one case. Start with the named `defaults` case's C fields, then overlay the case fields. Keys beginning with `$` are harness instructions. `$legacy` gives the original version and the complete old field values to pack in the dossier's byte order, with zero padding/reserved slots where stated. Call the actual history migration, dump its return code, size, version and bytes, then commit the migrated values if successful. `$preset` instead loads the registered darktable preset in English before applying overrides. Booleans serialize as 32-bit 0 or 1. Save meaningful committed fields, intermediates listed below, output RGB and lane 3 independently, backend, flags, device/driver, thread count, and ICC profile provenance. Default to both CPU and OpenCL, one CPU thread, non-fast full pipe, no GUI, masks or blending, linear Rec.2020 work profile and no output profile unless specified. Save raw f32 bit patterns, including signed zero. A profile name means the darktable in-memory profile for that name. See the Sigmoid Sol review for the in-memory ICC path and `ports/fixtures/work_profile_rec2020.json` for captured reference values. Record the live matrices, TRC flag and any TRC values used.

Default `$image` is `ramp`. Generate a 257 × 4 buffer with zero-based x and y, and let `v = f32(0.18 * 2^(-20 + x/8))` rounded from double. Rows 0–3 use RGB multipliers (1,1,1), (1,.25,.04), (.04,1,.25), (.25,.04,1), respectively, rounded to f32 after multiplication. Alpha is `((x+3*y)%9)/8`. Append no rows. For `$pixels`, instead use the listed RGBA values as a single row. Strings `NaN`, `+Inf`, `-Inf` encode IEEE special values. The default ROI pair is the entire buffer at origin, both scales and `piece->iscale` equal to 1, full buffer dimensions equal to image dimensions. `$roi` supplies overrides for both ROI scales and origin, piece scale, or full buffer dimensions. `$backend` overrides capture backend. Run diagnostic or fault cases in an isolated process and record status if output is undefined.


`$historyVersion` selects current-blob deserialization. Pad short fixed-size arrays and unused curve nodes with zeroes before packing. `$tiling` requests a scanline grid of the given core dimensions, starting at image origin, using the module callback's overlap clipped to the frame. Record actual expanded ROI coordinates and compare stitched core outputs to a single full-frame invocation. For numeric coordinates and timings use the raw module output before blend or colorout. Use effective settings from the captured commit for threshold probes.

Compare CPU first against repeat captures on the same build, starting with exact bits for the defined values. Measure cross-backend error per image and per branch before setting tolerances. Keep threshold, branch, alpha, and allocation behavior separate from arithmetic error.

Override the default ramp with `pyramid` for fusion cases. Generate the specified width and height (default 257×193). Base RGB = `((x+2*y)%37+1)/160` times (1,.6,.3), multiply by 24 where x≥floor(w/2), and replace RGB at (1,1) and (w−2,h−2) with (10,.4,.05). Set alpha to `((x+3*y)%9)/8`. Round final components to f32. Capture curve samples and all extrapolation coefficients, branch indices, and for fusion the gains, geometry, feature weights, finest Laplacian, combined pyramid and output. LUT code and alpha comparisons are exact on the defined CPU path. Measure output differences on both sides of a bin or extrapolation boundary separately from backend error.

## Ranked hazards

1. Tile phase/depth and asymmetric borders, including the unguarded first reduction when a single level exists.
2. Sampling u16 at 1/65535 and dequantizing at 1/65536, endpoint truncation, and the exact x=1 transition.
3. Norm choice, signed power and profile TRC path, with the nonpositive-luminance branch.
4. Exposure gain and approximate exposure weights, Laplacian normalization and CPU/CL fourth-lane differences.
5. Camera matching precedence and exact legacy conversion, especially v3 vs v4 zero stops.
