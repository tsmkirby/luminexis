# RawSpeed port dossier

P4-85 targets the entire RawSpeed decoder shipped in darktable 5.6.2. The Rust crate lives in `ports/lx-rawspeed`. Phase 0 is a shared-core foundation. The 21 vendor decoder classes and their format-specific decompressors are assigned in the [family handoff](rawspeed-families.md).

## Provenance

- Vendored source `C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/external/rawspeed`. The original LGPL license, contributor credits, and additional TIFF/JPEG notices are in the crate. The bundled `data/cameras.xml` is CC-BY-SA 3.0 and retains its original notice.
- Static oracle `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a`. SHA-256 `f6d06063c0dc7a8716148b4aef00716a9f844e07da3e0272fb91b8362a369170`.
- Shipped and build-copy `libdarktable.dll` both have SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
- Shipped `cameras.xml` has SHA-256 `d67d32beb3acf073a4ecc521daae29545f90bf79270749e9041031dedb89d166`. The bundled XML matches after normalizing the checkout's CRLF line endings to LF.

## Rust core

- `adt`, `io`, `bitstreams`, and `codes` provide checked data access, 2D views, all five stream orders, marker and stuffing handling, Huffman and explicit prefix-code validation, and vector, tree, canonical lookup, LUT, and dummy backends.
- `common`, `lookup`, and `metadata` provide typed pixel rows, crop and CFA phase, bad pixels, black areas, scaling, lookup curves, RawImage metadata, and camera XML loading.
- `tiff`, `ciff`, and `parsers` implement the container structures, directory limits, maker-note offsets and FIFF strip synthesis. Decoder selection is in `decoders`.
- `uncompressed` handles fixed bit orders, narrow floats, 8-bit lookup, 12-bit control bytes and left-aligned samples. `ljpeg` handles shared JPEG markers, predictor-one scans and restarts. `interpolators` implements Canon sRAW 4:2:2 and 4:2:0 reconstruction.

The crate uses safe Rust, `roxmltree` for camera XML, and `flate2` for DNG zlib streams. It represents the RawSpeed views with borrowed slices and the image with owned, typed buffers. Pitch is the release build's 16-byte row stride. Rust's typed allocation does not expose an aligned raw pointer. The scalar Rust scaling path reproduces the vendored x86-64 SSE2 arithmetic without calling SIMD intrinsics.

## Reproduce the corpus gate

Run from the worktree root. The scripts put executables, temporary files, config, cache, and results under the ignored crate `target/p485` directory. The DLL probe initializes darktable headless with OpenCL disabled, an in-memory library, and sidecar writes disabled.

```powershell
$env:CARGO_BUILD_JOBS = '8'
cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets
& ports/lx-rawspeed/oracle/build-archive.ps1
& ports/lx-rawspeed/oracle/build-dll.ps1
& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/oracle/compare_corpus.py bench/work/corpus C:/Dev/LUMINEXIS_data/corpus
```

The archive binary loads the supplied camera XML, selects a decoder, enables `failOnUnknown`, checks support, decodes pixels, and decodes metadata. It serializes the decoder's final RawImage after metadata, which may replace the image during Fuji rotation. The `LXRAWSPEED 1` dump has named fields followed by tightly packed uncropped rows, with little-endian u16 or the original f32 bit patterns. Float WB and aspect ratio are recorded as integer bit patterns. It includes image and crop geometry, type, components, pitch and padding, CFA, black and white data, bad-pixel state, canonical and source identifiers, matrix and metadata, decoder warnings, and the no-samples flag. Allocator padding bytes are unspecified and omitted. The transient private lookup table is not serialized. Failure dumps contain the failing stage, exception class and a diagnostic. Rust comparison requires the stage and class to match and treats exception text as diagnostic. Successful comparisons require matching fields, including warning messages, and matching pixel bytes.

The DLL probe calls the shipped `dt_imageio_open_rawspeed` export and supplies a full mipmap buffer. Initial EXIF import is marked complete because this build may update GUI selection for certain EXIF fields. The DLL still reads its additional EXIF tags and executes the actual RawSpeed loader. `p471_raw_dump.c` uses LibRaw and supplies a normalized crop, so the probe uses the actual darktable bridge conventions instead. For the non-CFA path the shipped compiler used `-ffast-math`; comparison applies the same rounded binary32 reciprocal when producing the DLL's RGBA float representation.

## Observed results

- 99 of 99 complete inputs passed the archive-to-DLL gate. There were 83 byte-identical uncropped mosaics, 5 matching converted RGBA buffers, 10 matching loader rejections, and 1 CR3 exclusion. On success the bridge compared dimensions, crop, Fuji rotation, aspect ratio, white balance and canonical identifiers where the DLL exposes them.
- Whole archive dumps matched at one and eight workers for all 99 inputs. Corpus files used for this gate were hashed before and after decoding.
- The supplied DLL never dispatches CR3 to RawSpeed. The archive and Rust also report the same typed dispatch failure for the test CR3.
- Four 3200 x 2000 synthetic shared-path probes matched field-for-field and byte-for-byte across Rust and the archive at one and eight workers. Seven operations per run, allocation and dump excluded. One-worker milliseconds per operation were 4.41 C++ / 23.18 Rust for packed 12-bit, 10.65 / 46.40 for lossless JPEG, 37.21 / 18.73 for Canon 4:2:0, and 1.64 / 4.77 for black/white scaling. At eight workers the Canon case took 6.48 / 3.98 ms and scale took 0.48 / 4.73 ms. The Rust scale path is serial. These are fixture measurements, with no performance threshold.

```powershell
$env:CARGO_BUILD_JOBS = '8'
$env:PATH = "$(Resolve-Path luminexis/runtime/darktable/bin);$env:PATH"
$work = (Resolve-Path ports/lx-rawspeed/target/p485).Path
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example shared_probe
foreach ($case in 'uncompressed','ljpeg','sraw420','scale') {
  foreach ($threads in 1,8) {
    $env:OMP_NUM_THREADS = "$threads"
    & "$work/archive_dump.exe" --shared $case 7 "$work/$case-$threads.archive.lxrs"
    & ports/lx-rawspeed/target/release/examples/shared_probe.exe $case 7 $threads `
      "$work/$case-$threads.archive.lxrs" "$work/$case-$threads.rust.lxrs"
    if ($LASTEXITCODE -ne 0) { throw "$case failed Rust comparison" }
  }
  $dumps = Get-FileHash "$work/$case-1.archive.lxrs","$work/$case-8.archive.lxrs",`
    "$work/$case-1.rust.lxrs","$work/$case-8.rust.lxrs"
  if (@($dumps.Hash | Select-Object -Unique).Count -ne 1) { throw "$case differs across worker counts" }
}
```

## Open Phase 0 work

The crate is a partial port. The DNG family is registered. Remaining utility and ADT equivalents, metadata loader error parity, special unpackers, additional malformed TIFF/JPEG cases, and exhaustive FIFF coverage remain open. See the [shared task record](../tasks/P4-85-result.md) and [DNG task record](../tasks/P4-87-dng-result.md).

## Shared API additions in P4-85b

- `dng_opcodes::DngOpcodes::parse` takes the current `RawImage` and a `ByteStream`. It validates the entire list, tracks the effective crop across TrimBounds, and returns a list for `apply`. The DNG family invokes it for List1. RawSpeed dispatches List2 only for corrected lossy DNG and never invokes List3.
- `lookup::SimpleLut` builds a clamped-index power-of-two table for widths up to 16. `lookup::Spline` exposes natural cubic segments plus unsigned 16-bit and binary32 curves over the full 16-bit input domain.
- `adt::Rectangle::contains_inclusive` includes the bottom and right boundaries. `adt::Array2D` exposes stride, contiguous flattening, and borrowed immutable or mutable cropped views. Crops preserve pitch.
- `io::read_file` opens Windows files with read-only sharing and the sequential-scan hint. Vendored `io/FileReader.cpp:50–129` reads into an owned allocation on both Unix and Windows. The Windows oracle uses `ReadFile`; its source has no mmap path.
- FIFF now reserves the synthetic child and shares TIFF directory count and depth limits with the embedded second TIFF. Ordinary TIFF entry points and the existing family registration contract remain available.

`oracle/compare_dng.py all` generates the synthetic fixtures under `target/p487`, checks full dumps and typed failures, hashes each input before and after, and records process CPU and wall times. It expects the existing archive executable and a release build of the `compare_image` example.

## P4-85b and P4-87 source trace

References are relative to the vendored `src/librawspeed` directory.

- `common/DngOpcodes.cpp:672` validates the entire big-endian list before constructing operations, then applies setup and pixel mutation sequentially. Codes 4–8 and 10–13 are implemented. Trim changes the coordinates for later operations. Bad-pixel lists refer to uncropped coordinates. Integer offsets use a 65535 binary32 scale, integer gains use a 1024 binary32 scale and round with +512, and polynomial maps build a binary64 table before truncation.
- `decoders/DngDecoder.cpp:62–366` selects the first eligible compression IFD, establishes CFA phase relative to ActiveArea, and computes nominal tile geometry. `decodeData` and `decodeRawInternal` (lines 369–537) validate sample format, precision and tile spans before handing off to `decompressors/AbstractDngDecompressor.cpp:51–244`. The uncompressed path uses nominal tile row pitch and visible output bounds. Lossless JPEG receives both dimensions and the pre-1.1 diff-16 flag.
- `DngDecoder.cpp:536–642` applies ActiveArea, default crop and aspect ratio, followed by List1, linearization and black levels. Lossy DNG alone applies List2 after scaling and resets its levels. The vendored decoder never invokes List3. Lines 644 onward resolve WB, D65 matrix, identity and black-level tags.
- Corpus comparison uses complete dumps at one and eight workers. Synthetic fixtures exercise the operation IDs, list validation, trimmed coordinates, tile boundaries, error stage and sample formats independently of the camera files.

### Lossy DNG JPEG slices

- `decompressors/AbstractDngDecompressor.cpp:183–203` passes each `0x884c` slice and its destination origin to `JpegDecompressor`. Existing DNG code owns slice bounds, crops, linearization, and OpcodeList2.
- `decompressors/JpegDecompressor.cpp:123–174` reads the JPEG header, starts default libjpeg decompression, checks the *output* component count, and reads every scanline. It widens the 8-bit interleaved samples to unsigned 16-bit unchanged, clipping the copy at the right and bottom of the uncropped RAW buffer. JPEG color conversion, upsampling, IDCT rounding, and entropy decoding come from `lx-jpeg`. Output rows outside the DNG bounds still belong to the JPEG decode.

### Pipeline RAW input layout

- darktable's `src/imageio/imageio_rawspeed.cc:219–265` copies the separate black levels, calculates them from the sensor black areas when absent, rounds their mean if the scalar black level is `-1`, and copies WB as binary32. Lines 280–313 handle the float white-point sentinel and derive the four crop margins without cropping the samples.
- Lines 327–415 retain the uncropped mosaic and remove row padding. The loader shifts the Bayer filter word to the uncropped origin and copies X-Trans directly. `src/iop/rawprepare.c:301–310` applies the X-Trans crop phase later.
- Lines 495–615 convert non-CFA RAW to tight RGBA with alpha zero. The shipped integer path multiplies by the rounded binary32 reciprocal of 65535. Floating-point samples keep their original bits.

### Shared lookup curve source

`common/SimpleLUT.h:49–65` evaluates the supplied generator once per index and saturates signed indexing to the table width. `common/Spline.h:67–103` computes a natural spline in binary64 using a tridiagonal forward pass and a reverse substitution. `calculateCurve` (lines 145–171) writes all 65,536 entries and writes shared endpoints again from the next segment. Use the original term order, saturate unsigned output before truncation, and carry unclamped values into floating-point output. VC-5 uses the 12-bit LUT for its inverse logarithm.

### FIFF directory budgets

`parsers/FiffParser.cpp:56–114` parses the first TIFF, constructs the synthetic child, and then parses the embedded second TIFF with the first root as parent. The synthetic child consumes a slot before the second root is constructed. In `tiff/TiffIFD.cpp:254–300`, each construction checks its ancestors and counts the attempt before parsing entries. Directory byte-range overlap tracking remains local to each TIFF parse.
