# P4-88-speed — libjpeg-turbo 3.2.1 x86-64 speed follow-up

## Changes

- Ported the SSE2 h2v1 and h2v2 downsampling arithmetic from `jcsample-sse2.asm` for complete blocks. The encoder continues to select AVX2 when available. Odd sizes and incomplete source blocks use the existing edge-extension path.
- Added AVX2 and SSE2 RGBX-family input conversion following `jccolext-*.asm`. Added AVX2 and SSE2 YCbCr output conversion for four-channel RGB layouts and the SSE2 packed RGB/BGR unpack network from `jdcolext-sse2.asm`. Ported the AVX2 and SSE2 box duplication from `jdsample-*.asm` for horizontal 2x expansion.
- Added the SSE2 byte comparison from `jchuff-sse2.asm` to the entropy writer's word emitter. The decoder now keeps its unread bits at the high end of a local reservoir during sequential AC decoding and consumes paired AC lookups in one shift. For a complete restart-free scan, the six-byte refill follows `jdhuff.c` and can consume stuffed bytes. Markers and short reads fall back to the regular reader. Upstream has no x86-64 SIMD Huffman decoder.
- Retained the existing x86-64 ISLOW SSE2 and AVX2 FDCT, quantization and IDCT kernels. The Rust `encode_rgb` API and output remain stable. No application dependencies changed, and the owner's deliberately excluded checklist items stayed out of scope.

## Verification

All commands ran offscreen from the worktree root with `CARGO_BUILD_JOBS=4`. Python commands used `C:/msys64/ucrt64/bin/python.exe` with `PYTHONDONTWRITEBYTECODE=1`. The oracles pin the staged darktable 5.6.2 JPEG 8 DLL and the UCRT64 TurboJPEG DLL by SHA-256. Generated fixtures and outputs stayed under `target`.

- `cargo test --offline [--release] --target-dir ports/lx-jpeg/target/p488-speed-tests --manifest-path ports/lx-jpeg/Cargo.toml` passed **14 tests** in each configuration. Two exercise SSE2 paths directly on the AVX2 host, covering alternating downsampling biases and all packed YCbCr-to-RGB layouts.
- `cargo clippy --offline --all-targets --all-features --target-dir ports/lx-jpeg/target/p488-speed-clippy --manifest-path ports/lx-jpeg/Cargo.toml -- -D warnings` passed.
- `ports/lx-jpeg/oracle/encode.py` and `encode.py --dll-sse2` each matched **3,457 complete JPEGs**. `encode.py --custom-huffman` matched **864 complete JPEGs, abbreviated JPEGs and tables-only streams**.
- `ports/lx-jpeg/oracle/compare.py --pixels --rgb565` matched **110 coefficient files**, **9,624 complete rasters** and **6,804 RGB565 rasters**. The raster counts include default, forced SSE2 and forced scalar DLL runs. `ports/lx-jpeg/oracle/damaged.py` matched numeric codes and message classes for all **104 outcomes**, and all **70 rasters** from cases that yielded pixels. `ports/lx-jpeg/oracle/partial.py` matched **8,448 prefixes**, including **6,096 partial rasters** and **2,352 suspensions before output**.
- `ports/lx-jpeg/oracle/turbojpeg.py` matched **920 packed encodes**, **2,040 packed rasters**, **62 headers and ICC profiles**, **432 planar encodes**, **432 planar decodes**, **864 planar color conversions**, **4,900 geometry comparisons** and **16 scaling factors**.
- `cargo build --offline --release --example compare_image --manifest-path ports/lx-rawspeed/Cargo.toml`, then `ports/lx-rawspeed/oracle/compare_family.ps1 -Folder C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng`, matched **20 corpus comparisons** across one and eight workers. The harness hashed each original before and after. `ports/lx-jpeg/oracle/dng.py --manifest C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng/manifest.json` matched **24 synthetic lossy DNGs** and **one OpcodeList2 fixture** against the archive driver. All **10 corpus DNG hashes** matched the manifest and were rechecked after inventory. None of the 10 used lossy JPEG compression.

## Release speed

Measurements use quality 85, 8-bit 4:2:0, sequential Huffman and ISLOW on an Intel Core i9-13900K. Encoding uses seeded RGB noise and the Rust packed RGB path that backs `encode_rgb`. Decoding uses a patterned DLL-generated JPEG, with fancy upsampling enabled. Each cell is the median of three batches. File I/O and process startup are outside the timed loops. The JPEG 8 decode driver reads into one scanline buffer, TurboJPEG reuses its packed destination and handles, and Rust returns a new full image with `u16` sample storage. The benchmark compares every JPEG byte and decoded RGB sample against both DLLs.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:PYTHONDONTWRITEBYTECODE = '1'
cargo build --offline --release --examples --manifest-path ports/lx-jpeg/Cargo.toml
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/speed.py
```

| Size | Operation | Iterations per batch | Rust before (ms) | Rust after (ms) | libjpeg-8.dll (ms) | libturbojpeg.dll (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 257 × 193 | Encode | 400 | 0.567 | 0.671 | 0.349 | 0.277 |
| 257 × 193 | Decode | 400 | 0.807 | 0.709 | 0.442 | 0.447 |
| 1537 × 1025 | Encode | 100 | 15.564 | 15.431 | 9.866 | 8.347 |
| 1537 × 1025 | Decode | 100 | 13.979 | 15.646 | 12.677 | 12.261 |
| 3840 × 2160 | Encode | 20 | 68.804 | 70.334 | 46.166 | 38.221 |
| 3840 × 2160 | Decode | 20 | 73.982 | 76.473 | 59.299 | 55.370 |

The Rust build remained slower than both DLLs at all three sizes. Absolute times varied across runs on the shared host, and the paired medians do not show a consistent speedup over the pre-change Rust build. The 1537 × 1025 fixture matched all **1,197,296 JPEG bytes** and **4,726,275 RGB samples**, including eight concurrent Rust workers. The optional `--baseline ports/lx-jpeg/target/p488-speed-baseline` argument includes the pre-change binaries saved before editing.

## Remaining speed work

- **ISLOW encode and decode throughput.** The Rust encoder writes and revisits full coefficient planes. The decoder also retains coefficient planes before rendering its full-width `u16` output. Matching the DLL's single-pass memory traffic requires an iMCU-row pipeline for ordinary sequential input, with byte-identical edge blocks, restart behavior and malformed-input recovery. The sequential writer still visits each entropy symbol individually. Bringing the remaining block-level emission into the SSE2 writer requires per-MCU output reservation that preserves byte stuffing, restart flushes, and custom Huffman code validation. The `encode.py --bench 50 --stage-profile` run at 1537 × 1025 measured 10.812 ms in Rust encoder entropy and scan setup and 6.544 ms in the JPEG 8 Huffman MCU callbacks. Those intervals include different controller work.
- **Merged upsampling and conversion.** The port expands chroma and converts it in separate passes. A direct `jdmerge-*.asm` translation needs access to the unexpanded row pairs and matching clipping, padded edge and scanline-crop behavior.
- **Additional dispatch cases.** Packed RGB triple input still uses SSSE3 in the non-AVX2 fallback and BGR triples use scalar input conversion. The upstream SSE2 triple deinterleave and grayscale kernels need separate translation and oracle runs on the padded tails. Progressive Huffman AC preparation still uses scalar coefficient scans. The upstream SSE2 progressive prepare functions need to produce the same run, sign and correction-bit order across every spectral band.
