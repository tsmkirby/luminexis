# P4-87 Sony ARW/SRF/SR2 and Minolta MRW

## Done

- The DSLR-A200 and ILCE-7S now match every pixel. The vendored decoder installs a curve before unpacking, and only the 8-bit ARW2 path reads it while writing pixels. Removed the post-decode curve pass, which altered ARW1 samples and applied the curve again to ARW2. The uncorrected path retains the nondithered table for later use.
- Restored the vendored Sony compression dispatch and strip and tile validation, including tiled JPEG files without strip byte counts. ARW2 divides scanlines among workers. The lossless-JPEG path divides tile rows among workers and uses the existing JPEG codec in each worker. Both use the requested `OMP_NUM_THREADS` when there is enough independent work.
- Added the DSLR-A100 transitional white-balance parser. The encrypted Sony maker note uses the TIFF entry's original base and byte order, reads the stored key in little-endian order, and preserves the vendor's metadata assignment order. Confirmed the separate SRF pixel path and SR2 big-endian pixel path. The SR2 fixture has an encrypted maker note and a big-endian, uncompressed pixel strip.
- Reviewed MRW against `MrwDecoder.cpp` and aligned PRD block consumption and the presence-based white-balance hint. The DiMAGE 5 covers unpacked 16-bit MRW. Both Dynax files cover packed 12-bit MRW.
- All ten `bench/work/rawcorpus` fixtures matched the vendored archive at one and eight workers. The seven successful images matched byte-for-byte across every serialized field and all uncropped pixel samples. The Hasselblad Lunar matched the `dispatch/RawDecoder` rejection. ILCE-7M5 and ILME-FX2 matched `decode_raw/RawDecoder` for unsupported compression 32766 and unsupported JPEG photometric interpretation 6, respectively. Both implementations' outputs were individually invariant across worker counts. All ten input SHA-256 hashes matched the manifest before and after decoding.
- Sixteen synthetic cases matched at one and eight workers. They cover ARW1 with signed differences, dithered 8-bit ARW2 with secondary-Make disambiguation, packed 12-bit ARW2, tiled lossless JPEG at 8/12/14 bits with crop, transitional A100 with MRI white balance, SRF encrypted pixels, and SR2 MSB-first pixels with encrypted white balance and levels. The gate also checks typed rejection of unsupported packed 14-bit ARW2, missing curve, multiple strips, conflicting ARW2 extrema, overlapping JPEG tiles and a partial JPEG edge tile.
- `cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets` passed 29 tests with `CARGO_BUILD_JOBS=4`. Formatting checks passed for all touched Rust files. The existing Sony and MRW registrations are on the same register line.

## Measured

Release timings use the vendored `librawspeed.a` and the release Rust library. The probes load input and camera XML once and run a warm-up before the measured batch. Timed work includes dispatch, support checks, pixel decode, metadata, and cleanup. CPU is summed process user and kernel time from Windows `GetProcessTimes`, measured from the post-warm-up handshake through process exit. Elapsed time is measured with a monotonic clock inside each probe. Each result is a batch mean over 15 successful decodes or 2,000 rejections. File I/O, process start-up, warm-up, dump serialization and comparison are outside the batch.

Each tuple is **archive CPU, Rust CPU, archive elapsed, Rust elapsed** in milliseconds per file.

- Hasselblad Lunar ? 1 worker (0.039, 0.016, 0.037, 0.012), 8 workers (0.039, 0.000, 0.036, 0.011).
- Minolta DiMAGE 5 ? 1 worker (4.167, 20.833, 3.806, 20.229), 8 workers (5.208, 17.708, 4.477, 17.968).
- Minolta Dynax 5D ? 1 worker (8.333, 29.167, 8.078, 28.626), 8 workers (8.333, 34.375, 7.576, 33.793).
- Minolta Dynax 7D ? 1 worker (15.625, 33.333, 19.255, 48.004), 8 workers (9.375, 31.250, 9.753, 31.306).
- Sony DSLR-A200 ? 1 worker (112.500, 204.167, 118.636, 223.500), 8 workers (110.417, 210.417, 115.136, 217.190).
- Sony ILCE-7M5 ? 1 worker (0.047, 0.023, 0.046, 0.020), 8 workers (0.047, 0.016, 0.043, 0.015).
- Sony ILCE-7RM3 ? 1 worker (18.750, 63.542, 19.122, 69.396), 8 workers (19.792, 73.958, 19.090, 76.732).
- Sony ILCE-7S ? 1 worker (22.917, 51.042, 22.700, 52.889), 8 workers (27.083, 67.708, 4.591, 13.356).
- Sony ILME-FX2 ? 1 worker (0.047, 0.023, 0.055, 0.019), 8 workers (0.047, 0.016, 0.050, 0.019).
- Sony ZV-E10M2 ? 1 worker (134.375, 483.333, 137.914, 503.788), 8 workers (143.750, 525.000, 24.153, 167.993).

The zero CPU reading for the Lunar rejection batch is below the reported counter resolution. Rust used more CPU than the archive on the seven decoding cases. At eight workers, Rust elapsed time fell from 52.9 to 13.4 ms for the ILCE-7S and from 503.8 to 168.0 ms for the ZV-E10M2. The same archive runs took 4.6 and 24.2 ms, respectively.

The gate uses the existing `target/p485/archive_dump.exe`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:PATH = "$(Resolve-Path luminexis/runtime/darktable/bin);C:/msys64/ucrt64/bin;$env:PATH"
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image --example sony_timing
& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/oracle/sony_gate.py
```

Build the timing probe in a separate PowerShell process so the GCC temporary directory overrides apply only to that command.

```powershell
$sonyTemp = (New-Item -ItemType Directory -Force ports/lx-rawspeed/target/p485/sony-tmp).FullName
$env:TMP = $sonyTemp
$env:TEMP = $sonyTemp
$env:TMPDIR = $sonyTemp
$env:PATH = "C:/msys64/ucrt64/bin;$env:PATH"
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$source = "$dt/src/src/external/rawspeed/src"
$archive = "$dt/build/lib/darktable/rawspeed"
& C:/msys64/ucrt64/bin/g++.exe -std=c++20 -O3 -DNDEBUG -fopenmp "-I$source/librawspeed" "-I$source/external" "-I$archive/src" ports/lx-rawspeed/oracle/sony_timing.cpp "$archive/librawspeed.a" -lpugixml -ljpeg -lz -o ports/lx-rawspeed/target/p485/sony_timing.exe
```

Then run `& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/oracle/sony_gate.py --benchmark` with the gate environment above.

## Open

- No open parity blockers for the requested gate. The available legacy A100, SRF and SR2 coverage is synthetic.
