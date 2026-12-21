# P4-91 part 8 result

## Completed

The native default-shot sensor gate matched both shipped LibRaw archives on **27/27 corpus files and 4/4 generated fixtures at 1 and 8 workers**. The gate compares the decoder name, raw dimensions, sample representation and every sensor byte.

- **Canon CR2 and CRW, 10/10.** Sliced 14-bit lossless JPEG, 4:2:2 and 4:2:0 sRAW/mRAW with Canon maker-note coefficients and integer RGB conversion, CIFF CRW with a separate low-bit plane, three headerless CHDK rasters and two CHDK DNG containers with Canon extensions.
- **Samsung SRW, 4/4 photos and 2/2 fixtures.** The NX1 and both NX500 compression settings use the adaptive decoder. The EX1 uses the little-endian word raster. The generated inputs qualify the older strip and byte-Huffman loaders.
- **Phase One and Leaf IIQ, 5/5.** The P40+, IQ180, P20+ and both Leaf Credo 40 captures match on the variable-length and Sv2 streams. The native worker setting distributes independent IIQ rows.
- **Leaf MOS, 1/1 photo and 1/1 fixture.** The Aptus 22 uses lossless JPEG after TIFF and packet identification. The generated MOS exercises multiple word tiles and the Leaf HDR loader.
- **Hasselblad 3FR, 2/2.** The H3D uses Hasselblad's paired difference decoder. The X2D 100C uses a 11904 × 8842 word raster.
- **Kodak, 3/3.** The Z981 and P712 KDC files use private TIFF dimensions and offsets. The DCS760C DCR uses the Kodak 65000 block decoder.
- **Epson ERF, 1/1.** The R-D1 uses ten 12-bit samples per group followed by a control byte.
- **Sinar, 1/1 photo and 1/1 fixture.** The eVolution 75 STI uses the single-plane TIFF word loader. The generated PWAD input exercises Sinar IA directory dispatch.

These paths live in the native `lx-libraw` crate and its sensor probe. The gate runs the shipped archives through standalone executables.

## Verification

Three consecutive runs matched all 27 corpus photos, comparing **1,251,094,016 sensor bytes per worker setting per run**. The four branch fixtures compared another **2,457,600 bytes per worker setting**. Both archive hashes matched the [dossier](../ports/libraw.md). The comparator verified each input against its manifest SHA-256 before decode and rehashed it after the last reader exited. CPU comparisons use zero tolerance. No command reached 600 seconds or returned Access denied.

The regression gates matched 10/10 Nikon NEF/NRW, 3/3 Minolta MRW, 7/7 Sony ARW cases including the signed unsupported status, 10/10 Fujifilm RAF, 10/10 Panasonic RW2/Leica RWL, 5/5 Olympus ORF, 7/7 Pentax PEF, 8/8 generated Nikon layouts, 10/10 DNG sensor, 12/12 CR3 import and 2/2 X3F sensor/raw2image/preview against the X3F-enabled reference. Each ran at 1 and 8 workers. Five Rust unit tests, format checking, offline Clippy with warnings denied, and the offline release example build passed.

Replay from the worktree root. Reports and generated binary fixtures go under the ignored `target` directory.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$gate = "$p/oracle/compare_corpus.py"
$work = "$p/target/p491"
$examples = "$p/target/release/examples"
$sensor = "$examples/sensor.exe"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"

foreach ($run in 1..3) {
    & $py -B $gate sensor rawspeed/canon rawspeed/samsung-phaseone rawspeed/other hasselblad --native $sensor
    if ($LASTEXITCODE) { throw "Corpus gate failed on run $run" }
    Copy-Item "$work/sensor-native-shot0/report.json" "$work/pass8-corpus-$run.json"
}

& $py -B "$p/oracle/make_legacy_layouts.py"
& $py -B $gate sensor part8-layouts --corpus "$work/synthetic" --native $sensor
& $py -B "$p/oracle/make_nikon_layouts.py"
& $py -B $gate sensor nikon-layouts --corpus "$work/synthetic" --native $sensor
& $py -B $gate dng-sensor rawspeed/dng --native "$examples/dng_sensor.exe"
& $py -B $gate cr3-import libraw/cr3 --native "$examples/cr3_import.exe"
# Use build-archive.ps1 -X3f if the separate X3F probe is absent.
& $py -B $gate x3f-pixels libraw/x3f --x3f-oracle --native "$examples/x3f_pixels.exe"
$rejection = 'Sony_-_ILCE-7M5_-_14bit_(3_2).ARW'
& $py -B $gate sensor rawspeed/sony --extension .arw --expect-sensor-open-unsupported $rejection --native $sensor
& $py -B $gate sensor rawspeed/sony --extension .mrw --native $sensor
& $py -B $gate sensor rawspeed/nikon rawspeed/fujifilm rawspeed/panasonic rawspeed/olympus rawspeed/pentax --native $sensor
```

## Speed

Median in-memory unpack time in milliseconds over three runs. The timer excludes reads, dump writes and hashing. Rust meets or beats the faster archive at the same worker setting on **23/27** inputs at 1 worker and **24/27** at 8. These are CPU sensor-unpack measurements. The end-to-end darktable/OpenCL performance requirement remains open.

| Input | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| Canon PowerShot A610 CHDK DNG | 26.00 | 24.00 | 47.00 | 34.00 | 6.50 | 6.46 |
| Canon PowerShot SX220 HS | 34.00 | 34.00 | 38.00 | 48.00 | 17.27 | 19.30 |
| Canon PowerShot ELPH 180 | 66.00 | 62.00 | 59.00 | 64.00 | 18.31 | 22.60 |
| Canon EOS 5D Mark III mRAW | 376.00 | 359.00 | 357.00 | 344.00 | 229.19 | 237.25 |
| Canon EOS 6D sRAW | 217.00 | 234.00 | 227.00 | 233.00 | 165.86 | 164.38 |
| Canon EOS 6D RAW | 323.00 | 346.00 | 349.00 | 334.00 | 193.72 | 199.48 |
| Canon PowerShot S2 IS CHDK DNG | 31.00 | 28.00 | 32.00 | 27.00 | 6.82 | 8.56 |
| Canon EOS D30 CIFF | 59.00 | 51.00 | 61.00 | 55.00 | 28.17 | 36.96 |
| Canon EOS 50D mRAW | 260.00 | 242.00 | 275.00 | 265.00 | 206.76 | 186.69 |
| Canon PowerShot A640 | 24.00 | 25.00 | 23.00 | 25.00 | 8.14 | 8.22 |
| Phase One P40+ IIQ S | 65.00 | 64.00 | 72.00 | 81.00 | 55.21 | 9.34 |
| Phase One IQ180 IIQ Sv2 | 83.00 | 75.00 | 80.00 | 79.00 | 75.35 | 14.24 |
| Phase One P20+ IIQ L | 125.00 | 131.00 | 127.00 | 101.00 | 77.25 | 13.96 |
| Samsung NX1 14-bit | 238.00 | 244.00 | 264.00 | 270.00 | 225.39 | 232.22 |
| Leaf Credo 40 IIQ L | 215.00 | 214.00 | 198.00 | 190.00 | 162.75 | 30.95 |
| Samsung EX1 | 10.00 | 10.00 | 11.00 | 9.00 | 4.06 | 4.05 |
| Leaf Aptus 22 MOS | 298.00 | 289.00 | 304.00 | 268.00 | 200.61 | 185.37 |
| Samsung NX500 normal | 253.00 | 261.00 | 251.00 | 250.00 | 203.92 | 217.03 |
| Leaf Credo 40 IIQ Sv2 | 113.00 | 111.00 | 99.00 | 102.00 | 116.14 | 22.45 |
| Samsung NX500 lossless | 264.00 | 236.00 | 254.00 | 252.00 | 247.23 | 224.76 |
| Sinar eVolution 75 STI | 45.00 | 44.00 | 41.00 | 42.00 | 11.65 | 12.51 |
| Kodak Z981 KDC | 39.00 | 37.00 | 36.00 | 36.00 | 7.49 | 8.84 |
| Hasselblad H3D 3FR | 370.00 | 420.00 | 446.00 | 463.00 | 441.28 | 436.45 |
| Epson R-D1 ERF | 21.00 | 19.00 | 29.00 | 23.00 | 4.96 | 4.04 |
| Kodak P712 KDC | 19.00 | 19.00 | 20.00 | 19.00 | 3.46 | 3.55 |
| Kodak DCS760C DCR | 22.00 | 25.00 | 24.00 | 22.00 | 36.20 | 37.64 |
| Hasselblad X2D 100C 3FR | 33.00 | 34.00 | 36.00 | 35.00 | 34.62 | 34.81 |

## Remaining work

- **Canon CR2 and CRW.** The 3984-wide lossless layout, older Canon 600 and PowerShot routes, the CIFF path without a low-bit plane, alternate sRAW crop and raw-parameter modes, and malformed-input statuses need targeted fixtures.
- **Samsung SRW and Epson ERF.** The archive-qualified older SRW layouts are generated. Real photos are needed to exercise additional TIFF tag order, model overrides and variants. Additional R-D1-family captures and invalid control-byte fixtures are needed for Epson branch and error-status coverage.
- **Phase One IIQ and Leaf MOS.** Format 0–2 word modes, additional variable-length variants, multi-plane MOS and alternate shot selection need fixtures. The Phase One black and calibration tables still need the `raw2image` black-subtraction and correction paths, with comparison of the corrected pixels and retained metadata buffers.
- **Hasselblad FFF, Mamiya and Imacon.** The local corpus has two 3FR files. FFF and Mamiya/Imacon need positive captures for the sensor and maker-note routes. Multi-shot Hasselblad needs its per-shot and combined color-buffer logic. Sensor-specific scale and bias settings need positive reference cases.
- **Kodak and Sinar.** Kodak 262, RADC, old KDC, DC-series, RGB/YCbCr 65000 and the standalone JPEG routes need fixtures and loader work. The Sinar corpus STI exercises the single-plane word path. A multi-shot capture is needed for the offset table, four-plane assembly and shot-select gate.
- **Other decoder assignments.** Rollei, SMaL, Raspberry Pi, Nokia, Redcine/CINE, RIFF and additional headerless or custom cameras still need representative positive inputs and native dispatch. Earlier families retain uncovered Nikon legacy/Coolscan/high-efficiency, Sony SR2/SRF/ARQ and 4:2:0, Fuji Bayer/SuperCCD, Panasonic C5–C7, Olympus packed variants, Pentax multishot, Minolta RD175, DNG float/Deflate/lossy/LinearRaw, and CR3/X3F branch cases. The [dossier](../ports/libraw.md) contains the source inventory.
- **Full `libraw_data_t` metadata.** The archive field projection is available. Native parity needs a unified lifecycle state, recursive TIFF/EXIF and vendor maker notes, crop and CFA state, calibration, timestamps, signed stage statuses, thumbnail lists and pointer-backed payloads. CR3 CameraInfo and AF, X3F CAMF and the sensor-only families still require native projection coverage.
- **Speed.** The single-worker Leaf Credo 40 Sv2 stream, both worker settings for the Hasselblad H3D and X2D 100C, and both settings for the Kodak DCS760C were slower in these medians. The slower paths exercise Sv2 residual reconstruction, H3D paired entropy decode, X2D word copying and the DCS760C block reader. Earlier Sony and Olympus speed gaps remain recorded in the part 7 logs.
- **`dcraw_process` and output.** Processing needs the unified state, post-unpack corrections, black correction, exposure, demosaicing, color and profile conversion, and the memory output and writer stages. CPU processing parity, any GPU twins and comparison against darktable's applicable OpenCL path remain pending.

## Proposed STATUS row

| RAW decoding — LibRaw 0.22.0, full port in progress | CR3 matches darktable on 12/12 imports. X3F sensor pixels, raw2image and previews match the enabled reference on 2/2. Default-shot sensor gates pass for DNG, Nikon, Minolta, Sony, Fujifilm, Panasonic/Leica, Olympus and Pentax. Canon CR2/CRW, Samsung SRW, Phase One and Leaf IIQ, Leaf MOS, Hasselblad 3FR, Kodak, Epson and Sinar match on 27 corpus files and four generated fixtures at 1 and 8 workers. Remaining decoders, full metadata and processing are in progress. | Pending | Rust meets or beats the faster archive on 24/27 new corpus files at 8 workers. [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port matches darktable's CR3 RAW import across 12 files and matches an X3F-enabled LibRaw build for sensor pixels, raw2image and previews on two Sigma Quattro files. Sensor output also matches LibRaw on the qualified integer CFA DNG, Nikon NEF/NRW, Minolta MRW, Sony ARW, Fujifilm RAF, Panasonic RW2 and Leica RWL, Olympus ORF, Pentax PEF, Canon CR2/CRW, Samsung SRW, Phase One and Leaf IIQ, Leaf MOS, Hasselblad 3FR, Kodak DCR/KDC, Epson ERF and Sinar STI files. Additional decoder variants, full metadata and the processing API are in progress.
