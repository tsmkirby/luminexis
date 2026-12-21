# P4-91 part 15 result

**The full LibRaw dossier checklist is still open.** The portable one-worker CR3 sRGB target is met. Whole-corpus native processing, full maker-note and lens parity, and the remaining decoder and public API branches have the blockers below.

## Completed

- Kept AHD's candidate arithmetic and Lab and homogeneity thresholds exact while reusing per-worker tile buffers, computing the signed chroma-minus-green difference once per direction and CFA site, and specializing red and blue reconstruction by row. The RGB transform and histogram now use separate cache-sized passes. The portable build uses default release settings.
- Added RFC 1950 Deflate for floating-point DNG strips and tiles through the Rust `flate2` backend. The loader handles the three predictor strides, byte-plane order, edge padding and 16-, 24- and 32-bit sample representations. Default integer conversion covers both uncompressed and Deflate inputs. The gate includes all retained samples, the applicable sensor representation, float and integer white levels, normalization factor and pitch.
- Added 8-bit, three-channel lossy JPEG LinearRaw DNG through the existing native `lx-jpeg` decoder. It handles a single JPEG strip and tiled JPEG, with inverse sRGB as the default and one MapPolynomial table per RGB channel when OpcodeList2 is present.
- Ported the full Panasonic-specific open-time maker-note structure for RW2 and RWL, including signed focus steps, zoom, lens manufacturer, RAW compression, gamma, high-ISO multipliers, multi-shot and the CameraIFD black levels. The parser follows the nested directory's byte order and applies LibRaw's unset lens-manufacturer sentinel.

## Verification

Both shipped archives matched their SHA-256 values in the [dossier](../ports/libraw.md). The C probes were linked in `target/p491/part15-archive`. X3F comparisons used the separately built X3F-enabled archive. Corpus comparisons and the repeated benchmark checked every source photo against its manifest before and after reading. The shared darktable bridge was untouched. No command reached the ten-minute timeout.

- Formatting, offline Clippy with warnings denied, offline all-target tests and portable release examples passed. The unit suite passed **5/5**.
- The processing stage suite passed **83/83**. Its DHT audit reproduced the two existing archive worker differences. All three CR3 processing modes passed **12/12** at one and eight native workers. AHD and default sRGB each compared **231,353,475** four-channel pixels. Half size compared **57,844,088**. Each of the three X3F modes passed **2/2**, covering **24,420,621** pixels per mode. All process comparisons include the histogram.
- The full Panasonic-specific open structure matched **10/10** RW2/RWL files and **2/2** generated CameraIFDs at both worker counts. The generated fixtures exercise both CameraIFD byte orders, explicit and supplementary multi-shot fields, and populated focus, lens, zoom and black-level fields.
- The lossy DNG sensor gate matched **3/3** generated cases and **22,815** four-channel pixels. The packed LinearRaw regression matched **3/3** and the original CFA DNG corpus matched **10/10**. The lossy fixtures use 4:4:4 and 4:2:0 JPEG, partial edge tiles, both TIFF byte orders and per-channel mapping polynomials.
- Retained-float and default-integer DNG each matched **10/10** generated cases and **391,280** samples at both worker counts. The set includes six uncompressed and four Deflate files. It covers declared and derived white points, normalization and bypass, positive and negative input, edge padding and a partial predictor group in a 47-pixel tile.

### Replay

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$e = "$p/target/release/examples"
$w = "$p/target/p491"
$a = "$w/part15-archive"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$g = "$p/oracle/compare_corpus.py"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1" -WorkDirectory $a
& "$p/oracle/build-archive.ps1" -X3f
& $py -B "$p/oracle/compare_process_stages.py" --archive-dir $a --native "$e/process_stages.exe"

foreach ($mode in 'cr3-process-srgb','cr3-process-ahd','cr3-process-half') {
    & $py -B $g $mode libraw/cr3 --archive-dir $a --native "$e/cr3_process.exe" --discard-failed-dumps
}
foreach ($mode in 'x3f-process-srgb','x3f-process','x3f-process-half') {
    & $py -B $g $mode libraw/x3f --native "$e/x3f_pixels.exe" --x3f-oracle --discard-failed-dumps
}
& $py -B "$p/oracle/make_panasonic_metadata.py"
& $py -B $g panasonic-metadata rawspeed/panasonic --archive-dir $a --native "$e/tiff_metadata.exe"
& $py -B $g panasonic-metadata part15-panasonic-metadata --corpus "$w/synthetic" --archive-dir $a --native "$e/tiff_metadata.exe"

& $py -B "$p/oracle/make_float_dng.py"
foreach ($mode in 'dng-float','dng-float-int') {
    & $py -B $g $mode part10-float-dng part15-deflate-dng --corpus "$w/synthetic" --archive-dir $a --native "$e/dng_float.exe"
}
& $py -B "$p/oracle/make_linear_dng.py"
& $py -B "$p/oracle/make_lossy_dng.py"
& $py -B $g sensor part15-lossy-dng part14-linear-dng --corpus "$w/synthetic" --archive-dir $a --native "$e/sensor.exe"
& $py -B $g dng-sensor rawspeed/dng --archive-dir $a --native "$e/dng_sensor.exe" --discard-failed-dumps

& $py -B "$p/oracle/bench_cr3_srgb.py" --archive-dir $a --native "$e/cr3_process.exe" --output "$w/part15-srgb-final.json"
```

## Speed

Each value is the corpus median in milliseconds for the in-memory processing stage. The repeated CR3 sRGB run alternated the `libraw.a` and Rust processes three times on each input, verified each complete output hash and used the per-file median. Other rows come from the exact processing corpus gates. X3F timings use the X3F-enabled archive. The timing excludes open, unpack, writes and hashing.

| Mode | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| CR3 default sRGB, final repeated run | 831.65 | — | — | — | 641.34 | — |
| CR3 default sRGB, earlier repeated run | 1450.72 | — | — | — | 967.30 | — |
| CR3 default sRGB, worker gate | 1335.64 | 357.50 | 1381.57 | 366.16 | 1009.18 | 221.65 |
| CR3 camera-space AHD | 1539.10 | 344.02 | 1331.62 | 303.78 | 898.98 | 225.42 |
| CR3 camera-space half size | 108.58 | 35.12 | 110.80 | 36.45 | 44.40 | 24.71 |
| X3F default sRGB | 157.02 | 177.09 | — | — | 154.76 | 58.78 |
| X3F full-size camera space | 90.71 | 97.58 | — | — | 63.05 | 39.68 |
| X3F half-size camera space | 100.16 | 91.72 | — | — | 51.24 | 49.52 |

The final portable Rust build used **22.88% less processing time** than one-worker `libraw.a` across the corpus and was faster on **12/12** files. The earlier repeated run also met the target on **12/12**, with **33.32% less processing time** under a different machine load. The preliminary scratch-buffer and RGB-loop trial trailed `libraw.a`. Reusing the CFA colour differences in AHD closed the gap. The report files are `part15-srgb-final.json`, `part15-srgb-confirm.json` and `part15-srgb-trial.json` under `target/p491`.

## Remaining blockers

- **Whole-corpus processing.** Part 14's archive sweep covers 114 entries, of which 112 process successfully. All 14 CR3 and X3F positives now have replayed native qualification for all three modes. The other 98 positive inputs need native unpack-to-process state for active crop, filters, black pattern, white point, colour coefficients and masks before the stage routines can be qualified. Phase One corrections enter at `preprocessing/raw2image.cpp:76–79,328–331`. X-Trans needs its own shrink and demosaic implementation with one-worker source ordering. Eight Fujifilm inputs change between one and eight archive workers in all three modes, so the one-worker archive is the required pixel reference. The Nikon Z 8 8-bit unpack rejection and Sony ILCE-7M5 open rejection still need unified native status gates.
- **Whole-corpus maker notes.** The archived maker and lens projections exist at open, unpack and default thumbnail. The remaining native gap is typed parsing and post-identification normalization for Nikon, Sony, Fujifilm, Olympus, Samsung, Kodak, Leaf/Phase One, Hasselblad, CR3, X3F and Ricoh and DNG variants. Panasonic has open-time coverage for its own substructure. Its lens records and later snapshots still need qualification. CR3 needs Canon CameraInfo, lens normalization and AF payloads. X3F needs the complete legacy and Quattro CAMF and public lens mapping.
- **Decoder branches.** The older Kodak KDC routes, Mamiya, multi-plane Leaf and Hasselblad, Fuji SuperCCD, Sony SRF/SR2 and additional ARQ and YCbCr, Nikon legacy and HE, and older Canon and Pentax multi-shot need loader implementations or a verified positive fixture that selects the branch. The shipped Nikon HE entry point is an unsupported stub. CR3 extended tile-boundary quantizers, H.265 previews and damaged JPEG headers, and the remaining X3F layouts still need independent positive or rejection fixtures. The DNG checks cover generated sensor data. DNG opcode inheritance, complete black-level normalization, camera-authored previews and metadata, and optional SDK codecs lack corresponding native gates.
- **Remaining dispatch and identification.** RIFF recursion, the full model-dependent headerless table, and caller-supplied camera strings need native identification paths and fixtures keyed to the selected loader. The vintage and medium-format sensor gates cover the specific tested layouts. A loader and thumbnail dispatch audit still needs to account for each remaining assignment in `metadata/identify.cpp`, `metadata/tiff.cpp` and `decoders/unpack_thumb.cpp`.
- **Public API and output.** A shared raw-handle state machine is needed to reproduce callback and progress ordering, caller-stride BGR copying, thumbnail file output and recycle, reopen and ordering errors. Profile application and the optional integrations still need their own qualified paths.
- **GPU and darktable baseline.** The table covers equivalent LibRaw CPU stages. GPU twins and the comparison against the fastest applicable darktable OpenCL or CPU path still need an equivalent stage probe.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | CR3 sRGB, camera-space AHD and half-size processing match at one and eight workers. Portable one-worker CR3 sRGB takes 23% less processing time than the pinned single-worker archive. Panasonic maker notes and float and lossy DNG have native differential coverage. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The Rust LibRaw port processes Canon CR3 and Sigma X3F in sRGB and camera space, reads Panasonic and Leica RAW maker notes, and decodes floating-point and lossy JPEG LinearRaw DNG. On the tested CR3 corpus, its portable one-worker sRGB processing takes 23% less time than the pinned one-worker LibRaw archive. Processing and maker-note coverage for the remaining camera families is in progress.
