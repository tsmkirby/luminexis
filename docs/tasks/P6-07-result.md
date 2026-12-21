# P6-07 Export

## Done

- Reviewed the export and workspace specs, saved edit storage, catalogue metadata, native geometry and colour stages, and darktable’s export pipeline. Darktable’s high-quality path scales at the end of the pipeline and rounds clamped samples for integer output.
- JPEG, TIFF and PNG encode directly from float RGB, with ICC profiles, output resolution and embedded XMP. JPEG and PNG also carry generated EXIF where fields are available. TIFF supports 8-bit, 16-bit and 32-bit float with uncompressed, Deflate and LZW options.
- Output publication stages in the destination and uses an atomic no-replace operation. Naming templates sanitize path components and add numeric suffixes on conflicts. Format tests hash their source fixtures and read samples and profiles back through independent decoders.
- The Export workspace exposes Library selection, current filter and Develop entry points. The queue waits for pending edit writes and loads each photo’s saved selection. It processes one photo at a time off the UI thread and shows rendering, finishing, encoding and terminal status. Built-in, user and previous settings are available. The Library import switch defaults off.
- `luminexis/target/p607-oracle` contains the 100 generated XMP fixtures, 600 full-resolution reference invocations, 100 2048 px comparisons, and the companion LUMINEXIS export and decoded comparison scripts. `export_compare --self-test` passed for decoded JPEG, PNG 8/16-bit and float TIFF, including a signed-zero bit difference. No darktable-cli invocation was run. The generated PowerShell scripts passed parsing checks.
- The offscreen workflow test exercised both Develop shortcuts, selected and filtered Library scope, save-fenced export, preset persistence, cancellation, switching workspaces, original-size colour output and opt-in catalogue import. It verified that a saved exposure edit changed decoded export pixels and that the source hash and source directory were unchanged. The 1920 × 1080 captures are [export-workspace.png](../readme/export-workspace.png) and [export-queue.png](../readme/export-queue.png).
- The offline `lx-app`, `lx-pipe`, `lx-library` and `lx-cms` unit and integration suites had 166 passes and 32 existing ignores. The `lx-app` doc-test initially hit rustdoc `E0463` while another build was running. An isolated rerun passed. The final GPU-enabled offscreen workflow and export unit checks also passed. The suite harness verified SHA-256 on 13 originals before and after. Test logs are in `luminexis/target/p607-suite`.
- Independent readers opened the Nikon files. `djpeg` decoded JPEG, FFmpeg decoded 16-bit PNG, and `tiffinfo -D` read the 32-bit float TIFF and reported an embedded ICC profile and 300 ppi. No GUI windows were used.

The comparison scripts are `luminexis/target/p607-oracle/darktable.ps1`, `luminexis.ps1` and `compare.ps1`. The first defaults to a CPU reference and accepts `-UseOpenCL` for an OpenCL timing run. Each fixture uses the same explicit sharpen edit and linear Rec.2020 output. The comparator checks decoded RGB without applying embedded profiles. `compare.ps1 -SkipMissingLuminexis` runs the available pairs and reports the number skipped. Use `bench/p607_export_oracle.py --darktable-cli <path>` to regenerate the scripts and XMPs for another installation.

## Measured

- Release timings in seconds, measured once on the same full-resolution edit per photo. Figures include render and encode and exclude runtime startup and source hashing. TIFF was uncompressed. These runs used the bridge render and the Rust encoders. Full timing logs include encode-only times under `luminexis/target/p607-oracle/release-*.log`.
  - Nikon D750, 6032 × 4032. JPEG **1.828**, TIFF 8 / 16 / float **1.370 / 1.381 / 1.342**, PNG 8 / 16 **1.627 / 3.009**.
  - Fujifilm X-T5, 7728 × 5152. JPEG **4.733**, TIFF **3.685 / 3.838 / 3.747**, PNG **4.703 / 5.855**.
  - Sony A7R V, 9568 × 6376. JPEG **6.271**, TIFF **4.702 / 4.789 / 4.697**, PNG **6.253 / 8.431**.
  - Hasselblad X2D 100C, 11650 × 8736. JPEG **10.909**, TIFF **8.105 / 8.345 / 8.050**, PNG **10.942 / 14.639**.
- All four representative inputs also produced 2048 px float TIFFs and passed source and sidecar checks. TIFF and PNG had identical decoded RGB samples at 8 and 16 bits on all four. The six Nikon full-resolution outputs had identical decoded samples across debug and release builds, including the float TIFF bits and decoded JPEG.
- LUMINEXIS completed all seven exports for 90 of 100 full-corpus sources, giving 630 comparison files. The ten remaining sources failed at RAW decoding before producing output. Logs and the exact filenames are in `luminexis/target/p607-oracle/corpus-run`. Source and sidecar guards ran for all inputs. Reference verification awaits the darktable outputs.

## Open

- Original-size exports with sharpening off use the ported `colorout` at its existing full-resolution pipeline position. Other exports currently finish the bridge’s linear Rec.2020 render. They can use the exact Lanczos3 GPU twin, followed by Little CMS conversion. The full GPU-resident render, pipeline-position parity for resized output and end-to-end pixel verification remain open.
- Output sharpening uses the exact darktable Lab sharpen port with output-medium and strength settings. The capture-sharpening engine and edge-mask blend are still open. Cancellation takes effect at safe checkpoints. An active bridge render or codec call can finish before cancellation is reported.
- The cached Rust JPEG encoder uses fixed 4:4:4 sampling. Subsampling selection and decoded libjpeg parity are open.
- The catalogue does not store source GPS or face regions. Export writes only structured metadata passed to it and never copies an original metadata blob. Preserving source GPS or face regions when their strip switches are off is open.
- The installed RAW bridge rejected the Nikon Z8 8-bit NEF, Canon ELPH 180 CHDK CRW, two compressed Fujifilm RAFs (X-S10 and X-T30 III), Leaf Aptus 22 MOS, Leaf Credo 40 and Phase One IQ180 IIQ Sv2, Hasselblad Lunar ARW, and Sony ILCE-7M5 and ILME-FX2 ARWs.

## P6-07 continuation

- The supplied darktable CPU log places `finalscale` before the RGB-to-Lab conversion and `colorout`. The previous fixture scaled the finished Rec.2020 frame. The new bridge export request selects high-quality ROI negotiation with the requested export size and keeps the Develop X-Trans GPU hook out of export.
- Disabling the sharpen and exposure swaps reproduced both whole-image differences with the same maximum errors. The Nikon D750 had 3,332 differing float samples at a maximum of 1.13e-6 with stock modules. For every baseline float-exact image, both integer TIFF depths and both PNG depths were also exact.
- The workspace runtime path uses an existing junction. The build and tests stage a copy under `luminexis/target/p607-oracle/runtime` and select it with `LX_RUNTIME`. MSYS2 GCC's temporary directory was redirected into the workspace.
- The larger errors were camera highlight-preservation exposure offsets. The Windows reference uses Exiv2 0.27.7. That version omits Fujifilm auto dynamic range and darktable reads Pentax's dynamic-range expansion from the formatted maker note. The local 0.28.9 runtime took different exposure offsets for both. Export reads the reference interpretation from the private RAW copy after decode and restores the live cache value after rendering. Both photos matched in all six lossless comparisons after this change. [Darktable Windows Fujifilm report](https://github.com/darktable-org/darktable/issues/22796)
- An eight-worker OpenMP team eliminated the 3,332 Nikon D750 float differences and restored parity on the larger residual fixtures tested so far. The CPU bridge scopes that team size to export. The Canon A640 still differs at 81 full-size RGB samples and 65 resized RGB samples in the current probe. The same counts occurred with the exposure and sharpen swaps disabled. Its two 16-bit differences follow from quantizing the differing 32-bit samples.
- The JPEG dispatch now calls `encode_jpeg` with packed RGB, dimensions, quality, resolution, ICC and EXIF. This is the replacement point for `lx-jpeg`.
- Canon A640 rerenders produced two different float-buffer hashes at the same export size with eight workers and the stock CPU stages. Six rerenders at each size stabilized when the diagnostic disabled `highlights`. The active mode was inpaint opposed, which combines floating-point chroma partial sums with OpenMP's unspecified merge order. The diagnostic only changed the edit in memory. Logs are in `trace-019.log` and `trace-019-toggle.log` under `luminexis/target/p607-oracle`.
- The supplied Olympus E-10 TIFF16 and PNG16 references differ at four RGB samples by one code value. The corresponding LUMINEXIS integer files are identical to each other. `export_compare` confirmed both cross-format comparisons using the existing files.
- The E-10 also produced multiple stock CPU float buffers at each size with `highlights` enabled and one buffer per size with it disabled. The Nikon Z fc did not vary in the shorter four-repeat diagnostic. The full-pipeline traces are `trace-53-toggle.log` and `trace-50-toggle.log`.

### Done

- The Export workspace and corpus runner use the same high-quality CPU render path. `finalscale` negotiates its ROI before `colorout`. Develop's X-Trans GPU hook is bypassed for export, and optional output sharpening runs on final-size Lab pixels before the output transform.
- The rebuilt shim is staged under `luminexis/target/p607-oracle/runtime-final`. Select it with `LX_RUNTIME` in this worktree. The build reads the pinned darktable dependency and writes its shim and temporary files under the export worktree.
- The final pass reused all existing references. `export_compare --self-test` passed, and the runner verified SHA-256 on the original and any source sidecar before and after every fixture. The same ten RAW inputs failed decode, leaving 630 compared pairs. The intermediate full pass and the targeted exposure and thread probes also compared all seven formats for their inputs.

### Measured

Final comparison of decoded RGB. Counts use the 90 renderable photos per format. Float errors are absolute sample values. Integer errors are code values.

| Format | Baseline exact | Final exact | Maximum absolute error |
| --- | ---: | ---: | ---: |
| TIFF32, full size | 56/90 | 87/90 | 2.0862e-6 |
| TIFF32, 2048 px | 2/90 | 87/90 | 7.7486e-7 |
| TIFF16 | 59/90 | 88/90 | 1 |
| PNG16 | 59/90 | 88/90 | 1 |
| TIFF8 | 69/90 | 89/90 | 1 |
| PNG8 | 69/90 | 89/90 | 1 |
| JPEG | 0/90 | 0/90 | 14 |

The final per-file data are in `luminexis/target/p607-oracle/final/compare.csv`. Both the Fujifilm X100T and Pentax K-5 IIs are exact in all six lossless comparisons. The Canon A640, Nikon Z fc and Olympus E-10 differ in full-size TIFF32. The Canon A640, Nikon Z fc and Leica D-Lux 5 (1:1) differ in 2048 px TIFF32. The only integer residuals are one code value on the Olympus E-10 and, for 16-bit output, the Canon A640.

- The storage timing test initially exceeded its 20 ms reopen threshold during concurrent verification. The isolated rerun passed with a 17.77 ms p95. The test and threshold were used as supplied. Its log is `luminexis/target/p607-suite/verified-storage.log`.
- All 166 regression tests passed across the offline suite and focused reruns, with 32 existing ignores. The initial suite passed 164. The isolated storage test and the preview routing test with GPU enabled supplied the remaining two passes. The GPU-enabled offscreen export workflow, the tiny GPU safety gate and the doc-tests also passed. The suite guard verified SHA-256 on 13 originals. Logs are under `luminexis/target/p607-suite`.

### Open

- Corpus-wide bit-exact parity remains open. The stock CPU highlights stage has repeatable evidence of variable chroma reduction order, and two supplied E-10 references disagree with one another at the same depth. The fixed reference files were used as supplied for the counts above.
- JPEG byte parity depends on the `lx-jpeg` encoder. The ten existing RAW decode failures still prevent comparison on those sources.
