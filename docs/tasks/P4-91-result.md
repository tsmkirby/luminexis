# P4-91 part 19 result

**The full LibRaw dossier is incomplete.** All 47 added corpus files match the pinned LibRaw reference for sensor decode and all three processing modes at one and eight Rust workers. Full native metadata and lifecycle parity, real-camera ARQ coverage, and darktable/OpenCL performance qualification remain open. The prior 112/112 processing result is from parts 1–18.

## Completed

- Canon EOS R, R5, R5 II, R6, R6 II, RP, 1D X III and PowerShot V1. The CR3 import projection matches for all eight files, including the R5 II and PowerShot V1 C-RAWs. The projection covers the decoded mosaic, selected camera metadata and raw2image geometry.
- Sigma SD14, SD15, SD1 Merrill, DP1/DP2/DP3 Merrill, dp2 Quattro and sd Quattro. The X3F-enabled archive matches the native sensor, raw2image and default preview projection for all eight. Default sRGB and both camera-space modes also match.
- Fujifilm S3Pro, S5Pro, S100FS, S5200, S6500fd and S9500. Both SuperCCD scatter layouts match, including inset handling in the S3Pro, S5Pro and S100FS. F550EXR matches on its packed Bayer path.
- Nikon D1H, both D2H layouts, D2Hs, D50, D70, D70s and E5700. The E5700 uses interleaved sensor rows and a four-colour CFA. The older DSLR crops and calibration produce the same rasters and histograms as the reference.
- Sony DSC-F828 SRF and DSC-R1 SR2. The F828 uses the existing Sony file-block decoder, four-channel black measurement and RGBE calibration. Two synthetic ARQs match default sensor channel order in little and big endian.
- Phase One H25, P20+, P25+, P45+, P65+ and IQ180. All eight IIQs match, including both P25+ and P65+ compression variants. The P45+ reaches correction 0x0419 with the reference's directory-order temperature assignment. Neither 0x0412 nor an ARQ was present in the supplied manifests. Two synthetic IIQs exercise 0x0412 nearest-record selection, first-record tie handling and adjacent table interpolation. Six Phase One maker-note fields match for all eight real IIQs.
- Kodak DCS Pro 14n, 14nx, SLR/c, SLR/n, P880 and Z990. The DCR private linearization table supplies decoded samples and the white maximum. Both KDCs match in sensor and processing output.

## Verification

Every corpus reader checked the input SHA-256 before and after use. The seven manifests list 47 CC0 files and passed the integrity checks. The Sony manifest lists only SRF and SR2. Both shipped archive hashes match [the dossier](../ports/libraw.md). The separately rebuilt X3F-enabled `libraw.a` had SHA-256 `95a1aacbd7ece858d6e92f0bcea585bb310826413330e0d72993efa0fb30ae24`. The shared darktable DLL was untouched.

- **Sensor and processing.** 47/47 sensor projections and 141/141 file-mode combinations matched. Processing compared signed stage statuses, shape, CFA, channel count, 1,394,192,630 complete four-channel pixels and 32,768 histogram bins per combination. Rust workers 1 and 8 matched the respective one-worker archive. The archive's eight-worker processing output also matched for all 141 combinations. The 39 non-X3F sensor projections matched both shipped archives at 1 and 8. The 8 X3F sensor projections used the enabled archive.
- **Metadata.** The complete reference dump was captured and compared at 1 and 8 for all 47 files. Open, unpack, raw2image and the default thumbnail returned zero for all files. Both shipped archives agreed on the 39 non-X3F captures. The enabled archive agreed across worker counts on all eight X3Fs. The native standard TIFF/EXIF projection matched 39/39 non-X3F files after adding the RAF preview IFD and the P880 optional Interop IFD handling. The Phase One software, system type, firmware, system model and both sensor-temperature fields matched 8/8 separately. These native projections are narrower than the full reference dump.
- **Synthetic and regression coverage.** Both ARQs matched both archives for unpack, and both synthetic IIQs matched both archives in all three modes. Three prior inputs rechecked at 1 and 8 matched in all nine file-mode combinations. The 97/97 processing-stage gate passed with the two previously recorded archive-only DHT worker divergences. Formatting, Clippy with warnings denied, all five Rust unit tests and the release example build passed. No command hung for ten minutes.
- **Public API archive trace.** The synthetic IIQ trace returns `-4` for out-of-order and duplicate unpack, `2` for a null stream, and `-7` when requesting a thumbnail after releasing the owned stream. Callback cancellation and the explicit cancel flag return `-100010` and reset flags and buffers. Reopening succeeds afterward. The external stream survives datastream recycle and is destroyed by its caller. Status and flag records agree at 1 and 8 workers. The archive emits 24 callbacks at one worker and 23 at eight. The extra one-worker event is the interpolation callback `00000800 0 57`. All warning flags in this trace are zero.

### Replay

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$w = 'target/p491/part19'
$t = "$w/cargo"
$e = "$t/release/examples"
$a = "$w/archive"
$x = "$w/x3f"
$c = 'C:/Dev/LUMINEXIS_data/corpus/libraw-extra'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$gate = "$p/oracle/compare_corpus.py"
$process = "$p/oracle/compare_process_hashes.py"
$regular = 'cr3-more', 'fuji-superccd', 'kodak', 'nikon-legacy', 'phaseone', 'sony-legacy'

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --target-dir $t --all-targets -- -D warnings
cargo test --offline --manifest-path $m --target-dir $t --all-targets
cargo build --offline --release --manifest-path $m --target-dir $t --examples
& "$p/oracle/build-archive.ps1" -WorkDirectory $a
& "$p/oracle/build-archive.ps1" -X3f -WorkDirectory $x

foreach ($family in $regular) {
    $mode = if ($family -eq 'cr3-more') { 'cr3-import' } else { 'sensor' }
    $native = if ($family -eq 'cr3-more') { 'cr3_import' } else { 'sensor' }
    & $py -B $gate $mode $family --corpus $c --archive-dir $a --native "$e/$native.exe" --work-directory "$w/$family" --discard-failed-dumps
    & $py -B $process $family --corpus $c --archive "$a/raw-dump.exe" --native "$e/bayer_process.exe" --output "$w/$family-process.json"
}
& $py -B $gate x3f-pixels sigma --corpus $c --archive-dir $x --x3f-oracle --native "$e/x3f_pixels.exe" --work-directory $w --discard-failed-dumps
& $py -B $process sigma --corpus $c --archive "$x/raw-x3f-dump.exe" --native "$e/bayer_process.exe" --output "$w/sigma-process.json"
& $py -B $gate full @regular --corpus $c --archive-dir $a --oracle-only --work-directory $w --discard-failed-dumps
& $py -B $gate full sigma --corpus $c --archive-dir $x --x3f-oracle --oracle-only --work-directory $w --discard-failed-dumps
& $py -B $gate tiff-metadata @regular --corpus $c --archive-dir $a --native "$e/tiff_metadata.exe" --work-directory $w --discard-failed-dumps
& $py -B $gate phase-one-metadata phaseone --corpus $c --archive-dir $a --native "$e/tiff_metadata.exe" --work-directory $w --discard-failed-dumps

& $py -B "$p/oracle/make_sony_arq.py" "$w/synthetic/sony-arq"
& $py -B "$p/oracle/make_iiq_calibration.py" "$w/synthetic/iiq-calibration"
& $py -B $gate sensor sony-arq --corpus "$w/synthetic" --archive-dir $a --native "$e/sensor.exe" --work-directory $w --discard-failed-dumps
& $py -B $process iiq-calibration --corpus "$w/synthetic" --archive "$a/raw-dump.exe" --archive-threadsafe "$a/raw_r-dump.exe" --native "$e/bayer_process.exe" --output "$w/iiq-calibration.json"
& $py -B "$p/oracle/compare_process_stages.py" --archive-dir $a --native "$e/process_stages.exe"
& $py -B $process rawspeed/canon nikon rawspeed/fujifilm --archive "$a/raw-dump.exe" --archive-threadsafe "$a/raw_r-dump.exe" --native "$e/bayer_process.exe" --output "$w/regression.json" `
    --file 'Canon_-_EOS_5D_Mark_III_-_sRAW1_(mRAW).CR2' `
    --file 'Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF' `
    --file 'Fujifilm_-_FinePix_X100_-_12bit_12bit_uncompressed_(3_2).RAF'

$u = 'C:/msys64/ucrt64/bin'
$s = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/external/LibRaw'
$b = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/bin/external/LibRaw-cmake'
$gccTemp = (New-Item -ItemType Directory -Force "$w/lifecycle-tmp").FullName
$previous = @{}
try {
    foreach ($v in 'TMP','TEMP','TMPDIR','PATH') {
        $previous[$v] = [Environment]::GetEnvironmentVariable($v)
    }
    foreach ($v in 'TMP','TEMP','TMPDIR') {
        [Environment]::SetEnvironmentVariable($v, $gccTemp)
    }
    $env:PATH = "$u;$env:PATH"
    & "$u/g++.exe" -std=c++17 -O2 -Wall -Wextra -Werror -fopenmp -DLIBRAW_NODLL -DLIBRAW_NOTHREADS "-I$s" "$p/oracle/lifecycle.cpp" "$b/libraw.a" -ljpeg -lz -lws2_32 -o "$w/lifecycle.exe"
} finally {
    foreach ($v in $previous.Keys) { [Environment]::SetEnvironmentVariable($v, $previous[$v]) }
}
$env:PATH = "$u;$env:PATH"
$fixture = "$w/synthetic/iiq-calibration/closer-second.IIQ"
$before = (Get-FileHash -LiteralPath $fixture).Hash
try {
    foreach ($n in 1,8) { & "$w/lifecycle.exe" $fixture $n > "$w/lifecycle-$n.log" }
} finally {
    if ((Get-FileHash -LiteralPath $fixture).Hash -ne $before) { throw 'Fixture changed' }
}
```

## Speed

Median in-memory processing milliseconds by family. Cells show **sRGB / camera-space AHD / camera-space half size**. Open, unpack, I/O and hashing are excluded. These are single-pass workstation measurements from the parity runs. Some batches shared the machine with other verification work.

| Family | Files | Archive 1 | Archive 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|
| Sony SRF/SR2 | 2 | 505.25 / 601.12 / 27.20 | 362.23 / 356.93 / 10.05 | 692.89 / 676.47 / 14.93 | 400.98 / 480.21 / 7.98 |
| Phase One IIQ | 8 | 989.22 / 956.35 / 143.15 | 362.63 / 303.54 / 106.18 | 812.62 / 701.94 / 127.81 | 260.18 / 232.23 / 104.31 |
| Sigma X3F | 8 | 141.70 / 95.92 / 107.78 | 138.98 / 93.87 / 88.61 | 152.18 / 64.93 / 70.12 | 64.96 / 52.29 / 52.41 |
| Canon CR3 | 8 | 673.53 / 705.96 / 42.25 | 191.66 / 156.39 / 15.62 | 483.32 / 409.77 / 23.26 | 134.46 / 99.29 / 12.51 |
| Fujifilm RAF | 7 | 262.28 / 557.88 / 38.98 | 159.66 / 179.77 / 29.33 | 304.64 / 458.36 / 45.66 | 258.28 / 197.38 / 40.93 |
| Nikon NEF | 8 | 216.81 / 205.72 / 13.58 | 92.73 / 76.10 / 6.02 | 176.66 / 148.83 / 7.71 | 46.11 / 42.22 / 4.85 |
| Kodak DCR/KDC | 6 | 560.68 / 516.74 / 37.00 | 191.38 / 155.21 / 16.37 | 451.46 / 391.20 / 23.36 | 113.50 / 105.75 / 12.26 |

## Remaining items and blockers

- **Full vendor metadata.** The full reference is available for all 47 files. Rust still lacks a common owned model for identical open, unpack, raw2image, and indexed-thumbnail snapshots. Canon CameraInfo, AF payloads, dates, lens and correction fields, X3F CAMF and lens mapping, and remaining maker notes for Nikon, Sony, Fuji, Kodak, Olympus, Panasonic, Samsung, Phase One, Leaf, Hasselblad and Ricoh need field-specific native capture and comparison.
- **Unqualified format branches.** Real ARQ default processing and metadata require a real-camera fixture. Camera-authored 0x0412 validation requires a file carrying that tag. CR3 malformed media, tile-boundary quantizer extensions, H.265 previews and damaged JPEG repair need branch-selecting captures. X3F CAMF types and alternate previews need captures and a native projection. The supplied files close only the paths they select.
- **Other loaders and optional integrations.** Nikon HE still selects a stub in the shipped archive. The shipped internal decoder has no positive integer Deflate DNG path. DNG IFD opcode inheritance, older Canon/Pentax multi-shot, Mamiya aliases, multi-plane Leaf and Hasselblad, RIFF and caller-defined camera strings still need fixtures and a dispatch audit. DNG SDK, GPR, RawSpeed and ICC transforms need separately enabled reference builds and matching fixtures.
- **Public lifecycle.** The Rust crate still exposes format-specific borrowed decoders and independent processing functions. A shared handle must preserve stream ownership, recycle/reopen ordering, progress and warning flags, and callback/cancellation state across entry points. The archive trace provides the first fixture for those comparisons. A warning-producing input and additional stream/error cases are still needed.
- **Performance.** Sony full-size colour processing and the Fujifilm batch trail the eight-worker archive in the measured modes shown. The previous X-Trans full-size serial publication bottleneck remains. The fastest darktable CPU and OpenCL comparison needs an equivalent pipeline-stage timing harness. LUMINEXIS provides GPU demosaic and processing separately from LibRaw.

## Workspace output

Removed the part 19 scratch tree, including Cargo and X3F reference build products, generated fixtures, probes and transient dumps. The existing workspace `target/` contains **737,481,862 bytes**, and the existing `ports/lx-libraw/target/` contains **367,938,265 bytes**. These totals include artifacts present before part 19.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | Sensor decode and all three processing modes match the reference on the 47-file extension at one and eight Rust workers. | Full metadata, lifecycle, additional format branches and performance qualification remain open. | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The Rust LibRaw port matches reference sensor and processing output on a 47-file extension covering Canon CR3, Sigma X3F, Fujifilm SuperCCD, legacy Nikon NEF, Sony SRF/SR2, Phase One IIQ and Kodak DCR/KDC. The verified modes are default sRGB, camera-space AHD and camera-space half size. LUMINEXIS provides GPU demosaic and processing in its image pipeline.
