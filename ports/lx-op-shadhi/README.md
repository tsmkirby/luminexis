# lx-op-shadhi

CPU implementation of darktable 5.6.2 shadows and highlights. Four-channel Lab input/output.
The original v5 defaults select bilateral, and Gaussian is selected by algorithm 0.
Bilateral accumulation is pinned to the one-slice shipped oracle.

## Reproduce

From the worktree root, in PowerShell:

```powershell
$env:CARGO_BUILD_JOBS = '6'
$env:LX_THREADS = '6'
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-shadhi/cref/build_shipped.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-shadhi/cref/capture_full.py
cargo test --offline --release --manifest-path ports/lx-op-shadhi/Cargo.toml
cargo run --offline --release --manifest-path ports/lx-op-shadhi/Cargo.toml --example bench
```

The gate links the original shadhi, Gaussian and bilateral objects and compares every
lane by its u32 bit pattern. Captures and generated binaries go in target/cref.
The gate also reads the existing Leica pre-sharpen Lab fixture, and captures a second
crop from the full Leica DNG through the installed headless CPU bridge.

See docs/ports/shadhi.md and docs/tasks/P4-77-result.md for coverage, lowering evidence,
external darktable timing commands and remaining work.
