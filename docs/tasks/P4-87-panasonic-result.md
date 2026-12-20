# P4-87 Panasonic and Leica RawSpeed result

## Done

- Ported Panasonic and Leica RW2, RWL and legacy RAW through the existing Family::Rw2 registration. The changes are family-local.
- Matched legacy left-aligned little-endian and 12-bit control-byte reads, V4 contiguous and rotated sections with zero-pixel tracking, V5 12- and 14-bit packets, V6 12- and 14-bit predictor blocks, V7 14-bit blocks, and V8 tagged entropy tiles. V8 uses the archive's first matching code for overlapping prefixes, short-word bit ordering, saturating predictions, and row-pair predictor reset. Both green predictors take G2, as shown by the synthetic unequal-seed case.
- Matched camera support lookup, CFA and crop phase, aspect-mode lookup, database and vendor crop, ISO, black levels with the legacy/V4 offset, private white balance with legacy fallback, and camera identifiers and hints.
- The earlier DC-S5M2 message about a missing bad-pixel map came from comparing a successful archive dump with a Rust V8 error dump. Both DC-S5M2 images now decode and contain the same empty map as the archive. The shared core needed no change.
- All ten rawcorpus files passed the strict comparator at one and eight workers. The six Leica and DMC-LX7 images are V4. Both DC-S1RM2 images and both DC-S5M2 images are V8 with 14 in the TIFF depth tag, including the file labeled 12-bit. All ten original SHA-256 hashes matched the manifest. V4â€“V7 distribute output rows among Rust workers. V8 distributes disjoint tiles and uses two workers for these corpus images when eight are requested.
- The 64-case family synthetic suite exercises both legacy encodings, the V4 section boundary and partial final block, V5 split packets at both depths, V6 predictor blocks at both depths, V7 padding, and V8 individual, horizontal, vertical and grid layouts including representative 12-, 14- and 16-bit tiles and all accepted TIFF depth tags from 0 to 16. It checks typed failures for camera and mode lookup, missing CFA or crop information, invalid depth, version, truncation, strip tables, tile geometry, unsupported gamma or shift and malformed code tables. For native V8 warnings it checks complete headers, warning text and every sample the native decoder wrote. See the open item for native output after a warning.

The implementation follows vendored Rw2Decoder.cpp for TIFF and metadata, PanasonicV4Decompressor.cpp through PanasonicV7Decompressor.cpp for packet ordering and reconstruction, and PanasonicV8Decompressor.cpp for tiles, entropy and prediction. Native validation used the existing p485 archive tool with strict camera checking. Reproduce the family synthetics from the repository root after building the release compare_image example.

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image
& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/src/decoders/pana_oracle_tests.py
```

## Measured

Each pair below gives archive / Rust process CPU milliseconds per raw decode. Windows GetProcessTimes measured user plus kernel time around decode_raw, including image allocation, worker execution and bad-pixel interpolation. Each mean uses 24 decodes following one warm-up. File loading, camera database loading, dispatch, support checks, metadata decoding, dump I/O and process startup were outside the timed interval. Timing drivers and raw results are under ignored ports/lx-rawspeed/target/p485/pana.

- Leica D-LUX 4 3:2 took 37.1 / 58.6 ms with one worker and 62.5 / 83.3 ms with eight workers requested.
- Leica D-LUX 5 16:9 took 30.6 / 65.1 ms with one worker and 41.0 / 72.3 ms with eight workers requested.
- Leica D-LUX 5 1:1 took 25.4 / 41.7 ms with one worker and 30.6 / 67.1 ms with eight workers requested.
- Leica D-LUX 5 4:3 took 32.6 / 53.4 ms with one worker and 62.5 / 91.8 ms with eight workers requested.
- Leica V-Lux 4 4:3 took 33.2 / 80.1 ms with one worker and 42.3 / 90.5 ms with eight workers requested.
- Panasonic DC-S1RM2 firmware 2.00 took 384.1 / 451.2 ms with one worker and 371.1 / 438.2 ms with eight workers requested.
- Panasonic DC-S1RM2 firmware 2.71 took 389.3 / 455.7 ms with one worker and 382.8 / 457.0 ms with eight workers requested.
- Panasonic DC-S5M2 file labeled 12-bit took 213.5 / 255.9 ms with one worker and 205.7 / 238.9 ms with eight workers requested.
- Panasonic DC-S5M2 file labeled 14-bit took 209.6 / 233.7 ms with one worker and 210.9 / 240.2 ms with eight workers requested.
- Panasonic DMC-LX7 16:9 took 6.5 / 15.6 ms with one worker and 11.7 / 29.3 ms with eight workers requested.

## Open

- When V8 reports an entropy warning during a tile, the native archive keeps the image and leaves the rest of that tile unwritten. The returned byte payload changed across runs for the same synthetic invalid code. Rust preserves the warning and decoded samples and leaves unwritten samples at zero. The synthetic suite verifies the full warning headers independently of those native heap bytes. There is no stable pixel reference for the unwritten region.
