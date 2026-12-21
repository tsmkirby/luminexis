# P4-90 RawSpeed performance pass

## Decoder changes

- RAF dispatches independent compressed Fujifilm strips in parallel. Workers own their predictors and output, the decoder commits completed strips in image order, and the CFA sample map is reused across strips. Predictor-row copies no longer allocate per row group.
- Lossless DNG JPEG tiles decode concurrently into disjoint output slices. The decoder clips edge tiles and preserves the first error in tile order. The common lossless JPEG decoder acquires output rows once per MCU row and retains restart and predictor order.
- The prefix decoder uses a compact lookup table and consumes already-buffered bits on the fast path. Canon, Nikon, Pentax and Hasselblad use that path. Olympus and Phase One also reuse validated cache widths. Sony ARW2 reads complete packets using fixed fields and retains the original dither order.
- Uncompressed 8- and 12-bit byte-packed rows and big-endian 16-bit rows use direct unpacking. Fixed-size groups and iterator loops let the compiler vectorize or unroll the unpacking in safe Rust.
- The internal worker setting honors `LX_THREADS`, then `OMP_NUM_THREADS`, then the process's available parallelism. This also controls the existing Sony, Panasonic, Phase One and Canon sRAW work. Implementation changes are confined to the decoder internals and oracle tooling.

## Exactness

The baseline and final releases each passed **264 of 264 comparisons** against the shipped darktable 5.6.2 `librawspeed.a`. The ten supplied corpus folders contain 88 files, with 79 successful decodes and nine matching typed rejections. The gate compared sample bytes and serialized metadata for every successful decode at each worker count. SHA-256 of each final Rust dump matched across 1, 8 and 16 workers, including the rejection dumps. Every corpus compare and benchmark checked the source photo hashes before and after reading them.

The archive comes from `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a`. The existing `archive_dump.exe` matched the executable in the main worktree, with SHA-256 `3e5add911efc0757cc0fdeb9e194db1da7db9045072aaa61ad5c3be656f24532`. Its build enables OpenMP. The RAW decoder is CPU-only.

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo test --offline --all-targets --manifest-path ports/lx-rawspeed/Cargo.toml
cargo test --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml
cargo build --offline --release --examples --manifest-path ports/lx-rawspeed/Cargo.toml
foreach ($family in Get-ChildItem C:/Dev/LUMINEXIS_data/corpus/rawspeed -Directory) {
    & ports/lx-rawspeed/oracle/compare_family.ps1 -Folder $family.FullName -Workers 1,8,16
}
$env:PATH = "C:/msys64/ucrt64/bin;$env:PATH"
C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/oracle/compare_dng.py synthetic
```

Both Rust test builds passed all 50 tests. The new DNG regression compares serial and parallel lossless decoding on a grid with both edges clipped. The existing DNG oracle passed 152 comparisons across 76 synthetic inputs at 1 and 8 workers. At the same worker counts, `orf/oracle_tests.py` passed 64 Olympus cases, `pef/oracle_tests.py` passed 63 Pentax cases, and `pana_oracle_tests.py` passed 64 Panasonic cases. Calling `fixtures()` and `verify_case()` from `oracle/sony_gate.py` passed 16 Sony cases.

## Wall time

The benchmark used release executables on an Intel Core i9-13900K with eight workers for both implementations. Each sample times the whole folder across sequential file invocations. Each tool starts a fresh process per photo, loads camera data, reads and decodes the image, and serializes the result to the Windows null device. The table reports the median of five runs with the archive, baseline Rust and final Rust interleaved. It measures process wall time, including serialization. Smaller values are faster.

| Corpus folder | Files | Archive (s) | Baseline Rust (s) | Final Rust (s) | Rust wall-time change | Final / archive |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| canon | 10 | 0.687 | 1.610 | 1.276 | −20.7% | 1.86× |
| dng | 10 | 1.572 | 4.294 | 3.060 | −28.7% | 1.95× |
| fujifilm | 10 | 0.777 | 3.869 | 1.384 | −64.2% | 1.78× |
| nikon | 10 | 0.714 | 1.554 | 1.381 | −11.1% | 1.94× |
| olympus | 5 | 0.571 | 1.092 | 0.904 | −17.2% | 1.58× |
| other | 6 | 0.492 | 1.466 | 0.986 | −32.7% | 2.00× |
| panasonic | 10 | 0.994 | 1.654 | 1.787 | +8.0% | 1.80× |
| pentax | 7 | 0.550 | 1.431 | 1.016 | −29.0% | 1.85× |
| samsung-phaseone | 10 | 1.318 | 2.240 | 1.882 | −16.0% | 1.43× |
| sony | 10 | 0.353 | 0.852 | 0.710 | −16.6% | 2.01× |
| **Sum of folder medians** | **88** | **8.026** | **20.062** | **14.386** | **−28.3%** | **1.79×** |

The rows follow the ten supplied corpus folders, several of which cover multiple decoder families. Nine folders improved over the Rust baseline, and all ten remained slower than the archive. Panasonic took 8.0% longer in the full run. A second five-round run of Panasonic alone reversed the result at 1.916 s final versus 2.099 s baseline and 0.999 s archive, so its before/after change is inconclusive.

At 16 workers, a separate five-round run interleaved the archive and final Rust release.

| Corpus folder | Archive (s) | Final Rust (s) | Final / archive |
| --- | ---: | ---: | ---: |
| canon | 0.695 | 1.322 | 1.90× |
| dng | 0.812 | 1.709 | 2.10× |
| fujifilm | 0.644 | 1.069 | 1.66× |
| nikon | 0.583 | 1.118 | 1.92× |
| olympus | 0.494 | 0.774 | 1.57× |
| other | 0.487 | 1.183 | 2.43× |
| panasonic | 0.978 | 1.532 | 1.57× |
| pentax | 0.594 | 1.168 | 1.96× |
| samsung-phaseone | 1.425 | 2.237 | 1.57× |
| sony | 0.380 | 0.803 | 2.11× |
| **Sum of folder medians** | **7.093** | **12.916** | **1.82×** |

```powershell
C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/oracle/benchmark_families.py `
    C:/Dev/LUMINEXIS_data/corpus/rawspeed `
    --baseline ports/lx-rawspeed/target/p490/baseline.exe --workers 8
C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/oracle/benchmark_families.py `
    C:/Dev/LUMINEXIS_data/corpus/rawspeed --workers 16
```

The baseline executable was saved from the release build before the changes. Baseline and final comparison logs, Rust dump hash results, synthetic results and benchmark samples are under `ports/lx-rawspeed/target/p490/`.

## Remaining work

- **Serial entropy streams.** CR2, compressed NEF, ORF, PEF and Hasselblad depend on the preceding entropy position and reconstruction state. Row boundaries alone cannot seed independent workers. Closing their residual gaps requires faster serial entropy kernels or a validated way to recover the exact bit and predictor state at split points.
- **DNG variants.** Deflate and VC-5 still use serial scheduling. VC-5 needs a Rust wavelet task graph and a real GoPro VC-5 corpus sample for a representative throughput gate. The upstream-compatible packed-integer unpacker can write horizontal tiles at column zero. Parallel scheduling for those tiles needs staging that preserves write order.
- **Fujifilm.** The largest remaining RAF deltas were the X-E5 and X-T4 lossless files. Predictor and gradient state are continuous within each strip, which limits concurrency to the available strips. Closing the gap requires reducing the serial cost of each strip.
- **Per-codec profiling.** The whole-process measurement combines camera XML parsing, file I/O, entropy, pixel reconstruction and dump serialization. A stage-level timing probe and instruction profile are needed to attribute the remaining gaps in Panasonic, Phase One/Samsung and Sony, and to choose kernels for explicit SIMD.
