# P4-89 Olympus and OM System ORF

## Done

- Registered `orf` for the four vendored make strings, with decoder version 3. It selects the first IFD with strip offsets, validates the strip table and bounds, and includes gaps between strips in the decode span. It implements little-endian control-byte packing, packed MSB32, 12-bit left-aligned samples in both byte orders, even and odd MSB fields aligned to 2,048 bytes, and 12- and 14-bit entropy decoding. The entropy loop retains per-row adaptation, signed residuals, long escapes, wrapping 16-bit reconstruction and the two-column, two-row predictor.
- Ported EXIF CFA and ISO handling, camera database defaults and crop, the legacy red and blue WB tags, and the newer image-processing tags for WB, black levels and valid bits. The black-level mapping uses the CFA after camera crop and multiplies levels by four in the 14-bit case. The shared TIFF parser handles `OLYMP`, `OLYMPUS` and `OM SYSTEM` headers. The source trace follows vendored `decoders/OrfDecoder.cpp`, `decompressors/OlympusDecompressor.cpp` and `tiff/TiffIFD.cpp`.
- All five original files matched the native archive byte-for-byte, including uncropped pixel bits and every serialized image and metadata field. Each file had identical dumps across one and eight workers and retained its manifest SHA-256.
  - C5060WZ uses the old maker note and split-field packing across 122 strips.
  - E-10 uses the old maker note and big-endian, left-aligned data across 15 strips.
  - E-M5 Mark II high-res uses the new Olympus maker note and control-byte packing.
  - STYLUS1,1s uses the new Olympus maker note and 12-bit entropy decoding.
  - TG-7 uses the OM SYSTEM maker note and 12-bit entropy decoding.
- The 64 synthetic inputs produced 29 exact images and 35 matching rejections at each worker count. The successful images match every serialized field and uncropped pixel bit. Each rejection matches the failure stage and exception class. Both implementations produced worker-invariant dumps for all cases.
- The synthetic cases cover each packing path, both TIFF byte orders, a partial MSB32 word, aligned and padded split fields, the first strip IFD, inter-strip padding, default and explicit valid bits, both entropy depths, signed residuals, both adaptation regimes, the long escape, all predictor outcomes, legacy WB precedence, modern WB counts and types, CFA remapping and 14-bit level scaling. Rejections cover camera eligibility and support, unsupported compression and depths, invalid dimensions and slice tables, truncated payloads, and malformed CFA and maker-note fields.
- `cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets` passed 41 tests with four build jobs. The ORF Rust regression covers invalid component count before allocation. Formatting checks passed for the new Rust files.

To reproduce the parity gates from the worktree root:

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image
foreach ($workers in '1','8') {
    $env:OMP_NUM_THREADS = $workers
    & ports/lx-rawspeed/oracle/compare_family.ps1 -Folder bench/work/rawcorpus -Workers $workers
}
& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/src/decoders/orf/oracle_tests.py
```

## Measured

The release probes use the shipped RawSpeed static archive and the release Rust crate. They load the input and camera database once, warm up once, then run 15 decodes per worker setting. Windows `GetProcessTimes` measures user and kernel time from the post-warm-up handshake through process exit. Each iteration includes dispatch, support checks, pixel decoding, metadata and cleanup. Startup, file I/O, camera database loading, warm-up and dump I/O are outside the measured batch. ORF decoding is serial in both implementations.

Mean CPU milliseconds per file are shown as archive / Rust.

- C5060WZ took 5.21 / 21.88 ms at one worker and 5.21 / 21.88 ms at eight.
- E-10 took 3.13 / 2.08 ms at one worker and 2.08 / 2.08 ms at eight.
- E-M5 Mark II high-res took 46.88 / 46.88 ms at one worker and 47.92 / 43.75 ms at eight.
- STYLUS1,1s took 105.21 / 115.63 ms at one worker and 112.50 / 132.29 ms at eight.
- TG-7 took 122.92 / 130.21 ms at one worker and 112.50 / 140.63 ms at eight.

The timing run reuses the generic drivers in `oracle/sony_timing.cpp` and `examples/sony_timing.rs`. The runner and CSV with CPU and elapsed measurements are `target/p485/olympus_bench.py` and `target/p485/olympus-timings.csv`, relative to the crate. The runner verifies the original SHA-256 hashes before and after timing.

## Open

- The shared TIFF API accepts a TIFF header at byte zero. It does not expose the equivalent of the vendored standalone `TiffRootIFD(nullptr, ranges, DataBuffer, offset)` constructor. The family-local reader handles the direct image-processing fields, preserving the containing maker note's byte order and offset base. Generic nested IFD traversal within that private directory is outside the local reader. ORF only queries its direct tags.
- Coverage for 14-bit compressed ORF, little-endian unpacked ORF and MSB32 ORF comes from the synthetic archive gate.
- Split-field decoding on the C5060WZ took 4.2 times the archive CPU time in both runs.
- Crate-wide Clippy with warnings denied reports existing lints in Panasonic, Fujifilm, Canon and Sony files. It reports none in the ORF files.
