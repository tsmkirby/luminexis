# P4-88 libjpeg-turbo 3.2.1 Rust port

## Phase 1 in progress

- Added the dependency-free `ports/lx-jpeg` crate with upstream attribution and license notices. The Rust codec has no native JPEG dependency. The shipped DLL is used by the oracle driver only.
- Implemented full-image sequential and progressive DCT decoding with Huffman and arithmetic entropy coding, 8- and 12-bit DCT samples, restart intervals and intermediate coefficient output. Implemented predictive Huffman lossless decoding with predictors 1 through 7 and point transforms.
- Implemented ISLOW, IFAST and FLOAT inverse transforms at 8x8, all 16 scaled IDCT sizes and per-component scale selection. ISLOW uses Rust SSE2 on x86-64 for full-size 8-bit blocks. IFAST and FLOAT reproduce the x86 SSE2 arithmetic via Rust scalar instructions. Fancy triangle upsampling, box/integral upsampling, RGB and the extended channel layouts, grayscale, YCbCr, CMYK and YCCK are covered by the whole-image path.
- The source archive matches the MSYS2 3.2.1-1 recipe SHA-256. The oracle is a staged copy of darktable 5.6.2's `libjpeg-8.dll`, byte-identical to UCRT64's DLL. ABI 80 was confirmed. The DLL dispatch probe confirmed AVX2 for default 8-bit ISLOW, h2v1/h2v2 fancy upsampling and eligible RGB conversion/merged output, SSE2 for IFAST and FLOAT, and scalar h1v2 fancy upsampling on this build. Forced modes were run in separate processes.

## Verification

- **113 coefficient files matched byte-for-byte**, comprising 110 DLL-generated fixtures and three upstream fixtures. The generated set covers odd sizes, gray/RGB/YCbCr/CMYK/YCCK, 8/12-bit, sequential/progressive, Huffman/arithmetic, and restart markers.
- **9,894 full-size pixel checks matched** across 3,298 cases each in CPU-default, forced SSE2 and forced scalar DLL modes. These cover valid output layouts, relevant fancy/box branches, and all three DCT methods.
- **67 RAW previews matched** for all three IDCT methods under the shipped default dispatch (201 pixel comparisons). The extractor selected the largest complete DCT JPEG it found per RAW. It found no complete DCT JPEG in 21 of the 88 source files. All 88 original hashes were checked against their manifests and rechecked after reading.
- **384 scaled pixel comparisons matched**, exercising 1/8 through 16/8 output sizes, six sampling layouts, fancy on/off and 8/12-bit variants. **45 8-to-12-bit pixel comparisons matched**, covering all three DCT methods and five scales. **147 lossless pixel comparisons matched**, covering seven precisions, seven predictors, three input color layouts, point transforms and restart rows.
- **24 synthetic lossy DNGs matched the RawSpeed archive's pixel plane** when their JPEG segments were decoded by standalone Rust and copied to the same strip or clipped tile region. The archive was rebuilt using the existing RawSpeed oracle driver. This comparison covers 4:4:4, 4:2:2 and 4:2:0 with sequential/progressive Huffman and arithmetic. The ten supplied DNGs in the RawSpeed manifest contained no Compression 0x884c in the primary TIFF IFD chain or SubIFDs.
- Before the continuation, **71 damaged stream probes** yielded 35 clean, pixel-matching outputs, 12 warning/warning outcomes, four fatal/fatal outcomes, 16 DLL warning/Rust fatal outcomes and four DLL clean/Rust fatal outcomes.
- **Baseline speed.** Single-threaded in-memory default decode of a DLL-generated 1537x1025 quality-85 4:2:0 JPEG averaged **20.787 ms Rust vs 8.532 ms DLL** over 50 iterations on this machine, with the same sampled checksum. The DLL driver consumes scanlines. Rust retains the coefficient planes and the complete interleaved output. File I/O and startup are outside both measurements.

## Phase 1 continuation

- Added packed RGB565 output with the DLL's ordered-dither behavior for both nonzero dither modes. **6,804 RGB565 comparisons matched**, split evenly across default CPU dispatch, forced SSE2 and forced scalar. The matrix covers gray, RGB and YCbCr, 8-bit, 12-bit and promoted 8-to-12-bit, all three IDCT methods, narrow and odd dimensions, three scales and fancy/box upsampling. Rust returns one contiguous `u16` word per pixel. The 12-bit DLL advances in sample units after each packed pair, leaving unwritten words. The oracle reads the written slots only.
- Added one-pass palette quantization with no dithering, Bayer ordered dithering and serpentine Floyd-Steinberg. **756 tests matched** in both the component-major color map and the pixel indices, covering 8- and 12-bit output, grayscale, RGB and the extensions, YCbCr, CMYK and YCCK.
- Added two-pass palette selection and caller-provided three-channel palettes. **756 two-pass requests and 108 external palette cases matched** in the color map and index plane. Two-pass requests for other supported component counts fall back to one pass, as in the DLL. The 12-bit non-RGB DLL path uses out-of-range table data in its distance calculation. The port reproduces the observed values and cache behavior for the tested cases.
- Added a scanline reader with left-aligned horizontal crop and vertical skip. **1,440 region comparisons matched**, including adjusted offsets, narrow crops, 8- and 12-bit output, three scales, odd heights, bottom clamping, RGB565 and one-pass quantization. The reader entropy-decodes the full JPEG up front, reconstructs only the selected DCT columns, and writes complete rows into caller-provided storage. Scanline output with two-pass quantization remains open.
- Added a buffered decoder that advances complete input scans, exposes the current DCT coefficients, and can render the same scan with different output options. **528 partial-scan outputs matched**, with and without progressive block smoothing, for Huffman and arithmetic streams at 8 and 12 bits and three scales. Suspended sources and output while a scan is still arriving remain open.
- Added raw component output before upsampling and color conversion. **432 comparisons matched** visible component dimensions, sampling factors, IDCT sizes and samples, including 8-to-12-bit output and native 8- and 12-bit output.
- Added marker and entropy warnings, restart resynchronization and truncated Huffman concealment. All **71 diagnostic probes** now match the DLL's warning sequence, parameters and fatal class: 39 clean outputs, 28 warning outputs and four fatal results. All **67 outputs** with pixels matched byte-for-byte. This matrix measures a sequential Huffman fixture and does not establish full malformed-stream parity.
- Added explicit unknown output for unknown input color spaces. **36 passthrough comparisons matched** for 2-, 5- and 10-component frame headers. Distinguished `JCS_RGB` from `JCS_EXT_RGB`, which use different one-pass palette allocation priorities.

## RawSpeed lossy DNG integration

- Wired Compression `0x884c` to the Rust JPEG scanline decoder. The dispatch widens 8-bit output into the uncropped 16-bit image and clips partial edge tiles using RawSpeed's copy bounds. Changes in `lx-rawspeed` are limited to the JPEG dispatch and its local Cargo dependency.
- **24 synthetic lossy DNGs** matched the archive's complete dumps through the production decoder, covering strips and clipped tiles, three subsampling ratios, and Huffman/arithmetic in both sequential and progressive modes. A separate **OpcodeList2 fixture** also matched the archive.
- `compare_family.ps1` passed **20/20** comparisons across ten corpus DNGs and worker counts 1 and 8. The script rehashed each input after comparison. The inventory confirmed that all corpus DNGs use other compression values.

## Decoder speed continuation

- Added bulk entropy refill for plain JPEG bytes and a sequential AC lookup that can read two coefficients per hit while preserving required refill boundaries. Added SSSE3 8-bit YCbCr-to-RGB/BGR and SSE2 2x2 fancy upsampling for interior pixel pairs.
- An optimization run measured **11.983 ms Rust vs 8.436 ms DLL** per in-memory decode of the 1537x1025 4:2:0 fixture over 50 iterations. On the final build, the median of three paired 100-iteration runs was **20.085 ms Rust vs 12.629 ms DLL**. Host timings varied between runs. Both benchmarks used one decode thread and produced the same sampled checksum. The final Rust-to-DLL ratio was **1.59x**, so the speed target remains open.
- All **4,726,275** samples of the speed fixture matched the DLL. Eight concurrent Rust decodes also reproduced the entire serial output.

- Re-ran the complete 113-file coefficient matrix, the 9,894 full-size pixel comparisons, the additional decoder feature matrices and all 201 RAW-preview comparisons with the optimizations. The first full rerun encountered Windows sharing violation 32 when a live oracle executable was rebuilt. The completed run kept its executables fixed.

## P4-88 worktree continuation

- Added two-pass scanline palette selection and indexed output. The first pass samples the full image. The DLL's second pass starts at the left edge of the saved rows even after horizontal crop adjusts the reported offset and row width, and its skip API returns JPEG 8 code 48 on two-pass requests. The Rust reader follows both behaviors, including one-pass fallback for other output component counts. **1,836 palette/index comparisons and 16 skip diagnostic comparisons matched**, spanning 8- and 12-bit output, full and cropped rows, three scales, all dither modes, and Huffman and arithmetic streams. The existing **1,440** cropped and skipped scanline comparisons also passed.
- Added `StreamingDecoder` with incremental marker parsing, a compressed input byte limit, explicit end-of-input, and a completed-scan status. It separates temporary byte shortages from final truncation and keeps completed coefficients and warnings available. **528 progressive scanline outputs from byte-at-a-time Rust input matched the pinned DLL**, with both entropy coders, both precisions, three scales and smoothing on/off. The DLL used a byte-at-a-time suspending source for the 264 Huffman cases and a complete source for the 264 arithmetic cases. The 528 Rust complete-slice comparisons passed as well. Both buffered APIs can open an independent scanline reader from the latest completed scan. The current API buffers compressed input and starts entropy decoding at scan boundaries. MCU-level suspension and output from an in-progress scan remain open.
- Added JPEG 8 numeric code accessors and distinct diagnostics for additional malformed marker and table classes. The expanded diagnostic gate now checks codes, message classes and available parameters, and exits unsuccessfully on a mismatch. **102 damaged inputs matched**, with **70 byte-identical pixel outputs** and 32 fatal cases. Coverage includes SOI/SOF/SOS structure, precision, sampling, lengths, table selectors and arithmetic conditions, and the earlier entropy damage cases. Full error and warning coverage remains open.
- Re-ran the RawSpeed DNG gate. **20/20 corpus comparisons, 24 synthetic lossy DNGs and one OpcodeList2 fixture passed.** The RAW preview gate matched all **201** outputs from 67 previews.
- Verified **113 coefficient files** on the final build and reran the **9,894** full-size pixel comparisons across default, forced SSE2 and forced scalar DLL dispatch during the continuation. The RGB565, one-pass and two-pass palettes, external palettes, scanline, buffered, raw component, unknown color, lossless, scaling and 8-to-12-bit regression matrices passed. All six Rust tests and Clippy passed.

## Encoder-first continuation

- Added safe `encode_rgb` and `encode` entry points for packed 8-bit inputs. The compressor writes sequential and progressive DCT JPEG with ISLOW, IFAST or FLOAT, standard or optimized Huffman coding, or arithmetic coding with configurable conditioning. It accepts standard and custom quantization tables, both force-baseline settings, caller-selected integral sampling factors, smoothing, restart intervals, and default or custom progressive scan scripts. The Export entry point accepts JFIF settings, Adobe emission control, ordered APP and COM payloads, and an ICC profile that is split into APP2 markers.
- Added predictive Huffman compression for 2- to 16-bit samples, predictors 1 through 7, point transforms and whole-row restart intervals. The Rust crate remains dependency-free. The DLL is invoked only by the test driver.
- **3,457 generated cases matched byte-for-byte in each DLL mode**, default dispatch and forced SSE2. The harness feeds the same packed sample buffer to both encoders and compares the entire files. It covers all qualities 1 through 100 with both force-baseline settings and all three FDCT methods, custom tables, all 1,046 legal integral sampling layouts for one, three, or four components, RGB extensions and grayscale/CMYK/YCCK, several content patterns, odd and one-pixel dimensions, progressive refinement, arithmetic conditioning, lossless prediction, and ICC chunk boundaries. Regression cases exercise incomplete bottom MCU rows and Huffman symbols that cross the bit accumulator's byte boundary.
- **201 encodes from 67 decoded RAW previews matched byte-for-byte** under the default DLL dispatch. Each preview supplied the same packed RGB bytes to both encoders for quality-85 4:2:0 baseline, quality-95 optimized 4:4:4 sequential, and quality-95 4:2:0 progressive output.
- Added an SSE2 ISLOW and integer quantization path, an SSSE3 RGB-to-YCbCr path, and batched Huffman output. On a 1537x1025 generated RGB image with quality 85, 4:2:0 and standard Huffman tables, the median of three 50-iteration runs was **16.841 ms Rust vs 6.110 ms DLL**, with identical 1,197,296-byte JPEGs. The first implementation took 26.343 ms Rust. Timings use memory input and output and exclude fixture I/O. Encoder speed parity remains open.
- Nine Rust tests and Clippy passed. The decoder coefficient matrix also matched all 113 files. RawSpeed verification passed **20/20 corpus outputs**, **24 synthetic lossy DNGs** and **one OpcodeList2 fixture**.

## Speed parity continuation

- Sequential Huffman compression now skips zero AC coefficients using an SSE2 nonzero mask in zigzag order. The bit writer batches output in a 64-bit reservoir and checks for stuffed bytes before appending a group. Packed RGB conversion uses AVX2 on supported CPUs and retains the SSSE3 path. ISLOW loads complete unsubsampled blocks directly from their strided input planes. The `encode_rgb` signature and options are unchanged.
- The decoder writes interior 8-bit ISLOW blocks directly into the component plane. A DC-only shortcut preserves the SIMD rounding and saturation rules. Sequential Huffman decoding uses the already-zeroed coefficient planes on the first scan. RGB/BGR conversion and fancy h2v2 upsampling use AVX2 with SSSE3 or SSE2 fallbacks. Fancy h2v1 has an SSE2 interior kernel.
- On the 1537x1025 quality-85 4:2:0 fixtures, single-threaded in-memory encoding took **11.911 ms Rust vs 5.959 ms DLL**. Decoding took **11.621 ms Rust vs 8.546 ms DLL**. These are medians of three paired runs, with 50 iterations per encoder run and 100 per decoder run. The session's initial single runs measured 16.317 ms Rust vs 5.887 ms DLL for encoding and 12.057 ms Rust vs 8.425 ms DLL for decoding. The final encoder and decoder were **2.00x** and **1.36x** the DLL's times.
- The speed fixtures produced identical JPEG bytes and matched all **4,726,275 decoded samples**. Eight concurrent Rust encodes and decodes each reproduced the complete serial result. The **3,457-case encoder matrix** passed against both default and forced SSE2 DLL dispatch, and all **201 RAW-preview encodes** matched.
- The decoder passed all **113 coefficient comparisons**, **9,894 full-size pixel comparisons**, **6,804 RGB565 comparisons** and **102 diagnostic cases**. The palette, crop and skip, buffered and streaming, raw component, unknown color, lossless, scaling, and 8-to-12-bit matrices also passed. Nine Rust tests and Clippy passed.
- The RawSpeed DNG gate passed **20/20 corpus comparisons** at worker counts 1 and 8, **24 synthetic lossy DNGs** and **one OpcodeList2 fixture**. The decoder matched **201 RAW preview outputs** from 67 previews and rechecked all 88 source hashes.

## AVX2 forward transform and stage profiling

- Added opt-in stage timing for the pinned DLL and the Rust benchmark examples. The DLL hooks its active callbacks and reports encoder dispatch RVAs. On the default CPU dispatch those RVAs are FDCT `0x14080`, quantization `0x14a20`, Huffman `0x4b60`, color conversion `0xc5a0`, and h2v2 downsampling `0xfe80`. The 3.2.1 x86-64 source provides the Huffman encoder in `jchuff-sse2.asm`.
- Ported the two-pass ISLOW butterfly, transpose, and reciprocal-quantization operations from `jfdctint-avx2.asm` and `jquanti-avx2.asm`. Ported the h2v1/h2v2 pair sums and alternating rounding biases from `jcsample-avx2.asm` for complete source blocks. The existing SSE2 FDCT and scalar edge extension remain available through dispatch. Sequential Huffman now prepares the combined code and amplitude-field width once per table and fills the full 64-bit reservoir before emitting a word, following `jchuff-sse2.asm`. Packed RGB conversion initializes reserved plane storage directly. The `encode_rgb` signature and options are unchanged.
- Stage timing distinguishes entropy, color, sampling, transforms, and sample or pixel-buffer work. Rust's fused transform timing includes quantization and block traffic. The DLL reports forward quantization separately and includes dequantization in IDCT. Memory traffic inside a kernel is included in its stage. The DLL's residual includes controller work, allocation, memory traffic outside the hooks, and hook overhead. Instrumented runs are diagnostic. Use the ordinary benchmarks for end-to-end comparison.
- A final instrumented 100-iteration run measured encoder entropy at **7.07 ms Rust vs 4.70 ms DLL**, forward transform and quantization at **1.53 ms Rust vs 0.65 ms FDCT + 0.14 ms quantization DLL**, and color conversion at **1.03 ms Rust vs 0.53 ms DLL**. Rust sample preparation took **1.39 ms** including downsampling, edge extension, block storage and timing overhead. The DLL measured **0.07 ms** for downsampling and **0.15 ms** for sample loading and centering.
- On the same run, decoder entropy took **7.57 ms Rust vs 7.35 ms DLL**, IDCT with dequantization **0.91 vs 0.87 ms**, color conversion **0.44 vs 0.36 ms**, and upsampling **0.42 vs 0.19 ms**. Rust spent **0.81 ms** allocating and zeroing pixel buffers and **1.36 ms** appending output rows. Before the row change, allocation and zeroing accounted for **2.34 ms** in the earlier instrumented run. The DLL benchmark uses one caller-owned 8-bit output row. The Rust benchmark builds the entire 16-bit output buffer.
- Windows Performance Toolkit's `xperf` kernel session returned `Invalid flags (0x3ec)`. Stage timing used the DLL callback hooks and the Rust benchmark build.
- The uninstrumented medians of three paired runs at 100 iterations each on the existing 1537x1025 quality-85 4:2:0 fixtures were **9.597 ms Rust vs 6.102 ms DLL** for encoding (1.57x) and **11.807 ms Rust vs 8.680 ms DLL** for decoding (1.36x). The encoder produced the identical 1,197,296-byte JPEG and the decoder matched all 4,726,275 output samples. Both speed targets remain open.
- The default and forced-SSE2 encoder matrices each passed **3,457 cases**, and all **201 RAW preview encodes** matched. The RAW preview decoder matched **201 outputs from 67 previews** and rechecked all 88 original hashes. The decoder matched **113 coefficient files**, **9,894 full-size pixel outputs**, **6,804 RGB565 outputs**, and **102 diagnostic cases**, including 70 matching pixel outputs. The palette, crop and skip, buffered and streaming, raw component, unknown color, lossless, scaling, and 8-to-12-bit matrices also passed. All nine Rust tests and Clippy passed. RawSpeed matched **20/20 corpus comparisons**, **24 synthetic lossy DNGs**, and **one OpcodeList2 fixture**.

## 12-bit lossy compression, sequential scripts and raw input

- Added `encode_12` for packed 12-bit samples in `u16` storage. It uses the shared compressor pipeline with the 12-bit color center, scalar ISLOW, IFAST and FLOAT, and extended Huffman categories. Sequential Huffman uses optimized tables when using the standard table configuration, as in the DLL. The `encode_rgb` API is unchanged.
- `Progression::Custom` accepts sequential scripts that transmit each component once. Each scan uses its own geometry, restart interval, entropy state and table emission. Both Huffman and arithmetic coding are supported.
- Added `encode_raw` and `encode_raw_12` for downsampled component planes. Each plane has an explicit sample stride and supplies the padding for partial blocks at the edges. The encoder generates dummy MCU blocks. **324 raw input cases** matched the shipped DLL byte-for-byte, including fractional sampling, nonzero row padding, both precisions, and sequential, progressive and arithmetic output.
- The shipped DLL matched **645 12-bit lossy cases** in each of default and forced SSE2 dispatch, and **192 sequential script cases**, byte-for-byte. The 12-bit matrix covers packed RGB variants, grayscale, YCbCr, CMYK and YCCK, all three forward transforms, both entropy coders, progressive scripts, smoothing, custom quantizers, restart markers and ICC metadata. The sequential script matrix covers both precisions, optimized and standard Huffman tables, arithmetic coding, reordered scan groups, and restart intervals derived from each scan's MCU width.
- RawSpeed matched **20/20 corpus comparisons**, **24 synthetic lossy DNGs** and **one OpcodeList2 fixture** on the combined build.

## Huffman, IDCT and output construction

- Ported the AC coefficient shuffle, negative amplitude preparation and zero mask from `jchuff-sse2.asm`. The 3.2.1 x86-64 source uses this SSE2 Huffman kernel on the pinned DLL's AVX2-capable default dispatch.
- Ported the AVX2 ISLOW IDCT butterfly and inverse transpose from `jidctint-avx2.asm`. The decoder retains the existing SSE2 path for x86-64 systems without AVX2. Fancy h2v1 now uses AVX2 interior groups with the existing SSE2 and scalar edge paths. The full-image decoder writes color output into reserved image storage directly. One-pass quantization still uses an intermediate color row.
- Three paired 100-iteration runs on the original 1537x1025 quality-85 fixtures measured median times of **9.052 ms Rust vs 5.979 ms DLL** for encoding and **10.826 ms Rust vs 8.446 ms DLL** for decoding. The encoded JPEG matched all 1,197,296 bytes, and the decoded image matched all 4,726,275 samples. Both speed gates remain open. Eight concurrent encodes and decodes matched the complete serial results.
- The final encoder matched the existing **3,457-case matrix** in each DLL dispatch mode and **201 RAW preview encodes**. The decoder matched **113 coefficient files**, **9,894 full-size pixel outputs**, **6,804 RGB565 outputs**, and **201 RAW preview outputs**. The RAW preview gate rechecked all 88 original hashes. All nine Rust tests passed in debug and release, and Clippy passed with all targets and features.
- The palette, crop and skip, buffered and streaming, raw component, unknown color, lossless, scaling, and 8-to-12-bit decoder matrices also passed. All **102 diagnostic cases** matched in numeric codes, message classes and parameters. All **70 cases** yielding pixels matched byte-for-byte.

## Lossless transforms, compressor tables and in-progress Huffman output

- Added coefficient-domain `transform` for rotate 90/180/270, horizontal and vertical flips, transpose, transverse, destination-coordinate crop and extension, grayscale, and perfect/trim edge rules. Added the jpegtran marker copy modes, ICC replacement, EXIF size updates, JFIF/Adobe handling, progressive and optimized Huffman, arithmetic, and restart options. Export's `encode_rgb` signature and defaults are unchanged.
- Built the pinned upstream jpegtran driver from `jpegtran.c`, `transupp.c`, `cdjpeg.c`, and `rdswitch.c` using the UCRT64 JPEG 8 import library. Its PE imports `libjpeg-8.dll`. The oracle stages the original darktable DLL, SHA-256 `22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605`. The DLL supplies the coefficient I/O and compression APIs. The transform helpers are compiled into the driver because the DLL does not export them.
- **2,640 transformed JPEGs matched byte-for-byte**, including both precisions, asymmetric sampling, odd sizes, signed and forced crop coordinates, extension, grayscale, marker policies, all output coding modes, and restart intervals. **104 rejected cases** matched the reference classes, covering color conversion, crop, perfect, and an invalid quantizer selector on an unscanned component. **201 transforms from the 67 corpus RAW previews** also matched.
- Added `encode_tables`, `encode_abbreviated`, and `encode_abbreviated_12` for shared tables and packed DCT images. The DLL reference calls `jpeg_write_tables` and then `jpeg_start_compress(..., FALSE)` on the same compression object for abbreviated images. **300 tables-only streams and 300 abbreviated images** matched, covering wide and custom quantizers, both precisions, sequential and progressive scripts, Huffman and arithmetic, restart intervals and ICC metadata.
- Added opt-in MCU-level input suspension and `render_available` for Huffman DCT JPEGs. A suspended MCU leaves the coefficient, Huffman, restart and warning state at the last committed MCU. Available output accounts for fancy vertical upsampling and progressive DC smoothing lookahead. The existing constructor keeps its completed-scan behavior. The new prefix oracle fixes the number of bytes visible to the DLL's suspending source and reads scanlines until it suspends. **8,448 prefix cases matched**, consisting of 6,096 partial rasters and 2,352 suspensions before any output. The matrix feeds Rust one byte at a time and covers sequential and progressive Huffman, 8- and 12-bit input, four sampling layouts, restart intervals, three scale and IDCT setting pairs, and smoothing and fancy upsampling.
- The existing encoder matched **3,457 cases** in each of default and forced SSE2 dispatch, plus **645 12-bit lossy encodes** in each dispatch mode, **324 raw inputs**, and **192 sequential scripts**. The decoder matched all **113 coefficient files**, **9,894 full-size pixel outputs** and **6,804 RGB565 outputs**. Completed buffered and streaming scans, palettes, crop and skip, raw components, unknown color, scaling, 8-to-12-bit output, and predictive lossless regression matrices passed. The RAW preview encoder and decoder each matched **201 outputs** from 67 previews. The extraction gate confirmed all 88 original hashes before and after reading. All ten Rust tests passed in debug and release, and Clippy passed with all targets and features.
- Aligned missing and out-of-range AC Huffman selector diagnostics with the reference. The expanded gate matched codes, message classes and parameters for **104 damaged inputs**, including all **70 pixel outputs**.
- RawSpeed DNG verification passed **20/20 corpus comparisons** at one and eight workers, **24 synthetic lossy DNGs** and the **OpcodeList2 fixture**.

## In-progress arithmetic and predictive lossless output

- Extended `StreamingDecoder::with_mcu_suspension` to arithmetic DCT and predictive lossless scans. A suspended arithmetic MCU discards its trial coefficient changes and arithmetic probability, register, predictor and restart state. Predictive lossless commits decoded differences by MCU and reconstructs a row only after all of its differences are available. The original scan-boundary constructor remains available.
- The arithmetic prefix matrix matched the corresponding rows from **4,752 complete-input DLL scan comparisons**, including **3,348 partial rasters** and **1,404 prefixes without output**. The pinned DLL raises `JERR_CANT_SUSPEND` when the arithmetic entropy source runs short. The matrix covers sequential and progressive input, both DCT precisions, three sampling layouts, restart intervals, scaling and smoothing.
- Predictive lossless matched the DLL's suspending source in **2,016 prefix comparisons**, including **1,680 partial rasters** and **336 prefixes without output**. The matrix covers six precisions across the 8-, 12- and 16-bit scanline APIs, all seven predictors, point transforms, grayscale and RGB, and restart rows.
- RawSpeed matched **20/20 DNG corpus outputs**, **24 synthetic lossy DNGs**, and **one OpcodeList2 fixture** after the scan-suspension changes.

## Compressor and coefficient transform continuation

- Added custom DC and AC Huffman codebooks and per-component table selectors for packed DCT compression through `HuffmanTables`. **864 complete JPEGs, tables-only streams and abbreviated images** matched the pinned JPEG 8 DLL. The matrix includes separate table slots 2 and 3, both DCT precisions, three FDCT methods, optimized and progressive scans, split sequential scans, and restart rows.
- Added `ScanlineEncoder` for buffered packed scanline ingestion, ordered APP and COM marker writes, and `JpegDestination` for retryable destination writes after compression. **324 complete and abbreviated JPEGs** matched the pinned DLL, including both DCT precisions, lossless up to 16 bits, Huffman/arithmetic, restart rows and ICC split boundaries. The Rust retry test covers a temporary destination failure after a short write and checks that no bytes are duplicated. Export's `encode_rgb` interface is unchanged.
- Added jpegtran roll and wipe, including neutral fill, flatten and edge reflection, plus coefficient-domain drop with matched sampling, common quantizers or `-trim` requantization. The upstream jpegtran driver matched **800 roll/wipe JPEGs and 50 rejections**, and **640 drop JPEGs and 21 rejections**. Drop covers signed placement, clipped edge iMCUs, grayscale insertion, quality differences, and 8- and 12-bit source data.

## TurboJPEG 3 continuation

- Started a typed Rust `turbojpeg` module. The oracle loads the installed `C:/msys64/ucrt64/bin/libturbojpeg.dll`, SHA-256 `ef0d307eded65e2057ddce4fd155227c1b38c73d3d0ab8348d1b488e7c03e00f`. The pinned source build fallback was unnecessary.
- **4,900 buffer geometry comparisons and all 16 scale factors matched**. Packed compression matched **920 JPEGs** through the 8-, 12- and 16-bit APIs. Tests vary pixel layout, pitch, row order, coding mode, precision, sampling, restart rows, and metadata. Both planar YUV compression layouts matched **432 JPEGs**, including odd dimensions, independent and shared row strides, all subsampling modes, and Huffman/arithmetic.
- Packed decompression matched **2,040 rasters**, with bottom-up output, row padding, crop, scaling, 8-to-12-bit promotion, and predictive input across all three sample storage types. **62 headers and multi-segment ICC profiles** also matched. The comparisons exposed that low-precision predictive output fills the extra RGB channel with the sample type's maximum. The shared converter now follows that rule.
- Planar decompression matched **432 buffers**, covering contiguous and separate planes, odd dimensions, 1/1, 1/2 and 13/8 scaling, and all nine subsampling modes. Packed-to-planar and planar-to-packed color conversion matched **864 buffers**, including padded rows and bottom-up storage.
- The [port completion checklist](../ports/libjpeg-turbo.md#port-completion-checklist) maps the pinned public API to Rust entry points and lists the open gates.

## Combined regression gate

- The existing decoder matrices matched **113 coefficient files**, **9,894 full-size rasters** and **6,804 RGB565 rasters**, with CPU-default, forced SSE2 and forced scalar pixel dispatch. Palette, crop and skip, buffered output, raw component, unknown color, predictive lossless, scaling and 8-to-12-bit matrices passed. The Huffman prefix oracle matched **8,448 cases**. The diagnostic oracle matched **104 outcomes**, including all **70 pixel outputs**.
- The existing encoder matrix matched **3,457 cases** in each of default and forced SSE2 dispatch. The original jpegtran transform matrix matched **2,640 complete files** and **104 rejections**. An additional **645 12-bit encodes**, **324 raw inputs**, **192 sequential scripts** and **600 tables-only or abbreviated files** matched. RAW preview decode, encode and transform each matched **201 outputs from 67 previews**. The extraction gate rechecked all 88 source hashes.
- RawSpeed passed **20/20 corpus DNG comparisons**, **24 synthetic lossy DNGs** and **one OpcodeList2 fixture** on the combined changes. All **12 Rust tests** passed in debug and release. Clippy passed with all targets and features.

## Stateful JPEG and TurboJPEG continuation

- Standalone compressor, core decoder, and full decoder dimension calculations matched **1,812 results** against the shipped JPEG 8 DLL. The oracle covers predictive images, asymmetric component sampling, all 16 DCT scale sizes, extreme scale ratios, quantized component counts, and recommended output row heights.
- `RawEncoder` matched **324 JPEGs** submitted in 8- or 12-bit iMCU groups. `RawDecoder` matched **240 iMCU sequences** byte-for-byte, including the padding within partially visible sample blocks and the full-resolution output cursors. The encoder buffers submitted samples through `finish`. The decoder buffers coefficients and reconstructs samples one iMCU group at a time.
- Public coefficient writing matched **560 JPEGs** against `jpeg_copy_critical_parameters` and `jpeg_write_coefficients`, including copied blocks and caller-written DC and AC data, both DCT precisions, and sequential, progressive and arithmetic output. Palette replacement matched **144 indexed output passes**, each applying one of three successive palettes to the same decoder.
- Custom APP/COM processors, saved-marker limits and restart resync matched **192 decoder cases**. The restart oracle compares callback arguments and output pixels for default recovery, discard, leave unread and scan to the next marker. The marker oracle includes an APP14 override and segments after entropy data.
- Sent-table and reuse behavior matched **six sequences** containing **12 tables-only streams, 12 images and 12 decoded rasters**. The matrix changes individual DQT/DHT flags, checks partial table loading and exercises abort and reuse. Buffered and streaming decoder abort retains reusable tables. `ScanlineEncoder::abort` clears pending rows and per-image markers.
- TurboJPEG transform sizing and filtering matched the installed DLL for **1,000 byte-identical JPEGs**, **100 filter-only results**, and **40 rejected requests**. The matrix includes multi-output requests, callback geometry and incoming coefficients including tested padding, coefficient edits, rotation and flip, crop, grayscale, metadata policy and EXIF size updates.
- TurboJPEG BMP/PPM/PGM I/O matched **1,696 loads, 96 saved files and 72 rejected loads**. Saved files matched byte-for-byte. The load comparisons cover all defined pixel channels and omit the DLL's unspecified row padding and X bytes. Rust gives those bytes deterministic values. The 32-bit BMP direct BGRX path retains the stored fourth byte.
- The encoder regression matched **3,457 complete JPEGs** and **600 tables-only or abbreviated files**. The existing jpegtran comparisons matched **2,640 JPEGs and 104 rejections**, **800 roll/wipe JPEGs and 50 rejections**, and **640 drop JPEGs and 21 rejections**. All **104 damaged-input outcomes** and all **70 corresponding pixel outputs** matched. The 12 Rust tests passed in both debug and release, and Clippy passed with all targets and features. The `encode_rgb` API and output defaults used by Export stayed stable.
- The RawSpeed gate passed **20/20 corpus DNG comparisons** at one and eight workers, **24 synthetic lossy DNGs** and **one OpcodeList2 fixture**.

## Standalone call sequencing, diagnostics and SSE2 continuation

- `turbojpeg::Handle` persists all 26 numeric parameter values, validates their mode and version constraints, and reuses JPEG tables across packed calls. The installed DLL matched **7,396 state, operation and diagnostic observations** and **17 encoded or decoded outputs**. This includes both restart setters, repeated compression, persistent scaling and crop, scan-limit failure and recovery, error-string consumption, retained ICC metadata after tables-only input, and decoding an abbreviated image with retained tables. The suite also checks eight allocation sizes, including zero and capacity overflow.
- The JPEG 8 diagnostic catalog covers **129 codes**. The shipped DLL matched **413 formatting and callback observations**, including integer and string parameters, unknown-code fallback, first-warning suppression, trace thresholds, resets, and a custom emit callback that selectively forwards to the configured output callback.
- `TransformWorkspace` lets callers request geometry before coefficient reading, then adjust parameters, copy markers, and execute. The standalone driver calls the upstream helpers against the shipped DLL. It compared `jpeg_has_multiple_scans` after header input and `jpeg_input_complete` after coefficient input, workspace geometry, adjusted component sampling and quantizers, and **1,380 complete JPEGs**. **240 imperfect workspace requests** matched. A JPEG 8 scale probe on a 39?35 file produced a byte-identical 20?18 top-left crop at 1/2 and failed with `Bogus virtual array access` at 2/1.
- The extra TurboJPEG planar matrix covers all 16 scale factors, odd and tiny dimensions, all nine subsampling modes, both output layouts, and sequential and progressive input. **3,864 rasters matched**. The probe records **744 differing outcomes** where requested padded plane extents exceed reconstructed block samples. For example, a 1?1 4:2:2 image at 1/8 scale has one reconstructed luma sample per row, while the DLL's planar copy requests two. Rust rejects this geometry.
- Ported the 8-bit IFAST SSE2 forward and inverse DCT butterflies. The encoder reuses the SSE2 reciprocal quantization path when the divisors permit it. The decoder writes full IFAST blocks through the same strided interface as ISLOW. Both preserve the reference's signed high-word multiply and saturation rules. Export retains the `encode_rgb` API and its default ISLOW path.

## Continuation regression and speed

- The release encoder matched **3,457 JPEGs in each of default and forced SSE2 DLL dispatch**. The decoder matched **110 generated coefficient files**, **9,624 full-size rasters**, **6,804 RGB565 rasters**, and **104 damaged-input outcomes**, including all 70 rasters from the damaged-input set. The TurboJPEG transform oracle passed **1,100 results and 40 rejections** after the marker refactor. All 12 Rust tests passed in debug and release. Clippy passed with all targets and features.
- RawSpeed matched **20/20 corpus DNG comparisons** across one and eight workers, **24 synthetic lossy DNGs**, and the **OpcodeList2 fixture**.
- The final numbers are medians of three paired release runs of 100 iterations on the 1537?1025 quality-85 4:2:0 fixtures with default DLL dispatch. Each encoder comparison verified all **1,197,296 bytes**. A separate full-raster comparison verified all **4,726,275 samples** on the decode fixture.

| Operation | Rust (ms) | DLL (ms) | Rust / DLL |
| --- | ---: | ---: | ---: |
| ISLOW encode | 8.951 | 5.892 | 1.52? |
| ISLOW decode | 10.807 | 8.457 | 1.28? |

## Remaining gates

The [port checklist](../ports/libjpeg-turbo.md#port-completion-checklist) has **31 of 40** checked. The nine open gates are:

- **Compressor lifecycle and scanline suspension.** `ScanlineEncoder` buffers the raster through finish. Returning the DLL's accepted-row count during suspension requires an incremental compressor with transactional MCU output and restart state.
- **Destination managers.** `JpegDestination` retries writes from a completed JPEG. Custom init, refill and termination need to run inside the incremental codec to match header, entropy and finish boundaries.
- **Source managers.** `StreamingDecoder` accepts caller-pushed bytes. It needs parser-driven init/refill/skip/term calls on a stable source and restart callbacks that retain their checkpoint on suspension.
- **Decoder sequencing.** The standalone header and EOI queries are covered. The input controller needs a resumable next-SOS phase for `jpeg_finish_output`, `jpeg_finish_decompress` and the finer `jpeg_consume_input` return states.
- **Diagnostics.** The catalog and callback policy match independently. The encoder and decoder still need to deliver trace events and error/warning hooks at each codec call site.
- **Transupp.** Staged ordinary transforms, marker copying, and perfect checks matched. Drop still uses a combined convenience entry point. The pinned ABI's scale fields did not provide a reference resampler in the probe. The 1/2 operation retained a cropped coefficient grid and the 2/1 operation tried to access unavailable blocks.
- **TurboJPEG handles.** The parameter store and tested packed paths match. The memory cap and no-reallocation policy still need codec support. Warning interruption during packed entropy decoding and the stateful planar, transform, and image-file entry points remain open.
- **TurboJPEG planar decode.** The scaled block-bound discrepancy above prevents whole-buffer parity at the affected dimensions. Uncommon error and warning outcomes also remain open.
- **Speed.** The release ISLOW path still trails the DLL. Stage profiling found entropy and scan setup dominated both Rust fixtures. The IFAST kernels address a separate dispatch path. The remaining x86-64 kernels and ISLOW throughput gap stay open.

## Reproduce

From the worktree root in PowerShell:

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:PYTHONDONTWRITEBYTECODE = '1'
& ports/lx-jpeg/oracle/build.ps1
& ports/lx-jpeg/oracle/build.ps1 -OutputSubdir oracle-steps
cargo test --offline --manifest-path ports/lx-jpeg/Cargo.toml
cargo clippy --offline --all-targets --manifest-path ports/lx-jpeg/Cargo.toml -- -D warnings
cargo build --offline --release --examples --manifest-path ports/lx-jpeg/Cargo.toml
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --dll-sse2
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --lossy12
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --lossy12 --dll-sse2
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --sequential-scans
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --raw-input
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --abbreviated
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --custom-huffman
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --scanlines
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/dimensions.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --raw-imcu
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/raw_imcu.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/replace_palette.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/write_coefficients.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/decoder_hooks.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/table_state.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/turbo_transform.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/turbo_image_file.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/transform.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/transform.py --regions
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/transform.py --drop
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/turbojpeg.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/turbojpeg.py --planar-edges
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/turbo_handle.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/diagnostics.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/transupp_steps.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/partial.py
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/partial.py --arithmetic
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/partial.py --lossless
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --bench 50
$fixtureDir = 'C:/Dev/LUMINEXIS/spikes/libjpeg-turbo/libjpeg-turbo-3.2.1/testimages'
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/compare.py --pixels --scaling --lossless --rgb565 --one-pass --two-pass --external-palette --scanlines --buffered --raw --unknown "$fixtureDir/testimgari.jpg" "$fixtureDir/testimgint.jpg" "$fixtureDir/monkey12.jpg"
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/corpus.py C:/Dev/LUMINEXIS_data/corpus/rawspeed
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/transform.py --previews
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --previews
& C:/msys64/ucrt64/bin/python.exe ports/lx-jpeg/oracle/damaged.py
& ports/lx-rawspeed/oracle/build-archive.ps1
cargo build --offline --release --example compare_image --manifest-path ports/lx-rawspeed/Cargo.toml
& ports/lx-rawspeed/oracle/compare_family.ps1 -Folder C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng
& C:/msys64/ucrt64/bin/python.exe ports/lx-jpeg/oracle/dng.py --manifest C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng/manifest.json
$o = 'ports/lx-jpeg/target/oracle'
& "$o/jpeg_oracle.exe" gen "$o/speed-1536.jpg" 1537 1025 2 -1 8 0 0 85 22 0 0 0 0 0
& "$o/jpeg_oracle.exe" bench "$o/speed-1536.jpg" 50
& ports/lx-jpeg/target/release/examples/timing.exe "$o/speed-1536.jpg" 50
```


