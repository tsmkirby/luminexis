# P4-97 Exiv2 0.28.9 port progress

The first local I/O and IPTC implementation is available in [ports/lx-exiv2](../../ports/lx-exiv2). The [port dossier](../ports/exiv2.md) retains the full library scope, including the embedded Adobe XMP Toolkit, remote I/O and shipped video handlers. Its generated source inventory covers 203 files, 441 named type locations and 3,410 header anchors. The anchors are a lexical index. A declaration-by-declaration audit of public aliases, macros, fields and overloads remains open.

## Implemented

- `BasicIo`, `IoCloser`, borrowed and owned `MemIo`, and binary `FileIo`, including checked reads, seek and EOF state, copy and transfer, and Windows mapped reads and writes. File streams use the system C runtime to preserve UCRT cursor behavior on failed buffered seeks. The Rust API uses wide Windows paths, borrows mapped files for the lifetime of the guard, and uses Rust filesystem rename for file-to-file replacement. Same-path transfer returns an error and a failed replacement can leave the source available for retry. The DLL's narrow-path, raw pointer and destructive failure semantics are outside the verified API. The stream and mapping comparisons ran on Windows. Unix stream behavior remains unverified and non-Windows mappings are pending.
- Standalone IPTC IIM decoding, canonical encoding and charset detection. The 71 envelope and application dataset definitions include labels, descriptions, repeatability, byte limits, default types and Photoshop names. String, undefined, unsigned-short, date and time values retain the DLL's copied and printed bytes. Malformed input preserves the successfully decoded prefix, with the same numeric parser status.
- Isolated C++ oracle linked with the MSYS2 UCRT64 import library. The executable reports that it loaded `C:\msys64\ucrt64\bin\libexiv2-28.dll`, version 0.28.9. Both that DLL and darktable's bundled copy match SHA-256 `b967ed5786276b24816a41370f817a49e503131148ddc28a6c7a5c1cfc7bdb94`. The upstream source archive matches the MSYS2 recipe's SHA-256 `700b76b97695b2fab4ef8c79619c68ae57d09e0c130724791cafbd39e0eb4aef`.

## Verification

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo test --offline --manifest-path ports/lx-exiv2/Cargo.toml
cargo clippy --offline --manifest-path ports/lx-exiv2/Cargo.toml --all-targets -- -D warnings
& C:/msys64/ucrt64/bin/python.exe ports/lx-exiv2/oracle/run.py --corpus --timings
& C:/msys64/ucrt64/bin/python.exe ports/lx-exiv2/oracle/run.py --timings
```

- All five Rust tests passed, including same-process native MemIo and IIM work at one and eight threads. Clippy passed with warnings denied.
- At each of one and eight process workers the differential runner matched 16 I/O traces with 8,288 operations and eight final file comparisons. It also matched eight transfers across all four memory/file pairings and eight Windows mapping cases, including both mapping modes and the final file bytes.
- All 71 IIM dataset descriptors matched. At each worker setting, 49 generated IIM fixtures matched 816 ordered records by key, type, count, copied bytes and printed bytes, plus exact re-encoding and charset detection. The decode statuses were 45 successes, one invalid length width, one truncated extended length and two truncated values.
- The DLL captured 37,766 EXIF, 330 XMP and one IPTC record from 152 recognized files. The full run included four files under `bench/work/corpus` and 184 under `C:/Dev/LUMINEXIS_data/corpus`. The DLL returned `kerFileContainsUnknownImageType` for 36 files, including 23 JSON files, ten X3Fs and three CRWs. The captures and statuses were invariant across one and eight oracle process workers. All 188 files matched their pre-run SHA-256 hashes after the run.
- The DLL produced eight create outputs and eight modified copies across JPEG, exv, PNG and JP2. Both file bytes and decoded metadata digests, including the full serialized XMP packets, repeated exactly for each format and step. This establishes oracle baselines. Native image reads, whole-file writes and XMP packet generation are unimplemented, so the full image gates remain open.
- The corpus and generated-image baseline digests are in `D:\Dev-temp\luminexis\P4-97\target\exiv2-oracle\corpus.json` and `fixtures.json`. The runner captures records as ordered tab-separated fields with byte strings hex-encoded. For XMP, the value bytes come from `Value::copy`, because `Xmpdatum::copy` raises `kerFunctionNotSupported`.

## Speed

The release Rust probe and GCC `-O2` oracle compare matched operations on the same host. Seven samples per engine alternate measurement order. The inner loops check their work with a checksum. Timing covers I/O and standalone IIM only.

| Operation | Calls per sample | DLL median | Rust median |
|---|---:|---:|---:|
| 4,096-byte MemIo seek and read | 500,000 | 40.52 ns | 28.84 ns |
| Decode and encode 48 IIM datasets | 10,000 | 110.17 µs | 5.74 µs |

The MemIo median changed direction between runs. Immediately after corpus capture it was 50.92 ns for the DLL and 63.31 ns for Rust. File I/O, full metadata throughput and best-speed parity require further measurement.

## Disk use

Removed the stale probe build folders, GCC scratch and transient image, IIM, mapping and transfer fixtures. The redirected task `target/` holds 53,104,801 bytes (50.64 MiB) of reusable build outputs and compact baseline digests. The pre-existing worktree `target/` on C: measured 640.70 MiB. P4-97 placed its generated build and data outputs on D:.

## Remaining work

- **Finish phase 1.** XPath/stdin/data URI staging and RemoteIo/HttpIo/CurlIo still need ports and deterministic request/response fixtures. FileIo still needs the binary mode and failure matrix, including read-only destinations, large-file/stat behavior and platform path differences. Non-Windows mapping requires a platform backend and its own tests.
- **Finish phase 2.** Build the shared `TypeId`, `Value`, `Key` and `Metadatum` model. IPTC still needs the full typed setters and conversions, diagnostic structure printing, translated descriptions and Photoshop IRB integration. The current codec consumes raw IIM blocks, so it cannot yet supply IPTC through `Image::readMetadata`.
- **Phase 3, TIFF/EXIF and maker notes.** Port the IFD graph and its endian/offset rules after the common value model. The parser, both writer strategies and all maker-note IDs, tables, value printers and byte transforms still need oracle fixtures per family, including all TIFF-based RAWs and CRW.
- **Phase 4, Adobe XMP.** Reproduce the pinned XML adapter, RDF tree, namespace registration, aliases, serialization and `Exiv2::XmpParser` integration. Until those exist, even simple XMP updates cannot be compared byte-for-byte in Rust. Include a same-process XMP thread gate after native namespace management exists.
- **Phases 5 and 6, image dispatch, formats and public API.** ImageFactory and the native format handlers still need implementation and per-format detection and access-mode fixtures. Expand create and modify baselines to all writable formats and add dedicated read fixtures for missing containers, videos and preview sources. EXIF/IPTC/XMP conversions, auxiliary image data, previews and public API reconciliation depend on these codecs.
- **Phase 7, integrated gates and speed.** Wire the native image API once available. Compare complete Rust metadata captures and whole-file writes against the pinned oracle for the full corpus and generated cases. Repeat the final native and DLL gates at one and eight workers. The isolated operation timings do not establish end-to-end metadata throughput.

## Proposed STATUS row

| P4-97 | Exiv2 0.28.9 | In progress | Native file and memory I/O and standalone IPTC IIM codec verified against the shipped DLL. Full image metadata, XMP and write parity pending. |

## Proposed README text

The Exiv2 0.28.9 Rust port includes local file and memory I/O and a standalone IPTC IIM codec. The port is verified against darktable 5.6.2's bundled Exiv2 DLL. Native image metadata reading and writing, maker notes, previews and XMP packet compatibility are in progress.
