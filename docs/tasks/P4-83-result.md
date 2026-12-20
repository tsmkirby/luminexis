# P4-83 Lensfun Rust port

## Done

- Ported Lensfun 0.3.4 into `ports/lx-lensfun` from the MSYS2 UCRT64 0.3.4-8 patched source. The Rust API covers database loading and saving, object construction and copying, localized strings, all lookups and scoring, model descriptions, calibration mutation and interpolation, modifier setup, callback registration, and all four apply methods.
- Ported all supported distortion, TCA, vignetting, crop and projection models, auto-scale and manual scale, forward and reverse operation, and all five pixel formats. ACM is absent from 0.3.4.
- Added C++ oracles against the darktable 5.6.2 DLL and a PowerShell runner that checks its SHA-256, builds inside the worktree, and runs Cargo offline with eight jobs.

## Verified

- The DLL SHA-256 is `B37CCC155B402647E7B4E2D30AC993F82EE482354321976A1B2C0E45939C4699`. The harness reports the loaded path and CPU feature mask. This host reported `0x5c7`, including SSE and SSE2.
- All 55 MSYS2 XML files loaded. The DLL and Rust agreed on every serialized object field, list order, the saved XML, 16,218 ordered lookups across 49 mounts, 948 cameras and 1,304 lenses, and 17 queries extracted from the 16 available corpus RAWs.
- The MSYS2 sweep compared 18,433,904 bytes of exact interpolation results and 10,749,168 bytes of modifier results. It used 21 focal positions per lens, 49 aperture and distance combinations per position, every stored calibration position, and modifier initialization and application for each lens in both directions.
- The generated XML fixture exercised every nonempty calibration model with unsorted sample positions. It contributed 216,544 interpolation bytes and 86,976 initialized-modifier bytes. All 21 model and projection descriptions matched, including parameter limits and defaults.
- Standalone modifier sweeps compared 3,985,824 coordinate words, 373,552 projection words, and 876,204 color words. The sweeps covered tiny and odd image sizes, both directions, alignment changes, all projection pairs and five pixel formats, including component role and row stride variations. Comparisons included signed zero and floating-point bit patterns.
- The eight-thread test produced identical coordinate output from independently aligned buffers sharing one initialized modifier. Release tests and Clippy passed. Timings and dispatch details are in [lensfun.md](../ports/lensfun.md).

## Next

- Repeat the oracle run against the 56-file darktable database to close the requested full-database gate. PowerShell and MSYS2 Python both received Access is denied at `C:/Users/tsmki/AppData/Local/Programs/darktable/share/lensfun/version_1`. The 55-file MSYS2 sweep is the available database gate.
- The shipped-data tests exercise valid database records. Edge parity with GLib GMarkup on malformed or truncated XML, unusual entity definitions, and C-specific numeric input syntax remains open. Rust checks XML document structure before applying records from the document.

