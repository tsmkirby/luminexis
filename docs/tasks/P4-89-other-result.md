# P4-89 RawSpeed other families

## Source trace

The source references below are relative to vendored src/librawspeed. The eight decoders report version 0. The TIFF decoders identify the case-sensitive Make through getID. NakedDecoder is reached after the normal container parsers through the camera database's filesize index.

- SimpleTiffDecoder.cpp:41 selects the widest IMAGEWIDTH directory, takes the first strip and validates the declared span and nonzero dimensions. MefDecoder.cpp:44 uses 12-bit MSB data from the strip offset through EOF. ErfDecoder.cpp:45 uses the declared span and a control byte after each ten samples, then derives WB from EPSONWB. DcsDecoder.cpp:51 requires a 256-entry SHORT gray response curve and decodes byte samples with optional dithering.
- DcrDecoder.cpp:57 requires compression 65000, a Kodak private IFD, a 1024- or 4096-entry SHORT curve and optional 72-entry WB. KodakDecompressor.cpp:47 and :72 validate dimensions and minimum length and read 256-pixel segments. Each segment resets even and odd predictors. Short segments of four modulo eight start with a special 16-bit load before word-swapped refills.
- KdcDecoder.cpp:58 adds two offset entries, bounds the uint32 sum and applies the EasyShare offset hint. Compression 7 uses 12-bit MSB data and hidden sensor dimensions. Private floating-point WB can be overwritten by the ordinary 734- or 1502-byte blob.
- StiDecoder.cpp:48 uses the first tile-bearing directory and accepts compression 1, reading the first tile as 16-bit MSB. ThreefrDecoder.cpp:51 uses the second strip-bearing directory, accepts 16-bit little-endian or Hasselblad lossless JPEG and applies TIFF levels and reciprocal WB after database metadata.
- HasselbladLJpegDecoder.cpp:38 validates dimensions and restart interval and selects a symbol-only prefix decoder. HasselbladDecompressor.cpp:83 reads two symbols before either difference from an MSB32 stream, resets the two predictors per row, handles the special positive 65535 code and writes modulo 65536.
- NakedDecoder.cpp:41 resolves the four named bit orders and defaults to MSB16. Raw decoding uses camera hints for dimensions, offset, depth and filesize. Support and metadata use the selected camera's exact mode.

## Progress

Six manifest entries and two headerless Canon files identified. The existing native archive executable is available. Corpus and synthetic verification will use the strict comparator at both worker counts.

The eight camera files passed the strict initial gate at one and eight workers. All four dumps per input have identical SHA-256 hashes. The six rawcorpus files match the manifest and all eight originals retained their pre-gate hashes. The supplied native archive was reused. Synthetic cases and process CPU measurements are in progress.

## Done

- Registered Mamiya MEF, Kodak DCR, DCS and KDC, Epson ERF, Sinar STI, Hasselblad 3FR and headerless CHDK. The only shared source edit is the family registration line.
- All eight requested camera files passed at one and eight workers. That covers the six manifest files and the Canon PowerShot A640 and SX220 HS headerless CRWs. For each input all four archive and Rust dumps had the same SHA-256 hash, including every serialized RawImage and metadata field and every uncropped pixel bit. The six manifest hashes matched and the eight originals retained their initial hashes through the timing run.
- An additional Canon EOS D30 CIFF case used a camera database with an explicitly unsupported CHDK entry of the identical filesize. Both implementations selected CIFF, decoded the file and produced identical dumps at both worker counts. The original hash stayed unchanged.
- All 94 synthetic cases passed at both worker counts. The 48 successes matched complete dumps, including the recoverable KDC WB warning. The 46 rejections matched failing stage and exception class. Each implementation was invariant across worker counts. Many cases also check pixels against values computed while generating the fixture.
- The synthetic gate covers MEF's widest-directory selection and tail reads, DCS curve validation and corrected and uncorrected bytes, both DCR curve widths and Kodak segment refill layouts, signed/residual bounds and WB, KDC private WB and both ordinary WB lengths, two EasyShare offset thresholds, nested private directories and maker notes, ERF control bytes and maker-note WB, single and multiple STI images and compressed STI rejection, uncompressed 3FR and paired JPEG with implicit or explicit EOI, bad JPEG table contents, predictors, restarts, levels and WB, and all integer depths from 1 through 16 for CHDK, with four named orders, the default, inferred depth and typed rejection cases.
- The Rust all-targets test suite passed 42 tests. The two new permanent regressions cover the Kodak short segment and Hasselblad paired differences and implicit EOI. Formatting checks passed for the family files.

The existing archive dumper was used for camera files. Synthetic fixtures and the test drivers are under the ignored ports/lx-rawspeed/target/p485/other-synthetic directory. The alternate dumper uses the same archive with a switch for uncorrected raw values. The custom camera XML isolates packing and decoder branches and lets the tiny images complete metadata decoding. Corpus dumps and pre-decode hashes are under target/p485/family-rawcorpus and target/p485/other-baseline. The release comparison example and the archive gate can be rerun from this worktree.

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image
foreach ($workers in '1', '8') {
    $env:OMP_NUM_THREADS = $workers
    & ports/lx-rawspeed/oracle/compare_family.ps1 -Folder bench/work/rawcorpus -Workers $workers
}
$env:PATH = "C:/msys64/ucrt64/bin;$env:PATH"
& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/target/p485/other-synthetic/gate.py
```

## Measured

Mean process CPU milliseconds per file, archive / Rust. The first pair is one worker and the second pair is eight workers. The benchmark uses the existing timing probes with 15 timed iterations after one warm-up. Windows GetProcessTimes measures user plus kernel CPU. The timed interval covers dispatch, support checks, allocation, pixel and metadata decode and cleanup. The probes load the input and camera database before the handshake. Process startup, file loading, warm-up and serialization are outside the timed interval. The family decode loops are serial. The complete results, including elapsed time, are under the ignored target/p485/other-timing directory.

- Epson R-D1, 3.125 / 5.208 ms and 5.208 / 7.292 ms.
- Hasselblad H3D, 151.042 / 559.375 ms and 154.167 / 591.667 ms.
- Kodak DCS760C, 36.458 / 23.958 ms and 23.958 / 21.875 ms.
- Kodak EasyShare Z981, 12.500 / 58.333 ms and 13.542 / 64.583 ms.
- Kodak P712, 7.292 / 29.167 ms and 7.292 / 29.167 ms.
- Sinarback eVolution 75, 33.333 / 162.500 ms and 31.250 / 154.167 ms.
- Canon PowerShot A640, 8.333 / 43.750 ms and 10.417 / 44.792 ms.
- Canon PowerShot SX220 HS, 13.542 / 60.417 ms and 12.500 / 59.375 ms.

## Open

- MEF and DCS have synthetic coverage only in the supplied corpus. The uncompressed 3FR path also has synthetic coverage only.
- The shared TIFF module exposes header-based parsing only. Kodak DCR and KDC require a direct IFD at an offset in an existing DataBuffer, with its own directory budget and overlap tracking. The family parses that directory locally using shared streams and TIFF entries, including maker-note rebasing. The private parser and shared TIFF parser could use one implementation when a direct-directory entry point is available.
- The symbol-only prefix decoder does not expose its table values. The Hasselblad module checks the selected table's difference lengths by revisiting DHT markers through the shared marker reader. This includes invalid symbols that the scan never emits and allows arbitrary values in unselected tables, as the archive does.
- The comparison format omits allocator padding bytes and the decoder's transient lookup table. Corrected and deferred-curve modes both passed pixel and metadata parity. CPU remains higher for seven of the eight camera files.
