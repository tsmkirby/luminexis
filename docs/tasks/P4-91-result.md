# P4-91 part 5 result

## Completed

- **Classic TIFF and DNG sensor decoding.** The shared TIFF reader now walks the top-level IFD chain and nested SubIFDs, and the CR3 parser uses the same tag reader. The native DNG path selects the default single-channel integer CFA image and decodes packed rows and SOF3 lossless JPEG, including the tiled JPEG layout. It applies the linearization table to the sensor samples. The new `dng-sensor` projection compares the selected decoder, raw dimensions, and complete unsigned 16-bit sensor plane.
- **Native pipeline input.** WP5 can call `lx_pipe::raw_input::decode_libraw(path, workers)` for CR3. It packs the uncropped sensor mosaic and supplies active-area margins, black levels, white level, CFA, and white balance. The shipped darktable loader rejects both corpus X3Fs as unsupported. The native RAW input entry reproduces that rejection. Positive X3F decoding is available through `lx_libraw::decoders::x3f`, which returns the three-channel sensor data. The separate, offscreen test executable calls the exported loader in the shipped `libdarktable.dll`.
- **X3F unpack speed.** The TRUE decoder uses an eight-bit Huffman prefix table and a buffered bit reader. The unchanged pixel comparison covers the legacy-model TRUE path on the DP1 and the split Quattro path on the DP0 Quattro, including its autofocus correction and channel expansion.

## Verification

- **DNG sensor projection.** All 10 files under `C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng` match both shipped archives at one and eight workers. Six packed files account for 121,764,800 samples and four lossless JPEG files account for 81,940,480 samples per worker setting. The files exercise 10-, 12-, 14-, and 16-bit packed samples, both TIFF byte orders, JPEG strips, and JPEG tiles. The DNG Rust path runs serially.
- **Pipeline input.** The offscreen loader comparison checks 12 exact CR3 inputs and two expected X3F rejections at each worker setting. It compares dimensions, all four margins, channel count, sample representation, CFA, black and white levels, WB float bits and every pixel byte on CR3. The strengthened X3F assertion checks the shipped loader's exact unsupported-format status.
- **RawSpeed regressions.** All three tests in the pipeline RAW-input integration suite passed. The existing loader comparison reported 77 exact matches and 10 shared rejections across 87 inputs. The existing debug test completed across the same 87 inputs without a decoder panic.
- **CR3 regressions.** The 12/12 default-shot and 12/12 shot-1 import projections match both shipped archives at one and eight workers. The shot-1 run includes one alternate frame and 11 expected missing-frame results per setting. The preview projection matches 12/12 at one and eight workers. The mosaic projection matches 12/12 corpus inputs and 11/11 synthetic cases at one, eight, and 16 workers against both shipped archives. Parts 1–4 also established exact import metadata, raw2image, thumbnail ordering and preview payloads on this scope.
- **Positive X3F projection.** Three consecutive runs matched both images at one and eight worker settings. Each setting covered 26,437,632 three-channel sensor pixels, 24,420,621 four-channel raw2image pixels and 12,120,412 JPEG bytes. The Rust TRUE path runs serially, so the two native worker settings exercise the same implementation. The enabled archive is the same `95a1aacbd7ece858d6e92f0bcea585bb310826413330e0d72993efa0fb30ae24` build used in part 4.
- **Build and input integrity.** The LibRaw crate passed offline formatting, Clippy with warnings denied, and five unit tests across all targets. The pipeline crate passed offline `cargo check`. The compared photos matched their manifest SHA-256 before and after their readers. Existing RawSpeed tests use before-and-after hashes. CPU comparisons used exact bytes. The offscreen probes were built in ignored targets and linked to the shipped loader. No process hit the 600-second timeout and no build path returned Access denied.
- **Existing archive coverage.** The earlier whole-corpus baseline matched both shipped archive dumps on 102 manifest inputs at one and eight workers, with 99 successful unpacks and raw2image outputs and 96 default thumbnails. The shipped build rejected the two X3Fs and Sony ILCE-7M5 ARW. The separate enabled archive supplies positive X3F results. This baseline is archive-to-archive evidence.

Replay from the worktree root.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:P491_DARKTABLE_RUNTIME = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable'
$p491 = 'ports/lx-libraw'
$manifest = "$p491/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$gate = "$p491/oracle/compare_corpus.py"
$examples = "$p491/target/release/examples"

cargo fmt --manifest-path $manifest --check
cargo test --offline --manifest-path $manifest --all-targets
cargo clippy --offline --manifest-path $manifest --all-targets -- -D warnings
cargo build --offline --release --manifest-path $manifest --examples
& "$p491/oracle/build-archive.ps1"
& "$p491/oracle/build-archive.ps1" -X3f
& ports/lx-rawspeed/oracle/build-dll.ps1 -Runtime $env:P491_DARKTABLE_RUNTIME
& ports/lx-rawspeed/oracle/build-dll.ps1 -LibRaw -Runtime $env:P491_DARKTABLE_RUNTIME
cargo check --offline --manifest-path luminexis/Cargo.toml -p lx-pipe
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --test rawspeed_inputs -- --test-threads=1 --nocapture

& $py -B $gate dng-sensor rawspeed/dng --native "$examples/dng_sensor.exe"
& $py -B $gate cr3-import libraw/cr3 --native "$examples/cr3_import.exe"
& $py -B $gate cr3-import libraw/cr3 --native "$examples/cr3_import.exe" --shot-select 1 --expect-shot-rejections 11
& $py -B $gate cr3-previews libraw/cr3 --native "$examples/cr3_previews.exe"
& $py -B $gate crx-mosaic libraw/cr3 --native "$examples/crx_mosaic.exe"
& $py -B "$p491/oracle/make_modes.py"
& $py -B $gate crx-mosaic crx-modes --corpus "$p491/target/p491/synthetic" --native "$examples/crx_mosaic.exe"
foreach ($run in 1..3) {
    & $py -B $gate x3f-pixels libraw/x3f --x3f-oracle --native "$examples/x3f_pixels.exe"
    if ($LASTEXITCODE -ne 0) { throw "X3F comparison failed on run $run" }
    Copy-Item "$p491/target/p491/x3f-pixels-native-x3f-enabled-shot0/report.json" `
        "$p491/target/p491/x3f-unpack-pass5-run$run.json"
}
```

## Speed

In-memory stage times are in milliseconds. File reads, output writes, and hashing are outside the stage timers. The X3F figures are medians of three paired runs per input and setting.

| X3F input and implementation | Unpack 1 | Unpack 8 | Raw2image 1 | Raw2image 8 |
|---|---:|---:|---:|---:|
| DP1 enabled archive | 179.00 | 175.00 | 9.00 | 8.00 |
| DP1 Rust | 80.41 | 80.49 | 9.09 | 8.03 |
| DP0 Quattro enabled archive | 616.00 | 635.00 | 33.00 | 38.00 |
| DP0 Quattro Rust | 219.44 | 217.49 | 33.74 | 32.80 |

These DNG and CR3 figures are single-pass medians across the files in each row. The DNG grouping has six packed files and four lossless JPEG files. The CR3 grouping has 12 files.

| Unpack stage and implementation | 1 worker | 8 workers | 16 workers |
|---|---:|---:|---:|
| Packed DNG, shipped `libraw.a` | 94.50 | 87.00 | |
| Packed DNG, shipped `libraw_r.a` | 82.00 | 86.00 | |
| Packed DNG, Rust | 17.62 | 25.64 | |
| Lossless JPEG DNG, shipped `libraw.a` | 187.50 | 197.00 | |
| Lossless JPEG DNG, shipped `libraw_r.a` | 179.50 | 216.50 | |
| Lossless JPEG DNG, Rust | 137.84 | 131.70 | |
| CR3, shipped `libraw.a` | 169.00 | 48.00 | 49.00 |
| CR3, shipped `libraw_r.a` | 168.50 | 50.00 | 49.00 |
| CR3, Rust | 213.82 | 51.89 | 52.61 |

## Remaining work

- **Phase 3 DNG variants.** Only the default single-channel unsigned CFA path has a positive oracle gate. The nondefault frame-selection rules, dual-sample Fuji layout, multi-channel LinearRaw, float, Deflate, lossy JPEG and SOF1 IDCT need native loader branches and positive fixtures. The packed tiled path and additional SOF3 predictor, restart and point-transform branches need dedicated fixtures. The 10-file manifest supplies packed strips and SOF3 strips and tiles.
- **Phase 3 vendor families.** The other 78 files in the RawSpeed manifests still need native LibRaw comparisons. Nikon NEF/NRW needs the vendor IFD selection, Nikon Huffman predictors and compression variants. Sony ARW/SR2/SRF and Minolta MRW need their respective layout, compression and model-specific dispatch. Canon CR2 needs slice and sRAW handling over its JPEG path, and CRW needs CIFF and Canon compressed loading. Fuji RAF needs its container, compressed block parsing and sensor layouts. Panasonic/Leica RW2/RWL, Olympus/OM ORF, Pentax PEF, Samsung SRW and Epson ERF each need their vendor dispatch, loader variants and calibration semantics.
- **Phase 4 remaining families.** Phase One and Leaf, Hasselblad, Sinar, Mamiya and Imacon, Kodak, Rollei, SMaL, Raspberry Pi, Nokia, Redcine, and the remaining container and headerless routes lack native ports and gates. The `load_raw` and thumbnail assignment audit still needs to reconcile camera aliases, decoder variants and custom cameras. Missing positive cases need corpus or synthetic fixtures.
- **Metadata and complete `libraw_data_t`.** Full TIFF and EXIF handling still needs recursive metadata dispatch, vendor maker notes, date and local-time semantics, the complete camera and lens tables, colour and correction structures, and pointer-backed payloads. CR3 still needs Canon CameraInfo/lens normalization and AF data, ColorData version 12, nonzero file orientation, H.265 carry-through, malformed JPEGs, and tile-boundary QP fixtures. X3F still needs CAMF payload decoding, metadata and matrix parity, and positive fixtures for legacy Huffman, packed rows, Merrill, SD Quattro and bitmap previews. The native fixture manifest currently has DP1 and DP0 Quattro.
- **Remaining public API, including `dcraw_process`.** A unified native state object must first reproduce open, unpack, thumbnail, recycle/reopen, callback, error, warning, and progress semantics, including all raw buffer representations. `dcraw_process` then needs LibRaw's black-level and exposure handling, interpolation, colour and profile stages, output conversion, memory images, and writers, with exact stage and output gates.
- **WP5 wiring and X3F.** The CR3 RAW input boundary is verified. The application still needs its native image record, independent EXIF inputs, and WP5 routing. A positive X3F pipeline input requires a pipeline contract for the three-channel sensor format and a positive loader oracle because the shipped loader rejects it.
- **Whole-port performance.** CR3 remains behind the fastest shipped archive medians in this run. Comparative timings for the remaining families require their native decoders. Any GPU twin still needs thread and CPU/GPU parity gates and a comparison with the fastest applicable darktable path. The measured unpack paths here are CPU paths.

## Proposed STATUS row

| RAW decoding — LibRaw 0.22.0, full port in progress | Native CR3 RAW input matches the darktable loader on 12 files. Packed and lossless JPEG CFA DNG sensor output matches LibRaw on 10 files. Sigma DP1 and DP0 Quattro sensor, raw2image and JPEG output match the X3F-enabled archive. Remaining decoders, metadata and processing API are in progress. | Pending | X3F unpack medians are 80 ms for DP1 and 217–219 ms for DP0 Quattro in Rust. The enabled archive measured 175–179 ms and 616–635 ms. [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port reproduces darktable's CR3 RAW input on the 12-file test corpus. It also reproduces LibRaw's integer CFA sensor output for ten packed or lossless JPEG DNGs and the sensor pixels, raw2image output, and previews for the Sigma DP1 and DP0 Quattro. The broader decoder, metadata, and processing API port is in progress.
