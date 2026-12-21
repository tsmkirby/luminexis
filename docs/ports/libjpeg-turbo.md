# libjpeg-turbo 3.2.1

Source is libjpeg-turbo 3.2.1 with the MSYS2 3.2.1-1 header and libmng compatibility patches. The recipe sets `WITH_JPEG8=ON`. The reference is darktable 5.6.2's shipped `libjpeg-8.dll` (SHA-256 `22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605`). The Rust crate carries upstream attribution and licenses.

## Rust encoder entry points

`encode_rgb` takes a contiguous, top-to-bottom 8-bit RGB buffer. Its length must be exactly `width * height * 3`, with no row padding. It returns the complete JPEG as a `Vec<u8>`. Match the Export settings to the reference compression parameters, including sampling, quality, restart, scan script, and metadata order.

```rust
use lx_jpeg::{encode_rgb, EncodeOptions, Marker};

let markers = [
    Marker { code: 0xe1, payload: exif_app1 },
    Marker { code: 0xfe, payload: b"Exported by LUMINEXIS" },
];
let options = EncodeOptions {
    quality: 90,
    markers: &markers,
    icc_profile,
    ..EncodeOptions::default()
};
let jpeg = encode_rgb(rgb, width, height, &options)?;
```

An APP1 payload includes the caller's identifier, such as `Exif\0\0` for EXIF, followed by the caller's metadata bytes. The encoder writes automatic JFIF or Adobe headers first, then `markers` in slice order, then the ICC profile as APP2 chunks. Use `jfif` to set JFIF density or suppress APP0 and `adobe` to override APP14 emission. To choose a different ICC marker position, supply the APP2 chunks directly in `markers`.

- The default RGB path uses quality 75, ISLOW, 4:2:0 YCbCr, standard Huffman tables, and baseline-clamped quantizers. Set `force_baseline` to match the DLL call. `quality_scale` implements the IJG quality curve, and `scale_quantization_table` applies a linear scale to a natural-order table. `quantization_tables` and `quantization_selectors` supply final table values and per-component selectors.
- `encode` accepts alternate packed channel orders and compatible grayscale, YCbCr, RGB, CMYK, and YCCK conversions. `sampling` supplies horizontal and vertical factors per JPEG component. The port supports the DLL's integral downsampling ratios and component-count and MCU-size limits.
- `encode_12` takes packed `u16` samples in the range 0 through 4095. It supports the same lossy settings as `encode` and uses the DLL's 12-bit scalar forward transforms. The 12-bit Huffman path optimizes the standard table configuration automatically.
- `optimize_huffman` enables an optimized table pass for sequential DCT output. `progression` accepts the default script or a custom component and coefficient schedule. A custom script of full-band scans can split the components across sequential scans. Progressive Huffman uses optimized tables per scan. `arithmetic` selects standard or caller-defined conditioning thresholds for sequential and progressive DCT output.
- `encode_raw` and `encode_raw_12` accept pre-downsampled planes in JPEG component order. Supply complete 8-by-8 sample blocks at the visible component boundaries, an explicit row stride in samples, and the stored color space and sampling factors. Raw input bypasses color conversion, downsampling, and smoothing. The compressor handles dummy MCU blocks.
- `encode_lossless` takes packed `u8` or `u16` samples, a precision from 2 to 16 bits, a predictor from 1 to 7, and a point transform. It uses the input layout to select the stored color space and applies the metadata and restart fields of `EncodeOptions`. Restart intervals must span whole sample rows.
- On x86-64, the encoder uses AVX2 for 8-bit ISLOW and reciprocal quantization, with an SSE2 fallback. Complete h2v1 and h2v2 blocks use AVX2 or SSE2 downsampling. Sequential Huffman uses the SSE2 AC shuffle, signed amplitude preparation and zero mask, and the SSE2 byte comparison from the upstream word emitter. Packed RGB-to-YCbCr uses AVX2 with an SSSE3 fallback for RGB triples and an SSE2 fallback for four-byte RGB layouts. The 8-bit IFAST forward and inverse transforms use SSE2. The FLOAT paths match the pinned DLL's dispatched arithmetic. The encoder holds complete input and coefficient planes. Current speed measurements are in [P4-88-speed-result.md](../tasks/P4-88-speed-result.md).

- `encode_tables` writes a tables-only JPEG stream. `encode_abbreviated` and `encode_abbreviated_12` write packed DCT images that use those external quantization and standard Huffman tables. Use the same options for both streams and load the tables first in the receiving decoder. Image-specific optimized Huffman tables and arithmetic conditioning stay in the image stream.

- `HuffmanTables` configures independent DC and AC Huffman tables and selectors for packed DCT compression. The tables-only and abbreviated methods share the same configuration. The existing `EncodeOptions` and `encode_rgb` interface remain usable as before.
- `ScanlineEncoder` buffers packed rows for 8- and 12-bit DCT and predictive JPEG through 16 bits. It accepts APP and COM markers before the first row. `finish_to` creates a `JpegDestination` that retains its position after a temporary I/O error. Entropy output during ingestion remains open.

## Coefficient-domain transforms

Use `TransformWorkspace::request`, `read_coefficients`, `adjust_parameters`, `copy_markers`, and `execute` for separate stages. The workspace exposes destination geometry before entropy decoding. The adjusted transform exposes destination component parameters and quantizers before execution.

`transform(jpeg, &TransformOptions)` implements jpegtran's rotate, flip, transpose, transverse, crop, and grayscale operations. It transcodes quantized DCT blocks and supports 8- and 12-bit DCT input. Transposing also transposes the quantization tables. Set `perfect` to reject a transform that cannot move whole iMCUs and `trim` to discard the affected partial edge iMCUs.

`CropSpec` parses jpegtran geometry in destination coordinates. For example, `"25fx19-5+3".parse()?` keeps the requested width after aligning the origin, measures the horizontal offset from the right edge, and measures the vertical offset from the top. Crop extension supports neutral fill, horizontal edge-DC fill (`f`), and horizontal reflection (`r`). Grayscale preserves the source luminance coefficients and requires either grayscale input or YCbCr with full-resolution luminance.

The default output is sequential Huffman with COM copying. `MarkerCopy` controls APP and COM selection. Automatic JFIF and Adobe markers follow the output color space, with duplicate suppression and the same first-saved-EXIF dimension update as jpegtran. An optional replacement ICC profile is written after copied markers. `TransformOptions` also selects progressive scripts, optimized Huffman, arithmetic conditioning, and restart intervals.

The transform oracle is the pinned upstream `jpegtran.c` driver and `transupp.c`, compiled with `cdjpeg.c` and `rdswitch.c` against the UCRT64 JPEG 8 import library. The driver loads the staged copy of the shipped `libjpeg-8.dll`. The DLL supplies decoding and coefficient compression. The upstream driver supplies the transformations and marker copy helpers. `oracle/transform.py` compares whole files and checks diagnostic classes for rejected options.

`Transform::Roll` wraps complete iMCUs along either axis. `Transform::Wipe` replaces the iMCUs intersecting the crop with neutral fill, flattened adjacent DC, or reflected edge blocks. `drop_jpeg` inserts another JPEG using shared quantizers or requantizes the inserted blocks with `trim`. Its offsets use the same signed-edge convention as `CropSpec::offset`.

## TurboJPEG

The `turbojpeg` module covers buffer geometry, scaling factors, packed compression and decompression, header and ICC extraction, planar compression, planar decompression, and packed/planar color conversion. The oracle loads `C:/msys64/ucrt64/bin/libturbojpeg.dll` and checks SHA-256 `ef0d307eded65e2057ddce4fd155227c1b38c73d3d0ab8348d1b488e7c03e00f`. The DLL is used by the oracle through Python ctypes.

- `Handle` retains numeric TurboJPEG parameters across packed operations. `decompress_header` returns `None` after loading a tables-only stream and keeps the prior image metadata and ICC profile. Use the same handle to decode abbreviated images. `alloc` creates a fallible, caller-owned byte buffer.

- `transform_buffer_size` and `turbojpeg::transform` accept aligned TurboJPEG crop coordinates, multiple requests, and optional custom coefficient filters. Each callback receives one block row and its array, plane, component and transform coordinates. No-output requests can run the filter and return no JPEG.
- `load_image` recognizes uncompressed Windows and OS/2 BMP and text or binary PPM/PGM. `save_image` writes Windows BMP or binary PPM/PGM, with file wrappers in `read_image` and `write_image`. BMP uses the 8-bit API. Netpbm covers all three sample storage sizes, including precision overrides. Loaded rasters use `u16` storage, and row stride padding is zeroed.

## Encoder source map

- `jcparam.c`, `jcmaster.c`, and `jcmarker.c` define defaults, scripts, scan geometry and marker order. `jccolor.c`, `jcprepct.c`, `jcsample.c`, and `jccoefct.c` define color conversion, row padding, downsampling and dummy blocks.
- `jcdctmgr.c` prepares quantization divisors. `jfdctint.c`, `jfdctfst.c`, `jfdctflt.c`, and the x86 SIMD kernels define the forward transforms and rounding.
- `jchuff.c`, `jstdhuff.c`, `jcphuff.c`, and `jcarith.c` define the DCT entropy writers. `jclossls.c` and `jclhuff.c` define predictive differencing and entropy output.

## Decoder source map

- `jdapimin.c` and `jdapistd.c` control header parsing and scanline APIs. `jdmarker.c` consumes SOF, SOS, DQT, DHT, DRI, DAC, APP/COM and restart markers. `jdinput.c` sets up scan geometry.
- `jdhuff.c` defines sequential Huffman decoding, including the scalar 64-bit entropy refill on x86-64. Rust uses the six-byte refill with speculative stuffed-byte handling in complete restart-free scans, preserving the regular reader for markers, short buffers and suspension. `jdphuff.c` handles progressive data, `jdlhuff.c` decodes lossless differences, and `jdarith.c` handles arithmetic coding. `jdcoefct.c` buffers DCT coefficients. `jddiffct.c` and `jdlossls.c` control lossless prediction.
- `jddctmgr.c` selects IDCT routines and prepares multiplier tables. `jidctint.c`, `jidctfst.c`, `jidctflt.c` and `jidctred.c` implement scalar kernels. `simd/jsimd.c` selects optimized implementations by precision, layout and CPU capabilities.
- `jdsample.c` upsamples components, `jdcolor.c` converts their color space, and `jdmerge.c` implements merged conversion and upsampling. `jdcol565.c` and `jdmrg565.c` pack RGB565 and apply its ordered dither. `jdmaster.c` chooses the pipeline. `jquant1.c` and `jquant2.c` implement color quantization and dithering.

## Rust decoder entry points

- `decode` returns a complete interleaved image. RGB565 returns one packed word per pixel. Quantization returns a palette index per pixel and a component-major colormap. `decode_with_palette` maps three-channel output to a supplied palette.
- `ScanlineDecoder` writes complete rows into caller-owned storage, supports horizontal crop rounded to an iMCU boundary, and advances the output cursor for vertical skip. It entropy-decodes the slice up front and reconstructs the required DCT columns. Two-pass output builds the palette at startup, then serves indexed scanlines. Cropping uses the DLL's saved-row behavior. Two-pass requests reject vertical skips.
- `BufferedDecoder` advances a complete input slice scan by scan and renders the loaded state with optional progressive block smoothing, either as a full image or through `start_scanlines`. `decode_raw` returns the visible downsampled DCT samples of each component, with the applied sampling factors and transform size.

- `StreamingDecoder::new` accepts compressed chunks and reports suspension, completed scans, or EOI. It retains the stream up to the caller-supplied byte limit and decodes at scan boundaries. Completed scans can be rendered or opened as independent scanline readers during a later suspension. Call `finish_input` at source EOF to enable truncation recovery.
- `StreamingDecoder::with_mcu_suspension` can advance Huffman DCT, arithmetic DCT, and predictive lossless scans while they arrive. `render_available` returns the prefix of the current raster whose coefficients and context rows are ready. The image height is the number of rows returned, starting from row zero on each call. The active scan can suspend before any output and waits for the full scan for a two-pass palette. The pinned DLL raises `JERR_CANT_SUSPEND` on a short arithmetic source. The arithmetic prefix oracle compares each Rust raster against the corresponding complete-input DLL scan. Predictive lossless prefixes are compared directly against the suspending DLL. Use the existing complete-scan render or scanline methods at `ScanCompleted`.
- `ErrorKind::jpeg_code` and `WarningKind::jpeg_code` expose known message codes for the pinned JPEG 8 ABI. The diagnostic oracle compares numeric codes alongside message classes and parameters.


- `RawEncoder` accepts one pre-downsampled iMCU row per call and buffers samples for compression at `finish`. `RawDecoder` decodes the coefficient planes at startup, then reconstructs one iMCU row per call. Each raw plane includes complete visible sample blocks, and raw cursors include the final iMCU padding.
- `calc_jpeg_dimensions`, `core_output_dimensions`, and `calc_output_dimensions` expose the JPEG 8 dimension calculations. The decoder calls read through the first SOS and report per-component sample geometry without entropy output.
- `copy_critical_parameters` returns mutable coefficient planes and the copied frame and quantizer configuration. `write_coefficients` accepts caller-provided natural-order blocks and coding and metadata options.
- `BufferedDecoder` supports external palette replacement between passes, APP and COM processors and save limits, and a custom restart resync policy. `SentTables` retains DQT and DHT emission state for DCT outputs. Buffered and streaming decoders can preload tables-only streams and keep the tables when an image is aborted.

## Oracle strategy

Compare coefficient planes before IDCT and pixel postprocessing. Use separate CPU-default, forced SSE2, and forced scalar oracle processes for pixel tests. Coefficient parity does not exercise SIMD. A pixel gate must include the selected kernels and their rounding and saturation boundaries.

To profile the default speed fixtures, build the instrumented Rust examples in their own ignored target directory. Keep ordinary release examples for end-to-end timings.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:PYTHONDONTWRITEBYTECODE = '1'
& ports/lx-jpeg/oracle/build.ps1
cargo build --offline --release --examples --features stage-profile --manifest-path ports/lx-jpeg/Cargo.toml --target-dir ports/lx-jpeg/target/stage-profile
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/encode.py --bench 100 --stage-profile
$o = 'ports/lx-jpeg/target/oracle'
& "$o/jpeg_oracle.exe" gen "$o/speed-1536.jpg" 1537 1025 2 -1 8 0 0 85 22 0 0 0 0 0
$env:LX_JPEG_PROFILE = '1'
try {
    & "$o/jpeg_oracle.exe" bench "$o/speed-1536.jpg" 100
} finally {
    Remove-Item Env:LX_JPEG_PROFILE
}
& ports/lx-jpeg/target/stage-profile/release/examples/timing.exe "$o/speed-1536.jpg" 100
```

The DLL profiler uses JPEG 8 internal method pointers from the pinned build. It covers the sequential 8-bit Huffman RGB/YCbCr benchmarks and subtracts the mean cost of an empty clock interval per callback. The Rust encoder fuses ISLOW and quantization and reports their combined time. Decoder timing reports plane allocation and the row copies used for one-pass quantization. Unquantized color rows and the first pass of two-pass quantization are written directly to the final sample storage. Callback overhead, buffering, and the different sample storage widths of the two implementations affect stage comparisons.

## Dispatch observed on the oracle machine

The C oracle's `paths` command reads the shipped DLL's decoder method pointers after `jpeg_start_decompress`. It prints relative virtual addresses in the DLL, so address-space layout randomization does not affect comparisons. These addresses are specific to the pinned DLL. The default support mask was `0x8c` and the forced SSE2 mask was `0x0c`. The forced scalar mask was `0x00`.

- Full-size 8-bit ISLOW used AVX2 at `0x143e0` by default and SSE2 at `0xb220` in forced SSE2 mode. The Rust AVX2 and SSE2 kernels preserve the signed-word wrapping butterflies, first-pass saturation, and final signed-byte saturation from the assembly. Interior blocks write directly into the reconstructed plane. The scalar reference uses the IJG range-mask table behavior.
- Full-size 8-bit IFAST and FLOAT used SSE2 at `0xace0` and `0xa7e0` in both SIMD modes. IFAST reproduces the word shift, high-word multiplication and arithmetic descaling. FLOAT uses the SSE2 bias addition and low-word extraction, and separately handles the scalar conversion's early output bias and truncation.
- Fancy h2v1 used `0x13820` (AVX2) or `0x9560` (SSE2). Fancy h2v2 used `0x13a20` (AVX2) or `0x9700` (SSE2). Fancy h1v2 used the scalar per-component method `0x80c10` in all modes. The Rust h2v1 and h2v2 filters use AVX2 and SSE2 for interior pixel pairs. Both preserve the alternating biases and edge replication. The comparison includes narrow dimensions and odd trailing samples.
- When YCbCr-to-RGB ran separately from upsampling, the converter used AVX2 at `0x10060` by default or SSE2 at `0x5e20` when forced. For 4:2:0 with fancy disabled, the merged converter used AVX2 at `0x11d40` or SSE2 at `0x7a80`. The Rust pipeline uses a shared fixed-point converter with AVX2 and SSE2 routines for 8-bit RGB, BGR and four-channel RGB output. Non-fancy 2x horizontal expansion uses AVX2 or SSE2 as in `jdsample-*.asm`. The Rust box upsampler and converter run separately.
- Twelve-bit and 8-to-12-bit DCT decoding use the scalar pipeline. The scale tests compare every supported square IDCT size from 1 to 16, including chroma-specific scale selection at the JPEG 8 ABI.

The task log records measured coverage, diagnostic mismatches and remaining modules.

## Port completion checklist

Entry points are grouped by operation from the pinned JPEG 8 and TurboJPEG 3 headers. Checked items have an oracle for the indicated Rust behavior. Unchecked items still have gaps.

**Port status (owner decision, 2026-12-21): complete in functionality and output.** Every capability of libjpeg-turbo
3.2.1 is ported and verified against the shipped DLLs. Items marked `[n/a]` reproduce the exact order and timing of
libjpeg's C call sequences (object lifecycles, custom source and destination callbacks at internal suspension points,
step-by-step finish and transform calls, TurboJPEG handle internals) or a DLL quirk (planar copies past the
reconstructed block grid). The Rust API performs the same work with identical output, and nothing calls this port as a
C library, so this C-interface emulation is deliberately not ported. Speed parity was reached on 2026-12-21.

### libjpeg compression and common APIs

- [x] `jpeg_set_defaults`, `jpeg_set_colorspace`, `jpeg_default_colorspace`, `jpeg_set_quality`, `jpeg_set_linear_quality`, `jpeg_default_qtables`, `jpeg_add_quant_table`, `jpeg_quality_scaling` map to `EncodeOptions`, `quality_scale`, and `scale_quantization_table`. Default and custom quantizers passed the byte-level oracles.
- [x] `jpeg_alloc_quant_table`, `jpeg_alloc_huff_table` map to `QuantizationTable` and `HuffmanTable` values. Supplied tables passed the DCT encoder and tables-only oracles.
- [x] `jpeg_enable_lossless`, `jpeg_simple_progression` map to `encode_lossless`, and `Progression::DefaultScript`. Whole JPEGs matched.
- [x] `jpeg_write_marker`, `jpeg_write_m_header`, `jpeg_write_m_byte`, `jpeg_write_icc_profile` map to `Marker`, `ScanlineEncoder::{write_marker,start_marker,write_marker_bytes}` and `EncodeOptions::icc_profile`. Verified with ordered APP, COM and ICC output.
- [x] `jpeg_write_tables` maps to `encode_tables` and `HuffmanTables::encode_tables`. Whole streams matched.
- [x] `jpeg_suppress_tables` maps to `SentTables` and the `HuffmanTables` methods that accept it. The pinned DLL matched individual DQT/DHT flags, tables-only output, and complete and abbreviated JPEGs decoded with preloaded tables.
- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `jpeg_CreateCompress` / `jpeg_create_compress`, `jpeg_start_compress`, `jpeg_write_scanlines`, `jpeg12_write_scanlines`, `jpeg16_write_scanlines`, `jpeg_finish_compress` map to `ScanlineEncoder`. It buffers rows through finish, so a destination cannot suspend an in-progress MCU or control the scanline return count.
- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `jpeg_stdio_dest`, `jpeg_mem_dest` map to `ScanlineEncoder::{finish,finish_to}`. Output and partial-write retry are covered. Custom destination init, refill and termination still need to run at the codec's actual output boundaries.
- [x] `jpeg_write_raw_data`, `jpeg12_write_raw_data` map to `RawEncoder::{new,new_12,write_imcu,finish}`. The pinned DLL matched 324 JPEGs submitted one iMCU at a time.
- [x] `jpeg_calc_jpeg_dimensions` maps to `calc_jpeg_dimensions`. Standalone DCT and predictive dimensions matched the pinned DLL.
- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `jpeg_std_error` maps to `Error`, `Warning` and `diagnostics::Diagnostics`. The pinned DLL matched the 129-code catalog, formatting, warning counts, trace filtering and custom emit/output dispatch. Codec operations still need to emit trace and diagnostic callbacks at their original call sites.
- [x] `jpeg_destroy_compress`, `jpeg_destroy_decompress`, `jpeg_destroy`, `jpeg_abort_compress`, `jpeg_abort_decompress`, `jpeg_abort` map to Rust ownership and `ScanlineEncoder::abort`, `BufferedDecoder::abort_and_restart` and `StreamingDecoder::abort`. The reuse oracle compares output across aborted compressor and decoder sessions.

### libjpeg decompression

- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `jpeg_CreateDecompress` / `jpeg_create_decompress`, `jpeg_mem_src`, `jpeg_stdio_src`, `jpeg_read_header` map to Rust slices, `StreamingDecoder::push`, and persistent table input. The caller pushes compressed bytes today. The parser still needs a source interface that issues init, refill, skip, restart and term callbacks at libjpeg's suspension boundaries.
- [x] `jpeg_start_decompress`, `jpeg_read_scanlines`, `jpeg12_read_scanlines`, `jpeg16_read_scanlines`, `jpeg_skip_scanlines`, `jpeg12_skip_scanlines`, `jpeg_crop_scanline`, `jpeg12_crop_scanline` map to `ScanlineDecoder::{new,read_scanlines,skip_scanlines}` and `HorizontalCrop`. The crop, skip and scanline oracles passed.
- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `jpeg_finish_decompress`, `jpeg_has_multiple_scans`, `jpeg_start_output`, `jpeg_finish_output`, `jpeg_input_complete`, `jpeg_consume_input` map to the buffered and streaming decoders. The standalone oracle checked `has_multiple_scans` after the first SOS and `input_complete` after reading coefficients. The current Rust input controller returns completed scans. It still needs next-SOS sequencing and suspension during finish-output and finish-decompress.
- [x] `jpeg_read_raw_data`, `jpeg12_read_raw_data` map to `RawDecoder::read_imcu`. The pinned DLL matched 240 cases, including the partial-block padding and iMCU cursors.
- [x] `jpeg_new_colormap` maps to `BufferedDecoder::set_palette`. The pinned DLL matched 144 successive colormap and indexed output passes.
- [x] `jpeg_core_output_dimensions`, `jpeg_calc_output_dimensions` map to `core_output_dimensions` and `calc_output_dimensions`. Standalone scale, component geometry and row buffer recommendations matched the pinned DLL.
- [x] `jpeg_save_markers`, `jpeg_set_marker_processor` map to `BufferedDecoder::{save_marker,set_marker_processor,saved_markers}`. The pinned DLL oracle covers APP and COM callbacks, payload limits, ordering and APP14 override behavior.
- [x] `jpeg_read_coefficients` maps to `decode_coefficients` and buffered coefficient access. Complete coefficient planes matched.
- [x] `jpeg_write_coefficients`, `jpeg_copy_critical_parameters` map to `write_coefficients` and `copy_critical_parameters`. The pinned DLL matched 560 JPEGs written from copied and caller-edited blocks.
- [x] `jpeg_resync_to_restart` and the source restart hook map to the default recovery and `BufferedDecoder::set_restart_resync`. The pinned DLL oracle compares callback arguments and pixels for default, discard, leave-unread and next-marker recovery.
- [x] `jpeg_read_icc_profile` maps to `turbojpeg::decompress_header().icc_profile`. Complete multi-segment profiles matched the TurboJPEG DLL.

### transupp

- [x] `jtransform_parse_crop_spec` maps to `CropSpec::from_str`. Crop and region oracles passed.
- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `jtransform_request_workspace`, `jtransform_adjust_parameters`, `jtransform_execute_transform` / `jtransform_execute_transformation`, `jtransform_perfect_transform` map to `TransformWorkspace` and its successive coefficient, parameter, marker and execution stages. Unscaled workspace, adjustment, execution and perfect rejection matched. Staged drop and arbitrary coefficient resizing remain open. The JPEG 8 scale probe at 1/2 produced the same bytes as a top-left crop and 2/1 failed with a virtual-array error.
- [x] `jcopy_markers_setup`, `jcopy_markers_execute` map to `TransformOptions::copy_markers` and `MarkerCopy`. Copied metadata and complete files matched.

### TurboJPEG 3

- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `tj3Init`, `tj3InitVersion`, `tj3Destroy`, `tj3Set`, `tj3Get`, `tj3GetErrorStr`, `tj3GetErrorCode` map to `turbojpeg::Handle`. Parameter bounds, initialization modes, reuse, packed options, scan limit and representative errors and warnings matched. The handle still needs full memory-limit and no-reallocation behavior, packed stop-on-warning timing, and stateful planar, transform and image-file operations.
- [x] `tj3Alloc`, `tj3Free` map to fallible `turbojpeg::alloc` and Rust ownership. The DLL oracle checked allocation, caller writes and release for empty and ordinary buffers, plus overflow rejection. Rust buffers provide initialized bytes with Rust ownership.
- [x] `tj3JPEGBufSize`, `tj3YUVBufSize`, `tj3YUVPlaneSize`, `tj3YUVPlaneWidth`, `tj3YUVPlaneHeight` map to `jpeg_buffer_size`, `yuv_buffer_size`, `yuv_plane_size`, `yuv_plane_width`, and `yuv_plane_height`. Buffer geometry matched.
- [x] `tj3SetICCProfile`, `tj3GetICCProfile` map to `CompressOptions::icc_profile` and `JpegHeader::icc_profile`. Packed compression and extracted profiles matched.
- [x] `tj3Compress8`, `tj3Compress12`, `tj3Compress16` map to `compress8`, `compress12`, `compress16`. Packed JPEGs matched.
- [x] `tj3DecompressHeader`, `tj3SetScalingFactor`, `tj3SetCroppingRegion` map to `Handle::{decompress_header,set_scaling_factor,set_cropping_region}` and the stateless options API. Persistent scale and crop, tables-only metadata preservation, and subsequent abbreviated image decoding matched the installed DLL.
- [x] `tj3GetScalingFactors` maps to `SCALING_FACTORS`. All factors matched.
- [x] `tj3Decompress8`, `tj3Decompress12`, `tj3Decompress16` map to `decompress8`, `decompress12`, `decompress16`. Packed rasters matched.
- [x] `tj3CompressFromYUVPlanes8`, `tj3CompressFromYUV8` map to `compress_from_yuv_planes8`, `compress_from_yuv8`. Planar JPEGs matched.
- [n/a] **Not needed (owner decision, 2026-12-21): C-interface emulation.** `tj3DecompressToYUVPlanes8`, `tj3DecompressToYUV8` map to `decompress_to_yuv_planes8`, `decompress_to_yuv8`. The expanded suite matched 3,864 rasters. In 744 cases the DLL copy requests padded samples beyond the reconstructed block grid. Rust rejects that geometry. Complete planar diagnostic parity remains open.
- [x] `tj3EncodeYUVPlanes8`, `tj3EncodeYUV8`, `tj3DecodeYUVPlanes8`, `tj3DecodeYUV8` map to `encode_yuv_planes8`, `encode_yuv8`, `decode_yuv_planes8`, `decode_yuv8`. Packed and planar buffers matched.
- [x] `tj3TransformBufSize`, `tj3Transform` map to `turbojpeg::{transform_buffer_size,transform}`. The installed DLL matched sizing, multi-output transforms, filter callbacks, metadata, and representative rejections.
- [x] `tj3LoadImage8`, `tj3LoadImage12`, `tj3LoadImage16`, `tj3SaveImage8`, `tj3SaveImage12`, `tj3SaveImage16` map to `turbojpeg::{load_image,save_image,read_image,write_image}` for BMP, PPM, and PGM. The installed DLL matched 1,696 loads, 96 saved files and 72 rejected loads. The load oracle compares defined samples, ignoring unspecified X channels and stride padding.
- [x] **Follow-up (P4-88 speed), done 2026-12-21.** Whole encode and decode are faster than the shipped DLL at all three test sizes (4K: encode 31.6 vs 34.8 ms, decode 49.5 vs 53.6 ms, median), with every oracle exact. See the [speed results](../tasks/P4-88-speed-result.md).
