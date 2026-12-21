# P4-91 part 18 result

**The LibRaw 0.22.0 corpus processing gate is complete at 112 of 112 archive-positive inputs. The full LibRaw dossier checklist remains open.** Part 18 qualifies the final 24 files in default sRGB, camera-space AHD and camera-space half size. The remaining source, API and performance blockers are listed below. The LibRaw GPU item is closed because LUMINEXIS already provides GPU demosaic and processing in its pipeline.

## Completed

- Qualified both Nikon sRAW files using the as-shot gains from the Nikon white-balance tag, the default daylight compensation and the full-size interleaved raster in both camera-space modes.
- Qualified seven Sony and Sony-based Hasselblad ARWs. The processing path resolves the vendor crop and calibration, reads the older SR2 black records, and handles the FX2's interleaved YCbCr-derived RGB and applied white balance.
- Qualified ten Fujifilm RAFs. The two SuperCCD layouts use the sensor-coordinate scatter, black subtraction and rotated output. The eight X-Trans files use the three-pass integer interpolator at full size and raster-order channel placement at half size. Both Rust worker settings reproduce the one-worker archive results.
- Qualified five Phase One and Leaf IIQs. Processing applies the compression-specific black offsets, quadrant curves, flat fields and sensor defect corrections before Bayer interpolation. The spline and polynomial use the expression grouping recovered from the pinned GCC build.
- Added Panasonic CameraIFD lens IDs and a native headerless Bayer buffer API for the reference's 8-bit, RAW10, packed and shifted word inputs.

## Verification

- Both shipped archive SHA-256 values match the dossier. The processing gate matched **72/72** new file-mode combinations and **9/9** regressions on the Canon EOS 5D Mark III mRAW, Nikon D750 and Fujifilm X100. It compares dimensions, CFA, channel counts, signed stage statuses, **1,230,288,103** complete four-channel pixels per implementation for the 72 new combinations, and 32,768 histogram bins per combination. All corpus readers were bracketed by SHA-256 checks against the manifests.
- Rust at one and eight workers matched both archives at one worker on all 72 combinations. On the X-Trans inputs, the eight-worker output differed from the one-worker output in **24 and 24** file-mode combinations for `libraw.a` and `libraw_r.a`, respectively. The archives agree at one worker. The gate retained the archive differences and compared Rust bit-for-bit with the reproducible reference.
- The processing stage gate matched **97/97** cases at one and eight workers, including all six new headerless Bayer buffers. The two existing archive-only DHT worker divergences remain.
- Panasonic CameraIFD metadata, including lens ID, matched **10/10** corpus files and **3/3** synthetic files against both archives at one and eight workers. The fixtures cover independent CameraIFD byte order and both lens ID encodings.
- `cargo fmt --check`, `cargo clippy --offline --all-targets -- -D warnings`, `cargo test --offline --all-targets` and the portable release examples build passed. The test run passed all five unit tests and built the example targets.
- A process replay held `C:\Dev\LUMINEXIS-libraw\ports\lx-libraw\target\release\examples\bayer_process.exe` open. Cargo returned Windows error 5 when replacing it. Building the other probes in the explicit host-target subdirectory of the same Cargo target tree resolved the lock. No command hung for ten minutes.

### Replay

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$e = "$p/target/release/examples"
$w = 'target/p491/part18'
$a = "$w/archive"
$c = 'C:/Dev/LUMINEXIS_data/corpus'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$process = "$p/oracle/compare_process_hashes.py"
$corpus = "$p/oracle/compare_corpus.py"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1" -WorkDirectory $a

function Invoke-ProcessGate($name, $families, $include, $exclude = '^$') {
    $selected = @(foreach ($family in $families) {
        $manifest = "$c/$family/manifest.json"
        $hash = (Get-FileHash -LiteralPath $manifest).Hash
        $entries = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
        if ((Get-FileHash -LiteralPath $manifest).Hash -ne $hash) { throw "Changed $manifest" }
        foreach ($entry in $entries) {
            if ($entry.file -match $include -and $entry.file -notmatch $exclude) {
                '--file'
                $entry.file
            }
        }
    })
    & $py -B $process @families @selected --archive "$a/raw-dump.exe" `
        --archive-threadsafe "$a/raw_r-dump.exe" --native "$e/bayer_process.exe" `
        --output "$w/$name.json"
    if ($LASTEXITCODE) { throw "Processing gate failed for $name" }
}

Invoke-ProcessGate nikon @('rawspeed/nikon') '_D810_|_D4S_'
Invoke-ProcessGate sony @('sony', 'rawspeed/sony') '\.ARW$' 'ILCE-7M5'
Invoke-ProcessGate raf @('fujifilm', 'rawspeed/fujifilm') '\.RAF$' 'GFX100S|FinePix_X100_'
Invoke-ProcessGate iiq @('rawspeed/samsung-phaseone') '\.IIQ$'
Invoke-ProcessGate regression @('rawspeed/canon', 'nikon', 'rawspeed/fujifilm') `
    'EOS_5D_Mark_III_-_sRAW1|_D750_|FinePix_X100_'

& $py -B "$p/oracle/compare_process_stages.py" --archive-dir $a --native "$e/process_stages.exe"
& $py -B "$p/oracle/make_panasonic_metadata.py"
& $py -B $corpus panasonic-metadata part15-panasonic-metadata --corpus "$p/target/p491/synthetic" `
    --archive-dir $a --native "$e/tiff_metadata.exe" --work-directory "$w/lens-synthetic"
& $py -B $corpus panasonic-metadata rawspeed/panasonic --archive-dir $a `
    --native "$e/tiff_metadata.exe" --work-directory "$w/lens-corpus"
```

## Speed

Median in-memory processing milliseconds across each batch. Open, unpack, transfer and hashing are excluded. These are single-pass workstation measurements, with some replay batches running concurrently. The X-Trans full-size path keeps the reference's tile order and trails both eight-worker archives.

| Batch | Mode | Files | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Nikon sRAW | sRGB | 2 | 42.73 | 38.90 | 38.27 | 52.53 | 46.06 | 13.55 |
| Nikon sRAW | AHD | 2 | 24.57 | 23.06 | 22.15 | 20.39 | 8.35 | 2.42 |
| Nikon sRAW | Half size | 2 | 20.58 | 20.02 | 21.17 | 20.00 | 8.24 | 2.37 |
| Sony and Lunar ARW | sRGB | 7 | 1211.28 | 321.37 | 1318.75 | 379.90 | 992.64 | 225.05 |
| Sony and Lunar ARW | AHD | 7 | 1326.31 | 275.64 | 1390.53 | 334.54 | 906.79 | 230.21 |
| Sony and Lunar ARW | Half size | 7 | 83.23 | 40.17 | 108.32 | 37.24 | 58.11 | 25.79 |
| Fujifilm X-Trans | sRGB | 8 | 10306.00 | 2036.64 | 9941.11 | 1942.50 | 9323.34 | 8389.27 |
| Fujifilm X-Trans | AHD | 8 | 10344.23 | 2052.71 | 9834.09 | 2038.78 | 8331.25 | 8614.41 |
| Fujifilm X-Trans | Half size | 8 | 116.03 | 44.59 | 161.31 | 39.80 | 51.03 | 66.78 |
| Fujifilm SuperCCD | sRGB | 2 | 228.45 | 132.51 | 234.17 | 145.28 | 287.81 | 250.85 |
| Fujifilm SuperCCD | AHD | 2 | 530.03 | 170.11 | 508.35 | 175.98 | 395.92 | 169.40 |
| Fujifilm SuperCCD | Half size | 2 | 37.13 | 26.81 | 34.54 | 27.38 | 47.02 | 38.10 |
| Phase One and Leaf IIQ | sRGB | 5 | 1393.48 | 487.37 | 1561.41 | 505.10 | 1194.57 | 444.14 |
| Phase One and Leaf IIQ | AHD | 5 | 1173.19 | 377.25 | 1165.69 | 382.43 | 839.21 | 328.99 |
| Phase One and Leaf IIQ | Half size | 5 | 237.21 | 190.41 | 214.03 | 166.33 | 204.71 | 124.17 |

## Remaining items and blockers

- **CR3 branches and metadata.** The current captures exercise the common CRX layouts. Independent fixtures are still needed for version 0x200 tile-boundary quantizer extensions, malformed media, H.265 preview extraction and damaged JPEG repair. Canon CameraInfo, shared AF payloads, dates and the remaining lens and correction fields lack native equivalents in the full projection.
- **X3F branches and metadata.** The shipped archives have X3F disabled. The existing enabled build covers the two positive X3Fs. Additional model and raw-format captures for that build are required to qualify legacy and Quattro CAMF, lens mapping and the remaining preview branches.
- **Major TIFF families and DNG.** The current checks leave legacy Nikon, Sony SRF and further SR2/ARQ/YCbCr layouts, alternate Fuji SuperCCD layouts, and older Canon and Pentax multi-shot dispatch without full branch fixtures. Nikon HE selects an unpack-time stub in the shipped archive. Integer Deflate DNG has no positive path in the shipped internal decoder. DNG IFD opcode inheritance, black normalization and camera-authored previews need positive files that select those branches. Optional DNG SDK, GPR, RawSpeed and other codec integrations require their matching reference configurations and inputs.
- **Medium format and legacy loaders.** The five IIQs cover the flat fields, defects, quadrant gains and polynomial used by those files. The 0x0419 and 0x0412 IIQ correction handlers still need native code and branch-selecting inputs. Older Kodak KDC, Mamiya aliases and layouts, multi-plane Leaf and Hasselblad, RIFF and caller-defined camera strings still need independent oracle fixtures and a dispatch audit.
- **Owned vendor metadata.** The projected open-stage fields now include Nikon sRAW and Sony calibration inputs and Panasonic CameraIFD lens IDs. Olympus CameraSettings, ImageProcessing and RawInfo, Panasonic lens mount normalization, X3F CAMF, and the remaining typed fields for Nikon, Sony, Fuji, Samsung, Kodak, Phase One, Leaf, Hasselblad and Ricoh need parsers and branch coverage. Full unpack and thumbnail snapshots require a shared owned metadata model across loaders.
- **Public API.** Headerless Bayer open and unpack now have differential fixtures. Datastream lifecycle, recycle and reopen ordering, signed status and warning flags, callback order and cancellation still require a common stateful handle across open, unpack, processing, thumbnail and output. ICC application needs an LCMS-enabled reference and a probe that compares transformed samples.
- **Performance.** Exact X-Trans full-size processing currently publishes overlapping tiles serially. A faster schedule must preserve the one-worker reference's reads and publication order. The fastest applicable darktable and OpenCL comparison still needs an equivalent pipeline-stage harness and timing capture. The existing pipeline GPU implementation closes the LibRaw GPU scope item.

## Workspace output

Cargo build products were removed with `cargo clean`. The digest reports remain in `target/p491/part18`. Automatic command review rejected PowerShell `Remove-Item` under `target/p491/part18/lens-archive` and `ports/lx-libraw/target/p491/process-stages`, reporting `blocked by policy`. The GCC probes and stage dumps therefore remain in ignored paths. The final workspace `target/` size is **737,481,862 bytes**. The final `ports/lx-libraw/target/` size is **367,938,285 bytes**.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | Default sRGB, camera-space AHD and half size are qualified on all 112 archive-positive files. Native raster results are invariant at one and eight workers. | Pending full API, format and performance qualification | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The Rust LibRaw port matches the reference processing output on all 112 archive-positive corpus files in default sRGB, camera-space AHD and half-size modes. The corpus includes Nikon sRAW, Sony and Sony-based Hasselblad ARW, Fujifilm X-Trans and SuperCCD, and Phase One and Leaf IIQ. LUMINEXIS provides GPU demosaic and processing in its image pipeline.
