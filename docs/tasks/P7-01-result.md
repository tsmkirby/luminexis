# P7-01 Native settings and history model

**Status: Partial.** `lx-history` implements native settings and history for WP5. Raster and XMP fixtures match the shipped darktable 5.6.2 state byte-for-byte. The full corpus gate remains open because the RAW comparison needs Color Calibration defaults from the oracle and the shipped decoder rejects 12 inputs.

## Delivered

- The Windows x64 settings ABI includes 93 module identities and versions, numeric field definitions, default operation and blend bytes, enabled flags and five built-in order tables. Custom text orders and binary order presets preserve operation instance identities.
- `History::load`, `History::load_import`, `History::defaults` and `History::effective` expose chronological rows and pipeline state to WP5. The model supports bridge-style add, enable and numeric writes, plus instance insertion, an active cursor and undo-tail truncation. `ImageMetadata`, `LensMatch` and version-checked `DefaultOverrides` provide the camera/profile boundary.
- Default history and preset selection include the shipped sigmoid scene-referred, legacy display-referred and no-workflow registrations. Matching uses original or normalized camera names, lens, inclusive ISO/exposure/aperture/focal ranges, format and monochrome exclusions, user precedence and separate order presets. The pinned tree has no general `data/presets.json`. Bundled data comes from module registration, `wb_presets.json` and the existing noise profile port.
- Read-only XMP import supports v4/v5 RDF sequences, cursor, custom order, multiple instances and hex or compressed blobs. Migrations cover Exposure v2–6, Flip v1, Raw Prepare v1, Sigmoid v1–2 and Profiled Denoise v1–11. Profiled Denoise reuses the existing native port. Unavailable operation migrations are reported through `import_issues()`.
- The crate's production dependency tree is native Rust. The workspace manifest and lockfile register the crate. The isolated offscreen oracle in `lx-history/oracle` links the shipped S4 library. The verification DLL remained unmodified, as checked by fingerprint before and after the public bridge smoke test.

## Verification

Run from the workspace root with the S4 source and build at `C:/Dev/LUMINEXIS/spikes/s4_dt_build`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$python = 'C:/msys64/ucrt64/bin/python.exe'
$oracle = 'luminexis/crates/lx-history/oracle'
$compare = 'luminexis/target/release/examples/compare_oracle.exe'
cargo test --offline --locked --manifest-path luminexis/Cargo.toml -p lx-history
cargo clippy --offline --locked --manifest-path luminexis/Cargo.toml -p lx-history --all-targets -- -D warnings
cargo tree --offline --locked --manifest-path luminexis/Cargo.toml -p lx-history -e normal
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-history --example compare_oracle
& C:/msys64/usr/bin/bash.exe "$oracle/build.sh" /c/Dev/LUMINEXIS/spikes/s4_dt_build target/p701
foreach ($workers in 1, 8) {
  & $python -B "$oracle/run.py" --workers $workers
  & $python -B "$oracle/run.py" --workers $workers --raster-only
  & $compare "target/p701/raster-$workers.tsv"
  & $compare "target/p701/matrix-$workers.tsv"
  & $compare "target/p701/matrix-$workers.tsv" --resolved-camera
}
& $python -B "$oracle/invariance.py"
& $python -B "$oracle/bridge_smoke.py"
```

- Cargo passed six tests with zero ignored. Clippy passed with warnings denied. The tests cover registry/order round trips, exact writes, multiple instances and the cursor, preset matching, alternate workflow registration, monochrome metadata and XMP legacy import. The dependency tree contains no `lx-dtbridge`.
- The matrix captured 124 files at each worker count. It covered four `bench/work/corpus` RAWs, 88 RawSpeed RAWs, 14 LibRaw RAWs, 12 other external corpus RAWs and six generated images. The generated inputs were one JPEG, an RGB TIFF, a single-channel grayscale TIFF and three JPEGs with sidecars. The sidecars exercised compressed blend parameters, Exposure v2 migration and a deliberately reordered pipeline with an inactive second instance. All 124 photo SHA-256 values agreed before and after both captures.
- The raster/XMP gate passed at each worker count. All 24 snapshots and 559 per-instance defaults matched. Each image contributes one load and three snapshots after adding Sharpen, disabling Sharpen and writing `amount = 1.375`. The comparator checks chronological rows, cursor, pipeline order, identities, versions, enabled bits, operation and blend bytes, names and name-edit flags. The shipped preset labels and pre-load auto-apply flag provide the preset decision evidence for these fixtures.
- The default full-matrix comparison matched 24/496 snapshots at each worker count. All 472 differing snapshots differed only in `channelmixerrgb` parameters, across 118 RAWs. Exactly 118 of 11,533 per-instance defaults differed. `--resolved-camera` supplies the oracle's five Color Calibration values to the typed camera boundary. That mode matched 496/496 snapshots and 11,533/11,533 defaults at each worker count. Both matrix modes exit 1 because the decoder rejected 12 inputs that still exposed develop history. The camera-boundary comparison verifies state assembly and serialization with supplied camera values.
- The darktable state streams at one and eight workers shared SHA-256 `5232ca053b06571d1b541bf22967c4982a42d217f9853a197c2d1776624b910c`. The stream includes all 46,132 order entries and all 5,661 history rows. The separate strict metadata check found 13 differences in the fourth double of the D65 multiplier probe. The invariance command returns failure for those upstream differences.
- The staged bridge matched four isolated-oracle history snapshots on the unprofiled JPEG and read back `sharpen.amount = 1.375`. The isolated oracle used the same `libdarktable.dll` as the staged runtime, SHA-256 `CA14AA1FB650C9123F463485D9F0F7A482BAB2E81EFE39A68DCF13C2861EA456`. The JPEG and shared bridge DLL fingerprints agreed before and after the smoke test.

## Speed

Median microseconds, with 124 samples per worker count in the camera-boundary comparison. Rust starts with parsed metadata and a parsed sidecar when present. Darktable load includes develop setup and decoder work. Its edit timings include writes to the in-memory SQLite library. Equal-workload performance qualification remains open. History uses no OpenCL kernel.

| Operation | Rust on 1-worker capture | Darktable 1 worker | Rust on 8-worker capture | Darktable 8 workers |
| --- | ---: | ---: | ---: | ---: |
| Load history | 25.5 | 45,720 | 30.8 | 47,297 |
| Add Sharpen | 0.9 | 496 | 1.0 | 516 |
| Disable Sharpen | 0.2 | 308 | 0.3 | 315 |
| Write Sharpen amount | 1.0 | 298 | 1.2 | 308 |

## Remaining work and blockers

- **Native Color Calibration defaults.** Resolve the classifier from native camera matrices and white balance, then compare `illuminant`, `adaptation`, `x`, `y` and `temperature` byte-for-byte. Every RAW history in this matrix needs those fields. Profile detection, gain-map presence, sensor normalization and D65 multipliers enter the fixture comparison as oracle metadata classifications. WP2/WP3 must supply the same decisions natively for an end-to-end gate.
- **RAW decoding and monochrome qualification.** The shipped oracle returned `UNSUPPORTED_FORMAT` (3) on both Sigma X3Fs, the 8-bit Z 8 NEF, ELPH 180 CHDK CRW, X-S10 and X-T30 III RAFs, and Hasselblad Lunar ARW. It returned `UNSUPPORTED_FEATURE` (5) on Leaf Aptus 22 MOS, Credo 40 and IQ180 IIQs, and Sony ILCE-7M5 and ILME-FX2 ARWs. The installed decoder cannot supply usable image state for these captures. The corpus contains no RAW classified as monochrome by the oracle. Its monochrome RAW branch has a synthetic Rust metadata test.
- **Legacy and XMP coverage.** Remaining operation callbacks, blend migrations, pre-v4 layouts, legacy raw flip recovery and drawn masks need ports and oracle cases. The parser reports unsupported sidecar generations and drawn masks. Module field arrays beyond the captured scalar fields and indexed Channel Mixer fields need introspection coverage before qualifying arbitrary field edits.
- **Preset and instance edge cases.** The shipped comparison covers the default workflow and captures alternate workflow registrations. A DB-seeding oracle is needed for user preset ordering ties and alternate scene-referred tone-mapper histories. Multiple instances are verified by Rust mutations and imported XMP. A darktable edit scenario for creating fresh duplicate instances remains absent.
- **Lensfun and non-default preferences.** The staged oracle could not load its Lensfun DB. Embedded-correction defaults and EXIF-driven Lens settings matched that setup. Populated Lensfun DB selection and other non-default preferences require additional oracle captures.
- **Performance and worker verification.** State bytes match across the two worker counts. The varying fourth-lane D65 probe needs tracing before qualifying metadata invariance. Equivalent speed measurement needs timing around assembly independent of decode and equivalent treatment of persistence on both sides.

## Proposed STATUS row

| P7-01 | Native settings and history model | Partial | Rust registry, built-in orders, default presets, history edits and read-only v4/v5 XMP. 24/24 raster and sidecar snapshots match at one and eight workers. The 124-file state comparison matches with supplied camera adaptation values. Native Color Calibration defaults, decoder rejects and remaining legacy imports keep the full gate open. |

## Proposed README text

The native settings model tracks module order, defaults, presets and edits. It can import recent darktable XMP histories in read-only mode. The raster and sidecar fixtures match darktable 5.6.2 byte-for-byte. RAW parity still depends on native Color Calibration defaults and decoder coverage.
