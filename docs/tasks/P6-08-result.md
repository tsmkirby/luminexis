# P6-08 · Export metadata

## Result

The shipped darktable 5.6.2 Windows CLI completed 72 CPU exports from the four RAWs in `bench/work/corpus`. The matrix covers JPEG, all three TIFF depths, both PNG depths and three metadata modes. Whole-file parity remains open.

- The five native built-in ICC writers retain the Part 1 byte-exact LittleCMS results at a shared creation time. Part 1 also checked 368 stored Rec.2020 profiles at their recorded creation times. The application now reserializes custom RGB profiles through its existing LittleCMS library. A synthetic custom profile with an `APPL` platform, a fixed creation date and extra bytes after the declared profile yielded an exact 904-byte match to the profile embedded by darktable. Both serializers kept the creation date and removed the trailing bytes.
- Rust exports standard camera EXIF from supported containers and adds the original basename as XMP `DerivedFrom` in All mode. Rust also reads supported IPTC IIM from JPEG Photoshop blocks and TIFF-based inputs. In a synthetic fixture with an object name, a caption and repeated keywords, the JPEG APP13 payload and the TIFF IIM tag matched Exiv2 byte for byte. The PNG zTXt text matched after decompression. The compressed bytes differed. The four RAWs contained no IPTC according to Exiv2.
- PNG now writes native eXIf, a named iCCP profile, iTXt and applicable cICP in the observed Exiv2 0.28.9 order. IPTC, when present, precedes iCCP. PNG uses 8192-byte IDAT chunks and omits pHYs, as in the reference.
- TIFF uses libtiff's default strip row calculation, NewSubfileType and PlanarConfiguration, SHORT dimensions where representable, an UNDEFINED ICC field and the final absolute DocumentName path in All. Publishing still uses an atomic no-clobber operation. If another export takes the selected filename, the retry embeds the new final path.
- The existing exposure highlight-bias bridge remains in use. No darktable bridge dependency or entry point was added.

## Whole-file counts

Each cell reports the exact count and the wall-clock-masked count, in that order. Every denominator is four. The comparison includes the remaining metadata and layout bytes.

| Format | All exact / masked | Some exact / masked | None exact / masked |
| --- | --- | --- | --- |
| JPEG | 0/4 · 0/4 | 0/4 · 0/4 | 0/4 · 0/4 |
| TIFF 8-bit | 0/4 · 0/4 | 0/4 · 0/4 | 0/4 · 0/4 |
| TIFF 16-bit | 0/4 · 0/4 | 0/4 · 0/4 | 0/4 · 0/4 |
| TIFF 32-bit float | 0/4 · 0/4 | 0/4 · 0/4 | 0/4 · 0/4 |
| PNG 8-bit | 0/4 · 0/4 | 0/4 · 0/4 | 0/4 · 0/4 |
| PNG 16-bit | 0/4 · 0/4 | 0/4 · 0/4 | 0/4 · 0/4 |

All 72 embedded built-in ICC profiles matched after normalizing their creation date. All 12 JPEGs matched from DQT through EOI. In None mode all 24 decoded CPU comparisons matched, including IEEE-754 bit patterns in float TIFF. The Nikon D750 at 1 versus 8 workers matched in decoded RGB for all 18 format and mode combinations.

The CLI has no All, Some and None labels. All uses EXIF, catalogue metadata, geotags, flat and hierarchical tags, history, private tags and synonyms (`3003f`). Some clears those flags and selects creator, publisher and rights through export formulas. None sets the same zero flags with no formulas. In the four None references for JPEG, source XMP survives the zero-flag export. LUMINEXIS omits camera and catalogue metadata in None. The comparator keeps those packet differences. TIFF All embeds the actual export path. The matrix uses separate CLI and Rust output directories, and retains those differing path bytes too.

### Masked fields

1. Built-in ICC header creation date and time at offsets 24–35 inclusive, consisting of six big-endian 16-bit UTC values for year, month, day, hour, minute and second. The mask applies to JPEG ICC APP2, TIFF tag 34675 and the profile inside PNG iCCP. The custom ICC comparison used no mask.
2. EXIF IFD0 `DateTime` (tag `0x0132` / 306). It uses the local wall clock as `YYYY:MM:DD HH:MM:SS`. The mask replaces the 19 characters in JPEG APP1, TIFF IFD0 and PNG eXIf and preserves the terminator and the TIFF structure.

PNG normalizes iCCP only when zlib reproduces the original compressed payload before the replacement. The comparator then regenerates the affected PNG chunk length and CRC. It updates the eXIf CRC after replacing the EXIF timestamp. XMP dates, capture and digitization dates, subsecond fields, maker-note dates, software, DocumentName and all other container bytes remain part of the comparison. Repeated darktable exports of Nikon JPEG and PNG8, and of TIFF8 to the same output path, matched 3/3 after the masks and 0/3 as stored.

## Verification commands

- `C:/msys64/ucrt64/bin/python.exe -B bench/p608_export_oracle.py C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe` captured the 72 references in `bench/work/export-oracle-p608/cpu`. It set `--apply-custom-presets true` to use the explicit export masks, used Rec.2020 and the same sharpen edit for every image, and used a private config/cache under `target/p608/oracle-cli`, an in-memory library and `write_sidecar_files=never`. The manifest records duration, status and source SHA-256. The capture checked each source and both adjacent sidecar names before and after every invocation.
- Built `export_fixture` and `export_compare` with `cargo build --offline --manifest-path luminexis/Cargo.toml -p lx-app --example export_fixture --example export_compare`. Ran `export_fixture <source> <generated XMP> <source-filename> --metadata-matrix` with `LX_THREADS` and `OMP_NUM_THREADS` set to 8 for the four RAWs and to 1 for Nikon D750. The runner verified the original and adjacent XMP hashes. A final `--tiff-only` pass captured the updated TIFF tags in `target/p608/final-tiff-8` and `target/p608/final-tiff-1`.
- `C:/msys64/ucrt64/bin/python.exe -B bench/p608_compare_exports.py bench/work/export-oracle-p608/cpu target/p608/matrix-8/lx --tiff-candidate target/p608/final-tiff-8/lx` compares the complete files and their ICC profiles. `export_compare --self-test` passed. The two-file form of `export_compare` produced the decoded CPU and worker comparisons. The comparison runners checked input SHA-256 before and after reading.
- Added `--source d750.nef --format jpeg --mode none --custom-icc target/p608/custom-probe/p608-user.icc` to the oracle command for the custom profile. `cargo run --offline --manifest-path target/p608/custom-probe/Cargo.toml -- target/p608/custom-probe/p608-user.icc target/p608/custom-probe/rust.icc` saved the Rust ICC. The test compared against the extracted CLI APP2 profile with no masking.
- The synthetic IPTC commands are in `target/p608/capture_iptc.py` and `target/p608/compare_iptc.py`. `export_fixture target/p608/iptc/source.jpg bench/work/export-oracle-p608/xmp/canon.cr3.xmp synthetic --metadata-matrix` published the Rust test images. JPEG APP13 matched 88/88 bytes, TIFF IIM matched 64/64 bytes including zero padding, and PNG matched the complete decompressed text. All three Rust containers omitted that IPTC input in Some and None.
- `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app -p lx-cms --lib --test api --test export_workflow --no-fail-fast -- --test-threads=1` passed 47 app unit tests, three LittleCMS API tests and the offscreen export workflow. Five pre-existing explicitly gated tests remained ignored by their definitions. The existing edit-storage test had measured reopen p95 of 23.41 ms and 23.58 ms on two earlier runs, above its 20 ms limit. The final run passed the same assertion. Builds used `CARGO_BUILD_JOBS=4` and `CARGO_TARGET_DIR=target/p608/build`. Compiler temporary directories were scoped to the build commands under `target/p608/tmp`. No command reached the ten-minute timeout.

## Speed

Nikon D750, None, wall seconds. Rust is a debug build and times render plus encode. Darktable includes CLI initialization. These measurements do not establish end-to-end release speed parity.

| Format | Rust 1 worker | Rust 8 workers | Darktable CPU, 8 threads | Darktable warm OpenCL |
| --- | ---: | ---: | ---: | ---: |
| JPEG | 19.527 | 10.698 | 1.909 | 14.300 |
| TIFF 8-bit | 9.204 | 4.610 | 2.363 | — |
| TIFF 16-bit | 9.454 | 4.818 | 3.040 | — |
| TIFF 32-bit float | 9.295 | 4.630 | 6.096 | — |
| PNG 8-bit | 15.552 | 7.387 | 3.349 | — |
| PNG 16-bit | 36.617 | 25.350 | 7.705 | — |

The JPEG OpenCL run used `--source d750.nef --format jpeg --mode none --opencl`. On the RTX 4090 the warmed pixelpipe took 0.574 s. The cold CLI run took 63.407 s. Its warmed JPEG had 4,137 decoded samples different from the darktable CPU JPEG, with a maximum absolute error of three 8-bit levels. Container metadata itself has no GPU implementation. The Part 1 built-in ICC generation medians were 3–92 µs in Rust release.

## Remaining

- **XMP packet parity.** The native catalogue emits XMP fields and source basename, but has no Exiv2 source/sidecar merge or Adobe packet serializer. The app cannot supply the resolved darktable module and blend parameter bytes, history numbering, masks or module order from its native settings. The distinction is visible even with flag zero, which leaves source XMP in the CLI output.
- **Maker notes and complete EXIF.** The Nikon D750 maker note shrinks from 145,420 source bytes to 31,590 in the CLI JPEG, and changes its Nikon header revision. The Z 6 II shrinks from 197,436 to 62,696 bytes. The Leica note is dropped. These cases require vendor-specific filtering, offset relocation and container support, including Canon CR3. Exact source and catalogue tag conversion also remains open.
- **IPTC coverage.** The native code covers structurally valid IIM import from the supported TIFF and Photoshop JPEG representations. Exiv2's IPTC typing and canonicalization, other source containers, and catalogue and formula merges are open. The PNG compressed text stream still needs matching zlib output.
- **ICC coverage.** The custom matrix-profile probe is exact. A fixture set for LUT profiles, unusual tag types and link structures is still needed to qualify every supported custom profile.
- **TIFF and PNG layout.** Exiv2 writes TIFF IFD0 at offset 8 and relocates values and strips. The Rust TIFF encoder writes IFD0 after image strips and retains its default Predictor entry. Its strip byte-count tag can also use a different integer type. PNG IDAT still uses a different filtering and deflate implementation, and its metadata deflate can differ. Equal decoded pixels do not close these serialized layout differences.
- **Highlight compensation.** The existing bridge rereads Pentax and Fujifilm maker notes to reproduce Exiv2 0.27 behavior and sets the bias before pipeline commit. A qualified Rust parser and native pipeline commit path are needed to remove that call without changing affected renders. This four-image corpus has neither camera family.
- **Performance gate.** Equivalent release timing boundaries and a qualified native render against the best shipped OpenCL path are still needed. No speed threshold or pixel tolerance changed.
