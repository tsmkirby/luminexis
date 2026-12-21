# P4-90 Part 4 RawSpeed performance

Across 79 successful decodes, the native decoder runs at **1.070× the archive speed at 8 workers** and **1.027× at 16 workers**. It used 18.8% less time than the pre-Part 4 Rust build at 8 workers and 18.2% less at 16. Other, Sony, Fujifilm, DNG, and the combined Samsung and Phase One folder reached parity at both worker counts. The corpus passed all 264 archive comparisons, with identical Rust dumps across 1, 8, and 16 workers.

## Decoder changes and profile evidence

The stage probe times in-memory decode and metadata separately from file reads, camera XML parsing, and dump writes. Finer timers were compiled into a temporary copy under `target/p490/part4-profile-source` before the folder-specific changes. The function times below are warm samples at 8 workers during investigation. The speed table uses the release build without the finer timers.

- **Other.** Hasselblad 3FR spent 304–322 ms in the paired entropy loop. `HasselbladDecompressor::decompress` in the shipped object refills the MSB32 cache with scalar word loads, uses conditional moves for sign extension and the 65535 special case, and stores two predictor values. Rust extracts both residuals from one cache word and advances the cache once. Row predictors reset, but the scan carries one bit position across all rows.
- **Pentax.** The 645D spent 297–318 ms inside `PentaxDecompressor::decompress` in the warm profile. The shipped object uses a scalar Huffman loop with an 11-bit table and a range check on each predicted sample. The Rust paired loop uses a 14-bit table to resolve more prefix and residual combinations in one step. An x86-64 BMI2 variant is selected at runtime, with the same scalar loop available on other CPUs.
- **Sony.** ARW1 took 90–97 ms on the DSLR-A200. The C++ loop uses one scalar predictor and writes in column order. Rust still consumes that sequence, resolves short differences through an eight-bit table, and uses a 16-column buffer to write contiguous runs into the image. On the ZV-E10M2, lossless JPEG took 42 ms in the warm probe. Its workers now decode into their output bands directly, removing the intermediate full-width tile row and copy. The uncompressed ILCE-7RM3 spent 7–8 ms unpacking and about 14–15 ms allocating and setting up the image in the same probe.
- **Fujifilm.** The shipped `FujiDecompressor` decodes independent strips into the image. The Rust probe attributed 5–9 ms per compressed frame to the final strip copy. Rust now borrows disjoint column ranges from the destination, retains static strip scheduling and CFA sample order, and clears the fresh image on a strip error. A fixed X-Trans parity mask and branchless signed residual conversion reduce work in the gradient predictor loop.
- **Canon.** The camera database routes the SX220 HS CHDK dump through 12-bit MSB16 unpacking, which took 28–30 ms in the warm probe. The new SSSE3 loop shuffles eight samples per group and retains portable scalar tails. CRW reconstruction uses SSE2 prefix sums over alternating predictor lanes and replays a failing group scalar. The shipped `CrwDecompressor` uses scalar prediction and sample-range checks. The EOS 6D lossless JPEG scan took 64–65 ms in the warm probe.
- **Nikon.** The Z fc 14-bit lossless NEF spent 112–118 ms in `decode_nikon_compressed`, including about 7–8 ms of allocation. Like the shipped `NikonDecompressor`, the Rust loop predicts samples in stream order. Base values and dithering deltas share one lookup entry, matching the locality of an adjacent base/delta pair and retaining the exact random-state update sequence.
- **Samsung and Phase One.** NX1 V2 entropy decode took 258–313 ms in the warm profile. The shipped Samsung code accumulates 16-pixel blocks from previous-row references and scalar residual reads. Rust validates one span per motion block and reads two equal-width residuals from one cache word on the common path. On the Credo 40 IIQ L, calibration took 251–288 ms and row decompression took 37–45 ms. Quadrant remapping now uses precomputed black-adjusted curves over disjoint row bands. Flat-field loops specialize by channel count and retain the same gain increments and operation order.
- **DNG.** The Leica M10-R spent 223–244 ms inside one `decompress_rows` call. The shipped `LJpegDecompressor` uses scalar entropy and predictor loops, with SIMD register packing in setup. The normal Rust bit refill is inline and validated end-of-stream handling is out of line. Full-width little-endian 16-bit unpacking can use disjoint row bands. The Leica SL2 unpack itself took 5–7 ms and allocation took 16–17 ms in the probe.

The shared image allocator uses the fallible zero-initializing path, reducing the explicit whole-buffer initialization before decoding. The bad-pixel and black-level timers placed both below the dominant stages on the slowest files. For example, bad-pixel interpolation was below 4 ms on the profiled P20+ IIQ, and black-level setup on the M10-R was below 0.005 ms. The x86 intrinsics and fallible allocation use local unsafe blocks. All implementation changes are internal to `lx-rawspeed`. RawSpeed decoding is CPU-only.

## In-memory decode

The Intel Core i9-13900K runs interleaved measurements of the shipped archive, the entry-worktree Rust executable, and Part 4 Rust. Each file has two rounds with rotated executable order. Each invocation decodes the same in-memory bytes three times, discards the first timing, and takes the median of the next two. Folder times sum the per-file medians for successful decodes. Speed is archive time divided by Part 4 Rust time.

| Folder | Decodes | Archive 8 (ms) | Baseline 8 (ms) | Part 4 8 (ms) | Speed 8 | Archive 16 (ms) | Baseline 16 (ms) | Part 4 16 (ms) | Speed 16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Other | 6 | 223.02 | 331.75 | 207.03 | 1.077× | 231.20 | 347.87 | 206.73 | 1.118× |
| Pentax | 7 | 357.87 | 470.73 | 397.31 | 0.901× | 319.24 | 452.14 | 400.49 | 0.797× |
| Sony | 7 | 123.29 | 162.69 | 101.80 | 1.211× | 128.25 | 161.69 | 103.67 | 1.237× |
| Fujifilm | 8 | 499.71 | 533.87 | 368.76 | 1.355× | 292.80 | 364.43 | 238.73 | 1.226× |
| Canon | 9 | 308.86 | 383.95 | 322.91 | 0.956× | 311.51 | 406.74 | 342.17 | 0.910× |
| Nikon | 10 | 339.19 | 437.60 | 403.74 | 0.840× | 301.24 | 374.98 | 353.25 | 0.853× |
| Samsung and Phase One | 7 | 995.88 | 1117.83 | 879.48 | 1.132× | 963.75 | 1120.84 | 881.91 | 1.093× |
| DNG | 10 | 420.85 | 464.42 | 375.26 | 1.121× | 472.21 | 508.11 | 423.10 | 1.116× |
| Olympus | 5 | 312.96 | 296.24 | 273.78 | 1.143× | 272.75 | 272.39 | 251.85 | 1.083× |
| Panasonic | 10 | 528.55 | 531.56 | 512.39 | 1.032× | 489.85 | 496.77 | 482.11 | 1.016× |
| **Total** | **79** | 4110.17 | 4730.64 | 3842.45 | 1.070× | 3782.80 | 4505.96 | 3684.01 | 1.027× |

## Verification

- Debug and release suites passed **54 tests each**. The packed-12 regression covers the SSSE3 group and scalar tail in all three supported byte orders. Rust formatting checks passed on the edited files.
- The release compare example passed **264 of 264** archive comparisons. Each worker count produced **79 bit-exact images with matching metadata and nine matching typed rejections**. All **88 Rust dump triplets** matched by SHA-256.
- At 1 and 8 workers the synthetic gates passed **152 DNG comparisons over 76 fixtures, 64 Olympus cases, 63 Pentax cases, 64 Panasonic cases, and 16 Sony cases**. The Sony driver calls the fixture API directly because its legacy CLI manifest is absent from this worktree.

The archive SHA-256 is `f6d06063c0dc7a8716148b4aef00716a9f844e07da3e0272fb91b8362a369170`. The archive probe links `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a` from darktable 5.6.2. Both decoders use the same camera XML content. The benchmark, finer probe, and corpus gate hashed each source photo before and after use. Gate and timing subprocesses use a ten-minute timeout.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$p = 'ports/lx-rawspeed'
$w = "$p/target/p490"
$b = "$w/part4-verified-build"
$python = 'C:/msys64/ucrt64/bin/python.exe'
$corpus = 'C:/Dev/LUMINEXIS_data/corpus/rawspeed'

cargo test --offline --all-targets --manifest-path "$p/Cargo.toml" --target-dir $b
cargo test --offline --release --manifest-path "$p/Cargo.toml" --target-dir $b
cargo build --offline --release --examples --manifest-path "$p/Cargo.toml" --target-dir $b
& $python -B "$w/part4-verified-gate.py"
& $python -B "$w/part4-probe.py" 8
& $python -B "$w/part4-check-objects.py"
foreach ($n in 8,16) {
    & $python -B "$p/oracle/benchmark_stages.py" $corpus --workers $n --rounds 2 `
        --baseline "$w/part4-baseline.exe" --rust "$b/release/examples/compare_image.exe"
}
Copy-Item "$b/release/examples/compare_image.exe" "$p/target/release/examples/compare_image.exe"
$env:PATH = "C:/msys64/ucrt64/bin;$env:PATH"
Remove-Item Env:LX_THREADS -ErrorAction SilentlyContinue
& $python -B "$p/oracle/compare_dng.py" synthetic
& $python -B "$p/src/decoders/orf/oracle_tests.py"
& $python -B "$p/src/decoders/pef/oracle_tests.py"
& $python -B "$p/src/decoders/pana_oracle_tests.py"
& $python -B "$w/part2-sony-synthetic.py"
```

The entry-worktree executable was built with the same release command before the Part 4 edits. Temporary gates, profiles, disassemblies, and raw timing samples are under `ports/lx-rawspeed/target/p490/`. Eleven objects extracted with `ar x` matched the build objects by SHA-256. The assembly was read with `C:/msys64/ucrt64/bin/objdump.exe -Cd`. The corpus gate uses the archive dump and Rust comparison commands from `oracle/compare_family.ps1 -Workers 1,8,16` and additionally compares SHA-256 across the Rust dumps.

## Remaining performance work

- **Pentax.** 0.901× at 8 workers and 0.797× at 16. The largest per-file deficit at 16 workers was 44.4 ms on `Pentax_-_645D_-_14bit_14bit_compressed_(4_3).PEF` (231.8 ms Rust, 187.4 ms archive). The 645D carries a single variable-length stream across rows and initializes each lane from the first sample two rows above. The wider table reduces short-code overhead but longer residuals still take a second extraction, and every reconstructed sample has a mandatory range check.
- **Canon.** 0.956× at 8 workers and 0.910× at 16. The largest per-file deficit at 16 workers was 23.3 ms on `Canon_-_EOS_6D_-_sRAW2_(sRAW).CR2` (77.7 ms Rust, 54.4 ms archive). The CR2 scan carries one bit position and the next-row luma predictors across Canon slice boundaries. The slice geometry specifies output positions but supplies no independent bit offsets or predictor checkpoints. The packed CHDK path now uses row-parallel SIMD, so it no longer explains the residual CR2 gap.
- **Nikon.** 0.840× at 8 workers and 0.853× at 16. The largest per-file deficit at 8 workers was 37.9 ms on `Nikon_-_Z_fc_-_14bit_compressed_(Lossless)_(3_2).NEF` (123.4 ms Rust, 85.6 ms archive). The compressed NEF stream carries its entropy position and paired predictors across rows. The corrected path also advances one dither state in sample order. The lossy table switch changes the codebook without resetting those dependencies.

## Proposed STATUS row

| RAW decoding with RawSpeed | 264/264 archive comparisons at 1, 8, and 16 workers. All 88 Rust dump sets are identical across worker counts. | n/a | Native decoding with direct Fujifilm strip and Sony lossless JPEG output, SIMD unpacking, and parallel Phase One quadrant correction. In-memory decode runs at 1.070× and 1.027× the darktable 5.6.2 archive speed across 79 decoded files. [Timings and verification](tasks/P4-90-result.md) |

## Proposed README text

- `lx-rawspeed` decodes RAW files natively with a shared camera database, parallel lossless JPEG tiles, parallel Fujifilm strips, and SIMD unpacking for packed integer samples. The 88-file decoder corpus matches darktable 5.6.2 at 1, 8, and 16 workers. [Decoder timings by camera family](docs/tasks/P4-90-result.md)
