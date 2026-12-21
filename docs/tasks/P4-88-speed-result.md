# P4-88-speed — libjpeg-turbo 3.2.1

## Changes

- Added a Windows release benchmark that calls the shipped JPEG 8 DLL through a test-only C adapter in the Rust process. The adapter wraps the shipped controllers for stage timing. Whole-operation runs use a separate build with the instrumentation disabled.
- Sequential Huffman encoding reserves writable space for one coefficient block. The SSE2 writer emits full 64-bit words in a single store when no byte needs stuffing and uses speculative zero-byte stores otherwise, following `jchuff-sse2.asm`. It commits only the initialized byte range. Restart padding, custom Huffman validation and the `encode_rgb` API use the existing contracts.
- The first complete sequential Huffman scan can now decode a restart-free MCU with local predictor and bit-buffer state. It uses the `jdhuff.c` 512-byte-per-block input guard, six-byte refill and eight-bit canonical lookahead on a fused AC lookup miss. A marker or invalid code discards the speculative state and retries through the ordinary reader. The fallback also handles padded edge MCUs.
- Added merged h2v1 and h2v2 box upsampling for 8-bit packed RGB-family output. Scalar and AVX2 conversion reuse each chroma calculation for the two horizontal luma samples. The h2v2 row controller selects the same chroma row for both luma rows. Fancy interpolation follows the separate upsampler.
- The existing AVX2 ISLOW transforms ran in the default dispatch on this host. The C adapter uses JPEG 8 from the staged darktable 5.6.2 runtime and adds no app dependency.

## Benchmark method

Intel Core i9-13900K, Windows logical CPU 2. The same Rust process ran both engines, changing which engine went first on alternate pairs. Each full-resolution measurement used the same deterministic xorshift RGB fixture at quality 85, 8-bit sequential 4:2:0 and ISLOW. Each decode consumed the exact JPEG used for byte comparison. The default table uses fancy upsampling. Both decoders allocate and fill a complete packed raster. Rust stores 16-bit samples and the DLL stores 8-bit samples. Output destruction, fixture generation and comparisons are outside the timed interval.

The whole-operation table uses the release build. Stage timings use a separate release build with `stage-profile` and correct for the cost of reading the clock on each side. Rust entropy includes scan setup and coefficient-plane writes on decode. DLL entropy measures MCU callbacks. The Rust IDCT interval includes plane writes and crop copying, while the DLL IDCT interval times its SIMD callback. The DLL FDCT interval includes loading, centering and quantization. Rust downsampling measures sample calculation, with remaining sample preparation timed separately. Use stage values to locate work and whole-operation values to compare overall throughput. Stage medians and minima come from independent distributions.

`xperf -on SysProf` returned `NT Kernel Logger: Access is denied (0x5)`. `wpr -start CPU` returned `0xc5585011` because this session could not enable system performance profiling.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:PYTHONDONTWRITEBYTECODE = '1'
& ports/lx-jpeg/oracle/build_speed_ffi.ps1
$crate = 'ports/lx-jpeg/Cargo.toml'
$t = 'ports/lx-jpeg/target'
$dll = "$t/speed-ffi/speed_ffi.dll"
cargo build --offline --release --example speed_ffi --manifest-path $crate --target-dir "$t/p488-ffi-final"
cargo build --offline --release --features stage-profile --example speed_ffi --manifest-path $crate --target-dir "$t/p488-ffi-final-profile-cal"
& "$t/p488-ffi-final/release/examples/speed_ffi.exe" $dll 2 61
& "$t/p488-ffi-final-profile-cal/release/examples/speed_ffi.exe" $dll 2 61
& "$t/p488-ffi-final-profile-cal/release/examples/speed_ffi.exe" $dll 2 41 box
```

## Release speed

Milliseconds per image, **median / minimum** from 61 pairs per size and operation unless noted.

| Operation | 257 × 193 Rust | 257 × 193 DLL | 1537 × 1025 Rust | 1537 × 1025 DLL | 3840 × 2160 Rust | 3840 × 2160 DLL |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Whole encode | 0.521 / 0.381 | 0.290 / 0.222 | 13.324 / 10.657 | 8.130 / 6.773 | 85.928 / 63.340 | 47.234 / 34.723 |
| RGB → YCbCr | 0.060 / 0.043 | 0.026 / 0.019 | 1.614 / 1.090 | 0.760 / 0.570 | 7.865 / 5.681 | 4.198 / 3.310 |
| Downsample | 0.028 / 0.014 | 0.008 / 0.004 | 0.401 / 0.188 | 0.103 / 0.071 | 1.328 / 0.784 | 0.454 / 0.340 |
| FDCT and quantization | 0.037 / 0.027 | 0.042 / 0.033 | 1.250 / 0.877 | 1.345 / 1.077 | 7.301 / 5.116 | 7.660 / 5.808 |
| Entropy encode | 0.394 / 0.247 | 0.214 / 0.151 | 11.372 / 8.011 | 6.786 / 5.244 | 63.277 / 45.462 | 35.598 / 27.637 |
| Whole decode | 0.548 / 0.490 | 0.374 / 0.331 | 13.361 / 11.756 | 11.123 / 10.090 | 80.767 / 60.014 | 62.840 / 52.189 |
| Entropy decode | 0.453 / 0.346 | 0.313 / 0.259 | 10.052 / 7.778 | 9.808 / 8.141 | 51.502 / 41.095 | 54.233 / 42.928 |
| IDCT | 0.035 / 0.027 | 0.038 / 0.030 | 1.011 / 0.785 | 1.151 / 0.898 | 4.943 / 3.936 | 6.114 / 4.904 |
| Fancy upsample | 0.022 / 0.015 | 0.012 / 0.009 | 0.339 / 0.272 | 0.259 / 0.209 | 1.588 / 1.282 | 1.264 / 1.049 |
| YCbCr → RGB | 0.066 / 0.047 | 0.045 / 0.031 | 2.426 / 1.524 | 1.248 / 0.859 | 9.795 / 7.843 | 5.441 / 4.451 |
| Box upsample and RGB (41 pairs) | 0.061 / 0.056 | 0.056 / 0.048 | 1.853 / 1.473 | 1.363 / 1.068 | 10.624 / 8.335 | 7.033 / 5.873 |

Entropy encode has the largest measured stage gap. At 3840 × 2160, its median is 63.277 ms in Rust and 35.598 ms in the DLL. At that size the Rust whole-decode minimum was 60.014 ms, down from 66.842 ms in the pre-change build measured with the same harness. The corresponding DLL minima were 52.189 and 54.866 ms. The 4K whole-decode median moved from 87.943 to 80.767 ms while the DLL median moved from 71.648 to 62.840 ms. The whole-encode and whole-decode results show no consistent improvement relative to the DLL across the three sizes.

## Verification

All builds used `CARGO_BUILD_JOBS=4` and Cargo offline. Python scripts used `C:/msys64/ucrt64/bin/python.exe -u` with `PYTHONDONTWRITEBYTECODE=1`. The adapter verified the staged JPEG 8 DLL's SHA-256 before copying it to the ignored build directory.

- `cargo test --offline --manifest-path ports/lx-jpeg/Cargo.toml --target-dir ports/lx-jpeg/target/p488-ffi-tests` and the same command with `--release` passed **15 tests** each. Release with `--features stage-profile` passed **15 tests**. The new regression exercises a marker inside a fast MCU using a long post-EOI tail and compares the raster and warnings with the short-input path.
- `cargo clippy --offline --all-targets --all-features --manifest-path ports/lx-jpeg/Cargo.toml -- -D warnings` passed with a workspace-local target directory. A rebuild that targeted the active oracle binaries encountered Windows error 5 on `C:\Dev\LUMINEXIS-libjpeg\ports\lx-jpeg\target\release\examples\pixels.exe`. Cargo rebuilt successfully in `ports/lx-jpeg/target/p488-ffi-final`.
- `ports/lx-jpeg/oracle/encode.py` and `encode.py --dll-sse2` each matched **3,457 complete JPEGs**. `encode.py --custom-huffman` matched **864 complete JPEGs, abbreviated JPEGs and tables-only streams**.
- `ports/lx-jpeg/oracle/compare.py --pixels --rgb565` matched **110 coefficient files**, **9,624 complete rasters** and **6,804 RGB565 rasters** across default, forced SSE2 and forced scalar DLL settings. `damaged.py` matched numeric codes and diagnostic classes for **104 outcomes** and all **70 output rasters**. `partial.py` matched **8,448 prefixes**, including **6,096 partial rasters** and **2,352 suspensions before output**.
- `ports/lx-jpeg/oracle/turbojpeg.py` matched **920 packed JPEGs**, **2,040 packed rasters**, **62 headers and ICC profiles**, **432 planar encodes**, **432 planar decodes**, **864 planar color conversions**, **4,900 geometry comparisons** and **16 scaling factors**.
- `cargo build --offline --release --example compare_image --manifest-path ports/lx-rawspeed/Cargo.toml` followed by `ports/lx-rawspeed/oracle/compare_family.ps1 -Folder C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng` matched **20 corpus comparisons** across one and eight workers. The script checked source hashes before and after. `ports/lx-jpeg/oracle/dng.py --manifest C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng/manifest.json` matched **24 synthetic lossy DNGs** and **one OpcodeList2 fixture**. All **10 corpus hashes** matched the manifest and were rechecked after inventory. The corpus contained zero lossy JPEG DNGs.
- The benchmark matched **39,350**, **1,197,584** and **6,268,348 JPEG bytes** and **148,803**, **4,726,275** and **24,883,200 RGB samples** at the three sizes. At 1537 × 1025 it repeated those comparisons with eight concurrent Rust workers, in addition to the single-worker check. It generated the input in memory.

## Remaining work

- **Encoder entropy and output suspension.** The new block writer commits to an owned Vec, with Huffman code validation and coefficient traversal still in Rust. Matching the rest of the upstream scheduling and destination flush-and-retry design requires MCU-level buffering and integration with the suspending scanline destination. Entropy encode dominates the remaining throughput gap.
- **Fast decoder coverage.** The speculative path covers complete first sequential scans without restarts. The incremental decoder and padded MCU controller carry suspension state, diagnostics and padding coefficients that need a compatible transaction boundary before sharing the fast MCU loop. Rust retains its fused AC table and uses the upstream eight-bit lookahead when that table misses.
- **Merged box conversion.** The AVX2 row loop computes each chroma delta once for two horizontal pixels. Sharing the deltas across both h2v2 output rows requires a paired-row controller that preserves scanline crop and single-row delivery. SSE2-specific merged arithmetic and RGB565 merging still need their own dispatch and exact-output coverage.
- **ISLOW and memory traffic.** The existing AVX2 ISLOW kernels already run on this host. The Rust pipeline materializes coefficient planes and allocates a full-width 16-bit output. An iMCU-row pipeline needs to preserve edge blocks, partial decoding, crops and the public output type before it can address the remaining whole-image gap. The measured color conversion and downsampling costs also leave room for row-group processing.
