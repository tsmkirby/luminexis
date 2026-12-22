# P7-16 result

**Partial.** Native CR3 C-RAW unpack is faster than the P7-10 baseline on every measured file. EOS 250D and PowerShot SX70 HS now beat the shipped LibRaw archives at the best of 8 and 16 workers. EOS R6 Mark III, EOS R5 Mark II, and PowerShot V1 remain behind. The LibRaw 112-file sensor differential stayed exact.

Worktree `C:\Dev\LUMINEXIS-cr3`, branch `p716-cr3`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-16\target`, `--offline`, and `CARGO_BUILD_JOBS=3`. Oracle dumpers were copied from `D:\Dev-temp\luminexis\P7-10\libraw-oracle` and linked against the shipped archives in `C:\Dev\LUMINEXIS\spikes\s4_dt_build`. Those archives and builder inputs were read only.

## Done

- Replaced the full-band CR3 inverse wavelet with LibRaw’s streaming line-by-line 5/3 inverse transform. Each level pulls one reconstructed line at a time through a small ring of line buffers, matching `crxIdwt53FilterDecode` / `crxIdwt53FilterTransform` / `crxIdwt53FilterGetLine` in `crx.cpp`.
- Parallelised tile/plane jobs with a work-stealing index, the same split LibRaw uses across planes. R6 Mark III, R5 Mark II, and V1 are single-tile four-plane files, so 8 and 16 workers both run four decode jobs.
- Ported the Rice/Golomb reader to LibRaw’s 32-bit bitstream (`crxBitstreamGetZeros` / `crxBitstreamGetBits`): 32-bit word refill, bit-scan of the first one-bit, and a failed flag so the sample loop does not branch on `Result` for every Rice code. Inverse quantisation now scales the decoded band line in place.
- Kept mosaic hashes exact against the archive on the five C-RAW files used for timing.
- Re-ran the LibRaw 112-file sensor differential. 112/112 matched at 1 and 8 workers.

## Decode changes

- `ports/lx-libraw/src/decoders/cr3/wavelet.rs`: streaming `Level` / `BandStream` pull decoder. High-band pairs and low/HL rows feed the horizontal 5/3 lift without an extra scratch copy. Tiles with a neighbour below still keep a six-line history for the delayed tail.
- `ports/lx-libraw/src/decoders/cr3/media/quantization.rs`: 32-bit `Bits` reader with LibRaw refill and zero-run scan. QP Rice uses the same reader.
- `ports/lx-libraw/src/decoders/cr3/entropy.rs`: rounding-free predicted lines stay on a dedicated loop. Band lines are scaled in place after entropy.
- `ports/lx-libraw/src/decoders/cr3/reconstruct.rs`: tile/plane jobs are claimed from an atomic index.

A bulk run-length reader that consumed extra one-bits was reverted. An earlier 32-bit reader that placed the tail byte in the wrong end of the word desynchronised real R6 files and was replaced by the LibRaw byte path.

On R6 Mark III the remaining wall time is still entropy. A profiled unpack spent about 78–83 ms of CPU in Rice/entropy across the four plane workers, against about 31–35 ms of decode wall time. Safe Rust bounds checks and the remaining per-line copies keep that inner loop behind the shipped GCC objects. Extra workers past four do not help the single-tile bodies.

## Verification

```powershell
cargo test --offline --release --manifest-path ports/lx-libraw/Cargo.toml
# 5 passed
cargo build --offline --release --manifest-path ports/lx-libraw/Cargo.toml --examples
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-16/check_cr3.py
# R6 Mark III, 250D, SX70 HS, R5 Mark II, and V1 C-RAW mosaics matched archive hashes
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

The 112-file gate median process wall was 0.117 s native, 0.142 s raw, and 0.141 s raw_r at 1 worker, and 0.085 s native, 0.095 s raw, and 0.093 s raw_r at 8 workers. Those wall times include dump I/O. ILCE-7M5 remains the pinned sensor open rejection. Nikon Z 8 8-bit HE remains the pinned unpack-status -2 case.

## Speed

Times are unpack medians in milliseconds from `time_cr3.py`: one warmup discarded, median of five. Archive is the faster of `raw-dump.exe` and `raw_r-dump.exe` in sensor mode. Before columns are this machine’s baseline at the start of the task. After columns are the dedicated remeasure after the decoder settled.

| File | Before 8 native / archive | After 8 native / archive | After 16 native / archive | Best after native / archive | Status |
| --- | ---: | ---: | ---: | ---: | --- |
| EOS R6 Mark III CRAW | 51.895 / 34.363 | 40.037 / 25.907 | 39.327 / 27.079 | 39.327 / 25.907 | miss, 1.518× |
| EOS 250D C-RAW | 56.863 / 52.192 | 52.228 / 50.689 | 46.392 / 49.420 | 46.392 / 49.420 | closed |
| PowerShot SX70 HS C-RAW 4:3 | 47.274 / 45.337 | 38.888 / 42.490 | 39.551 / 43.522 | 38.888 / 42.490 | closed |
| EOS R5 Mark II CRAW | 76.220 / 49.034 | 57.879 / 38.478 | 62.970 / 38.666 | 57.879 / 38.478 | miss, 1.504× |
| PowerShot V1 CRAW | 102.074 / 54.185 | 68.427 / 48.705 | 69.401 / 48.869 | 68.427 / 48.705 | miss, 1.405× |

P7-10 recorded native 8-worker unpack 50.187 / 26.749 on R6 Mark III, 55.791 / 49.297 on 250D, 43.348 / 42.311 on SX70 HS, 70.864 / 36.947 on R5 Mark II, and 78.704 / 47.783 on V1. The current native times are lower on every file. 250D at 8 workers measured 1.030× on the dedicated run and closed on earlier runs of the same decoder; the best-worker gate uses 16 workers and closes.

R6 Mark III, R5 Mark II, and V1 stay behind after a streaming wavelet, LibRaw-style plane jobs, and a 32-bit Rice reader. Further work needs a tighter safe entropy loop that matches the shipped objects, or an allowed unsafe inner scan. That is the recorded stop for this task.

## Remaining items

- **EOS R6 Mark III, EOS R5 Mark II, and PowerShot V1 C-RAW unpack.** Native best-worker times remain 1.41–1.52× the archive. Blocker: safe Rice/entropy decode is still the bulk of each plane, and these bodies have one tile and four planes, so extra workers past four do not close the gap.
- **EOS 250D at 8 workers.** The dedicated run measured 52.228 ms against archive 50.689 ms. Blocker: run-to-run spread on this machine; 16 workers already beat the archive.

No Windows-only dependency was added. The CR3 worker pool uses `std::thread`. A macOS build can keep the same pool.

## Scratch

Deleted `cr3-check` dumps. The 112-file run kept `libraw-112/sensor-native-shot0/report.json` and discarded the dumps. Timing logs stay under `D:\Dev-temp\luminexis\P7-16`. Final `D:\Dev-temp\luminexis\P7-16\target` size: **81,780,985 bytes (0.08 GB)**. Task directory total: **140,177,315 bytes (0.13 GB)**.

## Proposed STATUS row

| RAW decoding: CR3 C-RAW unpack | Native CR3 C-RAW mosaics match the shipped LibRaw archives. LibRaw sensor decode matches those archives on 112/112 files. EOS 250D and PowerShot SX70 HS C-RAW unpack at or faster than LibRaw at the best of 8 and 16 workers. | EOS R6 Mark III, EOS R5 Mark II, and PowerShot V1 C-RAW unpack remain behind the shipped archives. The remaining cost is safe Rice/entropy decode on single-tile four-plane files. | See [P7-16](tasks/P7-16-result.md) |

## Proposed README text

Canon CR3 C-RAW unpack now streams each inverse-wavelet line the way LibRaw does, and it decodes Rice codes from a 32-bit bitstream. Native mosaics still match the shipped LibRaw archives, and the 112-file sensor corpus stays exact. EOS 250D and PowerShot SX70 HS C-RAW unpack at or faster than those archives. EOS R6 Mark III, EOS R5 Mark II, and PowerShot V1 C-RAW unpack remain slower.
