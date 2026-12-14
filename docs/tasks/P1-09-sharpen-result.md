# P1-09 sharpen faithful port result

Implemented the darktable CPU path in `ports/lx-op-sharpen` using only the Rust standard library. The input and output are four-float RGBA-layout Lab buffers. Channels 0–2 are calculated or copied as in C; interior alpha is left at the caller's existing output value. Oracle tolerance is currently `1e-5` for channels 0–2.

## C-to-Rust function map

| darktable C | Rust port | Notes |
|---|---|---|
| `sharpen.c:111-123` `init_gaussian_kernel` | `ports/lx-op-sharpen/src/lib.rs:35-45` | f32 `expf`-equivalent weights, ascending support order and f32 normalization. |
| `sharpen.c:250-265` `process` setup/identity branches | `ports/lx-op-sharpen/src/lib.rs:22-34` | Computes `rad=min(12,ceilf(...))`; copies the whole image for zero radius or too-small geometry. |
| `sharpen.c:281-283` sigma and kernel setup | `ports/lx-op-sharpen/src/lib.rs:31-38` | Preserves f32 scaled radius and double `1/6.25` product narrowed to f32; support clamp does not clamp sigma. |
| `sharpen.c:293-335` vertical pass | `ports/lx-op-sharpen/src/lib.rs:47-65` | Ascending vertical accumulation for all four channels; width tail is handled. |
| `sharpen.c:337-362` horizontal pass, threshold mix and borders | `ports/lx-op-sharpen/src/lib.rs:66-87` | Ascending horizontal accumulation; strict `>` gate; full border copy; interior alpha left untouched. |
| `sharpen.c:369-379` `commit_params` | `ports/lx-op-sharpen/src/lib.rs:17-20` | Stores `2.5f * radius`, amount and threshold. |

The oracle integration test is `ports/lx-op-sharpen/tests/oracle.rs`. It reads `<image>__<case>.in.f32`, `.out.f32`, and `.json` from `ports/fixtures/sharpen` if available. Expected metadata names are documented in the crate README: `radius`, `amount`, `threshold`, `width`, `height`, `roi_scale`, `iscale`; `w`, `h`, and `scale` are also accepted as aliases.

## Verification

Command: `cargo test --release --offline`

```text
running 6 tests
test tests::high_threshold_suppresses_detail ... ok
test tests::amount_zero_leaves_l_unchanged ... ok
test tests::identity_cases ... ok
test tests::non_multiple_of_four_width_and_interior_alpha ... ok
test tests::radius_99_clamps_support ... ok
test tests::strict_gate_boundary_does_not_change ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

running 1 test
test fixture_cases_match_darktable ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

Doc-tests lx_op_sharpen: 0 passed; 0 failed
```

The oracle test reported: `skipping sharpen oracle: fixture folder missing (C:\Dev\LUMINEXIS\ports\fixtures\sharpen)`. Thus no oracle residuals were measured in this workspace; `1e-5` remains the requested provisional tolerance.
