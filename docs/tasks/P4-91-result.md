# P4-91 LibRaw port result

**CR3 mosaic parity is verified. Phase 1 remains open for full metadata, API state, and branch coverage.** The Rust crate reconstructs the selected CRX sample through entropy decoding, inverse quantization, inverse 5/3 lifting, and sensor layout conversion. The preview projection includes default and indexed JPEG bytes, XMP, structured GPS, Canon model ID, ISO, shutter, aperture, and focal length. The application continues to use darktable for CR3.

The [LibRaw dossier](../ports/libraw.md) records the source checklist. The oracle is the pair of shipped darktable 5.6.2 archives in the primary checkout. UCRT64 GCC and G++ rebuild the dumper against those archives with a workspace-local temporary directory. The Rust implementation adds no application dependency or bridge call.

## Verification

- **CR3 corpus mosaics.** All 12 files matched both shipped archives at 1, 8 and 16 workers for shot 0. Each worker setting compared 239,812,864 sensor samples along with dimensions and white maximum. The EOS R5 alternate dual-pixel track matched another 18,420,480 samples at all three settings. The shot-1 gate also matched the signed unpack status `-3` for all 11 single-shot files and required exactly 11 rejections. The track and compressed-media projection still matched 12/12 at shots 0 and 1 at 1 and 8 workers.
- **CRX synthetic mosaics.** All 10 cases matched both archives at 1, 8 and 16 workers. They cover one and four planes, all CFA scatter layouts, encodings 0, 1 and 3, rounding masks 1, 2 and 4, predicted and independent lines, legacy per-line quantizer updates, levels 0–3, odd plane edges, and multirow and multicolumn tiles including a 3-by-3 grid. Nonzero high-pass coefficients revealed two vertical boundary behaviors. The Rust lifting code reproduces the advanced coefficient pointer at a top neighbor and five-row tap reuse at a bottom neighbor.
- **CR3 metadata and previews.** The projection matched on 12/12 files against both shipped archives at 1 and 8 workers. It includes 12 default and 36 indexed JPEG payloads, list offsets and lengths, dimensions, format, component count and extraction status. XMP payload bytes, all fields in `parsed_gps`, Canon model ID and the four EXIF exposure values matched. Indexed extraction was exercised independently of the default thumbnail load. CDI1, CMT1–4 and CTMD payload handling are additional source ports outside the full field-level gate.
- **Bayer raw2image regression.** 12/12 cropped four-channel bitmaps matched at 1 and 8 native workers using the archive mosaic and identified geometry. The archives independently matched each other's full CR3 dumps at those worker counts.
- **Previous whole-corpus oracle baseline.** The prior result recorded 102/102 exact archive dumps at 1 and 8 workers. Both archives unpacked 99 files, with two X3F files and the Sony ILCE-7M5 ARW rejected at open. The successful inputs produced 99 raw2image bitmaps and 96 default thumbnails. The whole-corpus baseline was retained for reference. This update reran the 12-file CR3 subset.
- **Build and corpus integrity.** Formatting, Clippy with warnings denied, and four Rust tests passed. Each corpus run verified manifest SHA-256 before readers launched and checked SHA-256 again after the last reader exited. All comparisons use exact bytes. No run exceeded 600 seconds and no build path was denied.

Replay from the worktree root.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$p491Manifest = 'ports/lx-libraw/Cargo.toml'
cargo fmt --manifest-path $p491Manifest --check
cargo test --offline --manifest-path $p491Manifest --all-targets
cargo clippy --offline --manifest-path $p491Manifest --all-targets -- -D warnings
cargo build --offline --release --manifest-path $p491Manifest --examples
& ports/lx-libraw/oracle/build-archive.ps1

$p491Python = 'C:/msys64/ucrt64/bin/python.exe'
$p491Gate = 'ports/lx-libraw/oracle/compare_corpus.py'
$p491Examples = 'ports/lx-libraw/target/release/examples'
foreach ($shot in 0, 1) {
    & $p491Python $p491Gate crx-track libraw/cr3 --native "$p491Examples/crx_track.exe" --shot-select $shot
}
& $p491Python $p491Gate crx-mosaic libraw/cr3 --native "$p491Examples/crx_mosaic.exe"
# Shot 1 yields one mosaic and exactly 11 out-of-range shot statuses.
& $p491Python $p491Gate crx-mosaic libraw/cr3 --native "$p491Examples/crx_mosaic.exe" --shot-select 1 --expect-shot-rejections 11
& $p491Python ports/lx-libraw/oracle/make_modes.py
& $p491Python $p491Gate crx-mosaic crx-modes --corpus ports/lx-libraw/target/p491/synthetic --native "$p491Examples/crx_mosaic.exe"
& $p491Python $p491Gate cr3-previews libraw/cr3 --native "$p491Examples/cr3_previews.exe"
& $p491Python $p491Gate full libraw/cr3 --oracle-only --raw2image-probe "$p491Examples/crx_raw2image.exe"
```

Reports are under `ports/lx-libraw/target/p491`. The comparator retains differences and can retain all dumps with `--keep-dumps`.

## Speed

Median milliseconds across the 12 CR3 corpus files. The mosaic probe loads input into memory before timing. The unpack interval includes CRX media setup through the final mosaic. Dump writes and hashing are outside the timed interval. Bayer raw2image uses the separate file-based full gate and starts from an already decoded mosaic in every implementation.

| Stage | Shipped `libraw.a`, 1 / 8 / 16 | Shipped `libraw_r.a`, 1 / 8 / 16 | Rust, 1 / 8 / 16 |
|---|---:|---:|---:|
| CRX unpack | 277.50 / 99.50 / 100.00 | 266.00 / 83.50 / 86.00 | 503.34 / 148.35 / 144.53 |
| Bayer raw2image | 61.00 / 64.50 / — | 58.50 / 55.00 / — | 52.40 / 38.12 / — |

Native CRX unpack is 1.81×, 1.49× and 1.45× the `libraw.a` time at 1, 8 and 16 workers, respectively. The speed gate is open.

## Remaining work

- **Complete CRX coverage.** Create vertical-tile version 0x200 fixtures with QP table extensions and a type-3 fixture with a distinct median precision. LibRaw's QP row expression can index before the first level's table at a bottom extension. The Rust implementation bounds that read, and an archive case with defined behavior is needed before claiming parity there. The probe verifies out-of-range shot status. The native API still needs integrated stage status codes and malformed-input tests.
- **Complete CR3 identification and thumbnail state.** The immediate blocker is the remaining TIFF/EXIF and Canon maker-note field interpretation. Camera-info dispatch, white balance, black and saturation levels, correction tables, orientation and final crop normalization still need ports and full dumper comparison. Add positive H.265 and damaged JPEG fixtures and wire thumbnail ordering, progress flags, and ownership into the native API.
- **X3F.** Phase 2 follows full CR3 qualification. The shipped archives have X3F disabled. A separately built archive from the same source with `USE_X3FTOOLS` enabled is required to qualify the two positive inputs and the X3F decoder and metadata paths. The enabled archive has not been built.
- **TIFF/DNG and remaining families.** Their native dispatch and decoder implementations depend on shared identification, TIFF/maker-note and raw buffer state. Preserve the dossier order and qualify individual families with the shipped archive dumps.
- **Full processing API and app integration.** Wire native metadata and geometry to raw2image, complete non-Bayer representations, callbacks, thumbnail lifecycle, postprocessing and output, then qualify the native full dumper across the 102-file corpus.
- **Performance and GPU.** The current wavelet path materializes whole bands and planes. Profile entropy and reconstruction separately and reduce intermediate allocations while preserving the exact mosaic gate. A native GPU twin and a timed equivalent darktable/OpenCL comparison remain pending.
