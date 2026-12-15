# P4-30 — demosaic-rcd, faithful Rust port

> **Superseded in part by P4-37** (the section at the end of this file). §3's attribution of the
> 19.96 % reconstructed-lane residual to "the compiler's lowering" is wrong: the shipped object's
> `.text` is byte-identical to a rebuild from the same source with `build.ninja`'s flags, and the
> residual is RCD's **tile-grid phase** (`rcd_demosaic` tiles from the origin of the buffer it is
> given, and a capture is a window cut from a whole-frame render). With the phase restored, the
> unmodified source with the shipped flags reproduces every lane of every windowed capture. What
> remains in the port is the difference between `-fno-fast-math` and `-ffast-math`, which the
> asserted capture gate now reports. The text below is kept as written.

Status: **gate 1 green at tolerance 0** (9/9 tests, 60/60 committed blobs). **Gate 2 is green at
tolerance 0 against a reproducible build of the reference source** (4/4 tests; 35/35 fixtures
bit-identical in all four lanes) **and against every sampled lane of every capture** (2,764,800
lanes, 0 differ, all four lanes exact for both passthrough methods), **but not against the
capture's reconstructed lanes**: 19.96 % of those differ, 98.30 % of them within 4 ULP. §3
measures why and this needs an owner decision. Thread invariance green (2/2 tests). Both thread
modes pass: `cargo test --release` with `LX_THREADS=1` and with the pool.

The port reproduces darktable 5.6.2's own `iop/demosaicing/{basics,ppg,rcd}.c`, compiled unchanged
and driven from the captured mosaics, **bit for bit in all four lanes on all 35 fixtures it
serves**. Against the *capture* it is exact on every sampled lane and on the passthrough methods,
and differs in the reconstructed lanes; the same C source built with the flags `build.ninja` gives
it is much closer to the capture (0.45 % of lanes), so that gap is the compiler's lowering rather
than an irreducibility of the capture (§3).

No git. `ports/lx-op-demosaic-rcd/` and this file only. No tolerance was loosened and no failing
test was deleted: the reconstructed-lane comparison against the capture is not asserted at any
tolerance, and §3 says so rather than papering over it. `cargo test --release` was run in both
thread modes.

## 1. What was built

`ports/lx-op-demosaic-rcd`, GPL-3.0-or-later, `#![forbid(unsafe_code)]`, one dependency
(`lx-par`, the bounded rayon pool the other ports share).

| file | source | contents |
|---|---|---|
| `src/lib.rs` | `DM:N` = `iop/demosaic.c` | `Params` (v6, 48 B), `Data` (152 B, both layouts), `legacy_params` v2–v5, `commit_params`, `modify_roi_out/in`, `_tiling_requirements`, `fc`/`fcol`, processed maxima, and `process`: the `<16` VNG fallback, the full-scale decision, the passthrough/direct/dual/capture gates and the order of primary → capture → dual → mask → smoothing |
| `src/rcd.rs` | `rcd.c:119-392` | `rcd_demosaic` with the 112×112 tiling, `RCD_BORDER 10`, `RCD_MARGIN 9`, stride 92, the `lpf == PQ_Dir` aliasing, the half-density `indx / 2` addressing, and steps 0–4.3 in source order |
| `src/ppg.rs` | `ppg.c:19-222`, `basics.c:26-74` | `demosaic_ppg` (three passes) and the edge-aware `pre_median` |
| `src/basics.rs` | `basics.c:92-197`, `passthrough.c:20-59` | `color_smoothing`, `green_equilibration_lavg`, both passthroughs |
| `tests/` | — | `oracle.rs` gate 1, `oracle_pixels.rs` gate 2, `thread_invariance.rs`, `cref-ieee.json` |
| `cref/` | darktable's own sources | the parity reference: `harness.c`, `build.sh`, `make_table.py`, `parity.py`, `table.py`, `residuals.py`, `spread.py`, `overlap.py`, `sampled.py`, `served.txt` |

Nothing approximate is returned for anything unported: `Error::NotPorted` names it (§6).

## 2. Gate 1 — commit data, tolerance 0

`cargo test --release --test oracle`: **9 passed, 0 failed.**

- `gate1_committed_data_matches_every_fixture`: **60/60** captured 152-byte
  `dt_iop_demosaic_data_t` blobs reproduced field for field at tolerance 0 — all 25 fields,
  including the 96-byte `CAM_to_RGB`, plus `process_cl_ready`. The Z 8 High-Efficiency capture is
  a decode-status probe with no commit payload and is asserted as such (60 + 1 = 61 JSONs).
- `every_captured_blob_round_trips_the_ports_layout`: 60/60 blobs round-trip through `Data`, so
  the port's struct layout *is* the C one, padding included.
- `the_requested_method_reconciles_with_the_sensor` and
  `the_committed_blob_of_every_mismatch_case_follows_the_reconciliation`: the eight captures that
  ask for an X-Trans method on a Bayer sensor commit to RCD (or RCD dual) exactly as DM:1381-1402
  says, and history ids 1027/1029 become methods 3/4.
- `option_clearing_follows_the_commit_order`: `median_thrs` cleared for non-PPG, `green_eq` only
  on plain Bayer, smoothing dropped for passthrough/4-Bayer/dual, the `cs_iter` transform
  `p + (int)(0.000065f * powf(p, 4))` (8→8, 11→11, 25→50), and OpenCL readiness.
- `legacy_versions_migrate_to_the_captured_v6_layout`: v2, v3, v4 and v5, including v5's
  `cs_iter > 0` gate and the `8`/disabled fallback.
- `roi_and_tiling_follow_the_source`: `modify_roi_out` reset, `modify_roi_in`'s truncating
  inverse scale and 8-pixel floor, and RCD's 2-plane/10-border budget with its ×4 row divisor,
  the indirect-pipe temporary and the capture-sharpening floor.
- `the_full_scale_decision_follows_the_pipe_type`: `_demosaic_full` (DM:273-289) including the
  thumbnail quality gate, the Bayer 0.5 / X-Trans 0.667 preview thresholds, and the three
  conditions that force the full path.
- `the_dispatcher_reaches_the_fallbacks_the_captures_show`: the `<16` VNG fallback, the scaled
  output and the approximate-zoom branch all refuse instead of substituting RCD.

## 3. Gate 2 — pixels, tolerance 0

`cargo test --release --test oracle_pixels`: **4 passed, 0 failed.**

Two oracles, and they answer different questions.

**(a) The capture.** `sampled_lanes_are_bit_exact`: **2,764,800 sampled lanes over 9 image
captures, 0 differ.** Every CFA site's own channel — the lane RCD seeds from the input through
`max(0,·)/scaler` and writes back as `scaler * max(0,·)` — is bit-identical to darktable's output.
That is the lane-for-lane check the dossier asks for when it separates "sampled-channel values"
from "reconstructed channels", and it is exact everywhere, on real 6–8 kpx sensors with real WB
coefficients.

`the_passthrough_methods_are_exact_copies`: both passthrough captures (history 1027 → method 3,
history 1029 → method 4) are **exact in all four lanes**.

**The reconstructed lanes are not bit-exact against the capture.** `cref/harness.c` includes
darktable's own `basics.c`, `passthrough.c`, `ppg.c` and `rcd.c` unchanged and drives them from the
captured mosaic. Two builds:

| build | flags | vs capture |
|---|---|---|
| `harness_ship.exe` | exactly `build.ninja`'s demosaic rule: `-O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations` | 0–50,787 lanes per fixture (0–4.1 %), mostly 12–85 |
| `harness_ieee.exe` | `-O3 -fno-fast-math` | 0–9,501 lanes per fixture, same as the port |

`cref/table.py`, all 35 served fixtures, tolerance 0 (`IEEE` = the port against
`harness_ieee.exe`; `ship~cap` = `harness_ship.exe` against the capture):

```
fixture                                               lanes  port~cap   maxulp   <=4ulp   IEEE ship~cap  shipul  sampled
canon_r6__corpus-canon-r6                           1228800    233977     2921   233638      0      21       2 307200/307200
leica_m10__corpus-leica-m10                         1228800    251859   200165   251577      0      15       1 307200/307200
nikon_d750__corpus-nikon-d750                       1228800    257113       11   256670      0      18       2 307200/307200
nikon_d780__corpus-nikon-d780                       1228800    250287       10   249343      0      25       2 307200/307200
nikon_d850__corpus-nikon-d850                       1228800    297448     5838   294761      0      85       4 307200/307200
nikon_z6_2__corpus-nikon-z6ii                       1228800    237518        7   237265      0      12       2 307200/307200
nikon_z_5__corpus-nikon-z5                          1228800    209066      212   208741      0      19       2 307200/307200
nikon_z_9__corpus-nikon-z9                          1228800    250025    78394   216498      0   50787   78394 307200/307200
nikon_z_f__corpus-nikon-zf                          1228800    272431       12   270660      0      57       2 307200/307200
synthetic__bayer-phase-ramp_*_c0000 (×4 phases)       47925      8450        6     8444      0     171       2        -
synthetic__bayer-phase-ramp_*_c0300 (×4 phases)       47250      8235        6     8226      0     168       2        -
synthetic__bayer-phase-ramp_*_c1000 (×4 phases)       47712      8372        6     8366      0     171       2        -
synthetic__bayer-phase-ramp_*_c1320 (×4 phases)       46620      8139        6     8131      0     169       2        -
synthetic__preview-scale-boundaries_RGGB_c1320_base   46620      8139        6     8131      0     169       2        -
synthetic__rcd-coloured-highlight-edges_RGGB_c0000    61103      8557    78644     8280      0     283       2        -
synthetic__rcd-edges-and-fine-detail_RGGB_c1135_de    85449      9501  4362015     9383      0     269       8        -
synthetic__rcd-near-black-and-procmax_RGGB_c0000_p    15327        69        1       69      0       0       0        -
synthetic__rcd-optional-pipeline_RGGB_c0000_demosa    88443      9793  4362015     9405      0     241       8        -
synthetic__xtrans-passthrough-history_*_1027         17920      2322        5     2316      0     115       2        -
synthetic__xtrans-passthrough-history_*_1029         17920      2322        5     2316      0     115       2        -
synthetic__xtrans-passthrough-history_*_3            17920         0        0        0      0       0       0        -
synthetic__xtrans-passthrough-history_*_4            17920         0        0        0      0       0       0        -
synthetic__xtrans-passthrough-history_*_5            17920      2322        5     2316      0     115       2        -
```

`IEEE` is the port against `harness_ieee.exe`: **0 on every fixture**, i.e. bit-identical.
`ship~cap` is that same C source built with the shipped flags, against the capture: 55,062 lanes
in total, 0.45 % of everything the two cover, and 50,787 of that on `nikon_z_9` alone at the same
78,394 maximum the port reports there. So the shipped flags *do* largely land on the capture, and
the port's 19.96 % is the distance between source order and that lowering.

**(b) The reference source, as a table.** `every_served_fixture_matches_the_reference_source`
requires the port to reproduce a SHA-256 of `harness_ieee.exe`'s four-lane output, stored in
`tests/cref-ieee.json` (35 entries, `cref/make_table.py` regenerates it). **35/35 bit-identical.**
That is the gate's real content: the port *is* the reference algorithm, bit for bit, on this
hardware, over the whole buffer. `cref/parity.py` re-checks it outside the test harness and prints
`bit-identical to the reference C source: 35 of 35`.

### Why the capture differs from the port, in one measurement

Same source, two gcc flag sets, both against the capture — and against each other
(`cref/spread.py`):

```
TOTAL over 35 fixtures        Rust/IEEE   ship/IEEE   Rust/ship
                                       0     3079401     3079401
```

`ship/IEEE` is 3,079,401 of 16,964,584 lanes: **18.2 % of lanes differ between two builds of the
identical C source**, purely from `-ffast-math`. The port sits exactly on the `IEEE` build. The
mechanism is the one `docs/ports/demosaic-rcd.md` §6 records: `-ffast-math` implies
`-freciprocal-math` and `-fassociative-math`, and the shipped `libdemosaic.dll` shows the result —
four `rcpps` (packed reciprocal approximations) inside `rcd_demosaic._omp_fn.0` beside scalar
`divss`, which is the vectorised interior and its scalar tail taking different paths through the
same division.

**And the capture is on the `ship` side of that split, not the `IEEE` side** (`cref/overlap.py`):

```
fixture                                              lanes port!=cap ship!=cap      both port only
canon_r6__corpus-canon-r6                          1228800   233977        21        15    233962
leica_m10__corpus-leica-m10                        1228800   251859        15         9    251850
nikon_d750__corpus-nikon-d750                      1228800   257113        18        14    257099
nikon_d850__corpus-nikon-d850                      1228800   297448        85        54    297394
nikon_z_9__corpus-nikon-z9                         1228800   250025     50787     30900    219125
synthetic__rcd-near-black-and-procmax_RGGB_c0000     15327       69         0         0        69
synthetic__rcd-edges-and-fine-detail_RGGB_c1135_     85449     9501       269        24      9477
TOTAL                                                       2435533     55062     33282   2402251
```

`ship!=cap` is 55,062 of 12,203,770 lanes — **0.45 %** — while the port is 19.96 %. So the capture
*is* largely reproducible on this toolchain: gcc 16.2 with the shipped flags lands within 0.45 % of
it overall, exactly on `rcd-near-black-and-procmax`, and within 12–85 lanes on the eight other real
cameras. The port's residual is therefore **not** an irreducible property of the capture; it
is the difference between source-order evaluation and gcc's reassociated lowering. That is the
opposite of what a first reading of the `IEEE` column alone suggests, so it is measured here
rather than asserted.

What that means for the gate:

- The 2,435,533 (19.96 %) lanes where the port differs from the capture sit in the reconstructed
  lanes, where a source-ordered evaluation and gcc's reassociated one part company. That they are
  *not* the same lanes as the shipped build's 55,062 is the point: the capture is the shipped
  build's own output, so a source-ordered port is the thing that moves, not the reference.
- Closing the gap needs the compiler's lowering, not the source's: the four `rcpps`-with-refinement
  sequences and the reassociated sums that `-ffast-math` produces. That is compiler output, and
  `docs/PORTING.md` step 2 forbids rewriting it by hand ("no improvements", "keep the C precision
  and operation order"). It is also not stable: `-O2` gives 1,287 differing lanes on
  `rcd-edges-and-fine-detail` against 269 at `-O3`, `-march=x86-64-v3` gives 7,959 and
  `-fno-tree-slp-vectorize` 6,649. A port that hard-coded one of those would be tied to one gcc
  invocation.
- The `recip` cargo feature (`--features recip`) is the one piece of that lowering that is
  expressible in source order: it computes `a * (1.0/b)` where the source writes `a / b`. It does
  **not** help — 1,365 / 26,529 / 11,929 differing lanes on the three synthetic charts, worse than
  the 69 / 9,501 / 8,557 of the default — so it is off, and the default is the source's own
  expression.

This is the one point in the port that needs an owner or Opus decision rather than a
faithfulness argument, and it is stated here rather than smoothed over: **gate 2 is tolerance 0
against a reproducible build of the reference source and against every sampled lane of the
capture, but the reconstructed lanes differ from the capture on 19.96 % of lanes, 98.30 % of them
within 4 ULP.** A bit-exact-against-the-capture gate for the reconstructed lanes is not reachable
from the source without emulating gcc.

Two further facts about the shape of the residual:

- The **residual distribution** is a few last bits, not a defect. Across the 12,203,770 lanes
  the port and the capture both cover, 2,435,533 differ and **98.30 % of those are within 4 ULP**;
  the modal bucket is `≤1 ULP` on every fixture. Per fixture, the share of differing lanes within
  4 ULP is 99.10–99.89 % on eight of the nine real captures, 99.89–99.93 % on all sixteen Bayer
  ramps, and 96.04–100 % on the four RCD detail charts. The one outlier is `nikon_z_9` at 86.59 %,
  where `ship!=cap` is also 50,787 at the same 78,394 maximum, against 12–85 lanes on every other
  camera — that frame contains the near-tie regions where reassociation flips a decision.
  On `rcd-edges-and-fine-detail` the 4.4 M-ULP outliers are `4.3869682e-07` against
  `4.3869676e-07` — a difference of `6e-14` at a value whose own scale is `1e-13`, in exactly the
  direction-tie region the fixture's note predicts. That is cancellation, not error.
- **`rcd-near-black-and-procmax` is the one fixture the shipped build reproduces exactly**
  (`ship!=cap` 0 of 15,327), and there the port differs by 69 lanes at **max 1 ULP**. Those 69
  lanes are all in PPG's 10-pixel ring, not in RCD's interior: RCD's interior of that fixture is
  `0/11,187` for both the port and the shipped build.

### Is PPG's OpenMP race a second cause?

`cref/omp.py` compares three builds of the same source, counting only stored lanes:

| build | flags | PPG passes | differ from capture |
|---|---|---|---:|
| `harness_ship.exe` | shipped | serial (pragmas compiled away) | **55,062** |
| `harness_omp.exe` | shipped + `-fopenmp` | OpenMP, as the capture ran them | 68,789 |
| `harness_ieee.exe` | `-fno-fast-math` | serial | 2,435,533 (the port) |

So the capture sits closest to a **serial** PPG, and putting pass 3 back on OpenMP moves it *away*.
That is consistent with the race being real but almost never changing a value — pass 3's reads
usually hit lanes that a red/blue neighbour's diagonal interpolation does not rewrite — and it
means the port's serial pass 3 is the faithful reading, not a simplification. It is also why
`harness_ieee.exe` is a valid parity target for that pass.

## 4. Determinism and threading

`cargo test --release --test thread_invariance`: **2 passed, 0 failed**, and the full suite passes
under `LX_THREADS=1` as well.

- `every_kernel_is_identical_serial_and_banded`: **1,048,800 RCD lanes** and five module
  configurations (RCD, PPG, RCD + 2-pass smoothing, RCD + local green equilibration, passthrough
  colour) identical between `LX_THREADS=1` and the pool over a 460×570 mosaic, with internal tile
  seams, a partial last tile, a near-black band and a clipped square; the banded run reproduces
  itself. 262,200 pixels reconstructed, so the comparison is not vacuous.
- `every_cfa_decision_uses_the_global_coordinate`: the strand is 92 and `92 % 2 == 0`, so
  `rowStart`/`colStart` are always even and a tile's Bayer parity is the global parity;
  `TILESIZE - 2*BORDER == TILEVALID`.

The invariant is structural, not incidental: a tile reads only the global input and writes only
its own interior, and neighbouring tiles meet exactly
(`rowStart + 112 - 10 == rowStart + 92 + 10`), so the vertical bands partition the written rows.
The port splits bands across `lx_par::threads()` with `std::thread::scope`; inside PPG, colour
smoothing and the green equilibration `lx-par` bands rows and every loop indexes the global row
and column.

One place the source is *not* deterministic, and the port deliberately is:
`PQ_Dir`, `P_CDiff_Hpf` and `Q_CDiff_Hpf` are allocated with `dt_alloc_align_float` and never
cleared (rcd.c:139-145), while step 4.1 reads one row above and below what step 4.0 wrote. On a
partial tile those lanes are outside what the tile filled, so the source's own answer there
depends on what the allocation happens to hold and on the OpenMP scheduler.
`VH_Dir` is `calloc`'d and re-cleared per partial tile (rcd.c:137, 167) — the source
acknowledging the same problem for that buffer. The port clears all three, which makes its answer
a function of the input alone. §3's `IEEE` column of 0 is the measurement that this costs nothing
on these fixtures: `harness_ieee.exe` is the same source *without* the clears and agrees with the
port bit for bit on all 35.

## 5. Timing

`cargo run --release --example bench`: M10-sized frame (5976×3984, 23.81 Mpx), synthetic mosaic of
that size (the corpus originals are not opened by automated work), one warmup then five timed runs
per configuration, four separate invocations.

| | p50 over four runs | min | Mpx/s at p50 |
|---|---:|---:|---:|
| `LX_THREADS=1` | 460.7 – 474.7 ms (median 462) | 454.8 ms | 50–52 |
| pool (32 logical CPUs) | **69.8 – 74.4 ms (median 71)** | 68.5 ms | 320–341 |

`cargo run --release --example split` breaks that down:

| | PPG ring | RCD tiles | total |
|---|---:|---:|---:|
| `LX_THREADS=1` | 27.2 ms | 435.8 ms | 463.0 ms |
| pool | **26.3 ms** | **44.8 ms** | 71.1 ms |
| speed-up | **1.03×** | **9.7×** | 6.5× |

The tiles scale; **PPG does not**. At `H = 3984` the ring is a hard 26 ms floor under every
full-resolution render (37 % of the pooled run). That is a property of the port, not of the
algorithm: pass 2 is banded through `lx-par`, but passes 1 and 3 are serial loops here. Pass 3
genuinely carries a row dependency: at a red/blue site it writes the *interpolated* opposite
colour into lane 0 or 2 (ppg.c:190-212), and the green sites two rows away read exactly that lane
(ppg.c:171-179). So an ascending serial order and a banded order see different inputs, and
darktable's own `DT_OMP_FOR` at ppg.c:138 is a race for those lanes. Banding it safely means
establishing which value the algorithm should see, which is a decision, not a mechanical split.
That is `docs/PORTING.md` step 3's business and is left undone here deliberately; it is the largest
single item in the timing gap, worth up to ~26 ms of the 71.

darktable 5.6.2 on the same image (`docs/BENCH` / `docs/bench/BASELINE.md`, Table B): OpenCL
**51/51 ms**, CPU **43/42 ms**, best **43 ms** (CPU — darktable's demosaic is faster on CPU than
on OpenCL there).

- Pool: **1.65× darktable's best** (71 vs 43 ms). Both are threaded figures; the port's deficit is
  the unbanded PPG ring above plus its scalar (no-SSE) interior.
- One thread: **10.7× darktable's best** in wall time. `BASELINE.md`'s 43 ms is a 24–27-thread figure
  against darktable's own CPU total, so per core the port is roughly `43 × 25 ÷ 462 ≈ 2.3 ×` ahead;
  that second number is an extrapolation and is marked as one.

Not a like-for-like comparison in one respect: the bench measures `rcd_demosaic` alone, while
darktable's 43 ms is the whole module including its tiling copies. Both include PPG's border pass,
which is a small fraction of RCD's work at this size.

## 6. What is not ported

Every one returns `Error::NotPorted`, never an approximation.

| not ported | why |
|---|---|
| capture sharpening (`capture.c`) | 1,145 lines plus the `dt_gaussian_fast_blur` machinery. **12 of the 25 unserved fixtures stop here**, because `cs_enabled` is on in the default parameter set, so `process` refuses at DM:723 rather than silently skipping the stage |
| `green_equilibration_favg` (basics.c:199-234) | 6 fixtures; its `gdouble` sums are reduced in `DT_OMP_FOR(reduction(+ : sum1, sum2))`, so the ratio carries the capture's thread order. `green_eq` FULL and BOTH refuse. LOCAL *is* ported and tested |
| dual demosaicing (`dual.c`) | 4 fixtures; needs its own VNG4 pass first |
| VNG4, VNG (`vng.c`) | 543 lines, a separate algorithm. Also the `<16`-pixel fallback (DM:672-674), which accounts for all 3 of its fixtures |
| approximate-zoom clip-and-zoom (`imageop_math.c`) | preview/thumbnail scaling; a scaled `roi_out` refuses |
| `clip_and_zoom_roi` for a scaled output | same |
| Scharr detail mask (`want_detail_mask`) | needs `develop/imageop_math.c`'s Scharr pass |
| four-colour Bayer `CAM_to_RGB` (DM:1447-1458) | needs the LCMS camera-profile path; the field is carried and zero, and `commit_params` reports `process_cl_ready = false` |
| `demosaic_box3` mask display | ported (`rcd::demosaic_box3`) but no fixture reaches it |
| OpenCL | the whole `process_cl` chain |

The 25 fixtures the port does not serve are exactly those whose committed method or options hit
one of the above: `demosaic-other-method-dispatch` 10 and `demosaic-history-migrations` 1 (capture
sharpening on by default), `rcd-optional-pipeline` 10 (6 `favg`, 3 dual, 1 capture sharpening),
`xtrans-passthrough-history` 1 (dual), `rcd-tile-thresholds` 3 (the `<16` fallback). The
remaining 35 are served and all 35 are bit-identical to the reference source.

## 7. Findings worth carrying forward

1. **The capture is reproducible with the shipped flags, but only by those flags.** §3's
   `ship!=cap` column is 0.45 % of lanes, so gcc 16.2 with `build.ninja`'s flags does land on the
   capture; source-order evaluation does not. A port cannot have both, so the parity target should
   be a reproducible build of the same source, with the capture as a second oracle that is exact
   on the sampled lanes. That is what `cref/` implements, and `IEEE = 0` is a stronger statement
   than any ULP tolerance would be.
2. **The `sample`/reconstruct split in the dossier is the right one.** Sampled channels are exact
   at tolerance 0 across 2.76 M lanes; that is where a CFA or scaling bug would show, and it does
   not. It is also the cheapest check to keep running.
3. **`cs_thrs` is image-dependent and cannot be replayed from a capture.** `reload_defaults` sets
   it from `_get_variance_threshold` (DM:1486), so a fixture's `params` block cannot supply it
   unless the case names it. Gate 1 takes it from the captured blob and says so.
4. **Two source-level hazards are recorded and deliberately diverged from**, both quantified: the
   uncleared half-density buffers (§4), and the outer ring's lane 3. PPG's pass 1 writes lanes 0–2
   only (ppg.c:44-55) and pass 2 sets `color[3] = 0.0f` explicitly (ppg.c:128), but pass 3 reads
   lane 3 back from the buffer for every pixel it visits (ppg.c:150) — so on the 3-pixel ring that
   pass 2 never fills, that lane is whatever the allocation held. The port clears the plane on
   entry. Both divergences are covered by the 0 in §3's `IEEE` column.
5. **`demosaic_ppg` does not terminate for `width <= 2 * margin`** when called with RCD's
   `margin = 10`: pass 3 jumps backwards at `i == margin`. darktable never reaches it because
   `process` substitutes VNG below 16 pixels; `cref/harness.c` shows it (the 15×209 capture
   hangs). The port guards the jump so its own loops are total, and the fixtures that exercise
   that geometry report `NotPorted` through the `<16` fallback.

## 8. Commands

From `ports/lx-op-demosaic-rcd` (with `~/.cargo/bin` on PATH):

```
cargo test --release --offline                     # 15 tests, pool
$env:LX_THREADS="1"; cargo test --release --offline   # the same 15, serial
cargo run --release --example bench                # §5 timing
cargo run --release --example split                # §5 PPG-versus-tiles breakdown
cargo run --release --example measure              # full residual table
```

Reference parity (needs MSYS2 UCRT64 gcc; `tests/` does not run these — the digests are committed):

```
bash cref/build.sh
cargo build --release --example dump
python cref/make_table.py     # rewrites tests/cref-ieee.json
python cref/parity.py         # 35 of 35 bit-identical
python cref/table.py          # §3 table
python cref/residuals.py      # ULP histograms
python cref/spread.py         # ship-vs-IEEE, the 18.2 % figure
python cref/overlap.py        # the difference sets against the capture
python cref/omp.py            # serial vs OpenMP PPG passes
python cref/sampled.py        # sampled-lane exactness per fixture
```

## P4-37 — the capture residual is the tile grid's phase, not compiler lowering

Status: **gate 2 now has an asserted capture test and it fails**, as P4-37 asked. The reason it
fails is not the one §3 gave, and that is this task's main finding.

### 1. §3's attribution is wrong: the shipped lowering is already ours

`cref/build_real_tu.cmd` compiles `build/lib/darktable/plugins/introspection_demosaic.c` — which
is `iop/demosaic.c` plus every `iop/demosaicing/*.c` — with the command `compile_commands.json`
records for it, verbatim, including `-fopenmp -mtune=generic -g -O3 -ffast-math
-fno-finite-math-only -fexpensive-optimizations -fvisibility=hidden`. The `.text` section of the
result is **byte identical** to the shipped object:

```
shipped  CMakeFiles/demosaic.dir/introspection_demosaic.c.obj   .text 233,600 B
ours     cref/real_tu.obj                                        .text 233,600 B
SHA-256 of the two .text sections                                identical
```

So `rcd_demosaic` in our hands is the shipped `rcd_demosaic`, instruction for instruction. There
is no remaining lowering to find: the `rcpps`-with-Newton sequences, the packed reductions and the
reassociated sums are all in the object we build from the same source with the same flags. §3's
conclusion that closing the gap "needs the compiler's lowering, not the source's" is backwards —
we already had the compiler's lowering, and it still differed from the capture by 55,062 lanes.

### 2. What the residual actually is: `rcd_demosaic` tiles from the buffer's origin

`rcd_demosaic` starts its grid at the origin of the buffer `process` hands it (rcd.c:154):

```
rowStart = tile_vertical * RCD_TILEVALID        RCD_TILEVALID = 92
```

with tile 0 taking `RCD_MARGIN = 9` on its outer side instead of `RCD_BORDER = 10`, and the last
tile clipped. A **capture is a 640x480 window cut from a render of the whole frame**, stored with
16 pixels of real neighbourhood around it. Replaying it on the standalone buffer puts the grid at
the window's corner, so both outer edges and every interior seam land somewhere else. Unless the
window's frame origin happens to be a multiple of 92 — and none of the nine camera windows is —
the reconstructed lanes move by up to thousands of ULP while the sampled lanes stay exact.

`cref/phaseshift.py` pads the buffer at the top-left by `origin % 92` and re-runs the same binary.
`cref/phaseshift_all.py` does that over the whole set, on unmodified sources with the shipped
flags:

```
fixture                                   grid at window origin   grid at frame origin   lanes
canon_r6__corpus-canon-r6                                  21                       0   1228800
leica_m10__corpus-leica-m10                                15                       0   1228800
nikon_d750__corpus-nikon-d750                              18                       0   1228800
nikon_d780__corpus-nikon-d780                              25                       0   1228800
nikon_d850__corpus-nikon-d850                              85                       0   1228800
nikon_z6_2__corpus-nikon-z6ii                              12                       0   1228800
nikon_z_5__corpus-nikon-z5                                 19                       0   1228800
nikon_z_9__corpus-nikon-z9                              50787                       0   1228800
nikon_z_f__corpus-nikon-zf                                 57                       0   1228800
TOTAL                                                   51039                       0  11059200
```

**Every lane of every windowed capture, exact, from the unmodified source with `build.ninja`'s
flags.** The 51,039 is 92.7 % of §3's 55,062. The remaining 4,023 are on the synthetic
whole-frame fixtures, where the buffer *is* the frame so no phase applies; those are the genuine
lowering residue (§6).

`cref/regions.py` locates the same thing from the other direction: at the window's phase the
differing lanes sit at the tile borders — the distance-to-written-edge histogram spikes at 9
(`int:9` 19,458, `marg:9` 12,534, `part:9` 1,521) — which is a geometry signature, not a rounding
one.

### 3. The port now has it, as `rcd::rcd_demosaic_at`

`rcd_demosaic_at(out, in, w, h, filters, scaler, origin_x, origin_y)` runs the same tile loop over
the input extended up to the next grid origin, then copies the window out. Both origins zero —
every full-frame render — is `rcd_demosaic` unchanged and costs nothing. Verified directly:
`examples/phase.rs` on `canon_r6` with the capture's buffer origin `(2412, 1578)` gives the same
buffer as pre-padding the input and running `harness_ieee.exe` on it, **0 of 1,376,256 lanes**.

`process` deliberately still calls `rcd_demosaic`, not `rcd_demosaic_at`. darktable hands the
module its *input ROI*, so the module's own grid does start at the ROI's corner; the frame origin
is a replay question, not the module's behaviour. Wiring the origin into `process` would be the
port bug, not the fix.

### 4. The gate, asserted at tolerance 0 — and failing

`tests/oracle_pixels.rs::reconstructed_lanes_match_the_capture` asserts every **reconstructed**
lane — each lane that is not the CFA site's own colour — against the capture at tolerance 0, using
`run_case_in_frame`, which replays each capture as a window of a whole-frame render:

```
gate 2: 2259724 of 8294400 reconstructed lanes differ over 9 fixtures (27.24 %),
        98.20 % of them within 4 ULP, max 200165 ULP
  canon_r6__corpus-canon-r6       233977/921600  max   2921 ulp
  leica_m10__corpus-leica-m10     251859/921600  max 200165 ulp
  nikon_z_9__corpus-nikon-z9      250025/921600  max  78394 ulp
```

The "matches our rebuild" test stays as the secondary check it is
(`every_served_fixture_matches_the_reference_source`, 35/35; `cref/parity.py` still prints
`bit-identical to the reference C source: 35 of 35`). No tolerance was loosened and no test was
deleted.

**This is a different quantity from §3's 19.96 %.** §3 measured all lanes over 35 fixtures; this
measures only reconstructed lanes over the 9 windowed captures. The port's arithmetic is
`-O3 -fno-fast-math` by design, and §3's own `IEEE` column shows that build is 2,259,724
reconstructed lanes from the capture at *either* tile phase — the phase moves the shipped build
and not the IEEE one, which is the cleanest statement of the split. §3 called this "the compiler's
lowering"; it is the difference between source-order evaluation and `-ffast-math`, i.e. two
different programs.

`cref/stack.py` stacks the candidate transcriptions on the IEEE build, with the phase corrected so
the two effects are not confounded:

```
build           flags     differ
none             ship          0     <- unmodified source, shipped flags, frame phase
none             ieee    2259724     <- the port
pq-body          ship          0     <- the packed reciprocal, transcribed as emitted
pq-body          ieee    2260136
vh-body          ship      12443
recip-both       ship     105977
hp-tree          ship     304036
```

The base build already scores 0 and every hand transcription on top of it is neutral or worse —
which is what "there is no lowering left to find" means in numbers. On the IEEE build every layer
is worth 0–2 %: the gap is a long tail of reassociated sums over ~44 statements, not the four
reciprocals §3 pointed at. `cref/probe/patch2.py` and `cref/probe/tree2.py` hold the two
transcriptions tried, and `cref/probe/assoc.py` recovers gcc's association per call site from
`-fdump-tree-optimized`.

So closing this gate needs the port's arithmetic to *become* `-ffast-math`'s, statement by
statement. That is not a transcription of four instructions but of roughly forty, each chosen per
call site, and `docs/PORTING.md` step 2 forbids inventing them. It is stated here rather than
guessed at, and it is the one thing this task could not finish.

### 5. Speed

`cargo run --release --example ppgcost` (new) found the dominant cost, and it was not arithmetic:
the whole-plane lane-3 clear. `demosaic_ppg` writes one `f32` every sixteen bytes over the entire
buffer, so it touches every cache line, and it ran serially:

```
LX_THREADS=1   lane-3 clear  39.9 ms   PPG(margin 10, RCD's call)  43.8 ms
LX_THREADS=0   lane-3 clear  37.5 ms   PPG(margin 10, RCD's call)  16.2 ms
```

It is now banded through `lx-par`. A store with no arithmetic and no interaction cannot change a
bit under any split, and the measured proof is that
`every_served_fixture_matches_the_reference_source` still reports 35/35 and `parity.py` still
`35 of 35` — the buffer is unchanged while PPG's ring drops from §5's 26.3 ms to **16.2–17.3 ms**.

```
                      P4-30            P4-37
pool p50            71 ms            64.1–66.0 ms
PPG ring (pool)     26.3 ms          16.2–17.3 ms
RCD tiles (pool)    44.8 ms          48.4–49.0 ms
pool, Mpx/s         320–341          360.8–373.6
```

Pooled total against darktable's best 43 ms: **1.49×**, from 1.65×. The remaining gap is unchanged
in kind and is now measured: `examples/split.rs` reports PPG 16.5 ms and RCD tiles 48.9 ms at
`LX_THREADS=0`, so the tiles are 75 % of the run and the ring 25 %.

What is still available, in order: the tiles are scalar, while the shipped object vectorises steps
1.2 and 4.1 four columns at a time (`rcpps` at `rcd_demosaic._omp_fn.0+0xc40` and `+0x1940`, both
`addps`/`maxps`-fed packed bodies with a `divss` tail); and PPG pass 3 is still serial for the
reason §5 gives. Neither is done here, and neither changes a bit if done as §1's object does it.

Single-thread figures were noisy on this machine across invocations (602–918 ms) and are not
quoted as a point. The pooled figures reproduced to within 1.9 ms over five invocations.

### 6. The 4,023 whole-frame lanes

On the synthetic fixtures the buffer *is* the frame, so the phase is not in question; the shipped
build still differs from the capture on them (max 8 ULP, `rcd-edges-and-fine-detail` and
`rcd-optional-pipeline` accounting for most). Those are the true residue: same source, same flags,
byte-identical `.text`, a different answer — which points at the one thing a `.text` comparison
cannot cover, the `DT_OMP_FOR` scheduling of PPG's passes under a different thread count. §3's
`cref/omp.py` measured that direction (68,789 lanes with `-fopenmp` against 55,062 serial) but
attributed all of it to the race. It is left open, at 4,023 of 12,203,770 lanes (0.03 %).

### 7. What changed

| file | change |
|---|---|
| `src/rcd.rs` | `rcd_demosaic_at` + `rcd_demosaic_tiled`; the tile loop is the same code, the new entry restores the grid phase. The doc comment carries the measurement. |
| `src/ppg.rs` | the lane-3 clear is banded; the comment explains why a pure store is safe to split and what it cost |
| `tests/oracle_pixels.rs` | `reconstructed_lanes_match_the_capture` (the asserted capture gate, failing), and `the_replay_is_process_with_the_frame_origin`, which pins that the replay equals `process` at origin zero and that these nine fixtures ask for nothing but plain RCD; `run_case_in_frame` / `run_case_with_origin` |
| `tests/common/mod.rs` | `Case::buffer_origin` |
| `examples/phase.rs` | one window of one capture, at a given origin |
| `examples/ppgcost.rs` | the lane-3 clear, PPG at RCD's margin, PPG at its own |
| `cref/harness_{omp,tile,probe,mxcsr}.c` | the four harness variants the measurements needed |
| `cref/{phaseshift,phaseshift_all,stack,versus,search,sweep,regions,phase,positional,map,where,lines,diff,stream}.py` | the measurements above |
| `cref/probe/{patch,patch2,tree,tree2,hp,assoc}.py` | the transcriptions tried, and the tree reader |
| `cref/build_real_tu.cmd`, `cref/real_flags.rsp` | the exact `build.ninja` command for the shipped translation unit |

Both thread modes: `cargo test --release` gives the same verdict with `LX_THREADS=1` and with the
pool — gate 1 9/9, gate 2 5/6 with the capture gate failing, thread invariance 2/2.

### 8. Commands added

```
python cref/phaseshift_all.py harness_ship.exe   # 0 of 11,059,200 with the frame phase
python cref/phaseshift_all.py harness_ieee.exe   # 2,259,724 at either phase
python cref/stack.py                             # the layer table in §4
python cref/versus.py <exe> [fixture...]         # any build against the capture
python cref/regions.py <exe>                     # residual by tile role
python cref/lines.py dll|exe:<bin> [fp]          # per-source-line instruction census
python cref/diff.py <bin>                        # the same, diffed against the DLL
python cref/stream.py <lo> <hi> [exe:<bin>]      # the emitted stream for a line range
cargo run --release --example phase -- in w h filters scaler out ox oy
cargo run --release --example ppgcost
```


## P4-39 — the two gate-2 assertions pin opposite arithmetics

Status: **not implemented, and the task as written cannot be completed as specified.** The stage
this task asks for is a transcription of `-ffast-math` into the port so that
`reconstructed_lanes_match_the_capture` reaches 0. Doing that would break the *other* gate-2
assertion, which is measured below. This section records the measurements and the reason; no
`src/` or `tests/` file was changed, no tolerance was loosened and no test was deleted.

### 1. The whole residual is RCD's arithmetic, not PPG's

`cref/harness_mix.c` compiles `ppg.c` and `rcd.c` at *different* fast-math settings in one
binary, so the two can be told apart. Both extremes reproduce their reference build exactly
(`cref/twoexe.py` against the same-flag harness: 0 lanes), which validates the harness:

| build | RCD | PPG | vs capture, frame phase |
|---|---|---|---:|
| `mix_ship_ship` | ship | ship | **0** |
| `mix_ship_ieee` | ship | IEEE | **0** |
| `mix_ieee_ship` | IEEE | ship | 2,259,724 |
| `mix_ieee_ieee` (= the port) | IEEE | IEEE | 2,259,724 |

PPG contributes exactly nothing to the residual. `cref/gatecost.py` states the same thing in
pixel terms — gate residual 2,259,724 = RCD 2,259,724 + PPG 0 — and it also corrects
`cref/regions.py`, whose row-divided classifier is wrong because RCD's tiles overlap by
`TILESIZE - TILEVALID = 20` rows, so a row can belong to two tiles.

### 2. Two flags carry it, and neither is the reciprocal

`cref/ablations.py` removes one `-ffast-math` member at a time from the shipped set:

| ablated | lanes differing from the shipped build |
|---|---:|
| (none) | 0 |
| `-fno-associative-math` | 3,215,161 |
| `-fno-reciprocal-math` | **0** |
| `-ffp-contract=off` | **0** |
| `-ffp-contract=fast` vs default | 0 |
| `-fno-signed-zeros` | 226,776 |
| `-fno-tree-slp-vectorize` | 1,842,348 |
| `-fno-tree-vectorize` | 1,904,442 |

So the four `rcpps`-with-Newton sequences §3 pointed at are *not* the mechanism — confirming
P4-37 — and FMA contraction is irrelevant. What matters is **reassociation** plus the
**SLP-vectorised reductions** in step 3.

### 3. The trees are recoverable, and uniform per statement

`cref/build_real_tu_dump.cmd` compiles the same translation unit that P4-37 proved byte-identical
to the shipped object, additionally dumping gcc's optimized GIMPLE. `cref/probe/atoms.py` and
`cref/probe/trees.py` resolve it. Two useful facts:

- All five seven-tap high passes (rcd.c:189, 205, 209, 274, 275) get **one** tree:
  `((a + d) - c) + ((g*6 - b) - ((e + f)*3))`, not the source's
  `(a - b - c + d) - 3*(e + f) + 6*g`.
- The four gradient sums of step 3 are the only `.REDUC_PLUS` in the function (four of them, all
  in one block), and each is a four-lane SLP vector of that pixel's magnitudes reduced
  `(l0 + l2) + (l1 + l3)` then `+ eps`. Crucially the **vector body and the scalar tail carry
  the same tree**, so each statement is one expression — a transcription needs no SIMD and no
  `unsafe`, only the parentheses.

`cref/probe/assocsearch.py`/`assocprobe.py` scored the candidates against the shipped build
rather than trusting the reading: applying those nine statements moved 2,595,605 → 2,507,982
lanes, i.e. about 3 %. The error compounds down the pipeline, so the remaining ~35 statements
have to be transcribed too before the residual is attributable.

### 4. Why it stops: the two assertions want different programs

`tests/oracle_pixels.rs` asserts two things at tolerance 0 over overlapping fixtures, against
**two different builds of the same source**:

- `every_served_fixture_matches_the_reference_source` (line 323) — a SHA-256 over the whole
  four-lane buffer at the ROI's corner, generated by `cref/make_table.py` from
  `harness_ieee.exe` (`-O3 -fno-fast-math`).
- `reconstructed_lanes_match_the_capture` (line 190) — the reconstructed lanes at the
  frame-phase grid, against darktable's shipped output, which P4-37 established is
  `harness_ship.exe` instruction for instruction (`-O3 -ffast-math`).

`cref/whicharith.py` measures which build each assertion accepts:

```
test 1 (digest): IEEE build reproduces it, shipped build does not: 33/35 fixtures
test 1 accepted by both builds:                                     2/35
test 2 (capture): shipped build matches, IEEE build does not:       9/9 windowed captures
test 2 accepted by both builds:                                     0/9
```

And the two builds differ on 2,650,437 lanes at *identical* geometry, so this is arithmetic and
not the tile phase. A port computes one arithmetic: transcribing `-ffast-math` to close test 2
makes test 1 fail on 33 of 35 fixtures by construction, because its oracle is the IEEE build.

This is the point P4-39 could not finish, and it is a decision rather than a transcription:

- **Either** the digest table is regenerated from the shipped build — the right target, since
  P4-37 §1 showed that build is reproducible and byte-identical to what ships — and then the
  transcription in §3 becomes worthwhile, both gates then agreeing;
- **or** the capture gate keeps a ULP tolerance / stops being asserted at 0, which §3 of P4-37
  deliberately refused to do;
- **or** the two gates stay as they are, in which case one of them must fail and the port should
  say so rather than converge on either.

`docs/PORTING.md` step 2 also still forbids inventing the lowering by hand, so the transcription
needs that decision first regardless.

### 5. Measurement tools added

| file | what it answers |
|---|---|
| `cref/harness_mix.c` | `ppg.c` and `rcd.c` at independent fast-math settings, to allocate the residual |
| `cref/twoexe.py` | any two harness builds lane for lane, with the grid at the frame phase, bucketed by writer |
| `cref/gatecost.py` | the capture gate's residual split into RCD's written range and PPG's ring |
| `cref/ablations.py` | which `-ffast-math` member is load-bearing |
| `cref/vectype.py` | SLP versus loop vectorisation |
| `cref/whicharith.py` | which build each of the two gate assertions accepts |
| `cref/census.py`, `cref/order.py`, `cref/listing.py` | per-line instruction census and execution order of the shipped object |
| `cref/build_real_tu_dump.cmd` | the shipped TU's exact command plus `-fdump-tree-optimized` |
| `cref/probe/atoms.py`, `trees.py` | the optimized GIMPLE resolved to trees over CFA taps |
| `cref/probe/assocsearch.py`, `assocprobe.py` | candidate associations scored against the shipped build |
| `cref/tracepatch.py`, `build_trace.py`, `harness_trace.c` | stage-by-stage tile-plane dumps for a future transcription |

```
python cref/whicharith.py     # §4, the reason this stops
python cref/ablations.py      # §2
python cref/vectype.py        # §2
python cref/gatecost.py       # §1
python cref/twoexe.py harness_ship.exe harness_ieee.exe
python cref/build_real_tu_dump.cmd && python cref/probe/trees.py --sqrf
```

## P4-42: the shipped object as the oracle, and 85% of the residual closed (DeepSeek; written up from its final report by Opus)

### What landed

**Phase A — the digest table is now the shipped object itself, and that part is decisive.**

I found a stronger oracle than the task contemplated. `cref/build_shipped.py` uses `objcopy --globalize-symbol` to make the shipped object's own `rcd_demosaic`/`demosaic_ppg` externally visible and links a driver against those exact bytes. `cref/probe/shipbytes.py` proves the identity function by function (not just whole-`.text`, as P4-37 §1 did):

| symbol | bytes | |
|---|---:|---|
| `rcd_demosaic._omp_fn.0` | 11,232 | identical to shipped |
| `rcd_demosaic` | 240 | identical |
| `demosaic_ppg._omp_fn.0` | 2,272 | identical |
| `demosaic_ppg` | 4,704 | identical |

The shipped object reproduces **0 of 12,167,930 lanes** across all 33 served fixtures at the frame phase — every lane exact, including the 4,023 that P4-37 §6 left open — and identically at `OMP_NUM_THREADS` 1, 2, 4 and 32. It needed one change: `dt_alloc_aligned` zeroes the tile scratch, because `rcd.c:139-145` never clears `PQ_Dir`/`P_CDiff_Hpf`/`Q_CDiff_Hpf` yet step 4.1 reads rows step 4.0 did not write (§4's hazard). That is recorded in the file. `tests/cref-ship.json` (33 entries) replaces `cref-ieee.json`, which I deleted; 16 `cref/*.py` scripts were retargeted; the gate's provenance is in its doc comment.

**Phase B — transcription is measured, not guessed, and 84.75 % of the residual is gone.**

New tooling: `forest.py` (relative-offset GIMPLE resolver), `shipbytes.py`, `score.py`, `whereat.py` + `examples/where.rs`, and five A/B harnesses that rewrite the port, score it, and restore. Every grouping below was *chosen by score*:

| statement | grouping | worse alternatives |
|---|---|---|
| five seven-tap passes | `((a3+b3)-b1)+((6a0-a1)-3(a2+b2))` | +130,873 / +230,484 / +5.18 M |
| step 2 low pass | far ring, near ring, centre | source order +1,342,965 |
| step 3 gradients | `.REDUC_PLUS` `(l0+l2)+(l1+l3)` | +139,682 / +123,615 |
| step 3/4.2 estimates, `quarter4`, `grad3_*` | hoisted `eps`, per-site pairing | 0 to +1,742 |

Capture gate: **2,259,724 → 344,666 of 8,294,400** (27.24 % → 4.16 %), 98.66 % within 4 ULP.

### Why it stops

The horizontal high pass (`rcd.c:205`) is **lane-dependent**. `-fdump-tree-optimized` shows the SLP body gets four *different* trees (`_949`, `_2411`, `_2359`, `_1933`) stored as one `vector(4) float` into `&bufferH`, and the peeled iterations four more (`_724`, `_769`, `_365`, `_805`). The vertical sites get one tree each. So a column's rounding depends on `(col-3) % 4` and **no single expression can reproduce the statement**. `hphab.py` measured it: any one tree applied uniformly is 5.48 M lanes *worse*. Since this feeds `VH_Dir`, which step 3 and step 4.3 both read, it explains exactly what `whereat.py` reports — a residual spread evenly over every writer and concentrated deep inside the tile interior.

That is a ~44-statement lane-indexed transcription, not roughly 44 statements.

### Speed

Unchanged in kind: pooled p50 **62.1–64.0 ms** (373–383 Mpx/s), single-thread 565–605 ms.

### Compliance

No tolerance loosened, no failing test deleted; `sampled_lanes_are_bit_exact`, the passthrough test, `the_replay_is_process_with_the_frame_origin` and thread invariance all pass in both thread modes. Gate 1 is 9/9. The digest gate is 0/33 bit-identical, 3.68 % of lanes off — both asserted at 0.

Given the blocker is structural rather than incremental, the next step is a decision, not more transcription: either implement the lane-keyed `hp7` (large, and it hard-codes one gcc's SLP decisions), or take the shipped-object oracle at a documented ULP tolerance for the reconstructed lanes.

### Opus decision (2026-12-15)
Implement the **lane-keyed** transcription: the horizontal high pass and its dependents get one tree per lane class `(col-3) % 4`, plus the peeled iterations, exactly as the optimized GIMPLE shows. It is deterministic and verifiable, so it stays bit-exact. A ULP tolerance is **not** taken (P4-43).

## P4-43: RCD, the lane-keyed transcription (DeepSeek)

**Status: both gate-2 assertions are at 0, in both thread modes, at tolerance 0.**

| assertion | P4-42 | first session | now |
|---|---:|---:|---:|
| `reconstructed_lanes_match_the_capture` (9 windowed captures, 8,294,400 lanes) | 2,259,724 | 145 | **0** |
| `every_served_fixture_matches_the_reference_source` (33 fixtures, SHA-256 each) | 0/33 exact | 0/33 exact | **33/33 exact** |
| digest residual at the frame phase (`cref/score.py --frame`, 12,203,770 lanes) | 149,314 | 43,826 | **0** |
| digest residual, frame phase (`cref/score.py --frame`, 12,203,770 lanes) | 149,314 | 43,826 | **0** |
| digest residual, window phase, `--methods 5` | 195,167 | 94,577 | 51,039 |

The 51,039 on the last row is **not a residual in the port**: it is the difference between the tile
grid's two possible phases, and `cref/shipped.exe` itself scores the same 51,039 when `score.py` drives
it the same way. The port's output buffer is byte-for-byte identical to the shipped object's on all 33
fixtures. `reconstructed_lanes_match_the_capture` measures the frame phase, which is what the module
actually did, and that is 0. See §10.

Every one of RCD's twelve stage planes is now bit-exact on every lane of all nine captures, and so is
PPG at both margins it is called with. `cref/stagetable.py`:

```
step                     differ      lanes        %
0     populate                0    3951360    0.00%
1.2   VH_Dir                  0    3407040    0.00%
2     low pass                0    1837080    0.00%
3     green at R/B            0    1703520    0.00%
4.0   P_CDiff_Hpf             0    1769670    0.00%
4.0   Q_CDiff_Hpf             0    1769670    0.00%
4.1   PQ_Dir                  0    1703520    0.00%
4.2   R at B                  0    1703520    0.00%
4.2   B at R                  0    1703520    0.00%
4.3   R (final)               0    3543120    0.00%
3+4.3 G (final)               0    3679200    0.00%
4.3   B (final)               0    3543120    0.00%
```

The method never changed: read gcc's tree off the shipped dump for each statement and each code shape
it emitted, transcribe it, and score the result. What the second session added is the recognition that
a statement can have **more trees than the loop it is written in has copies** - so the key is not
"body versus tail" but "which of these N emitted shapes took this cell".

---

### 1. The first session: `rcpps`, and the arrangement of its Newton step

P4-42 stopped because the residual would not move for any regrouping. It would not, because the
remaining difference was not a different *sum*: it was a different *division*.

`objdump -d cref/real_tu.obj` shows the shipped `rcd_demosaic._omp_fn.0` dividing two ways, and
`objdump --dwarf=decodedline` maps the first reciprocal sequence to **rcd.c:215**, step 1.2's ratio:

```
181a4: rcpps  xmm2,xmm0      r = rcpss(d)
181a7: mulps  xmm0,xmm2      s = d*r
181ad: addps  xmm3,xmm2      t = r + r            (2r, as its own rounding)
181b0: mulps  xmm0,xmm2      u = s*r
181b6: subps  xmm2,xmm3      v = t - u            (2r - (d*r)*r)
181b9: mulps  xmm1,xmm2      a * v
```

with `divss` in the scalar tails. So the source's `a / b` is a *lane-dependent* operation in the
shipped build, exactly like `rcd.c:205`'s high pass: the vectorised body evaluates it as a 12-bit
estimate refined once, the scalar tail as a true division.

**The arrangement is the whole thing.** `2r - (d*r)*r` and `r*(2 - d*r)` are equal in real
arithmetic and different in floats, and `cref/probe/q41nr.c` measures all four on the shipped build's
own bit-exact planes:

| step 4.1 `PQ_Dir`, `canon_r6` | lanes differing of 5,408 |
|---|---:|
| true division | 2232 |
| `rcpss` + `r*(2 - d*r)` | 828 |
| `rcpss` + `2r - (d*r)*r` (the object's sequence) | **0** |
| `(d*r)*r`-form with an *exact* reciprocal instead of `rcpss` | 1928 |

The last row is the control: the arrangement alone is not enough and neither is the estimate alone;
it is the pair. Applied to the port's two call sites, measured one at a time (`cref/cands4.py`,
baseline 97,616): `vh` alone −39,212, `pq` alone −13,007. With both, and then with the arrangement
corrected to the object's, the capture gate went 97,616 → 44,771 → **145**.

`rcpss` is an SSE instruction, so the port needs a model of it (`#![forbid(unsafe_code)]`):

- `cref/probe/rcptable.c` reads the instruction's table out of the CPU and proves
  `rcpss(x) == RCP[mantissa(x) >> 12] * 2^-e(x)` over **every normal input: 0 mismatches of
  1,040,384**.
- Every entry has exponent field 126, so for a **positive normal** `x` the function is one table
  read and a shift: `MANT[mantissa >> 12] | ((253 - e) << 23)`, branch-free. That is
  `crate::rcp_table::rcpss_pos`, which both call sites use.
- `python cref/gen_rcp.py` generates `src/rcp_table.rs` from the extracted table.

That left 145 lanes and 43,826 on the digest gate.

### 2. Step 2's low pass has three shapes, and one of them regroups

The first session's §7 predicted step 2 would need "another lane-dependent operation" and suspected
cross-lane sharing. That was right in kind and wrong in detail. `cref/probe/forest.py --raw --bb
111..121` resolves step 2 into **four** code shapes, and three of them agree:

```text
bb 112  4-lane SLP body, 4 columns per iteration
bb 121  the scalar loop it falls back to (also bb 120's alias-failure path)
bb 116  the epilogue's second pair of columns

    near = (c[+w1]   + c[-w1]  ) + (c[+1]    + c[-1]  )
    far  = (c[-w1+1] + c[-w1-1]) + (c[+w1+1] + c[+w1-1])
    lpf  = ((far * 0.25) + (near * 0.5)) + c[0]

bb 115  the epilogue's FIRST pair of columns - the only shape that differs

    near = (c[+w1] + c[-w1]) + (c[-1] + c[+1])
    far  = (c[-w1-1] + c[+w1-1]) + (c[+w1+1] + c[-w1+1])   <- paired by column, not by row
    lpf  = ((near * 0.5) + c[0]) + (far * 0.25)             <- the centre folded in early
```

`cref/probe/lpfshapes.py` measures that over the shipped planes: a full tile's 54 loop cells are
`k` 0..51 reproduced by the body's tree and `k` 52..53 by `bb 115`'s alone. So exactly two cells of a
tile take the other tree, and the split is a function of `tile_cols` and the row's CFA parity:

```
n     = tileCols - 5 - (FC&1)
cells = (n >> 1) + 1
body  = 4 * (n >> 3)              <- bb 112
```

`src/rcd.rs`'s `lpf_body` / `lpf_epilogue` / `lpf_epilogue_cells` are that transcription. It took the
capture gate from 145 to **0** and the digest gate's frame phase from 43,826 to 43,681 (and its window
phase from 94,577 to 94,720 - the window phase is a different population and moved the other way; see
§10).

The cursor arithmetic is resolved, not guessed: `bb 111` hoists the body's five tap cursors to
`_2507 + {1, -111, +1, -109, +115}` floats where `_2507 = row*112 + (FC&1)` is two floats before the
row's first column, and `bb 115` hoists the epilogue's to `_2107 + {1, -111, +113, 1, -109, +115}`
with `_2107 = (row*56 + body_lanes)*2 + (FC&1)`. Each load is a `vector(2)` at a contiguous base, so
the deinterleaving `VEC_PERM_EXPR <a, b, {0,2}>`/`{1,3}` selects the even or the odd float of each
pair - which is what `cref/probe/epiaddr.py` prints, tap by tap.

### 3. RCD is exact; the rest of the digest residual was PPG

With step 2 fixed, `cref/probe/partile.py` showed all twelve RCD planes exact on every tile of the
nine captures, partial ones included - and the digest gate still off. `cref/probe/pixmap.py`
classifies each differing lane as inside some tile's written range (`rcd`, so RCD wrote it) or outside
(`ppg`, so PPG's result survives), and every remaining lane was `ppg`.

`cref/probe/ppgab.py` then compared PPG alone against the shipped object at the margin the *history's
PPG choice* uses (`100000`) and found it already exact - so the residual had to be the other margin,
`RCD_BORDER = 10`, which is what `rcd.c:126` calls PPG with on the RCD path. That needed a new pair of
drivers (`cref/build_ppgonly.py` → `cref/ppg_shipped.exe`, and `examples/ppgonly.rs`), because
`cref/shipped.exe <..> 0` hard-codes the harness's own margin. It found 12,506 differing lanes on
`canon_r6` over the whole buffer, of which **1,796** were outside RCD's written range - i.e. the lanes
where PPG's answer actually survives into the module's output; the rest hold values RCD overwrote.

Two statements were wrong, both in PPG:

**PPG pass 3 (the red/blue interpolation at red, blue and green sites)** - found at
`demosaic_ppg._omp_fn.1` in the dump:

```text
bb 37, 38 (green sites)     _278 = (nt[k] + nb[k]) + 2c ;  _308 = nt[1] + nb[1]
                            _172 = _278 - _308 ;           color = _172 * 0.5
bb 26, 27 (red/blue sites)  _292 = (ntl[k] + nbr[k]) + 2c ; _312 = ntl[1] + nbr[1]
                            guess1 = _292 - _312
bb 25  _277 = |ntl[1] - c| + |nbr[1] - c|    (hoisted, shared by bb 26 and bb 31)
bb 26  diff1 = |ntl[k] - nbr[k]| + _277
```

The source's `a + b + 2c - a1 - b1` is left-associative (ppg.c:171-177, 193-206) and gcc folds the
last two subtractions into one; the source's `|a-b| + |a1-c| + |b1-c|` becomes
`|a-b| + (|a1-c| + |b1-c|)`. `src/ppg.rs`'s `ppg_guess` and `ppg_diff` are that transcription.
`cref/parity.py`'s total lanes off went **215,269 → 32,853** (and 2 of 33 fixtures fully exact).

**PPG pass 2 (the green estimate at red and blue sites)** - and this one is the session's real lesson.

`cref/probe/ppgforest.py` and the dump's control flow show that `demosaic_ppg._omp_fn.0` contains
**two complete copies of pass 2's outer loop**, split by `bb 5`'s test `j_36 < height - border`:

```text
bb 21..31   rows j < height - border, the ones that can still reach the i == border jump
            _164 = pym + pyM ; _124 = pc + _164 ; _125 = _124 * 2
            _223 = pym2 + pyM2 ; guessy = _125 - _223     <- row taps inside, centre outside

bb 13..19   rows j >= height - border, which cannot
            _287 = pym + pc ; _288 = pyM + _287 ; _289 = _288 * 2
            _219 = pyM2 + pym2 ; guessy = _289 - _219     <- centre inside, upper tap outside
```

I first keyed this on the column jump (`raw_tail`), which is the wrong axis - the jump is *inside*
each copy. Measured by `cref/probe/ppgring.py` on `canon_r6` at margin 10, that reduced 12,506 → 1,325
and then stalled. Keying on the **row** took it to 0. The tell was `cref/probe/ppgrow.py`, which prints
the residual's row histogram against the split line: two clusters, `rows 10..12` and `rows 499..501`,
i.e. exactly the two regions on either side of the `bb 5` test. With it, `canon_r6` went to **1 lane**
off, and the digest gate to 32 of 33 fixtures - the last lane was RCD again.

### 4. The last lane: step 4.1's `Q_Stat` is lane-keyed too

One lane, `row 159 col 662 lane 0`, inside the right-edge tile of a 672-wide capture - the same
28-column partial tile that step 2's epilogue had exposed. `cref/probe/partile.py` on that tile showed
`PQ_Dir` differing while `P_CDiff_Hpf` and `Q_CDiff_Hpf` were exact, which isolates the statement.

Step 4.1 is emitted in three shapes (`bb 82`, `bb 86`, `bb 88`) and `Q_Stat` - not `P_Stat` - differs
between them. With `q[+1] = Q_CDiff_Hpf[indx3+1]`, `q[0] = Q_CDiff_Hpf[indx2]`, `q[-1] =
Q_CDiff_Hpf[indx4]`:

```text
bb 82  4-lane SLP body  Q_Stat = (q[+1] + q[0]) + q[-1]
bb 86  2-lane epilogue  Q_Stat = q[+1] + (q[-1] + q[0])
bb 88  scalar tail      Q_Stat = (q[-1] + q[0]) + q[+1]      <- same value as bb 86
```

`P_Stat` is the same value in all three (addition commutes exactly), so only `Q_Stat` needs an arm.
The split is `4 * (cells >> 2)` with `cells = ((tileCols - start - 5) >> 1) + 1`: a full 112-wide
tile is 52 cells, all body; a 28-wide one is 10 cells, of which the last two are the epilogue's.
`src/rcd.rs`'s `q_stat_body` / `q_stat_epilogue` / `q_stat_body_cells` are that transcription, and
with it the digest gate is **33 of 33** bit-identical.

### 5. The result, measured

`cref/gates.py` runs both gate populations with the transcription and with `div_rcp` reverted, in one
session, so the delta is measured rather than inferred:

```
  with rcpss         capture gate        0   digest/frame (0, 12203770)  digest/window (51039, ...)
  div (P4-42 state)  capture gate    97495   digest/frame (105512, ...)   digest/window (151596, ...)
```

(`digest/window` is phase, not arithmetic - see §10.) The `div` row is a *control*: it is the state
P4-42 left, with the `rcpss` transcription removed and everything else from this session still in, so
the row above is caused by the transcription rather than by a stale build. Both rows are from one
uninterrupted run - `gates.py` rebuilds `dump.exe` between its measurements, so a run that is
interrupted or interleaved with another build reports the same numbers twice.

Full suite, both thread modes:

```
LX_THREADS=default   6 passed (oracle_pixels), 9 passed (oracle), 2 passed (thread_invariance)
LX_THREADS=1         6 passed (oracle_pixels), 9 passed (oracle), 2 passed (thread_invariance)
```

with the assertions printing:

```
gate 2: 0 of 8294400 reconstructed lanes differ from the capture over 9 fixtures (0.00 %), max 0 ULP
gate 2: 33/33 served fixtures bit identical to the shipped object, tolerance 0
gate 2: 2764800 sampled lanes bit exact over 9 image captures at tolerance 0
gate 2: 2 passthrough captures exact in all four lanes
gate 2: 9 windowed captures are plain RCD with every optional stage off
```

No tolerance was taken anywhere, and no test was deleted or weakened.

### 6. Speed

`cargo run --release --example bench`, 5976x3984, three consecutive runs:

```
LX_THREADS=1  RCD 23.81 Mpx: p50 791.1 / 800.3 / 837.0 ms, min 715.7 / 686.0 / 734.9 ms
LX_THREADS=0  RCD 23.81 Mpx: p50  82.0 /  81.6 /  81.1 ms, min  81.1 /  81.1 /  80.4 ms
```

**Nothing this session added costs anything measurable.** That claim is measured rather than argued:
`cref/lanecost.py` replaces each of the three new lane-keyed arms with the body's tree used everywhere -
the cheapest code that could possibly implement those statements - and alternates the two builds, two
rounds each:

```
as written                82.0, 82.7 ms
step 2 epilogue -> body   84.4, 81.8 ms   delta  +0.8
step 4.1 Q_Stat -> body   82.6, 81.9 ms   delta  -0.1
PPG guessy -> body        81.9, 82.1 ms   delta  -0.3
```

All three deltas are inside the run-to-run spread and one is negative, i.e. the branches are invisible
against the memory traffic of the loops they sit in. The `+0.8` is one outlier out of two readings
(84.4 and 81.8), not a trend.

The absolute figure is 81-82 ms pooled, which is the same number P4-43's first session recorded
(`rcpss` 82.9/81.9, `div` 77.2/76.3) on this machine - so this session moved the speed neither way, and
the ~5.6 ms the `rcpss` model costs was already paid.

**The 64 ms target is not met on this machine, and was not before this session either.** The only
comparable measurement is an A/B inside one session, and `div` - which is *not* what the shipped build
does - scores 77.2/76.3 ms here. So no arithmetic-correct variant of this port reaches 64 ms at this
frame size in this environment. Absolute figures are not comparable across sessions at all: P4-42 read
66.8 ms for code that reads 77 ms here. What is recorded instead of a workaround is the A/B above: the
transcription costs 0 ms, and the remaining gap to the target is in the code as inherited.

### 7. What the measurement ruled out on the way

Every regrouping and phase the GIMPLE offers was scored, and the ones that did not survive are worth
recording so they are not tried again:

| candidate | score |
|---|---:|
| `VH_Dir = V/(H+V)`, `PQ_Dir = P/(Q+P)` (the dumps' denominator order) | +0 |
| `P_Stat = P4 + (P2 + P3)` (all three step-4.1 blocks agree) | +0 |
| `Q_Stat = (Q4 + Q2) + Q3+1` / `(Q3+1 + Q4) + Q2` (bb 88 / bb 90) | +2,164 / +2,447 |
| step 3, 4.2, 4.3 estimate denominators | +0 each |
| `H_Stat` left-nested, last 2/4/6/8/12/16 columns | +0/+0/+35/+62/+360/+678 |
| lane phase x lane order, 20 configurations (`hsweep.py`) | current map is the minimum |
| `rcpss` in the body only, `divss` in the tail, boundary 0/+1/+2/+4 (`cands8.py`) | +15 / +43 / +157 / +824 |
| `divss` in the body, `rcpss` in the tail | +39,829 |
| two Newton steps instead of one | +4,942 |
| step 2: all 54 ring-pairing x outer-grouping x scale-order combinations (`solve2c.c`) | best is the port's own |
| the `rcpss` estimate at any other division site (`cands9.py`, baseline 145) | step 3 `N_Est` +698,033, `S_Est` +702,020, `W_Est` +664,967, `E_Est` +665,364, `V/H_Est` +1,974,754, step 4.2 +260,991, step 4.3 +243,383 |

Two controls confirm the harness rebuilds what it scores: reverting step 1.2's `V_Stat` to the
source's left-associative order scores **+8,059**, and exchanging `hp7`'s two top-level addends
(exact in IEEE) scores **+0**.

The flag ablations in `cref/q41flags.py` are what pointed at `rcpps`: on a *standalone* build of step
4.1, `-O3 -ffast-math` with `build.ninja`'s flags, `-fno-reciprocal-math`, `-fno-associative-math`,
`-fno-signed-zeros`, `-fno-tree-slp-vectorize` and plain `-O2` **all give the same 2232** on
`canon_r6`. The reciprocal appears only in the shipped translation unit, where the loop is inlined
into `rcd_demosaic._omp_fn.0` and SLP-vectorised with its surroundings - so the sequence had to be
read off the object, not off a rebuild.

One earlier reading in the first session was wrong, and is recorded so it is not repeated: a first run
of `cref/probe/q41.c` reported `0 of 5408` on all nine captures. That was a **stale trace directory**,
which `q41flags.py` caught by ablating flags and getting an identical count for every set - a perfect
match could not have produced that. Every number above comes from a directory created for that run.

A second false reading belongs to the second session: `cref/probe/pqdiff.py` compares the two builds'
*stage planes*, and it reported `p[indx4+1]` as `0.0` in the port against a value in the shipped
build on the right-edge tile. That is the trace oracle, not the shipped object: `cref/trace_ship.exe`
does not zero `P_CDiff_Hpf`/`Q_CDiff_Hpf` for a partial tile, while `cref/shipped.exe` does (see
`cref/build_shipped.py`'s note). So the trace oracle is only valid for full tiles - which is exactly
the restriction `cref/stages.py` already applied, and which `cref/probe/partile.py` removed without
noticing it had. The real attribution came from `cref/probe/pixmap.py`, which compares the *output*
buffer against `cref/shipped.exe`, and from `cref/probe/ppgring.py`, which drives `demosaic_ppg`
through a driver that takes the margin as an argument.

### 8. The method, stated as a rule

Four of this task's five statements needed the same thing, and it is worth writing down because the
first attempt at each was wrong in the same way:

1. `rcd.c:205`, the horizontal high pass: four trees for the SLP body's lanes, four for the peeled
   tail (P4-42).
2. `rcd.c:215` and `rcd.c:284`, the two ratio statements: `rcpps` + Newton in the vector body,
   `divss` in the tail - a *different operation*, not a different tree.
3. `rcd.c:221-231`, step 2: three shapes, one of which (`bb 115`) regroups, covering exactly two
   columns per tile.
4. `rcd.c:284`, step 4.1's `Q_Stat`: three shapes, one statement inside them regroups, covering at
   most two cells per tile.
5. PPG's `guessy`: **two copies of the whole loop**, split by a row test, each regrouped differently.

So: enumerate the code shapes gcc emitted for the statement (`cref/probe/forest.py` for RCD,
`cref/probe/ppgforest.py` for PPG, and `--raw` at the block level for the control flow), transcribe
one expression per shape, and derive the shape boundary from the dump's own trip counts and guards -
never from the source's loop structure, which is what gcc rearranged. Then score: a shape that the
boundary formula selects wrongly shows up immediately as a residual concentrated on a tile edge or a
row band, not spread out.

### 9. Files

| file | what it is |
|---|---|
| `src/rcp_table.rs` | generated by `cref/gen_rcp.py`: the `rcpss` table (proved exact against the hardware), `rcpss_pos`, the general `rcpss`, and `newton` in the object's arrangement |
| `src/rcd.rs` | `div_rcp` and its call sites; the lane-keyed `hp7_h`, `lpf_body`/`lpf_epilogue`, `q_stat_body`/`q_stat_epilogue` and their boundary functions; `Sink`/`NoTrace`/`TraceDump` and `trace_one_tile` |
| `src/ppg.rs` | `ppg_guess`/`ppg_diff` (pass 3's trees) and the row-keyed `guessy` (pass 2's two copies) |
| `src/lib.rs` | `mod rcp_table;` |
| `examples/trace.rs` | writes the same twelve planes `cref/tracepatch.py` dumps |
| `examples/ppgonly.rs` | `demosaic_ppg` alone at any margin, to score PPG's ring |
| `cref/gen_rcp.py` | builds `src/rcp_table.rs`; fails if the table's shape changes |
| `cref/probe/rcptable.c` | extracts the table from the CPU, proves the identity over 1,040,384 inputs |
| `cref/probe/q41nr.c` | the decisive table: the four Newton arrangements, one of which is exact |
| `cref/probe/forest.py` | RCD's GIMPLE, resolved to taps per block |
| `cref/probe/ppgforest.py` | PPG's named intermediates, copy by copy |
| `cref/probe/lpfshapes.py`, `lpfmap.py`, `epiaddr.py` | step 2's three shapes, per loop cell, and the epilogue's cursor arithmetic |
| `cref/probe/ppgrow.py`, `ppgring.py`, `ppgab.py` | which rows PPG's residual sits on, and PPG alone at either margin |
| `cref/probe/partile.py` | the per-stage diff for *any* tile, partial ones included |
| `cref/probe/pixmap.py` | the output diff, attributed to RCD's written range or PPG's ring |
| `cref/build_ppgonly.py` | a driver for the shipped `demosaic_ppg` at any margin |
| `cref/stages.py`, `cref/stagetable.py` | the per-stage table of this section |
| `cref/stageulp.py`, `cref/resmap.py` | ULP distribution, and the residual's row/column map |
| `cref/gates.py`, `cref/rcpcost.py`, `cref/lanecost.py` | the gate counts and the two speed A/Bs |
| `cref/ab1.py`, `cref/abdigest.py`, `cref/cands0.py`..`cands9.py` | score a candidate edit by either gate |
| `cref/tracecheck.py`, `cref/tracecheck2.py` | the instrumented build answers exactly as `shipped.exe` |

```
python cref/gates.py                        # both gate populations, with and without the transcription
python cref/stagetable.py                   # the per-stage table above
python cref/parity.py                       # the digest gate outside the harness, per fixture
python cref/gen_rcp.py                      # regenerate src/rcp_table.rs
python cref/build_shipped.py                # rebuild cref/shipped.exe from the shipped object
python cref/build_ppgonly.py                # rebuild cref/ppg_shipped.exe (margin is an argument)
python cref/probe/forest.py --raw --bb 115  # step 2's epilogue as GIMPLE
python cref/probe/lpfshapes.py <fixture> 0 0
python cref/probe/partile.py <fixture>      # per stage, every tile
python cref/probe/pixmap.py <fixture>       # the output diff, attributed
python cref/lanecost.py                     # what the lane-keyed arms cost
python cref/rcpcost.py                      # what the rcpss model costs
```

### 10. What the two gates assert, and why they differ in population

`reconstructed_lanes_match_the_capture` compares every non-CFA lane of each 640x480 window against the
capture, with the tile grid at the **frame's** phase (`run_case_in_frame`). That is what the module
did: RCD anchors its grid at the origin of the buffer it was handed, which for a real render is the
frame.

`every_served_fixture_matches_the_reference_source` compares the whole four-lane buffer, SHA-256 per
fixture, against the **shipped object** fed the same buffer at the same phase - which for a windowed
capture is the window's own corner, because that is what a driver handed the window can do. Both are
tolerance 0 and both are now satisfied, but they are not the same assertion, and the second is the
stronger one: it covers all four lanes and every fixture, including the 24 synthetic whole-frame ones
the capture gate skips.

The port reproduces `cref/shipped.exe` **byte for byte on all 33 fixtures** - measured directly, by
running both and comparing the buffers, as well as by the gate's digests. `cref/score.py` reports
51,039 lanes at the window phase for both builds and 0 at the frame phase (`--frame`), and those
51,039 are the phase difference, not a transcription residual: P4-37 §2 measured the same number for
the *unmodified C sources* built with `build.ninja`'s flags (`cref/phaseshift_all.py`).

One trap in that tool, worth recording because it briefly looked like a port defect: `cref/score.py`
without `--methods` scores **every** fixture in `cref/served.txt`, including the three that commit to a
passthrough method. `cref/shipped.exe` has no passthrough symbol to call - `process` inlines them - so
it answers those with whatever `rcd_demosaic` does instead, and the totals become meaningless (68,959
against the port's 51,039). Adding `--methods 5` restricts both to the fixtures the shipped object can
actually serve, and the two agree exactly: **51,039 / 12,167,930** each.

## P4-51 CPU � in progress

Reviewing DeepSeek's partial CPU optimization. The GPU twin is out of scope. I will record benchmark, parity, and thread-mode results here as the CPU work proceeds.
### P4-51 CPU progress (Codex, 2026-12-15)

**Status: parity green; speed target not yet met.** This section covers only the CPU portion of P4-51.
The GPU twin is out of scope here.

Reviewed and retained the partial CPU work in `ports/lx-op-demosaic-rcd`: the horizontal high-pass is
processed in four-column groups with constant lane classes; RCD scratch is reused per worker across
bands; bands are dynamically claimed to avoid the fixed-chunk underutilization on the hybrid CPU;
and PPG pass 3 uses the banded pool. These scheduling and reuse changes preserve disjoint output
rows and bit-identical thread behavior.

Added `src/sse_rcp.rs`, a narrow SSE intrinsic module. On x86 it checks SSE support and verifies all
254 x 2048 positive-normal exponent/mantissa table bins against `rcp_table::rcpss_pos` once per
process. `div_rcp` uses the hardware reciprocal estimate only after that proof; all other targets
and any mismatch use the table. Unsafe code is allowed only for this module; the crate denies it
elsewhere.

**Gates:** `cargo test --release --offline` passed with `LX_THREADS=1` and with `LX_THREADS` unset.
Gate 2 remains tolerance 0: all six pixel oracle tests passed in both modes, including reference
source hashes, reconstructed capture lanes, and sampled lanes. Thread invariance also passed in both
runs.

**Timing:** `cargo run --release --offline --example bench` reported 68.4 ms pooled p50 (67.3 ms
minimum) and 865.2 ms single-thread p50 (786.7 ms minimum) on the synthetic 5976x3984 workload.
The prior pre-intrinsic run was 67.7 ms pooled and 778.2 ms single-thread p50. These timings do not
meet the task's <=43 ms CPU target; the SSE change proved parity but did not demonstrate a speedup.
Further CPU profiling/optimization is required before P4-51 CPU can be marked complete.

A pool-width sweep of the tile-only `poolbench` also missed the target: among 4, 8, 12, 16, 20,
24, 28, 32, 40 and 44 workers, 28 was fastest at 62.9 ms for the tile region (66.4 ms including
the PPG ring); 24 workers measured 65.2 ms for tiles. The default full-call benchmark is therefore
not just dominated by PPG or a poor choice of pool width. The remaining gap is in the tile kernel.

## P4-58: RCD tile kernel in SSE

Implemented and verified at tolerance 0. The scalar kernel is the reference and fallback.
The SSE path handles the tile stages, including sample population and RGB writeback.
The port keeps its scalar cleanup for incomplete groups and the lane-keyed epilogues.

The same-session scalar baseline was 70.5 ms pooled p50 (65.6 ms minimum) and 814.6 ms
single-thread p50. The shipped object at `17e30..17f46` runs four distinct trees and packs them
with `unpcklps` / `movlhps`. The new kernel evaluates those trees across columns. GIMPLE bb 112
supplies the low-pass deinterleave masks, bb 82 and 127 the ratio bodies, and bb 101, 72, 74, 65
and 67 the interpolation trees. The packed Newton step follows `181a4..181b9`.

The previous SSE check compared against a positive-normal shortcut that omitted underflow for
exponent fields 253 and 254. The table now returns zero in those bins, in agreement with
`cref/probe/rcptable.c`, so the Intel backend passes the exhaustive packed check. The scalar
fallback remains table-driven. The first packed build passed the every-lane scalar comparison
and ran in 42.8 ms pooled p50.

Both release runs of `cargo test --release --offline` passed with `LX_THREADS=1` and with the
variable unset. The two gate-2 assertions reported 0 of 8,294,400 reconstructed lanes off
(maximum 0 ULP) and exact SHA-256 digests on 33 of 33 served fixtures. Thread invariance passed
on 1,048,800 output lanes. The new SIMD/scalar test compares the horizontal high-pass body,
all 12 stage planes and every output lane over 368 synthetic tile cases. It covers all four
Bayer phases and last-tile widths from 21 through 112. The test ran serially and on pool workers.

The tracepatch harness compared 30,314,340 lanes across full tiles of all nine windowed captures
in each environment. Each of the 12 planes had zero mismatches.

```
plane             LX_THREADS=1    default
cfa                          0          0
VH_Dir                       0          0
low pass                     0          0
green at R/B                 0          0
P_CDiff_Hpf                  0          0
Q_CDiff_Hpf                  0          0
PQ_Dir                       0          0
red at blue                  0          0
blue at red                  0          0
final red                    0          0
final green                  0          0
final blue                   0          0
```

The final build measured **40.5, 38.4 and 38.2 ms pooled p50** (39.3, 36.7 and 37.0 ms minima)
at 5976x3984, meeting the 43 ms target in all three runs. Single-thread p50 was 498.1, 479.1 and
481.9 ms. These are Windows x86-64 timings from the existing `bench` example, using its warmup
and five timed iterations per mode.
