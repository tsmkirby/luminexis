# P7-01 Native settings and history model

**Partial.** The native history and defaults gate passes on the full 124-input matrix at one and eight workers. Legacy operation migration coverage is incomplete. The corpus gate starts from the decoded image record. An end-to-end gate with the native importer supplying that record remains open.

## Delivered

- `lx-history` computes Color Calibration defaults from as-shot WB and the standard or embedded camera matrix. It uses the shipped Bradford, CCT and daylight/blackbody arithmetic, including the Intel packed reciprocal model used by darktable's camera-matrix inversion. The existing scene-referred preset expands the computed CAT16 parameters for matrix-capable inputs. The pipe illuminant and RGB adaptation cover monochrome images and instances where another module owns the CAT.
- The history model uses `lx-camdata` for D65 white balance, the bundled WB fallback table and input profile selection. It derives raw normalization and GainMap applicability from the buffer and opcode geometry. The corpus comparator supplies decoded metadata and checks the resulting operation bytes. It supplies zero module parameter overrides.
- The offscreen oracle generates legacy input blobs and calls the shipped migration dispatcher. `compare_legacy` checks the migrated bytes and rejection behavior through `History::load_import`. The fixture inventory covers 49 of the registry's 58 operations with a current version above 1, including two operations with no callback. It exercises three patterns per versioned layout.
- All 12 decoder rejects import with a valid library ID and a nonempty offscreen history. The Rust history model reproduces their fallback defaults, order, cursor and edits. The probe captures the original develop error and confirms the absence of a full-resolution pixel buffer.

## Verification

Run from the workspace root. The probe is a separate executable in `target/p701`. The staged `libdarktable.dll` matches the S4 build at SHA-256 `CA14AA1FB650C9123F463485D9F0F7A482BAB2E81EFE39A68DCF13C2861EA456`. No bridge DLL was built or staged. The production dependency tree contains no `lx-dtbridge`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$python = 'C:/msys64/ucrt64/bin/python.exe'
$oracle = 'luminexis/crates/lx-history/oracle'
$examples = 'luminexis/target/release/examples'
cargo test --offline --locked --manifest-path luminexis/Cargo.toml -p lx-history -p lx-camdata
cargo test --offline --locked --manifest-path ports/lx-op-channelmixerrgb/Cargo.toml --target-dir target/p701/channelmixerrgb-build
cargo clippy --offline --locked --manifest-path luminexis/Cargo.toml -p lx-history --all-targets --no-deps -- -D warnings
cargo tree --offline --locked --manifest-path luminexis/Cargo.toml -p lx-history -e normal
cargo build --offline --locked --release --manifest-path luminexis/Cargo.toml -p lx-history --examples
& C:/msys64/usr/bin/bash.exe "$oracle/build.sh" /c/Dev/LUMINEXIS/spikes/s4_dt_build target/p701
foreach ($workers in 1, 8) {
  & $python -B "$oracle/run.py" --workers $workers
  & $python -B "$oracle/run.py" --workers $workers --raster-only
  & $python -B "$oracle/run.py" --workers $workers --legacy
  & "$examples/compare_oracle.exe" "target/p701/matrix-$workers.tsv"
  & "$examples/compare_oracle.exe" "target/p701/raster-$workers.tsv" --raster-only
  & "$examples/compare_legacy.exe" "target/p701/legacy-$workers.tsv"
}
& $python -B "$oracle/invariance.py"
```

- **Full matrix.** At each worker count, 124/124 inputs, 496/496 snapshots, 11,533/11,533 per-instance defaults, and all 411 defined D65 multiplier lanes match bit-for-bit. The four snapshots per image cover load, add Sharpen, disable Sharpen, and write `amount = 1.375`. Each run hashed all 124 photos before and after the oracle read and verified all hashes. Each separate raster run verified six unchanged hashes and matched 24/24 snapshots and 559/559 defaults.
- **Worker invariance.** The state stream contains 46,132 order entries, 5,661 history rows, and 12 full-mipmap rejection records. It is byte-identical at both worker counts with SHA-256 `c3970abc1bbbaf4d76d388a57009dcd85bcc406143f9ce014ce703c490662249`. The strict metadata diagnostic still exits 1 for 13 differences, all in the fourth double of the embedded-matrix D65 probe. The shipped C helper leaves that row uninitialized. The native helper uses a zero matrix row for this absent calibration. The corpus takes the as-shot fourth WB coefficient on valid camera WB paths.
- **Legacy.** At each worker count the same 127 layouts yielded 381 records, including 351 successful oracle conversions and 30 rejections. Rust matched 349 successful conversions and all 30 rejections. The two mismatches are the nonzero patterns for the compact 296-byte Profiled Denoise v9 layout. The 416-byte v9 layout matches for all three patterns. The versioned fixture streams are identical at one and eight workers with SHA-256 `ece5899ee88b73921b25bcdff0b93f9fdb3f9537b47b817d505f8c894cf9cf7d` over the migration records joined by newlines. The strict legacy comparator exits 1 and reports both mismatches.
- **Rust suites.** Six history tests, five camera-data tests, and 17 Color Calibration tests passed, with zero ignored. The Color Calibration suite includes CPU stage captures, existing OpenCL gap checks and the serial/banded invariance test. A dependency-inclusive Clippy run stops on seven existing `excessive_precision` diagnostics in the generated camera table. The history lint command above passed with warnings denied. The initial unguarded legacy probe intermittently raised a Windows access violation in the Profiled Denoise fixtures. The guarded runs completed at both worker counts. No command reached the ten-minute timeout.

## Decoder rejects

All 12 inputs have RAW fallback flags, zero CFA and sensor levels, a valid imported image ID and an 11-row active history. The ordered enabled rows are `rawprepare`, `demosaic`, `colorin`, `colorout`, `gamma`, `temperature`, `highlights`, `channelmixerrgb`, `exposure`, `flip` and `sigmoid`. The repeat blocking full-mipmap lookup returns a null buffer, with width, height and repeat-lookup status all zero. The develop image record retains the error below. Adding Sharpen advances the history cursor to 12 and subsequent edits retain that cursor. All 48 rejection-case snapshots and 1,116 default records are included in the exact matrix comparison at each worker count.

| Develop load status | Corpus inputs |
| --- | --- |
| 3 `UNSUPPORTED_FORMAT` | Sigma DP0 Quattro X3F, Sigma DP1 X3F, Nikon Z 8 8-bit NEF, Canon PowerShot ELPH 180 CHDK CRW, Fujifilm X-S10 RAF, Fujifilm X-T30 III RAF, Hasselblad Lunar ARW |
| 5 `UNSUPPORTED_FEATURE` | Leaf Aptus 22 MOS, Leaf Credo 40 IIQ, Phase One IQ180 IIQ, Sony ILCE-7M5 ARW, Sony ILME-FX2 ARW |

## Speed

Median microseconds over 124 samples per worker count. Rust load starts with a parsed image record and optional parsed sidecar. Darktable load includes full decode and develop setup. Darktable edits write to its in-memory SQLite library. These timings establish the measured boundaries. An equivalent-workload comparison requires a separate darktable timing boundary around settings assembly and edits with matched persistence. History has no OpenCL kernel.

| Operation | Rust on 1-worker capture | Darktable 1 worker | Rust on 8-worker capture | Darktable 8 workers |
| --- | ---: | ---: | ---: | ---: |
| Load history | 26.5 | 54,278 | 20.4 | 54,707 |
| Add Sharpen | 0.8 | 524 | 0.7 | 508 |
| Disable Sharpen | 0.2 | 327 | 0.2 | 310 |
| Write Sharpen amount | 1.2 | 306 | 1.1 | 300 |

## Remaining work and blockers

- **Native end-to-end ingestion.** The history gate still receives decoder metadata captured by the oracle, including EXIF fields, RAW flags, WB words, camera matrices and decoder-error records. A native importer with the full RAW and raster metadata contract must supply these from the source photos and classify the 12 rejects. The corpus contains no monochrome RAW classified as such by darktable. Populated Lensfun is also unqualified because the staged oracle has no Lensfun database.
- **Profiled Denoise v9.** The shipped callback copies 416 bytes even when the stored legacy blob is 296 bytes, then reads offsets from the larger layout. The fixture uses zero guard bytes to keep the read within the allocation. Native history preserves the compact layout's four curves and control fields. Byte parity for nonzero 296-byte blobs requires a decision about this undefined upstream read and the historical compact interpretation.
- **Remaining operation callbacks.** `colorbalancergb`, `colorzones`, `filmicrgb` and `watermark` still need verified historical layout fixtures and per-version conversion code. `invert` needs the four-channel camera-matrix path and a matching 4Bayer oracle case. `colorequal` leaves the final hue-shift word uninitialized and `colorchecker` leaves slots 24 through 48 uninitialized in each patch array, so deterministic native rules need agreement. `retouch` needs versioned shape-array fixtures and `spots` needs a mask-aware oracle and history importer.
- **Broader XMP and workflow coverage.** Blend migrations, pre-v4 sidecars, drawn masks and older flip metadata remain open. Tone-mapper preferences, user preset ordering ties, and GUI CAT ownership across duplicate Color Calibration instances need seeded oracle cases. Current corpus captures use the shipped sigmoid scene-referred configuration, and the alternate workflows are covered by native tests and previously captured preset registrations.
- **Equal-workload timing and metadata invariance.** The current load and edit timings include different work on the two implementations. Strict cross-worker metadata parity also needs an upstream definition of the fourth D65 multiplier for an embedded three-row matrix.

## Proposed STATUS row

| P7-01 | Native settings and history model | Partial | All 496 history snapshots and 11,533 defaults match darktable 5.6.2 at one and eight workers from decoded metadata, including fallback histories for 12 decoder rejects. Native import integration and remaining legacy migrations are open. |

## Proposed README text

The native settings and history model computes module defaults, camera white balance and Color Calibration, applies presets, and tracks edit order. It imports recent darktable XMP histories in read-only mode. On 124 RAW and raster fixtures, native history and defaults match darktable 5.6.2 byte-for-byte from decoded metadata, including the fallback history for 12 inputs without full-resolution pixels.
