# P4-91 part 14 result

## Completed

- The DHT gate compares Rust at both worker counts to the complete one-worker `libraw.a` dump, and checks `libraw_r.a` at one worker against the same reference. The stage and corpus gates pass **83/83** and **12/12**. The two eight-worker archive runs remain in each report and are compared independently to their own one-worker outputs. Both archives changed the same eight PowerShot files and both generated hotspot cases. The [dossier](../ports/libraw.md#dht-archive-worker-comparison) gives the first pixel, channel and sample values for each difference.
- Added whole-corpus archive `dcraw_process` probes for default sRGB, camera-space AHD and camera-space half size. The probes retain the signed stage return codes, dimensions, colour count, CFA, all four u16 channels and histogram. The worker audit reports each archive's one- versus eight-worker differences and checks one-worker agreement across the shipped variants.
- Added a maker-note archive projection for the complete `libraw_makernotes_t` and `libraw_lensinfo_t` at open, unpack and default thumbnail stages. It uses the existing generated field writers, including pointer payloads and declared array lengths. All **112/112** shipped-archive entries and **2/2** separately enabled X3Fs agree across their archive worker counts. The 114 entries contain 113 successful opens, 112 successful unpacks and 109 successful default thumbnails.
- Extended native Pentax open-time metadata with explicit and inferred lens IDs, LensInfo layouts 1–5, focal-length fallback, aperture bounds, lens stops and focus fields. Both shipped archives match the complete extended Pentax projection on **7/7** entries at both worker counts.
- Ported native Kodak RADC for the Kodak DC40 and DC50, Apple QuickTake 150 and 200 and Logitech Fotoman Pixtura. All **5/5** generated cases match **1,492,992** u16 samples at one and eight workers against both archives. Fixtures cover five- and six-bit literals, signed residuals, continuing repeat runs, changing gains and both QuickTake data offsets. The shipped RADC curve uses a hoisted reciprocal and combines its constant terms. Matching that lowering resolved the last one-unit differences.
- Ported the byte-swapped JPEG variant of Kodak DC120 using the existing native `lx-jpeg` crate. Both archives and Rust agree on **2/2** generated captures and **1,655,296** samples at one and eight workers. The probes use 4:4:4 and 4:2:0 streams.
- Extended the packed DNG decoder to unsigned LinearRaw with three or four samples per pixel. Both archives match **3/3** generated strips or tiled frames, covering **22,815** four-channel pixels, 12- and 16-bit storage, both byte orders and a nonidentity curve.
- Reworked the portable CR3 processing hot path with paired Bayer copies, a shared CIELab transfer, separable homogeneity sums and a three-channel sRGB loop. Kept 256-pixel tiles after a portable three-file trial found them faster than 160-pixel tiles. Added a 259×81 AHD case that exercises the short strip at the right tile boundary.

## Verification

The archive probes link the two objects pinned in the dossier. Their SHA-256 hashes matched the documented values. The X3F-enabled archive is built separately under the ignored target directory. Corpus runners verify each manifest and hash every image before and after the reader processes. The shared darktable bridge was untouched.

- Offline formatting check, Clippy with warnings denied, all-target tests and portable release examples passed. The unit suite passed **5/5**. The generated sensor gate passed **15/15** across RADC, both DC120 layouts, LinearRaw and Kodak compression 262 and 65000. The original CFA DNG sensor regression passed **10/10**.
- CR3 native camera-space AHD, half size and default sRGB each matched **12/12** at both worker counts. Default sRGB and AHD each cover **231,353,475** four-channel pixels. Half size covers **57,844,088** pixels. The CR3 import regression also matched **12/12**.
- Sigma X3F native default sRGB, full-size camera space and half-size camera space each matched **2/2** at one and eight workers, including **24,420,621** pixels and the histogram per mode.
- During overlapping runs, several archive dump commands exited 2. Targeted reruns recovered the CR3 sRGB comparison, both Fujifilm AHD inputs and the Hasselblad and Leica sRGB inputs. The runner now discards each evaluated worker dump immediately when requested, and the C probe reports output write failures with the dump path. No dumper hit its 600-second timeout.

### Whole-corpus archive evidence

The sweep covers **114 entries across 16 manifests**. The shipped archives cover 112 entries and the separately enabled archive covers both X3Fs. For each mode the available one-worker references agree on **114/114** entries, including **112** completed rasters and two signed rejections. The Nikon Z 8 8-bit file returned `-2` at unpack and the Sony ILCE-7M5 file returned `-2` at open in all three modes.

| Mode | Completed rasters | Signed rejections | Archive one-worker agreement | Inputs with archive worker differences |
|---|---:|---:|---:|---:|
| Default sRGB | 112 | 2 | 114/114 | 8 |
| Camera-space AHD | 112 | 2 | 114/114 | 8 |
| Camera-space half size | 112 | 2 | 114/114 | 8 |

The same eight Fujifilm X-Trans files changed between archive worker counts in every mode. The files are the X-T5, both X-T30 III inputs, X-E5, X30, X100T, X-T4 and X-S10. The observed first byte varies with scheduling. The original `process-*-archives-shot0` reports retain these differences, and the `process-*-archives-worker-audit-shot0` reports retain the targeted reruns. `part14-whole-corpus.json` combines the completed entries for all three modes. Native processing verification covers the positive CR3 and X3F subsets.

### Replay

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:QT_QPA_PLATFORM = 'offscreen'
$p = 'ports/lx-libraw'
$m = "$p/Cargo.toml"
$e = "$p/target/release/examples"
$w = "$p/target/p491"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$g = "$p/oracle/compare_corpus.py"

cargo fmt --manifest-path $m --check
cargo clippy --offline --manifest-path $m --all-targets -- -D warnings
cargo test --offline --manifest-path $m --all-targets
cargo build --offline --release --manifest-path $m --examples
& "$p/oracle/build-archive.ps1"
& "$p/oracle/build-archive.ps1" -X3f
& $py -B "$p/oracle/compare_process_stages.py"
foreach ($mode in 'cr3-process-srgb','cr3-process-ahd','cr3-process-half','cr3-process-dht') {
    & $py -B $g $mode libraw/cr3 --native "$e/cr3_process.exe" --discard-failed-dumps
}
& $py -B $g cr3-import libraw/cr3 --native "$e/cr3_import.exe" --discard-failed-dumps
foreach ($mode in 'x3f-process-srgb','x3f-process','x3f-process-half') {
    & $py -B $g $mode libraw/x3f --native "$e/x3f_pixels.exe" --x3f-oracle
}
& $py -B $g pentax-metadata rawspeed/pentax --native "$e/tiff_metadata.exe"
& $py -B "$p/oracle/make_radc.py"
& $py -B "$p/oracle/make_kodak_legacy.py"
& $py -B "$p/oracle/make_linear_dng.py"
& $py -B $g sensor part14-radc part14-dc120-jpeg part14-linear-dng part13-kodak part12-kodak-color --corpus "$w/synthetic" --native "$e/sensor.exe"
& $py -B $g dng-sensor rawspeed/dng --native "$e/dng_sensor.exe"

$corpus = 'C:/Dev/LUMINEXIS_data/corpus'
$families = @(Get-ChildItem $corpus -Recurse -Filter manifest.json |
    ForEach-Object { $_.DirectoryName.Substring($corpus.Length + 1).Replace('\','/') } |
    Where-Object { $_ -ne 'libraw/x3f' })
& $py -B $g maker-notes @families --oracle-only --discard-failed-dumps
& $py -B $g maker-notes libraw/x3f --oracle-only --x3f-oracle --discard-failed-dumps
foreach ($mode in 'process-srgb','process-ahd','process-half') {
    & $py -B $g $mode @families --oracle-only --audit-archive-workers --discard-failed-dumps
    & $py -B $g $mode libraw/x3f --oracle-only --x3f-oracle --discard-failed-dumps
}
```

## Speed

The process timers cover in-memory `dcraw_process` and exclude open, unpack, writes and hashing. The benchmark pairs both archives and the standard portable Rust build at one and eight workers.

| Mode | libraw.a 1 | libraw.a 8 | libraw_r.a 1 | libraw_r.a 8 | Rust 1 | Rust 8 |
|---|---:|---:|---:|---:|---:|---:|
| CR3 default sRGB | 1765.05 | 429.32 | 1585.45 | 427.70 | 1757.71 | 425.97 |
| CR3 default sRGB, one-worker confirmation | 1477.84 | — | — | — | 1531.10 | — |
| CR3 default sRGB, portable thin LTO | 1334.29 | 347.78 | 1163.18 | 368.31 | 1352.95 | 293.64 |
| CR3 camera-space AHD | 1303.59 | 293.86 | 1170.33 | 279.32 | 1280.73 | 268.26 |
| CR3 camera-space half size | 93.45 | 37.33 | 102.88 | 36.23 | 49.29 | 24.93 |
| CR3 DHT sRGB | 3342.85 | 811.74 | 3289.71 | 728.29 | 2632.54 | 2333.91 |
| X3F default sRGB | 96.05 | 93.45 | — | — | 108.61 | 54.51 |
| X3F full-size camera space | 65.23 | 66.12 | — | — | 45.33 | 35.13 |
| X3F half-size camera space | 60.11 | 62.58 | — | — | 46.94 | 40.99 |

Values are median milliseconds across each manifest. The X3F rows use the separate X3F-enabled archive. The standard portable build used default Cargo release flags and no host CPU tuning. CR3 default sRGB and camera-space AHD met the `libraw.a` one-worker median by 7.34 ms and 22.86 ms respectively in the first paired runs. They met the per-file target on 7/12 and 5/12 cases respectively. Timing load varied while the larger archive audit was running. Half size and DHT met the one-worker target on 12/12. The eight-worker DHT archive timings correspond to the worker-dependent output measured by the DHT audit.

The one-worker confirmation ran after the whole-corpus sweep. It repeated each standard portable/default-sRGB and `libraw.a` pair three times in alternating order and compared every output hash. The table uses the median of each file's three times and then the corpus median. Rust was 3.60% slower across the corpus and met the target on 2/12 files. The repeat evidence is in `part14-portable-srgb-confirm.json`.

The thin LTO trial used `CARGO_PROFILE_RELEASE_LTO=thin` and `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1` with the same offline release build for `--example cr3_process` in a separate target directory. It matched all 12 files at both worker counts and met the per-file one-worker target on 4/12. The matching reports are under `ports/lx-libraw/target/p491`, including `part14-portable-cr3-process-srgb.json`, `part14-portable-cr3-process-ahd.json`, `part14-portable-lto-srgb.json` and `part14-dht-dossier-cr3.json`.

A trial that scaled only the populated Bayer channel matched 12/12 outputs at both worker counts. Its one-worker median was 1264.45 ms against 1202.85 ms for `libraw.a`, and a three-file comparison against the existing scaler gave mixed results. The code retains the existing scaler. The trial reports are `part14-final-portable-srgb.json` and `part14-bayer-scale-trial.json`.

## Remaining work

- **Whole-corpus native processing.** The native positive paths cover Canon CR3 and Sigma X3F. The other families still need resolved unpack-to-process state for crop, CFA, channel and pattern black levels, white point, camera coefficients and masks. X-Trans and other non-Bayer routes also need their respective demosaic or shrink logic, plus qualification against the observed worker-dependent archive behavior.
- **Full maker-note parity.** The complete paired archive projections are available. Rust still needs matching typed Nikon, Sony, Fujifilm, Panasonic/Leica, Olympus, Samsung, Kodak, Leaf/Phase One, Hasselblad, CR3 and X3F fields and post-identification normalization. Pentax Ricoh dispatch, DNG overrides and native unpack and thumbnail snapshots also remain open.
- **Portable CR3 speed.** The repeated default-sRGB measurement remains above the `libraw.a` target. Instrumented checks place most of the time in AHD, which includes candidate reconstruction, CIELab conversion and homogeneity scoring.
- **Remaining decoders.** Older Kodak KDC, Mamiya, multi-plane Leaf and Hasselblad, Fuji SuperCCD, Sony SRF/SR2 and additional ARQ/YCbCr, Nikon legacy/HE, older Canon and Pentax multi-shot, and further CR3/X3F branches need loader implementations or positive fixtures that select them. Deflate float DNG, default float-to-int and lossy JPEG DNG need native unpack-state comparisons. RADC, both DC120 layouts and packed integer LinearRaw currently have generated sensor coverage. Camera-authored metadata and previews for those variants remain unqualified.
- **Public lifecycle and export.** Raw-handle lifecycle, progress/error ordering, profiles and LCMS transforms, caller-stride BGR copying and the thumbnail file writer still require their own gates.
- **GPU.** GPU twins and comparison with darktable's fastest applicable OpenCL path remain open. The speed table compares equivalent pinned CPU archive stages.

## Proposed STATUS row

| RAW decoding, LibRaw 0.22.0 | CR3 DHT matches the one-worker archive at both native worker counts. Pentax lens metadata, Kodak RADC, DC120 JPEG and packed LinearRaw have native differential coverage. Full processing and maker-note parity remain in progress. | Pending | [Verification and timings](tasks/P4-91-result.md) |

## Proposed README text

The native Rust LibRaw port processes Canon CR3 and Sigma X3F, reads Pentax lens metadata and decodes Kodak RADC, both DC120 layouts and packed LinearRaw DNG. The CR3 DHT path matches the shipped single-worker reference at one and eight workers. Full processing and maker-note coverage for the remaining camera families is in progress.
