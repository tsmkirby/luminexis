# P7-03 result | Native camera and profile data

Added the [camera-data service](../../luminexis/crates/lx-camdata) to the Rust workspace. The service uses RawSpeed's camera database and decoder identity, the pinned darktable LibRaw alias map and Adobe coefficients, and the embedded DNG calibration path. It loads the pinned white-balance table, reuses native noise profile selection, and resolves colorin's default and effective input profile choices. Lens correction takes the existing Lensfun database and native embedded correction metadata. The application route remains scheduled for WP5.

The [source dossier](../ports/camera-data.md) records the shipped LibRaw reciprocal multiply, lane-specific DNG matrix addition order, and libpng CICP behavior. [Third-party attribution](../THIRD_PARTY.md) covers the bundled datasets. The bundled white-balance file matches the source SHA-256. The existing noise JSON matches byte for byte, and the RawSpeed XML matches the installed 5.6.2 XML after newline normalization.

## Verification

The corpus consists of four files in `bench/work/corpus`, 88 files in the RawSpeed families, and 12 files in `corpus/libraw/cr3`. All 104 SHA-256 values matched before and after each oracle and native invocation. The 5,519 oracle decision rows were identical at one and eight workers. Coefficient checks used binary floating-point words.

| Gate | Matched at each worker setting |
|---|---:|
| Canonical maker, model and alias | 104/104 |
| Decoder acceptance | 104/104, including nine shared rejections |
| Standard matrix | 95/95, including 82 RawSpeed and 13 CR3 |
| Embedded DNG matrix | 13/13 |
| First WB row or absence | 104/104, including 58 missing |
| WB candidate and all f64/f32 coefficient lanes | 2,268/2,268, including 126 interpolated |
| Reverse WB recognition, including 104 unmatched coefficient sets | 2,372/2,372 |
| Out-of-range WB tuning and unknown preset name | 489/489 |
| Noise source and all six f32 parameters | 242/242, including 90 exact, 48 interpolated, and 104 generic |
| colorin history default and effective committed input | 104/104 each |
| Targeted identity, first WB row, and noise profile | 9/9 each |
| Enhanced, vendor and alternate profile lookup | 7/7 |
| Synthetic raster colorin defaults and effective inputs | 6/6 each |

The targeted lookups included multi-mode Pentax camera records, a Canon regional alias, duplicate ISO entries, interpolation beside a duplicate, and unknown and empty camera names. The synthetic PNG/PFM gate covered embedded ICC, untagged images, PNG CICP with and without ICC, and linear PFM. The corpus gate supplies EXIF strings, image flags and ISO at the service boundary and verifies native RawSpeed or CR3 metadata for the decoder-specific identity and matrices. The nine decoder rejects used linear Rec.709 at commit. The other effective choices were 82 standard and 13 embedded matrices.

The probe is a separate executable linked to the pinned install. It reads history and active parameters through the existing bridge and calls the shipped colorin commit to inspect its effective CMS input. Its compiler and cache outputs are under `luminexis/target/p703`.

### Reproduction

Run from the worktree in PowerShell. The probe and corpus runner leave their manifests, before/after hashes, raw bit captures and summaries in the ignored output directory.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$runtime = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable'
$oracle = 'luminexis/crates/lx-camdata/oracle'
$out = 'luminexis/target/p703'
$corpora = @(
  'bench/work/corpus',
  'C:/Dev/LUMINEXIS_data/corpus/rawspeed',
  'C:/Dev/LUMINEXIS_data/corpus/libraw/cr3'
)
$env:PATH = "$runtime/bin;C:/msys64/ucrt64/bin;$env:PATH"
& $py "$oracle/build.py" $dt $runtime $out
cargo --offline fmt --manifest-path luminexis/Cargo.toml -p lx-camdata -- --check
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-camdata
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-camdata
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-camdata --examples
foreach ($n in @(1, 8)) {
  & $py "$oracle/run.py" $runtime $out @corpora --workers $n
  & $py "$oracle/run.py" $runtime $out @corpora --workers $n --native luminexis/target/release/examples/compare.exe

  New-Item -ItemType Directory -Force "$out/edges-config-$n","$out/edges-cache-$n" | Out-Null
  & "$out/capture.exe" "$runtime/share/darktable" "$out/edges-config-$n" "$out/edges-cache-$n" $n --edges |
    Set-Content -Encoding utf8 "$out/edges-oracle-$n.tsv"
  & ./luminexis/target/release/examples/compare.exe "$out/edges-oracle-$n.tsv" --edges
}

& $py "$oracle/raster.py" "$out/rasters" tools/module_oracle/dtcfg/color/in/p407d-matrixless-rgb.icc
foreach ($n in @(1, 8)) {
  & $py "$oracle/run.py" $runtime "$out/raster-gate" "$out/rasters" --workers $n --capture "$out/capture.exe"
  & ./luminexis/target/release/examples/raster_profiles.exe "$out/raster-gate/oracle-$n.tsv"
}
```

The crate test suite passed five tests in debug and release covering decoded camera precedence, fine tuning, unknown DNG illuminants, raster profile precedence, and Lensfun and embedded lens inputs.

### Speed

Lookup medians cover five batches of 9,000 queries. Each query resolves camera identity, first WB row, and the selected noise profile. Startup and disk reads are outside the lookup timings. All batches produced the same integer checksum, `13810773138000`. These are host metadata operations with no OpenCL path. Corpus wall times include different work in the oracle and native drivers and are recorded as run times only.

| Measurement | Workers | Shipped darktable | Native Rust | Lookup speedup |
|---|---:|---:|---:|---:|
| Metadata lookup batch | 1 | 783.200 ms | 5.481 ms | 142.9× |
| Metadata lookup batch | 8 | 702.188 ms | 5.139 ms | 136.6× |
| Corpus driver, 104 photos | 1 | 10.942 s | 8.409 s | |
| Corpus driver, 104 photos | 8 | 9.013 s | 6.223 s | |

## Remaining integration and coverage

- WP5 owns the app route and supplies the service with EXIF metadata, decoder flags, ICC availability, and the deployed Lensfun database location. Bridge-owned import and history still supply the app's inputs. The native lens adapters passed a synthetic integration test. The shared bridge runtime lacks a staged Lensfun XML database, so this gate has no corpus-wide Lensfun parameter comparison.
- The nine shared decoder rejects still need decoder work. RawSpeed reports missing support for the CHDK ELPH 180 and Hasselblad Lunar, checks rejecting the X-S10 and X-T30 III compressed RAF headers, unsupported Leaf JPEG and two IIQ Sv2 payloads, unsupported Sony compression 32766, and unsupported Sony photometric interpretation 6. Their camera lookups and fallback profiles are covered.
- AVIF/HEIF CICP and ICC precedence is covered by a crate test with explicit metadata inputs. The requested photo roots contain RAW files, and the synthetic raster gate exercises PNG and PFM. Full-format import and subsequent ICC transforms belong to the format and colorin pipeline integration.

## Proposed STATUS row

| P7-03 | Native camera and profile data | `lx-camdata` resolves camera identity, color matrices, white-balance presets, noise profiles and input profiles against darktable 5.6.2. All 104 corpus identity and profile decisions matched at one and eight workers. The gate also matched 95 standard matrices, 13 embedded DNG matrices, and nine decoder rejections. App integration is tracked in WP5. |

## Proposed README text

The native camera data service resolves camera aliases, RAW and DNG color matrices, white-balance presets, ISO-dependent noise profiles, and input profile defaults. Its corpus gate matches darktable 5.6.2 at one and eight workers, including missing presets and profiles. It uses the native Lensfun and embedded lens correction ports.
