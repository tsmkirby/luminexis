# P4-91 part 6 result

## Completed

- **Nikon NEF and NRW sensor decoding.** The native default-shot path reads TIFF image directories and the Nikon curve tags in both maker-note layouts. It handles 12- and 14-bit Nikon Huffman streams, split-row tables and quantization curves, packed words with and without control bytes, padded and striped rows, unpacked words, and mono and three-channel 14-bit packed rasters. The Nikon sRAW path interpolates chroma, applies LibRaw's RGB conversion and curve, and can distribute complete rows across workers.
- **Minolta MRW sensor decoding.** The native default-shot path reads PRD and TTW, recognizes Minolta and Konica Minolta identification, and decodes the packed Dynax 5D and 7D and the unpacked DiMAGE 5.
- **Sensor gate.** The archive and native probes compare decoder name, raw dimensions, sample representation and the complete sensor buffer. The Minolta gate selects the three `.mrw` files in the mixed Sony manifest. The Nikon gate covers the full Nikon manifest. All native decoding stays in `lx-libraw`.

## Verification

- **Nikon corpus.** All **10/10** files under `rawspeed/nikon` matched both shipped archives at one and eight workers in three consecutive runs. Per worker setting, the comparison covered 93,329,056 mosaic samples and 13,079,040 four-channel sRAW pixels, for 291,290,432 sensor bytes. The Rust sRAW path uses the requested workers. The other Nikon loaders are serial.
- **Minolta corpus.** All **3/3** MRWs under `rawspeed/sony` matched both shipped archives at one and eight worker settings in three consecutive runs. Each setting covered 15,286,720 mosaic samples. The Rust MRW loaders are serial.
- **Nikon synthetic layouts.** All **8/8** cases matched both shipped archives at one and eight workers, for 168,320 sensor bytes per setting. The fixtures cover one- and three-channel packed 14-bit, padded and noncontiguous striped 12-bit, word-swapped 12-bit with and without control bytes, shifted big-endian words, and 14-bit lossy interpolation with a split row and shifted residuals.
- **Regression gates.** The existing DNG sensor gate passed **10/10** against both shipped archives. The existing CR3 import gate passed **12/12** against both shipped archives, including raw2image and thumbnail ordering. The existing positive X3F gate passed **2/2** against the X3F-enabled archive, including raw2image and previews. These runs covered both worker settings. The shipped darktable loader comparison for CR3 was established in part 5.
- **Build and integrity.** Formatting, all five existing Rust unit tests across all targets, offline Clippy with warnings denied, and the offline release example build passed. Both shipped archive SHA-256 values match the dossier. Every decoded source photo or fixture passed the manifest SHA-256 check before and after the comparison. All CPU comparisons were byte-exact. No command reached the 600-second timeout or returned Access denied.

Replay from the worktree root.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$gate = "$p/oracle/compare_corpus.py"
$examples = "$p/target/release/examples"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"
& $py -B "$p/oracle/make_nikon_layouts.py"
& $py -B $gate sensor nikon-layouts --corpus "$p/target/p491/synthetic" --native "$examples/sensor.exe"
foreach ($run in 1..3) {
    & $py -B $gate sensor rawspeed/nikon --native "$examples/sensor.exe"
    if ($LASTEXITCODE) { throw "Nikon gate failed on run $run" }
    Copy-Item "$p/target/p491/sensor-native-shot0/report.json" "$p/target/p491/nikon-pass6-run$run.json"
    & $py -B $gate sensor rawspeed/sony --extension .mrw --native "$examples/sensor.exe"
    if ($LASTEXITCODE) { throw "MRW gate failed on run $run" }
    Copy-Item "$p/target/p491/sensor-native-shot0-mrw/report.json" "$p/target/p491/mrw-pass6-run$run.json"
}

& $py -B $gate dng-sensor rawspeed/dng --native "$examples/dng_sensor.exe"
& $py -B $gate cr3-import libraw/cr3 --native "$examples/cr3_import.exe"
& "$p/oracle/build-archive.ps1" -X3f
& $py -B $gate x3f-pixels libraw/x3f --x3f-oracle --native "$examples/x3f_pixels.exe"
```

## Speed

Median in-memory unpack time in milliseconds over three runs per input and worker setting. The stage timers exclude source reads, dump writes, and hashing. Both sRAW inputs beat the fastest shipped archive median at eight workers and trail it at one worker. The other eleven inputs beat the fastest shipped archive median at both worker settings.

| Input | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| Nikon D2X packed | 33.00 | 34.00 | 34.00 | 35.00 | 6.12 | 6.30 |
| Nikon Z fc 12-bit lossless | 261.00 | 255.00 | 253.00 | 252.00 | 184.31 | 186.72 |
| Nikon Z fc 14-bit lossless | 267.00 | 285.00 | 267.00 | 257.00 | 199.28 | 176.00 |
| Nikon 1 J2 lossy | 123.00 | 124.00 | 118.00 | 124.00 | 89.19 | 88.11 |
| Nikon Coolpix P7800 NRW | 7.00 | 8.00 | 8.00 | 8.00 | 5.11 | 4.60 |
| Nikon D1X Huffman | 60.00 | 65.00 | 64.00 | 59.00 | 49.20 | 44.46 |
| Nikon D1X packed | 15.00 | 14.00 | 14.00 | 14.00 | 2.94 | 2.75 |
| Nikon D810 sRAW | 70.00 | 83.00 | 73.00 | 83.00 | 86.35 | 17.45 |
| Nikon D4S sRAW | 32.00 | 37.00 | 31.00 | 36.00 | 38.38 | 6.83 |
| Nikon D100 packed with control bytes | 20.00 | 20.00 | 19.00 | 24.00 | 3.85 | 3.87 |
| Minolta Dynax 7D | 17.00 | 18.00 | 17.00 | 16.00 | 3.12 | 3.16 |
| Minolta Dynax 5D | 18.00 | 19.00 | 19.00 | 18.00 | 3.11 | 3.38 |
| Minolta DiMAGE 5 | 4.00 | 4.00 | 4.00 | 5.00 | 1.60 | 2.50 |

## Remaining work

- **Nikon variants and MRW qualification.** Legacy Nikon E-series and Coolscan routes, Nikon Transfer TIFF dispatch, alternate sRAW flags, and exact malformed-input behavior need fixture coverage and public state. The bundled NEF high-efficiency decoder returns unsupported for JPEG XS. Its rejection path still needs a signed-status gate. MRW's additional PRD, RIF, WBG and nested TIFF metadata need a field-level comparison.
- **DNG variants.** Default unsigned CFA packed and SOF3 cases pass. Nondefault shots, dual-sample Fuji, multichannel LinearRaw, float, Deflate, lossy JPEG, SOF1 IDCT, packed tiles, and additional SOF3 predictor/restart/point-transform branches need native routes or dedicated positive fixtures. The ten manifest inputs only supply packed strips and SOF3 strips and tiles.
- **Other Phase 3 TIFF and vendor families.** The Sony ARWs still need decoder dispatch for ARW compression, word-aligned and newer layouts and the ILCE-7M5 rejection. SR2 and SRF require fixtures. Canon CRW and CR2 need CIFF and slice/sRAW handling. Fuji RAF needs its container and compressed blocks. Panasonic/Leica, Olympus/OM, Pentax, Samsung and Epson need their vendor loaders and calibration. The remaining RawSpeed manifest files still need native LibRaw comparisons.
- **Phase 4 remaining families.** Phase One/Leaf, Hasselblad, Sinar, Mamiya/Imacon, Kodak, Rollei, SMaL, Raspberry Pi, Nokia, Redcine, the remaining CIFF/RIFF routes, and headerless and custom cameras need native dispatch and decoders. Missing formats require positive captures or generated fixtures and reconciliation against the archive's load and thumbnail assignments.
- **Full metadata and `libraw_data_t`.** The decoder parsers currently read the fields needed for the qualified paths. Exact field parity requires recursive TIFF/EXIF dispatch, every vendor maker note, time semantics, calibration structures and pointer-backed payloads. CR3 still needs CameraInfo, lens normalization, AF data and broader ColorData coverage. X3F still needs CAMF, metadata and matrix parity, and positive fixtures for the other sensor and preview layouts.
- **Public API and processing.** Lifecycle, callback, progress, warning, thumbnail and error parity require a unified state object covering every raw buffer representation. `dcraw_process` then requires exact gates for black-level handling, exposure, interpolation, color and profile conversion, and output images and writers. Nikon and Minolta currently have sensor gates. CR3 and X3F also have scoped raw2image and preview gates.
- **Pipeline and performance.** Full bridge-free application routing still depends on a native image record, EXIF inputs and the WP5 integration. Positive X3F pipeline input also needs a three-channel sensor contract and a positive loader reference. Single-worker Nikon sRAW and previously measured CR3 performance remain open. The measured unpack paths run on the CPU. Whole-pipeline speed and GPU parity still require the applicable darktable OpenCL comparison and GPU twins.

## Proposed STATUS row

| RAW decoding — LibRaw 0.22.0, full port in progress | Native CR3 RAW input matches darktable on 12 files. Nikon NEF/NRW and Minolta MRW sensor output matches LibRaw on all 13 Nikon and Minolta corpus files. Ten DNG sensor cases and the two Sigma X3F sensor, raw2image and preview cases also match. | Pending | At eight workers, Nikon D810 and D4S sRAW unpack medians are 17.45 ms and 6.83 ms in Rust. The fastest matching archive medians across the measured settings are 70 ms and 31 ms. [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port reproduces darktable's CR3 RAW input on a 12-file corpus. It also reproduces LibRaw's sensor output on ten Nikon NEF/NRW files, three Minolta MRWs and ten integer CFA DNGs. The Sigma DP1 and DP0 Quattro match the X3F-enabled LibRaw build for sensor pixels, raw2image output and previews. Decoder coverage, metadata and the processing API are still in progress.
