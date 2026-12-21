# P4-91 LibRaw port result

**Phase 1 is partial.** The dependency-free `lx-libraw` crate implements CR3 RAW track and sample selection, CMP1 parsing, compressed tile/component/subband headers, and CRX v0x200 quantization steps. The ordinary Bayer `raw2image` copy accepts a decoded mosaic, its stride and crop, and the identified CFA. It supports full-size and shrink geometry, with disjoint output rows at multiple workers. End-to-end CR3 unpack and pixel reconstruction remain open.

The [source dossier](../ports/libraw.md) assigns 117 C/C++ source and header files to port phases. Its function index combines archive symbols with source definitions. Conditional and macro-generated functions still need manual reconciliation as their files are ported. The [third-party register](../THIRD_PARTY.md) records the dual LGPL-2.1/CDDL-1.0 terms and the crate carries both license texts and the upstream copyright notice. The application has no new darktable or LibRaw dependency.

The local worktree lacks the ignored darktable source and build directories. The build script reads the corresponding source, config and shipped archives in `C:/Dev/LUMINEXIS/spikes/s4_dt_build`. UCRT64 GCC builds the C dumper, and G++ links it with each existing archive. A C++ probe calls the shipped CRX media setup helper using the private structure definitions extracted from the same vendored source.

## Verification

- **CR3 compressed media** — 12/12 files matched both shipped archives at 1 and 8 workers for each of `shot_select=0` and `shot_select=1`. The second selection switched the EOS R5 dual-pixel file from track 2 to track 4. At selection zero, the 12 dumps contained 21 tiles, 84 components, 480 subbands and three quantization-step tables. The comparison includes every serialized CMP1 field and each quantization step as a little-endian integer.
- **CR3 Bayer raw2image** — 12/12 cropped four-channel bitmaps matched at each of 1 and 8 native workers. The native copy consumed the archive's unpacked mosaic and identified geometry. This verifies the copy stage independently of CRX pixel reconstruction.
- **Full archive baseline** — 102/102 byte-identical field and pixel dumps across `libraw.a` and `libraw_r.a` at 1 and 8 workers. The set contains 12 CR3, 2 X3F and 88 RawSpeed-corpus inputs. Both archives opened and unpacked 99 inputs, produced 99 raw2image bitmaps, and reported three open rejections with status `-2`. Both X3Fs and the Sony ILCE-7M5 ARW rejected at open. Of the 99 opened files, 96 had a default thumbnail and three returned `-5`. Indexed thumbnail statuses and bytes were included in the comparison.
- **Determinism and corpus integrity** — The full gate compared four archive runs per input. Each CR3 compressed-media selection added two native runs per input. The script verified against the manifest SHA-256 before launching readers and recomputed it afterward. No field or payload required an uninitialised-byte substitution in these runs. Return codes and numeric bits are compared exactly. The dumper omits ABI padding, allocator addresses, and stride padding between visible rows.
- **Tool checks** — Four Rust tests cover the Bayer copy, flat and truncated QP data, and a truncated CRX tile header. Rust formatting and Clippy checks ran with the crate's examples included.

Replay from the worktree root.

```powershell
$env:CARGO_BUILD_JOBS = '4'
cargo fmt --manifest-path ports/lx-libraw/Cargo.toml --check
cargo test --offline --manifest-path ports/lx-libraw/Cargo.toml --all-targets
cargo clippy --offline --manifest-path ports/lx-libraw/Cargo.toml --all-targets -- -D warnings
cargo build --offline --release --manifest-path ports/lx-libraw/Cargo.toml --examples
& ports/lx-libraw/oracle/build-archive.ps1
$p491Python = 'C:/msys64/ucrt64/bin/python.exe'
$p491Gate = 'ports/lx-libraw/oracle/compare_corpus.py'
$p491Examples = 'ports/lx-libraw/target/release/examples'
foreach ($shot in 0, 1) {
    & $p491Python $p491Gate crx-track libraw/cr3 --native "$p491Examples/crx_track.exe" --shot-select $shot
}
& $p491Python $p491Gate full libraw/cr3 --oracle-only --raw2image-probe "$p491Examples/crx_raw2image.exe"
& $p491Python $p491Gate full libraw/cr3 libraw/x3f rawspeed/canon rawspeed/dng rawspeed/fujifilm rawspeed/nikon rawspeed/olympus rawspeed/other rawspeed/panasonic rawspeed/pentax rawspeed/samsung-phaseone rawspeed/sony --oracle-only
```

Reports are under `ports/lx-libraw/target/p491`. The compare script retains dumps on mismatch and can retain all dumps with `--keep-dumps`. Each subprocess has a 600-second timeout. No run reached it and no build path was denied.

## Speed

Median milliseconds across the 12 CR3 files. Compressed-media process timings include startup, input reads and dump output. The Rust probe reads the full file. The shipped probe opens with LibRaw and reads the selected media headers. The remaining rows are in-process timings with dump writes excluded. Native raw2image starts with the archive mosaic already loaded. These are stage measurements from the comparison runs.

| Stage | `libraw.a`, 1 / 8 | `libraw_r.a`, 1 / 8 | Rust, 1 / 8 |
|---|---:|---:|---:|
| Compressed-media probe wall time, selection zero | 15.65 / 15.73 | 14.61 / 14.90 | 24.21 / 24.20 |
| Open and identify | 1.00 / <1.00 | 1.00 / <1.00 | Pending |
| Unpack | 214.00 / 60.00 | 205.00 / 59.00 | Pending |
| Bayer raw2image | 63.00 / 57.50 | 50.00 / 51.50 | 50.05 / 39.07 |

## Remaining work

- **CRX unpack and end-to-end CR3 pixels.** Translate the line and symbol entropy decoders, band dimensions and inverse quantization, inverse 5/3 reconstruction, signed and rounded paths, CFA scatter, and encoding-type-3 conversion. Those stages must consume the parsed media before the native full dumper can emit a CR3 mosaic.
- **CR3 identification, metadata and thumbnails.** Implement Canon UUID and CTMD walking, CDI1 crop areas, CMT1–4 TIFF/EXIF/GPS/Canon maker-note parsing, camera defaults and correction tables, XMP and thumbnail extraction. Native field-level parity and exact LibRaw rejections require a complete identification and API state machine. The existing parser performs checked input slicing and has stage-local errors. Malformed-input equivalence to LibRaw is open.
- **Remaining LibRaw families.** Port the dossier's X3F, TIFF/DNG, legacy, and camera-specific dispatch. The bundled source contains X3F, but the shipped build disables `LIBRAW_USE_X3FTOOLS`. Its X3F rejection behavior can be gated now. A separate X3F-enabled reference from the same source is needed to verify positive pixel and metadata behavior. Other source features disabled by the shipped build need the same distinction in their verification.
- **Full raw-data and processing API.** Complete metadata structs and owned buffers, progress and callbacks, raw2image state restoration and non-Bayer paths, thumbnail variants, recycle and error ordering, and the postprocessing and writer APIs. The Bayer copy currently accepts identified geometry and a precomputed shrink decision.
- **Native full corpus, performance and GPU gate.** A native full dumper requires the missing decode and API stages. Whole-decoder timing against the best applicable darktable path and GPU parity require the corresponding native implementations. Current native qualification covers only the CR3 stages above.
