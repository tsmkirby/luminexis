# P4-87 DNG result

## Implemented

- Registered `dng` through one entry in `register_families!`. The TIFF decoder selects the first eligible raw IFD, validates strip and tile ranges, and handles ActiveArea, default crop and scale, CFA phase, linearization, black levels, masked areas, white level, D65 color matrix, white balance and camera identity.
- Ported the uncompressed and lossless JPEG slice paths using the shared core. Added floating-point Deflate with a cached pure-Rust `flate2` backend and predictors 3, 34894 and 34895. Ported GoPro VC-5 tag parsing, the run/value decoder, inverse wavelets and log curve.
- Wired the shared opcode interpreter to List1. List2 handling is present behind successful lossy decode. List3 has no call site in the vendored DNG decoder.

## Verification

The archive and Rust agreed on **all 11 supplied DNGs**. That includes the ten CC0 files in `bench/work/rawcorpus` and `bench/work/corpus/leica.dng`. Successful dumps matched every serialized field and every pixel bit. Across both tools, changing `OMP_NUM_THREADS` from 1 to 8 produced identical dumps for each input. The archive uses OpenMP. The Rust slice decoder is serial.

The gate also passed **76 synthetic fixtures** at both settings, for **174 comparisons** in total. Typed failures matched on stage and class. Coverage includes:

- Little- and big-endian uncompressed integers at every depth from 1 to 16, and 16/24/32-bit floats in both TIFF byte orders.
- Lossless JPEG partial tiles, two- and four-component stream layouts, and pre-1.1 versus later diff-16 handling.
- Deflate in partial RGB tiles for all nine combinations of float depth and predictor, including subnormals, infinities and NaNs. Corrupt streams and invalid predictors were rejected.
- VC-5 RGGB and GBRG, signed high-pass values, prescale and padded wavelet dimensions on constructed streams.
- Every implemented opcode ID, combined trims and bad pixels, float plane and pitch selection, optional and mandatory opcode rejection, malformed lists, crop, masked areas, black deltas, linearization and matrix-derived white balance.

All 27 existing Rust tests passed, and offline Clippy passed with warnings denied. The eleven inputs and the archive retained their original SHA-256 hashes. The archive executable was reused.

## CPU timings

One release run over the eleven supplied files took 1.03 s archive CPU and 2.34 s Rust CPU at one worker. At eight workers it took 1.23 s archive CPU and 2.47 s Rust CPU. Corresponding wall times were 1.08 s / 2.47 s and 1.12 s / 2.64 s. Windows `GetProcessTimes` measures each whole decoder process, including camera XML, reads and dump writing. The Rust comparison ran separately, outside the measured time. These are single-run measurements in `ports/lx-rawspeed/target/p487/final-gate.csv`.

## Remaining

- Lossy JPEG DNG compression `0x884c` still returns a decode error in Rust. A differential probe of cached `jpeg-decoder` 0.3.2 differed in 55 of 1,173 samples on the archive's 4:4:4 fixture and 113 of 1,173 samples on its 4:2:0 fixture. The candidate was excluded. The exact libjpeg IDCT, upsampling and color path remains open, along with end-to-end List2 coverage.
- VC-5 has synthetic archive parity. The supplied corpus has no GoPro VC-5 sample. VC-5 dimensions too small for the three-tap boundary filters and malformed-stream diagnostics still need broader coverage.
- The serial Rust decoder has no threaded throughput measurement. Additional malformed-file warning text and float linearization warning multiplicity remain outside the verified gate.

## Reproduce

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image
& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/oracle/compare_dng.py all
```
