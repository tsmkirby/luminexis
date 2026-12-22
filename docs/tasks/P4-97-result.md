# P4-97 Exiv2 0.28.9 port progress

Part 3 extends [lx-exiv2](../../ports/lx-exiv2) with maker-note parsing, an intrusive writer for metadata-only TIFF trees, and native EXIF extraction from selected image containers. The Rust crate has no new dependencies. The [port dossier](../ports/exiv2.md) maps these paths to the pinned source.

## Implemented

- Source-derived EXIF tag tables include all 124 registered groups. The table generator preserves the source group IDs, shared tables, descriptor order and tag defaults. Printer coverage includes scalar and string lookups, bitmasks, numbered bit lists, Pentax combined values, and selected Canon, Nikon and Pentax functions.
- The TIFF reader recognizes the Canon, Nikon1/2/3, Olympus/OM, Panasonic, Pentax/Ricoh, Sony1/2, Minolta, Fujifilm, Samsung, Sigma and Casio maker-note directory headers. It applies their offset bases and byte orders, expands 41 fixed binary array layouts, derives Canon AFInfo2 tags and follows mapped vendor child IFDs. PentaxDng entries expand directly from DNGPrivateData.
- The intrusive TIFF writer rebuilds metadata-only trees for replacements of existing ordinary EXIF tags. It sorts standard entries, relocates external values, aligns them on word boundaries, and updates standard child and next-directory offsets. The existing in-place API remains available for supported size-fitting updates.
- Native EXIF extraction covers TIFF-based files and selected wrappers, including Canon CR3 CMT1 through CMT4, JPEG, EXV, the RAF preview and secondary TIFF, MRW TTW blocks, and the PanasonicRaw preview merge in RW2 and RWL. The audit compares native extraction from image bytes directly with DLL EXIF records.
- Full Rational and SRational value text now formats the stored integer components directly in one allocation. Indexed values retain their existing path.

## Verification

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo fmt --manifest-path ports/lx-exiv2/Cargo.toml --check
cargo test --offline --manifest-path ports/lx-exiv2/Cargo.toml
cargo clippy --offline --manifest-path ports/lx-exiv2/Cargo.toml --all-targets -- -D warnings
& C:/msys64/ucrt64/bin/python.exe -B ports/lx-exiv2/oracle/run.py --native-audit --corpus --timings
```

- Five Rust tests passed. Formatting and Clippy with warnings denied passed.
- The oracle loaded `C:\msys64\ucrt64\bin\libexiv2-28.dll`, version 0.28.9. The installed and shipped darktable 5.6.2 copies matched SHA-256 `b967ed5786276b24816a41370f817a49e503131148ddc28a6c7a5c1cfc7bdb94`.
- All 622 shared-value fixtures matched at one and eight workers, including raw and indexed text, byte order, conversion status and exact floating-point bits. The four added cases cover extreme Rational and SRational components in both byte orders.
- At each worker setting, the table gate matched 6,538 EXIF descriptor rows across 124 groups and 1,363 XMP property rows across 47 prefixes. I/O compared 16 traces with 8,288 operations, eight transfers and eight mappings. IIM matched 71 descriptors and 49 fixtures containing 816 ordered records.
- At each worker setting, eight classic TIFF reader fixtures matched 66 EXIF rows. Four Canon and PentaxDng maker-note fixtures matched 28 EXIF rows. Eight in-place edits matched whole-file bytes and 240 EXIF rows. Two intrusive edits matched whole-file bytes and six EXIF rows. The writes covered both TIFF byte orders and ran on disposable D: copies.
- The generated-image gate matched repeated DLL create and modify writes across JPEG, EXV, PNG and JP2. Rust shared-value replay matched all 64 extracted EXIF, IPTC and XMP records at each worker setting.
- A targeted native DNG audit matched all 1,176 keys, types, counts, copied bytes and raw text records. Ten of 11 files matched the full ordered EXIF output, including the Ricoh GR. The Pentax K-r matched 197 of 199 complete records. Its two outstanding printers are `Exif.PentaxDng.LensType` and `Exif.PentaxDng.ShutterCount`. Results were identical with one and eight workers, and all 11 source hashes remained unchanged.
- After the PanasonicRaw preview merge was added, a focused run of `compare_native_exif` from `oracle/run.py` used the debug probe on all five RW2 and five RWL corpus files. All 1,824 keys, types, counts, copied bytes and raw text records matched at each worker setting. All five RWL files matched their complete ordered output. The five RW2 files account for 91 rows with pending Panasonic printers. All 10 source hashes remained unchanged.
- The first full native audit reached eight workers and hit the 60-second oracle subprocess limit on the Leaf Credo 40 IIQ. The full rerun uses a 180-second per-file limit and the same byte comparisons.

## Speed

The release Rust probe and GCC `-O2` oracle alternate order over seven samples per engine. Output checksums must match.

| Operation | Calls per sample | DLL median | Rust median |
|---|---:|---:|---:|
| 4,096-byte MemIo seek and read | 500,000 | 57.49 ns | 39.48 ns |
| Decode and encode 48 IIM datasets | 10,000 | 181.62 µs | 11.25 µs |
| Read, copy, convert and print two Rational components | 100,000 | 317.65 ns | 122.64 ns |

The Rational microbenchmark was 2.59× faster than the DLL in this run. Full image metadata throughput and the application speed gate remain open.

## Remaining work

- **Maker-note parity.** Complex layout selectors and camera- and lens-dependent printers still need Rust implementations that can use the entire decoded metadata set, including the Pentax K-r lens lookup. Thumbnail data areas and additional vendor-specific composite fields still require their reader visitors. The Pentax shutter-count transform and protected Nikon and Sony block transforms remain unported.
- **General TIFF rewriting.** The writer currently accepts a replacement in an existing metadata-only tree. Additions, deletions, image strip and tile relocation, thumbnail data, maker-note relocation, and encoder integration with raw containers still need explicit layout and offset handling.
- **Full native corpus parity.** The current native audit compares EXIF records. Native XMP packet and RDF decoding, Photoshop IIM integration, remaining raw format roots and container-specific metadata extraction are needed before full read parity can pass.
- **Remaining library and application integration.** Remote I/O needs protocol backends and fixtures. Metadata conversion, previews, the rest of the public API and bridge-free application dispatch still need their native entry points and end-to-end gates.

## Proposed STATUS row

| P4-97 | Exiv2 0.28.9 | In progress | Native TIFF and maker-note reads, EXIF extraction from selected raw containers, and exact DLL matches for supported in-place and metadata-only TIFF edits. Full native corpus parity remains open. |

## Proposed README text

The Exiv2 0.28.9 Rust port includes local I/O, IPTC IIM, shared metadata values, classic TIFF and vendor maker-note directory decoding, and EXIF extraction from selected camera raw containers. It supports in-place EXIF updates and metadata-only TIFF rewrites for selected tags. Differential tests use the Exiv2 DLL bundled with darktable 5.6.2.
