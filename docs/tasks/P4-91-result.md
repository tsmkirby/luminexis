# P4-91 part 9 result

## Completed

Rust matched both shipped LibRaw archives on **16 generated default-shot fixtures and six additional shot selections**, at 1 and 8 workers. The sensor projection compares the decoder name, dimensions, storage type and every raster byte.

- **Nokia and Broadcom.** Three Nokia inputs cover byte samples, little-endian RAW10 with byte reversal within words, and the older big-endian header and RAW10 layout. Two JPEG-wrapped inputs cover the shipped OV5647 and IMX219 Broadcom fallback with padded rows.
- **Rollei and CINE.** One d530flex input covers the five-plus-three sample blocks at the camera's 1316-pixel width. Two Phantom inputs cover 8- and 16-bit CINE and two frame offsets apiece.
- **Phase One.** Three inputs cover format 0 and both bit-exchange masks for formats 1 and 2, including a big-endian directory and distinct alternating keys.
- **Imacon and Sinar.** Two Imacon inputs cover private-tag CFA and full RGB rasters, including the RGB dimension exchange and the zero fourth channel. The Sinar four-shot input covers the RGBG composite and all four separately selected mosaics.
- **SMaL.** The v6 stream and a v9 stream with two segments match. A second v9 fixture exercises hole reconstruction and remains an open strict gate, as described below.

The [LibRaw dossier](../ports/libraw.md) maps these layouts to the bundled source. The generated inputs and oracle executables reside under the ignored port target directory.

## Verification

Three consecutive default-shot runs each compared **14,413,376 sensor bytes per worker setting**. The six additional frame and shot selections compared another **3,686,400 sensor bytes per worker setting**. Both shipped archive SHA-256 values matched the dossier. The comparator checked each input against its manifest before decoding and rehashed it after the last reader exited. All CPU pass counts use byte equality.

The existing gates matched **69/69** combined Canon, Samsung, medium-format, Kodak, Epson, Nikon, Fujifilm, Panasonic/Leica, Olympus and Pentax inputs, **7/7** ARW cases including the signed unsupported result, **3/3** MRW, **10/10** DNG sensor, **12/12** CR3 import, and **2/2** X3F against the separate X3F-enabled archive. The 12 previous generated sensor fixtures also matched. Each run used 1 and 8 workers. All five Rust unit tests, format checking, offline Clippy with warnings denied and the offline release examples build passed. No command reached the 600-second timeout or reported Access denied.

The strict SMaL v9 hole gate varied between **0/1** and **1/1** across repeated runs. In different runs, the first differing payload byte appeared at offsets 764, 1148 or 2300. Both shipped archives exhibited divergent output. The source uses a malloc-backed sensor buffer, and the segment write and hole-reconstruction loops leave 12 of this input's 4,608 samples unwritten. A diagnostic traced all sample writes and hole-reconstruction inputs. Its retained dumps matched Rust on all 4,596 defined samples across both archives and worker settings. The Rust buffer initializes the remaining samples to zero. The strict comparison remains unchanged and the diagnostic is separate from the pass counts.

### Replay

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$work = "$p/target/p491"
$gate = "$p/oracle/compare_corpus.py"
$exe = "$p/target/release/examples"
$sensor = "$exe/sensor.exe"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"
& $py -B "$p/oracle/make_vintage_layouts.py"

foreach ($run in 1..3) {
    & $py -B $gate sensor part9-layouts --corpus "$work/synthetic" --native $sensor
    if ($LASTEXITCODE) { throw "Part 9 sensor gate failed on run $run" }
    Copy-Item "$work/sensor-native-shot0-synthetic/report.json" "$work/pass9-vintage-$run.json"
}
& $py -B $gate sensor part9-layouts --extension .cine --shot-select 1 --corpus "$work/synthetic" --native $sensor
foreach ($shot in 1..4) {
    & $py -B $gate sensor part9-layouts --extension .sti --shot-select $shot --corpus "$work/synthetic" --native $sensor
}
# Strict comparison records the SMaL allocation-dependent differences when present.
& $py -B $gate sensor part9-smal-holes --extension .raw --corpus "$work/synthetic" --native $sensor --keep-dumps

& $py -B "$p/oracle/make_legacy_layouts.py"
& $py -B "$p/oracle/make_nikon_layouts.py"
& $py -B $gate sensor part8-layouts nikon-layouts --corpus "$work/synthetic" --native $sensor
& $py -B $gate sensor rawspeed/canon rawspeed/samsung-phaseone rawspeed/other hasselblad rawspeed/nikon rawspeed/fujifilm rawspeed/panasonic rawspeed/olympus rawspeed/pentax --native $sensor
& $py -B $gate sensor rawspeed/sony --extension .arw --expect-sensor-open-unsupported 'Sony_-_ILCE-7M5_-_14bit_(3_2).ARW' --native $sensor
& $py -B $gate sensor rawspeed/sony --extension .mrw --native $sensor
& $py -B $gate dng-sensor rawspeed/dng --native "$exe/dng_sensor.exe"
& $py -B $gate cr3-import libraw/cr3 --native "$exe/cr3_import.exe"
# Build the separate reference with build-archive.ps1 -X3f if it is absent.
& $py -B $gate x3f-pixels libraw/x3f --x3f-oracle --native "$exe/x3f_pixels.exe"
```

## Speed

Median in-memory unpack in milliseconds across the three default-shot runs. The Windows archive sensor probe uses QueryPerformanceCounter for these short inputs. Timings exclude file reads, dump writes and hashing.

Rust met or beat the faster archive on **13/16** inputs at each worker setting. Decoding RAW10 in groups of four cut the native medians for all four packed Nokia and Broadcom fixtures. The remaining slower medians include reversed-word Nokia at both worker settings, format 0 Phase One and SMaL v6 at one worker, and 16-bit CINE and segmented SMaL v9 at eight workers.

| Input | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| nokia-byte.raw | 0.239 | 0.182 | 0.202 | 0.189 | 0.143 | 0.111 |
| nokia-reversed.raw | 0.318 | 0.311 | 0.308 | 0.364 | 0.336 | 0.351 |
| nokia-legacy.raw | 0.318 | 0.546 | 0.318 | 0.324 | 0.222 | 0.297 |
| rollei.dsc | 2.480 | 2.484 | 1.708 | 3.003 | 1.037 | 0.856 |
| phantom-8.cine | 0.318 | 0.191 | 0.309 | 0.346 | 0.143 | 0.146 |
| phantom-16.cine | 0.203 | 0.221 | 0.170 | 0.135 | 0.141 | 0.150 |
| broadcom-ov5647.jpg | 0.574 | 0.370 | 0.334 | 0.377 | 0.321 | 0.241 |
| broadcom-imx219.jpg | 0.600 | 0.326 | 0.523 | 0.328 | 0.285 | 0.206 |
| phase-one-0.iiq | 0.125 | 0.181 | 0.156 | 0.167 | 0.137 | 0.117 |
| phase-one-1.iiq | 0.400 | 0.270 | 0.369 | 0.379 | 0.222 | 0.197 |
| phase-one-2.iiq | 0.546 | 0.607 | 0.529 | 0.549 | 0.198 | 0.185 |
| smal-v6.raw | 0.217 | 0.215 | 0.117 | 0.216 | 0.144 | 0.099 |
| smal-v9.raw | 0.266 | 0.273 | 0.292 | 0.267 | 0.245 | 0.293 |
| imacon-cfa.fff | 0.148 | 0.163 | 0.172 | 0.159 | 0.145 | 0.132 |
| imacon-rgb.fff | 0.763 | 0.786 | 1.283 | 1.188 | 0.560 | 0.739 |
| sinar-four-shot.sti | 1.833 | 2.998 | 3.035 | 2.930 | 1.569 | 1.565 |

## Remaining work

- **Legacy branch fixtures.** Nokia partial groups, CINE rejection and setup metadata, Rollei metadata and previews, Imacon's 7262-wide special cases, Phase One word calibration tables, and Sinar cropped composites still need targeted inputs. The current fixtures exercise complete packed groups, two well-formed indexed frames, standard Imacon dimensions and uncropped Sinar geometry.
- **SMaL v9 holes.** A complete strict pass needs reproducible reference storage for the 12 unwritten samples. The archives' heap contents vary with process and worker setting. The recorded native policy initializes those samples to zero.
- **Other uncovered camera paths.** Kodak 262/RADC, DC-series, old KDC, RGB and YCbCr 65000, and JPEG, QuickTake, Mamiya and multi-shot Hasselblad, multi-plane Leaf MOS, Fujifilm Bayer/SuperCCD, Sony SRF/SR2/ARQ/4:2:0, Nikon legacy/Coolscan, Minolta RD175, older Canon, Pentax multi-shot, extended CR3/X3F cases, additional headerless layouts, and custom camera entries still need source-derived payloads and loader or branch gates. RIFF identifies timestamps without selecting a sensor loader and needs a metadata or signed-status case.
- **Conditional and DNG paths.** The shipped archive exposes a rejection stub for Nikon high efficiency and omits the optional Raspberry Pi RAW8/12/14/16 loaders. Positive gates require separate feature-enabled references where the implementation is available. DNG float, Deflate, lossy JPEG and LinearRaw need fixture payloads, storage projections and native loaders.
- **Full `libraw_data_t` metadata and maker notes.** The archive dumper exposes named fields and pointer-backed data. Native comparison needs shared per-stage state for open, unpack, raw2image and thumbnail, plus the EXIF/GPS/vendor normalization and owned maker-note payloads. The current native metadata qualification is the scoped CR3 projection.
- **`dcraw_process` and output.** Exact comparisons need retained unpack state and intermediate stage probes. Black correction, exposure, scale colors, pre-interpolation, the interpolation methods, RGB and profile conversion, Fuji rotation, stretch, gamma, orientation and writers still need ports or parity gates.
- **End-to-end performance.** These timings cover CPU sensor unpack. Earlier corpus misses include some Sony and Olympus paths, Leaf Credo 40 Sv2 at one worker, Hasselblad H3D and X2D 100C, and Kodak DCS760C. Native processing and its GPU twins need bit-pattern gates before timing against darktable's fastest applicable CPU or OpenCL path.

## Proposed STATUS row

| RAW decoding — LibRaw 0.22.0, full port in progress | CR3 import matches on 12 files. X3F sensor, raw2image and preview match on two Sigma Quattro files. Corpus sensor gates cover integer CFA DNG and the qualified camera families. Part 9 adds 16 generated legacy layout gates and six additional frame or shot selections at 1 and 8 workers. Full metadata, remaining variants and processing are pending. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port matches darktable's CR3 RAW import across 12 files and matches an X3F-enabled LibRaw build for sensor pixels, raw2image and previews on two Sigma Quattro files. Sensor comparisons also cover the qualified integer CFA DNG and camera RAW families. Generated fixtures extend coverage to Nokia, Broadcom, Rollei, Phantom CINE, SMaL, Phase One word rasters, Imacon and Sinar four-shot files. Remaining decoder variants, complete metadata and the LibRaw processing API are in progress.
