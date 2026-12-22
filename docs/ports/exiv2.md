# Exiv2 0.28.9 Rust port

The source baseline is `spikes/exiv2/exiv2-0.28.9`. The MSYS2 UCRT64 `0.28.9-2` recipe applies zero patches. The archive SHA-256 is `700b76b97695b2fab4ef8c79619c68ae57d09e0c130724791cafbd39e0eb4aef`. The installed and darktable 5.6.2 copies of `libexiv2-28.dll` both hash to `b967ed5786276b24816a41370f817a49e503131148ddc28a6c7a5c1cfc7bdb94`. The installed configuration enables filesystem, web-ready/Curl, video, BMFF, NLS, libinih, zlib, Brotli, iconv, lens data and the embedded XMP Toolkit. `ImageFactory` dispatch and access modes in `src/image.cpp` determine what the pinned build can read and write.

## Implementation phases

- [ ] **1. I/O and oracle.** `basicio.cpp`, `basicio.hpp`, `futils.cpp`, `futils.hpp`, `http.cpp` and `http.hpp`. Complete MemIo, FileIo, IoCloser, XPathIo, RemoteIo/HttpIo/CurlIo and checked I/O helpers. Establish ordered metadata capture, whole-file writes on scratch copies, and source hash checks.
- [ ] **2. Value model and IPTC.** `types`, `slice`, `value`, `metadatum`, `datasets`, `iptc`, `photoshop` and error helpers. Match every type, value byte representation and print path. Compare IIM duplicates, extended lengths, malformed records, charset detection and Photoshop resource padding.
- [ ] **3. TIFF/EXIF graph, maker notes and raw containers.** Trace `TiffParserWorker` through composites and visitors, IFD linkage, offsets, byte order, unsigned overflow checks, in-place updates and intrusive writes. Port all Canon, Nikon 1/2/3, Olympus/OM, Panasonic, Pentax/Ricoh, Sony 1/2, Minolta, Fujifilm, Samsung, Sigma and Casio tables, array layouts and printers. Exercise TIFF/DNG, CR2, CRW, NEF/NRW, ARW/SR2/SRF, ORF, RW2, PEF, RAF and MRW.
- [ ] **4. Embedded XMP Toolkit and conversions.** Trace `xmp.cpp` into the shipped `xmpsdk/CMakeLists.txt` inputs, from XML adaptation and Unicode detection to RDF tree construction, aliases, namespaces, qualifiers, serialization order, whitespace, packet padding and encoding. Port `properties`, `convert` and the XMP sidecar path. Compare bytes for compact and formatted packets, wrapper and padding flags, multibyte text, arrays, language alternatives, and updates to existing packets.
- [ ] **5. Remaining image containers and dispatch.** Cover JPEG and exv, PNG, WebP, JPEG XL, HEIF/AVIF, CR3, PGF, PSD, EPS, GIF, BMP, TGA and JP2. Include shipped video handlers, ancillary ICC profiles and comments, all image factory modes, and format-specific read-only behavior. Compare representative write and modify sequences on every writable format.
- [ ] **6. Preview and API closure.** Port `preview`, `easyaccess`, the remaining public helpers, reporting and version APIs. Reconcile every source and declaration in the inventory against Rust entry points and oracle cases.
- [ ] **7. Final gates and speed.** Compare all file and fixture records in order, including key, type, count, copied bytes and printed bytes. Compare entire writable outputs after each mutation, including the XMP packet bytes. Repeat independent work with one and eight workers. Record performance only after exact comparisons, then integrate the Rust crate in the bridge-free application.

## Phase 1 source trace

- `src/basicio.cpp:62–71` implements `readOrThrow` as a count and error check and `seekOrThrow` as a nonzero-status check. `include/exiv2/basicio.hpp:246–274` closes open streams through `IoCloser`.
- `src/basicio.cpp:122–177,306–569` reopens `FileIo` in `r+b` when the current mode prevents the requested operation and restores its offset. `size()` queries the path, even on closed streams. The allocating read rejects requests larger than the file and zero-byte results. A raw read marks EOF after a short read. Seeking can go past the end and clears EOF on success. Transfers copy in 4096-byte chunks or replace an on-disk file, then restore the destination's prior open state and mode. Windows mapping and unmapping are at `196–304`.
- `src/basicio.cpp:572–595,652–861` implements MemIo over a borrowed input until mutation. Successful seek clears EOF, seeking past the end sets it without moving, and seeking before the start leaves EOF and the position alone. Exact-end reads preserve EOF, short reads set it, and writes never reset it. Memory-to-memory transfer moves the buffer and resets both cursors while preserving their EOF flags. The generic transfer reopens the source, overwrites from offset zero, keeps any untouched target tail, and closes the source.
- `src/basicio.cpp:863` onward contains XPath staging, then block-backed remote transfer and HTTP/Curl adapters. Those branches require separate fixtures and request/response comparisons.

`ports/lx-exiv2::basicio` provides the local streams and an `IoCloser` guard. FileIo uses the host C stream for cursor, buffering and EOF behavior, and a Win32 mapping guard for mapped file bytes. Windows paths use `_wfopen`. MemIo uses a borrowed slice until mutation, and its mutable slice borrows the owned copy. Filesystem replacement uses Rust's rename and restores permissions and the previous open mode. The local stream comparisons cover binary modes reached by the probes, successful transfers and Windows mappings. Remote I/O, URI staging and the full stream failure matrix remain open.

## Phase 2 IPTC source trace

- `src/datasets.cpp:24–360` defines envelope and application record descriptors, repeatability and type IDs. Unknown records and tags use padded lowercase hex names and the repeatable string default.
- `src/iptc.cpp:363–419,463–482` clears existing entries and scans for marker `0x1c` while at least six bytes remain. Length is big-endian, with zero through four extended length octets. Errors 5, 6 and 7 leave the parsed prefix intact. The parser retries date/time values rejected with status 1 as strings and discards repeated entries for nonrepeatable tags.
- `src/iptc.cpp:422–455` orders output by record, preserving input order within each record. It uses four extended length octets above 32767 bytes. Value copies use big-endian order.
- `src/value.cpp:91–220,746–1074` and `include/exiv2/value.hpp:1483–1545` define the IPTC value types. Shorts truncate incomplete words. Undefined values print decimal bytes separated by spaces. Date and time values serialize in basic format and print in extended format. `detectCharset` in `src/iptc.cpp:305–361` accepts historical 5- and 6-byte UTF-8 sequences through its continuation-byte checks.

`ports/lx-exiv2::iptc` provides the standalone IIM codec, canonical keys, the 71 named dataset descriptors, duplicate handling and charset detection. Five value kinds preserve copied and printed bytes. The mutation, conversion, diagnostic and image-container APIs remain open.

## Shared value model source trace

- `include/exiv2/types.hpp:66–98` defines the numeric identifiers. `src/types.cpp:50–100` defines a separate name and size lookup, which omits the BigTIFF identifiers even though the header declares them.
- `src/value.cpp:19–65` selects the representation. Signed bytes still use the unsigned `DataValue` accessors, and unhandled identifiers retain their raw bytes. The Comment factory reports `Undefined` as its type. Binary ASCII loading preserves the input, while textual loading adds a final NUL when needed (`src/value.cpp:166–254`).
- `include/exiv2/value.hpp:1483–1653` discards trailing incomplete numeric components, copies each number in the requested byte order and prints a numeric vector at 15 significant digits. Indexed float and double strings use stream precision 6. The numeric integer conversion helpers round float and double via `lround` and reject nonpositive rational denominators (`1218–1285`). Rational-to-float divides after converting the operands to `float`. `src/types.cpp:626–655` chooses and reduces the denominator for float-to-rational conversion.
- The value fixture gate compares type lookup, sizes, byte order, raw and indexed strings, and conversion results including float bits and the success flag. Corpus replay can exercise generic value methods using records captured by the DLL before native container dispatch is available.
- `src/tags.cpp:179–258` resolves EXIF names and four-digit hex numbers against the IFD table, and `src/exif.cpp:166–195` dispatches the table printer. `src/properties.cpp:5037–5083,5122–5129,5153–5253` resolves XMP prefixes and nested descriptors and dispatches property printers. The EXIF and XMP descriptor gate compares the table fields and canonical keys separately from value replay.

## Classic TIFF directory source trace

- `src/tiffimage_int.cpp:2028–2043,2097–2114,2143–2161` reads the TIFF header, rejects an out-of-bounds root and runs the reader before the decoder. The original TIFF root dispatches IFD0, its next chain through IFD3, Photo, GPS, interoperability, nine SubImages and one SubThumb through the creator table at `1421–1589`.
- `src/tiffvisitor_int.cpp:1039–1053,1065–1167` tracks visited directory offsets globally, assigns one-based indices by IFD group, rejects more than 256 directory entries and keeps the parsed prefix of a truncated directory. Sub-IFDs follow only Long, SLong and Ifd values. Their target group increments with each pointer, with a one-child limit for the thumbnail group and nine elsewhere.
- `src/tiffvisitor_int.cpp:1232–1333` consumes 12-byte entries and reads up to four bytes inline. It treats unknown TIFF types as arrays of bytes. Counts of at least `0x10000000` omit the entry. Out-of-range external payloads produce a zero-length value. `src/tiffcomposite_int.cpp:632–655` visits the structural entry before its children and visits the next IFD last. `1426–1463` provides the EXIF/GPS Comment reinterpretation.
- `src/tiffimage_int.cpp:2045–2095` attempts an in-place encoder visitor, then rebuilds the tree in memory if the visitor flags structural changes. The rebuild depends on the source image-tag classification, strip and tile data, copied subtrees and offset fixups.
- `src/tiffvisitor_int.cpp:582–610,875–897` and `src/tiffcomposite_int.cpp:187–208` zero the existing payload before copying a replacement and update the type and count. When the replacement now fits in the offset field, the directory writer moves it inline and clears the old payload. The Rust update covers same-type, size-fitting ordinary EXIF entries.

## Maker-note source trace

- `src/tags_int.cpp:37–164` registers the maker-note groups, including aliases that share a tag table. Each group still uses its own IFD ID. The `*mn_int.cpp` sources define those tables and their printers. The shared lookup templates in `src/tags_int.hpp:86–284` distinguish scalar lookups, multi-component text, masks and numbered bit lists.
- `src/makernote_int.cpp:108–161,644–849` dispatches by the IFD0 camera make and checks the maker-note signature and minimum length. Nikon3 offsets are relative to its embedded TIFF header. Olympus2, OM System, Fujifilm, PentaxDng and Samsung use the maker-note start as their offset base. Fujifilm and Casio2 specify byte order independently of the outer TIFF.
- `src/tiffvisitor_int.cpp:228–246,1177–1230` keeps the source maker-note entry and inserts its offset and effective byte order before visiting camera-specific tags. `src/tiffimage_int.cpp:1429–1442,1538,1593–1940` registers the Canon CMT3 root, MakerNote and DNGPrivateData, child IFDs and binary arrays.
- `src/tiffvisitor_int.cpp:1335–1430` expands a fixed binary array into typed element values whose tag numbers derive from the byte offset and default element width. The 41 fixed layouts generated for Rust use the original byte order, field widths and gap handling.

## Metadata-only TIFF rebuild and container source trace

- `src/tiffcomposite_int.cpp:787–949,1006–1018` sorts ordinary directory entries by tag, writes inline values or offsets, aligns external values on word boundaries, then writes child directory data and the next IFD. The Rust writer covers a replacement in an existing metadata-only tree with ordinary values and standard directory pointers. Image strip, tile and thumbnail relocation is still required for general TIFF rewriting.
- `src/jpgimage.cpp:148–205,1055–1068` recognizes APP1 EXIF in JPEG and EXV. `src/bmffimage.cpp:164–174,502–539,629–643` locates the four Canon CMT TIFF roots in CR3 containers. `src/rafimage.cpp:224–321` reads the embedded JPEG, records its location and processes a secondary TIFF when present. `src/mrwimage.cpp:56–111` reads the TIFF payload from a TTW block.
- `src/rw2image.cpp:92–169` reads the PanasonicRaw directory and merges EXIF from a single embedded preview JPEG. It removes the first preview occurrence of a duplicate raw EXIF key and filters JPEG-specific entries before appending the remaining tags.

## Reproduce the current gates

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo test --offline --manifest-path ports/lx-exiv2/Cargo.toml
& C:/msys64/ucrt64/bin/python.exe -B ports/lx-exiv2/oracle/run.py --corpus --timings
```

Use `--native-audit` to compare ordered native EXIF reads from the corpus. The audit reports unsupported formats, incomplete values and pending printers as differences. `--corpus` runs the strict shared value replay gate.

`run.py` builds the UCRT64 C++ oracle against the installed headers and import library and checks both DLL hashes and the actual loader path. Differential cases cover stream operations, file mappings, IPTC IIM, shared value conversions and descriptors, and classic TIFF directory reads and in-place writes. The corpus step records DLL baselines with before and after source hashes, compares native value replay, and audits direct native EXIF decoding for DNG. The generated image step records reproducible DLL create and modify outputs for JPEG, exv, PNG and JP2. Both capture steps store compact digests under the task target directory. See [P4-97 results](../tasks/P4-97-result.md) for counts and outstanding gates.

## Source and API checklist

See [Exiv2 source inventory](exiv2-source-inventory.md) for the file, class and header declaration index. Check off grouped declarations after their implementation and oracle coverage are complete.
