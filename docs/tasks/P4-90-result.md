# P4-90 RawSpeed performance

The native decoder passed all 264 archive comparisons and produced identical dumps at 1, 8, and 16 workers. Across the 79 successful decodes, Rust used 7.3% less time than Part 2 at 8 workers and 6.2% less at 16. In-memory decode ran at 0.85× and 0.83× the shipped archive's speed, respectively. Olympus and Panasonic met the archive timing at both worker counts. Eight folders remain below parity.

## Decoder changes

- The shared bit pump keeps RawSpeed's 64-bit cache and 32-bit refill. JPEG tests each incoming word for stuffing and marker bytes, then uses the byte-wise path when needed. The fixed-order readers retain their original buffer limits, zero padding, and stream positions. Validated bit widths and bounded unary prefixes use the shared cache directly in Nikon, Samsung, Sony ARW1, and Phase One IIQ.
- The shared 11-bit Huffman LUT packs the payload, resolved flag, and consumed length in the layout used by RawSpeed's `PrefixCodeLUTDecoder`. A short difference and its code consume one table access and one skip. Longer residuals read their bits from the filled cache. A canonical table miss starts at the first length the LUT could not resolve. The value-only and DNG length-16 paths retain their original semantics.
- Lossless JPEG dispatches once by MCU shape, predicts over fixed-size sample arrays, and handles partial MCUs separately. CR2 splits output spans at predictor resets. CRW writes block differences to prevalidated row spans. Nikon and Pentax update paired predictors without pixel-index checks in the full-pair loop. Nikon and Sony correction use fixed-length sample tables.
- Large full-width byte-packed integer tiles split into disjoint row bands under the existing worker setting. Small and partial-width tiles retain the same serial unpacking. DNG lossless tiles, Fuji strips, Sony ARW2 rows, and Phase One IIQ rows already had parallel dispatch. This pass adds no `unsafe`, changes no public API, and adds no app dependency.

The source reference is the darktable 5.6.2 vendored RawSpeed tree under `spikes/s4_dt_build/src/src/external/rawspeed/src/librawspeed`. The principal paths are `bitstreams/BitStreamerJPEG.h`, `codes/PrefixCodeLUTDecoder.h`, `codes/PrefixCodeLookupDecoder.h`, `decompressors/LJpegDecompressor.cpp`, and the corresponding format decompressors. `fuji_decompressor.rs` was left untouched.

## In-memory decode

The probe times bytes in memory through `RawImage` decode and metadata with the camera database loaded. File I/O, camera XML parsing, and dumping are excluded. Both runs on the Intel Core i9-13900K use two interleaved rounds with archive, pre-change Rust, and final Rust. Each invocation performs three decodes of the same in-memory bytes. The first primes the caches, and the other two supply timing samples. Each folder sums per-file medians over successful decodes. The speed column divides archive time by final Rust time, so 1.00× is parity.

| Corpus folder | Decodes | Archive 8 (ms) | Part 2 Rust 8 (ms) | Final Rust 8 (ms) | Speed 8 | Archive 16 (ms) | Part 2 Rust 16 (ms) | Final Rust 16 (ms) | Speed 16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Canon | 9 | 353.12 | 489.03 | 444.75 | 0.79× | 336.95 | 476.70 | 434.36 | 0.78× |
| DNG | 10 | 458.31 | 562.12 | 479.38 | 0.96× | 472.19 | 567.74 | 491.39 | 0.96× |
| Fujifilm | 8 | 475.21 | 574.92 | 561.44 | 0.85× | 307.07 | 402.16 | 396.38 | 0.77× |
| Nikon | 10 | 387.94 | 580.84 | 491.97 | 0.79× | 329.24 | 503.94 | 415.09 | 0.79× |
| Olympus | 5 | 339.71 | 338.02 | 332.44 | 1.02× | 286.05 | 268.62 | 279.42 | 1.02× |
| Other | 6 | 272.74 | 453.96 | 409.76 | 0.67× | 242.46 | 379.76 | 377.23 | 0.64× |
| Panasonic | 10 | 618.30 | 652.86 | 614.02 | 1.01× | 485.81 | 480.73 | 470.10 | 1.03× |
| Pentax | 7 | 374.82 | 510.41 | 512.78 | 0.73× | 358.46 | 504.36 | 489.76 | 0.73× |
| Samsung and Phase One | 7 | 955.05 | 1176.75 | 1114.11 | 0.86× | 1155.23 | 1478.53 | 1407.62 | 0.82× |
| Sony | 7 | 157.63 | 220.67 | 191.74 | 0.82× | 130.61 | 200.19 | 177.28 | 0.74× |
| **Total** | 79 | 4392.84 | 5559.59 | 5152.37 | 0.85× | 4104.09 | 5262.73 | 4938.63 | 0.83× |

Compared with the interleaved Part 2 baseline, the largest relative improvements were in Nikon and DNG at both worker counts. Pentax took 0.5% longer at 8 workers, and Olympus took 4.0% longer at 16.

## Verification

- Debug and release suites passed **52 tests each**. Formatting checks passed on all edited Rust files.
- The final release example passed **264 of 264** archive comparisons over 88 files at 1, 8, and 16 workers. Each worker count produced 79 bit-exact decoded images with matching metadata and nine matching typed rejections. SHA-256 matched across the three Rust dumps for all **88 files**.
- Synthetic suites at 1 and 8 workers passed 152 DNG comparisons over 76 fixtures, 64 Olympus cases, 63 Pentax cases, 64 Panasonic cases, and 16 Sony cases. The Sony driver calls the fixture API directly because the legacy manifest used by its CLI is absent from this worktree.
- The corpus gate and timing runs hashed each source photo before and after use. The existing `archive_dump.exe` links the shipped darktable 5.6.2 `librawspeed.a` from `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/`. The archive SHA-256 is `f6d06063c0dc7a8716148b4aef00716a9f844e07da3e0272fb91b8362a369170`. The comparator and archive use the same camera XML content. RawSpeed decoding is CPU-only.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$port = 'ports/lx-rawspeed'
$work = "$port/target/p490"
$corpus = 'C:/Dev/LUMINEXIS_data/corpus/rawspeed'
$python = 'C:/msys64/ucrt64/bin/python.exe'

cargo test --offline --all-targets --manifest-path "$port/Cargo.toml" --target-dir "$work/final-build"
cargo test --offline --release --manifest-path "$port/Cargo.toml" --target-dir "$work/final-build"
cargo build --offline --release --examples --manifest-path "$port/Cargo.toml" --target-dir "$work/final-build"
& $python -B "$work/part3-final-gate.py"

$env:PATH = "C:/msys64/ucrt64/bin;$env:PATH"
Remove-Item Env:LX_THREADS -ErrorAction SilentlyContinue
Copy-Item "$work/final-build/release/examples/compare_image.exe" "$port/target/release/examples/compare_image.exe"
& $python -B "$port/oracle/compare_dng.py" synthetic
& $python -B "$port/src/decoders/orf/oracle_tests.py"
& $python -B "$port/src/decoders/pef/oracle_tests.py"
& $python -B "$port/src/decoders/pana_oracle_tests.py"
& $python -B "$work/part2-sony-synthetic.py"

foreach ($w in 8,16) {
    & $python -B "$port/oracle/benchmark_stages.py" $corpus --workers $w --rounds 2 `
        --baseline "$work/part3-baseline.exe" --rust "$work/final-build/release/examples/compare_image.exe"
}
```

The pre-change executable was built in this worktree with the same release example and saved as `part3-baseline.exe` before editing. The corpus driver uses the same archive dump and Rust compare commands as `oracle/compare_family.ps1 -Workers 1,8,16`, adds a ten-minute subprocess timeout, and compares Rust dump hashes in the same run. Logs and raw samples are under `ports/lx-rawspeed/target/p490/` with the `part3-final-` prefix.

## Remaining performance work

- **Canon.** Below the archive at 8 and 16 workers. The largest per-file gap was 41.2 ms at 8 workers on `Canon_-_PowerShot_SX220_HS_-_CRW.CRW`. CRW block carry and CR2 frame-row predictors follow a single entropy stream. CR2 slice geometry supplies output coordinates without a bit offset or predictor checkpoint.
- **DNG.** Below the archive at 8 and 16 workers. The largest per-file gap was 52.5 ms at 16 workers on `Leica_-_M10-R_-_16bit_compressed_(3_2).DNG`. Lossless tiles already decode independently. A tile without validated restart intervals still has a serial predictor and bit position. A per-tile profile is needed to distinguish entropy cost from tile scheduling on the remaining slow files.
- **Fujifilm.** Below the archive at 8 and 16 workers. The largest per-file gap was 65.8 ms at 8 workers on `Fujifilm_-_X-E5_-_14bit_lossless_compressed_(3_2).RAF`. The lossless RAF path already splits work at independent strips. Additional concurrency needs restart state within strips or disjoint direct writes that preserve strip error handling.
- **Nikon.** Below the archive at 8 and 16 workers. The largest per-file gap was 42.3 ms at 8 workers on `Nikon_-_Z_fc_-_12bit_compressed_(Lossless)_(3_2).NEF`. The lossless NEF stream carries both predictors and bit position across rows. The corrected path also advances one dither state in sample order. The lossy table switch does not provide an independent restart point.
- **Other.** Below the archive at 8 and 16 workers. The largest per-file gap was 182.1 ms at 8 workers on `Hasselblad_-_H3D_-_16bit_(4_3).3FR`. Hasselblad alternates two Huffman lengths and their residuals in one stream. Row predictors reset, but the scan supplies no row offsets for independent decoding.
- **Pentax.** Below the archive at 8 and 16 workers. The largest per-file gap was 92.4 ms at 8 workers on `Pentax_-_645D_-_14bit_14bit_compressed_(4_3).PEF`. The entropy stream has no validated row offsets, and each row takes initial predictors from two rows above. The per-sample range checks guard corrupt streams.
- **Samsung and Phase One.** Below the archive at 8 and 16 workers. The largest per-file gap was 123.6 ms at 16 workers on `Samsung_-_NX1_-_14bit_(3_2).srw`. Samsung V2 rows are byte-aligned, but their offsets depend on decoding the previous line and their motion predictors can read the preceding two rows. Phase One IIQ already decodes independently by row.
- **Sony.** Below the archive at 8 and 16 workers. The largest per-file gap was 28.3 ms at 8 workers on `Sony_-_ZV-E10M2_-_12bit_(4_3).ARW`. ARW1 encodes samples in column order with one cumulative predictor. Packed and tiled Sony paths need per-file profiles to distinguish memory traffic and allocation from entropy decoding.

## Proposed STATUS row

| RAW decoding with RawSpeed | 264/264 archive comparisons across 88 files at 1, 8, and 16 workers, with 79 bit-exact decodes and nine matching typed rejections per worker count. All Rust dumps are identical across worker counts. | n/a | Shared camera database, chunked entropy decoding, parallel Fuji strips and lossless DNG tiles, and parallel unpacking of large byte-packed integer tiles. At 8 and 16 workers, in-memory decode is 0.85× and 0.83× the archive speed across 79 decodes. [Benchmark and verification](tasks/P4-90-result.md) |

## Proposed README text

- `lx-rawspeed` decodes RAW files natively with a shared camera database, lossy JPEG DNG support, and parallel decoding for lossless DNG tiles, Fujifilm strips, and large byte-packed row bands. The 88-file decoder corpus matches darktable 5.6.2 at 1, 8, and 16 workers. [Decode timings by camera family](docs/tasks/P4-90-result.md)
