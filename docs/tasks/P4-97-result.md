# P4-97 Exiv2 0.28.9 port progress

Part 2 adds the shared value model and a first classic TIFF read and write path to [ports/lx-exiv2](../../ports/lx-exiv2). The [port dossier](../ports/exiv2.md) traces the pinned 0.28.9 source. The Rust crate has no new dependencies.

## Implemented

- Shared value types and type lookup, endian-aware binary copies, numeric and text readers, component counts, raw and indexed strings, integer, float and rational conversions, numeric data areas, IPTC dates and times, EXIF comments, and XMP scalar, array and language-alternative values. The existing IIM codec now uses the same value implementation.
- EXIF and XMP keys and datums, plus the existing IPTC keys and datums. Source-derived descriptors cover 22 EXIF groups, including the standard TIFF groups, PanasonicRaw, MpfInfo and the MakerNote bookkeeping group, and 47 built-in XMP prefixes. The port includes the listed standard EXIF printers and XMP controlled vocabularies. XMP keys also accept namespace bindings supplied by a reader.
- Classic TIFF header and standard directory graph decoding for both byte orders. The graph includes IFD0 through IFD3, Photo, GPSInfo, Iop, SubImage1 through SubImage9 and SubThumb1. It retains duplicate entries, per-group indices and the original location of tag values. Malformed directories and entries follow the source limits on entry count and payload size.
- A non-intrusive TIFF update for one existing ordinary EXIF entry when the replacement keeps its type and fits its current allocation. It handles inline and external values, including moving a shortened external value inline and zeroing its former payload. Validation runs before byte changes. Image structure tags, overlapping values and changes that require a rebuild return an error.

## Verification

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo fmt --manifest-path ports/lx-exiv2/Cargo.toml --check
cargo test --offline --manifest-path ports/lx-exiv2/Cargo.toml
cargo clippy --offline --manifest-path ports/lx-exiv2/Cargo.toml --all-targets -- -D warnings
& C:/msys64/ucrt64/bin/python.exe -B ports/lx-exiv2/oracle/run.py --corpus --timings
```

- All five Rust tests passed. Formatting and Clippy with warnings denied passed.
- The oracle loaded `C:\msys64\ucrt64\bin\libexiv2-28.dll`, version 0.28.9. The installed and shipped darktable 5.6.2 DLLs both matched SHA-256 `b967ed5786276b24816a41370f817a49e503131148ddc28a6c7a5c1cfc7bdb94`.
- At each of one and eight workers, 618 shared value fixtures matched by type name and size, count, copied bytes in both orders, data area, indexed and full text, and all four numeric conversions. The comparison includes exact float bits and conversion success flags. The table gate matched 4,273 EXIF rows across 22 groups and 1,363 XMP property rows across 47 prefixes, including alias repetitions, plus each group or namespace header and the unknown EXIF tag defaults. IIM matched all 71 dataset descriptors, 49 fixtures and 816 ordered records, including the exact encoded bytes. The I/O gates retained 16 traces with 8,288 operations, eight transfer cases and eight mapping cases per worker setting.
- The classic TIFF fixture gate matched eight inputs and 66 ordered EXIF records per worker setting. It compares keys, types, counts, copied bytes and both raw and tag-specific printed values. The generated image fixture gate compared DLL create and modify outputs across JPEG, exv, PNG and JP2. Native value replay matched all 64 EXIF, IPTC and XMP records per worker setting from those 16 files.
- The full corpus run hashed all 188 source files before and after reading. At one and eight workers, the DLL recognized 152 inputs and returned unknown image type for 36. Rust replay matched type, count, bytes and raw value text for all 38,097 DLL-extracted records. It also matched canonical keys and tag-specific printed values for 11,767 of 37,766 EXIF records, all 330 XMP records and the one IPTC record. The remaining 25,999 EXIF keys and tag-specific prints belong to maker-note groups whose tables have yet to be ported. Replay starts from values the DLL extracted. Standalone native DNG decoding exercises the image bytes directly and is reported separately below.
- Eight in-place TIFF edits matched whole-file bytes and 240 decoded EXIF records at each worker setting. Each byte order exercised one inline Short edit, one Rational edit, and two ASCII edits that shrink an external value, including relocation into the entry. Both engines wrote separate disposable copies under the redirected target directory.
- Direct Rust decoding matched all ordered EXIF records in 9 of 11 DNG corpus files at each worker setting. All 1,076 native rows matched a DLL row exactly. The DLL returned 1,176 rows. The two incomplete captures account for 96 PentaxDng tags and four MakerNote bookkeeping tags.

## Speed

The release Rust probe and GCC `-O2` oracle alternate order across seven samples per engine. The timed loops check their output with a checksum.

| Operation | Calls per sample | DLL median | Rust median |
|---|---:|---:|---:|
| 4,096-byte MemIo seek and read | 500,000 | 31.42 ns | 23.71 ns |
| Decode and encode 48 IIM datasets | 10,000 | 93.83 µs | 4.75 µs |
| Read, copy, convert and print two Rational components | 100,000 | 175.89 ns | 225.97 ns |

The shared Rational path remains slower than the DLL in this sample. Full native metadata throughput and the darktable best-speed gate remain open.

## Disk use

Temporary GCC, I/O, IIM, TIFF and generated image fixture directories were removed. The redirected `D:/Dev-temp/luminexis/P4-97/target` contains 131,570,787 bytes (125.48 MiB) of build outputs, the oracle executable and compact capture digests. The pre-existing worktree `target/` on C: measured 671,818,431 bytes (640.70 MiB). All generated binary and corpus outputs for this work were on D:.

## Remaining work

- **Shared value API and IPTC integration.** Complete repeated and partially failed time edits, stateful `Value::ok()` semantics, the full typed datum and diagnostic APIs, translated descriptions and Photoshop IRB integration. XMP keys take explicit namespace bindings. A mutable namespace registry and its concurrency behavior depend on the native XMP packet reader.
- **TIFF/EXIF decoder and encoder.** Port the strip, tile and thumbnail data visitors, the raw-specific roots and special metadata dispatch, and the rest of the encoder visitor. The intrusive writer needs tree construction, image data preservation, alignment and offset fixups before additions, deletions and growing values can be compared as whole files. Full DNG parity also depends on maker-note expansion and the native IPTC and XMP decoders.
- **Maker notes.** Port the format headers and offset bases, child IFDs, binary array layouts, vendor tables and printers for Canon, Nikon 1/2/3, Olympus/OM, Panasonic, Pentax/Ricoh, Sony 1/2, Minolta, Fujifilm, Samsung, Sigma and Casio. The camera-specific graph visitors are required before the vendor corpus and encoder comparisons can run end to end.
- **Remaining library coverage.** XPath and remote I/O still need backends and protocol fixtures. The Adobe XMP Toolkit replacement, additional ImageFactory formats and video handlers, EXIF/IPTC/XMP conversions, previews and public API reconciliation still need native implementations and per-format fixtures.
- **Final application gate.** The application still needs native image dispatch before it can compare all metadata and whole-file outputs against the pinned oracle at one and eight workers and establish full metadata throughput.

## Proposed STATUS row

| P4-97 | Exiv2 0.28.9 | In progress | Native I/O, IIM, shared metadata values and classic TIFF directory reads. Selected in-place EXIF updates match the shipped DLL. Maker notes, full image parsing and intrusive writes are pending. |

## Proposed README text

The Exiv2 0.28.9 Rust port includes local file and memory I/O, standalone IPTC IIM, shared metadata values, classic TIFF directory reading and in-place updates for supported EXIF tags. The port is tested against darktable 5.6.2’s bundled Exiv2 DLL. Maker notes, the full TIFF writer and native XMP packet handling are in progress.
