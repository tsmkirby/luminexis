# P6-08 · Export metadata

## Delivered

- Export writes native ICC v2.4 profiles for sRGB, Adobe RGB, linear Rec.2020, Display P3 and linear ProPhoto RGB. The Rust writer uses the ported LittleCMS colour matrices and tone curves. It emits darktable's descriptions, copyright, manufacturer, embedded flag, linked curve entries and padding. The stored darktable profiles have zero ICC IDs, and darktable's built-in constructor does not call `cmsMD5computeID`. The writer uses the LittleCMS zero ID and the current UTC creation time.
- All mode reads standard camera EXIF through read-only Rust code on TIFF-based originals, JPEG APP1 and RAF previews. It reconstructs image, camera and optional GPS directories. It drops thumbnail and maker-note data, resets orientation and output colour space, sets the output dimensions where applicable and honours the GPS strip option. JPEG uses APP1, PNG uses the legacy `Raw profile type exif` text chunk for camera EXIF, and TIFF writes linked EXIF and GPS directories. Copyright and Contact uses the existing identity fields. None omits camera and catalogue metadata.
- Export has no new darktable bridge dependency or call. The standard EXIF writer is independent of Exiv2. The existing colour-transform library and the bridge renderer are still used where required by the render path.

## Verification

The five built-in profiles matched all bytes from LittleCMS 2.20 when compared at the same creation time. Their output at 1 and 8 Rust workers matched 5/5. Of the stored Rec.2020 ICC profiles, 368/368 matched after using each reference's creation time. With the probe's fixed time (`2026-12-20T23:55:20Z`), one JPEG ICC matched as stored. Export timestamps are generated at runtime and therefore vary across runs.

| Format | Stored ICC match at the same creation time | Newly exported ICC match at the same creation time | Whole files equal, unmodified |
| --- | ---: | ---: | ---: |
| JPEG | 90/90 | 2/2 | 0/2 |
| TIFF 8-bit | 1/1 | 1/1 | 0/1 |
| TIFF 16-bit | 90/90 | 2/2 | 0/2 |
| TIFF 32-bit float | 7/7 | 1/1 | 0/1 |
| PNG 8-bit | 90/90 | 2/2 | 0/2 |
| PNG 16-bit | 90/90 | 2/2 | 0/2 |
| TIFF 32-bit float, 2048 px | 0 references | 0 pairs | 0 pairs |

The whole-file pairs are Nikon D750 and Canon EOS D30 where references exist. Both JPEGs matched compressed image bytes from DQT through EOI. For the Nikon D750, the decoded RGB from 1- and 8-worker exports matched bit for bit in all seven export cases, including full-size and resized float TIFF. Exiv2 independently read the Nikon camera make, 1/30 s exposure and uncalibrated colour-space flag from JPEG, PNG and the three TIFF depths. As in darktable, the pixel dimension tag was present for JPEG and PNG and absent from uncompressed TIFF. The fixture runner verified hashes of the source and any adjacent sidecar before and after each source run. The corpus comparator verified SHA-256 before and after each oracle-file read. Generated fixtures and outputs are under `target/`.

## Speed

ICC generation medians in µs over 101 iterations per profile. Rust used a release build. The DLL was called through Python `ctypes`, which adds call and buffer overhead to its measurements.

| ICC profile | Rust, 1 worker | Rust, 8 workers | LittleCMS DLL through ctypes |
| --- | ---: | ---: | ---: |
| sRGB | 69.4 | 91.7 | 196.0 |
| Adobe RGB | 2.9 | 3.3 | 142.0 |
| Linear Rec.2020 | 3.2 | 3.8 | 20.4 |
| Display P3 | 90.0 | 88.5 | 196.8 |
| Linear ProPhoto RGB | 3.7 | 3.5 | 36.7 |

Nikon D750 wall-clock diagnostics in seconds. The LUMINEXIS debug measurements are render plus encode, with setup and source hashing excluded. The stored darktable CPU CLI timings include process setup. The different build and timing boundaries prevent a speed-parity verdict.

| Format | LUMINEXIS, 1 worker | LUMINEXIS, 8 workers | Stored darktable CPU |
| --- | ---: | ---: | ---: |
| JPEG | 19.232 | 12.501 | 3.000 |
| TIFF 8-bit | 11.198 | 5.542 | 3.328 |
| TIFF 16-bit | 11.329 | 5.776 | 4.303 |
| TIFF 32-bit float | 10.775 | 5.168 | 8.201 |
| PNG 8-bit | 14.148 | 9.017 | 4.599 |
| PNG 16-bit | 30.887 | 25.814 | 10.108 |
| TIFF 32-bit float, 2048 px | 7.606 | 2.047 | 2.753 |

The offscreen darktable 5.6.2 source-build OpenCL probe used the RTX 4090 for the same Nikon JPEG recipe. Its warmed CLI run used 8.338 s including OpenCL startup, with 0.368 s in pixelpipe processing. The reference build's Exiv2 0.28.9 differs from the stored Windows oracle's 0.27.7, so this is a timing diagnostic. The generated JPEG and OpenCL trace are under `target/p608/dt-opencl/`.

## Commands

- `cargo test --manifest-path luminexis/Cargo.toml --offline -p lx-cms` passed both API tests.
- `cargo test --manifest-path luminexis/Cargo.toml --offline -p lx-app --lib --test export_workflow -- --test-threads=1` passed 46 app unit tests and the offscreen workflow in the final run. Five existing gated tests were ignored by the test suite. The existing storage timing assertion had failed on an earlier run at 29.56 ms against its unchanged 20 ms reopen limit.
- `cargo test --manifest-path ports/lx-op-colorout/Cargo.toml --offline --locked` passed 33 unit and capture-gate tests. The ICC test initially stopped at a missing fixture path. The same test passed with `cargo test --manifest-path target/p608/icc-check/ports/lx-op-colorout/Cargo.toml --offline`, using the unchanged test source and hash-verified synthetic DLL captures copied from the main worktree into `target/`.
- `cargo build --manifest-path luminexis/Cargo.toml --offline -p lx-app --example export_fixture --example export_compare`. Ran `export_fixture <original> target/p608/sharpen.xmp <oracle-stem> --metadata-all` with `LX_EXPORT_ORACLE_DIR` under `target/p608` and `LX_THREADS`/`OMP_NUM_THREADS` set to 1 or 8. The XMP was generated with `bench/make_xmp.py` and the P6-07 `sharpen_params(1.0, 0.35, 0.5)` recipe. `export_compare --self-test` passed, followed by seven 1/8-worker decoded comparisons on the Nikon.
- Ran `cargo run --manifest-path target/p608/probe/Cargo.toml --offline --release -- target/p608/icc1` with `LX_THREADS=1`, then ran the probe with `LX_THREADS=8` and `target/p608/icc8`. The scratch manifest points its binary at `../../../bench/p608_icc_probe.rs` and depends on `chrono` 0.4 with `std` and the local `../../../ports/lx-op-colorout`.
- `C:/msys64/ucrt64/bin/python.exe bench/p608_icc_oracle.py C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/liblcms2-2.dll target/p608/icc8` produced the five full ICC comparisons. `C:/msys64/ucrt64/bin/python.exe bench/p608_corpus_metadata.py bench/work/export-oracle/dt target/p608/icc8/rec2020.icc` counted stored profiles. Adding `--exports target/p608/final8/lx --paired-only` counted complete and embedded-ICC matches for new pairs.
- `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/darktable-cli.exe <Nikon D750 original> <sharpen.xmp> <target/p608/dt-opencl/nikon-warm.jpg> --hq true --icc-type LIN_REC2020 --icc-intent RELATIVE_COLORIMETRIC --apply-custom-presets false --core --configdir <target/p608/dt-opencl/config> --cachedir <target/p608/dt-opencl/cache> --library :memory: --conf write_sidecar_files=never --conf opencl=TRUE --conf plugins/imageio/format/jpeg/quality=95 --conf plugins/imageio/format/jpeg/subsample=1 -d opencl -d perf` ran the OpenCL diagnostic. Input and output paths passed to the CLI used forward slashes. The source and sidecar hashes matched before and after.

Builds used `CARGO_BUILD_JOBS=4`, `CARGO_TARGET_DIR` in the worktree, and compiler temporary paths under `target/p608/tmp`. One build collided with the running `export_compare.exe` in the worktree and Windows denied replacement. The executable finished and the build was retried. The tests and render runs used offscreen entry points. The first OpenCL invocation misparsed a mixed-separator Windows output path and created a nested directory in the worktree. That directory and its JPEG were moved into ignored `target/p608/first-opencl-output/`. The warm invocation used a forward-slash absolute path and wrote directly into `target/p608/dt-opencl/`.

## Remaining

- **Whole files and creation time.** ICC creation time and EXIF modification time are runtime values. Historical references require an oracle with a controlled clock for strict full-file equality. TIFF strip and IFD layout and PNG filtering, zlib output and chunk layout also differ from libtiff/libpng and Exiv2. The stored tree lacks all resized TIFF references and most full-size TIFF8/TIFF32 references. Ten full-file pairs were checked in this pass.
- **EXIF parity.** The standard tag set is ported. Exact relocation and rewriting of maker notes, vendor-specific directories and unsupported source containers such as Canon CRW/CIFF are open. Catalogued location normalization and the complete Exiv2 tag and encoding rules remain to be ported.
- **XMP and IPTC.** Existing LUMINEXIS XMP is generated from its own catalogue fields. The oracle includes Exiv2 packet serialization, source and sidecar merges, and the darktable history including module and blend parameter blobs. That export history is unavailable from the current native settings model. IPTC IIM import, database merge and per-container output are open. The stored corpus contains no separate Some or None references.
- **Custom ICC.** Export preserves the original validated RGB profile bytes. Darktable opens and reserializes its profile handle. Arbitrary custom ICC tag and header reserialization has no differential oracle coverage in this pass.
- **Highlight-bias bridge.** Removing `dtb_export_highlight_bias` requires a Rust Pentax/Fujifilm maker-note parser and a way to supply the override to the existing renderer at the same point before exposure commit. Existing production calls are unchanged.
- **Performance gate.** Metadata serialization is CPU-only. The single Nikon OpenCL timing is diagnostic. A comparable end-to-end release corpus run using the reference Exiv2 build and identical timing boundaries is still needed to establish speed parity.
