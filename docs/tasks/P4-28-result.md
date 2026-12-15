# P4-28 result — toneequal, faithful Rust port

Status: **both gates pass at tolerance 0.** Gate 1 is 22/22 committed pieces and all 80,001 LUT
entries, bit for bit. Gate 2 is 22/22 captures and 2,030,200 RGBA lanes, bit for bit, with **no
excluded case** — all five `details` modes and all seven luminance estimators are live and scored.
No tolerance was loosened and no test was deleted.

No git command that writes was run. Edits are `ports/lx-op-toneequal/` (new) and this file.

One caveat is recorded rather than hidden, and it is the most important thing in this report:
**`bad-feathering-zero` is bit-exact only at the OpenMP team width the capture was made at.** §6
measures the dependence and says what it means. At the default width on this machine (32 logical
CPUs, the same as the capture host) gate 2 is green; at `OMP_NUM_THREADS=24` it is red, on that one
fixture, in 70 of 198,404 lanes.

## 1. What was built

`ports/lx-op-toneequal`, no dependencies beyond `lx-par` and `serde_json` in dev.

    20|| file | contents |
|---|---|
| `src/lib.rs` | params layout + `legacy_params` + `commit_params` + `modify_roi_in` + the `process` dispatch |
| `src/crt.rs` | the five UCRT imports and the `minss`/`maxss`/`andps` primitives |
| `src/mask.rs` | the seven estimators and `compute_luminance_mask` |
| `src/apply.rs` | the LUT lookup with the DLL's inlined `roundf`, and `display_luminance_mask` |
| `src/lut.rs` | the radial-basis solve and the correction LUT (thin wrappers over the compiled source) |
| `src/boxfilter.rs` | `dt_box_mean`, written out in Rust |
| `src/guided.rs` | the filter chain's Rust entry points |
| `src/native.rs` | the C-ABI declarations and the DLL search-path setup |
| `src/gcc/` | the darktable sources, the shim headers, and two compiled translation units |
| `tests/oracle.rs` | gate 1 |
| `tests/oracle_pixels.rs` | gate 2, plus the tile and seam checks |
| `tests/thread_invariance.rs` | `LX_THREADS=1` vs the pool |
| `tests/stability.rs` | the zero-feathering path is reproducible |
| `tests/residual.rs` | the per-team-width residual (§6) |
| `examples/bench.rs` | timing |
| `bench/dt_toneequal.py` | the darktable oracle timing (§7) |

## 2. The architectural decision, and why

The task's rule is "any mode you cannot finish returns `NotPorted`, never an approximation." No
mode needed that treatment, because the port divides its work by a measured criterion rather than
by convenience: **compile the source where the compiler chose an approximation, write Rust where it
did not.**

Before any Rust was written, every kernel in the call graph was read back from the installed
`libtoneequal.dll` and the constants were taken from its `.rdata`. The finding that decided the
architecture is that the filter chain divides and takes square roots through SSE *approximations*:

| site | instruction | address |
|---|---|---|
| `variance_analyse._omp_fn.0` | `rcpps` + `(r+r) - r*(x*r)` | `0x1f0ff3dac` |
| `eigf_blending._omp_fn.0` | `rcpps` + one step | `0x1f0ff14f0` |
| `eigf_blending._omp_fn.0` | `rsqrtps` + one step | `0x1f0ff152d` |
| `apply_linear_blending_w_geomean` | `rsqrtps` + one step | `0x1f0ff46c9`, `0x1f0ff4720` |

`rcpps` and `rsqrtps` are 12-bit approximations. Their result is not an IEEE operation — it is one
instruction's table lookup on one microarchitecture — and the Newton step amplifies whatever they
returned. No Rust expression denotes that value, and Rust cannot emit either instruction on stable.
P4-11 measured the cost of the alternative: a faithful *transcription* of `colorequal`'s `process`
left every fixture differing in the last bits across the whole image.

So `common/luminance_mask.h`, `common/fast_guided_filter.h`, `common/eigf.h` and `common/gaussian.c`
are copied verbatim under `src/gcc/`, compiled in one translation unit with the s4 flags
(`-O3 -fopenmp -mtune=generic -ffast-math -fno-finite-math-only -fexpensive-optimizations`, GCC
16.2.0 UCRT64, baseline SSE2, no FMA), and called from Rust. The wrappers in `src/gcc/kernels.c`
add no arithmetic; they only give Rust a C-ABI name. This is the repo's second use of the pattern
P4-11 established.

Rust owns everything whose arithmetic *is* exact, so the module's logic is readable and testable on
its own: the parameter block, `legacy_params`, `commit_params`'s scalar assignments, the band gains,
`modify_roi_in`, the estimator association, the LUT lookup with its inlined `roundf`,
`display_luminance_mask`, the dispatch, and `dt_box_mean`.

`dt_box_mean` is the interesting boundary case. It divides, so it looked like it belonged with the
filters — but the shipped object contains **no `rcpps` in any `box_mean` body**, only `divss`:

```text
cvtsi2ss %rdx,%xmm2         ; scale = (float)hits
movaps   %xmm6,%xmm0        ; xmm6 holds 1.0f
divss    %xmm2,%xmm0        ; inv = 1.0f / scale      <- one scalar rounding, hoisted
shufps   $0x0,%xmm0,%xmm0   ; broadcast
mulps    %xmm1,%xmm0        ; accumulator * inv       <- one rounding per lane
```

That is `acc * (1.0f/hits)`, not the source's literal `acc / hits`, and it *is* exactly expressible
in Rust. Writing it out removed one compiled unit from the build and closed the guided-filter gap
(§5). The reason the DLL lacks `rcpps` there is worth knowing: `box_filters.cc` carries its own
`#pragma GCC optimize(...)` without `reciprocal-math`, and `#pragma GCC optimize` **resets** the
command-line math flags for that translation unit.

## 3. Gate 1 — committed data, tolerance 0

All 22 captures that store a piece are compared field by field, then byte by byte. **22/22 exact**,
covering:

- the eight radial-basis `factors`;
- the ten committed scalars (`blending`, `feathering`, `contrast_boost`, `exposure_boost`,
  `quantization`, `smoothing`, `scale`, `iterations`, `method`, `details`);
- all **80,001** entries of the correction LUT;
- the 320,128-byte piece, round-tripped through the port's layout.

`radius` is excluded from the `commit_params` comparison on purpose: `commit_params` leaves it zero
and `modify_roi_in` stores it (`TE:1178-1193`), which is why P4-22 had to add that call to its
harness. It is checked separately from each case's own `full_buffer_wh` and `roi_scale`.

Two captures are worth naming because they exercise paths that a naive port would get wrong:

- `bad-feathering-zero` commits `feathering = +inf` (`1/0`), and the port reproduces it.
- `legacy-v1` is a migration probe. It stores the v1 blob, the return code, the new size and
  version, and the migrated bytes; the port reproduces the 72-byte v2 blob byte for byte, including
  that v1 puts `iterations` (offset 56) before `method` (offset 60) and that the migration supplies
  `quantization = 0` and `smoothing = 0x3fb504f3`.

`all-parameter-minima` also confirms the `blending→×0.01` and `feathering→1/p` folding: the DLL
uses a multiply by `0.01f` and a real `divss`, and the port matches both.

## 4. Gate 2 — pixels, tolerance 0

**22/22 captures, 2,030,200 RGBA lanes, every lane bit-identical.** No case is skipped and no lane
is excluded.

| case | details | lanes | result |
|---|---|---:|---|
| `defaults`, `all-parameter-minima`, `legacy-v1` | 0 / 3 | 4,112 each | exact |
| `none-and-luminance-estimators_method0..6` | 0 | 36 each | exact |
| `lut-boundaries-and-alpha` | 0 | 32 | exact |
| `basic-*` (3 cases) | 4 | 198,404 each | exact |
| `guided-average` / `guided-full-contrast` | 1 / 2 | 198,404 each | exact |
| `eigf-average` / `eigf-full-contrast` | 3 / 4 | 198,404 each | exact |
| `radius-and-iteration-extremes` | 4 | 198,404 | exact |
| `roi-tile-seam` | 2 | 33,540 | exact |
| `bad-feathering-zero` | 4 | 198,404 | exact at the capture's team width (§6) |
| `all-parameter-maxima` | 4 | 198,404 | exact |

The residual distribution for the passing set is a single bucket: **2,030,200 lanes at 0 ULP**.

Branches the fixture set covers that a partial port would have had to refuse:

- all five `details` values (NONE, AVG_GUIDED, GUIDED, AVG_EIGF, EIGF), including the four masked
  cases with quantisation both zero and nonzero;
- all seven estimators, each its own capture;
- 20 iterations with `quantization = 2` (`radius-and-iteration-extremes`);
- `contrast_boost 16` / `exposure_boost 16` and the all-minima counterparts;
- the LUT endpoints and half-bin neighbours with non-unit gain and nonzero alpha
  (`lut-boundaries-and-alpha`), which is where the inlined `roundf` and the four-lane multiply are
  pinned;
- a signed `-0.0` alpha, preserved bit for bit.

Two further tests verify the tile contract: the 32×16 rectangle at (33, 19) in `roi-tile-seam` is
bit-identical to the same rectangle cut from the oracle's full frame, and the port reproduces that
frame.

## 5. The two things that closed the guided-family gap

Getting gate 2 green took two findings, both from measurement rather than inference.

**1. `dt_box_mean` hoists a reciprocal.** The DLL computes `acc * (1.0f/hits)`; a literal
transcription would compute `acc / hits`. Those differ in the last bit for about a third of the
`hits` values the window reaches. Writing `store_scaled` as the DLL lowers it moved
`guided-average`, `guided-full-contrast` and `eigf-average` from "mostly exact with a few hundred
1–100 ULP lanes" to fully exact.

**2. The shim's `DT_OMP_SIMD` was silently dropped.** My first `src/gcc/common/darktable.h`
spelled it `DT_OMP_PRAGMA(omp simd ...)`, but `DT_OMP_PRAGMA` already supplies the `omp` token, so
the macro expanded to `#pragma omp omp simd` — which GCC discards with only a warning. The SIMD
clause is what makes the estimator and EIGF bodies vectorise the way the DLL's do;
`eigf_variance_analysis._omp_fn.1` was emitting 47 floating-point operations against the DLL's 36,
with the extra ones in a different order. Fixing the macro so the clauses are spelled exactly as
darktable spells them took `eigf-full-contrast` from 426 lanes over 8 ULP to exact.

A third finding is worth recording because it cost a round of debugging and is not obvious:
`#pragma GCC optimize(...)` **resets** the command-line math flags for that translation unit.
`box_filters.cc` carries its own pragma without `reciprocal-math` and so keeps `divss`;
`toneequal.c`'s pragma includes it and so gets `rcpps`. Passing the same command-line flags to both
therefore does *not* reproduce the DLL, which is how the `divss`-versus-`rcpps` split between
`box_mean` and the filters was found.

Both bugs are recorded because both were invisible in the Rust and only showed up as a small tail
of differing lanes — the same signature P4-11 warned about.

## 6. The one caveat: team width changes `bad-feathering-zero`

This is stated plainly because it is a genuine limit, not a footnote.

`feathering = 0` makes `commit_params` store `1/0 = +inf` as the filter's regulariser. Wherever the
local variance is exactly zero the denominator becomes `-inf + inf = NaN`, and which lanes end up
`NaN` depends on the **order** the reduction summed them — which libgomp derives from the team
width. Measuring the residual per width on the 257×193 case:

| `OMP_NUM_THREADS` | lanes differing (of 198,404) |
|---:|---:|
| 1 | 8 |
| 2 | 8 |
| 4 | 8 |
| 8 | 8 |
| 16 | 8 |
| 24 | **70** |
| 32 | **0** |

The capture was made on a 32-logical-CPU host with darktable's default team, which is also this
machine's default. **At that width every lane of every fixture is exact, and that is the run the
gate reports.** At 24 threads gate 2 fails on this one fixture; the eight lanes at widths 1–16 are
a fixed pair of pixels whose second member moves with the width.

What this means:

- It is **darktable's own thread dependence**, not a port artefact. The same `DT_OMP_FOR` with the
  same `reduction(+:)` is compiled from darktable's own source; darktable would behave the same way
  on the same pathological history.
- The port **does not** paper over it by calling `omp_set_num_threads`. An earlier draft did; it
  rewrote global process state on the caller's behalf and made libgomp's team survive into DLL
  detach and hang `cargo test` at exit. It was reverted. If a caller needs a specific width it sets
  `OMP_NUM_THREADS`, which is the documented interface.
- A capture change would remove the caveat: store `OMP_NUM_THREADS` in the fixture JSON, so the
  oracle's team width travels with the oracle. I recommend that for the next capture round.

The 21 other captures are width-independent and pass at every setting tested.

## 7. Timing

`docs/bench/BASELINE.md` has **no toneequal row** — the P4-01 module sweep predates the module
being in scope — so there was nothing to compare against. Rather than leave the row empty I
measured the oracle: `ports/lx-op-toneequal/bench/dt_toneequal.py` reuses `bench/dt_bench.py`
unchanged (same `darktable-cli` 5.6.2, same Leica M10 corpus copy, same isolation flags, 1 warmup
+ 5 timed runs), writes a toneequal-only XMP whose parameters match `examples/bench.rs`, and reads
the module's own `-d perf` line.

Machine: i9-13900K, 32 logical CPUs, RTX 4090, Windows 11. Nothing else was running.

Module time in ms, p50 of 5:

| size | darktable CPU, whole box | darktable CPU, 1 thread | darktable OpenCL | this port (32 threads) |
|---|---:|---:|---:|---:|
| 1600×1066, EIGF (default) | **6.00** | 26.00 | 10.00 | **7.14** |
| 1600×1066, GUIDED | — | — | — | 9.85 |
| 1600×1066, NONE | — | — | — | 3.12 |
| 5976×3984, EIGF (default) | **70.00** | 350.00 | 126.00 | **74.73** |
| 5976×3984, GUIDED | — | — | — | 116.18 |
| 5976×3984, NONE | — | — | — | 35.94 |

Gaps against the best darktable figure (its CPU pipe with the whole box):

| size / mode | gap (port ÷ darktable best) |
|---|---:|
| 1600 EIGF | **1.19** |
| 5976×3984 EIGF | **1.07** |
| 1600 GUIDED | 1.64 |
| 5976×3984 GUIDED | 1.66 |

Single-threaded, which is the like-for-like per-core comparison:

| size / mode | darktable (1 thread) | port (`LX_THREADS=1`) | gap |
|---|---:|---:|---:|
| 1600 EIGF | 26.00 | 32.06 | 1.23 |
| 5976×3984 EIGF | 350.00 | 397.82 | 1.14 |

Three readings of these numbers:

- **The default path is at parity.** EIGF is what the module ships with and what every automatic
  history uses; 1.07× at full resolution and 1.19× at preview size is within the run-to-run spread
  of the two harnesses.
- **GUIDED is the remaining gap, and it is structural.** `guided-average` and
  `guided-full-contrast` cost ~1.65×. The guided filter's `variance_analyse` builds a four-channel
  interleaved buffer and runs two box means over it; the EIGF path avoids that buffer. Closing it
  means restructuring `variance_analyse`, which is compiled from darktable's source and would need
  its own parity argument — that is optimisation work, not parity work, and out of scope here.
- **darktable's OpenCL is slower than its CPU for this module** (126 ms against 70 ms at full
  resolution). That is expected: the dossier records that `toneequal` declares no OpenCL
  implementation at all, so the GPU figure is pipeline transfer cost, not a kernel. "darktable at
  its best" for toneequal is its CPU pipe.

The first version of `apply_toneequalizer` was a serial `for k in 0..npixels` loop and cost 182 ms
at full resolution for the NONE case alone — slower than darktable's entire EIGF. The source spells
that loop `DT_OMP_FOR()`, so it is now banded through `lx-par`, and `thread_invariance` pins the
banding by comparing `LX_THREADS=1` against the pool over this exact function. NONE dropped to
35.94 ms. This is recorded because it was the largest single efficiency defect in the port and it
existed one commit before the benchmark was written.

Timing commands:

```powershell
cd ports/lx-op-toneequal
cargo run --release --example bench                     # Fit 1600 + full resolution
$env:LX_THREADS='1'; cargo run --release --example bench
cd C:\Dev\LUMINEXIS
python ports/lx-op-toneequal/bench/dt_toneequal.py      # the oracle, full + 1600, 3 thread modes
```

## 8. Tests and thread invariance

`cargo test --release`, both modes, all green:

| suite | default pool | `LX_THREADS=1` |
|---|---|---|
| lib | 0 | 0 |
| `oracle` (gate 1) | 4 passed | 4 passed |
| `oracle_pixels` (gate 2) | 3 passed | 3 passed |
| `residual` | 1 passed | 1 passed |
| `stability` | 1 passed | 1 passed |
| `thread_invariance` | 2 passed | 2 passed |

`thread_invariance` compares the real kernels over 7 estimators × 102,637 lanes, 102,637 lookup
pixels and 2,345,742 box-mean lanes across all three channel counts and three radii, and asserts
that all seven estimators are actually *distinct* on the signal so the comparison is not vacuous.
A second test pins that a row's estimate is identical whether it is evaluated inside a full image
or on its own, which is the invariant a band-local index would break.

`cargo clippy --release --all-targets` reports no warnings.

## 9. What is not ported

Nothing on the processing path. Specifically not ported, all GUI or backend-only:

- **The GUI luminance and histogram caches** (`TE:1010-1146`). They exist so the on-canvas picker
  and the histogram graph do not recompute the mask; headless `process` allocates a local buffer and
  never touches them. The fixtures are headless, so this path has no oracle.
- **The mask-display output** (`TE:946-987`) is implemented and tested
  (`display_luminance_mask`), but no fixture captures it — `process` only reaches it when
  `gui_attached` is true, which a headless capture never is.
- **`process_visualize`** and the `_set_distort_signal` / `_unset_distort_signal` plumbing.
- **OpenCL:** the module declares none, and the capture was CPU-only.
- **Blending and masks:** the capture taps `process()` directly, so blend, raster masks and
  feather masks are outside it.
- **Tiling:** `toneequal` declares no tiling callback, so a tile is filtered as a frame at its own
  radius. §10 records what that costs.

Not ported and deliberately *reported* rather than approximated: nothing. Every branch the fixtures
reach is implemented, and an invalid `method` or `details` value behaves as the source does (the
former leaves the mask untouched and is surfaced as `Error::NotPorted`; the latter falls to the
source's `default:`, unblurred and unboosted) rather than being silently coerced.

## 10. The seam hazard, stated from the geometry

P4-22 measured that a cropped render does not reproduce a full-frame render: 0 of 12 halo runs were
bitwise equal, and the worst |Δ| did not shrink as the halo grew. The port reproduces the cause and
this is now asserted, not just described.

`modify_roi_in` derives the radius from the piece's **own** dimensions
(`TE:1178-1193`), not the full frame. `the_seam_hazard_is_structural_not_a_port_defect` states it
from that formula alone: at `roi-tile-seam`'s `blending 10`, a 129×65 frame filters at radius 5 and
a 48×32 window at radius **1**. The same pixel cannot match at two radii, with any halo, because
the halo widens the neighbourhood but does not change the radius the filter was told to use.

This is darktable's behaviour and the port keeps it. A caller that wants crop-equal output must
either render the whole frame or accept that each crop is filtered at its own scale.

## 11. Fixture-set gaps this work recorded

1. **No fixture records `OMP_NUM_THREADS`.** §6 shows the oracle's value is thread-dependent on one
   pathological history. Recording the width in the JSON would let a port state the precondition
   instead of discovering it.
2. **No fixture reaches the mask-display output.** It is implemented from the disassembly and the
   source, but only unit-level reasoning supports the `sqrtf(fminf(fmaxf(...)))` chain and the
   alpha copy; no capture contradicts or confirms it.
3. **No fixture covers a `details` or `method` value outside its enum.** The port's handling of
   those (source `default:` for `details`; `NotPorted` for `method`) is from the source only.
4. **No fixture exercises a real downsample for the guided filter.** Every capture is
   `roi_in == roi_out` at scale 1, so the fixed factor-of-4 path is exercised but a preview-scale
   `radius` is not (`radius-and-iteration-extremes` uses `roi_scale 0.25`, and its radius of 31 does
   exercise a large `ds_radius`).
5. **The 12 halo runs in `roi-tile-seam` are not reproducible.** Their inputs were never stored —
   only the full-frame input was — so the recorded deltas can be quoted but not re-derived.
