# P7-10 result

**Partial.** Part 2 matches AMaZE and LMMSE to darktable 5.6.2 at 32 OpenMP threads. Native GPU AMaZE and LMMSE beat that 32-thread CPU reference on the 2048×1536 mosaic. Native LMMSE CPU also beats it. Native AMaZE CPU remains behind the 32-thread darktable times. Part 1 RawSpeed family aggregates still beat the shipped archive, with sixteen per-file misses. CR3 C-RAW unpack and the LibRaw 112-file differential remain open.

Worktree `C:\Dev\LUMINEXIS-decode`, branch `p710-decode-speed`. Cargo used `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P7-10\target`, `--offline`, and `CARGO_BUILD_JOBS=3`. Decode benches used the audit method: `benchmark_stages.py`, two rotated rounds of three in-memory decodes, first timing discarded, decode median = `parse_metadata + decompress`. Best-worker comparison takes the faster Rust median against the faster archive median across 8 and 16 workers. League of Legends clients were the top CPU consumers during timings.

## Done

- Reproduced the P7-08 per-file decode medians at 8 and 16 workers into `rawspeed-stages-8-before.jsonl` and `rawspeed-stages-16-before.jsonl`. Before: 79 successful files, 9 agreed rejections, 21 best-worker misses. Panasonic lost the 16-worker family aggregate.
- Profiled the slow files against the staged archive objects in `D:\Dev-temp\luminexis\P7-10\asm` and the emitted Rust assembly. Closed or narrowed the bit-pump, Huffman, unpack, tile, and allocation costs listed below.
- Kept the 88/88 RawSpeed differential at 1 and 8 workers through `compare_image.exe` and `lx_rawspeed::oracle::compare`. Original SHA-256 values matched before and after every corpus file.
- Emulated darktable's 32-thread static OpenMP partition for AMaZE and LMMSE. Each of 32 virtual workers owns zeroed scratch and walks a contiguous collapsed-tile block. Real pool width does not change the output.
- Regenerated the AMaZE/LMMSE oracle captures at `--threads 32` with OpenCL disabled. Recorded **AMaZE/LMMSE reference = darktable 5.6.2 at 32 OpenMP threads, static schedule** in ADR-004 and `docs/ports/demosaic-bayer.md`.
- Demosaic oracle tests passed at `LX_THREADS=1` and `8`. `bayer_twin` passed on RTX 4090 Vulkan.

## Decode changes

- Persistent RawSpeed worker pool (`ports/lx-rawspeed/src/pool.rs`) replaces per-decode `thread::scope` for Panasonic, DNG lossless tiles, and Sony LJPEG tile rows.
- LJPEG uses `HuffmanLut` and `fill_huffman`. Sony tiles write through `decode_tile_band` without a vector of row slices.
- Hasselblad uses `BitOrder::Msb32` fill, a Huffman LUT, and cached decode. The second fill is skipped when 32 bits remain.
- CHDK A640 10-bit Msb16 unpack is a 16-bit little-endian word stream.
- Panasonic V4 loads each 16-byte packet as `u128` and keeps worker-sized row batches.
- Olympus C5060WZ uses a 4096-entry leading-zero table, unchecked stores, and a split first-row / later-row predictor loop.
- ARW1 stores through `get_unchecked_mut`. Samsung V2 fills with `fill_huffman_msb32`.
- Fuji compressed decode fills the Huffman window before the unary read.
- LMMSE CPU uses a persistent tile-row pool. Part 1 kept tiles serial because live scratch carried into the next tile.
- AMaZE GPU `pin()` keeps rounded bits in a private store/load instead of a workgroup atomic.
- Part 2: AMaZE and LMMSE CPU keep 32 persistent per-worker scratches, zeroed at the start of each call. GPU twins dispatch one workgroup grid per serial worker step, with `worker` taken from the Z workgroup id and per-worker scratch slices.

## Verification

```powershell
cargo test --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --lib
# 55 passed
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-10/parity_corpus.py 1
C:/msys64/ucrt64/bin/python.exe D:/Dev-temp/luminexis/P7-10/parity_corpus.py 8
# 88/88 at each worker count; original hashes unchanged and identical across the two runs
$env:LX_THREADS='1'; cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture
$env:LX_THREADS='8'; cargo test --offline --release --manifest-path ports/lx-op-demosaic-rcd/Cargo.toml -- --nocapture
# 28 passed at each setting. Digest gates ran, including 260 LMMSE outputs and 144 AMaZE primary/dual/mask outputs. With LX_BAYER_ORACLE_BITS=D:\Dev-temp\luminexis\P7-10\oracle32 the same suite compared 15103680 LMMSE lanes and 9049152 AMaZE-family lanes bit-exact.
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test bayer_twin -- --nocapture --test-threads=1
# 8 passed; AMaZE primary bit-exact on the twin cases; AMaZE dual max 2.3841858e-7; LMMSE max 1.0728836e-6
cargo test --offline --release --manifest-path ports/lx-libraw/Cargo.toml
# 5 passed
python D:/Dev-temp/luminexis/P7-10/rawspeed-audit/oracle/benchmark_stages.py C:/Dev/LUMINEXIS_data/corpus/rawspeed --rust D:/Dev-temp/luminexis/P7-10/target/release/examples/compare_image.exe --workers 8 --rounds 2 --iterations 3
# repeated at --workers 16; outputs rawspeed-stages-8-final.jsonl and rawspeed-stages-16-final.jsonl
```

The LibRaw 112-file gate was not re-run. `compare_corpus.py` needs `raw-dump.exe` linked against the shipped `libraw.a`. That archive is not present in this worktree or under `D:\Dev-temp\luminexis\P7-10`. The P4-91 builder reads `C:\Dev\LUMINEXIS\spikes\s4_dt_build`, and the host rule for this run forbids touching that checkout.

## Family decode sums

Times are sums of per-file decode medians, milliseconds.

| Family | Before rust 8 | Before archive 8 | After rust 8 | After archive 8 | Before rust 16 | Before archive 16 | After rust 16 | After archive 16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| canon | 260.419 | 278.646 | 234.108 | 272.534 | 255.774 | 271.575 | 231.037 | 262.540 |
| dng | 346.326 | 385.361 | 291.807 | 383.734 | 360.504 | 407.078 | 286.960 | 379.557 |
| fujifilm | 316.404 | 396.868 | 309.539 | 388.593 | 321.756 | 321.275 | 201.525 | 254.406 |
| nikon | 275.260 | 301.050 | 273.827 | 301.900 | 322.252 | 363.970 | 268.500 | 292.019 |
| olympus | 273.358 | 284.429 | 223.529 | 275.111 | 311.085 | 329.047 | 223.439 | 264.699 |
| other | 221.194 | 224.960 | 180.410 | 215.527 | 278.948 | 270.454 | 175.361 | 218.094 |
| panasonic | 452.101 | 492.965 | 399.162 | 453.340 | 578.522 | 528.984 | 387.496 | 441.729 |
| pentax | 292.819 | 318.943 | 295.833 | 319.992 | 425.854 | 446.487 | 294.784 | 320.230 |
| samsung-phaseone | 790.251 | 902.076 | 761.964 | 921.630 | 810.385 | 918.511 | 726.961 | 891.873 |
| sony | 99.536 | 119.524 | 99.720 | 122.226 | 91.344 | 119.539 | 91.244 | 114.266 |

Every family aggregate is faster than the archive at both worker counts after the change. Before, Fujifilm, Other, and Panasonic lost at 16 workers.

## Per-file decode medians

Best-worker columns take the faster of 8 and 16. Ratio is after Rust / after archive. Rejections are the nine files where both sides return a typed error.

| Family | File | Status | Before best rust | After best rust | After best archive | After 8 rust/archive | After 16 rust/archive | Ratio |
| --- | --- | --- | ---: | ---: | ---: | --- | --- | ---: |
| canon | Canon PowerShot A610 CHDK | ok | 3.192 | 3.035 | 6.119 | 3.035/6.119 | 3.671/6.371 | 0.496 |
| canon | Canon PowerShot ELPH 180 | error | 0.001 | 0.000 | 0.007 | 0.000/0.007 | 0.001/0.007 | 0.062 |
| canon | Canon EOS 50D sRAW1 | ok | 43.454 | 42.167 | 46.675 | 43.523/49.787 | 42.167/46.675 | 0.903 |
| canon | Canon EOS 5D Mark III sRAW1 | ok | 56.537 | 54.130 | 58.149 | 56.258/62.699 | 54.130/58.149 | 0.931 |
| canon | Canon EOS 6D RAW | ok | 59.046 | 63.242 | 59.545 | 63.242/59.545 | 64.264/59.577 | 1.062 |
| canon | Canon EOS 6D sRAW2 | ok | 48.814 | 47.206 | 45.824 | 48.470/46.779 | 47.206/45.824 | 1.030 |
| canon | Canon EOS D30 | ok | 14.338 | 14.486 | 19.358 | 14.486/19.947 | 14.790/19.358 | 0.748 |
| canon | Canon PowerShot A640 CHDK | ok | 25.922 | 2.292 | 9.139 | 2.480/9.139 | 2.292/10.343 | 0.251 |
| canon | Canon PowerShot S2 IS DNG | ok | 0.986 | 0.933 | 4.227 | 0.933/5.449 | 1.031/4.227 | 0.221 |
| canon | Canon PowerShot SX220 HS | ok | 1.492 | 1.485 | 12.010 | 1.680/13.063 | 1.485/12.010 | 0.124 |
| dng | Adobe DNG Converter 5D Mark III | ok | 2.679 | 2.651 | 6.841 | 2.974/6.841 | 2.651/7.014 | 0.388 |
| dng | Apple iPhone 6s Plus | ok | 5.473 | 4.151 | 4.065 | 7.028/6.734 | 4.151/4.065 | 1.021 |
| dng | Canon PowerShot SX40 HS DNG | ok | 1.496 | 1.644 | 10.492 | 1.718/10.492 | 1.644/10.695 | 0.157 |
| dng | Leica M10-R | ok | 185.794 | 155.496 | 164.309 | 156.410/167.887 | 155.496/164.309 | 0.946 |
| dng | Leica SL2 | ok | 16.036 | 16.358 | 51.247 | 16.358/51.247 | 16.689/52.681 | 0.319 |
| dng | LG H815 | ok | 16.846 | 17.338 | 22.567 | 17.549/22.567 | 17.338/22.734 | 0.768 |
| dng | OnePlus One | ok | 2.163 | 1.772 | 10.869 | 1.776/10.869 | 1.772/11.060 | 0.163 |
| dng | Pentax K-r DNG | ok | 51.078 | 39.992 | 41.528 | 40.549/42.492 | 39.992/41.528 | 0.963 |
| dng | Ricoh GR | ok | 52.872 | 43.679 | 43.476 | 43.865/43.476 | 43.679/44.312 | 1.005 |
| dng | Samsung SM-G950U | ok | 3.800 | 3.549 | 21.130 | 3.580/21.130 | 3.549/21.158 | 0.168 |
| fujifilm | FinePix S2Pro | ok | 12.868 | 12.306 | 15.046 | 12.322/15.085 | 12.306/15.046 | 0.818 |
| fujifilm | FinePix S5000 | ok | 6.004 | 5.844 | 6.615 | 6.223/6.615 | 5.844/6.854 | 0.883 |
| fujifilm | FinePix X100 | ok | 1.492 | 1.592 | 13.058 | 1.625/13.058 | 1.592/13.484 | 0.122 |
| fujifilm | Fujifilm X-E5 | ok | 143.077 | 99.758 | 108.612 | 161.422/186.717 | 99.758/108.612 | 0.918 |
| fujifilm | Fujifilm X-S10 | error | 0.028 | 0.029 | 0.028 | 0.029/0.028 | 0.029/0.029 | 1.048 |
| fujifilm | Fujifilm X-T30 III compressed | error | 0.030 | 0.032 | 0.030 | 0.033/0.039 | 0.032/0.030 | 1.055 |
| fujifilm | Fujifilm X-T30 III uncompressed | ok | 3.347 | 3.104 | 7.289 | 3.140/7.495 | 3.104/7.289 | 0.426 |
| fujifilm | Fujifilm X-T4 | ok | 128.063 | 75.099 | 85.307 | 120.563/142.222 | 75.099/85.307 | 0.880 |
| fujifilm | Fujifilm X100T | ok | 1.871 | 2.078 | 4.719 | 2.090/4.719 | 2.078/5.308 | 0.440 |
| fujifilm | Fujifilm X30 | ok | 1.493 | 1.684 | 12.448 | 2.091/12.614 | 1.684/12.448 | 0.135 |
| nikon | Nikon 1 J2 | ok | 26.167 | 24.164 | 25.108 | 24.177/25.108 | 24.164/25.813 | 0.962 |
| nikon | Nikon Coolpix P7800 | ok | 1.615 | 1.841 | 10.675 | 1.841/11.049 | 1.850/10.675 | 0.172 |
| nikon | Nikon D100 | ok | 3.245 | 3.281 | 3.943 | 3.911/3.943 | 3.281/4.560 | 0.832 |
| nikon | Nikon D1X compressed | ok | 13.435 | 13.043 | 13.629 | 13.261/13.629 | 13.043/13.957 | 0.957 |
| nikon | Nikon D1X uncompressed | ok | 1.762 | 1.698 | 4.395 | 1.698/4.395 | 1.852/4.774 | 0.386 |
| nikon | Nikon D2X | ok | 4.222 | 3.977 | 10.621 | 3.977/10.621 | 4.039/10.737 | 0.374 |
| nikon | Nikon D4S | ok | 28.270 | 28.650 | 28.550 | 31.667/30.384 | 28.650/28.550 | 1.003 |
| nikon | Nikon D810 small | ok | 64.844 | 67.781 | 62.688 | 67.781/70.146 | 68.160/62.688 | 1.081 |
| nikon | Nikon Z fc 12-bit | ok | 60.015 | 59.017 | 60.411 | 59.242/60.411 | 59.017/60.865 | 0.977 |
| nikon | Nikon Z fc 14-bit | ok | 67.046 | 64.443 | 69.399 | 66.274/72.214 | 64.443/69.399 | 0.929 |
| olympus | Olympus C5060WZ | ok | 15.793 | 8.858 | 4.221 | 8.858/4.251 | 9.141/4.221 | 2.099 |
| olympus | Olympus E-10 | ok | 1.297 | 1.287 | 1.874 | 1.386/3.031 | 1.287/1.874 | 0.687 |
| olympus | Olympus E-M5 Mark II | ok | 35.219 | 35.248 | 45.422 | 35.248/46.837 | 35.849/45.422 | 0.776 |
| olympus | Olympus Stylus 1 | ok | 102.670 | 81.363 | 100.445 | 81.363/102.095 | 82.764/100.445 | 0.810 |
| olympus | OM System TG-7 | ok | 116.160 | 94.398 | 112.737 | 96.674/118.897 | 94.398/112.737 | 0.837 |
| other | Epson R-D1 | ok | 3.792 | 3.454 | 3.982 | 3.846/3.982 | 3.454/4.216 | 0.867 |
| other | Hasselblad H3D | ok | 179.436 | 143.814 | 137.030 | 148.073/137.734 | 143.814/137.030 | 1.050 |
| other | Kodak DCS760C | ok | 20.051 | 21.099 | 26.080 | 21.588/26.080 | 21.099/27.082 | 0.809 |
| other | Kodak EasyShare Z981 | ok | 2.333 | 1.579 | 11.602 | 1.579/11.783 | 1.761/11.602 | 0.136 |
| other | Kodak P712 | ok | 1.214 | 1.048 | 5.923 | 1.048/6.219 | 1.115/5.923 | 0.177 |
| other | Sinarback eVolution 75 | ok | 10.185 | 4.118 | 29.728 | 4.277/29.728 | 4.118/32.240 | 0.139 |
| panasonic | Leica D-LUX 4 | ok | 7.614 | 4.477 | 4.423 | 5.797/6.725 | 4.477/4.423 | 1.012 |
| panasonic | Leica D-LUX 5 16:9 | ok | 10.190 | 4.474 | 3.908 | 5.728/5.157 | 4.474/3.908 | 1.145 |
| panasonic | Leica D-LUX 5 1:1 | ok | 6.108 | 3.939 | 3.379 | 4.683/4.635 | 3.939/3.379 | 1.166 |
| panasonic | Leica D-LUX 5 4:3 | ok | 9.233 | 5.139 | 4.109 | 6.368/5.826 | 5.139/4.109 | 1.251 |
| panasonic | Leica V-Lux 4 | ok | 9.497 | 5.390 | 5.000 | 7.716/7.152 | 5.390/5.000 | 1.078 |
| panasonic | Panasonic DC-S1RM2 2.00 | ok | 114.048 | 115.419 | 131.985 | 118.253/131.985 | 115.419/133.420 | 0.874 |
| panasonic | Panasonic DC-S1RM2 2.71 | ok | 131.712 | 111.535 | 133.265 | 117.529/137.051 | 111.535/133.265 | 0.837 |
| panasonic | Panasonic DC-S5M2 12-bit | ok | 78.709 | 66.280 | 76.122 | 66.280/76.441 | 70.965/76.122 | 0.871 |
| panasonic | Panasonic DC-S5M2 14-bit | ok | 67.778 | 64.691 | 76.801 | 64.691/76.801 | 64.826/76.810 | 0.842 |
| panasonic | Panasonic DMC-LX7 | ok | 2.882 | 1.331 | 1.295 | 2.116/1.567 | 1.331/1.295 | 1.028 |
| pentax | Pentax 645D | ok | 178.952 | 181.812 | 189.426 | 182.855/190.540 | 181.812/189.426 | 0.960 |
| pentax | Pentax ist DL | ok | 1.121 | 0.922 | 4.983 | 0.922/5.792 | 1.054/4.983 | 0.185 |
| pentax | Pentax ist DS | ok | 0.979 | 0.994 | 5.138 | 0.994/5.138 | 1.020/5.441 | 0.193 |
| pentax | Pentax K-5 II s | ok | 44.474 | 45.223 | 45.954 | 45.223/45.954 | 46.285/48.488 | 0.984 |
| pentax | Pentax K-r PEF | ok | 38.715 | 36.869 | 37.936 | 37.058/38.582 | 36.869/37.936 | 0.972 |
| pentax | Pentax K10D | ok | 27.606 | 26.716 | 28.503 | 27.830/28.503 | 26.716/28.644 | 0.937 |
| pentax | Samsung GX-1L | ok | 0.972 | 0.950 | 5.312 | 0.950/5.484 | 1.028/5.312 | 0.179 |
| samsung-phaseone | Leaf Aptus 22 | error | 0.006 | 0.006 | 0.014 | 0.006/0.014 | 0.006/0.015 | 0.438 |
| samsung-phaseone | Leaf Credo 40 IIQ L | ok | 188.571 | 177.953 | 287.111 | 189.673/293.743 | 177.953/287.111 | 0.620 |
| samsung-phaseone | Leaf Credo 40 IIQ Sv2 | error | 0.007 | 0.007 | 0.020 | 0.007/0.021 | 0.007/0.020 | 0.345 |
| samsung-phaseone | Phase One IQ180 | error | 0.006 | 0.006 | 0.020 | 0.008/0.027 | 0.006/0.020 | 0.316 |
| samsung-phaseone | Phase One P20+ | ok | 78.024 | 80.992 | 109.832 | 87.044/114.735 | 80.992/109.832 | 0.737 |
| samsung-phaseone | Phase One P40+ | ok | 46.103 | 45.217 | 66.259 | 52.491/69.804 | 45.217/66.259 | 0.682 |
| samsung-phaseone | Samsung EX1 | ok | 1.331 | 1.676 | 3.028 | 1.676/3.028 | 1.927/3.061 | 0.553 |
| samsung-phaseone | Samsung NX1 | ok | 154.104 | 137.445 | 139.555 | 138.203/144.712 | 137.445/139.555 | 0.985 |
| samsung-phaseone | Samsung NX500 lossless | ok | 155.250 | 139.616 | 140.810 | 140.484/142.072 | 139.616/140.810 | 0.992 |
| samsung-phaseone | Samsung NX500 normal | ok | 165.317 | 143.791 | 145.189 | 152.371/153.475 | 143.791/145.189 | 0.990 |
| sony | Hasselblad Lunar | error | 0.014 | 0.014 | 0.026 | 0.014/0.026 | 0.014/0.029 | 0.526 |
| sony | Minolta DiMAGE 5 | ok | 0.676 | 0.691 | 2.938 | 0.691/3.044 | 0.764/2.938 | 0.235 |
| sony | Minolta Dynax 5D | ok | 1.072 | 0.932 | 5.206 | 0.932/6.347 | 0.948/5.206 | 0.179 |
| sony | Minolta Dynax 7D | ok | 0.863 | 0.968 | 4.859 | 0.968/5.862 | 1.007/4.859 | 0.199 |
| sony | Sony DSLR-A200 | ok | 62.588 | 66.434 | 75.895 | 69.737/76.341 | 66.434/75.895 | 0.875 |
| sony | Sony ILCE-7M5 | error | 0.023 | 0.022 | 0.048 | 0.024/0.052 | 0.022/0.048 | 0.460 |
| sony | Sony ILCE-7RM3 | ok | 4.977 | 4.838 | 11.567 | 4.876/12.083 | 4.838/11.567 | 0.418 |
| sony | Sony ILCE-7S | ok | 3.168 | 3.470 | 2.336 | 4.003/3.255 | 3.470/2.336 | 1.485 |
| sony | Sony ILME-FX2 | error | 0.023 | 0.023 | 0.037 | 0.024/0.040 | 0.023/0.037 | 0.630 |
| sony | Sony ZV-E10M2 | ok | 17.431 | 13.724 | 11.351 | 18.452/15.177 | 13.724/11.351 | 1.209 |

## Remaining decode misses

Sixteen successful files are still slower than the archive at their best worker count.

| File | After best rust / archive | Why it still misses |
| --- | --- | --- |
| Olympus C5060WZ | 8.858 / 4.221 (2.099×) | Serial MSB predictor. The archive keeps the inner loop in registers. The Rust loop still spills cache, fill, carries, and predictors. `target-cpu=native` did not close the gap. The codec is serial, so extra workers do not help. |
| Sony ILCE-7S | 3.470 / 2.336 (1.485×) | ARW1 is a serial column-major predictor. The archive 16-worker median is 2.336 ms against Rust 3.470 ms. A local bit-pump rewrite matched the unit test and then lost time on the real file, so it was reverted. |
| Leica D-LUX 5 4:3 | 5.139 / 4.109 (1.251×) | Panasonic V4. The family aggregate wins, but this file's 16-worker archive median is still faster. Packet decode is already row-parallel. Finer steal jobs slowed the 8-worker smoke and were reverted. |
| Sony ZV-E10M2 | 13.724 / 11.351 (1.209×) | LJPEG tiles. Parallelism is by tile row because tiles in one row share image rows. Decoding every tile into a temporary buffer and copying back made the 8-worker smoke 48 ms against 19 ms and was reverted. |
| Leica D-LUX 5 1:1 | 3.939 / 3.379 (1.166×) | Same V4 16-worker gap as the 4:3 file. |
| Leica D-LUX 5 16:9 | 4.474 / 3.908 (1.145×) | Same V4 16-worker gap. |
| Nikon D810 small | 67.781 / 62.688 (1.081×) | Compressed Nikon path. 8-worker Rust 67.781 beat archive 70.146; the best archive median is the 16-worker 62.688. |
| Leica V-Lux 4 | 5.390 / 5.000 (1.078×) | Same V4 16-worker gap. |
| Canon 6D RAW | 63.242 / 59.545 (1.062×) | CR2 LJPEG. Both worker counts trail the archive by about 4 ms. |
| Hasselblad H3D | 143.814 / 137.030 (1.050×) | Serial Msb32 Huffman rows. LUT and cached decode cut 179 ms to 144 ms; 7 ms remain. |
| Canon 6D sRAW2 | 47.206 / 45.824 (1.030×) | sRAW slice path. Gap is 1.4 ms. |
| Panasonic LX7 | 1.331 / 1.295 (1.028×) | Short V4 file. Gap is 0.036 ms. |
| Apple iPhone 6s Plus | 4.151 / 4.065 (1.021×) | Tiled LJPEG. Gap is 0.086 ms. |
| Leica D-LUX 4 | 4.477 / 4.423 (1.012×) | V4. Gap is 0.054 ms. |
| Ricoh GR | 43.679 / 43.476 (1.005×) | Tiled LJPEG. Gap is 0.203 ms. |
| Nikon D4S | 28.650 / 28.550 (1.003×) | Compressed Nikon. Gap is 0.100 ms. |

The 1.00–1.03 misses are within the run-to-run spread seen while League clients occupied the machine. They are still reported as misses under the best-worker rule.

## Demosaic speed

Signed 2048×1536 synthetic CFA, median of 11 after 3 warmups. Darktable is the shipped 5.6.2 wrapper at 32 OpenMP threads, OpenCL off. Native CPU used `LX_THREADS=32`. GPU numbers are resident Vulkan timestamps on the RTX 4090. Times below are one paired round after the 32-worker change; later rounds moved by several milliseconds under machine load.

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

Native GPU AMaZE single/dual/mask and every LMMSE refinement beat darktable 32-thread CPU. Native LMMSE CPU also beats that reference. Native AMaZE CPU is faster than the earlier 8-worker darktable figures 71 / 143 / 95 ms, and remains behind the remeasured 32-thread darktable CPU. The remaining AMaZE CPU gap is the scalar Rust tile kernel against the shipped GCC worker. `-C target-cpu=native` kept the same digests and did not close the gap.

## CR3 and loader

Native R6 Mark III C-RAW unpack, median of 5 after one warmup, 8 workers: **63.049 ms**. The file SHA-256 `7e1a5d84297a52853b0bbe5a5c03a5d4f5b93e00b7020271523240f9cabfe50e` matched after the run. P4-91 recorded archive 42.61 ms and Rust 81.34 ms. The current native time is still behind that archived oracle figure. The archive was not rebuilt in this run, for the same LibRaw oracle blocker.

P4-92 loader overhead was 10.908 s native vs 9.469 s shipped at 8 workers, with decoder work 7.450 s of the native total. Family decode aggregates now beat the archive, which is the decoder share of that gap. The P4-92 paired loader harness was not restaged under `D:\Dev-temp\luminexis\P7-10`, so a new whole-loader wall time is not reported.

## Remaining items

- **Sixteen RawSpeed files still miss the best-worker gate.** Olympus C5060WZ needs a register-tight serial predictor. ILCE-7S needs a faster serial ARW1 pump. ZV-E10M2 needs tile parallelism that writes disjoint image rectangles without a full-frame copy. Remaining V4 files need better 16-worker scaling than row batches. The 1.00–1.08 misses need a quieter machine or a tighter inner loop.
- **AMaZE CPU at 32 workers.** Native 38.029 / 92.461 / 64.632 ms remains behind darktable 32-thread 32.053 / 85.220 / 44.265 ms. The 32-thread partition is in place. Closing the rest needs a faster tile kernel that keeps the shipped GCC arithmetic. `target-cpu=native` did not close it.
- **CR3 C-RAW unpack.** Native 8-worker median 63.049 ms remains behind the P4-91 archive figure 42.61 ms. A fresh archive remasure needs the LibRaw oracle that is absent from the allowed trees.
- **LibRaw 112 and a fresh CR3 archive timing.** Blocked: the shipped `libraw.a` and `raw-dump.exe` are not in the allowed trees, and this run may not touch `C:\Dev\LUMINEXIS`.
- **Loader wall time.** Blocked: the P4-92 loader harness is not staged under `D:\Dev-temp\luminexis\P7-10`. Decoder family aggregates are now ahead of the archive.

No Windows-only dependency was added. The worker pools use `std::thread`. A macOS build can keep the same pools.

## Scratch

Deleted `target-native`, `asm-rust`, `parity-corpus`, `parity-smoke`, task `tmp`, `target/debug`, native 2048 dumps, and the temporary dump crate. Final `D:\Dev-temp\luminexis\P7-10\target` size: **1.21 GB**. Task directory total: **1.79 GB**.

## Proposed STATUS row

| RAW decoding and demosaic throughput | RawSpeed decode matches the shipped archive on 88/88 files at 1 and 8 workers. Family aggregates beat the archive at 8 and 16 workers. AMaZE and LMMSE match darktable 5.6.2 at 32 OpenMP threads. Native GPU AMaZE and LMMSE, and native LMMSE CPU, beat that 32-thread CPU reference on the 2048×1536 mosaic. | 16 of 79 successful files still miss the per-file best-worker gate, led by Olympus C5060WZ. Native AMaZE CPU remains behind darktable at 32 threads. CR3 C-RAW unpack remains behind. LibRaw 112 was not re-run in this pass. | See [P7-10](tasks/P7-10-result.md) |

## Proposed README text

RAW decoding stays on the CPU, with multithreaded unpack and SIMD where the format allows it. The native RawSpeed path matches the shipped archive on the 88-file corpus at one and eight workers. Family decode totals are faster than that archive at eight and sixteen workers. AMaZE, AMaZE dual, and LMMSE follow darktable 5.6.2 at 32 OpenMP threads, and they keep GPU twins. On the RTX 4090, those GPU twins beat darktable's 32-thread CPU timings on the 2048×1536 synthetic mosaic. Native LMMSE CPU also beats that reference. Native AMaZE CPU and a few camera files still trail.
