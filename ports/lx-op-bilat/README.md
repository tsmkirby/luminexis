# lx-op-bilat

Rust CPU port of darktable 5.6.2 Local contrast, with two modes and six logical bilateral splat slices (independent of executor thread count).

The process API takes interleaved Labx input/output, width and height, parameters, input scale and ROI scale. The default local Laplacian writes L,a,b and preserves the existing destination fourth lane. Bilateral copies all four channels and updates L.

## Verification

From the worktree root, generate ignored shipped-object references:

```powershell
$env:CARGO_BUILD_JOBS='6'
$env:LX_THREADS='6'
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/build.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/capture.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/photo.py
cargo test --offline --release --manifest-path ports/lx-op-bilat/Cargo.toml
```

The oracle uses the original shipped module and common helper objects. Both modes pass 34 captures with exact float bits; see ../../docs/ports/bilat.md for source and numerical evidence, and ../../docs/tasks/P4-76-result.md for remaining cases, benchmark results and external darktable timing instructions.
