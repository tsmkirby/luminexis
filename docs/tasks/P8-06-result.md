# P8-06 Export metadata and unified lx-exiv2 reader

## Done

This worktree unifies Library import and export metadata on the native Exiv2 port. Host rules forbid `git merge`, so the P8-05 reader, import scan and field-identity tests were copied from main and then folded into the port.

1. **One `lx-exiv2` crate.** `jpeg`, `read` and the classic TIFF walker serve the Library scan. JPEG and classic TIFF-family files use the in-process IFD scan. RAF, CR3, MRW and other containers the EXIF decoder understands fall back to `decode_exif`. Formats the native reader still does not handle use `exiv2.exe`. `native_scan_fields_match_the_exiv2_executable_on_the_corpus` keeps P8-05 field identity. Largest embedded JPEG preview choice and darktable's 4-tap fit remain in the thumbnail path.

2. **Export metadata.** All-mode export writes the Exif.Image, Photo, GPS, Interop and maker-note set that darktable attaches, plus the XMP packet darktable writes on export. JPEG APP1, TIFF IFD0 and PNG eXIf/iTXt carry that packet. Nikon maker notes are copied through after the embedded preview JPEG is stripped so the blob fits in JPEG APP1. History XMP is serialized from the loaded darktable history on the native `export_fixture --native --metadata-all` path.

The product export queue still merges embedded and sidecar XMP. It does not yet expand default develop history unless `Metadata.history_xmp` is set. Expanding that history needs the RAW `ImageMetadata` that `History::load_import` uses; opening the RAW again at encode time would add a second decode.

No Windows-only dependency was added beyond the FileSystem features already required by the copied P8-05 import path. The macOS seam is the same in-process reader and `LX_THREADS`.

## Verification

Release where noted, offscreen, `--offline`. `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-06\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`. Adapter: NVIDIA GeForce RTX 4090. `git merge` was not run.

```powershell
$env:CARGO_BUILD_JOBS='3'
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-06\target'
$env:LX_THREADS='6'
cargo fmt --manifest-path ports/lx-exiv2/Cargo.toml --check
cargo test --offline --manifest-path ports/lx-exiv2/Cargo.toml
cargo clippy --offline --manifest-path ports/lx-exiv2/Cargo.toml --all-targets -- -D warnings
C:/msys64/ucrt64/bin/python.exe -B ports/lx-exiv2/oracle/run.py --native-audit --corpus --timings
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-library --tests --lib -- --test-threads=1
$env:LX_DATA='D:\Dev-temp\luminexis\P8-06\work\lx-app-suite'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

| Suite | Result |
| --- | --- |
| `lx-exiv2` fmt, tests, clippy `-D warnings` | fmt clean; **5 passed**; clippy clean |
| Oracle `--native-audit --corpus --timings` | exit 0. DLL 0.28.9 `b967ed57…bdb94`. **622** value fixtures at 1 and 8 workers. **37,766** EXIF records replayed. Native **52/152** whole captures, **26,329/37,766** exact rows. Container reads **151/152**. 188 corpus hashes unchanged. |
| `lx-library` lib + tests | **32 passed, 0 failed.** lib 5, edit_history 5, engine 17, import 3, metadata 2. Main's P8-05 suite also had backup 2 and edit_history 6; those files are not on this unmerged branch. |
| `lx-app` lib + integration | **99 passed, 1 failed, 17 ignored.** Lib 55 passed, 6 ignored. `camera_exif_respects_metadata_modes` requires maker notes in All mode. `masks_native_controls` passed after a leftover ReadOnly cache copy was removed. |

D750 export versus darktable 5.6.2 with `plugins/lighttable/export/metadata_flags=2f`, compared with `exiv2 -pa` / `-pX`:

| Format | Ours | darktable | Missing keys | Extra keys |
| --- | ---: | ---: | ---: | --- |
| JPEG | 332 | 332 | 0 | 0 |
| PNG | 332 | 332 | 0 | 0 |
| TIFF | 344 | 343 | 0 | `Exif.Image.Predictor` |

Nikon decoded tags: **139/139** keys. Printed values match except `Exif.Nikon3.Preview` (ours 31494, darktable 31470) after preview strip and offset rewrite. MakerNote bytes: ours 31,612 (Nikon type 2.17 copy-through), darktable 31,574 (rewritten 2.16). History: 12/12 rows; decoded `params` and `blendop_params` match; zlib/base64 encoding differs (ours larger). `Xmp.xmp.Rating=1`, `DerivedFrom=d750.nef`, `history_end=12`, `iop_order_version=4`. DateTime/Software fields were not chased.

Original corpus hashes after the runs: **54/54 unchanged**. D750 NEF remains `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. No `.xmp` sidecar was written beside corpus originals. The shared `dtbridge.dll` was not rebuilt. No numerical tolerance was changed. No test was deleted or skipped.

## Speed

Import scan is `Catalogue::preview_import` of 400 of the 227×170 JPEGs, `LX_THREADS=6`.

| Workload | P8-05 | This run |
| --- | ---: | ---: |
| 400 JPEG warm `preview_import` | 17.5 ms median (n=3) | **17.3 ms** median of 6 warm samples (16.991–20.151 ms); first sample 71.096 ms |

Native D750 JPEG export, 6032×4032, `--native --jpeg-only`, three samples:

| Mode | Render + encode | Encode only |
| --- | --- | --- |
| metadata All | 2.104, 2.036, 2.103 s (median **2.103 s**) | 0.447, 0.423, 0.452 s |
| metadata None | 2.074, 2.113, 2.190 s (median **2.113 s**) | 0.411, 0.412, 0.453 s |

Full metadata export is within the None-mode spread. Encode stays about 0.42–0.45 s.

## Remaining items

- **Nikon maker-note rewrite.** darktable re-encodes the D750 MakerNote (type 2.16, 31,574 bytes). This export copies the camera note and strips the preview JPEG (type 2.17, 31,612 bytes). Decoded Nikon tags match except the Preview offset. A byte-identical Nikon rewrite is still open.
- **History blob encoding.** Decoded develop parameters match. The zlib/base64 `gz` strings are longer than darktable's `compress()` output, so `exiv2 -pa` prints different encoded values.
- **TIFF layout tags.** Extra `Exif.Image.Predictor`. `StripByteCounts` is Long where darktable writes Short. XMLPacket size, ICC bytes and strip offsets follow this encoder's TIFF layout.
- **Product export history.** The Develop export queue copies sidecar/embedded XMP. Default-history expansion currently runs on the native fixture path that already opens the RAW. Wiring `write_export_xmp` into the queue without a second RAW decode is still open.
- **`masks_ai`.** Subject inference returns Ok and attaches a component to the selected layer. The test reads `mask_layers[0]`, which stays empty when two layers are present. This is outside the metadata change; the test was not altered.
- **Unmerged main.** `git merge main` was not run. Backup tests and later main-only Library files are absent until the integrator merges.
- **Full native Exiv2 corpus parity.** Unchanged from P4-97: 52/152 whole captures, pending printers, incomplete maker-note families.

## Disk

Bulky oracle and export dumps stayed under `D:\Dev-temp\luminexis\P8-06`. Intermediate export image folders from earlier comparison rounds were removed after the tag lists were kept. Final `CARGO_TARGET_DIR` size is **15.99 GB**. Remaining work files are **0.87 GB**.

## Proposed STATUS row

| P8-06 | Export metadata | Partial | Library import uses the native lx-exiv2 reader at P8-05 scan speed. D750 JPEG/PNG export matches darktable's 332-tag set; TIFF adds Predictor. Nikon maker notes and decoded history match; maker-note bytes, zlib history encoding, TIFF layout tags, product-queue history expansion and `masks_ai` remain. |

## Proposed README text

Library import reads JPEG and classic TIFF-family metadata in process through the native Exiv2 port, with the same capture fields as the previous executable scan. Export can write darktable's EXIF, maker-note and XMP set on JPEG, TIFF and PNG, including Nikon maker notes and develop history. Remaining differences are maker-note re-encoding, compressed history text, and a few TIFF layout tags.
