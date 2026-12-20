# RawSpeed port dossier

P4-85 targets the entire RawSpeed decoder shipped in darktable 5.6.2. The Rust crate lives in `ports/lx-rawspeed`. Phase 0 is a shared-core foundation. The 21 vendor decoder classes and their format-specific decompressors are assigned in the [family handoff](rawspeed-families.md).

## Provenance

- Vendored source `C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/external/rawspeed`. The original LGPL license, contributor credits, and additional TIFF/JPEG notices are in the crate. The bundled `data/cameras.xml` is CC-BY-SA 3.0 and retains its original notice.
- Static oracle `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a`. SHA-256 `f6d06063c0dc7a8716148b4aef00716a9f844e07da3e0272fb91b8362a369170`.
- Shipped and build-copy `libdarktable.dll` both have SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`.
- Shipped, vendored and bundled `cameras.xml` have SHA-256 `d67d32beb3acf073a4ecc521daae29545f90bf79270749e9041031dedb89d166`.

## Rust core

- `adt`, `io`, `bitstreams`, and `codes` provide checked data access, 2D views, all five stream orders, marker and stuffing handling, Huffman and explicit prefix-code validation, and vector, tree, canonical lookup, LUT, and dummy backends.
- `common`, `lookup`, and `metadata` provide typed pixel rows, crop and CFA phase, bad pixels, black areas, scaling, lookup curves, RawImage metadata, and camera XML loading.
- `tiff`, `ciff`, and `parsers` implement the container structures, directory limits, maker-note offsets and FIFF strip synthesis. Decoder selection is in `decoders`.
- `uncompressed` handles fixed bit orders, narrow floats, 8-bit lookup, 12-bit control bytes and left-aligned samples. `ljpeg` handles shared JPEG markers, predictor-one scans and restarts. `interpolators` implements Canon sRAW 4:2:2 and 4:2:0 reconstruction.

The crate uses safe Rust and the cached `roxmltree` dependency. It represents the RawSpeed views with borrowed slices and the image with owned, typed buffers. Pitch is the release build's 16-byte row stride. Rust's typed allocation does not expose an aligned raw pointer. The scalar Rust scaling path reproduces the vendored x86-64 SSE2 arithmetic without calling SIMD intrinsics.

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

The crate is a partial port. Shared equivalents for DNG opcodes, the remaining common LUT/spline and utility classes, and remaining ADT APIs are open. I/O uses an owned file read in place of the C++ mmap path. Exact malformed-input behavior, some FIFF cross-tree resource limits, exhaustive packing coverage, camera XML parse-error parity and shared-path performance remain to be verified. No Rust family decoder is registered yet, so successful corpus decode parity currently applies to the two native paths. See the [task record](../tasks/P4-85-result.md) for the verified checkpoints.
