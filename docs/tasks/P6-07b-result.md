# P6-07b Export JPEG

## Done

- Export passes packed 8-bit RGB to the public `lx_jpeg::encode_rgb` API. The compressor uses darktable 5.6.2's baseline-clamped quantizers, optimized Huffman coding, sequential scans, and JFIF 1.01 with the selected resolution in pixels per inch. It selects IFAST below quality 50, FLOAT above 95, and ISLOW in between. Input smoothing is 60 below quality 40, 40 at 40–59, 20 at 60–79, and off from 80.
- Export offers Auto, 4:4:4, 4:4:0, 4:2:2, and 4:2:0. Auto uses 4:2:0 through quality 90, 4:2:2 at 91–92, and 4:4:4 from 93. Existing saved JPEG settings load as Auto and new presets retain the selected mode.
- JPEG metadata is written in darktable's observed final order, with JFIF followed by EXIF APP1, XMP APP1, and chunked ICC APP2. Export uses its existing metadata settings and native EXIF/XMP payloads.
- The existing `export_fixture` example accepts `--jpeg-only`. It uses the preserved reference's explicit settings of quality 95, 4:4:4, 300 ppi, full-size linear Rec.2020, and relative colorimetric intent. The preserved `xmp/` directory was empty in this worktree. The edits were regenerated under the ignored target path using the same sharpen settings and `make_xmp` helper as `bench/p607_export_oracle.py`.

## Measured

- **0/90 whole JPEG files matched byte-for-byte. All 90/90 matched in decoded RGB** with zero differing samples. All 90 also matched byte-for-byte in JFIF, DQT, SOF0, DHT, SOS, and the entropy-coded scan. The file differences were confined to APP1 and APP2 metadata.
- ICC differed in all 90 pairs. 87 pairs also differed in EXIF and XMP, two in XMP only alongside ICC, and one in EXIF only alongside ICC. The first file difference was the marker ID after JFIF. The preserved JPEG begins its APP1 metadata there and the fixture begins its ICC APP2.
- The preserved JPEGs contain 88 EXIF packets and 89 XMP packets. All 89 embedded XMP packets contain the same sharpen parameters as the regenerated edits. The darktable Rec.2020 ICC payload is 904 bytes. The LUMINEXIS profile is 608 bytes, with matching Rec.2020 colorant and tone-curve tags on the Nikon D750 probe.
- Whole-file comparisons used the original JPEG bytes. The byte diff parsed JFIF, EXIF, XMP, ICC, quantization tables, frame header, Huffman tables, scan header and entropy-coded scan separately. The `export_compare` example independently compared decoded RGB without applying the embedded profiles.
- All 100 source hashes matched before and after, along with any source sidecars, the applied edits, and the preserved JPEGs. The per-fixture hashes, comparison counts, and marker differences are in [compare.jsonl](../../luminexis/target/p607b/compare.jsonl). The two runs covered the manifest between them. The serial runner was stopped once the remaining fixtures belonged to the second run. No fixture or comparator timed out.
- The offline, headless `lx-app` suite passed 67 tests with 16 existing ignores. All 14 suite input hashes matched before and after. The five focused Export tests and the comparator self-test also passed.

Run the suite with `cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-app --no-fail-fast -- --test-threads=1`. The comparison used `export_fixture <source> <edit.xmp> <name> --jpeg-only` with `LX_EXPORT_ORACLE_DIR` under `luminexis/target/p607b`, then `export_compare <LUMINEXIS JPEG> <darktable JPEG>` on each available pair. The runtime was selected from this worktree's `luminexis/runtime/darktable`.

## Open

- Whole-file parity requires matching metadata payloads. The fixture exports with its metadata setting set to None. The preserved darktable JPEGs carry camera EXIF and, where present, XMP. Their embedded linear Rec.2020 profiles also have different descriptive tags, header flags, and creation timestamps from the current Export profile.
- The same ten RAWs from P6-07 failed in the bridge before JPEG encoding and had no preserved JPEG to compare. Their manifest IDs are 009, 013, 036, 037, 080, 082, 083, 090, 095, and 098.
