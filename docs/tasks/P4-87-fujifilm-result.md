# P4-87 Fujifilm RAF result

## Done

- Added the RAF family registration and `RafDecoder` implementation in `ports/lx-rawspeed/src/decoders/raf.rs`.
- Ported FIFF eligibility (`FUJIFILM` make), image dimensions from both Fuji dimension tag layouts, compression detection, camera support/version checks, legacy single-strip entry handling, uncompressed Bayer/X-Trans paths, double-width hint handling, byte-order/bit-order selection, metadata, black levels, WB coefficients, camera sensor overrides, crop handling, and both rotated SuperCCD layouts.
- Added a family-local workaround for the strip data base: embedded TIFF strip offsets are relative to FIFF's second TIFF; older synthetic offsets use the first TIFF base. This follows the FIFF header and the vendored directory layout.

## Verified

- `cargo check --offline --manifest-path ports/lx-rawspeed/Cargo.toml` passed. The release `compare_image` example also built successfully with `CARGO_BUILD_JOBS=4`.
- Compared all six uncompressed files in `bench/work/rawcorpus` against the archive oracle. All six matched every serialized field and pixel byte, including FinePix S2Pro and S5000, FinePix X100 Bayer, X100T and X30 X-Trans, and X-T30 III. This covers old synthetic FIFF strip entries, embedded TIFF offsets, crop metadata, and the SuperCCD path.
- Two additional files named as compressed RAFs (X-S10 and X-T30 III) also matched exactly; their archive decode times were 29 ms and 24 ms. The vendored `isCompressed()` heuristic routes these through the uncompressed path.
- Hashed all ten family corpus files immediately before and after their comparison runs. All hashes were unchanged.
- Single-worker wall times, archive / Rust compare process, in milliseconds:

  | File | Oracle | Rust | Result |
  | --- | ---: | ---: | --- |
  | FinePix S2Pro | 65 | 208 | exact |
  | FinePix S5000 | 38 | 80 | exact |
  | FinePix X100 12-bit uncompressed | 55 | 139 | exact |
  | X-T30 III 14-bit uncompressed | 81 | 178 | exact |
  | X100T 14-bit uncompressed | 54 | 111 | exact |
  | X30 12-bit uncompressed | 51 | 113 | exact |
  | X-S10 14-bit compressed label | 29 | 44 | exact (uncompressed heuristic path) |
  | X-T30 III 14-bit compressed label | 24 | 28 | exact (uncompressed heuristic path) |
  | X-E5 14-bit lossless compressed | 1,298 | 135 | exact after this session's port |
  | X-T4 14-bit lossless compressed | 847 | 38 | exact after this session's port |

  These initial timings include process launch and serialization/comparison. The Rust values for X-E5 and X-T4 were captured before the codec was implemented, so they are not comparable decode timings; decode-only measurements are listed in the continuation record below.

## Continuation record

- Ported the Fuji compressed header, strip table, quantization parameters, MSB residual pump, predictor state, Bayer and X-Trans line schedules, output-line mapping, and block writes in `fuji_decompressor.rs`. Blocks decode independently and are currently dispatched sequentially, so changing `OMP_NUM_THREADS` does not change the result.
- Added synthetic malformed-signature, explicit 12-bit rejection, and truncated block payload cases for both Bayer and X-Trans. X-E5 and X-T4 corpus samples exercise successful multi-block decode, including a partial final block.
- Compared all ten RAF files against freshly generated archive output; all matched. Repeated both lossless compressed comparisons with `OMP_NUM_THREADS=1` and `8`; outputs were byte-identical. Input hashes remained unchanged.
- Added local decode-only timing probes that start the timer immediately before `decodeRaw()` / `decode_raw()` and stop immediately after; parsing, camera checks, process startup, and serialization are excluded. Median of five runs, `OMP_NUM_THREADS=1`:

  | File | Oracle decode CPU | Rust decode CPU |
  | --- | ---: | ---: |
  | X-E5 14-bit lossless compressed | 1,359.8 ms | 1,907.2 ms |
  | X-T4 14-bit lossless compressed | 876.5 ms | 1,240.2 ms |

  The earlier table remains process-level wall time and includes startup and serialization.

## Core gaps

- `ports/lx-rawspeed/src/tiff.rs`, `TiffEntry::root_data` is private and has no accessor. The vendor RAF decoder reads strip bytes from the data buffer retained by the specific entry's TIFF root. FIFF can synthesize the older strip entries against the first embedded TIFF while normal embedded TIFF entries refer to the second. The family currently reconstructs the base from the FIFF header; this matched the available uncompressed fixtures. A per-entry root-data accessor would remove this workaround and cover unusual FIFF directory layouts more directly. No shared core files were changed.

## Checklist status

- **Eligibility / constructor validation:** FUJIFILM make, dimensions, Fuji tag variants, compression heuristic and embedded/legacy FIFF base selection implemented; compressed-header validation included.
- **Uncompressed decode:** exact on all six uncompressed files.
- **Compressed decode:** exact on X-E5 and X-T4; the other two compressed-labeled files use the upstream uncompressed heuristic and match.
- **Metadata:** exact on all ten family corpus files.
- **Rotated SuperCCD:** verified through FinePix S2Pro and S5000 fixtures.
- **Synthetic edge cases / thread invariance:** malformed signature, explicit 12-bit rejection and truncated payload tests pass for both CFA paths; corpus output repeats with OMP settings 1 and 8.
- **CPU timings:** decode-only CPU medians are recorded above; Rust is about 40% slower on these two large lossless files.

## P4-87 continuation (2026-12-20)

- Added `ports/lx-rawspeed/src/decoders/fuji_decompressor.rs` and connected it only from the RAF family module. The implementation validates the Fuji header and image/CFA layout, retains explicit 12-bit compressed rejection, bounds strip reads through `ByteStream`, reconstructs adaptive gradient residuals, and copies decoded Bayer and X-Trans rows to their CFA positions. No shared core file was edited.
- The port has unit coverage for invalid signatures and explicit 12-bit compressed rejection on both CFA paths, plus truncated synthetic payloads on both paths. The ten-file corpus supplies successful Bayer and X-Trans compressed streams, including partial final blocks.
- Fresh archive comparisons: all 10/10 RAFs exact, including X-E5 14-bit X-Trans and X-T4 14-bit Bayer lossless compression. The one/eight `OMP_NUM_THREADS` outputs for both files were exact and mutually byte-identical. `cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml decoders::raf::fuji_decompressor::tests` passed (3 tests).
- The X-E5 and X-T4 times recorded in the initial table (oracle 1,298 ms / 847 ms) came from process-level measurements; they are not decode-only CPU measurements. This session did not claim new CPU timings because the supplied archive driver does not expose decode timing and the family has no internal timing harness yet.

