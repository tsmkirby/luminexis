# P4-90 Part 5 RawSpeed performance

Part 5 brings all three targeted families ahead of the shipped darktable 5.6.2 archive at 8 and 16 workers. Across 26 successful files from those families, Rust ran at **1.085× at 8 workers** and **1.113× at 16 workers**. The 88-file corpus matched the archive at 1, 8, and 16 workers.

## Decoder changes

- **Nikon.** Select the dithered or uncorrected row loop before decoding samples. The dithered path uses a fixed table of packed base and delta values. Paired predictors stay local to the row, and the two first samples still seed the row two lines below. The bit position, lossy table switch, and random update sequence are preserved.
- **Pentax.** Use the archive's 11-bit, 8 KiB table in place of the 14-bit, 64 KiB table. Retain both predictor range checks, the first-pair row seeds, and the portable path alongside the BMI2 loop. The sign of a separately coded residual comes from the cache's high bit.
- **Canon.** Specialize the JPEG scan for its validated MCU layouts, including 4:2:2 and 4:2:0. Fixed component positions remove the component-index check and table-selection loop. The BMI2 and portable loops preserve byte stuffing, slice traversal, and the first luma as the next frame row's predictor. The RGB pass carries forward neighboring chroma and converts each MCU's luma with its interpolated chroma using the selected camera formula.
- **Output storage.** The three scans and the Canon RGB pass initialize samples as they write the output. They validate the extent before writing, clear row padding, and publish the buffer only after success. This removes the separate whole-image zeroing pass. Pixel buffers retained by callers still have their own allocations. The Canon RGB pass reads the packed image while producing its separate RGB image.

## Instruction trace

The source archive is `C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a`, SHA-256 `f6d06063c0dc7a8716148b4aef00716a9f844e07da3e0272fb91b8362a369170`. MSYS2 `ar x` extracted `NikonDecompressor.cpp.obj`, `PentaxDecompressor.cpp.obj`, `Cr2LJpegDecoder.cpp.obj`, and `Cr2Decompressor.cpp.obj`. MSYS2 `objdump -Cd --no-show-raw-insn` disassembled those members. The Canon scan is `Cr2Decompressor::decompressN_X_Y<3,2,1>` for the EOS 6D sRAW2 file. The Rust traces use the release `.rlib` COFF text sections. Disassembling the selected sections as raw x86-64 bytes avoids overlapping COFF labels that can interrupt a linear decode.

| Resolved lookup with bits already in cache | Archive instructions/sample | Entry Rust instructions/sample | Final Rust instructions/sample |
| --- | ---: | ---: | ---: |
| Nikon lossless with dither, interior positive predictors | 55 | 74 | 38 |
| Pentax, interior valid pairs on BMI2 | 24 | 24 | 22 |
| Canon 4:2:2 scan | 27 | 36 | 19 |

Counts follow a resolved sample through prediction, store, and loop control. The Nikon and Pentax Rust counts divide an unrolled pair by two. Nikon's entry count includes 13 caller instructions and 135 executed instructions in the per-pair callee, including its prologue and return. The archive and entry Rust Canon counts use an interior component. The final Canon count divides the complete four-sample MCU path by four. Refills, misses, row starts, and error paths are outside these counts.

- **Nikon.** The archive path spans `0x15e–0x166`, `0x1a7–0x1db`, `0x103–0x142`, and `0x2d0–0x31a`. Final Rust enters the pair at `0x2f6`, reads the 11-bit LUT at `0x340` and `0x437`, and updates dither state at `0x3ef` and `0x2e1`. The per-pair call and the per-sample optional LUT and dither checks are gone. Each lane still needs the LUT load, clamp, and two dither multiplies.
- **Pentax.** The archive path spans `0x154–0x158`, `0x188–0x1b1`, and `0x129–0x14e`. Final Rust enters the pair at `0x3c0`, loads from the 11-bit table at `0x418` and `0x4e1`, and branches on sample range at `0x480` and `0x549`. The inner refill now loads and byte-swaps a word directly. Long residuals still need `shlx` and `shrx` plus sign extension. The cache is still spilled to the stack across paths that can enter the fallback.
- **Canon.** The archive interior path spans `0x5e9–0x613` and `0x669–0x6ac`. Final Rust enters the interior MCU at `0x7e7`, with LUT reads at `0x85e`, `0x935`, `0xa95`, and `0xbb7`. Predictor updates stay in registers. The two chroma table pointers and the bit cache still have stack traffic. The ordinary JPEG refill uses a 32-bit load and a byte-wide test for `0xff`. Stuffing, marker processing, and the input tail go through their validated paths.

## In-memory speed

The i9-13900K runs the archive, entry Part 4 Rust, and final Rust in rotated order. Each invocation decodes the same input bytes three times, discards the first timing, and takes the median of the two warm timings. Each file has two rounds. Family times sum the per-file medians for successful decodes. Speed is archive time divided by final Rust time.

| Family | Decodes | Archive 8 (ms) | Part 4 8 (ms) | Part 5 8 (ms) | Speed 8 | Archive 16 (ms) | Part 4 16 (ms) | Part 5 16 (ms) | Speed 16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Nikon | 10 | 308.46 | 353.63 | 274.91 | 1.122× | 350.84 | 384.23 | 297.86 | 1.178× |
| Pentax | 7 | 345.59 | 433.76 | 325.32 | 1.062× | 382.10 | 488.89 | 345.13 | 1.107× |
| Canon | 9 | 285.96 | 298.02 | 266.21 | 1.074× | 302.97 | 319.21 | 287.82 | 1.053× |
| **Total** | **26** | **940.01** | **1085.40** | **866.44** | **1.085×** | **1035.91** | **1192.33** | **930.81** | **1.113×** |

| Target photo | Archive 8 (ms) | Part 4 8 (ms) | Part 5 8 (ms) | Archive 16 (ms) | Part 4 16 (ms) | Part 5 16 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Nikon Z fc 14-bit lossless NEF | 77.67 | 103.39 | 67.94 | 81.09 | 108.68 | 72.68 |
| Pentax 645D 14-bit compressed PEF | 208.56 | 256.60 | 204.89 | 216.80 | 258.79 | 201.85 |
| Canon EOS 6D sRAW2 CR2 | 44.95 | 55.45 | 47.33 | 56.42 | 69.53 | 55.44 |

A separate eight-worker run of the three target files used three rotated rounds and three warm decodes per invocation. Archive, Part 4, and Part 5 medians were **98.28, 134.51, and 79.63 ms** for the Z fc, **222.89, 275.30, and 213.76 ms** for the 645D, and **56.56, 67.66, and 56.38 ms** for the EOS 6D sRAW2. The Canon file straddled parity across the two eight-worker runs.

## Verification

- **264/264 archive comparisons** passed. At each of 1, 8, and 16 workers, 79 images matched bit for bit with matching metadata, and nine inputs matched typed rejections. All **88 Rust dump triplets** had identical SHA-256 hashes.
- **54 debug tests and 54 release tests** passed. Rust formatting checks passed on the edited files.
- At 1 and 8 workers, the synthetic gates passed **152 DNG comparisons over 76 fixtures, 86 Olympus cases, 63 Pentax cases, 64 Panasonic cases, and 16 Sony cases**. The first DNG attempt stopped when the archive process failed without stderr on `vc5-gbrg.dng` at eight workers. The full rerun and the final build's full run passed.
- Corpus and timing scripts hashed each source photo before and after use. They used the shipped archive dump executable and the same camera XML as the Rust decoder.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
$p = 'ports/lx-rawspeed'
$w = "$p/target/p490"
$b = "$w/part5-final-build"
$python = 'C:/msys64/ucrt64/bin/python.exe'

cargo test --offline --all-targets --manifest-path "$p/Cargo.toml" --target-dir $b
cargo test --offline --release --manifest-path "$p/Cargo.toml" --target-dir $b
cargo build --offline --release --examples --manifest-path "$p/Cargo.toml" --target-dir $b
& $python -B "$w/part5-gate.py" part5-final-build
Copy-Item "$b/release/examples/compare_image.exe" "$p/target/release/examples/compare_image.exe"
& $python -B "$w/part5-synthetics.py"
& $python -B "$w/part5-bench.py" --final
& $python -B "$w/part5-focus.py" "$b/release/examples/compare_image.exe"
$archive = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/rawspeed/librawspeed.a'
Push-Location "$w/part5-asm"
& C:/msys64/ucrt64/bin/ar.exe x $archive NikonDecompressor.cpp.obj PentaxDecompressor.cpp.obj Cr2LJpegDecoder.cpp.obj Cr2Decompressor.cpp.obj
foreach ($codec in 'NikonDecompressor', 'PentaxDecompressor', 'Cr2LJpegDecoder', 'Cr2Decompressor') {
    & C:/msys64/ucrt64/bin/objdump.exe -Cd --no-show-raw-insn "$codec.cpp.obj" | Set-Content "$codec.cpp.asm"
}
Pop-Location
& $python -B "$w/part5-asm/raw-text.py"
& $python -B "$w/part5-asm/counts.py"
```

`part5-synthetics.py` runs `oracle/compare_dng.py synthetic`, the Olympus, Pentax, and Panasonic fixture drivers, and the shared Sony fixture driver from Part 2. The corpus driver checks archive output and then compares the Rust dumps across worker counts. The timing driver uses `oracle/benchmark_stages.py`. Logs, raw timings, and disassembly are under `ports/lx-rawspeed/target/p490/`.

## Remaining performance work

- **Canon EOS 6D sRAW2.** The family sweep was 2.38 ms behind at eight workers, with parity in the separate run. In the four-sample scan the bit-cache word still spills at `0x867`, `0x93e`, `0xa9e`, and `0xbc0`, and each chroma LUT pointer reloads from the stack at `0xa8d` and `0xbaf`. Refill and unresolved-symbol paths also share this stack-backed cache. The aggregate timing does not isolate how much of the residual file-level variation comes from the scan or the RGB pass.
- **Pentax K-5 II s.** The 16-worker sweep left a 2.23 ms gap on this file. The 11-bit loop still uses two dependent shifts plus sign extension for unresolved payloads at `0x441–0x474`, followed by the required predictor range check. The 645D was ahead at both worker counts.
- **Nikon D810 small RAW and Canon PowerShot A640 CHDK.** These files use separate paths from the targeted entropy loops. The D810's `decode_snef` performs floating-point chroma interpolation and three dither lookups per RGB pixel. It was 3.61 ms behind at eight workers and 3.33 ms behind at 16. The A640 routes to the generic 10-bit MSB16 unpacker, which reads a sample at a time. It was 16.87 ms and 19.49 ms behind. Closing those gaps would require changes and measurements in those separate decoders.

## Proposed STATUS row

| RAW decoding with RawSpeed | 264/264 archive comparisons at 1, 8, and 16 workers. All 88 Rust dump sets are identical across worker counts. | n/a | Nikon, Pentax, and Canon in-memory decoding runs at 1.085× and 1.113× darktable 5.6.2 across 26 decoded files at 8 and 16 workers. [Timings and verification](tasks/P4-90-result.md) |

## Proposed README text

- `lx-rawspeed` decodes RAW files natively with a shared camera database and optimized Nikon, Pentax, and Canon entropy decoders. The 88-file RAW corpus matches darktable 5.6.2 at 1, 8, and 16 workers. [Decoder timings and verification](docs/tasks/P4-90-result.md)
