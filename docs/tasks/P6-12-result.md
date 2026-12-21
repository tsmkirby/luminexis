# P6-12 Print workspace

## Implemented

- Print workspace and Library selection entry point. Page setup includes A4, Letter, A3, and 4 × 6 in, portrait or landscape, independent margins, a border, grid spacing, and nine image alignments. A Library selection fills cells in Library order. Built-in and named local presets store page and colour settings.
- Native raster path for unedited JPEG, PNG, and TIFF. It reads any embedded RGB ICC profile and orientation, scales through the ported Lanczos3 finalscale, then runs native colorout. With a printer profile, colorout is quantized to packed RGB16 and LittleCMS applies the selected intent and black-point compensation to produce RGB8. The screen proof uses the existing `lx-pipe` soft-proof shader when supported and the ICC CPU path otherwise. The application's display space is sRGB.
- Profile-tagged TIFF and PDF save the full printer-resolution sheet. File creation is atomic and refuses to replace existing files. Interactive Windows printing uses the system printer list and properties in `PrintDlgW`, then draws the page through the GDI printer DC. The driver paper size and orientation must match the sheet setup. Offscreen tests exercise file output exclusively.
- [Source dossier](../ports/print.md) maps settings, layout, quantization, and the printer transform to darktable 5.6.2. The source for the ignored oracle executable is in `bench/p612_print_oracle.c` and `bench/p612_print_oracle.py`.

## Verification

- The final `CARGO_BUILD_JOBS=4 cargo test --offline -p lx-app --no-fail-fast` passed with 75 passed, 0 failed, and 17 existing ignored tests across 27 top-level targets. An earlier run during the optimized build hit the existing 20 ms edit-storage reopen timing limit at 38.25 ms. It passed on the serial rerun, which separately hit a Library rating assertion in `menu_bar`. The menu test passed on a standalone rerun with `cargo test --offline -p lx-app --test menu_bar`. Both tests passed in the final suite, with their original assertions and thresholds. The two Print integration tests passed in every completed suite run.
- `CARGO_BUILD_JOBS=4 cargo test --offline -p lx-pipe --test soft_proof_preview` passed 2 tests, with 1 existing ignored fixture test. This verifies the existing GPU soft-proof route at its display-code tolerance. It does not establish a new `1e-5` float tolerance for the Print preview.
- `C:/msys64/ucrt64/bin/python.exe bench/p612_print_oracle.py C:/Dev/LUMINEXIS/spikes/s4_dt_build` built a separate executable in `target/p612/`. `printprof.c` and `printing.c` came from the pinned 5.6.2 tree. The C compiler command came from its `compile_commands.json`, with the `printing.c` uninitialized-alignment warning demoted from an error for valid alignment inputs. Both the staged oracle and Rust wrapper used LittleCMS 2.20.
- At `LX_THREADS=OMP_NUM_THREADS=1` and `8`, the `print_parity` example matched 32 packed RGB tiles per worker count, in both debug and release. The cases cover RGB8 and RGB16 input, all four intents, both BPC states, and a generated wide-gamut RGB ICC plus `Epson IJ Printer 07.icc` (RGB LUT). All 16 full page RGB8 rasters per worker count matched byte for byte at 300 dpi on 4 × 6 in landscape paper (1799 × 1200 pixels with the reference float extent and truncation). All four raster hash manifests matched. The C oracle starts from the same exported RGB codes and uses darktable's profile and alignment functions. Upstream source decoding and saved-history rendering are outside this comparison.
- The file tests decoded the TIFF's RGB raster and checked its ICC and 300 dpi tags. They checked the PDF cross-reference and embedded ICC and inflated its RGB stream back to the exact page raster. They tested refusal to replace the source or an existing proof. The offscreen Library workflow checked multi-selection, preset application, soft-proof preview, and file saving.
- Offscreen review captures are [the two-image soft proof](../../bench/work/print-review/print-workspace.png) and [the A4 single-image preview](../../bench/work/print-review/print-single-image.png).
- SHA-256 before and after each app suite run matched for all 264 enumerated corpus paths, including the worktree's existing corpus aliases. The Epson ICC hash matched before and after the debug and release oracle comparisons. Logs and hash manifests are in ignored `target/p612/`.

## Speed

`CARGO_BUILD_JOBS=4 cargo build --offline -p lx-app --release --example print_parity` built the optimized comparison. From the worktree root, run `luminexis/target/release/examples/print_parity.exe target/p612/print-oracle.exe C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin target/p612/release 'C:/Windows/System32/spool/drivers/color/Epson IJ Printer 07.icc'` with `LX_THREADS` and `OMP_NUM_THREADS` both set to 1 or both set to 8.

The timer covers transform creation and RGB conversion for the 1799 × 800 image tile. It excludes pixelpipe rendering, page composition, file output, and process launch. Medians are over four intents and two BPC states for each profile, depth, and worker count. App integration tests were active in the background during this measurement.

| Profile | Input | Workers | Luminexis median (ms) | darktable median (ms) |
| --- | --- | ---: | ---: | ---: |
| Wide RGB | RGB8 | 1 | 11.04 | 10.50 |
| Wide RGB | RGB16 | 1 | 30.03 | 28.00 |
| Epson RGB LUT | RGB8 | 1 | 37.26 | 42.00 |
| Epson RGB LUT | RGB16 | 1 | 37.08 | 34.00 |
| Wide RGB | RGB8 | 8 | 3.18 | 4.00 |
| Wide RGB | RGB16 | 8 | 10.04 | 11.00 |
| Epson RGB LUT | RGB8 | 8 | 32.93 | 33.00 |
| Epson RGB LUT | RGB16 | 8 | 14.65 | 15.50 |

The eight-worker medians were at or below the reference for these cases. Several single-worker medians exceeded the reference. The darktable `printprof` transform has no OpenCL route. An end-to-end comparison with darktable's OpenCL pixelpipe remains open.

## Remaining items

- **Native RAW and saved-edit printing.** The app's current export renderer and full edited RGB source API still run through the darktable bridge. This checkout does not expose a native full-resolution render entry point which reconstructs and consumes a saved Library edit. Print rejects those inputs until that entry point can supply a post-edit frame.
- **End-to-end oracle coverage.** The pinned Windows build excluded `printprof.c` and `printing.c` because CUPS was unavailable. The separate oracle compiles those sources with the shipped C code-generation flags and links to the pinned runtime. It can check the deterministic export-buffer-to-page stages. Native source and history parity against a full darktable print job requires the saved-edit integration above and a fixture harness driving darktable export at the same image box limits.
- **Windows spooler validation.** The GDI route builds, but the interactive system dialog and spooler require a Windows UI session. The task required offscreen-only execution. No print job was submitted.
- **Non-RGB destinations.** The tiled page, TIFF/PDF encoders, and GDI device raster use RGB throughout. A non-RGB printer profile needs a matching destination raster model and encoder/device path.
- **Monitor profiles and GPU coverage.** The existing display path uses sRGB and lacks monitor ICC discovery. Printer RGB8 conversion uses LittleCMS on the CPU. Full print speed against a comparable OpenCL-enabled darktable print job and GPU final accuracy remain unmeasured.

## Proposed STATUS row

| P6-12 | Print | Partial | Page setup, alignment, contact sheets, presets, ICC soft proof and TIFF/PDF output for unedited rasters. Windows print integration is implemented. Native RAW and saved-edit rendering remain pending. |

## Proposed README text

Print lays out a single photo or a Library selection with paper size, margins, borders, and alignment controls. Unedited JPEG, PNG, and TIFF files can be soft-proofed with an RGB printer ICC profile and saved as a printer-resolution TIFF or PDF. Windows offers its standard printer dialog. RAW and saved edits require a rendered raster input.
