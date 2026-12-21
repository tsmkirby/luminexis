# P4-91 part 12 result

## Completed

- Ported LibRaw's Bayer DCB direction selection, Nyquist passes, chroma smoothing, directional corrections, and optional enhancement. The CR3 entry point runs quality 4 with caller-selected iterations and enhancement, through linear sRGB and histogram generation.
- Added X3F camera-space processing with automatic scaling disabled. The path crops the colour3 raster, subtracts identification black, clears values that become negative when interpreted as signed shorts, and generates the RGB histogram.
- Added a Pentax maker-note projection for quality, focus, selected AF points and area, AF mask and version, AF adjustment, drive mode, dynamic range expansion, metering, stabilization, colour space, camera temperature, current aperture and current focal length. The Samsung GX-1L fixture exercises the unset Pentax fields expected from Samsung's separate non-DNG dispatch.
- Added Kodak compression 65000 RGB and YCbCr sensor decoding in the shared TIFF legacy routing. The RGB gate includes predictive and big-endian absolute blocks. YCbCr covers chroma accumulation, two luma predictors, and a short terminal block. All three produce LibRaw's four-channel sensor layout.
- Added `dcraw_make_mem_image`, `dcraw_make_mem_thumb`, and `dcraw_ppm_tiff_writer` over native processed rasters and unpacked thumbnail buffers. Exports apply brightness and gamma, all eight flips, 8/16-bit packing, Netpbm headers, and TIFF/EXIF headers with optional supplied ICC bytes. The TIFF API takes the EXIF local-date string from the caller. Thumbnail tests cover bitmap, JPEG with and without EXIF, H.265, and JPEG XL.
- Parallelized CR3 colour scaling, mosaic extraction, RGB conversion and histogram accumulation. The Bayer copy now tracks the measured maximum as it copies. AHD uses smaller overlapping tiles, distributes the output bands across workers, and reuses CIELab edge differences between adjacent locations.

## Verification

Comparisons use both shipped archives at 1 and 8 workers, except X3F, which uses the separate X3F-enabled archive at the same worker counts. The shipped archive SHA-256 values matched the [dossier](../ports/libraw.md). The corpus runner verified each input against its manifest before the readers started and after the last reader exited. Generated files and separately linked oracles stayed under the ignored crate target directory. The shared bridge was neither rebuilt nor restaged.

- Default full-size linear sRGB, full-size camera-space AHD, half-size camera-space CR3 and both two-iteration DCB configurations matched **12/12** files each. These gates cover **231,353,475** pixels per full-size configuration and **57,844,088** pixels at half-size. Both DCB runs included channel four and the histogram.
- Sigma X3F camera-space processing matched **2/2**, including the DP1 and DP0 Quattro. The comparisons include output dimensions, all four samples per pixel across **24,420,621** pixels, and histograms.
- The Pentax maker-note projection matched **7/7** PEFs, including six Pentax bodies and the Samsung GX-1L defaults. The Kodak projection matched **3/3** generated files, **20,280** four-channel pixels.
- Regression checks matched **7/7** PEF sensor dumps and **2/2** X3F sensor, raw2image and preview dumps.
- Isolated processing and export comparisons matched **73/74** at both worker counts. All **54** stages, including four DCB cases with and without enhancement, matched. **19/20** export cases matched, including the TIFF with supplied ICC bytes.
- Formatting, Clippy with warnings denied, offline release examples and all-target offline tests passed. The Rust unit suite passed **5/5**.
- The TIFF GPS fixture retains a byte mismatch at the inline latitude and longitude reference fields. The shipped writer uses offset arithmetic against stack-local arrays and emits address-derived bytes at offsets 368–371 and 392–395. The native writer stores the supplied ASCII directions. The full byte check remains enabled.
- One concurrent relink of `C:/Dev/LUMINEXIS-libraw/ports/lx-libraw/target/p491/raw_r-dump.exe` failed with `Permission denied` from UCRT `ld.exe` while a corpus run was using the executable. The build succeeded after the reader exited. No command reached the ten-minute timeout.

### Replay

Run from the worktree root.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$e = "$p/target/release/examples"
$w = "$p/target/p491"
$g = "$p/oracle/compare_corpus.py"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"
& "$p/oracle/build-archive.ps1" -X3f
& $py -B "$p/oracle/make_kodak_color.py"
& $py -B "$p/oracle/compare_process_stages.py"
& $py -B $g cr3-process-half libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g cr3-process-ahd libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g cr3-process-srgb libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g cr3-process-dcb libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g cr3-process-dcb-enhanced libraw/cr3 --native "$e/cr3_process.exe"
& $py -B $g x3f-process libraw/x3f --x3f-oracle --native "$e/x3f_pixels.exe"
& $py -B $g x3f-pixels libraw/x3f --x3f-oracle --native "$e/x3f_pixels.exe"
& $py -B $g pentax-metadata rawspeed/pentax --native "$e/tiff_metadata.exe"
& $py -B $g sensor rawspeed/pentax --native "$e/sensor.exe"
& $py -B $g sensor part12-kodak-color --corpus "$w/synthetic" --native "$e/sensor.exe"
```

The stage command exits 1 while the exact TIFF GPS comparison remains red. Reports are under `ports/lx-libraw/target/p491`.

## Speed

In-memory milliseconds, excluding file reads, writes and hashing. CR3 and X3F rows use corpus medians. Kodak uses the median of the three generated decodes.

Default CR3 took **213.53 ms at eight workers**, compared with **227.72 ms** for `libraw.a` in the same run and **469.08 ms** for Rust in part 11. Rust met or beat `libraw.a` on 9 of 12 files in the new run. The one-worker median and three individual eight-worker timings remain slower.

| Case | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| CR3 default full-size linear sRGB | 862.79 | 227.72 | 924.23 | 231.90 | 1111.57 | 213.53 |
| CR3 half-size camera space | 53.61 | 20.34 | 55.53 | 20.06 | 32.45 | 15.72 |
| CR3 full-size AHD camera space | 775.20 | 198.30 | 769.06 | 191.15 | 968.50 | 215.18 |
| CR3 DCB, two iterations, enhancement disabled | 2423.06 | 2189.03 | 2223.36 | 2173.79 | 2025.50 | 1967.76 |
| CR3 DCB, two iterations, enhancement enabled | 2792.03 | 2826.47 | 2830.59 | 2830.32 | 3389.22 | 3305.16 |
| X3F camera space (X3F-enabled libraw.a) | 59.39 | 58.33 | — | — | 53.20 | 32.31 |
| Kodak RGB/YCbCr unpack | 0.084 | 0.060 | 0.093 | 0.060 | 0.061 | 0.071 |

## Remaining work

- **DHT, AAHD and other demosaics.** DHT still needs padded float planes, hotspot restoration, and both direction maps. AAHD still needs the separate hot-pixel, two-candidate and direction-refinement passes. X-Trans, non-Bayer VNG and FBDD require LibRaw-specific implementations and fixture coverage.
- **Whole-corpus processing.** The native vendor decoders primarily expose sensor buffers. TIFF/DNG, Nikon, Sony, Canon CRW/CR2, Fujifilm, Pentax, Panasonic, Olympus, Samsung, and legacy families need unpack-to-processing calibration snapshots, including resolved CFA/crop, masks, black/white levels and camera colour matrices. X3F default sRGB also needs the as-shot scaling and camera matrices. Alternate crop, camera/automatic white balance, exposure, aberration, dark frames and bad pixels remain open.
- **Maker-note metadata.** The Pentax comparison covers the named fields. Pentax lens-info and AF payload layouts, WB tables and crop/DNG variants require additional probes. Other families need vendor-specific tag traversal, post-identification normalization and typed open/unpack/thumbnail snapshot comparisons.
- **Decoders.** The Kodak full-colour routes have synthetic sensor coverage. Real DCR colour files are needed to qualify metadata and previews. The dossier still lists Kodak 262/RADC, DC and older KDC, QuickTake 150/200, Mamiya, multi-plane Leaf and Hasselblad, Fuji SuperCCD, Sony SRF/SR2 and additional ARQ/YCbCr, Nikon legacy/HE, older Canon and Pentax multi-shot, and unqualified CR3/X3F modes. Each needs an input that selects its loader in the reference. Deflate float DNG, float-to-int, integer LinearRaw and lossy JPEG DNG also need positive fixtures and unpack state comparisons.
- **Export and lifecycle.** TIFF GPS exactness is blocked by the pinned writer's address-derived bytes. Generation of ICC profiles, LCMS profile application, raw-handle lifecycle and error/progress ordering, caller-stride BGR copying, and a dedicated thumbnail file writer are open. The new functions accept a processed image or unpacked thumbnail view and explicit export metadata.
- **GPU and speed.** GPU twins and darktable's fastest CPU/OpenCL comparison are pending. The shipped archive comparison measures only LibRaw CPU stages. AHD is slower at one worker, and enhanced DCB remains slower at both counts. The DCB refinement and full-chroma passes still execute in raster order and need a dependency-preserving implementation to improve throughput.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | CR3 default and Bayer DCB processing, X3F camera-space processing, selected Pentax maker notes, Kodak RGB/YCbCr sensor decoding, and native image and thumbnail export are covered by archive comparisons. Full corpus processing, metadata and export lifecycle are in progress. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port includes CR3 Bayer DCB and default full-size linear sRGB processing, Sigma X3F camera-space processing, selected Pentax maker notes, Kodak RGB and YCbCr sensor decoding, and memory, Netpbm and TIFF output. Archive comparisons run at one and eight workers. Whole-corpus processing, full maker-note metadata and remaining decoders are in progress.
