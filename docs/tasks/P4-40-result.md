# P4-40 result: flip, crop and gamma ported faithfully (DeepSeek)

Status: **all three crates ported, every gate green at tolerance 0 in both thread modes.** No git, no GUI,
edits only in `ports/lx-op-flip`, `ports/lx-op-crop`, `ports/lx-op-gamma` and this file. The fixtures under
`ports/fixtures/{flip,crop,gamma}/` were read and are unchanged.

Crates: `ports/lx-op-flip` (25 tests), `ports/lx-op-crop` (35), `ports/lx-op-gamma` (28). Each has its three
gates plus a thread-invariance test and a timing test. `cargo clippy --release --all-targets` is clean on all
three.

## Gate pass counts, per module

### flip (`ports/lx-op-flip`, 25 tests)

| gate | what it drives | cases | result |
|---|---|---:|---|
| 1 | EXIF decode, `commit_params` AUTO vs explicit, `legacy_params` v1→v2, the history reader's repair | 10 EXIF codes, 90 commit probes, 209 migrations (110 live-dev + 99 preset-path), 33 direct rejections, 16 repair rows | **all pass, 0 residual** |
| 2 | `modify_roi_out` / `modify_roi_in` (inclusive four-corner inverse), `distort_transform` / `distort_backtransform` | 288 forward + 288 inverse ROI probes; 320 point probes (20 empty, 60 finite across the 500-point threshold, 240 specials) | **all pass, 0 residual** |
| 3 | `process` / `distort_mask` (the integer permutation) | 40 orientation cases (1728 RGBA lanes + 432 mask lanes), 56 tile cases (82 912 lanes), 56 CPU/GPU twins | **all pass, 0 residual** |
| — | thread invariance | 4 818 440 lanes: 8 orientations × (517×233 RGBA + mask), plus both point maps below and above the 500-point threshold | identical serial vs banded |
| — | timing | full-resolution 5976×3984, 8 orientations | see below |

The round-trip census is 40 080 lanes over 40 pairs with **0 differing**: `w - x` loses no low bits on the
captured coordinates, which the port reproduces rather than assumes.

### crop (`ports/lx-op-crop`, 35 tests)

| gate | what it drives | cases | result |
|---|---|---:|---|
| 1 | params/piece layout, `reload_defaults` usercrop map, `commit_params`, `_reduce_aligners`, `legacy_params` v1→v2 vs v2→v3 | 2 reload, 150 commit, 18 aligner, 648 framework-chain rows (624 scored), 432 direct rejections, 5 repair unit cases | **624/624 scored rows pass**; 24 rows unscored, see the note below |
| 2 | `modify_roi_out` (with the export/thumbnail aligner branch), `modify_roi_in`, the point maps and the offset they read | 144 sequence probes (144 roi_in + 576 point calls), 153 ratio rows, 144 offsets | **all pass, 0 residual** |
| 3 | `process` / `distort_mask` as `dt_iop_copy_image_roi`, three branches | 3 copy cases (428 RGBA lanes + 107 mask lanes), 3 tile cases (36 872 lanes) | **all pass, 0 residual**, and each case takes the branch the capture names |
| — | thread invariance | 3 600 000 lanes: three copy branches at 641×479 + both point maps | identical serial vs banded |
| — | timing | full resolution, 5976×3984 → 4482×2988 | see below |

**The 24 unscored rows, and why they are a property of the capture and not of the port.** The plan's
`image_contexts` includes `none`, which installs no geometry; the v2→v3 repair then reads whatever image the
harness happens to hold. `none` repeats once per version pass with a *different* image underneath, so the same
input box records **two different outputs** for v1 and v2: 6 of the 12 (box, sign) pairs disagree across the
two passes while each pass is internally consistent (`the_none_context_rows_record_no_geometry` measures
exactly that). No single `(p_width, p_height, orientation)` reproduces all 36 rows - a sweep over 2 000–12 000
× six plausible heights found none. Every row that *names* its geometry is scored and matches bit for bit,
including all four signed/orientation arms, both `safe`/`unsafe` geometries, all six box shapes and the
portrait `cw`-recomputing arm that the dossier flags as an oddity of the source.

### gamma (`ports/lx-op-gamma`, 28 tests)

| gate | what it drives | cases | result |
|---|---|---:|---|
| 1 | params, the framework's history decisions, `_conf_get_float` on the mask mix | 6 history rows, 8-byte params, 27 dispatch rows | **all pass, 0 residual** |
| 2 | the dispatch: which of the four branches a flag word takes, and the input-cache invalidation | 27 flag/preference combinations + 4 boundary cases | **all pass**; invalidation tracks "any nonzero flag" exactly (24/27 rows) |
| 3 | bytes | 19 value rows, 765 lattice rows, 972 overlay rows, 288 selector rows + 57 hue-sector steps, 36 guard cases (**31 936 bytes** in all) | **all pass, every byte equal** |
| — | thread invariance | 10 455 060 bytes: 1023×511 × five dispatch cases | identical serial vs banded |
| — | timing | full resolution, six branches | see below |

Gamma has **no ROI callback, no geometry and no point map**, so gate 2 is the dispatch. That is asserted as
such: `the_module_has_no_roi_callback_and_no_point_maps` reads the crate's own source and fails if a geometry
callback ever appears.

The quantizer is the interesting one. `roundf` is *not* `(x + 0.5) as u8`: the shipped build inlines
rounding by adding `0x3effffff` - the f32 predecessor of one half - to the magnitude and truncating toward
zero. The 765-row lattice pins two separate details. Doing that addition in **double** with the same constant
moves **256 of the 765 rows** by one byte, because `f32 + f32` can round a sum up into the next integer where
the exact sum cannot. Using **`+ 0.5f`** instead of the constant moves the one row whose scaled product is
`0x3effffff` itself: 0.49999997 + 0.5 rounds to exactly 1.0. The transcribed form moves none, and `quantize`
also reproduces the 19 value rows including NaN→0, ±Inf→255/0 and the signed zero. A double-precision
"round half away from zero" also happens to agree on all 765 rows, so the lattice alone does not separate it
from the shipped form; the disassembly is what does, and the shipped form is what the port implements.

## Residuals

None on any asserted case. Three measured non-parities are recorded rather than asserted away:

1. **flip CPU vs OpenCL: 36 of 56 twins agree, 20 differ.** The difference is entirely on the four swapping
   orientations in the tile captures; the port has no device path and the capture records the delta per row.
   `the_opencl_half_is_the_same_permutation_on_the_faces_it_shares` states the split.
2. **flip tiles vs the full frame: 21 of 40 CPU tiles are bitwise equal**, and the port reproduces the verdict
   per tile because the source reflects within `roi_in`, not the frame. That is the `TILING_FULL_ROI`
   property P4-34 measured; it is not a defect.
3. **crop's 24 `none`-context migration rows**: described above, unscored with the reason recorded.

## Timing (pooled and single-threaded, full resolution)

Machine as `docs/bench/BASELINE.md`: i9-13900K. **Median of five** per mode, which is what the three
`tests/timing.rs` harnesses print. **`BASELINE.md` table B has no row for flip, crop or gamma** - it covers
exposure, sharpen, colorbalancergb, colorequal, sigmoid, colorin, demosaic, highlights and channelmixerrgb -
so there is no darktable "best" figure to divide by and every gap below is **n/m**. The numbers are printed by
the crate so they are reproducible rather than quoted.

**Read the single-threaded column as a range, not a point.** This machine was busy (repeated `cargo`
invocations from this task itself), and a full-res 380 MB copy is bimodal: repeated runs of the same case moved
by up to 2.4× (crop's row branch: 30.3, 34.7, 35.5, 38.1, 39.5 ms across six runs; gamma's bytes arm: 120.9,
128.3, 131.4, 139.0, 149.0, 162.7 ms across six). The pooled column was stable to ±5 % throughout, so the
ratios below are the least reliable part of each row. The figures quoted are the medians of the final run for
each crate.

### flip, 5976×3984 RGBA (ms)

| orientation | 1 thread | pool | ratio |
|---|---:|---:|---:|
| 0 (identity, memcpy) | 28.7 | 22.9 | 1.25 |
| 1 (flip Y) | 62.8 | 15.0 | 4.19 |
| 2 (flip X) | 69.9 | 18.4 | 3.79 |
| 3 (180°) | 72.1 | 18.0 | 4.01 |
| 4 (transpose) | 235.0 | 22.9 | 10.27 |
| 5 (rotate CW 90°) | 236.1 | 21.5 | 10.99 |
| 6 (rotate CCW 90°) | 278.9 | 21.4 | 13.04 |
| 7 (transverse) | 243.1 | 21.2 | 11.48 |

The identity arm is one `copy_from_slice` and is pure bandwidth; an earlier run of the same case measured 34.3
/ 36.6 and another 39.0 / 30.3, so its ratio sits around 1. The transposing orientations cost 3.4–4× the
row-reflecting ones single-threaded because one output row is one input *column* - a whole-row stride per
pixel - and the pool recovers 10–13× there against 3.8–4.2× on the row cases. The pooled column is flat at
21–23 ms for every orientation except identity, which is the memory bus, not the arithmetic.

### crop, 5976×3984 → 4482×2988 (ms)

| branch | 1 thread | pool | ratio |
|---|---:|---:|---:|
| row crop (the usual case) | 30.3 | 8.8 | 3.47 |
| identity 5976×3984 | 62.8 | 15.1 | 4.16 |

The row crop moves 56 % of the frame's bytes and beats the identity case's whole-frame copy, because the
identity path is a larger transfer and nothing else: both are banded row copies. The pool helps both about
equally (3.5–4.2×), which is the signature of a bandwidth-bound kernel.

### gamma, 5976×3984 → BGR bytes (ms)

| branch | 1 thread | pool | ratio |
|---|---:|---:|---:|
| bytes (`_copy_output`) | 131.4 | 10.7 | 12.23 |
| mask (`_mask_display`) | 540.5 | 30.7 | 17.61 |
| channel monochrome | 484.3 | 28.9 | 16.76 |
| channel false colour (Lab b) | 1265.2 | 63.5 | 19.91 |
| channel HSL hue | 1162.3 | 63.8 | 18.22 |
| channel Jz hue | 3450.1 | 172.5 | 20.00 |

The overlay branches are dominated by `powf` in the sRGB transfer (one per constructed colour) and, for the Jz
hue, by two `powf` per pixel in the inverse JzAzBz transform. Two changes were made after the first timing run
and are argued below. Measured under the **same best-of-3 harness** before and after, so the comparison is
like-for-like, they took the bytes arm from 177.8 to 120.9 ms, mask from 971.4 to 422.8 and monochrome from
913.1 to 397.2 single-threaded, with no byte of the corpus moving. The table above is the later median-of-5
run, which is systematically higher than a best-of-3 on this loaded machine; do not read the two sets as one
series.

## Deviations from a literal transcription, and why they are not approximations

1. **gamma binds `fmaxf`/`fminf` to Rust's `f32::max`/`min`.** These are the same IEEE 754-2019 operations
   (ordered; the non-NaN operand wins a single NaN), and being `#[inline]` they let LLVM vectorise the
   quantizer where the UCRT symbols forced a call per lane. The whole byte corpus - including all 765 lattice
   rows, which are exactly where a different `fmaxf` or `min` would show - is byte-identical either way.
   `powf`, `cosf`, `sinf` and `floorf` **stay** on the UCRT imports, because the transfer's last bit depends on
   them.
2. **gamma hoists the transfer for the two replicated overlays.** `_channel_display_monochrome` and
   `_mask_display` both call `_write_pixel` with `{gray, gray, gray}`, so the source evaluates the same `powf`
   three times on one input. `write_pixel_gray` evaluates it once. A pure function of one value hoisted is
   bit-identical by construction, and it is 2.3× on those two branches.
3. **flip and crop refuse a short buffer** instead of reading past it (`Error::BufferTooSmall`), where the source
   would. Nothing in the capture reaches that, and the alternative is undefined behaviour. gamma refuses a
   5-channel buffer the same way, which is what the harness itself did (`input buffer too small`).

No tolerance was loosened and no test was deleted. The only assertions that changed during development were
my own transcription errors (an EXIF table order, an aligner cutoff, a zero-width repair arm), each corrected
against the fixture rather than the fixture against the code.

## Not ported, and reported as such

- **flip:** the OpenCL kernel (`FLIP:372-400`, `data/kernels/basic.cl:2930-2964`). It maps the same
  permutation one packed float4 at a time with both a padded-work-item guard and a destination check; the CPU
  permutation is the specification for it. The GUI (`do_rotate`, `_flip_h`, `_flip_v`, `init_presets`,
  `_crop_callback`, `gui_init`) writes params rather than pixels.
- **crop:** the OpenCL path (`CROP:602-613`), which is a local origin-to-origin image copy with **no padding
  kernel** - so it cannot serve the zero-fill branch at all and the CPU copy is the specification for both. The
  GUI (`_commit_box`, `_set_max_clip`, `gui_focus`, the guides and the dragging) writes params.
- **gamma:** nothing on the CPU path. The device-side LUT quantization belongs to LUMINEXIS's own display twin
  (`luminexis/crates/lx-pipe/src/gpu/display_ref.rs`), which the dossier keeps separate precisely because its
  matrix, 4097-entry grid and packing differ; `colorout` is P4-41. Masks and blending at the pipe level are
  outside all three modules.
- **Across all three:** multi-instance pipes, a real scheduler's tile phase, and the `dylib`/GUI harness. The
  captures are the modules' own rectangles and flag words.
