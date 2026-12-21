# P4-89 Pentax PEF

## Source trace

References are relative to the vendored RawSpeed `src/librawspeed` directory.

- `decoders/PefDecoder.cpp:47–119` selects four exact makes and the first IFD containing StripOffsets. Compression 1 and 32773 both use the common MSB strip unpacker. `decoders/RawDecoder.cpp:56–144` accepts 12- and 14-bit TIFF tags, derives actual sample width from each strip's byte count, and takes the initial white point from the TIFF tag. Compression 65535 uses a single strip, sets non-CFA only for photometric value 34892, and reads an optional undefined Huffman entry from recursive tag 0x0220.
- `decompressors/PentaxDecompressor.cpp:45–154` builds a canonical code from the fixed 13-symbol legacy table or from 12–15 maker-note symbols. The modern lengths are 1–12 bits. The values are symbol indices sorted by the shifted code word, with ties favoring the last index. Endianness comes from the TIFF entry. Table construction precedes image validation and allocation.
- `decompressors/PentaxDecompressor.cpp:157–181` decodes signed MSB differences. Alternate columns have separate predictors. The first two rows start at zero, and later rows seed from the first pair two rows back. Only values within the unsigned 16-bit range are stored. This scan is serial and compressed decoding has no nonfatal partial-row recovery.
- `decoders/PefDecoder.h` declares decoder version 3. `PefDecoder.cpp:121–156` initializes RGGB, reads optional ISO, applies camera metadata, then overrides separate black levels and white balance from four-value tags 0x0200 and 0x0201. White balance uses tag indices 0, 1 and 3 and sets the fourth coefficient to zero. Camera XML covers the PEF-specific aliases, CFA and sensor overrides, crop, strict support and decoder-version checks. DNG records retain the earlier DNG dispatch. The Pentax source has no conditional codec branches in this build.

## Done

- Registered PEF through the existing TIFF decoder interface. Ported both Huffman table setups, two-row and odd/even prediction, metadata overrides and all four make strings. Reused the shared strip decoder, prefix decoder, MSB stream and RawImage state.
- The seven CC0 corpus inputs all decoded successfully and matched every serialized RawImage field and pixel bit in the vendored archive at 1 and 8 workers. All four dumps per input had identical SHA-256 values. Inputs were verified against their manifest checksums before and after comparison and timing. The manifest hash also stayed unchanged.
- The K10D and K-r use 12-bit compressed data with 13-symbol AOC maker-note tables. The K-5 II s and 645D use 14-bit compressed data with 15-symbol AOC tables. The *ist DL, *ist DS and Samsung GX-1L use a single uncompressed strip with TIFF compression 32773 and a 12-bit depth tag.
- 63 synthetic PEF cases matched at both worker counts, including the full pixel payload for successful decodes, independently expected metadata, and failure stage and class for rejections. The fixtures cover the legacy table, all four modern table sizes, a 12-bit prefix, equal shifted code words, AOC and PENTAX maker notes, both byte orders, both uncompressed compression tags, all 16 actual MSB widths, mixed strip widths, a partial final strip, unsigned sample bounds, non-CFA, make aliases, strict camera support, metadata overrides and malformed inputs. Compressed corruption cases fail before serialization. No native output with unwritten pixels was used as a reference.
- Offline `cargo test --all-targets` passed all 40 crate tests with `CARGO_BUILD_JOBS=4`.
- `rustfmt --check` passed for the family modules. Crate-wide Clippy with `-D warnings` reports existing diagnostics in Panasonic, Fujifilm, Canon and Sony modules, with none in the Pentax files.

## Measured

Process CPU milliseconds per decode, archive / Rust. The existing Sony timing drivers are format-independent and were built against the vendored archive and release Rust crate. Each mean uses 15 iterations after one warm-up. Windows `GetProcessTimes` measures user plus kernel CPU time after the readiness handshake. The loop includes dispatch, support checks, raw decode, metadata and cleanup. Process startup, file and XML I/O, warm-up and dump serialization are outside the timed batch.

- Pentax 645D, 1 worker 207.3 / 468.8 ms, 8 workers 195.8 / 446.9 ms.
- Pentax K-5 II s, 1 worker 46.9 / 138.5 ms, 8 workers 52.1 / 155.2 ms.
- Pentax K-r, 1 worker 45.8 / 136.5 ms, 8 workers 45.8 / 121.9 ms.
- Pentax K10D, 1 worker 28.1 / 88.5 ms, 8 workers 28.1 / 83.3 ms.
- Pentax *ist DL, 1 worker 5.2 / 27.1 ms, 8 workers 7.3 / 31.3 ms.
- Pentax *ist DS, 1 worker 6.3 / 29.2 ms, 8 workers 6.3 / 29.2 ms.
- Samsung GX-1L, 1 worker 6.3 / 31.3 ms, 8 workers 6.3 / 29.2 ms.

Both PEF pixel paths are serial. Rust used 2.3–5.2 times the archive CPU time across these measurements. Raw CPU and elapsed readings are in `target/p485/pef-timing/cpu.csv` under the crate.

Run the gate from the repository root with the existing `target/p485/archive_dump.exe`. The helper sets `LX_THREADS`, so set `OMP_NUM_THREADS` explicitly for the archive and Rust.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:PATH = "$(Resolve-Path luminexis/runtime/darktable/bin);C:/msys64/ucrt64/bin;$env:PATH"
cargo build --offline --release --manifest-path ports/lx-rawspeed/Cargo.toml --example compare_image --example sony_timing
foreach ($workers in '1', '8') {
    $env:OMP_NUM_THREADS = $workers
    & ports/lx-rawspeed/oracle/compare_family.ps1 -Folder bench/work/rawcorpus -Workers $workers
}
& C:/msys64/ucrt64/bin/python.exe ports/lx-rawspeed/src/decoders/pef/oracle_tests.py
```

For timing, compile `oracle/sony_timing.cpp` using the [Sony task's archive command](P4-87-sony-result.md#measured) and place the executable at `target/p485/pef-timing/sony_timing.exe`. Import `benchmark` from `oracle/sony_gate.py` and call it for each manifest file with that timing directory, the release `compare_image.exe` path, and `rejected=False`. Its Rust driver is `sony_timing.exe` alongside the comparator.

## Open

- No shared-core parity gap was observed in the corpus or synthetic gate. The fixed legacy table and Ricoh make are verified by synthetic fixtures.
