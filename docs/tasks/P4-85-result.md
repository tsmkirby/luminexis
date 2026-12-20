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

## P4-85b shared-core checkpoint

- Added the stage-independent DNG opcode parser and executor for RawSpeed's nine implemented IDs. Archive comparisons cover integer and float arithmetic, polynomial and table maps, trim bounds, bad-pixel positions, plane and pitch selection, the tested warning messages, and truncated-list error classification. DNG calls it for List1 and only reaches List2 after lossy decode. The vendored DNG decoder has no List3 call site.
- Added `lookup::SimpleLut`, `lookup::Spline`, inclusive rectangle containment, and borrowed pitched array crops. A native header probe matched both full 65,536-entry spline curves (u16 and binary32), saturated 12-bit LUT reads, and mutated cropped-view samples. The native and Rust probe dumps had the same SHA-256, `a43c84b9cd1ef1b5caa565e6b4c0bf6e0bc763cba90d75bdc84501ccb194925b`.
- Updated the shared FIFF parser to charge both TIFF trees and the synthesized child to the first root's IFD budget. Six native FIFF boundary cases matched parse success or TIFF-parser rejection.
- Matched the Windows FileReader open mode and sequential-scan hint. The vendored reader uses owned buffered reads on the target platform. There is no vendored mmap behavior to port.
- Expanded file-level parity to additional lossless JPEG component layouts, short and partial slices, early-DNG diff-16, all packed integer depths in DNG, and typed rejection fixtures. The DNG gate passed 11 corpus files and 76 synthetic files in both worker settings. See the [DNG result](P4-87-dng-result.md).

Remaining shared work includes utility and ADT APIs beyond those listed, special non-DNG packings, broader camera XML parse-error and malformed-parser parity, and performance. The shared API additions are documented in the [dossier](../ports/rawspeed.md).
