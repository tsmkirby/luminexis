# P8-06 Export metadata and unified lx-exiv2 reader

## Done

This run resolved the in-progress `git merge main` on `p497-exiv2` and kept both sides.

1. **Unified `lx-exiv2`.** The add/add files `read.rs` and `tiff.rs` keep the port decoder, classic IFD walker, JPEG/TIFF scan, RAF/CR3/MRW fallback through `decode_exif`, and export helpers (`metadata`, `value`, `tiff::image::decode_exif`). Main's Library callers still compile against `read::scan_tags`, `read::xmp_packet`, `read::previews` and `read::largest_jpeg_preview`.

2. **Main Library and portable layout.** `portable_root`, Library store inside the portable folder, and `exiv2.exe` lookup beside the exe or in `bin\` remain. Thumbnail generation still takes the largest embedded JPEG and fits it with darktable's 4-tap zoom. `metadata.rs` keeps the native reader and adds main's `import::is_jpeg` guards. `thumbnails.rs` keeps a single `write_thumb_jpeg`. Catalogue backup from main is present.

3. **Export fixture.** Native export still writes develop history through `history_xmp`, and main's `Renderer` split plus `LX_EXPORT_TRACE_STAGES` tracing remain. `lx-app` depends on `lx-exiv2` and keeps main's `image` WebP feature. `Cargo.lock` was updated offline so `lx-app` lists `lx-exiv2`.

No Windows-only dependency was added. The macOS seam is the same in-process reader, `LX_THREADS`, and `exiv2` beside the executable.

## Verification

Release where noted, offscreen, `--offline --locked` for the workspace suites. `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-06\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`. Adapter: NVIDIA GeForce RTX 4090.

```powershell
$env:CARGO_BUILD_JOBS='3'
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-06\target'
$env:LX_THREADS='6'
cargo fmt --manifest-path ports/lx-exiv2/Cargo.toml --check
cargo test --offline --manifest-path ports/lx-exiv2/Cargo.toml
cargo clippy --offline --manifest-path ports/lx-exiv2/Cargo.toml --all-targets -- -D warnings
C:/msys64/ucrt64/bin/python.exe -B ports/lx-exiv2/oracle/run.py --native-audit --corpus --timings
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-library --tests --lib -- --test-threads=1
$env:LX_DATA='D:\Dev-temp\luminexis\P8-06\work\lx-app-suite'
cargo test --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-app --example export_fixture
```

| Suite | Result |
| --- | --- |
| `lx-exiv2` fmt, tests, clippy `-D warnings` | fmt clean; **5 passed**; clippy clean |
| Oracle `--native-audit --corpus --timings` | exit 0. DLL 0.28.9 `b967ed57…bdb94`. **622** value fixtures at 1 and 8 workers. **37,766** EXIF records replayed. Native **52/152** whole captures, **26,329/37,766** exact rows. Container reads **151/152**. 188 corpus hashes unchanged. |
| `lx-library` lib + tests | **35 passed, 0 failed.** lib 5, backup 2, edit_history 6, engine 17, import 3, metadata 2. `native_scan_fields_match_the_exiv2_executable_on_the_corpus` and `largest_embedded_preview_matches_darktable_choice_on_the_d750` passed. |
| `lx-app` lib + bins + integration | **133 passed, 0 failed, 18 ignored.** `camera_exif_respects_metadata_modes` passed. `masks_ai` passed. `robustness::panic_writes_a_local_crash_report` re-enters a child that panics on purpose; the parent then passes. |
| `export_fixture` example | release build succeeded |

Original corpus hashes after the runs: **12/12 unchanged**. D750 NEF remains `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665`. The P8-04 227×170 JPEG `frame-00001.jpg` remains `2681EF41347CF61C1394A9FA22F30964E0CD1DD969F8D5B040F05EDE94AA4F38`. No `.xmp` sidecar was written beside those files. The shared `dtbridge.dll` was not rebuilt. No numerical tolerance was changed. No test was deleted or skipped.

## Speed

Import scan is `Catalogue::preview_import` of the 400 JPEGs in `D:\Dev-temp\luminexis\P8-06\work\import-n400`, `LX_THREADS=6`.

| Workload | P8-05 | Previous P8-06 | This merge |
| --- | ---: | ---: | ---: |
| 400 of the 227×170 JPEGs, warm `preview_import` | 17.5 ms median | 17.3 ms median | **15.7 ms** median of 6 warm samples (14.635–16.039 ms); first sample 277.830 ms |

Export encode was not re-timed on this merge. The previous P8-06 native D750 JPEG export medians remain 2.103 s with metadata All and 2.113 s with metadata None.

## Remaining items

- **Nikon maker-note rewrite.** darktable re-encodes the D750 MakerNote. This export still copies the camera note and strips the preview JPEG. Decoded Nikon tags match except the Preview offset.
- **History blob encoding.** Decoded develop parameters match. The zlib/base64 history strings remain longer than darktable's `compress()` output.
- **TIFF layout tags.** Extra `Exif.Image.Predictor`. `StripByteCounts` is Long where darktable writes Short.
- **Product export history.** The Develop export queue copies sidecar/embedded XMP. Default-history expansion currently runs on the native fixture path that already opens the RAW.
- **Full native Exiv2 corpus parity.** Unchanged from P4-97: 52/152 whole captures, pending printers, incomplete maker-note families.

## Disk

Bulky outputs stayed under `D:\Dev-temp\luminexis\P8-06`. Debug artifacts, the scan-bench scratch crate, merge dump files, and the stale worktree `target/` folder on drive C were deleted. Final `CARGO_TARGET_DIR` size is **10.29 GiB** (11,045,311,396 bytes). Remaining work files are **0.89 GiB**.

## Proposed STATUS row

| P8-06 | Export metadata | Partial | Main is merged into the native lx-exiv2 branch. Library import uses the unified reader; portable `data\` and packaged `exiv2` lookup remain. `lx-library` 35 passed; `lx-app` 133 passed, 18 ignored. D750 export metadata from the previous P8-06 run still has maker-note rewrite, history encoding, TIFF layout tags and product-queue history expansion open. |

## Proposed README text

Library import reads JPEG and classic TIFF-family metadata in process through the native Exiv2 port, with the same capture fields as the previous executable scan. A portable folder keeps the catalogue inside itself and can use the `exiv2` program packed beside the app. Export can write darktable's EXIF, maker-note and XMP set on JPEG, TIFF and PNG. Remaining differences are maker-note re-encoding, compressed history text, and a few TIFF layout tags.
