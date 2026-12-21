# P4-91 part 20 result

**Partial. The full LibRaw dossier remains open, with concrete blockers recorded below for the unchecked work.** Real-camera ARQ is recorded as a corpus gap. The darktable/OpenCL item is closed. Parts 1–19 established exact sensor and processing output on the 112-file baseline and 47-file CC0 extension. Part 20 adds metadata and Phase One lifecycle evidence.

## Native metadata

- The new open-stage EXIF projection compares nine fields by byte value. It covers ambient temperature, humidity, pressure, water depth, acceleration, camera elevation angle, ImageUniqueID, RawDataUniqueID and OriginalRawFileName. The TIFF and EXIF readers handle inline and offset values, the RW2/RWL header, CR3 CMT1 and CMT2, and the existing RAF and MRW embedded TIFF routes. RawDataUniqueID retains its interior NUL bytes.
- Across the 23 manifests, all 160 archive-openable files matched this projection at one and eight Rust workers. The count comprises 111 regular baseline files, 39 regular extension files and 10 X3Fs. The regular files matched both shipped archives. The X3Fs matched the separately enabled archive. The remaining manifest entry, Sony ILCE-7M5 ARW, returns `-2` from both archives at open and matched the existing negative sensor gate.
- X3F now exposes the property-list exposure and timestamp, body serial, white balance description, sensor temperature, lens ID, focal and aperture readings, and body and lens format and mount. All ten X3Fs matched the enabled archive at one and eight workers. The parser preserves mount value 22 from the legacy X3F property writer.
- Three synthetic DNGs matched both archives on the new fields and the existing EXIF-lens projection at both worker counts. The fixtures exercise little- and big-endian directories, IFD0 and nested EXIF, positive and negative rationals, and a binary raw ID.

## Native lifecycle

- The Phase One buffer handle implements borrowed and owned input, datastream recycle, full recycle and reopen, unpack, raw2image, and processing. It retains the caller's progress callback, configured quality and warning bits across recycle. The explicit cancel flag is checked by IIQ unpack. Callback cancellation at identify and pre-interpolate returns `-100010` and discards the current image state.
- Both synthetic IIQs match both shipped archives at one and eight workers. Each of the four one-worker comparisons has 69 matching trace records. Each of the four eight-worker comparisons has 66. Records include signed statuses, full progress and warning flags, buffer presence, raw2image dimensions and 16 channel values, callback order, and external input lifetime. The one-worker archive reports three additional AHD events across the three processing calls. The trace observes `-4` for out-of-order calls, `2` for a null external stream, and `-7` for unpack or thumbnail access after owned-stream release. Unknown processing quality selects AHD and adds `0x8000`. That bit survives later processing, recycle, reopen and cancellation.
- The pinned archive faults with Windows exception `0xc0000005` when asked to process the compressed test IIQ after releasing the owned input. Phase One correction seeks through the released stream. The Rust handle keeps an owned copy of the needed calibration data. Its post-release processing is a deliberate safe behavior outside the differential trace.
- The two IIQs still match both archives in sRGB, camera-space AHD and half-size camera space. The gates compare statuses, geometry, complete four-channel rasters and histograms at both worker counts.

## ARQ and OpenCL disposition

- **ARQ corpus gap.** None of the 161 entries across the 23 CC0 manifests is a camera-exported ARQ. The two synthetic Sony ARQs match both shipped archives for the entire four-channel sensor raster at one and eight workers. They exercise the default channel ordering in both byte orders. Real-camera evidence requires a camera-exported ARQ in a redistributable corpus.
- **OpenCL closed.** The pinned darktable CR3 loader calls LibRaw's CPU open and unpack routines, then imports the CPU sensor buffer. Darktable registers X3F with the same loader, and the pinned build has `ENABLE_X3FTOOLS=OFF`. The generic fallback uses the same CPU loader. LibRaw has no OpenCL decode or processing path. Equivalent in-memory CPU decode and processing comparisons against `libraw.a` are the applicable speed evidence. GPU demosaic and other pixelpipe stages are covered separately. [Source references](../ports/libraw.md)

## Verification and replay

The differential runs validated each photo's SHA-256 against the manifest before decoding and checked it again afterward. Both shipped archive hashes matched the dossier. The X3F-enabled archive had SHA-256 `95a1aacbd7ece858d6e92f0bcea585bb310826413330e0d72993efa0fb30ae24`. The shared darktable DLL was untouched. Cargo formatting, Clippy with warnings denied, five unit tests and all release example builds passed. After one MSVC link attempt reported missing `ntdll.lib`, the retry explicitly supplied the installed MSVC and Windows SDK library paths. No command exceeded ten minutes.

The shared processing-stage gate matched **97/97** fixtures with the two known archive-only DHT worker divergences reported separately. A current CPU replay matched **4/4** real default-sRGB cases across both archives and both worker counts, including the full processed-raster and histogram hashes. It used one temporary raster at a time.

Run from the worktree root. The existing archive build script sets the GCC temporary paths inside the designated work directory. The X3F probe used the existing separately built archive whose hash is listed above.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw/oracle'
$m = 'ports/lx-libraw/Cargo.toml'
$w = 'target/p491/part20'
$e = "$w/cargo/release/examples"
$a = "$w/archive"
$x = "$w/x3f"
$c = 'C:/Dev/LUMINEXIS_data/corpus'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$gate = "$p/compare_corpus.py"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --target-dir "$w/cargo" --all-targets -- -D warnings
cargo test --offline --manifest-path $m --target-dir "$w/cargo" --all-targets
cargo build --offline --release --manifest-path $m --target-dir "$w/cargo" --examples
& "$p/build-archive.ps1" -WorkDirectory $a
& "$p/build-archive.ps1" -X3f -WorkDirectory $x
& $py -B "$p/make_exif_lens.py" "$w/exif"
& $py -B "$p/make_iiq_calibration.py" "$w/iiq"
& $py -B "$p/make_sony_arq.py" "$w/arq"

$baseline = 'libraw/cr3', 'fujifilm', 'hasselblad', 'nikon', 'sony', 'rawspeed/canon',
    'rawspeed/dng', 'rawspeed/fujifilm', 'rawspeed/nikon', 'rawspeed/olympus',
    'rawspeed/other', 'rawspeed/panasonic', 'rawspeed/pentax', 'rawspeed/samsung-phaseone', 'rawspeed/sony'
$extra = 'cr3-more', 'fuji-superccd', 'kodak', 'nikon-legacy', 'phaseone', 'sony-legacy'
# The baseline sweep records 111 matches and the pinned ILCE-7M5 rejection at open.
& $py -B $gate exif-capture @baseline --archive-dir $a --native "$e/tiff_metadata.exe" --work-directory "$w/base" --discard-failed-dumps
& $py -B $gate exif-capture @extra --corpus "$c/libraw-extra" --archive-dir $a --native "$e/tiff_metadata.exe" --work-directory "$w/extra" --discard-failed-dumps
foreach ($mode in 'exif-capture', 'x3f-metadata') {
    & $py -B $gate $mode libraw/x3f libraw-extra/sigma --archive-dir $x --x3f-oracle --native "$e/tiff_metadata.exe" --work-directory "$w/x3f-gate" --discard-failed-dumps
}
foreach ($mode in 'exif-capture', 'exif-lens') {
    & $py -B $gate $mode exif --corpus $w --archive-dir $a --native "$e/tiff_metadata.exe" --work-directory "$w/synthetic-gate" --discard-failed-dumps
}
$sony = 'Sony_-_ILCE-7M5_-_14bit_(3_2).ARW'
& $py -B $gate sensor rawspeed/sony --file $sony --expect-sensor-open-unsupported $sony --archive-dir $a --native "$e/sensor.exe" --work-directory "$w/sony-rejection" --discard-failed-dumps
& $py -B $gate sensor arq --corpus $w --archive-dir $a --native "$e/sensor.exe" --work-directory "$w/arq-gate" --discard-failed-dumps
foreach ($mode in 'process-srgb', 'process-ahd', 'process-half') {
    & $py -B $gate $mode iiq --corpus $w --archive-dir $a --native "$e/bayer_process.exe" --work-directory "$w/iiq-gate" --discard-failed-dumps
}
& $py -B "$p/compare_process_stages.py" --archive-dir $a --native "$e/process_stages.exe" --work-directory $w
& $py -B "$p/compare_process_hashes.py" libraw/cr3 rawspeed/samsung-phaseone rawspeed/sony nikon --mode process-srgb `
    --archive "$a/raw-dump.exe" --archive-threadsafe "$a/raw_r-dump.exe" --native "$e/bayer_process.exe" `
    --output "$w/cpu-srgb.json" --dump-directory "$w/pixels" `
    --file 'Canon_-_EOS_R6_Mark_III_-_CRAW_(3_2).CR3' --file 'Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ' `
    --file 'Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW' --file 'Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF'

$u = 'C:/msys64/ucrt64/bin'
$s = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src/src/external/LibRaw'
$b = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/bin/external/LibRaw-cmake'
$gccTemp = (New-Item -ItemType Directory -Force "$w/tmp").FullName
$previous = @{}
try {
    foreach ($v in 'TMP','TEMP','TMPDIR','PATH') {
        $previous[$v] = [Environment]::GetEnvironmentVariable($v)
    }
    foreach ($v in 'TMP','TEMP','TMPDIR') {
        [Environment]::SetEnvironmentVariable($v, $gccTemp)
    }
    $env:PATH = "$u;$env:PATH"
    foreach ($variant in 'raw','raw_r') {
        $defines = @('-DLIBRAW_NODLL')
        if ($variant -eq 'raw') { $defines += '-DLIBRAW_NOTHREADS' }
        & "$u/g++.exe" -std=c++17 -O2 -Wall -Wextra -Werror -fopenmp @defines "-I$s" "$p/lifecycle.cpp" "$b/lib$variant.a" -ljpeg -lz -lws2_32 -o "$w/$variant-lifecycle.exe"
        if ($LASTEXITCODE) { throw "Failed to build lifecycle probe for $variant" }
    }
} finally {
    foreach ($v in $previous.Keys) { [Environment]::SetEnvironmentVariable($v, $previous[$v]) }
}
& $py -B "$p/compare_lifecycle.py" $w "$e/lifecycle.exe" "$w/iiq"
```

## CPU speed

Part 20 replay on four real inputs. Each cell gives **unpack / sRGB processing** in milliseconds. Timers surround the in-memory stages and exclude output serialization and hashing.

| Input | Archive 1 | Archive 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|
| Canon R6 Mark III C-RAW | 155.06 / 909.34 | 42.61 / 269.23 | 344.00 / 697.25 | 81.34 / 174.89 |
| Phase One P40+ IIQ S | 126.67 / 816.25 | 62.92 / 315.75 | 67.52 / 707.70 | 9.97 / 234.27 |
| Sony DSLR-A200 ARW | 185.43 / 678.32 | 178.85 / 229.86 | 110.07 / 571.42 | 115.24 / 158.01 |
| Nikon D750 lossless 14-bit NEF | 377.93 / 1673.41 | 401.87 / 476.47 | 309.13 / 1503.49 | 366.30 / 556.79 |

The part 19 medians below are milliseconds per image in memory. Each cell gives **sRGB / camera-space AHD / camera-space half size**. Open, decode, output writes and hashing are excluded. The timings are single-pass measurements on a shared workstation.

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

- **Full metadata and maker notes, phases 1–5.** The oracle can emit named fields for all exposed `libraw_data_t` substructures. Native code still needs an owned full-field representation and stage snapshots at open, unpack, raw2image, default thumbnail and indexed thumbnail. Current parsers expose only family-specific subsets. Missing paths include Canon CameraInfo and AF data, vendor dates and correction fields, X3F CAMF contents and alternate thumbnails, and complete maker notes for Nikon, Sony, Fuji, Kodak, Olympus, Panasonic, Samsung, Phase One, Leaf, Hasselblad and Ricoh. The ILCE-7M5 has no positive metadata reference in the pinned build.
- **Lifecycle, phase 5.** The native handle currently routes Phase One IIQ buffers. Other families need stateful dispatch. Seekable file and callback-backed streams, positive thumbnail loading and indexed selection through the shared handle, memory output ownership, additional callback types and warning producers, and processing option combinations still require implementations and traces. The pinned AHD callback is emitted by OpenMP worker zero according to its dynamic band assignments. The synthetic traces verify the captured one- and eight-worker outcomes, and there is no general native eight-worker AHD callback or cancellation parity yet.
- **Other loaders and optional integrations, phases 1–5.** Nikon HE's pinned loader is an unsupported stub. The pinned internal decoder has no positive integer Deflate DNG path. Camera-authored IIQ correction `0x0412`, CR3 damaged JPEG repair, H.265 previews and tile-boundary quantizer branches, X3F CAMF types, DNG IFD opcode inheritance, older Canon/Pentax multi-shot, Mamiya aliases, multi-plane Leaf/Hasselblad, RIFF and caller-defined camera strings need branch-selecting captures and dispatch checks. DNG SDK, GPR, RawSpeed and ICC require separately enabled references and matching fixtures.
- **CPU speed, phase 6.** The R6 Mark III C-RAW unpack and eight-worker D750 sRGB stages trail the archive in the current replay. The prior Sony full-size colour processing, Fujifilm extension batch and serial X-Trans publication gaps also remain. These stages need targeted optimization followed by the exact parity gates.

## Workspace output

Removed the part 20 scratch tree, including Cargo products, archive probes, generated fixtures, transient dumps and logs. It occupied **669,826,943 bytes** before removal. The final workspace `target/` contains **737,481,862 bytes**. The pre-existing `ports/lx-libraw/target/` contains **367,938,265 bytes**.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | Sensor and processing output match on the 112-file baseline and 47-file extension. Nine EXIF fields and Sigma X3F properties have additional corpus verification. | Full metadata, cross-format lifecycle and remaining CPU speed work are open. Real-camera ARQ is a corpus gap. | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

LUMINEXIS verifies the Rust LibRaw sensor and processing paths against the bundled CPU reference on 159 RAW files. Coverage includes Canon CR3, Sigma X3F, Fujifilm SuperCCD, legacy Nikon NEF, Sony SRF/SR2, Phase One IIQ and Kodak DCR/KDC. LibRaw supplies CPU RAW decoding. LUMINEXIS provides GPU demosaic and processing in its image pipeline.
