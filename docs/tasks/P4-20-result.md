# P4-20 result — rawprepare and temperature CPU ports

Status: implementation drafted; **oracle parity is not verified**. The task sandbox cannot run Cargo, and the task explicitly assigns execution to DeepSeek. Tolerance remains 0 in the included comparisons; no tolerance was relaxed.

## Changes

- Added `ports/lx-op-rawprepare`: parameter and committed-data models, per-site black/white normalization for uint16 and float input, CFA phase helpers for Bayer and X-Trans, gain-map metadata acceptance, and CPU bilinear gain-map sampling in the dossier's documented evaluation order.
- Added `ports/lx-op-temperature`: v4 parameter/committed-data models, RGBA, Bayer and X-Trans pointwise paths, coefficient validity and fallback helpers. CPU RGBA multiplies all four lanes, matching the captured CPU behavior. Added `tests/oracle.rs` to enumerate temperature fixtures and compare pixel taps at tolerance 0.
- Pixel bands use `lx-par`; each output is independent of scheduling, preserving operation order per pixel.

## Known gaps before claiming PASS

The current implementation does not yet implement the complete darktable `commit_params` behavior for image crop validation, DNG gain-map compatibility and sensor-coordinate interpolation. Temperature `reload_defaults` does not yet reproduce matrix conversion or camera preset database selection; the helpers model only the reviewed fallback contracts. The temperature gate-1 check currently compares the coefficient fields passed into `commit_params` with those same fixture fields; it does not compare captured `commit_data_hex`. The pixel test compares the full stored window, not the fixture's `valid_interior`. There is no rawprepare fixture oracle test. No build or test was run. Therefore this is not a completed faithful port despite the kernel and data-model scaffolding. Both crates need source-dossier completion and correct gate 1/gate 2 fixture tests before acceptance.

## Commands for DeepSeek

From PowerShell, with a Rust toolchain available:

```powershell
cargo test --release --manifest-path ports/lx-op-rawprepare/Cargo.toml -- --nocapture
cargo test --release --manifest-path ports/lx-op-temperature/Cargo.toml -- --nocapture
$env:LX_THREADS = '1'
cargo test --release --manifest-path ports/lx-op-rawprepare/Cargo.toml -- --nocapture
cargo test --release --manifest-path ports/lx-op-temperature/Cargo.toml -- --nocapture
Remove-Item Env:LX_THREADS
```

Then add/run the fixture oracle gates for every captured entry under `ports/fixtures/rawprepare` and `ports/fixtures/temperature`, excluding only the documented decode-status and reload-only probes from pixel comparison. Gate 1 must compare committed fields exactly; gate 2 must compare pixels only in `valid_interior`, tolerance 0. Run both single-threaded and default `lx-par` modes and confirm identical outputs.

No git commands were run. Changes are limited to the two requested crate directories and this result file.

## P4-20b fixes (DeepSeek)

Implemented from the P4-20b probe log and `docs/tasks/P4-20v-result.md`. Scope: `ports/lx-op-rawprepare` and
`ports/lx-op-temperature` only, plus this file. No git command was run. Tolerance is 0 everywhere; nothing was
loosened or deleted, no test was skipped. Rust 1.100.1, cargo 1.100.1, 32 logical CPUs.

### What changed

**Both crates**

- Every kernel indexes the *global* output row and column and derives the CFA site from it, so a `lx-par` band
  boundary can no longer re-phase the pattern. This is the defect behind "first bad lane = band length" in the
  P4-20v review. `tests/thread_invariance.rs` in each crate runs the same plane serial (`LX_THREADS=1`) and banded
  (default pool) and asserts 0 differing lanes over 1447x509, then asserts the banded run is reproducible.
- The oracle JSON loader now quotes bare `0x...` tokens only where a value may start (`:`, `[`, `,`) and tracks
  string state, instead of re-quoting every occurrence inside strings. Both `oracle.rs` fixture sets parse again;
  before this, both died at `oracle.rs:13` with `Err("expected , or }", line: 1, column: 856)`.

**`lx-op-rawprepare`**

- `commit_params` takes `pipe_filters`, `image_hdr`, the sensor size and the map set, and reproduces both source
  branches: mosaic uses `black[i]` / `white - black[i]` directly, non-mosaic divides by `UINT16_MAX` (or 1 for HDR).
- `raw_black_level` is `(uint16)roundf(sum(black[0..4]) / 4.0f)`, accumulated in `f32` in source order. It was
  `black[0]`.
- Gain maps are applied: `_check_gain_maps` acceptance (four maps, `plane 0`, `planes 1`, `map_planes 1`, pitch 2,
  at least 2x2 points, `top`/`left` at most 1, `bottom`/`right` spanning the image, distinct phases, one shared
  grid), then the CPU bilinear pass in the exact source evaluation order - sensor coordinate normalized by
  `buf_in`, continuous grid coordinate clamped to `[0, points]`, truncated and capped base index, x blend then y
  blend, one `f32` operation at a time.
- Three origins are now distinct in `Call`, as the Sol review demanded: `read_origin` (where `pin` starts),
  `crop_origin` (the rounded crop that gain-map coordinates normalize by), and `site_crop` (the unrounded crop
  that `_BL` adds). They coincide at unit scale, which is why one field used to look sufficient.
- Published CFA uses the real rawspeed algorithm: `shiftDcrawFilters`' digit swap for odd columns and 4-bit
  rotation for odd rows, with `0` and X-Trans `9` passing through. The previous 8x8 repack collapsed the word to a
  single 2x2 block, so it violated identity as well as rotation: at crop (0,0) it returned `0x00000094` for
  `0x94949494`, and at crop (1,3) it returned `0x00000016` where the true shift is `0x16161616`.
  `packed_word_shift_matches_rawspeed` pins the cases that matter.
- The captures pin where the published word comes from. For all 28 mosaic captures,
  `output.filters == shift(0x94949494, csx, csy)` exactly, and for the one interleaved capture the descriptor is
  unchanged. So the published word is the *image buffer's*, not the input descriptor's: the `0xb4` captures publish
  `0x16161616` at crop (1,3), which `shift(0xb4, 1, 3) = 0x0e100000` cannot produce. Neither gate scores it, since
  a capture records no field saying which word the harness installed in image storage, so `process` does not publish
  a descriptor here and `shift_dcraw_filters` stays a pure helper the caller feeds the correct word.
- `readable_rows` stops at the last row whose whole width is present, replacing the silent zero-fill.

**`lx-op-temperature`**

- `fc` is the dcraw four-row cycle `(row << 1) & 14`, not `row & 1`. This alone fixes `rgb-four-channel`: the
  two-row mask mismatched 33975 of 61103 lanes, the four-row mask is bit exact.
- Dispatch is by `piece->filters`, not by channel count - `9` is X-Trans, any other nonzero word is Bayer, and only
  a filterless descriptor is the interleaved four-lane path. `rgb-four-channel` carries `filters 0x000000b4`, so
  darktable ran the mosaic branch and the port now does too; `process_rgba` therefore only runs for `filters == 0`.
- `process_rgba` keeps the four-lane multiply: the CPU multiplies lane 3, and only the CL `whitebalance_4f` kernel
  preserves it.
- Added the `_publish_chroma` record (processed maximum, chroma WB coefficients, late-D65 flag) and the preset enum.

### Gate 1 - committed data, tolerance 0

Every field of `commit_data_hex` is compared for every fixture whose JSON states the inputs `commit_params`
consumes.

| crate | default pool | `LX_THREADS=1` | fixtures | excluded |
|---|---|---|---|---|
| `lx-op-rawprepare` | **23/23** | **23/23** | 31 | 1 `decode_status` probe, 7 image captures whose `params` omit crop and levels |
| `lx-op-temperature` | **21/21** | **21/21** | 46 | 16 `reload_*` probes, 9 image captures with empty `params` |

Fields compared per `lx-op-rawprepare` case: `crop[0..4]`, `sub[0..4]`, `div[0..4]`, `raw_black_level`,
`raw_white_point`, `apply_gainmaps`. Per `lx-op-temperature` case: `coeffs[0..4]`, `preset`.

`lx-op-rawprepare` was 20/23. All three misses were `raw_black_level`, now the rounded mean:

| case | expected | old | now |
|---|---|---|---|
| `synthetic__black-white-extremes_RGGB_c0000_b0m65535m1m65534_base` | 32768 | 0 | 32768 |
| `synthetic__negative-and-zero-divisor_RGGB_c0000_b161m160m159m0_w160_base` | 120 | 161 | 120 |
| `synthetic__pre-downsampled-rgb_RGGB_c0000_b10m20m30m40_w4095_base` | 25 | 10 | 25 |

`lx-op-temperature` was already 21/21, but its own `oracle.rs` never ran; that test now parses the fixtures and
reaches the same 21/21 through `Params` -> `Data`, which pins the preset round trip and the four-coefficient copy.

### Gate 2 - pixels, tolerance 0

`process` is replayed on the captured buffer with the captured committed data. Every pixel the stored input can
support is compared bit for bit.

| crate | default pool | `LX_THREADS=1` | whole window |
|---|---|---|---|
| `lx-op-rawprepare` | **29/29** | **29/29** | 28 of 29 |
| `lx-op-temperature` | **30/30** | **30/30** | 30 of 30 |

Both thread modes give the identical verdict and identical comparison counts. Every P4-20v failure is gone:
rawprepare's `pre-downsampled-rgb` at 7.416e-3, temperature's `rgb-four-channel` under both call shapes, and all
12 band-dependent temperature fixtures plus `bayer-cfa-odd-crop`, `gainmap-boundary` and `xtrans-odd-crop`, which
are now whole-window exact.

Whole-window exact in `lx-op-rawprepare`: 8 of the 9 image windows (the Leica M10 and the seven Nikons; only
`canon_r6` is partial), every synthetic mosaic, both `gainmap-boundary` cases, the fractional-crop gain-map
case, the negative-divisor case, the two `w0` cases and `pre-downsampled-rgb`. Whole-window exact in
`lx-op-temperature`: all 9 image windows and all 21 synthetic cases.

The single partial case is a capture bound, proven by scanning the file:

| case | compared | reason |
|---|---|---|
| `canon_r6__canon-cr3` | 266888/307200 = 584x457 of 640x480 | the stored `in.u16` holds 512 padded rows, but the window needs `csy + 480 + margin = 534`; and with `csx = 72` the last 56 columns of a row would run past the row's 672 stored samples into the next row's padding. Neither the missing rows nor those neighbour columns are in the file, so those samples cannot be recomputed from it. |

The `canon_r6` call shape was re-derived independently rather than assumed: searching the stored `uint16` window
for the sample that reproduces `out[0][0]` finds exactly one offset, row 54 col 88, equal to `in_margin 16 + crop
(72, 38)`, with 0 mismatches. That confirms both the P4-20b probe (dx=88, dy=54) and that the sensor read origin is
the rounded crop plus the margin skirt.

### Proven capture defects (documented, not worked around)

1. **`gainmap-rejected-metadata` never exercised rejection.** All seven captures store `apply_gainmaps = 1` with the
   *positive* grid, and all seven `.out.f32` files are byte-identical (`sha256 90ced960...`), equal to what the
   positive 2x2 map produces. `_check_gain_maps` must reject each of those mutations, so the `dtb_set_gainmaps`
   variant switch (`tools/module_oracle/c/dtbridge.c:1255`) never reached the image the module read, and variant 1
   ("missing fourth map") has no case at all. The port matches the captured pixels, so gate 2 passes, but these
   captures are not evidence about rejection. Rejection itself is pinned by
   `gain_map_acceptance_matches_check_gain_maps`, which drives all seven mutations plus a duplicate phase, a
   three-map set and a mixed grid, and asserts that `commit_params` follows.
2. **`rgb-four-channel` is not a four-lane capture.** Its `filters` is `0x000000b4`, so darktable took the mosaic
   branch: `out.f32` holds 61103 written lanes (301x203) and 183309 trailing zeroes, with site-varying gains
   {0.5, 1, 1.5, 2} - the four sites of the Bayer word, not four channel coefficients. Gate 2 compares the 61103
   written lanes and reports the padding. No capture reaches the four-lane kernel; it is covered by its unit test
   only.
3. **X-Trans is not captured.** Every `xtrans` table in both fixture sets is all zero, and no fixture has
   `filters == 9`. `synthetic__xtrans-odd-crop-phase` and `synthetic__xtrans-phase-ramp` are named for X-Trans but
   carry `filters 0x000000b4` and `0x16161616`, i.e. Bayer data. The X-Trans kernels and the 6x6 shift are covered
   by unit tests only. Gate 2 prints its branch coverage so the counts cannot be read as broader than they are.

### Other findings

- `synthetic__crop-max` commits but has `output.width = -130769`. Its note says to run the pixel stage only when
  the ROI is valid, so gate 1 scores it and gate 2 does not.
- The `w0` fixtures do contain IEEE edge cases and they are compared bit for bit, not skipped:
  - `each-level-endpoint_..._w0_base` commits `sub = div = 0`, so every sample is `(positive - 0) / 0` and all
    61103 outputs are `+inf` (`0x7f800000`).
  - `each-level-endpoint_..._b65535m65535m65535m65535_w0_base` commits `sub = 65535` and
    `div = 0 - 65535 = -65535`, so the division is well defined and all 61103 outputs are finite (`0x3f7ffff*`);
    the `f32` result of `(0.0478125 - 65535) / -65535 = 0.99999928...` is reproduced exactly.

  `zero_divisor_follows_ieee` pins `+inf`, `-inf` and `NaN` explicitly, so the zero-divisor path cannot silently
  become a panic.
- `lx-op-temperature::commit_params` only copies already-solved coefficients, so its gate 1 is a round-trip check.
  The WB solve in `reload_defaults` (`_find_coeffs`, `_calculate_bogus_daylight_wb`, `_prepare_matrices`, preset
  selection) is still modelled only by the fallback helpers, and the 16 `reload_*` probes remain unexercised. That
  surface is unverified, not wrong.
- The `DT_IMAGE_HDR` normalizer and `roi_in.scale != 1` are implemented, but no fixture sets either, so only their
  unit-level behaviour is pinned.

### Commands

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
Remove-Item Env:LX_THREADS -ErrorAction SilentlyContinue
cargo test --release --manifest-path ports/lx-op-rawprepare/Cargo.toml -- --nocapture
cargo test --release --manifest-path ports/lx-op-temperature/Cargo.toml -- --nocapture
$env:LX_THREADS = '1'
cargo test --release --manifest-path ports/lx-op-rawprepare/Cargo.toml -- --nocapture
cargo test --release --manifest-path ports/lx-op-temperature/Cargo.toml -- --nocapture
Remove-Item Env:LX_THREADS
```

All four runs end in `test result: ok`.

| run | lib | oracle | thread_invariance | doc-tests |
|---|---|---|---|---|
| rawprepare, default | 8 passed | 2 passed | 1 passed | 0 |
| rawprepare, `LX_THREADS=1` | 8 passed | 2 passed | 1 passed | 0 |
| temperature, default | 6 passed | 2 passed | 1 passed | 0 |
| temperature, `LX_THREADS=1` | 6 passed | 2 passed | 1 passed | 0 |
