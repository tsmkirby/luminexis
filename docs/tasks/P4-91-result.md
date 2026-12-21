# P4-91 part 11 result

## Completed

- Added ordinary Bayer VNG and AHD, split-green averaging, highlight blend and recovery, and five-level wavelet denoise. AHD covers the source's overlapping tiles. VNG covers three- and four-colour Bayer. Wavelet processing preserves shrink addressing, the green balance step and the updated black and white levels.
- Added linear pixel conversion and 8,192-bin histograms for sRGB, Adobe RGB, Wide Gamut RGB, ProPhoto RGB, XYZ, ACES, DCI-P3 D65 and Rec. 2020, plus camera-space and monochrome bypass. The Rust reductions follow the shipped archive's floating-point operation order.
- Added native CR3 half-size and full-size AHD camera-space processing and the default full-size linear sRGB pixel path. The gate starts from the RAW file and compares the four-channel image, output dimensions, CFA, colour count and histogram after the corresponding `dcraw_process` call. Both camera-space configurations disable automatic scaling. The default path uses the unpack calibration, black-subtracted maximum and daylight gains.
- Extended Canon CRW handling to CIFF metadata and headerless files recognized by the Canon route. The CIFF projection compares artist, firmware, body serial, ISO, shutter, aperture, focal length, flash, Canon EV, shot order and common maker-note colour space. The standard EXIF colour space and parsed GPS are a separate projection.
- Added QuickTake 100 and Minolta RD175 sensor decoding. QuickTake 100 handles portrait header dimensions, both payload offsets, green and red/blue prediction, and the 10-bit output curve. The RD175 size-based route reconstructs its interleaved mosaic and handles the terminal row remapping.

## Verification

Both shipped archive SHA-256 values match the [dossier](../ports/libraw.md). The comparisons use bit-exact records from both archives and Rust at 1 and 8 workers. Corpus and generated RAW fixtures were hashed against their manifests before use and rehashed after the last reader exited. All new executables and generated data are under the ignored crate target directory. No command reached 600 seconds, and no build path returned Access denied.

- Processing stages matched **50/50**. The count includes 21 existing cases, plus two VNG, three AHD, four wavelet, one split-green, six highlight and thirteen linear conversion and bypass cases.
- The CR3 half-size, full-size camera-space AHD and default full-size sRGB pixel and histogram projections each matched **12/12**. The gates covered 57,844,088 half-size pixels and 231,353,475 pixels in each full-size configuration. The first default sRGB sweep matched 0/12 before the archive's reciprocal and float multiplication order was reproduced.
- The extended CIFF metadata projection matched **3/3** inputs, the corpus EOS D30 and two generated files with little-endian sRGB and big-endian Adobe RGB. The Canon standard projection matched **10/10**, including all five CRW inputs. The two generated CIFF files also matched the standard projection alongside all six float DNG metadata fixtures.
- QuickTake 100 matched **2/2** generated files, with 384,561 total exact sensor samples. Minolta RD175 matched **1/1** generated file, with 1,512,524 exact sensor samples. The projections include the decoder name and sensor dimensions.
- The exploratory standard-metadata sweep matched **63/64**. The Sony ILCE-7M5 archive open returned unsupported, so it supplied no metadata. All four CRWs that failed the prior sweep matched.
- Existing sensor comparisons matched **69/69** corpus files and **29/29** generated inputs, including the SMaL v9 holes case. CR3 import also matched **12/12**, including the full and half-size raw2image projections.
- Formatting, Clippy with warnings denied, all-target offline tests with **5/5** Rust unit tests, offline release examples and the separately linked archive probes passed.

### Replay

Run these commands from the worktree root.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$w = "$p/target/p491"
$g = "$p/oracle/compare_corpus.py"
$e = "$p/target/release/examples"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"
& $py -B "$p/oracle/make_vintage_layouts.py"
& $py -B "$p/oracle/compare_process_stages.py"
& $py -B $g cr3-process-half libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g cr3-process-ahd libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g cr3-process-srgb libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g ciff-metadata part11-ciff-metadata --corpus "$w/synthetic" --native "$e/tiff_metadata.exe"
& $py -B $g ciff-metadata rawspeed/canon --file 'Canon_-_EOS_D30_-_RAW_(3_2).CRW' --native "$e/tiff_metadata.exe"
& $py -B $g tiff-metadata part10-float-dng part11-ciff-metadata --corpus "$w/synthetic" --native "$e/tiff_metadata.exe"
& $py -B $g tiff-metadata rawspeed/canon --native "$e/tiff_metadata.exe"
# Exploratory sweep includes the unsupported Sony ILCE-7M5.
& $py -B $g tiff-metadata rawspeed/dng rawspeed/nikon rawspeed/sony rawspeed/canon rawspeed/pentax rawspeed/olympus libraw/cr3 --native "$e/tiff_metadata.exe"
& $py -B $g sensor part11-quicktake part11-rd175 --corpus "$w/synthetic" --native "$e/sensor.exe"
& $py -B $g sensor rawspeed/canon rawspeed/samsung-phaseone rawspeed/other hasselblad rawspeed/nikon rawspeed/fujifilm rawspeed/panasonic rawspeed/olympus rawspeed/pentax --native "$e/sensor.exe"
& $py -B $g sensor part8-layouts nikon-layouts part9-layouts part9-smal-holes --corpus "$w/synthetic" --native "$e/sensor.exe"
& $py -B $g cr3-import libraw/cr3 --native "$e/cr3_import.exe"
```

The archive build script scopes `TMP`, `TEMP` and `TMPDIR` to the workspace for GCC. Reports are under `ports/lx-libraw/target/p491`.

## Speed

In-memory milliseconds. CR3 rows are medians across the 12 corpus files. The legacy decoder and isolated processing rows time one invocation per fixture and worker count. Timings exclude file reads, dump writes and hashing. Rust parallelizes the Bayer copy and AHD output bands. Wavelet denoise, VNG and the linear RGB stage currently execute serially in Rust. Full-size CR3 processing misses the faster archive at 8 workers. Darktable OpenCL performance and GPU twins are pending.

| Case | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| CR3 half-size camera-space process | 67.91 | 29.42 | 70.60 | 25.22 | 36.74 | 23.44 |
| CR3 full-size AHD camera-space process | 848.75 | 212.84 | 861.62 | 208.23 | 1627.51 | 344.57 |
| CR3 default full-size sRGB process | 1011.23 | 287.95 | 969.15 | 300.89 | 1877.07 | 469.08 |
| CR3 unpack in the default sRGB gate | 185.52 | 55.81 | 180.29 | 56.70 | 235.21 | 57.48 |
| QuickTake 100, 640×480 unpack | 3.868 | 3.155 | 3.987 | 4.020 | 2.391 | 1.764 |
| QuickTake 100, portrait unpack | 1.105 | 1.095 | 1.120 | 1.086 | 0.473 | 0.480 |
| Minolta RD175 unpack | 2.592 | 2.613 | 2.724 | 2.762 | 2.432 | 1.205 |
| VNG, three-colour Bayer stage | 1.349 | 1.336 | 1.346 | 1.342 | 4.106 | 1.479 |
| Wavelet, Bayer stage | 0.798 | 6.656 | 0.919 | 6.924 | 1.750 | 2.003 |
| Highlight recovery stage | 0.234 | 0.318 | 0.202 | 0.303 | 0.138 | 0.163 |
| Linear Rec. 2020 conversion stage | 0.215 | 0.129 | 0.126 | 0.206 | 0.149 | 0.147 |

## Remaining work

- **Processing algorithms and dispatch.** DCB still needs its direction map and correction/refinement passes. DHT and AAHD need native implementations of their separate directional pipelines. X-Trans and non-Bayer VNG need the LibRaw-specific CFA neighbourhoods and comparison fixtures. The CR3 proof covers the named configurations. An option-aware entry point still needs automatic and camera white balance, alternate crop and black patterns, saturation overrides, aberration, exposure, bad-pixel and dark-frame handling, and the full interpolation and highlight dispatch.
- **Colour management and output.** Linear matrix pixels and histograms have exact probes. Full state parity requires generated ICC bytes and gamma curve state, profile application when enabled, output orientation, memory output and the file writers.
- **Full metadata.** The existing projections cover selected records. Full `libraw_data_t` parity requires a shared lifecycle snapshot for open, unpack, raw2image and thumbnails. CIFF white-balance tables, sensor-area tags, timestamps and Canon body and lens normalization still need probes. Shared TIFF/EXIF coverage, legacy packed GPS and each vendor maker-note parser need exact field and payload comparisons.
- **Remaining decoders.** The [dossier](../ports/libraw.md) lists unqualified variants. Kodak 262/RADC, DC-series, old KDC and 65000 RGB/YCbCr, QuickTake 150/200 RADC, Mamiya, multi-shot Hasselblad, multi-plane Leaf, Fuji legacy Bayer/SuperCCD, Sony SRF/SR2 and broader ARQ/4:2:0 variants, Nikon legacy/Coolscan, older Canon, Pentax multi-shot and remaining CR3/X3F modes need targeted files and decoder-specific parity gates. The RD175 and QuickTake 100 checks use generated sensor inputs and still need camera files for metadata and preview qualification.
- **DNG and conditional builds.** Float-to-integer still needs unpack calibration state. Deflate float DNG requires predictor and compressed block decoding, and lossy JPEG and integer LinearRaw need dispatch and storage parity. Nikon high-efficiency and optional Raspberry Pi variants require positive references with the corresponding build features enabled.
- **Performance and GPU.** The AHD band scheduler improves eight-worker throughput. The candidate and homogeneity loops, colour scaling and CR3 unpack still contribute to the remaining CPU speed gap. The native processing path needs GPU implementations and a darktable CPU/OpenCL comparison before the project speed and GPU gates can close.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | CR3 import and three processing configurations match on 12 files, including default full-size linear sRGB. X3F sensor, raw2image and preview match on two Sigma files. Exact stage gates cover Bayer VNG and AHD, highlights, wavelet denoise and eight linear output colour spaces. Canon metadata comparisons cover TIFF and CIFF. QuickTake 100 and Minolta RD175 sensor fixtures match. Full metadata and processing remain in progress. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port matches the shipped LibRaw reference on 12 CR3 files for import, default full-size linear sRGB processing, and half-size and full-size camera-space processing. Sensor comparisons cover qualified camera RAW families, integer CFA DNG, six uncompressed float DNG layouts, QuickTake 100 and Minolta RD175 fixtures. Isolated processing comparisons cover Bayer VNG and AHD, highlight blend and recovery, wavelet denoise and all eight linear output colour spaces. Full maker-note metadata, remaining decoders and the complete processing and export API are in progress.
