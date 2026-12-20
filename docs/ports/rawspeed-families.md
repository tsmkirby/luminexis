# RawSpeed family handoff

The vendored dispatch has 21 classes. The list below follows TIFF priority first, then the dedicated RawParser paths. File extensions are fixture labels. Each family must port its upstream eligibility check because tags, camera IDs, signatures and the order of checks decide which decoder gets the file.

## TIFF families

1. **DNG**. `DngDecoder`, `AbstractDngDecompressor`, `DeflateDecompressor`, `JpegDecompressor`, `VC5Decompressor` and stage-1 `DngOpcodes`. Shared uncompressed and lossless JPEG. Needs integer and float uncompressed strips and tiles, lossless JPEG, lossy JPEG, Deflate with all supported predictors, VC-5, odd or partial tiles, early DNG diff-16 behavior, mosaiced and linear images, and opcode/black-level cases.
2. **Leaf MOS**. `MosDecoder`, shared uncompressed helpers and its own Phase One/Leaf metadata handling. Needs plain and compressed/rejected MOS, missing Make with the software fallback, and IIQ-magic disambiguation.
3. **Phase One IIQ**. `IiqDecoder`, `PhaseOneDecompressor`. Needs Phase One and Leaf makes, supported strip encodings, black and calibration data with quadrant multipliers, and files for every unsupported encoding branch.
4. **Canon CR2 and early Kodak-on-Canon**. `Cr2Decoder`, `Cr2LJpegDecoder`, `Cr2Decompressor` and `Cr2DecompressorImpl`. Shared marker parsing and `Cr2sRawInterpolator`. Needs early TIFF-style data, CR2 raw slices and the 4:2:2/4:2:0 sRAW/mRAW paths, all matrix variants, hints, WB, and both Kodak models recognized by this checker.
5. **Nikon NEF/NRW**. `NefDecoder`, `NikonDecompressor`, shared uncompressed helpers. Needs 12/14-bit packed and unpacked files, compressed lossless/lossy, quantization and split rows, Nikon sRAW, special D100/D1X and Coolpix paths, and unsupported Z high-efficiency modes.
6. **Olympus/OM ORF**. `OrfDecoder`, `OlympusDecompressor`, shared uncompressed helpers. Needs packed/unpacked/compressed cases, old and new Olympus maker notes, OM SYSTEM and multi-strip paths.
7. **Sony ARW/SRF/SR2**. `ArwDecoder`, `SonyArw1Decompressor`, `SonyArw2Decompressor`, shared uncompressed/lossless JPEG. Needs ARW1, ARW2, uncompressed, lossless JPEG, legacy SRF/SR2, and unsupported new-model encoding cases.
8. **Pentax/Ricoh and Samsung-branded PEF**. `PefDecoder`, `PentaxDecompressor`, shared RawDecoder strip unpacker. Needs old and new Huffman tables, uncompressed, and representative make aliases.
9. **Panasonic and Leica RW2**. `Rw2Decoder`, `PanasonicV4Decompressor` through `PanasonicV8Decompressor`, shared uncompressed helpers. Needs each V4/V5/V6/V7/V8 format and supported depth, older packed and unpacked modes, and missing or corrupt strip-table cases.
10. **Samsung SRW**. `SrwDecoder`, `SamsungV0Decompressor`, `SamsungV1Decompressor`, `SamsungV2Decompressor`, and the `AbstractSamsungDecompressor` helper. Needs every compression variant, plain data, and Samsung IFD-relative maker notes.
11. **Mamiya MEF**. `MefDecoder`, `SimpleTiffDecoder` support and shared uncompressed helpers. Needs an actual MEF and bad-dimension or bad-strip cases.
12. **Kodak DCR**. `DcrDecoder`, `KodakDecompressor`. Needs compressed block data with linearization and Kodak metadata.
13. **Kodak DCS/TIFF**. `DcsDecoder`, shared uncompressed and lookup helpers. Needs curve-applied and uncorrected 8-bit cases, with representative Kodak CFA and WB metadata.
14. **Kodak KDC**. `KdcDecoder`, shared uncompressed helpers. Needs private IFD offsets, unpacking and camera-specific hint cases.
15. **Epson ERF**. `ErfDecoder`, shared uncompressed helpers. Needs controlled packed rows and the Epson maker-note and WB path.
16. **Sinar STI**. `StiDecoder`, shared uncompressed helpers and `HasselbladLJpegDecoder` / `HasselbladDecompressor`. Needs single-shot and multi-image arrangements, plain and JPEG paths.
17. **Hasselblad 3FR**. `ThreefrDecoder`, `HasselbladLJpegDecoder` and `HasselbladDecompressor`, shared uncompressed helpers. Needs uncompressed and Hasselblad JPEG variants, dimensions, table and WB branches. The Sinar and 3FR agents must agree on ownership of the two Hasselblad shared files before porting them.

## Dedicated parser families

18. **Minolta MRW**. `MrwDecoder`, shared uncompressed helpers. Needs both packed and unpacked data plus offset and metadata variants.
19. **Fujifilm RAF**. `RafDecoder`, `FujiDecompressor`, shared FIFF parsing and uncompressed helpers. Needs old synthetic strip entries and embedded TIFF, Bayer and X-Trans, rotated SuperCCD, uncompressed, lossless and lossy encodings, and matching rejection cases for unsupported compressed modes.
20. **Canon CRW**. `CrwDecoder`, `CrwDecompressor`, shared CIFF. Needs each Huffman table, with/without low bits, nested IFDs and camera WB variants.
21. **CHDK headerless RAW**. `NakedDecoder`, `cameras.xml` filesize lookup, shared uncompressed helpers. Needs recognized camera filesizes, the bit orders dictated by hints, unsupported and unknown filesizes, plus a CIFF file with the same extension to verify parser order.

`AbstractDecompressor` is the shared C++ interface. Shared Rust byte, bit, image, TIFF and JPEG types are in the crate root and should be reused. Dedicated codec subclasses such as Canon and Hasselblad JPEG remain family work. The shipped DLL routes CR3 away from RawSpeed. LibRaw and rawler are outside this port.

## Add a family

1. Read the vendored decoder's `.h` and `.cpp`, all listed decompressors, and all camera XML records matching its make, model and modes. Make a branch checklist covering eligibility, constructor validation, check-support, pixel decode, metadata decode, and known fatal and nonfatal outcomes. Include compile-time codec branches enabled in `rawspeedconfig.h`.
2. Add `ports/lx-rawspeed/src/decoders/<family>.rs` or `src/decoders/<family>/mod.rs` with its own helper files. Implement `RawDecoder` and expose a `pub(super) const REGISTRATION: Registration`. The registration supplies its `Family`, an optional `check_tiff` function, and a `construct` function. The constructor accepts `DecoderInput<'a>` and returns `Result<Box<dyn RawDecoder + 'a>>`. Ordinary TIFF families require a checker. MRW takes `File`, RAF takes a FIFF-derived `Tiff`, CRW takes `Ciff`, and the CHDK filesize fallback takes `Naked`. Keep metadata changes on the decoder's `DecoderState` so replacing the image remains visible to callers.
3. Add exactly one module name to `register_families! { ... }` in `src/decoders/mod.rs`. The macro declares the module and builds the registration table. The separate `TIFF_ORDER` constant stores vendored priority, so the source order of family registration lines has no effect.
4. Cover integer packing, metadata and rejection branches with small tests where practical. Use the original read-only corpus locations and keep downloaded or generated fixtures under ignored paths. Run the archive only on inputs you are authorized to use. Extend the family file list with exact samples and the branches covered.
5. Run the native archive and Rust comparison from the repository root. The Rust example enables the same strict camera option as the native driver. A family is ready when present fixtures match for the full uncropped image and all dump metadata, both tools agree on typed failure stage/class, and threaded methods have repeatable output.

```powershell
$env:CARGO_BUILD_JOBS = '8'
& ports/lx-rawspeed/oracle/build-archive.ps1
$env:PATH = "$(Resolve-Path luminexis/runtime/darktable/bin);$env:PATH"
$env:OMP_NUM_THREADS = '1'
$work = (Resolve-Path ports/lx-rawspeed/target/p485).Path
$raw = 'C:/path/to/read-only/family-sample.raw'
& "$work/archive_dump.exe" ports/lx-rawspeed/data/cameras.xml $raw "$work/family.archive.lxrs"
if ($LASTEXITCODE -ne 0) { throw 'Archive dump failed' }
cargo run --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image -- `
  $raw "$work/family.archive.lxrs" "$work/family.rust.lxrs"
```

Repeat with eight workers for parallel paths, using distinct filenames and comparing both metadata and pixels across worker counts. Run the [DLL corpus gate](rawspeed.md) when changing the native oracle. The baseline includes deliberate, typed failures that belong in the coverage record.

