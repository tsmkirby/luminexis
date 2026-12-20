# P4-84 Lens correction port

## Done

- Ported the CPU paths for Lensfun, embedded metadata, and manual vignette in `ports/lx-op-lens`. The shared entry point handles method selection, default parameters, manual vignette preprocessing, ROI and mask callbacks, point transforms, and preview flags.
- Ported the v10 parameter ABI and v2–v9 migrations. Native EXIF extraction uses the cached Rust TIFF reader and covers Sony, both Fujifilm layouts, DNG and Olympus/OM.
- Added shipped-object gates, a direct darktable EXIF extractor, lx-par row processing, a thread-invariance gate, and a repeatable full-frame benchmark. The original source, objects, DLLs, database and corpus inputs read by the final gate were SHA-256 checked before and after.
- Prepared seven XMPs and full-resolution commands for 104 RAW paths in the ignored `ports/lx-op-lens/target/bench` directory. The PowerShell command file parses successfully and the XMPs are valid XML.

## Measured

- Lensfun matched 1,942,557 float and geometry words across 297 cases, including 24 real-photo crop cases. The three source crops were taken from Sony at 50 mm f/1.2, Nikon at 70 mm f/6, and Fujifilm at 18 mm f/4. Defaults and auto-scale matched 3,408 bytes across 12 cases.
- Metadata extraction matched 3,740 bytes across 104 RAWs. Twenty files had supported correction data. Both correction algorithms matched 7,403,008 words across 1,408 cases, including committed splines, pixels, masks, point transforms and input ROIs.
- Manual vignette matched 560,556 words across 108 cases covering all three methods. Legacy migration matched 38,896 bytes across 156 cases. Thread invariance matched 414,092 words at each width from 1 through 32. Release Clippy completed without warnings for the crate and its test targets.
- Full-resolution Nikon Z 6II Lensfun [6064×4040], median Rust versus shipped-object CPU time. One thread took 4,970 ms versus 2,140 ms. Eight threads took 822 ms versus 396 ms.
- Full-resolution Fujifilm X-T5 embedded correction [7752×5178], median Rust versus shipped-object CPU time. One thread took 10,437 ms versus 4,187 ms. Eight threads took 1,471 ms versus 712 ms.
- Full-frame output word sums matched at both measured thread counts for both photographs. Timings exclude RAW decoding and export. The workspace logs are `target/bench/nikon-z62.log` and `target/bench/fuji-xt5.log`.

## Open

- End-to-end darktable-cli CPU and OpenCL timings await the owner run. Start with `powershell -NoProfile -File ports/lx-op-lens/target/bench/run-darktable.ps1 -Filter '*Z_6_2*' -Modes nikon-z62-native -OpenCL both`. The same script can run `fuji-xt5-native` with an X-T5 filter or the baseline and method XMPs across the corpus.
- The Rust CPU implementation took about 2.1× as long as the shipped CPU object at eight threads in both full-resolution measurements.
- The GPU handoff is recorded in the dossier. Tiny ROIs whose single mirror reflection would fall outside the input buffer use a bounded Rust read. Malformed metadata behavior outside the measured corpus is unverified.
