# P4-91 part 16 result

**The full LibRaw dossier checklist remains open.** This pass qualifies **33 of the 98** previously outstanding successful inputs in default sRGB, camera-space AHD and camera-space half size. **47 of 112** archive-positive inputs now have three-mode native qualification, including the 12 CR3 and two X3F positives from prior parts. The remaining 65 positives and their blockers are listed below.

## Completed

- Added the native Bayer processing path for the 10-file integer DNG batch, the Canon PowerShot S2 IS CHDK DNG, all seven PEF files, all ten RW2/RWL files and all five ORFs. Each matched the complete one-worker shipped `libraw.a` result at one and eight native workers. The eight-worker archive also matched each result. The gate hashes every byte of the four-channel raster and every histogram bin and compares stage statuses, dimensions, colour count and CFA directly. It streams frame data through a pipe.
- Ported DNG active-area and CFA selection, daylight and fallback matrix paths, and black-level handling. Fixed the Pentax K-r crop at its camera-authored private maker-note dispatch and the Leica SL2 crop at Leica model normalization. Ported the PEF crop and calibration used by its corpus models, PanasonicRaw black and linearity handling and serial zero-sample repair, and the Olympus EXIF CFA, black levels, crops and calibration used by the ORF corpus.
- Ported the Olympus and OM System Equipment lens ID, mount, format, serial, name, focal limits, three aperture values, teleconverter and attachment fields. Added fixed-lens mount and format normalization. Reproduced the shipped aperture lowering with its single-precision `expf` input. Enabled the Pentax metadata reader to use direct camera-authored DNG private data.
- Added caller-owned RGB/BGR memory copy with positive or negative row stride, orientation and padding preservation. Reproduced the shipped gamma-table boundary using the objectâ€™s reciprocal multiply and unsigned-short conversion. The 8-bit padded BGR, 16-bit bottom-up BGR and four-channel padded RGB cases compare complete buffers, including padding.
- Added C330 and C603 headerless Kodak colour decode, including the C330 32-row padding variant. Nikon HE now selects the unsupported decoder at open and rejects at unpack, matching the pinned stub. The Sony ILCE-7M5 still rejects at open and is covered by the same negative sensor gate.

## Verification

- Both shipped archives matched the recorded SHA-256 values. The C and C++ probes were linked separately in the workspace. The corpus gates checked photo and manifest hashes before and after reading them. The shared darktable bridge was untouched. No command reached the ten-minute timeout. [Port dossier](../ports/libraw.md)
- Offline formatting, Clippy with warnings denied, all-target tests and portable release examples passed. The unit suite passed **5/5**. The processing stages passed **86/86**, including the three stride cases. The worker audit retained the two known DHT archive-only differences.
- **33/33** inputs match in each of the three processing modes. The gate compared **589,019,852** four-channel pixels each in sRGB and camera-space AHD, and **147,260,327** in half size, plus **32,768 histogram bins per file and mode**.
- Olympus Equipment lens metadata matched **5/5** files. The Pentax maker-note, lens and AF projection matched **8/8** including all seven PEF files and the K-r DNG. These metadata gates compare both shipped archives and both native worker counts.
- The Kodak sensor gate matched **6/6** at both worker counts, including three generated headerless files and three existing compression-65000 fixtures. The new fixtures compare **2,525,184** four-channel pixels. The lossy DNG sensor regression matched **3/3**, covering **22,815** four-channel pixels. The negative sensor gate matched **2/2**, with Nikon HE at unpack and Sony ILCE-7M5 at open.

### Replay

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$e = "$p/target/release/examples"
$w = "$p/target/p491"
$a = "$w/part16-archive"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$h = "$p/oracle/compare_process_hashes.py"
$g = "$p/oracle/compare_corpus.py"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1" -WorkDirectory $a
& $py -B "$p/oracle/compare_process_stages.py" --archive-dir $a --native "$e/process_stages.exe"

& $py -B $h rawspeed/dng rawspeed/pentax rawspeed/panasonic rawspeed/olympus --archive "$a/raw-dump.exe" --native "$e/bayer_process.exe" --output "$w/part16-final.json"
$chdk = 'Canon_-_PowerShot_S2_IS_-_10bit_10bit_DNG__CHDK_ver._1.0.0-1504_(4_3).CR2'
& $py -B $h rawspeed/canon --file $chdk --archive "$a/raw-dump.exe" --native "$e/bayer_process.exe" --output "$w/part16-chdk-final.json"

& $py -B $g olympus-metadata rawspeed/olympus --archive-dir $a --native "$e/tiff_metadata.exe"
& $py -B $g pentax-metadata rawspeed/pentax --archive-dir $a --native "$e/tiff_metadata.exe"
& $py -B $g pentax-metadata rawspeed/dng --file 'Pentax_-_K-r_-_12bit_(3_2).DNG' --archive-dir $a --native "$e/tiff_metadata.exe"

& $py -B "$p/oracle/make_kodak_color.py"
& $py -B "$p/oracle/make_lossy_dng.py"
& $py -B $g sensor part16-kodak-color part12-kodak-color part15-lossy-dng --corpus "$w/synthetic" --archive-dir $a --native "$e/sensor.exe" --discard-failed-dumps
$nikon = 'Nikon_-_Z_8_-_8bit_8bit_compressed_(3x2).NEF'
$sony = 'Sony_-_ILCE-7M5_-_14bit_(3_2).ARW'
& $py -B $g sensor nikon rawspeed/sony --file $nikon --file $sony --expect-sensor-unpack-unsupported $nikon --expect-sensor-open-unsupported $sony --archive-dir $a --native "$e/sensor.exe" --discard-failed-dumps
```

## Speed

Median milliseconds for the in-memory processing stage, excluding open, unpack, output transfer and hashing. Each measurement comes from the portable release build and the pinned shipped archive. This compares LibRaw CPU processing. The applicable darktable GPU and OpenCL baseline remains open.

| Batch | Mode | libraw.a 1 | libraw.a 8 | Rust 1 | Rust 8 |
|---|---|---:|---:|---:|---:|
| Bayer DNG (10) | Default sRGB | 520.09 | 174.31 | 450.59 | 109.67 |
| Bayer DNG (10) | Camera-space AHD | 503.53 | 137.23 | 386.12 | 101.20 |
| Bayer DNG (10) | Camera-space half size | 38.60 | 15.49 | 23.98 | 12.06 |
| Canon CHDK DNG (1) | Default sRGB | 213.42 | 83.18 | 173.10 | 45.99 |
| Canon CHDK DNG (1) | Camera-space AHD | 203.19 | 79.36 | 157.08 | 38.63 |
| Canon CHDK DNG (1) | Camera-space half size | 16.35 | 6.60 | 9.14 | 5.27 |
| PEF (7) | Default sRGB | 399.44 | 133.94 | 315.76 | 76.85 |
| PEF (7) | Camera-space AHD | 406.15 | 114.68 | 271.90 | 74.46 |
| PEF (7) | Camera-space half size | 26.42 | 10.26 | 15.96 | 8.55 |
| RW2/RWL (10) | Default sRGB | 497.29 | 175.28 | 404.27 | 110.92 |
| RW2/RWL (10) | Camera-space AHD | 448.57 | 140.50 | 316.19 | 98.17 |
| RW2/RWL (10) | Camera-space half size | 46.11 | 29.10 | 26.09 | 20.73 |
| ORF (5) | Default sRGB | 511.13 | 165.29 | 417.85 | 104.53 |
| ORF (5) | Camera-space AHD | 478.05 | 123.03 | 336.11 | 88.99 |
| ORF (5) | Camera-space half size | 31.62 | 14.17 | 20.97 | 10.92 |

In the final replay, Rust was faster than the archive at the same worker count in **198/198** file, mode and worker comparisons. Earlier single runs had a few slower Rust measurements in the PEF and RW2/RWL batches. The speed figures describe the final replay on this machine.

## Remaining items and blockers

- **65 corpus positives.** Canon CR2, CRW and PowerShot dumps (**9**) need active sensor state and crop/mask normalization. Canon sRAW also needs the interleaved RGB processing path. Nikon (**17**) needs model-specific crops, black/white state and calibration, plus the Nikon sRAW path with as-shot WB already applied. Sony (**10**) needs ARW model crop, black calibration and colour processing state. Fujifilm (**12**) needs X-Trans shrink and demosaic and the Fuji output geometry. Eight previously observed Fuji worker divergences make the one-worker archive the exact reference. The remaining Samsung/Phase One batch (**10**), vintage and medium-format batch (**6**) and Hasselblad (**1**) need per-loader processing geometry and black/colour state. The compressed Phase One path also needs its correction tables applied during raw2image, after the existing sensor decode.
- **Full maker-note and lens parity.** The Olympus gate covers the Equipment lens projection at open. CameraSettings, ImageProcessing, RawInfo, standard EXIF lens resolution and later snapshots still need coverage. Pentax has the qualified maker-note, lens and AF projection. Panasonic has its previously qualified vendor structure and still needs lens and later-stage projections. Nikon, Sony, Fujifilm, Samsung, Kodak, Leaf/Phase One, Hasselblad, Ricoh and other DNG variants need typed tags and normalization. CR3 still needs the complete Canon CameraInfo and AF payloads, with lens normalization. X3F still needs legacy/Quattro CAMF and lens mapping. A common owned metadata snapshot for unpack and thumbnails is required to compare all fields across all three stages.
- **Decoder and identification inventory.** Older Kodak KDC variants, Mamiya aliases and layouts, multi-plane Leaf and Hasselblad, Fuji SuperCCD, Sony SRF/SR2 and further ARQ and YCbCr layouts, legacy Nikon variants, and older Canon and Pentax multi-shot paths still need implementation or branch-selecting positive fixtures. Nikon HE itself has no positive decoder in the pinned archive. CR3 still needs extended tile-boundary quantizer, H.265 preview and damaged-thumbnail fixtures. The remaining X3F layouts need independent enabled-oracle fixtures. RIFF metadata, the full model-dependent headerless table and caller-defined camera strings need identification and dispatch coverage. The remaining assignments in the dossier still need a fixture-to-loader and fixture-to-thumbnail audit.
- **DNG and optional code paths.** Complete DNG IFD opcode inheritance, black normalization beyond the qualified Bayer and generated cases, and camera-authored previews need comparable native fixtures. Integer Deflate is identified by the shipped archive, whose internal decoder rejects it during unpack. Optional DNG SDK, GPR and other codec paths need compatible builds and reference inputs.
- **Public API.** Callback and progress ordering, cancellation, recycle/reopen and ordering errors need a unified handle with state shared by the loaders, metadata and output functions. Thumbnail file writers, ICC profile application and optional integrations need independent probes.
- **Performance and GPU.** A shared darktable stage probe must expose equivalent in-memory data before CPU/GPU speed can be compared to the fastest applicable darktable path. LibRaw processing GPU twins and their bit-exact or 1e-5 qualification remain outstanding.

## Workspace output

The processing gate retained only status, shape, timings and SHA-256 hashes. Stale scratch builds and intermediate stage dumps were removed. The workspace `target/` holds **672,133,051 bytes (0.63 GiB)**. The LibRaw Cargo and oracle directory `ports/lx-libraw/target/` holds **1,249,175,352 bytes (1.16 GiB)**.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | Default sRGB, camera-space AHD and half-size processing match the pinned archive on 47 corpus files at one and eight workers. Olympus Equipment lens metadata, Pentax DNG private metadata, Kodak C330/C603 colour and strided memory export have native coverage. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The Rust LibRaw port has exact corpus coverage for default sRGB, camera-space AHD and half-size processing on 47 Canon CR3, Sigma X3F, Bayer DNG, Pentax and Samsung PEF, Panasonic and Leica RAW, and Olympus and OM System ORF files. It reads Olympus Equipment lens metadata, decodes Kodak C330 and C603 colour dumps, and exports RGB or BGR into caller-owned memory with row padding. The remaining camera families and public API branches are in progress.
