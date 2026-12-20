# P4-87 Nikon NEF/NRW result

## Done

- The Nikon family uses the existing `register_families! { nef }` registration and decoder version 5. Decode routing reads the original D100 model tag, checks the uncompressed hints and strip-size heuristic, detects sNEF, then validates ordinary compressed strips. Camera mode and raw decode routing follow their respective vendor IFD selection rules.
- The P7800 uses the camera database's `force_uncompressed`, `real_bpp=16`, and `msb_override` hints while retaining the `12bit-compressed` camera mode. The D4S and D810 fixtures use three-component `sNEF-uncompressed`, with chroma interpolation, gamma lookup, per-row dither, and white-balance reversal. Both D1X modes use the XML crop and 0.5 pixel aspect ratio.
- Ported Nikon 12/14-bit lossless and lossy decoding, all six Huffman tables, LAS quantized differences below the split, predictor and dither continuity, direct and interpolated curves, the reduced-depth variant, and deferred lookup for uncorrected output. Ordinary uncompressed strips support 12/14/16-bit samples, 14-in-16 promotion, 16-bit overrides, D100 control bytes, and the Coolpix split-field and MSB32 layouts.
- Ported Nikon WB tag precedence and formats 0100, 0103, 0204, and 0205, both NRW record offsets, fixed-point Coolpix WB, Nikon black levels, and the camera hint for WB adjustment. Unsupported compression follows the vendored raw-decoder rejection path.
- Implementation and regressions are under `ports/lx-rawspeed/src/decoders/nef.rs` and `ports/lx-rawspeed/src/decoders/nef/`. The existing shared `TableLookup`, bitstream, TIFF, and unpacking APIs suffice for these paths. No shared core changes were needed.
- Source references in the vendored tree are `decoders/NefDecoder.cpp:63–444` for raw routing, packing, and mode selection, `NefDecoder.cpp:447–669` for metadata, `NefDecoder.cpp:675–855` for sNEF and gamma, and `decompressors/NikonDecompressor.cpp:46–562` for Huffman tables, LAS, curves, and predictors.

## Measured

- **10/10 corpus files match the native archive.** Each file produced four SHA-256-identical dumps from Rust and the native archive at `OMP_NUM_THREADS=1` and `8`. The dump covers every serialized image field and the uncropped pixel payload. All ten source hashes match `bench/work/rawcorpus/manifest.json` before and after decoding.
- **47 synthetic TIFF cases match.** The 27 successful cases match in fields and pixel bits. The 20 rejected cases match in failing stage and exception class. Each implementation produced identical dumps at one and eight workers. Cases include both LAS depths with full and reduced-depth curves and mixed signed and quantized symbols, direct and lossless streams, old curve headers, ignored out-of-frame split rows, bad curves, packed and padded strips, both Coolpix layouts, D100 control bytes and detection, sNEF interpolation and clipping, malformed sNEF, the WB variants, and synthetic Z high-efficiency rejection.
- **Seven uncorrected-output runs match** at both worker settings, covering direct curves, both regular lossless depths, both LAS depths, and sNEF. The Rust regression also checks that the deferred lookup table is available after a compressed decode.
- `CARGO_BUILD_JOBS=4 cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets` passes all 31 tests. Four Nikon regressions retain archive-derived LAS and sNEF pixel vectors, an uncorrected-output check, and malformed-curve validation.
- Logs, generated inputs, dumps, and the CPU probe sources are in the ignored `ports/lx-rawspeed/target/p485/nikon-final/` directory. From the worktree root, `final_verify.py` regenerates the ten corpus comparisons and uncorrected checks, and `fixtures.py` and `verify_fixtures.py` generate and compare the synthetic inputs. Run the scripts with `C:/msys64/ucrt64/bin/python.exe`. `run_timings.ps1` writes `timings.csv`.
- CPU timing covers the release decoder's `decodeRaw` or `decode_raw` entry point, including pixel allocation. The native probe links the shipped RawSpeed archive. Each file has one warmup and 24 timed decodes per implementation and worker setting. Windows `GetProcessTimes` supplies process CPU time. The probes exclude startup, file I/O, camera database loading, TIFF dispatch, support checks, metadata decoding, and dump I/O. The CSV also includes elapsed time. The Nikon loops are serial.

Per-file mean CPU milliseconds per decode are listed as archive / Rust. The second pair is the eight-worker run.

- D2X uncompressed took 16.28 / 84.64 at one worker and 13.67 / 91.80 at eight.
- Z fc 12-bit lossless took 99.61 / 266.28 at one worker and 95.05 / 271.48 at eight.
- Z fc 14-bit lossless took 103.52 / 294.92 at one worker and 111.33 / 298.18 at eight.
- 1 J2 lossy took 41.02 / 121.75 at one worker and 41.67 / 132.81 at eight.
- Coolpix P7800 NRW took 15.62 / 100.91 at one worker and 15.62 / 100.26 at eight.
- D1X compressed took 21.48 / 66.41 at one worker and 20.18 / 65.75 at eight.
- D1X uncompressed took 6.51 / 37.11 at one worker and 6.51 / 39.06 at eight.
- D810 sNEF took 100.26 / 122.40 at one worker and 99.61 / 126.30 at eight.
- D4S sNEF took 46.88 / 58.59 at one worker and 45.57 / 52.73 at eight.
- D100 control-byte uncompressed took 5.21 / 9.77 at one worker and 5.86 / 7.81 at eight.

## Open

- The corpus contains no camera-originated LAS, split-field Coolpix, or Nikon Z high-efficiency files. Those branches were checked with synthetic TIFFs. In a separate multi-strip Coolpix split-field probe, the vendored loop left the second strip's rows unwritten because it uses the slice height as an absolute end row. The archive returned different bytes in those rows across runs. Rust preserves the vendored row bound and keeps the unwritten rows zero-initialized.
- The Rust port meets the parity checks above. CPU performance remains behind the native archive.
