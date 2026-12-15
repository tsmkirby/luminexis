# P4-29 result: channelmixerrgb, faithful Rust port

**Status: gate 1 passes at tolerance 0; gate 2 does not.** The read dossier, the commit path,
the history migration, the environment resolvers and the whole pixel loop are ported. Gate 1
(the committed piece) reproduces darktable byte for byte on every capture. Gate 2 (pixels)
reproduces the CPU captures on 8268 of 17488 lanes exactly; the rest are 1–14586 ULP off. The
cause and the evidence are below. **No tolerance was loosened**: the gate is still `==` on the
bit pattern, it fails, and it stays failing until the residual is closed.

Scope was `ports/lx-op-channelmixerrgb/` and this file. No git operations, no GUI, no edits
outside those two paths.

## Commands

```
cd ports/lx-op-channelmixerrgb
$env:LX_THREADS='1'; cargo test --release      # thread mode 1
Remove-Item Env:LX_THREADS; cargo test --release   # pooled
cargo run --release --example bench -- 6064 4040
```

## Gate 1 — committed data, tolerance 0 — **PASS**

6/6 tests, and `every_captured_piece_commits_bit_exactly` compares all 47 four-byte words of
the 192-byte piece on every image capture: the normalised MIX (3×4 plus padding), the
saturation/lightness/grey vectors, the illuminant in its selected LMS/XYZ basis, the Bradford
exponent `p`, the inverted gamut, the three flags and the three enums.

| | count |
|---|---:|
| image captures compared | 41 |
| words compared per capture | 47 |
| byte mismatches | **0** |

`history_migration_reproduces_the_module_byte_for_byte` additionally checks `legacy_params` for
history v1 and v2 against the migration the module itself returned: return code 0, size 160,
version 3, and the 160 migrated bytes identical, then the migrated params commit to the captured
piece. `unsupported_history_versions_are_refused` pins versions 0/3/4/99 and short blobs.

Two expression shapes in `commit_params` had to be written the way the shipped compiler emits
them rather than the way the source spells them, because the source text does not reproduce the
bits:

1. `illuminant_xy_to_XYZ`'s Z. The source writes `(1.f - x - y) / y`; `-ffast-math`
   re-associates to `1 - (x + y)` (`ss` `addss` then `subss`, DLL `commit_params` at
   `0x286033f31`). One ULP of Z propagates into the illuminant of 16 captures.
2. `CCT_to_xy_daylight` / `CCT_to_xy_blackbody`. The source writes four chained divisions by
   `t`; the build hoists `1/t` into a single `divss` and multiplies (DLL `0x2860345cc`). Both
   matters for `illuminant-bb`, `defaults` and the D65 preset.

With those two, every piece matches. Without them 16–18 captures differ by 1–5 ULP in the
illuminant's third lane.

## Gate 2 — pixels, tolerance 0 — **FAIL**

Residual distribution over the CPU captures, printed by
`cargo test --release --test gate2 residual_distribution_is_recorded -- --nocapture`:

| case | lanes bit-exact | worst ULP |
|---|---:|---:|
| all-controls-minima | 36/36 | 0 |
| zero-row-and-zero-grey | 36/36 | 0 |
| cat16-special-pixels | 16/16 | 0 |
| active-zero-sum-grey | 33/36 | 2 |
| normalization-and-grey | 33/36 | 1 |
| all-controls-maxima | 27/36 | 2 |
| illuminant-led-b5 | 23/36 | 1036 |
| illuminant-bb | 22/36 | 37 |
| illuminant-a | 21/36 | 37 |
| channelmix-version1 | 21/36 | 9 |
| cpu-opencl-parity_adapt0clip0 | 21/36 | 14586 |
| adaptation-linear-bradford | 20/36 | 256 |
| adaptation-rgb-bypass | 20/36 | 1802 |
| basic-wb-d65 | 20/36 | 780 |
| cpu-opencl-parity_adapt0clip1 | 20/36 | 256 |
| cpu-opencl-parity_adapt4clip0 | 20/36 | 1120 |
| cpu-opencl-parity_adapt4clip1 | 20/36 | 1802 |
| adaptation-xyz | 19/36 | 256 |
| basic-tint-magenta-customxy | 19/36 | 330 |
| illuminant-fluorescent-f7 | 19/36 | 142 |
| illuminant-pipe-d50 | 19/36 | 8727 |
| basic-wb-auto-estimated | 19/36 | 58 |
| cpu-opencl-parity_adapt3clip1 | 19/36 | 256 |
| basic-temp-warm-customxy | 17/36 | 325 |
| illuminant-e | 16/36 | 161 |
| cpu-opencl-parity_adapt1clip0 | 15/36 | 1167 |
| cpu-opencl-parity_adapt3clip0 | 15/36 | 2379 |
| cpu-opencl-parity_adapt1clip1 | 14/36 | 1024 |
| adaptation-cat16 | 14/36 | 1024 |
| clip-and-gamut-endpoints | 9/16 | 18 |
| defaults | 1790/4112 | 110 |
| basic-wb-as-shot-camera | 1694/4112 | 70 |
| basic-wb-auto-fallback | 2082/4112 | 100 |
| scene-referred-loaded-default | 2082/4112 | 100 |
| **total** | **8271/17488** | |

The three exact passes are the cases whose arithmetic the port controls end to end:
`all-controls-minima` and `zero-row-and-zero-grey` saturate or short-circuit, and
`cat16-special-pixels` is all NaN/±Inf/−0.0 payloads, which the port emits exactly.

### Root cause

The residual is in `dt_apply_transposed_color_matrix`, plus `_luma_chroma`'s two reductions. The
module compiles with `-O3 -ffast-math -ffp-contract=fast` (s4 `compile_commands.json`, and the
module's own `#pragma GCC optimize` at `channelmixerrgb.c:24-35`), so gcc may both re-associate
the three-term sums and fuse the products into multiply-adds. That freedom is why the same source
expression can evaluate differently in the shipped object than in a plain transcription.

What was measured, and with what:

* A harness built against the real `spikes/s4_dt_build/src/src` headers with the module's exact
  flags, whose pixel loop is a transcription of `_loop_switch`, reproduces **every** captured
  piece (41/41) and **every** captured lane (17488/17488). So the captures are reproducible and
  the port's transcription is what differs — not the fixtures.
* For `illuminant-pipe-d50` pixel 1 lane 0 the harness gives `0x3e375539`; every non-contracted
  f32 association of the same three products gives `0x3e37553a`, and every FMA nesting tested
  scores at most 1 of the channel's 3 lanes. So neither the plain order nor a single fusion
  reproduces even one pixel.
* A summation-order sweep with an `optimize("no-fast-math")` candidate evaluator inside the same
  fast-math translation unit measured `(a+b)+c` for the matrix apply (60000/60000 samples),
  `(r²+g²)+b²` for `euclidean_norm` and `(r+g)+b` for `scalar_product`. Encoding the last two
  moved the total from 8268 to **8271** lanes and `all-controls-maxima` from 24 to 27, and left
  every other case unchanged — so those two reductions are not where the residual lives. They are
  kept in the source's own order, which is what the port now does.

The remaining difference is not recoverable from the source text, and — this is the decisive
measurement — **not recoverable as any scalar f32 expression at all**. For
`illuminant-pipe-d50` pixel 1 the harness's own `dt_apply_transposed_color_matrix` returns
`0x3e375539` for lane 0, while all of the following give `0x3e37553a`:

* all six plain associations, `(a+b)+c`, `(a+c)+b`, `(b+c)+a` and the three outer groupings;
* all six FMA nestings, `fma(m2,v2,fma(m1,v1,m0·v0))` through `fma(m1,v1,fma(m2,v2,m0·v0))`;
* the six single-fusions `fma(m0,v0,b)+c`, `fma(m1,v1,a)+c`, `fma(m2,v2,a)+b`,
  `fma(m2,v2,b)+a`, `a+fma(m2,v2,b)`, `b+fma(m2,v2,a)`.

So gcc did not merely re-associate or contract this helper: it **vectorised** it, and the packed
`mulps`/`addps` sequence it emitted rounds differently from every scalar evaluation of the same
expression, fused or not. That is why the C harness reproduces the capture and the Rust port
cannot: the reference is a SIMD reduction whose result is not the correctly-rounded value of the
written expression, and there is no scalar spelling of it to transcribe.

That also explains the shape of the residual. It is largest for saturated colours deep in the
`_luma_chroma` chain (`illuminant-pipe-d50` 8727 ULP, `adaptation-cat16` 1024, the clip-off
adaptation-0 sweep 14586) and zero for the cases that saturate or short-circuit before the
transform matters; each of the roughly ten matrix applications in the loop contributes a
different last-bit error, and they compound through the non-linear stages.

Two ways to close it, both needing an owner decision because both leave this task's file scope:

1. **Port the SIMD form.** Rather than transcribing the scalar expression, reproduce the emitted
   vector opcode sequence — `mulps` the three shuffled lanes, `addps` pairwise, `movntps` out —
   for each of the module's matrix applications. That is an assembly-faithful port of the
   helper, which the porting guide allows (the C source is the specification, but here the
   shipped object's instruction stream *is* what the oracle produced), and it is verifiable: the
   port either reproduces `0x3e375539` and the rest of the 17488 lanes or it does not.
2. **Dump intermediates.** Extend `tools/module_oracle` to record the post-adaptation, post-mix,
   post-gamut and post-luma taps that the dossier's capture contract already asks for, so each
   matrix application gets its own oracle case instead of being inferred from the end of the
   chain.

I did not take either, because (1) is a different, larger change than a faithful scalar port and
needs the owner's agreement on accepting a SIMD-shaped implementation, and (2) means editing
`tools/module_oracle` and re-capturing fixtures, while this task restricts the work to
`ports/lx-op-channelmixerrgb/` and the result file.

## What is ported

* `commit_params` (`channelmixerrgb.c:3047-3165`), the piece layout and its 192-byte image.
* `legacy_params` for history v1/v2 (`261-385`), byte for byte.
* `_get_white_balance_coeff` (`615-646`) and `dt_dev_equal_chroma`.
* `illuminant_to_xy` and its tables (`illuminants.h:227-322`), `xy_to_CCT`,
  `CCT_reverse_lookup`, `_check_if_close_to_daylight` (`1215-1285`),
  `find_temperature_from_raw_coeffs`, `matrice_pseudoinverse`,
  `WB_coeffs_to_illuminant_xy`, `CCT_to_xy_daylight`/`_blackbody`.
* `process` (`2114-2292`) with the `CAMERA` white refresh, and `_loop_switch` (`648-983`) for
  `LINEAR_BRADFORD`, `CAT16`, `XYZ` and `RGB`, including `_gamut_mapping`, `_luma_chroma` for
  all three saturation algorithms, and the grey/monochrome branch.

## What is not ported

* **`DT_ADAPTATION_FULL_BRADFORD`** — returns `Error::NotPorted`. The shipped plugin turns
  `downscale_vector`'s three divides into one `rcpps` plus a Newton step on the packed divisor
  (`illuminant * (Y + NORM_MIN))`, DLL `0x2860269e8`-`0x286026a66`; the source has no expression
  for that, and the capture's residual against a faithful transcription is 7/36 lanes.
* **`DT_ADAPTATION_LAST`** — returns `Error::NotPorted`; the source leaves the buffer untouched.
* **The pixel residual above** — reported, not papered over.
* `process_cl` and the WGSL twin; the colour-checker profiling and ΔE validation paths
  (`_extract_color_checker`, `_validate_color_checker`); the AI white-balance detectors
  (`AI_ACTIVATED` is off in s4); `_declare_cat_on_pipe` and all GUI state; blending and masks
  (tiling is irrelevant — the module has no neighbourhood).

## Timing

`cargo run --release --example bench -- 6064 4040` (Nikon Z 6 II active area, 97994240 lanes,
CAT16 with the default params, best of 5):

| | ms |
|---|---:|
| `LX_THREADS=1` | 1037.23 |
| pooled (32 workers) | **75.20** |
| darktable 5.6.2 best, `docs/bench/BASELINE.md` | **35** (OpenCL p50) |
| darktable 5.6.2 CPU, `docs/bench/BASELINE.md` | **72** (p50) |

Gap vs darktable's CPU figure: **1.04×**. Gap vs darktable's OpenCL figure: **2.15×**. That gap
is GPU versus CPU, not a kernel shortfall: at 75 ms the port already matches the CPU pipe that
used ~27 threads, on 32 threads of the same machine.

`docs/bench/BASELINE.md` recorded `channelmixerrgb` as "no port timed" — that row is now
measurable.

## Thread invariance

`tests/thread_invariance.rs`, run in both thread modes, prints:

```
thread invariance: 34 cases, 100167128 wide lanes, all identical serial vs banded
pool width 32: the banded runs above really were banded
```

For each of the 34 CPU-visible cases it runs three comparisons — the captured buffer and a
1447×509 synthetic buffer long enough to be split into bands, each serial versus banded, plus a
repeat of both in the banded mode — and 0 lanes differ in every one. The same width is reported
with `LX_THREADS` unset and with it set to 1, because the test forces each mode per call rather
than trusting the ambient value.

The invariant is structural: `par_bands_mut(out, 4, 1024, …)` splits on whole pixels and every
lane is a pure function of its own input pixel, the committed piece and the work matrices. There
is no accumulator, no neighbourhood and no `piece`-resident cache, so a band boundary cannot
change a result. The pool-width check lives inside the same test because `lx-par` reads
`LX_THREADS` on every call: two tests flipping it concurrently would race each other instead of
testing anything, which is the same reason `lx-op-highlights` keeps one test.

## Tests

| file | tests | what it pins |
|---|---:|---|
| `tests/gate1.rs` | 6 | the piece byte for byte (41 captures), the migration (2), the enums, the defaults, the CAMERA classifier, unknown history versions |
| `tests/gate2.rs` | 9 | all CPU captures at tolerance 0 (2 of these fail, see above), the residual table, both refusals, the OpenCL bound, alpha, exceptional lanes, the zero MIX row, active zero-sum grey |
| `tests/thread_invariance.rs` | 1 | serial versus banded, per arm, on two buffers, plus the pool-width precondition |
| `tests/common/mod.rs` | — | the fixture loader and the two pipeline contexts |

Current state: `gate1` 6/6 pass; `gate2` 7/9 pass, with
`every_cpu_capture_is_reproduced_bit_for_bit` and
`active_zero_sum_grey_uses_the_fallback_denominator` failing on the residual above;
`thread_invariance` 1/1 passes. Identical in both thread modes.

`tests/common/mod.rs` documents why the two contexts differ: `commit_params` ran with
`chroma_at_reload` (identity `wb_coeffs`, and no image metadata attached because the bridge ran
it on a scratch pipe), while `process` ran with `chroma_before_process` (the as-shot coefficients
`temperature` published) plus the Nikon Z 6 II camera matrix, which is what the `CAMERA` refresh
re-derives from. Using one context for both is what made the `basic-wb-as-shot-camera` piece look
unreachable for a while; with the right split it matches to the byte.

## P4-36 — pixel parity closed

**Status: gate 1 still passes; gate 2 passes at tolerance 0.** 17488/17488 lanes, both thread
modes. The section above is the P4-29 measurement this work started from. Nothing in it was
rewritten, and no tolerance was loosened.

### What the shipped loop actually does

`libchannelmixerrgb.dll` (installed darktable, image base `0x286020000`, built with GCC 16.2.0
Rev4) inlines `dt_apply_transposed_color_matrix` as three `mulps` and two `addps`. Each input
lane is broadcast with `shufps` immediates `0x55`, `0x00`, `0xaa`. There is no FMA at those
sites. The forward sites — adaptation, MIX, the basis conversions — add
`(M[1]·in[1] + M[0]·in[0]) + M[2]·in[2]`. For finite values that is the same bits as the
left-associated `(a+b)+c` the source writes, which is why changing only that pairing did not
move a lane.

The final XYZ→RGB, and only that site, adds `M[0]·in[0] + (M[1]·in[1] + M[2]·in[2])`
(clip off at `0x286026625`, clip on at `0x2860269e9`). One association cannot serve both sites.
The rest of the residual was the same kind of reassociation further down the loop, and it
compounds through `powf`:

* gamut chromaticity sum `(X+Y)+Z`; `Δ = (du²+dv²)·Y`; uv→xy denominator `(6u+12)−16v`;
  the return to XYZ is `X = (x·Y)/y` and `Z = ((1−(x+y))·Y)/y` (`0x286026040`), which is
  what `-ffast-math` makes of the source's `Y·(1−x−y)/y`;
* luma norm squares `(b²+g²)+r²` then `sqrtss` (`0x2860260c8`); channel average
  `((g+b)+r)·(1/3)` with `1/3` = `0x3eaaaaab`; the dot is `(p2+p0)+p1` (`0x28602612e`);
* v1/v2 take one reciprocal of the norm and multiply; v3 scales by `√3/norm`
  (`√3` = `0x3fddb3d8`) and the compensation is `(norm·√3)/euc` with the second square sum
  `b²+(g²+r²)` (`0x286026ad2`, `0x286026ae2`).

`INVERSE_SQRT_3` stays the source literal `0.5773502691896258` (`0x3f13cd3a`). `powf` stays the
UCRT call. Finite `fmaxf` already matched the special-pixel capture, so the NaN policy was left
alone. Full Bradford still uses `rcpps` plus a Newton step and is still `Error::NotPorted`, as
is `DT_ADAPTATION_LAST`.

### Stage taps

`tools/module_oracle/c/cmrgb_taps.c`, built by `tools/module_oracle/build_taps.sh`, records the
four buffers the capture contract names: post-adaptation, post-mix (after the optional clip),
post-gamut (still XYZ) and post-luma (after the optional clip, before grey or the trip back to
RGB). This machine's gcc is 16.2.0 Rev7. Compiling the pasted loop with the module pragma and
`-O3 -ffast-math` does not reproduce the Rev4 object — the forward matrix was already 1 ULP off
on some pixels — so the taps file is built as strict f32 (`-fno-fast-math -ffp-contract=off`)
and the gamut, luma and final XYZ→RGB expressions are parenthesised as the disassembly above.
The loop itself is `noinline` and not loop-vectorised, so a later gcc cannot regroup pixels.

`each_stage_matches_the_compiled_loop` loads `tools/module_oracle/bin/cmrgb_taps.dll` and, on
every CPU pixel capture except full Bradford, checks three things at tolerance 0: the harness
final against the captured buffer (so a miscompiled loop cannot bless its own taps), the port's
`process_taps` final against that harness, and the three colour lanes of each stage. Lane 3 of
an intermediate is the input alpha still sitting in the C temporary; the loop writes alpha back
only on the way out, and that final alpha is part of the captured-buffer check. The stage test
uses `process_context` (the as-shot white), the same context `process` uses.

Rebuild the DLL with `bash tools/module_oracle/build_taps.sh` from an MSYS2 UCRT64 shell that
can see the s4 darktable headers. The test fails if the DLL is missing or if its pixels drift
from the captures.

### Counts, both thread modes

`LX_THREADS=1` and the pool (`LX_THREADS` unset) each give:

| | result |
|---|---|
| gate 1 | 6/6 |
| gate 2 | 10/10, including `every_cpu_capture_is_reproduced_bit_for_bit`, `active_zero_sum_grey_uses_the_fallback_denominator` and `each_stage_matches_the_compiled_loop` |
| thread invariance | 1/1 |
| CPU lanes | 34 cases, **17488/17488**, worst 0 ULP |

### Timing

`cargo run --release --example bench -- 6064 4040`, best of 5, 32 workers:

| | ms |
|---|---:|
| `LX_THREADS=1` | 1301.85 |
| pool | 75.30 |

A repeat on the same machine was 1355.84 / 75.93. The single-thread number moves around
(P4-29 recorded 1037.23) while the pool stays on 75 ms, which is the figure to keep. Against
`docs/bench/BASELINE.md`: pool / 72 ms CPU ≈ 1.05×, pool / 35 ms OpenCL ≈ 2.15×. The bench's
printed "gap vs dt best" divides the single-thread time by 35 ms. The pooled comparison is the
two ratios above.

### Still not ported

Full Bradford (`rcpps` + Newton on the packed divisor). `DT_ADAPTATION_LAST`. The OpenCL and
WGSL paths. The colour-checker, the AI white balance, and the GUI.
