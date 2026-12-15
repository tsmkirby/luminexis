# P5-05v — verification of P5-05 Develop v2 stage 2

Verifier only. No git command was run, no source file, test or tolerance was edited. The block from
`P5-05-result.md` ran verbatim from `C:\Dev\LUMINEXIS\luminexis` with `LX_RUNTIME`, `PATH`, `LX_DATA` set as given and
`LX_GPU`/`LX_FIT_PX` cleared. The first test command therefore ran free of any Fit override.

**Verdict: PASS with the known failure.** The build is clean apart from `LNK4078`, all screenshots regenerate at the
claimed sizes, both latency medians meet the 69 ms requirement, and the only failing test is the pre-existing
`gpu_rotated` GPU-parity failure recorded in `P5-03v-result.md`.

## 1. Exit status per command

| # | Command | Exit |
|---|---|---|
| 1 | `cargo build -p lx-app --release` | **0** |
| 2 | `cargo test -p lx-app -p lx-semantic -- --test-threads=1` | **101** (stops at `gpu_rotated`) |
| 3 | `cargo test -p lx-app -p lx-semantic --no-fail-fast -- --test-threads=1` | **101** (`error: 1 target failed: -p lx-app --test gpu_rotated`) |
| 4 | `cargo run --release -p lx-app -- --screenshot-v2 ..\docs\ui\shots $raw` | **0** |
| 5 | `cargo run --release -p lx-app -- --bench-latency $raw` (viewport Fit) | **0** |
| 6 | `$env:LX_FIT_PX = '1600'` → `--bench-latency $raw` | **0** |
| 7 | Hash loop over the two originals | **0**, no throw |

## 2. Test results

### lx-app — 24 passed, 1 failed (25 tests, plain Cargo, no Fit override)

| Target | Pass/Fail | Time |
|---|---|---|
| `unittests src\lib.rs` | ok 16/0 | 2.86 s |
| `unittests src\main.rs` | ok 0/0 | 0.00 s |
| `tests\basic.rs` | ok 1/0 | 15.44 s |
| `tests\colour_touch.rs` | ok 1/0 | 8.26 s |
| `tests\gpu_hybrid.rs` | ok 1/0 | 4.13 s |
| `tests\gpu_rotated.rs` | **FAILED 0/1** | 5.23 s |
| `tests\photo.rs` | ok 1/0 | 5.55 s |
| `tests\pointer.rs` | ok 1/0 | 2.85 s |
| `tests\rendering.rs` | ok 1/0 | 6.27 s |
| `tests\screenshot.rs` | ok 1/0 | 2.55 s |
| `tests\v2_shell.rs` | ok 1/0 | 8.78 s |

### lx-semantic — 24 passed, 0 failed

| Target | Pass/Fail | Time |
|---|---|---|
| `unittests src\lib.rs` | ok 7/0 | 0.01 s |
| `tests\bridge.rs` | ok 2/0 | 1.15 s |
| `tests\engine_controls.rs` | ok 3/0 | 15.05 s |
| `tests\semantic.rs` | ok 12/0 | 0.03 s |
| `Doc-tests lx_app` / `lx_semantic` | ok 0/0 each | 0.00 s |

### The one failing test

`tests\gpu_rotated.rs:99` — `gpu_suffix_at_fit_on_rotated_bridge_working_buffer`:

```
thread 'gpu_suffix_at_fit_on_rotated_bridge_working_buffer' panicked at crates\lx-app\tests\gpu_rotated.rs:99:9:
ErrorStats { max_abs: 0.34675905, p999: 0.020651147, de_max_x100: 24.190031, de_p999_x100: 3.4660325,
worst: 3623950, n_lanes: 6841600 }
```

Backend `NVIDIA GeForce RTX 4090 DiscreteGpu backend=Vulkan timestamps=true shader_f64=true`. This reproduces
[P5-03v](P5-03v-result.md) exactly, bit for bit: `max_abs 0.34675905`, `p999 0.020651147`, `de_max_x100 24.190031`,
`worst_lane 3623950`, `n=6841600`. No tolerance was touched.

`colour_touch`, `photo` and `gpu_hybrid` — the three targets P5-03v saw failing on `left: 1217 right: 1600` and the cool
cast — all pass here on the plain run, so the viewport-Fit adaptation does hold without `LX_FIT_PX`.

## 3. Latency

`--bench-latency`, unchanged slider protocol, 20 input-to-visible samples per size, bridge path with full-window
software rendering:

- **Viewport Fit, 1217×814** — p50 **46.4 ms**, p95 **49.2 ms**, min 44.5, max 50.3. Requirement 69 ms: met.
- **`LX_FIT_PX=1600`, 1600×1069** — p50 **65.5 ms**, p95 **67.7 ms**, min 61.8, max 71.4. Requirement 69 ms: met.

Both medians are inside the claimed figures (`46.5`/`49.2` and `66.7`/`71.2`) and both are far below the 91.4 ms p50
P5-03v measured at 1600, so the stage-2 fix reproduces here. `gpu` reports `unavailable` at both sizes, as in P5-03v.

Supporting lines from the same runs (Fit / 1600): committed frame p50 46.5 / 65.6 ms, release-to-visible 0.1 / 0.1 ms,
variation first tile 32.6 / 41.3 ms, all five tiles 130.2 / 173.5 ms, compare first tile 33.8 / 41.9 ms, all four tiles
110.2 / 145.0 ms, colour-touch drag 144.2 / 218.8 ms p50. First frame: `input_to_visible_ms=997.7` at Fit
(`engine_init_ms=355.5`, `render_ms=531.0`) and `1014.6` at 1600 (`render_ms=544.8`).

## 4. Screenshots

All six files were rewritten by run 4; each size line matched the claim:

- `1920x1080: photo 1217.0x814.0 (47.77%), render 1217x814`
- `2560x1080: photo 1502.0x1004.0 (54.54%), render 1502x1004`
- `3440x1440: photo 2040.0x1364.0 (56.17%), render 2040x1364`

Regenerated: [1920×1080](../ui/shots/p5-05-1920x1080.png), [2560×1080](../ui/shots/p5-05-2560x1080.png),
[3440×1440](../ui/shots/p5-05-3440x1440.png), [hover](../ui/shots/p5-05-hover.png),
[colour touch](../ui/shots/p5-05-colourtouch.png), [compare](../ui/shots/p5-05-compare.png). Rendered through Slint's
in-memory software renderer, offscreen.

## 5. Hash check

```
F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665  C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF
F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665  C:\Dev\LUMINEXIS\bench\work\corpus\d750.nef
```

Identical before and after; the loop raised nothing. Both paths hash to the same value because the bench copy is the
same fixture.

## 6. Warnings

Nothing beyond `LNK4078: multiple '.drectve' sections found with different attributes (00100A00)` from
`libwinit-*.rlib`, raised once per link unit (`bin "lx-app"`, `lib test`, and each of the nine integration test
binaries, several shown as `(1 duplicate)`). No rustc warning of any other kind appeared in any of the six logs.

Two non-warning diagnostics worth recording: darktable's `[iop_lens]: could not load Lensfun database` stderr pair at
engine init (present in every rendering run, harmless to these results), and PowerShell's `NativeCommandError` wrapper
raised by the redirect of cargo's stderr; neither is a compiler or test warning.
