# P4-24 — GPU regressions from P5-03 / P5-05v

Status: done. Measured 2026-12-15 on the P4-14 machine (RTX 4090, Windows, Vulkan, timestamp period 1 ns). Headless. No window was opened. No git command that writes history. `lx-app` UI sources were not edited. `ports/*/tests` were not edited. No tolerance was loosened and no test was deleted.

## 1. Rotated-frame failure

`lx-app` `tests/gpu_rotated.rs:99` was the linear sigmoid assert (`max_abs <= 1e-5` and `p999 <= 5e-6`). P5-05v reproduced it exactly:

```
ErrorStats { max_abs: 0.34675905, p999: 0.020651147, de_max_x100: 24.190031,
de_p999_x100: 3.4660325, worst: 3623950, n_lanes: 6841600 }
```

`n_lanes` is 1069×1600×4. The exposure bit-exact check above that line had already passed. The display gate later in the same test was never reached.

The stride unpack is not what moved those pixels. Exposure on this same padded frame (width 1069, device stride 1072) is bit-exact, and it uses the same upload pad, the same readback unpack, and the same `y * stride + x` index as sigmoid. A shifted row would not leave a p99.9 of 0.021 with a tail out at 0.35.

What the pipe actually did, after P4-17, was run the middle stages on every `run()`. The app and this test upload a `pre:sigmoid` working image (the history modules are already in it) and only call `set_exposure` and `set_sigmoid`. The defaults still dispatched were sharpen (radius 2.0, amount 0.5, threshold 0.5), colorequal (`use_filter` 1), color balance RGB, the RGB curve, the base curve, and AgX. That is a second grade. `read_exposure` stayed bit-exact because, after a plan that includes colorequal or the RGB curve, `run` restores the working image and dispatches exposure again. `read_sigmoid` is the buffer from before that restore, so it saw the extra grade. Display encodes AgX's output, so the display-versus-`encode(sigmoid)` check would have failed next.

The suffix is exposure → sigmoid → display again. Sharpen, colorequal, color balance, the curves, and AgX stay copies until the matching setter turns that stage on. `Plan::touch` dirties a stage even when its uniform key already matches the seeded default, so the first real `set_*` runs the twin. `eval_*` still dispatches the real shaders; the live flag is only consulted by `run`. `examples/gpu_bench.rs` calls the setters before it times a frame, so the bench still measures the twins rather than the copies.

`gpu_rotated` was not edited. After the change, EV 0 on the 1069×1600 Fit (same gates as before):

| comparison | max_abs | p99.9 | ΔE×100 max | ΔE×100 p99.9 | worst lane |
|---|---|---|---|---|---|
| sigmoid vs CPU exposure+sigmoid | 5.960464e-7 | 1.192093e-7 | 0.8306295 | 0 | 4072802 |
| display vs encode(GPU sigmoid) | 1 | 0 | 0.1950075 | 0 | 470322 |
| bridge reference vs GPU display | 1 | 0 | 0.8306295 | 0 | 110033 |

The sigmoid and display gates pass (sigmoid max abs 1e-5 / p99.9 5e-6 / ΔE×100 1.0 and 0.1; display max abs 1, p99.9 0, ΔE×100 0.5 and 0.1). The bridge-versus-GPU ΔE×100 of 0.83 still fails the 0.5 gate, so `assert!(!passes_display_gate)` at EV 0 stays red on purpose. That is the P4-16 result (ΔE×100 about 0.83). EV 0.25, 0.50, and 0.75 also pass the sigmoid and display gates. Exposure stays bit-exact at each stop. The test's own hash of the bench RAW matched before and after.

New `lx-pipe` lib test `odd_widths_and_rotated_frames_match_the_suffix` (same gates, plus the existing sharpen twin bound of 2e-4, which is not a loosened assert):

| frame | sigmoid max_abs | sigmoid p99.9 | display |
|---|---|---|---|
| 1599×36, stride 1600 | 2.682209e-7 | 2.086163e-7 | exact (max abs 0, ΔE 0) |
| 17×64, stride 32 | 1.788139e-7 | 1.788139e-7 | exact |
| 1069×1072, stride 1072, portrait | 2.682209e-7 | 2.086163e-7 | exact |

Exposure is bit-exact on all three. Height 1072 is the real rotated width with the frame kept taller than it is wide; the full 1069×1600 photo is `gpu_rotated`. Sharpen engaged on 35×80 (portrait, stride ≠ width, both sides large enough for the default radius): max abs 0, under the 2e-4 twin bound.

`slider_reruns_from_the_edited_stage_and_keeps_the_upload` still passes: first `run` is `Stage::ALL`, an unchanged second `run` dispatches nothing, a sigmoid edit restarts at sigmoid, and an exposure edit does not upload again.

## 2. libgomp delay-load

`cargo:rustc-link-arg` applies only to the package that prints it. `lx-pipe/build.rs` already delay-loaded libgomp into lx-pipe's own test executables. It never reached `lx-app.exe`, which had a normal import of `libgomp-1.dll` and died with `0xc0000135` unless `runtime/darktable/bin` was on `PATH`.

A `/DELAYLOAD` string inside a `.drectve` section does not fix that. `link.exe` reports `LNK4229: invalid directive '/DELAYLOAD:libgomp-1.dll'` and ignores it. The GCC section on `commit_like.c` also lacked the Info+Remove flags, so it was copied into the image as data. The MSVC `delay_gomp.c` in the tree had the pragma and no referenced symbol, so the linker dropped the object. Referencing it (tried, then removed) produced LNK4229 and still left a normal import.

The flag has to be on the final link line. `lx-app/build.rs` now passes `/DELAYLOAD:libgomp-1.dll` and `delayimp.lib`, the same two arguments `lx-pipe/build.rs` and `lx-op-colorequal/build.rs` already pass for their own binaries. The unused `delay_gomp.c` is gone, and the unused GCC `.drectve` bytes are gone. The body of `lx_colorequal_luts` is unchanged.

`dumpbin /DEPENDENTS` on `target/release/lx-app.exe` (23,679,488 bytes, linked 2026-12-15 02:21):

- regular dependencies do not include `libgomp-1.dll`
- delay-load dependencies: `libgomp-1.dll`

`lx-app --help` with `PATH` set to only `C:\Windows\System32` printed the usage text and exited 0. No window. The DLL is loaded only if the LUT runs; `commit_params` still calls `SetDllDirectoryW` on `ports/lx-op-colorequal/target/native-dll` before that call.

Colorequal Gate 1 (`cargo test --manifest-path ports/lx-op-colorequal/Cargo.toml --test oracle`, `gate1_commit_data_is_bit_exact`): 18 fixtures, 0 field/LUT diffs. Gate 2 is the pre-existing pixel mismatch recorded in P4-11 (Leica q05 still `expected=0x36350000 actual=0x355c0000`). That assert was not changed.

## Commands

From `luminexis`, with Cargo on `PATH` and `LX_RUNTIME` pointed at `luminexis/runtime/darktable`. The runtime `bin` was on `PATH` for the GPU tests. `--help` was not.

```
cargo test -p lx-pipe --lib odd_widths_and_rotated_frames_match_the_suffix -- --test-threads=1 --nocapture
cargo test -p lx-app --test gpu_rotated -- --test-threads=1 --nocapture
cargo test -p lx-pipe --test gpu_twin slider_reruns_from_the_edited_stage_and_keeps_the_upload -- --test-threads=1 --nocapture
cargo build -p lx-pipe --example gpu_bench
cargo build -p lx-app --release
```

Oracle, from the port (it is not a workspace member):

```
cargo test --manifest-path ports/lx-op-colorequal/Cargo.toml --test oracle -- --test-threads=1 --nocapture
```

Startup probe, `PATH=C:\Windows\System32`:

```
target\release\lx-app.exe --help
```

## Originals

SHA-256 after the runs, both files:

`F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`

- `C:\Dev\LUMINEXIS\bench\work\corpus\d750.nef`
- `C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF`

`gpu_rotated` also hashed the bench copy around the render and required the two digests to match.
