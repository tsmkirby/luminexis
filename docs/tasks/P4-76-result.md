# P4-76 phase 1 progress

## Done
- Read PORTING.md, sharpen/toneequal crate and oracle patterns, darktable CPU module, Laplacian and bilateral implementations. Initial source dossier: docs/ports/bilat.md.
- Source hashes (SHA-256): bilat.c 612055C9C3B9C6DD4475C58BC40CAA3EBD2A0594C214BFA967D826201E03E88F; locallaplacian.c 10C69AA4D3D2EC35040A6B583B1E2D36CA4E408E879F81A692131DF79D4828B5; bilateral.c 7D27A02FB72C518FDFEB82A9DD9B9591811FD30ABBB44413FB8CC6F998F48781.
- Shipped objects pre-hashes: introspection_bilat C8BC137BEF5FF6A8B1D0DFF08AF061C0C870FEA81B019B90B8A71027A0CD1784; locallaplacian A0AB9A443383E367BD5220F3112F69B3E1FD61EDA5BAD972D407C2441B7FF80B; bilateral 23C2A0B37EF05F4DA3C376AB6305D15FFDE2B29BEF47CFB93EA65029D39949F6.

## Verified
- Source call path and parameter/scale behaviour. No parity claim yet.

## Next
- Implement scalar Laplacian, then bilateral; shipped oracle and lowering; thread invariance; full Leica timing.

## Done (continued)

- Both CPU implementations are in ports/lx-op-bilat. Module API accepts interleaved Labx, mode/parameters, iscale and roi_scale. No GPU.
- Built and linked unmodified shipped objects; hashes verified after linking. A local lowering rebuild matched each shipped common object's .text byte for byte. First oracle run exposed mismatches; recovered GCC arithmetic trees, folded fast-exp constant, vector/scalar-tail curve arithmetic, reciprocal gamma centers, bilateral weights and separable interpolation. Gate passed without tolerance.
- Captured 34 cases: 24 flat/gradient/edge/noise/extreme synthetic variants across both modes and varied size, three tiny no-write Laplacian inputs, five parameter/scale extremes, both modes on real 129x97 Leica crop. Binary fixtures reside only in target/oracle. The crop is from LibRaw linear sRGB converted to Lab D50 and is shared identically between Rust and oracle.
- Added lx-par row bands for the main Laplacian kernels and fixed six logical bilateral slice bands; sequential deterministic merge. Added thread-invariance gate.
- Full Leica M10 5984x3992 (23.89 MP) timing completed, using full LibRaw linear sRGB demosaic converted to Lab before timing. Input/output allocations outside the measurement; internal allocation included. Six worker pool, release, one warmup and three measured iterations per mode.

## Verified (continued)

- cargo test --offline --release: exact shipped pixels (34 cases), thread invariance (521x197, both modes). Fresh-process oracle runs LX_THREADS=1,2,3,4,5,6 all passed. The six-thread shipped oracle gives different results from the one-thread oracle for a 17x19 bilateral gradient (9 differing float lanes); fixed logical slices are intentional.
- A partition diagnostic initially observed no difference on 31x33 bilateral noise, then found the gradient witness. An attempted one-thread 32x16 edge oracle aborted with Windows heap corruption (0xc0000374); six-thread original capture passes. Diagnostic now uses defined gradient and Laplacian witnesses. No command exceeded ten minutes.
- Source SHA-256 after reading matches all three prior hashes. Objects after link/rebuild match pre-hashes. Leica working RAW SHA-256 before/after crop and full decode: 26BE5E06DFB53A2938DAB3CA8F06024533A9C0DD0C652938F39EB48BC325F95E.
- Full Leica Laplacian default: warmup 2.350984 s; measured 1.594532, 1.212954, 1.324109 s; median **1.324109 s**.
- Full Leica bilateral (range 20 spatial 50 detail .25): warmup .286071 s; measured .270099, .289300, .293132 s; median **.289300 s**.

## Next / remaining

- External darktable CPU timing comparison. Commands below. No darktable-cli invoked in this session. The Rust input is a LibRaw-decoded Lab image, so compare module runtime at equal dimensions and parameters, not end-to-end pipelines.
- Independent dossier review; additional shipped fixtures in ports/fixtures/bilat can extend validation to intermediates, legacy migrations, skewed aspect ratios, allocation failures, and nonfinite/invalid parameter cases. Tiny min dimension 2 or 3 hits undefined source indexing; current Rust chooses input copy. Legacy parameter migration is documented but not yet exposed as a Rust API. Bilateral extremely narrow grid boundary handling needs an audit; no universal bit-exact claim for undefined source behaviour.
- Further optimization of serial bilateral blur/slice and Laplacian padding/output can follow if needed. No GPU twin.

## Reproduction

Run in the worktree with CARGO_BUILD_JOBS=6, LX_THREADS=6:

```powershell
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/build.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/lowering.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/capture.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/photo.py
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/partition_probe.py
cargo test --offline --release --manifest-path ports/lx-op-bilat/Cargo.toml
& C:/msys64/ucrt64/bin/python.exe ports/lx-op-bilat/cref/full_photo.py
cargo run --offline --release --manifest-path ports/lx-op-bilat/Cargo.toml --example bench -- ports/lx-op-bilat/target/oracle/leica.ppm
& C:/msys64/ucrt64/bin/python.exe -B ports/lx-op-bilat/cref/timing_xmp.py
```

## External CPU timing commands (PowerShell)

The XMP generator creates both sidecars in the ignored target/oracle directory. Use explicit sidecar arguments and a disposable copy of Leica for external trials.

```powershell
Set-Location C:/Dev/LUMINEXIS-localcontrast
$env:OMP_NUM_THREADS='6'
$work='C:/Dev/LUMINEXIS-localcontrast/ports/lx-op-bilat/target/oracle'
Copy-Item -LiteralPath bench/work/corpus/leica.dng -Destination "$work/leica-timing.dng"
& 'C:/Users/tsmki/AppData/Local/Programs/darktable/bin/darktable-cli.exe' "$work/leica-timing.dng" "$work/leica-laplacian.xmp" "$work/leica-laplacian.tif" --icc-type LIN_REC2020 --icc-intent RELATIVE_COLORIMETRIC --hq true --apply-custom-presets false --core --configdir "$work/dtcfg" --cachedir "$work/dtcache" --library ':memory:' --conf write_sidecar_files=never --conf plugins/imageio/format/tiff/bpp=32 --conf plugins/imageio/format/tiff/compress=0 --conf opencl=FALSE --disable-opencl -d perf --threads 6
& 'C:/Users/tsmki/AppData/Local/Programs/darktable/bin/darktable-cli.exe' "$work/leica-timing.dng" "$work/leica-bilateral.xmp" "$work/leica-bilateral.tif" --icc-type LIN_REC2020 --icc-intent RELATIVE_COLORIMETRIC --hq true --apply-custom-presets false --core --configdir "$work/dtcfg" --cachedir "$work/dtcache" --library ':memory:' --conf write_sidecar_files=never --conf plugins/imageio/format/tiff/bpp=32 --conf plugins/imageio/format/tiff/compress=0 --conf opencl=FALSE --disable-opencl -d perf --threads 6
```

Record the `processed 'bilat' on CPU` timing, one warmup + three measurements with unique output filenames, and compare median against the above.

Environment note: the sandbox denied a Windows CIM memory query and a read-only Test-Path check of the installed darktable-cli executable. Neither was a build path; all crate builds and shipped-object harness builds succeeded in the worktree. The external command uses the same installed executable path as bench/dt_bench.py; its runtime availability must be verified externally.
