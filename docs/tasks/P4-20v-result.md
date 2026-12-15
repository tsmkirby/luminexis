# P4-20v — verification of Luna's rawprepare / temperature ports
Verifier only: no source edit. cargo 1.100.1, PowerShell; gates scored by a harness in `%TEMP%\p420v\verify` linking both
crates as libs (`LX_THREADS` unset = pool, `=1` = serial).
| crate | verdict |
|---|---|
| `ports/lx-op-rawprepare` | **PARTIAL** — builds, 2 unit tests pass, no oracle test; gate 1 20/23, gate 2 exact only when serial |
| `ports/lx-op-temperature` | **PARTIAL** — builds, 3 unit tests pass, its own oracle test crashes; gate 1 21/21, gate 2 20/21, thread-dependent |
```
rawprepare  default and LX_THREADS=1:  test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
rawprepare  doc-tests:                 test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
temperature lib:                       test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
temperature tests/oracle.rs:           test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```
Both oracle tests die in `oracle.rs:13` before any pixel (`Err("expected , or }", line: 1, column: 856)`): fixtures hold bare
`0x…` and Luna's `json()` re-quotes every `0x…`, even inside strings.
## Gate 1 — committed data, tolerance 0
Scored against `commit_data_hex` (Luna's test never reads it). rawprepare **20/23**; temperature **21/21**. First mismatches:
| case | field | expected | actual |
|---|---|---|---|
| `synthetic__black-white-extremes…b0m65535m1m65534_base` | `raw_black_level` | 32768 (0x00008000) | 0 (0x00000000) |
| `synthetic__negative-and-zero-divisor…b161m160m159m0_w160` | `raw_black_level` | 120 (0x00000078) | 161 (0x000000a1) |
| `synthetic__pre-downsampled-rgb…b10m20m30m40_w4095` | `raw_black_level` | 25 (0x00000019) | 10 (0x0000000a) |
All `sub[4]`, `div[4]`, `crop[4]`, `raw_white_point` bit-exact. Cause: darktable stores `roundf(Σblack[0..4]/4)`, the crate
`black[0]`. Denominator 23 = 31 JSONs − 1 `decode_status` probe − 7 image captures (`params` omits crop/levels); the 9 `flat_field=1` cases are scored on every field except `apply_gainmaps` (map metadata absent from the JSON).
## Gate 2 — pixels inside `valid_interior`, tolerance 0
`valid_interior` is 0 in all 32 synthetic fixtures, so "inside" = whole stored window. Scored with darktable's indexing (`pin`
at `roi_in` stride + rounded crop, plus the site predicate): 11 rawprepare, 21 temperature fixtures. Serial **11/11** and
**20/21**; default pool **10/11** and **20/21**. Via Luna's own whole-buffer call shape (as `oracle.rs` does): rawprepare
7/10 serial, 5/10 default; temperature 21/21 serial, 8/21 default. Non-exact cases:
| crate/mode | case | max_abs | max_ulp | worst px (row,col) |
|---|---|---:|---:|---|
| rawprepare, default | `synthetic__pre-downsampled-rgb…w4095` | 7.416e-3 | 17838258 | (202,285) |
| temperature, default | `synthetic__rgb-four-channel_RGGB_c0000_base` | 3.052e-5 | 939524224 | (201,77) |
| temperature, serial, `process_rgba` | `synthetic__rgb-four-channel_RGGB_c0000_base` | 2.289e-5 | 16777216 | (199,299) |
Three defects, each reproducible. **(1) Bands re-phase the CFA**: kernels take the site from the *band-local* index (`i %
width`, `i / width`, `i % channels`); `lx-par::band_len` = `n/(workers*4)` and each band restarts at local 0, so every boundary
shifts the pattern — first bad lane = band length exactly (477 = 61103/128, 1909 = 244412/128). 12 of 21 temperature fixtures
plus the RGBA case and the 4f rawprepare case change with thread count; serial runs are band-free and clean. **(2) `fc` uses 2-row parity**:
darktable's `FC` masks `(row << 1) & 14`, a 4-row cycle over `filters`' 8 bytes; the crate masks `y & 1`, so words such as
`0x000000b4` mis-assign rows ≥ 2. **(3) RGBA cannot model the capture**: `rgb-four-channel.out.f32` holds 61103 written lanes
and 183309 trailing zeros with site-varying gains {0.5,1,1.5,2} — darktable ran the mosaic branch, so `process_rgba` fails.
## Mismatches vs Luna's claims
- "Each output is independent of scheduling" — **false** (defect 1). "CPU RGBA multiplies all four lanes, matching captured CPU behavior" — **false** (defect 3).
- "oracle parity not verified, no build or test run" — honest, and answered here: gate 1 is short by 3 in rawprepare.
- "gate 1 does not compare `commit_data_hex`" / "no rawprepare fixture oracle test" — both true; the 2 `#[test]`s are
  self-consistency checks, not parity gates. Scoring the hex anyway yields 21/21 for temperature. "Pixel test compares the
  full window, not `valid_interior`" is moot: every synthetic fixture has `valid_interior: 0`.
- "Temperature `reload_defaults` does not reproduce matrix conversion / camera preset selection" — true; all 15 `reload_*`
  probes are exercised by nothing, so that surface is unverified, not wrong. Tolerance stayed 0, nothing deleted or relaxed,
  no file outside the two crates changed, no git command run.
