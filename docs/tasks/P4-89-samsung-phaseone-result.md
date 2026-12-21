# P4-89 Samsung SRW, Phase One IIQ and Leaf MOS

## Source trace and gate plan

- `SrwDecoder.cpp` selects Samsung TIFFs, resolves fallback camera modes and maker-note WB, and routes the four compression tags to packed TIFF or V0/V1/V2. Samsung maker-note rebasing is already in the TIFF core. V0 uses ordered row offsets and a final CFA swap. V1 uses a 10-bit prefix lookup and two predictors. V2 has its own header, row alignment, scale, motion and difference-length history.
- `IiqDecoder.cpp` checks the IIQ signature and accepts format 3. It reads little-endian entries relative to byte 8, sorts the physical row offsets, decodes independent rows with `PhaseOneDecompressor.cpp`, and restores black level and white balance. Calibration applies bad columns and pixels, luma and chroma grids, and four black-relative spline curves. The vendored decoder shares the row slicing pattern with Samsung V0.
- `MosDecoder.cpp` tests for Leaf with no IIQ magic and falls back to Camera Library software and XMP identification. It reads TIFF-endian uncompressed 16-bit samples and parses Leaf neutral ratios. JPEG compressions 7 and 99 are rejected by the vendor.
- Before decoding, computed SHA-256 for the ten corpus originals and the manifest. The gate will compare all dump fields and pixels or typed failures at one and eight workers, exercise paths missing from the corpus with synthetic fixtures, and time raw decode without startup.

## Done

- Added SRW, IIQ and MOS in the existing registry. The family reuses shared TIFF and maker-note parsing, camera support and crop, uncompressed unpacking, bit streams, bad-pixel map handling and spline curves.
- SRW includes the declared and mislabeled packed TIFF paths, Samsung V0 ordered stripes and CFA swap, V1 prefix-coded differences, and V2 aligned rows with all motion, scale and length modes. Camera lookup uses the CFA IFD depth where the database has that mode and falls back to the model record. White balance subtracts the maker-note black values from the corresponding R, G and B levels.
- IIQ includes little-endian private entries, nonmonotonic physical strip offsets, initial length validation, variable-width prediction and literal tails. Phase One rows are independent and use disjoint output slices when multiple workers are requested. Row failures are recorded and the other rows are decoded before returning the fatal error. Sensor defects, luma and chroma calibration, black level and the black-relative quadrant curves follow their order in the calibration directory.
- MOS includes strip and tile selection, TIFF-endian 16-bit reads, the Leaf/IIQ magic distinction, Camera Library with XMP camera identification, and neutral-ratio WB parsing. The native JPEG and IIQ format rejections are preserved.
- The first corpus gate matched all ten files. The P40+ fixture labeled IIQ S carries format 3 and decodes. The two Sv2 files carry format 6 and reject. The Aptus 22 MOS has compression 99 and rejects. Three additional IIQ option cases match the native archive with corrections or bad-pixel interpolation disabled.

## Measured

- All ten corpus files match at one and eight workers. Seven successful decodes match for every dump field and all uncropped pixel bits. The three rejections match `decode_raw/RawDecoder`. Each implementation's entire dump is SHA-256 invariant across worker counts for every file. All ten input hashes match the manifest before and after decoding, and the manifest hash is unchanged.
- The Samsung EX1 exercises packed 14-bit TIFF with compression 32769. The NX1 exercises V2 at 14 bits, and both NX500 files exercise V2 at 12 bits. The Credo 40, P20+ and P40+ successes exercise the IIQ L predictor and defect, luma and chroma calibration. Credo 40 also carries quadrant multipliers.
- The synthetic gate contains 103 files, with 45 successes and 58 typed rejections. It checks 12/14-bit packing in both orders, a 16-bit payload with a 14-bit declaration, camera-mode fallback and the Samsung IFD-relative maker note. It also checks Samsung V0/V1, V2 flag combinations, motion modes, length history and output clipping, both MOS TIFF byte orders and storage layouts, MOS software/XMP and WB, IIQ unordered offsets, all Phase One length codes, calibration and unsupported RawFormat values. Success dumps match byte-for-byte. Every synthetic dump is invariant across one and eight workers within its implementation.
- The three option comparisons cover disabling IIQ calibration, including a duplicate correction record that would otherwise reject, and disabling bad-pixel interpolation. The release archive and Rust option probes give byte-identical output at both worker counts.
- `CARGO_BUILD_JOBS=4 cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets` passed 46 tests. Formatting checks passed for the family modules.

CPU timing uses the existing archive-linked and Rust release timing probes from the Sony gate. The timed batch includes dispatch, camera support, pixel and metadata decode, and cleanup. Each process loads the input and camera database once, writes a handshake after one warmup, then runs 15 successful decodes or 2,000 rejections. Windows `GetProcessTimes` supplies process user plus kernel time. Startup, input and camera XML I/O, warmup, dump I/O and comparison are outside the measured interval. Each pair below is archive / Rust CPU milliseconds per decode.

- Phase One P40+ at one worker took 94.792 / 123.958 ms. At eight workers it took 101.042 / 146.875 ms.
- Phase One IQ180 Sv2 rejection took 0.016 / 0.000 ms at one worker and 0.023 / 0.008 ms at eight.
- Phase One P20+ took 160.417 / 198.958 ms at one worker and 175.000 / 210.417 ms at eight.
- Samsung NX1 took 136.458 / 320.833 ms at one worker and 139.583 / 338.542 ms at eight.
- Leaf Credo 40 IIQ L took 406.250 / 642.708 ms at one worker and 521.875 / 538.542 ms at eight.
- Samsung EX1 took 5.208 / 8.333 ms at one worker and 7.292 / 9.375 ms at eight.
- Leaf Aptus 22 MOS rejection took 0.023 / 0.008 ms at one worker and 0.023 / 0.008 ms at eight.
- Samsung NX500 normal compression took 207.292 / 348.958 ms at one worker and 140.625 / 362.500 ms at eight.
- Leaf Credo 40 Sv2 rejection took 0.031 / 0.008 ms at one worker and 0.023 / 0.008 ms at eight.
- Samsung NX500 lossless compression took 163.542 / 346.875 ms at one worker and 171.875 / 334.375 ms at eight.

The zero reading for the IQ180 Rust rejection is below the process CPU clock's reported resolution. The successful cases used more CPU in Rust in this run. The CSV also records elapsed time.

### Reproduce

Build the release example and set the OpenMP count explicitly for each call. The family runner also sets `LX_THREADS`. The archive and this family read `OMP_NUM_THREADS`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image
foreach ($workers in 1,8) {
    $env:OMP_NUM_THREADS = "$workers"
    & ports/lx-rawspeed/oracle/compare_family.ps1 -Folder bench/work/rawcorpus -Workers $workers
}
```

The workspace-local synthetic generator, timing runner, option probes, logs and measurements are under ignored `ports/lx-rawspeed/target/p485/samsung-phaseone/`. With `C:/msys64/ucrt64/bin` on PATH, run `fixtures.py`, `options.py` and `timings.py` with `C:/msys64/ucrt64/bin/python.exe`. Timing uses the existing `sony_timing` example and the archive-linked `sony_timing.exe` built as in the [Sony result](P4-87-sony-result.md). The existing archive dump executable was reused.

## Open

- Camera-original Samsung V0/V1 and uncompressed MOS coverage is absent from this corpus. The corresponding gates use synthetic files.
- IIQ row failures reject the whole decode. Rust records row errors in image order and leaves unwritten samples zero in the failed image. The native error log follows OpenMP arrival order and the unwritten allocation has no defined byte value. Native bad-pixel map transfer also assumes a defect's row is in bounds. The Rust core bounds-checks that row through `RawImage::transfer_bad_pixels_to_map`. The shared Rust core already provides the bounds check and initialized storage.
