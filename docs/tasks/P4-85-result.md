# P4-85 Phase 0 result

## Done

- Created the standalone Rust crate at `ports/lx-rawspeed`. Kept the vendored license, credits, additional TIFF/JPEG notices, and byte-identical camera XML.
- Implemented checked byte and bit streams, all five bit orders, canonical and explicit prefix codes, vector/tree/lookup backends and the 11-bit LUT, typed RawImage and metadata, camera lookups, CFA and crop, bad-pixel handling, black areas and scaling, and Canon sRAW interpolation.
- Implemented TIFF/IFD and maker notes, FIFF and CIFF, ordered RawParser dispatch, camera support and metadata handling, uncompressed unpacking and TIFF strip handling, and shared lossless JPEG marker and scan decoding. Family modules each register through one line.
- Added the C++ archive driver, a headless bridge to the shipped DLL's RawSpeed loader, a Rust RawImage serializer and comparator, a corpus runner, and shared-path bit and speed probes.
- Wrote the [port dossier](../ports/rawspeed.md) and [family handoff](../ports/rawspeed-families.md), covering all 21 vendor decoders and their fixture needs.

## Verified

- `cargo test --offline --all-targets` passed 27 tests. Offline Clippy passed with warnings denied.
- The C++ archive and shipped DLL paths agreed on 99 of 99 complete corpus inputs. The breakdown was 83 byte-identical uncropped mosaics, 5 matching DLL-converted RGBA buffers, 10 matching mapped rejections, and 1 expected CR3 exclusion. Whole archive dumps also matched at one and eight threads on every input.
- Tested Rust against the archive on 3200 x 2000 packed 12-bit, lossless JPEG, Canon 4:2:0 and scaling fixtures. All four matched pixel bits and metadata at one and eight workers. The Rust and archive error stages and kinds also matched for the corpus CR3 file.
- Seven-iteration release timings are recorded in the dossier. Rust was faster for Canon 4:2:0 on this fixture. Packed 12-bit, lossless JPEG, and scaling were slower. Rust scaling remained serial.
- The shipped DLL and the build DLL have identical SHA-256 hashes. All 1,853 baseline input files retained identical SHA-256 hashes. The final corpus run also verified each input's hash before and after decoding, including samples added to the corpus after the initial snapshot. Results and hash manifests are under `ports/lx-rawspeed/target/p485/`.

## Next

- Complete the remaining common source equivalents, including DNG opcodes and remaining LUT/spline and utility classes, plus the remaining ADT APIs and mmap semantics.
- Expand native parity tests across the metadata loader, additional JPEG layouts, special uncompressed packings, parser edge cases and FIFF directory limits. Review error classification where upstream C++ asserts or uses unchecked offsets.
- Populate the empty family registry through the independent ports. Successful full-file Rust corpus parity remains open. The 99-case corpus result compares the archive and the shipped DLL.
