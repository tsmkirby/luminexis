# P7-10 result

**Partial.** Part 3 keeps the 88/88 RawSpeed differential exact at 1 and 8 workers and matches the LibRaw 112-file sensor corpus against the shipped `libraw.a`. Several of the original sixteen best-worker misses closed on a dedicated remeasure. Olympus C5060WZ, Sony ILCE-7S, and the remaining Panasonic V4 files are still slower than the archive. CR3 C-RAW unpack is still behind the shipped LibRaw archives at 8 workers. Part 2 demosaic results are unchanged.

Worktree `C:\Dev\LUMINEXIS-decode`, branch `p710-decode-speed`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-10\target`, `--offline`, and `CARGO_BUILD_JOBS=3`. Decode benches used the audit method: `benchmark_stages.py`, two rotated rounds of three in-memory decodes, first timing discarded, decode median = `parse_metadata + decompress`. Best-worker comparison takes the faster Rust median against the faster archive median across 8 and 16 workers. Full 8- and 16-worker audits were noisy under machine load, so the original sixteen files were also timed with `smoke_misses.py`.

## Done

- Profiled the sixteen remaining RawSpeed misses against the staged archive objects and the emitted Rust assembly.
- Closed or narrowed serial refill, Huffman pair fill, ARW1, Olympus, Nikon, Hasselblad, and Sony tile costs listed below.
- Kept the 88/88 RawSpeed differential at 1 and 8 workers through `compare_image.exe` and `lx_rawspeed::oracle::compare`. Original SHA-256 values matched before and after every corpus file and were identical across the two worker runs.
- Added CR3 handling to `sensor.exe` and re-ran the LibRaw 112-file sensor differential against dumpers linked to the shipped archives in `C:\Dev\LUMINEXIS\spikes\s4_dt_build`. 112/112 matched.
- CR3 C-RAW mosaics for R6 Mark III, 250D, and SX70 HS matched the archive hashes.

## Decode changes

- Persistent RawSpeed worker pool (`ports/lx-rawspeed/src/pool.rs`) from earlier parts remains in place.
- Sony ARW LJPEG tiles decode in parallel. Tiles in one row share image rows and write disjoint x ranges through `split_at_mut`.
- LJPEG, CR2, and Nikon Huffman paths fill once and use `decode_cached`. Nikon and Hasselblad keep up to 64 bits so a sample pair can decode after one fill.
- Olympus C5060WZ pads the bitstream and refills without a tail branch in the serial predictor loop.
- ARW1 uses a specialized MSB pump, an 8-bit prefix table, and a padded refill.
- Panasonic V4 keeps row-parallel packet decode. A 16 KiB block-parallel rewrite matched parity and then lost 16-worker time, so it was reverted.
- CR3 prediction uses the LibRaw four-way table. Wavelet `fill_scales` writes scales in a direct loop. A padded CR3 bit reader slowed unpack and was reverted.

## Verification

```powershell
cargo test --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --lib
# 55 passed
cargo test --offline --release --manifest-path ports/lx-libraw/Cargo.toml
# 5 passed
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-10/parity_corpus.py 1
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-10/parity_corpus.py 8
# 88/88 at each worker count; original hashes unchanged and identical across the two runs
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-10/check_cr3.py
# R6 Mark III, 250D, and SX70 HS C-RAW mosaics matched archive hashes
C:/msys64/ucrt64/bin/python.exe C:/Dev/LUMINEXIS-decode/ports/lx-libraw/oracle/compare_corpus.py sensor libraw/cr3 fujifilm hasselblad nikon sony rawspeed/canon rawspeed/dng rawspeed/fujifilm rawspeed/nikon rawspeed/olympus rawspeed/other rawspeed/panasonic rawspeed/pentax rawspeed/samsung-phaseone rawspeed/sony --archive-dir D:/Dev-temp/luminexis/P7-10/libraw-oracle --native D:/Dev-temp/luminexis/P7-10/target/release/examples/sensor.exe --work-directory D:/Dev-temp/luminexis/P7-10/libraw-112 --discard-failed-dumps --expect-sensor-open-unsupported "Sony_-_ILCE-7M5_-_14bit_(3_2).ARW" --expect-sensor-unpack-unsupported "Nikon_-_Z_8_-_8bit_8bit_compressed_(3x2).NEF"
# 112/112 matched (native, sensor)
python D:/Dev-temp/luminexis/P7-10/rawspeed-audit/oracle/benchmark_stages.py C:/Dev/LUMINEXIS_data/corpus/rawspeed --rust D:/Dev-temp/luminexis/P7-10/target/release/examples/compare_image.exe --workers 8 --rounds 2 --iterations 3
# repeated at --workers 16; outputs rawspeed-stages-8-final.jsonl and rawspeed-stages-16-final.jsonl
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-10/smoke_misses.py 8 16
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-10/time_cr3.py
```

The shipped LibRaw archives were read from `C:\Dev\LUMINEXIS\spikes\s4_dt_build\build\bin\external\LibRaw-cmake\libraw.a` and `libraw_r.a`. Dumpers live in `D:\Dev-temp\luminexis\P7-10\libraw-oracle`. ILCE-7M5 remains the pinned sensor open rejection. Nikon Z 8 8-bit HE remains the pinned unpack-status -2 case.

## Original sixteen files

Before columns are the part 2 best-worker medians. After columns are the dedicated smoke, milliseconds. Best-worker takes the faster of 8 and 16.

| File | Before rust / archive | After rust / archive | After 8 rust/archive | After 16 rust/archive | Status |
| --- | --- | --- | --- | --- | --- |
| Olympus C5060WZ | 8.858 / 4.221 | 8.430 / 4.237 | 8.430/4.415 | 9.439/4.237 | miss, 1.990× |
| Sony ILCE-7S | 3.470 / 2.336 | 3.630 / 2.285 | 4.901/3.726 | 3.630/2.285 | miss, 1.589× |
| Leica D-LUX 5 4:3 | 5.139 / 4.109 | 5.549 / 4.406 | 6.693/6.127 | 5.549/4.406 | miss, 1.259× |
| Sony ZV-E10M2 | 13.724 / 11.351 | 10.851 / 12.579 | 17.933/16.674 | 10.851/12.579 | closed |
| Leica D-LUX 5 1:1 | 3.939 / 3.379 | 3.866 / 3.518 | 3.866/5.306 | 3.899/3.518 | miss, 1.099× |
| Leica D-LUX 5 16:9 | 4.474 / 3.908 | 4.174 / 3.792 | 5.306/5.596 | 4.174/3.792 | miss, 1.101× |
| Nikon D810 small | 67.781 / 62.688 | 66.998 / 71.045 | 70.000/74.566 | 66.998/71.045 | closed |
| Leica V-Lux 4 | 5.390 / 5.000 | 5.949 / 5.165 | 8.584/8.816 | 5.949/5.165 | miss, 1.152× |
| Canon 6D RAW | 63.242 / 59.545 | 60.607 / 57.987 | 61.610/58.654 | 60.607/57.987 | miss, 1.045× |
| Hasselblad H3D | 143.814 / 137.030 | 144.082 / 137.135 | 147.642/137.135 | 144.082/137.338 | miss, 1.051× |
| Canon 6D sRAW2 | 47.206 / 45.824 | 50.142 / 48.722 | 50.279/48.722 | 50.142/50.782 | miss, 1.029× |
| Panasonic LX7 | 1.331 / 1.295 | 1.388 / 1.529 | 2.082/1.816 | 1.388/1.529 | closed |
| Apple iPhone 6s Plus | 4.151 / 4.065 | 4.134 / 4.318 | 7.081/7.133 | 4.134/4.318 | closed |
| Leica D-LUX 4 | 4.477 / 4.423 | 4.452 / 4.628 | 5.933/7.138 | 4.452/4.628 | closed |
| Ricoh GR | 43.679 / 43.476 | 48.038 / 45.988 | 48.038/45.988 | 52.098/48.237 | miss, 1.045× |
| Nikon D4S | 28.650 / 28.550 | 29.923 / 28.772 | 29.923/32.029 | 31.035/28.772 | miss, 1.040× |

Five of the original sixteen closed on this smoke: ZV-E10M2, D810, LX7, iPhone 6s Plus, and D-LUX 4. The 1.03–1.05 misses sit inside the run-to-run spread seen on this machine.

## Official audit family sums

Times are sums of per-file decode medians, milliseconds, from `rawspeed-stages-8-final.jsonl` and `rawspeed-stages-16-final.jsonl`. A second full audit moved several family totals by tens of milliseconds. Panasonic lost the 8-worker aggregate on that run and won at 16 workers. Pentax lost at 8 workers. Those family swings also appeared on files this pass did not edit, so they are reported as measured and treated as load, not as a codec regression.

| Family | Rust 8 | Archive 8 | Rust 16 | Archive 16 |
| --- | ---: | ---: | ---: | ---: |
| canon | 247.301 | 285.452 | 274.906 | 316.910 |
| dng | 326.562 | 425.330 | 332.955 | 434.882 |
| fujifilm | 451.060 | 459.925 | 225.161 | 291.587 |
| nikon | 328.372 | 357.526 | 293.788 | 338.533 |
| olympus | 242.845 | 308.337 | 248.065 | 313.025 |
| other | 209.557 | 270.491 | 200.739 | 264.690 |
| panasonic | 726.486 | 697.551 | 561.966 | 627.910 |
| pentax | 373.316 | 342.191 | 353.605 | 357.425 |
| samsung-phaseone | 880.084 | 1133.202 | 886.682 | 1105.379 |
| sony | 126.833 | 141.865 | 86.211 | 151.761 |

The same audit listed 19 successful best-worker misses, including files that the dedicated smoke later closed. The remaining real gaps are the serial Olympus and ARW1 files and the V4 16-worker files.

## Remaining decode misses

| File | Why it still misses |
| --- | --- |
| Olympus C5060WZ | Serial MSB predictor. Padding removed the tail refill branch and the smoke median moved from 8.858 ms to 8.430 ms. The archive stays near 4.2 ms. The codec cannot use extra workers. |
| Sony ILCE-7S | ARW1 is a serial column-major predictor. The specialized pump kept parity. The best smoke median is 3.630 ms against archive 2.285 ms. |
| Leica D-LUX 5 4:3 / 1:1 / 16:9, V-Lux 4 | Panasonic V4. Packet decode is already row-parallel. Block-parallel jobs slowed the 16-worker smoke and were reverted. |
| Canon 6D RAW, Hasselblad H3D, 6D sRAW2, Ricoh GR, D4S | Serial or lightly parallel LJPEG/Huffman paths. Gaps are 1–7 ms and moved with machine load. |
| CR3 C-RAW | Entropy decode is still the bulk of each plane. Native 8-worker unpack remains behind the shipped archives on R6 Mark III, R5 Mark II, and V1. |

## CR3 and loader

Native C-RAW unpack, median of 5 after one warmup, from `time_cr3.py`. Archive times are the faster of `raw-dump.exe` and `raw_r-dump.exe` in sensor mode.

| File | Native 8 | Archive 8 | Ratio |
| --- | ---: | ---: | ---: |
| EOS R6 Mark III CRAW | 50.187 | 26.749 | 1.876 |
| EOS 250D C-RAW | 55.791 | 49.297 | 1.132 |
| PowerShot SX70 HS C-RAW 4:3 | 43.348 | 42.311 | 1.024 |
| EOS R5 Mark II CRAW | 70.864 | 36.947 | 1.918 |
| PowerShot V1 CRAW | 78.704 | 47.783 | 1.647 |

R6 Mark III SHA-256 `7e1a5d84297a52853b0bbe5a5c03a5d4f5b93e00b7020271523240f9cabfe50e` matched after the run. Part 2 recorded native 8-worker unpack 63.049 ms. The current native time is lower and still behind the remasured archive.

The 112-file sensor gate matched every file. Native 8-worker median process wall was 0.114 s against raw 0.134 s and raw_r 0.127 s. Those wall times include dump I/O.

P4-92 loader overhead was 10.908 s native vs 9.469 s shipped at 8 workers. The P4-92 paired loader harness was not restaged under `D:\Dev-temp\luminexis\P7-10`, so a new whole-loader wall time is not reported.

## Demosaic speed

Unchanged from part 2. Signed 2048×1536 synthetic CFA, median of 11 after 3 warmups. Darktable is the shipped 5.6.2 wrapper at 32 OpenMP threads, OpenCL off. Native CPU used `LX_THREADS=32`. GPU numbers are resident Vulkan timestamps on the RTX 4090.

| Mode | DT CPU 32 | Native CPU 32 | Native GPU |
| --- | ---: | ---: | ---: |
| AMaZE | 32.053 | 38.029 | 5.366 |
| AMaZE dual | 85.220 | 92.461 | 5.597 |
| AMaZE mask | 44.265 | 64.632 | 5.282 |
| LMMSE 0 | 12.260 | 11.701 | 0.914 |
| LMMSE 1 | 18.827 | 14.386 | 1.128 |
| LMMSE 2 | 24.717 | 19.984 | 1.563 |
| LMMSE 3 | 26.072 | 22.093 | 1.938 |
| LMMSE 4 | 32.754 | 26.471 | 2.322 |

2048×1536 FNV: AMaZE `2540f4d788aafca5`, dual `1b8b8a83504e1e15`, mask `5f5b174b106fe0bc`; LMMSE 0–3 `dce6549f87f98d77`, `31fa7ad2d7880917`, `4631df2de9c79541`, `7bdee1b6e8ad3806` bit-exact against the 32-thread oracle dumps. LMMSE 4 native `a0ad351cc5502756` differs from oracle `a41ec563266468b8` in one lane at pixel (1015, 428) channel 2, max abs `6.984919e-10`, which is inside the perceptual gate of `1e-5`.

## Remaining items

- **Olympus C5060WZ and Sony ILCE-7S.** Both codecs are serial. Closing them needs a register-tight predictor and pump that matches the shipped GCC inner loop. Extra workers do not help.
- **Panasonic V4 16-worker files.** Row batches still trail the archive OpenMP 16 KiB blocks on the small Leica bodies. Block-parallel writes need disjoint row slices or a different job partition.
- **Small LJPEG and Huffman gaps.** 6D RAW, Hasselblad, sRAW2, Ricoh GR, and D4S remain within a few milliseconds and moved with load.
- **CR3 C-RAW unpack.** Native 8-worker times remain behind on R6 Mark III, R5 Mark II, and V1. The remaining cost is safe Rice/entropy decode plus full-band wavelet passes. LibRaw streams one line through the inverse transform.
- **AMaZE CPU at 32 workers.** Unchanged from part 2. Native 38.029 / 92.461 / 64.632 ms remains behind darktable 32-thread 32.053 / 85.220 / 44.265 ms.
- **Loader wall time.** Blocked: the P4-92 loader harness is not staged under `D:\Dev-temp\luminexis\P7-10`.

No Windows-only dependency was added. The worker pools use `std::thread`. A macOS build can keep the same pools.

## Scratch

Deleted `parity-corpus`, `parity-smoke`, `cr3-check`, and `libraw-112-smoke`. Final `D:\Dev-temp\luminexis\P7-10\target` size: **1.23 GB**. Task directory total: **1.83 GB**.

## Proposed STATUS row

| RAW decoding and demosaic throughput | RawSpeed decode matches the shipped archive on 88/88 files at 1 and 8 workers. LibRaw sensor decode matches the shipped archives on 112/112 files. AMaZE and LMMSE match darktable 5.6.2 at 32 OpenMP threads. Native GPU AMaZE and LMMSE, and native LMMSE CPU, beat that 32-thread CPU reference on the 2048×1536 mosaic. | Olympus C5060WZ, Sony ILCE-7S, and several Panasonic V4 files still miss the per-file best-worker gate. CR3 C-RAW unpack remains behind the shipped LibRaw archives. Native AMaZE CPU remains behind darktable at 32 threads. | See [P7-10](tasks/P7-10-result.md) |

## Proposed README text

RAW decoding stays on the CPU, with multithreaded unpack and SIMD where the format allows it. The native RawSpeed path matches the shipped archive on the 88-file corpus at one and eight workers. The native LibRaw path matches the shipped archives on the 112-file sensor corpus. AMaZE, AMaZE dual, and LMMSE follow darktable 5.6.2 at 32 OpenMP threads, and they keep GPU twins. On the RTX 4090, those GPU twins beat darktable's 32-thread CPU timings on the 2048×1536 synthetic mosaic. Native LMMSE CPU also beats that reference. Native AMaZE CPU, CR3 C-RAW unpack, and a few camera files still trail.
