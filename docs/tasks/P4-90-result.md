# P4-90 RawSpeed performance

## Results

At eight workers, in-memory decode was 11.3% faster than Part 1 across the 79 successful decodes. It took 1.29× the archive time in aggregate. Olympus was effectively tied with the archive and nine folders remained slower. All 264 corpus comparisons passed.

The Rust decoder shares the bundled camera database across calls through a process-wide lazy cache. Each handle still supports local camera overrides. Custom XML loads retain their existing behavior.

The previous fresh-process benchmark showed a 28.3% improvement over the original Rust port and a 1.79× ratio to the shipped archive at eight workers. Stage timing identifies dump serialization as the largest cost outside decode in the Rust tool before this pass.

The changes keep pixel and metadata arithmetic intact. Sony reads standalone maker-note directories directly from their original buffers. Fujifilm's SuperCCD rotation uses cache-sized tiles, and compressed Fujifilm strips use contiguous static worker ranges. The bit pump keeps MSB bits in the same alignment as upstream RawSpeed. Hasselblad reads paired residuals from the shared cache, Canon specializes its supported JPEG component layouts, and Panasonic V8 resolves short Huffman symbols and their residuals in one lookup. Fixed four-sample groups replace per-sample bit reads for byte-packed 10- and 14-bit rows. Bad-pixel interpolation skips map bytes with no marked pixels.

The dump writer reuses a fixed row buffer and writes little-endian sample bits in place. Its speedup affects the oracle tooling.

## Stage timings

The probes run whole decodes in process. Each invocation loads the database and reads one source file, then reuses the database and in-memory bytes for three decodes. The first decode primes process caches. The other two supply timing samples. At eight workers, the runner took three interleaved rounds on an Intel Core i9-13900K, with `LX_THREADS` and `OMP_NUM_THREADS` set to the same value. Each table entry sums per-file medians in milliseconds, shown as archive / final Rust. This stage table includes the nine typed rejections.

Camera XML is the cold database initialization. Rust parses embedded XML, while the archive reads and parses that same content from disk. File read measures a warmed filesystem cache. Parse / metadata includes decoder dispatch, camera support checks, and post-decode metadata operations such as SuperCCD rotation. Decompress covers `decode_raw` / `decodeRaw`, including output allocation and bad-pixel handling. Dump includes serialization and close to the Windows null device.

Across all folders, Rust dump time fell from 4,710 ms to 362 ms. Archive dump time was 250 ms. The final Rust file-read total was 1,023 ms versus 979 ms for the archive. Cold database initialization totaled 1,160 ms for Rust and 698 ms for the archive across 88 fresh processes. In the app, repeated calls to `CameraMetadata::bundled()` share the parsed database through a reference-counted handle.

| Corpus folder | Files | Camera XML | File read | Parse / metadata | Decompress | Dump |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| canon | 10 | 63.51 / 86.65 | 61.69 / 49.54 | 0.44 / 0.28 | 285.31 / 393.74 | 8.01 / 19.12 |
| dng | 10 | 63.01 / 106.59 | 107.48 / 108.76 | 0.70 / 0.37 | 431.36 / 548.04 | 18.66 / 37.33 |
| fujifilm | 10 | 76.76 / 115.56 | 90.48 / 93.24 | 25.72 / 26.00 | 444.96 / 575.74 | 7.01 / 26.53 |
| nikon | 10 | 75.30 / 108.76 | 61.31 / 63.76 | 0.69 / 0.59 | 386.93 / 583.60 | 5.24 / 27.79 |
| olympus | 5 | 38.95 / 66.02 | 62.34 / 65.05 | 0.42 / 0.26 | 411.88 / 411.42 | 3.98 / 20.37 |
| other | 6 | 52.74 / 100.02 | 121.73 / 138.40 | 0.42 / 0.35 | 352.00 / 558.16 | 6.36 / 41.38 |
| panasonic | 10 | 90.68 / 159.24 | 159.26 / 159.38 | 1.09 / 0.60 | 822.21 / 915.87 | 82.27 / 65.44 |
| pentax | 7 | 68.02 / 128.67 | 109.42 / 113.02 | 0.69 / 0.48 | 560.85 / 718.79 | 6.89 / 46.91 |
| samsung-phaseone | 10 | 94.39 / 162.58 | 125.18 / 146.19 | 0.85 / 0.43 | 1435.76 / 1924.39 | 106.64 / 52.13 |
| sony | 10 | 74.36 / 125.47 | 80.47 / 85.68 | 0.88 / 0.82 | 174.71 / 254.45 | 5.14 / 24.88 |

## In-memory decode

These times cover bytes in memory through a completed `RawImage`, with the camera database already loaded. They include dispatch, support checks, decompression, and metadata. The table counts successful decodes only. The 16-worker run used two interleaved rounds on the same host. Values are milliseconds.

| Corpus folder | Decodes | Archive (8) | Part 1 (8) | Final Rust (8) | Final / archive (8) | Archive (16) | Final Rust (16) | Final / archive (16) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| canon | 9 | 285.73 | 466.52 | 394.03 | 1.38× | 356.26 | 494.07 | 1.39× |
| dng | 10 | 432.17 | 710.82 | 548.42 | 1.27× | 501.30 | 621.03 | 1.24× |
| fujifilm | 8 | 470.67 | 680.61 | 581.87 | 1.24× | 347.44 | 436.30 | 1.26× |
| nikon | 10 | 387.65 | 569.99 | 584.19 | 1.51× | 443.26 | 683.63 | 1.54× |
| olympus | 5 | 412.31 | 432.18 | 411.67 | 1.00× | 372.73 | 366.32 | 0.98× |
| other | 6 | 352.43 | 647.70 | 558.52 | 1.58× | 278.11 | 431.19 | 1.55× |
| panasonic | 10 | 823.34 | 1203.65 | 916.54 | 1.11× | 683.10 | 683.64 | 1.00× |
| pentax | 7 | 561.81 | 699.32 | 719.29 | 1.28× | 483.32 | 650.78 | 1.35× |
| samsung-phaseone | 7 | 1435.37 | 2043.64 | 1924.77 | 1.34× | 1162.30 | 1464.12 | 1.26× |
| sony | 7 | 175.34 | 322.10 | 255.21 | 1.46× | 150.53 | 215.20 | 1.43× |
| **Total** | 79 | 5336.82 | 7776.54 | 6894.50 | 1.29× | 4778.35 | 6046.28 | 1.27× |

Nikon and Pentax took about 3% longer than Part 1 in the eight-worker run. At sixteen workers, Olympus was 1.7% faster than the archive and Panasonic was effectively tied.

## Verification

The Rust debug and release suites each passed 52 tests. The archive gate passed **264 of 264 comparisons** over the 88-file corpus at 1, 8, and 16 workers, including 79 bit-exact decodes and nine matching typed rejections at each worker count. Every corpus compare and benchmark hashed each photo before and after reading it.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$port = 'ports/lx-rawspeed'
$corpus = 'C:/Dev/LUMINEXIS_data/corpus/rawspeed'
& "$port/oracle/build-archive.ps1"
cargo test --offline --all-targets --manifest-path "$port/Cargo.toml"
cargo test --offline --release --manifest-path "$port/Cargo.toml"
cargo build --offline --release --examples --manifest-path "$port/Cargo.toml"
foreach ($family in Get-ChildItem $corpus -Directory) {
    & "$port/oracle/compare_family.ps1" -Folder $family.FullName -Workers 1,8,16
}
& C:/msys64/ucrt64/bin/python.exe -B "$port/oracle/benchmark_stages.py" $corpus `
    --workers 8 --rounds 3 --baseline "$port/target/p490/stage-baseline.exe"
& C:/msys64/ucrt64/bin/python.exe -B "$port/oracle/benchmark_stages.py" $corpus `
    --workers 16 --rounds 2
```

The Part 1 timing executable was built with the same probe before the decoder changes. Both oracle modes link the shipped darktable 5.6.2 archive at `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a` (SHA-256 `f6d06063c0dc7a8716148b4aef00716a9f844e07da3e0272fb91b8362a369170`). Both timing drivers used the crate's bundled XML content. The copy matches the shipped XML after normalizing line endings. The CPU-only decoder has no OpenCL path.

SHA-256 matched across 1, 8, and 16 workers for all 88 Rust dump triplets. The synthetic oracle suites also passed at 1 and 8 workers. DNG passed 152 comparisons over 76 fixtures. Olympus passed 64 cases, Pentax 63, Panasonic 64, and Sony 16.

```powershell
$env:PATH = "C:/msys64/ucrt64/bin;$env:PATH"
$python = 'C:/msys64/ucrt64/bin/python.exe'
& $python -B "$port/oracle/compare_dng.py" synthetic
& $python -B "$port/src/decoders/orf/oracle_tests.py"
& $python -B "$port/src/decoders/pef/oracle_tests.py"
& $python -B "$port/src/decoders/pana_oracle_tests.py"
& $python -B "$port/target/p490/part2-sony-synthetic.py"
```

The Sony runner calls `fixtures()` and `verify_case()` from `oracle/sony_gate.py` directly because the legacy manifest expected by its CLI is absent in this worktree. The full Sony corpus was checked by `compare_family.ps1`.

## Remaining work

- **Canon, Nikon, Pentax, and Hasselblad.** The largest deltas within these folders include the EOS D30 CRW, both lossless Z fc NEFs, the 645D PEF, and the H3D 3FR. Their entropy streams carry forward bit position and predictor state. Row-level parallelism needs validated restart or checkpoint state. The remaining serial kernels need instruction-level profiles to distinguish refill, prefix lookup, and predictor costs.
- **DNG and Fujifilm.** The Leica M10-R lossless DNG and the X-E5 and X-T4 lossless RAFs still dominate their respective gaps. The existing tile and strip boundaries already provide parallel work. Additional concurrency needs verified independent segments within those streams, or direct writes from Fuji strips into disjoint row slices while preserving the existing error behavior.
- **Panasonic and Samsung.** Older Leica RWLs still carry most of the measured Panasonic deficit. The NX1 and NX500 SRWs dominate the Samsung and Phase One folder deficit. The older Panasonic packet path and Samsung motion and residual loops need instruction-level measurements before further changes. Samsung row prediction and entropy alignment prevent an independent row split.
- **Sony.** The ZV-E10M2, DSLR-A200, and A7R III account for most of the gap. ARW1 writes in column order and carries its predictor across samples. The other two require a profile of the packed-row and image-allocation paths to determine how much time goes to unpacking versus memory traffic.

Raw benchmark samples and verification logs are under `ports/lx-rawspeed/target/p490/`.
