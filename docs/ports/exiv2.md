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

## Reproduce the current gates

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo test --offline --manifest-path ports/lx-exiv2/Cargo.toml
& C:/msys64/ucrt64/bin/python.exe ports/lx-exiv2/oracle/run.py --corpus --timings
```

`run.py` builds the UCRT64 C++ oracle against the installed headers and import library and checks both DLL hashes and the actual loader path. Differential cases cover stream operations, transfer pairs, writable file mappings and IPTC IIM. The corpus step records DLL baselines with before and after source hashes. The generated image step records reproducible DLL create and modify outputs for JPEG, exv, PNG and JP2. Both capture steps store compact digests under the task target directory. See [P4-97 results](../tasks/P4-97-result.md) for counts and outstanding gates.

## Source and API checklist

See [Exiv2 source inventory](exiv2-source-inventory.md) for the file, class and header declaration index. Check off grouped declarations after their implementation and oracle coverage are complete.
