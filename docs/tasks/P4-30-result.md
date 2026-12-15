# P4-30 — demosaic-rcd, faithful Rust port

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
