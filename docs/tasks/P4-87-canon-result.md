# P4-87 Canon result

## Done

- Ported Canon CR2 and Kodak DCS520C/DCS560C dispatch, legacy TIFF offsets and height correction, GrayResponseCurve, and the fourth-IFD path. The Canon lossless JPEG scan uses the shared marker parser and places samples in vertical strips. Predictor resets follow JPEG frame rows, including resets inside a strip.
- Wired 4:2:0 mRAW and 4:2:2 sRAW to the shared RGB interpolator. The Canon decoder selects the EOS 40D, matrix, or EOS 5D Mark III conversion and applies camera hints, hue, WB inversion, and EXIF level scaling. Metadata handles Canon ColorData formats 1–8, PowerShot G9 and legacy WB, and the extended ISO field.
- Kept the three CRW Huffman pairs and matched row resets, block carry, optional low bits, and the 2672-wide adjustment. Ported CIFF camera lookup and D30, G-series, CYGM, and EOS WB paths. Missing RAWDATA matches the native decode-raw CiffParser rejection. The two explicit recoverable WB warnings include the vendored source location because the archive serializes it in image metadata.
- The five native Canon corpus images match every dump field and all uncropped pixel bytes. EOS 50D mRAW, EOS 5D Mark III mRAW, EOS 6D RAW, EOS 6D sRAW, and EOS D30 CRW also produce identical dumps with one and eight workers in both implementations. The headerless ELPH 180 sample matches the archive's dispatch-stage RawDecoder rejection.
- The synthetic gate passed with one and eight workers. It produced 30 exact images and 10 matching typed rejections at each worker count. Successful synthetic dumps were thread invariant. The probes used the shipped camera records with crop, sensor defaults, and black areas removed so the small images exercised WB, bit-depth scaling, and decoding directly.
- Synthetic successes covered both Kodak legacy offsets, doubled-height geometry, the dithered GrayResponseCurve, legacy and G9 WB, extended ISO, every ColorData format and distinct level-offset layout, inferred and absent slice tags, four-component JPEG, EOS 40D 4:2:2, all three CRW table pairs, nested CIFF IFDs, omitted and present low bits, the 2672-wide adjustment, and both recoverable CRW WB warnings. Typed rejections covered invalid slice values, slice-count overflow, short slice tags, partial tiles, JPEG restart intervals, predictor mode, incompatible sampling, invalid CRW dimensions and table IDs, and missing RAWDATA.
- `cargo test --offline --manifest-path ports/lx-rawspeed/Cargo.toml --all-targets` passed all 30 tests. The three added Rust regressions exercise predictors across slice boundaries, vertical strip assembly, and CRW table pairs with and without low bits. The existing comparison and tests were used at their original tolerances.
- All ten corpus inputs matched the manifest SHA-256 after testing. The existing Canon registration was sufficient. The port uses shared marker parsing, the existing LUT and strided image access, and the existing sRAW interpolator. It requires no new core APIs.

## Measured

Median milliseconds per CPU decode, shown as archive / Rust. The release benches timed dispatch, support check, raw decode, and metadata on preloaded bytes. Each median uses ten measured iterations after one warm-up. Process startup, camera XML loading, file I/O, serialization, and comparison were outside the timed interval.

- EOS 50D mRAW — 111.79 / 175.83 ms with one worker and 68.07 / 152.48 ms with eight.
- EOS 5D Mark III mRAW — 160.84 / 245.07 ms with one worker and 87.59 / 197.38 ms with eight.
- EOS 6D RAW — 75.43 / 245.34 ms with one worker and 82.28 / 252.12 ms with eight.
- EOS 6D sRAW — 66.42 / 155.01 ms with one worker and 65.01 / 164.32 ms with eight.
- EOS D30 CRW — 24.24 / 76.05 ms with one worker and 25.96 / 79.45 ms with eight.

The generators, timing harnesses, and comparison dumps are in the ignored `ports/lx-rawspeed/target/p485` directory. The synthetic generator is `canon_fixtures.py`, the native timing driver is `canon_bench.cpp`, and the Rust harness is in `canon-bench`.

## Open

- Six of the ten Canon-labeled corpus entries pass the strict gate in this worktree. The PowerShot A610 and S2 IS are TIFF DNGs. The archive decodes both and the Rust worktree reaches a CR2 support error because DNG dispatch is absent. The A610 DNG additionally carries bad-pixel-map data in its native dump.
- The PowerShot A640 and SX220 HS are headerless CHDK dumps selected by file length. The archive decodes both and this Rust worktree rejects them at dispatch because the Naked decoder is absent. These four successful-image gates need the DNG and Naked family registrations before they can be rerun here. CR3 is outside RawSpeed.

