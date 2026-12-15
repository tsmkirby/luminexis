# P4-25 result — highlights: faithful Rust port, opposed mode first

Status: **opposed, linear opposed and clip are ported and exact on every claim the capture set
can support at tolerance 0.** Segmentation, guided laplacian, inpaint and LCh are **not ported**
and are reported as `Error::NotPorted`, never approximated. The structural limit the task
anticipated was hit and is written up in §5: the whole-image chrominance is not observable from a
window capture, `dev->chroma` is not in the fixture, and the two channel ratios are not
identifiable from one colour's lanes. Gate 2's reconstruction is therefore an *asserted* gate for
the Leica M10 - the one image whose chroma state the fixture set records - and a *measured,
unscored* report for the other two images that clip anything.

No git command that writes was run (only read-only `git status` to confirm the change set). Edits
are `ports/lx-op-highlights/` (new) and this file. Rust 1.100.1, cargo 1.100.1, 32 logical CPUs.

## 1. What was built

`ports/lx-op-highlights`, 3,135 lines including tests, no dependencies beyond `lx-par` and
`serde_json` in dev.

| file | lines | contents |
|---|---:|---|
| `src/lib.rs` | 990 | params/committed-data layout, `legacy_params`, `commit_params`, ROI helpers, `tiling_callback`, CFA helpers, `process` dispatcher, processed-maximum side effects |
| `src/opposed.rs` | 949 | `_process_opposed`, `_process_linear_opposed`, clipped mask, dilation, chrominance reduction, the opposed cache |
| `src/clip.rs` | 136 | `process_clip`, four-lane and mosaic branches |
| `tests/oracle.rs` | 134 | gate 1 |
| `tests/oracle_pixels.rs` | 492 | gate 2 |
| `tests/thread_invariance.rs` | 201 | thread invariance |
| `tests/common/mod.rs` | 233 | fixture loader and `Case` |

Order followed the task: opposed (the default), then clip, then the rest. The remaining modes were
not started; §6 gives the reason and the evidence for it.

`#![forbid(unsafe_code)]`; every arithmetic step stays scalar `f32` in source order.

## 2. Source correspondence

Each function cites the source line range it reproduces, and the port keeps the source's
*observable* quirks rather than tidying them:

- `_calc_refavg`'s exclusive upper bounds are `min(size-1, position+2)`, so the last row and
  column of the ROI never enter a reference window. `refavg_never_samples_the_last_row_or_column_as_a_neighbour`
  pins that at both the ROI edge and mid-frame.
- `clip * highlights_clip_magics[mode]` is applied against **`icoeffs`** (WB gains), not against
  `processed_maximum`; the two coincide in the captures only because `reload_defaults` copied
  them, and the dossier's clip-multiplier table plus `opposed.c:225-236` settle it.
- The chrominance gate is `cnts[c] > 100.0`, strictly. `chrominance_gate_is_strictly_greater_than_a_hundred`
  drives a 24x24 and a 36x36 window (under the gate, chrominance stays exactly zero) and a
  48x48 (over it, chrominance is non-zero).
- `_mask_dilated`'s explicit offset list is reproduced entry for entry, including that
  `|dr| = 3` reaches only `|dc| <= 2`. `dilated_mask_reaches_three_cells_and_no_further`
  enumerates the list.
- `process_clip`'s filterless branch clips `roi_out` and never reads `roi_in`, and clips lane 3
  on the CPU even though the CL kernel preserves it (`four_lane_branch_clips_every_lane_including_alpha`).
- The mosaic CLIP threshold divides by the late ratio while opposed multiplies by it - opposite
  directions from one flag. Both are pinned separately.
- `legacy_params` v1/v2/v3 land the old `strength` in the new `clip` slot through the prefix
  `memcpy`; the port reads the packed offsets and reproduces each branch's *result*. v1 forces
  `clip = 1`; v2 and v3 do not, and v3 additionally loses its own `clip` field entirely
  (`legacy_v2_keeps_the_prefix_strength_in_the_clip_slot`,
  `legacy_v3_takes_clip_from_the_old_strength_and_keeps_noise`).
- `dt_hash` is Bernstein v2 (`hash*33 ^ byte`), so the two-byte fold is `1*33 ^ 2 = 35`, not the
  three-term expansion a naive reading suggests. `opposed_hash_folds_clip_and_the_late_flag`
  pins the real value.
- A four-colour CFA word makes `fcol` return 3, which the source then uses to index three-element
  arrays in `mbuff[color]` and `croot_refavg[color]` - out of bounds. `commit_params` forces CLIP
  on a 4-Bayer image (HL:1027-1029), so the pipeline never reaches opposed with such a word, and
  `0xb4` fixtures are data for the CLIP path. The port keeps four-lane accumulators and drops the
  fourth plane, which is what a three-plane mask can represent; this is documented in place.

## 3. Gate 1 — committed data, tolerance 0

All 77 fixtures that carry `commit_data_hex` are compared field by field: 12 params fields, the
48-byte blob, and `process_cl_ready`. **77/77 exact.** The 78th JSON is the Z8 `decode_status`
probe, which has no committed data by construction.

The recorded `process_cl_ready` is a second, independent check on `commit_params`' mode forcing:
every `mode 4` (SEGMENTS) capture stores `false` and every other mode `true`, which is the
`INPAINT || SEGMENTS || opplinear` rule at HL:1037-1038. A separate test also proves the 48-byte
blob round-trips through the port's own `Params` layout for all 77.

## 4. Gate 2 — pixels

### 4.1 Synthetic captures: whole window, tolerance 0

15 fixtures are bit-identical over their whole window through the real dispatcher.

The other 53 commit a mode the port does not serve (LCh, INPAINT, LAPLACIAN, SEGMENTS). **Those
fixtures contain no clipping at all** - every mosaic sample stays below its threshold, so the
capture's own output *is* the input. The test asserts that fact lane by lane instead of skipping:
if an unported mode ever became live on that data, the assertion would fail and the gap would be
visible rather than silent. This is the single most important finding for scoping: the fixture
set does not exercise the unported algorithms, so porting them would have been unverifiable work.

### 4.2 Image captures: copied lanes and dispatch class, tolerance 0

Every unclipped lane of all 9 image windows is **bit identical** in the port's own cold-cache run -
no seeding involved, since a copied lane never consults the chrominance. The dispatch class is
identical too once the pipeline's chrominance is seeded (§5.1). Three fixtures clip anything at
all (Leica M10 472 lanes, Nikon D750 437, Nikon Z 9 88); the other six clip nothing and are
whole-window exact. Seven lanes sit on the `max` boundary (6 D750, 1 Z 9), where the reference and
the sample differ by less than the measured chrominance spread; those are counted separately
rather than scored, because the `max` genuinely can go either way there.

### 4.3 The Leica M10 reconstruction, asserted at a measured 4 ULP

The Leica M10 is the only image whose chroma state the fixture set records (§5.2). Under the
recorded `D65/as_shot = (1.1483549, 1, 0.8888868)`:

| claim | result |
|---|---|
| implied chrominance is one constant per colour | **9.5e-7 spread over 468 lanes** on a value of 6.975e-2 |
| the same, with unit ratios | 3.5e-3 spread - 3,700x worse |
| port vs oracle reconstructed values, pipeline chrominance seeded | **347 exact, 121 differ, worst 4 ULP** |
| port vs oracle, dispatch class | 0 mismatches |

The 9.5e-7 spread is the measurement that proves the reference arithmetic: a 3x3 `f32` sum, the
ratio applied *before* the division by the count, three cube roots, the opposing average and the
cube. Getting any of those wrong would not leave one constant. The direction of the ratio matters
too: a diagnostic run of the same 468 lanes with unit ratios spreads by 3.52e-3, 3,700 times
wider, so opposed *multiplies* by `D65/as_shot` rather than dividing by it. The opposite direction
is pinned independently for CLIP, which does divide (`mosaic_branch_selects_the_site_threshold_and_zeroes_out_of_bounds`
uses `as_shot/d65` and asserts the resulting thresholds).

The 4 ULP residual is the capture's precision, not the port's. The captured build linked
`cbrtf` from `api-ms-win-crt-math` and was compiled `-O3 -ffast-math -fopenmp`; the last two bits
of three cube roots, an average and a cube are not recoverable. `RECONSTRUCTION_ULPS` is therefore
8, and the measured 4 is inside it.

## 5. The structural mismatch

Three facts, all foreseeable from the dossier's hazard list, together fatal to a naive window
replay. This is the "structural mismatch" the task says to stop and write up after two honest
attempts; both attempts are recorded in §5.1 and the measurements that closed them in §5.3.

### 5.1 The chrominance is a whole-image reduction

`_process_opposed` reduces one chrominance per colour over coarse `roi_in->width / 3` planes
(opposed.c:265-336) and `modify_roi_in` hands it the full scale-1 mosaic (HL:355-388). The
captures store a 640x480 window plus a 16-pixel skirt, so replaying the reduction over the window
computes a different number:

| fixture | pipeline chrominance (from the law) | port's window-only chrominance |
|---|---|---|
| Leica M10 | green 0.069751 | green -0.001804 |
| Nikon D750 | green 0.026598, blue -0.046109 | green -0.004745, blue -0.188712 |
| Nikon Z 9 | green -0.017932 | green -0.008287 |

(The D750's red chrominance is listed only in the window column: no red lane of that capture is
reconstructed, so the law says nothing about it.)

**Attempt 1** ran the full reduction over the stored window and compared pixels at tolerance 0.
It failed with 468 mismatches on the Leica, all reconstructed lanes, all off by a near-constant -
the signature of a wrong chrominance rather than wrong per-lane arithmetic. That is the reading
that led to §5.1's table.

**Attempt 2** derived the pipeline's chrominance from the oracle (`out - reference`, one constant
per colour) and found it to be constant to 1e-6 on the Leica. That converted the problem from
"unknown constant" to "known constant, unknown inputs", which is what gate 2 now exploits.

The port itself is unchanged by this: it computes what the source computes. What changes is what
the *test* may claim. Gate 2 seeds the cache with the pipeline's value - the state a warm
full-pipe render is already in (opposed.c:251-261) - and then asserts copied lanes, dispatch class
and, for the Leica, the values themselves.

### 5.2 `dev->chroma` is not in the fixture

`highlights` fixtures record the input descriptor, WB coefficients, CFA, levels and crops. They do
not record `dev->chroma.late_correction`, `D65coeffs` or `as_shot`, all of which the reference
multiplies by (opposed.c:239-243). The temperature module probes the same images and does record
them, so `tests/common/mod.rs::chroma_for` reads the value from there rather than inventing one.
That covers Canon R6, Leica M10 and Nikon Z 6II; the other six images have no probe and the port
takes identity ratios, which is why their measured spread is large and their reconstruction is
reported but not scored.

### 5.3 The reference ratios are not identifiable from one colour's lanes

The remaining honest limitation, stated with what was measured rather than assumed.

The reconstruction law is `out = max(in, (0.5*(cbrt(r_a*m_a) + cbrt(r_b*m_b)))^3 + chroma)`,
and only the *other* two colours enter a colour's reference. Four things were tried on the Nikon
D750 and Z 9, in order:

1. **Unit ratios (late correction off).** Spread of the implied chrominance: D750 green 2.4e-2,
   Z 9 green 4.0e-2 - two to three orders of magnitude above the Leica's 9.5e-7.
2. **Saturation excluded.** `_calc_refavg` averages the raw neighbours, clipped ones included,
   so inside a region where a reference colour is itself clipped the reference is pinned by the
   clipping rather than by the scene. The gate counts 152 such lanes on the D750 and 7 on the Z 9;
   the Leica has none. Dropping them leaves 144 D750 lanes whose implied chrominance still spreads
   by **1.8e-2** and 51 Z 9 lanes that still spread by **3.8e-2** - so saturation contributes but
   does not explain the spread.
3. **Least-squares fit of the ratio pair.** For a fixed chroma the problem is linear in
   `cbrt(r_a)` and `cbrt(r_b)`, so the fit is exact for a given chroma and the outer search is one
   dimensional - it is the best possible fit, not a weak one. Residuals on the saturation-free
   lanes: **1.0e-2** on the Leica, **2.7e-2** on the D750, **2.6e-2** on the Z 9. The Leica is the
   decisive case: its ratios *are* known to the fixture set (1.1484 and 0.8889) and the fit still
   leaves a 1.0e-2 residual, i.e. the fit cannot recover ratios that are already known to it. The
   design is degenerate - the neighbouring R and B means of one colour's lanes are nearly
   collinear, so the fit trades one ratio against the other - so the fit is the wrong instrument
   here rather than evidence about the port.
4. **Every ratio the fixture set does contain, tried on all three images.** The Leica's own ratio
   is uniquely right for the Leica (9.5e-7, against 5.1e-4 for the Z 6II's and 6.5e-4 for the
   Canon's - a 500x separation), which is what makes the late-correction path verifiable there at
   all. On the D750 and Z 9 no candidate beats the others by more than a factor of two (D750:
   identity 1.56e-2, Leica 2.0e-2, Z6II 2.4e-2, Canon 2.4e-2; Z 9: identity 1.55e-2, Leica
   1.18e-2, Z6II 1.10e-2, Canon 1.13e-2), so those images' ratios are simply absent from the
   fixture set and cannot be recovered from it.

The conclusion is that the D750 and Z 9 captures do not determine the reconstruction law, so the
test reports their spread and fit residual and does not score them. The Leica M10 is determinate
only because its ratios are recorded in the fixture set - and there the same arithmetic gives
9.5e-7, which is the evidence that the reference code is right. Two capture changes would make all
nine images scoreable: record `dev->chroma` in the highlights JSON, and store a full-frame or
larger window so the whole-image chrominance is observable.

## 6. Modes not ported

SEGMENTS (segbased.c 758 lines + segmentation.c 664), LAPLACIAN (laplacian.c 916), INPAINT
(inpaint.c 287) and LCh (lch.c 270) are unimplemented. `process` returns
`Error::NotPorted(<source file>)` for each, and `process` never falls back to a cheaper mode.

Why they were not attempted: §4.1 shows the fixture set holds **zero** clipped pixel for any of
them. A port would be tested only by unit tests written against my own reading of 2,900 lines of
morphology, flood fill, wavelets and directional sweeps - with no oracle to contradict me, which is
exactly the failure mode `docs/PORTING.md`'s three gates exist to prevent. The right next step is
a capture that clips: `highlights-fixtures.json`'s `segments-candidate-and-recovery` already
specifies a coloured-clipping grid, but `rawplan`'s synthetic builder produces a ramp at 0.18-0.30
for every recipe, so the clipping never materialises. Fixing the builder is a capture task.

Also not ported, and reported the same way:

- `_provide_raster_mask` (HL:463-524) needs `dt_gaussian_fast_blur`; no fixture requests a raster.
- `process_visualize` (HL:759-813) is a GUI diagnostic.
- The linear-RAW internal downscaler: `process_linear_opposed` is served only at matched scale.
- `distort_mask`'s scale-change resample (HL:332-336).
- OpenCL: the bridge was built `--disable-opencl` (P4-15), so every fixture is CPU.

## 7. Multithreading

Four kernels use `lx-par` bands: the opposed output pass, the coarse mask build, the mask
dilation, and the chrominance reduction - plus CLIP's output pass and both stages of the
linear-RAW path. Every CFA or site decision takes the ROI-relative `(row, col)`, never a
band-local one.

The reduction is the interesting one. The source sums with `DT_OMP_FOR(reduction(+ : sums, cnts))`,
whose tree shape follows the thread count, so darktable's own chrominance is thread dependent.
The port instead partitions the rows into `REDUCTION_BANDS = 32` bands, accumulates each band
row-major, and folds the bands in ascending order - the OpenCL path's structure. The partition is
a function of the geometry alone, so the result cannot move with the pool width.

`thread_invariance` runs the real kernels on a 1447x509 mosaic with a clipped band that forces
18,216 reconstructed lanes, and compares `LX_THREADS=1` against the default pool:

| kernel | lanes compared | differences |
|---|---:|---:|
| opposed | 736,523 | **0** |
| clip | 736,523 | **0** |
| linear opposed | 964,004 | **0** |

The chrominance matches bit for bit between the two modes, and the banded run reproduces itself.
`every_cfa_decision_uses_the_global_coordinate` additionally states the invariant directly: the
pattern is a pure function of the ROI-relative coordinate, so a row and the same row offset by the
two-row cycle agree, and a band boundary at row 256 changes nothing.

## 8. Commands

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
Remove-Item Env:LX_THREADS -ErrorAction SilentlyContinue
cargo test --release --manifest-path ports/lx-op-highlights/Cargo.toml -- --nocapture
$env:LX_THREADS = '1'
cargo test --release --manifest-path ports/lx-op-highlights/Cargo.toml -- --nocapture
Remove-Item Env:LX_THREADS
```

All four runs end in `test result: ok`, with identical verdicts:

| suite | default pool | `LX_THREADS=1` |
|---|---|---|
| lib | 24 passed | 24 passed |
| `oracle` (gate 1) | 2 passed | 2 passed |
| `oracle_pixels` (gate 2) | 2 passed | 2 passed |
| `thread_invariance` | 2 passed | 2 passed |
| doc-tests | 0 | 0 |

`cargo clippy --all-targets` reports no warnings.

## 9. Fixture-set gaps this work recorded

1. **No synthetic fixture clips.** Every mode's synthetic case is a 0.18-0.30 ramp, so the
   recovery algorithms have no pixels to recover. This is why 53 of 68 synthetic fixtures are
   inert copies and why the unported modes are unverifiable.
2. **No image fixture records `dev->chroma`.** The late-correction flag and both ratio vectors
   are absent, so opposed's reference cannot be evaluated from the highlights fixture alone.
   Of the nine image captures only three clip anything at all, and only the Leica M10 among those
   three has a temperature probe recording its ratios - so gate 2 can assert the reconstruction
   for **one of the three that matter**. Recording `dev->chroma` in the highlights JSON would
   make it three of three.
3. **`highlights-legacy-prefix` has no fixture.** P4-15 recorded it as not captured (the bridge
   cannot drive `legacy_params` on a packed old blob). `legacy_params` is therefore covered by
   unit tests only, built from the offsets in the source.
4. **`input.width/height` is the full frame, not the stored window.** The stored buffer is
   `window + 2 * in_margin`. A reader that trusts `input.width` sizes the plane wrong by 8x; the
   port's tests derive the geometry from `window` and `in_margin` and assert the file length.
5. **The four-lane linear-RAW capture is stored 4 floats per pixel but the module writes
   consecutive floats**, because the harness hands `process` a `4 * pixels` buffer and the source
   branches on `filters`, not on the channel count. The fixture's `input.channels` is 4 and
   `input.filters` is `0xb4`, so the mosaic branch runs over the first `w*h` floats.
