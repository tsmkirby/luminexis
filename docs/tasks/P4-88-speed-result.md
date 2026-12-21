# P4-88-speed pass 4

## Implementation

- The complete single-scan AVX2 decode path for 8-bit ISLOW 4:2:0 and 4:2:2 YCbCr keeps one iMCU row of coefficients and two iMCU rows of byte samples. IDCT writes directly into block-padded rows. Fancy 4:2:0 postpones the final two output rows of a nonfinal iMCU until the next group's first chroma row is available. Top and bottom edges reuse the nearest valid context row. The buffer swaps retain context without copying rows. RGB and BGR conversion initialize the final packed u16 raster directly. At 4K 4:2:0, the coefficient, IDCT and expanded chroma working buffers total 376,320 bytes, excluding the returned raster and tables.
- The ISLOW butterfly and saturation use the existing port of jidctint-avx2.asm, with an 8-byte store per row in the byte buffer. The fancy kernels use jdsample-avx2.asm's 3:1 triangle filter and asymmetric rounding, with 16 chroma samples per vector and bounded edge handling. The colour converter uses jdcolext-avx2's fixed-point split and saturation. It interleaves RGB directly as words to preserve the public raster type. The jdmrgext-avx2 box path shares the chroma contribution across each horizontal luma pair and runs the same converter for each row of a vertical pair.
- The sequential Huffman decoder keeps the eight-bit HUFF_LOOKAHEAD lookup, the six-byte refill at 16 or fewer buffered bits, and whole-MCU rollback on a marker. It tests the six bytes consumed by the wide refill and uses the padded natural-order table for an AC run that overflows the block. It retains the existing 13-bit combined AC table as an additional optimization. Row reuse avoids writing a full coefficient image in the single-scan RGB/BGR path.
- Packed 8-bit RGB-to-4:2:0 sequential encode with standard tables, zero smoothing and no restart interval feeds each transformed iMCU row directly to entropy coding. The interior six-block MCU uses one output reservation, and edge MCUs use the existing dummy-block rules. The same strip conversion and transform code also supplies the full coefficient planes for other encode configurations. The encode_rgb signature, default settings, and JPEG stream format are stable.

Source references for the schedules and hot loops in libjpeg-turbo 3.2.1 are src/jdcoefct.c:89, src/jdmainct.c:335, src/jccoefct.c:146, src/jdhuff.c:391–427 and :663–745, src/jutils.c:59, and simd/x86_64/{jidctint,jdsample,jdcolext,jdmrgext}-avx2.asm. [Upstream source tag](https://github.com/libjpeg-turbo/libjpeg-turbo/tree/3.2.1)

## Benchmark

The in-process harness pins the benchmark thread to logical CPU 2 on an Intel Core i9-13900K. It alternates which engine runs first and checks complete JPEG streams and rasters during warm-up. Both engines use quality 85, sequential 8-bit ISLOW 4:2:0 and the same deterministic RGB input. Timers exclude fixture generation, comparison and output destruction. The adapter loads the staged darktable 5.6.2 JPEG 8 DLL. Its SHA-256 matches the installed copy, `22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605`.

Whole timings come from an uninstrumented release build. Stage timings use a separate clock-corrected build. Rust decode entropy includes scan setup and coefficient-row writes. The streaming encode entropy interval covers the MCU writes for each strip. The DLL entropy and IDCT figures time their MCU and transform callbacks. Rust subtracts the nested output interval from entropy. The colour interval includes the final raster stores and their page first touches. The allocation counter measures reservation and scratch initialization. The remaining interval includes row scheduling and instrumentation outside the named stages. The adapter exposes no separate DLL allocation or copy counters. All medians and minima are independent.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$t = 'ports/lx-jpeg/target'
$m = 'ports/lx-jpeg/Cargo.toml'
$dll = "$t/speed-ffi/speed_ffi.dll"
cargo build --offline --release --example speed_ffi --manifest-path $m --target-dir "$t/pass4/whole"
cargo build --offline --release --features stage-profile --example speed_ffi --manifest-path $m --target-dir "$t/pass4/profile"
& "$t/pass4/whole/release/examples/speed_ffi.exe" $dll 2 61
& "$t/pass4/whole/release/examples/speed_ffi.exe" $dll 2 61 box
& "$t/pass4/profile/release/examples/speed_ffi.exe" $dll 2 61
& "$t/pass4/profile/release/examples/speed_ffi.exe" $dll 2 41 box
```

Milliseconds per image, **median / minimum**. The default uses fancy upsampling. On the primary 61-pair runs, both whole-operation statistics met the DLL target at all three sizes, with either fancy or box upsampling.

| Operation | 257 × 193 Rust | 257 × 193 DLL | 1537 × 1025 Rust | 1537 × 1025 DLL | 3840 × 2160 Rust | 3840 × 2160 DLL |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Whole encode | 0.191 / 0.172 | 0.227 / 0.205 | 6.884 / 5.934 | 7.376 / 6.316 | 31.606 / 29.144 | 34.826 / 32.479 |
| Whole decode | 0.332 / 0.294 | 0.359 / 0.318 | 9.756 / 8.758 | 10.526 / 9.419 | 49.515 / 45.540 | 53.593 / 48.211 |
| Whole decode, box | 0.313 / 0.276 | 0.345 / 0.311 | 9.150 / 8.102 | 9.815 / 8.897 | 49.904 / 42.935 | 53.981 / 49.608 |
| Entropy decode | 0.270 / 0.220 | 0.302 / 0.243 | 6.775 / 6.264 | 7.748 / 7.330 | 36.073 / 32.243 | 41.988 / 37.993 |
| IDCT | 0.027 / 0.023 | 0.037 / 0.028 | 0.702 / 0.664 | 0.935 / 0.863 | 3.740 / 3.461 | 4.938 / 4.405 |
| Fancy upsample | 0.017 / 0.010 | 0.011 / 0.008 | 0.243 / 0.227 | 0.203 / 0.191 | 1.114 / 1.030 | 1.006 / 0.929 |
| YCbCr to RGB | 0.069 / 0.052 | 0.056 / 0.042 | 1.379 / 1.222 | 0.797 / 0.734 | 7.853 / 6.774 | 4.290 / 3.869 |
| Merged box upsample and RGB | 0.071 / 0.052 | 0.069 / 0.053 | 1.511 / 1.341 | 1.218 / 1.049 | 7.962 / 6.518 | 5.729 / 5.178 |
| Decode pixel allocation | 0.005 / 0.003 | — | 0.028 / 0.016 | — | 0.057 / 0.023 | — |
| Explicit output row copies | 0.000 / 0.000 | — | 0.000 / 0.000 | — | 0.000 / 0.000 | — |
| Other decode work | 0.023 / 0.019 | — | 0.120 / 0.110 | — | 0.271 / 0.253 | — |
| RGB to YCbCr | 0.016 / 0.015 | 0.022 / 0.020 | 0.559 / 0.535 | 0.569 / 0.533 | 2.973 / 2.741 | 2.939 / 2.661 |
| Downsample | 0.003 / 0.003 | 0.005 / 0.004 | 0.061 / 0.054 | 0.074 / 0.063 | 0.266 / 0.211 | 0.317 / 0.267 |
| FDCT and quantization | 0.027 / 0.025 | 0.035 / 0.032 | 0.849 / 0.750 | 1.068 / 1.011 | 4.399 / 3.806 | 5.603 / 5.177 |
| Entropy encode | 0.130 / 0.122 | 0.152 / 0.144 | 4.376 / 4.127 | 5.029 / 4.714 | 23.869 / 21.187 | 25.706 / 23.754 |

The pass 4 profile baseline put 4K Rust entropy, IDCT, fancy upsample and colour at 36.194, 7.587, 1.167 and 7.410 ms median. The final profile puts them at 36.073, 3.740, 1.114 and 7.853 ms. IDCT and coefficient/sample buffer traffic accounted for the largest recoverable decode cost. The isolated 4K colour interval remains slower than the DLL by 3.563 ms median. A 61-pair probe before reserving output once per MCU put the 4K encode median at 39.264 vs 39.226 ms, with a Rust minimum of 32.623 vs 33.466 ms. The final code met both 4K statistics in the primary run and both repeats. A 61-pair rerun after the oracle processes exited met all three sizes again. Its 4K encode was 36.725 / 30.127 vs 39.365 / 33.613 ms, and 4K decode was 60.676 / 48.430 vs 61.306 / 51.545 ms (median / minimum, Rust vs DLL).

## Verification

- Benchmarks matched 39,350, 1,197,584 and 6,268,348 JPEG bytes and 148,803, 4,726,275 and 24,883,200 RGB samples per case. The 1537 × 1025 case also matched complete outputs from eight concurrent Rust workers against the single-worker DLL.
- `cargo test --offline --manifest-path ports/lx-jpeg/Cargo.toml` passed 17 tests in debug, release and release with `--features stage-profile`, using `ports/lx-jpeg/target/pass4/tests`, `tests-release` and `tests-profile`. The new regression test compares 20 BGR rasters from the direct path and full-plane rendering at odd dimensions, vector boundaries and iMCU transitions.
- `cargo clippy --offline --all-targets --all-features --manifest-path ports/lx-jpeg/Cargo.toml --target-dir ports/lx-jpeg/target/pass4/clippy -- -D warnings` passed. `cargo build --offline --release --examples --manifest-path ports/lx-jpeg/Cargo.toml --target-dir ports/lx-jpeg/target/pass4/oracle-examples` built the Rust oracle examples. Cargo used four build jobs. Python oracles used C:/msys64/ucrt64/bin/python.exe -u and PYTHONDONTWRITEBYTECODE=1.
- `cargo build --offline --release --example compare_image --manifest-path ports/lx-rawspeed/Cargo.toml --target-dir ports/lx-rawspeed/target` and `ports/lx-rawspeed/oracle/compare_family.ps1 -Folder C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng` passed 20 comparisons across one and eight workers. `dng.py --manifest C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng/manifest.json` matched 24 lossy JPEG DNG fixtures and one OpcodeList2 fixture at both worker counts. The scripts checked all 10 source SHA-256 hashes before and after reading. No source used compression 0x884c.
- `compare.py --pixels --rgb565` matched 110 coefficient files, 9,624 packed rasters and 6,804 RGB565 rasters across the default, forced SSE2 and forced scalar DLL modes. `damaged.py` matched diagnostic classes and codes for 104 outcomes and matched 70 rasters. `partial.py` matched 8,448 prefixes, including 6,096 partial rasters and 2,352 suspensions. `decoder_hooks.py` matched 192 marker and restart hook cases.
- `encode.py` and `encode.py --dll-sse2` each matched 3,457 JPEGs. `encode.py --custom-huffman` matched 864 JPEGs and table streams, `encode.py --lossy12` matched 645 JPEGs and `encode.py --sequential-scans` matched 192 JPEGs. `raw_imcu.py` matched 240 raw iMCU outputs, `write_coefficients.py` matched 560 coefficient writes and `table_state.py` matched six sequences with 12 table streams, 12 JPEGs and 12 rasters.
- `turbojpeg.py` matched 920 packed JPEGs, 2,040 packed rasters, 62 headers and ICC profiles, 432 planar encodes, 432 planar decodes, 864 planar colour conversions, 4,900 geometry comparisons and 16 scaling factors. `turbo_handle.py` matched 7,396 observations and 17 outputs. `turbo_image_file.py` matched 1,696 loads, 96 saves and 72 rejections. `turbo_transform.py` matched 1,100 results and 40 rejections.
- `diagnostics.py` matched 129 catalogue entries and 413 callback and formatting observations. `dimensions.py` matched 1,812 geometry comparisons and `replace_palette.py` matched 144 buffered passes. `transform.py` matched 2,640 JPEGs and 104 rejections. `transupp_steps.py` matched 1,380 phase sequences and complete JPEGs, plus 240 imperfect requests.
- `corpus.py C:/Dev/LUMINEXIS_data/corpus/rawspeed` matched 201 rasters from 67 RAW previews across all three IDCT methods. It checked and rechecked all 88 source hashes. Twenty-one files had no complete DCT preview. `encode.py --previews` matched all 201 encodes from those previews.

Cargo initially hit Windows error 5 replacing the in-use `C:\Dev\LUMINEXIS-libjpeg\ports\lx-jpeg\target\release\examples\turbojpeg.exe`. It built successfully in `target/pass4/oracle-examples`, and the final binaries were staged after the previous process exited.

## Remaining work

- **Small-image decode median consistency.** A 61-pair repeat during oracle execution measured 0.489 vs 0.471 ms median and 0.336 vs 0.361 ms minimum at 257 × 193. The same repeat met both statistics for whole encode at all sizes and whole decode at the two larger sizes. The post-oracle repeat measured 0.342 vs 0.357 ms median and 0.306 vs 0.332 ms minimum at the same size. A single pinned thread still shares CPU and memory resources with other processes.
- **Isolated colour and upsampling parity.** At 4K, fancy upsampling is 1.114 vs 1.006 ms median, and the merged box kernel is 7.962 vs 5.729 ms median. The public u16 raster requires twice the DLL's output bytes. The unmerged colour timer includes page first touches, so the harness cannot isolate how much of the residual lies in the packing instructions.
- **Other input and output paths.** Progressive and multiple-scan JPEGs require coefficient state across scans. Incremental output also needs rollback and partial-raster state. These paths still use their existing coefficient controllers. The byte row-group path covers the measured 8-bit ISLOW RGB/BGR case. Precision, scaling, palettes, raw output and other layouts retain the general paths. The speed target applies to the specified three 4:2:0 workloads. The JPEG codec has no OpenCL dispatch.

## Proposed STATUS row

| JPEG: libjpeg-turbo 3.2.1, full port | **Complete in functionality and output.** Pass 4 meets the whole encode and decode targets in the primary and post-oracle runs. The small-image decode median varies under load. | n/a | At 4K, whole encode took 31.61 vs 34.83 ms and whole decode took 49.52 vs 53.59 ms (median, Rust vs shipped JPEG 8 DLL). [Release speed results](tasks/P4-88-speed-result.md) |

## Proposed README text

JPEG export and decode use the native Rust libjpeg-turbo port. On AVX2, 8-bit ISLOW 4:2:0 and 4:2:2 RGB/BGR decoding reuses iMCU row buffers and writes directly to the packed raster. Standard sequential 4:2:0 RGB encoding passes each transformed iMCU row straight to Huffman coding. The benchmark JPEG bytes and decoded samples match the shipped JPEG 8 library. [Release timings and verification](docs/tasks/P4-88-speed-result.md)
