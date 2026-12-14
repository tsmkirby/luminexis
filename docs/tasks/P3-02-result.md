# P3-02 exposure port results

## Implementation

Implemented params v7, `commit_params`, manual process-time setup, and the CPU pixel loop in `ports/lx-op-exposure`. Exposure and black remain `f32`; white uses `exp2f` semantics, and scale is evaluated as a `f64` reciprocal of the already-rounded `f32` subtraction before narrowing. The CPU loop transforms every `piece->colors * npixels` element, including alpha, matching `exposure.c:559`.

`commit_params` subtracts clamped camera bias before adding positive, clamped highlight-preservation bias. Deflicker is enabled by commit only for mode 1, raw, single-channel, `TYPE_UINT16` input. None of the 42 oracle fixture JSONs exercises deflicker: they are manual-mode RGBA float buffers. Consequently the data model retains the commit flag, but the fixture port does not implement histogram preparation/correction (which requires pipeline rawprepare and histogram state).

Unit tests cover camera-bias compensation ordering, black level, and positive/negative large EV. Oracle tests enumerate every JSON fixture and start with strict bit-exact comparison (0 ULP), logging maximum absolute error, maximum ULP, and worst pixel/channel.

## Per-case oracle results

Cargo is unavailable in this environment (`cargo` is not recognized), so the test executable could not be built or run. The requested numeric measurements remain uncollected; no tolerance was loosened. All 42 cases have matching `.in.f32` and `.out.f32` fixture files.

| Fixture | Result | Max abs error | Max ULP | Worst pixel/channel |
|---|---|---:|---:|---|| leica_m10__e01_identity | Not run | n/a | n/a | n/a |
| leica_m10__e02_ev_p0.33 | Not run | n/a | n/a | n/a |
| leica_m10__e03_ev_m1 | Not run | n/a | n/a | n/a |
| leica_m10__e04_ev_p5 | Not run | n/a | n/a | n/a |
| leica_m10__e05_ev_m5 | Not run | n/a | n/a | n/a |
| leica_m10__e06_ev_p18 | Not run | n/a | n/a | n/a |
| leica_m10__e07_black_p0.1 | Not run | n/a | n/a | n/a |
| leica_m10__e08_black_m2e-12 | Not run | n/a | n/a | n/a |
| leica_m10__e09_black_p0.9 | Not run | n/a | n/a | n/a |
| leica_m10__e10_black_p0.4_ev_p1 | Not run | n/a | n/a | n/a |
| leica_m10__e11_black_m0.1 | Not run | n/a | n/a | n/a |
| leica_m10__e12_default_sceneref_p0.7_both_comp | Not run | n/a | n/a | n/a |
| leica_m10__e13_p0.7_bias_comp_only | Not run | n/a | n/a | n/a |
| leica_m10__e14_p0.7_hilite_comp_only | Not run | n/a | n/a | n/a |
| leica_m10__e15_p0.7_no_comp | Not run | n/a | n/a | n/a |
| leica_m10__e16_inj_bias0.5_bias_comp | Not run | n/a | n/a | n/a |
| leica_m10__e17_inj_hilite0.33_hilite_comp | Not run | n/a | n/a | n/a |
| leica_m10__e18_inj_bias0.5_hilite0.33_both_comp | Not run | n/a | n/a | n/a |
| leica_m10__e19_inj_bias7_hilite6_both_comp_clamped | Not run | n/a | n/a | n/a |
| leica_m10__e20_inj_bias-7_hilite-3_both_comp_clamped | Not run | n/a | n/a | n/a |
| leica_m10__e21_inj_bias0.5_hilite0.33_no_comp | Not run | n/a | n/a | n/a |
| nikon_z6_2__e01_identity | Not run | n/a | n/a | n/a |
| nikon_z6_2__e02_ev_p0.33 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e03_ev_m1 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e04_ev_p5 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e05_ev_m5 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e06_ev_p18 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e07_black_p0.1 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e08_black_m2e-12 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e09_black_p0.9 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e10_black_p0.4_ev_p1 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e11_black_m0.1 | Not run | n/a | n/a | n/a |
| nikon_z6_2__e12_default_sceneref_p0.7_both_comp | Not run | n/a | n/a | n/a |
| nikon_z6_2__e13_p0.7_bias_comp_only | Not run | n/a | n/a | n/a |
| nikon_z6_2__e14_p0.7_hilite_comp_only | Not run | n/a | n/a | n/a |
| nikon_z6_2__e15_p0.7_no_comp | Not run | n/a | n/a | n/a |
| nikon_z6_2__e16_inj_bias0.5_bias_comp | Not run | n/a | n/a | n/a |
| nikon_z6_2__e17_inj_hilite0.33_hilite_comp | Not run | n/a | n/a | n/a |
| nikon_z6_2__e18_inj_bias0.5_hilite0.33_both_comp | Not run | n/a | n/a | n/a |
| nikon_z6_2__e19_inj_bias7_hilite6_both_comp_clamped | Not run | n/a | n/a | n/a |
| nikon_z6_2__e20_inj_bias-7_hilite-3_both_comp_clamped | Not run | n/a | n/a | n/a |
| nikon_z6_2__e21_inj_bias0.5_hilite0.33_no_comp | Not run | n/a | n/a | n/a |
## Dossier review and open issues

- No source/dossier disagreement affecting this port was found. Source confirms that CPU `process` writes alpha as well as RGB; the fixture metadata's “alpha unused” describes the image content, not a skipped channel.
- Deflicker remains outside the fixture-exercised CPU path because its histogram depends on darktable pipeline state unavailable to this standalone port.
- Bit-exact parity is unverified until `cargo test -- --nocapture` can run in an environment with Rust/Cargo. The fixtures require zero ULP; if a mismatch appears, first inspect platform `exp2f` behavior and compilation contraction settings against the darktable build.

## Opus verification (2026-12-14)
Luna's sandbox had no cargo on PATH. Opus ran the tests: one type fix in `tests/oracle.rs:44` (u32 ulp diff into a u64
max, a compile error only). Result: **42/42 bit-exact** (max_abs 0, max_ulp 0, all four channels), plus 3/3 unit tests.
Deflicker is not ported (no fixture exercises it); it stays open until a raw-histogram fixture exists.
