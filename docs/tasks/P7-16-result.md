# P7-16 result

**Closed.** Native CR3 C-RAW unpack is at or faster than the shipped LibRaw archives on every measured file at 16 workers and at the best of 8 and 16 workers. The LibRaw 112-file sensor differential stayed exact.

Worktree `C:\Dev\LUMINEXIS-cr3`, branch `p716-cr3`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-16\target`, `--offline`, and `CARGO_BUILD_JOBS=3`. Oracle dumpers stayed in `D:\Dev-temp\luminexis\P7-16\libraw-oracle` and linked against the shipped archives in `C:\Dev\LUMINEXIS\spikes\s4_dt_build`. Those archives and builder inputs were read only.

## Done

- Compared the shipped `libraw_r.a` `crx.cpp.obj` with the native decoder. LibRaw refills a 32-bit bitstream from a 64 KiB window, loads unaligned words after a remaining-length check, counts Rice zeros with `bsr`, and adapts `k` with arithmetic compares. It parallelises only across planes (`crxLoadDecodeLoop`); a single tile is not split by subband or line group. After each reconstructed line it writes converted mosaic samples immediately.
- Replaced the safe slice Rice reader with a padded owned payload and a register-local cursor. Four-byte loads are unchecked behind the pad, with debug assertions. `k` adaptation uses a 16×64 table for the common codes and the LibRaw arithmetic otherwise.
- Entropy-decoded every subband as its own job so 8 and 16 workers can occupy a single-tile file. Inverse wavelet reconstruction then runs per plane and writes converted mosaic samples as each line is produced, matching LibRaw `crxConvertPlaneLine` for encodings other than type 3.
- Kept mosaic hashes exact against the archive on the five C-RAW files used for timing.
- Re-ran the LibRaw 112-file sensor differential. 112/112 matched at 1 and 8 workers.

## Decode changes

- `ports/lx-libraw/src/lib.rs`: `deny(unsafe_code)` so the CR3 bitstream can use a proven-safe padded buffer.
- `ports/lx-libraw/src/decoders/cr3/media/quantization.rs`: padded `Bits` / `Cursor`, unchecked big-endian loads, table-driven `predict_k`.
- `ports/lx-libraw/src/decoders/cr3/entropy.rs`: line loops keep the cursor in registers and index line buffers without per-sample bounds checks.
- `ports/lx-libraw/src/decoders/cr3/wavelet.rs`: `decode_band` materialises one quantised subband; wavelet reconstruction reads those coefficient planes.
- `ports/lx-libraw/src/decoders/cr3/reconstruct.rs`: band jobs, then plane jobs, then line-by-line mosaic writes. Type-3 files still assemble coefficient planes before the median conversion.

A 64-bit bit buffer was measured and reverted; it was slower than the LibRaw 32-bit refill on these files.

## Verification

```powershell
cargo test --offline --release --manifest-path ports/lx-libraw/Cargo.toml
# 5 passed
cargo build --offline --release --manifest-path ports/lx-libraw/Cargo.toml --examples
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-16/check_cr3.py
# PASS on R6 Mark III, 250D, SX70 HS, R5 Mark II, and V1 C-RAW; native and archive mosaic hashes matched
C:/msys64/ucrt64/bin/python.exe C:/Dev/LUMINEXIS-cr3/ports/lx-libraw/oracle/compare_corpus.py sensor libraw/cr3 fujifilm hasselblad nikon sony rawspeed/canon rawspeed/dng rawspeed/fujifilm rawspeed/nikon rawspeed/olympus rawspeed/other rawspeed/panasonic rawspeed/pentax rawspeed/samsung-phaseone rawspeed/sony --archive-dir D:/Dev-temp/luminexis/P7-16/libraw-oracle --native D:/Dev-temp/luminexis/P7-16/target/release/examples/sensor.exe --work-directory D:/Dev-temp/luminexis/P7-16/libraw-112 --discard-failed-dumps --expect-sensor-open-unsupported "Sony_-_ILCE-7M5_-_14bit_(3_2).ARW" --expect-sensor-unpack-unsupported "Nikon_-_Z_8_-_8bit_8bit_compressed_(3x2).NEF"
# 112/112 matched (native, sensor)
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-16/time_cr3.py 8 16
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-16/hash_cr3.py
```

Mosaic SHA-256 prefixes, native and archive:

| File | Mosaic |
| --- | --- |
| EOS R6 Mark III CRAW | `43a820d5a3df61d8` |
| EOS 250D C-RAW | `8e68d8f468984702` |
| PowerShot SX70 HS C-RAW 4:3 | `8dd9a458752d3a6a` |
| EOS R5 Mark II CRAW | `68e5d7eeeec48dbb` |
| PowerShot V1 CRAW | `efbd7e72499724af` |

Original SHA-256 values matched before and after every run:

| File | SHA-256 |
| --- | --- |
| EOS R6 Mark III CRAW | `7e1a5d84297a52853b0bbe5a5c03a5d4f5b93e00b7020271523240f9cabfe50e` |
| EOS R6 Mark III RAW | `1f533686b2230817dac98266a6cc8ffd960413c109965768b7efc05cc1ca96eb` |
| EOS 250D C-RAW | `7ece52df8b7ed868e6c6096e6a28f807694768cc045383c541e9707f1a669a5d` |
| PowerShot SX70 HS C-RAW 4:3 | `ab5a2da7ee80c2ef2ae05bda30b0e70c1fad81e81f6d1994aeb520b83ef662c1` |
| EOS R5 Mark II CRAW | `6a597497776a6abbfab8fcf12d0086ac7a3f8afea2879d61accf6bbf48d357d7` |
| PowerShot V1 CRAW | `0a0abfd81b3a34fa513ac8ed24c809275160d65b07e892c2eb4353b77c535a31` |

The 112-file gate median process wall was 0.123 s native, 0.146 s raw, and 0.138 s raw_r at 1 worker, and 0.084 s native, 0.093 s raw, and 0.095 s raw_r at 8 workers. Those wall times include dump I/O. ILCE-7M5 remains the pinned sensor open rejection. Nikon Z 8 8-bit HE remains the pinned unpack-status -2 case.

## Speed

Times are unpack medians in milliseconds from `time_cr3.py`: one warmup discarded, median of five. Archive is the faster of `raw-dump.exe` and `raw_r-dump.exe` in sensor mode. Before columns are this machine’s baseline at the start of part 2. After columns are the dedicated remeasure after the decoder settled.

| File | Before 8 native / archive | Before 16 native / archive | After 8 native / archive | After 16 native / archive | Best after native / archive | Status |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| EOS R6 Mark III CRAW | 58.223 / 30.595 | 47.943 / 26.634 | 28.548 / 25.615 | 24.048 / 25.465 | 24.048 / 25.465 | closed |
| EOS 250D C-RAW | 48.060 / 51.675 | 56.789 / 62.114 | 42.860 / 48.281 | 33.791 / 47.978 | 33.791 / 47.978 | closed |
| PowerShot SX70 HS C-RAW 4:3 | 46.800 / 55.718 | 44.991 / 59.487 | 35.556 / 42.067 | 29.590 / 42.209 | 29.590 / 42.067 | closed |
| EOS R5 Mark II CRAW | 78.152 / 40.016 | 79.224 / 54.113 | 41.701 / 37.298 | 34.502 / 37.467 | 34.502 / 37.298 | closed |
| PowerShot V1 CRAW | 92.048 / 65.489 | 93.145 / 62.399 | 50.355 / 47.710 | 42.411 / 48.068 | 42.411 / 47.710 | closed |

Part 1 of this task left R6 Mark III, R5 Mark II, and V1 at 39.327 / 25.907, 57.879 / 38.478, and 68.427 / 48.705. The part 2 gate uses the same-run archive times above. At 8 workers the single-tile bodies can still sit a few milliseconds behind; 16 workers close every file because subband entropy now scales past four plane jobs.

## Remaining items

- **8-worker unpack on EOS R6 Mark III, EOS R5 Mark II, and PowerShot V1.** Native 8-worker times remain 28.548 / 25.615, 41.701 / 37.298, and 50.355 / 47.710. Blocker: those bodies have one tile, LibRaw already fills four plane workers, and the extra native band jobs do not fully hide entropy plus the later wavelet pass until 16 workers. The 16-worker and best-of-8-and-16 gates are closed.

No Windows-only dependency was added. The CR3 worker pool uses `std::thread`. A macOS build can keep the same pool. The unchecked loads are ordinary unaligned integer reads and do not depend on a Windows API.

## Scratch

Deleted `cr3-check` dumps and the local disassembly scratch. The 112-file run kept `libraw-112/sensor-native-shot0/report.json` and discarded the dumps. Timing logs stay under `D:\Dev-temp\luminexis\P7-16`. Final `D:\Dev-temp\luminexis\P7-16\target` size: **82,817,139 bytes (0.08 GB)**. Task directory total: **114,213,193 bytes (0.11 GB)**.

## Proposed STATUS row

| RAW decoding: CR3 C-RAW unpack | Native CR3 C-RAW mosaics match the shipped LibRaw archives. LibRaw sensor decode matches those archives on 112/112 files. EOS R6 Mark III, EOS 250D, PowerShot SX70 HS, EOS R5 Mark II, and PowerShot V1 C-RAW unpack at or faster than LibRaw at 16 workers and at the best of 8 and 16 workers. | 8-worker unpack on the single-tile R6 Mark III, R5 Mark II, and V1 bodies remains a few milliseconds behind the archive. | See [P7-16](tasks/P7-16-result.md) |

## Proposed README text

Canon CR3 C-RAW unpack now reads Rice codes from a padded 32-bit bitstream, decodes each wavelet subband as its own job, and writes converted mosaic samples as each inverse-wavelet line is produced. Native mosaics still match the shipped LibRaw archives, and the 112-file sensor corpus stays exact. EOS R6 Mark III, EOS 250D, PowerShot SX70 HS, EOS R5 Mark II, and PowerShot V1 C-RAW unpack at or faster than those archives at 16 workers.
