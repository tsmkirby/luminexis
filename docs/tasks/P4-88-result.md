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
- **71 damaged stream probes** yielded 35 clean, pixel-matching outputs, 12 warning/warning outcomes, four fatal/fatal outcomes, 16 DLL warning/Rust fatal outcomes and four DLL clean/Rust fatal outcomes. The Rust marker reader now reports extraneous bytes and can recover from a missing final EOI after a complete scan. Fatal subtypes, concealment output, restart resynchronization and warning order/count remain outside parity.
- **Speed gate remains open.** Single-threaded in-memory default decode of a DLL-generated 1537x1025 quality-85 4:2:0 JPEG averaged **20.787 ms Rust vs 8.532 ms DLL** over 50 iterations on this machine, with the same sampled checksum. The DLL driver consumes scanlines. Rust retains the coefficient planes and the complete interleaved output. File I/O and startup are outside both measurements.

## Remaining gates

- Phase 1 needs RGB565, decoder color quantization and dithering, raw component output, partial scanline/crop/skip and buffered-image APIs, full error and warning parity, and speed parity across the DLL dispatch matrix. The Rust path shares color and upsampling arithmetic across merged and separate oracle cases. It still needs matching specialized kernels and performance coverage.
- RawSpeed's production compression 0x884c path remains unwired pending the decoder gate. The synthetic archive check compares pixels only. End-to-end dispatch, metadata and List2 parity remain open.
- Phases 2 and 3 remain open. The DLL fixture generator exercises compression features for testing; there is no Rust encoder, JPEG transform or TurboJPEG API yet.
- A live pixel test held `ports/lx-jpeg/target/release/examples/pixels.exe` open during one Cargo rebuild. The build succeeded after that process exited. The GCC subprocess initially failed silently with UCRT64 missing from PATH; the oracle build script now scopes UCRT64 PATH and temporary-directory settings to the compiler invocation.

## Reproduce

From the worktree root in PowerShell:

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:PYTHONDONTWRITEBYTECODE = '1'
& ports/lx-jpeg/oracle/build.ps1
cargo test --offline --manifest-path ports/lx-jpeg/Cargo.toml
cargo clippy --offline --all-targets --manifest-path ports/lx-jpeg/Cargo.toml -- -D warnings
cargo build --offline --release --examples --manifest-path ports/lx-jpeg/Cargo.toml
$fixtureDir = 'C:/Dev/LUMINEXIS/spikes/libjpeg-turbo/libjpeg-turbo-3.2.1/testimages'
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/compare.py --pixels --scaling --lossless "$fixtureDir/testimgari.jpg" "$fixtureDir/testimgint.jpg" "$fixtureDir/monkey12.jpg"
& C:/msys64/ucrt64/bin/python.exe -u ports/lx-jpeg/oracle/corpus.py C:/Dev/LUMINEXIS_data/corpus/rawspeed
& C:/msys64/ucrt64/bin/python.exe ports/lx-jpeg/oracle/damaged.py
& ports/lx-rawspeed/oracle/build-archive.ps1
& C:/msys64/ucrt64/bin/python.exe ports/lx-jpeg/oracle/dng.py --manifest C:/Dev/LUMINEXIS_data/corpus/rawspeed/dng/manifest.json
$o = 'ports/lx-jpeg/target/oracle'
& "$o/jpeg_oracle.exe" gen "$o/speed-1536.jpg" 1537 1025 2 -1 8 0 0 85 22 0 0 0 0 0
& "$o/jpeg_oracle.exe" bench "$o/speed-1536.jpg" 50
& ports/lx-jpeg/target/release/examples/timing.exe "$o/speed-1536.jpg" 50
```


