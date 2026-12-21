# P4-91 LibRaw port result

CR3 unpack remains bit-exact on the 12-file corpus at 1, 8 and 16 workers. In the paired benchmark, native medians fell by 19%, 30% and 28% at those worker counts. The eight-worker median met the shipped `libraw.a` target in that benchmark. The one-worker and 16-worker medians were 25.5% and 2.5% above the archive, respectively, so the speed gate remains open.

The Rust Rice decoder now consumes a common code's prefix and remainder together from a left-aligned buffer. The refill path retains escape and truncation handling. Inverse 5/3 lifting reuses three row buffers for the horizontal output of each level and writes vertical output directly to the reconstructed band. Mosaic conversion processes disjoint row ranges and writes adjacent Bayer samples together. These changes are confined to the LibRaw port. The application uses darktable for CR3.

## Verification

- **Corpus mosaics.** All 12 default shots matched both shipped darktable 5.6.2 archives at 1, 8 and 16 workers, including 239,812,864 sensor samples per worker setting, dimensions and white maximum. Shot 1 matched the EOS R5's 18,420,480-sample alternate dual-pixel track and all 11 expected `-3` unpack rejections at the same settings.
- **Synthetic mosaics.** All 11 cases matched both archives at 1, 8 and 16 workers. The new tiled type-3 fixture exercises 12-bit median precision and 14-bit coded precision. Existing cases cover one and four planes, all four CFA layouts, encodings 0, 1 and 3, all rounding masks, levels 0–3, legacy per-line quantizer updates, odd plane edges and multirow and multicolumn tiles.
- **Track selection and previews.** The CRX track and compressed-media projection matched on all 12 files for shots 0 and 1 at 1 and 8 workers. The preview projection matched on all 12 files at 1 and 8 workers, including 12 default and 36 indexed JPEGs, preview geometry and status, XMP, structured GPS, Canon model IDs and four EXIF exposure fields.
- **Bayer raw2image.** The two archives matched on their full dumps for all 12 CR3 files at 1 and 8 workers. Rust matched all 12 cropped four-channel bitmaps at both settings when supplied with the archive's mosaic and geometry.
- **Build and integrity.** Formatting, Clippy with warnings denied and all five Rust tests passed. The new unit test covers a Rice escape spanning refills and checks the end-of-stream error. The comparator verified every corpus input's SHA-256 before and after its readers. Comparisons use exact bytes. No command reached the 600-second timeout and no build path was denied.
- **Whole-corpus reference.** The previous run matched both archives on 102/102 inputs at 1 and 8 workers, with 99 successful unpacks and raw2image bitmaps and 96 default thumbnails. Open rejected two X3F files and one Sony ILCE-7M5 ARW. This update reran the CR3 subset.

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
& $p491Python ports/lx-libraw/oracle/make_modes.py
& $p491Python $p491Gate crx-mosaic crx-modes --corpus ports/lx-libraw/target/p491/synthetic --native "$p491Examples/crx_mosaic.exe"
& $p491Python $p491Gate crx-mosaic libraw/cr3 --native "$p491Examples/crx_mosaic.exe"
& $p491Python $p491Gate crx-mosaic libraw/cr3 --native "$p491Examples/crx_mosaic.exe" --shot-select 1 --expect-shot-rejections 11
foreach ($shot in 0, 1) {
    & $p491Python $p491Gate crx-track libraw/cr3 --native "$p491Examples/crx_track.exe" --shot-select $shot
}
& $p491Python $p491Gate cr3-previews libraw/cr3 --native "$p491Examples/cr3_previews.exe"
& $p491Python $p491Gate full libraw/cr3 --oracle-only --raw2image-probe "$p491Examples/crx_raw2image.exe"
```

## Speed

The fresh benchmark on an Intel Core i9-13900K rotates the executable order and runs each input three times per worker count. Each cell is the median of the 12 per-file medians, in milliseconds. The probes load input into memory before timing. The unpack timer includes CRX media setup through the final mosaic and excludes dump writes and hashing. All 540 paired benchmark dumps matched by SHA-256. The benchmark compared the two archives, the starting Rust implementation, the retained Rust implementation, and a direct-write experiment. The direct-write experiment did not improve the median over the retained build and was removed.

| CRX unpack | 1 worker | 8 workers | 16 workers |
|---|---:|---:|---:|
| Shipped `libraw.a` | 216.50 | 59.50 | 63.00 |
| Shipped `libraw_r.a` | 214.00 | 61.50 | 63.00 |
| Rust at start of this pass | 336.44 | 82.81 | 90.02 |
| Rust with buffered Rice decoding and row-based lifting | 271.68 | 57.94 | 64.60 |

Rust met the per-file `libraw.a` median on 0/12, 6/12 and 5/12 files at 1, 8 and 16 workers. The final single-pass gate measured 238.28 / 58.04 / 58.82 ms for Rust and 196.00 / 57.00 / 58.00 ms for `libraw.a`. The eight-worker median moved across the target between the two runs. The preceding task record measured 503.34 / 148.35 / 144.53 ms for Rust and 277.50 / 99.50 / 100.00 ms for `libraw.a`.

The separate, file-based Bayer raw2image gate starts with a decoded mosaic. Its 1- and 8-worker medians were 43.12 / 34.05 ms for Rust, 44.00 / 45.50 ms for `libraw.a` and 47.00 / 45.50 ms for `libraw_r.a`.

For the initial profile, per-stage timers in an ignored copy of the starting Rust source measured three one-worker runs per file. The median band decoding and dequantization stage was 237.96 ms across the 12 files. The separate lifting stage took 85.10–179.49 ms on the six C-RAW files. Mosaic scatter took a median 33.39 ms. Those measurements motivated changes to the Rice reader, lifting buffers and mosaic writes.

The diagnostic benchmark driver and measurements are under `ports/lx-libraw/target/p491/profile/` as `paired.py` and `paired.json`. The single-pass replay above prints unpack medians and writes full reports under `ports/lx-libraw/target/p491/`.

## Remaining work

- **CR3 speed.** Close the single-worker and 16-worker deficits against `libraw.a`. The coefficient decoder still materializes whole bands before lifting, and Rice adaptation remains serial within each band. Qualify improvements against exact corpus mosaics and fresh paired timings. A native GPU twin and an equivalent darktable/OpenCL comparison remain pending.
- **CR3 branch coverage.** The remaining positive fixture needs defined version 0x200 tile-boundary QP behavior. The first QP level can index before the archive's table at a bottom extension. Rust bounds that access. Add defined positive coverage and malformed-input cases tied to native stage statuses. H.265 and damaged JPEG header handling still need fixtures.
- **CR3 metadata and API.** The full dumper comparison needs native field values and stage snapshots. Remaining source includes TIFF/EXIF tag dispatch, Canon camera-info and colour tables, white balance, black and saturation levels, correction data, orientation and crop normalization. The current raw2image gate gets its geometry from the archive. Thumbnail lifecycle, progress flags and ownership still need native API state.
- **X3F.** The shipped archives reject both X3F files because X3F support is disabled. Build a second archive from the bundled source with `ENABLE_X3FTOOLS=ON` before porting and gating X3F against positive reference results.
- **Other families and public processing.** The TIFF/DNG and remaining format gates need native identification, loaders and metadata in the [dossier's phase order](../ports/libraw.md). Full processing and app integration need the remaining buffer representations, callbacks, lifecycle, writers, and an end-to-end native dump across the reference corpus.
