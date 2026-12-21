# P4-91 part 13 result

## Completed

- Closed the TIFF GPS writer comparison. The shipped writer derives the inline values of GPS tags 1 and 3 from stack addresses. The gate substitutes only those two four-byte oracle values with the supplied ASCII directions, verifies the native bytes directly, and compares all remaining bytes exactly. The fixture slots are at offsets 368 and 392. All six normalized SHA-256 values are `38371492a85a2a4aabcc83599fdd0cd2b610d89df59e29f6fcb9b5c623c129ae`. The production writer already emitted the correct ASCII.
- Added native Bayer DHT and AAHD and connected them to CR3 linear sRGB processing as qualities 11 and 12. DHT follows the deterministic raster-order hotspot and direction passes. AAHD builds directional colour candidates, calculates YUV homogeneity, refines directions, and restores measured hotspots. Both retain the fourth green channel.
- Added default Sigma X3F linear sRGB processing with the model calibration table, fixed white level, black subtraction, and histogram. X3F half-size camera space retains the full colour3 raster, as in LibRaw.
- Extended the Pentax open-time projection with secondary focus and AF fields, raw tag 0x0205/0x0245 payloads, preset white balance and colour-temperature tables, and the standard illuminant normalization.
- Ported Kodak TIFF compression 262 and uncompressed DC120. The compression 262 fixture covers both predictor parities, signed Huffman residuals, noncontiguous strips in a different physical order, a partial final strip, and a nonidentity linearization curve. The DC120 fixture covers all four row shift phases at full sensor size.
- Refactored AHD's per-tile reconstruction to use row slices and retain exact arithmetic. The CIELab matrix coefficients retain their original operation order.

## Verification

The runners verify fixture hashes against their manifests before decoding and rehash after the readers exit. Pinned archive hashes match the dossier. Generated files and the X3F-enabled archive stayed under the ignored crate target directory. No shared bridge build or staging was required.

- The part 12 stage cases now match **74/74**, including **20/20** export cases. The expanded stage gate matches **80/82** against both archives at one and eight workers. All four AAHD cases match. Both DHT hotspot cases match the one-worker archives and differ in both eight-worker archives, at byte 8812 and 20572 respectively. The remaining two DHT stage cases match throughout.
- The three established CR3 processing gates match **12/12** files each at one and eight workers against both shipped archives. Default sRGB and camera-space AHD each cover **231,353,475** pixels. Half size covers **57,844,088** pixels.
- The CR3 import regression matches **12/12** against both archives at both worker counts, including the camera matrix and gain bits after moving their calibration code into the shared RGB stage.
- CR3 AAHD matches **12/12** at both worker counts against both archives, including all four channels and histograms across **231,353,475** pixels.
- CR3 DHT is invariant across Rust worker counts and matches **12/12** against both one-worker archives. The strict all-worker comparison matches **4/12**. On all eight PowerShot SX70 files, both eight-worker archives differ from their own one-worker output. The gate keeps these failures without masking pixels.
- The X3F-enabled archive and native outputs match **2/2** each in default sRGB, full-size camera space and half-size camera space. Each mode compares **24,420,621** four-channel pixels and the histogram.
- The extended Pentax comparison matches **7/7** files against both shipped archives at both worker counts.
- Kodak compression 262 and uncompressed DC120 match **2/2**, **834,341** samples total, against both shipped archives at both worker counts.
- The existing Kodak compression 65000 RGB and YCbCr sensor projections still match **3/3**.
- Formatting, offline Clippy with warnings denied, offline release examples and offline all-target tests passed. The Rust unit suite passed **5/5**.
- Retained CR3 mismatch dumps exhausted the scratch disk during the first AAHD/DHT run. The scratch files produced by that run were cleared and the rerun used the new `--discard-failed-dumps` option, which preserves hashes and first-byte diagnostics in the JSON report. Source files read by the comparison passed the before/after hash checks. No command exceeded ten minutes.
- Matching reports are under `ports/lx-libraw/target/p491`. The stage and CR3 DHT commands exit with status 1 because the strict worker-invariance checks expose the shipped DHT differences.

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
& $py -B "$p/oracle/compare_process_stages.py"
& $py -B "$p/oracle/make_kodak_legacy.py"
& $py -B $g sensor part13-kodak --corpus "$w/synthetic" --native "$e/sensor.exe"
& $py -B "$p/oracle/make_kodak_color.py"
& $py -B $g sensor part12-kodak-color --corpus "$w/synthetic" --native "$e/sensor.exe"
& $py -B $g pentax-metadata rawspeed/pentax --native "$e/tiff_metadata.exe"
& $py -B $g cr3-import libraw/cr3 --native "$e/cr3_import.exe" --discard-failed-dumps
foreach ($mode in 'x3f-process', 'x3f-process-half', 'x3f-process-srgb') {
    & $py -B $g $mode libraw/x3f --x3f-oracle --native "$e/x3f_pixels.exe"
}
foreach ($mode in 'cr3-process-srgb', 'cr3-process-ahd', 'cr3-process-half',
                  'cr3-process-aahd', 'cr3-process-dht') {
    & $py -B $g $mode libraw/cr3 --native "$e/cr3_process.exe" --discard-failed-dumps
}
$savedRustFlags = $env:RUSTFLAGS
try {
    $env:RUSTFLAGS = '-C target-cpu=native'
    cargo build --offline --release --manifest-path $m --target-dir "$w/part13-native-cpu" --example cr3_process
} finally {
    $env:RUSTFLAGS = $savedRustFlags
}
& $py -B $g cr3-process-srgb libraw/cr3 --native "$w/part13-native-cpu/release/examples/cr3_process.exe" --discard-failed-dumps
```

## Speed

In-memory `dcraw_process` milliseconds, excluding file reads, unpack, writes, and hashing. Values are medians over each manifest. The X3F rows use the separate X3F-enabled archive.

| Mode | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| CR3 default linear sRGB | 897.54 | 258.66 | 907.43 | 258.13 | 1073.08 | 230.68 |
| CR3 default linear sRGB, host-optimized Rust | 1351.80 | 355.38 | 1372.12 | 389.02 | 1332.27 | 289.77 |
| CR3 full-size camera-space AHD | 965.90 | 243.12 | 981.75 | 219.05 | 1048.07 | 242.14 |
| CR3 half-size camera space | 60.25 | 24.61 | 69.20 | 26.46 | 36.92 | 19.04 |
| CR3 AAHD linear sRGB | 3165.07 | 3107.60 | 3126.48 | 3236.98 | 3297.42 | 3118.66 |
| CR3 DHT linear sRGB | 2852.49 | 612.40 | 2860.52 | 597.10 | 2125.47 | 1939.40 |
| X3F full-size camera space | 57.54 | 62.01 | — | — | 44.39 | 32.69 |
| X3F half-size camera space | 59.31 | 59.68 | — | — | 43.75 | 32.66 |
| X3F default linear sRGB | 130.21 | 147.24 | — | — | 141.01 | 94.22 |

The host-optimized build matched **12/12** CR3 files at both worker counts. It met the one-worker `libraw.a` median in that run and met the per-file target on **4/12**. Timing load varied across runs, so each Rust measurement is paired with the archives from its own run. The saved reports are `part13-generic-srgb.json` and `part13-native-cpu-srgb.json`.

## Remaining work

- **Full processing coverage.** Native TIFF/DNG, Nikon, Sony, Canon CR2/CRW, Fujifilm, Pentax, Panasonic/Leica, Olympus, Samsung and legacy decoders need unpack-to-process state containing their resolved crop, CFA, masks, levels and colour matrices. The processing gate currently has positive native CR3 and Sigma X3F paths. Non-Bayer VNG, LibRaw X-Trans, FBDD, crop and white-balance options, exposure, aberration, bad pixels and dark frames still need stage or end-to-end fixtures.
- **DHT worker parity.** The shipped implementation reads neighbours that concurrent rows can overwrite during hotspot suppression and direction refinement. An exact match against both worker settings is blocked wherever the archives disagree with their one-worker output. The gate retains those differences.
- **Maker notes.** Pentax lens layouts, Ricoh dispatch, DNG overrides and full open/unpack/thumbnail snapshots remain open. Other families still need full typed projections and vendor post-identification normalization. The existing standard metadata, CR3 and CIFF comparisons cover their documented subsets.
- **Remaining decoders.** Kodak RADC, DC120 JPEG and older KDC, QuickTake 150/200, Mamiya, multi-plane Leaf and Hasselblad, Fuji SuperCCD, Sony SRF/SR2 and additional ARQ/YCbCr, Nikon legacy/HE, older Canon and Pentax multi-shot, and additional CR3/X3F branches still need native loader work or positive fixtures that select those loaders in the shipped archive. Deflate float DNG, float-to-int, integer LinearRaw and lossy JPEG DNG also need positive unpack state comparisons. Kodak 262 and uncompressed DC120 currently have generated sensor fixtures. Camera-authored metadata and previews remain unqualified.
- **Public process and export state.** Raw-handle lifecycle, error/progress ordering, ICC construction and LCMS transforms, caller-stride BGR copying, and the thumbnail file writer require separate parity cases.
- **GPU.** GPU twins and darktable's fastest CPU/OpenCL comparison remain pending. This run times equivalent CPU stages in the pinned archives.
- **One-worker CR3 speed.** The portable default build still exceeds the `libraw.a` median, and the host-optimized build falls short on eight of the 12 individual files. AHD chroma reconstruction, CIELab conversion and homogeneity scoring remain on the one-worker critical path. Half-size processing meets the one-worker target on all 12 files.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | CR3 default, camera-space AHD, half-size, and AAHD processing match 12/12 files. Sigma X3F matches 2/2 files in default and both camera-space modes. Deterministic TIFF GPS export, Pentax AF and white balance, Kodak compression 262, and uncompressed DC120 have native Rust coverage. DHT and full processing coverage remain in progress. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port processes CR3 and Sigma X3F images and exports TIFF GPS directions as inline ASCII. It reads Pentax AF payloads and white-balance tables and decodes Kodak compression 262 and uncompressed DC120. Archive comparisons cover pixels and metadata at one and eight workers. Full processing and metadata coverage for the remaining camera families is in progress.
