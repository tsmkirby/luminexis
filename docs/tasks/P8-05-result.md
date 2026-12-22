# P8-05 Library gaps: import scan speed and thumbnail preview choice

## Done

Two Library gaps from the P8-04 measurement are closed in this worktree.

1. **Import scan.** The scan no longer starts `exiv2.exe -PEkv` once per file for JPEG and classic TIFF-family RAW files. `lx-exiv2` now reads capture time, camera, lens, orientation, rating/label/keywords, GPS and dimensions in process, and recreates the `-PEkv` lines that `parse_metadata` already consumes. Formats the native reader does not handle yet (RAF, CR3, X3F, CRW and similar) still use the executable. `Catalogue::scan` and `preview_import` hash and read files in parallel, with the worker count taken from `LX_THREADS` (6 in this run). Field values stay identical to the executable path: `native_scan_fields_match_the_exiv2_executable_on_the_corpus` compares both readers on every supported corpus file and checks rating, label and keywords.

2. **Thumbnail preview choice.** Fallback thumbnails now take the largest embedded JPEG by pixel count, matching darktable `dt_exif_get_thumbnail` (`exif.cc`: PreviewManager list, `list.back()`). The D750 preview used for the grid is 6016×4016, not 1620×1080. The chosen JPEG is decoded with `lx-jpeg` and fitted with darktable's 4-tap `dt_iop_flip_and_zoom_8` sample, then written at JPEG quality 89, the same cache quality darktable uses.

The worktree `lx-exiv2` crate contained BasicIo and IPTC only. The classic TIFF / EXIF / XMP tables named in the task text were not present, so this task added a focused in-process reader (`jpeg`, `tiff`, `read`) rather than waiting on the unfinished full port.

No Windows-only dependency was added. Parallel scan uses `std::thread`. The macOS seam is the same reader and the same `LX_THREADS` worker count.

## Verification

Release, offscreen, `--offline`. `CARGO_TARGET_DIR=D:\Dev-temp\luminexis\P8-05\target`, `CARGO_BUILD_JOBS=3`, `LX_THREADS=6`. Adapter for the app suite: NVIDIA GeForce RTX 4090.

```powershell
$env:CARGO_BUILD_JOBS='3'
$env:CARGO_TARGET_DIR='D:\Dev-temp\luminexis\P8-05\target'
$env:LX_THREADS='6'
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-library --tests --lib -- --test-threads=1
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-app --tests --lib --no-fail-fast -- --test-threads=1
```

| Suite | Result |
| --- | --- |
| `lx-library` lib + tests | **35 passed, 0 failed.** lib 5, backup 2, edit_history 6, engine 17, import 3, metadata 2. |
| `lx-app` lib + bins + integration tests | **133 passed, 0 failed, 17 ignored.** Exit code 0. |

`panic_writes_a_local_crash_report` re-enters the same test in a child process that panics on purpose. That child exits non-zero after writing the report; the parent then checks the report and passes. The suite total above counts the parent result.

Corpus identity: 12 supported files (8 Nikon NEF, 1 Sony ARW, 2 Fujifilm RAF, 1 Hasselblad 3FR). Native and executable `PhotoMetadata` matched, and XMP rating/label/keywords matched. Each file was hashed before and after the comparison.

D750 largest native JPEG preview: 6016×4016.

Original corpus hashes after the run, unchanged from the start of the task, and no `.xmp` sidecar beside them:

| File | SHA-256 |
| --- | --- |
| D750 NEF | `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` |
| D850 NEF | `0C9438258DDAE5260B9F5A1AACE6658A723F1CB1ACACE3A6CB507116DC6DA4F2` |
| Z 6 II NEF | `1B67D15817DBD4143A1F1089E2F09E319A2A2327C124E2643284509DD7621030` |
| A7R V ARW | `92D962578ABE59F686AE57016E87D5F81E03F17404BD1959AA9628BD5A52CA91` |
| GFX100S RAF | `D3F5503ED0955D263E0997DAB06E1575F927108827A182F27F656EC87EC20DC9` |

The P8-04 227×170 JPEG `frame-00001.jpg` hash is still `2681EF41347CF61C1394A9FA22F30964E0CD1DD969F8D5B040F05EDE94AA4F38`. Those JPEGs carry EXIF (`FUJIFILM` / `GFX100S`).

No numerical tolerance was changed. No test was deleted or skipped. The shared `dtbridge.dll` was not rebuilt.

dE2000 used the P8-04 `thumb_de.py` metric (CIEDE2000, box resize, Sharma pairs, worst error 4.1e-5). `C:/msys64/ucrt64/bin/python.exe` has no numpy or PIL, so the metric ran on `C:\Users\tsmki\AppData\Local\Programs\Python\Python310\python.exe`, which can import numpy, PIL and ChromaScope. Comparison grid is 32×21, the same headline grid as P8-04. Darktable mip1 files were regenerated with `darktable-generate-cache --min-mip 1 --max-mip 1`. The D750 mip1 is byte-identical to the P8-04 reference (`72E20479…F1EB1DF`).

## Speed

Import scan is `Catalogue::preview_import` over the same class of folders as P8-04. Darktable's marginal import cost on the 227×170 JPEGs remains **2.35 ms/photo** (P8-04: 50 photos 1.051 s, 400 photos 1.875 s).

| Workload | P8-04 | This run | darktable | Gate |
| --- | ---: | ---: | ---: | --- |
| 50 of the 227×170 JPEGs | 2280 ms | **2.9 ms** median (n=3); first sample 4.6 ms | 1.051 s | faster than darktable |
| 400 of the 227×170 JPEGs | 15,021 ms | **17.5 ms** median (n=3) on a warm folder; **203 ms** first sample on a cold folder (0.51 ms/photo) | 1.875 s / 2.35 ms/photo | **at or faster than 2.35 ms/photo** |
| 10,000 EXIF-free JPEGs | 564 ms | **231 ms** median (n=5) | — | **no slower than 564 ms** |

A 10,000-file scan timed immediately after copying the folder was 885 ms; the settled median is the figure above.

Cold 256 px grid thumbnails, `ThumbnailCache::generate`, median of 5:

| Camera | Cold grid | P8-04 D750 | darktable D750 mip1 |
| --- | ---: | ---: | ---: |
| D750 | **109.6 ms** | 152.8 ms | 72.9 ms/photo |
| D850 | 190.9 ms | — | — |
| Z 6 II | 154.9 ms | — | — |
| A7R V | 258.5 ms | — | — |

The D750 cold grid is faster than P8-04 and faster than darktable's mip0+mip1 marginal cost of 160.8 ms/photo. It is still slower than darktable's mip1-only 72.9 ms/photo. `generate` hashes the 26 MB NEF twice; one `Get-FileHash` of that file took 23–51 ms.

## Thumbnail parity

Largest-preview choice is in place. Grid output is 256 px; darktable mip1 is about 337×225. dE2000 mean at 32×21 against mip1:

| Camera | Grid 256 px vs mip1 | Same preview, darktable 4-tap zoom into the 360×225 mip box, vs mip1 |
| --- | ---: | ---: |
| D750 | 0.691 | **0.400** |
| D850 | 0.651 | **0.396** |
| A7R V | 0.674 | **0.315** |
| Z 6 II | 1.448 | 0.580 |

P8-04 D750 grid vs mip1 was 1.236, when the library still picked the 1620×1080 preview. The 256 px grid is closer to mip1 than that, and a mip1-sized fit of the same preview is under 0.5 on the D750, D850 and A7R V.

At 16×11 the D750, D850 and A7R V 256 px grids are already under 0.5 (0.444, 0.489, 0.450). Z 6 II at 16×11 is 0.778.

## Remaining items

- **256 px grid vs mip1 at 32×21 is still above 0.5.** D750 0.691, D850 0.651, A7R V 0.674. Blocker: the library grid edge is 256 px and tests assert that size (`thumbnails_and_colour`). Darktable mip1 is ~337 px. Fitting the same largest preview into darktable's 360×225 mip box brings D750/D850/A7R V under 0.5; the remaining 256-vs-337 difference is the output size, not the preview choice.
- **Z 6 II vs mip1 stays above 0.5 even at mip1 size (0.580 at 32×21).** Blocker: the frame is a high-frequency forest. A libjpeg/PIL box downscale of preview 4 to mip1 size is 1.341; darktable's 4-tap zoom of the same preview is 0.580. Closing the last 0.08 needs a closer match to darktable's JPEG decoder and cache encoder on that file.
- **D750 cold grid 109.6 ms is slower than darktable mip1 72.9 ms/photo.** Blocker: thumbnail generation hashes the source twice, and a 24 MP embedded JPEG still has to be decoded. The grid is faster than P8-04 (152.8 ms) and faster than darktable mip0+mip1 (160.8 ms).
- **Native metadata still falls back to `exiv2.exe` for RAF, CR3, X3F, CRW and other containers the focused reader does not parse.** Blocker: this worktree's `lx-exiv2` did not yet contain the full classic TIFF / EXIF / XMP port; those formats keep the previous executable path so field values stay identical.
- **10,000-file scan immediately after a 10,000-file copy was 885 ms.** Blocker: the copies were still being written through the filesystem cache. After the folder settled, the median was 231 ms, faster than P8-04's 564 ms.

## Disk

Generated measurement files live under `D:\Dev-temp\luminexis\P8-05`. Copied RAW previews, decode experiments, 10,000-file copies, import-scan stores, thumbnail scratch stores, darktable photo copies and the OpenCL kernel cache were deleted. Final sizes: `target/` **7.20 GB** (7,731,017,515 bytes); `work/` **10.8 MB**. Stale `target/` folders that appeared under the worktree on drive C were removed. Drive C was not used for generated measurement output.

## Proposed STATUS row

| P8-05 | Library import scan and thumbnail preview choice | Import scan reads JPEG and classic TIFF metadata in process and in parallel: 400 of the P8-04 227×170 JPEGs take 17.5 ms median (0.51 ms/photo cold) against darktable's 2.35 ms/photo, and 10,000 EXIF-free JPEGs take 231 ms against the previous 564 ms. Fallback thumbnails now use the largest embedded JPEG, as darktable does. `lx-library` 35 passed; `lx-app` 133 passed, 17 ignored. [P8-05](tasks/P8-05-result.md) |

## Proposed README text

Importing a folder of photos now reads camera, lens, capture time and rating inside LUMINEXIS, without starting a separate metadata program for each file. A 400-photo folder of small JPEGs scans faster than darktable on the same files, and a 10,000-photo folder scans in about a quarter of a second. Library thumbnails use the camera's largest embedded preview, the same choice darktable makes, so the grid image is taken from the full-size preview rather than a smaller one.
