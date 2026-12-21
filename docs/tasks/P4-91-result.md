# P4-91 LibRaw port result

## Completed

The native CR3 entry point now carries LibRaw's identified and unpacked image parameters, active and raw dimensions, margins, pitch, inset crops, orientation, Canon ColorData, black and white levels, as-shot and preset white balance, and both camera matrices. It also reads Canon camera settings, the basic EXIF lens and shooting fields, and the Canon shot-order and selected maker-note fields. The same native decode supplies the full sensor mosaic and the four-channel raw2image bitmap. The CR3 import gate uses Rust-derived geometry throughout.

The darktable 5.6.2 consumer is `src/imageio/imageio_libraw.c`. Its three-colour CR3 path consumes the unpack snapshot's raw buffer and pitch, active-area margins and dimensions, corrected CFA, as-shot WB, XYZ-to-camera coefficients, channel black levels, and linear-white fallback. The native CR3 data covers that projection. Darktable also reads EXIF independently to populate the image record. The application still uses its existing CR3 import path.

The bundled LibRaw source now has a reproducible X3F-enabled oracle build. The native port reads the X3F directory, properties and preview sections, decodes the TRUE and split Quattro images in the two corpus files, applies Quattro autofocus correction and channel expansion, and copies the active area to the raw2image bitmap. Legacy Huffman and packed-row code and the SD Quattro autofocus correction have source translations awaiting positive qualification. CAMF headers and payload ranges are available to callers.

## Verification

- **CR3 import.** The 12/12 default inputs matched both shipped archives at 1 and 8 workers. The gate compares all named `idata` and `sizes` records in the open and raw snapshots, including XMP, plus `cam_mul`, `pre_mul`, `rgb_cam`, `cam_xyz`, scalar and per-channel black, optical-black statistics, coded and linear white, both WB tables, Canon sensor and ColorData fields, shooting fields, selected lens and other fields, and 239,812,864 sensor samples per worker setting. It also compares 12 normal raw2image bitmaps, 12 half-size bitmaps with a 90-degree user flip, the selected inset crop, the separately transposed size report, and the default/indexed thumbnail call sequence. Shot 1 passed 12/12, comprising the EOS R5 alternate 18,420,480-sample frame and 11 expected `-3` unpack statuses per worker setting.
- **CR3 regressions.** The existing preview projection passed 12/12 at 1 and 8 workers against both shipped archives, covering 12 default and 36 indexed JPEGs, XMP, parsed GPS, four exposure fields and Canon model IDs. The standalone mosaic gate passed 12/12 corpus cases and 11/11 synthetic cases against both archives at 1, 8 and 16 workers.
- **X3F reference and pixels.** Both Sigma files passed the enabled archive's full open, unpack, raw2image and default-thumbnail stages at 1 and 8 workers. The enabled archive's complete dumps agreed across the two worker settings. The native X3F projection passed 2/2 at both settings, covering 26,437,632 three-channel sensor pixels, 24,420,621 four-channel raw2image pixels and 12,120,412 JPEG bytes per setting. The two inputs exercise TRUE and Quattro, with the native path running serially at both settings.
- **Build and integrity.** Offline Rust build, formatting, Clippy with warnings denied, and all five unit tests passed. The corpus comparator verified every input SHA-256 before and after its readers. All CPU comparisons use exact bytes. No process reached the 600-second timeout and no build path returned Access denied.
- **Previous reference coverage.** Both shipped archives had matching full dumps for 102 manifest files at 1 and 8 workers in the prior pass, with 99 successful unpacks and raw2image outputs and 96 default thumbnails. The two X3Fs and Sony ILCE-7M5 ARW were open rejections in the shipped configuration. This pass reran the scoped CR3 and enabled X3F gates.

Replay from the worktree root.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$p491 = 'ports/lx-libraw'
$p491Manifest = "$p491/Cargo.toml"
$p491Python = 'C:/msys64/ucrt64/bin/python.exe'
$p491Gate = "$p491/oracle/compare_corpus.py"
$p491Examples = "$p491/target/release/examples"

cargo fmt --manifest-path $p491Manifest --check
cargo test --offline --manifest-path $p491Manifest --all-targets
cargo clippy --offline --manifest-path $p491Manifest --all-targets -- -D warnings
cargo build --offline --release --manifest-path $p491Manifest --examples
& "$p491/oracle/build-archive.ps1"
& "$p491/oracle/build-archive.ps1" -X3f

& $p491Python -B $p491Gate cr3-import libraw/cr3 --native "$p491Examples/cr3_import.exe"
& $p491Python -B $p491Gate cr3-import libraw/cr3 --native "$p491Examples/cr3_import.exe" --shot-select 1 --expect-shot-rejections 11
& $p491Python -B $p491Gate cr3-previews libraw/cr3 --native "$p491Examples/cr3_previews.exe"
& $p491Python -B $p491Gate crx-mosaic libraw/cr3 --native "$p491Examples/crx_mosaic.exe"
& $p491Python -B "$p491/oracle/make_modes.py"
& $p491Python -B $p491Gate crx-mosaic crx-modes --corpus "$p491/target/p491/synthetic" --native "$p491Examples/crx_mosaic.exe"
& $p491Python -B $p491Gate full libraw/x3f --x3f-oracle --oracle-only
& $p491Python -B $p491Gate x3f-pixels libraw/x3f --x3f-oracle --native "$p491Examples/x3f_pixels.exe"
```

The X3F build uses CMake 4.5.1 and UCRT64 GCC 16.2.0 with the pinned darktable checkout's `LibRaw-cmake` wrapper and sibling source, Release, Ninja, four build jobs, OpenMP, JPEG and zlib. It enables `ENABLE_X3FTOOLS` and writes to `ports/lx-libraw/target/p491/x3f-build`. The archive SHA-256 was `95a1aacbd7ece858d6e92f0bcea585bb310826413330e0d72993efa0fb30ae24`. The shipped archives remain the CR3 reference. Scope-specific JSON reports with input and output digests are under `ports/lx-libraw/target/p491`.

## Speed

CR3 speed work was deferred. The figures below are the previous pass's paired in-memory unpack medians in milliseconds across 12 files, with three runs per file and worker count.

| CR3 unpack | 1 worker | 8 workers | 16 workers |
|---|---:|---:|---:|
| Shipped `libraw.a` | 216.50 | 59.50 | 63.00 |
| Shipped `libraw_r.a` | 214.00 | 61.50 | 63.00 |
| Rust | 271.68 | 57.94 | 64.60 |

The standalone CR3 regression gate ran alongside the metadata gate. Its single-pass unpack medians were 283.25 / 65.58 / 62.16 ms in Rust and 219.00 / 62.50 / 65.00 ms in the shipped `libraw.a` at 1, 8 and 16 workers.

The X3F figures are single-pass in-memory stage times from the pixel gate, in milliseconds. File reads, dump writes, thumbnail output and hashing are outside these timers.

| X3F input and implementation | Unpack 1 | Unpack 8 | Raw2image 1 | Raw2image 8 |
|---|---:|---:|---:|---:|
| DP1 enabled archive | 189.00 | 179.00 | 8.00 | 8.00 |
| DP1 Rust | 252.90 | 234.80 | 7.87 | 7.08 |
| DP0 Quattro enabled archive | 584.00 | 553.00 | 33.00 | 38.00 |
| DP0 Quattro Rust | 772.14 | 742.94 | 28.16 | 27.32 |

## Remaining work

- **Full CR3 metadata and API.** The caller projection passes. The native full `libraw_data_t` dump still needs the remaining Canon CameraInfo/body and lens normalization branches, AF payloads and common maker fields, TIFF/EXIF date conversion with LibRaw's local-time semantics, and the remaining public colour and correction buffers. Full lifecycle testing requires a stateful LibRaw wrapper for open/recycle, callbacks, return and progress flags, thumbnail error-state fields, and `raw2image_ex` processing options.
- **CR3 branch fixtures.** The corpus exercises ColorData 9, 10 and 11. Version 12, nonzero file orientation, H.265 carry-through, malformed JPEGs and version 0x200 tile-boundary QP behavior still need independent oracle cases. The half-size gate covers an explicit 90-degree user flip and the resulting size transpose.
- **X3F metadata and variant coverage.** The native projection covers the two positive pixel paths. Full metadata comparison needs CAMF contents, property-to-metadata assignments, camera matrices and lens data. The legacy Huffman, packed rows, Merrill, SD Quattro and unsupported-model paths need positive and rejection fixtures. The corpus has no plain bitmap preview to qualify that branch.
- **Remaining families and app integration.** The next dossier phase needs a shared recursive TIFF/DNG parser with native loader dispatch for NEF/NRW, ARW/SR2/SRF and the other major families. The later families, output processors and writers still need native implementations and full dumps. The app needs a native import/image-record adapter and an end-to-end comparison against darktable, including its independent EXIF import path. No bridge dependencies were added.
- **Performance.** X3F unpack is slower than the enabled archive on both files. The native Huffman/TRUE path follows the reference bit-by-bit and decodes planes serially. Closing the speed gate needs an equivalent paired benchmark and a faster bit reader or plane scheduling, followed by exact verification. The one-worker and 16-worker CR3 speed deficits remain deferred. GPU twins and equivalent OpenCL comparisons remain open for both families.

## Proposed STATUS row

| RAW decoding — LibRaw 0.22.0, full port in progress | Native CR3 identification, core colour and shooting metadata, sensor pixels, crops, raw2image and thumbnails match on 12 corpus files at 1 and 8 workers. Native Sigma DP1 and DP0 Quattro sensor pixels, raw2image and JPEG previews match the enabled archive. Full metadata, remaining RAW families and app import are pending. | Pending | CR3 unpack medians at 1, 8 and 16 workers were 272 / 58 / 65 ms in Rust and 217 / 60 / 63 ms in the shipped archive. X3F unpack is slower than the enabled archive on both files. [Benchmark and verification](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port reproduces CR3 sensor pixels, camera colour coefficients, black and white levels, active-area geometry, raw2image output and embedded previews on the 12-file validation corpus. It also reproduces sensor and raw2image pixels and JPEG previews for the Sigma DP1 and DP0 Quattro. The application continues to use darktable for these formats while native import integration and broader format support are in development.
