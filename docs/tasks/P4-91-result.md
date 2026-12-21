# P4-91 part 10 result

## Completed

- The SMaL v9 hole fixture now has a deterministic gate. It compares all 4,596 defined samples against both shipped archives and requires zero in Rust at each of the 12 unwritten samples. The projection is keyed to the fixture SHA-256. All other sensor fixtures retain full-byte comparison. The [LibRaw dossier](../ports/libraw.md) records the write footprint and proof that the reconstruction reads defined neighbours.
- The standard metadata projection checks EXIF colour space and all parsed GPS fields. The shared reader covers classic TIFF and the Olympus header variants, with Minolta TTW and Canon CR3 CMT2/CMT4 entry points. It reuses the CR3 GPS reader and covers both Interoperability overrides.
- The processing port adds ordinary Bayer pre-interpolation, bilinear, PPG, green matching, the per-sample scale loop, chroma median passes, Fuji rotation and aspect stretch. The stage probe compares dimensions, colour count, CFA, mix-green state and every four-channel sample. The scale probe supplies resolved gains and tests zero, per-channel and repeating black levels.
- The uncompressed float DNG loader retains f32 storage for 16-, 24- and 32-bit input. It handles both byte orders, strips, partial-edge tiles and one-, three- and four-channel rasters. The float projection disables the archive's default float-to-integer conversion and compares 860,816 raster bytes and six maximum values per configuration.

## Verification

Both archive SHA-256 values matched the dossier. Sensor and metadata corpus runs checked each input against its manifest before decoding and rehashed it after the last reader exited. Every comparison below used exact bytes at 1 and 8 workers. The separately built X3F-enabled archive served as the X3F reference.

- SMaL v9 holes passed **10/10** consecutive runs. Three projection checks also confirmed that changed archive bytes at an unwritten sample are accepted, nonzero native bytes there are rejected, and a changed defined sample remains detectable.
- Processing passed **21/21** cases on each of three runs. The cases include two PPG phases, three bilinear layouts, standalone pre-interpolation, half-size, one and two median passes, three stretch cases, three Fuji rotation cases, three scale loop cases and three green matching cases.
- Float DNG passed **6/6** on each of three runs against both archives. The same fixtures passed **6/6** for the EXIF colour-space and parsed GPS projection, including the below-sea-level altitude reference, rational coordinates and GPS time.
- The exploratory metadata corpus sweep matched **59/64** for that projection. It included 12 CR3, 10 DNG, 10 NEF/NRW, seven PEF, five ORF, three MRW, six supported ARW and six Canon CR2/CRW inputs. Four CRW files failed the TIFF entry point. Sony ILCE-7M5 returned the shipped archive's unsupported open result and supplied no metadata for comparison.
- Existing gates matched **69/69** combined sensor files, **7/7** ARW cases including the signed unsupported result, **3/3** MRW, **10/10** integer DNG, **12/12** CR3 import and **2/2** X3F. The combined generated sensor suite matched **29/29**, including the SMaL hole fixture. Six additional CINE and Sinar frame or shot selections also matched.
- Format checking, offline Clippy with warnings denied, the offline release example build and all **five** Rust unit tests passed. No command reached 600 seconds. No build path returned Access denied. An optional PowerShell Get-Volume query was denied by the Windows MSFT_Volume provider and was unrelated to the builds.

### Replay

Run from the worktree root. The archive build script scopes GCC's temporary directory to the ignored workspace target. All reference executables and generated fixtures land there.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$w = "$p/target/p491"
$g = "$p/oracle/compare_corpus.py"
$e = "$p/target/release/examples"
$sensor = "$e/sensor.exe"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"
& $py -B "$p/oracle/make_vintage_layouts.py"
& $py -B "$p/oracle/make_float_dng.py"
& $py -B "$p/oracle/make_legacy_layouts.py"
& $py -B "$p/oracle/make_nikon_layouts.py"

foreach ($i in 1..10) {
    & $py -B $g sensor part9-smal-holes --extension .raw --corpus "$w/synthetic" --native $sensor
    if ($LASTEXITCODE) { throw "SMaL v9 gate failed on run $i" }
    Copy-Item "$w/sensor-native-shot0-synthetic-raw/report.json" "$w/pass10-smal-$i.json"
}
foreach ($i in 1..3) {
    & $py -B "$p/oracle/compare_process_stages.py"
    if ($LASTEXITCODE) { throw "Processing gate failed on run $i" }
    Copy-Item "$w/process-stages/report.json" "$w/pass10-processing-$i.json"
    & $py -B $g dng-float part10-float-dng --corpus "$w/synthetic" --native "$e/dng_float.exe"
    if ($LASTEXITCODE) { throw "Float DNG gate failed on run $i" }
    Copy-Item "$w/dng-float-native-shot0-synthetic/report.json" "$w/pass10-float-$i.json"
}
& $py -B $g tiff-metadata part10-float-dng --corpus "$w/synthetic" --native "$e/tiff_metadata.exe"
# Exploratory corpus sweep, with five failures recorded above.
& $py -B $g tiff-metadata rawspeed/dng rawspeed/nikon rawspeed/sony rawspeed/canon rawspeed/pentax rawspeed/olympus libraw/cr3 --native "$e/tiff_metadata.exe"

& $py -B $g sensor part8-layouts nikon-layouts part9-layouts part9-smal-holes --corpus "$w/synthetic" --native $sensor
& $py -B $g sensor part9-layouts --extension .cine --shot-select 1 --corpus "$w/synthetic" --native $sensor
foreach ($shot in 1..4) {
    & $py -B $g sensor part9-layouts --extension .sti --shot-select $shot --corpus "$w/synthetic" --native $sensor
}
& $py -B $g sensor rawspeed/canon rawspeed/samsung-phaseone rawspeed/other hasselblad rawspeed/nikon rawspeed/fujifilm rawspeed/panasonic rawspeed/olympus rawspeed/pentax --native $sensor
& $py -B $g sensor rawspeed/sony --extension .arw --expect-sensor-open-unsupported 'Sony_-_ILCE-7M5_-_14bit_(3_2).ARW' --native $sensor
& $py -B $g sensor rawspeed/sony --extension .mrw --native $sensor
& $py -B $g dng-sensor rawspeed/dng --native "$e/dng_sensor.exe"
& $py -B $g cr3-import libraw/cr3 --native "$e/cr3_import.exe"
# Build the separate reference with build-archive.ps1 -X3f if it is absent.
& $py -B $g x3f-pixels libraw/x3f --x3f-oracle --native "$e/x3f_pixels.exe"
```

## Speed

Median in-memory times in milliseconds. The processing and float DNG rows use three runs each. SMaL uses ten. The timings exclude file reads, dump writes and hashing. The small processing fixtures measure individual stages at microbenchmark scale, and the PPG archive timing includes OpenMP dispatch. Rust currently runs these stages and float DNG unpack serially at each worker setting. Several cases miss the faster archive, particularly the zero-black and channel-black scale loops. Whole-pipeline CPU and OpenCL speed remain unqualified.

| Case | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| SMaL v9 holes unpack | 0.247 | 0.249 | 0.289 | 0.251 | 0.239 | 0.245 |
| 16-bit CFA little-endian strips unpack | 0.082 | 0.081 | 0.087 | 0.083 | 0.086 | 0.098 |
| 24-bit CFA little-endian tiles unpack | 0.098 | 0.132 | 0.153 | 0.098 | 0.098 | 0.070 |
| 24-bit CFA big-endian strips unpack | 0.095 | 0.135 | 0.086 | 0.103 | 0.075 | 0.073 |
| 32-bit RGB big-endian tiles unpack | 0.274 | 0.422 | 0.210 | 0.446 | 0.141 | 0.238 |
| 16-bit RGBG big-endian tiles unpack | 0.551 | 0.325 | 0.311 | 0.486 | 0.404 | 0.256 |
| 32-bit CFA little-endian strips unpack | 0.061 | 0.062 | 0.080 | 0.082 | 0.084 | 0.083 |
| Pre-interpolate and three-colour bilinear | 0.097 | 0.097 | 0.101 | 0.163 | 0.108 | 0.094 |
| Pre-interpolate and four-colour bilinear | 0.111 | 0.195 | 0.201 | 0.112 | 0.186 | 0.137 |
| Pre-interpolate and PPG phase one | 0.152 | 1.297 | 0.169 | 1.303 | 0.239 | 0.159 |
| Pre-interpolate and PPG phase two | 0.160 | 0.995 | 0.149 | 1.065 | 0.146 | 0.248 |
| Median, two passes | 3.817 | 2.942 | 3.045 | 3.519 | 3.712 | 3.708 |
| Scale, zero black | 0.022 | 0.015 | 0.022 | 0.015 | 0.161 | 0.117 |
| Scale, per-channel black | 0.033 | 0.033 | 0.057 | 0.034 | 0.116 | 0.163 |
| Scale, repeating black | 0.185 | 0.181 | 0.181 | 0.385 | 0.139 | 0.139 |
| Green matching, phase one | 0.116 | 0.060 | 0.062 | 0.096 | 0.068 | 0.070 |
| Fuji rotation, three colours | 0.104 | 0.067 | 0.081 | 0.065 | 0.078 | 0.091 |
| Horizontal stretch | 0.168 | 0.128 | 0.091 | 0.118 | 0.121 | 0.118 |

## Remaining work

- **Full public metadata and maker notes.** The full archive dump still needs an equivalent native record at open, unpack, raw2image and thumbnail. A shared state object must carry values produced by vendor parsers, lifecycle flags and pointer-backed payloads across these operations. The EXIF colour-space and parsed GPS gate covers a small part of that state. Legacy packed GPS words, broader EXIF tags, CIFF, RAF and RW2 metadata routing, X3F and medium-format metadata, and complete vendor maker-note dispatch and normalization still need comparison. The failed CRW routes need CIFF or headerless identification before a useful metadata comparison. The shipped Sony compression 32766 route rejects at open.
- **dcraw_process and export.** The port lacks a native entry point that restores unpack state and wires stages together. It still needs raw2image_ex calibration and black adjustment, automatic and camera white balance, white-balance normalization, denoise, exposure, aberration correction, the remaining pre-interpolation branches, VNG, AHD, DCB, DHT, AAHD and X-Trans, highlight blend and recovery, RGB and ICC conversion, histogram and gamma, orientation, memory output and writers. Exact gates require intermediate probes from real unpacked input so these stages see LibRaw's geometry, calibration, options and channel state.
- **DNG dispatch and storage.** The default float-to-integer path needs the unpack snapshot's white level, scalar and patterned black values, and normalization state. Float Deflate requires byte predictor and compressed block decoding. Lossy JPEG and integer LinearRaw need native dispatch and sensor fixtures. The four-tile and single-tile float identification branches and real float corpus inputs still need qualification.
- **Legacy decoder variants.** The dossier still needs targeted payloads and probes for Kodak 262/RADC, DC-series, old KDC and 65000 RGB/YCbCr, QuickTake, Mamiya and multi-shot Hasselblad, multi-plane Leaf, Fujifilm Bayer/SuperCCD, Sony SRF/SR2/ARQ/4:2:0, Nikon legacy and Coolscan, Minolta RD175, older Canon, Pentax multi-shot and extended CR3/X3F. Nokia partial groups, CINE rejections and setup, Rollei metadata and previews, Imacon 7262-wide cases, Phase One word calibration and Sinar cropped composites need fixtures for their specific geometry and tables. Headerless and custom-camera routes need controlled file sizes and camera definitions. RIFF needs a metadata or signed-status fixture because its timestamp parser does not select a sensor loader.
- **Conditional references.** The shipped archives expose a rejection stub for Nikon high efficiency and omit the optional Raspberry Pi RAW8/12/14/16 routes. Positive comparisons need feature-specific references where the implementation is available.
- **Performance and GPU.** The new fixtures measure CPU stage timings. Production-size exact stage inputs and a complete native processing route are required before comparing darktable CPU and OpenCL end to end. There are no GPU twins for the new stages to compare against the CPU bound.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | CR3 import matches on 12 files. X3F sensor, raw2image and preview match on two Sigma files. Sensor gates cover qualified camera families, integer CFA DNG and six uncompressed float DNG layouts. The SMaL v9 gate compares defined samples and checks zero initialization. Twenty-one isolated processing cases match at 1 and 8 workers. Full metadata and processing remain in progress. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port matches darktable's CR3 RAW import on 12 files and the X3F-enabled LibRaw reference for sensor pixels, raw2image and previews on two Sigma files. Sensor comparisons also cover the qualified camera RAW families, integer CFA DNG and six uncompressed float DNG layouts. Isolated parity checks cover Bayer pre-interpolation, bilinear and PPG interpolation, green matching, colour scaling with resolved gains, median filtering, Fuji rotation and aspect stretch. Complete maker-note metadata, remaining decoder variants and the full processing API are in progress.
