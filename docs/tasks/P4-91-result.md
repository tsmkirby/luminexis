# P4-91 part 7 result

## Completed

The default-shot Rust sensor gate covers 39 additional RawSpeed corpus files. Both shipped LibRaw archives and the Rust probes agree at 1 and 8 workers. The gate compares the decoder name, raw dimensions, sample representation and every sensor byte. It also compares the signed open status for the Sony ILCE-7M5.

- **Sony ARW, 7/7.** Exact sensor output for six files covering ARW1, ARW2, unpacked words, tiled four-component lossless JPEG and tiled YCbCr. The ILCE-7M5 uses compression 32766 and returns `-2` at open. The YCbCr conversion follows the shipped object's green arithmetic. The Hasselblad Lunar uses the Sony ARW2 decoder.
- **Fujifilm RAF, 10/10.** Exact sensor output for six packed or word-aligned files and four X-Trans compressed files. The compressed set covers two lossless and two lossy files and includes both six-row reconstruction and per-block quantizer updates.
- **Panasonic RW2 and Leica RWL, 10/10.** Exact sensor output for six older predictor files and four C8 files, including both DC-S5M2 precision variants and both DC-S1RM2 firmware variants.
- **Olympus and OM System ORF, 5/5.** Exact sensor output for the TG-7 and Stylus 1/1s predictor streams, the E-10 word raster, the E-M5 Mark II high-resolution control-byte raster and the C5060WZ interlaced raster.
- **Pentax PEF, 7/7.** Exact sensor output for four 12- and 14-bit Huffman files and three packed PEFs, including the Samsung GX-1L.
- **Canon reference.** Both archives match each other on the full projection for all ten files in the Canon manifest, including successful open and unpack. Native Canon CR2 and CRW comparisons remain pending.

The Rust worker setting distributes Sony ARW2 rows, tiled Sony JPEG bands, Fuji compressed strips and Panasonic C8 stripes. Each format's other qualified paths use serial decoding. The C8 corpus files each contain two stripes. The native implementations live in `lx-libraw`, and the reference code runs in standalone oracle executables.

## Verification

The Rust release example and shipped archive probes ran from the worktree. The `sensor` comparator verifies each source SHA-256 before decode and again after the last reader exits. It applies byte comparisons with zero tolerance. The shipped archive SHA-256 values match the [dossier](../ports/libraw.md). All five existing Rust unit tests, format checks, offline Clippy with warnings denied and the offline release example build passed. No command reached the 600-second limit or returned Access denied.

Three consecutive qualification runs matched all **39/39** new inputs at both worker settings. Each worker setting covered **1,467,534,736 sensor bytes** and one signed open rejection. The regression gates matched **10/10 Nikon NEF/NRW**, **3/3 Minolta MRW**, **8/8 synthetic Nikon layouts**, **10/10 DNG sensor**, and **12/12 CR3 import** against both shipped archives. The **2/2 X3F** sensor, raw2image and preview gate matched the separately enabled archive. Each regression gate ran at both worker settings.

Replay from the worktree root. The fixture generator and probes write under the crate's ignored target directory.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$gate = "$p/oracle/compare_corpus.py"
$work = "$p/target/p491"
$examples = "$p/target/release/examples"
$sensor = "$examples/sensor.exe"
$rejection = 'Sony_-_ILCE-7M5_-_14bit_(3_2).ARW'

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"

foreach ($run in 1..3) {
    & $py -B $gate sensor rawspeed/sony --extension .arw --expect-sensor-open-unsupported $rejection --native $sensor
    if ($LASTEXITCODE) { throw "Sony gate failed on run $run" }
    Copy-Item "$work/sensor-native-shot0-arw/report.json" "$work/pass7-sony-$run.json"
    foreach ($family in 'fujifilm', 'panasonic', 'olympus', 'pentax') {
        & $py -B $gate sensor "rawspeed/$family" --native $sensor
        if ($LASTEXITCODE) { throw "$family gate failed on run $run" }
        Copy-Item "$work/sensor-native-shot0/report.json" "$work/pass7-$family-$run.json"
    }
}

& $py -B $gate sensor rawspeed/nikon --native $sensor
& $py -B $gate sensor rawspeed/sony --extension .mrw --native $sensor
& $py -B "$p/oracle/make_nikon_layouts.py"
& $py -B $gate sensor nikon-layouts --corpus "$work/synthetic" --native $sensor
& $py -B $gate dng-sensor rawspeed/dng --native "$examples/dng_sensor.exe"
& $py -B $gate cr3-import libraw/cr3 --native "$examples/cr3_import.exe"
# The X3F gate uses the separately built X3F-enabled archive probe.
# Build it first with build-archive.ps1 -X3f if it is absent.
& $py -B $gate x3f-pixels libraw/x3f --x3f-oracle --native "$examples/x3f_pixels.exe"
& $py -B $gate full rawspeed/canon --oracle-only
```

## Speed

Median in-memory unpack time in milliseconds over three runs per input. The timer excludes source reads, dump writes and hashing. The signed Sony rejection has no unpack time. Rust meets or beats the faster archive at the same worker setting for **36/38** positive inputs at one worker and **37/38** at eight workers. These are CPU unpack measurements.

**Slower at 1 worker.** Sony ILME-FX2 4 3 (155.21 ms vs. 121.00 ms), Sony ZV-E10M2 12bit (4 3) (249.09 ms vs. 244.00 ms).

**Slower at 8 workers.** OLYMPUS STYLUS1 1s 16bit (4 3) (196.32 ms vs. 187.00 ms).

| Input | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| Sony ILME-FX2 4 3 | 121.00 | 122.00 | 124.00 | 122.00 | 155.21 | 39.03 |
| Sony ZV-E10M2 12bit (4 3) | 244.00 | 305.00 | 256.00 | 304.00 | 249.09 | 58.67 |
| Hasselblad Lunar 12bit (3 2) | 65.00 | 67.00 | 66.00 | 71.00 | 58.04 | 17.61 |
| Sony ILCE-7S 14bit 14bit compressed (3 2) | 19.00 | 16.00 | 16.00 | 16.00 | 12.86 | 4.96 |
| Sony ILCE-7RM3 12bit 12bit uncompressed (3 2) | 39.00 | 39.00 | 42.00 | 42.00 | 15.30 | 14.39 |
| Sony DSLR-A200 12bit 12bit compressed (3 2) | 143.00 | 160.00 | 133.00 | 126.00 | 78.66 | 74.72 |
| Fujifilm X-T30 III 14bit uncompressed (3 2) | 27.00 | 27.00 | 25.00 | 24.00 | 9.92 | 11.67 |
| Fujifilm X-T30 III 14bit compressed (3 2) | 957.00 | 232.00 | 907.00 | 236.00 | 699.88 | 144.68 |
| Fujifilm X-E5 14bit lossless compressed (3 2) | 1243.00 | 276.00 | 1247.00 | 294.00 | 984.28 | 238.88 |
| Fujifilm X30 12bit 12bit uncompressed (4 3) | 34.00 | 31.00 | 29.00 | 29.00 | 5.75 | 6.01 |
| Fujifilm X100T 14bit 14bit uncompressed (3 2) | 15.00 | 15.00 | 15.00 | 14.00 | 5.85 | 5.31 |
| Fujifilm FinePix X100 12bit 12bit uncompressed (3 2) | 29.00 | 32.00 | 30.00 | 31.00 | 7.05 | 6.07 |
| Fujifilm FinePix S5000 4 3 | 3.00 | 3.00 | 3.00 | 3.00 | 1.24 | 0.99 |
| Fujifilm FinePix S2Pro 3 2 | 7.00 | 8.00 | 7.00 | 8.00 | 2.28 | 2.37 |
| Fujifilm X-T4 14bit 14bit lossless compressed (3 2) | 862.00 | 221.00 | 865.00 | 216.00 | 706.33 | 147.01 |
| Fujifilm X-S10 14bit 14bit compressed (3 2) | 863.00 | 241.00 | 925.00 | 221.00 | 699.33 | 150.24 |
| Panasonic DC-S5M2 14bit (3 2) | 213.00 | 118.00 | 221.00 | 114.00 | 141.66 | 91.25 |
| Panasonic DC-S5M2 12bit (3 2) | 233.00 | 114.00 | 211.00 | 110.00 | 137.74 | 82.47 |
| Panasonic DC-S1RM2 2.00 | 393.00 | 202.00 | 394.00 | 253.00 | 303.84 | 184.34 |
| Leica V-Lux 4 RWL (4 3) | 56.00 | 57.00 | 58.00 | 56.00 | 35.92 | 28.17 |
| Leica D-LUX 4 3 2 | 55.00 | 49.00 | 52.00 | 73.00 | 22.32 | 23.56 |
| Leica D-LUX 5 1 1 | 37.00 | 36.00 | 34.00 | 35.00 | 19.91 | 19.11 |
| Leica D-LUX 5 4 3 | 50.00 | 51.00 | 44.00 | 45.00 | 23.48 | 26.48 |
| Panasonic DMC-LX7 16 9 | 10.00 | 10.00 | 9.00 | 10.00 | 4.99 | 5.84 |
| Panasonic DC-S1RM2 2.71 | 407.00 | 207.00 | 381.00 | 205.00 | 258.72 | 153.28 |
| Leica D-LUX 5 16 9 | 43.00 | 41.00 | 45.00 | 40.00 | 20.00 | 20.65 |
| OM System TG-7 16bit (4 3) | 252.00 | 262.00 | 258.00 | 251.00 | 212.95 | 193.54 |
| Olympus E-10 16bit (4 3) | 4.00 | 4.00 | 5.00 | 4.00 | 1.32 | 1.33 |
| Olympus E-M5 Mark II 16bit 16bit high-res (4 3) | 189.00 | 186.00 | 176.00 | 185.00 | 35.13 | 70.31 |
| OLYMPUS STYLUS1 1s 16bit (4 3) | 248.00 | 206.00 | 195.00 | 187.00 | 188.82 | 196.32 |
| Olympus C5060WZ 12bit (4 3) | 15.00 | 15.00 | 15.00 | 15.00 | 4.82 | 4.89 |
| Pentax K-r 12bit compressed (3 2) | 144.00 | 138.00 | 131.00 | 139.00 | 77.51 | 75.02 |
| Samsung GX-1L 12bit (3 2) | 16.00 | 17.00 | 15.00 | 16.00 | 3.02 | 3.60 |
| Pentax ist DS 12bit 12bit uncompressed (3 2) | 17.00 | 16.00 | 16.00 | 16.00 | 3.03 | 2.96 |
| Pentax K-5 II s 14bit (3 2) | 192.00 | 192.00 | 183.00 | 181.00 | 103.58 | 105.92 |
| Pentax K10D 12bit 12bit compressed (3 2) | 118.00 | 114.00 | 109.00 | 119.00 | 65.06 | 69.45 |
| Pentax 645D 14bit 14bit compressed (4 3) | 549.00 | 544.00 | 546.00 | 538.00 | 273.58 | 270.87 |
| Pentax ist DL 12bit (3 2) | 16.00 | 17.00 | 16.00 | 16.00 | 2.98 | 2.99 |

## Remaining work

- **Sony SR2 and SRF.** The local manifest has no SR2 or SRF. Legacy DSC-F828/V3 and the DSLR-A100 TIFF special case need positive fixtures and native routes. Sony ARQ, 4:2:0 YCbCr, alternate ARW2 flags and additional packed variants need dedicated gates. Compression 32766 needs a positive reference before a support claim is possible.
- **Fujifilm RAF.** The corpus has compressed X-Trans files. Compressed Bayer needs the separate six-pass schedule and the Bayer phase source. Alternate shots, SuperCCD dual-readout handling and F700/S20/DBP routes need native dispatch and fixtures. Packed 14-bit and the alternate packed 12-bit word layout need positive fixtures.
- **Panasonic RW2 and Leica RWL.** The corpus exercises C4 and C8. C5, C6, C7, word fallback and C8 nonzero residual shifts need positive fixtures. Extended C8 stripe validation and malformed-file status parity still need signed-status comparisons.
- **Olympus and OM System ORF.** The corpus qualifies the two predictive configurations observed, the E-10 raster and the two packed layouts. Model-specific packed flags, additional precision and control-byte error behavior need positive and malformed-input fixtures.
- **Pentax PEF.** The *ist D word route, additional Rice/Huffman note layouts and pixel-shift/multishot paths need fixtures and native dispatch coverage.
- **Canon CR2 and CRW.** The corpus includes lossless CR2, sRAW/mRAW, CIFF CRW, CHDK headerless dumps and a CHDK DNG stored with a CR2 extension. The next native gate depends on Canon slice reassembly and sRAW conversion, CIFF directories and Huffman tables, and the file-size-indexed PowerShot tables. The archive-only evidence establishes positive reference statuses for each.
- **Samsung SRW.** The NX and EX corpus files need TIFF tags 0xa1xx and the three Samsung compression routes. The GX-1L PEF follows the already compared Pentax path.
- **Phase One IIQ and Leaf MOS.** The supplied IIQ L, S and Sv2 files require the Phase One directory, independent compressed strip variants and calibration tables. The Aptus MOS needs its packet parser and Leaf HDR route.
- **Hasselblad 3FR and FFF.** The H3D 3FR needs the Hasselblad JPEG decoder and sensor-specific scaling. FFF needs a fixture for its separate identification and calibration path.
- **Kodak and Epson.** The DCR and KDC corpus files require the Kodak 65000/KDC offset and linearization paths. The Epson R-D1 ERF needs a vendor dispatch and packed raster gate.
- **Mamiya and Sinar.** Mamiya/Imacon need positive captures for their file headers and calibration rules. The Sinar STI in the corpus needs the multishot container, planar copy and shot-selection behavior.
- **Other formats.** Reconcile the remaining loader and thumbnail assignments against the dossier, including Rollei, SMaL, Raspberry Pi, Nokia, Redcine, headerless and custom cameras. Positive fixtures are needed for the routes absent from the corpus.
- **Earlier families.** Nikon's legacy E-series, Coolscan and alternate sRAW routes need fixtures. The bundled Nikon high-efficiency decoder returns unsupported and still needs a signed-status test. DNG float, Deflate, lossy JPEG, multisample and LinearRaw paths need native loaders or dedicated fixtures. CR3 and X3F still have branch and malformed-input coverage gaps in the dossier.
- **Full metadata and `libraw_data_t`.** The full oracle projection is available. Native comparison still depends on a unified state object with recursive TIFF/EXIF dispatch, vendor maker notes, calibration, timestamps, pointer-backed payloads and complete signed lifecycle and thumbnail state. CR3 CameraInfo and AF, X3F CAMF, and the new sensor-only families remain open.
- **CPU unpack speed.** Sony FX2 YCbCr and ZV-E10M2 lossless JPEG need faster single-worker entropy and reconstruction. Olympus Stylus 1/1s still trails the fastest eight-worker archive median. Its predictive stream carries adaptive context across rows, so the row-parallel strategy used by the independent Sony and Fuji blocks does not apply.
- **`dcraw_process`.** End-to-end parity depends on the shared state above plus black correction, exposure, demosaicing, color/profile conversion, memory output and writers. The applicable darktable OpenCL path and any GPU twins still need whole-pipeline parity and performance measurements.

## Proposed STATUS row

| RAW decoding — LibRaw 0.22.0, full port in progress | The five newly qualified families match the shipped archives on 38 full sensor rasters and one unsupported ARW at 1 and 8 workers. The earlier CR3, X3F, DNG, Nikon and MRW gates also pass. | Pending | Rust meets or beats the faster archive at eight workers on 37/38 new sensor inputs. [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port reproduces darktable's CR3 RAW input across 12 files. Its sensor output also matches LibRaw on the qualified Sony ARW, Fujifilm RAF, Panasonic RW2 and Leica RWL, Olympus and OM System ORF, Pentax PEF, Nikon NEF/NRW, Minolta MRW and integer CFA DNG corpus files. The two tested Sigma Quattro files match the X3F-enabled LibRaw build for sensor pixels, raw2image output and previews. Additional decoder families, full metadata and the processing API are in progress.
