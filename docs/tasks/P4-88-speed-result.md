# P4-88-speed pass 3

## Implementation

- Sequential 8-bit Huffman blocks use the SSE2 zigzag permutation, signed amplitude adjustment and packed zero comparisons from libjpeg-turbo 3.2.1's `simd/x86_64/jchuff-sse2.asm` (lines 247–535). The bitmap enumerates nonzero AC positions through trailing-zero count and emits ZRL and EOB at the same positions as the DLL. The assembly obtains the category from a signed scalar lookup after SIMD preparation. Rust combines that category and the masked amplitude into one lookup and clears the low set bit instead of shifting the remaining bitmap by the run length.
- Huffman setup derives the code and combined code/amplitude length once. A complete table needs no coefficient walk for validation. An optimized table gets symbol coverage from its frequency pass. A sparse custom table gets a scan preflight, including the same restart and edge predictors used for writing. Missing required codes still return `InvalidHuffmanCode`.
- The sequential writer holds the 64-bit buffer in local state, reserves worst-case space for a block and commits the initialized bytes. It speculatively stores one big-endian word and only writes stuffed bytes if the SSE2 comparison finds 0xFF. Rust defers a word that fills exactly until the next insertion or block boundary. The scalar writer follows `src/jchuff.c` (lines 356–426 and 546–641) for the DC difference, natural-order AC traversal, ZRL, EOB and the word-level 0xFF test. It handles 12-bit precision, non-x86-64 targets and coefficients outside the SSE2 input range. On x86-64, BMI1/BMI2 dispatch compiles the same block loop with those instructions when the CPU supports both.
- Unsmooth packed 8-bit RGB-to-YCbCr 4:2:0 input uses reusable AVX2 conversion and downsampling storage for one iMCU row. Box downsampling retains the alternating 1/2 bias through the right edge, and the last reduced row repeats at the bottom. FDCT and quantization use the existing transforms.
- Decode reuses immutable Annex K AC lookup tables, initializes sample planes through the IDCT and edge-copy stores and packs AVX2 RGB output as 16-bit samples. The AVX2 rounded-multiply constants are checked at compile time for all 256 centred input values. The JPEG API, stream format and pixel sample types stay stable.

## Benchmark

The in-process A/B harness pins a thread to logical CPU 2 on the Intel Core i9-13900K and alternates the starting engine. Both engines use 8-bit sequential ISLOW 4:2:0 at quality 85 with the same deterministic RGB input. Both return complete decoded rasters, using 16-bit samples in Rust and 8-bit samples in the DLL. Warm-up compares the actual JPEG bytes and samples. The timer excludes fixture generation, comparisons and output destruction. The adapter links to the JPEG 8 DLL in the staged darktable 5.6.2 install. Its SHA-256 is `22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605`.

Whole-operation measurements use an uninstrumented release build. Stage measurements come from a separate `stage-profile` build with clock-cost correction. On decode, Rust entropy includes scan setup and coefficient-plane writes, and its IDCT interval includes full-plane stores and edges. The DLL times entropy MCU callbacks and the SIMD IDCT callback. Both FDCT intervals include quantization. Medians and minima are independent for each measurement. This CPU codec has no OpenCL dispatch.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$crate = 'ports/lx-jpeg/Cargo.toml'
$t = 'ports/lx-jpeg/target'
& ports/lx-jpeg/oracle/build_speed_ffi.ps1 -Dll C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/libjpeg-8.dll
$dll = "$t/speed-ffi/speed_ffi.dll"
cargo build --offline --release --example speed_ffi --manifest-path $crate --target-dir "$t/pass3-whole"
cargo build --offline --release --features stage-profile --example speed_ffi --manifest-path $crate --target-dir "$t/pass3-profile"
& "$t/pass3-whole/release/examples/speed_ffi.exe" $dll 2 61
& "$t/pass3-profile/release/examples/speed_ffi.exe" $dll 2 61
& "$t/pass3-profile/release/examples/speed_ffi.exe" $dll 2 41 box
```

Milliseconds per image, **median / minimum**. The default uses fancy upsampling with 61 pairs per size and operation.

| Operation | 257 × 193 Rust | 257 × 193 DLL | 1537 × 1025 Rust | 1537 × 1025 DLL | 3840 × 2160 Rust | 3840 × 2160 DLL |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Whole encode | 0.218 / 0.197 | 0.215 / 0.203 | 6.647 / 5.725 | 6.763 / 6.047 | 34.238 / 31.914 | 32.244 / 29.762 |
| RGB to YCbCr | 0.015 / 0.013 | 0.020 / 0.018 | 0.613 / 0.516 | 0.604 / 0.517 | 3.320 / 2.873 | 3.297 / 2.820 |
| Downsample | 0.003 / 0.003 | 0.005 / 0.004 | 0.060 / 0.052 | 0.070 / 0.062 | 0.301 / 0.243 | 0.359 / 0.280 |
| FDCT and quantization | 0.029 / 0.025 | 0.034 / 0.031 | 0.982 / 0.804 | 1.073 / 0.971 | 5.752 / 4.670 | 6.520 / 5.519 |
| Entropy encode | 0.132 / 0.122 | 0.155 / 0.147 | 4.413 / 3.948 | 5.195 / 4.604 | 26.303 / 23.653 | 28.156 / 25.159 |
| Whole decode | 0.343 / 0.293 | 0.322 / 0.306 | 10.559 / 9.531 | 9.338 / 8.777 | 70.033 / 55.221 | 55.083 / 47.998 |
| Entropy decode | 0.256 / 0.227 | 0.242 / 0.229 | 7.783 / 7.044 | 8.517 / 7.602 | 41.273 / 37.039 | 43.829 / 39.552 |
| IDCT | 0.058 / 0.049 | 0.031 / 0.027 | 1.363 / 1.039 | 1.080 / 0.853 | 8.312 / 7.361 | 5.482 / 4.626 |
| Fancy upsample | 0.016 / 0.011 | 0.009 / 0.007 | 0.318 / 0.254 | 0.221 / 0.188 | 1.382 / 1.179 | 1.026 / 0.923 |
| YCbCr to RGB | 0.033 / 0.008 | 0.036 / 0.029 | 1.693 / 1.358 | 0.867 / 0.723 | 8.914 / 7.358 | 4.272 / 3.863 |
| Box upsample and RGB (41 pairs) | 0.050 / 0.011 | 0.055 / 0.029 | 1.524 / 1.368 | 1.029 / 0.944 | 8.954 / 7.831 | 6.026 / 5.369 |

Entropy encode is faster than JPEG 8 at all three sizes for both statistics. The 4K Rust median fell from 63.277 ms in pass 2 to 26.303 ms, with a 28.156 ms DLL median in the pass 3 pairs. Downsampling and FDCT/quantization are also faster by both measures at all three sizes. Packed RGB conversion is within 0.023 ms of the DLL median at the two larger sizes.

Whole encode meets both targets at 1537 × 1025. Its minimum meets the target at 257 × 193, and both 4K encode timings remain above the DLL. Whole decode medians remain above the DLL at all sizes. Its minimum is below the DLL only at 257 × 193. Entropy decode meets both targets at the two larger sizes.

All timings are from the final build with direct IDCT initialization. A 21-pair whole-operation probe with pre-zeroed sample planes put Rust decode minima at 0.306, 10.365 and 55.905 ms, with DLL minima of 0.296, 9.160 and 48.675 ms. Direct initialization shifts first-touch costs into the Rust IDCT interval, which helps explain the increase in its isolated timing.

## Verification

All Cargo commands used `--offline` and `CARGO_BUILD_JOBS=4`. Python commands used `C:/msys64/ucrt64/bin/python.exe -u` and `PYTHONDONTWRITEBYTECODE=1`. The ICC and JPEG fixtures used by the oracles were generated in ignored directories. The RawSpeed scripts verified source hashes before and after the gates.

- `cargo test --offline --manifest-path ports/lx-jpeg/Cargo.toml --target-dir ports/lx-jpeg/target/pass3-tests` passed **16 tests**. The release and release `--features stage-profile` runs also passed **16 tests** each, using `pass3-tests-release` and `pass3-tests-profile`. The new test compares the scalar and SIMD byte streams across dense and sparse blocks, category limits and restart markers.
- `cargo clippy --offline --all-targets --all-features --manifest-path ports/lx-jpeg/Cargo.toml --target-dir ports/lx-jpeg/target/pass3-clippy -- -D warnings` passed.
- `cargo build --offline --release --examples --manifest-path ports/lx-jpeg/Cargo.toml --target-dir ports/lx-jpeg/target` built the Rust examples for `ports/lx-jpeg/oracle`. `encode.py` and `encode.py --dll-sse2` each matched **3,457 JPEGs**. `encode.py --custom-huffman` matched **864 JPEGs, abbreviated JPEGs and tables-only streams**. `encode.py --lossy12` matched **645 JPEGs**. The default, forced SSE2 and 12-bit scripts ran serially for the recorded results because they use the same output filenames.
- `encode.py --sequential-scans` matched **192 JPEGs**, `raw_imcu.py` matched **240 raw iMCU outputs**, `write_coefficients.py` matched **560 coefficient writes**, and `table_state.py` matched **six sequences** with **12 table streams, 12 JPEGs and 12 rasters**.
- `compare.py --pixels --rgb565` matched **110 coefficient files**, **9,624 packed rasters** and **6,804 RGB565 rasters** across default, forced SSE2 and forced scalar DLL settings. The `damaged.py` oracle matched diagnostic classes and numeric codes for **104 outcomes** and matched **70 rasters**. `partial.py` matched **8,448 prefixes**, including **6,096 partial rasters** and **2,352 suspensions**.
- `turbojpeg.py` matched **920 packed JPEGs**, **2,040 packed rasters**, **62 headers and ICC profiles**, **432 planar encodes**, **432 planar decodes**, **864 planar colour conversions**, **4,900 geometry comparisons** and **16 scaling factors**.
- `cargo build --offline --release --example compare_image --manifest-path ports/lx-rawspeed/Cargo.toml --target-dir ports/lx-rawspeed/target` and `ports/lx-rawspeed/oracle/compare_family.ps1 -Folder C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng` passed **20 comparisons** across one and eight workers. `ports/lx-jpeg/oracle/dng.py --manifest C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng/manifest.json` matched **24 lossy JPEG DNG fixtures** and **one OpcodeList2 fixture** at both worker counts. All **10 corpus SHA-256 hashes** matched and were rechecked. No corpus file used compression 0x884c.
- The benchmark matched **39,350**, **1,197,584** and **6,268,348 JPEG bytes** and **148,803**, **4,726,275** and **24,883,200 RGB samples**. The 1537 × 1025 case also compared complete outputs from eight concurrent Rust workers with the single-worker DLL result.

## Remaining work

- **Whole encode at 4K and the small-image median.** The strip conversion produces full coefficient planes before the sequential scan walks them again. Raster-to-entropy scheduling and the growing output allocation still contribute to whole-operation cost. Matching the DLL calls for handing each iMCU row to entropy directly while retaining the existing ordering, edge and restart rules. The median gap at 257 × 193 is 0.003 ms.
- **Whole decode and IDCT/output costs.** Rust reconstructs complete 16-bit sample planes and then writes a second, packed 16-bit raster. The DLL consumes iMCU rows, and its output is 8-bit. Fusing reconstruction and rendering needs two neighbour chroma rows for fancy upsampling while preserving cropping and partial-raster behavior. The wider packed output still has to be written.
- **Upsampling and decode colour.** The fancy path still materializes two expanded chroma rows and the box path reuses its terms only across horizontal pairs. Sharing conversion across the two vertical box rows or fusing fancy interpolation into conversion requires a row-pair kernel with the exact edge rounding and scanline delivery rules.

## Proposed STATUS row

| JPEG: libjpeg-turbo 3.2.1, full port | **Complete in functionality and output.** Pass 3 matched the shipped JPEG 8 and TurboJPEG references in the encoder, raster, coefficient and DNG gates. | n/a | Sequential SSE2 entropy encode is faster than JPEG 8 at all three sizes. At 4K, whole encode took 34.24 vs 32.24 ms and whole decode took 70.03 vs 55.08 ms (median, Rust vs DLL). [Release speed results](tasks/P4-88-speed-result.md) |

## Proposed README text

JPEG export uses the native Rust libjpeg-turbo port. Its sequential encoder uses SSE2 Huffman coding and AVX2 colour conversion and downsampling for packed 4:2:0 RGB input. The JPEG byte stream matches the shipped JPEG 8 library on the release test matrix. [Release timings and verification](docs/tasks/P4-88-speed-result.md)
