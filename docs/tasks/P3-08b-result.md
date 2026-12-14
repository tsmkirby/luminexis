# P3-08b result — lx-op-sigmoid bit-exact

Verdict: PASS. `cargo test --release -- --nocapture` in `ports/lx-op-sigmoid` is green (2 tests, 0 failed). Tolerance stayed 0. Both gates compare values.

The oracle is `spikes/s4_dt_build/install/lib/darktable/plugins/libsigmoid.dll` (`.text` VMA `0x3a0cd1000`), not the introspection object. Helpers are in `spikes/s4_dt_build/install/bin/libdarktable.dll` (`.text` VMA `0x1fd5c1000`). Pixel `powf` / `expf` / `fminf` / `fmaxf` / `atan2f` / `sinf` / `cosf` are the UCRT imports those DLLs tail-call. Rust `f32::{powf,exp,sin,cos}` does not match UCRT.

## Root causes

### Harness

`tests/oracle.rs` loaded `{"cases":[...]}` as a `Vec` and read `v["data"]` on pixel fixtures, which store `commit_data`. Both gates panicked before any compare (P3-08v).

Fixed in `tests/oracle.rs:58` (`doc["cases"]`) and `tests/oracle.rs:34` (`expected_data` reads the object it is given). Sweep rows pass `&row["data"]`; pixel rows pass `&v["commit_data"]`. `fnum` prefers the fixture `bits` field.

### commit_params — 56/56

`commit_params` is RVA `0x1820` (VMA `0x3a0cd2820`). `-O3 -ffast-math` (baseline SSE2, no FMA) deleted the source `powf` of a constant base.

- Constant-base powers are `expf(log_const * exponent)`. The logs live in `.rdata`: `LN_MG` `0xbfd85563` at `+0x9d0`, `LN_MG_HI` `0xbfd85536` at `+0x9d8`, `LN_MG_LO` `0xbfd85591` at `+0x9dc`, `NEG_LN_5` `0xbfce0210` at `+0xa04`. `paper_power` is `expf(NEG_LN_5 * skew)` at `commit_params+0xF7` (`lib.rs:117`). UCRT `expf` is required: Rust `powf(5, -1)` produced `0x3e4ccccd`; the sweep expects `0x3e4ccccc`.
- Exponent-1 powers are the base itself. `temp_paper_exposure` is `MG * relation` (`+0x142`, `lib.rs:125`).
- The two slope samples share `/ 2 / delta`. The ratio keeps the raw difference (`+0xE2` `subss`, `+0x1D6` `divss`). `film_power = ref_diff / temp_diff` (`lib.rs:134`, `sigmoid.c:365`). Dividing each slope by `2*delta` first was the ~1.2% low `film_power` whenever contrast ≠ 1.6 (expected `0x3fc129e4`, source-order Rust produced `0x3fbed61c`).
- `1/paper_power` (`+0x10B`) and `1/film_power` (`+0x1F1`) are each computed once. `white_grey_relation` is computed once (`+0x12F`) and reused.
- NaN replacement is an integer test, `abs_bits > 0x7f800000` (Inf is kept). `fmaxf`/`fminf` clamp hue at `+0x272`/`+0x27B`.

### Pixels — 36/36, channels 0–2 and alpha

**RGB ratio.** `process_loglogistic_rgb_ratio._omp_fn.0` is RVA `0xb30` (VMA `0x3a0cd1b30`). The gamut block at `+0x180` (VMA `0x3a0cd1cb0`) does not evaluate the source epsilon expression left-to-right (`sigmoid.c:620-640`):

- white denominator is `pixel_max + (eps - mapped)` (`lib.rs:536`)
- black denominator is `pixel_min + ((-eps) - mapped)`; `-eps` is the constant `0xb58637bd` at VMA `0x3a0cd69a8` (`lib.rs:537`)
- hyperbolic denominator is `(1+eps) - mapping*mapping`, and `1+1e-6` is folded to `0x3f800008` at VMA `0x3a0cd69b0` (`.rdata+0x990`) (`lib.rs:542-544`)
- `2*mapping` is `mapping+mapping` (`addss` with itself)

Luma is compared as `f64` against `1e-9` (`cvtss2sd`/`comisd` at `+0x344`). The mean is `((r+g)+b) * 0x3eaaaaab` (`.rdata+0x97c`), then `fmaxf(avg, 0)`. `sqrt` is `sqrtss` (Rust `f32::sqrt`). Matching this schedule took the ratio cases from a stable 64 ulp to 0.

**Per-channel primaries.** `dt_rotate_and_scale_primary` is libdarktable RVA `0x355c0` (VMA `0x1fd5f65c0`). It calls UCRT `atan2f(dy, dx)` then `sincosf` (VMA `0x1fd9faa00`), which is `sinf` then `cosf` on the same angle. The three edge denominators are `(B.y-A.y)*cos - (B.x-A.x)*sin` (`lib.rs:379`), the form the unrolled kernel emits. The source line determinant (`custom_primaries.c:40`) is the same algebra and different rounding; that was the bulk of the per-channel error (defaults: 265158 differing RGB samples, max 96 ulp, down to 7297 samples / 16 ulp once the denominator matched). A zero `den` test is `ucomiss` (`jp` keeps a NaN). Negative `t` becomes `FLT_MAX` (`0x7f7fffff`). The running minimum is `minss`.

**Hue energy.** `process_loglogistic_per_channel._omp_fn.0` is RVA `0x2f0` (VMA `0x3a0cd12f0`). Per-channel energy is `(pc[0]+pc[1])+pc[2]` (`+0x2c3`/`+0x2e2`). Naive energy is `(pc[min]+pc[max])+naive` at `+0x303` (`lib.rs:491`), where `sigmoid.c:673` writes `(pc[min]+naive)+pc[max]`. That last association was the remaining per-channel ulps (defaults went to 0).

**Profiles.** Every fixture's work profile is linear Rec.2020. `sigmoid.c:417` takes the identity `pipe_to_base` when the base profile pointer is the pipe profile, which is the case for WORK (0) and REC2020 (1). sRGB (4), Display P3 (2) and Adobe RGB (3) multiply the captured `matrix_in_transposed` of Rec.2020 by the base `matrix_out_transposed` (`work_profile_rec2020.json` bit patterns, `lib.rs:178-252`). `mat3SSEinv` (libdarktable RVA `0xd08c0`) accumulates the determinant as `(t10+t20)+(A00*c00)` and fails when `abs(det) < 1e-7` (`lib.rs:317`). `dt_make_transposed_matrices_from_primaries_and_whitepoint` (RVA `0x33ab0`) matched this scalar port on the rotated Rec.2020 primaries, so the SIMD builder did not need a separate schedule. g10 and g11 (work vs Rec.2020, same insets) are identical, which is the pointer-identity branch.

## Final per-case table

Sweep: 56/56 rows, 0 field diffs (`defaults` through `contrast_10_skew_1`).

Pixels: channels 0–2 and alpha. `max_abs`, `max_ulp` and `alpha_ulp` are 0 on every case. With a zero error the reported index is pixel 0, channel 0.

| case | max_abs | max_ulp | alpha_ulp |
| --- | --- | --- | --- |
| leica_m10 g01_defaults | 0 | 0 | 0 |
| leica_m10 g02_rgb_ratio | 0 | 0 | 0 |
| leica_m10 g03_contrast3_skew0.65 | 0 | 0 | 0 |
| leica_m10 g04_contrast0.7_skew-1 | 0 | 0 | 0 |
| leica_m10 g05_white50_black1 | 0 | 0 | 0 |
| leica_m10 g06_white1600_black0 | 0 | 0 | 0 |
| leica_m10 g07_hue0 | 0 | 0 | 0 |
| leica_m10 g08_hue50 | 0 | 0 | 0 |
| leica_m10 g09_rgb_ratio_contrast1.6_skew-0.2 | 0 | 0 | 0 |
| leica_m10 g10_primaries_work | 0 | 0 | 0 |
| leica_m10 g11_primaries_rec2020 | 0 | 0 | 0 |
| leica_m10 g12_primaries_srgb | 0 | 0 | 0 |
| leica_m10 g13_primaries_p3 | 0 | 0 | 0 |
| leica_m10 g14_preset_smooth | 0 | 0 | 0 |
| leica_m10 g15_preset_neutral_gray | 0 | 0 | 0 |
| leica_m10 g16_preset_aces_like | 0 | 0 | 0 |
| leica_m10 g17_preset_reinhard | 0 | 0 | 0 |
| leica_m10 g18_defaults_fit128 | 0 | 0 | 0 |
| nikon_z6_2 g01_defaults | 0 | 0 | 0 |
| nikon_z6_2 g02_rgb_ratio | 0 | 0 | 0 |
| nikon_z6_2 g03_contrast3_skew0.65 | 0 | 0 | 0 |
| nikon_z6_2 g04_contrast0.7_skew-1 | 0 | 0 | 0 |
| nikon_z6_2 g05_white50_black1 | 0 | 0 | 0 |
| nikon_z6_2 g06_white1600_black0 | 0 | 0 | 0 |
| nikon_z6_2 g07_hue0 | 0 | 0 | 0 |
| nikon_z6_2 g08_hue50 | 0 | 0 | 0 |
| nikon_z6_2 g09_rgb_ratio_contrast1.6_skew-0.2 | 0 | 0 | 0 |
| nikon_z6_2 g10_primaries_work | 0 | 0 | 0 |
| nikon_z6_2 g11_primaries_rec2020 | 0 | 0 | 0 |
| nikon_z6_2 g12_primaries_srgb | 0 | 0 | 0 |
| nikon_z6_2 g13_primaries_p3 | 0 | 0 | 0 |
| nikon_z6_2 g14_preset_smooth | 0 | 0 | 0 |
| nikon_z6_2 g15_preset_neutral_gray | 0 | 0 | 0 |
| nikon_z6_2 g16_preset_aces_like | 0 | 0 | 0 |
| nikon_z6_2 g17_preset_reinhard | 0 | 0 | 0 |
| nikon_z6_2 g18_defaults_fit128 | 0 | 0 | 0 |

## Open items

- No pixel fixture sets `base_primaries` to Adobe RGB (enum 3). The profile bits are the captured Adobe matrix, and the multiply is the same path sRGB and Display P3 take, both of which are exact.
- No optimisation. The port is still the s4 operation order.
