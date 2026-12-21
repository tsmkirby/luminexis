# libjpeg-turbo 3.2.1

Source is libjpeg-turbo 3.2.1 with the MSYS2 3.2.1-1 header and libmng compatibility patches. The recipe sets `WITH_JPEG8=ON`. The reference is darktable 5.6.2's shipped `libjpeg-8.dll` (SHA-256 `22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605`). The Rust crate carries upstream attribution and licenses.

## Decoder source map

- `jdapimin.c` and `jdapistd.c` control header parsing and scanline APIs. `jdmarker.c` consumes SOF, SOS, DQT, DHT, DRI, DAC, APP/COM and restart markers. `jdinput.c` sets up scan geometry.
- `jdhuff.c` decodes sequential Huffman data, `jdphuff.c` handles progressive data, `jdlhuff.c` decodes lossless differences, and `jdarith.c` handles arithmetic coding. `jdcoefct.c` buffers DCT coefficients. `jddiffct.c` and `jdlossls.c` control lossless prediction.
- `jddctmgr.c` selects IDCT routines and prepares multiplier tables. `jidctint.c`, `jidctfst.c`, `jidctflt.c` and `jidctred.c` implement scalar kernels. `simd/jsimd.c` selects optimized implementations by precision, layout and CPU capabilities.
- `jdsample.c` upsamples components, `jdcolor.c` converts their color space, and `jdmerge.c` implements merged conversion and upsampling. `jdcol565.c` and `jdmrg565.c` pack RGB565 and apply its ordered dither. `jdmaster.c` chooses the pipeline. `jquant1.c` and `jquant2.c` implement color quantization and dithering.

## Rust decoder entry points

- `decode` returns a complete interleaved image. RGB565 returns one packed word per pixel. Quantization returns a palette index per pixel and a component-major colormap. `decode_with_palette` maps three-channel output to a supplied palette.
- `ScanlineDecoder` writes complete rows into caller-owned storage, supports horizontal crop rounded to an iMCU boundary, and advances the output cursor for vertical skip. It entropy-decodes the slice up front and reconstructs the required DCT columns. Two-pass output builds the palette at startup, then serves indexed scanlines. Cropping uses the DLL's saved-row behavior. Two-pass requests reject vertical skips.
- `BufferedDecoder` advances a complete input slice scan by scan and renders the loaded state with optional progressive block smoothing, either as a full image or through `start_scanlines`. `decode_raw` returns the visible downsampled DCT samples of each component, with the applied sampling factors and transform size.

- `StreamingDecoder` accepts compressed chunks and reports suspension, completed scans, or EOI. It retains the stream up to the caller-supplied byte limit. Call `finish_input` only at source EOF to enable truncation recovery. Completed scans can be rendered or opened as independent scanline readers during a later suspension. Input is currently buffered to scan boundaries.
- `ErrorKind::jpeg_code` and `WarningKind::jpeg_code` expose known message codes for the pinned JPEG 8 ABI. The diagnostic oracle compares numeric codes alongside message classes and parameters.


## Oracle strategy

Compare coefficient planes before IDCT and pixel postprocessing. Use separate CPU-default, forced SSE2, and forced scalar oracle processes for pixel tests. Coefficient parity does not exercise SIMD. A pixel gate must include the selected kernels and their rounding and saturation boundaries.

## Dispatch observed on the oracle machine

The C oracle's `paths` command reads the shipped DLL's decoder method pointers after `jpeg_start_decompress`. It prints relative virtual addresses in the DLL, so address-space layout randomization does not affect comparisons. These addresses are specific to the pinned DLL. The default support mask was `0x8c` and the forced SSE2 mask was `0x0c`. The forced scalar mask was `0x00`.

- Full-size 8-bit ISLOW used AVX2 at `0x143e0` by default and SSE2 at `0xb220` in forced SSE2 mode. The Rust SSE2 kernel preserves the signed-word wrapping butterflies, first-pass saturation, and final signed-byte saturation from the assembly. The scalar reference uses the IJG range-mask table behavior.
- Full-size 8-bit IFAST and FLOAT used SSE2 at `0xace0` and `0xa7e0` in both SIMD modes. IFAST reproduces the word shift, high-word multiplication and arithmetic descaling. FLOAT uses the SSE2 bias addition and low-word extraction, and separately handles the scalar conversion's early output bias and truncation.
- Fancy h2v1 used `0x13820` (AVX2) or `0x9560` (SSE2). Fancy h2v2 used `0x13a20` (AVX2) or `0x9700` (SSE2). Fancy h1v2 used the scalar per-component method `0x80c10` in all modes. The Rust h2v2 filter uses SSE2 for interior pixel pairs and preserves the alternating biases and edge replication. The comparison includes narrow dimensions and odd trailing samples.
- When YCbCr-to-RGB ran separately from upsampling, the converter used AVX2 at `0x10060` by default or SSE2 at `0x5e20` when forced. For 4:2:0 with fancy disabled, the merged converter used AVX2 at `0x11d40` or SSE2 at `0x7a80`. The Rust pipeline uses a shared fixed-point converter, including an SSSE3 kernel for 8-bit RGB and BGR output. Its box upsampler and converter run separately.
- Twelve-bit and 8-to-12-bit DCT decoding use the scalar pipeline. The scale tests compare every supported square IDCT size from 1 to 16, including chroma-specific scale selection at the JPEG 8 ABI.

The task log records measured coverage, diagnostic mismatches and remaining modules.
