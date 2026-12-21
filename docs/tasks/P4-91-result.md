# P4-91 part 17 result

**The full LibRaw dossier checklist remains open.** **88** of 112 archive-positive inputs now match in default sRGB, camera-space AHD and camera-space half size. This pass qualified **41** of the 65 outstanding inputs. The remaining 24 corpus inputs and checklist blockers are listed below.

## Completed

- Qualified all nine previously outstanding Canon cases. Full Bayer CR2 and CIFF CRW resolve their active crop and black from the optical masks. Three headerless PowerShot files use the size-table crops, optical masks and zero repair. The PowerShot A610 capture uses the DNG path. The three Canon sRAW/mRAW files use interleaved RGB processing, including the full-sized raster in half-size mode.
- Qualified 15 Nikon Bayer inputs, including D1X aspect stretch, D2X/D100 crops, the 12-bit black correction and the Z 9 file carried in the 8-bit-labelled manifest. Qualified three Minolta MRWs using their PRD CFA and regional model calibration, and all four Samsung SRWs using their EX1 and NX processing paths.
- Qualified the Leaf Aptus 22, three Kodak KDC/DCR files, Sinar eVolution 75, Epson R-D1, Hasselblad H3D and Hasselblad X2D 100C. The port reads the Leaf back type, the Kodak private CFA and the Epson maker-note black levels. The Hasselblad path uses the maker-note sensor and coating codes and the X2D TIFF MaskedAreas.
- Qualified the Fujifilm FinePix X100 and GFX100S. The X100 reads active dimensions from generation-1 RAFData. The GFX100S uses the newly ported type-0 compressed Bayer decoder, including the 384-sample predictor line width and its right-edge carry state.
- Added the standard TIFF/EXIF lens specification, make, model, serial number, 35 mm equivalent focal length and maximum aperture, including the distinct EXIF DNG LensInfo fields.
- Added thumbnail file output for grayscale PGM, RGB PPM, JPEG and JPEG XL. JPEG file and memory output share the EXIF insertion path.

## Verification

- Both shipped LibRaw archives matched the dossier SHA-256 values. The probes link to the pinned archives in a separate workspace directory. The streaming gate verifies each photo against its manifest before and after its readers exit and records full-raster and histogram SHA-256 digests, dimensions, CFA, channel counts and stage statuses. No command reached the ten-minute timeout.
- The final corpus replay matched **126** file-mode combinations, including the already-qualified Canon S2 IS regression. The full results agreed across both shipped archives and Rust at one and eight workers. The replay compared **1,975,148,564** four-channel pixels across the three modes per implementation and 32,768 histogram bins per file and mode.
- `cargo test --offline --all-targets` passed all five unit tests and built the example test targets. Formatting, Clippy with warnings denied and portable release builds passed.
- The processing stage probe passed **91/91** cases against both archives at one and eight workers. The five new cases compare complete PGM, PPM, JPEG with EXIF, JPEG with inserted EXIF and JPEG XL files. The two previously recorded archive-only DHT worker divergences remain.
- Standard EXIF lens metadata matched **3/3** synthetic inputs against both archives and both worker counts. The fixtures cover root TIFF LensInfo, a big-endian EXIF subdirectory and EXIF placeholder clearing.
- Fujifilm X-Trans sensor regressions matched **2/2**, covering lossy X-S10 and lossless X-T4 streams. The negative sensor gate matched **2/2**, with Nikon HE rejecting at unpack and Sony ILCE-7M5 rejecting at open.
- A release build briefly encountered a Windows sharing violation on `C:\Dev\LUMINEXIS-libraw\ports\lx-libraw\target\release\examples\bayer_process.exe` while the earlier gate was executing it. Building the independent probes separately and rebuilding the examples after that gate exited resolved it.

### Replay

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$e = "$p/target/release/examples"
$w = 'target/p491/part17'
$a = "$w/archive"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$h = "$p/oracle/compare_process_hashes.py"
$g = "$p/oracle/compare_corpus.py"
$corpus = 'C:/Dev/LUMINEXIS_data/corpus'

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1" -WorkDirectory $a

function Run-ProcessGate($name, $families, $include) {
    $selected = @(foreach ($family in $families) {
        $manifest = "$corpus/$family/manifest.json"
        $before = (Get-FileHash -LiteralPath $manifest).Hash
        $entries = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
        if ((Get-FileHash -LiteralPath $manifest).Hash -ne $before) {
            throw "Manifest changed while reading $manifest"
        }
        foreach ($entry in $entries) {
            if ($entry.file -match $include) { '--file'; $entry.file }
        }
    })
    & $py -B $h @families @selected --archive "$a/raw-dump.exe" `
        --archive-threadsafe "$a/raw_r-dump.exe" --native "$e/bayer_process.exe" `
        --output "$w/final-$name.json"
    if ($LASTEXITCODE -ne 0) { throw "Processing gate failed for $name" }
}

Run-ProcessGate canon @('rawspeed/canon') '.'
Run-ProcessGate nikon @('nikon', 'rawspeed/nikon') '^(?!.*(_Z_8_|_D810_|_D4S_)).'
Run-ProcessGate minolta @('rawspeed/sony') '\.MRW$'
Run-ProcessGate samsung-leaf @('rawspeed/samsung-phaseone') '^(Samsung_|Leaf_-_Aptus_22_)'
Run-ProcessGate legacy @('rawspeed/other', 'hasselblad') '.'
Run-ProcessGate fuji @('fujifilm', 'rawspeed/fujifilm') '^Fujifilm_-_(GFX100S|FinePix_X100)_'

& $py -B "$p/oracle/make_exif_lens.py"
& $py -B $g exif-lens part17-exif-lens --corpus "$p/target/p491/synthetic" `
    --archive-dir $a --native "$e/tiff_metadata.exe" --work-directory "$w/lens"
& $py -B "$p/oracle/compare_process_stages.py" --archive-dir $a --native "$e/process_stages.exe"

$xt4 = 'Fujifilm_-_X-T4_-_14bit_14bit_lossless_compressed_(3_2).RAF'
$xs10 = 'Fujifilm_-_X-S10_-_14bit_14bit_compressed_(3_2).RAF'
& $py -B $g sensor rawspeed/fujifilm --file $xt4 --file $xs10 --archive-dir $a `
    --native "$e/sensor.exe" --work-directory "$w/raf-regression" --discard-failed-dumps
$nikon = 'Nikon_-_Z_8_-_8bit_8bit_compressed_(3x2).NEF'
$sony = 'Sony_-_ILCE-7M5_-_14bit_(3_2).ARW'
& $py -B $g sensor nikon rawspeed/sony --file $nikon --file $sony --archive-dir $a `
    --expect-sensor-unpack-unsupported $nikon --expect-sensor-open-unsupported $sony `
    --native "$e/sensor.exe" --work-directory "$w/negative-regression" --discard-failed-dumps
```

## Speed

Median in-memory processing milliseconds on the qualified files. Timings exclude open, unpack, output transfer and hashing. The columns compare CPU implementations at equal worker counts. The fastest equivalent darktable path including OpenCL remains unmeasured.

| Batch | Mode | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---|---:|---:|---:|---:|---:|---:|
| Canon (10) | Default sRGB | 213.80 | 81.79 | 218.18 | 86.34 | 167.55 | 45.76 |
| Canon (10) | Camera-space AHD | 198.93 | 66.09 | 193.14 | 71.69 | 142.04 | 37.44 |
| Canon (10) | Camera-space half size | 27.84 | 23.36 | 27.56 | 22.19 | 11.12 | 4.80 |
| Fujifilm Bayer (2) | Default sRGB | 2309.22 | 692.53 | 2304.39 | 686.75 | 1783.95 | 398.96 |
| Fujifilm Bayer (2) | Camera-space AHD | 2152.38 | 513.51 | 2130.06 | 526.23 | 1539.56 | 373.77 |
| Fujifilm Bayer (2) | Camera-space half size | 145.93 | 59.03 | 154.54 | 59.34 | 97.39 | 48.08 |
| Kodak, Sinar, Epson and Hasselblad (7) | Default sRGB | 575.55 | 170.36 | 592.22 | 174.80 | 461.39 | 111.35 |
| Kodak, Sinar, Epson and Hasselblad (7) | Camera-space AHD | 520.55 | 133.80 | 517.38 | 135.80 | 367.62 | 100.02 |
| Kodak, Sinar, Epson and Hasselblad (7) | Camera-space half size | 36.72 | 15.42 | 36.45 | 13.70 | 23.44 | 13.26 |
| Minolta (3) | Default sRGB | 243.86 | 117.28 | 249.68 | 122.46 | 236.52 | 58.44 |
| Minolta (3) | Camera-space AHD | 245.35 | 89.79 | 274.10 | 91.43 | 179.67 | 49.79 |
| Minolta (3) | Camera-space half size | 16.84 | 7.63 | 17.18 | 8.37 | 10.57 | 6.39 |
| Nikon Bayer (15) | Default sRGB | 1012.45 | 289.23 | 994.59 | 286.22 | 786.08 | 183.13 |
| Nikon Bayer (15) | Camera-space AHD | 904.58 | 207.54 | 893.21 | 226.84 | 639.54 | 162.19 |
| Nikon Bayer (15) | Camera-space half size | 65.16 | 25.78 | 61.86 | 24.56 | 38.75 | 18.94 |
| Samsung and Leaf MOS (5) | Default sRGB | 1161.32 | 349.03 | 1145.80 | 335.77 | 900.13 | 221.95 |
| Samsung and Leaf MOS (5) | Camera-space AHD | 1046.23 | 266.87 | 1032.38 | 269.09 | 763.41 | 192.45 |
| Samsung and Leaf MOS (5) | Camera-space half size | 74.57 | 28.13 | 73.20 | 28.95 | 46.65 | 21.56 |

Rust was faster than both archive variants at the same worker count in **241/252** file, mode and worker measurements. These medians come from the whole-batch replay. All three Canon interleaved cases and the Samsung EX1 also passed a separate three-mode replay after the final source cleanup.

## Remaining items and blockers

- **Nikon sRAW (2).** The D810 and D4S sensor decodes already yield interleaved RGB. Processing still needs the shared already-applied white-balance state and the sRAW daylight compensation before scaling.
- **Sony and Sony-based Hasselblad ARW (7).** The decoders have sensor coverage. Process qualification still needs vendor crop and per-file black/white calibration for the Bayer subset, and the FX2 interleaved YCbCr colour and as-shot white-balance state.
- **Fujifilm (10).** The S5000 and S2Pro need SuperCCD raw2image geometry, black correction and the rotated output path. The eight X-Trans inputs need repeating-black subtraction, X-Trans interpolation and deterministic half-size sample placement. The audit identifies one-worker archive output as the exact reference for the eight worker-sensitive Fuji cases.
- **Phase One and Leaf IIQ (5).** The compressed loaders produce the decoded mosaics. The processing reference applies the row and column black corrections and calibration tables between unpack and raw2image. Native processing still needs those corrections and the accompanying colour and crop state.
- **Full maker-note and lens parity.** Full owned metadata projections at unpack and thumbnail still need a shared state model. Open-stage work remains for Olympus CameraSettings, ImageProcessing and RawInfo, Panasonic lens normalization, Canon CameraInfo and AF payloads, legacy and Quattro X3F CAMF and lens mapping, and typed vendor fields and normalization for Nikon, Sony, Fujifilm, Samsung, Kodak, Leaf/Phase One, Hasselblad, Ricoh and other DNG variants.
- **Decoder and identification branches.** Older Kodak KDC, Mamiya aliases and layouts, multi-plane Leaf and Hasselblad, Fuji SuperCCD sensor variants, Sony SRF/SR2 and additional ARQ and YCbCr layouts, legacy Nikon, and older Canon and Pentax multi-shot still need code or branch-selecting fixtures. The pinned Nikon HE decoder is an unpack-time stub. CR3 tile-boundary quantizers, H.265 preview and damaged JPEG preview need independent fixtures. Additional X3F cases need an X3F-enabled oracle. RIFF and caller-defined camera strings still need identification tests, and the full loader and thumbnail dispatch inventory needs a fixture audit.
- **DNG and optional codecs.** Complete DNG IFD opcode inheritance, black normalization and camera-authored previews still need fixtures. The shipped internal decoder rejects integer Deflate at unpack. DNG SDK, GPR and other optional codec paths need compatible reference builds and inputs.
- **Public API and performance.** Lifecycle, progress and callback order, cancellation, error status and recycle/reopen need a common handle across loaders, metadata and output. ICC application still needs an independent probe. GPU twins and their bit-exact or 1e-5 qualification need an equivalent darktable stage probe and an OpenCL timing baseline.

## Workspace output

The process gates retained statuses, dimensions, timings and digests. Scratch builds and intermediate dumps were removed. The workspace `target/` holds 672,863,419 bytes (0.63 GiB), and `ports/lx-libraw/target/` holds 367,507,520 bytes (0.34 GiB).

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | Default sRGB, camera-space AHD and half size match the pinned archives on 88 corpus files at one and eight workers. Standard EXIF lens fields and JPEG, JPEG XL, PGM and PPM thumbnail writers have native coverage. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The Rust LibRaw port matches default sRGB, camera-space AHD and half-size processing on 88 corpus files. Its coverage includes Canon, Nikon Bayer, Minolta, Samsung, Kodak, Leaf MOS, Hasselblad, Epson, Sinar and Fujifilm Bayer, alongside the existing CR3, X3F, DNG, Pentax, Panasonic, Leica and Olympus coverage. It reads standard EXIF lens fields and writes JPEG, JPEG XL, PGM and PPM thumbnails.
